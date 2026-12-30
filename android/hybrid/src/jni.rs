//! Minimal zero-dependency JNI boundary for the Android hybrid host.
//!
//! All session state lives inside the `Session` pointed to by the `jlong` handle (P12).

use crate::{AndroidMeasure, Session};
use exact_engine_api::{Metrics, SafeAreaInsets, Viewport};
use exact_scene::text::ResolvedStyle;
use std::ffi::{c_char, c_void};
use std::ptr;

// The owner supplies a live handle of the declared type or zero. Check any
// further argument restrictions before borrowing, and keep each method's
// return value for invalid input next to its signature.
macro_rules! session_jni {
    ($name:ident($env:ident, $session:ident: &$($borrow:ident)+ $(, $arg:ident: $ty:ty)* $(,)?)
        -> $out:ty, fallback($fallback:expr) $(, reject($invalid:expr))? { $($body:tt)* }) => {
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            $env: JNIEnv,
            _class: JClass,
            handle: JLong,
            $($arg: $ty),*
        ) -> $out {
            if handle == 0 $(|| $invalid)? {
                return $fallback;
            }
            let $session = session_jni!(@borrow handle, $($borrow)+);
            $($body)*
        }
    };
    (@borrow $handle:ident, mut $ty:ident) => {
        &mut *($handle as *mut $ty)
    };
    (@borrow $handle:ident, $ty:ident) => {
        &*($handle as *const $ty)
    };
}

// The app that owns the source factory exports the launchers. Generate both
// sides from one signature so the host library needs no symbol from the app.
macro_rules! launch_jni {
    ($name:ident($($arg:ident: $ty:ident,)*) with $sources:ident $body:block) => {
        #[cfg(not(exact_rust_sources))]
        #[no_mangle]
        #[allow(clippy::too_many_arguments)]
        pub unsafe extern "C" fn $name($($arg: $ty,)*) -> JLong $body

        #[cfg(exact_rust_sources)]
        #[allow(non_snake_case, clippy::too_many_arguments)]
        pub unsafe fn $name($($arg: $ty,)* $sources: crate::SourceRegistration) -> JLong $body

        #[cfg(exact_rust_sources)]
        #[doc(hidden)]
        #[macro_export]
        macro_rules! $name {
            ($factory:ident) => {
                #[unsafe(no_mangle)]
                pub unsafe extern "C" fn $name($($arg: $crate::source_jni::$ty,)*) -> i64 {
                    unsafe { $crate::source_jni::$name($($arg,)* $factory()) }
                }
            };
        }
    };
}

#[cfg(exact_activities)]
mod activities;
#[cfg(all(exact_app_http, feature = "ibex-carrier", exact_local_calls))]
mod app_http;
#[cfg(exact_app_library)]
mod app_library;
#[cfg(all(exact_app_library, exact_app_http))]
mod app_library_http;
#[cfg(all(target_os = "android", feature = "clipboard-writer"))]
mod clipboard;
#[cfg(exact_dynamic_colours)]
mod dynamic_colours;
#[cfg(exact_exit_motion)]
mod exit;
#[cfg(exact_frame_counts)]
mod frame_counts;
#[cfg(not(exact_no_gestures))]
mod gestures;
#[cfg(exact_app_secrets)]
mod kept_secrets;
#[cfg(exact_layout_motion)]
mod layout;
#[cfg(all(exact_native, exact_markdown_field))]
mod markdown;
#[cfg(exact_orientationlock)]
mod orientation;
#[cfg(exact_page)]
mod page;
#[cfg(exact_page_keyframes)]
mod page_keyframes;
#[cfg(exact_video_picture)]
mod picture;
#[cfg(all(exact_native, exact_android_placement))]
mod placement;
#[cfg(all(exact_native, exact_audio_reports))]
mod player;
mod raw;
#[cfg(all(exact_android_delivery, exact_update_refusals))]
mod refusal;
#[cfg(exact_event_streams)]
mod streams;
#[cfg(test)]
mod strings_tests;
#[cfg(all(exact_native, exact_android_surfaces))]
mod surfaces;
#[cfg(exact_wakelock)]
mod wake;
#[cfg(exact_wall_clock)]
mod wall_clock;
#[cfg(exact_widget_values)]
mod widget_values;
#[cfg(exact_window_requests)]
mod window_requests;
use raw::{find_class, new_byte_array, read_byte_array, throw_refusal};
#[cfg(all(feature = "tier2-text", exact_tier2_text))]
pub(crate) mod tier2;
mod window;

#[cfg(exact_rust_sources)]
#[doc(hidden)]
pub mod source_jni {
    #[cfg(exact_wall_clock)]
    pub use super::wall_clock::Java_exact_android_WallClockNative_create;
    pub use super::window::Java_exact_android_Native_createInApp;
    pub use super::{
        JBoolean, JByteArray, JClass, JDouble, JFloat, JLong, JNIEnv, JObject, JString,
        JWindowFont, JWindowPreferences, Java_exact_android_RustSources_createStandalone,
    };
}

pub type JBoolean = u8;
#[cfg(exact_screen_turn)]
pub type JWindowPreferences = JInt;
#[cfg(not(exact_screen_turn))]
pub type JWindowPreferences = JBoolean;
type JByte = i8;
type JInt = i32;
pub type JLong = i64;
pub type JFloat = f32;
#[cfg(not(exact_material_type))]
pub type JWindowFont = JFloat;
#[cfg(exact_material_type)]
pub type JWindowFont = JIntArray;
pub type JDouble = f64;
type JSize = i32;
pub type JObject = *mut c_void;
pub type JClass = JObject;
pub type JString = JObject;
type JArray = JObject;
pub type JByteArray = JArray;
type JIntArray = JArray;
#[cfg(any(not(exact_no_gestures), feature = "clipboard-writer", exact_wakelock))]
type JLongArray = JArray;
type JFloatArray = JArray;
type JDoubleArray = JArray;
type JObjectArray = JArray;
type JMethodId = *mut c_void;

