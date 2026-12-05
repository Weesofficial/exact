import { test, expect } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { HOST_DEV, cargoEnvironment, injectedProfiles, resolveApp } from './app.mjs';
import { failureMark, propertyHolds, runTests, stateExpectation, stateHolds, unarranged } from './agent-test.mjs';
import { open } from './agent.mjs';
import { serveBuildTree } from '../host/web/serve.mjs';
import { fileURLToPath } from 'node:url';
import { engineTests, notApplicable } from './coverage.mjs';

const engineTest = await engineTests(['chromium']);
const linuxHostTest = notApplicable(['darwin', 'linux'].includes(process.platform) ? null : 'headless Linux host runs on macOS and Linux');

test('script state equality compares lists and records structurally', () => {
  const holds = (got, value) => stateHolds(got, { comparison: 'equal', value });
  expect(holds(['a', 'b'], ['a', 'b'])).toBe(true);
  expect(holds(['a', 'b'], ['a', 'c'])).toBe(false);
  expect(holds(['a', 'b'], ['a'])).toBe(false);
  expect(holds(['a', 'b'], ['b', 'a'])).toBe(false);
  expect(holds([[1, -2], [], [3]], [[1, -2], [], [3]])).toBe(true);
  expect(holds([[1, -2], [], [3]], [[1, 2], [], [3]])).toBe(false);
  expect(holds([], [])).toBe(true);
  expect(holds([], [1])).toBe(false);
  expect(holds([1], ['1'])).toBe(false);
  expect(holds({ id: 'a', position: { x: 1, y: -2 } }, { position: { y: -2, x: 1 }, id: 'a' })).toBe(true);
  expect(holds({ id: 'a' }, { key: 'a' })).toBe(false);
  expect(holds({}, [])).toBe(false);
  expect(holds([NaN], [null])).toBe(false);
  expect(holds([NaN], [NaN])).toBe(false);
  expect(holds([-0], [0])).toBe(true);
  expect(stateHolds([{ id: 'one' }, { id: 'two' }], { comparison: 'not-equal', value: [{ id: 'two' }, { id: 'one' }] })).toBe(true);
  expect(stateHolds({ id: 'one', n: 2 }, { comparison: 'not-equal', value: { n: 2, id: 'one' } })).toBe(false);
  expect(stateHolds({ id: 'one' }, { comparison: 'in', value: [{ id: 'one' }] })).toBe(true);
});

test('always predicates preserve JSON types, option kinds and the previous state', () => {
  const state = { slots: { n: 2, flag: false, absent: null, answer: { ok: true }, empty: [], text: '2' }, derives: { doubled: 4 } };
  const check = (name, test, rest = {}, previous) => propertyHolds({ name, test, ...rest }, state, previous);
  expect(check('n', 'whole')).toBe(true);
  expect(check('text', 'whole')).toBe(false);
  expect(check('doubled', 'at-least', { number: 4 })).toBe(true);
  expect(check('doubled', 'at-most', { number: 3 })).toBe(false);
  expect(check('text', 'at-least', { number: 1 })).toBe(false);
  expect(check('n', 'in', { values: [{ kind: 'number', value: 2 }] })).toBe(true);
  expect(check('text', 'in', { values: [{ kind: 'number', value: 2 }] })).toBe(false);
  expect(check('absent', 'in', { values: [{ kind: 'none' }] })).toBe(true);
  expect(check('answer', 'in', { values: [{ kind: 'some' }] })).toBe(true);
  expect(check('absent', 'in', { values: [{ kind: 'some' }] })).toBe(false);
  expect(check('empty', 'equal', { value: { kind: 'empty-list' } })).toBe(true);
  expect(check('missing', 'in', { values: [{ kind: 'some' }] })).toBe(false);
  expect(check('flag', 'stays', { value: { kind: 'bool', value: true } }, { slots: { flag: true } })).toBe(false);
  expect(check('flag', 'stays', { value: { kind: 'bool', value: true } }, { slots: { flag: false } })).toBe(true);
  expect(check('flag', 'stays', { value: { kind: 'bool', value: true } })).toBe(true);
});

