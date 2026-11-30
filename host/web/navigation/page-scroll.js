// @ref LLP 1048.003 D4 — a route that fills the window scrolls the page. Where one route shows alone in the window, the
// scroller its bar follows (LLP 1115.000 D11.1) is the page's, as an authored `scroll document` is: the document
// scrolls, so the browser's own scroll bar runs at the window's edge (outside Safari's buttons beside a closed iPhone
// Duo), its toolbars collapse as the reader scrolls, and Safari shows HDR pictures, which it shows in standard range
// inside an inner scroller. The projection offers that scroller here; the runtime's marker makes it the page's unless
// the app writes or follows its own offsets (host/web-js/document.js `markDocument`).

/** Marks the scroller that is the page's in place of an authored `scroll document`. */
export const PAGE = "data-exact-page-scroller";
/** Marks a box between a page route's bar and its scroller, which stays under the bar as the page scrolls. */
const HELD = "data-exact-page-held";
/** Each top-level navigation root's offer from its last projection: `{ route, scroller, held }`, `held` null where the
 * route does not lay out as the page's. */
const offers = new Map();
/** The runtime's marker, which a projection that changed an offer runs again (`projected`), since a projection follows
 * a resize, a fold or a transition's end as well as a commit; and whether one changed since. */
let marker = null, changed = false;
/** The offer whose held boxes are marked, what places them, and the observer that places them again as the boxes
 * above them resize. */
let holding = null, place = null, resized = null;
/** Each inner scroller's place as it last scrolled, kept once a navigation root is offered for. A resize that ends a
 * split lays the detail column out at the new width before the projection makes its scroller the page's, and the
 * browser moves the column's offset there (WebKit to its end), so the page takes the place the reader left instead. */
const places = new WeakMap();
let watching = false;

/** The place `el` last scrolled to, or where it is. */
export const placeOf = (el) => places.get(el) ?? [el.scrollLeft, el.scrollTop];
/** `el` was moved to `at` without its scroll yet heard. */
export const keepPlace = (el, at) => places.set(el, at);

/** Runs `mark` after each projection that changed an offer. */
export function onPageOffer(mark) {
  marker = mark;
}

/** The projection has ended. */
export function projected() {
  if (changed) {
    changed = false;
    marker?.();
  }
}

/** The scroller a route's bar follows: the one `navigationScroll` names, else the shallowest under the route that
 * scrolls up and down, eight levels at most, outside its popovers and dialogs, which show in the top layer. The page's
 * scroller is still the route's, though the document scrolls it. */
export function routeScroller(route) {
  const scrolls = (el) => el.hasAttribute(PAGE) || /^(auto|scroll)$/.test(getComputedStyle(el).overflowY), named = route.getAttribute("data-navigationscroll");
  if (named) {
    return [...route.querySelectorAll(`[id="${CSS.escape(named)}"]`)].find(scrolls) ?? null;
  }
  let level = [route];
  for (let depth = 0; depth < 8 && level.length && level.length <= 256; depth++) {
    const hit = level.find(scrolls);
    if (hit) {
      return hit;
    }
    level = level.flatMap((el) => getComputedStyle(el).display === "none" ? [] : [...el.children].filter((child) => !child.hasAttribute("popover") && child.localName !== "dialog"));
  }
  return null;
}

/** The scroller whose offset a route's bar reads (presenter/bars.rs `content_scroller`): the document's while the
 * route's own is the page's. */
export function contentScroller(route) {
  const scroller = routeScroller(route);
  return scroller?.hasAttribute(PAGE) ? document.scrollingElement : scroller;
}

/** `nav`'s selected stack shows `route` alone in the window, or no route alone (null: a split, or nothing framed). Only
 * a navigation root that no route holds offers one: a stack inside a route scrolls inside it. Nothing is offered
 * where no runtime makes an offer the page's (the wasm runtime's), or without layout (the server's renderer). */
export function offerPage(nav, route) {
  if (!marker || typeof nav.getBoundingClientRect !== "function" || nav.parentElement?.closest("[navigationKey]")) {
    return;
  }
  if (!watching) {
    watching = true;
    addEventListener("scroll", (event) => event.target.nodeType === 1 && !event.target.hasAttribute(PAGE) && places.set(event.target, [event.target.scrollLeft, event.target.scrollTop]), { capture: true, passive: true });
  }
  const scroller = route && routeScroller(route), was = offers.get(nav);
  // A scroller the author marked, `scroll document` or not, is the author's
  if (!scroller || scroller.hasAttribute("data-scrolldocument")) {
    changed ||= !!was;
    offers.delete(nav);
    return;
  }
  // Measures a scroller that is not the page's yet: as the page's, it is as tall as its content, and stays so
  if (!scroller.hasAttribute(PAGE) || was?.scroller !== scroller) {
    const offer = { route, scroller, held: measure(route, scroller) };
    changed ||= was?.route !== route || was.scroller !== scroller || !was.held !== !offer.held;
    offers.set(nav, offer);
  }
}

