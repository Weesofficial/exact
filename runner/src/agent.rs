//! The agent API's read operations, once, for every host.
//!
//! @ref LLP 1012 (agent API v1); `rules/DEFERRED.md` §Agent API
//!
//! `tree`, `state`, and `logs` are answered here from the runner and its
//! kernel — never from a host's mirror of them (a projection that is a
//! parallel reconstruction is the defect exact1's 0495 §4.1 names). The
//! other five operations are the host's: `layout` and `screenshot` read what
//! it renders, `tap` and `type` go through its real input path, `clock`
//! moves its clocks (the runner's through `Runner::advance`; motion's through
//! the host's engine, whose `settle` this module also answers for it).
//!
//! Requests and replies are JSON built and read by hand ([`crate::json`]).

use crate::instance::InstanceStep;
use crate::json::{
    after_key, error, field_bool, field_num, field_str, num, quote, typed_json, untyped_json,
};
use crate::runner::{DataSource, Runner};
use exact_kernel::{Frame, Kernel, NodeRef, PropValue, RowValue, StyleId};
use exact_plan::BindingKind;
use std::fmt::Write as _;

mod lineage;
mod looks;
mod owned;
pub(crate) use owned::declared_name;
mod pending;
mod place;
mod row;
/// A row's value as `node` prints it: the JS target's inspect table (LLP 1122 T2b) writes the same words.
pub use row::row_json;
mod schedule;
mod sound;
mod source;
mod streams;
mod transport;
mod tree;
use tree::props_json;
pub use tree::tagged;

/// Open a scripted streaming 2xx fixture handed off from the web Wasm page (`kind == 12`, LLP 1103).
pub fn open_web_stream_fixture<D: DataSource>(
    runner: &mut Runner<D>,
    ticket: u64,
    payload: &[u8],
) -> Result<Vec<crate::Timed>, crate::RunnerError> {
    runner.open_web_stream_fixture_inner(ticket, payload)
}

/// Whether this launch carries the native agent in either clock mode.
pub fn carried() -> bool {
    matches!(std::env::var("EXACT_AGENT").as_deref(), Ok("1" | "live"))
}

/// Answer one request: `{"op":"tree"}`, `{"op":"state"}`,
/// `{"op":"logs","since":N}`, `{"op":"node","id":V}` — the runner's half
/// of `layout <node>` (LLP 1035.002 D1) — or `{"op":"tags"}`, the identity
/// a host stamps on its own replies (D3). Anything else is an
/// `{"error":…}`.
pub fn handle<D: DataSource>(runner: &Runner<D>, request: &str) -> String {
    let reply = match field_str(request, "op").as_deref() {
        Some("tree") => tree_request(runner, request),
        Some("state") => state_with(runner, request),
        Some("tags") => tags(runner),
        Some("frames") => frames(runner, request, &|_| false),
        Some("holds") => holds(runner),
        // @ref LLP 1103 D3 — the driver's fetch faults, a form of `prefer`:
        // the network is the environment, as `online` is (LLP 1012 §1).
        Some("prefer") if after_key(request, "faults").is_some() => faults(runner, request),
        // Whether the app must finish work an answer started (`must_finish`):
        // what a host's quit waits for, cheaper than `state`.
        Some("background") => format!("{{\"mustFinish\":{}}}", runner.must_finish()),
        // Recent background action endings for diagnostics (LLP 1133.004
        // stage 2). A host drains delivery through `take_ended_actions`.
        Some("actions") => format!("{{\"ended\":{}}}", runner.ended_actions()),
        // What the app's literals declare (LLP 1133.004 stage 2): the
        // notification categories a host registers at launch.
        Some("declared") => runner.declared_values().to_string(),
        // A polled module source's ask in flight (LLP 1133.009 D10 item 7):
        // what a jump waits for before it replies.
        Some("polls") => format!("{{\"asking\":{}}}", runner.polls_asking()),
        // The requests the server holds and the replies landed for them (LLP
        // 1016.000 D9): what `clock held` polls and a clock reply names,
        // cheaper than `state`.
        Some("held") => pending::held(runner),
        // The runner's outstanding work, which time-to-interactive waits on.
        Some("outstanding") => runner.outstanding().json(),
        Some("perf") => crate::perf::reply(runner, request),
        Some("picker") => picker(runner, request),
        // Every view's plan site, and the plan's digest (LLP 1122 D5): what a
        // development page outlines by, without a node's whole explanation.
        Some("sites") => runner.view_sites_json(),
        // A view and each logical ancestor to the root with its plan site (null for none): what a development
        // page walks to move a selection up its call sites (forma/1.16 `inspect` `select`), with no node's rows.
        Some("ancestors") => match field_num(request, "id") {
            Some(n) if n >= 0.0 && n == n.trunc() => lineage::ancestors(runner, n as u32),
            _ => error("ancestors needs a numeric id"),
        },
        Some("node") => node_request(runner, request),
        Some("logs") => logs_request(runner, request),
        Some(other) => error(&format!("unknown op: {other}")),
        None => error("no op"),
    };
    tagged(runner, reply)
}

/// `{"op":"picker","id":I}` (LLP 1069.002 D2): what `showPicker(id)`
/// names, the file input's view, `accept` and `multiple`, for the host that
/// presents it.
pub fn picker<D: DataSource>(runner: &Runner<D>, request: &str) -> String {
    match field_str(request, "id") {
        Some(id) => match runner
            .device_links()
            .picker
            .and_then(|picker| (picker.picker)(runner, &id))
        {
            Some(p) => p.json(&id, true),
            None => error(&format!("no file input with id \"{id}\"")),
        },
        None => error("picker needs an id"),
    }
}

/// `{"op":"node","id":V}`, with `"plan":true` the plan's digest beside it:
/// [`node`] for a request.
pub fn node_request<D: DataSource>(runner: &Runner<D>, request: &str) -> String {
    match field_num(request, "id") {
        Some(n) if n >= 0.0 && n == n.trunc() => {
            let mut reply = node(runner, n as u32);
            if field_bool(request, "plan") && !reply.starts_with("{\"error\"") {
                // The digest and site belong to this exact synchronous read.
                // Kernel incarnations can repeat across host replacements.
                // Only an explicit development inspection computes identity.
                reply.pop();
                reply.push_str(",\"planDigest\":");
                quote(runner.inspection_digest(), &mut reply);
                reply.push('}');
            }
            reply
        }
        _ => error("node needs an id"),
    }
}

/// `{"op":"logs","since":N}`: [`logs`] for a request.
pub fn logs_request<D: DataSource>(runner: &Runner<D>, request: &str) -> String {
    match (after_key(request, "since"), field_num(request, "since")) {
        (None, _) => logs(runner, 0),
        (Some(_), Some(n)) if n >= 0.0 => logs(runner, n as usize),
        (Some(_), _) => error("since must be a non-negative number"),
    }
}

