// Files on the JS target: a file input and `showPicker` (LLP 1069.002),
// `saveFile` and the three document pickers (LLP 1069.010 D2, D3) and
// `share` (LLP 1069.003) — the runner's rulings (runner/src/runner/
// picker.rs, save_file.rs, file_pickers.rs, share.rs: the checks, the
// refusals into the journal, the agent's holds) over the web host's own
// `picker-glue.js` and `documents-glue.js`, fetched on first use. The commands run in
// the press's commit, so the element's own picker opens inside the
// activation. Under the agent each request is held (`pick`, `export`,
// `open-file`, `open-directory`, `save-file`, `share`, LLP 1069.007 D3) and
// `tap @t …` / `type @t …` answers it
// (agent.js). Bundled only for a plan with a file input or one of the
// commands.
import { journal, clock, nextTicket, inflight, Hosts, OnHooks, viewId, Views, data, painted, pressFeedback } from './rt.js';
import { record } from './pointer.js';
import { inertAncestor, reportPlace, liveById } from './navigation.js';
import { appGrantSet, coversPath } from './admission.js';
import { httpUrlRefusal } from './url.js';
import { receive, takes } from '../web/drag-in.js';
import { loadOnce } from '../web/load-once.js';

const loads = {};

const say = line => journal.push(`t=${clock.now} ${line}`);
const x = () => (globalThis.exact ??= {});

// The web host's glue, as glue.js installs it: `dispatch(view, kind,
// payload)` in the runner's host event kinds — 26 a file input's picked
// files, 1 `change` with a string, 27 HTML's `cancel`.
let picked = 0;
const glue = () => loadOnce(loads, "Glue", () => import(new URL('./picker-glue.js', import.meta.url).href).then(() => x().picker({
  appId: data.appId, log: say,
  pickedPath: async name => `app:/tmp/picked/${reportPlace().split('\0')[2]}-${++picked}.${extension(name)}`,
  dispatch(view, kind, payload) {
    const el = Views.get(view);
    if (!el) return;
    if (kind === 26) el.dispatchEvent(new CustomEvent('exact-picked', { detail: payload }));
    else if (kind === 27) el.dispatchEvent(new Event('cancel'));
    else el.dispatchEvent(new CustomEvent('change', { detail: payload }));
  },
})));
const counted = p => { inflight.n++; return Promise.resolve(p).finally(() => inflight.n--); };
const extension = name => { const e = /\.([^.]*)$/.exec(name)?.[1]?.toLowerCase() ?? ''; return e && e.length <= 8 && /^[a-z0-9]+$/.test(e) ? e : 'bin'; };
const byId = id => { const el = liveById(id); return el ? { el, view: viewId(el) } : null; };
OnHooks.loading = painted().then(() => clock.agent && pressFeedback());

// A file input's `change` payload (picker.rs `Picked::payload`): one line
// per file, as `Picked` records; null for anything malformed.
function records(payload) {
  const number = s => { const n = Number(s); return s !== '' && Number.isFinite(n) && n >= 0 ? n : undefined; };
  const out = [];
  for (const line of payload.split('\n').filter(Boolean)) {
    const [path, name, type, size, ...media] = line.split('\t');
    const rest = path?.startsWith('app:/tmp/picked/') ? path.slice(16) : '';
    if (media.length !== 3 || !rest || rest.includes('/') || rest.includes('..') || number(size) === undefined) return null;
    const maybe = media.map(s => s === '' ? null : number(s));
    if (maybe.includes(undefined)) return null;
    out.push([path, name, type, number(size), ...maybe]);
  }
  return out;
}
// A file input: `change` is the person's choice, read by the glue into
// `Picked` records; the element's own `cancel` is the DOM's.
OnHooks.file = (e, kind, f) => {
  if (kind !== 'change') return false;
  e.addEventListener('change', ev => { if (ev.isTrusted) counted(glue().then(m => m.change(e, viewId(e)))); });
  e.addEventListener('exact-picked', ev => {
    const files = records(ev.detail);
    if (!files) return say('picker: refused: a malformed payload');
    f(files, ["", false, 0, 0, "none", "", null, false, false]); // its `InputEvent`, as the runner's: no value, no text selection
  });
  return true;
};

