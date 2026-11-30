import { expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import {
  checkpointFaults,
  decodeSourceValue,
  faultOp,
  faultSpecOf,
  faultsJson,
  matchFault,
  parseFaults,
  takeSourceAnswer,
  takeSourceFault,
} from '../host/web/faults.js';
import { stageRuntime } from '../host/web/tests/stand-ins.mjs';

const ROOT = resolve(import.meta.dir, '..');

test('relative /path fetch faults match location.origin and render.invalid checkpoints (#2317)', () => {
  const prevLocation = globalThis.location;
  const prevFaults = globalThis.__exactFaults;
  try {
    globalThis.__exactFaults = { entries: [], log: null, pending: [] };
    globalThis.location = { origin: 'https://tenant.example', href: 'https://tenant.example/' };
    expect(faultOp({ fail: '/api/items' }).error).toBeUndefined();
    expect(matchFault('https://tenant.example/api/items?p=1')).toBeTruthy();
    expect(matchFault('https://other.example/api/items')).toBeFalsy();
    expect(checkpointFaults({ urls: [['https://tenant.example/api/items'], ['http://render.invalid/api/items'], ['https://other.example/api/items']] })).toEqual([0, 1]);
  } finally {
    globalThis.location = prevLocation;
    globalThis.__exactFaults = prevFaults;
  }
});

test('answer source decodes typed records with optional defaults, round-trips TSV with zero failureHits, and invalidates checkpoints (#2322)', () => {
  const prevFaults = globalThis.__exactFaults;
  const prevTypes = globalThis.__exactSourceTypes;
  try {
    globalThis.__exactFaults = { entries: [], log: null, pending: [] };
    globalThis.__exactSourceTypes = {
      pairing: [[], { phase: 's', code: ['?', 's'] }],
      loadOrders: [[], { rows: ['[', { id: 'n' }], hasMore: 'b' }],
      maybeCount: [[], ['?', 'n']],
    };
    expect(decodeSourceValue({ phase: 'idle' }, globalThis.__exactSourceTypes.pairing[1])).toEqual(['idle', null]);
    expect(decodeSourceValue({ phase: 'code', code: '123456' }, globalThis.__exactSourceTypes.pairing[1])).toEqual(['code', '123456']);
    expect(() => decodeSourceValue({ phase: 'idle', extra: 1 }, globalThis.__exactSourceTypes.pairing[1])).toThrow(/not in the shape/);
    expect(() => decodeSourceValue({}, globalThis.__exactSourceTypes.pairing[1])).toThrow(/`phase` is missing/);

    expect(faultOp({ answerSource: 'missing', value: {} }).error).toContain('no source `missing`');
    expect(faultOp({ answerSource: 'pairing', value: { wrong: true } }).error).toContain('not in the shape');

    expect(faultOp({ answerSource: 'pairing', value: { phase: 'idle' } }).error).toBeUndefined();
    expect(faultOp({ answerSource: 'maybeCount', value: null }).error).toBeUndefined();
    expect(takeSourceFault('pairing')).toBeNull();
    expect(takeSourceAnswer('pairing')).toEqual({ value: ['idle', null] });
    expect(takeSourceAnswer('maybeCount')).toEqual({ value: null });

    const table = faultsJson();
    expect(table.find(f => f.prefix === 'pairing').failureHits).toBe(0);
    expect(table.find(f => f.prefix === 'pairing').hits).toBe(1);
    const roundTripped = parseFaults(faultSpecOf(table));
    expect(roundTripped.find(f => f.prefix === 'pairing')).toMatchObject({
      family: 'source',
      prefix: 'pairing',
      hasAnswer: true,
      answer: { phase: 'idle' },
      hits: 1,
      failureHits: 0,
      armed: true,
    });
    expect(roundTripped.find(f => f.prefix === 'maybeCount')).toMatchObject({
      family: 'source',
      prefix: 'maybeCount',
      hasAnswer: true,
      answer: null,
      failureHits: 0,
    });

    expect(checkpointFaults({ urls: [], answers: [['p', 'pairing', [], ['live', null]], ['o', 'other', [], 1]] })).toEqual([0]);
  } finally {
    globalThis.__exactFaults = prevFaults;
    globalThis.__exactSourceTypes = prevTypes;
  }
});

test('web-js resources and mutations settle from answer source without calling data.answer (#2322)', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-answer-source-rt-'));
  const REAL = ['rt.js', 'clock.js', 'resources.js', 'tree.js', 'events.js', 'pieces.js', 'mount.js', 'strings.js', 'held.js', 'font-family.js', 'observers.js', 'grid.js', 'overlay.js', 'roster.js', 'router.js', 'route-pattern.js', 'schedule.js', 'budget.js', 'shape.js', 'persist.js', 'store.js'];
  stageRuntime(dir, REAL);
  writeFileSync(resolve(dir, 'faults.js'), readFileSync(resolve(ROOT, 'host/web/faults.js'), 'utf8'));
  const prevFaults = globalThis.__exactFaults;
  const prevTypes = globalThis.__exactSourceTypes;
  try {
    const { sig, commit, res, mut, data, sourceChanged } = await import(pathToFileURL(resolve(dir, 'rt.js')).href);
    globalThis.__exactFaults = { entries: [], log: null, pending: [] };
    globalThis.__exactSourceTypes = {
      loadOrders: [[], { rows: ['[', 's'], hasMore: 'b' }],
      saveOrder: [[], { ok: 'b' }],
    };
    let calls = 0;
    data.answer = () => { calls++; return { v: [['live'], true] }; };
    expect(faultOp({ answerSource: 'loadOrders', value: { rows: [], hasMore: false } }).error).toBeUndefined();
    expect(faultOp({ answerSource: 'saveOrder', value: { ok: true } }).error).toBeUndefined();

    const orders = res('orders', 'loadOrders', () => [], undefined, undefined, '{[sb}', undefined);
    expect(orders()).toEqual([[], false]);
    expect(orders.f()).toBe(false);
    expect(calls).toBe(0);

    // Mid-test answer source update + sourceChanged immediately refreshes the resource.
    expect(faultOp({ answerSource: 'loadOrders', value: { rows: ['a'], hasMore: true } }).error).toBeUndefined();
    commit(() => { sourceChanged(orders.r, 'answer source'); }, 'answer source');
    expect(orders()).toEqual([['a'], true]);
    expect(calls).toBe(0);

    // Mutation settles from answer source too.
    const slot = sig(null);
    const saved = mut('saved', slot, [], '{b}', 0);
    commit(() => { saved.send('saveOrder', [], []); }, 'save');
    expect(slot()).toEqual([true]);
    expect(saved.f()).toBe(false);
    expect(calls).toBe(0);
  } finally {
    globalThis.__exactFaults = prevFaults;
    globalThis.__exactSourceTypes = prevTypes;
    rmSync(dir, { recursive: true, force: true });
  }
});