/// `{"op":"tree",…}`: the view tree, or the subtree a `target` names.
pub fn tree_request<D: DataSource>(runner: &Runner<D>, request: &str) -> String {
    tree::request(runner, request)
}

/// `{"generation":G,"epoch":E,"incarnation":I,"clock":C}`: what every reply carries (LLP
/// 1035.002 D3). The runner's own replies are tagged where they are built;
/// a host asks for this after an operation it answered itself.
pub fn tags<D: DataSource>(runner: &Runner<D>) -> String {
    let kernel = runner.kernel();
    format!(
        "{{\"generation\":{},\"epoch\":{},\"incarnation\":{},\"clock\":{}}}",
        runner.generation(),
        kernel.epoch(),
        kernel.incarnation(),
        num(runner.now_ms())
    )
}

fn relative_frame(kernel: &Kernel, node: &NodeRef<'_>) -> Frame {
    // A block's root is in its block's space, not its parent's.
    let (px, py) = node
        .parent
        .filter(|_| kernel.host_block(node.id).is_none())
        .and_then(|p| kernel.node(p))
        .map_or((0.0, 0.0), |p| (p.frame.x, p.frame.y));
    Frame {
        x: node.frame.x - px,
        y: node.frame.y - py,
        ..node.frame
    }
}

/// The kernel's half of `layout agree` (LLP 1080.001 D2), a private
/// message: `{"op":"frames","limit":N}` answers every live node in preorder
/// as `[id, parent|null, x, y, w, h, bits]` — the parent-relative frame a
/// host is sent, a block's root's in its block — with bit 1 for the node's own `display: none`, 2 for an
/// own transform row (`translate`, `translate_z`, `rotate`, `rotate_axis`,
/// `scale`, `transform`) whose value is not the initial one (`scale: 1`,
/// `translate: 0`, `transform: none` move nothing), 4 for a frame the host owns rather than the
/// kernel (`host_owned`: a native content region's), 8 for an inline run,
/// which has no box of its own. Past `limit` (default and most 20,000)
/// nodes the list stops with `complete: false`.
pub fn frames<D: DataSource>(
    runner: &Runner<D>,
    request: &str,
    host_owned: &dyn Fn(u32) -> bool,
) -> String {
    const CAP: usize = 20_000;
    let limit = field_num(request, "limit").map_or(CAP, |n| (n.max(1.0) as usize).min(CAP));
    let transform_rows: Vec<StyleId> = StyleId::ALL
        .into_iter()
        .filter(|r| {
            matches!(
                r.name(),
                "translate" | "translate_z" | "rotate" | "rotate_axis" | "scale" | "transform"
            )
        })
        .collect();
    let initial = exact_kernel::StyleProps::default();
    let kernel = runner.kernel();
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"generation\":{},\"epoch\":{},\"incarnation\":{},\"clock\":{},\"nodes\":[",
        runner.generation(),
        kernel.epoch(),
        kernel.incarnation(),
        num(runner.now_ms())
    );
    let mut count = 0usize;
    let mut complete = true;
    let mut stack: Vec<u32> = kernel.roots().into_iter().rev().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = kernel.node(id) else {
            continue;
        };
        if count == limit {
            complete = false;
            break;
        }
        if count > 0 {
            s.push(',');
        }
        count += 1;
        let f = relative_frame(kernel, &node);
        let mut bits = 0u32;
        if matches!(node.style.get(StyleId::Display), RowValue::Enum("none")) {
            bits |= 1;
        }
        if transform_rows
            .iter()
            .any(|r| node.style.mask.has(*r) && node.style.get(*r) != initial.get(*r))
        {
            bits |= 2;
        }
        if host_owned(id) {
            bits |= 4;
        }
        if node.is_inline_run() {
            bits |= 8;
        }
        let _ = write!(s, "[{id},");
        match node.parent {
            Some(p) => {
                let _ = write!(s, "{p}");
            }
            None => s.push_str("null"),
        }
        let _ = write!(
            s,
            ",{},{},{},{},{bits}]",
            num(f.x as f64),
            num(f.y as f64),
            num(f.width as f64),
            num(f.height as f64)
        );
        stack.extend(node.children().into_iter().rev());
    }
    let _ = write!(s, "],\"complete\":{complete}}}");
    s
}

/// `{"holds":[…],"tickets":[…]}`: the held device requests' tickets, and
/// every ticket still pending, network and device — what a host's `clock
/// settle` reports when a hold remains (LLP 1069.007 D3).
pub fn holds<D: DataSource>(runner: &Runner<D>) -> String {
    let join = |tickets: &mut dyn Iterator<Item = u64>| {
        tickets.map(|t| t.to_string()).collect::<Vec<_>>().join(",")
    };
    let mut all: Vec<u64> = runner.pending().iter().map(|(_, t)| *t).collect();
    all.extend(runner.device_holds().iter().map(|h| h.ticket));
    all.sort_unstable();
    format!(
        "{{\"holds\":[{}],\"tickets\":[{}]}}",
        join(&mut runner.device_holds().iter().map(|h| h.ticket)),
        join(&mut all.into_iter())
    )
}

/// `tap @t <choice>` and `type @t <value>` (LLP 1069.007 D4): the agent
/// answers held device request `t` — `{"op":"tap","ticket":7,"choice":
/// "cancel"}`, `{"op":"type","ticket":7,"text":"…"}`. `None` when the
/// request names no ticket (an ordinary `tap` or `type`). The hold is
/// consumed before the reply, which says `delivery: "substituted"` and never
/// echoes a typed value; the consumed hold goes back to the host, whose
/// capability arm delivers the answer.
pub fn answer<D: DataSource>(
    runner: &mut Runner<D>,
    request: &str,
) -> Option<(String, Option<crate::Hold>)> {
    let op = field_str(request, "op")?;
    // The picker's two writes (LLP 1069.002): under the agent a
    // `showPicker` is held for the agent (D9), and each picked file is named
    // under `app:/tmp/picked/` before a host copies it in (D3).
    if op == "showPicker" {
        return Some((show_picker(runner, request), None));
    }
    if op == "pickedPath" {
        return Some((picked_path(runner, request), None));
    }
    if op == "frameRequest" {
        let reply = runner.hold_frame_request(request);
        return Some((reply.unwrap_or_else(|e| error(&e)), None));
    }
    // A module's listed entry: `tap @ref`, or a relaunch's launch flag (LLP 1133.004 §7).
    if let Some(reply) = runner.listed_op(&op, request) {
        return Some((reply.unwrap_or_else(|e| error(&e)), None));
    }
    // The content index's query, which a system asks with or without tools.
    if op == "entities" {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(request) {
            let Some(kind) = v["kind"].as_str() else {
                return Some((error("entities <kind> [<text>]"), None));
            };
            let found = runner.index_entities(kind, v["matching"].as_str());
            return Some((serde_json::json!({ "entities": found }).to_string(), None));
        }
    }
    // A system's call of a tool (LLP 1133.023 §10).
    if let Some(reply) = runner.call_agent(&op, request) {
        return Some((reply.unwrap_or_else(|e| error(&e)), None));
    }
    if !matches!(op.as_str(), "tap" | "type") || after_key(request, "ticket").is_none() {
        return None;
    }
    // An agent's answer is the person's choice, never a host's refusal
    Some(answer_hold(runner, &op, request, None))
}

