//! The plan runner.
//!
//! @ref LLP 1004 D4 (data comes from a Rust data source through one seam)
//! @ref LLP 1004 D5 (a dev reload is a restart)
//! @ref LLP 0485 §8 (the update loop; research)
//!
//! A [`Runner`] loads one validated plan against one [`DataSource`] and drives
//! one kernel. Nothing here is app-specific: the plan is data, the data source
//! is the app's Rust crate behind one trait, and the kernel is the consumer of
//! every op the runner emits.
//!
//! - [`vm`] — the expression VM: a stack machine over [`Value`]s, one
//!   dispatch loop, typed traps, never UB.
//! - [`stdlib`] — the roster's implementations, once.
//! - [`strings`] — strings as JavaScript has them: order, `slice` and
//!   `replaceAll` over UTF-16 code units.
//! - [`compare`] — value identity, substitution and `==`, once.
//! - [`held`] — a settled resource's value; a compiled one no one else
//!   holds is released to the plan's bytes.
//! - [`bridge`] — values to kernel props and style rows, through the kernel's
//!   own `set_dynamic`.
//! - [`delivery`] — what this binary and its update store know about
//!   delivery (LLP 1030 D7): one resource the runner answers itself.
//! - [`device`] — `device.*` grants and the one table every host's
//!   permission spelling derives from (LLP 1069.008).
//! - [`instance`] — the instance tree: nodes, `if`/`match` arms, keyed
//!   `for` rows, and the ops that keep the kernel equal to it.
//! - [`runner`] — boot, actions, events, resources, timers, the clock.
//! - [`agent`] — the agent API's read operations (`tree`, `state`, `logs`),
//!   answered from the runner and kernel for every host.
//! - [`head`] — the document's head: the active `head` elements' fields,
//!   for every host's page, window or scene title (LLP 1048.003 D1).
//! - [`uses`] — what a plan uses beyond the core, from its bytes (LLP 1047
//!   D2): what a host must link to run it.
//!
//! Time is a number the host supplies (`Runner::advance`); timers fire from it,
//! so an agent seeks instead of waiting — the same clock discipline as
//! `exact-motion`.

#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(test, deny(unsafe_code))]
#![deny(missing_docs)]

pub mod activation;
pub mod agent;
pub mod auth;
pub mod bridge;
pub mod canvas_capture;
pub use bridge::icon_of;
pub mod commands;
pub mod compare;
mod conform;
pub mod decorations;
pub mod delivery;
pub mod design;
pub mod desktop;
pub mod device;
pub mod entry;
pub mod failure;
pub mod fetch_template;
pub mod file_pickers;
mod format;
/// The native hosts' frame-health reducer (LLP 1079.000 §5.1): Apple's and Android's collectors.
pub mod frame_health;
pub mod geometry;
pub mod grants;
pub mod hardened;
pub mod head;
pub mod held;
pub mod instance;
pub mod json;
pub mod launch_env;
pub mod list_api;
pub mod listen;
pub mod lists;
pub mod local_network;
pub mod orientation;
pub mod page;
pub mod perf;
pub mod presence;
pub mod process;
mod program;
pub use program::Program;
pub mod host_work;
pub mod request;
pub use host_work::HostWork;
/// The data handler for a BiDi message from a named browser sandbox (LLP 1020.002 D9).
pub const SCRIPT_MESSAGE: &str = "event:script.message";

/// Whether a package calls this source as a handler with JSON arguments and a JSON result.
pub fn is_package_handler(source: &str) -> bool {
    source.starts_with("tool:") || source == SCRIPT_MESSAGE
}

pub mod runner;
pub use runner::QueuedSendReplacer;
pub mod sandbox;
pub mod save_file;
/// The picker's helpers a host shares (LLP 1069.002): types by name,
/// `accept` matching, the HEIC rule, a `type @t` answer's paths.
pub use runner::picker as picker_support;
/// A received share's helpers a host shares (LLP 1133.024 D2, D3).
pub use runner::picker::shared as share_in;
pub mod canvas_performance;
pub mod machine;
pub mod midi;
pub mod native_geometry;
pub mod rows;
pub mod secrets;
pub mod share;
pub mod share_ack;
pub mod show_file;
pub mod sound;
pub mod stdlib;
pub mod storage;
pub mod store;
pub mod stream_timing;
pub mod strings;
pub mod surface_record;
pub mod time;
pub mod tools;
mod transfer;
pub mod transport;
pub mod upload;
pub mod uses;
pub mod viewport;
pub mod viewport_reads;
pub mod vm;
pub mod wakelock;

