import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { admitted, CHURN, checkLines, compare, fields, LAUNCHES, merged, mismatch, outcome, ratios, remeasured, serialize, tolerance, within } from './baseline.mjs';
import { PINNED } from './run.mjs';

const COLUMNS = ['x', 'y', 'width', 'height', 'pixelsWide', 'pixelsHigh', 'bitsPerComponent', 'bitsPerPixel', 'bytesPerRow', 'space', 'headroom', 'footprint', 'source', 'sourceScale', 'range'];
const picture = (x, wide, bits = 8, space = 'kCGColorSpaceSRGB') => [x, 0, 80, 53, wide, wide, bits, bits * 4, wide * bits / 2, space, 1, wide * wide * bits / 2, 0, 2, 'standard'];
const inventory = (over = {}) => ({
  visited: 50, mounted: 40, layers: 30, animating: 0, bounds: 1000, boundsPerViewport: 1.5,
  kinds: { text: 4, contents: 6 }, features: { mask: [1, 900], group: [0, 0] }, private: { backdrop: [1, 300], portal: 'unavailable' },
  storage: { images: [picture(0, 240), picture(100, 240), picture(200, 480, 16, 'kCGColorSpaceDisplayP3')], imageColumns: COLUMNS,
    surfaces: [[10, 10, 'BGRA', 4096, 0]], surfaceColumns: ['pixelsWide', 'pixelsHigh', 'format', 'allocSize', 'source'], drawn: { RGBA8: 3 }, bytes: { surfaces: 4096, imageEstimate: 5000 }, unknown: 0, unknownKinds: {}, sources: 3 },
  range: { preferredDynamicRange: { standard: 30 }, colorTags: { untagged: 2 } },
  ...over,
});

test('an inventory\'s fields are its counts, its tallies split, its pictures counted by format with a digest of the table', () => {
  const f = fields(inventory());
  expect(f).toMatchObject({
    mounted: 40, layers: 30, bounds: 1000, 'kinds.text': 4, 'features.mask.count': 1, 'features.mask.pixels': 900,
    'private.backdrop.count': 1, 'private.portal': 'unavailable', 'storage.drawn.RGBA8': 3, 'storage.bytes.imageEstimate': 5000,
    'storage.images.8/32 kCGColorSpaceSRGB 1 standard.count': 2, 'storage.images.8/32 kCGColorSpaceSRGB 1 standard.pixels': 2 * 240 * 240,
    'storage.images.16/64 kCGColorSpaceDisplayP3 1 standard.count': 1, 'storage.surfaces.BGRA.allocSize': 4096,
    'range.preferredDynamicRange.standard': 30,
  });
  // A walk's size and a ratio of a held count are not fields of their own
  expect(f.visited).toBeUndefined();
  expect(f.boundsPerViewport).toBeUndefined();
  // A picture moved on screen keeps its format's counts and changes the digest
  const moved = inventory();
  moved.storage.images[0] = picture(10, 240);
  const g = fields(moved);
  expect(g['storage.images.8/32 kCGColorSpaceSRGB 1 standard.count']).toBe(2);
  expect(g['storage.images.digest']).not.toBe(f['storage.images.digest']);
});

test('a field is held where every launch has its value, a launch that lacks it counting 0, and else varies', () => {
  const launch = (text, extra, offsets = [0, 100]) => ({ offsets, fields: [{ text, layers: 3 }, { text, layers: 3, ...extra }], churn: [2000, text, 5, 0, 0, 0, 90, 180] });
  const out = admitted([launch(4, {}), launch(4, { gradient: 1 }), launch(5, {})]);
  expect(out.offsets).toEqual([0, 100]);
  expect(out.fields).toEqual({ gradient: [0, { varies: [0, 1] }], layers: [3, 3], text: [{ varies: [4, 5] }, { varies: [4, 5] }] });
  expect(out.churn).toEqual({ columns: CHURN, launches: [[2000, 4, 5, 0, 0, 0, 90, 180], [2000, 4, 5, 0, 0, 0, 90, 180], [2000, 5, 5, 0, 0, 0, 90, 180]] });
  expect(admitted([launch(4, {}), launch(4, {}, [0, 120])]).offsets).toEqual({ varies: [[0, 100], [0, 120]] });
});

