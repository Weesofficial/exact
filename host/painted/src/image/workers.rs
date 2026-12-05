//! The process owns bounded persistent image workers sized from CPU cores
//! (`exact_raster::default_running_decodes`). Waiting work is source
//! identity/metadata; encoded bytes and raster buffers never enter this queue.
use super::{assets::ImageInput, png_decode, remote, svg_picture, Assets, Bitmap};
use crate::wake::Stream as UnixStream;
use exact_raster::{
    DecodePermit, Gate, RasterSession, Refusal, ResidentBytes, COLD_ENTRIES, PENDING_JOBS,
    REVEAL_PENDING_JOBS, SUBSCRIPTIONS,
};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek, Write};
#[cfg(unix)]
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
#[cfg(test)]
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub(super) enum Prepared {
    Queued,
    Reading,
    Ready(png_decode::Header),
    Failed(Refusal),
}
pub(super) struct SourceOwner {
    pub id: u64,
    generation: u64,
    pub(super) canvas: std::sync::atomic::AtomicBool,
    name: String,
    /// File stamp captured for `app:/` paths so overwrites or removals
    /// invalidate live and cold decoded bitmaps (#2960).
    app_stamp: Option<crate::picker::AppFileStamp>,
    assets: Weak<Assets>,
    prepared: Mutex<Prepared>,
    /// What its readers will ask for once its header is read: a worker that
    /// reads it asks at once, with no turn of the presentation thread.
    wants: Mutex<Vec<Want>>,
    /// A URL's download: the body a worker reads once it is settled.
    remote: Option<Arc<remote::Load>>,
    /// Its download failed in a way asking again may mend (`Failure::transient`):
    /// not before this (the server's `Retry-After`, if it gave one).
    transient: Mutex<Option<std::time::Instant>>,
    /// Why it failed, its image's `error` (no link's query: `remote::without_queries`).
    message: Mutex<Option<String>>,
    /// Packed `(Priority, rank)` (`image::order::pack`), updated as views scroll.
    order: AtomicU64,
    /// Live D6 reveal interests referencing this source (LLP 1145 D6).
    reveal_count: AtomicUsize,
    /// Whether this source's unread header occupies a reveal reserve slot.
    reveal_admitted: AtomicBool,
}
impl SourceOwner {
    pub(super) fn order(&self) -> u64 {
        self.order.load(Ordering::Relaxed)
    }
    pub(super) fn set_order(&self, order: u64) {
        if self.order.load(Ordering::Relaxed) != order {
            self.order.store(order, Ordering::Relaxed);
        }
        if let Some(load) = &self.remote {
            load.set_order(order);
        }
    }
    pub(super) fn min_order(&self, order: u64) {
        self.order.fetch_min(order, Ordering::Relaxed);
        if let Some(load) = &self.remote {
            load.min_order(order);
        }
    }
    pub(super) fn in_flight_remote(&self) -> bool {
        self.remote.as_ref().is_some_and(|load| !load.settled())
    }
    /// The file it reads, when it is one (not an update's bytes): a URL's
    /// is its spool file.
    pub(super) fn file(&self) -> Option<std::path::PathBuf> {
        if let Some(load) = &self.remote {
            return match load.outcome()? {
                Ok(body) => Some(body.path.clone()),
                Err(_) => None,
            };
        }
        self.assets.upgrade()?.animation_source(&self.name)
    }

    /// The asset name it was asked for.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// A URL's body this host cannot decode: let go of its spool file (the
    /// cache's hold too, so the URL is fetched again when next asked for),
    /// and say so once.
    /// One that came with a status that is not 2xx fails as that status,
    /// asked again as a bodiless one is.
    fn release(&self, refusal: Refusal, downloads: Option<&remote::Downloads>) {
        let (Some(load), Some(downloads)) = (&self.remote, downloads) else {
            return;
        };
        let status = load
            .outcome()
            .and_then(|outcome| outcome.ok()?.status.clone());
        let failure = status.unwrap_or_else(|| remote::Failure {
            refusal,
            message: format!("not an image this host decodes ({refusal:?})"),
            transient: false,
            after: None,
        });
        let message = failure.message.clone();
        let transient = failure
            .transient
            .then(|| failure.after.unwrap_or_else(std::time::Instant::now));
        if let Some(at) = failure.after {
            downloads.cool(&self.name, at, &message);
        }
        let Some(body) = load.release(failure) else {
            return;
        };
        *self.transient.lock().unwrap() = transient;
        downloads.forget(&self.name, &body);
        eprintln!(
            "exact: image {}: {message}",
            remote::without_query(&self.name)
        );
        *self.message.lock().unwrap() = Some(message);
    }
}
type DemandForHeader =
    dyn Fn(&Backend, png_decode::Header) -> Result<(exact_raster::Demand, bool), Refusal> + Send;

