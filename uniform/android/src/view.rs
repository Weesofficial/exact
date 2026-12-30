//! One view: the scene it is given, and what is drawn of it.
use crate::{
    bitmap::Bitmap,
    fields::Fields,
    letters::{Drawn, Font},
    pace::Due,
    screen::Screen,
    surface::{Gpu, Look, Surface, hurry},
};
use exact_gpu_device::Size;
use exact_gpu_vulkan::LayerMemory;
use exact_painted::{APART, Part, Read};
use exact_scene::{KeyframeAnim, Kind, Placed, Revision, Snapshot, Transform, exgl};
use exact_uniform::{
    Again, Bytes, Encoded, Face, Letter, LetterKey, Manner, Picture, Pictures, Port, Pull,
    QuickMap, QuickSet, RasterKey, Scheme, Stand, Stood, Texts, Vectors, Whole, Workers, again,
    lower_rest,
};
use exact_vector::shapes;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ffi::{CString, c_char, c_int},
    path::PathBuf,
    sync::Arc,
};

/// The number of the page among what a view shows.
const PAGE: u32 = 0;
/// How many boxes can move at once.
const MOST: usize = 1000;
/// What the host shows with a view of its own beneath the canvas.
const BENEATH: [u32; 3] = [
    Kind::Video as u32,
    Kind::WebView as u32,
    Kind::NativeView as u32,
];
/// How many surfaces keep their tiles when what they show ends, for when it comes back.
const ENDED: usize = 4;
/// After how many whole frames in a row the tiles are let go of, and after how many refreshes in tiles
/// the buffers of whole frames are.
const SETTLED: u32 = 60;

unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

pub fn log(text: &str) {
    let text = CString::new(text.replace('\0', " ")).unwrap();
    // SAFETY: Both strings end with a zero, and the log copies them.
    unsafe { __android_log_write(5, c"Exact".as_ptr(), text.as_ptr()) };
}

enum Kept {
    Bitmap(Bitmap),
    /// A PNG of this size.
    Png([u32; 2], Vec<u8>),
}

impl Encoded for Kept {
    fn decode(&self) -> Picture {
        match self {
            Self::Bitmap(bitmap) => {
                Picture::from_premultiplied(bitmap.size, bitmap.pixels().into())
            }
            Self::Png(size, file) => Picture {
                size: *size,
                pixels: match png(file) {
                    Some(pixels) => pixels.into(),
                    None => Bytes::zeros((size[0] * size[1] * 4) as usize),
                },
            },
        }
    }
}

/// Rows of red, green, blue and alpha.
fn png(file: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(file));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    match frame.color_type {
        png::ColorType::Rgba => Some(pixels),
        png::ColorType::GrayscaleAlpha => {
            let pairs = pixels.as_chunks::<2>().0.iter();
            Some(
                pairs
                    .flat_map(|&[grey, alpha]| [grey, grey, grey, alpha])
                    .collect(),
            )
        }
        _ => None,
    }
}

/// What the host does to a page as it shows it.
pub struct Acts {
    pub moves: Vec<Moved>,
    /// The scroller that is pulled past its end, and how much that adds to the scale of its content at
    /// its left and its top, or below 0 at its right and its bottom.
    pub pulled: Option<(u32, [f32; 2])>,
}

/// A box that the host moves.
#[derive(Clone, Copy)]
pub struct Moved {
    pub node: u32,
    /// How far right and down, in device pixels.
    pub by: [i32; 2],
    /// Its colour now, as 0xRRGGBBAA. A press can change it.
    pub fill: u32,
}

/// A whole scene and what the page shows of it, which a thread reads while the host takes the scene.
pub struct First {
    scene: Snapshot,
    texts: Texts,
    page: Read,
}

impl First {
    pub fn read(revision: &Revision) -> Option<Self> {
        hurry();
        let (mut scene, mut texts) = (Snapshot::default(), Texts::default());
        scene.apply(revision).ok()?;
        let page = texts.read(&scene, Part::default()).ok()?;
        Some(Self { scene, texts, page })
    }
}

