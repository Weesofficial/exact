// Pages rendered by the JavaScript runtime itself, under Bun (`--render js`,
// LLP 1071): the app's generated module runs against a small DOM
// (`dom.js`), in a fresh VM context per render, with the app's own data
// source (TypeScript, or the Rust module's wasm), until nothing is in flight
// or the deadline passes. Its fetches share an HTTP cache (`http-cache.mjs`). Its document, head and checkpoint are composed
// over the built shell as the Rust render host composes them
// (`host/render/src/page.rs` `page_js`), so the page adopts the same way.
//
//   bun host/web-js/render.mjs <dist> --build                      pages for render=build routes, robots.txt, sitemap.xml
//   bun host/web-js/render.mjs <dist> <location>…                  print pages
//   bun host/web-js/render.mjs <dist> --serve [--port 8830]        the site, as `serve` serves it (host/web/serve.mjs)
import { parseFaults } from '../web/faults.js';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import vm from 'node:vm';
import { brotliCompressSync, createBrotliCompress, constants } from 'node:zlib';
import { createCSS, createDocument, esc } from './dom.js';
import { cachingFetch, directives, FRESH } from './http-cache.mjs';
import { canonical, matchPattern, mountedHref, withBase } from './route-pattern.js';
import { select, tokens } from './page-style.mjs';
import { buildPageFiles, pageRoute, writeCrawlerFiles } from '../web/crawl.mjs';
import { buildBase, generationOf, treeAt, withGenerationBase } from '../web/generations.mjs';
import { lockHeld } from '../web/build-lock.mjs';

const DEADLINE = 3000;
const requestCredentials = (input, init) => {
  const given = init?.credentials;
  return String(given === undefined ? input instanceof Request ? input.credentials : 'same-origin' : given);
};
// Promise reactions and async functions run outside the host's callback wrapper. Their promise's realm owns the
// rejection; an Error's realm also identifies a callback chained from a host promise, such as a response body read.
const rejectionOwners = new WeakMap();
const rejectionOwner = value => {
  while (value && (typeof value === 'object' || typeof value === 'function')) {
    const owner = rejectionOwners.get(value);
    if (owner) return owner;
    value = Object.getPrototypeOf(value);
  }
};
const unhandledRejection = (error, promise) => {
  const report = rejectionOwner(promise) ?? rejectionOwner(error);
  if (report) report(error);
  // Installing a listener disables Bun's default fatal handling. Keep that handling for rejections outside a render
  // when no other listener handles them. Disposed realms still own theirs, so they cannot affect another request.
  else if (process.listenerCount('unhandledRejection') === 1) throw error;
};
const realmPrototypes = new vm.Script('[Promise.prototype, Error.prototype]');
// `html` with each script element's text blanked, the same length, so the shell's places (its root, entry and
// preloads) are found only in its own markup: a script's text, an `--inline` bundle's or a `host.web.head` entry's, may
// spell any of them. A script element starts where HTML's tokenizer starts one (HTML, 13.2.5 "Tokenization"): a
// `<script` start tag in markup, not inside a comment, a quoted attribute value, or the text of an element HTML reads
// as raw text or RCDATA (`style`, `title`, `textarea`, …), which may hold that spelling. Its text runs from the start
// tag's `>` to the first `</script` followed by whitespace, `/` or `>` ("Script data state" and the end tag states
// after it): an entry's text holds no `<!--` (scripts/web-head.mjs), so the escaped states that could pass over that end
// tag are never entered. As page.rs `blanked`.
const RAW_TEXT = new Set(['style', 'title', 'textarea', 'xmp', 'iframe', 'noembed', 'noframes', 'noscript']);
const blanked = (html) => {
  // ASCII case only, so every offset is the shell's.
  const lower = html.replace(/[A-Z]+/g, (s) => s.toLowerCase()), endsName = (c) => c !== undefined && '\t\n\f\r />'.includes(c);
  let out = '', kept = 0, at = 0;
  while ((at = lower.indexOf('<', at)) >= 0) {
    if (lower.startsWith('<!--', at)) { const end = lower.indexOf('-->', at + 4); at = end < 0 ? lower.length : end + 3; continue; }
    const name = /^<([a-z][^\t\n\f\r />]*)/.exec(lower.slice(at, at + 32))?.[1];
    if (!name) { at++; continue; }
    // The start tag's `>`, past its quoted attribute values.
    let end = at + 1 + name.length, quote = null;
    for (; end < lower.length; end++) {
      const c = lower[end];
      if (quote) { if (c === quote) quote = null; } else if (c === '"' || c === "'") quote = c; else if (c === '>') break;
    }
    at = end + 1;
    if (name !== 'script' && !RAW_TEXT.has(name)) continue;
    // Its text, to the first end tag of its name followed by whitespace, `/` or `>`.
    let close = at;
    while ((close = lower.indexOf('</' + name, close)) >= 0 && !endsName(lower[close + 2 + name.length])) close += 2 + name.length;
    if (close < 0) break;
    if (name === 'script') { out += html.slice(kept, at) + ' '.repeat(close - at); kept = close; }
    at = close;
  }
  return out + html.slice(kept);
};
/** The shell's root, found in `seen` (`blanked`), and its entry after it, which the build marks: `data-entry` with the
 * entry's `src`, or, in an `--inline` shell, which holds the bundle, naming it. A page puts its checkpoint there, and the
 * checkpoint names the entry's URL, `entryURL`, for its capture script to load (page.rs `js_entry`, LLP 1153.004 D4);
 * `entry` is -1 where there is none. The root carries what the build wrote on it: `data-audio-session` (LLP 1096 D7). */
export function shellPlaces(seen) {
  const ROOT = /<div id="exact-root"( data-audio-session="[a-z-]+")?><\/div>/.exec(seen);
  const ENTRY = ROOT && /<script type="module" data-entry(?: src)?="([^"]*)">\s*<\/script>/.exec(seen.slice(ROOT.index + ROOT[0].length));
  const entry = ENTRY ? ROOT.index + ROOT[0].length + ENTRY.index : -1;
  return { ROOT, entry, entryEnd: ENTRY ? entry + ENTRY[0].length : -1, entryURL: ENTRY?.[1] ?? null };
}
/** Where the build puts the Markdown it compiled: before the shell's entry, whatever a head entry's text spells. */
export const markdownAt = (shell) => shellPlaces(blanked(shell)).entry;
// The shell's compiled Markdown (`markdownAt`): its own script element's text, not one a script's text spells.
const MARKDOWN = '<script type="application/vnd.exact.markdown">';
const builtMarkdown = (shell, seen) => {
  const at = seen.indexOf(MARKDOWN);
  return at < 0 ? '[]' : shell.slice(at + MARKDOWN.length, shell.indexOf('</script>', at + MARKDOWN.length));
};
// A page whose render failed, as the render host writes it (host/render/src/serve.rs).
const UNAVAILABLE = "<title>Unavailable</title>\n<p>This page couldn't be rendered.</p>\n";
const unesc = s => s.replace(/&(amp|lt|gt|quot);/g, (_, e) => ({ amp: '&', lt: '<', gt: '>', quot: '"' })[e]);

