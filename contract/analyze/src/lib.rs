//! Analysis: what the types do not say.
//!
//! @ref LLP 1004 D2 (effect signatures, region structure)
//! / LLP 1035.005.000 D1 (an action's effects are inferred from its body)
//!
//! After types, a program can still be wrong in ways an implementer would
//! otherwise discover at runtime: a handler naming an action that does not
//! exist or with the wrong number of curried arguments, a `task` ticking an
//! unknown action, or a mutation's `then` sending that mutation. Every
//! rejection carries a stable id and a span.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod arity;
mod calls;
mod gates;
mod properties;
pub use properties::{check_properties, resolve_actions};
mod suggestions;
pub use suggestions::{check_suggestions, SuggestionCheck};
mod rereads;
mod sends;
mod shortcuts;

pub use shortcuts::{
    check_shortcut_keys, check_windows_shortcuts, chord_codes, declares_shortcuts,
};

pub use contract_types::handler_arity_message;

use contract_checking::{Checking, Visit};
use contract_syntax::{Component, Expr, File, Node, Span};
use contract_types::{Checked, Ref, Scope, Shapes, Ty};
use std::collections::{BTreeMap, BTreeSet};

/// Another authored location needed to understand a rejection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// Original source identity and token range.
    pub span: Span,
    /// Why this location is relevant.
    pub note: String,
}

/// A typed rejection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzeError {
    /// Stable id.
    pub id: &'static str,
    /// What went wrong.
    pub message: String,
    /// Where.
    pub span: Span,
    /// Other declarations or bindings involved in this rejection.
    pub related: Vec<Related>,
}

impl std::fmt::Display for AnalyzeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} [{}] {}", self.span, self.id, self.message)?;
        for related in &self.related {
            write!(f, "\n  {}: {}", related.span, related.note)?;
        }
        Ok(())
    }
}

fn err<T>(id: &'static str, message: impl Into<String>, span: Span) -> Result<T, AnalyzeError> {
    Err(AnalyzeError {
        id,
        message: message.into(),
        span,
        related: Vec::new(),
    })
}

/// Check surface calls against an emitted module interface, before imports merge
/// so each refusal still belongs to its source file. No module is constructed.
/// Every call is checked: one finding never hides another, or another pass's.
pub fn check_surface_arguments(
    file: &File,
    declared: &BTreeMap<String, Vec<String>>,
) -> Result<(), Vec<AnalyzeError>> {
    fn finding(message: String, span: Span) -> AnalyzeError {
        AnalyzeError {
            id: "analyze-surface-arguments",
            message,
            span,
            related: Vec::new(),
        }
    }
    fn walk(nodes: &[Node], declared: &BTreeMap<String, Vec<String>>, out: &mut Vec<AnalyzeError>) {
        for node in Node::walk(nodes) {
            let Node::Element { tag, attrs, .. } = node else {
                continue;
            };
            for attr in attrs
                .iter()
                .filter(|a| tag == "canvas" && a.name == "surface")
            {
                let Expr::Call(name, args, span) = &attr.value else {
                    continue;
                };
                let Some(fields) = declared.get(name) else {
                    out.push(finding(format!("unknown surface `{name}`"), *span));
                    continue;
                };
                for arg in args {
                    if let Expr::NamedArg(field, _, span) = arg {
                        if !fields.contains(field) {
                            out.push(finding(
                                        format!("unknown surface argument `{field}` for `{name}`; the game declares: {} (.shells/surfaces.json, from its last GPU build)", fields.join(", ")),
                                        *span,
                                    ));
                        }
                    }
                }
                if !args.iter().any(|a| matches!(a, Expr::NamedArg(..)))
                    && args.len() > fields.len()
                {
                    out.push(finding(
                        format!(
                            "surface `{name}` expected at most {} arguments ({}), got {}",
                            fields.len(),
                            fields.join(", "),
                            args.len()
                        ),
                        *span,
                    ));
                }
            }
        }
    }
    let mut out = Vec::new();
    for component in &file.components {
        walk(&component.view, declared, &mut out);
    }
    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}

