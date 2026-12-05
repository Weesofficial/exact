import { leaving, live, liveChildren, viewChildren, viewParent } from "./lists.js";
import { placeTabBar, inFlow } from "./tab-bar.js";
import { fold, foldColumns, launched, onFold, launchLocation, launchVisits } from "./environment.js";
import { contentScroller, offerPage, ownPosition, projected } from "./page-scroll.js";
import { agentParameters, editQuery } from "../agent-parameters.js";
import { inertAncestor } from "./layers.js";
import { popoverObservation } from "./popover.js";
import { forgetDetent, inspectorColumn, selectedDetent, sheetsLeft, slideAway, slidesEnd, stackSheets, watchSheetDismiss } from "./sheet-stack.js";
import { placeEdge } from "./split-motion.js";
import { routePopover } from "./route-popovers.js";
import { drop, own } from "./inputs.js";
import { knowsPopoverOpen } from "./facts.js";
import { landed, misplaced, placeOf, replaces, restamped } from "./history-replace.js";
// @ref LLP 1038 D6/D7/D11 — host projection and the last committed URL.
const AGENT_ADMITTED = true; // false in a release, as the release gate writes it (agent-gate.mjs, LLP 1069.007 D2)
// @ref LLP 1047.002 D2.1 — the behaviours that act only on what a plan makes: a tablist's panels and the sidebar, a
// split's list, a presented route (its frame, its slide down and Escape), a route's app bar, a clear bar. The JS
// target's build writes false each one its plan cannot make (navigation.flag), and the bundler drops its code: what an
// `if` or `&&` on the constant guards, not the body of a loop over `FLAG ? items : []`, which it keeps. The hourly
// conformance check fails a page holding what a left-out behaviour acts on (conform-cut.mjs `LEFT_OUT`).
const TABS = true, SPLITS = true, SHEETS = true, BARS = true, CLEAR_BARS = true;
let last = null, refused = new WeakMap();
// The tabpanels each root last hid or showed (one it stops naming shows again); the keys of the stack it last showed.
let managed = new WeakMap(), shown = new WeakMap();
let memory = false, written = [], gone = new Set(), cursor = 0, first = null, originIndex = null, echo = null, pop = null, draining = false, popping = false;
const queue = [], waiters = new Set();
let root, navigate, log, hostBack, hostGo, routeMatches = () => false, canonicalOf = (location) => location;
let pressedLink = null, heldLink = null, reportedLinkPop = false, duplicateIds = new WeakMap();
// A drive names test ids, so only a build that admits the agent reports a repeated one (LLP 1069.007 D2).
// Bound inspection by projections, including when an agent holds time still. Each walks every test id on the page, so
// a root spends none while fewer than two routes under it could repeat one.
function inspectTestIds(root, log) {
  let inspection = duplicateIds.get(root);
  if (!inspection) duplicateIds.set(root, inspection = { left: 32, reported: new Set() });
  if (inspection.left === 0 || root.querySelectorAll('[navigationKey]:not([navigationBack])').length < 2) return;
  inspection.left--;
  const seen = new Map();
  for (const el of root.querySelectorAll('[data-testid]')) {
    const route = el.closest('[navigationKey]');
    if (!route || route.hasAttribute('navigationBack') || !live(el)) continue;
    const id = el.getAttribute('data-testid');
    if (!id) continue;
    if (seen.has(id) && seen.get(id) !== route && !inspection.reported.has(id)) {
      inspection.reported.add(id);
      log(`navigation: testId ${JSON.stringify(id)} occurs on multiple routes; covered routes remain mounted`);
    }
    seen.set(id, route);
  }
}
function captureLink(event) {
  pressedLink = null;
  const link = event.target.closest?.('a[href]');
  if (!link || !root.contains(link) || event.defaultPrevented || event.button !== 0 ||
      event.metaKey || event.ctrlKey || event.shiftKey || event.altKey ||
      link.hasAttribute('download') || link.target && link.target !== '_self') return;
  const url = new URL(link.href, location.href);
  if (url.origin !== location.origin || !routeMatches(url.pathname + url.search)) return;
  // `url` names the link as clicked; `at` is the router's spelling of it, which a stored visit keeps.
  const press = pressedLink = { event, from: last?.top, url: url.pathname + url.search + url.hash, at: canonicalOf(url.pathname + url.search) };
  setTimeout(() => { if (pressedLink === press) pressedLink = null; }, 0);
}
const routesIn = (node) => viewChildren(node).filter((r) => r.hasAttribute("navigationKey") && !leaving(r));
const setInert = (el, on) => {
  if (el.inert !== on) {
    el.inert = on;
  }
};
export const liveById = (id, root = document) => {
  const el = document.getElementById(id);
  return !el ? null : live(el) && root.contains(el) ? el : [...root.querySelectorAll("[id]")].find((n) => n.id === id && live(n)) ?? null;
};
// a command by id means the live element: one leaving keeps its ids for its own references
const inactive = new WeakSet();
const setRouteInactive = (route, off) => off ? inactive.add(route) : inactive.delete(route);
export function routeInactive(source) {
  for (let el = source; el; el = viewParent(el)) {
    if (inactive.has(el)) return true;
  }
  return false;
}
const shownRoutes = new WeakMap();
// @ref LLP 1013.001 D2, D6 — while a route transition plays (shared.js), the route beneath a pushed route stays shown
// and the pushed route inert; the projection keeps both so until the transition ends.
const heldRoutes = new Map(), arrivingRoutes = new Map();
const bump = (m, k, d) => { const n = (m.get(k) ?? 0) + d; n > 0 ? m.set(k, n) : m.delete(k); };
/** Each navigation root under `root` with the routes it last showed in its selected stack, bottom first. */
export const shownStacks = (root) => new Map([...root.querySelectorAll("[navigationBack]")].map((nav) => [nav, shownRoutes.get(nav) ?? []]));
/** Hold `beneath` shown and `arriving` inert, projected now; what it returns lets them go and projects again. */
export function holdRoutes(beneath, arriving) {
  bump(heldRoutes, beneath, 1); bump(arrivingRoutes, arriving, 1);
  try { navigation.project(root, log); } catch (e) { bump(heldRoutes, beneath, -1); bump(arrivingRoutes, arriving, -1); throw e; }
  let done = false;
  return () => { if (done) return; done = true; bump(heldRoutes, beneath, -1); bump(arrivingRoutes, arriving, -1); navigation.project(root, log); };
}
export const sheetLeaves = (el) => SHEETS && slideAway(el);
// @ref LLP 1115.000 D4.8 — a sheet the look draws (fixed to the window) slides back down as it closes, as it slid up (neutral.css), unless the person asks for less motion. A runtime asks this before it removes a modal route (glue.js's `destroy`; rt.js's `clear`, `each` and presence's `Leave`); a sheet that leaves stays whole until it is off the window, from where it stands, out of input, accessibility and the routes as presence-glue.js's leaving views are (LLP 1063), the focus leaving it as a removed one's would (input-glue.js's `arrive` takes one a blur does not reach). One holding media or a field whose decorations the browser paints closes at once, as its runtime empties those with the commit, and so does one holding an open dialog or popover, which the top layer would leave frozen on the window; a native view slides, showing what its module left in it. It keeps its ids for what it draws, though a command by id passes over it (`liveById`), and its stack's projection ends it on showing a sheet that was not beneath it, which may share them (compared as elements: a replace keeps its key).
// @ref LLP 1075.003 §3.7 — tabs name their kept panels with aria-controls; each panel holds a route stack.
// Attribute and parent walks also work in the server renderer's DOM, which has no selector engine.
const tabsOf = (nav) => {
  if (!TABS) {
    return [null, []];
  }
  const all = [...nav?.getElementsByTagName("*") ?? []];
  const owns = (el) => {
    for (let p = el; p; p = p.parentElement) {
      if (p !== el && p.hasAttribute("navigationKey")) {
        return p === nav;
      }
      if (leaving(p)) {
        return false;
      }
    }
    return false;
  };
  for (const list of all.filter((el) => el.getAttribute("role") === "tablist" && owns(el))) {
    const panels = viewChildren(list).filter((tab) => tab.getAttribute("role") === "tab" && tab.hasAttribute("aria-controls") && owns(tab)).map((tab) => all.find((panel) => panel.getAttribute("id") === tab.getAttribute("aria-controls"))).filter((panel) => panel?.getAttribute("role") === "tabpanel" && owns(panel));
    if (panels.length) {
      return [list, panels];
    }
  }
  return [null, []];
};
export const panelsOf = (nav) => tabsOf(nav)[1];
const stacksOf = (nav) => {
  const panels = panelsOf(nav);
  return panels.length ? panels.map(routesIn) : [nav ? routesIn(nav) : []];
};
// @ref LLP 1115.002 D4, LLP 1116.004 D1.2 — WIDE changes presentation; the list/outer-press rule stays shared.
const WIDE_WIDTH = 840, WIDE = `(min-width: ${WIDE_WIDTH}px)`, wide = () => {
  if (!globalThis.matchMedia?.(WIDE).matches) {
    return false;
  }
  const { cols, rects } = fold();
  return cols === 1 || rects.length > 0 && rects.every(([, , width]) => width >= WIDE_WIDTH);
};
// Base wide navigation on the space within each horizontal segment
let splitLists = new WeakMap(), rowOf = new WeakMap(), actionRows = new WeakMap(), visits = new Map(), shownPlaceholders = new WeakMap();
const activationRequired = new WeakSet(), activated = new WeakSet();
// @ref LLP 1123 D7 — a popover route is a presentation, the web's sheet until it presents popovers of its own
const shownAs = (route) => route?.getAttribute("navigationPresentation") === "popover" ? "modal" : route?.getAttribute("navigationPresentation");
const sheet = (route) => ["modal", "fullscreen"].includes(shownAs(route));
// Keep the scrim on its stack's parent so it can fade out after the last sheet leaves.
function setScrim(parent, modal) {
  const value = modal ? "on" : "off", previous = parent.getAttribute("data-exact-scrim");
  if (value !== previous && (modal || previous !== null)) {
    parent.setAttribute("data-exact-scrim", value);
  }
}
// The first vertical scroller on the last in-flow child's chain owns the bottom inset, as in
// kernel/cover.rs (LLP 1116 D2). A form control scrolls its own value.
const bottomScrollers = new WeakMap();
function bottomScroller(route) {
  let el = route.lastElementChild;
  while (el) {
    const style = getComputedStyle(el);
    if (!inFlow(style)) {
      el = el.previousElementSibling;
      continue;
    }
    if (el.matches("textarea, select")) return null;
    if (style.overflowY === "auto" || style.overflowY === "scroll") return el;
    el = el.lastElementChild;
  }
  return null;
}
function sheetScroller(route, inSheet) {
  const previous = bottomScrollers.get(route), current = inSheet ? bottomScroller(route) : null;
  if (previous === current || (!previous && !current)) return;
  previous?.removeAttribute("data-exact-bottom-inset");
  if (current) {
    bottomScrollers.set(route, current);
    current.setAttribute("data-exact-bottom-inset", "");
  } else {
    bottomScrollers.delete(route);
  }
  route.toggleAttribute("data-exact-bottom-scroller", !!current);
}
/** The frame of `routes[index]`: its own detent, or its sheet's when it was pushed inside one; written only where it
 * changed. `shownIn` is the sheet each route shows in (`sheetAt`), `inUse` the sheets something shown is in,
 * `selected` the stack's shown route. The projection frames a stack's routes in order, and with the last one the
 * stack's sheets are to be compared (`stackSheets`). */