const JNI_OK: JInt = 0;
const JNI_VERSION_1_6: JInt = 0x0001_0006;

#[repr(C)]
union JValue {
    z: JBoolean,
    i: JInt,
    #[cfg(exact_app_http)]
    j: JLong,
    f: JFloat,
    l: JObject,
}

pub type JNIEnv = *const *const *const c_void;
type JavaVM = *const *const *const c_void;

// Standard JNI function table indices from Android NDK jni.h.
const FN_EXCEPTION_CLEAR: usize = 17;
const FN_NEW_GLOBAL_REF: usize = 21;
const FN_DELETE_GLOBAL_REF: usize = 22;
const FN_DELETE_LOCAL_REF: usize = 23;
const FN_GET_OBJECT_CLASS: usize = 31;
const FN_GET_METHOD_ID: usize = 33;
const FN_CALL_VOID_METHOD_A: usize = 63;
const FN_NEW_STRING: usize = 163;
const FN_GET_STRING_LENGTH: usize = 164;
const FN_GET_ARRAY_LENGTH: usize = 171;
const FN_NEW_OBJECT_ARRAY: usize = 172;
const FN_SET_OBJECT_ARRAY_ELEMENT: usize = 174;
const FN_NEW_FLOAT_ARRAY: usize = 181;
const FN_GET_FLOAT_ARRAY_REGION: usize = 205;
#[cfg(any(not(exact_no_gestures), feature = "clipboard-writer", exact_wakelock))]
const FN_SET_LONG_ARRAY_REGION: usize = 212;
const FN_SET_FLOAT_ARRAY_REGION: usize = 213;
const FN_SET_DOUBLE_ARRAY_REGION: usize = 214;
const FN_GET_JAVA_VM: usize = 219;
const FN_GET_STRING_REGION: usize = 220;
#[cfg(any(exact_app_http, feature = "uniform"))]
const FN_NEW_DIRECT_BYTE_BUFFER: usize = 229;

// JNIInvokeInterface function table indices.
const VM_ATTACH_CURRENT_THREAD: usize = 4;
const VM_DETACH_CURRENT_THREAD: usize = 5;
const VM_GET_ENV: usize = 6;

#[inline]
unsafe fn env_fn(env: JNIEnv, index: usize) -> *const c_void {
    *(*env).add(index)
}

/// A `ByteBuffer` over `data`, which must stay while the buffer is used.
#[cfg(any(exact_app_http, feature = "uniform"))]
pub(crate) unsafe fn lend(env: JNIEnv, data: &[u8]) -> JObject {
    let lend: extern "C" fn(JNIEnv, *const u8, JLong) -> JObject =
        std::mem::transmute(env_fn(env, FN_NEW_DIRECT_BYTE_BUFFER));
    lend(env, data.as_ptr(), data.len() as JLong)
}

#[inline]
unsafe fn vm_fn(vm: JavaVM, index: usize) -> *const c_void {
    *(*vm).add(index)
}

unsafe fn clear_exception(env: JNIEnv) {
    let f: extern "C" fn(JNIEnv) = std::mem::transmute(env_fn(env, FN_EXCEPTION_CLEAR));
    f(env);
}

unsafe fn new_global_ref(env: JNIEnv, obj: JObject) -> JObject {
    let f: extern "C" fn(JNIEnv, JObject) -> JObject =
        std::mem::transmute(env_fn(env, FN_NEW_GLOBAL_REF));
    f(env, obj)
}

unsafe fn delete_global_ref(env: JNIEnv, obj: JObject) {
    let f: extern "C" fn(JNIEnv, JObject) = std::mem::transmute(env_fn(env, FN_DELETE_GLOBAL_REF));
    f(env, obj);
}

pub(super) unsafe fn delete_local_ref(env: JNIEnv, obj: JObject) {
    if !obj.is_null() {
        let f: extern "C" fn(JNIEnv, JObject) =
            std::mem::transmute(env_fn(env, FN_DELETE_LOCAL_REF));
        f(env, obj);
    }
}

unsafe fn get_object_class(env: JNIEnv, obj: JObject) -> JClass {
    let f: extern "C" fn(JNIEnv, JObject) -> JClass =
        std::mem::transmute(env_fn(env, FN_GET_OBJECT_CLASS));
    f(env, obj)
}

unsafe fn get_method_id(env: JNIEnv, cls: JClass, name: &[u8], sig: &[u8]) -> JMethodId {
    let f: extern "C" fn(JNIEnv, JClass, *const c_char, *const c_char) -> JMethodId =
        std::mem::transmute(env_fn(env, FN_GET_METHOD_ID));
    f(env, cls, name.as_ptr().cast(), sig.as_ptr().cast())
}

unsafe fn call_void_method_a(env: JNIEnv, obj: JObject, mid: JMethodId, args: *const JValue) {
    let f: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
        std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
    f(env, obj, mid, args);
}

/// Create a Java `String` via UTF-16 JNI `NewString` so 4-byte UTF-8 supplementary code points
/// (emoji, SMP scripts) and embedded NULs never trip ART's Modified-UTF-8 `NewStringUTF` check.
unsafe fn new_jstring(env: JNIEnv, s: &str) -> JString {
    let mut buf = [0; 64];
    let units = crate::fields::java_units(s, &mut buf);
    let count = units.len();
    let Ok(len) = JSize::try_from(count) else {
        throw_refusal(env, &format!("jni.string-overflow: {count} utf16 units"));
        return ptr::null_mut();
    };
    let f: extern "C" fn(JNIEnv, *const u16, JSize) -> JString =
        std::mem::transmute(env_fn(env, FN_NEW_STRING));
    let data = units.as_ptr();
    f(env, if len == 0 { ptr::null() } else { data }, len)
}

unsafe fn try_read_jstring(env: JNIEnv, s: JString) -> Option<String> {
    if s.is_null() {
        return Some(String::new());
    }
    try_read_jstring_utf16(env, s)
}

