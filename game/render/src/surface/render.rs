//! World advancement and GPU frame ownership.
use super::*;
use crate::hooks::budget::{preparing, FramePeriod};

pub(super) fn retain_primes<const ASSETS: bool>(
    render: &mut Option<(crate::renderer::RendererWithAssets<ASSETS>, Feed)>,
    placed: &mut crate::placed::Placements,
    retain: bool,
) {
    placed.attachments.retain_primes(retain);
    if let Some((renderer, feed)) = render {
        feed.retain_primes(retain);
        if let Some(skin) = &mut renderer.models.skinning {
            skin.retain_primes(retain);
        }
    }
}

impl<G: Game, P: Executor, const ASSETS: bool, H: crate::Hooks> Default
    for WorldSurface<G, P, ASSETS, H>
{
    fn default() -> Self {
        Self {
            sim: None,
            development_edits: true,
            pending_restore: None,
            placed: Default::default(),
            refusal: None,
            presentation: P::default(),
            hooks: H::default(),
            hook_clock: Default::default(),
            hook_poses: Default::default(),
            gpu_timing: None,
            encoded: None,
            render: None,
            format: None,
            payloads: Default::default(),
            device: false,
            device_assets_invalidated: false,
            storage_limit: 0,
            perf: Perf::default(),
            ready_work: None,
            trace: None,
            error: None,
            dirty: true,
            output_opaque: false,
            frame_ready: false,
            assets_dirty: false,
            models_seen: 0,
            asset_check: None,
            reported: false,
            generation: 0,
            picture: (0, false),
            seekable: true,
            audio_requested: false,
            hidden: false,
            interrupted: false,
            look: Default::default(),
            rung: None,
            resting: false,
            still: false,
            poll_input: false,
            draw_demand: None,
            trace_picture: None,
            idle_picture: None,
            idle_tick: None,
            samples: None,
            timing: Default::default(),
            scheduled_cap: Default::default(),
            waiting: Default::default(),
            held_back: false,
            #[cfg(not(target_arch = "wasm32"))]
            uploads: None,
        }
    }
}

/// Milliseconds a live frame spends preparing what the world does not
/// present, once its first frame is drawn.
const LATER_MS: f64 = 4.0;

/// Whether a live preparation may do work for what the world does not present
/// yet: none before the first frame, then [`LATER_MS`] of it.
struct Later {
    live: bool,
    first: bool,
    started: Option<Stamp>,
}
impl Later {
    fn new(live: bool, first: bool) -> Self {
        Self {
            live,
            first,
            started: None,
        }
    }
    fn allows(&mut self) -> bool {
        !self.first && self.started.get_or_insert_with(Stamp::now).elapsed() < LATER_MS
    }
}

struct Observer<'a, const ASSETS: bool> {
    render: &'a mut Option<(crate::renderer::RendererWithAssets<ASSETS>, Feed)>,
    placed: &'a mut crate::placed::Placements,
    perf: &'a mut Perf,
    trace: &'a mut Option<crate::trace::Trace>,
    error: &'a mut Option<SurfaceError>,
    hook_poses: &'a mut crate::hooks::Poses,
    measure: Option<Clock>,
    start: Option<Stamp>,
}

pub(super) fn observer<'a, const ASSETS: bool>(
    render: &'a mut Option<(crate::renderer::RendererWithAssets<ASSETS>, Feed)>,
    placed: &'a mut crate::placed::Placements,
    perf: &'a mut Perf,
    trace: &'a mut Option<crate::trace::Trace>,
    error: &'a mut Option<SurfaceError>,
    hook_poses: &'a mut crate::hooks::Poses,
    measure: Option<Clock>,
    start: Option<Stamp>,
) -> impl exact_game::TickObserver + 'a {
    Observer {
        render,
        placed,
        perf,
        trace,
        error,
        hook_poses,
        measure,
        start,
    }
}

