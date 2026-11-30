//! The GPU canvas: the trait an app's surfaces implement and the module
//! that runs them on a wgpu device (LLP 1009).
//!
//! **wgpu is the one GPU API, on every host** (D1): a surface is written
//! against wgpu's own types and runs on Metal, Vulkan, or the browser's
//! WebGPU unchanged. **The module is loaded on demand** (D2): an app's GPU
//! crate compiles its surfaces and this crate into one artifact — a
//! `dylib` natively, a wasm with wasm-bindgen glue on the web — that the
//! presenter loads the first time a canvas is on screen, after the first
//! pixel. Inputs cross as JSON-encoded plan values; wgpu objects never
//! cross. Failures are per canvas, reported by [`Module::take_error`], never a
//! refusal of anything else.
//!
//! - [`Surface`], [`Frame`] — what an app implements.
//! - [`Module`] — the device and the instances, one per canvas node.
//! - [`json`] — the values as the batch carries them.
//! - [`shaders`] — the WGSL by name, registered at run time (LLP 1030 D8).
//! - [`dynamic_offset`] — opt a reflected buffer binding into dynamic offsets.
//! - [`module!`] — the exports for one app's registry.
//! - [`android_init!`] — an artifact's Android initialization entry.
//! - `fixture` (native) — a surface rendered and read back, for fixtures.

#![deny(missing_docs)]

use std::collections::{BTreeSet, HashMap};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

// Web surfaces stay on the browser thread; native acquisition shares them with a worker.
#[cfg(target_arch = "wasm32")]
use std::rc::Rc as SurfaceRef;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc as SurfaceRef;

pub use exact_color as color;
pub use exact_plan::{surface_arguments, Value};
pub use wgpu;

#[cfg(not(target_arch = "wasm32"))]
mod acquire;
mod bind_layout;
pub use bind_layout::dynamic_offset;
mod binding;
#[cfg(target_os = "android")]
mod buffers;
mod children;
#[cfg(all(test, target_os = "macos"))]
mod color_space_tests;
mod frame;
#[cfg(all(test, target_os = "macos"))]
mod hdr_tests;
mod input;
mod instance;
mod pace;
mod performance;
pub use pace::{lower_cap, FrameTiming, HostTiming, ThermalState};
#[cfg(not(target_arch = "wasm32"))]
mod readback;
mod release;
#[cfg(any(target_os = "android", test))]
mod ring_order;
pub use input::{InputEvent, PointerKind, PointerPhase, SensorKind};
pub mod haptics;
pub mod json;
pub mod shaders;
mod target;
pub use target::{ColorSpace, ColorTarget};
pub mod tier;
pub use tier::{set_thread_tier, set_tier, tier, GpuTier};
#[cfg(not(target_arch = "wasm32"))]
mod storage;
mod uniform;
mod wake;
pub use wake::SurfaceWaker;
#[cfg(windows)]
mod window;
pub use uniform::FrameUniform;

/// One frame's context.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The canvas's width in points.
    pub width: f32,
    /// The canvas's height in points.
    pub height: f32,
    /// Device pixels per point.
    pub scale: f32,
    /// The host's presentable clock, milliseconds.
    pub now_ms: f64,
    /// The agent owns time: honour every millisecond, including time off screen.
    /// Otherwise the display owns time and a surface may drop unseen time.
    pub seekable: bool,
    /// The display's frame period in milliseconds as the host knows it (the web
    /// host's paced clock, CADisplayLink's duration); 0 while unknown or headless.
    /// Any animated surface may pace or look ahead by it; a world schedules its
    /// ticks and draws its interpolated pose against it.
    pub period_ms: f64,
    /// How many times the canvas's children texture has been uploaded (LLP
    /// 1014): a surface that keeps the previous children crossfades when
    /// this changes. The module sets it; a host passes `0`.
    pub children_generation: u32,
    /// How many times a shader has been registered (LLP 1030 D8,
    /// [`shaders::shader_generation`]): a surface keys its cached pipeline
    /// by this beside the target format, so a registered edit is a new
    /// pipeline at the next frame. The module sets it; a fixture passes
    /// what [`shaders::shader_generation`] says.
    pub shader_generation: u32,
    /// How far above SDR white (1.0) this frame may draw (LLP 1100 D12b); 1
    /// unless the surface asked ([`Surface::high_dynamic_range`]) and got an
    /// HDR target.
    pub headroom: f32,
}

impl Frame {
    /// The drawable's size in device pixels, at least one.
    pub fn pixels(&self) -> (u32, u32) {
        (
            ((self.width * self.scale).round() as u32).max(1),
            ((self.height * self.scale).round() as u32).max(1),
        )
    }
}

/// Why a surface refused its inputs or could not draw committed state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceError(pub String);

/// Host presentation lifecycle, independent of saved surface data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Lifecycle {
    /// The surface is no longer shown.
    Hidden,
    /// The surface is shown again.
    Visible,
    /// An external interruption of this surface's device work (call, alert, route change).
    Interrupted,
    /// The external interruption ended; device work may resume.
    Resumed,
    /// A trusted press anywhere in the page, delivered inside it: a browser
    /// starts audio output only in a user gesture, and a press on the app's
    /// own controls is one even when it never reaches the canvas.
    Activated,
}

/// Delivery failure, independent of GPU readiness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    /// The requested file does not exist.
    Missing,
    /// Terminal transport or integrity failure after bounded retries.
    Failed(String),
}
/// Why saved state is being restored.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Restore {
    /// Open an authored save, preserving its saved definitions.
    #[default]
    Open = 0,
    /// Carry dynamic state to newly loaded code and definitions.
    Carry = 1,
}
impl Restore {
    /// Decode the host ABI's explicit restore purpose.
    pub fn from_code(code: u32) -> Result<Self, String> {
        match code {
            0 => Ok(Self::Open),
            1 => Ok(Self::Carry),
            _ => Err(format!("invalid restore purpose {code}")),
        }
    }
}

/// How a surface composes its canvas children; the host owns overlay composition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChildrenMode {
    /// Ordinary host composition over the canvas.
    #[default]
    Overlay,
    /// One captured subtree, optionally retaining the previous upload.
    Composite {
        /// Keep the subtree texture from before the latest upload.
        previous: bool,
    },
    /// Separate captured children, with per-child placement.
    Each,
}