/** `url` if it navigates (document_url.rs `navigable`), made absolute against the manifest's origin (page.rs `absolute`). */
function crawlable(url, origin, base = "/") {
  url = url.replace(/^[\0- ]+|[\0- ]+$/g, '').replace(/[\t\n\r]/g, '');
  try { if (!['http:', 'https:', 'mailto:', 'tel:'].includes(new URL(url, 'https://render.invalid/').protocol)) return null; } catch { return null; }
  if (base !== '/') url = mountedHref(/^[?#]/.test(url) ? '/' + url : url, base);
  if (!origin || /^[a-z0-9+.-]+:/i.test(url) || url.startsWith('//')) return url;
  return origin.replace(/\/+$/, '') + (url.startsWith('/') ? '' : '/') + url;
}
// Use Place's default zone inside each realm, keeping Intl prototypes and exceptions local to that render.
// A render that formats in the default zone notes it: its page then waits for no interaction (\`infer\`).
const utcIntl = new vm.Script(`{
  const argsInUTC = ([locales, options]) => [locales, options === null || options?.timeZone !== undefined ? options : (globalThis.__exactZone = true, Object.create(Object(options), { timeZone: { value: 'UTC' } }))];
  Intl.DateTimeFormat = new Proxy(Intl.DateTimeFormat, {
    apply: (target, receiver, args) => Reflect.apply(target, receiver, argsInUTC(args)),
    construct: (target, args, derived) => Reflect.construct(target, argsInUTC(args), derived),
  });
}`);
// Pin Date.prototype local getters and stringifiers to UTC inside each render realm
// so render=build never leaks the build machine's timezone (LLP 1195.000 D2.6).
const utcDate = new vm.Script(`{
  const p = Date.prototype, gt = p.getTime;
  const D = ['Sun','Mon','Tue','Wed','Thu','Fri','Sat'], M = ['Jan','Feb','Mar','Apr','May','Jun','Jul','Aug','Sep','Oct','Nov','Dec'];
  const p2 = n => n < 10 ? '0' + n : String(n), p4 = y => (y < 0 ? '-' : '') + String(Math.abs(y)).padStart(4, '0');
  const ds = d => Number.isNaN(gt.call(d)) ? 'Invalid Date' : D[p.getUTCDay.call(d)] + ' ' + M[p.getUTCMonth.call(d)] + ' ' + p2(p.getUTCDate.call(d)) + ' ' + p4(p.getUTCFullYear.call(d));
  const ts = d => Number.isNaN(gt.call(d)) ? 'Invalid Date' : p2(p.getUTCHours.call(d)) + ':' + p2(p.getUTCMinutes.call(d)) + ':' + p2(p.getUTCSeconds.call(d)) + ' GMT+0000 (Coordinated Universal Time)';
  p.getTimezoneOffset = function getTimezoneOffset() { return Number.isNaN(gt.call(this)) ? NaN : 0; };
  p.getFullYear = p.getUTCFullYear; p.getMonth = p.getUTCMonth; p.getDate = p.getUTCDate; p.getDay = p.getUTCDay;
  p.getHours = p.getUTCHours; p.getMinutes = p.getUTCMinutes; p.getSeconds = p.getUTCSeconds; p.getMilliseconds = p.getUTCMilliseconds;
  p.toDateString = function toDateString() { return ds(this); };
  p.toTimeString = function toTimeString() { return ts(this); };
  p.toString = function toString() { return Number.isNaN(gt.call(this)) ? 'Invalid Date' : ds(this) + ' ' + ts(this); };
}`);

/** An undeclared route's activation (LLP 1048.007 D1), as the render host
 * infers it (`exact_runner::activation`, whose rules the build wrote in
 * `out.activation`): `interaction` when the render left the runtime nothing
 * to do before the reader acts — nothing in the plan only the runtime
 * keeps, no answer pending, nothing due on the clock, no handler the
 * capture script can neither replay nor wake for — else `eager`. A render that formatted in
 * the default zone does not wait either. The page carries the plan's
 * viewport comparisons as it was laid out by them, which the capture
 * script checks (`wake`). A page that would wait is `idle` when the plan
 * offers tools to a browser's agent, which only the runtime registers
 * (`exact_runner::activation::offers_tools`). */
function infer(out) {
  const { waits: kinds, kept, tools } = out.activation;
  const on = [...out.root.matchAll(/ data-exact-on="([^"]*)"/g)].flatMap(m => m[1].split(' '));
  const waits = !kept && !out.pending.length && !out.outstanding && !out.continuing && !out.open.length && !out.due && !out.zoned && on.every(k => kinds.includes(k));
  return waits ? (tools ? 'idle' : 'interaction') : 'eager';
}

/** The renderer for one built dist: its server bundle compiled once. */
/** The answers a waiting page names rather than holds (LLP 1048.007 D10), by their hash: kept for the reader's first
 * act, most recently made or asked last, within 512 checkpoints and 64 MB. A checkpoint no longer kept is a 404, and
 * the runtime then builds the page afresh. One store for the process, whichever build made them. */
const Deferred = new Map();
let deferredBytes = 0;
const deferAnswers = checkpoint => {
  const hash = createHash('sha256').update(checkpoint).digest('hex').slice(0, 32);
  if (Deferred.has(hash)) Deferred.delete(hash); else deferredBytes += checkpoint.length;
  Deferred.set(hash, checkpoint);
  while (Deferred.size > 512 || deferredBytes > 64 << 20) { const [k, v] = Deferred.entries().next().value; Deferred.delete(k); deferredBytes -= v.length; }
  return hash;
};
/** The checkpoint a page named by `hash`, or undefined. */
export function deferredAnswers(hash) {
  const checkpoint = Deferred.get(hash);
  if (checkpoint !== undefined) { Deferred.delete(hash); Deferred.set(hash, checkpoint); }
  return checkpoint;
}
/** `/.exact/checkpoint/<hash>.json`'s hash, or null. */
export const deferredPath = path => /^\/\.exact\/checkpoint\/([0-9a-f]{32})\.json$/.exec(path)?.[1] ?? null;

/** `read(path)`: a file of the build by its path in it, the bytes (`sitePages` binds it to one generation); `generation`:
 * the generation each composed head names in its base (generations.mjs `withGenerationBase`).
 * The absolute HTTP(S) page URL passed to the returned function is the allow-list for `net.fetch self`.
 * The embedder validates that URL against its own tenants and never derives it from Host or forwarded headers. */
export function renderer(dist, { closed = false, buildOrigin, read = path => readFileSync(resolve(dist, path)), generation = null } = {}) {
  const published = buildOrigin == null ? null : new URL(buildOrigin);
  if (published && !['http:', 'https:'].includes(published.protocol)) throw new TypeError('build origin must be HTTP(S)');
  const script = new vm.Script(read('.gen/server.js').toString('utf8'), { filename: 'server.js' });
  let shell;
  try { shell = read('shell.html').toString('utf8'); } catch (error) { if (error.code !== 'ENOENT') throw error; shell = read('index.html').toString('utf8'); }
  const base = /<base href="([^"]*)">/.exec(shell)?.[1] ?? '/';
  // The rendered head combines the shell's scheme bootstrap with its capture script.
  shell = shell.replace(/<script data-exact-scheme>[\s\S]*?<\/script>\n/, '');
  const capture = (readFileSync(new URL('../web/scheme.js', import.meta.url), 'utf8') + readFileSync(new URL('./capture.js', import.meta.url), 'utf8')).trim();
  // A dist file once; a wasm compiled once, instantiated per render.
  const cache = new Map();
  const files = p => { let v = cache.get(p); if (!v) { v = read(p.replace(/^\.?\//, '')); if (p.endsWith('.wasm')) v = new WebAssembly.Module(v); cache.set(p, v); } return v; };
  // Every render's fetches share one HTTP cache, for as long as each answer's headers allow (http-cache.mjs).
  const outbound = globalThis.fetch;
  const fetched = closed ? () => Promise.reject(new Error('network data is unavailable during Markdown compilation'))
    : cachingFetch((input, init) => outbound(input, { ...init, credentials: 'omit' }));
  const name = unesc(/<title>([^<]*)<\/title>/.exec(shell)?.[1] ?? '');
  const lightDarkHalves = raw => {
    const m = /^\s*light-dark\((.*)\)\s*$/i.exec(raw); if (!m) return null;
    let depth = 0; for (let i = 0; i < m[1].length; i++) { const c = m[1][i]; if (c === '(') depth++; else if (c === ')') depth--; else if (c === ',' && !depth) return [m[1].slice(0, i).trim(), m[1].slice(i + 1).trim()]; }
    return null;
  };
  const themeColorTags = (raw, kind) => {
    const t = String(raw ?? '').trim();
    if (!t || /var\(|-exact-/i.test(t)) return [];
    const tag = (v, media) => `<meta name="theme-color" content="${esc(v, true)}"${media ? ` media="${media}"` : ''} data-exact-theme="${kind}">`;
    const pair = lightDarkHalves(t);
    return pair && pair[0] && pair[1] ? [tag(pair[1], '(prefers-color-scheme: dark)'), tag(pair[0])] : [tag(t)];
  };
  const disableManifestThemeColors = html => html.replace(/<meta\s+name="theme-color"[^>]*>/gi, tag => {
    if (/data-exact-theme=/i.test(tag)) return tag;
    const media = /\smedia="([^"]*)"/i.exec(tag);
    const stripped = media ? tag.replace(/\smedia="[^"]*"/i, '') : tag;
    return stripped.replace(/>$/, ` data-exact-media="${media ? media[1] : ''}" media="not all">`);
  });
  // The head's fields a crawler reads after the title and viewport, as page.rs `page_head` writes them.
  const crawled = (out, location, themeTags = '') => {
    const meta = (key, n, v) => `<meta ${key}="${n}" content="${esc(v, true)}">`, title = out.title ?? name;
    const canonical = out.canonical ? crawlable(out.canonical, out.origin, base) : null, image = out.image ? crawlable(out.image, out.origin, base) : null;
    const url = canonical ?? (out.origin ? crawlable(location, out.origin) : null);
    return (out.description ? meta('name', 'description', out.description) : '') + (out.robots ? meta('name', 'robots', out.robots) : '')
      + themeTags
      + (canonical ? `<link rel="canonical" href="${esc(canonical, true)}">` : '')
      + meta('property', 'og:type', 'website') + meta('property', 'og:site_name', name) + meta('property', 'og:title', title)
      + (out.description ? meta('property', 'og:description', out.description) : '') + (url ? meta('property', 'og:url', url) : '')
      + (image ? meta('property', 'og:image', image) : '')
      + meta('name', 'twitter:card', image ? 'summary_large_image' : 'summary') + meta('name', 'twitter:title', title)
      + (out.description ? meta('name', 'twitter:description', out.description) : '') + (image ? meta('name', 'twitter:image', image) : '');
  };
  // The shell's places, as page.rs `head_js`/`body_js` compose them: what
  // comes before anything the render decides (the head a server flushes as
  // a request arrives), then the head's fields, the document and its
  // checkpoint.
  // The root carries what the build wrote on it: `data-audio-session` (LLP 1096 D7). The root, the entry and the
  // sheet are found in `seen`, outside every script element.
  const seen = blanked(shell), { ROOT, entry, entryEnd, entryURL } = shellPlaces(seen);
  const shellHasManifestTheme = /<meta\s+name="theme-color"/i.test(seen);
  const staticCanvas = /:root\{[^}]*--exact-root-background:([^;{}]+)/.exec(shell)?.[1]?.trim() ?? '';
  const title = shell.indexOf('<title>'), stop = shell.indexOf('>\n', shell.indexOf('<meta name="viewport"', title)) + 2;
  const root = ROOT?.index ?? -1, rootAttrs = ROOT?.[1] ?? '';
  // The build's preloads are before its sheet; after it, `host.web.head`'s entries are the app's, left as written.
  const sheetAt = seen.indexOf('<style>', stop), early = sheetAt < 0 || sheetAt > root ? root : sheetAt;
  const viewportMeta = esc(/<meta name="viewport" content="([^"]*)"/.exec(shell)?.[1] ?? 'width=device-width, initial-scale=1', true);
  // A page's `lang` and `dir` are the strings table the render resolved (LLP 1060 D4: `__start`'s `language`); with no
  // table, the shell's `lang`, which the build wrote from the manifest's (LLP 1115.000 D4.6), and `ltr` (page.rs `lang_attr`).
  const shellLang = /<html[^>]* lang="([^"]*)"/.exec(shell)?.[1] || 'en-US';
  const htmlTag = language => language ? `<html lang="${esc(language[0], true)}" dir="${language[1]}">` : `<html lang="${shellLang}" dir="ltr">`;
  // A fixed `userInterfaceStyle` (the shell's `<meta name="color-scheme">`, look.mjs) is the system scheme a page renders in.
  const fixedScheme = /<meta name="color-scheme" content="(light|dark)">/.exec(seen)?.[1];
  // The shell's sheet as rules, when the build analyzed it: a page then carries only those its document can match, after
  // its render, and the head sent before the render carries none (page-style.mjs, LLP 1048.007 D4).
  let rules = null;
  try { rules = JSON.parse(read('.gen/page-style.json').toString('utf8')); } catch (error) { if (error.code !== 'ENOENT') throw error; }
  const sheet = rules ? /<style>[\s\S]*?<\/style>\n?/ : /(?!)/;
  const rebase = head => generation ? withGenerationBase(head, generation, base) : head;
  // A rendered page paints without the runtime, which only adopts it, so its preloads are low priority (page.rs `push_low`).
  const headOf = (preload, language) => rebase(shell.slice(0, title).replace(/<html[^>]*>/, () => htmlTag(language)) + `<script>${capture}</script>\n`
    // The TypeScript seam's line is the shell's alone: a page loads the seam at its first ask (LLP 1047.003 D6).
    + shell.slice(stop, early).replace(/<link rel="modulepreload" href="[^"]*" data-exact-asks>\n/g, '').replace(/(<link rel="modulepreload" href="[^"]*")>\n/g, preload ? '$1 fetchpriority="low">\n' : '')
    + shell.slice(early, root).replace(sheet, ''));
  const preloads = (shell.slice(stop, early).match(/<link rel="modulepreload" href="[^"]*">\n/g) ?? []).map(l => l.replace('>', ' fetchpriority="low">')).join('');
  // A realm for one render: a document, a context with the server bundle run in it, and its location, which `begin`
  // fills in. Nothing has run in it but the bundle's own loading, so making it ahead takes that off a request's path
  // and every render still has a realm of its own (LLP 1048.000 D10, as the render host's `make_realm`).
  const realm = () => {
    const document = createDocument(shell);
    let pageOrigin;
    // The bake's page facts (runner/src/page.rs): visible, online, focused, no share sheet or pickers. The
    // base is the shell's mount, against which the runtime checks that a link navigates (rt.js `navigable`).
    Object.assign(document, { visibilityState: 'visible', hasFocus: () => true, baseURI: `http://render.invalid${base}` });
    const location = { pathname: '/', search: '', href: 'http://render.invalid/', origin: 'http://render.invalid' };
    // What the render read that another render may not read alike: how long its answers stay fresh for any reader
    // (http-cache.mjs `FRESH`), whether a source drew randomness (`random`/`moduleRandom`), and whether a source read
    // the ambient clock (`clock`/`moduleClock`, LLP 1195.000 D2.4) — so how long its page may be given again (`keep`),
    // and whether it may be shared or written by render=build at all.
    const read = { fresh: Infinity, random: false, clock: false, moduleClock: false, moduleRandom: false, viewport: false }, prefers = new Set();
    let loaded = false;
    const noted = response => { read.fresh = Math.min(read.fresh, response?.[FRESH] ?? 0); return response; };
    // A call the platform refuses drew nothing
    const drew = f => (...args) => { const drawn = f(...args); read.random = true; return drawn; };
    // The `crypto.subtle` calls that draw nothing (LLP 1069.005 D2): hashing; reading, writing, checking, decrypting and
    // deriving; and the signatures, encryptions and key wraps of algorithms that take no random input. Every other call
    // that succeeds drew, an algorithm a newer platform adds included.
    const pure = ['digest', 'importKey', 'exportKey', 'getPublicKey', 'verify', 'decrypt', 'unwrapKey', 'deriveBits', 'deriveKey', 'decapsulateBits', 'decapsulateKey'];
    const encrypts = ['AES-CTR', 'AES-CBC', 'AES-GCM', 'AES-OCB', 'CHACHA20-POLY1305'];
    const deterministic = { sign: ['HMAC', 'RSASSA-PKCS1-V1_5', 'ED25519', 'ED448'], encrypt: encrypts, wrapKey: [...encrypts, 'AES-KW'] };
    const salted = (name, a) => {
      if (pure.includes(name)) return false;
      const given = a[name === 'wrapKey' ? 3 : 0], algorithm = String(typeof given === 'string' ? given : given?.name).toUpperCase();
      // A PSS signature with no salt takes no random input (RFC 8017 §9.1.1); its length truncates, as WebIDL converts it
      if (name === 'sign' && algorithm === 'RSA-PSS' && Math.trunc(Number(given?.saltLength)) === 0) return false;
      return !(Object.hasOwn(deterministic, name) && deterministic[name].includes(algorithm));
    };
    // `SubtleCrypto`'s own operations, the calls `salted` judges; what it inherits, such as `toString`, passes through
    const operations = new Set(Object.getOwnPropertyNames(SubtleCrypto.prototype).filter(name => name !== 'constructor'));
    const owner = new AbortController(), timers = new Set(), errors = [];
    let disposed = false;
    const dispose = () => { disposed = true; owner.abort(); for (const timer of timers) clearTimeout(timer); timers.clear(); };
    const failedCallback = error => { if (!disposed) errors.push(`callback: ${error?.message ?? error}`); };
    const callback = (fn, ...args) => {
      if (disposed) return;
      try {
        const result = fn(...args);
        if (result?.then) Promise.resolve(result).catch(failedCallback);
      } catch (error) { failedCallback(error); }
    };
    const later = (fn, ms, ...args) => {
      if (disposed) return 0;
      const id = setTimeout(() => { timers.delete(id); callback(fn, ...args); }, ms);
      timers.add(id); return id;
    };
    const stopTimer = id => { timers.delete(id); clearTimeout(id); };
    // A path-only render has an origin only when the app configured one. Never send
    // the synthetic URL used by the router to the network.
    class PageRequest extends Request {
      constructor(input, init) {
        if (!(input instanceof Request) && input !== undefined) {
          const value = String(input);
          try { input = new URL(value, document.URL).href; }
          catch (error) {
            if (!document.URL && URL.canParse(value, 'https://render.invalid/'))
              throw Object.assign(new TypeError("relative fetch has no page origin: set app.origin in app.json, pass an absolute HTTP(S) page URL to the renderer, or write an absolute fetch URL"), {kind: 'Refused'});
            throw error;
          }
        }
        super(input, init);
        // Bun reports "include" on every Request. Preserve Fetch's effective credentials for anonymous renders.
        const credentials = requestCredentials(input, init);
        if (!['omit', 'same-origin', 'include'].includes(credentials)) throw new TypeError('credentials must be omit, same-origin or include');
        Object.defineProperty(this, 'credentials', { value: credentials });
      }
      clone() { return new PageRequest(super.clone(), { credentials: this.credentials }); }
    }
    const fetchOwned = async (input, init, admits) => {
      if (disposed) throw owner.signal.reason;
      const given = init?.signal, signal = given === undefined && input instanceof Request ? input.signal : given;
      const options = { ...init, signal: signal ? AbortSignal.any([owner.signal, signal]) : owner.signal };
      let request = new PageRequest(input, options), followed = false;
      const credentials = request.credentials;
      for (const key of ['host', 'cookie', 'cookie2']) request.headers.delete(key);
      try {
        for (let hops = 0; ; hops++) {
          // A render is anonymous even when it reaches the page's origin through a redirect.
          if (credentials === 'include' || (credentials === 'same-origin' && [location.origin, ctx.__exactRenderOrigin].includes(new URL(request.url).origin)))
            throw Object.assign(new Error('fetch() with credentials'), { renderDeferred: true });
          if (request.redirect !== 'follow') return noted(await fetched(request));
          const response = await fetched(request.body ? request.clone() : request, { redirect: 'manual' });
          const to = [301, 302, 303, 307, 308].includes(response.status) ? response.headers.get('location') : null;
          if (!to) {
            if (followed) {
              const mark = r => Object.defineProperties(r, {
                redirected: {value: true}, url: {value: response.url}, clone: {configurable: true, writable: true, value() { return mark(Response.prototype.clone.call(this)); }}
              });
              mark(response);
              read.fresh = 0;
            }
            return noted(response);
          }
          response.body?.cancel().catch(() => {});
          if (hops >= 20) throw new TypeError('fetch exceeded 20 redirects');
          const from = new URL(request.url), target = new URL(to, from);
          if (target.username || target.password) throw new TypeError('fetch cannot redirect to a URL with credentials');
          if (request.mode === 'same-origin' && target.origin !== from.origin)
            throw Object.assign(new Error(`same-origin fetch redirected to ${target.origin}`), { kind: 'Refused' });
          if (!(admits ? admits(target.href, true) : target.origin === from.origin)) {
            if (admits?.(target.href, false))
              throw Object.assign(new Error("fetch() redirected outside the render server's grants"), { renderDeferred: true, unavailable: 'a network grant held by the reader' });
            throw Object.assign(new Error(`outside the app's grants (net.fetch): redirected to ${target.origin}`), { kind: 'Refused' });
          }
          const headers = new Headers(request.headers);
          if (target.origin !== from.origin) for (const key of ['authorization', 'proxy-authorization', 'cookie']) headers.delete(key);
          const get = (response.status === 301 || response.status === 302) && request.method === 'POST' ||
            response.status === 303 && request.method !== 'GET' && request.method !== 'HEAD';
          if (get) {
            for (const key of ['content-encoding', 'content-language', 'content-location', 'content-type', 'content-length']) headers.delete(key);
            request.body?.cancel().catch(() => {});
          }
          request = new PageRequest(target.href, { method: get ? 'GET' : request.method, headers, body: get ? null : request.body,
            cache: request.cache, mode: request.mode, referrer: request.referrer, referrerPolicy: request.referrerPolicy,
            integrity: request.integrity, keepalive: request.keepalive, signal: options.signal, credentials });
          followed = true;
        }
      } catch (error) { read.fresh = 0; throw error; }
      finally { request.body?.cancel().catch(() => {}); }
    };
    // No code from a string, by any route (a function's own `constructor` too): as on Hermes, and as the page under
    // the render server's CSP, which admits no `'unsafe-eval'`. The module's `Function` and `eval` throw Hermes's
    // error (ts-fetch.js); what reaches the realm's own throws its EvalError.
    const ctx = vm.createContext({
      document, location,
      // The locale a runner has before a host reports the reader's (runner/src/time.rs), as `exactTime` answers in a
      // render: the page is not the reader's, and its strings read the base (rt.js `locale`).
      navigator: { onLine: true, language: 'en-US' },
      getComputedStyle: () => ({ fontSize: '16px' }), devicePixelRatio: 1,
      history: { replaceState() {}, pushState() {}, go() {} }, localStorage: { length: 0, key() {}, getItem() { return null; } },
      addEventListener() {}, removeEventListener() {}, requestAnimationFrame: () => 0,
      // No reader's device facts: use runner/src/viewport.rs's default size and media bits.
      // The reader's viewport as its request tells it (`viewportOf`), set by `begin`; else runner/src/viewport.rs's default.
      innerWidth: 390, innerHeight: 844,
      matchMedia: media => ({ media, matches: prefers.has(media.replace(/\s+/g, '')), addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }),
      setTimeout: later, clearTimeout: stopTimer, queueMicrotask: fn => queueMicrotask(() => callback(fn)),
      performance, console, Request: PageRequest, Response, Headers, URL, URLSearchParams, TextEncoder, TextDecoder, AbortController, AbortSignal,
      ReadableStream, WritableStream, TransformStream, CountQueuingStrategy, ByteLengthQueuingStrategy, CompressionStream, DecompressionStream,
      fetch: fetchOwned,
      crypto: { subtle: new Proxy(crypto.subtle, { get: (subtle, name) => !operations.has(name) ? Reflect.get(subtle, name) : (...a) => {
        const made = subtle[name](...a);
        return salted(name, a) ? made.then(result => { read.random = true; return result; }) : made;
      } }), getRandomValues: view => { const filled = crypto.getRandomValues(view); if (filled.byteLength > 0) read.random = true; return filled; },
      randomUUID: drew(() => crypto.randomUUID()) },
      WebAssembly, atob, btoa, CSS: createCSS(), Event: class {}, CustomEvent: class {}, __exactRender: true, __files: files,
      // A draw a Rust module reports (rust-data.js)
      __exactDrew: () => { read.random = true; },
      // Ambient clock and Math.random() reads from ts-fetch.js (LLP 1195.000 D2.4):
      // reads during bundle evaluation latch module-wide taint across the reset below.
      __exactClock: () => { if (loaded) read.clock = true; else read.moduleClock = true; },
      __exactAmbientEntropy: () => { if (loaded) read.random = true; else read.moduleRandom = true; },
      __exactViewport: () => { if (loaded) read.viewport = true; },
      ...(closed ? { __exactMarkdown: new Map() } : {}),
      __exactMarkdownBuilt: JSON.parse(builtMarkdown(shell, seen)),
    }, { codeGeneration: { strings: false } });
    Object.defineProperty(fetchOwned, 'admitsPageOrigin', { value: origin => pageOrigin !== undefined && (origin === undefined || origin === pageOrigin) });
    ctx.globalThis = ctx; ctx.self = ctx;
    if (!process.listeners('unhandledRejection').includes(unhandledRejection)) process.on('unhandledRejection', unhandledRejection);
    for (const prototype of realmPrototypes.runInContext(ctx)) rejectionOwners.set(prototype, failedCallback);
    utcIntl.runInContext(ctx);
    utcDate.runInContext(ctx);
    try { script.runInContext(ctx); } catch (error) { dispose(); throw error; }
    loaded = true;
    // Reset per-render observations while preserving module-level ambient taint (LLP 1195.000 D2.4).
    Object.assign(read, { fresh: Infinity, random: false, clock: false, viewport: false });
    const at = (path) => {
      const explicit = URL.canParse(path) ? new URL(path) : null;
      if (explicit && !['https:', 'http:'].includes(explicit.protocol)) throw new TypeError('render needs a page path or an absolute HTTP(S) URL');
      pageOrigin = explicit?.origin ?? published?.origin;
      const trusted = pageOrigin ?? ctx.__exactRenderOrigin;
      const page = new URL(path, 'http://render.invalid');
      // Only a complete URL from the embedder supplies an authority. A request target, even
      // one starting with two slashes, contributes only its path and query.
      document.URL = trusted ? trusted + page.pathname + page.search : undefined;
      const url = new URL(document.URL ?? 'http://render.invalid' + page.pathname + page.search);
      Object.assign(location, { pathname: page.pathname, search: page.search, href: url.href, origin: url.origin });
      document.baseURI = new URL(base, url.origin).href;
      return page;
    };
    const mount = new URL(base, 'http://render.invalid');
    at(mount.pathname + mount.search);
    return { ctx, at, read, prefers, dispose, errors };
  };
  // The next render's realm, made once the last render is done and nothing waits (`render.ahead` false turns it off).
  let ahead = null, making = false;
  const makeAhead = () => {
    if (ahead || making || render.ahead === false) return;
    making = true;
    setImmediate(() => { making = false; if (!ahead && render.ahead !== false) ahead = realm(); });
  };
  /** Begin at the page's boot state; `finish` settles its data and composes the document. */
  async function begin(location, viewport = PAGE, faults) {
    const made = ahead ?? realm();
    ahead = null;
    const { ctx, read } = made;
    if (faults !== undefined) ctx.__exactLaunchFaults = faults;
    let url;
    try { url = made.at(location); } catch (error) { made.dispose(); throw error; }
    Object.assign(made.ctx, { innerWidth: viewport.width, innerHeight: viewport.height });
    made.prefers.clear();
    for (const [on, query] of [[fixedScheme ? fixedScheme === 'dark' : viewport.dark, '(prefers-color-scheme:dark)'], [viewport.reducedMotion, '(prefers-reduced-motion:reduce)'], [viewport.reducedTransparency, '(prefers-reduced-transparency:reduce)']]) if (on) made.prefers.add(query);
    // The capture script imports the entry by the policy; an interaction
    // page drops the head's modulepreloads, and an undeclared one adds them
    // after its head once its render chose `eager` (page.rs `head_js`).
    let info, head;
    try {
      info = await ctx.__start();
      head = headOf(info.activate !== 'interaction' && info.activate !== 'inferred', info.language);
    } catch (error) { made.dispose(); throw error; }
    return { ...info, location, head, dispose: made.dispose, async finish(deadline = DEADLINE) {
      try {
        const out = await ctx.__render(deadline, info.canSetStatus !== false);
        out.failed = [...(out.failed ?? []), ...made.errors];
        const activate = info.activate === 'inferred' ? infer(out) : info.activate;
        const late = info.activate === 'inferred' && activate !== 'interaction' ? preloads : '';
        const wake = activate === 'interaction' && out.wake.length ? ` data-wake="${esc(JSON.stringify(out.wake), true)}"` : '';
        const canvas = ctx.document.documentElement.style.getPropertyValue('--exact-root-background');
        const headTheme = out.themeColor ? themeColorTags(out.themeColor, 'head') : [];
        const canvasTheme = !out.themeColor && !shellHasManifestTheme ? themeColorTags(canvas || staticCanvas, 'canvas') : [];
        const themeTags = (headTheme.length ? headTheme : canvasTheme).join('');
        const fields = `<title>${esc(out.title ?? name)}</title><meta name="viewport" content="${viewportMeta}">${crawled(out, url.pathname + url.search, themeTags)}`;
        const revalidate = info.activate !== 'never' && (out.outstanding || out.continuing);
        const checkpoint = `{"location":${JSON.stringify(url.pathname + url.search)},"time":${JSON.stringify(out.time)},"logic":null,"answers":${out.answers}${out.urls ? `,"urls":${JSON.stringify(out.urls)}` : ''},"pending":${JSON.stringify(out.pending)}${out.open.length ? `,"open":${JSON.stringify(out.open)}` : ''}${out.readers.length ? `,"readers":${JSON.stringify(out.readers)}` : ''}${out.instances.length ? `,"instances":${JSON.stringify(out.instances)}` : ''}${revalidate ? ',"revalidate":true' : ''}}`;
        const digest = createHash('sha256').update(out.root).digest('hex').slice(0, 16);
        const style = rules ? `<style data-exact-page>${select(rules, tokens(out.root + shell.slice(root)))}</style>\n` : '';
        // A page made per request that waits for the reader names its answers past 1 KB rather than holding them: they
        // are needed only once the reader acts, and the capture script fetches them with the runtime (LLP 1048.007 D10).
        const deferred = faults === undefined && activate === 'interaction' && (info.policy === 'request' || info.policy === 'cached') && checkpoint.length > 1024;
        const src = deferred ? ` data-src="${base}.exact/checkpoint/${deferAnswers(checkpoint)}.json"` : '';
        const body = late => `${fields}\n${late}${style}${out.hero}<div id="exact-root"${rootAttrs}>${out.root}</div>${shell.slice(root + ROOT[0].length, entry)}`
          + `<script type="application/vnd.exact.checkpoint" data-digest="${digest}" data-activate="${activate}" data-entry="${entryURL}"${wake}${src}>${deferred ? '' : checkpoint.replace(/</g, '\\u003c')}</script>${shell.slice(entryEnd)}`;
        // A complete page marks html and names the preloads in its head; a streamed head has gone already, so the rest
        // marks it before the body and names them after the head's fields, as page.rs does.
        const whole = headTheme.length && shellHasManifestTheme ? disableManifestThemeColors(late ? headOf(true, info.language) : head) : (late ? headOf(true, info.language) : head);
        // The canvas a bound root background gave the html element (canvas.rs).
        const htmlAttrs = (out.scrollDocument ? 'data-scrolldocument ' : '') + (canvas ? `style="--exact-root-background:${esc(canvas, true)}" ` : '');
        const markedHead = htmlAttrs ? whole.replace('<html ', `<html ${htmlAttrs}`) : whole;
        const mark = [out.scrollDocument && 'document.documentElement.setAttribute("data-scrolldocument","")',
          canvas && `document.documentElement.style.setProperty("--exact-root-background",${JSON.stringify(canvas).replace(/</g, '\\u003c')})`].filter(Boolean).join(';');
        const marked = mark ? `<script>${mark}</script>\n` : '';
        makeAhead();
        // The HTTP status, as the render host gives it (lib.rs `Rendered::status`, LLP 1048.000 D11): a location the router
        // sends to its notfound route is 404, or 410 if its head says so; a render at its deadline 503; else the head's own.
        // Settled when no work was left in flight, whatever is still pending (lib.rs `Settled::Complete`).
        const refused = out.refused, settled = !out.outstanding;
        const status = info.notfound ? (out.status === 410 ? 410 : 404) : !settled ? 503 : out.status ?? 200;
        // A page made only of answers any reader may still be given (one at least), by a render that drew nothing at
        // random and read no clock or reader's device (the plan's `kept`), from TypeScript sources alone, is the page
        // another render would make until the first of those answers goes stale: it may be given again until then, for
        // at most 60 s (LLP 1048.007 D8).
        const drew = read.random || read.moduleRandom, clocked = read.clock || read.moduleClock;
        const keep = status === 200 && settled && !out.failed?.length && out.activation?.kept === false && !out.rust && !drew && !clocked && read.fresh > 0 && read.fresh < Infinity ? Math.min(read.fresh, 60000) : 0;
        return { html: markedHead + body(''), rest: marked + body(late), status, settled, failed: out.failed ?? [], refused, render: out.render, location, policy: info.policy, activate, keep, drew, clocked, viewport: read.viewport, robots: out.robots, origin: out.origin };
      } finally { made.dispose(); }
    } };
  }
  const render = async (location, deadline = DEADLINE) => (await begin(location)).finish(deadline);
  render.begin = begin;
  // Only explicit development metadata permits request fixtures; standalone bundles have none.
  render.production = true;
  try { render.production = JSON.parse(read('app.version.json').toString('utf8')).production; }
  catch (error) { if (error.code !== 'ENOENT') throw error; }
  // Each value route `name`'s source lists (LLP 1048.000 D2), with its location or why the route's pattern can't hold it
  render.pages = async ({ name, pattern, source, args }, deadline = DEADLINE) => {
    let made, timer;
    try {
      made = realm();
      const expired = new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("it didn't answer before the deadline")), deadline); });
      return await Promise.race([made.ctx.__pages(pattern, source, args, deadline), expired]);
    } catch (error) {
      throw new Error(`route \`${name}\`'s pages (${source}): ${error?.message ?? error}`);
    } finally { clearTimeout(timer); made?.dispose(); }
  };
  render.markdown = async () => {
    const made = realm();
    try {
      await made.ctx.__start();
      return await made.ctx.__markdown();
    } finally { made.dispose(); }
  };
  return render;
}

