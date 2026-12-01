#!/usr/bin/env bun
// The scroll render bench (LLP 1144 D6, D7), on an iOS simulator. README.md says what each job holds.
//   bun bench/scroll-render/run.mjs known [--sim <udid>] [--bundle <Scroll Render.app>]
//   bun bench/scroll-render/run.mjs run [--cases a,b | --hourly] [--apps exact,uikit] [--sim <udid>] [--check] [--walk]
//   bun bench/scroll-render/run.mjs admit [--cases a,b | --hourly] [--launches 10]
// Without --sim it makes a simulator on the pinned device and runtime and deletes it after.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import process from 'node:process';
import { recorderEnv } from '../../host/apple/feel/probe.mjs';
import { readTree } from '../../host/apple/elements.mjs';
import { openTouches } from '../../host/apple/touches.mjs';
import { hingeHelper } from '../../scripts/duo/hinge.mjs';
import { admitted, CHURN, checkLines, churnRow, compare, fields, LAUNCHES, merged, mismatch, outcome, qualified, ratios, remeasured, serialize } from './baseline.mjs';
import { cases, HOURLY, inks, MIN_FLING_TRAVEL, REPLACE_AT, spec, WALK_CASE } from './cases.mjs';

const HERE = import.meta.dirname, ROOT = resolve(HERE, '../..');
const USAGE = 'usage: bun bench/scroll-render/run.mjs known [--sim <udid>] [--bundle <Scroll Render.app>]\n'
  + '       bun bench/scroll-render/run.mjs run [--cases a,b | --hourly] [--apps exact,uikit] [--sim <udid>] [--check] [--walk]\n'
  + '       bun bench/scroll-render/run.mjs admit [--cases a,b | --hourly] [--launches 10]\n'
  + '       bun bench/scroll-render/run.mjs images [--sim <udid>] [--bundle <Duo Lab.app>]';
/** The device and runtime the baselines are for */
export const PINNED = { device: 'com.apple.CoreSimulator.SimDeviceType.iPhone-Duo', runtime: 'com.apple.CoreSimulator.SimRuntime.iOS-27-1' };
export const APPS = {
  exact: { id: JSON.parse(readFileSync(join(HERE, 'app.json'), 'utf8')).id, label: 'Exact' },
  uikit: { id: 'dev.exact.scrollrender.uikit', label: 'UIKit' },
  duolab: { id: JSON.parse(readFileSync(join(HERE, '../../apps/duo-lab/app.json'), 'utf8')).app.id, label: 'Duo Lab' },
  images: { id: 'dev.exact.scrollrender.images', label: 'UIKit Images' },
};
const PICTURES = join(HERE, 'assets/pictures');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- known counts (D6) ---------------------------------------------------------------------------------------------

/** The features the screen of known counts has (app.contract, `Known`): the box shadow's mask beside the mask image,
 * and no `shadow`, since Exact casts a box shadow through a path */
export const KNOWN_FEATURES = { mask: 2, group: 1, shadow: 0, corner: 1, filter: 0, rasterize: 0, material: 1 };

/** Where the recorder's inventory and the stopped recording's differ, and where either differs from the screen's
 * known features or finds no backdrop layer in its material: a list of sentences, empty when they agree. */
export function agreement(recorded, stopped, known = KNOWN_FEATURES) {
  const out = [];
  for (const key of ['mounted', 'layers', 'bounds']) {
    if (recorded[key] !== stopped[key]) out.push(`${key}: the recorder counts ${recorded[key]}, the stopped recording ${stopped[key]}`);
  }
  for (const [name, count] of Object.entries(known)) {
    const a = recorded.features?.[name], b = stopped.features?.[name];
    if (JSON.stringify(a) !== JSON.stringify(b)) out.push(`features.${name}: the recorder counts ${JSON.stringify(a)}, the stopped recording ${JSON.stringify(b)}`);
    if (a?.[0] !== count) out.push(`features.${name}: the screen has ${count}, the recorder counts ${a?.[0]}`);
  }
  for (const name of ['backdrop', 'portal']) {
    const a = recorded.private?.[name], b = stopped.private?.[name];
    if (JSON.stringify(a) !== JSON.stringify(b)) out.push(`private.${name}: the recorder counts ${JSON.stringify(a)}, the stopped recording ${JSON.stringify(b)}`);
  }
  // Only a class name tells a backdrop layer: on a runtime where the recorder finds none in a material, it is blind
  if (!Array.isArray(recorded.private?.backdrop) || recorded.private.backdrop[0] < known.material) {
    out.push(`private.backdrop: the recorder finds ${JSON.stringify(recorded.private?.backdrop)} under ${known.material} material; this runtime's backdrop layer is not CABackdropLayer`);
  }
  return out;
}

async function known(bench) {
  const app = bench.apps.exact;
  // The screen of known counts is the Exact app's alone: it holds Exact's two inventories to each other
  const tmp = join(simctl(['get_app_container', bench.udid, app.id, 'data']), 'tmp');
  for (const name of existsSync(tmp) ? readdirSync(tmp) : []) if (name.startsWith('trace-recording-')) rmSync(join(tmp, name));
  const recorder = await launch(bench, 'exact', { name: 'known', screen: 'known' }, 'rest', 'known');
  // The screen records itself from 1.5 s to 3 s after it shows; its trace is saved as the recording stops
  const saved = await until('the screen saved no recording', 30_000, () => existsSync(tmp) && readdirSync(tmp).find((n) => n.startsWith('trace-recording-')));
  const recording = await until('the recording\'s trace was not whole', 5_000, () => { try { return JSON.parse(readFileSync(join(tmp, saved), 'utf8')); } catch { return null; } });
  writeFileSync(join(bench.out, 'recording.json'), JSON.stringify(recording, null, 1));
  if (!recording.render) throw new Error('the stopped recording has no render inventory: was its view in a window?');
  const inventory = await recorder.ask({ label: 'known' });
  const differences = inventory.settled ? agreement(inventory, recording.render) : [`the recorder's inventory did not settle in ${inventory.tries} reads`];
  writeFileSync(join(bench.out, 'known.json'), JSON.stringify({ recorder: inventory, stopped: recording.render, differences }, null, 1));
  console.log(differences.length ? `the inventories disagree:\n  ${differences.join('\n  ')}` : `the inventories agree: ${inventory.mounted} mounted, ${inventory.layers} shown, features ${JSON.stringify(inventory.features)}`);
  return differences.length ? 1 : 0;
}

// ---- the cases (D7) ------------------------------------------------------------------------------------------------

/** The fields of an inventory a baseline holds: its structure, never a walk's time or an object's identity */
export function structural(inv) {
  const { k, t, ms, tries, label, why, settled, pending, pendingSeen, visited, scroller, style, ...held } = inv;
  return held;
}

/** The top, three offsets inside and the end of `scroller`'s range, in points */
export function offsets(scroller) {
  const top = -scroller.inset[0], end = rangeEnd(scroller);
  return [0, 0.25, 0.5, 0.75, 1].map((f) => Math.round(top + (end - top) * f));
}
const rangeEnd = ({ contentSize, size, inset }) => Math.max(-inset[0], contentSize[1] + inset[2] - size[1]);

/** Whether `scroller` stands at offset `y`, or at its end where `y` lies past it: a list whose rows refine their
 * estimated heights as they show moves its end, and the recorder keeps a move within the range */
export function reached(scroller, y) {
  const at = scroller?.offset?.[1], end = scroller && rangeEnd(scroller);
  return at != null && (Math.abs(at - y) <= 0.5 || (y > end && Math.abs(at - end) <= 0.5));
}

/** The rendition each source is shown as on the pinned simulator, whose display has no headroom above SDR white: an
 * HDR one (`sdr`) as an SDR picture, or as one tagged above SDR white on a layer of standard range, which Core Animation
 * renders in SDR (CALayer.h) */
export const RENDITIONS = {
  srgb: { space: 'kCGColorSpaceSRGB', bitsPerComponent: 8 },
  p3: { space: 'kCGColorSpaceDisplayP3', bitsPerComponent: 8 },
  deep: { space: 'kCGColorSpaceDisplayP3', bitsPerComponent: 16 },
  gainmap: { space: 'kCGColorSpaceDisplayP3', bitsPerComponent: 8, sdr: true },
  pq: { sdr: true },
  hlg: { sdr: true },
};

/** The size a row's picture is shown at, in points, by the row's kind (`PictureRow` in app.contract, `rebuild` in
 * uikit/App.swift) */
export const PICTURE_SIZES = { large: [160, 107], cover: [96, 96] };
const pictureSize = (kind) => PICTURE_SIZES[kind] ?? [80, 53];

/** The elements of `tree` the scroller in `inv` shows, and the rows of the case whose text they show */
function onScreen(rows, inv, tree) {
  const [x, y, w, h] = inv.scroller.frame;
  const inside = (e) => { const [ex, ey, ew, eh] = e.frame; return ex < x + w && ex + ew > x && ey < y + h && ey + eh > y; };
  const byLabel = new Map(rows.map((r) => [r.label, r]));
  const shown = tree.elements.filter(inside);
  const texts = shown.filter((e) => e.type === 'StaticText' && e.label);
  return { shown, texts, byLabel, rowsShown: texts.filter((e) => byLabel.has(e.label)).map((e) => ({ row: byLabel.get(e.label), element: e })) };
}

/** What a screen at one offset shows that its case does not: no row of it, rows that are not one run filling the port,
 * text no row of it has, rows whose text no layer draws, and pictures missing from their rows, at another size or not
 * as their intended rendition. `tree` is the touch runner's elements, whole, `inv` the recorder's inventory there,
 * `rows` the case's (app.ts). Empty when the screen shows its case. */
