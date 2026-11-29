// Shared elements on the web (LLP 1013.000 D7): CSS View Transitions, the
// browser's own, for the commits that hand a `sharedElement` name from one
// element to another. Loaded after first paint with presence-glue.js, by a
// plan with a `-exact-layout-transition` (rt.js `pr`), which a pair needs at one
// end at least; until then a commit cuts.
//
// Before a commit's flush, the named elements inside each region or list
// about to rerun are the possible leavers. If there are any, the commit's
// tree update runs inside `document.startViewTransition`: the leavers get a
// `view-transition-name` before the browser captures the old state; in the
// update, after the flush, each name's new holder gets the same one, its
// group the pair's curve (the arriver's `-exact-layout-transition`, else the
// leaver's; a spring as `linear()`), and is scrolled into view. A leaver
// still there keeps its name (it moves, as the browser moves it). With no
// pair that has a curve the transition is skipped and the update still
// runs. The browser calls the update asynchronously: until it has run, later
// commits' updates wait behind it, in order.
//
// A route's own entrance and exit (LLP 1013.001) share that call. Only the
// route a push adds or a pop removes takes part, under a name it holds on one
// side of the change alone: a popped route whose exit is declared is named
// before the old state is captured, and a pushed route whose entrance is
// declared after the flush, in the new state. The root stays unnamed, so the
// page beneath is the live page; the route beneath a pushed one is held shown,
// and the pushed one inert, until the transition ends (navigation.js
// `holdRoutes`). A push in a commit that needs no transition otherwise starts
// one after its flush: the old state then names nothing, and the browser shows
// nothing of the new until it has run the update.

import { hold, within } from './focus.js';
import { rt as Link } from './rt-link.js';
import { rowKey } from './rows.js';
import { shownStacks, holdRoutes } from './navigation.js';

const NAME = '[data-shared-element]';
let pending = null; // the tails waiting for a transition's update
let running = null; // the transition animating, if any
let style = null;
let serial = 0;
let transitionId = 0;
let latestReady = Promise.resolve();

// What waits for the commits a transition holds to have run (input-glue.js: a tapped file input's own picker).
(globalThis.exact ??= {}).afterCommit = run => { if (pending) pending.after.push(run); else run(); };

/** Whether an effect in `queue` will run during `flush()` (rt.js `fresh` / `due`).
 * Mock region entries without a reactive state (`s === undefined`) are treated as due. */
const effectDue = n => !n.gone && (n.s === undefined || n.s === 2 || (n.s === 1 && !!n.src?.some(s => s.fn && s.s !== 0)));

const depthOf = n => {
  let d = 0;
  for (let u = n.up; u; u = u.up) d++;
  return d;
};

const doomed = (n, scopes) => {
  if (!scopes.size) return false;
  for (let u = n.up; u; u = u.up) if (scopes.has(u)) return true;
  return false;
};

/** Walk the DOM nodes inside `[a, b]` (exclusive when `!inclusive`, inclusive when `inclusive`). */
function forEachInRange(range, visit) {
  const [a, b, inclusive] = range;
  if (!a || !b || !a.parentNode || a.parentNode !== b.parentNode) return;
  if (inclusive) {
    for (let e = a; e; e = e.nextSibling) {
      visit(e);
      if (e === b) break;
    }
    return;
  }
  for (let e = a.nextSibling; e && e !== b; e = e.nextSibling) visit(e);
}

function findRange(ranges, el) {
  for (const r of ranges) {
    let hit = false;
    forEachInRange(r, e => {
      if (e === el || (e.nodeType === 1 && e.contains?.(el))) hit = true;
    });
    if (hit) return r;
  }
  return null;
}

const inRanges = (ranges, el) => !!findRange(ranges, el);

/** Merge a region's `sharedElement` arrival spec:
 * `0` none, `1` dynamic (may have curve), `2` dynamic (no curve),
 * `string[]` literal names (all curved), `[...names, 0]` (none curved), `[...names, curvedNames]` (mixed). */
