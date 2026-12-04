//! One submit per tick (LLP 1009 D7): every canvas the host renders records
//! its commands into an encoder of its own (a [`Recording`]), and
//! [`Module::flush`] submits them all at once and then presents each
//! canvas's drawable.
//!
//! On Metal a submit commits wgpu's pending writes and the frame's commands,
//! and each present commits one more command buffer: three per canvas when
//! each submitted alone, two plus one per canvas here. Any other call that
//! touches a canvas already in the open frame flushes it first, so what a
//! host sees about that canvas is what it saw with a submit per render.

use crate::{shaders, Frame, Module, SurfaceError};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// Draw the retained canvas layer of a composed window, or erase an empty one.
#[cfg(any(windows, test))]
pub(crate) fn render_scene(
    surface: Option<&mut (dyn crate::Surface + 'static)>,
    gpu: &crate::Gpu,
    frame: &Frame,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
) -> bool {
    if let Some(surface) = surface.filter(|s| !s.is_empty()) {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        surface.prepare_assets(&gpu.device, &gpu.queue, format);
        surface.render(frame, &gpu.device, &gpu.queue, encoder, target, format)
    } else {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("empty canvas layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        false
    }
}

/// The canvases rendered since the last submit, with their commands.
#[derive(Default)]
pub(crate) struct Open {
    canvases: Vec<Rendered>,
}

/// One canvas's commands for a frame, recorded inside a validation error
/// scope that stays open through `finish`: wgpu validates a pass only when
/// its encoder finishes, and without a scope the error reaches the device's
/// uncaptured-error handler, whose default aborts the process. A canvas whose
/// commands fail validation is refused alone, which is why each canvas has
/// an encoder of its own: in a shared one, its error would invalidate every
/// canvas's commands and could not be told apart. On Metal this costs no
/// command buffer, since each pass already commits one.
///
/// On the web the scope is left out: its pop resolves only once the
/// browser's event loop turns, which [`crate::block_on`] cannot wait for.
/// WebGPU never aborts on an error, and the module's uncaptured-error handler
/// keeps it for the next flush ([`Module::set_gpu`]).
pub(crate) struct Recording {
    pub(crate) encoder: wgpu::CommandEncoder,
    #[cfg(not(target_arch = "wasm32"))]
    scope: wgpu::ErrorScopeGuard,
}

impl Recording {
    pub(crate) fn begin(device: &wgpu::Device) -> Recording {
        #[cfg(not(target_arch = "wasm32"))]
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        Recording {
            encoder: device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("exact canvas"),
            }),
            #[cfg(not(target_arch = "wasm32"))]
            scope,
        }
    }

    /// The commands, or the validation error that refuses them: submitting
    /// invalid commands is another error.
    pub(crate) fn finish(self) -> Result<wgpu::CommandBuffer, String> {
        let commands = self.encoder.finish();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(error) = crate::block_on(self.scope.pop()) {
            return Err(error.to_string());
        }
        Ok(commands)
    }
}

/// A canvas rendered into the open frame.
struct Rendered {
    id: u32,
    /// What it recorded, until the submit.
    commands: Option<wgpu::CommandBuffer>,
    /// Validation refused what it recorded: nothing of it is submitted.
    refused: bool,
    complete: bool,
    /// The surface drew a complete frame of its picture (`frame_ready`),
    /// which `complete` cannot say on the web, where every frame is shown.
    drawn: bool,
    /// Its drawable, presented after the submit; `None` when the surface
    /// failed after recording — then only kept alive until the submit, since
    /// the recorded commands still name its texture, and discarded.
    texture: Option<wgpu::SurfaceTexture>,
    /// Kept alive, unpresented, until after the submit.
    failed: Option<wgpu::SurfaceTexture>,
    /// Ask for its next drawable off the presenter's thread once presented.
    request: bool,
    /// The buffer it rendered into, for a canvas without a window
    /// (`crate::buffers`), and whether the frame is published once the
    /// submit's work is done; the buffer is busy until then either way.
    buffer: Option<(usize, bool)>,
}

impl Module {
    /// Whether `id` rendered into the frame not yet submitted.
    fn in_open_frame(&self, id: u32) -> bool {
        self.open
            .as_ref()
            .is_some_and(|o| o.canvases.iter().any(|c| c.id == id))
    }

    /// Whether `id`'s last render drew into the frame not yet submitted. A render that went without
    /// a drawable, or whose drawable request timed out or found its window occluded, drew nothing.
    pub fn drew(&self, id: u32) -> bool {
        self.in_open_frame(id)
    }

    /// Flush the open frame when `id` is in it: a call about that canvas
    /// sees it submitted and its present issued (on Android, perhaps still
    /// queued on the canvas's acquiring thread), as without batching.
    pub(crate) fn settle(&mut self, id: u32) {
        if self.in_open_frame(id) {
            self.flush();
        }
    }

    /// The canvas's raster relative to its device pixels: the surface's
    /// `render_scale` when finite in (0, 1], else 1. A host sizing the
    /// drawable itself (a web canvas's backing store) multiplies by it.
    pub fn render_scale(&self, id: u32) -> f32 {
        let scale = self
            .instances
            .get(&id)
            .map_or(1.0, |inst| inst.surface.render_scale());
        if scale.is_finite() && scale > 0.0 && scale <= 1.0 {
            scale
        } else {
            1.0
        }
    }

