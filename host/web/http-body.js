import { socketProtocols } from './grant-admission.js';
// Native ordered HTTP defaults to 64 MiB; independent requests may lower it.
// A body over it is the host refusing the response (kind `Refused`, `failure(x)`'s
// `refused`, LLP 1109 D3), on every host and executor, as a stream's event over its ceiling is.
// `heard` is told of each read (an idle timeout's, below).
export async function boundedHttpBody(response, limit, heard) {
  if (limit == null) limit = 64 * 1024 * 1024;
  if (!Number.isInteger(limit) || limit < 1 || limit > 64 * 1024 * 1024) throw Error("invalid HTTP response limit");
  if (!response.body) return new Uint8Array();
  const reader=response.body.getReader(), chunks=[]; let size=0;
  try { for (;;) { const {done,value}=await reader.read(); if(done) break; if(value.length) heard?.(); size+=value.length; if(size>limit) throw Object.assign(Error("HTTP response exceeds limit"), {kind:'Refused'}); if(value.length) chunks.push(value); } }
  catch(error) { await reader.cancel().catch(()=>{}); throw error; } finally { reader.releaseLock(); }
  const bytes=new Uint8Array(size); let at=0; for(const chunk of chunks) { bytes.set(chunk,at); at+=chunk.length; } return bytes;
}

// A `text/event-stream` parser (HTML's "Parsing an event stream"), the same
// rules as the native executor's: lines end at CR, LF or CRLF even across
// chunks; `data` lines join with LF; `id` persists as the cursor; comments
// and `retry` are dropped (the host never reconnects, LLP 1069.004). An
// event whose data is over `limit` bytes, or a line over `limit + 64`, is
// refused, never truncated: received bytes for lines, decoded UTF-8 bytes for
// event data.
// Both scans read code units: a string per code point made a long line's cost
// its allocations (#771). Decoded text has no lone surrogate, so a high
// surrogate starts a four-byte pair.
const utf8Length = (s) => {
  let n = s.length;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) continue;
    n += c < 0x800 ? 1 : 2;
    if (c >= 0xd800 && c < 0xdc00) i++;
  }
  return n;
};
export function eventStream(limit) {
  const decoder = new TextDecoder('utf-8', { ignoreBOM: true });
  let line = '', lineBytes = 0, afterCr = false, started = false, event = '', data = '', dataBytes = 0, hasData = false, id = '';
  const done = (out) => {
    if (!started) { started = true; if (line.startsWith('\ufeff')) line = line.slice(1); }
    const text = line; line = '';
    if (text === '') {
      const type = event; event = '';
      if (!hasData) { data = ''; dataBytes = 0; return; }
      hasData = false;
      out.push({ event: type, id, data: data.endsWith('\n') ? data.slice(0, -1) : data });
      data = ''; dataBytes = 0;
      return;
    }
    if (text.startsWith(':')) return;
    const colon = text.indexOf(':');
    const field = colon < 0 ? text : text.slice(0, colon);
    let value = colon < 0 ? '' : text.slice(colon + 1);
    if (value.startsWith(' ')) value = value.slice(1);
    if (field === 'data') {
      const bytes = utf8Length(value);
      // The line feed stored after a value is the event's only when another field follows: counted then, in `dataBytes`.
      if (dataBytes + bytes > limit) throw Error('an event exceeds the response ceiling');
      data += value + '\n'; dataBytes += bytes + 1; hasData = true;
    } else if (field === 'event') event = value;
    else if (field === 'id' && !value.includes('\0')) id = value;
  };
  return (bytes, end = false) => {
    // Count before decoding: a BOM occupies three received bytes, and an
    // invalid byte may decode to a three-byte replacement character.
    const length = bytes ? bytes.length : 0;
    for (let i = 0, cr = length && bytes.indexOf(13), lf = length && bytes.indexOf(10); i < length; ) {
      const stop = cr < 0 ? lf : lf < 0 ? cr : Math.min(cr, lf);
      lineBytes += (stop < 0 ? length : stop) - i;
      if (lineBytes > limit + 64) throw Error('an event exceeds the response ceiling');
      if (stop < 0) break;
      lineBytes = 0;
      i = stop + 1;
      if (stop === cr) cr = bytes.indexOf(13, i);
      else lf = bytes.indexOf(10, i);
    }
    const text = decoder.decode(bytes, { stream: !end }), out = [];
    let start = 0;
    if (afterCr && text.length) { afterCr = false; if (text.charCodeAt(0) === 10) start = 1; }
    for (let i = start; i < text.length; i++) {
      const c = text.charCodeAt(i);
      if (c !== 13 && c !== 10) continue;
      line += text.slice(start, i);
      done(out);
      if (c === 13) { if (i + 1 === text.length) afterCr = true; else if (text.charCodeAt(i + 1) === 10) i++; }
      start = i + 1;
    }
    line += text.slice(start);
    return out;
  };
}

// Every message of a batch but its last says `more`: they reach the mapper
// one by one, in order, and commit once, as the last one's value (LLP
// 1016.000 D4). A consumer that ignores it commits each.
const batch = (message, messages) => messages.forEach((m, i) => message(i < messages.length - 1 ? { ...m, more: true } : m));

// Read an event stream to its end (LLP 1016.000): each read's events are
// delivered then, every one, as one batch (D4). What ends the body is the
// stream's last outcome.
async function readEvents(response, limit, message, controller, quiet) {
  const parse = eventStream(limit), reader = response.body.getReader(), encoder = new TextEncoder();
  const failed = (kind, text) => ({ kind, status: 0, headers: '', body: encoder.encode(text) });
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return failed(1, 'the event stream ended');
      // Any bytes count, a comment's too: a server keeps a quiet stream alive with comments.
      if (value.length) quiet?.heard();
      const received = performance.now();
      batch(message, parse(value).map(e => ({ ...e, coalesced: 0, received })));
    }
  } catch (error) {
    await reader.cancel().catch(() => {});
    if (controller.signal.aborted) return failed(4, 'request aborted');
    return failed(/ceiling/.test(error?.message) ? 2 : 1, String(error?.message ?? error));
  } finally { reader.releaseLock?.(); }
}

// A byte stream joins transport reads until the next task, bounded by
// min(ceiling, 1 MiB). A full queue waits for delivery before pulling more.
// `received` is the oldest read's time for the development stream timing.
// An idle timeout counts no wait for delivery: the host reads nothing then.
async function readBytes(response, limit, message, controller, quiet) {
  const reader = response.body.getReader(), encoder = new TextEncoder(), bound = Math.min(limit, 1048576);
  const failed = (kind, text) => ({ kind, status: 0, headers: '', body: encoder.encode(text) });
  let parts = [], size = 0, received = 0, timer = null, pending = null;
  const { promise: stopped, resolve: stop } = Promise.withResolvers();
  const abort = () => { stop(); reader.cancel().catch(() => {}); };
  controller.signal.addEventListener('abort', abort, { once: true });
  const wait = async () => {
    if (pending) { quiet?.hold(); await Promise.race([pending, stopped]); pending = null; quiet?.heard(); }
    if (controller.signal.aborted) throw new DOMException('request aborted', 'AbortError');
  };
  const flush = () => {
    clearTimeout(timer); timer = null;
    if (!size) return pending;
    const data = new Uint8Array(size);
    let at = 0;
    for (const p of parts) { data.set(p, at); at += p.length; }
    const m = { event: '', id: '', data: data.buffer, coalesced: 0, received };
    parts = []; size = 0;
    pending = Promise.resolve(message(m));
    pending.catch(() => {}); // The read loop observes a delivery failure.
    return pending;
  };
  try {
    for (;;) {
      await wait();
      let { done, value } = await reader.read();
      // A timer may have delivered the queue while this read was pending.
      await wait();
      if (done) { flush(); await wait(); return failed(1, 'the byte stream ended'); }
      if (!value.length) continue;
      quiet?.heard();
      if (size + value.length > bound) { flush(); await wait(); }
      // Browsers can return one read longer than the bound. Deliver it in
      // bounded pieces, waiting for each before handing over another.
      const now = performance.now();
      for (; value.length > bound; value = value.subarray(bound)) {
        parts = [value.subarray(0, bound)]; size = bound; received = now;
        flush(); await wait();
      }
      if (!size) received = now;
      parts.push(value); size += value.length;
      timer ??= setTimeout(flush, 0);
    }
  } catch (error) {
    // What it had accepted is delivered before the timeout ends it.
    if (quiet?.passed) flush();
    clearTimeout(timer);
    await reader.cancel().catch(() => {});
    if (controller.signal.aborted) return failed(4, 'request aborted');
    return failed(1, String(error?.message ?? error));
  } finally {
    controller.signal.removeEventListener('abort', abort);
    reader.releaseLock?.();
  }
}

