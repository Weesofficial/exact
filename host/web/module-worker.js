// The module's private realm on a dedicated Worker (LLP 1027.002 D2): the
// same prelude, storage capability and turn discipline as the iframe realm
// in module-glue.js, off the page's main thread. Trusted app code, NOT a
// security sandbox. Values cross as messages; the page's runner commits.
// Loaded only after the page's first pixel, by module-glue.js.
import { bindAnswerStorage, createStorage, finishLetGo } from './storage.js';
import { keyStore, refuseCodeFromStrings } from './storage-environment.js';
import { agentStream } from './agent-stream.js';
import { sameGrantDeclaration } from './grant-admission.js';

// Taken before `init` evaluates the prelude, which wraps `Promise.prototype.then` for app code.
const rawThen = Promise.prototype.then;
const then = (p, ok, no) => rawThen.call(p, ok, no);
const checkpoint = () => new Promise(resolve => {
  const channel = new MessageChannel();
  channel.port1.onmessage = () => { channel.port1.close(); channel.port2.close(); resolve(); };
  channel.port2.postMessage(null);
});
let pageBase;
const hostDateNow = Date.now.bind(Date);
let context = null, storage = null, admitted = null, tail = Promise.resolve(), stream = null, randomStream = null, randomInitStream = null, hasSeed = false, processId = '', moduleClock = false, moduleEntropy = false;
const pending = new Map();
// Each request's owning call's map, so a withdrawal (door 16) reaches it from any turn (module-glue.js does the same).
const requestMaps = new Map();
// A call that retires (answered, or let go) takes its unsent requests out of the index.
const unindex = requests => { for (const t of requests?.keys() ?? []) requestMaps.delete(t); };
// Calls the runner let go between storage steps. Delivered to the end, then
// retired, as the page realm does.
const owed = new Map();
const scratch = owner => ({owner, store:new Map(), grants:new Set(), reads:[], writes:[], externalRead:false, entropy:false, topics:[], requests:new Map()});
function release(owner, callId) {
  if (!String(self.__exact_forget(String(callId))).startsWith('storage')) { storage.retire(owner); return; } // 'storage', or 'storage rejected'
  owed.set(callId, owner);
}
// The page's SHA-256 digests in flight, on a LAN dev page (see `init`).
const digests = new Map();
let nextDigest = 1;
// The runner's target first: two targets asking one source with equal
// arguments are two calls (LLP 1027 D1a).
const key = r => JSON.stringify([r.target ?? null, r.source, r.args]);
// A presence name's occupancy in the call's snapshot (LLP 1133.010 D5), as module-glue.js reads it: the door's
// op 18 (a value is kept), 19 (locked or pending), 20 (this device keeps locked secrets: a browser never does).
const presenceRead = (store, op, name) => {
  const said = store.get(`exact.presence.${name}`);
  if (op === 20) return '0';
  if (op === 19) return said === 'locked' || said === 'pending' ? '1' : '0';
  return (said ? said !== 'absent' : store.has(name)) ? '1' : '0';
};