export function qualify(rows, inv, tree, pictures) {
  const problems = [];
  if (!inv.scroller) return ['no scroller is shown'];
  const { shown, texts, byLabel, rowsShown } = onScreen(rows, inv, tree);
  if (!rowsShown.length) problems.push('no row of the case shows');
  else problems.push(...gaps(rows, rowsShown, inv.scroller.frame));
  for (const e of texts) if (!byLabel.has(e.label)) problems.push(`shows text no row has: ${JSON.stringify(e.label)}`);
  // A layer of text for each row whose text shows: an accessibility label shows even where nothing is drawn
  const drawn = inv.kinds?.text ?? 0;
  if (drawn < rowsShown.length) problems.push(`shows ${rowsShown.length} rows' text and draws ${drawn} layers of text`);
  const columns = inv.storage?.imageColumns ?? [];
  const col = (name) => columns.indexOf(name);
  for (const { row, element: caption } of rowsShown.filter(({ row }) => row.file)) {
    // The picture labelled with its file on the caption's line
    const e = shown.find((p) => p.type === 'Image' && p.label === row.file && p.frame[1] < caption.frame[1] + caption.frame[3] && p.frame[1] + p.frame[3] > caption.frame[1]);
    if (!e) { problems.push(`${JSON.stringify(row.label)} shows no ${row.file}`); continue; }
    const [w, h] = pictureSize(row.kind);
    if (Math.abs(e.frame[2] - w) > 0.5 || Math.abs(e.frame[3] - h) > 0.5) problems.push(`${row.file} is shown at ${e.frame[2]} by ${e.frame[3]}, not ${w} by ${h}`);
    const want = RENDITIONS[pictures.find((p) => p.file === row.file)?.space];
    if (!want) continue;
    // The picture's layer: of the inventory's pictures, the one its element overlaps most
    const [ex, ey, ew, eh] = e.frame;
    const overlap = (img) => Math.max(0, Math.min(ex + ew, img[col('x')] + img[col('width')]) - Math.max(ex, img[col('x')]))
      * Math.max(0, Math.min(ey + eh, img[col('y')] + img[col('height')]) - Math.max(ey, img[col('y')]));
    const layer = (inv.storage?.images ?? []).toSorted((a, b) => overlap(b) - overlap(a))[0];
    if (!layer || overlap(layer) <= 0) { problems.push(`${row.file} has no picture under it`); continue; }
    const got = { space: layer[col('space')], bitsPerComponent: layer[col('bitsPerComponent')], headroom: layer[col('headroom')], range: layer[col('range')] };
    if (want.space && got.space !== want.space) problems.push(`${row.file} is shown in ${got.space}, not ${want.space}`);
    if (want.bitsPerComponent && got.bitsPerComponent !== want.bitsPerComponent) problems.push(`${row.file} is shown at ${got.bitsPerComponent} bits, not ${want.bitsPerComponent}`);
    if (want.sdr && got.headroom > 1 && got.range !== 'standard') problems.push(`${row.file} is shown above SDR white (headroom ${got.headroom}, range ${got.range}) on a display with none`);
  }
  return problems;
}

/** Where the rows shown are not one run that fills the port: a row missing between two shown, or an edge of the port
 * with no row near it while the case has rows beyond that edge */
function gaps(rows, rowsShown, [, y, , h]) {
  const problems = [], shown = rowsShown.toSorted((a, b) => a.row.index - b.row.index);
  for (let i = 1; i < shown.length; i++) {
    const a = shown[i - 1].row.index, b = shown[i].row.index;
    if (b !== a + 1) problems.push(a === b ? `shows row ${a} twice` : `shows rows ${a} and ${b} and none between`);
  }
  const top = Math.min(...shown.map(({ element: e }) => e.frame[1])), bottom = Math.max(...shown.map(({ element: e }) => e.frame[1] + e.frame[3]));
  if (shown[0].row.index > rows[0].index && top - y > EDGE) problems.push(`shows no row in the top ${Math.round(top - y)} pt of the port`);
  if (shown.at(-1).row.index < rows.at(-1).index && y + h - bottom > EDGE) problems.push(`shows no row in the bottom ${Math.round(y + h - bottom)} pt of the port`);
  return problems;
}
/** The most room, in points, between a port's edge and the nearest caption where rows fill the port: a large picture's
 * row, the tallest at 123 pt, centres its caption, which leaves at most about 103 */
const EDGE = 120;

/** Where the text rows a capture read (`read`: each row's `near` and `hue` counts of the case's three inks,
 * {"op":"inks"}) do not show their inks: one ink in a single-ink case and no pixel of the others' hues, each of the
 * three in a case of runs. Through a path that reads the case's space a row's ink must show as itself (`near`); else
 * its hue must, which tells coloured text from black, and the inks are reported unverified. Emoji rows are left out:
 * their glyphs carry colours of their own. */
export function inkProblems(c, read, path) {
  const exact = reads(path, c.space);
  const used = c.ink === 'runs' ? [0, 1, 2] : [0], problems = [];
  for (const [label, { near, hue }] of Object.entries(read)) {
    for (const k of used) if ((exact ? near : hue)[k] < MIN_INK_PIXELS) problems.push(`${JSON.stringify(label)} shows too little of ink ${k}`);
    if (c.ink !== 'runs') for (const k of [1, 2]) if (hue[k] > 0) problems.push(`${JSON.stringify(label)} shows ink ${k} in a single-ink case`);
  }
  return exact ? { problems } : { unverified: `the capture path does not read ${c.space}`, problems };
}
/** Whether a capture path that read the controls as `path` reads colours in the case's `space` */
const reads = (path, space) => (space === 'hdr' ? path.hdr : space === 'p3' ? path.p3 : path.srgb);
/** The pixels of an ink a text row must show: glyph strokes at 17 pt hold hundreds at 3× */
const MIN_INK_PIXELS = 20;

/** A case's five offsets at rest after one warming pass over them, each qualified where its screen settled at the
 * offset asked; the warming pass's inventories, the first reveal, are kept apart. What the screen shows that the case
 * does not is in `problems`; what kept the bench from reading it, in `unmeasured` (LLP 1144 D7, `--check`). */
async function atRest(bench, app, c) {
  const recorder = await launch(bench, app, c, 'rest', `${c.name}-rest`);
  const first = await recorder.ask({ label: 'launch' });
  if (!first.scroller) return first.settled ? { qualified: false, problems: ['no scroller is shown'] } : { qualified: false, problems: [], unmeasured: ['did not settle within 5 s at launch'] };
  const firstReveal = [], measured = [], heights = [first.scroller.contentSize[1]];
  let last = first;
  for (const y of offsets(first.scroller)) {
    last = await recorder.ask({ offset: [0, y], label: `warm ${y}` });
    firstReveal.push({ offset: y, settled: last.settled, inventory: last.settled ? structural(last) : null });
    heights.push(last.scroller?.contentSize[1]);
  }
  const sized = await holdSize(recorder, last.scroller ?? first.scroller, heights);
  if (!sized.scroller) return { qualified: false, problems: [], unmeasured: [`the content's size did not hold over ${SIZING_PASSES} passes: ${sized.heights.join(', ')} pt`], firstReveal };
  const at = offsets(sized.scroller);
  const rows = bench.rows(c), pictures = bench.pictures;
  let colours, inks;
  for (const y of at) {
    const inv = await recorder.ask({ offset: [0, y], label: `at ${y}` });
    const stood = inv.scroller?.offset?.[1];
    const tree = inv.settled ? await readTree((r) => bench.touches.ask(r)) : null;
    // What the screen showed at the top, for comparing the twins' layouts
    if (tree && y === at[0]) writeFileSync(join(bench.out, `${app}-${c.name}-tree.json`), JSON.stringify(tree.elements, null, 1));
    // Content is judged only on a read the bench could read
    // A settled screen that shows no scroller is read, and `qualify` says so
    const unmeasured = unread({ at: y, settled: !!tree, stood, reached: !!tree && (!inv.scroller || reached(inv.scroller, y)), cut: tree?.truncated ? tree.elements.length : 0,
      end: tree && inv.scroller && y === at.at(-1) ? rangeEnd(inv.scroller) : null, pending: inv.pending, app, style: inv.style, appearance: c.appearance });
    const problems = unmeasured.length ? [] : qualify(rows, inv, tree, pictures);
    if (!unmeasured.length && y === at[0] && c.screen === 'colours') {
      // The solid swatches wholly shown at the top, through the capture path the controls qualified
      const [sx, sy, sw, sh] = inv.scroller.frame;
      const whole = ([x, y, w, h]) => w > 0 && h > 0 && x >= sx && y >= sy && x + w <= sx + sw && y + h <= sy + sh;
      const swatches = tree.elements.filter((e) => /^swatch-\d+$/.test(e.label ?? '') && whole(e.frame));
      const answer = await recorder.ask({ op: 'capture', rects: swatches.map((e) => e.frame) }, 'capture');
      if (answer.error) unmeasured.push(`the capture: ${answer.error}`);
      else if (!bench.capture[app]?.srgb) unmeasured.push('the capture path does not read the controls\' sRGB colours, so no colour is checked');
      else {
        colours = colourProblems(c, Object.fromEntries(swatches.map((e, i) => [e.label, { read: answer.patches[i], painted: answer.painted[i] }])), bench.capture[app]);
        problems.push(...colours.problems);
      }
    }
    if (!unmeasured.length && y === at[0] && c.screen === 'text') {
      // The rows' inks at the top, emoji rows aside
      const shown = onScreen(rows, inv, tree).rowsShown.filter(({ row }) => row.kind !== 'emoji');
      const answer = await recorder.ask({ op: 'inks', rects: shown.map(({ element }) => element.frame), inks: spec(c).inks.map((i) => i.linear) }, 'inks');
      if (answer.error) unmeasured.push(`the capture: ${answer.error}`);
      else {
        const read = Object.fromEntries(shown.map(({ row }, i) => [row.label, { near: answer.near[i], hue: answer.hue[i] }]));
        inks = { read, ...inkProblems(c, read, bench.capture[app]) };
        problems.push(...inks.problems);
      }
    }
    measured.push({ offset: y, reached: stood, settled: inv.settled, problems, unmeasured, ms: inv.ms, visited: inv.visited, pendingSeen: inv.pendingSeen, inventory: structural(inv) });
  }
  return { qualified: measured.every((m) => !m.problems.length && !m.unmeasured.length), offsets: at, measured, firstReveal, colours, inks };
}

