import { afterEach, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import * as faultHelpers from './faults.js';
import { fixture as wasmAgentFixture } from './glue-fixture.mjs';
import { stageRuntime } from './tests/stand-ins.mjs';

const ROOT = resolve(import.meta.dir, '../..');
const { faultOp, faultSpecOf, parseFaults } = faultHelpers;
afterEach(() => { delete globalThis.__exactFaults; });

// Wire replies from the runner's source_fault_operation_replies_match_the_wire_snapshots.
const runnerSourceReplies = new Map([
  ['{"failSource":"feedWindow","times":2,"message":"down"}', '{"prefix":"feedWindow","family":"source","message":"down","times":2,"left":2,"hits":0,"armed":true,"failureHits":0}'],
  ['{"answerSource":"feedWindow","value":"ready"}', '{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":true,"failureHits":0,"hasAnswer":true,"answer":"ready"}'],
  ['{"failSource":"feedWindow"}', '{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":true,"failureHits":0}'],
  ['{"passSource":"feedWindow"}', '{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":false,"failureHits":0}'],
]);

async function withFaultAgent(target, run) {
  const saved = new Map(['document', 'location', '__exactLaunchFaults', '__exactSourceTypes', '__exact_gate_decode'].map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]));
  mkdirSync(resolve(ROOT, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(ROOT, 'target/fault-agent-'));
  try {
    let send, direct, drops = 0;
    const runnerRequests = [];
    if (target === 'JS') {
      stageRuntime(dir, ['agent.js'], {
        'navigation.js': { animationClock: '() => ({ register() {}, seek() {} })' },
        'held.js': { Open: 'new Set()' },
        'perf.js': {},
      });
      writeFileSync(resolve(dir, 'names.js'), "export default {}; export const types = {}; export const sourceTypes = { feedWindow: [[], 's'] };");
      writeFileSync(resolve(dir, 'faults.js'), 'export * from ' + JSON.stringify(new URL('./faults.js', import.meta.url).href));
      const { Open } = await import(resolve(dir, 'held.js'));
      Open.add({ ctl: { signal: {}, active: () => true, streamUrl: '/stream', abort: () => { drops++; } } });
      globalThis.document = { querySelector: () => null, querySelectorAll: () => [], addEventListener() {} };
      const exact = { clock: { now: 0 }, After: [], resources: [], commit: fn => fn() };
      const { install } = await import(resolve(dir, 'agent.js'));
      send = async op => { if (!exact.agentSettled) install(exact); return exact.agentSettled(op); };
    } else {
      const f = wasmAgentFixture(), ask = f.ask;
      f.loadAfterPaint = async () => faultHelpers;
      // The runner's routes are observable at the browser-to-wasm boundary.
      f.ask = req => {
        if (req.op !== 'prefer') return ask(req);
        runnerRequests.push(req);
        if ('dropStream' in req.faults) { drops++; return { ops: [] }; }
        const reply = runnerSourceReplies.get(JSON.stringify(req.faults));
        if (reply === undefined) throw new Error('unexpected runner fault request');
        return JSON.parse(`{"faults":[${reply}],"generation":1,"epoch":1,"incarnation":1,"clock":0}`);
      };
      direct = faults => f.exact.agent({ op: 'prefer', faults });
      send = op => f.exact.agentSettled(op);
    }
    await run({ prefer: faults => send({ op: 'prefer', faults }), direct, drops: () => drops, runnerRequests });
  } finally {
    for (const [key, desc] of saved) {
      if (desc) Object.defineProperty(globalThis, key, desc);
      else delete globalThis[key];
    }
    rmSync(dir, { recursive: true, force: true });
  }
}

