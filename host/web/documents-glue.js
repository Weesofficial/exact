// @ref LLP 1069.010 D1, D2 — documents in place on the web. What the person
// chooses is a FileSystemHandle the page keeps; the app holds only its
// `doc:/<n>/<name>` path and reaches the bytes through `storage.fs` under
// `fs.read doc:/` / `fs.write doc:/` (storage-request.js calls `run`). The
// File System Access API's pickers are the commands of the same names; a
// browser without the open pickers (Safari, Firefox) refuses and fires
// `cancel` (ruled: no fallback to a hidden input's copy), which the app can
// tell from a person's dismissal by `exactPage().canOpenFiles`. Its save
// picker's handle downloads what is written to it instead, as `saveFile`
// does (LLP 1069.010 D2's table; studio diary R31). Under the agent the
// driver's files arrive as bytes and become handles that behave as the
// browser's do.
import { coversPath } from './grant-admission.js';
import { storageKey } from './storage-environment.js';
import { carries, FIELDS, takes } from './drag-in.js';
const handles = new Map(); // n → FileSystemHandle
const names = new Map(); // n → the name its path was given (a kept entry's, the name at the choice)
let next = 0;

// A session handle for what the person chose: none when a keeping page has
// no number reserved to give (`numbered` waits for one).
function mint(handle) {
  for (const [n, h] of handles) if (h === handle) return `doc:/${n}/${names.get(n) ?? handle.name}`;
  const n = number();
  if (n === undefined) return null;
  handles.set(n, handle); names.set(n, handle.name);
  return `doc:/${n}/${handle.name}`;
}
async function numbered(handle) {
  for (;;) {
    const path = mint(handle);
    if (path || !kept?.loaded) return path ?? mint(handle);
    await reserve();
  }
}

// Documents kept across launches (LLP 1069.010.000 D3–D7). For an app
// granted `doc.keep`, the FileSystemHandle the person chose is kept in
// IndexedDB, as any page may keep one: its identity is the browser's (D4),
// and so is its permission, which a reload may withhold until a press asks
// again (`requestPermission`, D7). The database is the app's storage key's
// (none for a drive without a scratch store), so clearing the site's data
// revokes (D6). Each entry is `<n>`, the name at the choice, its kind, the
// mode the browser gave, when it was last chosen, and the handle. Every
// `<n>` a keeping page gives comes from a counter the database keeps,
// reserved a block at a time in a transaction and never given past its
// block, so no reload and no other tab of the app gives one again (D4).
// Choosing and forgetting hold the app's Web Lock, so tabs take turns.
const KEPT_MOST = 20; // the web has no recents list of its own: this one is bounded too
const BLOCK = 256;
let kept = null;
const request = (r) => new Promise((ok, no) => { r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); });
const committed = (tx) => new Promise((ok, no) => { tx.oncomplete = () => ok(); tx.onabort = tx.onerror = () => no(tx.error ?? new DOMException('aborted', 'AbortError')); });
const keepsDocuments = (scope) => !!scope?.entries?.some((e) => e[1] === 'doc.keep');
// Only the browser's own handles can be kept (the agent's and a dropped copy cannot).
const storable = (handle) => typeof FileSystemHandle === 'function' && handle instanceof FileSystemHandle;

/** Keep what the person chooses, for the app `appId` under `scope`, once
 * a page knows both: the kept entries read back, and a block of numbers
 * reserved, before anything here mints. Nothing for an app without
 * `doc.keep`, or a drive with no scratch store. */
function keeping(appId, scope) {
  if (kept !== null || !appId || !keepsDocuments(scope) || typeof indexedDB === 'undefined') return kept?.ready;
  let key = null;
  try { key = storageKey(appId); } catch { /* a drive's store name it refuses */ }
  if (key == null) return;
  const k = kept = { key, records: new Map(), next: 0, end: 0, reserving: null, loaded: false, turn: Promise.resolve() };
  const open = indexedDB.open(`exact-documents:${key}`, 1);
  open.onupgradeneeded = () => { open.result.createObjectStore('kept', { keyPath: 'n' }); open.result.createObjectStore('meta'); };
  k.db = request(open);
  k.ready = k.db.then(refresh).then(reserve).then(() => { k.loaded = true; }, () => {
    // Keeps nothing this page; numbers stay above every one it read back.
    if (kept === k) kept = null;
    next = Math.max(next, ...handles.keys());
  });
  return k.ready;
}
// The entries as the database holds them now (another tab may have kept or forgotten one).
async function refresh() {
  const db = await kept.db, all = await request(db.transaction('kept').objectStore('kept').getAll());
  kept.records = new Map(all.map((r) => [r.n, r]));
  for (const r of all) if (!handles.has(r.n)) { handles.set(r.n, r.handle); names.set(r.n, r.name); }
}
function reserve() {
  const k = kept;
  return k.reserving ??= (async () => {
    const db = await k.db, tx = db.transaction('meta', 'readwrite'), meta = tx.objectStore('meta');
    const from = Math.max((await request(meta.get('next'))) ?? 1, k.next, ...[...k.records.keys()].map((n) => n + 1));
    meta.put(from + BLOCK, 'next');
    await committed(tx);
    k.next = from; k.end = from + BLOCK;
  })().finally(() => { k.reserving = null; });
}
function number() {
  if (!kept?.loaded) return ++next;
  if (kept.end - kept.next < BLOCK / 2) reserve().catch(() => {});
  return kept.next < kept.end ? kept.next++ : undefined;
}
// Who hears the kept list change (`storage.fs.watch('doc:/')`, D5): the JS
// target's answers, and the wasm host's runner (glue.js `keptChanged`).
const listeners = new Set();
const told = () => { for (const f of listeners) f(); globalThis.exact?.keptChanged?.(); };
// `work` in turn with every other choice and forgetting of this app's, in
// this tab and, under the app's Web Lock, in its others.
function inTurn(work) {
  const k = kept, run = () => navigator.locks ? navigator.locks.request(`exact-documents:${k.key}`, work) : work();
  const done = k.turn.then(run, run);
  k.turn = done.catch(() => {});
  return done;
}

