//! A page as tiles (LLP 1172.023.007 D9): what each scroller moves is drawn once, into textures
//! that the window system then moves, so that a scroll draws only what comes near the screen.
use crate::{
    Apart, Bytes, Corners, Group, Lack, Page, Pictures, QuickMap, QuickSet, RasterKey, Renderer,
    Shape,
    lower::{Placed, UNCLIPPED, placed, placed_in},
    quick::Quick,
    render::{Chunk, Cover, Pass},
};
use exact_gpu_device::{Frame, Handle, Size, TextureView};
use std::{
    hash::{Hash, Hasher},
    ops::Range,
};

/// The most layers that a page is split into. One that needs more is a single layer, and a
/// scroll draws its tiles again.
const LAYERS: usize = 12;
/// How many tiles are kept behind a scroll.
const BEHIND: i32 = 1;
/// Tiles away from what shows are kept too, and those of a page that is gone, the ones shown last:
/// as many screens' worth, or [`Memory::keeps`] where that is more. A scroll or a page back to one
/// draws nothing, and makes none of its pictures again. The system can take their memory.
const LENT: i64 = 12;
/// Where the system cannot, one screen's worth is kept of a page that is gone. Of what is scrolled
/// away only its pictures are kept, as many screens' worth. They take less memory than its tiles, and
/// the GPU draws a tile fast once they are made.
pub(crate) const SPARE: i64 = 4;
/// The shortest side of a tile in device pixels, unless its layer shows less.
const SHORTEST: i32 = 128;
/// How far ahead of a scroll, in parts of the view, pictures are wanted once it has begun.
const WANTED: f32 = 1.;
/// How far from the screen, in parts of it, a picture that comes later is worth lowering the page
/// for. That is before a tile there is drawn.
const LATE: f32 = 2.;
/// How many plans a tile on the screen shows what it did before while a picture is not there.
const PATIENCE: u8 = 12;

/// A part of the page that moves together: what one scroller holds, or what does not scroll
/// between two such parts. A page's layers are in paint order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerKey {
    /// The scroller's node, or 0.
    pub node: u32,
    /// How many layers of that node are below this one.
    pub nth: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub key: LayerKey,
    /// How far, in device pixels, the layer has moved right and down.
    pub offset: [i32; 2],
    /// The left, top, right and bottom of what shows of it, on the screen.
    pub clip: [i32; 4],
    /// How many of [`Page::apart`] it is over. It is under the views of the others.
    pub over: usize,
    /// A box on the screen whose corners cut it too. Those that are round have one radius.
    pub round: Option<Shape>,
    pub tiles: Vec<Tile>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// Its column and row, which it keeps while the layer keeps the size of its tiles.
    pub at: [i32; 2],
    /// Its left, top, right and bottom in the layer.
    pub edges: [i32; 4],
    /// Whether it shows nothing of what is behind it.
    pub opaque: bool,
    pub shows: Shows,
}

/// A scroller as the last plan shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Port {
    pub node: u32,
    /// The scroller whose layers show it, this one or one around it. 0 for those of what does not
    /// scroll.
    pub mover: u32,
    /// How far, in device pixels, the scrollers around it have moved it right and down.
    pub offset: [i32; 2],
    /// The left, top, right and bottom of what shows of it, on the screen.
    pub clip: [i32; 4],
    /// A box on the screen whose corners cut it too.
    pub round: Option<Shape>,
}

/// What a tile shows. A tile drawn again is in another texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Colour([u8; 3]),
    Drawn(Handle<TextureView>),
}

/// A host's textures. A host that never lets the system take their memory can give a function in
/// place of this, which does what [`Self::target`] does.
pub trait Memory {
    /// Whether the system can take the memory of a texture that no layer shows.
    const TAKEN: bool = true;
    /// How many tiles are as long as the view, and how many are drawn ahead of a scroll. Smaller ones
    /// take less memory beyond the view, and a layer has more of them.
    const TILES: i32 = 4;
    const AHEAD: i32 = 2;

    /// For how many pixels of textures that no layer shows there is room, where the system can take them.
    fn keeps(&self) -> i64 {
        0
    }

    /// A texture of a size in device pixels to draw into, of the renderer's format.
    fn target(&mut self, size: [u32; 2]) -> Handle<TextureView>;

    /// No layer of a plan shows this one from now on. The system may take its memory until
    /// [`Self::back`] is called, once the layers of the plan before are no longer read.
    fn aside(&mut self, _: Handle<TextureView>) {}

    /// Keeps the memory of one that is to be shown again. Whether it still has its pixels.
    fn back(&mut self, _: Handle<TextureView>) -> bool {
        true
    }
}

impl<F: FnMut([u32; 2]) -> Handle<TextureView>> Memory for F {
    const TAKEN: bool = false;
    const TILES: i32 = 8;
    const AHEAD: i32 = 3;

    fn target(&mut self, size: [u32; 2]) -> Handle<TextureView> {
        self(size)
    }
}

/// What a host does for one refresh.
#[derive(Debug, Default)]
pub struct Plan {
    /// To be submitted. The host calls [`Tiles::done`] with the number once the GPU has done it.
    pub frame: Option<(u64, Frame)>,
    /// Whether `frame` draws a tile that is on the screen. A host that waits for the GPU plans again
    /// to show it at once.
    pub urgent: bool,
    /// To be shown now, the lowest first, over the page's background.
    pub layers: Vec<Layer>,
    /// Textures whose pixels nothing needs. One may be drawn into again when the window system no
    /// longer reads it.
    pub free: Vec<Handle<TextureView>>,
    /// Pictures that a tile waits for, the nearest first. The host answers each with
    /// [`Tiles::give`], from any thread it likes.
    pub wanted: Vec<RasterKey>,
    /// Whether a tile on the screen has nothing to show yet.
    pub late: bool,
    /// Whether there is more to plan even when nothing is scrolled, shown or given.
    pub busy: bool,
    /// Where the view of each of [`Page::apart`] is.
    pub parts: Vec<Place>,
}

