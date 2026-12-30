//! What a view shows as tiles: the page, a dialog or a box that moves. One GPU queue draws them all.
use crate::{
    driver::{Driver, refused_device, refused_driver},
    pace::Due,
    screen::{Screen, Shown},
    view::log,
};
use exact_gpu_device::*;
use exact_gpu_vulkan::{LayerMemory, VulkanDevice, read_saved_pipeline_cache};
use exact_painted::Read;
use exact_uniform::{
    Copier, Layer, Place, Plan, QuickMap, QuickSet, RasterKey, Renderer, Scheme, Shape, Shows,
    Tiles, Whole, uncover,
};
use std::{
    collections::VecDeque,
    ffi::{CStr, CString, c_char, c_int},
    fs::{self, File},
    mem,
    path::PathBuf,
    sync::{
        Mutex,
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
};

/// The handles of a surface's renderer begin at a multiple of the second number after the first, and
/// those of the tiles of every surface at the third. The host takes a tile's as a number above zero.
const FIRST: u32 = 16;
const RANGE: u32 = 1 << 20;
const TILES: u32 = 1 << 30;
/// Those of the pipelines that all of them draw with.
const KIT: u32 = 1;
/// Those of the copier, in place of a surface past all that a view can have.
const COPIES: u32 = TILES - RANGE;
/// How many frames are kept for their memory, and at most how many bytes they have in all. One that
/// writes large pictures has more.
const FRAMES: usize = 3;
const KEPT: usize = 1 << 20;
/// How many buffers a window that shows whole frames has at most. The window system can have a frame
/// for two refreshes of a fast screen before it shows it: one buffer is on the screen, two are to come,
/// and the GPU draws the fourth.
const BUFFERS: usize = 4;
/// The use of those, as the next frame copies from one.
const COPIED: TextureUsage =
    TextureUsage(TextureUsage::RENDER_ATTACHMENT.0 | TextureUsage::TEXTURE_BINDING.0);
/// How many textures a surface keeps to draw other tiles into, as many as a fast scroll needs.
const IDLE: usize = 4;
/// After how many refreshes the window system has shown a frame, and no longer reads its textures. A
/// window has at most four buffers, so one is free by then that a later frame has replaced.
const READ: u64 = 6;
/// The compiled shaders.
pub const MANIFEST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/page.shader"));

unsafe extern "C" {
    // It takes any numbers. The last is how much later than others this thread runs.
    safe fn setpriority(which: c_int, who: u32, nice: c_int) -> c_int;
    fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
}

/// One of the system's properties, or nothing.
fn property(name: &str) -> String {
    // `PROP_VALUE_MAX`, with the zero at the end.
    let mut value = [0u8; 92];
    let name = CString::new(name).unwrap_or_default();
    // SAFETY: The name ends with a zero, and the system writes no more than that many bytes.
    unsafe { __system_property_get(name.as_ptr(), value.as_mut_ptr().cast()) };
    let value = CStr::from_bytes_until_nul(&value).unwrap_or_default();
    value.to_string_lossy().into_owned()
}

/// Gives this thread the priority of `Process.THREAD_PRIORITY_URGENT_DISPLAY`, as the main thread can wait
/// for it.
pub fn hurry() {
    setpriority(0, 0, -8);
}

/// What the thread that has the GPU is asked for.
enum Work {
    Draw {
        number: u64,
        frame: Frame,
        /// The size of each texture that the frame creates in memory that the host shows.
        new: Vec<(u32, [u32; 2])>,
        /// For a frame that the window shows.
        shows: Option<Showing>,
    },
    /// The window that whole frames show in from now on.
    Window(Option<Screen>),
    /// Keep the shaders that were compiled for the next launch.
    Save,
    /// Buffers of the window that neither it nor a frame shows any longer.
    Free(Vec<u32>),
    /// The window shows no whole frame until the next one.
    End,
}

/// The shaders that this device has compiled, in the driver's form (LLP 1187 D3).
struct Cache {
    file: PathBuf,
    bytes: Vec<u8>,
    /// How many pipelines there were when they were last looked at.
    created: u64,
}

impl Cache {
    fn read(file: PathBuf) -> Self {
        let bytes = File::open(&file).ok();
        let bytes = bytes.and_then(|file| read_saved_pipeline_cache(&file).ok());
        Self {
            file,
            bytes: bytes.unwrap_or_default(),
            created: 0,
        }
    }

    /// Writes them if there are others than the file has. A launch without the file compiles them again.
    fn save(&mut self, device: &VulkanDevice) {
        let created = device.pipeline_cache().created;
        if mem::replace(&mut self.created, created) == created {
            return;
        }
        let Ok(bytes) = device.save_pipeline_cache() else {
            return;
        };
        if bytes != self.bytes {
            // Whoever reads the file finds all of it.
            let part = self.file.with_extension("part");
            let written = fs::write(&part, &bytes).and_then(|()| fs::rename(&part, &self.file));
            match written {
                Ok(()) => self.bytes = bytes,
                Err(why) => log(&format!("The compiled shaders are not kept: {why}")),
            }
        }
    }
}

/// The buffer of the window that a frame draws, the frame that it had before, and when the window shows
/// it.
struct Showing {
    texture: u32,
    after: Option<u64>,
    due: Due,
}

/// The window's buffers: their size, and the texture of each with the last frame that it showed, the
/// oldest first.
struct Ring {
    sides: [u32; 2],
    buffers: VecDeque<(u32, u64)>,
}

/// What that thread tells.
enum Told {
    /// It gave the device this frame, whose memory can be used again.
    Given(Frame),
    /// The GPU has done the frame of this number, which drew into these.
    Done(u64, Vec<(u32, LayerMemory)>),
}

/// The GPU queue, which is on a thread of its own, and the tiles that it drew. What makes, fills and
/// frees memory takes milliseconds of a refresh, and only what is on the screen now is waited for.
pub struct Gpu {
    work: Sender<Work>,
    told: Receiver<Told>,
    /// The numbers of the last frame given, and of the last that the GPU has done.
    given: u64,
    done: u64,
    /// Frames that were given, for their memory.
    frames: Vec<Frame>,
    shader: ShaderKey,
    copier: Copier,
    surfaces: u32,
    next: u32,
    /// The memory of each texture that the GPU has drawn into.
    pub drawn: QuickMap<u32, LayerMemory>,
    /// Which frames the window that shows whole frames has shown, and how many it was given.
    window: Option<(Shown, u64)>,
    ring: Option<Ring>,
    /// The textures that are gone since the host last asked what is shown.
    gone: Vec<i32>,
}

/// Waits until the GPU has done every frame, and says so.
fn finish(device: &mut VulkanDevice, flying: &mut Vec<Told>, tell: &Sender<Told>) {
    device.finish();
    flying.drain(..).for_each(|done| {
        let _ = tell.send(done);
    });
}

/// Gives the device each frame that is asked for, and tells when the GPU has done it, until the view
/// that asks is gone.
fn draw(device: &mut VulkanDevice, works: &Receiver<Work>, tell: &Sender<Told>, kept: &mut Cache) {
    let mut submissions = Submissions::default();
    // Frames that the GPU has not done, with what they draw into.
    let mut flying = vec![];
    let mut screen: Option<Screen> = None;
    let mut buffers: QuickMap<u32, LayerMemory> = QuickMap::default();
    loop {
        let work = match flying.is_empty() {
            true => works.recv().map_err(|_| TryRecvError::Disconnected),
            false => works.try_recv(),
        };
        match work {
            Ok(Work::Window(window)) => (screen, buffers) = (window, QuickMap::default()),
            Ok(Work::Save) => kept.save(device),
            Ok(Work::Free(gone)) => buffers.retain(|at, _| !gone.contains(at)),
            Ok(Work::End) => {
                if let Some(screen) = &mut screen {
                    screen.end();
                }
            }
            Ok(Work::Draw {
                number,
                frame,
                new,
                shows,
            }) => {
                let after = shows.as_ref().and_then(|it| it.after);
                if let (Some(after), Some(screen)) = (after, &screen) {
                    screen.wait(after);
                }
                let mut drawn = vec![];
                for (at, size) in new {
                    match device.layer_memory(size, shows.is_some()) {
                        Ok(memory) => {
                            device.draw_into(Handle::new(at, 1), &memory);
                            drawn.push((at, memory));
                        }
                        Err(why) => log(&why),
                    }
                }
                submissions.submit(device, &frame);
                if shows.is_some() {
                    buffers.extend(drawn.drain(..));
                }
                flying.push(Told::Done(number, drawn));
                if let (Some(shows), Some(screen)) = (shows, &mut screen) {
                    finish(device, &mut flying, tell);
                    if let Some(memory) = buffers.get(&shows.texture) {
                        screen.show(memory, shows.due);
                    }
                }
                if frame.bytes.capacity() > 0 {
                    let _ = tell.send(Told::Given(frame));
                }
            }
            Err(TryRecvError::Empty) => finish(device, &mut flying, tell),
            Err(TryRecvError::Disconnected) => return,
        }
        for reply in device.poll() {
            if !matches!(
                reply.body,
                ReplyBody::Committed | ReplyBody::PassTime { .. } | ReplyBody::PipelineReady(_)
            ) {
                log(&format!(
                    "The uniform renderer's GPU failed: {:?}",
                    reply.body
                ));
            }
        }
    }
}

/// What a refresh shows a surface as.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub scheme: Scheme,
    pub scale: f32,
    /// How far, in CSS pixels, what it shows is moved from where the scene has it.
    pub by: [f32; 2],
    /// The colour of the box that it is for, as 0xRRGGBBAA, if the host gives one.
    pub fill: Option<u32>,
    /// Whether it has the text fields in scrollers. The host draws them over tiles itself.
    pub fields: bool,
}

