// Authored tests (LLP 1017 P7), the driver's half: `contract test <file>`
// turns a file's `test` blocks into steps, and this drives them through the
// session the operations use (`agent.mjs`'s `open`). `agent.mjs` re-exports it.
import { spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, resolve } from 'node:path';
import { ROOT, contractTool } from './tools.mjs';
import { packageClock, preferExtension, preferGroups } from './agent-prefer.mjs';
import { open } from './agent.mjs';
import { evaluateDragCheckpoints, planDragStep } from './agent-drag-during.mjs';
import { dragExpectation } from './agent-drag-out.mjs';
import { equalJson } from '../host/web-js/declared-values.js';
import { compareBox, samplePoints } from './agent-compare.mjs';
import { perfDelta, readBox } from './agent-inspect.mjs';
import { compareWithFreshBuild } from './agent-rebuild.mjs';
import { backendClock, backendClockNote, backendHead } from './agent-backend-clock.mjs';
import { driveStore, faultSpecOf, launchFacts, unsupportedPlatformView } from './agent-launch.mjs';
import { NO_FAILURES, failureMark, unarranged, churnLines, leadingFaultStep, runFaultStep } from './agent-launch-facts.mjs';
export { NO_FAILURES, failureMark, unarranged, churnLines } from './agent-launch-facts.mjs';
import { macAppGroup, macSandboxed } from './agent-build.mjs';
import { resolveApp, webDist as defaultWebDist } from './app.mjs';
import { moduleDirectory, moduleRoster } from './launch-modules.mjs';
import { requestServer } from './app-server.mjs';
import { cleanRemoteStore, collectAppSecretGrants, validateSecretSteps } from './agent-secrets.mjs';
import {
  backendFetchPrefixes,
  backendOriginSource,
  backendPreflight,
  faultRequest,
  fetchOrigins,
  loopbackOrigins,
  nativeFetchOrigins,
  prefixMatchesGrants,
  resolveFaultPrefix,
} from './agent-origins.mjs';
export {
  backendFetchPrefixes,
  backendOriginSource,
  backendPreflight,
  faultRequest,
  fetchOrigins,
  loopbackOrigins,
  nativeFetchOrigins,
  resolveFaultPrefix,
} from './agent-origins.mjs';

/** The text `expect text` reads (kanban F19, shop F15): the node's own `text`, which is what it draws, else a checkbox's
 * `checked` as `true` or `false`, else a control's value (a select's options are its choices, not its text; LLP 1087
 * wizard trials), else its descendants' in order — the web's `textContent`, a button's label — else a field's value.
 * A descendant with a `text` speaks for what it holds: the kernel's hosts draw no run of a text that has a value, and
 * the web's tree gives such a text its runs' words too (agent.js). A `text` that draws nothing reads as "".
 * `nodes` is a `tree` reply's, in preorder. */
export function textOf(nodes, node, live = false) {
  if (node.props.text != null) return node.props.text;
  // A checkbox or switch (only those take `checked`): `true` or `false`.
  if (node.type === 'Control' && node.props.checked != null) return String(node.props.checked);
  if (node.type === 'Control' && node.props.value != null) return node.props.value;
  const runs = runsOf(nodes, node, live);
  return runs.length ? runs.join('') : node.props.value ?? (/^(Text|SvgText|SvgTSpan)$/.test(node.type) ? '' : undefined);
}
// The descendants' texts `textOf` joins. `live`: only what an active screen shows (a covered descendant's text is not
// this node's name).
function runsOf(nodes, node, live = false) {
  const runs = [];
  for (let i = nodes.indexOf(node) + 1, under = Infinity; i < nodes.length && nodes[i].depth > node.depth; i++) {
    if (nodes[i].depth > under) continue;
    under = Infinity;
    if (nodes[i].props.text == null || live && nodes[i].inactive) continue;
    runs.push(nodes[i].props.text);
    under = nodes[i].depth;
  }
  return runs;
}

/** For a target no view carries: the tab panels never opened, whose contents do not exist until their tab is first
 * selected (LLP 1075.003 §3.7), each with the step that selects it. Nothing is opened for the drive. */
export function unopenedHint(nodes) {
  const panels = nodes.filter((n) => n.unopened);
  if (!panels.length) return '';
  const named = panels.map((p) => {
    const tab = nodes.find((n) => n.props.accessibilityRole === 'tab' && p.props.id != null && n.props.accessibilityControls === p.props.id);
    return `${p.props.testId ?? p.props.id ?? `#${p.id}`}${tab ? ` (\`tap ${tab.props.testId ?? tab.id}\`)` : ''}`;
  });
  return `; not yet opened: ${named.join(', ')}, a tab whose views exist once it is first selected`;
}

/** The node a test's target names in a tree: a covered screen's copy only when no active one carries it (shop F16). */
const targetNode = (nodes, target) => { const matches = nodes.filter((n) => n.props.testId === target); return matches.find((m) => !m.inactive) ?? matches[0]; };

/** `expect text <target> == <value>` over a `tree` reply's nodes: null when it holds, else `{ message }` — with
 * `unshown` when the tree's text is right but the shipped app does not show the node: a header node the iOS
 * navigation bar leaves out, which the agent's own chrome still paints (LLP 1116 D2). No clock can change that. */
export function textExpectation(nodes, target, value) {
  const n = targetNode(nodes, target), got = n ? textOf(nodes, n) : undefined;
  const runs = n && n.props.text == null && got !== n.props.value ? runsOf(nodes, n) : [];
  const parts = runs.length > 1 ? ` (joined from its descendants: ${runs.map((r) => JSON.stringify(r)).join(' + ')}; to assert one, give that text its own testId)` : '';
  if (got !== value) return { message: `text of "${target}" is ${n ? JSON.stringify(got) : `absent (no view carries that testId${unopenedHint(nodes)})`}, expected ${JSON.stringify(value)}${parts}` };
  return n.unshown ? { message: `text of "${target}" is ${JSON.stringify(got)}, but ${n.unshown}`, unshown: true } : null;
}

/** `expect tree <present|missing> <target>`, as `textExpectation`: a node present in the tree that the shipped app does not show is not present. */
export function treeExpectation(nodes, target, present) {
  const n = targetNode(nodes, target);
  if (!!n !== present) return { message: `expected testId "${target}" ${present ? 'present' : 'absent'}, it was ${n ? 'present' : `absent${unopenedHint(nodes)}`}` };
  return present && n.unshown ? { message: `testId "${target}" is in the tree, but ${n.unshown}`, unshown: true } : null;
}

/** Whether a tree node is a disabled control: every host's tree reports the prop as `true`. `aria-disabled`
 * (`accessibilityDisabled`) reads as disabled for an expectation, but its press still dispatches, so only
 * a truly disabled control has its press refused (`refuseDisabled`). */
const propTrue = (n, key) => n?.props?.[key] === true || n?.props?.[key] === 'true';
const isDisabled = (n) => propTrue(n, 'disabled');
const readsDisabled = (n) => isDisabled(n) || propTrue(n, 'accessibilityDisabled');

/** `expect disabled|enabled <target>` (LLP 1116.010 D3): null when the control the target names is as asked, else `{ message }`. */
export function disabledExpectation(nodes, target, disabled) {
  const n = targetNode(nodes, target), word = disabled ? 'disabled' : 'enabled';
  if (!n) return { message: `expected "${target}" ${word}, no view carries that testId` };
  return readsDisabled(n) === disabled ? null : { message: `expected "${target}" ${word}, it was ${disabled ? 'enabled' : 'disabled'}` };
}

/** `expect focused <target>`: null when a node the target names holds the focus, which every host's tree marks
 * (`focused`), else `{ message }` naming what holds it. */
export function focusedExpectation(nodes, target) {
  if (nodes.some((n) => n.props.testId === target && n.focused)) return null;
  const holder = nodes.find((n) => n.focused);
  const was = !targetNode(nodes, target) ? 'no view carries that testId' : !holder ? 'nothing has the focus' : `${holder.props.testId != null ? JSON.stringify(holder.props.testId) : `${holder.type}#${holder.id}`} has it`;
  return { message: `expected "${target}" focused, ${was}` };
}

/** Read presented boxes in viewport points. Both sides of a comparison use the same tree snapshot. */
export async function layoutExpectation(s, nodes, st) {
  const round = v => Math.round(v * 100) / 100;
  async function measure({ target, dimension }) {
    const n = targetNode(nodes, target), said = `${dimension} of "${target}"`;
    if (!n) return { message: `${said} is absent (no view carries that testId${unopenedHint(nodes)})` };
    if (n.unshown) return { message: `testId "${target}" is in the tree, but ${n.unshown}`, unshown: true };
    const space = (await s.layout(n.id)).node?.space;
    let box;
    try { box = readBox(space?.viewport, n.id); } catch (e) { return { message: `${said} is unknown: ${e.message}` }; }
    if (!box) return { message: `${said} is unknown: ${space?.unavailable ?? 'the host reports no box for it'}` };
    const { x, y, w, h } = box;
    if (dimension === 'baseline' && !Number.isFinite(space.baseline))
      return { message: `${said} is unknown: the host reports no text baseline for it` };
    const values = { baseline: space.baseline, width: w, height: h, x, left: x, y, top: y, right: x + w, bottom: y + h, centerX: x + w / 2, centerY: y + h / 2 };
    return { value: round(values[dimension]), said, size: `${round(w)}×${round(h)}` };
  }
  const lhs = await measure(st);
  if (lhs.message) return lhs;
  const rhs = typeof st.value === 'number' ? { value: st.value } : await measure(st.value);
  if (rhs.message) return rhs;
  const delta = lhs.value - rhs.value;
  const tolerance = st.tolerance ? st.tolerance + Number.EPSILON * Math.max(1, Math.abs(lhs.value), Math.abs(rhs.value)) : 0;
  const holds = { equal: Math.abs(delta) <= tolerance, 'at-least': delta >= -tolerance, 'at-most': delta <= tolerance };
  if (holds[st.comparison]) return null;
  const sign = { equal: '', 'at-least': '>= ', 'at-most': '<= ' }[st.comparison];
  const expected = rhs.said ? `${rhs.said} (${rhs.value})` : rhs.value;
  const within = st.tolerance === undefined ? '' : ` within ${st.tolerance} pt`;
  return { message: `${lhs.said} is ${lhs.value}, expected ${sign}${expected}${within} (its box is ${lhs.size})` };
}

async function paintExpectation(s, st, file) {
  const nodes = (await s.tree()).nodes, node = targetNode(nodes, st.target);
  if (!node) return `no view carries testId "${st.target}"${unopenedHint(nodes)}`;
  if (node.unshown) return `testId "${st.target}" is in the tree, but ${node.unshown}`;
  const space = (await s.layout(node.id)).node?.space;
  let box;
  try { box = readBox(space?.viewport, node.id); } catch (e) { return e.message; }
  if (!box) return space?.unavailable ?? `the host reports no viewport box for "${st.target}"`;
  if (st.op === 'expect-screenshot') return compareBox(s, box, resolve(dirname(file), st.reference));
  if (!(st.x >= 0 && st.x < box.w && st.y >= 0 && st.y < box.h))
    return `sample (${st.x}, ${st.y}) is outside "${st.target}" (${box.w}×${box.h})`;
  const sampled = await samplePoints(s, [[box.x + st.x, box.y + st.y]], true);
  if (sampled.error) return sampled.error;
  const rgba = sampled.values?.[0];
  if (!['extended-linear-srgb', 'srgb'].includes(sampled.space) || rgba?.length !== 4 || !rgba.every(Number.isFinite))
    return `the host returned no sRGB pixel for "${st.target}"`;
  const bytes = rgba.map((v, i) => {
    if (i < 3 && sampled.space === 'extended-linear-srgb') v = v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055;
    return Math.round(Math.max(0, Math.min(1, v)) * 255);
  });
  const expected = st.color.slice(1).match(/../g).map(c => parseInt(c, 16));
  if (expected.length === 3) expected.push(255);
  if (bytes.every((v, i) => Math.abs(v - expected[i]) <= st.tolerance)) return null;
  const actual = '#' + bytes.map(b => b.toString(16).padStart(2, '0')).join('');
  return `"${st.target}" at (${st.x}, ${st.y}) is ${actual}, expected ${st.color} within ${st.tolerance} per channel`;
}

/** Touch mode for an iOS authored test: drags, swipes, and apps with Apple native views open XCTest (`drag`) before launch so native-view taps route through real touches without switching presentation mode (#2722). */
export function iosTestTouch(host, touch, steps, selected) {
  if (touch !== 'agent') return touch;
  if (!['ios', 'host-ios'].includes(host)) return 'agent';
  const dragged = (list) => list.some((st) => st.op === 'drag' || (st.op === 'tap' && st.form === 'swipe') || (st.steps && dragged(st.steps)));
  const nativeViews = Boolean(selected?.dir && existsSync(moduleDirectory(selected.dir, 'ios')))
    || moduleRoster(selected?.manifest?.modules).tagsFor('ios').length > 0
    || Boolean(selected?.manifest?.hatches?.ios?.length);
  return dragged(steps) || nativeViews ? 'drag' : 'agent';
}

/** A press on a disabled control does nothing, and each host said so its own way (the web's silently, a native one in the words of the view
 * that took the touch), so a step that presses one fails the same on every host (LLP 1116.010 D3): the test of a refusal is `expect disabled`.
 * Context requests ignore disabled on containers and links, as HTML does; other non-press forms below bypass this guard. */
