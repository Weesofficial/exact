//! Durable share acknowledgement (LLP 1133.024 D3, D4): a request to
//! `exact-share-ack:` whose JSON body names `{"id":"<uuid>"}`. Mirrors
//! `exact-auth:` (`runner/src/auth.rs`) so hosts without a durable inbox
//! answer 501 and Apple retires the active inbox share atomically on the main
//! queue before revoking its tokens and waking the next queued share.

use crate::json::quote;
use crate::{DataSource, Outcome, RequestOut, Response, Runner, RunnerError};
use exact_kernel::CommitReceipt;

/// Reserved URL of a share acknowledgement request.
pub const SHARE_ACK_URL: &str = "exact-share-ack:";

/// Validates a canonical hyphenated UUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`)
/// and returns its lowercase form, or `None` if malformed.
pub fn canonical_uuid(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    for (i, &b) in bytes.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return None;
            }
        } else if !b.is_ascii_hexdigit() {
            return None;
        }
    }
    Some(value.to_ascii_lowercase())
}

/// Parsed `exact-share-ack:` request body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AckRequest {
    /// Canonical lowercase UUID of the share to acknowledge.
    pub id: String,
}

impl AckRequest {
    /// Parses a well-formed JSON object containing `"id": "<canonical-uuid>"`.
    /// Rejects truncated or malformed JSON objects so Rust and Web JS validate identically.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let err = || "acknowledgeShare(id): id must be a canonical UUID string".to_owned();
        let raw = parse_ack_id_object(json).ok_or_else(err)?;
        let id = canonical_uuid(&raw).ok_or_else(err)?;
        Ok(Self { id })
    }

    /// Serializes `{"id":"<uuid>"}`.
    pub fn to_json(&self) -> String {
        let mut s = String::from("{\"id\":");
        quote(&self.id, &mut s);
        s.push('}');
        s
    }
}

