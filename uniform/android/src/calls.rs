//! The functions of `exact.android.UniformNative`, which the host calls on one thread.
use crate::{
    bitmap::Bitmap,
    pace::Due,
    screen::Screen,
    view::{Acts, First, Moved, View, log},
};
use exact_gpu_device::Size;
use exact_scene::{Array, Fill, Header, Placed, Revision};
use exact_uniform::Scheme;
use jni::objects::{JByteArray, JByteBuffer, JClass, JFloatArray, JIntArray, JObject, JString};
use jni::sys::{JNIEnv as RawEnv, jboolean, jfloat, jint, jintArray, jlong, jobject, jstring};
use jni::{Env, EnvUnowned, errors::LogErrorAndDefault};
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    mem, ptr, slice,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

/// A revision, and the engine's faces of Android's fonts when there are others than before.
struct Given(Arc<Revision>, Option<Vec<String>>);

/// What the host holds. The engine gives revisions on its own thread, and everything else is
/// called on the one that draws.
struct Open {
    given: Mutex<Vec<Given>>,
    /// A thread that reads the scene of this revision, which has all of it.
    first: Mutex<Option<(u64, JoinHandle<Option<First>>)>>,
    view: UnsafeCell<View>,
}

/// Gives an array of a revision, and writes its count.
type Rows = unsafe extern "C" fn(*const c_void, u32, *mut usize) -> *const c_void;

/// The revision of the library that the engine is in.
struct Lent {
    revision: *const c_void,
    rows: Rows,
}

impl Fill for Lent {
    fn fill<T: Clone>(&mut self, array: Array) -> Vec<T> {
        let mut count = 0;
        // SAFETY: `rows` gives this array of the revision, as `apply` says.
        let rows = unsafe { (self.rows)(self.revision, array as u32, &mut count) };
        if rows.is_null() || count == 0 {
            return vec![];
        }
        // SAFETY: The scene's table gives the layout of each array's rows, for C as for Rust.
        unsafe { slice::from_raw_parts(rows.cast::<T>(), count) }.to_vec()
    }
}

/// Takes a revision of the scene. The engine's library calls it by the address that
/// `UniformNative.apply` gives.
///
/// # Safety
/// `open` is open, `header` is the revision's, and `rows` gives the arrays of `revision`. `faces` is
/// null, or has the names of that many bytes, each with a line's end after it.
unsafe extern "C" fn apply(
    open: *const c_void,
    header: *const c_void,
    revision: *const c_void,
    rows: Rows,
    faces: *const u8,
    names: usize,
) {
    let (open, header) = unsafe { (&*open.cast::<Open>(), *header.cast::<Header>()) };
    let revision = Revision::filled(header, &mut Lent { revision, rows });
    let faces = (!faces.is_null()).then(|| {
        let names = unsafe { slice::from_raw_parts(faces, names) };
        String::from_utf8_lossy(names)
            .lines()
            .map(String::from)
            .collect()
    });
    let revision = Arc::new(revision);
    if revision.header.whole != 0 {
        let whole = revision.clone();
        let reads = thread::Builder::new().name("uniform scene".into());
        let reads = reads.spawn(move || First::read(&whole)).ok();
        *open.first.lock().unwrap() = reads.map(|reads| (revision.header.revision, reads));
    }
    open.given.lock().unwrap().push(Given(revision, faces));
}

/// # Safety
/// The host holds `open`, and the thread is the one that draws.
unsafe fn held<'a>(open: jlong) -> &'a mut View {
    let open = unsafe { &*(open as *const Open) };
    unsafe { &mut *open.view.get() }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_UniformNative_apply(_: EnvUnowned, _: JClass) -> jlong {
    apply as *const () as jlong
}

/// Begins to open what [`Java_exact_android_UniformNative_open`] waits for, on any thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_UniformNative_prepare(
    mut env: EnvUnowned,
    _: JClass,
    cache: JString,
) {
    let cache = env.with_env(|env| cache.try_to_string(env));
    View::prepare(cache.resolve::<LogErrorAndDefault>().into());
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_UniformNative_open(
    mut env: EnvUnowned,
    _: JClass,
    cache: JString,
) -> jlong {
    let cache = env.with_env(|env| cache.try_to_string(env));
    match View::open(cache.resolve::<LogErrorAndDefault>().into()) {
        Ok(view) => {
            let view = UnsafeCell::new(view);
            let (given, first) = Default::default();
            Box::into_raw(Box::new(Open { given, first, view })) as jlong
        }
        Err(why) => {
            log(&format!("The uniform renderer cannot draw here: {why}"));
            0
        }
    }
}

/// # Safety
/// The view is open, and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_close(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
) {
    drop(unsafe { Box::from_raw(view as *mut Open) });
}

