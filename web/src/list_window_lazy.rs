//! Lazy virtualized row materialization and same-frame slot recycling helpers.
use crate::control_emission::{choose, pick, when};
use crate::list_window::{Selection, Window};
use crate::plan::{descendants, Plan};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{BindingKind, EventKind, NodesId, NodesRow, Opcode};

pub(super) fn classify(
    plan: &Plan,
    arm: exact_plan::ArmsId,
    row: &NodesRow,
    root: usize,
    region: &exact_plan::RegionsRow,
    fragments: bool,
    patch_items: bool,
) -> (bool, bool, bool) {
    let parent = Some(NodesId(root as u32));
    // Any deeper descendant must first pass through a child or a region.
    let composite = plan.nodes_at(parent, row.arm).next().is_some()
        || plan
            .regions
            .iter()
            .any(|r| r.parent == parent && r.arm == row.arm);
    let pages = crate::derive::page_view(plan, region.subject).is_some();
    let item_only_key = if pages {
        // A key that captures a parent or reactive value can change in the retained prefix.
        exact_core_regions::template::delivered::own(plan.code(region.key))
    } else {
        [
            Opcode::LoadSlot,
            Opcode::LoadResource,
            Opcode::LoadDerive,
            Opcode::LoadBound,
        ]
        .into_iter()
        .all(|op| crate::active::access(plan, region.key, op).is_empty())
    };
    let lazy = (composite && (!fragments || item_only_key) || pages && item_only_key)
        && !arm_has_owned(plan, arm);
    let has_special = |node: &NodesRow, _: u32| {
        !matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::View | NodeType::Text | NodeType::Pressable | NodeType::Image)
        ) || node.handlers.len > 1
            || plan.events(node).any(|event| event != EventKind::Press)
            || crate::active::events::form(plan, node)
            || plan.facts.drawings.admits(plan, node)
            || plan.facts.worlds.admits(plan, node)
            || crate::plan::bindings(plan, node).any(|b| {
                b.kind == BindingKind::Prop
                    && (b.id == PropId::Autofocus as u16 || b.id == PropId::Mode as u16)
            })
    };
    let recycle = lazy
        && patch_items
        && !has_special(row, 0)
        && !descendants(plan, parent, row.arm, 0, &has_special);
    (lazy, recycle, item_only_key)
}

pub(super) fn image(plan: &Plan, node: &NodesRow) -> bool {
    NodeType::from_wire(node.node_type) == Some(NodeType::Image)
        && crate::plan::bindings(plan, node).any(|b| {
            b.kind == BindingKind::Prop
                && b.id == PropId::ImageSource as u16
                && !exact_plan::bytecode::is_literal(plan, plan.code(b.expr))
        })
}

fn arm_has_owned(plan: &Plan, root: exact_plan::ArmsId) -> bool {
    plan.slots
        .iter()
        .any(|slot| plan.arm_path(slot.owner).any(|(id, _)| id == root))
}

pub(crate) fn lazy_parent(
    plan: &Plan,
    parent: Option<NodesId>,
    has_outlet: bool,
) -> Option<Window> {
    let p = parent?;
    if has_outlet && crate::resource::navigation_shell(plan, p) {
        return None;
    }
    crate::list_window::pitch(plan, p).filter(|w| w.lazy)
}

