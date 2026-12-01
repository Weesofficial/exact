// The scroll render bench's baseline (LLP 1144 D7, "What is held"): what ten qualified launches of one build agree
// on, and the churn they show, and how a later run compares with it. Pure: `run.mjs` measures, this decides.
import { createHash } from 'node:crypto';

/** The churn columns a baseline keeps for each launch's fling, and those that carry a tolerance. Updates and phase
 * callbacks count the display's time on the Mac that ran the fling, and the travel qualifies it: they are reported. */
export const CHURN = ['travel', 'sets', 'sources', 'surfaces', 'imageEstimate', 'unknown', 'updates', 'phaseCallbacks'];
export const TOLERANCED = ['sets', 'sources', 'surfaces', 'imageEstimate', 'unknown'];
/** The launches a baseline is admitted from */
export const LAUNCHES = 10;

/** What one app's measure of a case (`report.cases[c][app]`) came to (LLP 1144 D7, `--check`): `wrong` where the
 * settled content is not the case's, `unmeasured` where something kept the bench from reading settled content, and
 * `measured` where neither; with the problems of the outcome */
export function outcome(r) {
  const wrong = [...(r?.rest?.problems ?? []), ...(r?.rest?.measured ?? []).flatMap((m) => m.problems), ...(r?.gesture?.problems ?? [])];
  if (wrong.length) return { outcome: 'wrong', problems: wrong };
  const unmeasured = r ? [r.error, ...(r.rest?.unmeasured ?? []), ...(r.rest?.measured ?? []).flatMap((m) => m.unmeasured ?? []), ...(r.gesture?.unmeasured ?? [])].filter(Boolean) : ['not run'];
  return unmeasured.length ? { outcome: 'unmeasured', problems: unmeasured } : { outcome: 'measured', problems: [] };
}
/** Whether one app's measure of a case may be compared or admitted */
export const qualified = (r) => outcome(r).outcome === 'measured';

/** An inventory's fields: one scalar for each count, by path. A `[count, pixels]` tally is two fields, and a map with
 * keys of its own one field a key, a key it lacks counting 0. The pictures are counted by format (depth, colour space,
 * headroom and their layer's range), with their whole table as one more field, a digest; surfaces by format. */
export function fields(inv) {
  const out = {};
  const put = (path, value) => { if (value !== undefined) out[path] = value; };
  const add = (path, value) => { out[path] = (out[path] ?? 0) + value; };
  const tally = (path, value) => { if (Array.isArray(value)) { put(`${path}.count`, value[0]); put(`${path}.pixels`, value[1]); } else put(path, value); };
  for (const key of ['mounted', 'layers', 'bounds', 'animating', 'held']) put(key, inv[key]);
  for (const [kind, n] of Object.entries(inv.kinds ?? {})) put(`kinds.${kind}`, n);
  for (const [name, value] of Object.entries(inv.features ?? {})) tally(`features.${name}`, value);
  // A private class's tally, or `unavailable` where this runtime has no such class
  for (const [name, value] of Object.entries(inv.private ?? {})) tally(`private.${name}`, value);
  const storage = inv.storage ?? {};
  for (const key of ['sources', 'unknown']) put(`storage.${key}`, storage[key]);
  for (const [key, n] of Object.entries(storage.bytes ?? {})) put(`storage.bytes.${key}`, n);
  for (const map of ['drawn', 'unknownKinds']) for (const [key, n] of Object.entries(storage[map] ?? {})) put(`storage.${map}.${key}`, n);
  const reader = (columns) => (row) => (name) => row[columns.indexOf(name)];
  for (const c of (storage.images ?? []).map(reader(storage.imageColumns ?? []))) {
    const format = `storage.images.${c('bitsPerComponent')}/${c('bitsPerPixel')} ${c('space')} ${c('headroom')} ${c('range')}`;
    add(`${format}.count`, 1);
    add(`${format}.pixels`, c('pixelsWide') * c('pixelsHigh'));
    add(`${format}.footprint`, c('footprint'));
    out[`${format}.largestSourceScale`] = Math.max(out[`${format}.largestSourceScale`] ?? 0, c('sourceScale') ?? 0);
  }
  put('storage.images.digest', digest(storage.images ?? []));
  for (const c of (storage.surfaces ?? []).map(reader(storage.surfaceColumns ?? []))) {
    add(`storage.surfaces.${c('format')}.count`, 1);
    add(`storage.surfaces.${c('format')}.allocSize`, c('allocSize'));
  }
  for (const [group, map] of Object.entries(inv.range ?? {})) for (const [key, n] of Object.entries(map)) put(`range.${group}.${key}`, n);
  return out;
}
const digest = (value) => createHash('sha256').update(JSON.stringify(value)).digest('hex').slice(0, 16);