pub struct Surface {
    pub tiles: Tiles,
    /// Whether the scene changed since `read`, and how the page of it was lowered. None when that
    /// has changed since.
    pub changed: bool,
    pub read: Option<Read>,
    pub lowered: Option<Look>,
    /// The left, top, right and bottom of all that it shows.
    pub extent: [i32; 4],
    /// The pictures that it waits for.
    pub asked: QuickSet<RasterKey>,
    /// The plans whose frames the GPU has not done, the oldest first, each with the frame's number.
    flying: VecDeque<(u64, u64)>,
    layers: Vec<Layer>,
    /// Textures that nothing shows, the oldest last, each with its size and the refresh that left it.
    idle: VecDeque<(u32, [u32; 2], u64)>,
    refreshes: u64,
    /// The boxes in it that surfaces of their own show.
    pub parts: Vec<Place>,
}

/// A device that its thread is opening. The answer is why it cannot, or none.
struct Opening {
    gpu: Gpu,
    answer: Receiver<Option<String>>,
}

/// The one that [`Gpu::prepare`] has begun, for the next view.
static PREPARED: Mutex<Option<Opening>> = Mutex::new(None);

impl Gpu {
    /// Begins to open the device while the app starts. The next [`Self::open`] waits for what is left.
    pub fn prepare(cache: PathBuf) {
        let mut prepared = PREPARED.lock().unwrap();
        if prepared.is_none() {
            // What fails here fails in `open` too, which says why.
            *prepared = Self::begin(cache).ok();
        }
    }

