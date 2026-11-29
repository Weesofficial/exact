import { rt } from './rt-link.js';
import { bundledAsset, admittingGrant, admitsFetchHop, isSelfGrant, sameOriginRequest, selfWithoutPage, admitsNetwork, admitsSecret, coversPath, createGrantSet, grantError, grantWords, hasGrant, rawGrantText, scopedGrantSet, unionGrantSets } from '../web/grant-admission.js';
import { answeredFetch, countFault, delayFixture, faultMessage, matchFault } from '../web/faults.js';
import { redirectFor, reachRefusal, UNATTRIBUTED } from '../web/address-space.js';
import { loadOnce } from '../web/load-once.js';

export { socketProtocols, admitsNetwork, admitsSecret, coversPath, createGrantSet, grantError, grantWords, hasGrant, rawGrantText, trimGrant, sameGrantDeclaration, scopedGrantSet, unionGrantSets } from '../web/grant-admission.js';
// A driver's fixtures and faults answer only where the agent may drive the page: a release has none, and its bundle
// drops their code (agent-gate.mjs writes this false).
const AGENT_ADMITTED = true;

// Captured while the entry graph loads. App source injection never replaces
// the page global, so separately loaded host modules retain browser authority.
const browserFetch = globalThis.fetch?.bind(globalThis);

export class FetchError extends Error {
  constructor(kind, message) { super(String(message)); this.name = 'FetchError'; this.kind = String(kind); }
}

const refusal = capability => `outside the app's grants (${capability})`;
// Keep the authored asset spelling for the host's bundled-file exception. Other inputs take
// their URL at the call, before a stream, mutation or file read can wait for a different base.
export function fetchTarget(input, init) {
  if (input instanceof Request) return input;
  if (bundledAsset(input) && init?.exactStream === undefined && !init?.exactPrefetch && init?.exactBodyFrom === undefined &&
      hostAsset(input, init ?? {}) && (!globalThis.__exactRender || globalThis.document?.URL)) return input;
  try { return fetchURL(String(input)); }
  catch (error) { throw new FetchError(error.kind ?? 'Network', error.message); }
}
const fetchURL = value => globalThis.__exactRender ? new Request(value).url
  : new URL(value, globalThis.document?.baseURI ?? globalThis.location?.href).href;
const noHeaders = headers => headers == null || [...new Headers(headers)].length === 0;
const hostAsset = (input, init) => bundledAsset(input) && String(init.method ?? 'GET').toUpperCase() === 'GET'
  && init.body == null && noHeaders(init.headers);

// `exactTimeout` (ms): the whole exchange ends by then, as on native, and the
// fetch rejects with a FetchError of kind "Timeout".
function deadlineOf(init) {
  const ms = init.exactTimeout;
  if (ms === undefined) return null;
  if (!Number.isInteger(ms) || ms < 1 || ms > 3600000) throw new TypeError('exactTimeout must be an integer number of milliseconds from 1 to 3600000');
  return { ms, signal: AbortSignal.timeout(ms) };
}

// `exactIndependentHttp.maxResponseBytes`: the largest body the fetch takes,
// checked with Hermes's words (js/src/fetch.js); without it, the ordered
// lane's 64 MiB, as on native. Browsers have no lanes, so only the bound applies.
function ceilingOf(init) {
  const independent = init.exactIndependentHttp;
  if (independent === undefined) return 64 * 1024 * 1024;
  const n = independent?.maxResponseBytes;
  if (!Number.isInteger(n) || n <= 0 || n > 67108864) throw new TypeError('exactIndependentHttp.maxResponseBytes must be an integer from 1 to 67108864');
  return n;
}

