//! Browser commands validate their declared target before a turn commits.
use crate::control_emission::optional;
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::plan::Plan;
use crate::projection::props::{self, idref};
use crate::routes::select_template;
use exact_plan::{ActionsId, Code, EventKind, Opcode};
use std::{cell::Cell, collections::BTreeSet, rc::Rc};

mod scheme;
pub(crate) use scheme::{scheme_head, scheme_path, scheme_turn, SchemeCookie};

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
    (false, "){const list=dialogCommands.splice(0).map(id=>{const e=r.querySelector('#'+CSS.escape(id));if(!e||typeof e.showModal!=='function')throw Error('showModal target '+id+' needs a live dialog');return e;});for(const e of list)if(!e.matches(':modal')){"),
    (true, "if(!o.length&&globalThis.CSS?.supports?.('selector(:popover-open)')){const seen=new Set();for(const [q,s]of [...pStack])if(!q.isConnected||!q.matches(':popover-open'))pStack.delete(q);else if(q.popover!=='manual'){seen.add(q);p.push([q,s]);}for(const q of document.querySelectorAll('[popover]:popover-open'))if(q.popover!=='manual'&&!seen.has(q))p.push([q,undefined]);}"),
    (false, "const w=e.open;if(!w)o.push(e);e.showModal();}}function reconcileDialogs(o){const e=[...o].reverse().find(d=>d?.open);if(!e)return;if(e.hasAttribute('autofocus')){if(document.activeElement!==e)try{e.focus({preventScroll:true});}catch{}if(document.activeElement===e)return;}const ok=c=>{const x=c.closest('[inert]');return !x||!e.contains(x);};const seq=[...e.querySelectorAll(':is(input:not([type=hidden]),button,select,textarea,a[href],area[href],iframe,audio[controls],video[controls],summary,[contenteditable]:not([contenteditable=\"false\"]),[tabindex]):not(:disabled)')].filter(c=>{const ti=c.getAttribute('tabindex');return ti===null||!(parseInt(ti,10)<0);});for(const c of [...e.querySelectorAll('[autofocus]:not(:disabled)'),...seq]){if(!ok(c))continue;if(document.activeElement===c)return;try{c.focus({preventScroll:true});}catch{}if(document.activeElement===c)return;}if(document.activeElement!==e)try{e.focus({preventScroll:true});}catch{}}function closeDialogs(o){for(let i=o.length;i--;)if(o[i].open)try{o[i].close();}catch{}}function restoreDialogs(f"),
    (true, ",p"),
    (false, "){"),
    (true, "p.sort((a,b)=>(a[0].popover==='hint')-(b[0].popover==='hint'));let prev=null;for(const [q,s]of p)try{if(q.isConnected&&!q.matches(':popover-open')){if(s===null)q.showPopover();else if(s?.isConnected)q.showPopover({source:s});else if(prev?.isConnected)q.showPopover({source:prev});else q.showPopover();}if(q.isConnected&&q.matches(':popover-open')&&q.popover!=='hint')prev=q;}catch{}"),
    (false, "if(f?.isConnected&&document.activeElement!==f)try{f.focus({preventScroll:true});}catch{}}"),
];

