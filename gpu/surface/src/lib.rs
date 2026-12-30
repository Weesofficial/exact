//! A canvas that an app draws with its own shaders (LLP 1009).
//!
//! The app's crate implements [`Surface`] and names the type under `surfaces` in `app.json`.
//! A host mounts it for the `canvas` that names it, and [`Stage`] runs it in `cargo test`.
#![forbid(unsafe_code)]

mod args;
mod glyphs;
mod gpu;
mod input;
mod link;
mod pipeline;
mod rows;
mod runner;
mod stage;
mod steps;

pub use args::{Arg, Args, check};
pub use exact_gpu_device::{
    self as device, BindGroup, BindGroupLayout, Binding, BindingKind, BindingLayout,
    BindingResource, Buffer, Command, Format, Frame, Handle, Stages, Texture, Topology,
    VertexFormat,
};
#[doc(hidden)]
pub use glyphs::Boxes;
pub use glyphs::{Bitmap, Font, Glyphs, Metrics, Pixels};
pub use gpu::{Gpu, Pass, VertexBuffer};
pub use input::{Edit, Input, Key, Modifiers, Phase, Pinch, Pointer, PointerKind, Wheel};
#[cfg(feature = "capture")]
#[doc(hidden)]
pub use link::Capture;
#[doc(hidden)]
pub use link::Typed;
pub use link::{Full, Link, MAX_MESSAGE_BYTES, MAX_MESSAGES};
pub use pipeline::{Blend, Bundle, Pipeline, Shader};
pub use rows::Rows;
pub use runner::{Answer, Runner};
pub use stage::Stage;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

/// The longest record that [`Cx::publish`] takes, in bytes.
pub const MAX_RECORD_BYTES: usize = 65_536;
/// How much of a text [`Cx::describe`] and [`Gpu::describe`] pass on, in bytes.
pub const MAX_DESCRIPTION_BYTES: usize = 65_536;

/// Why a surface cannot go on. It ends the surface, not the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);
impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        Self(why.into())
    }
}
impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self(why)
    }
}
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Refusal {}

/// A drawing that lives as long as its `canvas`. Every call is made on the surface's own
/// frame thread, so the type needs no locks and need not be `Send`.
pub trait Surface: Sized {
    /// A generated canvas with bindings timestamped on the display clock uses that same
    /// origin for View::time and Next::At.
    #[doc(hidden)]
    const DISPLAY_CLOCK: bool = false;
    /// The arguments that the `canvas` passes, all of them. The build refuses a `canvas` that
    /// passes others.
    const ARGS: &'static [Arg] = &[];
    /// Every render pipeline, which the build reads and compiles. Declare the same list for
    /// every target: a [`Pass`] names a pipeline by its place in it.
    const PIPELINES: &'static [Pipeline];

    /// Runs once for each mount, before there is a GPU.
    fn new(cx: &mut Cx) -> Result<Self, Refusal>;
    /// Makes buffers and textures. Runs before the first `draw`, and again after the system
    /// has taken the GPU away, when every handle from before is dead.
    fn device(&mut self, gpu: &mut Gpu<'_>) -> Result<(), Refusal>;
    /// Takes the latest arguments, before the first `draw` and after a change. Values that
    /// changed again before a frame are skipped.
    fn args(&mut self, _args: &Args, _cx: &mut Cx) -> Result<(), Refusal> {
        Ok(())
    }
    /// Takes one event. A `draw` follows.
    fn input(&mut self, _input: Input<'_>, _cx: &mut Cx) {}
    /// Draws once after an event, a resize or a wake, and when [`Next`] asked for it.
    /// Without a [`Gpu::pass`] the picture stays as it is.
    fn draw(&mut self, view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal>;
}

/// When to draw again if nothing else happens first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Only after an event, a resize or a wake. A surface at rest costs no work.
    Rest,
    /// Once [`View::time`] has reached this time.
    At(Duration),
    /// On the display's next update.
    Frame,
}

/// What a `draw` draws into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// Pixels for each point.
    pub scale: f32,
    /// When the display shows this frame, counted from the mount's first frame.
    pub time: Duration,
    /// Whether the surface's window takes input. A surface starts with focus.
    pub focused: bool,
    /// Whether an assistive service reads the canvas. A change asks for a draw.
    pub read: bool,
}

/// What a surface says to the app, and how another thread wakes it.
pub struct Cx {
    waker: Waker,
    record: Option<String>,
    link: Link,
    glyphs: Box<dyn Fn() -> Box<dyn Glyphs> + Send>,
}
impl Cx {
    /// Open an `app:/data/` file read-only on Windows. The app must declare an
    /// `fs.read` grant covering the path. Drop the handle after decoding a capture.
    #[cfg(any(windows, test, feature = "test-files"))]
    pub fn open_granted_file(&self, name: &str) -> Result<std::fs::File, Refusal> {
        self.link.open_granted_file(name)
    }