/** Route `route`'s listed pages, as the render host's `exact_render::pages` keeps them (LLP 1048.000 D2): `pages`, the
 * route's own, and `refused`, why each other value is no page of it. The router gives a location to the first declared
 * pattern that matches it, and the route's own matches it, so the route that answers is this one or one declared before. */
function listedPages(route, values, routes) {
  const fail = why => `route \`${route.name}\`'s pages (${route.source}): ${why}`, listed = { pages: [], refused: [] };
  for (const { value, location, error } of values) {
    const other = location === undefined ? null : routes[matchPattern(routes, canonical(location))]?.name;
    if (other === route.name) listed.pages.push({ location, notfound: false });
    else if (location === undefined) listed.refused.push(fail(`the value ${JSON.stringify(value)} can't be a path segment: ${error}. Leave the value out of the list`));
    else listed.refused.push(fail(`the value ${JSON.stringify(value)} is at ${location}, which route \`${other}\`, declared before \`${route.name}\`, answers, so the page there is \`${other}\`'s, not \`${route.name}\`'s. Leave the value out of the list, or give one of the two routes another path`));
  }
  return listed;
}

const refusedLine = ([name, api]) => `resource ${name} is pending: ${api} needs the reader's device; the reader's page asks it`;

/** A page per request for one built dist, as the Rust render server sends it (host/render/src/serve.rs, stream.rs):
 * `page(location, header)`, where `header(name)` reads a request header, answers `{ status, headers, body }`, the body
 * a string, bytes, or a ReadableStream of bytes. A `cached` route's page is kept at the origin for its public lifetime
 * (60 s, 64 locations); brotli (quality 5) when the reader takes it. A navigation whose page can declare a status waits
 * for the render; others get the head at once. `serve` answers with it, through `sitePages`. */