// ---------------------------------------------------------------- holds (LLP 1069.007 D3)
const Holds = [];
function hold(capability, el, args, answer) {
  const ticket = nextTicket();
  const name = el ? el.getAttribute('data-testid') ?? String(viewId(el)) : capability;
  Holds.push({ ticket, capability, name, el, args, answer });
  inflight.n++;
  say(`device ${capability} ${ticket} held (agent)`);
}
export const holds = () => {
  for (let i = Holds.length - 1; i >= 0; i--) if (Holds[i].el && !Holds[i].el.isConnected) { const [h] = Holds.splice(i, 1); inflight.n--; say(`device ${h.capability} ${h.ticket} retired`); }
  return Holds.map(h => ({ name: h.name, ticket: h.ticket, device: { capability: h.capability, args: h.args } }));
};
/** The agent's answer (D4): checked before the hold is spent. */
export async function answer(req) {
  holds();
  const at = Holds.findIndex(h => h.ticket === req.ticket);
  if (at < 0) return null;
  const h = Holds[at], value = req.op === 'type' ? String(req.text ?? '') : null;
  const tapChoice = h.capability === 'share' ? 'shared' : h.capability === 'showFile' ? 'closed' : null;
  if (value == null && req.choice !== 'cancel' && !(tapChoice && req.choice === tapChoice))
    return { error: `@${h.ticket} (${h.capability}): tap takes cancel${tapChoice ? ` or ${tapChoice}` : ''}, not ${req.choice}` };
  const why = value != null ? h.check?.(value) ?? (tapChoice ? 'answered by tap, not type' : null) : null;
  if (why) return { error: `@${h.ticket} (${h.capability}): ${why}` };
  Holds.splice(at, 1); inflight.n--;
  const n = value == null ? 0 : (h.capability === 'pick' ? paths(value) : documentPaths(value)).length;
  say(`device ${h.capability} ${h.ticket} ${value == null ? (req.choice === 'cancel' ? 'cancelled' : `answered: ${req.choice}`) : h.capability === 'pick' ? `answered: ${n} ${n === 1 ? 'file' : 'files'}` : h.capability === 'export' ? 'answered: a file' : `answered: ${n} ${n === 1 ? 'item' : 'items'}`}`);
  const out = await h.answer(value, req);
  return { ticket: h.ticket, capability: h.capability, answered: value == null ? req.choice : 'value', delivery: 'substituted', ...out };
}
Object.assign(x(), { files: { holds, answer, activate: el => holdPicker(el, el.id) } });

// ---------------------------------------------------------------- showPicker (picker.rs)
export const tokens = el => (el.getAttribute('accept') ?? '').split(',').map(t => t.trim().toLowerCase()).filter(Boolean);
const MIME = { jpg: 'image/jpeg', jpeg: 'image/jpeg', png: 'image/png', gif: 'image/gif', webp: 'image/webp', heic: 'image/heic', heif: 'image/heif', avif: 'image/avif', tif: 'image/tiff', tiff: 'image/tiff',
  svg: 'image/svg+xml', bmp: 'image/bmp', ico: 'image/vnd.microsoft.icon',
  mp4: 'video/mp4', mov: 'video/quicktime', m4v: 'video/x-m4v', webm: 'video/webm', mp3: 'audio/mpeg', wav: 'audio/wav', m4a: 'audio/mp4', ogg: 'audio/ogg', xhtml: 'application/xhtml+xml', pdf: 'application/pdf', json: 'application/json', md: 'text/markdown', markdown: 'text/markdown', txt: 'text/plain', html: 'text/html', htm: 'text/html', xml: 'application/xml', log: 'text/plain', csv: 'text/csv', tsv: 'text/tab-separated-values', css: 'text/css', yaml: 'application/yaml', yml: 'application/yaml' };
