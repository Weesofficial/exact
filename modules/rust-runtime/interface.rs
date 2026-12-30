//! What a desktop program and the library of an app's Rust provider know of each other
//! (LLP 1172.008.003 D3). Both compile this file. Each side frees only what it allocated.
use std::{ffi::c_void, slice, str, sync::atomic::AtomicBool};

/// Changes with anything below. A program refuses a library that has another.
pub const VERSION: u32 = 5;

/// The library exports one function, `exact_module`, which gives this.
#[repr(C)]
pub struct Interface {
    /// The first field in every version, so a program can read it from any library.
    pub version: u32,
    /// Names the sources that the library and the program were built from.
    pub build: u64,
    pub open: extern "C" fn() -> *mut c_void,
    /// Runs one operation and calls `reply` once before it returns. The program does not read that
    /// answer after a call of `later`.
    pub call: unsafe extern "C" fn(module: *mut c_void, call: *const Call),
    pub decode: Option<Decode>,
    pub close: unsafe extern "C" fn(module: *mut c_void),
}

#[repr(C)]
pub struct Call {
    pub operation: Text,
    pub fields: Text,
    /// Empty when the session keeps no files.
    pub folder: Text,
    pub cancelled: *const AtomicBool,
    pub owner: *mut c_void,
    /// Copies the answer, or the reason that there is none.
    pub reply: unsafe extern "C" fn(owner: *mut c_void, answered: bool, text: Text),
    /// Takes the answer from another thread, also after the call has returned.
    pub later: unsafe extern "C" fn(owner: *mut c_void) -> Later,
    /// The stream that the call opens, or null. The library has it from then on.
    pub stream: *const Stream,
    /// The app's window or null, from any thread. Only the program of a Windows app has it.
    pub window: Option<Window>,
}

/// What either side lends lives only for its call. A decoder that recognizes the
/// file calls `give` once with upright sRGB pixels, or `refuse` once with the reason.
/// One that calls neither leaves the host's own error in place. False after a panic.
pub type Decode = unsafe extern "C" fn(
    bytes: *const u8,
    length: usize,
    width: u32,
    height: u32,
    owner: *mut c_void,
    give: Pixels,
    refuse: unsafe extern "C" fn(owner: *mut c_void, reason: Text),
) -> bool;
pub type Pixels = unsafe extern "C" fn(
    owner: *mut c_void,
    original_width: u32,
    original_height: u32,
    width: u32,
    height: u32,
    rgba: *const u8,
    length: usize,
);

pub type Window = extern "C" fn() -> *mut c_void;

/// The program's end of a call that answers later. The library can use it from any thread until
/// `give`, which it calls once.
#[repr(C)]
pub struct Later {
    /// Null if the call opens a stream or has a later answer already.
    pub owner: *mut c_void,
    pub cancelled: unsafe extern "C" fn(owner: *mut c_void) -> bool,
    /// As `reply` of `Call`.
    pub give: unsafe extern "C" fn(owner: *mut c_void, answered: bool, text: Text),
}

/// The program's end of a stream. The library can use it from any thread until `release`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Stream {
    pub owner: *const c_void,
    /// Takes a value as JSON, or nothing for one that JSON cannot carry. It waits when the
    /// declared policy does. False once the page has closed the stream.
    pub send: unsafe extern "C" fn(owner: *const c_void, value: Text) -> bool,
    pub closed: unsafe extern "C" fn(owner: *const c_void) -> bool,
    pub on_close: unsafe extern "C" fn(owner: *const c_void, hook: Hook),
    pub release: unsafe extern "C" fn(owner: *const c_void),
}

/// What the library does when the page closes a stream.
#[repr(C)]
pub struct Hook {
    pub data: *mut c_void,
    /// The program calls it once, with false if the stream ended first.
    pub call: unsafe extern "C" fn(data: *mut c_void, closed: bool),
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Text {
    bytes: *const u8,
    length: usize,
}

impl Text {
    pub fn new(text: &str) -> Self {
        Self {
            bytes: text.as_ptr(),
            length: text.len(),
        }
    }

    /// # Safety
    /// The text that `new` got must live as long as `'a`.
    pub unsafe fn get<'a>(self) -> &'a str {
        unsafe { str::from_utf8_unchecked(slice::from_raw_parts(self.bytes, self.length)) }
    }
}
