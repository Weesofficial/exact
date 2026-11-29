// LLP 1069.002 A1.13: `compressImage` and `transformImage` read a document the
// person chose as their source on the web, as ibex2's image job does on
// Hermes: `fs.read` on the document and `fs.write` on the app file are
// admitted before the document is opened, its File is read in the page, and a
// document is never the destination.
import { expect, test } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { cdpBrowser, chromium } from '../../scripts/agent-launch.mjs';
import { need } from '../../scripts/coverage.mjs';
const { unavailable } = chromium(), chromeTest = need('chrome', unavailable);

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const built = spawnSync('cargo', ['build', '-q', '-p', 'exact-web-js'], { cwd: ROOT, encoding: 'utf8' });
if (built.status !== 0) throw new Error(built.stderr || 'grant normalizer build failed');
const normalizer = resolve(process.env.CARGO_TARGET_DIR || resolve(ROOT, 'target'), `debug/exact-web-js${process.platform === 'win32' ? '.exe' : ''}`);
function normalized(spec) {
  const scratch = mkdtempSync(resolve(tmpdir(), 'exact-grants-')), input = resolve(scratch, 'grants.txt');
  writeFileSync(input, spec);
  const result = spawnSync(normalizer, ['normalize-grants', input], { cwd: ROOT, encoding: 'utf8' });
  rmSync(scratch, { recursive: true });
  if (result.status !== 0) throw new Error(result.stderr || 'grant normalizer failed');
  return JSON.parse(result.stdout);
}
const PHOTO = readFileSync(resolve(ROOT, 'scripts/fixtures/picker/oriented-gps.jpg')).toString('base64');
const FILES = [{ path: 'photo.jpg', bytes: PHOTO }];
const OPTIONS = { maxDimension: 32, maxBytes: 2_000_000 };
const code = (p) => p.then(() => 'ok', (e) => `${e.kind ?? e.name} ${e.code}`);
const choose = () => {
  let doc;
  globalThis.exact.documents.install({ generation: () => 0, dispatch: (_, kind, payload) => { doc = payload; }, log() {}, openFile: () => false })
    .answer({ node: 1 }, 'showDirectoryPicker', [{ name: 'chosen', files: FILES }]);
  return doc;
};

test('a chosen photo is handed to the image call as its File, under both grants', async () => {
  globalThis.exact = {};
  try {
    await import(`./documents-glue.js?image=${Date.now()}`);
    const doc = choose(), { image } = globalThis.exact.documents;
    const both = normalized('fs.read doc:/\nfs.write app:/data');
    // A stand-in for the app's file system: what it is handed, and whether it opened the document.
    let opened = 0, handed = null;
    const app = { async compressImage(from, to, options, open) { opened++; handed = [from, to, options, await open()]; } };
    await image('compressImage', `${doc}/photo.jpg`, 'app:/data/photo.jpg', OPTIONS, both, app);
    expect(handed.slice(0, 3)).toEqual([`${doc}/photo.jpg`, 'app:/data/photo.jpg', OPTIONS]);
    expect([handed[3] instanceof File, handed[3].name, handed[3].size]).toEqual([true, 'photo.jpg', Buffer.from(PHOTO, 'base64').length]);
    // Without `fs.read` on the document nothing is asked of the app's file system.
    expect(await code(image('compressImage', `${doc}/photo.jpg`, 'app:/data/photo.jpg', OPTIONS, normalized('fs.write app:/data'), app))).toBe('Unavailable denied');
    expect(opened).toBe(1);
    // The real file system refuses an unwritable destination before the document is opened, and a document as the destination
    const { createFileSystem } = await import('./storage-fs.js');
    const fs = createFileSystem('test.image', normalized('fs.read doc:/\nfs.write app:/cache\nfs.write doc:/'));
    let touched = false;
    const open = async () => { touched = true; };
    await expect(fs.compressImage(`${doc}/photo.jpg`, 'app:/data/photo.jpg', OPTIONS, open)).rejects.toThrow(/^denied: fs.write app:\/data\/photo.jpg/);
    for (const [method, from, to, opener] of [
      ['compressImage', 'app:/cache/photo.jpg', `${doc}/copy.jpg`, undefined],
      ['transformImage', `${doc}/photo.jpg`, `${doc}/copy.jpg`, open],
      ['compressImage', `${doc}/photo.jpg`, 'app:/cache/photo.jpg', undefined],
    ]) {
      await expect(fs[method](from, to, OPTIONS, opener)).rejects.toThrow(`${method}: needs an app:/ destination and an app:/ or doc: source`);
    }
    expect(touched).toBe(false);
  } finally { delete globalThis.exact; }
});