const faultResponse = { status: 201, headers: {}, body: 'ok' };
const faultStream = { status: 200, headers: {}, mode: 'events', steps: [{ kind: 'end', afterMs: 2 }] };
const knownFaultOps = [
  [{}, {}],
  [{ fail: '/fetch', times: 2 }],
  [{ answer: '/fetch', method: 'post', response: faultResponse }],
  [{ pass: '/fetch' }, { fail: '/fetch' }],
  [{ hold: '/fetch', method: 'post' }],
  [{ release: '/fetch', method: 'post' }, { hold: '/fetch', method: 'post' }],
  [{ answerStream: '/stream', method: 'post', stream: faultStream }],
  [{ passStream: '/stream' }, { answerStream: '/stream', stream: faultStream }],
  [{ failSource: 'feedWindow', times: 2, message: 'down' }],
  [{ answerSource: 'feedWindow', value: 'ready' }],
  [{ passSource: 'feedWindow' }, { failSource: 'feedWindow' }],
  [{ dropStream: '/stream' }],
];

test('known web fault operations and launch entries retain their wire representation', async () => {
  const results = [];
  for (const target of ['JS', 'wasm']) {
    await withFaultAgent(target, async ({ prefer }) => {
      for (const [op, setup] of knownFaultOps) {
        delete globalThis.__exactFaults;
        if (setup) await prefer(setup);
        results.push(JSON.stringify(await prefer(op)));
      }
    });
  }
  const entries = [
    { prefix: '/fail' },
    { family: 'fetch', prefix: '/answer', method: 'POST', response: faultResponse },
    { family: 'hold', prefix: '/hold', method: 'POST' },
    { family: 'stream', prefix: '/stream', stream: faultStream },
    { family: 'source', prefix: 'brokenSource', message: 'down' },
    { family: 'source', prefix: 'feedWindow', hasAnswer: true, answer: 'ready' },
  ].map(f => ({ times: null, left: null, hits: 1, armed: true, ...f }));
  const spec = faultSpecOf(entries);
  expect(results.join('\n')).toMatchInlineSnapshot(`
    "{"clock":0,"incarnation":1,"faults":[]}
    {"clock":0,"incarnation":1,"faults":[{"prefix":"/fetch","times":2,"left":2,"hits":0,"failureHits":0,"armed":true}]}
    {"clock":0,"incarnation":1,"faults":[{"prefix":"/fetch","method":"POST","times":null,"left":null,"hits":0,"failureHits":0,"armed":true,"response":{"status":201,"headers":{},"body":"ok"}}]}
    {"clock":0,"incarnation":1,"faults":[{"prefix":"/fetch","times":null,"left":null,"hits":0,"failureHits":0,"armed":false}]}
    {"clock":0,"incarnation":1,"faults":[{"family":"hold","prefix":"/fetch","method":"POST","times":null,"left":null,"hits":0,"failureHits":0,"armed":true,"parked":0}]}
    {"clock":0,"incarnation":1,"faults":[{"family":"hold","prefix":"/fetch","method":"POST","times":null,"left":null,"hits":0,"failureHits":0,"armed":false,"parked":0}]}
    {"clock":0,"incarnation":1,"faults":[{"family":"stream","prefix":"/stream","method":"POST","times":null,"left":null,"hits":0,"failureHits":0,"armed":true,"stream":{"status":200,"headers":{"content-type":"text/event-stream"},"mode":"events","steps":[{"kind":"end","afterMs":2}]}}]}
    {"clock":0,"incarnation":1,"faults":[{"family":"stream","prefix":"/stream","times":null,"left":null,"hits":0,"failureHits":0,"armed":false,"stream":{"status":200,"headers":{"content-type":"text/event-stream"},"mode":"events","steps":[{"kind":"end","afterMs":2}]}}]}
    {"clock":0,"incarnation":1,"faults":[{"family":"source","prefix":"feedWindow","message":"down","times":2,"left":2,"hits":0,"failureHits":0,"armed":true}]}
    {"clock":0,"incarnation":1,"faults":[{"family":"source","prefix":"feedWindow","hasAnswer":true,"answer":"ready","times":null,"left":null,"hits":0,"failureHits":0,"armed":true}]}
    {"clock":0,"incarnation":1,"faults":[{"family":"source","prefix":"feedWindow","times":null,"left":null,"hits":0,"failureHits":0,"armed":false}]}
    {"clock":0,"incarnation":1,"dropped":true}
    {"faults":[],"epoch":2,"incarnation":1,"clock":0}
    {"faults":[{"prefix":"/fetch","times":2,"left":2,"hits":0,"failureHits":0,"armed":true}],"epoch":2,"incarnation":1,"clock":0}
    {"faults":[{"prefix":"/fetch","method":"POST","times":null,"left":null,"hits":0,"failureHits":0,"armed":true,"response":{"status":201,"headers":{},"body":"ok"}}],"epoch":2,"incarnation":1,"clock":0}
    {"faults":[{"prefix":"/fetch","times":null,"left":null,"hits":0,"failureHits":0,"armed":false}],"epoch":2,"incarnation":1,"clock":0}
    {"error":"hold fetch / release fetch is not supported on the wasm web host; use the JS web host or a native host","epoch":2,"incarnation":1,"clock":0}
    {"error":"hold fetch / release fetch is not supported on the wasm web host; use the JS web host or a native host","epoch":2,"incarnation":1,"clock":0}
    {"faults":[{"family":"stream","prefix":"/stream","method":"POST","times":null,"left":null,"hits":0,"failureHits":0,"armed":true,"stream":{"status":200,"headers":{"content-type":"text/event-stream"},"mode":"events","steps":[{"kind":"end","afterMs":2}]}}],"epoch":2,"incarnation":1,"clock":0}
    {"faults":[{"family":"stream","prefix":"/stream","times":null,"left":null,"hits":0,"failureHits":0,"armed":false,"stream":{"status":200,"headers":{"content-type":"text/event-stream"},"mode":"events","steps":[{"kind":"end","afterMs":2}]}}],"epoch":2,"incarnation":1,"clock":0}
    {"faults":[{"prefix":"feedWindow","family":"source","message":"down","times":2,"left":2,"hits":0,"armed":true,"failureHits":0}],"generation":1,"epoch":1,"incarnation":1,"clock":0}
    {"faults":[{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":true,"failureHits":0,"hasAnswer":true,"answer":"ready"}],"generation":1,"epoch":1,"incarnation":1,"clock":0}
    {"faults":[{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":false,"failureHits":0}],"generation":1,"epoch":1,"incarnation":1,"clock":0}
    {"dropped":true,"epoch":2,"incarnation":1,"clock":0}"
  `);
  expect(spec).toMatchInlineSnapshot(`
    "/fail	-	-	1	1		1
    /answer	-	-	1	1	{"status":201,"headers":{},"body":"ok"}	0	POST
    /hold	-	-	1	1	{"hold":true}	0	POST
    /stream	-	-	1	1	{"stream":{"status":200,"headers":{},"mode":"events","steps":[{"kind":"end","afterMs":2}]}}	0
    brokenSource	-	-	1	1	{"source":true,"message":"down"}	1
    feedWindow	-	-	1	1	{"source":true,"answer":"ready"}	0"
  `);
  expect(JSON.stringify(parseFaults(spec))).toMatchInlineSnapshot(`"[{"prefix":"/fail","times":null,"left":null,"hits":1,"failureHits":1,"armed":true},{"prefix":"/answer","method":"POST","times":null,"left":null,"hits":1,"failureHits":0,"armed":true,"response":{"status":201,"headers":{},"body":"ok"}},{"family":"hold","prefix":"/hold","method":"POST","times":null,"left":null,"hits":1,"failureHits":0,"armed":true},{"family":"stream","prefix":"/stream","times":null,"left":null,"hits":1,"failureHits":0,"armed":true,"stream":{"status":200,"headers":{"content-type":"text/event-stream"},"mode":"events","steps":[{"kind":"end","afterMs":2}]}},{"family":"source","prefix":"brokenSource","message":"down","times":null,"left":null,"hits":1,"failureHits":1,"armed":true},{"family":"source","prefix":"feedWindow","hasAnswer":true,"answer":"ready","times":null,"left":null,"hits":1,"failureHits":0,"armed":true}]"`);
});