function addArrives(arrives, spec) {
  if (!spec) return;
  if (spec === 1) { arrives.any = arrives.anyCurved = true; return; }
  if (spec === 2) { arrives.any = true; return; }
  const last = spec.at(-1);
  const hasTail = last === 0 || Array.isArray(last);
  const end = hasTail ? spec.length - 1 : spec.length;
  for (let i = 0; i < end; i++) {
    arrives.names.add(spec[i]);
    if (!hasTail) arrives.curved.add(spec[i]);
  }
  if (Array.isArray(last)) for (const name of last) arrives.curved.add(name);
}

/** Preflight an `armRegion` descriptor (`mount.js`) without mutating DOM. */
function inspectArm(d) {
  const { a, b, arm, s, matched, bound, a0, a1, subject, ready, sh } = d;
  if (!b) return {};
  const untracked = Link.untracked ?? (f => f());
  const catchUp = Link.catchUp ?? (f => f());
  try {
    return untracked(() => {
      const want = ready ? catchUp(() => ready()).want : (() => {
        const v = subject(), w = (matched ? v != null : v) ? 0 : a1 ? 1 : -1;
        if (w === arm && matched && v != null) catchUp(() => Link.write(bound.n, v));
        return w;
      })();
      if (want === arm) return {};
      const hasArm = want === 0 ? !!a0 : want === 1 && !!a1;
      return {
        ranges: arm >= 0 ? [[a, b, false, hasArm]] : [],
        scopes: s ? [s] : [],
        arrives: hasArm ? (Link.sharedRegions ? (sh?.[want] ?? 0) : 1) : 0,
      };
    });
  } catch {
    return { trapped: true };
  }
}

/** Preflight an `each` descriptor (`mount.js`) without mutating DOM. */
function inspectEach(d) {
  const { a, b, rows, order, pure, list, key, prepared, sh, lazy } = d;
  if (!b) return {};
  // While this list still holds unadopted lazy SSR rows (`!r.s`), never write new item/index
  // values before `adoptAll()` reads the server-rendered branch; fall back conservatively.
  if (lazy && [...rows.values()].some(r => !r.s)) return { ranges: [[a, b, false, false]], scopes: [], arrives: 1 };
  const untracked = Link.untracked ?? (f => f());
  const catchUp = Link.catchUp ?? (f => f());
  try {
    return untracked(() => {
      const rowArrives = Link.sharedRegions ? (sh ?? 0) : 1;
      if (prepared) {
        const res = catchUp(() => prepared());
        if (!res) return {};
        const { next, gone } = res;
        let adds = false;
        for (const k of next.keys()) if (!rows.has(k)) { adds = true; break; }
        return {
          ranges: [...gone.values()].map(r => [r.start, r.end, true, adds]),
          scopes: [...gone.values()].map(r => r.s).filter(Boolean),
          arrives: adds ? rowArrives : 0,
        };
      }
      const items = list();
      const keys = pure ? null : items.map((item, i) => key(() => item, () => i));
      const keyAt = i => (keys ? keys[i] : key(() => items[i], () => i));
      if (pure && order && items.length === order.length) {
        let i = 0;
        for (; i < items.length; i++) {
          const item = items[i], r = order[i];
          if (r.item.n.v === item) continue;
          if (rowKey(keyAt(i)) !== r.k) break;
          catchUp(() => Link.writeItem(r.item.n, item));
        }
        if (i === items.length) return {};
      }
      const next = new Map(), gone = new Map(rows), seen = new Map();
      let adds = false;
      for (let i = 0; i < items.length; i++) {
        const item = items[i], k = rowKey(keyAt(i), next, seen);
        const r = rows.get(k);
        if (r && !r.s?.gone) {
          gone.delete(k);
          catchUp(() => {
            if (!Object.is(r.item.n.v, item)) Link.writeItem(r.item.n, item);
            if (r.index.n.v !== i) Link.write(r.index.n, i);
          });
        } else {
          adds = true;
        }
        next.set(k, r ?? true);
      }
      return {
        ranges: [...gone.values()].map(r => [r.start, r.end, true, adds]),
        scopes: [...gone.values()].map(r => r.s).filter(Boolean),
        arrives: adds ? rowArrives : 0,
      };
    });
  } catch {
    return { trapped: true };
  }
}

/** Inspect queued region effects top-down before `flush()` (without mutating the DOM) to find
 * the exact leaving ranges, leaving `[data-shared-element]` nodes that can pair, and pending
 * navigation/tab attribute updates. */