impl<const ASSETS: bool> exact_game::TickObserver for Observer<'_, ASSETS> {
    fn before_tick(&mut self, left: u64) {
        // Long advances only time the last 240 ticks. A live frame stamps its first before the advance.
        if self.start.is_none() {
            self.start = (self.measure.is_some() && left <= 240).then(Stamp::now);
        }
    }

    fn after_tick(&mut self, world: &World, left: u32) {
        let live = self.measure == Some(Clock::Live);
        if let Some(start) = self.start.take() {
            let ms = start.elapsed();
            let hooks = self
                .render
                .as_mut()
                .and_then(|(r, _)| r.hook_metrics.as_deref_mut());
            self.perf.begin_cpu_sample(!live, hooks);
            self.perf.tick.push(ms);
            if live {
                if let Some(report) = &mut self.perf.reporting {
                    report.phases[0].push(ms);
                }
                if let Some(trace) = self.trace {
                    trace.times[0] += ms;
                }
            }
        }
        if left >= 2 {
            return;
        }
        if self.error.is_none() {
            self.hook_poses.sync(world);
            if let Err(e) = if ASSETS {
                self.placed.feed(world)
            } else {
                self.placed.feed_primitive(world)
            } {
                *self.error = Some(SurfaceError(e.to_string()));
            }
            if let Some((renderer, feed)) = self.render {
                if let Some(trace) = self.trace {
                    trace.feed(world);
                }
                let timing = (self.measure == Some(Clock::Seekable) && !self.perf.rendering)
                    .then(|| crate::perf::PipelineTiming::start(true));
                let upload = self.measure.is_some().then(Stamp::now);
                if let Err(e) = feed.feed(world, renderer) {
                    *self.error = Some(SurfaceError(e.to_string()));
                }
                if let Some(upload) = upload {
                    let ms = upload.elapsed();
                    self.perf.feed.push(ms);
                    if live {
                        if let Some(report) = &mut self.perf.reporting {
                            report.phases[1].push(ms);
                        }
                        if let Some(trace) = self.trace {
                            trace.times[1] += ms;
                        }
                    }
                }
                if let Some(timing) = timing {
                    drop(timing);
                    self.perf.keep_pipeline_time(true);
                }
            }
        }
        retain_primes(self.render, self.placed, true);
    }
}