// runner/src/viewport.rs's page viewport, and a desktop's that sends no width (host/render/src/viewport.rs `DESKTOP`).
const PAGE = { width: 390, height: 844 }, DESKTOP = { width: 1280, height: 800 };
/** The viewport a request is rendered at, as the render host chooses it (LLP 1048.006 D2, viewport.rs `Hints`): its client
 * hints, else the class its user agent names — a desktop browser's 1280×800, a phone's or a client that says nothing the
 * page viewport. */
export function viewportOf(header) {
  const get = name => header(name)?.trim().replace(/^"|"$/g, '');
  const size = v => { const n = Number(v); return v && n >= 100 && n <= 10000 ? n : null; };
  const ua = get('user-agent'), phoneUA = ua?.startsWith('Mozilla/') ? /Mobi|Android|iPhone|iPod/.test(ua) : null, said = get('sec-ch-ua-mobile');
  const mobile = said === '?1' || phoneUA === true ? true : said === '?0' || phoneUA === false ? false : null;
  const at = mobile === false ? DESKTOP : PAGE;
  return { width: size(get('sec-ch-viewport-width') ?? get('viewport-width')) ?? at.width, height: size(get('sec-ch-viewport-height')) ?? at.height,
    dark: get('sec-ch-prefers-color-scheme') === 'dark', reducedMotion: get('sec-ch-prefers-reduced-motion') === 'reduce', reducedTransparency: get('sec-ch-prefers-reduced-transparency') === 'reduce' };
}
// What a page laid out by the viewport asks for and varies by (LLP 1048.006 D3).
const HINTS = 'Sec-CH-Viewport-Width, Sec-CH-Viewport-Height, Sec-CH-Prefers-Color-Scheme, Sec-CH-Prefers-Reduced-Motion, Sec-CH-Prefers-Reduced-Transparency';

