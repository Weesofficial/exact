import { afterAll, expect } from 'bun:test';
import { readFileSync } from 'node:fs';
import { suiteBrowser } from '../../../scripts/agent-launch.mjs';
import { engineTests } from '../../../scripts/coverage.mjs';

const engineTest = await engineTests(['chromium']);
const server = Bun.serve({ port: 0, hostname: '127.0.0.1', fetch(req) {
  const path = new URL(req.url).pathname;
  return new Response(path.endsWith('.js') ? readFileSync(new URL('..' + path, import.meta.url)) : `<!doctype html>
    <style>body { margin: 0 } #port { width:300px; height:300px; overflow:auto } .row { height:100px } #grip { height:100px }</style>
    <div id="root"><div id="port" data-view="1" data-reordergroup="g">
    <div class="row"></div><div class="row" data-view="2"><div id="grip" data-view="3">Hold to move</div></div><div style="height:1500px"></div></div></div>`,
    { headers: { 'content-type': path.endsWith('.js') ? 'text/javascript' : 'text/html' } });
} });
afterAll(() => server.stop(true));

async function fixture(page, grouped) {
  await page.goto(`http://127.0.0.1:${server.port}`);
  await page.evaluate(async grouped => {
    const { arrangeController } = await import('/motion-glue.js');
    const { groupController } = await import('/group-glue.js');
    const root = document.getElementById('root'), port = document.getElementById('port'), grip = document.getElementById('grip');
    const views = new Map([...root.querySelectorAll('[data-view]')].map(el => [+el.dataset.view, el]));
    const calls = [], samples = [], pins = new Set();
    const collections = {
      reorderMapping: () => ({ port, portTop: 0, raw: port.scrollTop, scrollTop: port.scrollTop, contentY: 150 + port.scrollTop,
        revision: 1, scrollSequence: 1, portWidth: 300, portHeight: 300, rowWidth: 300, totalExtent: 1700 }),
      reorderContact(el, id) { pins.add(id); }, retainInteraction: () => 1,
      releaseInteraction(id) { pins.delete(id); }, releaseRetainedInteraction() { pins.clear(); }, reporting: () => false,
    };
    const motion = {
      captureReorder: () => [{ key: '2', view: 2, hold: '1', value: [0, 0] }], adoptReorder() {}, raiseReorder() {},
      presentReorder(view, hold, value) { samples.push(value); }, rebaseReorder: rows => rows, releaseReorder() {}, settleReorder(view, done) { done(); },
    };
    const arrange = arrangeController({ views, collections, motion, grouped: grouped ? groupController : null,
      root, now: () => performance.now(), generation: () => 1, ready: () => true, inert: () => false,
      request(req) {
        calls.push(req.op);
        return { accepted: true, token: '1', frame: [], phase: req.op === 'reorder-cancel' ? 'cancelling' : req.op === 'reorder-terminal' ? 'settling' : 'active' };
      }, applyBatch() {} });
    if (grouped) arrange.group({ id: 3, group: 'g', keys: true });
    arrange.binding({ id: 3, list: 1, wrapper: 2, runtime: '1', handleKey: '3', listKey: '1', wrapperKey: '2', rootKey: '2', rowEpoch: '1' });
    globalThis.f = { arrange, calls, samples, pins, grip, port };
  }, grouped);
}