impl<G: Game, P: Executor, const ASSETS: bool, H: crate::Hooks> WorldSurface<G, P, ASSETS, H> {
    /// Read the simulation after a successful bind.
    pub fn sim(&self) -> Option<&Sim<G>> {
        self.sim.as_ref()
    }
    /// Read presentation diagnostics owned by this canvas's render hooks.
    pub fn render_hooks(&self) -> &H {
        &self.hooks
    }
    fn ensure_renderer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        seekable: bool,
        already_released: bool,
    ) {
        if self.format == Some(format) && self.render.is_some() {
            return;
        }
        if self.render.is_some() {
            self.release_renderer();
        } else if !already_released {
            self.gpu_timing = None;
            self.hook_clock.reset();
            self.hooks.device_lost();
            self.ready_work = None;
        }
        let samples = self
            .sim
            .as_ref()
            .map_or(exact_game::SceneSamples::One, |sim| G::samples(sim.args()));
        self.perf.pipeline_ready = crate::perf::timing().then_some(0.);
        self.perf.pipeline_ready_seekable = seekable;
        self.render = Some((
            crate::renderer::RendererWithAssets::<ASSETS>::configured(
                device,
                queue,
                format,
                *self
                    .samples
                    .insert(crate::quality::samples(self.rung, samples)),
                G::DEPTH_PREPASS,
            )
            .with_matte_models(G::MATTE_MODELS),
            {
                let mut feed = Feed::default();
                feed.share_attachment_diagnostics(self.placed.attachments.diagnostics.clone());
                feed
            },
        ));
        self.format = Some(format);
        self.dirty = true;
    }
    /// `Surface::prepare_assets` under whatever pipeline timing is on.
    pub(super) fn prepare_now(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) {
        if !self.storage_fits(device) {
            return;
        }
        if !ASSETS {
            return;
        }
        let models = self.sim.as_ref().map(|s| s.world().model_revision());
        if models.is_some_and(|m| m != self.models_seen) {
            self.models_seen = models.unwrap();
            self.assets_dirty = true;
        }
        if !self.assets_dirty && self.format == Some(format) && !self.asset_work() {
            return;
        }
        let released =
            self.render.is_some() && self.format != Some(format) && self.release_renderer();
        let Some(sim) = &mut self.sim else { return };
        sim.refresh_presented();
        let mut textures = sim.take_textures();
        if self.render.is_none()
            && sim.presentation_models().next().is_none()
            && textures.is_empty()
        {
            self.assets_dirty = false;
            return;
        }
        if self.format != Some(format) {
            let seekable = if self.perf.rendering {
                !self.perf.live
            } else {
                self.seekable
            };
            self.ensure_renderer(device, queue, format, seekable, released);
        }
        let sim = self.sim.as_mut().unwrap();
        let (renderer, _feed) = self.render.as_mut().unwrap();
        let live = sim.presentation_assets().map(str::to_owned).collect();
        // Under the live clock what the world does not present (`Sim::presents`:
        // looks registered for later) waits for its first frame, then prepares
        // a few milliseconds a frame, and textures upload off this thread. Under
        // the agent's clock everything prepares here, now.
        let mut later = Later::new(!self.seekable, self.ready_work.is_none());
        self.held_back = false;
        // Accept deliveries before the sole compaction: live identical residents
        // may still be marked retired until preparation reactivates them.
        let mut prepared = Vec::new();
        for (name, model) in sim.presentation_models() {
            if later.live && !sim.is_prepared(name) && !sim.presents(name) && !later.allows() {
                self.held_back = true;
                continue;
            }
            let digest = *self
                .placed
                .attachments
                .model_digests
                .entry(name.to_owned())
                .or_insert_with(|| {
                    sim.model_identity(name)
                        .unwrap_or_else(|| crate::models::model_digest(model))
                });
            let result = renderer.prepare_model_digest(name, model, digest);
            prepared.push((name.to_owned(), result.map_err(|e| e.to_string())));
        }
        // Resident geometry is independent of draw readiness: a texture still in
        // flight hides the model but must not evict this pass's accepted bytes.
        let touched = prepared
            .iter()
            .filter(|(_, result)| result.is_ok())
            .map(|(name, _)| name.clone())
            .collect();
        for (name, result) in prepared {
            sim.asset_prepared(&name, result);
        }
        // Uploads that finished install first: under the agent's clock every one
        // sent, so an inline upload of a newer delivery below replaces them. A
        // name delivered again since its upload was sent (now in `textures` or
        // waiting) has that upload superseded first: its result, a failure
        // included, never reaches the world.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(uploads) = &mut self.uploads {
            for name in textures.keys().chain(self.waiting.keys()) {
                uploads.supersede(name);
            }
            for (name, result) in uploads.finished(!later.live) {
                // A name retired since it was sent has nothing to install; a
                // replacement of one already prepared does (`Uploads` keeps
                // only each name's latest delivery).
                if !sim.is_loaded(&name) {
                    continue;
                }
                let result = result.map(|written| {
                    if !renderer.reactivate_texture(&name, written.digest()) {
                        renderer.install_texture(&name, written);
                    }
                });
                sim.asset_prepared(&name, result);
            }
        }
        // What waits is reconsidered every time, under the presentation and
        // the clock as they are now; a newer delivery of a waiting name replaces it.
        let mut waited = std::mem::take(&mut self.waiting);
        waited.append(&mut textures);
        textures = waited;
        #[cfg(not(target_arch = "wasm32"))]
        if later.live && self.uploads.is_none() {
            self.uploads = crate::models::Uploads::new(device, queue);
        }
        for (name, texture) in textures {
            let presented = sim.presents(&name);
            if later.live && later.first && !presented {
                self.waiting.insert(name, texture);
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            let (name, texture) = match self.uploads.as_mut().filter(|_| later.live) {
                Some(uploads) => match uploads.send(name, texture) {
                    Ok(()) => continue,
                    Err(back) => back,
                },
                None => (name, texture),
            };
            if later.live && !presented && !later.allows() {
                self.waiting.insert(name, texture);
                continue;
            }
            let result = renderer
                .add_texture(&name, &texture)
                .map_err(|e| e.to_string());
            sim.asset_prepared(&name, result);
        }
        // Closure acceptance can reactivate an identical resident model without
        // uploading it. Publish that activity before compaction considers it.
        for (name, model) in &mut renderer.models.loaded {
            let active = sim.model_prepared(name);
            if model.active != active {
                model.active = active;
                renderer.models.revision += 1;
            }
        }
        if renderer.retired_bytes(&live) > RETIRED_BUDGET {
            renderer.compact_assets(&live, &touched);
        }
        self.finish_restore();
        self.assets_dirty = false;
        self.dirty = true;
    }
    pub(super) fn render_frame(
        &mut self,
        frame: &Frame,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        (target, format): (&wgpu::TextureView, wgpu::TextureFormat),
        scale_before: f32,
    ) -> bool {
        let period = if H::ENABLED && H::ALLOWANCE > 0 && !frame.seekable {
            FramePeriod::new(
                frame.period_ms,
                self.timing.interval_ms,
                self.scheduled_cap.get(),
            )
        } else {
            None
        };
        let frame_start = period.map(|_| Stamp::now());
        let measure = self.perf.measure_frame;
        self.frame_ready = false;
        self.draw_demand = None;
        if !self.storage_fits(device) {
            return false;
        }
        self.reported = false;
        if self.error.is_some() {
            return false;
        }
        self.device = true;
        if let Some(sim) = &self.sim {
            if self.picture.0 != sim.picture_generation() {
                self.picture = (sim.picture_generation(), true);
                self.ready_work = None;
                self.assets_dirty = true;
            }
            if self.generation != sim.generation() {
                self.generation = sim.generation();
                self.dirty = true;
            }
        }
        self.prepare_assets(device, queue, format);
        let asset_work = self.asset_work();
        let Some(sim) = &mut self.sim else {
            return false;
        };
        let drawable = frame.width.is_finite()
            && frame.height.is_finite()
            && frame.width > 0.0
            && frame.height > 0.0
            && frame.scale.is_finite()
            && frame.scale > 0.0;
        if !frame.now_ms.is_finite() {
            return true;
        }
        // The host's display period: the live scheduler looks ahead by it.
        sim.frame_period(frame.period_ms);
        // The first frame after a rest: the idle time runs no ticks.
        let mut rest_ms = 0.0;
        if std::mem::take(&mut self.resting) && !frame.seekable {
            self.perf.submitted_live = None;
            sim.wake(frame.now_ms);
            rest_ms = self
                .perf
                .record_gap(sim.take_live_gap(), sim.picture_generation())
                .idle_ms;
            // What woke it may change the pose: rest again only after it draws.
            self.idle_tick = None;
        }
        if !drawable {
            if frame.seekable {
                sim.advance_observed(
                    frame.now_ms,
                    Clock::Seekable,
                    observer(
                        &mut self.render,
                        &mut self.placed,
                        &mut self.perf,
                        &mut self.trace,
                        &mut self.error,
                        &mut self.hook_poses,
                        measure.then_some(Clock::Seekable),
                        None,
                    ),
                );
            }
            self.presentation
                .sync_sim(sim, !G::paused(sim.args()), frame.seekable);
            self.dirty = true;
            return self.error.is_none();
        }
        if sim.is_loading() {
            sim.advance(
                frame.now_ms,
                if frame.seekable {
                    Clock::Seekable
                } else {
                    Clock::Live
                },
            );
            return sim.assets_pending();
        }
        // After a live first frame no frame waits: an entity whose model is not
        // ready keeps its previous look (#90), and the world keeps ticking.
        let ready = if self.seekable {
            sim.device_assets_ready()
        } else if self.ready_work.is_some() {
            true
        } else {
            sim.refresh_presented();
            sim.presented_assets_ready()
        };
        // A new picture's live frames tick whatever its assets: readiness
        // permits ticks and leaves pausing to the app (`rules/DEFERRED.md`,
        // #905). Only its encoding waits, after the ticks below.
        if ASSETS && !ready && (self.seekable || !self.picture.1) {
            return sim.assets_pending() || asset_work;
        }
        // A new world's first size runs `Game::first_frame`: this frame shows it.
        if sim.viewport(frame.width, frame.height) {
            self.dirty = true;
        }
        self.look.points = (frame.width, frame.height);
        self.look.held = Some(*frame);
        if self.format != Some(format) {
            self.ensure_renderer(device, queue, format, frame.seekable, false);
        }
        let sim = self.sim.as_mut().unwrap();
        if ASSETS {
            if let Some((renderer, _)) = &mut self.render {
                for (name, model) in &mut renderer.models.loaded {
                    let active = sim.model_prepared(name);
                    if model.active != active {
                        model.active = active;
                        renderer.models.revision += 1;
                        self.dirty = true;
                    }
                }
            }
        }
        // Buffers sized for `Game::PREPARE` before the instances that need them.
        if ASSETS && !G::PREPARE.is_empty() {
            if let Some((renderer, _)) = &mut self.render {
                if renderer.reserve_prepared(G::PREPARE) {
                    renderer.models.revision += 1;
                    self.dirty = true;
                }
            }
        }
        // Seed setup/current state before running ticks; no origin streak on frame one.
        if self.dirty {
            if let Some(trace) = &mut self.trace {
                trace.feed(sim.world());
            }
            if let Err(e) = if ASSETS {
                self.placed.feed(sim.world())
            } else {
                self.placed.feed_primitive(sim.world())
            } {
                self.error = Some(SurfaceError(e.to_string()));
                return false;
            }
            let (renderer, feed) = self.render.as_mut().unwrap();
            if let Err(e) = feed.feed(sim.world(), renderer) {
                self.error = Some(SurfaceError(e.to_string()));
                return false;
            }
        }
        // The dirty feed seeds histories; the final observer feed may replace it.
        retain_primes(&mut self.render, &mut self.placed, true);
        self.perf.pixels = frame.pixels();
        self.perf.frame(frame.now_ms, frame.seekable);
        let clock = if frame.seekable {
            Clock::Seekable
        } else {
            Clock::Live
        };
        let picture = sim.picture_generation();
        // Presentation owed and input stamping before a live frame's first tick are that tick's work.
        let first = (measure
            && clock == Clock::Live
            && (1..=240).contains(&sim.ticks_due(frame.now_ms, Clock::Live)))
        .then(Stamp::now);
        let ticks = sim.advance_observed(
            frame.now_ms,
            clock,
            observer(
                &mut self.render,
                &mut self.placed,
                &mut self.perf,
                &mut self.trace,
                &mut self.error,
                &mut self.hook_poses,
                measure.then_some(clock),
                first,
            ),
        );
        self.presentation
            .sync_sim(sim, !G::paused(sim.args()), frame.seekable);
        let mut gap = self.perf.record_gap(sim.take_live_gap(), picture);
        gap.idle_ms += rest_ms;
        crate::perf::warn_catch_up(self.perf.record_ticks::<G>(frame, ticks, gap));
        if self.error.is_some() {
            return false;
        }
        // A tick can replace the picture. It is not presented from here on;
        // prepare its shown assets before encoding.
        if self.picture.0 != sim.picture_generation() {
            self.picture = (sim.picture_generation(), true);
            self.ready_work = None;
            self.assets_dirty = true;
            return true;
        }
        // A picture awaiting its first complete frame encodes only once what
        // these ticks show is delivered and prepared; until then the frame
        // draws nothing and `presented` stays false.
        if ASSETS && self.picture.1 && {
            sim.refresh_presented();
            !sim.presented_assets_resident()
        } {
            self.assets_dirty = true;
            return true;
        }
        let (renderer, feed) = self.render.as_mut().unwrap();
        let start = measure.then(Stamp::now);
        self.hook_poses.track(self.hooks.entities(), sim.world());
        self.hook_poses.sync(sim.world());
        let mut hook_time = if H::ENABLED {
            self.hook_clock.frame(
                frame,
                &self.timing,
                sim.world().presentation_generation(),
                G::paused(sim.args()),
            )
        } else {
            crate::HookTime::default()
        };
        if H::ENABLED && H::ALLOWANCE > 0 {
            self.hook_clock
                .budget
                .get_or_insert_with(Box::default)
                .frame(
                    &mut hook_time,
                    frame.now_ms,
                    H::ALLOWANCE,
                    period,
                    frame_start,
                );
        }
        // The agent's armed timing keeps samples a snapshot's does not: arming
        // replaces the snapshot's, and with neither there is none.
        let armed = self.perf.armed();
        if !(armed || self.perf.reporting.is_some())
            || (armed && self.gpu_timing.as_ref().is_some_and(|t| !t.armed()))
        {
            self.gpu_timing = None;
        }
        if feed.mouse_look() {
            feed.unshown_motion(sim.unshown_motion());
        }
        let pointer = feed.pointer_pan().and_then(|id| sim.frame_pointer(id));
        feed.pointer_sample(pointer);
        if let Some(trace) = &mut self.trace {
            trace.pointer = pointer;
        }
        let mut input = feed.frame_pixels(sim.world(), sim.alpha(), (frame.width, frame.height));
        renderer.rung = self.rung.map_or(crate::GpuTier::High, |rung| rung.level);
        if let Some(rung) = self.rung {
            let authored = sim.world().try_resource::<exact_game::Shadows>().is_some();
            rung.clamp(&mut input, authored);
            renderer.set_water_effects(rung.water_effects());
        }
        // Every pixel the renderer stores has alpha one: each clear of the
        // output stores one, opaque draws write one, and every blend composes
        // alpha OVER, which keeps a destination alpha of one at one (tests
        // `every_output_pixel_stores_alpha_one`). Hooks can write any alpha.
        self.output_opaque = !H::ENABLED;
        self.perf.lights(input.lights.len(), input.lights_dropped);
        input.headroom = frame.headroom;
        // Armed perf adds asynchronous pass timings and per-view culling counts.
        // A snapshot's reader adds the pass timings alone (`gpuMs`).
        let armed = self.perf.armed();
        if armed || self.perf.reporting.is_some() {
            if armed {
                renderer.count_culled(true);
            }
            if self.gpu_timing.is_none() {
                self.gpu_timing = crate::hooks::gpu_timing::GpuTiming::new(device, queue, armed);
                if H::ENABLED && armed && self.gpu_timing.is_some() {
                    renderer
                        .hook_metrics
                        .get_or_insert_with(Default::default)
                        .engine
                        .buffers += crate::hooks::gpu_timing::GpuTiming::BUFFERS;
                }
            }
            if H::ENABLED && armed {
                renderer
                    .hook_metrics
                    .get_or_insert_with(Default::default)
                    .arm(false);
            }
            if let Some(timing) = &mut self.gpu_timing {
                timing.poll(device, queue);
                input.timestamps = timing.query();
            }
        }
        self.placed
            .frame(&input, exact_game::Vec2::new(frame.width, frame.height));
        #[cfg(not(target_arch = "wasm32"))]
        renderer
            .quads
            .children(&renderer.device, &renderer.queue, &self.placed);
        let polling = self.poll_input && !frame.seekable;
        let check_world = !frame.seekable && (polling || !sim.input_pending());
        let demand = check_world.then(|| sim.render_demand()).flatten();
        let idle_world = check_world && demand.is_none();
        let idle_input = polling && idle_world;
        if self.poll_input && H::ENABLED {
            if idle_input || G::paused(sim.args()) {
                renderer
                    .idle_hook_reads
                    .get_or_insert_with(Default::default);
            } else {
                renderer.idle_hook_reads = None;
            }
        }
        let direct_frames = renderer.direct_frames;
        let encoded = renderer.encode_hooked(
            encoder,
            target,
            frame.pixels(),
            &input,
            &mut self.hooks,
            Some(sim.world()),
            hook_time,
            &self.hook_poses,
            measure.then_some((&mut self.perf, frame.seekable)),
        );
        if let Some(end) = hook_time.deadline.map(|_| Stamp::now()) {
            if let Some(prepare) = renderer
                .hook_metrics
                .as_mut()
                .and_then(|m| m.prepare_budget.take())
            {
                let budget = self.hook_clock.budget.as_mut().unwrap();
                budget.record(prepare.remaining_ms);
                if encoded.is_ok() {
                    budget.finish(prepare.end.elapsed_at(end));
                }
            }
        }
        self.perf.stats = match encoded {
            Ok(stats) => stats,
            Err(error) => {
                self.error = Some(SurfaceError(error.to_string()));
                return false;
            }
        };
        self.hook_poses.track(self.hooks.entities(), sim.world());
        let pipeline = if measure {
            self.perf
                .begin_cpu_sample(frame.seekable, renderer.hook_metrics.as_deref_mut());
            let pipeline = self.perf.frame_pipeline_time(frame.seekable);
            self.perf.pipeline.push(pipeline);
            pipeline
        } else {
            0.
        };
        if !measure || self.perf.pipeline_ready_seekable != frame.seekable {
            self.perf.pipeline_ready = None;
        }
        if let Some(ms) = &mut self.perf.pipeline_ready {
            *ms += pipeline;
        }
        if !self.hooks.needs().contains(crate::Needs::PENDING)
            && self.hooks.error().is_none()
            && self.ready_work.is_none()
        {
            let pipeline_ms = self
                .perf
                .pipeline_ready
                .map_or("untimed".into(), |ms| format!("{ms:.1}"));
            eprintln!(
                "game renderer first frame encoded: {}x{} pipelines={} pipeline_ms={pipeline_ms} direct={} f16={}",
                frame.pixels().0,
                frame.pixels().1,
                renderer.residency_work().pipeline_creations,
                self.perf.stats.direct_frames > direct_frames,
                renderer.pipelines.half
            );
            self.ready_work = Some(renderer.residency_work());
            self.picture.1 = false;
        }
        self.frame_ready =
            !self.hooks.needs().contains(crate::Needs::PENDING) && self.hooks.error().is_none();
        if let Some(start) = start {
            let ms = start.elapsed();
            self.perf.encode.push(ms);
            if !frame.seekable {
                if let Some(report) = &mut self.perf.reporting {
                    report.phases[2].push(ms);
                }
                if let Some(trace) = &mut self.trace {
                    trace.times[2] = ms;
                }
            }
        }
        if let Some(trace) = &mut self.trace {
            trace.projection[..16]
                .copy_from_slice(&(input.proj * input.view).to_cols_array().map(f64::from));
            let (width, height) = frame.pixels();
            trace.projection[16] = f64::from(width);
            trace.projection[17] = f64::from(height);
            trace.frame(
                frame.now_ms,
                sim.alpha(),
                ticks,
                input.camera_position.to_array().map(f64::from),
                trace.times,
            );
            trace.times = [0.; 3];
        }
        // Timed once submitted (`submitted`): the module submits the frame.
        self.encoded = Some(renderer.timed.get());
        if self.perf.armed() {
            self.perf.culled = renderer.culled();
            self.perf.culled_triangles = renderer.culled_triangles();
        }
        let wants = !G::paused(sim.args()) || ticks != 0;
        retain_primes(&mut self.render, &mut self.placed, false);
        self.dirty = false;
        // At rest once idle at two ticks: this frame drew between idle poses.
        let rests = if idle_world {
            let tick = sim.world().tick();
            tick > *self.idle_tick.get_or_insert(tick)
        } else {
            self.idle_tick = None;
            false
        };
        let scale_after = crate::quality::effective_scale(
            self.rung,
            G::render_scale(sim.args()),
            self.hooks.render_scale(),
        );
        let scale_changed = H::ENABLED && scale_after != scale_before;
        let needs = self.hooks.needs();
        let hooks = needs.contains(crate::Needs::ANIMATE)
            || preparing(needs, frame.seekable)
            || scale_changed;
        self.resting = rests && !hooks && !asset_work && !sim.input_pending();
        if self.resting {
            self.perf.submitted_live = None;
        }
        self.draw_demand = if !frame.seekable && wants && !rests {
            demand.or(idle_world.then_some("settling"))
        } else if asset_work {
            Some("asset-work")
        } else if scale_changed {
            Some("hook-render-scale")
        } else {
            None
        };
        (wants && !rests) || hooks || asset_work
    }

    /// Live asset work left for later frames: textures waiting for the first
    /// frame or the frame's budget, uploads on the worker, models held back.
    pub(super) fn asset_work(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self
            .uploads
            .as_ref()
            .is_some_and(crate::models::Uploads::busy)
        {
            return true;
        }
        self.held_back || !self.waiting.is_empty()
    }

    pub(super) fn tick_resting_input(
        &mut self,
        now_ms: f64,
        period_ms: f64,
    ) -> std::task::Poll<bool> {
        use std::task::Poll::{Pending, Ready};
        if !self.still || self.seekable || self.dirty || self.error.is_some() || !now_ms.is_finite()
        {
            return Ready(true);
        }
        let Some(sim) = &mut self.sim else {
            return Ready(true);
        };
        if !G::paused(sim.args()) && sim.input_pending() {
            sim.frame_period(period_ms);
            if std::mem::take(&mut self.resting) {
                sim.wake(now_ms);
            }
            self.advance_live(now_ms, period_ms);
        }
        let sim = self.sim.as_ref().unwrap();
        let Some((renderer, feed)) = &self.render else {
            return Ready(true);
        };
        let world = sim.world();
        let needs = self.hooks.needs();
        let hook_unchanged = !H::ENABLED
            || renderer
                .idle_hook_reads
                .as_ref()
                .is_some_and(|reads| reads.borrow().iter().all(|read| !read.changed(world)));
        self.draw_demand = if G::paused(sim.args()) {
            None
        } else {
            sim.render_demand()
        };
        if self.draw_demand.is_none()
            && self
                .idle_picture
                .as_ref()
                .is_some_and(|drawn| *drawn == feed.idle_picture(world))
            && hook_unchanged
            && !needs.contains(crate::Needs::ANIMATE)
            && !preparing(needs, false)
            && self.error.is_none()
            && self.generation == sim.generation()
            && self.picture.0 == sim.picture_generation()
            && (!ASSETS || self.models_seen == world.model_revision())
        {
            if !G::paused(sim.args()) && sim.input_pending() {
                return Pending;
            }
            self.resting = true;
            return Ready(false);
        }
        self.resting = false;
        self.idle_tick = None;
        Ready(true)
    }

    pub(super) fn remember_traced_picture(&mut self, traced: bool) {
        if !traced {
            self.trace_picture = None;
            return;
        }
        if let (Some(sim), Some((_, feed))) = (&self.sim, &self.render) {
            let next = feed.idle_picture(sim.world());
            if let Some(previous) = &mut self.trace_picture {
                **previous = next;
            } else {
                self.trace_picture = Some(Box::new(next));
            }
        }
    }

    pub(super) fn describe_draw(&self, input_poll: bool, record: &mut dyn FnMut(&str)) {
        if let Some(why) = self.draw_demand {
            record(why);
        }
        let needs = self.hooks.needs();
        if needs.contains(crate::Needs::ANIMATE) {
            record("hook-animation");
        }
        if preparing(needs, self.seekable) {
            record("hook-pending");
        }
        let Some(sim) = &self.sim else { return };
        if sim.input_pending() {
            record("input-queued");
        }
        if self.generation != sim.generation() || self.picture.0 != sim.picture_generation() {
            record("world-replaced");
        }
        if ASSETS && self.models_seen != sim.world().model_revision() {
            record("assets");
        }
        if let Some((renderer, feed)) = &self.render {
            if let Some(old) = self.idle_picture.as_ref().or(self.trace_picture.as_deref()) {
                old.changed_storages(&feed.idle_picture(sim.world()), record);
            }
            if let Some(reads) = renderer.idle_hook_reads.as_ref().filter(|_| input_poll) {
                for read in reads.borrow().iter().filter(|r| r.changed(sim.world())) {
                    record(&format!("hook:{}", read.name));
                }
            }
        }
    }

    /// A display frame the module does not render: run the ticks due by
    /// `frame` and feed them, as the next `render_frame` would. At 256,000
    /// moving cubes on a Pixel 5 a tick and its upload take 8 ms, so a frame
    /// that waited for the GPU and then ran two missed its display frame too.
    /// Only for a plain live frame with nothing pending first: a frame to
    /// seed, assets, hooks.
    pub(super) fn advance_frame(&mut self, frame: &Frame) {
        if H::ENABLED
            || self.dirty
            || self.error.is_some()
            || frame.seekable
            || self.render.is_none()
        {
            return;
        }
        let Some(sim) = &mut self.sim else {
            return;
        };
        if !frame.now_ms.is_finite()
            || sim.is_loading()
            || (ASSETS && self.ready_work.is_none())
            || self.generation != sim.world().presentation_generation()
        {
            return;
        }
        let due = sim.ticks_due(frame.now_ms, Clock::Live);
        if due == 0 {
            return;
        }
        sim.frame_period(frame.period_ms);
        self.advance_live(frame.now_ms, frame.period_ms);
    }

    fn advance_live(&mut self, now_ms: f64, period_ms: f64) {
        let sim = self.sim.as_mut().unwrap();
        let picture = sim.picture_generation();
        let first = (1..=240)
            .contains(&sim.ticks_due(now_ms, Clock::Live))
            .then(Stamp::now);
        let ticks = sim.advance_observed(
            now_ms,
            Clock::Live,
            observer(
                &mut self.render,
                &mut self.placed,
                &mut self.perf,
                &mut self.trace,
                &mut self.error,
                &mut self.hook_poses,
                Some(Clock::Live),
                first,
            ),
        );
        let gap = self.perf.record_gap(sim.take_live_gap(), picture);
        crate::perf::warn_catch_up(self.perf.record_overload::<G>(period_ms, ticks, gap));
        self.presentation
            .sync_sim(sim, !G::paused(sim.args()), false);
    }

    /// The module submitted the frame `render_frame` encoded: map its
    /// readbacks and start its pass timings.
    pub(super) fn frame_submitted(&mut self) {
        let Some(timed) = self.encoded.take() else {
            return;
        };
        self.perf.submitted_live = self.sim.as_ref().and_then(|sim| {
            (self.perf.live && !self.hidden && !self.resting && !G::paused(sim.args()))
                .then(|| sim.picture_generation())
        });
        let Some((renderer, _)) = &mut self.render else {
            return;
        };
        renderer.submitted();
        if let Some(report) = &mut self.perf.reporting {
            report.submitted();
        }
        // `Game::PREPARE`'s pipelines, after the frame that sets their keys is
        // on its way: their time counts in the next frame's `pipelineMs`.
        if ASSETS && !G::PREPARE.is_empty() && self.ready_work.is_some() {
            let _timing = crate::perf::PipelineTiming::start(self.perf.measure_frame);
            renderer.warm_prepared(G::PREPARE);
            self.perf.keep_pipeline_time(!self.perf.live);
        }
        let frame = self.sim.as_mut().map_or(0, Sim::trace_frame);
        if let Some(timing) = &mut self.gpu_timing {
            timing.submitted(&renderer.queue, timed, frame);
        }
    }
}

pub(super) fn append_trace(
    out: &mut String,
    mut events: String,
    timing: Option<&crate::hooks::gpu_timing::GpuTiming>,
) {
    events.pop();
    if let Some(timing) = timing {
        let gpu = timing.trace_json();
        if gpu.len() > 2 {
            if events.len() > 1 {
                events.push(',');
            }
            events.push_str(&gpu[1..gpu.len() - 1]);
        }
    }
    events.push(']');
    out.push_str(",\"traceEvents\":");
    out.push_str(&events);
}
