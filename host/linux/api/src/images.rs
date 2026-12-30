//! Package images and network origins. Picked images stay in the live session.
use super::*;
use exact_core_plan::{direct, icons};
use exact_plan::{Opcode, TypeKind};
use image::{metadata::Orientation, ImageDecoder, ImageFormat};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(feature = "photos")]
mod copied;
#[cfg(feature = "photos")]
pub use copied::{copied_png, copied_raster};
#[cfg(feature = "pasted")]
pub mod pasted;

const MIB: usize = 1024 * 1024;

/// What the address of a picture that a source answered starts with (LLP 1162.003 D3).
pub const SOURCE_PICTURE: &str = "picture:";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Images {
    #[cfg(feature = "picture-cache")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<Box<PictureCache>>,
    #[cfg(feature = "photos")]
    #[serde(skip)]
    pub photos: photos::Photos,
    /// Present if the app calls `readImage`.
    #[cfg(feature = "pasted")]
    #[serde(skip)]
    pub pasted: Option<pasted::Pasted>,
    /// The app's folder, once a presenter with the app's own modules opens the package.
    #[cfg(feature = "providers")]
    #[serde(skip)]
    pub folder: Option<Box<providers::Saved>>,
    /// Installed from the binary section before checking the plan.
    #[serde(skip)]
    pub files: BTreeMap<String, Vec<u8>>,
    #[serde(skip)]
    first: Option<Box<FirstFrame>>,
    urls: BTreeSet<String>,
    /// The HTML files of the app's `iframe` elements, by the number of the declaration.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub documents: BTreeMap<u32, String>,
    origins: BTreeSet<String>,
    /// The upright size of each file that the packager reduced.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub natural: BTreeMap<String, (u32, u32)>,
}

type FirstFrame = BTreeMap<String, std::sync::OnceLock<Checked>>;

#[derive(Clone, Debug)]
struct Checked {
    digest: [u8; 32],
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    native: bool,
}

/// Only a single desktop window consumes pixels at admission. A command
/// presenter can clone its catalogue for additional windows.
pub fn open_window<const MOTION: bool, const DATA: bool>(
    bytes: &[u8],
) -> Result<(App, Plan), String> {
    let (mut header, plan) = unpack_plan(bytes)?;
    header.app.images.first = (!header.app.images.files.is_empty()
        && plan.router.is_none()
        && plan.component_uses.is_empty()
        && header.app.provider(&plan).base() != Provider::Commands)
        .then(Box::default);
    Ok((validate_header::<MOTION, DATA>(header, &plan)?, plan))
}

pub fn origin(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?']).next()?;
    Some(&url[..scheme.len() + 3 + authority.len()])
}

// Prove the whole domain of a direct row.field over a fixed list. The
// publication fold emits the same literal records as a Contract derive.
fn row_images(
    p: &Plan,
    node: &exact_plan::NodesRow,
    b: &exact_plan::BindingsRow,
) -> Option<BTreeSet<String>> {
    use exact_plan::{
        bytecode::instructions,
        Opcode::{Bool, Field, List, LoadDerive, LoadItem, Number, Record, Return, Str, Unit},
    };
    let mut expr = instructions(p.code(b.expr));
    let load = expr.next()?.ok()?;
    let field = expr.next()?.ok()?;
    let ops = (load.op, field.op, expr.next()?.ok()?.op);
    if ops != (LoadItem, Field, Return) || expr.next().is_some() {
        return None;
    }
    let region = exact_core_plan::guard_source::<true>(p, node.arm, load.args[0], LoadItem)?;
    let subject = p.code(region.subject);
    // Picked.path can name an import without authorizing any network or package source.
    #[cfg(feature = "commands")]
    if let Some(slot) = direct(subject, Opcode::LoadSlot) {
        let list = p.type_(p.slots.get(slot as usize)?.ty);
        let record = p.type_(list.elem?);
        return (list.kind == TypeKind::List
            && record.kind == TypeKind::Record
            && p.str(record.name) == "Picked"
            && field.args[0] == 0
            && p.str(p.field(record.fields.iter().next()?).name) == "path"
            && exact_core_plan::file_inputs(p).next().is_some())
        .then(BTreeSet::new);
    }
    let id = direct(subject, LoadDerive)?;
    let d = p
        .derives
        .get(id as usize)
        .filter(|d| d.owner.is_none() && !d.unsettled)?;
    let ty = p.type_(d.ty).elem?;
    let fields = p.type_(ty).fields;
    let index = field.args[0] as usize;
    if p.type_(d.ty).kind != TypeKind::List
        || p.type_(ty).kind != TypeKind::Record
        || p.type_(p.field(fields.iter().nth(index)?).ty).kind != TypeKind::String
    {
        return None;
    }
    let mut values = BTreeSet::new();
    let mut ops = instructions(p.code(d.body));
    let mut rows = 0;
    loop {
        let mut op = ops.next()?.ok()?;
        if op.op == List {
            return (op.args[0] == rows && ops.next()?.ok()?.op == Return && ops.next().is_none())
                .then_some(values);
        }
        for i in 0..fields.len as usize {
            if i == index {
                if op.op != Str {
                    return None;
                }
                values.insert(p.str(exact_plan::StrId(op.args[0] as u32)).to_owned());
            } else if !matches!(op.op, Str | Number | Bool | Unit | Opcode::None) {
                return None;
            }
            op = ops.next()?.ok()?;
        }
        if op.op != Record || op.args[0] != u64::from(ty.0) {
            return None;
        }
        rows += 1;
    }
}

/// Every source an image can name, or `None` when data supplies it.
pub fn sources(
    plan: &Plan,
    node: &exact_plan::NodesRow,
    source: &exact_plan::BindingsRow,
) -> Option<BTreeSet<String>> {
    if let Some(id) = direct(plan.code(source.expr), Opcode::Str) {
        return Some([plan.str(exact_plan::StrId(id)).to_owned()].into());
    }
    let mut values = BTreeSet::new();
    let closed = exact_core_plan::closed_string_words(plan, source, |s| {
        values.insert(s.to_owned());
    });
    (closed && !values.is_empty())
        .then_some(values)
        .or_else(|| row_images(plan, node, source))
}