    /// Opens the device with the shaders that an earlier launch compiled and kept in `cache`, a file that
    /// only this app can write.
    pub fn open(cache: PathBuf) -> Result<Self, String> {
        let prepared = PREPARED.lock().unwrap().take();
        let Opening { gpu, answer } = prepared.map_or_else(|| Self::begin(cache), Ok)?;
        let failed = answer.recv().map_err(|why| why.to_string())?;
        failed.map_or(Ok(gpu), Err)
    }

    fn begin(cache: PathBuf) -> Result<Opening, String> {
        if let Some(why) = refused_device(property) {
            return Err(why);
        }
        let shaders = exact_gpu_manifest::decode_vulkan_manifest(MANIFEST)?;
        let key = |entry: &str| {
            let has = |at: &usize| {
                let mut entries = shaders[*at].reflection.entries.iter();
                entries.any(|it| it.name == entry)
            };
            (0..shaders.len())
                .find(has)
                .map(|at| shaders[at].reflection.key)
        };
        let page = key("fs_main").ok_or("the build has no shader for a page")?;
        let copy = key("fs_moved").ok_or("the build has no shader for a copy")?;
        let ((work, works), (tell, told)) = (channel(), channel());
        let (opened, answer) = channel();
        let thread = std::thread::Builder::new().name("uniform GPU".into());
        let started = thread.spawn(move || {
            hurry();
            // A frame that the window system draws late is seen, and a tile ahead of a scroll is not.
            let mut kept = Cache::read(cache);
            // SAFETY: The host names a file in the app's own directory for compiled code, and only
            // `Cache::save` writes it.
            let device = unsafe {
                VulkanDevice::with_trusted_pipeline_cache(Capabilities::BASE_INSTANCE, &kept.bytes)
            };
            let device = device.and_then(|device| {
                let it = device.properties();
                let driver = Driver {
                    vendor: it.vendor_id,
                    device: it.device_id,
                    api: it.api_version,
                    version: it.driver_version,
                    name: &device.name(),
                };
                refused_driver(&driver).map_or(Ok(device), Err)
            });
            let mut device =
                device.and_then(|mut device| device.register_manifest(MANIFEST).map(|()| device));
            let _ = opened.send(device.as_ref().err().cloned());
            if let Ok(device) = &mut device {
                draw(device, &works, &tell, &mut kept);
            }
        });
        started.map_err(|why| why.to_string())?;
        let mut gpu = Self {
            work,
            told,
            given: 0,
            done: 0,
            frames: vec![],
            shader: page,
            copier: Copier::new(copy, Format::Rgba8Unorm, COPIES),
            surfaces: 0,
            next: TILES,
            drawn: QuickMap::default(),
            window: None,
            ring: None,
            gone: vec![],
        };
        // Compiled now, as the first frame of the page is to come.
        let mut frame = ends([].into_iter());
        Renderer::make(&mut frame, page, Format::Rgba8Unorm, KIT, false);
        gpu.copier.create(&mut frame);
        gpu.give(frame, vec![]);
        Ok(Opening { gpu, answer })
    }

