// The router on the JS target (LLP 1038; route/src), re-exported by rt.js: the verbs and reads, the route table, and the
// router slot's changes to the browser's history.
import { Refusal, effect, After, journal, clock, commit, W, pressFeedback, fact, Hosts, Resources, Assigned, refused, useTraversal, launchVisits } from "./rt.js";
import { Counting } from "./held.js";
import { projectRoots } from "./document.js";
import { canonical, locationOf, fragmentOf, enc, dec, matchPattern } from "./route-pattern.js";
import { loadOnce } from '../web/load-once.js';

const loads = {};
export { canonical, locationOf };
const say = line => journal.push(`t=${clock.now} ${line}`);
// A Router is [tab, tabs, next]; a Tab [name, stack]; an Entry
// [id, name, url, tab, params, fragment], params positional in the table's
// first-declaration order of distinct `:names`.
export let Routes = [], Names = []; // read by marks.js for a navigation's route pattern
const names = p => p.split("/").filter(s => s[0] === ":").map(s => s.slice(1));
/** The plan's route table: [name, pattern, parent, tab, notfound] rows. */
export function routes(table) {
  Routes = table.map(([name, pattern, parent, tab, notfound]) => ({ name, pattern, parent, tab, notfound }));
  Names = [];
  for (const r of Routes) if (!r.notfound) for (const n of names(r.pattern)) if (!Names.includes(n)) Names.push(n);
}
const empty = () => Names.map(() => "");
function matchRoute(url) {
  const params = empty(), index = matchPattern(Routes, url, (name, value) => { params[Names.indexOf(name)] = value; });
  if (index >= 0) return [index, params];
  const nf = Routes.findIndex(r => r.notfound);
  return nf < 0 ? null : [nf, empty()];
}
const roots = () => { const r = Routes.map((x, i) => x.tab ? i : -1).filter(i => i >= 0); return r.length || !Routes.length ? r : [0]; };
function rootFor(i) {
  const rs = roots();
  if (!Routes[i].notfound) for (let c = i, k = 0; c != null && c >= 0 && k <= Routes.length; c = Routes[c].parent, k++) if (rs.includes(c)) return c;
  return rs[0];
}
const segmentOf = v => { if (["", ".", ".."].includes(v)) throw new Refusal("a path parameter cannot be empty, `.` or `..`"); return enc(v, b => !/[A-Za-z0-9\-_.!~*'()]/.test(String.fromCharCode(b))); };
const path = (r, values) => r.pattern.split("/").map(s => s[0] === ":" ? segmentOf(values.shift() ?? "") : s).join("/");
const segments = p => p === "/" ? [] : p.replace(/^\//, "").split("/");
const isStructuralPrefix = (a, b) => !!b && a.length <= b.length && a.every((s, j) => s[0] === ":" ? b[j][0] === ":" : s === b[j]);
function chain(location) {
  const url = canonical(location), m = matchRoute(url);
  if (!m) return [];
  const [index, params] = m, root = rootFor(index);
  if (root == null) return [];
  const idx = [index];
  if (!Routes[index].notfound) for (let p = Routes[index].parent; idx.at(-1) !== root && p != null && p >= 0; p = Routes[p].parent) { if (idx.includes(p)) return []; idx.push(p); }
  if (!idx.includes(root)) idx.push(root);
  const leafPat = Routes[index].notfound ? null : segments(canonical(Routes[index].pattern)), parts = segments(url.split("?")[0]);
  return idx.reverse().map(i => {
    const r = Routes[i], own = empty(), pat = segments(canonical(r.pattern));
    const positional = i !== index && isStructuralPrefix(pat, leafPat), values = [];
    for (let j = 0; j < pat.length; j++) {
      if (pat[j][0] !== ":") continue;
      const n = pat[j].slice(1), v = positional ? dec(parts[j], false) : params[Names.indexOf(n)];
      own[Names.indexOf(n)] = v;
      values.push(v);
    }
    const at = i === index ? url : canonical(path(r, values));
    // An ancestor whose location an earlier, partly overlapping route names is left out (exact-route `chain`).
    return i === index || matchPattern(Routes, at) === i ? { name: r.name, url: at, tab: Routes[root].name, params: own } : null;
  }).filter(d => d);
}
const entry = (id, d, fragment = "") => [id, d.name, d.url, d.tab, d.params, fragment];
function refuse(r, why) { say(`router: ${why}`); return r; }
function mint(r, d, fragment) { const id = r[2]; r[2] = id + 1; return entry(id, d, fragment); }
/** The visit `e` with the fragment a location named: `e` itself when it already has it (LLP 1153 D5). */
const arrive = (e, fragment) => e[5] === fragment ? e : [...e.slice(0, 5), fragment];
const sel = r => r[1].findIndex(t => t[0] === r[0] && t[1].length);
const copy = r => [r[0], r[1].map(t => [t[0], t[1].slice()]), r[2]];
/** A launch: the location's chain, else, when no route matches it and no `notfound` route absorbs it (an app with no
 * navigation root, which the compiler writes none for: LLP 1116.009 D2), the first screen's (`/`), the refusal journaled;
 * the runner's `RouterContext::launch` (runner/src/runner/router.rs). The app boots, and its first commit puts `/` in the
 * address bar. After a reload the page's earlier visits (`before`), which Back returns to, are beneath it, as the
 * runner's own `go` to each in turn leaves them; the browser's Back then pops to the visit beneath. */
export function launch(location, before = launchVisits()) {
  if (!chain(location).length) { say(`router launch refused: no route matches ${canonical(location)}`); location = "/"; before = []; }
  const visits = [...before.filter(v => chain(v).length), location];
  return visits.slice(1).reduce(go_, open_(["", [], 0], visits[0]));
}
/** A reload's router carry: keep only a stack the new table still describes; otherwise launch its old top. */
export function carryRouter(old, location) { const tabs = roots().map(i => Routes[i].name), stacks = old?.[1], valid = Array.isArray(stacks) && stacks.length === tabs.length && stacks.every((t, i) => t?.[0] === tabs[i] && Array.isArray(t[1]) && t[1].every(e => { const m = e?.length === 6 && matchRoute(e[2] ?? ""); return m && Routes[m[0]].name === e[1]; })); if (!valid) return launch(stacks?.find(t => t?.[0] === old?.[0])?.[1]?.at(-1)?.[2] ?? location); const out = copy(old); for (const t of out[1]) for (const e of t[1]) { const clean = canonical(stripShareIdParam(e[2])); if (clean !== e[2]) e[2] = clean; e[4] = matchRoute(e[2])[1]; } return out; }
const SHARE_ID_PARAM = "_exact_share";
/** Strip the reserved `_exact_share` launch token on non-claim navigations (LLP 1133.024 D3).
 * Normalizes leading/trailing control characters and removes literal `\t`/`\n`/`\r` first
 * (matching `route-pattern.js::clean`) so normalization can never reassemble `_exact_share`. */
function stripShareIdParam(location) {
  const cleaned = location.replace(/^[\0- ]+|[\0- ]+$/g, "").replace(/[\t\n\r]/g, "");
  const hashAt = cleaned.indexOf("#");
  const beforeFrag = hashAt < 0 ? cleaned : cleaned.slice(0, hashAt);
  const qAt = beforeFrag.indexOf("?");
  if (qAt < 0) return location;
  const query = beforeFrag.slice(qAt + 1);
  const pairs = query.split("&").filter(Boolean);
  let changed = false;
  const kept = [];
  for (const pair of pairs) {
    const eq = pair.indexOf("=");
    const key = eq < 0 ? pair : pair.slice(0, eq);
    if (dec(key, true) === SHARE_ID_PARAM) changed = true;
    else kept.push(pair);
  }
  if (!changed) return location;
  const base = beforeFrag.slice(0, qAt);
  const fragment = hashAt < 0 ? "" : cleaned.slice(hashAt);
  return kept.length ? `${base}?${kept.join("&")}${fragment}` : `${base}${fragment}`;
}
function open_(r, location) {
  location = stripShareIdParam(location);
  const c = chain(location);
  if (!c.length) return refuse(r, `no route matches ${canonical(location)}`);
  const out = copy(r);
  // The location's own tab is seeded at its chain's root visit: a query on a root location changes no id (exact-route `open`).
  if (!out[1].length) for (const i of roots()) out[1].push([Routes[i].name, [mint(out, Routes[i].name === c[0].name ? c[0] : { name: Routes[i].name, url: canonical(Routes[i].pattern), tab: Routes[i].name, params: empty() })]]);
  const t = out[1].find(t => t[0] === c[0].tab), leaf = c.length - 1, fragment = fragmentOf(location);
  if (!t) return refuse(r, `unknown tab ${c[0].tab}`);
  // The leaf takes the location's fragment; an ancestor kept keeps its own.
  t[1] = c.map((d, k) => t[1][k]?.[2] === d.url ? entry(t[1][k][0], d, k === leaf ? fragment : t[1][k][5]) : mint(out, d, k === leaf ? fragment : ""));
  out[0] = c[0].tab;
  return out;
}
function dest(r, location) { const url = canonical(location), m = matchRoute(url); return m && { name: Routes[m[0]].name, params: m[1], url, tab: r[0] }; }
function push_(r, location) {
  location = stripShareIdParam(location);
  if (!r[1].length) return open_(r, location);
  const d = dest(r, location), i = sel(r);
  if (!d) return refuse(r, `no route matches ${canonical(location)}`);
  if (i < 0) return refuse(r, "router has no selected stack");
  const top = r[1][i][1].at(-1), fragment = fragmentOf(location);
  if (top?.[2] === d.url) { // the location on top: no new visit, a new fragment on it (route/src/router.rs)
    if (top[5] === fragment) return r;
    const out = copy(r), s = out[1][i][1]; s[s.length - 1] = arrive(top, fragment); return out;
  }
  const out = copy(r); out[1][i][1].push(mint(out, d, fragment)); return out;
}
function replace_(r, location) {
  location = stripShareIdParam(location);
  if (!r[1].length) return open_(r, location);
  const d = dest(r, location), i = sel(r);
  if (!d) return refuse(r, `no route matches ${canonical(location)}`);
  if (i < 0) return refuse(r, "router has no selected stack");
  const out = copy(r), s = out[1][i][1]; s[s.length - 1] = entry(s.at(-1)[0], d, fragmentOf(location)); return out;
}
function back_(r) { const i = sel(r); if (i < 0 || r[1][i][1].length < 2) return r; const out = copy(r); out[1][i][1].pop(); return out; }
function select_(r, name) {
  const i = r[1].findIndex(t => t[0] === name && t[1].length);
  if (i < 0) return refuse(r, `unknown tab ${name}`);
  const out = copy(r); if (r[0] === name) out[1][i][1].length = 1; out[0] = name; return out;
}
function go_(r, location) {
  location = stripShareIdParam(location);
  const url = canonical(location), fragment = fragmentOf(location);
  if (!matchRoute(url)) return refuse(r, `no route matches ${url}`);
  const s = stack_(r), at = s.map(e => e[2]).lastIndexOf(url);
  if (at === s.length - 1 && s[at][5] === fragment) return r;
  // The top takes the location's fragment; a visit returned to takes it only when the location has one (route/src/router.rs).
  if (at >= 0) { const i = sel(r); if (i < 0) return r; const out = copy(r), t = out[1][i][1]; if (at === t.length - 1 || fragment) t[at] = arrive(t[at], fragment); t.length = at + 1; return out; }
  const other = r[1].findIndex(t => t[0] !== r[0] && t[1].at(-1)?.[2] === url);
  if (other < 0) return push_(r, location);
  const out = copy(r), t = out[1][other][1]; if (fragment) t[t.length - 1] = arrive(t.at(-1), fragment); return select_(out, out[1][other][0]);
}
const stack_ = r => r[1].find(t => t[0] === r[0])?.[1] ?? [];
const top_ = r => stack_(r).at(-1) ?? [0, "", "", "", empty(), ""];
const depth_ = r => stack_(r).length;
const params_ = (r, name) => stack_(r).map(e => e[4][Names.indexOf(name)]).filter(v => v);
/** `fragment(entry)` (LLP 1153 D5): reads any entry, as `searchParam` does. */
export const x_fragment = e => e[5];
export function x_searchParam(e, name) {
  const at = e[2].indexOf("?"); if (at < 0) return "";
  const q = e[2].slice(at + 1);
  for (const pair of q.split("#")[0].split("&").filter(Boolean)) { const [k, ...v] = pair.split("="); if (dec(k, true) === name) return dec(v.join("="), true); }
  return "";
}
// A received share's files by token (LLP 1133.024 D3; runner/src/runner/router.rs `share`): a token not set this launch answers none.
const Shared = new Map(); let SharedSet = null; const sharedSet = () => SharedSet ??= fact(); // made at first use: rt.js imports this module before its own body runs
export function x_sharedFiles(e, name) {
  sharedSet().get();
  const token = x_searchParam(e, name), files = Shared.get(token);
  if (!files && token) say(`router sharedFiles refused: no share under \`${name}\` this launch`);
  return files ?? [[], 0, 0];
}
/** The web has no durable share inbox, so `shareId(entry)` always answers `""` (LLP 1133.024 D3). */
export const x_shareId = () => "";
/** What the host copied of a share so far: `files` Picked records, then the counts. */
export function setShared(token, files, dropped, pending) {
  say(`share: ${files.length} files set, ${pending} pending, ${dropped} dropped`);
  Shared.set(token, [files, dropped, pending]); commit(() => sharedSet().bump(), "shared");
}
export { segmentOf }; // `encodeRouteSegment` is budget.js's, checked
export const x_path = (name, ...values) => path(Routes.find(r => r.name === name && !r.notfound), values);
/** The router slot's changes, to the browser's history (`navigation.js`,
 * the web host's own), and a popstate back as the navigation root's
 * `navigate` (LLP 1038 D7, D11). */
let RouterSlot = null, Shown = null, Navigate = null, History = null, Early = null; export const pageHistory = () => History; // the page's navigation.js, which the agent observes: its own copy's state is never written
/** The plan's navigation roots, with a router or without (document.js `projectRoots`). A page with one loads the input
 * piece after first paint: the focus follows its routes (input-glue.js `arrive`; LLP 1115.000 D4.2). */
export function navigationRoots(history) { History = history; useTraversal(traversal, history); projectRoots(history, location => Navigate ? (Navigate(location), true) : false, say, After, hostBack, hostGo, href => { const match = matchRoute(canonical(href)); return match !== null && !Routes[match[0]].notfound; }, canonical); pressFeedback(); }
/** The platform's own Back from the selected visit `id`, with no `navigate` handler (LLP 1115 D5): the router's `back`
 * as a commit of its own, the runner's `host_back`. */
function hostBack(id) { const r = RouterSlot?.n.v; if (r && validRouter(r) && top_(r)[0] === id && depth_(r) > 1) commit(() => W(RouterSlot, back_(r)), "host back"); }
/** The platform's own navigation to `location`, with no `navigate` handler (LLP 1115.000 D4.3: the browser's Forward, a
 * link to a declared route): the router's `go` as a commit of its own, the runner's `host_go`; nothing when `go` leaves
 * the router as it is. */
function hostGo(location) {
  const r = RouterSlot?.n.v; if (!r || !validRouter(r)) return;
  const next = navigating(go_)(r, location); if (next !== r) commit(() => W(RouterSlot, next), "host go");
}
// @ref LLP 1153 D5 — the scroll to a fragment, the browser's own step made once the route's data has arrived (the
// runner's `fragment_command`): no resource waiting for its source and no owned request in flight, a mutation's
// included and a held or forgotten one not (held.js `Counting`, the runner's `has_pending`). `fragment.js` finds and holds the
// target while the route's pictures load; it loads at first use. `Navigations`: what each `open`, `push`, `replace`
// or `go` to a location with a fragment returned, with the visit and fragment it left on top: an explicit navigation,
// which scrolls even to the fragment the visit already shows, where a return by `back` or `select` keeps its place.
// It counts only when a commit that lands writes that very value to the router (`assigned`), never for a value merely
// computed. `Due` waits for the data; `Scheduled` waits for the module, and either is let go when its visit stops
// showing that fragment or the app scrolls into view itself.
let Navigations = [], Due = null, Scheduled = null, Activations = 0;
const fragments = () => loadOnce(loads, "Fragments", () => import("./fragment.js"));
const pageRoot = () => document.getElementById("exact-root");
function navigating(f) {
  return (r, location) => {
    let next = f(r, location); const fragment = fragmentOf(location), t = top_(next);
    // A new value even where nothing changed, so that assigning it is told from assigning the router itself (`assigned`).
    if (fragment && t[2] === canonical(location) && t[5] === fragment) { if (next === r) next = copy(r); Navigations.push([next, t[0], fragment]); }
    return next;
  };
}
/** The navigation the commit just made assigned the router, once: none when the commit was refused. */
function assigned() {
  const v = Assigned.v, found = v !== undefined && !refused() ? Navigations.find(n => n[0] === v) : null;
  Assigned.v = undefined; Navigations = [];
  return found ?? null;
}
const shows = ({ visit, fragment }) => { const r = RouterSlot?.n?.v, t = r && validRouter(r) && top_(r); return !!t && t[0] === visit && t[5] === fragment; };
function fragmentDue() {
  if (Due && !shows(Due)) Due = null;
  if (!Due || [...Counting].some(t => t.held() && !t.r?.gone) || Resources.some(r => !r.gone && r.waiting)) return;
  const due = Scheduled = Due; Due = null;
  fragments().then(f => { if (Scheduled !== due || !shows(due)) return; Scheduled = null; f.scroll(pageRoot(), due.visit, due.fragment, say, due.activation); }, e => say(`fragment: ${e.message}`));
}
/** The scroll `op` asks for, armed now: a scroll by the person from here cancels it (navigation.js `personScrolls`). */
function wantScroll(op) {
  op.activation = ++Activations; op.since = History?.personScrolls;
  Due = { visit: op.top, fragment: op.fragment, activation: op.activation }; Scheduled = null;
  fragments().then(f => f.arm(pageRoot(), op, History)); queueMicrotask(fragmentDue);
}
const changeOf = (r, top, scroll, removed = []) => ({ top: top[0], url: top[5] ? `${top[2]}#${top[5]}` : top[2], fragment: top[5], scroll, removed, visits: r[1].flatMap(t => t[1].map(e => [e[0], e[2]])), roots: r[1].flatMap(t => t[1].slice(0, 1).map(e => e[0])), tab: r[0], chain: chain(top[2]).map(d => [d.url, d.tab]) });
/** After a commit's tree update: a navigation to the fragment the top already shows changes no value, and scrolls
 * again, a change of its own to the history as the runner's (a Back or Forward to it restores its place, fragment.js).
 * The check waits a microtask, for the commit's requests to go out and its commands to run. */
function afterCommit() {
  const n = assigned(), r = RouterSlot?.n?.v, t = n && r && validRouter(r) && top_(r);
  if (t && t[0] === n[1] && t[5] === n[2]) { const op = changeOf(r, t, true); History.apply(op); wantScroll(op); }
  queueMicrotask(fragmentDue);
}
/** The router's value `r`, to the history: the op it applied. */
function mirror(r) {
  const top = top_(r), ids = new Set(r[1].flatMap(t => t[1].map(e => e[0]))), before = Shown?.[1].flatMap(t => t[1]) ?? [];
  const removed = before.map(e => e[0]).filter(id => !ids.has(id)), was = before.find(e => e[0] === top[0]);
  Shown = r;
  // A navigation to a fragment, a new visit with one, a fragment that changed, or the visit at another path (a new
  // page) scrolls (LLP 1153 D5, D5.1); a visit returned to, or given only a new query, keeps its place. The history
  // mirrors the visit's url with its fragment.
  const n = assigned(), activated = !!n && n[1] === top[0] && n[2] === top[5], path = url => url.split("?")[0];
  const op = changeOf(r, top, activated || (was ? was[5] !== top[5] || path(was[2]) !== path(top[2]) : !!top[5]), removed);
  History.apply(op);
  return op;
}
/** Before a commit's tree update, which a view transition may defer with the router's effect (rt.js): during a Back or
 * Forward the history mirrors the router's settled value now, for `popped` to judge (LLP 1007 §4). Whether the update
 * runs at once instead of flying: when the browser animated the traversal itself (LLP 1013.000 D7). */
function traversal() {
  const pop = History.traversing, r = RouterSlot?.n.v;
  if (pop && r?.[1].length && r !== Shown) Early = mirror(r);
  return pop?.ua;
}
export function router(slot, history) {
  RouterSlot = slot; Assigned.n = slot.n; navigationRoots(history); After.push(afterCommit);
  // An author's own `scrollIntoView` wins over a fragment's scroll not yet made, or held while pictures load; its
  // `scrollBy` over one held.
  const own = Hosts.scrollIntoView; Hosts.scrollIntoView = (...a) => { const d = Due ?? Scheduled; if (d) { say(`fragment #${d.fragment}: the app's own scrollIntoView took its place`); Due = Scheduled = null; } globalThis.exact?.fragment?.cancel(); return own(...a); };
  const by = Hosts.scrollBy; Hosts.scrollBy = (...a) => { globalThis.exact?.fragment?.cancel(false); return by(...a); };
  // @ref LLP 1038 §7 — a plain click on a same-origin link to a declared
  // route stays in this document, as input-glue.js's rule for the wasm host:
  // a link with its own `press` navigates by it; any other goes to the
  // root's `navigate` handler, as popstate does, and with no handler is the
  // router's own `go` (`hostGo`). A link to a fragment is a location
  // too (LLP 1153 D5): `href="#moves"` is the visit shown, read from the
  // attribute, since the shell's `<base href="/">` resolves it to `/`. A
  // modified click, a `target` or `download`, another origin or an
  // undeclared path (a file) is the browser's alone.
  document.addEventListener("click", ev => {
    const a = ev.target.closest?.("a[href]"), root = document.getElementById("exact-root");
    if (!a || !root?.contains(a) || ev.defaultPrevented) return;
    const press = (a.dataset.exactOn ?? "").split(" ").includes("press");
    if (ev.button !== 0 || ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || (a.target && a.target !== "_self") || a.hasAttribute("download")) { if (press) ev.stopPropagation(); return; }
    const r = RouterSlot.n?.v, shown = r && validRouter(r) ? top_(r) : null, href = a.getAttribute("href") ?? "";
    const url = new URL(href[0] === "#" && shown ? shown[2] + href : a.href, location.href), to = url.pathname + url.search, m = matchRoute(canonical(to));
    const here = canonical(to) === shown?.[2];
    if (url.origin !== location.origin || !m || Routes[m[0]].notfound) return;
    ev.preventDefault();
    if (press || (here && !url.hash && !shown?.[5])) return;
    const target = to + url.hash;
    if (Navigate) Navigate(target); else hostGo(target);
    if (RouterSlot.n?.v === r && !(here && url.hash)) say(`history: link ${JSON.stringify(target)} refused`);
  }, true);
  // A value `traversal` mirrored already is not applied again: its scroll waited for the tree.
  effect(() => {
    const r = slot(); if (!r || !r[1].length) return;
    const op = r === Shown ? Early : mirror(r); Early = null;
    if (op?.scroll) wantScroll(op);
    else if (op) { Due = Scheduled = null; loads.Fragments?.then(f => f.cancel()); }
  });
  // `effect` runs once synchronously. Its first apply follows
  // `projectRoots`' projection, so publish those initial visits now.
  history.project(document.getElementById("exact-root"), say);
}
/** `location` (a path and query) routed in place as a link to it is: the navigation root's `navigate` handler, else the
 * router's own `go` (the development page's `navigate` command, LLP 1122 T7). Why not, or "". */
export function goTo(location) {
  const m = matchRoute(canonical(location)), said = JSON.stringify(location.length > 200 ? `${location.slice(0, 200)}…` : location);
  if (m === null || Routes[m[0]].notfound) return `${said} is no route of this app`;
  const before = RouterSlot?.n?.v;
  if (Navigate) Navigate(location); else hostGo(location);
  return RouterSlot?.n?.v === before ? `the app's router took no step to ${said}` : "";
}
export const navigateTo = f => { Navigate = f; }, navigateRoot = location => Navigate ? (Navigate(location), true) : false; // the agent's `type <root> <location>` (LLP 1038 D11)
export const routeAt = location => matchRoute(canonical(location))?.[0] ?? -1;
/** Whether `location` names a declared route, never only the notfound fallback: the runner's `route_matches`. */
export const routeMatches = location => { const m = matchRoute(canonical(location)); return m !== null && !Routes[m[0]].notfound; };
// ---------------------------------------------------------------- validity
const int = n => typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= 9007199254740991, str = s => typeof s === "string";
/** Whether `r` is a valid router (runner/src/runner/router.rs `router`): its shape; tabs of distinct names, each stack
 * non-empty; entries of distinct ids below `next`, each URL canonical and matching the entry's
 * route name and params; and a top on the selected tab. A source can answer a forged one. */
export function validRouter(r) {
  if (!Array.isArray(r) || r.length !== 3 || !str(r[0]) || !Array.isArray(r[1]) || !int(r[2])) return false;
  const tabs = new Set(), ids = new Set();
  for (const t of r[1]) {
    if (!Array.isArray(t) || t.length !== 2 || !str(t[0]) || !Array.isArray(t[1]) || tabs.has(t[0]) || !t[1].length) return false;
    tabs.add(t[0]);
    for (const e of t[1]) {
      if (!Array.isArray(e) || e.length !== 6 || !int(e[0]) || !str(e[1]) || !str(e[2]) || !str(e[3]) || !Array.isArray(e[4]) || e[4].length !== Names.length || !e[4].every(str) || !str(e[5])) return false;
      if (e[3] !== t[0] || e[0] >= r[2] || ids.has(e[0]) || canonical(e[2]) !== e[2]) return false;
      ids.add(e[0]);
      const m = matchRoute(e[2]);
      if (!m || Routes[m[0]].name !== e[1] || m[1].some((v, k) => v !== e[4][k])) return false;
    }
  }
  return stack_(r).length > 0;
}
/** At each commit (rt.js), before settlement: the router slot holds a valid router, or the commit is refused, as the
 * runner's `router_change`. The last value found valid is remembered. */
let Valid = null;
export function routerValid() {
  const v = RouterSlot?.n.v;
  if (!RouterSlot || v === Valid) return true;
  if (!validRouter(v)) return false;
  Valid = v; return true;
}
/** A verb or read of an invalid router traps, as the runner's (its `call_verb`); `searchParam` reads any entry. */
const checked = f => (r, ...a) => { if (!validRouter(r)) throw new Refusal("a router verb or read of an invalid router"); return f(r, ...a); };
export const x_open = checked(navigating(open_)), x_push = checked(navigating(push_)), x_replace = checked(navigating(replace_)), x_back = checked(back_), x_select = checked(select_), x_go = checked(navigating(go_));
export const x_stack = checked(stack_), x_top = checked(top_), x_depth = checked(depth_), x_params = checked(params_);
