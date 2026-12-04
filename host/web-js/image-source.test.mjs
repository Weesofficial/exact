// image-source.js: a plan that binds an image's source and writes no symbol as one runs symbols.js when a source
// first names one. First the module alone, beside stand-ins for the runtime and symbols.js; then built apps
// in a browser, under the agent, and as served pages.
import { afterAll, expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { open } from '../../scripts/agent.mjs';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { engineTests } from '../../scripts/coverage.mjs';
import { builtFile } from './content-names.mjs';
import { webCompiler } from './module.mjs';

const ROOT = resolve(import.meta.dir, '../..');
const engineTest = await engineTests(['chromium', 'webkit']);
// Every directory a test made: a build is shared by the tests after the one that made it.
const made = [];
afterAll(() => { for (const dir of made) rmSync(dir, { recursive: true, force: true }); });

/** image-source.js beside a runtime that is `rt` and a symbols.js that is `symbolsModule`. */
function staged(rt, symbolsModule) {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-image-source-'));
  made.push(dir);
  copyFileSync(resolve(import.meta.dir, 'image-source.js'), resolve(dir, 'image-source.js'));
  writeFileSync(resolve(dir, 'rt.js'), 'export const { PropHooks, inflight, journal, clock, owner, scope, onEnd } = globalThis.imageSourceRt;\n');
  writeFileSync(resolve(dir, 'symbols.js'), symbolsModule);
  globalThis.imageSourceRt = rt;
  return import(resolve(dir, 'image-source.js'));
}
// symbols.js as the module sees it: it waits for `rt.arrived`, its hook goes over the one there and takes a symbol or
// an app's file, and it answers its refresh, and `rt.roles` as its load of every role.
const SYMBOLS = `import { PropHooks, owner } from './rt.js';
  const rt = globalThis.imageSourceRt;
  await rt.arrived;
  export function symbols(table) {
    const prior = PropHooks.src;
    rt.tables.push(table);
    PropHooks.src = (e, v) => prior?.(e, v) || (rt.drawn.push([e.name, v, owner()]), /^(symbol:|app:\\/)/.test(v));
    return () => rt.refreshes++;
  }
  export const roles = () => rt.roles;`;
// `effect`: the effect a source is written under; `scope` runs under a child of the one it is given. `template`: what
// image-pass.js is asked for a source that is a file.
const runtime = () => {
  const rt = { PropHooks: {}, inflight: { n: 0 }, journal: [], clock: { now: 7 }, ends: [], effect: null, tables: [], drawn: [], refreshes: 0, templates: [],
    owner: () => rt.effect, onEnd: f => rt.ends.push(f),
    scope: (f, parent) => { const was = rt.effect; rt.effect = `under ${parent}`; try { f(); } finally { rt.effect = was; } } };
  rt.arrived = new Promise(r => { rt.arrive = r; });
  rt.template = (e, v) => rt.templates.push([e.name, v]);
  rt.write = (e, v, effect = e.name) => { rt.effect = effect; try { return rt.PropHooks.src(e, v); } finally { rt.effect = null; } };
  return rt;
};
const picture = (name, attrs = {}) => {
  const map = new Map(Object.entries(attrs));
  return { name, localName: 'img', map, getAttribute: k => map.get(k) ?? null, hasAttribute: k => map.has(k), setAttribute: (k, v) => map.set(k, v), removeAttribute: k => map.delete(k) };
};
const settled = async rt => { while (rt.inflight.n) await Bun.sleep(1); };

test('a file is the picture\'s own source, and a symbol or an app:/ file waits for symbols.js untouched and ends at its last source', async () => {
  const rt = runtime(), table = { share: ['M0 0', 0] };
  const { sources } = await staged(rt, SYMBOLS);
  rt.PropHooks.src = (e, v) => !!v?.startsWith('swatch:'); // a package's scheme, hooked first
  sources(rt.template, table);

  const plain = picture('plain', { src: 'assets/old.png' });
  expect([rt.write(plain, 'assets/a.png'), rt.write(plain, 'swatch:red'), rt.write({ localName: 'iframe' }, 'app:/page.html')]).toEqual([false, true, false]);
  expect([rt.write(plain, `data:image/png;base64,${'A'.repeat(1024 * 1024)}`), plain.map.has('src'), rt.journal]).toEqual([true, false, ['t=7 image refused: a data: source is over 1048576 bytes']]);
  // Only the file was a template's to take.
  expect([rt.inflight.n, rt.templates]).toEqual([0, [['plain', 'assets/a.png']]]);

  const first = picture('first', { src: 'assets/old.png' }), changed = picture('changed'), back = picture('back', { src: 'assets/old.png' }), taken = picture('taken');
  const marks = () => ({ src: 'data:placeholder', 'data-symbol-source': 'symbol:share', 'data-symbol-path': 'M0 0', 'data-symbol-fill': '', 'data-symbol-sized': '' });
  const served = picture('served', marks()), left = picture('left', marks()), emptied = picture('emptied', marks()), packaged = picture('packaged', marks());
  const file = picture('file'), ended = picture('ended');
  // A picture that shows a file keeps it for the wait, marked so that the file's `load` is unsaid (elements.js).
  expect([rt.write(first, 'symbol:share'), first.map.get('src'), first.$appPending]).toEqual([true, 'assets/old.png', -1]);
  rt.write(changed, 'symbol:share'); rt.write(changed, 'symbol:heart');
  rt.write(back, 'symbol:share');
  expect([rt.write(back, 'assets/b.png'), back.$appPending]).toEqual([false, 0]);
  // A source a package takes ends the wait for a symbol.
  rt.write(taken, 'symbol:share');
  expect(rt.write(taken, 'swatch:red')).toBe(true);
  // A served symbol keeps its marks while its source is a symbol. One that is a symbol no longer loses them with the
  // source, whoever takes it: they would keep its file's `load` and `error` unsaid (elements.js). The mark of its
  // authored size is the build's and stays. A served app's file is forgotten likewise.
  rt.write(served, 'symbol:heart');
  expect([rt.write(left, 'assets/c.png'), rt.write(emptied, null), rt.write(packaged, 'swatch:red'), rt.templates.at(-1)]).toEqual([false, false, true, ['emptied', null]]);
  expect([served, left, emptied, packaged].map(e => [...e.map.keys()].filter(name => name.startsWith('data-symbol-')).length)).toEqual([4, 1, 1, 1]);
  const app = picture('app', { 'data-app-src': 'app:/data/old.png' });
  expect([rt.write(app, 'assets/d.png'), app.map.has('data-app-src')]).toEqual([false, false]);
  rt.write(file, 'app:/data/a.png');
  const ends = rt.ends.length;
  rt.write(ended, 'symbol:share');
  rt.ends[ends]();
  // One load is out for all of them, and nothing is drawn before it lands.
  expect([served.map.get('src'), rt.inflight.n, rt.drawn]).toEqual(['data:placeholder', 1, []]);

  rt.arrive();
  await settled(rt);
  expect([rt.tables, rt.refreshes]).toEqual([[table], 1]);
  expect(rt.drawn).toEqual([['first', 'symbol:share', 'under first'], ['changed', 'symbol:heart', 'under changed'], ['served', 'symbol:heart', 'under served'],
    ['file', 'app:/data/a.png', 'under file']]);
  expect([first, changed, served, file].map(e => e.$appPending)).toEqual([0, 0, 0, 0]);
  // symbols.js's hook is over this one now, which only lets the package's go first.
  expect([rt.write(plain, 'symbol:heart'), rt.write(plain, 'swatch:red'), rt.drawn.length, rt.templates.length]).toEqual([true, true, 5, 5]);
});

test('symbols.js that does not load is said each time, its pictures show nothing, and the next symbol asks for it again', async () => {
  const rt = runtime();
  const { sources } = await staged(rt, "throw new Error('offline');");
  sources(rt.template);
  const first = picture('first', { src: 'assets/old.png' });
  expect(rt.write(first, 'symbol:share')).toBe(true);
  await settled(rt);
  expect([first.map.has('src'), rt.journal, rt.templates]).toEqual([false, ['t=7 symbols: unavailable: offline'], [['first', null]]]);
  rt.write(picture('second'), 'symbol:heart');
  expect(rt.inflight.n).toBe(1);
  await settled(rt);
  expect(rt.journal.length).toBe(2);
});

test('the wait a first render began is symbols.js, and every role its sources asked for', async () => {
  const was = [globalThis.document, globalThis.window];
  try {
    // None until a source names a symbol.
    const rt = runtime();
    const { first, sources } = await staged(rt, SYMBOLS);
    sources(null, {});
    expect([first(), rt.write(picture('file'), 'assets/a.png'), first()]).toEqual([null, false, null]);
    let role;
    rt.roles = new Promise(r => { role = r; });
    rt.write(picture('pic'), 'symbol:share');
    let ended = false;
    const waited = first().then(() => { ended = true; });
    rt.arrive();
    while (!rt.drawn.length) await Bun.sleep(1);
    await Bun.sleep(1);
    expect([ended, rt.inflight.n]).toEqual([false, 1]);
    role();
    await waited;
    expect(rt.inflight.n).toBe(0);

    // A served document that shows a symbol asks for symbols.js as the module starts, and one that shows none does not.
    const shown = runtime();
    globalThis.window = {};
    globalThis.document = { querySelector: () => ({}) };
    const served = await staged(shown, SYMBOLS);
    expect([shown.inflight.n, typeof served.first()?.then]).toEqual([1, 'function']);
    shown.arrive();
    await settled(shown);
    const plain = runtime();
    globalThis.document = { querySelector: () => null };
    expect([(await staged(plain, SYMBOLS)).first(), plain.inflight.n]).toEqual([null, 0]);
  } finally { [globalThis.document, globalThis.window] = was; }
});

// The picture's source is a plain file until `n` is 2, then a symbol the plan's strings do not name: assembled, as a
// data module's answer would be. `named` writes the same source as one string, as the plan of #2648 does; `drawn`
// adds an image whose written source is a symbol, which links symbols.js into the entry; `second` is another file
// while `n` is 1.
const app = ({ n = 0, named = false, drawn = false, second = false, routes = '' } = {}) => `${routes}component App
  state n = ${n}
  state scheme = "symbol"
  state loads = 0
  action next
    n = n + 1
  action back
    n = n - 1
  action loaded
    loads = loads + 1
  view
    column
      button "Next" press=next testId="next"
      button "Back" press=back testId="back"
      image (n == 2 ? ${named ? '"symbol:share"' : '`${scheme}:share`'} : ${second ? 'n == 1 ? "assets/b.svg" : ' : ''}"assets/a.svg") width=16 height=16 alt="" load=loaded testId="pic"
      text \`\${loads}\` testId="loads"${drawn ? '\n      image "symbol:heart" width=16 height=16 alt=""' : ''}
`;
function build(name, contract, render) {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  mkdirSync(resolve(ROOT, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(ROOT, `target/image-source-${name}-`)), dist = resolve(dir, 'dist');
  made.push(dir);
  mkdirSync(resolve(dir, 'assets'));
  for (const name of ['a', 'b']) writeFileSync(resolve(dir, `assets/${name}.svg`), '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16"/></svg>');
  writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Image Source', app: { id: `test.image-source.${name}`, name: 'Image Source' }, host: { web: {} } }));
  writeFileSync(resolve(dir, 'app.contract'), contract);
  const built = spawnSync(process.execPath, ['host/web-js/build.mjs', `image-source-${name}`, '--out', dist, '--render', render], { cwd: ROOT, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8' });
  expect({ status: built.status, error: built.status ? built.stdout + built.stderr : '' }).toEqual({ status: 0, error: '' });
  return dist;
}
/** `dist` served, each request's path in `requests`. A path that matches one of `late` answers after 300 ms, or once
 * that one's `release()` is called where it has one; one that matches `gone` is not found. symbols.js says that it
 * ran: a preload fetches it and runs none of it. */
function serve(dist, requests = [], late = [], gone = null) {
  const lates = [late].flat().map(test => [test, test.release && new Promise(release => { test.release = release; })]);
  return Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(request) {
    const path = decodeURIComponent(new URL(request.url).pathname);
    requests.push(path);
    for (const [test, held] of lates) if (test.test(path)) await (held ?? Bun.sleep(300));
    const file = path.startsWith('/shared/') ? resolve(ROOT, 'host/web', path.slice(8)) : resolve(dist, path === '/' ? 'index.html' : path.slice(1));
    if (gone?.test(path) || !existsSync(file)) return new Response('Not found', { status: 404 });
    return /^\/symbols-/.test(path) ? new Response(`${await Bun.file(file).text()}\nglobalThis.symbolsRan = true;`, { headers: { 'content-type': 'text/javascript' } }) : new Response(Bun.file(file));
  } });
}
/** A file whose name starts with `name`, held until the test lets it go: symbols.js's chunk, unless another is named. */
const heldChunk = (name = 'symbols-') => Object.assign(new RegExp(`^/${name}`), { release: true });
const chunkOf = dist => Object.values(JSON.parse(readFileSync(resolve(dist, 'routes.json'), 'utf8')).files).find(name => /^symbols-.*\.js$/.test(name));
/** Before the page's scripts: `frames` takes, at each frame the picture is in, whether it shows something (a symbol's
 * path as a mask over its box, or a file that has loaded) and whether that is a symbol. */
const watchFrames = page => page.addInitScript(() => {
  globalThis.frames = [];
  const sample = () => {
    const e = document.querySelector('[data-testid="pic"]');
    if (e) {
      const path = e.getAttribute('data-symbol-path'), symbol = path != null && getComputedStyle(e).maskImage.startsWith('url(');
      frames.push([symbol ? !!path && e.offsetWidth > 0 : !!e.getAttribute('src') && e.naturalWidth > 0, symbol].join());
    }
    requestAnimationFrame(sample);
  };
  requestAnimationFrame(sample);
});
const twoFrames = page => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
/** `frames`, each run of the same sample as one. */
const framesOf = async page => (await page.evaluate(() => frames)).filter((frame, i, all) => frame !== all[i - 1]);
const shown = page => page.evaluate(() => {
  const e = document.querySelector('[data-testid="pic"]');
  return { src: (e.getAttribute('src') ?? '').replace(/^(data:image\/svg\+xml|assets\/a)[^]*$/, '$1'), source: e.getAttribute('data-symbol-source'), drawn: !!e.getAttribute('data-symbol-path') && !!e.style.getPropertyValue('--exact-symbol-mask'),
    loads: document.querySelector('[data-testid="loads"]').textContent, symbols: typeof globalThis.exact?.refreshSymbols };
});
const file = { src: 'assets/a', source: null, drawn: false }, symbol = { src: 'data:image/svg+xml', source: 'symbol:share', drawn: true };

let onUse;
const onUseBuild = () => (onUse ??= build('on-use', app(), 'none'));

for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: symbols.js is a chunk the page fetches as it starts, and runs when the picture's source first is a symbol`, async () => {
  const dist = onUseBuild(), requests = [], server = serve(dist, requests), browser = await suiteBrowser(engine);
  try {
    const chunk = chunkOf(dist);
    expect([existsSync(resolve(dist, chunk)), readFileSync(resolve(dist, builtFile(dist, 'app.js')), 'utf8').includes(chunk)]).toEqual([true, true]);

    const page = await browser.newPage(), errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    page.on('requestfailed', request => errors.push(request.url()));
    await page.goto(server.url.href);
    const press = async (loads, drawn) => {
      await page.click('[data-testid="next"]');
      await page.waitForFunction(([loads, drawn]) => document.querySelector('[data-testid="loads"]').textContent === loads && !!document.querySelector('[data-testid="pic"]').style.getPropertyValue('--exact-symbol-mask') === drawn, [loads, drawn]);
      return shown(page);
    };
    await page.waitForFunction(() => document.querySelector('[data-testid="loads"]')?.textContent === '1');
    expect([engine, await shown(page)]).toEqual([engine, { ...file, loads: '1', symbols: 'undefined' }]);
    expect(await press('1', false)).toEqual({ ...file, loads: '1', symbols: 'undefined' });
    // symbols.js has run (`symbols`). A symbol fires no `load`; the file after it fires its own.
    expect(await press('1', true)).toEqual({ ...symbol, loads: '1', symbols: 'function' });
    expect(await press('2', false)).toEqual({ ...file, loads: '2', symbols: 'function' });
    // The chunk was fetched as the entry started, and no source that is no URL was.
    expect([requests.includes(`/${chunk}`), requests.filter(path => path.includes('symbol:')), errors]).toEqual([true, [], []]);
  } finally { await browser.close(); server.stop(true); }
}, 60000);