unsafe fn try_read_jstring_utf16(env: JNIEnv, s: JString) -> Option<String> {
    crate::fields::decode_utf16_strict(&try_read_utf16(env, s)?)
}

unsafe fn try_read_utf16(env: JNIEnv, s: JString) -> Option<Vec<u16>> {
    if s.is_null() {
        return None;
    }
    let len_fn: extern "C" fn(JNIEnv, JString) -> JSize =
        std::mem::transmute(env_fn(env, FN_GET_STRING_LENGTH));
    let len = len_fn(env, s);
    if len < 0 || raw::exception_pending(env) {
        return None;
    }
    if len == 0 {
        return Some(Vec::new());
    }
    let mut units = vec![0u16; len as usize];
    let region_fn: extern "C" fn(JNIEnv, JString, JSize, JSize, *mut u16) =
        std::mem::transmute(env_fn(env, FN_GET_STRING_REGION));
    region_fn(env, s, 0, len, units.as_mut_ptr());
    if raw::exception_pending(env) {
        return None;
    }
    Some(units)
}

unsafe fn read_jstring(env: JNIEnv, s: JString) -> String {
    try_read_jstring(env, s).unwrap_or_default()
}

unsafe fn new_string_array(env: JNIEnv, items: &[String]) -> JObjectArray {
    let Ok(count) = JSize::try_from(items.len()) else {
        throw_refusal(env, &format!("jni.array-overflow: {} items", items.len()));
        return ptr::null_mut();
    };
    let cls = find_class(env, b"java/lang/String\0");
    if cls.is_null() {
        return ptr::null_mut();
    }
    let mk: extern "C" fn(JNIEnv, JSize, JClass, JObject) -> JObjectArray =
        std::mem::transmute(env_fn(env, FN_NEW_OBJECT_ARRAY));
    let set: extern "C" fn(JNIEnv, JObjectArray, JSize, JObject) =
        std::mem::transmute(env_fn(env, FN_SET_OBJECT_ARRAY_ELEMENT));
    let arr = mk(env, count, cls, ptr::null_mut());
    delete_local_ref(env, cls);
    if arr.is_null() {
        return ptr::null_mut();
    }
    for (idx, s) in items.iter().enumerate() {
        let js = new_jstring(env, s);
        if js.is_null() || raw::exception_pending(env) {
            delete_local_ref(env, js);
            delete_local_ref(env, arr);
            return ptr::null_mut();
        }
        set(env, arr, idx as JSize, js);
        delete_local_ref(env, js);
        if raw::exception_pending(env) {
            delete_local_ref(env, arr);
            return ptr::null_mut();
        }
    }
    arr
}

/// Scoped JNI attachment guard: attaches the current thread transiently when it is not
/// already attached to `vm`, and detaches it on drop so Rust worker threads never leak
/// JVM thread attachments.
pub(super) struct ScopedEnv {
    vm: JavaVM,
    env: JNIEnv,
    attached_by_guard: bool,
}

impl ScopedEnv {
    pub(super) unsafe fn attach(vm: JavaVM) -> Option<Self> {
        if vm.is_null() {
            return None;
        }
        let mut env: *mut c_void = ptr::null_mut();
        let get: extern "C" fn(JavaVM, *mut *mut c_void, JInt) -> JInt =
            std::mem::transmute(vm_fn(vm, VM_GET_ENV));
        if get(vm, &mut env, JNI_VERSION_1_6) == JNI_OK && !env.is_null() {
            return Some(Self {
                vm,
                env: env.cast(),
                attached_by_guard: false,
            });
        }
        let attach: extern "C" fn(JavaVM, *mut *mut c_void, *mut c_void) -> JInt =
            std::mem::transmute(vm_fn(vm, VM_ATTACH_CURRENT_THREAD));
        if attach(vm, &mut env, ptr::null_mut()) == JNI_OK && !env.is_null() {
            return Some(Self {
                vm,
                env: env.cast(),
                attached_by_guard: true,
            });
        }
        None
    }

    #[inline]
    pub(super) fn raw(&self) -> JNIEnv {
        self.env
    }
}

impl Drop for ScopedEnv {
    fn drop(&mut self) {
        if self.attached_by_guard {
            unsafe {
                let detach: extern "C" fn(JavaVM) -> JInt =
                    std::mem::transmute(vm_fn(self.vm, VM_DETACH_CURRENT_THREAD));
                let _ = detach(self.vm);
            }
        }
    }
}

mod jni_measure;
use jni_measure::JniMeasure;

#[cfg(exact_material_type)]
unsafe fn window_font(env: JNIEnv, words: JWindowFont) -> Option<exact_core::style_ir::BodyFont> {
    let bits = raw::read_int_array(env, words, "material-sp")?;
    let font =
        exact_core::style_ir::BodyFont::material(bits.map(|word| f32::from_bits(word as u32)));
    if font.is_none() {
        throw_refusal(env, "supply positive Material sizes in ascending order");
    }
    font
}

#[cfg(exact_android_haptics)]
session_jni!(Java_exact_android_HapticNative_take(
    env, session: &mut Session
) -> JByteArray, fallback(ptr::null_mut()) {
    let mut kinds = Vec::new();
    session.engine.take_haptics(|kind| kinds.push(kind));
    if kinds.is_empty() {
        ptr::null_mut()
    } else {
        new_byte_array(env, &kinds)
    }
});

#[cfg(exact_sounds)]
session_jni!(Java_exact_android_SoundNative_take(
    env, session: &mut Session,
    monotonic_ns: JLong,
    ended: JBoolean
) -> JByteArray, fallback(ptr::null_mut()) {
    let monotonic = (monotonic_ns != 0).then_some(monotonic_ns as f64 / 1e6);
    let turn = session.take_sounds(monotonic, ended != 0);
    for why in turn.dropped {
        crate::log_warning(Some(format!("Sound dropped: {why}")));
    }
    if turn.records.is_empty() {
        ptr::null_mut()
    } else {
        new_byte_array(env, &turn.records)
    }
});