impl ChildrenMode {
    /// Host ABI: overlay=0, composite=1, composite with history=2, each=3.
    pub fn code(self) -> u32 {
        match self {
            Self::Overlay => 0,
            Self::Composite { previous: false } => 1,
            Self::Composite { previous: true } => 2,
            Self::Each => 3,
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
/// One asset delivery transaction. Retirements precede new requests.
pub struct AssetChanges {
    /// Relative asset paths to deliver.
    pub requests: Vec<String>,
    /// Previous deliveries/flights to forget, including names requested again.
    pub retired: Vec<String>,
}
impl AssetChanges {
    pub(crate) fn json(&self) -> String {
        format!(
            "{{\"requests\":{},\"retired\":{}}}",
            json::strings(&self.requests),
            json::strings(&self.retired)
        )
    }
}

/// What an app implements per canvas.
pub trait Surface {
    /// Receive this canvas's wake handle, once at surface creation before any
    /// other callback (LLP 1009 D12). Call [`SurfaceWaker::wake`] from any
    /// thread when asynchronous work finishes and a resting canvas needs
    /// another frame.
    fn set_waker(&mut self, _waker: SurfaceWaker) {}
    /// This canvas's native session directories, once before its first bind.
    /// Copy paths you keep; create directories only when needed. The paths map
    /// to `app:/data`, `app:/cache` and `app:/tmp`, including named agent stores.
    /// Not called on the web, which has no native filesystem paths.
    fn storage(
        &mut self,
        _data: &std::path::Path,
        _cache: &std::path::Path,
        _temporary: &std::path::Path,
    ) {
    }
    /// Presented raster size relative to device pixels; layout stays in CSS pixels.
    /// The compositor stretches it to the canvas box. Finite (0, 1]; invalid values
    /// use 1. Explicit readback/fixture sizes are unaffected.
    fn render_scale(&self) -> f32 {
        1.0
    }
    /// Drawn frames per second at most, 0 for the display's rate: a host that
    /// paces its canvases ([`Module::due`]) skips frames to keep under it.
    fn max_fps(&self) -> u32 {
        0
    }
    /// The timing facts of the frame about to render, just before `render`.
    fn timing(&mut self, _timing: &FrameTiming) {}
    /// Device work follows visibility: a hidden chart stops its ticker, a video
    /// stops decoding, and both resume when shown. This never advances saved
    /// state; events still arrive when the agent owns the clock.
    fn lifecycle(&mut self, _event: Lifecycle) {}
    /// Clock ownership, before first input and whenever it changes. A seekable
    /// chart/video uses explicit time and must not open a live device.
    fn clock(&mut self, _seekable: bool) {}
    /// The person prefers reduced motion (CSS `prefers-reduced-motion: reduce`).
    /// Told when the surface is made and whenever the preference changes.
    fn reduced_motion(&mut self, _reduce: bool) {}
    /// Named inputs and their defaults, in bind order. Without `rest_arguments`,
    /// an empty declaration accepts positional inputs only. Names are resolved
    /// before `bind` runs.
    fn arguments(&self) -> Vec<(&'static str, Value)> {
        Vec::new()
    }
    /// Whether a named bind may carry arguments `arguments` does not declare.
    /// When true, `bind` receives one more input after the declared ones: a
    /// list of `[name, value]` pairs, in the order the canvas wrote them.
    /// Changed binds retain omitted pairs; positional binds supply an empty list.
    fn rest_arguments(&self) -> bool {
        false
    }
    /// The canvas's inputs from the plan, as typed values; before the
    /// first render and whenever they change. A refusal names the input.
    fn bind(&mut self, inputs: &[Value], at_ms: Option<f64>) -> Result<(), SurfaceError>;
    /// The canvas's size in points, given before a bind when the host knows
    /// it, since a stamped bind may advance the surface's state before its
    /// first `render`. True when it changed what the canvas shows.
    fn size(&mut self, _width: f32, _height: f32) -> bool {
        false
    }
    /// Drain asset requests and retirements together; hosts cancel old flights first.
    fn assets(&mut self) -> AssetChanges {
        AssetChanges::default()
    }
    /// Deliver encoded content, a missing name, or a terminal transport failure.
    fn asset(&mut self, _name: &str, _bytes: Result<&[u8], AssetError>) {}
    /// Allow replacement of a previously requested asset. The surface validates
    /// the complete replacement before changing its active state.
    fn accepts_asset_update(&self, _name: &str) -> bool {
        false
    }
    /// Complete device preparation inside asset delivery, before reporting readiness.
    fn prepare_assets(
        &mut self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _format: wgpu::TextureFormat,
    ) {
    }
    /// Device resources are validating asynchronously; a fixed clock still needs redraws.
    fn preparing(&self) -> bool {
        false
    }
    /// State as bytes this surface can later restore: a save or a dev reload's carry.
    /// None means this surface has nothing worth carrying.
    fn carry(&mut self) -> Result<Option<Vec<u8>>, SurfaceError> {
        Ok(None)
    }
    /// Take back a carry, possibly from an older build. Err leaves state unchanged.
    fn restore(&mut self, _bytes: &[u8], _mode: Restore) -> Result<(), String> {
        Err("this surface carries no state".into())
    }
    /// One frame into `target` (of `format`), recorded into `encoder`.
    /// Returns whether another frame is wanted without new inputs.
    ///
    /// The encoder is the module's, shared by every canvas the host renders
    /// in this tick, and submitted once after the last of them (LLP 1009
    /// D7): a surface records its passes and never submits. Writes through
    /// `queue` (`write_buffer`, `write_texture`) land before any of the
    /// tick's commands run — so a resource another canvas's commands read in
    /// the same tick is not rewritten here; per-instance resources behave as
    /// if this canvas were submitted alone.
    fn render(
        &mut self,
        frame: &Frame,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) -> bool;
    /// Whether the last render completed the current picture, qualifying its
    /// `presented` record. Native presentation follows [`Surface::frame_presentable`].
    fn frame_ready(&self) -> bool {
        true
    }
    /// Whether the last render may be shown, including a retained picture while
    /// its replacement prepares. Only `frame_ready` qualifies the current generation.
    fn frame_presentable(&self) -> bool {
        self.frame_ready()
    }
    /// The canvas has no picture, including any previously presented image.
    /// Hosts show its styles and children until a new complete frame is presented.
    fn is_empty(&self) -> bool {
        false
    }
    /// The commands the last `render` recorded were submitted: map what it
    /// copied for reading (a map cannot precede the submit of the copy).
    ///
    /// On native hosts, a surface may call `device.poll(wgpu::PollType::Poll)`
    /// in later `render` calls to drive map callbacks without waiting for the
    /// GPU. Keep returning `true` from `render` while a readback is pending.
    /// Later queue submits also drive callbacks, but the host promises no
    /// polling after the surface rests. Android's buffered path polls to
    /// retire buffers; native capture and `Module::sync` wait on the device.
    /// Direct presentation has no additional per-frame device poll. On the
    /// web, WebGPU drives callbacks when control returns to the browser.
    ///
    /// Do not block a live frame with `PollType::Wait` or a channel receive,
    /// or spin until a map completes. Keep callbacks short, consume completed
    /// bytes in a later frame, drop mapped views and unmap before reusing the
    /// buffer. See `gpu/README.md`, "Reading GPU results" for an example.
    fn submitted(&mut self) {}
    /// A display frame the module does not render, the GPU holding as many as
    /// it may: bring the surface's state up to `frame`, so the next `render`
    /// has less to do in its display frame. Writes through `queue` land before
    /// the next rendered frame's commands.
    fn advance(&mut self, _frame: &Frame, _device: &wgpu::Device, _queue: &wgpu::Queue) {}
    /// A presentation target acquired a device, before its first draw. Its
    /// granted features and limits choose the resources and compute tier to use.
    fn device_ready(&mut self, _features: wgpu::Features, _limits: wgpu::Limits) {}
    /// Presentation was lost; release device resources without discarding owned state.
    ///
    /// Returns `false` by default: the module drops this surface and builds a fresh one
    /// from its registered factory under the same canvas ID, replaying host configuration
    /// and the last accepted bind so surfaces that cache wgpu handles need no custom
    /// recovery code. Return `true` only if this surface has dropped every handle from
    /// the lost device (including cloned child views and any external cache) and can
    /// safely continue in place on a replacement device.
    fn device_lost(&mut self) -> bool {
        false
    }
    /// The GPU tier changed (`gpu_retier`, LLP 1139.003 D2): true when the
    /// surface released its renderer to remake it at the new rung.
    fn retier(&mut self) -> bool {
        false
    }
    /// Drain an error discovered while rendering or advancing committed state.
    fn take_error(&mut self) -> Option<SurfaceError> {
        None
    }
    /// Prefer an sRGB view of an SDR target, offscreen or a window's, letting
    /// the target encode linear RGB. The surface must honour the format passed
    /// to `render`.
    fn srgb_target(&self) -> bool {
        false
    }
    /// Draw above SDR white (LLP 1100 D12b): where the platform can, the
    /// target is `Rgba16Float` in extended sRGB, up to [`Frame::headroom`].
    /// Asked once, when the canvas is created.
    fn high_dynamic_range(&self) -> bool {
        false
    }
    /// The SDR target's RGB primaries. Display P3 is granted only when the
    /// target supports it; a granted HDR request keeps extended sRGB.
    /// Asked when the target is configured, including after restoration.
    fn color_space(&self) -> ColorSpace {
        ColorSpace::Srgb
    }
    /// The target's granted RGB primaries, after `device_ready` and before
    /// preparation or drawing, on attachment, device restoration and retiering.
    /// HDR uses sRGB primaries; its range is reported separately by headroom.
    /// Offscreen and Android hardware-buffer targets always report sRGB.
    /// Every native readback reports sRGB before capture, including after
    /// detachment, then restores any P3 presentation grant after capture.
    fn color_space_granted(&mut self, _space: ColorSpace) {}
    /// The current destination for a bound colour. Called before preparing or rendering
    /// for a window, hardware buffer or native readback.
    fn color_target(&mut self, _target: ColorTarget) {}
    /// Every output pixel of this instance has alpha one under its current
    /// clear/background policy. Evaluated after binding, never by surface type.
    /// Allows a host to present a full-window canvas beneath its UI. On Android
    /// that is a `SurfaceView` the system compositor takes as its own layer; a
    /// canvas that is not opaque is composed into the window instead, so every
    /// frame it draws makes HWUI redraw the window.
    fn opaque(&self) -> bool {
        false
    }
    /// Deliver raw device events inside the canvas to [`Surface::input`] (LLP 1046.002 S1).
    /// On macOS, the canvas's Contract pointer, wheel and context menu handlers also run.
    fn wants_input(&self) -> bool {
        false
    }
    /// Whether this canvas reads gamepads; a host whose pad service costs
    /// something to open (Apple's GameController) opens it only for one that
    /// does. Every canvas that takes input does unless it says otherwise.
    fn wants_pads(&self) -> bool {
        self.wants_input()
    }
    /// One device event in canvas points, stamped with the host's clock.
    fn input(&mut self, _event: &InputEvent) {}
    /// Why the surface requested this frame, sampled before rendering during a platform trace.
    fn draw_reasons(&self, _input_poll: bool, _record: &mut dyn FnMut(&str)) {}
    /// Remember this completed draw for the trace and return samples consumed since its predecessor.
    fn finish_draw_trace(&mut self, _traced: bool) -> Option<u64> {
        None
    }
    /// Whether the event the last [`Surface::input`] took changed what the
    /// canvas shows, as [`Surface::frame_ready`] answers for `render`. False
    /// asks for no frame, so a resting scene can take a sensor's samples or a
    /// touch that lands on nothing without the host drawing it again; a
    /// frame already owed is still drawn. True by default: every input draws.
    fn input_changed(&self) -> bool {
        true
    }
    /// The host can poll queued input separately from a requested draw.
    fn poll_input_before_draw(&mut self) {}
    /// A live display callback with only device input pending. A surface that
    /// queues its input can tick it here and keep its last complete picture.
    /// Pending requests another callback for input that has yet to reach a tick.
    fn redraw_for_input(&mut self, _now_ms: f64, _period_ms: f64) -> std::task::Poll<bool> {
        std::task::Poll::Ready(true)
    }
    /// A completed draw left device input waiting for a simulation tick.
    fn input_pending(&self) -> bool {
        false
    }
    /// Strings posted to the app, drained after render, input and agent calls (S2).
    /// The host consumes `"exact:audio"` and [`haptics::Haptic::message`]'s instead.
    /// On iOS/tvOS it asks for the app's `audio_session` configuration and activation;
    /// first success sends no reply. Failure sends `Lifecycle::Interrupted`,
    /// retries after 300 live display-link frames, on becoming visible or a
    /// gesture, and sends `Lifecycle::Resumed` only on recovery. An interruption
    /// without `shouldResume` blocks automatic retries until visibility or input.
    /// Before making a surface, iOS/tvOS prepare an unclaimed session as ambient,
    /// without activation: output started before the request mixes with other
    /// apps and obeys the ring/silent switch. The driver's frozen clock skips
    /// preparation and opens no output. With `EXACT_AGENT_TIMING=platform`,
    /// preparation runs, but the driver drops requests, leaving ambient in force.
    fn messages(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// The surface's public record — one JSON object — when it changed since last
    /// asked. The host offers it to the app as `exactSurface("<name>")`, with the
    /// module's `presented` member added (LLP 1009), a name the record
    /// cannot use. The first live instance owns a surface name; other
    /// instances cannot publish or clear its record.
    fn published(&mut self) -> Option<String> {
        None
    }
    /// Enable bounded, read-only performance collection for an authored HUD.
    /// Disabled by default; collection must not affect saved state or replay.
    fn set_performance_reporting(&mut self, _enabled: bool) {}
    /// The latest snapshot as a JSON object, without unavailable metrics or the module's
    /// own (`processMemoryBytes`, `gameHeapBytes`, `cpuSubmitMs`, `cpuSubmitMaxMs`).
    /// Called only while enabled, at most once a second; `now_ms` is the host's
    /// monotonic clock, polled while rendering is idle too.
    fn take_performance(&mut self, _now_ms: f64) -> Option<String> {
        None
    }
    /// Which picture the surface draws (a world restarted or restored draws a
    /// new one): a change makes the canvas's `presented` false until a frame
    /// of the new picture is presented.
    fn generation(&self) -> u64 {
        0
    }
    /// An agent request and reply as JSON objects; the host adds clock and size (S3).
    fn agent(&mut self, _request: &str) -> Option<String> {
        None
    }
    /// Child composition selected by this surface (LLP 1014).
    fn children_mode(&self) -> ChildrenMode {
        ChildrenMode::Overlay
    }
    /// The `index`th direct child's texture (created or resized; contents
    /// update in place) and its frame in the canvas's points — `x, y, width,
    /// height`, and its Contract `testId` (empty if unnamed). A `None` texture
    /// means the host composites this child (web/Linux). An empty name, no
    /// texture and an empty frame together mean it is gone.
    fn child(
        &mut self,
        _index: usize,
        _name: &str,
        _texture: Option<&wgpu::TextureView>,
        _frame: [f32; 4],
    ) {
    }
    /// Where the surface put the `index`th child: a 3×3 homography, row
    /// major, from the child's own points (origin at its top-left corner) to
    /// the canvas's points — the browser's `canvasTransform` — and its depth,
    /// larger nearer the eye, which orders hit-testing where children
    /// overlap (the browser's hit-test stack follows draw order). `None` is
    /// the kernel's frame, untouched. The host inverts the homography to
    /// hit-test and reports the mapped box to accessibility. A hidden placement
    /// excludes the subtree from painting, hit-testing and accessibility.
    fn placement(&self, _index: usize) -> Option<Placement> {
        None
    }
    /// The opacity a host compositing the `index`th placed child multiplies into
    /// it, 0 to 1. Visual only: hit-testing and accessibility are unchanged.
    fn placement_opacity(&self, _index: usize) -> f32 {
        1.0
    }
    /// The canvas's children as a texture (LLP 1014 D2, D3) — laid
    /// out by the kernel in the canvas's box, painted by the host at the
    /// canvas's scale, premultiplied RGBA — for the surface to sample;
    /// `None` when there are none. Called when the texture is created or
    /// replaced; its contents update in place.
    /// `previous` is the texture before the latest upload when requested by Composite.
    fn children(
        &mut self,
        _current: Option<&wgpu::TextureView>,
        _previous: Option<&wgpu::TextureView>,
    ) {
    }
}

/// Where a surface put a child (LLP 1014 D5): see [`Surface::placement`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Explicitly absent from presentation; `None` still means the kernel frame.
    pub hidden: bool,
    /// Child points to canvas points, row major, projective.
    pub homography: [f32; 9],
    /// Larger nearer the eye.
    pub depth: f32,
    /// Near/far clipping in child coordinates; each row is ax + by + c >= 0.
    /// Native geometry clips in the GPU; software compositors apply these rows.
    pub clip_depth: [[f32; 3]; 2],
}

/// Makes a surface.
pub type Factory = fn() -> Box<dyn Surface>;

/// An app's surfaces and the shaders they compile against.
pub struct Registry {
    /// Every surface: name, arity, factory.
    pub surfaces: &'static [(&'static str, usize, Factory)],
    /// Every shader the surfaces were reflected against: name and interface
    /// digest (the generated `SHADERS`, `exact-gpu-reflect`). A surface is
    /// not created until each has registered text at that interface
    /// ([`shaders`]).
    pub shaders: &'static [(&'static str, u64)],
}

