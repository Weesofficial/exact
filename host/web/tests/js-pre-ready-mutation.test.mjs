import { describe, expect, test } from 'bun:test';
import { appendFileSync, cpSync } from 'node:fs';
import { resolve } from 'node:path';
import { runtimeHarness, webJs } from './js-runtime-harness.mjs';

const { root, dir } = runtimeHarness();
cpSync(webJs('checkpoint.js'), resolve(dir, 'checkpoint.js'));
appendFileSync(resolve(dir, 'navigation.js'), '\nexport const viewParent = () => null, scrollPadding = () => 0;\n');
appendFileSync(resolve(dir, 'focus.js'), '\nexport const offerAll = () => {}, restartAutofocus = () => {};\n');

let next = 0;
async function setup() {
  const own = resolve(root, `web-js-pre-${++next}`);
  cpSync(dir, own, { recursive: true });
  const rt = await import(resolve(own, 'rt.js'));
  const { answers } = await import(resolve(own, 'checkpoint.js'));
  const { queues } = await import(resolve(own, 'schedule.js'));
  const flushReady = () => {
    for (const f of rt.data.q.splice(0)) f();
  };
  return { rt, answers, queues, flushReady };
}

describe('pre-ready mutation sends (#2316)', () => {
  test('newest-wins send queues while source is unready and drains on data.ready', async () => {
    const { rt, flushReady } = await setup();
    const calls = [];
    let ready = false;
    rt.data.answer = (source, args) => {
      if (!ready) return null;
      calls.push([source, ...args]);
      return { v: `ok:${args[0]}` };
    };
    rt.data.ready = f => rt.data.q.push(f);

    const slot = rt.sig(null);
    const save = rt.mut('save', slot, [], 's', 0);

    expect(rt.commit(() => rt.M(save, 'save', ['first']), 'send 1')).toBe(true);
    expect([save.p(), save.f(), calls.length]).toEqual([true, false, 0]);

    expect(rt.commit(() => rt.M(save, 'save', ['second']), 'send 2')).toBe(true);
    expect(save.p()).toBe(true);

    ready = true;
    flushReady();
    expect(calls).toEqual([['save', 'second']]);
    expect([slot(), save.p(), save.f(), save.requests]).toEqual(['ok:second', false, false, 1]);
  });

  test('slot write forgets an unsent newest-wins send, and rollback leaks no callback', async () => {
    const { rt, flushReady } = await setup();
    const calls = [];
    let ready = false;
    rt.data.answer = (source, args) => {
      if (!ready) return null;
      calls.push([source, ...args]);
      return { v: args[0] };
    };
    rt.data.ready = f => rt.data.q.push(f);

    const slot = rt.sig(null);
    const save = rt.mut('save', slot, [], 's', 0);

    expect(rt.commit(() => {
      rt.M(save, 'save', ['rolled']);
      throw new rt.Refusal('boom');
    }, 'refused')).toBe(false);
    expect([save.p(), rt.data.q.length]).toEqual([false, 0]);

    expect(rt.commit(() => rt.M(save, 'save', ['forgotten']), 'send')).toBe(true);
    expect(save.p()).toBe(true);
    expect(rt.commit(() => rt.W(slot, 'manual'), 'override')).toBe(true);
    expect(save.p()).toBe(false);

    ready = true;
    flushReady();
    expect(calls).toEqual([]);
    expect(slot()).toBe('manual');
  });

  test('parallel and queued pre-ready sends preserve order, and module load failure clears pending', async () => {
    const { rt, queues, flushReady } = await setup();
    const calls = [];
    let mode = 'unready';
    rt.data.answer = (source, args) => {
      if (mode === 'unready') return null;
      if (mode === 'fail') throw new Error('module failed to load');
      calls.push([source, ...args]);
      return { v: args[0] };
    };
    rt.data.ready = f => rt.data.q.push(f);

    const pSlot = rt.sig(null);
    const par = rt.mut('par', pSlot, [], 's', 2);
    expect(rt.commit(() => {
      rt.M(par, 'par', ['a']);
      rt.M(par, 'par', ['b']);
    }, 'parallel')).toBe(true);
    expect(par.p()).toBe(true);

    const qSlot = rt.sig(null);
    const q = rt.mut('q', qSlot, [], 's', 1);
    queues([]);
    expect(rt.commit(() => {
      rt.M(q, 'q', ['one']);
      rt.M(q, 'q', ['two']);
    }, 'queued')).toBe(true);
    expect([q.p(), q.unsent.length, q.wait.length]).toEqual([true, 1, 1]);

    mode = 'ready';
    flushReady();
    expect(calls).toEqual([['par', 'a'], ['par', 'b'], ['q', 'one']]);
    expect([pSlot(), par.p(), qSlot(), q.p()]).toEqual(['b', false, 'one', true]);

    const fSlot = rt.sig(null);
    const failMut = rt.mut('failMut', fSlot, [], 's', 0);
    mode = 'unready';
    expect(rt.commit(() => rt.M(failMut, 'failMut', ['x']), 'pre-fail')).toBe(true);
    expect(failMut.p()).toBe(true);
    mode = 'fail';
    flushReady();
    expect([failMut.p(), failMut.f()]).toEqual([false, true]);
    expect(failMut.e()[1]).toContain('module failed to load');
  });
});

describe('checkpoint.answers preserves stale/failed baked answers and omits placeholders (#2315)', () => {
  test('omits placeholder rows and marks stale/failed non-placeholder answers open', async () => {
    const { answers } = await setup();
    const baked = { name: 'pieces', source: 'shop', settled: [], value: ['a'], stale: true, failed: [] };
    const ph = { name: 'empty', source: 'slow', settled: [], value: [], placeholder: true };
    const fresh = { name: 'ok', source: 'ok', settled: [], value: 'v' };
      const out = answers([{ r: baked }, { r: ph }, { r: fresh }], [['l', 's'], ['l', 's'], 's'], { shop: [[]], slow: [[]], ok: [[]] });
    expect(JSON.parse(out.answers)).toEqual([
      ['pieces', 'shop', [], ['a']],
      ['ok', 'ok', [], 'v'],
    ]);
    expect(out.open).toEqual([0]);
  });
});