pub(super) fn parts(
    development: bool,
    selection: Selection,
    keep_baked: bool,
    mixed_items: bool,
    mixed_recycle: bool,
    retained: bool,
    (scoped, qualified_keys, scoped_ids): (bool, bool, bool),
) -> Result<(String, String), String> {
    let dev = when(development);
    let measured = when(selection.estimated);
    let lazy = when(selection.lazy);
    let recycle = when(selection.recycle);
    let discover = when(!development && selection.lazy);
    let recycle_guard = if mixed_recycle { "state.recycle&&" } else { "" };
    let lazy_scoped = when(selection.lazy && scoped);
    let slot_scope_drop = lazy_scoped(
        "if(slot._windowScope){scopeRetire(slot._windowScope,null);slot._windowScope=null;}",
    );
    let drop_node_scope = lazy_scoped(
        "if(node._windowScope){scopeRetire(node._windowScope,null);node._windowScope=null;}",
    );
    let close_scopes = format!(
        "{}{}",
        lazy_scoped("for(const s of state.slots.values())if(s._windowScope){scopeRetire(s._windowScope,null);s._windowScope=null;}"),
        recycle("state.pool.length=0;")
    );
    let clear_stub = lazy("windowClearStub(state.rows?.[i]);");
    let leave_slot = if selection.recycle {
        let work_leave =
            dev("const work=state.node.windowRowWork;work.positions++;work.removed++;");
        let unobs = measured("state.observer?.unobserve(s);");
        let s_scope = lazy_scoped(
            "if(s._windowScope){scopeRetire(s._windowScope,null);s._windowScope=null;}",
        );
        format!(
            "const s=slots.get(i);if(s&&{recycle_guard}s.firstElementChild){{{work_leave}{s_scope}{unobs}s.remove();slots.delete(i);s._windowItem=null;windowClearStub(state.rows?.[i]);state.pool.push(s);}}else windowRemoveSlot(state,i,s);"
        )
    } else {
        "windowRemoveSlot(state,i,slots.get(i));".into()
    };
    let enter_slot = if selection.recycle {
        format!(
            "let slot;if({recycle_guard}state.pool.length)slot=windowTakePool(state.pool,state,i);else{{const fragment=document.createDocumentFragment();patch(fragment,[windowSlot(state,i)]);slot=fragment.firstElementChild;}}"
        )
    } else {
        "const fragment=document.createDocumentFragment();patch(fragment,[windowSlot(state,i)]);const slot=fragment.firstElementChild;".into()
    };
    let patch_runtime = if selection.patch_items {
        crate::control_emission::parts(
            include_str!("list-window-patch.js"),
            &[
                // Until the first frame, the adopted rows can be anywhere in the list.
                ("keep-baked", pick(keep_baked, "!state.rows||")),
                ("patch-resolve", lazy("row=windowResolve(slot,row);")),
            ],
        )?
    } else {
        String::new()
    };
    let slot_children = if selection.lazy {
        "children:[windowResolve(null,row)]"
    } else {
        "children:[row]"
    };
    let slot_item = if mixed_items {
        format!("...(state.patchItems?{{windowItem:row}}:{{{slot_children}}})")
    } else if selection.patch_items {
        "windowItem:row".into()
    } else {
        slot_children.into()
    };
    let lazy_runtime = if selection.lazy {
        let scope = when(scoped);
        let ids = when(scoped_ids);
        let reuse = if selection.recycle {
            // Rebinding changes keys below the slot as well as on the rail.
            let reset = when(retained);
            crate::control_emission::parts(
                include_str!("list-window-reuse.js"),
                &[
                    ("style", dev(crate::mutation::BIND_STYLE)),
                    ("reset-node", reset("node._slots=null;")),
                    ("reset-slot", reset("slot._slots=null;")),
                ],
            )?
        } else {
            String::new()
        };
        let prefix = if qualified_keys {
            "const pre=parentKey&&parentKey!=='[]'?parentKey.slice(0,-1)+',['+regionId+',':'[['+regionId+',';"
        } else {
            "const pre='r'+regionId+':';"
        };
        let key = choose(
            qualified_keys,
            "nodeKey+pre+JSON.stringify(rk)+']]'",
            "nodeKey+pre+rk",
        );
        let mut runtime = crate::control_emission::parts(
            include_str!("list-window-lazy.js"),
            &[
                ("lazy-prefix", prefix),
                ("lazy-key", key),
                (
                    "page-window",
                    pick(selection.page_items_indexed.is_some(), "if(src.chain)return windowPageRows(src,keyFn,emitFn,site,nodeKey,regionId);"),
                ),
                (
                    "lazy-scope-open",
                    scope("const prev=routeSeen,scope=scopeNew();routeSeen=scope;"),
                ),
                (
                    "lazy-ids-open",
                    ids("$ids.push(rk);"),
                ),
                (
                    "lazy-ids-close",
                    ids("$ids.pop();"),
                ),
                (
                    "lazy-scope-close",
                    scope("routeSeen=prev;row._scope=scope;"),
                ),
                (
                    "lazy-scope-sync",
                    scope("if(slot&&slot._windowScope!==row._scope){scopeRetire(slot._windowScope,row._scope);slot._windowScope=row._scope;}"),
                ),
                (
                    "lazy-stub-clear",
                    scope("row._scope=null;"),
                ),
                ("lazy-reuse", &reuse),
            ],
        )?;
        if let Some(indexed) = selection.page_items_indexed {
            runtime.push_str(&crate::control_emission::parts(
                include_str!("list-window-pages.js"),
                &[
                    ("key-budget", &exact_plan::strings::MAX_STRING.to_string()),
                    ("lazy-prefix", prefix),
                    ("lazy-key", key),
                    ("page-item", choose(indexed, "[view.at(i),i]", "view.at(i)")),
                ],
            )?);
        }
        if selection.images {
            runtime.push_str(&crate::control_emission::parts(
                include_str!("list-window-images.js"),
                &[(
                    // No slot owns the scope yet, so take and drop its references together.
                    "release-scope",
                    scope("scopeRetire(null,row._scope);scopeRetire(row._scope,null);"),
                )],
            )?);
        }
        runtime
    } else {
        String::new()
    };
    let pool = if mixed_recycle {
        "recycle:row.windowRecycle,pool:[],"
    } else {
        pick(selection.recycle, "pool:[],")
    };
    let source = crate::control_emission::parts(
        include_str!("list-window.js"),
        &[
            ("recycle-selection", pool),
            ("close-scopes", &close_scopes),
            (
                "discover-open",
                discover("if(!(rows._same&&before._same===rows._same)){"),
            ),
            ("discover-close", discover("}")),
            ("slot-scope-drop", slot_scope_drop),
            ("clear-stub", clear_stub),
            ("leave-slot", &leave_slot),
            ("enter-slot", &enter_slot),
            (
                "pool-drain",
                recycle("while(state.pool.length>6)patch(state.pool.pop(),[]);"),
            ),
            ("drop-node-scope", drop_node_scope),
            ("item-runtime", &patch_runtime),
            ("slot-item", &slot_item),
        ],
    )?;
    Ok((source, lazy_runtime))
}

