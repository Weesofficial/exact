import { expect, mock, test } from 'bun:test';

let mockShownStacks = () => new Map();
let mockHoldRoutes = () => () => {};
mock.module('./navigation.js', () => ({
  shownStacks: root => mockShownStacks(root),
  holdRoutes: (...args) => mockHoldRoutes(...args),
  inertAncestor: () => false,
}));

let sharedAfterCommit;

// A ViewTransition whose update callback never runs (e.g. compositor/GPU loss skipping the
// transition) must still drain pending commit tails so later UI commits never wedge.
test('a rejected ViewTransition drains pending tails and lets later commits run', async () => {
  const prev = {
    document: globalThis.document,
    matchMedia: globalThis.matchMedia,
    exact: globalThis.exact,
    CSS: globalThis.CSS,
  };
  try {
    globalThis.CSS = { escape: s => s };
    const style = { textContent: '' };
    let rejectUpdate, rejectFinished, rejectReady;
    globalThis.document = {
      head: { appendChild: el => el },
      createElement: () => style,
      getElementById: () => null,
      querySelectorAll: () => [],
      startViewTransition() {
        const updateCallbackDone = new Promise((_, rej) => { rejectUpdate = rej; });
        const ready = new Promise((_, rej) => { rejectReady = rej; });
        const finished = new Promise((_, rej) => { rejectFinished = rej; });
        return { updateCallbackDone, ready, finished, skipTransition() {} };
      },
    };
    globalThis.matchMedia = () => ({ matches: false });
    globalThis.exact = sharedAfterCommit ? { afterCommit: sharedAfterCommit } : {};

    const { rt } = await import('./rt-link.js');
    rt.Invocation ??= { id: 0, pending: new Set() };
    const { commit } = await import('./shared.js');
    sharedAfterCommit ??= globalThis.exact.afterCommit;

    const order = [];
    const inflight = { n: 0 };
    // Start a crossFade transition whose callback will never be invoked.
    expect(commit(() => { order.push('first'); return true; }, [], inflight, [], true)).toBe(true);
    // Queue a second commit and an afterCommit hook behind the stalled transition.
    expect(commit(() => { order.push('second'); return true; }, [], inflight, [], false)).toBe(true);
    globalThis.exact.afterCommit(() => order.push('after'));
    expect(order).toEqual([]);
    expect(inflight.n).toBe(1);

    // Reject the ViewTransition without running its update callback.
    rejectUpdate(new Error('skipped'));
    rejectReady(new Error('skipped'));
    rejectFinished(new Error('skipped'));
    await new Promise(r => setTimeout(r, 0));

    expect(order).toEqual(['first', 'second', 'after']);
    expect(inflight.n).toBe(0);

    // A subsequent commit runs immediately, proving `pending` is cleared.
    expect(commit(() => { order.push('third'); return true; }, [], inflight, [], false)).toBe(true);
    expect(order).toEqual(['first', 'second', 'after', 'third']);

    // A synchronous throw from startViewTransition must also restore inflight and drain pending tails
    // on both the crossFade path and the paired/routed transition path.
    globalThis.document.startViewTransition = () => { throw new Error('sync skip'); };
    expect(commit(() => { order.push('fourth'); return true; }, [], inflight, [], true)).toBe(true);
    expect(inflight.n).toBe(0);
    expect(order).toEqual(['first', 'second', 'after', 'third', 'fourth']);

    const sharedEl = {
      isConnected: true,
      style: { viewTransitionName: '' },
      getAttribute: name => (name === 'data-shared-element' ? 'card' : null),
      closest: () => null,
    };
    const root = { querySelectorAll: sel => (sel === '[data-shared-element]' ? [sharedEl] : []) };
    globalThis.document.getElementById = id => (id === 'exact-root' ? root : null);
    expect(commit(() => { order.push('fifth'); return true; }, [], inflight, [], false)).toBe(true);
    expect(inflight.n).toBe(0);
    expect(sharedEl.style.viewTransitionName).toBe('');
    expect(commit(() => { order.push('sixth'); return true; }, [], inflight, [], false)).toBe(true);
    expect(order).toEqual(['first', 'second', 'after', 'third', 'fourth', 'fifth', 'sixth']);
  } finally {
    if (prev.CSS === undefined) delete globalThis.CSS; else globalThis.CSS = prev.CSS;
    if (prev.document === undefined) delete globalThis.document; else globalThis.document = prev.document;
    if (prev.matchMedia === undefined) delete globalThis.matchMedia; else globalThis.matchMedia = prev.matchMedia;
    if (prev.exact === undefined) delete globalThis.exact; else globalThis.exact = prev.exact;
  }
});