    /// Gives the thread a frame, and gives its number.
    fn give(&mut self, frame: Frame, new: Vec<(u32, [u32; 2])>) -> u64 {
        self.send(frame, new, None);
        self.given
    }

    fn send(&mut self, frame: Frame, new: Vec<(u32, [u32; 2])>, shows: Option<Showing>) {
        self.given += 1;
        let number = self.given;
        // The thread runs as long as this holds the other ends of its channels.
        let _ = self.work.send(Work::Draw {
            number,
            frame,
            new,
            shows,
        });
    }

    /// Takes the window that whole frames show in, or none when that is gone.
    pub fn window(&mut self, screen: Option<Screen>) {
        self.end_ring();
        self.window = screen.as_ref().map(|screen| (screen.shown(), 0));
        let _ = self.work.send(Work::Window(screen));
    }

    pub fn has_window(&self) -> bool {
        self.window.is_some()
    }

    /// Whether the window system shows the last whole frame that it was given.
    pub fn is_shown(&self) -> bool {
        let given = self.window.as_ref().filter(|(_, given)| *given > 0);
        self.ring.is_some() && given.is_some_and(|(shown, given)| shown.is_past(given - 1))
    }

    /// Whether the thread has two frames that it has not done, so that one more would only wait.
    pub fn is_behind(&mut self) -> bool {
        self.done() + 2 < self.given
    }

    /// Lets a surface draw in the memory of a frame that was given, if there is one.
    pub fn reuse(&mut self, surface: &mut Surface) {
        self.done();
        if let Some(frame) = self.frames.pop() {
            surface.tiles.reuse(frame);
        }
    }

