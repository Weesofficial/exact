//! Driver faults (LLP 1103): a fetch whose URL starts with an armed prefix
//! fails as a refused connection does, without going out. The table is the
//! session's: one per runner (a native reload's replacement takes over its
//! predecessor's), shared by every source, placement and lane, and consulted
//! where the host would hand a plain request to its transport
//! (`Runner::fault_dispatch`) and before each long-poll attempt
//! (`Runner::fetch_fault`), so each request is counted once. It is the driver's alone: armed by
//! `EXACT_AGENT_FAIL_FETCH` at launch under the agent, or by the agent's
//! `faults` operation.

use super::stream_fixture_spec::{parse_stream_fixture, stream_fixture_json, StreamFixture};
use super::Runner;
use crate::{
    Advanced, DataSource, Dispatch, FailureKind, Outcome, Request, RequestOut, Response, Timed,
    Work,
};
use std::sync::{Arc, Mutex};

/// A long poll's check before each HTTP attempt: a matching fault's network error.
pub type FetchFault = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub(super) fn stream_url(request: &Request) -> Option<Box<str>> {
    let network = request.url.split_once("://").is_some_and(|(scheme, _)| {
        ["http", "https", "ws", "wss"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
    });
    (request.stream
        && network
        && request.long_poll.is_none()
        && !request.upload_progress
        && request.listen.is_none())
    .then(|| request.url.as_str().into())
}

impl<D: DataSource> Runner<D> {
    pub(crate) fn drop_streams(&mut self, prefix: &str) -> Result<Advanced, String> {
        let tickets: Vec<_> = self
            .pending
            .iter()
            .filter(|p| {
                p.completion.is_some()
                    && p.refusal.is_none()
                    && !p.refused
                    && p.stream_url
                        .as_deref()
                        .is_some_and(|url| url.starts_with(prefix))
            })
            .map(|p| p.ticket)
            .collect();
        if tickets.is_empty() {
            return Err(format!("drop stream {prefix:?} matched no open stream"));
        }
        let mut receipts = Vec::new();
        let mut error = None;
        for ticket in tickets {
            let message = "stream dropped by test";
            self.cancel_stream_fixture(ticket);
            // The injected end overtakes any frames waiting on an unfinished mapper.
            self.fail_mapper_turn(ticket, message);
            self.explicit_aborts.push(ticket);
            match self.fulfill(
                ticket,
                Outcome::Failed {
                    kind: FailureKind::Network,
                    message: message.into(),
                },
            ) {
                Ok(Some(receipt)) => receipts.push(Timed {
                    at_ms: self.now_ms,
                    receipt,
                }),
                Ok(None) => {}
                Err(e) => {
                    error.get_or_insert(e);
                }
            }
        }
        Ok(Advanced {
            receipts,
            now_ms: self.now_ms,
            error,
            stopped_on_request: false,
            needs_apply: false,
        })
    }
}

/// Which request family a fault table entry governs (LLP 1103).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FaultFamily {
    /// Plain HTTP fetches (`fail fetch`, `answer fetch`, `pass fetch`).
    #[default]
    Fetch,
    /// HTTP(S) `exactStream` requests (`answer stream`, `pass stream`).
    Stream,
    /// Source-boundary failures (`fail source`, `pass source`).
    Source,
}

/// One armed prefix (D3): how many matching fetches it fails yet (`None`:
/// every one until `pass`), whether it still matches, and how many it has
/// failed since it was armed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// Request family (`fetch`, `stream`, or `source`).
    pub family: FaultFamily,
    /// Matches a URL prefix (`Fetch`/`Stream`) or exact source name (`Source`).
    pub prefix: String,
    /// The HTTP method selected by this response fixture.
    pub method: Option<String>,
    /// Delay before this fixture answers, in milliseconds on the session clock.
    pub after_ms: u32,
    /// The count given at arming, if any.
    pub times: Option<u32>,
    /// What is left of it.
    pub left: Option<u32>,
    /// Fetches it has failed or answered since it was armed; `pass` keeps it.
    pub hits: u32,
    /// Injected failures across replacements, independent of this entry’s response hits.
    pub failure_hits: u32,
    /// `pass` clears it.
    pub armed: bool,
    /// A final HTTP response instead of a connection failure.
    pub response: Option<Arc<Response>>,
    /// A scripted HTTP stream schedule or buffered stream reply (`family == Stream`).
    pub stream: Option<Arc<StreamFixture>>,
    /// Optional custom error message (`family == Source`, `fail source`).
    pub message: Option<String>,
    /// Scripted JSON answer (`family == Source`, `answer source`, #2322).
    pub source_value: Option<serde_json::Value>,
}

/// Outcome of a live source-boundary fault or answer fixture (`family == Source`).
pub(crate) enum SourceFault {
    Fail(String),
    Answer(serde_json::Value),
}

fn response_json(response: &Response, after_ms: u32) -> serde_json::Value {
    let mut value = serde_json::json!({"status": response.status,
        "headers": response.headers.iter().cloned().collect::<std::collections::BTreeMap<_, _>>(),
        "body": String::from_utf8_lossy(&response.body)});
    if after_ms != 0 {
        value["afterMs"] = after_ms.into();
    }
    value
}

fn check_method(method: &str) -> Result<String, String> {
    if method.is_empty()
        || !method
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    {
        return Err("answer fetch: method must be an HTTP token".into());
    }
    Ok(method.into())
}