/// Strictly parses a JSON object and returns the string value of its `"id"` field,
/// returning `None` if the JSON object is malformed, truncated, or lacks a string `"id"`.
fn parse_ack_id_object(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut i = 0;
    let skip_ws = |i: &mut usize| {
        while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
            *i += 1;
        }
    };
    let parse_str = |i: &mut usize| -> Option<String> {
        if *i >= bytes.len() || bytes[*i] != b'"' {
            return None;
        }
        *i += 1;
        let mut out = String::new();
        while *i < bytes.len() {
            let b = bytes[*i];
            *i += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *bytes.get(*i)?;
                    *i += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(bytes.get(*i..*i + 4)?).ok()?;
                            let code = u32::from_str_radix(hex, 16).ok()?;
                            *i += 4;
                            out.push(char::from_u32(code)?);
                        }
                        _ => return None,
                    }
                }
                0x00..=0x1f => return None,
                _ => {
                    let start = *i - 1;
                    let s = std::str::from_utf8(&bytes[start..]).ok()?;
                    let ch = s.chars().next()?;
                    *i = start + ch.len_utf8();
                    out.push(ch);
                }
            }
        }
        None
    };
    fn skip_value(bytes: &[u8], i: &mut usize, depth: usize) -> Option<()> {
        if depth > 16 {
            return None;
        }
        while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
            *i += 1;
        }
        let b = *bytes.get(*i)?;
        match b {
            b'"' => {
                *i += 1;
                while *i < bytes.len() {
                    let c = bytes[*i];
                    *i += 1;
                    if c == b'"' {
                        return Some(());
                    }
                    if c == b'\\' {
                        let esc = *bytes.get(*i)?;
                        *i += 1;
                        if esc == b'u' {
                            let hex = std::str::from_utf8(bytes.get(*i..*i + 4)?).ok()?;
                            u32::from_str_radix(hex, 16).ok()?;
                            *i += 4;
                        } else if !matches!(
                            esc,
                            b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't'
                        ) {
                            return None;
                        }
                    } else if c < 0x20 {
                        return None;
                    }
                }
                None
            }
            b'{' => {
                *i += 1;
                while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
                    *i += 1;
                }
                if bytes.get(*i) == Some(&b'}') {
                    *i += 1;
                    return Some(());
                }
                loop {
                    while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
                        *i += 1;
                    }
                    if bytes.get(*i) != Some(&b'"') {
                        return None;
                    }
                    skip_value(bytes, i, depth + 1)?;
                    while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
                        *i += 1;
                    }
                    if bytes.get(*i) != Some(&b':') {
                        return None;
                    }
                    *i += 1;
                    skip_value(bytes, i, depth + 1)?;
                    while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
                        *i += 1;
                    }
                    match bytes.get(*i)? {
                        b',' => *i += 1,
                        b'}' => {
                            *i += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                *i += 1;
                while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
                    *i += 1;
                }
                if bytes.get(*i) == Some(&b']') {
                    *i += 1;
                    return Some(());
                }
                loop {
                    skip_value(bytes, i, depth + 1)?;
                    while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
                        *i += 1;
                    }
                    match bytes.get(*i)? {
                        b',' => *i += 1,
                        b']' => {
                            *i += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b't' => {
                if bytes.get(*i..*i + 4) == Some(b"true") {
                    *i += 4;
                    Some(())
                } else {
                    None
                }
            }
            b'f' => {
                if bytes.get(*i..*i + 5) == Some(b"false") {
                    *i += 5;
                    Some(())
                } else {
                    None
                }
            }
            b'n' => {
                if bytes.get(*i..*i + 4) == Some(b"null") {
                    *i += 4;
                    Some(())
                } else {
                    None
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = *i;
                if bytes[*i] == b'-' {
                    *i += 1;
                }
                match bytes.get(*i) {
                    Some(b'0') => {
                        *i += 1;
                        if bytes.get(*i).is_some_and(u8::is_ascii_digit) {
                            return None;
                        }
                    }
                    Some(b'1'..=b'9') => {
                        *i += 1;
                        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                            *i += 1;
                        }
                    }
                    _ => return None,
                }
                if bytes.get(*i) == Some(&b'.') {
                    *i += 1;
                    let frac = *i;
                    while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                        *i += 1;
                    }
                    if *i == frac {
                        return None;
                    }
                }
                if matches!(bytes.get(*i), Some(b'e' | b'E')) {
                    *i += 1;
                    if matches!(bytes.get(*i), Some(b'+' | b'-')) {
                        *i += 1;
                    }
                    let exp = *i;
                    while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                        *i += 1;
                    }
                    if *i == exp {
                        return None;
                    }
                }
                (*i > start).then_some(())
            }
            _ => None,
        }
    }

    skip_ws(&mut i);
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    i += 1;
    skip_ws(&mut i);
    if bytes.get(i) == Some(&b'}') {
        i += 1;
        skip_ws(&mut i);
        return (i == bytes.len()).then_some(None).flatten();
    }
    // Match JSON.parse last-key-wins semantics for duplicate `"id"` keys:
    // accept any valid JSON value for `"id"` during scan and validate the final value.
    let mut found_id: Option<Option<String>> = None;
    loop {
        skip_ws(&mut i);
        let key = parse_str(&mut i)?;
        skip_ws(&mut i);
        if bytes.get(i) != Some(&b':') {
            return None;
        }
        i += 1;
        skip_ws(&mut i);
        if key == "id" {
            if bytes.get(i) == Some(&b'"') {
                found_id = Some(Some(parse_str(&mut i)?));
            } else {
                skip_value(bytes, &mut i, 0)?;
                found_id = Some(None);
            }
        } else {
            skip_value(bytes, &mut i, 0)?;
        }
        skip_ws(&mut i);
        match bytes.get(i)? {
            b',' => i += 1,
            b'}' => {
                i += 1;
                break;
            }
            _ => return None,
        }
    }
    skip_ws(&mut i);
    (i == bytes.len()).then_some(found_id).flatten().flatten()
}

/// Live `exact-share-ack:` tickets (paired with their canonical UUID) and settled replies kept by the runner.
#[derive(Debug, Default)]
pub struct PendingAcks {
    live: Vec<(u64, String)>,
    settled: Vec<(u64, Outcome)>,
    opened: Vec<u64>,
}

/// Action a host takes when arming an `exact-share-ack:` request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arm {
    /// Settled immediately (validation error or unsupported host); deliver via `take_any_settled`.
    Settled,
    /// Dispatch to the host's durable share inbox coordinator.
    Dispatch(AckRequest),
}

fn response(status: u16, body: &str) -> Outcome {
    Outcome::Response(Response {
        status,
        headers: vec![("content-type".into(), "text/plain".into())],
        body: body.as_bytes().to_vec(),
    })
}

/// Settles `ticket` with `status` and `body` for the runner's next refusal/settlement pump.
pub(crate) fn settle<D: DataSource>(runner: &mut Runner<D>, ticket: u64, status: u16, body: &str) {
    let acks = runner.share_ack_mut();
    acks.live.retain(|(t, _)| *t != ticket);
    acks.opened.retain(|t| *t != ticket);
    acks.settled.push((ticket, response(status, body)));
}

