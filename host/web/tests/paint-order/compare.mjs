// Run by exact-web-js's Rust test: real emitted plans and Rust DocTree pages,
// the JS renderer before adoption, a fresh client, and both adopted pages.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync, mkdirSync, readdirSync, copyFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { rolldown } from 'rolldown';
import { chromium as playwright } from 'playwright-core';
import { chromium } from '../../../../scripts/agent-launch.mjs';
import { renderer } from '../../../web-js/render.mjs';
import { localImports, stageHostGlue } from '../../../web-js/glue.mjs';
import { hostFixtureFile } from '../glue-fixture.mjs';
import { buildMotion } from '../../../web-js/module.mjs';
import { decodePng } from '../../../../scripts/png.mjs';

const work = process.argv[2], root = resolve(import.meta.dir, '../../../..');
const { executable, unavailable } = chromium();
if (unavailable) throw new Error(unavailable);
const names = JSON.parse(readFileSync(resolve(work, 'cases.json')));
const pages = new Map();
let motion;
const readIsolation = () => Object.fromEntries([...document.querySelectorAll('[data-testid]')].map(e => [e.dataset.testid, getComputedStyle(e).isolation]));
const withoutScripts = html => html.replace(/<script\b[^>]*>[\s\S]*?<\/script>/g, '');
const server = Bun.serve({ port: 0, hostname: '127.0.0.1', async fetch(req) {
  const path = new URL(req.url).pathname;
  if (path === '/favicon.ico') return new Response(null, { status: 204 });
  if (path.endsWith('/motion.wasm')) return new Response(Bun.file(await (motion ??= buildMotion())));
  if (pages.has(path)) return new Response(pages.get(path), { headers: { 'content-type': 'text/html' } });
  return new Response(Bun.file(resolve(work, '.' + path)));
} });
const browser = await playwright.launch({ executablePath: executable, headless: true, args: ['--no-sandbox'] });
const failures = [];
try {
  for (let i = 0; i < names.length; i++) {
    try {
      const dir = resolve(work, String(i)), gen = resolve(dir, '.gen');
      mkdirSync(gen, { recursive: true });
      // The same runtime files the app build copies, with JS target modules
      // taking precedence over the host's glue.
      for (const folder of ['host/web', 'host/web-js']) for (const file of readdirSync(resolve(root, folder)).filter(f => f.endsWith('.js'))) writeFileSync(resolve(gen, file), localImports(hostFixtureFile(resolve(root, folder, file), 'utf8')));
      stageHostGlue(root, gen);
      for (const f of ['app.js', 'names.js', 'paint.js']) copyFileSync(resolve(dir, f), resolve(gen, f));
      writeFileSync(resolve(gen, 'entry.js'), `import './page-checkpoint.js'; import app from './app.js'; import { journal } from './rt.js'; app(); globalThis.journal=journal; globalThis.ready=true;`);
      writeFileSync(resolve(gen, 'server-entry.js'), `import app from './app.js'; globalThis.__start=async()=>{app();return {activate:'eager',policy:'build'}};globalThis.__render=async()=>({hero:document.heroPreload(),root:document.rootHTML(),time:0,answers:'[]',pending:[],open:[],readers:[],instances:[]});`);
      for (const [entry, file] of [['entry.js', 'app.js'], ['server-entry.js', '.gen/server.js']]) {
        const bundle = await rolldown({ input: resolve(gen, entry), tsconfig: false, logLevel: 'silent', external: ['./draw.js'] });
        await bundle.write({ file: resolve(dir, file), format: 'iife', codeSplitting: false });
        await bundle.close();
      }
      const css = readFileSync(resolve(dir, 'app.css'), 'utf8');
      const shell = `<!doctype html><html><head><title>Paint</title><meta name="viewport" content="width=device-width">\n<style>${css}</style></head><body><div id="exact-root"></div><script type="module" data-entry src="./app.js"></script></body></html>`;
      writeFileSync(resolve(dir, 'shell.html'), shell);
      // rendered at the path it is served from, where its runtime adopts it (LLP 1048.000 D6)
      const rendered = (await renderer(dir)(`/${i}/index.html`)).html;
      const rust = readFileSync(resolve(dir, 'rust.html'), 'utf8');
      const page = await browser.newPage();
      const steps = JSON.parse(readFileSync(resolve(dir, 'steps.json')));
      const probesPath = resolve(dir, 'probes.json');
      const probes = existsSync(probesPath) ? JSON.parse(readFileSync(probesPath)) : null;
      const checkProbes = async index => {
        if (!probes) return;
        const points = await page.evaluate(probes => probes.map(([scene]) => {
          const r = document.querySelector(`[data-testid="${scene}"]`).getBoundingClientRect();
          const x = r.x + 50, y = r.y + 50;
          return { x, y, hit: document.elementFromPoint(x, y)?.closest('[data-testid]')?.dataset.testid };
        }), probes[index]);
        const png = decodePng(await page.screenshot());
        for (let i = 0; i < points.length; i++) {
          const { x, y, hit } = points[i], [scene, expectedHit, rgb] = probes[index][i];
          assert.equal(hit, expectedHit, `${scene} hit at step ${index}`);
          const offset = (Math.floor(y) * png.width + Math.floor(x)) * 4;
          assert.deepEqual([...png.data.slice(offset, offset + 3)], rgb, `${scene} paint at step ${index}`);
        }
      };
      const driveSteps = async (waiting = false) => {
        for (const [index, step] of steps.entries()) {
          await page.evaluate(id => document.querySelector(`[data-testid="${id}"]`).click(), step.action);
          if (waiting) assert.ok(await page.evaluate(() => document.querySelector('[data-testid="row-200"]').$paintWaiting), 'binding changes leave keyed rows waiting');
          assert.deepEqual(await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-testid]')].map(e => {
            const r = e.$paint, o = r.own;
            return [e.dataset.testid, { positioned: o.positioned, stacks: o.stacks, z: o.z, policy: o.policy, isolated: r.isolated,
              rank: o.z !== null && o.z !== 0 ? 2 * o.z : o.outside ? 0 : o.positioned || o.stacks || r.isolated ? 1 : 0 }];
          }))), step.paint, `kernel paint after ${step.action}${waiting ? ' while waiting' : ''}`);
          assert.deepEqual(await page.evaluate(readIsolation), step.isolation, `after ${step.action}`);
          assert.deepEqual(await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-testid]')].map(e => [e.dataset.testid, getComputedStyle(e).zIndex]))), step.zIndex, 'authored z-index remains exact and clamped');
          assert.deepEqual(await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-testid]')].map(e => [e.dataset.testid, getComputedStyle(e).backdropFilter]))), step.backdrop, 'ordered backdrop values update and refused values clear');
          await checkProbes(index + 1);
        }
      };
      const sliced = names[i].startsWith('sliced keyed');
      if (sliced) await page.addInitScript(() => {
        // Deterministic budgets, with adoption tasks driven one at a time.
        let now = 0;
        performance.now = () => ++now;
        globalThis.adoptionSlices = [];
        globalThis.scheduler = { postTask: f => { adoptionSlices.push(f); return Promise.resolve(); } };
      });
      const check = async (html, mode = 'static') => {
        pages.set(`/${i}/index.html`, html);
        await page.goto(`${server.url}${i}/index.html`);
        if (mode !== 'static') await page.waitForFunction(() => globalThis.ready);
        if (mode === 'adopt') assert.ok((await page.evaluate(() => journal)).some(s => s.includes('adopted the document')), 'server document adopts without rebuilding');
        const result = await page.evaluate(readIsolation);
        await checkProbes(0);
        if (mode === 'adopt' && sliced) {
          assert.deepEqual(result, expected, 'waiting rows retain server isolation');
          assert.ok(await page.evaluate(() => adoptionSlices.length > 0), 'the list exceeded the initial budget');
          await driveSteps(true);
          assert.ok(await page.evaluate(() => {
            const row = document.querySelector('[data-testid="row-200"]');
            const waiting = row.$paintWaiting;
            row.dispatchEvent(new Event('pointerdown', { bubbles: true }));
            return waiting && !row.$paintWaiting;
          }), 'input adopts a waiting row');
          assert.deepEqual(await page.evaluate(readIsolation), expected, 'event-triggered adoption flushes paint');
          for (let slice = 0; await page.evaluate(() => adoptionSlices.length); slice++) {
            assert.ok(slice < 200, 'adoption completes');
            await page.evaluate(() => adoptionSlices.shift()());
            assert.deepEqual(await page.evaluate(readIsolation), expected, `paint after adoption slice ${slice}`);
          }
        }
        return result;
      };
      const expected = await check(withoutScripts(shell).replace('<div id="exact-root"></div>', `<div id="exact-root">${rust}</div>`));
      assert.deepEqual(await check(withoutScripts(rendered)), expected, 'JS server before adoption');
      assert.deepEqual(await check(shell, 'client'), expected, 'fresh JS client');
      await driveSteps();
      // Keep the server checkpoint, but load the fixture entry directly so
      // adoption is deterministic and independent of capture scheduling.
      const adopted = rendered.replace(/<script>[^]*?<\/script>/, '') + '<script src="./app.js"></script>';
      assert.deepEqual(await check(adopted, 'adopt'), expected, 'adopted JS document');
      if (probes) await driveSteps();
      const fromRust = adopted.replace(/<div id="exact-root">[^]*?<\/div>(?=<script type="application\/vnd.exact.checkpoint")/, `<div id="exact-root">${rust}</div>`);
      assert.notEqual(fromRust, adopted, 'Rust document substituted');
      assert.deepEqual(await check(fromRust, 'adopt'), expected, 'adopted Rust document');
      if (probes) await driveSteps();
      const stale = fromRust.replace(/<div([^>]*data-testid[^>]*)>/g, (tag, attrs) => attrs.includes('style="') ? tag.replace(/style="([^"]*)"/, (_, css) => `style="${css}isolation:isolate;"`) : `<div${attrs} style="isolation:isolate">`);
      assert.deepEqual(await check(stale, 'adopt'), expected, 'adoption drops stale isolation even without candidacy');
      await page.close();
    } catch (e) { failures.push(`${names[i]}: ${e.stack}`); }
  }
} finally { await browser.close(); server.stop(true); }
assert.deepEqual(failures, []);
console.log(`${names.length} cases agree: Rust document, JS server, JS client and both adoptions`);