fn parse_response(value: &serde_json::Value) -> Result<(Response, u32), String> {
    let bad = || {
        "answer fetch needs a status (200–599, excluding redirects), string headers and a text body of at most 64 KiB".to_string()
    };
    let status = value["status"]
        .as_u64()
        .filter(|n| (200..=599).contains(n) && ![301, 302, 303, 307, 308].contains(n))
        .ok_or_else(bad)? as u16;
    let body = value["body"].as_str().ok_or_else(bad)?;
    if body.len() > 64 * 1024 || ([204, 205, 304].contains(&status) && !body.is_empty()) {
        return Err(bad());
    }
    let headers = value["headers"].as_object().ok_or_else(bad)?;
    if headers.len() > 1024 {
        return Err("answer fetch: at most 1024 response headers".into());
    }
    let headers = headers
        .iter()
        .map(|(name, value)| {
            let value = value.as_str().ok_or_else(bad)?;
            if name.eq_ignore_ascii_case("set-cookie")
                || name.eq_ignore_ascii_case("set-cookie2")
                || name.is_empty()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
                || value.chars().any(|c| {
                    c != '\t' && !((' '..='~').contains(&c) || ('\u{80}'..='\u{ff}').contains(&c))
                })
            {
                return Err(bad());
            }
            Ok((
                name.to_ascii_lowercase(),
                value.trim_matches([' ', '\t']).to_string(),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let after_ms = value
        .get("afterMs")
        .map(|v| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| "answer fetch: invalid delay in milliseconds".to_string())
        })
        .transpose()?
        .unwrap_or(0);
    Ok((
        Response {
            status,
            headers,
            body: body.as_bytes().to_vec(),
        },
        after_ms,
    ))
}

fn table_spec(entries: &[Fault]) -> String {
    let n = |c: Option<u32>| c.map_or("-".to_string(), |n| n.to_string());
    entries
        .iter()
        .map(|f| {
            let payload = if f.family == FaultFamily::Source {
                if let Some(answer) = &f.source_value {
                    serde_json::json!({ "source": true, "answer": answer }).to_string()
                } else {
                    match &f.message {
                        Some(msg) => {
                            serde_json::json!({ "source": true, "message": msg }).to_string()
                        }
                        None => serde_json::json!({ "source": true }).to_string(),
                    }
                }
            } else if let Some(stream) = &f.stream {
                serde_json::json!({ "stream": stream_fixture_json(stream) }).to_string()
            } else {
                f.response
                    .as_ref()
                    .map(|r| response_json(r, f.after_ms).to_string())
                    .unwrap_or_default()
            };
            format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}{}\n",
                f.prefix,
                n(f.times),
                n(f.left),
                f.hits,
                u8::from(f.armed),
                payload,
                f.failure_hits,
                f.method
                    .as_ref()
                    .map(|m| format!("\t{m}"))
                    .unwrap_or_default()
            )
        })
        .collect()
}

fn table_fits(entries: &[Fault]) -> Result<(), String> {
    // Both cumulative counts can grow while the table must remain reloadable.
    let growth: usize = entries
        .iter()
        .map(|f| 20 - f.hits.to_string().len() - f.failure_hits.to_string().len())
        .sum();
    if entries.iter().any(Fault::has_payload) && table_spec(entries).len() + growth > 65536 {
        return Err("answer fetch: launch fixtures exceed 64 KiB".into());
    }
    Ok(())
}

impl Fault {
    fn has_payload(&self) -> bool {
        self.response.is_some() || self.stream.is_some() || self.source_value.is_some()
    }

    fn matches(&self, url: &str, method: &str, answers: bool) -> bool {
        self.family == FaultFamily::Fetch
            && self.live()
            && (answers || self.response.is_none())
            && url.starts_with(&self.prefix)
            && self
                .method
                .as_deref()
                .is_none_or(|m| m.eq_ignore_ascii_case(method))
    }

    pub(super) fn matches_stream(&self, url: &str, method: &str) -> bool {
        self.family == FaultFamily::Stream
            && self.live()
            && self.stream.is_some()
            && url.starts_with(&self.prefix)
            && self
                .method
                .as_deref()
                .is_none_or(|m| m.eq_ignore_ascii_case(method))
    }

    pub(super) fn priority(&self) -> (usize, bool) {
        (self.prefix.len(), self.method.is_some())
    }

    fn live(&self) -> bool {
        self.armed && self.left != Some(0)
    }
}

/// The session's fault table.
#[derive(Debug, Default, Clone)]
pub struct Faults {
    entries: Arc<Mutex<Vec<Fault>>>,
    lines: Arc<Mutex<std::collections::VecDeque<String>>>,
}

fn counts_as_failure(response: Option<&Response>) -> bool {
    response.is_none_or(|r| r.status >= 400)
}

impl Faults {
    /// Boot table: carried faults across reload, else explicit launch faults,
    /// else `EXACT_AGENT_FAIL_FETCH`.
    pub(crate) fn for_boot(carried: Option<&str>) -> Result<Faults, String> {
        if let Some(spec) = carried {
            Ok(Faults::parse(spec).unwrap_or_default())
        } else if let Some(spec) = crate::time::launch_faults() {
            Faults::parse(&spec)
        } else {
            Faults::from_env()
        }
    }

    /// The table a launch names: `EXACT_AGENT_FAIL_FETCH`, in
    /// [`Faults::parse`]'s lines, read only in an agent launch.
    pub fn from_env() -> Result<Faults, String> {
        match std::env::var("EXACT_AGENT_FAIL_FETCH")
            .ok()
            .filter(|_| crate::agent::carried())
        {
            Some(spec) => Faults::parse(&spec),
            None => Ok(Faults::default()),
        }
    }