export function pageServer(dist, render = renderer(dist), log = console.log) {
  const cache = new Map();
  // Whether the plan reads the viewport, from its first render: then a page asks for the hints and varies by them.
  let reads = false;
  const brotli = header => /\bbr\b/.test(header('accept-encoding') ?? '');
  const varies = extra => ({ vary: `Accept-Encoding${reads ? `, ${HINTS}, Sec-CH-UA-Mobile, User-Agent` : ''}`, ...(reads ? { 'accept-ch': HINTS } : {}), ...extra });
  const send = (header, html, status, cacheControl) => {
    const headers = varies({ 'content-type': 'text/html; charset=utf-8', 'cache-control': cacheControl, ...(status === 503 ? { 'retry-after': '1' } : {}) });
    if (!brotli(header)) return { status, headers, body: html };
    headers['content-encoding'] = 'br';
    return { status, headers, body: brotliCompressSync(html, { params: { [constants.BROTLI_PARAM_QUALITY]: 5 } }) };
  };
  const shared = page => page.policy === 'cached' && !page.drew && !page.clocked;
  return async function page(location, header) {
    // Laid out for the reader's viewport (LLP 1048.006), and kept per viewport.
    const viewport = viewportOf(header), key = `${location} ${JSON.stringify(viewport)}`;
    const query = new URL(location, 'http://render.invalid').searchParams;
    const driven = render.production === false && ['', '1'].includes(query.get('agent')) && query.get('failFetch') === '1';
    let faults;
    if (driven) {
      const encoded = header('x-exact-faults') ?? '', bytes = Buffer.from(encoded, 'base64');
      try {
        faults = new TextDecoder('utf-8', {fatal: true}).decode(bytes);
        if (!encoded || bytes.length > 65536 || bytes.toString('base64') !== encoded || !faults) throw new Error('missing or invalid fixture header');
        parseFaults(faults);
      } catch { return send(header, 'Invalid fetch fixtures.\n', 400, 'no-store'); }
    }
    const t = performance.now(), hit = !driven && cache.get(key);
    const asked = directives(header('cache-control')), revalidate = asked.has('no-cache') || asked.has('no-store') || Number(asked.get('max-age')) === 0;
    if (hit && hit.until > Date.now() && !revalidate) return send(header, hit.html, hit.status, hit.cacheControl);
    const begun = await render.begin(location, viewport, faults);
    reads = !!begun.readsViewport;
    const keep = page => {
      // Keep a `cached` route's page 60 s and share it, unless its render drew randomness: a draw is the device's (LLP
      // 1069.005 D2), and a shared page gives every reader the same one. Keep a `request` route's page as long as what
      // it was made of (`keep`). Keep nothing for a request that asks no cache to store its response (RFC 9111
      // §5.2.1.5), as the render host does.
      const ms = driven || page.status !== 200 || asked.has('no-store') ? 0 : shared(page) ? 60000 : page.policy === 'request' ? page.keep : 0;
      if (ms > 0) { if (cache.size >= 64) cache.delete(cache.keys().next().value); cache.set(key, { html: page.html, status: page.status, until: Date.now() + ms, cacheControl: shared(page) ? 'public, max-age=0, s-maxage=60' : 'no-store' }); }
      log(`render ${page.location} ${page.status} ${(performance.now() - t).toFixed(1)}ms bytes=${page.html.length}${page.flushed ? ' flushed' : ''}`);
      for (const failure of page.failed) log(`  ${page.location}: resource ${failure}`);
      for (const refused of page.refused) log(`  ${page.location}: ${refusedLine(refused)}`);
    };
    // A browser's navigation gets the head now and the rest after the
    // render (host/render/src/stream.rs): a 200, `private, no-cache`; the
    // not-found page and a page that can declare a status wait for the render.
    if (header('sec-fetch-dest') === 'document' && !begun.notfound && begun.canSetStatus === false) {
      const br = brotli(header);
      let z;
      const body = new ReadableStream({ async start(out) {
        z = br && createBrotliCompress({ params: { [constants.BROTLI_PARAM_QUALITY]: 5 } });
        // A reader that went away closes the stream under us: its bytes go nowhere.
        if (z) z.on('data', d => { try { out.enqueue(d); } catch {} });
        const put = text => new Promise(ok => { if (!z) { out.enqueue(new TextEncoder().encode(text)); ok(); } else { z.write(text); z.flush(constants.BROTLI_OPERATION_FLUSH, ok); } });
        await put(begun.head);
        const page = await begun.finish().catch(e => ({ error: e }));
        await put(page.error ? UNAVAILABLE : page.rest);
        if (z) await new Promise(ok => { z.on('end', ok); z.end(); });
        try { out.close(); } catch {}
        if (page.error) log(`render ${location} 500 ${page.error.message}`); else keep({ ...page, flushed: true });
      }, cancel() { z?.destroy?.(); } });
      const headers = varies({ 'content-type': 'text/html; charset=utf-8', 'cache-control': driven || begun.policy === 'request' ? 'no-store' : 'private, no-cache' });
      if (br) headers['content-encoding'] = 'br';
      return { status: 200, headers, body };
    }
    const page = await begun.finish().catch(error => ({ error }));
    if (page.error) {
      log(`render ${location} 500 ${page.error.message}`);
      return send(header, `<!doctype html>\n${UNAVAILABLE}`, 500, 'no-store');
    }
    keep(page);
    return send(header, page.html, page.status, !driven && shared(page) && page.status === 200 ? 'public, max-age=0, s-maxage=60' : 'no-store');
  };
}

