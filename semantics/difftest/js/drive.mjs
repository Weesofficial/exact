// The web JS target's half of a differential run (`difftest --js`): each
// case's program compiled by `exact-web-js` (host/web-js, LLP 1071), the
// module bundled with its runtime and run headless under Bun, in a fresh VM
// context per case over the render DOM (host/web-js/dom.js) given event
// listeners, its data sources answered synchronously from the runner's
// oracle transcript, and its state printed as `Contract.Observe` prints it
// (semantics/Contract/Observe.lean).
//
//   bun semantics/difftest/js/drive.mjs <batch.json>
//
// The batch: { compiler, work, cases: [{ file, events, hostSources: [name…], launchAnswers?: [name…],
// answers: [[revision, source, [arg…], answer]…], facts: {resource: value} }] }, every
// number as {"$": "<16 hex digits of IEEE bits>"}. Prints one JSON line per
// case: {lines} (the observation), {outside} (exact-web-js refused the
// program: outside the JS target) or {error} (the driver failed).
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';
import { createCSS, createDocument } from '../../../host/web-js/dom.js';
import { bundleHostModule, driverRuntime, localImports } from '../../../host/web-js/glue.mjs';
import { stageHostHelpers } from '../../../host/web/tests/stand-ins.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const webJs = resolve(root, 'host/web-js');

// ---------------------------------------------------------------- values
const bits = new DataView(new ArrayBuffer(8));
const hex = n => { bits.setFloat64(0, n); return bits.getBigUint64(0).toString(16).padStart(16, '0'); };
const fromHex = h => { bits.setBigUint64(0, BigInt('0x' + h)); return bits.getFloat64(0); };
/** A batch value (numbers as their bits) as a runtime value. */
const decode = v => v === null || typeof v !== 'object' ? v : Array.isArray(v) ? v.map(decode) : fromHex(v.$);
/** A runtime value's key, numbers by their bits, NaN canonical (the oracle's `canonical`):
 * the runner's NaN and the module's may differ in sign. */
const key = v => typeof v === 'number' ? number(v) : Array.isArray(v) ? '[' + v.map(key).join(',') + ']' : JSON.stringify(v ?? null);
const quote = s => '"' + [...s].map(c => c === '"' ? '\\"' : c === '\\' ? '\\\\' : c === '\n' ? '\\n' : c === '\r' ? '\\r' : c === '\t' ? '\\t'
  : c.codePointAt(0) < 0x20 ? '\\u00' + c.codePointAt(0).toString(16).padStart(2, '0') : c).join('') + '"';
const number = n => 'n' + (n !== n ? '7ff8000000000000' : hex(n));
/** A runtime value as the observation prints it, by its type as names.js
 * `types` gives it (`"n" "b" "s" "u"`, `["?", T]`, `["[", T]`, a record
 * `{field: T}`): lists and records are arrays, unit and `none` null,
 * `some(v)` v. */
function typed(v, t) {
  if (t === '*') return untyped(v);
  if (t === 'u') return v == null ? '()' : `?${untyped(v)}`;
  if (typeof t === 'string') return untyped(v);
  if (Array.isArray(t) && t[0] === '?') return v == null ? 'none' : `some(${typed(v, t[1])})`;
  if (Array.isArray(t) && t[0] === '#') return Array.isArray(v) && v.length === t[1].length ? `[${v.map((x, k) => typed(x, t[1][k])).join(',')}]` : `?${untyped(v)}`;
  if (Array.isArray(t)) return Array.isArray(v) ? `[${v.map(x => typed(x, t[1])).join(',')}]` : `?${untyped(v)}`;
  const fields = Object.values(t);
  return Array.isArray(v) && v.length === fields.length ? `{${fields.map((ft, k) => typed(v[k], ft)).join(',')}}` : `?${untyped(v)}`;
}
/** A value with no type to read it by (a command's argument): null is `none`. */
const untyped = v => typeof v === 'number' ? number(v) : typeof v === 'string' ? quote(v) : typeof v === 'boolean' ? String(v)
  : v == null ? 'none' : Array.isArray(v) ? `[${v.map(untyped).join(',')}]` : `?${String(v)}`;

