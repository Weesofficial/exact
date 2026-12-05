// Links and the browser's Back and Forward in an app with no navigation root, so no Back control and no `navigate`
// handler. Its page is a document (LLP 1115.000 D4.3): a link is a new visit and a new entry, as a browser's is,
// however often its address was visited (router.js `hostGo`); a Back or Forward returns to the entry's own visit where
// the router still holds it at the entry's address, and is a new visit there where the app has left it or moved it
// (routes.js `popped`); and a move to another page closes the popovers a light dismiss would.
import { test, expect, beforeAll, afterAll } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createServer } from 'node:http';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { serveBuildTree } from '../web/serve.mjs';
import { webCompiler } from './module.mjs';
import { sitePages } from './render.mjs';
import { renderedPages } from './rendered-pages.mjs';

const SOURCE = `routes nav
  home "/"
    list "/list"
      item "/list/:id"
  about "/about"

component App
  action home
    nav = go(nav, "/")
  action up
    nav = go(nav, "/list")
  action renamed
    nav = push(replace(nav, "/list?q=updated"), "/list/7")
  action again
    nav = push(go(nav, "/"), "/list/7")
  action requery
    nav = replace(nav, "/list?q=b")
  view
    column
      text \`\${top(nav).name} q=\${searchParam(top(nav), "q")}\` testId="title"
      link href="/list?q=a" testId="to-a"
        text "A"
      link href="/list?q=b" testId="to-b"
        text "B"
      link href="/list?q=a#part" testId="to-a-part"
        text "A part"
      link href="/" testId="to-home"
        text "Home"
      link href="/about" testId="to-about"
        text "About"
      button popovertarget="drawer" testId="open-drawer"
        text "Drawer"
      column id="drawer" popover="auto" testId="drawer"
        link href="/list?q=a" testId="drawer-a"
          text "A"
        link href="/about" testId="drawer-about"
          text "About"
      button popovertarget="menu" testId="open-menu"
        text "Menu"
      column id="menu" popover="auto" role="menu" testId="menu"
        link href="/" testId="menu-home"
          text "Home"
      button popovertarget="kept" testId="open-kept"
        text "Kept"
      column id="kept" popover="manual" testId="kept"
        link href="/list" testId="kept-list"
          text "List"
      button "Home" press=home testId="home"
      button "Up" press=up testId="up"
      button "Renamed" press=renamed testId="renamed"
      button "Again" press=again testId="again"
      button "Requery" press=requery testId="requery"
`;

let dir, server;
beforeAll(async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const root = resolve(import.meta.dir, '../..');
  dir = mkdtempSync(resolve(root, 'target/rootless-history-test-'));
  writeFileSync(resolve(dir, 'app.contract'), SOURCE);
  writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Rootless History', app: { id: 'test.rootless-history', name: 'Rootless History' }, host: { web: {} } }));
  const dist = resolve(dir, 'dist');
  const build = Bun.spawn([process.execPath, 'host/web-js/build.mjs', 'rootless-history', '--out', dist, '--render', 'none'], {
    cwd: root, env: { ...process.env, EXACT_APP_DIR: dir }, stdout: 'pipe', stderr: 'pipe',
  });
  const [status, stdout, stderr] = await Promise.all([build.exited, new Response(build.stdout).text(), new Response(build.stderr).text()]);
  expect({ status, error: status ? stdout + stderr : '' }).toEqual({ status: 0, error: '' });
  server = Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(req) {
    const path = new URL(req.url).pathname, file = Bun.file(resolve(dist, path.includes('.') ? path.slice(1) : 'index.html'));
    return await file.exists() ? new Response(file) : new Response('not found', { status: 404 });
  } });
}, 120_000);
afterAll(() => { server?.stop(true); if (dir) rmSync(dir, { recursive: true, force: true }); });

