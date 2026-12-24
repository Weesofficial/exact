//! Browser commands validate their declared target before a turn commits.
use crate::control_emission::choose;
use crate::control_emission::optional;
use crate::events::Template;
use crate::plan::Plan;
use crate::projection::props::{self, idref};
use exact_plan::{ActionsId, Code, EventKind, Opcode};
use std::{cell::Cell, collections::BTreeSet, rc::Rc};

const ROWS: &[(&str, &str)] = &[("showModal", "dialog"), ("close", "dialog")];
/// The dialog transaction's helper, in order. A part marked `true` is the popover stack: it
/// records each auto and hint popover as it opens, saves the open ones before the turn's first
/// `showModal()` hides them, and reopens them when the turn is refused. Only a page that can hold
/// an open popover (`popovers`) ships it.
const HELPER: [(bool, &str); 11] = [
    (false, "let dialogCommands=[],dialogBusy=0;"),
    (true, "const pStack=new Map();document.addEventListener('beforetoggle',e=>{const t=e.target;if(t?.popover&&t.popover!=='manual'){pStack.delete(t);if(e.newState==='open'){pStack.set(t,e.source??null);queueMicrotask(()=>{if(!t.isConnected||!t.matches(':popover-open'))pStack.delete(t);});}}},true);"),
    (false, "function prepareDialogs(o"),
    (true, ",p"),
    (false, "){const list=dialogCommands.splice(0).map(id=>{const e=[...r.querySelectorAll('[id]')].find(e=>e.id===id);if(!e||typeof e.showModal!=='function')throw Error('showModal target '+id+' needs a live dialog');return e;});for(const e of list)if(!e.matches(':modal')){"),
    (true, "if(!o.length&&globalThis.CSS?.supports?.('selector(:popover-open)')){const seen=new Set();for(const [q,s]of [...pStack])if(!q.isConnected||!q.matches(':popover-open'))pStack.delete(q);else if(q.popover!=='manual'){seen.add(q);p.push([q,s]);}for(const q of document.querySelectorAll('[popover]:popover-open'))if(q.popover!=='manual'&&!seen.has(q))p.push([q,undefined]);}"),
    (false, "const w=e.open;if(!w)o.push(e);e.showModal();}}function reconcileDialogs(o){const e=[...o].reverse().find(d=>d?.open);if(!e)return;if(e.hasAttribute('autofocus')){if(document.activeElement!==e)try{e.focus({preventScroll:true});}catch{}if(document.activeElement===e)return;}const ok=c=>{const x=c.closest('[inert]');return !x||!e.contains(x);};const seq=[...e.querySelectorAll(':is(input:not([type=hidden]),button,select,textarea,a[href],area[href],iframe,audio[controls],video[controls],summary,[contenteditable]:not([contenteditable=\"false\"]),[tabindex]):not(:disabled)')].filter(c=>{const ti=c.getAttribute('tabindex');return ti===null||!(parseInt(ti,10)<0);});for(const c of [...e.querySelectorAll('[autofocus]:not(:disabled)'),...seq]){if(!ok(c))continue;if(document.activeElement===c)return;try{c.focus({preventScroll:true});}catch{}if(document.activeElement===c)return;}if(document.activeElement!==e)try{e.focus({preventScroll:true});}catch{}}function closeDialogs(o){for(let i=o.length;i--;)if(o[i].open)try{o[i].close();}catch{}}function restoreDialogs(f"),
    (true, ",p"),
    (false, "){"),
    (true, "p.sort((a,b)=>(a[0].popover==='hint')-(b[0].popover==='hint'));let prev=null;for(const [q,s]of p)try{if(q.isConnected&&!q.matches(':popover-open')){if(s===null)q.showPopover();else if(s?.isConnected)q.showPopover({source:s});else if(prev?.isConnected)q.showPopover({source:prev});else q.showPopover();}if(q.isConnected&&q.matches(':popover-open')&&q.popover!=='hint')prev=q;}catch{}"),
    (false, "if(f?.isConnected&&document.activeElement!==f)try{f.focus({preventScroll:true});}catch{}}"),
];

#[derive(Default)]
pub(crate) struct Selection {
    browser: bool,
    dialog: bool,
    close_dialog: bool,
    defer_dialog: bool,
    field_dialog: bool,
    replayed_window: bool,
    pub(crate) focus: bool,
    select_text: bool,
    request_fullscreen: bool,
    exit_fullscreen: bool,
    reveal: bool,
    seek: bool,
    geometry: bool,
    range: bool,
    popover: bool,
    pub(crate) context: bool,
    pub(crate) picture: bool,
    element_command: bool,
    pub(crate) fields: bool,
    pub(crate) field_command: Cell<bool>,
    pub(crate) block_moves: Cell<bool>,
    outbound: bool,
    blur: bool,
    event_commands: bool,
    module_command: bool,
    pub(crate) scheme: bool,
    pub(crate) locale: bool,
    pub(crate) root_font: bool,
    haptic: bool,
    pub window: bool,
    pub(crate) open_window: bool,
    /// True only when a synchronous user-input handler reaches a command requiring
    /// transient user activation (e.g. `openWindow` / `focus`), which a held,
    /// asynchronously replayed click under `data_split` cannot satisfy (`LLP 1243.001` D4).
    activation_gated_handler: bool,
    pub(crate) post_message: bool,
    pub(crate) game_message: bool,
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    let selection = selected(plan);
    selection.browser || selection.scheme || selection.locale
}
pub(crate) fn browser(plan: &Plan) -> bool {
    selected(plan).browser
}
/// Whether a synchronous handler reaches an activation-requiring browser command
/// (`openWindow` / `focus`). `showModal` requires no transient user activation under the
/// HTML Living Standard and mutation completion turns run without user activation.
pub(crate) fn requires_sync_activation(plan: &Plan) -> bool {
    selected(plan).activation_gated_handler
}