test.each(['JS', 'wasm'])('%s fault operations refuse unknown keys before applying any known key', async target => {
  await withFaultAgent(target, async ({ prefer, drops, runnerRequests }) => {
    const before = await prefer({ fail: '/original', times: 2 });
    for (const [key, entry, known] of [
      ['holdSource', 'feedWindow', {}],
      ['releaseSource', 'feedWindow', {}],
      ['anwser', '/new', {}],
      ['holdSource', 'feedWindow', { pass: '/original' }],
      ['releaseSource', 'feedWindow', { failSource: 'feedWindow' }],
      ['anwser', '/new', { dropStream: '/stream' }],
    ]) {
      const reply = await prefer({ ...known, [key]: entry });
      expect(reply.error).toBe(`fault operation \`${key}\` is unavailable on the web`);
      expect(JSON.stringify(await prefer({}))).toBe(JSON.stringify(before));
      expect(drops()).toBe(0);
      expect(runnerRequests).toEqual([]);
    }
  });
});

test.each(['JS', 'wasm'])('%s carries delimiter-bearing fetch failure prefixes across reload', async target => {
  const { faultSpec } = await import('../../scripts/agent-launch-facts.mjs');
  await withFaultAgent(target, async ({ prefer }) => {
    for (const prefix of ['/feed\rcursor', '/feed\tsegment', '/feed\nsegment', '/feed\r\nsegment']) {
      delete globalThis.__exactFaults;
      const armed = await prefer({ fail: prefix, times: 2 });
      expect(armed.faults).toEqual([{ prefix, times: 2, left: 2, hits: 0, failureHits: 0, armed: true }]);
      const spec = faultSpecOf(armed.faults);
      if (prefix === '/feed\rcursor') expect(spec).toBe('/feed\rcursor\t2\t2\t0\t1\t\t0');
      expect(parseFaults(faultSpec(spec))).toEqual(armed.faults);
    }
    expect(() => parseFaults('/feed\t-\t-\t0\t1\t{"prefix":true}\t0')).toThrow(/^fault entry kind `prefix` is unavailable$/);
    expect(() => faultSpec('/feed\t-\t-\t0\t1\t{"prefix":true}\t0')).toThrow(/^fault entry kind `prefix` is unavailable$/);
    expect(() => parseFaults('\t-\t-\t0\t1\t{"prefix":"/feed\\tsegment","sourceHold":true}\t0')).toThrow(/^fault entry kind `sourceHold` is unavailable$/);
    for (const nonDelimiter of ['\t-\t-\t0\t1\t{"prefix":"/api"}\t0', '\t-\t-\t0\t1\t{"prefix":"/feed\\rcursor"}\t0']) {
      expect(() => parseFaults(nonDelimiter)).toThrow('fail fetch: each line names a non-empty prefix');
      expect(() => faultSpec(nonDelimiter)).toThrow('fail fetch: each fault names a non-empty URL prefix');
    }
  });
});

