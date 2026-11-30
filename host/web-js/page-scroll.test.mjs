// LLP 1048.003 D4 in a real browser at a phone's size: the scroller of a route the window shows alone is the page's
// (navigation/page-scroll.js, document.js `markDocument`), so the browser's own scroll bar runs at the window's edge.
// Its bar and a box between the bar and the scroller stay under the window's top as the page scrolls; a push hands the
// route beneath its place, which Back gives the page again; a sheet leaves the page where it was, pinned to the window
// itself; a scroll handler hears the page's scrolls. A route with a box below its scroller, or whose scroller says
// `document=false`, keeps its inner scroller.
import { test, expect } from 'bun:test';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { need } from '../../scripts/coverage.mjs';
import { chromium, suiteBrowser } from '../../scripts/agent-launch.mjs';
import { renderedPages } from './rendered-pages.mjs';

const chromeTest = need('chrome', chromium().unavailable);

const SOURCE = `routes nav
  home "/"
    detail "/detail"
    chat "/chat"
    log "/log"
    kept "/kept"
    sheet "/sheet"

component Pages
  state heard = 0
  action openDetail
    nav = push(nav, path("detail"))
  action openChat
    nav = push(nav, path("chat"))
  action openLog
    nav = push(nav, path("log"))
  action openKept
    nav = push(nav, path("kept"))
  action openSheet
    nav = push(nav, path("sheet"))
  action back
    nav = back(nav)
  action follow(url: string)
    nav = go(nav, url)
  action moved(left: number, top: number)
    heard = top
  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "sheet"
          column navigationKey=\`\${e.id}\` navigationPresentation="modal" testId="route-sheet"
            header
              text "Sheet" role="heading" aria-level=1
            text "A sheet" height=200
        else
          column navigationKey=\`\${e.id}\` position="absolute" inset=0 display="flex" flex-direction="column" testId=\`route-\${e.name}\`
            header
              text e.name role="heading" aria-level=1
              if e.name == "log"
                text \`heard \${heard}\` testId="heard"
            if e.name == "detail"
              row height=40 testId="filters"
                text "Filters"
            if e.name == "log"
              scroll flex=1 min-height=0 scroll=moved testId="scroll-log"
                column height=1500
            else if e.name == "kept"
              scroll document=false flex=1 min-height=0 testId="scroll-kept"
                column height=1500
            else
              scroll flex=1 min-height=0 testId=\`scroll-\${e.name}\`
                column height=700
                if e.name == "home"
                  button "Detail" press=openDetail testId="open-detail"
                  button "Chat" press=openChat testId="open-chat"
                  button "Log" press=openLog testId="open-log"
                  button "Kept" press=openKept testId="open-kept"
                  button "Sheet" press=openSheet testId="open-sheet"
                column height=900
            if e.name == "chat"
              row height=44 testId="composer"
                text "Composer"
`;