/** What the person chose (D3), kept for an app that keeps documents: the
 * entry it already was when chosen again (the browser's `isSameEntry`),
 * now the most recent; else a new one. Its path, or a session handle's
 * when nothing is kept. */
async function choose(handle) {
  await kept?.ready;
  if (!kept?.loaded || !storable(handle)) return numbered(handle);
  return inTurn(async () => {
    await refresh().catch(() => {});
    let was = null;
    for (const r of kept.records.values()) if (r.kind === handle.kind && await Promise.resolve().then(() => r.handle.isSameEntry(handle)).catch(() => false)) { was = r; break; }
    const n = was?.n ?? Number((await numbered(handle)).split('/')[1]);
    handles.set(n, handle); names.set(n, was?.name ?? handle.name);
    const mode = await handle.queryPermission?.({ mode: 'readwrite' }).catch(() => null) === 'granted' ? 'readwrite' : 'read';
    const entry = { n, name: names.get(n), kind: handle.kind, mode, opened: Date.now(), handle };
    try {
      const db = await kept.db, tx = db.transaction('kept', 'readwrite'), store = tx.objectStore('kept');
      store.put(entry);
      // Past the bound the oldest is no longer reopened after a reload; a page that has it open keeps it.
      const older = [...kept.records.values()].filter((r) => r.n !== n).sort((a, b) => b.opened - a.opened).slice(KEPT_MOST - 1);
      for (const r of older) store.delete(r.n);
      await committed(tx);
      for (const r of older) kept.records.delete(r.n);
      kept.records.set(n, entry);
      told();
    } catch { /* not written is not kept */ }
    return `doc:/${n}/${entry.name}`;
  });
}

const notKept = (path) => failure(`document ENOENT: ${path} is not a document this app keeps`, 'ENOENT');
const needsKeep = () => failure('storage: recentDocuments and forgetDocument need the doc.keep grant');
/** `storage.fs.recentDocuments()` (D5): the kept entries, most recent first, without reading them. */
async function recent(scope) {
  if (!keepsDocuments(scope)) throw needsKeep();
  await kept?.ready;
  if (!kept?.loaded) return [];
  await refresh();
  return [...kept.records.values()].sort((a, b) => b.opened - a.opened)
    .map(({ n, name, kind, mode, opened }) => ({ path: `doc:/${n}/${name}`, name, kind, mode, opened }));
}
/** `storage.fs.forgetDocument(path)` (D5): off the list; the page keeps reaching it until it closes. */
async function forget(path, scope) {
  if (!keepsDocuments(scope)) throw needsKeep();
  await kept?.ready;
  if (!kept?.loaded) throw notKept(path);
  const m = /^doc:\/(\d+)\/([^/]+)\/?$/.exec(String(path));
  if (!m || !await drop(Number(m[1]), m[2])) throw notKept(path);
}
// Entry `n`, named `name` (any name when none), off the database: whether it was kept.
async function drop(n, name) {
  return inTurn(async () => {
    await refresh();
    const r = kept.records.get(n);
    if (!r || (name !== undefined && r.name !== name)) return false;
    const db = await kept.db, tx = db.transaction('kept', 'readwrite');
    tx.objectStore('kept').delete(n);
    await committed(tx);
    kept.records.delete(n);
    told();
    return true;
  });
}
/** `requestPermission(id, path, mode)` (D7): the browser asked, inside the
 * press's activation, for the handle `path` names; `answer` hears
 * `granted` or `denied`. A handle with no permission of its own (the
 * agent's, a dropped copy) answers what it has. A number this page has not
 * read back yet is looked up first, outside the press, and so is denied by
 * a browser that needs one. */
function permission(path, mode, answer) {
  const m = /^doc:\/(\d+)(?:\/([^/]+))?/.exec(String(path)), n = m && Number(m[1]);
  const ask = (handle) => {
    if (!handle || (m[2] !== undefined && m[2] !== names.get(n))) return answer('denied');
    const asked = typeof handle.requestPermission === 'function' ? handle.requestPermission({ mode }) : Promise.resolve(handle.queryPermission?.({ mode }) ?? 'granted');
    return asked.then((s) => answer(s === 'granted' ? 'granted' : 'denied'), () => answer('denied'));
  };
  if (!m) return answer('denied');
  return handles.has(n) ? ask(handles.get(n)) : keptHandle(n).then(ask);
}
/** Where a picker opens for `startIn` (LLP 1173 D2), as the browser's
 * picker takes it: a name as is (`screenshots`, Exact's own, as
 * `pictures`); a `doc:` path as the handle it names, walked a folder at a
 * time beneath a chosen folder. A handle this page does not hold is
 * refused into the journal and left out, so the picker opens where the
 * browser would. */
async function startIn(path, name, log) {
  if (path == null) return undefined;
  if (!String(path).startsWith('doc:/')) return path === 'screenshots' ? 'pictures' : path;
  const m = /^doc:\/(\d+)\/([^/]+)((?:\/[^/]+)*)\/?$/.exec(path), n = m && Number(m[1]);
  let handle = m && (handles.get(n) ?? await keptHandle(n));
  if (handle && m[2] !== names.get(n)) handle = null;
  for (const part of m?.[3].split('/').filter(Boolean) ?? []) {
    if (handle?.kind !== 'directory') { handle = null; break; }
    handle = await handle.getDirectoryHandle(part).catch(() => handle.getFileHandle(part)).catch(() => null);
  }
  if (!handle) log(`${name}: startIn: refused: ${path} is not a document this session holds`);
  return handle ?? undefined;
}
// A kept entry another tab kept since this page read the database.
async function keptHandle(n) {
  await kept?.ready;
  if (kept?.loaded && !handles.has(n)) await refresh().catch(() => {});
  return handles.get(n);
}