/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_scroll(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    x: jfloat,
    y: jfloat,
) {
    unsafe { held(view) }.scroll(node as u32, [x, y]);
}

/// Shows boxes of that revision where the host has them. `boxes` has ten numbers for each: its node, and as
/// the bits of floats its left and top in its parent, its width and height, the same four of what clips its
/// content, and the height of what scrolls in it.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_place(
    env: EnvUnowned,
    _: JClass,
    open: jlong,
    revision: jlong,
    boxes: JIntArray,
) {
    let boxes = numbers(env, &boxes);
    let boxes = boxes
        .as_chunks::<10>()
        .0
        .iter()
        .map(|&[node, ref at @ ..]| {
            let [x, y, width, height, left, top, wide, high, content] =
                at.map(|bits| f32::from_bits(bits as u32));
            Placed {
                node: node as u32,
                frame: [x, y, width, height],
                clip: [left, top, wide, high],
                content,
            }
        });
    unsafe { up_to(open, revision) }.place(boxes);
}

/// Gives the app's vector drawings, as `bake-vectors` of `exact-android-tool` writes them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_drawings(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    catalogue: JByteArray,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let catalogue = env.convert_byte_array(&catalogue)?;
        unsafe { held(view) }.drawings(&catalogue);
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Forgets the page for 0 or the dialog or sheet `top`, whose view is gone.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_end(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    top: jint,
) {
    unsafe { held(view) }.end(top as u32);
}

/// The name of a font that is in the app and that the revisions given so far use, or null when the
/// renderer has them all. The host answers with [`Java_exact_android_UniformNative_font`].
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_face(
    env: EnvUnowned,
    _: JClass,
    open: jlong,
) -> jstring {
    let given = unsafe { &*(open as *const Open) }.given.lock().unwrap();
    let faces = given.iter().filter_map(|given| given.1.as_ref()).flatten();
    let face = unsafe { held(open) }.face(faces).cloned();
    drop(given);
    string(env, face.as_ref())
}

/// Gives a font of the app by that name: its file, or null if the app has none, the number of the
/// font in the file, and its axes as the end of a name has them.
///
/// # Safety
/// The view is open, and the buffer is direct.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_font(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    face: JString,
    file: JByteBuffer,
    index: jint,
    axes: JString,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let (face, axes) = (face.try_to_string(env)?, axes.try_to_string(env)?);
        let file = match file.is_null() {
            true => None,
            false => Some(unsafe { bytes(env, &file) }?.to_vec()),
        };
        unsafe { held(view) }.font(face, file, index as u32, &axes);
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Asks the host to draw a glyph: gives its number, its size and the name of its face with a space
/// between them, or null when there is none.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_wanted(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jstring {
    string(env, unsafe { held(view) }.wanted().as_ref())
}

/// Gives a bitmap of the glyph that [`Java_exact_android_UniformNative_wanted`] gave last, like that of
/// a picture, and its left, top, right and bottom in CSS pixels from the pen.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_letter(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    bitmap: JObject,
    edges: JFloatArray,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let mut at = [0.; 4];
        edges.get_region(env, 0, &mut at)?;
        if let Some(bitmap) = Bitmap::of(env, &bitmap)? {
            unsafe { held(view) }.draw(bitmap, at);
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// # Safety
/// The buffer is direct, and nothing writes it while the caller reads it.
unsafe fn bytes<'a>(env: &Env, buffer: &'a JByteBuffer) -> jni::errors::Result<&'a [u8]> {
    let at = env.get_direct_buffer_address(buffer)?;
    let room = env.get_direct_buffer_capacity(buffer)?;
    // SAFETY: The direct buffer has this many bytes.
    Ok(unsafe { slice::from_raw_parts(at, room) })
}

/// Gives a picture that the scene names by `source`: a bitmap that does not change, of four bytes for
/// each pixel, its colours multiplied by its alpha.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_picture(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    source: JString,
    bitmap: JObject,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let source = source.try_to_string(env)?;
        if let Some(bitmap) = Bitmap::of(env, &bitmap)? {
            unsafe { held(view) }.picture(&source, bitmap);
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Names all text fields in scrollers, which whole frames show from pictures.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_fields(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
    nodes: JIntArray,
) {
    let nodes: Vec<u32> = numbers(env, &nodes)
        .iter()
        .map(|node| *node as u32)
        .collect();
    unsafe { held(view) }.set_fields(&nodes);
}

/// Whether there is no picture of one of them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_lacks(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
) -> jboolean {
    unsafe { held(view) }.lacks_field(node as u32)
}