function sheetFrame(routes, index, shownIn, inUse, selected) {
  if (!SHEETS) {
    return;
  }
  const route = routes[index], at = shownIn[index], pushed = at >= 0 && at !== index;
  // A sheet nothing shown is in forgets its detent, so its next presentation chooses it again.
  if (at === index && !inUse.has(index)) {
    forgetDetent(route);
  }
  const chosen = inUse.has(at) ? selectedDetent(routes[at]) : null;
  // A sheet presented from a route in a sheet is stacked, and so is a push inside it; a full-screen route between two
  // sheets ends the stack. The mark is part of the frame (the look cuts a stacked card), so it is here before the
  // stack is read, and keeps what the last reading made it.
  if (!(inUse.has(at) && at > 0 && shownIn[at - 1] >= 0)) {
    route.removeAttribute("data-exact-sheet-stacked");
  } else if (!route.hasAttribute("data-exact-sheet-stacked")) {
    route.setAttribute("data-exact-sheet-stacked", "");
  }
  if (route.hasAttribute("data-exact-in-sheet") !== pushed) {
    route.toggleAttribute("data-exact-in-sheet", pushed);
  }
  route.$sheetCanGrow = chosen?.canGrow;
  if ((route.getAttribute("data-exact-detent") ?? null) !== (chosen?.kind ?? null)) {
    chosen?.kind ? route.setAttribute("data-exact-detent", chosen.kind) : route.removeAttribute("data-exact-detent");
  }
  if (route.style.getPropertyValue("--exact-sheet-detent") !== (chosen?.css ?? "")) {
    route.style.setProperty("--exact-sheet-detent", chosen?.css ?? "");
  }
  // A route the browser shows as a popover has no foot on the window's, though it sits inside a sheet (LLP 1123 D17)
  sheetScroller(route, inUse.has(at) && !route.hasAttribute("data-exact-route-popover"));
  if (index === routes.length - 1) {
    stackSheets(routes, shownIn, inUse, selected);
  }
}
// The route a route shows in as a sheet: itself, or the sheet it was pushed over, since a push inside a sheet stays in
// it at its height, as a UINavigationController's in a presented sheet does; -1 for none (a full-screen route or the
// stack's root ends the search).
const sheetAt = (routes, i) => {
  if (!SHEETS) {
    return -1;
  }
  for (let j = i; j > 0; j--) {
    const p = shownAs(routes[j]);
    if (p === "modal" || p === "fullscreen") {
      return p === "modal" ? j : -1;
    }
  }
  return -1;
};
export const overPage = (route) => {
  if (!SHEETS) {
    return false;
  }
  const p = shownAs(route);
  if (p !== "fullscreen") {
    return p === "modal";
  }
  const { backgroundColor: c = "rgba(1, 2, 3, 0)", backgroundImage: i = "none" } = getComputedStyle(route);
  return c !== "rgba(1, 2, 3, 0)" || i !== "none";
};
// A route that shows the page it covers: a sheet, or a full-screen route whose author wrote its background, which composites over that page as CSS has it (Charlie, 2026-11-10). neutral.css gives a full-screen route a clear colour no author writes, so its computed colour tells whether the author wrote one, `transparent` included; a server render computes none (render.mjs). One that paints nothing hides the page, on the root's ground.
let pressedRow = null, pendingRow = null;
const excluded = (el) => el.hasAttribute("popover") || leaving(el) || el.getAttribute("navigationSplit") === "placeholder" || getComputedStyle(el).display === "none";
const rowPress = (el) => el.getAttribute("data-exact-router-press");
const rowHref = (el) => el.getAttribute("href") || null;
const linked = (href) => href?.startsWith("/") && !href.startsWith("//") && routeMatches(href);
/** Outermost press owners; unlike candidate discovery, this walk crosses a navigationKey. */
function listRows(list) {
  const rows = [], walk = (parent) => {
    const container = parent.parentElement;
    const section = parent.localName === "section" && (container === list ||
      container?.parentElement === list && container.matches("[data-exact-list-item], [data-listitemkey]"));
    for (const el of parent.children) {
      if (section && (el.localName === "header" || el.localName === "footer") || excluded(el)) {
        continue;
      }
      const press = rowPress(el), href = rowHref(el);
      if (press !== null || href) {
        rows.push({
          el,
          press,
          href
        });
      } else {
        walk(el);
      }
    }
  };
  walk(list);
  return rows;
}
/** The root route's pushing list: the first `data-exact-list` in document order reachable from the route (no `navigationKey`,
* popover, placeholder, leaving or undisplayed element on the way, itself included), not in a list taken (a sideways list is none) nor sideways,
* whose rows push; else `retained` with no rows. From the lists (`querySelectorAll`, the light DOM `children` walked), each predicate read
* once an element a search: the walk's answer for a DOM the search leaves alone (`listRows`, `linked` don't change it); one taken out meanwhile is skipped. (Exported for its test.) */
export function pushingList(route, retained = splitLists.get(route)) {
  const open = new Map(), across = new Map(), memo = (m, el, f) => {
    let v = m.get(el);
    if (v === undefined) {
      m.set(el, v = f(el));
    }
    return v;
  };
  // this search's reads only
  const passable = (el) => memo(open, el, (e) => !e.hasAttribute("navigationKey") && !excluded(e));
  const sideways = (el) => memo(across, el, (e) => {
    const s = getComputedStyle(e);
    return /flex/.test(s.display) && s.flexDirection.startsWith("row") || Number(e.getAttribute("data-exact-estimated-item-width")) > 0;
  });
  let empty = null;
  candidates: for (const el of route.querySelectorAll("[data-exact-list]")) {
    if (!passable(el)) {
      continue;
    }
    for (let up = el.parentElement; up !== route; up = up.parentElement) {
      if (!up || !passable(up) || up.hasAttribute("data-exact-list") && !sideways(up)) {
        continue candidates;
      }
    }
    // (!up: taken out; an admitted list owns its row scan, nested lists included)
    if (sideways(el)) {
      continue;
    }
    const rows = listRows(el), found = {
      list: el,
      rows
    };
    if (rows.some((r) => r.press === "true" || r.press === null && linked(r.href))) {
      return found;
    }
    if (el === retained && !rows.length) {
      empty = found;
    }
  }
  return empty;
}
/** The route's own child box written `navigationSplit="placeholder"` (LLP 1127 D1): it asks, and shows while nothing is selected. */
const ownPlaceholder = (route) => route ? viewChildren(route).find((box) => box.getAttribute("navigationSplit") === "placeholder" && !box.hasAttribute("navigationKey") && !leaving(box)) : undefined;
/** The list column's width `navigationSplit` names, a whole number of px from 1 to 999999 (exact_kernel `split_width`), else 0. */
const splitWidth = (said) => /^[1-9]\d{0,5}$/.test(said ?? "") ? Number(said) : 0;
/** Recheck authored admission even while narrow. Projection's visibility/inert never opt a list out. */
export function splitOf([route]) {
  // A rendered document has route and handler facts but no browser layout.
  if (!SPLITS || typeof globalThis.getComputedStyle !== "function" || typeof globalThis.matchMedia !== "function") {
    route && splitLists.delete(route);
    return { width: 0, list: null, rows: [] };
  }
  // @ref LLP 1127 D1, D22 — the web splits only a stack whose root route asks: "split", a width, or a placeholder box of its own
  const said = route?.getAttribute("navigationSplit"), explicit = splitWidth(said), named = explicit > 0;
  const asked = named || said === "split" || !!ownPlaceholder(route);
  const found = route && said !== "none" && !sheet(route) ? pushingList(route) : null;
  const placed = asked && route && said !== "none" && !sheet(route) && /^(absolute|fixed)$/.test(ownPosition(route));
  const atFold = placed ? foldColumns(route) : null;
  const width = atFold ? atFold.list : placed && wide() ? named ? explicit : 320 : 0;
  if (route && found && (width || splitLists.has(route))) {
    splitLists.set(route, found.list);
  } else if (route) {
    splitLists.delete(route);
  }
  return {
    width,
    // Where the detail starts: after the fold's gap at the fold, else beside the list
    detail: atFold?.detail ?? width,
    list: found?.list,
    rows: found?.rows ?? []
  };
}
function captureRow(event) {
  pressedRow = null;
  if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
    return;
  }
  const route = event.target.closest?.("[data-exact-split=\"list\"]"), list = route && splitLists.get(route);
  if (!list || !root.contains(route)) {
    return;
  }
  let owner = event.target;
  while (owner && owner !== list && rowPress(owner) === null && !rowHref(owner)) {
    owner = owner.parentElement;
  }
  if (owner?.matches("a[href]") && (owner.target && owner.target !== "_self" || owner.hasAttribute("download"))) {
    return;
  }
  if (listRows(list).some((r) => r.el === owner && r.press === "true")) {
    const candidate = pressedRow = {
      row: owner,
      list,
      route,
      from: last?.url,
      event
    };
    // Qualification below reads the dispatch itself. This timer only releases the
    // retained Event after the dispatch; it does not extend row ownership.
    setTimeout(() => {
      if (pressedRow === candidate) {
        pressedRow = null;
      }
    }, 0);
  }
}
/** Href rows restore from retained visits. Action-only rows remember a router change made inside a normal click dispatch. */
function detailRows(routes, found) {
  if (!SPLITS) {
    return;
  }
  for (const route of routes.slice(1)) {
    const id = route.getAttribute("navigationKey"), url = visits.get(id);
    let action = actionRows.get(route);
    if (pendingRow?.id === id && pendingRow.url === url) {
      action = pendingRow;
    }
    const valid = action && action.route === routes[0] && action.list === found.list && action.url === url && found.rows.some((r) => r.el === action.row && r.press === "true");
    if (valid) {
      actionRows.set(route, action);
    } else {
      actionRows.delete(route);
    }
    const link = found.rows.find((r) => r.press === null && linked(r.href) && r.href === url)?.el;
    const row = link ?? (valid ? action.row : null);
    if (row) {
      rowOf.set(route, row);
    } else {
      rowOf.delete(route);
    }
  }
}
/** Routes and panels excluded from input or document fields. Only input keeps a visible split list live. */
function unselectedWithin(nav, keepList) {
  const key = nav.getAttribute("navigationKey"), panels = panelsOf(nav), stacks = panels.length ? panels.map(routesIn) : [routesIn(nav)];
  const at = stacks.findIndex((routes) => routes.some((r) => r.getAttribute("navigationKey") === key)), routes = stacks[at] ?? [], top = routes.find((r) => r.getAttribute("navigationKey") === key);
  const inspecting = keepList && top?.getAttribute("data-exact-split") === "inspector";
  const beside = keepList && routes[0]?.getAttribute("data-exact-split") === "list" && (!sheet(top) || inspecting) ? routes[0] : top;
  const detail = inspecting ? routes.findLast((r, i) => i > 0 && i < routes.indexOf(top) && r.getAttribute("data-exact-split") === "detail") : top;
  return at < 0 ? [] : [...panels.filter((_, i) => i !== at), ...routes.filter((r) => r !== top && r !== beside && r !== detail)];
}
export function unselected(nav) {
  return unselectedWithin(nav, true);
}
export function unselectedForHead(nav) {
  return unselectedWithin(nav, false);
}
export function routeFlags(root) {
  const off = new Set([...root.querySelectorAll("[navigationBack]")].flatMap((nav) => unselected(nav))), seen = new Map();
  const at = (el) => {
    if (!el || el === root) {
      return 0;
    }
    let v = seen.get(el);
    if (v === undefined) {
      seen.set(el, v = Math.max(off.has(el) ? el.style.visibility === "hidden" ? 2 : 1 : 0, at(el.parentElement)));
    }
    return v;
  };
  return at;
}
// LLP 1153 D8 — both runtimes' agent `tree` flags an element as the projection left the page, for one read: 1 (`inactive`) under a route or panel `unselected` names, which a split's list beside its detail is not; 2 (`hidden` too) where the projection hid that route, every one but a page a sheet covers
const routesOf = (nav) => stacksOf(nav).find((routes) => routes.some((r) => r.getAttribute("navigationKey") === nav.getAttribute("navigationKey"))) ?? [];
/** The selected stack through its top. Inputs can read it before this module has projected the tree. */
export function focusStack(nav) {
  const key = nav.getAttribute("navigationKey"), projected = shownRoutes.get(nav), top = projected?.at(-1);
  if (top && top.getAttribute("navigationKey") === key &&
      projected.every((route) => route.isConnected && nav.contains(route) && !leaving(route))) {
    return projected;
  }
  const routes = routesOf(nav);
  return routes.slice(0, routes.findIndex((route) => route.getAttribute("navigationKey") === key) + 1);
}
const selectedRoute = (nav) => routesOf(nav).find((r) => r.getAttribute("navigationKey") === nav.getAttribute("navigationKey"));
const browserIndex = () => globalThis.navigation?.currentEntry?.index ?? null;
export function historyURL(path) {
  // (exported for its test) the document's URL with the route's path, query and fragment: History refuses a URL whose userinfo differs (HTML, "can have its URL rewritten")
  // "/." keeps a leading "//" a path, as the router has it (route/src/location.rs): the URL parser drops the dot segment, where alone it would read "//b" as a host
  const facts = AGENT_ADMITTED ? launched() : null, url = new URL(location.href), route = new URL(path.startsWith("/") ? "/." + path : path, url);
  url.pathname = route.pathname;
  url.search = route.search;
  url.hash = route.hash;
  // Carry exactly the drive's launch parameters: a listed name the launch lacks is the app's, which the launch route
  // leaves out (`launchLocation`) and a reload would read as the drive's
  if (AGENT_ADMITTED && ["", "1"].includes(facts?.get("agent"))) {
    url.search = editQuery(route.search, agentParameters, agentParameters.filter((key) => facts.has(key)).map((key) => [key, facts.get(key)]));
  }
  return url.href;
}
/** Whether `e` scrolls the page by the person: a wheel, a touch's move, a key that scrolls, or a press on a scrollbar. A
* `scroll` event cannot say: the page's own scrolls (a fragment's, scroll anchoring, a clamp) are trusted events too. */
const byPerson = (e, el = e.target) => e.type === "keydown" ? /^(Arrow(Up|Down|Left|Right)|Page(Up|Down)|Home|End| )$/.test(e.key) && !el.closest?.("input, textarea, select, [contenteditable]") : e.type !== "pointerdown" || el instanceof Element && ((b) => e.clientX - b.left >= el.clientLeft + el.clientWidth || e.clientY - b.top >= el.clientTop + el.clientHeight)(el.getBoundingClientRect());
const stamp = (index, op) => ({ exact: index, id: op.top, url: op.url, ...placeOf(op) });
/** A route's Back control, the selected route's unless named (1035.001 D1: the `id` the root's `navigationBack` names), pressable or not: the route's own, else one in no route at all (a header the routes share), as iOS resolves it (NavigationBack.control); another route's is that route's. */
const backControl = (nav, route = selectedRoute(nav), name = nav?.getAttribute("navigationBack") ?? null) => route && name !== null ? route.querySelector(`[id="${CSS.escape(name)}"]`) ?? [...nav.ownerDocument.querySelectorAll(`[id="${CSS.escape(name)}"]`)].find((control) => [null, nav].includes(control.closest("[navigationKey]"))) ?? null : undefined;
// LLP 1116.000 D4: Back belongs to the header shadow root; bar items proxy the authored controls.
const BACK = `<style>button{all:unset;display:inline-flex;align-items:center;gap:6px;flex:none;vertical-align:middle;margin-inline:-6px 6px;padding:4px 8px 4px 4px;border-radius:8px;cursor:pointer;white-space:nowrap;-webkit-user-select:none;user-select:none}button[hidden],span[hidden]{display:none}button:focus-visible{outline:2px solid var(--exact-accent,AccentColor);outline-offset:1px}button:active>*{opacity:var(--exact-back-press,.5)}svg{width:1em;height:1em;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}button[data-rtl] svg{scale:-1 1}</style><button part="back" type="button"><svg viewBox="4 4 16 16" aria-hidden="true"><path d="M19 12H5m6-6-6 6 6 6"/></svg><span></span></button><slot></slot>`;
const headerOf = (route) => liveChildren(route).find((child) => child.localName === "header");
const authored = "[data-exact-said~=\"appearance\"]";
// a header or a node in one whose author wrote `appearance: none` (element.rs)
// @ref LLP 1153 D8 — a route's header holding a `nav` anywhere (a popover's too), or more than one link outside a `popover` or `dialog` in it (a menu's links are its button's, as an app bar's are), is a site's, marked `data-exact-site`: drawn as written (index.html, neutral.css), as one whose author wrote `appearance: none` is, it is no app bar and holds no Back. document_bars.rs `site_header` is the Rust renderer's rule.
const siteHeader = (header, links = 0) => {
  const holds = (el, menu) => [...el.children].some((child) => {
    if (leaving(child)) {
      return false;
    }
    const inMenu = menu || child.matches("[popover], dialog");
    return child.localName === "nav" || !inMenu && child.matches("a[href], [role=link]") && ++links > 1 || holds(child, inMenu);
  });
  return holds(header, false);
}, markSites = (route) => {
  for (const child of liveChildren(route)) {
    if (child.localName === "header") {
      child.toggleAttribute("data-exact-site", siteHeader(child));
    }
  }
}, asWritten = (header) => header.matches(`${authored}, [data-exact-site]`);
// The items of the bar iOS makes of a shown `header`, or null where it makes none: kernel/src/bars.rs `header_bar`,
// ported to the elements both runtimes write alike, since the JS target keeps no kernel to ask. `walk` is `Walk::walk`:
// a bar's header holds one heading, or none and only what the bar places (`unplaced`: a node that is no box), and an item is a pressable it reaches, not the title's, or a disabled button. A header drawn as written is no bar.
function barItems(route, header) {
  if (route.getAttribute("data-navigationbar") === "none" || liveChildren(route)[0] !== header || asWritten(header)) {
    return null;
  }
  const heading = "[data-exact-text][role=heading]", press = "[data-exact-on~=\"press\"]", layer = (el) => el.matches("[popover], dialog");
  const holds = (el) => [...el.children].some((child) => !leaving(child) && !layer(child) && (child.matches(heading) || holds(child)));
  const disabled = (el) => el.matches("button[disabled]") && !el.hasAttribute("role") && root?.getAttribute("aria-busy") !== "true";
  // `fact::DISABLED`, dimmed whether or not it presses; a `button` element carries no `role` unless it has another one (element.rs); until input is ready, the glue disables every control itself (glue.js)
  // `fact::BOX`: a plain box, a `div` that is no text or a semantic box (element.rs `element`)
  const box = (el) => el.localName === "div" ? !el.hasAttribute("data-exact-text") : /^(main|header|nav|section|footer|article|aside)$/.test(el.localName);
  let headings = 0, tap = null, placed = 0, unplaced = false, searches = 0, tablists = 0;
  const items = [], walk = (node) => {
    for (const child of node.children) {
      if (leaving(child) || layer(child)) {
        continue;
      }
      if (child.matches(`[role=tablist], input[type="search"], ${authored}`)) {
        placed++;
        // The bar has one place for a search field and one for a tablist: a second is unplaced. One its author keeps in the page takes neither.
        if (!child.matches(authored) && (child.matches('input[type="search"]') && searches++ || child.matches("[role=tablist]") && tablists++)) unplaced = true;
        continue;
      }
      // a layer, the bar's segments, its search field, or what its author wrote `appearance: none` on (iOS projects none of it): no item
      if (child.matches(heading)) {
        headings++;
      } else if (child.matches(press) || opens(child) || disabled(child) && !holds(child)) {
        if (!tap && child.matches(press) && holds(child)) {
          walk(tap = child);
        } else {
          items.push(child);
        }
      } else if (child.matches("[role=status]") && !holds(child)) {
        placed++;
      } else {
        unplaced ||= !box(child);
        walk(child);
      }
    }
  };
  walk(header);
  return headings === 1 || headings === 0 && !unplaced && (items.length > 0 || placed > 0) ? items : null;
}
/** Mark every route's bar and site header on a page rendered ahead of time (host/web-js/render.mjs), which runs no projection, as document.rs marks them. */
export function markBars(node) {
  for (const child of node.children) {
    if (child.hasAttribute("navigationKey")) {
      markSites(child);
    }
    const header = child.hasAttribute("navigationKey") && !child.hasAttribute("navigationBack") && headerOf(child);
    if (header) {
      header.toggleAttribute("data-exact-bar", !!barItems(child, header));
    }
    markBars(child);
  }
}
// Whether a button is a header's item with no press of its own by what it names: a popover it shows or toggles, or a
// dialog it shows modally or closes (kernel/src/bars.rs `fact::COMMANDS`).
function opens(el) {
  if (el.localName !== "button") {
    return false;
  }
  const commanded = document.getElementById(el.getAttribute("commandfor") || "");
  if (commanded) {
    const command = el.getAttribute("command") ?? "";
    return commanded.hasAttribute("popover") && /^(show|toggle)-popover$/i.test(command) || commanded.localName === "dialog" && /^(show-modal|close)$/i.test(command);
  }
  return !!document.getElementById(el.getAttribute("popovertarget") || "")?.hasAttribute("popover") && !/^hide$/i.test(el.getAttribute("popovertargetaction") ?? "");
}
// LLP 1115.000 D4.1: title precedence is authored head, visible route heading, then app name.
const titleOf = (route) => {
  for (const el of headerOf(route)?.getElementsByTagName("*") ?? []) {
    if (el.matches("h1, h2, h3, h4, h5, h6, [role=heading]") && live(el)) return el.textContent.trim();
  }
  return "";
};
let saidTitle = null, appName = null, title = null;
// The first navigation root is found by a selector, which the server renderer's DOM answers too (web-js/dom.js): the
// page's title is settled after every commit, and a walk in script is a millisecond for each 2,500 elements on a phone.
export function routeTitle(root) {
  const nav = root?.querySelector("[navigationBack]");
  return nav ? titleOf(selectedRoute(nav)) || null : null;
}
export function pageTitle(said = saidTitle) {
  saidTitle = said;
  appName ??= document.querySelector("meta[property=\"og:site_name\"]")?.content ?? document.title;
  title = said ?? routeTitle(root) ?? appName;
  if (document.title !== title) {
    document.title = title;
  }
}
// What a view's head tags say beside its head's fields (head-tags.js): the page's title as `pageTitle` last set it
// (`document.title` collapses its spaces), the app's name, and the page's address: the top visit's, which the
// browser's own lags while it makes a traversal, and with no router the document's.
export const pageSaid = () => (title ?? pageTitle(), [title, appName, (last?.url ?? location.pathname + location.search).split("#")[0]]);
const barHeights = new WeakMap(), clearBars = new WeakMap(), pendingBars = new Set();
let barResized, barFrame = 0;
/** A route that says `navigationBar="transparent"` lays its bar over its top, clear (neutral.css), as iOS gives the bar
 * a clear scroll-edge appearance and insets no content (NavigationBarIOS.swift `transparentBar`): what follows the bar
 * in the route reads the bar's height, which the route holds as `--exact-bar-height` and which holds the top inset
 * the bar pads by, or that inset where it is deeper, and the bar reads the route's own (LLP 1123 D17), so the inset
 * counts once; the bar is `scrolled` while content is under it. A header iOS makes no bar of keeps its place. The
 * heights and the scrollers' places are read from layout in the frame after the commit, every bar's before any height
 * is written. A ResizeObserver says when to read again, never what the height is: it reports no size for an inline
 * header. */