#[cfg(exact_sounds)]
session_jni!(Java_exact_android_SoundNative_files(
    env, session: &mut Session
) -> JObjectArray, fallback(ptr::null_mut()) {
    new_string_array(env, &crate::sounds::files(session.engine.plan()))
});

session_jni!(Java_exact_android_Native_takeKept(
    env, session: &mut Session
) -> JByteArray, fallback(ptr::null_mut()) {
    match session.take_kept() {
        Some(bytes) => new_byte_array(env, &bytes),
        None => ptr::null_mut(),
    }
});

// The Ibex entry point has one extra array between the saved state and viewport.
macro_rules! create_jni {
    ($name:ident $(, $ibc:ident)?) => {
        create_jni!(@entry $name, create_with_kept_and_ibc_inner,
            (plan_bytes: JByteArray), ($($ibc)?));
    };
    (window $name:ident $(, $ibc:ident)?) => {
        create_jni!(@entry $name, create_in_app_with_kept_and_ibc_inner,
            (app_handle: JLong, session_id: JLong, is_primary: JBoolean, rooted: JBoolean,
             initial_url: JString, saved_nav: JByteArray), ($($ibc)?), waker);
    };
    (@entry $name:ident, $create:ident, ($($input:ident: $ty:ident),+),
        ($($ibc:ident)?) $(, $wake:ident)?) => {
        launch_jni!($name(
            env: JNIEnv,
            _class: JClass,
            $($input: $ty,)+
            kept_bytes: JByteArray,
            $($ibc: JByteArray,)?
            width: JFloat,
            height: JFloat,
            font: JWindowFont,
            inset_top: JFloat,
            inset_right: JFloat,
            inset_bottom: JFloat,
            inset_left: JFloat,
            preferences: JWindowPreferences,
            measurer: JObject,
            $($wake: JObject,)?
        ) with sources {
            $create(
                env,
                $($input,)+
                WindowArgs {
                    kept: kept_bytes,
                    ibc: create_jni!(@ibc $($ibc)?),
                    #[cfg(exact_wall_clock)]
                    wall_clock: None,
                    width,
                    height,
                    font,
                    insets: safe_area(inset_top, inset_right, inset_bottom, inset_left),
                    preferences,
                    measurer,
                    #[cfg(exact_rust_sources)]
                    sources,
                },
                $($wake,)?
            )
        });
    };
    (@ibc) => { None };
    (@ibc $bytes:ident) => { Some($bytes) };
}

use create_jni;

#[cfg(not(exact_rust_sources))]
create_jni!(Java_exact_android_Native_createWithKept);
#[cfg(exact_rust_sources)]
create_jni!(@entry Java_exact_android_RustSources_createStandalone, create_with_kept_and_ibc_inner,
    (plan_bytes: JByteArray), (), waker);
#[cfg(feature = "ibex-carrier")]
create_jni!(
    Java_exact_android_IbexNative_createWithKeptAndIbc,
    ibc_bytes
);

fn safe_area(top: f32, right: f32, bottom: f32, left: f32) -> SafeAreaInsets {
    SafeAreaInsets {
        top,
        right,
        bottom,
        left,
    }
}

struct WindowArgs {
    kept: JByteArray,
    ibc: Option<JByteArray>,
    #[cfg(exact_wall_clock)]
    wall_clock: Option<crate::WallClockSample>,
    width: JFloat,
    height: JFloat,
    font: JWindowFont,
    insets: SafeAreaInsets,
    preferences: JWindowPreferences,
    measurer: JObject,
    #[cfg(exact_rust_sources)]
    sources: crate::SourceRegistration,
}

impl WindowArgs {
    unsafe fn read(
        self,
        env: JNIEnv,
        kept: &[u8],
    ) -> Option<(crate::BootInputs<'_>, Viewport, JniMeasure)> {
        let ibc = self.ibc;
        let code = read_byte_array(env, ibc.unwrap_or(ptr::null_mut()))?;
        if ibc.is_some() && code.is_empty() {
            throw_refusal(env, "empty app.ibc bytecode");
            return None;
        }
        #[cfg(exact_material_type)]
        let material = window_font(env, self.font)?;
        #[cfg(exact_material_type)]
        let font = material.points();
        #[cfg(not(exact_material_type))]
        let font = self.font;
        let inputs = crate::BootInputs {
            #[cfg(not(exact_screen_turn))]
            dark: self.preferences != 0,
            #[cfg(exact_screen_turn)]
            dark: self.preferences & 1 != 0,
            #[cfg(exact_screen_turn)]
            screen_turn: self.preferences as u32 >> 1,
            #[cfg(exact_wall_clock)]
            wall_clock: self.wall_clock,
            kept: (!kept.is_empty()).then_some(kept),
            ibc: ibc.map(|_| code),
            #[cfg(exact_material_type)]
            material: Some(material),
            #[cfg(exact_reduced_motion)]
            reduced_motion: raw::reduced_motion(env),
            ..Default::default()
        };
        let viewport = Viewport {
            width: self.width,
            height: self.height,
            font,
        };
        Some((inputs, viewport, JniMeasure::new(env, self.measurer)?))
    }
}