    /// Record one frame for a canvas at the given size into the open frame;
    /// returns whether the surface wants another. None with no error means no
    /// device/target. Nothing happens before the first bind. Nothing reaches
    /// the screen until [`Module::flush`].
    pub fn render(&mut self, id: u32, frame: &Frame) -> Option<bool> {
        if let Some(error) = self.refused_instance(id) {
            return self.fail(error);
        }
        self.check_device();
        // A canvas renders once per frame: a second render submits the first.
        self.settle(id);
        let scale = self.render_scale(id);
        let timing = self.timing(id, frame.now_ms);
        let Some(inst) = self.instances.get_mut(&id) else {
            return self.fail("no such canvas");
        };
        let frame = &Frame {
            scale: frame.scale * scale,
            ..*frame
        };
        let (w, h) = frame.pixels();
        let gpu = self.gpu.as_ref()?;
        if !inst.bound {
            return Some(false);
        }
        if inst.surface.is_empty() {
            let had_wake = inst.wake.take();
            if inst.surface.is_empty() {
                inst.held = None;
                #[cfg(not(target_arch = "wasm32"))]
                {
                    inst.scratch = None;
                }
                inst.input_dirty = inst.surface.input_pending();
                inst.dirty = false;
                #[cfg(exact_android_draw_trace)]
                inst.draw_trace.empty();
                inst.drain();
                return Some(inst.wake.is_woken());
            }
            if had_wake {
                inst.wake.rearm();
            }
        }
        #[cfg(exact_android_draw_trace)]
        inst.draw_trace.attempt();
        #[cfg(target_os = "android")]
        if inst.ring.is_some() {
            return self.render_to_buffer(id, frame);
        }
        let target = inst.presentation.as_ref()?;
        let config = inst.config.as_mut()?;
        let alpha = crate::target::alpha_mode(inst.surface.opaque(), &inst.alpha_modes);
        if config.alpha_mode != alpha || config.width != w || config.height != h {
            #[cfg(not(target_arch = "wasm32"))]
            if !inst.acquire.reconfigure() {
                return Some(true);
            }
            inst.held = None;
            let alpha_changed = config.alpha_mode != alpha;
            config.alpha_mode = alpha;
            config.width = w;
            config.height = h;
            crate::swapchains(|| target.configure(&gpu.device, config));
            if alpha_changed {
                let destination = crate::ColorTarget::of(config);
                if let Err(e) = inst.set_color_target(destination) {
                    self.error = e.0;
                    return None;
                }
            }
        }
        let target = inst.presentation.as_ref()?;
        let config = inst.config.as_ref()?;
        let format = crate::view_format(config);
        #[cfg(not(target_arch = "wasm32"))]
        let sampleable = self.frame_samples && config.usage.contains(wgpu::TextureUsages::COPY_SRC);
        inst.surface.prepare_assets(&gpu.device, &gpu.queue, format);
        // Off the presenter's thread unless the clock is the agent's.
        #[cfg(not(target_arch = "wasm32"))]
        let off_thread = crate::acquire::Acquire::ENABLED && !self.seekable;
        #[cfg(target_arch = "wasm32")]
        let off_thread = false;
        use wgpu::CurrentSurfaceTexture as Current;
        // The drawable an incomplete frame was submitted into.
        let retry = inst.held.is_some();
        let current = if let Some(texture) = inst.held.take() {
            Current::Success(texture)
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            let current = if off_thread {
                inst.acquire.request(target);
                match inst.acquire.take_or_starve() {
                    Some(current) => current,
                    // Not released by the compositor yet: this canvas keeps its
                    // last frame, and its inputs stay dirty.
                    None => return Some(true),
                }
            } else {
                match inst.acquire.take(true) {
                    Some(current) => current,
                    None => target.get_current_texture(),
                }
            };
            #[cfg(target_arch = "wasm32")]
            let current = target.get_current_texture();
            current
        };
        let texture = match classify_current(current) {
            AcquireOutcome::Present(t) => t,
            AcquireOutcome::Reconfigure => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    inst.acquire.reconfigure();
                }
                crate::swapchains(|| target.configure(&gpu.device, config));
                return Some(true);
            }
            AcquireOutcome::Skip => return Some(true),
            AcquireOutcome::Lost => {
                self.lose_device();
                return None;
            }
            AcquireOutcome::Error(error) => {
                self.error = error;
                return None;
            }
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(format),
            ..Default::default()
        });
        // Until a frame is complete its drawable is not written again:
        // wgpu-hal's Vulkan swapchain signals one more semaphore for each
        // submission that writes an image before its present. Retries render
        // offscreen and a complete one is copied in, so a drawable takes two
        // submissions at most, whatever a pending surface does.
        #[cfg(not(target_arch = "wasm32"))]
        let scratch = Scratch::fit(
            &mut inst.scratch,
            retry,
            &gpu.device,
            format,
            (config.width, config.height),
        );
        // The browser shows every frame: none is held.
        #[cfg(target_arch = "wasm32")]
        let scratch: Option<wgpu::TextureView> = {
            let _ = retry;
            None
        };
        let frame = Frame {
            seekable: self.seekable,
            period_ms: self.period_ms,
            children_generation: inst.children_generation,
            shader_generation: shaders::shader_generation(),
            headroom: if inst.hdr { inst.headroom } else { 1.0 },
            ..*frame
        };
        let mut recording = Recording::begin(&gpu.device);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(s) = inst.scratch.as_mut().filter(|s| retry && !s.continues) {
            s.clear(&mut recording.encoder);
        }
        #[cfg(exact_android_draw_trace)]
        let reasons = inst.trace_draw_begin(id, &frame);
        inst.surface.timing(&timing);
        inst.wake.take();
        let wants = inst.surface.render(
            &frame,
            &gpu.device,
            &gpu.queue,
            &mut recording.encoder,
            scratch.as_ref().unwrap_or(&view),
            format,
        );
        inst.drain();
        let mut failure = inst.surface.take_error();
        let ready = cfg!(target_arch = "wasm32") || inst.surface.frame_presentable();
        let woken = inst.wake.is_woken();
        let cap = inst.surface.max_fps();
        inst.cadence
            .after(cap, frame.now_ms, self.period_ms, wants || !ready || woken);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(s) = inst
            .scratch
            .as_mut()
            .filter(|_| retry && ready && failure.is_none())
        {
            s.copy(&mut recording.encoder, &view);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let sampled = (sampleable && ready && failure.is_none()).then(|| {
            crate::readback::Rows::capture(
                inst.sampled.as_ref(),
                gpu,
                &mut recording.encoder,
                &texture.texture,
            )
            .presented(
                crate::target::granted(inst.config.as_ref()),
                alpha == wgpu::CompositeAlphaMode::Opaque,
            )
        });
        let commands = match recording.finish() {
            Ok(commands) => Some(commands),
            Err(e) => {
                failure.get_or_insert(SurfaceError(e));
                None
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rows) = sampled.filter(|_| commands.is_some()) {
            inst.sampled = Some(rows);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(s) = inst.scratch.as_mut().filter(|_| retry) {
            s.continues = !ready && failure.is_none();
        }
        let (texture, failed) = if failure.is_some() {
            (None, Some(texture))
        } else if ready {
            (Some(texture), None)
        } else {
            inst.held = Some(texture);
            (None, None)
        };
        let drawn = inst.surface.frame_ready() && failure.is_none();
        #[cfg(exact_android_draw_trace)]
        inst.trace_draw_end(&frame, id, reasons, wants, drawn);
        let open = self.open.get_or_insert_with(Open::default);
        open.canvases.push(Rendered {
            id,
            refused: commands.is_none(),
            commands,
            complete: ready,
            drawn,
            texture,
            failed,
            request: off_thread && (wants || woken) && ready,
            buffer: None,
        });
        if let Some(SurfaceError(e)) = failure {
            self.error = e;
            return None;
        }
        inst.input_dirty = inst.surface.input_pending();
        inst.dirty = !ready;
        Some(wants || !ready || woken)
    }

    /// [`Module::render`] for a canvas with buffers: the frame goes into
    /// the ring's next one.
    #[cfg(target_os = "android")]
    fn render_to_buffer(&mut self, id: u32, frame: &Frame) -> Option<bool> {
        let (w, h) = frame.pixels();
        let timing = self.timing(id, frame.now_ms);
        let gpu = self.gpu.as_ref()?;
        let inst = self.instances.get_mut(&id)?;
        let (size, format) = ((w.max(1), h.max(1)), inst.offscreen_format());
        inst.presented.refit(
            &mut inst.ring,
            |r| r.size == size,
            || crate::buffers::Ring::new(gpu, w, h, format),
        );
        // The GPU's word on the frames it has finished, before counting them.
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        let ring = inst.ring.as_mut()?;
        ring.settle();
        // As many frames on the GPU as it may hold. The agent's clock renders
        // each frame when asked for, so its frame waits for the GPU.
        if self.seekable && ring.in_flight() >= crate::buffers::IN_FLIGHT {
            let _ = gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            });
            ring.settle();
        }
        // A live frame waits a display frame, and the surface takes this
        // one's share of its work now; so does the agent's when the wait
        // freed no slot. No frame renders into a slot in use.
        let target = (ring.in_flight() < crate::buffers::IN_FLIGHT)
            .then(|| ring.target())
            .flatten();
        let format = ring.format;
        // `advance` brings the surface up to this frame, so it carries the
        // module's clock and period as a rendered frame does.
        let frame = Frame {
            seekable: self.seekable,
            period_ms: self.period_ms,
            children_generation: inst.children_generation,
            shader_generation: shaders::shader_generation(),
            headroom: 1.0,
            ..*frame
        };
        let Some((slot, view)) = target else {
            inst.surface.advance(&frame, &gpu.device, &gpu.queue);
            return Some(true);
        };
        inst.surface.prepare_assets(&gpu.device, &gpu.queue, format);
        let mut recording = Recording::begin(&gpu.device);
        #[cfg(exact_android_draw_trace)]
        let reasons = inst.trace_draw_begin(id, &frame);
        inst.surface.timing(&timing);
        inst.wake.take();
        let wants = inst.surface.render(
            &frame,
            &gpu.device,
            &gpu.queue,
            &mut recording.encoder,
            &view,
            format,
        );
        inst.drain();
        let mut failure = inst.surface.take_error();
        let commands = match recording.finish() {
            Ok(commands) => Some(commands),
            Err(e) => {
                failure.get_or_insert(SurfaceError(e));
                None
            }
        };
        let ready = inst.surface.frame_presentable();
        let woken = inst.wake.is_woken();
        let cap = inst.surface.max_fps();
        inst.cadence
            .after(cap, frame.now_ms, self.period_ms, wants || !ready || woken);
        let drawn = inst.surface.frame_ready() && failure.is_none();
        #[cfg(exact_android_draw_trace)]
        inst.trace_draw_end(&frame, id, reasons, wants, drawn);
        let open = self.open.get_or_insert_with(Open::default);
        open.canvases.push(Rendered {
            id,
            refused: commands.is_none(),
            commands,
            complete: ready,
            drawn,
            texture: None,
            failed: None,
            request: false,
            buffer: Some((slot, failure.is_none() && ready)),
        });
        if let Some(SurfaceError(e)) = failure {
            self.error = e;
            return None;
        }
        inst.input_dirty = inst.surface.input_pending();
        inst.dirty = !ready;
        Some(wants || !ready || woken)
    }

    /// Submit the open frame once, then present each canvas's drawable in
    /// the order rendered; on Android, a canvas that asks for its next one
    /// is presented on its acquiring thread instead, after this returns and
    /// in no order with the others. `false`, with the reason in
    /// [`Module::take_error`], when a surface failed after its commands were
    /// submitted or the device reported an error no scope caught; else
    /// nothing open is `true`.
    pub fn flush(&mut self) -> bool {
        self.check_device();
        self.reap();
        let Some(mut open) = self.open.take() else {
            return !self.take_uncaptured();
        };
        let Some(gpu) = self.gpu.as_ref() else {
            return true;
        };
        // On Metal the frame's presentations ride its one submit, on the
        // last command buffer that encoded anything (the patched wgpu-hal,
        // vendor/wgpu-hal/EXACT-PATCHES.md): one committed command buffer a
        // canvas frame, as an `MTKView` draw is. Not when a surface failed
        // after recording: its drawable is in the submit, and must not be
        // shown.
        // Canvases whose first frame this is (`Module::seen`), or the first
        // of their current picture (`presented`). A frame in a buffer is
        // presented when the reader is handed it (`Module::buffer`), once the
        // GPU has finished it, not here.
        let first: Vec<(u32, First)> = open
            .canvases
            .iter()
            .filter(|c| c.complete && (c.texture.is_some() || c.buffer.is_some_and(|(_, p)| p)))
            .filter_map(|c| {
                let i = self.instances.get(&c.id)?;
                let first = First {
                    seen: (!i.seen.load(Ordering::Acquire)).then(|| i.seen.clone()),
                    presented: (c.drawn && c.texture.is_some())
                        .then(|| i.presented.pending())
                        .flatten(),
                };
                (first.seen.is_some() || first.presented.is_some()).then_some((c.id, first))
            })
            .collect();
        // Canvases whose HUD reads `cpuSubmitMs`: only then is the submit timed.
        let timed: Vec<u32> = (open.canvases.iter())
            .map(|c| c.id)
            .filter(|id| (self.instances.get(id)).is_some_and(|i| i.performance.enabled()))
            .collect();
        let commands: Vec<_> = (open.canvases.iter_mut())
            .filter_map(|c| c.commands.take())
            .collect();
        let submit = |commands: Vec<wgpu::CommandBuffer>| {
            crate::performance::time(!timed.is_empty(), || gpu.queue.submit(commands)).1
        };
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        let mut first = first;
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        let (rode, submit_ms, metal_gate) = {
            let ride = !commands.is_empty()
                && open
                    .canvases
                    .iter()
                    .all(|c| c.failed.is_none() && c.complete);
            let drawn = open.canvases.iter().filter(|c| c.texture.is_some()).count();
            let gate = (ride && !first.is_empty()).then(|| {
                Arc::new(std::sync::Mutex::new(MetalFirstGate {
                    pending: std::mem::take(&mut first),
                    scheduled: false,
                    decided: false,
                }))
            });
            let before = ride
                .then(|| ride_next_submit(&gpu.queue, gate.clone()))
                .flatten();
            let metal_gate = if before.is_some() {
                gate
            } else {
                if let Some(gate) = gate {
                    first = std::mem::take(&mut gate.lock().unwrap().pending);
                }
                None
            };
            let submit_ms = submit(commands);
            // Every drawable of the frame, or none: a surface that drew
            // nothing into its target is in no command buffer, and then each
            // is presented the ordinary way (one already scheduled is not
            // scheduled twice).
            let rode = before.is_some_and(|n| presented_with_submit(&gpu.queue) == Some(n + drawn));
            (rode, submit_ms, metal_gate)
        };
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "tvos")))]
        let (rode, submit_ms) = (false, submit(commands));
        if let Some(ms) = submit_ms {
            for id in &timed {
                if let Some(i) = self.instances.get_mut(id) {
                    i.performance.submitted(ms);
                }
            }
        }
        let mut ok = true;
        let mut failed_ids = Vec::new();
        for c in open.canvases {
            // Android presents a canvas that asks for its next texture on its
            // acquiring thread, just before it acquires that one. A canvas's
            // first frame is presented here, before the module counts it seen.
            #[cfg(target_os = "android")]
            let mut later = None;
            #[cfg(target_os = "android")]
            let seen = self
                .instances
                .get(&c.id)
                .is_some_and(|i| i.seen.load(Ordering::Acquire));
            if let Some(texture) = c.texture {
                if rode {
                    // Scheduled by the submit. Letting the texture go tells
                    // wgpu the canvas may acquire its next one; `present`
                    // would make wgpu-core submit once more, empty, which
                    // commits a command buffer only to signal it.
                    drop(texture);
                } else {
                    #[cfg(target_os = "android")]
                    if c.request && seen {
                        later = Some(texture);
                    } else {
                        gpu.queue.present(texture);
                    }
                    #[cfg(not(target_os = "android"))]
                    gpu.queue.present(texture);
                }
            }
            drop(c.failed);
            let Some(inst) = self.instances.get_mut(&c.id) else {
                #[cfg(target_os = "android")]
                if let Some(texture) = later {
                    gpu.queue.present(texture);
                }
                continue;
            };
            #[cfg(target_os = "android")]
            if let (Some((slot, publish)), Some(ring)) = (c.buffer, inst.ring.as_mut()) {
                let shown = (publish && c.drawn)
                    .then(|| inst.presented.pending())
                    .flatten();
                ring.submitted(slot, publish, &gpu.queue, shown);
            }
            #[cfg(not(target_os = "android"))]
            let _ = c.buffer;
            if !c.refused {
                inst.surface.submitted();
            }
            inst.drain();
            if let Some(SurfaceError(e)) = inst.surface.take_error() {
                self.error = e;
                ok = false;
                failed_ids.push(c.id);
            }
            // The next drawable, waited for while this frame is composited;
            // the presenter hears when it lands.
            #[cfg(not(target_arch = "wasm32"))]
            if c.request {
                #[cfg(target_os = "android")]
                match (later, &inst.presentation) {
                    (Some(texture), Some(target)) => inst
                        .acquire
                        .present_then_request(target, &gpu.queue, texture),
                    (later, target) => {
                        if let Some(texture) = later {
                            gpu.queue.present(texture);
                        }
                        if let Some(target) = target {
                            inst.acquire.request_awaited(target);
                        }
                    }
                }
                #[cfg(not(target_os = "android"))]
                if let Some(target) = &inst.presentation {
                    inst.acquire.request_awaited(target);
                }
            }
            #[cfg(target_arch = "wasm32")]
            let _ = c.request;
        }
        let uncaptured = self.take_uncaptured();
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        if let Some(gate) = metal_gate {
            let mut deferred = None;
            let mut withheld = Vec::new();
            {
                let mut g = gate.lock().unwrap();
                let items = std::mem::take(&mut g.pending);
                if uncaptured {
                    withheld.extend(items.into_iter().map(|(id, _)| id));
                } else {
                    let mut clean = Vec::with_capacity(items.len());
                    for (id, item) in items {
                        if failed_ids.contains(&id) {
                            withheld.push(id);
                        } else {
                            clean.push((id, item));
                        }
                    }
                    if g.scheduled {
                        deferred = Some(clean.into_iter().map(|(_, f)| f).collect::<Vec<_>>());
                    } else {
                        g.pending = clean;
                    }
                }
                g.decided = true;
            }
            for id in withheld {
                if let Some(inst) = self.instances.get_mut(&id) {
                    inst.invalidate();
                }
            }
            if let Some(clean) = deferred.filter(|c| !c.is_empty()) {
                shown(clean);
            }
        }
        // Presented the ordinary way, or not on Metal: mark only canvases whose
        // flush succeeded, and re-arm any canvas whose first-frame mark was withheld
        // so an idle healthy canvas cannot stay hidden after a peer or device error.
        if !first.is_empty() {
            if uncaptured {
                for (id, _) in first {
                    if let Some(inst) = self.instances.get_mut(&id) {
                        inst.invalidate();
                    }
                }
            } else {
                let mut clean = Vec::with_capacity(first.len());
                for (id, item) in first {
                    if failed_ids.contains(&id) {
                        if let Some(inst) = self.instances.get_mut(&id) {
                            inst.invalidate();
                        }
                    } else {
                        clean.push(item);
                    }
                }
                if !clean.is_empty() {
                    shown(clean);
                }
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        self.pipeline_cache.save_metal();
        ok && !uncaptured
    }

    /// Whether a canvas's first frame has been handed to the compositor: a
    /// presenter that reuses a target (a pooled `CAMetalLayer` still holds
    /// the last picture presented to it) keeps it hidden until then.
    pub fn seen(&self, id: u32) -> bool {
        self.instances
            .get(&id)
            .is_some_and(|i| i.seen.load(Ordering::Acquire))
    }
}