function inspect(queue, scrollIds) {
  const ranges = [];
  const leavingScopes = new Set();
  const arrives = { any: false, anyCurved: false, names: new Set(), curved: new Set() };
  const raw = new Map();
  const counts = new Map();
  const tabAttrs = new Map();
  const visited = new Set();
  const todo = [];
  let cursor = 0;

  const addRaw = (el, name) => {
    if (name && !raw.has(el)) { raw.set(el, name); counts.set(name, (counts.get(name) ?? 0) + 1); }
  };

  const enqueue = () => {
    for (; cursor < queue.length; cursor++) {
      const n = queue[cursor];
      if (!visited.has(n) && (n.$r || n.$listPlan || n.$sharedProp || n.$scroll || n.$tabAttr)) todo.push(n);
    }
    if (todo.length > 1) todo.sort((a, b) => depthOf(a) - depthOf(b));
  };

  enqueue();
  while (todo.length) {
    const n = todo.shift();
    if (visited.has(n)) continue;
    visited.add(n);
    if (!effectDue(n) || doomed(n, leavingScopes)) continue;
    if (n.$sharedProp) {
      if (Array.isArray(n.$sharedProp)) {
        const [e, f] = n.$sharedProp;
        let v;
        try { v = (Link.untracked ?? (g => g()))(f); } catch { return { old: new Map(), ranges: [], tabAttrs: new Map() }; }
        const prev = e.isConnected ? e.getAttribute('data-shared-element') || null : null;
        const next = v == null ? null : String(v) || null;
        if (prev !== next) {
          if (prev) addRaw(e, prev);
          if (next) addArrives(arrives, [next]);
        }
      } else {
        arrives.any = arrives.anyCurved = true;
      }
      continue;
    }
    if (n.$tabAttr) {
      const [e, name, f] = n.$tabAttr;
      let v;
      try { v = (Link.untracked ?? (g => g()))(f); } catch { return { old: new Map(), ranges: [], tabAttrs: new Map() }; }
      let map = tabAttrs.get(e);
      if (!map) tabAttrs.set(e, (map = new Map()));
      map.set(name, v == null ? null : String(v));
      continue;
    }
    if (n.$scroll) {
      const sh = n.$scroll.$list?.sharedSpec?.();
      if (sh) addArrives(arrives, sh);
      continue;
    }
    let plan;
    if (n.$listPlan) {
      plan = n.$listPlan();
    } else {
      const desc = n.$r();
      if (Array.isArray(desc)) {
        ranges.push([desc[0], desc[1], false, false]);
        arrives.any = arrives.anyCurved = true;
        continue;
      }
      plan = 'arm' in desc ? inspectArm(desc) : 'rows' in desc ? inspectEach(desc) : desc;
    }
    if (plan.trapped) return { old: new Map(), ranges: [], tabAttrs: new Map() };
    if (plan.scopes) for (const s of plan.scopes) leavingScopes.add(s);
    if (plan.ranges) for (const r of plan.ranges) ranges.push(r);
    if (plan.arrives) addArrives(arrives, plan.arrives);
    if (cursor < queue.length) enqueue();
  }

  // A portal mover placed inside a leaving range is rescued unless its own declaration anchor leaves too.
  const rescued = (el, stop) => {
    for (let p = el; p && p !== stop; p = p.parentNode) {
      if (p.$portal && !inRanges(ranges, p.$portal.anchor)) return true;
    }
    return false;
  };
  const collectSubtree = rootEl => {
    if (!rootEl || rootEl.nodeType !== 1) return;
    if (rootEl.matches(NAME)) addRaw(rootEl, rootEl.getAttribute('data-shared-element'));
    for (const d of rootEl.querySelectorAll(NAME)) {
      if (!rescued(d, rootEl)) addRaw(d, d.getAttribute('data-shared-element'));
    }
  };
  for (const r of ranges) {
    forEachInRange(r, e => {
      if (e.nodeType === 8 && e.$portal) {
        collectSubtree(e.$portal.e);
        return;
      }
      if (e.nodeType !== 1) return;
      if (e.$portal && !inRanges(ranges, e.$portal.anchor)) return;
      collectSubtree(e);
    });
  }
  // Portal declarations nested inside elements of a leaving range also remove their movers.
  if (ranges.length) {
    for (const m of Link.portalMovers?.() ?? []) {
      if (inRanges(ranges, m.anchor)) collectSubtree(m.e);
    }
  }

  const old = new Map();
  if (raw.size) {
    if (!arrives.anyCurved) {
      for (const sh of Link.waitingShared?.(tabAttrs, r => inRanges(ranges, r)) ?? []) addArrives(arrives, sh);
      for (const sh of Link.listsShared?.(scrollIds) ?? []) addArrives(arrives, sh);
    }
    for (const [el, name] of raw) {
      if (counts.get(name) !== 1) continue;
      const canPair = curve(el)
        ? arrives.any || arrives.names.has(name)
        : arrives.anyCurved || arrives.curved.has(name);
      if (canPair) old.set(el, name);
    }
  }
  return { old, ranges, tabAttrs };
}