test('a ViewTransition whose ready rejects before update still holds inflight and viewTransition until drain', async () => {
  const prev = {
    document: globalThis.document,
    matchMedia: globalThis.matchMedia,
    exact: globalThis.exact,
    CSS: globalThis.CSS,
  };
  try {
    globalThis.CSS = { escape: s => s };
    const style = { textContent: '' };
    let runUpdate, resolveUpdate, resolveFinished, rejectReady;
    globalThis.document = {
      head: { appendChild: el => el },
      createElement: () => style,
      getElementById: () => null,
      querySelectorAll: () => [],
      startViewTransition(cb) {
        runUpdate = cb;
        const updateCallbackDone = new Promise(res => { resolveUpdate = res; });
        const ready = new Promise((_, rej) => { rejectReady = rej; });
        const finished = new Promise(res => { resolveFinished = res; });
        return { updateCallbackDone, ready, finished, skipTransition() {} };
      },
    };
    globalThis.matchMedia = () => ({ matches: false });
    globalThis.exact = sharedAfterCommit ? { afterCommit: sharedAfterCommit } : {};

    const { rt } = await import('./rt-link.js');
    rt.Invocation ??= { id: 0, pending: new Set() };
    const { commit } = await import('./shared.js');
    sharedAfterCommit ??= globalThis.exact.afterCommit;

    const order = [];
    const inflight = { n: 0 };
    expect(commit(() => { order.push('mounted'); return true; }, [], inflight, [], true)).toBe(true);
    expect(inflight.n).toBe(1);

    let vtDone = false;
    const vt = globalThis.exact.viewTransition().then(() => { vtDone = true; });

    // Reject `ready` before the update callback runs: inflight and viewTransition must stay held.
    rejectReady(new Error('skipped early'));
    await new Promise(r => setTimeout(r, 0));
    expect(order).toEqual([]);
    expect(inflight.n).toBe(1);
    expect(vtDone).toBe(false);

    // Once the update callback runs and drains the tail, both settle cleanly.
    runUpdate();
    resolveUpdate();
    resolveFinished();
    await vt;
    expect(order).toEqual(['mounted']);
    expect(inflight.n).toBe(0);
    expect(vtDone).toBe(true);

    // A throwing afterCommit callback must still run sibling afterCommit callbacks,
    // release inflight, and resolve viewTransition even when updateCallbackDone rejects.
    const origConsoleError = console.error;
    const logged = [];
    console.error = (...a) => logged.push(a);
    try {
      let rejectUpdate;
      globalThis.document.startViewTransition = cb => {
        runUpdate = cb;
        const updateCallbackDone = new Promise((_, rej) => { rejectUpdate = rej; });
        const ready = new Promise((_, rej) => { rejectReady = rej; });
        const finished = new Promise(res => { resolveFinished = res; });
        return { updateCallbackDone, ready, finished, skipTransition() {} };
      };
      expect(commit(() => { order.push('after-throw'); return true; }, [], inflight, [], true)).toBe(true);
      globalThis.exact.afterCommit(() => { throw new Error('after hook failed'); });
      globalThis.exact.afterCommit(() => order.push('after-sibling'));
      const vtAfterThrow = globalThis.exact.viewTransition();
      let caught = null;
      try { runUpdate(); } catch (err) { caught = err; }
      expect(caught?.message).toBe('after hook failed');
      rejectUpdate(caught);
      rejectReady(caught);
      resolveFinished();
      await vtAfterThrow;
      expect(order).toContain('after-sibling');
      expect(inflight.n).toBe(0);
    } finally {
      console.error = origConsoleError;
    }
  } finally {
    if (prev.CSS === undefined) delete globalThis.CSS; else globalThis.CSS = prev.CSS;
    if (prev.document === undefined) delete globalThis.document; else globalThis.document = prev.document;
    if (prev.matchMedia === undefined) delete globalThis.matchMedia; else globalThis.matchMedia = prev.matchMedia;
    if (prev.exact === undefined) delete globalThis.exact; else globalThis.exact = prev.exact;
  }
});

test('a route entrance does not overwrite a pending cross-fade started synchronously inside tail', async () => {
  const prev = {
    document: globalThis.document,
    matchMedia: globalThis.matchMedia,
    exact: globalThis.exact,
    CSS: globalThis.CSS,
  };
  try {
    globalThis.CSS = { escape: s => s };
    const style = { textContent: '' };
    const transitions = [];
    const routeA = {
      getAttribute: () => null,
      style: { viewTransitionName: '', getPropertyValue: () => '' },
    };
    const routeB = {
      getAttribute: () => null,
      style: { viewTransitionName: '', getPropertyValue: p => p === '--exact-view-transition-new' ? 'enter 80ms linear both' : '' },
    };
    const nav = {};
    let stack = [routeA];
    const rootEl = {
      querySelectorAll: () => [],
    };
    globalThis.document = {
      head: { appendChild: el => el },
      createElement: () => style,
      getElementById: id => id === 'exact-root' ? rootEl : null,
      querySelectorAll: () => [],
      startViewTransition(cb) {
        let resolveUpdate, resolveReady, resolveFinished;
        const entry = {
          cb,
          skipped: false,
          finish() {
            cb();
            resolveUpdate();
            resolveReady();
            resolveFinished();
          },
        };
        const t = {
          updateCallbackDone: new Promise(r => { resolveUpdate = r; }),
          ready: new Promise(r => { resolveReady = r; }),
          finished: new Promise(r => { resolveFinished = r; }),
          skipTransition() { entry.skipped = true; },
        };
        transitions.push(entry);
        return t;
      },
    };
    globalThis.matchMedia = () => ({ matches: false });
    globalThis.exact = sharedAfterCommit ? { afterCommit: sharedAfterCommit } : {};

    mockShownStacks = () => new Map([[nav, stack]]);
    const { rt } = await import('./rt-link.js');
    rt.Invocation ??= { id: 0, pending: new Set() };
    const { commit } = await import('./shared.js');
    sharedAfterCommit ??= globalThis.exact.afterCommit;

    const inflight = { n: 0 };
    const order = [];
    const startPending = rt.Invocation.pending.size;
    commit(() => {
      stack = [routeA, routeB];
      order.push('outer');
      // Synchronous autofocus-style commit inside tail starts a cross-fade.
      commit(() => { order.push('inner-fade'); return true; }, [], inflight, [], true);
      return true;
    }, [], inflight, [], false);

    expect(transitions.length).toBe(1);
    expect(inflight.n).toBe(1);
    const vt = globalThis.exact.viewTransition();
    transitions[0].finish();
    await vt;
    expect(order).toEqual(['outer', 'inner-fade']);
    expect(inflight.n).toBe(0);
    expect(rt.Invocation.pending.size).toBe(startPending);
  } finally {
    mockShownStacks = () => new Map();
    if (prev.CSS === undefined) delete globalThis.CSS; else globalThis.CSS = prev.CSS;
    if (prev.document === undefined) delete globalThis.document; else globalThis.document = prev.document;
    if (prev.matchMedia === undefined) delete globalThis.matchMedia; else globalThis.matchMedia = prev.matchMedia;
    if (prev.exact === undefined) delete globalThis.exact; else globalThis.exact = prev.exact;
  }
});