    /// A table from its launch lines, one prefix each: `<prefix>` fails
    /// every fetch, `<prefix>\t<times>` that many; a reload carries the rest
    /// as `<prefix>\t<times>\t<left>\t<hits>\t<armed>\t<response>\t<failureHits>`
    /// (`-` for no count, `armed` 1 or 0, empty response for a failure),
    /// which [`Faults::spec`] writes.
    pub fn parse(spec: &str) -> Result<Faults, String> {
        let count = |field: Option<&str>| -> Result<Option<u32>, String> {
            match field.unwrap_or("-") {
                "-" => Ok(None),
                n => n
                    .parse::<u32>()
                    .map(Some)
                    .map_err(|_| format!("fail fetch: `{n}` is not a count")),
            }
        };
        let mut faults: Vec<Fault> = Vec::new();
        for line in spec.lines().filter(|l| !l.trim().is_empty()) {
            let mut fields = line.split('\t');
            let prefix = fields.next().unwrap_or_default();
            if prefix.is_empty() {
                return Err("fail fetch: each line names a non-empty prefix".into());
            }
            let times = count(fields.next())?;
            if times == Some(0) {
                return Err("fail fetch: `times` is a positive integer".into());
            }
            let left = match fields.next() {
                Some(field) => count(Some(field))?,
                None => times,
            };
            let hits = count(fields.next())?.unwrap_or(0);
            let armed = fields.next() != Some("0");
            let payload = fields
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| serde_json::from_str::<serde_json::Value>(s).map_err(|e| e.to_string()))
                .transpose()?;
            let (family, response, after_ms, stream, message, source_value) = match payload {
                None => (FaultFamily::Fetch, None, 0, None, None, None),
                Some(v) if v.get("source") == Some(&serde_json::Value::Bool(true)) => {
                    if let Some(answer) = v.get("answer") {
                        (
                            FaultFamily::Source,
                            None,
                            0,
                            None,
                            None,
                            Some(answer.clone()),
                        )
                    } else {
                        let message = match v.get("message") {
                            None | Some(serde_json::Value::Null) => None,
                            Some(serde_json::Value::String(s)) => Some(s.clone()),
                            Some(_) => return Err("fail source: message must be a string".into()),
                        };
                        (FaultFamily::Source, None, 0, None, message, None)
                    }
                }
                Some(v) if v.get("stream").is_some() && v.get("status").is_none() => {
                    let parsed = parse_stream_fixture(&v["stream"])?;
                    (
                        FaultFamily::Stream,
                        None,
                        0,
                        Some(Arc::new(parsed)),
                        None,
                        None,
                    )
                }
                Some(v) => {
                    let (r, ms) = parse_response(&v)?;
                    (FaultFamily::Fetch, Some(Arc::new(r)), ms, None, None, None)
                }
            };
            let default_failures = match family {
                FaultFamily::Fetch => {
                    if counts_as_failure(response.as_deref()) {
                        hits
                    } else {
                        0
                    }
                }
                FaultFamily::Stream => {
                    if stream
                        .as_deref()
                        .is_some_and(StreamFixture::is_buffered_failure)
                    {
                        hits
                    } else {
                        0
                    }
                }
                FaultFamily::Source => {
                    if source_value.is_some() {
                        0
                    } else {
                        hits
                    }
                }
            };
            let failure_hits = count(fields.next())?.unwrap_or(default_failures);
            let method = fields.next().map(check_method).transpose()?;
            if fields.next().is_some()
                || (method.is_some()
                    && (family == FaultFamily::Source || (response.is_none() && stream.is_none())))
            {
                return Err("answer fetch: invalid method in launch fixture".into());
            }
            if family == FaultFamily::Stream
                && method
                    .as_deref()
                    .is_some_and(|m| m.eq_ignore_ascii_case("HEAD"))
                && stream.as_deref().is_some_and(StreamFixture::is_streaming)
            {
                return Err(
                    "answer stream: explicit `method HEAD` cannot declare a streaming 2xx schedule"
                        .into(),
                );
            }
            faults.retain(|f| f.family != family || f.prefix != prefix || f.method != method);
            faults.push(Fault {
                family,
                prefix: prefix.to_string(),
                method,
                after_ms,
                times,
                left,
                hits,
                failure_hits,
                armed,
                response,
                stream,
                message,
                source_value,
            });
        }
        table_fits(&faults)?;
        Ok(Faults {
            entries: Arc::new(Mutex::new(faults)),
            lines: Default::default(),
        })
    }

    /// The table as launch lines, for a reload to carry as it is.
    pub fn spec(&self) -> String {
        table_spec(&self.table())
    }

    pub(super) fn table(&self) -> std::sync::MutexGuard<'_, Vec<Fault>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn push_log(&self, line: String) {
        let mut lines = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        lines.push_back(line);
        if lines.len() > super::JOURNAL_RING {
            lines.pop_front();
        }
    }

    /// Arms `prefix` for `times` fetches, or every one; arming it again
    /// replaces its entry.
    pub fn arm(&self, prefix: &str, times: Option<u32>) -> Result<(), String> {
        if prefix.is_empty() {
            return Err("fail fetch needs a URL prefix".into());
        }
        if times == Some(0) {
            return Err("fail fetch: `times` is a positive integer".into());
        }
        let mut table = self.table();
        let mut next = table.clone();
        next.retain(|f| f.family != FaultFamily::Fetch || f.prefix != prefix || f.method.is_some());
        next.push(Fault {
            family: FaultFamily::Fetch,
            prefix: prefix.to_string(),
            method: None,
            after_ms: 0,
            times,
            left: times,
            hits: 0,
            failure_hits: table
                .iter()
                .find(|f| {
                    f.family == FaultFamily::Fetch && f.prefix == prefix && f.method.is_none()
                })
                .map_or(0, |f| f.failure_hits),
            armed: true,
            response: None,
            stream: None,
            message: None,
            source_value: None,
        });
        table_fits(&next)?;
        *table = next;
        Ok(())
    }

    /// Replace a prefix with an immediate response. Validation precedes mutation.
    pub fn answer(&self, prefix: &str, value: &serde_json::Value) -> Result<(), String> {
        self.answer_method(prefix, None, value)
    }

    /// Install a response for a prefix and an optional HTTP method.
    pub fn answer_method(
        &self,
        prefix: &str,
        method: Option<&str>,
        value: &serde_json::Value,
    ) -> Result<(), String> {
        let method = method.map(check_method).transpose()?;
        let (response, after_ms) = parse_response(value)?;
        if prefix.is_empty() || prefix.contains(['\t', '\r', '\n']) {
            return Err("answer fetch needs a URL prefix without tabs or newlines".into());
        }
        let mut table = self.table();
        let mut next = table.clone();
        next.retain(|f| f.family != FaultFamily::Fetch || f.prefix != prefix || f.method != method);
        next.push(Fault {
            family: FaultFamily::Fetch,
            prefix: prefix.into(),
            times: None,
            left: None,
            hits: 0,
            failure_hits: table
                .iter()
                .find(|f| {
                    f.family == FaultFamily::Fetch && f.prefix == prefix && f.method == method
                })
                .map_or(0, |f| f.failure_hits),
            armed: true,
            method,
            after_ms,
            response: Some(Arc::new(response)),
            stream: None,
            message: None,
            source_value: None,
        });
        table_fits(&next)?;
        *table = next;
        Ok(())
    }

    /// Install a scripted HTTP stream fixture for a prefix and optional HTTP method (LLP 1103).
    pub fn answer_stream_method(
        &self,
        prefix: &str,
        method: Option<&str>,
        value: &serde_json::Value,
    ) -> Result<(), String> {
        let method = method
            .map(check_method)
            .transpose()?
            .map(|m| m.to_ascii_uppercase());
        let parsed = parse_stream_fixture(value)?;
        if prefix.is_empty() || prefix.contains(['\t', '\r', '\n']) {
            return Err("answer stream needs a URL prefix without tabs or newlines".into());
        }
        if method.as_deref() == Some("HEAD") && parsed.is_streaming() {
            return Err(
                "answer stream: explicit `method HEAD` cannot declare a streaming 2xx schedule"
                    .into(),
            );
        }
        let mut table = self.table();
        let mut next = table.clone();
        next.retain(|f| {
            f.family != FaultFamily::Stream || f.prefix != prefix || f.method != method
        });
        next.push(Fault {
            family: FaultFamily::Stream,
            prefix: prefix.into(),
            method: method.clone(),
            after_ms: 0,
            times: None,
            left: None,
            hits: 0,
            failure_hits: table
                .iter()
                .find(|f| {
                    f.family == FaultFamily::Stream && f.prefix == prefix && f.method == method
                })
                .map_or(0, |f| f.failure_hits),
            armed: true,
            response: None,
            stream: Some(Arc::new(parsed)),
            message: None,
            source_value: None,
        });
        table_fits(&next)?;
        *table = next;
        Ok(())
    }

    /// Stops `prefix` failing or answering plain fetches; its hits stay for the test's check.
    pub fn pass(&self, prefix: &str) -> bool {
        let mut table = self.table();
        let mut found = false;
        for entry in table
            .iter_mut()
            .filter(|f| f.family == FaultFamily::Fetch && f.prefix == prefix)
        {
            entry.armed = false;
            found = true;
        }
        found
    }

    /// Stops `prefix` answering HTTP streams; its hits stay for the test's check.
    pub fn pass_stream(&self, prefix: &str) -> bool {
        let mut table = self.table();
        let mut found = false;
        for entry in table
            .iter_mut()
            .filter(|f| f.family == FaultFamily::Stream && f.prefix == prefix)
        {
            entry.armed = false;
            found = true;
        }
        found
    }

    /// Arms a source-boundary fault for `source` with an optional error message and count.
    pub(crate) fn arm_source(
        &self,
        source: &str,
        message: Option<&str>,
        times: Option<u32>,
    ) -> Result<(), String> {
        if source.is_empty() || source.contains(['\t', '\r', '\n']) {
            return Err("fail source needs a source name without tabs or newlines".into());
        }
        if times == Some(0) {
            return Err("fail source: `times` is a positive integer".into());
        }
        let mut table = self.table();
        let mut next = table.clone();
        next.retain(|f| f.family != FaultFamily::Source || f.prefix != source);
        next.push(Fault {
            family: FaultFamily::Source,
            prefix: source.to_string(),
            method: None,
            after_ms: 0,
            times,
            left: times,
            hits: 0,
            failure_hits: table
                .iter()
                .find(|f| f.family == FaultFamily::Source && f.prefix == source)
                .map_or(0, |f| f.failure_hits),
            armed: true,
            response: None,
            stream: None,
            message: message.map(str::to_string),
            source_value: None,
        });
        table_fits(&next)?;
        *table = next;
        Ok(())
    }

    /// Install a scripted JSON answer for `source` (#2322).
    pub(crate) fn answer_source(
        &self,
        source: &str,
        value: serde_json::Value,
    ) -> Result<(), String> {
        if source.is_empty() || source.contains(['\t', '\r', '\n']) {
            return Err("answer source needs a source name without tabs or newlines".into());
        }
        let mut table = self.table();
        let mut next = table.clone();
        next.retain(|f| f.family != FaultFamily::Source || f.prefix != source);
        next.push(Fault {
            family: FaultFamily::Source,
            prefix: source.to_string(),
            method: None,
            after_ms: 0,
            times: None,
            left: None,
            hits: 0,
            failure_hits: table
                .iter()
                .find(|f| f.family == FaultFamily::Source && f.prefix == source)
                .map_or(0, |f| f.failure_hits),
            armed: true,
            response: None,
            stream: None,
            message: None,
            source_value: Some(value),
        });
        table_fits(&next)?;
        *table = next;
        Ok(())
    }

    /// Stops failing `source`; its hits stay for the test's check.
    pub(crate) fn pass_source(&self, source: &str) -> bool {
        let mut table = self.table();
        let mut found = false;
        for entry in table
            .iter_mut()
            .filter(|f| f.family == FaultFamily::Source && f.prefix == source)
        {
            entry.armed = false;
            found = true;
        }
        found
    }

    /// Consume a live source-boundary fault or scripted answer for `source`.
    pub(crate) fn take_source(&self, source: &str) -> Option<SourceFault> {
        let mut table = self.table();
        let entry = table
            .iter_mut()
            .find(|f| f.family == FaultFamily::Source && f.live() && f.prefix == source)?;
        entry.hits += 1;
        entry.left = entry.left.map(|n| n - 1);
        if let Some(value) = entry.source_value.clone() {
            drop(table);
            self.push_log(format!("source answered (driver fixture): {source}"));
            return Some(SourceFault::Answer(value));
        }
        entry.failure_hits += 1;
        let msg = entry
            .message
            .clone()
            .unwrap_or_else(|| "source failed (driver fault)".into());
        drop(table);
        self.push_log(format!("source failed (driver fault): {source}: {msg}"));
        Some(SourceFault::Fail(msg))
    }

    pub(super) fn count_stream_hit(&self, prefix: &str, method: Option<&str>, is_failure: bool) {
        if let Some(entry) = self.table().iter_mut().find(|f| {
            f.family == FaultFamily::Stream && f.prefix == prefix && f.method.as_deref() == method
        }) {
            entry.hits += 1;
            if is_failure {
                entry.failure_hits += 1;
            }
        }
    }

    pub(super) fn count_stream_failure(&self, prefix: &str, method: Option<&str>) {
        if let Some(entry) = self.table().iter_mut().find(|f| {
            f.family == FaultFamily::Stream && f.prefix == prefix && f.method.as_deref() == method
        }) {
            entry.failure_hits += 1;
        }
    }

    /// Whether a fetch of `url` fails, counting it: the longest live prefix
    /// it starts with decides.
    pub fn take(&self, url: &str) -> bool {
        self.take_response(url, false).is_some()
    }

    fn take_response(&self, url: &str, answers: bool) -> Option<Option<Response>> {
        self.take_method(url, "GET", answers)
    }

    fn take_method(&self, url: &str, method: &str, answers: bool) -> Option<Option<Response>> {
        let mut table = self.table();
        let hit = table
            .iter_mut()
            .filter(|f| f.matches(url, method, answers))
            .max_by_key(|f| f.priority());
        match hit {
            Some(f) => {
                f.hits += 1;
                if counts_as_failure(f.response.as_deref()) {
                    f.failure_hits += 1;
                }
                f.left = f.left.map(|n| n - 1);
                Some(f.response.as_deref().cloned())
            }
            _ => None,
        }
    }

    /// Whether a live fault is armed for exactly `point`, uncounted: it holds
    /// a presence move there until it is passed (LLP 1133.010 §9, drive 4).
    pub fn holds(&self, point: &str) -> bool {
        self.table().iter().any(|f| {
            f.family == FaultFamily::Fetch && f.live() && f.response.is_none() && f.prefix == point
        })
    }

    /// Whether the table holds nothing.
    pub fn is_empty(&self) -> bool {
        self.table().is_empty()
    }

    /// The table as `state.faults` shows it: `prefix`, `times`, `left`
    /// (`null` without a count), `hits`, cumulative `failureHits`, `armed`
    /// and, for an answer, `response`.
    pub fn json(&self) -> String {
        let n = |c: Option<u32>| c.map_or("null".to_string(), |n| n.to_string());
        let mut out = String::from("[");
        for (i, f) in self.table().iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"prefix\":");
            crate::json::quote(&f.prefix, &mut out);
            if f.family == FaultFamily::Stream {
                out.push_str(",\"family\":\"stream\"");
            } else if f.family == FaultFamily::Source {
                out.push_str(",\"family\":\"source\"");
            }
            if let Some(message) = &f.message {
                out.push_str(",\"message\":");
                crate::json::quote(message, &mut out);
            }
            if let Some(method) = &f.method {
                out.push_str(",\"method\":");
                crate::json::quote(method, &mut out);
            }
            out.push_str(&format!(
                ",\"times\":{},\"left\":{},\"hits\":{},\"armed\":{}",
                n(f.times),
                n(f.left),
                f.hits,
                f.armed
            ));
            out.push_str(&format!(",\"failureHits\":{}", f.failure_hits));
            if let Some(response) = &f.response {
                out.push_str(&format!(
                    ",\"response\":{}",
                    response_json(response, f.after_ms)
                ));
            }
            if let Some(stream) = &f.stream {
                out.push_str(&format!(",\"stream\":{}", stream_fixture_json(stream)));
            }
            if let Some(answer) = &f.source_value {
                out.push_str(",\"hasAnswer\":true,\"answer\":");
                out.push_str(&answer.to_string());
            }
            out.push('}');
        }
        out.push(']');
        out
    }
}

