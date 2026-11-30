import { inertAncestor } from "./layers.js";
import { PAGE } from "./page-scroll.js";

// The eager scrollFollowEnd projection also belongs to this DOM controller.
export function scrollFollowers(positionContexts, schedule = (fn, ms) => setTimeout(fn, ms), cancel = (t) => clearTimeout(t)) {
  // An explicit chat/log policy, not CSS overflow anchoring: keep the end
  // visible across resizing only while the reader is already there.
  const followedScrolls = new Map();
  function rememberScroll(s) {
    s.top = s.el.scrollTop;
    s.height = s.el.scrollHeight;
    s.port = s.el.clientHeight;
    s.end = s.top >= s.height - s.port - 1;
  }
  // A scroll the app makes (`scrollIntoView`, a `scrollTop` write) owns the
  // offset until it settles, as UIKit's `setContentOffset(_:animated:)` runs
  // on to its target: the follow moves nothing meanwhile, `scrollFollowEnd`
  // turning true included, and where the scroll rests decides whether the
  // end is followed (LLP 1070.000 §15). It settles at its `scrollend`, or
  // 300 ms after its last move (§2.6's quiet interval), which covers a
  // browser without `scrollend` and a scroll that moved nothing.
  const QUIET_MS = 300;
  function quiet(s) {
    cancel(s.owned.quiet);
    s.owned.quiet = schedule(() => release(s), QUIET_MS);
  }
  function release(s) {
    if (!s.owned) {
      return;
    }
    cancel(s.owned.quiet);
    s.owned = null;
    rememberScroll(s);
  }
  /** The followed scrollers an authored scroll of `el` (a scroller, or an element in them) moves, now owned by it. */
  function own(el) {
    const owned = [];
    for (const s of [...followedScrolls.values()]) {
      if (!s.el.isConnected) {
        followScroll(s.el, false);
        continue;
      }
      if (s.el === el || s.el.contains(el)) {
        s.owned ??= { quiet: null };
        quiet(s);
        owned.push(s);
      }
    }
    return owned;
  }
  function settleFollow(s) {
    if (!s.el.isConnected) {
      followScroll(s.el, false);
      return;
    }
    // A reader above the end uses the browser's CSS scroll anchoring. Writing the remembered numeric offset here would
    // undo its adjustment when content above the visible message changes.
    if (s.end && !s.owned) {
      s.el.scrollTop = s.el.scrollHeight - s.el.clientHeight;
    }
    rememberScroll(s);
    const children = [...s.el.children];
    if (children.length !== s.children.length || children.some((el, i) => el !== s.children[i])) {
      s.observer.disconnect();
      s.observer.observe(s.el);
      for (const child of children) {
        s.observer.observe(child);
      }
      s.children = children;
    }
  }
  function followScroll(el, enabled) {
    const old = followedScrolls.get(el);
    if (old || !enabled) {
      if (old && !enabled) {
        old.observer.disconnect();
        el.removeEventListener("scroll", old.scrolled);
        el.removeEventListener("scrollend", old.ended);
        if (old.owned) {
          cancel(old.owned.quiet);
        }
        followedScrolls.delete(el);
      }
      return;
    }
    const s = {
      el,
      top: 0,
      height: 0,
      port: 0,
      end: true,
      owned: null,
      children: []
    };
    // Where the port is, before a commit changes the content and on a
    // `scroll`. ResizeObserver settles a changed geometry before a queued scroll
    // notification is allowed to change whether the reader follows the end.
    s.observed = () => {
      if (el.scrollHeight === s.height && el.clientHeight === s.port) {
        rememberScroll(s);
      }
    };
    // Only a move renews an authored scroll's quiet interval: a commit that
    // moves nothing does not hold the follow off.
    s.scrolled = () => {
      if (s.owned) {
        quiet(s);
      }
      s.observed();
    };
    s.ended = () => release(s);
    s.observer = new ResizeObserver(() => {
      settleFollow(s);
      positionContexts();
    });
    s.observer.observe(el);
    el.addEventListener("scroll", s.scrolled, { passive: true });
    el.addEventListener("scrollend", s.ended, { passive: true });
    followedScrolls.set(el, s);
  }
  return {
    followedScrolls,
    followScroll,
    settleFollow,
    rememberScroll,
    own,
    release
  };
}
/** Whether `el` currently scrolls through the document (LLP 1048.003 D4): a `scroll document`, or the scroller of a
 * route the window shows alone (page-scroll.js). */