/** What kept one read of a case from being read, where a read is the screen settled at the offset it asked for (`at`):
 * not settling, standing elsewhere or short of the content's end (`end`, for the last offset), a cut accessibility
 * tree, Exact's pending work unreported, or the other appearance. Empty when the bench could read the screen, and only
 * then is its content judged (LLP 1144 D7, `--check`). */
export function unread({ at, settled, stood, reached: there, cut, end, pending, app, style, appearance = 'light' }) {
  if (!settled) return [`did not settle within 5 s at ${at}`];
  const out = [];
  if (!there) out.push(`reached ${stood}, not ${at}`);
  if (end != null && Math.abs(stood - end) > 0.5) out.push(`stood at ${stood}, ${Math.round(end - stood)} pt short of the content's end`);
  if (cut) out.push(`the accessibility tree was cut at ${cut} elements`);
  if (app === 'exact' && pending === 'unreported') out.push(UNREPORTED);
  if (style !== appearance) out.push(`showed ${style} appearance, not ${appearance}`);
  return out;
}

/** `scroller` once its content's size holds (LLP 1144 D7): as it stands where the warming pass saw one size
 * (`heights`); else after passes through its whole range, a viewport at a time, until one pass sees one size, since a
 * list that sizes its rows only as they show changes its size as they first show. No scroller where no pass does. */
export async function holdSize(recorder, scroller, heights) {
  for (let pass = 0; new Set(heights).size > 1; pass++) {
    if (pass === SIZING_PASSES) return { heights };
    heights = [scroller.contentSize[1]];
    const step = Math.max(1, scroller.size[1] - scroller.inset[0] - scroller.inset[2]);
    for (let y = -scroller.inset[0]; ; y += step) {
      scroller = (await recorder.ask({ offset: [0, y], label: `size ${y}` })).scroller ?? scroller;
      heights.push(scroller.contentSize[1]);
      if (y >= rangeEnd(scroller)) break;
    }
  }
  return { scroller };
}
const SIZING_PASSES = 3;

/** An Exact inventory or idle check that had no count of the app's pending work */
const UNREPORTED = 'the Exact app reported no count of its pending work, so a screen could settle before its pictures and text '
  + 'show; build it with EXACT_INSPECT, as host/apple/build.mjs builds a development build, and check PendingWorkIOS.swift';

/** The changing screen's rows once it has made `versions` replacements: each row's text and picture at that version
 * (`BenchRow` in app.contract, `show` in uikit/App.swift) */
export function changedRows(rows, versions) {
  return rows.map((r) => ({ ...r, label: `${r.label}, version ${versions}`, file: `srgb-small-${(r.index + versions) % 4}.png` }));
}

/** One scripted fling from the top, up the screen, marked for churn from once the app has settled until it settles
 * again: qualified by its travel and deceleration short of the content's end, and on the changing screen by every
 * replacement made and shown as a screen at rest is; retried once when it does not qualify */
async function overGesture(bench, app, c) {
  const tries = [];
  for (let attempt = 1; attempt <= 2; attempt++) {
    const recorder = await launch(bench, app, c, 'churn', `${c.name}-churn-${attempt}`);
    const idle = await recorder.ask({ op: 'idle' }, 'idle');
    const screen = await bench.touches.ask({ op: 'screen' });
    const [w, h] = screen.displays?.[0] ?? bench.screen;
    const from = [Math.round(w / 2), Math.round(h * 0.8)], to = [Math.round(w / 2), Math.round(h * 0.3)];
    await recorder.mark(true);
    const drag = await bench.touches.ask({ op: 'drag', point: from, to, press: 0.05, hold: 0, velocity: FLING_SPEED, screen: from, screenTo: to, display: [w, h] }, 30_000);
    if (drag.error) throw new Error(`the fling: ${drag.error}`);
    // Ended once the scroller neither tracks nor decelerates and the recorder has written nothing for 400 ms
    const rested = await until('', 10_000, () => { const m = recorder.lines('m').at(-1); return m && !m.tr && !m.de && recorder.quiet(400); }).catch(() => false);
    // The mark ends once the app has done what the fling started: a raster or picture set late is the fling's churn
    const after = await recorder.ask({ op: 'idle' }, 'idle');
    const churn = await recorder.mark(false);
    const motion = recorder.lines('m');
    const travel = motion.length ? Math.abs(motion.at(-1).y - motion[0].y) : 0;
    // A fling that does not qualify could not be measured; a changing screen that shows the wrong rows is wrong
    const problems = [], unmeasured = [];
    if (!idle.settled) unmeasured.push(`did not settle before the fling (${idle.pending} pending)`);
    if (idle.style !== (c.appearance ?? 'light')) unmeasured.push(`showed ${idle.style} appearance, not ${c.appearance ?? 'light'}`);
    if (app === 'exact' && idle.pending === 'unreported') unmeasured.push(UNREPORTED);
    if (!rested) unmeasured.push('did not come to rest within 10 s');
    if (!after.settled) unmeasured.push(`did not settle after the fling (${after.pending} pending)`);
    if (travel < MIN_FLING_TRAVEL) unmeasured.push(`travelled ${Math.round(travel)} pt, under ${MIN_FLING_TRAVEL}`);
    if (!motion.some((m) => m.de)) unmeasured.push('did not decelerate');
    // A fling that runs into the content's end bounces back from it, and its travel is the content's, not the fling's
    const furthest = Math.max(...motion.map((m) => m.y));
    if (motion.length && furthest > motion.at(-1).y + 0.5) unmeasured.push(`ran into the content's end at ${Math.round(furthest)} pt and came back to ${Math.round(motion.at(-1).y)}`);
    let replaced = null;
    // The changing screen's rows are judged only after a fling that qualified (LLP 1144 D7)
    if (c.screen === 'changing' && !unmeasured.length) {
      const inv = await recorder.ask({ label: 'flung' });
      const tree = inv.settled ? await readTree((r) => bench.touches.ask(r)) : null;
      const label = tree?.elements.find((e) => /^Replacements: \d+$/.test(e.label ?? ''))?.label;
      replaced = label ? Number(label.split(': ')[1]) : null;
      if (!tree) unmeasured.push('did not settle within 5 s after the fling');
      else if (tree.truncated) unmeasured.push(`the accessibility tree was cut at ${tree.elements.length} elements`);
      else {
        if (replaced !== REPLACE_AT.length) problems.push(`made ${replaced} of ${REPLACE_AT.length} replacements`);
        problems.push(...qualify(changedRows(bench.rows(c), REPLACE_AT.length), inv, tree, bench.pictures));
      }
    }
    tries.push({ attempt, travel: Math.round(travel), updates: churn.updates, replaced, problems, unmeasured, churn: structuralChurn(churn) });
    if (!problems.length && !unmeasured.length) break;
  }
  const last = tries.at(-1);
  return { qualified: !last.problems.length && !last.unmeasured.length, ...last, attempts: tries.length, earlier: tries.slice(0, -1) };
}
/** Whether the walk at rest moves a reported count (LLP 1144 D6, "Cost"), on `WALK_CASE` in the Exact app with the
 * churn hook on and the screen settled. A marked interval in which the recorder reads five inventories, each settled,
 * must count the sets, sources, bytes and sources that cannot be sized that a marked interval of the same length
 * without them counts. That second interval must count none (else the screen was not at rest), and a mark that moves
 * the list a viewport must count sets (else the hook is not counting). A count the walk moves is a regression only if
 * a second pair of intervals moves it again; updates and phase callbacks the walk adds are reported. */