self.__exact_host = (op, name, value) => {
  // The runner's clock as the turn was dispatched: when a timer armed now is due; none outside a turn.
  if (op === 21) return context?.clock === undefined ? undefined : String(context.clock);
  // The prelude asks at load whether this host has a local listener (LLP 1133.005), is baking, or is dev.
  if (op === 12 && name === 'listen') return '';
  if (op === 12 && (name === 'bake' || name === 'dev')) return undefined;
  // A fetch the app aborted: told to the page at once, in any turn, a let-go's included (module-glue.js keeps it).
  if (op === 23) { self.postMessage({ op: 'aborted', ticket: Number(name) }); return; }
  if (op === 16) { const t = Number(name), m = requestMaps.get(t); requestMaps.delete(t); m?.delete(t); return; }
  // Virtualized clock & Math.random() (LLP 1195.000 D2): allowed at module init too.
  if (op === 30) {
    moduleClock = true;
    if (context) context.clockRead = true;
    const epoch = context?.epoch !== undefined ? context.epoch : (hasSeed ? 1767225600000 : hostDateNow());
    return `${epoch},${context?.clock ?? 0}`;
  }
  if (op === 31) {
    const s = name === 'init' ? randomInitStream : randomStream;
    return s ? Array.from(s(7), b => b.toString(16).padStart(2, '0')).join('') : undefined;
  }
  if (op === 8 && name === 'ambient') {
    moduleEntropy = true;
    if (context) context.entropy = true;
    return;
  }
  if (!context) throw new Error('host call outside an answer');
  if (op === 6) {
    // A page module answers `native.later` on the page; nothing here can answer at once.
    if (name === 'kind' || name === 'available') return admitted.native ? 'native' : '';
    // A topic the page module announces asks this answer again (LLP 1016.002).
    if (name === 'watch') { context.topics.push(String(value)); return; }
    if (name === 'later') return admitted.native ? 'later' : '';
    throw new Error('the browser answers no native call at once; use native.later');
  }
  if (op === 1) { context.requests.set(Number(name), JSON.parse(value)); requestMaps.set(Number(name), context.requests); return; }
  if (op === 2) { context.reads.push(name); return context.store.get(name); }
  if (op === 5) { context.externalRead = true; return; }
  // A draw of secure randomness: a device read the runner counts (LLP 1069.005 D2).
  if (op === 8) { context.entropy = true; return; }
  // Under the agent, the realm's repeatable random bytes (LLP 1069.005 D2b).
  if (op === 11) return stream ? Array.from(stream(Number(value)), b => b.toString(16).padStart(2, '0')).join('') : undefined;
  // What the prelude asks of this host by name, as module-glue.js answers it: the device's facts are reads the
  // runner counts, and any other name (a render's `locale`) has no answer and reads nothing. `authCallback()` is
  // the page's. `placement` has the prelude refuse `openAuthSession` here: its popup must open in the press's
  // call stack, on the page (LLP 1069.006).
  if (op === 12) {
    const device = answer => { context.externalRead = true; return answer; };
    if (name === 'placement') return 'worker';
    if (name === 'host') return device('web');
    if (name === 'process') return device(processId);
    if (name === 'callback') return device(`${location.origin}/.exact/auth/callback`);
    return;
  }
  if (op >= 18 && op <= 20) { context.externalRead = true; return presenceRead(context.store, op, name); }
  // The answer's write to the name it holds, or its request with effects, while
  // it holds its lease (store.js `secretWrite`, `secretEffect`): each arms the
  // lease's recovery (module-glue.js `publish`). A write of the value the name
  // holds is no write, as the runner's `Store::set` has it.
  if (op === 26) {
    const lease = JSON.parse(value);
    if (lease.effect) { context.secretEffect = true; return; }
    if (!context.grants.has(lease.name) || lease.name.startsWith('exact.kept.')) return `secret ${lease.name} is not granted`;
    if ((context.store.get(lease.name) ?? null) === lease.value) return;
    (context.leaseWrites ??= []).push(context.writes.length);
    context.writes.push([lease.name, lease.value]);
    if (lease.value == null) context.store.delete(lease.name); else context.store.set(lease.name, lease.value);
    return;
  }
  if (!context.grants.has(name) || name.startsWith('exact.kept.')) return `secret ${name} is not granted`;
  context.writes.push([name, op === 3 ? value : null]);
  if (op === 3) context.store.set(name, value); else context.store.delete(name);
};

// Indirect eval runs the verified text at the worker's global scope, where
// a classic script would: the prelude finds `this`, the module defines `exact`.
// The worker's own `eval`, taken before the module's is refused.
const evaluate = (indirect => source => indirect(source))(eval);