/// Validates and arms one `exact-share-ack:` request.
///
/// Hosts without a durable share inbox pass `supported = false` and settle with `501`
/// after validating the UUID (`400` still wins on malformed ids so behavior is consistent).
pub fn arm<D: DataSource>(runner: &mut Runner<D>, out: &RequestOut, supported: bool) -> Arm {
    let ticket = out.ticket;
    let body = String::from_utf8_lossy(&out.request.body);
    let req = match AckRequest::from_json(&body) {
        Ok(req) => req,
        Err(why) => {
            settle(runner, ticket, 400, &why);
            return Arm::Settled;
        }
    };
    if !supported {
        settle(
            runner,
            ticket,
            501,
            "acknowledgeShare: this host has no durable share inbox (LLP 1133.024 D3)",
        );
        return Arm::Settled;
    }
    let acks = runner.share_ack_mut();
    acks.live.push((ticket, req.id.clone()));
    acks.opened.push(ticket);
    Arm::Dispatch(req)
}

/// Whether `ticket` is currently live and held by `runner` for canonical `id`.
pub fn is_live_ticket<D: DataSource>(runner: &Runner<D>, ticket: u64, id: &str) -> bool {
    let Some(canonical) = canonical_uuid(id) else {
        return false;
    };
    runner.holds(ticket)
        && runner
            .share_ack
            .live
            .iter()
            .any(|(t, armed)| *t == ticket && armed == &canonical)
}

/// Whether `ticket` is currently live for a *different* UUID than `id`, indicating
/// a stale reply from an earlier runner generation that must neither revoke nor settle.
pub fn conflicts_with_live<D: DataSource>(
    runner: &Runner<D>,
    ticket: u64,
    id: Option<&str>,
) -> bool {
    let Some((_, armed_id)) = runner.share_ack.live.iter().find(|(t, _)| *t == ticket) else {
        return false;
    };
    let Some(raw) = id else {
        return false;
    };
    canonical_uuid(raw).as_deref() != Some(armed_id.as_str())
}

/// Completes a live `exact-share-ack:` ticket with the host's status and message.
/// Ignores late completions for tickets the runner already forgot or whose armed
/// UUID does not match `id`. Returns true if the ticket was matched and settled.
pub fn complete<D: DataSource>(
    runner: &mut Runner<D>,
    ticket: u64,
    status: u16,
    message: &str,
    id: Option<&str>,
) -> bool {
    let matches = runner.share_ack_mut().live.iter().any(|(t, armed)| {
        *t == ticket && id.is_none_or(|raw| canonical_uuid(raw).as_deref() == Some(armed.as_str()))
    });
    if !matches {
        return false;
    }
    settle(runner, ticket, status, message);
    true
}

/// Takes one settled `exact-share-ack:` outcome for a ticket the runner still holds.
pub fn take_any_settled<D: DataSource>(runner: &mut Runner<D>) -> Option<(u64, Outcome)> {
    loop {
        let item = {
            let settled = &mut runner.share_ack_mut().settled;
            if settled.is_empty() {
                return None;
            }
            settled.remove(0)
        };
        if runner.holds(item.0) {
            return Some(item);
        }
    }
}

/// Puts back settled `exact-share-ack:` replies that a host took and could not
/// apply (because an earlier fulfillment in the same batch failed), preserving order.
pub fn requeue_settled<D: DataSource>(runner: &mut Runner<D>, items: Vec<(u64, Outcome)>) {
    if items.is_empty() {
        return;
    }
    runner.share_ack_mut().settled.splice(0..0, items);
}

/// Tickets previously dispatched to the host that the runner has since forgotten.
pub fn forgotten<D: DataSource>(runner: &mut Runner<D>) -> Vec<u64> {
    let mut dropped = Vec::new();
    let opened: Vec<u64> = runner.share_ack_mut().opened.clone();
    for ticket in opened {
        if !runner.holds(ticket) {
            dropped.push(ticket);
        }
    }
    if !dropped.is_empty() {
        let acks = runner.share_ack_mut();
        acks.opened.retain(|t| !dropped.contains(t));
        acks.live.retain(|(t, _)| !dropped.contains(t));
        acks.settled.retain(|(t, _)| !dropped.contains(t));
    }
    dropped
}

/// Opens admission of one minted `_exact_share` token for the duration of a
/// single claim `Navigate` dispatch; non-claim navigations always strip it.
pub fn begin_claim<D: DataSource>(runner: &mut Runner<D>, token: &str) {
    runner.begin_share_claim_inner(token);
}

/// Closes admission of `token` after the claim `Navigate` dispatch, binds
/// `token` to the committed visit carrying it, and reports whether the router
/// actually retained that visit (false if the handler ignored or redirected it).
pub fn finish_claim<D: DataSource>(runner: &mut Runner<D>, token: &str) -> bool {
    runner.finish_share_claim_inner(token)
}

/// Whether the committed router still retains the visit bound to `token`.
pub fn has_visit<D: DataSource>(runner: &Runner<D>, token: &str) -> bool {
    runner.has_share_visit_inner(token)
}