test('a churn tolerance is the value the flings agree on, else their line in travel and the spread of their distance from it', () => {
  expect(tolerance([2000, 2100, 2200], [42, 42, 42])).toEqual({ exactly: 42 });
  // Sets that follow travel: a long fling may set more than any short one did, and a few more at the same travel fail
  const travels = [2000, 2100, 2200, 2300], sets = [70, 75, 81, 85];
  const t = tolerance(travels, sets);
  expect(t.line.map((v) => Number(v.toFixed(3)))).toEqual([-31.9, 0.051]);
  expect(within(t, 2500, 96)).toBe(true);
  expect(within(t, 2000, 76)).toBe(false);
  expect([within(t, 2000, 69), within(t, 2000, 68)]).toEqual([true, false]);
  // Every value on one line holds a later one to half a count of it
  const exact = tolerance([2000, 2200], [80, 90]);
  expect([within(exact, 2100, 85), within(exact, 2100, 86)]).toEqual([true, false]);
  // Ten flings of one travel are held to their own range widened by its width
  expect(within(tolerance([2000, 2000], [78, 86]), 2000, 94)).toBe(true);
  expect(within(tolerance([2000, 2000], [78, 86]), 2000, 95)).toBe(false);
});

/** A baseline of one case, `text`, with one held field and one that varies at two offsets, and churn whose sets follow
 * travel; its inventories show no pictures */
const none = fields({})['storage.images.digest'];
const device = { type: 'iPhone-Duo', runtime: 'iOS-27-1', runtimeBuild: '24A94425' };
const baseline = () => ({
  device,
  cases: { text: { fixture: 'f1', host: 'mac', exact: {
    offsets: [0, 100], fields: { mounted: [40, 40], layers: [30, 31], bounds: [1000, 1000], 'kinds.text': [{ varies: [4, 5] }, 4], 'storage.images.digest': [none, none] },
    churn: { columns: CHURN, launches: [[2000, 78, 42, 0, 0, 0, 90, 180], [2200, 86, 46, 0, 0, 0, 95, 190]] },
  } } },
});
const report = ({ layers = [30, 31], text = [5, 4], extra = {}, offsets = [0, 100], sets = 82, sources = 44, travel = 2100, wrong = [], unmeasured = [], uikit = true } = {}) => ({
  device, host: 'mac', fixtures: { text: 'f1' },
  cases: { text: {
    exact: { rest: { offsets, measured: layers.map((l, i) => ({ problems: i ? wrong : [], unmeasured: i ? unmeasured : [], inventory: { mounted: 40, layers: l, bounds: 1000, kinds: { text: text[i] }, ...(i ? extra : {}) } })) },
      gesture: fling(travel, sets, sources) },
    uikit: uikit ? { rest: { offsets, measured: layers.map(() => ({ problems: [], unmeasured: [], inventory: { mounted: 10, layers: 10, bounds: 100 } })) },
      gesture: { problems: [], unmeasured: [], travel: 2000, churn: { sets: 0, sources: 0 } } } : { error: 'the twin showed no scroller' },
  } },
});
const fling = (travel, sets, sources, unmeasured = []) => ({ problems: [], unmeasured, travel, churn: { sets, sources, bytes: { surfaces: 0, imageEstimate: 0 }, unknown: 0, updates: 92, phaseCallbacks: 184 } });
const texts = (findings) => findings.map((f) => `${f.case}: ${f.text}`);

test('a case\'s outcome is wrong where its settled content is, else unmeasured where the bench could not read it', () => {
  expect(outcome(report().cases.text.exact)).toEqual({ outcome: 'measured', problems: [] });
  expect(outcome(report({ unmeasured: ['did not settle within 5 s at 100'] }).cases.text.exact)).toEqual({ outcome: 'unmeasured', problems: ['did not settle within 5 s at 100'] });
  // Wrong content outweighs what could not be read
  expect(outcome(report({ wrong: ['no row of the case shows'], unmeasured: ['reached 90, not 100'] }).cases.text.exact).outcome).toBe('wrong');
  expect(outcome({ error: 'the fling: no touch' })).toEqual({ outcome: 'unmeasured', problems: ['the fling: no touch'] });
  expect(outcome(undefined).outcome).toBe('unmeasured');
});