// A Rust source's storage request takes the same path, and the same refusals.
test('a Rust request compresses a document only into an app file it may write', async () => {
  globalThis.exact = {};
  const location = Object.getOwnPropertyDescriptor(globalThis, 'location');
  Object.defineProperty(globalThis, 'location', { configurable: true, value: { href: 'http://127.0.0.1/' } });
  try {
    const { createStorageRequests } = await import('./storage-request.js');
    const doc = choose();
    const run = async (grants, path, destination) => JSON.parse(new TextDecoder().decode(await createStorageRequests('test.image', normalized(grants))
      .run(JSON.stringify({ version: 1, op: 'fs.compressImage', args: { path, destination, ...OPTIONS } })))).error;
    expect(await run('fs.read doc:/\nfs.write app:/cache', `${doc}/photo.jpg`, 'app:/data/photo.jpg')).toStartWith('denied: fs.write app:/data/photo.jpg');
    expect(await run('fs.write app:/data', `${doc}/photo.jpg`, 'app:/data/photo.jpg')).toStartWith('denied: fs.compressImage');
    expect(await run('fs.read doc:/\nfs.write doc:/', 'app:/data/photo.jpg', `${doc}/copy.jpg`)).toBe('compressImage: needs an app:/ destination and an app:/ or doc: source');
  } finally {
    delete globalThis.exact;
    if (location) Object.defineProperty(globalThis, 'location', location); else delete globalThis.location;
  }
});

// The real store and codec in a browser: the photo compresses into app:/data, upright, and reads back as a JPEG.
chromeTest('a chosen photo compresses into app:/data in the page', async () => {
  const grants = normalized('fs.read doc:/\nfs.read app:/data\nfs.write app:/data');
  const dir = resolve(ROOT, 'host/web');
  const page = Bun.serve({ port: 0, fetch(request) {
    const name = new URL(request.url).pathname === '/' ? '' : decodeURIComponent(new URL(request.url).pathname.slice(1));
    const file = resolve(dir, name);
    if (!name) return new Response('<!doctype html><title>image</title>', { headers: { 'content-type': 'text/html' } });
    if (!file.startsWith(dir + sep) || !existsSync(file)) return new Response('not found', { status: 404 });
    return new Response(Bun.file(file), { headers: { 'content-type': 'text/javascript' } });
  } });
  let suite;
  try {
    suite = await cdpBrowser();
    const { cdp } = suite, { sessionId } = await suite.page();
    const call = (method, params = {}) => cdp.send(method, params, sessionId);
    await call('Page.enable');
    // Wait for the page's load, since Page.navigate answers before its navigation commits and the expression must run in the page
    let listener;
    const loaded = new Promise((r) => cdp.listeners.push(listener = (msg) => { if (msg.sessionId === sessionId && msg.method === 'Page.loadEventFired') r(); }));
    await call('Page.navigate', { url: page.url.href });
    await loaded;
    cdp.listeners.splice(cdp.listeners.indexOf(listener), 1);
    const expression = `(async () => {
      globalThis.exact = {};
      await import('/documents-glue.js');
      const { createFileSystem } = await import('/storage-fs.js');
      let doc;
      const host = exact.documents.install({ generation: () => 0, dispatch: (_, kind, payload) => { doc = payload; }, log() {}, openFile: () => false });
      host.answer({ node: 1 }, 'showDirectoryPicker', [{ name: 'chosen', files: ${JSON.stringify(FILES)} }]);
      const grants = ${JSON.stringify(grants)}, fs = createFileSystem('test.image-' + Date.now(), grants);
      const r = await exact.documents.image('compressImage', doc + '/photo.jpg', 'app:/data/photo.jpg', ${JSON.stringify(OPTIONS)}, grants, fs);
      const back = new Uint8Array(await fs.readFile('app:/data/photo.jpg'));
      return [r.path, r.type, r.width, r.height, back[0].toString(16), back[1].toString(16), back.byteLength === r.size].join(' ');
    })()`;
    const out = await call('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    expect(out.result.value, JSON.stringify(out.exceptionDetails)).toBe('app:/data/photo.jpg image/jpeg 24 32 ff d8 true');
  } finally {
    await suite?.close();
    page.stop(true);
  }
}, 60_000);