// One storage operation's failure, coded as every host codes it (kanban
// F28): the DOM's names for the filesystem's (NotFoundError is ENOENT).
const CODES = { NotFoundError: 'ENOENT', TypeMismatchError: 'ENOTDIR', InvalidModificationError: 'ENOTEMPTY' };
function failure(message, code = 'failed') { return Object.assign(new Error(message), { kind: 'Unavailable', code }); }
// A name of the wrong kind at the end of the path: what a native host's
// `read`, `write` or `create_dir_all` says of it.
const MISMATCH = { readFile: 'EISDIR', copyFile: 'EISDIR', writeFile: 'EISDIR', atomicWriteFile: 'EISDIR', appendFile: 'EISDIR', mkdir: 'EEXIST' };
const failed = (op, path, e, last = false) => e?.kind ? e
  : failure(`fs.${op} ${path}: ${e?.message ?? e}`, (last && e?.name === 'TypeMismatchError' && MISMATCH[op]) || (CODES[e?.name] ?? 'failed'));

// Where a `doc:` path leads: `{root}` for the handle's own directory, else
// the handle it names (`entry`) or, for a name that may not exist yet, its
// folder and that name. `.`, `..` and empty segments are refused. With
// `write` (true or false), the browser's permission is checked before
// anything beneath the handle is reached.
async function locate(op, path, create = false, write = undefined) {
  const m = /^doc:\/(\d+)(?:\/(.*))?$/.exec(path), n = m && Number(m[1]), handle = m && (handles.get(n) ?? await keptHandle(n));
  if (!handle) throw failure(`document ENOENT: ${path}: no such document (it was never opened, its page closed, or it is no longer kept)`, 'ENOENT');
  const rest = (m[2] ?? '').replace(/\/$/, ''), parts = rest === '' ? [] : rest.split('/');
  if (parts.some((p) => p === '' || p === '.' || p === '..')) throw failure(`${path}: a document path has no \`.\`, \`..\` or empty segment`);
  const name = names.get(n) ?? handle.name;
  if (!parts.length) return { root: name, handle };
  if (parts[0] !== name) throw failure(`document ENOENT: ${path}: no such document`, 'ENOENT');
  if (write !== undefined) await permitted(op, path, n, handle, write);
  if (parts.length === 1) return { top: handle, entry: handle, n };
  let at = handle;
  try {
    for (const part of parts.slice(1, -1)) {
      if (at.kind !== 'directory') throw new DOMException(part, 'TypeMismatchError');
      at = await at.getDirectoryHandle(part, { create });
    }
    if (at.kind !== 'directory') throw new DOMException(parts.at(-1), 'TypeMismatchError');
  } catch (e) { throw await gone(n, handle, failed(op, path, e)); }
  return { top: handle, folder: at, name: parts.at(-1), n };
}
const entry = (found) => found.entry ?? found.folder.getFileHandle(found.name).catch((e) => e?.name === 'TypeMismatchError' ? found.folder.getDirectoryHandle(found.name) : Promise.reject(e));
// The browser's permission for the chosen handle: a read never prompts; a
// write asks, which the browser grants only inside a press. A kept handle
// after a reload may have none until `requestPermission` (D7): `EACCES`,
// apart from a gone entry's `ENOENT`. The browser's permission is the
// person's answer, so a kept entry chosen for reading that the browser
// now lets the page write is kept as `readwrite` (D3: the app's own grants
// never widen it; the person's answer to the browser does).
async function permitted(op, path, n, top, write) {
  const mode = write ? 'readwrite' : 'read';
  const granted = (await top.queryPermission?.({ mode }).catch(() => 'granted') ?? 'granted') === 'granted'
    || (write && await top.requestPermission?.({ mode }).catch(() => 'denied') === 'granted');
  if (!granted) throw failure(`fs.${op} ${path}: the browser withholds this document's permission; ask again with requestPermission under a press`, 'EACCES');
  const r = write && kept?.records.get(n);
  if (r && r.mode === 'read' && r.handle === top) {
    r.mode = 'readwrite';
    kept.db.then((db) => { db.transaction('kept', 'readwrite').objectStore('kept').put(r); }).catch(() => {});
  }
}
// A failure that found the kept item itself gone: forgotten now, as D4
// forgets a document a read finds gone (its file or folder, not a name
// beneath a folder).
async function gone(n, top, error) {
  if (error?.code !== 'ENOENT' || !kept?.records.has(n)) return error;
  const missing = await (top.kind === 'file' ? top.getFile() : top.entries().next()).then(() => false, (e) => e?.name === 'NotFoundError');
  if (missing) await drop(n).catch(() => {});
  return error;
}
const STAT_DIR = { size: 0, isFile: false, isDirectory: true, modifiedMs: 0 };

/** One `storage.fs` operation on a `doc:` path under `scope` (the app's
 * grants), with the semantics of ibex2's `run_document`, which a native
 * host runs for both languages: `readFile` an ArrayBuffer, `rm` one file
 * or empty folder, `mkdir` with its parents, `rename` and `realpath`
 * refused (a native desktop answers `realpath`), and `copyFile` refused
 * except into an app file (`copyFile` below). A Rust source reaches it through storage-request.js, a
 * TypeScript one through `files`. */
