// The runner's reserved sources on the JS target, each answered before the
// app's (`data.reserved`, as the entry answers `exactTime`) by the declared
// fields' names, and re-answered in one commit when the fact changes.
// Imported by an app's module only for the sources its plan declares.
// - `exactViewport` (LLP 1039 D1–D4, 1061 D4; runner/src/viewport.rs): the
//   page's own readings (`navigation.js`), on every resize (glue.js
//   `mediaChanged`).
// - `exactPage` (LLP 1069.000 D2; runner/src/page.rs): visibility, online,
//   share sheet, pickers, focus, from the web host's own `pageReporter`;
//   under the agent the drive's (`prefer page`).
// - `exactDelivery` (LLP 1030 D7; runner/src/delivery.rs): what the build
//   baked; a JS build links no update store, so nothing is ever staged.
// - `exactSurface` (LLP 1047 D3; runner/src/surface_record.rs): a GPU
//   surface's published record, decoded against each reader's shape.
import { data, Resources, commit, R, Refusal, Kept, say, Sounds } from "./rt.js";
import * as rt from "./rt.js";
import { environment, screenOrientation, keyboardInset, onKeyboard, displayMode, preferences, UPDATES, updateCode, onPreferences, pageReporter, fold, foldEnv, onFold, preferFold, preferDisplayMode, drawnBox } from "./navigation.js";

const again = (source, why, snaps) => {
  const changed = () => {
    if (!rt.deferForReplacement(changed)) return commit(() => { for (const r of Resources) if (r.source === source) R(r); }, why, undefined, snaps?.());
  };
  return changed;
};
// `readers`: resource name → [its fields, in its shape's order, …].
const byName = (readers, name, v) => readers[name][0].map(n => v[n]);

const CONTRAST = ["no-preference", "more", "less", "custom"];
const GAMUT = ["srgb", "p3", "rec2020", "rec2020"];
/** Every viewport fact, by the runner's names, as the page reads them now. */
export function viewportFacts(geometry = false) {
  const p = preferences(), f = fold(), orientation = screenOrientation();
  const env = geometry && globalThis.document?.body ? environment() : {};
  const [safeAreaTop, safeAreaRight, safeAreaBottom, safeAreaLeft] = ["top", "right", "bottom", "left"].map(edge => env[`safe-area-inset-${edge}`] ?? 0);
  const segments = (f.cols === 1 && f.rows === 1 ? [[0, 0, innerWidth, innerHeight]] : f.rects ?? [])
    .map(([x, y, width, height]) => ({ x, y, width, height }));
  return { width: innerWidth, height: innerHeight, safeAreaTop, safeAreaRight, safeAreaBottom, safeAreaLeft, segments, devicePixelRatio: Number.isFinite(globalThis.devicePixelRatio) && globalThis.devicePixelRatio > 0 ? globalThis.devicePixelRatio : null, prefersReducedMotion: !!(p & 1), prefersReducedTransparency: !!(p & 2),
    orientationType: orientation.type, orientationAngle: orientation.angle,
    displayMode: displayMode(),
    update: UPDATES[updateCode()], // @ref LLP 1101.003 D6
    prefersContrast: CONTRAST[(p >> 2) & 3], prefersColorScheme: p & 16 ? "dark" : "light",
    devicePosture: f.posture, horizontalViewportSegments: f.cols, verticalViewportSegments: f.rows, // @ref LLP 1078 D2, D6
    colorGamut: GAMUT[(p >>> 26) & 3], dynamicRange: p & (1 << 28) ? "high" : "standard", // @ref LLP 1100 D9
    pointer: p & 64 ? "none" : p & 32 ? "coarse" : "fine", hover: p & 128 ? "none" : "hover",
    screenReader: reporter()?.read()["screen-reader"] ?? "unknown",
    accessibilityTextSize: false, // a browser has no accessibility text sizes (runner/src/runner/root_font.rs)
    keyboardHeight: keyboardInset(), // @ref LLP 1039 D9: `env(keyboard-inset-height)`
    gpuTier: reporter()?.read()["gpu-tier"] ?? "high" }; // @ref LLP 1139.003 D2: the page facts' tier; this target has no GPU module, so the screen's class, or the agent's
}
export function viewport(readers) {
  (data.reserved ??= {}).exactViewport = (_, a, name) => {
    const [names, shape] = readers[name];
    const facts = viewportFacts(names.some(n => n.startsWith("safeArea")));
    return shape ? shaped(shape, facts, "viewport", name) : byName(readers, name, facts);
  };
  if (typeof addEventListener !== "function") return;
  // @ref LLP 1063 D6 — a resize takes new boxes without animating, what the app commits to answer it included
  const size = () => `${innerWidth}x${innerHeight}`;
  let told = size();
  const changed = again("exactViewport", "viewport", () => told !== (told = size()));
  addEventListener("resize", changed);
  globalThis.visualViewport?.addEventListener("resize", changed);
  onKeyboard(changed); // LLP 1039 D9
  onPreferences(changed);
  onFold(changed);
  viewportChanged = changed;
  shareReporter();
  // The agent's `prefer` fold group (LLP 1078 D7): an empty one re-reads the browser, a filled one is the substitute,
  // re-answered when the agent announces it (`FOLD_EVENT`, which `onFold` hears) once its whole `prefer` is applied.
  // Its `display-mode` is always the substitute (LLP 1039 D7).
  (globalThis.exact ??= {}).fold = { prefer: (f) => preferFold(f && Object.keys(f).length ? f : null), env: foldEnv };
  globalThis.exact.displayMode = { prefer: (mode) => { preferDisplayMode(mode); changed(); } };
}