/// Package symbols under the keys the engine publishes. An open binding
/// can name any retained icon, but still needs its own network permission.
pub fn packaged_sources(plan: &Plan, domain: Option<BTreeSet<String>>) -> BTreeSet<String> {
    match domain {
        Some(names) if plan.icons.is_empty() => names,
        Some(names) => names
            .into_iter()
            .map(|name| icons::resolve_source(plan, &name).unwrap_or(name))
            .collect(),
        None => plan
            .icons
            .iter()
            .filter_map(|row| icons::icon_of(plan, row))
            .map(|icon| format!("symbol:{}", icon.form()))
            .collect(),
    }
}

/// Whether `source` names a file that a module of the app saves (LLP 1231.000 D29).
pub fn own_file(source: &str) -> bool {
    source.starts_with("app:/data/")
}

/// Whether the app has a module of its own, which can save a picture.
fn saves_files(_plan: &Plan) -> bool {
    #[cfg(feature = "providers")]
    return (_plan.modules.iter())
        .any(|m| exact_module_schema::local::app_owned(_plan.str(m.package)));
    #[cfg(not(feature = "providers"))]
    false
}

/// Whether the app calls `readImage`, whose answer names a picture of the window.
pub(super) fn pastes(_plan: &Plan) -> bool {
    #[cfg(feature = "pasted")]
    {
        use exact_core_plan::clipboard_identity::{PACKAGE_ID, READ_IMAGE};
        _plan.modules.iter().any(|m| {
            _plan.str(m.package).strip_prefix("local/") == Some(PACKAGE_ID)
                && _plan.str(m.declared) == READ_IMAGE
        })
    }
    #[cfg(not(feature = "pasted"))]
    false
}

fn charge(remaining: &mut usize, name: &str, len: usize) -> Result<(), String> {
    if len > 8 * MIB {
        return Err(format!("{name} exceeds 8 MiB"));
    }
    *remaining = remaining.checked_sub(len).ok_or("images exceed 16 MiB")?;
    Ok(())
}

impl Images {
    fn checked(&mut self, path: &str, fit: Option<(u32, u32)>) -> Option<Checked> {
        if let Some((w, h)) = fit {
            let image = self.first.as_ref()?.get(path)?.get()?;
            if !thumbnail_fits(w, h, image.width, image.height) {
                return None;
            }
        }
        // Embedders can edit the catalogue after admission.
        let checked = self.first.as_mut()?.remove(path)?.into_inner()?;
        let digest: [u8; 32] = Sha256::digest(self.files.get(path)?).into();
        (checked.digest == digest).then_some(checked)
    }

    pub fn has_initial(&self) -> bool {
        self.first
            .as_ref()
            .is_some_and(|slots| slots.values().any(|slot| slot.get().is_some()))
    }

    pub fn take_initial(&mut self, path: &str) -> Option<Raster> {
        Some(self.checked(path, None)?.raster())
    }

    pub fn take_initial_fit(&mut self, path: &str, w: u32, h: u32) -> Option<Raster> {
        Some(self.checked(path, Some((w, h)))?.raster())
    }

    /// Hand off native opaque pixels. Only alpha-bearing PNGs need premultiplication.
    pub fn take_initial_pixels(
        &mut self,
        path: &str,
        fit: Option<(u32, u32)>,
        alpha: impl FnOnce(Vec<u8>) -> Vec<u8>,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let image = self.checked(path, fit)?;
        let pixels = if image.native {
            image.pixels
        } else {
            alpha(image.pixels)
        };
        Some((image.width, image.height, pixels))
    }

    pub fn finish_initial(&mut self) {
        self.first = None;
    }

    pub(super) fn index(&self) -> Result<Vec<(String, usize)>, String> {
        let mut remaining = 16 * MIB;
        let mut files = Vec::with_capacity(self.files.len());
        for (name, bytes) in &self.files {
            charge(&mut remaining, name, bytes.len())?;
            files.push((name.clone(), bytes.len()));
        }
        Ok(files)
    }

