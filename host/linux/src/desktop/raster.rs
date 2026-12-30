//! A session shares a decoded image among the nodes that currently name it.
use super::*;
use cairo::{Context, Error, Format, ImageSurface, ImageSurfaceDataOwned, SurfacePattern};
use exact_core_engine::ImageNodeRow;
use exact_image_api::ImageSize;
use exact_plan::RegionKind;
use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::{atomic::Ordering::Relaxed, Arc, Mutex, Weak};

#[derive(Clone)]
enum Asset {
    Pixels(Arc<Decoded>),
    #[cfg(feature = "canvas-trial")]
    Canvas(Arc<api::Raster>),
    Illustration((f32, f32), vector::Graphic),
}

impl Asset {
    fn dimensions(&self) -> (f32, f32) {
        match self {
            Self::Pixels(p) => (p.natural.0 as f32, p.natural.1 as f32),
            #[cfg(feature = "canvas-trial")]
            Self::Canvas(p) => (p.width as f32, p.height as f32),
            Self::Illustration(size, _) => *size,
        }
    }
}

enum State {
    Pending(u64),
    Ready(Asset),
    Failed(String),
    /// A HEIC or AVIF that this computer cannot decode. Its place stays empty.
    Undecoded(String),
}

/// A file to decode again, and the box in device pixels that it was decoded for.
type Again = (Arc<Vec<u8>>, (u32, u32));

/// What became of a picture that was read or fetched.
pub(super) enum Loaded {
    /// The pixels, the upright size of the file they come from, and what a larger box needs
    /// when it would get more pixels.
    Ready(api::Raster, (u32, u32), Option<Again>),
    /// A file that the uniform renderer decodes, and its upright size.
    #[cfg(feature = "uniform")]
    File(Arc<Vec<u8>>, (u32, u32)),
    Failed(String),
    Undecoded(String),
    /// The box in device pixels that a reduced picture no longer covers.
    Small((u32, u32)),
}

impl Loaded {
    /// The file or the reply was not read.
    pub(super) fn failed() -> Self {
        Self::Failed(UNREAD.into())
    }
}

/// What `error` gets for a picture that no decoder saw.
const UNREAD: &str = "error";
/// The most bytes of files that a window keeps to decode again. It reads the others again.
const KEPT: usize = 32 * 1024 * 1024;
/// The most bytes of pixels that a window's pictures hold together.
const HELD: usize = 256 * 1024 * 1024;
/// How many pictures a window loads at once.
const LOADS: usize = 4;

#[derive(Clone)]
pub(super) struct Outcome {
    pub row: ImageNodeRow,
    pub generation: u32,
    /// The natural size of the picture, or why there is none.
    pub loaded: Result<(f32, f32), String>,
}

pub(super) fn deliver(
    engine: &mut exact_core_engine::CoreEngine,
    results: Vec<Outcome>,
) -> Result<(), String> {
    for event in results {
        let loaded = event
            .loaded
            .as_ref()
            .map(|size| *size)
            .map_err(String::as_str);
        engine.terminal_image_result(&event.row, event.generation, loaded)?;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Opening {
    fixed_tree: bool,
    scale: u32,
    conditional: HashMap<String, ((u32, u32), Arc<Vec<u8>>)>,
    aliases: HashMap<String, String>,
    pub(super) inputs: api::Images,
    items: HashMap<String, Arc<Decoded>>,
    /// The nodes of pictures in status items.
    #[cfg(feature = "tray")]
    icons: Vec<u32>,
}

impl From<api::Images> for Opening {
    fn from(mut inputs: api::Images) -> Self {
        let mut aliases = HashMap::new();
        if inputs.files.len() > 1 {
            let mut originals = std::collections::BTreeMap::new();
            for (path, bytes) in &inputs.files {
                if path.starts_with("symbol:")
                    || api::svg(path)
                    || inputs.natural.contains_key(path)
                {
                    continue;
                }
                let first = originals.entry((bytes.len(), bytes)).or_insert(path);
                if *first != path {
                    aliases.insert(path.clone(), (*first).clone());
                }
            }
            for path in aliases.keys() {
                inputs.files.remove(path);
            }
        }
        Self {
            inputs,
            aliases,
            ..Self::default()
        }
    }
}

impl Opening {
    /// The page's paint takes the pixels of a photograph, so the cache keeps a
    /// status item's own photograph under another name.
    fn source<'a>(&self, row: &'a ImageNodeRow) -> Name<'a> {
        #[cfg(feature = "tray")]
        if self.icons.contains(&row.node) {
            return format!("{ICON}{}", raster_key(&self.aliases, &row.source)).into();
        }
        row.source.as_str().into()
    }

    pub(super) fn prepare(images: api::Images, plan: &exact_plan::Plan, scale: i32) -> Self {
        use exact_core_plan::{direct, literal_value};
        use exact_plan::{BindingKind, BindingsRow, Opcode, StrId};
        use exact_schema::{PropId, StyleId};

        let mut opening = Self::from(images);
        opening.scale = scale.max(1) as u32;
        if cfg!(feature = "uniform") {
            return opening;
        }
        // A command window can revoke its entire cache and restart.
        let single =
            !cfg!(feature = "commands") && plan.router.is_none() && plan.component_uses.is_empty();
        opening.fixed_tree = single && plan.regions.is_empty();
        let inputs = &mut opening.inputs;
        if scale != 1 || inputs.files.is_empty() {
            return opening;
        }
        // A second use can need the original at another size immediately.
        let image =
            |b: &BindingsRow| b.kind == BindingKind::Prop && b.id == PropId::ImageSource as u16;
        let stand_in = |b: &BindingsRow| {
            b.kind == BindingKind::Prop && b.id == PropId::ImagePlaceholder as u16
        };
        let path = |b: BindingsRow| Some(plan.str(StrId(direct(plan.code(b.expr), Opcode::Str)?)));
        let mut seen = std::collections::HashSet::new();
        let repeated = plan.regions.iter().any(|r| r.kind == RegionKind::Each);
        let unique = single
            && !repeated
            && opening.aliases.is_empty()
            && plan
                .bindings
                .iter()
                .filter(|b| image(b) || stand_in(b))
                .all(|b| path(b).is_some_and(|p| inputs.files.contains_key(p) && seen.insert(p)));

        // The paint can still get a different allocation, scale, transform or fit.
        let thumbnail = |node: exact_plan::NodesRow| {
            let bindings = || node.bindings.iter().map(|id| plan.binding(id));
            let path = path(bindings().find(image)?)?;
            let side = |key: StyleId| {
                let b = bindings().find(|b| b.kind == BindingKind::Style && b.id == key as u16)?;
                let n = literal_value(plan, &b)?.as_number()?;
                (n > 0. && n.fract() == 0.).then_some(n as u32)
            };
            let (w, h) = (side(StyleId::Width)?, side(StyleId::Height)?);
            let plain = unique && bindings().filter(|b| b.kind == BindingKind::Style).count() == 2;
            if node.arm.is_some() {
                let baked = !api::svg(path)
                    && !path.starts_with("symbol:")
                    && !api::heif(inputs.files.get(path)?);
                let whole = !inputs.natural.contains_key(path);
                if plain && baked && whole {
                    let bytes = inputs.files.remove(path)?;
                    opening
                        .conditional
                        .insert(path.to_owned(), ((w, h), Arc::new(bytes)));
                }
                return None;
            }
            let pixels = inputs.take_initial_pixels(path, Some((w, h)), prepare)?;
            let png = opening.fixed_tree && plain && inputs.files[path].len() < pixels.2.len() / 2;
            let image = Decoded::native(pixels, inputs.natural.get(path));
            let item = image.prepare(Pattern::default(), w as i32, h as i32, png)?;
            Some((path.to_owned(), item))
        };
        opening.items = plan.nodes.iter().filter_map(thumbnail).collect();
        opening
    }
}

