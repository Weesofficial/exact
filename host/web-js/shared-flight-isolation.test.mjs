// Web shared-element flights stay alive across later commits that pair nothing and route
// nothing (#2182): a keyed `for` or `if` keeping its node, removing an unrelated row, or
// swapping an arm whose `sharedElement` cannot pair leaves the running view transition alone,
// while a genuine nested handoff or Back interrupts it.
import { expect, beforeAll, afterAll } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { webCompiler } from './module.mjs';
import { engineTests } from '../../scripts/coverage.mjs';

const engineTest = await engineTests(['chromium']);

const SOURCE = `routes nav
  tab home "/"
  next "/next"

component App
  state data = 0
  state waiting = false
  state waitingLong = false
  state keepArm = 0
  state showExtra = true
  state loading = true
  state rows = ["a:1", "b:0"]
  state dynSide = "left"
  state pairA = false
  state pairB = false

  action go
    nav = push(nav, path("next"))
  action goThen
    nav = push(nav, path("next"))
    waiting = true
  action arrive
    waiting = false
    data = data + 1
  action goThenLong
    nav = push(nav, path("next"))
    waitingLong = true
  action arriveLong
    waitingLong = false
    data = data + 1
  action bumpKeepArm
    keepArm = keepArm + 1
  action dropExtraRow
    showExtra = false
  action finishLoading
    loading = false
  action swapNested
    rows = ["a:0", "b:1"]
  action swapDyn
    dynSide = (dynSide == "left" ? "right" : "left")
  action flipA
    pairA = not pairA
  action flipB
    pairB = not pairB
  action back
    nav = back(nav)

  task later when waiting
    after(30, arrive)
  task laterLong when waitingLong
    after(150, arriveLong)

  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" position="relative" width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=\`\${e.id}\` position="absolute" inset=0 background-color="white" padding=16 gap=12
          if e.id == top(nav).id
            if e.name == "home"
              text "Title" sharedElement="title" font-size=40 font-weight=700 -exact-layout-transition="400ms 0ms linear" testId="home-title"
              button press=go testId="go"
                text "push"
              button press=goThen testId="go-then"
                text "push, then data 30 ms later"
              button press=goThenLong testId="go-then-150"
                text "push, then data 150 ms later"
            else
              row justify-content="center"
                if keepArm >= 0
                  for w in (showExtra ? (data >= 0 ? ["Title", "Extra"] : ["Title", "Extra"]) : ["Title"]) key=w
                    if w == "Title"
                      text w sharedElement="title" font-size=14 -exact-layout-transition="400ms 0ms linear" testId="next-title"
                    else
                      text w testId="extra-row"
              if loading
                text "Skeleton" sharedElement="skeleton" -exact-layout-transition="400ms 0ms linear" testId="skeleton"
              else
                text "Loaded" sharedElement="loaded" -exact-layout-transition="400ms 0ms linear" testId="loaded"
              for r in rows key=r.slice(0, 1)
                row gap=8
                  text r
                  if r.endsWith(":1")
                    box sharedElement="badge" -exact-layout-transition="200ms 0ms linear" width=24 height=24 background-color="green" testId=\`badge-\${r.slice(0, 1)}\`
              row gap=12
                box sharedElement=(dynSide == "left" ? "dyn" : "") -exact-layout-transition="200ms 0ms linear" width=20 height=20 background-color="purple" testId="dyn-left"
                box sharedElement=(dynSide == "right" ? "dyn" : "") -exact-layout-transition="200ms 0ms linear" width=20 height=20 background-color="purple" testId="dyn-right"
              row gap=12
                if pairA
                  box sharedElement="pa" -exact-layout-transition="200ms 0ms linear" width=24 height=24 background-color="orange" testId="pa-on"
                else
                  box sharedElement="pa" -exact-layout-transition="200ms 0ms linear" width=16 height=16 background-color="orange" testId="pa-off"
                if pairB
                  box sharedElement="pb" -exact-layout-transition="200ms 0ms linear" width=24 height=24 background-color="teal" testId="pb-on"
                else
                  box sharedElement="pb" -exact-layout-transition="200ms 0ms linear" width=16 height=16 background-color="teal" testId="pb-off"
              button id="back" press=back testId="back"
                text "back"
              button press=bumpKeepArm testId="bump-arm"
                text "bump arm"
              button press=dropExtraRow testId="drop-extra"
                text "drop extra"
              button press=finishLoading testId="finish-loading"
                text "finish loading"
              button press=swapNested testId="swap-nested"
                text "swap nested"
              button press=swapDyn testId="swap-dyn"
                text "swap dyn"
              button press=flipA testId="flip-a"
                text "flip a"
              button press=flipB testId="flip-b"
                text "flip b"
              text \`data \${data} arm \${keepArm}\` testId="data"
`;

