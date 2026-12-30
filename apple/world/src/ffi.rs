//! C ABI bridge for `WorldView.swift` (`apple/world/include/exact_world.h`, LLP 1187.000,
//! LLP 1225.004 D2-D3).
//!
//! Zero process-global state: every handle is heap-allocated and owned exclusively
//! by the mounting `WorldView` until `exact_world_close` reclaims it. All frame
//! execution runs through `exact-game-mount` + `exact-game-host` + `HostLayer`.
//! No call here waits for the frame thread. `exact_world_mount` is defined by
//! the app's world table ([`crate::world_table`]) over [`mount_c`].

use crate::host::Status;
#[cfg(feature = "surface")]
use crate::surface::WorldRows;
use crate::{WorldAnchor, WorldHaptic, WorldRow, WorldSession, MAX_RECORD_BYTES};
use exact_game_core::PointerPhase;
use exact_game_host::{Level, ViewFacts};
#[cfg(feature = "surface")]
use exact_gpu_surface::{Input, Modifiers, Phase, Pinch, Pointer, PointerKind, Wheel};
use std::ffi::c_void;
use std::path::Path;
use std::slice;
use std::sync::Arc;

type WakeFn = Option<extern "C" fn(usize)>;

struct WakeCallback {
    context: usize,
    signal: WakeFn,
    release: WakeFn,
}

impl WakeCallback {
    fn fire(&self) {
        if let Some(f) = self.signal {
            f(self.context);
        }
    }
}

impl Drop for WakeCallback {
    fn drop(&mut self) {
        if let Some(f) = self.release {
            f(self.context);
        }
    }
}

enum HandleInner {
    Live {
        session: WorldSession,
        #[cfg(target_vendor = "apple")]
        host_layer: Option<exact_gpu_metal::HostLayer>,
        /// Retains the host wake source until `exact_world_close` so a terminal frame-thread
        /// refusal never cancels the wake before the main queue drains it (`Wave 6d B6`).
        _wake: Arc<WakeCallback>,
    },
    Ended {
        status: Status,
        _wake: Arc<WakeCallback>,
    },
}

/// Opaque handle returned by `exact_world_mount` and freed by [`exact_world_close`].
pub struct ExactWorldHandle {
    inner: HandleInner,
}

impl ExactWorldHandle {
    fn ended(reason: impl Into<String>, wake: Arc<WakeCallback>) -> *mut Self {
        Box::into_raw(Box::new(Self {
            inner: HandleInner::Ended {
                status: Status::ended_refused(reason.into()),
                _wake: wake,
            },
        }))
    }

    fn live_session(&self) -> Option<&WorldSession> {
        match &self.inner {
            HandleInner::Live { session, .. } => Some(session),
            HandleInner::Ended { .. } => None,
        }
    }
}

/// Borrows a caller-owned UTF-8 byte buffer strictly for the scope of `f`,
/// preventing any caller from fabricating an escaping or `'static` reference
/// (LLP 1225.004 D3).
unsafe fn with_utf8<R>(ptr: *const u8, len: usize, f: impl FnOnce(&str) -> R) -> Option<R> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `ptr` is valid for `len` bytes for this FFI call.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    let text = std::str::from_utf8(bytes).ok()?;
    Some(f(text))
}

mod hid;
pub use hid::hid_usage_to_w3c_code;

fn pressure_level(code: u8) -> Option<Level> {
    match code {
        0 => Some(Level::Nominal),
        1 => Some(Level::Fair),
        2 => Some(Level::Serious),
        3 => Some(Level::Critical),
        _ => None,
    }
}

/// The pixels the layer is given and the facts the world is sent, from one
/// rule: each side clamped to 1..=8,192 and taken through `ViewFacts::pixels`.
fn layer_facts(width_px: u32, height_px: u32, scale: f32) -> Option<([u32; 2], ViewFacts)> {
    let facts = crate::view_facts([width_px, height_px], scale);
    facts.pixels().ok().map(|pixels| (pixels, facts))
}

/// `exact_world_mount` over `registry`, the app's world table: mounts the world
/// `WorldView` names onto `metal_layer` and returns its owned handle. On any
/// synchronous mount refusal, returns a non-null ended handle carrying the
/// exact refusal diagnostic readable via [`exact_world_ended`] +
/// [`exact_world_take_refusal`] and freed via [`exact_world_close`]
/// (LLP 1225.004 D3).
///
/// # Safety
/// `surface_name` must point to `surface_name_len` valid UTF-8 bytes;
/// `save_dir` must be null or point to `save_dir_len` bytes. `metal_layer`
/// must be null or a live `CAMetalLayer`, passed on the main thread.
/// `wake_signal` and `wake_release`, if non-null, must be thread-safe C callbacks.
#[allow(clippy::too_many_arguments)]
pub unsafe fn mount_c(
    registry: &[WorldRow],
    surface_name: *const u8,
    surface_name_len: usize,
    save_dir: *const u8,
    save_dir_len: usize,
    metal_layer: *mut c_void,
    pixels: [u32; 2],
    scale: f32,
    wake_context: usize,
    wake_signal: WakeFn,
    wake_release: WakeFn,
) -> *mut ExactWorldHandle {
    let wake = Arc::new(WakeCallback {
        context: wake_context,
        signal: wake_signal,
        release: wake_release,
    });
    // Decode UTF-8 strictly scoped to this call; never escape borrowed slices.
    let name_owned = unsafe { with_utf8(surface_name, surface_name_len, str::to_owned) };
    let Some(name_owned) = name_owned else {
        return ExactWorldHandle::ended("world surface name is null or not valid UTF-8", wake);
    };
    let dir_owned = if save_dir.is_null() {
        None
    } else {
        match unsafe { with_utf8(save_dir, save_dir_len, |s| Path::new(s).to_path_buf()) } {
            Some(dir) => Some(dir),
            None => {
                return ExactWorldHandle::ended("world save directory is not valid UTF-8", wake);
            }
        }
    };
    // SAFETY: The caller's guarantees are passed on unchanged.
    unsafe {
        mount_with(
            registry,
            Some(name_owned.as_str()),
            dir_owned.as_deref(),
            metal_layer,
            pixels,
            scale,
            wake,
        )
    }
}

