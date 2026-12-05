// @ref LLP 1048.003 D4 — the page's scroller and the places it takes between routes.
import { viewParent, pageScroller, isDocumentScroll, syncDocumentScrollLock, isDocumentScrollLocked, PAGE, pageOffer, holdPage, onPageOffer, placeOf, keepPlace } from './navigation.js';
import { Fit } from './document.js';
import { Hooks } from './tree.js';
import { onMount, onEnd } from './rt.js';
import { rowsWait } from './mount.js';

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
const Docs = new Set();
let Marked = false, Page = null, PageRoute = null, Listening = false, Path = [], Offered = null, Stack = null, Navigation = null;
const Scrolled = new WeakMap();
/** The page's place as it left each history entry (navigation.js's `exact`), as the browser keeps an entry's scroll
 * position, while this document lasts: after a reload the browser's own restoration places the page. The history owner
 * decides when the page has left an entry and when it has come back to one (`Places`, navigation.js); the runtime puts
 * the place back once the route is built and its data has arrived (`putBack`). */
const Kept = new Map();
/** The page's places between navigations:
 * - `Sampled`: its place as an app's navigation is about to show another visit (router.js), taken before the tree
 *   update can change it, which the history owner keeps for the entry left once it moves to another (`left`).
 * - `Return`: the entry a Back, a Forward or the app's own `back` came back to (`at`), with the place it goes back to,
 *   if one is kept, and the person's scrolls then (`since`). It lasts until that page is shown with its data.
 * - `Own`: the place of a scroller kept beneath the route shown, which goes back there rather than to its entry's.
 * - `Hold`: a place to keep over the browser's restoration (`echoed`).
 * - `Projected`: the visit on top and its location as the last tree update showed them (router.js).
 * - `Arrived`: whether the route's data has arrived (router.js). */
let Sampled = null, Return = null, Own = null, Hold = null, Projected = null, Arrived = () => true;
export const waitFor = arrived => { Arrived = arrived; };
export const projected = (id, url) => { Projected = { id: String(id), url }; };
/** A fragment's scroll (router.js) has placed the page: no earlier place is held over it. */
export const fragmentPlaced = () => { Hold = null; };
const entry = () => Navigation?.entry?.exact;
const shows = (id, url) => Projected != null && Projected.id === String(id) && Projected.url === url;
/** Whether the tree shows the entry shown, its page scroller in the entry's route: the history moves before a tree
 * update a view transition holds (rt.js `commit`), and two entries of one visit differ by their fragment. */
const showing = () => {
  const shown = Navigation?.entry;
  return shown != null && shows(shown.id, shown.url) && PageRoute === Projected.id;
};
/** The scrollers that have been the page's: one shown again was kept beneath the route shown, with a place of its own.
 * `Shown`: the document has shown a page scroller, or the app has put a new page in history. `Launched`: the visit the
 * document loaded at, which its navigation root names at the first tree this module sees (undefined until then). */
const WasPage = new WeakSet();
let Shown = false, Launched;
/** The page's place now, or the one it still waits to go back to unless the person has scrolled since; none where the
 * document scrolls no page, or shows another entry's. An ordinary commit, which shows the same page scroller, reads no
 * window scroll offset (#2647): it is read here, as the page leaves an entry, and in `echoed`. */
function sample() {
  if (!Marked || !Page?.isConnected || !("scrollY" in globalThis)) return null;
  if (Return?.place && Return.at === entry() && Navigation?.personScrolls === Return.since) return Return.place;
  if (!showing()) return null;
  // Kept for the scroller too, which a route kept beneath the next goes back to: a scroll in the task that leaves has
  // reported no event yet
  const place = [scrollX, scrollY];
  Scrolled.set(Page, place);
  return place;
}
/** Samples the page before a tree update (router.js) that changes the visit on top to `top`, another than the page's,
 * outside a Back or Forward, whose place `popstate` took (navigation.js). */