    /// Draws a frame in the window's next buffer and shows it as [`Screen::show`] does. The window system
    /// has a frame that is due at once when this returns.
    pub fn show(&mut self, whole: Whole, size: Size, due: Due) {
        let sides = [size.width, size.height];
        if self.ring.as_ref().is_none_or(|ring| ring.sides != sides) {
            self.end_ring();
            self.ring = Some(Ring {
                sides,
                buffers: VecDeque::new(),
            });
        }
        let (Some(ring), Some((shown, number))) = (&mut self.ring, &mut self.window) else {
            return;
        };
        let full = ring.buffers.len() == BUFFERS;
        let free = |(_, frame): &mut (u32, u64)| full || shown.is_past(*frame);
        let used = ring.buffers.pop_front_if(free);
        let mut new = vec![];
        let texture = used.map_or_else(
            || {
                new.push((self.next, sides));
                self.next += 1;
                self.next - 1
            },
            |(texture, _)| texture,
        );
        *number += 1;
        ring.buffers.push_back((texture, *number));
        let mut frame = whole.finish(Handle::new(texture, 1), &mut self.copier);
        frame.commands.splice(0..0, made(&new, COPIED));
        for (at, _) in &new {
            self.copier.bind(&mut frame, *at);
        }
        let after = used.map(|(_, frame)| frame);
        self.send(
            frame,
            new,
            Some(Showing {
                texture,
                after,
                due,
            }),
        );
        if due.from == 0 {
            self.finish();
        }
    }

    /// Has the thread keep the shaders that it compiled since the last time, and lets go of what only the
    /// next frames could use.
    pub fn calm(&mut self) {
        self.frames.clear();
        let mut frame = ends([].into_iter());
        self.copier.let_go(&mut frame);
        if !frame.commands.is_empty() {
            self.give(frame, vec![]);
        }
        let _ = self.work.send(Work::Save);
    }

    /// The texture that has the last whole frame, if that is of this size.
    pub fn last(&self, size: Size) -> Option<u32> {
        let sides = [size.width, size.height];
        let ring = self.ring.as_ref().filter(|ring| ring.sides == sides)?;
        ring.buffers.back().map(|(texture, _)| *texture)
    }

    /// Lets go of the window's buffers but for the one that it shows, until the next whole frame.
    pub fn rest_ring(&mut self) {
        let Some(ring) = &mut self.ring else { return };
        let others = ring.buffers.len().saturating_sub(1);
        let gone = ring.buffers.drain(..others);
        let gone = gone.map(|(texture, _)| texture).collect();
        self.free_ring(gone);
    }

    /// Lets go of the window's buffers and shows nothing in it, until the next whole frame.
    pub fn end_ring(&mut self) {
        if let Some(ring) = self.ring.take() {
            let textures = ring.buffers.into_iter().map(|(texture, _)| texture);
            self.free_ring(textures.collect());
            let _ = self.work.send(Work::End);
        }
    }

    fn free_ring(&mut self, gone: Vec<u32>) {
        if !gone.is_empty() {
            let mut frame = ends(gone.iter().copied());
            let groups = gone.iter().map(|at| Handle::new(*at, 1));
            let groups = groups.map(|at| Command::Destroy(Kind::BindGroup, at));
            frame.commands.splice(0..0, groups);
            self.give(frame, vec![]);
            let _ = self.work.send(Work::Free(gone));
        }
    }

    fn hear(&mut self, told: Told) {
        match told {
            Told::Given(frame) => {
                let kept = self.frames.iter().chain([&frame]);
                let bytes: usize = kept.map(|frame| frame.bytes.capacity()).sum();
                if self.frames.len() < FRAMES && bytes <= KEPT {
                    self.frames.push(frame);
                }
            }
            Told::Done(number, memory) => {
                self.done = number;
                self.drawn.extend(memory);
            }
        }
    }

    /// Takes what the thread has told, and gives the number of the last frame that the GPU has done.
    fn done(&mut self) -> u64 {
        while let Ok(told) = self.told.try_recv() {
            self.hear(told);
        }
        self.done
    }

    /// Waits until the GPU has done all that was given.
    fn finish(&mut self) {
        while self.done < self.given {
            match self.told.recv() {
                Ok(told) => self.hear(told),
                Err(_) => self.done = self.given,
            }
        }
    }

    pub fn surface(&mut self) -> Surface {
        let first = FIRST + self.surfaces * RANGE;
        self.surfaces += 1;
        Surface {
            tiles: Tiles::new(
                Renderer::new(self.shader, Format::Rgba8Unorm, first)
                    .with(KIT)
                    .on(Capabilities::BASE_INSTANCE),
            ),
            changed: true,
            read: None,
            lowered: None,
            extent: [0; 4],
            asked: QuickSet::default(),
            flying: VecDeque::new(),
            layers: vec![],
            idle: VecDeque::new(),
            refreshes: 0,
            parts: vec![],
        }
    }