for (const grouped of [false, true]) engineTest.chromium(`${grouped ? 'grouped' : 'in-list'} reorder yields a quick swipe and keeps a held finger`, async () => {
  const browser = await suiteBrowser(), page = await browser.newPage({ viewport: { width: 400, height: 600 }, hasTouch: true });
  try {
    const cdp = await page.context().newCDPSession(page);
    const touch = (type, y) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' || type === 'touchCancel' ? [] : [{ x: 100, y }] });
    await fixture(page, grouped);
    await touch('touchStart', 150);
    for (const y of [140, 120, 90, 60]) await touch('touchMove', y);
    await touch('touchEnd');
    expect(await page.evaluate(() => ({ calls: f.calls, pins: f.pins.size }))).toEqual({ calls: [], pins: 0 });
    await page.waitForFunction(() => f.port.scrollTop > 0);
    expect(await page.locator('#grip').evaluate(el => getComputedStyle(el).touchAction)).toBe('auto');
    await page.evaluate(() => f.arrange.reset());

    await fixture(page, grouped);
    await touch('touchStart', 150);
    await page.waitForFunction(() => f.calls.includes('reorder-begin'));
    await touch('touchMove', 130);
    await touch('touchMove', 100);
    await touch('touchMove', 60);
    expect(await page.evaluate(() => ({ top: f.port.scrollTop, begins: f.calls.filter(op => op === 'reorder-begin').length,
      cancelled: f.calls.includes('reorder-cancel') }))).toEqual({ top: 0, begins: 1, cancelled: false });
    await touch('touchEnd');
    await page.waitForFunction(() => f.calls.includes('reorder-terminal'));
    expect(await page.evaluate(() => f.calls.filter(op => op === 'reorder-terminal').length)).toBe(1);
    await page.evaluate(() => f.arrange.reset());
  } finally { await page.close(); }
}, 60000);

engineTest.chromium('reorder grips keep selection disabled through style replacement and release it when unbound', async () => {
  const browser = await suiteBrowser(), page = await browser.newPage();
  try {
    for (const grouped of [false, true]) for (const ending of ['unbind', 'reset']) {
      await fixture(page, grouped);
      const result = await page.evaluate(async ending => {
        const { motionController } = await import('/motion-glue.js');
        const motion = motionController({ views: new Map([[3, f.grip]]), now: () => 0, generation: () => 1,
          request() {}, applyBatch() {}, inert: () => false });
        const before = getComputedStyle(f.grip).userSelect;
        motion.style(3, 'color: red');
        const after = getComputedStyle(f.grip).userSelect;
        if (ending === 'unbind') f.arrange.binding({ id: 3, list: null });
        else f.arrange.reset();
        return { before, after, released: getComputedStyle(f.grip).userSelect,
          bound: f.grip.hasAttribute('data-exact-reorder-grip'), inline: f.grip.style.userSelect };
      }, ending);
      expect(result).toEqual({ before: 'none', after: 'none', released: 'auto', bound: false, inline: '' });
      await page.evaluate(() => f.arrange.reset());
    }
  } finally { await page.close(); }
}, 60000);

engineTest.chromium('a pending reorder hold ends on release, cancel, blur and reset; mouse still lifts on movement', async () => {
  const browser = await suiteBrowser(), page = await browser.newPage();
  try {
    for (const grouped of [false, true]) {
      for (const type of ['touch', 'pen']) {
        await fixture(page, grouped);
        const result = await page.evaluate(async type => {
          // Run the recognizer's timer deterministically, including timers cleared by an ending.
          const timers = new Map(), originalSet = window.setTimeout, originalClear = window.clearTimeout;
          let serial = 0;
          window.setTimeout = fn => { timers.set(++serial, fn); return serial; };
          window.clearTimeout = id => timers.delete(id);
          const results = [];
          try {
            for (const ending of ['pointerup', 'pointercancel', 'blur', 'move', 'reset']) {
              const event = (name, y = 150) => new PointerEvent(name, { pointerType: type, pointerId: 9, clientX: 100, clientY: y,
                bubbles: true, cancelable: true, isPrimary: true, button: 0 });
              f.grip.dispatchEvent(event('pointerdown'));
              if (ending === 'blur') window.dispatchEvent(new Event('blur'));
              else if (ending === 'reset') f.arrange.reset();
              else document.dispatchEvent(event(ending === 'move' ? 'pointermove' : ending, ending === 'move' ? 120 : 150));
              for (const fn of [...timers.values()]) fn();
              results.push({ type, ending, calls: [...f.calls], pins: f.pins.size });
            }
          } finally { window.setTimeout = originalSet; window.clearTimeout = originalClear; }
          return results;
        }, type);
        for (const r of result) { expect(r.calls).toEqual([]); expect(r.pins).toBe(0); }
      }
      await fixture(page, grouped);
      await page.mouse.move(100, 150); await page.mouse.down(); await page.mouse.move(100, 120);
      expect(await page.evaluate(() => f.calls.filter(op => op === 'reorder-begin').length)).toBe(1);
      await page.mouse.up(); await page.evaluate(() => f.arrange.reset());
    }
  } finally { await page.close(); }
}, 60000);

