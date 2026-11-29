// App icons (LLP 1163): the manifest's `icons` and `color_scheme_dark.icons`,
// what each file is, which file a host's slot takes, and the web's head.
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { decodePng, encodePng, shrink } from './png.mjs';
import { within } from './paths.mjs';
import { schemeColours } from './scheme-colours.mjs';

const TYPES = { png: 'image/png', svg: 'image/svg+xml', ico: 'image/x-icon' };
const ICO_TYPES = ['image/x-icon', 'image/vnd.microsoft.icon'];
const DARK = '(prefers-color-scheme: dark)', LIGHT = '(prefers-color-scheme: light)';

const purposes = (entry) => (entry.purpose ?? 'any').split(' ').filter(Boolean);

/** A list's field name and entries: `icons`, or for the dark scheme `color_scheme_dark.icons`,
 * which replaces it there as `color_scheme_dark` replaces each member it names (D2). An
 * alternate's fragment (`alternateIcons`) names its fields from its place in the manifest. */
function list(manifest, scheme) {
  const at = manifest.at ?? '';
  return scheme === 'dark'
    ? { field: `${at}color_scheme_dark.icons`, entries: manifest.color_scheme_dark?.icons ?? [] }
    : { field: `${at}icons`, entries: manifest.icons ?? [] };
}

/** The manifest's alternate icons (LLP 1163.000 D1), in its order: each one's `name` and its
 * fragment, shaped as a manifest's own icon members (`icons`, `color_scheme_dark.icons`,
 * `host.ios.icon`), so the functions here read it as they read the app's. */
export const alternateIcons = (manifest) => (manifest.alternate_icons ?? []).map((entry, i) => ({
  name: entry.name,
  manifest: { icons: entry.icons, color_scheme_dark: entry.color_scheme_dark, host: entry.host ?? {}, at: `alternate_icons[${i}].` },
}));

const facts = new Map();
/** What the file at `src` is, read from its bytes: its format, pixel size and the `sizes` a link
 * would give it; null when it is none of PNG, SVG and ICO. An SVG has no pixel size (`sizes: any`)
 * but has its viewBox's shape. */