    pub(super) fn install<'a>(
        &mut self,
        files: Vec<(String, usize)>,
        mut body: &'a [u8],
    ) -> Result<&'a [u8], String> {
        let mut remaining = 16 * MIB;
        if !files.is_sorted_by(|a, b| a.0 < b.0) {
            return Err("unordered Linux image paths".into());
        }
        for (name, len) in &files {
            charge(&mut remaining, name, *len)?;
        }
        for (name, len) in files {
            let (data, tail) = body.split_at_checked(len).ok_or("truncated Linux image")?;
            self.files.insert(name, data.to_vec());
            body = tail;
        }
        Ok(body)
    }

    /// Let an app with a module of its own show what the module saves in `folder`.
    #[cfg(feature = "providers")]
    pub fn open_saved(&mut self, plan: &Plan, folder: Option<std::path::PathBuf>) {
        self.folder = folder.filter(|_| saves_files(plan)).map(|root| {
            Box::new(providers::Saved {
                root,
                decoders: Default::default(),
            })
        });
    }

    pub fn remote(&self) -> bool {
        !self.urls.is_empty() || !self.origins.is_empty()
    }

    pub fn permits(&self, url: &str) -> bool {
        read_url(url)
            && (self.urls.contains(url) || origin(url).is_some_and(|o| self.origins.contains(o)))
    }

    /// Whether the package holds a photo that the computer's own decoder has to read.
    pub fn photos(&self) -> bool {
        self.files.keys().any(|name| heif::named(name))
    }

    pub fn empty(&self) -> bool {
        #[cfg(feature = "picture-cache")]
        if self.cache.is_some() {
            return false;
        }
        #[cfg(feature = "pasted")]
        if self.pasted.is_some() {
            return false;
        }
        self.files.is_empty() && self.documents.is_empty() && !self.remote()
    }

    fn required(plan: &Plan, mut first: Option<&mut FirstFrame>) -> Result<Self, String> {
        let mut images = Self::default();
        let saves = saves_files(plan);
        let pastes = pastes(plan);
        #[cfg(feature = "pasted")]
        {
            images.pasted = pastes.then(Default::default);
        }
        let inline = exact_core_plan::run_images(plan);
        for (index, node) in plan.nodes.iter().enumerate() {
            for item in node.bindings.iter().map(|id| plan.binding(id)) {
                let stand_in = item.id == PropId::ImagePlaceholder as u16;
                if item.kind != BindingKind::Prop
                    || !(stand_in || item.id == PropId::ImageSource as u16)
                {
                    continue;
                }
                if let Some(id) = direct(plan.code(item.expr), Opcode::Str) {
                    let path = plan.str(exact_plan::StrId(id));
                    let resolved = icons::resolve_source(plan, path);
                    let path = resolved.as_deref().unwrap_or(path);
                    if saves && own_file(path) || stand_in && path.is_empty() {
                        continue;
                    }
                    // Inline images have no icon widget. Both presenters draw their vector path.
                    images.require(path, true, inline.contains(&index))?;
                    if let Some(slots) = first.as_deref_mut() {
                        if !stand_in && node.arm.is_none() && images.files.contains_key(path) {
                            slots.entry(path.into()).or_default();
                        }
                    }
                    continue;
                }
                let domain = sources(plan, &node, &item);
                let remote = |keys: &BTreeSet<String>| keys.iter().any(|s| read_url(s));
                if domain.as_ref().is_none_or(remote) {
                    // Only an authored fetch can authorize a computed URL.
                    let urls = plan.fetches.iter().map(|f| plan.str(f.url));
                    for url in urls.filter(|url| read_url(url)) {
                        images.origins.insert(origin(url).unwrap().to_owned());
                    }
                    // A module can answer the address of a picture that it saved or read.
                    if images.origins.is_empty() && !((saves || pastes) && domain.is_none()) {
                        let reason = "Linux needs a declared data origin for dynamic image URLs";
                        return Err(reason.into());
                    }
                }
                for value in packaged_sources(plan, domain) {
                    if !(saves && own_file(&value) || stand_in && value.is_empty()) {
                        images.require(&value, false, false)?;
                    }
                }
            }
        }
        Ok(images)
    }

    fn require(&mut self, value: &str, direct: bool, inline: bool) -> Result<(), String> {
        let allowed =
            !direct && read_url(value) && origin(value).is_some_and(|o| self.origins.contains(o));
        if !inline && symbol(value).is_some() || allowed {
            return Ok(());
        }
        let local = if let Some(name) = value.strip_prefix("symbol:") {
            exact_schema::symbol_path(name).is_some()
        } else {
            let image = matches!(&*extension(value), "png" | "svg")
                || heif::named(value)
                || photo_format(value).is_some();
            image
                && value.starts_with("assets/")
                && value.split('/').all(|s| !matches!(s, "" | ".." | "."))
        };
        if local {
            self.files.entry(value.to_owned()).or_default();
        } else if direct && read_url(value) {
            self.urls.insert(value.to_owned());
        } else {
            if value.starts_with("symbol:") {
                return Err(format!(
                    "unsupported Linux Image source {value:?}. Use a portable symbol or text."
                ));
            }
            return Err(format!("unsupported Linux Image source {value:?}"));
        }
        Ok(())
    }

    fn baked(plan: &Plan) -> Result<Self, String> {
        let mut images = Self::required(plan, None)?;
        let mut remaining = 16 * MIB;
        for (key, data) in &mut images.files {
            if let Some(name) = key.strip_prefix("symbol:") {
                *data = artwork::glyph(name)?;
                remaining = remaining
                    .checked_sub(data.len())
                    .ok_or("icons exceed 16 MiB")?;
            }
        }
        Ok(images)
    }

    /// Embedded trials supply a plan without a project directory.
    pub fn symbols(plan: &Plan) -> Result<Self, String> {
        let mut images = Self::baked(plan)?;
        if images.remote() || images.files.keys().any(|key| !key.starts_with("symbol:")) {
            return Err("the world HUD requires self-contained symbols".into());
        }
        images.check(plan)?;
        Ok(images)
    }

    /// A source drawing trial reads the same files as the packager.
    pub fn bundled(root: &Path, plan: &Plan) -> Result<Self, String> {
        let mut images = Self::collect(root, plan)?;
        if images.remote() {
            return Err("Use only bundled images in a Linux drawing.".into());
        }
        images.check(plan)?;
        Ok(images)
    }

    pub(super) fn collect(root: &Path, plan: &Plan) -> Result<Self, String> {
        let mut images = Self::baked(plan)?;
        #[cfg(feature = "photos")]
        {
            images.photos = photos::Photos::collect(root, plan)?;
        }
        if !images.files.is_empty() {
            let base = root.canonicalize().map_err(|e| e.to_string())?;
            let mut remaining = 16 * MIB;
            let mut source_budget = 16 * MIB;
            for (source, bytes) in &mut images.files {
                let jpeg = photo_format(source) == Some(ImageFormat::Jpeg);
                if source.starts_with("symbol:") {
                    continue;
                }
                let file = base.join(source.as_str());
                let path = file.canonicalize().map_err(|e| format!("{source}: {e}"))?;
                let meta = path.metadata().map_err(|e| e.to_string())?;
                // A JPEG counts against the budget as the PNG that it becomes.
                let most = if jpeg {
                    STILL_BYTES
                } else {
                    source_budget.min(8 * MIB)
                };
                if path != file || !meta.is_file() || meta.len() > most as u64 {
                    return Err(format!(
                        "expected a project image within the image budget at {source}"
                    ));
                }
                *bytes = fs::read(path).map_err(|e| e.to_string())?;
                if !jpeg {
                    source_budget = source_budget
                        .checked_sub(bytes.len())
                        .ok_or("image sources exceed 16 MiB")?;
                }
                if svg(source) {
                    *bytes = artwork::compile(bytes).map_err(|e| format!("{source}: {e}"))?;
                } else if heif::named(source) {
                    heif::heif_size(bytes).map_err(|e| format!("{source}: {e}"))?;
                } else if let Some(format) = photo_format(source) {
                    let baked = bake_photo(bytes, format).map_err(|e| format!("{source}: {e}"))?;
                    *bytes = baked.0;
                    images
                        .natural
                        .extend(baked.1.map(|size| (source.clone(), size)));
                } else if let Some(upright) =
                    upright_png(bytes).map_err(|e| format!("{source}: {e}"))?
                {
                    *bytes = upright;
                }
                charge(&mut remaining, source, bytes.len())?;
            }
        }
        Ok(images)
    }

    pub(super) fn check(&mut self, plan: &Plan) -> Result<(), String> {
        let required = Self::required(plan, self.first.as_deref_mut())?;
        let same_keys = self.files.keys().eq(required.files.keys());
        if !same_keys || self.urls != required.urls || self.origins != required.origins {
            return Err("image catalogue does not match the Linux plan".into());
        }
        #[cfg(feature = "pasted")]
        {
            self.pasted = required.pasted;
        }
        let size = |(name, &(w, h)): (&String, &(u32, u32))| {
            w > 0 && h > 0 && w.max(h) <= 65535 && self.files.contains_key(name)
        };
        if !self.natural.iter().all(size) {
            return Err("the package has a wrong picture size".into());
        }
        // A lone hidden PNG can finish validation with the open reader.
        self.first.take_if(|slots| slots.is_empty());
        let mut counts = BTreeMap::new();
        // At most 32 large images can pass the pixel budget. Queue only byte
        // slices so each worker holds just one open reader at a time.
        let mut large = Vec::new();
        let mut pixels = 8 * MIB;
        let mut remaining = 16 * MIB;
        for (name, data) in &self.files {
            charge(&mut remaining, name, data.len())?;
            if name.starts_with("symbol:") {
                let glyph = exact_vector::record::decode_runtime(data)?;
                if !glyph.rows.is_empty() || glyph.nodes.is_empty() {
                    return Err("expected a static symbol".into());
                }
                continue;
            }
            if svg(name) {
                illustration(data).map_err(|e| format!("{name}: {e}"))?;
                continue;
            }
            // Equal bytes prove the same rows, but every path spends its own pixel budget.
            let key = (data.len(), data);
            let count = if let Some(&count) = counts.get(&key) {
                count
            } else if heif::named(name) {
                let size = heif::heif_size(data).map_err(|e| format!("{name}: {e}"))?;
                let (w, h) = heif::scaled(size, heif::PACKAGED_EDGE);
                (w * h) as usize
            } else {
                let reader = png_reader(data).map_err(|e| format!("{name}: {e}"))?;
                let count = (reader.info().width * reader.info().height) as usize;
                if count >= 256 * 1024 && (self.files.len() > 1 || self.first.is_some()) {
                    large.push((name.as_str(), data.as_slice()));
                } else {
                    finish(reader).map_err(|e| format!("{name}: {e}"))?;
                }
                if self.files.len() > 1 {
                    counts.insert(key, count);
                }
                count
            };
            pixels = pixels
                .checked_sub(count)
                .ok_or("bundled images exceed 8 megapixels")?;
        }
        let check = |files: &[(&str, &[u8])]| {
            files.iter().try_for_each(|(name, data)| {
                if let Some(slot) = self.first.as_ref().and_then(|m| m.get(*name)) {
                    let mut native = true;
                    let (width, height, pixels) = png_pixels(data, Raster::opaque_pixel, |rgba| {
                        native = false;
                        rgba
                    })
                    .map_err(|e| format!("{name}: {e}"))?;
                    slot.set(Checked {
                        digest: Sha256::digest(data).into(),
                        width,
                        height,
                        pixels,
                        native,
                    })
                    .map_err(|_| format!("{name}: repeated initial image"))?;
                    return Ok(());
                }
                png_reader(data)
                    .and_then(finish)
                    .map_err(|e| format!("{name}: {e}"))
            })
        };
        let (left, right) = large.split_at(large.len() / 2);
        if left.is_empty() {
            return check(right);
        }
        std::thread::scope(|scope| {
            let Ok(first) = std::thread::Builder::new().spawn_scoped(scope, || check(left)) else {
                return check(&large);
            };
            let last = check(right);
            first.join().unwrap().and(last)
        })
    }
}

