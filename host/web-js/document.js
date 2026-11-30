// What a view says about its page's document (LLP 1048.003), for rt.js: its
// head (D1) and the element that scrolls it (D4); and which routes of its
// navigation roots it shows (LLP 1038 D6).
//
// The head is the runner's (runner/src/head.rs): the innermost active `head`
// wins field by field, a deeper head over a shallower one and, at one depth,
// the later in document order; a head inside a route its navigation root has
// not selected is inactive. A root is an element with `navigationBack` and
// `navigationKey`; its selected route is in its direct stack or one of its
// tabpanels (`unselectedForHead`, navigation.js). Selection comes from those
// attributes, never from what the projection hides (`projectRoots`).
// After each commit's tree update, once the page has had a head, the active
// head is found again, so one that changes, leaves or is covered gives its
// fields to the next; the page's title and description follow it as the web
// host's `documentHead` writes them (document-glue.js). Where no head sets a
// title it is the selected route's header's heading, else the app's name
// (navigation.js `pageTitle`, both web targets': LLP 1115.000 D4.1).
import { unselected, unselectedForHead, pageTitle, panelsOf, viewChildren, viewParent, overPage, fitVisualViewport, onVisualViewport, pageScroller, isDocumentScroll, syncDocumentScrollLock, isDocumentScrollLocked, PAGE, pageOffer, onPageOffer, placeOf, keepPlace } from "./navigation.js";
import { rt as Link } from "./rt-link.js";
import { syncThemeColor } from "./theme-color.js";
import { scope, mounted, owner, onEnd, adopting, unadopted, end, stood, PrepareTasks, routeAt, launchLocation } from "./rt.js";

/** The active head's fields by prop name (`headTitle` …): what a renderer
 * reads (render.mjs), and the agent's `state.head`. */
export const Head = {};
const Heads = new Set();
let StatusGuards;

// Track the server's live effects: pending data can introduce a head in an unmounted arm
export function statusSubject(parent, subject, selections) {
  if (!globalThis.__exactRender) { return subject; }
  const guards = StatusGuards ??= new Set();
  let guard;
  onEnd(() => guards.delete(guard));
  return () => {
    if (!guard) {
      guard = { t: parent.nodeType === 11 ? parent.lastChild : parent, n: owner(), selections };
      guards.add(guard);
    }
    return subject();
  };
}

export function canSetStatus() {
  const root = document.getElementById('exact-root');
  for (const h of Heads) {
    if (Object.hasOwn(h.f, 'headStatus') && place(h.t, root)) { return true; }
  }
  // A source can be revalidated by another answer's store write or watched change.
  const seen = new Set();
  const readsData = n => {
    if (!n || seen.has(n)) { return false; }
    seen.add(n);
    return !!n.resource || n.src.some(readsData);
  };
  for (const guard of StatusGuards ?? []) {
    if (!guard.n?.gone && place(guard.t, root, guard.selections) && readsData(guard.n)) { return true; }
  }
  return false;
}

function place(t, root, selections) {
  if (!t) { return null; }
  const at = [], path = new Set([t]);
  // Panel lookup sees ids even inside an inactive nested root; only roots above its owner exclude them.
  let through;
  if (globalThis.__exactRender && selections?.length) for (let p = t; p; p = p.parentNode) if (selections.includes(p)) through = p;
  if (through === t) through = null;
  let c = t;
  for (let p = c.parentNode; p && c !== root; c = p, p = p.parentNode) {
    if (p.hasAttribute?.('navigationBack')) {
      if ((!globalThis.__exactRender || !through) && unselectedForHead(p).some(off => path.has(off))) { return null; }
    }
    if (globalThis.__exactRender && p === through) through = null;
    at.unshift([].indexOf.call(p.childNodes, c));
    path.add(p);
  }
  return c === root ? at : null;
}

/** A head: its node `t` (a `<template>` rt.js placed) and its `fields`, each
 * text or a getter `effect` follows. Its fields are the page's while it is
 * the innermost active head, found after each commit (`after`, rt.js
 * `After`); the function returned forgets it, as its scope ends. */