/** What a case's launches in one app agree on (`launches`: each one's `offsets` and `fields` at each offset, and its
 * fling's `churn` row in `CHURN`'s order): the offsets, and for each field its value at each offset, held where every
 * launch has that value (a field a launch lacks is 0) and else `{ varies: [its values] }`; with the churn rows kept. */
export function admitted(launches) {
  const out = {};
  const rest = launches.filter((l) => l.offsets);
  if (rest.length) {
    out.offsets = agree(rest.map((l) => l.offsets));
    const paths = [...new Set(rest.flatMap((l) => l.fields.flatMap(Object.keys)))].sort();
    out.fields = Object.fromEntries(paths.map((path) => [path, rest[0].fields.map((_, i) => agree(rest.map((l) => l.fields[i]?.[path] ?? 0)))]));
  }
  const flung = launches.filter((l) => l.churn);
  if (flung.length) out.churn = { columns: CHURN, launches: flung.map((l) => l.churn) };
  return out;
}
/** One value where all of `values` are it, else `{ varies }` with each distinct one once, in order */
function agree(values) {
  const distinct = [...new Set(values.map((v) => JSON.stringify(v)))].map((v) => JSON.parse(v));
  return distinct.length === 1 ? distinct[0] : { varies: distinct };
}

/** The tolerance a churn column's ten values give (`values`, of flings that travelled `travels`): their value where
 * they all agree; else their line in travel, fitted by least squares, and the range of their distances from it widened
 * by its own width on each side (at least half a count, the line's rounding). A fling's churn follows how far it
 * travelled nearly on a line, so the bare range of values would hold a long fling to what short ones set, and pass a
 * regression smaller than the spread travel makes. */
export function tolerance(travels, values) {
  if (new Set(values).size === 1) return { exactly: values[0] };
  const n = values.length, mx = mean(travels), my = mean(values);
  const sxx = travels.reduce((s, x) => s + (x - mx) ** 2, 0);
  const slope = sxx ? travels.reduce((s, x, i) => s + (x - mx) * (values[i] - my), 0) / sxx : 0;
  const line = [my - slope * mx, slope];
  const off = values.map((v, i) => v - (line[0] + line[1] * travels[i])), lo = Math.min(...off), hi = Math.max(...off);
  const pad = Math.max(hi - lo, 0.5);
  return { line, min: lo - pad, max: hi + pad };
}
const mean = (xs) => xs.reduce((s, x) => s + x, 0) / xs.length;
/** Whether a fling that travelled `travel` and gave `value` lies within `t` */
export const within = (t, travel, value) => ('exactly' in t ? value === t.exactly
  : value - (t.line[0] + t.line[1] * travel) >= t.min && value - (t.line[0] + t.line[1] * travel) <= t.max);

/** A run's report against `baseline` (LLP 1144 D7, `--check`), each finding by case with its text:
 * - `regressions`: Exact's held fields that moved, and cases whose settled content was wrong in either app;
 * - `excursions`: Exact's churn off its line in travel, by column and side, for the check to measure once more;
 * - `unfinished`: cases the bench could not read, or whose fling travelled beyond what its churn was admitted for;
 * - `unadmitted`: cases the baseline does not hold, reported only.
 * A run on another device or runtime build compares nothing (`mismatch`). */