async function walkCost(bench) {
  const out = { case: WALK_CASE, problems: [], unmeasured: [], reported: [] };
  try {
    const recorder = await launch(bench, 'exact', cases().find((c) => c.name === WALK_CASE), 'churn', 'walk');
    const idle = await recorder.ask({ op: 'idle' }, 'idle');
    if (!idle.settled) return { ...out, unmeasured: [`${WALK_CASE} did not settle (${idle.pending} pending)`] };
    const pair = async () => {
      const started = Date.now();
      await recorder.mark(true);
      const reads = [];
      for (let i = 1; i <= 5; i++) reads.push(await recorder.ask({ label: `walk ${i}` }));
      const walked = structuralChurn(await recorder.mark(false)), length = Date.now() - started;
      await recorder.mark(true);
      await sleep(length);
      return { length, reads: reads.map(({ settled, visited, ms, scroller }) => ({ settled, visited, ms, height: scroller?.size[1] })), walked, still: structuralChurn(await recorder.mark(false)) };
    };
    const counts = (churn) => ({ sets: churn.sets, sources: churn.sources, ...churn.bytes, unknown: churn.unknown });
    const moved = ({ walked, still }) => Object.entries(counts(walked)).filter(([key, n]) => n !== counts(still)[key]);
    // What keeps a pair of intervals from saying anything: an inventory that did not settle, or a screen not at rest
    const unreadPair = (p) => (p.reads.some((r) => !r.settled || !r.visited) ? 'an inventory of the walk did not settle'
      : Object.values(counts(p.still)).some(Boolean) ? `the screen was not at rest: ${p.length} ms without inventories counted ${JSON.stringify(counts(p.still))}` : null);
    out.pairs = [await pair()];
    const [first] = out.pairs;
    if (unreadPair(first)) return { ...out, unmeasured: [unreadPair(first)] };
    if (first.walked.updates > first.still.updates) out.reported.push(`five inventories of ${WALK_CASE} came with ${first.walked.updates} updates where as long without them came with ${first.still.updates}`);
    if (moved(first).length) {
      out.pairs.push(await pair());
      if (unreadPair(out.pairs[1])) return { ...out, unmeasured: [`flung again: ${unreadPair(out.pairs[1])}`] };
      const again = moved(out.pairs[1]);
      const counted = (key, p) => `${counts(p.walked)[key]} against ${counts(p.still)[key]}`;
      for (const [key] of moved(first)) {
        if (again.some(([k]) => k === key)) out.problems.push(`five inventories of ${WALK_CASE} counted ${key} ${counted(key, first)} without them, and again ${counted(key, out.pairs[1])}`);
        else out.reported.push(`five inventories of ${WALK_CASE} counted ${key} ${counted(key, first)} without them once`);
      }
      return out;
    }
    // Nothing moved: the hook must be counting for that to mean anything
    if (!first.reads[0].height) return { ...out, unmeasured: [`${WALK_CASE} showed no scroller to move`] };
    await recorder.mark(true);
    await recorder.ask({ offset: [0, first.reads[0].height], label: 'walk control' });
    out.control = structuralChurn(await recorder.mark(false));
    if (!out.control.sets) out.unmeasured.push(`moving ${WALK_CASE} a viewport counted no sets, so the churn hook did not count`);
    return out;
  } catch (e) {
    return { ...out, unmeasured: [e.message] };
  }
}

/** The fling's speed at the lift, in points a second: fast enough to travel `MIN_FLING_TRAVEL` on the pinned device */
const FLING_SPEED = 4000;
const structuralChurn = ({ k, t, ...held }) => held;

// ---- colours ---------------------------------------------------------------------------------------------------------

/** The controls' colours in extended linear sRGB (app.contract, `controls`): inside sRGB, outside it (Display P3's
 * red), SDR white and twice its luminance */
export const CONTROLS = { 'srgb-red': [1, 0, 0], 'p3-red': [1.22494, -0.042057, -0.019638], 'sdr-white': [1, 1, 1], 'hdr-white': [2, 2, 2] };
/** The least tolerance a capture path is given: its error on the controls inside sRGB, if larger, is its own */
export const TOLERANCE = 0.01;

/** What a capture path can tell from the controls it read (`read`: each control's red, green and blue): its tolerance,
 * its error on the in-sRGB controls or `TOLERANCE`, whichever is larger; whether it reads colours inside sRGB, outside
 * it (P3's red within twice that tolerance), and above SDR white (white within the tolerance of 1, the HDR control
 * above 1 by more than it) */
export function qualifyCapture(read) {
  const error = (name) => Math.max(...CONTROLS[name].map((v, i) => Math.abs(read[name][i] - v)));
  const tolerance = Math.max(TOLERANCE, error('srgb-red'), error('sdr-white'));
  const srgb = tolerance <= 2 * TOLERANCE;
  return { tolerance: Number(tolerance.toFixed(4)), srgb, p3: srgb && error('p3-red') <= 2 * tolerance,
    hdr: srgb && Math.min(...read['hdr-white']) > 1 + tolerance, read };
}

/** The capture path (README.md, "Colours") qualified on the controls in `app`: the recorder's render of the window
 * into an extended-range context, read at each control, each shown whole at 100 by 100 points */
async function controls(bench, app) {
  const recorder = await launch(bench, app, { name: 'controls', screen: 'controls' }, 'rest', 'controls');
  await recorder.ask({ op: 'idle' }, 'idle');
  const tree = await readTree((r) => bench.touches.ask(r));
  writeFileSync(join(bench.out, `${app}-controls-tree.json`), JSON.stringify(tree.elements, null, 1));
  const names = Object.keys(CONTROLS), patches = names.map((n) => tree.elements.find((e) => e.label === n));
  const problems = names.flatMap((n, i) => (!patches[i] ? [`${n} is not shown`]
    : patches[i].frame.slice(2).some((v) => Math.abs(v - 100) > 0.5) ? [`${n} is shown at ${patches[i].frame[2]} by ${patches[i].frame[3]}, not 100 by 100`] : []));
  if (problems.length) return { problems };
  const answer = await recorder.ask({ op: 'capture', rects: patches.map((p) => p.frame), file: join(bench.out, `${app}-controls.png`) }, 'capture');
  if (answer.error) return { problems: [`the capture: ${answer.error}`] };
  return { space: answer.space, ...qualifyCapture(Object.fromEntries(names.map((n, i) => [n, answer.patches[i]]))) };
}

/** Where the solid swatches shown whole (`swatches`: by label, each one's capture, `read`, and the colour its layer
 * paints, `painted`, from {"op":"capture"}) do not show their ink; a screen must show one. Through a path that reads the
 * case's space each must read as its ink within the path's tolerance. In a space the path cannot read, each must paint
 * a colour in a Display P3 space, or one tagged above SDR white, and the output is reported unverified. */
export function colourProblems(c, swatches, path) {
  const shown = Object.entries(swatches);
  if (!shown.length) return { problems: ['shows no swatch whole'] };
  if (!reads(path, c.space)) {
    const p3 = c.space === 'p3', kind = p3 ? 'in Display P3' : 'tagged above SDR white';
    const wrong = shown.filter(([, { painted }]) => !(p3 ? painted?.[0].includes('DisplayP3') : Number(painted?.[1]) > 1));
    return { unverified: `the capture path does not read ${c.space}`,
      problems: wrong.map(([name, { painted }]) => `${name} paints ${painted ? `${painted[0]} at headroom ${painted[1]}` : 'no colour of its own'}, not a colour ${kind}`) };
  }
  const want = inks(c.space)[0].linear, problems = [];
  for (const [name, { read }] of shown) {
    const off = Math.max(...want.map((v, i) => Math.abs(read[i] - v)));
    if (off > path.tolerance) problems.push(`${name} reads ${JSON.stringify(read)}, not ${JSON.stringify(want)}`);
  }
  return { problems };
}

/** What the calibration screen adds to its base at the top (README.md, "Calibration"): a box of 100 by 50 points and a
 * 96 by 96 sRGB picture shown at 32 by 32. Each app must show exactly one more picture of that description; the UIKit
 * twin, where a view is one layer, exactly two more layers and the two rectangles' pixels; Exact at least those pixels.
 * Exact's layers for them are its own structure, reported in `added`. */
export function calibration(base, screen, scale, app) {
  const problems = [], added = { layers: screen.layers - base.layers, bounds: screen.bounds - base.bounds };
  const box = 100 * 50 * scale * scale, picture = 32 * 32 * scale * scale;
  const column = (inv, name) => inv.storage.imageColumns.indexOf(name);
  const pictures = (inv) => inv.storage.images.filter((i) => i[column(inv, 'pixelsWide')] === 96 && i[column(inv, 'pixelsHigh')] === 96);
  const shown = pictures(screen);
  if (shown.length !== 1 || pictures(base).length) problems.push(`shows ${shown.length - pictures(base).length} pictures of 96 by 96 pixels more, not 1`);
  else {
    const c = (name) => shown[0][column(screen, name)];
    if (c('space') !== 'kCGColorSpaceSRGB' || c('bitsPerComponent') !== 8) problems.push(`shows the picture at ${c('bitsPerComponent')} bits in ${c('space')}`);
  }
  if (app === 'uikit') {
    if (added.layers !== 2) problems.push(`shows ${added.layers} layers more, not 2`);
    if (Math.abs(added.bounds - box - picture) > 1) problems.push(`shows ${added.bounds} pixels of bounds more, not ${box + picture}`);
  } else if (added.bounds < box + picture) problems.push(`shows ${added.bounds} pixels of bounds more, under the ${box + picture} the box and picture cover`);
  return { problems, added };
}