engineTest.chromium('authored state comparisons resolve literals and paths and report both values', async () => {
  const root = fileURLToPath(new URL('..', import.meta.url));
  const dir = mkdtempSync(join(root, 'target/state-literals-'));
  const app = join(dir, 'app.contract'), file = join(dir, 'app.test.contract');
  const plan = join(dir, 'app.plan'), dist = join(dir, 'dist');
  const server = createServer((req, res) => serveBuildTree(dist, req, res));
  try {
    writeFileSync(app, `shape Point
  x: number
  y: number
component App
  state picks = ["a", "b"] persist
  state grid = [[1, -2], [], [3]]
  state empty: number[] = []
  state picked = some(["a", "b"])
  state point = Point(x=1, y=-2)
  state locked = [Point(x=1, y=-2), Point(x=2, y=3)]
  state pinned = [Point(x=1, y=-2), Point(x=2, y=3)]
  state shown = "hint" persist
  state n = 2
  state minimum = 1
  state maximum = 3
  state choices = [1, 2, 3]
  mutation saved as shape Point
  mutation other as shape Point
  action advance
    locked = [Point(x=2, y=3), Point(x=1, y=-2)]
    shown = "advanced"
    saved = some(point)
  action reconcile
    pinned = locked
    other = saved
  view
    column
      button "Advance" testId="advance" press=advance
      button "Reconcile" testId="reconcile" press=reconcile
`);
    writeFileSync(file, `test "equal literals"
  expect state shown == "hint"
  expect state picks == ["a", "b"]
  expect state grid == [[1, -2], [], [3,],]
  expect state empty == []
  expect state picked == some(["a", "b"])
  expect state point == Point(y=-2, x=1)
test "unequal literals"
  expect state picks == ["a", "c"]
  expect state picks == ["a"]
  expect state grid == [[1, 2], [], [3]]
  expect state empty == [1]
  expect state picked == none
  expect state point == Point(x=2, y=-2)
  expect state n != 2
  expect state n >= 3
  expect state n <= 1
  expect state n in 0 1
test "relations advance and reconcile"
  expect state saved == none
  expect state saved == state other
  expect state pinned == state locked
  expect state n != state minimum
  expect state n >= state minimum
  expect state n <= state maximum
  expect state n in state choices
  tap "advance"
  expect state saved != state other
  expect state saved.x == state point.x
  expect state shown != "hint"
  expect state pinned != state locked
  tap "reconcile"
  expect state saved == state other
  expect state pinned.0.x == state locked.0.x
  expect state pinned == state locked
test "relation mismatches"
  expect state n == state minimum
  expect state pinned != state locked
  expect state n >= state maximum
  expect state n <= state minimum
  expect state maximum in state empty
test "an upgrade starts from stored settings"
  stored shown "2:15"
  stored picks [true]
  expect state shown == "2:15"
  expect state picks == ["a", "b"]
  tap "advance"
  reload
  expect state shown == "advanced"
test "the next install owns its store"
  expect state shown == "hint"
`);
    const compiler = join(process.env.CARGO_TARGET_DIR ?? join(root, 'target'), 'debug', 'contract');
    const compile = spawnSync(compiler, ['build', app, '-o', plan], { cwd: root, encoding: 'utf8' });
    expect(compile.status, compile.stderr).toBe(0);
    const build = spawnSync(process.execPath, ['host/web-js/build.mjs', 'ui-gallery', '--plan', plan, '--out', dist, '--render', 'none'], { cwd: root, encoding: 'utf8' });
    expect(build.status, build.stderr).toBe(0);
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    const r = await runTests({ host: 'web', file, app: dir, url: `http://127.0.0.1:${server.address().port}/` });
    expect(r.results.slice(4).map(t => t.failures)).toEqual([[], []]);
    expect([r.passed, r.failed]).toEqual([4, 2]);
    expect(r.results[0].failures).toEqual([]);
    const messages = r.results[1].failures.map(f => f.slice(f.indexOf(': ', f.indexOf(':') + 1) + 2));
    expect(messages).toEqual([
      'picks is ["a","b"], expected ["a","c"]',
      'picks is ["a","b"], expected ["a"]',
      'grid is [[1,-2],[],[3]], expected [[1,2],[],[3]]',
      'empty is [], expected [1]',
      'picked is ["a","b"], expected null',
      'point is {"x":1,"y":-2}, expected {"x":2,"y":-2}',
      'n is 2, expected != 2',
      'n is 2, expected >= 3',
      'n is 2, expected <= 1',
      'n is 2, expected in [0,1]',
    ]);
    expect(r.results[2].failures).toEqual([]);
    expect(r.results[3].failures.map(f => f.slice(f.indexOf(': ', f.indexOf(':') + 1) + 2))).toEqual([
      'n is 2, expected == state minimum (1)',
      'pinned is [{"x":1,"y":-2},{"x":2,"y":3}], expected != state locked ([{"x":1,"y":-2},{"x":2,"y":3}])',
      'n is 2, expected >= state maximum (3)',
      'n is 2, expected <= state minimum (1)',
      'maximum is 3, expected in state empty ([])',
    ]);
  } finally { server.close(); rmSync(dir, { recursive: true, force: true }); }
}, 180_000);


