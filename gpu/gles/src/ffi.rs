//! EGL and OpenGL ES calls. A context belongs to the thread that opened it, and `Context::enter`
//! makes it current there before a device uses it. Object names, enumerants and sizes are
//! numbers that the driver checks, so a call that takes only those is safe while a context is
//! current; a call that takes a pointer is wrapped here.
//!
//! <https://registry.khronos.org/OpenGL/specs/es/3.1/es_spec_3.1.pdf>,
//! <https://registry.khronos.org/EGL/specs/eglspec.1.5.pdf>
#![allow(unsafe_code, non_snake_case)]

use crate::limits::Limits;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    ptr::{null, null_mut},
    rc::Rc,
};

type Ptr = *const c_void;

/// Enumerants of `GLES3/gl32.h` and `GLES2/gl2ext.h`, without their prefix.
pub(crate) mod gl {
    pub const COLOR_BUFFER: u32 = 0x1800;
    pub const DEPTH_BUFFER: u32 = 0x1801;
    pub const POLYGON_OFFSET_FILL: u32 = 0x8037;
    pub const TEXTURE_2D: u32 = 0x0DE1;
    pub const TEXTURE_2D_ARRAY: u32 = 0x8C1A;
    pub const TEXTURE0: u32 = 0x84C0;
    pub const TEXTURE_MAG_FILTER: u32 = 0x2800;
    pub const TEXTURE_MIN_FILTER: u32 = 0x2801;
    pub const TEXTURE_WRAP_S: u32 = 0x2802;
    pub const TEXTURE_WRAP_T: u32 = 0x2803;
    pub const TEXTURE_COMPARE_MODE: u32 = 0x884C;
    pub const TEXTURE_COMPARE_FUNC: u32 = 0x884D;
    pub const TEXTURE_MAX_ANISOTROPY: u32 = 0x84FE;
    pub const COMPARE_REF_TO_TEXTURE: u32 = 0x884E;
    pub const NEAREST: u32 = 0x2600;
    pub const LINEAR: u32 = 0x2601;
    pub const NEAREST_MIPMAP_NEAREST: u32 = 0x2700;
    pub const LINEAR_MIPMAP_NEAREST: u32 = 0x2701;
    pub const NEAREST_MIPMAP_LINEAR: u32 = 0x2702;
    pub const LINEAR_MIPMAP_LINEAR: u32 = 0x2703;
    pub const CLAMP_TO_EDGE: u32 = 0x812F;
    pub const REPEAT: u32 = 0x2901;
    pub const MIRRORED_REPEAT: u32 = 0x8370;
    pub const RED: u32 = 0x1903;
    pub const RGBA: u32 = 0x1908;
    pub const RGBA_INTEGER: u32 = 0x8D99;
    pub const DEPTH_COMPONENT: u32 = 0x1902;
    pub const R8: u32 = 0x8229;
    pub const RGBA8: u32 = 0x8058;
    pub const SRGB8_ALPHA8: u32 = 0x8C43;
    pub const RGBA16F: u32 = 0x881A;
    pub const RGBA32UI: u32 = 0x8D70;
    pub const DEPTH_COMPONENT32F: u32 = 0x8CAC;
    pub const UNSIGNED_BYTE: u32 = 0x1401;
    pub const UNSIGNED_SHORT: u32 = 0x1403;
    pub const UNSIGNED_INT: u32 = 0x1405;
    pub const FLOAT: u32 = 0x1406;
    pub const HALF_FLOAT: u32 = 0x140B;
    pub const UNIFORM_BUFFER: u32 = 0x8A11;
    pub const ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
    pub const COPY_WRITE_BUFFER: u32 = 0x8F37;
    pub const PIXEL_PACK_BUFFER: u32 = 0x88EB;
    pub const PIXEL_UNPACK_BUFFER: u32 = 0x88EC;
    pub const DYNAMIC_DRAW: u32 = 0x88E8;
    pub const STREAM_READ: u32 = 0x88E1;
    pub const FRAMEBUFFER: u32 = 0x8D40;
    pub const COLOR_ATTACHMENT0: u32 = 0x8CE0;
    pub const DEPTH_ATTACHMENT: u32 = 0x8D00;
    pub const FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
    pub const UNPACK_ROW_LENGTH: u32 = 0x0CF2;
    pub const UNPACK_ALIGNMENT: u32 = 0x0CF5;
    pub const PACK_ALIGNMENT: u32 = 0x0D05;
    pub const DITHER: u32 = 0x0BD0;
    pub const SCISSOR_TEST: u32 = 0x0C11;
    pub const CULL_FACE: u32 = 0x0B44;
    pub const DEPTH_TEST: u32 = 0x0B71;
    pub const BLEND: u32 = 0x0BE2;
    pub const PRIMITIVE_RESTART_FIXED_INDEX: u32 = 0x8D69;
    pub const FRONT: u32 = 0x0404;
    pub const BACK: u32 = 0x0405;
    pub const CW: u32 = 0x0900;
    pub const CCW: u32 = 0x0901;
    pub const NEVER: u32 = 0x0200;
}