/// `{"op":"showPicker","id":I}` or `{…,"view":V}` (LLP 1069.002 D9): hold
/// the file input's picker for an answer; the reply names its ticket.
pub fn show_picker<D: DataSource>(runner: &mut Runner<D>, request: &str) -> String {
    let id = field_str(request, "id").unwrap_or_default();
    let Some(picker) = runner.device_links().picker else {
        return error("the file picker is not linked into this artifact");
    };
    let held = match field_num(request, "view") {
        Some(view) if view >= 0.0 && view <= u32::MAX as f64 && view == view.trunc() => {
            (picker.hold_view)(runner, view as u32)
        }
        Some(_) => Err("showPicker needs a valid view".into()),
        None => (picker.hold)(runner, &id),
    };
    match held {
        Ok(ticket) => format!("{{\"ticket\":{ticket}}}"),
        Err(e) => error(&e),
    }
}

/// `{"op":"pickedPath","name":N}` (LLP 1069.002 D3): the `app:/tmp/picked/`
/// path a picked file named `N` is copied in at.
pub fn picked_path<D: DataSource>(runner: &mut Runner<D>, request: &str) -> String {
    let name = field_str(request, "name").unwrap_or_default();
    let Some(picker) = runner.device_links().picker else {
        return error("the file picker is not linked into this artifact");
    };
    let mut s = String::from("{\"path\":");
    quote(&(picker.picked_path)(runner, &name), &mut s);
    s.push('}');
    s
}

/// A host's answer to held device request `T`, `{"op":"tap","ticket":T,
/// "choice":C}` or `{"op":"type","ticket":T,"text":V}`, as [`answer`]
/// describes for the agent's: a host that presents a held share answers with
/// the sheet's outcome, and with `"refused":"<reason>"` when it failed to
/// present or complete the share, which the runner journals in place of a
/// dismissal (LLP 1069.003).
pub fn answer_ticket<D: DataSource>(
    runner: &mut Runner<D>,
    op: &str,
    request: &str,
) -> (String, Option<crate::Hold>) {
    answer_hold(runner, op, request, field_str(request, "refused"))
}

fn answer_hold<D: DataSource>(
    runner: &mut Runner<D>,
    op: &str,
    request: &str,
    refused: Option<String>,
) -> (String, Option<crate::Hold>) {
    let Some(ticket) = field_num(request, "ticket")
        .filter(|n| *n >= 1.0 && *n <= u32::MAX as f64 && *n == n.trunc())
        .map(|n| n as u64)
    else {
        return (error("ticket must be a positive whole number"), None);
    };
    let reply = if op == "tap" {
        match field_str(request, "choice") {
            Some(choice) => crate::HoldAnswer::Choice(choice),
            None => return (error(&format!("tap @{ticket} needs a choice")), None),
        }
    } else {
        match field_str(request, "text") {
            Some(text) => crate::HoldAnswer::Value(text),
            None => return (error(&format!("type @{ticket} needs a value")), None),
        }
    };
    if runner.holds(ticket) && !runner.device_holds().iter().any(|h| h.ticket == ticket) {
        let e = format!("@{ticket} is a network request; only a held device request is answered");
        return (error(&e), None);
    }
    match runner.answer_hold(ticket, &reply) {
        Ok(hold) => {
            // A share or showFile has nothing to deliver but its journal line
            // (LLP 1069.003 D2, LLP 1069.012 D2), so every host's answer is this one.
            if let (crate::HoldAnswer::Choice(c), Some(s)) = (&reply, runner.device_links().share) {
                match hold.capability.as_str() {
                    "share" => (s.share_answered)(runner, c, refused.as_deref()),
                    "showFile" => (s.show_file_answered)(runner, c, refused.as_deref()),
                    _ => {}
                }
            }
            let mut s = format!("{{\"ticket\":{ticket},\"capability\":");
            quote(&hold.capability, &mut s);
            // The requesting node, for the capability arm that delivers
            // the answer there (a picker's `change` or `cancel`).
            if let Some(node) = hold.node {
                s.push_str(&format!(",\"node\":{node}"));
            }
            // What the app asked for, for an arm that acts on it (an
            // export's `from`, LLP 1069.010 D3): the hold's summary.
            if hold.capability == "export" {
                s.push_str(",\"request\":");
                s.push_str(&hold.args);
            }
            s.push_str(",\"answered\":");
            match &reply {
                crate::HoldAnswer::Choice(c) => quote(c, &mut s),
                crate::HoldAnswer::Value(_) => s.push_str("\"value\""),
            }
            s.push_str(",\"delivery\":\"substituted\"}");
            (s, Some(hold))
        }
        Err(e) => (error(&e), None),
    }
}

/// The view a request's `target` names — a view id, or a testId's first
/// match in preorder on a selected route — and its depth; `None` when the
/// request names none. Shared by `tree` and `perf` (LLP 1079 D2).
pub(crate) fn target<D: DataSource>(
    runner: &Runner<D>,
    request: &str,
) -> Result<Option<(u32, u16)>, String> {
    if after_key(request, "target").is_none() {
        return Ok(None);
    }
    let name = field_str(request, "target");
    let id = field_num(request, "target")
        .filter(|n| *n >= 0.0 && *n <= u32::MAX as f64 && *n == n.trunc());
    if name.is_none() && id.is_none() {
        let op = field_str(request, "op").unwrap_or_default();
        return Err(format!("{op} target must be a view id or testId"));
    }
    let kernel = runner.kernel();
    let locate = |id| {
        let mut node = kernel.node(id)?;
        let mut depth = 0u16;
        while let Some(parent) = node.parent {
            node = kernel.node(parent)?;
            depth = depth.saturating_add(1);
        }
        // The selector index also contains detached nodes; tree reads do not.
        kernel
            .arena()
            .is_root(node.key.index)
            .then_some((id, depth))
    };
    let found = if let Some(id) = id {
        locate(id as u32)
    } else {
        // The first match in preorder on a selected route; a covered
        // screen's copy only when no active one carries the testId.
        let located: Vec<_> = kernel
            .find_by_test_id(name.as_deref().unwrap())
            .into_iter()
            .filter_map(|key| locate(kernel.node_by_key(key)?.id))
            .collect();
        located
            .iter()
            .copied()
            .find(|(id, _)| !runner.inactive(*id))
            .or_else(|| located.first().copied())
    };
    match found {
        Some(found) => Ok(Some(found)),
        None => Err(format!(
            "no view matches {}",
            name.unwrap_or_else(|| num(id.unwrap()).to_string())
        )),
    }
}

