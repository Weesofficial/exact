use super::*;
use crate::host::LET_GO_AFTER;
use std::time::Instant;

impl<D: DataSource> Presenter<D> {
    /// Attach the update store (LLP 1026 D9): what it has to say reaches
    /// the runner now (`state.delivery`, the `delivery` resource) and after
    /// every check; a boot note it left goes to the journal.
    pub fn set_updates(&mut self, updates: Option<Box<dyn crate::delivery::Store>>) {
        self.updates = updates;
        if let Some(Waiting::Update { explicit, hold }) = self.waiting.as_mut() {
            (*explicit, *hold) = (false, None);
        }
        self.update_checks =
            (self.updates.as_ref()).map(|_| super::checks::Checks::from_compat(&self.compat));
        if let Some(note) = self.updates.as_mut().and_then(|u| u.take_note()) {
            self.host.log(note);
        }
        self.sync_delivery();
    }

    /// Remember the accepted pair for future plan-only development reloads.
    pub fn set_module(&mut self, module: Option<crate::delivery::Module>) {
        self.module = module;
    }

    /// A dev loop's status the boot already said: the poll says it again
    /// only once it changes.
    pub fn said_at_boot(&mut self, said: Option<String>) {
        if let (Some(dev), Some(said)) = (self.dev.as_mut(), said) {
            dev.says(&said);
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn development_status(&self) -> i32 {
        use crate::fetch::LoopStatus;
        let Some(dev) = &self.dev else { return 0 };
        match (dev.status, dev.held.as_ref()) {
            (LoopStatus::Following, Some(_))
                if matches!(self.waiting, Some(Waiting::Generation(..))) =>
            {
                LoopStatus::Preparing as i32
            }
            (LoopStatus::Following, Some(_)) => LoopStatus::Failed as i32,
            (status, _) => status as i32,
        }
    }

    /// Connect the existing development URL loop; polling starts after first
    /// pixel. A generation the loop it replaces brought, held, goes with it.
    pub fn set_development(&mut self, url: Option<String>, identity: Option<String>) {
        if matches!(self.waiting, Some(Waiting::Generation(..))) {
            self.waiting = None;
        }
        self.dev = url.map(|url| crate::fetch::Poller::new(url, self.compat.clone(), identity));
        // Its answers wake the executor's fd, so a host that turns only when
        // woken (the Android reader's canvas host) takes them at once.
        let waker = self.executor.waker();
        if let Some(dev) = self.dev.as_mut() {
            *dev.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
        }
        // What the build channel's registration names (LLP 1122 D4).
        if let Some(link) = self.dev.as_mut().and_then(|dev| dev.link.as_mut()) {
            link.design = Some(self.host.runner().design());
            link.plan_digest = Some(self.host.runner().inspection_digest().to_string());
        }
    }

    /// Milliseconds from `now` until a turn is owed: a timer, sampled motion
    /// edge, an update check, or development poll (attached, and the first
    /// pixel out: it polls after). A host that turns only when woken asks
    /// this (the Android reader's canvas host).
    pub fn turn_due_ms(&self, now: f64) -> Option<f64> {
        let timer = self.wake_due_ms().map(|due| (due - now).max(0.0));
        // (A load to send, or a picture asking again for a failed download, as soon.)
        let timer = timer
            .into_iter()
            .chain(self.image_turn_due_in_ms())
            .chain(self.update_check_due())
            .chain(self.reload_due_in_ms())
            .reduce(f64::min);
        let dev = self.dev.as_ref().filter(|_| self.painted);
        let poll = dev
            .and_then(|d| d.due_in())
            .map(|d| d.as_secs_f64() * 1000.0);
        match (timer, poll) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Apply a finished URL generation without blocking the presentation thread.
    pub fn poll_development(&mut self, data: impl FnOnce() -> D) {
        if !self.painted {
            return;
        }
        self.tick_development();
        // The build channel (LLP 1122 D4): the frames its tick took, the
        // commands dispatched before any generation is handled.
        self.serve_build_channel();
        self.apply_development(data);
    }

    /// The development poll's tick alone: its workers started when due, an
    /// answer taken (a generation kept for [`Self::poll_development`] to
    /// apply). A frame that must stay quick (a scroll step on the Android
    /// reader) still ticks, so a due poll is never left waiting on it.
    pub fn tick_development(&mut self) {
        if !self.painted {
            return;
        }
        match self.dev.as_mut().map(|dev| dev.poll()) {
            // A poll that began before the generation installed brings it again: not twice.
            Some(Ok(Some(generation)))
                if self.dev.as_ref().unwrap().identity.as_ref() == Some(&generation.identity) => {}
            Some(Ok(Some(generation))) => {
                // Held, or refused below: the poll downloads it again only
                // once the dev server publishes another. A newer generation
                // waits its own second; the poll fetching the held one again
                // does not restart it.
                self.dev.as_mut().unwrap().held = Some(generation.identity.clone());
                self.keep_generation(generation);
            }
            // A dev loop's status (its producers starting) once, not each tick.
            Some(Err(error)) => self.dev.as_mut().unwrap().say(&error),
            _ => {}
        }
    }

    /// Install the generation a tick kept, when it may go: the tick keeps it
    /// as bytes until no interaction holds it (LLP 1029.000.002 D9).
    fn apply_development(&mut self, data: impl FnOnce() -> D) {
        let is_generation = |waiting: &mut Waiting<D>| matches!(waiting, Waiting::Generation(..));
        if self.waiting.as_mut().is_some_and(is_generation) && self.activation_deferred() {
            return;
        }
        if let Some(Waiting::Generation(generation, _)) = self.waiting.take_if(is_generation) {
            let let_go = self
                .dev
                .as_ref()
                .and_then(|dev| dev.held_since)
                .is_some_and(|t| t.elapsed() >= LET_GO_AFTER);
            match self.reload_now(&generation.plan, data(), generation.module.clone(), let_go) {
                Ok(_) => {
                    let waker = self.executor.waker();
                    let dev = self.dev.as_mut().unwrap();
                    dev.identity = Some(generation.identity);
                    dev.held = None;
                    // A new executor, so its waker (and a new wake
                    // descriptor, which the Android reader watches again).
                    *dev.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
                    // The generation runs the design it was built with; one
                    // applied live while it downloaded is newer. The next
                    // tick's snapshot (or 204, the plan's own) converges.
                    if let Some(link) = dev.link.as_mut() {
                        link.snapshot = true;
                    }
                    self.repin();
                    self.rehold();
                    self.report_status();
                }
                Err(HostError::PreparingModule) => {
                    self.waiting = Some(Waiting::Generation(generation, Some("module")));
                }
                Err(HostError::RequestsPending) => {
                    self.dev
                        .as_mut()
                        .unwrap()
                        .held_since
                        .get_or_insert_with(Instant::now);
                    self.waiting = Some(Waiting::Generation(generation, Some("requests")));
                }
                Err(error) => eprintln!("exact url: candidate refused: {error}"),
            }
            if self.waiting.is_none() {
                self.dev.as_mut().unwrap().held_since = None;
            }
        }
        // The live table: the snapshot and the commands poll's batches.
        if !self.waiting.as_mut().is_some_and(is_generation) {
            self.serve_live();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_logic(
        &self,
        plan: &[u8],
        admitted: D,
        module: Option<&crate::delivery::Module>,
        text: &Shared,
        carried: &mut exact_runner::Carried,
        delivery: &exact_runner::Delivery,
        let_go: bool,
    ) -> Result<D, HostError> {
        let Some(module) = module else {
            return Ok(admitted);
        };
        if !let_go && self.host.runner().has_pending() {
            return Err(HostError::RequestsPending);
        }
        let data = module
            .replacement(plan, &admitted)
            .map_err(HostError::Asset)?;
        if self.painted {
            if !data
                .preload()
                .map_err(|e| HostError::Asset(format!("candidate module: {e:?}")))?
            {
                // Whoever keeps the candidate tries it at the shell's next
                // turn: the loader wakes its loop for that one.
                let wake = self.executor.waker();
                data.when_preloaded(Box::new(move || wake()));
                return Err(HostError::PreparingModule);
            }
            let mut validation = module
                .replacement(plan, &admitted)
                .map_err(HostError::Asset)?;
            validation
                .activate_for_validation()
                .map_err(|e| HostError::Asset(format!("candidate module: {e:?}")))?;
            let (mut host, error) = exact_runner::time::launching_with(
                exact_runner::time::Launch {
                    preferences: Some(self.host.runner().viewport().preferences),
                    time: Some(self.host.runner().wall_time()),
                    place: Some(self.host.runner().place().clone()),
                    page: Some(self.candidate_page()),
                    ..exact_runner::time::Launch::NONE
                },
                || {
                    Host::boot_candidate(
                        plan,
                        validation,
                        Box::new(Measurer(text.clone())),
                        self.viewport.0,
                        self.viewport.1,
                        Some(carried),
                        Some(delivery.clone()),
                    )
                },
            )?;
            if let Some(error) = error {
                return Err(HostError::Layout(error));
            }
            self.restore_time(&mut host)?;
            *carried = carried.clone().with_validated_answers(host.carry());
        }
        Ok(data)
    }

    /// The store's wake, for the display loop's poll set.
    #[cfg(unix)]
    pub fn update_fd(&self) -> Option<std::os::unix::io::RawFd> {
        self.updates.as_ref().map(|u| u.fd())
    }

    /// First pixel (LLP 1026 D11): the selection that booted is good.
    pub fn first_pixel(&mut self) {
        // A snapshot can succeed while a direct window shows an older picture.
        #[cfg(windows)]
        if (self.surfaces.direct_window.as_ref()).is_some_and(|d| !d.presented) {
            return;
        }
        if self.display.blocked()
            || self.dirty
            || self.picture_dirty
            || !self.last_frame_succeeded
            || self.activation_failed.is_some()
        {
            return;
        }
        self.activate_first_pixel();
        // No hatch runs before first pixel (LLP 1075.003.000.001 §2.1).
        self.connect_hatches();
    }

    /// First pixel for a window that is not shown (a login item's hidden
    /// launch, LLP 1133.025 D6): a frame painted to pixels that nothing
    /// presents stands for it, since a hidden window takes no present. The
    /// window's own picture is drawn when it shows. Called again while the
    /// data module activates, as [`Presenter::first_pixel`] is.
    pub fn first_pixel_unshown(&mut self) {
        if self.painted && !self.module_pending() {
            return;
        }
        let _ = self.frame_for(crate::paint::FrameTarget::Pixels);
        if self.display.blocked() || !self.last_frame_succeeded || self.activation_failed.is_some()
        {
            return;
        }
        self.activate_first_pixel();
        self.connect_hatches();
    }

    /// The data module of a session nothing shows (LLP 1133.017 D7: one
    /// booted with no view, or one whose view records no frame): no pixel
    /// waits for it, so it activates now, and the pump asks again while its
    /// image loads. A frame displayed afterwards ends this, so a later
    /// generation's module waits for its own first pixel.
    pub fn activate_unshown(&mut self) {
        self.unshown = true;
        if self.data_activating() {
            self.activate_first_pixel();
        }
    }

    /// The data module is active (1), has yet to activate (0), or failed to
    /// (-1, [`Presenter::activation_error`]).
    pub fn data_state(&self) -> i32 {
        match (&self.activation_failed, self.host.data_pending()) {
            (Some(_), _) => -1,
            (None, true) => 0,
            (None, false) => 1,
        }
    }

    /// First pixel has been acknowledged ([`Presenter::first_pixel`]).
    pub fn first_pixel_told(&self) -> bool {
        self.painted
    }

    /// The deferred data module has yet to activate, and has not failed to:
    /// the agent's `clock data` waits for it.
    pub fn data_activating(&self) -> bool {
        self.activation_failed.is_none() && self.host.data_pending()
    }

    /// Why the data module did not activate, if it did not: `clock data`
    /// answers it, so a drive's first step fails with the module's error.
    pub fn activation_error(&self) -> Option<&str> {
        self.activation_failed.as_deref()
    }

    /// A development generation or an update is being prepared: the display
    /// loop polls for it. A loading data source wakes the loop itself.
    pub fn delivery_pending(&self) -> bool {
        matches!(self.waiting, Some(Waiting::Generation(..))) || self.update_ready()
    }

    pub(super) fn update_ready(&self) -> bool {
        let Some(Waiting::Update { explicit, hold }) = self.waiting else {
            return false;
        };
        (explicit
            || self
                .update_checks
                .as_ref()
                .is_none_or(|c| c.activation_allowed()))
            && !(hold == Some("requests") && self.host.runner().has_pending())
    }

    /// Wake an idle display while an executable image is loading off-thread.
    pub fn module_pending(&self) -> bool {
        (self.painted && self.activation_failed.is_none() && self.host.data_pending())
            || self.delivery_pending()
    }

    /// Check the stream's head now, on the store's thread; the outcome
    /// arrives through `poll_update`. `false` with no store, or a check
    /// already running.
    pub fn check_update(&mut self) -> bool {
        match &self.updates {
            Some(u) => u.check(crate::wake::notify),
            None => false,
        }
    }

    /// The boot is good only once a reader in another thread or language
    /// drew it ([`Presenter::reader_drew`]), not at first pixel: the Android
    /// reader, which may crash on a frame the presenter recorded (LLP
    /// 1030.006 D5).
    pub fn set_reader_blesses(&mut self) {
        self.reader_blesses = true;
    }

    /// The reader drew a frame of the running generation: with a store, its
    /// boot is good (LLP 1026 D11, LLP 1030.006 D5). Whether another drawing
    /// is still wanted (first pixel not yet out). Once per generation: an
    /// activation asks again.
    pub fn reader_drew(&mut self) -> bool {
        if !self.reader_blesses || self.blessed {
            return false;
        }
        if !self.painted {
            return true;
        }
        self.blessed = true;
        if let Some(u) = self.updates.as_mut() {
            u.boot_succeeded();
            self.sync_delivery();
        }
        false
    }

    /// The update cadence's clock, milliseconds: the agent's under a drive
    /// (and in tests), else the time since launch. Not the host's clock,
    /// which an idle canvas screen does not advance.
    fn update_clock(&self) -> f64 {
        if self.agent || cfg!(test) {
            return self.host.now();
        }
        static LAUNCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        LAUNCH.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
    }

    /// Milliseconds until the next periodic update check is due.
    pub fn update_check_due(&self) -> Option<f64> {
        let due = self.update_checks.as_ref().and_then(|c| c.due())?;
        Some((due - self.update_clock()).max(0.0))
    }

    /// A display host's frame after first pixel: the launch's update check,
    /// unless the page is hidden, and from then on the cadence (LLP
    /// 1030.006 D5). An embedder that never calls it checks only on
    /// `deliveryCheck`.
    pub fn update_launched(&mut self) {
        if self.painted {
            self.update_foreground(!self.host.runner().page().hidden);
        }
    }

    /// The app came to the foreground or left it (an Android activity's
    /// start and stop): the store checks, and activates under `immediate`,
    /// as the cadence asks (LLP 1030.006 D5). Nothing before first pixel.
    pub fn update_foreground(&mut self, foreground: bool) {
        let was_ready = self.update_ready();
        let now = self.update_clock();
        let asks = match self.update_checks.as_mut() {
            Some(checks) if self.painted => checks.foreground(foreground, now),
            _ => return,
        };
        if asks.check {
            self.check_update();
        }
        if asks.activate {
            self.owe_update(false);
        }
        if !was_ready && self.update_ready() {
            self.executor.notify();
        }
    }

    /// Any finished checks that landed, drained first (logging each, syncing
    /// delivery, and scheduling `immediate` activation if one staged); then a
    /// periodic check that is due, started.
    pub fn poll_update(&mut self) -> bool {
        let mut any = false;
        while let Some(line) = self.updates.as_mut().and_then(|u| u.take_line()) {
            any = true;
            eprintln!("exact update: {line}");
            self.host.log(format!("exact update: {line}"));
            self.sync_delivery();
            if self
                .update_checks
                .as_mut()
                .is_some_and(|c| c.completed(&line))
            {
                self.owe_update(false);
            }
        }
        let now = self.update_clock();
        if self.update_checks.as_mut().is_some_and(|c| c.tick(now)) {
            self.check_update();
        }
        any
    }

    /// An interaction holds a replacement ([`Presenter::interaction_hold`]):
    /// a composition; a button, a touch or a bar's finger down; or a gesture,
    /// the predictive Back or a row the keys lifted. Activation waits for a
    /// turn with none (LLP 1029.000.002 D9, LLP 1030.003 D5, LLP 1030.006 D6).
    pub(super) fn activation_deferred(&self) -> bool {
        self.interaction_hold().is_some()
    }

    /// Apply the staged bundle now with carry (`deliveryActivate`, LLP 1030
    /// D7): its assets stand in for the root's by name, its plan restarts
    /// the app. `Ok(false)` when nothing is staged, or while an interaction
    /// holds it, which the first [`Presenter::run_commands`] without one
    /// applies.
    pub fn activate_update(&mut self, data: D) -> Result<bool, HostError> {
        if self.activation_deferred() {
            self.owe_update(false);
            return Ok(false);
        }
        if self.content_registration.is_some() {
            return Err(HostError::Layout(
                "content-region trial requires session retirement before update".into(),
            ));
        }
        let Some(updates) = self.updates.as_ref() else {
            return Ok(false);
        };
        let Some(candidate) = updates.prepare_activation().map_err(HostError::Asset)? else {
            return Ok(false);
        };
        let pair =
            crate::delivery::Module::prepare(&candidate.assets, &candidate.names, &self.compat)
                .map_err(HostError::Asset)?;
        let decoded = Plan::decode(&candidate.plan).map_err(HostError::Plan)?;
        crate::delivery::within_linked(
            &candidate.plan,
            pair.as_ref().map(|pair| pair.receipt.as_str()),
            &self.compat,
        )
        .map_err(HostError::Unlinked)?;
        if pair.is_some() && self.host.runner().has_pending() {
            return Err(HostError::RequestsPending);
        }
        (candidate.verify_assets)().map_err(HostError::Asset)?;
        let module = pair
            .map(|pair| pair.read(&candidate.assets))
            .transpose()
            .map_err(HostError::Asset)?;
        let assets = Assets::selected(self.assets.root().to_path_buf(), candidate.assets.clone());
        let candidate_dir = candidate.dir.clone();
        let text = TextEngine::shared_for_assets(&decoded, &assets);
        let mut delivery = self.host.runner().delivery().with_compat(&self.compat);
        updates.status_into(&mut delivery);
        updates.staged_stream_into(&mut delivery);
        delivery.seq = candidate.seq;
        delivery.staged = false;
        let kept = self.focus_place();
        let mut carried = self.host.carry();
        let data = self.prepare_logic(
            &candidate.plan,
            data,
            module.as_ref(),
            &text,
            &mut carried,
            &delivery,
            false,
        )?;
        let (mut host, error) = exact_runner::time::launching_with(
            exact_runner::time::Launch {
                preferences: Some(self.host.runner().viewport().preferences),
                time: Some(self.host.runner().wall_time()),
                place: Some(self.host.runner().place().clone()),
                page: Some(self.candidate_page()),
                ..exact_runner::time::Launch::NONE
            },
            || {
                Host::boot_candidate(
                    &candidate.plan,
                    data,
                    Box::new(Measurer(text.clone())),
                    self.viewport.0,
                    self.viewport.1,
                    Some(&carried),
                    Some(delivery),
                )
            },
        )?;
        if let Some(error) = error {
            return Err(HostError::Layout(error));
        }
        // The replacement keeps the session's budget from its own boot (LLP 1123 D6)
        if self.host.marks_acts() {
            host.mark_inputs();
        }
        self.restore_time(&mut host)?;
        let mut images = self.images.candidate(assets.clone());
        if !images.prepare_metadata(host.kernel(), &host.preorder(), Duration::from_secs(1)) {
            return Err(HostError::Layout(
                "selected image metadata did not finish preparing".into(),
            ));
        }
        if let Some(reason) = assets.take_refusal() {
            return Err(HostError::Asset(reason));
        }
        let shaders = self
            .surfaces
            .prepare_shaders(&self.compat, &assets)
            .map_err(HostError::Asset)?;
        let updates = self.updates.as_mut().unwrap();
        self.surfaces
            .activate_shaders(shaders, || {
                updates.commit_activation(candidate.entry, candidate.seq)
            })
            .map_err(HostError::Asset)?;
        self.updates.as_mut().unwrap().boot_started();
        // The reader's next drawing blesses the generation now counted.
        self.blessed = false;
        let faults = self.host.runner().faults().clone();
        host.install_presence();
        self.host = host;
        self.host.runner_mut().share_faults(&faults);
        // The old executor lets go of everything, then says which uploads had
        // begun to go out; the rest never left (LLP 1016.000 D10).
        self.executor.forget(|_| false);
        let started = self.executor.let_go_started(|_| false);
        self.executor = self.host.executor_with(self.start_executor);
        self.host.runner_mut().uploads_started(&started);
        self.replaced();
        if self.display.new_session() {
            self.painted = false;
        }
        self.activation_failed = None;
        self.module = module;
        self.text = text.clone();
        self.brush.text = text;
        self.assets = assets;
        images.enable_decode();
        images.fit(self.viewport, self.brush.scale);
        self.images = images;
        self.packages_publish_to_images();
        self.restore_focus(kept);
        self.pointer = None;
        // The reader opens sounds, videos and pages by path: it resolves
        // them again under the generation now running (LLP 1030.006 D1).
        crate::delivery::set_reader_root(candidate_dir.clone());
        self.request(super::Request::Assets(
            candidate_dir
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
        ));
        self.host.log("exact update: activated the staged bundle");
        // The update is the newest candidate: one that waited does not apply.
        self.supersede();
        self.sync_delivery();
        self.after_commit();
        Ok(true)
    }

    /// Commit changed store facts to the delivery resource (LLP 1030 D7).
    pub(super) fn sync_delivery(&mut self) {
        let Some(u) = &self.updates else {
            return;
        };
        let mut delivery = self.host.runner().delivery().clone();
        u.status_into(&mut delivery);
        if delivery == *self.host.runner().delivery() {
            return;
        }
        if let Some(e) = self.host.set_delivery(delivery) {
            eprintln!("exact: {e}");
        }
        if let Some(e) = self.after_commit() {
            eprintln!("exact: {e}");
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::delivery::{Selection, Store};
    use exact_runner::{DataError, Value};
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct FirstFacts(Arc<Mutex<Option<Vec<Value>>>>);

    impl DataSource for FirstFacts {
        fn query(&mut self, name: &str, args: &[Value]) -> Result<Value, DataError> {
            assert_eq!(name, "record");
            self.0.lock().unwrap().get_or_insert_with(|| args.to_vec());
            Ok(Value::Number(1.0))
        }

        fn replacement(&self, _: &[u8], _: &str, _: Vec<u8>) -> Result<Self, DataError> {
            Ok(self.clone())
        }
    }

    fn candidate_plan() -> Vec<u8> {
        crate::test_plan(
            r#"shape Time
  epochAtZero: number
  utcOffset: number
  locale: string
  formatLocale: string
  timeZone: string
  seed: number
component App
  resource time = exactTime() as shape Time
  resource first = record(time.epochAtZero, time.utcOffset, time.locale, time.formatLocale, time.timeZone, time.seed, performanceNow()) as shape number
  view
    text `${first}`
"#,
        )
    }

    fn dated_presenter() -> (Presenter<FirstFacts>, FirstFacts) {
        let facts = FirstFacts::default();
        let (mut p, error) = Presenter::boot_with(
            &crate::test_plan("component App\n  view\n    text \"old\"\n"),
            facts.clone(),
            (100., 100.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        assert!(p.set_time(1_790_000_000_000.0, -240.0).is_none());
        assert!(p
            .set_place(&exact_runner::time::Place {
                locale: "fr-CA".into(),
                format_locale: "en-GB".into(),
                time_zone: "America/Toronto".into(),
                seed: 123_456_789.0,
            })
            .is_none());
        assert!(p.clock(1250.0).1.is_none());
        (p, facts)
    }

    fn assert_first_facts(facts: &FirstFacts) {
        assert_eq!(
            facts.0.lock().unwrap().as_deref(),
            Some(
                [
                    Value::Number(1_790_000_000_000.0),
                    Value::Number(-240.0),
                    Value::str("fr-CA"),
                    Value::str("en-GB"),
                    Value::str("America/Toronto"),
                    Value::Number(123_456_789.0),
                    Value::Number(1250.0),
                ]
                .as_slice()
            )
        );
    }

    #[test]
    fn development_candidate_first_settle_reads_launch_facts() {
        let (mut p, facts) = dated_presenter();
        assert!(
            p.reload(&candidate_plan(), facts.clone()).unwrap()
                == crate::presenter::ReloadResult::Applied(None)
        );
        assert_first_facts(&facts);
    }

    #[test]
    fn validation_candidate_first_settle_reads_launch_facts() {
        let (mut p, facts) = dated_presenter();
        p.painted = true;
        let mut carried = p.host.carry();
        p.prepare_logic(
            &candidate_plan(),
            facts.clone(),
            Some(&crate::delivery::Module {
                receipt: String::new(),
                bytes: Vec::new(),
            }),
            &p.text,
            &mut carried,
            p.host.runner().delivery(),
            false,
        )
        .unwrap();
        assert_first_facts(&facts);
    }

    #[test]
    fn update_candidate_first_settle_reads_launch_facts() {
        let (mut p, facts) = dated_presenter();
        p.set_updates(Some(Box::new(StagedPlan(candidate_plan().into()))));
        assert!(p.activate_update(facts.clone()).unwrap());
        assert_first_facts(&facts);
    }

    /// A store whose staged bundle is this plan.
    pub(in crate::presenter) struct StagedPlan(pub(in crate::presenter) Arc<[u8]>);

    impl Store for StagedPlan {
        fn prepare_selected(&mut self) -> Option<Selection> {
            None
        }
        fn boot_started(&mut self) {}
        fn entry_refused(&mut self, _: &str, _: &str) {}
        fn selection_corrupt(&mut self, _: &str) {}
        fn boot_succeeded(&mut self) {}
        fn take_note(&mut self) -> Option<String> {
            None
        }
        #[cfg(unix)]
        fn fd(&self) -> std::os::unix::io::RawFd {
            -1
        }
        fn check(&self, _: fn()) -> bool {
            false
        }
        fn take_line(&mut self) -> Option<String> {
            None
        }
        fn prepare_activation(&self) -> Result<Option<Selection>, String> {
            Ok(Some(Selection {
                entry: Some("new-paint-order".into()),
                seq: 1,
                plan: self.0.clone(),
                assets: Arc::new(|_| Ok(None)),
                names: Vec::new(),
                dir: None,
                verify_assets: Box::new(|| Ok(())),
            }))
        }
        fn commit_activation(&mut self, entry: Option<String>, seq: u64) -> Result<(), String> {
            assert_eq!(entry.as_deref(), Some("new-paint-order"));
            assert_eq!(seq, 1);
            Ok(())
        }
        fn staged_stream_into(&self, _: &mut exact_runner::Delivery) {}
        fn status_into(&self, _: &mut exact_runner::Delivery) {}
    }

    #[test]
    fn delivered_update_continues_the_epoch_and_recomputes_paint_ranks() {
        let source = r##"component Paint
  view
    box width=100 height=100
      box testId="red" position="absolute" z-index=0 width=100 height=100 background-color="#ff0000"
      box testId="blue" position="absolute" z-index=1 width=100 height=100 background-color="#0000ff"
"##;
        let old = contract::compile(source).unwrap().encode();
        let new = contract::compile(&source.replace("z-index=0", "z-index=2"))
            .unwrap()
            .encode();
        let (mut p, error) = Presenter::boot_with(
            &old,
            (),
            (100., 100.),
            1.,
            PathBuf::from(env!("CARGO_MANIFEST_DIR")),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        let id = |p: &Presenter<()>, name| {
            let k = p.host.kernel();
            k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
        };
        let pixel = |p: &mut Presenter<()>| {
            let frame = p.frame();
            let c = frame.pixel(50, 50).unwrap().demultiply();
            (c.red(), c.green(), c.blue())
        };
        assert_eq!(pixel(&mut p), (0, 0, 255));
        assert_eq!(p.hit(50., 50.), Some(id(&p, "blue")));
        let epoch = p.host.kernel().epoch();
        let passes = p.brush.rank_passes;
        assert_eq!(p.brush.paint_epoch, Some(epoch));
        p.set_updates(Some(Box::new(StagedPlan(new.into()))));
        assert!(p.activate_update(()).unwrap());
        assert!(
            p.host.kernel().epoch() > epoch,
            "replacement epochs continue"
        );
        assert_eq!(p.host.runner().generation(), 2);
        assert_eq!(
            pixel(&mut p),
            (255, 0, 0),
            "the delivered rank paints immediately"
        );
        assert_eq!(p.hit(50., 50.), Some(id(&p, "red")));
        assert_eq!(p.brush.rank_passes, passes + 1);
        // A host-only repaint at that epoch retains the new ranks.
        p.dirty = true;
        assert_eq!(pixel(&mut p), (255, 0, 0));
        assert_eq!(p.brush.rank_passes, passes + 1);
        assert!(p.reload(b"invalid plan", ()).is_err());
        assert_eq!(p.host.runner().generation(), 2);
        for generation in 3..=4 {
            let epoch = p.host.kernel().epoch();
            assert_eq!(
                p.reload(&old, ()).unwrap(),
                crate::presenter::ReloadResult::Applied(None)
            );
            assert_eq!(p.host.runner().generation(), generation);
            assert!(p.host.kernel().epoch() > epoch);
            assert_eq!(pixel(&mut p), (0, 0, 255));
        }
    }
}

#[cfg(test)]
#[path = "delivery_tests.rs"]
mod let_go_tests;