test('state relations share comparisons and report both operands', () => {
  const state = { slots: { a: 2, b: 3, same: 2, list: [2, 3], row: { id: "one" }, absent: null } };
  const check = (comparison, operand) => stateExpectation(state, { name: 'a', comparison, ...operand });
  for (const [comparison, value, path, failure] of [
    ['equal', 2, 'same', 'b'], ['not-equal', 3, 'b', 'same'],
    ['at-least', 2, 'same', 'b'], ['at-most', 3, 'b', 'missing'],
    ['in', [1, 2], 'list', 'row'],
  ]) {
    expect(check(comparison, { value })).toBeUndefined();
    expect(check(comparison, { state: path })).toBeUndefined();
    expect(check(comparison, { state: failure })).toBeDefined();
  }
  expect(check('equal', { state: 'b' }).message).toBe('a is 2, expected == state b (3)');
  expect(check('not-equal', { value: 2 }).message).toBe('a is 2, expected != 2');
  expect(check('not-equal', { state: 'same' }).message).toBe('a is 2, expected != state same (2)');
  expect(check('at-least', { state: 'b' }).message).toBe('a is 2, expected >= state b (3)');
  expect(stateExpectation(state, { name: 'b', comparison: 'at-most', state: 'a' }).message)
    .toBe('b is 3, expected <= state a (2)');
  expect(stateExpectation(state, { name: 'b', comparison: 'in', state: 'list.0' }).message)
    .toBe('b is 3, expected in state list.0 (2)');
  for (const path of ['typo', 'row.typo', 'list.9', 'row.toString', 'constructor', 'absent.id']) {
    for (const comparison of ['equal', 'not-equal']) {
      expect(check(comparison, { state: path }).message).toMatch(/no state named|has no field/);
      expect(stateExpectation(state, { name: path, comparison, value: 2 }).message).toMatch(/no state named|has no field/);
    }
  }
  expect(check('not-equal', { state: 'row.typo' }).message).toBe('row has no field "typo" (its fields: id)');
  expect(stateExpectation(state, { name: 'absent', comparison: 'equal', value: null })).toBeUndefined();
  expect(stateHolds(2, { comparison: 'at-most', value: '3' })).toBe(false);
  expect(stateHolds(2, { comparison: 'in', value: 2 })).toBe(false);
});

test('unarranged accepts expected resource refusals and 4xx/5xx answer fetch fixtures (LLP 1156.007)', async () => {
  const base = { failures: {}, failed: {}, mutations: {}, faults: { 'https://api.test/ok': 0, 'https://api.test/err': 0 }, journal: 0 };
  const withResourceFailure = { ...base, failures: { feed: 1 }, failed: { feed: 'HTTP 404' } };
  expect(unarranged(base, withResourceFailure)).toEqual(['resource feed was refused once (HTTP 404)']);
  expect(unarranged(base, withResourceFailure, { refusals: ['feed'] })).toEqual([]);
  const failedOnly = { ...base, failed: { feed: 'HTTP 500' } };
  expect(unarranged(base, failedOnly)).toEqual(['resource feed failed (HTTP 500)']);
  expect(unarranged(base, failedOnly, { refusals: ['feed'] })).toEqual([]);
  // A 4xx/5xx answer fetch fault counts as an arranged failure, whereas a 200 fixture does not silence unrelated resource refusals.
  const mark = await failureMark({
    state: async () => ({
      failures: { feed: { count: 1 } },
      failed: { feed: 'HTTP 404' },
      faults: [
        { prefix: 'https://api.test/ok', hits: 2, response: { status: 200 } },
        { prefix: 'https://api.test/err', hits: 1, response: { status: 404 } },
      ],
    }),
    op: async () => ({ next: 5 }),
  });
  expect(mark.faults).toEqual({ 'https://api.test/ok': 0, 'https://api.test/err': 1 });
  expect(unarranged(base, mark)).toEqual([]);
  const okOnly = await failureMark({
    state: async () => ({
      failures: { feed: { count: 1 } },
      failed: { feed: 'HTTP 500' },
      faults: [{ prefix: 'https://api.test/ok', hits: 2, response: { status: 200 } }],
    }),
    op: async () => ({ next: 5 }),
  });
  expect(okOnly.faults).toEqual({ 'https://api.test/ok': 0 });
  expect(unarranged(base, okOnly)).toEqual(['resource feed was refused once (HTTP 500)']);

  // Stream fixtures key separately from fetch fixtures on the same prefix.
  const mixed = await failureMark({
    state: async () => ({
      failures: {},
      failed: {},
      faults: [
        { prefix: 'https://api.test/chat', hits: 1, failureHits: 0, response: { status: 200 } },
        { family: 'stream', prefix: 'https://api.test/chat', method: 'POST', hits: 1, failureHits: 1, stream: { status: 200, mode: 'events', steps: [] } },
      ],
    }),
    op: async () => ({ next: 9 }),
  });
  expect(mixed.faults).toEqual({
    'https://api.test/chat': 0,
    '["stream","https://api.test/chat","POST"]': 1,
  });
});