/// Outcome of acquiring a frame's drawable in [`Module::render`].
#[derive(Debug, PartialEq, Eq)]
enum AcquireOutcome<T> {
    Present(T),
    Reconfigure,
    Skip,
    Lost,
    Error(String),
}

fn classify_current(current: wgpu::CurrentSurfaceTexture) -> AcquireOutcome<wgpu::SurfaceTexture> {
    use wgpu::CurrentSurfaceTexture as Current;
    match current {
        Current::Success(t) => AcquireOutcome::Present(t),
        Current::Suboptimal(t) => {
            drop(t);
            AcquireOutcome::Reconfigure
        }
        Current::Outdated => AcquireOutcome::Reconfigure,
        // Nothing to draw into this frame; the inputs stay dirty.
        Current::Timeout | Current::Occluded => AcquireOutcome::Skip,
        Current::Lost => AcquireOutcome::Lost,
        other => AcquireOutcome::Error(format!("surface: {other:?}")),
    }
}

/// Renders after which a canvas that has stopped retrying gives back its
/// [`Scratch`]: about a second of frames. A surface that holds every other
/// frame never goes this long without a retry.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const SCRATCH_IDLE: u32 = 60;

/// Where the renders after an incomplete frame draw (`Module::render`), and
/// what copies a complete one into the held drawable.
///
/// Everything here is made once for a size and format and kept across retry
/// sequences, so a surface that alternates incomplete and complete frames
/// allocates nothing per frame. Made for each complete frame, it would be a
/// full-screen texture, a pipeline and a descriptor set dozens of times a
/// second; on a Mali phone's Vulkan driver that ended in a refused
/// descriptor set, which wgpu-hal answers with a panic (issue #47). The copy
/// is a pipeline of its own because `wgpu::util::TextureBlitter` makes a
/// bind group on every copy.
///
/// Given back when a render that is not a retry finds it the wrong size or
/// format, after [`SCRATCH_IDLE`] such renders, and when the canvas lets go
/// of its presentation (`Instance::release`) or the module takes another
/// device. A canvas at rest renders nothing and keeps it until one of these.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Scratch {
    pub(crate) texture: wgpu::Texture,
    view: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    /// The last render was a retry that left the drawable held: the next
    /// retry continues its frame. Otherwise the next one starts on a cleared
    /// texture, as on a new one.
    continues: bool,
    /// Renders since the last retry.
    idle: u32,
}