/// [`mount_c`] with the name and the directory decoded. The wake's release
/// runs once when the returned handle is closed via [`exact_world_close`].
///
/// # Safety
/// As [`mount_c`] for `metal_layer` and the callbacks.
#[allow(clippy::too_many_arguments)]
pub unsafe fn mount_in(
    registry: &[WorldRow],
    name: Option<&str>,
    save_dir: Option<&Path>,
    metal_layer: *mut c_void,
    pixels: [u32; 2],
    scale: f32,
    wake_context: usize,
    wake_signal: WakeFn,
    wake_release: WakeFn,
) -> *mut ExactWorldHandle {
    let wake = Arc::new(WakeCallback {
        context: wake_context,
        signal: wake_signal,
        release: wake_release,
    });
    // SAFETY: The caller's guarantees are passed on unchanged.
    unsafe { mount_with(registry, name, save_dir, metal_layer, pixels, scale, wake) }
}

unsafe fn mount_with(
    registry: &[WorldRow],
    name: Option<&str>,
    save_dir: Option<&Path>,
    metal_layer: *mut c_void,
    pixels: [u32; 2],
    scale: f32,
    wake: Arc<WakeCallback>,
) -> *mut ExactWorldHandle {
    let Some(surface_name) = name else {
        return ExactWorldHandle::ended("world surface name is missing", wake);
    };
    let Some(row) = registry.iter().find(|row| row.surface == surface_name) else {
        return ExactWorldHandle::ended(
            format!("the world table names no surface \"{surface_name}\""),
            wake,
        );
    };
    #[allow(unused_variables)]
    let Some((pixels, facts)) = layer_facts(pixels[0], pixels[1], scale) else {
        return ExactWorldHandle::ended("invalid world drawable size or scale", wake);
    };
    let wake_for_cb = Arc::clone(&wake);
    let wake_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake_for_cb.fire());
    let store = save_dir.map(Path::to_path_buf);

    #[cfg(target_vendor = "apple")]
    if !metal_layer.is_null() {
        let Some(main) = objc2::MainThreadMarker::new() else {
            return ExactWorldHandle::ended(
                "CAMetalLayer must be mounted on the main thread",
                wake,
            );
        };
        // SAFETY: `WorldView.swift` passes an unretained live `CAMetalLayer` pointer on main.
        let layer = unsafe { &*(metal_layer as *const objc2_quartz_core::CAMetalLayer) };
        let host = match exact_gpu_metal::HostLayer::new(layer, main) {
            Ok(host) => host,
            Err(why) => {
                return ExactWorldHandle::ended(
                    format!("Metal host layer setup failed: {why}"),
                    wake,
                );
            }
        };
        let window = crate::AppleWindow::Host(host.clone());
        let started = host
            .set_pixel_size(pixels, main)
            .and_then(|()| WorldSession::start_row(row, window, facts, wake_fn, store));
        return match started {
            Ok(session) => Box::into_raw(Box::new(ExactWorldHandle {
                inner: HandleInner::Live {
                    session,
                    host_layer: Some(host),
                    _wake: wake,
                },
            })),
            Err(why) => {
                let _ = host.release();
                ExactWorldHandle::ended(why, wake)
            }
        };
    }
    #[cfg(not(target_vendor = "apple"))]
    if !metal_layer.is_null() {
        return ExactWorldHandle::ended(
            "CAMetalLayer pointer is unsupported on non-Apple targets",
            wake,
        );
    }
    // With no layer only a headless host can mount; a build without one refuses.
    match WorldSession::start_row(row, crate::AppleWindow::Headless, facts, wake_fn, store) {
        Ok(session) => Box::into_raw(Box::new(ExactWorldHandle {
            inner: HandleInner::Live {
                session,
                #[cfg(target_vendor = "apple")]
                host_layer: None,
                _wake: wake,
            },
        })),
        Err(why) => ExactWorldHandle::ended(why, wake),
    }
}

/// Updates the world's drawable size and backing scale while preserving safe-area insets.
///
/// # Safety
/// `handle` must be null or a live pointer returned by `exact_world_mount`.
#[no_mangle]
pub unsafe extern "C" fn exact_world_resize(
    handle: *mut ExactWorldHandle,
    width_px: u32,
    height_px: u32,
    scale: f32,
) {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return;
    };
    let HandleInner::Live {
        session,
        #[cfg(target_vendor = "apple")]
        host_layer,
        ..
    } = &h.inner
    else {
        return;
    };
    let Some((pixels, _)) = layer_facts(width_px, height_px, scale) else {
        return;
    };
    #[cfg(target_vendor = "apple")]
    if let Some(ref layer) = host_layer {
        let Some(main) = objc2::MainThreadMarker::new() else {
            return;
        };
        if layer.set_pixel_size(pixels, main).is_err() {
            return;
        }
    }
    session.resize(pixels, scale);
}

// A null or ended world ignores commands and returns false or zero for queries.
// Lifetime operations and refusals also need the ended handle and stay separate.
macro_rules! live_world {
    ($(
        $(#[$attr:meta])*
        unsafe fn $name:ident(&$session:ident $(, $arg:ident: $ty:ty)* $(,)?) $(-> $ret:ty)? $body:block
    )+) => {$(
        $(#[$attr])*
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            handle: *mut ExactWorldHandle, $($arg: $ty),*
        ) $(-> $ret)? {
            let Some($session) = (unsafe { handle.as_ref() }).and_then(ExactWorldHandle::live_session)
            else {
                return Default::default();
            };
            $body
        }
    )+};
}

// SAFETY: The caller supplies a non-null buffer writable for `capacity` elements
// that does not overlap the session's output.
unsafe fn copy_output<T: Copy>(out: *mut T, capacity: usize, data: &[T]) -> usize {
    let count = data.len().min(capacity);
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out, count) };
    count
}

#[cfg(feature = "surface")]
fn surface_modifiers(bits: u8) -> Modifiers {
    Modifiers {
        shift: bits & 1 != 0,
        control: bits & 2 != 0,
        alt: bits & 4 != 0,
        meta: bits & 8 != 0,
    }
}