/// The event commands `action` can run, itself or through the actions a component receives.
fn event_commands<'a>(plan: &'a Plan, action: ActionsId) -> BTreeSet<&'a str> {
    let mut names = BTreeSet::new();
    if !selected(plan).event_commands {
        return names;
    }
    let (mut seen, mut pending) = (BTreeSet::new(), vec![action]);
    while let Some(action) = pending.pop() {
        for target in plan.action_targets(vec![action]) {
            if !seen.insert(target.0) {
                continue;
            }
            for i in crate::active::walk(plan, vec![plan.action(target).body]) {
                match i.op {
                    Opcode::CallActionProp => pending.push(ActionsId(i.args[0] as u32)),
                    Opcode::Command => {
                        let name = plan.str(exact_plan::StrId(i.args[0] as u32));
                        if matches!(name, "preventDefault" | "stopPropagation") {
                            names.insert(name);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    names
}

/// The event argument of a component's callback, when `action` acts on the event. The
/// handler's kind must admit the command, as it must for an action on the element itself.
pub(crate) fn callback_event(
    plan: &Plan,
    action: ActionsId,
    handler: Option<EventKind>,
) -> Result<Option<String>, String> {
    let names = event_commands(plan, action);
    let refused = |name: &&&str| handler.is_some_and(|event| !admits(event, name));
    match names.iter().find(refused) {
        Some(name) => Err(unlowered(name)),
        None => Ok((!names.is_empty()).then(|| "e".to_owned())),
    }
}

/// Whether a handler of this kind can run the event command.
fn admits(event: EventKind, name: &str) -> bool {
    use EventKind as E;
    crate::events::keyboard(event)
        || matches!(
            event,
            E::Contextmenu | E::Press | E::Pointerdown | E::Pointerup | E::Pointermove
        )
        || name == "preventDefault" && matches!(event, E::Wheel | E::Cancel | E::Beforeunload)
}

fn unlowered(name: &str) -> String {
    format!(
        "browser Command {name} needs its declared web lowering; use a supported browser command"
    )
}

#[derive(Clone)]
pub(crate) struct HandlerSite {
    pub(crate) event: exact_plan::EventKind,
    node: usize,
    body: Code,
    captures_row: Rc<Cell<bool>>,
}

pub(crate) fn handler_body(
    plan: &Plan,
    census: &mut crate::census::Census,
    scope: &crate::expr::Scope,
    handler: exact_plan::HandlersId,
    node: exact_plan::NodesId,
    site: &str,
) -> (String, bool) {
    // An input that the plan runs as a press still delivers the input's event.
    let handler = &plan.handlers[handler.0 as usize];
    if let Some((_, index)) = plan.component_action_prop(handler.action) {
        let event = callback_event(plan, handler.action, Some(handler.event));
        let event = event.unwrap_or_else(|why| {
            census.refuse(site, why);
            None
        });
        let count = plan.action(handler.action).params.len;
        let args = (0..count).map(|i| format!("p{i}")).chain(event);
        let args = crate::resource::comma(args);
        return (format!("$f[{index}]({args});"), false);
    }
    let command_scope = browser(plan).then(|| {
        let mut command_scope = if handler.args.len != 0 {
            scope.with_command_args(handler.args)
        } else {
            scope.clone()
        };
        command_scope.command_site = Some(HandlerSite {
            event: handler.event,
            node: node.0 as usize,
            body: plan.action(handler.action).body,
            captures_row: Rc::default(),
        });
        command_scope
    });
    let body = census.action_expression(
        plan,
        handler.action,
        command_scope.as_ref().unwrap_or(scope),
        site,
    );
    let captures_row = command_scope
        .and_then(|scope| scope.command_site)
        .is_some_and(|site| site.captures_row.get());
    (body, captures_row)
}

fn command_roots(plan: &Plan) -> Vec<Code> {
    if plan.facts.cold_region.is_some() {
        return crate::regions::codes(plan);
    }
    let mut roots = crate::active::handler_roots(plan, |_| true);
    let replies = plan.mutation_actions();
    let timers = plan.timers.iter().map(|t| t.action);
    let actions = replies.chain(timers).chain(plan.facts.replies.actions());
    roots.extend(actions.map(|id| plan.action(id).body));
    roots
}

pub(crate) fn reaches_command(plan: &Plan, name: &str) -> bool {
    reached(plan, command_roots(plan)).any(|op| op == name)
}

pub(crate) fn selected<'a>(plan: &'a Plan) -> &'a Selection {
    plan.facts.commands.get_or_init(|| {
        let roots = command_roots(plan);
        let mut seen = Selection {
            // Defer when a handler can navigate and open a dialog in the same turn.
            // A separate navigation button must not disable dialog rollback.
            defer_dialog: plan.view_handlers().any(|h| h.event == EventKind::Close)
                || plan.router.is_some_and(|router| {
                    roots.iter().any(|&body| {
                        reached(plan, vec![body]).any(|op| op == "showModal")
                            && crate::active::access(plan, body, Opcode::StoreSlot)
                                .contains(&router.0)
                    })
                }),
            ..Default::default()
        };
        seen.context = crate::plan::has_prop(
            plan.view_bindings(),
            exact_kernel_style::PropId::ContextPopover,
        );
        for instruction in crate::active::walk(plan, roots) {
            if instruction.op == Opcode::Call {
                use exact_plan::Stdlib;
                match Stdlib::from_wire(instruction.args[0] as u8) {
                    Some(Stdlib::Frame | Stdlib::Measure) => seen.geometry = true,
                    Some(Stdlib::RangeFrame) => seen.range = true,
                    Some(Stdlib::QuerySelectorAll) => seen.browser = true,
                    _ => {}
                }
            }
            if instruction.op != Opcode::Command {
                continue;
            }
            let name = plan.str(exact_plan::StrId(instruction.args[0] as u32));
            seen.seek |= instruction.args[1] == 7 && name == "scrollIntoView";
            match name {
                "setMode" => seen.window = true,
                "setScheme" => seen.scheme = true,
                "setLocale" => seen.locale = true,
                "openWindow" => seen.open_window = true,
                "postMessage" if plan.facts.worlds.enabled() => seen.post_message = true,
                "sendGameMessage" => seen.game_message = true,
                _ if plan.facts.modules.has_command(name) => {
                    seen.module_command = true;
                    seen.browser = true;
                }
                _ => {
                    seen.browser = true;
                    seen.popover |= matches!(name, "showPopover" | "hidePopover" | "togglePopover");
                    seen.module_command |= name == "saveFile";
                    seen.element_command |=
                        matches!(name, "scrollBy" | "setSelectionRange" | "showPicker");
                    seen.picture |=
                        matches!(name, "requestPictureInPicture" | "exitPictureInPicture");
                    seen.focus |= name == "requestPictureInPicture";
                    seen.outbound |= matches!(name, "openURL" | "share");
                    seen.fields |= matches!(name, "format" | "setRangeText");
                    seen.dialog |=
                        !plan.facts.mounted_refs && matches!(name, "showModal" | "close");
                    seen.close_dialog |= name == "close";
                    seen.request_fullscreen |= name == "requestFullscreen";
                    seen.exit_fullscreen |= name == "exitFullscreen";
                    seen.reveal |= name == "scrollIntoView";
                    seen.select_text |= name == "selectText";
                    seen.focus |= name == "focus"
                        || seen.select_text
                        || seen.reveal
                        || seen.request_fullscreen;
                    seen.blur |= name == "blur";
                    seen.root_font |= name == "setRootFontSize";
                    seen.haptic |= name == "haptic";
                    seen.event_commands |= matches!(name, "preventDefault" | "stopPropagation");
                }
            }
        }
        seen.focus |= seen.context
            || plan.facts.mounted_refs
            || seen.geometry
            || seen.range
            || seen.popover
            || seen.element_command
            || seen.fields;
        seen.browser |= seen.focus;
        if plan.router.is_some() && (seen.dialog || seen.open_window) {
            let fields = |e| matches!(e, EventKind::Blur | EventKind::Change);
            for command in routed_commands(plan, fields) {
                seen.field_dialog |= seen.dialog && command == "showModal";
                seen.replayed_window |= command == "openWindow";
            }
            if seen.open_window && !seen.replayed_window {
                seen.replayed_window = routed_commands(plan, |e| e == EventKind::Navigate)
                    .any(|name| name == "openWindow");
            }
        }
        let sync_handler_codes = crate::active::handler_roots(plan, |e| {
            matches!(e, EventKind::Press | EventKind::Submit)
        });
        seen.activation_gated_handler = reached(plan, sync_handler_codes).any(|name| {
            !matches!(
                name,
                "setMode"
                    | "setScheme"
                    | "setLocale"
                    | "setRootFontSize"
                    | "haptic"
                    | "showModal"
                    | "close"
                    | "exitFullscreen"
                    | "blur"
                    | "scrollIntoView"
            )
        });
        seen
    })
}
fn reached<'a>(plan: &'a Plan, codes: Vec<Code>) -> impl Iterator<Item = &'a str> {
    crate::active::walk(plan, codes)
        .into_iter()
        .filter(|i| i.op == Opcode::Command)
        .map(|i| plan.str(exact_plan::StrId(i.args[0] as u32)))
}
pub(crate) fn handles_key(plan: &Plan, handler: &exact_plan::HandlersRow) -> bool {
    crate::events::keyboard(handler.event)
        && (crate::events::key_record(plan, handler)
            || !event_commands(plan, handler.action).is_empty())
}

pub(crate) fn dialog_command(plan: &Plan, i: &exact_plan::bytecode::Instruction) -> bool {
    !plan.facts.mounted_refs
        && i.op == Opcode::Command
        && matches!(
            plan.str(exact_plan::StrId(i.args[0] as u32)),
            "showModal" | "close"
        )
}

pub(crate) struct DialogRows {
    ids: std::collections::BTreeMap<usize, String>,
    handlers: std::collections::BTreeSet<u32>,
    copies: Option<std::sync::Arc<[idref::ComponentCopy]>>,
}

pub(crate) fn prove_row_ids(plan: &Plan) {
    if !selected(plan).dialog {
        return;
    }
    let rows = plan
        .facts
        .view
        .dialog_rows
        .get_or_init(|| dialog_rows(plan));
    plan.facts.dialog_row_ids.replace(rows.ids.clone());
    plan.facts
        .dialog_row_handlers
        .replace(rows.handlers.clone());
    if let Some(copies) = &rows.copies {
        plan.facts.dialog_copies.get_or_init(|| copies.clone());
    }
}

// Only the compiled arms and component copies determine which handlers
// capture a row. Each document still assigns IDs to its mounted instances.
fn dialog_rows(plan: &Plan) -> DialogRows {
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.dialog_row_scans);
    let mut proof = Plan::new(plan);
    #[cfg(test)]
    {
        proof.facts.publication_work = plan.facts.publication_work.clone();
    }
    proof.idref_sources = plan.idref_sources;
    // These declarations only contribute target identities. Reuse the same
    // derive calls and lazy conditions as the live view during the proof.
    proof.facts.derive_cache.set(true);
    let mut handlers = std::collections::BTreeSet::new();
    for (site, node) in proof.view_nodes() {
        if node.handlers.len == 0 || !idref::repeated_site(&proof, site) {
            continue;
        }
        let mut scope = crate::expr::Scope::at_arm(&proof, node.arm);
        scope.turns = true;
        for id in node.handlers.iter() {
            let handler = proof.handler(id);
            let body = proof.action(handler.action).body;
            if !body_shows_dialog(&proof, body) {
                continue;
            }
            let mut scope = scope.with_command_args(handler.args);
            let captures_row = Rc::new(Cell::new(false));
            scope.command_site = Some(HandlerSite {
                event: handler.event,
                node: site,
                body,
                captures_row: captures_row.clone(),
            });
            let _ = crate::expr::collect_with_sites(&proof, body, &scope);
            if captures_row.get() {
                handlers.insert(id.0);
            }
        }
    }
    DialogRows {
        ids: proof.facts.dialog_row_ids.into_inner(),
        handlers,
        copies: proof.facts.dialog_copies.into_inner(),
    }
}