#[cfg(test)]
mod tests {
    use super::Selection;
    use crate::plan::Plan;

    #[test]
    fn page_windows_select_only_complete_projections_with_local_keys() {
        let source = r#"type Page = { items: number[64], after: number? }
component App:
  state offset = 0
  resource feed = read(cursor)
    pages cursor: number
    next page => page.after
    limit 10
    as shape Page
  derive rows = feed.map(page => page.items).flat()
  view:
    list listStyle="none" virtualized=true height=96 width=120:
      for item, i in SUBJECT key=KEY:
        view height=24 testId=`row-${i}`
"#;
        for (subject, key, field) in [
            ("rows", "item", Some(0)),
            ("rows", "(i + 1)", Some(0)),
            ("rows", "item.toString()", Some(0)),
            ("feed.map(page => page.items).flat()", "item", Some(0)),
            ("feed", "i", Some(-1)),
            ("rows.slice(0, rows.length)", "item", None),
            ("rows", "(offset + i)", None),
        ] {
            let source = source.replace("SUBJECT", subject).replace("KEY", key);
            let compiled = contract::compile(&source).unwrap();
            let plan = Plan::new(&compiled);
            plan.facts.flat_view.set(true);
            let mut census = crate::census::Census::default();
            let region = &plan.regions[0];
            let rows =
                crate::resource::children(&plan, region.parent, region.arm, &mut census).unwrap();
            assert_eq!(
                census.list_windows.page_items_indexed,
                field.map(|_| true),
                "{source}"
            );
            if let Some(field) = field {
                assert!(
                    rows.starts_with(&format!("windowEach(pageView(resources[0],{field}),")),
                    "{rows}"
                );
            }
        }
        let (declarations, _) = source.split_once("  view:").unwrap();
        for key in ["(item + outer)", "outerIndex"] {
            let nested = format!(
                r#"{declarations}  view:
    column:
      for outer, outerIndex in [1, 2] key=outer:
        list listStyle="none" virtualized=true height=96 width=120:
          for item in rows key={key}:
            view height=24
"#
            );
            let compiled = contract::compile(&nested).unwrap();
            let plan = Plan::new(&compiled);
            let window = crate::list_window::windows(&plan).values().next().unwrap();
            assert!(!window.item_only_key, "{nested}");
        }
    }

