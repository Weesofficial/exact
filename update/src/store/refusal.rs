//! Typed, non-leaking classification of refused update checks and boot
//! selections (expo/exact#2345).
//!
//! Raw host refusal strings carry URLs, filesystem paths, and OS errors that
//! belong in host logs (`Outcome::Refused`), never in app-readable
//! `exactDelivery()` facts. Every code returned here is a fixed static token.

/// Typed non-leaking refusal recorded on the update client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    /// Stable reason code (`"origin"`, `"network"`, `"signature"`, `"rollback"`,
    /// `"bad-bundle"`, `"incompatible"`, `"corrupt"`, `"storage"`, `"boot"`,
    /// or `"refused"`).
    pub reason: &'static str,
    /// Candidate stream `seq` when known, or `0`.
    pub seq: u64,
}

impl Refusal {
    /// Construct a typed refusal with a known candidate `seq` (`0` if unknown).
    pub const fn new(reason: &'static str, seq: u64) -> Self {
        Self { reason, seq }
    }
}

/// Map an internal store refusal string into a stable non-leaking code.
pub(crate) fn classify(why: &str, seq: u64) -> Refusal {
    let lower = why.to_ascii_lowercase();
    let reason = if lower.contains("no origin") {
        "origin"
    } else if lower.contains("signature")
        || lower.contains("unauthenticated")
        || lower.contains("signing key")
        || lower.contains("no trusted key")
        || lower.contains("not signed")
    {
        "signature"
    } else if lower.contains("below the accepted seq")
        || lower.contains("cannot equivocate")
        || lower.contains("rollback")
    {
        "rollback"
    } else if lower.contains("failed to reach first pixel twice") {
        "bad-bundle"
    } else if lower.contains("for cohort ")
        || lower.contains("for channel ")
        || lower.contains("this binary is ")
        || lower.contains("typescript module pair")
    {
        "incompatible"
    } else if lower.contains("read-only")
        || lower.contains("another process")
        || lower.contains("newer store codec")
        || lower.contains("cannot write")
        || lower.contains("cannot make")
        || lower.contains("durable storage")
        || lower.contains("no data directory")
        || lower.contains("could not persist")
    {
        "storage"
    } else if lower.contains("digest")
        || lower.contains("sha256")
        || lower.contains("envelope")
        || lower.contains("does not validate")
        || lower.contains("changed during check")
        || lower.contains("card")
        || lower.contains("asset index")
        || lower.contains("cross-origin")
        || lower.contains("credentials")
        || lower.contains("corrupt")
        || lower.contains("json")
        || lower.contains("bytes")
        || lower.contains("size")
    {
        "corrupt"
    } else if lower.contains("http ")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("redirect")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("down:")
        || lower.contains("fetch")
        || lower.contains("dns")
        || lower.contains("tls")
    {
        "network"
    } else {
        "refused"
    };
    Refusal { reason, seq }
}