// ---------------------------------------------------------------- the DOM
// dom.js renders pages; a drive also needs listeners and the few element
// reads rt.js's handlers make.
const probe = createDocument();
const ElementProto = Object.getPrototypeOf(probe.createElement('div'));
const NodeProto = Object.getPrototypeOf(ElementProto);
const captureListener = options => options === true || options?.capture === true;
Object.assign(NodeProto, {
  addEventListener(type, f, options) {
    const table = captureListener(options) ? (this.$captures ??= {}) : (this.$listeners ??= {});
    (table[type] ??= []).push(f);
  },
  removeEventListener(type, f, options) {
    const listeners = (captureListener(options) ? this.$captures : this.$listeners)?.[type];
    if (listeners?.includes(f)) listeners.splice(listeners.indexOf(f), 1);
  },
  contains(n) { for (; n; n = n.parentNode) if (n === this) return true; return false; },
  getRootNode() { let n = this; while (n.parentNode) n = n.parentNode; return n; },
  getElementsByClassName(names) {
    const classes = names.split(/\s+/).filter(Boolean), found = [];
    const walk = n => { for (const c of n.childNodes) { if (c.nodeType === 1 && classes.every(k => c.classList.contains(k))) found.push(c); walk(c); } };
    walk(this); return found;
  },
});
Object.defineProperty(NodeProto, 'ownerDocument', {
  get() { const r = this.getRootNode(); return r.nodeType === 9 ? r : null; },
  configurable: true,
});
Object.defineProperties(ElementProto, {
  type: { get() { return this.getAttribute('type') ?? ''; }, configurable: true },
  children: { get() { return this.childNodes.filter(c => c.nodeType === 1); }, configurable: true },
  parentElement: { get() { return this.parentNode?.nodeType === 1 ? this.parentNode : null; }, configurable: true },
});
Object.assign(ElementProto, {
  querySelectorAll(sel) { return this.getElementsByTagName('*').filter(el => el.matches(sel)); },
  closest(sel) { for (let e = this; e; e = e.parentElement) if (e.matches(sel)) return e; return null; },
  focus() {}, blur() {}, click() {}, scrollTo() {},
  getBoundingClientRect() { return { x: 0, y: 0, width: 0, height: 0, top: 0, right: 0, bottom: 0, left: 0 }; },
  getClientRects() { return []; },
});
// A `<style>`'s sheet, as much as lower.js's arms sheet uses: each rule one nested
// rule's declarations, kept unread, since a drive observes no style.
const Declarations = probe.createElement('i').style.constructor;
Object.defineProperty(ElementProto, 'sheet', {
  get() {
    if (this.localName !== 'style') return undefined;
    return this.$sheet ??= {
      cssRules: [],
      insertRule(_, at) { this.cssRules.splice(at, 0, { cssRules: [{ style: new Declarations() }] }); return at; },
      deleteRule(at) { this.cssRules.splice(at, 1); },
    };
  },
  configurable: true,
});
// A date, time or datetime-local input holds HTML's value format, within its
// `min` and `max` compared as the times they name, or nothing: the runner's
// checks (runner/src/runner/control.rs `control_payload`) on the kernel's
// parse (kernel/src/control.rs `date_value`), in milliseconds as a BigInt.
const twoDigits = (s, below) => /^\d\d$/.test(s) && Number(s) < below ? BigInt(s) : null;
function dateValue(s) {
  const m = /^(\d{4,})-(\d\d)-(\d\d)$/.exec(s);
  // The year is a u32 there, and never 0.
  if (!m || Number(m[1]) > 0xffffffff || Number(m[1]) === 0) return null;
  const y = BigInt(m[1]), month = Number(m[2]), day = Number(m[3]);
  const leap = y % 4n === 0n && (y % 100n !== 0n || y % 400n === 0n);
  const lengths = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  if (month < 1 || month > 12 || day < 1 || day > lengths[month - 1]) return null;
  const years = y - 1n, before = lengths.slice(0, month - 1).reduce((a, b) => a + b, 0) + day - 1;
  // 719162 days precede 1970-01-01 in the proleptic Gregorian calendar.
  return (365n * years + years / 4n - years / 100n + years / 400n + BigInt(before) - 719162n) * 86400000n;
}
function timeValue(s) {
  const [hh, mm, sec, ...rest] = s.split(':');
  const h = twoDigits(hh, 24), m = mm === undefined ? null : twoDigits(mm, 60);
  if (h === null || m === null || rest.length) return null;
  let seconds = 0n;
  if (sec !== undefined) {
    const dot = sec.indexOf('.'), whole = twoDigits(dot < 0 ? sec : sec.slice(0, dot), 60), fraction = dot < 0 ? '' : sec.slice(dot + 1);
    if (whole === null || (dot >= 0 && !/^\d{1,3}$/.test(fraction))) return null;
    seconds = whole * 1000n + BigInt((fraction || '0').padEnd(3, '0'));
  }
  return (h * 60n + m) * 60000n + seconds;
}
const VALUES = {
  date: dateValue,
  time: timeValue,
  'datetime-local': s => { const at = s.search(/[T ]/); if (at < 0) return null; const d = dateValue(s.slice(0, at)), t = timeValue(s.slice(at + 1)); return d === null || t === null ? null : d + t; },
};
function datetime(e, text) {
  const kind = e.localName === 'input' && e.type.toLowerCase(), value = VALUES[kind];
  if (!value || text === '') return true;
  const n = value(text);
  if (n === null) return false;
  const bound = k => { const b = e.getAttribute(k); return b == null ? null : value(b); };
  const lo = bound('min'), hi = bound('max');
  // HTML's time domain wraps at midnight.
  if (kind === 'time' && lo !== null && hi !== null && lo > hi) return !(n < lo && n > hi);
  return !(lo !== null && n < lo) && !(hi !== null && n > hi);
}
function fireKey(target, type, key) {
  const path = [];
  for (let e = target; e; e = e.parentNode) path.push(e);
  const event = {
    ...key, type, target, defaultPrevented: false, composedPath: () => path,
    preventDefault() { this.defaultPrevented = true; },
    stopPropagation() { this.$stopped = true; },
  };
  for (const capture of [true, false]) {
    for (const e of capture ? [...path].reverse() : path) {
      event.currentTarget = e;
      for (const f of [...((capture ? e.$captures : e.$listeners)?.[type] ?? [])]) f(event);
      if (event.$stopped) return;
    }
  }
}
const fire = (e, type) => { for (const f of [...(e.$listeners?.[type] ?? [])]) f({ type, target: e, currentTarget: e, composedPath() { const path = []; for (let n = e; n; n = n.parentNode) path.push(n); return path; }, stopPropagation() {}, preventDefault() {}, key: '' }); };