impl<D: DataSource> Runner<D> {
    /// The session's driver faults (LLP 1103).
    pub fn faults(&self) -> &Faults {
        &self.faults
    }

    /// Share the live fault table with the executor's long-poll attempts.
    /// Their journal lines join the runner's at its next pump.
    pub fn fetch_fault(&self) -> FetchFault {
        let faults = self.faults.clone();
        Arc::new(move |url| {
            if !faults.take(url) {
                return None;
            }
            let message = format!("fetch failed (driver fault): {url}");
            let mut lines = faults.lines.lock().unwrap_or_else(|e| e.into_inner());
            lines.push_back(message.clone());
            if lines.len() > super::JOURNAL_RING {
                lines.pop_front();
            }
            Some(message)
        })
    }

    /// Take over the live table of the session this runner replaces in the
    /// same process. The old executor's long polls take from that table until
    /// they are let go, so a fault one takes after the reload carried the
    /// table stays spent here.
    pub fn share_faults(&mut self, live: &Faults) {
        self.faults = live.clone();
    }

    /// Drain executor fault messages before a pump or an agent inspection.
    pub fn take_fault_logs(&mut self) {
        let lines =
            std::mem::take(&mut *self.faults.lines.lock().unwrap_or_else(|e| e.into_inner()));
        for line in lines {
            self.log(line);
        }
    }

