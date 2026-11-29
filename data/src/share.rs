//! Durable share acknowledgement for a Rust source (LLP 1133.024 D3):
//! builds the same `exact-share-ack:` request that TypeScript's
//! `acknowledgeShare(id)` sends. The host's share inbox arm handles it.

use exact_runner::share_ack::AckRequest;
use exact_runner::{Outcome, Request};

/// Request for `acknowledgeShare(id)`: return it as `Answer::Later`, and read
/// the reply with [`reply`]. The host validates `id` (400 if malformed), retires
/// the active share durably (200, idempotent within the session), or reports
/// 404 (not found / not owned), 409 (attachments still landing), 501 (host has
/// no durable share inbox), or 502 (transient I/O error; safe to retry).
pub fn acknowledge(id: &str) -> Request {
    let body = AckRequest { id: id.into() }.to_json();
    Request::share_ack(body.into_bytes())
}

/// Reads an `exact-share-ack:` outcome: `Ok(())` on `200`, or `Err((status, message))`.
pub fn reply(outcome: &Outcome) -> Result<(), (u16, String)> {
    match outcome {
        Outcome::Response(r) if r.status == 200 => Ok(()),
        Outcome::Response(r) => Err((r.status, String::from_utf8_lossy(&r.body).into_owned())),
        Outcome::Failed { message, .. } => Err((502, message.clone())),
        _ => Err((502, "not a share acknowledgement reply".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_runner::Response;

    #[test]
    fn acknowledge_request_and_reply() {
        let id = "550e8400-e29b-41d4-a716-446655440000";
        let req = acknowledge(id);
        assert!(req.is_share_ack());
        let parsed = AckRequest::from_json(&String::from_utf8(req.body).unwrap()).unwrap();
        assert_eq!(parsed.id, id);

        let ok = Outcome::Response(Response {
            status: 200,
            headers: vec![],
            body: Vec::new(),
        });
        assert_eq!(reply(&ok), Ok(()));

        let not_found = Outcome::Response(Response {
            status: 404,
            headers: vec![],
            body: b"no active share".to_vec(),
        });
        assert_eq!(reply(&not_found), Err((404, "no active share".into())));
    }
}