    /// Calls the action that `message=` names on the `canvas`, once for each text and in the
    /// order sent. It never waits: with no room for the text it answers [`Full`].
    pub fn send(&mut self, text: impl Into<String>) -> Result<(), Full> {
        self.link.send(text.into())
    }
    /// Gives the app a JSON object, which it reads with `exactSurface(name)`. The app sees the
    /// newest one: an object that it has not read yet is replaced.
    pub fn publish(&mut self, json: impl Into<String>) -> Result<(), Refusal> {
        let json = json.into();
        let text = json.trim();
        if json.len() > MAX_RECORD_BYTES || !text.starts_with('{') || !text.ends_with('}') {
            return Err(
                format!("Publish one JSON object of at most {MAX_RECORD_BYTES} bytes.").into(),
            );
        }
        self.record = Some(json);
        Ok(())
    }
    /// Says in words what the picture shows, for a screen reader. It reads the newest text after
    /// the canvas's `aria-label`. Only the first [`MAX_DESCRIPTION_BYTES`] are passed on.
    pub fn describe(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.link.describe(Rows {
            text,
            ..Rows::default()
        });
    }
    /// Draws in the platform's fonts: `ui-monospace`, `system-ui`, and each `font` that the
    /// Contract declares, by its name. Take it in [`Surface::new`] and keep it, since it holds
    /// the fonts that it has found. In a [`Stage`] every cluster is a filled box.
    pub fn glyphs(&self) -> Box<dyn Glyphs> {
        (self.glyphs)()
    }
    /// A handle that any thread can keep to ask for a frame and to send messages.
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }
}

/// Reaches the surface and the app from any thread.
#[derive(Clone)]
pub struct Waker(Arc<Wake>);
struct Wake {
    woken: AtomicBool,
    signal: Box<dyn Fn() + Send + Sync>,
    link: Link,
}
impl Waker {
    pub(crate) fn new(signal: impl Fn() + Send + Sync + 'static, link: Link) -> Self {
        Self(Arc::new(Wake {
            woken: AtomicBool::new(false),
            signal: Box::new(signal),
            link,
        }))
    }
    /// Asks for one `draw`. Store what the `draw` reads before the call.
    ///
    /// Calls before the `draw` begins ask for one `draw` together. A call during a `draw` asks
    /// for one more, and a call after the unmount does nothing.
    pub fn wake(&self) {
        self.0.woken.store(true, SeqCst);
        (self.0.signal)();
    }
    /// Sends what [`Cx::send`] does, and asks for no `draw`. A hidden surface sends too. After
    /// the unmount nobody hears it.
    pub fn send(&self, text: impl Into<String>) -> Result<(), Full> {
        self.0.link.send(text.into())
    }
    /// Positions input method candidates on Apple hosts. Give the top of the insertion
    /// point and the line height in canvas points, after scrolling and scaling.
    pub fn set_text_cursor(&self, at: [f32; 2], height: f32) {
        #[cfg(feature = "text-cursor")]
        self.0.link.set_text_cursor(at, height);
        #[cfg(not(feature = "text-cursor"))]
        let _ = (at, height);
    }

    pub(crate) fn take(&self) -> bool {
        self.0.woken.swap(false, SeqCst)
    }
    pub(crate) fn woken(&self) -> bool {
        self.0.woken.load(SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawer_opens_the_source_through_its_own_mount() {
        struct Editor;
        impl Surface for Editor {
            const ARGS: &'static [Arg] = &[Arg::string("source")];
            const PIPELINES: &'static [Pipeline] = &[];
            fn new(_: &mut Cx) -> Result<Self, Refusal> {
                Ok(Self)
            }
            fn args(&mut self, args: &Args, cx: &mut Cx) -> Result<(), Refusal> {
                let file = cx.open_granted_file(args.string("source")?)?;
                assert_eq!(
                    std::io::read_to_string(file).unwrap(),
                    include_str!("../Cargo.toml")
                );
                Ok(())
            }
            fn device(&mut self, _: &mut Gpu<'_>) -> Result<(), Refusal> {
                Ok(())
            }
            fn draw(&mut self, _: &View, _: &mut Gpu<'_>) -> Result<Next, Refusal> {
                Ok(Next::Rest)
            }
        }
        let args = Args::default().with_string("source", "app:/data/source");
        let mut other = Stage::<Editor>::new().unwrap();
        let mut editor = Stage::<Editor>::new().unwrap();
        editor.set_file_opener(|name| {
            assert_eq!(name, "app:/data/source");
            std::fs::File::open("Cargo.toml").map_err(|e| e.to_string().into())
        });
        editor.args(&args).unwrap();
        assert!(other.args(&args).is_err());
    }
}