async function page(at, engine = 'chromium') {
  const browser = await suiteBrowser(engine), context = await browser.newContext({ viewport: { width: 390, height: 700 } });
  const p = await context.newPage(), errors = [];
  p.on('pageerror', e => errors.push(e.message));
  const until = (title, address) => p.waitForFunction(([title, address]) => document.querySelector('[data-testid=title]')?.textContent === title && location.pathname + location.search === address, [title, address], { timeout: 10_000 });
  // What the page said of its history: a refused traversal is journaled.
  const refusals = () => p.evaluate(() => globalThis.exact.journal.filter(line => line.includes('history:')));
  // A traversal has landed on the entry at `index`: what is shown, the whole address, the entry's stamp and, where
  // the engine lists its entries, the entry's place among them.
  const lands = async (title, address, index) => {
    await p.waitForFunction(([title, address, index]) => document.querySelector('[data-testid=title]')?.textContent === title
      && location.pathname + location.search + location.hash === address && history.state?.exact === index, [title, address, index], { timeout: 10_000 }).catch(() => {});
    expect(await p.evaluate(listed => [document.querySelector('[data-testid=title]')?.textContent, location.pathname + location.search + location.hash, history.state?.exact, listed ? navigation.currentEntry.index : null], engine === 'chromium'))
      .toEqual([title, address, index, engine === 'chromium' ? index : null]);
  };
  await p.goto(new URL(at, server.url).href);
  return { p, errors, until, lands, refusals, close: () => context.close() };
}

// Chromium lists the entries (the Navigation API); both engines show where Back and Forward land.
for (const engine of ['chromium', 'webkit']) test(`a link to an address visited before is a new entry, and Back and Forward follow each (${engine})`, async () => {
  const { p, errors, until, refusals, close } = await page('/list', engine);
  const entries = async () => engine === 'chromium' ? p.evaluate(() => [navigation.currentEntry.index, navigation.entries().length]) : null;
  const listed = (index, length) => engine === 'chromium' ? [index, length] : null;
  try {
    await until('list q=', '/list');
    for (const q of ['a', 'b', 'a', 'b']) {
      await p.click(`[data-testid=to-${q}]`);
      await until(`list q=${q}`, `/list?q=${q}`);
    }
    expect(await entries()).toEqual(listed(4, 5));
    for (const q of ['a', 'b', 'a']) {
      await p.evaluate(() => history.back());
      await until(`list q=${q}`, `/list?q=${q}`);
    }
    expect(await entries()).toEqual(listed(1, 5));
    for (const q of ['b', 'a', 'b']) {
      await p.evaluate(() => history.forward());
      await until(`list q=${q}`, `/list?q=${q}`);
    }
    // Two entries down is the earlier visit at the address shown, and the visit beneath that one is the first A's.
    await p.evaluate(() => history.go(-2));
    await p.waitForFunction(() => history.state?.exact === 2);
    await until('list q=b', '/list?q=b');
    await p.evaluate(() => history.back());
    await until('list q=a', '/list?q=a');
    expect([await entries(), errors, await refusals()]).toEqual([listed(1, 5), [], []]);
  } finally { await close(); }
}, 60_000);

for (const engine of ['chromium', 'webkit']) test(`a link to the address the page opened at is a new entry (${engine})`, async () => {
  // The route is flat, so the launch's stack is its visit alone, and Back from it would leave the app.
  const { p, errors, until, refusals, close } = await page('/about', engine);
  try {
    await until('about q=', '/about');
    await p.click('[data-testid=to-home]');
    await until('home q=', '/');
    await p.click('[data-testid=to-about]');
    await until('about q=', '/about');
    if (engine === 'chromium') expect(await p.evaluate(() => [navigation.currentEntry.index, navigation.entries().length])).toEqual([2, 3]);
    await p.evaluate(() => history.back());
    await until('home q=', '/');
    await p.evaluate(() => history.back());
    await until('about q=', '/about');
    expect([errors, await refusals()]).toEqual([[], []]);
  } finally { await close(); }
}, 60_000);