fn body_shows_dialog(plan: &Plan, body: Code) -> bool {
    exact_plan::bytecode::instructions(plan.code(body))
        .flatten()
        .any(|i| dialog_command(plan, &i))
}

fn routed_commands<'a>(
    plan: &'a Plan,
    include: impl Fn(EventKind) -> bool,
) -> impl Iterator<Item = &'a str> {
    let roots = plan
        .handlers
        .iter()
        .filter(|h| include(h.event))
        .map(|h| h.action)
        .collect();
    let bodies = plan
        .action_targets(roots)
        .into_iter()
        .map(|id| plan.action(id).body);
    reached(plan, bodies.collect())
}

fn can_remove_dialog(plan: &Plan, body: Code, dialog: usize) -> bool {
    let writes = crate::active::access(plan, body, Opcode::StoreSlot);
    if writes.is_empty() {
        return false;
    }
    let inputs = idref::arms(plan, dialog)
        .into_iter()
        .flat_map(|arm| {
            let region = plan.region(plan.arm(arm).region);
            [region.subject, region.key]
        })
        .collect();
    plan.any_instruction(inputs, |op| {
        op.op == Opcode::LoadSlot && writes.contains(&(op.args[0] as u32))
    })
}

pub(crate) fn lower(
    plan: &Plan,
    name: &str,
    args: &[String],
    handler: Option<&HandlerSite>,
    callback: bool,
) -> Result<String, String> {
    if name == "setScheme" {
        let [value] = args else {
            return Err("setScheme needs light, dark or system".into());
        };
        return Ok(format!("chooseScheme({value});"));
    }
    if name == "setLocale" {
        let [tag] = args else {
            return Err("setLocale needs one language tag".into());
        };
        return Ok(format!("setLocale({tag});"));
    }
    if name == "setMode" {
        let [axis, value] = args else {
            return Err("setMode needs an axis and a value".into());
        };
        return Ok(crate::window_mode::setter(plan, axis, value));
    }
    if name == "openWindow" {
        return match args {
            [url] => Ok(format!("routeOpenWindow({url});")),
            [url, reuse] => Ok(format!("routeOpenWindow({url},{reuse});")),
            _ => Err("openWindow needs a url and optional reuse flag".into()),
        };
    }
    if name == "sendGameMessage" {
        return crate::world::send(plan, args);
    }
    if name == "postMessage" && plan.facts.worlds.enabled() {
        let [text, target] = args else {
            return Err("postMessage needs a command string and a surface target".into());
        };
        return Ok(format!(
            "browserCommands.push([worldPost,{text},{target}]);"
        ));
    }
    if let Some(call) = plan.facts.modules.command(plan, name, args)? {
        return Ok(format!("browserCommands.push([moduleCommand,[{call}]]);"));
    }
    // Timer and mutation continuations can run outside any mounted row.
    let key = choose(handler.is_some(), "k", "typeof k==='string'?k:null");
    let target_command = |apply: &str| {
        format!(
            "browserCommands.push([{apply},['{name}',{}],{key}]);",
            args.join(",")
        )
    };
    match (name, args) {
        ("requestPictureInPicture", [id]) => {
            crate::media::picture_target(plan, handler.map(|site| site.node), id)?;
            return Ok(format!(
                "browserCommands.push([requestPicture,{id},{key}]);"
            ));
        }
        ("requestPictureInPicture", _) => {
            return Err(
                "Use requestPictureInPicture(id) for video. Remove the image window options."
                    .into(),
            )
        }
        ("exitPictureInPicture", []) => {
            if !plan
                .view_nodes()
                .any(|(site, node)| crate::media::url_video(plan, site, &node))
            {
                return Err("Use exitPictureInPicture() on a page with a video.".into());
            }
            return Ok("browserCommands.push([exitCurrentPicture]);".into());
        }
        ("openURL", [url]) => {
            return Ok(format!(
                "browserCommands.push([outbound,['openURL',null,null,{url}]]);"
            ))
        }
        ("share", [title, text, url, files]) if files == "null" => {
            return Ok(format!(
                "browserCommands.push([outbound,['share',{title},{text},{url}]]);"
            ))
        }
        ("share", _) => return Err("Web share accepts title, text and url. Remove files.".into()),
        ("copyText", _) => {
            return Err("`copyText(value)` needs the `clipboard.write` grant in app.json.".into())
        }
        ("preventDefault" | "stopPropagation", [])
            if handler.is_some_and(|site| admits(site.event, name)) =>
        {
            return Ok(format!("browserCommands.push([()=>e.{name}()]);"));
        }
        // A timer can also run a component's callback, then without an event.
        ("preventDefault" | "stopPropagation", []) if callback => {
            return Ok(format!("browserCommands.push([()=>e?.{name}()]);"));
        }
        ("preventDefault" | "stopPropagation", []) if handler.is_none() => {
            return Ok(";".into());
        }
        ("showPopover" | "togglePopover", [_, _]) | ("hidePopover", [_]) => {
            return Ok(target_command("popoverCommand"));
        }
        ("showModal" | "close", [_]) if plan.facts.mounted_refs => {
            return Ok(target_command("mountedDialog"));
        }
        ("saveFile", [_, path, file])
            if plan.facts.modules.file_picker || plan.facts.app_module.has_owned_sources() =>
        {
            return Ok(format!(
                "browserCommands.push([moduleCommand,['app','saveFile',[{path},{file}]]]);"
            ));
        }
        ("format", [id, command] | [id, command, _]) => {
            if let Some(direction) = serde_json::from_str::<String>(command)
                .ok()
                .and_then(|name| exact_markdown::BlockMove::command(&name))
            {
                if args.len() != 2 || !plan.facts.replies.markdown_editor {
                    return Err(format!(
                        "Use format(id, {command}) with a Markdown textarea."
                    ));
                }
                selected(plan).block_moves.set(true);
                let down = direction == exact_markdown::BlockMove::Down;
                return Ok(format!("queueBlockMove({id},{key},{down});"));
            }
            selected(plan).field_command.set(true);
            return Ok(target_command("fieldCommand"));
        }
        ("setRangeText", [_, _] | [_, _, _, _] | [_, _, _, _, _]) => {
            selected(plan).field_command.set(true);
            return Ok(target_command("fieldCommand"));
        }
        ("showPicker", [_])
        | ("scrollBy", [_, _, _])
        | ("setSelectionRange", [_, _, _] | [_, _, _, _]) => {
            return Ok(target_command("elementCommand"));
        }
        ("scrollIntoView", [_, _, _, _, _, row, _]) if row == "null" => {
            return Ok(format!(
                "browserCommands.push([seekByKey,[{}],{key}]);",
                args.join(",")
            ));
        }
        ("scrollIntoView", [id, block, inline, behavior]) => {
            if let Ok(target) = serde_json::from_str::<String>(id) {
                crate::focus::validate(plan, handler.map(|site| site.node), &target, name)?;
            }
            return Ok(format!(
                "browserCommands.push([revealById,[{id},{block},{inline},{behavior}],{key}]);"
            ));
        }
        ("focus" | "selectText" | "requestFullscreen", [id]) => {
            if let Ok(target) = serde_json::from_str::<String>(id) {
                crate::focus::validate(plan, handler.map(|site| site.node), &target, name)?;
            }
            return Ok(format!("browserCommands.push([{name}ById,{id},{key}]);"));
        }
        ("exitFullscreen", []) => return Ok("browserCommands.push([leaveFullscreen]);".into()),
        ("setRootFontSize", [value]) => {
            return Ok(format!("browserCommands.push([setRootFontSize,{value}]);"));
        }
        ("haptic", [kind]) => return Ok(format!("browserCommands.push([hapticCue,{kind}]);")),
        ("blur", []) => return Ok("browserCommands.push([blurActive]);".into()),
        ("blur", [id]) => return Ok(format!("browserCommands.push([blurActive,{id}]);")),
        ("focus" | "selectText", _) => {
            return Err(format!("browser Command {name} needs one element id"))
        }
        ("blur", _) => return Err("browser Command blur takes at most one element id".into()),
        _ => {}
    }
    let Some((_, tag)) = ROWS.iter().find(|(command, _)| *command == name) else {
        return Err(unlowered(name));
    };
    let [argument] = args else {
        return Err(format!("browser Command {name} needs one target id"));
    };
    let target: String = serde_json::from_str(argument)
        .map_err(|_| format!("browser Command {name} needs a constant target id. Pass a literal id or a component prop that expands to one."))?;
    let dialog = idref::command_target(plan, handler.map(|site| site.node), &target, tag, name)?;
    let apply = choose(name == "close", "closeBrowserDialog", "openBrowserDialog");
    if dialog.scoped {
        let handler = handler.ok_or_else(|| {
            format!("browser Command {name} in a dialog copy needs its own handler")
        })?;
        if can_remove_dialog(plan, handler.body, dialog.site) {
            let operation = choose(name == "close", "closing", "opening");
            return Err(format!("browser Command {name} target {target:?} may be removed by this handler. Keep its arm and row unchanged while {operation} it."));
        }
        plan.facts.scoped_dialog.set(true);
        let id = if idref::repeated_site(plan, dialog.site) {
            handler.captures_row.set(true);
            plan.facts
                .dialog_row_ids
                .borrow_mut()
                .insert(dialog.site, target.clone());
            idref::instance_id(plan, handler.node, dialog.site, &target)
        } else {
            argument.clone()
        };
        return Ok(format!("browserCommands.push([{apply},{id},true]);"));
    }
    plan.facts.unscoped_dialog.set(true);
    Ok(if selected(plan).ordered() {
        format!("browserCommands.push([{apply},{argument}]);")
    } else {
        format!("dialogCommands.push({argument});")
    })
}