unsafe fn create_with_kept_and_ibc_inner(
    env: JNIEnv,
    plan_bytes: JByteArray,
    window: WindowArgs,
    #[cfg(exact_rust_sources)] waker: JObject,
) -> JLong {
    let Some(plan) = read_byte_array(env, plan_bytes) else {
        return 0;
    };
    let Some(kept) = read_byte_array(env, window.kept) else {
        return 0;
    };
    let insets = window.insets;
    #[cfg(exact_rust_sources)]
    let Some(wake) = window::owner_wake(env, waker) else {
        return 0;
    };
    #[cfg(exact_rust_sources)]
    let sources = window.sources;
    let Some((inputs, viewport, measure)) = window.read(env, &kept) else {
        return 0;
    };
    #[cfg(exact_rust_sources)]
    let inputs = inputs.with_linked_sources(
        sources,
        wake,
        #[cfg(exact_query_files)]
        window::query_folders(env, waker),
    );
    #[cfg(all(feature = "tier2-text", exact_tier2_text))]
    let booted = {
        let (vm, measurer) = (measure.vm, measure.measurer);
        let platform = Box::new(crate::CachedMeasure::new(measure));
        crate::core_engine::boot_with_plan(&plan, 1, platform, viewport).and_then(
            |(mut engine, decoded)| {
                if !crate::tier2_text::install_jni(&mut engine, Some(&decoded), vm, env, measurer) {
                    return Err("failed to initialize Android Tier-2 JNI shaper bridge".into());
                }
                Session::open_window(engine, viewport, insets, inputs, "/", None)
            },
        )
    };
    #[cfg(not(all(feature = "tier2-text", exact_tier2_text)))]
    let booted = Session::boot_with_inputs(&plan, 1, viewport, insets, measure, inputs);
    match booted {
        Ok(session) => Box::into_raw(Box::new(session)) as JLong,
        Err(refusal) => {
            throw_refusal(env, &format!("the session refused the plan: {refusal}"));
            0
        }
    }
}

session_jni!(Java_exact_android_Native_viewportCover(
    _env, session: &Session
) -> JBoolean, fallback(1) {
    u8::from(session.viewport_cover())
});

session_jni!(Java_exact_android_Native_takeDelta(
    env, session: &mut Session
) -> JByteArray, fallback(ptr::null_mut()) {
    match session.take_delta() {
        Some(bytes) => {
            let arr = new_byte_array(env, bytes);
            if arr.is_null() {
                session.rollback_failed_take();
            }
            arr
        }
        None => ptr::null_mut(),
    }
});

session_jni!(Java_exact_android_Native_inFlightSeq(
    _env, session: &Session
) -> JLong, fallback(0) {
    session.in_flight_seq() as JLong
});

session_jni!(Java_exact_android_Native_hasPendingRevision(
    _env, session: &Session
) -> JBoolean, fallback(0) {
    u8::from(session.has_pending_revision())
});

session_jni!(Java_exact_android_Native_acknowledgeDelta(
    _env, session: &mut Session,
    flight_seq: JLong,
    revision: JLong,
    generation: JInt,
) -> JBoolean, fallback(0), reject(flight_seq <= 0 || revision < 0 || generation < 0) {
    u8::from(session.acknowledge_delta(flight_seq as u64, revision as u64, generation as u32))
});

session_jni!(Java_exact_android_Native_refuseDelta(
    _env, session: &mut Session,
    flight_seq: JLong,
    revision: JLong,
    generation: JInt,
) -> JBoolean, fallback(0), reject(flight_seq <= 0 || revision < 0 || generation < 0) {
    u8::from(session.refuse_delta(flight_seq as u64, revision as u64, generation as u32))
});

session_jni!(Java_exact_android_Native_takeHttpRequests(
    env, session: &mut Session
) -> JByteArray, fallback(ptr::null_mut()) {
    let reqs = session.take_http_requests();
    if reqs.is_empty() {
        return ptr::null_mut();
    }
    match crate::encode_http_requests(&reqs) {
        Ok(frame) => new_byte_array(env, &frame),
        Err(refusal) => {
            throw_refusal(env, &refusal);
            ptr::null_mut()
        }
    }
});

session_jni!(Java_exact_android_Native_takeAbortedHttp(
    env, session: &mut Session
) -> JByteArray, fallback(ptr::null_mut()) {
    let aborted = session.take_aborted_http();
    if aborted.is_empty() {
        return ptr::null_mut();
    }
    let mut frame = Vec::with_capacity(4 + aborted.len() * 8);
    frame.extend_from_slice(&(aborted.len() as u32).to_le_bytes());
    for id in aborted {
        frame.extend_from_slice(&id.to_le_bytes());
    }
    new_byte_array(env, &frame)
});

session_jni!(Java_exact_android_Native_completeHttp(
    env, session: &mut Session,
    id: JLong,
    status: JInt,
    headers_frame: JByteArray,
    body: JByteArray,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let Some(bytes) = read_byte_array(env, body) else {
        return 0;
    };
    let headers = match read_byte_array(env, headers_frame) {
        Some(hbytes) => match crate::decode_http_headers(&hbytes) {
            Ok(h) => h,
            Err(refusal) => {
                throw_refusal(env, &refusal);
                return 0;
            }
        },
        None => Vec::new(),
    };
    u8::from(session.complete_http(
        id as u64,
        status as u16,
        headers,
        bytes,
        now_ms.max(0) as u64,
    ))
});

session_jni!(Java_exact_android_Native_failHttp(
    env, session: &mut Session,
    id: JLong,
    kind: JInt,
    message: JString,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let msg = if message.is_null() {
        "network error".to_owned()
    } else {
        read_jstring(env, message)
    };
    u8::from(session.fail_http_with(
        id as u64,
        crate::failure_kind_from_wire(kind.max(0) as u32),
        msg,
        now_ms.max(0) as u64,
    ))
});

/// The kernel ignores cores the app may not use, and refuses a mask with no others.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "C" fn Java_exact_android_Native_runOnCores(_: JNIEnv, _: JClass, mask: JLong) {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        extern "C" {
            fn sched_setaffinity(thread: i32, size: usize, mask: *const JLong) -> i32;
        }
        // SAFETY: Thread 0 is the caller, and the kernel reads `size` bytes of `mask`.
        unsafe { sched_setaffinity(0, size_of::<JLong>(), &mask) };
    }
    // The host tests link this library on a Mac, which cannot bind a thread to a core.
    #[cfg(not(any(target_os = "android", target_os = "linux")))]
    let _ = mask;
}

// Press, submit and native alert activation all address a target in the presented revision.
macro_rules! target_jni {
    ($name:ident, $method:ident) => {
        session_jni!($name(
            _env, session: &mut Session,
            revision: JLong,
            node: JInt,
            generation: JInt,
            now_ms: JLong,
        ) -> JBoolean, fallback(0) {
            u8::from(session.$method(
                revision as u64,
                node as u32,
                generation as u32,
                now_ms.max(0) as u64,
            ))
        });
    };
}