// Fetch exposes no incremental sent-byte count. A render reports the whole body at the reply's headers,
// then waits for the reply's body, within the upload's ceiling (LLP 1016.000 D10).
async function renderUpload(url, method, headers, body, limit, message, signal, admits, credentials) {
  const encoder = new TextEncoder(), failed = (kind, text) => ({ kind, status: 0, headers: '', body: encoder.encode(String(text)) });
  if (signal.aborted) return failed(4, 'request aborted');
  try {
    message({ event: 'exact:sending', id: '\0', data: '', coalesced: 0, received: performance.now() });
    const response = await fetch(url, { method, headers, body, signal, credentials, redirect: 'follow' }, admits);
    if (body?.byteLength) message({ event: 'exact:progress', id: '\0', data: JSON.stringify({ loaded: body.byteLength, total: body.byteLength }), coalesced: 0, received: performance.now() });
    if (!response.url && response.type !== 'opaqueredirect') {
      await response.body?.cancel();
      return failed(2, "outside the app's grants (net.fetch): response URL is unavailable");
    }
    if (response.url && !admits(response.url)) {
      await response.body?.cancel();
      return failed(2, `outside the app's grants (net.fetch): redirected to ${new URL(response.url).origin}`);
    }
    return { kind: 0, status: response.status, headers: [...response.headers].map(([k, v]) => `${k}: ${v}`).join('\n'), body: await boundedHttpBody(response, limit) };
  } catch (error) {
    if (globalThis.__exactRender && error?.renderDeferred) return { refused: error.message };
    if (signal.aborted) return failed(4, 'request aborted');
    return failed(error?.kind === 'Refused' ? 2 : 1, error?.message ?? error);
  }
}

// Hidden same-origin document whose CSP `connect-src` stops XMLHttpRequest redirects
// before the browser contacts an ungranted origin (CSP3 §6.6.1.1; Fetch §4.4).
function uploadTransport(connectSrc, self, signal) {
  if (!connectSrc || typeof document === 'undefined' || !document.createElement)
    return Promise.resolve({ Xhr: globalThis.XMLHttpRequest, dispose() {} });
  const parent = document.body ?? document.documentElement;
  if (!parent) return Promise.resolve({ Xhr: globalThis.XMLHttpRequest, dispose() {} });
  const policy = `connect-src ${connectSrc}`;
  const frame = document.createElement('iframe');
  frame.hidden = true;
  frame.inert = true;
  frame.tabIndex = -1;
  frame.setAttribute('aria-hidden', 'true');
  const dispose = () => { frame.onload = frame.onerror = null; frame.remove(); };
  const fallback = () => self
    ? { refused: "outside the app's grants (net.fetch): could not enforce same-origin upload redirects", dispose() {} }
    : { Xhr: globalThis.XMLHttpRequest, dispose() {} };
  return new Promise(resolve => {
    if (signal.aborted) return resolve({ aborted: true, dispose() {} });
    let settled = false;
    const finish = result => {
      if (settled) return;
      settled = true;
      signal.removeEventListener('abort', onAbort);
      frame.onload = frame.onerror = null;
      resolve(result);
    };
    const onAbort = () => { dispose(); finish({ aborted: true, dispose() {} }); };
    signal.addEventListener('abort', onAbort, { once: true });
    try {
      // `srcdoc` keeps parent Origin, Referer and cookies across Blink, WebKit and Gecko,
      // and is not blocked by `frame-src 'none'`.
      frame.srcdoc = `<!doctype html><head><meta http-equiv="Content-Security-Policy" content="${policy}"></head>`;
    } catch {
      // Under Trusted Types (`require-trusted-types-for 'script'`), `srcdoc` throws TypeError.
      // Insert `<meta>` into an initial `about:blank` document through the DOM instead.
      parent.append(frame);
      try {
        const doc = frame.contentDocument, win = frame.contentWindow;
        if (doc && win?.XMLHttpRequest && (!self || win.origin !== 'null')) {
          try { doc.open(); doc.close(); } catch {}
          const root = doc.documentElement ?? doc.appendChild(doc.createElement('html'));
          const head = doc.head ?? root.appendChild(doc.createElement('head'));
          const meta = doc.createElement('meta');
          meta.httpEquiv = 'Content-Security-Policy';
          meta.content = policy;
          head.append(meta);
          return finish({ Xhr: win.XMLHttpRequest, dispose });
        }
      } catch {}
      dispose();
      return finish(fallback());
    }
    frame.onload = () => {
      let Xhr = null;
      try { Xhr = frame.contentWindow?.XMLHttpRequest ?? null; } catch {}
      if (Xhr) return finish({ Xhr, dispose });
      dispose();
      finish(fallback());
    };
    frame.onerror = () => { dispose(); finish(fallback()); };
    parent.append(frame);
  });
}

// A browser's upload by XMLHttpRequest (LLP 1016.000 D10):
// each `upload` progress event is a message of the bytes sent, and the reply,
// any status, read whole within `limit`, is the outcome, as `request` gives
// one. Where the grants have an exact CSP3 `connect-src` spelling, the XHR runs
// in a hidden same-origin document with that policy so redirects stop before
// contacting an ungranted origin; the final URL is still checked against `admits`.
async function upload(url, method, headers, body, limit, message, signal, admits, credentials, connectSrc, self, active = () => true) {
  if (globalThis.__exactRender) return renderUpload(url, method, headers, body, limit, message, signal, admits, credentials);
  const encoder = new TextEncoder(), failed = (kind, text) => ({ kind, status: 0, headers: '', body: encoder.encode(String(text)) });
  if (signal.aborted) return failed(4, 'request aborted');
  const transport = await uploadTransport(connectSrc, self, signal);
  if (transport.aborted || signal.aborted) { transport.dispose(); return failed(4, 'request aborted'); }
  if (transport.refused) { transport.dispose(); return failed(2, transport.refused); }
  if (!active()) { transport.dispose(); return failed(4, 'request source unloaded'); }
  return new Promise(resolve => {
    let done = false, xhr;
    const abort = () => xhr?.abort();
    const end = o => {
      if (done) return;
      done = true;
      signal.removeEventListener('abort', abort);
      if (xhr) xhr.onabort = xhr.onerror = xhr.onload = xhr.onprogress = xhr.upload.onprogress = null;
      transport.dispose();
      resolve(o);
    };
    try {
      xhr = new transport.Xhr();
      xhr.open(method, url);
      xhr.responseType = 'arraybuffer';
      for (const [name, value] of headers) xhr.setRequestHeader(name, value);
    } catch (error) { return end(failed(2, error?.message ?? error)); }
    xhr.upload.onprogress = e => { if (e.lengthComputable) message({ event: 'exact:progress', id: '\0', data: JSON.stringify({ loaded: e.loaded, total: e.total }), coalesced: 0, received: performance.now() }); };
    xhr.onprogress = e => {
      if (e.loaded > limit) {
        xhr.onabort = null;
        xhr.abort();
        end(failed(2, 'HTTP response exceeds limit'));
      }
    };
    xhr.onload = () => {
      if (xhr.responseURL && !admits(xhr.responseURL)) return end(failed(2, `outside the app's grants (net.fetch): redirected to ${new URL(xhr.responseURL).origin}`));
      const raw = xhr.response, length = raw?.byteLength ?? 0;
      if (length > limit) return end(failed(2, 'HTTP response exceeds limit'));
      // Copy into a parent-realm Uint8Array so removing the iframe frees its realm immediately.
      const bytes = new Uint8Array(length);
      if (raw) bytes.set(new Uint8Array(raw));
      end({ kind: 0, status: xhr.status, headers: xhr.getAllResponseHeaders().trim().split(/\r?\n/).filter(Boolean).join('\n'), body: bytes });
    };
    xhr.onerror = () => end(failed(1, 'TypeError: Failed to fetch'));
    xhr.onabort = () => end(failed(4, 'request aborted'));
    if (signal.aborted) return end(failed(4, 'request aborted'));
    signal.addEventListener('abort', abort, { once: true });
    // It goes out now: a failure before this never reached the network (`exact:sending`, LLP 1016.000 D10).
    message({ event: 'exact:sending', id: '\0', data: '', coalesced: 0, received: performance.now() });
    try { xhr.send(body); } catch (error) { end(failed(1, error?.message ?? error)); }
  });
}