/// Where a part of a page is that a view of its own shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub node: u32,
    /// How far, in device pixels, what it is in has moved right and down.
    pub offset: [i32; 2],
    /// The left, top, right and bottom of what shows of it.
    pub clip: [i32; 4],
    /// A box whose corners cut it too.
    pub round: Option<Shape>,
}

/// What a tile was drawn from and as, and whether every picture was there.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    hash: u64,
    whole: bool,
    opaque: bool,
    edges: [i32; 4],
}

#[derive(Default)]
struct Kept {
    /// The page and places that `wants` was read from, and the hash of what they show here.
    read: u64,
    wants: u64,
    shown: Option<(Look, Shows)>,
    /// What the GPU draws for it now, and the number of that frame.
    drawing: Option<(u64, Look, Handle<TextureView>)>,
    waited: u8,
    /// The numbers of the last plans that it was near in, and that it was held in.
    near: u64,
    held: u64,
}

impl Kept {
    fn latest(&self) -> Option<Look> {
        let drawing = self.drawing.map(|(_, look, _)| look);
        drawing.or(self.shown.map(|(look, _)| look))
    }

    /// How many pixels it holds, if it shows all that it should and nothing is drawn for it.
    fn settled(&self) -> Option<i64> {
        let (look, shows) = self.shown.filter(|(look, _)| look.whole)?;
        self.drawing.is_none().then_some(match shows {
            Shows::Colour(_) => 0,
            Shows::Drawn(_) => pixels(look.edges),
        })
    }
}

fn pixels(edges: [i32; 4]) -> i64 {
    let [left, top, right, bottom] = edges.map(i64::from);
    (right - left) * (bottom - top)
}

/// A tile that was drawn, for whatever place next shows the same.
struct Left {
    look: Look,
    view: Handle<TextureView>,
    /// The number of the last plan that it was near in.
    near: u64,
    /// Whether its place shows something else now. The page of any other is gone.
    changed: bool,
}

/// How many chunks have one box around them, so that a tile passes by those that it does not show.
const BLOCK: usize = 32;

/// A run of the page's instances that move together.
struct Plane {
    key: LayerKey,
    /// The group of the scroller that moves it.
    scroller: Option<usize>,
    over: usize,
    instances: Range<u32>,
    chunks: Range<usize>,
    /// The box around what each [`BLOCK`] of its chunks draws, and that around all.
    blocks: Vec<[f32; 4]>,
    bounds: [f32; 4],
    /// The opaque colour behind all that shows of it.
    behind: Option<[u8; 3]>,
}

/// How a layer has moved.
struct Moved {
    offset: [i32; 2],
    /// On each axis, whether what shows last moved forward in it, and whether it moved at all.
    forward: [bool; 2],
    ever: [bool; 2],
    /// How long its tiles are on each axis that is divided.
    sides: [Option<i32>; 2],
}

/// How far a scroller can move what it holds before a plan has other tiles.
struct Steady {
    node: u32,
    /// Where its content was in the last plan, and on each axis the way that a move goes on.
    offset: [i32; 2],
    forward: [bool; 2],
    /// On each axis, the least and the most that its content has moved right or down.
    from: [i32; 2],
    to: [i32; 2],
}

/// A column or a row of tiles.
struct Strip {
    at: i32,
    edges: [i32; 2],
    away: i32,
    near: bool,
    held: bool,
    /// Whether what shows has moved on from it.
    passed: bool,
}

/// A tile that a plan looks at.
struct Cell {
    plane: usize,
    key: (LayerKey, [i32; 2]),
    edges: [i32; 4],
    /// How far it is from what shows of its layer, in device pixels.
    away: i32,
    /// Whether it is drawn. A tile farther ahead only has its pictures made.
    near: bool,
    /// Whether a layer has it. The system can take the memory of a drawn one that no layer has.
    held: bool,
}

/// Keeps a page as tiles, and draws those that show or soon will.
pub struct Tiles {
    pub(crate) renderer: Renderer,
    size: Size,
    /// Where the left top of the window is in the page, in device pixels.
    corner: [i32; 2],
    background: Option<[u8; 3]>,
    pub(crate) apart: Vec<Apart>,
    lacks: Vec<Lack>,
    planes: Vec<Plane>,
    /// The page's groups within their layers, where a layer's scroller moves and cuts nothing.
    groups: Vec<Group>,
    placed: Vec<Placed>,
    /// Counts the changes to the page and to `placed`.
    read: u64,
    kept: QuickMap<(LayerKey, [i32; 2]), Kept>,
    /// Tiles without a place, by the hash of what they show.
    left: QuickMap<u64, Left>,
    /// The numbers of the textures whose memory the system may take.
    aside: QuickSet<u32>,
    /// How many plans were made.
    plans: u64,
    /// Where the page's groups were in the last plan, and whether it left nothing to do and nothing
    /// has been shown or given since.
    window: Vec<Placed>,
    rests: bool,
    moved: QuickMap<LayerKey, Moved>,
    steady: Vec<Steady>,
    /// The number of the last frame planned, and of the last that the GPU has done.
    planned: u64,
    done: u64,
    /// Textures that the GPU draws into for no tile, with the number of the frame.
    leaving: Vec<(u64, Handle<TextureView>)>,
    free: Vec<Handle<TextureView>>,
}

/// What shows in `within` of a box in a group placed so. Empty when it ends before it starts.
fn shown(edges: [f32; 4], Placed { offset, clip, .. }: Placed, within: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| {
        let edge = edges[i] + offset[i % 2];
        match i {
            0 | 1 => edge.max(clip[i]).max(within[i]),
            _ => edge.min(clip[i]).min(within[i]),
        }
    })
}

fn is_empty([left, top, right, bottom]: [f32; 4]) -> bool {
    left >= right || top >= bottom
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| match i {
        0 | 1 => a[i].min(b[i]),
        _ => a[i].max(b[i]),
    })
}

fn floats(edges: [i32; 4]) -> [f32; 4] {
    edges.map(|edge| edge as f32)
}