test('escaped-prefix fault tables reserve hit-count growth within the 64 KiB budget', async () => {
  const { faultSpec } = await import('../../scripts/agent-launch-facts.mjs');
  const second = { prefix: 'https://example.test/', times: null, left: null, hits: 0, failureHits: 0, armed: true };
  const baseBytes = new TextEncoder().encode(faultSpecOf([
    { prefix: '/a\t', times: null, left: null, hits: 0, failureHits: 0, armed: true },
    second,
  ])).length;
  const fullPrefix = '/a\t' + 'b'.repeat(65536 - baseBytes);
  const fullSpec = faultSpecOf([{ prefix: fullPrefix, times: null, left: null, hits: 0, failureHits: 0, armed: true }, second]);
  expect(new TextEncoder().encode(fullSpec).length).toBe(65536);
  expect(() => parseFaults(fullSpec)).toThrow('answer fetch: launch fixtures exceed 64 KiB');
  expect(() => faultSpec(fullSpec)).toThrow('answer fetch: launch fixtures exceed 64 KiB');
  const before = faultOp({ fail: second.prefix });
  expect(faultOp({ fail: fullPrefix })).toEqual({ malformed: true, error: 'answer fetch: launch fixtures exceed 64 KiB' });
  expect(faultOp({})).toEqual(before);

  delete globalThis.__exactFaults;
  // Two zero-hit rows reserve 36 growth bytes plus 1 trailing newline byte.
  const fitPrefix = '/a\t' + 'b'.repeat(65536 - baseBytes - 37);
  expect(faultOp({ fail: fitPrefix }).error).toBeUndefined();
  const armed = faultOp({ fail: second.prefix });
  expect(armed.error).toBeUndefined();
  const carried = parseFaults(faultSpec(faultSpecOf(armed.faults)));
  carried[1].hits = 10;
  carried[1].failureHits = 10;
  expect(parseFaults(faultSpec(faultSpecOf(carried)))).toEqual(carried);
});

