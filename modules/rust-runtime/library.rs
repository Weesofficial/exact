//! The end of a call in the library of an app's Rust provider, on Linux and Windows
//! (LLP 1172.008.003 D3). The build compiles this file into the provider's own crate, whose lock
//! belongs to the app, so it uses only `std`.
#![allow(unexpected_cfgs)] // As in `module.rs`.
use super::{
    interface::{Call, Interface, Later, Text, VERSION},
    json,
    module::{later::Reply, Context, Json, Module, Program, Service},
};
use std::{
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
    path::Path,
};

pub const fn interface<P: Service + Default>(build: u64) -> Interface {
    Interface {
        version: VERSION,
        build,
        decode: None,
        open: open::<P>,
        call: call::<P>,
        close: close::<P>,
    }
}

extern "C" fn open<P: Service + Default>() -> *mut c_void {
    Box::into_raw(Box::new(Module::<P>::default())).cast()
}

unsafe extern "C" fn call<P: Service + Default>(module: *mut c_void, call: *const Call) {
    // SAFETY: the program makes one call at a time, and its texts and flag outlive the call.
    unsafe {
        let (module, call) = (&mut *module.cast::<Module<P>>(), &*call);
        let program = Caller(call);
        let context = Context::new(Path::new(call.folder.get()), &*call.cancelled);
        let context = context.in_program(&program);
        #[cfg(exact_streams)]
        let context = super::output::open(context, call.stream);
        #[cfg(exact_app_window)]
        let context = context.in_window(call.window);
        let fields = json::read(call.fields.get());
        let result = module.call(&context, call.operation.get(), fields);
        give(result, |answered, text| {
            (call.reply)(call.owner, answered, text)
        });
    }
}

fn give(result: Result<Json, String>, reply: impl FnOnce(bool, Text)) {
    match result.and_then(|value| json::write(&value)) {
        Ok(text) => reply(true, Text::new(&text)),
        Err(reason) => reply(false, Text::new(&reason)),
    }
}

struct Caller<'a>(&'a Call);

// SAFETY: any thread can call `later` while the call runs, and nothing else is read.
unsafe impl Sync for Caller<'_> {}

impl Program for Caller<'_> {
    fn reply(&self) -> Result<Box<dyn Reply>, String> {
        let later = unsafe { (self.0.later)(self.0.owner) };
        if later.owner.is_null() {
            return Err("this call has no later answer to give".into());
        }
        Ok(Box::new(Answer(Some(later))))
    }
}

/// The later answer that the library owes, until it has given it.
struct Answer(Option<Later>);

// SAFETY: any thread can use the program's end of a later answer.
unsafe impl Send for Answer {}

impl Answer {
    fn end(&mut self, result: Result<Json, String>) {
        if let Some(later) = self.0.take() {
            give(result, |answered, text| unsafe {
                (later.give)(later.owner, answered, text)
            });
        }
    }
}

impl Reply for Answer {
    fn cancelled(&self) -> bool {
        let later = self.0.as_ref();
        later.is_none_or(|later| unsafe { (later.cancelled)(later.owner) })
    }

    fn give(mut self: Box<Self>, result: Result<Json, String>) {
        self.end(result);
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        self.end(Err("the module gave no answer".into()));
    }
}

unsafe extern "C" fn close<P>(module: *mut c_void) {
    let module = unsafe { Box::from_raw(module.cast::<Module<P>>()) };
    let _ = catch_unwind(AssertUnwindSafe(|| drop(module)));
}

#[cfg(exact_linux_images)]
/// A still in straight-alpha sRGB, top row first, with the original upright size.
pub struct Srgb {
    pub natural: (u32, u32),
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(exact_linux_images)]
/// Inspect the signature first. Return None for another format. The target is
/// the box in device pixels, 2048 on both axes before the layout knows the box,
/// or u32::MAX on both axes for the original.
pub type ImageDecoder = fn(&[u8], (u32, u32)) -> Option<Result<Srgb, String>>;

#[cfg(exact_linux_images)]
pub const fn decoder<P: super::api::Operations>() -> Option<super::interface::Decode> {
    if P::IMAGE_DECODER.is_some() {
        Some(decode::<P>)
    } else {
        None
    }
}

#[cfg(exact_linux_images)]
unsafe extern "C" fn decode<P: super::api::Operations>(
    bytes: *const u8,
    length: usize,
    width: u32,
    height: u32,
    owner: *mut c_void,
    give: super::interface::Pixels,
    refuse: unsafe extern "C" fn(*mut c_void, Text),
) -> bool {
    // SAFETY: the program lends the file until return and copies the answer in give.
    catch_unwind(|| {
        let bytes = unsafe { std::slice::from_raw_parts(bytes, length) };
        match P::IMAGE_DECODER.unwrap()(bytes, (width, height)) {
            None => {}
            Some(Err(reason)) => unsafe { refuse(owner, Text::new(&reason)) },
            Some(Ok(p)) => unsafe {
                give(
                    owner,
                    p.natural.0,
                    p.natural.1,
                    p.width,
                    p.height,
                    p.rgba.as_ptr(),
                    p.rgba.len(),
                )
            },
        }
    })
    .is_ok()
}