#[derive(Clone, Default)]
pub(crate) struct Selection {
    browser: bool,
    dialog: bool,
    close_dialog: bool,
    defer_dialog: bool,
    field_dialog: bool,
    pub(crate) focus: bool,
    select_text: bool,
    /// The app moves the focus itself, with `focus` or `selectText`.
    pub(crate) claims_focus: bool,
    request_fullscreen: bool,
    /// `requestFullscreen()` without an element, which takes the whole page.
    page_fullscreen: bool,
    exit_fullscreen: bool,
    reveal: bool,
    pub(crate) seek: bool,
    /// `scrollIntoView` names a row and asks for a smooth scroll.
    pub(crate) smooth_seek: bool,
    /// A command can scroll. The browser scrolls to a field that takes the focus.
    scrolls: bool,
    /// `scrollBy(x, y)`, which moves the window.
    pub(crate) scrolls_window: bool,
    geometry: bool,
    range: bool,
    metrics: bool,
    /// Whether an action reads the language around an element, or the page's.
    pub(crate) lang: bool,
    /// Whether an action calls `elementFromPoint`, and `elementsFromPoint`.
    point: (bool, bool),
    popover: bool,
    pub(crate) context: bool,
    pub(crate) picture: bool,
    pub(crate) media_seek: bool,
    element_command: bool,
    /// A `setSelectionRange` with `then=`.
    selection_result: bool,
    /// `scrollIntoView(…, then=action)`, which waits for the end of the scroll.
    pub(crate) reveal_end: bool,
    /// Such an action uses the state of a component, which can be gone by then.
    own_reveal_end: Cell<bool>,
    pub(crate) fields: bool,
    pub(crate) field_command: Cell<bool>,
    pub(crate) block_moves: Cell<bool>,
    pub(crate) outbound: bool,
    pub(crate) show_file: bool,
    /// A mutation takes the outcome of a `share`.
    share_send: bool,
    /// A mutation takes the answer to a `requestPermission`.
    pub(crate) permission_send: bool,
    copy_text: bool,
    /// Commands and sends of the clipboard package that write.
    copy_commands: bool,
    copy_sends: bool,
    blur: bool,
    clear_selection: bool,
    event_commands: bool,
    module_command: bool,
    pub(crate) scheme: bool,
    pub(crate) locale: bool,
    /// `forget`, which removes a kept value.
    pub(crate) forgets: bool,
    pub(crate) root_font: bool,
    haptic: bool,
    /// `motion(transition="none")`, which ends the transitions that its update starts.
    pub(crate) still: bool,
    /// `motion("id", then=action)`, which waits for the motions that its update starts.
    pub(crate) motion_end: bool,
    sounds: bool,
    /// A sound that repeats until it is stopped or its page is left.
    pub(crate) sound_loops: bool,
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
/// Whether the request transport carries the script of `share`, for a mutation and for commands.
pub(crate) fn sends_share(plan: &Plan) -> bool {
    selected(plan).share_send
}
/// Whether clipboard writes reach the browser in more than one way. The commands of the package
/// alone already run in order.
pub(crate) fn orders_copies(plan: &Plan) -> bool {
    let seen = selected(plan);
    [seen.copy_text, seen.copy_commands, seen.copy_sends]
        .into_iter()
        .filter(|&used| used)
        .count()
        > 1
}
/// Whether a send of the clipboard package keeps its place among the other copies of its action.
pub(crate) fn orders_sent_copies(plan: &Plan) -> bool {
    orders_copies(plan) && selected(plan).copy_sends
}
/// The arguments of a send, which keeps its place among the copies of its action.
pub(crate) fn ordered_send(plan: &Plan, name: &str, args: String) -> String {
    if crate::modules::copies(plan, name) && orders_sent_copies(plan) {
        format!("copySend({args})")
    } else {
        args
    }
}
/// Lets a send wait for the copies before it, and lets the next copy go on when the send ends.
pub(crate) fn place_sent_copies(send: &mut String, ordered: bool) -> Result<(), String> {
    let wait = "await copyTurn(entry);if(!current())return;";
    send.patch("/*copies.wait*/", pick(ordered, wait))?;
    let end = "finally{entry.copy?.end();}";
    send.patch("/*copies.end*/", pick(ordered, end))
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
    for target in plan.action_targets(vec![action]) {
        for i in crate::active::walk(plan, vec![plan.action(target).body]) {
            if i.op == Opcode::Command {
                let name = plan.str(exact_plan::StrId(i.args[0] as u32));
                if matches!(name, "preventDefault" | "stopPropagation") {
                    names.insert(name);
                }
            }
        }
    }
    names
}

/// The event argument of a component's callback, when `action` acts on the event. The
/// handler's kind must know the command, as it must for an action on the element itself.
pub(crate) fn callback_event(
    plan: &Plan,
    action: ActionsId,
    handler: Option<EventKind>,
) -> Result<Option<String>, String> {
    let names = event_commands(plan, action);
    let Some(event) = handler else {
        return Ok((!names.is_empty()).then(|| "e".to_owned()));
    };
    let refused = |name: &&&str| !admits(event, name) && !inert(event, name);
    if let Some(name) = names.iter().find(refused) {
        return Err(unlowered(name));
    }
    if !names.iter().any(|name| admits(event, name)) {
        return Ok(None);
    }
    // A focus event that a removed element replays has no `preventDefault`.
    let focus = matches!(event, EventKind::Focusin | EventKind::Focusout) && names.len() == 2;
    let stop_only = "{preventDefault(){},stopPropagation:()=>e.stopPropagation()}";
    Ok(Some(choose(focus, stop_only, "e").to_owned()))
}

/// Whether a handler of this kind can run the event command.
fn admits(event: EventKind, name: &str) -> bool {
    use EventKind as E;
    crate::events::keyboard(event)
        || matches!(
            event,
            E::Contextmenu
                | E::Press
                | E::Pointerdown
                | E::Pointerup
                | E::Pointercancel
                | E::Pointermove
        )
        || name == "preventDefault"
            && matches!(
                event,
                E::Wheel
                    | E::Cancel
                    | E::Beforeunload
                    | E::Beforeinput
                    | E::Copy
                    | E::Cut
                    | E::Paste
                    | E::Dragenter
            )
        || name == "stopPropagation" && matches!(event, E::Focusin | E::Focusout)
}

/// Whether the event command does nothing in a handler of this kind, as in a browser: the event
/// cannot be canceled, or no element around this one hears it. An action that other handlers share
/// can then call the command. A field's `input` and `change` stay refused, because an author who
/// cancels one means `beforeinput`.
fn inert(event: EventKind, name: &str) -> bool {
    use EventKind as E;
    matches!(
        event,
        E::Hover | E::Focus | E::Blur | E::Focusin | E::Focusout | E::Scroll | E::Close | E::Toggle
    ) || name == "stopPropagation" && matches!(event, E::Copy | E::Cut | E::Paste)
        // The receiver already canceled the drop before reading any files. A leave cannot
        // be canceled and can even be a report made while entering another target.
        || name == "preventDefault" && matches!(event, E::Drop | E::Dragleave)
}

fn unlowered(name: &str) -> String {
    if name == "captureScreenshot" {
        return format!(
            "the web does not run {name}. {}",
            crate::events::CANVAS_FILE
        );
    }
    if let Some(repair) = exact_core_plan::lists::repair_for(&format!("command.{name}")) {
        return format!("the web does not run {name}. {repair}");
    }
    format!(
        "browser Command {name} needs its declared web lowering; use a supported browser command"
    )
}

#[derive(Clone)]
pub(crate) struct HandlerSite {
    pub(crate) event: exact_plan::EventKind,
    pub(crate) node: usize,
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

pub(crate) fn command_roots(plan: &Plan) -> Vec<Code> {
    if plan.facts.cold_region.is_some() {
        return crate::regions::codes(plan);
    }
    let mut roots = crate::active::handler_roots(plan, |_| true);
    let replies = plan.eventless_actions();
    let timers = plan.timers.iter().map(|t| t.action);
    let actions = replies.chain(timers).chain(plan.facts.replies.actions());
    roots.extend(actions.map(|id| plan.action(id).body));
    roots
}

/// The declared sounds that a web page can play: each literal source, or every sound once a
/// source is computed or in a list.
pub(crate) fn played_sounds<'a>(plan: &'a Plan) -> Vec<&'a exact_plan::SoundsRow> {
    let mut sources = std::collections::BTreeSet::new();
    let mut computed = false;
    if !plan.sounds.is_empty() {
        crate::active::visit(plan, command_roots(plan), |ops, _| {
            for (at, op) in ops.iter().enumerate() {
                if op.op != Opcode::Command
                    || exact_plan_analysis::page::skips_command(plan, ops, at, "web")
                {
                    continue;
                }
                match plan.str(exact_plan::StrId(op.args[0] as u32)) {
                    "playSound" => match first_argument(plan, ops, at) {
                        Some([source]) if source.op == Opcode::Str => {
                            sources.insert(plan.str(exact_plan::StrId(source.args[0] as u32)));
                        }
                        _ => computed = true,
                    },
                    "playSounds" => computed = true,
                    _ => {}
                }
            }
        });
    }
    (plan.sounds.iter())
        .filter(|sound| computed || sources.contains(plan.str(sound.src)))
        .collect()
}