/// What analysis established beyond the types. Every rule analysis checks
/// is a rejection or nothing, so this carries no data yet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Analysis {}

/// Check before merging `use` files so imported declarations cannot claim
/// the app's root slot. @ref LLP 1038 D2/D3.
pub fn check_routes_root(file: &File, root_file: bool) -> Result<(), AnalyzeError> {
    if let Some(routes) = &file.routes {
        if !root_file {
            return err(
                "analyze-routes-not-root",
                "`routes` belongs to the app's root file",
                routes.span,
            );
        }
        if file.components.is_empty() {
            return err(
                "analyze-routes-not-root",
                "`routes` belongs in the app's root file beside a `component` declaration (importing a component with `use` alone does not define the root component)",
                routes.span,
            );
        }
    }
    // @ref LLP 1095 D4 — the theme is the app's, declared once at its root;
    // a package's own tokens wait on LLP 1121 D11.
    if let Some(theme) = &file.theme {
        if !root_file {
            return err(
                "analyze-theme-not-root",
                "`theme` belongs to the app's root file: a package's views use the app's names",
                theme.span,
            );
        }
    }
    Ok(())
}

/// `analyze-read-after-assign` (@ref LLP 1116.003 D6, LLP 1089 D3, LLP
/// 1035.005.002 C2): each read of a state or mutation slot that its action
/// assigned before it on a path to it, in the action's own body or behind a
/// call, which sees the value from before the action. Lowering reports them
/// as warnings.
pub fn read_after_assign(checked: &Checked<'_>) -> Vec<AnalyzeError> {
    let root = &checked.expanded.root;
    let mut out = rereads::check(root);
    for e in calls::check(root) {
        if !out.iter().any(|x| x.span == e.span) {
            out.push(e);
        }
    }
    out
}

/// `analyze-send-assigned` (@ref LLP 1035.005.002 C1): each action that both
/// sends a newest-wins mutation and assigns it on one path, in either order.
/// Lowering reports them as warnings.
pub fn send_assigned(checked: &Checked<'_>) -> Vec<AnalyzeError> {
    sends::send_assigned(&checked.expanded.root)
}

/// The analyzer's warnings, which lowering reports beside its own: a read its
/// action assigned, in its body or behind a call (C2), and a send and an
/// assignment of one mutation (C1).
pub fn warnings(checked: &Checked<'_>) -> Vec<AnalyzeError> {
    let mut out = read_after_assign(checked);
    out.extend(send_assigned(checked));
    out
}

/// Analyze the authored file using its type-checked expansion.
pub fn check(checked: &Checked<'_>) -> Result<Analysis, AnalyzeError> {
    check_all(checked).map_err(|mut all| all.swap_remove(0))
}

/// Every independent refusal: each component's actions, tasks and view are
/// checked whatever the others found.
pub fn check_all(checked: &Checked<'_>) -> Result<Analysis, Vec<AnalyzeError>> {
    let Checked { file, expanded, .. } = checked;
    let checking = Checking::new(checked);
    let mut errors = Vec::new();
    if let Err(e) = check_routes_root(file, true) {
        errors.push(e);
    }
    let Some(root) = file.components.first() else {
        return Err(vec![AnalyzeError {
            id: "analyze-no-component",
            message: "a file needs a component".into(),
            span: Span::point(1, 1),
            related: Vec::new(),
        }]);
    };
    if !root.props.is_empty() {
        // A helper written above the root becomes the root (LLP 1156.002 D9).
        let below = if file.components.len() > 1 {
            format!(
                "; if `{}` is a helper, move it below the component the app starts from",
                root.name
            )
        } else {
            String::new()
        };
        errors.push(AnalyzeError {
            id: "analyze-root-props",
            message: format!("the root component (the first in the file) takes no props{below}"),
            span: root.span,
            related: Vec::new(),
        });
    }
    for (ci, c) in file.components.iter().enumerate() {
        let scoped = if ci == 0 { &expanded.root } else { c };
        let checked_view = checking.authored(ci);
        errors.extend(check_tasks(c));
        // The root's actions with every call expanded: a caller's sends and
        // writes and its callees' are one commit (LLP 1088 D8, LLP 1089 D3,
        // D5, D6).
        errors.extend(check_mutation_then(scoped));
        errors.extend(sends::check(scoped));
        if ci == 0 {
            errors.extend(gates::check(scoped, &file.fns));
        }
        let view = View {
            checking: &checking,
            actions: checking.actions(ci),
            shapes: checking.shapes(),
        };
        errors.extend(check_view(&checked_view, &view));
    }
    errors.extend(check_controls(&checking.expanded()).err());
    errors.extend(arity::check(&checking).err());
    // A used child is read twice, lifted into the expanded root and as
    // authored: one mistake is one refusal.
    let mut seen = BTreeSet::new();
    errors.retain(|e| seen.insert((e.id, e.span)));
    if errors.is_empty() {
        Ok(Analysis {})
    } else {
        Err(errors)
    }
}