/** `names` measured once in each app into `bench.out`: the report a run writes */
async function measure(bench, names) {
  mkdirSync(bench.out, { recursive: true });
  const report = { device: { ...bench.device, udid: bench.udid }, host: bench.host, fixtures: Object.fromEntries(names.map((n) => [n, bench.fixtures[n]])), cases: {}, capture: {} };
  bench.capture ??= {};
  for (const app of Object.keys(bench.apps)) {
    bench.touches = await openTouches({ udid: bench.udid, appId: bench.apps[app].id });
    try {
      // The colour capture is qualified on the controls before any colour or text ink is checked, once a simulator
      if (names.includes('controls') || (!bench.capture[app] && names.some((n) => n.startsWith('colours') || n.startsWith('text')))) {
        const path = report.capture[app] = await controls(bench, app);
        bench.capture[app] = path.problems ? { srgb: false, p3: false, hdr: false, tolerance: 0 } : path;
        console.log(`controls · ${APPS[app].label}: ${path.problems?.join('; ') ?? `the capture (${path.space}) reads sRGB ${path.srgb}, P3 ${path.p3}, HDR ${path.hdr}, ±${path.tolerance}`}`);
      }
      for (const name of names.filter((n) => n !== 'controls')) {
        const c = cases().find((x) => x.name === name);
        const result = (report.cases[name] ??= {})[app] = {};
        try {
          if (c.screen !== 'changing') result.rest = await atRest(bench, app, c);
          if (!c.screen.startsWith('calibration')) result.gesture = await overGesture(bench, app, c);
        } catch (e) {
          // A launch, request or touch that failed leaves this case unmeasured, and the run goes on to the next
          result.error = e.message;
        }
        console.log(line(name, app, result));
      }
    } finally { await bench.touches.close(); }
  }
  for (const app of Object.keys(bench.apps)) {
    const base = report.cases['calibration-base']?.[app]?.rest?.measured?.[0], screen = report.cases.calibration?.[app]?.rest?.measured?.[0];
    if (base && screen) report.calibration = { ...report.calibration, [app]: calibration(base.inventory, screen.inventory, bench.scale, app) };
  }
  // The twins compare the same screen only where they lay its rows out alike
  for (const name of names) {
    const [exact, uikit] = ['exact', 'uikit'].map((app) => join(bench.out, `${app}-${name}-tree.json`));
    if (!existsSync(exact) || !existsSync(uikit)) continue;
    const differences = layoutDifferences(JSON.parse(readFileSync(exact, 'utf8')), JSON.parse(readFileSync(uikit, 'utf8')));
    if (differences.length) (report.layout ??= {})[name] = differences;
  }
  report.ratios = ratios(report);
  writeFileSync(join(bench.out, 'report.json'), JSON.stringify(report, null, 1));
  for (const [app, { problems, added }] of Object.entries(report.calibration ?? {})) {
    console.log(`calibration · ${APPS[app].label}: ${problems.length ? problems.join('; ') : 'shows the picture added'}; ${added.layers} layers and ${added.bounds} pixels of bounds more`);
  }
  for (const [name, differences] of Object.entries(report.layout ?? {})) console.log(`layout · ${name}: ${differences.join('; ')}`);
  return report;
}

/** Whether `report` measured everything it holds: every case qualified in each app, the controls shown and read in
 * sRGB, calibration passed and the twins laid out alike */
function whole(report) {
  return Object.values(report.cases).every((apps) => Object.values(apps).every(qualified)) && !report.layout
    && !Object.values(report.calibration ?? {}).some((c) => c.problems.length)
    && Object.values(report.capture).every((c) => !c.problems && c.srgb) && !report.walk?.problems.length && !report.walk?.unmeasured.length;
}

/** One run of `names`, with Exact's values over UIKit's printed (and kept in `report.json`) and, where a baseline is
 * committed, what it finds against it printed one line a finding and kept (`comparison.json`). Its exit status says
 * whether the run measured everything; with `check`, whether it found no regression and nothing it could not finish, a
 * churn value off its line counting only once a second fling leaves it the same way (README.md, "The check"). */
async function run(bench, names, check) {
  const baseline = existsSync(BASELINE) ? JSON.parse(readFileSync(BASELINE, 'utf8')) : null;
  // What the check holds a run to is named before any launch: Exact's values, a baseline, and the runtime it is for
  const refused = !check ? null : !bench.apps.exact ? { case: 'bench', text: 'the check holds Exact\'s values, and this run does not launch the Exact app' }
    : !baseline ? { case: 'baseline', text: `none is committed at ${BASELINE}; run admit` }
    : mismatch(baseline, bench.device) && { case: 'runtime', text: mismatch(baseline, bench.device) };
  if (refused) { console.log(checkLines({ unfinished: [refused] }).join('\n')); return 1; }
  const report = await measure(bench, names);
  // The daily run, the whole matrix, also checks the walk's cost
  if (bench.daily && bench.apps.exact) {
    report.walk = await walkCost(bench);
    writeFileSync(join(bench.out, 'report.json'), JSON.stringify(report, null, 1));
  }
  for (const [c, r] of Object.entries(report.ratios)) console.log(`ratio · ${c}: Exact over UIKit ${Object.entries(r).map(([k, v]) => `${k} ${typeof v === 'object' ? `+${v.difference}` : v}`).join(', ')}`);
  const result = { ...(baseline ? compare(baseline, report) : { regressions: [], excursions: [], unfinished: [], unadmitted: Object.keys(report.cases) }), reported: [] };
  // The instrument: the calibration screen and the twins' layouts are settled content; the controls are the capture,
  // never blamed; the walk's cost is D6's. None of them is in the baseline.
  const instrument = ['calibration-base', 'calibration'];
  result.unadmitted = result.unadmitted.filter((c) => !instrument.includes(c));
  for (const c of instrument) {
    for (const [app, r] of Object.entries(report.cases[c] ?? {})) {
      const { outcome: o, problems } = outcome(r);
      if (o !== 'measured') result[o === 'wrong' ? 'regressions' : 'unfinished'].push({ case: 'calibration', text: `${c} in ${APPS[app].label}: ${problems.slice(0, 3).join('; ')}` });
    }
  }
  for (const [app, { problems }] of Object.entries(report.calibration ?? {})) for (const p of problems) result.regressions.push({ case: 'calibration', text: `${APPS[app].label}: ${p}` });
  for (const [c, differences] of Object.entries(report.layout ?? {})) {
    result[instrument.includes(c) || baseline?.cases[c]?.exact ? 'regressions' : 'reported'].push({ case: c, text: `laid out unlike its twin: ${differences[0]}` });
  }
  for (const [app, path] of Object.entries(report.capture)) if (path.problems || !path.srgb) result.unfinished.push({ case: 'controls', text: `${APPS[app].label}: ${path.problems?.join('; ') ?? 'the capture does not read sRGB'}` });
  for (const p of report.walk?.problems ?? []) result.regressions.push({ case: 'walk', text: p });
  for (const p of report.walk?.unmeasured ?? []) result.unfinished.push({ case: 'walk', text: p });
  for (const p of report.walk?.reported ?? []) result.reported.push({ case: 'walk', text: p });
  if (!check) result.reported.push(...result.excursions);
  else {
    // Each case whose churn left its line flings once more on the same build and fixture
    const byCase = Map.groupBy(result.excursions, (e) => e.case);
    if (byCase.size) {
      bench.out = join(bench.root, 'again');
      mkdirSync(bench.out, { recursive: true });
      bench.touches = await openTouches({ udid: bench.udid, appId: bench.apps.exact.id });
      try {
        for (const [c, first] of byCase) {
          let second;
          try { second = { gesture: await overGesture(bench, 'exact', cases().find((x) => x.name === c)) }; } catch (e) { second = { error: e.message }; }
          const again = remeasured(baseline.cases[c].exact.churn, first, second);
          for (const kind of ['regressions', 'reported', 'unfinished']) result[kind].push(...again[kind]);
        }
      } finally { await bench.touches.close(); }
    }
  }
  writeFileSync(join(bench.root, 'comparison.json'), JSON.stringify(result, null, 1));
  for (const l of checkLines(result)) console.log(l);
  console.log(`baseline · ${result.regressions.length} regressions, ${result.unfinished.length} not finished, ${result.reported.length + result.unadmitted.length} reported`);
  return check ? (result.regressions.length || result.unfinished.length ? 1 : 0) : whole(report) ? 0 : 1;
}

/** The committed baseline (README.md, "Baselines") */
const BASELINE = join(HERE, 'baseline.json');

/** `names` admitted to the baseline (LLP 1144 D7): `launches` launches of each, half on each of two simulators that
 * `onNewSimulator` makes in turn, each simulator's instrument checked first by the calibration screen and the
 * controls. A case enters the baseline, replacing what it held, only where every launch qualified in both apps and laid
 * its rows out alike in them. Only `LAUNCHES` launches admit to the committed file; any other number writes the
 * baseline it would make into the run's directory. */