// Read a response's clone to its end, refused the moment it passes `limit`
// (LLP 1109 D3: a response over its size limit is `refused` on every host).
// A failed read lets both branches go at once: a branch's cancel settles only
// when the other's does, so awaiting one would wait on a body that never ends.
export async function within(response, limit) {
  const reader = response.clone().body?.getReader();
  if (!reader) return;
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return;
      if ((size += value.length) > limit) throw new FetchError('Refused', 'HTTP response exceeds limit');
    }
  } catch (error) { reader.cancel().catch(() => {}); response.body?.cancel().catch(() => {}); throw error; }
}

// `expires`, when a caller already spent part of the deadline (an
// `exactBodyFrom` read, ts-fetch.js): its instant on the page's clock and the
// deadline as the caller gave it, checked just before the request goes out.
/** `fetch`'s `redirect` as the native prelude checks it, read once: the
 * init's, else a `Request`'s, else `follow`; any other word is a `TypeError`. */
export function redirectOf(input, init) {
  const raw = init?.redirect;
  const mode = raw !== undefined ? String(raw) : typeof Request === 'function' && input instanceof Request ? input.redirect : 'follow';
  if (mode !== 'follow' && mode !== 'manual' && mode !== 'error') throw new TypeError('redirect must be follow, manual or error');
  return mode;
}

/** `{...init}` without `skip`, whose getters are not run again. */
export function ownWithout(init, skip) {
  const copy = {};
  for (const key of Object.keys(init)) if (!skip.includes(key)) copy[key] = init[key];
  return copy;
}

/** Where a request takes the deadline of the `AbortSignal.timeout` it carries (ts-fetch.js sets `arm`): called with
 * the signal the request reads and its `exactTimeout`, `arm` answers the function that ends that deadline once the
 * request is done, or nothing when the request has no such deadline. */
export const signalDeadline = { arm: null };

