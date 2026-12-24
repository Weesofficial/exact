use crate::control_emission::{choose, optional, pick};
use crate::events::Template;
use crate::routes::back_or_select;
use crate::{expr::Scope, mode::dom_parent, plan::Plan};
use exact_plan::bytecode::{instructions, Instruction};
use exact_plan::{Code, NodesId, Opcode, RegionKind, RegionsId, Stdlib};

fn projection(plan: &Plan, code: Code, op: Opcode, arg: u64) -> Option<Instruction> {
    let [base, project] = crate::plan::pair(plan, code)?;
    (project.op == op && project.args[0] == arg).then_some(base)
}

fn item_key(plan: &Plan, code: Code) -> bool {
    projection(plan, code, Opcode::Field, 0)
        .is_some_and(|load| load.op == Opcode::LoadItem && load.args[0] == 0)
}

pub(super) fn router_projection(plan: &Plan, code: Code, op: Opcode, arg: u64) -> bool {
    let router = plan.router.map(|id| u64::from(id.0));
    projection(plan, code, op, arg)
        .is_some_and(|load| load.op == Opcode::LoadSlot && Some(load.args[0]) == router)
}

pub(crate) fn router_tabs(plan: &Plan, id: RegionsId) -> bool {
    let row = plan.region(id);
    row.kind == RegionKind::Each
        && item_key(plan, row.key)
        && router_projection(plan, row.subject, Opcode::Field, 1)
}

// An entry row comes from the router's stack or the stack of one of its tabs.
pub(crate) fn entries(plan: &Plan, id: RegionsId, tabs_only: bool) -> Option<()> {
    let tabs = entry_tabs(plan, id)?;
    (!tabs_only || tabs.is_some()).then_some(())
}

pub(super) fn entry_tabs(plan: &Plan, id: RegionsId) -> Option<Option<RegionsId>> {
    Some(entry_frame(plan, id)?.map(|(tabs, _)| tabs))
}

// A direct stack has no tab. For a tab stack, keep the same lexical depth
// its subject uses, including any intervening loops or conditionals.
pub(super) fn entry_frame(plan: &Plan, id: RegionsId) -> Option<Option<(RegionsId, u64)>> {
    let stack = plan.region(id);
    (stack.kind == RegionKind::Each && item_key(plan, stack.key)).then_some(())?;
    if router_projection(plan, stack.subject, Opcode::Call, Stdlib::Stack as u64) {
        return Some(None);
    }
    let tab =
        projection(plan, stack.subject, Opcode::Field, 1).filter(|i| i.op == Opcode::LoadItem)?;
    let scope = Scope::at_arm(plan, stack.arm?);
    let tabs_id = scope.frame_region(tab.args[0])?;
    router_tabs(plan, tabs_id).then_some(Some((tabs_id, tab.args[0])))
}

pub(crate) fn private_paths(plan: &Plan) -> bool {
    crate::visit_writes::first_sensitive_field(plan).is_some()
}

/// The router's repetition region ids when another row key can enter a path (LLP 1172.007.000 D5).
pub(crate) fn path_rules(plan: &Plan) -> Option<String> {
    let mut router = Vec::new();
    let mut rows = crate::list_window::enabled(plan);
    for (index, row) in plan.regions.iter().enumerate() {
        if row.kind != RegionKind::Each {
            continue;
        }
        let id = RegionsId(index as u32);
        if router_tabs(plan, id) || entry_tabs(plan, id).is_some() {
            router.push(index.to_string());
        } else {
            rows = true;
        }
    }
    rows.then(|| router.join("|"))
}

// Every enclosing region contributes a pair. Row text shaped like a pair can
// stop a path but cannot hide a real pair.
pub(crate) fn private_pattern(plan: &Plan) -> Option<String> {
    path_rules(plan).map(|router| format!(r"/^w:|(?:\[|^[\w-]*r)(?!(?:{router})[,:])\d+[,:]/"))
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    *plan.facts.scroll_retention.get_or_init(|| {
        plan.facts.cold_region.is_none()
            && crate::routes::joined(plan)
            && (crate::routes::split::selected(plan) || !crate::regions::eligible(plan))
            && crate::routes::multiple_roots(plan)
            && !scroll_kinds(plan).is_empty()
            && (0..plan.regions.len()).any(|i| entries(plan, RegionsId(i as u32), true).is_some())
    })
}