for (const grouped of [false, true]) engineTest.chromium(`${grouped ? 'grouped' : 'in-list'} reorder recognizes the platform hold and a reserved vertical axis`, async () => {
  const browser = await suiteBrowser(), page = await browser.newPage();
  try {
    for (const type of ['touch', 'pen']) for (const mode of ['contextmenu', 'timer', 'none', 'pan-x', 'pan-y']) {
      await fixture(page, grouped);
      const result = await page.evaluate(({ type, mode }) => {
        const timers = new Map(), originalSet = window.setTimeout, originalClear = window.clearTimeout;
        let serial = 0;
        window.setTimeout = fn => { timers.set(++serial, fn); return serial; };
        window.clearTimeout = id => timers.delete(id);
        // Synthetic contacts exercise recognition; the real-touch case above covers capture.
        f.grip.setPointerCapture = () => {};
        f.grip.style.touchAction = ['none', 'pan-x', 'pan-y'].includes(mode) ? mode : 'auto';
        const event = (name, y) => new PointerEvent(name, { pointerType: type, pointerId: 9, clientX: 100, clientY: y,
          bubbles: true, cancelable: true, isPrimary: true, button: 0 });
        try {
          f.grip.dispatchEvent(event('pointerdown', 150));
          document.dispatchEvent(event('pointermove', mode === 'contextmenu' || mode === 'timer' ? 144 : 130));
          const menu = new PointerEvent('contextmenu', { pointerType: type, pointerId: 9, bubbles: true, cancelable: true });
          if (mode === 'contextmenu') f.grip.dispatchEvent(menu);
          if (mode === 'timer') for (const fn of [...timers.values()]) fn();
          const cs = getComputedStyle(f.grip);
          const out = { begins: f.calls.filter(op => op === 'reorder-begin').length, prevented: menu.defaultPrevented,
            timers: timers.size, select: cs.userSelect, sample: f.samples.at(-1), ghost: document.querySelector('[data-exact-ghost]')?.style.translate };
          document.dispatchEvent(event('pointerup', mode === 'contextmenu' || mode === 'timer' ? 144 : 130));
          f.arrange.reset();
          return out;
        } finally { window.setTimeout = originalSet; window.clearTimeout = originalClear; }
      }, { type, mode });
      expect(result.begins).toBe(mode === 'pan-y' ? 0 : 1);
      expect(result.prevented).toBe(mode === 'contextmenu');
      expect(result.timers).toBe(0);
      expect(result.select).toBe('none');
      if (mode === 'contextmenu' || mode === 'timer') {
        if (grouped) expect(result.ghost).toBe('0px');
        else expect(result.sample).toEqual([0, 0]);
      }
    }
  } finally { await page.close(); }
}, 60000);

const contactCases = [
  { name: 'row pan-x', row: 'pan-x', begins: 1 },
  { name: 'row none', row: 'none', begins: 1 },
  { name: 'port pan-x', port: 'pan-x', begins: 1 },
  { name: 'port none', port: 'none', begins: 1 },
  { name: 'boxed child none', child: 'block', policy: 'none', begins: 1 },
  { name: 'atomic inline child none', child: 'inline-block', policy: 'none', begins: 1 },
  { name: 'inline image none', child: 'inline', tag: 'img', policy: 'none', begins: 1 },
  { name: 'inline canvas none', child: 'inline', tag: 'canvas', policy: 'none', begins: 1 },
  { name: 'inline SVG root none', child: 'inline', tag: 'svg', policy: 'none', begins: 1 },
  ...['inline', 'contents', 'none', 'table-row', 'table-row-group', 'table-column', 'table-column-group'].map(child =>
    ({ name: `${child} child none is inapplicable`, child, policy: 'none', begins: 0 })),
  ...['hidden', 'clip', 'visible'].map(overflow => ({ name: `none above ${overflow}`, root: 'none', overflow, begins: 1 })),
  ...['auto', 'scroll'].map(overflow => ({ name: `none above ${overflow}`, root: 'none', overflow, begins: 0 })),
  { name: 'none above no-range auto', root: 'none', overflow: 'auto', noRange: true, begins: 0 },
  { name: 'horizontal-only boundary keeps current behavior', root: 'none', overflow: 'auto hidden', begins: 0 },
  { name: 'inapplicable contents still ends the walk', row: 'none', child: 'contents', policy: 'none', childOverflow: 'auto', begins: 0 },
  { name: 'inapplicable table row still ends the walk', row: 'none', child: 'table-row', policy: 'none', childOverflow: 'auto', begins: 0 },
  { name: 'root policy above propagated body overflow', documentPolicy: 'none', bodyOverflow: 'auto', overflow: 'visible', begins: 1 },
  { name: 'body boundary when root keeps its overflow', documentPolicy: 'none', bodyOverflow: 'auto', htmlOverflow: 'hidden', overflow: 'visible', begins: 0 },
  { name: 'same upward direction', row: 'pan-up', child: 'block', policy: 'pan-up', begins: 0 },
  { name: 'same downward direction', row: 'pan-down', child: 'block', policy: 'pan-down', begins: 0 },
  { name: 'opposing vertical directions', row: 'pan-up', child: 'block', policy: 'pan-down', begins: 1 },
  ...['auto', 'pan-y', 'manipulation'].map(row => ({ name: `${row} permits native pan`, row, begins: 0 })),
  { name: 'down reserves the axis before style changes', row: 'none', after: 'auto', begins: 1 },
  { name: 'down permits pan before style changes', row: 'auto', after: 'none', begins: 0 },
];