pub use delivery::Delivery;
pub use exact_canvas;
pub use exact_plan::{Items, Str, Value};
pub use format::formatting;
pub use head::Head;
pub use instance::{DocNode, DocTree, DocTreeError, ListLinks, SurfaceUpdate, LISTS};
pub use list_api::{set_bootstrap_extent, set_lead_scale};
pub use list_api::{
    Align, AnchorCorrection, CollectionFeedback, CollectionFill, CollectionFixed, CollectionRow,
    CollectionSnapshot, FeedbackError, ListAxis, ReorderBinding, ReorderEnding, ReorderFrame,
    ReorderGeometry, ReorderPhase, ReorderProgress, ReorderStart, ReorderStep, ReorderToken,
    ReorderWrapper, RowMeasurement,
};
pub use page::Page;
pub use process::{ProcessOp, WorkClock, PROCESS_URL};
pub use request::{
    io_grants, Answer, CacheMode, CompletionTiming, Dispatch, FailureKind, HttpScheduling,
    LongPoll, Message, Outcome, Placement, Redirect, Reply, Request, RequestClass, RequestOut,
    Response, RetryReader, Retrying, SocketOp, SocketOrigin, SocketSend, SurfaceOutcome,
    SurfaceRequest, Work, BODY_TO_HELD_BYTES, BODY_WRITTEN, LONG_POLL_REPLY, MAX_BODY_FROM_PATH,
    MAX_BODY_TO_BYTES, MAX_HOST_WORK_BYTES, MAX_TIMEOUT_MS, NATIVE_URL,
};
pub use runner::{
    canvas_engine, launch_matches, press_writes_router, routing, virtual_frame, Advanced, Announce,
    AuthLinks, BackgroundState, BlockPlacement, CallOrigin, CanvasEngine, CanvasLink, CanvasList,
    Carried, Checkpoint, Command, Completion, CompletionCapability, CompletionReply,
    CompletionSubscription, Console, ControlValue, DataError, DataSource, DataSourceWrapper,
    DeviceLinks, DrawReply, DrawRequest, Drawn, DropEffect, DropEvent, Event, FieldSelection,
    FormatLink, Geometry, GeometryLink, Hold, HoldAnswer, InFlight, InputCommit, InputDetails,
    Interrupt, Intersection, KeyModifiers, KeyboardEvent, Limits, ListTextPolicy, ListTextPosition,
    MouseEvent, Native, NativeCall, NativeHandler, Overlaid, Picked, PickerLinks, PickerRequest,
    PointerEvent, PreloadWake, Report, Reporter, ResizeRect, ResourceChange, RouteInspector,
    RouterChange, RouterLink, Routing, Runner, RunnerError, RunnerLinks, ScrollEvent,
    SelectionDirection, SnapshotModule, SocketReader, SocketState, StackSplit, StreamCount,
    SurfaceAnswer, Target, Timed, UploadEnd, UploadMark, WheelEvent, Write, BACKGROUND,
    JOURNAL_RING, MAX_CLOCK_MS, PICKED, QUEUE_BOUND, RESIZE_UNDELIVERED, TIMER_FIRE_LIMIT,
    VIRTUAL_FRAME_MS,
};
pub use runner::{AppState, Forma, LiveApplied, LiveRefusal, Place};
pub use runner::{
    Audio, CallHow, Lists, ModuleLinks, Modules, PresenceSecrets, TextAxes, Tools, WakeHow,
};
pub use runner::{ModuleIdentity, ModuleInstance};
pub use upload::{UPLOAD_PROGRESS, UPLOAD_SENDING};
/// The binding core's names (LLP 1121 D12): what `contract forma gen rust`
/// writes (`pub const SURFACE_CARD: Token<Color>`) and resolves.
pub mod forma {
    pub use crate::runner::{
        ColorKind as Color, Font, Forma, Kind, LengthKind as Length, NumberKind as Number, Place,
        Token, TypeKind as Type,
    };
}
pub use secrets::{SecretLease, SecretWait, SharedSecrets};
pub use store::{Socket, SocketCall, Store, StoreChange, StoreError, StoreWrite};
pub use uses::{svg_filters, svg_islands, uses, Capability, Uses};
pub use viewport::{
    Contrast, Fold, Gamut, Hover, Pointer, Posture, Preferences, ScreenOrientation, ScreenReader,
    Update, Viewport,
};
pub use vm::Trap;

/// Timer admission observations shared by all hosts.
pub use runner::{
    frame_at_or_after, Admitted, IdleObservation, NativeTimer, TaskTiming, Wait, WaitKinds, Waits,
};

/// A test's directory, removed when dropped, so a test that fails or panics
/// leaves nothing in the system temp directory.
#[cfg(test)]
pub(crate) struct TempDir(pub(crate) std::path::PathBuf);

#[cfg(test)]
impl std::ops::Deref for TempDir {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(test)]
impl AsRef<std::path::Path> for TempDir {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
