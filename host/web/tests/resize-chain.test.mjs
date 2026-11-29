// The web's wasm target keeps the runner's chain rule (LLP 1123 D6, D17): it marks no act, so each layout's
// corrections form their own chain and the page's geometry facts follow every resize of the window, however many come.
// A plan runs here as resize-boot.test.mjs runs one: on a wasm Caltrain dist, by `exact.reload`, outside the agent's
// mode.
import { expect } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { extname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { assertWebDistApp } from '../../../scripts/agent.mjs';
import { chromium, refuseStale, suiteBrowser, webChanges } from '../../../scripts/agent-launch.mjs';
import { resolveApp } from '../../../scripts/app.mjs';
import { jsTargetBuild } from '../serve.mjs';
import { need } from '../../../scripts/coverage.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../..', import.meta.url)));
const wasmDist = resolve(process.env.EXACT_WEB_DIST ?? resolve(ROOT, 'host/web/dist'));
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm' };
const BUILD = 'EXACT_WEB_LINK=all bun host/web/build.mjs caltrain-web --wasm';

async function prerequisite() {
  const { unavailable } = chromium();
  if (unavailable) return ['chrome', unavailable];
  try {
    const app = resolveApp('caltrain');
    await assertWebDistApp(wasmDist, app);
    if (jsTargetBuild(wasmDist)) return ['fixture', `${wasmDist} is a JS-target build; this test reads the wasm target (${BUILD})`];
    // Without every capability linked the module imports no geometry, and the fact never answers.
    let receipt;
    try { receipt = JSON.parse(readFileSync(resolve(wasmDist, 'bake.json'), 'utf8')); } catch { return ['fixture', `${wasmDist} has no readable bake receipt`]; }
    if (receipt.binary?.configuration?.flags?.EXACT_WEB_LINK !== 'all') return ['fixture', `${wasmDist} was not built with EXACT_WEB_LINK=all`];
    refuseStale('web', resolve(wasmDist, '.exact-build.json'), webChanges(wasmDist, app).all, BUILD);
  } catch (error) { return ['fixture', error.message]; }
  return null;
}
const missing = await prerequisite();
const check = need(...(missing ?? ['chrome', null]));

// `last` shows the width `exactGeometry` reads for `hero`, a block as wide as the window
const APP = [
  'shape Rect',
  '  x: number',
  '  y: number',
  '  width: number',
  '  height: number',
  'shape G',
  '  frame: option<Rect>',
  'component App',
  '  resource g = exactGeometry("hero") as shape G',
  '  derive last = match g.frame { case some(f) => f.width, case none => 0 }',
  '  view',
  '    column',
  '      column id="hero" width="100%" height=10',
  '      text `${last}` testId="last"',
  '',
].join('\n');

function serve(plan) {
  return Bun.serve({ port: 0, hostname: '127.0.0.1', async fetch(req) {
    let path = new URL(req.url).pathname;
    if (path === '/__plan') return new Response(Bun.file(plan));
    if (path.endsWith('/')) path += 'index.html';
    const file = Bun.file(resolve(wasmDist, '.' + path));
    if (!(await file.exists())) return new Response('', { status: 404 });
    return new Response(file, { headers: { 'content-type': TYPES[extname(path)] ?? 'application/octet-stream', 'cache-control': 'no-store' } });
  } });
}

check('the wasm host follows every resize of the window: each leaves the fact equal to the box', async () => {
  const tmp = mkdtempSync(resolve(tmpdir(), 'exact-wasm-resize-chain-')), plan = resolve(tmp, 'app.plan');
  let browser, server;
  try {
    writeFileSync(resolve(tmp, 'app.contract'), APP);
    const c = spawnSync('cargo', ['run', '-q', '-p', 'contract', '--', 'build', resolve(tmp, 'app.contract'), '-o', plan], { cwd: ROOT, encoding: 'utf8' });
    expect(c.status, c.stderr).toBe(0);
    browser = await suiteBrowser();
    server = serve(plan);
    const page = await browser.newPage({ viewport: { width: 900, height: 700 } });
    await page.goto(server.url.href);
    await page.waitForFunction(() => document.getElementById('exact-root')?.dataset.bootMs != null, null, { timeout: 30000 });
    await page.evaluate(async () => {
      await globalThis.exact.ready;
      const bytes = await fetch('/__plan').then((r) => r.arrayBuffer());
      await globalThis.exact.reload(new Uint8Array(bytes), true);
    });
    // What the fact shows and how wide the box is, once both hold over a few frames
    const settled = () => page.evaluate(async () => {
      const read = () => [document.querySelector('[data-testid="last"]')?.textContent, document.getElementById('hero')?.getBoundingClientRect().width];
      const frames = (n) => new Promise((done) => { const step = () => (n-- ? requestAnimationFrame(step) : done()); step(); });
      for (let seen = JSON.stringify(read()); ; seen = JSON.stringify(read())) {
        await frames(6);
        if (JSON.stringify(read()) === seen) return read().map(Number);
      }
    });
    // Twelve resizes, more than one budget's eight corrections, each a new chain
    for (let width = 890; width >= 780; width -= 10) {
      await page.setViewportSize({ width, height: 700 });
      const [fact, box] = await settled();
      expect(fact, `at ${width}`).toBe(box);
    }
    await page.close();
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(tmp, { recursive: true, force: true });
  }
}, 120000);