live_world! {
    /// Updates safe-area insets `[top, right, bottom, left]` in points without
    /// requiring a bounds or scale change (LLP 1225.004 D2).
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_set_safe_area(&session, top: f32, right: f32, bottom: f32, left: f32) {
        session.set_safe_area([top, right, bottom, left]);
    }

    /// Forwards a monotonic-timestamp touch/pointer event to the world thread.
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_pointer(&session, phase: u8, x: f64, y: f64, timestamp_s: f64) {
        let phase = match phase {
            0 => PointerPhase::Down,
            1 => PointerPhase::Move,
            2 => PointerPhase::Up,
            _ => PointerPhase::Cancel,
        };
        session.pointer(phase, [x, y], timestamp_s);
    }

    /// Enqueues a sample from a logical slot held by one UIKit touch.
    /// Returns true only after reserving room for its release or accepting its next sample.
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    #[cfg(exact_game_two_contacts)]
    unsafe fn exact_world_contact(
        &session,
        slot: u8,
        phase: u8,
        x: f64,
        y: f64,
        timestamp_s: f64,
    ) -> bool {
        use exact_game_core::ContactSlot;
        let Some(&slot) = ContactSlot::ALL.get(usize::from(slot)) else {
            return false;
        };
        let phase = match phase {
            0 => PointerPhase::Down,
            1 => PointerPhase::Move,
            2 => PointerPhase::Up,
            3 => PointerPhase::Cancel,
            _ => return false,
        };
        x.is_finite()
            && y.is_finite()
            && timestamp_s.is_finite()
            && session.contact(slot, phase, [x, y], timestamp_s)
    }

    /// Forwards a hardware key press/release by W3C code string to the world thread.
    ///
    /// # Safety
    /// `handle` must be null or live; `code` must point to `code_len` UTF-8 bytes.
    unsafe fn exact_world_key(
        &session,
        code: *const u8,
        code_len: usize,
        down: bool,
        timestamp_s: f64,
    ) {
        let _ = unsafe {
            with_utf8(code, code_len, |name| {
                session.action(name, down, timestamp_s);
            })
        };
    }

    /// Forwards a hardware key press/release by USB HID usage code (`UIKeyboardHIDUsage`)
    /// mapped via [`hid_usage_to_w3c_code`] (LLP 1225.004 D2).
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_key_usage(&session, usage: u32, down: bool, timestamp_s: f64) -> bool {
        let Some(code) = hid_usage_to_w3c_code(usage) else {
            return false;
        };
        session.action(code, down, timestamp_s)
    }

    /// Posts one recognized gesture for the current binding.
    ///
    /// # Safety
    /// `handle` must be null or a live handle returned by `exact_world_mount`.
    unsafe fn exact_world_shake(&session, generation: u32, timestamp_s: f64) -> bool {
        session.shake(generation, timestamp_s)
    }

    /// Publishes the binding decision once the input queue is ready.
    ///
    /// # Safety
    /// `handle` must be null or a live handle returned by `exact_world_mount`.
    /// `enabled` must be null or point to a writable bool.
    unsafe fn exact_world_gamepad_ready(&session, enabled: *mut bool) -> bool {
        let Some(enabled) = (unsafe { enabled.as_mut() }) else {
            return false;
        };
        if !session.ready() {
            return false;
        }
        *enabled = session.wants_gamepad();
        true
    }

    /// Enqueues one controller's departure, in order with its samples.
    ///
    /// # Safety
    /// `handle` must be null or a live handle returned by `exact_world_mount`.
    unsafe fn exact_world_gamepad_left(&session, pad: u32, timestamp_s: f64) -> bool {
        session.gamepad_left(pad, timestamp_s)
    }

    /// Forwards a gamepad button press/release (`button` in `0..=16`, `LLP 1226.002 D3`).
    ///
    /// # Safety
    /// `handle` must be null or a live handle returned by [`exact_world_mount`].
    unsafe fn exact_world_gamepad_button(
        &session,
        pad: u32,
        button: u8,
        down: bool,
        timestamp_s: f64,
    ) -> bool {
        session.gamepad_button(pad, button, down, timestamp_s)
    }

    /// Forwards a gamepad axis sample (`axis` in `0..=5`, finite value, `LLP 1226.002 D3`).
    ///
    /// # Safety
    /// `handle` must be null or a live handle returned by [`exact_world_mount`].
    unsafe fn exact_world_gamepad_axis(
        &session,
        pad: u32,
        axis: u8,
        value: f32,
        timestamp_s: f64,
    ) -> bool {
        session.gamepad_axis(pad, axis, value, timestamp_s)
    }

    /// Releases a Contract `postMessage(text, surface)` command to the world thread.
    ///
    /// # Safety
    /// `handle` must be null or live; `text` must point to `text_len` UTF-8 bytes.
    unsafe fn exact_world_post_message(&session, text: *const u8, text_len: usize) -> bool {
        unsafe { with_utf8(text, text_len, |msg| session.post_message(msg).is_ok()) }
            .unwrap_or(false)
    }

    /// Copies the newest coalesced `exactSurface` JSON record into `out_buf` and
    /// returns the UTF-8 byte length written. Returns 0 when none waits or when
    /// `out_cap` is too small, preserving any unread record for retry (LLP 1225.004 D3).
    ///
    /// # Safety
    /// `handle` must be null or live; `out_buf` must be writable for `out_cap` bytes.
    unsafe fn exact_world_take_record(&session, out_buf: *mut u8, out_cap: usize) -> usize {
        if out_buf.is_null() || out_cap == 0 {
            return 0;
        }
        let Some(json) = session.take_record_fit(out_cap) else {
            return 0;
        };
        let bytes = json.as_bytes();
        debug_assert!(bytes.len() <= out_cap && bytes.len() <= MAX_RECORD_BYTES);
        unsafe { copy_output(out_buf, out_cap, bytes) }
    }

    /// Copies the newest coalesced projected 3D anchors into `out_buf` and returns
    /// the number of anchors written (0 if no fresher anchor set is waiting).
    ///
    /// # Safety
    /// `handle` must be null or live; `out_buf` must be writable for `out_cap` elements.
    unsafe fn exact_world_take_anchors(&session, out_buf: *mut WorldAnchor, out_cap: usize) -> usize {
        if out_buf.is_null() || out_cap == 0 {
            return 0;
        }
        let Some(anchors) = session.take_anchors() else {
            return 0;
        };
        unsafe { copy_output(out_buf, out_cap, &anchors) }
    }

    /// Drains queued haptic cues into `out_buf` and returns the number written.
    ///
    /// # Safety
    /// `handle` must be null or live; `out_buf` must be writable for `out_cap` elements.
    unsafe fn exact_world_take_haptics(&session, out_buf: *mut WorldHaptic, out_cap: usize) -> usize {
        if out_buf.is_null() || out_cap == 0 {
            return 0;
        }
        let haptics = session.take_haptics();
        unsafe { copy_output(out_buf, out_cap, &haptics) }
    }

    /// Passes a surface the arguments that its canvas has now; see `exact_world_surface.h`.
    ///
    /// # Safety
    /// `handle` must be null or live; `args` must be readable for `args_len` bytes.
    #[cfg(feature = "surface")]
    unsafe fn exact_world_set_args(&session, args: *const u8, args_len: usize) {
        if !args.is_null() {
            // SAFETY: Caller guarantees `args` is readable for `args_len` bytes.
            session.set_args(unsafe { std::slice::from_raw_parts(args, args_len) });
        }
    }

    /// # Safety
    /// The handle must be null or live. On success the receiver owns the context
    /// and must accept one call on any thread, with null pixels on cancellation.
    #[cfg(feature = "capture")]
    unsafe fn exact_world_capture(&session, context: usize, receive: extern "C" fn(usize, u32, u32, *const u8)) -> bool {
        struct Answer(usize, extern "C" fn(usize, u32, u32, *const u8));
        impl Drop for Answer {
            fn drop(&mut self) {
                (self.1)(self.0, 0, 0, std::ptr::null());
            }
        }
        if session.ended() {
            return false;
        }
        let answer = Answer(context, receive);
        session.capture(Box::new(move |width, height, bytes| {
            let answer = std::mem::ManuallyDrop::new(answer);
            (answer.1)(answer.0, width, height, bytes.as_ptr());
        }));
        true
    }

    /// Takes the oldest message that a surface sent; see `exact_world_surface.h`.
    ///
    /// # Safety
    /// `handle` must be null or live; `out_buf` must be writable for `out_cap` bytes, and
    /// `out_len` for one element.
    #[cfg(feature = "surface")]
    unsafe fn exact_world_take_message(
        &session,
        out_buf: *mut u8,
        out_cap: usize,
        out_len: *mut usize,
    ) -> bool {
        // SAFETY: The caller's promise is the one that this needs.
        unsafe { take_text(|| session.take_message(), out_buf, out_cap, out_len) }
    }

    /// Takes the text that a surface described last; see `exact_world_surface.h`.
    ///
    /// # Safety
    /// As for `exact_world_take_message`, and `out_rows` must be null or writable for one element.
    #[cfg(feature = "surface")]
    unsafe fn exact_world_take_description(
        &session,
        out_buf: *mut u8,
        out_cap: usize,
        out_len: *mut usize,
        out_rows: *mut WorldRows,
    ) -> bool {
        // SAFETY: Caller guarantees `out_rows` is null or writable for one element.
        let Some(out_rows) = (unsafe { out_rows.as_mut() }) else {
            return false;
        };
        let take = || {
            let rows = session.take_description()?;
            *out_rows = WorldRows::from(&rows);
            Some(rows.text)
        };
        // SAFETY: The caller's promise is the one that this needs.
        unsafe { take_text(take, out_buf, out_cap, out_len) }
    }

    /// Says that a service reads the canvas; see `exact_world_surface.h`.
    ///
    /// # Safety
    /// `handle` must be null or live.
    #[cfg(feature = "surface")]
    unsafe fn exact_world_read(&session, active: bool) {
        session.read(active);
    }

    /// Passes a surface a finger or the mouse; see `exact_world_surface.h`.
    ///
    /// # Safety
    /// `handle` must be null or live.
    #[cfg(feature = "surface")]
    #[allow(clippy::too_many_arguments)]
    unsafe fn exact_world_point(
        &session,
        phase: u8,
        contact: u8,
        kind: u8,
        button: u8,
        modifiers: u8,
        x: f32,
        y: f32,
        timestamp_s: f64,
    ) -> bool {
        let modifiers = surface_modifiers(modifiers);
        let at = [x, y];
        PHASES.get(usize::from(phase)).is_some_and(|&phase| {
            let kind = match kind {
                1 => PointerKind::Mouse,
                2 => PointerKind::Touch,
                3 => PointerKind::Pen,
                _ => PointerKind::Unknown,
            };
            let pointer = Pointer { phase, at, contact, kind, button, modifiers };
            x.is_finite() && y.is_finite() && session.point(pointer, timestamp_s)
        })
    }

    /// Releases hardware keys when another view becomes first responder.
    ///
    /// # Safety
    /// The handle must be live or null.
    #[cfg(feature = "surface")]
    unsafe fn exact_world_release_keys(&session) {
        if session.link.release_keys() {
            session.draw.request_draw();
        }
    }

    /// # Safety
    /// The handle must be live or null. The text must be readable for len bytes.
    #[cfg(feature = "editor")]
    unsafe fn exact_world_surface_text(
        &session, text: *const u8, len: usize, start: usize, end: usize
    ) -> bool {
        use exact_gpu_surface::{Edit, MAX_MESSAGE_BYTES};
        if len > MAX_MESSAGE_BYTES {
            return false;
        }
        let send = |s: &str| {
            session.edit(if (start, end) == (0, 0) {
                Edit::Commit(s.into())
            } else if start < end && end <= s.encode_utf16().count() {
                Edit::Compose { text: s.into(), marked: [start as u32, end as u32] }
            } else {
                return false;
            })
        };
        if len == 0 {
            return send("");
        }
        // SAFETY: The caller keeps these bytes live for this call.
        unsafe { with_utf8(text, len, send) }.unwrap_or(false)
    }

    /// # Safety
    /// The handle must be live or null.
    #[cfg(feature = "editor")]
    unsafe fn exact_world_surface_delete(&session, forward: bool) -> bool {
        session.edit(exact_gpu_surface::Edit::Delete {
            before: u32::from(!forward),
            after: u32::from(forward),
            code_points: true,
        })
    }

    /// # Safety
    /// The handle must be live or null. The output must be null or writable for three floats.
    #[cfg(feature = "editor")]
    unsafe fn exact_world_surface_cursor(&session, out: *mut f32) -> bool {
        let Some(cursor) = session.link.text_cursor() else { return false };
        if out.is_null() {
            return false;
        }
        // SAFETY: A non-null output has room for all three coordinates.
        unsafe { out.copy_from_nonoverlapping(cursor.as_ptr(), 3) };
        true
    }

    /// Posts a key from a canvas with the characters of the current keyboard layout.
    ///
    /// # Safety
    /// The handle must be live or null. Each string must be null or NUL-terminated.
    #[cfg(feature = "surface")]
    unsafe fn exact_world_surface_key(
        &session,
        code: *const std::ffi::c_char,
        usage: u32,
        down: bool,
        modifiers: u8,
        characters: *const std::ffi::c_char,
        plain: *const std::ffi::c_char,
    ) -> bool {
        let read = |ptr: *const std::ffi::c_char| {
            // SAFETY: Each non-null string lives for this call.
            if ptr.is_null() {
                return None;
            }
            unsafe { std::ffi::CStr::from_ptr(ptr) }.to_str().ok()
        };
        let (Some(code), Some(text), Some(plain)) = (read(code), read(characters), read(plain)) else {
            return false;
        };
        let code = if code.is_empty() {
            hid_usage_to_w3c_code(usage).unwrap_or(plain)
        } else {
            code
        };
        !code.is_empty() && session.surface_key(code, down, surface_modifiers(modifiers), text, plain)
    }

    /// Adds a step of the wheel for a surface; see `exact_world_surface.h`.
    ///
    /// # Safety
    /// `handle` must be null or live.
    #[cfg(feature = "surface")]
    #[allow(clippy::too_many_arguments)]
    unsafe fn exact_world_wheel(
        &session,
        phase: u8,
        momentum: bool,
        precise: bool,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        modifiers: u8,
    ) {
        if [x, y, dx, dy].iter().all(|v| v.is_finite()) {
            let phase = PHASES[..4].get(usize::from(phase)).copied();
            let (at, delta) = ([x, y], [dx, dy]);
            session.gesture(Input::Wheel(Wheel { at, delta, precise, phase, momentum, modifiers: surface_modifiers(modifiers) }));
        }
    }

    /// Adds a step of a pinch for a surface; see `exact_world_surface.h`.
    ///
    /// # Safety
    /// `handle` must be null or live.
    #[cfg(feature = "surface")]
    unsafe fn exact_world_pinch(&session, phase: u8, x: f32, y: f32, scale: f32) {
        if let Some(&phase) = PHASES[..4].get(usize::from(phase)) {
            if [x, y, scale].iter().all(|v| v.is_finite()) {
                session.gesture(Input::Pinch(Pinch { at: [x, y], scale, phase }));
            }
        }
    }
}