pub(super) struct Cache {
    opening: Opening,
    notified: HashMap<u32, Outcome>,
    #[cfg(feature = "commands")]
    imports: forms::files::Store,
    current: HashMap<String, State>,
    displayed: HashMap<(u32, u32), String>,
    events: Sender<Action>,
    serial: u64,
    pending: usize,
    /// Reduced pictures whose box outgrew them, with that box, and their loads under way.
    small: HashMap<String, (u32, u32)>,
    growing: HashMap<String, u64>,
    /// The nodes of pictures that can be shown larger than their box.
    enlarged: HashSet<u32>,
    codec: heif::Codec,
}

pub(super) struct Photo {
    asset: Option<Asset>,
    pub(super) failed: bool,
    fit: u32,
}

#[cfg(feature = "tray")]
type Name<'a> = std::borrow::Cow<'a, str>;
#[cfg(not(feature = "tray"))]
type Name<'a> = &'a str;

/// No source starts with this.
pub(super) const ICON: char = '\0';

// Alias only the stored pixels. Nodes and results keep the source from the plan.
fn raster_key<'a>(aliases: &'a HashMap<String, String>, source: &'a str) -> &'a str {
    aliases.get(source).map_or(source, String::as_str)
}

/// The source that `row` shows until its own picture is ready, or an empty one.
fn stand_in<'a>(scene: &'a exact_scene::Snapshot, row: &ImageNodeRow) -> &'a str {
    let row = scene.row::<exact_scene::ImageStandIn>(row.node);
    row.map_or("", |(_, source)| source)
}

impl Cache {
    pub fn new(inputs: impl Into<Opening>, events: Sender<Action>) -> Self {
        Self {
            #[cfg(feature = "commands")]
            imports: Default::default(),
            opening: inputs.into(),
            notified: HashMap::new(),
            current: HashMap::new(),
            displayed: HashMap::new(),
            events,
            serial: 0,
            pending: 0,
            small: HashMap::new(),
            growing: HashMap::new(),
            enlarged: HashSet::new(),
            codec: Default::default(),
        }
    }

    #[cfg(test)]
    pub fn with_codec(
        inputs: impl Into<Opening>,
        events: Sender<Action>,
        codec: heif::Codec,
    ) -> Self {
        Self {
            codec,
            ..Self::new(inputs, events)
        }
    }

