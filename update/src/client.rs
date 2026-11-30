//! The store as a host runs it: opened from what the bake wrote, selecting
//! at launch, counting the boot, checking after first pixel, and answering
//! the app (LLP 1026 D9/D11/D12; LLP 1030 D7; 1030.000 §4 stage 4).
//!
//! Everything a host would otherwise write twice is here — the Apple and
//! Linux hosts wrap a [`Client`] in their own lock and thread and hand it
//! their transport as a closure; nothing here opens a socket or knows a
//! platform beyond a directory a host names.
//!
//! Dev apparatus, read here so both hosts agree (documented beside
//! `EXACT_DEV_PLAN` in each host):
//!
//! - `EXACT_UPDATE_ORIGIN=<url>` — check this origin instead of the baked
//!   one. The keys stay the baked keys: an origin override changes where a
//!   client looks, never what it trusts.
//! - `EXACT_UPDATE_DIR=<dir>` — the store's directory, instead of the
//!   app's container.
//! - Under `EXACT_AGENT=1` with no `EXACT_UPDATE_DIR`, the store is a fresh
//!   temporary directory, removed at the process's exit: a scripted drive
//!   starts from nothing and leaves nothing selected in a developer's
//!   container — the rule the secret store has under `EXACT_STORE`.

use crate::binary::{Activate, Baked};
use crate::envelope::sha256_hex;
use crate::store::{
    refusal::{self, Refusal},
    Check, EmbeddedAsset, Generation, PreparedSelection, Selection, SelectionRefusal, Status,
    Store,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What one check found, as the host logs it and the runner is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The head names what this client already has; nothing was written.
    Current,
    /// A bundle is on disk whole and selected for the next launch.
    Staged {
        /// The entry's name.
        entry: String,
        /// Its stream `seq`.
        seq: u64,
    },
    /// Nothing changed, and this is why.
    Refused(String),
}

impl std::fmt::Display for Outcome {
    /// One line: `current` · `staged seq N` · `refused: …`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Outcome::Current => write!(f, "current"),
            Outcome::Staged { seq, .. } => write!(f, "staged seq {seq}"),
            Outcome::Refused(why) => write!(f, "refused: {why}"),
        }
    }
}

/// The store, opened for one binary, with what the host has told it about
/// this launch.
#[derive(Debug)]
pub struct Client {
    store: Store,
    baked: Baked,
    head_url: Option<String>,
    assets_root: PathBuf,
    /// Embedded assets by name, hashed the first time a check asks.
    embedded: HashMap<String, Option<EmbeddedAsset>>,
    /// Whether the selection at open is what booted (a plan the host was
    /// handed — `EXACT_PLAN`, the dev loop — boots instead and is nobody's
    /// to count).
    booted_selection: bool,
    started: bool,
    succeeded: bool,
    /// Non-leaking classification of the last refused check or boot selection.
    last_refusal: Option<Refusal>,
    /// Shared with every check begun and not yet finished or dropped.
    checks: std::sync::Arc<()>,
}

/// An owned check snapshot: fetching it needs no access to the live client.
#[derive(Debug)]
pub struct CheckRequest {
    store: Store,
    head: String,
    assets_root: PathBuf,
    embedded: HashMap<String, Option<EmbeddedAsset>>,
    check: std::sync::Arc<()>,
}

/// A finished download, ready to revalidate against the live client record.
#[derive(Debug)]
pub struct DownloadedCheck {
    dir: PathBuf,
    head: String,
    downloaded: Result<crate::store::Downloaded, (String, Refusal)>,
    embedded: HashMap<String, Option<EmbeddedAsset>>,
    check: std::sync::Arc<()>,
}

impl CheckRequest {
    /// The head URL, for the host transport's response-size bound.
    pub fn head_url(&self) -> &str {
        &self.head
    }

    /// Fetch and verify the head and missing files without holding a host
    /// mutex. Whole entries may be added, but the selection record is untouched.
    pub fn fetch(
        mut self,
        fetch: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> DownloadedCheck {
        let mut embedded = |name: &str| {
            self.embedded
                .entry(name.to_string())
                .or_insert_with(|| embedded_asset(&self.assets_root, name))
                .clone()
        };
        let downloaded = self.store.download(&self.head, fetch, &mut embedded);
        DownloadedCheck {
            dir: self.store.dir().to_path_buf(),
            head: self.head,
            downloaded,
            embedded: self.embedded,
            check: self.check,
        }
    }
}

impl Client {
    /// Open the store for the binary whose `compat.json` and plan bytes are
    /// given, under `base` — the platform's data directory — at
    /// `<base>/exact/<app id>/update`, subject to the dev overrides above.
    /// `assets_root` is where the binary's own assets live by name (the
    /// bundle, `EXACT_ASSETS`). Refused when the file names no cohort, when
    /// it says this binary links no store (`store.L` of `0`), or when there
    /// is no `base` and no override names a directory.
    pub fn open(
        base: Option<&Path>,
        assets_root: &Path,
        compat: &str,
        plan: &[u8],
    ) -> Result<Client, String> {
        let origin = std::env::var("EXACT_UPDATE_ORIGIN")
            .ok()
            .filter(|s| !s.is_empty());
        Client::open_in(base, assets_root, compat, plan, origin.as_deref())
    }