target_jni!(Java_exact_android_Native_press, press);

#[cfg(all(exact_native, exact_hrefs))]
session_jni!(Java_exact_android_HrefNative_pressOrExternalHref(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    now_ms: JLong,
    mouse: JString,
) -> JString, fallback(ptr::null_mut()) {
    let mouse = if cfg!(exact_press_detail) { read_jstring(env, mouse) } else { String::new() };
    match session.press_or_href(
        exact_scene::Target::new(revision as u64, node as u32, generation as u32),
        now_ms.max(0) as u64,
        mouse,
    ) {
        Some(url) => new_jstring(env, &url),
        None => ptr::null_mut(),
    }
});

session_jni!(Java_exact_android_Native_text(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    value: JString,
    secure: JBoolean,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let Some(text) = try_read_jstring_utf16(env, value) else {
        return 0;
    };
    u8::from(session.text_with_capture(
        revision as u64,
        node as u32,
        generation as u32,
        text,
        secure != 0,
        now_ms.max(0) as u64,
    ))
});

target_jni!(Java_exact_android_Native_submit, submit);

session_jni!(Java_exact_android_Native_fieldEditQueued(
    _env, session: &Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
) -> JBoolean, fallback(0) {
    u8::from(session.field_edit_queued(revision as u64, node as u32, generation as u32))
});

#[cfg(all(exact_native, exact_native_views))]
session_jni!(Java_exact_android_NativeMeasurement_report(
    _env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    width: JFloat,
    height: JFloat,
    baseline: JFloat,
) -> JBoolean, fallback(0) {
    let target = exact_scene::Target::new(revision as u64, node as u32, generation as u32);
    let baseline = (!baseline.is_nan()).then_some(baseline);
    u8::from(
        session
            .engine
            .set_native_intrinsic(target, (width, height), baseline)
            == exact_engine_api::Verdict::Accepted,
    )
});

/// 1 where the child is laid out again, 0 where nothing changes and -1 for a refusal.
#[cfg(all(exact_native, exact_native_views, exact_native_slots))]
session_jni!(Java_exact_android_SlotNative_offer(
    _env, session: &mut Session,
    node: JInt,
    generation: JInt,
    width: JFloat,
) -> JInt, fallback(-1) {
    use exact_engine_api::Verdict;
    let width = (width >= 0.).then_some(width);
    match session.offer_slot(node as u32, generation as u32, width) {
        Verdict::Accepted => 1,
        Verdict::Idle => 0,
        _ => -1,
    }
});

#[cfg(all(exact_native, exact_composition))]
session_jni!(Java_exact_android_CompositionNative_report(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    start: JBoolean,
    value: JString,
    data: JString,
    secure: JBoolean,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let Some(text) = try_read_jstring_utf16(env, value) else { return 0 };
    // The selection at start or the marked range at end can split a surrogate pair.
    let mut segment = match try_read_utf16(env, data) {
        Some(units) => crate::fields::decode_utf16_strict(&units).unwrap_or_default(),
        None => return 0,
    };
    let target = exact_scene::Target::new(revision as u64, node as u32, generation as u32);
    let request = (segment.len() as u64) << 1 | u64::from(secure != 0);
    segment.push_str(&text);
    let event = exact_engine_api::Event::Native {
        target,
        kind: if start != 0 {
            exact_scene::NativeEvent::CompositionStart
        } else {
            exact_scene::NativeEvent::CompositionEnd
        },
        request,
        value: segment,
    };
    u8::from(session.run_displayed(revision as u64, generation as u32, event.into(), now_ms.max(0) as u64, false))
});

/// One big-endian record per previous control. Adjacent controls in the same
/// cell share its bounds and keep their positions inside it.
#[cfg(exact_focus_groups)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_FocusNative_order(
    env: JNIEnv,
    _: JClass,
    data: JByteArray,
    focused: JInt,
    key: JInt,
    options: JInt,
) -> JIntArray {
    let Some(bytes) = read_byte_array(env, data) else {
        return ptr::null_mut();
    };
    raw::new_int_array(
        env,
        &crate::focus::focus_order(&bytes, focused, key, options),
    )
}

#[cfg(all(exact_native, exact_key_routes))]
session_jni!(Java_exact_android_KeyNative_send(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    key: JString,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let Some(key) = try_read_jstring_utf16(env, key) else { return 0 };
    u8::from(session.key(revision as u64, node as u32, generation as u32, key, now_ms.max(0) as u64))
});

/// The atoms of a plain field's text, which its editor asks for after each edit.
#[cfg(all(exact_native, exact_inline_atoms))]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_AtomNative_tokens(
    env: JNIEnv,
    _class: JClass,
    source: JString,
    kinds: JString,
    faces: JString,
) -> JString {
    let source = try_read_utf16(env, source).unwrap_or_default();
    let [kinds, faces] = [kinds, faces].map(|text| read_jstring(env, text));
    new_jstring(env, &crate::fields::atoms(&source, &kinds, &faces))
}

session_jni!(Java_exact_android_Native_nativeEvent(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    wire_kind: JInt,
    value: JString,
    now_ms: JLong,
) -> JBoolean, fallback(0), reject(wire_kind < 0) {
    let Some(payload) = try_read_jstring_utf16(env, value) else {
        return 0;
    };
    u8::from(session.native_event(
        revision as u64,
        node as u32,
        generation as u32,
        wire_kind as u32,
        payload,
        now_ms.max(0) as u64,
    ))
});

session_jni!(Java_exact_android_Native_scroll(
    _env, session: &mut Session,
    node: JInt,
    offset: JFloat,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.scroll(node as u32, f64::from(offset), now_ms.max(0) as u64))
});