    /// What a host runs for a plain request instead of its transport, when
    /// a driver fault matches its URL (LLP 1103 D1, D2): the failure a
    /// refused connection is, `Failed { kind: Network }`, which a
    /// TypeScript source's `fetch` rejects with as `FetchError('Network')`.
    /// Long polls check each attempt through [`Runner::fetch_fault`]; other
    /// streams are not matched (D5). The journal says so.
    pub fn fault_dispatch(&mut self, r: &RequestOut) -> Option<Dispatch> {
        let request = &r.request;
        if request.is_native()
            || request.is_auth()
            || request.is_share_ack()
            || request.surface.is_some()
        {
            return None;
        }
        if self.faults.is_empty() {
            return None;
        }
        if request.stream {
            return self.stream_fault_dispatch(r);
        }
        // A fixture must not turn an ungranted request into a successful one.
        let answers = self.links.grants.is_some_and(|link| {
            (link.admitting)(&self.grants(), request.grants.as_deref(), &request.url).is_some()
        });
        let (prefix, response, after_ms) = self
            .faults
            .table()
            .iter()
            .filter(|f| f.matches(&request.url, &request.method, answers))
            .max_by_key(|f| f.priority())
            .map(|f| (f.prefix.clone(), f.response.clone(), f.after_ms))?;
        if let Some(fixture) = response {
            self.delay_fetch_fixture(r.ticket, self.now_ms, after_ms, request.timeout_ms);
            let (faults, request) = (self.faults.clone(), request.clone());
            return Some(Dispatch::Run(Work::HttpResponse(Arc::new(move || {
                let mut response = (*fixture).clone();
                if request.method.eq_ignore_ascii_case("HEAD") {
                    response.body.clear();
                }
                let refusal = if request.body_to.is_some() {
                    Some("answer fetch does not support exactBodyTo")
                } else if response.body.len()
                    > match request.http {
                        crate::HttpScheduling::Independent { max_response_bytes } => {
                            max_response_bytes as usize
                        }
                        _ => 64 * 1024 * 1024,
                    }
                {
                    Some("answer fetch exceeds the request's maxResponseBytes")
                } else {
                    None
                };
                if let Some(message) = refusal {
                    return Outcome::Failed {
                        kind: FailureKind::Refused,
                        message: message.into(),
                    };
                }
                // A replacement entry owns fresh counters; an older in-flight answer cannot increment them.
                if let Some(entry) = faults.table().iter_mut().find(|f| {
                    f.prefix == prefix
                        && f.response
                            .as_ref()
                            .is_some_and(|r| Arc::ptr_eq(r, &fixture))
                }) {
                    entry.hits += 1;
                    if counts_as_failure(Some(&fixture)) {
                        entry.failure_hits += 1;
                    }
                }
                let mut lines = faults.lines.lock().unwrap_or_else(|e| e.into_inner());
                lines.push_back(format!("fetch answered (driver fixture): {}", request.url));
                if lines.len() > super::JOURNAL_RING {
                    lines.pop_front();
                }
                Outcome::Response(response)
            }))));
        }
        self.faults
            .take_method(&request.url, &request.method, answers)?;
        let message = format!("fetch failed (driver fault): {}", request.url);
        self.log(message.clone());
        Some(Dispatch::Run(Work::Now(Box::new(move || {
            Outcome::Failed {
                kind: FailureKind::Network,
                message,
            }
        }))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_specific_answers_share_a_prefix_and_survive_reload() {
        let f = Faults::default();
        let url = "https://goals.example.test/goal";
        for (method, text) in [
            (Some("GET"), "old"),
            (Some("PUT"), "saved"),
            (None, "fallback"),
        ] {
            f.answer_method(
                url,
                method,
                &serde_json::json!({"status":200,"headers":{},"body":text}),
            )
            .unwrap();
        }
        let f = Faults::parse(&f.spec()).unwrap();
        for (method, text) in [("GET", "old"), ("PUT", "saved"), ("POST", "fallback")] {
            let response = f.take_method(url, method, true).unwrap().unwrap();
            assert_eq!(response.body, text.as_bytes());
        }
        assert!(f.pass(url));
        assert!(f.take_method(url, "GET", true).is_none());
    }

    #[test]
    fn failure_counts_survive_replacement_and_reload() {
        let f = Faults::default();
        let prefix = "https://api.test/";
        f.arm(prefix, None).unwrap();
        assert!(f.take(prefix));
        f.answer(
            prefix,
            &serde_json::json!({"status":200,"headers":{},"body":"ok"}),
        )
        .unwrap();
        assert!(f.take_response(prefix, true).is_some());
        let f = Faults::parse(&f.spec()).unwrap();
        {
            let table = f.table();
            assert_eq!((table[0].hits, table[0].failure_hits), (1, 1));
        }
        f.arm(prefix, None).unwrap();
        assert!(f.take(prefix));
        let f = Faults::parse(&f.spec()).unwrap();
        {
            let table = f.table();
            assert_eq!((table[0].hits, table[0].failure_hits), (1, 2));
        }
    }

    #[test]
    fn a_live_drive_loads_launch_faults_before_boot() {
        const CHILD: &str = "EXACT_FAULT_PARSE_CHILD";
        const PREFIX: &str = "https://api.test/";
        if let Ok(fixture) = std::env::var(CHILD) {
            let mut builder = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
            builder.node(
                exact_kernel::NodeType::View as u8,
                None,
                None,
                0,
                &[],
                &[],
                None,
            );
            let result = Runner::boot(
                builder.finish().unwrap(),
                (),
                exact_kernel::Kernel::with_monospace(),
                Default::default(),
                "/",
            );
            if fixture == "invalid" {
                assert!(result.is_err(), "invalid launch fixtures must refuse boot");
            } else {
                assert!(result.unwrap().faults().take("https://api.test/first"));
            }
            return;
        }
        for mode in ["1", "live"] {
            for (fixture, spec) in [
                ("valid", PREFIX),
                ("invalid", "https://api.test/\t-\t-\t0\t1\t{"),
            ] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "runner::faults::tests::a_live_drive_loads_launch_faults_before_boot",
                    ])
                    .env(CHILD, fixture)
                    .env("EXACT_AGENT", mode)
                    .env("EXACT_AGENT_FAIL_FETCH", spec)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{mode} {fixture}: {}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        }
    }

    #[test]
    fn unicode_launch_fixture_has_the_same_byte_budget_as_javascript() {
        let head = "https://api.test/\t-\t-\t0\t1\t";
        let mut body = "\u{2028}".to_string();
        let json = |body: &str| format!("{{\"status\":200,\"headers\":{{}},\"body\":\"{body}\"}}");
        body.push_str(&"a".repeat(65514 - head.len() - json(&body).len()));
        let spec = format!("{head}{}", json(&body));
        assert_eq!(spec.len(), 65514);
        let faults = Faults::parse(&spec).unwrap();
        assert_eq!(faults.spec().len(), 65517);
        assert!(Faults::parse(&faults.spec()).is_ok());
        body.push_str("aa");
        assert!(Faults::parse(&format!("{head}{}", json(&body))).is_err());
    }

    #[test]
    fn response_fixtures_refuse_an_unreloadable_table_without_replacing_it() {
        let faults = Faults::default();
        let response = serde_json::json!({"status":200,"headers":{},"body":"a".repeat(40000)});
        faults.answer("https://api.test/a", &response).unwrap();
        let before = faults.json();
        assert!(faults.answer("https://api.test/b", &response).is_err());
        assert_eq!(faults.json(), before);
        let escaped = serde_json::json!({"status":200,"headers":{},"body":"\n".repeat(40000)});
        assert!(faults.answer("https://api.test/a", &escaped).is_err());
        assert_eq!(faults.json(), before);
        assert!(Faults::parse(&faults.spec()).is_ok());
    }

    #[test]
    fn response_header_limit_is_checked_before_arming() {
        let faults = Faults::default();
        let prefix = "https://api.test/";
        let headers = (0..1024)
            .map(|i| (format!("x-{i}"), serde_json::json!("v")))
            .collect::<serde_json::Map<_, _>>();
        let mut response = serde_json::json!({"status":200,"headers":headers,"body":"ok"});
        faults.answer(prefix, &response).unwrap();
        let before = faults.json();
        response["headers"]["x-excess"] = serde_json::json!("v");
        assert!(faults.answer(prefix, &response).is_err());
        assert_eq!(faults.json(), before);
        assert!(Faults::parse(&format!("{prefix}\t-\t-\t0\t1\t{response}")).is_err());
        assert!(faults.lines.lock().unwrap().is_empty());
    }

    #[test]
    fn response_fixtures_refuse_oversized_bodies_and_cookie_headers() {
        let faults = Faults::default();
        for bad in [
            serde_json::json!({"status":200,"headers":{},"body":"a".repeat(70 * 1024)}),
            serde_json::json!({"status":200,"headers":{"Set-Cookie":"sid=1"},"body":""}),
            serde_json::json!({"status":200,"headers":{"SET-cookie2":"sid=1"},"body":""}),
        ] {
            assert!(
                faults.answer("https://api.test/", &bad).is_err(),
                "accepted invalid fixture"
            );
            assert!(Faults::parse(&format!("https://api.test/\t-\t-\t0\t1\t{bad}")).is_err());
            assert!(faults.is_empty());
        }
    }

    #[test]
    fn response_fixtures_validate_before_replacing_and_round_trip_at_launch() {
        let faults = Faults::default();
        let response = serde_json::json!({"status": 200, "headers": {"Content-Type": "application/json"}, "body": "{\"text\":\"Hello 🌍\\n\"}"});
        faults.answer("https://api.test/", &response).unwrap();
        assert_eq!(Faults::parse(&faults.spec()).unwrap().json(), faults.json());
        assert!(
            !faults.take("https://api.test/"),
            "long polls leave answers unused"
        );
        for bad in [
            serde_json::json!({"status": 302, "headers": {}, "body": ""}),
            serde_json::json!({"status": 204, "headers": {}, "body": "not empty"}),
            serde_json::json!({"status": 200, "headers": {"x": "one\r\ntwo"}, "body": ""}),
            serde_json::json!({"status": 200, "headers": {}, "body": "x".repeat(1024 * 1024 + 1)}),
        ] {
            assert!(faults.answer("https://api.test/", &bad).is_err());
        }
        let answer = faults
            .take_response("https://api.test/greeting", true)
            .unwrap()
            .unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(answer.headers[0].0, "content-type");
        faults.arm("https://api.test/", None).unwrap();
        assert!(faults
            .take_response("https://api.test/greeting", true)
            .unwrap()
            .is_none());
    }

    #[test]
    fn poll_attempts_share_live_faults_but_other_streams_do_not_take_them() {
        let mut builder = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        builder.node(
            exact_kernel::NodeType::View as u8,
            None,
            None,
            0,
            &[],
            &[],
            None,
        );
        let mut runner = Runner::boot(
            builder.finish().unwrap(),
            (),
            exact_kernel::Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let fault = runner.fetch_fault();
        let url = "https://api.test/changes?since=0";
        runner.faults().arm("https://api.test/", None).unwrap();
        runner.faults().arm(url, Some(1)).unwrap();
        for kind in 0..5 {
            let mut request = crate::Request::get(url);
            request.stream = true;
            match kind {
                1 => request.bytes = true,
                2 => request.socket = true,
                3 => request.upload_progress = true,
                4 => request = request.long_poll("since", "seq"),
                _ => {}
            }
            let out = RequestOut {
                completion: None,
                ticket: 1,
                target: "live".into(),
                request,
                class: Default::default(),
                forced: false,
            };
            assert!(runner.fault_dispatch(&out).is_none());
        }
        assert!(runner.faults().json().contains("\"left\":1,\"hits\":0"));
        assert!(fault(url).unwrap().contains(url));
        assert!(
            fault(url).is_some(),
            "the spent prefix lets the shorter one decide"
        );
        runner.faults().pass("https://api.test/");
        assert!(fault(url).is_none());
        assert!(fault("https://other.test/").is_none());
        runner.take_requests();
        assert_eq!(
            runner
                .journal()
                .filter(|l| l.contains("fetch failed (driver fault)"))
                .count(),
            2
        );
    }

    #[test]
    fn answers_do_not_hide_shorter_failures_from_polls_or_presence() {
        let faults = Faults::default();
        faults.arm("https://api.test/", Some(2)).unwrap();
        faults
            .answer(
                "https://api.test/items",
                &serde_json::json!({"status": 200, "headers": {}, "body": "fixture"}),
            )
            .unwrap();
        assert!(!faults.holds("https://api.test/items"));
        assert!(faults.take("https://api.test/items/stream"));
        assert!(faults.take("https://api.test/items/stream"));
        assert!(!faults.take("https://api.test/items/stream"));
        let table = faults.table();
        assert_eq!(table[0].hits, 2);
        assert_eq!(table[1].hits, 0);
    }

    #[test]
    fn the_longest_prefix_decides_counts_run_out_and_pass_keeps_hits() {
        let f = Faults::default();
        f.arm("https://api.test/", None).unwrap();
        f.arm("https://api.test/recipes", Some(1)).unwrap();
        assert!(f.take("https://api.test/recipes/3"));
        let json = f.json();
        assert!(
            json.contains("\"prefix\":\"https://api.test/recipes\""),
            "{json}"
        );
        assert!(json.contains("\"left\":0"), "{json}");
        // Its count spent, the shorter prefix decides.
        assert!(f.take("https://api.test/recipes/3"));
        assert!(!f.take("https://other.test/"));
        assert!(f.pass("https://api.test/"));
        assert!(!f.take("https://api.test/x"));
        assert!(
            f.json()
                .contains("\"left\":null,\"hits\":1,\"armed\":false"),
            "{}",
            f.json()
        );
        // Arming again replaces the entry.
        f.arm("https://api.test/", Some(2)).unwrap();
        assert!(f.json().contains("\"left\":2,\"hits\":0"), "{}", f.json());
        assert!(f.arm("", None).is_err());
        assert!(f.arm("x", Some(0)).is_err());
    }

    #[test]
    fn a_reload_carries_the_table_as_it_is() {
        let f = Faults::default();
        f.arm("https://a.test/", Some(1)).unwrap();
        assert!(f.take("https://a.test/1"));
        f.arm("https://b.test/", None).unwrap();
        f.pass("https://b.test/");
        let carried = Faults::parse(&f.spec()).unwrap();
        assert_eq!(carried.json(), f.json());
        assert!(
            !carried.take("https://a.test/2"),
            "a spent count stays spent"
        );
        assert!(
            !carried.take("https://b.test/"),
            "a passed prefix stays passed"
        );
        assert!(Faults::parse("\t2").is_err());
        assert!(Faults::parse("x\t0").is_err());
        assert!(Faults::parse("x\tmany").is_err());
        let launch = Faults::parse("https://c.test/\nhttps://d.test/\t2\n").unwrap();
        assert!(launch
            .json()
            .contains("\"prefix\":\"https://d.test/\",\"times\":2,\"left\":2"));
    }

    #[test]
    fn error_status_response_fixtures_count_as_failures_in_both_paths() {
        let mut builder = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        builder.node(
            exact_kernel::NodeType::View as u8,
            None,
            None,
            0,
            &[],
            &[],
            None,
        );
        struct Granted;
        impl DataSource for Granted {
            fn query(
                &mut self,
                source: &str,
                _: &[exact_plan::Value],
            ) -> Result<exact_plan::Value, crate::DataError> {
                Err(crate::DataError::UnknownSource(source.into()))
            }
            fn grants(&self) -> &str {
                "net.fetch https://api.test"
            }
        }
        let mut runner = Runner::boot(
            builder.finish().unwrap(),
            Granted,
            exact_kernel::Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let faults = runner.faults().clone();
        faults
            .answer(
                "https://api.test/ok",
                &serde_json::json!({"status": 200, "headers": {}, "body": "ok"}),
            )
            .unwrap();
        faults
            .answer(
                "https://api.test/missing",
                &serde_json::json!({"status": 404, "headers": {}, "body": "nope"}),
            )
            .unwrap();
        faults
            .answer(
                "https://api.test/broken",
                &serde_json::json!({"status": 500, "headers": {}, "body": "boom"}),
            )
            .unwrap();
        // Path 1: `take_response`.
        assert_eq!(
            faults
                .take_response("https://api.test/ok", true)
                .unwrap()
                .unwrap()
                .status,
            200
        );
        assert_eq!(
            faults
                .take_response("https://api.test/missing", true)
                .unwrap()
                .unwrap()
                .status,
            404
        );
        // Path 2: `Runner::fault_dispatch` (the normal HTTP dispatch closure).
        let out = RequestOut {
            completion: None,
            ticket: 7,
            target: "items".into(),
            request: crate::Request::get("https://api.test/broken"),
            class: Default::default(),
            forced: false,
        };
        let work = runner.fault_dispatch(&out).expect("matched 500 answer");
        match work {
            Dispatch::Run(Work::HttpResponse(run)) => match run() {
                Outcome::Response(response) => assert_eq!(response.status, 500),
                other => panic!("expected Response outcome, got {other:?}"),
            },
            _ => panic!("expected Dispatch::Run(Work::HttpResponse)"),
        }
        let table = faults.table();
        let counts: Vec<_> = table
            .iter()
            .map(|f| (f.prefix.as_str(), f.hits, f.failure_hits))
            .collect();
        assert_eq!(
            counts,
            vec![
                ("https://api.test/ok", 1, 0),
                ("https://api.test/missing", 1, 1),
                ("https://api.test/broken", 1, 1),
            ]
        );
        drop(table);
        let carried = Faults::parse(&faults.spec()).unwrap();
        assert_eq!(carried.json(), faults.json());
    }
}
