import { hostFixtureFile } from '../web/tests/glue-fixture.mjs';
import { test, expect } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
import { webCompiler } from './module.mjs';
import { runtimeSource, stageHostHelpers } from '../web/tests/stand-ins.mjs';

// An aborted fetch on the JS target rejects with its signal's reason, as Fetch and the native prelude do (js/tests/it/
// abort.rs): an `AbortError` for a bare `abort()`, the very value for `abort(reason)`, and a `TimeoutError` for an
// `AbortSignal.timeout`. An `exactTimeout` still fails as the `FetchError` of kind `Timeout` it always was. Each runs
// the real admission.js (`fetchWith`) against a server that holds every request, aborted once the request is there.
const ROOT = resolve(import.meta.dir, '../..');

test('an aborted fetch rejects with its signal\'s reason; an exactTimeout is still a Timeout', async () => {
  const { cmd, pre, env: toolEnv } = webCompiler();
  if (cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const arrived = [];
  const server = Bun.serve({ hostname: '127.0.0.1', port: 0, idleTimeout: 0, fetch: () => {
    let wake;
    const held = new Promise(resolve => { wake = resolve; });
    arrived.push(wake);
    return held.then(() => new Response('late'));
  } });
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-abort-reason-'));
  try {
    const scratch = resolve(dir, 'grants.txt');
    writeFileSync(scratch, `net.fetch ${server.url.origin}`);
    const run = spawnSync(cmd, [...pre, 'normalize-grants', scratch], { env: toolEnv, cwd: ROOT, encoding: 'utf8' });
    expect(run.status).toBe(0);
    writeFileSync(resolve(dir, 'admission.js'), readFileSync(resolve(ROOT, 'host/web-js/admission.js'), 'utf8').replace(/'\.\.\/web\/([a-z-]+\.js)'/g, "'./$1'"));
    stageHostHelpers(dir);
    for (const name of ['grant-admission.js', 'faults.js', 'address-space.js', 'navigation.js']) writeFileSync(resolve(dir, name), hostFixtureFile(resolve(ROOT, 'host/web', name)));
    // Data code's fetch over it, with the same grants
    writeFileSync(resolve(dir, 'rt-link.js'), runtimeSource('rt-link.js'));
    writeFileSync(resolve(dir, 'ts-fetch.js'), runtimeSource('ts-fetch.js'));
    writeFileSync(resolve(dir, 'admission-data.js'), `import { createGrantSet } from './admission.js'; export const tsGrantSet = createGrantSet(${run.stdout});\n`);
    const { createGrantSet, fetchWith, FetchError } = await import(resolve(dir, 'admission.js'));
    const set = createGrantSet(JSON.parse(run.stdout));
    // The rejection of a fetch made with `init`. With `abort`, it is called once the request has arrived (or the fetch
    // has already settled, which the assertions then catch), within a bound; a timeout's fetch is simply awaited.
    const rejection = async (init, abort, decided = false, expires = null) => {
      const before = arrived.length;
      let settled = false;
      const fetched = fetchWith(set, `${server.url.origin}/held`, init, expires, undefined, undefined, 'app', decided).then(() => null, e => e).finally(() => { settled = true; });
      if (abort) {
        const bound = performance.now() + 10_000;
        while (arrived.length === before && !settled) {
          if (performance.now() > bound) throw new Error('the request never reached the server');
          await Bun.sleep(5);
        }
        abort();
      }
      return await fetched;
    };
    const bare = new AbortController();
    const plain = await rejection({ signal: bare.signal }, () => bare.abort());
    expect(plain).toBe(bare.signal.reason);
    expect(plain.name).toBe('AbortError');
    const given = new AbortController(), reason = new Error('by the app');
    expect(await rejection({ signal: given.signal }, () => given.abort(reason))).toBe(reason);
    const timed = AbortSignal.timeout(30);
    const late = await rejection({ signal: timed });
    expect(late).toBe(timed.reason);
    expect(late.name).toBe('TimeoutError');
    const deadline = await rejection({ exactTimeout: 30 });
    expect(deadline).toBeInstanceOf(FetchError);
    expect([deadline.kind, deadline.message]).toEqual(['Timeout', 'the request timed out after 30 ms']);
    // File work spends part of the timeout before sending; the error names the timeout the caller set
    const remaining = await rejection({ exactTimeout: 30 }, undefined, true, { at: performance.now() + 30, ms: 300 });
    expect([remaining.kind, remaining.message]).toEqual(['Timeout', 'the request timed out after 300 ms']);
    // With the app's own signal too, a deadline that ends it first is still the Timeout.
    const beside = new AbortController();
    const first = await rejection({ signal: beside.signal, exactTimeout: 30 });
    expect([first.name, first.kind]).toEqual(['FetchError', 'Timeout']);
    // The request arms the deadline its `AbortSignal.timeout` gives it (ts-fetch.js) with the signal it reads, reading
    // it once, and ends the deadline when it is done (LLP 1146 §2.1).
    const { signalDeadline } = await import(resolve(dir, 'admission.js'));
    const seen = [], carried = new AbortController();
    let reads = 0, armedWith;
    signalDeadline.arm = signal => { armedWith = signal; seen.push('armed'); return { cancel: () => seen.push('ended'), overdue() {} }; };
    const read = await rejection({ get signal() { reads++; return carried.signal; } }, () => carried.abort());
    expect([read, seen, reads, armedWith === carried.signal]).toEqual([carried.signal.reason, ['armed', 'ended'], 1, true]);
    // An inherited signal is the request's too, as `fetch` reads its init's members
    const inherited = new AbortController();
    seen.length = 0;
    expect(await rejection(Object.create({ signal: inherited.signal }), () => inherited.abort())).toBe(inherited.signal.reason);
    expect([seen, armedWith === inherited.signal]).toEqual([['armed', 'ended'], true]);
    // A body file's request, its deadline decided before its file work (`decided`), is not armed again
    const filed = new AbortController();
    seen.length = 0;
    expect(await rejection({ signal: filed.signal }, () => filed.abort(), true)).toBe(filed.signal.reason);
    expect(seen).toEqual([]);
    // Data code's fetch, ts-fetch.js over this admission.js: beside an `exactTimeout` as long, the signal's deadline is
    // the request's, and beside an earlier one it is not, as natively (js/tests/it/timers.rs, "equal").
    const tsf = await import(resolve(dir, 'ts-fetch.js'));
    tsf.answering.page = { clock: { now: 0, timers: [], agent: true }, journal: [], drive() {}, time() {} };
    tsf.answering.call = {};
    const tied = tsf.AbortSignal.timeout(30), longer = tsf.AbortSignal.timeout(60_000);
    tsf.answering.call = null;
    const fetched = init => tsf.fetch(`${server.url.origin}/held`, init).then(() => null, e => e);
    const equal = await fetched({ signal: tied, exactTimeout: 30 });
    expect([equal, equal.name, tied.aborted]).toEqual([tied.reason, 'TimeoutError', true]);
    const earlier = await fetched({ signal: longer, exactTimeout: 30 });
    expect([earlier.kind, longer.aborted]).toEqual(['Timeout', false]);
    // A `Request`'s own signal is the browser's, made to follow the one it was given, so no timeout is known for it: the
    // request's `exactTimeout` stands (native data code has no `Request`). Bun's Request keeps the signal it is given,
    // so the one here follows the timeout as a browser's does, through the platform's own `AbortSignal.any`.
    tsf.answering.call = {};
    const followed = tsf.AbortSignal.timeout(30);
    tsf.answering.call = null;
    const following = new Request(`${server.url.origin}/held`, { signal: AbortSignal.any([followed]) });
    const requested = await tsf.fetch(following, { exactTimeout: 60 }).then(() => null, e => e);
    expect([requested.kind, followed.aborted]).toEqual(['Timeout', false]);
  } finally {
    for (const wake of arrived) wake();
    server.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
}, 60_000);

test('preload and prefetch validate options and leave web requests as written', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-preload-option-'));
  const sent = [], before = globalThis.fetch;
  // Its response names the URL it came from, as the browser's does; admission refuses one that names none.
  globalThis.fetch = async (url, init) => { const request = new Request(url, init); sent.push([request.url, request]); return Object.defineProperty(new Response('reply'), 'url', { value: request.url }); };
  try {
    writeFileSync(resolve(dir, 'admission.js'), readFileSync(resolve(ROOT, 'host/web-js/admission.js'), 'utf8').replace(/'\.\.\/web\/([a-z-]+\.js)'/g, "'./$1'"));
    stageHostHelpers(dir);
    for (const name of ['grant-admission.js', 'faults.js', 'navigation.js', 'address-space.js']) writeFileSync(resolve(dir, name), hostFixtureFile(resolve(ROOT, 'host/web', name)));
    writeFileSync(resolve(dir, 'rt-link.js'), runtimeSource('rt-link.js'));
    writeFileSync(resolve(dir, 'ts-fetch.js'), runtimeSource('ts-fetch.js'));
    const { cmd, pre, env: toolEnv } = webCompiler(), grants = resolve(dir, 'grants.txt');
    if (cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
    writeFileSync(grants, 'net.fetch https://api.example');
    const normalized = spawnSync(cmd, [...pre, 'normalize-grants', grants], { env: toolEnv, cwd: ROOT, encoding: 'utf8' });
    expect(normalized.status).toBe(0);
    writeFileSync(resolve(dir, 'admission-data.js'), `import {createGrantSet} from './admission.js';export const tsGrantSet=createGrantSet(${normalized.stdout});`);
    const { fetch: appFetch } = await import(pathToFileURL(resolve(dir, 'ts-fetch.js')).href);
    for (const name of ['feed', 'a', 'feed-2']) {
      let reads = 0;
      const options = { method: 'POST', headers: { 'X-Trace': 'new' }, body: 'new', get exactPreload() { reads++; return name; } };
      expect(await (await appFetch('https://api.example/feed', options)).text()).toBe('reply');
      expect(reads).toBe(1);
      const [url, init] = sent.at(-1);
      expect([url, init.method, init.headers.get('x-trace'), await init.text(), init.exactPreload]).toEqual(['https://api.example/feed', 'POST', 'new', 'new', undefined]);
    }
    for (const name of ['', 'Feed', '2feed', 'feed_name', 'feed.name', 'feed\n', 'fée', 7, null]) {
      await expect(appFetch('https://api.example/feed', { exactPreload: name })).rejects.toThrow('exactPreload must match');
    }
    expect(sent).toHaveLength(3);
    for (const prefetch of [true, false]) {
      let reads = 0;
      for (let i = 0; i < 2; i++) {
        expect(await (await appFetch('https://api.example/feed', { get exactPrefetch() { reads++; return prefetch; } })).text()).toBe('reply');
        expect(sent.at(-1)[1].exactPrefetch).toBeUndefined();
      }
      expect(reads).toBe(2);
    }
    const count = sent.length;
    for (const value of [null, 7, 'true']) await expect(appFetch('https://api.example/feed', { exactPrefetch: value })).rejects.toThrow('exactPrefetch is true or false');
    for (const option of [{ exactStream() {} }, { exactBodyFrom: 'app:/data/a', method: 'POST' }, { exactBodyTo: 'app:/data/a' }, { exactIndependentHttp: { maxResponseBytes: 1024 } }])
      await expect(appFetch('https://api.example/feed', { exactPrefetch: true, ...option })).rejects.toThrow('exactPrefetch requires a plain HTTP read');
    const { answering } = await import(pathToFileURL(resolve(dir, 'ts-fetch.js')).href);
    answering.call = { mutation: true };
    await expect(appFetch('https://api.example/feed', { exactPrefetch: true })).rejects.toThrow('exactPrefetch requires a plain HTTP read');
    answering.call = null;
    await expect(appFetch('https://api.example/feed', { get exactPrefetch() { throw new Error('prefetch getter'); } })).rejects.toThrow('prefetch getter');
    expect(sent).toHaveLength(count);
    await expect(appFetch('https://api.example/feed', { get exactPreload() { throw new Error('preload getter'); } })).rejects.toThrow('preload getter');
  } finally { globalThis.fetch = before; rmSync(dir, { recursive: true, force: true }); }
});