engineTest.chromium('authored answer stream parks chunks off clock settle and supports mid-stream actions without a server (#2087)', async () => {
  const root = fileURLToPath(new URL('..', import.meta.url));
  const dir = mkdtempSync(join(root, 'target/answer-stream-e2e-'));
  const dist = join(dir, 'dist'), file = join(dir, 'app.test.contract');
  const server = createServer((req, res) => serveBuildTree(dist, req, res));
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const appOrigin = `http://127.0.0.1:${server.address().port}`;
  try {
    writeFileSync(join(dir, 'app.json'), JSON.stringify({
      name: 'Stream Fixture',
      app: { id: 'test.stream-fixture', name: 'Stream Fixture' },
      host: { web: {} },
      rust: false,
    }));
    writeFileSync(join(dir, 'app.contract'), `shape ChatState
  phase: string
  output: string
component App
  state runId = 1
  state active = true
  resource chat = chatStream(runId, active) as shape ChatState
  action stop
    active = false
  action restart
    active = true
    runId = runId + 1
  view
    column
      if failed(chat)
        text "failed" testId="phase"
        text "" testId="output"
      else
        text chat.phase testId="phase"
        text chat.output testId="output"
      button "Stop" testId="stop" press=stop
      button "Restart" testId="restart" press=restart
`);
    writeFileSync(join(dir, 'app.ts'), `export const grants = 'net.fetch https://stream-fixture.invalid';
let acc = '';
export async function answer(_source: string, args: unknown[]) {
  const active = args[1] as boolean;
  if (!active) return { phase: 'stopped', output: acc };
  acc = '';
  let head = '';
  return fetch('https://stream-fixture.invalid/chat', {
    method: 'POST',
    exactStreamOpen: true,
    exactIdleTimeout: 500,
    exactStream(ev: any) {
      if (ev.type === 'open') {
        head = 'open:' + ev.status + ':' + (ev.headers.get('x-stream') ?? '');
        return { phase: 'streaming', output: head + '|' + acc };
      }
      if (ev.type === 'chunk') {
        const parsed = JSON.parse(ev.data);
        acc += parsed.text;
        return { phase: 'streaming', output: head + '|' + acc };
      }
      if (ev.type === 'error') {
        const phase = ev.message === 'the event stream ended' ? 'done' : 'error:' + ev.message;
        return { phase, output: head + '|' + acc };
      }
      return { phase: 'streaming', output: head + '|' + acc };
    },
  });
}
`);
    writeFileSync(file, `test "stop mid-stream before finish"
  answer stream "https://stream-fixture.invalid/chat" method POST with 200 header "x-stream" "s1"
    event {"text":"Hello"} name "chunk" after 0
    event {"text":" world"} name "chunk" after 200
    end after 400
  expect text "output" == "open:200:s1|Hello"
  expect text "phase" == "streaming"
  clock settle
  expect text "output" == "open:200:s1|Hello"
  expect text "phase" == "streaming"
  tap "stop"
  clock data
  expect text "phase" == "stopped"
  clock +500
  expect text "output" == "Hello"
  expect text "phase" == "stopped"
  expect no failures
test "step virtual clock through chunks, reload, and mid-stream fail"
  answer stream "https://stream-fixture.invalid/chat" method POST with 200
    event {"text":"A"} name "chunk" after 0
    event {"text":"B"} name "chunk" after 150
    end after 300
  expect text "output" == "open:200:|A"
  expect text "phase" == "streaming"
  clock +150
  expect text "output" == "open:200:|AB"
  expect text "phase" == "streaming"
  clock +150
  expect text "phase" == "done"
  reload
  expect text "output" == "open:200:|A"
  answer stream "https://stream-fixture.invalid/chat" method POST with 200
    event {"text":"X"} name "chunk" after 0
    fail "connection reset" after 50
  tap "restart"
  clock data
  expect text "output" == "open:200:|X"
  clock +50
  expect text "phase" == "error:connection reset"
  expect no failures
`);
    const build = Bun.spawn([process.execPath, 'host/web-js/build.mjs', 'stream-fixture', '--out', dist, '--render', 'none'], {
      cwd: root,
      env: { ...process.env, EXACT_APP_DIR: dir },
      stdout: 'pipe',
      stderr: 'pipe',
    });
    const [status, stdout, stderr] = await Promise.all([build.exited, new Response(build.stdout).text(), new Response(build.stderr).text()]);
    expect(status, stdout + stderr).toBe(0);
    const result = await runTests({ host: 'web', app: dir, file, webDist: dist, url: `${appOrigin}/` });
    expect(result.results.map(t => t.failures)).toEqual([[], []]);
    expect([result.passed, result.failed]).toEqual([2, 0]);
  } finally { server.close(); rmSync(dir, { recursive: true, force: true }); }
}, 180_000);