/// `behavior` is a literal, and the row of an outer list, `None` here, follows it.
fn smooth_seek(plan: &Plan, ops: &[exact_plan::bytecode::Instruction]) -> bool {
    let named = |op: &exact_plan::bytecode::Instruction, name| {
        plan.str(exact_plan::StrId(op.args[0] as u32)) == name
    };
    let reveals = ops
        .iter()
        .any(|op| op.op == Opcode::Command && op.args[1] == 7 && named(op, "scrollIntoView"));
    reveals
        && ops.windows(2).any(|pair| {
            pair[0].op == Opcode::Str && named(&pair[0], "smooth") && pair[1].op == Opcode::None
        })
}

/// The instructions that leave the first argument of the command `ops[at]`, when no branch
/// builds the arguments.
fn first_argument<'a>(
    plan: &Plan,
    ops: &'a [exact_plan::bytecode::Instruction],
    command: usize,
) -> Option<&'a [exact_plan::bytecode::Instruction]> {
    let branches = |op: &exact_plan::bytecode::Instruction| {
        matches!(
            op.op,
            Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone
        )
    };
    let mut wanted = ops[command].args[1] as usize;
    let mut end = (wanted == 1).then_some(command);
    for (at, op) in ops[..command].iter().enumerate().rev() {
        if branches(op) {
            return None;
        }
        let (taken, left) = plan.stack_effect(op)?;
        wanted = wanted.checked_sub(usize::from(left))? + taken;
        match wanted {
            0 => {
                // A jump past the first instruction brings the value of another branch.
                let joined = op.pc as u64 + 1..=ops[command].pc as u64;
                let whole = !(ops[..at].iter()).any(|o| branches(o) && joined.contains(&o.args[0]));
                return whole.then_some(&ops[at..end?]);
            }
            1 => _ = end.get_or_insert(at),
            _ => {}
        }
    }
    None
}

pub(crate) fn reaches_command(plan: &Plan, name: &str) -> bool {
    reached(plan, command_roots(plan), name)
}

/// Whether the page can run `saveFile(id, path, name)`, which the app's own module answers. The
/// form that saves a text has four arguments.
pub(crate) fn saves_file(plan: &Plan) -> bool {
    plan.any_instruction(command_roots(plan), |op| {
        op.op == Opcode::Command
            && op.args[1] == 3
            && plan.str(exact_plan::StrId(op.args[0] as u32)) == "saveFile"
    })
}

