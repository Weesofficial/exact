//! The C ABI, with no `unsafe` on this side.
//!
//! @ref LLP 1008 §4; `host/apple/include/exact.h` (the header)
//!
//! The host owns the buffers: `exact_in(len)` resizes input and returns its
//! address; each call returns the output length, read via `exact_out()`.
//! Measurement, line boxes and the font catalog call host functions ([`crate::measure`]).
//!
//! Session exports take a runtime handle (LLP 1031 D2): `exact_create` returns
//! a never-reused `u32` from the thread-local [`Registry`], never a pointer.
//! Invalid/destroyed handles are refused; `exact_destroy` frees the session.
//! Calls stay on their runtime's creating thread: ExactKit's owner thread on Apple (LLP 1072 T1).
//! Re-entrant calls return `busy` instead of trapping. [`host!`] exports one app's source and baked plan;
//! each process links one app archive because the C names are fixed.
mod control_text;
mod navigation;
mod share;
use crate::host::{Host, PlanBytes};
use crate::measure::{install_fonts, CallbackMeasurer, FontsFn, MeasureFn};
use exact_kernel::{MonospaceMeasurer, TextMeasurer};
use exact_runner::{
    DataSource, Event, FailureKind, Outcome, SurfaceOutcome, SurfaceRequest, MAX_HOST_WORK_BYTES,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
mod hooks;
pub use hooks::Hooks;
/// The buffers and the host behind the exports.
pub struct Bridge<D: DataSource> {
    document_owner: u64,
    host: Option<Host<D>>,
    region: Option<crate::content_region::ContentRegionRegistration>,
    prepared: Option<PreparedHost<D>>,
    painted: bool,
    executor: Option<Box<dyn crate::executor::Io>>,
    refusal_turn: bool,
    fonts: Option<FontsFn>,
    control_text: Option<crate::control_text::ControlTextFn>,
    field_chrome: Option<crate::control_text::FieldChromeFn>,
    button_measure: Option<crate::control_text::ButtonMeasureFn>,
    measure_revision: Option<Rc<std::cell::Cell<u64>>>,
    fonts_ctx: *mut c_void,
    inline_geometry: Option<Rc<dyn exact_runner::geometry::InlineGeometry>>,
    /// The archive's `compat.json` (LLP 1030 D3a), from the `host!`
    /// invocation: what the runner's `delivery` resource says about this
    /// binary's cohort, its update store, and its executors.
    compat: Option<&'static str>,
    delivery: Option<&'static crate::delivery::Hooks>,
    /// What every boot links (LLP 1047.001 D3): the entry's, from `host!`;
    /// everything for a bridge a test makes.
    links: crate::link::Links<D>,
    /// Requests whose continuation a source held at dispatch (LLP 1027.002
    /// D3): released after a later commit, by token.
    parked: std::collections::BTreeMap<u64, exact_runner::RequestOut>,
    /// The session's wake, which an archive with no executor calls itself.
    wake: Option<(crate::executor::WakeFn, *mut c_void)>,
    launch: Option<String>,
    /// Whether motion an author's commit begins waits for the first presented
    /// frame (LLP 1003.001 D7): every host booted here takes it.
    start_on_frame: bool,
    /// The session's app module (LLP 1067.000 Q6): installed into each
    /// activated source's native slot, so it outlives activations.
    app_module: Option<exact_runner::NativeHandler>,
    app_call: Option<exact_runner::NativeCall>,
    binding_observer: Option<exact_runner::Announce>,
    binding_target: Option<(usize, usize)>,
    /// The extensions the app's module binds (`bind_extensions`), as given.
    bound: Option<String>,
    /// The pan contact's velocity samples (LLP 1057 §10.6; `crate::pan_velocity`).
    pub(crate) pan: crate::pan_velocity::PanVelocity,
    /// Canvas draws in a turn of their own (LLP 1072 §8.5), in each host booted.
    canvas_deferred: bool,
    /// The display preferences last told (`set_preferences`), kept across
    /// boots: a runner booted later lays out its first frame with them, not
    /// with a mouse's defaults and then again.
    preferences: exact_runner::Preferences,
    launch_layout: crate::host::LaunchLayout,
    /// The date and place last told before a boot (`set_launch_time`,
    /// `set_launch_place`): a runner booted later reads them from its first settle.
    launch_facts: exact_runner::time::Launch,
    restore_window: Vec<(String, Vec<u8>)>,
    /// A share claimed before the boot, and whether its files move from an inbox (`share_land`).
    cold_share: Option<(exact_runner::share_in::Claimed, bool)>,
    /// The host's live clock while it owns time, kept for every boot (`set_live_clock`)
    live_clock: Option<LiveClockFn>,
    wait_kinds: u8,
    native_timers: bool,
    /// Whether retiring list rows are rebound to new items, for every boot (`set_row_reuse`).
    row_reuse: bool,
    input: Vec<u8>,
    output: Vec<u8>,
}

fn not_booted() -> String {
    "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"not booted\"}".to_string()
}

impl<D: DataSource> Bridge<D> {
    /// Empty, linking every capability (a test's, a tool's); `boot` fills it.
    pub const fn new() -> Bridge<D> {
        Bridge::with_links(crate::link::Links::ALL)
    }

    /// Empty, linking what `links` names (the entry's, LLP 1047.001 D3).
    pub const fn with_links(links: crate::link::Links<D>) -> Bridge<D> {
        Bridge {
            document_owner: 0,
            links,
            host: None,
            region: None,
            prepared: None,
            painted: false,
            executor: None,
            refusal_turn: false,
            fonts: None,
            control_text: None,
            field_chrome: None,
            button_measure: None,
            measure_revision: None,
            fonts_ctx: std::ptr::null_mut(),
            inline_geometry: None,
            compat: None,
            delivery: None,
            parked: std::collections::BTreeMap::new(),
            wake: None,
            launch: None,
            start_on_frame: false,
            app_module: None,
            app_call: None,
            binding_observer: None,
            binding_target: None,
            bound: None,
            pan: crate::pan_velocity::PanVelocity::new(),
            canvas_deferred: false,
            preferences: exact_runner::Preferences::NONE,
            launch_layout: crate::host::LaunchLayout::NONE,
            launch_facts: exact_runner::time::Launch::NONE,
            restore_window: Vec::new(),
            cold_share: None,
            live_clock: None,
            wait_kinds: 0,
            native_timers: false,
            row_reuse: false,
            input: Vec::new(),
            output: Vec::new(),
        }
    }

    /// Canonical location from the input URL, in the output buffer. @ref LLP 1038 D8
    pub fn location_of(&mut self, len: usize) -> u32 {
        let href = String::from_utf8_lossy(&self.input[..len.min(self.input.len())]);
        self.emit(exact_route::location_of(&href))
    }

    /// A matching declared protocol template, or no location for another scheme.
    pub fn protocol_location_of(&mut self, len: usize) -> u32 {
        let input = String::from_utf8_lossy(&self.input[..len.min(self.input.len())]);
        let mut fields = input.splitn(3, '\0');
        let (Some(href), Some(protocol), Some(template)) =
            (fields.next(), fields.next(), fields.next())
        else {
            return 0;
        };
        exact_route::protocol_location_of(href, protocol, template)
            .map_or(0, |location| self.emit(location))
    }

    /// A pre-boot location; a live session receives dispatch kind 14 or 72 instead.
    /// A leading NUL marks an internal launch (`start_url`, named window); any
    /// other pre-boot location is an external entry (LLP 1038 D8).
    pub fn set_launch_location(&mut self, len: usize) {
        if self.host.is_none() && self.launch.is_none() {
            let raw = String::from_utf8_lossy(&self.input[..len.min(self.input.len())]);
            let (loc, external) = match raw.strip_prefix('\0') {
                Some(s) => (s.to_owned(), false),
                None => (raw.into_owned(), true),
            };
            self.launch = Some(loc);
            self.launch_facts.external_launch = external;
        }
    }

    /// Explicit authored region, used by every subsequent fresh/candidate boot.
    pub fn set_content_region(
        &mut self,
        region: Option<crate::content_region::ContentRegionRegistration>,
    ) {
        self.region = region;
    }

    /// Resize the input buffer and return its address.
    pub fn input(&mut self, len: usize) -> *mut u8 {
        self.input.clear();
        self.input.resize(len, 0);
        self.input.as_mut_ptr()
    }

    /// Write `bytes` into the input buffer (what the app does through the
    /// address `input` returned); the length written.
    pub fn input_write(&mut self, bytes: &[u8]) -> usize {
        self.input.clear();
        self.input.extend_from_slice(bytes);
        self.input.len()
    }

    /// The output buffer's address.
    pub fn output(&self) -> *const u8 {
        self.output.as_ptr()
    }

    /// The output buffer's first `len` bytes.
    pub fn output_bytes(&self, len: usize) -> &[u8] {
        &self.output[..len.min(self.output.len())]
    }

    /// This binary's `compat.json` (LLP 1030 D3a), for the delivery facts
    /// every subsequent boot hands the runner before its first frame. The
    /// `host!` macro passes the app's `COMPAT` const; nothing crosses the C ABI for it.
    pub fn set_compat(&mut self, json: &'static str) {
        self.compat = Some(json);
    }

    /// Select the linked delivery adapter, or none for a binary-only app.
    pub fn set_delivery(&mut self, hooks: Option<&'static crate::delivery::Hooks>) {
        self.delivery = hooks;
    }

    /// Refuse an analysis bake before constructing app data or invoking hooks.
    /// The exported entrypoints call this before evaluating their app arguments;
    /// direct Bridge calls repeat it before bindings or selection are consulted.
    pub fn refuse_analysis(&mut self) -> Option<u32> {
        let why = exact_runner::delivery::refuse_analysis(self.compat?).err()?;
        Some(self.refuse_preparation(why))
    }

    fn refusal(&self, reason: &str) -> String {
        self.host.as_ref().map_or_else(
            || crate::batch::Batch::new().finish(None, false, 0., Some(reason)),
            |host| host.refused(Some(reason.into())),
        )
    }

    fn refuse(&mut self, reason: &str) -> u32 {
        self.emit(self.refusal(reason))
    }

    fn emit(&mut self, mut s: String) -> u32 {
        self.emit_work(&mut s);
        self.output = s.into_bytes();
        self.output.len() as u32
    }

    fn emit_wrapped(&mut self, mut reply: crate::batch::WrappedBatch) -> u32 {
        self.emit_work(&mut reply.batch);
        self.output = reply.finish().into_bytes();
        self.output.len() as u32
    }

    fn emit_work(&mut self, s: &mut String) {
        // Inspection replies have no batch to carry presenter work. Leave it
        // on the runner for the next call that returns one (LLP 1008 §4).
        if !s.starts_with("{\"ops\":[") {
            return;
        }
        // Whatever the last call asked the host to run goes to the executor
        // with the batch (LLP 1016 D2); the presenter never sees a request.
        // A continuation is dispatched here, on this thread, after the
        // commit that handed it out (LLP 1027.002 D3); one a source holds
        // is parked and released after a later commit.
        let Bridge {
            host,
            executor,
            parked,
            wake,
            links,
            ..
        } = self;
        // A widget's entry starts its own executor when the archive links
        // I/O (`entry_timeline`): only an archive without I/O refuses.
        if let (Some(h), None) = (host.as_mut(), links.io) {
            Self::emit_without_io(h, *wake, s);
        }
        if let (Some(h), Some(x)) = (host.as_mut(), executor.as_deref()) {
            if !h.runner_mut().intersect_due().is_empty() {
                x.notify();
            }
            // An app's aborted fetches first (any method), then what the runner let go.
            x.cancel(&h.runner_mut().take_explicit_aborts());
            x.forget(&|ticket| h.runner().holds(ticket), h.runner().page().frozen);
            // Of the uploads it let go, which had begun to go out (LLP 1016.000 D10).
            let started = x.let_go_started(&|ticket| h.runner().holds(ticket));
            h.runner_mut().uploads_started(&started);
            if !h.has_ordered_request_refusals() {
                for (ticket, reason) in x.resume_ordered() {
                    h.refuse_request(ticket, reason, true);
                    x.notify();
                }
            }
            let mut presenter = crate::batch::Batch::new();
            Self::auth_forgotten(h, &mut presenter);
            for r in h.take_requests() {
                // A deadline the auth and surface paths can't keep, or a long poll on work that is no HTTP
                // request (LLP 1016.000 D8): the executor refuses it, fencing ordered work.
                if r.request
                    .timeout_refusal()
                    .or(r.request.long_poll_refusal())
                    .is_some()
                {
                    Self::run_dispatch(h, x, parked, r, exact_runner::Dispatch::Missing);
                    continue;
                }
                if Self::presenter_work(h, &mut presenter, &r) {
                    continue;
                }
                if Self::host_request_arm(h, x, &mut presenter, &r) {
                    continue;
                }
                let dispatch = match r.request.continuation {
                    Some(token) => h.dispatch_work(token),
                    None if r.request.is_native() => h.native_work(&r.request),
                    // @ref LLP 1103 D1 — a driver fault fails it before transport.
                    None => (h.runner_mut().fault_dispatch(&r))
                        .unwrap_or(exact_runner::Dispatch::Missing),
                };
                Self::run_dispatch(h, x, parked, r, dispatch);
            }
            for (token, dispatch) in h.release_work() {
                if let Some(r) = parked.remove(&token) {
                    Self::run_dispatch(h, x, parked, r, dispatch);
                }
            }
            // A request the runner let go (newer arguments, a refresh, a
            // target answered now) is never released; one it keeps for its
            // effects is.
            parked.retain(|_, r| h.runner().holds(r.ticket));
            // An abort made in this batch's turns, or a request the host
            // refused at once (a capture with canvases unlinked), is answered
            // at the next pump: wake it.
            if h.runner_mut().collected_aborts() || h.has_request_refusals(x.ordered_idle()) {
                x.notify();
            }
            presenter.presences(h.runner_mut().take_presence_asks_json());
            h.runner_mut().publish_sockets(|batch| x.socket(batch)); // LLP 1016.000 D7
            presenter.prepend_to(s);
        }
    }

    fn run_dispatch(
        h: &mut Host<D>,
        x: &dyn crate::executor::Io,
        parked: &mut std::collections::BTreeMap<u64, exact_runner::RequestOut>,
        r: exact_runner::RequestOut,
        dispatch: exact_runner::Dispatch,
    ) {
        let ticket = r.ticket;
        let ordered = r.request.is_ordered();
        let result = match dispatch {
            exact_runner::Dispatch::Run(work) => x.run(r, Some(work)),
            exact_runner::Dispatch::Held => {
                if let Some(token) = r.request.continuation {
                    parked.insert(token, r);
                }
                Ok(())
            }
            // A re-ask: settled in its ordered place, no work (LLP 1041 §8.4).
            exact_runner::Dispatch::Again => x.again(&r),
            exact_runner::Dispatch::Host(_) | exact_runner::Dispatch::Missing => x.run(r, None),
        };
        if let Err(reason) = result {
            h.refuse_request(ticket, reason, ordered);
            x.notify();
        }
    }

    /// Whether the current runner still owns a presenter-work ticket.
    pub fn request_active(&self, ticket: u64) -> bool {
        self.host.as_ref().is_some_and(|host| {
            host.runner()
                .pending()
                .iter()
                .any(|(_, held)| *held == ticket)
        })
    }

    /// The presenter owns this capture's pixels, before asynchronous encoding.
    pub fn canvas_snapshotted(&mut self, ticket: u64) -> bool {
        self.host
            .as_mut()
            .is_some_and(|host| host.canvas_snapshotted(ticket))
    }

    /// A surface operation completed on the presenter thread.
    pub fn fulfill_surface(&mut self, ticket: u64, kind: u32, len: usize, now_ms: f64) -> u32 {
        let body = self.input[..len.min(self.input.len())].to_vec();
        let outcome = match kind {
            6 if body.len() <= MAX_HOST_WORK_BYTES => {
                Outcome::Surface(SurfaceOutcome::Captured(body))
            }
            7 if body.is_empty() => Outcome::Surface(SurfaceOutcome::Restored),
            8 if self.host.as_ref().is_some_and(|h| h.turn.canvas.is_some()) => {
                let host = self.host.as_mut().expect("booted");
                let captured = host.turn.canvas.expect("linked").captured;
                captured(host, ticket, &body, self.links.io.map(|io| io.write_file))
            }
            2..=4 => Outcome::Failed {
                kind: match kind {
                    2 => FailureKind::Refused,
                    4 => FailureKind::Aborted,
                    _ => FailureKind::Unsupported,
                },
                message: String::from_utf8_lossy(&body).into_owned(),
            },
            _ => Outcome::Failed {
                kind: FailureKind::Refused,
                message: "invalid or oversized surface outcome".into(),
            },
        };
        let out = self.host.as_mut().map_or_else(not_booted, |host| {
            host.fulfill_all(vec![(ticket, outcome, None)], now_ms)
        });
        self.emit(out)
    }

    /// Boot from `plan` with `data`, measuring text through `measure` (or
    /// the monospace reference measurer when none is given) under a
    /// viewport; the output is the first batch.
    pub fn boot(&mut self, plan: &[u8], data: D, hooks: Hooks, width: f32, height: f32) -> u32 {
        if let Some(preloads) = self.links.io.and_then(|io| (io.preloads)()) {
            preloads.select_update();
        }
        self.boot_bytes(PlanBytes::Copied(plan), data, hooks, width, height)
    }

    fn boot_bytes(
        &mut self,
        plan: PlanBytes<'_>,
        data: D,
        hooks: Hooks,
        width: f32,
        height: f32,
    ) -> u32 {
        if let Some(refusal) = self.refuse_analysis() {
            return refusal;
        }
        match self.boot_fresh(plan, data, hooks, width, height) {
            Ok(batch) => self.emit(batch),
            Err(e) => self.refuse(&format!("boot: {e}")),
        }
    }

    /// `exact_boot`: boot what the update store selected (LLP 1026 D9) —
    /// the selected entry's plan when there is one, else `embedded`, the
    /// bytes baked into the library — counting the boot first (D11). An
    /// entry whose plan is refused at boot boots entry zero in the same
    /// launch, the refusal journaled and the failure left standing in the
    /// record, so first pixel does not bless it. `data` makes the source for each attempt.
    pub fn boot_selected(
        &mut self,
        embedded: &'static [u8],
        mut data: impl FnMut() -> D,
        hooks: Hooks,
        width: f32,
        height: f32,
    ) -> u32 {
        if let Some(refusal) = self.refuse_analysis() {
            return refusal;
        }
        let Some(delivery) = self.delivery else {
            return self.boot_bytes(PlanBytes::Static(embedded), data(), hooks, width, height);
        };
        let selected = (delivery.selected_plan)();
        if let Some((entry, bytes)) = selected {
            if let Some(preloads) = self.links.io.and_then(|io| (io.preloads)()) {
                preloads.select_update();
            }
            // Selection already verified the stored bytes. Count this attempt
            // even when decoding or booting that verified plan refuses it.
            (delivery.boot_started)();
            let admitted = data();
            let source = (delivery.selected_module)().and_then(|module| match module {
                Some((receipt, module)) => admitted
                    .replacement(&bytes, &receipt, module)
                    .map_err(|e| format!("module generation: {e:?}")),
                None => Ok(admitted),
            });
            match source.and_then(|source| {
                self.boot_fresh(PlanBytes::Copied(&bytes), source, hooks, width, height)
            }) {
                Ok(batch) => return self.emit(batch),
                Err(e) => (delivery.entry_refused)(&entry, &e),
            }
        }
        self.boot_bytes(PlanBytes::Static(embedded), data(), hooks, width, height)
    }

    /// What the update store has to say, into this runtime's runner (LLP
    /// 1030 D7) — after a check, after an activation; the output is the
    /// batch of the `delivery` resource's re-answer.
    pub fn sync_delivery(&mut self) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.sync_delivery());
        self.emit(out)
    }

    /// The app module announced `topic` (LLP 1016.002): the live source's
    /// watching answers are asked again. An `app:/` topic is a file the
    /// module wrote (`ExactModuleContext.wrote`): the commit reports a
    /// storage change too, so a widget reloads as after a TypeScript write.
    pub fn app_changed(&mut self, topic: &str) {
        if let Some(host) = &mut self.host {
            if topic.starts_with("app:/") {
                host.runner_mut().data().note_storage_changed();
            }
            host.native_slot().changed(topic);
        }
    }

    /// Another session of the app announced `topic` after a durable write
    /// (LLP 1030.004 D2): this session's watching answers are asked again.
    /// The write was not this session's, so it reports no storage change.
    pub fn peer_changed(&mut self, topic: &str) {
        if let Some(host) = &mut self.host {
            host.native_slot().changed(topic);
        }
    }

    fn adopt_app_module(&self) {
        if let Some(host) = &self.host {
            let slot = host.native_slot();
            slot.host(self.app_module.clone());
            slot.host_call(self.app_call.clone());
        }
    }

    /// The presenter has painted this session: evaluate the deferred logic
    /// without committing it (`Host::prepare_data`); `data_ready` commits.
    pub fn prepare_data(&mut self) {
        if self.host.is_none() {
            return;
        }
        self.painted = true;
        self.adopt_app_module();
        self.host.as_mut().expect("checked").prepare_data();
    }

    /// The presenter has painted this session; deferred logic can now load.
    pub fn data_ready(&mut self) -> u32 {
        if self.host.is_none() {
            return self.emit(not_booted());
        }
        self.painted = true;
        self.adopt_app_module();
        let out = self.host.as_mut().expect("checked").activate_data();
        self.emit(out)
    }

    /// A peer published a store revision; first-pixel activation remains separate.
    pub fn store_changed(&mut self, retry_only: bool) -> u32 {
        let out = match &mut self.host {
            Some(host) => host.refresh_store_after(retry_only),
            None => not_booted(),
        };
        self.emit(out)
    }

    /// Prepare plan + UTF-8 pairing receipt + compiled module from one input buffer.
    /// This is a development-origin API, not an authenticated update channel.
    pub fn prepare_module(
        &mut self,
        lengths: [usize; 3],
        admitted: D,
        hooks: Hooks,
        width: f32,
        height: f32,
    ) -> u32 {
        self.prepare_module_with_delivery(lengths, admitted, hooks, width, height, None, false)
    }

    /// Prepare a verified signed generation with its candidate delivery facts.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_module_with_delivery(
        &mut self,
        lengths: [usize; 3],
        admitted: D,
        hooks: Hooks,
        width: f32,
        height: f32,
        delivery: Option<exact_runner::Delivery>,
        let_go: bool,
    ) -> u32 {
        if let Some(refusal) = self.refuse_analysis() {
            return refusal;
        }
        if let Some(preloads) = self.links.io.and_then(|io| (io.preloads)()) {
            preloads.select_update();
        }
        self.discard_plan();
        if !let_go && self.host.as_ref().is_some_and(|h| h.runner().has_pending()) {
            return self.refuse_pending();
        }
        let [plan_len, receipt_len, module_len] = lengths;
        let total = plan_len
            .checked_add(receipt_len)
            .and_then(|n| n.checked_add(module_len));
        if total != Some(self.input.len())
            || plan_len > 32 * 1024 * 1024
            || receipt_len > 1024 * 1024
            || module_len > 32 * 1024 * 1024
        {
            return self.refuse_preparation("invalid module generation lengths");
        }
        let receipt = match std::str::from_utf8(&self.input[plan_len..plan_len + receipt_len]) {
            Ok(text) => text,
            Err(_) => return self.refuse_preparation("module receipt is not UTF-8"),
        };
        let replacement = || {
            admitted.replacement(
                &self.input[..plan_len],
                receipt,
                self.input[plan_len + receipt_len..].to_vec(),
            )
        };
        let mut data = match replacement() {
            Ok(data) => data,
            Err(error) => return self.refuse_preparation(&format!("module generation: {error:?}")),
        };
        data.set_document_owner(self.document_owner);
        let mut validated = None;
        if self.painted {
            match data.preload() {
                Ok(false) => {
                    // The session's own wake, which a session without an
                    // executor has too: nothing else asks again once the
                    // image has loaded (LLP 1029.000.002 D9).
                    if let Some(wake) = hooks.wake {
                        let ctx = hooks.wake_ctx as usize;
                        data.when_preloaded(Box::new(move || wake(ctx as *mut c_void)));
                    }
                    return self.emit("{\"ops\":[],\"pending\":true}".into());
                }
                Err(error) => {
                    return self.refuse_preparation(&format!("candidate preload: {error:?}"))
                }
                Ok(true) => {}
            }
            let mut validation = match replacement() {
                Ok(data) => data,
                Err(error) => {
                    return self.refuse_preparation(&format!("module generation: {error:?}"))
                }
            };
            validation.set_document_owner(self.document_owner);
            if let Err(error) = validation.activate_for_validation() {
                return self.refuse_preparation(&format!("candidate module: {error:?}"));
            }
            // Validate carried-state answers and layout, without endowing real
            // storage or releasing candidate effects. A refusal keeps the live
            // host. The accepted validation runner is disposable, too.
            let carried = self.host.as_ref().map(Host::carry).unwrap_or_default();
            let length = self.prepare_plan_with_delivery(
                plan_len,
                validation,
                hooks,
                width,
                height,
                delivery.clone(),
            );
            if self.prepared.is_none() {
                return length;
            }
            let answers = self.prepared.as_ref().unwrap().host.carry();
            validated = Some(carried.with_validated_answers(answers));
            self.discard_plan();
        }
        // The real candidate remains deferred through all-session acceptance.
        // After commit, its paint receipt configures storage before activation
        // and data_ready refreshes its baked/kept external-reading resources.
        let length = self.prepare_plan_carried(
            plan_len,
            data,
            hooks,
            width,
            height,
            delivery,
            validated,
            None,
            TreeBase::Live,
        );
        if let Some(prepared) = &mut self.prepared {
            prepared.module = true;
            prepared.let_go = let_go;
        }
        length
    }

    /// Boot from the input buffer's first `len` bytes (a plan the app
    /// fetched — the dev loop's restart).
    pub fn prepare_plan(
        &mut self,
        len: usize,
        data: D,
        hooks: Hooks,
        width: f32,
        height: f32,
    ) -> u32 {
        self.prepare_plan_with_delivery(len, data, hooks, width, height, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_plan_carried(
        &mut self,
        len: usize,
        mut data: D,
        hooks: Hooks,
        width: f32,
        height: f32,
        delivery: Option<exact_runner::Delivery>,
        carried: Option<exact_runner::Carried>,
        entry: Option<&str>,
        base: TreeBase,
    ) -> u32 {
        if let Some(refusal) = self.refuse_analysis() {
            return refusal;
        }
        // A candidate can change the request a binary preload's name denotes (LLP 1162.000 D2).
        if let Some(preloads) = self.links.io.and_then(|io| (io.preloads)()) {
            preloads.select_update();
        }
        self.prepared = None;
        data.set_document_owner(self.document_owner);
        let plan = self.input[..len.min(self.input.len())].to_vec();
        // Build the candidate beside the live host. A decode, app-identity,
        // or runner refusal must not turn a reload into an empty window.
        let carried = carried.or_else(|| self.host.as_ref().map(Host::carry));
        let measurer: Box<dyn TextMeasurer> = match hooks.measure {
            Some(f) => Box::new(
                CallbackMeasurer::of(f, &hooks)
                    .with_field_chrome(self.field_chrome)
                    .with_button_measure(self.button_measure)
                    .with_measure_revision(
                        self.measure_revision
                            .get_or_insert_with(|| Rc::new(std::cell::Cell::new(0)))
                            .clone(),
                    ),
            ),
            None => Box::new(MonospaceMeasurer::default()),
        };
        // A reload carries the running store (`Carried::store`). A fresh
        // session takes the granted platform snapshot before its first query,
        // just like boot_fresh; neither path releases effects until commit.
        if let Err(reason) = crate::watch_sync::startup(data.grants(), data.app_id()) {
            return self.refuse(&reason);
        }
        let launch_store = self.links.io.and_then(|io| (io.preloads)()).map(|launch| {
            launch.watch_store(&|| {
                carried.is_some() && self.host.as_ref().is_some_and(Host::launch_store_pending)
            })
        });
        let crate::store::Endowed {
            bindings,
            snapshot,
            unread_kept,
            secrets,
            unbound,
            presence,
        } = match self.links.io {
            Some(io) => (io.endow)(data.grants(), data.app_id(), carried.is_none()),
            None => crate::store::Endowed::none(),
        };
        if let Some(why) = unbound.as_deref().filter(|w| w.starts_with("stored: ")) {
            return self.prepare_error(&format!("boot: {why}"));
        }
        let mut snapshot = snapshot;
        if carried.as_ref().is_none_or(|c| c.fresh_state) {
            self.seed_window_state(&mut snapshot);
        }
        let fonts = self.fonts;
        let fonts_ctx = self.fonts_ctx;
        let control_text = self.control_text;
        let native_timers = self.native_timers;
        let wall = self.live_clock;
        let ctx = hooks.ctx;
        let launch = self.launch();
        match exact_runner::time::launching_with(launch, || {
            Host::boot_stored_after_decode_mode(
                PlanBytes::input(&plan, entry),
                data,
                measurer,
                self.launch_layout.clone(),
                self.boot_viewport(width, height),
                carried.as_ref(),
                snapshot,
                secrets,
                self.compat,
                self.delivery,
                delivery,
                self.launch.as_deref().unwrap_or("/"),
                self.start_on_frame,
                self.region,
                None,
                self.host.as_ref().filter(|_| {
                    cfg!(target_os = "macos")
                        && base == TreeBase::Live
                        && carried.as_ref().is_some_and(|c| !c.fresh_state)
                }),
                self.links.clone(),
                fonts.map(|callback| (callback, fonts_ctx)),
                move |runner| {
                    if native_timers {
                        runner.use_native_timers(true);
                        runner.set_live_clock(wall.map(preferences::sampler));
                    }
                    if let Some(callback) = fonts {
                        let stacks = runner.runtime_font_stacks();
                        install_fonts(runner.plan(), &stacks, callback, fonts_ctx);
                    }
                    control_text::prepare(runner, control_text, ctx)
                },
            )
        }) {
            Ok((mut host, batch)) => {
                host.launch_store = launch_store;
                if let Some(why) = unbound {
                    host.log(&format!("{why}; every request is refused"));
                }
                host.runner_mut().forget_unread_kept(&unread_kept);
                self.output = batch.as_bytes().to_vec();
                self.prepared = Some(PreparedHost {
                    host,
                    batch,
                    bindings,
                    presence,
                    hooks,
                    module: false,
                    let_go: false,
                    carried_from: self.host.as_ref().map(Host::carry),
                    geometry: self.launch_layout.geometry.clone(),
                });
                self.output.len() as u32
            }
            Err(e) => self.prepare_error(&format!("boot: {e:?}")),
        }
    }

    /// Refuse an invalid composition context without touching the live host.
    pub fn refuse_preparation(&mut self, reason: &str) -> u32 {
        self.prepared = None;
        self.prepare_error(reason)
    }

    /// Requests in flight hold a module replacement back; `requests` says ask
    /// again, and a dev generation lets them go (`let_go`) after its window (LLP 1007 §6).
    fn refuse_pending(&mut self) -> u32 {
        self.prepared = None;
        let refusal = self
            .refusal("Rust/module replacement waits for pending requests; retry after they settle");
        self.output = format!("{{\"requests\":true,{}", &refusal[1..]).into_bytes();
        self.output.len() as u32
    }

    fn prepare_error(&mut self, reason: &str) -> u32 {
        self.output = self.refusal(reason).into_bytes();
        self.output.len() as u32
    }

    /// Commit the already-accepted candidate, without decoding or laying it
    /// out again. The app calls this only after every session prepared.
    pub fn commit_plan(&mut self) -> u32 {
        if let Some(refusal) = self.preparation_refusal() {
            return refusal;
        }
        let Some(mut candidate) = self.prepared.take() else {
            return self.prepare_error("no prepared plan");
        };
        self.install_presence(
            &mut candidate.host,
            candidate.bindings.as_ref(),
            candidate.presence.take(),
        );
        self.commit_candidate_boot(&mut candidate);
        if let Some(live) = &self.host {
            candidate
                .host
                .runner_mut()
                .share_faults(live.runner().faults());
        }
        // The old executor lets go of everything, then says which uploads had
        // begun to go out; the rest never left (LLP 1016.000 D10).
        if let Some(old) = self.executor.as_deref() {
            old.forget(&|_| false, false);
            let started = old.let_go_started(&|_| false);
            candidate.host.runner_mut().uploads_started(&started);
        }
        let executor = self.links.io.map(|io| {
            (io.start)(
                candidate.bindings,
                &candidate.host.grants(),
                candidate.hooks.wake.map(|w| (w, candidate.hooks.wake_ctx)),
            )
        });
        if let Some(executor) = &executor {
            if let Some(preloads) = &candidate.host.preloads {
                preloads.adopt(&**executor);
            }
            if let Some(roots) = candidate.host.app_roots() {
                executor.set_app_roots(roots);
            }
            candidate.host.listen_io(&**executor, self.document_owner);
        }
        self.presenter_hooks(&mut candidate.host, &candidate.hooks);
        self.wake = candidate.hooks.wake.map(|w| (w, candidate.hooks.wake_ctx));
        self.executor = executor;
        self.restore_window.clear();
        let batch = self.replace_host_plan(
            candidate.host,
            candidate.batch,
            candidate.carried_from.as_ref(),
        );
        self.launch_layout.clear_geometry();
        self.adopt_app_module();
        self.parked.clear();
        self.emit(batch)
    }

    /// Drop an uncommitted candidate and retain the live host and executor.
    pub fn discard_plan(&mut self) {
        self.prepared = None;
    }

    /// Content has settled ([`Host::trim`]).
    pub fn trim(&mut self) {
        if let Some(host) = self.host.as_mut() {
            host.trim();
        }
    }

    /// Dispatch an event at `now_ms`; `kind` is 0 = press, 1 = change,
    /// 2 = hover in, 3 = hover out, 4 = focus, 5 = blur, 6 = key, 7 = submit,
    /// 8 = load, 9 = message (the payload — a change's text, a key's chord
    /// (`Event::key`), or a guest message — is the input buffer's first `len`
    /// bytes, UTF-8).
    /// Event kinds and payloads are declared in `include/exact.h`.
    pub fn dispatch(&mut self, view: u32, kind: u32, len: usize, now_ms: f64) -> u32 {
        let (kind, act) = Event::unmark_kind(kind);
        let payload =
            String::from_utf8_lossy(&self.input[..len.min(self.input.len())]).into_owned();
        if kind == 64 {
            let out = self.host.as_mut().map_or_else(not_booted, |h| {
                h.look_motion(view, payload.parse::<u8>().unwrap_or(0) & 3, now_ms)
            });
            return self.emit(out);
        }
        let event = match kind {
            // A press, with the modifiers held as a chord prefix (gallery F20).
            0 => {
                let Some(event) = Event::press(&payload) else {
                    return self.refuse("invalid press modifiers");
                };
                event
            }
            1 => Event::Change(payload.into()),
            // @ref LLP 1069.001 D4 — 23 is a text field's `input`; 24 and 25 a checkbox's `change` and `input`, the payload `true`/`false`.
            // @ref LLP 1069.002 D3, D2 — 26 is a file input's `change`, one picked file per line; 27 its `cancel`.
            26 => {
                let Some(files) = exact_runner::Picked::payload(&payload) else {
                    return self.refuse("invalid picked files");
                };
                Event::Change(exact_runner::ControlValue::Files(files))
            }
            27 => Event::Cancel,
            49 => Event::Close,
            23 => Event::Input(payload.into()),
            24 | 25 => {
                let Some(on) = Event::checked_payload(&payload) else {
                    return self.refuse("invalid checked state");
                };
                if kind == 24 {
                    Event::Change(on)
                } else {
                    Event::Input(on)
                }
            }
            2 => Event::Hover(true),
            3 => Event::Hover(false),
            4 => Event::Focus,
            5 => Event::Blur,
            7 => Event::Submit,
            8 => Event::Load,
            9 => Event::Message(payload),
            11 => Event::Dblclick,
            12 => Event::Swiperight,
            // The platform's pull-to-refresh control fired.
            22 => Event::Refresh,
            // A context menu (its point when it has one), scroll, media, pan,
            // selection and pan release (LLP 1057 §10.6), the pointer's down,
            // up and move with its record (LLP 1005 §3; LLP 1056 §3 stage 3),
            // the clipboard's three, a text's selectionchange, and
            // beforeunload, wheel and drop, and a text field's `input`,
            // `change` and `select` with its selection (x2apps codeedit #2),
            // replacement input (48), a key's down (6), up (43) and capture (44) with its code and repeat
            // toggle (50), focusin (46) and focusout (47) with their targets, scrollend (51),
            // a file drag's enter (55) and leave (56), a paste with files (57), an iframe's record (58), an atom's press (59),
            // the history swipe the Mac tracks (60), swipeleft (61), a scroll
            // drag's start (62) and release (63), pointercancel (65), swipe (66),
            // pinch (67) and pinchrelease (68), a drag source's start (69)
            // and end (70), and a drag's `dragover` (71) (`Event::of_host_kind`).
            6 | 10 | 13 | 19 | 20 | 21 | 28..=38 | 40..=44 | 46..=48 | 50..=63 | 65..=71 => {
                match Event::of_host_kind(kind, &payload) {
                    Ok(event) => event,
                    Err(error) => return self.refuse(error),
                }
            }
            // @ref LLP 1038 D8 — the next ABI kind after scroll; 72 is external entry.
            14 => Event::Navigate(payload),
            72 => return self.dispatch_external_navigate(view, payload, act, now_ms),
            15 => {
                let Some(event) = Event::height_release_payload(&payload) else {
                    let out = self.host.as_ref().map_or_else(not_booted, |h| {
                        h.hold_refusal("invalid height release coordinates")
                    });
                    return self.emit(out);
                };
                event
            }
            16 | 17 => {
                let event = if kind == 16 {
                    Event::transform_geometry_payload(&payload)
                } else {
                    Event::transform_release_payload(&payload)
                };
                let Some(event) = event else {
                    let out = self
                        .host
                        .as_ref()
                        .map_or_else(not_booted, |h| h.hold_refusal("invalid transform event"));
                    return self.emit(out);
                };
                event
            }
            // The header's collection move: never the text of a change.
            18 => {
                let Some(event) = self.input.get(..len).and_then(Event::reorder_drop_payload)
                else {
                    return self.refuse("invalid reorder event");
                };
                event
            }
            Event::ACT_END_KIND if act && len == 0 => Event::ActEnd,
            _ => return self.refuse(&format!("unknown event kind {kind}")),
        };
        let out = match self.host.as_mut() {
            Some(h) => h.dispatch_at(view, event.acted(act), now_ms),
            None => not_booted(),
        };
        self.emit(out)
    }

    /// Consume the exact 128-byte paired transform packet from the owned input buffer.
    pub fn transform_motion(&mut self, len: usize) -> u32 {
        let out = match self.host.as_mut() {
            Some(host) if len == 128 && self.input.len() >= len => {
                host.transform_motion(&self.input[..len])
            }
            Some(host) => crate::batch::WrappedBatch::new(
                "\"accepted\":false",
                host.hold_refusal("malformed transform length"),
            ),
            None => crate::batch::WrappedBatch::new("\"accepted\":false", not_booted()),
        };
        self.emit_wrapped(out)
    }

    /// Start a generic property hold (0 translate, 1 scale, 2 rotate, 3 opacity).
    pub fn hold_begin(&mut self, view: u32, property: u32, now_ms: f64) -> u32 {
        let out = match exact_motion::Property::ALL.get(property as usize) {
            Some(property) => self
                .host
                .as_mut()
                .map_or_else(not_booted, |h| h.hold_begin(view, *property, now_ms)),
            None => self
                .host
                .as_ref()
                .map_or_else(not_booted, |h| h.hold_refusal("unknown motion property")),
        };
        self.emit(out)
    }

    /// Begin an authored header's resolved generational binding.
    pub fn height_drag_begin(&mut self, handle: u64, target: u64, now_ms: f64) -> u32 {
        let key = |packed: u64| exact_kernel::NodeKey {
            index: packed as u32,
            generation: (packed >> 32) as u32,
        };
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.height_drag_begin(key(handle), key(target), now_ms)
        });
        self.emit(out)
    }
    /// Move only a live header/target/token triple.
    pub fn height_drag_update(&mut self, token: u64, height: f64, now_ms: f64, at_ms: f64) -> u32 {
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.height_drag_update(token, height, now_ms, at_ms)
        });
        self.emit(out)
    }
    /// Apply the final sample and typed release action while held.
    /// At the engine's measured velocity (LLP 1057.001 §3).
    pub fn height_drag_release(&mut self, token: u64, height: f64, now_ms: f64, at_ms: f64) -> u32 {
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.dispatch_height_measured(token, height, now_ms, at_ms)
        });
        self.emit(out)
    }

    /// Arrange (LLP 1041 §8.5): catch a `reorderFor` handle's row.
    pub fn reorder_begin(&mut self, handle: u32, scroll_top: f64, now_ms: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.reorder_begin(handle, scroll_top, now_ms));
        self.emit(out)
    }
    /// A pointer sample for the live contact `token`.
    pub fn reorder_move(&mut self, token: u64, dy: f64, top: f64, inside: u32, now: f64) -> u32 {
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.reorder_move(token, dy, top, inside != 0, now)
        });
        self.emit(out)
    }
    /// The contact ended: drop (nonzero) or cancel.
    #[allow(clippy::too_many_arguments)]
    pub fn reorder_end(
        &mut self,
        token: u64,
        drop: u32,
        dy: f64,
        top: f64,
        inside: u32,
        velocity: f64,
        now: f64,
    ) -> u32 {
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.reorder_end(token, drop != 0, dy, top, inside != 0, velocity, now)
        });
        self.emit(out)
    }

    /// Liveness before an authored completion; never advances a clock.
    pub fn has_hold(&self, token: u64) -> bool {
        self.host.as_ref().is_some_and(|h| h.has_hold(token))
    }

    /// Update presentation using a runtime-owned opaque handle, the value
    /// sampled at `at_ms` on the input's own timeline.
    pub fn hold_update(&mut self, token: u64, x: f64, y: f64, now_ms: f64, at_ms: f64) -> u32 {
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.hold_update_at(token, exact_motion::Value::new(x, y), now_ms, at_ms)
        });
        self.emit(out)
    }

    /// Release (or cancel) a live hold after its authored action.
    /// `mode`: 0 releases at `vx, vy`, 1 cancels, 2 releases at the
    /// engine's measured velocity (LLP 1057.001 §3), read `at`.
    pub fn hold_end(&mut self, token: u64, mode: u32, vx: f64, vy: f64, now: f64, at: f64) -> u32 {
        let end = match mode {
            0 => exact_motion::HoldEnd::Release {
                velocity: exact_motion::Value::new(vx, vy),
            },
            2 => {
                let out = self
                    .host
                    .as_mut()
                    .map_or_else(not_booted, |h| h.hold_end_measured(token, now, at));
                return self.emit(out);
            }
            _ => exact_motion::HoldEnd::Cancel,
        };
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.hold_end(token, end, now));
        self.emit(out)
    }

    /// Move the clock: `mode` 0 fires every timer due (the wall clock), 1
    /// stops after a timer that sends (the agent's jump), 2 lands only the
    /// `then`s already armed, the clock unmoved (an agent's input's end).
    pub fn advance(&mut self, now_ms: f64, mode: u32) -> u32 {
        let out = self.host.as_mut().map_or_else(not_booted, |h| match mode {
            2 | 3 => h.land_then(mode == 3),
            1 => h.advance_until_request(now_ms),
            _ => h.advance(now_ms),
        });
        self.emit(out)
    }

    /// Whether the display drives frame tasks (LLP 1073 D4).
    /// A presented display frame (LLP 1073 D5).
    pub fn frame(&mut self, now_ms: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.frame(now_ms));
        self.emit(out)
    }

    /// [`Bridge::frame`] at the target `now_ms`, the wall at `wall_ms`
    /// stopping the engine's input clock (LLP 1003.001 D5).
    pub fn frame_at(&mut self, now_ms: f64, wall_ms: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.frame_at(now_ms, wall_ms));
        self.emit(out)
    }

    /// The viewport changed.
    pub fn resize(&mut self, width: f32, height: f32) -> u32 {
        let observed = self.live_clock.map(|clock| clock());
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| match observed {
                Some(now) => h.resize_at(width, height, now),
                None => h.resize(width, height),
            });
        self.emit(out)
    }

    /// A placement root's margins and its width's authorship (LLP 1126.001
    /// WP10): a measurement with no batch or presenter work.
    pub fn placement_box(&mut self, view: u32) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.placement_box(view));
        self.emit(out)
    }

    /// The page's facts changed or became known (LLP 1069.000 D2): bit 0
    /// hidden, bit 1 offline, bit 2 a share sheet.
    pub fn set_page(&mut self, bits: u32) -> u32 {
        let page = exact_runner::Page::from_bits(bits);
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_page(page));
        self.emit(out)
    }

    /// `prefer presented`: 0 false, 1 true, else the host's own.
    pub fn prefer_presented(&mut self, value: u32) -> u32 {
        let preferred = match value {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.prefer_presented(preferred));
        self.emit(out)
    }

    /// The locale and time zone, as `locale NUL timeZone` in the input buffer.
    pub fn set_place(&mut self, len: usize) -> u32 {
        // `locale NUL timeZone`, then `NUL seed` and `NUL formatLocale`.
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())]).unwrap_or("");
        let mut fields = text.split('\0');
        let (Some(locale), Some(zone)) = (fields.next(), fields.next()) else {
            return self.refuse("place: expected locale NUL timeZone");
        };
        let seed = fields.next().and_then(|s| s.parse::<f64>().ok());
        let (locale, zone) = (locale.to_owned(), zone.to_owned());
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.set_place(&locale, &zone, seed, fields.next())
        });
        self.emit(out)
    }

    /// The presenter's appearance, which `light-dark()` paint motion resolves by.
    pub fn scheme(&mut self, dark: bool) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_scheme(dark));
        self.emit(out)
    }

    /// One view's own appearance, where the presenter finds it differs from
    /// the session's (LLP 1062 D4).
    pub fn view_scheme(&mut self, view: u32, dark: bool) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_view_scheme(view, dark));
        self.emit(out)
    }

    /// An image's intrinsic size (pixel counts, one-for-one as points); a
    /// finite width or height ≤ 0 clears it; a non-finite value is refused
    /// by the kernel and comes back as an error.
    pub fn intrinsic(&mut self, view: u32, width: f32, height: f32) -> u32 {
        let clears = width.is_finite() && height.is_finite() && (width <= 0.0 || height <= 0.0);
        let size = (!clears).then_some((width, height));
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_intrinsic(view, size));
        self.emit(out)
    }

    /// `intrinsic` for several views from the input buffer's first `len`
    /// bytes: LE records of (u32 view, f32 width, f32 height), one layout.
    pub fn intrinsics(&mut self, len: usize) -> u32 {
        let bytes = self.input.get(..len).unwrap_or(&[]);
        let out = if bytes.len() % 12 != 0 {
            self.refusal("intrinsics: truncated record")
        } else {
            let sizes: Vec<_> = bytes
                .as_chunks::<12>()
                .0
                .iter()
                .map(|r| {
                    let word = |i: usize| [r[i], r[i + 1], r[i + 2], r[i + 3]];
                    let (w, h) = (f32::from_le_bytes(word(4)), f32::from_le_bytes(word(8)));
                    let clears = w.is_finite() && h.is_finite() && (w <= 0.0 || h <= 0.0);
                    (u32::from_le_bytes(word(0)), (!clears).then_some((w, h)))
                })
                .collect();
            self.host
                .as_mut()
                .map_or_else(not_booted, |h| h.set_intrinsics(&sizes))
        };
        self.emit(out)
    }

    /// The display for Canvas 2D (LLP 1056 D4): this session's scale, which
    /// its later boots keep, and the device's memory, for every session; a
    /// booted host redraws its canvases at the new scale.
    pub fn canvas_display(&mut self, scale: f64, memory: f64) -> u32 {
        crate::host::canvas2d::set_memory(memory);
        if let Some(scale) = crate::host::canvas2d::usable_scale(scale) {
            self.launch_layout.canvas_scale = Some(scale);
        }
        let out = match self.host.as_mut() {
            Some(h) => h.canvas_display(scale),
            None => "{\"ops\":[],\"timers\":false,\"motion\":false}".to_string(),
        };
        self.emit(out)
    }

    /// A Canvas 2D image handle (the input buffer's first `len` bytes,
    /// UTF-8) decoded at `width` × `height` pixels, or not (`ok` false):
    /// the canvases that asked draw again (LLP 1056 D9).
    pub fn canvas_image(&mut self, len: usize, width: u32, height: u32, ok: bool) -> u32 {
        let src = String::from_utf8_lossy(&self.input[..len.min(self.input.len())]).into_owned();
        let out = self.host.as_mut().map_or_else(not_booted, |h| {
            h.canvas_image(&src, ok.then_some((width, height)))
        });
        self.emit(out)
    }

    /// A motion frame.
    pub fn tick(&mut self, now_ms: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.tick(now_ms));
        self.emit(out)
    }

    /// A motion frame for the display frame presented at `frame_ms`
    /// (LLP 1003.001 D5).
    pub fn tick_at(&mut self, now_ms: f64, frame_ms: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.tick_at(now_ms, frame_ms));
        self.emit(out)
    }

    /// Turn the first-frame rule on or off (LLP 1003.001 D7): every host
    /// booted after takes it; off, the live host starts what waits at
    /// `at_ms`, in the batch returned, and a prepared one at its commit.
    pub fn start_on_frame(&mut self, on: bool, at_ms: f64) -> u32 {
        self.start_on_frame = on;
        if let Some(candidate) = self.prepared.as_mut() {
            let set = candidate.host.set_start_on_frame(on, at_ms);
            debug_assert!(set.is_ok(), "a takeover instant is finite");
        }
        let out = self.host.as_mut().map_or_else(
            || "{\"ops\":[],\"timers\":false,\"motion\":false}".to_string(),
            |h| h.start_on_frame(on, at_ms),
        );
        self.emit(out)
    }

    /// An agent request (the input buffer's first `len` bytes, JSON); the
    /// output is the reply, not a batch.
    pub fn agent(&mut self, len: usize) -> u32 {
        if let Some(host) = self.host.as_mut() {
            host.runner_mut().take_fault_logs();
        }
        let request =
            String::from_utf8_lossy(&self.input[..len.min(self.input.len())]).into_owned();
        // `tap @t` / `type @t` answer a held device request (LLP 1069.007
        // D4) before any view is looked up.
        let out = match self.host.as_mut() {
            Some(h)
                if exact_runner::json::field_str(&request, "op").as_deref() == Some("actions")
                    && exact_runner::json::field_bool(&request, "drain") =>
            {
                h.take_ended_actions()
            }
            Some(h) => match h.agent_batch(&request) {
                Some(Ok(batch)) => batch,
                Some(Err(e)) => return self.refuse(&e),
                None => h.answer_hold(&request).unwrap_or_else(|| h.agent(&request)),
            },
            None => exact_runner::json::error("not booted"),
        };
        // An answered auth hold is delivered by the next pump (LLP 1069.006 D7).
        if out.contains("\"capability\":\"auth\"") {
            self.executor.as_deref().inspect(|x| x.notify());
        }
        self.emit(out)
    }
}