/// Gives a picture of one of them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_field(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    bitmap: JObject,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        if let Some(bitmap) = Bitmap::of(env, &bitmap)? {
            unsafe { held(view) }.draw_field(node as u32, &bitmap);
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Forgets a picture that the scene names no more.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_forget(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    source: JString,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        unsafe { held(view) }.forget(&source.try_to_string(env)?);
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Drops the pixels of a picture that the host has no room for. Whether no thread reads them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_drop(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    source: JString,
) -> bool {
    env.with_env(|env| -> jni::errors::Result<_> {
        Ok(unsafe { held(view) }.drop(&source.try_to_string(env)?))
    })
    .resolve::<LogErrorAndDefault>()
}

/// Lets go of what only the next scroll could use, once nothing was drawn for a while. Says whether a
/// whole frame is on the screen, so that the host's window shows nothing.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_rest(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jboolean {
    unsafe { held(view) }.rest()
}

/// The source of a picture that the renderer has no more use for now, or null. The host can let go of its
/// bitmap too, if it can give it again. After null, pictures made since are for the next time.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_letGo(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jstring {
    string(env, unsafe { held(view) }.let_go())
}

/// The source of a picture that the renderer let go of and that is to be given again, or null.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_missing(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jstring {
    string(env, unsafe { held(view) }.missing())
}

fn string(mut env: EnvUnowned, text: Option<&String>) -> jstring {
    env.with_env(|env| -> jni::errors::Result<_> {
        text.map_or(Ok(ptr::null_mut()), |text| {
            Ok(env.new_string(text)?.into_raw())
        })
    })
    .resolve::<LogErrorAndDefault>()
}

/// Plans and draws what the page for 0, or the open dialog `top`, shows at a revision. Gives 1 if it is
/// to be called again for the next refresh, and with that 2 if [`Java_exact_android_UniformNative_missing`]
/// has a picture and 4 if [`Java_exact_android_UniformNative_gone`] has textures. `moves` has four numbers
/// for each box in it that the host moves: its node, how far right and down in device pixels, and its
/// colour as 0xAARRGGBB.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_refresh(
    env: EnvUnowned,
    _: JClass,
    open: jlong,
    top: jint,
    revision: jlong,
    width: jint,
    height: jint,
    scale: jfloat,
    dark: jboolean,
    ground: jint,
    moves: JIntArray,
) -> jint {
    let moves = moved(env, &moves);
    let Some(size) = size(width, height) else {
        return 0;
    };
    let view = unsafe { up_to(open, revision) };
    let more = view.refresh(top as u32, size, scale, scheme(dark), opaque(ground), moves);
    news(view, more)
}

/// Takes the `Surface` beneath the host's view, which shows whole frames, or null when that is gone.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_window(
    env: *mut RawEnv,
    _: JClass,
    view: jlong,
    surface: jobject,
) {
    let screen = match surface.is_null() {
        true => None,
        false => unsafe { Screen::open(env.cast(), surface.cast()) },
    };
    unsafe { held(view) }.window(screen);
}

/// Draws the page as one frame of that surface, and gives what
/// [`Java_exact_android_UniformNative_refresh`] does for it. Or it gives -1 and draws nothing, when the
/// page shows a box that only the host can draw. The host stretches the scroller `pulled`, or none for 0:
/// `x` and `y` are how much is added to the scale at its left and its top, or below 0 at its right and its
/// bottom. The frame shows from the first refresh of the screen that is not before `due`, if the window
/// system has it `by` then, and a refresh takes so long, all on `System.nanoTime`'s clock. For a `due` of 0
/// it shows at once, and the window system has it when this returns.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_whole(
    env: EnvUnowned,
    _: JClass,
    open: jlong,
    revision: jlong,
    width: jint,
    height: jint,
    scale: jfloat,
    dark: jboolean,
    ground: jint,
    moves: JIntArray,
    pulled: jint,
    x: jfloat,
    y: jfloat,
    due: jlong,
    by: jlong,
    refresh: jlong,
) -> jint {
    let moves = moved(env, &moves);
    let (Some(size), Some(ground)) = (size(width, height), opaque(ground)) else {
        return -1;
    };
    let view = unsafe { up_to(open, revision) };
    let pulled = (pulled != 0).then_some((pulled as u32, [x, y]));
    match view.whole(
        size,
        scale,
        scheme(dark),
        ground,
        Acts { moves, pulled },
        Due {
            from: due,
            by,
            refresh,
        },
    ) {
        Some(more) => news(view, more),
        None => -1,
    }
}