// A release admits no agent mode (LLP 1069.007 D2): its build writes this false.
const AGENT_ADMITTED = true;
// One reporter per session for both sources (`exactViewport().gpuTier` is a
// page fact), and the agent's `prefer` page group (LLP 1069.000 D6) sets it,
// whichever of them the plan reads.
let pageFacts, pageReaders = {}, pageFreezes = false, pageWatching = false, viewportChanged = () => {}, pageChanged = () => {};
const reporter = () => pageFacts !== undefined ? pageFacts : typeof document === "object" && document.createElement
  ? (pageFacts = pageReporter(AGENT_ADMITTED && typeof location === "object" && ["", "1"].includes(new URL(globalThis.performance?.getEntriesByType?.("navigation")[0]?.name ?? location.href).searchParams.get("agent")))) : null;
function shareReporter() {
  const facts = reporter();
  if (!facts) return;
  (globalThis.exact ??= {}).page = { prefer: p => { facts.prefer(p); pageChanged(); if (p?.["gpu-tier"] || p?.["screen-reader"]) viewportChanged(); return facts.read(); }, read: () => facts.read() };
}
const pageFields = f => ({ platform: "web", visibilityState: f["visibility-state"], frozen: f.frozen, onLine: f.online, canShare: f["can-share"], canShareFiles: f["can-share-files"], canSharePictures: f["can-share-pictures"], canOpenFiles: f["can-open-files"], pictureInPictureEnabled: globalThis.document?.pictureInPictureEnabled === true, hasFocus: f["has-focus"], navigationType: f["navigation-type"], persisted: f.persisted, restores: f.restores, iframePartition: f["iframe-partition"] === true, name: windowName(), presented: f.presented === true });
// `window.name`, an empty one set to `main` the first time it is read, so the tab the person opened is `main` and one a
// link's `target` opened keeps its name (LLP 1030.004 D2). A render has no window: `main`.
const windowName = () => typeof window === "object" && typeof window.name === "string" ? (window.name ||= "main") : "main";
export function page(readers) {
  pageReaders = readers;
  const facts = reporter();
  (data.reserved ??= {}).exactPage = (_, a, name) => {
    // A render has no page: the bake's answer (runner/src/page.rs `Page::default`).
    const f = facts ? facts.read() : { "visibility-state": "visible", online: true, "can-share": false, "can-share-files": false, "can-share-pictures": false, "can-open-files": false, "has-focus": true, "navigation-type": "", frozen: false, persisted: false, restores: 0, "iframe-partition": false, presented: false };
    return byName(readers, name, pageFields(f));
  };
  if (!facts) return;
  watchPage();
  // `presented` (LLP 1069.000 D2 r7): true from the first animation frame after the first commit, at which the
  // browser presents its picture; under the agent from the first commit (the reporter's).
  let asked = false;
  if (!facts.agent && typeof requestAnimationFrame === "function") rt.After?.push(() => {
    if (asked) return;
    asked = true;
    requestAnimationFrame(() => { if (facts.presentedNow()) pageChanged(); });
  });
}