    /// Lets go of the textures that a surface keeps to draw others into.
    pub fn rest(&mut self, surface: &mut Surface) {
        let idle = surface.idle.drain(..).map(|(at, ..)| Handle::new(at, 1));
        let views: Vec<_> = idle.collect();
        self.free(&views);
    }

    /// Lets go of the tiles of a surface that whole frames show.
    pub fn drop_tiles(&mut self, surface: &mut Surface) {
        self.rest(surface);
        surface.done(self.done());
        let tiles = surface.tiles.drop_tiles();
        self.free(&tiles);
        surface.layers.clear();
    }

    /// Lets go of the tiles of a surface that nothing shows any longer.
    pub fn clear(&mut self, surface: &mut Surface) {
        self.rest(surface);
        self.free(&surface.tiles.clear());
        (surface.changed, surface.lowered) = (true, None);
    }

    fn free(&mut self, views: &[Handle<TextureView>]) {
        if views.is_empty() {
            return;
        }
        for view in views {
            self.drawn.remove(&view.index);
            self.gone.push(view.index as i32);
        }
        self.give(ends(views.iter().map(|view| view.index)), vec![]);
    }

    /// The textures that are gone since the last call. One that is not among them can be shown again.
    pub fn gone(&mut self) -> Vec<i32> {
        mem::take(&mut self.gone)
    }

    pub fn has_gone(&self) -> bool {
        !self.gone.is_empty()
    }
}

impl Surface {
    /// The GPU has done the frames up to this number.
    fn done(&mut self, frame: u64) {
        while let Some((plan, _)) = self.flying.pop_front_if(|(_, by)| *by <= frame) {
            self.tiles.done(plan);
        }
    }