    /// [`Client::open`] with the `EXACT_UPDATE_ORIGIN` override given, not
    /// read from the environment. A development binary checks only this.
    pub fn open_at(
        base: &Path,
        assets_root: &Path,
        compat: &str,
        plan: &[u8],
        origin: Option<&str>,
    ) -> Result<Client, String> {
        Client::open_in(Some(base), assets_root, compat, plan, origin)
    }

    fn open_in(
        base: Option<&Path>,
        assets_root: &Path,
        compat: &str,
        plan: &[u8],
        origin: Option<&str>,
    ) -> Result<Client, String> {
        let baked = Baked::from_compat(compat, plan)?;
        if !baked.store_linked {
            return Err("this binary links no update store (L = 0)".into());
        }
        let dir = store_dir(base, &baked.embedded.app_id)?;
        let mut store = Store::open(&dir, baked.embedded.clone())?;
        store.hold_staged(baked.activate == Activate::AppDecides);
        let head_url = baked.head_url(origin);
        Ok(Client {
            store,
            baked,
            head_url,
            assets_root: assets_root.to_path_buf(),
            embedded: HashMap::new(),
            booted_selection: false,
            started: false,
            succeeded: false,
            last_refusal: None,
            checks: Default::default(),
        })
    }

    /// Where the check looks, or `None` when neither the manifest nor the
    /// environment names an origin.
    pub fn head_url(&self) -> Option<&str> {
        self.head_url.as_deref()
    }

    /// The store's directory.
    pub fn dir(&self) -> &Path {
        self.store.dir()
    }

    /// The immutable baked identity, used to describe a prepared generation.
    pub fn embedded(&self) -> &crate::Embedded {
        &self.baked.embedded
    }

    /// When a staged bundle applies (the manifest's `deploy.activate`).
    pub fn activate_policy(&self) -> Activate {
        self.baked.activate
    }

    /// What this launch boots (`Store::select`).
    pub fn selection(&self) -> Selection {
        self.store.select()
    }

    /// Non-fatal reason this launch opened at entry zero, if any.
    pub fn launch_note(&self) -> Option<&str> {
        self.store.launch_note()
    }

    /// Prepare the update selected for this launch, or `None` for entry zero.
    /// The plan bytes and complete asset roster are pinned to one generation;
    /// a corrupt plan returns refreshed fallback status instead of booting or
    /// counting that selection.
    pub fn prepare_selected(&mut self) -> Result<Option<PreparedSelection>, SelectionRefusal> {
        let selected_seq = self.store.select().seq;
        let prepared = self.store.prepare_selected().and_then(|candidate| {
            if let Some(selection) = &candidate {
                if let Err(reason) = self.require_module_pair(selection) {
                    return Err(self.store.refuse_prepared(&selection.generation, reason));
                }
            }
            Ok(candidate)
        });
        let prepared = match prepared {
            Ok(ok) => Ok(ok),
            Err(mut refusal) => {
                let r = Refusal::new("boot", selected_seq);
                self.last_refusal = Some(r);
                refusal.status.refused_reason = r.reason;
                refusal.status.refused_seq = r.seq;
                Err(refusal)
            }
        };
        self.booted_selection = matches!(prepared, Ok(Some(_)));
        prepared
    }

    /// The selection as one JSON line for a host that reads it across an
    /// ABI: `{"entry":…|null,"seq":N,"plan":"…","assets":"…"}` — the paths
    /// empty for entry zero.
    pub fn selection_json(&self) -> String {
        let s = self.store.select();
        let mut out = String::from("{\"entry\":");
        match &s.entry {
            Some(e) => json_string(e, &mut out),
            None => out.push_str("null"),
        }
        out.push_str(&format!(",\"seq\":{},\"plan\":", s.seq));
        json_string(
            &s.plan
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            &mut out,
        );
        out.push_str(",\"assets\":");
        json_string(
            &s.assets_dir
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            &mut out,
        );
        out.push('}');
        out
    }