/// An authored context handler stops propagation. Open its menu after its turn
/// commits, using the target the turn may have just mounted.
pub(crate) fn menu_turn(plan: &Plan, event: exact_plan::EventKind, turn: String) -> String {
    if event == exact_plan::EventKind::Contextmenu && selected(plan).context {
        format!("if({turn}==='Accepted')contextPopover(e)")
    } else {
        turn
    }
}

impl Selection {
    fn departing_dialog(&self, plan: &Plan) -> bool {
        self.field_dialog && plan.facts.route_blur.get()
    }

    pub(crate) fn queues_window(&self, plan: &Plan, data_module: bool) -> bool {
        self.replayed_window && (plan.facts.route_blur.get() || crate::regions::redirects(plan))
            || self.open_window
                && (data_module
                    || !plan.route_guards.is_empty() && crate::routes::operations(plan).reset)
    }

    fn ordered(&self) -> bool {
        self.focus
            || self.blur
            || self.picture
            || self.exit_fullscreen
            || self.outbound
            || self.event_commands
            || self.post_message
            || self.game_message
            || self.module_command
            || self.root_font
            || self.locale
            || self.haptic
            || self.close_dialog
            || self.dialog && self.defer_dialog
    }
}

pub(crate) fn share_dialog_copies(plan: &Plan, authored: Option<&Plan>) -> Result<(), String> {
    if let Some(authored) = authored.filter(|_| selected(plan).dialog) {
        idref::share_dialog_copies(plan, authored)?;
        plan.facts
            .dialog_row_ids
            .replace(authored.facts.dialog_row_ids.borrow().clone());
        plan.facts
            .dialog_row_handlers
            .replace(authored.facts.dialog_row_handlers.borrow().clone());
    }
    Ok(())
}