    #[cfg(feature = "tray")]
    pub fn icons<'a>(&mut self, nodes: impl Iterator<Item = &'a u32>) {
        self.opening.icons.clear();
        self.opening.icons.extend(nodes);
    }

    #[cfg(feature = "commands")]
    pub fn import(
        &mut self,
        job: forms::files::Request,
        port: Option<&windows::Port>,
        host: &mut impl backend::Backend,
    ) -> Result<bool, String> {
        self.imports.handle(job, &self.events, port, host)
    }

    #[cfg(feature = "commands")]
    pub fn revoke(&mut self, host: &impl backend::Backend) {
        self.imports.revoke(host);
        // Keep serials and the in-flight count until old callbacks retire.
        self.current.clear();
        self.small.clear();
        self.growing.clear();
        self.notified.clear();
        self.displayed.clear();
    }

    pub fn outcomes(
        &mut self,
        scene: &exact_scene::Snapshot,
        rows: &[ImageNodeRow],
        drawings: &HashMap<u32, vector::Graphic>,
        symbol: f32,
    ) -> Vec<Outcome> {
        let mut next = HashMap::new();
        let mut changes = Vec::new();
        for row in rows.iter().filter(|row| row.observes_result) {
            let Some(item) = scene.item(row.node) else {
                continue;
            };
            let generation = item.node.generation;
            let loaded = if row.kind == 2 {
                match drawings.contains_key(&row.node) {
                    true => Ok((symbol, symbol)),
                    false => Err(UNREAD.to_owned()),
                }
            } else {
                let source = self.opening.source(row);
                match self.current.get(raster_key(&self.opening.aliases, &source)) {
                    Some(State::Ready(image)) => Ok(image.dimensions()),
                    Some(State::Failed(e) | State::Undecoded(e)) => Err(e.clone()),
                    _ => continue,
                }
            };
            let prior = self.notified.remove(&row.node).filter(|old| {
                old.generation == generation
                    && old.row.kind == row.kind
                    && old.row.source == row.source
            });
            let result = prior.unwrap_or_else(|| {
                let outcome = Outcome {
                    row: row.clone(),
                    generation,
                    loaded: loaded.clone(),
                };
                changes.push(outcome.clone());
                outcome
            });
            next.insert(row.node, result);
        }
        self.notified = next;
        changes
    }

    pub fn finish(&mut self, url: String, serial: u64, image: Loaded) {
        if let Loaded::Small(cover) = image {
            // A page that moved on has another picture there, or none.
            if let Some(State::Ready(Asset::Pixels(p))) = self.current.get(&url) {
                if p.larger.as_ref().is_some_and(|l| l.serial == serial) {
                    self.small.insert(url, cover);
                }
            }
            return;
        }
        self.pending -= 1;
        if self.growing.get(&url) == Some(&serial) {
            self.growing.remove(&url);
            // The limits of the window do not count the picture that this one replaces.
            let Some(mut state) = self.current.remove(&url) else {
                return;
            };
            if let (State::Ready(_), Loaded::Ready(raster, natural, again)) = (&state, image) {
                let grown = self.remote(&url, serial, raster, natural, again);
                if matches!(grown, State::Ready(_)) {
                    state = grown;
                }
            }
            self.current.insert(url, state);
            return;
        }
        if matches!(self.current.get(&url),Some(State::Pending(s)) if *s==serial) {
            let state = match image {
                Loaded::Ready(raster, natural, again) => {
                    self.remote(&url, serial, raster, natural, again)
                }
                #[cfg(feature = "uniform")]
                Loaded::File(file, natural) => encoded(file, natural),
                Loaded::Failed(error) => State::Failed(error),
                Loaded::Undecoded(error) => State::Undecoded(error),
                Loaded::Small(_) => return,
            };
            self.current.insert(url, state);
        }
    }

    fn remote(
        &self,
        url: &str,
        serial: u64,
        raster: api::Raster,
        natural: (u32, u32),
        again: Option<Again>,
    ) -> State {
        let kept = self.current.values().map(|state| match state {
            State::Ready(Asset::Pixels(p)) => p.file().map_or(0, |file| file.len()),
            _ => 0,
        });
        let kept = kept.sum::<usize>();
        let larger = again.map(|(file, cover)| Larger {
            source: url.to_owned(),
            serial,
            cover,
            file: Some(file).filter(|file| kept + file.len() <= KEPT),
            events: self.events.clone(),
            asked: false.into(),
        });
        let pixels = (raster.width, raster.height, prepare(raster.rgba));
        self.decoded(Some(Decoded::sized(pixels, natural, larger)))
    }

    fn decoded(&self, image: Option<Arc<Decoded>>) -> State {
        let held = self.current.values().fold(0, |sum, state| match state {
            State::Ready(Asset::Pixels(p)) => sum + p.bytes,
            _ => sum,
        });
        match image {
            Some(p) if held + p.bytes <= HELD => State::Ready(Asset::Pixels(p)),
            Some(_) => State::Failed("the window's pictures need more than 256 MiB".into()),
            None => State::Failed("the picture is damaged".into()),
        }
    }

    fn permits(&self, url: &str) -> bool {
        #[cfg(feature = "providers")]
        if api::own_file(url) {
            return self.opening.inputs.folder.is_some();
        }
        #[cfg(feature = "clipboard-paste")]
        if self.pasted(url).is_some() {
            return true;
        }
        #[cfg(feature = "commands")]
        if url.starts_with("app:/") {
            return self.imports.previews.contains_key(url);
        }
        url.starts_with(api::SOURCE_PICTURE) || self.opening.inputs.permits(url)
    }

    /// The window's pasted pictures, if `url` names one.
    #[cfg(feature = "clipboard-paste")]
    fn pasted(&self, url: &str) -> Option<&api::pasted::Pasted> {
        let pasted = self.opening.inputs.pasted.as_ref()?;
        pasted.holds(url).then_some(pasted)
    }

    /// Load `url` for a box of `cover` device pixels, or load it again for a larger box.
    fn start(
        &mut self,
        http: &impl Http,
        url: &str,
        cover: (u32, u32),
        scratch: &mut Option<ImageSurface>,
    ) {
        let key = raster_key(&self.opening.aliases, url);
        let grown = self.small.get(key).copied();
        if self.current.contains_key(key) && grown.is_none() {
            return;
        }
        let own = key.strip_prefix(ICON).filter(|_| cfg!(feature = "tray"));
        let url = own.unwrap_or(key);
        let prepared = own.is_none().then(|| self.opening.items.remove(url));
        let initial = prepared.flatten().or_else(|| {
            self.opening
                .inputs
                .take_initial_pixels(url, None, prepare)
                .map(|pixels| Decoded::native(pixels, self.opening.inputs.natural.get(url)))
        });
        let packaged = self.opening.inputs.files.get(url);
        #[cfg(feature = "uniform")]
        let whole = packaged.filter(|file| !api::svg(url) && !api::heif(file));
        #[cfg(feature = "uniform")]
        if let Some(file) = whole {
            let natural = self.opening.inputs.natural.get(url).copied();
            let natural = natural.map_or_else(|| api::still_size(file), Ok);
            let state = match natural {
                Ok(natural) => encoded(Arc::new(file.clone()), natural),
                Err(error) => State::Failed(error),
            };
            self.current.insert(key.to_owned(), state);
            return;
        }
        let state = if let Some(image) = initial {
            let state = self.decoded(Some(image));
            if let (true, State::Ready(Asset::Pixels(p))) = (self.opening.fixed_tree, &state) {
                let bytes = self.opening.inputs.files.remove(url);
                if matches!(*p.ready.lock().unwrap(), Some((_, _, true))) {
                    *p.pixels.lock().unwrap() = bytes;
                }
            }
            state
        } else if let Some((fit, bytes)) = self.opening.conditional.get(url) {
            let small = Decoded::conditional(bytes, *fit, scratch);
            self.decoded(small.or_else(|| Decoded::installed(bytes, None)))
        } else if let Some(data) = packaged.filter(|data| !api::heif(data)) {
            if api::svg(url) {
                match api::illustration(data) {
                    Ok((size, record)) => {
                        let graphic = vector::Graphic::illustration(record);
                        State::Ready(Asset::Illustration(size, graphic))
                    }
                    Err(error) => State::Failed(error),
                }
            } else {
                self.decoded(Decoded::installed(
                    data,
                    self.opening.inputs.natural.get(url),
                ))
            }
        } else if packaged.is_some() || self.permits(url) {
            if self.pending >= LOADS {
                return;
            }
            self.serial += 1;
            let serial = self.serial;
            let load = heif::Load {
                source: key.to_owned(),
                serial,
                cover: grown.unwrap_or(cover),
                #[cfg(feature = "providers")]
                decoder: self
                    .opening
                    .inputs
                    .folder
                    .as_ref()
                    .and_then(|files| files.decoder(url)),
                codec: self.codec.clone(),
                events: self.events.clone(),
            };
            let held = packaged.cloned().map(|bytes| {
                let read: heif::Read = Box::new(move || Some(Arc::new(bytes)));
                (api::PACKAGED_EDGE, read)
            });
            let held = held.or_else(|| {
                let State::Ready(Asset::Pixels(p)) = self.current.get(key)? else {
                    return None;
                };
                let file = p.file()?.clone();
                let read: heif::Read = Box::new(move || Some(file));
                Some((heif::EDGE, read))
            });
            #[cfg(feature = "commands")]
            let held = held.or_else(|| {
                let preview = self.imports.previews.get(url)?.clone();
                Some((
                    heif::EDGE,
                    Box::new(move || preview.read().map(Arc::new)) as _,
                ))
            });
            #[cfg(feature = "clipboard-paste")]
            let held = held.or_else(|| {
                let (pasted, source) = (self.pasted(url)?.clone(), url.to_owned());
                let most = api::STILL_BYTES as u64 + 1;
                let read = move || pasted.read(&source, most).map(Arc::new);
                Some((api::PACKAGED_EDGE, Box::new(read) as _))
            });
            #[cfg(feature = "reads")]
            let held = held.or_else(|| {
                let file = http.pictures()?.get(url)?;
                Some((heif::EDGE, Box::new(move || Some(file)) as heif::Read))
            });
            #[cfg(feature = "providers")]
            let held = held.or_else(|| {
                let folder = self.opening.inputs.folder.as_ref()?.root.clone();
                let source = api::own_file(url).then(|| url.to_owned())?;
                let read = move || {
                    let file = saved(&folder, &source);
                    file.inspect_err(|e| eprintln!("Linux cannot show {source}: {e}"))
                        .map(Arc::new)
                        .ok()
                };
                Some((api::PACKAGED_EDGE, Box::new(read) as _))
            });
            let started = match held {
                Some((edge, read)) => load.spawn(edge, read),
                None => http.image(url.to_owned(), Box::new(move |bytes| load.fetched(bytes))),
            };
            self.pending += usize::from(started);
            if grown.is_some() {
                self.small.remove(key);
                if started {
                    self.growing.insert(key.to_owned(), serial);
                }
                return;
            }
            if started {
                State::Pending(serial)
            } else {
                State::Failed(UNREAD.into())
            }
        } else {
            State::Failed(UNREAD.into())
        };
        self.current.insert(key.to_owned(), state);
    }

    /// The file of the picture that `source` names, and its upright size.
    #[cfg(feature = "uniform")]
    pub fn file(&self, source: &str) -> Option<(&Arc<Vec<u8>>, (u32, u32))> {
        let State::Ready(Asset::Pixels(p)) = self
            .current
            .get(raster_key(&self.opening.aliases, source))?
        else {
            return None;
        };
        Some((p.encoded.as_ref()?, p.natural))
    }

    /// Whether `row` shows the picture of `url`, or that stands in for its own.
    pub fn uses(&self, scene: &exact_scene::Snapshot, row: &ImageNodeRow, url: &str) -> bool {
        let is = |source: &str| raster_key(&self.opening.aliases, source) == url;
        is(&self.opening.source(row)) || is(stand_in(scene, row))
    }

    /// Finds the pictures that a gesture or a transform can show larger than their box. They
    /// keep every pixel.
    pub fn enlarge(&mut self, surface: &backend::Surface<'_>, rows: &[ImageNodeRow]) {
        let (scene, companion) = (surface.view.snapshot, surface.view.companion);
        let enlarges = |&node: &u32| {
            companion.nodes.get(&node).is_some_and(|meta| {
                meta.has_gesture
                    || meta.motion.as_ref().is_some_and(|motion| {
                        motion.animation.is_some() || motion.scale.iter().any(|s| s.abs() > 1.)
                    })
            })
        };
        let above = |&node: &u32| scene.parent(node);
        let grows = |row: &&ImageNodeRow| {
            std::iter::successors(Some(row.node), above).any(|node| enlarges(&node))
        };
        self.enlarged = rows.iter().filter(grows).map(|row| row.node).collect();
    }

    /// Whether the picture of `row` itself is ready.
    fn shows(&self, row: &ImageNodeRow) -> bool {
        let source = self.opening.source(row);
        let key = raster_key(&self.opening.aliases, &source);
        matches!(self.current.get(key), Some(State::Ready(_)))
    }

    /// Loads the picture of `row`, and what stands in for it until then.
    fn ask(
        &mut self,
        http: &impl Http,
        scene: &exact_scene::Snapshot,
        row: &ImageNodeRow,
        scratch: &mut Option<ImageSurface>,
    ) {
        let Some(item) = scene.item(row.node) else {
            return;
        };
        let source = self.opening.source(row);
        let device = |n: f32| (n * self.opening.scale.max(1) as f32).ceil() as i32;
        let size = (device(item.node.width), device(item.node.height));
        // The desktop shows an icon of the app at sizes of its own.
        let fit = if self.enlarged.contains(&row.node) || source.starts_with(ICON) {
            NONE
        } else {
            row.fit
        };
        let cover = needed(fit, size);
        let shown = self.current.get(raster_key(&self.opening.aliases, &source));
        if let (NONE, Some(State::Ready(Asset::Pixels(p)))) = (fit, shown) {
            p.covers(fit, size);
        }
        self.start(http, &source, cover, scratch);
        let stand_in = stand_in(scene, row);
        if !stand_in.is_empty() && !self.shows(row) {
            self.start(http, stand_in, cover, scratch);
        }
    }

    /// Whether pictures are on their way.
    pub fn loads(&self) -> bool {
        self.pending > 0
    }

    /// Loads the next pictures of the scene that waited for others.
    pub fn load(&mut self, http: &impl Http, scene: &exact_scene::Snapshot, rows: &[ImageNodeRow]) {
        for row in rows.iter().filter(|row| row.kind != 2) {
            if self.pending >= LOADS {
                return;
            }
            self.ask(http, scene, row, &mut None);
        }
    }

    pub fn resolve(
        &mut self,
        http: &impl Http,
        scene: &exact_scene::Snapshot,
        rows: &[ImageNodeRow],
        symbol: f32,
    ) -> (HashMap<u32, Photo>, Vec<ImageSize>) {
        let mut held = rows
            .iter()
            .map(|row| -> Name {
                #[cfg(feature = "tray")]
                if self.opening.icons.contains(&row.node) {
                    return self.opening.source(row);
                }
                raster_key(&self.opening.aliases, &row.source).into()
            })
            .collect::<HashSet<_>>();
        self.displayed.retain(|&(node, generation), _| {
            scene
                .item(node)
                .is_some_and(|it| it.node.generation == generation)
        });
        for row in rows.iter().filter(|row| !self.shows(row)) {
            held.insert(raster_key(&self.opening.aliases, stand_in(scene, row)).into());
        }
        held.extend(self.displayed.values().map(|url| Name::from(url.as_str())));
        self.current.retain(|url, _| held.contains(url.as_str()));
        self.small.retain(|url, _| held.contains(url.as_str()));
        self.growing.retain(|url, _| held.contains(url.as_str()));
        let mut displayed = HashMap::new();
        let mut photos = HashMap::new();
        let mut sizes = Vec::new();
        let mut scratch = None;
        let mut retired = Vec::new();
        for row in rows {
            let Some(item) = scene.item(row.node) else {
                continue;
            };
            let (width, height) = if row.kind == 2 {
                (symbol, symbol)
            } else {
                self.ask(http, scene, row, &mut scratch);
                let stand_in = stand_in(scene, row);
                let source = self.opening.source(row);
                let source = raster_key(&self.opening.aliases, &source);
                let state = self.current.get(source);
                let key = (row.node, item.node.generation);
                // Keep the last good picture while its replacement is pending
                // or failed. Never report its dimensions for a different URL.
                let mut ready = |url: &str| {
                    let State::Ready(image) = self.current.get(url)? else {
                        return None;
                    };
                    displayed.insert(key, url.to_owned());
                    Some(image.clone())
                };
                let asset = ready(source)
                    .or_else(|| ready(raster_key(&self.opening.aliases, stand_in)))
                    .or_else(|| {
                        let last = self.displayed.get(&key)?;
                        // Only a replacement on its way keeps a source's picture on screen.
                        let waiting = matches!(state, None | Some(State::Pending(_)));
                        if last.starts_with(api::SOURCE_PICTURE) && !waiting {
                            retired.push(last.clone());
                            return None;
                        }
                        ready(last)
                    });
                photos.insert(
                    row.node,
                    Photo {
                        asset,
                        failed: matches!(state, Some(State::Failed(_))),
                        fit: row.fit,
                    },
                );
                let Some(State::Ready(image)) = state else {
                    continue;
                };
                image.dimensions()
            };
            sizes.push(ImageSize {
                node: row.node,
                generation: item.node.generation,
                session: scene.header.session,
                revision: scene.header.revision,
                source: row.source.clone(),
                width,
                height,
            });
        }
        self.opening.inputs.finish_initial();
        self.opening.items = HashMap::new();
        self.displayed = displayed;
        for url in retired {
            if rows.iter().all(|row| row.source != url) {
                self.current.remove(&url);
            }
        }
        (photos, sizes)
    }
}