    /// Plans and draws one refresh. Gives the pictures that it waits for, and whether there is more to
    /// draw though nothing else changes.
    pub fn draw(
        &mut self,
        gpu: &mut Gpu,
        size: Size,
        ground: Option<[u8; 3]>,
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> (Vec<RasterKey>, bool) {
        self.refreshes += 1;
        let mut plan = self.draw_once(gpu, size, ground, &scrolled);
        if plan.urgent {
            // What the first plan drew shows from the second on. Boxes that move are in their new
            // places in this refresh, so what is around them is too.
            gpu.finish();
            plan = self.draw_once(gpu, size, ground, &scrolled);
        }
        (self.layers, self.parts) = (plan.layers, plan.parts);
        uncover(&mut self.layers);
        let more = !self.flying.is_empty() || plan.busy || plan.late;
        (plan.wanted, more)
    }

    /// Plans once, and gives the GPU what that has to draw.
    fn draw_once(
        &mut self,
        gpu: &mut Gpu,
        size: Size,
        ground: Option<[u8; 3]>,
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Plan {
        self.done(gpu.done());
        if let Some(frame) = gpu.frames.pop() {
            self.tiles.reuse(frame);
        }
        let mut new = vec![];
        let (next, gone) = (&mut gpu.next, &mut gpu.gone);
        let (idle, now) = (&mut self.idle, self.refreshes);
        let mut plan = self
            .tiles
            .plan(size, ground, scrolled, &mut |sides: [u32; 2]| {
                let ready = |(_, of, since): &_| *of == sides && since + READ <= now;
                if let Some(at) = idle.iter().rposition(ready) {
                    let (at, ..) = idle.remove(at).expect("an idle texture");
                    // The host's bitmap of it is of what it showed before.
                    gone.push(at as i32);
                    return Handle::new(at, 1);
                }
                new.push((*next, sides));
                *next += 1;
                Handle::new(*next - 1, 1)
            });
        if let Some((number, mut frame)) = plan.frame.take() {
            frame
                .commands
                .splice(0..0, made(&new, TextureUsage::RENDER_ATTACHMENT));
            self.flying.push_back((number, gpu.give(frame, new)));
        }
        let mut old = vec![];
        for view in &plan.free {
            let size = gpu.drawn.get(&view.index).map(LayerMemory::size);
            match size {
                Some(size) => self.idle.push_front((view.index, size, now)),
                None => old.push(*view),
            }
        }
        let extra = self.idle.split_off(self.idle.len().min(IDLE));
        old.extend(extra.into_iter().map(|(at, ..)| Handle::new(at, 1)));
        gpu.free(&old);
        plan
    }

    /// Shows nothing at this refresh, because it is far from the screen.
    pub fn skip(&mut self) {
        (self.layers, self.parts) = (vec![], vec![]);
    }

    /// What it shows, the lowest first, where `corner` gives the left and top of a node's box before
    /// anything is scrolled. The left and top of its own node, as the bits of floats. How many
    /// scrollers are in it, and for each its node, the scroller whose layers show it or 0, its left
    /// and top, and its [cut](cut). How many boxes in it have surfaces of their own, and for each its
    /// node, how far what it is in is moved, and its [cut](cut).
    ///
    /// Then for each layer:
    /// - how many of those boxes it is over;
    /// - the scroller that moves it, or 0, how far its tiles are moved, and its [cut](cut);
    /// - how many tiles it has, and for each its edges, its colour as 0xAARRGGBB or its texture, and 1
    ///   if nothing behind it shows through.
    pub fn shown(&self, node: u32, corner: impl Fn(u32) -> [f32; 2]) -> Vec<i32> {
        let ports = self.tiles.ports();
        let tiles: usize = self.layers.iter().map(|layer| layer.tiles.len()).sum();
        let cuts = ports.len() + self.parts.len() + self.layers.len();
        let mut out = Vec::with_capacity(4 + cuts * 22 + tiles * 6);
        out.extend(corner(node).map(|at| at.to_bits() as i32));
        out.push(ports.len() as i32);
        for port in ports {
            out.extend([port.node as i32, port.mover as i32]);
            let corner = corner(port.node);
            out.extend([0, 1].map(|i| (corner[i] + port.offset[i] as f32).to_bits() as i32));
            cut(&mut out, port.clip, port.round);
        }
        out.push(self.parts.len() as i32);
        for part in &self.parts {
            out.push(part.node as i32);
            out.extend(part.offset);
            cut(&mut out, part.clip, part.round);
        }
        for layer in &self.layers {
            out.extend([layer.over as i32, layer.key.node as i32]);
            out.extend(layer.offset);
            cut(&mut out, layer.clip, layer.round);
            out.push(layer.tiles.len() as i32);
            for tile in &layer.tiles {
                out.extend(tile.edges);
                out.push(match tile.shows {
                    Shows::Colour([red, green, blue]) => {
                        i32::from_be_bytes([255, red, green, blue])
                    }
                    Shows::Drawn(view) => view.index as i32,
                });
                out.push(tile.opaque.into());
            }
        }
        out
    }
}

/// Makes textures of these numbers and sizes.
fn made(new: &[(u32, [u32; 2])], usage: TextureUsage) -> Vec<Command> {
    let made = new.iter().flat_map(|&(at, [width, height])| {
        let texture = Handle::new(at, 1);
        let desc = TextureDesc {
            size: Size { width, height },
            format: Format::Rgba8Unorm,
            usage,
            samples: SampleCount::One,
            layers: 0,
        };
        [
            Command::CreateTexture(texture, desc),
            Command::CreateTextureView(Handle::new(at, 1), texture),
        ]
    });
    made.collect()
}

/// A frame that ends textures of these numbers.
fn ends(numbers: impl Iterator<Item = u32>) -> Frame {
    let commands = numbers.flat_map(|at| {
        [
            Command::Destroy(Kind::TextureView, Handle::new(at, 1)),
            Command::Destroy(Kind::Texture, Handle::new(at, 1)),
        ]
    });
    Frame {
        commands: commands.collect(),
        bytes: vec![],
    }
}

/// The left, top, right and bottom of what shows. Then 1 if a box with round corners cuts it too, with
/// that box's edges and eight radii as the bits of floats, or 0.
fn cut(out: &mut Vec<i32>, clip: [i32; 4], round: Option<Shape>) {
    out.extend(clip);
    out.push(round.is_some().into());
    if let Some(Shape { edges, corners }) = round {
        let radii = (0..4).flat_map(|at| [corners.x[at], corners.y[at]]);
        let floats = edges.into_iter().chain(radii);
        out.extend(floats.map(|float| float.to_bits() as i32));
    }
}