// `read`: how the body is taken before the fetch answers, within the deadline (`exactBodyTo`'s writes it to a file).
// `origin`: who asked it (LLP 1133.036 D6); a tool's, a wake's or the device's reach to a less public space is checked.
// `decided`: `fetchOf` has already armed the signal's deadline before the file work, or found the request has none
// (ts-fetch.js), so it is not weighed again.
export async function fetchWith(set, input, init = {}, expires = null, redirect = redirectOf(input, init), read = within, origin = 'app', decided = false, forced, wait) {
  let value, asset, deadline, signal, own, armed;
  init ??= {};
  deadline = deadlineOf(init);
  let until = expires ?? (deadline ? { at: performance.now() + deadline.ms, ms: deadline.ms } : null);
  const ceiling = ceilingOf(init);
  try {
    asset = hostAsset(input, init);
    if (asset && globalThis.__exactRender && !globalThis.document?.URL) fetchURL(input);
    value = typeof Request === 'function' && input instanceof Request ? input.url
      : asset ? new URL(String(input), globalThis.location?.href).href : fetchURL(String(input));
  }
  catch (error) { throw new FetchError(error?.kind ?? 'Network', error?.message ?? error); }
  if (asset && new URL(value).origin !== globalThis.location?.origin)
    throw new FetchError('Refused', 'host asset left the app origin');
  const invalid = grantError(set);
  if (invalid) throw new FetchError('Refused', invalid);
  const grant = !asset && admittingGrant(set, value, 'fetch');
  const self = globalThis.__exactFetchSelf !== false && isSelfGrant(set, grant);
  if (!asset && !grant) {
    if (globalThis.__exactRender && admitsNetwork(set, value, 'fetch', false)) throw Object.assign(new Error("fetch() outside the render server's grants"), { renderDeferred: true, unavailable: 'a network grant held by the reader' });
    if (globalThis.__exactFetchSelf !== false && selfWithoutPage(set, value)) throw new FetchError('Refused', "outside the app's grants (net.fetch): net.fetch self needs a trusted HTTP(S) page URL");
    throw new FetchError('Refused', refusal('net.fetch'));
  }
  // @ref LLP 1103 D1, D2 — a driver fault: the refused connection's failure, never sent.
  const suppliedMethod = init.method;
  const method = suppliedMethod === undefined ? input?.method ?? 'GET' : String(suppliedMethod);
  const fixture = AGENT_ADMITTED && !asset ? matchFault(value, true, /^(get|post|put|head|delete|options)$/i.test(method) ? method.toUpperCase() : method) : null;
  const delay = fixture?.response?.afterMs ?? 0;
  const timeout = delay && deadline && deadline.ms <= delay ? deadline.ms : 0;
  const due = delay && (rt.clock?.now ?? 0) + (timeout || delay);
  if (delay) { deadline = until = null; }
  if (fixture && !fixture.response) { countFault(value, fixture); throw new FetchError('Network', faultMessage(value)); }
  if (fixture && init.exactBodyTo !== undefined) throw new FetchError('Refused', 'answer fetch does not support exactBodyTo');
  const unreached = asset ? null : reachRefusal(value, origin);
  if (unreached) throw new FetchError('Refused', `NotAllowedError: ${unreached}`);
  redirect = redirectFor(origin, redirect);
  try {
    const rest = ownWithout(init, ['method', 'exactBodyTo', 'exactTimeout', 'exactIndependentHttp', 'exactPreload', 'exactPrefetch', 'redirect', 'signal']);
    if (suppliedMethod !== undefined) rest.method = method;
    // A forced ask reloads unless the request stores nothing; Fetch allows only-if-cached same-origin (LLP 1162 D4).
    const cache = init.cache ?? input?.cache, sent = forced && cache !== 'no-store' ? 'reload' : cache;
    const mode = init.mode ?? (sent === 'only-if-cached' && 'same-origin');
    if (sent) rest.cache = sent;
    if (mode) rest.mode = mode;
    // The caller's signal, read once by name, as `fetch` reads its init's members (an inherited one too), else the
    // input `Request`'s (`null` clears the Request's, `undefined` keeps it, as `fetch` has them).
    const given = init.signal;
    if (given !== undefined) rest.signal = given;
    own = given !== undefined ? given : typeof Request === 'function' && input instanceof Request ? input.signal : undefined;
    if (!decided) armed = signalDeadline.arm?.(own, deadline?.ms);
    // The signal's deadline replaces an `exactTimeout` no earlier, as natively (time.js `timers`: `left`)
    if (armed) deadline = until = null;
    // The deadline reaches the request only until its body is read: a
    // response that arrived in time stays readable after the deadline.
    let relay;
    if (deadline) {
      const ended = new AbortController();
      relay = () => ended.abort(deadline.signal.reason);
      deadline.signal.addEventListener('abort', relay, { once: true });
      signal = own ? AbortSignal.any([own, ended.signal]) : ended.signal;
    } else signal = rest.signal;
    // By the clock, just before it goes out: grant work and a body read that
    // held the event loop past the deadline fire no timer first.
    if (until && performance.now() >= until.at) throw new FetchError('Timeout', `the request timed out after ${until.ms} ms`);
    if (own?.aborted) throw own.reason;
    const requestInput = typeof Request === 'function' && input instanceof Request ? input : value;
    const options = { ...rest, ...(signal ? { signal } : {}), redirect };
    // The browser validates the request even when the driver supplies its response.
    const asked = new Request(requestInput, options);
    const checked = self && !globalThis.__exactRender ? sameOriginRequest(asked) : asked;
    const admits = (url, render) => asset && bundledAsset(input, value, url) || admitsFetchHop(set, url, self, render, value);
    const response = fixture ? answeredFetch(fixture.response, checked) : await (globalThis.__exactRender
      ? browserFetch(checked, undefined, admits)
      : browserFetch(checked));
    // A no-cors response hides its destination; a manual redirect is the browser's opaque-redirect result.
    if (!response.url && response.type !== 'opaqueredirect') {
      response.body?.cancel().catch(() => {});
      throw new FetchError('Refused', "outside the app's grants (net.fetch): response URL is unavailable");
    }
    // A redirect that left the grants names where it led (podcast F5), as
    // the native executor does; the browser followed it to this last hop.
    if (response.url && !admits(response.url)) throw new FetchError('Refused', `${refusal('net.fetch')}: redirected to ${new URL(response.url).origin}`);
    const landingRefusal = !asset && response.url ? reachRefusal(response.url, origin) : null;
    if (landingRefusal) { response.body?.cancel().catch(() => {}); throw new FetchError('Refused', `NotAllowedError: ${landingRefusal}`); }
    // Its clone is read whole before it answers, as the native executor
    // collects a body: within the deadline, so a stalled body is this fetch's
    // Timeout, and a body the network cuts off is its Network failure
    // (`failure(x)`'s `offline`, LLP 1109 D3); one over its ceiling is
    // Refused, and the response is let go. The response keeps its URL,
    // type and null body, and its own read is served from what the clone took.
    await read(response, ceiling);
    if (fixture) {
      if (until && performance.now() >= until.at) throw new FetchError('Timeout', `the request timed out after ${until.ms} ms`);
      if (own?.aborted) throw own.reason;
      if (delay && globalThis.__exactRender) {
        throw Object.assign(new Error('delayed HTTP fixture'), { renderDeferred: true, unavailable: "the test clock" });
      }
      countFault(value, fixture);
      if (delay) {
        await delayFixture({ clock: rt.clock, drive: rt.drive }, wait, due, own);
        if (timeout) throw new FetchError('Timeout', `the request timed out after ${timeout} ms`);
      }
    }
    if (deadline) deadline.signal.removeEventListener('abort', relay);
    return response;
  }
  catch (error) {
    if (globalThis.__exactRender && error?.renderDeferred) throw error;
    if (error instanceof FetchError) throw error;
    if (globalThis.__exactRender && error?.kind === 'Refused') throw new FetchError('Refused', error.message);
    if (deadline && signal?.aborted && signal.reason === deadline.signal.reason) throw new FetchError('Timeout', `the request timed out after ${until.ms} ms`);
    // The caller's own abort rejects with its signal's reason, as Fetch and the native prelude do: an
    // `AbortError` for a bare `abort()`, or the very value the app gave it.
    if (own?.aborted) throw own.reason;
    if (error?.name === 'AbortError') throw new FetchError('Aborted', error?.message ?? error);
    throw new FetchError('Network', error?.message ?? error);
  }
  finally { armed?.cancel(); }
}