export function compare(baseline, report) {
  const out = { regressions: [], excursions: [], unfinished: [], unadmitted: [] };
  const elsewhere = mismatch(baseline, report.device);
  if (elsewhere) { out.unfinished.push({ case: 'runtime', text: elsewhere }); return out; }
  for (const [c, apps] of Object.entries(report.cases)) {
    const held = baseline.cases[c], exact = apps.exact;
    if (!exact) continue;
    if (!held?.exact) { out.unadmitted.push(c); continue; }
    const outcomes = Object.entries(apps).map(([app, r]) => ({ app, ...outcome(r) }));
    const wrong = outcomes.filter((o) => o.outcome === 'wrong'), unmeasured = outcomes.filter((o) => o.outcome === 'unmeasured');
    if (wrong.length) { for (const o of wrong) out.regressions.push({ case: c, text: `stopped qualifying in ${o.app}: ${o.problems.slice(0, 3).join('; ')}` }); continue; }
    if (unmeasured.length) { for (const o of unmeasured) out.unfinished.push({ case: c, text: `not measured in ${o.app}: ${o.problems.slice(0, 3).join('; ')}` }); continue; }
    const hint = held.fixture !== report.fixtures?.[c] ? ' (the fixture changed since this case was admitted)' : '';
    const base = held.exact;
    if (exact.rest && base.fields) {
      const offsets = exact.rest.offsets.join(',');
      if (!base.offsets.varies && offsets !== base.offsets.join(',')) {
        out.regressions.push({ case: c, text: `its offsets are ${offsets}, not ${base.offsets.join(',')}: the content's size changed${hint}` });
      } else {
        const now = exact.rest.measured.map((m) => fields(m.inventory));
        const paths = new Set([...Object.keys(base.fields), ...now.flatMap(Object.keys)]);
        for (const path of [...paths].sort()) {
          now.forEach((f, i) => {
            const want = base.fields[path]?.[i] ?? 0, got = f[path] ?? 0;
            if (typeof want !== 'object' && got !== want) out.regressions.push({ case: c, text: `at ${exact.rest.offsets[i]}: ${path} is ${got}, not ${want}${hint}` });
          });
        }
      }
    }
    if (exact.gesture && base.churn) {
      const row = churnRow(exact.gesture), beyond = beyondTravel(base.churn, row[0]);
      if (beyond) { out.unfinished.push({ case: c, text: beyond }); continue; }
      const elsewhere = held.host !== report.host ? ` (admitted on ${held.host})` : '';
      for (const off of offLine(base.churn, row)) out.excursions.push({ case: c, ...off, row, text: `${off.text}${hint}${elsewhere}` });
    }
  }
  return out;
}

/** Why a run on `device` cannot be held to `baseline`, or null where it can */
export function mismatch(baseline, device) {
  if (device?.runtimeBuild && device.runtimeBuild === baseline.device.runtimeBuild && device.type === baseline.device.type) return null;
  return `baselines are for ${name(baseline.device)}; this run is on ${name(device ?? {})}: admit them there`;
}

/** Why a fling that travelled `travel` cannot be held to `churn`'s lines, or null: a line holds only near the travel it
 * was fitted on, the ten flings' range of it widened by its width */
function beyondTravel(churn, travel) {
  const travels = churn.launches.map((row) => row[0]), lo = Math.min(...travels), hi = Math.max(...travels), w = hi - lo;
  return w && (travel < lo - w || travel > hi + w) ? `its fling travelled ${travel} pt, beyond the ${lo - w} to ${hi + w} pt its churn was admitted for` : null;
}

/** Each toleranced column of `row` off its line in `churn`: its column, its value, the side it left on, and why */
function offLine(churn, row) {
  const travels = churn.launches.map((r) => r[0]), out = [];
  for (const column of TOLERANCED) {
    const i = CHURN.indexOf(column), t = tolerance(travels, churn.launches.map((r) => r[i]));
    if (within(t, row[0], row[i])) continue;
    const side = ('exactly' in t ? row[i] > t.exactly : row[i] - (t.line[0] + t.line[1] * row[0]) > t.max) ? 'above' : 'below';
    out.push({ column, side, value: row[i], text: `${column} is ${row[i]} over ${row[0]} pt, ${said(t, row[0])}` });
  }
  return out;
}

/** A case's excursions (`first`, from `compare`) judged with its fling measured once more on the same build and
 * fixture (`second`, Exact's measure of the case holding only that fling, `{ gesture }`, or `{ error }`): a column off
 * its line on the same side again is a regression, and one that went back a lone excursion, reported with both flings'
 * rows, as is any column the second fling left that the first did not. A second fling whose content was wrong is a
 * regression; one that was not read, threw, or travelled beyond what the churn was admitted for leaves the case
 * unfinished. */
export function remeasured(churn, first, second) {
  const c = first[0].case, out = { regressions: [], reported: [], unfinished: [] };
  const done = outcome(second);
  if (done.outcome === 'wrong') { out.regressions.push({ case: c, text: `stopped qualifying when flung again after ${first.map((e) => e.column).join(', ')} left the line: ${done.problems.slice(0, 3).join('; ')}` }); return out; }
  if (done.outcome !== 'measured') { out.unfinished.push({ case: c, text: `its fling, measured again after ${first.map((e) => e.column).join(', ')} left the line, was not measured: ${done.problems.slice(0, 3).join('; ')}` }); return out; }
  const row = churnRow(second.gesture), beyond = beyondTravel(churn, row[0]);
  if (beyond) { out.unfinished.push({ case: c, text: `measured again after leaving its line, ${beyond}` }); return out; }
  const again = offLine(churn, row), rows = `(rows ${JSON.stringify(first[0].row)} and ${JSON.stringify(row)})`;
  for (const e of first) {
    const same = again.find((a) => a.column === e.column && a.side === e.side);
    if (same) out.regressions.push({ case: c, text: `${e.text}, and again ${same.value} over ${row[0]} pt ${rows}` });
    else out.reported.push({ case: c, text: `${e.text} once; flung again, ${e.column} was ${row[CHURN.indexOf(e.column)]} over ${row[0]} pt ${rows}` });
  }
  // What the second fling left that the first did not: reported, since a lone excursion fails nothing
  for (const a of again) if (!first.some((e) => e.column === a.column && e.side === a.side)) out.reported.push({ case: c, text: `flung again, ${a.text} ${rows}` });
  return out;
}