let dir, server;
beforeAll(async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const root = resolve(import.meta.dir, '../..');
  dir = mkdtempSync(resolve(root, 'target/shared-flight-isolation-test-'));
  writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Flight Isolation', app: { id: 'test.flight-isolation', name: 'Flight Isolation' }, host: { web: {} } }));
  writeFileSync(resolve(dir, 'app.contract'), SOURCE);
  const dist = resolve(dir, 'dist');
  const build = Bun.spawn([process.execPath, 'host/web-js/build.mjs', 'flight-isolation', '--out', dist, '--render', 'none'], {
    cwd: root, env: { ...process.env, EXACT_APP_DIR: dir }, stdout: 'pipe', stderr: 'pipe',
  });
  const [status, stdout, stderr] = await Promise.all([build.exited, new Response(build.stdout).text(), new Response(build.stderr).text()]);
  expect({ status, error: status ? stdout + stderr : '' }).toEqual({ status: 0, error: '' });
  server = Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(req) {
    const path = new URL(req.url).pathname, file = Bun.file(resolve(dist, path === '/' || !path.includes('.') ? 'index.html' : path.slice(1)));
    return await file.exists() ? new Response(file) : new Response('not found', { status: 404 });
  } });
}, 120_000);
afterAll(() => { server?.stop(true); if (dir) rmSync(dir, { recursive: true, force: true }); });

const HOOK = () => {
  const t0 = { at: 0 }, log = [];
  window.__vt = { log, t0 };
  const ms = () => Math.round(performance.now() - t0.at);
  const start = document.startViewTransition.bind(document);
  document.startViewTransition = cb => {
    const e = { n: log.length + 1, start: ms(), ready: null, finished: null, skipped: null, flies: [] };
    log.push(e);
    const t = start(cb), skip = t.skipTransition.bind(t);
    t.skipTransition = () => { e.skipped ??= ms(); return skip(); };
    t.ready.then(() => {
      e.ready = ms();
      e.flies = document.getAnimations()
        .filter(a => String(a.effect?.pseudoElement ?? '').startsWith('::view-transition-group'))
        .map(a => `${a.effect.pseudoElement} ${a.effect.getTiming().duration}ms`);
    }, () => { e.ready = 'refused'; });
    t.finished.then(() => { e.finished = ms(); }, () => { e.finished = ms(); });
    return t;
  };
};

async function openPage() {
  const browser = await suiteBrowser('chromium');
  const context = await browser.newContext({ viewport: { width: 400, height: 700 } });
  const p = await context.newPage(), errors = [];
  p.on('pageerror', e => errors.push(e.message));
  await p.addInitScript(HOOK);
  await p.goto(server.url.href);
  await p.waitForFunction(() => typeof globalThis.exact?.afterCommit === 'function');
  const resetLog = () => p.evaluate(() => { window.__vt.log.length = 0; window.__vt.t0.at = performance.now(); });
  const getLog = () => p.evaluate(() => window.__vt.log.slice());
  const waitDone = (count = 1) => p.waitForFunction(n => window.__vt.log.length >= n && window.__vt.log.every(e => e.finished != null), count);
  return { p, errors, resetLog, getLog, waitDone, close: () => context.close() };
}

for (const trigger of ['go', 'go-then', 'go-then-150']) {
  engineTest.chromium(`"${trigger}" flies the full 400ms sharedElement flight without being cut by later data commits`, async () => {
    const { p, errors, resetLog, getLog, waitDone, close } = await openPage();
    try {
      await resetLog();
      await p.click(`[data-testid="${trigger}"]`);
      if (trigger !== 'go') {
        await p.waitForFunction(() => document.querySelector('[data-testid="data"]')?.textContent?.includes('data 1'));
      }
      await waitDone(1);
      const log = await getLog();
      expect(log.length).toBe(1);
      expect(log[0].skipped).toBeNull();
      expect(typeof log[0].ready).toBe('number');
      expect(log[0].flies.some(f => f.includes('400ms'))).toBe(true);
      expect(log[0].finished - log[0].ready).toBeGreaterThanOrEqual(320);

      // Returning home flies cleanly too.
      await resetLog();
      await p.click('[data-testid="back"]');
      await waitDone(1);
      const backLog = await getLog();
      expect(backLog.length).toBe(1);
      expect(backLog[0].skipped).toBeNull();
      expect(backLog[0].flies.some(f => f.includes('400ms'))).toBe(true);
      expect(errors).toEqual([]);
    } finally {
      await close();
    }
  }, 60_000);
}