pub(crate) fn turn_template(plan: &Plan, template: &str, popovers: bool) -> Result<String, String> {
    let selection = selected(plan);
    let transaction = transactional(plan);
    let mut template = template.to_owned();
    for (marker, parts) in TRANSACTION {
        let mut code = optional(transaction, || stack(parts, popovers));
        if marker == PREPARE_DIALOGS && selection.dialog {
            if !transaction {
                code.push_str("prepareBrowserDialogs();");
            } else if selection.departing_dialog(plan) {
                // Only a departing field shares the outer queue. A button dialog
                // can still be closed if its own turn fails.
                code.insert_str(0, "if(routeBlur.field){for(const id of dialogCommands)browserCommands.push([openBrowserDialog,id]);prepareBrowserDialogs()}else ");
            }
        }
        template.patch(marker, &code)?;
    }
    Ok(template)
}

const PREPARE_DIALOGS: &str = "/*turn.commands*/";
/// A part marked `true` carries the popover stack's list.
const TRANSACTION: [(&str, &[(bool, &str)]); 7] = [
    ("/*turn.command-entry*/", &[(false, "if(dialogBusy){dialogBusy.push(body);return;}")]),
    ("/*turn.command-begin*/", &[
        (false, "const _dc=dialogCommands,_d=[]"),
        (true, ",_po=[]"),
        (false, ";dialogCommands=[];let _df;"),
    ]),
    (PREPARE_DIALOGS, &[
        (false, "if(dialogCommands.length){const _dp=prepared;_df=document.activeElement;dialogBusy=[];try{prepareDialogs(_d"),
        (true, ",_po"),
        (false, ");}finally{prepared=_dp;}}"),
    ]),
    ("/*turn.effects*/", &[(false, "if(_d.length)try{reconcileDialogs(_d);}catch{}")]),
    ("/*turn.commit*/", &[
        (false, "_d.length=0;"),
        (true, "_po.length=0;"),
        (false, "_df=null;dialogCommands=_dc;const due=dialogBusy;dialogBusy=0;if(due)for(const body of due)queueMicrotask(()=>turn(body));"),
    ]),
    ("/*turn.rollback*/", &[(false, "try{if(_d.length){dialogBusy=[];try{closeDialogs(_d);}catch{}}")]),
    ("/*turn.abort*/", &[
        (false, "}finally{if(_d.length){try{restoreDialogs(_df"),
        (true, ",_po"),
        (false, ");}catch{}_d.length=0;"),
        (true, "_po.length=0;"),
        (false, "}_df=null;dialogBusy=0;dialogCommands=_dc;}"),
    ]),
];