let namedPage, firstShell, reportShell, secondShell, secondOnUse;
const ROUTES = 'routes nav\n  home "/" render=build\n\n';
const namedPageBuild = () => (namedPage ??= build('named-page', app({ named: true, routes: ROUTES }), 'js'));

// #2648's plan, served as a page that shows the file: its entry holds no symbols.js, which runs at the press that
// makes the source a symbol. The chunk is held, to see what the picture shows while the page waits for it.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a picture that becomes a symbol shows its file until symbols.js draws the symbol`, async () => {
  const dist = namedPageBuild(), late = heldChunk(), requests = [], server = serve(dist, requests, late), browser = await suiteBrowser(engine);
  try {
    const entry = readFileSync(resolve(dist, builtFile(dist, 'app.js')), 'utf8');
    expect([entry.includes('data-symbol-mirror'), entry.includes(chunkOf(dist)), readFileSync(resolve(dist, 'index.html'), 'utf8').includes(chunkOf(dist))]).toEqual([false, true, false]);

    const page = await browser.newPage(), errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    await watchFrames(page);
    await page.goto(server.url.href, { waitUntil: 'domcontentloaded' });
    const loads = text => page.waitForFunction(text => document.querySelector('[data-testid="loads"]')?.textContent === text, text);
    await page.waitForFunction(() => globalThis.exact?.ready === true);
    await loads('1');
    await page.click('[data-testid="next"]');
    // From here, with the file loaded: symbols.js has not run, and nothing is in flight.
    expect(await page.evaluate(() => [exact.inflight.n, typeof exact.refreshSymbols, frames.splice(0).at(-1)])).toEqual([0, 'undefined', 'true,false']);
    await page.click('[data-testid="next"]');
    // The source is the symbol now, and the page waits for the chunk.
    await page.waitForFunction(() => exact.inflight.n === 1);
    await twoFrames(page);
    expect([engine, await shown(page), await framesOf(page)]).toEqual([engine, { ...file, loads: '1', symbols: 'undefined' }, ['true,false']]);
    late.release();
    await page.waitForFunction(() => !!document.querySelector('[data-testid="pic"]').style.getPropertyValue('--exact-symbol-mask'));
    await twoFrames(page);
    // No frame between the two: the picture was never empty.
    expect([await shown(page), await framesOf(page), errors]).toEqual([{ ...symbol, loads: '1', symbols: 'function' }, ['true,false', 'true,true'], []]);
    await page.click('[data-testid="next"]');
    await loads('2');
    expect(await shown(page)).toEqual({ ...file, loads: '2', symbols: 'function' });
    expect(requests.filter(path => path.includes('symbol:'))).toEqual([]);
  } finally { late.release(); await browser.close(); server.stop(true); }
}, 90000);