/// The device and every canvas's surface.
pub struct Module {
    #[cfg(windows)]
    window: Option<window::WindowFrame>,
    registry: &'static Registry,
    requirements: &'static [grants::Requirements],
    refused: HashMap<&'static str, String>,
    #[cfg(not(target_arch = "wasm32"))]
    pipeline_cache: PipelineCache,
    #[cfg(not(target_arch = "wasm32"))]
    cache_artifact: Option<&'static str>,
    gpu: Option<Gpu>,
    instance: Option<wgpu::Instance>,
    device_lost: Arc<AtomicBool>,
    /// The first validation error no scope caught since the last
    /// [`Module::flush`] ([`Module::set_gpu`]).
    uncaptured: Arc<Mutex<Option<String>>>,
    instances: HashMap<u32, Instance>,
    next: u32,
    error: String,
    seekable: bool,
    frame_samples: bool,
    reduced_motion: bool,
    period_ms: f64,
    /// The host's last display callback and the device's thermal state ([`pace`]).
    host: (HostTiming, ThermalState),
    /// The tick's commands, recorded by every canvas rendered since the last
    /// flush (LLP 1009 D7).
    open: Option<frame::Open>,
    /// Acquisition threads hung up on, with their surfaces ([`release`]).
    retired: Vec<release::Retired>,
}