export function iconFile(dir, src) {
  const path = resolve(dir, src);
  if (!existsSync(path)) return null;
  const { mtimeMs, size } = statSync(path), key = `${path}\0${mtimeMs}\0${size}`;
  if (!facts.has(key)) facts.set(key, readFacts(path));
  return facts.get(key);
}
function readFacts(path) {
  const bytes = readFileSync(path);
  if (bytes.length >= 24 && bytes.readUInt32BE(0) === 0x89504e47 && bytes.toString('latin1', 12, 16) === 'IHDR') {
    const width = bytes.readUInt32BE(16), height = bytes.readUInt32BE(20);
    return { path, format: 'png', width, height, sizes: `${width}x${height}` };
  }
  if (bytes.length >= 6 && bytes.readUInt16LE(0) === 0 && bytes.readUInt16LE(2) === 1) {
    const count = bytes.readUInt16LE(4), sides = [];
    for (let i = 0; i < count && 6 + 16 * (i + 1) <= bytes.length; i++) sides.push([bytes[6 + 16 * i] || 256, bytes[7 + 16 * i] || 256]);
    if (!sides.length) return null;
    const width = Math.max(...sides.map(([w]) => w)), height = Math.max(...sides.map(([, h]) => h));
    return { path, format: 'ico', width, height, sizes: [...new Set(sides.map(([w, h]) => `${w}x${h}`))].join(' ') };
  }
  // The root element may follow a long prolog, comments or an editor's metadata.
  const svg = /<svg\b[^>]*>/.exec(bytes.toString('utf8'));
  if (!svg) return null;
  const view = /\sviewBox\s*=\s*["']\s*[-\d.e]+[\s,]+[-\d.e]+[\s,]+([\d.e]+)[\s,]+([\d.e]+)/.exec(svg[0]);
  // The attribute itself, not one ending in its name (`stroke-width`).
  const attr = (name) => Number(new RegExp(`\\s${name}\\s*=\\s*["']\\s*([\\d.]+)(?:px)?\\s*["']`).exec(svg[0])?.[1]);
  const [w, h] = view ? [Number(view[1]), Number(view[2])] : [attr('width'), attr('height')];
  return { path, format: 'svg', width: null, height: null, ratio: w > 0 && h > 0 ? w / h : null, sizes: 'any' };
}

/** The manifest's icon problems, every one in one pass (LLP 1163 D8): each entry is a PNG, SVG or
 * ICO under `assets/` (the directory the web root serves) whose written `sizes` and `type` are its
 * own, and a dark entry is `any` only; the same of each alternate (`alternateProblems`). */
export function appIconProblems(manifest, dir) {
  return [...iconListProblems(manifest, dir), ...alternateProblems(manifest, dir)];
}

/** An installed phone binary keeps its declared path across signed updates. */
export function missingMediaArtwork(inputs, assets) {
  const cover = inputs.capabilities?.defaultMediaArtwork;
  return cover && !assets.some(asset => asset.name === cover)
    ? [`media_session.default_artwork: this binary requires ${cover}`] : [];
}

export function mediaArtworkProblems(manifest, dir) {
  const cover = manifest.media_session?.default_artwork;
  if (!cover) return [];
  const file = resolve(dir, cover);
  if (!cover.startsWith('assets/') || cover.split('/').some(part => !part || part === '.' || part === '..') ||
      !existsSync(file) || !statSync(file).isFile() || !within(resolve(realpathSync(dir), 'assets'), realpathSync(file))) {
    return ['media_session.default_artwork must name a bundled file under assets/'];
  }
  const name = cover.slice('assets/'.length);
  const parts = name.split('/');
  if (Buffer.byteLength(name) > 128 || /[^ -~]|\\/.test(name)) {
    return ['media_session.default_artwork must use a printable ASCII path of at most 128 bytes after assets/, with forward slashes'];
  }
  // AAPT omits underscored directories, hidden files and common source-control and backup entries.
  const excluded = parts.find((part, i) => part.startsWith('.') || /^(?:cvs|thumbs\.db|picasa\.ini)$/i.test(part) ||
    part.endsWith('~') || (i < parts.length - 1 ? part.startsWith('_') : /\.scc$/i.test(part)));
  if (excluded) return [`media_session.default_artwork: Android omits ${excluded} from packaged assets`];
  let parent = dir;
  for (const part of cover.split('/')) {
    if (!readdirSync(parent).includes(part)) return ['media_session.default_artwork must match the case of the bundled path'];
    parent = resolve(parent, part);
  }
  return [];
}

/** The name Apple gives an Icon Composer project: its directory's stem. */
export const projectName = (path) => path.split('/').filter(Boolean).at(-1).replace(/\.icon$/, '');

/** The names Apple gives the primary icon, lower-cased: `AppIcon`, and a selected Icon Composer
 * project's. */
const primaryNames = (manifest) => ['appicon', ...(manifest.host?.ios?.icon ? [projectName(manifest.host.ios.icon).toLowerCase()] : [])];

/** Each alternate's problems (LLP 1163.000 D1): a name used once regardless of case and not the
 * primary's, and its icons checked as the app's are, with at least one square `any` or
 * `maskable` file for its light slot. */
function alternateProblems(manifest, dir) {
  const seen = new Map(), reserved = primaryNames(manifest);
  return alternateIcons(manifest).flatMap(({ name, manifest: fragment }, i) => {
    const at = `alternate_icons[${i}]`, problems = [], key = name.toLowerCase();
    if (seen.has(key)) problems.push(`${at}.name: "${name}" is alternate_icons[${seen.get(key)}]'s name too, regardless of case; name each alternate once`);
    else seen.set(key, i);
    if (reserved.includes(key)) problems.push(`${at}.name: "${name}" is the primary icon's name on Apple; choose another`);
    const files = iconListProblems(fragment, dir);
    if (files.length) return [...problems, ...files];
    const square = fragment.icons.some((entry) => {
      const file = iconFile(dir, entry.src);
      return purposes(entry).some((p) => p === 'any' || p === 'maskable') && fits(file, 'square');
    });
    if (!square) problems.push(`${at}.icons: none is a square "any" or "maskable" file, which the alternate's light slot takes; add one`);
    return problems;
  });
}

function iconListProblems(manifest, dir) {
  return ['light', 'dark'].flatMap((scheme) => {
    const { field, entries } = list(manifest, scheme);
    return entries.flatMap((entry, i) => {
      const at = `${field}[${i}]`, problems = [];
      if (scheme === 'dark' && purposes(entry).some((p) => p !== 'any'))
        problems.push(`${at}.purpose: "${entry.purpose}"; a dark icon is "any" only, since no host varies a mask or a glyph with the scheme`);
      if (!entry.src.startsWith('assets/') || entry.src.split('/').includes('..'))
        return [...problems, `${at}.src: ${entry.src} is outside assets/, the directory the web root serves; move it under assets/`];
      if (!existsSync(resolve(dir, entry.src))) return [...problems, `${at}.src: ${entry.src} does not exist`];
      const file = iconFile(dir, entry.src);
      if (!file) return [...problems, `${at}.src: ${entry.src} is not a PNG, SVG or ICO`];
      if (entry.sizes !== undefined && entry.sizes.split(' ').filter(Boolean).sort().join(' ') !== file.sizes.split(' ').sort().join(' '))
        problems.push(`${at}.sizes: "${entry.sizes}", but ${entry.src} is ${file.sizes}; write "${file.sizes}" or leave sizes out`);
      const types = file.format === 'ico' ? ICO_TYPES : [TYPES[file.format]];
      if (entry.type !== undefined && !types.includes(entry.type))
        problems.push(`${at}.type: "${entry.type}", but ${entry.src} is ${types[0]}; write "${types[0]}" or leave type out`);
      return problems;
    });
  });
}

/** The file a host slot takes (LLP 1163 D5), or null when nothing fits. `slot` names the
 * `scheme` ('light' or 'dark'), `purposes` in order of preference, `shape` ('square', 'any', or a
 * width-to-height ratio such as 16 / 9), `px` (its width in pixels), `formats`, and `name` for
 * messages; `native` refuses a file smaller than the slot (the web links it, and the browser
 * scales it), `opaque` ('refuse' or 'skip') a file with transparent pixels, and `glyph` one
 * with none. */
export function pickIcon(manifest, dir, slot) {
  const { field, entries } = list(manifest, slot.scheme ?? 'light'), shape = slot.shape ?? 'square';
  // A raster fills the slot when it is at least the slot's width, and its height at the slot's shape.
  const tall = shape === 'any' ? 0 : Math.round(slot.px / (shape === 'square' ? 1 : shape));
  const fills = ({ file }) => file.width >= slot.px && file.height >= tall;
  const candidates = entries.map((entry, index) => ({ entry, index, file: iconFile(dir, entry.src) })).filter(({ file }) => file && slot.formats.includes(file.format) && fits(file, shape));
  let small = null, clear = null;
  for (const purpose of slot.purposes) {
    let usable = candidates.filter(({ entry }) => purposes(entry).includes(purpose));
    // Where the slot needs an opaque file, one with transparent pixels is passed over, and refused only when
    // nothing opaque fills the slot.
    if (slot.opaque) usable = usable.filter((candidate) => {
      if (candidate.file.format !== 'png' || opaque(candidate.file.path)) return true;
      if (slot.opaque === 'refuse' && fills(candidate)) clear ??= candidate;
      return false;
    });
    const rasters = usable.filter(({ file }) => file.format !== 'svg');
    const large = rasters.filter(fills).sort((a, b) => a.file.width - b.file.width || a.index - b.index);
    const pick = usable.find(({ file }) => file.format === 'svg') ?? large[0]
      ?? (slot.native ? null : rasters.sort((a, b) => b.file.width - a.file.width || a.index - b.index)[0]);
    if (!pick) {
      // The refusal names the largest candidate, the one nearest the slot.
      for (const raster of rasters) if (!small || raster.file.width > small.file.width) small = raster;
      continue;
    }
    if (slot.glyph && opaque(pick.file.path))
      throw new Error(`${field}[${pick.index}]: ${pick.entry.src} is "monochrome" but has no transparent pixels, so ${slot.name} would be a solid square; draw the glyph on a transparent background`);
    return { ...pick.file, src: pick.entry.src, index: pick.index, field };
  }
  if (clear) throw new Error(`${field}[${clear.index}]: ${clear.entry.src} has transparent pixels, and ${slot.name} must be opaque; use an opaque file of at least ${slot.px} px`);
  if (small) throw new Error(`${field}[${small.index}]: ${small.entry.src} is ${small.file.width}×${small.file.height} px, and ${slot.name} needs at least ${slot.px}${tall && tall !== slot.px ? `×${tall}` : ''} px; use a larger file`);
  return null;
}
function fits(file, shape) {
  if (shape === 'any') return true;
  if (file.format === 'svg') return file.ratio === null ? shape === 'square' : Math.abs(file.ratio - (shape === 'square' ? 1 : shape)) < 0.01;
  return shape === 'square' ? file.width === file.height : Math.abs(file.width / file.height - shape) < 0.01;
}

/** The PNG at `path` as { width, height, data }, its pixels in 8-bit RGBA (`decodePng`). */
export const readPng = (path) => decodePng(readFileSync(path));
/** The PNG's alpha per pixel, row by row. */
export function pngAlpha(path) {
  const { width, height, data } = readPng(path), alpha = new Uint8Array(width * height);
  for (let i = 0; i < alpha.length; i++) alpha[i] = data[4 * i + 3];
  return { width, height, alpha };
}

/** `image` shrunk to `width` × `height` by area (`shrink`) in premultiplied alpha, so a transparent pixel's colour
 * does not bleed into its neighbours. */
export function resize(image, width, height) {
  const premultiplied = new Uint8Array(image.data.length);
  for (let i = 0; i < premultiplied.length; i += 4) {
    const a = image.data[i + 3];
    for (let c = 0; c < 3; c++) premultiplied[i + c] = Math.round((image.data[i + c] * a) / 255);
    premultiplied[i + 3] = a;
  }
  const out = shrink({ width: image.width, height: image.height, data: premultiplied }, width, height);
  for (let i = 0; i < out.data.length; i += 4) {
    const a = out.data[i + 3];
    for (let c = 0; c < 3; c++) out.data[i + c] = a ? Math.min(255, Math.round((out.data[i + c] * 255) / a)) : 0;
  }
  return out;
}
/** A `width` × `height` canvas of one colour ([r, g, b, a]), with `image` composited over it at `x`, `y`. */
export function placeRgba(width, height, image = null, x = 0, y = 0, colour = [0, 0, 0, 0]) {
  const data = new Uint8Array(width * height * 4);
  for (let i = 0; i < width * height; i++) data.set(colour, 4 * i);
  if (image) for (let row = 0; row < image.height; row++) for (let column = 0; column < image.width; column++) {
    if (y + row < 0 || y + row >= height || x + column < 0 || x + column >= width) continue;
    const to = ((y + row) * width + x + column) * 4, from = (row * image.width + column) * 4;
    const over = image.data[from + 3] / 255, under = (data[to + 3] / 255) * (1 - over), out = over + under;
    for (let c = 0; c < 3; c++) data[to + c] = out ? Math.round((image.data[from + c] * over + data[to + c] * under) / out) : 0;
    data[to + 3] = Math.round(out * 255);
  }
  return { width, height, data };
}
const opacity = new Map();
/** Whether every pixel of the PNG is opaque: from its header when it has no alpha channel and no tRNS chunk, else
 * from its pixels. */
export function opaque(path) {
  const { mtimeMs, size } = statSync(path), key = `${path}\0${mtimeMs}\0${size}`;
  if (!opacity.has(key)) {
    const bytes = readFileSync(path), colour = bytes[25];
    let keyed = false;
    for (let at = 8; at + 8 <= bytes.length && !keyed;) {
      const type = bytes.toString('latin1', at + 4, at + 8);
      if (type === 'IDAT') break;
      keyed = type === 'tRNS';
      at += 12 + bytes.readUInt32BE(at);
    }
    opacity.set(key, (colour === 0 || colour === 2) && !keyed ? true : pngAlpha(path).alpha.every((a) => a === 255));
  }
  return opacity.get(key);
}

/** The tinted iOS icon from a `monochrome` PNG (LLP 1163 D3): an opaque grey image whose grey is the glyph's alpha,
 * white on black, the grayscale image Apple asks for. */
export function writeTinted(source, out) {
  const image = readPng(source), data = new Uint8Array(image.data.length);
  for (let i = 0; i < data.length; i += 4) { data.fill(image.data[i + 3], i, i + 3); data[i + 3] = 255; }
  writeFileSync(out, encodePng({ width: image.width, height: image.height, data }));
}

/** Each icon's source and the SHA-256 of its bytes, both schemes, the app's and then each
 * alternate's under its name: what a cache of built icons keys on. */
export function iconDigests(manifest, dir) {
  const digests = (fragment) => ['light', 'dark'].flatMap((scheme) => list(fragment, scheme).entries.map((entry) => {
    const path = resolve(dir, entry.src);
    return [scheme, entry.src, entry.purpose ?? null, existsSync(path) ? createHash('sha256').update(readFileSync(path)).digest('hex') : null];
  }));
  return [...digests(manifest), ...alternateIcons(manifest).flatMap(({ name, manifest: fragment }) => digests(fragment).map((row) => [name, ...row]))];
}

/** `icons` as `manifest.json` publishes them: `sizes` and `type` from each file where the
 * author left them out. */
export function publishedIcons(entries, dir) {
  return entries.map((entry) => {
    const file = iconFile(dir, entry.src);
    return file ? { src: entry.src, sizes: entry.sizes ?? file.sizes, type: entry.type ?? TYPES[file.format], ...(entry.purpose ? { purpose: entry.purpose } : {}) } : entry;
  });
}

const esc = (t) => String(t).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
/** The web's icon links (LLP 1163 D7): a favicon per scheme, the light one last, so a browser
 * that ignores `media` takes it (HTML, "the last one declared"), then the Apple touch icon.
 * `fallback` is the shell's own favicon link, kept when the manifest has none. */
export function webIconLinks(manifest, dir, fallback) {
  // HTML asks no shape of an icon, so with no square one the favicon takes another.
  const pick = (scheme, formats) => ['square', 'any'].reduce((found, shape) => found ?? pickIcon(manifest, dir, { scheme, purposes: ['any'], shape, px: 32, formats, name: 'the favicon' }), null);
  // A raster, then an SVG: a browser that draws SVG icons takes the later link, one that does not the raster.
  const favicons = (scheme) => [pick(scheme, ['png', 'ico']), pick(scheme, ['svg'])].filter(Boolean);
  const link = (file, media) => `<link rel="icon" type="${TYPES[file.format]}" sizes="${file.sizes}" href="./${esc(file.src)}"${media ? ` media="${media}"` : ''}>`;
  const light = favicons('light'), dark = favicons('dark'), same = light.map((f) => f.src).join() === dark.map((f) => f.src).join();
  // With a dark favicon and no light one, the shell's default is the light one.
  const icons = !dark.length || same ? (light.length ? light.map((f) => link(f)) : [fallback])
    : [...dark.map((f) => link(f, DARK)), ...(light.length ? light.map((f) => link(f, LIGHT)) : [fallback.replace(/>$/, ` media="${LIGHT}">`)])];
  const touch = pickIcon(manifest, dir, { purposes: ['maskable', 'any'], px: 180, formats: ['png'], opaque: 'skip', name: 'the Apple touch icon' });
  return [...icons, ...(touch ? [`<link rel="apple-touch-icon" sizes="${touch.sizes}" href="./${esc(touch.src)}">`] : [])].join('\n');
}

/** The page's theme colour in each scheme the manifest names one for (`schemeColours`, LLP 1163 D2): the dark one
 * first, since a browser takes the first `theme-color` whose `media` matches (HTML, "obtain a page's theme color"), and
 * the light one for light alone where dark is left to the browser. A fixed `userInterfaceStyle` takes its side alone,
 * as the page does. */
export function webThemeColors(manifest) {
  const { light, dark } = schemeColours(manifest, 'theme_color');
  const meta = (colour, media) => `<meta name="theme-color" content="${esc(colour)}"${media ? ` media="${media}"` : ''}>`;
  if (light === dark) return light ? [meta(light)] : [];
  return [...(dark ? [meta(dark, DARK)] : []), ...(light ? [meta(light, dark ? null : LIGHT)] : [])];
}

/** The sizes of the Windows executable's icon: the shell's at 100% to 400% scale (Microsoft, "Construct your
 * Windows app's icon"). */
export const WINDOWS_ICON_SIZES = [16, 20, 24, 32, 40, 48, 64, 256];

/** Read a PNG file's bytes and IHDR dimensions once, returning null when the file is missing or not a PNG. */
function readPngFacts(path) {
  if (!existsSync(path)) return null;
  const bytes = readFileSync(path);
  if (bytes.length < 24 || bytes.readUInt32BE(0) !== 0x89504e47 || bytes.toString('latin1', 12, 16) !== 'IHDR') return null;
  const width = bytes.readUInt32BE(16), height = bytes.readUInt32BE(20);
  return { path, format: 'png', width, height, sizes: `${width}x${height}`, bytes };
}

/** The PNG each frame in `WINDOWS_ICON_SIZES` takes (LLP 1163 D6): for each frame size, the smallest square `any`,
 * else `maskable`, PNG of at least that size, or null when the manifest names no Windows icon. Refuses a manifest
 * whose largest qualifying PNG is smaller than 256 px. Reads each candidate PNG once and attaches its `bytes` so
 * hashing and decoding use the exact bytes whose dimensions were checked. */
export function pickWindowsIcons(manifest, dir) {
  const { field, entries } = list(manifest, 'light');
  const candidates = entries
    .map((entry, index) => ({ entry, index, file: readPngFacts(resolve(dir, entry.src)) }))
    .filter(({ file }) => file && file.width === file.height);
  const pick = (px) => {
    let small = null;
    for (const purpose of ['any', 'maskable']) {
      const usable = candidates.filter(({ entry }) => purposes(entry).includes(purpose));
      const large = usable.filter(({ file }) => file.width >= px).sort((a, b) => a.file.width - b.file.width || a.index - b.index);
      if (large[0]) return { ...large[0].file, src: large[0].entry.src, index: large[0].index, field };
      for (const candidate of usable) if (!small || candidate.file.width > small.file.width) small = candidate;
    }
    if (small) throw new Error(`${field}[${small.index}]: ${small.entry.src} is ${small.file.width}×${small.file.height} px, and the Windows icon needs at least ${px} px; use a larger file`);
    return null;
  };
  const largest = pick(WINDOWS_ICON_SIZES.at(-1));
  if (!largest) return null;
  return WINDOWS_ICON_SIZES.map((side) => ({
    side,
    icon: side === WINDOWS_ICON_SIZES.at(-1) ? largest : pick(side),
  }));
}

/** The Windows executable's icon as a compiled resource file, the `.res` form `rc.exe` writes and MSVC's linker
 * takes as an input: an RT_ICON per size, each a PNG, and RT_GROUP_ICON 1 naming them, which Explorer shows and
 * the host loads for its window (LLP 1163 D6). `source` is either one decoded PNG image for every size, a `Map`
 * keyed by size, or a `side => image` lookup returning the picked image for each size in `WINDOWS_ICON_SIZES`. */
export function windowsIconRes(source) {
  const imageFor = typeof source === 'function' ? source : source instanceof Map ? (side) => source.get(side) : () => source;
  const pngs = WINDOWS_ICON_SIZES.map((side) => {
    const image = imageFor(side);
    if (!image) throw new Error(`Windows icon is missing an image for ${side}×${side} px`);
    return encodePng(image.width === side && image.height === side ? image : resize(image, side, side));
  });
  const resource = (type, name, flags, data, language = 0x0409) => {
    const header = Buffer.alloc(32);
    header.writeUInt32LE(data.length, 0); header.writeUInt32LE(32, 4);
    header.writeUInt16LE(0xffff, 8); header.writeUInt16LE(type, 10);
    header.writeUInt16LE(0xffff, 12); header.writeUInt16LE(name, 14);
    header.writeUInt16LE(flags, 20); header.writeUInt16LE(language, 22);
    return Buffer.concat([header, data, Buffer.alloc((4 - (data.length % 4)) % 4)]);
  };
  const group = Buffer.alloc(6 + 14 * pngs.length);
  group.writeUInt16LE(1, 2); group.writeUInt16LE(pngs.length, 4);
  WINDOWS_ICON_SIZES.forEach((side, i) => {
    const at = 6 + 14 * i;
    group[at] = group[at + 1] = side >= 256 ? 0 : side;
    group.writeUInt16LE(1, at + 4); group.writeUInt16LE(32, at + 6);
    group.writeUInt32LE(pngs[i].length, at + 8); group.writeUInt16LE(i + 1, at + 12);
  });
  // RT_ICON is 3 and RT_GROUP_ICON 14; a .res file starts with an empty entry.
  return Buffer.concat([resource(0, 0, 0, Buffer.alloc(0), 0), ...pngs.map((png, i) => resource(3, i + 1, 0x1010, png)), resource(14, 1, 0x1030, group)]);
}