/** The top route of each root whose declared exit will play on this commit's pop. */
function collectExits(routes, ranges, tabAttrs) {
  const exits = new Map();
  for (const [nav, was] of routes) {
    const top = was.at(-1), prev = was.at(-2);
    if (
      !top ||
      !prev ||
      ['modal', 'popover'].includes(top.getAttribute('navigationPresentation')) ||
      top.getAttribute('navigationSource') ||
      !plays(part(top, 'old')) ||
      was.slice(0, -1).some(r => inRanges(ranges, r))
    ) continue;
    const navMap = tabAttrs.get(nav);
    const hasNavKey = !!navMap?.has('navigationKey');
    const prevMap = tabAttrs.get(prev);
    const prevKey = prevMap?.has('navigationKey') ? prevMap.get('navigationKey') : prev.getAttribute('navigationKey');
    const topRange = findRange(ranges, top);
    const popped = hasNavKey
      ? (prevKey != null && navMap.get('navigationKey') === prevKey)
        || (!!topRange && !topRange[3] && navMap.get('navigationKey') === top.getAttribute('navigationKey'))
      : !!topRange && !topRange[3];
    if (popped) exits.set(top, ident());
  }
  return exits;
}

/** A `-exact-layout-transition` as the group's duration, delay and timing
 * function. The row is carried as the host writes it: times in
 * milliseconds without a unit (`300 0 ease`), or with one as authored, its
 * words in any ASCII case (motion/src/word.rs). */
export function curve(el) {
  const text = el?.style.getPropertyValue('--exact-layout-transition').trim().replace(/[A-Z]+/g, c => c.toLowerCase());
  if (!text || text === 'none') return null;
  const decl = text.split(/,(?![^(]*\))/).pop().trim(); // the last declaration; an easing's commas are inside it
  const times = [];
  let timing = 'ease';
  for (const t of decl.match(/(?:cubic-bezier|steps|linear)\([^)]*\)|\S+/g) ?? []) {
    const ms = /^(-?[\d.]+)(ms|s)?$/.exec(t);
    if (ms) { times.push(+ms[1] * (ms[2] === 's' ? 1000 : 1)); continue; }
    if (t !== 'all') timing = t;
  }
  return times[0] > 0 ? { duration: times[0], delay: times[1] ?? 0, timing } : null;
}

function ident() { return `exact-se-${++serial}`; }

const PARTS = { new: '--exact-view-transition-new', old: '--exact-view-transition-old' };
/** A route's entrance or exit (LLP 1013.001 D1): its `animation` as CSS, `none` (the author's cut), or '' when it
 * declares none. */
const part = (route, which) => route.style.getPropertyValue(PARTS[which]).trim();
const plays = css => css !== '' && css !== 'none';

/** The eligible route changes between two `shownStacks` (LLP 1013.001 D2): at each root, one route pushed onto the
 * selected stack or popped off it, never a sheet's or a zoom's. A tab switch or a swap changes the stack otherwise. */
function routeChanges(before, after) {
  const out = [];
  for (const [nav, was] of before) {
    const now = after.get(nav) ?? [];
    let change = null;
    if (was.length && now.length === was.length + 1 && was.every((r, i) => now[i] === r)) change = { owner: now.at(-1), beneath: was.at(-1), which: 'new' };
    else if (now.length && was.length === now.length + 1 && now.every((r, i) => was[i] === r)) change = { owner: was.at(-1), beneath: now.at(-1), which: 'old' };
    if (!change || ['modal', 'popover'].includes(change.owner.getAttribute('navigationPresentation')) || change.owner.getAttribute('navigationSource')) continue;
    out.push({ ...change, css: part(change.owner, change.which) });
  }
  return out;
}