/// The wgpu device.
pub struct Gpu {
    /// The instance.
    pub instance: wgpu::Instance,
    /// The adapter.
    pub adapter: wgpu::Adapter,
    /// The device.
    pub device: wgpu::Device,
    /// Its queue.
    pub queue: wgpu::Queue,
}

/// Run `f` holding Android's swapchain lock. Acquiring threads present
/// there while the presenter's thread configures or releases other
/// canvases' surfaces, and wgpu-hal tears a Vulkan swapchain down after
/// `vkDeviceWaitIdle`, which requires the device's every queue to be
/// externally synchronized: wgpu-core's own lock orders a present against
/// submits, not against that. Each holds this for its call alone.
pub(crate) fn swapchains<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_os = "android")]
    static SWAPCHAINS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[cfg(target_os = "android")]
    let _held = SWAPCHAINS.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

mod presented;
mod recovery;

/// Frames a presented canvas may have queued for the compositor. Android
/// takes four. On a Galaxy Note 9 (Adreno 630, Android 10) at 150 Castle
/// Town players, its present waits on the GPU's frame before, and two in
/// flight held frames to the GPU's pace whenever its governor lowered the
/// clock (55-59 fps a tour stop, with stretches near 40; with three,
/// 58-60). With three, a frame begun at the vsync often found no image
/// free (the compositor releases one some 5 ms after it) and a kernel
/// stall of 8 ms then cost a refresh: about five a 90-second tour, none to
/// two with four, for some 0.6 frames more queued on average.
pub(crate) const FRAME_LATENCY: u32 = if cfg!(target_os = "android") { 4 } else { 2 };

