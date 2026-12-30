//! The streams that `event_streams` in app.json declares (LLP 1016.000 D11).
use super::{App, Plan, Provider};
use exact_plan::{bytecode::instructions, FetchesRow, Opcode};

/// Ends the protocol of a presenter that links the stream reader.
pub const STREAMS: &str = "+streams";

pub const STREAMS_REPAIR: &str = "This presenter was built without streams. Install it again with the `event-streams` Cargo feature.";

/// Ends the protocol of a presenter that also opens WebSocket sources.
pub const SOCKETS: &str = "+sockets";

pub const SOCKETS_REPAIR: &str = "This presenter was built without WebSocket streams. Install it again with the `socket-streams` Cargo feature.";

const REFUSAL: &str = "This Linux window reads no stream. An app reads none with sample rows, a collection without an account, Rust packages or queries, live activities, build facts, signed updates, server regions or a game. Leave one of them out on Linux, or remove event_streams.";

/// The declared resources, one on each line. A resource that reads a WebSocket has ` socket` after
/// its name, as in the rows that the build puts in place of these.
pub(super) fn names(manifest: &serde_json::Value, plan: &Plan) -> String {
    let opens = |name: &str| {
        let resource = plan.resources.iter().find(|r| plan.str(r.name) == name)?;
        let fetch = plan.fetch_named(plan.str(resource.source))?;
        Some(plan.str(fetch.origin).starts_with("ws"))
    };
    let streams = manifest["event_streams"].as_object();
    let names = streams.into_iter().flat_map(|s| s.keys());
    let rows = names.map(|name| match opens(name) {
        Some(true) => format!("{name} socket"),
        _ => name.clone(),
    });
    rows.collect::<Vec<_>>().join("\n")
}

pub(super) fn admit(app: &App, presenter: Provider) -> Result<(), String> {
    use Provider::*;
    if app.streams.is_empty() {
        return Ok(());
    }
    let reads = match presenter.base() {
        Reads | Sends | ReadsCommands | SendsCommands => true,
        #[cfg(feature = "script")]
        Script | Documents => true,
        #[cfg(feature = "account")]
        Account => true,
        #[cfg(all(feature = "account", feature = "providers"))]
        Providers => matches!(app.payload, Some(super::Payload::Account(_))),
        _ => false,
    };
    if !reads {
        return Err(REFUSAL.into());
    }
    if cfg!(not(feature = "event-streams")) {
        return Err(STREAMS_REPAIR.into());
    }
    if cfg!(not(feature = "socket-streams")) && sockets(&app.streams) {
        return Err(SOCKETS_REPAIR.into());
    }
    Ok(())
}

/// Whether one of `streams` opens a WebSocket.
pub fn sockets(streams: &str) -> bool {
    socket_names(streams).next().is_some()
}

pub(super) fn socket_names(streams: &str) -> impl Iterator<Item = &str> {
    streams
        .lines()
        .filter_map(|row| row.strip_suffix(" socket")?.split(' ').next())
}

/// Whether a resource of `streams` reads `source` from a WebSocket.
fn opens(streams: &str, plan: &Plan, source: &str) -> bool {
    let mut readers = plan.resources.iter();
    readers.any(|r| {
        let name = plan.str(r.name);
        plan.str(r.source) == source && socket_names(streams).any(|socket| socket == name)
    })
}

/// Whether `request` is a message on the WebSocket of one of `streams`. Its URL names the source.
pub fn socket_message(streams: &str, plan: &Plan, request: &FetchesRow) -> bool {
    plan.str(request.method) == "socket" && opens(streams, plan, plan.str(request.url))
}

/// Whether a desktop window can open the address of `request`.
pub fn declared_url(streams: &str, plan: &Plan, request: &FetchesRow) -> bool {
    let url = plan.str(request.url);
    let source = plan.sources.get(request.source.0 as usize);
    let socket = source.is_some_and(|source| opens(streams, plan, plan.str(source.name)));
    match socket {
        true => super::socket_url(url),
        false => super::read_url(url),
    }
}

/// Whether `request` opens one of `streams`, and nothing else does.
#[cfg(any(feature = "script", feature = "account"))]
pub(super) fn opened(streams: &str, plan: &Plan, request: &FetchesRow) -> bool {
    plan.str(request.method) == "GET"
        && plan.str(request.body).is_empty()
        && declared_url(streams, plan, request)
        && only_streamed(streams, plan, request)
}

/// Whether each request of `plan` opens one of the app's streams, or is a message on one.
#[cfg(feature = "script")]
pub(super) fn only(app: &App, plan: &Plan) -> bool {
    plan.fetches.iter().all(|r| {
        socket_message(&app.streams, plan, &r)
            || opened(&app.streams, plan, &r) && sends_headers(&app.streams, plan, &r)
    })
}

/// A stream can set its own Accept header when no ordinary read shares the source.
/// Only an account can fill a secret.
pub fn sends_headers(streams: &str, plan: &Plan, request: &FetchesRow) -> bool {
    let mut headers = plan.fetch_parts(request.headers);
    only_streamed(streams, plan, request) && headers.all(|(_, value)| !value.contains("{secret:"))
}

fn only_streamed(streams: &str, plan: &Plan, request: &FetchesRow) -> bool {
    let Some(source) = plan.sources.get(request.source.0 as usize) else {
        return false;
    };
    let mut readers = plan
        .resources
        .iter()
        .filter(|r| r.source == source.name)
        .peekable();
    let streamed = |name: &str| {
        let mut rows = streams.lines().filter_map(|row| row.split(' ').next());
        rows.any(|row| row == name)
    };
    let sent = plan.actions.iter().any(|action| {
        instructions(&plan.code_at(action.body))
            .flatten()
            .any(|i| i.op == Opcode::Send && i.args[1] == u64::from(source.name.0))
    });
    readers.peek().is_some() && readers.all(|r| streamed(plan.str(r.name))) && !sent
}