/// `mutation m as shape T then action` names an action that takes nothing:
/// it reads the answer from `m`, as the view does (LLP 1016.001).
fn check_mutation_then(c: &Component) -> Vec<AnalyzeError> {
    let mut errors = Vec::new();
    for m in &c.mutations {
        let result = (|| -> Result<(), AnalyzeError> {
            let Some((name, span)) = &m.then else {
                return Ok(());
            };
            let Some(a) = c.actions.iter().find(|a| &a.name == name) else {
                return err(
                    "analyze-unknown-action",
                    format!("`{name}` is not an action"),
                    *span,
                );
            };
            // A child's lifted action takes its captured props (`@capture:…`),
            // which its `then` passes (LLP 1035.005.004 D6).
            let declared = a.params.iter().filter(|p| !p.name.starts_with('@')).count();
            if declared > 0 {
                return err(
                    "analyze-handler-arity",
                    format!(
                        "`{}` takes {} parameter(s); an answer passes none (read it from `{}`)",
                        contract_syntax::inline::calls::shown(&a.name),
                        declared,
                        contract_syntax::inline::calls::shown(&m.name)
                    ),
                    *span,
                );
            }
            if let Some(send) = a
                .effects()
                .into_iter()
                .find(|e| e.send && e.target == m.name)
            {
                // Through a call, the call is named (LLP 1089 D5).
                let through = match send.call {
                    Some((callee, call)) => format!(
                        " (it calls `{}` at line {}, which sends it)",
                        contract_syntax::inline::calls::shown(callee),
                        call.line
                    ),
                    None => String::new(),
                };
                return err(
                "analyze-then-self-send",
                format!(
                    "`{}` cannot send `{}`{through}: it runs when that mutation answers. To repeat while a condition holds, declare a task: `task NAME when COND`, with `every(ms, action)` on the next indented line",
                    contract_syntax::inline::calls::shown(&a.name),
                    contract_syntax::inline::calls::shown(&m.name)
                ),
                send.span,
            );
            }
            Ok(())
        })();
        errors.extend(result.err());
    }
    errors
}

fn check_tasks(c: &Component) -> Vec<AnalyzeError> {
    let mut errors = Vec::new();
    // A task's action, and a sequence's `ended=` (LLP 1125 D2): each runs
    // as a timer does, with no arguments.
    let ended = c.sequences.iter().filter_map(|q| q.ended.as_ref());
    for (name, span) in c
        .tasks
        .iter()
        .map(|t| (&t.timer.1, t.timer.2))
        .chain(ended.map(|(n, s)| (n, *s)))
    {
        let result = (|| -> Result<(), AnalyzeError> {
            let Some(a) = c.actions.iter().find(|a| &a.name == name) else {
                return err(
                    "analyze-unknown-action",
                    format!("`{name}` is not an action"),
                    span,
                );
            };
            if !a.params.is_empty() {
                return err(
                    "analyze-handler-arity",
                    format!(
                        "`{}` takes {} parameter(s); a timer passes none",
                        a.name,
                        a.params.len()
                    ),
                    span,
                );
            }
            Ok(())
        })();
        errors.extend(result.err());
    }
    errors
}