session_jni!(Java_exact_android_Native_quietInterval(
    env, session: &mut Session,
    node: JInt,
    out_arr: JFloatArray,
) -> JBoolean, fallback(0), reject(out_arr.is_null()) {
    let Some((lo, hi)) = session.hand_quiet_interval(node as u32) else {
        return 0;
    };
    let pair = [lo, hi];
    let set: extern "C" fn(JNIEnv, JFloatArray, JSize, JSize, *const JFloat) =
        std::mem::transmute(env_fn(env, FN_SET_FLOAT_ARRAY_REGION));
    set(env, out_arr, 0, 2, pair.as_ptr());
    1
});

session_jni!(Java_exact_android_Native_back(
    _env, session: &mut Session,
    now_ms: JLong,
    expected_visit: JLong,
) -> JBoolean, fallback(0) {
    let now = now_ms.max(0) as u64;
    // Valid visit IDs start at 0 (`0 .. 2^53 - 1`); negative values denote unqualified direct Back.
    // Both `back` and `back_if_visit` enforce `no_open_dialogs()` so Activity Back never pops
    // underlying routes while a native dialog is open or opening.
    u8::from(if expected_visit < 0 {
        session.back(now)
    } else {
        session.back_if_visit(expected_visit as u64, now)
    })
});

session_jni!(Java_exact_android_Native_resizeWindow(
    _env, session: &mut Session,
    width: JFloat,
    height: JFloat,
    font: JWindowFont,
    inset_top: JFloat,
    inset_right: JFloat,
    inset_bottom: JFloat,
    inset_left: JFloat,
    keyboard: JFloat,
    now_ms: JLong,
) -> JFloat, fallback(f32::NAN) {
    #[cfg(exact_material_type)]
    let font = {
        let Some(body) = window_font(_env, font) else {
            return f32::NAN;
        };
        session.engine_mut().stage_window_font(Some(body));
        body.points()
    };
    let safe = !session.viewport_cover();
    let bottom = session.resize_window(
        Viewport {
            width,
            height,
            font,
        },
        safe_area(inset_top, inset_right, inset_bottom, inset_left),
        keyboard,
        safe,
        now_ms.max(0) as u64,
    );
    // A rejected window can return before the engine consumes the sample.
    #[cfg(exact_material_type)]
    session.engine_mut().stage_window_font(None);
    bottom.unwrap_or(f32::NAN)
});

// NaN is a display that reports no round corner.
#[cfg(exact_display_corner)]
session_jni!(Java_exact_android_CornerNative_set(
    _env, session: &mut Session,
    radius: JFloat,
    now_ms: JLong,
) -> (), fallback(()) {
    let radius = Some(radius).filter(|radius| !radius.is_nan());
    session.set_display_corner(radius, now_ms.max(0) as u64);
});

#[cfg(exact_screen_turn)]
session_jni!(Java_exact_android_ScreenTurnNative_set(
    _env, session: &mut Session,
    turn: JInt,
) -> (), fallback(()) {
    session.set_screen_turn(turn as u32);
});

#[cfg(all(exact_native, exact_dialogs, exact_point_reads))]
session_jni!(Java_exact_android_LayerNative_show(
    env, session: &mut Session,
    layers: JByteArray,
) -> (), fallback(()) {
    if let Some(rows) = read_byte_array(env, layers) {
        session.show_layers(&rows);
    }
});

#[cfg(exact_pointers)]
session_jni!(Java_exact_android_PointersNative_set(
    _env, session: &mut Session,
    kinds: JInt,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.set_pointers(kinds as u32, now_ms.max(0) as u64))
});

#[cfg(exact_reduced_motion)]
session_jni!(Java_exact_android_MotionNative_set(
    _env, session: &mut Session,
    reduced: JBoolean,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.set_reduced_motion(reduced != 0, now_ms.max(0) as u64))
});

session_jni!(Java_exact_android_Native_setDark(
    _env, session: &mut Session,
    dark: JBoolean,
) -> JBoolean, fallback(0) {
    u8::from(session.set_dark(dark != 0))
});

#[cfg(exact_app_scheme)]
session_jni!(Java_exact_android_SchemeNative_take(
    _env, session: &mut Session
) -> JInt, fallback(-1) {
    session.take_scheme().map_or(-1, JInt::from)
});

#[cfg(all(target_os = "android", not(exact_core_product)))]
#[no_mangle]
pub static EXACT_RELOADABLE: u8 = 1;

#[cfg(any(exact_viewport_scheme, not(exact_core_product)))]
session_jni!(Java_exact_android_WindowScheme_setDark(
    _env, session: &mut Session,
    dark: JBoolean,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.set_dark_at(dark != 0, now_ms.max(0) as u64))
});

session_jni!(Java_exact_android_Native_lastError(
    env, session: &mut Session
) -> JString, fallback(new_jstring(env, "")) {
    new_jstring(env, &session.take_error())
});

session_jni!(Java_exact_android_Native_setSurfaceRecord(
    env, session: &mut Session,
    name: JString,
    json: JString,
) -> JBoolean, fallback(0), reject(name.is_null() || json.is_null()) {
    let target = read_jstring(env, name);
    let payload = read_jstring(env, json);
    u8::from(session.set_surface_record(&target, &payload))
});

session_jni!(Java_exact_android_Native_takeSurfaceMessage(
    env, session: &mut Session
) -> JObjectArray, fallback(ptr::null_mut()) {
    let Some((target, text)) = session.take_surface_message() else {
        return ptr::null_mut();
    };
    new_string_array(env, &[target, text])
});

#[cfg(any(not(exact_core_product), exact_clock))]
session_jni!(Java_exact_android_Native_nextDeadline(
    env, session: &mut Session,
    out_arr: JDoubleArray,
) -> JLong, fallback(0) {
    if !out_arr.is_null() {
        let len_fn: extern "C" fn(JNIEnv, JArray) -> JSize =
            std::mem::transmute(env_fn(env, FN_GET_ARRAY_LENGTH));
        if len_fn(env, out_arr) < 3 {
            return 0;
        }
    }
    session.install_live_clock();
    let Some(scheduled) = session.next_deadline() else {
        return 0;
    };
    if !out_arr.is_null() {
        let answer = [scheduled.delay_ms, scheduled.at_ms, scheduled.frame_ms];
        let set: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *const JDouble) =
            std::mem::transmute(env_fn(env, FN_SET_DOUBLE_ARRAY_REGION));
        set(env, out_arr, 0, 3, answer.as_ptr());
    }
    scheduled.token as JLong
});