async function operate(op, path, bytes, scope, expect = null) {
  if (op === 'copyFile') throw failure('fs.copyFile copies a document only into an app:/ path');
  if (op === 'rename') throw failure('fs.rename is not available on a document; read its bytes and write them');
  // A page has no native path to give (LLP 1069.010 D1, amended 2026-11-04).
  if (op === 'realpath') throw failure(`NotSupportedError: realpath: this host has no native path for a document: ${path}`);
  const write = ['writeFile', 'atomicWriteFile', 'appendFile', 'mkdir', 'rm'].includes(op), grant = write ? 'fs.write' : 'fs.read';
  if (!coversPath(scope, grant, path)) throw failure(`denied: fs.${op} ${path}: needs \`${grant} doc:/\``, 'denied');
  // `mkdir` makes the folders above too, as `create_dir_all` does.
  const found = await locate(op, path, op === 'mkdir', write);
  if (found.root !== undefined) {
    if (op === 'readdir') return [found.root];
    if (op === 'stat') return { ...STAT_DIR };
    throw failure(`fs.${op} ${path}: a handle's own directory is read-only`);
  }
  if (op === 'mkdir' && found.entry && found.entry.kind !== 'directory') throw failure(`fs.mkdir ${path}: it is a file`, 'EEXIST');
  try {
    switch (op) {
      case 'readFile': {
        const h = await entry(found);
        if (h.kind === 'directory') throw failure(`fs.readFile ${path}: it is a folder`, 'EISDIR');
        return await (await h.getFile()).arrayBuffer();
      }
      case 'stat': {
        const h = await entry(found);
        if (h.kind === 'directory') return { ...STAT_DIR };
        const file = await h.getFile();
        return { size: file.size, isFile: true, isDirectory: false, modifiedMs: file.lastModified };
      }
      case 'readdir': {
        const h = await entry(found), names = [];
        if (h.kind !== 'directory') throw new DOMException(path, 'TypeMismatchError');
        for await (const [name] of h.entries()) names.push(name);
        return names.sort();
      }
      case 'writeFile': case 'atomicWriteFile': case 'appendFile': {
        // A writable commits on close, which is what makes it atomic here.
        // The chosen folder itself is a folder, as `readFile` says (review B6).
        if (found.entry?.kind === 'directory') throw failure(`fs.${op} ${path}: it is a folder`, 'EISDIR');
        // A write that expects what it read (LLP 1069.010.000 D2a): the
        // writable has no precondition, so the file is compared first.
        if (expect) {
          const now = await (found.entry ?? await found.folder.getFileHandle(found.name)).getFile();
          if (now.lastModified !== expect.modifiedMs || now.size !== expect.size) throw failure(`document ECHANGED: ${path} changed on disk since it was read`, 'ECHANGED');
        }
        const h = found.entry ?? await found.folder.getFileHandle(found.name, { create: true });
        const w = await h.createWritable({ keepExistingData: op === 'appendFile' });
        try {
          if (op === 'appendFile') await w.seek((await h.getFile()).size);
          await w.write(bytes); await w.close();
        } catch (e) {
          try { await w.abort?.(); } catch {}
          throw e;
        }
        return null;
      }
      case 'mkdir': {
        if (found.entry) return null;
        await found.folder.getDirectoryHandle(found.name, { create: true }); return null;
      }
      case 'rm': {
        if (found.entry) throw failure(`fs.rm ${path}: the document itself is the person's; remove what is in it`);
        await found.folder.removeEntry(found.name); return null;
      }
      default: throw failure(`fs.${op} is not available on a document`);
    }
  } catch (e) { throw await gone(found.n, found.top, failed(op, path, e, true)); }
}

/** `copyFile(from, to)` from a document into an app file (LLP 1069.010 D1,
 * ruled 2026-10-26), as ibex2's `copy_document`: `fs.read` on `from`, then
 * `fs` (the app's storage-fs.js file system) admits `to` under `fs.write`
 * before the document is opened, and keeps its File as the app file, so
 * the bytes never pass through JavaScript. */
async function copyFile(from, to, scope, fs) {
  if (!coversPath(scope, 'fs.read', from)) throw failure(`denied: fs.copyFile ${from}: needs \`fs.read doc:/\``, 'denied');
  return fs.copyIn(to, () => documentFile('copyFile', from));
}

/** `compressImage` or `transformImage` (`method`) from a document into an
 * app file (LLP 1069.002 A1.13), as `copyFile` takes one: `fs.read` on
 * `from`, then `fs` admits `to` and the options before the document is
 * opened, and reads its File as a picked entry's. */
async function image(method, from, to, options, scope, fs) {
  if (!coversPath(scope, 'fs.read', from)) throw failure(`denied: fs.${method} ${from}: needs \`fs.read doc:/\``, 'denied');
  return fs[method](from, to, options, () => documentFile(method, from));
}

/** The File of the document `from` names, for `op`, which reads it in the host. */
async function documentFile(op, from) {
  const found = await locate(op, from, false, false);
  if (found.root !== undefined) throw failure(`fs.${op} ${from}: a handle's own directory is read-only`);
  try {
    const h = await entry(found);
    if (h.kind === 'directory') throw failure(`fs.${op} ${from}: it is a folder`, 'EISDIR');
    return await h.getFile();
  } catch (e) { throw failed(op, from, e, true); }
}

function base64(bytes) { let text = ''; for (let i = 0; i < bytes.length; i += 16384) text += String.fromCharCode(...bytes.subarray(i, i + 16384)); return btoa(text); }

/** A storage request's operation (storage-request.js, a Rust source's). */
async function run(op, args, bytes, scope) {
  const value = await operate(op.replace(/^fs\./, ''), args.path, bytes, scope, args.expect ?? null);
  return value instanceof ArrayBuffer ? { base64: base64(new Uint8Array(value)) } : value;
}

/** `storage.fs` over documents for a TypeScript source under `scope`:
 * the methods of an app path, the bytes copied at the call. */
function files(scope) {
  const copy = (data) => ArrayBuffer.isView(data) ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength).slice() : new Uint8Array(ArrayBuffer.prototype.slice.call(data, 0));
  return Object.freeze(Object.fromEntries(['readFile', 'writeFile', 'atomicWriteFile', 'appendFile', 'readdir', 'mkdir', 'rm', 'stat', 'rename', 'copyFile', 'realpath']
    .map((op) => [op, (path, data, options) => {
      const writes = ['writeFile', 'atomicWriteFile', 'appendFile'].includes(op);
      return operate(op, String(path), writes ? copy(data) : null, scope, writes ? options?.expect ?? null : null);
    }])));
}

// Document watches (LLP 1069.010.000 D1, D2): the browser's
// `FileSystemObserver` on the handle a watched path names, one per path and
// scope; each change calls `changed` and the source's answer is asked
// again. A browser without it accepts a watch that never fires, as
// `exactPage().canWatchFiles` says.
const observers = new Map(); // `${recursive} ${path}` -> FileSystemObserver
async function observe(path, recursive, scope, changed) {
  const key = `${recursive} ${path}`;
  if (observers.has(key) || typeof globalThis.FileSystemObserver !== 'function' || !coversPath(scope, 'fs.read', path)) return;
  observers.set(key, null);
  try {
    const found = await locate('watch', path);
    const handle = found.root !== undefined ? found.handle : await entry(found);
    const observer = new globalThis.FileSystemObserver(() => changed());
    await observer.observe(handle, { recursive });
    observers.set(key, observer);
  } catch { observers.delete(key); }
}