test('the ready wasm agent replies synchronously to runner, unsupported hold and unknown fault operations', async () => {
  await withFaultAgent('wasm', async ({ direct }) => {
    for (const [op] of knownFaultOps.slice(8)) {
      expect(direct(op)).toMatchObject('dropStream' in op ? { dropped: true } : { faults: expect.any(Array) });
    }
    for (const faults of [{ hold: '/feed' }, { release: '/feed' }]) {
      expect(direct(faults).error).toBe('hold fetch / release fetch is not supported on the wasm web host; use the JS web host or a native host');
    }
    const unknown = direct({ holdSource: 'feedWindow' });
    expect(unknown?.then).toBeUndefined();
    expect(unknown).toEqual({
      error: 'fault operation `holdSource` is unavailable on the web',
      epoch: 2,
      incarnation: 1,
      clock: 0,
    });
  });
});

test('launch validates payload keys before selecting the existing fixture kind', async () => {
  const { launchFacts } = await import('../../scripts/agent-launch-facts.mjs');
  const { open } = await import('../../scripts/agent-session.mjs');
  const line = obj => '/feed\t-\t-\t0\t1\t' + JSON.stringify(obj);
  const unknown = line({ message: 'waiting', sourceHold: true });
  await expect(open({ host: 'ios', failFetch: unknown })).rejects.toThrow(/^fault entry kind `sourceHold` is unavailable$/);
  const spec = line({ ...faultResponse, source: false });
  expect(parseFaults(spec)).toEqual(parseFaults(line(faultResponse)));
  expect(launchFacts({ failFetch: spec, platform: 'ios' }).failFetch).toBe(spec);
});

test('set-cookie fixtures are accepted on native hosts and refused on the web (#3525)', async () => {
  const { DRIVEN_NATIVE_HOSTS, agentPage, faultSpec, launchFacts, withFaults } = await import('../../scripts/agent-launch-facts.mjs');
  const { open } = await import('../../scripts/agent-session.mjs');
  const fetchCookie = faultSpecOf([{
    prefix: 'http://127.0.0.1:4311/v1/auth/email-otp/verify',
    method: 'POST',
    hits: 0,
    armed: true,
    response: { status: 200, headers: { 'set-cookie': 'app.session=tok; Path=/; HttpOnly', 'content-type': 'application/json' }, body: '{"account_id":"a1"}' },
  }]);
  const fetchCookiePairs = faultSpecOf([{
    prefix: 'http://127.0.0.1:4311/v1/auth/multi',
    method: 'POST',
    hits: 0,
    armed: true,
    response: { status: 200, headers: [['set-cookie', 'sid=1; HttpOnly'], ['set-cookie', 'csrf=2'], ['set-cookie2', 'old=3']], body: '{}' },
  }]);
  const streamCookie = faultSpecOf([{
    family: 'stream',
    prefix: 'http://127.0.0.1:4311/v1/auth/stream',
    method: 'POST',
    hits: 0,
    armed: true,
    stream: { status: 200, headers: [['set-cookie', 's1=a'], ['set-cookie2', 's2=b']], mode: 'events', steps: [{ kind: 'end', afterMs: 0 }] },
  }]);
  const badCookieValue = faultSpecOf([{
    prefix: 'http://127.0.0.1:4311/v1/auth/bad',
    hits: 0,
    armed: true,
    response: { status: 200, headers: { 'set-cookie': 'sid=1\r\nEvil: 1' }, body: '' },
  }]);
  const fetchRefusal = 'answer fetch: set-cookie and set-cookie2 headers cannot be exposed on the web host; scope cookie tests to native hosts';
  const streamRefusal = 'answer stream: set-cookie and set-cookie2 headers cannot be exposed on the web host; scope cookie tests to native hosts';

  const nativeHosts = ['android', 'host', 'host-ios', 'ios', 'linux', 'mac', 'macos', 'windows'];
  expect([...DRIVEN_NATIVE_HOSTS].sort()).toEqual(nativeHosts);
  for (const host of nativeHosts) {
    for (const spec of [fetchCookie, fetchCookiePairs, streamCookie]) {
      expect(faultSpec(spec, host)).toBe(spec);
      expect(launchFacts({ failFetch: spec }, host).failFetch).toBe(spec);
    }
    expect(() => faultSpec(badCookieValue, host)).toThrow('answer fetch: invalid header name or value');
  }

  for (const [spec, message] of [[fetchCookie, fetchRefusal], [fetchCookiePairs, fetchRefusal], [streamCookie, streamRefusal]]) {
    expect(() => parseFaults(spec)).toThrow(message);
    expect(() => faultSpec(spec)).toThrow(message);
    expect(() => faultSpec(spec, 'web')).toThrow(message);
    expect(() => faultSpec(spec, 'tvos')).toThrow(message);
    expect(() => faultSpec(spec, 'unknown-host')).toThrow(message);
    expect(() => launchFacts({ failFetch: spec })).toThrow(message);
    expect(() => launchFacts({ failFetch: spec, platform: 'ios' }, 'web')).toThrow(message);
    expect(() => withFaults('http://127.0.0.1:9/?agent=1', spec)).toThrow(message);
    expect(() => agentPage(new URL('http://127.0.0.1:9/'), { facts: launchFacts({ failFetch: spec }, 'ios'), env: {} })).toThrow(message);
    await expect(open({ host: 'web', failFetch: spec })).rejects.toThrow(message);
    await expect(open({ host: 'tvos', failFetch: spec })).rejects.toThrow(message);
  }
});