engineTest.chromium('hold fetch / release fetch CLI parsing, prefix resolution, unarranged failure checks, and end-to-end Chromium drive', async () => {
  const { faultRequest, backendFetchPrefixes } = await import('./agent-origins.mjs');
  const { unarranged } = await import('./agent-launch-facts.mjs');

  expect(faultRequest('hold', ['fetch', 'https://api.test/items'], ['https://api.test'])).toEqual({
    op: 'prefer', faults: { hold: 'https://api.test/items' },
  });
  expect(faultRequest('release', ['fetch', 'https://api.test/items', 'method', 'post'], ['https://api.test'])).toEqual({
    op: 'prefer', faults: { release: 'https://api.test/items', method: 'POST' },
  });
  expect(() => faultRequest('hold', ['fetch'], [])).toThrow();
  expect(() => faultRequest('release', ['fetch', '/a', 'extra'], [])).toThrow();

  const resolved = backendFetchPrefixes([
    { name: 't', steps: [{ op: 'hold-fetch', prefix: '/items' }, { op: 'release-fetch', prefix: '/items' }] },
  ], ['https://api.example.test']);
  expect(resolved[0].steps.map(s => s.prefix)).toEqual(['https://api.example.test/items', 'https://api.example.test/items']);

  // A hold with failureHits=0 must NOT excuse an unrelated failure; failureHits=1 (arranged timeout) DOES.
  const was = { failures: {}, failed: {}, mutations: {}, faults: { '["hold","https://api.test/",null]': 0 }, sourceFaultMessages: {}, journal: 0 };
  const noTimeout = { failures: { item: 1 }, failed: { item: 'boom' }, mutations: {}, faults: { '["hold","https://api.test/",null]': 0 }, sourceFaultMessages: {}, journal: 1 };
  expect(unarranged(was, noTimeout)).toHaveLength(1);
  const withTimeout = { failures: { item: 1 }, failed: { item: 'the request timed out' }, mutations: {}, faults: { '["hold","https://api.test/",null]': 1 }, sourceFaultMessages: {}, journal: 1 };
  expect(unarranged(was, withTimeout)).toEqual([]);

  // End-to-end authored .test.contract drive on Web JS (Chromium):
  // verifies loading UI across `clock settle`, `release fetch` against a newly armed `answer fetch`,
  // virtual `exactTimeout` & `AbortSignal.timeout` advancing only on `clock +N` with `expect no failures`,
  // and `reload` carrying armed holds.
  const root = fileURLToPath(new URL('..', import.meta.url));
  const dir = mkdtempSync(join(root, 'target/hold-fetch-e2e-'));
  const dist = join(dir, 'dist'), file = join(dir, 'app.test.contract');
  const server = createServer((req, res) => serveBuildTree(dist, req, res));
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  const appOrigin = `http://127.0.0.1:${server.address().port}`;
  try {
    writeFileSync(join(dir, 'app.json'), JSON.stringify({
      name: 'Hold Fixture',
      app: { id: 'test.hold-fixture', name: 'Hold Fixture' },
      host: { web: {} },
      rust: false,
    }));
    writeFileSync(join(dir, 'app.contract'), `shape Item
  value: string
component App
  state mode = "plain"
  state rev = 0
  resource item = loadItem(mode, rev) as shape Item
  action load_plain
    mode = "plain"
    rev = rev + 1
  action load_exact_timeout
    mode = "exactTimeout"
    rev = rev + 1
  action load_signal_timeout
    mode = "signalTimeout"
    rev = rev + 1
  view
    column
      if pending(item)
        text "loading" testId="status"
      else if failed(item)
        match failure(item)
          case some(f)
            text "failed:" + f.code testId="status"
          case none
            text "failed:none" testId="status"
      else
        text item.value testId="status"
      button "plain" testId="btn-plain" press=load_plain
      button "et" testId="btn-et" press=load_exact_timeout
      button "st" testId="btn-st" press=load_signal_timeout
`);
    writeFileSync(join(dir, 'app.ts'), `export const grants = 'net.fetch https://hold-fixture.invalid';
export async function answer(_source: string, args: unknown[]) {
  const mode = args[0] as string;
  const rev = args[1] as number;
  const url = 'https://hold-fixture.invalid/item?rev=' + rev;
  const init: any = mode === 'exactTimeout'
    ? { exactTimeout: 500 }
    : mode === 'signalTimeout'
      ? { signal: AbortSignal.timeout(500) }
      : {};
  const res = (await fetch(url, init)) as any;
  return { value: res.status + ':' + await res.text() };
}
`);
    writeFileSync(file, `test "hold parks loading UI, release dispatches new answer, reload keeps hold"
  hold fetch "https://hold-fixture.invalid/item"
  clock settle
  expect text "status" == "loading"
  answer fetch "https://hold-fixture.invalid/item" with 200 "ready"
  release fetch "https://hold-fixture.invalid/item"
  clock data
  expect text "status" == "200:ready"
  hold fetch "https://hold-fixture.invalid/item"
  reload
  clock settle
  expect text "status" == "loading"
  release fetch "https://hold-fixture.invalid/item"
  clock data
  expect text "status" == "200:ready"
  expect no failures
test "held exactTimeout and AbortSignal.timeout skip clock settle and fire on clock +N"
  hold fetch "https://hold-fixture.invalid/item"
  clock settle
  tap "btn-et"
  clock settle
  expect text "status" == "loading"
  clock +400
  expect text "status" == "loading"
  clock +100
  clock data
  expect text "status" == "failed:timeout"
  tap "btn-st"
  clock settle
  expect text "status" == "loading"
  clock +400
  expect text "status" == "loading"
  clock +100
  clock data
  expect text "status" == "failed:error"
  expect no failures
`);
    const build = Bun.spawn([process.execPath, 'host/web-js/build.mjs', 'hold-fixture', '--out', dist, '--render', 'none'], {
      cwd: root,
      env: { ...process.env, EXACT_APP_DIR: dir },
      stdout: 'pipe',
      stderr: 'pipe',
    });
    const [status, stdout, stderr] = await Promise.all([build.exited, new Response(build.stdout).text(), new Response(build.stderr).text()]);
    expect(status, stdout + stderr).toBe(0);
    const result = await runTests({ host: 'web', app: dir, file, webDist: dist, url: `${appOrigin}/` });
    expect(result.results.map(t => t.failures)).toEqual([[], []]);
    expect([result.passed, result.failed]).toEqual([2, 0]);
  } finally { server.close(); rmSync(dir, { recursive: true, force: true }); }
}, 180_000);