/// The parts of the dialog transaction a page ships: the popover stack's only with `popovers`.
fn stack(parts: &[(bool, &str)], popovers: bool) -> String {
    parts
        .iter()
        .filter(|(stack, _)| popovers || !stack)
        .map(|(_, part)| *part)
        .collect()
}

/// Whether the page can hold an open popover when its dialog opens: a node with a `popover`
/// (a menu, an invoker's target, a dialog shown as a popover), or a fragment, whose host
/// document's own popovers `showModal()` hides.
pub(crate) fn popovers(authored: &Plan, fragment: bool) -> bool {
    fragment
        || (0..authored.nodes.len())
            .any(|site| props::has_prop(authored, site, exact_kernel_style::PropId::Popover))
}

/// Whether the page's dialogs take the turn's transaction rather than the ordered command queue.
pub(crate) fn transactional(plan: &Plan) -> bool {
    let selection = selected(plan);
    selection.dialog && !(selection.ordered() || plan.facts.scoped_dialog.get())
}

pub(crate) fn wire(
    plan: &Plan,
    mut runtime: String,
    development: bool,
    popovers: bool,
    data_module: bool,
) -> Result<String, String> {
    let selection = selected(plan);
    let scoped = plan.facts.scoped_dialog.get();
    if selection.dialog && plan.facts.cold_region.is_some() {
        return Err("browser Command showModal needs the live dialog transaction".into());
    }
    let mut script = String::new();
    let command_queue = scoped || selection.ordered() || selection.departing_dialog(plan);
    if selection.dialog {
        if command_queue {
            let dialog = crate::routes::select_template(
                include_str!("focus-dialog.js"),
                "close-dialog",
                selection.close_dialog,
            );
            script.push_str(&crate::routes::select_template(
                &dialog,
                "scoped-dialog",
                scoped,
            ));
            if scoped
                && !selection.ordered()
                && (plan.facts.unscoped_dialog.get()
                    || plan
                        .timers
                        .iter()
                        .any(|timer| body_shows_dialog(plan, plan.action(timer.action).body)))
            {
                script.push_str("const dialogCommands={push(id){browserCommands.push([openBrowserDialog,id]);}};");
            }
        }
        if transactional(plan) {
            script.push_str(&stack(&HELPER, popovers));
        }
    }
    if selection.focus {
        script.push_str(&crate::focus::runtime(
            development,
            selection.select_text,
            selection.reveal,
            selection.geometry,
            selection.popover
                || selection.context
                || selection.picture
                || selection.element_command
                || selection.request_fullscreen
                || selection.range
                || selection.fields,
            plan.facts.mounted_refs,
        )?);
        if plan.facts.mounted_refs {
            script.push_str(&crate::routes::select_template(
                include_str!("mounted-references.js"),
                "interest",
                crate::tooltip::has_interest(plan),
            ));
        }
        if selection.seek {
            script.push_str("const seekByKey=(()=>{");
            script.push_str(include_str!("list-window-item.js"));
            script.push_str(include_str!("reveal-row.js"));
            script.push_str("return seek;})();\n");
        }
        if selection.popover || selection.context {
            let popover = crate::routes::select_template(
                include_str!("popover.js"),
                "context",
                selection.context,
            );
            script.push_str(&if selection.context {
                crate::events::compact_script(&popover)
            } else {
                popover
            });
        }
        script.push_if(selection.range, include_str!("range-frame.js"));
        script.push_if(selection.fields, "/*field-command*/");
        script.push_if(
            selection.request_fullscreen,
            include_str!("request-fullscreen.js"),
        );
        script.push_if(selection.element_command, "function elementCommand([method,id,...args],key){focusById(id,key,node=>{if(method==='showPicker'){if(node.type==='file')node.value='';node.showPicker?.()}else if(method==='scrollBy'||node.selectionStart!=null)node[method](...args)})}");
    }
    if popovers
        && plan
            .view_bindings()
            .any(|b| crate::events::dataset_mentions(plan, &b, "ui-focus-cycle"))
    {
        script.push_str(include_str!("popover-tab.js"));
    }
    script.push_if(selection.outbound, include_str!("outbound.js"));
    script.push_if(
        selection.exit_fullscreen,
        include_str!("exit-fullscreen.js"),
    );
    if plan.facts.route_options.client_shell
        && plan
            .view_handlers()
            .any(|h| crate::events::keyboard(h.event))
    {
        script.push_str(include_str!("route-keys.js"));
    }
    script.push_if(selection.root_font, include_str!("root-font.js"));
    if selection.haptic {
        let kinds = serde_json::to_string(&exact_plan::HAPTIC_KINDS).unwrap();
        script.push_str(&format!("const hapticKinds={kinds};"));
        script.push_str(include_str!("haptic.js"));
    }
    script.push_if(selection.blur, include_str!("blur-target.js"));
    if command_queue || selection.queues_window(plan, data_module) {
        // The route splitter wraps a stable turn declaration to retry a missing view.
        if data_module {
            runtime = module_turn(&runtime)?;
        }
        let mut turn =
            crate::routes::select_template(include_str!("focus-turn.js"), "module", data_module);
        if selection.locale {
            crate::texts::publish(plan, &mut turn)?;
        }
        script.push_str(&crate::routes::select_template(
            &turn,
            "commit-blur",
            plan.facts.route_blur.get(),
        ));
    }
    script.push_str(&runtime);
    // A reply or a landing that arrives while a dialog turn is open waits for it whole, so
    // recovery branches and delivery logs still read the turn's synchronous verdict.
    if transactional(plan) {
        for (from, to) in [
            (
                "function complete(capability,reply){",
                "function complete(capability,reply){if(dialogBusy){queueMicrotask(()=>complete(capability,reply));return 'Queued';}",
            ),
            (
                "function deliver(capability,reply){",
                "function deliver(capability,reply){if(dialogBusy){queueMicrotask(()=>deliver(capability,reply));return 'Queued';}",
            ),
            (
                "function land(){",
                "function land(){if(dialogBusy){queueMicrotask(land);return 'Queued';}",
            ),
        ] {
            if script.contains(from) {
                script.patch(from, to)?;
            }
        }
    }
    Ok(script)
}