pub(crate) fn frame(plan: &Plan, code: Code, scope: &Scope) -> Option<u64> {
    enabled(plan).then_some(())?;
    let depth = entry_depth(plan, code)?;
    entries(plan, scope.frame_region(depth)?, true)?;
    Some(depth + u64::from(scope.shift()))
}

pub(crate) fn entry_depth(plan: &Plan, code: Code) -> Option<u64> {
    let mut ops = instructions(plan.code(code));
    let entry = ops.next()?.ok()?;
    let id = ops.next()?.ok()?;
    let stringify = ops.next()?.ok()?;
    let end = ops.next()?.ok()?;
    (entry.op == Opcode::LoadItem
        && id.op == Opcode::Field
        && id.args[0] == 0
        && stringify.op == Opcode::Call
        && stringify.args[0] == Stdlib::ToString as u64
        && end.op == Opcode::Return
        && ops.next().is_none())
    .then_some(entry.args[0])
}

pub(crate) fn wire_mount(hooks: &mut crate::control_emission::RowHooks) {
    hooks.mount = "routeScrollAdd(node);";
    hooks
        .record
        .push_str("if(row.scrollFrame!==undefined)routeScrollFrames.set(node,row.scrollFrame);");
}

// Select shown scrollers before returning candidates to script.
// Task placement leaves the frame epoch and retry state alone. Each pass captures
// the covered pane before it places or queues the reset. The frame pass
// keeps the pane selected by the accepted turn.
// If a task fails midway, undo its writes immediately, even on smooth scrollers.
// CSS can see a resize before the published media-query object does.
// A fresh visit uses bound offsets to avoid a spurious scrollend at zero.
// Only the in-memory capture can distinguish a private row's position
// from an omitted dialog or popover at the origin (LLP 1172.007.000 D5).
pub(crate) const SCROLL_RUNTIME: &str = r#"
/*scroll-peers{*/let movedPanes;/*}else{*//*}scroll-peers*/let routeScrollEpoch=0,routeScrollWaiting=null;/*split-top{*/let routeScrollPreserved,scrollOutside/*split-placement{*/,routeScrollKeep/*}else{*//*}split-placement*/;/*}else{*//*}split-top*/const routeScrollObserver=new MutationObserver(retryScroll);
const scrollWait=()=>routeScrollWaiting&&routeScrollWaiting===historyEntry().key;
function retryScroll(){if(scrollWait())routeScrollRestore(true);}
/*split-top{*/function routeScrollFinishList(pane){
  if(!scrollWait())return;
  if(scrollOutside)routeScrollPreserved=pane;
  else /*scroll-task{*/scrollCancel/*}else{*/routeScrollCancel/*}scroll-task*/();
}
function routeScrollResize(publish){
  const earlier=routeScrollObserver.takeRecords();
  try{publish();}finally{
    routeScrollObserver.takeRecords();
    if(earlier.length)retryScroll();
  }
}/*}else{*//*}split-top*/
function routeScrollers(/*split-top{*/skip/*}else{*//*}split-top*/){
  /*split-top{*/if(r.inert||r.hidden)return[];
  const pane=n=>CSS.escape(n.dataset.k),blocked='[hidden],[inert]:not([data-route-top=false]),[data-route-top=false]'+
    /*split-decl{*/(routeSplitPanes.length?routeSplitPanes:routeSplitShown&&routeSplitPane?[routeSplitPane]:[]).map(n=>':not([data-k='+pane(n)+'])').join('')/*}else{*/(routeSplitShown?':not([data-k='+pane(routeSplitPane)+'])':'')/*}split-decl*/+
    (skip?.isConnected?', [data-k='+pane(skip)+']':'');
  /*}else{*/if(r.inert||r.hidden)return[];/*}split-top*/
  /*single-scroller{*/const n=r.querySelector(routeScrollQuery);return n?[n]:[];/*}else{*/
  /*svg-scroll{*/const nodes=/*}else{*/return /*}svg-scroll*/r.querySelectorAll(/*split-top{*/':is('+scrollers+'):not('+blocked+',:scope :is('+blocked+') *)'/*}else{*//*retained-scroll{*/':is('+scrollers+'):not([hidden],[inert],:scope :is([hidden],[inert]) *)'/*}else{*/routeScrollQuery/*}retained-scroll*//*}split-top*/);
  /*svg-scroll{*/return Array.from(nodes).filter(node=>{for(;node!==r;node=node.parentElement)if(node instanceof SVGElement&&node.inert/*split-top{*/&&node.dataset.routeTop!=='false'/*}else{*//*}split-top*/)return false;return true;});/*}else{*//*}svg-scroll*/
  /*}single-scroller*/
}
function routeScrollRestore(restore/*scroll-task{*/,task/*}else{*//*}scroll-task*//*split-placement{*/,skip=routeScrollKeep/*}else{*//*}split-placement*/){/*startup{*/if(startupScroll!==undefined&&(!current().scroll||startupScroll))return;/*}else{*//*}startup*//*split-placement{*/routeScrollKeep=0;/*}else{*//*}split-placement*//*retained-scroll{*/const selection=routeScrollSelection;/*scroll-task{*//*}else{*/routeScrollSelection=undefined;/*}scroll-task*//*}else{*//*}retained-scroll*//*scroll-task{*/if(!task){/*}else{*//*}scroll-task*//*retained-scroll{*/routeScrollSelection=undefined;/*}else{*//*}retained-scroll*/routeScrollObserver.disconnect();if(!restore)routeScrollWaiting=null;/*native-pop{*/entry=historyEntry();/*}else{*//*}native-pop*//*scroll-task{*/}/*}else{*//*}scroll-task*/const epoch=/*scroll-task{*/task||/*}else{*//*}scroll-task*/++routeScrollEpoch,/*native-pop{*//*}else{*/key=/*scroll-task{*/task||/*}else{*//*}scroll-task*/historyEntry().key,/*}native-pop*/saved=restore&&/*private-rows{*/entryPaths/*}else{*/current/*}private-rows*/().scroll,live=published;/*continuation{*/if(restore==='same'&&!saved){routeScrollWaiting=null;return;}/*}else{*//*}continuation*//*split-top{*//*split-placement{*/skip||=/*}else{*/const skip=/*}split-placement*/restore?(routeScrollWaiting===historyEntry().key?routeScrollPreserved:routeSplitRetained):routeSplitPane?.dataset.routeTop==='false'?routeSplitPane:undefined;/*}else{*//*}split-top*/
/*scroll-peers{*/if(!restore||!scrollWait())movedPanes=undefined;
/*}else{*//*}scroll-peers*//*scroll-task{*/let undo;
function placeNow(apply){
 try{apply();}catch(error){
  if(undo)for(const [p,left,top]of undo.reverse())Element.prototype.scrollTo.call(p,{left,top,behavior:'instant'});
  throw error;
 }
}
/*}else{*//*}scroll-task*//*private-offsets{*/const filtered=saved&&!captures.get(historyEntry().key)?.scroll;
/*}else{*//*}private-offsets*/function place(node,/*public-offsets{*/left=saved?0:node._offsets?.scrollLeft??0,top=saved?0:node._offsets?.scrollTop??0/*}else{*/left,top/*}public-offsets*/){/*scroll-peers{*/if(movedPanes?.has(node))return;/*}else{*//*}scroll-peers*/
 /*private-offsets{*/if(left===undefined){
   let offsets=node._offsets;
   if(saved&&offsets&&(!filtered||publicPath(routePath(node))))offsets=null;
   left=offsets?.scrollLeft??0;
   top=offsets?.scrollTop??0;
 }
 /*}else{*//*}private-offsets*/const p=node!==window?node:document.scrollingElement,move=(a,b,n)=>a!==b&&(Math.abs(b)<=n||live&&Math.sign(b)*n!==a);
 /*scroll-task{*/if(task){const x=p.scrollLeft,y=p.scrollTop;if(x!==left||y!==top)(undo??=[]).push([p,x,y]);}/*}else{*//*}scroll-task*/
 if(/*scroll-task{*/task||/*}else{*/!restore&&node!==window||/*}scroll-task*/move(p.scrollLeft,left,p.scrollWidth-p.clientWidth)||move(p.scrollTop,top,p.scrollHeight-p.clientHeight))node.scrollTo({left,top,behavior:'instant'});
}
/*scroll-task{*/(task?placeNow:requestAnimationFrame)/*}else{*/requestAnimationFrame/*}scroll-task*/(()=>{if(/*scroll-task{*/!task&&(/*}else{*//*}scroll-task*/epoch!==routeScrollEpoch||/*native-pop{*/entry.key/*}else{*/key/*}native-pop*/!==historyEntry().key||!r.isConnected/*scroll-task{*/)/*}else{*//*}scroll-task*/)return;let waiting/*scroll-task{*//*}else{*/=false/*}scroll-task*//*split-top{*/,outside=false;
const listPath=saved?.nodes?.length&&routeSplitShown?routePath(routeSplitPane):null;
const waitAt=path=>{waiting=true;outside||=!listPath?.length||!listPath.every((key,i)=>key===path[i]);};
/*}else{*/;/*}split-top*//*direct-scroll{*/let [owner]=routeScrollers();/*}else{*/const reset=new Set(/*retained-scroll{*/selection&&!restore?routeScrollReset(selection/*split-top{*/,skip/*}else{*//*}split-top*/):/*}else{*//*}retained-scroll*/routeScrollers(/*split-top{*/skip/*}else{*//*}split-top*/));/*}direct-scroll*//*scroll-index{*/const index=saved&&new Map();/*}else{*//*}scroll-index*//*control.window-before*/for(/*control.scroll-binding*/ [path,x,y/*frame-record{*/,frame/*}else{*//*}frame-record*/]of saved?.nodes||[]){const node=routeNode(path/*frame-record{*/,saved.visit,frame/*}else{*//*}frame-record*//*split-top{*/,skip||true/*}else{*//*}split-top*//*scroll-index{*/,index/*}else{*//*}scroll-index*/);/*split-top{*/if(node===false)continue;/*}else{*//*}split-top*/if(routeShown(node)){/*direct-scroll{*/if(owner===node)owner=null;/*}else{*/reset.delete(node);/*}direct-scroll*//*scroll-peers{*/if(movedPanes?.has(node))continue;/*}else{*//*}scroll-peers*//*control.restore-row*/place(node,x,y);if(node.scrollLeft!==x||/*control.element-reached*/)/*split-top{*/waitAt(path)/*}else{*/waiting=true/*}split-top*/;}else /*scroll-peers{*/if(!movedPanes||x||y)/*}else{*//*}scroll-peers*//*overlay-scroll{*/if(x||y||!node?.closest('dialog:not([open]),[popover]:not(:popover-open)'))/*}else{*//*}overlay-scroll*//*split-top{*/waitAt(path)/*}else{*/waiting=true/*}split-top*/;}/*direct-scroll{*/if(owner)place(owner/*}else{*/for(const node of reset)place(node/*}direct-scroll*//*bound-offsets{*//*}else{*/,0,0/*}bound-offsets*/);/*control.window-after*/if(saved||!restore)place(window,left,top);/*scroll-task{*/if(task)return;/*}else{*//*}scroll-task*/if(saved&&/*scroll-peers{*/!movedPanes&&/*}else{*//*}scroll-peers*/(scrollX!==/*control.window-reached*/))/*split-top{*/waiting=outside=true/*}else{*/waiting=true/*}split-top*/;/*split-top{*/scrollOutside=outside;routeScrollPreserved=waiting?skip:undefined;/*}else{*//*}split-top*/routeScrollWaiting=waiting?/*native-pop{*/entry.key/*}else{*/key/*}native-pop*/:null;if(waiting){routeScrollObserver.observe(r,{subtree:true,childList:true,attributes:true,characterData:true});routeScrollObserver.observe(document.head,{childList:true});}});}
function /*scroll-task{*/scrollCancel/*}else{*/routeScrollCancel/*}scroll-task*/(/*scroll-peers{*/event/*}else{*//*}scroll-peers*/){/*scroll-peers{*/
 if(event&&scrollWait()){
   const pane=event.target.closest?.(/*split-top{*/scrollers/*}else{*//*retained-scroll{*/scrollers/*}else{*/routeScrollQuery/*}retained-scroll*//*}split-top*//*own-boxes*/);
   if(pane){
     movedPanes??=new WeakSet();
     if(movedPanes.has(pane))return;
     for(const target of event.composedPath())movedPanes.add(target);
     return routeScrollRestore(true);
   }
 }
/*}else{*//*}scroll-peers*/routeScrollWaiting=null;/*split-top{*/routeScrollPreserved=undefined;scrollOutside=false;/*}else{*//*}split-top*/routeScrollEpoch++;routeScrollObserver.disconnect();}
for(const type of ['wheel','touchmove','pointerdown','keydown'])
  addEventListener(type,/*scroll-task{*/scrollCancel/*}else{*/routeScrollCancel/*}scroll-task*/,{capture:true,passive:true});
r.addEventListener('load',retryScroll,true);
"#;

pub(crate) fn admit(plan: &Plan, census: &mut crate::census::Census) {
    use crate::projection::props::{direct, has_prop};
    use exact_kernel_style::PropId::ScrollRestoration;
    for site in (0..plan.nodes.len()).filter(|&site| has_prop(plan, site, ScrollRestoration)) {
        if !matches!(
            direct(plan, site, ScrollRestoration),
            Some("auto" | "manual")
        ) {
            census.refuse(format!("node:{site}"), "scroll-restoration is \"auto\" (Back and Forward put the box where it was) or \"manual\" (the app places it)");
        }
    }
}

/// Whether the view has a box that scrolls.
pub(crate) fn scrolls(plan: &Plan) -> bool {
    let mut nodes = plan.nodes.iter().enumerate();
    nodes.any(|(site, node)| is_scroller(plan, site, &node))
}

/// The scroll boxes that a session saves and places.
pub(crate) fn scroll_kinds(plan: &Plan) -> Vec<usize> {
    boxes(plan, false)
}

/// The scroll boxes that the app places itself, or the others.
fn boxes(plan: &Plan, manual: bool) -> Vec<usize> {
    let id = exact_kernel_style::PropId::ScrollRestoration;
    let word = |site| crate::projection::props::direct(plan, site, id);
    let nodes = plan.nodes.iter().enumerate();
    nodes
        .filter(|(site, node)| {
            (word(*site) == Some("manual")) == manual && is_scroller(plan, *site, node)
        })
        .map(|(site, _)| site)
        .collect()
}

pub(crate) fn is_scroller(plan: &Plan, site: usize, node: &exact_plan::NodesRow) -> bool {
    use crate::{mode::style, projection::props, routes::split::literal_value};
    use exact_kernel_style::{NodeType, Overflow, PropId, StyleId};
    if NodeType::from_wire(node.node_type).is_some_and(NodeType::scrolls_by_default) {
        return true;
    }
    let axis = |id| match style(plan, node, id) {
        None => Some(Overflow::Visible),
        Some(b) => literal_value(plan, b.expr).and_then(Overflow::from_name),
    };
    let (Some(x), Some(y)) = (axis(StyleId::OverflowX), axis(StyleId::OverflowY)) else {
        return true;
    };
    let scrolls = |value, offset| match value {
        Overflow::Clip | Overflow::Visible => false,
        Overflow::Hidden => props::has_prop(plan, site, offset),
        _ => true,
    };
    scrolls(x.computed(y), PropId::ScrollLeft) || scrolls(y.computed(x), PropId::ScrollTop)
}

/// Who places the page that a first link opens. The browser goes to the part that the link names
/// when the session has no scroll box to place.
pub(crate) fn link_scroll(plan: &Plan, url: &str) -> String {
    let part = format!("{url}.hash?undefined:");
    pick(scroll_kinds(plan).is_empty(), part) + "'manual'"
}

/// Adoption writes keys for roots, direct children of nodes with handlers and repeated boxes.
/// Keep the rest of each scroll path in case a static block skips its descendants.
pub(crate) fn path_sites(plan: &Plan) -> std::collections::BTreeSet<u32> {
    use crate::mode::{ancestry, parent};
    let quiet = |id: NodesId| plan.node(id).handlers.is_empty();
    let unkeyed = |id: &NodesId| parent(plan, &plan.node(*id)).is_some_and(quiet);
    let boxes = scroll_kinds(plan).into_iter().map(|i| NodesId(i as u32));
    let single = boxes.filter(|id| !plan.repeated(plan.node(*id).arm));
    let paths = single.flat_map(|id| ancestry(plan, Some(id)).take_while(unkeyed));
    paths.map(|id| id.0).collect()
}

pub(crate) const SCROLL_NODE: &str = "[routePath(n),n.scrollLeft,n.scrollTop,/*frame-record{*/routeOwner(n)/*}else{*/null/*}frame-record*/]";

pub(crate) fn capture_nodes(
    plan: &Plan,
    kinds: &[usize],
    query: &str,
    node: &str,
    direct: bool,
) -> String {
    let overlay = kinds.iter().any(|&site| {
        crate::mode::ancestry(plan, Some(NodesId(site as u32)))
            .any(|id| crate::routes::dialog_or_popover(plan, id.0 as usize))
    });
    if overlay {
        format!("Array.from({query}).filter(n=>n.scrollLeft||n.scrollTop||!n.closest('dialog,[popover]')).map(n=>{node})")
    } else if direct {
        format!("{query}.map(n=>{node})")
    } else {
        format!("Array.from({query},n=>{node})")
    }
}

fn shared_paths(plan: &Plan, kinds: &[usize]) -> bool {
    let repeated = |id| {
        plan.region(id).kind == RegionKind::Each
            && !router_tabs(plan, id)
            && entry_tabs(plan, id).is_none()
    };
    if let [site] = kinds {
        let node = plan.node(NodesId(*site as u32));
        return plan.arm_path(node.arm).any(|(_, id)| repeated(id));
    }
    // With several paths, also check repeated siblings under any shared parent.
    let mut parents = std::collections::HashSet::new();
    for &site in kinds {
        let node = plan.node(NodesId(site as u32));
        let path = crate::mode::ancestry(plan, crate::mode::parent(plan, &node));
        for parent in path.map(Some).chain([None]) {
            if !parents.insert(parent) {
                break;
            }
        }
    }
    !parents.is_empty()
        && plan.regions.iter().enumerate().any(|(i, row)| {
            repeated(RegionsId(i as u32))
                && parents.contains(&dom_parent(plan, row.parent, row.arm))
        })
}

pub(crate) fn scroll_selector(plan: &Plan, kinds: &[usize], literal: bool) -> String {
    let mut selectors = Vec::new();
    for &id in kinds {
        if id == 0 || id * 10 >= plan.nodes.len() {
            selectors.push(format!("[data-k^=n{id}]"));
        } else {
            selectors.push(format!(r#"[data-k=n{id}],[data-k^="n{id}["]"#));
            // A slot's content belongs to the component that wrote it.
            let arms = plan.lexical_arms(plan.nodes.get(id).unwrap().arm);
            let shared = |arm| plan.component_defs.iter().any(|def| def.arm == arm);
            if arms.iter().any(|(arm, _)| shared(*arm)) {
                selectors.push(format!(r#"[data-k^="n{id}:"]"#));
            }
        }
        if crate::projection::props::has_prop(plan, id, exact_kernel_style::PropId::Markup) {
            selectors.push(format!("[data-k^=m{id}-]"));
        }
    }
    let selector = selectors.join(",");
    if literal {
        format!(":is({selector}):not([hidden],[inert],:scope :is([hidden],[inert]) *)")
    } else {
        selector
    }
}

pub(crate) fn scroll_session(
    plan: &Plan,
    kinds: &[usize],
    retained: bool,
    task: bool,
    carry: bool,
    private: bool,
    (keep_rows, document_window): (bool, bool),
) -> Result<String, String> {
    use crate::projection::nodes::{disposition, Disposition::Element, SVG};
    use crate::routes::select_template;
    const FOCUS: &str = "{focus,focusVisit:routeTop()[0],focusFrame:/*frame-record{*/routeOwner(node)/*}else{*/null/*}frame-record*/}";
    let split = crate::routes::split::selected(plan);
    let columns = !plan.route_splits.is_empty();
    const SAVE: &str = "/*private-rows{*/savePaths/*}else{*/writeRecord/*}private-rows*/";
    let svg = plan.nodes.iter().enumerate().any(|(site, node)| {
        crate::routes::split::pane(plan, site)
            && exact_kernel_style::NodeType::from_wire(node.node_type)
                .is_some_and(|kind| matches!(disposition(kind), Element(_, SVG)))
    });
    let single = matches!(kinds, [id] if !split && !retained && !svg
        && crate::control::unconditional(plan, &plan.node(NodesId(*id as u32)))
        && !crate::projection::props::has_prop(plan, *id, exact_kernel_style::PropId::Markup));
    // A second pass corrects the placement made in the traversal task.
    // Resetting the saved owner first would publish a second scroll event.
    let direct = single && task && !keep_rows && !document_window;
    let node = if keep_rows {
        format!(
            "{{const s=windowLists.get(n),a=s?.leading;if(a!==void 0)s.heights.leading=a&&[key,...a];return {SCROLL_NODE};}}"
        )
    } else {
        SCROLL_NODE.into()
    };
    let nodes = capture_nodes(plan, kinds, "routeScrollers()", &node, direct);
    let scroll = format!(
        "(fields??={{}}).scroll={{visit:routeTop()[0],window:[scrollX,scrollY],nodes:{nodes}}};"
    );
    let (runtime, capture, restore, commit) = if kinds.is_empty() {
        (
            String::new(),
            format!("if(focus.length){SAVE}({FOCUS});"),
            "",
            "if(published&&moved&&traversing!==true/*native-pop{*/&&!target/*}else{*//*}native-pop*/)scrollTo({left:0,top:0,behavior:'instant'});",
        )
    } else {
        (
            {
                let literal = !split && !retained;
                let name = choose(literal, "routeScrollQuery", "scrollers");
                let selector = scroll_selector(plan, kinds, literal);
                let runtime = format!("const {name}='{selector}';{SCROLL_RUNTIME}");
                crate::list_window::route_restore(&runtime, keep_rows, document_window, split, task)?
            },
            if keep_rows {
                format!(
                    "let fields=focus.length?{FOCUS}:null;const key=historyEntry().key;if(/*scroll-peers{{*/movedPanes||/*}}else{{*//*}}scroll-peers*/routeScrollWaiting!==key){{{scroll}}}if(fields){SAVE}(fields);"
                )
            } else {
                format!("let fields=focus.length?{FOCUS}:null;if(/*scroll-peers{{*/movedPanes||/*}}else{{*//*}}scroll-peers*/!scrollWait()){scroll}if(fields){SAVE}(fields);")
            },
            "routeScrollRestore(/*continuation{*/sameVisit?'same':/*}else{*//*}continuation*/true);",
            if task {
                // A first link installs the continuation before later panes can mount.
                "if(moved/*native-pop{*/&&!target/*}else{*//*}native-pop*/&&traversing!==true){/*split-placement{*/routeScrollKeep=now.length<old.length/*tabs{*/&&!tabChanged/*}else{*//*}tabs*/&&old[0][0]===now[0][0]&&old[0][2]===now[0][2]&&/*split-decl{*/routeSplitShown/*}else{*/matchMedia(routeSplitMedia.media).matches/*}split-decl*/&&routeSplitRetained;/*}else{*//*}split-placement*/if(published&&r.isConnected/*split-placement{*/&&!routeScrollKeep/*}else{*//*split-top{*/&&!(routeSplitRetained&&now.length<old.length/*tabs{*/&&!tabChanged/*}else{*//*}tabs*/)/*}else{*//*}split-top*//*}split-placement*/){routeScrollRestore(false,true);}/*continuation{*//*}else{*/if(place)/*}continuation*/routeScrollRestore(!published&&!foreign);}"
            } else {
                "if(moved&&!traversing/*native-pop{*/&&!target/*}else{*//*}native-pop*//*continuation{*//*}else{*/&&place/*}continuation*/)routeScrollRestore(!published&&!foreign);"
            },
        )
    };
    let carry = split && task && carry;
    let offsets = !kinds.is_empty() && crate::projection::props::offsets(plan);
    let runtime = select_template(&runtime, "bound-offsets", offsets);
    let runtime = select_template(&runtime, "split-placement", carry);
    let runtime = select_template(&runtime, "scroll-task", task);
    let runtime = select_template(&runtime, "split-decl", columns);
    let runtime = select_template(&runtime, "split-top", split);
    let runtime = select_template(&runtime, "svg-scroll", svg);
    let runtime = select_template(&runtime, "single-scroller", single);
    let runtime = select_template(&runtime, "retained-scroll", retained);
    let mut runtime = select_template(&runtime, "direct-scroll", direct);
    runtime.push_if(retained, include_str!("route-retained-scroll.js"));
    let paths = private
        .then(|| private_pattern(plan))
        .flatten()
        .map(|pattern| {
            let source = include_str!("route-recorded-paths.js");
            format!("const pathFields=['focus','focusVisit','focusFrame','scroll'],privateKey={pattern};{source}")
        });
    let runtime = select_template(&runtime, "private-offsets", offsets && paths.is_some());
    let runtime = select_template(&runtime, "public-offsets", offsets && paths.is_none());
    let shell_travel = plan.facts.route_options.client_shell
        && plan.route_guards.is_empty()
        && crate::routes::has_navigate_handler(plan);
    let commit = select_template(commit, "tabs", crate::routes::expanded(plan));
    let slide = plan.facts.route_options.slide;
    let source = [
        paths.as_deref().unwrap_or_default(),
        &crate::routes::session_template()?,
        r#"function routeCapture(/*startup{*/event/*}else{*//*shell-travel{*/event/*}else{*//*}shell-travel*//*}startup*/){/*startup{*/if(adoption&&event){if(!event.destination.sameDocument&&event.downloadRequest===null)adoption=event.signal;return;}/*}else{*//*}startup*/if(!published||traversing||publishing/*split-blur{*/||turn.waits?.arrival/*}else{*//*}split-blur*//*native-pop{*/||pending/*}else{*//*}native-pop*/||routeAddress()!==routeTop()[2])return;
"#,
        pick(slide, "if(slideUpdate?.arrival)return;"),
        "const node=/*shell-travel{*/routeOpener(document.activeElement,event)/*}else{*/document.activeElement/*}shell-travel*/,focus=routePath(node);",
        &capture,
        r#"}
function routeHeading(node=r,within=false){if(/*split-top{*/node.matches('[data-route-top=false]')||/*}else{*//*}split-top*/node.inert||node.hidden)return;within||=!!node.getAttribute('data-route-frame');if(within&&(/^h[1-6]$/i.test(node.tagName)||node.getAttribute('role')==='heading'))return routeVisible(node)?node:null;for(const child of node.children){const heading=routeHeading(child,within);if(heading)return heading;}}
function routeRestore(record=/*private-rows{*/entryPaths/*}else{*/current/*}private-rows*/()/*continuation{*//*route-scroll{*/,sameVisit/*}else{*//*}route-scroll*//*}else{*//*}continuation*/){let node=routeNode(record.focus/*frame-record{*/,record.focusVisit,record.focusFrame/*}else{*//*}frame-record*/);if(!routeVisible(node)){node=routeHeading()||routeHeading(r,true);if(node)node.setAttribute('tabindex','-1');}node?.focus({preventScroll:true});"#,
        pick(direct, "if(r.isConnected&&record.scroll?.visit===routeTop()[0])routeScrollRestore(true,true);"),
        restore,
        if retained { "routeScrollConfirm(false,routeTop());" } else { "" },
        "}\n",
        &runtime,
        &select_template(include_str!("route-focus.js"), "scroll-task", task),
        include_str!("route-commit.js"),
        "  ",
        if retained { "/*native-pop{*/if(!target)/*}else{*//*}native-pop*/routeScrollConfirm(tabChanged,top);" } else { "" },
        // A replacement can reuse the entry key while a restore still waits.
        pick(!kinds.is_empty(), choose(task, "if(changed&&!moved)scrollCancel();", "if(changed&&!moved)routeScrollCancel();")),
        // The slide gets its type after its own commit. A later move interrupts it.
        pick(slide, "if(changed&&slideAnimation?.types.size)slideCancel();"),
        &commit,
        &select_template(include_str!("route-receipt.js"), "slide", slide),
        pick(slide, include_str!("route-slide.js")),
    ]
    .concat();
    let simple = !private && !shell_travel && plan.route_guards.is_empty() && back_or_select(plan);
    let plain = simple && kinds.is_empty();
    let source = select_template(&source, "focus-only", plain);
    let source = select_template(&source, "recent-push", plain || simple && single);
    let source = select_template(&source, "private-rows", paths.is_some());
    let source = select_template(&source, "shell-travel", shell_travel);
    let source = select_template(&source, "route-scroll", !kinds.is_empty());
    let repeats = plan.regions.iter().any(|row| row.kind == RegionKind::Each);
    let source = select_template(&source, "wide-lookup", single && repeats);
    let source = select_template(&source, "stack-hash", plan.facts.route_options.stack_hash);
    let source = select_template(&source, "split-decl", columns);
    let source = select_template(&source, "split-scroll-reader", split && !kinds.is_empty());
    let source = select_template(&source, "split-placement", carry);
    let source = select_template(&source, "split-top", split);
    let shared = shared_paths(plan, kinds);
    let indexed = retained && (split || kinds.len() > 1) || shared;
    // A gesture on a box that the app places leaves the others to their restore.
    let own = boxes(plan, true);
    let more = optional(!own.is_empty(), || {
        format!("+',{}'", scroll_selector(plan, &own, !split && !retained))
    });
    let source = source.replace("/*own-boxes*/", &more);
    let peers = kinds.len() > 1 || shared || !own.is_empty();
    let source = select_template(&source, "scroll-peers", peers);
    Ok(select_template(&source, "scroll-index", indexed))
}

pub(crate) fn client(plan: &Plan) -> bool {
    plan.routes.iter().any(|r| r.tab)
        || (plan.resources.is_empty() && back_or_select(plan))
        || !plan.route_guards.is_empty()
        || !plan.redirects.is_empty()
        || plan
            .resources
            .iter()
            .any(|r| plan.type_(r.ty).kind == exact_plan::TypeKind::Record || !r.each.is_empty())
}

pub(crate) fn scalar_session(plan: &Plan) -> bool {
    plan.router.is_some()
        && !crate::routes::retained(plan)
        && plan.mutations.is_empty()
        && !crate::admission::clock::enabled(plan)
        && ((!plan.handlers.is_empty() && !crate::resource::slots(plan).is_empty())
            || (!plan.resources.is_empty() && !plan.facts.replies.sites.is_empty()))
}

#[cfg(test)]
#[path = "route_scroll_tests.rs"]
mod tests;