async function admit(bench, names, launches, onNewSimulator) {
  const existing = existsSync(BASELINE) ? JSON.parse(readFileSync(BASELINE, 'utf8')) : null;
  const runs = {}, builds = [];
  for (const sim of [1, 2]) {
    await onNewSimulator(async () => {
      builds.push(bench.device.runtimeBuild);
      // Refused before 45 minutes of launches where the runtime build has moved and the cases asked would drop others
      if (launches === LAUNCHES) merged(existing, bench.device, Object.fromEntries(names.map((c) => [c, {}])));
      Object.assign(bench, { capture: {}, out: join(bench.root, `sim-${sim}`, 'instrument') });
      const instrument = await measure(bench, ['calibration-base', 'calibration', 'controls']);
      const walk = await walkCost(bench);
      writeFileSync(join(bench.out, 'walk.json'), JSON.stringify(walk, null, 1));
      if (!whole(instrument) || walk.problems.length || walk.unmeasured.length) {
        throw new Error(`the instrument did not check out on simulator ${sim}${walk.problems.length + walk.unmeasured.length ? `: ${[...walk.problems, ...walk.unmeasured].join('; ')}` : ''}; see ${bench.out}/report.json, and nothing was admitted`);
      }
      for (let n = 1; n <= launches / 2; n++) {
        bench.out = join(bench.root, `sim-${sim}`, `launch-${n}`);
        const report = await measure(bench, names);
        for (const [c, apps] of Object.entries(report.cases)) {
          for (const [app, r] of Object.entries(apps)) ((runs[c] ??= {})[app] ??= []).push(report.layout?.[c] ? { ...r, error: `laid out unlike its twin: ${report.layout[c][0]}` } : r);
        }
      }
    });
  }
  if (builds[0] !== builds[1]) throw new Error(`the two simulators ran runtime builds ${builds.join(' and ')}; admit on one build`);
  const cases = {}, refused = [];
  for (const [c, apps] of Object.entries(runs)) {
    const short = ['exact', 'uikit'].filter((app) => !(apps[app]?.length === launches && apps[app].every(qualified)));
    if (short.length) { refused.push(`${c} (${short.map((app) => APPS[app].label).join(', ')})`); continue; }
    const agreed = (rs) => admitted(rs.map((r) => ({ offsets: r.rest?.offsets, fields: r.rest?.measured.map((m) => fields(m.inventory)), churn: r.gesture && churnRow(r.gesture) })));
    cases[c] = { fixture: bench.fixtures[c], host: bench.host, launches, exact: agreed(apps.exact), uikit: agreed(apps.uikit) };
    const { fields: held, churn } = cases[c].exact, values = Object.values(held ?? {}).flat();
    const sets = churn?.launches.map((row) => row[CHURN.indexOf('sets')]);
    console.log(`admitted · ${c}: ${[held && `${values.filter((v) => typeof v !== 'object').length} of Exact's ${values.length} field values held`,
      sets && `its flings set ${Math.min(...sets)} to ${Math.max(...sets)} contents`].filter(Boolean).join('; ')}`);
  }
  const file = launches === LAUNCHES ? BASELINE : join(bench.root, 'baseline.json');
  writeFileSync(file, serialize(merged(launches === LAUNCHES ? existing : null, { ...bench.device, scale: bench.scale, screen: bench.screen }, cases)));
  console.log(`wrote ${file}${refused.length ? `; not admitted, since not every launch qualified: ${refused.join('; ')}` : ''}`);
  return refused.length ? 1 : 0;
}

/** A case's fixture version: a digest of the files that say what its screens show and of the spec each app gets. A
 * change to the bench's measuring (run.mjs, the recorder) is not in it: that shows as a field that moved. */
function fixtureVersion(name) {
  const hash = createHash('sha256');
  for (const file of ['fixture/rows.json', 'fixture/pictures.swift', 'app.ts', 'app.contract', 'uikit/App.swift']) hash.update(readFileSync(join(HERE, file)));
  hash.update(JSON.stringify(spec(cases().find((c) => c.name === name))));
  return hash.digest('hex').slice(0, 16);
}

/** The Mac that runs the bench, as its model and its macOS and Xcode builds */
const host = () => [command('sysctl', ['-n', 'hw.model']), `macOS ${command('sw_vers', ['-buildVersion'])}`, `Xcode ${command('xcodebuild', ['-version']).split('\n').at(-1).replace('Build version ', '')}`].join(' · ');

/** Where the two apps place a row's text differently at the top of a case: at another x or width (their accessibility
 * frames). Heights and line breaks are left out: the apps' line pitches differ (QUEUE.md). */
export function layoutDifferences(exact, uikit) {
  const texts = (elements) => new Map(elements.filter((e) => e.type === 'StaticText' && e.label).map((e) => [e.label, e.frame]));
  const theirs = texts(uikit), out = [];
  for (const [label, [x, , w]] of texts(exact)) {
    const other = theirs.get(label);
    if (other && (Math.abs(other[0] - x) > 0.5 || Math.abs(other[2] - w) > 0.5)) {
      out.push(`${JSON.stringify(label.length > 32 ? `${label.slice(0, 32)}…` : label)} is at x ${x}, ${w} wide in Exact and at x ${other[0]}, ${other[2]} wide in UIKit`);
    }
  }
  return out;
}

/** One case's line of the report */
function line(name, app, { rest, gesture, error }) {
  const top = rest?.measured?.[0]?.inventory;
  const at = top ? `${top.mounted} mounted, ${top.layers} shown, ${top.boundsPerViewport}× the viewport` : '';
  const churn = gesture ? `fling: ${gesture.churn.sets} sets of ${gesture.churn.sources} sources, ${gesture.travel} pt` : '';
  const problems = [...(rest?.measured ?? []).flatMap((m) => [...m.problems, ...m.unmeasured]), ...(rest?.problems ?? []), ...(rest?.unmeasured ?? []),
    ...(gesture?.problems ?? []), ...(gesture?.unmeasured ?? []), ...(error ? [error] : [])];
  return `${name} · ${APPS[app].label}: ${[at, churn].filter(Boolean).join('; ')}${problems.length ? ` · unqualified: ${[...new Set(problems)].join('; ')}` : ''}`;
}

// ---- the Images comparison (D7, "Checking the instrument") -----------------------------------------------------

/** The censuses a development probe took of Duo Lab's Images screen and of a plain UIKit copy of it, at rest 0.5 s after
 * a person's first fling, on a physical iPhone Duo open flat (951 by 669 points) on iOS 27.3, on 2026-11-28 (Pacific),
 * by the census's definition (`census` in host/apple/feel/render.m): each upload's name, the offset that first fling
 * came to rest at (its `scrolls`), and its counts, with the layers on screen by class and with each feature */
export const PHONE_CENSUS = {
  duolab: [
    { upload: '2026-11-29T01-20-09-701Z', offset: 925, layers: 247, onScreen: 182, withContents: 20, contentsMegapixels: 2.6,
      features: { filters: 37, compositingFilters: 5, roundedClips: 4, backdrops: 3, deepFormats: 1 },
      classes: { CALayer: 93, NodeLayer: 26, _UIMultiLayer: 21, _UILabelLayer: 11, NodeImageLayer: 9, CASDFLayer: 4, CABackdropLayer: 3, TextBoxLayer: 3, InkLayer: 3,
        SDFPortalLayer: 2, CASDFElementLayer: 2, CAPortalLayer: 2, CAMetalLayer: 1, UIWindowLayer: 1, SDFLayer: 1 } },
    { upload: '2026-11-29T01-25-23-025Z', offset: 1072, layers: 247, onScreen: 183, withContents: 21, contentsMegapixels: 3.1,
      features: { filters: 37, compositingFilters: 5, roundedClips: 4, backdrops: 3, deepFormats: 1 },
      classes: { CALayer: 93, NodeLayer: 26, _UIMultiLayer: 21, _UILabelLayer: 11, NodeImageLayer: 10, CASDFLayer: 4, CABackdropLayer: 3, TextBoxLayer: 3, InkLayer: 3,
        SDFPortalLayer: 2, CASDFElementLayer: 2, CAPortalLayer: 2, CAMetalLayer: 1, UIWindowLayer: 1, SDFLayer: 1 } },
  ],
  images: [
    { upload: '2026-11-29T01-22-26-186Z', offset: 1070, layers: 165, onScreen: 148, withContents: 19, contentsMegapixels: 1.0,
      features: { filters: 37, compositingFilters: 5, backdrops: 3, deepFormats: 4 },
      classes: { CALayer: 97, _UIMultiLayer: 21, _UILabelLayer: 14, CASDFLayer: 4, CABackdropLayer: 3, SDFPortalLayer: 2, CASDFElementLayer: 2, CAPortalLayer: 2,
        CAMetalLayer: 1, UIWindowLayer: 1, SDFLayer: 1 } },
  ],
};
/** The window the phone's censuses were taken in: the iPhone Duo open flat */
const OPEN = [951, 669];

/** A layer class's name as the probe wrote it (Swift's `String(describing:)`): without its module, and a private Swift
 * class's mangled name (`_TtC8ExactKitP33_…14NodeImageLayer`) as its last identifier */
export function className(name) {
  if (!name.startsWith('_Tt')) return name.split('.').pop();
  for (let length = Math.min(name.length - 1, 99); length > 0; length--) {
    const tail = name.slice(-length), count = String(length);
    if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(tail) && name.slice(-length - count.length, -length) === count) return tail;
  }
  return name;
}

/** How one tally of a census (`ours`: layers on screen by class, by feature or by owner) differs from another
 * (`theirs`): each key whose count differs, with this one's count less the other's */
export function classDifferences(ours = {}, theirs = {}) {
  return Object.fromEntries([...new Set([...Object.keys(ours), ...Object.keys(theirs)])].sort()
    .map((c) => [c, (ours[c] ?? 0) - (theirs[c] ?? 0)]).filter(([, d]) => d));
}

/** Duo Lab's Images screen and the UIKit copy on the simulator open flat, as the phone was: at the top and at each
 * offset the phone's census was taken at, each app's census by the phone's definition and its inventory by the
 * recorder's, beside the phone's census (README.md, "The Images comparison") */
async function images(bench) {
  const hinge = hingeHelper(bench.udid);
  // Interrupted, the bench exits from its simulator's teardown (`onSimulator`); the hinge closes first
  const close = () => hinge('set', 0);
  process.prependOnceListener('SIGINT', close).prependOnceListener('SIGTERM', close);
  hinge('set', 180);
  try {
    const result = { phone: PHONE_CENSUS, apps: {} };
    let measured = true;
    for (const app of Object.keys(bench.apps)) {
        // Duo Lab opens on its Images route, a launch location its host takes as it takes a link. A simulator just booted
        // can miss the hinge helper's request, and an app launched before it opens shows on the cover display: asked
        // again until the list fills the open display (the recorder's `screen` is always the cover's)
        let recorder, top;
        for (const end = Date.now() + 30_000; ;) {
          recorder = await launch(bench, app, null, 'rest', 'images', app === 'duolab' ? { EXACT_LAUNCH_URL: '/images' } : {});
          top = await recorder.ask({ label: 'images launch' });
          if (top.scroller?.size.join() === OPEN.join()) break;
          if (Date.now() > end) throw new Error(`${APPS[app].label}'s list is ${top.scroller?.size.join(' by ') ?? 'not shown'} points, not the open Duo's ${OPEN.join(' by ')}, after 30 s of the hinge helper asking the simulator to open`);
          hinge('set', 180);
          await sleep(1000);
        }
        result.apps[app] = [];
        for (const { offset, upload } of [{ offset: -(top.scroller?.inset[0] ?? 0) }, ...PHONE_CENSUS[app]]) {
          const inv = await recorder.ask({ offset: [0, offset], label: `images ${offset}` });
          const census = await recorder.ask({ op: 'census' }, 'census'), stood = inv.scroller?.offset?.[1];
          if (census.error) throw new Error(`${APPS[app].label}'s census at ${offset}: ${census.error}`);
          // A list that re-anchors would be read at another place than the phone's
          measured &&= inv.settled && Math.abs(stood - offset) <= 1;
          const read = structuralCensus(census), phone = PHONE_CENSUS[app].find((p) => p.upload === upload);
          result.apps[app].push({ offset, stood, settled: inv.settled, upload, census: read, inventory: structural(inv),
            ...(phone && { classesOverPhone: classDifferences(read.classes, phone.classes), featuresOverPhone: classDifferences(read.features, phone.features) }) });
        }
        // The screen read was the Images screen
        bench.touches = await openTouches({ udid: bench.udid, appId: bench.apps[app].id });
        try {
          if (!(await readTree((r) => bench.touches.ask(r))).elements.some((e) => e.identifier === 'image-list')) throw new Error(`${APPS[app].label} shows no image-list: it was not on its Images screen`);
        } finally { await bench.touches.close(); }
    }
    // The two apps' plain and filtered layers by owner, Duo Lab's less the copy's, at the phone's offsets
    const atPhone = (app) => result.apps[app]?.find((r) => r.upload)?.census.owners;
    if (atPhone('duolab') && atPhone('images')) {
      result.ownersOverCopy = Object.fromEntries(['plain', 'filtered'].map((k) => [k, classDifferences(atPhone('duolab')[k], atPhone('images')[k])]));
    }
    writeFileSync(join(bench.out, 'images.json'), JSON.stringify(result, null, 1));
    const said = ({ layers, onScreen, withContents, contentsMegapixels }) => `${layers} layers, ${onScreen} on screen, ${withContents} with contents over ${contentsMegapixels} MP`;
    for (const [app, reads] of Object.entries(result.apps)) {
      for (const { stood, offset, upload, census: c, inventory: i, classesOverPhone, featuresOverPhone } of reads) {
        const phone = PHONE_CENSUS[app].find((p) => p.upload === upload);
        console.log(`images · ${APPS[app].label} at ${Math.round(stood ?? offset)}: census ${said(c)} (of those on screen ${c.sizeless} of no size, ${c.clipped} clipped away, ${c.faded} faded); inventory ${i.mounted} mounted, ${i.layers} shown, ${i.held} held`);
        if (phone) console.log(`images ·   the phone at ${phone.offset}: ${said(phone)}; here less there, by class ${JSON.stringify(classesOverPhone)}, by feature ${JSON.stringify(featuresOverPhone)}`);
      }
    }
    if (result.ownersOverCopy) console.log(`images · Duo Lab less the copy at the phone's offsets, by owner: ${JSON.stringify(result.ownersOverCopy)}`);
    return measured ? 0 : 1;
  } finally {
    process.off('SIGINT', close).off('SIGTERM', close);
    close();
  }
}
const byName = (tally) => Object.entries(tally).reduce((out, [name, n]) => ({ ...out, [className(name)]: (out[className(name)] ?? 0) + n }), {});
const structuralCensus = ({ k, t, contentsPixels, classes, owners, ...held }) => ({ ...held, contentsMegapixels: Math.round(contentsPixels / 1e5) / 10,
  classes: byName(classes), owners: { plain: byName(owners.plain), filtered: byName(owners.filtered) } });