test('a reentrant cross-fade inside a shared-element tail does not lose commits and viewTransition waits for it', async () => {
  const prev = {
    document: globalThis.document,
    matchMedia: globalThis.matchMedia,
    exact: globalThis.exact,
    CSS: globalThis.CSS,
  };
  try {
    globalThis.CSS = { escape: s => s };
    const style = { textContent: '' };
    const transitions = [];
    const leaver = {
      nodeType: 1,
      isConnected: false,
      style: { viewTransitionName: '', getPropertyValue: () => '' },
      matches: () => true,
      getAttribute: () => 'pill',
      querySelectorAll: () => [],
    };
    const startAnchor = { parentNode: null, nextSibling: leaver };
    const endAnchor = { parentNode: null, nextSibling: null };
    const parent = {};
    startAnchor.parentNode = parent;
    endAnchor.parentNode = parent;
    leaver.nextSibling = endAnchor;
    const region = { gone: false, $r: () => [startAnchor, endAnchor] };
    globalThis.document = {
      head: { appendChild: el => el },
      createElement: () => style,
      getElementById: () => null,
      querySelectorAll: () => [],
      startViewTransition(cb) {
        let resolveUpdate, resolveReady, resolveFinished;
        const entry = {
          cb,
          skipped: false,
          finish() {
            cb();
            resolveUpdate();
            resolveReady();
            resolveFinished();
          },
        };
        const t = {
          updateCallbackDone: new Promise(r => { resolveUpdate = r; }),
          ready: new Promise(r => { resolveReady = r; }),
          finished: new Promise(r => { resolveFinished = r; }),
          skipTransition() { entry.skipped = true; },
        };
        transitions.push(entry);
        return t;
      },
    };
    globalThis.matchMedia = () => ({ matches: false });
    globalThis.exact = sharedAfterCommit ? { afterCommit: sharedAfterCommit } : {};

    const { rt } = await import('./rt-link.js');
    rt.Invocation ??= { id: 0, pending: new Set() };
    const { commit } = await import('./shared.js');
    sharedAfterCommit ??= globalThis.exact.afterCommit;

    const inflight = { n: 0 };
    const order = [];
    const startPending = rt.Invocation.pending.size;
    // Start a shared-element transition, queue a non-fade commit behind it, and have the
    // first tail synchronously trigger a reentrant cross-fade (e.g. from autofocus).
    expect(commit(() => {
      order.push('shared-tail');
      commit(() => { order.push('reentrant-fade'); return true; }, [], inflight, [], true);
      return true;
    }, [region], inflight, [], false)).toBe(true);
    expect(commit(() => { order.push('queued-commit'); return true; }, [], inflight, [], false)).toBe(true);

    expect(transitions.length).toBe(1);
    let vtResolved = false;
    const vt = globalThis.exact.viewTransition().then(() => { vtResolved = true; });
    transitions[0].finish();
    // Reentrant cross-fade started inside tail: remaining queued commits are handed off to
    // the new cross-fade rather than flushing its DOM writes during the old callback, and
    // the existing viewTransition() promise still waits for the reentrant transition.
    expect(transitions.length).toBe(2);
    expect(style.textContent).toBe('');
    expect(order).toEqual(['shared-tail']);
    await new Promise(r => setTimeout(r, 0));
    expect(vtResolved).toBe(false);

    transitions[1].finish();
    await vt;
    expect(vtResolved).toBe(true);
    expect(order).toEqual(['shared-tail', 'queued-commit', 'reentrant-fade']);
    expect(inflight.n).toBe(0);
    expect(rt.Invocation.pending.size).toBe(startPending);

    // A fade submitted while a non-fade transition is still pending promotes it to a
    // whole-page cross-fade carrying every waiting tail without losing the fade flag.
    order.length = 0;
    transitions.length = 0;
    expect(commit(() => { order.push('shared-before-promote'); return true; }, [region], inflight, [], false)).toBe(true);
    expect(transitions.length).toBe(1);
    expect(style.textContent).toBe(':root{view-transition-name:none}');
    const vtPromoted = globalThis.exact.viewTransition();
    expect(commit(() => { order.push('promoted-fade'); return true; }, [], inflight, [], true)).toBe(true);
    expect(transitions.length).toBe(2);
    expect(transitions[0].skipped).toBe(true);
    expect(style.textContent).toBe('');
    expect(inflight.n).toBe(1);
    transitions[1].finish();
    await vtPromoted;
    expect(order).toEqual(['shared-before-promote', 'promoted-fade']);
    expect(inflight.n).toBe(0);
    expect(rt.Invocation.pending.size).toBe(startPending);
  } finally {
    if (prev.CSS === undefined) delete globalThis.CSS; else globalThis.CSS = prev.CSS;
    if (prev.document === undefined) delete globalThis.document; else globalThis.document = prev.document;
    if (prev.matchMedia === undefined) delete globalThis.matchMedia; else globalThis.matchMedia = prev.matchMedia;
    if (prev.exact === undefined) delete globalThis.exact; else globalThis.exact = prev.exact;
  }
});