/** The offer to make the page's, `{ route, scroller }`, unless the app owns its scroller's offsets (`owns`); its held
 * boxes are marked, and those of an offer before it let go. */
export function pageOffer(owns) {
  let found = null;
  for (const [nav, offer] of offers) {
    if (!nav.isConnected) {
      offers.delete(nav);
    } else if (!found && offer.held && offer.route.isConnected && offer.scroller.isConnected && !owns(offer.scroller)) {
      found = offer;
    }
  }
  if (found !== holding) {
    hold(found);
  }
  return found;
}

/** The boxes between the bar and the scroller, `{ el, top, above }` each, where the route lays out as the page's (else
 * null). It does where it fills the window, and its scroller spans the route and ends at its bottom, scrolling up and
 * down only (its computed `overflow-x` is `auto` whenever it scrolls up and down, so its content says), so the document
 * scrolling it lays out what the inner scroller did. Beside the scroller the route holds its bar, which stays at the
 * window's top (the shell's sticky header); boxes in flow above the scroller, which stay under the bar where they were
 * (`top`, from the route's top; `above`, the boxes whose heights move it); and boxes fixed to the window or showing
 * nothing. Anything else would scroll away with the page, or end at its end. The window is the root, or the viewport
 * while the page scrolls, since the root then grows with the page. */
function measure(route, scroller) {
  const root = document.getElementById("exact-root"), html = document.documentElement;
  if (!root) {
    return null;
  }
  const w = html.hasAttribute("data-scrolldocument") ? { left: 0, top: 0, right: html.clientWidth, bottom: html.clientHeight } : root.getBoundingClientRect();
  const r = route.getBoundingClientRect(), s = scroller.getBoundingClientRect(), style = getComputedStyle(scroller);
  const header = [...route.children].find((child) => child.localName === "header");
  const near = (a, b) => Math.abs(a - b) < 1;
  if (!(near(r.left, w.left) && near(r.top, w.top) && near(r.right, w.right) && near(r.bottom, w.bottom)
    && near(s.left, r.left) && near(s.right, r.right) && near(s.bottom, r.bottom)
    && style.overflowX !== "scroll" && scroller.scrollWidth <= scroller.clientWidth + 1 && style.scrollSnapType === "none")) {
    return null;
  }
  if (header && !/^(sticky|fixed)$/.test(getComputedStyle(header).position)) {
    return null;
  }
  const held = [];
  for (let a = scroller; a !== route; a = a.parentElement) {
    for (const beside of a.parentElement.children) {
      const box = beside.getBoundingClientRect(), position = getComputedStyle(beside).position;
      if (beside === a || beside === header || !box.width || !box.height || position === "fixed") {
        continue;
      }
      if (box.bottom > s.top + 1 || position === "absolute") {
        return null;
      }
      held.push({ el: beside, top: box.top - r.top });
    }
  }
  const boxes = [header, ...held.map(({ el }) => el)].filter(Boolean);
  for (const box of held) {
    box.above = boxes.filter((el) => el.getBoundingClientRect().top - r.top < box.top).map((el) => [el, el.offsetHeight]);
  }
  return held;
}

/** Marks the held boxes of `offer` (null for none), each at its place under the bar (`--exact-page-top`, which the
 * shell applies while its route is the page's), moved by as much as the boxes above it have grown since. */
function hold(offer) {
  for (const { el } of holding?.held ?? []) {
    el.removeAttribute(HELD);
    el.style.removeProperty("--exact-page-top");
  }
  resized?.disconnect();
  holding = offer;
  place = null;
  if (!offer?.held.length) {
    return;
  }
  place = () => {
    for (const { el, top, above } of offer.held) {
      el.style.setProperty("--exact-page-top", `${above.reduce((at, [box, height]) => at + box.offsetHeight - height, top)}px`);
    }
  };
  for (const { el } of offer.held) {
    el.setAttribute(HELD, "");
  }
  place();
  resized ??= typeof ResizeObserver === "function" ? new ResizeObserver(() => place?.()) : null;
  for (const box of new Set(offer.held.flatMap(({ above }) => above.map(([el]) => el)))) {
    resized?.observe(box);
  }
}