/// The phases in the order of `exact_world_surface.h`.
#[cfg(feature = "surface")]
const PHASES: [Phase; 6] = [
    Phase::Down,
    Phase::Move,
    Phase::Up,
    Phase::Cancel,
    Phase::Hover,
    Phase::Leave,
];

/// # Safety
/// `out_buf` must be null or writable for `out_cap` bytes, and `out_len` null or for one element.
#[cfg(feature = "surface")]
unsafe fn take_text(
    take: impl FnOnce() -> Option<String>,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> bool {
    const {
        assert!(exact_gpu_surface::MAX_DESCRIPTION_BYTES <= exact_gpu_surface::MAX_MESSAGE_BYTES);
    }
    if out_buf.is_null() || out_len.is_null() || out_cap < exact_gpu_surface::MAX_MESSAGE_BYTES {
        return false;
    }
    let Some(text) = take() else {
        return false;
    };
    // SAFETY: Caller guarantees that both are writable, and the text fits the capacity.
    unsafe { *out_len = copy_output(out_buf, out_cap, text.as_bytes()) };
    true
}

/// Copies the oldest refusal the world reported that the view has not taken
/// into `out_buf` and returns the UTF-8 byte length written: the whole text,
/// or its longest whole-character prefix that fits. Returns 0 when none waits.
///
/// # Safety
/// `handle` must be null or live; `out_buf` must be writable for `out_cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn exact_world_take_refusal(
    handle: *mut ExactWorldHandle,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return 0;
    };
    if out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let why = match &h.inner {
        HandleInner::Live { session, .. } => session.take_refusal(),
        HandleInner::Ended { status, .. } => status.take_refusal(),
    };
    let Some(why) = why else {
        return 0;
    };
    let mut len = why.0.len().min(out_cap);
    while !why.0.is_char_boundary(len) {
        len -= 1;
    }
    // SAFETY: Caller guarantees `out_buf` is writable for `out_cap >= len` bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(why.0.as_ptr(), out_buf, len);
    }
    len
}