/// The tree: every live node in preorder — id, parent, depth, type, props by
/// their schema names, the events it handles, `inactive` when it is under a
/// route its navigation root has not selected, and `hidden` too when that
/// route is not shown (any but one a sheet covers), `unopened` on a tab panel not
/// yet built (LLP 1075.003 §9.14), its children — plus the session generation, kernel epoch
/// and incarnation (the consistency token: nothing moves between two calls
/// unless the agent moved it).
pub fn tree<D: DataSource>(runner: &Runner<D>) -> String {
    tree::all(runner, false)
}

/// What agent output shows for a non-empty password field's value:
/// a fixed mark, whatever its length, as no reply, log or transcript should
/// carry a secret. The app's own state still holds the value.
pub const MASKED: &str = "•••";

/// A field's value as agent output shows it: an `input type="password"`'s,
/// when not empty, is [`MASKED`]; any other is itself (a `textarea` has no
/// password type in HTML, and shows its text). Every host's tree and `type`
/// reply passes its value through this.
pub fn shown_value<'a>(props: &exact_kernel::PropList, value: &'a str) -> &'a str {
    use exact_kernel::PropId;
    if !value.is_empty()
        && props.str(PropId::Type) == Some("password")
        && props.str(PropId::SemanticTag) != Some("textarea")
    {
        MASKED
    } else {
        value
    }
}

/// `state`'s reply with every string a live password field holds shown as
/// [`MASKED`], as the tree shows the field: the slot it writes, and a derive
/// or answer that copies it, are the same secret (LLP 1156.001 D6). A value
/// is matched whole, as a JSON string, so a longer string that contains it
/// is left as it is. `expect state` asks `"reveal":true` to compare, and prints
/// nothing it read.
fn masked<D: DataSource>(runner: &Runner<D>, mut s: String) -> String {
    let kernel = runner.kernel();
    for row in kernel.rows(None).unwrap_or_default() {
        let Some(node) = kernel.node(row.id) else {
            continue;
        };
        let Some(value) = node.props.str(exact_kernel::PropId::Value) else {
            continue;
        };
        if shown_value(node.props, value) == MASKED {
            let mut secret = String::new();
            quote(value, &mut secret);
            s = s.replace(&secret, "\"•••\"");
        }
    }
    s
}

/// A row's token, when it read one (LLP 1121 D7's index): `"token":{"names":
/// […],"text":…,"modes":"axis=value,…","implied":bool}`, `implied` for a
/// boundary's row its author did not write.
fn token_json<D: DataSource>(runner: &Runner<D>, id: u32, row: StyleId, s: &mut String) {
    let Some((names, text, modes, implied)) = runner.row_token(id, row) else {
        return;
    };
    token_fields(&names, &text, &modes, implied, s);
}

/// `,"token":{…}` (`token_json`'s).
pub(super) fn token_fields(
    names: &[String],
    text: &str,
    modes: &str,
    implied: bool,
    s: &mut String,
) {
    s.push_str(",\"token\":{\"names\":[");
    for (i, n) in names.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        quote(n, s);
    }
    s.push_str("],\"text\":");
    quote(text, s);
    s.push_str(",\"modes\":");
    quote(modes, s);
    let _ = write!(s, ",\"implied\":{implied}}}");
}