// The driver's files as handles the page keeps (LLP 1069.007 D3): a file's
// bytes, a folder's tree, or a name to save to.
// They behave as the File System Access API's do: a name of the other kind
// is TypeMismatchError, a missing one NotFoundError, a non-empty folder
// can't be removed (InvalidModificationError). A file's `lastModified` changes
// only when a write closes, later than the one it replaces, so a write that
// expects what was read (`ECHANGED`) compares with something stable.
function memoryFile(name, data = new Uint8Array()) {
  let modified = Date.now();
  return { kind: 'file', name, async getFile() { return new File([data], name, { lastModified: modified }); },
    async createWritable({ keepExistingData = false } = {}) {
      let at = 0, next = keepExistingData ? data.slice() : new Uint8Array();
      return { async seek(n) { at = n; }, async write(d) {
        const b = new Uint8Array(await new Blob([d]).arrayBuffer()), out = new Uint8Array(Math.max(next.length, at + b.length));
        out.set(next); out.set(b, at); next = out; at += b.length;
      }, async close() { data = next; modified = Math.max(Date.now(), modified + 1); }, async abort() { next = new Uint8Array(); } };
    },
    async queryPermission() { return 'granted'; } };
}
function memoryFolder(name, files) {
  const children = new Map();
  for (const { path, bytes } of files) {
    const [first, ...rest] = path.split('/');
    if (!rest.length) children.set(first, memoryFile(first, bytes));
    else (children.get(first)?.files ?? children.set(first, { files: [] }).get(first).files).push({ path: rest.join('/'), bytes });
  }
  for (const [n, c] of children) if (c.files) children.set(n, memoryFolder(n, c.files));
  const child = (n, kind, create, make) => {
    const c = children.get(n);
    if (c) { if (c.kind !== kind) throw new DOMException(n, 'TypeMismatchError'); return c; }
    if (!create) throw new DOMException(n, 'NotFoundError');
    children.set(n, make(n)); return children.get(n);
  };
  return { kind: 'directory', name,
    async getFileHandle(n, { create = false } = {}) { return child(n, 'file', create, (m) => memoryFile(m)); },
    async getDirectoryHandle(n, { create = false } = {}) { return child(n, 'directory', create, (m) => memoryFolder(m, [])); },
    async removeEntry(n) {
      const c = children.get(n);
      if (!c) throw new DOMException(n, 'NotFoundError');
      if (c.kind === 'directory') for await (const _ of c.entries()) throw new DOMException(n, 'InvalidModificationError');
      children.delete(n);
    },
    async *entries() { for (const e of [...children]) yield e; },
    async queryPermission() { return 'granted'; } };
}
// A save where the browser has no picker (D2's "else D3's download"): a
// handle whose every write, once closed, downloads under its name.
function downloadFile(name) {
  const file = memoryFile(name), writable = file.createWritable;
  file.createWritable = async (options) => {
    const w = await writable(options);
    return { ...w, async close() { await w.close(); const a = document.createElement('a'); a.href = URL.createObjectURL(await file.getFile()); a.download = name; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 60_000); } };
  };
  return file;
}
const bytesOf = (b64) => { const raw = atob(b64 ?? ''), out = new Uint8Array(raw.length); for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i); return out; };
// The driver's files and folders (`{ name, bytes }`, `{ name, files: [{ path, bytes }] }`) as handles.
const fromDriver = (list) => (list ?? []).map((f) => f.files ? memoryFolder(f.name, f.files.map((c) => ({ path: c.path, bytes: bytesOf(c.bytes) }))) : memoryFile(f.name, bytesOf(f.bytes)));

// What a drop or a paste hands over without the File System Access API: a
// File read-only, and a dropped folder's `FileSystemDirectoryEntry`
// (`webkitGetAsEntry`, every engine) as a read-only folder handle.
const copied = (file) => ({ kind: 'file', name: file.name, async getFile() { return file; }, async queryPermission() { return 'granted'; } });
function entryHandle(entry) {
  if (!entry.isDirectory) return { kind: 'file', name: entry.name, getFile: () => new Promise((ok, no) => entry.file(ok, no)), async queryPermission() { return 'granted'; } };
  const list = async () => { const reader = entry.createReader(), out = []; for (;;) { const batch = await new Promise((ok, no) => reader.readEntries(ok, no)); if (!batch.length) return out; out.push(...batch); } };
  const child = async (n, directory) => {
    const found = (await list()).find((e) => e.name === n);
    if (!found) throw new DOMException(n, 'NotFoundError');
    if (found.isDirectory !== directory) throw new DOMException(n, 'TypeMismatchError');
    return entryHandle(found);
  };
  return { kind: 'directory', name: entry.name,
    async getFileHandle(n, { create = false } = {}) { if (create) throw new DOMException(n, 'NoModificationAllowedError'); return child(n, false); },
    async getDirectoryHandle(n, { create = false } = {}) { if (create) throw new DOMException(n, 'NoModificationAllowedError'); return child(n, true); },
    async *entries() { for (const e of await list()) yield [e.name, entryHandle(e)]; },
    async queryPermission() { return 'granted'; } };
}