/// The handler attributes (the web's events, LLP 1005 §3): `press`,
/// `change`, `input`, `hover`, `focus`, `blur`, `key`, `submit`, `load`, `message`.
pub const HANDLERS: [&str; 94] = [
    "press",
    "change",
    "input",
    // A file input's picker was dismissed (LLP 1069.002 D2).
    "cancel",
    "close",
    "toggle",
    "select",
    "hover",
    "focus",
    "blur",
    "focusin",
    "focusout",
    "key",
    "keycapture",
    // DOM's `keyup`: the key's release, a modifier's included, bubbling as
    // `key` (keydown) does, with the same name and `KeyboardEvent`.
    "keyup",
    "submit",
    "load",
    "message",
    "contextmenu",
    // A list row's swipe to delete (LLP 1116.020 D1): lowering expands it
    // to the row's swipe and its Delete button's `press`.
    "delete",
    "dblclick",
    // A touch or button went down on the node, and came up or was cancelled
    // (DOM's names; Charlie, 2026-10-03: hold-to-record, LLP 1005 §3); the
    // pointer moved over it or while held (LLP 1056 §3 stage 3). Each may
    // hand its action a `PointerEvent`.
    "pointerdown",
    "pointerup",
    "pointercancel",
    "pointermove",
    // DOM's clipboard events at the focused node (spreadsheet F4, F14);
    // each may hand its action a `ClipboardEvent`.
    "copy",
    "cut",
    "paste",
    // The part of the reader's text selection inside a paragraph (the
    // reader diary); its action may take a `Selection`.
    "selectionchange",
    // DOM's `beforeunload` (studio diary R17): the window closing or the app
    // quitting; an action calling `preventDefault()` keeps it open.
    "beforeunload",
    "beforeinput",
    // `MIDIInput`'s event (LLP 1125 D8), heard as `beforeunload` is: by every
    // mounted element that declares it; it may hand its action a
    // `MIDIMessageEvent`.
    "midimessage",
    // DOM's `wheel` (studio diary R3): a wheel's or a trackpad's scroll, and
    // a pinch as a Control-held wheel; it may hand its action a `WheelEvent`.
    "wheel",
    // DOM's `drop` of files from outside (studio diary R19): each a `doc:`
    // handle in the `DragEvent` its action may take. `dragenter` and
    // `dragleave` bracket a file drag over the node, with the same record,
    // `dragover` tells it where the drag is (LLP 1094.000 D18), and
    // `dragstart` and `dragend` bracket a drag of the node itself (D16).
    "drop",
    "dragenter",
    "dragover",
    "dragleave",
    "dragstart",
    "dragend",
    // A press on an inline atom of a Markdown text or field (LLP 1045.000
    // D7); it may hand its action an `AtomEvent`.
    "atompress",
    "swiperight",
    // Its mirror (Charlie, 2026-11-10).
    "swipeleft",
    // The platform's discrete swipe in the node's `swipe-flick` direction (LLP
    // 1057.001 §8); no payload.
    "swipe",
    "refresh",
    "scroll",
    // DOM's `scrollend`: a scroll finished, its momentum or animation
    // included; no payload.
    "scrollend",
    // A drag of a scroller began, and let go (Charlie, 2026-11-10): the
    // release may hand its action a `ScrollDragEvent`.
    "scrolldragstart",
    "scrolldragend",
    "pan",
    // A pan that began ended (LLP 1057 §10.6 phase 2): release velocity.
    "panrelease",
    "pinch",
    "pinchrelease",
    "loadedmetadata",
    "durationchange",
    "fullscreenchange",
    "enterpictureinpicture",
    "leavepictureinpicture",
    "pictureinpictureerror",
    "timeupdate",
    "play",
    "playing",
    "pause",
    "ended",
    "waiting",
    "seeking",
    "seeked",
    "ratechange",
    "volumechange",
    "error",
    "canplay",
    // The media session's actions (LLP 1098 D2): no payload, then the
    // `MediaSessionActionDetails` record to take or leave.
    "seekbackward",
    "seekforward",
    "seekto",
    "previoustrack",
    "nexttrack",
    "stop",
    "navigate",
    // The platform's history swipe as it tracks it (LLP 1115.000 D5.5),
    // on the navigation root: a `HistorySwipeEvent` to take or leave.
    "historyswipe",
    // An iframe's guest, by the Navigation API's names (LLP 1020.002 D2):
    // each may hand its action a `FrameNavigation`.
    "currententrychange",
    "navigatesuccess",
    "navigateerror",
    // A guest's window request and its downloads (LLP 1020.002 D5), with a
    // `FrameNewWindow` or a `FrameDownload`.
    "newwindow",
    "download",
    // A frame's `captureScreenshot` answered (LLP 1020.002 D7), with a
    // `FrameCapture`.
    "capture",
    // An agent-controlled frame's dialog (LLP 1020.002 D9), with a
    // `FrameUserPrompt`.
    "userpromptopened",
    "heightrelease",
    "transformgeometry",
    "transformrelease",
    "reorderdrop",
    "reordertargetchange",
    "reachstart",
    "reachend",
    // The element resize event, ResizeObserver's: an action given to
    // `resize`, whose string is CSS's property ([`is_handler`]).
    "resize",
    "intersect",
];

