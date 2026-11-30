//! The update store on the painted hosts (LLP 1026 D9/D11/D12; LLP 1030 D7;
//! LLP 1030.000 §4 stage 4, the client half; LLP 1030.006 D3):
//! `exact_update::Client` behind a
//! lock the check's thread shares with the presenter, the check over
//! ibex2's transport — rustls off Apple, the platform's on a Mac, the
//! executor's own (`executor.rs`) — and its outcome delivered like a reply:
//! one byte on a socketpair the display loop polls beside the executor's,
//! the line on a channel the presenter drains (`Presenter::poll_update`).
//!
//! Where the store lives: `<base>/exact/<app id>/update`, the base the host
//! names (Linux: the data home as the app's own directories take it,
//! `exact_painted::picker::xdg_base`; Android: the reader's no-backup
//! directory), and no store without one; `EXACT_UPDATE_DIR` and
//! `EXACT_UPDATE_ORIGIN` as `exact_update::client` documents, and under
//! `EXACT_AGENT=1` a fresh temporary directory. The store is opened before
//! the boot, since the boot is what it selects (`app.rs`); first pixel is
//! the first frame presented (the display loop) or, headless, the boot
//! whole — laid out, its images in — before the agent serves or the frame
//! is painted. While a check downloads without the store lock, the presenter answers from
//! the last known status rather than waiting on a download.

use exact_runner::Delivery;
use exact_update::{Client, Generation, PreparedSelection, Status};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The head is a pointer card (LLP 1026 D11); a file is a plan or an asset.
const MAX_HEAD_BYTES: usize = exact_update::MAX_ENVELOPE_BYTES;

