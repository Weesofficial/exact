import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { cases, HOURLY, inks, WALK_CASE } from './cases.mjs';
import { agreement, calibration, changedRows, classDifferences, className, colourProblems, CONTROLS, holdSize, inkProblems, KNOWN_FEATURES, layoutDifferences, offsets, qualify, qualifyCapture, leftover, reached, structural, unread } from './run.mjs';

const known = () => ({
  mounted: 40, layers: 31, bounds: 3_000_000,
  features: Object.fromEntries(Object.entries(KNOWN_FEATURES).map(([name, count]) => [name, [count, count * 1000]])),
  private: { backdrop: [1, 1000], portal: [0, 0] },
});

test('the two inventories agree when their counts are equal and the features are the screen\'s', () => {
  expect(agreement(known(), known())).toEqual([]);
});

test('every difference is named, between the inventories and from the screen', () => {
  const recorded = known(), stopped = known();
  stopped.mounted = 41;
  stopped.features.group = [1, 999];
  recorded.features.corner = [2, 2000];
  stopped.features.corner = [2, 2000];
  expect(agreement(recorded, stopped)).toEqual([
    'mounted: the recorder counts 40, the stopped recording 41',
    'features.group: the recorder counts [1,1000], the stopped recording [1,999]',
    'features.corner: the screen has 1, the recorder counts 2',
  ]);
});

test('a runtime whose backdrop layer the recorder cannot name fails', () => {
  const recorded = known(), stopped = known();
  recorded.private.backdrop = stopped.private.backdrop = 'unavailable';
  expect(agreement(recorded, stopped)).toEqual([
    'private.backdrop: the recorder finds "unavailable" under 1 material; this runtime\'s backdrop layer is not CABackdropLayer',
  ]);
});

test('the cases are named once, the hourly set is among them, and an sRGB colour is written in Display P3', () => {
  const names = cases().map((c) => c.name);
  expect(new Set(names).size).toBe(names.length);
  expect(HOURLY.filter((n) => !names.includes(n))).toEqual([]);
  const written = inks('srgb-in-p3');
  expect(written.map((i) => [i.space, i.css.startsWith('color(display-p3 ')])).toEqual([['displayP3', true], ['displayP3', true], ['displayP3', true]]);
  expect(written.map((i) => i.linear.map((v) => v.toFixed(4)))).toEqual(inks('srgb').map((i) => i.linear.map((v) => v.toFixed(4))));
  // An HDR ink is tagged with its peak in linear Rec. 2020, as Exact tags it
  expect(inks('hdr').map((i) => i.headroom)).toEqual([2, 2, 2.4]);
});

test('the five offsets run from the top inset to the content\'s end in quarters', () => {
  expect(offsets({ contentSize: [390, 2000], size: [390, 800], inset: [20, 0, 40, 0] })).toEqual([-20, 295, 610, 925, 1240]);
  expect(offsets({ contentSize: [390, 500], size: [390, 800], inset: [0, 0, 0, 0] })).toEqual([0, 0, 0, 0, 0]);
});

test('a list whose size moves is stepped through its range until one pass sees one size', async () => {
  // A list 2,000 points long in an 800-point port inset 20 points each end, which grows 100 points the first `grows`
  // times a row below 1,000 shows
  const list = (grows) => ({ asked: [], height: 2000, async ask({ offset: [, y] }) {
    this.asked.push(y);
    if (y > 1000 && grows-- > 0) this.height += 100;
    return { scroller: { offset: [0, y], contentSize: [390, this.height], size: [390, 800], inset: [20, 0, 20, 0] } };
  } });
  const at = (height) => ({ contentSize: [390, height], size: [390, 800], inset: [20, 0, 20, 0] });
  const still = list(0);
  expect(await holdSize(still, at(2000), [2000, 2000])).toEqual({ scroller: at(2000) });
  expect(still.asked).toEqual([]);
  const growing = list(1);
  expect((await holdSize(growing, at(2000), [1900, 2000])).scroller.contentSize).toEqual([390, 2100]);
  // The first pass grew the list; the second saw one size
  expect(growing.asked).toEqual([-20, 740, 1500, -20, 740, 1500]);
  expect(await holdSize(list(99), at(2000), [1900, 2000])).toEqual({ heights: [2200, 2200, 2200, 2300, 2400] });
});

test('a scroller reaches an offset where it stands there, or at its end where the offset lies past it', () => {
  const at = (y, contentHeight = 2000) => ({ offset: [0, y], contentSize: [390, contentHeight], size: [390, 800], inset: [0, 0, 0, 0] });
  expect(reached(at(600), 600)).toBe(true);
  expect(reached(at(0), 600)).toBe(false);
  // The end moved up 12 points as rows refined their heights: the move stopped at the new end
  expect(reached(at(1188, 1988), 1200)).toBe(true);
  expect(reached(at(1100, 1988), 1200)).toBe(false);
});