test('unknown fault entries are refused during launch and reload without changing the table', async () => {
  const { faultSpec } = await import('../../scripts/agent-launch-facts.mjs');
  const before = faultOp({ fail: '/original', times: 2 });
  const spec = faultSpecOf(before.faults);
  const unknownLaunch = spec + '\n/feed\t-\t-\t0\t1\t{"sourceHold":true}\t0';
  const mixedLaunch = unknownLaunch.replace('{"sourceHold":true}', '{"source":true,"sourceHold":true}');
  const unknownCarry = [...before.faults, { ...before.faults[0], family: 'sourceHold' }];
  for (const use of [() => parseFaults(unknownLaunch), () => parseFaults(mixedLaunch), () => faultSpec(unknownLaunch), () => faultSpecOf(unknownCarry)]) {
    expect(use).toThrow(/^fault entry kind `sourceHold` is unavailable$/);
    expect(faultOp({})).toEqual(before);
  }
});

test.each(['JS', 'wasm'])('%s reload refuses an unknown carried entry before resetting the page', async target => {
  const { reloadWeb } = await import('../../scripts/agent-test.mjs');
  await withFaultAgent(target, async ({ prefer }) => {
    const before = await prefer({ fail: '/original', times: 2 });
    for (const fields of [{ family: 'sourceHold' }, { sourceHold: true }]) {
      const faults = [...before.faults, { prefix: 'feedWindow', hits: 0, armed: true, ...fields }];
      let resets = 0;
      await expect(reloadWeb({
        host: 'web', state: async () => ({ faults }), carrier: { reset: async () => { resets++; } },
      })).rejects.toThrow(/^fault entry kind `sourceHold` is unavailable$/);
      expect(resets).toBe(0);
      expect(await prefer({})).toEqual(before);
    }
  });
});

test('the JS agent refuses an unknown launch fault on startup', async () => {
  await withFaultAgent('JS', async ({ prefer }) => {
    globalThis.location = new URL('https://fixture.invalid/?agent=1&failFetch=1');
    globalThis.__exactLaunchFaults = '/feed\t-\t-\t0\t1\t{"sourceHold":true}\t0';
    await expect(prefer({})).rejects.toThrow('fault entry kind `sourceHold` is unavailable on the web');
    expect(globalThis.__exactFaults).toBeUndefined();
  });
});