/// The store, the check's thread, and the wake.
pub struct Updates {
    client: Arc<Mutex<Client>>,
    /// The status as of the last store operation, readable while a check
    /// downloads.
    status: Arc<Mutex<Status>>,
    checking: Arc<AtomicBool>,
    lines: Arc<Mutex<VecDeque<String>>>,
    wake: UnixStream,
    signal: UnixStream,
    /// A boot's note — the selected entry refused at boot — taken once.
    note: Option<String>,
    generation: Generation,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Updates {
    pub(crate) fn pin(&mut self, generation: Generation) {
        self.generation = generation;
    }
    pub(crate) fn refuse_pinned(&mut self, why: &str) {
        self.selection_corrupt(&self.generation.clone(), why);
    }

    /// Open the store for the binary whose `compat.json` and baked plan are
    /// given, with `assets` as what it embeds by name, at
    /// `<base>/exact/<app id>/update`: the Linux host's data home, the
    /// Android reader's no-backup directory. Refused when the binary links
    /// no store, the directory cannot be made, or there is no `base` and no
    /// override names one.
    pub fn open(
        compat: &str,
        plan: &[u8],
        assets: &Path,
        base: Option<&Path>,
    ) -> Result<Updates, String> {
        let client = Client::open(base, assets, compat, plan)?;
        ibex2::process::wait_at_exit(exact_update::client::remove_agent_store);
        Updates::from_client(client)
    }

    /// Wrap an already-open client in the host's status and wake plumbing.
    /// Kept separate from [`open`](Self::open) so launch precedence can be
    /// exercised against a real selected store without process environment.
    pub fn from_client(client: Client) -> Result<Updates, String> {
        let status = client.status();
        let generation = client.generation();
        let (wake, signal) = UnixStream::pair().map_err(|e| format!("the update wake: {e}"))?;
        wake.set_nonblocking(true)
            .map_err(|e| format!("the update wake: {e}"))?;
        Ok(Updates {
            client: Arc::new(Mutex::new(client)),
            status: Arc::new(Mutex::new(status)),
            checking: Arc::new(AtomicBool::new(false)),
            lines: Arc::new(Mutex::new(VecDeque::new())),
            wake,
            signal,
            note: None,
            generation,
        })
    }

    /// The store's directory.
    pub fn dir(&self) -> PathBuf {
        lock(&self.client).dir().to_path_buf()
    }

    /// The selected generation's verified plan and complete asset roster;
    /// `None` for entry zero or after a durable launch-time refusal.
    pub fn prepare_selected(&mut self) -> Option<PreparedSelection> {
        let result = lock(&self.client).prepare_selected();
        match result {
            Ok(prepared) => prepared,
            Err(refusal) => {
                let line = format!("exact update: {refusal}; booted entry zero");
                eprintln!("{line}");
                *lock(&self.status) = *refusal.status;
                self.note = Some(line);
                None
            }
        }
    }

    /// The selection is booting: count it (LLP 1026 D11).
    pub fn boot_started(&mut self) {
        let mut c = lock(&self.client);
        if let Err(e) = c.boot_started() {
            self.note = Some(format!("exact update: {e}"));
        }
        *lock(&self.status) = c.status();
    }

    /// The selected entry's plan was refused at boot; entry zero boots.
    pub fn entry_refused(&mut self, entry: &str, why: &str) {
        let (note, status) = lock(&self.client).entry_refused(entry, why);
        eprintln!("{note}");
        self.note = Some(note);
        *lock(&self.status) = status;
    }

    /// A selected asset failed its signed card during the boot transaction;
    /// durably discard that generation and refresh the cached fallback facts.
    pub fn selection_corrupt(&mut self, generation: &Generation, why: &str) {
        let refusal = lock(&self.client).selection_corrupt(generation, why);
        let line = format!("exact update: {refusal}; booted entry zero");
        eprintln!("{line}");
        *lock(&self.status) = *refusal.status;
        self.note = Some(line);
    }

    /// First pixel: the selection that booted is good (LLP 1026 D11).
    pub fn boot_succeeded(&mut self) {
        let mut c = lock(&self.client);
        if let Err(e) = c.boot_succeeded(&self.generation) {
            self.note = Some(format!("exact update: {e}"));
        }
        *lock(&self.status) = c.status();
    }

    /// A boot's note for the journal, taken once.
    pub fn take_note(&mut self) -> Option<String> {
        self.note.take()
    }

    /// The wake's reading end: readable when a check ended (for `poll`).
    pub fn fd(&self) -> RawFd {
        self.wake.as_raw_fd()
    }

    /// Start a check on its own thread; `false` when one is running.
    pub fn check(&self) -> bool {
        self.check_and_wake(|| {})
    }

    pub(crate) fn check_and_wake(&self, wake: fn()) -> bool {
        if self.checking.swap(true, Ordering::SeqCst) {
            return false;
        }
        let client = Arc::clone(&self.client);
        let status = Arc::clone(&self.status);
        let checking = Arc::clone(&self.checking);
        let lines = Arc::clone(&self.lines);
        let Ok(mut signal) = self.signal.try_clone() else {
            self.checking.store(false, Ordering::SeqCst);
            return false;
        };
        let spawned = std::thread::Builder::new()
            .name("exact-update".into())
            .spawn(move || {
                let line = run_check(&client, &status);
                {
                    let mut queued = lock(&lines);
                    queued.push_back(line);
                    if queued.len() == 1 {
                        let _ = signal.write_all(&[1]);
                    }
                }
                checking.store(false, Ordering::SeqCst);
                wake();
            });
        if spawned.is_err() {
            self.checking.store(false, Ordering::SeqCst);
            return false;
        }
        true
    }

    /// A finished check's line, when one landed since the last take —
    /// `current` · `staged seq N` · `refused: …`. The wake descriptor stays
    /// readable while more completed outcomes remain queued.
    pub fn take_line(&mut self) -> Option<String> {
        let mut queued = lock(&self.lines);
        let line = queued.pop_front();
        let mut buf = [0u8; 64];
        while let Ok(n) = (&self.wake).read(&mut buf) {
            if n == 0 {
                break;
            }
        }
        if !queued.is_empty() {
            let _ = (&self.signal).write_all(&[1]);
        }
        line
    }

    /// Pin a staged candidate without changing live state.
    pub fn prepare_activation(&self) -> Result<Option<PreparedSelection>, String> {
        lock(&self.client).prepare_activation()
    }

    /// The presenter accepted this exact generation; commit it atomically.
    pub fn commit_activation(&mut self, generation: &Generation) -> Result<(), String> {
        let mut c = lock(&self.client);
        c.commit_activation(generation)?;
        self.generation = generation.clone();
        *lock(&self.status) = c.status();
        Ok(())
    }

    /// What the store has to say, into a runner's delivery facts (LLP 1030
    /// D7): the stream, the running and embedded `seq`, whether an entry is
    /// staged, the sunset; the binary's own facts are left as they were.
    pub(crate) fn staged_stream_into(&self, delivery: &mut Delivery) {
        let client = lock(&self.client);
        let embedded = client.embedded();
        delivery.stream = format!("{}/{}", embedded.channel, embedded.compatibility_id);
    }

    /// Copy the last completed store operation into the running delivery facts.
    pub fn status_into(&self, delivery: &mut Delivery) {
        let s = lock(&self.status);
        delivery.stream = s.stream.clone();
        delivery.seq = s.running_seq;
        delivery.embedded_seq = s.embedded_seq;
        delivery.staged = s.staged;
        delivery.sunset = s.sunset.as_ref().map(|c| c.message.clone());
        delivery.refused_reason = s.refused_reason.to_string();
        delivery.refused_seq = s.refused_seq;
    }
}

/// One check over ibex2's transport, on the calling thread: the outcome's
/// line. Every URL is bounded while the bytes arrive — the head at its
/// envelope ceiling, a file at the plan's.
fn run_check(client: &Mutex<Client>, status: &Mutex<Status>) -> String {
    run_check_with(
        client,
        status,
        ibex2::transport::default_transport().as_ref(),
    )
}

fn run_check_with(
    client: &Mutex<Client>,
    status: &Mutex<Status>,
    transport: &dyn ibex2::stdlib::fetch::Transport,
) -> String {
    let request = lock(client).begin_check();
    let downloaded = request.map(|request| {
        let head = request.head_url().to_string();
        request.fetch(&mut |url| fetch_one(transport, Some(&head), url))
    });
    let mut c = lock(client);
    let outcome = match downloaded {
        Ok(downloaded) => c.finish_check(downloaded),
        Err(why) => c.refuse_check("origin", why),
    };
    *lock(status) = c.status();
    outcome.to_string()
}

/// Fetch one update object. Update cards are same-origin, immutable objects;
/// a redirect is an answer to refuse, never authority to make another request.
fn fetch_one(
    transport: &dyn ibex2::stdlib::fetch::Transport,
    head: Option<&str>,
    url: &str,
) -> Result<Vec<u8>, String> {
    let limit = if head == Some(url) {
        MAX_HEAD_BYTES
    } else {
        exact_update::MAX_FILE_BYTES
    };
    let mut req = ibex2::stdlib::fetch::Request::get(url);
    req.redirect = ibex2::stdlib::fetch::RedirectMode::Manual;
    req.headers.set("cache-control", "no-cache");
    req.max_body = Some(limit);
    let r = transport.send(&req).map_err(|e| format!("{url}: {e}"))?;
    if r.status != 200 {
        return Err(format!("{url}: HTTP {}", r.status));
    }
    Ok(r.body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibex2::boundary::HostError;
    use ibex2::stdlib::fetch::{Headers, Request, Response, Transport};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const COMPAT: &str = r#"{"id":"abc","inputs":{"app":"com.exact.host-cache","keys":null,"trust":"development","store":{"L":"A"}},"delivery":{"activate":"next-launch","channel":"prod","origin":"https://updates.example"}}"#;
    /// Dev binaries check only a named origin; name the fixture's.
    const ORIGIN: &str = "https://updates.example";

    struct RedirectTransport {
        requests: AtomicUsize,
    }

    impl Transport for RedirectTransport {
        fn open(
            &self,
            request: &Request,
            signal: &ibex2::stdlib::abort::AbortSignal,
        ) -> Result<ibex2::stdlib::fetch::StreamingResponse, HostError> {
            self.requests.fetch_add(1, Ordering::SeqCst);
            assert_eq!(request.redirect, ibex2::stdlib::fetch::RedirectMode::Manual);
            let mut headers = Headers::new();
            headers.set_response("location", "https://attacker.example/entry.json");
            Ok(Response {
                status: 302,
                status_text: "Found".into(),
                headers,
                body: b"not an update".to_vec(),
                url: request.url.clone(),
                redirected: false,
            }
            .into_stream(request.body_limit(), signal.clone()))
        }
    }

    struct StalledTransport {
        block_head: bool,
        entered: std::sync::mpsc::Sender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
        head: Vec<u8>,
        plan: Vec<u8>,
    }

    impl Transport for StalledTransport {
        fn open(
            &self,
            request: &Request,
            signal: &ibex2::stdlib::abort::AbortSignal,
        ) -> Result<ibex2::stdlib::fetch::StreamingResponse, HostError> {
            let head = request.url.ends_with("exact.json");
            if head == self.block_head {
                self.entered.send(()).unwrap();
                lock(&self.release).recv().unwrap();
            }
            Ok(Response {
                status: 200,
                status_text: "OK".into(),
                headers: Headers::new(),
                body: if head {
                    self.head.clone()
                } else {
                    self.plan.clone()
                },
                url: request.url.clone(),
                redirected: false,
            }
            .into_stream(request.body_limit(), signal.clone()))
        }
    }

    fn head(seq: u64, plan: &[u8]) -> Vec<u8> {
        format!(r#"{{"exact":1,"app":{{"id":"com.exact.host-cache"}},"plan":{{"url":"./app.plan","sha256":"{}","bytes":{}}},"stream":{{"channel":"prod","compatibilityId":"abc","seq":{seq}}}}}"#, exact_update::sha256_hex(plan), plan.len()).into_bytes()
    }

    #[test]
    fn a_stalled_check_allows_selection_session_boot_and_activation() {
        let mut compat: serde_json::Value = serde_json::from_str(COMPAT).unwrap();
        compat["embedded"] = serde_json::json!({
            "seq": 0, "genesis": true, "entryDigest": null, "assets": [],
            "plan": {"sha256": exact_update::sha256_hex(b"embedded plan"), "bytes": b"embedded plan".len()},
            "version": "2.3.4", "buildNumber": "56"
        });
        let compat = compat.to_string();
        for block_head in [true, false] {
            let base = crate::TempDir(std::env::temp_dir().join(format!(
                "exact-linux-stalled-{}-{block_head}",
                std::process::id()
            )));
            let _ = std::fs::remove_dir_all(&base);
            let plan = caltrain::build().unwrap().encode();
            let mut client =
                Client::open_at(&base, &base, &compat, b"embedded plan", Some(ORIGIN)).unwrap();
            assert!(matches!(
                client.check(&mut |url| Ok(if url.ends_with("exact.json") {
                    head(1, &plan)
                } else {
                    plan.clone()
                })),
                exact_update::Outcome::Staged { seq: 1, .. }
            ));
            let mut updates = Updates::from_client(client).unwrap();
            let client = Arc::clone(&updates.client);
            let status = Arc::clone(&updates.status);
            let (entered_tx, entered_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let transport = StalledTransport {
                block_head,
                entered: entered_tx,
                release: Mutex::new(release_rx),
                head: head(2, b"new plan"),
                plan: b"new plan".to_vec(),
            };
            let checking = std::thread::spawn(move || run_check_with(&client, &status, &transport));
            entered_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            let (responsive_tx, responsive_rx) = std::sync::mpsc::channel();
            let thread_compat = compat.clone();
            let foreground = std::thread::spawn(move || {
                assert!(!updates.dir().as_os_str().is_empty());
                let candidate = updates.prepare_activation().unwrap().unwrap();
                let bytes = candidate.plan.to_vec();
                updates.commit_activation(&candidate.generation).unwrap();
                assert!(updates.prepare_activation().unwrap().is_none());
                let prepared = updates.prepare_selected().unwrap();
                assert_eq!(prepared.plan.as_ref(), bytes);
                let (session, _) = exact_painted::Host::boot(
                    &bytes,
                    caltrain_data::Caltrain,
                    Box::<exact_kernel::MonospaceMeasurer>::default(),
                    390.0,
                    844.0,
                )
                .unwrap();
                assert!(session.kernel().live_count() > 0);
                updates.boot_started();
                updates.boot_succeeded();
                let mut delivery = Delivery::default().with_compat(&thread_compat);
                updates.status_into(&mut delivery);
                assert_eq!(
                    (&*delivery.version, &*delivery.build_number),
                    ("2.3.4", "56")
                );
                responsive_tx
                    .send((updates, delivery.seq, delivery.staged))
                    .unwrap();
            });
            let response = responsive_rx.recv_timeout(std::time::Duration::from_secs(2));
            release_tx.send(()).unwrap();
            foreground.join().unwrap();
            assert_eq!(checking.join().unwrap(), "staged seq 2");
            let (updates, seq, staged) = response.unwrap();
            assert_eq!((seq, staged), (1, false));
            let mut delivery = Delivery::default().with_compat(&compat);
            updates.status_into(&mut delivery);
            assert_eq!(delivery.seq, 1);
            assert_eq!(
                (&*delivery.version, &*delivery.build_number),
                ("2.3.4", "56")
            );
            assert!(delivery.staged);
            drop(updates);
            let _ = std::fs::remove_dir_all(base);
        }
    }

    fn stale_status() -> Status {
        Status {
            stream: "prod/abc".into(),
            selected_seq: 4,
            running_seq: 4,
            embedded_seq: 0,
            staged: false,
            sunset: None,
            entry: Some("stale-entry".into()),
            refused_reason: "",
            refused_seq: 0,
        }
    }

    #[test]
    fn update_fetch_refuses_redirect_without_following_location() {
        let transport = RedirectTransport {
            requests: AtomicUsize::new(0),
        };
        let head = "https://updates.example/apps/demo/head.json";

        let error = fetch_one(&transport, Some(head), head).unwrap_err();

        assert_eq!(error, format!("{head}: HTTP 302"));
        assert_eq!(transport.requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn boot_refusal_refreshes_the_cached_delivery_stream() {
        let base = crate::TempDir(
            std::env::temp_dir().join(format!("exact-linux-refusal-cache-{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&base);
        let client = Client::open_at(&base, &base, COMPAT, b"embedded plan", Some(ORIGIN)).unwrap();
        let (wake, signal) = UnixStream::pair().unwrap();
        wake.set_nonblocking(true).unwrap();
        let mut updates = Updates {
            client: Arc::new(Mutex::new(client)),
            status: Arc::new(Mutex::new(stale_status())),
            checking: Arc::new(AtomicBool::new(false)),
            lines: Arc::new(Mutex::new(VecDeque::new())),
            wake,
            signal,
            note: None,
            generation: Generation {
                entry: None,
                seq: 0,
            },
        };

        updates.entry_refused("stale-entry", "plan refused");

        let mut delivery = Delivery::default();
        updates.status_into(&mut delivery);
        assert_eq!(delivery.stream, "embedded");
        assert_eq!(delivery.seq, 0);
        assert!(updates.take_note().unwrap().contains("booted entry zero"));
        drop(updates);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn take_line_keeps_fd_readable_until_every_queued_outcome_is_taken() {
        let base = crate::TempDir(
            std::env::temp_dir().join(format!("exact-linux-wake-queue-{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&base);
        let client = Client::open_at(&base, &base, COMPAT, b"embedded plan", Some(ORIGIN)).unwrap();
        let mut updates = Updates::from_client(client).unwrap();
        {
            let mut queued = lock(&updates.lines);
            queued.push_back("current".into());
            queued.push_back("staged seq 2".into());
            (&updates.signal).write_all(&[1, 1]).unwrap();
        }

        let readable = |wake: &UnixStream| match (&*wake).read(&mut [0u8; 1]) {
            Ok(n) => n > 0,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => false,
            Err(e) => panic!("unexpected wake read error: {e}"),
        };

        assert_eq!(updates.take_line().as_deref(), Some("current"));
        assert!(
            readable(&updates.wake),
            "second queued outcome must keep the wake fd readable"
        );
        assert_eq!(updates.take_line().as_deref(), Some("staged seq 2"));
        assert!(!readable(&updates.wake));
        assert_eq!(updates.take_line(), None);
        drop(updates);
        let _ = std::fs::remove_dir_all(base);
    }
}