export function head(t, fields, effect, after) {
  const h = { t, f: {} };
  for (const k in fields) { const v = fields[k]; if (typeof v === "function") effect(() => { h.f[k] = v(); }); else h.f[k] = v; }
  if (!after.includes(publish)) after.push(publish);
  Heads.add(h);
  return () => Heads.delete(h);
}
/** Whether `e` lies under a route or a tabpanel its navigation root leaves unselected (runner/src/head.rs `inactive`). */
export function inactive(e) { for (let p = e.parentNode; p; p = p.parentNode) if (p.hasAttribute?.("navigationBack") && unselected(p).some(off => off.contains(e))) return true; return false; }
function publish() {
  const root = document.getElementById("exact-root"), live = [], next = {}, depth = {};
  // Each active head with its place: its own and each ancestor's position
  // among its siblings, from the root's children down (the order without
  // `compareDocumentPosition`, which a render's DOM, dom.js, lacks).
  for (const h of Heads) {
    const at = place(h.t, root);
    if (at) live.push([at, h.f]);
  }
  live.sort(([a], [b]) => { let i = 0; while (i < a.length && a[i] === b[i]) i++; return (a[i] ?? -1) - (b[i] ?? -1); });
  for (const [at, f] of live) for (const k in f) {
    const v = f[k];
    if (v == null || at.length < depth[k]) continue;
    // A status that is not a whole 0–65535 sets none, and any head may set one after it (head.rs).
    if (k === "headStatus" && v !== (v & 65535)) { delete depth[k]; delete next[k]; continue; }
    depth[k] = at.length; next[k] = k === "headStatus" ? v : String(v);
  }
  if (JSON.stringify(next) === JSON.stringify(Head)) return;
  for (const k in Head) delete Head[k];
  Object.assign(Head, next);
  pageTitle(Head.headTitle ?? null);
  let m = document.querySelector('meta[name="description"]');
  if (Head.headDescription == null) m?.remove();
  else { if (!m) { m = document.createElement("meta"); m.setAttribute("name", "description"); document.head.append(m); } m.content = Head.headDescription; }
  syncThemeColor(Head.headThemeColor ?? null);
}

/** The page's navigation roots, with a router or without (`history` is
 * navigation.js's, the web host's own): each root's routes are projected,
 * the covered hidden and inert, now and after every commit's tree (`after`,
 * rt.js `After`), as the web host projects after every batch; Escape on a
 * modal route presses its back, and `navigate` takes a popstate's location
 * (unheard, `hostBack` and `hostGo` are the router's own). */
export function projectRoots(history, navigate, say, after, hostBack, hostGo, routeMatches, canonical) {
  const root = document.getElementById("exact-root"), project = () => history.project(root, say);
  history.connect(root, navigate, say, hostBack, hostGo, routeMatches, true, canonical);
  after.push(project, markDocument); history.activate(root, say);
}

/** Project route visibility before startup. A modal, or a full-screen route
 * that paints its own background, keeps the underlying page and intervening
 * sheets visible but inert, as navigation.js `project` does. */
export function markRoutes(root) {
  for (const nav of [...root.getElementsByTagName("*")].filter(e => e.hasAttribute("navigationBack"))) {
    const key = nav.getAttribute("navigationKey"), panels = panelsOf(nav);
    const stacks = (panels.length ? panels : [nav]).map(p => viewChildren(p).filter(r => r.hasAttribute("navigationKey")));
    const at = stacks.findIndex(routes => routes.some(r => r.getAttribute("navigationKey") === key));
    if (at < 0) continue;
    const mark = (e, hidden, inert) => { if (hidden) e.style.setProperty("visibility", "hidden"); if (inert) e.setAttribute("inert", ""); };
    panels.forEach((p, i) => mark(p, i !== at, i !== at));
    stacks.forEach((routes, i) => {
      const shown = i === at ? routes.findIndex(r => r.getAttribute("navigationKey") === key) : routes.length - 1;
      const sheet = overPage(routes[shown]);
      const beneath = routes.findLastIndex((r, j) => j < shown && !overPage(r));
      routes.forEach((r, j) => mark(r, j !== shown && !(sheet && j >= beneath && j < shown), j !== shown));
    });
  }
}