// Drags over the elements that hear `dragenter` or `dragleave`, for both
// targets: the chain of those holding the element under the drag, kept from
// the document's own events, so moving between an element's own descendants
// is no leave (what a drop overlay's `currentTarget.contains(
// relatedTarget)` test does, without relying on `relatedTarget`, which
// Safari leaves null). HTML fires the new target's dragenter before the old
// one's dragleave (HTML §6.11.5), so a dragleave at the element last entered
// is the drag leaving the page or cancelled. A drop a node takes ends the
// drag with no dragleave, as the DOM's does: the drop's own action clears
// what the enter drew. A drop no node takes, a field's included, and one
// that carried nothing that arrived (`exactLeave`, files.js, input-glue.js)
// is a leave at each element the drag was over when it dropped
// (LLP 1094.001 D2). Each hearing element keeps its handlers itself
// (`exactDrags`), so one gone from the page is forgotten with it.
//
// An element that hears `dragover` (LLP 1094.000 D18) is in the chain too, and hears where the drag is at a display
// frame: while a tracked drag is over the page and an element hears `dragover`, the page asks for one animation frame
// at a time, as native scrolling and CSS motion move what is under it outside the glue; the frame finds the chain again
// with `elementFromPoint` at the latest native event's point, and each element in it that hears `dragover` hears its
// record there with the host's answer for it, only when that record differs from the last it heard on this visit. The
// answer comes from the offer each native event saves as it is dispatched (the browser's data store is the event's
// own): what the drag carries and whether its source allows a copy. Every record of a step is taken by the element's
// binding (`capture`) before any handler of that step runs, and is the record the element hears. A release sends no
// waiting `dragover`.
let over = [], last = null, at = null, tracking = false, frame = 0, offer = null, seen = 0, quiet = false, holding = false;
const heard = new WeakMap(), hovering = new Set(); // hovering: a WeakRef to each element that hears `dragover`
// An element a drop still settling was over (each to its count of such drops) holds a newer drag's `dragenter`
// (`held`) until those drops land, or until the newer drag drops, so a drop's action or its deferred leave cannot
// clear what the newer drag drew; a leave of the held drag cancels its enter
const waiting = new Map(), held = new Set();
// The Chrome driver's probe of what a page accepts (agent-drag.mjs) is no drag the hover follows (LLP 1094.000 D18)
const dragged = (ev) => !ev.exactProbe && carries(ev.dataTransfer);
// A native event's point and modifiers, kept for the frames after it
const pointOf = (ev) => ({ clientX: ev.clientX, clientY: ev.clientY, shiftKey: ev.shiftKey, ctrlKey: ev.ctrlKey, altKey: ev.altKey, metaKey: ev.metaKey });
// The event `el` hears at `ev`'s point, its record taken by its binding at this layout
function taken(el, ev, answer) {
  const e = { ...pointOf(ev), ...(answer ? { exactAnswer: answer } : {}) };
  e.exactLine = el.exactDrags?.capture?.(e);
  return e;
}
function retarget(target) { hear(crossings(target)); }
// Each goes to an element checked again as it does: an enter to one an earlier handler made refuse goes nowhere, and
// owes no leave. The elements so refused.
function hear(records) {
  const refused = [];
  for (const [kind, el, e] of records) {
    if (kind === 'dragenter' && !(el.isConnected && el.exactDrags?.allowed())) {
      over = over.filter((o) => o !== el);
      refused.push(el);
      continue;
    }
    el.exactDrags?.kinds.get(kind)?.(e);
  }
  return refused;
}
// The chain under `target` becomes the hover's: the records of the enters and leaves it owes, every one taken before
// any is heard, since a handler may move what the next one measures
function crossings(target) {
  const now = []; // the innermost first, as the DOM's events bubble
  for (let el = target; el; el = el.parentNode) if (el.exactDrags?.allowed()) now.push(el);
  const was = over;
  over = now;
  const records = [];
  // An element's visit begins as it joins the chain and ends as it leaves it
  for (const el of now) {
    if (was.includes(el)) continue;
    heard.delete(el);
    if (waiting.has(el)) held.add(el);
    else records.push(['dragenter', el, taken(el, at)]);
  }
  for (const el of was) {
    if (now.includes(el)) continue;
    heard.delete(el);
    if (!held.delete(el) && el.isConnected) records.push(['dragleave', el, taken(el, at)]);
  }
  return records;
}
// A held enter is heard, unless the element has since stopped hearing it (the settled drop's action disabled it or
// made it inert): then the drag is over it no longer, with no leave for an enter it never heard
function released(el) {
  if (el.isConnected && el.exactDrags?.allowed()) return [['dragenter', el, taken(el, at)]];
  over = over.filter((o) => o !== el);
  return [];
}
// What the drag offers, saved from the native event as it is dispatched
function offered(ev) {
  const types = ev.dataTransfer?.types ?? [];
  const allowed = ev.dataTransfer?.effectAllowed ?? 'uninitialized';
  offer = { files: types.includes('Files'), text: types.includes('text/plain'), uri: types.includes('text/uri-list'), copy: ['copy', 'copyLink', 'copyMove', 'all', 'uninitialized'].includes(allowed) };
}
// A native event of the tracked drag: its point and its offer kept for the frames after it
function reported(ev) {
  at = pointOf(ev);
  seen = performance.now();
  offered(ev);
}
// Asks for the next frame's look while a tracked drag is over the page and an element in the page hears `dragover`
function owe() {
  if (frame || quiet || !(over.length || last)) return;
  let hears = false;
  for (const ref of hovering) {
    const el = ref.deref();
    if (!el) hovering.delete(ref);
    else hears ||= el.isConnected;
  }
  if (hears) frame = requestAnimationFrame(look);
}
// No more frames once the drag has gone
function stop() {
  if (frame) cancelAnimationFrame(frame);
  frame = 0;
}
// The element a drop at `hit` goes to: the innermost that declares `drop` and may take one, if it takes this drag, as
// each binding's own `drop` listener decides (input-glue.js, files.js, drag-in.js `takes`)
function taking(hit, ev) {
  for (let el = hit; el; el = el.parentNode) if (el.exactDrop && el.isConnected && el.exactDrop.allowed()) return takes(el, ev) ? el : null;
  return null;
}
// The element the hover's drop at `hit` would go to, by the saved offer: none when the source allows no copy, or when
// a field there keeps a drag of plain text and no files, as HTML inserts it
function target(hit) {
  if (!offer?.copy || !(offer.files || offer.text || offer.uri)) return null;
  for (let el = hit; el; el = el.parentNode) {
    if (!el.exactDrop || !el.isConnected || !el.exactDrop.allowed()) continue;
    const field = !offer.files && offer.text ? hit?.closest?.(FIELDS) : null;
    return !field || field === el || !el.contains(field) ? el : null;
  }
  return null;
}
// The agent's drag step runs one hover frame of its own before it answers (LLP 1094.000 D18)
function hoverNow() {
  stop();
  look();
}
// The agent's drop brings the drag to its point just before the release (agent-drag.mjs): no frame runs between them,
// as the release sends no waiting `dragover`. The driver ends the hold once its release is through, whatever came of
// it, as do the drop, a leave and the drag's end.
function releasing(on = true) {
  quiet = on;
  if (on) stop();
  else owe();
}
// The hover ends with no native event: the page's own drag ended where no leave reached the glue, or Chrome refused the
// driver's release (agent-drag.mjs)
function endHover() {
  quiet = false;
  if (!last && !over.length) return;
  last = null;
  stop();
  retarget(null);
}
// The agent's drag held over the page, which repeats no native event as a person's does: the hover does not end for
// their silence (`look`) while the driver holds it (agent-drag.mjs)
function holds(on) {
  holding = on;
}
// The frame's look: the chain found again at the latest point, every record taken before any element hears its own,
// and each element checked again before it does. A browser that loses the drag's exit (the element it last entered
// was removed, so its `dragleave` reaches no listener here) sends no more native events: a second without one ends
// the hover.
function look() {
  frame = 0;
  if (!at || !(over.length || last)) return;
  if (!holding && last && !last.isConnected && performance.now() - seen > 1000) {
    last = null;
    return retarget(null);
  }
  // Every record of the frame, its enters', its leaves' and its `dragover`s', is taken before any handler runs; a
  // handler's change is a later frame's. A point no element is under (a window that shrank under it) leaves the
  // chain empty until one is, while the browser's own target tells an exit.
  const hit = document.elementFromPoint(at.clientX, at.clientY);
  const crossed = crossings(hit);
  const taker = hit && target(hit), point = at;
  const records = over.filter((el) => !held.has(el) && el.exactDrags?.kinds.has('dragover')).map((el) => {
    const e = taken(el, point, taker === el ? 'copy' : 'none');
    return [el, e, JSON.stringify([e.exactLine, e.clientX, e.clientY, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey, e.exactAnswer])];
  });
  hear(crossed);
  for (const [el, e, record] of records) {
    if (!over.includes(el) || held.has(el) || !el.isConnected || !el.exactDrags?.allowed() || heard.get(el) === record) continue;
    heard.set(el, record);
    el.exactDrags.kinds.get('dragover')?.(e);
  }
  owe();
}
/** `el` hears the drag's `kind` (`dragenter`, `dragover` or `dragleave`) by `fire(event)`, while `allowed()`;
 * `capture(event)` takes its record at the current layout, which `fire` reads as `event.exactLine`. */