struct Instance {
    name: String,
    arity: usize,
    factory: Factory,
    surface: Box<dyn Surface>,
    messages: Vec<String>,
    published: Option<String>,
    performance: performance::Reporting,
    /// An acquired image retained while the surface prepares a complete
    /// frame: it drops before `presentation`, its surface ([`release`]).
    held: Option<wgpu::SurfaceTexture>,
    /// Where the frames after an incomplete one render ([`frame::Scratch`]).
    #[cfg(not(target_arch = "wasm32"))]
    scratch: Option<frame::Scratch>,
    presentation: Option<SurfaceRef<wgpu::Surface<'static>>>,
    config: Option<wgpu::SurfaceConfiguration>,
    /// Buffers it renders into instead of a window ([`buffers`]).
    #[cfg(target_os = "android")]
    ring: Option<buffers::Ring>,
    /// The next texture, acquired off the presenter's thread (`acquire`).
    #[cfg(not(target_arch = "wasm32"))]
    acquire: acquire::Acquire,
    #[cfg(not(target_arch = "wasm32"))]
    readback: Option<readback::Readback>,
    #[cfg(not(target_arch = "wasm32"))]
    sampled: Option<readback::Rows>,
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
    layer: Option<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    storage_dirs: Option<[std::path::PathBuf; 3]>,
    #[cfg(not(target_arch = "wasm32"))]
    poll_input: bool,
    last_size: Option<(f32, f32)>,
    visibility: Option<Lifecycle>,
    interrupted: Option<Lifecycle>,
    outstanding: BTreeSet<String>,
    answered: BTreeSet<String>,
    bound: bool,
    /// Reconstructed surface awaits its last accepted bind once `finish_attach`
    /// has announced `device_ready` and `color_space_granted`.
    needs_rebind: bool,
    /// The inputs its last accepted bind gave its surface ([`Module::bind_changed_json`]).
    inputs: Vec<Value>,
    last_bind_at_ms: Option<f64>,
    has_color_inputs: bool,
    destination: ColorTarget,
    dirty: bool,
    input_dirty: bool,
    wake: wake::WakeState,
    #[cfg(exact_android_draw_trace)]
    draw_trace: android::DrawTrace,
    /// Its first frame has been handed to the compositor (`Module::seen`);
    /// shared with the callback that says so.
    seen: Arc<AtomicBool>,
    /// Whether its current picture has been presented, for its record.
    presented: presented::Presented,
    children: Option<Children>,
    children_generation: u32,
    /// Per-child textures (LLP 1014 D5), by index.
    each: Vec<Option<ChildTexture>>,
    child_geometry: Vec<Option<(String, [f32; 4])>>,
    /// Its target is extended sRGB (LLP 1100 D12b).
    hdr: bool,
    alpha_modes: Vec<wgpu::CompositeAlphaMode>,
    headroom: f32,
    /// When its next frame is due under its cap, and when its last drew ([`pace`]).
    cadence: pace::Cadence,
}

/// The format a window target's frames render in: its sRGB view when the
/// surface asked for one, else its own.
pub(crate) fn view_format(config: &wgpu::SurfaceConfiguration) -> wgpu::TextureFormat {
    config
        .view_formats
        .first()
        .copied()
        .unwrap_or(config.format)
}

/// One direct child's texture on the device (LLP 1014 D5).
struct ChildTexture {
    texture: wgpu::Texture,
    width: u32,
    height: u32,
}

/// A canvas's children, painted by the host, on the device (LLP 1014 D3),
/// and — for a surface that asked — the children before the latest upload.
struct Children {
    texture: wgpu::Texture,
    previous: Option<wgpu::Texture>,
    width: u32,
    height: u32,
    /// A Metal texture the host owns, imported by its pointer (LLP 1008 §9):
    /// the host renders the children into it and hands it over with no
    /// copy; `texture` is the import. A host that alternates between two
    /// hands each over in turn, so the import is kept by pointer.
    metal: Option<usize>,
}

impl Module {
    /// A module with no device yet.
    pub fn new(registry: &'static Registry) -> Module {
        Module {
            #[cfg(windows)]
            window: None,
            registry,
            requirements: &[],
            refused: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            pipeline_cache: PipelineCache::default(),
            #[cfg(not(target_arch = "wasm32"))]
            cache_artifact: None,
            gpu: None,
            instance: None,
            device_lost: Arc::new(AtomicBool::new(false)),
            uncaptured: Arc::default(),
            instances: HashMap::new(),
            next: 0,
            error: String::new(),
            seekable: false,
            frame_samples: false,
            reduced_motion: false,
            period_ms: 0.0,
            host: Default::default(),
            open: None,
            retired: Vec::new(),
        }
    }

    /// Adopt a device (the platform-specific loader made it).
    pub fn set_gpu(&mut self, gpu: Gpu) {
        self.set_gpu_inner(gpu, true);
    }

