// @ref LLP 1123 D6, D17 on the JS target, in Chromium: a geometry fact follows a scroll that moves its box, a smooth
// one with no input included, and an animation of a box with a resize handler; and a box whose resize handler answers
// its own growth, or a pair whose handler and fact feed each other, stops at the bound of eight corrections rather than
// growing every frame.
import { expect } from 'bun:test';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { chromium, suiteBrowser } from '../../scripts/agent-launch.mjs';
import { need } from '../../scripts/coverage.mjs';
import { webCompiler } from './module.mjs';

const { unavailable } = chromium();
const check = need('chrome', unavailable);

// `y` shows where `exactGeometry` puts `row` in the window, inside a scroller nothing handles the scroll of; `grower`
// is one wider than its fact last read, and its `resize` handler counts the reports; `ext`'s width is read and its
// reports counted; `a` is as wide as `b`'s fact reads, and its handler makes `b` one wider than `a`. The two loops
// mount at the press of `loop`
const APP = `shape Rect
  x: number
  y: number
  width: number
  height: number
shape G
  frame: option<Rect>
component Follow
  state reports = 0
  state n = 50
  state looping = false
  action loop
    looping = true
  action seen(w: number, h: number)
    reports = reports + 1
  action sized(w: number, h: number)
    n = w + 1
  resource row = exactGeometry("row", "window") as shape G
  resource grown = exactGeometry("grower", "window") as shape G
  resource outside = exactGeometry("ext", "window") as shape G
  resource fed = exactGeometry("b", "window") as shape G
  derive y = match row.frame { case some(f) => f.y, case none => -1 }
  derive w = match grown.frame { case some(f) => f.width, case none => 0 }
  derive e = match outside.frame { case some(f) => f.width, case none => 0 }
  derive bw = match fed.frame { case some(f) => f.width, case none => 0 }
  view
    column
      text \`\${y}\` testId="y"
      text \`\${w}\` testId="w"
      text \`\${e}\` testId="e"
      text \`\${bw}\` testId="bw"
      scroll testId="list" width=300 height=200
        box height=100
        box id="row" height=40
        box height=1000
      box id="ext" width=100 height=10 resize=seen
      button "Loop" press=loop testId="loop"
      if looping
        box id="grower" width=(w + 1) height=10 resize=seen
        box id="a" width=bw height=10 resize=sized
        box id="b" width=n height=10
`;

check('a fact follows a scroll that moves its box, and a self-sizing resize handler stops at the bound', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const root = resolve(import.meta.dir, '../..');
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(root, 'target/geometry-follow-test-'));
  let browser, server;
  try {
    writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Geometry Follow Test', app: { id: 'test.geometry-follow', name: 'Geometry Follow Test' }, host: { web: {} } }));
    writeFileSync(resolve(dir, 'app.contract'), APP);
    const dist = resolve(dir, 'dist');
    const build = Bun.spawn([process.execPath, 'host/web-js/build.mjs', 'geometry-follow-test', '--out', dist, '--render', 'none'], {
      cwd: root, env: { ...process.env, EXACT_APP_DIR: dir }, stdout: 'pipe', stderr: 'pipe',
    });
    const [status, stdout, stderr] = await Promise.all([build.exited, new Response(build.stdout).text(), new Response(build.stderr).text()]);
    expect({ status, error: status ? stdout + stderr : '' }).toEqual({ status: 0, error: '' });
    server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname;
      if (path.startsWith('/shared/')) return new Response(Bun.file(resolve(root, 'host/web', path.slice('/shared/'.length))));
      const file = resolve(dist, path === '/' ? 'index.html' : path.slice(1));
      return existsSync(file) ? new Response(Bun.file(file)) : new Response('Not found', { status: 404 });
    } });
    browser = await suiteBrowser();
    const page = await browser.newPage({ viewport: { width: 800, height: 800 } });
    await page.goto(server.url.href);
    const text = (id) => page.evaluate((id) => document.querySelector(`[data-testid="${id}"]`)?.textContent, id);
    const box = (id) => page.evaluate((id) => { const r = document.getElementById(id)?.getBoundingClientRect(); return r && [r.y, r.width]; }, id);
    const frames = (n) => page.evaluate((n) => new Promise((done) => { const step = () => (n-- ? requestAnimationFrame(step) : done()); step(); }), n);
    await page.waitForFunction(() => document.querySelector('[data-testid="y"]')?.textContent !== '-1', null, { timeout: 30000 });
    // A wheel over the scroller moves the row; the fact follows it, once a frame after the scroll
    const list = await page.locator('[data-testid="list"]').boundingBox();
    await page.mouse.move(list.x + 10, list.y + 10);
    for (let step = 0; step < 6; step++) {
      await page.mouse.wheel(0, 40);
      await page.waitForFunction(() => {
        const r = document.getElementById('row').getBoundingClientRect();
        return document.querySelector('[data-testid="y"]').textContent === String(r.y);
      }, null, { timeout: 5000 });
    }
    const [y] = await box('row');
    expect(Number(await text('y'))).toBe(y);
    // A smooth scroll a script starts, with no input, many frames long: the fact ends where the box does
    await page.evaluate(() => document.querySelector('[data-testid="list"]').scrollTo({ top: 900, behavior: 'smooth' }));
    await page.waitForTimeout(1500);
    expect(Number(await text('y'))).toBe((await box('row'))[0]);
    // An animation of a box with a resize handler, many reports long: the fact ends at the box's width
    await page.evaluate(() => {
      const e = document.getElementById('ext');
      e.style.transition = 'width 600ms linear';
      e.getBoundingClientRect();
      e.style.width = '200px';
    });
    await page.waitForTimeout(1500);
    expect(Number(await text('e'))).toBe((await box('ext'))[1]);
    // Both loops, once mounted, settle at the bound: over half a second with no input their widths move no more
    await page.click('[data-testid="loop"]');
    await frames(10);
    const settled = [Number(await text('w')), Number(await text('bw'))];
    await page.waitForTimeout(500);
    expect([Number(await text('w')), Number(await text('bw'))]).toEqual(settled);
    await page.close();
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
}, 120_000);