// A long poll (LLP 1016.000 D8), as the native executor's longpoll.rs:
// ask, deliver each 2xx JSON reply as one message whose `id` is the cursor at
// `from`, and ask again with it in the `cursor` query parameter, one request
// at a time. A 204, a 304, an empty body or (unless `sameCursorEvent`) the
// cursor asked with is a heartbeat. The network, a timeout, a 408, 429, 502,
// 503 or 504 asks again after `Retry-After` (at most 60 s) or a backoff of 1,
// 2, 4, 8, 16, then 30 s within a fifth either way, shown on the controller
// as `retrying` for `state.streams`; anything else ends the stream. A reply
// asks again no sooner than `heartbeatMs` after it was asked (a test's
// shorter), so a server that answers at once is not hammered. Each reply of
// any kind calls `controller.replied` (the page's held count, D9); one that is
// no event is also a message of event `exact:reply`, which the runner counts
// and no mapper sees (`LONG_POLL_REPLY`).
export const longPollTiming = { heartbeatMs: 1000 };
export const LONG_POLL_REPLY = 'exact:reply';
const BUSY = [408, 429, 502, 503, 504];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
// `Retry-After` in ms: seconds, or an IMF-fixdate (the native parser's one form); none for anything else.
export function retryAfter(value, now = Date.now()) {
  const v = value?.trim();
  if (v == null) return null;
  if (/^\d+$/.test(v)) return Math.min(Number(v) * 1000, 60000);
  const m = /^[A-Z][a-z]{2}, (\d{2}) ([A-Z][a-z]{2}) (\d{4}) (\d{2}):(\d{2}):(\d{2}) GMT$/.exec(v);
  if (!m || !MONTHS.includes(m[2]) || +m[1] < 1 || +m[1] > 31 || +m[4] > 23 || +m[5] > 59 || +m[6] > 60) return null;
  return Math.min(Math.max(Date.UTC(+m[3], MONTHS.indexOf(m[2]), +m[1], +m[4], +m[5], +m[6]) - now, 0), 60000);
}
// Why a long poll is refused before anything is sent (the runner's `long_poll_refusal`), if it is.
export function longPollRefusal(op, method, body) {
  const { cursor, from, sameCursorEvent } = op.longPoll ?? {};
  if (!op.stream) return "exactLongPoll asks again for an answer that keeps coming: it is a stream's";
  const named = v => typeof v === 'string' && [...v].length >= 1 && [...v].length <= 256;
  if (!/^https?:\/\//i.test(op.url)) return 'exactLongPoll: a long poll is HTTP, not a WebSocket';
  if (!/^GET$/i.test(method) || op.bodyFrom != null || body) return 'exactLongPoll: a long poll is a GET with no body';
  if (!named(cursor)) return 'exactLongPoll.cursor is the query parameter the cursor goes in, a name of 1 to 256 characters';
  if (!named(from) || from.split('.').length > 2 || from.split('.').some(p => !p)) return "exactLongPoll.from is the reply's field the cursor comes from: a name, or two joined by one `.`, of 1 to 256 characters";
  if (typeof sameCursorEvent !== 'boolean') return 'exactLongPoll.sameCursor is "heartbeat" or "event"';
  return null;
}
// `url` with query parameter `name` set to `value`, where it is or else appended, every other
// pair kept byte for byte, as the native hosts' `with_query_value` does
// (host/executor/src/longpoll.rs). `URLSearchParams.set` would re-serialise the whole
// query as a form: `/` as `%2F`, `%20` as `+`, a bare `flag` as `flag=`.
const unreserved = (s) => encodeURIComponent(s).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);
// A pair's name decoded as a form's is (`+` a space, a leading U+FEFF kept); a serialised URL's query is ASCII.
const formText = new TextDecoder('utf-8', { ignoreBOM: true });
const pairName = (pair) => formText.decode(Uint8Array.from(pair.split('=', 1)[0].matchAll(/%[0-9A-Fa-f]{2}|[^]/g), ([c]) => c.length === 3 ? parseInt(c.slice(1), 16) : c === '+' ? 32 : c.charCodeAt(0)));
function setQueryValue(url, name, value) {
  const pair = `${unreserved(name)}=${unreserved(value)}`;
  let found = false;
  // An empty field (`&&`, a leading or trailing `&`) is kept too.
  const query = url.search.slice(1);
  const parts = (query ? query.split('&') : []).flatMap((p) => {
    if (pairName(p) !== name) return [p];
    if (found) return [];
    found = true;
    return [pair];
  });
  if (!found) parts.push(pair);
  url.search = parts.join('&');
}
export async function readLongPoll(op, init, limit, message, controller, admits, self = false) {
  const encoder = new TextEncoder(), { cursor, from, sameCursorEvent } = op.longPoll;
  const failed = (kind, text) => ({ kind, status: 0, headers: '', body: encoder.encode(text) });
  const aborted = () => failed(4, 'request aborted');
  const replied = () => controller.replied?.();
  const noEvent = () => { replied(); message({ event: LONG_POLL_REPLY, id: '', data: '', coalesced: 0, received: performance.now() }); };
  const pause = (ms) => new Promise(resolve => {
    if (controller.signal.aborted) return resolve();
    const done = () => { clearTimeout(timer); controller.signal.removeEventListener('abort', done); resolve(); };
    const timer = setTimeout(done, ms);
    controller.signal.addEventListener('abort', done, { once: true });
  });
  // The cursor at `from`: a string, or a whole number within 2^53; `undefined` for none, an Error for one no host carries.
  const cursorOf = (text) => {
    let at; try { at = JSON.parse(text); } catch { return undefined; }
    for (const part of from.split('.', 2)) { if (at == null || typeof at !== 'object' || Array.isArray(at) || !Object.hasOwn(at, part)) return undefined; at = at[part]; }
    // (a lone surrogate would not survive the URL or a native host's JSON: no host could carry it)
    if (typeof at === 'string') return encoder.encode(at).length > 4096 || /[\u0000-\u001f\u007f-\u009f]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/.test(at) ? Error("a long poll's cursor is at most 4096 bytes, with no control characters") : at;
    if (typeof at === 'number') return Number.isSafeInteger(at) ? String(at) : Error("a long poll's numeric cursor is a whole number within 2^53: send a larger one as a string");
    return undefined;
  };
  let url = new URL(op.url), failures = 0;
  for (;;) {
    if (controller.signal.aborted) return aborted();
    if (!admits(url.href)) { replied(); return failed(2, "outside the app's grants (net.fetch)"); }
    const asked = url.searchParams.get(cursor), askedAt = performance.now();
    const floor = () => Math.max(0, Math.ceil(longPollTiming.heartbeatMs - (performance.now() - askedAt)));
    const deadline = op.timeoutMs === undefined ? null : AbortSignal.timeout(op.timeoutMs);
    const signal = deadline ? AbortSignal.any([controller.signal, deadline]) : controller.signal;
    let wait, error = null;
    try {
      if (takeFault(url.href)) throw new TypeError(faultMessage(url.href));
      const options = { ...init, signal };
      const response = globalThis.__exactFetchSelf !== false && self && !globalThis.__exactRender ? await fetch(sameOriginRequest(new Request(url.href, options)), undefined, admits) : await fetch(url.href, options, admits);
      const drop = () => response.body?.cancel().catch(() => {});
      if (!response.url && response.type !== 'opaqueredirect') {
        drop(); replied();
        return failed(2, "outside the app's grants (net.fetch): response URL is unavailable");
      }
      if (response.url && !admits(response.url)) { drop(); replied(); return failed(2, `outside the app's grants (net.fetch): redirected to ${new URL(response.url).origin}`); }
      const status = response.status, type = response.headers.get('content-type') ?? '';
      // Judged by status and headers first: a reply that asks again, or an event stream, is never read.
      if (status === 204 || status === 304) { drop(); failures = 0; noEvent(); wait = floor(); }
      else if (BUSY.includes(status)) {
        drop(); noEvent();
        const after = retryAfter(response.headers.get('retry-after'));
        if (after != null) failures++;
        else { const base = Math.min(1000 * 2 ** Math.min(failures, 5), 30000); failures++; wait = Math.round(base * (0.8 + 0.4 * Math.random())); }
        wait = Math.max(after ?? wait, floor()); error = `HTTP ${status}`;
      } else if (status >= 200 && status <= 299 && /^text\/event-stream\s*(;|$)/i.test(type)) {
        drop(); replied(); return failed(2, "an event stream under exactLongPoll: a long poll's replies are JSON");
      } else {
        const bytes = await boundedHttpBody(response, limit);
        const headers = [...response.headers].map(([k, v]) => `${k}: ${v}`).join('\n');
        if (status < 200 || status > 299) { replied(); return { kind: 0, status, headers, headersObj: response.headers, body: bytes }; }
        failures = 0;
        const text = new TextDecoder().decode(bytes);
        if (/^[ \t\n\r]*$/.test(text)) { noEvent(); wait = floor(); }
        else {
          const next = cursorOf(text);
          if (next instanceof Error) { replied(); return failed(2, next.message); }
          if (next === undefined) { replied(); return { kind: 0, status, headers, headersObj: response.headers, body: bytes }; }
          if (!sameCursorEvent && asked === next) { noEvent(); wait = floor(); }
          else {
            if (controller.signal.aborted) return aborted();
            replied();
            message({ event: '', id: next, data: text, coalesced: 0, received: performance.now() });
            setQueryValue(url, cursor, next);
            continue;
          }
        }
      }
    } catch (e) {
      if (globalThis.__exactRender && e?.renderDeferred) return { refused: e.message };
      if (controller.signal.aborted) return aborted();
      if (e?.kind === 'Refused') { replied(); return failed(2, String(e.message)); }
      error = deadline?.aborted ? `the request timed out after ${op.timeoutMs} ms` : String(e?.message ?? e) || 'a network error';
      const base = Math.min(1000 * 2 ** Math.min(failures, 5), 30000);
      failures++;
      wait = Math.max(Math.round(base * (0.8 + 0.4 * Math.random())), floor());
    }
    if (error) controller.retrying = { attempt: failures, at: performance.now() + wait, error };
    await pause(wait);
    delete controller.retrying;
  }
}