/// A command can scroll before the frame that places a new page. The turn then marks what the
/// command moved, and the frame leaves it there.
pub(crate) fn scrolls_placed(plan: &Plan) -> bool {
    selected(plan).scrolls && crate::route_scroll::places(plan)
}

impl Selection {
    /// What the lowering of a command records.
    fn lowered(&self) -> [&Cell<bool>; 3] {
        [&self.own_reveal_end, &self.field_command, &self.block_moves]
    }

    pub(crate) fn take_lowered(&self) -> [bool; 3] {
        self.lowered().map(Cell::take)
    }

    pub(crate) fn include_lowered(&self, other: [bool; 3]) {
        for (cell, other) in self.lowered().into_iter().zip(other) {
            cell.set(cell.get() || other);
        }
    }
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
                        reached(plan, vec![body], "showModal")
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
        let mut select = |ops: &[exact_plan::bytecode::Instruction], at: usize| {
            let instruction = &ops[at];
            if instruction.op == Opcode::Call {
                use exact_plan::Stdlib;
                match Stdlib::from_wire(instruction.args[0] as u8) {
                    Some(Stdlib::Frame | Stdlib::Measure) => seen.geometry = true,
                    Some(Stdlib::RangeFrame) => seen.range = true,
                    Some(Stdlib::ScrollMetrics) => seen.metrics = true,
                    Some(Stdlib::LangOf) => seen.lang = true,
                    Some(Stdlib::ElementFromPoint) => seen.point.0 = true,
                    Some(Stdlib::ElementsFromPoint) => seen.point.1 = true,
                    Some(Stdlib::QuerySelectorAll) => seen.browser = true,
                    _ => {}
                }
            }
            if instruction.op != Opcode::Command {
                seen.share_send |= crate::outbound::sent(plan, instruction);
                seen.permission_send |= crate::world::permission::sent(plan, instruction);
                seen.copy_sends |= instruction.op == Opcode::Send
                    && crate::modules::copies(
                        plan,
                        plan.str(exact_plan::StrId(instruction.args[1] as u32)),
                    );
                return;
            }
            let name = plan.str(exact_plan::StrId(instruction.args[0] as u32));
            seen.seek |= instruction.args[1] == 7 && name == "scrollIntoView";
            match name {
                "setMode" => seen.window = true,
                "setScheme" => seen.scheme = true,
                "setLocale" => seen.locale = true,
                exact_plan::FORGET => {
                    seen.browser = true;
                    seen.forgets = true;
                }
                "openWindow" => seen.open_window = true,
                "postMessage" if plan.facts.worlds.enabled() => seen.post_message = true,
                "sendGameMessage" => seen.game_message = true,
                // Without a declared file no voice can exist to change or stop.
                "setSounds" | "stopSounds" if plan.sounds.is_empty() => {}
                _ if plan.facts.modules.has_command(name) => {
                    seen.module_command = true;
                    seen.copy_commands |= crate::modules::copies(plan, name);
                    seen.browser = true;
                }
                "scrollBy" if instruction.args[1] == 2 => {
                    seen.browser = true;
                    seen.scrolls = true;
                    seen.scrolls_window = true;
                }
                _ => {
                    seen.browser = true;
                    seen.popover |= matches!(name, "showPopover" | "hidePopover" | "togglePopover");
                    seen.module_command |= name == "saveFile";
                    seen.element_command |=
                        matches!(name, "scrollBy" | "setSelectionRange" | "showPicker");
                    seen.selection_result |= name.starts_with(exact_plan::SELECTION_THEN);
                    seen.reveal_end |= name.starts_with(exact_plan::REVEAL_THEN);
                    seen.motion_end |= name.starts_with(exact_plan::MOTION_THEN);
                    seen.picture |=
                        matches!(name, "requestPictureInPicture" | "exitPictureInPicture");
                    seen.media_seek |= name == "fastSeek";
                    seen.focus |= matches!(name, "requestPictureInPicture" | "fastSeek");
                    seen.outbound |= matches!(name, "openURL" | "share");
                    seen.show_file |= name == "showFile";
                    seen.copy_text |= name == "copyText" && plan.facts.modules.copies;
                    seen.fields |= matches!(name, "format" | "setRangeText");
                    seen.dialog |=
                        !plan.facts.mounted_refs && matches!(name, "showModal" | "close");
                    seen.close_dialog |= name == "close";
                    let element = instruction.args[1] != 0;
                    seen.request_fullscreen |= name == "requestFullscreen" && element;
                    seen.page_fullscreen |= name == "requestFullscreen" && !element;
                    seen.exit_fullscreen |= name == "exitFullscreen";
                    seen.reveal |= name == "scrollIntoView";
                    seen.scrolls |=
                        matches!(name, "scrollIntoView" | "scrollBy" | "focus" | "selectText");
                    seen.select_text |= name == "selectText";
                    seen.claims_focus |= matches!(name, "focus" | "selectText");
                    seen.focus |= name == "focus"
                        || seen.select_text
                        || seen.reveal
                        || seen.request_fullscreen;
                    seen.blur |= name == "blur";
                    seen.clear_selection |= name == "removeAllRanges";
                    seen.root_font |= name == "setRootFontSize";
                    seen.haptic |= name == "haptic";
                    seen.still |= name == "motion";
                    seen.sounds |= exact_plan::SOUND_COMMANDS.contains(&name);
                    // A literal session follows the loop flag or its absent placeholder.
                    seen.sound_loops |= name == "playSound"
                        && match instruction.args[1] {
                            7 => true,
                            8 => at >= 2 && ops[at - 2].op != Opcode::None,
                            _ => false,
                        };
                    seen.event_commands |= matches!(name, "preventDefault" | "stopPropagation");
                }
            }
        };
        crate::active::visit(plan, roots, |ops, _| {
            seen.smooth_seek |= smooth_seek(plan, ops);
            for at in 0..ops.len() {
                if !exact_plan_analysis::page::skips_command(plan, ops, at, "web") {
                    select(ops, at);
                }
            }
        });
        seen.focus |= seen.context
            || plan.facts.mounted_refs
            || seen.geometry
            || seen.range
            || seen.metrics
            || seen.lang
            || seen.point != (false, false)
            || seen.popover
            || seen.element_command
            || seen.motion_end
            || seen.fields;
        seen.browser |= seen.focus;
        if plan.router.is_some() && seen.dialog {
            seen.field_dialog = field_opens_dialog(plan);
        }
        let sync_handler_codes = crate::active::handler_roots(plan, |e| {
            matches!(e, EventKind::Press | EventKind::Submit)
        });
        seen.activation_gated_handler =
            plan.any_instruction(sync_handler_codes, |op| gated(plan, op));
        seen
    })
}
/// The key of the row that runs a command. Timer and mutation continuations can run outside any
/// mounted row.
pub(crate) fn row_key(handled: bool) -> &'static str {
    choose(handled, "k", "typeof k==='string'?k:null")
}