#[derive(Clone, Debug)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Raster {
    /// Accept only contiguous, opaque rows at an eligible reduction.
    pub fn rgb_rows(bytes: &[u8], w: u32, h: u32) -> Option<PngReader<'_>> {
        let reader = png_reader(bytes).ok()?;
        let info = reader.info();
        (!info.interlaced
            && reader.output_color_type().0 == png::ColorType::Rgb
            && thumbnail_fits(w, h, info.width, info.height))
        .then_some(reader)
    }

    pub fn opaque_pixel([r, g, b]: [u8; 3]) -> [u8; 4] {
        u32::from_be_bytes([255, r, g, b]).to_ne_bytes()
    }

    /// Each square of `side` pixels, at most 128, as its average. A color counts by its alpha,
    /// so what a clear pixel hides stays hidden. The last column and row average what they have.
    fn averaged(&self, side: usize) -> Self {
        let line = self.width as usize * 4;
        let [width, height] = [self.width, self.height].map(|n| n.div_ceil(side as u32));
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        // The sums down each column. A row of squares that is opaque fits in small ones, which
        // take half the time.
        let mut plain = vec![0u16; line];
        let mut weighted = vec![0u32; line];
        for rows in self.rgba.chunks(line * side) {
            let lines = rows.len() / line;
            if rows.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255) {
                plain.fill(0);
                for row in rows.chunks_exact(line) {
                    for (sum, &byte) in plain.iter_mut().zip(row) {
                        *sum += u16::from(byte);
                    }
                }
                for square in plain.as_chunks::<4>().0.chunks(side) {
                    let share = (1 << 24) / (square.len() * lines) as u32;
                    let average = |sum| ((sum * share + (1 << 23)) >> 24) as u8;
                    rgba.extend(across(square).map(average));
                }
                continue;
            }
            weighted.fill(0);
            for row in rows.chunks_exact(line) {
                let sums = weighted.as_chunks_mut::<4>().0.iter_mut();
                for (sum, &[r, g, b, a]) in sums.zip(row.as_chunks::<4>().0) {
                    let a = u32::from(a);
                    let colors = [r, g, b].map(|color| u32::from(color) * a);
                    for (sum, part) in sum.iter_mut().zip([colors[0], colors[1], colors[2], a]) {
                        *sum += part;
                    }
                }
            }
            for square in weighted.as_chunks::<4>().0.chunks(side) {
                let [r, g, b, a] = across(square);
                let count = (square.len() * lines) as u32;
                let [r, g, b] = [r, g, b].map(|sum| ((sum + a / 2) / a.max(1)) as u8);
                rgba.extend([r, g, b, ((a + count / 2) / count) as u8]);
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }
}