function clearBar(route) {
  if (!CLEAR_BARS) {
    return;
  }
  const header = headerOf(route), clear = !!header && route.getAttribute("data-navigationbar") === "transparent" && liveChildren(route)[0] === header && !asWritten(header);
  for (const el of viewChildren(route)) {
    if (el.hasAttribute("data-exact-clear") && !(clear && el === header)) {
      // A leaving header keeps its clear paint until it is removed
      if (!leaving(el)) {
        el.removeAttribute("data-exact-clear");
      }
      barResized?.unobserve(el);
      clearBars.delete(el);
    }
  }
  if (!clear) {
    if (barHeights.has(route)) {
      drop(route, "--exact-bar-height");
      route.removeAttribute("data-exact-bar-route");
      barHeights.delete(route);
    }
    pendingBars.delete(route);
    return;
  }
  if (!clearBars.has(header)) {
    barResized ??= watchClearBars();
    clearBars.set(header, route);
    header.setAttribute("data-exact-clear", "");
    barResized?.observe(header, { box: "border-box" });
  }
  pendingBars.add(route);
  if (!barFrame) barFrame = requestAnimationFrame(() => {
    barFrame = 0;
    measureBars();
  });
}
function measureBars() {
  const routes = [...pendingBars].filter(route => route.isConnected);
  pendingBars.clear();
  const facts = routes.map(route => {
    const header = headerOf(route);
    return clearBars.has(header) ? { route, header, height: header.offsetHeight, scrolled: (contentScroller(route) ?? document.scrollingElement)?.scrollTop > 0 } : null;
  });
  for (const fact of facts) {
    if (!fact) continue;
    const { route, header, height, scrolled } = fact;
    // Owned, so a write of the route's whole inline style keeps it (inputs.js)
    barHeights.set(route, height);
    own(route, "--exact-bar-height", `${height}px`);
    route.setAttribute("data-exact-bar-route", "");
    header.setAttribute("data-exact-clear", scrolled ? "scrolled" : "");
  }
}
function watchClearBars() {
  document.addEventListener("scroll", () => {
    const facts = [...root.querySelectorAll("[data-exact-clear]")].map(header => {
      const route = clearBars.get(header);
      return route && { header, scrolled: (contentScroller(route) ?? document.scrollingElement)?.scrollTop > 0 };
    });
    for (const fact of facts) {
      if (fact) fact.header.setAttribute("data-exact-clear", fact.scrolled ? "scrolled" : "");
    }
  }, { capture: true, passive: true });
  return globalThis.ResizeObserver ? new ResizeObserver((entries) => {
    // A header's first report follows the frame that measured it. A height already written is not measured again:
    // writing one restyles its whole route.
    for (const { target } of entries) {
      const route = clearBars.get(target);
      if (route?.isConnected && barHeights.get(route) !== target.offsetHeight) {
        pendingBars.add(route);
      }
    }
    measureBars();
  }) : null;
}
/** What a projection reads before it writes any presentation: for each navigation root its stacks and the route each
 * shows, the computed styles the presentation follows (kept as values, since computed styles are live), and `leaving`,
 * the panels and routes it hides, which focus leaves. A root with no route to show has no `key` and is left as it is. */