test('a run compares with the baseline: held fields exactly, varying ones not, churn on its line in travel', () => {
  expect(compare(baseline(), report())).toEqual({ regressions: [], excursions: [], unfinished: [], unadmitted: [] });
  expect(texts(compare(baseline(), report({ layers: [30, 32] })).regressions)).toEqual(['text: at 100: layers is 32, not 31']);
  // A count the baseline never saw was 0 in every launch
  expect(texts(compare(baseline(), report({ extra: { kinds: { text: 4, gradient: 2 } } })).regressions)).toEqual(['text: at 100: kinds.gradient is 2, not 0']);
  expect(compare(baseline(), report({ sets: 87 })).excursions).toMatchObject([{ case: 'text', column: 'sets', side: 'above', value: 87, text: 'sets is 87 over 2100 pt, outside 81.5 to 82.5 at that travel' }]);
  expect(compare(baseline(), report({ sets: 77 })).excursions).toMatchObject([{ column: 'sets', side: 'below' }]);
  expect(compare(baseline(), report({ sets: 90, sources: 48, travel: 2300 })).excursions).toEqual([]);
  // A fling far beyond the travel the line was fitted on is not compared
  expect(compare(baseline(), report({ sets: 110, sources: 58, travel: 2700 }))).toMatchObject({ excursions: [],
    unfinished: [{ case: 'text', text: 'its fling travelled 2700 pt, beyond the 1800 to 2400 pt its churn was admitted for' }] });
  expect(texts(compare(baseline(), report({ offsets: [0, 120] })).regressions)).toEqual(['text: its offsets are 0,120, not 0,100: the content\'s size changed']);
  // Another Mac admitted the churn a value leaves
  expect(compare(baseline(), { ...report({ sets: 87 }), host: 'other' }).excursions[0].text).toEndWith(' (admitted on mac)');
});

test('a case wrong in either app is a regression, one not read is unfinished, and a run on another runtime compares nothing', () => {
  expect(texts(compare(baseline(), report({ wrong: ['no row of the case shows'], layers: [99, 99] })).regressions)).toEqual(['text: stopped qualifying in exact: no row of the case shows']);
  expect(compare(baseline(), report({ unmeasured: ['did not settle within 5 s at 100'] }))).toMatchObject({ regressions: [],
    unfinished: [{ case: 'text', text: 'not measured in exact: did not settle within 5 s at 100' }] });
  expect(texts(compare(baseline(), report({ uikit: false })).unfinished)).toEqual(['text: not measured in uikit: the twin showed no scroller']);
  const elsewhere = compare(baseline(), { ...report(), device: { ...device, runtimeBuild: '24B5000' } });
  expect(elsewhere).toEqual({ regressions: [], excursions: [], unadmitted: [],
    unfinished: [{ case: 'runtime', text: 'baselines are for iPhone-Duo on iOS-27-1 (24A94425); this run is on iPhone-Duo on iOS-27-1 (24B5000): admit them there' }] });
  expect(mismatch(baseline(), { ...device, runtimeBuild: '' })).toEndWith('(no runtime build): admit them there');
  expect(mismatch(baseline(), device)).toBeNull();
  expect(mismatch(baseline(), { ...device, type: 'iPhone-18-Pro' })).toContain('this run is on iPhone-18-Pro on iOS-27-1 (24A94425)');
  const unheld = report();
  unheld.cases.list = unheld.cases.text;
  expect(compare(baseline(), unheld).unadmitted).toEqual(['list']);
  // A changed fixture is named beside what moved
  const changed = report({ layers: [30, 32] });
  changed.fixtures.text = 'f2';
  expect(texts(compare(baseline(), changed).regressions)).toEqual(['text: at 100: layers is 32, not 31 (the fixture changed since this case was admitted)']);
});