    /// The selection is booting: count it (LLP 1026 D11), once per process.
    pub fn boot_started(&mut self) -> Result<(), String> {
        if self.started {
            return Ok(());
        }
        self.started = true;
        self.booted_selection = true;
        self.store.boot_started()
    }

    /// The selected entry's plan was refused at boot and entry zero booted
    /// instead: the failure stands in the record (first pixel will not bless
    /// the entry). Returns the journal line and the refreshed running status
    /// together so a host cannot publish one without the other.
    pub fn entry_refused(&mut self, entry: &str, why: &str) -> (String, Status) {
        self.booted_selection = false;
        let refused_seq = self.store.select().seq;
        self.store.entry_refused();
        self.last_refusal = Some(Refusal::new("boot", refused_seq));
        (
            format!("exact update: entry {entry} refused at boot: {why}; booted entry zero"),
            self.status(),
        )
    }

    /// A prepared generation's asset verification failed before it became
    /// live. Integrity failure removes that boot candidate without a boot
    /// count or blessing and returns already-refreshed fallback status. This
    /// is not a per-session refusal API for a multi-session host.
    pub fn selection_corrupt(
        &mut self,
        generation: &Generation,
        why: impl Into<String>,
    ) -> SelectionRefusal {
        self.booted_selection = false;
        let mut refusal = self.store.refuse_prepared(generation, why);
        let r = Refusal::new("corrupt", generation.seq);
        self.last_refusal = Some(r);
        refusal.status.refused_reason = r.reason;
        refusal.status.refused_seq = r.seq;
        refusal
    }

    /// First pixel: the selection that booted is good (LLP 1026 D11), once
    /// per process, and only when the selection is what booted.
    pub fn boot_succeeded(&mut self, generation: &Generation) -> Result<(), String> {
        if self.succeeded || !self.booted_selection || *generation != self.store.generation() {
            return Ok(());
        }
        self.store.boot_succeeded(generation)?;
        self.succeeded = true;
        Ok(())
    }

    /// Record a non-leaking check refusal (for example when `begin_check`
    /// fails because no update origin is configured) and return its host-log
    /// [`Outcome`].
    pub fn refuse_check(&mut self, reason: &'static str, why: String) -> Outcome {
        self.last_refusal = Some(Refusal::new(reason, 0));
        Outcome::Refused(why)
    }

    /// One check against the head, over the host's `fetch` — every URL the
    /// store needs goes through it, the head first. Never an error: a
    /// refusal is an [`Outcome`] the host logs.
    pub fn check(&mut self, fetch: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>) -> Outcome {
        match self.begin_check() {
            Ok(request) => self.finish_check(request.fetch(fetch)),
            Err(why) => self.refuse_check("origin", why),
        }
    }

    /// Snapshot the check's immutable inputs under the host mutex, then let
    /// [`CheckRequest::fetch`] run after releasing it.
    pub fn begin_check(&self) -> Result<CheckRequest, String> {
        let head = self.head_url.clone().ok_or_else(|| {
            "no origin: the manifest names none and EXACT_UPDATE_ORIGIN is unset".to_string()
        })?;
        Ok(CheckRequest {
            store: self.store.check_snapshot(),
            head,
            assets_root: self.assets_root.clone(),
            embedded: self.embedded.clone(),
            check: self.checks.clone(),
        })
    }

    /// Adopt a downloaded check under the host mutex. Only its result is
    /// applied; boot and activation state changed during the fetch survives.
    pub fn finish_check(&mut self, downloaded: DownloadedCheck) -> Outcome {
        if downloaded.dir != self.dir() || self.head_url.as_deref() != Some(&downloaded.head) {
            return self.refuse_check(
                "refused",
                "the update client changed during its check".into(),
            );
        }
        // Another check still outstanding may have written an entry and
        // blobs that no record names yet: collection waits for the last.
        drop(downloaded.check);
        let collect = std::sync::Arc::strong_count(&self.checks) == 1;
        self.embedded.extend(downloaded.embedded);
        let head = downloaded.head;
        let downloaded = match downloaded.downloaded {
            Ok(downloaded) => downloaded,
            Err((why, refusal)) => {
                self.last_refusal = Some(refusal);
                return Outcome::Refused(why);
            }
        };
        let seq = downloaded.envelope.stream.seq;
        let mut embedded = |name: &str| self.embedded.get(name).cloned().flatten();
        match self
            .store
            .finish_check(downloaded, &head, &mut embedded, collect)
        {
            Ok(Check::Current { .. }) => {
                self.last_refusal = None;
                Outcome::Current
            }
            Ok(Check::Staged { entry, seq, .. }) => {
                self.last_refusal = None;
                Outcome::Staged { entry, seq }
            }
            Err(why) => {
                self.last_refusal = Some(refusal::classify(&why, seq));
                Outcome::Refused(why)
            }
        }
    }