// ---- the apps, the simulator and the recorder --------------------------------------------------------------------

function command(bin, args, { env, timeout = 60_000, allowFailure = false, cwd = ROOT } = {}) {
  const r = spawnSync(bin, args, { cwd, encoding: 'utf8', env: { ...process.env, ...env }, timeout });
  if (r.status !== 0 && !allowFailure) {
    throw new Error(`${bin} ${args.slice(0, 2).join(' ')} failed: ${(r.stderr || r.stdout || r.error?.message || `exit ${r.status}`).trim().split('\n').slice(-3).join(' ')}`);
  }
  return r.stdout?.trim() ?? '';
}
const simctl = (args, options) => command('xcrun', ['simctl', ...args], options);

/** The pictures, made again when the generator is newer than them */
function pictures() {
  const listing = join(PICTURES, 'pictures.json'), generator = join(HERE, 'fixture/pictures.swift');
  if (!existsSync(listing) || statSync(listing).mtimeMs < statSync(generator).mtimeMs) command('xcrun', ['swift', generator, PICTURES], { timeout: 300_000 });
  return JSON.parse(readFileSync(listing, 'utf8')).pictures;
}

/** An Exact app built for the simulator from this checkout, the bench's own unless `dir` names another: its bundle's
 * path */
function buildExact(out, dir = HERE) {
  const log = join(out, `build-${dir === HERE ? 'exact' : basename(dir)}.log`);
  const r = spawnSync('bun', ['host/apple/build.mjs', '--ios', '--no-install', '--extensions', 'none', '--json'], {
    cwd: ROOT, encoding: 'utf8', timeout: 20 * 60_000, env: { ...process.env, EXACT_APP_DIR: dir, EXACT_FEEDBACK: '0' },
  });
  writeFileSync(log, `${r.stdout ?? ''}${r.stderr ?? ''}`);
  const json = (r.stdout ?? '').split('\n').findLast((l) => l.startsWith('{"path":'));
  if (r.status !== 0 || !json) throw new Error(`building ${dir === HERE ? 'the Exact app' : dir} failed; see ${log}`);
  return JSON.parse(json).path;
}

/** The UIKit twin built for the simulator: one Swift file, the fixture and the pictures, ad hoc signed */
const buildTwin = (out) => buildUIKit(out, 'uikit', 'ScrollRenderUIKit', 'uikit/App.swift', '18.0', (bundle) => {
  copyFileSync(join(HERE, 'fixture/rows.json'), join(bundle, 'rows.json'));
  cpSync(PICTURES, join(bundle, 'pictures'), { recursive: true });
});

/** The UIKit copy of Duo Lab's Images screen, with Duo Lab's four pictures */
const buildImagesCopy = (out) => buildUIKit(out, 'images', 'ImagesUIKit', 'images/App.swift', '26.0', (bundle) => {
  for (const name of DUO_LAB_PICTURES) copyFileSync(join(ROOT, 'apps/duo-lab/assets', `${name}.png`), join(bundle, `${name}.png`));
});
const DUO_LAB_PICTURES = ['north-shore', 'ochre-dunes', 'alpine-water', 'winter-ridge'];

/** A UIKit app of one Swift file, `source`, built for the simulator as `APPS[app]` with the executable `executable`, its
 * resources put in by `resources`, ad hoc signed */
function buildUIKit(out, app, executable, source, minimumOS, resources) {
  const bundle = join(out, `${executable}.app`);
  rmSync(bundle, { recursive: true, force: true });
  mkdirSync(bundle, { recursive: true });
  resources(bundle);
  writeFileSync(join(bundle, 'Info.plist'), `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>${executable}</string>
<key>CFBundleIdentifier</key><string>${APPS[app].id}</string>
<key>CFBundleName</key><string>${executable}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleSupportedPlatforms</key><array><string>iPhoneSimulator</string></array>
<key>MinimumOSVersion</key><string>${minimumOS}</string>
<key>UIDeviceFamily</key><array><integer>1</integer></array>
<key>UILaunchScreen</key><dict/>
<key>UIApplicationSceneManifest</key><dict><key>UIApplicationSupportsMultipleScenes</key><false/></dict>
<key>CADisableMinimumFrameDurationOnPhone</key><true/>
</dict></plist>
`);
  const log = join(out, `build-${app}.log`);
  const r = spawnSync('xcrun', ['-sdk', 'iphonesimulator', 'swiftc', '-parse-as-library', '-O', '-target', `arm64-apple-ios${minimumOS}-simulator`,
    join(HERE, source), '-o', join(bundle, executable)], { encoding: 'utf8', timeout: 10 * 60_000 });
  writeFileSync(log, `${r.stdout ?? ''}${r.stderr ?? ''}`);
  if (r.status !== 0) throw new Error(`building ${APPS[app].label} failed; see ${log}`);
  command('codesign', ['-s', '-', '-f', bundle]);
  return bundle;
}