const booted = page => page.waitForFunction(() => document.getElementById('exact-root')?.dataset.bootMs != null);
const ran = page => page.evaluate(() => [globalThis.symbolsRan ?? false, typeof exact.refreshSymbols]);

// #2648's own app, served nothing to adopt: the head asks for symbols.js beside the entry, and none of it runs until
// the press that makes the source a symbol.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a shell whose plan names a symbol fetches symbols.js and runs it at the press that shows one`, async () => {
  const dist = (reportShell ??= build('report-shell', app({ named: true }), 'none')), requests = [], server = serve(dist, requests), browser = await suiteBrowser(engine);
  try {
    const chunk = chunkOf(dist);
    expect(readFileSync(resolve(dist, 'index.html'), 'utf8')).toContain(`<link rel="modulepreload" href="./${chunk}" data-exact-asks>`);
    const page = await browser.newPage(), errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    await watchFrames(page);
    await page.goto(server.url.href);
    await page.waitForFunction(() => globalThis.exact?.ready === true && document.querySelector('[data-testid="loads"]').textContent === '1');
    await page.click('[data-testid="next"]');
    await twoFrames(page);
    // Fetched, and not run: nothing waits for it.
    expect([engine, requests.includes(`/${chunk}`), await ran(page), await page.evaluate(() => [exact.inflight.n, frames.splice(0).at(-1)]), await shown(page)]).toEqual([engine, true, [false, 'undefined'], [0, 'true,false'], { ...file, loads: '1', symbols: 'undefined' }]);
    await page.click('[data-testid="next"]');
    await page.waitForFunction(() => !!document.querySelector('[data-testid="pic"]').style.getPropertyValue('--exact-symbol-mask'));
    await twoFrames(page);
    expect([await ran(page), await shown(page), await framesOf(page), requests.filter(path => path === `/${chunk}`).length, errors]).toEqual([[true, 'function'], { ...symbol, loads: '1', symbols: 'function' }, ['true,false', 'true,true'], 1, []]);
  } finally { await browser.close(); server.stop(true); }
}, 90000);