engineTest.chromium('unchanged if, unrelated row deletion, and disjoint sharedElement swap leave a running flight alive, while nested kept-row handoff and Back interrupt it', async () => {
  const { p, errors, resetLog, getLog, waitDone, close } = await openPage();
  try {
    // 1. Start flight to Next, then mid-flight fire three non-pairing commits:
    //    - bumpKeepArm (`if keepArm >= 0` stays on arm 0)
    //    - dropExtraRow (keyed `for` removes "Extra" while keeping "Title")
    //    - finishLoading (`if loading` removes `sharedElement="skeleton"`, mounts `sharedElement="loaded"`)
    await resetLog();
    await p.click('[data-testid="go"]');
    await p.waitForFunction(() => window.__vt.log.length === 1 && typeof window.__vt.log[0].ready === 'number');
    // Dispatch clicks via DOM `.click()` because the active view transition overlay intercepts pointer hit-tests.
    await p.evaluate(() => {
      document.querySelector('[data-testid="bump-arm"]').click();
      document.querySelector('[data-testid="drop-extra"]').click();
      document.querySelector('[data-testid="finish-loading"]').click();
    });
    await p.waitForFunction(() =>
      document.querySelector('[data-testid="data"]')?.textContent?.includes('arm 1')
      && !document.querySelector('[data-testid="extra-row"]')
      && !!document.querySelector('[data-testid="loaded"]'),
    );
    await waitDone(1);
    const nonPairing = await getLog();
    expect(nonPairing.length).toBe(1);
    expect(nonPairing[0].skipped).toBeNull();
    expect(nonPairing[0].flies.some(f => f.includes('400ms'))).toBe(true);

    // 2. Kept `for` row updates `r.active` -> nested `if r.active` hands `sharedElement="badge"` from row a to row b.
    await resetLog();
    await p.click('[data-testid="swap-nested"]');
    await waitDone(1);
    const nested = await getLog();
    expect(nested.length).toBe(1);
    expect(nested[0].skipped).toBeNull();
    expect(nested[0].flies.some(f => f.includes('200ms'))).toBe(true);
    expect(await p.locator('[data-testid="badge-b"]').count()).toBe(1);

    // 2b. Dynamic `sharedElement` prop handoff between kept elements (`["dyn", none]` -> `[none, "dyn"]`) flies.
    await resetLog();
    await p.click('[data-testid="swap-dyn"]');
    await waitDone(1);
    const dyn = await getLog();
    expect(dyn.length).toBe(1);
    expect(dyn[0].skipped).toBeNull();
    expect(dyn[0].flies.some(f => f.includes('200ms'))).toBe(true);

    // 2c. Two commits before one pending transition callback runs promote and fly BOTH pairs together.
    await resetLog();
    await p.evaluate(() => {
      document.querySelector('[data-testid="flip-a"]').click();
      document.querySelector('[data-testid="flip-b"]').click();
    });
    await p.waitForFunction(() => window.__vt.log.length === 2 && window.__vt.log.every(e => e.finished != null));
    const both = await getLog();
    expect(both[0].skipped).not.toBeNull();
    expect(both[1].skipped).toBeNull();
    expect(both[1].flies.filter(f => f.includes('200ms')).length).toBe(2);

    // 3. Genuine interruption: Back while pushing Next cuts the forward flight and flies Back.
    await p.click('[data-testid="back"]');
    await p.waitForFunction(() => document.querySelector('[data-testid="home-title"]'));
    await waitDone(1);
    await resetLog();
    await p.click('[data-testid="go"]');
    await p.waitForFunction(() => window.__vt.log.length === 1 && typeof window.__vt.log[0].ready === 'number');
    await p.evaluate(() => document.querySelector('[data-testid="back"]').click());
    await waitDone(2);
    const interrupted = await getLog();
    expect(interrupted.length).toBe(2);
    expect(interrupted[0].skipped).not.toBeNull();
    expect(interrupted[1].skipped).toBeNull();
    expect(interrupted[1].flies.some(f => f.includes('400ms'))).toBe(true);
    expect(errors).toEqual([]);
  } finally {
    await close();
  }
}, 60_000);