/// Whether `name=value` is a handler: one of [`HANDLERS`], except `resize`
/// with anything but an action (an `Ident` or a `Call`, never valid CSS
/// there), which is CSS's `resize` property, and `capture` with anything
/// but an action, which is a file input's attribute (refused by lowering).
pub fn is_handler(name: &str, value: &Expr) -> bool {
    HANDLERS.contains(&name)
        && (!matches!(name, "resize" | "capture")
            || matches!(value, Expr::Ident(..) | Expr::Call(..)))
}

/// What a handler's event carries as its action's last argument: `input`
/// and `change` the new value (a text field's text, a checkbox's checked
/// state: LLP 1069.001 D4), `hover` whether the pointer is over, `key` the
/// key's name, `message` the posted string; the others nothing. An event
/// may then offer its record ([`contract_types::event_record`]).
pub fn handler_payload(attr: &str) -> Option<&'static str> {
    match attr {
        "change"
        | "input"
        | "key"
        | "keycapture"
        | "keyup"
        | "message"
        | "navigate"
        | "error"
        | "pictureinpictureerror" => Some("string"),
        "timeupdate" | "durationchange" => Some("number"),
        "hover" | "fullscreenchange" | "reordertargetchange" => Some("bool"),
        "select" => Some("MarkdownSelection"),
        _ => None,
    }
}

/// The permitted action parameter counts after an event appends its payload.
/// `None` means that this event forbids the supplied explicit arguments.
/// Analysis and lowering share this rule, including navigate's optional payload.
/// A list's edges and a pull to refresh carry no payload, so their action takes
/// exactly the arguments bound at the site (LLP 1054.000.006).
pub fn handler_arity(attr: &str, given: usize) -> Option<std::ops::RangeInclusive<usize>> {
    if attr == "navigate" {
        return (given == 0).then_some(0..=1);
    }
    let payload = match attr {
        "pinch" | "pinchrelease" => 3,
        "transformgeometry" => 4,
        "transformrelease" => 6,
        "scroll" | "pan" | "panrelease" | "heightrelease" | "reorderdrop" | "resize" => 2,
        _ => usize::from(handler_payload(attr).is_some()),
    };
    // Then the event's record, the action's to take or leave.
    let record = usize::from(contract_types::event_record(attr).is_some());
    Some(given + payload..=given + payload + record)
}

/// Whether an action whose parameters are `params` (its bound arguments
/// first) can be `attr=`'s with `given` bound ([`handler_arity`]). The
/// event's optional record is taken by a last parameter of the record's
/// type, or one left to inference; any other type there is an argument
/// left unbound, an arity mistake, as it was before the event offered a
/// record (`press` and its `MouseEvent`).
pub fn handler_accepts(attr: &str, given: usize, params: &[Ty]) -> bool {
    let Some(range) = handler_arity(attr, given) else {
        return false;
    };
    if !range.contains(&params.len()) {
        return false;
    }
    match contract_types::event_record(attr) {
        Some(record) if params.len() == *range.end() && range.start() < range.end() => {
            matches!(params.last(), Some(Ty::Record(r)) if r == record)
                || matches!(params.last(), Some(Ty::Unknown))
        }
        _ => true,
    }
}