#[cfg(any(not(exact_core_product), exact_clock))]
session_jni!(Java_exact_android_Native_presentFrames(
    _env, session: &mut Session,
    interval_ms: JDouble,
) -> (), fallback(()) {
    session.present_frames(interval_ms);
});

#[cfg(any(not(exact_core_product), exact_clock))]
session_jni!(Java_exact_android_Native_wakeDeadline(
    _env, session: &mut Session,
    token: JLong,
    loader_now_ms: JLong,
) -> JInt, fallback(0), reject(token == 0) {
    match session.wake_deadline(token as u64, loader_now_ms.max(0) as u64) {
        crate::WakeOutcome::Ignored => 0,
        crate::WakeOutcome::Ran => 1,
        crate::WakeOutcome::Refused => 2,
    }
});

#[cfg(all(exact_native, exact_dialogs))]
session_jni!(Java_exact_android_DialogNative_resizeSheet(
    _env, session: &mut Session,
    node: JInt,
    generation: JInt,
    width: JFloat,
    height: JFloat,
) -> JBoolean, fallback(0) {
    session.resize_sheet(node as u32, generation as u32, width, height) as JBoolean
});

#[cfg(all(exact_native, exact_dialogs))]
target_jni!(
    Java_exact_android_DialogNative_activateDialogAction,
    activate_dialog_action
);

#[cfg(all(exact_native, exact_dialogs))]
session_jni!(Java_exact_android_DialogNative_dismissDialog(
    _env, session: &mut Session,
    dialog_node: JInt,
    generation: JInt,
    light_dismiss: JBoolean,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.dismiss_dialog(
        dialog_node as u32,
        generation as u32,
        light_dismiss != 0,
        now_ms.max(0) as u64,
    ))
});

#[cfg(all(exact_native, exact_popovers))]
session_jni!(Java_exact_android_PopoverNative_dismissPopover(
    _env, session: &mut Session,
    dialog_node: JInt,
    generation: JInt,
    outside_target: JInt,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.dismiss_from_window(
        dialog_node as u32,
        generation as u32,
        outside_target as u32,
        now_ms.max(0) as u64,
    ))
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_destroy(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) {
    if handle != 0 {
        drop(Box::from_raw(handle as *mut Session));
    }
}

#[cfg(all(exact_local_calls, not(exact_no_module_calls)))]
session_jni!(Java_exact_android_LocalCalls_take(
    env, session: &mut Session,
) -> JByteArray, fallback(ptr::null_mut()) {
    let bytes = session.take_local_calls();
    if bytes.is_empty() {
        ptr::null_mut()
    } else {
        new_byte_array(env, &bytes)
    }
});

#[cfg(all(exact_local_calls, not(exact_no_module_calls)))]
session_jni!(Java_exact_android_LocalCalls_signedOut(
    _env, session: &mut Session, now: JLong,
) -> JBoolean, fallback(0) {
    session.account_signed_out(now as u64);
    1
});

#[cfg(all(exact_local_calls, not(exact_no_module_calls)))]
session_jni!(Java_exact_android_LocalCalls_complete(
    env, session: &mut Session,
    id: JLong,
    reply: JByteArray,
    failure: JInt,
    now: JLong,
) -> JBoolean, fallback(0) {
    // A failed call has no reply, or for 4 its code, a space and its reason.
    let bytes = if reply.is_null() {
        None
    } else {
        read_byte_array(env, reply)
    };
    let failure = match failure {
        1 => Some("targetGone"),
        2 => Some("TooLarge"),
        3 => Some("PermissionDenied"),
        4 => {
            let named = bytes.and_then(|text| String::from_utf8(text).ok());
            return session.answer_local_call(id as u64, Err(named.as_deref()), now as u64) as JBoolean;
        }
        _ => None,
    };
    session.answer_local_call(id as u64, bytes.ok_or(failure), now as u64) as JBoolean
});

#[cfg(all(exact_local_calls, not(exact_no_module_calls), feature = "app-modules"))]
session_jni!(Java_exact_android_LocalCalls_sample(
    env, session: &mut Session,
    ticket: JLong,
    sequence: JLong,
    bytes: JByteArray,
    now: JLong,
) -> JInt, fallback(0) {
    let Some(bytes) = read_byte_array(env, bytes) else {
        return 0;
    };
    match session.publish_local_sample(ticket as u64, sequence as u64, &bytes, now as u64) {
        Some(exact_engine_api::Verdict::Accepted) => 1,
        Some(_) => -1,
        None => 0,
    }
});

#[cfg(exact_android_open_url)]
#[no_mangle]
pub unsafe extern "system" fn Java_exact_android_OpenUrlNative_take(
    env: JNIEnv,
    _: JClass,
    handle: JLong,
    epoch: JLong,
) -> JObjectArray {
    let Some(session) = (handle as *mut Session).as_mut() else {
        return ptr::null_mut();
    };
    let current = session.engine.seen_auth_epoch() == epoch as u64;
    let launches = session.engine.android_launches();
    let mut result = ptr::null_mut();
    if current && !launches.is_empty() {
        result = new_string_array(env, launches);
    }
    launches.clear();
    result
}

#[cfg(all(
    exact_canvas_images,
    any(exact_android_image_sizes, not(target_os = "android"))
))]
session_jni!(Java_exact_android_images_ImageNative_report(
    env, session: &mut Session,
    revision: JLong,
    batch: JByteArray,
) -> JBoolean, fallback(0) {
    use exact_engine_api::Verdict;
    let Some(bytes) = read_byte_array(env, batch) else {
        return 0;
    };
    u8::from(matches!(
        session.image_sizes(revision as u64, &bytes),
        Verdict::Accepted | Verdict::Idle | Verdict::Dropped
    ))
});