function writeSetCookieFixture(dir, crateName) {
  const file = join(dir, 'app.test.contract');
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'app.json'), JSON.stringify({
    name: 'Cookie Fixture',
    app: { id: `test.${crateName}`, name: 'Cookie Fixture' },
    host: { web: {}, linux: {} },
    deploy: { store: { web: '0', linux: '0' } },
    rust: false,
  }));
  writeFileSync(join(dir, 'app.contract'), `shape Session
  accountId: string
  cookie: string
component App
  state mode = "idle"
  state rev = 0
  resource session = verify(mode, rev) as shape Session
  action signIn
    mode = "fetch"
    rev = rev + 1
  action signInMulti
    mode = "multi"
    rev = rev + 1
  action signInStream
    mode = "stream"
    rev = rev + 1
  view
    column
      text session.accountId testId="account"
      text session.cookie testId="cookie"
      button "Sign in" testId="signin" press=signIn
      button "Multi" testId="multi" press=signInMulti
      button "Stream" testId="stream" press=signInStream
`);
  writeFileSync(join(dir, 'app.ts'), `export const grants = 'net.fetch http://127.0.0.1:4311';
export async function answer(_source: string, args: unknown[]) {
  const mode = args[0] as string;
  if (mode === 'idle') return { accountId: 'signed-out', cookie: '' };
  if (mode === 'stream') {
    let cookies = '';
    return fetch('http://127.0.0.1:4311/v1/auth/stream', {
      method: 'POST',
      exactStreamOpen: true,
      exactStream(ev: any) {
        if (ev.type === 'open') {
          cookies = ev.headers.getSetCookie().join('|');
          return { accountId: 'stream-open', cookie: cookies };
        }
        return { accountId: 'stream-' + ev.type, cookie: cookies };
      },
    });
  }
  const path = mode === 'multi' ? '/v1/auth/multi' : '/v1/auth/email-otp/verify';
  const res = (await fetch('http://127.0.0.1:4311' + path, { method: 'POST' })) as any;
  const body = (await res.json()) as { account_id: string };
  const sc = res.headers.getSetCookie().join('|');
  const sc2 = res.headers.get('set-cookie2') ?? '';
  return { accountId: body.account_id, cookie: sc2 ? sc + '|2:' + sc2 : sc };
}
`);
  writeFileSync(file, `test "a sign-in keeps the session cookie" on linux
  answer fetch "http://127.0.0.1:4311/v1/auth/email-otp/verify" method POST with 200 header "set-cookie" "app.session=tok; Path=/; HttpOnly" {"account_id":"a1"}
  tap "signin"
  clock data
  expect text "account" == "a1"
  expect text "cookie" == "app.session=tok; Path=/; HttpOnly"
  reload
  tap "signin"
  clock data
  expect text "cookie" == "app.session=tok; Path=/; HttpOnly"
  expect no failures
test "repeated set-cookie, set-cookie2 and stream cookies survive reload" on linux
  answer fetch "http://127.0.0.1:4311/v1/auth/multi" method POST with 200 header "set-cookie" "sid=1; HttpOnly" header "set-cookie" "csrf=2; SameSite=Strict" header "set-cookie2" "old=3" {"account_id":"a2"}
  answer stream "http://127.0.0.1:4311/v1/auth/stream" method POST with 200 header "set-cookie" "s1=a" header "set-cookie" "s2=b"
    event "ok" after 0
    end after 100
  tap "multi"
  clock data
  expect text "account" == "a2"
  expect text "cookie" == "sid=1; HttpOnly|csrf=2; SameSite=Strict|2:old=3"
  tap "stream"
  clock data
  expect text "cookie" == "s1=a|s2=b"
  reload
  tap "multi"
  clock data
  expect text "cookie" == "sid=1; HttpOnly|csrf=2; SameSite=Strict|2:old=3"
  expect no failures
test "unscoped set-cookie fixture"
  answer fetch "http://127.0.0.1:4311/v1/auth/email-otp/verify" method POST with 200 header "set-cookie" "app.session=tok; Path=/; HttpOnly" {"account_id":"a1"}
  tap "signin"
  clock data
  expect text "cookie" == "app.session=tok; Path=/; HttpOnly"
  expect no failures
test "web mid-test set-cookie fixture" on web
  clock data
  answer fetch "http://127.0.0.1:4311/v1/auth/email-otp/verify" method POST with 200 header "set-cookie" "app.session=tok; Path=/; HttpOnly" {"account_id":"a1"}
test "web stream set-cookie fixture" on web
  answer stream "http://127.0.0.1:4311/v1/auth/stream" method POST with 200 header "set-cookie" "s1=a"
    end after 0
test "web with prefer platform ios refuses set-cookie" on web
  prefer platform ios
  answer fetch "http://127.0.0.1:4311/v1/auth/email-otp/verify" method POST with 200 header "set-cookie" "app.session=tok; Path=/; HttpOnly" {"account_id":"a1"}
`);
  return file;
}