/// The action that a command names with `then=`, as a function of the command's result. `run` is
/// its body, and its first parameters are the values that the call holds for it.
fn result_action(plan: &Plan, action: ActionsId, held: &[String], run: &str) -> String {
    let names =
        |range: std::ops::Range<usize>| crate::resource::comma(range.map(|i| format!("p{i}")));
    let count = plan.action(action).params.len as usize;
    let mode = crate::window_mode::argument(plan);
    let after = format!("({})=>({mode})=>{{{run}}}", names(held.len()..count));
    if held.is_empty() {
        return after;
    }
    let bound = names(0..held.len());
    format!("(({bound})=>{after})({})", held.join(","))
}

/// The slots of components and rows that the script of an action uses, with those of their mutations.
fn own_slots(plan: &Plan, run: &str) -> std::collections::BTreeSet<usize> {
    let used = |call| {
        run.split(call)
            .skip(1)
            .filter_map(|rest| rest.split(',').next()?.parse::<usize>().ok())
    };
    let slots = crate::resource::slots(plan);
    let sent = ["mutationInstance(", "send("].into_iter().flat_map(used);
    let sent = sent.filter_map(|id| slots.binary_search(&plan.mutations.get(id)?.slot.0).ok());
    // The script names a mutation of a component that is used once like one of the app. It still leaves with its component.
    let owned =
        |&i: &usize| (slots.get(i)).is_some_and(|id| plan.conditional_mutations().contains_key(id));
    ["routeLocal(", "routeWrite("]
        .into_iter()
        .flat_map(used)
        .chain(sent.chain(used("write(")).filter(owned))
        .collect()
}

/// The command `name`, which holds `args` for the action that it names with `then=`.
pub(crate) fn lower_result(
    plan: &Plan,
    (name, action): (&str, ActionsId),
    args: &[String],
    site: Option<&HandlerSite>,
    run: &str,
) -> Result<String, String> {
    if !name.starts_with(exact_plan::MOTION_THEN) {
        let after = result_action(plan, action, args, run);
        if !name.starts_with(exact_plan::REVEAL_THEN) {
            return Ok(format!("selectionThen({after});"));
        }
        let own = own_slots(plan, run);
        if own.is_empty() {
            return Ok(format!("revealThen({after});"));
        }
        selected(plan).own_reveal_end.set(true);
        let own: Vec<_> = own
            .iter()
            .map(|slot| format!("ownsState({slot},k)"))
            .collect();
        return Ok(format!("revealThen({after},()=>{});", own.join("&&")));
    }
    let (id, held) = args.split_first().ok_or("the element of `motion`")?;
    if let Ok(target) = serde_json::from_str::<String>(id) {
        crate::focus::validate(plan, site.map(|site| site.node), &target, "motion")?;
    }
    let after = result_action(plan, action, held, run);
    let key = row_key(site.is_some());
    Ok(format!("beginMotion({id},{key},{after});"))
}