/// One node, explained (LLP 1035.002 D1): every row it sets or inherits with
/// where the value came from — `authored` (the own row), `inherited` from
/// the ancestor whose own row won (CSS inheritance, LLP 1035.000 D1), the
/// `style` or `heading` that gives it (LLP 1115.000 D12.2), or `initial`
/// ([`source::write`]) — its props, the plan site it was instantiated from with the
/// instance path to it (D6), and the kernel's frames: `frame` relative to
/// the parent (a block's root in its own block), `absolute` in the root's
/// space or the viewport when the host places its block (as `frame()`
/// reports it), `content` when it scrolls, a scroller's D13 and D14 terms
/// (`scrollTerms`), another box's reach where it reaches (`reach`), and an `edge-effect` bar's
/// registration (`barEdgeEffect`).
/// Observations of the runner's memory, tagged with the generation, epoch and
/// incarnation; a host adds the spaces and what it mounted. An id that is
/// not a live node in this incarnation is refused by name.
pub fn node<D: DataSource>(runner: &Runner<D>, id: u32) -> String {
    let kernel = runner.kernel();
    let Some(node) = kernel.node(id) else {
        return error(&format!(
            "stale node #{id} (incarnation {})",
            kernel.incarnation()
        ));
    };
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"generation\":{},\"epoch\":{},\"incarnation\":{},\"clock\":{},\"id\":{id},\"type\":",
        runner.generation(),
        kernel.epoch(),
        kernel.incarnation(),
        num(runner.now_ms())
    );
    quote(node.node_type.name(), &mut s);
    s.push_str(",\"parent\":");
    match node.parent {
        Some(p) => {
            let _ = write!(s, "{p}");
        }
        None => s.push_str("null"),
    }
    let site = runner.site_of(id);
    if let Some((site, path)) = &site {
        let _ = write!(s, ",\"site\":{},\"instance\":[", site.0);
        for (i, step) in path.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            match step {
                InstanceStep::Row { region, key } => {
                    let _ = write!(s, "{{\"region\":{},\"key\":", region.0);
                    untyped_json(key, &mut s);
                    s.push('}');
                }
                InstanceStep::Arm { region, arm } => {
                    let _ = write!(s, "{{\"region\":{},\"arm\":", region.0);
                    match arm {
                        Some(a) => {
                            let _ = write!(s, "{a}");
                        }
                        None => s.push_str("null"),
                    }
                    s.push('}');
                }
            }
        }
        s.push(']');
    }
    if let Some(path) = runner.view_place(id) {
        s.push_str(",\"place\":");
        place::write(&path, &mut s);
    }
    // The app modes it is in (LLP 1121 D5): the window's, overridden by the
    // pins above it (LLP 1122 D5's selected node's tuple).
    if let Some(modes) = runner.modes_of_view_json(id) {
        s.push_str(",\"modes\":");
        s.push_str(&modes);
    }
    // An own row the plan binds by an expression is `dynamic` (D5); one it
    // binds by a literal — or that a class expansion or the runner set — is
    // `authored`. The plan's bindings for this node's site say which.
    let plan = runner.plan();
    let dynamic = |row: StyleId| -> bool {
        site.as_ref().is_some_and(|(site, _)| {
            plan.node(*site).bindings.iter().any(|b| {
                let b = plan.binding(b);
                b.kind == BindingKind::Style
                    && StyleId::from_bit(b.id as u32) == Some(row)
                    && !crate::vm::is_literal(plan, plan.code(b.expr))
            })
        })
    };
    s.push_str(",\"style\":{");
    let mut first = true;
    for row in StyleId::ALL {
        let own = node.style.mask.has(row);
        if !own && !row.inherited() {
            continue;
        }
        if !first {
            s.push(',');
        }
        first = false;
        quote(row.name(), &mut s);
        s.push_str(":{\"value\":");
        row::row_json(row, node.computed(row), &mut s);
        // @ref LLP 1121 D7 — the token beside the value, from the index.
        if own {
            token_json(runner, id, row, &mut s);
        }
        source::write(runner, &node, row, own, own && dynamic(row), &mut s);
    }
    s.push('}');
    // @ref LLP 1121 D8 — its state looks' rows, each as a style row is (its
    // value, the token it read), for inspect on a held state (LLP 1122 D8).
    looks::write(runner, &node, &mut s);
    s.push_str(",\"props\":{");
    props_json(&node, &mut s);
    let f = node.frame;
    let absolute = runner.top_layer_open().agent_frame(kernel, node.id, f);
    let frame = relative_frame(kernel, &node);
    let _ = write!(
        s,
        "}},\"frame\":{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}},\"absolute\":{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}",
        num(frame.x as f64),
        num(frame.y as f64),
        num(frame.width as f64),
        num(frame.height as f64),
        num(absolute.x),
        num(absolute.y),
        num(absolute.width),
        num(absolute.height)
    );
    // @ref LLP 1043.000 §3 D4, §8 — leaf-local geometry, or why auto height refused it.
    if !node.flow_shapes().is_empty() {
        s.push_str(",\"flow_shapes\":[");
        for (i, shape) in node.flow_shapes().iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            shape.write_json(&mut s);
        }
        s.push(']');
    }
    if let Some(refusal) = node.flow_refusal() {
        s.push_str(",\"flow_skipped\":");
        quote(refusal.message(), &mut s);
    }
    // @ref LLP 1093 D12 — a box's fragments and a container's columns, in
    // the root's space as `absolute` is.
    let rect = |s: &mut String, x: f32, y: f32, w: f32, h: f32| {
        let _ = write!(
            s,
            "\"x\":{},\"y\":{},\"w\":{},\"h\":{}",
            num(x as f64),
            num(y as f64),
            num(w as f64),
            num(h as f64)
        );
    };
    if let Some(frags) = kernel.fragments(node.key) {
        s.push_str(",\"column_fragments\":[");
        for (i, g) in frags.iter().enumerate() {
            s.push_str(if i > 0 { ",{" } else { "{" });
            rect(&mut s, f.x + g.x, f.y + g.y, g.width, g.height);
            if g.lines.1 > g.lines.0 {
                let _ = write!(s, ",\"lines\":[{},{}]", g.lines.0, g.lines.1);
            }
            s.push('}');
        }
        s.push(']');
    }
    if let Some(columns) = kernel.columns(node.key) {
        s.push_str(",\"columns\":[");
        for (i, c) in columns.columns.iter().enumerate() {
            s.push_str(if i > 0 { ",{" } else { "{" });
            rect(&mut s, f.x + c.x, f.y + c.y, c.width, c.height);
            let _ = write!(s, ",\"holds\":{}}}", c.holds);
        }
        s.push(']');
    }
    if let Some(refusal) = kernel.fragment_refusal(node.key) {
        s.push_str(",\"fragment_skipped\":");
        quote(refusal.message(), &mut s);
    }
    if node.content != (0.0, 0.0) {
        let _ = write!(
            s,
            ",\"content\":{{\"w\":{},\"h\":{}}}",
            num(node.content.0 as f64),
            num(node.content.1 as f64)
        );
    }
    // A scroller's terms for its host's writer (LLP 1123 D13, D14), each top right bottom left
    if let Some(t) = kernel.scroll_terms(node.key) {
        let edges = |v: [f32; 4]| v.map(|x| num(x as f64).to_string()).join(",");
        let _ = write!(
            s,
            ",\"scrollTerms\":{{\"reach\":[{}],\"reserved\":[{}],\"keyboard\":[{}],\"bandReaches\":[{}],\"container\":[{}]}}",
            edges(t.reach),
            t.reserved.map(|r| r.map_or("null".into(), |x| num(x as f64).to_string())).join(","),
            edges(t.keyboard),
            t.band_reaches.map(|b| b.to_string()).join(","),
            t.container.map(|c| c.to_string()).join(",")
        );
    }
    // A non-scrolling box's reach (LLP 1123 D13) where it reaches on some edge, each top right
    // bottom left
    if let Some(r) = kernel
        .box_reach(node.key)
        .filter(|r| r.iter().any(|&x| x != 0.0))
    {
        let _ = write!(
            s,
            ",\"reach\":[{}]",
            r.map(|x| num(x as f64).to_string()).join(",")
        );
    }
    // A box's extension (LLP 1123 D13): how far its picture is mirrored past its border box, each
    // top right bottom left
    if let Some(e) = kernel.extension(node.key) {
        let _ = write!(
            s,
            ",\"extension\":[{}]",
            e.map(|x| num(x as f64).to_string()).join(",")
        );
    }
    // An `edge-effect` bar's registration (LLP 1123 D12)
    if let Some(b) = kernel.bar_edge_effect(node.key) {
        let scroller = b.scroller.and_then(|k| kernel.node_by_key(k)).map(|n| n.id);
        let _ = write!(
            s,
            ",\"barEdgeEffect\":{{\"edge\":\"{}\",\"scroller\":{}}}",
            b.edge.name(),
            scroller.map_or("null".into(), |id| id.to_string())
        );
    }
    // LLP 1056 §5: a 2D canvas's last list, readable (bounded: 200 lines,
    // 16 KiB), wherever inspection is linked.
    {
        if let Some(lines) = runner.canvas_describe(id) {
            s.push_str(",\"canvasList\":[");
            for (i, line) in lines.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                quote(line, &mut s);
            }
            s.push(']');
        }
    }
    s.push('}');
    s
}