// ---------------------------------------------------------------- the runtime
// Every file the bundle may reach, as host/web-js/build.mjs lays them out.
async function runtime(dir) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const f of driverRuntime(root)) {
    if (f.startsWith('host/web/navigation/') || ['host/web/navigation.js', 'host/web/grant-admission.js'].includes(f)) continue;
    if (f.startsWith('host/web-js/')) writeFileSync(resolve(dir, basename(f)), localImports(readFileSync(resolve(root, f), 'utf8')));
    else cpSync(resolve(root, f), resolve(dir, basename(f)));
  }
  stageHostHelpers(dir);
  writeFileSync(resolve(dir, 'navigation.js'), await bundleHostModule(root, 'navigation.js', { grants: true }));
  writeFileSync(resolve(dir, 'grant-admission.js'), await bundleHostModule(root, 'grant-admission.js'));
  // `sin` and `cos` answer the runner's bits (`trig` below), not `Math`'s.
  const roster = resolve(dir, 'roster.js'), engine = 'export const x_sin = Math.sin, x_cos = Math.cos;';
  const text = readFileSync(roster, 'utf8');
  if (!text.includes(engine)) throw new Error(`roster.js no longer has \`${engine}\``);
  writeFileSync(roster, text.replace(engine, 'export const x_sin = x => globalThis.__trig.sin(x), x_cos = x => globalThis.__trig.cos(x);'));
  writeFileSync(resolve(dir, 'draw.js'), 'export const drawer = null;\n');
  writeFileSync(resolve(dir, 'path2d.js'), 'export const browserPath2D = globalThis.Path2D;\n');
  writeFileSync(resolve(dir, 'admission-data.js'), "import {createGrantSet} from './admission.js';export const tsGrantSet=createGrantSet(''),rustGrantSet=createGrantSet('');\n");
}