/// The sum of each channel.
fn across<T: Copy + Into<u32>>(pixels: &[[T; 4]]) -> [u32; 4] {
    let mut sums = [0; 4];
    for pixel in pixels {
        for (sum, &part) in sums.iter_mut().zip(pixel) {
            *sum += part.into();
        }
    }
    sums
}

impl Checked {
    fn raster(mut self) -> Raster {
        if self.native {
            for pixel in self.pixels.as_chunks_mut::<4>().0 {
                let [a, r, g, b] = u32::from_ne_bytes(*pixel).to_be_bytes();
                *pixel = [r, g, b, a];
            }
        }
        Raster {
            width: self.width,
            height: self.height,
            rgba: self.pixels,
        }
    }
}

/// The extension of a file name in lower case. A camera writes `IMG_0001.JPG`.
pub(super) fn extension(source: &str) -> String {
    let (_, end) = source.rsplit_once('.').unwrap_or_default();
    end.to_ascii_lowercase()
}

/// Whether a packaged file is a drawing.
pub fn svg(source: &str) -> bool {
    extension(source) == "svg"
}

fn photo_format(source: &str) -> Option<ImageFormat> {
    match &*extension(source) {
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::WebP),
        _ => None,
    }
}

// Only the CLI and the network worker need the photographic codecs.
// Local presenters keep the existing installed PNG representation.
// A JPEG above their limit keeps the size of its file beside the PNG.
type Baked = (Vec<u8>, Option<(u32, u32)>);

fn bake_photo(bytes: &[u8], format: ImageFormat) -> Result<Baked, String> {
    if image::guess_format(bytes).ok() != Some(format) {
        return Err("image format does not match extension".into());
    }
    let Still {
        raster: photo,
        natural,
        ..
    } = still_of::<false>(bytes, (u32::MAX, u32::MAX), 4 * MIB as u32)?;
    let reduced = (natural != (photo.width, photo.height)).then_some(natural);
    let data = pack(&photo, png::ColorType::Rgba, &photo.rgba)?;
    Ok((data, reduced))
}

/// The PNG again with its pixels turned, or `None` if it is upright. The presenters then
/// decode a packaged PNG as it is.
fn upright_png(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    if orientation(png_reader(bytes)?.info()) == Orientation::NoTransforms {
        return Ok(None);
    }
    let photo = png(bytes)?;
    let pixels = photo.rgba.as_chunks::<4>().0;
    // The presenters show opaque pixels faster without an alpha channel.
    if pixels.iter().all(|pixel| pixel[3] == 255) {
        let rgb: Vec<_> = pixels.iter().map(|&[r, g, b, _]| [r, g, b]).collect();
        return pack(&photo, png::ColorType::Rgb, rgb.as_flattened()).map(Some);
    }
    pack(&photo, png::ColorType::Rgba, &photo.rgba).map(Some)
}

impl Raster {
    /// The picture as a file, for a renderer that keeps files.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        pack(self, png::ColorType::Rgba, &self.rgba)
    }
}

fn pack(photo: &Raster, color: png::ColorType, pixels: &[u8]) -> Result<Vec<u8>, String> {
    let mut data = vec![];
    let mut encoder = png::Encoder::new(&mut data, photo.width, photo.height);
    encoder.set_color(color);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(pixels).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(data)
}

/// A decoded picture and what it can still give.
pub struct Still {
    pub raster: Raster,
    /// The upright size of the file, which a reduced picture keeps for the layout.
    pub natural: (u32, u32),
    /// Whether a larger box would get more pixels.
    pub more: bool,
    /// Whether the file is above the limits of `raster`, so its box decides the size.
    pub large: bool,
}

impl Still {
    fn whole(raster: Raster) -> Self {
        Self {
            natural: (raster.width, raster.height),
            raster,
            more: false,
            large: false,
        }
    }

    /// The picture with each square of pixels averaged to one, which still covers a box of
    /// `cover` device pixels. A side of 0 is one that the layout does not know yet.
    pub fn fitted(mut self, cover: (u32, u32)) -> Self {
        let sides = [(self.raster.width, cover.0), (self.raster.height, cover.1)];
        let known = sides.into_iter().filter(|side| side.1 > 0);
        let most = known
            .map(|(has, needs)| has / needs)
            .min()
            .unwrap_or(1)
            .min(128);
        if most > 1 {
            // 2, 3, 4, 6, 8, 12 and so on, so a box that grows slowly asks for more only
            // after a third.
            let step = 1 << most.ilog2();
            let half = step / 2;
            let side = if most >= step + half {
                step + half
            } else {
                step
            };
            self.raster = self.raster.averaged(side as usize);
            self.more = true;
        }
        self
    }
}