/** `interactive-widget=resizes-content` on the root, which Safari ignores: the root follows the visual viewport
 * (`fitVisualViewport`) from before the first layout, again when the page starts or stops scrolling itself. */
let Fit = null;
export function fitViewport() {
  const root = document.getElementById("exact-root");
  if (!root) return;
  Fit = () => fitVisualViewport(root, true);
  onVisualViewport(Fit);
  Fit();
}

/** The elements that may be the page's scroller: `<html data-scrolldocument>`
 * while one is (D4), which the shell's rule reads, as the web host's glue.
 * One in a route or panel the projection hid is `data-exact-offpage`, an inner
 * scroller again, so a covered route's content leaves the page's height. When
 * the page's one scroller changes, it is given the page's scroll it last had:
 * a route opened anew starts at its top, one shown again where the reader left
 * it. Each one's place is kept as the page scrolls, since by the time a commit
 * switches them, moving the focus into the route shown may have scrolled the
 * page. The page's scroller's ancestors in the root are `data-exact-frame`,
 * which the shell's rule lays out in flow and as tall as their content (a
 * `:has()` would cost a style recalculation at every change).
 *
 * With none marked, the scroller of a route the window shows alone is the
 * page's (navigation/page-scroll.js): `<html data-scrolldocument="route">`,
 * the scroller `data-exact-page-scroller` and its stack
 * `data-exact-page-stack`, whose other routes the shell pins to the window. A
 * scroller that becomes the page's, or stops being it, keeps its place: the
 * page takes the offset the inner scroller had, and the inner scroller the
 * page's, so a route the reader comes back to is where they left it and the
 * route beneath a push stays still while the push plays. */