/// Declaration facts and action signatures, without a second route to the view tree.
struct View<'a> {
    checking: &'a Checking<'a>,
    actions: &'a [contract_syntax::Action],
    shapes: &'a Shapes,
}

fn check_view(nodes: &contract_checking::View<'_>, view: &View<'_>) -> Vec<AnalyzeError> {
    let mut errors = Vec::new();
    for (n, scope) in nodes.scoped() {
        check_node(n, &scope, view, &mut errors);
    }
    errors
}

fn check_node(n: Visit<'_>, scope: &Scope, view: &View<'_>, errors: &mut Vec<AnalyzeError>) {
    let checking = view.checking;
    let result = (|| -> Result<(), AnalyzeError> {
        if let Some((tag, _, attrs)) = n.element() {
            let control = contract_syntax::payload_control(tag, attrs);
            for a in attrs {
                if is_handler(&a.name, &a.value) {
                    errors.extend(check_handler(&a.name, &a.value, scope, a.span, control, view).map_err(
                            |mut e| {
                                // A hyphenated tag is a native module's (LLP 1024 D1): an
                                // event's name there is the box's handler, never a prop.
                                if tag.contains('-') && matches!(e.id, "analyze-handler-shape" | "analyze-unknown-action") {
                                    e.message.push_str(&format!("; on `{tag}` `{}` is an event, so give the module prop another name", a.name));
                                }
                                e
                            },
                        ).err());
                }
            }
        } else if let Some((declaration, name, args)) = n.component_use() {
            let span = n.span();
            if declaration.is_none() {
                return err(
                    "analyze-unknown-component",
                    checking.unknown_component_message(name),
                    span,
                );
            }
            let mut seen = BTreeSet::new();
            for a in args {
                if !seen.insert(a.name.clone()) {
                    return err(
                        "analyze-duplicate-arg",
                        format!("`{}` given twice", a.name),
                        a.span,
                    );
                }
            }
        }
        Ok(())
    })();
    errors.extend(result.err());
}

fn check_handler(
    attr: &str,
    value: &Expr,
    scope: &Scope,
    span: Span,
    control: Option<&str>,
    view: &View<'_>,
) -> Result<(), AnalyzeError> {
    let (name, args) = match value {
        Expr::Ident(n, _) => (n.as_str(), &[][..]),
        Expr::Call(n, args, _) => (n.as_str(), args.as_slice()),
        // A handler chosen by a condition is one action that chooses (LLP 1156.002 D8).
        Expr::Ternary(..) => {
            return err(
                "analyze-handler-shape",
                format!("`{attr}=` needs an action name or `action(args)`, not a condition: write one action that chooses, `action pick {{ if cond {{ a() }} else {{ b() }} }}`, and `{attr}=pick`"),
                span,
            )
        }
        _ => {
            return err(
                "analyze-handler-shape",
                format!("`{attr}=` needs an action name or `action(args)`"),
                span,
            )
        }
    };
    let Some((r, t)) = scope.lookup(name) else {
        return err(
            "analyze-unknown-action",
            format!("`{name}` is not an action"),
            span,
        );
    };
    let Ty::Action(params) = t else {
        return err(
            "analyze-unknown-action",
            format!("`{name}` is not an action"),
            span,
        );
    };
    if !matches!(r, Ref::Action(_) | Ref::Prop(_)) {
        return err(
            "analyze-unknown-action",
            format!("`{name}` is not an action"),
            span,
        );
    }
    let given = args.len();
    // A prop of bare `action` type has unknown arity; only a real action is checked.
    if let Ref::Action(index) = r {
        let checked_attr = contract_syntax::typed_event(attr, control);
        let valid = handler_accepts(checked_attr, given, params);
        if !valid {
            let declared = view.actions.get(index as usize);
            let params: Vec<(String, Ty)> = declared
                .map(|a| {
                    a.params
                        .iter()
                        .map(|p| p.name.clone())
                        .zip(params.iter().cloned())
                        .collect()
                })
                .unwrap_or_default();
            let arg_types: Vec<Option<Ty>> = args
                .iter()
                .map(|a| contract_types::infer(a, scope, view.shapes).ok())
                .collect();
            return err(
                "analyze-handler-arity",
                handler_arity_message(attr, control, name, args, &params, &arg_types),
                span,
            );
        }
        // Then optionally its `ReorderEvent` (LLP 1094 D2), which
        // `handler_accepts` holds to its type.
        if attr == "reorderdrop"
            && params[given..]
                .get(..2)
                .is_none_or(|p| p != [Ty::String, Ty::Option(Box::new(Ty::String))])
        {
            return err(
                "analyze-handler-type",
                "`reorderdrop` supplies string and option<string>, then optionally a `ReorderEvent`",
                span,
            );
        }
        if matches!(
            attr,
            "pan"
                | "panrelease"
                | "pinch"
                | "pinchrelease"
                | "heightrelease"
                | "transformgeometry"
                | "transformrelease"
        ) && params[given..].iter().any(|ty| *ty != Ty::Number)
        {
            return err(
                "analyze-handler-type",
                format!("`{attr}` supplies only numeric payload parameters"),
                span,
            );
        }
    }
    Ok(())
}