/// Whether `still` reduces this file. That takes long enough to do it off the main thread.
pub fn large_jpeg(bytes: &[u8]) -> bool {
    let input = std::io::Cursor::new(bytes);
    bytes.starts_with(&[0xff, 0xd8])
        && (bytes.len() > 8 * MIB
            || image::codecs::jpeg::JpegDecoder::new(input).is_ok_and(|jpeg| {
                let (w, h) = jpeg.dimensions();
                !valid_dimensions(w, h)
            }))
}

/// The upright size of a picture, from the start of its file.
pub fn still_size(bytes: &[u8]) -> Result<(u32, u32), String> {
    use image::ImageDecoder;
    if bytes.starts_with(b"\x89PNG") {
        let png = png_reader_of::<true>(bytes)?;
        return Ok((png.info().width, png.info().height));
    }
    let input = std::io::Cursor::new(bytes);
    let reader = image::ImageReader::new(input).with_guessed_format();
    let reader = reader.map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    let turned = decoder.orientation().is_ok_and(|turn| turn.to_exif() >= 5);
    Ok(if turned { (h, w) } else { (w, h) })
}

/// The most bytes of a file that `still` or `own_still` takes.
pub const STILL_BYTES: usize = 32 * MIB;

/// Decode a picture for a box of `cover` device pixels. A JPEG above the limits of `raster`
/// is reduced while it decodes, by the most that still covers the box.
pub fn still(bytes: &[u8], cover: (u32, u32)) -> Result<Still, String> {
    still_of::<false>(bytes, cover, 8 * MIB as u32)
}

/// The same for a picture that the app's own code wrote, which `own_raster` can show whole.
pub fn own_still(bytes: &[u8], cover: (u32, u32)) -> Result<Still, String> {
    still_of::<true>(bytes, cover, 8 * MIB as u32)
}

fn still_of<const OWN: bool>(
    bytes: &[u8],
    _cover: (u32, u32),
    _most: u32,
) -> Result<Still, String> {
    if bytes.len() > STILL_BYTES {
        return Err("the file is larger than 32 MiB".into());
    }
    #[cfg(feature = "local-photos")]
    if let Some(still) = reduced::<OWN>(bytes, _cover, _most)? {
        return Ok(still);
    }
    raster_of::<OWN>(bytes).map(Still::whole)
}

/// `None` leaves the picture to `raster_of`: it is no JPEG, it is within the ordinary
/// limits, or its header is damaged.
#[cfg(feature = "local-photos")]
fn reduced<const OWN: bool>(
    bytes: &[u8],
    cover: (u32, u32),
    most: u32,
) -> Result<Option<Still>, String> {
    use image::{DynamicImage, GrayImage, RgbImage};
    use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};

    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Ok(None);
    }
    let mut decoder = Decoder::new(bytes);
    if decoder.read_info().is_err() {
        return Ok(None);
    }
    let Some(info) = decoder.info() else {
        return Ok(None);
    };
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if w == 0 || h == 0 || (valid_dimensions(w, h) && bytes.len() <= 8 * MIB) {
        return Ok(None);
    }
    // Progressive decoding keeps the coefficients of the whole picture.
    if info.coding_process != CodingProcess::DctSequential
        || !matches!(info.pixel_format, PixelFormat::L8 | PixelFormat::RGB24)
    {
        if OWN && own_dimensions(w, h).is_ok() {
            return Ok(None);
        }
        if valid_dimensions(w, h) {
            return Err("a progressive or CMYK JPEG can have at most 8 MiB".into());
        }
        let limit = if OWN { 16 } else { 4 };
        return Err(format!(
            "it has {w} by {h} pixels. The limit is 8192 on a side and {limit} megapixels for a \
             progressive or CMYK JPEG, and 64 megapixels for a baseline JPEG in color or gray"
        ));
    }
    if u64::from(w) * u64::from(h) > 64 * MIB as u64 {
        return Err(format!(
            "it has {w} by {h} pixels. The limit for a JPEG is 64 megapixels"
        ));
    }
    let picture = jpeg_picture(bytes).ok_or("the JPEG is incomplete")?;
    let turn = decoder.exif_data().and_then(Orientation::from_exif_chunk);
    let turned = turn.is_some_and(|turn| turn.to_exif() >= 5);
    let upright = |(w, h)| if turned { (h, w) } else { (w, h) };
    let cover = upright(cover);
    let size = |eighths: u32| ((w * eighths).div_ceil(8), (h * eighths).div_ceil(8));
    let whole = OWN && own_dimensions(w, h).is_ok();
    let fits = |&eighths: &u32| {
        let (w, h) = size(eighths);
        (w.max(h) <= 8192 && w * h <= most) || (whole && eighths == 8)
    };
    let steps = || [1, 2, 4, 8].into_iter().filter(fits);
    let covers = |&eighths: &u32| size(eighths).0 >= cover.0 && size(eighths).1 >= cover.1;
    let step = steps()
        .find(covers)
        .or_else(|| steps().last())
        .ok_or("the JPEG is too narrow to reduce")?;
    if step == 8 && whole {
        return raster_of::<OWN>(picture).map(|raster| Some(Still::whole(raster)));
    }
    let (rw, rh) = size(step);
    let damaged = |e: jpeg_decoder::Error| e.to_string();
    let scaled = decoder.scale(rw as u16, rh as u16).map_err(damaged)?;
    debug_assert_eq!(scaled, (rw as u16, rh as u16));
    decoder.set_max_decoding_buffer_size((rw * rh * 3) as usize);
    let data = decoder.decode().map_err(damaged)?;
    drop(decoder);
    let pixels = match info.pixel_format {
        PixelFormat::L8 => GrayImage::from_raw(rw, rh, data).map(DynamicImage::ImageLuma8),
        _ => RgbImage::from_raw(rw, rh, data).map(DynamicImage::ImageRgb8),
    };
    let mut pixels = pixels.ok_or("the JPEG gave too few pixels")?;
    if let Some(turn) = turn {
        pixels.apply_orientation(turn);
    }
    Ok(Some(Still {
        raster: Raster {
            width: pixels.width(),
            height: pixels.height(),
            rgba: pixels.into_rgba8().into_raw(),
        },
        natural: upright((w, h)),
        more: steps().any(|larger| larger > step),
        large: true,
    }))
}