/// Whether the browser can refuse this command outside a press.
pub(crate) fn needs_activation(plan: &Plan, name: &str) -> bool {
    !matches!(
        name,
        "setMode"
            | "setScheme"
            | "setLocale"
            | "setRootFontSize"
            | exact_plan::FORGET
            | "haptic"
            | "motion"
            | "showModal"
            | "close"
            | "exitFullscreen"
            | "blur"
            | "removeAllRanges"
            | "scrollIntoView"
    ) && !name.starts_with(exact_plan::SELECTION_THEN)
        && !name.starts_with(exact_plan::REVEAL_THEN)
        && !name.starts_with(exact_plan::MOTION_THEN)
        && !(plan.sounds.is_empty() && exact_plan::SOUND_COMMANDS.contains(&name))
}
/// Whether the browser can refuse this command, or this `share` or `requestPermission` for a
/// mutation, outside a press.
pub(crate) fn gated(plan: &Plan, op: &exact_plan::bytecode::Instruction) -> bool {
    crate::outbound::sent(plan, op)
        || crate::world::permission::sent(plan, op)
        || op.op == Opcode::Command
            && needs_activation(plan, plan.str(exact_plan::StrId(op.args[0] as u32)))
}
fn reached(plan: &Plan, codes: Vec<Code>, name: &str) -> bool {
    plan.any_instruction(codes, |op| {
        op.op == Opcode::Command && plan.str(exact_plan::StrId(op.args[0] as u32)) == name
    })
}
pub(crate) fn cancels_drag_entry(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| {
        h.event == EventKind::Dragenter && event_commands(plan, h.action).contains("preventDefault")
    })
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
    copies: Option<std::sync::Arc<idref::ComponentCopies>>,
}

