//! OpenGL ES 3.1 implementation of the device interface, for Android devices with no usable
//! Vulkan driver (LLP 1225.000 D5). It draws a game's lit, skinned and flat scenes from a bundle
//! baked for `gles`: render passes of one sample, layered textures with mips, uniform and
//! read-only storage buffers, and readback of the picture. Preflight refuses the rest by name.
//!
//! ES 3.1 promises no storage buffer to a vertex or fragment shader, so the shaders read each
//! one from an integer texture that the device fills. The driver orders the GPU's work and keeps
//! what it still reads, so a frame keeps nothing here but its readbacks and its fence.
//!
//! ```no_run
//! # #[cfg(any(target_os = "android", target_os = "linux"))]
//! # mod example {
//! use exact_gpu_device::{Device, Frame, SubmissionId};
//!
//! # fn draw(bundle: &[u8], frame: &Frame) -> Result<(), String> {
//! let mut device = exact_gpu_gles::GlesDevice::open()?;
//! device.register_shaders(bundle)?;
//! device.submit(SubmissionId(1), frame);
//! device.finish();
//! for reply in device.poll() {
//!     println!("{:?}", reply.body);
//! }
//! # Ok(())
//! # }
//! # }
//! ```
//!
//! On Android, keep the window attached while the view is hidden if its surface is still live.
//! With a frame that presents to that surface, the render thread can draw once and show the
//! same texture later. The second frame only needs the same `Present` command.
//!
//! ```no_run
//! # #[cfg(target_os = "android")]
//! # fn resume(device: &mut exact_gpu_gles::GlesDevice, frame: &exact_gpu_device::Frame,
//! #           present: &exact_gpu_device::Frame) -> Result<(), String> {
//! use exact_gpu_device::{Device, SubmissionId};
//! device.set_android_visible(false)?;
//! device.submit(SubmissionId(1), frame);
//! device.set_android_visible(true)?;
//! device.submit(SubmissionId(2), present);
//! # Ok(())
//! # }
//! ```
//!
//! Detach before returning a destroyed window to Android. A replacement window can reuse the
//! textures. After device loss, use `GlesDevice::open_at` and rebuild them for the new generation.
#![cfg(any(target_os = "android", target_os = "linux"))]
#![deny(unsafe_code, unsafe_op_in_unsafe_fn)]

mod convert;
mod encode;
mod ffi;
mod limits;
mod objects;
mod preflight;

use encode::{Encoder, Framebuffers, Readback};
use exact_gpu_device::*;
use exact_gpu_manifest::{decode_platform_manifest, gles, platform::BakedPlatformShader};
use objects::Objects;
use std::{
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};

struct Flight {
    id: SubmissionId,
    fence: ffi::Fence,
    readbacks: Vec<Readback>,
}

/// How long a wait for the GPU lasts before the device counts as lost.
const PATIENCE_NS: u64 = 10_000_000_000;
/// How many frames the GPU may have before the next one waits.
const FRAMES: usize = 3;

/// A device and its EGL context, for the thread that opened it.
pub struct GlesDevice {
    // What the context made goes before the context.
    objects: Objects,
    framebuffers: Framebuffers,
    flight: VecDeque<Flight>,
    #[cfg(target_os = "android")]
    window: Option<ffi::Window>,
    cx: Rc<ffi::Context>,
    table: ResourceTable,
    shaders: BTreeMap<ShaderKey, Rc<BakedPlatformShader>>,
    replies: Vec<Reply>,
    lost: bool,
}

impl GlesDevice {
    /// Opens the driver, or names what it does not have.
    pub fn open() -> Result<Self, String> {
        Self::open_at(1)
    }

    /// Opens a fresh context at the generation requested by the frame thread.
    /// Attach the window and register the shader bundles again before drawing.
    pub fn open_at(generation: u32) -> Result<Self, String> {
        let cx = ffi::Context::open()?;
        // ES gives a driver no numbers, only a name.
        let adapter = AdapterIdentity {
            backend: 6,
            vendor: 0,
            device: 0,
        };
        Ok(Self {
            objects: Objects::new(),
            framebuffers: Framebuffers::new(),
            flight: VecDeque::new(),
            cx,
            table: ResourceTable::new(generation, Capabilities::BASE_INSTANCE)
                .with_adapter(adapter),
            shaders: BTreeMap::new(),
            replies: vec![],
            #[cfg(target_os = "android")]
            window: None,
            lost: false,
        })
    }

    /// The driver's name for its GPU.
    pub fn adapter(&self) -> &str {
        &self.cx.name
    }

    /// Registers a bundle's shaders together, or none of them. `manifest` is what
    /// `encode_platform_manifest` wrote for `exact_gpu_manifest::gles::ABI`.
    pub fn register_shaders(&mut self, manifest: &[u8]) -> Result<(), String> {
        let shaders = decode_platform_manifest(manifest, gles::ABI)?;
        for shader in &shaders {
            let entries = &shader.reflection.entries;
            if let Some(entry) = entries.iter().find(|e| e.stage == Stages::Compute) {
                return Err(format!(
                    "OpenGL ES device has no compute stage, and the bundle has `{}`; fix: use the Vulkan device",
                    entry.name
                ));
            }
            let known = self.shaders.get(&shader.reflection.key);
            if known.is_some_and(|known| **known != *shader) {
                return Err("conflicting artifact for shader key; fix: bake one record with all vertex layouts".into());
            }
        }
        let keyed = shaders.into_iter();
        self.shaders
            .extend(keyed.map(|shader| (shader.reflection.key, Rc::new(shader))));
        Ok(())
    }