test('a baseline holds an inventory\'s structure, not its timing, identity or settling', () => {
  const inv = { k: 'inventory', t: 1, ms: 2, tries: 3, label: 'x', why: 'rest', settled: true, pending: 0, pendingSeen: 2, visited: 9, scroller: {}, mounted: 4, features: {} };
  expect(structural(inv)).toEqual({ mounted: 4, features: {} });
});

/** A scroller 100 points down a window, a text row and a picture row's caption in it, and the picture's layer */
const COLUMNS = ['x', 'y', 'width', 'height', 'space', 'bitsPerComponent', 'headroom', 'range'];
const rows = [{ index: 0, label: 'Row 0: one', kind: 'label', file: '' }, { index: 1, label: 'Picture 1: p3 small', kind: 'small', file: 'p3-small-0.png' }];
const pictures = [{ file: 'p3-small-0.png', space: 'p3' }, { file: 'pq-small-0.png', space: 'pq' }];
const screen = ({ text = 2, layer = ['kCGColorSpaceDisplayP3', 8, 1, 'standard'], frame = [16, 150, 80, 53], extra = [] } = {}) => ({
  inv: { scroller: { frame: [0, 100, 400, 600] }, kinds: { text }, storage: { imageColumns: COLUMNS, images: [[16, 150, 80, 53, ...layer]] } },
  tree: { elements: [
    { type: 'StaticText', label: 'Above the scroller', frame: [0, 20, 400, 20] },
    { type: 'StaticText', label: 'Row 0: one', frame: [16, 110, 350, 20] },
    { type: 'StaticText', label: 'Picture 1: p3 small', frame: [108, 166, 250, 20] },
    { type: 'Image', label: 'p3-small-0.png', frame }, ...extra] },
});

test('a screen qualifies when its rows show and draw their text, and their pictures show at their size and rendition', () => {
  const { inv, tree } = screen();
  expect(qualify(rows, inv, tree, pictures)).toEqual([]);
});

test('a screen fails on text no row has, rows whose text no layer draws, and pictures missing, misplaced or misread', () => {
  const stray = screen({ extra: [{ type: 'StaticText', label: '第4行：別のテキスト', frame: [16, 400, 350, 20] }] });
  expect(qualify(rows, stray.inv, stray.tree, pictures)).toEqual(['shows text no row has: "第4行：別のテキスト"']);
  const undrawn = screen({ text: 1 });
  expect(qualify(rows, undrawn.inv, undrawn.tree, pictures)).toEqual(['shows 2 rows\' text and draws 1 layers of text']);
  const elsewhere = screen({ frame: [16, 400, 80, 53] });
  expect(qualify(rows, elsewhere.inv, elsewhere.tree, pictures)).toEqual(['"Picture 1: p3 small" shows no p3-small-0.png']);
  const large = screen({ frame: [16, 150, 160, 107] });
  expect(qualify(rows, large.inv, large.tree, pictures)).toEqual(['p3-small-0.png is shown at 160 by 107, not 80 by 53']);
  const misread = screen({ layer: ['kCGColorSpaceSRGB', 16, 1, 'standard'] });
  expect(qualify(rows, misread.inv, misread.tree, pictures)).toEqual([
    'p3-small-0.png is shown in kCGColorSpaceSRGB, not kCGColorSpaceDisplayP3', 'p3-small-0.png is shown at 16 bits, not 8']);
  // A row above the scroller is not one it shows
  const above = screen();
  above.tree.elements = [{ type: 'StaticText', label: 'Row 0: one', frame: [16, 20, 350, 20] }];
  expect(qualify(rows, above.inv, above.tree, pictures)).toEqual(['no row of the case shows']);
});