// A first render may name a symbol its plan's strings do not: `exact.ready` is the wait for symbols.js that render
// began, and for the roles it asked for.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a shell whose first render names a symbol is ready once the symbol is drawn`, async () => {
  const dist = (firstShell ??= build('first-shell', app({ n: 2 }), 'none')), late = heldChunk(), server = serve(dist, [], late), browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    await page.goto(server.url.href, { waitUntil: 'domcontentloaded' });
    await booted(page);
    await twoFrames(page);
    expect([engine, ...await page.evaluate(() => [!!document.querySelector('[data-testid="pic"]'), exact.ready === true, exact.inflight.n, globalThis.symbolsRan ?? false])]).toEqual([engine, true, false, 1, false]);
    late.release();
    await page.waitForFunction(() => globalThis.exact?.ready === true);
    expect(await shown(page)).toEqual({ ...symbol, loads: '0', symbols: 'function' });
  } finally { late.release(); await browser.close(); server.stop(true); }
}, 90000);

// A file still on its way when the source becomes a symbol arrives while the page waits for symbols.js: its `load`
// is the old source's, and is not said. The same file as the source again has its `load` said then.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a file that loads after its picture's source became a symbol says no load`, async () => {
  const dist = (secondShell ??= build('second-shell', app({ named: true, second: true }), 'none')), chunk = heldChunk(), raster = heldChunk('assets/b'), server = serve(dist, [], [chunk, raster]), browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    await page.goto(server.url.href, { waitUntil: 'domcontentloaded' });
    const loads = text => page.waitForFunction(text => document.querySelector('[data-testid="loads"]')?.textContent === text, text);
    await loads('1');
    await page.click('[data-testid="next"]');
    await page.click('[data-testid="next"]');
    await page.waitForFunction(() => exact.inflight.n === 1);
    raster.release();
    await page.waitForFunction(() => document.querySelector('[data-testid="pic"]').naturalWidth > 0 && document.querySelector('[data-testid="pic"]').getAttribute('src').startsWith('assets/b'));
    await twoFrames(page);
    expect([engine, (await shown(page)).loads]).toEqual([engine, '1']);
    await page.click('[data-testid="back"]');
    await loads('2');
    await page.click('[data-testid="next"]');
    chunk.release();
    await page.waitForFunction(() => !!document.querySelector('[data-testid="pic"]').style.getPropertyValue('--exact-symbol-mask'));
    expect(await shown(page)).toEqual({ ...symbol, loads: '2', symbols: 'function' });
  } finally { chunk.release(); raster.release(); await browser.close(); server.stop(true); }
}, 90000);