export const pageScroller = (el) =>
  !!el?.isConnected &&
  (el.getAttribute?.("data-scrolldocument") === "true" && !el.hasAttribute?.("data-exact-offpage") || !!el.hasAttribute?.(PAGE)) &&
  !!globalThis.document?.documentElement?.hasAttribute?.("data-scrolldocument");

/** The scrolling box holding `el`'s offsets and extents: the document's scroller when `pageScroller(el)`, else `el`. */
export const scrollPort = (el) =>
  pageScroller(el) ? (document.scrollingElement ?? document.documentElement) : el;

/** Whether a window `scroll` or `scrollend` event came from the document itself. */
export const isDocumentScroll = (event) => {
  const doc = globalThis.document;
  const t = event?.target;
  return t === doc || t === globalThis || t === doc?.scrollingElement || t === doc?.documentElement;
};

let scrollLocked = false;
let lockedScroll = null;
let lockWatchInstalled = false;

/** Whether `scroll document` is currently locked behind a modal or inert layer. */
export const isDocumentScrollLocked = () => scrollLocked;

const openModals = () =>
  typeof globalThis.document?.querySelectorAll === "function"
    ? [...document.querySelectorAll('dialog:modal, [role="alertdialog"]:popover-open')]
    : [];

function hasLiveInnerScroller(target, modals) {
  let node = typeof Element === "function" && target instanceof Element ? target : target?.parentElement;
  if (!node) return false;
  if (modals.length) {
    const front = modals.sort((a, b) => (a.exactOpened ?? 0) - (b.exactOpened ?? 0)).at(-1);
    if (front && !front.contains(node)) return false;
  }
  if (inertAncestor(node) !== null) return false;
  if (node.closest?.('input[type="range"]')) return true;
  const docEl = document.documentElement, body = document.body;
  while (node && node !== body && node !== docEl) {
    if (!pageScroller(node)) {
      const style = getComputedStyle(node);
      const oy = style.overflowY, ox = style.overflowX;
      if (((oy === "auto" || oy === "scroll") && node.scrollHeight > node.clientHeight + 1)
        || ((ox === "auto" || ox === "scroll") && node.scrollWidth > node.clientWidth + 1)) {
        return true;
      }
    }
    node = node.parentElement;
  }
  return false;
}

function onLockedTouchMove(event) {
  if (!scrollLocked || !event.cancelable || (event.touches?.length ?? 0) > 1) return;
  if (!hasLiveInnerScroller(event.target, openModals())) event.preventDefault();
}

function onLayerChange(event) {
  const target = event?.target;
  if (target?.localName === "dialog" || target?.hasAttribute?.("popover")) syncDocumentScrollLock();
}

/** Lock `scroll document` automatically while a modal dialog, alertdialog popover,
 * modal sheet, or `inert` subtree covers the live document scroller, preserving
 * scroll position and desktop scrollbar gutter without an extra prop. */
export function syncDocumentScrollLock(live) {
  const doc = globalThis.document, docEl = doc?.documentElement;
  if (!docEl || globalThis.__exactRender) return;
  const active = live ?? (docEl.hasAttribute("data-scrolldocument") && typeof doc.querySelectorAll === "function"
    ? [...doc.querySelectorAll(`[data-scrolldocument="true"]:not([data-exact-offpage]), [${PAGE}]`)]
    : []);
  if (active.length > 0 && !lockWatchInstalled && typeof doc.addEventListener === "function") {
    lockWatchInstalled = true;
    doc.addEventListener("toggle", onLayerChange, true);
    doc.addEventListener("close", onLayerChange, true);
  }
  const modals = active.length > 0 ? openModals() : [];
  const shouldLock = active.length > 0
    && (modals.some((m) => !active.some((e) => m.contains(e)))
      || active.every((e) => inertAncestor(e) !== null));
  if (shouldLock === scrollLocked) return;
  const scrolls = typeof globalThis.scrollTo === "function" && typeof globalThis.scrollY === "number";
  if (shouldLock) {
    lockedScroll = scrolls ? [globalThis.scrollX || 0, globalThis.scrollY || 0] : null;
    const gutter = typeof globalThis.innerWidth === "number" && typeof docEl.clientWidth === "number"
      ? Math.max(0, globalThis.innerWidth - docEl.clientWidth)
      : 0;
    docEl.setAttribute("data-exact-scroll-locked", "");
    if (gutter > 0) docEl.style?.setProperty?.("--exact-scroll-gutter", `${gutter}px`);
    else docEl.style?.removeProperty?.("--exact-scroll-gutter");
    scrollLocked = true;
    doc.addEventListener?.("touchmove", onLockedTouchMove, { passive: false });
  } else {
    const saved = lockedScroll;
    scrollLocked = false;
    lockedScroll = null;
    docEl.removeAttribute("data-exact-scroll-locked");
    docEl.style?.removeProperty?.("--exact-scroll-gutter");
    doc.removeEventListener?.("touchmove", onLockedTouchMove, { passive: false });
    if (saved && active.length > 0 && scrolls && (globalThis.scrollX !== saved[0] || globalThis.scrollY !== saved[1])) {
      globalThis.scrollTo(saved[0], saved[1]);
    }
  }
}