/** The bundle's entry for the program just compiled into `dir`: its voice
 * table installed when the compiler flags one, as host/web-js/build.mjs's
 * `main.js` does, so a sequence (transport.js) has the table to play into. */
function entry(dir) {
  const flag = resolve(dir, 'sounds.flag');
  writeFileSync(resolve(dir, 'entry.js'), [
    "import app from './app.js';",
    ...(existsSync(flag) ? [`import { install as sounds } from './sounds.js'; sounds(${readFileSync(flag, 'utf8')});`] : []),
    "import names, { types } from './names.js';",
    "import { data, journal, clock, advance, advanceBeforeInput, Hosts, inflight, Mutations, Sounds, Resources, sourceChanged, commit } from './rt.js';",
    'globalThis.__drive = { app, names, types, data, journal, clock, advance, advanceBeforeInput, Hosts, inflight, Mutations, Sounds, Resources, sourceChanged, commit };',
  ].join('\n'));
}

/** Compile and bundle one program; the bundle's text, or {outside}. */
async function build(compiler, dir, file) {
  for (const f of ['app.js', 'names.js']) rmSync(resolve(dir, f), { force: true });
  const c = spawnSync(compiler, ['js', file, '-o', dir], { encoding: 'utf8' });
  if (c.status !== 0) return { outside: (c.stderr || c.stdout || `exit ${c.status}`).trim() };
  // Each native extension's chunk, which the module's loaders import: here
  // without a web implementation, as build.mjs writes one that has none.
  const modules = resolve(dir, 'modules.flag');
  for (const extension of existsSync(modules) ? Object.keys(JSON.parse(readFileSync(modules, 'utf8')).extensions) : []) {
    writeFileSync(resolve(dir, `ext-${extension}.js`), 'export const implementation = null;\n');
  }
  entry(dir);
  // A failed bundle throws an AggregateError whose message is only "Bundle failed": its causes are its `errors`.
  const r = await Bun.build({ entrypoints: [resolve(dir, 'entry.js')], format: 'iife', target: 'browser', define: { 'import.meta.url': '"http://difftest.invalid/app.js"', 'import.meta.exactPageAdmits': 'undefined' } })
    .catch(e => { throw new Error((e.errors ?? [e]).map(String).join('\n')); });
  if (!r.success) throw new Error(r.logs.map(String).join('\n'));
  const cssPath = resolve(dir, 'app.css');
  return { code: await r.outputs[0].text(), css: existsSync(cssPath) ? readFileSync(cssPath, 'utf8') : '' };
}