    /// The staged generation, pinned but not applied.
    pub fn prepare_activation(&mut self) -> Result<Option<PreparedSelection>, String> {
        let selection = self.store.prepare_activation()?;
        if let Some(candidate) = &selection {
            self.require_module_pair(candidate)?;
        }
        Ok(selection)
    }

    fn require_module_pair(&self, selection: &PreparedSelection) -> Result<(), String> {
        if !self.baked.requires_typescript_pair {
            return Ok(());
        }
        let names = selection.assets.names();
        let typescript: Vec<&str> = names
            .iter()
            .map(String::as_str)
            .filter(|name| name.starts_with("typescript/"))
            .collect();
        if typescript != ["typescript/app.hbc", "typescript/app.module.json"]
            || names.iter().any(|name| name.starts_with("rust/"))
        {
            return Err("signed generation requires its TypeScript module pair".into());
        }
        Ok(())
    }

    /// Commit the exact candidate accepted by the host. A new generation
    /// gets its own first-pixel acknowledgement, not the previous boot's.
    pub fn commit_activation(&mut self, generation: &Generation) -> Result<(), String> {
        self.store.commit_activation(generation)?;
        self.started = false;
        self.succeeded = false;
        self.booted_selection = true;
        self.last_refusal = None;
        Ok(())
    }

    /// The app generation this process actually runs.
    pub fn generation(&self) -> Generation {
        self.store.generation()
    }

    /// What the app and the agent are told (`Store::status`).
    pub fn status(&self) -> Status {
        let mut status = self.store.status();
        if let Some(refusal) = self.last_refusal {
            status.refused_reason = refusal.reason;
            status.refused_seq = refusal.seq;
        }
        status
    }
}

/// The store's directory: `EXACT_UPDATE_DIR`, else a fresh temporary
/// directory under `EXACT_AGENT=1`, else `<base>/exact/<app id>/update`.
fn store_dir(base: Option<&Path>, app_id: &str) -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("EXACT_UPDATE_DIR").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if let Some(dir) = agent_store_dir() {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(dir);
    }
    let base = base.ok_or("no data directory for the update store")?;
    let id = if app_id.is_empty() { "app" } else { app_id };
    Ok(base.join("exact").join(id).join("update"))
}

/// The fresh temporary directory a store under `EXACT_AGENT=1` takes when
/// no `EXACT_UPDATE_DIR` names one.
fn agent_store_dir() -> Option<PathBuf> {
    (std::env::var_os("EXACT_UPDATE_DIR").is_none_or(|v| v.is_empty())
        && std::env::var_os("EXACT_AGENT").is_some())
    .then(|| std::env::temp_dir().join(format!("exact-update-agent-{}", std::process::id())))
}