/// Read a picture that a module of the app saved in `folder`.
#[cfg(feature = "providers")]
fn saved(folder: &std::path::Path, source: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = exact_fs::open_data_file(folder, source).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    // The decoder refuses a file above its limit.
    file.take(api::STILL_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

#[cfg(feature = "uniform")]
fn encoded(file: Arc<Vec<u8>>, natural: (u32, u32)) -> State {
    State::Ready(Asset::Pixels(Arc::new(Decoded {
        width: natural.0,
        height: natural.1,
        natural,
        encoded: Some(file),
        ..Decoded::default()
    })))
}

/// `object-fit: none`, which draws the file at its own size.
const NONE: u32 = 4;

/// The pixels of a file that a box of `w` by `h` device pixels can show.
fn needed(fit: u32, (w, h): (i32, i32)) -> (u32, u32) {
    match fit {
        NONE => (u32::MAX, u32::MAX),
        _ => (w.max(0) as u32, h.max(0) as u32),
    }
}

fn prepare(mut data: Vec<u8>) -> Vec<u8> {
    let pixels = data.as_chunks_mut::<4>().0;
    // One transparent pixel should only slow down the nearby pixels.
    for block in pixels.chunks_mut(256) {
        if block.iter().all(|p| p[3] == 255) {
            for pixel in block {
                let [r, g, b, _] = *pixel;
                *pixel = api::Raster::opaque_pixel([r, g, b]);
            }
        } else {
            for pixel in block {
                let [r, g, b, a] = *pixel;
                let scale = |channel: u8| {
                    // Rounded division by 255 for an eight-bit channel product.
                    let t = u16::from(channel) * u16::from(a) + 128;
                    ((t + (t >> 8)) >> 8) as u8
                };
                *pixel = u32::from_be_bytes([a, scale(r), scale(g), scale(b)]).to_ne_bytes();
            }
        }
    }
    data
}

type Prepared = (Option<ImageSurfaceDataOwned>, ImageSurfaceDataOwned, bool);

#[derive(Default)]
struct Decoded {
    width: u32,
    height: u32,
    /// The size of the file, which can be larger than its reduced pixels.
    natural: (u32, u32),
    bytes: usize,
    pixels: Mutex<Option<Vec<u8>>>,
    encoded: Option<Arc<Vec<u8>>>,
    ready: Mutex<Option<Prepared>>,
    larger: Option<Larger>,
}

/// How a reduced picture asks for more pixels when it is painted in a larger box.
struct Larger {
    source: String,
    serial: u64,
    /// The box that the pixels were made for. A module's decoder can leave a side shorter.
    cover: (u32, u32),
    file: Option<Arc<Vec<u8>>>,
    events: Sender<Action>,
    asked: std::sync::atomic::AtomicBool,
}

#[derive(Default)]
struct Pattern {
    preview: Cell<Option<ImageSurface>>,
    original: OnceCell<Result<SurfacePattern, Error>>,
    small: OnceCell<Result<ImageSurface, Error>>,
}

impl Decoded {
    fn installed(data: &[u8], natural: Option<&(u32, u32)>) -> Option<Arc<Self>> {
        api::png_pixels(data, api::Raster::opaque_pixel, prepare)
            .ok()
            .map(|pixels| Self::native(pixels, natural))
    }

    #[cfg(test)]
    fn new(p: api::Raster) -> Arc<Self> {
        Self::native((p.width, p.height, prepare(p.rgba)), None)
    }

    /// Without `natural` the file has the size of its pixels.
    fn native(pixels: (u32, u32, Vec<u8>), natural: Option<&(u32, u32)>) -> Arc<Self> {
        let natural = natural.copied().unwrap_or((pixels.0, pixels.1));
        Self::sized(pixels, natural, None)
    }

    fn sized(
        (width, height, data): (u32, u32, Vec<u8>),
        natural: (u32, u32),
        larger: Option<Larger>,
    ) -> Arc<Self> {
        Arc::new(Self {
            width,
            height,
            natural,
            bytes: data.len(),
            pixels: Mutex::new(Some(data)),
            larger,
            ..Self::default()
        })
    }

    fn file(&self) -> Option<&Arc<Vec<u8>>> {
        self.larger.as_ref()?.file.as_ref()
    }

    /// Ask once for the pixels that a box of this size needs.
    fn covers(&self, fit: u32, size: (i32, i32)) {
        let Some(larger) = &self.larger else { return };
        let (w, h) = needed(fit, size);
        let small = w > self.width.max(larger.cover.0) || h > self.height.max(larger.cover.1);
        if small && !larger.asked.swap(true, Relaxed) {
            let event = Action::Image(larger.source.clone(), larger.serial, Loaded::Small((w, h)));
            let _ = larger.events.send(event);
        }
    }

    #[cfg(feature = "tray")]
    fn copy(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            natural: self.natural,
            bytes: self.bytes,
            pixels: Mutex::new(self.pixels.lock().unwrap().clone()),
            ..Self::default()
        }
    }

    // Return working pixels and mounted thumbnails to the kernel at last use.
    fn temporary(w: i32, h: i32) -> Result<ImageSurface, Error> {
        let bytes =
            memmap2::MmapMut::map_anon((w * h * 4) as usize).map_err(|_| Error::NoMemory)?;
        ImageSurface::create_for_data(bytes, Format::ARgb32, w, h, 4 * w)
    }

    fn conditional(
        data: &Arc<Vec<u8>>,
        (w, h): (u32, u32),
        scratch: &mut Option<ImageSurface>,
    ) -> Option<Arc<Self>> {
        let mut reader = api::Raster::rgb_rows(data, w, h)?;
        let (width, height) = (reader.info().width, reader.info().height);
        let bytes = (width * height * 4) as usize;
        if bytes < 1024 * 1024 || data.len() >= bytes / 2 {
            return None;
        }
        // Keep one full-size working surface for this resolution pass.
        let shape = (width as i32, height as i32);
        if scratch.as_ref().map(|s| (s.width(), s.height())) != Some(shape) {
            *scratch = Some(Self::temporary(shape.0, shape.1).ok()?);
        }
        let full = scratch.as_mut()?;
        let stride = full.stride() as usize;
        for line in full.data().ok()?.chunks_exact_mut(stride) {
            let row = reader.next_row().ok()??;
            let rgb = row.data().as_chunks::<3>().0;
            if rgb.len() != width as usize {
                return None;
            }
            for (pixel, &source) in line.as_chunks_mut::<4>().0.iter_mut().zip(rgb) {
                *pixel = api::Raster::opaque_pixel(source);
            }
        }
        if reader.next_row().ok()?.is_some() {
            return None;
        }
        reader.finish().ok()?;
        let source = Pattern::default();
        source.original.set(padded(full)).ok()?;
        let image = Self {
            width,
            height,
            natural: (width, height),
            bytes,
            encoded: Some(data.clone()),
            ..Self::default()
        };
        Arc::new(image).prepare(source, w as i32, h as i32, true)
    }

    // Only exclusively owned buffers cross threads. A failed preparation leaves
    // the encoded file in the catalogue for normal decoding.
    fn prepare(self: Arc<Self>, source: Pattern, w: i32, h: i32, png: bool) -> Option<Arc<Self>> {
        let small = self.reduce(&source, w, h).ok()?.take_data().ok()?;
        let full = if self.encoded.is_some() {
            None
        } else {
            let original = source.original.into_inner()?.ok()?.surface().ok()?;
            Some(ImageSurface::try_from(original).ok()?.take_data().ok()?)
        };
        *self.ready.lock().unwrap() = Some((full, small, png));
        Some(self)
    }

    fn pattern(&self, (w, h): (i32, i32)) -> Rc<Pattern> {
        let mut source = Pattern::default();
        if let Some((full, small, png)) = self.ready.lock().unwrap().take() {
            let small = small.into_inner();
            if let Some(full) = full {
                let _ = source.original.set(padded(&full.into_inner()));
                if png {
                    // The first allocation may differ from the prepared size.
                    let size = (small.width(), small.height());
                    if (w, h) != size && self.fits(w, h, size.0 * size.1) {
                        let _ = source.small.set(self.reduce(&source, w, h));
                    }
                    source.original.take();
                }
            }
            source.preview.set(Some(small));
        }
        Rc::new(source)
    }

    fn reduce(&self, source: &Pattern, w: i32, h: i32) -> Result<ImageSurface, Error> {
        let surface = if self.encoded.is_some() {
            Self::temporary(w, h)?
        } else {
            ImageSurface::create(Format::ARgb32, w, h)?
        };
        let scaled = Context::new(&surface)?;
        let (w, h) = (f64::from(w), f64::from(h));
        // Only the outer ring can sample beyond the original. Avoid the
        // padding check per sample where it pays for a second draw.
        let split = w >= 32. && h >= 32.;
        let inside = || scaled.rectangle(1., 1., w - 2., h - 2.);
        if split {
            scaled.rectangle(0., 0., w, h);
            inside();
            scaled.set_fill_rule(cairo::FillRule::EvenOdd);
            scaled.clip();
        }
        scaled.scale(w / f64::from(self.width), h / f64::from(self.height));
        let original = self.paint(&scaled, source)?;
        if split {
            scaled.reset_clip();
            scaled.set_source_surface(original.surface()?, 0., 0.)?;
            scaled.identity_matrix();
            inside();
            scaled.fill()?;
        }
        Ok(surface)
    }

    fn fits(&self, w: i32, h: i32, occupied: i32) -> bool {
        w > 0
            && h > 0
            && w as u32 <= self.width / 4
            && h as u32 <= self.height / 4
            && (occupied + w * h) as u32 <= self.width * self.height / 16
    }

    fn thumbnail(
        &self,
        source: &Pattern,
        cr: &Context,
        (w, h): (i32, i32),
        bounds: [f64; 4],
    ) -> bool {
        if !self.fits(w, h, 0)
            || bounds != [0., 0., f64::from(w), f64::from(h)]
            || cr.matrix() != cairo::Matrix::identity()
            || cr.target().device_scale() != (1., 1.)
        {
            return false;
        }
        let fits = |s: &ImageSurface| (s.width(), s.height()) == (w, h);
        let room = |s: &ImageSurface| self.fits(w, h, s.width() * s.height());
        let mut second = source.preview.take();
        let first = source.small.get_or_init(|| {
            if let Some(image) = second.take_if(|s| fits(s)) {
                return Ok(image);
            }
            second.take_if(|s| !room(s));
            self.reduce(source, w, h)
        });
        if second.is_none() && first.as_ref().is_ok_and(|s| !fits(s) && room(s)) {
            second = self.reduce(source, w, h).ok();
        }
        let paint = |s: &ImageSurface| cr.set_source_surface(s, 0., 0.).and_then(|_| cr.paint());
        let hit = first.iter().chain(second.iter()).find(|s| fits(s));
        let painted = hit.is_some_and(|s| paint(s).is_ok());
        source.preview.set(second);
        painted
    }

    /// Paint in the coordinates of the file, whose pixels can be fewer.
    fn paint_natural(&self, cr: &Context, source: &Pattern) -> Result<(), Error> {
        cr.scale(
            f64::from(self.natural.0) / f64::from(self.width),
            f64::from(self.natural.1) / f64::from(self.height),
        );
        self.paint(cr, source).map(|_| ())
    }

    fn paint<'a>(&self, cr: &Context, source: &'a Pattern) -> Result<&'a SurfacePattern, Error> {
        paint_pixels(cr, source, self.width, self.height, || {
            let mut bytes = self.pixels.lock().unwrap().take();
            if let Some(pixels) = bytes.take_if(|p| p.len() == self.bytes) {
                return pixels;
            }
            let png = self.encoded.as_deref().or(bytes.as_ref()).unwrap();
            api::png_pixels(png, api::Raster::opaque_pixel, prepare)
                .expect("checked installed PNG")
                .2
        })
    }
}