test('a JS development render refuses unknown launch entries directly and over HTTP', async () => {
  const { pageServer, renderer, sitePages } = await import('../web-js/render.mjs');
  const { serveBuildTree } = await import('./serve.mjs');
  mkdirSync(resolve(ROOT, 'target'), { recursive: true });
  const dist = mkdtempSync(resolve(ROOT, 'target/fault-render-'));
  const pages = sitePages(dist);
  const server = createServer((req, res) => serveBuildTree(dist, req, res, { pages }));
  try {
    mkdirSync(resolve(dist, '.gen'));
    writeFileSync(resolve(dist, '.gen/server.js'), "globalThis.__start = async () => ({ activate: 'eager', installed: globalThis.__exactLaunchFaults ?? null });");
    writeFileSync(resolve(dist, '.gen/page-style.json'), '[]');
    writeFileSync(resolve(dist, 'shell.html'), '<html><head><title>Test</title><meta name="viewport" content="width=device-width">\n</head><body><div id="exact-root"></div><script type="module" data-entry src="app.js"></script></body></html>');
    writeFileSync(resolve(dist, 'app.version.json'), '{"production":false}');
    writeFileSync(resolve(dist, 'routes.json'), JSON.stringify({ routes: [{ pattern: '/', render: 'request' }] }));
    const spec = '/feed\t-\t-\t0\t1\t{"<b>sourceHold</b>":true}';
    const crlfUnknown = '/feed\t-\t-\t0\t1\t{"sourceHold":true}\t0\tGET\r\n';
    const crlfKnown = '/feed\t-\t-\t0\t1\t{"status":200,"headers":{},"body":"ok"}\t0\tGET\r\n';
    expect(() => parseFaults(crlfUnknown)).toThrow(/^fault entry kind `sourceHold` is unavailable$/);
    expect(() => parseFaults(crlfKnown)).toThrow('answer fetch: method must be an HTTP token');
    await expect(renderer(dist).begin('/', undefined, spec).then(page => {
      page.dispose();
    })).rejects.toThrow(/^fault entry kind `<b>sourceHold<\/b>` is unavailable$/);
    let customCalls = 0;
    const customPage = pageServer(dist, {
      production: false,
      async begin() {
        customCalls++;
        throw new Error('custom renderer must not be called for invalid faults');
      },
    }, () => {});
    const customPayload = Buffer.from('/feed\t-\t-\t0\t1\t{"sourceHold":true}\t0').toString('base64');
    const customReply = await customPage('/?agent=1&failFetch=1', name => name === 'x-exact-faults' ? customPayload : undefined);
    expect(customCalls).toBe(0);
    expect(customReply.status).toBe(400);
    expect(customReply.headers['content-type']).toBe('text/plain; charset=utf-8');
    expect(customReply.body).toBe('fault entry kind `sourceHold` is unavailable on the web\n');
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    for (const [body, expectedStatus, expectedType, expectedText] of [
      [spec, 400, 'text/plain; charset=utf-8', 'fault entry kind `<b>sourceHold</b>` is unavailable on the web\n'],
      [crlfUnknown, 400, 'text/plain; charset=utf-8', 'fault entry kind `sourceHold` is unavailable on the web\n'],
      [crlfKnown, 400, 'text/html; charset=utf-8', 'Invalid fetch fixtures.\n'],
    ]) {
      const reply = await fetch(`http://127.0.0.1:${server.address().port}/?agent=1&failFetch=1`, {
        headers: { accept: 'text/html', 'x-exact-faults': Buffer.from(body).toString('base64') },
      });
      expect(reply.status).toBe(expectedStatus);
      expect(reply.headers.get('content-type')).toBe(expectedType);
      expect(await reply.text()).toBe(expectedText);
    }
    // Direct production renders ignore launch faults instead of validating or installing them.
    writeFileSync(resolve(dist, 'app.version.json'), '{"production":true}');
    for (const ignored of ['/feed\t-\t-\t0\t1\t{"status":99}', spec]) {
      const begun = await renderer(dist).begin('/', undefined, ignored);
      try { expect(begun.installed).toBeNull(); }
      finally { begun.dispose(); }
    }
  } finally {
    await new Promise(ok => server.close(ok));
    rmSync(dist, { recursive: true, force: true });
  }
});