export function scrollDrag(el, listen, began, ended) {
  const o = { passive: true };
  let down = 0, finger = null, dragging = false, from = null, dragPort = null, seen = [];
  // `touches` is every finger on the surface; one outside `el` is no part of its drag, and its lift is never heard here.
  const own = (e) => [...e.touches].filter((t) => el.contains(t.target));
  const follow = (e) => {
    if (!down) {
      const doc = globalThis.document?.scrollingElement ?? globalThis.document?.documentElement;
      from = new Map([[el, [el.scrollLeft, el.scrollTop]]]);
      if (doc && doc !== el) from.set(doc, [doc.scrollLeft, doc.scrollTop]);
      dragPort = null;
      finger = null;
    }
    const touches = own(e);
    down = touches.length;
    if (!touches.some((t) => t.identifier === finger)) {
      finger = touches[0]?.identifier ?? null;
      seen = [];
    }
  };
  const at = (e, t) => {
    seen.push([
      e.timeStamp,
      t.clientX,
      t.clientY
    ]);
    while (e.timeStamp - seen[0][0] > 200) {
      seen.shift();
    }
  };
  listen("touchstart", follow, o);
  listen("touchmove", (e) => {
    const t = [...e.touches].find((t) => t.identifier === finger);
    if (t) {
      at(e, t);
    }
  }, o);
  const scrolled = (port) => {
    if (down && !dragging) {
      dragging = true;
      dragPort = port ?? scrollPort(el);
      began();
    }
  };
  listen("scroll", () => {
    if (!pageScroller(el)) scrolled(el);
  }, o);
  const lift = (e) => {
    if (own(e).length) {
      return follow(e);
    }
    down = 0;
    const port = dragPort ?? scrollPort(el);
    const origin = from?.get(port) ?? [port.scrollLeft, port.scrollTop];
    from = null;
    dragPort = null;
    if (!dragging) {
      return;
    }
    dragging = false;
    const b = seen.at(-1), a = b && (seen.findLast((s) => b[0] - s[0] >= 100) ?? seen[0]), dt = b && e.timeStamp - b[0] < 100 ? b[0] - a[0] : 0, axis = (i, moved) => moved && dt > 0 ? (a[i] - b[i]) / dt : 0;
    seen = [];
    ended(axis(1, port.scrollLeft !== origin[0]), axis(2, port.scrollTop !== origin[1]));
  };
  listen("touchend", lift, o);
  listen("touchcancel", lift, o);
  return () => scrolled(scrollPort(el));
}
// A scroll drag (Charlie, 2026-11-10), the web's nearest to UIKit's `scrollViewWillBeginDragging` and `scrollViewWillEndDragging`: with a touch down on `el`, its offset moving begins one (`began()`, once); the last touch lifting ends it, `ended(vx, vy)`: the finger's velocity over the last 100 ms of its moves, as UIKit's is the pan's, in CSS px per ms, negated so it is positive as scrollLeft and scrollTop grow; 0 on an axis the drag did not scroll, or when the finger rested 100 ms before lifting. The finger's own touch events, one clock: `scroll` events come at frame times, which trail the touches by the page's input latency. A mouse, a wheel or a programmatic scroll is no drag, and the browser never says where a fling will rest. Passive: the browser's scrolling is untouched.

// Computed scroll-padding can still contain percentages, including inside CSS math functions.
export function scrollPadding(value, basis) {
  if (value === 'auto') return 0;
  if (value.endsWith('%')) return parseFloat(value) * basis / 100;
  if (!value.includes('(')) return parseFloat(value) || 0;
  const box = document.createElement('div'), measure = document.createElement('div');
  box.style.cssText = `all:initial;position:fixed;visibility:hidden;contain:strict;width:${basis}px;height:0`;
  measure.style.cssText = 'all:initial;display:block';
  measure.style.width = value;
  box.append(measure); document.documentElement.append(box);
  const length = parseFloat(getComputedStyle(measure).width);
  box.remove();
  return Math.max(0, length || 0);
}