/// Whether the world has ended: its construction or its device was refused,
/// or a turn failed. The handle then only closes; the refusal says why.
///
/// # Safety
/// `handle` must be null or a live pointer returned by `exact_world_mount`.
#[no_mangle]
pub unsafe extern "C" fn exact_world_ended(handle: *mut ExactWorldHandle) -> bool {
    unsafe { exact_world_status(handle, std::ptr::null_mut()) }
}

/// Read the binding with the existing end-of-world check on each wake.
///
/// # Safety
/// `handle` must be null or a live pointer returned by `exact_world_mount`.
/// `shake_generation` must be null or point to a writable u32.
#[no_mangle]
pub unsafe extern "C" fn exact_world_status(
    handle: *mut ExactWorldHandle,
    shake_generation: *mut u32,
) -> bool {
    let handle = unsafe { handle.as_ref() };
    let session = handle.and_then(ExactWorldHandle::live_session);
    if let Some(out) = unsafe { shake_generation.as_mut() } {
        *out = session.map_or(0, WorldSession::shake_generation);
    }
    session.map_or(handle.is_some(), WorldSession::ended)
}

live_world! {
    /// Returns the cumulative number of frames presented while visible.
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_frame_count(&session) -> u64 {
        session.frame_count()
    }

    /// Sets view visibility (`didMoveToWindow`).
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_set_visible(&session, visible: bool) {
        session.set_visible(visible);
    }

    /// Sets lifecycle suspension (`willResignActive` / `didBecomeActive`).
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_set_suspended(&session, suspended: bool) {
        session.set_suspended(suspended);
    }

    /// Posts UIKit scene activation or AppKit key-window focus in device input order.
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_set_focus(&session, focused: bool) -> bool {
        session.set_focus(focused)
    }

    /// Enables present-time BGRA8 snapshot readback (`LLP 1258.000` D3).
    /// Compiled strictly under `--cfg exact_world_snapshot` (`P9`).
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    #[cfg(all(target_vendor = "apple", exact_world_snapshot))]
    unsafe fn exact_world_enable_snapshot(&session, offscreen_probe: bool) {
        session.enable_snapshot(offscreen_probe);
    }

    /// Copies the newest completed BGRA8 snapshot frame into `out_buf` on main without blocking
    /// (`LLP 1258.000` D3). Returns the number of bytes copied, or `0` before frame 1 completes
    /// or if `out_cap` is too small.
    ///
    /// # Safety
    /// `handle` must be null or live; non-null output pointers must be writable (`out_buf` for `out_cap` bytes).
    #[cfg(all(target_vendor = "apple", exact_world_snapshot))]
    unsafe fn exact_world_take_snapshot(
        &session,
        out_w: *mut u32,
        out_h: *mut u32,
        out_gen: *mut u64,
        out_buf: *mut u8,
        out_cap: usize,
    ) -> usize {
        let Some(frame) = session.read_snapshot() else {
            return 0;
        };
        if !out_w.is_null() {
            unsafe { *out_w = frame.width };
        }
        if !out_h.is_null() {
            unsafe { *out_h = frame.height };
        }
        if !out_gen.is_null() {
            unsafe { *out_gen = frame.generation };
        }
        let len = frame.bgra8.len();
        if out_buf.is_null() || out_cap < len || len == 0 {
            return 0;
        }
        unsafe { copy_output(out_buf, out_cap, &frame.bgra8) }
    }

    /// Reports independent host memory and thermal pressure levels (`0..=3`) to
    /// the world's rate governor (LLP 1225.004 D2). Returns `false` if either level
    /// is out of range or the handle is null/ended.
    ///
    /// # Safety
    /// `handle` must be null or a live pointer returned by `exact_world_mount`.
    unsafe fn exact_world_set_pressure(&session, memory: u8, thermal: u8) -> bool {
        let (Some(memory), Some(thermal)) = (pressure_level(memory), pressure_level(thermal))
        else {
            return false;
        };
        session.set_pressure(memory, thermal)
    }
}