async function contactFixture(page, grouped, spec) {
  await fixture(page, grouped);
  await page.evaluate(spec => {
    const root = document.getElementById('root'), row = f.grip.parentElement;
    const outer = document.createElement('div'); outer.id = 'outer';
    outer.style.cssText = 'width:300px;height:300px;overflow:auto';
    root.before(outer); outer.append(root);
    const tail = document.createElement('div'); tail.style.height = '1500px'; outer.append(tail);
    if (spec.documentPolicy) {
      document.documentElement.style.touchAction = spec.documentPolicy;
      document.documentElement.style.overflow = spec.htmlOverflow ?? 'visible';
      document.body.style.overflow = spec.bodyOverflow; outer.style.overflow = 'visible';
    }
    root.style.touchAction = spec.root ?? 'auto';
    f.port.style.overflow = spec.overflow ?? 'auto'; f.port.style.touchAction = spec.port ?? 'auto';
    row.style.touchAction = spec.row ?? 'auto';
    if (spec.noRange) f.port.lastElementChild.remove();
    let target = f.grip;
    if (spec.child) {
      target = spec.tag === 'svg' ? document.createElementNS('http://www.w3.org/2000/svg', 'svg') : document.createElement(spec.tag ?? 'span');
      target.id = 'child'; target.style.cssText = `display:${spec.child};touch-action:${spec.policy};font:40px sans-serif`;
      if (spec.child !== 'inline') { target.style.width = '250px'; target.style.height = '100px'; }
      if (spec.tag) { target.setAttribute('width', '250'); target.setAttribute('height', '100'); }
      if (!spec.tag) target.textContent = 'Hold to move';
      if (spec.childOverflow) target.style.overflow = spec.childOverflow;
      f.grip.replaceChildren(target);
    }
    f.target = target; f.outer = outer; f.seen = [];
    for (const name of ['pointerdown', 'pointermove', 'pointercancel', 'pointerup'])
      document.addEventListener(name, e => f.seen.push({ type: e.type, target: e.target.id, stamp: e.timeStamp }));
  }, spec);
}