/// The state: the clock and every slot, derive, and resource by the name the
/// plan declares, as typed JSON (records carry their field names); a child's
/// resources by instance path; the requests in flight; the names the store
/// holds (LLP 1018); the active head's fields (LLP 1048.003 D1).
pub fn state<D: DataSource>(runner: &Runner<D>) -> String {
    state_with(runner, "{}")
}

/// [`state`] for a request, which may ask `"sounds":"all"` (LLP 1096 D10).
pub fn state_with<D: DataSource>(runner: &Runner<D>, request: &str) -> String {
    state_at(runner, request, runner.now_ms())
}

/// Read committed state, evaluating the sound journal at the observation time.
pub fn state_at<D: DataSource>(runner: &Runner<D>, request: &str, observed_ms: f64) -> String {
    let plan = runner.plan();
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"generation\":{},\"epoch\":{},\"incarnation\":{},\"clock\":{},\"slots\":{{",
        runner.generation(),
        runner.kernel().epoch(),
        runner.kernel().incarnation(),
        num(runner.now_ms())
    );
    let mut first = true;
    for (i, row) in plan.slots.iter().enumerate() {
        if row.owner.is_some() {
            // A row slot has a value per row, not one here (LLP 1017 P4c).
            continue;
        }
        if !first {
            s.push(',');
        }
        first = false;
        quote(plan.str(row.name), &mut s);
        s.push(':');
        match runner.slot_at(i) {
            Some(v) => typed_json(plan, row.ty, v, &mut s),
            None => s.push_str("null"),
        }
    }
    s.push_str("},\"replacement\":");
    runner.replacement_state_json(&mut s);
    s.push_str(",\"language\":{\"lang\":");
    quote(runner.resolved_locale(), &mut s);
    s.push_str(",\"dir\":");
    quote(runner.direction(), &mut s);
    // The host's date and place facts (LLP 1027.000.000 D3), so two agent
    // runs compare without an app that declares `exactTime`.
    let (time, place) = (runner.wall_time(), runner.place());
    let _ = write!(
        s,
        "}},\"time\":{{\"epochAtZero\":{},\"utcOffset\":{},\"locale\":",
        num(time.epoch_at_zero),
        num(time.utc_offset)
    );
    quote(&place.locale, &mut s);
    s.push_str(",\"timeZone\":");
    quote(&place.time_zone, &mut s);
    let _ = write!(s, ",\"seed\":{}", num(place.seed));
    // The device facts (LLP 1069.000; LLP 1069.007 D2), by their web names,
    // whether or not the app declares a source that reads them.
    let (media, page, fold) = (
        runner.viewport().preferences,
        runner.page(),
        runner.viewport().fold,
    );
    let (files, pictures, partition) = (
        page.can_share_files,
        page.can_share_pictures,
        page.iframe_partition,
    );
    let _ = write!(
        s,
        "}},\"device\":{{\"prefersReducedMotion\":{},\"prefersReducedTransparency\":{},\"prefersContrast\":\"{}\",\"prefersColorScheme\":\"{}\",\"visibilityState\":\"{}\",\"onLine\":{},\"canShare\":{},\"canShareFiles\":{files},\"canSharePictures\":{pictures},\"canOpenFiles\":{},\"iframePartition\":{partition},\"hasFocus\":{},\"rootFontSize\":{},\"devicePosture\":\"{}\",\"horizontalViewportSegments\":{},\"verticalViewportSegments\":{},\"colorGamut\":\"{}\",\"dynamicRange\":\"{}\"",
        media.reduced_motion,
        media.reduced_transparency,
        media.contrast.keyword(),
        media.color_scheme(),
        page.visibility_state(),
        page.on_line,
        page.can_share,
        page.can_open_files,
        page.has_focus,
        num(runner.root_font_size()),
        fold.posture.keyword(),
        fold.cols,
        fold.rows,
        media.gamut.keyword(),
        if media.high_dynamic_range { "high" } else { "standard" }
    );
    s.push_str(",\"displayMode\":");
    quote(media.display_mode.keyword(), &mut s);
    s.push_str(",\"screenReader\":");
    quote(media.screen_reader.keyword(), &mut s);
    s.push_str(",\"navigationType\":");
    quote(page.navigation_type(), &mut s);
    let _ = write!(
        s,
        ",\"persisted\":{},\"restores\":{},\"background\":{}",
        page.persisted,
        page.restores,
        page.in_background()
    );
    let _ = write!(s, ",\"frozen\":{}", page.frozen);
    let _ = write!(s, ",\"presented\":{}", runner.presented().value());
    s.push_str(",\"gpuTier\":");
    quote(page.gpu_tier(), &mut s);
    s.push('}');
    // The driver's fetch faults (LLP 1103 D3), when any are armed or spent.
    if !runner.faults().is_empty() {
        s.push_str(",\"faults\":");
        s.push_str(&runner.faults().json());
    }
    s.push_str(",\"derives\":{");
    for (i, row) in plan
        .derives
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.unsettled)
    {
        let name = plan.str(row.name);
        if !s.ends_with('{') {
            s.push(',');
        }
        quote(name, &mut s);
        s.push(':');
        match runner.derive_at(i) {
            Some(v) => typed_json(plan, row.ty, v, &mut s),
            None => s.push_str("null"),
        }
    }
    s.push_str("},\"resources\":{");
    for (i, row) in runner.declared_resources().iter().enumerate() {
        if row.owner.is_some() {
            // Each instance has its own, listed under it below.
            continue;
        }
        if !s.ends_with('{') {
            s.push(',');
        }
        quote(plan.str(row.name), &mut s);
        s.push(':');
        match runner.shown_resource_at(i) {
            Some(v) => typed_json(plan, row.ty, v, &mut s),
            None => s.push_str("null"),
        }
    }
    s.push('}');
    owned::state(runner, &mut s);
    // The writes shown over resources until they end or are answered.
    let writes = runner.writes();
    if !writes.is_empty() {
        s.push_str(",\"writes\":[");
        for (i, (id, mutation, landed)) in writes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("{{\"id\":{id},\"mutation\":"));
            quote(mutation, &mut s);
            s.push_str(if *landed {
                ",\"landed\":true}"
            } else {
                ",\"landed\":false}"
            });
        }
        s.push(']');
    }
    // Why each failed resource failed (app farm round 1: a shape refusal
    // showed only in the journal while the view kept its placeholder).
    let _ = write!(s, ",\"mutationRequests\":{}", runner.mutation_requests());
    let failed = runner.failed_resources();
    if !failed.is_empty() {
        s.push_str(",\"failed\":{");
        for (i, (name, why)) in failed.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            quote(name, &mut s);
            s.push(':');
            quote(why, &mut s);
        }
        s.push('}');
    }
    let failed_muts = runner.failed_mutations();
    if !failed_muts.is_empty() {
        s.push_str(",\"mutationFailures\":{");
        for (i, (name, code, message)) in failed_muts.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            quote(name, &mut s);
            s.push_str(":{\"code\":");
            quote(code, &mut s);
            s.push_str(",\"message\":");
            quote(message, &mut s);
            s.push('}');
        }
        s.push('}');
    }
    crate::perf::failures(runner, &mut s);
    runner.resource_inspection(&mut s);
    s.push(',');
    pending::state(runner, &mut s);
    s.push(',');
    streams::state(runner, &mut s);
    // Native modules, as the runner answers them (LLP 1133.002 §6).
    if let Some(extensions) = runner.extensions_json() {
        let _ = write!(s, ",\"extensions\":{extensions}");
    }
    // The documents the answers watch (LLP 1069.010.000 D1), whether or not
    // the host can listen for them.
    s.push_str(",\"watches\":[");
    let watches = runner.watched_topics();
    let watches = watches.iter().filter_map(|t| {
        t.strip_prefix("doc-watch-recursive:")
            .map(|p| (p, true))
            .or_else(|| t.strip_prefix("doc-watch:").map(|p| (p, false)))
    });
    for (i, (path, recursive)) in watches.enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"path\":");
        quote(path, &mut s);
        let _ = write!(s, ",\"recursive\":{recursive}}}");
    }
    s.push(']');
    // The module's background storage (LLP 1097 D8), where it has any.
    if let Some(b) = runner.background_state() {
        let _ = write!(
            s,
            ",\"background\":{{\"queued\":{},\"inFlight\":{},\"done\":{},\"failed\":{},\"last\":",
            b.queued, b.in_flight, b.done, b.failed
        );
        match &b.last {
            Some(line) => quote(line, &mut s),
            None => s.push_str("null"),
        }
        s.push('}');
    }
    schedule::tasks(runner, &mut s);
    schedule::queued(runner, &mut s);
    // What a module's declared substitute keeps (LLP 1133.004 §7).
    runner.declared_state_json(&mut s);
    // The wake running, else the last (LLP 1133.017 §10).
    if let Some(wake) = runner.wake_state() {
        s.push_str(",\"wake\":");
        s.push_str(&wake.to_string());
    }
    sound::state(runner, request, observed_ms.max(runner.now_ms()), &mut s);
    crate::wakelock::state(runner, &mut s);
    crate::orientation::state(runner, &mut s);
    crate::desktop::state(runner, &mut s);
    transport::state(runner, request, &mut s);
    // The store's names, never its values (LLP 1018 D5).
    s.push_str(",\"store\":[");
    for (i, name) in runner.store_names().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        quote(name, &mut s);
    }
    s.push_str("],\"head\":{");
    let head = runner.head();
    for (i, (name, value)) in head.fields().into_iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        quote(name, &mut s);
        s.push(':');
        match value {
            Some(v) => quote(v, &mut s),
            None => s.push_str("null"),
        }
    }
    match head.status {
        Some(code) => {
            let _ = write!(s, ",\"status\":{code}");
        }
        None => s.push_str(",\"status\":null"),
    }
    let _ = write!(s, ",\"edited\":{}", head.edited);
    s.push_str("},\"delivery\":");
    delivery(runner, &mut s);
    s.push_str(",\"logic\":");
    logic(runner, &mut s);
    // Each virtualized list's snapshot, nested ones included: its axis, its
    // count, its offset's extent and its mounted rows (LLP 1070 G3).
    s.push_str(",\"collections\":");
    s.push_str(&runner.collections_json());
    // The reorder session, if one is under way (LLP 1094 D12).
    s.push_str(",\"reorder\":");
    s.push_str(&runner.reorder_json());
    // Each list's latest scrollIntoView and how it stands (LLP 1070.000).
    s.push_str(",\"scrollIntoView\":");
    s.push_str(&runner.into_view_json());
    // Where each inner list's reader was when its outer row left (Q1).
    s.push_str(",\"kept\":");
    s.push_str(&runner.kept_positions_json());
    s.push_str(",\"canvas\":");
    runner.canvas_state(&mut s);
    // Each surface whose latest record was refused, and why: its readers
    // keep the last record accepted (`set_surface_record`).
    s.push_str(",\"surfaceRefusals\":{");
    for (i, (name, why)) in runner.surface_refusals().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        quote(name, &mut s);
        s.push(':');
        quote(why, &mut s);
    }
    s.push_str("}}");
    if field_bool(request, "reveal") {
        s
    } else {
        masked(runner, s)
    }
}