/// Opaque ref-counted handle to a mounted world's real-time audio pull node
/// (`LLP 1227 D2`). Holds its own `Arc<dyn exact_game_host::AudioPull>` so
/// CoreAudio callbacks stay memory-safe even if `exact_world_close` races teardown.
pub struct ExactWorldAudioHandle {
    audio: Arc<dyn exact_game_host::AudioPull>,
}

/// Retains an independent ref-counted handle to the world's real-time audio
/// render node (`LLP 1227 D2`). Returns null for silent worlds, ended worlds,
/// or before the world constructor finishes attaching audio.
///
/// # Safety
/// `handle` must be null or a live pointer returned by `exact_world_mount`.
#[no_mangle]
pub unsafe extern "C" fn exact_world_audio_retain(
    handle: *mut ExactWorldHandle,
) -> *mut ExactWorldAudioHandle {
    let Some(session) = (unsafe { handle.as_ref() }).and_then(ExactWorldHandle::live_session)
    else {
        return std::ptr::null_mut();
    };
    if session.ended() {
        return std::ptr::null_mut();
    }
    let Some(audio) = session.audio_output() else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(ExactWorldAudioHandle { audio }))
}

/// Configures or reconfigures the audio mixer off the real-time thread for
/// `sample_rate_hz`. Returns `false` on null handle or unsupported sample rate.
///
/// # Safety
/// `audio` must be null or a live pointer returned by `exact_world_audio_retain`.
#[no_mangle]
pub unsafe extern "C" fn exact_world_audio_configure(
    audio: *mut ExactWorldAudioHandle,
    sample_rate_hz: u32,
) -> bool {
    let Some(h) = (unsafe { audio.as_ref() }) else {
        return false;
    };
    h.audio.configure(sample_rate_hz).is_ok()
}

/// Real-time-safe planar stereo `f32` render callback (zero allocations, zero
/// blocking locks). Writes `frames` samples into `left` and `right` and returns
/// `0` on success, or the mismatched `sample_rate_hz` when the host must
/// reconfigure off the real-time thread.
///
/// # Safety
/// `audio` must be null or a live pointer returned by `exact_world_audio_retain`.
/// `left` and `right` must be non-overlapping writable buffers of `frames` `f32`s.
#[no_mangle]
pub unsafe extern "C" fn exact_world_audio_render_planar(
    audio: *mut ExactWorldAudioHandle,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
    sample_rate_hz: u32,
) -> u32 {
    let Some(h) = (unsafe { audio.as_ref() }) else {
        return 0;
    };
    if left.is_null() || right.is_null() || frames == 0 || std::ptr::eq(left, right) {
        return 0;
    }
    let n = frames as usize;
    // Check buffer non-overlap to refuse aliased pointers before creating &mut slices.
    let l_addr = left as usize;
    let r_addr = right as usize;
    let byte_len = n.saturating_mul(std::mem::size_of::<f32>());
    if l_addr.abs_diff(r_addr) < byte_len {
        return 0;
    }
    // SAFETY: Caller guarantees `left` and `right` are valid, aligned, writable
    // buffers for `n` `f32`s, and we verified above that they do not overlap.
    let (l_slice, r_slice) = unsafe {
        (
            std::slice::from_raw_parts_mut(left, n),
            std::slice::from_raw_parts_mut(right, n),
        )
    };
    h.audio
        .render_planar_realtime(l_slice, r_slice, sample_rate_hz)
}

/// Toggles the OS audio interruption pause bit (`PAUSE_OS_AUDIO`, 1 ms anti-click
/// fade). Safe to call from any thread; ignores null.
///
/// # Safety
/// `audio` must be null or a live pointer returned by `exact_world_audio_retain`.
#[no_mangle]
pub unsafe extern "C" fn exact_world_audio_set_interrupted(
    audio: *mut ExactWorldAudioHandle,
    interrupted: bool,
) {
    if let Some(h) = unsafe { audio.as_ref() } {
        h.audio
            .set_pause_bit(exact_game_host::PAUSE_OS_AUDIO, interrupted);
    }
}

/// Releases a handle previously returned by `exact_world_audio_retain`.
///
/// # Safety
/// `audio` must be null or a live pointer returned by `exact_world_audio_retain`
/// that has not already been released.
#[no_mangle]
pub unsafe extern "C" fn exact_world_audio_release(audio: *mut ExactWorldAudioHandle) {
    if audio.is_null() {
        return;
    }
    // SAFETY: Ownership transfers back from the host to Rust exactly once.
    let _ = unsafe { Box::from_raw(audio) };
}