/// Mark where a picture that could not load belongs.
pub(super) fn broken(cr: &cairo::Context) {
    cr.rectangle(1., 1., 14., 12.);
    cr.move_to(1., 13.);
    cr.line_to(15., 1.);
    let _ = cr.stroke();
}

pub(super) fn rgba(colour: u32) -> gdk::RGBA {
    let [r, g, b, a] = colour.to_be_bytes().map(|v| f32::from(v) / 255.);
    gdk::RGBA::new(r, g, b, a)
}

pub(super) fn fill(snapshot: &gtk4::Snapshot, rect: crate::Rect, colour: u32) {
    if colour & 255 != 0 {
        snapshot.append_color(
            &rgba(colour),
            &graphene::Rect::new(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32),
        );
    }
}

// GTK owns these resources in one window. Weak image references keep
// pattern keys unique without keeping the decoded pixels live.
#[derive(Default)]
pub(super) struct Sources {
    images: HashMap<*const Decoded, (Weak<Decoded>, Rc<Pattern>)>,
    caption: Option<(text::Run, pango::AttrList)>,
}

impl Sources {
    // Buttons take read-only references so replacing this entry leaves
    // earlier captions intact.
    pub(super) fn caption(&mut self, c: &Control, run: Option<text::Run>) -> pango::AttrList {
        let Some(run) = run else {
            return text::attrs(c);
        };
        if let Some((previous, attrs)) = &self.caption {
            if *previous == run {
                return attrs.clone();
            }
        }
        let attrs = text::attrs(c);
        self.caption = Some((run, attrs.clone()));
        attrs
    }