// Check the expanded tree: a component can supply a canvas's controls.
fn check_controls(view: &contract_checking::View<'_>) -> Result<(), AnalyzeError> {
    for (node, in_canvas) in view.walk_with(false, |node, in_canvas| {
        *in_canvas || node.element().is_some_and(|(tag, _, _)| tag == "canvas")
    }) {
        if let Some((tag, _, attrs)) = node.element() {
            for attr in attrs.iter().filter(|a| a.name == "action") {
                if !in_canvas || tag != "button" {
                    return err(
                        "analyze-control-parent",
                        "`action` requires a button inside a canvas",
                        attr.span,
                    );
                }
            }
        }
    }
    Ok(())
}

/// Advice for reactive resource arguments that depend on the frame clock.
/// State stops the dependency walk: an action samples it once, rather than every frame.
/// @ref LLP 1086 D12 — EX7 resource freshness diagnostics.
pub fn resource_clock_warnings(file: &File) -> Vec<AnalyzeError> {
    fn live(expr: &Expr, names: &dyn Fn(&str) -> bool) -> bool {
        match expr {
            Expr::Call(name, _, _) if name == "performanceNow" || names(name) => true,
            Expr::Ident(name, _) => names(name),
            // A `let`'s name is live exactly when its value is.
            Expr::Let {
                name, value, body, ..
            } => {
                let value = live(value, names);
                live(body, &|n| if n == name { value } else { names(n) })
            }
            _ => expr
                .scoped_operands()
                .any(|(e, binds)| live(e, &|name| !binds.contains(name) && names(name))),
        }
    }
    let mut functions = BTreeMap::new();
    // Forward references can need one round per declaration; stop once they settle.
    for _ in 0..=file.fns.len() {
        let mut changed = false;
        for f in &file.fns {
            let value = live(&f.body, &|name| {
                !f.params.iter().any(|p| p.name == name) && functions.get(name) == Some(&true)
            });
            changed |= functions.insert(f.name.clone(), value).unwrap_or(false) != value;
        }
        if !changed {
            break;
        }
    }
    let mut out = Vec::new();
    for c in &file.components {
        let mut scope = functions.clone();
        for binding in &c.states {
            scope.insert(binding.name.clone(), false);
        }
        for _ in 0..=c.derives.len() {
            let mut changed = false;
            for binding in &c.derives {
                let value = live(&binding.expr, &|name| scope.get(name) == Some(&true));
                changed |= scope.insert(binding.name.clone(), value).unwrap_or(false) != value;
            }
            if !changed {
                break;
            }
        }
        for r in &c.resources {
            if r.args
                .iter()
                .any(|e| live(e, &|name| scope.get(name) == Some(&true)))
            {
                out.push(AnalyzeError { id: "analyze-resource-clock", span: r.span, related: Vec::new(),
                    message: format!("resource `{}`: performanceNow() changes its arguments every frame and re-requests data; sample the clock into state in an action, then pass that state (or refresh on one shared timer)", r.name) });
            }
        }
    }
    out
}