// Page fields' readers, and with `freezes` the freeze edge, which physical output and a sequence need even if the
// plan reads no page fields (output.js `watchOutput`).
export function watchPage(freezes = false) {
  pageFreezes ||= freezes;
  const facts = reporter();
  if (!facts || pageWatching) return;
  pageWatching = true;
  let previous = facts.read();
  Sounds.frozen = previous.frozen;
  pageChanged = () => {
    if (rt.deferForReplacement(pageChanged)) return;
    const next = facts.read();
    const before = pageFields(previous), after = pageFields(next);
    const readers = Resources.filter(r => r.source === "exactPage" && pageReaders[r.name]?.[0].some(k => before[k] !== after[k]));
    if (!readers.length && !(pageFreezes && previous.frozen !== next.frozen)) { previous = next; return; }
    // Transport consumes the edge in the readers' commit (LLP 1125 D4).
    if (commit(() => {
      Sounds.frozen = next.frozen;
      for (const r of readers) R(r);
    }, "page") !== false) previous = next;
    else Sounds.frozen = previous.frozen;
  };
  facts.onChange(pageChanged);
  shareReporter();
}

// `exactTime` (runner/src/time.rs) is answered by the entry (build.mjs), the reader's device on a page and the
// unknown date in a render, each reader by its own fields: readers of one source may declare different shapes.
let timeReaders = {};
export function time(readers) { timeReaders = readers; }
/** `facts`: every `exactTime` field, by the runner's names; the fields resource `name` declares, in its order. */
export const timeFields = (name, facts) => byName(timeReaders, name, facts);

/** Each reader's second entry: the value the build baked, if it baked one
 * (a plan built from source did not): the embedded answer. */
export function activities(readers) {
  (data.reserved ??= {}).exactActivities = (_, a, name) => byName(readers, name, { activities: [], frequentPushesEnabled: false, linked: false, pushToStartToken: null, pushToStartActivities: [] });
}

const geometryAbsent = { available: false, generation: 0, size: null, frame: null, observations: null, cornerInsets: null, cornerRadii: null, margins: null, regions: null, scroll: null, keyboard: null, chrome: null };
/** The geometry facts (LLP 1123 D6) as the browser has laid the page out, read after each commit settles: of the
 * element whose `id` a reader names, its border box's size and its frame in the space it asks for, as the browser
 * draws it, the document's outside every owner, the viewport's for `"window"` and a node's border box's for `"node"`,
 * `none` there where that node or an ancestor of it is transformed, since a bounding rectangle does not recover its
 * own coordinates; unavailable where the element is gone or has no box. The quantities only a native host has, and the observations and
 * margins until the web's owners report them (D17), are `none`. An answer the layout moves is answered again in a
 * commit of its own, its `generation` the number of the layout it reads, and so is one a scroll moves, compared once a
 * frame after it. At D6's bound of eight such commits in a row the answers hold until a layout with another cause: a
 * commit, a resize of the window, a scroll or the person's input. What continues a correction's chain instead is
 * what the correction itself caused: a resize report of an element its commit resized, and, while the chain is held,
 * any scroll or resize report, so a box whose resize handler answers its own growth stops at the bound while a
 * scroll, an animation or an outside resize after a settled correction is followed. */