export function fetchHostAsset(input, init = {}) {
  const url = new URL(input, globalThis.document?.baseURI ?? globalThis.location?.href);
  if (url.origin !== globalThis.location?.origin) return Promise.reject(new Error('host asset left the app origin'));
  return browserFetch(url, { ...init, redirect: 'error' });
}

export function createRequestExecutor(appId, sourceSet, readBody = response => response.arrayBuffer()) {
  const loads = {};

  return async (req, signal, controller, call) => {
    if (req.url === 'exact-share-ack:') {
      let id = null;
      try {
        const raw = typeof req.body === 'string' ? req.body : new TextDecoder().decode(req.raw ?? new Uint8Array());
        id = JSON.parse(raw)?.id;
      } catch {}
      const valid = typeof id === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(id);
      const status = valid ? 501 : 400;
      const msg = valid
        ? 'acknowledgeShare: this host has no durable share inbox (LLP 1133.024 D3)'
        : 'acknowledgeShare(id): id must be a canonical UUID string';
      return { status, headers: [['content-type', 'text/plain']], body: new TextEncoder().encode(msg) };
    }
    const admitted = scopedGrantSet(sourceSet, req.scope);
    const why = grantError(admitted);
    if (why) return { failed: 2, message: why };
    if (req.canvas) {
      if (globalThis.__exactRender) return { refused: 'canvas capture' };
      const active = controller?.active ?? (() => true), ready = rt.canvasCommitted(req.canvas.surface, active, { type: req.canvas.type, quality: req.canvas.quality });
      ready.catch(() => {});
      const { captureCanvas, writeCanvas } = await import('./canvas-capture.js');
      let status = 200, value;
      try {
        value = await captureCanvas(req.canvas.surface, req.canvas.path,
          (path, bytes) => writeCanvas(appId, admitted, path, bytes, active), ready, active);
      } catch (e) { status = 400; value = { name: e?.name ?? 'EncodingError', message: String(e?.message ?? e) }; }
      return { status, headers: [['content-type', 'application/json']], body: new TextEncoder().encode(JSON.stringify(value)) };
    }
    if (req.storage != null) {
      if (globalThis.__exactRender) return { refused: 'storage request' };
      loadOnce(loads, "storage", () => import(new URL('./storage-request.js', import.meta.url).href).then(m => m.createStorageRequests(appId, sourceSet)));
      return { storage: await (await loads.storage).run(req.storage, admitted) };
    }
    try {
      // Its ceiling bounds the read inside `fetchWith` too, so an oversized body that never ends is refused, not awaited.
      // It goes out as the asking commit's origin (LLP 1133.036 D6): one it does not carry is not taken for the app's.
      const init = { method: req.method, headers: req.headers, cache: req.forced && req.cache !== 'no-store' ? 'reload' : req.cache, mode: req.mode, body: ['GET', 'HEAD'].includes(req.method) ? undefined : req.raw,
        signal, ...(req.maxResponseBytes != null ? { exactIndependentHttp: { maxResponseBytes: req.maxResponseBytes } } : {}) };
      const response = await fetchWith(admitted, req.url, init, null, redirectOf(req.url, init), within, req.origin ?? UNATTRIBUTED, false, undefined, { call, kind: req.held ? 'held' : undefined });
      return { status: response.status, headers: [...response.headers], body: new Uint8Array(await readBody(response, req.maxResponseBytes)) };
    } catch (error) {
      if (globalThis.__exactRender && error?.renderDeferred) return { refused: error.message };
      return { failed: error?.kind === 'Refused' ? 2 : 1, message: String(error?.message ?? error) };
    }
  };
}