// ---------------------------------------------------------------- one case
async function drive(code, c, hostSources, css = '') {
  const document = createDocument(css);
  const hiddenClasses = new Set();
  for (const rule of css.matchAll(/\.([\w-]+)\{([^}]+)\}/g)) {
    if (/(?:^|;)display:none(?:;|$)/.test(rule[2])) hiddenClasses.add(rule[1]);
  }
  // The page's storage: the device's store at launch (LLP 1116 D5), which
  // persist.js reads as a slot is made and writes after each commit.
  const storage = windowScoped => {
    const kept = new Map(Object.entries(c.stored ?? {}).filter(([key]) => key.startsWith('exact.state.#window.') === windowScoped));
    return {
      get length() { return kept.size; }, key: i => [...kept.keys()][i] ?? null,
      getItem: k => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, String(v)), removeItem: k => kept.delete(k),
    };
  };
  const localStorage = storage(false), sessionStorage = storage(true);
  const search = c.platform ? `?agent&platform=${encodeURIComponent(c.platform)}` : '?agent';
  const ctx = vm.createContext({
    // Agent mode owns the clock without prerender's eager tab construction.
    document, location: { pathname: '/', search, href: `http://difftest.invalid/${search}`, origin: 'http://difftest.invalid' },
    history: { replaceState() {}, pushState() {}, go() {}, state: null }, localStorage, sessionStorage,
    addEventListener() {}, removeEventListener() {}, navigator: {},
    // Default viewport and CSS globals matching render.mjs / runner/src/viewport.rs.
    innerWidth: 390, innerHeight: 844, devicePixelRatio: 1, CSS: createCSS(),
    Node: { ELEMENT_NODE: 1, TEXT_NODE: 3, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_FRAGMENT_NODE: 11,
      DOCUMENT_POSITION_DISCONNECTED: 1, DOCUMENT_POSITION_PRECEDING: 2, DOCUMENT_POSITION_FOLLOWING: 4,
      DOCUMENT_POSITION_CONTAINS: 8, DOCUMENT_POSITION_CONTAINED_BY: 16, DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC: 32 },
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }),
    getComputedStyle: el => {
      const display = el?.style?.getPropertyValue('display') || (el?.classList?.some(k => hiddenClasses.has(k)) ? 'none' : '');
      return { getPropertyValue: k => k === 'display' ? display : (el?.style?.getPropertyValue(k) ?? ''), display };
    },
    // No network replies land in a drive: declared fetch requests stay pending, as the runner leaves unanswered RequestOuts pending.
    setTimeout, clearTimeout, queueMicrotask, performance, structuredClone, console: quiet, fetch: () => new Promise(() => {}), URL, URLSearchParams, TextEncoder, TextDecoder, Headers, Request, Response, AbortController, AbortSignal,
    Event: class {}, CustomEvent: class {},
    // No browser layout runs here; symbol projection's observer has nothing to report.
    MutationObserver: class { observe() {} disconnect() {} },
    // The render DOM has one element class: the runtime's `instanceof HTML…Element` is a tag check here.
    ...Object.fromEntries([['HTMLInputElement', 'input'], ['HTMLTextAreaElement', 'textarea'], ['HTMLSelectElement', 'select'], ['HTMLOptionElement', 'option'],
      ['HTMLButtonElement', 'button'], ['HTMLIFrameElement', 'iframe']].map(([name, tag]) => [name, { [Symbol.hasInstance]: el => el?.localName === tag }])),
  });
  ctx.globalThis = ctx; ctx.self = ctx; ctx.window = ctx;
  // The JS target's `sin` and `cos` are the engine's `Math.sin` and
  // `Math.cos`, held to the runner's libm by value, not by bits (LLP 1003 §7).
  // Here they answer the runner's bits for each input the harness computed
  // (`c.trig`, by `sin:`/`cos:` and the input's bits); an input it has not
  // computed yet is asked for (`asked`) and the case is driven again.
  const trig = new Map(Object.entries(c.trig ?? {})), asked = new Set();
  const answer = (f, x) => {
    const k = `${f}:${hex(x)}`;
    if (trig.has(k)) return fromHex(trig.get(k));
    asked.add(k);
    return Math[f](x);
  };
  ctx.__trig = { sin: x => answer('sin', x), cos: x => answer('cos', x) };
  vm.runInContext(code, ctx, { filename: 'app.js' });
  const { app, names, types, data, journal, clock, advance, advanceBeforeInput, Hosts, Mutations, Sounds, Resources, sourceChanged, commit } = ctx.__drive;
  const notes = [];
  // The runner's transcript answers every call; one it never made is a divergence.
  const revisions = new Map((c.launchAnswers ?? []).map(source => [source, 0]));
  const answerKey = (revision, source, args) => JSON.stringify([revision, source, key(args)]);
  const answers = new Map(c.answers.map(([revision, source, args, answer]) => [answerKey(revision, source, decode(args)), answer]));
  const unanswered = (source, args) => {
    notes.push(`# js: the oracle has no answer for ${source}${key(args)}`);
    const e = new Error(`the oracle has no answer for ${source}`); e.refuse = true; throw e;
  };
  data.answer = (source, args) => {
    const k = answerKey(revisions.get(source) ?? 0, source, args);
    return answers.has(k) ? { v: decode(answers.get(k)) } : unanswered(source, args);
  };
  // The host's facts (viewport, page, time…) as the runner answered them at
  // boot: the module's own readers of the page (facts.js) assign in vain.
  data.reserved = {};
  for (const s of new Set(hostSources)) {
    const f = (source, args, name) => revisions.has(source) ? data.answer(source, args).v
      : name in c.facts ? decode(c.facts[name]) : unanswered(source, args);
    Object.defineProperty(data.reserved, s, { get: () => f, set() {}, enumerable: true });
  }
  // Every command, in order: the runtime's own and any it does not carry.
  let commands = [];
  const record = name => (...args) => { commands.push([name, args]); };
  // A keyboard command acts on the event currently being delivered as well as appearing in the trace.
  const eventCommand = name => name === 'stopPropagation' || name === 'preventDefault';
  const recording = (name, f) => {
    const log = record(name);
    return eventCommand(name) ? (...args) => { log(...args); return f(...args); } : log;
  };
  for (const k of Object.keys(Hosts)) Hosts[k] = recording(k, Hosts[k]);
  // `setMode` is the runtime's own, as the runner's (LLP 1121 D5): no host is
  // told, and the window's mode selects presentation, which no line shows.
  Hosts.setMode = () => {};
  // So is the row form of `scrollIntoView`, seven arguments (list.js; LLP
  // 1070.000 §12–13); an element's, four, is a host's (`hostCommands` in the
  // Lean semantics).
  const rowScroll = (name, args) => name === 'scrollIntoView' && args.length === 7;
  const toldScroll = record('scrollIntoView');
  Hosts.scrollIntoView = (...args) => { if (!rowScroll('scrollIntoView', args)) toldScroll(...args); };
  // The voice table's commands are the runtime's own (rt.js `Sounds.own`): they reach `Sounds.apply`
  // with the commit's whole command list, in order, not `Hosts`. Record the list as the runner does:
  // the host commands just recorded from it are replaced by the whole of it.
  let applySounds = Sounds.apply;
  Object.defineProperty(Sounds, 'apply', {
    configurable: true,
    get: () => cmds => {
      // `setMode` and a row's `scrollIntoView` were never recorded (above), and the runner tells no host of them.
      const shown = cmds.filter(([name, args]) => name !== 'setMode' && !rowScroll(name, args));
      if (shown.some(([name]) => Sounds.own.has(name))) {
        const hosts = shown.filter(([name]) => !Sounds.own.has(name)).length;
        commands.splice(commands.length - hosts, hosts, ...shown);
      }
      return applySounds?.(cmds);
    },
    set: f => { applySounds = f; },
  });
  Object.setPrototypeOf(Hosts, new Proxy({}, {
    get: (_, name) => typeof name === 'string' ? record(name) : undefined,
    set: (_, name, f) => {
      if (eventCommand(name)) Object.defineProperty(Hosts, name, { value: recording(name, f), configurable: true, writable: true });
      return true;
    },
  }));

  const out = ['== boot'];
  const mark = () => journal.start + journal.length;
  const since = at => journal.slice(Math.max(0, at - journal.start));
  const outcome = lines => lines.some(l => /\bpoisoned\b/.test(l)) ? 'poisoned'
    : lines.some(l => /^t=\S+ refused (?!reply |message )/.test(l)) ? 'refused' : 'ok';
  const settle = async () => { await new Promise(r => setTimeout(r, 0)); };
  let state;
  const before = mark();
  try { state = app(); } catch (e) {
    out.push(/poison/.test(e.message) ? 'outcome poisoned' : 'outcome refused', `# ${e.message}`);
    return { lines: [...out, ...notes], asked: [...asked] };
  }
  await settle();
  const booted = outcome(since(before)) === 'poisoned' ? 'poisoned' : 'ok';
  out.push(`outcome ${booted}`);
  if (booted === 'poisoned') return { lines: [...out, ...notes], asked: [...asked] };
  const root = document.root;
  // Elements in preorder, omitting virtualized data rows and retaining fixed children, as observe.rs does.
  // list.js attaches its collection as `$list`, regardless of the author's role.
  // A grouped list (`list appearance="auto"`) scrolls too but builds every row.
  const walk = (e, f, windowed) => { for (const k of e.childNodes) if (k.nodeType === 1) {
    f(k);
    if (windowed && windowedList(k)) {
      if (k.$list.fixed) {
        const { a, b } = k.$list.fixed;
        let fixed = true;
        for (const child of k.childNodes) {
          if (child === a) { fixed = false; continue; }
          if (child === b) { fixed = true; continue; }
          if (fixed && child.nodeType === 1) { f(child); walk(child, f, windowed); }
        }
      }
    } else walk(k, f, windowed);
  } };
  const windowedList = e => !!e.$list;
  const find = id => { let hit = null; walk(root, e => { if (!hit && e.getAttribute('data-testid') === id) hit = e; }, false); return hit; };
  // What the store keeps for a persisted state, read back by its slot's type
  // (persist.js's text: a non-finite number as its name).
  const revive = (v, t) => t === 'n' && typeof v === 'string' ? Number(v) : Array.isArray(t) && t[0] === '?' ? (v === null ? null : revive(v, t[1]))
    : Array.isArray(t) && Array.isArray(v) ? v.map(x => revive(x, t[1])) : v;
  const storeLines = () => {
    for (const [name, windowScoped] of c.persisted ?? []) {
      const i = names[0].indexOf(name);
      const text = windowScoped ? sessionStorage.getItem('exact.state.#window.' + name) : localStorage.getItem('exact.state.' + name);
      let shown = '-';
      try { if (text != null) shown = typed(revive(JSON.parse(text), types[0][i]), types[0][i]); } catch {}
      out.push(`store ${name} ${shown}`);
    }
  };
  let stepIndex = 0;
  const observe = () => {
    names.forEach((group, g) => {
      if (g === 1) storeLines(); // after the slots, as observe.rs writes them
      group.forEach((name, i) => {
        // The locale and format slots (`#locale`, `#format`) are no root slots
        // the runner shows.
        if (name.startsWith('#')) return;
        let v;
        try { v = state[g][i](); } catch (e) { notes.push(`# js: ${['slot', 'derive', 'resource'][g]} ${name}: ${e.message}`); return; }
        out.push(`${['slot', 'derive', 'resource'][g]} ${name} ${typed(v, types[g][i])}`);
      });
    });
    // Each queue's waiting sends (LLP 1092 D12), in declaration order, as observe.rs writes them.
    for (const m of Mutations) if (m.queue) out.push(`queued ${m.name} ${m.wait?.length ?? 0}`);
    const stepCommands = c.commandTypes?.[stepIndex++] ?? [];
    commands.forEach(([name, args], idx) => {
      const spec = stepCommands[idx];
      const argTypes = spec && spec[0] === name && spec[1].length === args.length ? spec[1] : null;
      out.push(`command ${name}${args.map((a, k) => ' ' + (argTypes ? typed(a, argTypes[k]) : untyped(a))).join('')}`);
    });
    commands = [];
    walk(root, e => {
      const id = e.getAttribute('data-testid');
      if (id == null) return;
      // A text, or an option (its label is its text, as agent.js reads it).
      const svgText = (e.localName === 'text' || e.localName === 'tspan') && !e.childElementCount;
      // A paragraph of inline runs has no text of its own: its runs carry it (agent.js `record`, `run`).
      const run = e.parentElement?.hasAttribute('data-exact-text') && e.parentElement.getAttribute('markup') !== 'markdown';
      // A live `time`'s text is a host presentation the runner's observation leaves out (observe.rs).
      const liveTime = e.localName === 'time' && e.hasAttribute('datetime');
      // A paragraph of inline runs has no text of its own: its runs carry it (agent.js `record`, `run`),
      // including when every run region is currently empty (its region anchors are comment nodes).
      const hasRuns = e.childElementCount > 0 || (e.$unset === undefined && !e.textContent && e.childNodes.some(c => c.nodeType === 8));
      const text = !liveTime && (e.hasAttribute('data-exact-text') || e.localName === 'option' || svgText || run) && (e.$source != null || !hasRuns)
        ? (e.$unset ? '-' : quote(e.$source ?? e.textContent)) : '-';
      out.push(`view ${quote(id)} ${text}`);
    }, true);
  };
  observe();
  for (const ev of c.events) {
    const at = mark();
    let refused = false;
    if (ev.tap !== undefined) {
      out.push(`== tap ${quote(ev.tap)}`);
      const e = find(ev.tap);
      // The runner dispatches even a disabled control; a browser cannot
      // deliver that press, so it is outside this host comparison.
      if (e?.hasAttribute('disabled')) return { outside: 'a press on a disabled control: the runner dispatches it, the browser does not' };
      if (!e || !e.$listeners?.click?.length) refused = true; else fire(e, 'click');
    } else if (ev.key !== undefined) {
      out.push(`== ${ev.label}`);
      const e = find(ev.target);
      if (!e) refused = true;
      else {
        if (advanceBeforeInput(clock.now, false)) {
          return { outside: 'change tasks keep the key pending at the timer fire limit' };
        }
        const down = e.isConnected ? e : root.firstElementChild;
        if (down) fireKey(down, 'keydown', ev.key[0]);
        const release = e.isConnected ? e : root.firstElementChild;
        if (release) fireKey(release, 'keyup', ev.key[1]);
      }
    } else if (ev.type !== undefined) {
      const [id, text] = ev.type;
      out.push(`== type ${quote(id)} ${quote(text)}`);
      const e = find(id);
      // What a browser can deliver, as the runner holds a host to it
      // (runner/src/runner/control.rs): a select reports one of its enabled
      // options, a checkbox no text, and a radio its own value: its `value`
      // attribute, else "on" (HTML, "the input element"). An option's value
      // is its `value` attribute, else its text with HTML's ASCII whitespace
      // stripped and collapsed (HTML, "the option element"; kernel
      // `option_label`): a nonbreaking space stays.
      const options = e?.localName === 'select' ? e.getElementsByTagName('option') : null;
      const optionValue = o => o.getAttribute('value') ?? o.textContent.split(/[\t\n\f\r ]+/).filter(Boolean).join(' ');
      const kind = e?.type.toLowerCase();
      const deliverable = e && kind !== 'checkbox' && (kind !== 'radio' || text === (e.getAttribute('value') ?? 'on')) && datetime(e, text)
        && (!options || options.some(o => !o.hasAttribute('disabled') && optionValue(o) === text));
      const event = e?.$listeners?.input?.length ? 'input' : 'change';
      if (!deliverable || !e.$listeners?.[event]?.length) refused = true; else { e.value = text; fire(e, event); }
    } else if (ev.answer !== undefined) {
      out.push(`== ${ev.label}`);
      revisions.set(ev.answer, (revisions.get(ev.answer) ?? 0) + 1);
      const readers = Resources.filter(r => !r.gone && r.source === ev.answer);
      if (readers.length) commit(() => { for (const r of readers) sourceChanged(r, ev.answer); }, 'changed');
    } else if (ev.land) {
      out.push('== land');
      advance(clock.now, false, undefined, false);
    } else {
      const ms = fromHex(ev.clock.$);
      out.push(`== clock +${String(ms)}`);
      advance(clock.now + ms);
    }
    await settle();
    const o = refused ? 'refused' : outcome(since(at));
    out.push(`outcome ${o}`);
    if (o !== 'ok') out.push(...since(at).map(l => `# ${l}`));
    if (o === 'poisoned') break;
    observe();
  }
  return { lines: [...out, ...notes], asked: [...asked] };
}

// A loaded piece the drive does not carry (the Markdown wasm, a fetch)
// fails after its case: never the process.
process.on('unhandledRejection', () => {});
const quiet = process.env.DIFFTEST_JS_DEBUG ? console : { ...console, error() {}, warn() {} };
const batch = JSON.parse(readFileSync(process.argv[2], 'utf8'));
await runtime(batch.work);
for (const c of batch.cases) {
  let result;
  try {
    const b = await build(batch.compiler, batch.work, c.file);
    result = b.outside !== undefined ? b : await drive(b.code, c, c.hostSources, b.css);
  } catch (e) { result = { error: String(e?.stack ?? e) }; }
  process.stdout.write(JSON.stringify(result) + '\n');
}
