// Regression tests for #2284: minimal DOM moves in virtualized list reconciliation and stable spacer roles.
import { beforeAll, afterAll, test as bunTest, expect } from 'bun:test';
import { existsSync, readFileSync } from 'node:fs';
import { Script } from 'node:vm';
import { cdpBrowser, chromium, DESKTOP_INPUT } from '../../scripts/agent-launch.mjs';
import { glueDeclarations } from '../web/tests/glue-fixture.mjs';
import { need } from '../../scripts/coverage.mjs';

const listSource = readFileSync(new URL('./list.js', import.meta.url), 'utf8');
const reconcileChildren = new Script(`${glueDeclarations(listSource, ['reconcileChildren'])}\nreconcileChildren`).runInNewContext({});

// Minimal doubly-linked fake DOM matching the subset `reconcileChildren` uses.
function makeFakeParent() {
  const children = [];
  let inserts = 0, removes = 0;
  const moved = new Set(), removed = new Set();
  const relink = () => {
    for (let i = 0; i < children.length; i++) {
      children[i].parentNode = el;
      children[i].nextSibling = children[i + 1] ?? null;
    }
  };
  const el = {
    get firstChild() { return children[0] ?? null; },
    get children() { return children; },
    get stats() { return { inserts, removes, moved, removed }; },
    insertBefore(node, ref) {
      inserts++;
      moved.add(node);
      const old = children.indexOf(node);
      if (old >= 0) children.splice(old, 1);
      const at = ref ? children.indexOf(ref) : children.length;
      if (ref && at < 0) throw new Error('reference node not in parent');
      children.splice(at, 0, node);
      relink();
      return node;
    },
    append(...nodes) { for (const n of nodes) this.insertBefore(n, null); },
    resetStats() { inserts = 0; removes = 0; moved.clear(); removed.clear(); },
  };
  const makeNode = (id, exiting = false) => {
    const node = {
      id,
      parentNode: null,
      nextSibling: null,
      hasAttribute: name => name === 'data-exiting' && exiting,
      remove() {
        removes++;
        removed.add(node);
        const at = children.indexOf(node);
        if (at >= 0) children.splice(at, 1);
        node.parentNode = null;
        node.nextSibling = null;
        relink();
      },
    };
    return node;
  };
  return { el, makeNode };
}

function lisLength(seq) {
  const tails = [];
  for (const x of seq) {
    let lo = 0, hi = tails.length;
    while (lo < hi) { const mid = (lo + hi) >> 1; if (tails[mid] < x) lo = mid + 1; else hi = mid; }
    tails[lo] = x;
  }
  return tails.length;
}

bunTest('reconcileChildren matches desired order with minimal moves across 6,000 randomized cases', () => {
  let seed = 0x51a7_2284;
  const rand = n => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed % n; };
  for (let trial = 0; trial < 6000; trial++) {
    const { el, makeNode } = makeFakeParent();
    const useFixed = rand(3) === 0;
    const fixedA = useFixed ? makeNode('fixedA') : null;
    const fixedB = useFixed ? makeNode('fixedB') : null;
    const pool = Array.from({ length: 14 }, (_, i) => makeNode(`n${i}`));
    const exiting = Array.from({ length: rand(4) }, (_, i) => makeNode(`ex${i}`, true));
    // Build random initial children in [start, limit): mix of pool subset and exiting nodes.
    const initial = [];
    for (const node of pool) if (rand(2)) initial.push(node);
    for (const node of exiting) initial.push(node);
    for (let i = initial.length - 1; i > 0; i--) { const j = rand(i + 1); [initial[i], initial[j]] = [initial[j], initial[i]]; }
    if (fixedA) el.append(fixedA);
    el.append(...initial);
    if (fixedB) el.append(fixedB);
    el.resetStats();

    // Build random target `kids` from pool (some existing, some new, possibly reordered).
    const kids = [];
    for (const node of pool) if (rand(2)) kids.push(node);
    for (let i = kids.length - 1; i > 0; i--) { const j = rand(i + 1); [kids[i], kids[j]] = [kids[j], kids[i]]; }

    const initialLive = initial.filter(n => !n.hasAttribute('data-exiting'));
    const initialPos = new Map(initialLive.map((n, i) => [n, i]));
    const survivingSeq = kids.filter(n => initialPos.has(n)).map(n => initialPos.get(n));
    const maxKept = lisLength(survivingSeq);

    const start = fixedA ? fixedA.nextSibling : el.firstChild;
    reconcileChildren(el, kids, start, fixedB);

    // Boundaries stay intact.
    if (fixedA) expect(el.children[0]).toBe(fixedA);
    if (fixedB) expect(el.children[el.children.length - 1]).toBe(fixedB);
    const inner = el.children.slice(fixedA ? 1 : 0, fixedB ? -1 : undefined);
    // Non-exiting children exactly match `kids`.
    expect(inner.filter(n => !n.hasAttribute('data-exiting'))).toEqual(kids);
    // Exiting nodes are never moved or removed, and keep their relative order.
    expect(inner.filter(n => n.hasAttribute('data-exiting'))).toEqual(initial.filter(n => n.hasAttribute('data-exiting')));
    for (const ex of exiting) {
      expect(el.stats.moved.has(ex)).toBe(false);
      expect(el.stats.removed.has(ex)).toBe(false);
    }
    // At most `kids.length - maxKept` insertions: the entire LIS stays stationary.
    expect(el.stats.inserts).toBeLessThanOrEqual(kids.length - maxKept);
  }
});