export const Docs = new Set();
let Marked = false, Page = null, Listening = false, Path = [], Offered = null, Stack = null;
const Scrolled = new WeakMap();
const Scrolling = new Set();
const hidden = e => {
  for (let a = e; a; a = a.parentElement) {
    if (a.style?.getPropertyValue?.("visibility") === "hidden" || a.style?.getPropertyValue?.("display") === "none") return true;
  }
  return false;
};
const dispatchDocScroll = (prop, ending) => ev => {
  if (!isDocumentScroll(ev)) return;
  const targets = [];
  for (const e of Offered ? [...Docs, Offered] : [...Docs]) {
    if (!e.isConnected) {
      Docs.delete(e);
      Scrolling.delete(e);
    } else if (pageScroller(e)) {
      if (ending) {
        if (Scrolling.has(e) && e[prop]?.size) targets.push([e, [...e[prop]]]);
      } else {
        Scrolling.add(e);
        if (e[prop]?.size) targets.push([e, [...e[prop]]]);
      }
    }
  }
  if (ending) Scrolling.clear();
  for (const [e, fns] of targets) {
    for (const fn of fns) {
      if (e[prop]?.has(fn) && pageScroller(e)) fn(ev);
    }
  }
};
// Leaves a scroller whose own offsets the app writes or follows an inner one: as the page's, they would be the
// window's (its scroll handlers hear the page's scrolls, `dispatchDocScroll`)
const ownsScroll = e => "$scrollTop" in e || "$scrollLeft" in e || "$followEnd" in e || !!e.$list || e.$zoom != null;
onPageOffer(() => markDocument());
export function markDocument() {
  const offer = pageOffer(ownsScroll);
  if (!Docs.size && !Marked && !Page && !offer) return;
  const live = [];
  for (const e of Docs) {
    if (!e.isConnected) {
      Docs.delete(e);
      Scrolling.delete(e);
    } else if (e.getAttribute("data-scrolldocument") === "true") (hidden(e) ? e.setAttribute("data-exact-offpage", "") : live.push(e));
    else e.removeAttribute("data-exact-offpage");
  }
  const offered = live.length ? null : offer?.scroller ?? null, page = live.length === 1 ? live[0] : offered;
  const scrolls = typeof globalThis.scrollTo === "function" && typeof globalThis.scrollY === "number";
  if ((live.length > 0 || offered) && !Listening && typeof addEventListener === "function") {
    Listening = true;
    const onScroll = dispatchDocScroll("$docScroll", false);
    addEventListener("scroll", ev => {
      if (!isDocumentScrollLocked() && scrolls && isDocumentScroll(ev) && Page?.isConnected && pageScroller(Page)) Scrolled.set(Page, [scrollX, scrollY]);
      onScroll(ev);
    }, { passive: true });
    addEventListener("scrollend", dispatchDocScroll("$docScrollEnd", true), { passive: true });
  }
  // Read both places before either scroller changes how it scrolls: the page's as it is, an inner scroller's as it last
  // scrolled (`placeOf`)
  const carried = offered !== Offered && scrolls ? { left: Offered, from: [scrollX, scrollY], to: offered && placeOf(offered) } : null;
  if (offered !== Offered) { Offered?.removeAttribute(PAGE); offered?.setAttribute(PAGE, ""); }
  for (const e of live) {
    e.removeAttribute("data-exact-offpage");
    e.$bootScroll = e.$bootScrollEnd = false;
  }
  const was = Marked;
  Marked = live.length > 0 || !!offered;
  const mode = !Marked ? null : offered ? "route" : "";
  if (document.documentElement?.getAttribute?.("data-scrolldocument") !== mode) mode === null ? document.documentElement?.removeAttribute?.("data-scrolldocument") : document.documentElement?.setAttribute?.("data-scrolldocument", mode);
  if (Marked !== was) Fit?.();
  const path = [];
  for (let a = page?.parentElement; a && a.id !== "exact-root"; a = a.parentElement) path.push(a);
  for (const a of Path) if (!path.includes(a)) a.removeAttribute("data-exact-frame");
  for (const a of path) if (!a.hasAttribute("data-exact-frame")) a.setAttribute("data-exact-frame", "");
  Path = path;
  const stack = offered ? viewParent(offer.route) : null;
  if (stack !== Stack) { Stack?.removeAttribute("data-exact-page-stack"); stack?.setAttribute("data-exact-page-stack", ""); Stack = stack; }
  // A lock keeps the place of the page it locked, so it is let go before the page's scroller changes and taken again
  // once the new one has its place
  if (offered !== Offered || page && Page !== page) syncDocumentScrollLock([]);
  if (offered !== Offered) {
    if (carried?.left?.isConnected) { carried.left.scrollTo(...carried.from); keepPlace(carried.left, carried.from); }
    if (carried?.to) scrollTo(...carried.to);
    Offered = offered;
    // An authored scroller the page turns to instead takes its own place below
    Page = offered ? page : null;
  }
  // One that left the page (a popped route, or the rendered page's, adopted) hands nothing on.
  if (page && Page !== page) { if (scrolls && (Page?.isConnected || Scrolled.has(page))) scrollTo(...(Scrolled.get(page) ?? [0, 0])); Page = page; }
  else if (!page && Page && (!Page.isConnected || !Docs.has(Page))) Page = null;
  syncDocumentScrollLock(offered ? [offered] : live);
}