#[cfg(not(target_arch = "wasm32"))]
impl Scratch {
    /// The view a retry renders into, `slot`'s scratch made when it does not
    /// exist or differs in format or size; `None` when this render is not a
    /// retry, and then the scratch is dropped if it is stale or idle.
    fn fit(
        slot: &mut Option<Scratch>,
        retry: bool,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: (u32, u32),
    ) -> Option<wgpu::TextureView> {
        let fits = |s: &Scratch| {
            s.texture.format() == format && (s.texture.width(), s.texture.height()) == size
        };
        if !retry {
            if let Some(s) = slot.as_mut() {
                s.continues = false;
                s.idle += 1;
                if s.idle >= SCRATCH_IDLE || !fits(s) {
                    *slot = None;
                }
            }
            return None;
        }
        if !slot.as_ref().is_some_and(fits) {
            *slot = Some(Scratch::new(device, format, size));
        }
        let s = slot.as_mut()?;
        s.idle = 0;
        Some(s.view.clone())
    }

    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        (width, height): (u32, u32),
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("exact canvas incomplete frame"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("exact canvas incomplete frame copy"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("exact canvas incomplete frame copy"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("exact canvas incomplete frame copy"),
            source: wgpu::ShaderSource::Wgsl(COPY_WGSL.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("exact canvas incomplete frame copy"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: None,
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            texture,
            view,
            pipeline,
            bind_group,
            continues: false,
            idle: 0,
        }
    }

    /// Start a retry sequence on a texture of zeros, as a new texture is.
    fn clear(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("exact canvas incomplete frame clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }

    /// Copy the texture into `target`, a view of its size and format.
    pub(crate) fn copy(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("exact canvas incomplete frame copy"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// One triangle over the target; each fragment loads its own texel, so no
/// sampler is bound.
#[cfg(not(target_arch = "wasm32"))]
const COPY_WGSL: &str = "
@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(source, vec2<i32>(at.xy), 0);
}
";

/// The presenter's callback for a canvas's first frame, or the first of its
/// current picture (`gpu_on_presented`), as an address; 0 when none is
/// registered. On Metal it runs on the thread
/// that scheduled the frame's command buffer.
static SHOWN: AtomicUsize = AtomicUsize::new(0);

/// Register (or, with `None`, remove) the presenter's callback.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn on_presented(callback: Option<extern "C" fn()>) {
    SHOWN.store(callback.map_or(0, |f| f as usize), Ordering::SeqCst);
}

/// A canvas's frame that is the first it presents, or the first of its
/// current picture.
pub(crate) struct First {
    seen: Option<Arc<AtomicBool>>,
    presented: Option<crate::presented::Shown>,
}

/// These canvases' first frames are with the compositor: say so, and tell
/// the presenter.
fn shown(first: Vec<First>) {
    for f in first {
        if let Some(seen) = f.seen {
            seen.store(true, Ordering::Release);
        }
        if let Some(presented) = f.presented {
            presented.shown();
        }
    }
    let address = SHOWN.load(Ordering::SeqCst);
    if address != 0 {
        // SAFETY: only `on_presented` stores here, and only an `extern "C" fn()`.
        let callback: extern "C" fn() = unsafe { std::mem::transmute(address) };
        callback();
    }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
struct MetalFirstGate {
    pending: Vec<(u32, First)>,
    scheduled: bool,
    decided: bool,
}

/// Ask the Metal queue to present, with its next submit, what that submit
/// draws (the patched wgpu-hal), and to say when that command buffer has
/// been scheduled if canvases in it draw their `first` frame; how many
/// drawables it has presented that way so far. `None` off Metal.
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
fn ride_next_submit(
    queue: &wgpu::Queue,
    gate: Option<Arc<std::sync::Mutex<MetalFirstGate>>>,
) -> Option<usize> {
    // SAFETY: a flag, a callback and a counter of the queue wgpu owns;
    // nothing is encoded.
    let q = unsafe { queue.as_hal::<wgpu::hal::api::Metal>() }?;
    q.present_with_next_submit(true);
    if let Some(gate) = gate {
        q.on_next_submit_scheduled(Box::new(move || {
            let ready = {
                let mut g = gate.lock().unwrap();
                g.scheduled = true;
                g.decided.then(|| {
                    std::mem::take(&mut g.pending)
                        .into_iter()
                        .map(|(_, f)| f)
                        .collect::<Vec<_>>()
                })
            };
            if let Some(first) = ready.filter(|f| !f.is_empty()) {
                shown(first);
            }
        }));
    }
    Some(q.counts().presented_with_submit)
}

/// How many drawables this queue has presented with the submit that drew
/// them; `None` off Metal.
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
fn presented_with_submit(queue: &wgpu::Queue) -> Option<usize> {
    // SAFETY: a counter of the queue wgpu owns is read; nothing is encoded.
    unsafe { queue.as_hal::<wgpu::hal::api::Metal>() }.map(|q| q.counts().presented_with_submit)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod scene_tests {
    use super::*;
    use crate::{fixture, Surface, Value};

    struct Layer(bool);
    impl Surface for Layer {
        fn bind(&mut self, _: &[Value], _: Option<f64>) -> Result<(), SurfaceError> {
            Ok(())
        }
        fn render_scale(&self) -> f32 {
            0.5
        }
        fn is_empty(&self) -> bool {
            self.0
        }
        fn render(
            &mut self,
            _: &Frame,
            _: &wgpu::Device,
            _: &wgpu::Queue,
            encoder: &mut wgpu::CommandEncoder,
            target: &wgpu::TextureView,
            format: wgpu::TextureFormat,
        ) -> bool {
            if !self.0 {
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(
                                if format == wgpu::TextureFormat::Rgba16Float {
                                    wgpu::Color {
                                        r: 1.5,
                                        g: -0.25,
                                        b: 0.375,
                                        a: 1.,
                                    }
                                } else {
                                    wgpu::Color::GREEN
                                },
                            ),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            false
        }
    }

    #[test]
    fn an_empty_or_removed_canvas_erases_the_composed_windows_retained_scene() {
        let Some(gpu) = fixture::device_or_skip(fixture::device()) else {
            return;
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        });
        let frame = Frame {
            width: 4.,
            height: 4.,
            scale: 1.,
            now_ms: 0.,
            seekable: true,
            period_ms: 0.,
            children_generation: 0,
            shader_generation: 0,
            headroom: 1.,
        };
        for (empty, expected) in [
            (Some(false), [0, 255, 0, 255]),
            (Some(true), [0, 0, 0, 0]),
            (Some(false), [0, 255, 0, 255]),
            (None, [0, 0, 0, 0]),
        ] {
            let mut surface = empty.map(Layer);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            render_scene(
                surface.as_mut().map(|s| s as &mut dyn Surface),
                &gpu,
                &frame,
                &mut encoder,
                &texture.create_view(&Default::default()),
            );
            gpu.queue.submit([encoder.finish()]);
            assert_eq!(fixture::read(&gpu, &texture).unwrap().at(2, 2), expected);
        }
    }

    #[test]
    fn classify_current_reconfigures_on_outdated() {
        use wgpu::CurrentSurfaceTexture as Current;
        assert_eq!(
            classify_current(Current::Outdated),
            AcquireOutcome::Reconfigure
        );
        assert_eq!(classify_current(Current::Timeout), AcquireOutcome::Skip);
        assert_eq!(classify_current(Current::Occluded), AcquireOutcome::Skip);
        assert_eq!(classify_current(Current::Lost), AcquireOutcome::Lost);
        assert!(matches!(
            classify_current(Current::Validation),
            AcquireOutcome::Error(_)
        ));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn outdated_surface_reconfigures_and_recovers_on_next_render() {
        let Some(gpu) = fixture::device_or_skip(fixture::device()) else {
            return;
        };
        static REGISTRY: crate::Registry = crate::Registry {
            surfaces: &[("layer", 0, || Box::new(Layer(false)))],
            shaders: &[],
        };
        let mut m = Module::new(&REGISTRY);
        m.set_seekable(true);
        m.frame_samples = true;
        m.set_gpu(gpu);
        // SAFETY: a new CAMetalLayer retained past the module.
        let layer: objc2::rc::Retained<objc2::runtime::AnyObject> =
            unsafe { objc2::msg_send![objc2::class!(CAMetalLayer), new] };
        let ptr = objc2::rc::Retained::as_ptr(&layer) as *mut std::ffi::c_void;
        // SAFETY: `layer` outlives `m`.
        let target = unsafe {
            m.gpu()
                .unwrap()
                .instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(ptr))
        }
        .unwrap();
        let id = m.create("layer", target, 8, 8).expect("create");
        assert!(m.bind(id, &[], None));
        m.instances
            .get_mut(&id)
            .unwrap()
            .acquire
            .inject(wgpu::CurrentSurfaceTexture::Outdated);
        let frame = Frame {
            width: 8.,
            height: 8.,
            scale: 2.,
            now_ms: 0.,
            seekable: true,
            period_ms: 0.,
            children_generation: 0,
            shader_generation: 0,
            headroom: 1.,
        };
        assert_eq!(
            m.render(id, &frame),
            Some(true),
            "Outdated must reconfigure and ask for another frame"
        );
        assert_eq!(m.take_error(), "");
        assert!(m.has_device(id));
        assert_eq!(m.render(id, &frame), Some(false));
        let (size, bytes) = m.sampled_frame(id).expect("the presented pixels");
        assert_eq!(&size[..2], [8, 8]);
        assert!(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [0, 255, 0, 255]));
        assert!(m.flush());
        assert!(m.sync());
        assert_eq!(m.take_error(), "");
        let config = m.instances.get_mut(&id).unwrap().config.as_mut().unwrap();
        config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        config.format = wgpu::TextureFormat::Rgba16Float;
        config.view_formats.clear();
        assert_eq!(m.render_readback(id, &frame, None), Some(false));
        let (info, bytes) = m
            .sampled_frame(id)
            .expect("the offscreen extended-range frame");
        assert_eq!(&info[..2], [8, 8]);
        assert_eq!(
            info[2], 1,
            "an offscreen frame takes the bound surface's alpha policy"
        );
        let expected = [0x3e00u16, 0xb400, 0x3600, 0x3c00]
            .map(u16::to_le_bytes)
            .concat();
        assert!(bytes
            .as_chunks::<8>()
            .0
            .iter()
            .all(|p| p.as_slice() == expected));

        m.instances.get_mut(&id).unwrap().surface = Box::new(Layer(true));
        assert_eq!(m.render_readback(id, &frame, None), Some(false));
        assert_eq!(m.sampled_frame(id), Some(([1, 1, 0], vec![0; 4])));
        drop(m);
        drop(layer);
    }

    #[test]
    fn empty_surface_drains_published_and_messages_after_wake() {
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc, Mutex,
        };
        let Some(gpu) = fixture::device_or_skip(fixture::device()) else {
            return;
        };
        struct EmptyWake {
            ticks: Arc<AtomicU64>,
            seen: Option<u64>,
            pending: Arc<Mutex<Vec<String>>>,
            waker: Arc<Mutex<Option<crate::SurfaceWaker>>>,
        }
        impl Surface for EmptyWake {
            fn set_waker(&mut self, waker: crate::SurfaceWaker) {
                *self.waker.lock().unwrap() = Some(waker);
            }
            fn bind(&mut self, _: &[Value], _: Option<f64>) -> Result<(), SurfaceError> {
                Ok(())
            }
            fn is_empty(&self) -> bool {
                true
            }
            fn published(&mut self) -> Option<String> {
                let n = self.ticks.load(Ordering::SeqCst);
                (self.seen != Some(n)).then(|| {
                    self.seen = Some(n);
                    format!("{{\"n\":{n}}}")
                })
            }
            fn messages(&mut self) -> Vec<String> {
                std::mem::take(&mut *self.pending.lock().unwrap())
            }
            fn render(
                &mut self,
                _: &Frame,
                _: &wgpu::Device,
                _: &wgpu::Queue,
                _: &mut wgpu::CommandEncoder,
                _: &wgpu::TextureView,
                _: wgpu::TextureFormat,
            ) -> bool {
                unreachable!("an empty surface does not render")
            }
        }
        static REGISTRY: crate::Registry = crate::Registry {
            surfaces: &[],
            shaders: &[],
        };
        let ticks = Arc::new(AtomicU64::new(0));
        let pending = Arc::new(Mutex::new(Vec::new()));
        let waker_slot = Arc::new(Mutex::new(None));
        let (wake, waker) = crate::wake::WakeState::new();
        let mut surface = EmptyWake {
            ticks: Arc::clone(&ticks),
            seen: None,
            pending: Arc::clone(&pending),
            waker: Arc::clone(&waker_slot),
        };
        surface.set_waker(waker);
        let mut m = Module::new(&REGISTRY);
        m.set_gpu(gpu);
        let id = m
            .insert(
                "empty_wake",
                0,
                || unreachable!(),
                Box::new(surface),
                wake,
                None,
            )
            .unwrap();
        assert!(m.bind(id, &[], None));
        assert_eq!(
            m.take_published(id).as_deref(),
            Some("{\"n\":0,\"presented\":false}")
        );
        let frame = Frame {
            width: 4.,
            height: 4.,
            scale: 1.,
            now_ms: 0.,
            seekable: false,
            period_ms: 0.,
            children_generation: 0,
            shader_generation: 0,
            headroom: 1.,
        };
        ticks.store(1, Ordering::SeqCst);
        pending.lock().unwrap().push("tick 1".into());
        waker_slot.lock().unwrap().as_ref().unwrap().wake();
        assert_eq!(m.render(id, &frame), Some(false));
        assert_eq!(
            m.take_published(id).as_deref(),
            Some("{\"n\":1,\"presented\":false}")
        );
        assert_eq!(m.take_messages(id), vec!["tick 1".to_string()]);
        assert_eq!(m.take_published(id), None);
    }
}
