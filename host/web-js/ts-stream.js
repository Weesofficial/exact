// A TypeScript resource's stream on the JS target (LLP 1016.000 D7): the
// shared web reader owns admission and lifetime; the mapper produces a
// snapshot for every protocol frame. Loaded only for a streaming source.
import { streamed } from './http-body.js';
import { answering, answers, isSignal, letGo, ownSignal, SOCKET_AND_FETCH } from './ts-fetch.js';
import { rt } from './rt-link.js'; // (rt.js's own, as a lazy chunk takes them: rt-link.js)
import { failureCode, failureReason } from './shape.js';
import { bodyFromRefusal, methodOf, readBodyFile } from './ts-body-from.js';
import { refuseStreamBody } from './uploads.js';

// The runner's journal line (rt.js `say`).
const say = line => rt.journal.push(`t=${rt.clock.now} ${line}`);
const KINDS = ['Response', 'Network', 'Refused', 'Unsupported', 'Aborted', , , , , , 'Timeout'], said = new TextDecoder(), utf8 = new TextEncoder();
// Hermes's checks and words on `init` (js/src/fetch.js `request`): a
// refusal ends the stream with that message, which fails the answer.
function request(input, init, redirect, protocols) {
  if (typeof init.exactStream !== 'function') throw new TypeError('exactStream maps each event to the answer: (event) => value');
  const independent = init.exactIndependentHttp?.maxResponseBytes;
  if (independent !== undefined && (!Number.isInteger(independent) || independent <= 0 || independent > 67108864))
    throw new TypeError('exactIndependentHttp.maxResponseBytes must be an integer from 1 to 67108864');
  // `exactBodyFrom` (LLP 1108 D6 R2): read as the stream opens (http-body.js).
  const bodyFrom = init.exactBodyFrom === undefined ? undefined : init.exactBodyFrom, refusal = bodyFrom === undefined ? null : bodyFromRefusal(input, init);
  if (refusal) throw new TypeError(refusal);
  // The transport takes a complete body, as Hermes's does.
  const body = init.body;
  refuseStreamBody(body);
  const raw = body == null ? undefined : body instanceof ArrayBuffer ? new Uint8Array(body.slice(0))
    : ArrayBuffer.isView(body) ? new Uint8Array(body.buffer.slice(body.byteOffset, body.byteOffset + body.byteLength)) : new TextEncoder().encode(String(body));
  const request = typeof Request === 'function' && input instanceof Request ? input : null;
  // The caller's signal, as Fetch picks it (`init.signal` over the Request's)
  const signal = init.signal !== undefined ? init.signal : request ? request.signal : null;
  if (signal != null && !isSignal(signal)) throw new TypeError('fetch: init.signal is not an AbortSignal');
  const method = methodOf(input, init), url = request ? request.url : String(input);
  // (a Request's own body comes along when `init` names none: a long poll has none)
  if (init.exactLongPoll !== undefined && request?.body != null && init.body == null)
    throw new TypeError('exactLongPoll: a long poll is a GET with no body');
  // A Request's own body is a ReadableStream, which this transport cannot send, as it cannot a stream `init.body`.
  if (request?.body != null && init.body == null)
    throw new TypeError("fetch: a Request's body is a ReadableStream, which a stream cannot send; pass its bytes as init.body (await request.arrayBuffer())");
  const upload = uploadOf(init, method, url, redirect), timeoutMs = upload ? init.exactTimeout : undefined;
  if (timeoutMs !== undefined && (!Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 3600000))
    throw new TypeError('exactTimeout must be an integer number of milliseconds from 1 to 3600000');
  // Read again as the stream opens: what `fetch` checked may have changed since (LLP 1016.000 D11).
  const idle = init.exactIdleTimeout;
  if (idle !== undefined && (!Number.isInteger(idle) || idle < 1 || idle > 3600000)) throw new TypeError('exactIdleTimeout must be an integer number of milliseconds from 1 to 3600000');
  if (idle !== undefined && (upload || init.exactLongPoll !== undefined || !(/^(wss?|https?):/i.test(url) || !/^[a-z][a-z0-9+.-]*:/i.test(url)))) throw new TypeError('exactIdleTimeout: only a WebSocket, event or byte stream takes an idle timeout');
  const streamOpen = init.exactStreamOpen; // LLP 1016.000 D12
  if (streamOpen !== undefined && streamOpen !== true && streamOpen !== false) throw new TypeError('exactStreamOpen is true or false');
  if (streamOpen && (upload || init.exactLongPoll !== undefined || (/^[a-z][a-z0-9+.-]*:/i.test(url) && !/^https?:/i.test(url)))) throw new TypeError('exactStreamOpen: only an HTTP event or byte stream takes exactStreamOpen');
  return { method, url, signal, headers: [...new Headers(init.headers ?? request?.headers ?? [])], raw, bodyFrom, credentials: init.credentials ?? request?.credentials, cache: init.cache ?? request?.cache, mode: init.mode ?? request?.mode, redirect, maxResponseBytes: independent ?? 1048576, longPoll: longPollOf(init.exactLongPoll, method, url), upload, streamOpen: streamOpen === true, timeoutMs, idleTimeoutMs: idle, protocols };
}
// `exactUploadProgress` (LLP 1016.000 D10), as js/src/binary.js `uploadOf` checks it.
function uploadOf(init, method, url, redirect) {
  const upload = init.exactUploadProgress;
  if (upload === undefined || upload === false) return undefined;
  if (upload !== true) throw new TypeError('exactUploadProgress is true or false');
  if (/^wss?:/i.test(url)) throw new TypeError('exactUploadProgress: a WebSocket sends no body');
  if (/^[a-z][a-z0-9+.-]*:/i.test(url) && !/^https?:/i.test(url)) throw new TypeError('exactUploadProgress: an upload is an http: or https: request');
  if (init.exactLongPoll !== undefined) throw new TypeError('exactUploadProgress: a long poll sends no body');
  if (method === 'GET' || method === 'HEAD') throw new TypeError('exactUploadProgress: a GET or HEAD request sends no body');
  if (redirect !== undefined && redirect !== 'follow') throw new TypeError('exactUploadProgress: an upload follows its redirects');
  return true;
}
// `exactLongPoll` (LLP 1016.000 D8), as js/src/binary.js `longPollOf` checks it.
function longPollOf(poll, method, url) {
  if (poll === undefined) return undefined;
  if (/^wss?:/i.test(url)) throw new TypeError('exactLongPoll: a long poll is HTTP, not a WebSocket');
  if (method !== 'GET') throw new TypeError('exactLongPoll: a long poll asks with GET');
  if (poll === null || typeof poll !== 'object') throw new TypeError('exactLongPoll is { cursor, from }');
  // (characters as the runner counts them, code points; `from` a member, or two joined by one `.`)
  const name = k => typeof poll[k] === 'string' && [...poll[k]].length > 0 && [...poll[k]].length <= 256;
  if (!name('cursor')) throw new TypeError('exactLongPoll.cursor is the query parameter the cursor goes in, a name');
  if (!name('from') || poll.from.split('.').length > 2 || poll.from.split('.').some(p => !p))
    throw new TypeError("exactLongPoll.from is the reply's field the cursor comes from, a name, or two joined by one `.`");
  if (poll.sameCursor !== undefined && poll.sameCursor !== 'heartbeat' && poll.sameCursor !== 'event')
    throw new TypeError('exactLongPoll.sameCursor is "heartbeat" (the default) or "event"');
  return { cursor: poll.cursor, from: poll.from, sameCursorEvent: poll.sameCursor === 'event' };
}
// Unpublished staged data bytes per socket transport across all calls in the
// current commit (#3003), so concurrent calls share the 1 MiB staging budget.
const stagedBySocket = new WeakMap();
const stagedBytes = transport => stagedBySocket.get(transport) ?? 0;
const addStaged = op => { if (op.size) stagedBySocket.set(op.transport, stagedBytes(op.transport) + op.size); };
const releaseStaged = ops => {
  for (const x of ops) {
    if (x.released) continue;
    x.released = true;
    if (x.size) stagedBySocket.set(x.transport, Math.max(0, stagedBytes(x.transport) - x.size));
  }
};
// Release unpublished byte reservations and synchronously latch/fail every
// socket whose accepted data frames (`send`) were discarded (#3003).
export function discardSocketOps(ops, why, kind = 2) {
  if (!ops?.length) return;
  releaseStaged(ops);
  const failed = new Set();
  for (const x of ops) {
    if (x.op === 'send' && !failed.has(x.transport)) {
      failed.add(x.transport);
      x.transport.fail?.(kind, String(why ?? 'socket frames were refused'));
    }
  }
}
// A turn's operations, sent once its commit stands. Each socket in a batch is
// validated and published independently: a full, closed, or errored socket is
// latched closed with a terminal `error` event while healthy sibling sockets send (#3003).
const publish = (operations, call) => onRefused => {
  releaseStaged(operations);
  if (call?.unsent) call.unsent = call.unsent.filter(x => !operations.includes(x));
  const groups = new Map();
  for (const x of operations) {
    let g = groups.get(x.transport);
    if (!g) groups.set(x.transport, g = []);
    g.push(x);
  }
  const report = e => {
    const why = e?.message ?? String(e);
    if (onRefused) onRefused(why); else throw e;
  };
  for (const [transport, group] of groups) {
    const owner = group[0].owner;
    const hasData = group.some(x => x.op === 'send');
    if (owner.signal.aborted || owner.active?.() === false || transport.readyState !== 1) {
      report(new DOMException('the socket is not open', 'InvalidStateError'));
      continue;
    }
    const bytes = group.reduce((n, x) => x.op === 'send' ? n + x.size : n, 0);
    if (bytes > 0) {
      try { transport.check(bytes); } catch (e) {
        transport.fail?.(2, e?.message ?? String(e));
        report(e);
        continue;
      }
    }
    for (const x of group) {
      try {
        if (x.op === 'notifyWhenLow') {
          transport.notifyWhenLow?.(x.data);
        } else {
          transport[x.op](x.data, x.reason);
          say(`socket ${x.op}: ${x.size} bytes (${x.owner.streamName})`);
        }
      } catch (e) {
        if (hasData) transport.fail?.(e?.name === 'QuotaExceededError' || e?.name === 'InvalidStateError' ? 2 : 1, e?.message ?? String(e));
        report(e);
        break;
      }
    }
  }
};
// What an answer in flight sent in a later turn (its code after an `await` in an async function, or its
// own timer): one batch for the turn, sent when the turn ends (a timer's as its callback returns, before the
// next timer of the advance; an `await`'s step in the microtask after it), behind what its source sent,
// which waits for the commit that asked it (LLP 1016.000 D7, the amendment of 2026-11-10 on later turns). A
// refused commit takes the batches that waited for it back, and so does the answer's being let go while one
// waits; the journal says which.
function later(call) {
  const batch = call.laterOps;
  if (!batch) return; // the turn's end already took it
  call.laterOps = null;
  const go = publish(batch, call);
  const said = why => say(`answer ${call.name} failed: ${why}; socket frames were refused`);
  const refused = why => {
    if (call.unsent) call.unsent = call.unsent.filter(x => !batch.includes(x));
    discardSocketOps(batch, why);
    said(why);
  };
  // Let go since it staged these, it sends nothing more. Its ticket is its owner's until its reply lands, which
  // rt.js wires after the commit that asked it stands, so an answer that gave its value still sends what waited.
  const run = Object.assign(() => { if (letGo(call)) return refused('the answer was let go'); go(said); }, { refused });
  if (call.stood) run(); else if (call.stood === false) refused('the commit that asked it was refused'); else (call.waiting ??= []).push(run);
}
answering.later = later;
answering.discardSocketOps = discardSocketOps;
// The module never sees the browser socket. Operations belong to the current
// mutation's answer, to the socket's own mapper while it answers `open` or a
// `message` (`answering.mapper`), or to an answer in flight: while its source
// runs, and in each later turn the bundle's async helper or its own timer puts
// it back for (ts-data.js `__exact_async_context`, ts-fetch.js `runAs`; LLP
// 1016.000 D7, the amendments of 2026-10-18 and 2026-11-10). rt.js publishes
// a source's only after the commit that settles that turn, or that ran that
// source, stands.
function handle(transport, owner) {
  const encoder = new TextEncoder();
  answering.sockets = true;
  const turn = () => answering.mapper?.owner === owner ? answering.mapper : answering.call;
  const stage = (op, data, reason, size = 0) => {
    const call = turn(), mapper = !!call && call === answering.mapper, answer = !!call && !mapper && !call.mutation;
    // Code no answer is put back for (a plain `.then` callback outside an async function) has no turn here.
    if (!mapper && !call) throw new Error(`socket.${op} is only available in an answer's own turns (its source, its code after an \`await\` in an async function, its timer), or its socket's own mapper`);
    // A later turn: only of an answer still in flight. One that gave its value, failed or was let go has none.
    const resumed = !mapper && !call.turn;
    if (resumed && (!call.flight || !answers(call) || call.stood === false)) throw new DOMException(`socket.${op}: the answer has given its value or was let go`, 'InvalidStateError');
    if (owner.signal.aborted || owner.active?.() === false || transport.readyState !== 1 || (answer || resumed) && !owner.resource) throw new DOMException('the socket is not open', 'InvalidStateError');
    // A mutation's synchronous source may not both send and fetch; an answer in flight's later turns may.
    if (!mapper && !answer && !resumed && call.fetched) { call.socketConflict = true; throw new Error(SOCKET_AND_FETCH); }
    const kind = mapper ? 'mapper call' : answer || resumed ? 'answer' : 'mutation';
    if (call.closed?.has(transport)) throw new DOMException('the socket is not open', 'InvalidStateError');
    const all = call.socketAll ??= [], unsent = call.unsent ??= [];
    const counts = op === 'send';
    if (counts) {
      if (all.length >= 256) throw new DOMException(`socket ${kind} exceeds 256 operations`, 'QuotaExceededError');
      if (all.reduce((n, x) => n + x.size, 0) + size > 1048576) throw new DOMException(`socket ${kind} exceeds 1 MiB`, 'QuotaExceededError');
      transport.check(stagedBytes(transport) + size);
    }
    const operations = resumed ? (call.laterOps ??= []) : (call.socketOps ??= []);
    if (op === 'notifyWhenLow') {
      const existing = operations.find(x => x.transport === transport && x.op === 'notifyWhenLow');
      if (existing) { existing.data = Math.max(existing.data, data); return; }
    }
    if (resumed) { if (!operations.length) queueMicrotask(() => later(call)); }
    else if (!mapper && !operations.length) (call.effects ??= []).push(publish(operations, call));
    const staged = { transport, owner, op, data, reason, size, released: false };
    operations.push(staged);
    if (counts) all.push({ size });
    unsent.push(staged);
    addStaged(staged);
    if (op === 'close') (call.closed ??= new Set()).add(transport);
  };
  return Object.freeze({
    get readyState() { return owner.signal.aborted ? 3 : transport.readyState; },
    // The browser's count plus all unpublished bytes staged on this socket in the current commit.
    get bufferedAmount() {
      return owner.signal.aborted || transport.readyState !== 1 ? 0 : transport.bufferedAmount + stagedBytes(transport);
    },
    send(data) {
      let copy, size;
      if (typeof data === 'string') { copy = data; size = encoder.encode(data).length; }
      else if (data instanceof ArrayBuffer || ArrayBuffer.isView(data)) {
        const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
        copy = bytes.slice(); size = copy.byteLength;
      } else throw new TypeError('socket.send expects a string, ArrayBuffer or ArrayBufferView');
      stage('send', copy, undefined, size);
    },
    close(code = 1000, reason = '') {
      if (code !== 1000 && (!Number.isInteger(code) || code < 3000 || code > 4999)) throw new DOMException('invalid socket close code', 'InvalidAccessError');
      if (typeof reason !== 'string' || encoder.encode(reason).length > 123) throw new SyntaxError('socket close reason exceeds 123 UTF-8 bytes');
      stage('close', code, reason);
    },
    notifyWhenLow(threshold = 0) {
      if (typeof threshold !== 'number' || !Number.isInteger(threshold) || threshold < 0 || threshold > 1048576)
        throw new RangeError('socket.notifyWhenLow threshold must be an integer from 0 to 1048576');
      stage('notifyWhenLow', threshold, undefined, 0);
    },
  });
}
// LLP 1133.003 §9's gate, under the agent only: agent.js installs
// `exact.streamGate`, which times each message from its receipt
// (http-body.js `received`) through the mapper to the commit, and the stub
// decode the mapper calls. A page with no agent has none of it.
const gate = () => globalThis.exact?.streamGate;
export function open({ input, init, redirect, protocols, origin }, conv, grantSet, deliver, controller, currentAsk) {
  let req;
  try { req = request(input, init, redirect, protocols); req.forced = !!controller.forced; req.origin = origin; } catch (e) { return Promise.resolve({ error: String(e?.message ?? e), code: failureCode(e), reason: failureReason(e) }); }
  // The caller's signal ends the stream too, before a body is read from a file
  // or after. The stream hears it, while it lasts, through a signal of its own
  // (ts-fetch.js `ownSignal`), whose abort event the app's listeners on the
  // caller's signal do not reach where the platform composes signals.
  const own = req.signal, heard = ownSignal(own), abort = () => controller.abort(own.reason);
  if (own?.aborted) controller.abort(own.reason);
  else heard?.addEventListener('abort', abort, { once: true });
  const map = init.exactStream;
  controller.upload = !!req.upload; // in flight until its reply, for every clock (rt.js)
  let socket;
  // An HTTP body that is not events is a byte stream (http-body.js `readBytes`).
  const protocol = /^wss?:/i.test(req.url) ? { socket: transport => { socket = handle(transport, controller); controller.socket = transport; } } : { bytes: true };
  // A mapper call's replies are refused with the frame: the journal says so.
  const refused = why => say(`mapper ${controller.streamName} failed: ${why}; socket frames were refused`);
  // `frame`: the socket's `open` or a `message`, which its mapper may answer
  // with replies on it (D7). They ride the frame's answer as effects
  // (rt.js `reply`), sent once its commit stands. A mapper that returns a
  // promise answers when it settles (Charlie, 2026-11-10); the replies it
  // staged before its first `await` go now, as natively they go with the
  // frame's first commit, and after it, it cannot send.
  const failed = (e, turn) => {
    if (turn?.socketOps?.length) {
      const why = e?.message ?? e;
      refused(why);
      discardSocketOps(turn.socketOps, why);
    }
    return { error: String(e?.message ?? e), code: failureCode(e), reason: failureReason(e) };
  };
  const value = (event, frame) => {
    if (controller.active?.() === false) return { error: 'the stream was let go', code: 'error' };
    const turn = socket && frame ? answering.mapper = { owner: controller, socketOps: null } : null;
    // The call is the mapper's in every turn, and no answer's (ts-fetch.js `answering.mapperCall`).
    const outer = { call: answering.call, mapperCall: answering.mapperCall };
    answering.call = null;
    // Settled once it has answered or its stream was let go: entropy is then refused (ts-fetch.js `answerOnly`).
    let ended = false;
    const call = answering.mapperCall = { get settled() { return ended || frame && controller.dropped || controller.active?.() === false; } };
    let ask;
    const withAsk = o => { if (ask) o.ask = ask; return o; };
    try {
      // The event lands with the ask whose mapper starts it (LLP 1054.000.000 D3), even if a later ask keeps the upload.
      ask = req.upload ? currentAsk?.() : undefined;
      const v = (ask?.call?.stream?.mapper ?? map)(event, socket);
      // A socket no resource owns (a mutation's stream) takes none, as natively.
      if (turn?.socketOps?.length && !controller.resource) throw new DOMException('the socket is not open', 'InvalidStateError');
      const ops = turn?.socketOps;
      const effects = ops?.length ? [Object.assign(() => publish(ops)(refused), { refused: why => { refused(why); discardSocketOps(ops, why); } })] : null;
      if (!v || typeof v.then !== 'function') { ended = true; return withAsk(effects ? { v: conv(v), effects } : { v: conv(v) }); }
      effects?.[0]();
      return Promise.resolve(v).then(v => withAsk(controller.active?.() === false ? { error: 'the stream was let go', code: 'error' } : { v: conv(v) })).catch(e => withAsk(failed(e))).finally(() => { ended = true; });
    } catch (e) { ended = true; return withAsk(failed(e, turn)); } finally { if (turn) answering.mapper = null; Object.assign(answering, outer); }
  };
  // A later frame's mapper call waits for an earlier one's promise, and so
  // does the end: `behind` is the last call still settling.
  let behind = null;
  const inOrder = run => {
    const r = behind ? behind.then(run) : run();
    if (r && typeof r.then === 'function') { const done = () => { if (behind === at) behind = null; }, at = behind = r.then(done, done); }
    return r;
  };
  const settled = (r, then) => r && typeof r.then === 'function' ? r.then(then) : then(r);
  // A long poll's reply that is no event (`exact:reply`, LLP 1016.000 D8) reaches no mapper, nor an upload's start
  // (`exact:sending`), which, as any bytes sent, says it reached the network (rt.js); its bytes sent are a `progress`
  // event, as XMLHttpRequest's.
  const event = m => m.head ? { type: 'open', status: m.status, headers: m.headers, data: '', lastEventId: '', coalesced: 0 }
    : m.event === 'bufferedamountlow' ? { type: 'bufferedamountlow', data: '', lastEventId: '', coalesced: 0, protocol: m.protocol, bufferedAmount: m.bufferedAmount ?? (Number(m.data) || 0) }
    : req.upload && m.event === 'exact:progress' ? { type: 'progress', ...JSON.parse(m.data), lengthComputable: true, data: '', lastEventId: '', coalesced: m.coalesced }
    : { type: m.event || 'message', data: m.data, lastEventId: m.id, coalesced: m.coalesced, protocol: m.protocol };
  // Messages that arrive together (`more`, http-body.js) are mapped one by one, each after the last one's promise,
  // and their last value commits once (LLP 1016.000 D4); a failure ends them there. A mapper that answers now is
  // called in a loop, so a read of any number of events takes no stack.
  let batch = [];
  const each = (ms, i = 0) => {
    for (;; i++) {
      if (controller.dropped) return;
      const r = value(event(ms[i]), true), at = i, last = r => r.error !== undefined || at === ms.length - 1;
      const done = r => {
        if (controller.dropped) return;
        return last(r) ? deliver({ ...r, coalesced: ms[at].coalesced, messages: at + 1 }) : each(ms, at + 1);
      };
      if (r && typeof r.then === 'function') return r.then(done);
      if (last(r)) return done(r);
    }
  };
  // What waits behind a mapper that awaits, as natively (mapper_turns.rs): at most 4096 messages, or 64 MiB of
  // their data; one more ends the stream (D4: never queue without limit).
  let held = 0, heldBytes = 0, fellBehind = false;
  const bytesOf = m => m.head ? [...m.headers].reduce((n, [k, v]) => n + utf8.encode(k).length + utf8.encode(v).length, 0) : typeof m.data === 'string' ? utf8.encode(m.data).length : m.data.byteLength;
  const message = m => {
    controller.sent ||= !!req.upload;
    if (controller.dropped || fellBehind || req.longPoll && m.event === 'exact:reply' || req.upload && m.event === 'exact:sending') return;
    batch.push(m);
    if (m.more) return;
    const ms = batch; batch = [];
    if (!behind) { inOrder(() => each(ms)); controller.asyncMapper?.(behind); return behind; }
    const bytes = ms.reduce((n, m) => n + bytesOf(m), 0);
    if (held + ms.length > 4096 || heldBytes + bytes > 64 << 20) {
      fellBehind = true;
      return void deliver({ error: `the stream's mapper fell behind: ${held} messages (${heldBytes} bytes) waited for its turns, and ${ms.length} more arrived`, code: 'error' });
    }
    held += ms.length; heldBytes += bytes;
    inOrder(() => { held -= ms.length; heldBytes -= bytes; return each(ms); });
    controller.asyncMapper?.(behind);
    return behind;
  };
  const timed = m => {
    const g = gate();
    if (!g) return message(m);
    g.enter(controller.streamName, m.received);
    try { return message(m); } finally { g.leave(); }
  };
  const mapEnd = o => {
    gate()?.ended(controller.streamName);
    if (o.refused) return o;
    if (o.close) say(`socket close: ${o.close.code} ${o.close.reason} (${controller.streamName})`);
    const end = () => value(o.close ? { type: 'close', data: '', lastEventId: '', coalesced: 0, ...o.close } : o.kind
      ? { type: 'error', data: '', lastEventId: '', coalesced: 0, kind: KINDS[o.kind], message: said.decode(o.body), status: 0 }
      : req.upload ? { type: 'load', status: o.status, data: said.decode(o.body), lastEventId: '', coalesced: 0 }
      : { type: 'error', data: said.decode(o.body), lastEventId: '', coalesced: 0, kind: 'Response', message: `HTTP ${o.status}`, status: o.status, headers: o.headersObj ?? Response.error().headers });
    // An injected end overtakes frames waiting on an unfinished mapper.
    return controller.dropped ? end() : inOrder(end);
  };
  let endDone = false, endResult;
  const finishEnd = o => {
    if (!endDone) { endDone = true; endResult = mapEnd(o); }
    return endResult;
  };
  const outerFinish = controller.finishFixture;
  if (outerFinish) controller.finishFixture = o => {
    const r = finishEnd(o);
    if (!r || typeof r.then !== 'function') outerFinish(r);
    else controller.asyncMapper?.(r.then(v => outerFinish(v), e => outerFinish(failed(e))));
  };
  return streamed(req, grantSet, timed, controller, (path, set) => readBodyFile(path, set, controller), protocol)
    .then(o => finishEnd(o))
    .finally(() => heard?.removeEventListener('abort', abort));
}