fn module_turn(runtime: &str) -> Result<String, String> {
    crate::active::events::replace_once(
        runtime,
        "function turn(body",
        "function commitBrowserTurn(body",
    )
}

#[derive(Clone)]
pub(crate) struct SchemeCookie {
    pub name: String,
    pub path: Option<String>,
}

pub(crate) fn scheme_path(plan: &Plan) -> Result<Option<String>, String> {
    let mut patterns = plan
        .routes
        .iter()
        .filter(|row| !row.notfound)
        .map(|row| plan.str(row.pattern).split('/').skip(1));
    let Some(first) = patterns.next() else {
        return Ok(None);
    };
    let mut prefix = first
        .take_while(|segment| !segment.is_empty() && !segment.starts_with(':'))
        .collect::<Vec<_>>();
    for pattern in patterns {
        let shared = prefix
            .iter()
            .copied()
            .zip(pattern)
            .take_while(|(left, right)| left == right)
            .count();
        prefix.truncate(shared);
    }
    let path = exact_route::canonical(&format!("/{}", prefix.join("/")));
    if path.contains(';') {
        return Err("setScheme needs an app base path without a cookie attribute delimiter".into());
    }
    Ok(Some(path))
}

pub(crate) fn scheme_head(cookie: Option<&SchemeCookie>) -> String {
    cookie.map_or_else(String::new, |cookie| {
        let name = crate::sanitize::escape_inline_script(&cookie.name);
        format!(
            "<style>html{{color-scheme:light dark}}</style><script>(()=>{{try{{const v=document.cookie.match(/(?:^|; ){name}=(light|dark|system)(?:;|$)/)?.[1];if(v&&v!=='system')document.documentElement.style.colorScheme=v;}}catch(error){{console.error('Cannot read the kept scheme',error);}}}})();</script>"
        )
    })
}