/// Decode static response bytes independently of URL suffix and metadata.
pub fn raster(bytes: &[u8]) -> Result<Raster, String> {
    raster_of::<false>(bytes)
}

/// Decode a picture that the app's own code wrote. It can be a whole display. The caller
/// limits the bytes.
pub fn own_raster(bytes: &[u8]) -> Result<Raster, String> {
    raster_of::<true>(bytes)
}

/// A constant for each kind of picture keeps the larger limits out of a program that
/// shows no picture of its own.
fn raster_of<const OWN: bool>(bytes: &[u8]) -> Result<Raster, String> {
    if !OWN && bytes.len() > 8 * MIB {
        return Err("image exceeds 8 MiB".into());
    }
    let input = std::io::Cursor::new(bytes);
    match image::guess_format(bytes).ok() {
        Some(ImageFormat::Png) => png_of::<OWN>(bytes),
        Some(ImageFormat::Jpeg) => {
            let picture = jpeg_picture(bytes).ok_or("the JPEG is incomplete")?;
            if let Some(raster) = coloured::<OWN>(picture) {
                return Ok(raster);
            }
            let input = std::io::Cursor::new(picture);
            photograph::<OWN>(
                image::codecs::jpeg::JpegDecoder::new(input).map_err(|e| e.to_string())?,
            )
        }
        Some(ImageFormat::WebP)
            if bytes.len() >= 12
                && u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize
                    == bytes.len() - 8 =>
        {
            let webp = image::codecs::webp::WebPDecoder::new(input).map_err(|e| e.to_string())?;
            if webp.has_animation() {
                return Err("expected a static WebP".into());
            }
            photograph::<OWN>(webp)
        }
        _ => Err("expected a complete PNG, JPEG or WebP".into()),
    }
}

/// The JPEG up to its end marker (ITU-T T.81, annex B). A camera can append a video, a second
/// picture or its own records. A segment before the end, such as Exif, can hold a thumbnail
/// with an end marker of its own.
fn jpeg_picture(bytes: &[u8]) -> Option<&[u8]> {
    let mut at = 2;
    loop {
        // Skips the coded data of a scan, where 0 follows each 255 that is no marker.
        at += bytes.get(at..)?.iter().position(|&b| b == 0xff)? + 1;
        match *bytes.get(at)? {
            0xd9 => return bytes.get(..=at),
            // A stuffed or fill byte, or a marker without a segment.
            0xff => {}
            0 | 0x01 | 0xd0..=0xd8 => at += 1,
            _ => {
                let length = bytes.get(at + 1..at + 3)?;
                at += 1 + usize::from(u16::from_be_bytes([length[0], length[1]]));
            }
        }
    }
}

/// A JPEG of luma and chroma, as a camera writes one, decoded straight to the channels of a
/// raster. `photograph` decodes to RGB, which it then converts. `None` leaves it any other
/// JPEG, and a damaged one, whose error it names.
fn coloured<const OWN: bool>(bytes: &[u8]) -> Option<Raster> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(8192)
        .set_max_height(8192)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    if decoder.input_colorspace() != Some(ColorSpace::YCbCr) {
        return None;
    }
    let (w, h) = decoder.dimensions()?;
    let (w, h) = (w as u32, h as u32);
    let fits = match OWN {
        true => own_dimensions(w, h).is_ok(),
        false => valid_dimensions(w, h),
    };
    if !fits {
        return None;
    }
    let turn = decoder
        .exif()
        .and_then(|exif| Orientation::from_exif_chunk(exif));
    let pixels = image::RgbaImage::from_raw(w, h, decoder.decode().ok()?)?;
    let turn = turn.unwrap_or(Orientation::NoTransforms);
    Some(upright(pixels.into(), turn))
}

fn photograph<const OWN: bool>(mut decoder: impl ImageDecoder) -> Result<Raster, String> {
    let (w, h) = decoder.dimensions();
    if OWN {
        own_dimensions(w, h)?;
    } else if !valid_dimensions(w, h) {
        return Err("expected an image within 8192 pixels per side and 4 megapixels".into());
    }
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let pixels = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    Ok(upright(pixels, orientation))
}

fn upright(mut pixels: image::DynamicImage, turn: Orientation) -> Raster {
    pixels.apply_orientation(turn);
    Raster {
        width: pixels.width(),
        height: pixels.height(),
        rgba: pixels.into_rgba8().into_raw(),
    }
}

fn valid_dimensions(width: u32, height: u32) -> bool {
    (1..=8192).contains(&width) && (1..=8192).contains(&height) && width * height <= 4 * MIB as u32
}

/// The limits of a picture that the app reads for itself.
pub fn own_dimensions(w: u32, h: u32) -> Result<(), String> {
    let side = 1..=8192;
    if side.contains(&w) && side.contains(&h) && w * h <= 16 * MIB as u32 {
        return Ok(());
    }
    Err(format!(
        "it has {w} by {h} pixels. The limit is 8192 on a side and 16 megapixels in all."
    ))
}

type PngReader<'a> = png::Reader<std::io::Cursor<&'a [u8]>>;

fn png_reader(bytes: &[u8]) -> Result<PngReader<'_>, String> {
    png_reader_of::<false>(bytes)
}