for (const grouped of [false, true]) engineTest.chromium(`${grouped ? 'grouped' : 'in-list'} reorder intersects vertical touch-action through a user-scrollable boundary`, async () => {
  const browser = await suiteBrowser(), page = await browser.newPage();
  try {
    for (const type of ['touch', 'pen']) for (const spec of contactCases) {
      await contactFixture(page, grouped, spec);
      const result = await page.evaluate(async ({ type, spec }) => {
        const timers = new Map(), originalSet = window.setTimeout, originalClear = window.clearTimeout;
        let serial = 0;
        window.setTimeout = (fn, delay) => { timers.set(++serial, { fn, delay }); return serial; };
        window.clearTimeout = id => timers.delete(id);
        f.grip.setPointerCapture = () => {};
        const event = (name, y) => new PointerEvent(name, { pointerType: type, pointerId: 9, clientX: 100, clientY: y,
          bubbles: true, cancelable: true, isPrimary: true, button: 0 });
        try {
          f.target.dispatchEvent(event('pointerdown', 150));
          if (spec.after) f.grip.parentElement.style.touchAction = spec.after;
          document.dispatchEvent(event('pointermove', 130));
          const begins = f.calls.filter(op => op === 'reorder-begin').length, pending = timers.size;
          document.dispatchEvent(event('pointerup', 130));
          // Finish the grouped ghost's landing and its one-turn click suppression.
          const animations = document.getAnimations();
          animations.forEach(a => a.finish()); await Promise.all(animations.map(a => a.finished));
          for (const [id, timer] of timers) if (timer.delay === 0) { timers.delete(id); timer.fn(); }
          return { begins, pending, remaining: timers.size, pins: f.pins.size,
            terminals: f.calls.filter(op => op === 'reorder-terminal').length };
        } finally { f.arrange.reset(); window.setTimeout = originalSet; window.clearTimeout = originalClear; }
      }, { type, spec });
      expect(result, `${type}: ${spec.name}`).toEqual({ begins: spec.begins, pending: 0, remaining: 0, pins: 0, terminals: spec.begins });
    }
  } finally { await page.close(); }
}, 60000);

for (const grouped of [false, true]) engineTest.chromium(`${grouped ? 'grouped' : 'in-list'} Chromium contacts reorder an ancestor-reserved axis and retain native scrolling`, async () => {
  const browser = await suiteBrowser(), page = await browser.newPage({ viewport: { width: 400, height: 600 }, hasTouch: true });
  try {
    const cdp = await page.context().newCDPSession(page);
    const realCases = contactCases.filter(spec => ['row pan-x', 'row none', 'port pan-x', 'port none', 'boxed child none',
      'none above hidden', 'none above auto', 'none above scroll', 'none above no-range auto', 'inline child none is inapplicable'].includes(spec.name));
    for (const spec of realCases) {
      await contactFixture(page, grouped, spec);
      const target = spec.child ? '#child' : '#grip', box = await page.locator(target).boundingBox();
      const x = box.x + Math.min(90, box.width / 2), y = box.y + box.height / 2, stamp = Date.now() / 1000;
      const touch = (type, delta, time) => cdp.send('Input.dispatchTouchEvent', { type, timestamp: stamp + time,
        touchPoints: type === 'touchEnd' ? [] : [{ x, y: y - delta }] });
      await touch('touchStart', 0, 0);
      for (const [i, delta] of [10, 30, 60, 90].entries()) await touch('touchMove', delta, (i + 1) * 0.03);
      await touch('touchEnd', 90, 0.15);
      await page.waitForFunction(() => f.seen.some(e => ['pointerup', 'pointercancel'].includes(e.type)) && f.pins.size === 0);
      if (!spec.begins) await page.waitForFunction(() => f.outer.scrollTop + f.port.scrollTop > 0);
      const result = await page.evaluate(() => ({ begins: f.calls.filter(op => op === 'reorder-begin').length,
        terminals: f.calls.filter(op => op === 'reorder-terminal').length, cancelled: f.calls.includes('reorder-cancel'),
        outer: f.outer.scrollTop, inner: f.port.scrollTop, pointercancel: f.seen.some(e => e.type === 'pointercancel'),
        target: f.seen.find(e => e.type === 'pointerdown')?.target,
        duration: f.seen.at(-1).stamp - f.seen[0].stamp }));
      console.log(JSON.stringify({ grouped, case: spec.name, ...result }));
      expect(result.target, spec.name).toBe(target.slice(1));
      expect(result.duration, spec.name).toBeLessThan(500);
      expect(result.begins, spec.name).toBe(spec.begins);
      expect(result.terminals, spec.name).toBe(spec.begins);
      expect(result.cancelled, spec.name).toBe(false);
      expect(result.pointercancel, spec.name).toBe(!spec.begins);
      if (spec.begins) expect([result.outer, result.inner], spec.name).toEqual([0, 0]);
      await page.evaluate(() => f.arrange.reset());
    }
  } finally { await page.close(); }
}, 60000);