/** The recorder in a launched app: requests answered by the next line of their kind, and marks */
class Recorder {
  constructor(trace) { this.trace = trace; }
  all() {
    // Up to the last newline: the recorder may be writing the line after it
    const text = existsSync(this.trace) ? readFileSync(this.trace, 'utf8') : '';
    return text.slice(0, text.lastIndexOf('\n') + 1).split('\n').filter(Boolean).map((l) => JSON.parse(l));
  }
  lines(kind) { return this.all().filter((l) => l.k === kind); }
  /** Whether the recorder has written nothing for `ms` (it writes each line as it happens) */
  quiet(ms) { return existsSync(this.trace) && Date.now() - statSync(this.trace).mtimeMs > ms; }
  async ask(request, kind = 'inventory', ms = 15_000) {
    const before = this.lines(kind).length;
    // Renamed into place whole: the recorder reads the request as soon as the file exists
    writeFileSync(`${this.trace}.render.part`, JSON.stringify(request));
    renameSync(`${this.trace}.render.part`, `${this.trace}.render`);
    return until(`the recorder answered no ${JSON.stringify(request)}`, ms, () => this.lines(kind)[before]);
  }
  /** A gesture's mark begun, once the recorder says so; ended, with its run's last line */
  async mark(on) {
    const marks = this.lines('mark').length, churns = this.lines('churn').length;
    if (on) writeFileSync(`${this.trace}.mark`, ''); else rmSync(`${this.trace}.mark`, { force: true });
    await until('the recorder took no mark', 5_000, () => this.lines('mark')[marks]);
    return on ? null : until('the recorder ended no churn', 5_000, () => this.lines('churn')[churns]);
  }
}

/** `app` launched with the recorder in `mode` and `env`, once it has written its first line; on case `c` for the
 * bench's own two apps */
async function launch(bench, app, c, mode, label, env = {}) {
  const id = bench.apps[app].id, trace = join(bench.out, `${app}-${label}.jsonl`);
  for (const f of [trace, `${trace}.render`, `${trace}.mark`]) rmSync(f, { force: true });
  simctl(['terminate', bench.udid, id], { allowFailure: true });
  const appearance = c?.appearance ?? 'light';
  if (bench.appearance !== appearance) { simctl(['ui', bench.udid, 'appearance', appearance]); bench.appearance = appearance; }
  const caseJSON = c && JSON.stringify(spec(c));
  if (c && app === 'exact') {
    const data = join(simctl(['get_app_container', bench.udid, id, 'data']), 'Library/Application Support/exact', id, 'data');
    mkdirSync(data, { recursive: true });
    writeFileSync(join(data, 'case.json'), caseJSON);
  }
  const child = { ...env, ...recorderEnv(trace, { render: mode }), ...(c && app === 'uikit' ? { SCROLL_RENDER_CASE: caseJSON } : {}) };
  simctl(['launch', bench.udid, id], { env: Object.fromEntries(Object.entries(child).map(([k, v]) => [`SIMCTL_CHILD_${k}`, v])) });
  const recorder = new Recorder(trace);
  const hello = await until(`${APPS[app].label}'s recorder wrote nothing in 20 s`, 20_000, () => recorder.lines('hello')[0]);
  bench.scale = hello.scale; bench.screen = hello.screen;
  return recorder;
}

async function until(what, ms, read) {
  for (const end = Date.now() + ms; ; await sleep(100)) {
    const value = read();
    if (value) return value;
    if (Date.now() > end) throw new Error(`${what} within ${ms / 1000} s`);
  }
}

async function main(args) {
  const flag = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
  const job = args[0];
  if (!['known', 'run', 'admit', 'images'].includes(job) || args.includes('--help')) {
    console.log(USAGE);
    return args.includes('--help') ? 0 : 2;
  }
  const asked = ['known', 'images'].includes(job) ? [] : args.includes('--hourly') ? HOURLY : flag('--cases')?.split(',') ?? cases().map((c) => c.name);
  // The calibration screen is read against its base, so either brings the other
  const names = asked.some((n) => n.startsWith('calibration')) ? [...new Set([...asked, 'calibration-base', 'calibration'])] : asked;
  const unknown = names.filter((n) => !cases().some((c) => c.name === n));
  if (unknown.length) { console.error(`scroll-render: no case ${unknown.join(', ')}; the cases are ${cases().map((c) => c.name).join(', ')}`); return 2; }
  const launches = Number(flag('--launches') ?? LAUNCHES);
  if (job === 'admit') {
    // Admission builds both apps from this checkout and makes its own simulators
    const other = ['--apps', '--bundle', '--sim'].filter((f) => args.includes(f));
    if (other.length) { console.error(`scroll-render: admit takes --cases, --hourly and --launches, not ${other.join(', ')}`); return 2; }
    if (!(launches >= 2) || launches % 2) { console.error('scroll-render: --launches is an even number, half on each of two simulators'); return 2; }
  }
  const out = resolve(ROOT, 'target/scroll-render', `${job}-${new Date().toISOString().replace(/[:.]/g, '-')}`);
  mkdirSync(out, { recursive: true });
  const listed = pictures();
  // The fixture as the apps are built from it
  const fixtures = Object.fromEntries(cases().map((c) => [c.name, fixtureVersion(c.name)]));
  const apps = {};
  const builds = { exact: () => flag('--bundle') ?? buildExact(out), uikit: () => buildTwin(out), duolab: () => flag('--bundle') ?? buildExact(out, join(ROOT, 'apps/duo-lab')), images: () => buildImagesCopy(out) };
  for (const app of job === 'known' ? ['exact'] : job === 'images' ? ['duolab', 'images'] : (flag('--apps') ?? 'exact,uikit').split(',')) {
    apps[app] = { ...APPS[app], bundle: builds[app]() };
  }
  // The rows the Exact app's data module builds, which the UIKit twin builds the same
  const { rows } = await import('./app.ts');
  // The daily run is the whole matrix, which no --cases or --hourly narrows; it and --walk check the walk's cost
  const daily = job === 'run' && (args.includes('--walk') || (!flag('--cases') && !args.includes('--hourly')));
  const bench = { root: out, out, apps, pictures: listed, rows: (c) => rows(spec(c)), fixtures, host: host(), daily };
  const on = (udid, work) => onSimulator(udid, apps, (u, device) => { Object.assign(bench, { udid: u, device, appearance: undefined }); return work(); });
  const code = job === 'admit' ? await admit(bench, names, launches, (work) => on(undefined, work))
    : await on(flag('--sim'), () => (job === 'known' ? known(bench) : job === 'images' ? images(bench) : run(bench, names, args.includes('--check'))));
  console.log(out);
  return code;
}

/** The name a simulator the bench makes starts with, followed by the bench's process id */
const SIMULATOR = 'Exact Scroll Render';

/** Whether the simulator named `name` is one a bench made whose process has ended */
export function leftover(name, alive = (pid) => {
  try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; }
}) {
  const m = new RegExp(`^${SIMULATOR}(?: (\\d+))?$`).exec(name);
  return !!m && (!m[1] || !alive(Number(m[1])));
}

/** `work` on the simulator `udid`, or on one made for it on the pinned device and runtime, with `apps` installed. A
 * simulator made for it is deleted after, and one it booted shut down, also when the bench is interrupted. One a
 * killed bench made is deleted by the next bench to make one. */
async function onSimulator(udid, apps, work) {
  const made = !udid;
  if (made) {
    for (const d of Object.values(JSON.parse(simctl(['list', 'devices', '-j'])).devices).flat()) {
      if (!leftover(d.name)) continue;
      simctl(['shutdown', d.udid], { allowFailure: true });
      simctl(['delete', d.udid], { allowFailure: true });
    }
  }
  udid ??= simctl(['create', `${SIMULATOR} ${process.pid}`, PINNED.device, PINNED.runtime]);
  const listed = () => Object.entries(JSON.parse(simctl(['list', 'devices', '-j'])).devices).flatMap(([runtime, list]) => list.map((d) => ({ ...d, runtime }))).find((d) => d.udid === udid);
  const wasBooted = !made && listed()?.state === 'Booted';
  let appearance;
  const teardown = () => {
    for (const app of Object.keys(apps)) simctl(['terminate', udid, APPS[app].id], { allowFailure: true });
    if (appearance && !made) simctl(['ui', udid, 'appearance', appearance], { allowFailure: true });
    if (made || !wasBooted) simctl(['shutdown', udid], { allowFailure: true });
    if (made) simctl(['delete', udid], { allowFailure: true });
  };
  const interrupted = (signal) => { teardown(); process.exit(signal === 'SIGINT' ? 130 : 143); };
  process.once('SIGINT', interrupted).once('SIGTERM', interrupted);
  try {
    simctl(['boot', udid], { allowFailure: true });
    simctl(['bootstatus', udid, '-b'], { timeout: 300_000 });
    // The appearance the simulator had, which a dark case changes and the teardown restores
    appearance = simctl(['ui', udid, 'appearance']);
    for (const app of Object.values(apps)) simctl(['install', udid, app.bundle], { timeout: 120_000 });
    const entry = listed();
    const runtimeBuild = simctl(['getenv', udid, 'SIMULATOR_RUNTIME_BUILD_VERSION']);
    if (!runtimeBuild) throw new Error(`the simulator ${udid} names no runtime build (SIMULATOR_RUNTIME_BUILD_VERSION), which the baseline is held to; boot one on an installed runtime`);
    return await work(udid, { type: entry?.deviceTypeIdentifier, runtime: entry?.runtime, runtimeBuild });
  } finally {
    process.off('SIGINT', interrupted).off('SIGTERM', interrupted);
    teardown();
  }
}

if (import.meta.main) {
  try {
    process.exit(await main(process.argv.slice(2)));
  } catch (e) {
    // Under --check a bench that could not finish is a finding of its own, which blames no commit
    if (process.argv.includes('--check')) console.log(checkLines({ unfinished: [{ case: 'bench', text: e.message }] }).join('\n'));
    console.error(`scroll-render: ${e.message}`);
    process.exit(1);
  }
}