    fn for_image(&mut self, image: &Arc<Decoded>, size: (i32, i32)) -> Rc<Pattern> {
        self.images
            .entry(Arc::as_ptr(image))
            .or_insert_with(|| (Arc::downgrade(image), image.pattern(size)))
            .1
            .clone()
    }

    pub(super) fn retire(&mut self) {
        self.images
            .retain(|_, (image, _)| image.strong_count() != 0);
    }
}

fn padded(surface: &ImageSurface) -> Result<SurfacePattern, Error> {
    let pattern = SurfacePattern::create(surface);
    pattern.set_extend(cairo::Extend::Pad);
    pattern.status()?;
    Ok(pattern)
}

fn paint_pixels<'a>(
    cr: &Context,
    source: &'a Pattern,
    width: u32,
    height: u32,
    take: impl FnOnce() -> Vec<u8>,
) -> Result<&'a SurfacePattern, Error> {
    let pattern = source.original.get_or_init(|| {
        let (w, h) = (width as i32, height as i32);
        let surface = ImageSurface::create_for_data(take(), Format::ARgb32, w, h, 4 * w)?;
        padded(&surface)
    });
    let pattern = pattern.as_ref().map_err(|e| *e)?;
    cr.set_source(pattern)?;
    cr.paint()?;
    Ok(pattern)
}