function readProjections(root, log) {
  const projections = [...root.querySelectorAll("[navigationBack]")].map((nav) => {
    const [list, panels] = tabsOf(nav);
    return { nav, list, panels, stacks: panels.length ? panels.map(routesIn) : [routesIn(nav)], leaving: [] };
  });
  // A mark is its header's while that header holds it and is its route's, above the root of a stack this pass projects;
  // any other (a portal moved the control, a header took its place, the route became the root) goes before any read
  const declares = ({ stacks }, k) => stacks.some((routes) => routes.some((route) => route.getAttribute("navigationKey") === k));
  const roots = new Set(projections.filter((p) => declares(p, p.nav.getAttribute("navigationKey")) || (shown.get(p.nav) ?? []).some((k) => declares(p, k))).flatMap(({ stacks }) => stacks.map((routes) => routes[0])));
  if (BARS) for (const el of root.querySelectorAll("[data-exact-bar-back]")) {
    const header = barOwners.get(el), route = header?.parentElement?.closest("[navigationKey]");
    if (!(header?.contains(el) && route && headerOf(route) === header && !roots.has(route)) && live(el)) {
      el.removeAttribute("data-exact-bar-back");
    }
  }
  if (TABS) for (const { nav, list } of projections) placeTabBar(nav, list, wide());
  // Placing a root's bar restyles the page, so every root is placed before any computed style is read.
  for (const projection of projections) {
    const { nav, panels, stacks } = projection, named = (k) => (route) => route.getAttribute("navigationKey") === k;
    const declared = (k) => stacks.some((routes) => routes.some(named(k)));
    let key = nav.getAttribute("navigationKey");
    if (!declared(key)) {
      if (refused.get(nav) !== key) {
        refused.set(nav, key);
        log(`navigationKey "${key}" matches no route among the root's children or those of the tabpanels its tablist names; the stack is unchanged`);
      }
      // @ref LLP 1035.001 D1 — left alone, less the routes that left the tree: the deepest of the stack last shown
      // still declared is selected, so a closed sheet or a popped screen never leaves the route beneath it inert.
      key = (shown.get(nav) ?? []).findLast(declared);
      if (key === undefined) {
        continue;
      }
    } else {
      refused.delete(nav);
    }
    const at = stacks.findIndex((routes) => routes.some(named(key)));
    const facts = stacks.map((routes, stack) => {
      // The selected stack shows the route the root names; another keeps its top laid out.
      const selected = stack === at ? routes.findIndex(named(key)) : routes.length - 1;
      // A route pushed inside a sheet is presented as that sheet is: what the sheet covers shows beneath it.
      const host = sheetAt(routes, selected), presented = host >= 0 ? host : selected, over = routes.map(overPage);
      const found = splitOf(routes), inspector = SPLITS && SHEETS && found.width ? inspectorColumn(routes, selected, presented, over, found.detail) : -1;
      const live = found.width && (!sheet(routes[presented]) || inspector >= 0);
      const detailLive = inspector >= 0 ? routes.findLastIndex((r, i) => i > 0 && i < inspector && !sheet(r) && sheetAt(routes, i) < 0) : -1;
      return {
        selected,
        presented,
        found,
        inspector,
        detailLive,
        live,
        over,
        headers: BARS ? routes.map((route) => {
          const header = headerOf(route), style = header && getComputedStyle(header);
          return style && style.display !== "none" ? { rtl: style.direction === "rtl" } : null;
        }) : []
      };
    });
    const leaving = [
      ...panels.filter((_, index) => index !== at),
      ...stacks.flatMap((routes, stack) => routes.filter((_, index) => index !== facts[stack].selected && !(facts[stack].live && index === 0) && index !== facts[stack].detailLive))
    ];
    Object.assign(projection, { key, at, facts, leaving });
  }
  return projections;
}
function appBarBack(nav, routes, index, shown, headerFact, bar) {
  if (!BARS || !bar) return;
  const headerShown = !!headerFact, route = routes[index], { header, pushed, control, inShownHeader } = bar;
  // A header iOS makes no bar of draws Back where its Back control does not show, as the settled marks leave it (iOS draws it either way)
  const items = bar.items !== undefined ? bar.items : headerShown && shown ? barItems(route, header) : null;
  const drawn = pushed && !(inShownHeader && header.contains(control.closest(authored))) && (!inShownHeader || !!items || !control.checkVisibility({ visibilityProperty: true }));
  // a control its author wrote `appearance: none` on, or an item holding it, is their Back, with no bar's beside it (iOS's `authoredBack`)
  if (shown) {
    header.toggleAttribute("data-exact-bar", !!items);
  }
  // a shown bar, whose symbols are the bar's size (neutral.css)
  let button = header.shadowRoot?.querySelector("button[part=\"back\"]");
  if (drawn && !button && !header.shadowRoot && header.attachShadow) {
    // not a shadow root of someone else's
    header.attachShadow({ mode: "open" }).innerHTML = BACK;
    button = header.shadowRoot.querySelector("button");
    button.addEventListener("click", (event) => {
      event.stopPropagation();
      appBack(viewParent(header));
    });
  }
  // A control the author disabled, or made inert in its route, leaves no Back, as `pressBack` refuses it. The glue's own
  // disabling until the page is interactive (`aria-busy`) and the inert it gives a route a sheet covers are not theirs.
  if (button) {
    button.hidden = !drawn || control?.matches(":disabled") && !nav.closest("[aria-busy=\"true\"]") || route.contains(inertAncestor(control)?.parentElement ?? null);
  }
  if (!button || button.hidden) {
    return void header.removeAttribute("data-exact-back-word");
  }
  button.toggleAttribute("data-rtl", headerFact ? headerFact.rtl : getComputedStyle(header).direction === "rtl");
  const words = control ? control.textContent.trim() : titleOf(routes[index - 1]), english = /^en\b/i.test(document.documentElement.lang || "en");
  const label = control ? words.length <= 14 ? words : english ? "Back" : "" : english ? "Back" : "", name = control ? control.getAttribute("aria-label") || words || "Back" : !english ? words || "Back" : words ? `Back to ${words}` : "Back";
  button.lastChild.hidden = !label;
  header.toggleAttribute("data-exact-back-word", !!label); // a word beside the title, which neutral.css's `:has()` cannot see here
  if (button.lastChild.textContent !== label) {
    button.lastChild.textContent = label;
  }
  if (button.getAttribute("aria-label") !== name) {
    button.setAttribute("aria-label", name);
  }
  if (control?.hasAttribute("aria-keyshortcuts") && !control.checkVisibility({ visibilityProperty: true })) {
    button.setAttribute("aria-keyshortcuts", control.getAttribute("aria-keyshortcuts"));
  } else {
    button.removeAttribute("aria-keyshortcuts");
  }
}
/** The header whose bar marked each control (`data-exact-bar-back`), which `readProjections` checks each mark against. */
const barOwners = new WeakMap();
/** Settle `routes[index]`'s header to its bar's Back mark before the projection writes or measures anything, and return
* what the bar does, or null with no header: whether it draws a Back (`pushed`), and the control's mark, `""` where the
* bar's Back stands for it, `"suppressed"` where it has none. A leaving view keeps what was last written. */
function settleBar(nav, routes, index, split, headerShown) {
  const route = routes[index], header = headerOf(route);
  if (!header) return null;
  // A route above its stack's root can hold its Back control in its bar, unless its shown header is drawn as written, wherever it stands in the route (LLP 1153 D8): its author wrote `appearance: none`, keeping the bar they drew (HeaderRule.swift `keepsAuthoredHeader`), or it is a site's. Whether the bar holds it is the header's: the control in it and one of its items.
  const barred = index > 0 && !sheet(route) && route.getAttribute("data-navigationbar") !== "none" && !(asWritten(header) && headerShown);
  // At the detail column's first route the bar draws no Back: the list beside it is its way back (LLP 1116.004 D1), and the control the bar holds shows nowhere, as iOS's bar draws no Back at N1's root. A deeper detail a row pushed has no bar Back either, but keeps its authored control, since its Back leads to the detail beneath, which nothing shows.
  const first = barred && split && index === 1, pushed = barred && !(split && (index === 1 || rowOf.has(route)));
  const control = pushed || first ? backControl(nav, route) : null, inShownHeader = headerShown && !!control && header.contains(control) && !header.contains(control.closest("[popover], dialog"));
  const items = inShownHeader ? barItems(route, header) : undefined, held = !!items?.includes(control);
  // The bar's Back stands for a held control where the header has that Back or a shadow root free to hold it
  const drawable = !!header.shadowRoot?.querySelector("button[part=\"back\"]") || !header.shadowRoot && !!header.attachShadow;
  const mark = !held ? null : first ? "suppressed" : pushed && drawable ? "" : null;
  for (const el of header.querySelectorAll("[data-exact-bar-back]")) {
    if ((el !== control || mark === null) && live(el)) {
      el.removeAttribute("data-exact-bar-back");
    }
  }
  if (mark !== null) {
    if (control.getAttribute("data-exact-bar-back") !== mark) control.setAttribute("data-exact-bar-back", mark);
    barOwners.set(control, header);
  }
  return { header, pushed, control, inShownHeader, items };
}
/** The app bar's Back on `route`, pressed: the browser's Back from its route (`popped`), applied at once: the route's control
* pressed, else the root's `navigate` with the location beneath, else the runner's own `back` (LLP 1115 D5). The
* history follows the commit as it follows any Back the app takes (`commit`). */
function appBack(route) {
  const nav = route?.parentElement?.closest("[navigationBack]");
  if (!nav || route !== selectedRoute(nav)) {
    return;
  }
  const routes = routesOf(nav), below = routes[routes.indexOf(route) - 1], id = Number(route.getAttribute("navigationKey"));
  if (!below) {
    return;
  }
  if (backControl(nav)) {
    const why = pressBack(nav);
    if (why) {
      log(`app bar: Back refused: ${why}`);
    }
    return;
  }
  const entry = written[cursor - 1], known = cursor > first && written[cursor]?.id === id && entry?.id === Number(below.getAttribute("navigationKey"));
  if (!known || navigate(entry.url.split("#")[0]) === false) {
    hostBack?.(id);
  }
  // without its fragment, which would scroll it again (LLP 1153 D5)
}
const closedNone = (route) => sheet(route) && route.getAttribute("closedby") === "none";
// A sheet's Back, as Escape asks it: its named control, else the app bar's way, as iOS's swipe down (`goBack`)
const sheetBack = (nav, route) => backControl(nav) || closedNone(route) ? pressBack(nav) : appBack(route);
/** Press the Back control wherever it is, shown or not, as UIKit's Back presses it (NavigationBack.swift `control`),
* unless it is disabled, or inert (the web's choice: iOS's Back reads no inert); else why it was not pressed. */
function pressBack(nav) {
  const route = selectedRoute(nav), control = backControl(nav);
  if (!route) {
    return "no route is selected";
  }
  if (closedNone(route)) {
    return `route ${route.getAttribute("navigationKey")} is closedby="none"`;
  }
  if (!control) {
    return `route ${route.getAttribute("navigationKey")} has no id="${nav.getAttribute("navigationBack")}" control`;
  }
  if (control.matches(":disabled") || inertAncestor(control)) {
    return `its id="${control.id}" control is disabled or inert`;
  }
  control.click();
}
// An opaque frame can stamp a browser entry even when it cannot change its address.
// If the browser refuses the stamp too, subsequent entries and traversals belong to this mirror.
function writeEntry(method, entry) {
  // The entry as written, which `commit` checks: "memory" where writes go to memory alone, else the browser's id for it
  // (or "written", where the browser lists none) while its current state is this write's
  if (memory) { entry.nid = "memory"; return; }
  const url = historyURL(entry.url);
  try { history[method](entry, "", url); } catch {
    try { history[method]({ ...entry, address: launchLocation() }, ""); } catch { memory = true; }
  }
  entry.nid = memory ? "memory" : history.state?.exact === entry.exact && history.state.id === entry.id ? globalThis.navigation?.currentEntry?.id ?? "written" : undefined;
}
function traverseBrowser(delta) {
  if (memory) return false;
  try { history.go(delta); return true; }
  catch { memory = true; return false; }
}
function go(to, from, finish = () => {}) {
  if (memory) return finish();
  const index = browserIndex();
  const current = index !== null && originIndex !== null ? index - originIndex : from;
  if (to === current) {
    finish();
    return;
  }
  echo = { index: to, finish };
  if (!traverseBrowser(to - current)) {
    echo = null;
    finish();
  }
}
function commit(op, carried) {
  for (const id of op.removed) {
    gone.add(id);
  }
  if (first === null) {
    first = 0;
    originIndex = browserIndex();
    written[0] = stamp(0, op);
    writeEntry("replaceState", written[0]);
    // After a reload, this document's entries before the current one (`launchVisits`) are the page's too, newest first,
    // as far as each is at the URL of the visit beneath the one after it: Back, the app bar's as well as the browser's,
    // then steps back to it rather than pushing it (#527). The JS target's launch builds the stack from those entries.
    const before = launchVisits(), beneath = op.visits ?? [];
    for (let k = 1, at = beneath.findIndex(([id]) => id === op.top) - 1; k <= before.length && at >= 0; k++, at--) {
      if (canonicalOf(before[before.length - k].split("#")[0]) !== beneath[at][1]) {
        break;
      }
      written[-k] = { exact: -k, id: beneath[at][0], url: before[before.length - k] };
      first = -k;
    }
  } else if (written[cursor]?.id === op.top && !(pop === null && written[cursor].url !== op.url && written[cursor].url.split("#")[0] === op.url.split("#")[0])) {
    // another fragment on the visit shown, or none, is one more browser entry of it, as a same-document link's is (LLP 1153 D5)
    // and one whose visit now stands elsewhere (a restored router can mint its id again there) is stamped again
    if (written[cursor].url !== op.url || misplaced(written[cursor], op)) { restamped(navigation.places, cursor, written[cursor].url, op.url); writeEntry("replaceState", written[cursor] = stamp(cursor, op)); }
  } else {
    let j = cursor;
    while (j > first && gone.has(written[j]?.id)) {
      j--;
      if (written[j]?.id === op.top) {
        const from = cursor;
        cursor = j;
        navigation.places?.left(from, carried);
        landed(navigation.places, written[j], j, op.url, false);
        // The entry gone back to takes the top's url when that changed in the same commit (`replace(back(r), u)`).
        // An entry a reload left, or one whose visit a commit placed elsewhere, holds a stale stamp: stamped again.
        return go(j, from, () => {
          if (written[j].url !== op.url || misplaced(written[j], op) || !memory && (history.state?.exact !== j || history.state.id !== written[j].id)) { writeEntry("replaceState", written[j] = stamp(j, op)); }
        });
      }
    }
    // A new visit in the place of the one shown takes its entry (history-replace.js)
    if (replaces(op, { written, cursor, memory, traversing: waiters.size > 0 }, canonicalOf)) {
      writeEntry("replaceState", written[cursor] = stamp(cursor, op));
      globalThis.exact?.fragment?.forget(cursor);
      navigation.places?.renewed(cursor, cursor);
      return;
    }
    for (const index of Object.keys(written)) { if (Number(index) > cursor) { delete written[index]; } }
    written.length = Math.max(0, cursor + 1);
    op.pushed = written[cursor]?.id === op.top;
    navigation.places?.left(cursor, op.pushed ? navigation.places.sample() : carried);
    written[++cursor] = stamp(cursor, op);
    // `pushed`: an entry of the visit shown, whose place fragment.js keeps
    writeEntry("pushState", written[cursor]);
    globalThis.exact?.fragment?.forget(cursor);
    navigation.places?.renewed(cursor);
  }
}
function popped({ j, state, url, ua, sample = null }) {
  const entry = written[j];
  const owned = entry && state?.exact === j && state.id === entry.id && state.url === entry.url;
  // After a reload a URL-less stamp can outlive the in-memory entry that wrote it.
  const stamped = state?.address === url && Number.isInteger(state?.exact) && typeof state.url === "string";
  const target = owned ? entry.url : stamped ? state.url : url;
  const nav = root.querySelector("[navigationBack]");
  const routes = routesOf(nav), selected = routes.indexOf(selectedRoute(nav));
  // A completed pop presses the selected route's Back control; a route with none still goes back by the root's `navigate`
  // with the entry's URL. Unheard, a Back one entry down is the platform's own, as iOS's (NavigationBack.way): the route's
  // control pressed (disabled, or closedby="none", refuses), else the runner's `back` from the visit the entry left (LLP 1115 D5), however routes are keyed. That `back` lands on the visit beneath the one shown in its stack, which is the entry's (`under`) until the app's own `go` drops the entry's visit: then the entry is an address. It is told the entry, whose fragment a page with no navigation root takes (router.js `hostBack`). Any other entry unheard (that one, Forward, or more than one away) is the platform's own navigation there, told the entry's visit (LLP 1115.000 D4.3; router.js `hostGo`). An entry given to `navigate` at the URL already shown, which this page did not write or which holds the visit shown or one the router no longer holds, is accepted though nothing changed: a `replace` can give the only entry a reload wrote the URL of the one beneath it, and refusing would hold Back there. An earlier visit at that URL is still refused: accepting it would leave the visits after it on the stack.
  const step = owned && j === cursor - 1 && entry.id !== written[cursor]?.id, beneath = step && selected > 0 && routes[selected - 1].getAttribute("navigationKey") === String(entry.id), under = step && placeOf(last ?? {}).beneath?.split(",").at(-1) === String(entry.id);
  let back = beneath && !!backControl(nav), own = false, why = null;
  pop = { ua, target, entry: owned ? entry : stamped ? state : null };
  try {
    if (back) {
      why = pressBack(nav);
    } else if (navigate(target) === false) {
      own = true;
      back = step && (!!backControl(nav) || closedNone(selectedRoute(nav)));
      if (back) {
        why = pressBack(nav);
      } else if (under) {
        hostBack?.(written[cursor].id, target, entry.id);
      } else {
        hostGo?.(target, owned ? entry.id : undefined);
      }
    }
    const accepted = back ? last?.top === entry.id : (pop.op ?? (!owned || entry.id === last?.top || !last?.visits?.some(([id]) => id === entry.id) ? last : null))?.url === target;
    if (accepted) {
      const from = cursor;
      cursor = j ?? cursor;
      if (cursor !== from) { navigation.places?.left(from, sample); landed(navigation.places, written[cursor], cursor, last.url, true); }
      first = Math.min(first, cursor);
      written[cursor] = stamp(cursor, last);
      go(cursor, j ?? cursor, () => writeEntry("replaceState", written[cursor]));
      if (!pop.op) globalThis.exact?.fragment?.traverse(root, last, navigation, log);
    } else if (pop.op) {
      const op = pop.op;
      navigation.places?.echoed(op);
      pop = null; // A redirected traversal commits from the restored entry, including in memory, with its sample.
      if (j !== null && j !== cursor) {
        go(cursor, j, () => commit(op, sample));
      } else {
        writeEntry("replaceState", written[cursor]);
        commit(op, sample);
      }
    } else {
      if (back) {
        log(`history: Back refused: ${why ?? `pressing the Back control did not select entry ${entry.id}`}; restoring the entry`);
      } else {
        log(`history: ${own ? `${step ? "Back to" : "navigate"} ${JSON.stringify(target)} refused: the navigation root has no navigate handler (navigate=…), and the runner's own ${under ? `back from visit ${written[cursor].id}` : "go there"} committed no router change` : `${beneath ? `Back to ${JSON.stringify(target)} refused: route ${nav.getAttribute("navigationKey")} has no id="${nav.getAttribute("navigationBack")}" control, and` : `navigate ${JSON.stringify(target)} refused:`} the navigation root's navigate handler (navigate=…) committed no router change, or the root has none`}; restoring the entry`);
      }
      if (j !== null && j !== cursor) {
        go(cursor, j);
      } else {
        writeEntry("replaceState", written[cursor]);
      }
    }
  } finally {
    pop = null;
  }
}
function drain() {
  if (draining || echo !== null) {
    return;
  }
  draining = true;
  try {
    for (let item; queue.length && echo === null;) {
      item = queue.shift();
      if (item.op) {
        commit(item.op);
      } else {
        popped(item);
      }
    }
  } finally {
    draining = false;
  }
}
const settled = () => {
  if (echo === null && !queue.length) {
    for (const finish of [...waiters]) {
      finish();
    }
  }
};
export const navigation = {
  get entry() { return pop?.entry ?? written[cursor]; },
  samePage(url) { return canonicalOf(url) === navigation.entry?.url.split("#")[0]; },
  /** The router's form of a path and query, which an entry's `url` is in. */
  canonical: (location) => canonicalOf(location),
  personScrolls: 0,
  // the person's scrolls (`byPerson`) from the page's start: one after a navigation asked a fragment's scroll cancels it (fragment.js, LLP 1153 D5)
  /** The JS target's places of the page by entry (document-scroll.js `Places`), which this owner tells when the page has
   * left an entry, by a navigation that stands, and when it has come back to one. */
  places: null,
  /** Whether a traversal is under way: the browser's own, until the task that dispatched its `popstate` ends, after
   * which the browser has restored the entry's scroll position, or the echo of one the app made. */
  get settling() {
    return popping || echo !== null;
  },
  /** The Back or Forward being dispatched (`popped`), else null: `ua` when the browser animated it (`hasUAVisualTransition`).
  * A commit made then mirrors its router at once, before a view transition may defer its tree update (router.js `traversal`). */
  get traversing() {
    return pop;
  },
  /** Whether the Back or Forward under way lands on its entry: the app answered it with no navigation elsewhere. */
  get returning() {
    return !!pop && (!pop.op || pop.op.url === pop.target || pop.op.top === pop.entry?.id);
  },
  // A view transition or module load may defer a click's tree update until after dispatch.
  holdLink() {
    return heldLink ?? (pressedLink?.event.eventPhase ? pressedLink : null);
  },
  withLink(link, update) {
    const was = heldLink;
    heldLink = link;
    try { return update(); } finally { heldLink = was; }
  },
  /** `dispatch(location)` is false when no `navigate` handler heard it; `back(id, location, visit)` is the runner's own `back` from visit `id`, told the entry a browser's Back went to as `goTo` is, `goTo(location, visit)` its own navigation there, `visit` the one an entry it is for holds;
   * `canonical(location)` is the router's form of a path and query (route/src/location.rs `canonical`). */
  connect(hostRoot, dispatch, journal, back = null, goTo = null, matchesRoute = () => false, waitForActivation = false, canonical = (location) => location) {
    root = hostRoot;
    navigate = dispatch;
    log = journal;
    hostBack = back;
    hostGo = goTo;
    routeMatches = matchesRoute;
    canonicalOf = canonical;
    for (const type of [
      "wheel",
      "touchmove",
      "keydown",
      "pointerdown"
    ]) {
      addEventListener(type, (e) => {
        if (byPerson(e)) {
          navigation.personScrolls++;
        }
      }, {
        capture: true,
        passive: true
      });
    }
    if (waitForActivation) {
      activationRequired.add(hostRoot);
      activated.delete(hostRoot);
    } else {
      activationRequired.delete(hostRoot);
      activated.add(hostRoot);
    }
    // Capture before either target's link listener commits. Early replay before connect has no action-row association.
    if (SPLITS) {
      document.addEventListener("click", captureRow, true);
    }
    document.addEventListener("click", captureLink, true);
    document.addEventListener("dragstart", (event) => {
      // A node an author made draggable, an SVG element's mark skipped as drag-out.js skips it, drags with what is inside it, unless a press lies between (LLP 1094.000 D6, D8).
      let source = event.target.closest?.('[draggable="true" i]'), press = event.target.closest?.('button, a[href], [data-exact-on~="press"]');
      while (source?.namespaceURI === "http://www.w3.org/2000/svg") source = source.parentElement?.closest('[draggable="true" i]');
      const spared = source && (!press || press === source || press.contains(source));
      if (event.isTrusted !== false && root.contains(event.target) && event.target.matches?.("img[data-symbol-source], :is(button, a[href], [data-exact-on~=\"press\"]) img") && !spared) {
        event.preventDefault();
      }
    });
    // @ref LLP 1115.000 D4.14 — symbols and images inside pressables do not start picture drags.
    if (TABS || SPLITS) {
      globalThis.matchMedia?.(WIDE).addEventListener?.("change", () => navigation.project(root, log));
      if (SPLITS && SHEETS) addEventListener("resize", () => { if (root?.querySelector('[data-navigationinspector="true"],[navigationInspector="true"]')) navigation.project(root, log); });
      onFold(() => navigation.project(root, log));
    }
    addEventListener("popstate", (event) => {
      if (!last) {
        return;
      }
      // The browser restores the entry's scroll position once this event is dispatched, in the same task (HTML, "update
      // document for history step application")
      popping = true;
      setTimeout(() => {
        popping = false;
        navigation.places?.settle();
      });
      const index = browserIndex();
      // A browser traversal after writes stopped has no index in the memory stack.
      const j = memory ? null : index !== null && originIndex !== null ? index - originIndex : Number.isInteger(event.state?.exact) ? event.state.exact : null;
      if (echo !== null && j === echo.index) {
        navigation.places?.echoed();
        const finish = echo.finish;
        echo = null;
        finish();
        drain();
        settled();
        return;
      }
      // Not an echo of the app's own Back, which has shown its route already: the page's place in the entry it may leave,
      // before the router hears it and the browser restores the next entry's
      queue.push({
        j,
        state: event.state,
        url: launchLocation(),
        ua: event.hasUAVisualTransition,
        sample: navigation.places?.sample() ?? null
      });
      if (echo !== null) {
        const pending = echo;
        echo = null;
        go(pending.index, j ?? cursor, pending.finish);
      }
      drain();
      settled();
    });
    if (SHEETS) {
      watchSheetDismiss(root, {
        selectedRoute, routesOf, sheetAt, sheet, inertAncestor, closedNone, backControl, sheetBack, navigate,
        beneathUrl(below) {
          const id = Number(below?.getAttribute("navigationKey"));
          if (Number.isFinite(id)) for (let k = cursor - 1; k >= first; k--) if (written[k]?.id === id) return written[k].url.split("#")[0];
          return null;
        },
      });
    }
  },
  /** Enable projection after a target has adopted its served DOM, then make the first projection. */
  activate(hostRoot = root, journal = log) {
    activated.add(hostRoot);
    navigation.project(hostRoot, journal);
  },
  reset(op = null) {
    refused = new WeakMap();
    splitLists = new WeakMap();
    rowOf = new WeakMap();
    actionRows = new WeakMap();
    pressedRow = pendingRow = null;
    pressedLink = heldLink = null;
    reportedLinkPop = false;
    duplicateIds = new WeakMap();
    visits = new Map((op?.visits ?? []).map(([id, url]) => [String(id), url]));
    if (op && written[cursor]?.id === op.top) {
      return;
    }
    last = null;
    written = [];
    gone = new Set();
    cursor = 0;
    first = null;
    originIndex = null;
    memory = false;
    echo = null;
    pop = null;
    queue.length = 0;
    for (const finish of [...waiters]) {
      finish();
    }
  },
  apply(op) {
    const link = navigation.holdLink();
    pressedLink = null;
    if (!reportedLinkPop && !pop && link && link.from === last?.top &&
        link.at === visits.get(String(op.top)) && op.removed.includes(link.from)) {
      reportedLinkPop = true;
      log(`navigation: link ${JSON.stringify(link.url)} popped the stack to a retained visit`);
    }
    [op.held, visits] = [visits, new Map((op.visits ?? []).map(([id, url]) => [String(id), url]))]; // `held`: those before it
    pendingRow = SPLITS && pressedRow && pressedRow.event.eventPhase !== 0 && op.url !== pressedRow.from ? {
      row: pressedRow.row,
      list: pressedRow.list,
      route: pressedRow.route,
      id: String(op.top),
      url: op.url
    } : null;
    pressedRow = null;
    last = op;
    if (pop) {
      pop.op = op;
      op.traversal = true;
      for (const id of op.removed) {
        gone.add(id);
      }
    } else {
      // a traversal's scroll puts back the visit's place (fragment.js)
      queue.push({ op });
      drain();
    }
  },
  project(root, log) {
    if (activationRequired.has(root) && !activated.has(root)) {
      return;
    }
    if (BARS) {
      for (const route of root.querySelectorAll("[navigationKey]")) {
        markSites(route);
      }
    }
    // site headers, under a root with no `navigationBack` too
    let projections = readProjections(root, log);
    // Focus leaves what the projection hides. A blur handler may commit, and that commit projects, so nothing read
    // before a blur is written after it: everything is read again. A focus that its blur does not move stays.
    const tried = new Set(), held = () => projections.some(({ leaving }) => leaving.some((el) => el.contains(document.activeElement)));
    while (held() && !tried.has(document.activeElement)) {
      tried.add(document.activeElement);
      document.activeElement.blur();
      projections = readProjections(root, log);
    }
    // Each projected stack's rows and bars, settled before the pass writes, so what it reads (an anchor, a control) is this pass's
    const bars = new Map();
    for (const { nav, stacks, facts } of projections.filter(({ key }) => key !== undefined)) {
      for (const [stack, routes] of stacks.entries()) {
        const { found, headers } = facts[stack];
        detailRows(routes, found);
        if (BARS) for (const index of routes.keys()) {
          bars.set(routes[index], settleBar(nav, routes, index, found.width > 0, !!headers[index]));
        }
      }
    }
    const marked = SPLITS ? new Map() : null; // each box a root route marked in this projection, and that root
    for (const { nav, key, at, list, panels, stacks, facts } of projections) {
      if (TABS) {
        const previous = managed.get(nav) ?? [];
        if (SHEETS && panels.length && !previous.length) {
          setScrim(nav, false);
        }
        // A panel no tab names any more is released, unless it is leaving: that one stays as the last projection showed it
        for (const panel of previous) {
          if (!panels.includes(panel) && live(panel)) {
            SHEETS && setScrim(panel, false);
            setRouteInactive(panel, false);
            panel.style.visibility = "";
            setInert(panel, !!panel.authoredInert);
            panel.removeAttribute("data-exact-split-empty");
          }
        }
        managed.set(nav, panels);
      }
      if (key === undefined) {
        shownRoutes.delete(nav);
        offerPage(nav, null);
        // No route is framed, so no stack of sheets is reached: one whose routes have left this root goes here.
        if (SHEETS) {
          for (const [stack, routes] of stacks.entries()) {
            if (!routes.length) {
              setScrim(panels[stack] ?? nav, false);
            }
          }
          sheetsLeft();
        }
        continue;
      }
      // Every tab but the selected one stays mounted, hidden and inert.
      if (TABS) {
        for (const [index, panel] of panels.entries()) {
          const active = index === at;
          panel.style.visibility = active ? "" : "hidden";
          setRouteInactive(panel, !active);
          setInert(panel, !active || !!panel.authoredInert);
        }
      }
      for (const [stack, routes] of stacks.entries()) {
        const { selected, presented, found, live, over, headers, inspector, detailLive } = facts[stack], split = found.width;
        if (stack === at) {
          const before = shownRoutes.get(nav) ?? [], showing = routes.slice(0, selected + 1);
          shownRoutes.set(nav, showing);
          shown.set(nav, showing.map((route) => route.getAttribute("navigationKey")));
          if (SHEETS && sheet(routes[selected]) && inspector < 0 && !before.includes(routes[selected])) {
            slidesEnd(viewParent(routes[selected]));
          }
        }
        const modal = over[presented] && inspector < 0, beneath = routes.findLastIndex((r, i) => i < presented && !over[i]);
        // a popover route the browser presents is nonmodal: the page under it stays live, with no scrim
        const popover = SHEETS && stack === at && inspector < 0 && routePopover(nav, routes, presented, selected, { back: (route) => sheetBack(nav, route), project: () => navigation.project(root, log), find: liveById });
        if (SHEETS) {
          setScrim(panels[stack] ?? nav, shownAs(routes[presented]) === "modal" && !popover && inspector < 0);
        }
        if (stack === at && list) {
          setInert(list, sheet(routes[presented]) && !popover && inspector < 0 || !!list.authoredInert);
        }
        // a sheet is modal: the root's tab bar is inert beneath it, as the route it covers is (LLP 1115.000 D4.5)
        // The sheet each route shows in, and the sheets something shown is in.
        const shownIn = routes.map((r, i) => i === inspector ? -1 : sheetAt(routes, i));
        const inUse = SHEETS && new Set(shownIn.filter((s, i) => s >= 0 && (i === selected || live && i === 0 || modal && (i >= beneath && i < presented || split > 0 && i === 0))));
        for (const [index, route] of routes.entries()) {
          const active = index === selected || live && index === 0 || inspector >= 0 && index === detailLive;
          const covered = modal && (index >= beneath && index < presented || split > 0 && index === 0);
          // a sheet shows what it sits over: the page (in the strip above a narrow sheet) and any sheets between, which only the top one dims
          route.style.visibility = active || covered || heldRoutes.has(route) ? "" : "hidden";
          route.toggleAttribute("data-exact-covered", covered && !popover);
          const off = !active && !(popover && covered);
          setRouteInactive(route, !active);
          setInert(route, off || arrivingRoutes.has(route) || !!route.authoredInert);
          const column = !split ? null : index === 0 ? "list" : index === inspector ? "inspector" : sheet(route) || shownIn[index] >= 0 ? null : "detail";
          if (route.getAttribute("data-exact-split") !== column) {
            column ? route.setAttribute("data-exact-split", column) : route.removeAttribute("data-exact-split");
          }
          route.toggleAttribute("data-exact-split-inspector", column === "detail" && inspector >= 0);
          route.style.setProperty("--exact-split", column ? `${split}px` : "");
          route.style.setProperty("--exact-split-detail", column ? `${found.detail}px` : "");
          SPLITS && placeEdge(route, column === "list" ? split : column === "detail" ? found.detail : null, routes[0]);
          route.style.setProperty("--exact-split-inspector", inspector >= 0 && (column === "detail" || column === "inspector") ? "320px" : "");
          sheetFrame(routes, index, shownIn, inUse, selected);
          appBarBack(nav, routes, index, active || covered, headers[index], bars.get(route));
          clearBar(route);
        }
        // The route the window shows alone, the top or the one a sheet covers, or a split's detail beside its list
        const alone = routes.findLast((r, i) => i <= selected && !sheet(r) && sheetAt(routes, i) < 0) ?? null;
        stack === at && offerPage(nav, split && alone === routes[0] ? null : alone, split ? found.detail : 0, CLEAR_BARS && !!alone && clearBars.has(headerOf(alone)), barHeights.get(alone));
        if (!SPLITS) {
          continue;
        }
        // A split's detail shown is the top, or the route a sheet covers; its row is the one whose press pushed it, or pushed a route beneath it in its column, else (a detail the app opened itself, at launch or after Back) the row the app says is current.
        const detail = split ? routes.findLastIndex((r, i) => i > 0 && i <= selected && !sheet(r) && shownIn[i] < 0) : -1;
        let row = null;
        for (let i = detail; i > 0 && !row; i--) {
          row = rowOf.get(routes[i])?.isConnected ? rowOf.get(routes[i]) : null;
        }
        if (!row && detail > 0) {
          row = found.rows.find((r) => ![
            "false",
            "",
            null
          ].includes(r.el.getAttribute("aria-current")))?.el ?? null;
        }
        for (const el of routes[0]?.querySelectorAll("[data-exact-split-row]") ?? []) {
          if (el !== row) {
            el.removeAttribute("data-exact-split-row");
          }
        }
        row?.toggleAttribute("data-exact-split-row", true);
        // @ref LLP 1116.006 D2 — a split showing no detail fills the detail pane, as an iPad's split view does: the platform's placeholder (the shell draws `data-exact-split-empty`), or the author's, a box of the root route marked `navigationSplit="placeholder"` (which the lowerer hides everywhere else), at the pane's width. Only the route's own box is marked: one a page module moved anywhere else is shown no more. A stack does not clear a box it marked before when another root has marked it in this projection and still holds it as its own (`marked`), so a box moved from one root to another is marked by the root that holds it, whichever projects first.
        const empty = split > 0 && detail < 0, own = ownPlaceholder(routes[0]), box = viewParent(routes[0]);
        const was = routes[0] && shownPlaceholders.get(routes[0]);
        if (routes[0]) { if (was && was !== own && ownPlaceholder(marked.get(was)) !== was) { was.removeAttribute("data-exact-split-placeholder"); } shownPlaceholders.set(routes[0], own); }
        if (own) { own.toggleAttribute("data-exact-split-placeholder", empty); marked.set(own, routes[0]); placeEdge(own, empty ? found.detail : null, routes[0]); }
        box?.toggleAttribute("data-exact-split-empty", empty && !own);
        box && placeEdge(box, empty && !own ? found.detail : null, routes[0]);
        box?.toggleAttribute("data-exact-split-inspector", empty && inspector >= 0);
        if (empty) {
          box.style.setProperty("--exact-split", `${split}px`);
          box.style.setProperty("--exact-split-detail", `${found.detail}px`);
          box.style.setProperty("--exact-split-inspector", inspector >= 0 ? "320px" : "");
          own && routes[0].style.setProperty("--exact-split-pane", `${(routes[0].offsetParent ?? box).clientWidth - found.detail - (inspector >= 0 ? 320 : 0)}px`);
        }
      }
    }
    pendingRow = null;
    if (AGENT_ADMITTED) inspectTestIds(root, log);
    // The page module's container hatches, when it has them (LLP 1075.003.000 §3.7); the wake lock, which follows what shows (LLP 1125 D11).
    globalThis.exact?.onProject?.(root);
    globalThis.exact?.wakeLockGlue?.projected(root);
    globalThis.exact?.orientationLockGlue?.projected(root);
    projected();
    pageTitle();
  },
  // The agent's methods, which a production bake leaves out with the agent (LLP 1069.007 D2, LLP 1047.002 D4.1).
  ...(AGENT_ADMITTED && {
    // @ref LLP 1116.006 D4 — the agent's `back` from a route: the browser's Back where the entry beneath is the route beneath, else (a reload left none) the app bar's.
    back(hostRoot) {
      const nav = hostRoot?.querySelector("[navigationBack]"), routes = nav ? routesOf(nav) : [], route = nav && selectedRoute(nav), at = routes.indexOf(route), way = sheet(route) ? "sheet" : "route", key = nav?.getAttribute("navigationKey"), kept = () => nav.getAttribute("navigationKey") === key ? { refused: "the app kept the route: its Back control is disabled, its closedby is \"none\", or its navigate changed nothing (logs say which)" } : {};
      if (at < 1) {
        return { error: "back: nothing to go back from: no dialog is open, and no route is beneath the selected one" };
      }
      if (cursor > first && written[cursor]?.id === Number(route.getAttribute("navigationKey")) && written[cursor - 1]?.id === Number(routes[at - 1].getAttribute("navigationKey"))) {
        return navigation.travel(nav, -1).then((r) => ({
          ...r,
          back: way,
          ...kept()
        }));
      }
      appBack(route);
      return {
        back: way,
        delivery: "app-bar",
        ...kept()
      };
    },
    // @ref LLP 1038 D11 — the agent uses the real browser traversal.
    travel(nav, delta) {
      if (nav !== root.querySelector("[navigationBack]")) {
        return { error: "history target is not the navigation root" };
      }
      if (!Number.isInteger(delta) || delta === 0) {
        return {
          malformed: true,
          error: "history must be a nonzero integer"
        };
      }
      return new Promise((resolve) => {
        const timer = setTimeout(finish, 1e3);
        // Once the traversal's tree update has run, which a view transition defers (shared.js `afterCommit`).
        function finish() {
          clearTimeout(timer);
          waiters.delete(finish);
          (globalThis.exact?.afterCommit ?? ((run) => run()))(() => resolve({
            history: delta,
            delivery: memory ? "memory" : "platform"
          }));
        }
        waiters.add(finish);
        if (!traverseBrowser(delta)) {
          const state = written[cursor + delta];
          if (state) {
            queue.push({ j: state.exact, state, url: state.url });
            drain();
          }
          settled();
        }
      });
    },
    observation(root) {
      const nav = root.querySelector("[navigationBack]");
      const routes = routesOf(nav);
      const key = nav?.getAttribute("navigationKey") ?? null;
      const index = routes.findIndex((r) => r.getAttribute("navigationKey") === key);
      const selected = index >= 0 ? routes[index] : null;
      return {
        url: last?.url ?? null,
        route: key,
        stack: index >= 0 ? routes.slice(0, index + 1).map((r) => r.getAttribute("navigationKey")) : [],
        presentation: ["modal", "fullscreen", "popover"].includes(selected?.getAttribute("navigationPresentation")) ? selected.getAttribute("navigationPresentation") : null,
        source: selected?.getAttribute("navigationSource") ?? null,
        closedby: selected?.getAttribute("closedby") ?? null,
        transition: {
          interactive: false,
          phase: "idle"
        },
        popover: popoverObservation(root)
      };
    },
  }),
};
export { queue, sheet, commit, root, log, settled, pop, last };