export async function refuseDisabled(s, node, target, opts = {}) {
  if (node.entity !== undefined || ['hover', 'wheel', 'pinch', 'drag', 'drop', 'into', 'history', 'mediaSession', 'gesture'].some((k) => opts[k] !== undefined && opts[k] !== false)) return;
  const read = await s.op({ op: 'tree', target: node.id, shallow: true }).catch(() => null);
  const current = read?.nodes?.find((n) => n.id === node.id);
  const control = ['Pressable', 'TextInput', 'Control'].includes(current?.type) && !(current.type === 'Pressable' && typeof current.props?.href === 'string' && current.props.href.length > 0);
  if (opts.contextmenu === true && current?.type && !control) return;
  if (isDisabled(current)) throw new Error(`${target} is disabled: a press does nothing (\`expect disabled ${JSON.stringify(String(target))}\` asserts it)`);
}

// What a person activates, most direct first: a control, or a view a press or an edit acts on (2); one taking a gesture
// or focus (1); none (0) — a `scroll` or `pointermove` handler only watches.
const PRESSES = new Set(['press', 'change', 'input', 'submit', 'select', 'dblclick']);
const GESTURES = new Set(['contextmenu', 'focus', 'swiperight', 'swipeleft', 'pan', 'drop']);
const tier = (n) => n.type === 'Control' || n.type === 'TextInput' || (n.handlers ?? []).some((h) => PRESSES.has(h)) ? 2 : (n.handlers ?? []).some((h) => GESTURES.has(h)) ? 1 : 0;
const interactive = (n) => tier(n) > 0;
const name = (n) => n.props.testId ?? (n.props.accessibilityLabel ? `"${n.props.accessibilityLabel}"` : null);

/** A target no testId carries, by the name a person reads (`nodes` a whole `tree` reply's, in preorder): the node whose
 * accessibilityLabel is exactly `target`, else whose text (`textOf`) is: on the active screens first (their text without a
 * covered descendant's), then anywhere. The most directly interactive win; of nested ones the outermost interactive,
 * or the innermost otherwise. More than one left
 * refuses, naming them; none returns null. */
export function nodeNamed(nodes, target) {
  let ends = null; // each node's preorder index and the end of its subtree, computed once and only on a match
  const spans = () => {
    ends = new Map();
    const open = [];
    nodes.forEach((n, i) => {
      while (open.length && open.at(-1).n.depth >= n.depth) { const o = open.pop(); ends.set(o.n, [o.i, i]); }
      open.push({ n, i });
    });
    for (const o of open) ends.set(o.n, [o.i, nodes.length]);
  };
  const passes = [true, false].flatMap((live) => [(n) => n.props.accessibilityLabel, (n) => textOf(nodes, n, live)].map((read) => [live, read]));
  // A node under a closed popover or a hidden box is drawn nowhere, so the live passes leave it out
  let byId = null;
  const unshown = (n) => {
    byId ??= new Map(nodes.map((m) => [m.id, m]));
    for (let m = n; m; m = byId.get(m.parent)) if (m.hidden || m.open === false) return true;
    return false;
  };
  for (const [live, read] of passes) {
    let found = nodes.filter((n) => { if (live && (n.inactive || unshown(n))) return false; const v = read(n); return v != null && String(v).trim() === target; });
    if (!found.length) continue;
    const top = found.reduce((t, n) => Math.max(t, tier(n)), 0);
    found = found.filter((n) => tier(n) === top);
    if (found.length > 1) {
      if (!ends) spans();
      const kept = [];
      for (const n of found) { // preorder: an ancestor comes before what it holds
        const inside = (m) => { const [i, end] = ends.get(m), [j] = ends.get(n); return j > i && j < end; };
        if (interactive(n)) { if (!kept.length || !inside(kept.at(-1))) kept.push(n); } // kept subtrees are disjoint
        else { while (kept.length && inside(kept.at(-1))) kept.pop(); kept.push(n); }
      }
      found = kept;
    }
    if (found.length === 1) return found[0];
    throw new Error(`${JSON.stringify(target)} names ${found.length} views: ${found.slice(0, 8).map((n) => `${n.id}${n.props.testId ? ` (${n.props.testId})` : ''} ${n.type}`).join(', ')}${found.length > 8 ? ', …' : ''}; target one by its view id`);
  }
  return null;
}

/** A few targets an agent can name instead of a point: interactive views' testIds and labels, else their text. */
export function targetsIn(nodes, limit = 12) {
  const named = [...new Set(nodes.filter((n) => interactive(n) && !n.inactive).map((n) => {
    const text = textOf(nodes, n);
    return name(n) ?? (text != null && String(text).trim() ? JSON.stringify(String(text).trim()) : null);
  }).filter(Boolean))];
  return named.length ? `; targets here: ${named.slice(0, limit).join(', ')}${named.length > limit ? ', …' : ''}` : '';
}

/** The host as a test's `on` names it (LLP 1146 D7): `mac` is macOS's other name, and the sample host's
 * sessions are the Mac's and the iPhone's. */
export const testScope = (host) => ({ mac: 'macos', host: 'macos', 'host-ios': 'ios' })[host] ?? host;

/** What an authored `pick` that found no picker held says to do first. A tap on the file input holds one on the
 * web, and on Linux only when the input has an id; macOS and iOS hold one for `showPicker(id)` alone. */
export const pickHint = (host) => host === 'web'
  ? '; first tap the visible file input or a button whose action calls showPicker("<input id>")'
  : '; first tap a button whose action calls showPicker("<input id>"); the file input needs id as well as testId';

/** Where a native host keeps a drive's scratch stores (host/apple and host/painted `app_dirs`), or null where the
 * driver has no path to them: an iOS simulator's or phone's are in the device's containers (`cleanRemoteStore` removes
 * a simulator's). A sandboxed Mac build's (`sandboxed`: `mac --sandbox`, LLP 1030.005 D4) are in its container, whose
 * HOME it takes. A Mac build with an App Group (`group`: `macAppGroup`) keeps them in the group's container, which
 * [macOS puts](https://developer.apple.com/documentation/foundation/filemanager/containerurl(forsecurityapplicationgroupidentifier:))
 * in `~/Library/Group Containers`. */
export function storeBase(appId, host, env = process.env, home = homedir(), sandboxed = false, group = null) {
  if (host === 'macos' || host === 'mac') return resolve(home, ...(group ? ['Library/Group Containers', group] : sandboxed ? ['Library/Containers', appId, 'Data'] : []), 'Library/Caches/exact', appId, 'agent');
  if (host === 'linux') return resolve(env.XDG_CACHE_HOME?.startsWith('/') ? env.XDG_CACHE_HOME : resolve(home, '.cache'), 'exact', appId, 'agent');
  if (host === 'windows') return env.LOCALAPPDATA ? resolve(env.LOCALAPPDATA, 'exact', appId, 'agent') : null;
  return null;
}
export function rosterRefusalNote(reset, schema, refusals) {
  if (!reset || reset.seed != null || !refusals?.size || !/^[ \t]+insert[ \t]*<-[ \t]*deny[ \t]*(?:--[^\n]*)?\r?$/m.test(schema)) return null;
  const authorization = /\b(?:E_RULE|E_AUTH|E_PERMISSION|E_FORBIDDEN|FORBIDDEN|DENIED|NOT_(?:OWNER|ADMIN|MANAGER|MEMBER|STAFF|AUTHORIZED|ALLOWED))\b/;
  if (![...refusals.values()].every(why => authorization.test(why))) return null;
  return `possible cause: every privileged operation refused after \`fresh\`: seed roster tables. Authorization refusals: ${[...refusals.values()].map(why => authorization.exec(why)[0]).join(', ')}. Bare \`fresh\` removed the insert <- deny rows; use \`fresh "seed.json"\` with [{"table":"…","row":{…}}], resolved from the test file’s directory.`;
}
// @ref LLP 1086 D13 — `fresh` (the author's ruling of 2026-10-12, via the sb4 app farm): a test file's per-test reset.
/** Before a test opens, each snapback4 dev server the app fetches is emptied through its development door, `POST
 * /dev/reset` (dev only: the app's tables and derived data emptied; a body of `[{table, row}]` seeds it after; it answers
 * `{reset: true, seeded, generation}`). An origin that is no snapback4 dev server (no `/dev/status` with a `storeId`) is
 * left alone. Nothing to reset, an origin that does not answer, or a server older than the door (404) refuses the test
 * with what to do. Returns a line for each server reset. */
export async function resetBackends(origins, rows = null, ms = 10000, app = null) {
  const said = [];
  for (const origin of origins) {
    let status;
    let closed = false;
    try {
      const r = await fetch(`${origin}/dev/status`, { signal: AbortSignal.timeout(ms) }), body = await r.json().catch(() => null);
      status = r.ok ? body : null;
      closed = r.status === 403 && /development doors are closed/.test(body?.denied?.message ?? '');
    }
    catch (e) { throw new Error(`fresh: nothing answered at ${origin}${app ? ` (source: ${backendOriginSource(app,origin)})` : ''} (${e.cause?.code ?? e.message}): start \`snapback4 dev --port ${new URL(origin).port || 80}\` there first`); }
    // Since 0.4.33 a password-only app's `dev` keeps /dev/* closed unless started with --unsafe-dev-doors.
    if (closed) throw new Error(`fresh: the snapback4 dev server at ${origin} keeps its development doors closed (a password-only app's \`dev\` does unless asked): restart it with \`snapback4 dev --unsafe-dev-doors --port ${new URL(origin).port || 80}\` (\`bun exact.mjs backend dev --unsafe-dev-doors\`)`);
    if (typeof status?.storeId !== 'string') continue;
    const r = await fetch(`${origin}/dev/reset`, { method: 'POST', signal: AbortSignal.timeout(ms), ...(rows ? { headers: { 'content-type': 'application/json' }, body: JSON.stringify(rows) } : {}) });
    const text = await r.text();
    if (r.status === 404) throw new Error(`fresh: the snapback4 dev server at ${origin} has no reset door (POST /dev/reset answered 404: ${text.slice(0, 160)}); it is older than the snapback4 that adds it. Install snapback4@0.4.23 in the backend's directory`);
    let reply = null; try { reply = JSON.parse(text); } catch { /* said below */ }
    if (!r.ok || reply?.reset !== true) throw new Error(`fresh: POST ${origin}/dev/reset answered ${r.status}: ${text.slice(0, 300)}`);
    said.push(`${origin} reset to generation ${reply.generation}${rows ? `, ${reply.seeded} row${reply.seeded === 1 ? '' : 's'} seeded` : ''}`);
  }
  if (!said.length) throw new Error(`fresh: no snapback4 dev server at ${origins.length ? origins.join(', ') : 'any loopback origin the app fetches (its web build\'s net.fetch grants: none)'}; \`fresh\` empties one before each test`);
  return said;
}
/** A `fresh` line's seed file, a path from the test file: a JSON list of `{table, row}`. */
export function freshRows(file, seed) {
  if (seed == null) return null;
  const path = resolve(dirname(resolve(file)), seed);
  let rows; try { rows = JSON.parse(readFileSync(path, 'utf8')); } catch (e) { throw new Error(`fresh ${JSON.stringify(seed)}: ${path}: ${e.code === 'ENOENT' ? 'no such file' : e.message}`); }
  if (!Array.isArray(rows) || rows.some((r) => typeof r?.table !== 'string' || r.row === null || Array.isArray(r.row) || typeof r.row !== 'object')) throw new Error(`fresh ${JSON.stringify(seed)}: ${path} is not a list of {"table": "…", "row": {…}}`);
  return rows;
}
/** The note a failed test gets when the backend held commits as it began: from before the run, from earlier tests. */
export function sharedBackendNote(origin, before, earlier) {
  const n = (k) => `${k} commit${k === 1 ? '' : 's'}`;
  const from = [before ? `${n(before)} from before this run (a seed, or an earlier run on this server)` : '', earlier ? `${n(earlier)} from earlier tests in this run` : ''].filter(Boolean).join(' and ');
  return `the backend at ${origin} held ${from} when this test began: every test and every run on that server sees those rows, so a count, a position or a "taken" refusal can be theirs. Give each test its own rows (a code or name only it uses, asserted newest first or through its own reply), or each test file its own empty server (snapback4/README.md, "Tests share the server")`;
}
const alive = pid => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } };
/** The stores of authored-test runs that are gone (`<storage>.r<pid>-<tag>.t<n>`, the pid no longer running):
 * a run killed before it removed its own. A live run's are left alone, so concurrent runs never share or
 * empty one another's. */
export function sweepTestStores(base, storage) {
  if (!base) return;
  let names = []; try { names = readdirSync(base); } catch { return; }
  const ours = new RegExp(`^${storage.replace(/[.]/g, '\\.')}\\.r(\\d+)-[0-9a-z]+\\.t\\d+$`);
  for (const name of names) { const m = name.match(ours); if (m && !alive(Number(m[1]))) rmSync(resolve(base, name), { recursive: true, force: true }); }
}

/** Each mutation whose reply was refused, and why, from the journal line both runners write when they let its request
 * go (`request N (name) failed and is no longer pending: <it ends unsent | it is not retried>: <why>`). A mutation has no
 * `state.failed`: its slot keeps what it had and its `then` never runs, so this is the only place the reason is said
 * (sb4 farm wave 6, E3: an answer's undeclared field voided a reply, 25 minutes with nothing naming the field). */