/** The check's lines, one a finding (README.md, "The check"): `REGRESSION` and `UNFINISHED` fail it, `REPORTED` does not */
export function checkLines({ regressions = [], unfinished = [], reported = [], unadmitted = [] }) {
  return [...regressions.map((f) => `REGRESSION ${f.case}: ${f.text}`), ...unfinished.map((f) => `UNFINISHED ${f.case}: ${f.text}`),
    ...reported.map((f) => `REPORTED ${f.case}: ${f.text}`), ...unadmitted.map((c) => `REPORTED ${c}: not admitted to the baseline`)];
}

const name = (d) => `${d.type?.split('.').pop()} on ${d.runtime?.split('.').pop()} (${d.runtimeBuild || 'no runtime build'})`;
const said = (t, travel) => ('exactly' in t ? `not ${t.exactly}`
  : `outside ${(t.line[0] + t.line[1] * travel + t.min).toFixed(1)} to ${(t.line[0] + t.line[1] * travel + t.max).toFixed(1)} at that travel`);

/** A fling's churn as a row in `CHURN`'s order */
export function churnRow({ travel, churn }) {
  return [travel, churn.sets, churn.sources, churn.bytes.surfaces, churn.bytes.imageEstimate, churn.unknown, churn.updates, churn.phaseCallbacks];
}

/** For each case both apps measured, Exact's headline values over UIKit's: summed over the five offsets at rest, and
 * its fling's churn; the difference where UIKit's is 0 */
export function ratios(report) {
  const out = {};
  for (const [c, { exact, uikit }] of Object.entries(report.cases)) {
    if (!qualified(exact) || !qualified(uikit)) continue;
    const sum = (r, key) => r.rest?.measured.reduce((n, m) => n + m.inventory[key], 0);
    const pairs = [['mounted', sum(exact, 'mounted'), sum(uikit, 'mounted')], ['layers', sum(exact, 'layers'), sum(uikit, 'layers')],
      ['bounds', sum(exact, 'bounds'), sum(uikit, 'bounds')], ['sets', exact.gesture?.churn.sets, uikit.gesture?.churn.sets],
      ['sources', exact.gesture?.churn.sources, uikit.gesture?.churn.sources]];
    out[c] = Object.fromEntries(pairs.filter(([, a, b]) => a != null && b != null).map(([key, a, b]) => [key, b ? Number((a / b).toFixed(3)) : { difference: a - b }]));
  }
  return out;
}

/** The baseline once `admittedCases` join `existing` (or none), admitted on `device`: the cases it held, unless the
 * runtime build moved, with the new ones in their place. A new runtime build drops every case, so it is refused unless
 * every case `existing` holds is among those admitted. */
export function merged(existing, device, admittedCases) {
  const same = existing?.device.runtimeBuild === device.runtimeBuild && existing?.device.type === device.type;
  const left = existing && !same ? Object.keys(existing.cases).filter((c) => !(c in admittedCases)) : [];
  if (left.length) throw new Error(`the baseline is for ${name(existing.device)} and this admission ran on ${name(device)}; admit every case it holds to move it (${left.join(', ')} were not admitted)`);
  const cases = { ...(same ? existing.cases : {}), ...admittedCases };
  return { device, cases: Object.fromEntries(Object.entries(cases).sort(([a], [b]) => a.localeCompare(b))) };
}

/** The baseline as committed: one field to a line, its five offsets across, so a moved field is a one-line diff */
export function serialize(baseline) {
  const scalar = (v) => v === null || typeof v !== 'object' || 'varies' in v;
  const flat = (v) => scalar(v) || (Array.isArray(v) && v.every(scalar));
  const write = (v, indent) => {
    if (flat(v)) return JSON.stringify(v);
    const pad = ' '.repeat(indent + 1);
    if (Array.isArray(v)) return `[\n${v.map((x) => pad + write(x, indent + 1)).join(',\n')}\n${' '.repeat(indent)}]`;
    return `{\n${Object.entries(v).map(([k, x]) => `${pad}${JSON.stringify(k)}: ${write(x, indent + 1)}`).join(',\n')}\n${' '.repeat(indent)}}`;
  };
  return `${write(baseline, 0)}\n`;
}