test('reentrant cross-fade during holdRoutes in entrance and shared transitions does not orphan pending or clobber styles', async () => {
  const prev = {
    document: globalThis.document,
    matchMedia: globalThis.matchMedia,
    exact: globalThis.exact,
    CSS: globalThis.CSS,
  };
  try {
    globalThis.CSS = { escape: s => s };
    const style = { textContent: '' };
    const transitions = [];
    const nav = {};
    const routeA = { isConnected: true, style: { viewTransitionName: '', getPropertyValue: () => '' }, getAttribute: () => null };
    const routeB = { isConnected: true, style: { viewTransitionName: '', getPropertyValue: k => (k === '--exact-view-transition-new' ? 'slide 200ms' : '') }, getAttribute: () => null };
    let stack = [routeA];
    const leaver = {
      nodeType: 1,
      isConnected: false,
      style: { viewTransitionName: '', getPropertyValue: () => '' },
      matches: () => true,
      getAttribute: () => 'card',
      querySelectorAll: () => [],
    };
    const startAnchor = { parentNode: null, nextSibling: leaver };
    const endAnchor = { parentNode: null, nextSibling: null };
    const parent = {};
    startAnchor.parentNode = parent;
    endAnchor.parentNode = parent;
    leaver.nextSibling = endAnchor;
    const region = { gone: false, $r: () => [startAnchor, endAnchor] };
    globalThis.document = {
      head: { appendChild: el => el },
      createElement: () => style,
      getElementById: id => (id === 'exact-root' ? {} : null),
      querySelectorAll: () => [],
      startViewTransition(cb) {
        let resolveUpdate, resolveReady, resolveFinished;
        const entry = {
          cb,
          skipped: false,
          finish() {
            cb();
            resolveUpdate();
            resolveReady();
            resolveFinished();
          },
        };
        const t = {
          updateCallbackDone: new Promise(r => { resolveUpdate = r; }),
          ready: new Promise(r => { resolveReady = r; }),
          finished: new Promise(r => { resolveFinished = r; }),
          skipTransition() { entry.skipped = true; },
        };
        transitions.push(entry);
        return t;
      },
    };
    globalThis.matchMedia = () => ({ matches: false });
    globalThis.exact = sharedAfterCommit ? { afterCommit: sharedAfterCommit } : {};

    mockShownStacks = () => new Map([[nav, stack]]);
    const { rt } = await import('./rt-link.js');
    rt.Invocation ??= { id: 0, pending: new Set() };
    const { commit } = await import('./shared.js');
    sharedAfterCommit ??= globalThis.exact.afterCommit;

    const inflight = { n: 0 };
    const order = [];
    const startPending = rt.Invocation.pending.size;
    let released = 0;
    mockHoldRoutes = () => {
      commit(() => { order.push('blur-fade'); return true; }, [], inflight, [], true);
      return () => { released++; };
    };
    // Entrance path: blur inside holdRoutes starts a cross-fade -> outer entrance must bail out cleanly.
    commit(() => { stack = [routeA, routeB]; order.push('push'); return true; }, [], inflight, [], false);
    expect(transitions.length).toBe(1);
    expect(released).toBe(1);
    expect(inflight.n).toBe(1);
    expect(style.textContent).toBe('');
    const vt1 = globalThis.exact.viewTransition();
    transitions[0].finish();
    await vt1;
    expect(order).toEqual(['push', 'blur-fade']);
    expect(inflight.n).toBe(0);
    expect(rt.Invocation.pending.size).toBe(startPending);

    // Shared-element path: blur inside holdRoutes during callback must not clobber the newer fade's stylesheet.
    order.length = 0;
    transitions.length = 0;
    released = 0;
    stack = [routeA];
    commit(() => { stack = [routeA, routeB]; order.push('shared-push'); return true; }, [region], inflight, [], false);
    expect(transitions.length).toBe(1);
    const vt2 = globalThis.exact.viewTransition();
    transitions[0].finish();
    expect(transitions.length).toBe(2);
    expect(released).toBe(1);
    expect(style.textContent).toBe('');
    transitions[1].finish();
    await vt2;
    expect(order).toEqual(['shared-push', 'blur-fade']);
    expect(inflight.n).toBe(0);
    expect(rt.Invocation.pending.size).toBe(startPending);

    // Promotion handoff -> route release synchronously starting a reentrant fade must join
    // that fade's queue rather than overwriting `pending` and stranding tails/inflight.
    order.length = 0;
    transitions.length = 0;
    released = 0;
    stack = [routeA];
    let reenterOnRelease = false;
    mockHoldRoutes = () => () => {
      released++;
      if (reenterOnRelease) {
        reenterOnRelease = false;
        commit(() => { order.push('release-fade'); return true; }, [], inflight, [], true);
      }
    };
    commit(() => { stack = [routeA, routeB]; order.push('entrance-push'); return true; }, [], inflight, [], false);
    expect(transitions.length).toBe(1);
    reenterOnRelease = true;
    const vtPromoReenter = globalThis.exact.viewTransition();
    commit(() => { order.push('promoting-fade'); return true; }, [], inflight, [], true);
    expect(transitions.length).toBe(2);
    expect(released).toBe(1);
    expect(inflight.n).toBe(1);
    transitions[1].finish();
    await vtPromoReenter;
    expect(order).toEqual(['entrance-push', 'promoting-fade', 'release-fade']);
    expect(inflight.n).toBe(0);
    expect(rt.Invocation.pending.size).toBe(startPending);

    // Promotion handoff -> route release committing an ordinary cut (fade=false) must NOT
    // flush DOM writes before the promoting cross-fade; it must queue behind the promoting fade.
    order.length = 0;
    transitions.length = 0;
    released = 0;
    stack = [routeA];
    let cutOnRelease = false;
    mockHoldRoutes = () => () => {
      released++;
      if (cutOnRelease) {
        cutOnRelease = false;
        commit(() => { order.push('release-cut'); return true; }, [], inflight, [], false);
      }
    };
    commit(() => { stack = [routeA, routeB]; order.push('entrance-before-cut'); return true; }, [], inflight, [], false);
    expect(transitions.length).toBe(1);
    cutOnRelease = true;
    const vtPromoCut = globalThis.exact.viewTransition();
    commit(() => { order.push('promoting-fade-cut'); return true; }, [], inflight, [], true);
    expect(transitions.length).toBe(2);
    expect(order).toEqual(['entrance-before-cut']);
    transitions[1].finish();
    await vtPromoCut;
    expect(order).toEqual(['entrance-before-cut', 'promoting-fade-cut', 'release-cut']);
    expect(inflight.n).toBe(0);
    expect(rt.Invocation.pending.size).toBe(startPending);

    // Reentrant tab cut inside holdRoutes (no transition started, old route stays connected
    // in another tab): entrance and shared transitions must revalidate `stillTop` and bail out,
    // including when an outer tab hides a nested navigation root (`hidden = true`).
    order.length = 0;
    transitions.length = 0;
    released = 0;
    const otherTabNav = {};
    const routeOtherTab = { isConnected: true, style: { viewTransitionName: '', getPropertyValue: () => '' }, getAttribute: () => null };
    let activeTab = 'a';
    mockShownStacks = () => (activeTab === 'a' ? new Map([[nav, stack]]) : new Map([[otherTabNav, [routeOtherTab]]]));
    mockHoldRoutes = () => {
      activeTab = 'b';
      return () => { released++; };
    };
    stack = [routeA];
    commit(() => { stack = [routeA, routeB]; order.push('cut-entrance'); return true; }, [], inflight, [], false);
    expect(transitions.length).toBe(0);
    expect(released).toBe(1);
    expect(inflight.n).toBe(0);

    // Entrance whose queued tail switches tabs during callback must not leave routeB named or held.
    order.length = 0;
    transitions.length = 0;
    released = 0;
    activeTab = 'a';
    stack = [routeA];
    mockHoldRoutes = () => () => { released++; };
    commit(() => { stack = [routeA, routeB]; order.push('entrance-tail-base'); return true; }, [], inflight, [], false);
    commit(() => { activeTab = 'b'; order.push('tail-tab-cut'); return true; }, [], inflight, [], false);
    const vtTailCut = globalThis.exact.viewTransition();
    transitions[0].finish();
    await vtTailCut;
    expect(released).toBe(1);
    expect(routeB.style.viewTransitionName).toBe('');
    expect(transitions[0].skipped).toBe(true);
    expect(inflight.n).toBe(0);

    // Shared-element tab cut during holdRoutes must not remove ghost or scroll arriver.
    activeTab = 'a';
    stack = [routeA];
    released = 0;
    let ghostRemoved = 0, arriverScrolled = 0;
    const ghostEl = {
      nodeType: 1, isConnected: true, style: { viewTransitionName: '', getPropertyValue: k => (k === '--exact-layout-transition' ? '100ms ease' : '') },
      matches: () => true, getAttribute: () => 'card', querySelectorAll: () => [],
      closest: sel => (sel === '[data-exiting]' ? ghostEl : null), remove() { ghostRemoved++; },
    };
    const arriverEl = {
      style: { viewTransitionName: '', getPropertyValue: k => (k === '--exact-layout-transition' ? '100ms ease' : '') },
      scrollIntoView() { arriverScrolled++; },
    };
    const prevQSA = globalThis.document.querySelectorAll;
    globalThis.document.querySelectorAll = sel => (sel.includes('card') ? [arriverEl] : []);
    startAnchor.nextSibling = ghostEl;
    ghostEl.nextSibling = endAnchor;
    mockHoldRoutes = () => { activeTab = 'b'; return () => { released++; }; };
    transitions.length = 0;
    commit(() => { stack = [routeA, routeB]; order.push('cut-shared'); return true; }, [region], inflight, [], false);
    expect(transitions.length).toBe(1);
    const vtCut = globalThis.exact.viewTransition();
    transitions[0].finish();
    await vtCut;
    globalThis.document.querySelectorAll = prevQSA;
    expect(released).toBe(1);
    expect(transitions[0].skipped).toBe(true);
    expect(routeB.style.viewTransitionName).toBe('');
    expect(ghostRemoved).toBe(0);
    expect(arriverScrolled).toBe(0);
    expect(inflight.n).toBe(0);
  } finally {
    mockShownStacks = () => new Map();
    mockHoldRoutes = () => () => {};
    if (prev.CSS === undefined) delete globalThis.CSS; else globalThis.CSS = prev.CSS;
    if (prev.document === undefined) delete globalThis.document; else globalThis.document = prev.document;
    if (prev.matchMedia === undefined) delete globalThis.matchMedia; else globalThis.matchMedia = prev.matchMedia;
    if (prev.exact === undefined) delete globalThis.exact; else globalThis.exact = prev.exact;
  }
});