const { unavailable } = chromium();
const test = need('chrome', unavailable, { test: bunTest });
let server, cdp, evaluate, call;
const suite = unavailable ? null : await cdpBrowser({ args: [DESKTOP_INPUT] });

beforeAll(async () => {
  if (unavailable) return;
  server = Bun.serve({ port: 0, hostname: '127.0.0.1', fetch(req) {
    const path = new URL(req.url).pathname;
    if (path === '/names.js') return new Response('export const sourceTypes = {};', { headers: { 'content-type': 'text/javascript' } });
    const file = path.startsWith('/web/') ? `..${path}` : existsSync(new URL(`.${path}`, import.meta.url)) ? `.${path}` : `../web${path}`;
    return new Response(path.endsWith('.js') ? readFileSync(new URL(file, import.meta.url)) : '<!doctype html><body><main id="exact-root"></main>', {
      headers: { 'content-type': path.endsWith('.js') ? 'text/javascript' : 'text/html' },
    });
  }});
  ({ cdp } = suite);
  const { sessionId } = await suite.page();
  call = (method, params) => cdp.send(method, params, sessionId);
  evaluate = async expression => {
    const result = await call('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    return result.result.value;
  };
  await call('Page.navigate', { url: `http://127.0.0.1:${server.port}` });
  await evaluate(`Promise.all([import('/rt.js'), import('/list.js')]).then(([rt, list]) => { globalThis.rt = rt; globalThis.list = list; rt.clock.agent = true; })`);
}, 60_000);

afterAll(async () => {
  await suite?.close();
  server?.stop(true);
}, 60_000);

test('virtualized list keeps surviving rows stationary on prepend and when leading spacer drops', async () => {
  const result = await evaluate(`(async () => {
    const port = document.createElement('div');
    port.style.cssText = 'width:360px;height:400px;overflow:auto;display:flex;flex-direction:column';
    document.getElementById('exact-root').append(port);
    const items = rt.sig(Array.from({ length: 80 }, (_, i) => ({ id: 'm' + (i + 20), h: 50 })));
    const own = rt.scope(() => {
      list.vl(port, () => items(), item => item().id, (wrapper, item) => {
        const row = rt.h(wrapper, 'div', 0, { 'data-row': item().id }, item().id);
        row.style.height = item().h + 'px';
      }, { est: 50, pw: [], ph: [], atEnd: true });
    });
    rt.settled(); await exact.lists.pending(); await exact.lists.settle();

    // Scroll near the top (past row 10) so both leading and trailing spacers exist.
    port.scrollTop = 550;
    await exact.lists.settle();
    const beforeLead = port.$list.leadSpacer?.el ?? null;
    const beforeTrail = port.$list.trailSpacer?.el ?? null;
    const beforeMounted = new Set(port.$list.mounted.map(m => m.wrapper));

    // Record every node that gets removed and then re-added (or any surviving mounted wrapper touched at all).
    const churned = [], removed = new Set();
    const mo = new MutationObserver(records => {
      for (const r of records) {
        for (const n of r.removedNodes) removed.add(n);
        for (const n of r.addedNodes) {
          if (removed.has(n)) churned.push(n.getAttribute?.('data-exact-list-spacer') != null ? 'spacer' : n.firstElementChild?.dataset?.row ?? 'other');
        }
      }
    });
    mo.observe(port, { childList: true });

    // 1. Prepend 5 older rows while current rows stay in the window (bottom anchor holds them visible).
    const older = Array.from({ length: 5 }, (_, i) => ({ id: 'm' + (i + 15), h: 50 }));
    rt.act(() => rt.W(items, [...older, ...items()]))();
    rt.settled(); await exact.lists.settle();
    const afterPrependMounted = new Set(port.$list.mounted.map(m => m.wrapper));
    const survivorsAcrossPrepend = [...beforeMounted].filter(w => afterPrependMounted.has(w));
    const touchedDuringPrepend = survivorsAcrossPrepend.filter(w => removed.has(w)).map(w => w.firstElementChild?.dataset?.row);

    // 2. Step upward across the leading-overscan boundary (550 -> 300) so the leading spacer drops while >10 rows survive.
    port.scrollTop = 550;
    await exact.lists.settle();
    removed.clear();
    const preTopMounted = new Set(port.$list.mounted.map(m => m.wrapper));
    const preTopLead = port.$list.leadSpacer?.el ?? null;
    port.scrollTop = 300;
    await exact.lists.settle();
    const afterTopMounted = new Set(port.$list.mounted.map(m => m.wrapper));
    const survivorsAcrossTop = [...preTopMounted].filter(w => afterTopMounted.has(w));
    const touchedDuringTop = survivorsAcrossTop.filter(w => removed.has(w)).map(w => w.firstElementChild?.dataset?.row);
    const touchedSurvivors = [...touchedDuringPrepend, ...touchedDuringTop];
    const afterLead = port.$list.leadSpacer?.el ?? null;
    const afterTrail = port.$list.trailSpacer?.el ?? null;
    mo.disconnect();
    rt.end(own); port.remove(); rt.settled();
    return {
      hadBoth: !!(beforeLead && beforeTrail),
      hadLeadBeforeTop: !!preTopLead,
      leadDroppedAtTop: afterLead === null,
      trailKept: beforeTrail === afterTrail,
      prependSurvivors: survivorsAcrossPrepend.length,
      topSurvivors: survivorsAcrossTop.length,
      churned,
      touchedSurvivors,
    };
  })()`);
  expect(result.hadBoth).toBe(true);
  expect(result.hadLeadBeforeTop).toBe(true);
  expect(result.leadDroppedAtTop).toBe(true);
  expect(result.trailKept).toBe(true);
  expect(result.prependSurvivors).toBeGreaterThan(10);
  expect(result.topSurvivors).toBeGreaterThan(10);
  expect(result.churned).toEqual([]);
  expect(result.touchedSurvivors).toEqual([]);
});

test('SizeIndex recalls positive measured heights for keys that leave and return', async () => {
  const result = await evaluate(`(async () => {
    const port = document.createElement('div');
    port.style.cssText = 'height:120px;width:240px;overflow:auto';
    document.getElementById('exact-root').append(port);
    const items = rt.sig(['k0', 'k1']);
    const own = rt.scope(() => list.vl(port, items, i => i(), (w, i) => {
      const row = document.createElement('div'); row.style.height = '40px'; row.textContent = i(); w.append(row);
    }, { est: 32, pw: [], ph: [120] }));
    rt.settled(); await exact.lists.settle();
    const ix = new port.$list.index.constructor(40, 8);
    ix.replace(['k0', 'k1', 'k2', 'k3']);
    ix.setMeasured('k0', ix.token('k0'), 108); // body 100 + gap 8
    ix.setMeasured('k1', ix.token('k1'), 8);   // gap-only (body 0)
    ix.setMeasured('k2', ix.token('k2'), 68);  // body 60 + gap 8
    const oldToken = ix.token('k0');
    // Slide off k0..k2, invalidateAll (as update_data does), and change gap only (8 -> 12).
    ix.replace(['k3', 'k4']);
    ix.invalidateAll();
    ix.resize(44, 12, new Set());
    ix.replace(['k0', 'k1', 'k2', 'k3']);
    const afterReturn = {
      h0: ix.h[0], h1: ix.h[1], h2: ix.h[2], h3: ix.h[3],
      measured0: ix.measured('k0'), guess0: ix.guess[0],
      staleRejected: ix.setMeasured('k0', oldToken, 999),
    };
    // Re-evict unmounted recalled k0 and return again: recalled height survives.
    ix.replace(['k3']);
    ix.replace(['k0', 'k3']);
    const afterReEvict = ix.h[0];
    // Estimate change clears recalled heights.
    ix.replace(['k3']);
    ix.resize(62, 12, new Set());
    ix.replace(['k0', 'k3']);
    const afterEstResize = ix.h[0];
    rt.end(own); port.remove(); rt.settled();
    return { afterReturn, afterReEvict, afterEstResize };
  })()`);
  expect(result.afterReturn).toEqual({
    h0: 112, h1: 44, h2: 72, h3: 44,
    measured0: false, guess0: true, staleRejected: false,
  });
  expect(result.afterReEvict).toBe(112);
  expect(result.afterEstResize).toBe(62);
});