pub(crate) fn scheme_turn(
    plan: &Plan,
    mut template: String,
    cookie: Option<&SchemeCookie>,
) -> Result<String, String> {
    let enabled = selected(plan).scheme;
    let cold = plan.facts.cold_region.is_some();
    if cold && enabled {
        template.patch(
            "/*scheme.release*/return verdict='Accepted';",
            "verdict='Accepted';/*scheme.release*/return verdict;",
        )?;
    }
    for (marker, code) in [
        (
            "/*scheme.begin*/",
            "const previousScheme=schemeNext;schemeNext=undefined;",
        ),
        (
            "/*scheme.release*/",
            if plan.facts.route_blur.get() {
                "if(routeBlur.field)schemeNext??=previousScheme;else releaseScheme(previousScheme);"
            } else {
                "releaseScheme(previousScheme);"
            },
        ),
        ("/*scheme.abort*/", "schemeNext=previousScheme;"),
    ] {
        template.patch(marker, if enabled { code } else { "" })?;
    }
    if !enabled {
        return Ok(template);
    }
    let cookie = cookie.ok_or("setScheme needs the app's document and its scheme cookie")?;
    let key = crate::resource::quote(&format!("{}=", cookie.name));
    let path = cookie.path.as_deref().map_or_else(
        || r"(location.pathname.replace(/(?:\/index\.html|\/)$/,'')||'/')".into(),
        crate::resource::quote,
    );
    Ok(format!(
        "const schemeCookie={key},schemePath={path};{}{template}",
        include_str!("scheme.js")
    ))
}

#[cfg(test)]
#[path = "dialog_popover_tests.rs"]
mod popover_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeded_module_commands_need_one_turn_and_keep_the_retry_argument() {
        let turn = "function turn(body,retry){return retry;}";
        assert_eq!(
            module_turn(turn).unwrap(),
            "function commitBrowserTurn(body,retry){return retry;}"
        );
        assert!(module_turn("").is_err());
        assert!(module_turn(&turn.repeat(2)).is_err());
    }

    #[test]
    fn seeded_dialog_command_hooks_refuse_missing_and_duplicate_anchors() {
        let plan=contract::compile("component App\n  action reveal\n    showModal(\"confirm\")\n  view\n    button press=reveal\n      text \"Reveal\"\n").unwrap();
        let plan = crate::plan::Plan::new(&plan);
        let runtime = include_str!("mutation.js");
        let template = turn_template(&plan, runtime, true).unwrap();
        let wired = wire(&plan, template, false, true, false).unwrap();
        assert!(wired.contains("queueMicrotask(()=>complete(capability,reply))"));
        assert!(wired.contains("queueMicrotask(()=>deliver(capability,reply))"));
        assert!(wired.contains("queueMicrotask(land)"));
        let turn_body = &wired[wired.find("function turn(body)").expect("turn body")..];
        let close_pos = turn_body
            .find("closeDialogs(_d)")
            .expect("closeDialogs hook");
        let put_back_pos = turn_body.find("putBack(saved)").expect("putBack call");
        let restore_pos = turn_body
            .find("restoreDialogs(_df,_po)")
            .expect("restoreDialogs hook");
        let busy_clear_pos = turn_body[restore_pos..]
            .find("dialogBusy=0")
            .map(|o| restore_pos + o)
            .expect("dialogBusy clear after restoreDialogs");
        assert!(
            close_pos < put_back_pos && put_back_pos < restore_pos && restore_pos < busy_clear_pos,
            "closeDialogs must run before DOM rollback and restoreDialogs after DOM rollback before clearing dialogBusy"
        );
        for (from, _) in TRANSACTION {
            for changed in [
                runtime.replace(from, ""),
                runtime.replace(from, &from.repeat(2)),
            ] {
                assert!(turn_template(&plan, &changed, true)
                    .unwrap_err()
                    .contains(from));
            }
        }
    }
    #[test]
    fn dialog_command_helper_stays_under_its_byte_row() {
        fn compressed(source: &str) -> usize {
            let mut output = Vec::new();
            {
                let mut w = brotli::CompressorWriter::new(&mut output, 4096, 11, 22);
                std::io::Write::write_all(&mut w, source.as_bytes()).unwrap();
            }
            output.len()
        }
        let limits: toml::Value = crate::recorded::ratchets();
        let accepts = |source: &str| {
            source.len() <= limits["browser_commands"]["raw"].as_integer().unwrap() as usize
                && compressed(source)
                    <= limits["browser_commands"]["brotli"].as_integer().unwrap() as usize
        };
        // The helper with its popover stack is the largest a page ships.
        let helper = stack(&HELPER, true);
        println!(
            "browser command helper: raw={} Brotli={}",
            helper.len(),
            compressed(&helper)
        );
        assert!(accepts(&helper));
        let seed = format!(
            "{helper}{}",
            "x".repeat(
                limits["browser_commands"]["raw"].as_integer().unwrap() as usize + 1 - helper.len()
            )
        );
        assert!(!accepts(&seed));
    }
    mod acceptance {
        use crate as exact_static_web;
        include!("../tests/dialog_commands.rs");
        include!("../tests/modal_derive.rs");
    }
}