test('churn off its line the same way twice is a regression; once, reported with both rows; a second fling not read is unfinished', () => {
  const churn = baseline().cases.text.exact.churn, first = compare(baseline(), report({ sets: 87 })).excursions;
  const rows = '(rows [2100,87,44,0,0,0,92,184] and [2100,88,44,0,0,0,92,184])';
  expect(texts(remeasured(churn, first, { gesture: fling(2100, 88, 44) }).regressions)).toEqual([`text: sets is 87 over 2100 pt, outside 81.5 to 82.5 at that travel, and again 88 over 2100 pt ${rows}`]);
  const lone = remeasured(churn, first, { gesture: fling(2100, 82, 44) });
  expect(lone.regressions).toEqual([]);
  expect(texts(lone.reported)).toEqual(['text: sets is 87 over 2100 pt, outside 81.5 to 82.5 at that travel once; flung again, sets was 82 over 2100 pt (rows [2100,87,44,0,0,0,92,184] and [2100,82,44,0,0,0,92,184])']);
  // Off the other way the second time is not the same excursion, and is itself reported
  const other = remeasured(churn, first, { gesture: fling(2100, 77, 44) });
  expect(other.regressions).toEqual([]);
  expect(texts(other.reported)[1]).toStartWith('text: flung again, sets is 77 over 2100 pt, outside 81.5 to 82.5');
  expect(texts(remeasured(churn, first, { gesture: fling(2100, 88, 44, ['did not decelerate']) }).unfinished)).toEqual(['text: its fling, measured again after sets left the line, was not measured: did not decelerate']);
  expect(texts(remeasured(churn, first, { gesture: { ...fling(2100, 82, 44), problems: ['made 4 of 5 replacements'] } }).regressions)).toEqual(['text: stopped qualifying when flung again after sets left the line: made 4 of 5 replacements']);
  expect(remeasured(churn, first, { error: 'the fling: no touch' }).unfinished[0].text).toEndWith('was not measured: the fling: no touch');
  expect(remeasured(churn, first, { gesture: fling(2700, 110, 58) }).unfinished[0].text).toStartWith('measured again after leaving its line, its fling travelled 2700 pt');
});

test('the check prints one line a finding, failing on regressions and unfinished cases', () => {
  expect(checkLines({ regressions: [{ case: 'text', text: 'a' }], unfinished: [{ case: 'runtime', text: 'b' }], reported: [{ case: 'mixed', text: 'c' }], unadmitted: ['list'] }))
    .toEqual(['REGRESSION text: a', 'UNFINISHED runtime: b', 'REPORTED mixed: c', 'REPORTED list: not admitted to the baseline']);
});

test('ratios are Exact over UIKit where both measured the case, the difference where UIKit has none', () => {
  expect(ratios(report())).toEqual({ text: { mounted: 4, layers: 3.05, bounds: 10, sets: { difference: 82 }, sources: { difference: 44 } } });
  expect(ratios(report({ uikit: false }))).toEqual({});
});

test('an admission keeps the cases it did not admit on the same runtime build, and refuses a new build unless it admits them all', () => {
  const a = { fixture: 'a' }, b = { fixture: 'b' };
  const held = { device, cases: { text: a, mixed: a } };
  expect(merged(held, device, { text: b })).toEqual({ device, cases: { mixed: a, text: b } });
  expect(merged(null, device, { text: b })).toEqual({ device, cases: { text: b } });
  const moved = { ...device, runtimeBuild: '24B5000' };
  expect(() => merged(held, moved, { text: b })).toThrow('admit every case it holds to move it (mixed were not admitted)');
  expect(merged(held, moved, { text: b, mixed: b })).toEqual({ device: moved, cases: { mixed: b, text: b } });
});

test('the baseline is written one field to a line and reads back as it was', () => {
  const text = serialize(baseline());
  expect(JSON.parse(text)).toEqual(baseline());
  expect(text).toContain('"layers": [30,31]');
  expect(text).toContain('"kinds.text": [{"varies":[4,5]},4]');
  expect(text).toContain('\n      [2000,78,42,0,0,0,90,180],\n');
});

test('the committed baseline is as admission writes it: ten launches of both apps on the pinned device', () => {
  const file = readFileSync(join(import.meta.dirname, 'baseline.json'), 'utf8'), committed = JSON.parse(file);
  expect(serialize(committed)).toBe(file);
  expect([committed.device.type, committed.device.runtime]).toEqual([PINNED.device, PINNED.runtime]);
  expect(committed.device.runtimeBuild).toBeTruthy();
  for (const c of Object.values(committed.cases)) {
    expect(c.launches).toBe(LAUNCHES);
    for (const app of ['exact', 'uikit']) expect(c[app].churn?.launches.length ?? LAUNCHES).toBe(LAUNCHES);
  }
});