test('non-pairing commits leave a running shared-element flight alive while genuine pairs interrupt it (#2182)', async () => {
  const prev = {
    document: globalThis.document,
    matchMedia: globalThis.matchMedia,
    exact: globalThis.exact,
    CSS: globalThis.CSS,
  };
  const { rt } = await import('./rt-link.js');
  const prevWaiting = rt.waitingShared;
  const prevLists = rt.listsShared;
  try {
    globalThis.CSS = { escape: s => s };
    const style = { textContent: '' };
    const transitions = [];
    const makeEl = (name, extra = {}) => ({
      nodeType: 1,
      isConnected: true,
      style: {
        viewTransitionName: '',
        getPropertyValue: k => (k === '--exact-layout-transition' ? '1000ms linear' : extra.css?.[k] ?? ''),
      },
      matches: sel => sel === '[data-shared-element]' && name != null,
      getAttribute: k => (k === 'data-shared-element' ? name : extra.attrs?.[k] ?? null),
      querySelectorAll: () => extra.children ?? [],
      closest: () => null,
      contains: () => false,
      scrollIntoView() {},
    });
    const wrapRange = (...els) => {
      const parent = {};
      const a = { parentNode: parent, nextSibling: null };
      const b = { parentNode: parent, nextSibling: null };
      let prevNode = a;
      for (const el of els) {
        el.parentNode = parent;
        prevNode.nextSibling = el;
        prevNode = el;
      }
      prevNode.nextSibling = b;
      return [a, b];
    };

    const titleA = makeEl('title');
    const titleB = makeEl('title');
    const [a0, b0] = wrapRange(titleA);
    let arrivers = [];
    globalThis.document = {
      head: { appendChild: el => el },
      createElement: () => style,
      getElementById: () => null,
      querySelectorAll: sel => (sel === '[data-shared-element]' ? [] : arrivers),
      startViewTransition(cb) {
        let resolveUpdate, resolveReady, resolveFinished;
        const entry = {
          cb,
          skipped: false,
          finishUpdate() { cb(); resolveUpdate(); resolveReady(); },
          finishAll() { resolveFinished(); },
        };
        const t = {
          updateCallbackDone: new Promise(r => { resolveUpdate = r; }),
          ready: new Promise(r => { resolveReady = r; }),
          finished: new Promise(r => { resolveFinished = r; }),
          skipTransition() { entry.skipped = true; resolveFinished(); },
        };
        transitions.push(entry);
        return t;
      },
    };
    globalThis.matchMedia = () => ({ matches: false });
    globalThis.exact = sharedAfterCommit ? { afterCommit: sharedAfterCommit } : {};
    rt.Invocation ??= { id: 0, pending: new Set() };
    const { commit } = await import('./shared.js');
    sharedAfterCommit ??= globalThis.exact.afterCommit;

    const inflight = { n: 0 };
    // 1. Start a real paired flight (`running = transitions[0]`, update done, still animating).
    const initialRegion = { gone: false, s: 2, $r: () => ({ ranges: [[a0, b0, false]], scopes: [], arrives: ['title'] }) };
    arrivers = [titleB];
    commit(() => { titleA.isConnected = false; return true; }, [initialRegion], inflight, [], false);
    expect(transitions.length).toBe(1);
    transitions[0].finishUpdate();
    await Promise.resolve();
    expect(transitions[0].skipped).toBe(false);

    // 2. Stale CHECK effect whose upstream memo is CLEAN: plain path, running flight untouched.
    let tailCalls = 0;
    const cleanMemo = { fn: () => 1, s: 0 };
    const staleRegion = { gone: false, s: 1, src: [cleanMemo], $r: () => { throw new Error('must not inspect non-due effect'); } };
    commit(() => { tailCalls++; return true; }, [staleRegion], inflight, [], false);
    expect(tailCalls).toBe(1);
    expect(transitions.length).toBe(1);
    expect(transitions[0].skipped).toBe(false);

    // 3. Unchanged region (`want === arm` or kept `each` rows returning `{}`): plain path.
    const unchangedRegion = { gone: false, s: 2, $r: () => ({}) };
    commit(() => { tailCalls++; return true; }, [unchangedRegion], inflight, [], false);
    expect(tailCalls).toBe(2);
    expect(transitions.length).toBe(1);
    expect(transitions[0].skipped).toBe(false);

    // 4. Leaving `sharedElement` with no arriving region (`arrives: 0`): plain path.
    const solo = makeEl('solo');
    const [sa, sb] = wrapRange(solo);
    const deleteOnly = { gone: false, s: 2, $r: () => ({ ranges: [[sa, sb, false]], scopes: [], arrives: 0 }) };
    commit(() => { tailCalls++; return true; }, [deleteOnly], inflight, [], false);
    expect(tailCalls).toBe(3);
    expect(transitions.length).toBe(1);
    expect(transitions[0].skipped).toBe(false);

    // 5. Leaving `sharedElement="skeleton"` while a mounting arm can only produce `["loaded"]`: plain path.
    const skel = makeEl('skeleton');
    const [ka, kb] = wrapRange(skel);
    const disjoint = { gone: false, s: 2, $r: () => ({ ranges: [[ka, kb, false]], scopes: [], arrives: ['loaded'] }) };
    commit(() => { tailCalls++; return true; }, [disjoint], inflight, [], false);
    expect(tailCalls).toBe(4);
    expect(transitions.length).toBe(1);
    expect(transitions[0].skipped).toBe(false);

    // 6. Duplicate leaving names only (two `"dup"` nodes): cannot pair -> plain path.
    const dup1 = makeEl('dup'), dup2 = makeEl('dup');
    const [da, db] = wrapRange(dup1, dup2);
    const dupOnly = { gone: false, s: 2, $r: () => ({ ranges: [[da, db, false]], scopes: [], arrives: ['dup'] }) };
    commit(() => { tailCalls++; return true; }, [dupOnly], inflight, [], false);
    expect(tailCalls).toBe(5);
    expect(transitions.length).toBe(1);
    expect(transitions[0].skipped).toBe(false);

    // 7. Route exit checks: kept top route, sole root route, modal route, and whole-stack swap all take plain path.
    const nav = {};
    const routeRoot = makeEl(null, { css: { '--exact-view-transition-old': 'leave 200ms' } });
    const routeModal = makeEl(null, { attrs: { navigationPresentation: 'modal' }, css: { '--exact-view-transition-old': 'leave 200ms' } });
    const routeLeaf = makeEl(null, { css: { '--exact-view-transition-old': 'leave 200ms' } });
    const [ra, rb] = wrapRange(routeRoot, routeLeaf);
    const [ma, mb] = wrapRange(routeModal);
    globalThis.document.getElementById = id => (id === 'exact-root' ? {} : null);
    mockShownStacks = () => new Map([[nav, [routeRoot]]]);
    commit(() => { tailCalls++; return true; }, [{ gone: false, s: 2, $r: () => ({ ranges: [[ra, rb, false]], scopes: [], arrives: 0 }) }], inflight, [], false);
    mockShownStacks = () => new Map([[nav, [routeRoot, routeModal]]]);
    commit(() => { tailCalls++; return true; }, [{ gone: false, s: 2, $r: () => ({ ranges: [[ma, mb, false]], scopes: [], arrives: 0 }) }], inflight, [], false);
    mockShownStacks = () => new Map([[nav, [routeRoot, routeLeaf]]]);
    // Both root and leaf leave together -> whole-stack swap, not a pop.
    commit(() => { tailCalls++; return true; }, [{ gone: false, s: 2, $r: () => ({ ranges: [[ra, rb, false]], scopes: [], arrives: 0 }) }], inflight, [], false);
    mockShownStacks = () => new Map();
    globalThis.document.getElementById = () => null;
    expect(tailCalls).toBe(8);
    expect(transitions.length).toBe(1);
    expect(transitions[0].skipped).toBe(false);

    // 8. A trapping region takes the plain path so flush poisons cleanly without cutting `running`.
    const trapped = { gone: false, s: 2, $r: () => ({ trapped: true }) };
    commit(() => { tailCalls++; return true; }, [trapped], inflight, [], false);
    expect(tailCalls).toBe(9);
    expect(transitions.length).toBe(1);
    expect(transitions[0].skipped).toBe(false);

    // 9. Outer kept `each` updating a kept row queues a deeper region that pairs `"card"`: DOES interrupt `running`.
    const cardA = makeEl('card'), cardB = makeEl('card');
    const [ca, cb] = wrapRange(cardA);
    const outerScope = { up: null };
    const queue = [];
    const innerLeaving = { gone: false, s: 2, up: outerScope, $r: () => ({ ranges: [[ca, cb, false]], scopes: [], arrives: 0 }) };
    const innerArriving = { gone: false, s: 2, up: outerScope, $r: () => ({ ranges: [], scopes: [], arrives: ['card'] }) };
    const outerKept = { gone: false, s: 2, up: null, $r: () => { queue.push(innerLeaving, innerArriving); return {}; } };
    queue.push(outerKept);
    arrivers = [cardB];
    commit(() => { cardA.isConnected = false; return true; }, queue, inflight, [], false);
    expect(transitions.length).toBe(2);
    expect(transitions[0].skipped).toBe(true);
    transitions[1].finishUpdate();
    await Promise.resolve();
    expect(transitions[1].skipped).toBe(false);

    // 10. Targeted `scrollIntoView` into a virtualized list matches only its target id;
    //     unrelated `scrollIntoView("heading")` leaves the running flight alive.
    const photoA = makeEl('photo'), photoB = makeEl('photo');
    const [pa, pb] = wrapRange(photoA);
    rt.listsShared = scrollIds => (scrollIds?.includes('grid') ? [['photo']] : []);
    arrivers = [photoB];
    commit(() => { tailCalls++; return true; }, [
      { gone: false, s: 2, $r: () => ({ ranges: [[pa, pb, false, false]], scopes: [], arrives: 0 }) },
    ], inflight, [], false, ['heading']);
    expect(transitions.length).toBe(2);
    expect(transitions[1].skipped).toBe(false);

    commit(() => { photoA.isConnected = false; return true; }, [
      { gone: false, s: 2, $r: () => ({ ranges: [[pa, pb, false, false]], scopes: [], arrives: 0 }) },
    ], inflight, [], false, ['grid']);
    expect(transitions.length).toBe(3);
    expect(transitions[1].skipped).toBe(true);
    transitions[2].finishUpdate();
    transitions[2].finishAll();
    await globalThis.exact.viewTransition();

    // 11. Lazy SSR `each` (`lazy: true` with an unadopted `!r.s` row) must not publish kept-row writes before `adoptAll()`,
    //     while a fully adopted list (all rows have `r.s`) is unaffected by another list's `lazy: true`.
    let wroteDuringLazy = false;
    const prevWriteItem = rt.writeItem;
    const prevUntracked = rt.untracked;
    const prevCatchUp = rt.catchUp;
    rt.writeItem = () => { wroteDuringLazy = true; };
    rt.untracked = f => f();
    rt.catchUp = f => f();
    const lazyCard = makeEl('card');
    const [la, lb] = wrapRange(lazyCard);
    const adoptedRow = { k: 'string:x', s: {}, item: { n: { v: 'x' } }, index: { n: { v: 0 } }, start: lazyCard, end: lazyCard };
    const fullyAdoptedEach = {
      gone: false, s: 2,
      $r: () => ({ a: la, b: lb, rows: new Map([['string:x', adoptedRow]]), order: [adoptedRow], pure: 0, list: () => ['x'], key: () => 'x', prepared: null, sh: ['card'], lazy: true }),
    };
    commit(() => { tailCalls++; return true; }, [fullyAdoptedEach], inflight, [], false);
    expect(transitions.length).toBe(3);

    const unadoptedRow = { k: 'string:x', item: { n: { v: 'x' } }, index: { n: { v: 0 } }, start: lazyCard, end: lazyCard };
    const lazyEach = {
      gone: false, s: 2,
      $r: () => ({ a: la, b: lb, rows: new Map([['string:x', unadoptedRow]]), order: [unadoptedRow], pure: 0, list: () => ['x'], key: () => 'x', prepared: null, sh: ['card'], lazy: true }),
    };
    arrivers = [makeEl('card')];
    commit(() => { lazyCard.isConnected = false; return true; }, [lazyEach], inflight, [], false);
    expect(wroteDuringLazy).toBe(false);
    expect(transitions.length).toBe(4);
    transitions[3].finishUpdate();
    transitions[3].finishAll();
    await globalThis.exact.viewTransition();
    rt.writeItem = prevWriteItem;
    rt.untracked = prevUntracked;
    rt.catchUp = prevCatchUp;

    // 12. Second commit before pending transition flushes promotes the unrun transition to capture both leavers.
    const a1 = makeEl('pair-a'), a2 = makeEl('pair-a'), b1 = makeEl('pair-b'), b2 = makeEl('pair-b');
    const [pa1, pb1] = wrapRange(a1);
    const [pa2, pb2] = wrapRange(b1);
    const sharedQueue = [];
    const regA = { gone: false, s: 2, $r: () => ({ ranges: [[pa1, pb1, false, false]], scopes: [], arrives: ['pair-a'] }) };
    const regB = { gone: false, s: 2, $r: () => ({ ranges: [[pa2, pb2, false, false]], scopes: [], arrives: ['pair-b'] }) };
    sharedQueue.push(regA);
    const prevQSA = globalThis.document.querySelectorAll;
    globalThis.document.querySelectorAll = sel => (sel.includes('pair-a') ? [a2] : sel.includes('pair-b') ? [b2] : []);
    commit(() => { a1.isConnected = false; return true; }, sharedQueue, inflight, [], false);
    expect(transitions.length).toBe(5);
    expect(a1.style.viewTransitionName).not.toBe('');
    expect(b1.style.viewTransitionName).toBe('');
    sharedQueue.push(regB);
    commit(() => { b1.isConnected = false; return true; }, sharedQueue, inflight, [], false);
    expect(transitions.length).toBe(6);
    expect(transitions[4].skipped).toBe(true);
    expect(a1.style.viewTransitionName).not.toBe('');
    expect(b1.style.viewTransitionName).not.toBe('');
    transitions[5].finishUpdate();
    transitions[5].finishAll();
    await globalThis.exact.viewTransition();
    expect(a2.style.viewTransitionName).toBe('');
    expect(b2.style.viewTransitionName).toBe('');
    globalThis.document.querySelectorAll = prevQSA;

    // 13. Dynamic `sharedElement` prop handoff between kept rows (`["dyn", null]` -> `[null, "dyn"]`) starts a transition,
    //     while an unchanged dynamic prop (`"dyn"` -> `"dyn"`) takes the plain path.
    const keptFrom = Object.assign(makeEl('dyn'), { hasAttribute: k => k === 'data-shared-element' });
    const keptTo = Object.assign(makeEl(null), { hasAttribute: () => false });
    const unchangedProp = { gone: false, s: 2, $sharedProp: [keptFrom, () => 'dyn'] };
    commit(() => { tailCalls++; return true; }, [unchangedProp], inflight, [], false);
    expect(transitions.length).toBe(6);
    arrivers = [keptTo];
    const dynOut = { gone: false, s: 2, $sharedProp: [keptFrom, () => null] };
    const dynIn = { gone: false, s: 2, $sharedProp: [keptTo, () => 'dyn'] };
    commit(() => {
      keptFrom.getAttribute = () => null;
      keptTo.getAttribute = k => (k === 'data-shared-element' ? 'dyn' : null);
      return true;
    }, [dynOut, dynIn], inflight, [], false);
    expect(transitions.length).toBe(7);
    transitions[6].finishUpdate();
    transitions[6].finishAll();
    await globalThis.exact.viewTransition();

    // 14. Surviving persistent portal inside a leaving arm is rescued and does not suppress a valid pair as a duplicate.
    const outsideAnchor = { nodeType: 8, parentNode: {} };
    const rescuedPortal = makeEl('portal-card');
    rescuedPortal.$portal = { e: rescuedPortal, anchor: outsideAnchor };
    const departingCard = makeEl('portal-card');
    const [qa, qb] = wrapRange(rescuedPortal, departingCard);
    arrivers = [makeEl('portal-card')];
    commit(() => { departingCard.isConnected = false; return true; }, [
      { gone: false, s: 2, $r: () => ({ ranges: [[qa, qb, false, false]], scopes: [], arrives: ['portal-card'] }) },
    ], inflight, [], false);
    expect(transitions.length).toBe(8);
    expect(rescuedPortal.style.viewTransitionName).toBe('');
    expect(departingCard.style.viewTransitionName).not.toBe('');
    transitions[7].finishUpdate();
    transitions[7].finishAll();
    await globalThis.exact.viewTransition();

    // 15. Route exit via `navigationKey` shortening while routes stay mounted captures `detail`,
    //     while a top-row replace (`navigationKey` -> `itemB`, `eachAdds = true`) does not.
    const navEl = makeEl(null, { attrs: { navigationKey: 'detail' } });
    const homeR = makeEl(null, { attrs: { navigationKey: 'home' } });
    const detailR = makeEl(null, { attrs: { navigationKey: 'detail' }, css: { '--exact-view-transition-old': 'leave 200ms' } });
    const [ea, eb] = wrapRange(detailR);
    globalThis.document.getElementById = id => (id === 'exact-root' ? {} : null);
    let shownStack = [homeR, detailR];
    mockShownStacks = () => new Map([[navEl, shownStack]]);
    // Replace: detailR leaves with `eachAdds = true` and navKey switches to `itemB` -> no exit transition.
    commit(() => { tailCalls++; return true; }, [
      { gone: false, s: 2, $r: () => ({ ranges: [[ea, eb, false, true]], scopes: [], arrives: 0 }) },
      { gone: false, s: 2, $tabAttr: [navEl, 'navigationKey', () => 'itemB'] },
    ], inflight, [], false);
    expect(transitions.length).toBe(8);
    // Stays mounted + navKey shortens from `detail` to `home` -> exit transition captures `detailR`.
    commit(() => { shownStack = [homeR]; return true; }, [
      { gone: false, s: 2, $tabAttr: [navEl, 'navigationKey', () => 'home'] },
    ], inflight, [], false);
    expect(transitions.length).toBe(9);
    expect(detailR.style.viewTransitionName).not.toBe('');
    transitions[8].finishUpdate();
    transitions[8].finishAll();
    await globalThis.exact.viewTransition();
    mockShownStacks = () => new Map();
    globalThis.document.getElementById = () => null;

    // 16. Matching literal name with no layout curve on either end (`["badge", 0]`) takes the plain path.
    const uncurvedBadge = makeEl('badge', { css: {} });
    uncurvedBadge.style.getPropertyValue = () => '';
    const [ua, ub] = wrapRange(uncurvedBadge);
    commit(() => { tailCalls++; return true; }, [
      { gone: false, s: 2, $r: () => ({ ranges: [[ua, ub, false, false]], scopes: [], arrives: ['badge', 0] }) },
    ], inflight, [], false);
    expect(transitions.length).toBe(9);

    // 17. Swapping two connected dynamic names (`[a, b] -> [b, a]`) keeps BOTH destination names set.
    const swapA = makeEl('swap-a'), swapB = makeEl('swap-b');
    const prevSwapQSA = globalThis.document.querySelectorAll;
    let swapped = false;
    globalThis.document.querySelectorAll = sel => {
      if (sel === '[data-shared-element]') return [swapA, swapB];
      if (sel.includes('swap-a')) return swapped ? [swapB] : [swapA];
      if (sel.includes('swap-b')) return swapped ? [swapA] : [swapB];
      return [];
    };
    commit(() => {
      swapped = true;
      swapA.getAttribute = k => (k === 'data-shared-element' ? 'swap-b' : null);
      swapB.getAttribute = k => (k === 'data-shared-element' ? 'swap-a' : null);
      return true;
    }, [
      { gone: false, s: 2, $sharedProp: [swapA, () => 'swap-b'] },
      { gone: false, s: 2, $sharedProp: [swapB, () => 'swap-a'] },
    ], inflight, [], false);
    expect(transitions.length).toBe(10);
    const oldNameA = swapA.style.viewTransitionName;
    const oldNameB = swapB.style.viewTransitionName;
    expect(oldNameA).not.toBe('');
    expect(oldNameB).not.toBe('');
    transitions[9].finishUpdate();
    expect(swapB.style.viewTransitionName).toBe(oldNameA);
    expect(swapA.style.viewTransitionName).toBe(oldNameB);
    transitions[9].finishAll();
    await globalThis.exact.viewTransition();
    globalThis.document.querySelectorAll = prevSwapQSA;

    // 18. Nested portal declaration inside a leaving arm removes its mover via `Link.portalMovers`.
    const prevPortalMovers = rt.portalMovers;
    const nestedBox = makeEl(null);
    const nestedAnchor = { nodeType: 8 };
    nestedBox.contains = node => node === nestedAnchor;
    const nestedMover = makeEl('nested-portal');
    rt.portalMovers = () => new Set([{ e: nestedMover, anchor: nestedAnchor }]);
    const [na, nb] = wrapRange(nestedBox);
    arrivers = [makeEl('nested-portal')];
    commit(() => { nestedMover.isConnected = false; return true; }, [
      { gone: false, s: 2, $r: () => ({ ranges: [[na, nb, false, false]], scopes: [], arrives: ['nested-portal'] }) },
    ], inflight, [], false);
    expect(transitions.length).toBe(11);
    expect(nestedMover.style.viewTransitionName).not.toBe('');
    transitions[10].finishUpdate();
    transitions[10].finishAll();
    await globalThis.exact.viewTransition();
    rt.portalMovers = prevPortalMovers;

    // 19. Reentrant cross-fade during shared promotion preserves FIFO order (`A, B, C` and `hook A, hook B, hook C`).
    const fifoOrder = [];
    const fifoA = makeEl('fifo-a'), fifoB = makeEl('fifo-b');
    const [fa1, fb1] = wrapRange(fifoA);
    const [fa2, fb2] = wrapRange(fifoB);
    const fifoQ = [{ gone: false, s: 2, $r: () => ({ ranges: [[fa1, fb1, false, false]], scopes: [], arrives: ['fifo-a'] }) }];
    const origSVT = globalThis.document.startViewTransition;
    let fireFadeOnSkip = false;
    globalThis.document.startViewTransition = cb => {
      const t = origSVT(cb);
      const origSkip = t.skipTransition.bind(t);
      t.skipTransition = () => {
        origSkip();
        if (fireFadeOnSkip) {
          fireFadeOnSkip = false;
          commit(() => { fifoOrder.push('C'); return true; }, [], inflight, [], true);
          globalThis.exact.afterCommit(() => fifoOrder.push('hook C'));
        }
      };
      return t;
    };
    commit(() => { fifoOrder.push('A'); return true; }, fifoQ, inflight, [], false);
    globalThis.exact.afterCommit(() => fifoOrder.push('hook A'));
    fifoQ.push({ gone: false, s: 2, $r: () => ({ ranges: [[fa2, fb2, false, false]], scopes: [], arrives: ['fifo-b'] }) });
    fireFadeOnSkip = true;
    commit(() => { fifoOrder.push('B'); return true; }, fifoQ, inflight, [], false);
    globalThis.exact.afterCommit(() => fifoOrder.push('hook B'));
    globalThis.document.startViewTransition = origSVT;
    transitions.at(-1).finishUpdate();
    transitions.at(-1).finishAll();
    await globalThis.exact.viewTransition();
    expect(fifoOrder).toEqual(['A', 'B', 'C', 'hook A', 'hook C', 'hook B']);
    expect(inflight.n).toBe(0);
  } finally {
    mockShownStacks = () => new Map();
    rt.waitingShared = prevWaiting;
    rt.listsShared = prevLists;
    if (prev.CSS === undefined) delete globalThis.CSS; else globalThis.CSS = prev.CSS;
    if (prev.document === undefined) delete globalThis.document; else globalThis.document = prev.document;
    if (prev.matchMedia === undefined) delete globalThis.matchMedia; else globalThis.matchMedia = prev.matchMedia;
    if (prev.exact === undefined) delete globalThis.exact; else globalThis.exact = prev.exact;
  }
});