fn png_reader_of<const OWN: bool>(bytes: &[u8]) -> Result<PngReader<'_>, String> {
    if !OWN && bytes.len() > 8 * MIB {
        return Err("PNG exceeds 8 MiB".into());
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 32 * MIB });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let reader = decoder.read_info().map_err(|e| e.to_string())?;
    let info = reader.info();
    let animated = info.animation_control.is_some();
    if OWN {
        own_dimensions(info.width, info.height)?;
        if animated {
            return Err("expected a static PNG".into());
        }
    } else if animated || !valid_dimensions(info.width, info.height) {
        return Err("expected a static PNG within 8192 pixels per side and 4 megapixels".into());
    }
    Ok(reader)
}

/// What the EXIF data before the pixels of a PNG says. Browsers ignore it after them.
fn orientation(header: &png::Info) -> Orientation {
    let exif = header.exif_metadata.as_deref();
    exif.and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms)
}

fn thumbnail_fits(w: u32, h: u32, width: u32, height: u32) -> bool {
    w > 0 && h > 0 && w <= width / 4 && h <= height / 4 && w * height == h * width
}

fn finish(mut reader: PngReader<'_>) -> Result<(), String> {
    // Admission must decompress every scanline, including all interlace passes.
    while reader.next_row().map_err(|e| e.to_string())?.is_some() {}
    reader.finish().map_err(|e| e.to_string())
}

fn frame(reader: &mut PngReader<'_>) -> Result<Vec<u8>, String> {
    let mut data = vec![0; reader.output_buffer_size().ok_or("invalid PNG size")?];
    reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    Ok(data)
}

fn expand<const N: usize>(
    reader: &mut PngReader<'_>,
    pixel: impl Fn([u8; N]) -> [u8; 4],
) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity((reader.info().width * reader.info().height) as usize);
    let mut append = |bytes: &[u8]| {
        rgba.extend(bytes.as_chunks::<N>().0.iter().copied().map(&pixel));
    };
    // Interlace passes scatter samples across rows. Let the decoder place them first.
    if reader.info().interlaced {
        append(&frame(reader)?);
    } else {
        while let Some(row) = reader.next_row().map_err(|e| e.to_string())? {
            append(row.data());
        }
    }
    Ok(rgba.into_flattened())
}

pub fn png(bytes: &[u8]) -> Result<Raster, String> {
    png_of::<false>(bytes)
}

fn png_of<const OWN: bool>(bytes: &[u8]) -> Result<Raster, String> {
    let reader = png_reader_of::<OWN>(bytes)?;
    let turn = orientation(reader.info());
    let (width, height, rgba) =
        read_png(reader, |[r, g, b]| [r, g, b, 255], std::convert::identity)?;
    if turn == Orientation::NoTransforms {
        return Ok(Raster {
            width,
            height,
            rgba,
        });
    }
    let pixels = image::RgbaImage::from_raw(width, height, rgba).ok_or("invalid PNG size")?;
    Ok(upright(pixels.into(), turn))
}

/// Expand opaque rows in the destination layout. Only images with alpha
/// need a conversion pass over four-channel samples. The packager has turned
/// the picture upright.
pub fn png_pixels(
    bytes: &[u8],
    opaque: impl Fn([u8; 3]) -> [u8; 4],
    alpha: impl FnOnce(Vec<u8>) -> Vec<u8>,
) -> Result<(u32, u32, Vec<u8>), String> {
    read_png(png_reader(bytes)?, opaque, alpha)
}

fn read_png(
    mut reader: PngReader<'_>,
    opaque: impl Fn([u8; 3]) -> [u8; 4],
    alpha: impl FnOnce(Vec<u8>) -> Vec<u8>,
) -> Result<(u32, u32, Vec<u8>), String> {
    use png::ColorType::*;
    let pixels = match reader.output_color_type().0 {
        Rgba => alpha(frame(&mut reader)?),
        Rgb => expand(&mut reader, opaque)?,
        Grayscale => expand(&mut reader, |[v]| opaque([v; 3]))?,
        GrayscaleAlpha => alpha(expand(&mut reader, |[v, a]| [v, v, v, a])?),
        Indexed => return Err("PNG palette was not expanded".into()),
    };
    reader.finish().map_err(|e| e.to_string())?;
    Ok((reader.info().width, reader.info().height, pixels))
}

#[test]
fn record_icons_use_the_runtime_key_without_granting_an_origin() {
    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("app.contract");
    fs::write(
        root.path().join("app.forma"),
        "forma editor\nicons\n  icon.gestures = icon(sf \"hand.tap\", role \"pencil\")\n",
    )
    .unwrap();
    let fixed = r#"type Entry = { icon: string }
component App:
  derive entries = [Entry(icon="symbol:icon.gestures")]
  view:
    column:
      for entry in entries key=entry.icon:
        image entry.icon
"#;
    let mutable = fixed.replace("derive entries", "state entries: Entry[]");
    let compile = |source: &str| {
        fs::write(&entry, source).unwrap();
        contract::compile_path(&entry).unwrap()
    };
    let dynamic = compile(&mutable);
    assert!(describe(root.path(), &dynamic, false)
        .err()
        .unwrap()
        .contains("declared data origin"));
    let with_count = mutable.replace(
        "  view:",
        "  resource count = fetch() as shape number\n  view:",
    );
    let origin =
        format!("source fetch() -> number:\n  url \"https://example.org/count\"\n{with_count}");
    for source in [origin.as_str(), fixed] {
        let plan = compile(source);
        let app = describe(root.path(), &plan, false).unwrap();
        let (mut loaded, plan) = decode(&encode(&app, &plan).unwrap()).unwrap();
        let key = exact_core_plan::icons::resolve_source(&plan, "symbol:icon.gestures").unwrap();
        assert_eq!(
            loaded.images.files.remove(&key),
            Some(artwork::glyph("pencil").unwrap())
        );
        assert!(decode(&encode(&loaded, &plan).unwrap()).is_err());
    }
}