impl Tiles {
    pub fn new(renderer: Renderer) -> Self {
        Self {
            renderer,
            size: Size {
                width: 0,
                height: 0,
            },
            corner: [0; 2],
            background: None,
            apart: vec![],
            lacks: vec![],
            planes: vec![],
            groups: vec![],
            placed: vec![],
            read: 0,
            kept: QuickMap::default(),
            left: QuickMap::default(),
            aside: QuickSet::default(),
            plans: 0,
            window: vec![],
            rests: false,
            moved: QuickMap::default(),
            steady: vec![],
            planned: 0,
            done: 0,
            leaving: vec![],
            free: vec![],
        }
    }

    /// Shows `page` from the next plan on. A tile that it does not change is not drawn again.
    /// Fails as [`Renderer::show`] does.
    pub fn show(&mut self, page: &Page) -> Result<(), String> {
        self.placed.clear();
        self.rests = false;
        self.apart.clone_from(&page.apart);
        self.lacks.clone_from(&page.lacks);
        self.renderer.show(page)
    }

    /// Whether `pictures` has one now that the page was lowered without, near the screen. The host
    /// then lowers it again. A page can have hundreds, and each comes by itself.
    pub fn lacks(
        &self,
        size: Size,
        at: [i32; 2],
        pictures: &Pictures,
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> bool {
        let is_here = |lack: &&Lack| pictures.size(&lack.source).is_some();
        let mut here = self.lacks.iter().filter(is_here).peekable();
        if here.peek().is_none() {
            return false;
        }
        let page = Placed {
            offset: at.map(|by| by as f32),
            clip: UNCLIPPED,
            edges: UNCLIPPED,
            round: 0,
            next: 0,
        };
        let placed = placed_in(&self.renderer.groups, page, scrolled);
        let screen = [size.width as f32, size.height as f32];
        here.any(|lack| placed[lack.group].away(lack.edges, screen) <= LATE)
    }

    /// The pixels of a picture, as [`RasterKey::resample`] makes them.
    pub fn give(&mut self, key: RasterKey, pixels: Bytes) {
        self.rests = false;
        self.renderer.give(key, pixels);
    }

    /// Whether it has a picture.
    pub fn has(&self, key: &RasterKey) -> bool {
        self.renderer.has(key)
    }

    /// Takes a picture in memory of the host's, as [`Renderer::lend`] does.
    pub fn lend(&mut self, key: RasterKey, opaque: bool) -> Option<u32> {
        self.rests = false;
        self.renderer.lend(key, opaque)
    }

    /// The textures in the host's memory that ended, as [`Renderer::returned`] gives them.
    pub fn returned(&mut self) -> Vec<u32> {
        self.renderer.returned()
    }

    /// Writes a part of the pictures that were given, as [`Renderer::feed`] does.
    pub fn feed(&mut self) -> Option<Frame> {
        self.renderer.feed()
    }

    /// Lets go of every tile until a page is shown again, and gives their textures.
    pub fn clear(&mut self) -> Vec<Handle<TextureView>> {
        self.apart = vec![];
        self.drop_tiles()
    }

    /// The boxes in the page that have pages of their own.
    pub fn apart(&self) -> impl Iterator<Item = u32> {
        self.apart.iter().map(|part| part.node)
    }

    /// Lets go of every tile until the next plan, and gives their textures.
    pub fn drop_tiles(&mut self) -> Vec<Handle<TextureView>> {
        self.planes = vec![];
        self.placed.clear();
        self.rests = false;
        for (_, kept) in self.kept.drain() {
            if let Some((_, Shows::Drawn(view))) = kept.shown {
                self.free.push(view);
            }
            let drawing = kept.drawing.map(|(frame, _, view)| (frame, view));
            self.leaving.extend(drawing);
        }
        self.free
            .extend(self.left.drain().map(|(_, left)| left.view));
        self.settle();
        self.freed()
    }

    /// Lets the system take the memory of every tile, while none is on a screen. The next plan keeps
    /// those that still have their pixels, and draws the others again.
    pub fn hide<M: Memory>(&mut self, memory: &mut M) {
        let shown = self.kept.values().filter_map(|kept| kept.shown.as_ref());
        for (_, shows) in shown {
            if let Shows::Drawn(view) = shows
                && self.aside.insert(view.index)
            {
                memory.aside(*view);
            }
        }
        self.rests = false;
    }

    /// Gives the textures whose pixels nothing needs any longer.
    fn freed(&mut self) -> Vec<Handle<TextureView>> {
        for view in &self.free {
            self.aside.remove(&view.index);
        }
        std::mem::take(&mut self.free)
    }

    /// Lets go of the pictures that are in every tile that shows them, by a frame that the host submits
    /// if it has commands. Only a scroll back would draw them again. After [`Self::clear`] that is all.
    pub fn forget(&mut self) -> Frame {
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        if self.rests || self.kept.is_empty() {
            self.renderer.forget(&mut frame, &QuickSet::default(), 0);
        }
        frame
    }

    /// Takes back a plan's frame that was submitted, as [`Renderer::reuse`] does.
    pub fn reuse(&mut self, frame: Frame) {
        self.renderer.reuse(frame);
    }

    /// Lets go of the memory kept for the next frame, as [`Renderer::trim`] does.
    pub fn trim(&mut self) {
        self.renderer.trim();
    }

    /// Says that the GPU has done the frame of this number, and those before it.
    pub fn done(&mut self, frame: u64) {
        self.done = self.done.max(frame);
    }

    /// What to draw and show for this refresh, over `background` or over what is behind the page.
    /// `scrolled` gives how far, in device pixels, a node's content has moved right and down.
    pub fn plan<M: Memory>(
        &mut self,
        size: Size,
        background: Option<[u8; 3]>,
        scrolled: impl Fn(u32) -> [i32; 2],
        memory: &mut M,
    ) -> Plan {
        let mut frame = self.renderer.memory();
        let (mut plan, number) = self.plan_in(&mut frame, size, background, scrolled, memory);
        match number {
            Some(number) => plan.frame = Some((number, frame)),
            None => self.reuse(frame),
        }
        plan
    }

    /// The same, but adds what is to be submitted to a frame that others add to as well. Gives the
    /// number for [`Self::done`] if it added something.
    pub fn plan_in<M: Memory>(
        &mut self,
        frame: &mut Frame,
        size: Size,
        background: Option<[u8; 3]>,
        scrolled: impl Fn(u32) -> [i32; 2],
        memory: &mut M,
    ) -> (Plan, Option<u64>) {
        self.settle();
        let window = placed(&self.renderer.groups, &scrolled);
        self.split(size, background, &window, &scrolled);
        let mut cells = vec![];
        self.steady.clear();
        let mut layers: Vec<Layer> = (0..self.planes.len())
            .map(|plane| self.look::<M>(plane, &window, &mut cells))
            .collect();
        cells.sort_by_key(|cell| cell.away);
        self.evict(&cells, memory);

        let mut plan = Plan::default();
        let mut passes = vec![];
        let mut needs = QuickSet::default();
        let spare = if M::TAKEN { 0 } else { SPARE * self.pixels() };
        let complete = self.renderer.has_all(spare);
        for cell in &cells {
            if complete && !cell.near {
                continue;
            }
            if cell.near {
                self.read(cell);
            }
            let kept = self.kept.get(&cell.key);
            let latest = kept.and_then(Kept::latest);
            let wants = kept.map_or(0, |kept| kept.wants);
            let same = latest.is_some_and(|look| look.hash == wants);
            if same && latest.is_some_and(|look| look.whole) || self.take(cell.key, wants, memory) {
                continue;
            }
            let pictures = self.pictures(cell);
            let missing = pictures.iter().any(|key| !self.renderer.has(key));
            // One that is farther ahead was not read.
            if missing
                && !cell.near
                && !self.left.is_empty()
                && self.left.contains_key(&self.hash(cell))
            {
                continue;
            }
            let kept = self.kept.get(&cell.key);
            let shows = cell.away == 0;
            let waits = kept.is_none_or(|kept| {
                // A tile is drawn into one texture at a time, and without a picture only when it
                // has nothing better to show. One that does not show yet is work enough.
                let patient = kept.shown.is_some() && kept.waited < PATIENCE;
                kept.drawing.is_some()
                    || missing && (same || !shows || patient)
                    || !shows && !passes.is_empty()
            });
            if waits || missing {
                for picture in pictures {
                    if needs.insert(picture) && !self.renderer.has(&picture) {
                        plan.wanted.push(picture);
                    }
                }
            }
            let Some(kept) = self.kept.get_mut(&cell.key) else {
                continue;
            };
            if waits {
                kept.waited = kept.waited.saturating_add(1);
                plan.busy |= !missing || shows && !same;
                continue;
            }
            kept.waited = 0;
            let (sides, within, pass) = self.compose(cell);
            let look = Look {
                hash: wants,
                whole: !missing,
                opaque: pass.clear[3] == 255,
                edges: cell.edges,
            };
            let kept = self.kept.get_mut(&cell.key).expect("a tile that is kept");
            if pass.draws.is_empty() && look.opaque {
                let [red, green, blue, _] = pass.clear;
                let before = kept
                    .shown
                    .replace((look, Shows::Colour([red, green, blue])));
                self.leave(before, self.plans, true);
                continue;
            }
            let view = memory.target(sides);
            plan.urgent |= shows;
            kept.drawing = Some((self.planned + 1, look, view));
            passes.push((view, sides, within, pass));
        }

        let before = frame.commands.len();
        if !passes.is_empty() {
            self.renderer.prepare(frame);
            self.renderer.upload(frame);
            self.renderer.encode_all(frame, passes);
        }
        // A picture is in the tiles that show it from here on.
        self.renderer.forget(frame, &needs, spare);
        let number = (frame.commands.len() > before).then(|| {
            self.planned += 1;
            self.planned
        });

        for cell in cells.iter().filter(|cell| cell.near) {
            let kept = &self.kept[&cell.key];
            plan.busy |= kept.drawing.is_some();
            if !cell.held {
                continue;
            }
            match kept.shown {
                Some((look, shows)) => layers[cell.plane].tiles.push(Tile {
                    at: cell.key.1,
                    edges: look.edges,
                    opaque: look.opaque,
                    shows,
                }),
                None => plan.late |= cell.away == 0,
            }
        }
        plan.layers = layers;
        plan.parts = self.parts(&window, self.screen());
        plan.free = self.freed();
        self.window = window;
        self.rests = number.is_none()
            && plan.wanted.is_empty()
            && !(plan.busy || plan.late)
            && self.leaving.is_empty();
        (plan, number)
    }

    /// Whether a plan would be the last one again, and that one left nothing to do.
    pub fn rests(
        &self,
        size: Size,
        background: Option<[u8; 3]>,
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> bool {
        self.rests
            && (self.size, self.background) == (size, background)
            && placed(&self.renderer.groups, scrolled) == self.window
    }

    /// Whether the page has a scroller of this node.
    pub fn scrolls(&self, node: u32) -> bool {
        let mut groups = self.renderer.groups.iter();
        groups.any(|group| group.scrolls && group.node == node)
    }

    /// Whether the last plan left nothing to do, and the next would be the same but for the offset of
    /// the layers that this node moves, when it has moved them so far. A host whose view moves them
    /// does not plan again then.
    pub fn holds(&self, node: u32, offset: [i32; 2]) -> bool {
        let mut layers = self.steady.iter().filter(|it| it.node == node).peekable();
        self.rests
            && layers.peek().is_some()
            && layers.all(|it| {
                (0..2).all(|axis| {
                    let (to, last) = (offset[axis], it.offset[axis]);
                    to == last
                        || (it.from[axis]..=it.to[axis]).contains(&to)
                            && (to < last) == it.forward[axis]
                })
            })
    }

    /// The edges of all that the page shows when nothing in it is scrolled.
    pub fn extent(&self) -> [i32; 4] {
        let placed = placed(&self.renderer.groups, |_| [0; 2]);
        let chunks = self.renderer.chunks.iter();
        let shown = chunks.map(|chunk| shown(chunk.bounds, placed[chunk.group], UNCLIPPED));
        let union = shown.filter(|edges| !is_empty(*edges)).reduce(union);
        let [left, top, right, bottom] = union.unwrap_or_default();
        [left.floor(), top.floor(), right.ceil(), bottom.ceil()].map(|edge| edge as i32)
    }

    /// Moves the window over the page from the next plan on, so that its left top is at `corner`, in
    /// device pixels. [`Layer::clip`] and [`Place::clip`] are in the page's pixels too.
    pub fn look_at(&mut self, corner: [i32; 2]) {
        if self.corner != corner {
            self.corner = corner;
            self.placed.clear();
            self.rests = false;
        }
    }

    fn pixels(&self) -> i64 {
        i64::from(self.size.width) * i64::from(self.size.height)
    }

    /// The edges of the window in the page.
    fn screen(&self) -> [i32; 4] {
        let [left, top] = self.corner;
        let [right, bottom] = [self.size.width, self.size.height].map(|side| side as i32);
        [left, top, left + right, top + bottom]
    }

    /// The page's scrollers, each after those around it. None before a plan has shown the page.
    pub fn ports(&self) -> Vec<Port> {
        if self.placed.is_empty() {
            return vec![];
        }
        let groups = self.renderer.groups.iter().enumerate();
        let scrollers = groups.filter(|(_, group)| group.scrolls);
        let port = |(at, _)| self.port_of(at, &self.window, self.screen());
        scrollers.map(port).collect()
    }

    pub(crate) fn port_of(&self, at: usize, window: &[Placed], screen: [i32; 4]) -> Port {
        let groups = &self.renderer.groups;
        let mover = scroller(groups, window, at)
            .filter(|at| self.planes.iter().any(|plane| plane.scroller == Some(*at)));
        Port {
            node: groups[at].node,
            mover: mover.map_or(0, |at| groups[at].node),
            offset: window[groups[at].within].offset.map(|by| by as i32),
            clip: shown(UNCLIPPED, window[at], floats(screen)).map(|edge| edge as i32),
            round: self.round(window, at),
        }
    }

    pub(crate) fn parts(&self, window: &[Placed], screen: [i32; 4]) -> Vec<Place> {
        let screen = floats(screen);
        let place = |part: &Apart| Place {
            node: part.node,
            offset: window[part.group].offset.map(|by| by as i32),
            clip: shown(UNCLIPPED, window[part.group], screen).map(|edge| edge as i32),
            round: self.round(window, part.group),
        };
        self.apart.iter().map(place).collect()
    }

    /// The nearest box around a group whose corners cut it.
    fn round(&self, window: &[Placed], group: usize) -> Option<Shape> {
        let at = window[group].round;
        (at != 0).then(|| Shape {
            edges: window[at].edges,
            corners: self.renderer.groups[at].corners,
        })
    }

    /// Shows a tile that was drawn before in this place, if it shows what the place wants.
    fn take(&mut self, key: (LayerKey, [i32; 2]), wants: u64, memory: &mut impl Memory) -> bool {
        let Some(kept) = self.kept.get_mut(&key) else {
            return false;
        };
        let Some(Left { look, view, .. }) = self.left.remove(&wants) else {
            return false;
        };
        if self.aside.remove(&view.index) && !memory.back(view) {
            self.free.push(view);
            return false;
        }
        let before = kept.shown.replace((look, Shows::Drawn(view)));
        let drawing = kept.drawing.take();
        self.leaving
            .extend(drawing.map(|(frame, _, view)| (frame, view)));
        self.leave(before, self.plans, true);
        true
    }

    /// Keeps what a place showed, if it was drawn whole.
    fn leave(&mut self, shown: Option<(Look, Shows)>, near: u64, changed: bool) {
        let Some((look, Shows::Drawn(view))) = shown else {
            return;
        };
        let left = Left {
            look,
            view,
            near,
            changed,
        };
        let gone = match look.whole {
            true => self.left.insert(look.hash, left),
            false => Some(left),
        };
        self.free.extend(gone.map(|left| left.view));
    }

    /// Takes in what the GPU has done.
    fn settle(&mut self) {
        let mut before = vec![];
        for kept in self.kept.values_mut() {
            if let Some((_, look, view)) = kept.drawing.take_if(|(frame, ..)| *frame <= self.done) {
                before.push(kept.shown.replace((look, Shows::Drawn(view))));
            }
        }
        for shown in before {
            self.leave(shown, self.plans, true);
        }
        self.leaving.retain(|(frame, view)| {
            let done = *frame <= self.done;
            if done {
                self.free.push(*view);
            }
            !done
        });
    }

    /// Splits a new page into its planes, and places what is in them.
    fn split(
        &mut self,
        size: Size,
        background: Option<[u8; 3]>,
        window: &[Placed],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) {
        let new = self.placed.is_empty() || self.size != size || self.background != background;
        if new {
            (self.size, self.background) = (size, background);
            self.planes = planes(&self.renderer, window);
            self.groups.clone_from(&self.renderer.groups);
            for group in self.planes.iter().filter_map(|plane| plane.scroller) {
                self.groups[group].clip = UNCLIPPED;
                self.groups[group].corners = Corners::default();
                self.groups[group].within = 0;
            }
        }
        let still: QuickSet<u32> = self
            .planes
            .iter()
            .filter_map(|plane| Some(self.groups[plane.scroller?].node))
            .collect();
        let within = placed(&self.groups, |node| match still.contains(&node) {
            true => [0, 0],
            false => scrolled(node),
        });
        if new || within != self.placed {
            self.placed = within;
            self.read += 1;
            for index in 0..self.planes.len() {
                let behind = self.behind(index, window);
                let plane = &mut self.planes[index];
                plane.behind = behind;
                let around = |boxes: &mut dyn Iterator<Item = [f32; 4]>| {
                    let boxes = boxes.filter(|bounds| !is_empty(*bounds));
                    boxes.reduce(union).unwrap_or_default()
                };
                let chunks = &self.renderer.chunks[plane.chunks.clone()];
                let shown =
                    |chunk: &Chunk| shown(chunk.bounds, self.placed[chunk.group], UNCLIPPED);
                let blocks = chunks.chunks(BLOCK);
                plane.blocks.clear();
                plane
                    .blocks
                    .extend(blocks.map(|block| around(&mut block.iter().map(shown))));
                plane.bounds = around(&mut plane.blocks.iter().copied());
            }
        }
    }

    /// The colour behind all that shows of a plane, if it is one opaque colour.
    fn behind(&self, index: usize, window: &[Placed]) -> Option<[u8; 3]> {
        // A view that is between two planes can show anything.
        let over = self.planes[index].over;
        let first = self.planes.iter().position(|plane| plane.over == over)?;
        let below = &self.planes[first..index];
        let background = self.background.filter(|_| over == 0);
        let Some(scroller) = self.planes[index].scroller else {
            return background.filter(|_| below.is_empty());
        };
        // A colour in the tiles too would cover part of the border at the round corners.
        if window[scroller].round != 0 {
            return None;
        }
        let clip = shown(UNCLIPPED, window[scroller], floats(self.screen()));
        // What another scroller holds may move, there or away.
        let still = |cover: &Cover| {
            let mut planes = below.iter().filter(|plane| plane.scroller.is_none());
            planes.any(|plane| plane.instances.contains(&(cover.end - 1)))
        };
        let cover = self.renderer.covers.iter().rev().find(|cover| {
            still(cover)
                && window[cover.group].round == 0
                && shown(cover.edges, window[cover.group], clip) == clip
        });
        let (from, colour) = match cover {
            Some(cover) => (cover.end, cover.colour),
            None => (0, background?),
        };
        let clear = below.iter().all(|plane| {
            let covered = plane.instances.end <= from;
            covered
                || match plane.scroller {
                    Some(other) => is_empty(shown(UNCLIPPED, window[other], clip)),
                    None => self.renderer.chunks[plane.chunks.clone()]
                        .iter()
                        .all(|chunk| {
                            chunk.instances.clone().filter(|at| *at >= from).all(|at| {
                                let edges = self.renderer.marks[at as usize].edges;
                                is_empty(shown(edges, window[chunk.group], clip))
                            })
                        }),
                }
        });
        clear.then_some(colour)
    }

    /// Where a plane shows, and the tiles of it that a plan looks at.
    fn look<M: Memory>(&mut self, index: usize, window: &[Placed], cells: &mut Vec<Cell>) -> Layer {
        let plane = &self.planes[index];
        let [mut offset, mut from] = [[0; 2]; 2];
        let mut clip = self.screen();
        let mut round = None;
        if let Some(scroller) = plane.scroller {
            let Placed {
                offset: by,
                clip: of,
                ..
            } = window[scroller];
            round = self.round(window, scroller);
            offset = by.map(|by| by as i32);
            from = [of[0] as i32, of[1] as i32];
            clip = shown(UNCLIPPED, window[scroller], floats(clip)).map(|edge| edge as i32);
        }
        let layer = Layer {
            key: plane.key,
            offset,
            clip,
            over: plane.over,
            round,
            tiles: vec![],
        };
        let mut bounds = plane.bounds;
        if plane.scroller.is_none() {
            // What is off the screen stays there.
            bounds = shown(bounds, window[0], floats(clip));
        }
        if is_empty(floats(clip)) || is_empty(bounds) {
            return layer;
        }
        let bounds = [
            bounds[0].floor() as i32,
            bounds[1].floor() as i32,
            bounds[2].ceil() as i32,
            bounds[3].ceil() as i32,
        ];
        let moved = self.moved.entry(plane.key).or_insert(Moved {
            offset,
            forward: [true; 2],
            ever: [false; 2],
            sides: [None; 2],
        });
        for axis in 0..2 {
            if offset[axis] != moved.offset[axis] {
                moved.forward[axis] = offset[axis] < moved.offset[axis];
                moved.ever[axis] = true;
            }
        }
        moved.offset = offset;
        let (forward, ever) = (moved.forward, moved.ever);
        let mut steady = plane.scroller.map(|_| Steady {
            node: plane.key.node,
            offset,
            forward,
            from: offset,
            to: offset,
        });
        let mut axis = |axis: usize| {
            let view = [clip[axis] - offset[axis], clip[axis + 2] - offset[axis]];
            let long = view[1] - view[0];
            let [mut start, mut end] = [bounds[axis], bounds[axis + 2]];
            // The layout rounds to a 64th of a CSS pixel, so what is as wide as the screen can end a hair
            // past it.
            if start >= view[0] - 1 && end <= view[1] + 1 {
                (start, end) = (start.max(view[0]), end.min(view[1]));
            }
            // A tile is as wide as the view, and as tall when its content does not scroll down.
            let divided = match plane.scroller {
                Some(_) => start < view[0] || end > view[1],
                None => axis == 1,
            };
            let fits = match divided {
                true => (long + M::TILES - 1) / M::TILES,
                false => long,
            }
            .max(SHORTEST.min(long));
            // A view that the keyboard makes shorter or longer at each refresh keeps the length of its
            // tiles, so that they are not all drawn again.
            let before = moved.sides[axis].filter(|_| divided);
            let side = before
                .filter(|&side| side <= 2 * fits && fits <= 2 * side)
                .unwrap_or(fits);
            moved.sides[axis] = divided.then_some(side);
            // As much is drawn ahead as with tiles that fit.
            let tiles_ahead = (M::AHEAD * fits + side - 1) / side;
            let tile = |at: i32| (at - from[axis]).div_euclid(side);
            let content = tile(start)..tile(end - 1) + 1;
            let seen = tile(view[0])..tile(view[1] - 1) + 1;
            // Content that fits in the view is divided only while it is pulled out of it.
            if let Some(steady) = &mut steady
                && ever[axis]
                && end - start > long
            {
                // Its first and its last pixel stay in their tiles.
                let ends = [(clip[axis], seen.start), (clip[axis + 2] - 1, seen.end - 1)];
                let [first, last] = ends.map(|(end, at)| end - from[axis] - at * side);
                steady.from[axis] = first.max(last) - side + 1;
                steady.to[axis] = first.min(last);
            }
            let ahead = match ever[axis] {
                true => (long as f32 * WANTED) as i32 / side,
                false => 0,
            };
            let [before, after] = match forward[axis] {
                true => [BEHIND, ahead.max(tiles_ahead)],
                false => [ahead.max(tiles_ahead), BEHIND],
            };
            let near = match forward[axis] {
                true => seen.start - BEHIND..seen.end + tiles_ahead,
                false => seen.start - tiles_ahead..seen.end + BEHIND,
            };
            let held = match (M::TAKEN, forward[axis]) {
                (false, _) => near.clone(),
                (true, true) => seen.start..seen.end + 1,
                (true, false) => seen.start - 1..seen.end,
            };
            let wanted = content.start.max(seen.start - before)..content.end.min(seen.end + after);
            let strip = |at: i32| {
                let start = from[axis] + at * side;
                Strip {
                    at,
                    edges: [start, start + side],
                    away: (view[0] - start - side).max(start - view[1]).max(-1) + 1,
                    near: near.contains(&at),
                    held: held.contains(&at),
                    passed: match forward[axis] {
                        true => at < seen.start,
                        false => at >= seen.end,
                    },
                }
            };
            wanted.map(strip).collect::<Vec<_>>()
        };
        let (columns, rows) = (axis(0), axis(1));
        self.steady.extend(steady);
        for row in rows {
            for column in &columns {
                let key = (plane.key, [column.at, row.at]);
                // One that was passed is kept if it was drawn, and not drawn for being there.
                if (column.passed || row.passed) && !self.kept.contains_key(&key) {
                    continue;
                }
                let ([left, right], [top, bottom]) = (column.edges, row.edges);
                let mut edges = [left, top, right, bottom];
                if plane.scroller.is_none() {
                    edges = std::array::from_fn(|i| match i {
                        0 | 1 => edges[i].max(bounds[i]),
                        _ => edges[i].min(bounds[i]),
                    });
                }
                cells.push(Cell {
                    plane: index,
                    key,
                    edges,
                    away: row.away.max(column.away),
                    near: row.near && column.near,
                    held: row.held && column.held,
                });
            }
        }
        layer
    }

    /// Lets go of the tiles that are not near what shows, but for the spare ones, which it sets
    /// aside.
    fn evict<M: Memory>(&mut self, cells: &[Cell], memory: &mut M) {
        self.plans += 1;
        let near = self.plans;
        for cell in cells.iter().filter(|cell| cell.near) {
            let Some(kept) = self.kept.get_mut(&cell.key) else {
                continue;
            };
            kept.near = near;
            if !cell.held {
                continue;
            }
            kept.held = near;
            if let Some((_, Shows::Drawn(view))) = kept.shown
                && self.aside.remove(&view.index)
                && !memory.back(view)
            {
                kept.shown = None;
                self.free.push(view);
            }
        }
        self.moved
            .retain(|key, _| self.planes.iter().any(|plane| plane.key == *key));
        // Most frames of a scroll leave none behind.
        if self.left.is_empty() && self.kept.values().all(|kept| kept.held == near) {
            return;
        }
        let planes = &self.planes;
        let gone: Vec<_> = self
            .kept
            .extract_if(|key, _| planes.iter().all(|plane| plane.key != key.0))
            .collect();
        for (_, kept) in gone {
            self.leave(kept.shown, kept.near, false);
            self.leaving
                .extend(kept.drawing.map(|(frame, _, view)| (frame, view)));
        }
        let screen = self.pixels();
        // The second is for tiles whose place shows something else.
        let mut room = match M::TAKEN {
            true => [(LENT * screen).max(memory.keeps()), screen],
            false => [screen, 0],
        };
        let mut away = vec![];
        for (key, kept) in &self.kept {
            if kept.near != near
                && M::TAKEN
                && let Some(pixels) = kept.settled()
            {
                away.push((kept.near, key.1, Ok(*key), pixels, false));
            }
        }
        for (hash, left) in &self.left {
            let [x, y, ..] = left.look.edges;
            let pixels = pixels(left.look.edges);
            away.push((left.near, [x, y], Err(*hash), pixels, left.changed));
        }
        let mut needs = [0; 2];
        for (.., pixels, changed) in &away {
            needs[usize::from(*changed)] += pixels;
        }
        // In most frames of a scroll there is room for all.
        let fits = needs[0] <= room[0] && needs[1] <= room[1];
        let mut spare = QuickSet::default();
        if !fits {
            away.sort_unstable_by_key(|(near, at, ..)| (std::cmp::Reverse(*near), *at));
            for (.., which, pixels, changed) in away {
                let room = &mut room[usize::from(changed)];
                *room -= pixels;
                if *room >= 0 {
                    spare.insert(which);
                }
            }
        }
        self.kept.retain(|key, kept| {
            let is_spare = match fits {
                true => M::TAKEN && kept.settled().is_some(),
                false => spare.contains(&Ok(*key)),
            };
            let stays = kept.near == near || is_spare;
            if !stays {
                if let Some((_, Shows::Drawn(view))) = kept.shown {
                    self.free.push(view);
                }
                self.leaving
                    .extend(kept.drawing.map(|(frame, _, view)| (frame, view)));
            } else if let Some((_, Shows::Drawn(view))) = kept.shown
                && M::TAKEN
                && kept.held != near
                && kept.drawing.is_none()
                && self.aside.insert(view.index)
            {
                memory.aside(view);
            }
            stays
        });
        self.left.retain(|hash, left| {
            let stays = fits || spare.contains(&Err(*hash));
            if !stays {
                self.free.push(left.view);
            } else if self.aside.insert(left.view.index) {
                memory.aside(left.view);
            }
            stays
        });
    }

    /// Hashes what a tile shows of the page, if the page or a place in it has changed.
    fn read(&mut self, cell: &Cell) {
        if self.kept.entry(cell.key).or_default().read != self.read {
            let wants = self.hash(cell);
            let kept = self.kept.get_mut(&cell.key).expect("a tile that is kept");
            (kept.read, kept.wants) = (self.read, wants);
        }
    }

    /// The indices of the chunks in the blocks that reach a tile.
    fn near(&self, cell: &Cell) -> impl Iterator<Item = usize> {
        let plane = &self.planes[cell.plane];
        let [left, top, right, bottom] = floats(cell.edges);
        let end = plane.chunks.end;
        let blocks = plane.chunks.clone().step_by(BLOCK).zip(&plane.blocks);
        blocks
            .filter(move |(_, b)| b[0] < right && b[1] < bottom && b[2] > left && b[3] > top)
            .flat_map(move |(from, _)| from..end.min(from + BLOCK))
    }

    /// The chunks that show in a tile.
    fn chunks(&self, cell: &Cell) -> impl Iterator<Item = &Chunk> {
        let tile = floats(cell.edges);
        self.near(cell)
            .map(|nth| &self.renderer.chunks[nth])
            .filter(move |chunk| !is_empty(shown(chunk.bounds, self.placed[chunk.group], tile)))
    }

    /// Names what a tile shows.
    fn hash(&self, cell: &Cell) -> u64 {
        let tile = floats(cell.edges);
        let mut hash = Quick::default();
        (cell.edges, self.planes[cell.plane].behind).hash(&mut hash);
        let mut last = None;
        for chunk in self.chunks(cell) {
            let place = self.placed[chunk.group];
            for at in chunk.instances.clone() {
                let mark = &self.renderer.marks[at as usize];
                if is_empty(shown(mark.edges, place, tile)) {
                    continue;
                }
                if last.replace(chunk.group) != Some(chunk.group) {
                    place.offset.map(f32::to_bits).hash(&mut hash);
                    let clip = shown(UNCLIPPED, place, tile);
                    clip.map(f32::to_bits).hash(&mut hash);
                    let mut at = place.round;
                    while at != 0 {
                        let Corners { x, y } = self.groups[at].corners;
                        let round = [self.placed[at].edges, x, y];
                        round.map(|part| part.map(f32::to_bits)).hash(&mut hash);
                        at = self.placed[at].next;
                    }
                }
                mark.hash.hash(&mut hash);
            }
        }
        hash.finish()
    }

    /// The pictures that a tile shows.
    fn pictures(&self, cell: &Cell) -> Vec<RasterKey> {
        self.chunks(cell).filter_map(Chunk::picture).collect()
    }

    /// A tile's size, the places of the groups in it, and what is drawn there.
    fn compose(&self, cell: &Cell) -> ([u32; 2], Vec<Placed>, Pass) {
        let [left, top, right, bottom] = cell.edges;
        let sides = [right - left, bottom - top].map(|side| side as u32);
        let by = [left as f32, top as f32];
        let within: Vec<Placed> = self
            .placed
            .iter()
            .map(|place| Placed {
                offset: std::array::from_fn(|i| place.offset[i] - by[i]),
                clip: std::array::from_fn(|i| place.clip[i] - by[i % 2]),
                edges: std::array::from_fn(|i| place.edges[i] - by[i % 2]),
                ..*place
            })
            .collect();
        let plane = &self.planes[cell.plane];
        let behind = plane
            .behind
            .map_or([0; 4], |[red, green, blue]| [red, green, blue, 255]);
        let pass = self.renderer.pass(
            sides.map(|side| side as f32),
            &within,
            plane.instances.clone(),
            self.near(cell),
            behind,
        );
        (sides, within, pass)
    }
}

/// Whether the window system can cut a group's content as its clip and those around it do.
fn cuts_alike(groups: &[Group], window: &[Placed], group: usize) -> bool {
    let whole = |edges: [f32; 4]| edges.iter().all(|edge| edge.fract() == 0.);
    let Placed { clip, round, .. } = window[group];
    let Corners { x, y } = groups[round].corners;
    let radius = x.into_iter().fold(0., f32::max);
    whole(clip)
        && (round == 0 || whole(window[round].edges) && window[round].next == 0)
        && x == y
        && x.iter().all(|x| [0., radius].contains(x))
}

/// The outermost scroller that a group is in, if the window system can cut as it does.
fn scroller(groups: &[Group], window: &[Placed], mut group: usize) -> Option<usize> {
    let mut out = None;
    while group != 0 {
        if groups[group].scrolls {
            out = Some(group);
        }
        group = groups[group].within;
    }
    out.filter(|group| cuts_alike(groups, window, *group))
}

fn planes(renderer: &Renderer, window: &[Placed]) -> Vec<Plane> {
    let mut out: Vec<Plane> = vec![];
    for (at, chunk) in renderer.chunks.iter().enumerate() {
        let scroller = scroller(&renderer.groups, window, chunk.mover);
        match out.last_mut() {
            Some(last) if (last.scroller, last.over) == (scroller, chunk.over) => {
                last.chunks.end = at + 1;
                last.instances.end = chunk.instances.end;
            }
            _ => {
                let node = scroller.map_or(0, |group| renderer.groups[group].node);
                let nth = out.iter().filter(|plane| plane.key.node == node).count() as u32;
                out.push(Plane {
                    key: LayerKey { node, nth },
                    scroller,
                    over: chunk.over,
                    instances: chunk.instances.clone(),
                    chunks: at..at + 1,
                    blocks: vec![],
                    bounds: [0.; 4],
                    behind: None,
                });
            }
        }
    }
    if out.len() > LAYERS {
        let mut whole: Vec<Plane> = vec![];
        for plane in out {
            let nth = whole.len() as u32;
            match whole.last_mut() {
                Some(last) if last.over == plane.over => {
                    last.instances.end = plane.instances.end;
                    last.chunks.end = plane.chunks.end;
                }
                _ => whole.push(Plane {
                    key: LayerKey { node: 0, nth },
                    scroller: None,
                    ..plane
                }),
            }
        }
        return whole;
    }
    out
}