/// Remove the store's fresh temporary directory, if it has one. A host
/// registers this to run at the process's exit (`ibex2::process::wait_at_exit`),
/// so a drive's store goes with the process.
pub fn remove_agent_store() {
    if let Some(dir) = agent_store_dir() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The asset the binary embeds under `name`, hashed, or `None`. The
/// name is the envelope's — `assets/mark.png`, `deck/index.html`,
/// `shaders/glass.wgsl` — under the asset root; a `shaders/` name is also
/// tried under `gpu/`, where the source tree keeps them when the root is
/// the app directory rather than a bundle.
fn embedded_asset(root: &Path, name: &str) -> Option<EmbeddedAsset> {
    if crate::envelope::safe_name(name).is_err() {
        return None;
    }
    let mut candidates = vec![root.join(name)];
    if name.starts_with("shaders/") {
        candidates.push(root.join("gpu").join(name));
    }
    candidates.into_iter().find_map(|path| {
        let bytes = std::fs::read(&path).ok()?;
        Some(EmbeddedAsset {
            sha256: sha256_hex(&bytes),
            path,
        })
    })
}

fn json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("exact-client-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const COMPAT: &str = r#"{"id":"abc","inputs":{"app":"com.exact.t","keys":null,"trust":"development","store":{"L":"A"}},"delivery":{"activate":"next-launch","channel":"prod","origin":"https://o.example"}}"#;
    /// Dev binaries check only a named origin; name the fixture's.
    const ORIGIN: &str = "https://o.example";

    #[test]
    #[cfg_attr(
        windows,
        ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
    )]
    fn a_client_opens_under_the_app_id_and_names_its_head() {
        let base = temp("open");
        let assets = temp("open-assets");
        std::fs::create_dir_all(assets.join("assets")).unwrap();
        std::fs::write(assets.join("assets/mark.png"), b"a mark").unwrap();
        let mut c = Client::open_at(&base, &assets, COMPAT, b"plan", Some(ORIGIN)).unwrap();
        assert_eq!(c.dir(), base.join("exact/com.exact.t/update"));
        assert_eq!(
            c.head_url(),
            Some("https://o.example/.exact/prod/abc/exact.json")
        );
        assert_eq!(c.activate_policy(), Activate::NextLaunch);
        assert!(c.prepare_selected().unwrap().is_none());
        assert!(matches!(c.prepare_selected(), Ok(None)));
        assert_eq!(
            c.selection_json(),
            "{\"entry\":null,\"seq\":0,\"plan\":\"\",\"assets\":\"\"}"
        );
        // The boot marks are once, and only for the selection.
        c.boot_started().unwrap();
        c.boot_started().unwrap();
        c.boot_succeeded(&c.generation()).unwrap();
        assert_eq!(c.status().stream, "embedded");
        assert_eq!(
            embedded_asset(&assets, "assets/mark.png"),
            Some(EmbeddedAsset {
                sha256: sha256_hex(b"a mark"),
                path: assets.join("assets/mark.png"),
            })
        );
        assert_eq!(embedded_asset(&assets, "assets/none.png"), None);
        assert_eq!(embedded_asset(&assets, "../mark.png"), None);
        // A check with no reachable origin is a refusal, never an error.
        let mut fetch = |url: &str| -> Result<Vec<u8>, String> { Err(format!("down: {url}")) };
        assert_eq!(
            c.check(&mut fetch),
            Outcome::Refused("down: https://o.example/.exact/prod/abc/exact.json".into())
        );
        assert_eq!(
            c.check(&mut fetch).to_string(),
            "refused: down: https://o.example/.exact/prod/abc/exact.json"
        );
        // Refusal status reports a typed non-leaking code, never the raw URL.
        assert_eq!(c.status().refused_reason, "network");
        assert_eq!(c.status().refused_seq, 0);
        // A rollback head carries its refused seq and clears once a valid check succeeds.
        let plan_v2 = b"plan-v2";
        let plan_v1 = b"plan-v1";
        let mut fetch_v2 = |url: &str| -> Result<Vec<u8>, String> {
            if url.ends_with("exact.json") {
                Ok(head(2, plan_v2))
            } else {
                Ok(plan_v2.to_vec())
            }
        };
        assert!(matches!(
            c.check(&mut fetch_v2),
            Outcome::Staged { seq: 2, .. }
        ));
        assert_eq!(c.status().refused_reason, "");
        assert_eq!(c.status().refused_seq, 0);
        let mut fetch_v1 = |url: &str| -> Result<Vec<u8>, String> {
            if url.ends_with("exact.json") {
                Ok(head(1, plan_v1))
            } else {
                Ok(plan_v1.to_vec())
            }
        };
        assert!(matches!(c.check(&mut fetch_v1), Outcome::Refused(_)));
        assert_eq!(c.status().refused_reason, "rollback");
        assert_eq!(c.status().refused_seq, 1);
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&assets);
    }

    fn head(seq: u64, plan: &[u8]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "exact": 1, "app": {"id": "com.exact.t"},
            "plan": {"url": "./app.plan", "sha256": sha256_hex(plan), "bytes": plan.len()},
            "stream": {"channel": "prod", "compatibilityId": "abc", "seq": seq}
        }))
        .unwrap()
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
    )]
    fn a_download_cannot_overwrite_a_newer_check_or_concurrent_activation() {
        let base = temp("check-race");
        let mut client = Client::open_at(&base, &base, COMPAT, b"embedded", Some(ORIGIN)).unwrap();
        let fetch = |seq, plan: &[u8]| {
            client.begin_check().unwrap().fetch(&mut |url| {
                Ok(if url.ends_with("exact.json") {
                    head(seq, plan)
                } else {
                    plan.to_vec()
                })
            })
        };
        let older = fetch(1, b"older");
        let newer = fetch(2, b"newer");
        assert!(matches!(
            client.finish_check(newer),
            Outcome::Staged { seq: 2, .. }
        ));
        let candidate = client.prepare_activation().unwrap().unwrap();
        assert_eq!(&*candidate.plan, b"newer");
        client.commit_activation(&candidate.generation).unwrap();
        client.boot_started().unwrap();
        client.boot_succeeded(&client.generation()).unwrap();
        let record = std::fs::read(client.dir().join("record.json")).unwrap();
        assert!(
            matches!(client.finish_check(older), Outcome::Refused(why) if why.contains("below the accepted seq 2"))
        );
        assert_eq!(
            std::fs::read(client.dir().join("record.json")).unwrap(),
            record
        );
        assert_eq!(client.status().running_seq, 2);
        assert!(!client.status().staged);
        drop(client);
        let mut reopened =
            Client::open_at(&base, &base, COMPAT, b"embedded", Some(ORIGIN)).unwrap();
        assert_eq!(
            reopened.prepare_selected().unwrap().unwrap().plan.as_ref(),
            b"newer"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    /// Finishing an older check keeps a newer outstanding one's entry: the
    /// newer then stages from what it downloaded. A check dropped unfinished
    /// keeps nothing past the next finish.
    #[test]
    #[cfg_attr(
        windows,
        ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
    )]
    fn an_older_check_finished_first_keeps_a_newer_one_s_download() {
        let base = temp("check-order");
        let mut client = Client::open_at(&base, &base, COMPAT, b"embedded", Some(ORIGIN)).unwrap();
        let fetch = |client: &Client, seq, plan: &[u8]| {
            client.begin_check().unwrap().fetch(&mut |url| {
                Ok(if url.ends_with("exact.json") {
                    head(seq, plan)
                } else {
                    plan.to_vec()
                })
            })
        };
        let entries = |client: &Client| {
            std::fs::read_dir(client.dir().join("entries"))
                .unwrap()
                .count()
        };
        let older = fetch(&client, 1, b"older");
        let newer = fetch(&client, 2, b"newer");
        let dropped = fetch(&client, 3, b"dropped");
        drop(dropped);
        assert!(matches!(
            client.finish_check(older),
            Outcome::Staged { seq: 1, .. }
        ));
        assert_eq!(entries(&client), 3, "the outstanding newer entry is kept");
        assert!(matches!(
            client.finish_check(newer),
            Outcome::Staged { seq: 2, .. }
        ));
        assert_eq!(
            &*client.prepare_activation().unwrap().unwrap().plan,
            b"newer"
        );
        assert_eq!(entries(&client), 1, "the dropped and older entries go");
        let _ = std::fs::remove_dir_all(base);
    }

    /// A check whose record write fails stages nothing, in this process or
    /// the next: what `status` reports matches the record on disk.
    #[test]
    #[cfg(unix)]
    fn a_check_whose_record_write_fails_stages_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let base = temp("record-write");
        let mut client = Client::open_at(&base, &base, COMPAT, b"embedded", Some(ORIGIN)).unwrap();
        let downloaded = client.begin_check().unwrap().fetch(&mut |url| {
            Ok(if url.ends_with("exact.json") {
                head(1, b"one")
            } else {
                b"one".to_vec()
            })
        });
        let dir = client.dir().to_path_buf();
        let mode = |bits| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(bits));
        mode(0o555).unwrap();
        let outcome = client.finish_check(downloaded);
        mode(0o755).unwrap();
        assert!(
            matches!(&outcome, Outcome::Refused(why) if why.contains("cannot write")),
            "{outcome}"
        );
        assert!(!client.status().staged);
        assert_eq!(client.status().selected_seq, 0);
        // The same head stages once the record can be written.
        let downloaded = client.begin_check().unwrap().fetch(&mut |url| {
            Ok(if url.ends_with("exact.json") {
                head(1, b"one")
            } else {
                b"one".to_vec()
            })
        });
        assert!(matches!(
            client.finish_check(downloaded),
            Outcome::Staged { seq: 1, .. }
        ));
        assert_eq!(client.status().selected_seq, 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A blessing whose write fails is not latched: a retry in the same
    /// process writes it, so the next launch does not count the boot that
    /// reached first pixel as a second strike.
    #[test]
    #[cfg(unix)]
    fn a_failed_blessing_can_be_retried() {
        use std::os::unix::fs::PermissionsExt;
        let base = temp("blessing");
        let open = || Client::open_at(&base, &base, COMPAT, b"embedded", Some(ORIGIN)).unwrap();
        let mut client = open();
        let downloaded = client.begin_check().unwrap().fetch(&mut |url| {
            Ok(if url.ends_with("exact.json") {
                head(1, b"one")
            } else {
                b"one".to_vec()
            })
        });
        assert!(matches!(
            client.finish_check(downloaded),
            Outcome::Staged { seq: 1, .. }
        ));
        drop(client);
        // One launch of the selection died before first pixel.
        let mut died = open();
        assert!(died.prepare_selected().unwrap().is_some());
        died.boot_started().unwrap();
        drop(died);

        let mut client = open();
        assert!(client.prepare_selected().unwrap().is_some());
        client.boot_started().unwrap();
        let dir = client.dir().to_path_buf();
        let mode = |bits| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(bits));
        mode(0o555).unwrap();
        let blessed = client.boot_succeeded(&client.generation());
        mode(0o755).unwrap();
        assert!(blessed.is_err(), "the blessing could not be written");
        client.boot_succeeded(&client.generation()).unwrap();
        drop(client);

        let mut next = open();
        let selected = next.prepare_selected().unwrap();
        assert_eq!(selected.map(|s| s.plan.to_vec()), Some(b"one".to_vec()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_stripped_binary_and_a_bad_file_open_no_store() {
        let base = temp("stripped");
        let stripped = COMPAT.replace("\"L\":\"A\"", "\"L\":\"0\"");
        assert!(Client::open_at(&base, &base, &stripped, b"", Some(ORIGIN))
            .unwrap_err()
            .contains("L = 0"));
        assert!(Client::open_at(&base, &base, "{}", b"", Some(ORIGIN)).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn no_data_directory_opens_no_store() {
        let refused = Client::open_in(None, Path::new("."), COMPAT, b"", Some(ORIGIN)).unwrap_err();
        assert_eq!(refused, "no data directory for the update store");
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
    )]
    fn entry_refused_keeps_first_pixel_from_blessing_it() {
        let base = temp("refused");
        let mut c = Client::open_at(&base, &base, COMPAT, b"plan", Some(ORIGIN)).unwrap();
        c.boot_started().unwrap();
        let (line, status) = c.entry_refused("deadbeef", "format 9 is newer than this binary");
        assert!(line.starts_with("exact update: entry deadbeef refused at boot: format 9"));
        assert!(line.ends_with("booted entry zero"));
        assert_eq!(status.entry, None);
        assert_eq!(status.stream, "embedded");
        assert_eq!(status.running_seq, 0);
        c.boot_succeeded(&c.generation()).unwrap();
        assert!(!c.succeeded);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A check whose pre-fetch snapshot skipped `write_entry` (seeing the
    /// staged bundle as current) must not resurrect that bundle as `Staged`
    /// after `prepare_activation` refuses it for corruption in the meantime.
    #[test]
    #[cfg_attr(
        windows,
        ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
    )]
    fn finish_check_does_not_resurrect_a_corrupt_entry_refused_during_fetch() {
        let base = temp("toctou-resurrect");
        let mut client = Client::open_at(&base, &base, COMPAT, b"embedded", Some(ORIGIN)).unwrap();
        let serve = |url: &str| {
            Ok(if url.ends_with("exact.json") {
                head(1, b"plan one")
            } else {
                b"plan one".to_vec()
            })
        };
        let Outcome::Staged { entry, seq: 1 } = client.check(&mut |url| serve(url)) else {
            panic!("seq 1 should stage");
        };
        // Start a check while seq 1 is still intact so `download` skips `write_entry`.
        let downloaded = client.begin_check().unwrap().fetch(&mut |url| serve(url));
        // Before `finish_check` runs, corrupt `app.plan` and refuse it via `prepare_activation`.
        let plan = client.dir().join("entries").join(&entry).join("app.plan");
        std::fs::remove_file(&plan).unwrap();
        std::fs::write(&plan, b"rotten!!").unwrap();
        assert!(client.prepare_activation().is_err());
        assert!(!client.status().staged);
        assert_eq!(client.status().selected_seq, 0);

        // `finish_check` must refuse instead of re-staging the corrupt entry.
        let outcome = client.finish_check(downloaded);
        assert!(
            matches!(&outcome, Outcome::Refused(_)),
            "expected refusal, got {outcome:?}"
        );
        assert!(!client.status().staged);
        assert_eq!(client.status().selected_seq, 0);

        // A fresh check now repairs and stages seq 1 cleanly.
        assert!(matches!(
            client.check(&mut |url| serve(url)),
            Outcome::Staged { seq: 1, .. }
        ));
        let prepared = client.prepare_activation().unwrap().unwrap();
        assert_eq!(&*prepared.plan, b"plan one");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
    )]
    fn hermes_binary_with_rust_off_requires_signed_typescript_module_pair() {
        let compat = r#"{"id":"abc","inputs":{"app":"com.exact.t","keys":null,"trust":"development","store":{"L":"A"},"executors":["hermes","native"],"rustMode":"off"},"delivery":{"activate":"next-launch","channel":"prod","origin":"https://o.example"}}"#;
        let head_with_assets = |seq: u64, plan: &[u8], assets: &[(&str, &[u8])]| {
            let mut blobs = std::collections::HashMap::<String, Vec<u8>>::new();
            blobs.insert(sha256_hex(plan), plan.to_vec());
            let mut cards = Vec::new();
            for (name, bytes) in assets {
                let sha = sha256_hex(bytes);
                blobs.insert(sha.clone(), bytes.to_vec());
                cards.push(serde_json::json!({
                    "name": name,
                    "sha256": sha,
                    "bytes": bytes.len(),
                    "url": format!("../../blobs/{sha}")
                }));
            }
            let index = serde_json::to_vec(&serde_json::json!({ "assets": cards })).unwrap();
            let index_sha = sha256_hex(&index);
            blobs.insert(index_sha.clone(), index.clone());
            let envelope = serde_json::json!({
                "exact": 1,
                "app": { "id": "com.exact.t" },
                "stream": { "channel": "prod", "compatibilityId": "abc", "seq": seq },
                "plan": {
                    "sha256": sha256_hex(plan),
                    "bytes": plan.len(),
                    "url": format!("../../blobs/{}", sha256_hex(plan))
                },
                "assets": {
                    "sha256": index_sha,
                    "bytes": index.len(),
                    "count": assets.len(),
                    "url": format!("../../blobs/{index_sha}")
                }
            });
            (serde_json::to_vec(&envelope).unwrap(), blobs)
        };

        // Plan-only, incomplete TS pair, and rust/-bearing bundles are refused on both activation and launch.
        for (label, assets) in [
            ("plan-only", vec![]),
            ("incomplete-ts", vec![("typescript/app.hbc", &b"hbc"[..])]),
            (
                "rust-pair",
                vec![
                    ("rust/app.module.json", &b"{}"[..]),
                    ("rust/app.module.wasm", &b"wasm"[..]),
                ],
            ),
            (
                "both-pairs",
                vec![
                    ("typescript/app.hbc", &b"hbc"[..]),
                    ("typescript/app.module.json", &b"{}"[..]),
                    ("rust/app.module.json", &b"{}"[..]),
                ],
            ),
        ] {
            let base = temp(&format!("ts-pair-refuse-{label}"));
            let mut client =
                Client::open_at(&base, &base, compat, b"embedded", Some(ORIGIN)).unwrap();
            let (env_bytes, blobs) = head_with_assets(1, b"plan v1", &assets);
            let outcome = client.check(&mut |url| {
                if url.ends_with("exact.json") {
                    Ok(env_bytes.clone())
                } else {
                    let sha = url.rsplit('/').next().unwrap();
                    Ok(blobs.get(sha).unwrap().clone())
                }
            });
            assert!(
                matches!(outcome, Outcome::Staged { seq: 1, .. }),
                "{label}: {outcome:?}"
            );
            assert!(
                client.prepare_activation().is_err(),
                "{label}: prepare_activation must refuse"
            );
            let mut relaunch =
                Client::open_at(&base, &base, compat, b"embedded", Some(ORIGIN)).unwrap();
            assert!(
                relaunch.prepare_selected().is_err(),
                "{label}: prepare_selected must refuse and fall back to entry zero"
            );
            assert_eq!(relaunch.status().entry, None, "{label}");
            let _ = std::fs::remove_dir_all(&base);
        }

        // Complete signed TypeScript module pair succeeds on both activation and launch.
        let base = temp("ts-pair-admit");
        let mut client = Client::open_at(&base, &base, compat, b"embedded", Some(ORIGIN)).unwrap();
        let (env_bytes, blobs) = head_with_assets(
            1,
            b"plan v2",
            &[
                ("typescript/app.hbc", b"hbc"),
                ("typescript/app.module.json", b"{}"),
            ],
        );
        let outcome = client.check(&mut |url| {
            if url.ends_with("exact.json") {
                Ok(env_bytes.clone())
            } else {
                let sha = url.rsplit('/').next().unwrap();
                Ok(blobs.get(sha).unwrap().clone())
            }
        });
        assert!(matches!(outcome, Outcome::Staged { seq: 1, .. }));
        assert_eq!(
            &*client.prepare_activation().unwrap().unwrap().plan,
            b"plan v2"
        );
        let mut relaunch =
            Client::open_at(&base, &base, compat, b"embedded", Some(ORIGIN)).unwrap();
        assert_eq!(
            &*relaunch.prepare_selected().unwrap().unwrap().plan,
            b"plan v2"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
