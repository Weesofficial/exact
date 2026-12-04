import { symbolPlaceholder, tintPass } from "../web/symbol-geometry.js";
// The pass over the pictures a page keeps, on the JS target: a tinted raster's template (LLP 1011 §3), and, where
// symbols.js is on the page, its symbols and `app:/` files. Imported by an app's module whose plan tints a raster and
// draws no symbol (symbols.rs `Use::link`), and by symbols.js. The app fills the runtime link through image-link.js;
// a bundler may run this module's chunk before the app's, so each name is read off the link where it is used.
import { rt } from "./rt-link.js";

// The commit pass visits symbols, app:/ images and tinted rasters until their
// scope ends, in place of document-wide queries (LLP 1071.001 A7).
export const Images = new Set(), ScaleDown = new Set();
const Dirty = new Set(), PendingConnect = new Set();
export const image = e => {
  Dirty.add(e);
  if (!Images.has(e)) {
    Images.add(e);
    rt.onEnd(() => {
      Images.delete(e);
      Dirty.delete(e);
      PendingConnect.delete(e);
      ScaleDown.delete(e);
      e.$app = null;
      e.$appPending = 0;
      e.$appSeq = (e.$appSeq ?? 0) + 1;
    });
  }
};

let Pending = false, RefreshAll = true, Observer = null, Root = null;
const OBSERVED_ATTRS = [
  "class", "style", "dir", "role", "disabled", "popover", "navigationkey",
  "aria-selected", "aria-checked", "aria-controls", "navigationpresentation",
  "data-symbol-path", "data-symbol-fill", "data-symbol-mirror",
  "data-symbol-viewbox", "data-symbol-nonzero", "data-symbol-evenodd",
  "data-symbol-source", "data-symbol-sized", "data-button-style", "data-exact-text",
  "data-exact-bar", "data-exact-sidebar", "data-exact-sidebar-tabs",
  "data-exact-said", "data-exact-open", "data-exact-chooser", "data-exact-held",
  "data-exact-site", "data-exact-in-sheet", "data-exact-on",
  "data-exact-width", "data-exact-height", "data-x-modes", "data-x-accent",
  "data-x-lc", "data-x-pin", "data-x-b", "data-x-scrub", "data-destructive",
];
function markSubtree(node) {
  if (RefreshAll || !Images.size) return false;
  if (node === Root) { RefreshAll = true; return true; }
  if (node.localName === "img") {
    if (Images.has(node) && !Dirty.has(node)) { Dirty.add(node); return true; }
    return false;
  }
  if (!node.childElementCount) return false;
  let hit = false;
  for (const el of Images) if (!Dirty.has(el) && node.contains(el)) { Dirty.add(el); hit = true; }
  return hit;
}
function absorb(records) {
  let hit = false;
  const seen = new Set();
  for (const m of records) {
    if (RefreshAll) return true;
    const t = m.target;
    if (m.type === "attributes") {
      if (t === document.documentElement || m.attributeName === "data-exact-sidebar" || m.attributeName === "data-exact-sidebar-tabs" || m.attributeName === "data-x-scrub") {
        RefreshAll = true;
        return true;
      }
      if (seen.has(t)) continue;
      seen.add(t);
      if (t.localName === "img") {
        if (Images.has(t) && !Dirty.has(t)) { Dirty.add(t); hit = true; }
      } else if (t.hasAttribute?.("data-exact-text") && t.parentElement?.matches?.("button[data-button-style]")) {
        if (markSubtree(t.parentElement)) hit = true;
      } else if (t.childElementCount) {
        if (markSubtree(t)) hit = true;
      }
    } else if (m.type === "childList") {
      if (t === document.head) {
        if ([...m.addedNodes, ...m.removedNodes].some(n => n.localName === "style" || n.localName === "link")) {
          RefreshAll = true;
          return true;
        }
        continue;
      }
      if (t.parentNode === document.head && (t.localName === "style" || t.localName === "link")) {
        RefreshAll = true;
        return true;
      }
      if (m.addedNodes.length) {
        if (PendingConnect.size) hit = true;
        // Connected subtrees moved into a new context (e.g., portals) may inherit new font/scale/direction.
        for (const n of m.addedNodes) if (n.nodeType === 1 && markSubtree(n)) hit = true;
      }
      if (t.localName === "button" || t.localName === "header" || t.hasAttribute?.("data-exact-on")) {
        if (markSubtree(t)) hit = true;
      } else if (t.hasAttribute?.("data-exact-text") && t.parentElement?.matches?.("button, [data-exact-on~='press']")) {
        if (markSubtree(t.parentElement)) hit = true;
      }
    } else if (m.type === "characterData") {
      const p = t.parentElement;
      if (p?.parentNode === document.head && p.localName === "style") {
        RefreshAll = true;
        return true;
      }
      if (p?.hasAttribute?.("data-exact-text") && p.parentElement?.matches?.("button, [data-exact-on~='press']")) {
        if (markSubtree(p.parentElement)) hit = true;
      }
    }
  }
  return hit;
}
// The pass itself (`watch`): symbols.js's, or the rasters' alone (`rasters`).
let Refresh = null;
/** Drop the records of what a pass or a late source wrote, which would only ask for the pass again. */
export const taken = () => Observer?.takeRecords?.();
export function runFullRefresh() {
  const liveObserver = !!Root && typeof Observer?.takeRecords === "function";
  RefreshAll = false; Dirty.clear(); PendingConnect.clear();
  if (liveObserver) for (const el of Images) if (!el.isConnected) PendingConnect.add(el);
  Refresh();
}
function flush() {
  Pending = false;
  const liveObserver = !!Root && typeof Observer?.takeRecords === "function";
  if (liveObserver) absorb(Observer.takeRecords());
  if (!Images.size) { RefreshAll = false; Dirty.clear(); PendingConnect.clear(); return; }
  if (RefreshAll || !liveObserver) {
    runFullRefresh();
  } else {
    if (PendingConnect.size) for (const el of PendingConnect) if (el.isConnected) { PendingConnect.delete(el); Dirty.add(el); }
    if (ScaleDown.size) for (const el of ScaleDown) Dirty.add(el);
    if (!Dirty.size) return;
    const targets = [];
    for (const el of Dirty) if (el.isConnected) targets.push(el); else PendingConnect.add(el);
    Dirty.clear();
    if (!targets.length) return;
    Refresh(targets);
  }
}
// Whether the pass waits for the next frame's callbacks, where its read of computed style is the frame's own style
// pass and the commits before it share one (GitHub #2647). Those callbacks must run before the paint that shows the
// commit, which is known in two cases: the pass already waits for a frame, or a reader's input is being dispatched,
// which a browser does in a task of its own or at a frame's start, ahead of its callbacks. The click the input piece
// dispatches for a reader's key is not trusted, and is told by its own mark (`isInputClick`): a cause says only who
// armed what runs, and a timer a press armed can fire in a script's click. Nothing tells a timer's
// or an answer's task from a frame callback or an observer, whose frame has called its callbacks, and script moves
// focus from those too: every other commit, a focus event's included, is read in its own task. So is one under the
// agent's clock, whose jump expects the pass within it, and one in a hidden document, which gets no frame. A pass
// that draws symbols writes a symbol's placeholder, which sizes the symbol in that frame only where an image has a
// `data:` source's size by the next microtask checkpoint, as Chromium's has; WebKit loads it in a later task, so
// there no such pass waits. The rasters' pass (`plain`) writes none, and waits in every engine.
let Framed = 0, Sized;
function framed() {
  if (!Images.size || rt.clock.agent || document.visibilityState !== "visible") return false;
  if (Framed) return true;
  const e = globalThis.event;
  if (!(e instanceof UIEvent) || e instanceof FocusEvent || !e.isTrusted && !rt.isInputClick(e)) return false;
  if (Refresh.plain) return true;
  if (Sized === undefined) {
    const probe = new Image();
    Sized = false; probe.src = symbolPlaceholder(1, 1);
    queueMicrotask(() => { Sized = probe.naturalWidth > 0; });
  }
  return Sized;
}
function schedule() {
  if (typeof window === "undefined" || globalThis.__exactRender) return Refresh?.();
  if (framed()) { Framed ||= requestAnimationFrame(() => { Framed = 0; flush(); }); return; }
  if (Pending) return;
  Pending = true;
  // After runs before navigation projection and queued root-font commands.
  // A microtask reads their final styles without waiting on a visible frame.
  queueMicrotask(flush);
}
function scheduleAll() {
  RefreshAll = true;
  schedule();
}
// A raster with a `-exact-tint-color` is a template (element_symbol.rs `tinted_raster`, LLP 1011 §3): its alpha masks
// the tint, by the page's rule for `data-exact-tinted` (index.html). A source that becomes a raster takes the mark and
// its file as the mask; one that becomes a symbol (or no tint) drops them, and what `tintFit` wrote.
const TEMPLATE = ["mask-image", "mask-size", "mask-position", "--exact-tint-fit"];
// The selectors whose rules declare `--exact-tint` (the class rules nest under the root's selector, as `& .c1`), read
// from the sheets once, and again when the document holds another sheet (the plan's, in place of a served page's; a
// loaded piece's) or one holds another count of rules: the scan per image built was 6% of a scrolling feed's task time
// (LLP 1071.001 A5).
let Tints = null, Sheets = [], Counts = [];
const collect = (rules, into) => { for (const r of rules) { if (r.selectorText && r.style?.getPropertyValue("--exact-tint")) into.add(r.selectorText.replace(/^&\s*/, "")); if (r.cssRules) collect(r.cssRules, into); } };
const count = sh => { try { return sh.cssRules.length; } catch { return 0; } }; // another origin's sheet gives no rule
const tints = () => {
  const sheets = document.styleSheets;
  if (!Tints || sheets.length !== Sheets.length || Sheets.some((sh, i) => sh !== sheets[i] || Counts[i] !== count(sh))) {
    Sheets = [...sheets]; Counts = Sheets.map(count); Tints = new Set();
    Sheets.forEach((sh, i) => { if (Counts[i]) collect(sh.cssRules, Tints); });
  }
  return Tints;
};
const tinted = e => {
  if (e.style.getPropertyValue("--exact-tint")) return true;
  if (!e.classList.length) return false;
  const rules = tints();
  return [...e.classList].some(c => rules.has("." + c));
};
// A selector for every picture a rule of the build can fit by its box: the classes and the valued attributes in the
// selector of each rule whose `--exact-tint-size` is a `var()`, which css.rs writes for `scale-down`. A breakpoint's
// rule names its pictures by attribute (`[data-exact-media]`, media.rs); what tells a rule's state is left out, so a
// picture matches whether or not the rule applies now. Read from the sheets `tints` read, and again when it reads
// them again.
let Boxed, BoxedOf;
const boxed = () => {
  const of = tints();
  if (BoxedOf !== of) {
    BoxedOf = of;
    const found = new Set();
    const keep = rules => { for (const r of rules) { if (r.style?.getPropertyValue("--exact-tint-size").includes("var(")) for (const c of r.selectorText?.match(/\.[\w-]+|\[[\w-]+="[^"]*"\]/g) ?? []) found.add(c); if (r.cssRules) keep(r.cssRules); } };
    Sheets.forEach((sh, i) => { if (Counts[i]) keep(sh.cssRules); });
    Boxed = [...found].join();
  }
  return Boxed;
};
/** Whether the rasters' pass must read a tinted raster's computed style to fit its mask. The page's rule (index.html)
 * fits a mask by what a build writes beside `object-fit` and `object-position` (css.rs, style.rs), so most pictures
 * need no pass and a commit that changes them reads nothing. One needs it that a rule can fit by its box
 * (`scale-down`, `boxed`), whatever fit is written on it, since the rule may win or come to apply; whose written fit
 * or position only computed style resolves (a `var()`, a value the browser refuses); whose mask is its class's, which
 * `tintPass` checks against its source; or that a pass has written a fit to. symbols.js's pass, which reads its
 * symbols whatever they are, reads every tinted raster with them: a plan that draws symbols links none of this. */
function unfit(e) {
  const own = name => e.style.getPropertyValue(name), fit = own("object-fit"), at = own("--exact-object-position");
  const reads = !own("mask-image") || own("mask-size") || own("mask-position")
    // A written fit beside the size the build writes for it (style.rs), which `scale-down`'s and a `var()`'s are not.
    || fit && own("--exact-tint-size") !== ({ fill: "100% 100%", none: "auto" }[fit] ?? fit)
    || boxed() && e.matches(boxed())
    || at && (at.includes("(") || !globalThis.CSS?.supports?.("object-position", at));
  if (!reads) ScaleDown.delete(e);
  return reads;
}
export function template(e, v, literal) {
  if (e.localName !== "img" || !v || !tinted(e)) {
    if (e.$template) {
      for (const p of TEMPLATE) e.style.removeProperty(p);
      e.removeAttribute("data-exact-tinted");
      if (e.$cors) e.removeAttribute("crossorigin");
      e.$template = e.$cors = false;
    }
    return;
  }
  image(e);
  e.$template = true;
  e.$untemplate = () => template(e, null);
  // A literal source's mark is the build's or the server's and its class holds its mask: nothing is written here,
  // and the commit's refresh checks the mask and fits it with the rest.
  if (literal && e.hasAttribute("data-exact-tinted") && !e.style.getPropertyValue("mask-image")) return;
  const mask = `url(${JSON.stringify(v)})`;
  if (e.style.getPropertyValue("mask-image") !== mask) e.style.setProperty("mask-image", mask);
  if (!e.hasAttribute("data-exact-tinted")) e.setAttribute("data-exact-tinted", "");
  // The mask's fetch is a CORS one, and so is the picture's, for one response to answer both (element_symbol.rs
  // `image_marks`). The source is written after this, so its fetch starts in that mode.
  if (!e.hasAttribute("crossorigin")) { e.setAttribute("crossorigin", ""); e.$cors = true; }
  // Where its fit is read at all (`unfit`), it is with the rest's once the tree is whole (`Refresh`): read here,
  // between one picture's writes and the next's, it would bring style up to date for each. A source that arrives
  // outside a commit asks for that pass.
  schedule();
}
/** Start `refresh`, the pass, after each commit and each change this page's commits do not make. Answers its
 * scheduling. */
export function watch(refresh) {
  Refresh = refresh;
  RefreshAll = true;
  // A frame the pass before this one waits for (the rasters', where symbols.js arrives after a press) is not this
  // one's to keep: its first run is scheduled as its own writes need (`framed`).
  if (Framed) { cancelAnimationFrame(Framed); Framed = 0; schedule(); }
  if (!rt.After.includes(schedule)) rt.After.push(schedule);
  if (typeof window !== "undefined" && !globalThis.__exactRender) {
    (globalThis.exact ??= {}).refreshSymbols = scheduleAll;
    // A bare plan need not commit on resize, nor when the colour scheme or the
    // contrast recolours a title, whose colour the symbol on its face takes (as
    // glue.js `mediaChanged` refreshes too). Projection can follow the resize
    // listener, so observe its published marker rather than repeat its rule.
    addEventListener("resize", scheduleAll);
    for (const query of ["(prefers-color-scheme: dark)", "(prefers-contrast: more)"]) matchMedia(query).addEventListener("change", scheduleAll);
    matchMedia("(forced-colors: active)").addEventListener("change", event => { if (!event.matches) scheduleAll(); });
    Observer?.disconnect?.();
    Root = document.getElementById("exact-root");
    Observer = new MutationObserver(records => { if (absorb(records)) schedule(); });
    if (Root) Observer.observe(Root, {
      attributes: true, subtree: true, childList: true, characterData: true, attributeFilter: OBSERVED_ATTRS,
    });
    if (document.documentElement) Observer.observe(document.documentElement, {
      attributes: true, attributeFilter: ["dir", "style", "class", "data-x-scrub", "data-x-modes"],
    });
    if (document.head) Observer.observe(document.head, {
      childList: true, subtree: true, characterData: true,
    });
  }
  return schedule;
}
/** What this module does once for a page whatever its state, the tint-rule scan: the entry runs it in a task before
 * the first render's (build.mjs). */
export const prepare = () => void tints();
/** The pass for a page that tints rasters and has no symbols.js yet. Answers `template`, which a bound source that is
 * a file goes through (image-source.js). */
export function rasters() {
  // A literal raster as it is built or adopted; symbols.js takes a symbol and an `app:/` file too.
  rt.Hooks.image = e => template(e, e.getAttribute("src"), true);
  if (typeof document === "undefined") return template;
  watch(targets => {
    if (typeof window === "undefined" || globalThis.__exactRender) return; // the render host's document computes no style
    const rasters = [];
    for (const el of targets ?? Images) if (el.isConnected && el.$template && unfit(el)) rasters.push(el);
    tintPass(rasters, ScaleDown);
    taken();
  });
  Refresh.plain = true;
  return template;
}