/** Holds `inflight.n` and `exact.viewTransition()` until both `t.ready` settles and the deferred tails have run. */
function defer(tails, inflight, run, isFade = false, initialAfter = []) {
  const ownPending = (pending = Object.assign(tails, { after: [...initialAfter], isFade, draining: false, handoff: null }));
  let drained = false, readyDone = false, held = true, superseded = false, resolveDrain, resolveHandoff;
  const drainedPromise = new Promise(r => { resolveDrain = r; });
  const handoffPromise = new Promise(r => { resolveHandoff = r; });
  const releaseInflight = () => {
    if (held && drained && readyDone) {
      held = false;
      inflight.n--;
    }
  };
  inflight.n++;
  const drain = () => {
    if (pending !== ownPending || drained) return;
    ownPending.draining = true;
    const list = ownPending;
    let firstErr, threw = false, idx = 0;
    const fail = err => { if (!threw) { firstErr = err; threw = true; } else console.error(err); };
    try {
      // Keep `pending === list` while draining so reentrant cuts queue at the back
      // in FIFO order instead of overtaking already-queued tails, while a reentrant
      // fade promotion moves `pending` off `list` and carries remaining tails forward.
      while (list.length) {
        const item = list.shift();
        try {
          run(item, idx++);
        } catch (err) {
          fail(err);
        }
        if (pending !== list) break;
      }
    } finally {
      if (pending === list) pending = null;
      try {
        for (const f of list) if (!f.ran) { try { f.release(); } catch (err) { fail(err); } }
        for (const f of list.after) { try { f(); } catch (err) { fail(err); } }
      } finally {
        drained = true;
        resolveDrain();
        releaseInflight();
      }
    }
    if (threw) throw firstErr;
  };
  const onHandoff = cleanup => {
    ownPending.handoff = () => {
      superseded = true;
      try { cleanup(); } catch (err) { console.error(err); }
      drained = true;
      resolveDrain();
      resolveHandoff();
      readyDone = true;
      releaseInflight();
    };
  };
  const settleReady = (t, after) => {
    let ownReady;
    const ready = (ownReady = Promise.race([t.ready, handoffPromise])
      .then(() => {
        for (const f of after ?? []) {
          if (superseded || Link.poisoned?.()) break;
          try { f(); } catch (err) { console.error(err); }
        }
      }, () => {})
      .then(() => drainedPromise)
      .finally(() => { readyDone = true; releaseInflight(); })
      .then(() => (latestReady !== ownReady ? latestReady : undefined)));
    latestReady = ready;
    (globalThis.exact ??= {}).viewTransition = () => latestReady;
  };
  const abort = () => { try { drain(); } finally { readyDone = true; releaseInflight(); } };
  const fallback = () => { try { drain(); } catch (e) { console.error(e); } };
  return { drain, onHandoff, settleReady, abort, fallback, pending: ownPending };
}

/** Whether `owner` is still the visible active top route of a shown stack under `root`. */
function stillTop(root, owner) {
  if (!root || !owner.isConnected) return false;
  for (let el = owner; el && el !== root; el = el.parentElement) {
    if (el.hidden || el.getAttribute?.('aria-hidden') === 'true'
      || el.style?.visibility === 'hidden' || el.style?.display === 'none') return false;
  }
  for (const stack of shownStacks(root).values()) if (stack.at(-1) === owner) return true;
  return false;
}

/** After a commit's flush that needed no transition: a push whose route declares its entrance plays it, in a
 * transition started now. */