pub struct View {
    scene: Snapshot,
    /// What a thread has read of this scene for the page, if no box in it moves.
    first: Option<Read>,
    vectors: Vectors,
    pictures: Pictures,
    texts: Texts,
    workers: Workers<Kept>,
    /// The sources of the pictures that the host can give again, by their numbers.
    given: QuickMap<u32, String>,
    fields: Fields,
    /// The engine's faces of Android's fonts, by their index, and those that were opened.
    faces: Vec<String>,
    fonts: QuickMap<u32, Option<Font>>,
    /// The app's own fonts by the names of their faces, and those that it does not have.
    own: HashMap<String, Option<Font>>,
    /// The letters that the host is to draw, and the one that it draws.
    wanted: Vec<LetterKey>,
    drawing: Option<LetterKey>,
    /// How far each scroller has scrolled, in CSS pixels.
    scrolled: QuickMap<u32, [f32; 2]>,
    gpu: Gpu,
    /// The page, by [`PAGE`], and each dialog, sheet or box that moves, by its node.
    surfaces: QuickMap<u32, Surface>,
    /// The surfaces of what ended, the latest last, each with the node it was for.
    ended: Vec<(u32, Surface)>,
    /// The page and each dialog or sheet, with the boxes that the host moves in it.
    roots: QuickMap<u32, Vec<Moved>>,
    /// The translucent boxes around those that move. What fades together is one picture, so what
    /// moves in it needs one of its own too.
    faded: QuickSet<u32>,
    /// The videos, web pages and native views, which are beneath the canvas. The host cuts a hole for
    /// each in its place among what is drawn, as it moves a box in its place.
    beneath: QuickSet<u32>,
    /// How many whole frames were drawn since the last refresh of the page in tiles, and the reverse.
    wholes: u32,
    tiled: u32,
    /// Where the page and the boxes in it are in the last whole frame, by their nodes, and the colour that
    /// is behind them. The next frame shows some of it again.
    stands: Vec<(u32, Stand)>,
    ground: [u8; 3],
    /// The scroller that it stretched.
    pulled: Option<u32>,
    /// What the view has said that it does not draw.
    said: HashSet<String>,
}

impl View {
    /// Begins what [`Self::open`] waits for.
    pub fn prepare(cache: PathBuf) {
        Gpu::prepare(cache);
    }

    /// Opens a view that keeps its compiled shaders in a file, which only this app can write.
    pub fn open(cache: PathBuf) -> Result<Self, String> {
        Ok(Self {
            scene: Snapshot::default(),
            first: None,
            vectors: Vectors::default(),
            pictures: Pictures::default(),
            texts: Texts::default(),
            workers: Workers::start(|| ()),
            given: QuickMap::default(),
            fields: Fields::default(),
            faces: vec![],
            fonts: QuickMap::default(),
            own: HashMap::new(),
            wanted: vec![],
            drawing: None,
            scrolled: QuickMap::default(),
            gpu: Gpu::open(cache)?,
            surfaces: QuickMap::default(),
            ended: vec![],
            roots: QuickMap::default(),
            faded: QuickSet::default(),
            beneath: QuickSet::default(),
            wholes: 0,
            tiled: 0,
            stands: vec![],
            ground: [0; 3],
            pulled: None,
            said: HashSet::new(),
        })
    }