    /// Waits until the GPU has done everything that was given.
    pub fn finish(&mut self) {
        self.settle(PATIENCE_NS);
    }

    /// How many submitted frames the GPU has not done. [`Device::poll`] finds out what it has.
    pub fn frames_in_flight(&self) -> usize {
        self.flight.len()
    }

    fn reply(&mut self, submission: SubmissionId, body: ReplyBody) {
        self.replies.push(Reply {
            submission,
            generation: self.table.generation,
            body,
        });
    }

    fn fault(&mut self, id: SubmissionId, reason: String) {
        self.reply(
            id,
            ReplyBody::Fault {
                command_index: None,
                reason,
            },
        );
    }

    fn lose(&mut self, reason: String) {
        if std::mem::replace(&mut self.lost, true) {
            return;
        }
        if let Some(oldest) = self.flight.pop_front() {
            self.fault(oldest.id, reason);
        }
        self.flight.clear();
        let generation = self.table.generation;
        self.reply(SubmissionId(0), ReplyBody::DeviceLost { generation });
    }

    /// Answers for the frames that the GPU has done, in their order, and waits up to `nanos` for
    /// each of the others. A frame that takes longer than the device's patience loses it.
    fn settle(&mut self, nanos: u64) {
        if self.lost || self.flight.is_empty() {
            return;
        }
        if let Err(why) = self.cx.enter() {
            return self.lose(why);
        }
        while let Some(oldest) = self.flight.front() {
            match oldest.fence.wait(nanos) {
                Ok(true) => {}
                Ok(false) if nanos < PATIENCE_NS => return,
                Ok(false) => return self.lose("OpenGL ES completion timed out".into()),
                Err(why) => return self.lose(why),
            }
            let done = self.flight.pop_front().expect("checked front");
            for readback in done.readbacks {
                match readback.read(&self.cx) {
                    Some(body) => self.reply(done.id, body),
                    None => self.fault(done.id, "OpenGL ES readback does not map".into()),
                }
            }
        }
    }

    fn run(&mut self, id: SubmissionId, frame: &Frame) -> Result<(), Refusal> {
        if self.flight.len() == FRAMES {
            self.finish();
        }
        if !self.lost
            && let Err(why) = self.cx.enter()
        {
            self.lose(why);
        }
        if self.lost {
            return Err(Refusal {
                command_index: 0,
                reason: "OpenGL ES device lost; fix: open another".into(),
            });
        }
        let mut checks = preflight::Preflight::new(self, frame);
        let changes = validate_native(frame, &self.table, |c, view| checks.command(c, view))?;
        // What a frame makes is made before any of it is drawn, so a refused frame leaves no
        // trace. Programs link here, on the context's thread.
        let staged = objects::stage(self, frame, checks.planned)?;
        self.objects.extend(staged);
        self.table.commit(changes);
        let mut encoder = Encoder {
            cx: &self.cx,
            #[cfg(target_os = "android")]
            window: self.window.as_ref(),
            objects: &self.objects,
            framebuffers: &mut self.framebuffers,
            frame,
            presentation: Presentation::PresentSkipped,
        };
        let encoded = encoder.run();
        let presentation = encoder.presentation;
        for c in &frame.commands {
            match c {
                Command::Destroy(kind, h) => {
                    if *kind == Kind::Texture {
                        self.framebuffers.retain(|key, _| !key.contains(&h.index));
                    }
                    self.objects.remove(&(*kind as u32, h.index));
                }
                Command::CreateRenderPipeline(h, _) => self.reply(id, ReplyBody::PipelineReady(*h)),
                Command::BeginRenderPass(PassDesc { pass, .. }) => self.reply(
                    id,
                    ReplyBody::PassTime {
                        pass: *pass,
                        nanos: None,
                    },
                ),
                _ => {}
            }
        }
        self.reply(id, ReplyBody::Committed);
        if frame.picture().is_some() {
            self.reply(id, ReplyBody::Presentation(presentation));
        }
        match encoded {
            Ok(None) => {}
            Ok(Some((fence, readbacks))) => self.flight.push_back(Flight {
                id,
                fence,
                readbacks,
            }),
            Err(why) => self.fault(id, why),
        }
        Ok(())
    }
}

impl Device for GlesDevice {
    fn capabilities(&self) -> Capabilities {
        self.table.capabilities
    }
    fn generation(&self) -> u32 {
        self.table.generation
    }
    fn compiles_source(&self) -> bool {
        false
    }
    fn submit(&mut self, submission: SubmissionId, frame: &Frame) {
        if let Err(refusal) = self.run(submission, frame) {
            self.reply(submission, ReplyBody::Refused(refusal));
        }
    }
    fn poll(&mut self) -> Vec<Reply> {
        self.settle(0);
        std::mem::take(&mut self.replies)
    }
}