function entrance(before, root, inflight, after) {
  if (pending || Link.poisoned?.()) return;
  const change = routeChanges(before, shownStacks(root)).find(c => c.which === 'new' && plays(c.css));
  if (!change) return;
  if (running) { running.skipTransition(); running = null; }
  const myId = ++transitionId;
  const id = ident(), { owner } = change;
  const release = holdRoutes(change.beneath, owner);
  // Route projection can synchronously dispatch blur and reenter the runtime (including a tab cut).
  if (transitionId !== myId || pending || Link.poisoned?.() || !stillTop(root, owner)) {
    try { release(); } catch (err) { console.error(err); }
    return;
  }
  let released = false, entered = false;
  const undo = () => {
    if (owner.style.viewTransitionName === id) owner.style.viewTransitionName = '';
    if (!released) { released = true; try { release(); } catch (err) { console.error(err); } }
  };
  style ??= document.head.appendChild(document.createElement('style'));
  style.textContent = `:root{view-transition-name:none}::view-transition-new(${id}){animation:${change.css}}`;
  const d = defer([], inflight, f => f());
  d.pending.capturedOld = new Set();
  d.pending.capturedExits = new Set();
  d.pending.scrollIds = [];
  let t;
  d.onHandoff(() => {
    if (running === t) running = null;
    undo();
    try { t?.skipTransition(); } catch {}
  });
  try {
    t = document.startViewTransition(() => {
      d.drain();
      if (transitionId !== myId || Link.poisoned?.() || !stillTop(root, owner)) { undo(); return; }
      owner.style.viewTransitionName = id;
      entered = true;
    });
  } catch {
    undo();
    d.abort();
    return;
  }
  running = t;
  const clean = () => {
    if (running === t) running = null;
    undo();
    d.fallback();
  };
  d.settleReady(t, after);
  t.updateCallbackDone.then(() => { if (!entered) t.skipTransition(); }, d.fallback);
  t.finished.then(clean, clean);
}

/** `startViewTransition()` (LLP 1013.003): the commit's tree update `runs` inside a transition of the whole page, the
 * root's own cross-fade as the browser plays it; its pushes and pops play nothing of their own. */
function crossFade(runs, inflight, after, initialAfter = []) {
  if (running) { running.skipTransition(); running = null; }
  ++transitionId;
  // the root takes part again: the other transitions here leave it unnamed
  if (style) style.textContent = '';
  const list = Array.isArray(runs) ? runs : [runs];
  const d = defer(list, inflight, f => f(), true, initialAfter);
  let t;
  try {
    t = document.startViewTransition(() => {
      d.drain();
    });
  } catch {
    d.abort();
    return true;
  }
  running = t;
  d.settleReady(t, after);
  const clean = () => { if (running === t) running = null; d.fallback(); };
  t.updateCallbackDone.then(null, d.fallback);
  t.finished.then(clean, clean);
  return true;
}