// @ref LLP 1075.003 §3.7 — a navigation tab is built the first time it is
// selected, as the runner builds it (runner/src/instance/tabs.rs): a panel the
// compiler names (emit.rs, `panel_sites`) is made empty, and its contents are
// made after the tree update of the commit whose tree first selects it (rt.js
// `commit` runs `openTabs`), before its paint. The selection is the projection's: the panel whose
// routes hold the root's `navigationKey`; while no built panel holds it, the
// panel whose tab is `aria-selected` is built, else the first waiting one.
// A page rendered ahead holds every panel, as its renderer builds them all
// (`Runner::build_every_tab`; a render here likewise): the boot that adopts
// it builds every one, and none waits for the page's life.
const Waiting = new Map();
const WaitingRoutes = new Map();
let Every = false;
/** What a commit runs for deferred panels and routes: installed by the first `tp` or `rc`. */
export const Tabs = { open: null, prepare: null, waitingShared: null };
const installDeferred = () => {
  Tabs.open = openDeferred;
  Tabs.prepare = prepareDeferred;
  Tabs.waitingShared = waitingDeferred;
};
/** Panel `e` waits; `build` makes its contents, in the scope in force here, when it is first selected. */
export function tp(e, build, sh) {
  installDeferred();
  if ((Every ||= !!globalThis.__exactRender || adopting())) return scope(() => build(e), owner());
  Waiting.set(e, { build, up: owner(), prepared: null, sh });
  onEnd(() => Waiting.delete(e));
}
/** Route `e` waits while covered on `render=build` (LLP 1038), and stays deferred through adoption until revealed. */
export function rc(e, build, sh) {
  if (globalThis.__exactRender) {
    const pages = globalThis.__exactPages;
    const route = pages ? routeAt(launchLocation()) : -1;
    if (!pages || (pages[route]?.[0] ?? 'build') !== 'build') return scope(() => build(e), owner());
    installDeferred();
    e.setAttribute('data-exact-unbuilt', '');
    WaitingRoutes.set(e, { build, up: owner(), prepared: null, sh });
    onEnd(() => WaitingRoutes.delete(e));
    return;
  }
  if (adopting()) {
    if (!e.hasAttribute('data-exact-unbuilt')) return scope(() => build(e), owner());
    installDeferred();
    WaitingRoutes.set(e, { build, up: owner(), prepared: null, sh });
    onEnd(() => WaitingRoutes.delete(e));
    return;
  }
  return scope(() => build(e), owner());
}
function waitingDeferred(overrides, leaving) {
  if (!Waiting.size && !WaitingRoutes.size) return null;
  const out = [];
  for (const [map, list] of [[Waiting, toOpen(false, overrides, leaving)], [WaitingRoutes, toOpenRoutes(false, overrides, leaving)]]) {
    for (const e of list) {
      const w = map.get(e);
      if (!w || dead(w.up)) continue;
      const sh = Link.sharedRegions ? (w.sh ?? 0) : 1;
      if (sh) out.push(sh);
    }
  }
  return out;
}
/** Whether `e` is a panel whose tab has never been selected: the agent's `unopened`. */
export const unopened = e => Waiting.has(e);
const dead = s => { for (; s; s = s.up) if (s.gone) return true; return false; };
/** Build each waiting panel its root now selects, and each deferred route now visible. */
function openDeferred() {
  // Re-evaluate after each open so a reentrant switch inside mount/build hooks does not open a stale selection.
  for (;;) {
    const open = toOpen();
    if (open.length) {
      const e = open[0], waiting = Waiting.get(e);
      if (!waiting) continue;
      Waiting.delete(e);
      if (dead(waiting.up)) continue;
      if (waiting.prepared && !dead(waiting.prepared.s)) {
        e.append(...waiting.prepared.shell.childNodes);
        mounted(waiting.prepared.s);
      } else scope(() => waiting.build(e), waiting.up);
      continue;
    }
    const routes = toOpenRoutes();
    if (!routes.length) break;
    const e = routes[0], waiting = WaitingRoutes.get(e);
    if (!waiting) continue;
    WaitingRoutes.delete(e);
    e.removeAttribute('data-exact-unbuilt');
    if (dead(waiting.up)) continue;
    if (waiting.prepared && !dead(waiting.prepared.s)) {
      e.append(...waiting.prepared.shell.childNodes);
      mounted(waiting.prepared.s);
    } else unadopted(() => scope(() => waiting.build(e), waiting.up));
  }
}
/** Validate a newly selected panel's or route's tasks before publishing the selection. */
function prepareDeferred() {
  if (!PrepareTasks) return;
  for (const [map, pick, unadopt] of [[Waiting, () => toOpen(true), false], [WaitingRoutes, () => toOpenRoutes(true), true]]) {
    for (let open = pick(); open.length; open = pick()) {
      const e = open[0], waiting = map.get(e);
      if (!waiting) continue;
      if (dead(waiting.up)) { map.delete(e); continue; }
      const shell = e.cloneNode(false);
      const run = () => scope(() => waiting.build(shell), waiting.up, true);
      const s = unadopt ? unadopted(run) : run();
      waiting.prepared = { shell, s };
      const keep = () => {};
      keep.refused = () => {
        if (map.get(e) === waiting && waiting.prepared?.s === s) {
          waiting.prepared = null;
          if (!s.gone) end(s);
        }
      };
      stood(keep);
    }
  }
}
function toOpenRoutes(preparing = false, overrides = null, leaving = null) {
  if (!WaitingRoutes.size) return [];
  const read = (e, name) => {
    const map = overrides?.get(e);
    if (map?.has(name)) return map.get(name);
    const f = preparing && e.$taskProps?.[name];
    if (!f) return e.getAttribute(name);
    const v = f();
    return v == null ? null : String(v);
  };
  const open = [];
  for (const [e, w] of WaitingRoutes) {
    if (preparing && w.prepared) continue;
    let root = e.parentElement;
    while (root && !root.hasAttribute("navigationKey")) root = root.parentElement;
    if (!root?.hasAttribute("navigationBack")) { open.push(e); continue; }
    const panels = panelsOf(root);
    const stacks = (panels.length ? panels : [root]).map(p => viewChildren(p).filter(r => !leaving?.(r) && r.hasAttribute("navigationKey")));
    let sIdx = -1, rIdx = -1;
    for (let i = 0; i < stacks.length; i++) {
      const j = stacks[i].indexOf(e);
      if (j >= 0) { sIdx = i; rIdx = j; break; }
    }
    if (sIdx < 0) { open.push(e); continue; }
    const key = read(root, "navigationKey");
    const at = stacks.findIndex(routes => routes.some(r => read(r, "navigationKey") === key));
    if (at < 0) { open.push(e); continue; }
    if (sIdx !== at) continue;
    const routes = stacks[at];
    const shown = routes.findIndex(r => read(r, "navigationKey") === key);
    const sheet = overPage(routes[shown]);
    const beneath = routes.findLastIndex((r, j) => j < shown && !overPage(r));
    const split = read(e, "navigationSplit") === "split";
    if (rIdx === shown || (sheet && rIdx >= beneath && rIdx < shown) || (split && rIdx < shown)) open.push(e);
  }
  return open;
}
function toOpen(preparing = false, overrides = null, leaving = null) {
  const read = (e, name) => {
    const map = overrides?.get(e);
    if (map?.has(name)) return map.get(name);
    const f = preparing && e.$taskProps?.[name];
    if (!f) return e.getAttribute(name);
    const v = f();
    return v == null ? null : String(v);
  };
  const made = e => !Waiting.has(e) || (preparing && Waiting.get(e).prepared);
  const contents = e => preparing ? Waiting.get(e)?.prepared?.shell ?? e : e;
  const open = [], roots = new Set();
  for (const e of Waiting.keys()) {
    if (preparing && made(e)) continue;
    let root = e.parentElement;
    while (root && !root.hasAttribute("navigationKey")) root = root.parentElement;
    if (!root?.hasAttribute("navigationBack")) root = null;
    const panels = root ? panelsOf(root) : [];
    if (!panels.includes(e)) { open.push(e); continue; }
    if (roots.has(root)) continue;
    roots.add(root);
    const key = read(root, "navigationKey");
    // A panel holds the key once this runtime built it: an adopted page's
    // waiting panel already shows its rendered routes, which only `build` wires.
    if (panels.some(p => made(p) && viewChildren(contents(p)).some(r => !leaving?.(r) && read(r, "navigationKey") === key))) continue;
    const named = [...root.getElementsByTagName("*")].filter(t => read(t, "aria-selected") === "true").map(t => read(t, "aria-controls"));
    const waiting = panels.filter(p => !made(p)), chosen = waiting.find(p => named.includes(read(p, "id"))) ?? waiting[0];
    if (chosen) open.push(chosen);
  }
  return open;
}