/// Whether any bound launch token for `uuid` still has a live visit in the committed router.
pub fn has_live_uuid<D: DataSource>(runner: &Runner<D>, uuid: &str) -> bool {
    runner.has_live_share_uuid_inner(uuid)
}

/// Unregisters a staged `_exact_share` token and binding (e.g. rollback on failed navigation).
pub fn clear_token<D: DataSource>(runner: &mut Runner<D>, token: &str) {
    runner.clear_share_id_inner(token);
}

/// Binds an acknowledged share id without committing yet (for callers that
/// commit immediately via `dispatch(Navigate)` or `set_shared`).
pub fn stage_id<D: DataSource>(
    runner: &mut Runner<D>,
    token: &str,
    uuid: &str,
    file_tokens: &[String],
) {
    runner.stage_share_id_inner(token, uuid, file_tokens);
}

/// Binds an acknowledged inbox share's launch token to its canonical lowercase
/// UUID once `pending == 0` (LLP 1133.024 D3), committing any observers.
pub fn bind_id<D: DataSource>(
    runner: &mut Runner<D>,
    token: &str,
    uuid: &str,
    file_tokens: &[String],
) -> Result<Option<CommitReceipt>, RunnerError> {
    runner.bind_share_id_inner(token, uuid, file_tokens)
}

/// Revokes an acknowledged share's launch token and associated file tokens
/// once the host has durably retired it (LLP 1133.024 D3, D4).
pub fn revoke<D: DataSource>(
    runner: &mut Runner<D>,
    uuid: &str,
) -> Result<Option<CommitReceipt>, RunnerError> {
    runner.revoke_share_inner(uuid)
}

impl PendingAcks {
    /// Whether any settled reply waits for a ticket the runner still holds.
    pub(crate) fn has_settled_for(&self, held: impl Fn(u64) -> bool) -> bool {
        self.settled.iter().any(|(t, _)| held(*t))
    }
}

impl<D: DataSource> Runner<D> {
    /// Mutable access to pending `exact-share-ack:` requests.
    pub(crate) fn share_ack_mut(&mut self) -> &mut PendingAcks {
        &mut self.share_ack
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_uuid_validates_and_lowercases() {
        assert_eq!(
            canonical_uuid("550E8400-E29B-41D4-A716-446655440000").as_deref(),
            Some("550e8400-e29b-41d4-a716-446655440000")
        );
        assert_eq!(
            canonical_uuid("550e8400-e29b-41d4-a716-446655440000").as_deref(),
            Some("550e8400-e29b-41d4-a716-446655440000")
        );
        for bad in [
            "",
            "not-a-uuid",
            "550e8400e29b41d4a716446655440000",
            "550e8400-e29b-41d4-a716-44665544000g",
            "../550e8400-e29b-41d4-a716-446655440000",
            "550e8400-e29b-41d4-a716-446655440000/",
        ] {
            assert_eq!(canonical_uuid(bad), None, "expected invalid: {bad}");
        }
    }

    #[test]
    fn ack_request_round_trips() {
        let req =
            AckRequest::from_json(r#"{"id":"550E8400-E29B-41D4-A716-446655440000"}"#).unwrap();
        assert_eq!(req.id, "550e8400-e29b-41d4-a716-446655440000");
        assert_eq!(
            req.to_json(),
            r#"{"id":"550e8400-e29b-41d4-a716-446655440000"}"#
        );
        assert!(AckRequest::from_json(r#"{"id":"bad"}"#).is_err());
        assert!(AckRequest::from_json(r#"{}"#).is_err());
        // Truncated, trailing-garbage, and RFC 8259 leading-zero numbers must be rejected
        // just like Web JS JSON.parse; duplicate `"id"` follows JSON.parse last-key-wins.
        assert!(AckRequest::from_json(r#"{"id":"550e8400-e29b-41d4-a716-446655440000""#).is_err());
        assert!(
            AckRequest::from_json(r#"{"id":"550e8400-e29b-41d4-a716-446655440000"} trailing"#)
                .is_err()
        );
        assert!(AckRequest::from_json(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440000","extra":01}"#
        )
        .is_err());
        assert!(AckRequest::from_json(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440000","extra":-01}"#
        )
        .is_err());
        assert!(AckRequest::from_json(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440000","extra":0.5}"#
        )
        .is_ok());
        assert_eq!(
            AckRequest::from_json(r#"{"id":123,"id":"550e8400-e29b-41d4-a716-446655440000"}"#)
                .unwrap()
                .id,
            "550e8400-e29b-41d4-a716-446655440000"
        );
        assert!(AckRequest::from_json(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440000","id":null}"#
        )
        .is_err());
    }
}