// A link to a fragment of the page shown is a second entry of its visit.
for (const engine of ['chromium', 'webkit']) test(`a traversal to either of two entries of one visit lands on that entry (${engine})`, async () => {
  const { p, errors, until, lands, refusals, close } = await page('/list', engine);
  try {
    await until('list q=', '/list');
    await p.click('[data-testid=to-a]');
    await until('list q=a', '/list?q=a');
    await p.click('[data-testid=to-a-part]');
    await lands('list q=a', '/list?q=a#part', 2);
    await p.click('[data-testid=to-about]');
    await until('about q=', '/about');
    await p.evaluate(() => history.go(-2));
    await lands('list q=a', '/list?q=a', 1);
    await p.evaluate(() => history.forward());
    await lands('list q=a', '/list?q=a#part', 2);
    await p.evaluate(() => history.forward());
    await lands('about q=', '/about', 3);
    // Two entries at once, each way, and then one entry back, to the fragment's
    await p.evaluate(() => history.go(-2));
    await lands('list q=a', '/list?q=a', 1);
    await p.evaluate(() => history.go(2));
    await lands('about q=', '/about', 3);
    await p.evaluate(() => history.back());
    await lands('list q=a', '/list?q=a#part', 2);
    expect([errors, await refusals()]).toEqual([[], []]);
  } finally { await close(); }
}, 60_000);

for (const engine of ['chromium', 'webkit']) test(`a traversal to an entry whose visit has since moved to another address shows the entry's address (${engine})`, async () => {
  const { p, errors, until, lands, refusals, close } = await page('/list?q=a', engine);
  try {
    await until('list q=a', '/list?q=a');
    await p.click('[data-testid=to-a-part]');
    await lands('list q=a', '/list?q=a#part', 1);
    // `replace` moves the visit and its second entry to another address; the first entry keeps the one it had.
    await p.click('[data-testid=requery]');
    await lands('list q=b', '/list?q=b', 1);
    await p.click('[data-testid=to-about]');
    await until('about q=', '/about');
    await p.evaluate(() => history.go(-2));
    await lands('list q=a', '/list?q=a', 0);
    await p.evaluate(() => history.forward());
    await lands('list q=b', '/list?q=b', 1);
    await p.evaluate(() => history.forward());
    await lands('about q=', '/about', 2);
    expect([errors, await refusals()]).toEqual([[], []]);
  } finally { await close(); }
}, 60_000);

for (const engine of ['chromium', 'webkit']) test(`a traversal to an entry whose visit moved lands on it though the page shown is at its address (${engine})`, async () => {
  const { p, errors, until, lands, refusals, close } = await page('/list?q=a', engine);
  try {
    await until('list q=a', '/list?q=a');
    await p.click('[data-testid=to-a-part]');
    await lands('list q=a', '/list?q=a#part', 1);
    await p.click('[data-testid=requery]');
    await lands('list q=b', '/list?q=b', 1);
    // A second visit at the first entry's address, over the visit that entry names
    await p.click('[data-testid=to-a]');
    await lands('list q=a', '/list?q=a', 2);
    await p.evaluate(() => history.go(-2));
    await lands('list q=a', '/list?q=a', 0);
    await p.evaluate(() => history.forward());
    await lands('list q=b', '/list?q=b', 1);
    await p.evaluate(() => history.forward());
    await lands('list q=a', '/list?q=a', 2);
    expect([errors, await refusals()]).toEqual([[], []]);
  } finally { await close(); }
}, 60_000);