/// A reader's ask, made by a worker once the header is read.
pub(super) struct Want {
    /// The reader is still there; cleared as it goes.
    pub alive: Arc<AtomicBool>,
    /// Whether this reader is awaited by a D6 reveal barrier.
    pub reveal: bool,
    /// Its demand from the header, and whether it is a canvas's
    /// ([`Backend::request`]).
    pub demand: Box<DemandForHeader>,
    /// Optional reveal barrier outcome callback (submitted request + demand, or miss reason).
    pub on_outcome: Option<
        Box<
            dyn FnOnce(Result<(exact_raster::RequestId, exact_raster::Demand), &'static str>)
                + Send,
        >,
    >,
}
struct State {
    sources: BTreeMap<u64, Weak<SourceOwner>>,
    next_source: u64,
    next_generation: u64,
}
pub(super) struct Backend {
    pub session: RasterSession,
    pub(super) published: super::published::Files,
    /// Where a URL's body comes from.
    pub downloads: Option<Arc<remote::Downloads>>,
    /// This backend, for a download to wake its workers when it lands.
    me: Weak<Backend>,
    state: Mutex<State>,
    pub changed: Condvar,
    pub revision: Mutex<u64>,
    requests: Mutex<std::collections::BTreeSet<exact_raster::RequestId>>,
    budget_notice: Mutex<Option<(u64, u64, u64)>>,
    wake_read: Mutex<UnixStream>,
    wake_write: Mutex<UnixStream>,
    wake_pending: AtomicBool,
    /// SVG pictures with text, resolved on a worker and waiting for the
    /// paint thread ([`Backend::finish_pictures`]).
    pictures: Mutex<Vec<svg_picture::Pending>>,
    pictures_pending: AtomicBool,
    reveal_wait_active: AtomicBool,
    #[cfg(test)]
    pub hook: Mutex<Option<Arc<DecodeHook>>>,
}
#[cfg(test)]
type DecodeHook = dyn Fn(&str, &Arc<Bitmap>) + Send + Sync;
impl Backend {
    pub fn new() -> Arc<Self> {
        Self::for_workers(Workers::process())
    }
    fn for_workers(workers: &Workers) -> Arc<Self> {
        Self::with_downloads(workers, Some(remote::Downloads::process().clone()))
    }
    #[cfg(test)]
    pub(super) fn for_workers_local(workers: &Workers) -> Arc<Self> {
        Self::with_downloads(workers, None)
    }
    pub fn local() -> Arc<Self> {
        Self::with_downloads(Workers::process(), None)
    }
    fn with_downloads(workers: &Workers, downloads: Option<Arc<remote::Downloads>>) -> Arc<Self> {
        let (wake_read, wake_write) = UnixStream::pair().expect("raster wake pair");
        wake_read.set_nonblocking(true).unwrap();
        wake_write.set_nonblocking(true).unwrap();
        let backend = Arc::new_cyclic(|me| Self {
            session: workers.gate.session(),
            published: Default::default(),
            downloads,
            me: me.clone(),
            state: Mutex::new(State {
                sources: BTreeMap::new(),
                next_source: 1,
                next_generation: 1,
            }),
            changed: Condvar::new(),
            revision: Mutex::new(0),
            requests: Mutex::new(Default::default()),
            budget_notice: Mutex::new(None),
            wake_read: Mutex::new(wake_read),
            wake_write: Mutex::new(wake_write),
            wake_pending: AtomicBool::new(false),
            pictures: Mutex::new(Vec::new()),
            pictures_pending: AtomicBool::new(false),
            reveal_wait_active: AtomicBool::new(false),
            #[cfg(test)]
            hook: Mutex::new(None),
        });
        workers
            .backends
            .lock()
            .unwrap()
            .push(Arc::downgrade(&backend));
        backend
    }
    pub fn generation(&self) -> u64 {
        let mut state = self.state.lock().unwrap();
        let generation = state.next_generation;
        state.next_generation = generation
            .checked_add(1)
            .expect("raster generation exhausted");
        generation
    }
    /// `urgent`: a URL whose picture fills the screen, downloaded first
    /// (`Downloads::load`).
    pub fn source(
        self: &Arc<Self>,
        generation: u64,
        name: &str,
        assets: &Arc<Assets>,
        urgent: bool,
    ) -> Result<Arc<SourceOwner>, Refusal> {
        let order = if urgent {
            super::order::pack(
                exact_raster::Priority::Visible,
                super::order::RANK_FILLS_SCREEN,
            )
        } else {
            super::order::pack(exact_raster::Priority::Visible, 1)
        };
        self.source_ranked(generation, name, assets, urgent, order)
    }
    /// [`Backend::source`] with an initial packed viewport order
    /// (`image::order::pack`) for header inspection and remote downloads.
    pub(super) fn source_ranked(
        self: &Arc<Self>,
        generation: u64,
        name: &str,
        assets: &Arc<Assets>,
        urgent: bool,
        order: u64,
    ) -> Result<Arc<SourceOwner>, Refusal> {
        self.source_ranked_with_reveal(generation, name, assets, urgent, order, false)
    }
    pub(super) fn source_ranked_with_reveal(
        self: &Arc<Self>,
        generation: u64,
        name: &str,
        assets: &Arc<Assets>,
        urgent: bool,
        order: u64,
        reveal: bool,
    ) -> Result<Arc<SourceOwner>, Refusal> {
        Workers::process().start();
        let is_app_file = name.starts_with("app:/");
        let app_stamp = is_app_file.then(|| crate::picker::stamp(name)).flatten();
        // An `app:/` file that is not there fails here, unread. An `app:/` source
        // with no stamp therefore never holds a picture, and the file's readers
        // share it until the file arrives with a stamp.
        let missing_app_file = is_app_file && app_stamp.is_none();
        let mut state = self.state.lock().unwrap();
        let mut queued = false;
        let mut failed = false;
        let mut stale_id = None;
        state.sources.retain(|_, source| source.strong_count() > 0);
        // Keep upgraded owners until AFTER releasing the index lock: their
        // asset descriptor may have an arbitrary final destructor.
        let mut owners: Vec<_> = state.sources.values().filter_map(Weak::upgrade).collect();
        let existing = owners
            .iter()
            .position(|s| s.generation == generation && s.name == name)
            .and_then(|idx| {
                let source = &owners[idx];
                if source.app_stamp != app_stamp {
                    stale_id = Some(source.id);
                    state.sources.remove(&source.id);
                    owners.swap_remove(idx);
                    None
                } else {
                    Some(source.clone())
                }
            });
        let pending_in_class = |want_reveal: bool| {
            owners
                .iter()
                .filter(|s| {
                    s.reveal_admitted.load(Ordering::Acquire) == want_reveal
                        && !s.remote.as_ref().is_some_and(|load| !load.settled())
                        && matches!(
                            *s.prepared.lock().unwrap(),
                            Prepared::Queued | Prepared::Reading
                        )
                })
                .count()
        };
        let cap = if reveal {
            REVEAL_PENDING_JOBS
        } else {
            PENDING_JOBS
        };
        let result = if let Some(source) = existing {
            source.min_order(order);
            if reveal {
                source.reveal_count.fetch_add(1, Ordering::AcqRel);
                queued = matches!(
                    *source.prepared.lock().unwrap(),
                    Prepared::Queued | Prepared::Reading
                );
            }
            // Now one that fills the screen: its download, still waiting, goes first.
            if urgent {
                self.promote(&source);
            }
            Ok(source)
        } else if state.sources.len() >= SUBSCRIPTIONS + COLD_ENTRIES + 2
            // (A missing file's source waits on no worker.)
            || (!missing_app_file && pending_in_class(reveal) >= cap)
        {
            Err(Refusal::QueueFull)
        } else if let Some(next) = state.next_source.checked_add(1) {
            // A URL downloads now, off the workers; one reads its header
            // once it is settled (`prepare`).
            let remote = if exact_plan::has_http_scheme(name) {
                let me = self.me.clone();
                self.downloads
                    .as_ref()
                    .ok_or(Refusal::DecodeFailed)
                    .and_then(|downloads| {
                        downloads.load_ranked(name, urgent, order, move || {
                            if let Some(backend) = me.upgrade() {
                                backend.session.wake();
                            }
                        })
                    })
                    .map(Some)
            } else {
                Ok(None)
            };
            remote.map(|remote| {
                let prepared = if missing_app_file {
                    Prepared::Failed(Refusal::DecodeFailed)
                } else {
                    Prepared::Queued
                };
                let source = Arc::new(SourceOwner {
                    id: state.next_source,
                    generation,
                    name: name.to_owned(),
                    app_stamp,
                    assets: Arc::downgrade(assets),
                    canvas: Default::default(),
                    prepared: Mutex::new(prepared),
                    wants: Default::default(),
                    remote,
                    transient: Default::default(),
                    message: Default::default(),
                    order: AtomicU64::new(order),
                    reveal_count: AtomicUsize::new(usize::from(reveal)),
                    reveal_admitted: AtomicBool::new(reveal),
                });
                state.next_source = next;
                state.sources.insert(source.id, Arc::downgrade(&source));
                (queued, failed) = (!missing_app_file, missing_app_file);
                source
            })
        } else {
            Err(Refusal::Overflow)
        };
        drop(state);
        drop(owners);
        if let Some(id) = stale_id {
            self.session.forget_source(id, generation);
        }
        // Header work is outside the decode gate; announce it after insertion.
        if queued {
            self.session.wake();
        } else if failed {
            // No worker reads it: its readers get the wake a worker's failure sends.
            self.notify();
        }
        result
    }
    /// The file `name` was replaced: no ask reaches its source again, so
    /// neither do the pictures decoded from it.
    pub fn forget_source(&self, generation: u64, name: &str) {
        let mut state = self.state.lock().unwrap();
        let owners: Vec<_> = state.sources.values().filter_map(Weak::upgrade).collect();
        let mut forgotten = Vec::new();
        for source in &owners {
            if source.generation == generation && source.name == name {
                state.sources.remove(&source.id);
                forgotten.push(source.id);
            }
        }
        drop(state);
        for id in forgotten {
            self.session.forget_source(id, generation);
        }
    }