export const accepts = (accept, name, mime) => !accept.length || accept.some(t => t === '*/*' || t === '.' + extension(name) || t === mime || (t.endsWith('/*') && mime.split('/')[0] === t.slice(0, -2)));
export const deliveredType = (mime, accept) => {
  const heic = mime === 'image/heic' || mime === 'image/heif', keeps = accept.some(t => ['*/*', 'image/*', 'image/heic', 'image/heif', '.heic', '.heif'].includes(t));
  return heic && !keeps && accept.some(t => t.startsWith('image/')) ? 'image/jpeg' : mime;
};
const documentPaths = v => v.split('\n').map(s => s.trim()).filter(Boolean);
const paths = v => v.includes('\n') ? documentPaths(v) : String(v).trim().split(/\s+/).filter(Boolean);
// Paths belong to the driver, which may run on Windows even when the browser does not.
const isAbsolutePath = path => {
  if (path.startsWith('/') || /^[a-z]:[/\\]/i.test(path)) return true;
  if (path.startsWith('\\\\?\\') || /^[/\\]{2}\.[/\\]/.test(path)) return true;
  return /^[/\\]{2}[^/\\]+[/\\][^/\\]+/.test(path);
};
Hosts.showPicker = id => {
  const found = byId(String(id ?? ''));
  const el = found?.el.localName === 'input' && found.el.type === 'file' ? found.el : null;
  if (!el) return say(`picker: refused: no file input with id "${id}"`);
  if (!clock.agent) {
    try { el.showPicker(); } catch (e) { say(`picker: refused: ${e.name}`); counted(glue().then(m => m.cancel(viewId(el)))); }
    return;
  }
  holdPicker(el, String(id));
};
function holdPicker(el, id) {
  if (Holds.some(h => h.capability === 'pick' && h.el === el)) return say(`picker: "${id}" is already open`);
  const accept = tokens(el), multiple = el.hasAttribute('multiple');
  hold('pick', el, { id: String(id), accept, multiple }, (value, req) => counted(glue().then(m => m.answer(viewId(el), value == null ? null : req.files ?? []))));
  x().pickerOpened?.();
  const h = Holds.at(-1);
  // What the real picker would have let the person choose (`check_pick`), with iOS Safari's HEIC rule (D6).
  h.check = v => {
    if (!el.isConnected) return 'the file input is gone';
    const list = paths(v);
    if (!list.length) return 'pick takes one or more file paths; tap @t cancel dismisses it';
    if (list.length > 1 && !multiple) return `this input takes one file, not ${list.length}`;
    for (const p of list) {
      const name = p.split(/[\\/]/).pop(), mime = MIME[extension(name)] ?? 'application/octet-stream';
      const delivered = deliveredType(mime, accept);
      if (!(delivered === mime && accepts(accept, name, mime)) && !accepts(accept, name, delivered)) return `${name} (${mime}) is not among accept="${accept.join(',')}"`;
    }
    return null;
  };
}