test('the rows a screen shows are one run that fills its port', () => {
  // Rows of a case of 20, 80 points apart from `top`, in a port from 100 to 700 points down the window
  const many = Array.from({ length: 20 }, (_, index) => ({ index, label: `Row ${index}`, kind: 'label', file: '' }));
  const at = (indices, top = 110) => ({ inv: { scroller: { frame: [0, 100, 400, 600] }, kinds: { text: 20 } },
    tree: { elements: indices.map((i, k) => ({ type: 'StaticText', label: `Row ${i}`, frame: [16, top + k * 80, 350, 60] })) } });
  const filled = at([3, 4, 5, 6, 7, 8, 9, 10]);
  expect(qualify(many, filled.inv, filled.tree, [])).toEqual([]);
  const missing = at([3, 4, 6, 7, 8, 9, 10, 11]);
  expect(qualify(many, missing.inv, missing.tree, [])).toEqual(['shows rows 4 and 6 and none between']);
  // Three rows built of the eight the port holds
  const partly = at([3, 4, 5]);
  expect(qualify(many, partly.inv, partly.tree, [])).toEqual(['shows no row in the bottom 370 pt of the port']);
  const low = at([5, 6, 7, 8], 300);
  expect(qualify(many, low.inv, low.tree, [])).toEqual(['shows no row in the top 200 pt of the port']);
  // The room above the case's first row and below its last is the content's top and end
  const start = at([0, 1, 2, 3, 4], 300);
  expect(qualify(many, start.inv, start.tree, [])).toEqual([]);
  const end = at([17, 18, 19]);
  expect(qualify(many, end.inv, end.tree, [])).toEqual([]);
});

test('an HDR source is an SDR rendition when its picture has no headroom above SDR white, or its layer\'s range is standard', () => {
  const hdr = [{ label: 'Picture 1: pq small', kind: 'small', file: 'pq-small-0.png' }];
  const at = (headroom, range) => {
    const { inv, tree } = screen({ text: 1, layer: ['kCGColorSpaceITUR_2100_PQ', 16, headroom, range] });
    tree.elements = [{ type: 'StaticText', label: 'Picture 1: pq small', frame: [108, 166, 250, 20] }, { type: 'Image', label: 'pq-small-0.png', frame: [16, 150, 80, 53] }];
    return qualify(hdr, inv, tree, pictures);
  };
  expect(at(1, 'high')).toEqual([]);
  expect(at(4.93, 'standard')).toEqual([]);
  expect(at(4.93, 'high')).toEqual(['pq-small-0.png is shown above SDR white (headroom 4.93, range high) on a display with none']);
});

test('a capture path qualifies for what its controls read: inside sRGB, outside it, above SDR white', () => {
  expect(qualifyCapture(CONTROLS)).toMatchObject({ tolerance: 0.01, srgb: true, p3: true, hdr: true });
  const clipped = { ...CONTROLS, 'p3-red': [1, 0, 0], 'hdr-white': [1, 1, 1] };
  expect(qualifyCapture(clipped)).toMatchObject({ srgb: true, p3: false, hdr: false });
  const off = { ...CONTROLS, 'srgb-red': [0.95, 0, 0] };
  expect(qualifyCapture(off)).toMatchObject({ tolerance: 0.05, srgb: false, p3: false, hdr: false });
});

const srgbOnly = qualifyCapture({ ...CONTROLS, 'p3-red': [1, 0, 0], 'hdr-white': [1, 1, 1] });

test('swatches are checked through a path that reads their space, otherwise by the colour each one\'s layer paints', () => {
  const want = inks('srgb')[0].linear, srgb = ['kCGColorSpaceSRGB', 'untagged'];
  expect(colourProblems({ space: 'srgb' }, { 'swatch-0': { read: want, painted: srgb } }, srgbOnly)).toEqual({ problems: [] });
  expect(colourProblems({ space: 'srgb' }, { 'swatch-0': { read: [1, 1, 1], painted: srgb } }, srgbOnly).problems).toHaveLength(1);
  expect(colourProblems({ space: 'srgb' }, {}, srgbOnly).problems).toEqual(['shows no swatch whole']);
  const two = (painted) => ({ 'swatch-0': { read: [1, 0, 0], painted: painted[0] }, 'swatch-3': { read: [1, 0, 0], painted: painted[1] } });
  const p3 = ['kCGColorSpaceExtendedDisplayP3', 'untagged'];
  expect(colourProblems({ space: 'p3' }, two([p3, p3]), srgbOnly)).toEqual({ unverified: 'the capture path does not read p3', problems: [] });
  expect(colourProblems({ space: 'p3' }, two([p3, srgb]), srgbOnly).problems).toEqual(['swatch-3 paints kCGColorSpaceSRGB at headroom untagged, not a colour in Display P3']);
  const hdr = ['kCGColorSpaceExtendedLinearSRGB', '2'];
  expect(colourProblems({ space: 'hdr' }, two([hdr, hdr]), srgbOnly).problems).toEqual([]);
  expect(colourProblems({ space: 'hdr' }, two([hdr, null]), srgbOnly).problems).toEqual(['swatch-3 paints no colour of its own, not a colour tagged above SDR white']);
});