// A browser's load of another page shows no open popover (menu-rows.js).
for (const engine of ['chromium', 'webkit']) test(`a move to another page closes an open auto popover and a menu, and a manual popover stays (${engine})`, async () => {
  const { p, errors, until, close } = await page('/list', engine);
  const open = id => p.evaluate(id => document.querySelector(`[data-testid=${id}]`).matches(':popover-open'), id);
  const closed = id => p.waitForFunction(id => !document.querySelector(`[data-testid=${id}]`).matches(':popover-open'), id, { timeout: 10_000 });
  // The popovers are looked at once a frame.
  const frames = () => p.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  try {
    await until('list q=', '/list');
    await p.click('[data-testid=open-drawer]');
    // Another query is the same page.
    await p.click('[data-testid=drawer-a]');
    await until('list q=a', '/list?q=a');
    await frames();
    expect(await open('drawer')).toBe(true);
    await p.click('[data-testid=drawer-about]');
    await until('about q=', '/about');
    await closed('drawer');
    await p.click('[data-testid=open-menu]');
    await p.click('[data-testid=menu-home]');
    await until('home q=', '/');
    await closed('menu');
    // The browser's Back to another page closes one too.
    await p.click('[data-testid=open-drawer]');
    await p.evaluate(() => history.back());
    await until('about q=', '/about');
    await closed('drawer');
    await p.click('[data-testid=open-kept]');
    await p.click('[data-testid=kept-list]');
    await until('list q=', '/list');
    await frames();
    expect([await open('kept'), errors]).toEqual([true, []]);
  } finally { await close(); }
}, 60_000);

// A page rendered ahead opens its drawer with no runtime, which the press in the drawer starts. That press is replayed
// before the router has written an entry, so the drawer's page is the one the browser was served.
for (const engine of ['chromium', 'webkit']) test(`a press replayed at activation that moves to another page closes the drawer it was in (${engine})`, async () => {
  await renderedPages(`routes nav
  home "/" render=build activate=interaction
  list "/list" render=build activate=interaction

component App
  action toList
    nav = push(nav, "/list")
  view
    column
      text top(nav).name testId="title"
      button popovertarget="drawer" testId="open-drawer"
        text "Drawer"
      column id="drawer" popover="auto" testId="drawer"
        button "List" press=toList testId="drawer-list"
`, async (_, __, dist) => {
    const pages = sitePages(dist), rendered = createServer((req, res) => serveBuildTree(dist, req, res, { pages }));
    await new Promise(ok => rendered.listen(0, '127.0.0.1', ok));
    const context = await (await suiteBrowser(engine)).newContext();
    try {
      const p = await context.newPage();
      await p.goto(`http://127.0.0.1:${rendered.address().port}/`);
      await p.click('[data-testid=open-drawer]');
      expect(await p.evaluate(() => [document.querySelector('[data-testid=drawer]').matches(':popover-open'), !!globalThis.exact?.ready])).toEqual([true, false]);
      await p.click('[data-testid=drawer-list]');
      await p.waitForFunction(() => location.pathname === '/list' && document.querySelector('[data-testid=title]')?.textContent === 'list', null, { timeout: 10_000 });
      await p.waitForFunction(() => !document.querySelector('[data-testid=drawer]').matches(':popover-open'), null, { timeout: 5_000 });
    } finally { await context.close(); rendered.closeAllConnections(); await new Promise(ok => rendered.close(ok)); }
  });
}, 120_000);

// The router's entry holds its canonical form of the path the browser was served, which escapes more than the browser
// does (`|`), so the drawer's page is compared in that form.
for (const engine of ['chromium', 'webkit']) test(`a drawer open before the runtime loads stays open at a path the router escapes (${engine})`, async () => {
  await renderedPages(`routes nav
  home "/" render=build activate=interaction
  bar "/a|b" render=build activate=interaction
  cafe "/café" render=build activate=interaction

component App
  state pressed = 0
  action press
    pressed = pressed + 1
  view
    column
      text \`\${top(nav).name} \${pressed}\` testId="title"
      button popovertarget="drawer" testId="open-drawer"
        text "Drawer"
      column id="drawer" popover="auto" testId="drawer"
        button "Press" press=press testId="drawer-press"
`, async (_, __, dist) => {
    const pages = sitePages(dist), rendered = createServer((req, res) => serveBuildTree(dist, req, res, { pages }));
    await new Promise(ok => rendered.listen(0, '127.0.0.1', ok));
    const context = await (await suiteBrowser(engine)).newContext();
    try {
      for (const [path, name] of [['/a|b', 'bar'], ['/café', 'cafe']]) {
        const p = await context.newPage();
        await p.goto(`http://127.0.0.1:${rendered.address().port}${path}`);
        await p.click('[data-testid=open-drawer]');
        expect(await p.evaluate(() => [document.querySelector('[data-testid=drawer]').matches(':popover-open'), !!globalThis.exact?.ready])).toEqual([true, false]);
        await p.click('[data-testid=drawer-press]');
        await p.waitForFunction(title => document.querySelector('[data-testid=title]')?.textContent === title, `${name} 1`, { timeout: 10_000 });
        // The popovers are looked at once a frame.
        await p.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
        expect([path, await p.evaluate(() => [location.pathname, document.querySelector('[data-testid=drawer]').matches(':popover-open')])]).toEqual([path, [encodeURI(path), true]]);
        await p.close();
      }
    } finally { await context.close(); rendered.closeAllConnections(); await new Promise(ok => rendered.close(ok)); }
  });
}, 120_000);