#[cfg(test)]
mod routes_root_tests {
    use super::*;

    #[test]
    fn root_routes_without_component_explains_use_import() {
        let file = contract_syntax::parse("routes nav\n  home \"/\"\n").unwrap();
        let err = check_routes_root(&file, true).unwrap_err();
        assert_eq!(err.id, "analyze-routes-not-root", "{err:?}");
        assert!(
            err.message.contains("beside a `component` declaration"),
            "{err:?}"
        );
        let imported = check_routes_root(&file, false).unwrap_err();
        assert_eq!(imported.id, "analyze-routes-not-root");
        assert_eq!(imported.message, "`routes` belongs to the app's root file");
    }
}

#[cfg(test)]
mod lifted_child_tests {
    use super::*;

    /// A child used once and the same declarations at the root.
    fn child(body: &str) -> String {
        format!(
            "component App\n  view\n    Child()\ncomponent Child\n{body}  view\n    text \"x\"\n"
        )
    }

    fn analyzed(src: &str) -> (Vec<AnalyzeError>, Vec<AnalyzeError>) {
        let file = contract_syntax::parse(src).unwrap();
        let checked = contract_types::check(&file, |_| false).unwrap();
        (
            check_all(&checked).err().unwrap_or_default(),
            warnings(&checked),
        )
    }

    /// A child's declarations are lifted into the root as `name#hash`; the
    /// diagnostics on them name what the author wrote.
    #[test]
    fn a_lifted_childs_diagnostics_name_what_it_wrote() {
        let cases = [
            ("analyze-send-twice", "  mutation m as shape string\n  action go\n    send m = command(\"x\", \"a\")\n    send m = command(\"x\", \"b\")\n"),
            ("analyze-then-self-send", "  mutation m as shape string then after\n  action after\n    send m = command(\"x\", \"a\")\n"),
            ("analyze-send-assigned", "  mutation m as shape string\n  action go\n    send m = command(\"x\", \"a\")\n    m = some(\"b\")\n"),
            ("analyze-task-gate-clock", "  state toast = \"\"\n  action hide\n    toast = \"\"\n  task hider when performanceNow() > 5\n    after(5000, hide)\n"),
            ("analyze-change-cycle", "  state n = 0\n  action bump\n    n = n + 1\n  task t key=n\n    change(bump)\n"),
        ];
        for (id, body) in cases {
            let (errors, warnings) = analyzed(&child(body));
            let found: Vec<_> = errors
                .iter()
                .chain(&warnings)
                .filter(|e| e.id == id)
                .collect();
            assert!(!found.is_empty(), "{id}: {errors:?} {warnings:?}");
            for e in found {
                assert!(!e.to_string().contains('#'), "{id}: {e}");
            }
        }
    }

    /// One mistake in a used child is one refusal, not one per reading.
    #[test]
    fn a_used_childs_refusal_is_reported_once() {
        for (id, body) in [
            ("analyze-handler-arity", "  state n = 0\n  mutation m as shape string then after\n  action after(x: number)\n    n = x\n"),
            ("analyze-send-twice", "  mutation m as shape string\n  action go\n    send m = command(\"x\", \"a\")\n    send m = command(\"x\", \"b\")\n"),
            ("analyze-then-self-send", "  mutation m as shape string then after\n  action after\n    send m = command(\"x\", \"a\")\n"),
        ] {
            let (errors, _) = analyzed(&child(body));
            let found = errors.iter().filter(|e| e.id == id).count();
            assert_eq!(found, 1, "{id}: {errors:#?}");
        }
    }
}