// ---------------------------------------------------------------- saveFile (save_file.rs)
// `(id, from, suggestedName)`, or `(id, none, suggestedName, text)` for
// `text=`: the text itself, with no file to write first (x2apps notes #4).
// `startIn=` makes either five, `none` fourth for a copy (LLP 1173 D2).
Hosts.saveFile = (...args) => {
  const refuse = (why, el) => { say(`saveFile: refused: ${why}`); if (el) el.dispatchEvent(new Event('cancel')); };
  let startIn = args.length === 5 ? args.pop() : undefined;
  if (args.length === 4 && args[1] != null && args[3] == null) args.pop();
  const text = args.length === 4 && args[1] == null ? args[3] : undefined;
  if (text !== undefined ? [args[0], args[2], text].some(a => typeof a !== 'string') : args.length !== 3 || args.some(a => typeof a !== 'string') || (startIn != null && typeof startIn !== 'string')) return refuse('saveFile takes (id, from, suggestedName) or (id, text=, suggestedName=), strings');
  const [id, from, suggestedName] = text !== undefined ? [args[0], '', args[2]] : args, found = byId(id);
  if (!found) return refuse(`no element with id "${id}"`);
  const rest = from.startsWith('app:/') ? from.slice(5).split('/') : [];
  if (text === undefined && (rest.length < 2 || rest.some(p => !p || p === '.' || p === '..' || p.includes('\0')))) return refuse(`${from} is not an app:/ file`, found.el);
  if (text === undefined && !coversPath(appGrantSet(), 'fs.read', from)) return refuse(`${from} is outside the app's fs.read grants`, found.el);
  if (!suggestedName || suggestedName.length > 255 || suggestedName === '.' || suggestedName === '..' || /[/\\\x00-\x1f\x7f]/.test(suggestedName)) return refuse('suggestedName is not a file name', found.el);
  startIn = ruledStartIn('saveFile', startIn);
  const r = text !== undefined ? { present: true, view: found.view, text, suggestedName } : { present: true, view: found.view, from, suggestedName };
  if (clock.agent) {
    hold('export', found.el, { ...(text !== undefined ? { id, text, suggestedName } : { id, from, suggestedName }), ...(startIn != null && { startIn }) }, (value, req) => counted(glue().then(m => m.answerSave({ node: found.view, answered: value == null ? 'cancel' : 'value', request: r }, req.text))));
    Holds.at(-1).check = v => { v = v.trim(); return isAbsolutePath(v) && !/[\\/]$/.test(v) ? null : 'type an absolute file path to save to'; };
    return;
  }
  // The save picker starts inside the press's activation, else a download.
  const chosen = typeof showSaveFilePicker !== 'function' ? null : startIn?.startsWith('doc:/')
    ? docs().then(m => m.startIn(startIn, 'saveFile')).then(at => showSaveFilePicker({ suggestedName, ...(at && { startIn: at }) }))
    : showSaveFilePicker({ suggestedName, ...(startIn != null && { startIn: startIn === 'screenshots' ? 'pictures' : startIn }) });
  chosen?.catch(() => {});
  counted(glue().then(m => m.save(r, chosen)));
};

// ---------------------------------------------------------------- share (share.rs)
Hosts.share = (title, text, url, files) => {
  const refuse = why => say(`share: refused: ${why}`);
  files ??= [];
  if (!Array.isArray(files) || files.some(f => typeof f !== 'string')) return refuse('files= is a list of strings');
  if (text == null && url == null && !files.length) return refuse('needs text=, url= or files=');
  const why = url == null ? null : httpUrlRefusal(String(url));
  if (why) return refuse(`url is not an absolute http: or https: URL: ${why}`);
  // `files=` (LLP 1125 D12): app:/ files behind `fs.read`; a picture of an element is refused on the web.
  for (const f of files) {
    if (f.startsWith('#')) return refuse('a picture of an element is not available on the web');
    const rest = f.startsWith('app:/') ? f.slice(5).split('/') : [];
    if (rest.length < 2 || rest.some(p => !p || p === '.' || p === '..' || p.includes('\0'))) return refuse(`${f} is neither an app:/ file nor an element's #id`);
    if (!coversPath(appGrantSet(), 'fs.read', f)) return refuse(`${f} is outside the app's fs.read grants`);
  }
  // The pressed node anchors the sheet (the press's own event, in whose commit commands run).
  const source = globalThis.event?.currentTarget, anchor = source instanceof Element ? viewId(source) : null;
  if (clock.agent) return hold('share', null, { title: title ?? null, text: text ?? null, url: url ?? null, files, anchor }, (_, req) => { say(req.choice === 'shared' ? 'share: shared' : 'share: dismissed'); });
  if (typeof navigator.share !== 'function') return refuse('unavailable');
  if (files.length) return void counted(glue().then(m => m.share({ title, text, url }, files.map(path => ({ path })))).then(say, e => refuse(e?.name ?? e)));
  navigator.share(Object.fromEntries(Object.entries({ title, text, url }).filter(([, v]) => v != null)))
    .then(() => 'share: shared', e => e?.name === 'AbortError' ? 'share: dismissed' : `share: refused: ${e?.name ?? e}`).then(say);
};