export function sampleBefore(top) {
  const was = Projected?.id ?? PageRoute;
  top = String(top);
  if (was !== null && top !== was && top !== PageRoute && !Navigation?.traversing) Sampled = sample();
}
/** What the history owner (navigation.js) tells the runtime, and asks it. */
const Places = {
  /** The page's place as a Back or Forward begins, before the router hears it and before the browser restores the next
   * entry's. */
  sample,
  /** The page left entry `at` by a navigation that stands, with `place`: a Back or Forward's sample, else the app's.
   * The page a push leaves keeps its place this way, as does a page that stays across entries of the visit shown. */
  left(at, place = Sampled) {
    if (place) Kept.set(at, place);
    Sampled = null;
  },
  /** A Back, a Forward or the app's own `back` came back to entry `at`. The page goes back to the entry's kept place,
   * else to where the browser's own restoration puts it. */
  arrived(at) {
    Return = { at, place: Kept.get(at) ?? null, since: Navigation?.personScrolls };
  },
  /** A Back, a Forward or the app's own `back` came back to entry `at` with a new page in it (`replace(back(r), u)`),
   * which its app placed as the Back or Forward's tree update ran (`now`), or by the history's echo. */
  replaced(at, now) {
    Places.renewed(at, at);
    if (now) Places.echoed();
  },
  /** The history's echo of the app's own `back` has come, or a Back or Forward's tree update has run, before the
   * browser restores the entry's position by its own record. Where the tree shows another page than the entry's (one a
   * Back put in it, the page of a navigation the app answered the Back with, `redirect`, or one a navigation queued
   * behind the echo shows), that record is not the page's, and the page stays where the app placed it. */
  echoed(redirect) {
    if (!Marked || !Page?.isConnected || showing()) return;
    if (redirect && !shows(redirect.top, redirect.url)) return;
    const since = Navigation?.personScrolls;
    // Keep the first sample over the echo that follows a redirected Back, which sees the place the browser restored
    if (Hold?.page === Page && shows(Hold.id, Hold.url) && Hold.since === since) return;
    Hold = { place: [scrollX, scrollY], page: Page, id: Projected?.id, url: Projected?.url, since };
  },
  /** Entries `from` to `to` hold new pages, a push's and the ones after it or a page that replaced another, and keep
   * no place. */
  renewed(from, to = Infinity) {
    Shown = true;
    for (const at of Kept.keys()) if (at >= from && at <= to) Kept.delete(at);
    if (Return?.at >= from && Return.at <= to) Return = null;
  },
  /** Whether the runtime, not fragment.js, puts back the page's place: wherever the document scrolls a page. */
  owns: () => Marked && !!Page,
  /** A traversal has ended (`settling`). */
  settle: putBack,
};
/** Whether a scroller says `scroll-restoration="manual"`, which both web targets write as `data-scrollrestoration`, as
 * they write a prop with no DOM name (contract/lower/src/dataset.rs). */