export function geometry(readers) {
  // `held`: the chain reached the bound, which the development alert says once
  let generation = 0, chain = 0, ours = false, held = false;
  // What each reader was told, by its name and arguments, so instances of one declaration reading other elements keep
  // their own; compared with the generation left out, which a refresh moves for every reader
  const told = new Map();
  const answer = (args, generation) => {
    const find = (id) => typeof id === "string" ? globalThis.document?.getElementById?.(id) : null;
    const space = args?.[1] ?? "owner", box = drawnBox(find(args?.[0]), space, space === "node" ? find(args[2]) : null);
    if (!box) return { ...geometryAbsent, generation };
    const [width, height] = box.size, frame = box.frame && { x: box.frame[0], y: box.frame[1], width, height };
    return { ...geometryAbsent, available: true, generation, size: { width, height }, frame };
  };
  const shapedAnswer = (name, args, at = generation) => {
    const [fields, shape] = readers[name], v = answer(args, at);
    return shape ? shaped(shape, v, "geometry", name) : fields.map(n => v[n]);
  };
  const key = (name, args) => JSON.stringify([name, args ?? []]);
  (data.reserved ??= {}).exactGeometry = (_, args, name) => {
    told.set(key(name, args), { name, args, json: JSON.stringify(shapedAnswer(name, args, 0)) });
    return shapedAnswer(name, args);
  };
  // An answer the layout moved since it was read, answered again; at the bound, held. A correction's own commit
  // counts toward the bound, a report of its layout (`"continue"`) neither counts nor restarts it, and anything else
  // restarts it
  const check = (cause) => {
    chain = cause === "geometry" ? chain + 1 : cause === "continue" ? chain : 0;
    const was = held;
    held = false;
    if (cause !== "geometry" && cause !== "continue") rt.Reporting?.own?.clear();
    // Only what a live instance reads now is kept: arguments a reader has left, and a reader gone, leave nothing
    const live = new Set(Resources.filter((r) => r.source === "exactGeometry" && !r.gone).map((r) => key(r.name, r.asked)));
    for (const k of told.keys()) if (!live.has(k)) told.delete(k);
    const moved = [...new Set([...told.values()].filter((t) => JSON.stringify(shapedAnswer(t.name, t.args, 0)) !== t.json).map((t) => t.name))];
    if (!moved.length) return;
    if (chain >= 8) {
      if (!was) say("geometry-feedback: a geometry fact moved its own layout eight times in a row; its answers hold until another cause lays the page out (LLP 1123 D6)");
      held = true;
      return;
    }
    generation++;
    ours = true;
    // A refreshed name's snapshots go, and those its readers still read come back with the reads: an instance that
    // has gone reads nothing and leaves none
    for (const [k, t] of told) if (moved.includes(t.name)) told.delete(k);
    // An observed element this correction resizes will report it: that report is the correction's own
    const size = (e) => { const r = e.getBoundingClientRect(); return r.width + "," + r.height; };
    const before = [...rt.Reporting?.watched ?? []].map((e) => [e, size(e)]);
    commit(() => { for (const r of Resources) if (r.source === "exactGeometry" && moved.includes(r.name)) R(r); }, "geometry");
    for (const [e, s] of before) if (e.isConnected && size(e) !== s) rt.Reporting.own.add(e);
  };
  rt.After?.push(() => {
    const cause = ours ? "geometry" : rt.Reporting?.now && (held || rt.Reporting.own?.delete(rt.Reporting.now)) ? "continue" : "commit";
    ours = false;
    check(cause);
  });
  if (typeof addEventListener !== "function") return;
  addEventListener("resize", () => check("resize"));
  // A scroll moves the boxes it holds without a commit: compare them once a frame after one, while anything is read
  let scrolled = 0;
  addEventListener("scroll", () => {
    if (!scrolled && told.size) scrolled = requestAnimationFrame(() => { scrolled = 0; check(held ? "continue" : "scroll"); });
  }, { capture: true, passive: true });
  // The person's input lays the page out anew, so what follows it is no correction's
  for (const type of ["pointerdown", "wheel", "keydown", "touchstart"]) addEventListener(type, () => { held = false; }, { capture: true, passive: true });
}
/** The web has no native chain, and no settle loop that leaves a box unsettled until D17: each answered unavailable. */
export function nativeChain(readers) {
  (data.reserved ??= {}).exactNativeChain = (_, a, name) => byName(readers, name, { available: false, generation: 0, entries: null });
}
export function safeAreaUnsettled(readers) {
  (data.reserved ??= {}).exactSafeAreaUnsettled = (_, a, name) => byName(readers, name, { available: false, generation: 0, count: 0, ids: [] });
}