test('text rows show their inks: as themselves where the capture reads them, else by hue, and only the case\'s', () => {
  const row = (near, hue) => ({ near, hue });
  expect(inkProblems({ space: 'srgb', ink: 'single' }, { 'Row 0': row([300, 0, 0], [400, 0, 0]) }, srgbOnly)).toEqual({ problems: [] });
  // Red of another shade: of the ink's hue, but not the ink, where the capture reads sRGB
  expect(inkProblems({ space: 'srgb', ink: 'single' }, { 'Row 0': row([2, 0, 0], [400, 0, 0]) }, srgbOnly).problems).toEqual(['"Row 0" shows too little of ink 0']);
  // Black text: no pixel of the ink, nor of its hue
  expect(inkProblems({ space: 'srgb', ink: 'single' }, { 'Row 0': row([0, 0, 0], [0, 0, 0]) }, srgbOnly).problems).toEqual(['"Row 0" shows too little of ink 0']);
  // A P3 case read by hue alone, its runs collapsed to one ink
  expect(inkProblems({ space: 'p3', ink: 'runs' }, { 'Row 0': row([0, 0, 0], [500, 0, 0]) }, srgbOnly)).toEqual({
    unverified: 'the capture path does not read p3', problems: ['"Row 0" shows too little of ink 1', '"Row 0" shows too little of ink 2'] });
  expect(inkProblems({ space: 'hdr', ink: 'single' }, { 'Row 0': row([0, 0, 0], [500, 30, 0]) }, srgbOnly).problems).toEqual(['"Row 0" shows ink 1 in a single-ink case']);
});

test('the changing screen qualifies as its rows at the last version, with that version\'s pictures', () => {
  const changed = changedRows([{ index: 3, label: 'Row 3', kind: 'changing', file: '' }], 5);
  expect(changed).toEqual([{ index: 3, label: 'Row 3, version 5', kind: 'changing', file: 'srgb-small-0.png' }]);
  const at = (version, file) => ({ scroller: { frame: [0, 0, 400, 600] }, kinds: { text: 1 },
    storage: { imageColumns: COLUMNS, images: [[16, 10, 80, 53, 'kCGColorSpaceSRGB', 8, 1, 'standard']] } });
  const tree = (version, file) => ({ elements: [{ type: 'StaticText', label: `Row 3, version ${version}`, frame: [108, 20, 200, 20] },
    { type: 'Image', label: file, frame: [16, 10, 80, 53] }] });
  const srgb = [{ file: 'srgb-small-0.png', space: 'srgb' }];
  expect(qualify(changed, at(), tree(5, 'srgb-small-0.png'), srgb)).toEqual([]);
  expect(qualify(changed, at(), tree(4, 'srgb-small-0.png'), srgb)).toEqual(['no row of the case shows', 'shows text no row has: "Row 3, version 4"']);
  expect(qualify(changed, at(), tree(5, 'srgb-small-3.png'), srgb)).toEqual(['"Row 3, version 5" shows no srgb-small-0.png']);
});

test('the calibration screen adds one sRGB picture in each app, exact rectangles in the twin and at least them in Exact', () => {
  const inv = (layers, bounds, images) => ({ layers, bounds, storage: { imageColumns: ['pixelsWide', 'pixelsHigh', 'bitsPerComponent', 'space'], images } });
  const base = inv(10, 1000, []), picture = [96, 96, 8, 'kCGColorSpaceSRGB'];
  const added = 100 * 50 * 9 + 32 * 32 * 9;
  expect(calibration(base, inv(12, 1000 + added, [picture]), 3, 'uikit').problems).toEqual([]);
  expect(calibration(base, inv(12, 1000 + added - 9, [picture]), 3, 'uikit').problems).toEqual([`shows ${added - 9} pixels of bounds more, not ${added}`]);
  expect(calibration(base, inv(14, 1000 + added, [picture]), 3, 'uikit').problems).toEqual(['shows 4 layers more, not 2']);
  expect(calibration(base, inv(14, 1000 + added + 500, [picture]), 3, 'exact')).toEqual({ problems: [], added: { layers: 4, bounds: added + 500 } });
  expect(calibration(base, inv(13, 1000 + 32 * 32 * 9, [picture]), 3, 'exact').problems).toEqual([`shows ${32 * 32 * 9} pixels of bounds more, under the ${added} the box and picture cover`]);
  expect(calibration(base, inv(12, 1000 + added, [[96, 96, 16, 'kCGColorSpaceSRGB']]), 3, 'exact').problems).toEqual(['shows the picture at 16 bits in kCGColorSpaceSRGB']);
  // Another image 96 pixels wide, a line of text's, is not the picture
  expect(calibration(base, inv(13, 1000 + added, [picture, [96, 40, 8, 'kCGColorSpaceSRGB']]), 3, 'exact').problems).toEqual([]);
});