// ---------------------------------------------------------------- showFile (show_file.rs)
// Strictly passive inline extensions opened in an opener-severed tab synchronously
// inside dispatch; all active/unknown types (.html, .htm, .xhtml, .svg, .xml, etc.)
// skip `window.open` and download as `application/octet-stream` (LLP 1069.012 D3).
const PASSIVE_INLINE_EXT = new Set([
  'pdf', 'txt', 'log', 'md', 'markdown', 'csv', 'tsv', 'json', 'yaml', 'yml', 'css',
  'png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'bmp', 'ico',
  'mp3', 'wav', 'm4a', 'ogg', 'flac',
  'mp4', 'webm', 'mov', 'm4v',
]);
Hosts.showFile = (path, title) => {
  const refuse = why => say(`showFile: refused: ${why}`);
  if (typeof path !== 'string') return refuse('path must be a string');
  if (title != null && typeof title !== 'string') return refuse('title= must be a string');
  const rest = path.startsWith('app:/') ? path.slice(5).split('/') : [];
  if (rest.length < 2 || !['data', 'cache', 'tmp'].includes(rest[0]) || rest.some(p => !p || p === '.' || p === '..' || p.includes('\0')))
    return refuse(`${path} is not a plain app:/ path`);
  if (!coversPath(appGrantSet(), 'fs.read', path)) return refuse(`${path} is outside the app's fs.read grants`);
  const base = rest.at(-1), resolvedTitle = title ? title : base;
  const source = globalThis.event?.currentTarget, anchor = source instanceof Element ? viewId(source) : null;
  if (clock.agent) {
    return hold('showFile', null, { path, title: resolvedTitle, anchor }, (_, req) => {
      say(req.choice === 'closed' ? 'showFile: closed' : 'showFile: dismissed');
    });
  }
  let tab = null;
  if (PASSIVE_INLINE_EXT.has(extension(base)) && typeof globalThis.open === 'function') {
    tab = globalThis.open('', '_blank');
    if (tab) { try { tab.opener = null; } catch {} }
  }
  counted(glue().then(m => m.showFile(path, resolvedTitle, tab)).then(say, e => {
    try { tab?.close?.(); } catch {}
    refuse(e?.message ?? e);
  }));
};

// ---------------------------------------------------------------- the document pickers (file_pickers.rs)
// What the person chooses becomes a `doc:/<n>/<name>` path the app reaches
// through `storage.fs` (the glue's handles; storage-request.js routes it).