function startShared(tails, old, exits, root, routes, inflight, after, initialAfter = [], scrollIds = []) {
  const before = new Map([...document.querySelectorAll(NAME)].map(e => [e, e.getAttribute('data-shared-element')])); // an arriver did not already hold this name
  // A second change ends the first at its end state (LLP 1013.001 D6).
  if (running) { running.skipTransition(); running = null; }
  const myId = ++transitionId;
  // Every candidate is captured under its own name; which ones left, and
  // whether a name left once and arrived once, is known after the flush.
  const ids = new Map(), curves = new Map(); // element → ident, its curve
  for (const el of old.keys()) {
    const id = ident();
    ids.set(el, id);
    curves.set(el, curve(el));
    el.style.viewTransitionName = id;
  }
  for (const [el, id] of exits) el.style.viewTransitionName = id;
  // Its own names only: a transition skipped by the next must not clear the
  // names the next just gave.
  const own = new Set([...ids.values(), ...exits.values()]);
  // Only the pairs move: the root and unpaired leavers are not shown.
  style ??= document.head.appendChild(document.createElement('style'));
  style.textContent = ':root{view-transition-name:none}';
  let paired = false, routed = false, result = true;
  const d = defer(tails, inflight, (f, i) => {
    const r = f();
    if (i === 0) result = r;
  }, false, initialAfter);
  d.pending.capturedOld = new Set(old.keys());
  d.pending.capturedExits = new Set(exits.keys());
  d.pending.scrollIds = [...scrollIds];
  const rules = [], named = [...old.keys(), ...exits.keys()], releases = [];
  const undoNames = () => {
    for (const el of named) if (own.has(el.style.viewTransitionName)) el.style.viewTransitionName = '';
    for (const release of releases.splice(0)) { try { release(); } catch (err) { console.error(err); } }
  };
  let t;
  d.onHandoff(() => {
    if (running === t) running = null;
    undoNames();
    try { t?.skipTransition(); } catch {}
  });
  try {
    t = document.startViewTransition(() => {
    d.drain();
    // A tail (or queued fade handoff) may have started a newer transition or poisoned
    // the runner while draining; do not overwrite its stylesheet, names, or route holds.
    if (transitionId !== myId || Link.poisoned?.()) { undoNames(); return; }
    // A leaver is gone, or kept only as an exit ghost (its own or an
    // ancestor's): it has left. One that stayed keeps its name and moves.
    const gone = new Map(); // name → the leavers that left
    for (const [el, name] of old) {
      const ghost = el.isConnected ? el.closest('[data-exiting]') : null;
      // Stayed: shown as it is, not moved on the browser's own curve (its
      // own layout transition, if any, moves it).
      if (el.isConnected && !ghost && el.getAttribute('data-shared-element') === name) { rules.push(`::view-transition-group(${ids.get(el)}),::view-transition-old(${ids.get(el)}),::view-transition-new(${ids.get(el)}){animation:none}`); continue; }
      gone.set(name, [...(gone.get(name) ?? []), [el, ghost]]);
    }
    const clearOld = [], applyPairs = [];
    for (const [name, left] of gone) {
      const arrivers = [...document.querySelectorAll(`[data-shared-element="${CSS.escape(name)}"]`)].filter(e => before.get(e) !== name);
      const to = left.length === 1 && arrivers.length === 1 ? arrivers[0] : null;
      const [el, ghost] = left[0];
      const c = to && (curve(to) ?? curves.get(el));
      if (!c) {
        for (const [e, g] of left) {
          if (e.isConnected && !g) e.style.viewTransitionName = '';
          rules.push(`::view-transition-group(${ids.get(e)}){display:none}`);
        }
        continue;
      }
      // Defer ghost removal, connected-leaver name clears, and scrollIntoView until route
      // validation (`holdRoutes`) succeeds; clear all connected leavers before assigning any
      // arriver name so two connected elements swapping names (`[a, b] -> [b, a]`) keep both.
      const id = ids.get(el);
      clearOld.push(() => {
        if (ghost === el) el.remove();
        else if (ghost) el.style.visibility = 'hidden';
        else if (el.isConnected) el.style.viewTransitionName = '';
      });
      applyPairs.push(() => {
        to.style.viewTransitionName = id;
        named.push(to);
        to.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
      });
      rules.push(`::view-transition-group(${id}),::view-transition-old(${id}),::view-transition-new(${id}){animation-duration:${c.duration}ms;animation-delay:${c.delay}ms;animation-timing-function:${c.timing}}`);
      paired = true;
    }
    // The route change, if any: its owner alone takes part (LLP 1013.001 D1).
    const changes = root ? routeChanges(routes, shownStacks(root)) : [];
    for (const [el, id] of exits) {
      // A popped route is in the old state alone, and plays its exit there.
      const popped = changes.find(c => c.which === 'old' && c.owner === el);
      if (el.isConnected) el.style.viewTransitionName = '';
      if (popped && plays(popped.css)) { rules.push(`::view-transition-old(${id}){animation:${popped.css}}`); routed = true; }
      else rules.push(`::view-transition-group(${id}){display:none}`);
    }
    for (const c of changes.filter(c => c.which === 'new' && plays(c.css) && stillTop(root, c.owner))) {
      const id = ident();
      c.owner.style.viewTransitionName = id;
      named.push(c.owner);
      own.add(id);
      releases.push(holdRoutes(c.beneath, c.owner));
      // Route projection can synchronously dispatch blur and switch tabs or start a newer transition.
      if (transitionId !== myId || Link.poisoned?.() || !stillTop(root, c.owner)) { paired = routed = false; undoNames(); return; }
      rules.push(`::view-transition-new(${id}){animation:${c.css}}`);
      routed = true;
    }
    if (transitionId !== myId || Link.poisoned?.()) { paired = routed = false; undoNames(); return; }
    for (const clear of clearOld) clear();
    for (const applyPair of applyPairs) applyPair();
    style.textContent = `:root{view-transition-name:none}${rules.join('')}`;
    });
  } catch {
    undoNames();
    d.abort();
    return result;
  }
  running = t;
  const clean = () => {
    if (running === t) running = null;
    undoNames();
    d.fallback();
  };
  t.updateCallbackDone.then(() => { if (!paired && !routed) t.skipTransition(); }, d.fallback);
  // Its animations exist once it is ready: what runs after a commit's tree
  // (the agent's clock registers and seeks them) runs again then. The agent
  // waits for that before it moves the clock (agent.js).
  d.settleReady(t, after);
  t.finished.then(clean, clean);
  return result;
}