// Replaced with string literals by build.mjs for both the page and its renderer.
export const deliveryFacts = { stream: "embedded", seq: 0, embeddedSeq: 0, staged: false, sunset: "", interpreted: [], compatibilityId: "", version: globalThis.__exactVersion ?? "", buildNumber: globalThis.__exactBuildNumber ?? "", production: globalThis.__exactProduction ?? false, L: "0", E: [] };
export function delivery(readers) {
  (data.reserved ??= {}).exactDelivery = (_, a, name) => {
    const [fields, baked] = readers[name];
    const value = { ...deliveryFacts, ...Object.fromEntries(fields.map((field, i) => [field, baked?.[i] ?? deliveryFacts[field]])), version: deliveryFacts.version, buildNumber: deliveryFacts.buildNumber, production: deliveryFacts.production };
    return byName(readers, name, value);
  };
}

/** `readers`: resource name → [surface name, the shape by field name
 * (names.js `types`)]. A record arrives from the GPU module (`gpu-glue.js`
 * calls the wasm host's `exact_surface_record`); the host's bytes are
 * `name` alone (disposed) or `name\0json`. */
export function canvasPerformance(readers) {
  (globalThis.exact ??= {}).canvasPerformanceRequested = name => Resources.some(r =>
    r.source === "exactCanvasPerformance" && readers[r.name]?.[0] === name && !r.asleep && !r.gone);
  rt.After?.push(() => globalThis.exact?.gpu?.syncPerformance?.());
  surfaces(readers, "exactCanvasPerformance", "canvasPerformanceRecord", 16 * 1024);
}