impl Photo {
    #[cfg(feature = "canvas-trial")]
    pub(super) fn canvas(bitmap: Option<Arc<api::Raster>>) -> Self {
        Self {
            asset: bitmap.map(Asset::Canvas),
            failed: false,
            fit: 0,
        }
    }

    pub fn apply(&self, widget: &Widget, control: &Control, sources: &mut Sources) {
        let dark = control.palette.dark;
        let can_zoom = control.meta.has_gesture;
        let area = super::drawing_area(widget);
        let asset = self.asset.clone();
        let source = match &asset {
            Some(Asset::Pixels(p)) => Some(sources.for_image(p, (control.rect.w, control.rect.h))),
            #[cfg(feature = "canvas-trial")]
            Some(Asset::Canvas(_)) => Some(Rc::default()),
            _ => None,
        };
        let (fit, failed) = (self.fit, self.failed);
        area.set_draw_func(move |area, cr, w, h| {
            let Some(image) = &asset else {
                if failed {
                    cr.set_source_color(&area.color());
                    broken(cr);
                }
                return;
            };
            let (iw, ih) = image.dimensions();
            let (iw, ih) = (f64::from(iw), f64::from(ih));
            let bounds = crate::frame::image_box(fit, w, h, iw, ih);
            if let Asset::Pixels(p) = image {
                let device = |n: i32| n * area.scale_factor();
                p.covers(fit, (device(w), device(h)));
                let source = source.as_ref().unwrap();
                if !can_zoom && area.scale_factor() == 1 && p.thumbnail(source, cr, (w, h), bounds)
                {
                    return;
                }
            }
            let [left, top, width, height] = bounds;
            cr.translate(left, top);
            cr.scale(width / iw, height / ih);
            cr.rectangle(0., 0., iw, ih);
            cr.clip();
            match image {
                Asset::Pixels(p) => {
                    let _ = p.paint_natural(cr, source.as_ref().unwrap());
                }
                #[cfg(feature = "canvas-trial")]
                Asset::Canvas(p) => {
                    let _ = paint_pixels(cr, source.as_ref().unwrap(), p.width, p.height, || {
                        prepare(p.rgba.clone())
                    });
                }
                Asset::Illustration(_, graphic) => {
                    let _ = graphic.draw(cr, iw, ih, dark, area.color());
                }
            }
        });
        area.queue_draw();
    }
}