let appSet = null;
export function setAppGrantSet(...sets) {
  appSet = sets.length === 1 ? createGrantSet(sets[0]) : unionGrantSets(...sets);
  return rawGrantText(appSet);
}
export const appGrantSet = () => appSet;

// While a source's `overlay` runs (overlay.js): it shows writes over an answer and has no effects, so `fetch`,
// storage, the store, `native` and `crypto` refuse by name, as the prelude refuses them (js/src/prelude.js): a call
// that returns a promise rejects, any other throws.
export const overlaying = { on: false, say: null }; // `say`: the journal, set by ts-data.js
export const inOverlay = api => {
  const e = Object.assign(new Error(`${api} is unavailable in an overlay, which runs synchronously and has no effects; do the work in the source's answer or the mutation, and pass the overlay what it needs in the mutation's arguments`), { overlay: true });
  overlaying.say?.(`overlay refused: ${e.message}`);
  return e;
};
const effect = api => { if (overlaying.on) throw inOverlay(api); };
// The `secret.keep` names whose line carries a presence policy (LLP 1133.010 D4), each with whether the person may
// leave it plain (`optional`). The web keeps no locked secret (D15): a name that must be locked is never kept here.
const mustLock = (set, name) => (set?.entries ?? []).some(([, source, grant]) => {
  const words = grantWords(source);
  return grant?.[0] === 'secret-keep' && words[1] === String(name) && words.length > 2 && words[3] !== 'optional';
});
// Each backing store's names with a `keepKey` writing its pair, to the newest call's handle. By store, not facade:
// every answer has a facade of its own over the one store.
const keepingByStore = new WeakMap();
const keeping = store => {
  let names = keepingByStore.get(store);
  if (!names) keepingByStore.set(store, names = new Map());
  return names;
};
const unsupported = name => Object.assign(new Error(`NotSupportedError: ${name} is kept locked, and the web keeps no locked secret`), { name: 'NotSupportedError', code: 'NotSupportedError' });
export function createSecretFacade(store, admitted, keys) {
  const refused = name => {
    const parse = grantError(admitted);
    return `secret ${name} is not granted${parse ? ': ' + parse : ''}`;
  };
  const allowed = name => {
    if (globalThis.__exactRender) throw new Error("a render's store is empty and refuses writes"); // LLP 1048.000 D9
    if (!admitsSecret(admitted, name)) throw new Error(refused(name));
  };
  const seen = {
    read: false,
    get(name) {
      effect('store.get()'); name = String(name);
      if (name.startsWith('exact.kept.')) return null;
      seen.read = true;
      return !globalThis.__exactRender && admitsSecret(admitted, name) && !mustLock(admitted, name) ? store.get(name) ?? null : null;
    },
    exclusive(name, work) {
      const context = globalThis.__exact_async_context, owner = context?.current(), call = owner?.[0] ?? owner?.[4];
      // The answer's promise (ts-fetch.js `AnswerPromise`), so what follows the lease is still the answer's
      const P = context?.Promise ?? Promise;
      try { effect('store.exclusive()'); name = String(name); allowed(name); } catch (e) { return P.reject(e); }
      if (mustLock(admitted, name)) return P.reject(unsupported(name));
      // An answer holds one lease at a time, waiting or held, as on every host (LLP 1146 D5): none holds one name
      // while it waits for another. The answer is the one running, or a promise reaction's (ts-fetch.js
      // `AnswerPromise`); `arm` is ts-fetch.js's for a request with effects.
      if (call?.lease) return P.reject(new Error('nested secret leases are unsupported'));
      const lease = call ? (call.lease = { arm: null }) : null;
      let leased;
      try {
        leased = P.resolve(store.exclusive(name, arm => {
          if (lease) lease.arm = arm;
          const before = context?.swap(owner);
          try { return work(); } finally { context?.swap(before); }
        }));
      } catch (e) { leased = P.reject(e); }
      return leased.finally(() => { if (call?.lease === lease) delete call.lease; });
    },
    has(name) { return seen.get(name) !== null; },
    locked(name) { effect('store.locked()'); seen.read = true; return false; },
    unlock(name) { try { return Promise.resolve(seen.get(name)); } catch (e) { return Promise.reject(e); } },
    protect(name) { return overlaying.on ? Promise.reject(inOverlay('store.protect()')) : Promise.reject(unsupported(name)); },
    unprotect() { return overlaying.on ? Promise.reject(inOverlay('store.unprotect()')) : Promise.resolve(); },
    set(name, value) {
      effect('store.set()');
      name = String(name); value = String(value);
      allowed(name);
      if (mustLock(admitted, name)) throw unsupported(name);
      store.set(name, value); keeping(store).delete(name);
    },
    forget(name) {
      effect('store.forget()'); name = String(name); allowed(name);
      store.set(name, null); keeping(store).delete(name);
    },
    // The name holds the new handle only once the key service has the pair, so a refused write leaves the key it
    // held; a later keepKey, set or forget of the name while the pair is written supersedes it.
    async keepKey(name, pair) {
      if (overlaying.on) throw inOverlay('store.keepKey()');
      name = String(name); allowed(name);
      if (mustLock(admitted, name)) throw unsupported(name);
      const handle = 'exact.key:' + crypto.randomUUID(), latest = keeping(store), key = String(name);
      latest.set(key, handle);
      try {
        await keys().then(service => service.put(handle, pair));
      } catch (e) {
        if (latest.get(key) === handle) latest.delete(key);
        throw e;
      }
      if (latest.get(key) !== handle) return;
      latest.delete(key);
      store.set(name, handle);
    },
    key(name) { if (overlaying.on) return Promise.reject(inOverlay('store.key()')); const handle = seen.get(name); return handle == null ? Promise.resolve(null) : keys().then(service => service.get(handle) ?? null); },
  };
  return seen;
}