// A role the plan's table has not got waits for every role (symbol-roles.js), after symbols.js is here.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a picture that becomes a symbol of a role still loading shows its file until the role is drawn`, async () => {
  const late = heldChunk('symbol-roles-'), server = serve(onUseBuild(), [], late), browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    await watchFrames(page);
    await page.goto(server.url.href);
    await page.waitForFunction(() => document.querySelector('[data-testid="loads"]')?.textContent === '1');
    await page.click('[data-testid="next"]');
    await page.evaluate(() => frames.splice(0));
    await page.click('[data-testid="next"]');
    await page.waitForFunction(() => typeof exact.refreshSymbols === 'function');
    await twoFrames(page);
    await twoFrames(page);
    expect([engine, await page.evaluate(() => exact.inflight.n > 0), await framesOf(page)]).toEqual([engine, true, ['true,false']]);
    late.release();
    await page.waitForFunction(() => !!document.querySelector('[data-testid="pic"]').getAttribute('data-symbol-path'));
    await twoFrames(page);
    expect([await shown(page), await framesOf(page)]).toEqual([{ ...symbol, loads: '1', symbols: 'function' }, ['true,false', 'true,true']]);
  } finally { late.release(); await browser.close(); server.stop(true); }
}, 90000);

// The same once symbols.js is here, where the role waits for every role: the file's `load` is held back while the
// source is the role, and said when the file is the source again.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a file that loads while its picture waits for a role says its load when it is the source again`, async () => {
  const dist = (secondOnUse ??= build('second-on-use', app({ second: true }), 'none')), table = heldChunk('symbol-roles-'), raster = heldChunk('assets/b'), server = serve(dist, [], [table, raster]), browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    await page.goto(server.url.href, { waitUntil: 'domcontentloaded' });
    const loads = text => page.waitForFunction(text => document.querySelector('[data-testid="loads"]')?.textContent === text, text, { timeout: 10000 });
    await loads('1');
    await page.click('[data-testid="next"]');
    await page.click('[data-testid="next"]');
    await page.waitForFunction(() => typeof exact.refreshSymbols === 'function');
    raster.release();
    await page.waitForFunction(() => document.querySelector('[data-testid="pic"]').naturalWidth > 0 && document.querySelector('[data-testid="pic"]').getAttribute('src').startsWith('assets/b'));
    await twoFrames(page);
    expect([engine, (await shown(page)).loads]).toEqual([engine, '1']);
    await page.click('[data-testid="back"]');
    await loads('2');
    expect(await shown(page)).toEqual({ ...file, src: expect.stringMatching(/^assets\/b/), loads: '2', symbols: 'function' });
  } finally { table.release(); raster.release(); await browser.close(); server.stop(true); }
}, 90000);