chromeTest('a route the window shows alone scrolls the page, and each route keeps its place', async () => {
  await renderedPages(SOURCE, async (_, __, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      return new Response(Bun.file(/\.\w+$/.test(path) && existsSync(file) ? file : resolve(dist, 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      const id = (testId) => `[data-testid="${testId}"]`;
      // The page's scroller, the page's offset and its height, and each route's own offset and position
      const state = () => page.evaluate(() => ({
        page: document.querySelector('[data-exact-page-scroller]')?.getAttribute('data-testid') ?? null,
        mode: document.documentElement.getAttribute('data-scrolldocument'),
        y: Math.round(scrollY),
        own: Object.fromEntries([...document.querySelectorAll('[data-testid^="scroll-"]')].map((e) => [e.getAttribute('data-testid'), Math.round(e.scrollTop)])),
        position: Object.fromEntries([...document.querySelectorAll('[data-testid^="route-"]')].map((e) => [e.getAttribute('data-testid'), getComputedStyle(e).position])),
      }));
      const top = (testId) => page.evaluate((s) => Math.round(document.querySelector(s).getBoundingClientRect().top), id(testId));
      const bottom = (testId) => page.evaluate((s) => Math.round(document.querySelector(s).getBoundingClientRect().bottom), id(testId));
      const settle = (path) => page.waitForFunction((path) => location.pathname === path && !!globalThis.exact?.ready, path, { timeout: 5000 });
      await page.goto(server.url.href);
      await settle('/');
      expect(await state()).toMatchObject({ page: 'scroll-home', mode: 'route' });
      // The page scrolls under the bar, which stays at the window's top
      await page.evaluate(() => scrollTo(0, 500));
      expect([await state(), await top('route-home')]).toMatchObject([{ y: 500 }, -500]);
      expect(await page.evaluate(() => Math.round(document.querySelector('[data-testid="route-home"] > header').getBoundingClientRect().top))).toBe(0);
      // A push: the detail's scroller is the page's from its top; home, pinned to the window, keeps its place itself
      await page.click(id('open-detail'));
      await settle('/detail');
      expect(await state()).toMatchObject({ page: 'scroll-detail', y: 0, own: { 'scroll-home': 500 }, position: { 'route-home': 'fixed', 'route-detail': 'relative' } });
      // The box between the bar and the scroller stays under the bar
      const under = await top('filters');
      await page.evaluate(() => scrollTo(0, 300));
      expect([await state(), await top('filters')]).toMatchObject([{ y: 300 }, under]);
      // Back gives the page home's place again
      await page.evaluate(() => history.back());
      await settle('/');
      await page.waitForFunction(() => scrollY === 500, null, { timeout: 5000 }).catch(() => {});
      expect(await state()).toMatchObject({ page: 'scroll-home', y: 500 });
      // A sheet leaves the page where it was, and shows on the window
      await page.click(id('open-sheet'));
      await settle('/sheet');
      // Once it has slid up
      await page.waitForFunction(() => document.getAnimations().every((a) => a.playState !== 'running'), null, { timeout: 5000 });
      expect([await state(), await top('route-sheet') >= 0, await bottom('route-sheet') <= 600]).toMatchObject([{ page: 'scroll-home', y: 500, position: { 'route-sheet': 'fixed' } }, true, true]);
      await page.evaluate(() => history.back());
      await settle('/');
      // A scroller whose app hears its scroll is the page's too, and hears the page's scrolls
      await page.click(id('open-log'));
      await settle('/log');
      expect(await state()).toMatchObject({ page: 'scroll-log', y: 0 });
      await page.evaluate(() => scrollTo(0, 400));
      await page.waitForFunction(() => document.querySelector('[data-testid="heard"]')?.textContent === 'heard 400', null, { timeout: 5000 }).catch(() => {});
      expect(await page.textContent(id('heard'))).toBe('heard 400');
      await page.evaluate(() => history.back());
      await settle('/');
      // A composer below the scroller, and a scroller marked `document=false`, keep the route's own scroller
      for (const name of ['chat', 'kept']) {
        await page.click(id(`open-${name}`));
        await settle(`/${name}`);
        expect([name, await state()]).toMatchObject([name, { page: null, mode: null, y: 0 }]);
        await page.evaluate(() => history.back());
        await settle('/');
      }
    } finally { await browser.close(); server.stop(true); }
  });
}, 240000);

const SPLIT = `routes nav
  home "/"
    alpha "/a"

component Split
  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=\`\${e.id}\` navigationSplit="split" position="absolute" inset=0 display="flex" flex-direction="column" testId=\`route-\${e.name}\`
          header
            text e.name role="heading" aria-level=1
          scroll flex=1 min-height=0 testId=\`scroll-\${e.name}\`
            if e.name == "home"
              list
                link href="/a" testId="row-alpha"
                  text "Alpha"
            column height=2000
`;

// A resize into a split and out of it: the detail's scroller hands the page's place to its column, the reader scrolls
// the column, and the page takes the column's place again, as each last scrolled (not where the browser moves the
// column's offset while it lays the column out at the new width before the projection).
chromeTest('a resize hands a route\'s place between the page and its split column', async () => {
  await renderedPages(SPLIT, async (_, __, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      return new Response(Bun.file(/\.\w+$/.test(path) && existsSync(file) ? file : resolve(dist, 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      const state = () => page.evaluate(() => ({
        page: document.querySelector('[data-exact-page-scroller]')?.getAttribute('data-testid') ?? null,
        y: Math.round(scrollY),
        own: Math.round(document.querySelector('[data-testid="scroll-alpha"]').scrollTop),
        split: document.querySelector('[data-testid="route-alpha"]').getAttribute('data-exact-split'),
      }));
      await page.goto(new URL('/a', server.url).href);
      await page.waitForFunction(() => !!globalThis.exact?.ready && !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
      await page.evaluate(() => scrollTo(0, 700));
      expect(await state()).toMatchObject({ page: 'scroll-alpha', y: 700 });
      await page.setViewportSize({ width: 1100, height: 600 });
      await page.waitForFunction(() => document.querySelector('[data-testid="route-alpha"]').getAttribute('data-exact-split') === 'detail', null, { timeout: 5000 });
      expect(await state()).toMatchObject({ page: null, y: 0, own: 700 });
      await page.evaluate(() => { document.querySelector('[data-testid="scroll-alpha"]').scrollTop = 300; });
      await page.waitForFunction(() => document.querySelector('[data-testid="scroll-alpha"]').scrollTop === 300);
      // Once the column's scroll has been heard
      await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      await page.setViewportSize({ width: 390, height: 600 });
      await page.waitForFunction(() => !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
      expect(await state()).toMatchObject({ page: 'scroll-alpha', y: 300, split: null });
    } finally { await browser.close(); server.stop(true); }
  });
}, 240000);