    fn owners(&self) -> Vec<Arc<SourceOwner>> {
        let mut state = self.state.lock().unwrap();
        state.sources.retain(|_, source| source.strong_count() > 0);
        state.sources.values().filter_map(Weak::upgrade).collect()
    }
    pub fn prepared(&self, id: u64) -> Option<Prepared> {
        let source = self
            .state
            .lock()
            .unwrap()
            .sources
            .get(&id)
            .and_then(Weak::upgrade)?;
        let prepared = *source.prepared.lock().unwrap();
        Some(prepared)
    }
    /// Whether source `id`'s download failed in a way asking again may mend:
    /// the earliest it may be asked again, if so.
    pub fn transient(&self, id: u64) -> Option<std::time::Instant> {
        let source = (self.state.lock().unwrap().sources.get(&id)).and_then(Weak::upgrade)?;
        let after = *source.transient.lock().unwrap();
        after
    }
    /// Why source `id` failed, as its image's `error` says it, if it said more
    /// than its refusal.
    pub fn message(&self, id: u64) -> Option<String> {
        let source = (self.state.lock().unwrap().sources.get(&id)).and_then(Weak::upgrade)?;
        let message = source.message.lock().unwrap().clone();
        message
    }
    /// `source`'s download, if it still waits for a thread, goes first: its
    /// picture now fills the screen ([`remote::Downloads::promote`]).
    pub fn promote(&self, source: &SourceOwner) {
        if let (Some(load), Some(downloads)) = (&source.remote, &self.downloads) {
            downloads.promote(load);
        }
    }
    /// Source `id`, failed, is found no more: the next ask for its name
    /// downloads it again (a picture still on screen, `image.rs`).
    pub fn evict(&self, id: u64) {
        self.state.lock().unwrap().sources.remove(&id);
    }
    pub fn retire(&self, generation: u64) {
        self.session.retire_generation(generation);
        // Weak identities survive while an old provider still owns its pixels.
        self.sources();
    }
    pub fn sources(&self) -> usize {
        let mut state = self.state.lock().unwrap();
        state.sources.retain(|_, source| source.strong_count() > 0);
        state.sources.len()
    }
    /// Ask for `demand`, served by a package's pixels for the file when they
    /// are cached, still match it, and are not much larger than asked for
    /// (as `covering` shares a decode). `canvas`: any size will do, since a
    /// canvas shrinks its ask only to fit a decode in the budget, and the
    /// picture is the canvas's alone (`RasterSession::request_held`): the
    /// canvas keeps what its draws name, and Apple's canvas frees the rest.
    pub fn request(
        &self,
        demand: exact_raster::Demand,
        canvas: bool,
    ) -> Result<exact_raster::RequestId, Refusal> {
        self.request_with_reveal(demand, canvas, false)
    }
    pub(super) fn request_with_reveal(
        &self,
        demand: exact_raster::Demand,
        canvas: bool,
        reveal: bool,
    ) -> Result<exact_raster::RequestId, Refusal> {
        Workers::process().start();
        let source =
            (self.state.lock().unwrap().sources.get(&demand.key.source)).and_then(Weak::upgrade);
        let area = |p: exact_raster::PixelSize| u64::from(p.width) * u64::from(p.height);
        let published = source
            .as_ref()
            .and_then(|s| super::published::current(&self.published, s.generation, &s.name))
            .filter(|p| canvas || area(p.key.pixels) <= area(demand.key.pixels) * 5 / 2);
        drop(source);
        let cached = published.and_then(|p| {
            self.session
                .request_cached(exact_raster::Demand {
                    view: demand.view,
                    priority: demand.priority,
                    rank: demand.rank,
                    ..p
                })
                .ok()
        });
        let id = match cached {
            Some(request) => request,
            None if canvas => self.session.request_held(demand)?,
            None => self.session.request_with_reveal(demand, reveal)?,
        };
        self.requests.lock().unwrap().insert(id);
        Ok(id)
    }
    pub(super) fn promote_reveal(&self, source: &SourceOwner, want: Option<Want>) -> bool {
        let prepared = source.prepared.lock().unwrap();
        if !matches!(*prepared, Prepared::Queued | Prepared::Reading) {
            return false;
        }
        source.reveal_count.fetch_add(1, Ordering::AcqRel);
        if let Some(want) = want {
            let mut wants = source.wants.lock().unwrap();
            wants
                .retain(|w| w.alive.load(Ordering::Acquire) && !Arc::ptr_eq(&w.alive, &want.alive));
            wants.push(want);
        }
        drop(prepared);
        self.session.wake();
        true
    }
    pub(super) fn set_reveal_wait_active(&self, active: bool) {
        self.reveal_wait_active.store(active, Ordering::Release);
    }
    pub(super) fn has_reveal_metadata(&self) -> bool {
        self.owners().into_iter().any(|s| {
            s.reveal_count.load(Ordering::Acquire) > 0
                && !s.remote.as_ref().is_some_and(|l| !l.settled())
                && matches!(*s.prepared.lock().unwrap(), Prepared::Queued)
        })
    }
    pub(super) fn detach_all_reveals(&self) -> Vec<u64> {
        self.reveal_wait_active.store(false, Ordering::Release);
        let mut ejected = Vec::new();
        let mut state = self.state.lock().unwrap();
        state.sources.retain(|_, s| s.strong_count() > 0);
        let owners: Vec<_> = state.sources.values().filter_map(Weak::upgrade).collect();
        let mut ordinary_pending = owners
            .iter()
            .filter(|s| {
                !s.reveal_admitted.load(Ordering::Acquire)
                    && !s.remote.as_ref().is_some_and(|l| !l.settled())
                    && matches!(
                        *s.prepared.lock().unwrap(),
                        Prepared::Queued | Prepared::Reading
                    )
            })
            .count();
        for source in &owners {
            if source.reveal_count.swap(0, Ordering::AcqRel) == 0 {
                continue;
            }
            if source.reveal_admitted.load(Ordering::Acquire)
                && matches!(*source.prepared.lock().unwrap(), Prepared::Queued)
            {
                if ordinary_pending < PENDING_JOBS {
                    source.reveal_admitted.store(false, Ordering::Release);
                    ordinary_pending += 1;
                } else {
                    state.sources.remove(&source.id);
                    ejected.push(source.id);
                }
            }
        }
        drop(state);
        drop(owners);
        ejected
    }
    /// Paint the SVG pictures waiting for the paint thread with `text`,
    /// completing their permits as a worker completes a raster's.
    pub fn finish_pictures(&self, text: &crate::text::Shared) {
        if !self.pictures_pending.load(Ordering::Acquire) {
            return;
        }
        let waiting = {
            let mut pictures = self.pictures.lock().unwrap();
            self.pictures_pending.store(false, Ordering::Release);
            std::mem::take(&mut *pictures)
        };
        if waiting.is_empty() {
            return;
        }
        for pending in waiting {
            svg_picture::finish(text, pending);
        }
        self.notify();
    }
    /// How many pictures wait for the paint thread.
    #[cfg(test)]
    pub fn pictures_waiting(&self) -> usize {
        self.pictures.lock().unwrap().len()
    }
    pub fn forget(&self, id: exact_raster::RequestId) {
        self.requests.lock().unwrap().remove(&id);
    }
    pub fn cancel(&self, id: exact_raster::RequestId) {
        self.forget(id);
        self.session.cancel(id);
    }
    #[cfg(unix)]
    pub fn wake_fd(&self) -> RawFd {
        self.wake_read.lock().unwrap().as_raw_fd()
    }
    pub fn drain_wake(&self) {
        if !self.wake_pending.load(Ordering::Acquire) {
            return;
        }
        self.wake_pending.swap(false, Ordering::AcqRel);
        let mut bytes = [0; 128];
        let mut input = self.wake_read.lock().unwrap();
        while input.read(&mut bytes).is_ok_and(|n| n > 0) {}
    }
    pub(super) fn notify(&self) {
        *self.revision.lock().unwrap() += 1;
        self.changed.notify_all();
        let mut out = self.wake_write.lock().unwrap();
        let _ = out.write(&[1]);
        self.wake_pending.store(true, Ordering::Release);
    }
    fn notify_budget_wait(&self) {
        let mut requests = self.requests.lock().unwrap();
        requests.retain(|id| self.session.status(*id).is_some());
        let id = requests.iter().find(|id| {
            self.session.status(**id) == Some(exact_raster::RequestStatus::WaitingBudget)
        });
        let stats = self.session.stats();
        let signature = id.map(|id| (id.get(), stats.resident_bytes, stats.reserved_bytes));
        let mut previous = self.budget_notice.lock().unwrap();
        if *previous != signature {
            *previous = signature;
            if signature.is_some() {
                self.notify();
            }
        }
    }
    #[cfg(test)]
    pub(super) fn prepare(&self) -> bool {
        self.prepare_with_reveal(false)
    }
    pub(super) fn prepare_with_reveal(&self, reveal_only: bool) -> bool {
        let mut owners = self.owners();
        owners.sort_by_cached_key(|source| {
            (
                source.reveal_count.load(Ordering::Acquire) == 0,
                source.order(),
                source.id,
            )
        });
        let source = owners.iter().find(|source| {
            if reveal_only && source.reveal_count.load(Ordering::Acquire) == 0 {
                return false;
            }
            if source.remote.as_ref().is_some_and(|load| !load.settled()) {
                return false;
            }
            let mut prepared = source.prepared.lock().unwrap();
            if !matches!(*prepared, Prepared::Queued) {
                return false;
            }
            *prepared = Prepared::Reading;
            true
        });
        let Some(source) = source else {
            return false;
        };
        let result = match source.remote.as_ref().and_then(|load| load.outcome()) {
            // The reason is the image's `error` and the log's, once for the
            // source; neither quotes a link's query (a CDN's signature).
            Some(Err(failure)) => {
                let message = remote::redacted(&failure.message, &source.name);
                eprintln!(
                    "exact: image {}: {message}",
                    remote::without_query(&source.name)
                );
                *source.message.lock().unwrap() = Some(message);
                *source.transient.lock().unwrap() = failure
                    .transient
                    .then(|| failure.after.unwrap_or_else(std::time::Instant::now));
                Err(failure.refusal)
            }
            _ => open(source)
                .and_then(|(mut input, bytes)| png_decode::inspect(&mut input, bytes))
                .inspect_err(|e| source.release(*e, self.downloads.as_deref())),
        };
        // Taken under the same lock a reader registers under: none is missed.
        let wants = {
            let mut prepared = source.prepared.lock().unwrap();
            *prepared = match result {
                Ok(header) => Prepared::Ready(header),
                Err(e) => Prepared::Failed(e),
            };
            std::mem::take(&mut *source.wants.lock().unwrap())
        };
        let had_reveal =
            source.reveal_count.load(Ordering::Acquire) > 0 || wants.iter().any(|w| w.reveal);
        match result {
            Ok(header) => self.ask_wants(wants, header),
            Err(_) => {
                for want in wants {
                    if let Some(cb) = want.on_outcome {
                        cb(Err("header failed"));
                    }
                }
            }
        }
        if had_reveal {
            self.session.notify_session();
        }
        self.notify();
        true
    }
    /// Ask for what readers registered (`want`), as each would on its next
    /// turn. A reader that left meanwhile cancels what was asked.
    fn ask_wants(&self, wants: Vec<Want>, header: png_decode::Header) {
        for want in wants {
            if !want.alive.load(Ordering::Acquire) {
                continue;
            }
            if want.reveal {
                let why = if header.is_svg() {
                    Some("svg")
                } else if header.animated {
                    Some("animated")
                } else if header.metadata.encoded_bytes > exact_raster::REVEAL_MAX_ENCODED_BYTES {
                    Some("over 512 KiB")
                } else if u64::from(header.metadata.natural.width)
                    * u64::from(header.metadata.natural.height)
                    > exact_raster::REVEAL_MAX_SOURCE_PIXELS
                {
                    Some("over 1 megapixel")
                } else {
                    None
                };
                if let Some(reason) = why {
                    if let Some(cb) = want.on_outcome {
                        cb(Err(reason));
                    }
                    continue;
                }
            }
            let (demand, canvas) = match (want.demand)(self, header) {
                Ok(v) => v,
                Err(_) => {
                    if let Some(cb) = want.on_outcome {
                        cb(Err("budget"));
                    }
                    continue;
                }
            };
            if want.reveal
                && u64::from(demand.key.pixels.width) * u64::from(demand.key.pixels.height)
                    > exact_raster::REVEAL_MAX_OUTPUT_PIXELS
            {
                if let Some(cb) = want.on_outcome {
                    cb(Err("over 2 megapixels"));
                }
                continue;
            }
            let id = match self.request_with_reveal(demand, canvas, want.reveal) {
                Ok(id) => id,
                Err(_) => {
                    if let Some(cb) = want.on_outcome {
                        cb(Err("core refused"));
                    }
                    continue;
                }
            };
            // Gone after the check: its retirement may have preceded the ask.
            if !want.alive.load(Ordering::Acquire) {
                self.cancel(id);
            } else if let Some(cb) = want.on_outcome {
                cb(Ok((id, demand)));
            }
        }
    }
    /// What a reader of `source` will ask for once its header is read, while
    /// `alive` holds (LLP 1178 D3: the decode starts at the header, not at
    /// the reader's next turn). Asked again by the reader, it is the same
    /// request.
    /// Whether it was registered: not once the header has been read.
    pub(super) fn want(&self, source: &SourceOwner, want: Want) -> bool {
        let prepared = source.prepared.lock().unwrap();
        if !matches!(*prepared, Prepared::Queued | Prepared::Reading) {
            return false;
        }
        let mut wants = source.wants.lock().unwrap();
        wants.retain(|w| w.alive.load(Ordering::Acquire) && !Arc::ptr_eq(&w.alive, &want.alive));
        wants.push(want);
        true
    }
    /// The cached pixels a package published for `name`, while its file is
    /// the one written ([`super::published::current`]).
    pub(super) fn published(&self, generation: u64, name: &str) -> Option<exact_raster::Demand> {
        super::published::current(&self.published, generation, name)
    }
    fn decode(&self, permit: DecodePermit) {
        let key = permit.key();
        #[cfg(target_os = "macos")]
        let _trace =
            exact_ink::device::apple::Trace::with_value(c"image decode", key.source as f64);
        let source = self
            .state
            .lock()
            .unwrap()
            .sources
            .get(&key.source)
            .and_then(Weak::upgrade);
        let mut later = None;
        let decoded_source = source.clone();
        let result = source.ok_or(Refusal::Stale).and_then(|source| {
            if source.generation != key.generation || permit.is_cancelled() {
                return Err(Refusal::Stale);
            }
            let Prepared::Ready(header) = *source.prepared.lock().unwrap() else {
                return Err(Refusal::Stale);
            };
            let plan = png_decode::DecodePlan::of_key(header, &key)?;
            if plan.cost != permit.cost() || header.metadata != permit.metadata() {
                return Err(Refusal::ConflictingMetadata);
            }
            let (mut input, bytes) = open(&source)?;
            if bytes != header.metadata.encoded_bytes {
                return Err(Refusal::ConflictingMetadata);
            }
            if header.is_svg() {
                // The parse and the scene precede the charge: the picture is
                // allocated by the painter, after it (as `charge` precedes
                // a raster's output).
                let scale = svg_picture::scale_from_crop(key.crop);
                let mut text = Vec::with_capacity(bytes as usize);
                input
                    .read_to_end(&mut text)
                    .map_err(|_| Refusal::DecodeFailed)?;
                let decoded = svg_picture::decode(&source.name, &text, &plan, scale, || {
                    permit.is_cancelled()
                })?;
                return match decoded {
                    svg_picture::Decoded::Pixels(pixels) => {
                        let charge = permit.allocation_charge();
                        Ok(Arc::new(Bitmap::from_source(
                            pixels.into(),
                            plan.natural(),
                            plan.crop,
                            charge,
                            source.clone(),
                        )))
                    }
                    svg_picture::Decoded::Later(scene, fonts) => {
                        later = Some((scene, fonts, scale, plan, source.clone()));
                        Err(Refusal::Paused)
                    }
                };
            }
            // This charge precedes the decoder and output allocations. On an
            // error decode_rows destroys both before the permit can retire.
            let charge = permit.allocation_charge();
            let pixels = super::jpeg_decode::decode_pixels(input, &plan, key.variant, || {
                permit.is_cancelled()
            })?;
            let bitmap = Arc::new(Bitmap::from_source(
                pixels,
                plan.natural(),
                plan.crop,
                charge,
                source.clone(),
            ));
            #[cfg(test)]
            {
                let hook = self.hook.lock().unwrap().clone();
                if let Some(hook) = hook {
                    hook(&source.name, &bitmap);
                }
            }
            Ok(bitmap)
        });
        match result {
            Ok(bitmap) => {
                let bytes = bitmap.bytes();
                let _ = permit.complete(
                    bitmap,
                    ResidentBytes {
                        output: bytes,
                        copy: 0,
                    },
                );
            }
            Err(Refusal::Paused) if later.is_some() => {
                // A picture with text waits for the paint thread, its permit
                // with it (LLP 1011.001 D3).
                let (scene, fonts, scale, plan, source) = later.unwrap();
                {
                    let mut pictures = self.pictures.lock().unwrap();
                    pictures.push(svg_picture::Pending {
                        permit,
                        scene,
                        fonts,
                        css: svg_picture::css_size(plan.pixels, scale),
                        scale,
                        natural: plan.natural(),
                        source,
                    });
                    self.pictures_pending.store(true, Ordering::Release);
                }
            }
            Err(e) => {
                if e == Refusal::DecodeFailed {
                    if let Some(source) = &decoded_source {
                        source.release(e, self.downloads.as_deref());
                    }
                }
                permit.fail()
            }
        }
        self.notify();
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        self.session.shutdown();
    }
}

enum Input {
    File(std::fs::File),
    Bytes(Cursor<Arc<[u8]>>),
}
impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(file) => file.read(buf),
            Self::Bytes(cursor) => cursor.read(buf),
        }
    }
}
impl Seek for Input {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::File(file) => file.seek(pos),
            Self::Bytes(cursor) => cursor.seek(pos),
        }
    }
}
impl super::jpeg_decode::InspectInput for Input {
    #[cfg(any(target_os = "android", test))]
    fn backing(&self) -> Option<super::jpeg_decode::InspectBacking<'_>> {
        match self {
            Self::File(file) => file.backing(),
            Self::Bytes(cursor) => cursor.backing(),
        }
    }
}
fn open(source: &SourceOwner) -> Result<(Input, u64), Refusal> {
    if let Some(load) = &source.remote {
        let Some(Ok(body)) = load.outcome() else {
            return Err(Refusal::DecodeFailed);
        };
        let file = crate::file::open_regular(&body.path).map_err(|_| Refusal::DecodeFailed)?;
        if file.metadata().map_err(|_| Refusal::DecodeFailed)?.len() != body.len {
            return Err(Refusal::DecodeFailed);
        }
        return Ok((Input::File(file), body.len));
    }
    let assets = source.assets.upgrade().ok_or(Refusal::Stale)?;
    match assets
        .image_input(&source.name)
        .ok_or(Refusal::DecodeFailed)?
    {
        ImageInput::Bytes(bytes) => {
            let len = bytes.len() as u64;
            if len > exact_raster::MAX_ENCODED_BYTES {
                return Err(Refusal::EncodedLimit);
            }
            Ok((Input::Bytes(Cursor::new(bytes)), len))
        }
        ImageInput::Path(path) => {
            bounded(crate::file::open_regular(&path).map_err(|_| Refusal::DecodeFailed)?)
        }
        ImageInput::File(file) => bounded(file),
        #[cfg(target_os = "android")]
        ImageInput::TooLarge => Err(Refusal::EncodedLimit),
    }
}