function hearDrags(el, kind, allowed, fire, capture) {
  (el.exactDrags ??= { kinds: new Map(), allowed, capture }).kinds.set(kind, fire);
  // The first element to hear `dragover` while a drag is over the page starts the frames
  if (kind === 'dragover') { hovering.add(new WeakRef(el)); owe(); }
  if (tracking) return;
  tracking = true;
  document.addEventListener('dragenter', (ev) => {
    if (!dragged(ev)) return;
    reported(ev);
    last = ev.target;
    retarget(ev.target);
    owe();
  }, true);
  document.addEventListener('dragover', (ev) => {
    if (!dragged(ev)) return;
    reported(ev);
    // A hover ended for a lost exit comes back with the drag's next native event
    if (!last) { last = ev.target; retarget(ev.target); }
    owe();
  }, true);
  document.addEventListener('dragleave', (ev) => {
    if (!dragged(ev) || ev.target !== last) return;
    quiet = false;
    reported(ev);
    last = null;
    stop();
    retarget(null);
  }, true);
  // A drag of the page's own that ends with no leave heard here (its target removed) ends the hover
  document.addEventListener('dragend', endHover, true);
  document.addEventListener('drop', (ev) => {
    if (!dragged(ev)) return;
    quiet = false;
    // The release sends no waiting `dragover`. Its target, the target's record and the chain's are taken at its own
    // point before any handler runs; the target takes nothing if a handler below makes it refuse (LLP 1094.000 D18).
    stop();
    reported(ev);
    const taker = taking(ev.target, ev);
    ev.exactDropAt = { el: taker, line: taker?.exactDrop.capture?.(ev) };
    const records = crossings(ev.target);
    // A held enter comes before the drop of its own drag
    for (const el of over) if (held.delete(el)) records.push(...released(el));
    const dropped = over, point = pointOf(ev);
    // A failed drop's leaves carry the release's records, taken with the rest
    const leaves = dropped.map((el) => ['dragleave', el, taken(el, point)]);
    for (const el of dropped) heard.delete(el);
    last = null; over = [];
    // Until the drop settles (its action, the leave of a drop nothing took or that delivered nothing, or the landing of
    // one waiting for its files), the elements it was over hold a newer drag's enters
    for (const el of dropped) waiting.set(el, (waiting.get(el) ?? 0) + 1);
    let left = false, waits = false, settled = false, unentered = [];
    // A newer drag's held enters are heard once no drop holds them, the newer drag's chain found again at its latest
    // point first, as it may have moved off a node meanwhile, each of its enters in the chain's order
    const settle = () => {
      if (settled) return;
      settled = true;
      for (const el of dropped) {
        const still = waiting.get(el) - 1;
        if (still) waiting.set(el, still);
        else waiting.delete(el);
      }
      const owed = over.length && at ? crossings(document.elementFromPoint(at.clientX, at.clientY)) : [];
      for (const el of over) if (!waiting.has(el) && held.delete(el)) owed.push(...released(el));
      hear(owed);
      owe();
    };
    ev.exactLeave = () => {
      if (!left) {
        left = true;
        hear(leaves.filter(([, el]) => el.isConnected && !unentered.includes(el)));
      }
      settle();
    };
    // A drop waiting for its files (drag-in.js `receive`) settles as it lands
    ev.exactWaits = () => { waits = true; };
    ev.exactLands = settle;
    unentered = hear(records);
    // The node that takes the drop marks it as the event reaches it, after this capturing listener
    setTimeout(() => { if (!ev.exactTaken) ev.exactLeave(); else if (!waits) settle(); });
  }, true);
}