function init(message) {
  admitted = message.admitted;
  pageBase = message.base;
  processId = message.processId || '';
  // Remove browser-only I/O constructors across the prototype chain so
  // `typeof WebSocket === "undefined"` matches Hermes (LLP 1195.000 D1.4).
  for (const name of ['XMLHttpRequest', 'WebSocket', 'EventSource']) {
    for (let o = self; o && o !== Object.prototype; o = Object.getPrototypeOf(o)) {
      if (Object.getOwnPropertyDescriptor(o, name)?.configurable) delete o[name];
    }
  }
  refuseCodeFromStrings(self);
  // The worker's timers, before the prelude takes them from this global: a storage lock's bound (storage-fs.js),
  // held in this closure and never the module's.
  const timers = { set: self.setTimeout.bind(self), clear: self.clearTimeout.bind(self) };
  storage = createStorage(self, admitted, () => context.owner, message.storage, timers);
  // A cell belongs to the answer that accepted the call, though its operation
  // may be issued in another answer's turn (one queued behind it), as in the
  // page realm.
  bindAnswerStorage(self, storage, () => context.owner);
  // The page reads the drive's seed; this realm's streams start here (D2b, LLP 1195.000 D2.5).
  if (message.seed !== null && message.seed !== undefined) {
    hasSeed = true;
    stream = agentStream(message.seed, 'typescript');
    randomStream = agentStream(message.seed, 'ts-random');
    randomInitStream = agentStream(message.seed, 'ts-init');
  }
  // A LAN dev page has no `crypto.subtle`: SHA-256 is the dev protocol's,
  // asked of the page (LLP 1069.005 D1).
  if (!self.crypto.subtle && message.pageDigest) {
    self.__exact_digest = bytes => new Promise((resolve, reject) => {
      const id = nextDigest++;
      digests.set(id, { resolve, reject });
      postMessage({ op: 'digest', id, bytes });
    });
  }
  // Kept keys (LLP 1069.005 D1b): the CryptoKeyPair in this realm's IndexedDB. The store's journal line goes to
  // the page, which keeps this realm's journal (module-glue.js `prepareWorker`).
  self.__exact_keys = keyStore(message.storage, self.indexedDB, line => postMessage({ op: 'journal', line }));
  evaluate(message.binary);
  self.__exact_browser_secrets = true;
  self.__exact_fetch_base = () => pageBase;
  evaluate(message.prelude);
  const WorkerRequest = self.Request;
  if (WorkerRequest) self.Request = class extends WorkerRequest {
    constructor(input, init) { super(input === undefined || input instanceof WorkerRequest ? input : new URL(input, pageBase), init); }
  };
  self.__exact_storage = storage.capability;
  self.__exact_install_storage();
  evaluate(message.script);
  if ((self.exact?.abi !== 1 && self.exact?.abi !== 2) || self.exact.appId !== admitted.appId || !sameGrantDeclaration(admitted.grantSet, self.exact.grants) || typeof self.exact.answer !== 'function') throw new Error('module exports mismatch the admitted client');
  return self.__exact_has_overlay() === '1';
}

function begin(request) {
  context = {owner:{}, store:new Map(request.store), grants:new Set(request.grants), reads:[], writes:[], externalRead:false,entropy:false,clockRead:false,topics:[], requests:new Map(), clock:request.clock, epoch:request.epoch};
  if (request.op === 'answer') return JSON.parse(self.__exact_call(request.source, JSON.stringify(request.args)));
  const parked = pending.get(key(request));
  if (!parked) throw new Error('reply for an answer not in flight');
  pending.delete(key(request));
  context.owner = parked.owner;
  context.requests = parked.requests;
  // A wait for its own timer: the runner's clock reached it (prelude.js `__exact_timer`).
  if (request.op === 'secret') self.__exact_secret_ready(String(parked.call), request.secretError ?? '');
  else if (parked.timer) self.__exact_timer(String(parked.call), String(context.clock ?? ''), 'due');
  else self.__exact_fulfill(String(parked.ticket), JSON.stringify(request.outcome));
  return {tag:3, call:parked.call};
}

function finish(answer, request) {
  const result = {...answer, reads:context.reads, writes:context.writes, externalRead:context.externalRead,entropy:context.entropy,topics:context.topics, leaseWrites:context.leaseWrites, secretEffect:context.secretEffect, ...(context.clockRead ? {clockRead:true} : {}), ...(moduleClock ? {moduleClock:true} : {}), ...(moduleEntropy ? {moduleEntropy:true} : {})};
  if (answer.tag === 1) requestMaps.delete(answer.ticket);
  if (answer.tag === 1 && answer.secret !== undefined) pending.set(key(request), {call:answer.call,secret:true,requests:context.requests,owner:context.owner});
  else if (answer.tag === 1 && answer.timer !== undefined) pending.set(key(request), {call:answer.call, ticket:0, timer:true, requests:context.requests, owner:context.owner});
  else if (answer.tag === 1) {
    result.request = context.requests.get(answer.ticket);
    if (!result.request) throw new Error('module awaits a fetch it never made');
    context.requests.delete(answer.ticket);
    pending.set(key(request), {call:answer.call, ticket:answer.ticket, requests:context.requests, owner:context.owner});
  }
  if (answer.tag !== 1) { unindex(context.requests); storage.retire(context.owner); }
  context = null;
  return result;
}