/// A source's regular file, refused past the encoded bound.
fn bounded(file: std::fs::File) -> Result<(Input, u64), Refusal> {
    let metadata = file.metadata().map_err(|_| Refusal::DecodeFailed)?;
    if !metadata.is_file() {
        return Err(Refusal::DecodeFailed);
    }
    if metadata.len() > exact_raster::MAX_ENCODED_BYTES {
        return Err(Refusal::EncodedLimit);
    }
    Ok((Input::File(file), metadata.len()))
}

pub(super) struct Workers {
    gate: Gate,
    backends: Mutex<Vec<Weak<Backend>>>,
    cursor: Mutex<usize>,
}
impl Workers {
    #[cfg(test)]
    pub(super) fn isolated(gate: Gate) -> Self {
        Self {
            gate,
            backends: Mutex::new(Vec::new()),
            cursor: Mutex::new(0),
        }
    }
    fn worker_count() -> usize {
        exact_raster::default_running_decodes()
    }
    fn process() -> &'static Arc<Self> {
        static WORKERS: OnceLock<Arc<Workers>> = OnceLock::new();
        WORKERS.get_or_init(|| {
            Arc::new(Self {
                gate: Gate::process(),
                backends: Mutex::new(Vec::new()),
                cursor: Mutex::new(0),
            })
        })
    }
    /// Start the process's decoders, once: at the first picture source or
    /// request, so an app that shows no picture carries no decoder.
    fn start(self: &Arc<Self>) {
        static STARTED: std::sync::Once = std::sync::Once::new();
        STARTED.call_once(|| {
            let count = Self::worker_count();
            self.gate.set_running_limit(count);
            for n in 0..count {
                let owner = self.clone();
                std::thread::Builder::new()
                    .name(format!("exact-png-{n}"))
                    .spawn(move || {
                        #[cfg(target_os = "android")]
                        crate::android::background_priority();
                        #[cfg(windows)]
                        let _wic = super::jpeg_decode::Worker::enter();
                        owner.run()
                    })
                    .expect("PNG worker");
            }
        });
    }
    fn sessions(&self) -> Vec<Arc<Backend>> {
        let mut backends = self.backends.lock().unwrap();
        backends.retain(|weak| weak.strong_count() > 0);
        backends.iter().filter_map(Weak::upgrade).collect()
    }
    fn complete(&self, permit: DecodePermit) {
        if let Some(backend) = self
            .sessions()
            .into_iter()
            .find(|b| b.session.id() == permit.session_id())
        {
            backend.decode(permit);
        } else {
            permit.fail();
        }
    }
    fn run(&self) {
        let mut metadata_turn = false;
        loop {
            self.turn(&mut metadata_turn, || {});
        }
    }
    // A single production scheduling turn. The callback is a deterministic test
    // seam for work arriving after the empty metadata scan and before waiting.
    fn turn(&self, metadata_turn: &mut bool, before_wait: impl FnOnce()) {
        // Include work announced during either scan in the eventual wait.
        let observed = self.gate.wake_sequence();
        // Reveal decodes and header reads go ahead of all ordinary queued work
        // across every session in the process (LLP 1145 D6).
        let backends = self.sessions();
        let any_reveal = self.gate.has_reveal_work()
            || backends
                .iter()
                .any(|b| b.reveal_wait_active.load(Ordering::Acquire) || b.has_reveal_metadata());
        if any_reveal {
            let start = {
                let mut at = self.cursor.lock().unwrap();
                *at = at.wrapping_add(1);
                *at
            };
            if *metadata_turn {
                *metadata_turn = false;
                if !backends.is_empty()
                    && (0..backends.len())
                        .any(|i| backends[(start + i) % backends.len()].prepare_with_reveal(true))
                {
                    return;
                }
            }
            if let Some(permit) = self.gate.next_decode() {
                *metadata_turn = true;
                self.complete(permit);
                return;
            }
            if !backends.is_empty()
                && (0..backends.len())
                    .any(|i| backends[(start + i) % backends.len()].prepare_with_reveal(true))
            {
                return;
            }
        }
        // One metadata turn between decode turns, even under continuous
        // known-source pressure. A busy metadata queue also cannot starve decode.
        if !*metadata_turn {
            *metadata_turn = true;
            if let Some(permit) = self.gate.next_decode() {
                self.complete(permit);
                return;
            }
        }
        *metadata_turn = false;
        for backend in &backends {
            backend.notify_budget_wait();
        }
        let start = {
            let mut at = self.cursor.lock().unwrap();
            *at = at.wrapping_add(1);
            *at
        };
        if !backends.is_empty()
            && (0..backends.len())
                .any(|i| backends[(start + i) % backends.len()].prepare_with_reveal(false))
        {
            return;
        }
        drop(backends);
        before_wait();
        // Requests, cancellation, freed budget and source metadata all notify
        // this gate. An idle decoder needs no periodic wake.
        if let Some(permit) = self.gate.wait_work_since(observed, None) {
            *metadata_turn = true;
            self.complete(permit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_live_source_cap_refuses_atomically_and_dead_indices_are_reclaimed() {
        let backend = Backend::new();
        let assets = Arc::new(Assets::embedded(Default::default()));
        let generation = backend.generation();
        let cap = SUBSCRIPTIONS + COLD_ENTRIES + 2;
        let mut owners = Vec::new();
        for n in 0..cap {
            let owner = backend
                .source(generation, &n.to_string(), &assets, false)
                .unwrap();
            *owner.prepared.lock().unwrap() = Prepared::Failed(Refusal::DecodeFailed);
            owners.push(owner);
        }
        let next = backend.state.lock().unwrap().next_source;
        assert!(matches!(
            backend.source(generation, "overflow", &assets, false),
            Err(Refusal::QueueFull)
        ));
        assert_eq!(backend.sources(), cap);
        assert_eq!(backend.state.lock().unwrap().next_source, next);
        drop(owners.pop());
        // A metadata scan can briefly own the dropped source. Let it finish.
        let start = std::time::Instant::now();
        while backend.sources() == cap {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "hang, not a budget"
            );
            std::thread::yield_now();
        }
        let replacement = backend
            .source(generation, "replacement", &assets, false)
            .unwrap();
        assert_eq!(replacement.id, next);
        assert_eq!(backend.sources(), cap);
    }

    #[test]
    fn app_file_overwrite_removal_and_recreation_invalidate_cached_source() {
        // `set_roots` moves the process's `app:/` directories.
        if !crate::own_process() {
            return;
        }
        let base =
            std::env::temp_dir().join(format!("exact-painted-app-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("data");
        let cache = base.join("cache");
        let tmp = base.join("tmp");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();
        crate::picker::set_roots(data, cache.clone(), tmp);

        // No worker reads this backend's sources: one that has failed failed at its ask.
        let workers = Workers::isolated(Gate::with_limits(1, exact_raster::DELIVERY_CELLS));
        let backend = Backend::for_workers_local(&workers);
        let assets = Arc::new(Assets::embedded(Default::default()));
        let generation = backend.generation();
        let path = "app:/cache/avatar.png";
        let disk = cache.join("avatar.png");
        let staging = cache.join("avatar.png.next");

        // A missing file fails at its ask and wakes its readers, who share the
        // failure until the file appears.
        let revision = *backend.revision.lock().unwrap();
        let missing = backend.source(generation, path, &assets, false).unwrap();
        assert!(matches!(
            backend.prepared(missing.id),
            Some(Prepared::Failed(Refusal::DecodeFailed))
        ));
        assert_eq!(*backend.revision.lock().unwrap(), revision + 1);
        let shared = backend.source(generation, path, &assets, false).unwrap();
        assert_eq!(shared.id, missing.id);
        std::fs::write(&disk, b"aaaa").unwrap();
        let first = backend.source(generation, path, &assets, false).unwrap();
        assert_ne!(first.id, missing.id);

        // Unchanged file reuses the cached source id.
        let same = backend.source(generation, path, &assets, false).unwrap();
        assert_eq!(same.id, first.id);

        // Same-size atomic replace (new inode) invalidates even within the same clock tick.
        std::fs::write(&staging, b"bbbb").unwrap();
        std::fs::rename(&staging, &disk).unwrap();
        let replaced = backend.source(generation, path, &assets, false).unwrap();
        assert_ne!(replaced.id, first.id);

        // Removal invalidates so deleted files never serve stale cached pixels.
        std::fs::remove_file(&disk).unwrap();
        let removed = backend.source(generation, path, &assets, false).unwrap();
        assert_ne!(removed.id, replaced.id);
        let gone = backend.source(generation, path, &assets, false).unwrap();
        assert_eq!(gone.id, removed.id);

        drop((missing, shared, first, same, replaced, removed, gone));
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
#[path = "workers/fairness_tests.rs"]
mod fairness_tests;