    pub(crate) fn set_gpu_inner(&mut self, gpu: Gpu, attach_layers: bool) {
        #[cfg(windows)]
        {
            self.window = None;
        }
        if self.gpu.is_some() {
            self.lose_device();
        }
        #[cfg(not(target_arch = "wasm32"))]
        for inst in self.instances.values_mut() {
            inst.readback = None;
            inst.sampled = None;
            inst.scratch = None;
        }
        // A frame recorded on another device is never submitted on this one.
        self.open = None;
        self.instance = Some(gpu.instance.clone());
        self.device_lost = Arc::new(AtomicBool::new(false));
        let lost = self.device_lost.clone();
        gpu.device.set_device_lost_callback(move |_, _| {
            lost.store(true, Ordering::Release);
            #[cfg(target_arch = "wasm32")]
            crate::web::notify_loss(&lost);
        });
        // Rendering and readback hold error scopes (`frame::Recording`); an
        // error outside them (preparing assets, say) is kept for the next
        // flush to report, where wgpu's default handler would abort.
        self.uncaptured = Arc::default();
        let uncaptured = self.uncaptured.clone();
        gpu.device.on_uncaptured_error(Arc::new(move |error| {
            let mut kept = uncaptured.lock().unwrap_or_else(|e| e.into_inner());
            kept.get_or_insert_with(|| error.to_string());
        }));
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.pipeline_cache = PipelineCache::for_module(&gpu.device, self.cache_artifact);
        }
        self.refused = grants::refusals(self.requirements, &gpu);
        for inst in self.instances.values_mut() {
            if self.refused.contains_key(inst.name.as_str()) {
                continue;
            }
            let destination =
                if let (Some(target), Some(config)) = (&inst.presentation, &mut inst.config) {
                    let caps = target.get_capabilities(&gpu.adapter);
                    inst.hdr = target::configure(&*inst.surface, &gpu.adapter, &caps, config);
                    inst.alpha_modes = caps.alpha_modes;
                    swapchains(|| target.configure(&gpu.device, config));
                    ColorTarget::of(config)
                } else {
                    if inst.config.is_some() {
                        continue;
                    }
                    // Web targets are reattached by web::recover; native offscreen
                    // surfaces use the same format as readback.
                    #[cfg(target_arch = "wasm32")]
                    continue;
                    #[cfg(not(target_arch = "wasm32"))]
                    ColorTarget::readback(inst.offscreen_format())
                };
            if let Err(e) = inst.finish_attach(&gpu, destination, true) {
                self.error = e.0;
                continue;
            }
        }
        self.gpu = Some(gpu);
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        if attach_layers {
            if let Err(error) = self.reattach_layers() {
                self.error = error;
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "tvos")))]
        let _ = attach_layers;
    }

    pub(crate) fn recovery_report(&mut self) -> String {
        let mut ids: Vec<_> = self.instances.keys().copied().collect();
        ids.sort_unstable();
        let rows: Vec<_> = ids
            .into_iter()
            .filter_map(|id| {
                let inst = self.instances.get_mut(&id)?;
                if self.refused.contains_key(inst.name.as_str()) {
                    return None;
                }
                let state = inst
                    .surface
                    .agent("{\"op\":\"state\"}")
                    .unwrap_or("null".into());
                Some(format!("{{\"id\":{id},\"preparation\":{state}}}"))
            })
            .collect();
        format!(
            "{{\"status\":\"recovered\",\"instances\":[{}]}}",
            rows.join(",")
        )
    }

    fn check_device(&mut self) {
        if self.gpu.is_some() && self.device_lost.load(Ordering::Acquire) {
            self.lose_device();
        }
    }

    /// The device, when loaded.
    pub fn gpu(&self) -> Option<&Gpu> {
        self.gpu
            .as_ref()
            .filter(|_| !self.device_lost.load(Ordering::Acquire))
    }

    /// Move an error no scope caught into [`Module::take_error`]; whether
    /// there was one.
    fn take_uncaptured(&mut self) -> bool {
        let kept = (self.uncaptured.lock())
            .unwrap_or_else(|e| e.into_inner())
            .take();
        kept.map(|e| self.error = e).is_some()
    }

    /// Consume the last failure's text, for the presenter to report once.
    pub fn take_error(&mut self) -> String {
        std::mem::take(&mut self.error)
    }

    /// The interface digest the module's Rust binds for shader `name`
    /// (LLP 1030 D8) — what a registered text must match; `None` for a
    /// name no surface here uses.
    pub fn expected_digest(&self, name: &str) -> Option<u64> {
        self.registry
            .shaders
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, d)| *d)
    }

    /// The shaders this module's surfaces bind against, by name.
    pub fn shader_names(&self) -> Vec<&'static str> {
        self.registry.shaders.iter().map(|(n, _)| *n).collect()
    }

    /// Register the text of shader `name` for this module's surfaces
    /// (LLP 1030 D8): validated, its interface checked against the one the
    /// binary binds. Every canvas is marked dirty on success, so the next
    /// frame renders through the new pipeline. `false`, with the reason in
    /// [`Module::take_error`], on a refusal.
    pub fn set_shader(&mut self, name: &str, text: String) -> bool {
        self.flush();
        let Some(expected) = self.expected_digest(name) else {
            self.error = format!("no shader named `{name}` in this module");
            return false;
        };
        match shaders::set_shader(name, text, Some(expected)) {
            Ok(()) => {
                for inst in self.instances.values_mut() {
                    inst.invalidate();
                }
                true
            }
            Err(e) => {
                self.error = e;
                false
            }
        }
    }

    fn fail<T>(&mut self, e: impl Into<String>) -> Option<T> {
        self.error = e.into();
        None
    }

    /// Create surface ownership without a device, target, or registered shaders.
    pub fn create_headless(&mut self, name: &str) -> Option<u32> {
        if let Some(error) = self.refused.get(name).cloned() {
            return self.fail(error);
        }
        let Some((_, arity, factory)) = self.registry.surfaces.iter().find(|(n, _, _)| *n == name)
        else {
            return self.fail(format!("no surface named `{name}` in this module"));
        };
        let mut surface = factory();
        let (wake, waker) = wake::WakeState::new();
        surface.set_waker(waker);
        self.insert(name, *arity, *factory, surface, wake, None)
    }

    fn insert(
        &mut self,
        name: &str,
        arity: usize,
        factory: Factory,
        mut surface: Box<dyn Surface>,
        wake: wake::WakeState,
        presentation: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    ) -> Option<u32> {
        self.next += 1;
        let id = self.next;
        let destination = presentation.as_ref().map_or_else(
            || {
                ColorTarget::readback(if surface.srgb_target() {
                    wgpu::TextureFormat::Rgba8UnormSrgb
                } else {
                    wgpu::TextureFormat::Rgba8Unorm
                })
            },
            |(_, config)| ColorTarget::of(config),
        );
        surface.clock(self.seekable);
        surface.reduced_motion(self.reduced_motion);
        if let Some(gpu) = &self.gpu {
            surface.device_ready(gpu.device.features(), gpu.device.limits());
            surface.color_space_granted(destination.space);
        }
        surface.color_target(destination);
        let (presentation, config) = presentation.map_or((None, None), |(target, config)| {
            (Some(SurfaceRef::new(target)), Some(config))
        });
        self.instances.insert(
            id,
            Instance {
                name: name.into(),
                arity,
                factory,
                surface,
                messages: Vec::new(),
                published: None,
                performance: performance::Reporting::default(),
                presentation,
                config,
                held: None,
                #[cfg(not(target_arch = "wasm32"))]
                scratch: None,
                #[cfg(target_os = "android")]
                ring: None,
                #[cfg(not(target_arch = "wasm32"))]
                acquire: Default::default(),
                #[cfg(not(target_arch = "wasm32"))]
                readback: None,
                #[cfg(not(target_arch = "wasm32"))]
                sampled: None,
                #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
                layer: None,
                #[cfg(not(target_arch = "wasm32"))]
                storage_dirs: None,
                #[cfg(not(target_arch = "wasm32"))]
                poll_input: false,
                last_size: None,
                visibility: None,
                interrupted: None,
                outstanding: BTreeSet::new(),
                answered: BTreeSet::new(),
                bound: false,
                needs_rebind: false,
                inputs: Vec::new(),
                last_bind_at_ms: None,
                has_color_inputs: false,
                destination,
                dirty: false,
                input_dirty: false,
                wake,
                #[cfg(exact_android_draw_trace)]
                draw_trace: Default::default(),
                seen: Default::default(),
                presented: Default::default(),
                children: None,
                children_generation: 0,
                each: Vec::new(),
                child_geometry: Vec::new(),
                hdr: false,
                alpha_modes: Vec::new(),
                headroom: 1.0,
                cadence: Default::default(),
            },
        );
        Some(id)
    }

    /// Release presentation resources, and drop or reconstruct surfaces whose
    /// GPU handles belong to the lost device.
    pub fn lose_device(&mut self) {
        let had_gpu = self.gpu.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        self.pipeline_cache.invalidate();
        #[cfg(windows)]
        {
            self.window = None;
        }
        // Detach the old device's loss latch before dropping anything so a
        // retired device's callback cannot look active for this module.
        self.device_lost = Arc::new(AtomicBool::new(false));
        // The recorded frame and its drawables go before their surfaces do.
        self.open = None;
        for inst in self.instances.values_mut() {
            self.retired.extend(inst.release());
            inst.seen = Arc::new(AtomicBool::new(false));
            inst.cadence.rest();
            // Notify retained surfaces that module-owned child GPU views are gone
            // before dropping them or calling `device_lost`. Textureless geometry
            // slots hold no GPU resources and stay intact for retained surfaces.
            if inst.children.is_some() {
                inst.surface.children(None, None);
                inst.children = None;
            }
            for (index, slot) in inst.each.iter_mut().enumerate() {
                if slot.take().is_some() {
                    inst.surface.child(index, "", None, [0.0; 4]);
                }
            }
            let retained = inst.surface.device_lost();
            inst.answered.clear();
            inst.outstanding.clear();
            if had_gpu && !retained {
                inst.each.clear();
                inst.child_geometry.clear();
                inst.reconstruct(self.seekable, self.reduced_motion);
            }
            inst.invalidate();
        }
        self.gpu = None;
    }

    /// Whether this canvas has a device and presentation target.
    pub fn has_device(&self, id: u32) -> bool {
        self.gpu.is_some()
            && !self.device_lost.load(Ordering::Acquire)
            && self
                .instances
                .get(&id)
                .is_some_and(|i| i.presentation.is_some() || i.has_ring())
    }

    /// The display's frame period, from the host, for every frame that follows.
    pub fn set_period(&mut self, period_ms: f64) {
        self.period_ms = if period_ms.is_finite() && period_ms > 0.0 {
            period_ms
        } else {
            0.0
        };
    }

    /// Set once by an agent host: every frame honours the seekable clock.
    pub fn set_seekable(&mut self, on: bool) {
        self.flush();
        if self.seekable == on {
            return;
        }
        self.seekable = on;
        for inst in self.instances.values_mut() {
            inst.surface.clock(on);
            inst.drain();
        }
    }

    /// Tell every canvas the host's motion preference (LLP 1181 D7).
    pub fn set_reduced_motion(&mut self, reduce: bool) {
        if self.reduced_motion == reduce {
            return;
        }
        self.flush();
        self.reduced_motion = reduce;
        for inst in self.instances.values_mut() {
            inst.surface.reduced_motion(reduce);
            inst.invalidate();
            inst.drain();
        }
    }

    /// Deliver host lifecycle codes: 0 hidden, 1 visible, 2 interrupted, 3 resumed,
    /// 4 activated. Unknown codes are ignored, including from a newer host.
    pub fn lifecycle(&mut self, id: u32, code: u32) {
        self.settle(id);
        let event = match code {
            0 => Lifecycle::Hidden,
            1 => Lifecycle::Visible,
            2 => Lifecycle::Interrupted,
            3 => Lifecycle::Resumed,
            4 => Lifecycle::Activated,
            _ => return,
        };
        if let Some(inst) = self.instances.get_mut(&id) {
            match event {
                Lifecycle::Hidden | Lifecycle::Visible => inst.visibility = Some(event),
                Lifecycle::Interrupted | Lifecycle::Resumed => inst.interrupted = Some(event),
                Lifecycle::Activated => {}
            }
            inst.surface.lifecycle(event);
            inst.drain();
        }
    }

    /// Drain the strings posted since the host last asked, exactly once.
    pub fn take_messages(&mut self, id: u32) -> Vec<String> {
        self.instances
            .get_mut(&id)
            .map(|i| std::mem::take(&mut i.messages))
            .unwrap_or_default()
    }

    /// Take the latest changed public record exactly once, with its
    /// `presented` member; the last record again when only that changed.
    pub fn take_published(&mut self, id: u32) -> Option<String> {
        let inst = self.instances.get_mut(&id)?;
        inst.presented.take(inst.published.take())
    }

    /// Ask this canvas an agent question; an answer or posted message marks it dirty.
    pub fn agent(&mut self, id: u32, request: &str) -> Option<String> {
        self.settle(id);
        self.check_device();
        let Some(inst) = self.instances.get_mut(&id) else {
            return self.fail("no such canvas");
        };
        let reply = inst.surface.agent(request);
        let messages = inst.surface.messages();
        if reply.is_some() || !messages.is_empty() {
            inst.invalidate();
        }
        inst.messages.extend(messages);
        if let Some(record) = inst.surface.published() {
            inst.published = Some(record);
        }
        if let Some(SurfaceError(e)) = inst.surface.take_error() {
            self.error = e;
            return None;
        }
        reply
    }

    /// New inputs for a canvas; a refusal is reported and the surface keeps
    /// its last accepted inputs.
    pub fn bind(&mut self, id: u32, inputs: &[Value], at_ms: Option<f64>) -> bool {
        self.bind_inputs(id, inputs, at_ms, false)
    }

    fn bind_inputs(&mut self, id: u32, inputs: &[Value], at_ms: Option<f64>, tagged: bool) -> bool {
        self.settle(id);
        self.check_device();
        let Some(inst) = self.instances.get_mut(&id) else {
            return self.fail::<()>("no such canvas").is_some();
        };
        match inst.surface.bind(inputs, at_ms) {
            Ok(()) => {
                inst.drain();
                inst.bound = true;
                inst.has_color_inputs =
                    tagged && binding::has_color(inputs, inst.surface.rest_arguments());
                inst.inputs = inputs.to_vec();
                inst.last_bind_at_ms = at_ms;
                inst.invalidate();
                #[cfg(windows)]
                if inst.surface.is_empty() {
                    self.discard_window_picture(id);
                }
                true
            }
            Err(SurfaceError(e)) => {
                self.error = e;
                false
            }
        }
    }

    /// Drain wanted asset names once; refuse absolute, escaping or non-ASCII paths.
    pub fn take_assets(&mut self, id: u32) -> AssetChanges {
        let Some(inst) = self.instances.get_mut(&id) else {
            self.error = "no such canvas".into();
            return AssetChanges::default();
        };
        let mut wanted = Vec::new();
        let AssetChanges {
            requests: requested,
            retired,
        } = inst.surface.assets();
        if !retired.is_empty() {
            inst.invalidate();
        }
        for name in &retired {
            inst.answered.remove(name);
            inst.outstanding.remove(name);
        }
        for name in requested {
            if !asset_name(&name) {
                self.error =
                    format!("asset `{name}`: expected a relative asset path without .. segments");
            } else if !inst.answered.contains(&name) && !inst.outstanding.contains(&name) {
                inst.outstanding.insert(name.clone());
                wanted.push(name);
            }
        }
        AssetChanges {
            requests: wanted,
            retired,
        }
    }

    /// Deliver one requested asset, with None for a missing file; works without a device.
    pub fn asset(&mut self, id: u32, name: &str, bytes: Result<&[u8], AssetError>) -> bool {
        self.settle(id);
        self.check_device();
        if !asset_name(name) {
            self.error = format!("asset `{name}`: invalid relative asset path");
            return false;
        }
        let Some(inst) = self.instances.get_mut(&id) else {
            self.error = "no such canvas".into();
            return false;
        };
        if !inst.outstanding.remove(name)
            && !(inst.answered.contains(name) && inst.surface.accepts_asset_update(name))
        {
            self.error = format!("asset `{name}`: not requested by this surface");
            return false;
        }
        inst.answered.insert(name.into());
        inst.surface.asset(name, bytes);
        if let (Some(gpu), Some(config)) = (&self.gpu, &inst.config) {
            inst.surface
                .prepare_assets(&gpu.device, &gpu.queue, view_format(config));
        }
        inst.drain();
        inst.invalidate();
        if let Some(SurfaceError(error)) = inst.surface.take_error() {
            self.error = error;
            return false;
        }
        true
    }

    /// Capture state without advancing the surface or consuming its publications.
    pub fn carry(&mut self, id: u32) -> Result<Option<Vec<u8>>, SurfaceError> {
        self.check_device();
        let inst = self
            .instances
            .get_mut(&id)
            .ok_or_else(|| SurfaceError("no such canvas".into()))?;
        inst.surface.carry()
    }

    /// Restore atomically; successful state is published before the next frame.
    pub fn restore(&mut self, id: u32, bytes: &[u8], mode: Restore) -> bool {
        self.settle(id);
        self.check_device();
        let Some(inst) = self.instances.get_mut(&id) else {
            self.error = "no such canvas".into();
            return false;
        };
        match inst.surface.restore(bytes, mode) {
            Ok(()) => {
                // Outputs from the replaced state (including fresh setup) must not
                // be delivered alongside the restored state. Refusals keep them.
                inst.messages.clear();
                inst.published = None;
                inst.presented.forget_record();
                inst.presented.reset();
                inst.drain();
                inst.invalidate();
                true
            }
            Err(error) => {
                self.error = error;
                false
            }
        }
    }

    /// Whether a canvas's last render went without a drawable (`acquire`):
    /// the presenter renders it again when the module says one arrived.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn starved(&self, id: u32) -> bool {
        self.instances.get(&id).is_some_and(|i| i.acquire.starved())
    }

    /// Whether a render of the canvas has something to do (`acquire`): its
    /// drawable in flight has landed, or none is in flight. A presenter
    /// skips the render of a starved canvas while this is `false`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn landed(&self, id: u32) -> bool {
        self.instances.get(&id).is_some_and(|i| i.acquire.landed())
    }

    /// Every command submitted to the device so far, complete (LLP 1008 §9):
    /// a host that hands the module textures it renders itself waits here
    /// before drawing into one the module may still be reading.
    pub fn sync(&mut self) -> bool {
        self.flush();
        match self.gpu() {
            Some(gpu) => gpu
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                })
                .is_ok(),
            None => false,
        }
    }

    /// Drop a canvas's surface.
    pub fn destroy(&mut self, id: u32) {
        self.settle(id);
        if let Some(inst) = self.instances.get(&id) {
            inst.wake.kill();
        }
        self.release(id);
        self.instances.remove(&id);
    }

    /// A canvas's picture as pixels, rendered again into a module-owned
    /// texture (LLP 1014: a canvas nested under a canvas painted through its
    /// surface paints this into its ancestor's capture), and whether the
    /// surface wants another frame. Nothing before the first bind.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn readback(&mut self, id: u32, frame: &Frame) -> Option<(fixture::Pixels, bool)> {
        let (width, height) = frame.pixels();
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        let mut data = vec![0; len];
        let wants = self.readback_into(id, frame, &mut data)?;
        Some((
            fixture::Pixels {
                width,
                height,
                data,
            },
            wants,
        ))
    }
}

/// Run a future to completion on this thread. wgpu's adapter and device
/// requests are futures that complete synchronously on native backends;
/// this is the whole executor they need.
pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn noop(_: *const ()) {}
    fn clone(p: *const ()) -> RawWaker {
        RawWaker::new(p, &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    // SAFETY: the vtable's functions do nothing and the data pointer is null and never read.
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut cx = Context::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

mod pipeline_cache;
pub use pipeline_cache::PipelineCache;
mod device;
pub mod grants;
pub use device::{
    load_gpu, load_gpu_with_requirements, requested_features, requested_limits, DeviceFailure,
    DeviceFailureKind,
};

pub mod android;
#[cfg(not(target_arch = "wasm32"))]
pub mod fixture;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

mod asset_name;
pub use asset_name::asset_name;

mod panic;
pub(crate) use panic::report_panics;