test('Back and Forward between visits of one route follow each entry', async () => {
  const { p, errors, until, refusals, close } = await page('/list');
  try {
    await until('list q=', '/list');
    await p.click('[data-testid=to-a]');
    await until('list q=a', '/list?q=a');
    await p.click('[data-testid=to-b]');
    await until('list q=b', '/list?q=b');
    await p.evaluate(() => history.back());
    await until('list q=a', '/list?q=a');
    await p.evaluate(() => history.back());
    await until('list q=', '/list');
    await p.evaluate(() => history.forward());
    await until('list q=a', '/list?q=a');
    expect([errors, await refusals()]).toEqual([[], []]);
  } finally { await close(); }
}, 60_000);

test('Back to a visit the app left by its own go returns to its address', async () => {
  // The launch's chain puts the list's visit and the root's beneath the item's, which alone has an entry.
  const { p, errors, until, refusals, close } = await page('/list/7');
  try {
    await until('item q=', '/list/7');
    // `go` returns to the list's visit, drops the item's and pushes the list's entry above the item's. The root's visit
    // is the one beneath the list's, so the item's entry holds no visit to go back to.
    await p.click('[data-testid=up]');
    await until('list q=', '/list');
    await p.evaluate(() => history.back());
    await until('item q=', '/list/7');
    // The same from the root's visit, which has none beneath it.
    await p.click('[data-testid=home]');
    await until('home q=', '/');
    await p.evaluate(() => history.back());
    await until('item q=', '/list/7');
    await p.evaluate(() => history.forward());
    await until('home q=', '/');
    expect([errors, await refusals()]).toEqual([[], []]);
  } finally { await close(); }
}, 60_000);

test('Back to a visit replaced in the action that pushed over it shows the visit as it is', async () => {
  const { p, errors, until, refusals, close } = await page('/list?q=a');
  try {
    await until('list q=a', '/list?q=a');
    // `replace` keeps the list's visit and changes its address; its entry follows, as `replaceState` before a
    // `pushState` leaves it.
    await p.click('[data-testid=renamed]');
    await until('item q=', '/list/7');
    await p.evaluate(() => history.back());
    await until('list q=updated', '/list?q=updated');
    expect([errors, await refusals()]).toEqual([[], []]);
  } finally { await close(); }
}, 60_000);

test('Back to an entry at the address shown, whose visit is gone, is followed', async () => {
  const { p, errors, until, refusals, close } = await page('/list/7');
  const entry = () => p.evaluate(() => history.state.exact);
  try {
    await until('item q=', '/list/7');
    // `go` drops the item's visit and `push` makes another at its address: two entries, one address.
    await p.click('[data-testid=again]');
    await p.waitForFunction(() => history.state?.exact === 1);
    await p.evaluate(() => history.back());
    await p.waitForFunction(() => history.state?.exact === 0);
    await p.evaluate(() => history.forward());
    await p.waitForFunction(() => history.state?.exact === 1);
    await until('item q=', '/list/7');
    expect([await entry(), errors, await refusals()]).toEqual([1, [], []]);
  } finally { await close(); }
}, 60_000);