export function refusedReplies(lines, { resources = false } = {}) {
  const refused = new Map();
  const outcome = resources ? 'it ends unsent|it is not retried|it keeps its last value' : 'it ends unsent|it is not retried';
  const requestRe = new RegExp(`request \\d+ \\(([^)]+)\\) failed and is no longer pending: (?:${outcome}): (.*)$`);
  for (const l of Array.isArray(lines) ? lines : []) {
    const text = typeof l === 'string' ? l : JSON.stringify(l);
    const m = text.match(requestRe) ?? text.match(/send ([^ ]+) failed: (.*); it ends unsent$/);
    if (m) refused.set(m[1], m[2]);
  }
  return refused;
}
/** Assert a mutation's or resource's observed refusal, preserving only its matching journal lines for verify. */
export function refusalExpectation(logs, target) {
  const lines=Array.isArray(logs?.lines) ? logs.lines : [];
  for (let i=lines.length-1;i>=0;i--) {
    const why=refusedReplies([lines[i]], { resources: true }).get(target);
    if (why==null) continue;
    const expected=[String(lines[i])];
    // A failed reply's transaction line precedes the request's terminal failure.
    for (let j=/\brequest \d+ \(/.test(String(lines[i])) ? i-1 : -1;j>=0;j--) {
      const line=String(lines[j]).replace(/^t=\d+(?:\.\d+)?\s+/, '');
      if (/^request \d+ /.test(line)) break;
      if (line.startsWith(`refused reply ${target};`) && line.endsWith(`: ${why}`)) { expected.push(String(lines[j])); break; }
    }
    return { expected };
  }
  return { message: `expected ${JSON.stringify(target)} to refuse, but no refused reply was observed; clock data or clock settle lands a request` };
}

/** An `expect perf` line against the last `perf` block's counts (LLP 1146 D3); null when it holds, else what was
 * counted. `query` reads a resource's asks; `built` the views created and virtual rows constructed, and `evaluated`
 * the bindings evaluated, at a component's plan sites (the development source map's names), else under the view
 * with that `testId`. A component the map declares that did no work counts 0. A read past `perf`'s bounds lists
 * some sites only, so a count of sites over it is refused; a resource's asks are whole whatever the page's size. */
export function perfExpectation(measured, st, resources = []) {
  if (!measured) return 'no `perf` block has run before this line';
  const said = `${st.subject} ${st.subject === 'query' ? st.target : JSON.stringify(st.target)}`;
  let got, by = [];
  if (st.subject === 'query') {
    if (!measured.whole.resources) return `this host counts no resource asks, so \`expect perf ${said}\` cannot be read`;
    if (resources.length && !resources.includes(st.target)) return `no resource is named ${st.target} (${resources.join(', ')})`;
    got = measured.whole.resources.reduce((n, r) => n + (r.name === st.target ? r.asked : 0), 0);
  } else {
    const count = st.subject === 'built' ? (x) => (x.created ?? 0) + (x.rowConstructed ?? 0) : (x) => x.evaluated ?? 0;
    let read = measured.whole, sites = read.sites.filter((x) => x.source?.component === st.target);
    if (!sites.length && !measured.components?.has(st.target)) { read = measured.under.get(st.target); sites = read?.sites; }
    if (!sites) return `"${st.target}" names no component in the development source map and no view on screen when the \`perf\` block at line ${measured.line} began`;
    if (read.truncated) return `\`expect perf ${said}\` cannot be counted: the \`perf\` block at line ${measured.line} read ${read === measured.whole ? 'the whole page' : 'that view'} past a \`perf\` read's bounds (500 sites, 20000 views; ${read.walked} walked), which leaves sites out; name the \`testId\` of a view that holds fewer`;
    got = sites.reduce((n, x) => n + count(x), 0);
    by = sites.filter((x) => count(x) > 0).sort((a, b) => count(b) - count(a)).slice(0, 3)
      .map((x) => `${x.source?.status === 'compatible' ? `${x.source.file.split('/').pop()}:${x.source.line}` : `site ${x.site}`} ${count(x)}`);
  }
  const holds = st.compare === '<=' ? got <= st.value : got === st.value;
  return holds ? null : `${said} counted ${got} in the \`perf\` block at line ${measured.line}, expected ${st.compare} ${st.value}${by.length ? ` (${by.join(', ')})` : ''}`;
}

/** The first sound a journal says the runner dropped as undeclared (`sound dropped: …`, a sequence's `… step N dropped: …`; LLP 1096 D5), as quoted there. */
export function undeclaredSound(lines) {
  for (const l of Array.isArray(lines) ? lines : []) {
    const m = typeof l === 'string' && l.match(/ dropped: ("(?:[^"\\]|\\.)*") is not a declared sound/);
    if (m) return m[1];
  }
  return null;
}
// The euxy port played its kit samples from built paths that no `sound` declared: silent, said only in `logs`.
const soundNote = (src) => `the app played ${src}, which no \`sound\` line declares, so the runner dropped it and nothing sounded (\`logs\` names each drop); declare every file a played path can name at the top level: \`sound ${src}\``;
const replyNote = (name, why) => `mutation ${name}'s reply was refused: ${why}; its slot keeps what it had and its \`then\` does not run`;
/** The notes a CLI drive writes on stderr beside its replies, each once (LLP 1102 §3.17; app farm round 1, where a
 * shape refusal lived only in `logs` and an early `tree` showed an empty list): a drive with no scratch store whose
 * source was refused storage; a resource that failed, and why; a sound dropped as undeclared; a read taken while the
 * app's data is in flight. Call it after each op with the op's name, and with `end` when the drive ends. The web
 * reads after each input; a native carrier, whose reads could be slow, at the end; both at a read before the clock
 * first moved. Advice only: bounded, and never fails a drive. */
/** The journal line every host writes at a drive's first refused read or write of app storage, when the drive names no store. */
export const STORAGE_REFUSED = /storage refused \(agent\)/;
export const STORAGE_NOTE = 'this drive names no --storage, so the app\'s storage was refused: a data source that reads its files finds none and keeps nothing, so a screen may show an empty store, not the app\'s data; pass --storage <name> (docs/agent-pitfalls.md)';
/** The held device requests a person would see as a system sheet, by capability; and those iOS presents for real
 *  beside the hold under `--touch platform` (Share.swift, DocumentPickers.swift). */
const HELD_SHEETS = { share: 'share sheet', pick: 'photo or file picker', 'open-file': 'document picker', 'open-directory': 'document picker', 'save-file': 'document picker', export: 'export sheet', auth: 'sign-in sheet' };
const SHOWN_SHEETS = ['share', 'open-file', 'open-directory', 'save-file'];
/** The popover the tap of node `id` left open that UIKit would present as its pull-down (a UIMenu) and the agent
 *  paints in the page, by its `id`, from the `tree` after the tap; else null. As MenusIOS.swift `sync` decides: an
 *  invoker at or above `id` opens it by `popovertarget` or `commandfor`; it is no dialog or alert; a native button's
 *  (`type: button` control) only when it is `role="menu"`. Open is the host's (`decorateTree`). */
export function paintedMenu(nodes, id) {
  const by = new Map((nodes ?? []).map((n) => [n.id, n]));
  let invoker = by.get(id);
  while (invoker && invoker.props?.popovertarget == null && invoker.props?.commandfor == null) invoker = by.get(invoker.parent);
  const name = invoker?.props?.popovertarget ?? invoker?.props?.commandfor;
  if (name == null || invoker.props.popovertargetaction === 'hide' || /^(hide-popover|close|request-close)$/i.test(invoker.props.command ?? '')) return null;
  const pop = (nodes ?? []).find((n) => n.props?.id === name && n.props?.popover != null);
  if (!pop || pop.open !== true || pop.props.semanticTag === 'dialog' || pop.props.accessibilityRole === 'alertdialog') return null;
  const native = invoker.type === 'Control' && invoker.props.type === 'button';
  return native && pop.props.accessibilityRole !== 'menu' ? null : name;
}
// Native and web canvas journals advance their own cursors on every wire read.
// Advice owns no journal entries: keep its batches until the caller asks for logs.
const peekedWorldLogs = new WeakMap();
export function resetLogs(s) {
  peekedWorldLogs.delete(s);
  s.logCursor = 0; s.hostLogCursor = 0;
}
export async function peekLogs(s, since) {
  let sessions = peekedWorldLogs.get(s);
  if (!sessions) peekedWorldLogs.set(s, sessions = new Map());
  const session = s.session, reply = await s.op({ op: 'logs', since });
  // A probe started before a reload belongs to the old page, even if it replies later.
  if (reply.world?.length && peekedWorldLogs.get(s) === sessions)
    sessions.set(session, [...(sessions.get(session) ?? []), ...reply.world]);
  return reply;
}
export function takeWorldLogs(s, world) {
  const sessions = peekedWorldLogs.get(s), previous = sessions?.get(s.session) ?? [];
  if (!previous.length) return world;
  // Equal cursor boundaries can belong to different canvas lifetimes. Keep each read's metadata.
  const batches = [...previous, ...(world ?? [])];
  // Consume only after collecting all rows succeeds, so a failed read can be retried.
  sessions?.delete(s.session);
  return batches;
}
export function driveNotes(s, { host, storage, origins = [] }) {
  const INPUTS = ['tap', 'type', 'clock'], READS = ['tree', 'screenshot', 'layout'];
  const said = new Set(), note = (key, text) => { if (!said.has(key)) { said.add(key); console.error(`note: ${text}`); } };
  const bounded = (p, ms) => Promise.race([p.catch(() => null), new Promise((done) => setTimeout(() => done(null), ms))]);
  const peek = new Map(), replies = new Map(); // journal cursors, by session label
  let probes = 0, clocked = false, checkedClock = false;
  return async (op, reply) => {
    if (s.carrier?.installNote) note('install', s.carrier.installNote); // a Release build replaced for the drive (devices.mjs `keepInstalledRelease`)
    // The agent paints a menu where the app presents UIKit's pull-down: the euxy port read it as an app bug.
    // Only a tap that activated (not a hover, wheel, pinch or a contact's phase), and only once.
    if (op === 'tap' && reply?.tapped != null && ['activation', 'host-activation'].includes(reply.delivery) && reply.phase == null && reply.wheel == null && reply.error == null
      && ['ios', 'host-ios'].includes(host) && s.carrier?.touch !== 'platform' && !said.has('menu')) {
      const menu = paintedMenu((await bounded(s.tree(), 3000))?.nodes, reply.tapped);
      if (menu) note('menu', `the tap opened the popover \`${menu}\` as the agent paints it, in the page; the app presents it as UIKit's pull-down menu, which a drive shows under --touch platform`);
    }
    // A system sheet held for the agent is drawn by no host: a screenshot of it shows the app alone (euxy port).
    if (op === 'screenshot') {
      const ios = ['ios', 'host-ios'].includes(host), real = ios && s.carrier?.touch === 'platform';
      for (const p of (await bounded(s.state(), 3000))?.pending ?? []) {
        const capability = p.device?.capability, kind = HELD_SHEETS[capability], shown = SHOWN_SHEETS.includes(capability);
        if (kind && !(real && shown)) note(`sheet ${p.ticket}`, `the screenshot shows no ${kind}: under the agent it is held (@${p.ticket}), answered by tap @${p.ticket} or type @${p.ticket}${ios && shown ? '; under --touch platform the real one is presented beside the hold, and a screenshot draws it' : ''}`);
      }
    }
    if (!checkedClock) {
      checkedClock = true;
      const clocks = await Promise.all(origins.map(origin => backendClock(origin)));
      for (const [i, origin] of origins.entries()) {
        const warning = backendClockNote(s.launchFacts?.epoch, clocks[i], origin);
        if (warning) note(`clock ${origin}`, warning);
      }
    }
    const end = op === 'end', early = READS.includes(op) && !clocked && !said.has('early');
    if (op === 'clock') clocked = true;
    // Said once a drive, after the first op that met it, whatever that op was: a first screenshot of an app whose
    // sources were refused their storage reads as an app bug (the euxy port). Not here when an input's reply said it.
    if (storage === undefined && !said.has('storage') && !s.storageSaid && ++probes <= 20) {
      try {
        const label = s.session, j = await bounded(peekLogs(s, peek.get(label) ?? 0), 3000);
        if (Array.isArray(j?.lines)) {
          peek.set(label, j.next);
          if (j.lines.some((l) => STORAGE_REFUSED.test(typeof l === 'string' ? l : JSON.stringify(l)))) note('storage', STORAGE_NOTE);
        }
      } catch { /* advice only */ }
    }
    if (!(end || early || (host === 'web' && INPUTS.includes(op)))) return;
    try {
      const label = s.session, j = await bounded(peekLogs(s, replies.get(label) ?? 0), 3000);
      if (Array.isArray(j?.lines)) replies.set(label, j.next);
      for (const [name, why] of refusedReplies(j?.lines)) note(`reply ${name} ${why}`, replyNote(name, why));
      const silent = undeclaredSound(j?.lines);
      if (silent) note('sound', soundNote(silent));
      const state = await bounded(s.state(), 3000);
      // Resource failures are normal authored states (failed/failure gates). Keep them in state/logs;
      // request-shape refusals above and failing assertions below still get actionable notes.
      if (process.env.EXACT_AGENT_DEBUG) for (const [name, why] of Object.entries(state?.failed ?? {})) note(`failed ${name} ${why}`, `resource ${name} failed: ${why}`);
      const pending = (state?.pending ?? []).filter((p) => !p.device && !p.held).map((p) => p.name);
      if (early && pending.length) note('early', `${op} read the app with ${pending.length} request${pending.length === 1 ? '' : 's'} in flight (${pending.join(', ')}): a reply has surely landed only after a clock step, so a drive that reads the app's data starts with "clock data"`);
    } catch { /* advice only */ }
  };
}
/** A test's `request` line (LLP 1116.006 D8): `st.path` under `base`, the server URL the app calls (or a whole URL),
 * its body as JSON, `as` the bearer token, as the rest pattern names a persona. A status outside 200 through 299 or no
 * answer throws, saying what came back; with `expect <status>` (LLP 1116.010 D3) that status is what passes, and any other
 * throws: the test of a refusal. `why`: the reason a page served elsewhere has no `base` (`requestServer`). */
export async function serverRequest(base, st, why) {
  const whole = /^https?:\/\//.test(st.path);
  if (!whole && !base) throw new Error(`request: ${why ?? 'app.ts calls no local server (http://127.0.0.1:<port>)'}, so ${JSON.stringify(st.path)} is under nothing; ${why ? 'name a server on this machine with --backend <url>, or ' : ''}write the whole URL`);
  const url = whole ? st.path : `${base}${st.path}`, said = `request ${st.method} ${url}${st.as ? ` as ${st.as}` : ''}`;
  const headers = { ...(st.body != null ? { 'content-type': 'application/json' } : {}), ...(st.as ? { authorization: `Bearer ${st.as}` } : {}) };
  let res;
  // A bound only for a hanging server (docs/testing.md): a request that waits for the app, as an OAuth fixture's `await`, may take a loaded machine a while.
  try { res = await fetch(url, { method: st.method, headers, body: st.body ?? undefined, signal: AbortSignal.timeout(60_000) }); }
  catch (e) { throw new Error(`${said}: nothing answered (${e.message}); test and verify start the app's server (server.ts, at the address app.ts calls) for a run; a server of its own that they leave alone must be running`); }
  const text = (await res.text().catch(() => '')).trim();
  const answered = `the server answered ${res.status}${text ? ` ${text.slice(0, 300)}` : ''}`;
  if (st.expect != null ? res.status !== st.expect : !res.ok) throw new Error(`${said}: ${answered}${st.expect != null ? `, expected ${st.expect}` : ''}`);
}

/** A launch line's op and the `open` option it sets (`size` aside: it is two numbers). */
const LAUNCH = { epoch: 'epoch', 'time-zone': 'timeZone', locale: 'locale', seed: 'seed' };

/** Comparisons never coerce JSON types; equality and membership are structural. */
export function stateHolds(got, step) {
  const equal = value => equalJson(got, value);
  switch (step.comparison) {
    case 'equal': return equal(step.value);
    case 'not-equal': return !equal(step.value);
    case 'at-least': return typeof got === 'number' && typeof step.value === 'number' && got >= step.value;
    case 'at-most': return typeof got === 'number' && typeof step.value === 'number' && got <= step.value;
    case 'in': return Array.isArray(step.value) && step.value.some(equal);
    default: throw new Error(`unknown state comparison ${step.comparison}`);
  }
}

/** Resolve a dotted state path without formatting any value on failure. */
export function resolveStatePath(state, name) {
  const bag = { ...state.resources, ...state.derives, ...state.slots };
  const [root, ...fields] = name.split('.');
  if (!Object.hasOwn(bag, root)) return { ok: false, kind: 'root', root };
  let value = bag[root], path = root;
  for (const field of fields) {
    if (value === null || typeof value !== 'object' || !Object.hasOwn(value, field)) {
      return { ok: false, kind: 'field', path, field, value };
    }
    value = value[field]; path += `.${field}`;
  }
  return { ok: true, value };
}

export function formatStatePathError(res) {
  if (res.kind === 'root') return `no state named "${res.root}"`;
  const description = res.value !== null && typeof res.value === 'object' && !Array.isArray(res.value)
    ? `its fields: ${Object.keys(res.value).join(', ')}` : `it is ${JSON.stringify(res.value).slice(0, 200)}`;
  return `${res.path} has no field "${res.field}" (${description})`;
}

function readStatePath(state, name) {
  const res = resolveStatePath(state, name);
  return res.ok ? { value: res.value } : { message: formatStatePathError(res) };
}

/** Both paths read one state reply. A missing path fails before inequality can negate equality. */
export function stateExpectation(state, step) {
  const got = readStatePath(state, step.name);
  if (got.message) return got;
  const expected = step.state === undefined ? { value: step.value } : readStatePath(state, step.state);
  if (expected.message) return expected;
  if (!stateHolds(got.value, { ...step, value: expected.value })) {
    const operator = { equal: step.state === undefined ? '' : '== ', 'not-equal': '!= ', 'at-least': '>= ', 'at-most': '<= ', in: 'in ' }[step.comparison];
    const operand = step.state === undefined ? JSON.stringify(expected.value) : `state ${step.state} (${JSON.stringify(expected.value)})`;
    return { message: `${step.name} is ${JSON.stringify(got.value)}, expected ${operator}${operand}` };
  }
}

/** Compare the last arguments or call count recorded for a mutation source (#2458). */
export function sentExpectation(state, step) {
  const entry = state.sent?.[step.source];
  const expected = step.state === undefined ? { value: step.value } : readStatePath(state, step.state);
  if (expected.message) return expected;
  const operator = { equal: step.state === undefined ? '' : '== ', 'not-equal': '!= ', 'at-least': '>= ', 'at-most': '<= ', in: 'in ' }[step.comparison];
  const operand = step.state === undefined ? JSON.stringify(expected.value) : `state ${step.state} (${JSON.stringify(expected.value)})`;
  if (step.times) {
    const got = entry?.times ?? 0;
    if (!stateHolds(got, { ...step, value: expected.value })) {
      return { message: `sent ${step.source} times is ${got}, expected ${operator}${operand}` };
    }
    return;
  }
  if (!entry || entry.times === 0) return { message: `source "${step.source}" has not been sent` };
  let value = entry.last, path = `sent ${step.source}`;
  if (step.path) {
    for (const field of step.path.split('.')) {
      if (value === null || typeof value !== 'object' || !Object.hasOwn(value, field)) {
        const description = value !== null && typeof value === 'object' && !Array.isArray(value)
          ? `its fields: ${Object.keys(value).join(', ')}` : `it is ${JSON.stringify(value).slice(0, 200)}`;
        return { message: `${path} has no field "${field}" (${description})` };
      }
      value = value[field]; path += `.${field}`;
    }
  }
  if (!stateHolds(value, { ...step, value: expected.value })) {
    const listHint = !step.path && Array.isArray(value) && !Array.isArray(expected.value) && (step.comparison === 'equal' || step.comparison === 'not-equal')
      ? ` (sent arguments are a list; use \`expect sent ${step.source}.0 ...\` or \`expect sent ${step.source} == [...]\`)`
      : '';
    return { message: `${path} is ${JSON.stringify(value)}, expected ${operator}${operand}${listHint}` };
  }
}

/** Resolve a package `substitute.list` entry's runtime `ref` from `state.<state>` (#2454). */
export function listedEntry(state, st) {
  const list = state?.[st.state];
  if (!Array.isArray(list)) return { message: `tap listed ${st.state}: state reports no "${st.state}" list` };
  const keyOf = e => (st.keyField ? e?.[st.keyField] : (e?.id ?? e?.tag ?? e?.name));
  const matched = list.filter(e => keyOf(e) === st.key && (st.kind == null || e?.kind === st.kind));
  if (matched.length === 0) {
    const live = list.map(e => `${JSON.stringify(keyOf(e))}${e?.kind ? ` (kind ${e.kind})` : ''}`);
    return { message: `tap listed ${st.state} ${JSON.stringify(st.key)}${st.kind ? ` kind ${st.kind}` : ''}: no matching entry is listed (listed: ${live.length ? live.join(', ') : 'none'})` };
  }
  if (matched.length > 1) {
    const kinds = matched.map(e => e?.kind).filter(Boolean);
    return { message: `tap listed ${st.state} ${JSON.stringify(st.key)}: ${matched.length} entries match${kinds.length ? `; disambiguate with \`kind ${kinds[0]}\`` : ''}` };
  }
  const ref = matched[0]?.ref;
  return Number.isInteger(ref) && ref > 0 ? { ref } : { message: `tap listed ${st.state} ${JSON.stringify(st.key)}: matched entry carries no numeric ref` };
}

/** Literal `always` predicates over the driver's JSON values (LLP 1151 D8). */
export function propertyHolds(line, state, previous) {
  const bag = { ...state.derives, ...state.slots };
  if (!Object.hasOwn(bag, line.name)) return false;
  const value = bag[line.name], before = { ...previous?.derives, ...previous?.slots }[line.name];
  const literal = (got, v) => {
    switch (v.kind) {
      case 'none': return got === null;
      case 'some': return got !== undefined && got !== null;
      case 'empty-list': return Array.isArray(got) && got.length === 0;
      default: return Object.is(got, v.value);
    }
  };
  switch (line.test) {
    case 'equal': return literal(value, line.value);
    case 'in': return line.values.some(v => literal(value, v));
    case 'at-least': return typeof value === 'number' && value >= line.number;
    case 'at-most': return typeof value === 'number' && value <= line.number;
    case 'whole': return Number.isInteger(value);
    case 'stays': return !literal(before, line.value) || literal(value, line.value);
    default: throw new Error(`unknown always predicate ${line.test}`);
  }
}

function positionedTap(step) {
  if (!step.at || !['press', 'contextmenu', 'dblclick'].includes(step.form)) return null;
  const form = step.form === 'press' ? '' : step.form;
  return {
    operation: `tap ${JSON.stringify(step.target)}${form ? ` ${form}` : ''} at ${step.at.join(' ')}`,
    options: { ...(form ? { [form]: true } : {}), at: step.at },
  };
}

async function propertyFailure(p, line, state, previous, s, file, test, step, index, host) {
  const label = ['boot', 'reload'].includes(step.op) ? step.op
    : step.op === 'clock' ? `clock ${step.arg}`
    : step.op === 'rotate' ? `rotate ${step.orientation}`
    : step.op === 'fold' ? `fold ${step.degrees}`
    : step.op === 'presence' ? `presence ${step.answer}`
    : step.op === 'ticket' ? (step.text !== undefined ? `type ${JSON.stringify(`@${step.target}`)} ${JSON.stringify(step.text)}` : `tap ${JSON.stringify(`@${step.target}`)} ${/^\S+$/.test(step.choice) ? step.choice : JSON.stringify(step.choice)}`)
    : (step.op === 'tap' && positionedTap(step)?.operation) || `${step.op} ${JSON.stringify(step.target)}${step.op === 'type' ? ` ${JSON.stringify(step.text)}` : ''}`;
  const location = at => `${at.file}:${at.line}:${at.col}`;
  const out = [`PROPERTY ${JSON.stringify(p.name)} is false on ${host}`,
    `  property line: ${file}:${line.line}`,
    `  at step ${index + 1}: ${label} (${file}:${step.line}; test ${JSON.stringify(test)})`];
  if (step.target && step.op !== 'ticket') {
    const at = (await s.layout(step.target).catch(() => null))?.node?.sourceMap;
    if (at?.status === 'compatible') out.push(`  the element ${JSON.stringify(step.target)} is ${location(at)}`);
  }
  const at = await s.declaration(line.name, state);
  if (at) out.push(`  ${line.name} is declared at ${location(at)}`);
  const value = snapshot => {
    const kind = Object.hasOwn(snapshot?.slots ?? {}, line.name) ? 'slot' : 'derive';
    const got = snapshot?.[kind === 'slot' ? 'slots' : 'derives']?.[line.name];
    return `${kind} ${line.name} ${got === undefined ? '<not printed>' : JSON.stringify(got)}`;
  };
  out.push(`  ${host}: ${value(state)}`);
  if (line.test === 'stays') out.push(`  before ${host}: ${value(previous)}`);
  return out.join('\n');
}

/**
 * Run a `test "…"` file against a host. Each test is a session of its own
 * from the first frame, opened with its launch lines — `size`, `epoch`,
 * `time-zone`, `locale`, `seed`, the test's own or the file's (the compiler
 * puts them first), else the drive's flags — with app storage of its own: a scratch store
 * `<storage>.r<pid>-<tag>.t<n>` of this run's (Chrome's profile for it on the web), emptied at
 * launch and removed after the test (with any a killed run left), so an app
 * that keeps its data in storage loads and no test, concurrent run or
 * earlier run sees another's writes. The app's data lands before the first step (and after a `reload`), unless
 * the test says `before data`. A failed expect names the test, the line, and what
 * was seen. Returns `{ passed, failed, results }`, each result `{ name, failures, notes }`: notes are advice, never a failure.
 * `testIndex` selects one test by its zero-based ordinal in the compiled file, before name or host filtering.
 * Results keep that ordinal as `index`, including skipped tests.
 * `atEnd(s, { name, index, size, store, failures, reload, launch, reached, restart, typed, touched })` (verify's, LLP 1116.005 D7; `launch`: the epoch, zone, locale
 * and seed the test launched with, LLP 1116.007 D3.4; `reached`: the epoch a relaunch starts at, the date it launched at plus the virtual
 * time it reached, as a `reload` relaunches, LLP 1116.009 D1; `restart`: on the web, the `reload` step itself, run on the session so the page loads
 * again on its route and storage at that date, LLP 1116.010 D6; `typed`: the ids the test typed since its last other input, a draft; `touched`: every id it typed) runs on each test's session after its last step, unless the window closed; what it returns is the result's `end` (`{ error }` if it threw), and an
 * `end.keep` keeps the test's store for a later launch (the result's `store`), which the caller then removes.
 * `atStep(s, { name, line, op })` runs on the session after each input step (and `reload`) lands; returning 'stop' ends
 * that test there, 'done' every test from there (verify's tour of the screens the tests pass through).
 * `atLine({ name, index, line, last, op })` runs before each step of a test, `atResult(result)` as each test's result
 * lands: a run's caller says where a long test is and what each test did as it goes, not only at the run's end.
 */
/** The net.fetch grants used to resolve rooted fault prefixes: on web, read the build's grants; under `--url`, read
 * them only when a build path was explicitly named (`webDist` or `EXACT_WEB_DIST`). */
export function faultGrants({ host, url, webDist, env = process.env } = {}) {
  if (host !== 'web') return [];
  const dist = url ? (webDist ?? env?.EXACT_WEB_DIST) : webDist;
  return dist ? fetchOrigins(resolve(dist)) : [];
}

export async function runTests({ host, browser, file, plan, app, size, env, webDist, device = false, phone, reader, url, seed, locale, formatLocale, timeZone, epoch, platform, failFetch, storage = 'test', touch = 'agent', chrome: bars = 'agent', scale, atEnd, atStep, atLine, atResult, port, running, appServerUrl = running?.url, only, testIndex, replayLaunch, replayShots, ax, onMissingCompiler } = {}) {
  const selected = resolveApp(app);
  // The APK carrier runs at the phone's size (agent-stdio.mjs reads `reader` the same way).
  const apk = host === 'android' && (reader ?? !!process.env.EXACT_ANDROID_READER);
  if (apk && size) throw new Error('test android: --size does not reach the APK, which runs at the phone\'s size; --headless takes it');
  const explicitWebDist = webDist;
  webDist ??= defaultWebDist(selected);
  if (host === 'web' && !url) await backendPreflight(selected, resolve(webDist));
  // A fetch prefix outside every grant fails nothing (sb4 farm wave 4, lane 070: an origin moved in app.ts only).
  const granted = faultGrants({ host, url, webDist: url ? explicitWebDist : webDist, env: { ...process.env, ...(env ?? {}) } });
  // The Snapback dev servers the tests share, and each one's head before the first test (`backendHead`).
  const snapback = Object.values(selected.manifest?.typescript?.sources ?? {}).some(p => /(?:^|\/)snapback4\/(?:ts|online)\/?$/.test(p));
  const shared = host === 'web' && !url && snapback ? loopbackOrigins(resolve(webDist)) : [];
  const atStart = await Promise.all(shared.map((o) => backendHead(o)));
  const clocks = await Promise.all(shared.map(o => backendClock(o)));
  let schema = '';
  try { schema = readFileSync(resolve(selected.dir, '../snapback/schema.q'), 'utf8'); } catch { /* No schema beside this app. */ }
  // What `fresh` resets: every loopback origin the app's web build fetches (its net.fetch grants).
  const backends = url ? [] : loopbackOrigins(resolve(webDist));
  const compiler = contractTool({ targetDir: process.env.CARGO_TARGET_DIR, onMissing: onMissingCompiler });
  if (!compiler) throw new Error('cannot compile the authored tests without the Contract compiler');
  const c = spawnSync(compiler.cmd, [...compiler.pre, 'test', resolve(file), '--app', selected.dir], { cwd: ROOT, env: compiler.env, encoding: 'utf8' });
  if (c.status !== 0) throw new Error(c.stderr?.trim() || c.error?.message || 'contract test compiler failed');
  // Native runs use the origin their build selected (LLP 1142 D13), else the scaffold's declared one, else the grants
  // app.ts names as the build evaluates them, when no web admission file exists.
  const appOrigins = host !== 'web' ? nativeFetchOrigins(selected.dir, { ...process.env, ...(env ?? {}) }) : [];
  const authored = JSON.parse(c.stdout), properties = authored.properties.filter(p => p.kind === 'always');
  const unchecked = authored.properties.filter(p => p.kind !== 'always').reduce((n, p) => n + Math.max(1, p.lines.length), 0);
  if (unchecked) console.error(`properties on ${host}: ${unchecked} lines not checked (after, its frames and commands, and never refuses); the driver exposes no commit trace`);
  let propertyChecks = 0, propertyFalse = 0;
  const tests = backendFetchPrefixes(authored.tests.map((t, index) => ({ ...t, index }))
    .filter(t => (only == null || t.name.includes(only)) && (testIndex == null || t.index === testIndex)), granted.length ? granted : appOrigins, { host });
  const reseeded = tests.filter(t => t.steps.some(s => s.op === 'fresh')).length;
  if (reseeded) console.error(`fresh: reseeding before each of ${reseeded} tests`);
  const results = [], landed = (result) => { results.push(result); atResult?.(result); };
  // Where the host keeps its stores, as it will see its environment (a drive's env overrides the driver's).
  const launched = { ...process.env, ...(env ?? {}) };
  const id = selected.id, chrome = host === 'web' && (browser ?? launched.EXACT_WEB_BROWSER ?? 'chrome') === 'chrome';
  const base = device ? null : chrome ? driveStore(selected, storage, env).base : host === 'web' ? null : storeBase(id, host, launched, launched.HOME || homedir(), (host === 'macos' || host === 'mac') && macSandboxed(selected), host === 'macos' || host === 'mac' ? macAppGroup(selected) : null);
  // A run's own names where the driver can remove them; a simulator's (one drive at a time: a launch ends the
  // last) reuse one store a test, emptied at launch, so they cannot pile up in its app container.
  // Android's stores are on the device, out of the driver's reach, but a run's names stay its own there too (LLP 1107).
  const tag = base || host === 'android' ? `.r${process.pid}-${Math.random().toString(36).slice(2, 8)}` : '';
  sweepTestStores(base, storage);
  const elsewhere = host === 'web' && /^https?:\/\//i.test(url ?? '');
  const { url: server, why: unserved } = requestServer(selected.dir, launched, elsewhere && { dist: webDist, id: selected.id });
  let done = false;
  const scope = testScope(host), timing = launched.EXACT_AGENT_TIMING;
  for (const t of tests) {
    const n = t.index;
    if (done) break;
    if (t.hosts && !t.hosts.includes(scope)) { landed({ name: t.name, index: n, failures: [], notes: [], skipped: `on ${t.hosts.join(', ')}` }); continue; }
    const failures = [], expectedRefusals = [], index = n;
    const refusalCursors = new Map();
    let end = null;
    // The app's server is the auth fixture: a sign-in held for its origin shows its whole URL, for `authorize` (LLP 1146 D4).
    const fixture = server ? { EXACT_AUTH_FIXTURE: new URL(server).origin } : {};
    const store = base || host !== 'web' ? `${storage}${tag}.t${n}` : storage, fresh = { ...(env ?? {}), ...fixture, EXACT_AGENT_STORAGE_FRESH: '1' };
    // A test's launch lines lead its steps and override the drive's flags (habits F7).
    // The drive's `--fail-fetch` is every test's, with its own leading `fail fetch` lines added (LLP 1103 D3).
    const facts = { size, seed, locale, formatLocale, timeZone, epoch, platform, failFetch };
    let platformLine = null;
    const substitutes = {};
    const retainSubstitute = ({ key, value, clear }, table = substitutes) => {
      if (clear) delete table[key]; else table[key] = value;
    };
    const lines = [], preferences = [], stored = [], sessions = [], secrets = [];
    const media = {}, permissions = {}; // the latest of each, which a `reload` applies again
    let beforeData = false, leading = 0, reset = null, opensAt = null; // `at`'s location, where the app opens (LLP 1153 D5)
    // `fail fetch` / `fail source` lines that lead the steps are armed before the app's first data load (LLP 1103 D3).
    const armed = new Map(), armedSources = new Map(); // prefix/source -> the line that armed it with a count
    // Advice beside the verdict, never a failure: a `fail fetch` armed before the app's data first loaded (app farm
    // round 2: six builds read the failed first load as a broken app; a client that must sync once cannot open offline).
    const notes = [], shots = []; // `shots`: the paths of the test's own `screenshot` steps (verify --shots copies them)
    for (const st of granted.length ? t.steps : []) if (['fail-fetch', 'pass-fetch', 'hold-fetch', 'release-fetch', 'answer-stream', 'pass-stream'].includes(st.op) && !prefixMatchesGrants(st.prefix, granted)) notes.push(`line ${st.line}: \`${st.op.replace('-', ' ')} ${JSON.stringify(st.prefix)}\` names no origin app.ts fetches (its net.fetch grants: ${granted.join(', ')}), so it changes nothing`);
    const early = (st) => notes.push(`line ${st.line}: \`fail fetch ${JSON.stringify(st.prefix)}\` is armed before the app has loaded its data, so every first load to it fails; a client that must sync once before it works offline (Snapback4's) cannot open its data at all. To test going offline after a load, put \`clock data\` before it; a launch with no network is what it tests as written`);
    for (const st of t.steps) {
      if (st.op === 'before-data') beforeData = true;
      else if (st.op === 'fresh') reset = st;
      else if (st.op === 'signed-in') sessions.push(st);
      else if (st.op === 'secret') secrets.push(st);
      else if (st.op === 'stored') stored.push([st.window ? '#window.' + st.name : st.name, st.json]);
      else if (leadingFaultStep(st, facts, armed, armedSources, early)) {}
      else if (st.op === 'size') facts.size = [st.width, st.height];
      else if (st.op === 'at') opensAt = st.value;
      else if (st.op === 'prefer-extension') retainSubstitute(st);
      else if (st.op === 'prefer-platform') { facts.platform = st.platform; platformLine = st.line; }
      else if (st.op === 'prefer') preferences.push(st);
      else if (LAUNCH[st.op]) facts[LAUNCH[st.op]] = st.value;
      else break;
      lines.push(st.line);
      leading++;
    }
    if (opensAt && elsewhere) opensAt = new URL(opensAt, url).href;
    // Replay uses the already-resolved facts, including an authored `epoch now` (LLP 1116.007 D3.4).
    if (replayLaunch) Object.assign(facts, replayLaunch);
    facts.substitutes = substitutes;
    delete facts.restoreSubstitutes;
    // A size the carrier cannot give: run at another, the test would fail on what that size was to show.
    if (apk && facts.size) { landed({ name: t.name, index: n, failures: [], notes, skipped: `size ${facts.size.join('x')}: the APK runs at the phone's size; --headless takes it` }); continue; }
    // A zone or locale the driver refuses fails this test at its line, not the run. `epoch now` is read here, once
    // a test, so a `reload` relaunches from the same date on every host. `facts.epoch` is the date at the clock's zero
    // of the launch now running: a `reload` moves it on by the virtual time that launch reached (LLP 1116.009 D1).
    try { facts.epoch = launchFacts({ ...facts, env: env ?? {} }, host).epoch; } catch (e) {
      landed({ name: t.name, index: n, failures: [`${t.name}: ${lines.length ? `line ${lines.join(', ')}` : "the drive's launch flags"}: ${e.message}`] });
      continue;
    }
    for (const [i, origin] of shared.entries()) {
      const warning = backendClockNote(facts.epoch, clocks[i], origin);
      if (warning) notes.push(warning);
    }
    try {
      await running?.beforeTest();
    } catch (e) {
      landed({ name: t.name, index: n, failures: [`${t.name}: ${e.message}`], notes });
      continue;
    }
    // `fresh`: the backend emptied (and seeded) before the app opens; a refusal fails this test at its line.
    if (reset) try { await resetBackends(backends, freshRows(file, reset.seed), 10000, selected); } catch (e) {
      landed({ name: t.name, index: n, failures: [`${t.name}: line ${reset.line}: ${e.message}`], notes });
      continue;
    }
    if (sessions.length || secrets.length) {
      try {
        if (sessions.length && !server) throw new Error('signed-in needs the local OAuth fixture as the app server');
        const secretGrants = collectAppSecretGrants(selected, { launched, webDist, host, elsewhere });
        validateSecretSteps({ secrets, sessions, grants: secretGrants, host });
        for (const st of secrets) stored.push(['#secret.' + st.name, st.value]);
        if (sessions.length) {
          const { signedInSession } = await import('../packages/oauth/test/fixture.ts');
          for (const st of sessions) stored.push(['#oauth.' + st.key, await signedInSession(server, st.key, st.account)]);
        }
      } catch (e) {
        landed({ name: t.name, index: n, failures: [`${t.name}: ${e.message}`], notes });
        continue;
      }
    }
    if (stored.length) {
      // A fixture and its reload share the named scratch store, even under a live driver's EXACT_STORE=real.
      fixture.EXACT_STORE = 'memory';
      Object.assign(fresh, fixture, { EXACT_AGENT_STORED: JSON.stringify(stored) });
    }
    const heads = await Promise.all(shared.map((o) => backendHead(o)));
    // An authored drag, swipe, or tap on an app's own Apple native view uses XCTest on iOS (LLP 1057.001 §8.3, #2722). Other taps opt in with `--touch platform` (LLP 1080.000 §11).
    const fingers = iosTestTouch(host, touch, t.steps, selected);
    // The date a relaunch starts at: this launch's date at the clock's zero plus the virtual time the test has reached
    // (every `clock +N`, settle and timer), as the runner reports it; whole milliseconds, which every host takes.
    const first = facts.epoch; // the test's launch date, which a `reload` moves `facts.epoch` on from
    const reached = async () => { const { clock } = await s.op({ op: 'tags' }).catch(() => ({})); return facts.epoch + Math.floor(Number.isFinite(clock) ? clock : s.now); };
    const launch = (environment) => open({ host, browser, plan, ...facts, env: { ...environment, EXACT_AGENT_EPHEMERAL_PORT: '1' }, app, appServerUrl, webDist, device, phone, reader, url: opensAt ?? url, storage: store, touch: fingers, chrome: bars, scale, port, ax });
    let s;
    try { s = await launch(fresh); } catch (e) {
      if ((!running && !e.retrySimulator) || e.missingBuild) throw e; // no build: the next test would say the same
      let why = e.message;
      try { running?.check(); } catch (dead) { why = dead.message; }
      landed({ name: t.name, index: n, failures: [`${t.name}: ${why}`], notes });
      continue;
    }
    const prefer = async (st) => {
      const name = st.name.toLowerCase().replace(/[^a-z]/g, '').replace(/^prefers?/, '');
      if (['posture', 'segments', 'gap', 'mode'].includes(name)) throw new Error(`test prefer: ${st.name} is drive-only for now; authored tests cannot set folds (posture, segments, gap) or mode pins`);
      const parsed = preferGroups({ [st.name]: st.value });
      if (Object.keys(parsed.midi).length) throw new Error('test prefer: use prefer midi inside a test for MIDI facts');
      const facts = { ...parsed.media, ...parsed.page, ...Object.fromEntries(Object.entries(parsed.extension.permission ?? {}).map(([name, value]) => [`permission.${name}`, value])) };
      const r = await s.prefer(facts);
      if (r?.error) throw new Error(r.error);
      const retained = parsed.extension.permission ? permissions : media;
      // Preserve last-application order: pointer and hover emulation affect each other.
      for (const [name, value] of Object.entries(facts)) { delete retained[name]; retained[name] = value; }
    };
    // Each session's own: its mutation count, the state its properties last held, its failures and refusals read.
    const mutationClocks = new Map(), mutationClock = () => mutationClocks.get(s.session) ?? mutationClocks.set(s.session, testMutationClock()).get(s.session);
    // The app's data lands before the first step, as `clock data` lands it: activation and every request in flight,
    // the clock unmoved and no timer fired (habits, pomodoro, kanban: a store opened at launch raced the first step).
    // `before data` does not wait (what has landed then is the host's: a native app ran on real time before the
    // driver connected). An unsettled wait leaves the expects to name what is still in flight; a data module that did
    // not load fails the test here, with its own error.
    const data = async () => { if (beforeData) return; const r = await s.clock('data'); if (r?.error) throw new Error(r.error); };
    // `reload`: the app restarts on the store it had (mail F19, kanban F25): the web page loads again in its
    // profile, keeping what the origin stored; a native app relaunches on the same scratch store, not emptied; both
    // at the virtual time the test had reached, as a phone restarted at 9:05 wakes at 9:05 (LLP 1116.009 D1).
    // It asks what persists, so storage the app started and did not await finishes first, as `clock data` lands it
    // (LLP 1097 D9): a write lost at `reload` is what a crash does. The next `logs` begins with what it waited for.
    const reload = async () => {
      facts.restoreSubstitutes = true;
      mutationClocks.clear();
      const b = (await s.state().catch(() => ({}))).background, waiting = b ? b.queued + b.inFlight : 0;
      if (waiting) {
        const r = await s.clock('data');
        if (r.settled === false) throw new Error(`reload: the app's storage did not finish before the restart: ${r.diagnostic ?? r.reason}`);
      }
      const notes = waiting ? [`reload: waited for ${waiting} storage operation${waiting === 1 ? '' : 's'}`] : [];
      // The fault table as it is now, not as it was at launch (LLP 1103 D3): a cleared or spent fault stays so.
      // A page whose table no fetch or fault request made yet still has its launch's; an unreadable state is an error.
      const now = await s.state().catch((e) => { throw new Error(`reload: could not read the fault table to carry: ${e.message}`); });
      const failFetch = now.faults ? faultSpecOf(now.faults) : undefined;
      facts.epoch = await reached();
      if (s.host === 'web') { await s.carrier.reset({ keep: true, failFetch, substitutes, epoch: facts.epoch }); s.now = 0; s.contact = null; resetLogs(s); }
      else {
        const environment = { ...(env ?? {}), ...fixture };
        if (now.store?.some(name => name.startsWith('exact.state.#window.'))) {
          const id = randomUUID().replaceAll('-', '');
          const reply = await s.op({ op: 'saveWindow', id });
          if (!reply.saved) throw new Error(reply.error ?? 'reload: could not save the window');
          environment.EXACT_AGENT_RESTORE_WINDOW = id;
        }
        await s.close();
        s = await open({ host, browser, plan, ...facts, failFetch: failFetch ?? facts.failFetch, env: environment, app, appServerUrl, webDist, device, phone, reader, url, storage: store, touch: fingers, chrome: bars, scale, port, ax });
      }
      s.notes = notes;
      // A module's permission is the runner's, which starts again, as a phone keeps a granted one across a restart.
      for (const [name, value] of Object.entries({ ...media, ...permissions })) {
        const r = await s.prefer({ [name]: value });
        if (r?.error) throw new Error(r.error);
      }
    };
    // The clock stands still between steps: a reply may land between them
    // (host I/O, LLP 1012 §2), but what an input started (a reply, a
    // mutation's `then`, a timer, a transition) has surely landed only after a
    // clock step. A failed expect after an input with none says so (kanban F19).
    let input = null;
    // What the test typed since its last other input: fields it left holding a draft (verify's reload does not compare them); and all it typed.
    const typed = new Set(), touched = new Set();
    // Whether a clock step has let the app's first loads answer (without `before data`, the wait before the first step).
    let loaded = !beforeData;
    // The line whose `close` closed the window, if one did.
    let closedAt = null;
    // A `request` line's, until the clock moves on: the app shows the write when it next reads (its poll, `clock +N`).
    let unpolled = null;
    // An input the host could not perform fails its step: an unsupported drag or a refused tap did nothing to assert on.
    // An input that closed the window (`close`, or a press the app answered with `close()`) ends what can run.
    let current = null;
    const delivered = (r) => { if (r?.error || r?.delivery === 'unsupported') throw new Error(r.error ?? r.reason ?? 'the host does not support this input'); if (r?.landError) throw new Error(`the input was delivered; landing what it started failed: ${r.landError}`); if (r?.closed) closedAt = current; };
    // With no input since the clock last moved, a request still in flight (the boot's own, or one a jump
    // left on real time) is named: the expect read the value before its reply (workout F1).
    // A resource that failed is named first, with why (app farm round 1: a shape refusal read as a timing problem), then a
    // mutation whose reply was refused (sb4 farm wave 6, E3: the same refusal, with no `state.failed` to show it).
    const fail = async (message) => {
      const state = await s.state().catch(() => ({}));
      const failed = Object.entries(state.failed ?? {}).map(([name, why]) => ` (resource ${name} failed: ${why}; it shows its placeholder or last value)`).join('')
        + [...refusedReplies((await peekLogs(s, 0).catch(() => null))?.lines)].map(([name, why]) => ` (${replyNote(name, why)})`).join('');
      // One the server holds (`exactHeld`, LLP 1016.000 D9) no clock lands: named apart, whatever else is said.
      const heldBy = (state.pending ?? []).filter((p) => p.held).map((p) => p.name);
      const held = heldBy.length ? ` (held by the server, which no clock waits on: ${heldBy.join(', ')}; after an action whose push you read, \`clock held\` waits for its reply)` : '';
      if (unpolled != null) return failures.push(`${message}${failed} (line ${unpolled} wrote to the server, and the clock has not moved past the app's next read since: \`clock +<its poll's ms>\`, then \`clock data\`)${held}`);
      if (input != null) return failures.push(`${message}${failed} (the clock has not moved since line ${input}'s input: a reply, a mutation's \`then\` or a transition lands at \`clock settle\`; a timer fires when the clock reaches its time, \`clock +N\`)${held}`);
      const pending = (state.pending ?? []).filter((p) => !p.device && !p.held).map((p) => p.name);
      failures.push(`${message}${failed}${pending.length ? ` (${pending.length} request${pending.length === 1 ? '' : 's'} still in flight: ${pending.join(', ')}; a reply lands at a \`clock\` step, as \`clock settle\`)` : ''}${held}`);
    };
    const held = new Map();
    const checkProperties = async (state, step, index) => {
      const previous = held.get(s.session);
      for (const p of properties) for (const line of p.lines) {
        propertyChecks++;
        if (!propertyHolds(line, state, previous)) {
          propertyFalse++;
          failures.push(await propertyFailure(p, line, state, previous, s, file, t.name, step, index, host));
        }
      }
      held.set(s.session, state);
    };
    try {
      if (properties.length) await checkProperties(await s.state(), { op: 'boot', line: t.line }, -1);
      for (const st of preferences) {
        try { await prefer(st); } catch (e) { failures.push(`${t.name}: line ${st.line}: ${e.message}`); break; }
      }
      const checkPlatformViews = async () => {
        if (!facts.platform || facts.platform === scope) return;
        const why = unsupportedPlatformView((await s.tree().catch(() => null))?.nodes, selected.manifest, scope, facts.platform, platformLine ?? 1, t.name);
        if (why) failures.push(`${t.name}: ${why}`);
      };
      try { if (!failures.length) { await data(); await checkPlatformViews(); } } catch (e) { failures.push(`${t.name}: waiting for the app's data before the first step: ${e.message}`); }
      if (properties.length && !beforeData && !failures.length) await checkProperties(await s.state(), { op: 'clock', arg: 'data', line: t.line }, -1);
      // A counted fault that matched no fetch fails the test at the line that armed it (LLP 1103 D3).
      // A table the host never made (no fetch consulted it) matched nothing either; an unreadable state is said so.
      const unfired = async (prefix) => {
        const line = armed.get(prefix);
        if (line == null) return;
        armed.delete(prefix);
        let state;
        try { state = await s.state(); } catch (e) { failures.push(`${t.name}: line ${line}: fail fetch ${JSON.stringify(prefix)}: could not read whether it fired: ${e.message}`); return; }
        const f = (state.faults ?? []).find((e) => (e.family ?? 'fetch') === 'fetch' && e.prefix === prefix && e.method === undefined);
        if (!f || f.hits === 0) failures.push(`${t.name}: line ${line}: fail fetch ${JSON.stringify(prefix)} times ${f?.times ?? '?'} matched no fetch`);
      };
      const unfiredSource = async (source) => {
        const line = armedSources.get(source);
        if (line == null) return;
        armedSources.delete(source);
        let state;
        try { state = await s.state(); } catch (e) { failures.push(`${t.name}: line ${line}: fail source ${JSON.stringify(source)}: could not read whether it fired: ${e.message}`); return; }
        const f = (state.faults ?? []).find((e) => e.family === 'source' && e.prefix === source);
        if (!f || f.hits === 0) failures.push(`${t.name}: line ${line}: fail source ${JSON.stringify(source)} times ${f?.times ?? '?'} matched no source call`);
      };
      // Before an input while counted faults are outstanding: those that fired leave the check, so a press the app
      // answers with `close()` cannot take an unfired one's evidence with it (LLP 1103 D3).
      const INPUTS = new Set(['tap', 'tap-listed', 'drag', 'type', 'key', 'pick', 'authorize', 'presence', 'ticket', 'clipboard', 'resize', 'fold', 'rotate', 'keyboard-height', 'await-keyboard', 'back']);
      const settleFired = async () => {
        if (!armed.size && !armedSources.size) return;
        const faults = (await s.state()).faults ?? [];
        for (const f of faults) {
          if ((f.family ?? 'fetch') === 'fetch' && f.method === undefined && f.hits > 0) armed.delete(f.prefix);
          if (f.family === 'source' && f.hits > 0) armedSources.delete(f.prefix);
        }
      };
      // The last `perf` block's counts, and what had failed at launch or at the last `expect no failures` (LLP 1146 D3, D4).
      // The launch's mark is empty: a failure while the app booted is one the test did not arrange.
      let measured = null;
      // The sessions the test has read (`session <label>`): the failure checks read each one's journal.
      const marks = new Map(), visited = new Set([s.session]), acrossVisited = (f) => (visited.size > 1 ? s.across(visited, f) : f(s.session));
      const inSession = (label, lines) => (visited.size > 1 ? lines.map((l) => `in session ${label}, ${l}`) : lines);
      const refusalsIn = (label, at = s.session) => t.steps.filter((x) => (x.op === 'session' && (at = x.label), x.op === 'expect-refusal' && at === label)).map((x) => x.target); // by the window each is expected in
      // One step: an input, a read, an expect, or a `perf` block, whose steps run here in turn (LLP 1146 D3).
      // The test's last line, a `perf` block's steps included.
      const last = Math.max(...t.steps.flatMap((x) => [x.line, ...(x.steps ?? []).map((y) => y.line)]));
      const runStep = async (st, n, at) => {
        current = st.line;
        atLine?.({ name: t.name, index, line: st.line, last, op: st.op });
        if (n < leading) return;
        if (INPUTS.has(st.op)) await settleFired();
        if (st.op === 'type') { typed.add(st.target); touched.add(st.target); } else if (INPUTS.has(st.op) || st.op === 'reload') typed.clear();
        switch (st.op) {
          case 'size': case 'at': case 'epoch': case 'time-zone': case 'locale': case 'seed': case 'before-data': case 'fresh': case 'stored': case 'signed-in': case 'secret': case 'prefer-platform': break; // the session opened with it
          case 'prefer-extension':
            if (n >= leading) {
              const next = {...substitutes};
              retainSubstitute(st, next);
              // The package callback may itself open the next document.
              await s.carrier.installSubstitutes?.(next, true);
              try {
                await preferExtension(s, { op: 'prefer', extension: { [st.key]: st.clear ? 'clear' : st.value }, ...(st.value === 'clear' ? { literal: true } : {}) });
              } catch (e) {
                await s.carrier.installSubstitutes?.(substitutes, true);
                throw e;
              }
              retainSubstitute(st);
            }
            break;
          case 'prefer': if (n >= leading) await prefer(st); break;
          // Driver faults, fixtures and holds (LLP 1103, LLP 1158.000).
          case 'fail-fetch': case 'answer-fetch': case 'pass-fetch':
          case 'hold-fetch': case 'release-fetch':
          case 'fail-source': case 'pass-source': case 'answer-source':
          case 'answer-stream': case 'pass-stream': case 'drop-stream':
            await runFaultStep(st, { s, n, leading, beforeData, loaded, host, early, unfired, unfiredSource, armed, armedSources, data });
            break;
          case 'scroll': {
            const node = await s.find(st.target);
            await s.reveal(node.id);
            break;
          }
          // The driver's `tap` forms (feed F10): `into` brings a virtualized list's row into view by its key.
          case 'tap': {
            const opts = positionedTap(st)?.options ?? (st.form === 'into' ? { into: { key: st.key } }
              : st.form === 'pinch' ? { pinch: st.scale, ...(st.at ? { at: st.at } : {}) }
              : st.form === 'dblclick' && st.touch ? { dblclick: true, touch: true }
              : st.form === 'swipe' ? { swipe: st.direction, ...(st.at ? { at: st.at } : {}) }
              : st.form === 'wheel' ? { wheel: st.wheel }
              : st.form === 'history' ? { history: st.history }
              : st.form === 'drop' ? { drop: st.files.map((f) => resolve(dirname(file), f)), ...(st.text != null ? { text: st.text } : {}), ...(st.url != null ? { url: st.url } : {}) }
              : st.form === 'mediasession' ? { mediaSession: st.action, ...(st.seconds != null ? { seconds: st.seconds } : {}) }
              : st.form !== 'press' ? { [st.form]: true }
              : st.modifiers ? { modifiers: st.modifiers } : undefined);
            delivered(await s.tap(st.target, opts)); input = st.line; break;
          }
          // MIDI (LLP 1125 §4): the ports a request finds, and a message from an input now.
          case 'prefer-midi': { const r = await s.op({ op: 'prefer', midi: { ...(st.state ? { state: st.state } : {}), ...(st.inputs ? { inputs: st.inputs } : {}), ...(st.outputs ? { outputs: st.outputs } : {}) } }); if (r?.error) throw new Error(r.error); await s.clock('settle'); break; }
          case 'tap-midi': delivered(await s.tap(null, { midi: st.clock ? { input: st.input, clock: st.clock } : { input: st.input, data: st.data } })); input = st.line; break;
          case 'drag': {
            const { drag, checkpoints } = planDragStep(s, st);
            const reply = await s.tap(st.target, { drag });
            delivered(reply);
            for (const message of evaluateDragCheckpoints(checkpoints, reply, { resolveStatePath, formatStatePathError, stateExpectation, treeExpectation, textExpectation }, { to: st.to != null })) {
              failures.push(`${at}: ${message}`);
            }
            input = st.line; break;
          }
          case 'type': {
            // `append`: after the field's value as the tree shows it, the text a keyboard would add (feed F8).
            let text = st.text;
            if (st.append) {
              const { nodes } = await s.tree(), field = nodes.find((n) => n.props.testId === st.target && !n.inactive) ?? nodes.find((n) => n.props.testId === st.target);
              if (field && typeof field.props.value !== 'string') throw new Error(`type … append: "${st.target}" shows no text value to append to`);
              if (field?.props.type === 'password' && field.props.value !== '') throw new Error(`type … append: "${st.target}" is a password field, whose value the tree does not show`);
              text = (field?.props.value ?? '') + text;
            }
            delivered(await s.type(st.target, text)); input = st.line; break;
          }
          case 'reload': await reload(); refusalCursors.clear(); expectedRefusals.length = 0; marks.clear(); visited.clear(); visited.add(s.session); await data(); await checkPlatformViews(); input = null; loaded = true; break; // a reload restarts the app in its first window alone
          case 'key': delivered(await s.type(st.target, { key: st.key, ...(st.phase ? { phase: st.phase } : {}), ...(st.for != null ? { for: st.for } : {}) })); input = st.line; break;
          // A held picker, by the node its answer arrives at or its capability (files F11); paths are the test file's.
          case 'pick': {
            try { delivered(st.paths.length ? await s.type(`@${st.target}`, st.paths.map((p) => resolve(dirname(resolve(file)), p)).join('\n') + '\n') : await s.tap(`@${st.target}`, { choice: 'cancel' })); }
            catch (error) { if (error.message.includes('held: none')) error.message += pickHint(host); throw error; }
            input = st.line; break;
          }
          case 'presence': {
            const r = await s.clock('data');
            if (r?.error || r?.settled === false) throw new Error(`presence: waiting for the prompt: ${r.error ?? r.diagnostic ?? r.reason}`);
            try { delivered(await s.tap('@presence', { choice: st.answer })); }
            catch (error) {
              const missing = error.message.includes('no held device request');
              error.message = `presence: ${error.message}${missing ? '; tap the control that calls authenticate or unlocks a presence secret first' : ''}`;
              throw error;
            }
            input = st.line; break;
          }
          case 'ticket': {
            const r = await s.clock('data');
            if (r?.error || r?.settled === false) throw new Error(`@${st.target}: waiting for held ticket: ${r.error ?? r.diagnostic ?? r.reason}`);
            if (st.text !== undefined) {
              const held = ((await s.state())?.pending ?? []).find((p) => p.device && (p.device.capability === st.target || p.name === st.target));
              if (['pick', 'open-file', 'open-directory', 'save-file', 'export'].includes(held?.device?.capability ?? st.target)) throw new Error(`type "@${st.target}": file pickers use \`pick "${st.target}" "<path>"\` (or \`pick "${st.target}" cancel\`) so paths resolve from the test file`);
            }
            delivered(st.text !== undefined ? await s.type(`@${st.target}`, st.text) : await s.tap(`@${st.target}`, { choice: st.choice }));
            input = st.line; break;
          }
          case 'tap-listed': {
            const found = listedEntry(await s.state(), st);
            if (found.message) throw new Error(found.message);
            delivered(await s.tap(`@${found.ref}`, st.choice != null ? { choice: st.choice } : undefined));
            input = st.line; break;
          }
          // The held sign-in, completed against the app's own server (LLP 1146 D4): its authorization URL is
          // requested with redirects not followed, and the redirect's Location answers the hold.
          case 'authorize': {
            const held = ((await s.state())?.pending ?? []).filter((p) => p.device?.capability === 'auth');
            if (!held.length) throw new Error("authorize: no sign-in is held. Tap the button whose action calls openAuthSession first; if a step did, the sign-in failed before it opened, and the app's error text or `logs` says why");
            if (held.length > 1) throw new Error(`authorize: ${held.length} sign-ins are held (${held.map((p) => `@${p.ticket}`).join(', ')}); authorize completes one, so start only one before it`);
            const [{ ticket, device: { args } }] = held;
            if (st.cancel) { delivered(await s.tap(`@${ticket}`, { choice: 'cancel' })); input = st.line; break; }
            if (!args.url && server && args.origin === new URL(server).origin) throw new Error(`authorize: the held sign-in goes to the app's server, ${args.origin}, but the host shows its URL redacted: it was not told that server is the drive's auth fixture (EXACT_AUTH_FIXTURE natively, ?authFixture= on the web), which the driver passes to every host it launches; a carrier that does not is the driver's to fix`);
            if (!args.url) throw new Error(`authorize: the held sign-in goes to ${args.origin}, not the app's server${server ? ` (${new URL(server).origin})` : ''}; authorize completes only a sign-in against the server test starts (docs/recipes/oauth.md)`);
            let answer;
            try { answer = await fetch(args.url, { redirect: 'manual', signal: AbortSignal.timeout(60_000) }); }
            catch (e) { throw new Error(`authorize: ${args.origin}${args.path} did not answer: ${e.message}`); }
            const location = answer.headers.get('location');
            if (![302, 303].includes(answer.status) || !location) throw new Error(`authorize: ${args.origin}${args.path} answered ${answer.status}${location ? '' : ' with no Location'}, not a redirect to the app's callback: ${(await answer.text()).slice(0, 200)}`);
            delivered(await s.type(`@${ticket}`, location)); input = st.line; break;
          }
          case 'clipboard': delivered(await s.type(st.target, { clipboard: st.edit, text: st.text })); input = st.line; break;
          case 'background': await s.background(st.ms); input = null; break;
          case 'clock': await packageClock(s, st.arg); input = null; loaded = true; if (/^\+?\d/.test(st.arg)) unpolled = null; break;
          // The driver writes through the app's server as another person (LLP 1116.006 D8), not the app: nothing it
          // shows changes until it reads again.
          case 'request': await serverRequest(server, st, unserved); unpolled = st.line; break;
          case 'rotate': delivered(await s.rotate(st.orientation)); input = st.line; break;
          case 'keyboard-height': delivered(await s.keyboardHeight(st.clear ? null : st.points)); input = st.line; break;
          case 'await-keyboard': delivered(await s.awaitKeyboard(st.overlap)); input = st.line; break;
          case 'fold': {
            const r = await s.fold(st.degrees);
            delivered(r);
            if (r.reason === 'hinge') throw new Error(`fold: the app did not take ${st.degrees}° within 5 s; \`state\` says whether its scene can`);
            input = st.line;
            break;
          }
          case 'resize': delivered(await s.resize(st.width, st.height)); input = st.line; break;
          // The window's close button (studio diary R17): a window a `beforeunload` keeps stays and the test goes on;
          // one that closed takes the session, so a step after it fails naming it.
          // Counted faults are checked first: a window that closes takes the table with it.
          case 'close': for (const prefix of [...armed.keys()]) await unfired(prefix); for (const src of [...armedSources.keys()]) await unfiredSource(src); delivered(await s.closeWindow()); input = st.line; break;
          // The platform's Back (LLP 1116.006 D4): an open dialog's cancel, else the top sheet's dismissal, else the pushed
          // route popped. Nothing to go back from fails the step; a Back the app refuses (a disabled control, closedby="none") is a note.
          case 'back': { const r = await s.back(); delivered(r); if (r?.refused) notes.push(`line ${st.line}: back refused: ${r.refused}`); input = st.line; break; }
          case 'screenshot': {
            const path = replayShots ? resolve(replayShots, `t${n}-s${t.steps.indexOf(st)}-${basename(st.path)}`) : resolve(st.path);
            if (replayShots) mkdirSync(replayShots, { recursive: true });
            await s.screenshot(path); shots.push(path); break;
          }
          case 'expect-tree': {
            const tree = await s.tree();
            const f = treeExpectation(tree.nodes, st.target, st.present);
            // The first step of a test that waited for data cannot see the boot's loading view (authoring bench).
            const first = !beforeData && n === leading;
            if (f?.unshown) failures.push(`${at}: ${f.message}`);
            else if (f) await fail(`${at}: ${f.message}${first && st.present ? ' (the test waited for the app\'s data before its first step; `before data`, a launch line, starts without that wait)' : ''}`);
            break;
          }
          case 'expect-refusal': {
            const key = `${s.session}\n${st.target}`, logs = await s.op({ op: 'logs', since: refusalCursors.get(key) ?? 0 });
            const refusal=refusalExpectation(logs,st.target);
            if (refusal.message) await fail(`${at}: ${refusal.message}`);
            else { expectedRefusals.push(...refusal.expected); refusalCursors.set(key, logs.next); }
            break;
          }
          case 'expect-disabled': {
            const f = disabledExpectation((await s.tree()).nodes, st.target, st.disabled);
            if (f) await fail(`${at}: ${f.message}`);
            break;
          }
          case 'expect-focused': {
            const f = focusedExpectation((await s.tree()).nodes, st.target);
            if (f) await fail(`${at}: ${f.message}`);
            break;
          }
          case 'expect-sample':
          case 'expect-screenshot': {
            const message = await paintExpectation(s, st, file);
            if (message) await fail(`${at}: ${message}`);
            break;
          }
          case 'expect-layout': {
            const f = await layoutExpectation(s, (await s.tree()).nodes, st);
            if (f?.unshown) failures.push(`${at}: ${f.message}`);
            else if (f) await fail(`${at}: ${f.message}`);
            break;
          }
          case 'expect-text': {
            const f = textExpectation((await s.tree()).nodes, st.target, st.value);
            if (f?.unshown) failures.push(`${at}: ${f.message}`);
            else if (f) await fail(`${at}: ${f.message}`);
            break;
          }
          case 'expect-state': {
            const state = await s.state(undefined, undefined, false, false, { reveal: true });
            const f = stateExpectation(state, st);
            if (f) await fail(`${at}: ${f.message}`);
            break;
          }
          case 'expect-sent': {
            const state = await s.state(undefined, undefined, false, false, { reveal: true });
            const f = sentExpectation(state, st);
            if (f) await fail(`${at}: ${f.message}`);
            break;
          }
          case 'expect-drag': {
            const f = dragExpectation(targetNode((await s.tree()).nodes, st.target), st);
            if (f) await fail(`${at}: ${f.message}`);
            break;
          }
          case 'expect-wakelock': {
            const lock = (await s.state()).wakelock;
            if (!lock) { failures.push(`${at}: this host reports no wakelock holder record`); break; }
            if (lock.held !== st.held) {
              const nodes = lock.by.length ? (await s.tree()).nodes : [];
              const holders = lock.by.map(id => {
                const testId = nodes.find(node => node.id === id)?.props?.testId;
                return `view ${id}${testId ? ` (${JSON.stringify(testId)})` : ''}`;
              });
              failures.push(`${at}: expected wakelock ${st.held ? 'held' : 'released'}; ${holders.length ? `held by ${holders.join(', ')}` : 'nothing holds it'}`);
            }
            break;
          }
          // The runner's voice table, the whole record (LLP 1096 D10): a voice of that
          // source matching every clause given, or none; a dropped call is not a voice.
          case 'expect-sound': {
            const sounds = (await s.state(undefined, undefined, false, false, { sounds: 'all' })).sounds;
            const clauses = ['at', 'gain', 'ends', 'playbackRate', 'pan', 'by'].filter((k) => st[k] != null), said = clauses.map((k) => ` ${k} ${st[k]}`).join('');
            // `state.sounds` names a voice's rate and pan only when not 1 and 0 (LLP 1125 D10).
            const field = (v, k) => v[k] ?? { playbackRate: 1, pan: 0 }[k];
            if (!sounds) { failures.push(`${at}: the app declares no sound, so the runner keeps no voice table`); break; }
            const first = sounds.voices[0]?.at ?? Infinity;
            if (sounds.evicted > 0 && (st.at != null ? st.at < first : !st.present)) { failures.push(`${at}: voices before t=${first} are no longer recorded (the record keeps the last ${sounds.recorded})`); break; }
            const found = sounds.voices.some((v) => v.src === st.src && clauses.every((k) => field(v, k) === st[k]));
            if (found !== st.present) {
              const of = sounds.voices.filter((v) => v.src === st.src).slice(-8).map((v) => `#${v.id} at ${v.at} gain ${v.gain}${v.playbackRate != null ? ` playbackRate ${v.playbackRate}` : ''}${v.pan != null ? ` pan ${v.pan}` : ''} ends ${v.ends} by ${v.by}`);
              // A voice is recorded by the commit that issued it: no clock hint applies.
              failures.push(`${at}: expected ${st.present ? 'a' : 'no'} voice of "${st.src}"${said}; ${of.length ? `its voices: ${of.join('; ')}` : 'it has no voice'}`);
            }
            break;
          }
          // The MIDI queue's record (LLP 1125 D5): a message to that output, not taken back, at `at` when given.
          case 'expect-midi': {
            const midi = (await s.state(undefined, undefined, false, false, { midi: 'all' })).midi;
            if (!midi) { failures.push(`${at}: the app keeps no MIDI queue (no sequence, no sendMIDI, exactMIDI or midimessage)`); break; }
            const hex = st.data.map((b) => b.toString(16).padStart(2, '0')).join(' '), said = `"${st.output}" ${hex}${st.at != null ? ` at ${st.at}` : ''}`;
            const found = midi.sent.some((m) => m.output === st.output && m.data === hex && m.state !== 'retracted' && (st.at == null || m.at === st.at));
            if (found !== st.present) {
              const of = midi.sent.filter((m) => m.output === st.output).slice(-8).map((m) => `#${m.id} ${m.data} at ${m.at} ${m.state}${m.by ? ` by ${m.by}` : ''}`);
              failures.push(`${at}: expected ${st.present ? 'a' : 'no'} message to ${said}; ${of.length ? `its messages: ${of.join('; ')}` : `nothing was queued for it (access ${midi.state}, outputs ${midi.outputs.map((o) => o.id).join(', ') || 'none'})`}`);
            }
            break;
          }
          // The media session the host reports (LLP 1098 D10): a field, the owner by its testId, or an offered action.
          case 'expect-mediasession': {
            const ms = (await s.state()).mediaSession;
            if (!ms) { failures.push(`${at}: this host reports no media session`); break; }
            if (st.action != null) {
              if (ms.actions.includes(st.action) !== st.present) await fail(`${at}: expected the media session ${st.present ? 'to offer' : 'not to offer'} "${st.action}"; it offers ${ms.actions.length ? ms.actions.join(', ') : 'nothing'}${ms.owner == null ? ' (no owner)' : ''}`);
              break;
            }
            const got = st.field === 'owner' ? (ms.owner == null ? null : ms.testId ?? `view ${ms.owner}`) : st.field === 'playbackState' ? ms.playbackState : ms.metadata?.[st.field] ?? null;
            if (got !== st.value) await fail(`${at}: mediasession ${st.field} is ${JSON.stringify(got)}, expected ${JSON.stringify(st.value)}`);
            break;
          }
          // A measured window (LLP 1146 D3): whole-tree `perf` reads around the block's steps, and a read of each
          // view the `expect perf` lines after it name by `testId`; the counts repeat only on the agent's clock.
          case 'perf': {
            if (timing === 'platform') throw new Error('a `perf` block counts work on the agent\'s clock; this run uses platform timing, under which the counts depend on the machine\'s speed');
            const named = [];
            for (const e of t.steps.slice(t.steps.indexOf(st) + 1)) { if (e.op === 'perf') break; if (e.op === 'expect-perf' && e.subject !== 'query') named.push(e.target); }
            const whole = await s.perf(), components = s.components?.(whole.plan) ?? new Set(whole.sites.map((x) => x.source?.component).filter(Boolean));
            const under = new Map();
            for (const name of new Set(named)) if (!components.has(name)) { try { under.set(name, await s.perf(name)); } catch { /* neither a component nor a view on screen: its expect says so */ } }
            for (const inner of st.steps) await runStep(inner, Infinity, `${t.name}: line ${inner.line}`);
            current = st.line;
            measured = { line: st.line, components, whole: perfDelta(whole, await s.perf(), { partial: true }), under: new Map() };
            for (const [name, before] of under) measured.under.set(name, perfDelta(before, await s.perf(name), { partial: true }));
            break;
          }
          case 'expect-perf': {
            // A child's resources are listed under each instance (LLP 1035.005.004 D8).
            const state = await s.state();
            const names = [...Object.keys(state.resources ?? {}), ...(state.owned ?? [])];
            const f = perfExpectation(measured, st, [...new Set(names)]);
            if (f) failures.push(`${at}: ${f}`);
            break;
          }
          // No failure the test did not arrange since launch or the last of these (LLP 1146 D4).
          case 'expect-no-failures': {
            const lines = await acrossVisited(async (label) => {
              const was = marks.get(label) ?? NO_FAILURES, now = await failureMark(s);
              marks.set(label, now);
              return inSession(label, unarranged(was, now, { refusals: refusalsIn(label), churn: churnLines((await peekLogs(s, was.journal).catch(() => null))?.lines) }));
            });
            if (lines.length) failures.push(`${at}: expected no failures the test did not arrange; ${lines.join('; ')}`);
            break;
          }
          case 'session': await s.use(st.label); visited.add(s.session); break;
          default: failures.push(`${at}: unknown step ${st.op}`);
        }
        if (closedAt == null) await mutationClock().advance(s, properties.length ? async (state, delta) => {
          if (delta || ['tap', 'type', 'clock', 'key', 'reload', 'presence', 'ticket', 'fold', 'rotate', 'session'].includes(st.op)) {
            await checkProperties(state, delta ? { ...st, op: 'clock', arg: '+' + delta } : st, n);
          } else held.set(s.session, state);
        } : undefined);
      };
      for (const [n, st] of (failures.length ? [] : t.steps).entries()) {
        const at = `${t.name}: line ${st.line}`;
        if (closedAt != null) { failures.push(`${at}: the window closed at line ${closedAt}, so nothing after it runs`); break; }
        try {
          await runStep(st, n, at);
          if (atStep && closedAt == null && (INPUTS.has(st.op) || st.op === 'reload')) {
            const next = await atStep(s, { name: t.name, line: st.line, op: st.op });
            if (next === 'done') done = true;
            if (next === 'stop' || next === 'done') break;
          }
        } catch (e) {
          failures.push(`${t.name}: line ${current}: ${e.message}`);
          break;
        }
      }
      if (closedAt == null && !failures.length) await checkPlatformViews();
      if (closedAt == null) { for (const prefix of [...armed.keys()]) await unfired(prefix); for (const src of [...armedSources.keys()]) await unfiredSource(src); }
      else {
        for (const [prefix, line] of armed) failures.push(`${t.name}: line ${line}: fail fetch ${JSON.stringify(prefix)} matched no fetch before the window closed at line ${closedAt}`);
        for (const [src, line] of armedSources) failures.push(`${t.name}: line ${line}: fail source ${JSON.stringify(src)} matched no source call before the window closed at line ${closedAt}`);
      }
      // What failed that the test did not arrange, and the requests it ended with in flight (LLP 1146 D4). Advice only.
      if (closedAt == null) try {
        for (const line of await acrossVisited(async (label) => inSession(label, unarranged(NO_FAILURES, await failureMark(s), { refusals: refusalsIn(label), churn: churnLines((await peekLogs(s, 0).catch(() => null))?.lines) })))) notes.push(`unarranged: ${line}`);
        const state = await s.state();
        const pending = (state.pending ?? []).filter((p) => !p.device && !p.held && !p.stream).map((p) => p.name);
        if (pending.length) notes.push(`ended with ${pending.length} request${pending.length === 1 ? '' : 's'} in flight (${pending.join(', ')}): a reply lands at a clock step, so what the test read last may not include it`);
      } catch { /* advice only */ }
      // The screen the test ended on against a fresh build (UIKit hosts); not under `verify`, whose end checks read it
      if (closedAt == null && !failures.length && !atEnd && ['ios', 'host-ios'].includes(host)) await compareWithFreshBuild(s, t.name, notes, failures);
      if (atEnd && closedAt == null) end = await atEnd(s, { name: t.name, index: n, size: facts.size, store, failures, reload: t.steps.some((st) => st.op === 'reload'), seeded: stored.length > 0, launch: { ...launchFacts({ ...facts, epoch: first, env: env ?? {} }, host), media: { ...media }, permissions: { ...permissions } }, reached: await reached(), typed: [...typed], touched: [...touched], expectedRefusals: [...expectedRefusals], ...(s.host === 'web' ? { restart: async () => { await reload(); await data(); } } : {}) }).catch((e) => ({ error: e.message }));
      // A failed test shows what the data module logged, the last lines of it (sb4 farm wave 7, E1: 093 rendered
      // values into the view to see them; `logs` had them all along). Advice only.
      if (failures.length && closedAt == null) try {
        const state = await s.state();
        const mutations = new Map(Object.entries(state.mutationFailures ?? {}).map(([name, failure]) => [name, `${failure.code}: ${failure.message}`]));
        const refusal = rosterRefusalNote(reset, schema, mutations.size ? mutations : refusedReplies((await peekLogs(s, 0))?.lines));
        if (refusal) notes.push(refusal);
        const logs = await Promise.race([s.logs(), new Promise((done) => setTimeout(() => done(null), 3000))]);
        const said = (logs?.host ?? []).filter((l) => /^console\.\w+: /.test(l));
        if (said.length) notes.push(`the data module logged${said.length > 8 ? ` (the last 8 of ${said.length})` : ''}: ${said.slice(-8).join(' | ')}`);
      } catch { /* advice only */ }
    } finally {
      if (apk && !end?.keep && closedAt == null) await s.op({ op: 'clean_store', appId: id, store }).catch(() => {});
      // A window the test closed took its session (on macOS, the app) with it: nothing is left to close but the carrier.
      await s.close().catch((e) => { if (closedAt == null) throw e; });
    }
    try { running?.check(); } catch (e) { failures.push(`${t.name}: ${e.message}`); }
    if (failures.length && !reset) shared.forEach((o, i) => { if (heads[i] > 0 && atStart[i] != null) notes.push(sharedBackendNote(o, atStart[i], heads[i] - atStart[i])); });
    landed({ name: t.name, index: n, ...(facts.platform ? { platform: facts.platform } : {}), failures, notes, ...(shots.length ? { shots } : {}), ...(end ? { end } : {}), ...(end?.keep ? { store } : {}) });
    if (base && !end?.keep) rmSync(resolve(base, store), { recursive: true, force: true });
    else if (!base && !end?.keep) cleanRemoteStore({ host, appId: id, store, env: launched, udid: s.carrier?.udid, serial: s.carrier?.serial, apk });
  }
  const failed = results.filter((r) => r.failures.length).length, skipped = results.filter((r) => r.skipped).length;
  if (properties.length) console.error(`properties on ${host}: ${propertyChecks} always line checks at boot, after authored inputs, reloads and clocks; ${propertyFalse} false${propertyChecks ? '' : '; not exercised'}`);
  return { passed: results.length - failed - skipped, failed, skipped, results };
}

/** The same persistence/fault behavior as an authored test's web reload. A native drive is one launch, so the
 * refusal names what proves a relaunch there: the next drive. */
export async function reloadWeb(s) {
  if (s.host!=='web') throw new Error(`reload in an interactive drive supports web; on ${s.host} each drive is a new launch, so run a second drive to see a relaunch${s.keptStore ? ` (it opens on the store \`${s.keptStore}\` this one kept)` : ''}, and an authored test's \`reload\` relaunches the host`);
  const state=await s.state(), background=state.background;
  if (background && background.queued+background.inFlight) {
    const result=await s.clock('data');
    if (result.settled===false) throw new Error('reload: pending storage did not settle');
  }
  const now=await s.state();
  await s.carrier.reset({keep:true, failFetch: now.faults ? faultSpecOf(now.faults) : undefined});
  // The carrier released the contact; the new document has none.
  s.now=0; s.contact=null; resetLogs(s);
  return {reloaded:true};
}

export { driverCapabilities } from './help.mjs';

/** One millisecond per source mutation request, counted once across data continuations.
 * Action arguments retain their atomic snapshot; the next action sees the advanced clock. */
export function testMutationClock() {
  let cursor=0, state;
  return {
    get state() { return state; },
    reset() { cursor=0; state=undefined; },
    async advance(s, observe) {
      let total=0, delta=0;
      for(let round=0;round<=16;round++) {
        state=await s.state();
        if (observe) await observe(state, delta);
        const requests=state.mutationRequests;
        if (!Number.isSafeInteger(requests) || requests<cursor) throw new Error('test clock: driver did not return a monotonic mutation request count');
        const mutations=requests-cursor;
        cursor=requests;
        if (!mutations) return total;
        if (round === 16) throw new Error('test clock: mutations kept issuing requests across 16 automatic clock steps');
        total+=mutations;
        delta=mutations;
        await s.clock('+'+mutations);
      }
    },
  };
}