// Every role that does not load leaves a role the table has not got unknown: its picture is the role's empty box, as
// one that showed nothing is, and no longer the file it kept.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a picture that waits for a role is the role's empty box once every role fails to load`, async () => {
  const server = serve(onUseBuild(), [], [], /^\/symbol-roles-/), browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    await page.goto(server.url.href, { waitUntil: 'domcontentloaded' });
    await page.waitForFunction(() => document.querySelector('[data-testid="loads"]')?.textContent === '1');
    await page.click('[data-testid="next"]');
    await page.click('[data-testid="next"]');
    await page.waitForFunction(() => exact.journal.some(line => line.includes('symbol roles: unavailable')) && exact.inflight.n === 0);
    await twoFrames(page);
    expect([engine, ...await page.evaluate(() => { const e = document.querySelector('[data-testid="pic"]'); return [e.getAttribute('data-symbol-source'), e.getAttribute('data-symbol-path'), (e.getAttribute('src') ?? '').slice(0, 18), e.$appPending]; })])
      .toEqual([engine, 'symbol:share', '', 'data:image/svg+xml', 0]);
  } finally { await browser.close(); server.stop(true); }
}, 90000);

test('the agent\'s settle waits for symbols.js, so a drive reads the symbol and never the wait for it', async () => {
  const server = serve(onUseBuild(), [], /^\/symbols-/);
  let session;
  try {
    session = await open({ host: 'web', url: server.url.href });
    await session.tap('next');
    await session.tap('next');
    expect(await session.clock('settle')).toMatchObject({ settled: true });
    expect(await session.carrier.evaluate(`(() => { const e = document.querySelector('[data-testid="pic"]'); return [e.getAttribute('data-symbol-source'), !!e.style.getPropertyValue('--exact-symbol-mask')]; })()`)).toEqual(['symbol:share', true]);
  } finally { await session?.close(); server.stop(true); }
}, 60000);