export function surfaces(readers, source = "exactSurface", report = "surfaceRecord", limit = MAX_RECORD) {
  const records = new Map(), refusals = new Map(), names = new Set(Object.values(readers).map(r => r[0]));
  const kept = source === "exactSurface" ? surfaceKeeps(readers) : null;
  let why = null;
  (data.reserved ??= {})[source] = (_, args, name) => {
    const [surface, shape] = readers[name];
    const text = records.get(surface);
    if (text === undefined) { const seed = kept?.seed(name); if (seed !== undefined) return seed; }
    let json;
    try {
      if (text != null) {
        // surface_record.rs MAX_BYTES (UTF-8 bytes; a third of it in UTF-16 units cannot exceed it).
        const bytes = text.length > limit / 3 ? new TextEncoder().encode(text).length : 0;
        if (bytes > limit) throw new Refusal(`${name}: record is ${bytes} bytes, over the ${limit}-byte limit`);
        try { json = JSON.parse(text); } catch (e) { throw new Refusal(`${name}: ${e.message}`); }
        if (!json || typeof json !== "object" || Array.isArray(json)) throw new Refusal(`${name}: record: expected JSON object`);
      }
      return shaped(shape, json, "record", name);
    } catch (e) { why = String(e?.message ?? e); throw e; }
  };
  const x = globalThis.exact ??= {};
  x[report] = function publish(surface, json) {
    if (rt.deferForReplacement(() => publish(surface, json))) return;
    if (!names.has(surface)) return;
    const was = records.get(surface) ?? null;
    if (was === (json ?? null)) return;
    const put = v => v == null ? records.delete(surface) : records.set(surface, v);
    put(json);
    // A record a reader refuses leaves the last one standing; `state.surfaceRefusals` says why.
    why = null;
    if (!commit(() => { for (const r of Resources) if (r.source === source && readers[r.name]?.[0] === surface) R(r); }, `surface ${surface}`)) {
      put(was); refusals.set(surface, why ?? "refused");
    } else {
      refusals.delete(surface);
      kept?.published(surface, json, name => data.reserved[source](null, null, name));
    }
  };
  x[report === "surfaceRecord" ? "surfaceRefusals" : "canvasPerformanceRefusals"] = () => Object.fromEntries(refusals);
}
const MAX_RECORD = 16 << 20;
// surface_record.rs `shaped`: absent fields are their type's zero, extra keys
// are ignored, anything else of the wrong kind is refused by its path.
function shaped(t, v, path, name) {
  const fail = () => { throw new Refusal(`${name}: ${path}: expected ${Array.isArray(t) ? (t[0] === "?" ? "Option" : "List") : typeof t === "string" ? KIND[t] : "Record"}`); };
  if (typeof t === "string") {
    if (v === undefined) return t === "n" ? 0 : t === "b" ? false : t === "s" ? "" : null;
    if (t === "u") return v === null ? null : fail();
    return (t === "n" && typeof v === "number" && Number.isFinite(v)) || (t === "b" && typeof v === "boolean") || (t === "s" && typeof v === "string") ? v : fail();
  }
  if (Array.isArray(t) && t[0] === "e") return v === undefined ? t[1][0] : typeof v === "string" ? v : fail();
  if (t[0] === "?") return v == null ? null : shaped(t[1], v, path, name);
  if (Array.isArray(t)) {
    if (v === undefined) return [];
    return Array.isArray(v) ? v.map((x, i) => shaped(t[1], x, `${path}[${i}]`, name)) : fail();
  }
  if (v !== undefined && (v === null || typeof v !== "object" || Array.isArray(v))) fail();
  return Object.keys(t).map(k => shaped(t[k], v?.[k], `${path}.${k}`, name));
}
const KIND = { n: "Number", b: "Bool", s: "String", u: "Unit" };