impl<D: DataSource> Default for Bridge<D> {
    fn default() -> Self {
        Bridge::new()
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A thread-local bridge cell, for the exports.
pub type Cell<D> = RefCell<Bridge<D>>;

mod answers;
mod boot;
mod canvas_performance;
use boot::PreparedHost;
pub(crate) use boot::TreeBase;
mod colors;
mod preparation;
mod pump;
mod registry;
mod snapshot;
mod without_io;
#[cfg(test)]
use registry::REFUSAL;
pub use registry::{refusal_ptr, with_entry, with_runtime, Entry, Registry};
#[path = "abi/commands.rs"]
mod commands;
pub use commands::{confirmation_is_alert, measure_at_boot, measure_work_later};
mod exports;
pub use exports::{gesture_constant, header_shape, route_bar};
pub use preferences::LiveClockFn;
mod group;
mod preferences;
pub(crate) mod segments;

#[cfg(test)]
mod page_tests;

#[cfg(test)]
#[path = "abi_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "executor_order_tests.rs"]
mod executor_order_tests;

#[cfg(test)]
#[path = "collection_tests.rs"]
mod collection_tests;

#[cfg(test)]
#[path = "abi/canvas_scale_tests.rs"]
mod canvas_scale_tests;

#[cfg(test)]
#[path = "abi/canvas_image_tests.rs"]
mod canvas_image_tests;

#[cfg(test)]
#[path = "abi/launch_layout_tests.rs"]
mod launch_layout_tests;

#[path = "abi_collections.rs"]
mod collections;