const servedBuilds = {};
/** The plan served as a page that shows the symbol; `drawn` links symbols.js into its entry. */
const servedBuild = drawn => (servedBuilds[drawn] ??= build(drawn ? 'served-drawn' : 'served', app({ n: 2, named: drawn, drawn, routes: ROUTES }), 'js'));

engineTest.chromium('chromium: a served symbol is the markup a plan with symbols.js in its entry serves, and its page writes no more to it than that plan\'s does', async () => {
  // The picture's attributes in name order: the two plans write the same ones in different orders.
  const picture = html => html.match(/<img[^>]*data-testid="pic"[^>]*>/)[0].match(/ [\w-]+(?:="[^"]*")?/g).sort().join('');
  const dists = [false, true].map(servedBuild);
  const [served, drawn] = dists.map(dist => picture(readFileSync(resolve(dist, 'index.html'), 'utf8')));
  expect(served).toContain('data-symbol-path="M');
  expect(served).toBe(drawn);
  expect(served).toContain(' data-symbol-source="symbol:share"');
  expect(dists.map(dist => !!chunkOf(dist))).toEqual([true, false]);

  // The chunk is asked for as the entry starts. The page adopts the served mask and source while it waits.
  const writes = async (dist, chunk) => {
    const late = heldChunk(), requests = [], server = serve(dist, requests, late), browser = await suiteBrowser('chromium');
    try {
      const page = await browser.newPage();
      await page.addInitScript(() => {
        globalThis.writes = [];
        new MutationObserver(records => { for (const r of records) if (r.target.getAttribute?.('data-testid') === 'pic' && r.attributeName !== 'style' && r.oldValue !== r.target.getAttribute(r.attributeName)) writes.push(r.attributeName); })
          .observe(document, { attributes: true, attributeOldValue: true, subtree: true });
      });
      await page.goto(server.url.href, { waitUntil: 'domcontentloaded' });
      await booted(page);
      if (chunk) expect([requests.includes(`/${chunkOf(dist)}`), ...await page.evaluate(() => [typeof exact.refreshSymbols, writes])]).toEqual([true, 'undefined', []]);
      late.release();
      await page.waitForFunction(() => !!document.querySelector('[data-testid="pic"]').style.getPropertyValue('--exact-symbol-fit'));
      await twoFrames(page);
      return await page.evaluate(() => writes);
    } finally { late.release(); await browser.close(); server.stop(true); }
  };
  expect(await writes(dists[0], true)).toEqual(await writes(dists[1], false));
}, 120000);

// The page adopts its served symbol before symbols.js has run, and a press can change the source in that time.
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a served symbol that becomes a file before symbols.js runs is the file, and its load is said`, async () => {
  const late = heldChunk(), server = serve(servedBuild(false), [], late), browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage();
    await page.goto(server.url.href, { waitUntil: 'domcontentloaded' });
    await booted(page);
    await page.click('[data-testid="next"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="loads"]').textContent === '1', null, { timeout: 10000 });
    const marks = () => page.evaluate(() => document.querySelector('[data-testid="pic"]').getAttributeNames().filter(name => name.startsWith('data-symbol-')));
    expect([engine, await shown(page), await marks()]).toEqual([engine, { ...file, loads: '1', symbols: 'undefined' }, ['data-symbol-sized']]);
    late.release();
    await page.waitForFunction(() => typeof exact.refreshSymbols === 'function');
    await twoFrames(page);
    expect([await shown(page), await marks()]).toEqual([{ ...file, loads: '1', symbols: 'function' }, ['data-symbol-sized']]);
  } finally { late.release(); await browser.close(); server.stop(true); }
}, 90000);

// GitHub #3281's app, as a development build: its plan binds a tinted picture's source and reads `exactTime()`, and
// Rolldown gives image-pass.js a chunk of its own, which the browser runs before the entry has filled the runtime link.
const OWN_CHUNK = `shape Now
  epochAtZero: number

component App
  resource now = exactTime() as shape Now
  view
    image (now.epochAtZero > 0 ? "assets/a.svg" : "assets/b.svg") -exact-tint-color="currentcolor" width=16 height=16 testId="pic"
`;
let ownChunk;
for (const engine of ['chromium', 'webkit']) engineTest[engine](`${engine}: a page boots where image-pass.js is a chunk that runs before the entry`, async () => {
  const dist = (ownChunk ??= build('own-chunk', OWN_CHUNK, 'js')), server = serve(dist), browser = await suiteBrowser(engine);
  try {
    // Without that chunk the page boots whatever the module reads as it loads.
    expect(readdirSync(dist).filter(name => /^image-pass-.*\.js$/.test(name)).length).toBe(1);
    const page = await browser.newPage(), errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    await page.goto(server.url.href);
    await page.waitForFunction(() => globalThis.exact?.ready === true);
    const template = await page.evaluate(() => {
      const e = document.querySelector('[data-testid="pic"]');
      return [e.hasAttribute('data-exact-tinted'), e.style.getPropertyValue('mask-image') === `url(${JSON.stringify(e.getAttribute('src'))})`];
    });
    expect([engine, template, errors]).toEqual([engine, [true, true], []]);
  } finally { await browser.close(); server.stop(true); }
}, 90000);