test('the twins lay a case out alike where each row\'s text has the same x and width in both', () => {
  const text = (label, frame) => ({ type: 'StaticText', label, frame });
  const exact = [text('Row 0', [36, 60, 330, 20]), text('Row 1', [36, 100, 330, 44]), text('Only in Exact', [36, 160, 330, 20])];
  // Line pitch moves a row down and makes it taller; neither is a difference of layout
  expect(layoutDifferences(exact, [text('Row 0', [36, 45, 330, 20]), text('Row 1', [36, 85, 330, 48])])).toEqual([]);
  expect(layoutDifferences(exact, [text('Row 0', [56, 60, 290, 20])])).toEqual(['"Row 0" is at x 36, 330 wide in Exact and at x 56, 290 wide in UIKit']);
  // A label stretched across its row where Exact's keeps its own width
  expect(layoutDifferences(exact, [text('Row 0', [36, 60, 350, 20])])).toEqual(['"Row 0" is at x 36, 330 wide in Exact and at x 36, 350 wide in UIKit']);
});

test('a census names layer classes as the phone\'s probe did, and says by how much each differs from the phone\'s', () => {
  expect(['CALayer', 'ExactKit.NodeLayer', '_TtC8ExactKitP33_ED520D1B32E1724EB56227BF533039B414NodeImageLayer', '_TtC7SwiftUIP33_05C1F5BE6EE7940FED05100EA822F7B314SDFPortalLayer'].map(className))
    .toEqual(['CALayer', 'NodeLayer', 'NodeImageLayer', 'SDFPortalLayer']);
  expect(classDifferences({ CALayer: 100, NodeLayer: 26, CABackdropLayer: 6 }, { CALayer: 93, NodeLayer: 26, CAMetalLayer: 1, CABackdropLayer: 3 }))
    .toEqual({ CABackdropLayer: 3, CALayer: 7, CAMetalLayer: -1 });
});

test('dark appearance crosses one case of each screen it can change, and every other case is light', () => {
  const dark = cases().filter((c) => c.appearance === 'dark');
  expect(dark.map((c) => c.name)).toEqual(['text-srgb-single-dark', 'pictures-srgb-dark', 'colours-srgb-dark', 'effects-dark', 'mixed-dark']);
  for (const c of dark) expect({ ...c, name: c.name.replace(/-dark$/, ''), appearance: undefined }).toEqual({ ...cases().find((b) => b.name === c.name.replace(/-dark$/, '')), appearance: undefined });
});

test('the walk\'s cost is checked on the admitted case that mounts the most layers', () => {
  const baseline = JSON.parse(readFileSync(join(import.meta.dirname, 'baseline.json'), 'utf8'));
  const most = (c) => Math.max(...(baseline.cases[c].exact.fields?.mounted ?? [0]).map((v) => (typeof v === 'object' ? Math.max(...v.varies) : v)));
  expect(Object.keys(baseline.cases).toSorted((a, b) => most(b) - most(a))[0]).toBe(WALK_CASE);
});

test('a read is judged only where the bench could read it: settled, where it asked, whole, reported and in its appearance', () => {
  const read = { at: 100, settled: true, stood: 100, reached: true, cut: 0, end: null, pending: 0, app: 'exact', style: 'light' };
  expect(unread(read)).toEqual([]);
  expect(unread({ ...read, settled: false, stood: 40 })).toEqual(['did not settle within 5 s at 100']);
  expect(unread({ ...read, reached: false, stood: 90 })).toEqual(['reached 90, not 100']);
  expect(unread({ ...read, end: 160 })).toEqual(['stood at 100, 60 pt short of the content\'s end']);
  expect(unread({ ...read, cut: 500 })).toEqual(['the accessibility tree was cut at 500 elements']);
  expect(unread({ ...read, pending: 'unreported' })).toHaveLength(1);
  expect(unread({ ...read, app: 'uikit', pending: 'unreported' })).toEqual([]);
  expect(unread({ ...read, appearance: 'dark' })).toEqual(['showed light appearance, not dark']);
});

test('a simulator a bench made is a leftover once that bench has ended', () => {
  const alive = (pid) => pid === 41;
  expect(['Exact Scroll Render 41', 'Exact Scroll Render 42', 'Exact Scroll Render', 'Render Inventory Duo', 'Exact Scroll Render 4x'].map((n) => leftover(n, alive)))
    .toEqual([false, true, true, false, false]);
});