linuxHostTest('set-cookie fixtures pass on headless Linux (#3525)', async () => {
  const root = fileURLToPath(new URL('..', import.meta.url));
  const targetDir = process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : resolve(root, 'target');
  mkdirSync(join(root, 'target'), { recursive: true });
  const home = mkdtempSync(join(root, 'target', 'set-cookie-linux-'));
  const crateName = `cookie-${home.split('-').at(-1).toLowerCase()}`;
  const dir = join(home, crateName);
  const prevTarget = process.env.CARGO_TARGET_DIR;
  let linuxBin = '', testFailed = false, cleanError = null;
  try {
    const file = writeSetCookieFixture(dir, crateName);
    const linuxBuild = spawnSync(process.execPath, ['scripts/build-linux.mjs', dir], {
      cwd: root,
      env: { ...process.env, EXACT_APP_DIR: dir, CARGO_TARGET_DIR: targetDir },
      encoding: 'utf8',
      timeout: 300_000,
    });
    expect(linuxBuild.status, linuxBuild.stdout + linuxBuild.stderr).toBe(0);
    linuxBin = linuxBuild.stdout.trim().split('\n').find(l => l.endsWith(`/${crateName}-linux`)) ?? '';

    process.env.CARGO_TARGET_DIR = targetDir;
    const linuxResult = await runTests({ host: 'linux', app: dir, file, atEnd: async (_s, end) => ({ launch: end.launch }) });
    expect([linuxResult.passed, linuxResult.failed, linuxResult.skipped]).toEqual([3, 0, 3]);
    expect(linuxResult.results.slice(0, 3).map(t => t.failures)).toEqual([[], [], []]);
    expect(linuxResult.results.slice(0, 3).map(t => t.end?.error)).toEqual([undefined, undefined, undefined]);
    expect(linuxResult.results.slice(3).map(t => t.skipped)).toEqual(['on web', 'on web', 'on web']);
  } catch (error) {
    testFailed = true;
    throw error;
  } finally {
    if (prevTarget === undefined) delete process.env.CARGO_TARGET_DIR;
    else process.env.CARGO_TARGET_DIR = prevTarget;
    const shells = join(dir, '.exact', 'shells');
    if (existsSync(join(shells, 'Cargo.toml'))) {
      const builtApp = resolveApp(dir, { useOutput: false });
      const cleaned = spawnSync(
        'cargo',
        ['clean', '--offline', ...injectedProfiles(builtApp), '--profile', HOST_DEV, '-p', builtApp.crate('linux')],
        { cwd: builtApp.workspace, env: cargoEnvironment({ ...process.env, CARGO_TARGET_DIR: targetDir }), encoding: 'utf8', timeout: 60_000 },
      );
      if (cleaned.status !== 0) cleanError = new Error(`cargo clean -p ${builtApp.crate('linux')} failed (${cleaned.status}): ${cleaned.stderr || cleaned.stdout}`);
      else if (existsSync(join(targetDir, 'host-dev', 'build', builtApp.crate('linux')))) cleanError = new Error(`cargo clean -p ${builtApp.crate('linux')} left ${join(targetDir, 'host-dev', 'build', builtApp.crate('linux'))}`);
    }
    if (linuxBin) for (const suffix of ['', '.d', '.settings.json']) rmSync(linuxBin + suffix, { force: true });
    rmSync(join(targetDir, 'host-dev', `test.${crateName}.desktop`), { force: true });
    rmSync(join(targetDir, '.exact-crates', crateName), { force: true });
    rmSync(home, { recursive: true, force: true });
    if (cleanError && !testFailed) throw cleanError;
  }
}, 360_000);

engineTest.chromium('set-cookie fixtures are refused on web (#3525)', async () => {
  const root = fileURLToPath(new URL('..', import.meta.url));
  const targetDir = process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : resolve(root, 'target');
  mkdirSync(join(root, 'target'), { recursive: true });
  const dir = mkdtempSync(join(root, 'target', 'set-cookie-web-'));
  const dist = join(dir, 'dist');
  const server = createServer((req, res) => serveBuildTree(dist, req, res));
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  const appOrigin = `http://127.0.0.1:${server.address().port}`;
  try {
    const file = writeSetCookieFixture(dir, 'cookie-web');
    const webBuild = spawnSync(process.execPath, ['host/web-js/build.mjs', 'cookie-web', '--out', dist, '--render', 'none'], {
      cwd: root,
      env: { ...process.env, EXACT_APP_DIR: dir, CARGO_TARGET_DIR: targetDir },
      encoding: 'utf8',
      timeout: 150_000,
    });
    expect(webBuild.status, webBuild.stdout + webBuild.stderr).toBe(0);

    const webResult = await runTests({ host: 'web', app: dir, file, webDist: dist, url: `${appOrigin}/` });
    expect([webResult.passed, webResult.failed, webResult.skipped]).toEqual([0, 4, 2]);
    expect(webResult.results.slice(0, 2).map(t => t.skipped)).toEqual(['on linux', 'on linux']);
    const fetchRefusal = 'answer fetch: set-cookie and set-cookie2 headers cannot be exposed on the web host; scope cookie tests to native hosts';
    const streamRefusal = 'answer stream: set-cookie and set-cookie2 headers cannot be exposed on the web host; scope cookie tests to native hosts';
    expect(webResult.results[2].failures[0]).toContain(fetchRefusal);
    expect(webResult.results[3].failures[0]).toContain(fetchRefusal);
    expect(webResult.results[4].failures[0]).toContain(streamRefusal);
    expect(webResult.results[5].failures[0]).toContain(fetchRefusal);
  } finally {
    server.close();
    rmSync(dir, { recursive: true, force: true });
  }
}, 180_000);