// The launch cache contains only typed values from successful publications.
function surfaceKeeps(readers) {
  const prefix = Kept('kept'), seeds = new Map(), live = new Set(), wanted = new Set(Object.entries(readers).filter(([, r]) => r[2]).map(([name]) => name));
  const limit = 256 * 1024, totalLimit = 2 * (limit + 5), bytes = text => new TextEncoder().encode(text).length;
  const entry = (name, text) => {
    if (typeof text !== 'string' || bytes(text) > 6 * (limit + 5)) throw Error('too large');
    const [surface, signature, value] = JSON.parse(text), row = readers[name];
    if (!row || !row[2] || surface !== row[0] || signature !== row[2] || !keptFits(row[1], value)) throw Error('shape changed');
    const size = keptSize(row[1], value) + 5 + bytes(surface) + signature.length / 2;
    if (size > limit) throw Error('too large');
    return {value, size:size + 5};
  };
  let cleared = false;
  const available = () => {
    try { if (globalThis.__exactRender || typeof localStorage === 'undefined') return false; } catch { return false; }
    if (data.keepSurfaceAnswers !== false) return true;
    if (!cleared) { cleared = true; try { for (const key of entries()) localStorage.removeItem(key); } catch {} }
    return false;
  };
  const entries = () => Array.from({length: localStorage.length}, (_, i) => localStorage.key(i)).filter(k => k?.startsWith(prefix));
  const remove = name => { try { if (available()) localStorage.removeItem(prefix + name); } catch {} };
  try { if (available()) for (const key of entries()) if (!wanted.has(key.slice(prefix.length))) localStorage.removeItem(key); } catch {}
  return {
    seed(name) {
      if (!wanted.has(name) || live.has(readers[name][0]) || !available()) return undefined;
      if (!seeds.has(name)) {
        let value;
        try {
          const text = localStorage.getItem(prefix + name);
          if (text !== null) {
            value = entry(name, text).value;
          }
        } catch { remove(name); }
        seeds.set(name, value);
      }
      return seeds.get(name);
    },
    published(surface, json, read) {
      live.add(surface);
      for (const [name, row] of Object.entries(readers)) {
        if (row[0] !== surface || !wanted.has(name)) continue;
        seeds.delete(name);
        if (json == null || !available()) continue;
        const value = withoutHostFacts(row[1], read(name)), text = `[${JSON.stringify(surface)},${JSON.stringify(row[2])},${keptEncode(row[1], value)}]`;
        let size;
        try { size = entry(name, text).size; } catch { remove(name); say(`too big to keep: resource ${name}`); continue; }
        try {
          const key = prefix + name, others = entries().filter(k => k !== key).flatMap(k => {
            try { return [[k, entry(k.slice(prefix.length), localStorage.getItem(k)).size]]; } catch { localStorage.removeItem(k); return []; }
          }).sort((a, b) => b[1] - a[1]);
          let total = size + others.reduce((n, [, size]) => n + size, 0);
          for (const [other, size] of others) { if (total <= totalLimit) break; localStorage.removeItem(other); total -= size; }
          if (localStorage.getItem(key) !== text) localStorage.setItem(key, text);
        } catch (e) { say(`kept surface ${name}: ${e}`); }
      }
    }
  };
}
// The members a host adds to a surface's record (a GPU canvas's `presented`, LLP 1009 D9) are this
// launch's: a kept record holds each as absent, as the runner's `HOST_FIELDS`.
function withoutHostFacts(t, v) {
  if (typeof t !== 'object' || Array.isArray(t) || !Object.hasOwn(t, 'presented')) return v;
  const at = Object.keys(t).indexOf('presented'), absent = t.presented === 'b' ? false : null;
  return v.map((x, i) => i === at ? absent : x);
}
function keptFits(t, v) {
  if (typeof t === 'string') return t === 'n' ? typeof v === 'number' && Number.isFinite(v) : t === 's' ? typeof v === 'string' : t === 'b' ? typeof v === 'boolean' : v === null;
  if (t[0] === '?') return v === null || keptFits(t[1], v);
  if (t[0] === 'e') return typeof v === 'string' && t[1].includes(v);
  if (Array.isArray(t)) return Array.isArray(v) && v.every(x => keptFits(t[1], x));
  const fields = Object.values(t); return Array.isArray(v) && v.length === fields.length && fields.every((f, i) => keptFits(f, v[i]));
}
function keptSize(t, v) {
  if (t === 'n') return 9;
  if (t === 'b') return 2;
  if (t === 's' || t[0] === 'e') return 5 + new TextEncoder().encode(v).length;
  if (t === 'u') return 1;
  if (t[0] === '?') return 1 + (v === null ? 0 : keptSize(t[1], v));
  if (Array.isArray(t)) return 5 + v.reduce((n, x) => n + keptSize(t[1], x), 0);
  return 5 + Object.values(t).reduce((n, f, i) => n + keptSize(f, v[i]), 0);
}

function keptEncode(t, v) {
  if (t === 'n') return Object.is(v, -0) ? '-0' : JSON.stringify(v);
  if (typeof t === 'string' || t[0] === 'e') return JSON.stringify(v);
  if (t[0] === '?') return v === null ? 'null' : keptEncode(t[1], v);
  if (Array.isArray(t)) return `[${v.map(x => keptEncode(t[1], x)).join(',')}]`;
  return `[${Object.values(t).map((f, i) => keptEncode(f, v[i])).join(',')}]`;
}