/// Unmounts the world with a final save and returns at once. A thread of the
/// handle's own joins the frame thread, then hands the retained layer back to
/// the main queue for release and drops the wake context.
///
/// # Safety
/// `handle` must be null or a pointer returned by `exact_world_mount` that
/// has not already been closed.
#[no_mangle]
pub unsafe extern "C" fn exact_world_close(handle: *mut ExactWorldHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: Ownership transfers back from the host to Rust exactly once.
    let handle = *unsafe { Box::from_raw(handle) };
    match handle.inner {
        HandleInner::Live {
            session,
            #[cfg(target_vendor = "apple")]
            host_layer,
            _wake,
        } => {
            session.close_detached(move || {
                drop(_wake);
                #[cfg(target_vendor = "apple")]
                if let Some(layer) = host_layer {
                    dispatch2::DispatchQueue::main().exec_async(move || {
                        let _ = layer.release();
                    });
                }
            });
        }
        HandleInner::Ended { _wake, .. } => {
            drop(_wake);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Facts = fn(u32, u32, f32) -> Option<([u32; 2], ViewFacts)>;

    /// The layer and the world get the same pixels, each side within 1..=8,192.
    fn clamps(facts_of: Facts) -> Result<(), String> {
        for (w, h, scale, want) in [
            (20_000, 20_000, 2.0, [8_192, 8_192]),
            (8_193, 10, 1.0, [8_192, 10]),
            (0, 0, 3.0, [1, 1]),
            (390, 844, f32::NAN, [390, 844]),
            (1_170, 2_532, 3.0, [1_170, 2_532]),
        ] {
            let (pixels, facts) = facts_of(w, h, scale).ok_or("refused")?;
            if pixels != want || facts.pixels() != Ok(pixels) {
                return Err(format!(
                    "{w}x{h}@{scale}: layer {pixels:?}, world {facts:?}"
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn the_layer_and_the_world_get_the_same_clamped_pixels() {
        clamps(layer_facts).unwrap();
    }

    /// Seed: the layer given the pixels as passed, unclamped.
    #[test]
    fn seeded_unclamped_layer_pixels_are_refused() {
        let unclamped: Facts = |w, h, scale| Some(([w, h], crate::view_facts([w, h], scale)));
        assert!(clamps(unclamped).is_err());
    }

    #[test]
    fn hid_usage_maps_letters_digits_arrows_and_rejects_unknown() {
        assert_eq!(hid_usage_to_w3c_code(0x04), Some("KeyA"));
        assert_eq!(hid_usage_to_w3c_code(0x08), Some("KeyE"));
        assert_eq!(hid_usage_to_w3c_code(0x1A), Some("KeyW"));
        assert_eq!(hid_usage_to_w3c_code(0x1D), Some("KeyZ"));
        assert_eq!(hid_usage_to_w3c_code(0x1E), Some("Digit1"));
        assert_eq!(hid_usage_to_w3c_code(0x27), Some("Digit0"));
        assert_eq!(hid_usage_to_w3c_code(0x28), Some("Enter"));
        assert_eq!(hid_usage_to_w3c_code(0x29), Some("Escape"));
        assert_eq!(hid_usage_to_w3c_code(0x2C), Some("Space"));
        assert_eq!(hid_usage_to_w3c_code(0x52), Some("ArrowUp"));
        assert_eq!(hid_usage_to_w3c_code(0xE1), Some("ShiftLeft"));
        assert_eq!(hid_usage_to_w3c_code(0xFFFF), None);
    }

    use crate::hosted::{Seed, FIXTURE};
    use crate::{AppleDeviceEvent, AppleWindow, Sides};
    use exact_game_host::{Made, Refusal, WallTime};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn until<T>(bound: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
        let end = Instant::now() + bound;
        loop {
            if let Some(value) = f() {
                return Some(value);
            }
            if Instant::now() > end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A headless session of `row` with a seed, as `exact_world_mount` makes one.
    fn mounted(row: &WorldRow, seed: Seed, store: Option<PathBuf>) -> *mut ExactWorldHandle {
        mount_in(AppleWindow::Headless, row, seed, store)
    }

    fn mount_in(
        window: AppleWindow,
        row: &WorldRow,
        seed: Seed,
        store: Option<PathBuf>,
    ) -> *mut ExactWorldHandle {
        let mut sides = Sides::new(Arc::new(|| {}));
        sides.seed = seed;
        let facts = crate::view_facts([64, 64], 1.0);
        let session = WorldSession::start_row_with(row, window, facts, sides, store).unwrap();
        Box::into_raw(Box::new(ExactWorldHandle {
            inner: HandleInner::Live {
                session,
                #[cfg(target_vendor = "apple")]
                host_layer: None,
                _wake: Arc::new(WakeCallback {
                    context: 0,
                    signal: None,
                    release: None,
                }),
            },
        }))
    }

    fn record(handle: *mut ExactWorldHandle) -> Option<String> {
        let mut buf = [0u8; 256];
        let n = unsafe { exact_world_take_record(handle, buf.as_mut_ptr(), buf.len()) };
        (n > 0).then(|| String::from_utf8(buf[..n].to_vec()).unwrap())
    }

    /// Reclaims the handle and closes its session whole, joining its thread.
    fn close_joined(handle: *mut ExactWorldHandle) -> Option<Vec<u8>> {
        match unsafe { Box::from_raw(handle) }.inner {
            HandleInner::Live { session, .. } => session.close(),
            HandleInner::Ended { .. } => None,
        }
    }

    /// A world posted to once is closed and joined; a second session on its
    /// directory, with `seed`, answers its first record.
    fn relaunched(seed: Seed) -> String {
        let dir = std::env::temp_dir().join(format!(
            "exact-world-ffi-relaunch-{seed:?}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bound = Duration::from_secs(3);
        let first = mounted(&FIXTURE, Seed::None, Some(dir.clone()));
        until(bound, || record(first)).expect("ready");
        let text = "hi";
        assert!(unsafe { exact_world_post_message(first, text.as_ptr(), text.len()) });
        let posted = r#"{"presented":true,"taps":0,"messages":1}"#;
        until(bound, || record(first).filter(|r| r == posted)).expect("the post ran");
        assert!(close_joined(first).is_some(), "the close saved");
        let second = mounted(&FIXTURE, seed, Some(dir.clone()));
        let restored = until(bound, || record(second)).expect("the relaunch's record");
        close_joined(second);
        std::fs::remove_dir_all(&dir).unwrap();
        restored
    }

    #[test]
    fn a_relaunch_reads_the_save_its_directory_holds() {
        assert_eq!(
            relaunched(Seed::None),
            r#"{"presented":true,"taps":0,"messages":1}"#
        );
    }

    #[test]
    fn seeded_relaunch_that_ignores_the_save_on_disk_is_refused() {
        assert_eq!(
            relaunched(Seed::IgnoreStore),
            r#"{"presented":true,"taps":0,"messages":0}"#
        );
    }

    fn refuses(
        _args: &str,
        _kept: Option<&[u8]>,
        _at: WallTime,
        _sides: Sides,
    ) -> Result<Made<AppleDeviceEvent>, Refusal> {
        Err(Refusal("refused".into()))
    }

    /// Answers whether a world whose constructor refused after the mount
    /// returned is seen to have ended within a second, and its refusal.
    fn ends_after_a_refusal(seed: Seed) -> (bool, Option<String>) {
        let row = WorldRow {
            surface: "refused",
            make: refuses,
            saves: true,
        };
        let handle = mounted(&row, seed, None);
        let bound = Duration::from_secs(1);
        let ended = until(bound, || unsafe { exact_world_ended(handle) }.then_some(())).is_some();
        let mut buf = [0u8; 64];
        let n = unsafe { exact_world_take_refusal(handle, buf.as_mut_ptr(), buf.len()) };
        let why = (n > 0).then(|| String::from_utf8(buf[..n].to_vec()).unwrap());
        unsafe { exact_world_close(handle) };
        (ended, why)
    }

    #[test]
    fn a_world_whose_constructor_refused_ends_with_the_reason() {
        assert_eq!(
            ends_after_a_refusal(Seed::None),
            (true, Some("refused".into()))
        );
    }

    #[test]
    fn seeded_end_left_unmarked_is_refused() {
        assert_eq!(
            ends_after_a_refusal(Seed::SilentEnd),
            (false, Some("refused".into()))
        );
    }

    #[cfg(feature = "capture")]
    #[test]
    fn capture_calls_back_once_unless_the_handle_has_ended() {
        type Answers = std::sync::Mutex<Vec<(u32, u32, bool)>>;
        extern "C" fn receive(context: usize, width: u32, height: u32, pixels: *const u8) {
            // SAFETY: The test keeps the answers alive until all handles have closed.
            let answers = unsafe { &*(context as *const Answers) };
            answers
                .lock()
                .unwrap()
                .push((width, height, pixels.is_null()));
        }
        let answers = Answers::default();
        let context = std::ptr::addr_of!(answers) as usize;
        let capture = |handle| unsafe { exact_world_capture(handle, context, receive) };

        // The fixture has no surface drawer, so the test takes its queued read.
        let live = mounted(&FIXTURE, Seed::None, None);
        let session = unsafe { &*live }.live_session().unwrap();
        assert!(capture(live));
        session.link.take_captures().pop().unwrap()(2, 1, &[0; 8]);
        session.link.pause_captures(true);
        assert!(capture(live));
        close_joined(live);

        let refused = WorldRow {
            surface: "refused",
            make: refuses,
            saves: false,
        };
        let ended = mounted(&refused, Seed::None, None);
        until(Duration::from_secs(3), || {
            unsafe { exact_world_ended(ended) }.then_some(())
        })
        .unwrap();
        let accepted = capture(ended);
        close_joined(ended);
        assert!(!accepted);

        let missing = unsafe {
            super::mount_in(
                &[],
                None,
                None,
                std::ptr::null_mut(),
                [1, 1],
                1.0,
                0,
                None,
                None,
            )
        };
        assert!(!capture(missing));
        close_joined(missing);
        assert_eq!(answers.into_inner().unwrap(), [(2, 1, false), (0, 0, true)]);
    }

    #[test]
    fn set_focus_and_null_guards_succeed_without_panicking() {
        let handle = mounted(&FIXTURE, Seed::None, None);
        let bound = Duration::from_secs(3);
        until(bound, || record(handle)).expect("ready");
        unsafe {
            assert!(!exact_world_set_focus(std::ptr::null_mut(), false));
            assert!(exact_world_set_focus(handle, false));
            assert!(exact_world_set_focus(handle, true));
        }
        assert!(!unsafe { exact_world_ended(handle) });
        close_joined(handle);
    }

    #[cfg(all(target_vendor = "apple", exact_world_snapshot))]
    #[test]
    fn offscreen_snapshot_captures_bgra8_frame_and_reads_on_main() {
        let handle = mount_in(AppleWindow::Standalone, &FIXTURE, Seed::None, None);
        let mut w = 0u32;
        let mut h = 0u32;
        let mut gen = 0u64;
        // Before frame 1 completes, take_snapshot returns 0 cleanly (non-blocking).
        assert_eq!(
            unsafe {
                exact_world_take_snapshot(handle, &mut w, &mut h, &mut gen, std::ptr::null_mut(), 0)
            },
            0
        );
        unsafe {
            exact_world_enable_snapshot(handle, true);
            exact_world_set_visible(handle, true);
        }
        let bound = Duration::from_secs(5);
        let got_gen = until(bound, || {
            let mut lw = 0u32;
            let mut lh = 0u32;
            let mut lgen = 0u64;
            unsafe {
                exact_world_take_snapshot(
                    handle,
                    &mut lw,
                    &mut lh,
                    &mut lgen,
                    std::ptr::null_mut(),
                    0,
                );
            }
            (lgen > 0 && lw == 64 && lh == 64).then_some(lgen)
        })
        .expect("offscreen Metal snapshot completed");
        assert!(got_gen >= 1);
        let mut buf = vec![0u8; 64 * 64 * 4];
        let copied = unsafe {
            exact_world_take_snapshot(
                handle,
                &mut w,
                &mut h,
                &mut gen,
                buf.as_mut_ptr(),
                buf.len(),
            )
        };
        assert_eq!(copied, 64 * 64 * 4);
        assert_eq!((w, h), (64, 64));
        assert!(unsafe { exact_world_frame_count(handle) } >= 1);
        close_joined(handle);
    }
}