pub(crate) fn prove_row_ids(plan: &Plan) {
    if plan.facts.mounted_refs {
        plan.facts
            .dialog_row_ids
            .replace(idref::copied_dialogs(plan));
        return;
    }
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

fn field_opens_dialog(plan: &Plan) -> bool {
    let roots = plan
        .handlers
        .iter()
        .filter(|h| matches!(h.event, EventKind::Blur | EventKind::Change))
        .map(|h| h.action)
        .collect();
    let bodies = plan
        .action_targets(roots)
        .into_iter()
        .map(|id| plan.action(id).body);
    reached(plan, bodies.collect(), "showModal")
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

mod lower;
pub(crate) use lower::*;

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

    /// Whether loading a route view can run an action that opens a window again.
    pub(crate) fn replays_window(&self, plan: &Plan, data_module: bool) -> bool {
        self.open_window && (data_module || crate::regions::redirects(plan))
    }

    fn ordered(&self) -> bool {
        self.focus
            || self.scrolls_window
            || self.blur
            || self.clear_selection
            || self.picture
            || self.page_fullscreen
            || self.exit_fullscreen
            || self.outbound
            || self.show_file
            || self.copy_text
            || self.event_commands
            || self.post_message
            || self.game_message
            || self.module_command
            || self.root_font
            || self.locale
            || self.forgets
            || self.haptic
            || self.still
            || self.sounds
            || self.close_dialog
            || self.dialog && self.defer_dialog
    }
}

pub(crate) fn share_dialog_copies(plan: &Plan, authored: Option<&Plan>) -> Result<(), String> {
    let copied = |authored: &Plan| {
        plan.facts.mounted_refs && !authored.facts.dialog_row_ids.borrow().is_empty()
    };
    if let Some(authored) = authored.filter(|authored| selected(plan).dialog || copied(authored)) {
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
    windows: bool,
) -> Result<String, String> {
    let selection = selected(plan);
    let scoped = plan.facts.scoped_dialog.get();
    if selection.dialog && plan.facts.cold_region.is_some() {
        return Err("browser Command showModal needs the live dialog transaction".into());
    }
    let mut script = String::new();
    let exits = plan.facts.motion.closes_dialogs();
    let bound = contract::binds_dialog(plan);
    let copied = plan.facts.mounted_refs && !plan.facts.dialog_row_ids.borrow().is_empty();
    if exits && bound {
        let ids: Vec<_> = plan
            .view_nodes()
            .filter(|(_, node)| {
                node.handlers
                    .iter()
                    .any(|id| contract::closes_bound_dialog(plan, &plan.handler(id)))
            })
            .filter_map(|(_, node)| {
                let id = crate::plan::first_prop(plan, &node, exact_kernel_style::PropId::Id)?;
                crate::plan::literal_string(plan, id.expr)
            })
            .collect();
        let ids = crate::sanitize::escape_inline_script(&serde_json::to_string(&ids).unwrap());
        let name = choose(copied, "(focusRows.get(n)?.[0]??n.id)", "n.id");
        // A new item cannot inherit the focus of an opening that is still leaving.
        script.push_str(&format!(
            "const endBoundExit=n=>{{if({ids}.includes({name})&&n.hasAttribute('data-exact-closing'))n.close();}};"
        ));
    }
    let command_queue = scoped || selection.ordered() || selection.departing_dialog(plan);
    if selection.dialog {
        if command_queue {
            // The choice inside another is selected first.
            let dialog = select_template(include_str!("focus-dialog.js"), "bound-dialog", bound);
            let dialog = select_template(&dialog, "exits", exits);
            let dialog = select_template(&dialog, "close-dialog", selection.close_dialog);
            script.push_str(&select_template(&dialog, "scoped-dialog", scoped));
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
            let mut helper = stack(&HELPER, popovers);
            if exits {
                helper.after(
                    "for(const e of list)",
                    "{e.dispatchEvent(new Event('exact-open'));",
                )?;
                helper.after("e.showModal();}", "}")?;
            }
            script.push_str(&helper);
        }
    }
    let activated = crate::routes::activated(plan, development);
    let pages = crate::focus::pages(plan).filter(|_| selection.focus && activated);
    let covers = pages.is_some();
    if selection.focus {
        let focus = crate::focus::runtime(
            plan,
            development,
            selection.select_text,
            selection.reveal,
            selection.reveal_end,
            selection.geometry,
            selection.metrics,
            selection.popover
                || selection.context
                || selection.picture
                || selection.media_seek
                || selection.element_command
                || selection.request_fullscreen
                || selection.range
                || selection.fields,
            activated && selection.claims_focus,
            pages,
            crate::control::Inert::for_plan(plan),
        )?;
        // A focus target already has the authored id of its row.
        let field = idref::field::authored_field(plan);
        script.push_str(&idref::field::read_authored(field, &focus));
        if plan.facts.mounted_refs {
            let references = select_template(
                &select_template(
                    &select_template(include_str!("mounted-references.js"), "bound-dialog", bound),
                    "exits",
                    exits,
                ),
                "interest",
                crate::tooltip::has_interest(plan),
            );
            let references = select_template(&references, "covered", covers);
            let references = select_template(&references, "copies", copied);
            let names = idref::field::names(plan);
            let references = select_template(&references, "form", names.is_some());
            script.push_str(&references.replace("FIELD_NAMES", &names.unwrap_or_default()));
        }
        if selection.seek {
            script.push_str("const seekByKey=(()=>{");
            script.push_str(include_str!("list-window-item.js"));
            let holds = crate::list_window::holds_end(plan);
            let mut row =
                select_template(include_str!("reveal-row.js"), "development", development);
            let across = crate::list_window::across(plan);
            // `glides` contains the others.
            for (choice, taken) in [
                ("across", across),
                ("windows", windows),
                ("holds-end", holds),
                ("padded", crate::list_window::padded(plan)),
                ("results", selection.reveal_end),
                ("glides", crate::list_window::glides(plan)),
            ] {
                row = select_template(&row, choice, taken);
            }
            script.push_str(&crate::list_window::turned(row, across));
            script.push_str("return seek;})();\n");
        }
        if selection.reveal_end {
            let end = include_str!("reveal-end.js");
            let end = select_template(end, "own", selection.own_reveal_end.get());
            script.push_str(&crate::events::compact_script(&end));
        }
        if selection.popover || selection.context {
            use crate::plan::{first_prop, first_style, literal_string};
            use exact_kernel_style::{PropId, StyleId};
            let selectable = selection.context
                && plan.view_nodes().any(|(_, node)| {
                    first_prop(plan, &node, PropId::ContextPopover).is_some()
                        && first_style(plan, &node, StyleId::UserSelect)
                            .is_some_and(|b| literal_string(plan, b.expr) == Some("text"))
                });
            let popover = select_template(include_str!("popover.js"), "selection", selectable);
            let popover = select_template(&popover, "context", selection.context);
            script.push_str(&if selection.context {
                crate::events::compact_script(&popover)
            } else {
                popover
            });
        }
        script.push_if(selection.range, include_str!("range-frame.js"));
        if selection.metrics {
            let metrics = include_str!("scroll-metrics.js");
            let metrics = crate::page_scroll::select(plan, "page", metrics);
            let metrics = select_template(&metrics, "windows", windows);
            script.push_str(&crate::events::compact_script(&metrics));
        }
        if selection.lang {
            script.push_str(&crate::focus::language(covers));
        }
        let (one, all) = selection.point;
        if one || all {
            let point = select_template(include_str!("element-from-point.js"), "one", one);
            let point = select_template(&point, "all", all);
            script.push_str(&crate::events::compact_script(&point));
        }
        script.push_if(selection.fields, "/*field-command*/");
        script.push_if(
            selection.request_fullscreen,
            include_str!("request-fullscreen.js"),
        );
        let command = crate::page_scroll::select(plan, "page", "function elementCommand([method,id,...args],key){focusById(id,key,node=>{/*page{*/if(method==='scrollBy'&&node.matches('$page')&&node.getClientRects().length)node=window;/*}else{*//*}page*/if(method==='showPicker'){if(node.type==='file')node.value='';node.showPicker?.()}else if(method==='scrollBy'||node.selectionStart!=null)node[method](...args)})}");
        script.push_if(selection.element_command, command.as_str());
        if selection.selection_result {
            script.push_str(&crate::events::compact_script(include_str!(
                "selection-result.js"
            )));
        }
    }
    if popovers
        && plan
            .view_bindings()
            .any(|b| crate::events::dataset_mentions(plan, &b, "ui-focus-cycle"))
    {
        let inert = crate::control::Inert::for_plan(plan);
        script.push_str(&inert.guard(include_str!("popover-tab.js")));
    }
    if !selection.share_send {
        script.push_str(&crate::outbound::script(plan));
    }
    if selection.copy_text {
        // In a `copy` or `cut` action the text takes the place of the selection, also over plain HTTP.
        let copies =
            (plan.handlers.iter()).any(|h| matches!(h.event, EventKind::Copy | EventKind::Cut));
        let mut source = select_template(include_str!("copy-text.js"), "event", copies);
        let orders = orders_copies(plan);
        source.patch("/*order*/", pick(orders, "copyNext(()=>"))?;
        source.patch("/*order.end*/", pick(orders, ")"))?;
        script.push_str(&source);
    }
    if orders_copies(plan) {
        let source = include_str!("copy-order.js");
        let account = crate::admission::auth::declared(plan);
        let source = select_template(source, "login", account);
        let source = select_template(&source, "commands", selection.copy_commands);
        let source = select_template(&source, "sends", selection.copy_sends);
        script.push_str(&crate::events::compact_script(&source));
        if selection.copy_sends {
            let names = crate::modules::copy_names(plan).map(crate::resource::quote);
            script.push_str(&format!(
                "const copyWrites=[{}];",
                crate::resource::comma(names)
            ));
        }
    }
    script.push_if(
        selection.page_fullscreen,
        include_str!("page-fullscreen.js"),
    );
    if selection.exit_fullscreen {
        let leave = include_str!("exit-fullscreen.js");
        script.push_str(&select_template(leave, "page", selection.page_fullscreen));
    }
    if plan.facts.route_options.client_shell
        && plan
            .view_handlers()
            .any(|h| crate::events::keyboard(h.event))
    {
        script.push_str(include_str!("route-keys.js"));
    }
    script.push_if(selection.root_font, include_str!("root-font.js"));
    if selection.sounds {
        let loops = selection.sound_loops;
        let files: Vec<_> = played_sounds(plan)
            .into_iter()
            .map(|sound| {
                let path = plan.str(sound.src);
                let url = crate::assets::url_for(plan, path);
                let mut file = vec![
                    serde_json::json!(url),
                    serde_json::json!(sound.frames as f64 / sound.rate as f64),
                ];
                if loops {
                    file.push(serde_json::json!(sound.rate));
                }
                (path, file)
            })
            .collect();
        let files = crate::sanitize::escape_inline_script(&serde_json::to_string(&files).unwrap());
        let modal = crate::routes::split::has_presentation(plan);
        let asked = crate::routes::split::has_route_modal(plan);
        let source = select_template(include_str!("sounds.js"), "loop-asked", asked);
        let source = select_template(&source, "loop-modal", modal);
        let source = select_template(&source, "loop-routes", activated);
        let source = select_template(&source, "loop", loops);
        script.push_str(&source.replace("SOUND_FILES", &files));
    }
    if selection.haptic {
        let kinds = serde_json::to_string(&exact_plan::HAPTIC_KINDS).unwrap();
        script.push_str(&format!("const hapticKinds={kinds};"));
        script.push_str(include_str!("haptic.js"));
    }
    if selection.still {
        script.push_str(&crate::events::compact_script(include_str!(
            "still-update.js"
        )));
    }
    if selection.motion_end {
        let targets = crate::focus::targets(covers);
        let source = include_str!("motion-end.js").replace("/*motion.targets*/", targets);
        script.push_str(&crate::events::compact_script(&source));
    }
    if selection.blur {
        script.push_str(&idref::field::read_authored(
            idref::field::authored(plan),
            include_str!("blur-target.js"),
        ));
    }
    if selection.clear_selection {
        script.push_str(&crate::events::compact_script(include_str!(
            "clear-selection.js"
        )));
    }
    if command_queue || selection.open_window {
        // The route splitter wraps a stable turn declaration to retry a missing view.
        if data_module {
            runtime = module_turn(&runtime)?;
        }
        let mut turn = select_template(include_str!("focus-turn.js"), "module", data_module);
        if selection.locale {
            crate::texts::publish(plan, &mut turn)?;
        }
        let turn = select_template(&turn, "loop", selection.sound_loops);
        let kept = activated && scrolls_placed(plan);
        let turn = select_template(&turn, "kept", kept);
        let turn = select_template(&turn, "covered", covers);
        // A `behavior` or a `scroll-behavior` names a smooth scroll.
        let glides = selection.scrolls && plan.strings.iter().any(|s| s == "smooth");
        let turn = select_template(&turn, "glides", glides);
        let turn = select_template(&turn, "commit-blur", plan.facts.route_blur.get());
        let turn = select_template(&turn, "ends", selection.motion_end);
        // The transitions that an update started end before a command measures the page. What a
        // blur changed shows in the patch of the outer turn, which ends them.
        script.push_str(&select_template(&turn, "still", selection.still));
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

#[cfg(test)]
#[path = "dialog_popover_tests.rs"]
mod popover_tests;

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