#[cfg(any(feature = "wayland-desktop", feature = "tray"))]
impl Photo {
    /// The whole picture in squares with these sides. The page's own paint takes
    /// the pixels of a photograph, so this one needs a photograph of `icons`.
    #[cfg(feature = "tray")]
    pub fn icons(&self, sides: [i32; 2], dark: bool, ink: gdk::RGBA) -> Vec<tray::Pixels> {
        let asset = match &self.asset {
            Some(Asset::Pixels(p)) => Some(Asset::Pixels(Arc::new(p.copy()))),
            other => other.clone(),
        };
        let whole = Self {
            asset,
            failed: self.failed,
            fit: 2,
        };
        let mut sources = Sources::default();
        let mut one = |side| {
            let size = (side, side);
            tray::pixels(whole.compose(size, size, &mut sources, dark, ink)?)
        };
        sides.into_iter().filter_map(&mut one).collect()
    }

    /// Both would paint the same pixels at the same size.
    #[cfg(feature = "wayland-desktop")]
    pub fn same(&self, other: &Self) -> bool {
        let shared = match (&self.asset, &other.asset) {
            (Some(Asset::Pixels(a)), Some(Asset::Pixels(b))) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        shared && self.fit == other.fit && self.failed == other.failed
    }

    /// The picture as a box of `size` layout pixels shows it on `device` pixels.
    pub fn compose(
        &self,
        size: (i32, i32),
        device: (i32, i32),
        sources: &mut Sources,
        dark: bool,
        ink: gdk::RGBA,
    ) -> Option<ImageSurface> {
        let asset = self.asset.as_ref()?;
        let (w, h) = device;
        let mut surface = ImageSurface::create(Format::ARgb32, w, h).ok()?;
        if let Asset::Pixels(p) = asset {
            p.covers(self.fit, device);
        }
        let (iw, ih) = asset.dimensions();
        let (iw, ih) = (f64::from(iw), f64::from(ih));
        let [left, top, width, height] = crate::frame::image_box(self.fit, size.0, size.1, iw, ih);
        {
            let cr = Context::new(&surface).ok()?;
            cr.scale(
                f64::from(w) / f64::from(size.0),
                f64::from(h) / f64::from(size.1),
            );
            cr.translate(left, top);
            cr.scale(width / iw, height / ih);
            cr.rectangle(0., 0., iw, ih);
            cr.clip();
            match asset {
                Asset::Pixels(p) => p.paint_natural(&cr, &sources.for_image(p, device)).ok()?,
                #[cfg(feature = "canvas-trial")]
                Asset::Canvas(_) => return None,
                Asset::Illustration(_, graphic) => graphic.draw(&cr, iw, ih, dark, ink).ok()?,
            }
        }
        // Copying an opaque picture is much cheaper than blending it.
        let opaque = surface
            .data()
            .ok()?
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| u32::from_ne_bytes(*p) >> 24 == 255);
        if !opaque {
            return Some(surface);
        }
        let stride = surface.stride();
        ImageSurface::create_for_data(surface.take_data().ok()?, Format::Rgb24, w, h, stride).ok()
    }
}

#[derive(Default)]
pub(super) struct Drawing(Option<Box<(Asset, u32)>>);

impl Drawing {
    pub(super) fn changed(&mut self, photo: &Photo) -> bool {
        let Some(image) = &photo.asset else {
            self.0 = None;
            return true;
        };
        if let Some((shown, fit)) = self.0.as_deref() {
            let same = match (shown, image) {
                (Asset::Pixels(a), Asset::Pixels(b)) => Arc::ptr_eq(a, b),
                #[cfg(feature = "canvas-trial")]
                (Asset::Canvas(a), Asset::Canvas(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if same && *fit == photo.fit {
                return false;
            }
        }
        self.0 = (!matches!(image, Asset::Illustration(..)))
            .then(|| Box::new((image.clone(), photo.fit)));
        true
    }
}

#[cfg(test)]
#[path = "../../tests/desktop/raster.rs"]
mod tests;