/** `serve`'s pages for the JS-target build at `dist`: `(id, location, header)`, the page for `location` rendered from
 * build generation `id` (servedFile's), its base that generation's. Every file the renderer reads, as it is made or
 * during a render, is read from wherever that generation is at that moment (`dist`, or `<dist>.gen/<id>` once another
 * replaced it), so a navigation's head can go before the render and the page is still one build's. Between a swap's
 * two renames the generation is in neither place: a read waits while the swap holds `dist.lock`, up to a second, and
 * the page is then a 503. Null for a build with no server bundle (`--render none`), or a generation no longer kept,
 * whose `render=request` and `cached` routes are then served their shell. */
export function sitePages(dist, { pageServer: makeServer = (read, id) => pageServer(dist, renderer(dist, { read, generation: id })) } = {}) {
  const swapping = () => lockHeld(dist + '.lock');
  const treeOf = id => generationOf(dist) === id ? dist : resolve(dist + '.gen', id);
  // `op(tree)` on generation `id`'s tree: its answer when that tree was the generation's from before it to after it.
  // Synchronous, as the renderer's reads are; the wait is only for a swap's renames.
  const inGeneration = (id, op) => {
    if (!id) return op(dist);
    for (const end = Date.now() + 1000; ;) {
      const tree = treeOf(id), before = treeAt(tree);
      let value, error = null;
      try { value = op(tree); } catch (e) { error = e; }
      if (before && generationOf(tree) === id && treeAt(tree) === before) { if (error) throw error; return value; }
      // Moved: asked again where it is now, at once (a swap moves a generation once)
      if (treeOf(id) !== tree) continue;
      // Replaced by the same bytes: asked again within the second, as generations.mjs `generationFile` asks
      const replaced = generationOf(tree) === id && treeAt(tree) !== before;
      if (!replaced && !swapping())
        throw Object.assign(new Error(`build generation ${id} is no longer kept`), { gone: true });
      if (Date.now() >= end) throw Object.assign(new Error('the build is being replaced'), { busy: true });
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);
    }
  };
  const servers = new Map(); // generation -> its page server, a `cached` route's pages kept in it
  const serverOf = id => {
    if (!servers.has(id)) {
      const read = path => inGeneration(id, tree => readFileSync(resolve(tree, path)));
      const server = inGeneration(id, tree => existsSync(resolve(tree, '.gen/server.js'))) ? makeServer(read, id) : null;
      if (servers.size >= 8) servers.delete(servers.keys().next().value);
      servers.set(id, server);
    }
    return servers.get(id);
  };
  const pages = async (id, location, header) => {
    // Uncompressed (no `accept-encoding`): `serve` compresses what it sends. Laid out for the viewport the request
    // tells (`viewportOf`, LLP 1048.006), and a navigation's head sent before the render (`sec-fetch-dest`).
    const asked = name => name === 'x-exact-faults' || name === 'cache-control' || name === 'user-agent' || name === 'sec-fetch-dest' || name.startsWith('sec-ch-') || name === 'viewport-width' ? header(name) : undefined;
    try {
      const render = serverOf(id ?? null), page = render && await render(location, asked);
      if (!page) return null;
      const { status, headers, body } = page;
      const sent = { status, cacheControl: headers['cache-control'], vary: headers.vary, acceptCH: headers['accept-ch'], retryAfter: headers['retry-after'] };
      return body instanceof ReadableStream ? { ...sent, stream: body } : { ...sent, html: Buffer.from(body).toString('utf8') };
    } catch (error) {
      if (error.gone) return null;
      if (error.busy) return { status: 503, cacheControl: 'no-store', retryAfter: '1', html: 'The build is being replaced; retry this page.\n' };
      throw error;
    }
  };
  pages.answers = path => {
    const hash = deferredPath(path);
    if (!hash) return null;
    const body = deferredAnswers(hash);
    return body === undefined ? { status: 404, body: "These answers are no longer kept; the page builds itself afresh.\n" } : { status: 200, body };
  };
  return pages;
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const dist = resolve(args[0]);
  const opt = (n, d) => { const i = args.indexOf(n); return i < 0 ? d : args[i + 1]; };
  if (args.includes('--serve')) {
    const port = Number(opt('--port', 8830));
    const { serve } = await import('../web/serve.mjs');
    process.exitCode = await serve([dist, '--port', String(port), '--loopback'], { js: true, sitePages });
  } else {
    const buildRoutes = args.includes('--build') ? JSON.parse(readFileSync(resolve(dist, 'routes.json'), 'utf8')) : null;
    const render = renderer(dist, { buildOrigin: buildRoutes?.origin });
    if (args.includes('--build')) {
      const listed = JSON.parse(readFileSync(resolve(dist, '.gen/pages.json'), 'utf8')), pages = [], docs = [];
      const { routes } = buildRoutes;
      render.ahead = false;
      // A build reports every refusal in its one run: it lists and renders every page, then fails
      let failed = false;
      for (const route of listed) {
        // Refuse a pattern that takes the not-found document's location, as the render host does (page.rs
        // `build_locations`, LLP 1048.000 D7): the document would be that route's page
        const taken = route.notfound ? routes[matchPattern(routes, canonical(route.location))]?.name : undefined;
        if (taken !== undefined) {
          console.error(`the not-found document renders at ${route.location}, which route \`${taken}\` matches, so it would be that route's page. Give \`${taken}\` a pattern that doesn't match ${route.location}, or declare the not-found route render=request or render=client`);
          failed = true;
          continue;
        }
        if (!route.source) { pages.push(route); continue; }
        try {
          const found = listedPages(route, await render.pages(route), routes);
          pages.push(...found.pages);
          for (const refusal of found.refused) { console.error(refusal); failed = true; }
        } catch (error) { console.error(error.message); failed = true; }
      }
      const files = buildPageFiles(dist, pages, routes);
      const warnedViewport = new Set();
      let origin = null;
      for (const [i, p] of pages.entries()) {
        const page = await render(withBase(p.location, buildBase(dist)));
        // Write no page whose render drew randomness or read the ambient clock (LLP 1048.000 D7, LLP 1069.005 D2, LLP 1195.000 D2.4)
        if (page.drew || page.clocked) {
          failed = true;
          const why = page.drew && page.clocked ? 'drew randomness and read the ambient clock'
            : page.drew ? 'drew randomness' : 'read the ambient clock';
          console.error(`${p.location}: route \`${pageRoute(p, routes)?.name}\` is render=build, but its render ${why}, and a page made at build would bake a build-time value for every reader (LLP 1195.000 D2.4). Declare the route render=request, rendered for each request, or render=client, rendered in the browser`);
          continue;
        }
        const routeName = pageRoute(p, routes)?.name ?? p.location;
        if (page.viewport && !warnedViewport.has(routeName)) {
          warnedViewport.add(routeName);
          console.warn(`warning: route \`${routeName}\` is render=build and read exactViewport(); static HTML bakes the build-time viewport (${PAGE.width}x${PAGE.height}) until hydration. Prefer \`@media (min-width: ...)\` or fluid CSS (responsive-columns recipe), or declare the route render=cached, render=request, or render=client`);
        }
        docs.push({ location: canonical(p.location), notfound: p.notfound, status: page.status, robots: page.robots });
        origin ??= page.origin;
        const file = files[i];
        mkdirSync(dirname(resolve(dist, file)), { recursive: true });
        writeFileSync(resolve(dist, file), page.html);
        console.log(`${p.location} → ${file} (${page.html.length} B${page.settled ? '' : ', at the deadline'})`);
        for (const failure of page.failed) console.log(`  ${p.location}: resource ${failure}`);
        for (const refused of page.refused) console.log(`  ${p.location}: ${refusedLine(refused)}`);
      }
      if (failed) process.exitCode = 1;
      else writeCrawlerFiles(dist, docs, origin, routes, buildBase(dist));
    } else for (const location of args.slice(1)) {
      const page = await render(withBase(location, buildBase(dist)));
      for (const failure of page.failed) console.error(`${location}: resource ${failure}`);
      process.stdout.write(page.html);
    }
  }
}