// The manifest's `file_handlers`, the only types a picker offers (D2), each
// labelled with the handler's `name`. The build has taken folders out. A
// manifest that does not load is asked for again at the next use.
let declared;
function types() {
  return declared ??= fetch(new URL('./manifest.json', import.meta.url)).then((r) => {
    if (!r.ok) throw new Error(`manifest.json: HTTP ${r.status}`);
    return r.json();
  }).then((m) => (m.file_handlers ?? []).map((h) => ({ description: h.name, accept: h.accept })))
    .catch((e) => { declared = undefined; throw e; });
}

// Whether a dropped file is of a type the manifest declares, which a drop
// keeps as a document chosen (D3); any other drop, a folder's included, is
// content for the session, as on a Mac.
async function declaredFile(handle) {
  if (handle?.kind !== 'file') return false;
  const name = handle.name.toLowerCase();
  return (await types().catch(() => [])).some((t) => Object.values(t.accept ?? {}).flat().some((suffix) => name.endsWith(suffix)));
}

globalThis.exact.documents = {
  mint, run, files, copyFile, image, observe, hearDrags, hoverNow, releasing, holds, endHover, keeping, recent, forget, permission,
  /** `listen` hears the kept list change (`storage.fs.watch('doc:/')`, D5). */
  onList(listen) { listeners.add(listen); },
  /** A paste's files (`clipboardData.files`), each a read-only copy minted
   * at once, so the action hears them in the paste's own event and its
   * `preventDefault()` still cancels the field's paste; a pasted image with
   * no file is the browser's own File (`image.png`). The driver's stand in.
   * None while a keeping page still reads its kept entries back, and none
   * past the numbers it has reserved. */
  pasted(dt, driver) { if (kept && !kept.loaded) return []; return (driver ? fromDriver(driver).map(mint) : [...(dt?.files ?? [])].map((f) => mint(copied(f)))).filter(Boolean); },
  install(host) {
    // host: { dispatch(id, kind, payload), generation() (none on the JS target), log(line), openFile(value) }
    // A view id names a view only in the generation that asked: an answer that
    // outlives a restart, which reuses ids, is dropped. `at(g)` is these
    // operations for generation `g`, the one the glue asked in (the module may
    // load after a restart); each takes its `since()` before its first await.
    let pinned;
    const since = () => { const g = pinned ?? host.generation?.(); return (id, kind, payload) => { if (host.generation?.() === g) host.dispatch(id, kind, payload); }; };
    // The files an installed app was launched with (`file_handlers`,
    // `launchQueue`, LLP 1069.010 slice 4), each opened as a document.
    globalThis.launchQueue?.setConsumer(async (params) => {
      for (const handle of params.files ?? []) {
        if (!host.openFile(await choose(handle))) host.log('open-file: refused: this app has no `open-file` field');
      }
    });
    // At once on a page that keeps nothing; a keeping page writes each choice down first.
    const chosen = (dispatch, view, name, found) => {
      if (!found.length) { host.log(`${name}: cancelled`); return dispatch(view, 27, ''); }
      host.log(`${name}: chosen`);
      if (!kept) return dispatch(view, 1, found.map(mint).join('\n'));
      return Promise.all(found.map(choose)).then((paths) => dispatch(view, 1, paths.join('\n')));
    };
    const api = {
      /** Files and folders dropped on the page, of any type (the any-file
       * waiver, rules/DEFERRED.md): each handle the browser gave, else a
       * folder's entry, else its File, read-only. */
      async dropped(handles, files, entries = []) {
        await kept?.ready;
        // Each file is minted alone, in order, so one that cannot be read leaves the others
        const minted = await Promise.allSettled(files.map(async (file, i) => kept?.loaded && handles[i] && await declaredFile(handles[i]) ? choose(handles[i])
          : numbered(handles[i] ?? (entries[i] ? entryHandle(entries[i]) : copied(file)))));
        for (const [i, m] of minted.entries()) if (m.status === 'rejected') host.log(`drop: ${files[i]?.name ?? 'a file'} could not be read: ${m.reason?.message ?? m.reason}`);
        return minted.filter((m) => m.status === 'fulfilled').map((m) => m.value);
      },
      /** A picker command's ruling `r`: call the browser's picker (the
       * press's activation is still live), then report what was chosen. */
      async show(r, name) {
        const dispatch = since();
        if (!r.present) return dispatch(r.view, 27, '');
        if (name === 'showSaveFilePicker' && typeof globalThis.showSaveFilePicker !== 'function') return chosen(dispatch, r.view, name, [downloadFile(r.suggestedName)]);
        const options = name === 'showSaveFilePicker' ? { suggestedName: r.suggestedName } : name === 'showOpenFilePicker' ? { multiple: r.multiple } : {};
        try {
          // Only the declared types, with no "All files" choice beside them, as the other hosts offer.
          if (name !== 'showDirectoryPicker') { const t = await types(); if (t.length) Object.assign(options, { types: t, excludeAcceptAllOption: true }); }
        } catch (e) { host.log(`${name}: refused: ${e?.message ?? e}`); return dispatch(r.view, 27, ''); }
        const at = await startIn(r.startIn, name, host.log);
        if (at) options.startIn = at;
        try { const found = await globalThis[name](options); await chosen(dispatch, r.view, name, [found].flat()); }
        catch (e) { if (e?.name === 'AbortError') chosen(dispatch, r.view, name, []); else { host.log(`${name}: refused: ${e?.name ?? e}`); dispatch(r.view, 27, ''); } }
      },
      /** `saveFile`'s `startIn` (LLP 1173 D2), as the browser's save picker takes it. */
      startIn: (path, name) => startIn(path, name, host.log),
      /** The agent's answer to a held picker: the driver's files as handles. */
      answer(r, name, files) {
        const dispatch = since();
        if (r.answered === 'cancel') return chosen(dispatch, r.node, name, []);
        return chosen(dispatch, r.node, name, fromDriver(files));
      },
    };
    return { ...api, at: g => pinnedTo(api, g, v => { pinned = v; }) };
  },
};

function pinnedTo(api, g, pin) {
  return Object.fromEntries(Object.entries(api).map(([name, f]) => [name, (...args) => { pin(g); try { return f(...args); } finally { pin(undefined); } }]));
}