fn numbers(mut env: EnvUnowned, array: &JIntArray) -> Vec<jint> {
    let numbers = env.with_env(|env| -> jni::errors::Result<_> {
        let mut out = vec![0; array.len(env)?];
        array.get_region(env, 0, &mut out)?;
        Ok(out)
    });
    numbers.resolve::<LogErrorAndDefault>()
}

fn moved(env: EnvUnowned, moves: &JIntArray) -> Vec<Moved> {
    let moves = numbers(env, moves);
    let moves = moves.as_chunks::<4>().0.iter();
    let moves = moves.map(|&[node, x, y, fill]| Moved {
        node: node as u32,
        by: [x, y],
        fill: (fill as u32).rotate_left(8),
    });
    moves.collect()
}

fn size(width: jint, height: jint) -> Option<Size> {
    (width > 0 && height > 0).then_some(Size {
        width: width as u32,
        height: height as u32,
    })
}

fn scheme(dark: jboolean) -> Scheme {
    if dark { Scheme::Dark } else { Scheme::Light }
}

/// The red, green and blue of a colour that nothing shows through.
fn opaque(colour: jint) -> Option<[u8; 3]> {
    let [alpha, red, green, blue] = colour.to_be_bytes();
    (alpha == 255).then_some([red, green, blue])
}

fn news(view: &View, more: bool) -> jint {
    let [missing, gone] = view.asks();
    jint::from(more) | jint::from(missing) << 1 | jint::from(gone) << 2
}

/// Draws a box of the scene that the last refresh showed, for [`Java_exact_android_UniformNative_shown`],
/// before the host takes it away.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_still(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    width: jint,
    height: jint,
) {
    let size = Size {
        width: width as u32,
        height: height as u32,
    };
    unsafe { held(view) }.still(node as u32, size);
}

/// Writes what the last refresh shows of the page for 0, of a dialog or of a box that moves, as
/// [`Surface::shown`](crate::surface::Surface::shown) does. Gives how many numbers that is, and writes none
/// where `into` has not as many.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_shown(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    into: JIntArray,
) -> jint {
    let shown = unsafe { held(view) }.shown(node as u32);
    env.with_env(|env| -> jni::errors::Result<_> {
        if shown.len() <= into.len(env)? {
            into.set_region(env, 0, &shown)?;
        }
        Ok(shown.len() as jint)
    })
    .resolve::<LogErrorAndDefault>()
}

/// The textures that are gone since the last call.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_gone(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jintArray {
    let gone = unsafe { held(view) }.gone();
    env.with_env(|env| -> jni::errors::Result<_> {
        let out = env.new_int_array(gone.len())?;
        out.set_region(env, 0, &gone)?;
        Ok(out.into_raw())
    })
    .resolve::<LogErrorAndDefault>()
}

#[link(name = "android")]
unsafe extern "C" {
    fn AHardwareBuffer_toHardwareBuffer(env: *mut RawEnv, buffer: *mut c_void) -> jobject;
}

/// Gives the `HardwareBuffer` that a tile's texture was drawn into, once, or null.
///
/// # Safety
/// `view` is open, and the thread is the one that draws.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_tile(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
    texture: jint,
) -> jobject {
    match unsafe { held(view) }.tile(texture as u32) {
        // SAFETY: The buffer is live, and Java's object holds it from here on.
        Some(memory) => unsafe { AHardwareBuffer_toHardwareBuffer(env.as_raw(), memory.as_ptr()) },
        None => ptr::null_mut(),
    }
}

/// The view, with the scene of a revision.
///
/// # Safety
/// The view is open.
unsafe fn up_to<'a>(open: jlong, revision: jlong) -> &'a mut View {
    let view = unsafe { held(open) };
    // Those after it are for a scene that the host does not show yet.
    let open = unsafe { &*(open as *const Open) };
    let mut given = open.given.lock().unwrap();
    let later = given.partition_point(|Given(given, _)| given.header.revision <= revision as u64);
    let later = given.split_off(later);
    let given = mem::replace(&mut *given, later);
    for Given(revision, faces) in given {
        if let Some(faces) = faces {
            view.faces(faces);
        }
        let mut first = open.first.lock().unwrap();
        let first = first.take_if(|(of, _)| *of == revision.header.revision);
        // Without what the thread has read, the view reads the scene itself and says what is wrong.
        let first = first.and_then(|(_, reads)| reads.join().ok().flatten());
        view.apply(&revision, first);
    }
    view
}