// An HTTP stream's idle timeout (LLP 1016.000 D11), as `readSocket`'s: counted from the request, each read of the
// body heard and its head not, nothing counted between `hold` and the next `heard`. When it passes, `signal` aborts
// the request and the stream ends as a Timeout. It claims the end only if `controller` has not let the stream go, so
// `passed` stays true whatever the abort it made then produces, a cancel from the mapper it reaches included.
function quietFor(ms, controller) {
  if (ms === undefined) return null;
  const stop = new AbortController();
  let timer = null;
  const quiet = {
    signal: stop.signal,
    get passed() { return stop.signal.aborted; },
    heard() { clearTimeout(timer); if (!stop.signal.aborted) timer = setTimeout(() => { if (!controller.signal.aborted) stop.abort(); }, ms); },
    hold() { clearTimeout(timer); },
  };
  quiet.heard();
  return quiet;
}

// The transport belongs to the resource's abort controller (LLP 1016.000).
// `protocol` opts the JS TypeScript adapter into D7: ordered frames, binary
// too, and a private transport handle; the other adapters only listen, to
// text messages delivered as batches (D4).
// `idleMs` (LLP 1016.000 D11): the socket ends as a Timeout (kind 10) when nothing has arrived for that long, in real
// time, its opening and each complete message counting, from the moment it is asked.
export function readSocket(url, limit, message, controller, protocol, idleMs, protocols) {
  // A two-way socket's frames wait at most 256 (D7), a receive-only one's messages 4096 (D4).
  const encoder = new TextEncoder(), MAX_BYTES = 1048576, MAX_FRAMES = protocol ? 256 : 4096;
  const failed = (kind, text) => ({ kind, status: 0, headers: '', body: encoder.encode(text) });
  return new Promise((resolve) => {
    let socket, opened = false, ended = false, timer = null, queue = [], stamps = [], bytes = 0, sent = 0, quiet = null;
    // A two-way socket's frames commit one by one (D7); a receive-only one's waiting messages, as one batch.
    const flush = () => {
      clearTimeout(timer); timer = null;
      if (ended) return;
      const frames = queue.map((data, i) => ({ event: '', id: '', data, coalesced: 0, protocol: socket.protocol, received: stamps[i] }));
      queue = []; stamps = []; bytes = 0;
      if (protocol) frames.forEach(m => { if (!ended) message(m); });
      else batch(message, frames);
    };
    const end = (outcome) => {
      if (ended) return;
      ended = true; clearTimeout(timer); clearTimeout(quiet); queue = []; stamps = []; bytes = 0;
      controller.signal.removeEventListener('abort', abort);
      try { socket?.close(1000); } catch {}
      resolve(outcome);
    };
    const abort = () => end(failed(4, 'request aborted'));
    // What it had accepted is delivered first; the timeout then ends it, before the close this end sends is answered.
    const heard = () => { if (idleMs === undefined || ended) return; clearTimeout(quiet); quiet = setTimeout(() => { flush(); end(failed(10, `nothing arrived for ${idleMs} ms`)); }, idleMs); };
    if (controller.signal.aborted) return abort();
    try { socket = new WebSocket(url, socketProtocols(protocols)); } catch (error) { return end(failed(1, String(error?.message ?? error))); }
    socket.binaryType = 'arraybuffer';
    controller.signal.addEventListener('abort', abort);
    heard();
    const check = size => {
      if (ended || socket.readyState !== 1) throw new DOMException('the socket is not open', 'InvalidStateError');
      if (!protocol.admit()) throw new Error("outside the app's grants (net.websocket)");
      if (socket.bufferedAmount + size > MAX_BYTES) throw new DOMException('socket buffer exceeds 1 MiB', 'QuotaExceededError');
    };
    protocol?.socket(Object.freeze({
      get readyState() { return ended ? 3 : socket.readyState; },
      get bufferedAmount() { return ended ? 0 : socket.bufferedAmount; },
      get sent() { return sent; },
      check,
      send(data) {
        const size = typeof data === 'string' ? encoder.encode(data).length : data.byteLength;
        check(size); socket.send(data); sent++;
      },
      close(code = 1000, reason = '') {
        check(0);
        if (code !== 1000 && (!Number.isInteger(code) || code < 3000 || code > 4999)) throw new DOMException('invalid socket close code', 'InvalidAccessError');
        if (typeof reason !== 'string' || encoder.encode(reason).length > 123) throw new SyntaxError('socket close reason exceeds 123 UTF-8 bytes');
        socket.close(code, reason);
      },
    }));
    socket.onopen = () => {
      if (ended) return;
      opened = true; heard();
      if (protocol) message({ event: 'open', id: '', data: '', coalesced: 0, protocol: socket.protocol });
    };
    socket.onmessage = (e) => {
      if (ended) return;
      heard();
      if (!protocol && typeof e.data !== 'string') return end(failed(2, "a binary message: a socket's messages are text"));
      const size = typeof e.data === 'string' ? encoder.encode(e.data).length : e.data.byteLength;
      if (size > limit) {
        flush();
        return end(failed(2, 'a message exceeds the response ceiling'));
      }
      if (queue.length >= MAX_FRAMES || bytes + size > MAX_BYTES + limit) {
        flush();
        return end(failed(2, `socket receive queue exceeds ${protocol ? '256 frames' : '4096 messages'} or 1 MiB`));
      }
      queue.push(e.data); stamps.push(performance.now()); bytes += size;
      timer ??= setTimeout(flush, 0);
    };
    socket.onclose = (e) => {
      flush();
      const outcome = failed(1, !opened ? 'the socket did not open' : e.reason ? `the socket closed (${e.code}: ${e.reason})` : `the socket closed (${e.code})`);
      if (protocol && opened) outcome.close = { code: e.code, reason: e.reason, wasClean: e.wasClean };
      end(outcome);
    };
  });
}