    /// The first of these faces that is in the app and that the host has not given.
    pub fn face<'a>(&self, faces: impl IntoIterator<Item = &'a String>) -> Option<&'a String> {
        let lacks = |face: &&String| Font::is_app(face) && !self.own.contains_key(*face);
        faces.into_iter().find(lacks)
    }

    /// Gives a font of the app, by the name of its face: its file, its number in it and its axes.
    pub fn font(&mut self, face: String, file: Option<Vec<u8>>, index: u32, axes: &str) {
        let font = file.map(|file| Font::of(Arc::new(file), index, axes));
        let font = font.unwrap_or_else(|| Err("the app has no such file".into()));
        let font = font.map_err(|why| self.say(format!("the font {face}: {why}")));
        self.own.insert(face, font.ok());
    }

    /// Takes the engine's faces from now on.
    pub fn faces(&mut self, faces: Vec<String>) {
        if !faces.starts_with(&self.faces) {
            self.fonts.clear();
            self.pictures.forget_letters();
            self.wanted.clear();
        }
        self.faces = faces;
    }

    /// Takes what the revision's new lines have in Android's fonts.
    fn letters(&mut self, revision: &Revision) {
        let mut wanted = vec![];
        for row in &revision.glyph_lines {
            let start = row.wire_offset as usize;
            let wire = revision.utf8.get(start..start + row.wire_count as usize);
            let wire = wire.and_then(|wire| std::str::from_utf8(wire).ok());
            let Some(wire) = wire.filter(|wire| !wire.is_empty()) else {
                continue;
            };
            let lent = |face| Face::of(face).platform().is_some();
            let mut any = false;
            // Applying the scene reports lines that cannot be read.
            let _ = exgl::visit_run_fonts_base64(wire, |face, _| any |= lent(face));
            let Some(text) = any.then(|| exgl::decode_base64(wire).ok()).flatten() else {
                continue;
            };
            let runs = text.lines.iter().flat_map(|line| &line.runs);
            for run in runs.filter(|run| lent(run.face_index)) {
                let (face, size) = (run.face_index, run.size_bits);
                let glyphs = run.glyphs.iter().map(|glyph| glyph.gid);
                wanted.extend(glyphs.map(|glyph| LetterKey { face, size, glyph }));
            }
        }
        for key in wanted {
            if self.pictures.find_letter(&key).is_none() {
                self.letter(key);
            }
        }
    }

    fn letter(&mut self, key: LetterKey) {
        let face = Face::of(key.face).platform().expect("a face of Android");
        if !self.fonts.contains_key(&face) {
            let name = self.faces.get(face as usize);
            let font = match name.map(|name| (name, self.own.get(name))) {
                Some((_, Some(own))) => own.clone(),
                Some((name, None)) => Font::open(name).map_err(|why| self.say(why)).ok(),
                None => {
                    self.say("a font without a name".into());
                    None
                }
            };
            self.fonts.insert(face, font);
        }
        let Some(Some(font)) = self.fonts.get(&face) else {
            return;
        };
        let letter = match font.draw(key.glyph, f32::from_bits(key.size)) {
            Drawn::Form(form) => Letter::Form(form.into()),
            Drawn::Picture(file, size, edges) => {
                let number = self.pictures.insert(&format!("letter {key:?}"), size);
                self.workers.insert(number, Kept::Png(size, file));
                Letter::Picture(number, edges)
            }
            Drawn::Layers => {
                self.wanted.push(key);
                // Nothing, until the host gives it.
                Letter::Form([].into())
            }
        };
        self.pictures.letter(key, letter);
    }

    /// The glyph, the size in CSS pixels and the face of a letter that the host is to draw now.
    pub fn wanted(&mut self) -> Option<String> {
        self.drawing = self.wanted.pop();
        let key = self.drawing?;
        let face = Face::of(key.face).platform()?;
        let (size, name) = (f32::from_bits(key.size), self.faces.get(face as usize)?);
        Some(format!("{} {size} {name}", key.glyph))
    }

    /// Gives that letter: a picture of it, and its edges in CSS pixels right and down from the pen.
    pub fn draw(&mut self, bitmap: Bitmap, edges: [f32; 4]) {
        let Some(key) = self.drawing.take() else {
            return;
        };
        let source = format!("letter {key:?}");
        let number = self.pictures.insert(&source, bitmap.size);
        self.workers.insert(number, Kept::Bitmap(bitmap));
        self.pictures.letter(key, Letter::Picture(number, edges));
        self.again();
    }

    pub fn apply(&mut self, revision: &Revision, first: Option<First>) {
        self.letters(revision);
        self.first = None;
        if let Some(First { scene, texts, page }) = first {
            (self.scene, self.texts, self.first) = (scene, texts, Some(page));
        } else if let Err(why) = self.scene.apply(revision) {
            self.scene = Snapshot::default();
            self.faded.clear();
            log(&format!(
                "The uniform renderer cannot read the scene: {why}"
            ));
        }
        let items = (0..self.scene.node_count()).filter_map(|at| self.scene.item_at(at));
        let beneath = items.filter(|item| BENEATH.contains(&item.node.kind));
        self.beneath = beneath.map(|item| item.node.node).collect();
        self.changed();
    }

    /// Shows boxes where the host has them now, which can be between two layouts. The host gives each one
    /// again after a revision, and once more where the layout has it.
    pub fn place(&mut self, boxes: impl IntoIterator<Item = Placed>) {
        let mut moved = false;
        for placed in boxes {
            moved |= self.scene.place(placed);
        }
        if moved {
            self.first = None;
            self.changed();
        }
    }

    /// Gives the app's vector drawings, as the build encodes them for Android.
    pub fn drawings(&mut self, catalogue: &[u8]) {
        match shapes::Drawing::read_catalogue(catalogue) {
            Ok(drawings) => {
                for (site, drawing) in drawings {
                    self.vectors.insert(site, drawing);
                }
            }
            Err(why) => self.say(why.into()),
        }
        self.again();
    }

    /// Gives the picture that the scene names by `source`, a new one of it, or the same one again after
    /// it was let go of.
    pub fn picture(&mut self, source: &str, bitmap: Bitmap) {
        let mut given = self.given.iter();
        let before = given.find_map(|(number, of)| (of == source).then_some(*number));
        let same = before.filter(|number| {
            !self.workers.holds(*number) && self.pictures.size(source) == Some(bitmap.size)
        });
        let number = same.unwrap_or_else(|| {
            // A surface lowers its page again for one that it lacks.
            if before.is_some() {
                self.forget(source);
                self.again();
            }
            self.pictures.insert(source, bitmap.size)
        });
        self.given.insert(number, source.into());
        self.workers.insert(number, Kept::Bitmap(bitmap));
    }

    /// Takes the nodes of all text fields in scrollers.
    pub fn set_fields(&mut self, nodes: &[u32]) {
        if self.fields.set(nodes, &mut self.pictures) {
            self.again();
        }
    }

    /// Whether the host is to draw a text field for whole frames.
    pub fn lacks_field(&self, node: u32) -> bool {
        self.fields.lacks(node, |surface, key| {
            let surface = self.surfaces.get(&surface);
            surface.is_some_and(|surface| surface.tiles.has(key))
        })
    }

    /// Takes a picture of a text field in a scroller.
    pub fn draw_field(&mut self, node: u32, bitmap: &Bitmap) {
        let pixels = bitmap.pixels();
        if self
            .fields
            .draw(node, bitmap.size, pixels, &mut self.pictures)
        {
            self.again();
        }
    }

    /// Lets go of what only the next scroll could use, once nothing was drawn for a while. Says whether
    /// a whole frame is on the screen, so that the host's window shows nothing.
    pub fn rest(&mut self) -> bool {
        match self.wholes {
            0 => self.gpu.end_ring(),
            _ => {
                self.drop_tiles();
                self.gpu.rest_ring();
            }
        }
        self.gpu.calm();
        if self.pulled.is_some() {
            // The next frame draws again what this one stretched, as that is gone.
            self.stands.clear();
        }
        self.workers.age();
        let surfaces = self.surfaces.values_mut();
        let ended = self.ended.iter_mut().map(|(_, surface)| surface);
        surfaces.chain(ended).for_each(|it| self.gpu.rest(it));
        self.wholes > 0 && self.gpu.is_shown()
    }

    /// Lets go of a picture that all was made of that is wanted, and gives its source, so that the host
    /// can too. After the last one it gives none, and those that were made since are for the next time.
    pub fn let_go(&mut self) -> Option<&String> {
        let given = &self.given;
        let Some(number) = self.workers.let_go(|number| given.contains_key(number)) else {
            self.workers.age();
            return None;
        };
        self.given.get(&number)
    }

    /// Lets go of a picture that the host has no room for. Whether no thread reads its pixels.
    pub fn drop(&mut self, source: &str) -> bool {
        let given = self.given.iter().find(|(_, of)| *of == source);
        given.is_none_or(|(&number, _)| self.workers.release(number))
    }

    /// Gives the source of a picture that is wanted again.
    pub fn missing(&mut self) -> Option<&String> {
        let number = self.workers.missing()?;
        self.given.get(&number)
    }

    /// Forgets a picture that the scene names no more.
    pub fn forget(&mut self, source: &str) {
        if let Some(number) = self.pictures.remove(source) {
            self.workers.remove(number);
            self.given.remove(&number);
        }
    }

    pub fn scroll(&mut self, node: u32, to: [f32; 2]) {
        self.scrolled.insert(node, to);
    }

    /// Whether [`Self::missing`] gives a picture now, and whether [`Self::gone`] gives textures.
    pub fn asks(&self) -> [bool; 2] {
        [self.workers.misses(), self.gpu.has_gone()]
    }

    /// Shows the page for 0, or the dialog or sheet `top`, over `ground` or over what is behind it.
    /// `moves` has the boxes in it that the host moves now, or may move soon. Whether to call this
    /// again for the next refresh, though nothing else changes.
    pub fn refresh(
        &mut self,
        top: u32,
        size: Size,
        scale: f32,
        scheme: Scheme,
        ground: Option<[u8; 3]>,
        moves: Vec<Moved>,
    ) -> bool {
        // The host can show its view before the first scene.
        if self.scene.header.revision == 0 {
            return false;
        }
        if self.roots.insert(top, moves).is_none() {
            self.begin(top);
            self.changed();
        }
        if top == PAGE {
            (self.tiled, self.wholes) = (self.tiled + 1, 0);
            if self.tiled == SETTLED {
                self.gpu.end_ring();
            }
        }
        self.split();
        self.take();
        let by = match self.scene.window_frame(top) {
            Some((x, y, ..)) if top != PAGE => [-x, -y],
            _ => [0.; 2],
        };
        let look = Look {
            scheme,
            scale,
            by,
            fill: None,
            fields: false,
        };
        loop {
            let busy = self.show(top, [0; 2], size, ground, look);
            // Drawing can find a translucent box around one that moves.
            if !self.split() {
                return busy || !self.wanted.is_empty();
            }
        }
    }

    /// Takes the window beneath the host's view, or none when that is gone.
    pub fn window(&mut self, screen: Option<Screen>) {
        self.gpu.window(screen);
    }

    /// Draws all that the page shows as one frame of the window beneath the host's view, and gives what
    /// [`Self::refresh`] does. None, and it draws nothing, when a box on the screen is not among those
    /// that the host moves: then only the host can show it. With `waits` the window system has the
    /// frame when this returns.
    pub fn whole(
        &mut self,
        size: Size,
        scale: f32,
        scheme: Scheme,
        ground: [u8; 3],
        Acts { moves, pulled }: Acts,
        due: Due,
    ) -> Option<bool> {
        if self.scene.header.revision == 0 || !self.gpu.has_window() {
            return None;
        }
        if due.from != 0 && self.gpu.is_behind() {
            return Some(true);
        }
        if self.roots.insert(PAGE, moves).is_none() {
            self.begin(PAGE);
            self.changed();
        }
        self.split();
        self.take();
        let look = Look {
            scheme,
            scale,
            by: [0.; 2],
            fill: None,
            fields: !self.fields.is_empty(),
        };
        let screen = [0, 0, size.width as i32, size.height as i32];
        let mut stands = vec![];
        loop {
            stands.clear();
            if !self.ready(size, PAGE, [0; 2], screen, look, &mut stands) {
                return None;
            }
            // Lowering can find a translucent box around one that moves.
            if !self.split() {
                break;
            }
        }
        self.fields.give(|surface, key, pixels| {
            let surface = self.surfaces.get_mut(&surface);
            if let Some(surface) = surface.filter(|surface| !surface.tiles.has(&key)) {
                surface.tiles.give(key, pixels);
            }
        });
        let port = pulled.and_then(|(node, _)| self.port(node, PAGE, [0; 2], screen, scale));
        if port.is_some_and(|port| port.round.is_some()) {
            return None;
        }
        let pull = port
            .zip(pulled)
            .map(|(port, (_, by))| self.pull(&port, by, scale));
        let last = self.gpu.last(size).filter(|_| self.ground == ground);
        let copy = last.and_then(|from| Some((self.copies(size, &stands)?, from)));
        let before = std::mem::replace(&mut self.pulled, pull.map(|pull| pull.node));
        (self.stands, self.ground) = (stands, ground);
        let page = self.surfaces.get_mut(&PAGE).expect("the page's surface");
        self.gpu.reuse(page);
        let mut whole = Whole::new(size, ground, &mut page.tiles);
        match (pull, copy) {
            (Some(pull), copy) => {
                let same = copy.is_some_and(|(again, _)| again.is_all(size));
                let again = same && before == Some(pull.node);
                whole.stretch(Pull { again, ..pull });
            }
            // Nothing in a frame that is stretched is where it is in the next.
            (None, Some((again, from))) if before.is_none() => whole.copy(again, from),
            _ => {}
        }
        let busy = self.add(&mut whole, PAGE, [0; 2], screen, look, false);
        self.gpu.show(whole, size, due);
        (self.wholes, self.tiled) = (self.wholes + 1, 0);
        if self.wholes == SETTLED {
            self.drop_tiles();
        }
        Some(busy || !self.wanted.is_empty())
    }

    /// What of the last whole frame is shown again by one that has the surfaces at `stands`.
    fn copies(&self, size: Size, stands: &[(u32, Stand)]) -> Option<Again> {
        fn find(stands: &[(u32, Stand)], node: u32) -> Option<&Stand> {
            let mut stands = stands.iter();
            stands.find_map(|(it, stand)| (*it == node).then_some(stand))
        }
        let pages = stands.iter().filter_map(|(node, now)| {
            let page = &self.surfaces.get(node)?.tiles;
            let was = find(&self.stands, *node);
            Some(Stood { page, now, was })
        });
        let gone = self.stands.iter();
        let gone = gone.filter(|(node, _)| find(stands, *node).is_none());
        let gone: Vec<&Stand> = gone.map(|(_, stand)| stand).collect();
        again(size, &pages.collect::<Vec<_>>(), &gone)
    }

    /// Makes a surface that is moved by `at`, and those in it, ready to be drawn, and adds where they are
    /// to `stands`. Whether a whole frame can show what is in `clip` of them.
    fn ready(
        &mut self,
        size: Size,
        node: u32,
        at: [i32; 2],
        clip: [i32; 4],
        look: Look,
        stands: &mut Vec<(u32, Stand)>,
    ) -> bool {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return true;
        };
        self.update(node, &mut surface, look, size, at);
        let scrolled = self.scrolled(look.scale);
        let shows = node == PAGE || meets(surface.extent, at, clip);
        let places = shows.then(|| surface.tiles.places(at, clip, &scrolled));
        if shows {
            let stand = surface.tiles.stand(size, at, clip, &scrolled);
            stands.push((node, stand));
        }
        self.surfaces.insert(node, surface);
        places.into_iter().flatten().all(|place| {
            if place.clip[0] >= place.clip[2] || place.clip[1] >= place.clip[3] {
                return true;
            }
            let moved = self.moved(place.node);
            let by = moved.map_or([0; 2], |moved| moved.by);
            let at = [0, 1].map(|i| place.offset[i] + by[i]);
            let fill = moved.map(|moved| moved.fill);
            let look = Look { fill, ..look };
            if moved.is_some() && place.round.is_none() {
                return self.ready(size, place.node, at, place.clip, look, stands);
            }
            let Some(mut surface) = self.surfaces.remove(&place.node) else {
                return true;
            };
            self.update(place.node, &mut surface, look, size, at);
            // A turn or a scale can take it as far as its own size beyond its edges.
            let [left, top, right, bottom] = surface.extent;
            let (width, height) = (right - left, bottom - top);
            let around = [left - width, top - height, right + width, bottom + height];
            self.surfaces.insert(place.node, surface);
            !meets(around, at, place.clip)
        })
    }

    /// Adds what is in `clip` of a surface that is moved by `at` to a frame, and what is in it, which a
    /// scroller that is stretched may hold. Whether a picture is still to come.
    fn add(
        &mut self,
        whole: &mut Whole,
        node: u32,
        at: [i32; 2],
        clip: [i32; 4],
        look: Look,
        holds: bool,
    ) -> bool {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return false;
        };
        let scrolled = self.scrolled(look.scale);
        let places = surface.tiles.places(at, clip, &scrolled);
        let (mut spans, wanted) = surface.tiles.whole(whole, at, clip, &scrolled);
        self.ask(&mut surface, wanted);
        let mut busy = !surface.asked.is_empty();
        let count = places.len();
        for (over, place) in places.into_iter().enumerate() {
            surface.tiles.draw(whole, &mut spans, over);
            whole.hold(holds || spans.holds(over));
            let Some(Moved { by, fill, .. }) = self.moved(place.node) else {
                continue;
            };
            let at = [0, 1].map(|i| place.offset[i] + by[i]);
            let extent = self.surfaces.get(&place.node).map(|it| it.extent);
            if extent.is_some_and(|extent| meets(extent, at, place.clip)) {
                let fill = Some(fill);
                let holds = holds || spans.holds(over);
                let look = Look { fill, ..look };
                busy |= self.add(whole, place.node, at, place.clip, look, holds);
            }
            whole.hold(holds);
        }
        surface.tiles.draw(whole, &mut spans, count);
        self.surfaces.insert(node, surface);
        busy
    }

    /// Where a scroller shows that is in a surface which is moved by `at` and shows in `clip`, or in one
    /// in that.
    fn port(
        &self,
        scroller: u32,
        node: u32,
        at: [i32; 2],
        clip: [i32; 4],
        scale: f32,
    ) -> Option<Port> {
        let tiles = &self.surfaces.get(&node)?.tiles;
        let scrolled = self.scrolled(scale);
        let port = tiles.port(scroller, at, clip, &scrolled);
        port.or_else(|| {
            let mut places = tiles.places(at, clip, &scrolled).into_iter();
            places.find_map(|place| {
                let by = self.moved(place.node)?.by;
                let at = [0, 1].map(|i| place.offset[i] + by[i]);
                self.port(scroller, place.node, at, place.clip, scale)
            })
        })
    }

    fn pull(&self, port: &Port, by: [f32; 2], scale: f32) -> Pull {
        let (x, y, width, height) = self.scene.window_frame(port.node).unwrap_or_default();
        let corner = [0, 1].map(|i| ([x, y][i] * scale).round() + port.offset[i] as f32);
        let size = [width, height].map(|side| (side * scale).round());
        let clip = std::array::from_fn(|i| match i {
            0 | 1 => port.clip[i].max(corner[i] as i32),
            _ => port.clip[i].min((corner[i - 2] + size[i - 2]) as i32),
        });
        Pull {
            node: port.node,
            corner,
            size,
            by,
            clip,
            again: false,
        }
    }

    fn moved(&self, node: u32) -> Option<Moved> {
        let mut moves = self.roots.values().flatten();
        moves.find(|moved| moved.node == node).copied()
    }

    /// Lets go of the tiles of the page and of the boxes in it, but not of a dialog's.
    fn drop_tiles(&mut self) {
        let mut nodes = vec![PAGE];
        while let Some(node) = nodes.pop() {
            if let Some(surface) = self.surfaces.get_mut(&node) {
                nodes.extend(surface.tiles.apart());
                self.gpu.drop_tiles(surface);
            }
        }
        for (_, surface) in &mut self.ended {
            self.gpu.clear(surface);
        }
    }

    /// Draws a box as the scene has it now, though the host may be about to take it away. Then
    /// [`Self::shown`] has it until the next refresh.
    pub fn still(&mut self, node: u32, size: Size) {
        let looks = self.surfaces.values().find_map(|surface| surface.lowered);
        let (Some(look), Some((x, y, ..))) = (looks, self.scene.window_frame(node)) else {
            return;
        };
        if self.surfaces.contains_key(&node) {
            return;
        }
        self.begin(node);
        let at = [x + look.by[0], y + look.by[1]].map(|at| -(at * look.scale) as i32);
        let look = Look { fill: None, ..look };
        // The pictures in it are at most this far away.
        for _ in 0..30 {
            self.take();
            if !self.show(node, at, size, None, look) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Takes the pictures that the workers have made.
    fn take(&mut self) {
        let surfaces = &mut self.surfaces;
        self.workers.give(usize::MAX, |key, pixels| {
            let asked = surfaces.values_mut();
            let mut asked = asked.filter_map(|it| it.asked.remove(&key).then_some(&mut it.tiles));
            let Some(first) = asked.next() else { return };
            asked.for_each(|tiles| tiles.give(key, pixels.clone()));
            first.give(key, pixels);
        });
    }

    /// Gives a surface of its own to each box that moves, and to no other. Whether that changed any.
    fn split(&mut self) -> bool {
        let moved = self.scene.rows::<Transform>().values();
        let animated = self.scene.rows::<KeyframeAnim>().values();
        let hosts = self.roots.values().flatten().map(|moved| moved.node);
        let mut parts: QuickSet<u32> = moved
            .map(|(row, _)| row.node)
            .chain(animated.map(|(row, _)| row.node))
            .chain(hosts)
            .chain(self.faded.iter().copied())
            .chain(self.beneath.iter().copied())
            .collect();
        parts.retain(|node| {
            !self.roots.contains_key(node) && self.scene.window_frame(*node).is_some()
        });
        if parts.len() > MOST {
            self.say(format!("more than {MOST} boxes that move"));
            parts = parts.into_iter().take(MOST).collect();
        }
        let shown = |node: &&u32| !self.roots.contains_key(node);
        let shown: QuickSet<u32> = self.surfaces.keys().filter(shown).copied().collect();
        if shown == parts {
            return false;
        }
        shown.difference(&parts).for_each(|node| self.finish(*node));
        parts.difference(&shown).for_each(|node| self.begin(*node));
        self.changed();
        true
    }

    fn begin(&mut self, node: u32) {
        let same = self.ended.iter().position(|(was, _)| *was == node);
        let at = same.or((self.ended.len() > ENDED).then_some(0));
        let surface = match at {
            Some(at) => self.ended.remove(at).1,
            None => self.gpu.surface(),
        };
        self.surfaces.insert(node, surface);
    }

    fn finish(&mut self, node: u32) {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return;
        };
        // A worker can finish while this surface is absent. Its next draw asks again for what it needs.
        surface.asked.clear();
        self.ended.push((node, surface));
        if let Some(at) = self.ended.len().checked_sub(ENDED + 1) {
            self.gpu.clear(&mut self.ended[at].1);
        }
    }

    /// Draws what a surface shows, and the boxes in it that move. `at` is how far it is moved, in
    /// device pixels, but for turns and scales.
    fn show(
        &mut self,
        node: u32,
        at: [i32; 2],
        size: Size,
        ground: Option<[u8; 3]>,
        look: Look,
    ) -> bool {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return false;
        };
        self.update(node, &mut surface, look, size, at);
        let scrolled = self.scrolled(look.scale);
        let mut busy = false;
        if self.roots.contains_key(&node) || reaches(surface.extent, at, size) {
            if !self.roots.contains_key(&node) {
                surface.tiles.look_at(window(surface.extent, at, size));
            }
            let (wanted, more) = surface.draw(&mut self.gpu, size, ground, scrolled);
            self.ask(&mut surface, wanted);
            busy = more || !surface.asked.is_empty();
        } else {
            surface.skip();
        }
        let parts = surface.parts.clone();
        self.surfaces.insert(node, surface);
        for part in parts {
            let moved = self.moved(part.node);
            let by = moved.map_or([0; 2], |moved| moved.by);
            let fill = moved.map(|moved| moved.fill);
            let at = std::array::from_fn(|i| at[i] + part.offset[i] + by[i]);
            busy |= self.show(part.node, at, size, None, Look { fill, ..look });
        }
        busy
    }

    /// How far each scroller has moved its content, in device pixels.
    fn scrolled(&self, scale: f32) -> impl Fn(u32) -> [i32; 2] + use<> {
        let by = |by: &f32| -(by * scale).round() as i32;
        let all = self.scrolled.iter();
        let all: QuickMap<u32, [i32; 2]> =
            all.map(|(node, [x, y])| (*node, [by(x), by(y)])).collect();
        move |node| all.get(&node).copied().unwrap_or_default()
    }

    /// Asks for pictures. The host gives again what is missing, and has this drawn then.
    fn ask(&mut self, surface: &mut Surface, wanted: Vec<RasterKey>) {
        // The host draws a field when it shows.
        let wanted = wanted.into_iter().filter(|key| !self.fields.has(key));
        let wanted: Vec<RasterKey> = wanted.collect();
        let there = wanted.iter().filter(|key| self.workers.has(key));
        surface.asked.extend(there);
        self.workers.ask(wanted);
    }

    /// Reads and lowers a surface again if the scene or its look has changed.
    fn update(&mut self, node: u32, surface: &mut Surface, look: Look, size: Size, at: [i32; 2]) {
        if surface.changed {
            let others = self.surfaces.keys().copied().filter(|&other| other != PAGE);
            let others: Vec<_> = others.collect();
            let part = Part {
                top: (node != PAGE).then_some(node),
                apart: &others,
                ..Part::default()
            };
            let first = self.first.take();
            let first = first.filter(|_| node == PAGE && others.is_empty());
            match first.map_or_else(|| self.texts.read(&self.scene, part), Ok) {
                Ok(read) => surface.read = Some(read),
                Err(why) => self.say(why),
            }
            (surface.changed, surface.lowered) = (false, None);
        }
        let scrolled = |node: u32| {
            let by = self.scrolled.get(&node).copied().unwrap_or_default();
            by.map(|by| -(by * look.scale).round() as i32)
        };
        if surface.lowered != Some(look) || surface.tiles.lacks(size, at, &self.pictures, scrolled)
        {
            self.lower(node, surface, look);
        }
    }

    fn lower(&mut self, node: u32, surface: &mut Surface, look: Look) {
        surface.lowered = Some(look);
        let Some(read) = &surface.read else {
            return;
        };
        let mut clippers = read.clippers.clone();
        for clipper in &mut clippers {
            clipper.clip.0 += look.by[0];
            clipper.clip.1 += look.by[1];
        }
        for drawing in &read.display {
            if drawing.unread == Some(APART) {
                let around = drawing.faded.as_deref();
                let faded = std::iter::successors(around, |faded| faded.around.as_deref());
                self.faded.extend(faded.map(|faded| faded.node));
            }
        }
        let mut display = Cow::Borrowed(&read.display);
        if look.fields
            && display
                .iter()
                .any(|drawing| self.fields.holds(drawing.node))
        {
            let display = display.to_mut().iter_mut();
            self.fields.show(display, look.scale, &mut self.pictures);
        }
        let (pictures, vectors) = (&self.pictures, &self.vectors);
        if let Some(fill) = look.fill {
            let own = display.to_mut().iter_mut().filter(|it| it.node == node);
            for drawing in own {
                let paint = drawing.paint.get_or_insert_default();
                (paint.background_light, paint.background_dark) = (fill, fill);
            }
        }
        let (page, refused) = lower_rest(
            &display,
            &clippers,
            pictures,
            vectors,
            Manner {
                scheme: look.scheme,
                scale: look.scale,
                by: look.by,
                looks: &[],
            },
        );
        refused.into_iter().for_each(|why| self.say(why));
        if look.fields {
            self.fields.place(node, &page.images);
        }
        if let Err(why) = surface.tiles.show(&page) {
            self.say(why);
        }
        surface.extent = surface.tiles.extent();
    }

    /// What the last refresh shows of the page for 0, of a dialog, or of a box that moves in one, as
    /// [`Surface::shown`] writes it.
    pub fn shown(&self, node: u32) -> Vec<i32> {
        let surface = self.surfaces.get(&node);
        let Some((surface, look)) = surface.and_then(|it| Some((it, it.lowered?))) else {
            return vec![0; 4];
        };
        surface.shown(node, |node| {
            let (x, y, ..) = self.scene.window_frame(node).unwrap_or_default();
            [(x + look.by[0]) * look.scale, (y + look.by[1]) * look.scale]
        })
    }

    /// The textures that are gone, as [`Gpu::gone`] gives them.
    pub fn gone(&mut self) -> Vec<i32> {
        self.gpu.gone()
    }

    /// The memory of a tile's texture.
    pub fn tile(&self, texture: u32) -> Option<LayerMemory> {
        self.gpu.drawn.get(&texture).cloned()
    }

    /// Forgets the page or a dialog, whose view is gone.
    pub fn end(&mut self, top: u32) {
        self.roots.remove(&top);
        self.finish(top);
        self.changed();
    }

    /// Reads the scene again for what is shown at its next refresh.
    fn changed(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.changed = true;
        }
    }

    /// Lowers what is shown again at its next refresh.
    fn again(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.lowered = None;
        }
    }

    fn say(&mut self, why: String) {
        if !self.said.contains(&why) {
            log(&format!("The uniform renderer leaves this out: {why}"));
            self.said.insert(why);
        }
    }
}

/// Whether a box that is moved by `at` has a pixel in `clip`.
fn meets(extent: [i32; 4], at: [i32; 2], clip: [i32; 4]) -> bool {
    (0..2).all(|i| extent[i] + at[i] < clip[i + 2] && extent[i + 2] + at[i] > clip[i])
}

/// Whether a box that is moved is on the screen or less than one from it. A turn or a scale can take
/// it as far as its own size beyond its edges.
fn reaches(extent: [i32; 4], at: [i32; 2], size: Size) -> bool {
    let sides = [size.width, size.height].map(|side| side as i32);
    (0..2).all(|i| {
        let (from, to) = (extent[i] + at[i], extent[i + 2] + at[i]);
        let long = to - from;
        long > 0 && to + long > -sides[i] && from - long < 2 * sides[i]
    })
}

/// The left top of the screen in a surface that is moved, or of what the surface shows where that is
/// nearer.
fn window(extent: [i32; 4], at: [i32; 2], size: Size) -> [i32; 2] {
    let sides = [size.width, size.height].map(|side| side as i32);
    std::array::from_fn(|i| (-at[i]).clamp(extent[i], extent[i].max(extent[i + 2] - sides[i])))
}