// The revision comes from the admitted source, not a host's copy of metadata.
// `ready` distinguishes a deferred, paired module from an activated executor.
fn logic<D: DataSource>(runner: &Runner<D>, s: &mut String) {
    let source = runner.data_ref();
    let revision = source.revision();
    let rust = revision
        .and_then(|r| r.strip_prefix("rust:"))
        .and_then(|r| r.split_once(':'))
        .map(|(executor, _)| executor);
    let executor = match rust {
        Some("wasm") if cfg!(target_arch = "wasm32") => Some("browser"),
        Some("wasm") => Some("wasm"),
        Some("native") => Some("native"),
        _ => None,
    };
    s.push_str("{\"revision\":");
    if let Some(revision) = revision {
        quote(revision, s);
    } else {
        s.push_str("null");
    }
    s.push_str(",\"rustExecutor\":");
    if let Some(executor) = executor {
        quote(executor, s);
    } else {
        s.push_str("null");
    }
    let _ = write!(s, ",\"ready\":{}}}", source.ready());
}

/// `state.delivery` (LLP 1030 D7): the `delivery` resource's own fields,
/// mirrored for a smoke test, `metrics.mjs`, and a developer's eyes —
/// whether the app declares that resource or not — plus what only the agent
/// needs: the compatibility id, `L` (is there an update store), and `E`
/// (which executors are linked). An `L = 0` client reads `"embedded"` here,
/// which is the honest statement that nothing can be delivered to it.
fn delivery<D: DataSource>(runner: &Runner<D>, s: &mut String) {
    let d = runner.delivery();
    s.push_str("{\"stream\":");
    quote(&d.stream, s);
    let _ = write!(
        s,
        ",\"seq\":{},\"embeddedSeq\":{},\"staged\":{},\"sunset\":",
        d.seq, d.embedded_seq, d.staged
    );
    // A resource has no absence (LLP 1004 D3), and this mirrors the
    // resource: no sunset is "".
    quote(d.sunset.as_deref().unwrap_or(""), s);
    s.push_str(",\"interpreted\":[");
    for (i, name) in d.interpreted.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        quote(name, s);
    }
    s.push_str("],\"compatibilityId\":");
    quote(&d.compatibility_id, s);
    s.push_str(",\"version\":");
    quote(&d.version, s);
    s.push_str(",\"buildNumber\":");
    quote(&d.build_number, s);
    let _ = write!(s, ",\"production\":{}", d.production);
    s.push_str(",\"refusedReason\":");
    quote(&d.refused_reason, s);
    let _ = write!(s, ",\"refusedSeq\":{}", d.refused_seq);
    s.push_str(",\"L\":");
    quote(&d.store.to_string(), s);
    s.push_str(",\"E\":[");
    for (i, name) in d.executors.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        quote(name, s);
    }
    s.push_str("]}");
}