    #[test]
    fn page_windows_key_and_discover_only_the_appended_rows() {
        let selection = Selection {
            element: true,
            proven: true,
            lazy: true,
            page_items_indexed: Some(true),
            ..Selection::default()
        };
        let runtime = super::super::runtime(
            true,
            (false, false),
            false,
            selection,
            Default::default(),
            false,
            false,
            (false, false, false),
        )
        .unwrap();
        let check = r#"
const node={windowRowWork:{discovered:0}};
const state={keys:new Map(),slots:new Map(),rail:{style:{}},queue(){}};
windowLists.set(node,state);
let reads=0,keys=0,values=[],chain={},version={};
const key=([item])=>{keys++;return item;};
const row=([item,i],rk,site)=>[{text:[item,i,site[1]].join('/')}];
function draft(extra, label='ok'){
  const items=values.concat(extra),next={};
  const src={chain,version:next,previous:version,length:items.length,at(i){reads++;return items[i]}};
  return {items,next,rows:windowEach(src,key,row,['',label],'n1',2,1)};
}
function commit({items,next,rows},work){
  windowRows(node,{windowPitch:24,children:rows});
  if(reads!==work||keys!==work||node.windowRowWork.discovered!==work)throw Error('retained prefix visited');
  reads=keys=node.windowRowWork.discovered=0;
  values=items;version=next;
  if(state.keys.size!==values.length)throw Error('missing keys');
  return rows;
}
const first=commit(draft([0,1,2]),3);
const unchanged={chain,version,previous:null,length:first.length,at(){throw Error('same version read')}};
const same=windowEach(unchanged,key,row,['','same'],'n1',2,1);
windowRows(node,{windowPitch:24,children:same});
if(windowResolve(null,same[1]).text!=='1/1/same')throw Error('same version kept the old site');
const rejected=draft([1,7,8]);
reads=keys=0;
const second=commit(draft([1,3],'new'),2);
if(first.length!==3||first[3]||first.at(-1).key!=='n1r2:2:0')throw Error('old window changed');
if(second[3].key!=='n1r2:1:1'||second[4].key!=='n1r2:3:0')throw Error('rejected draft leaked into ordinal counts');
if(windowResolve(null,first[1]).text!=='1/1/ok'||windowResolve(null,second[1]).text!=='1/1/new')throw Error('stale site');
commit(draft([]),0);
for(let i=2;i<10;i++)commit(draft([i+2,i+3]),2);
chain={};values=[];version=null;
const fresh=commit(draft([1]),1);
if(fresh[0].key!=='n1r2:1:0'||state.keys.size!==1)throw Error('refresh retained the old keys');
const table=fresh._page;
if(table.bytes!==24)throw Error('numeric key charge');
commit(draft(['é🛒']),1);
if(table.bytes!==54)throw Error('UTF-8 key charge');
draft(['discard']);
reads=keys=0;
if(table.bytes!==54)throw Error('discarded draft charged');
table.bytes=limit-23;
let trap;
try{draft([2]);}catch(error){trap=error.message;}
if(trap!=='ValueTooLarge'||table.bytes!==limit-23||table.entries.length!==2)throw Error('prefix budget');
reads=keys=0;
table.bytes=limit-24;
commit(draft([2]),1);
if(table.bytes!==limit)throw Error('exact key budget');
"#;
        for (seed, code) in [
            ("", runtime.clone()),
            (
                "rescan",
                runtime.replace("rows._publish?.(before)??0", "(rows._publish(before),0)"),
            ),
            ("ordinals", runtime.replace("counts.get(id)??0", "0")),
            ("length", runtime.replace("i<0||i>=length", "i<0")),
            (
                "budget",
                runtime.replace("let bytes=table.bytes", "let bytes=0"),
            ),
        ] {
            let output = std::process::Command::new("bun")
                .args([
                    "-e",
                    &format!(
                        "const r={{addEventListener(){{}}}},limit={};{}{code}{check}",
                        exact_plan::strings::MAX_STRING,
                        crate::resource::sources::page_helpers(false)
                    ),
                ])
                .output()
                .unwrap();
            assert_eq!(
                output.status.success(),
                seed.is_empty(),
                "{seed}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn stateless_virtual_list_admits_lazy_and_recycle_while_controls_refuse_recycle() {
        let routed = r##"
routes nav:
  tab feed "/"
  tab other "/other"
  notfound

type Item = { id: string, title: string }

source fetchItems() -> Item[100]:
  url "http://127.0.0.1:8787/items"

component App:
  resource items = fetchItems() as shape Item[100] else empty()
  state liked = "|"
  action toggle(id: string):
    liked = liked == "|" ? `|${id}|` : "|"
  view:
    column width="100%" height="100%":
      list virtualized=true flex=1 min-height=0 width="100%" estimated-item-height=120 listStyle="none" testId="list":
        for item in items key=item.id:
          Row(item=item, active=liked.includes(item.id), onToggle=toggle)

component Row:
  props:
    item: Item
    active: bool
    onToggle: action
  view:
    column width="100%" padding=8:
      text item.title
      button appearance="none" press=onToggle(item.id):
        text (active ? "On" : "Off")
"##;
        let window = |source: &str| {
            let compiled = contract::compile(source).unwrap();
            let plan = Plan::new(&compiled);
            (0..plan.nodes.len())
                .find_map(|i| crate::list_window::pitch(&plan, exact_plan::NodesId(i as u32)))
                .expect("window admitted")
        };
        let targets = routed.replace("text item.title", "text item.title id=item.id");
        for (source, fragments) in [(routed, false), (targets.as_str(), true)] {
            let w = window(source);
            assert_eq!(w.fragments, fragments);
            assert!(w.lazy, "stateless rows must be lazy");
            assert!(w.recycle, "control-free rows must admit slot recycling");
            assert!(w.item_only_key, "item.id key must be item-only");
        }

        let html = crate::expr_tests::build(routed).unwrap();
        for helper in ["windowEach(", "windowTakePool("] {
            assert!(html.contains(helper), "missing {helper}");
        }

        // Seeded check: adding a native checkbox control disables slot recycling while keeping lazy evaluation.
        let with_control = routed.replace(
            "text item.title",
            "input type=\"checkbox\" checked=active aria-label=\"Check\"\n      text item.title",
        );
        let w2 = window(&with_control);
        assert!(w2.lazy, "control row still admits lazy evaluation");
        assert!(!w2.recycle, "control row must refuse slot recycling");
    }
}