// `waiting()` is the work still counted; a promise it drops (a ticket the
// runner let go of) stops holding the wait at the next commit or settle.
export async function waitForInflight(waiting, deadline) {
  for (let now = waiting(); now.length; now = waiting()) {
    const remaining = deadline - performance.now();
    if (remaining <= 0) return false;
    let timer;
    const completed = await Promise.race([
      Promise.race(now).then(() => true),
      new Promise((resolve) => { timer = setTimeout(() => resolve(false), remaining); }),
    ]);
    clearTimeout(timer);
    if (!completed) return false;
  }
  return true;
}

import { bundledAsset, admitsNetwork, admittingGrant, admitsFetchHop, isSelfGrant, sameOriginRequest, fetchConnectSrc, selfWithoutPage, coversPath, grantError, scopedGrantSet } from './grant-admission.js';
import { answeredFetch, countFault, countStreamFailureByPrefix, countStreamFault, decodeBase64, faultMessage, immutableHeaders, matchFault, matchStreamFault, takeFault } from './faults.js';
import { reachRefusal, redirectFor, UNATTRIBUTED } from './address-space.js';

// Network and page-module requests share admission and the byte ceiling.
// Called after the enclosing batch, so even an immediate refusal cannot re-enter it.
export async function request(op, { grantSet, loadPageNative, moduleLoader, localAssetURL, controllers, controller = new AbortController(), active = () => true, message = () => {}, bodyFile, bodyTarget, protocol }) {
  const encoder = new TextEncoder();
  const failed = (kind, message) => ({ kind, status: 0, headers: '', body: encoder.encode(String(message?.message ?? message)) });
  // `bodyBytes`: a stream's inline body as its bytes (`streamed`); `body`, base64, as the wasm host's batch gives it.
  let { url } = op;
  const { method, headers, body, cache } = op, bytes = op.bodyBytes?.length ? op.bodyBytes : null;
  if (!active()) return failed(4, 'request source unloaded');
  // An upload is an http: or https: request (LLP 1016.000 D10), whatever the scheme otherwise means here.
  if (op.upload && /^[a-z][a-z0-9+.-]*:/i.test(url) && !/^https?:/i.test(url)) return failed(2, /^wss?:/i.test(url) ? 'exactUploadProgress: a WebSocket sends no body' : 'exactUploadProgress: an upload is an http: or https: request');
  const native = url === 'exact-native:';
  const effective = scopedGrantSet(grantSet, op.scope), invalid = grantError(effective);
  const asset = !op.stream && method === 'GET' && !body && !bytes && Object.keys(headers).length === 0 && bundledAsset(url);
  if (!native && !asset) {
    try { url = globalThis.__exactRender ? new Request(url).url : new URL(url, globalThis.document?.baseURI ?? globalThis.location?.href).href; }
    catch (error) { return failed(error?.kind === 'Refused' ? 2 : 1, error); }
    if (url !== op.url) op = { ...op, url };
  }
  // A long poll no host may run (LLP 1016.000 D8) is refused before anything else is tried: a native call, a socket.
  const pollRefusal = op.longPoll && longPollRefusal(op, method, body || bytes);
  if (pollRefusal) return failed(2, pollRefusal);
  const socket = op.stream && /^wss?:/i.test(url), capability = socket ? 'net.websocket' : 'net.fetch';
  if (op.protocols?.length && !socket) return failed(2, 'exactProtocols: only a WebSocket stream takes protocols');
  // An idle timeout is a WebSocket, event or byte stream's (LLP 1016.000 D11), refused before any other path is taken.
  if (op.idleTimeoutMs !== undefined && (!op.stream || op.longPoll || op.upload || (/^[a-z][a-z0-9+.-]*:/i.test(url) && !/^(wss?|https?):/i.test(url))))
    return failed(2, 'only a WebSocket, event or byte stream takes an idle timeout');
  if (op.idleTimeoutMs !== undefined && (!Number.isInteger(op.idleTimeoutMs) || op.idleTimeoutMs < 1 || op.idleTimeoutMs > 3600000)) return failed(2, 'an idle timeout must be 1 to 3600000 ms');
  // `exactStreamOpen` (LLP 1016.000 D12): only an HTTP(S) event or byte stream takes it.
  if (op.streamOpen && (!op.stream || op.longPoll || op.upload || socket || (/^[a-z][a-z0-9+.-]*:/i.test(url) && !/^https?:/i.test(url))))
    return failed(2, 'exactStreamOpen: only an HTTP event or byte stream takes exactStreamOpen');
  if (invalid) return failed(2, invalid);
  const grant = native || asset ? null : admittingGrant(effective, url, socket ? 'websocket' : 'fetch');
  const self = globalThis.__exactFetchSelf !== false && isSelfGrant(effective, grant);
  if (!native && !asset && !grant) {
    if (globalThis.__exactRender && admittingGrant(effective, url, socket ? 'websocket' : 'fetch', false))
      return { refused: "fetch() outside the render server's grants" };
    return failed(2, globalThis.__exactFetchSelf !== false && !socket && selfWithoutPage(effective, url) ? "outside the app's grants (net.fetch): net.fetch self needs a trusted HTTP(S) page URL" : `outside the app's grants (${capability})`);
  }
  // LLP 1133.036 D6: a tool's, a wake's or the device's reach to a less public address space waits for the person.
  const unreached = native || asset ? null : reachRefusal(url, op.origin, op.reachState);
  if (unreached) return failed(2, `NotAllowedError: ${unreached}`);
  // The line that admitted a stream, for `state.streams`.
  if (op.stream && grant) controller.grant = grant;
  // A body written to a file (`exactBodyTo`) may name up to 1 GiB: it is not held in memory.
  if (op.nativeHttp === 'independent' && (!Number.isInteger(op.maxResponseBytes) || op.maxResponseBytes < 1 || op.maxResponseBytes > (op.bodyTo == null ? 64 : 1024) * 1024 * 1024)) return failed(2, 'invalid independent HTTP response limit');
  if (native) {
    let response;
    try {
      const module = await loadPageNative();
      if (!active()) return failed(4, 'request source unloaded');
      response = new Response(await module.later(body));
    }
    catch (error) { response = new Response(String(error?.message ?? error), { status: 500 }); }
    try { return { kind: 0, status: response.status, headers: '', body: await boundedHttpBody(response, op.maxResponseBytes) }; }
    catch (error) { return failed(2, error); }
  }
  // A long poll asks again and again on its own (D8): an HTTP GET, no body, JSON replies; checked before a socket opens.
  if (op.longPoll) {
    const accept = headers.some(([k]) => k.toLowerCase() === 'accept') ? headers : [...headers, ['accept', 'application/json']];
    controllers.add(controller);
    try {
      return await readLongPoll(op, { method: 'GET', headers: accept, credentials: op.credentials, redirect: redirectFor(op.origin, op.redirect ?? 'follow', op.reachState), cache: cache === undefined ? 'no-store' : cache, ...(op.mode !== undefined ? { mode: op.mode } : cache === 'only-if-cached' ? { mode: 'same-origin' } : {}) },
        op.maxResponseBytes ?? 1024 * 1024, message, controller, (u, render) => active() && admitsFetchHop(scopedGrantSet(grantSet, op.scope), u, self, render, url), self);
    } finally { controllers.delete(controller); delete controller.retrying; }
  }
  // A socket is a stream whose URL is `ws:` or `wss:` (its grant was
  // `net.websocket`, above); its method, headers and body are not sent.
  if (socket && op.bodyFrom != null) return failed(2, 'exactBodyFrom: a WebSocket sends no body');
  if (socket) {
    controller.streamUrl = url;
    return readSocket(url, op.maxResponseBytes ?? 1024 * 1024, message, controller, protocol && { ...protocol, admit: () => active() && admitsNetwork(scopedGrantSet(grantSet, op.scope), url, 'websocket') }, op.idleTimeoutMs, op.protocols);
  }
  let decodedBody = bytes ?? undefined;
  try { if (body && !bytes) decodedBody = Uint8Array.from(atob(body), c => c.charCodeAt(0)); }
  catch (error) { return failed(4, `invalid request body: ${error}`); }
  // A deadline for the whole exchange (Request::timeout_ms): kind 10 when it
  // passes (9 is an auth session's delivery, glue.js). A body read from a file
  // counts against it.
  if (op.timeoutMs !== undefined && (!Number.isInteger(op.timeoutMs) || op.timeoutMs < 1 || op.timeoutMs > 3600000)) return failed(2, 'a request timeout must be 1 to 3600000 ms');
  // @ref LLP 1103 — scripted HTTP stream fixture (`answer stream`): checked after
  // grants, reach, and request limits, before any file I/O or live network call.
  const streamFixture = op.stream && !op.longPoll && !op.upload && !socket && !asset && /^https?:/i.test(url) && matchStreamFault(url, method);
  if (streamFixture) {
    if (op.bodyFrom != null) return failed(2, 'answer stream does not support exactBodyFrom');
    if (op.bodyTo != null) return failed(2, 'answer stream does not support exactBodyTo');
    if (controller.signal.aborted) return failed(4, 'request aborted');
    const checkInit = { method, headers, credentials: op.credentials, redirect: redirectFor(op.origin, op.redirect ?? 'follow', op.reachState), cache: cache === undefined ? 'default' : cache, ...(op.mode !== undefined ? { mode: op.mode } : cache === 'only-if-cached' ? { mode: 'same-origin' } : {}), signal: controller.signal };
    if (decodedBody) checkInit.body = decodedBody;
    let asked;
    try {
      asked = new Request(url, checkInit);
      if (globalThis.__exactFetchSelf !== false && self && !globalThis.__exactRender) sameOriginRequest(asked);
    } catch (error) {
      return failed(error?.kind === 'Refused' ? 2 : 1, error);
    }
    const reqUrl = new URL(asked.url), origin = globalThis.location?.origin, cross = origin !== reqUrl.origin;
    if ((cross && asked.mode === 'same-origin') || asked.cache === 'only-if-cached') return failed(1, 'TypeError: Failed to fetch');
    if (cross && asked.mode === 'no-cors') return failed(2, "outside the app's grants (net.fetch): response URL is unavailable");
    const spec = streamFixture.stream;
    const streamPrefix = streamFixture.prefix, streamMethod = streamFixture.method ?? null;
    const isBuffered = spec.body !== undefined || /^HEAD$/i.test(method);
    if (isBuffered) {
      const bodyBytes = spec.body !== undefined && !/^HEAD$/i.test(method) && ![204, 205, 304].includes(spec.status) ? encoder.encode(spec.body) : new Uint8Array();
      const limit = op.maxResponseBytes ?? 1024 * 1024;
      if (bodyBytes.length > limit) return failed(2, "answer stream exceeds the request's maxResponseBytes");
      const afterMs = spec.body !== undefined ? (spec.afterMs ?? 0) : 0;
      const makeBuffered = () => {
        const headersObj = immutableHeaders(spec.headers);
        const headerText = [...headersObj].map(([k, v]) => `${k}: ${v}`).join('\n');
        return { kind: 0, status: spec.status, headers: headerText, headersObj, body: bodyBytes };
      };
      if (afterMs > 0) {
        if (globalThis.__exactRender) return { refused: 'answer stream is driven on the page' };
        // Web Wasm target: hand off delayed buffered reply to Runner (`kind == 12`) so hit/failure
        // accounting happens only when the delayed reply actually lands (never if aborted early).
        if (!controller.clock?.clock) {
          return { kind: 12, status: 0, headers: '', body: encoder.encode(JSON.stringify({ prefix: streamPrefix, method: streamMethod, stream: spec })) };
        }
        // Web JS target: mark ticket unwaited on I/O and wait on a `data: true` virtual timer so
        // `clock settle` and `clock +<ms>` advance to `due` without spinning on `inflight.n`.
        const rt = controller.clock, rtClock = rt.clock, due = rtClock.now + afterMs;
        controller.fixtureOpened?.();
        controllers.add(controller);
        try {
          return await new Promise(resolve => {
            let entry = null, done = false;
            const finish = (outcome, sync = false) => {
              if (done) return;
              done = true;
              controllers.delete(controller);
              controller.signal.removeEventListener('abort', onAbort);
              if (entry) { const idx = rtClock.timers.indexOf(entry); if (idx >= 0) rtClock.timers.splice(idx, 1); entry = null; }
              if (sync) controller.finishFixture?.(outcome);
              resolve(outcome);
            };
            const onAbort = () => finish(failed(4, 'request aborted'));
            controller.signal.addEventListener('abort', onAbort, { once: true });
            if (controller.signal.aborted || !active()) return finish(failed(4, 'request aborted'));
            entry = {
              due, once: true, data: true,
              live: () => !controller.signal.aborted && active(),
              action() {
                entry = null;
                if (controller.signal.aborted || !active()) { finish(failed(4, 'request aborted'), true); return true; }
                countStreamFault(url, streamFixture);
                finish(makeBuffered(), true);
                return true;
              },
            };
            rtClock.timers.push(entry);
            if (!rtClock.agent) rt.drive?.();
          });
        } finally { controllers.delete(controller); }
      }
      if (controller.signal.aborted || !active()) return failed(4, 'request aborted');
      countStreamFault(url, streamFixture);
      return makeBuffered();
    }
    if (globalThis.__exactRender) return { refused: 'answer stream is driven on the page' };
    countStreamFault(url, streamFixture);
    // Web Wasm target: hand off streaming 2xx schedule to Runner's virtual clock (`kind == 12`).
    // Runner takes request metadata (streamOpen, bytes, idleTimeoutMs, maxResponseBytes, url) from its own pending Request.
    if (!controller.clock?.clock) {
      return { kind: 12, status: 0, headers: '', body: encoder.encode(JSON.stringify({ prefix: streamPrefix, method: streamMethod, stream: spec })) };
    }
    // Web JS target: drive streaming 2xx schedule and virtual idle timeout on `rt.clock`.
    const rt = controller.clock, rtClock = rt.clock, limit = op.maxResponseBytes ?? 1024 * 1024;
    const bufferedBytes = spec.mode === 'bytes' && !protocol?.bytes;
    const eofMsg = spec.mode === 'bytes' ? 'the byte stream ended' : 'the event stream ended';
    controller.streamUrl = url;
    controllers.add(controller);
    try {
      if (op.streamOpen && !bufferedBytes) {
        message({ event: 'open', id: '', data: '', coalesced: 0, head: true, status: spec.status, headers: immutableHeaders(spec.headers), received: performance.now() });
        if (controller.signal.aborted || !active()) return failed(4, 'request aborted');
      }
      const bufChunks = [];
      let bufTotal = 0;
      const makeMsg = step => {
        if (step.kind === 'event') {
          if (utf8Length(step.data) > limit) return { error: 'stream message exceeds limit' };
          return { event: step.name ?? '', id: step.id ?? '', data: step.data, coalesced: 0, received: performance.now() };
        }
        const raw = decodeBase64(step.base64);
        if (raw.byteLength > limit) return { error: 'stream message exceeds limit' };
        return { event: '', id: '', data: raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength), coalesced: 0, received: performance.now() };
      };
      const openedAt = rtClock.now;
      let lastHeard = openedAt, nextStep = 0;
      const deliverAt = dueAfterMs => {
        const batch = [];
        while (nextStep < spec.steps.length && spec.steps[nextStep].afterMs === dueAfterMs) {
          const step = spec.steps[nextStep];
          if (step.kind === 'end' || step.kind === 'fail') break;
          if (bufferedBytes) {
            const raw = decodeBase64(step.base64);
            if (bufTotal + raw.byteLength > limit) return { end: failed(2, "answer stream exceeds the request's maxResponseBytes") };
            bufChunks.push(raw);
            bufTotal += raw.byteLength;
            lastHeard = rtClock.now;
            nextStep++;
          } else {
            const m = makeMsg(step);
            if (m.error) return { end: failed(2, m.error) };
            batch.push(m);
            nextStep++;
          }
        }
        if (batch.length) {
          for (let i = 0; i < batch.length; i++) message({ ...batch[i], more: i < batch.length - 1 });
          lastHeard = rtClock.now;
          if (controller.signal.aborted || !active()) return { end: failed(4, 'request aborted') };
        }
        if (nextStep < spec.steps.length && spec.steps[nextStep].afterMs === dueAfterMs) {
          const term = spec.steps[nextStep++];
          if (term.kind === 'fail') { countStreamFailureByPrefix(streamPrefix, streamMethod, url); return { end: failed(1, term.message) }; }
          if (term.kind === 'end') {
            if (bufferedBytes) {
              const joined = new Uint8Array(bufTotal);
              let at = 0;
              for (const b of bufChunks) { joined.set(b, at); at += b.byteLength; }
              const headersObj = immutableHeaders(spec.headers);
              const headerText = [...headersObj].map(([k, v]) => `${k}: ${v}`).join('\n');
              return { end: { kind: 0, status: spec.status, headers: headerText, headersObj, body: joined } };
            }
            return { end: failed(1, eofMsg) };
          }
        }
        return null;
      };
      const leading = deliverAt(0);
      if (leading) return leading.end;
      controller.fixtureOpened?.();
      return await new Promise(resolve => {
        let entry = null, done = false;
        const finish = (outcome, sync = false) => {
          if (done) return;
          done = true;
          controllers.delete(controller);
          controller.signal.removeEventListener('abort', onAbort);
          if (entry) { const idx = rtClock.timers.indexOf(entry); if (idx >= 0) rtClock.timers.splice(idx, 1); entry = null; }
          if (sync) controller.finishFixture?.(outcome);
          resolve(outcome);
        };
        const onAbort = () => finish(failed(4, 'request aborted'));
        controller.signal.addEventListener('abort', onAbort, { once: true });
        if (controller.signal.aborted || !active()) return finish(failed(4, 'request aborted'));
        const scheduleNext = () => {
          if (done) return;
          const stepDue = nextStep < spec.steps.length ? openedAt + spec.steps[nextStep].afterMs : Infinity;
          const idleDue = op.idleTimeoutMs != null ? lastHeard + op.idleTimeoutMs : Infinity;
          const due = Math.min(stepDue, idleDue);
          if (!Number.isFinite(due)) return;
          entry = {
            due, once: true, data: false, streamFixture: true,
            action() {
              entry = null;
              if (controller.signal.aborted || !active()) { finish(failed(4, 'request aborted'), true); return true; }
              if (idleDue <= stepDue) {
                countStreamFailureByPrefix(streamPrefix, streamMethod, url);
                finish(failed(10, `nothing arrived for ${op.idleTimeoutMs} ms`), true);
                return true;
              }
              const res = deliverAt(spec.steps[nextStep].afterMs);
              if (res) finish(res.end, true);
              else scheduleNext();
              return true;
            },
          };
          rtClock.timers.push(entry);
          if (!rtClock.agent) rt.drive?.();
        };
        scheduleNext();
      });
    } finally { controllers.delete(controller); }
  }
  // `exactBodyFrom`'s checks, made before anything is read: a refusal, or null.
  const fileBodyRefusal = () => {
    if (!bodyFile) return failed(3, `exactBodyFrom ${op.bodyFrom}: this host has no app files (no storage here)`);
    if (body || bytes) return failed(2, 'fetch: a request has one body: body or exactBodyFrom');
    if (/^(GET|HEAD)$/i.test(method)) return failed(2, 'fetch: a GET or HEAD request cannot have a body');
    if (typeof op.bodyFrom !== 'string' || !op.bodyFrom.startsWith('app:/')) return failed(2, 'exactBodyFrom must be an app:/ path');
    if (new TextEncoder().encode(op.bodyFrom).length > 4096 || /(^|\/)\.\.?(\/|$)|\0/.test(op.bodyFrom.slice(5))) return failed(2, `exactBodyFrom ${op.bodyFrom.slice(0, 256)}: an app:/ path has no . or .. segment, and is at most 4096 bytes`);
    // Refused before the storage adapters load, which an app without file grants does not ship.
    if (!coversPath(effective, 'fs.read', op.bodyFrom))
      return failed(2, `exactBodyFrom ${op.bodyFrom}: denied: fs.read ${op.bodyFrom}: no grant covers it; grant \`fs.read ${op.bodyFrom}\``);
    return null;
  };
  // A render has no storage: after the same checks, and an abort already made, the file is refused (ts-body-from.js)
  // before any timer, signal or controller is made, so nothing outlives the render on its account.
  if (globalThis.__exactRender && op.bodyFrom != null) return fileBodyRefusal() ?? (controller.signal.aborted ? failed(4, 'request aborted') : bodyFile(op.bodyFrom, effective));
  const deadline = op.timeoutMs === undefined ? null : AbortSignal.timeout(op.timeoutMs);
  // The same deadline as an instant, checked by the clock just before the request goes out:
  // a body read or grant work that held the event loop past it fires no timer first.
  const expires = op.timeoutMs === undefined ? Infinity : performance.now() + op.timeoutMs;
  const expired = () => deadline && !controller.signal.aborted && (deadline.aborted || performance.now() >= expires);
  controllers.add(controller);
  // An idle timeout counts from here, a body read from a file included.
  const quiet = quietFor(op.idleTimeoutMs, controller), quietEnd = () => failed(10, `nothing arrived for ${op.idleTimeoutMs} ms`);
  const ends = [deadline, quiet?.signal].filter(Boolean);
  const signal = ends.length ? AbortSignal.any([controller.signal, ...ends]) : controller.signal;
  // `exactBodyFrom` (LLP 1108 D6 R2): the app file, read now under the
  // request's `fs.read` grant into a Blob body (a picked file is its own
  // File, never copied into a string), or refused before anything is sent.
  let fileBody;
  if (op.bodyFrom != null) {
    // Nothing is sent on any of these ends, and the idle timeout is over with them.
    const leave = (outcome) => { quiet?.hold(); return outcome; };
    const aborted = () => leave(quiet?.passed ? quietEnd() : failed(4, 'request aborted'));
    const refused = fileBodyRefusal();
    if (refused) return leave(refused);
    // The read yields to the deadline and to letting go: nothing is sent once either has ended it.
    if (expired()) return leave(failed(10, `the request timed out after ${op.timeoutMs} ms`));
    if (signal.aborted) return aborted();
    const stopped = new Promise(resolve => signal.addEventListener('abort', resolve, { once: true }));
    const reading = bodyFile(op.bodyFrom, effective);
    reading.catch(() => {}); // a read that loses the race is nobody's
    try { fileBody = await Promise.race([reading, stopped]); }
    catch (error) { return leave(failed(error?.code === 'agent' ? 3 : 2, error)); }
    if (expired()) return leave(failed(10, `the request timed out after ${op.timeoutMs} ms`));
    if (signal.aborted) return aborted();
    if (!active()) return leave(failed(4, 'request source unloaded'));
  }
  // `exactBodyTo` (LLP 1108 D6 R2, 2026-10-26): a 2xx body goes to the app
  // file (storage-fs.js `bodyTarget`), admitted under `fs.write` with its
  // parent checked now, or refused before anything is sent.
  let target;
  if (op.bodyTo != null) {
    if (!bodyTarget) return failed(3, `exactBodyTo ${op.bodyTo}: this host has no app files (no storage here)`);
    if (typeof op.bodyTo !== 'string' || !op.bodyTo.startsWith('app:/') || new TextEncoder().encode(op.bodyTo).length > 4096 || /(^|\/)\.\.?(\/|$)|\0/.test(op.bodyTo.slice(5)))
      return failed(2, `exactBodyTo ${String(op.bodyTo).slice(0, 256)}: an app:/ path has no . or .. segment, and is at most 4096 bytes`);
    if (!coversPath(effective, 'fs.write', op.bodyTo))
      return failed(2, `exactBodyTo ${op.bodyTo}: denied: fs.write ${op.bodyTo}: no grant covers it; grant \`fs.write ${op.bodyTo}\``);
    const stopped = new Promise(resolve => signal.addEventListener('abort', () => resolve(), { once: true }));
    const opening = bodyTarget(op.bodyTo, effective);
    opening.catch(() => {}); // an opening that loses the race is nobody's
    try { target = await Promise.race([opening, stopped]); }
    catch (error) { return failed(error?.code === 'agent' ? 3 : 2, error); }
    if (!target) opening.then(t => t.close(), () => {});
    const ended = expired() ? failed(10, `the request timed out after ${op.timeoutMs} ms`) : signal.aborted ? failed(4, 'request aborted') : !active() ? failed(4, 'request source unloaded') : null;
    if (ended) { target?.close(); return ended; }
  }
  // Uploads follow every redirect; where a hop might ask the person (D6), none is sent.
  if (op.stream && op.upload) {
    try {
      if (cache === 'only-if-cached') return failed(1, 'TypeError: Failed to fetch');
      if (redirectFor(op.origin, 'follow', op.reachState) !== 'follow') return failed(2, 'NotAllowedError: an upload follows its redirects, and one could reach a less public address space before the person answers');
      const o = await upload(url, method, headers, decodedBody ?? fileBody ?? null, op.maxResponseBytes ?? 1024 * 1024, message, signal, (u, render) => admitsFetchHop(effective, u, self, render, url), op.credentials, fetchConnectSrc(effective, self), self, active);
      return o.kind === 4 && deadline?.aborted && !controller.signal.aborted ? failed(10, `the request timed out after ${op.timeoutMs} ms`) : o;
    } finally { controllers.delete(controller); }
  }
  // A browser answers a `manual` redirect with an opaque-redirect response
  // (Fetch §2.2.6: status 0, no Location)
  const init = { method, headers, credentials: op.credentials, redirect: redirectFor(op.origin, op.redirect ?? 'follow', op.reachState), cache: cache === undefined ? 'default' : cache, ...(op.mode !== undefined ? { mode: op.mode } : cache === 'only-if-cached' ? { mode: 'same-origin' } : {}), signal };
  if (decodedBody) init.body = decodedBody;
  else if (fileBody) init.body = fileBody;
  if (op.stream && !headers.some(([k]) => k.toLowerCase() === 'accept')) init.headers = [...headers, ['accept', 'text/event-stream']];
  if (op.stream && !asset && /^https?:/i.test(url)) controller.streamUrl = url;
  try {
    const early = !asset && !self && moduleLoader?.claim?.(url, init);
    // @ref LLP 1103 D1, D2 — a driver fault is a refused connection, never sent; a GET
    // `fetchEarly` already sent (before the fault was armed) is not one it decides.
    const fixture = !early && !asset && !op.stream && matchFault(url, true, method);
    if (fixture && !fixture.response) { countFault(url, fixture); return failed(1, faultMessage(url)); }
    if (!early && expired()) return failed(10, `the request timed out after ${op.timeoutMs} ms`);
    if (fixture && target) return failed(2, 'answer fetch does not support exactBodyTo');
    if (fixture && signal.aborted) return failed(4, 'request aborted');
    if (asset && globalThis.__exactRender && !globalThis.document?.URL) new Request(url);
    const asked = new Request(asset ? localAssetURL(url) : url, init);
    const checked = globalThis.__exactFetchSelf !== false && self && !globalThis.__exactRender ? sameOriginRequest(asked) : asked;
    if (asset && new URL(checked.url).origin !== location.origin) return failed(2, 'host asset left the app origin');
    const admits = (u, render) => asset && bundledAsset(url, checked.url, u) || admitsFetchHop(effective, u, self, render, url);
    const response = fixture ? answeredFetch(fixture.response, checked) : await (early || (globalThis.__exactRender
      ? fetch(checked, undefined, admits)
      : fetch(checked)));
    // A redirect that left the grants names where it led (podcast F5): the
    // browser followed it, and the response's URL is the last hop's.
    if (!response.url && response.type !== 'opaqueredirect') {
      response.body?.cancel().catch(() => {});
      return failed(2, "outside the app's grants (net.fetch): response URL is unavailable");
    }
    if (response.url && !admits(response.url)) return failed(2, `outside the app's grants (net.fetch): redirected to ${new URL(response.url).origin}`);
    // A stream reads its body as events, or a TypeScript stream's as bytes;
    // anything else is its one answer.
    // A timeout's record wins over what the abort it made produced.
    const read = async (reader) => {
      if (op.streamOpen) {
        message({ event: 'open', id: '', data: '', coalesced: 0, head: true, status: response.status, headers: response.headers, received: performance.now() });
        if (controller.signal.aborted) {
          await response.body?.cancel().catch(() => {});
          return quiet?.passed ? quietEnd() : failed(4, 'request aborted');
        }
      }
      const o = await reader(response, op.maxResponseBytes ?? 1024 * 1024, message, controller, quiet);
      return quiet?.passed ? quietEnd() : o;
    };
    if (op.stream && response.ok && response.body && /^text\/event-stream\s*(;|$)/i.test(response.headers.get('content-type') ?? ''))
      return await read(readEvents);
    if (op.stream && protocol?.bytes && response.ok && response.body)
      return await read(readBytes);
    const headerText = [...response.headers].map(([k, v]) => `${k}: ${v}`).join('\n');
    // Written: its size first, as a pseudo-header (host.rs `outcome_from`); any other reply is read as usual, at most 1 MiB.
    if (target && response.ok) return { kind: 0, status: response.status, headers: `:exact-body-to: ${await target.put(response, op.maxResponseBytes ?? 1024 * 1024 * 1024)}\n${headerText}`, body: new Uint8Array() };
    const result = { kind: 0, status: response.status, headers: headerText, headersObj: response.headers, body: await boundedHttpBody(response, target ? Math.min(op.maxResponseBytes ?? 1024 * 1024, 1024 * 1024) : op.maxResponseBytes, quiet?.heard) };
    if (fixture) {
      if (expired()) return failed(10, `the request timed out after ${op.timeoutMs} ms`);
      if (signal.aborted) return failed(4, 'request aborted');
      countFault(url, fixture);
      if (fixture.response.afterMs) result.afterMs = fixture.response.afterMs;
    }
    return result;
  } catch (error) {
    if (globalThis.__exactRender && error?.renderDeferred) return { refused: error.message };
    // Whichever ended it first: the combined signal keeps the first reason.
    if (deadline && signal.aborted && signal.reason === deadline.reason) return failed(10, `the request timed out after ${op.timeoutMs} ms`);
    if (quiet?.passed) return quietEnd();
    // A store that would not take a written body (`Unavailable`) refuses it, as natively.
    return failed(controller.signal.aborted ? 4 : error?.kind === 'Refused' || error?.kind === 'Unavailable' ? 2 : 1, error);
  }
  finally { controllers.delete(controller); target?.close(); quiet?.hold(); }
}