/// Standard base64 (with padding) — a request or reply body in a batch.
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The inverse of [`base64`]; `None` for anything that is not base64.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for b in text.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The journal from `since`: `{"next":N,"from":M,"lines":[…]}`. `next` is
/// what to pass to read only what is new; `from` is the index of the first
/// line returned — above `since` when the ring has dropped older lines (the
/// oldest go first, silently: `from - since` of them are gone), and never
/// beyond `next`.
pub fn logs<D: DataSource>(runner: &Runner<D>, since: usize) -> String {
    let start = runner.journal_start();
    let lines: Vec<&str> = runner.journal().collect();
    let from = since.clamp(start, start + lines.len());
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"next\":{},\"from\":{from},\"lines\":[",
        start + lines.len()
    );
    for (i, line) in lines.iter().skip(from - start).enumerate() {
        if i > 0 {
            s.push(',');
        }
        quote(line, &mut s);
    }
    s.push_str("]}");
    s
}

fn ids(ids: &[u32], out: &mut String) {
    out.push('[');
    for (i, id) in ids.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{id}");
    }
    out.push(']');
}

/// `prefer` with `faults` (LLP 1103 D3): `{"fail": prefix, "times"?: n}`
/// arms a prefix, `{"pass": prefix}` stops it failing; either way, and with
/// neither, the reply is the session's table as `state.faults` shows it.
fn faults<D: DataSource>(runner: &Runner<D>, request: &str) -> String {
    let table = runner.faults();
    let full_request = request;
    let request = after_key(request, "faults").unwrap_or("{}");
    if after_key(request, "dropStream").is_some() {
        return error("drop stream is unavailable on this host");
    }
    if let Some(source) = field_str(request, "answerSource") {
        let value: serde_json::Value = match serde_json::from_str(full_request) {
            Ok(v) => v,
            Err(e) => return error(&e.to_string()),
        };
        let Some(answer) = value["faults"].get("value") else {
            return error("answer source needs a JSON value");
        };
        let Some(row) = runner
            .plan()
            .sources
            .iter()
            .find(|s| runner.plan().str(s.name) == source)
        else {
            return error(&format!(
                "answer source {source}: the app has no source `{source}`"
            ));
        };
        if let Err(e) = crate::entry::decode_source_answer(runner.plan(), row.ty, answer) {
            return error(&format!("answer source {source}: {e}"));
        }
        if let Err(e) = table.answer_source(&source, answer.clone()) {
            return error(&e);
        }
        runner.announce_source(&source);
    } else if let Some(source) = field_str(request, "failSource") {
        let value: serde_json::Value = match serde_json::from_str(full_request) {
            Ok(v) => v,
            Err(e) => return error(&e.to_string()),
        };
        let message = match value["faults"].get("message") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(s)) => Some(s.as_str()),
            Some(_) => return error("fail source: message must be a string"),
        };
        let times = match value["faults"].get("times") {
            None | Some(serde_json::Value::Null) => None,
            Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                Some(n) if n >= 1 => Some(n),
                _ => return error("fail source: `times` is a positive integer"),
            },
        };
        if let Err(e) = table.arm_source(&source, message, times) {
            return error(&e);
        }
    } else if let Some(source) = field_str(request, "passSource") {
        if !table.pass_source(&source) {
            return error(&format!(
                "pass source \"{source}\": no source fault was armed for it"
            ));
        }
    } else if let Some(prefix) = field_str(request, "answerStream") {
        let value: serde_json::Value = match serde_json::from_str(full_request) {
            Ok(v) => v,
            Err(e) => return error(&e.to_string()),
        };
        let method = match value["faults"].get("method") {
            Some(serde_json::Value::String(s)) => Some(s.as_str()),
            Some(_) => return error("answer stream needs a method name"),
            None => None,
        };
        if let Err(e) = table.answer_stream_method(&prefix, method, &value["faults"]["stream"]) {
            return error(&e);
        }
    } else if let Some(prefix) = field_str(request, "passStream") {
        if !table.pass_stream(&prefix) {
            return error(&format!(
                "pass stream \"{prefix}\": no stream fixture was armed for it"
            ));
        }
    } else if let Some(prefix) = field_str(request, "answer") {
        let value: serde_json::Value = match serde_json::from_str(full_request) {
            Ok(v) => v,
            Err(e) => return error(&e.to_string()),
        };
        let method = match value["faults"].get("method") {
            Some(serde_json::Value::String(s)) => Some(s.as_str()),
            Some(_) => return error("answer fetch needs a method name"),
            None => None,
        };
        if let Err(e) = table.answer_method(&prefix, method, &value["faults"]["response"]) {
            return error(&e);
        }
    } else if let Some(prefix) = field_str(request, "fail") {
        let times = match after_key(request, "times") {
            None => None,
            Some(_) => match field_num(request, "times") {
                Some(n) if n >= 1.0 && n == n.trunc() && n <= u32::MAX as f64 => Some(n as u32),
                _ => return error("fail fetch: `times` is a positive integer"),
            },
        };
        if let Err(e) = table.arm(&prefix, times) {
            return error(&e);
        }
    } else if let Some(prefix) = field_str(request, "pass") {
        if !table.pass(&prefix) {
            return error(&format!(
                "pass fetch \"{prefix}\": no fault was armed for it"
            ));
        }
    }
    format!("{{\"faults\":{}}}", table.json())
}

/// Handle an immediate stream fault before the host's read-only agent operations.
/// The host publishes the returned commits and cancels the retired transports.
pub fn drop_stream<D: DataSource>(
    runner: &mut Runner<D>,
    request: &str,
) -> Option<Result<crate::Advanced, String>> {
    if field_str(request, "op").as_deref() != Some("prefer") {
        return None;
    }
    let faults = after_key(request, "faults")?;
    after_key(faults, "dropStream")?;
    let prefix = field_str(faults, "dropStream").filter(|s| !s.is_empty());
    Some(match prefix {
        Some(prefix) => runner.drop_streams(&prefix),
        None => Err("drop stream needs a URL prefix".into()),
    })
}

#[cfg(test)]
mod tests;