const dropParked = (list, staying) => list.filter(p => {
  if ((p.request.target ?? null) === null || staying.has(key(p.request))) return true;
  unindex(p.context.requests);
  release(p.context.owner, p.answer.call);
  p.done.reject(new Error('the runner let this answer go'));
  return false;
});
// The runner let go of every targeted call not in flight (LLP 1016 D5):
// drop it, its storage owner, and its call in the prelude.
async function forget(inFlight) {
  const staying = new Set(inFlight.map(key));
  for (const [parkedKey, parked] of pending) {
    if (JSON.parse(parkedKey)[0] === null || staying.has(parkedKey)) continue;
    pending.delete(parkedKey); unindex(parked.requests); release(parked.owner, parked.call);
  }
  // An answer parked behind another's storage is let go too, its turn
  // refused, as the page realm does.
  parked = dropParked(parked, staying);
  resettling = dropParked(resettling, staying);
  if (owed.size) await finishLetGo(storage, owed, letGoHooks);
}
const letGoHooks = {
  letGo: () => self.__exact_let_go('', ''),
  disposed: () => false,
  deliver: async owner => {
    const prev = context;
    context = scratch(owner);
    try { await storage.deliver(owner); deliveries++; await checkpoint(); }
    finally { context = prev; }
  },
};

// An answer whose storage operation is queued behind another answer's waits
// with the module (prelude.js `settle`'s `waiting`): it parks and is asked
// again after storage delivery (LLP 1097 D3, D7), as the page realm does.
let parked = [], resettling = [], deliveries = 0;
async function proceed(answer, request, done) {
  for (;;) {
    // A `scheduler.yield()`: its yields resolve in a task of their own.
    if (answer.tag === 1 && answer.yielded) {
      await checkpoint();
      self.__exact_yielded(String(answer.call));
      await checkpoint();
      answer = JSON.parse(self.__exact_settle(String(answer.call)));
      continue;
    }
    if (answer.tag === 1 && answer.ticket === 0 && answer.secret === undefined && !answer.waiting && answer.timer === undefined) {
      await storage.deliver(context.owner);
      deliveries++;
      await checkpoint();
      answer = JSON.parse(self.__exact_settle(String(answer.call)));
      continue;
    }
    if (answer.tag === 1 && answer.waiting) {
      parked.push({ answer, request, context, done });
      context = null;
      return;
    }
    done.resolve(finish(answer, request));
    return;
  }
}
async function resettle() {
  for (;;) {
    const before = deliveries;
    // A let-go chain a delivery made the head, finished first.
    if (owed.size) await finishLetGo(storage, owed, letGoHooks);
    resettling = parked; parked = [];
    while (resettling.length) {
      const p = resettling.shift();
      context = p.context;
      try {
        const answer = JSON.parse(self.__exact_settle(String(p.answer.call)));
        await proceed(answer, p.request, p.done);
      }
      catch (error) { unindex(context?.requests); storage.retire(context?.owner); context = null; p.done.reject(error); }
    }
    if (deliveries === before || !(parked.length || owed.size)) break;
  }
}
const deferred = () => { const d = {}; d.promise = new Promise((resolve, reject) => { d.resolve = resolve; d.reject = reject; }); return d; };

// One turn: begin or resume; stay here through its own storage; end at an
// answer, at a `fetch`, which the page's host runs (LLP 1027.002 D3), or
// parked behind another answer's storage. Its result comes when its `done`
// does, perhaps after later turns.
async function turn(request, done) {
  let answer = begin(request);
  if (answer.tag === 3) {
    await checkpoint();
    answer = JSON.parse(self.__exact_settle(String(answer.call)));
  }
  await proceed(answer, request, done);
}

self.onmessage = ({ data }) => {
  if (data.op === 'digest') {
    const waiter = digests.get(data.id); digests.delete(data.id);
    if (data.error !== undefined) waiter?.reject(new Error(data.error)); else waiter?.resolve(data.hex);
    return;
  }
  if (data.op === 'init') {
    try {
      const hasOverlay = init(data);
      postMessage({ token: 0, result: { ok: true, hasOverlay } });
    }
    catch (error) { postMessage({ token: 0, error: String(error?.message ?? error) }); }
    return;
  }
  // Drop any entry already waiting in an active `resettle()` before it starts, then finish after queued turns.
  if (data.op === 'forget') {
    if (resettling.length) resettling = dropParked(resettling, new Set(data.inFlight.map(key)));
    tail = then(then(then(tail, () => forget(data.inFlight)), () => { if (parked.length || owed.size) return resettle(); }), undefined, () => {});
    return;
  }
  if (data.op !== 'turn') return;
  const done = deferred();
  const run = then(tail, async () => {
    pageBase = data.base;
    const before = deliveries;
    try { await turn(data.request, done); }
    catch (error) { storage?.retire(context?.owner); context = null; done.reject(error); }
    if (deliveries !== before && (parked.length || owed.size)) { const again = then(tail, resettle); tail = then(again, undefined, () => {}); }
  });
  tail = then(run, undefined, () => {});
  then(done.promise, result => postMessage({ token: data.token, result }), error => postMessage({ token: data.token, error: String(error?.message ?? error) }));
};