// An app granted `doc.keep` keeps what the person chooses (LLP 1069.010.000 D3).
const docs = () => loadOnce(loads, "Docs", () => import(new URL('./documents-glue.js', import.meta.url).href).then(() => (x().documents.keeping(data.appId, appGrantSet()), x().documents.install({
  log: say, openFile: () => false,
  dispatch(view, kind, payload) {
    const el = Views.get(view);
    if (!el) return;
    if (kind === 27) el.dispatchEvent(new Event('cancel'));
    else el.dispatchEvent(new CustomEvent('change', { detail: payload }));
  },
}))));
// What a drag drops (DOM's `drop`; LLP 1094.001): files
// and folders of any type, Chromium's handles asked for while the event
// lasts (`getAsFileSystemHandle`), else a folder's entry or each File
// read-only, minted as a picker's choice is; its plain text and its link
// (drag-in.js), all heard with the `DragEvent` record. The innermost element
// with the handler takes it, over a text field too when it carries files
// (the field's own drop is the default this prevents); a field inserts a
// drag of plain text itself. A drag it takes is accepted at the `dragenter`
// that reaches it and at each `dragover`, or the browser would open dropped
// files itself: HTML's drag-and-drop processing model takes the drag's
// operation from that enter, and WebKit fires no `dragover` in that step, so
// a release right after it would drop nothing.
const allowed = e => () => !inertAncestor(e) && !e.matches(':disabled'); // a disabled control, never a box (review b5-b 4)
// The glue fetched after the first paint, so a drag's enter and a paste find it loaded; the agent waits for it (rt.js `pieces`).
const warm = (then = () => {}) => { const p = painted().then(docs).then(then); OnHooks.loading = Promise.all([OnHooks.loading, p]); return p; };
OnHooks.drop = (e, f) => {
  warm();
  // The hover answers a `dragover` from the node that takes the drop there (documents-glue.js, LLP 1094.000 D18)
  e.exactDrop = { allowed: allowed(e), capture: ev => record(e, ev).slice(0, 2) };
  const accept = ev => { if (allowed(e)() && takes(e, ev)) { ev.preventDefault(); ev.dataTransfer.dropEffect = 'copy'; } };
  e.addEventListener('dragenter', accept);
  e.addEventListener('dragover', accept);
  e.addEventListener('drop', ev => {
    // The tracker found the drop's target at the release, before any crossing ran (`exactDropAt`, LLP 1094.000 D18):
    // no other node takes it
    if (!allowed(e)() || (ev.exactDropAt ? ev.exactDropAt.el !== e : !takes(e, ev))) return;
    ev.preventDefault(); ev.stopPropagation(); ev.exactTaken = true;
    const [offsetX, offsetY] = ev.exactDropAt?.line ?? record(e, ev), held = [ev.shiftKey, ev.ctrlKey, ev.altKey, ev.metaKey];
    // A node gone, or made inert or disabled while its files were read, takes nothing
    counted(receive(ev, docs, (found, text, url) => e.isConnected && allowed(e)() && (f([offsetX, offsetY, found, text, url, 'copy', ...held, ev.clientX, ev.clientY]), true), say));
  });
};
// A drag's `dragenter`, `dragover` and `dragleave` (documents-glue.js `hearDrags`): the point and no data (the DOM
// keeps a drag's data from a page until the drop); a `dragover`, heard at a display frame, carries the host's answer
// for the node there (LLP 1094.000 D18).
OnHooks.drag = (e, kind, f) => {
  // Each with the offsets documents-glue.js took for it before any handler of its step ran (`exactLine`)
  const offsets = ev => record(e, ev).slice(0, 2);
  warm(() => x().documents.hearDrags(e, kind, allowed(e), ev => f([...(ev.exactLine ?? offsets(ev)), [], '', '', kind === 'dragover' ? ev.exactAnswer : 'none', ev.shiftKey, ev.ctrlKey, ev.altKey, ev.metaKey, ev.clientX, ev.clientY]), offsets));
};
// A paste's files (`clipboardData.files`), minted in the paste's own event; none before the glue has loaded.
OnHooks.pasteWarm = () => warm();
OnHooks.pasted = ev => {
  const driver = clock.agent ? x().agentPaste : null;
  x().agentPaste = null;
  if (!ev.clipboardData?.files?.length && !driver) return [];
  if (!x().documents?.pasted) { say('paste: its files came before the page could hold them'); return []; }
  return x().documents.pasted(ev.clipboardData, driver);
};
// `startIn` (LLP 1173 D2): a well-known folder's name or a `doc:/` path
// passes on to the picker (documents-glue.js resolves a handle); anything
// else is journalled and left out, and the picker opens where it would.
const WELL_KNOWN = ['desktop', 'documents', 'downloads', 'music', 'pictures', 'videos', 'screenshots'];
function ruledStartIn(name, start) {
  if (start == null || WELL_KNOWN.includes(start) || /^doc:\/\d+(\/|$)/.test(start)) return start ?? undefined;
  say(`${name}: startIn: refused: "${start}" is neither a well-known folder (${WELL_KNOWN.join(', ')}) nor a doc:/ path`);
}
const PICKERS = { showOpenFilePicker: ['open-file', 'showOpenFilePicker takes (id) or (id, multiple)'], showDirectoryPicker: ['open-directory', 'showDirectoryPicker takes (id)'], showSaveFilePicker: ['save-file', 'showSaveFilePicker takes (id, suggestedName)'] };
for (const [name, [capability, usage]] of Object.entries(PICKERS)) Hosts[name] = (...args) => {
  const refuse = (why, el) => { say(`${name}: refused: ${why}`); if (el) el.dispatchEvent(new Event('cancel')); };
  // `startIn=` trails the arguments: `(id, multiple, startIn)`, `multiple` none when absent.
  const withStart = capability === 'open-directory' ? 2 : 3;
  if (args.length === withStart + 1 && typeof args[withStart] === 'string') args.pop(); // apple.message
  const named = args.length === withStart;
  let startIn = named ? args.pop() : undefined;
  if (named && capability === 'open-file' && args[1] == null) args.pop();
  const [id, second] = args, rest = args.slice(1);
  if (typeof id !== 'string' || (startIn != null && typeof startIn !== 'string')) return refuse(usage);
  const ok = capability === 'open-file' ? rest.length === 0 || (rest.length === 1 && typeof second === 'boolean')
    : capability === 'open-directory' ? rest.length === 0 : rest.length === 1 && typeof second === 'string';
  if (!ok) return refuse(usage);
  const multiple = capability === 'open-file' && second === true, suggestedName = capability === 'save-file' ? second : '';
  if (capability === 'save-file' && (!suggestedName || suggestedName.length > 255 || suggestedName === '.' || suggestedName === '..' || /[/\\\x00-\x1f\x7f]/.test(suggestedName))) return refuse('suggestedName is not a file name');
  const found = byId(id);
  if (!found) return refuse(`no element with id "${id}"`);
  startIn = ruledStartIn(name, startIn);
  const r = { present: true, view: found.view, id, multiple, suggestedName, startIn };
  if (clock.agent) {
    hold(capability, found.el, { ...(capability === 'open-file' ? { id, multiple } : capability === 'save-file' ? { id, suggestedName } : { id }), ...(startIn != null && { startIn }) },
      (value, req) => counted(docs().then(m => m.answer({ node: found.view, answered: value == null ? 'cancel' : 'value' }, name, req.files))));
    Holds.at(-1).check = v => { const list = documentPaths(v); return !list.length || list.some(p => !isAbsolutePath(p)) ? 'type an absolute path' : list.length > 1 && !multiple ? `one path, not ${list.length}` : null; };
    return;
  }
  // A save without the browser's picker downloads (documents-glue.js), as `saveFile` does.
  if (typeof globalThis[name] !== 'function' && capability !== 'save-file') return refuse('unavailable', found.el);
  // The browser's picker is called in the glue, after it loads: a picker
  // needs the activation, which a page that has loaded it already keeps.
  counted(docs().then(m => m.show(r, name)));
};
// `requestPermission(id, path, mode)` (LLP 1069.010.000 D7): the browser's
// own prompt for a kept document after a reload, asked inside the press's
// activation, as the pickers are; `change` at `id` hears `granted` or `denied`.
Hosts.requestPermission = (id, path, mode) => {
  const refuse = why => say(`requestPermission: refused: ${why}`);
  if (typeof path !== 'string' || !path.startsWith('doc:/')) return refuse('path is not a doc:/ path');
  if (mode !== 'read' && mode !== 'readwrite') return refuse('mode is "read" or "readwrite"');
  const found = byId(String(id ?? ''));
  if (!found) return refuse(`no element with id "${id}"`);
  const answer = value => { if (found.el.isConnected) found.el.dispatchEvent(new CustomEvent('change', { detail: value })); };
  // Loaded already on a page whose storage read its kept documents back, so the activation is still live.
  const ask = () => x().documents.permission(path, mode, answer);
  counted(x().documents?.permission ? Promise.resolve(ask()) : docs().then(ask));
};