const manual = e => e.dataset?.scrollrestoration === "manual";
/** The `navigationKey` of the route that holds `e`, or null outside every route. */
const routeOf = e => e.closest?.("[navigationKey]")?.getAttribute("navigationKey") ?? null;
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
export function markDocument() {
  if (Launched === undefined) Launched = document.querySelector?.("#exact-root [navigationBack]")?.getAttribute("navigationKey") ?? null;
  // `<html>` is served marked where the page rendered ahead scrolls the document. Once no row of that page waits to
  // be adopted, the mark is this view's to keep or take away: a page built in place of the one served, or a row built
  // afresh in it (mount.js), may have no such scroller. The first marks come before a box of that page is built, so
  // it is built under the root's `display` it keeps: under the served mark the shell lays the root out as a grid, and
  // a later change of `display` builds every box again.
  if (!Marked && !rowsWait()) Marked = !!document.documentElement?.hasAttribute?.("data-scrolldocument");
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
  // Whether the realm scrolls a window, asked without reading how far: that read brings layout up to date.
  const scrolls = typeof globalThis.scrollTo === "function" && "scrollY" in globalThis;
  if ((live.length > 0 || offered) && !Listening && typeof addEventListener === "function") {
    Listening = true;
    const onScroll = dispatchDocScroll("$docScroll", false);
    addEventListener("scroll", ev => {
      if (!isDocumentScrollLocked() && scrolls && isDocumentScroll(ev) && Page?.isConnected && pageScroller(Page)) Scrolled.set(Page, [scrollX, scrollY]);
      onScroll(ev);
    }, { passive: true });
    addEventListener("scrollend", dispatchDocScroll("$docScrollEnd", true), { passive: true });
    addEventListener("resize", () => padViewport(), { passive: true });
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
  holdPage(offered ? offer : null);
  // A lock keeps the place of the page it locked, so it is let go before the page's scroller changes and taken again
  // once the new one has its place
  if (offered !== Offered || page && Page !== page) syncDocumentScrollLock([]);
  if (offered !== Offered) {
    if (carried?.left?.isConnected) { carried.left.scrollTo(...carried.from); keepPlace(carried.left, carried.from); }
    if (carried?.to) scrollTo(...carried.to);
    Own = offered && WasPage.has(offered) ? carried.to : null;
    Offered = offered;
    // An authored scroller the page turns to instead takes its own place below
    Page = offered ? page : null;
    PageRoute = Page && routeOf(Page);
  }
  // A scroller that left the page (a popped route's, or the rendered page's once adopted) hands nothing on, and the
  // first page a load shows is where the browser puts it. One kept beneath the route shown goes back to its own place;
  // one new to the page, or the same one showing another visit, starts where its `scrollTop` puts it, also where a stack
  // mounts only its top route, unless a Back, a Forward or the app's own `back` brought it, which goes back to its
  // entry's place once its data has arrived (`putBack`). What the app or a fragment does after the tree update places
  // the page over that start. One under `scroll-restoration="manual"` stays where it is (LLP 1153 D5.1).
  const route = page && routeOf(page);
  if (page && (Page !== page || route !== PageRoute)) {
    // Brought back: by a Back or Forward under way that lands on its entry, or to the entry come back to, whose visit
    // the page shows
    const back = Navigation?.returning || Return != null && Return.at === entry() && route === String(Navigation.entry?.id);
    const kept = Page !== page && Scrolled.has(page);
    if (scrolls && !manual(page)) {
      if (kept) scrollTo(...Scrolled.get(page));
      else if (!back && (Shown || route !== Launched)) scrollTo(page.$scrollLeft ?? 0, page.$scrollTop ?? 0);
    }
    Own = kept ? Scrolled.get(page) : null;
    Page = page;
    PageRoute = route;
  }
  else if (!page && Page && (!Page.isConnected || !Docs.has(Page))) Page = PageRoute = null;
  if (Page) WasPage.add(Page), Shown = true;
  Sampled = null;
  const padded = Marked && Page?.isConnected ? Page : null;
  if (padded !== Padded) padViewport(padded);
  syncDocumentScrollLock(offered ? [offered] : live);
}

/** Puts back a held place (`echoed`), then makes the pending return once the browser has restored the entry by its own
 * record (navigation.js `settling`), the tree shows the entry and the route's data has arrived (router.js, as a
 * fragment's scroll waits: LLP 1153 D5). The browser's record can differ, so the runtime's place is the one that
 * stands. A scroller kept beneath the route shown goes back to its own place. Nothing moves once the page has left the
 * entry or the person has scrolled, or where the page says `scroll-restoration="manual"`. Pictures that load above
 * the place later keep the reader's place by the browser's scroll anchoring (CSS Scroll Anchoring 1). */
export function putBack() {
  if (Navigation?.settling) return;
  if (Hold) {
    const { place, since, page, id, url } = Hold;
    Hold = null;
    if (Navigation?.personScrolls === since && Marked && page === Page && Page?.isConnected && shows(id, url)) scrollTo(...place);
  }
  if (!Return) return;
  if (entry() !== Return.at) {
    Return = null;
    return;
  }
  if (!showing() || !Page?.isConnected || !Arrived()) return;
  // End the return once its page is shown with its data, so a scroller a later action mounts starts as any does
  const { place, since } = Return, own = Own;
  Return = Own = null;
  if (place && Navigation?.personScrolls === since && Marked && !manual(Page)) scrollTo(...(own ?? place));
}

const PADDING = ["scroll-padding-top", "scroll-padding-right", "scroll-padding-bottom", "scroll-padding-left"];
let Padded = null;
/** Copies the scroll padding of `page`, the scroller of the page the document scrolls, to `<html>`, or clears it. While
 * the document scrolls the page the viewport is the scroll container, and only a scroll container's padding applies
 * (CSS Scroll Snap 1), so a fragment, a `scrollIntoView` and the focus stop clear of a bar fixed over the page. Read
 * again on resize, where viewport units compute anew. */
function padViewport(page = Padded) {
  Padded = page;
  if (globalThis.__exactRender) return;
  const html = document.documentElement, s = page?.isConnected ? getComputedStyle(page) : null;
  for (const name of PADDING) {
    const value = s?.getPropertyValue(name);
    if (value && value !== "auto") html?.style?.setProperty?.(name, value);
    else html?.style?.removeProperty?.(name);
  }
}

function track(e) {
  onMount(() => Docs.add(e));
  onEnd(() => {
    Docs.delete(e);
    if (e.getAttribute?.('data-scrolldocument') === 'true') e.setAttribute('data-exact-offpage', '');
  });
}

/** The history owner (navigation.js) the page's places follow, which tells them when the page leaves an entry and when
 * it comes back to one (`Places`) */
function connect(history) {
  Navigation = history;
  history.places = Places;
}

/** Page scrolling, which a plan installs where it can have a page scroller: a node that may say `scrollDocument`, or a
 * navigation root, whose projection offers a route's scroller (emit.rs; LLP 1047.002 D1). */
export function installDocumentScroll() {
  Hooks.documentScroll = { mark: markDocument, track, connect };
  onPageOffer(markDocument);
}