/** Run a commit's tree update `tail`, inside a view transition when its
 * flush may hand a name on. Returns what `tail` returns, or true when it
 * waits for the browser. */
export function commit(tail, queue, inflight, after, fade, scrollIds = []) {
  // A deferred tree update keeps the press that caused it (focus.js), so a field it mounts may still
  // take the focus from the pressed control.
  // A tool call waits for its commit's deferred update, whose commands are the call's (calls.js).
  const deferred = () => {
    const held = hold(), call = { id: Link.Invocation.id }, run = () => { run.ran = true; Link.Invocation.pending.delete(call); return within(held, tail); };
    Link.Invocation.pending.add(call);
    run.release = () => { Link.Invocation.pending.delete(call); held?.release(); tail.unrun?.(); };
    return run;
  };
  if (pending) {
    if (fade && !pending.isFade) {
      // Promote an unrun non-fade transition (whose `:root` was excluded from its old snapshot)
      // into a whole-page cross-fade carrying every waiting tail and afterCommit hook.
      // Hold `pending` as a temporary fade queue across `handoff()` so ANY reentrant commit
      // triggered by route-hold release (cut, shared, or fade) queues in FIFO order instead
      // of flushing DOM writes prematurely or overwriting `pending`.
      const next = deferred();
      const staging = [];
      staging.after = [];
      staging.isFade = true;
      const oldPending = pending;
      const oldTails = oldPending.splice(0);
      const oldAfter = oldPending.after.splice(0);
      pending = staging;
      oldPending.handoff?.();
      const reentered = staging.splice(0);
      const reenteredAfter = staging.after.splice(0);
      pending = null;
      return crossFade([...oldTails, next, ...reentered], inflight, after, [...oldAfter, ...reenteredAfter]);
    }
    if (!fade && !pending.isFade && !pending.draining && pending.capturedOld && (queue.length || scrollIds.length)) {
      // A second commit arriving before the pending transition flushes may remove additional
      // shared elements or routes that were not captured in the first old-state snapshot.
      const allScrollIds = [...(pending.scrollIds ?? []), ...scrollIds];
      const root = document.getElementById('exact-root');
      const routes = root ? shownStacks(root) : new Map();
      const { old, ranges, tabAttrs } = inspect(queue, allScrollIds);
      const exits = collectExits(routes, ranges, tabAttrs);
      const hasNew =
        [...old.keys()].some(el => !pending.capturedOld.has(el)) ||
        [...exits.keys()].some(el => !pending.capturedExits.has(el));
      if (hasNew) {
        const next = deferred();
        const oldPending = pending;
        // Stage older work ahead of `handoff()` so a reentrant fade inherits it in FIFO order.
        const staging = [...oldPending.splice(0), next];
        staging.after = oldPending.after.splice(0);
        staging.isFade = false;
        pending = staging;
        oldPending.handoff?.();
        if (pending !== staging) return true;
        const allTails = staging.splice(0);
        const allAfter = staging.after.splice(0);
        pending = null;
        return startShared(allTails, old, exits, root, routes, inflight, after, allAfter, allScrollIds);
      }
      if (scrollIds.length) pending.scrollIds = allScrollIds;
    }
    pending.push(deferred());
    return true;
  }
  // Under reduce motion every change cuts (LLP 1013.000 D7, LLP 1013.001 D6).
  if (typeof document.startViewTransition !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) return tail();
  if (fade) return crossFade(deferred(), inflight, after);
  const root = document.getElementById('exact-root');
  const routes = root ? shownStacks(root) : new Map();
  const { old, ranges, tabAttrs } = inspect(queue, scrollIds);
  const exits = collectExits(routes, ranges, tabAttrs);
  if (!old.size && !exits.size) {
    const result = tail();
    if (root && !pending) entrance(routes, root, inflight, after);
    return result;
  }
  return startShared([deferred()], old, exits, root, routes, inflight, after, [], scrollIds);
}