macro_rules! calls {
    (
        safe { $($(#[$attr:meta])* $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)* }
        raw { $($raw:ident($($rty:ty),*) $(-> $rret:ty)?;)* }
    ) => {
        struct Calls {
            $($(#[$attr])* $name: unsafe extern "C" fn($($ty),*) $(-> $ret)?,)*
            $($raw: unsafe extern "C" fn($($rty),*) $(-> $rret)?,)*
        }
        impl Calls {
            /// # Safety
            /// `find` gives each name the driver's function of that name, or null.
            unsafe fn load(find: impl Fn(&CStr) -> Ptr) -> Result<Self, String> {
                let get = |name: &str| {
                    let name = CString::new(name).expect("a name has no null byte");
                    let found = find(&name);
                    (!found.is_null()).then_some(found).ok_or_else(|| {
                        format!("OpenGL ES 3.1 driver has no {name:?}; fix: use the Vulkan device")
                    })
                };
                // SAFETY: each signature is the one that its specification gives the name.
                unsafe {
                    Ok(Self {
                        $($(#[$attr])* $name: std::mem::transmute::<Ptr, unsafe extern "C" fn($($ty),*) $(-> $ret)?>(get(stringify!($name))?),)*
                        $($raw: std::mem::transmute::<Ptr, unsafe extern "C" fn($($rty),*) $(-> $rret)?>(get(stringify!($raw))?),)*
                    })
                }
            }
        }
        #[allow(clippy::too_many_arguments)]
        impl Context {
            $($(#[$attr])* pub fn $name(&self, $($arg: $ty),*) $(-> $ret)? {
                // SAFETY: the context is current and every argument is a number.
                unsafe { (self.calls.$name)($($arg),*) }
            })*
        }
    };
}

calls! {
    safe {
        glEnable(what: c_uint);
        glDisable(what: c_uint);
        glPixelStorei(what: c_uint, value: c_int);
        glBindBuffer(target: c_uint, buffer: c_uint);
        glBindBufferRange(target: c_uint, unit: c_uint, buffer: c_uint, offset: isize, size: isize);
        glActiveTexture(unit: c_uint);
        glBindTexture(target: c_uint, texture: c_uint);
        glTexStorage2D(target: c_uint, levels: c_int, format: c_uint, width: c_int, height: c_int);
        glTexStorage3D(target: c_uint, levels: c_int, format: c_uint, width: c_int, height: c_int, layers: c_int);
        glTexParameteri(target: c_uint, name: c_uint, value: c_int);
        glSamplerParameteri(sampler: c_uint, name: c_uint, value: c_int);
        glBindSampler(unit: c_uint, sampler: c_uint);
        glBindFramebuffer(target: c_uint, framebuffer: c_uint);
        glFramebufferTexture2D(target: c_uint, attachment: c_uint, kind: c_uint, texture: c_uint, level: c_int);
        glCheckFramebufferStatus(target: c_uint) -> c_uint;
        glUseProgram(program: c_uint);
        glUniform1ui(location: c_int, value: c_uint);
        glBindVertexArray(array: c_uint);
        glEnableVertexAttribArray(at: c_uint);
        glVertexAttribFormat(at: c_uint, parts: c_int, kind: c_uint, normalized: u8, offset: c_uint);
        glVertexAttribIFormat(at: c_uint, parts: c_int, kind: c_uint, offset: c_uint);
        glVertexAttribBinding(at: c_uint, slot: c_uint);
        glVertexBindingDivisor(slot: c_uint, divisor: c_uint);
        glBindVertexBuffer(slot: c_uint, buffer: c_uint, offset: isize, stride: c_int);
        glViewport(x: c_int, y: c_int, width: c_int, height: c_int);
        glScissor(x: c_int, y: c_int, width: c_int, height: c_int);
        glDepthRangef(near: f32, far: f32);
        glFrontFace(winding: c_uint);
        glCullFace(face: c_uint);
        glDepthFunc(compare: c_uint);
        glDepthMask(write: u8);
        glPolygonOffset(slope: f32, constant: f32);
        glColorMask(red: u8, green: u8, blue: u8, alpha: u8);
        glBlendColor(red: f32, green: f32, blue: f32, alpha: f32);
        glBlendEquationSeparate(color: c_uint, alpha: c_uint);
        glBlendFuncSeparate(src: c_uint, dst: c_uint, src_alpha: c_uint, dst_alpha: c_uint);
        glDrawArraysInstanced(mode: c_uint, first: c_int, count: c_int, instances: c_int);
        glFlush();
        #[cfg(target_os = "android")]
        glBlitFramebuffer(x0: i32, y0: i32, x1: i32, y1: i32, u0: i32, v0: i32, u1: i32, v1: i32, mask: u32, filter: u32);
    }
    raw {
        glGetError() -> c_uint;
        glGetIntegerv(c_uint, *mut c_int);
        glGetString(c_uint) -> *const c_char;
        glCreateShader(c_uint) -> c_uint;
        glShaderSource(c_uint, c_int, *const *const c_char, *const c_int);
        glCompileShader(c_uint);
        glGetShaderiv(c_uint, c_uint, *mut c_int);
        glGetShaderInfoLog(c_uint, c_int, *mut c_int, *mut c_char);
        glDeleteShader(c_uint);
        glCreateProgram() -> c_uint;
        glAttachShader(c_uint, c_uint);
        glLinkProgram(c_uint);
        glGetProgramiv(c_uint, c_uint, *mut c_int);
        glGetProgramInfoLog(c_uint, c_int, *mut c_int, *mut c_char);
        glGetUniformLocation(c_uint, *const c_char) -> c_int;
        glDeleteProgram(c_uint);
        glGenBuffers(c_int, *mut c_uint);
        glDeleteBuffers(c_int, *const c_uint);
        glGenTextures(c_int, *mut c_uint);
        glDeleteTextures(c_int, *const c_uint);
        glGenSamplers(c_int, *mut c_uint);
        glDeleteSamplers(c_int, *const c_uint);
        glGenFramebuffers(c_int, *mut c_uint);
        glDeleteFramebuffers(c_int, *const c_uint);
        glGenVertexArrays(c_int, *mut c_uint);
        glDeleteVertexArrays(c_int, *const c_uint);
        glBufferData(c_uint, isize, Ptr, c_uint);
        glBufferSubData(c_uint, isize, isize, Ptr);
        glMapBufferRange(c_uint, isize, isize, c_uint) -> Ptr;
        glUnmapBuffer(c_uint) -> u8;
        glTexSubImage2D(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, Ptr);
        glTexSubImage3D(c_uint, c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, Ptr);
        glReadPixels(c_int, c_int, c_int, c_int, c_uint, c_uint, Ptr);
        glDrawBuffers(c_int, *const c_uint);
        glInvalidateFramebuffer(c_uint, c_int, *const c_uint);
        glClearBufferfv(c_uint, c_int, *const f32);
        glDrawElementsInstanced(c_uint, c_int, c_uint, Ptr, c_int);
        glFenceSync(c_uint, c_uint) -> Ptr;
        glClientWaitSync(Ptr, c_uint, u64) -> c_uint;
        glDeleteSync(Ptr);
    }
}

type BaseVertexDraw = unsafe extern "C" fn(c_uint, c_int, c_uint, Ptr, c_int, c_int);

macro_rules! egl {
    ($($(#[$attr:meta])* $name:ident($($ty:ty),*) -> $ret:ty;)*) => {
        #[link(name = "dl")]
        unsafe extern "C" {
            fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        #[derive(Clone, Copy)]
        struct Egl { $($(#[$attr])* $name: unsafe extern "C" fn($($ty),*) -> $ret,)* }
        impl Egl {
            /// The library stays open for the life of the process: a driver keeps state for each
            /// thread that used it, whose destructors run after the last context.
            fn open() -> Result<Self, String> {
                #[cfg(target_os = "android")]
                const NAME: &CStr = c"libEGL.so";
                #[cfg(not(target_os = "android"))]
                const NAME: &CStr = c"libEGL.so.1";
                // Android's 32-bit C library gives RTLD_NOW another value.
                const NOW: c_int = if cfg!(all(target_os = "android", target_pointer_width = "32")) { 0 } else { 2 };
                // SAFETY: the names are terminated, and each signature is EGL's.
                unsafe {
                    let library = dlopen(NAME.as_ptr(), NOW);
                    if library.is_null() {
                        return Err(format!("OpenGL ES: {NAME:?} did not open; fix: use the Vulkan device"));
                    }
                    Ok(Self { $($(#[$attr])* $name: {
                        let name = concat!(stringify!($name), "\0");
                        let found = dlsym(library, name.as_ptr().cast());
                        if found.is_null() {
                            return Err(format!("OpenGL ES: {NAME:?} has no {}; fix: use the Vulkan device", stringify!($name)));
                        }
                        std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($ty),*) -> $ret>(found)
                    },)* })
                }
            }
        }
    };
}

egl! {
    eglGetProcAddress(*const c_char) -> Ptr;
    eglQueryString(Ptr, c_int) -> *const c_char;
    eglGetDisplay(Ptr) -> Ptr;
    eglInitialize(Ptr, *mut c_int, *mut c_int) -> c_uint;
    eglChooseConfig(Ptr, *const c_int, *mut Ptr, c_int, *mut c_int) -> c_uint;
    eglCreateContext(Ptr, Ptr, Ptr, *const c_int) -> Ptr;
    eglCreatePbufferSurface(Ptr, Ptr, *const c_int) -> Ptr;
    eglMakeCurrent(Ptr, Ptr, Ptr, Ptr) -> c_uint;
    eglGetCurrentContext() -> Ptr;
    eglDestroySurface(Ptr, Ptr) -> c_uint;
    eglDestroyContext(Ptr, Ptr) -> c_uint;
    eglGetError() -> c_int;
    #[cfg(target_os = "android")]
    eglGetConfigAttrib(Ptr, Ptr, c_int, *mut c_int) -> c_uint;
    #[cfg(target_os = "android")]
    eglCreateWindowSurface(Ptr, Ptr, Ptr, *const c_int) -> Ptr;
    #[cfg(target_os = "android")]
    eglGetCurrentSurface(c_int) -> Ptr;
    #[cfg(target_os = "android")]
    eglQuerySurface(Ptr, Ptr, c_int, *mut c_int) -> c_uint;
    #[cfg(target_os = "android")]
    eglSwapBuffers(Ptr, Ptr) -> c_uint;
}

#[cfg(target_os = "android")]
fn window_config(configs: impl IntoIterator<Item = [i32; 5]>) -> Result<usize, String> {
    configs.into_iter().position(|attributes| attributes == [8, 8, 8, 8, 0]).ok_or_else(|| {
        "OpenGL ES needs a single-sample RGBA8 EGL window and pbuffer; fix: use the Vulkan device".into()
    })
}

impl Egl {
    #[cfg(target_os = "android")]
    fn window_config(&self, display: Ptr) -> Result<Ptr, String> {
        // ES 3, window and pbuffer. Channel sizes in eglChooseConfig are only minima.
        let wanted = [0x3040, 0x40, 0x3033, 5, 0x3038];
        let mut count = 0;
        // SAFETY: the first query sizes the array, the second writes at most its length.
        // All handles belong to this display and each attribute has one writable integer.
        unsafe {
            if (self.eglChooseConfig)(display, wanted.as_ptr(), null_mut(), 0, &mut count) == 0 {
                return Err(self.failed("eglChooseConfig"));
            }
            let mut configs = vec![null(); count as usize];
            if count > 0
                && (self.eglChooseConfig)(
                    display,
                    wanted.as_ptr(),
                    configs.as_mut_ptr(),
                    count,
                    &mut count,
                ) == 0
            {
                return Err(self.failed("eglChooseConfig"));
            }
            // EGL_RED_SIZE, GREEN_SIZE, BLUE_SIZE, ALPHA_SIZE, SAMPLE_BUFFERS
            let attributes = configs[..count as usize].iter().map(|&config| {
                [0x3024, 0x3023, 0x3022, 0x3021, 0x3032].map(|key| {
                    let mut value = -1;
                    (self.eglGetConfigAttrib)(display, config, key, &mut value);
                    value
                })
            });
            Ok(configs[window_config(attributes)?])
        }
    }

    fn failed(&self, what: &str) -> String {
        // SAFETY: the call reads this thread's last error.
        let code = unsafe { (self.eglGetError)() };
        format!("OpenGL ES: {what} failed with EGL error {code:#x}; fix: use the Vulkan device")
    }

    /// Mesa's display with no window system where the library offers one, else the system's.
    fn display(&self) -> Ptr {
        const EXTENSIONS: c_int = 0x3055;
        const PLATFORM_SURFACELESS_MESA: c_uint = 0x31DD;
        type Platform = unsafe extern "C" fn(c_uint, Ptr, *const c_int) -> Ptr;
        // SAFETY: a null display asks for the client extensions, which the library keeps. The
        // extension gives the platform's function this signature.
        unsafe {
            let extensions = string((self.eglQueryString)(null(), EXTENSIONS));
            if extensions.contains("EGL_MESA_platform_surfaceless") {
                let open = (self.eglGetProcAddress)(c"eglGetPlatformDisplayEXT".as_ptr());
                if !open.is_null() {
                    let open = std::mem::transmute::<Ptr, Platform>(open);
                    return open(PLATFORM_SURFACELESS_MESA, null(), null());
                }
            }
            (self.eglGetDisplay)(null())
        }
    }
}

/// # Safety
/// `text` is null or a terminated string that nothing changes.
unsafe fn string(text: *const c_char) -> String {
    match text.is_null() {
        true => String::new(),
        // SAFETY: the caller's.
        false => unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned(),
    }
}

/// An EGL context and the driver's functions. A 1 by 1 buffer stands in for a surface.
pub(crate) struct Context {
    egl: Egl,
    #[cfg(target_os = "android")]
    config: Ptr,
    display: Ptr,
    context: Ptr,
    surface: Ptr,
    calls: Calls,
    base_vertex: Option<BaseVertexDraw>,
    pub limits: Limits,
    pub name: String,
}

impl Context {
    pub fn open() -> Result<Rc<Self>, String> {
        let egl = Egl::open()?;
        let display = egl.display();
        // SAFETY: every attribute list ends with EGL_NONE, and each out pointer is a live local.
        unsafe {
            // The display is never terminated: the system's own drawing shares it.
            if (egl.eglInitialize)(display, null_mut(), null_mut()) == 0 {
                return Err(egl.failed("the display"));
            }
            #[cfg(target_os = "android")]
            let config = egl.window_config(display)?;
            #[cfg(not(target_os = "android"))]
            let config = {
                let (mut config, mut found) = (null(), 0);
                let wanted = [0x3040, 0x40, 0x3033, 1, 0x3038];
                (egl.eglChooseConfig)(display, wanted.as_ptr(), &mut config, 1, &mut found);
                if found != 1 {
                    return Err(egl.failed("an OpenGL ES 3 configuration"));
                }
                config
            };
            // EGL_CONTEXT_CLIENT_VERSION 3 gives the highest version that is compatible.
            let context =
                (egl.eglCreateContext)(display, config, null(), [0x3098, 3, 0x3038].as_ptr());
            if context.is_null() {
                return Err(egl.failed("an OpenGL ES 3 context"));
            }
            // EGL_WIDTH, EGL_HEIGHT
            let size = [0x3057, 1, 0x3056, 1, 0x3038];
            let surface = (egl.eglCreatePbufferSurface)(display, config, size.as_ptr());
            let close = |why: String| {
                (egl.eglMakeCurrent)(display, null(), null(), null());
                if !surface.is_null() {
                    (egl.eglDestroySurface)(display, surface);
                }
                (egl.eglDestroyContext)(display, context);
                why
            };
            if surface.is_null() || (egl.eglMakeCurrent)(display, surface, surface, context) == 0 {
                return Err(close(egl.failed("the context's surface")));
            }
            // Android and Mesa give core functions here too (EGL_KHR_get_all_proc_addresses).
            let find = |name: &CStr| (egl.eglGetProcAddress)(name.as_ptr());
            let calls = Calls::load(find).map_err(close)?;
            let number = |name| {
                let mut value = 0;
                (calls.glGetIntegerv)(name, &mut value);
                value
            };
            let extensions = string((calls.glGetString)(0x1F03));
            let limits = Limits::read(number, &extensions);
            limits.check().map_err(close)?;
            let base_vertex = limits
                .base_vertex
                .map(find)
                .filter(|found| !found.is_null());
            let cx = Self {
                base_vertex: base_vertex
                    .map(|found| std::mem::transmute::<Ptr, BaseVertexDraw>(found)),
                name: string((calls.glGetString)(0x1F01)),
                egl,
                #[cfg(target_os = "android")]
                config,
                display,
                context,
                surface,
                calls,
                limits,
            };
            // Rows are packed, and a pass cuts at the scissor, which starts as the whole target.
            cx.glPixelStorei(gl::UNPACK_ALIGNMENT, 1);
            cx.glPixelStorei(gl::PACK_ALIGNMENT, 1);
            cx.glDisable(gl::DITHER);
            cx.glEnable(gl::SCISSOR_TEST);
            Ok(Rc::new(cx))
        }
    }

    /// Makes the context current on this thread, which another device may have used since.
    pub fn enter(&self) -> Result<(), String> {
        // SAFETY: the handles live as long as `self`, which stays on its thread.
        unsafe {
            let current = (self.egl.eglGetCurrentContext)() == self.context
                || (self.egl.eglMakeCurrent)(
                    self.display,
                    self.surface,
                    self.surface,
                    self.context,
                ) != 0;
            current
                .then_some(())
                .ok_or_else(|| self.egl.failed("the context"))
        }
    }

    /// The first error since the last call, by name.
    pub fn error(&self) -> Option<&'static str> {
        let mut first = None;
        // A driver may hold one flag for each of its parts.
        for _ in 0..8 {
            // SAFETY: the context is current.
            let name = match unsafe { (self.calls.glGetError)() } {
                0 => break,
                0x0500 => "GL_INVALID_ENUM",
                0x0501 => "GL_INVALID_VALUE",
                0x0502 => "GL_INVALID_OPERATION",
                0x0505 => "GL_OUT_OF_MEMORY",
                0x0506 => "GL_INVALID_FRAMEBUFFER_OPERATION",
                _ => "a GL error",
            };
            first.get_or_insert(name);
        }
        first
    }

    pub fn draws_from_base_vertex(&self) -> bool {
        self.base_vertex.is_some()
    }

    /// Compiles and links a program. The log of a failure is the driver's.
    pub fn program(self: &Rc<Self>, vertex: &str, fragment: &str) -> Result<Name, String> {
        let c = &self.calls;
        let mut log = [0; 1024];
        // SAFETY: each text outlives the call that reads it, and `log` has the size given.
        unsafe {
            let program = Name::of(self, Kind::Program, (c.glCreateProgram)());
            for (stage, text) in [(0x8B31, vertex), (0x8B30, fragment)] {
                let shader = (c.glCreateShader)(stage);
                let (text, length) = (text.as_ptr().cast(), text.len() as c_int);
                (c.glShaderSource)(shader, 1, &text, &length);
                (c.glCompileShader)(shader);
                let mut compiled = 0;
                (c.glGetShaderiv)(shader, 0x8B81, &mut compiled);
                (c.glGetShaderInfoLog)(shader, 1024, null_mut(), log.as_mut_ptr());
                (c.glAttachShader)(program.raw, shader);
                // The program keeps an attached shader until it goes.
                (c.glDeleteShader)(shader);
                if compiled == 0 {
                    return Err(string(log.as_ptr()));
                }
            }
            (c.glLinkProgram)(program.raw);
            let mut linked = 0;
            (c.glGetProgramiv)(program.raw, 0x8B82, &mut linked);
            (c.glGetProgramInfoLog)(program.raw, 1024, null_mut(), log.as_mut_ptr());
            match linked {
                0 => Err(string(log.as_ptr())),
                _ => Ok(program),
            }
        }
    }

    /// Where a program has a uniform, or -1.
    pub fn uniform(&self, program: &Name, name: &CStr) -> c_int {
        // SAFETY: the name is terminated.
        unsafe { (self.calls.glGetUniformLocation)(program.raw, name.as_ptr()) }
    }

    /// Gives the buffer bound to `target` a new store, with `bytes` or clear to zero.
    pub fn buffer_data(&self, target: u32, size: usize, bytes: Option<&[u8]>, usage: u32) {
        let zeros;
        let bytes = match bytes {
            Some(bytes) => bytes,
            None => {
                zeros = vec![0; size];
                &zeros
            }
        };
        assert_eq!(bytes.len(), size);
        // SAFETY: the driver copies `size` bytes before the call returns.
        unsafe { (self.calls.glBufferData)(target, size as isize, bytes.as_ptr().cast(), usage) }
    }

    /// Gives the buffer bound to `target` a store that the GPU writes first.
    pub fn buffer_store(&self, target: u32, size: usize, usage: u32) {
        // SAFETY: a null pointer leaves the store unwritten.
        unsafe { (self.calls.glBufferData)(target, size as isize, null(), usage) }
    }

    pub fn buffer_write(&self, target: u32, offset: usize, bytes: &[u8]) {
        let from = bytes.as_ptr().cast();
        // SAFETY: the driver copies `bytes` before the call returns, and checks the range.
        unsafe { (self.calls.glBufferSubData)(target, offset as isize, bytes.len() as isize, from) }
    }

    /// Reads the start of the buffer bound to `target`, once the GPU has written it.
    pub fn buffer_read(&self, target: u32, size: usize) -> Option<Vec<u8>> {
        const MAP_READ_BIT: c_uint = 1;
        // SAFETY: the driver maps `size` bytes or gives null, and they are copied before the
        // unmap.
        unsafe {
            let mapped = (self.calls.glMapBufferRange)(target, 0, size as isize, MAP_READ_BIT);
            if mapped.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(mapped.cast::<u8>(), size).to_vec();
            (self.calls.glUnmapBuffer)(target);
            Some(bytes)
        }
    }

    /// Writes a box of one level and layer of the texture bound to `target`. `row` pixels are
    /// from the start of one row to that of the next.
    pub fn texture_write(
        &self,
        target: u32,
        at: Texels,
        pixel: crate::convert::Pixel,
        row: u32,
        bytes: &[u8],
    ) {
        let [width, height] = at.size.map(|side| side as usize);
        let needed = ((height - 1) * row as usize + width) * pixel.bytes as usize;
        assert!(width <= row as usize && bytes.len() >= needed);
        self.glPixelStorei(gl::UNPACK_ROW_LENGTH, row as i32);
        // SAFETY: no unpack buffer is bound, and `bytes` holds every row that the driver copies.
        unsafe { self.texels(target, at, pixel, bytes.as_ptr().cast()) };
        self.glPixelStorei(gl::UNPACK_ROW_LENGTH, 0);
    }

    /// The same from the buffer bound to `PIXEL_UNPACK_BUFFER`, whose rows are packed.
    pub fn texture_copy(
        &self,
        target: u32,
        at: Texels,
        pixel: crate::convert::Pixel,
        offset: usize,
    ) {
        // SAFETY: an unpack buffer is bound, so the pointer is an offset that the driver checks.
        unsafe { self.texels(target, at, pixel, offset as Ptr) };
    }

    /// # Safety
    /// `from` is an offset into the bound unpack buffer, or bytes for the whole box.
    unsafe fn texels(&self, target: u32, at: Texels, pixel: crate::convert::Pixel, from: Ptr) {
        let level = at.level as c_int;
        let [[x, y], [w, h]] = [at.origin, at.size].map(|pair| pair.map(|side| side as c_int));
        let (format, kind) = (pixel.format, pixel.kind);
        // SAFETY: the caller's.
        unsafe {
            if target == gl::TEXTURE_2D {
                (self.calls.glTexSubImage2D)(target, level, x, y, w, h, format, kind, from);
            } else {
                let layer = at.layer as c_int;
                (self.calls.glTexSubImage3D)(
                    target, level, x, y, layer, w, h, 1, format, kind, from,
                );
            }
        }
    }

    /// Reads the framebuffer into the buffer bound to `PIXEL_PACK_BUFFER`.
    pub fn read_pixels(&self, width: u32, height: u32) {
        let (width, height) = (width as c_int, height as c_int);
        // SAFETY: a pack buffer is bound, so the pointer is an offset that the driver checks.
        unsafe {
            (self.calls.glReadPixels)(0, 0, width, height, gl::RGBA, gl::UNSIGNED_BYTE, null());
        }
    }

    pub fn draw_buffers(&self, attachments: &[u32]) {
        // SAFETY: the driver reads as many names as the slice has.
        unsafe { (self.calls.glDrawBuffers)(attachments.len() as c_int, attachments.as_ptr()) }
    }

    pub fn invalidate(&self, attachments: &[u32]) {
        let count = attachments.len() as c_int;
        // SAFETY: the driver reads as many names as the slice has.
        unsafe {
            (self.calls.glInvalidateFramebuffer)(gl::FRAMEBUFFER, count, attachments.as_ptr())
        }
    }

    pub fn clear_color(&self, target: u32, value: [f32; 4]) {
        // SAFETY: a colour has four values.
        unsafe { (self.calls.glClearBufferfv)(gl::COLOR_BUFFER, target as c_int, value.as_ptr()) }
    }

    pub fn clear_depth(&self, value: f32) {
        // SAFETY: a depth has one value.
        unsafe { (self.calls.glClearBufferfv)(gl::DEPTH_BUFFER, 0, &value) }
    }

    /// Draws from the bound index buffer, from byte `offset`. `base` is added to each index,
    /// and to the vertex number that the shader reads.
    pub fn draw_indexed(
        &self,
        mode: u32,
        count: u32,
        kind: u32,
        offset: u64,
        instances: u32,
        base: i32,
    ) {
        let (count, instances) = (count as c_int, instances as c_int);
        let offset = offset as usize as Ptr;
        // SAFETY: the bound vertex array has an index buffer, so the pointer is an offset, and
        // preflight holds the indices inside it.
        unsafe {
            match (base, self.base_vertex) {
                (0, _) => {
                    (self.calls.glDrawElementsInstanced)(mode, count, kind, offset, instances)
                }
                (_, Some(draw)) => draw(mode, count, kind, offset, instances, base),
                (_, None) => unreachable!("preflight refuses a base vertex that the driver lacks"),
            }
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: nothing holds the handles after this.
        unsafe {
            if (self.egl.eglGetCurrentContext)() == self.context {
                (self.egl.eglMakeCurrent)(self.display, null(), null(), null());
            }
            (self.egl.eglDestroySurface)(self.display, self.surface);
            (self.egl.eglDestroyContext)(self.display, self.context);
        }
    }
}

/// A box of one level and layer of a texture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Texels {
    pub level: u32,
    pub layer: u32,
    pub origin: [u32; 2],
    pub size: [u32; 2],
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Buffer,
    Texture,
    Sampler,
    Framebuffer,
    VertexArray,
    Program,
}

/// A GL object, deleted with its last holder. The driver keeps what the GPU still reads.
pub(crate) struct Name {
    cx: Rc<Context>,
    kind: Kind,
    pub raw: u32,
}

impl Name {
    fn of(cx: &Rc<Context>, kind: Kind, raw: u32) -> Self {
        let cx = cx.clone();
        Self { cx, kind, raw }
    }

    pub fn new(cx: &Rc<Context>, kind: Kind) -> Self {
        let c = &cx.calls;
        let make = match kind {
            Kind::Buffer => c.glGenBuffers,
            Kind::Texture => c.glGenTextures,
            Kind::Sampler => c.glGenSamplers,
            Kind::Framebuffer => c.glGenFramebuffers,
            Kind::VertexArray => c.glGenVertexArrays,
            Kind::Program => unreachable!("Context::program makes programs"),
        };
        let mut raw = 0;
        // SAFETY: the driver writes one name.
        unsafe { make(1, &mut raw) };
        Self::of(cx, kind, raw)
    }
}

impl Drop for Name {
    fn drop(&mut self) {
        if self.cx.enter().is_err() {
            return;
        }
        let c = &self.cx.calls;
        // SAFETY: the driver reads one name, which nothing uses after this.
        unsafe {
            match self.kind {
                Kind::Buffer => (c.glDeleteBuffers)(1, &self.raw),
                Kind::Texture => (c.glDeleteTextures)(1, &self.raw),
                Kind::Sampler => (c.glDeleteSamplers)(1, &self.raw),
                Kind::Framebuffer => (c.glDeleteFramebuffers)(1, &self.raw),
                Kind::VertexArray => (c.glDeleteVertexArrays)(1, &self.raw),
                Kind::Program => (c.glDeleteProgram)(self.raw),
            }
        }
    }
}

/// Passes when the GPU has done what was given before it.
pub(crate) struct Fence {
    cx: Rc<Context>,
    raw: Ptr,
}

impl Fence {
    pub fn new(cx: &Rc<Context>) -> Result<Self, String> {
        // SAFETY: GL_SYNC_GPU_COMMANDS_COMPLETE takes no flags.
        let raw = unsafe { (cx.calls.glFenceSync)(0x9117, 0) };
        let cx = cx.clone();
        (!raw.is_null())
            .then_some(Self { cx, raw })
            .ok_or("OpenGL ES made no fence".into())
    }

    /// Whether it passed within `nanos`.
    pub fn wait(&self, nanos: u64) -> Result<bool, String> {
        const FLUSH_COMMANDS_BIT: c_uint = 1;
        // SAFETY: the fence lives as long as `self`.
        match unsafe { (self.cx.calls.glClientWaitSync)(self.raw, FLUSH_COMMANDS_BIT, nanos) } {
            // GL_ALREADY_SIGNALED, GL_CONDITION_SATISFIED
            0x911A | 0x911C => Ok(true),
            // GL_TIMEOUT_EXPIRED
            0x911B => Ok(false),
            _ => Err("OpenGL ES wait failed".into()),
        }
    }
}

impl Drop for Fence {
    fn drop(&mut self) {
        if self.cx.enter().is_ok() {
            // SAFETY: nothing waits for the fence after this.
            unsafe { (self.cx.calls.glDeleteSync)(self.raw) }
        }
    }
}

#[cfg(target_os = "android")]
pub(crate) use android::Window;

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use crate::GlesDevice;
    use exact_gpu_device::{Presentation, Size, SurfaceId};

    pub(crate) struct Window {
        cx: Rc<Context>,
        id: SurfaceId,
        visible: bool,
        surface: Ptr,
    }

    impl GlesDevice {
        /// Presents to one Android window until detached. The context keeps its textures across windows.
        ///
        /// # Safety
        /// `window` must point to a live ANativeWindow available to EGL until detach or device drop.
        pub unsafe fn attach_android_surface(
            &mut self,
            id: SurfaceId,
            window: *mut c_void,
        ) -> Result<(), String> {
            if self.lost {
                return Err("OpenGL ES device lost; fix: open another".into());
            }
            if self.window.is_some() {
                return Err(
                    "OpenGL ES already has a window. Detach it before attaching another.".into(),
                );
            }
            let cx = &self.cx;
            // SAFETY: the caller supplies the window and the open context owns the config.
            let surface =
                unsafe { (cx.egl.eglCreateWindowSurface)(cx.display, cx.config, window, null()) };
            if surface.is_null() {
                return Err(cx.egl.failed("eglCreateWindowSurface"));
            }
            let attached = Window {
                cx: cx.clone(),
                surface,
                visible: true,
                id,
            };
            attached.bind(surface)?;
            self.window = Some(attached);
            self.table.attach(id);
            Ok(())
        }

        /// A hidden window stays attached but receives no buffers until shown again.
        pub fn set_android_visible(&mut self, shown: bool) -> Result<(), String> {
            if self.lost {
                return Err("OpenGL ES device lost; fix: open another".into());
            }
            let window = self.window.as_mut().ok_or_else(|| {
                "OpenGL ES has no window. Attach one before changing visibility.".to_owned()
            })?;
            window.visible = shown;
            Ok(())
        }

        /// Releases the window before the host returns it to Android.
        pub fn detach_android_surface(&mut self, id: SurfaceId) -> Result<(), String> {
            let window = self.window.as_ref().filter(|w| w.id == id).ok_or_else(|| {
                format!(
                    "OpenGL ES surface {} is not attached. Detach the active surface.",
                    id.0
                )
            })?;
            let result = window.bind(self.cx.surface);
            self.table.detach(id);
            self.window = None;
            result
        }
    }

    impl Window {
        fn bind(&self, surface: Ptr) -> Result<(), String> {
            let cx = &self.cx;
            // SAFETY: both surfaces have the context's config and live on this thread.
            if unsafe { (cx.egl.eglMakeCurrent)(cx.display, surface, surface, cx.context) } == 0 {
                return Err(cx.egl.failed("eglMakeCurrent"));
            }
            Ok(())
        }

        pub fn present(&self, size: Size) -> Result<Presentation, String> {
            let cx = &self.cx;
            if !self.visible {
                return Ok(Presentation::PresentSkipped);
            }
            // A second device may have taken the thread since the last swap.
            // SAFETY: EGL_DRAW asks for the current thread's draw surface.
            if unsafe { (cx.egl.eglGetCurrentSurface)(0x3059) } != self.surface {
                self.bind(self.surface)?;
            }
            let dimension = |attribute| {
                let mut value = 0;
                // SAFETY: the window is attached and the output is a local integer.
                if unsafe {
                    (cx.egl.eglQuerySurface)(cx.display, self.surface, attribute, &mut value)
                } == 0
                {
                    return Err(cx.egl.failed("eglQuerySurface"));
                }
                Ok(value)
            };
            let (width, height) = (dimension(0x3057)?, dimension(0x3056)?);
            if let Some(error) = cx.error() {
                return Err(format!("OpenGL ES frame before presentation: {error}"));
            }
            if width <= 0 || height <= 0 {
                return Ok(Presentation::PresentSkipped);
            }
            // Keep the texture bound for reading. Its first row goes at the top of the window.
            cx.glBindFramebuffer(0x8CA9, 0);
            cx.glDisable(gl::SCISSOR_TEST);
            cx.glColorMask(1, 1, 1, 1);
            cx.glBlitFramebuffer(
                0,
                0,
                size.width as i32,
                size.height as i32,
                0,
                height,
                width,
                0,
                0x4000,
                gl::LINEAR,
            );
            cx.glEnable(gl::SCISSOR_TEST);
            if let Some(error) = cx.error() {
                return Err(format!("OpenGL ES window blit: {error}"));
            }
            // SAFETY: this thread owns the current surface.
            if unsafe { (cx.egl.eglSwapBuffers)(cx.display, self.surface) } == 0 {
                return Err(cx.egl.failed("eglSwapBuffers"));
            }
            Ok(Presentation::NotReported)
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            let cx = &self.cx;
            // SAFETY: release our current surface even if the pbuffer bind failed.
            // A different device may own this thread by now.
            unsafe {
                if (cx.egl.eglGetCurrentSurface)(0x3059) == self.surface {
                    (cx.egl.eglMakeCurrent)(cx.display, null(), null(), null());
                }
                (cx.egl.eglDestroySurface)(cx.display, self.surface);
            }
        }
    }
}

#[cfg(all(test, target_os = "android"))]
mod window_tests;