const treeText = async (session, id) => (await session.tree(id, { shallow: true })).nodes[0].props.text;
const insetCSS = session => session.carrier.evaluate("getComputedStyle(document.querySelector('[data-testid=insets]')).paddingTop");

engineTest.chromium.each([
  ['AX states', async drive => {
    const session = await drive();
    const { ax } = await session.tree(null, { ax: true });
    const states = id => ax.elements.find(e => e.testId === id && e.via === 'self')?.states;
    expect({ orientation: states('vol')?.orientation, busy: states('feed')?.busy })
      .toEqual({ orientation: 'vertical', busy: true });
  }],
  ['safe-area insets', async drive => {
    const session = await drive();
    const viewport = (await session.layout()).viewport;
    const edges = '47 0 34 0';
    expect(await treeText(session, 'insets')).toBe('0 0 0 0');
    expect(await session.prefer({ 'safe-area': edges })).toHaveProperty('page.safe-area', edges);
    expect(await insetCSS(session)).toBe('47px');
    expect((await session.layout()).viewport).toEqual(viewport);
    expect(await treeText(session, 'insets')).toBe(edges);
    const fresh = await drive(session.carrier);
    expect(fresh.carrier).toBe(session.carrier);
    expect(await insetCSS(fresh)).toBe('0px');
    expect(await treeText(fresh, 'insets')).toBe('0 0 0 0');
  }],
  ['safe-area refusal before changing the page', async drive => {
    const session = await drive();
    const scroller = "document.querySelector('[data-testid=scroller]')";
    await session.prefer({ 'safe-area': '10 0 0 0' });
    await session.carrier.evaluate(`${scroller}.scrollTop = 250`);
    const read = async () => [await insetCSS(session), await session.carrier.evaluate(`${scroller}.scrollTop`)];
    expect(await read()).toEqual(['10px', 250]);
    const reply = await session.prefer({ 'safe-area': '40000000 0 0 0' }).catch(error => error.message);
    expect(await read()).toEqual(['10px', 250]);
    expect(reply).toMatch(/prefer safe-area.*0 to 10000.*40000000/);
  }],
  ['root-font-size after the resize action', async drive => {
    const session = await drive();
    await session.clock('settle');
    expect(await treeText(session, 'rem-size')).toBe('16');
    await session.prefer({ 'root-font-size': 24 });
    expect(await treeText(session, 'rem-size')).toBe('24');
  }],
])('web driver reports %s', async (_, check) => {
  const root = fileURLToPath(new URL('..', import.meta.url));
  const dir = mkdtempSync(join(root, 'target/web-driver-2781-'));
  const dist = join(dir, 'dist');
  let session;
  try {
    writeFileSync(join(dir, 'app.json'), JSON.stringify({
      name: 'driver-2781',
      app: { id: 'com.exact.test.driver2781', name: 'driver-2781' },
      host: { web: {} },
    }));
    writeFileSync(join(dir, 'app.contract'), `shape Insets
  safeAreaTop: number
  safeAreaRight: number
  safeAreaBottom: number
  safeAreaLeft: number

component App
  resource viewport = exactViewport() as shape Insets
  state remWidth = 0
  action resized(width: number, height: number)
    remWidth = width
  view
    column
      text "40" role="slider" aria-label="Volume" aria-orientation="vertical" aria-valuenow=40 aria-valuemin=0 aria-valuemax=100 tabindex=0 testId="vol"
      column role="feed" aria-label="Events" aria-busy=true testId="feed"
        column role="article" aria-label="One"
          text "One"
      text \`\${viewport.safeAreaTop} \${viewport.safeAreaRight} \${viewport.safeAreaBottom} \${viewport.safeAreaLeft}\` testId="insets" padding-top="env(safe-area-inset-top)"
      scroll testId="scroller" height=100
        box height="calc(600px - env(safe-area-inset-top))"
      box width="1rem" height=1 resize=resized
      text \`\${remWidth}\` testId="rem-size"
`);
    const built = spawnSync(process.execPath, ['host/web/build.mjs', 'driver-2781'], {
      cwd: root,
      env: { ...process.env, EXACT_APP_DIR: dir, EXACT_WEB_DIST: dist },
      encoding: 'utf8',
      timeout: 150_000,
    });
    expect(built.status, built.stdout + built.stderr).toBe(0);
    await check(async reuse => session = await open({ host: 'web', app: dir, webDist: dist, reuse }));
  } finally {
    await session?.close();
    rmSync(dir, { recursive: true, force: true });
  }
}, 180_000);