// A stream on the JS target (host/web-js: rust-data.js, ts-data.js): `request`
// over a source's request with the wasm host's admission and ownership.
// Only the TypeScript adapter opts into ordered protocol frames (D7) and
// byte streams. An inline body goes as its bytes, copied once. `req.origin`
// is the asking commit's (LLP 1133.036 D6); a request without one is
// checked as a non-app one is, never taken for the app's.
export function streamed(req, grantSet, message, controller, bodyFile, protocol) {
  return request({ method: req.method ?? 'GET', url: req.url, headers: req.headers ?? [], credentials: req.credentials, body: '', bodyBytes: req.raw?.length ? Uint8Array.from(req.raw) : undefined, bodyFrom: req.bodyFrom, cache: req.forced && req.cache !== 'no-store' ? 'reload' : req.cache, mode: req.mode, redirect: req.redirect, longPoll: req.longPoll, upload: req.upload, timeoutMs: req.timeoutMs, idleTimeoutMs: req.idleTimeoutMs, protocols: req.protocols, stream: true, streamOpen: req.streamOpen, maxResponseBytes: req.maxResponseBytes, scope: req.scope, origin: req.origin ?? UNATTRIBUTED },
    { grantSet, controllers: new Set(), controller, message, bodyFile, protocol, localAssetURL: url => new URL(url, location.href).href,
      loadPageNative: () => Promise.reject(new Error('a stream is not a page-module request')) })
    .then(outcome => controller.dropped ? { kind: 1, status: 0, headers: '', body: new TextEncoder().encode('stream dropped by test') } : outcome)
    .finally(() => { delete controller.streamUrl; });
}

if (globalThis.exact) globalThis.exact.httpHelpers = { boundedHttpBody, waitForInflight, request };
