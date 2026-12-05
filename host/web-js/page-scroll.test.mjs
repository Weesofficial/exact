// LLP 1048.003 D4 in a real browser at a phone's size: the scroller of a route the window shows alone is the page's
// (navigation/page-scroll.js, document-scroll.js `markDocument`), so the browser's own scroll bar runs at the window's edge.
// Its bar and a box between the bar and the scroller stay under the window's top as the page scrolls, fixed to the
// window (page-scroll.js `hold`), and the content starts below them, or under a clear bar, at the route's top; a push
// hands the route beneath its place, which Back gives the page again; a sheet leaves the page where it was, pinned to
// the window itself; a scroll handler hears the page's scrolls. A route with a box below its scroller, one whose
// scroller says `document=false`, and one with a box between a clear bar and its scroller keep their inner scroller.
import { test, expect } from 'bun:test';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { engineTests, need } from '../../scripts/coverage.mjs';
import { chromium, suiteBrowser } from '../../scripts/agent-launch.mjs';
import { renderedPages } from './rendered-pages.mjs';

const chromeTest = need('chrome', chromium().unavailable);
const engineTest = await engineTests();

const SOURCE = `routes nav
  home "/"
    detail "/detail"
    chat "/chat"
    log "/log"
    kept "/kept"
    sheet "/sheet"
    clear "/clear"
    gap "/gap"
    strip "/strip"

component Pages
  state heard = 0
  state opaque = false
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
  action openClear
    nav = push(nav, path("clear"))
  action openGap
    nav = push(nav, path("gap"))
  action openStrip
    nav = push(nav, path("strip"))
  action toggleBar
    opaque = not opaque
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
          column navigationKey=\`\${e.id}\` navigationBar=((e.name == "clear" or e.name == "strip") and not opaque or e.name == "gap" ? "transparent" : "auto") position="absolute" inset=0 display="flex" flex-direction="column" testId=\`route-\${e.name}\`
            header backgroundMaterial=(e.name == "detail" ? "thin" : "none") margin-bottom=(e.name == "gap" ? 16 : none)
              text e.name role="heading" aria-level=1
              if e.name == "log"
                text \`heard \${heard}\` testId="heard"
            if e.name == "detail" or e.name == "strip"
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
                  button "Clear" press=openClear testId="open-clear"
                  button "Gap" press=openGap testId="open-gap"
                  button "Strip" press=openStrip testId="open-strip"
                if e.name == "clear" or e.name == "strip"
                  button "Bar" press=toggleBar testId="toggle-bar"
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
        root: getComputedStyle(document.getElementById('exact-root')).display,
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
      // A push: the detail's scroller is the page's from its top, under its frosted bar; home, pinned to the window,
      // keeps its place itself
      await page.click(id('open-detail'));
      await settle('/detail');
      expect(await state()).toMatchObject({ page: 'scroll-detail', y: 0, own: { 'scroll-home': 500 }, position: { 'route-home': 'fixed', 'route-detail': 'relative' } });
      // The box between the bar and the scroller stays under the bar, fixed to the window, and the content starts below it
      const under = await top('filters');
      expect([await top('scroll-detail'), await page.evaluate(() => getComputedStyle(document.querySelector('[data-testid="filters"]')).position)]).toEqual([await bottom('filters'), 'fixed']);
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
      // A clear bar lies over the page's top: the content starts at the route's top, under the bar, whose ground
      // comes as the page scrolls under it
      const bar = (name) => `[data-testid="route-${name}"] > header`;
      const clear = (name, mark) => page.waitForFunction(([bar, mark]) => document.querySelector(bar).getAttribute('data-exact-clear') === mark, [bar(name), mark], { timeout: 5000 });
      const barBottom = (name) => page.evaluate((bar) => Math.round(document.querySelector(bar).getBoundingClientRect().bottom), bar(name));
      const ground = () => page.evaluate((bar) => { const style = getComputedStyle(document.querySelector(bar)); return [style.position, style.backgroundColor]; }, bar('clear'));
      await page.click(id('open-clear'));
      await settle('/clear');
      await clear('clear', '');
      expect([await state(), await top('scroll-clear'), await ground()]).toMatchObject([{ page: 'scroll-clear', y: 0 }, 0, ['fixed', 'rgba(0, 0, 0, 0)']]);
      await page.evaluate(() => scrollTo(0, 300));
      await clear('clear', 'scrolled');
      expect([await top('scroll-clear'), (await ground())[1]]).toEqual([-300, await page.evaluate(() => getComputedStyle(document.querySelector('[data-testid="route-home"] > header')).backgroundColor)]);
      // The route makes its bar opaque while it scrolls the page, and the content starts below the bar; clear again,
      // under it
      await page.evaluate(() => scrollTo(0, 0));
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('clear', null);
      expect([await state(), await top('scroll-clear')]).toMatchObject([{ page: 'scroll-clear', y: 0 }, await barBottom('clear')]);
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('clear', '');
      expect(await top('scroll-clear')).toBe(0);
      await page.evaluate(() => history.back());
      await settle('/');
      // A clear bar whose author gives it a bottom margin keeps what follows below it, as its inner scroller would be
      await page.click(id('open-gap'));
      await settle('/gap');
      await clear('gap', '');
      expect([await state(), await top('scroll-gap')]).toMatchObject([{ page: 'scroll-gap', y: 0 }, await barBottom('gap') + 16]);
      await page.evaluate(() => history.back());
      await settle('/');
      // A box between a clear bar and the scroller, which held would lie over the bar, keeps the route's own scroller,
      // through the bar turning opaque, when the route scrolls the page with the box held under the bar, and clear again
      await page.click(id('open-strip'));
      await settle('/strip');
      await clear('strip', '');
      const inner = await state();
      expect(inner).toMatchObject({ page: null, mode: null });
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('strip', null);
      // The root keeps its `display` as the page turns to the route's scroller: a change of it builds every box again
      expect([await state(), await top('filters'), await top('scroll-strip')]).toMatchObject([{ page: 'scroll-strip', mode: 'route', root: inner.root }, await barBottom('strip'), await bottom('filters')]);
      await page.evaluate((button) => document.querySelector(button).click(), id('toggle-bar'));
      await clear('strip', '');
      expect(await state()).toMatchObject({ page: null, mode: null });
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

// A split's detail scrolls the page beside its list, which stays where it is as the page scrolls; a resize into the split
// and out of it keeps the page's place, since the same scroller is the page's in both: its content stays where it was in
// the window as the bar's height changes. The bar is fixed to the window (page-scroll.js `hold`), and in the split it
// reaches under the list to the window's start, so Safari colors its toolbar from it, while its title stays in the
// detail and the list takes a tap at its own top.
chromeTest('a split\'s detail scrolls the page beside its list, through a resize', async () => {
  await splitPage(async (page, server) => {
    const state = () => page.evaluate(() => {
      const box = (id, inside = '') => { const b = document.querySelector(`[data-testid="${id}"]${inside}`).getBoundingClientRect(); return [b.left, b.top, b.width, b.height].map(Math.round); };
      return {
        page: document.querySelector('[data-exact-page-scroller]')?.getAttribute('data-testid') ?? null,
        y: Math.round(scrollY),
        split: document.querySelector('[data-testid="route-alpha"]').getAttribute('data-exact-split'),
        list: box('route-home'),
        detailLeft: box('route-alpha')[0],
        bar: box('route-alpha', ' > header[data-exact-page-held]'),
        title: box('route-alpha', ' > header [role="heading"]')[0],
        listTop: document.elementFromPoint(100, 10)?.closest('[data-testid^="route-"]')?.getAttribute('data-testid'),
        content: box('scroll-alpha')[1],
        wide: document.documentElement.scrollWidth > document.documentElement.clientWidth,
      };
    });
    await page.goto(new URL('/a', server.url).href);
    await page.waitForFunction(() => !!globalThis.exact?.ready && !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
    const { content } = await state();
    await page.evaluate(() => scrollTo(0, 700));
    const phone = await state();
    expect(phone).toMatchObject({ page: 'scroll-alpha', y: 700, split: null, bar: [0, 0, 390, expect.any(Number)], content: content - 700 });
    await page.setViewportSize({ width: 1100, height: 600 });
    await page.waitForFunction(() => document.querySelector('[data-testid="route-alpha"]').getAttribute('data-exact-split') === 'detail', null, { timeout: 5000 });
    const split = await state();
    expect(split).toMatchObject({ page: 'scroll-alpha', split: 'detail', list: [0, 0, 320, 600], detailLeft: 320, bar: [0, 0, 1100, expect.any(Number)], title: 320 + phone.title, listTop: 'route-home', content: phone.content, wide: false });
    await page.evaluate(() => scrollTo(0, 300));
    expect(await state()).toMatchObject({ page: 'scroll-alpha', y: 300, list: [0, 0, 320, 600], detailLeft: 320, bar: [0, 0, 1100, split.bar[3]], listTop: 'route-home', content: phone.content + split.y - 300 });
    // A wheel over the list scrolls it to its end, and one more there goes no further: the detail keeps its place
    await page.mouse.move(160, 300);
    await page.mouse.wheel(0, 5000);
    await page.waitForFunction(() => { const list = document.querySelector('[data-testid="scroll-home"]'); return list.scrollTop + list.clientHeight >= list.scrollHeight - 1; }, null, { timeout: 5000 });
    await page.mouse.wheel(0, 400);
    await page.waitForTimeout(500);
    expect(await state()).toMatchObject({ y: 300 });
    await page.setViewportSize({ width: 390, height: 600 });
    await page.waitForFunction(() => !document.querySelector('[data-testid="route-alpha"]').hasAttribute('data-exact-split'), null, { timeout: 5000 });
    expect(await state()).toMatchObject({ page: 'scroll-alpha', split: null, detailLeft: 0, bar: phone.bar, content: phone.content + split.y - 300, wide: false });
  });
}, 240000);

// The list alone scrolls the page on a phone, in flow while it does; widened, it splits again, as the route its author
// placed, and narrowed, it scrolls the page again
chromeTest('a list that scrolled the page alone splits again as the window widens', async () => {
  await splitPage(async (page, server) => {
    const state = () => page.evaluate(() => ({
      page: document.querySelector('[data-exact-page-scroller]')?.getAttribute('data-testid') ?? null,
      split: document.querySelector('[data-testid="route-home"]').getAttribute('data-exact-split'),
    }));
    await page.goto(new URL('/', server.url).href);
    await page.waitForFunction(() => !!globalThis.exact?.ready && !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
    expect(await state()).toEqual({ page: 'scroll-home', split: null });
    await page.setViewportSize({ width: 1100, height: 600 });
    await page.waitForFunction(() => document.querySelector('[data-testid="route-home"]').hasAttribute('data-exact-split'), null, { timeout: 5000 });
    expect(await state()).toEqual({ page: null, split: 'list' });
    await page.setViewportSize({ width: 390, height: 600 });
    await page.waitForFunction(() => !!document.querySelector('[data-exact-page-scroller]'), null, { timeout: 5000 });
    expect(await state()).toEqual({ page: 'scroll-home', split: null });
  });
}, 240000);

/** `run(page, server)` with the split fixture served and a page 390 by 600. */
async function splitPage(run) {
  await renderedPages(SPLIT, async (_, __, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      return new Response(Bun.file(/\.\w+$/.test(path) && existsSync(file) ? file : resolve(dist, 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      await run(await browser.newPage({ viewport: { width: 390, height: 600 } }), server);
    } finally { await browser.close(); server.stop(true); }
  });
}

// A percentage height under the page's route resolves against the window's height while the content ends within the
// window, as it did in the route's own scroller (page-scroll.js `fit`); past that each frame is as tall as the content.
const FRAMES = `routes nav
  home "/"

component Frames
  state rows = 1
  action more
    rows = 30
  action four
    rows = 4
  action fewer
    rows = 1
  state far = false
  action place
    far = not far
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=\`\${e.id}\` height="100%" testId="route"
          column height="100%" testId="frame"
            scroll height="100%" position="relative" testId="scroller"
              button "More" press=more testId="more"
              button "Four" press=four testId="four"
              button "Fewer" press=fewer testId="fewer"
              button "Far" press=place testId="place"
              column height=(rows * 100)
              if far
                column position="absolute" top=900 height=50 width=50
`;

for (const engine of ['chromium', 'webkit']) engineTest[engine](`a percentage height under the page's route fills the window, and follows content taller than it (${engine})`, async () => {
  await renderedPages(FRAMES, async (_, __, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      return new Response(Bun.file(/\.\w+$/.test(path) && existsSync(file) ? file : resolve(dist, 'index.html')));
    } });
    const browser = await suiteBrowser(engine);
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      // What the window reports of the page: a resize observer's undelivered notifications are an `error` event
      await page.addInitScript(() => { globalThis.errors = []; addEventListener('error', (event) => globalThis.errors.push(event.message)); });
      // The page's mode, the root's `display`, the route's and the frame's heights, and the document's
      const heights = () => page.evaluate(() => [document.documentElement.getAttribute('data-scrolldocument'), getComputedStyle(document.getElementById('exact-root')).display,
        ...['route', 'frame'].map((id) => Math.round(document.querySelector(`[data-testid="${id}"]`).getBoundingClientRect().height)), document.scrollingElement.scrollHeight]);
      // The frame is as tall as `tall` says: the content (true), else the route's own height
      const settled = (tall, own = 600) => page.waitForFunction(([tall, own]) => { const frame = document.querySelector('[data-testid="frame"]').getBoundingClientRect().height;
        return frame > own + 1 === tall && Math.abs(frame - (tall ? document.querySelector('[data-testid="scroller"]').getBoundingClientRect().height : own)) < 1; }, [tall, own], { timeout: 5000 }).catch(() => {});
      await page.goto(server.url.href);
      await page.waitForFunction(() => document.documentElement.getAttribute('data-scrolldocument') === 'route', null, { timeout: 10000 });
      await settled(false);
      expect(await heights()).toEqual(['route', 'block', 600, 600, 600]);
      await page.click('[data-testid="more"]');
      await settled(true);
      const [, , route, frame, all] = await heights();
      expect([all > 3000, route, frame]).toEqual([true, all, all]);
      await page.click('[data-testid="fewer"]');
      await settled(false);
      expect(await heights()).toEqual(['route', 'block', 600, 600, 600]);
      // A box placed past the window's end is in no frame's height: the page scrolls to it and the frames fill the
      // window, as under the grid's row of an authored `scroll document`
      await page.click('[data-testid="place"]');
      await page.waitForFunction(() => document.scrollingElement.scrollHeight === 950, null, { timeout: 5000 }).catch(() => {});
      expect(await heights()).toEqual(['route', 'block', 600, 600, 950]);
      await page.click('[data-testid="place"]');
      await page.waitForFunction(() => document.scrollingElement.scrollHeight === 600, null, { timeout: 5000 }).catch(() => {});
      // A window shorter than the content, and tall again
      await page.setViewportSize({ width: 390, height: 120 });
      await settled(true, 120);
      const short = await heights();
      expect([short[2] > 120, short[3]]).toEqual([true, short[2]]);
      await page.setViewportSize({ width: 390, height: 600 });
      await settled(false);
      expect([await heights(), await page.evaluate(() => globalThis.errors)]).toEqual([['route', 'block', 600, 600, 600], []]);
      // The height the shell gives the route is the small viewport's, which on an iPhone is less than the window's
      // while Safari's toolbar is hidden. Here it is 300 px of a 600 px window: content between the two does not fit.
      await page.addStyleTag({ content: 'html[data-scrolldocument="route"] [data-exact-frame][navigationKey] { min-height: 300px !important; } html[data-scrolldocument="route"] [data-exact-frame][data-exact-page-fits] { height: 300px !important; }' });
      await settled(false, 300);
      expect((await heights()).slice(2, 4)).toEqual([300, 300]);
      await page.click('[data-testid="four"]');
      await settled(true, 300);
      const content = await page.evaluate(() => Math.round(document.querySelector('[data-testid="scroller"]').getBoundingClientRect().height));
      expect([content > 400 && content < 600, (await heights()).slice(2, 4)]).toEqual([true, [content, content]]);
      await page.click('[data-testid="fewer"]');
      await settled(false, 300);
      expect([(await heights()).slice(2, 4), await page.evaluate(() => globalThis.errors)]).toEqual([[300, 300], []]);
    } finally { await browser.close(); server.stop(true); }
  });
}, 120000);

// Boot builds a page, or a route of it, in place of the one it was served: a static host's home page at the path of
// a route the client draws, a page whose named answers did not come, and a page or a route that is not the plan's
// projection (here by a stored state the render never had). The served page's author scrolls the document, so
// `<html>` is served marked and the root a grid. What is built is first measured under the `display` the root then
// keeps: the mark is that page's own before a box of it is built (document-scroll.js `markDocument`).
const DISCARDED = `routes nav
  home "/" render=build activate=idle
  other "/other" render=client
  third "/third" render=client

component Discarded
  state plain = 0 persist
  action flatten
    plain = plain + 1
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home" and plain == 1
          column navigationKey=\`\${e.id}\` testId="route-plain"
            text "Plain"
        else if e.name == "home" and plain > 1
          column navigationKey=\`\${e.id}\` testId="route-bare"
            button "Bare"
        else if e.name == "other"
          column navigationKey=\`\${e.id}\` position="absolute" inset=0 display="flex" flex-direction="column" testId="route-other"
            scroll flex=1 min-height=0
              column height=1500
        else
          column navigationKey=\`\${e.id}\` position="absolute" inset=0 display="flex" flex-direction="column" testId=\`route-\${e.name}\`
            scroll document flex=1 min-height=0
              button \`Plain \${plain}\` press=flatten testId="flatten"
              column height=1500
`;

/** `run(shown, served)` over the pages of `DISCARDED`. `shown(at, route)` opens `at` and answers `[page, state]`, the
 * state being the root's `display` at the first read of layout that finds the element `route`, the last write of the
 * page's mark, the mark, the root's `display`, and what the boot said of the served page. `served.named`: the home page
 * names its answers, which are no longer kept (LLP 1048.007 D10). */
async function discardedPages(engine, run) {
  await renderedPages(DISCARDED, async (_, html, dist) => {
    expect(html('')).toMatch(/<html[^>]* data-scrolldocument/);
    const served = { named: false };
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      if (path.startsWith('/.exact/checkpoint/')) return new Response('gone', { status: 404 });
      if (/\.\w+$/.test(path) && existsSync(file)) return new Response(Bun.file(file));
      const page = await Bun.file(resolve(dist, 'index.html')).text();
      return new Response(served.named ? page.replace(/(<script type="application\/vnd\.exact\.checkpoint"[^>]*)>[^<]*</, '$1 data-src="/.exact/checkpoint/gone.json"><') : page, { headers: { 'content-type': 'text/html' } });
    } });
    const browser = await suiteBrowser(engine);
    try {
      const context = await browser.newContext({ viewport: { width: 390, height: 600 } });
      await context.addInitScript(() => {
        globalThis.firsts = []; globalThis.marks = [];
        const seen = new WeakSet(), computed = getComputedStyle;
        let reading = false;
        const note = () => {
          for (const route of reading ? [] : document.querySelectorAll('#exact-root [data-testid^="route-"]')) {
            if (seen.has(route)) continue;
            seen.add(route); reading = true;
            globalThis.firsts.push([route.dataset.testid, computed(document.getElementById('exact-root')).display]);
            reading = false;
          }
        };
        globalThis.getComputedStyle = function () { note(); return computed.apply(this, arguments); };
        for (const name of ['getBoundingClientRect', 'getClientRects']) {
          const own = Element.prototype[name];
          Element.prototype[name] = function () { note(); return own.apply(this, arguments); };
        }
        for (const [proto, names] of [[Element.prototype, ['clientHeight', 'clientWidth', 'scrollHeight', 'scrollWidth', 'scrollTop']], [HTMLElement.prototype, ['offsetHeight', 'offsetWidth', 'offsetTop']]]) {
          for (const name of names) {
            const own = Object.getOwnPropertyDescriptor(proto, name);
            Object.defineProperty(proto, name, { ...own, get() { note(); return own.get.call(this); } });
          }
        }
        for (const name of ['setAttribute', 'removeAttribute', 'toggleAttribute']) {
          const own = Element.prototype[name];
          Element.prototype[name] = function (attribute, value) {
            if (attribute === 'data-scrolldocument' && this === document.documentElement) globalThis.marks.push(name === 'setAttribute' ? value : name === 'toggleAttribute' && (value ?? !this.hasAttribute(attribute)) ? '' : null);
            return own.apply(this, arguments);
          };
        }
      });
      await run(async (at, route) => {
        const page = await context.newPage();
        await page.goto(new URL(at, server.url).href);
        await page.waitForFunction((route) => !!globalThis.exact?.ready && globalThis.firsts.some(([id]) => id === route), route, { timeout: 10000 }).catch(() => {});
        await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
        return [page, await page.evaluate((route) => [globalThis.firsts.findLast(([id]) => id === route)?.[1], globalThis.marks.at(-1), document.documentElement.getAttribute('data-scrolldocument'),
          getComputedStyle(document.getElementById('exact-root')).display, globalThis.exact.journal.map((line) => /rendering fresh|adoption abandoned|adopted the document|a row built afresh/.exec(line)?.[0]).filter(Boolean).join()], route)];
      }, served);
    } finally { await browser.close(); server.stop(true); }
  });
}

for (const engine of ['chromium', 'webkit']) engineTest[engine](`a page built in place of the one served is first measured under the root's display it keeps (${engine})`, async () => {
  await discardedPages(engine, async (shown, served) => {
    // Adopted, the served page keeps its mark, which nothing writes
    expect((await shown('/', 'route-home'))[1]).toEqual(['grid', undefined, '', 'grid', 'adopted the document']);
    // Another route's page: one whose route scrolls the page with its own scroller, and one that says `scroll document` too
    expect((await shown('/other', 'route-other'))[1]).toEqual(['block', 'route', 'route', 'block', 'rendering fresh']);
    const [third, authored] = await shown('/third', 'route-third');
    expect(authored).toEqual(['grid', undefined, '', 'grid', 'rendering fresh']);
    // The stored state gives the home page a route with no scroller. A route whose text differs is built afresh in
    // the page adopted; the whole page is where its answers did not come, and where the route holds another element,
    // which abandons the adoption.
    const flatten = async (to) => { await third.click('[data-testid="flatten"]'); await third.waitForFunction((to) => document.querySelector('[data-testid="flatten"]').textContent === to, `Plain ${to}`, { timeout: 5000 }); };
    await flatten(1);
    expect((await shown('/', 'route-plain'))[1]).toEqual(['block', null, null, 'block', 'adopted the document']);
    served.named = true;
    expect((await shown('/', 'route-plain'))[1]).toEqual(['block', null, null, 'block', 'rendering fresh']);
    served.named = false;
    await flatten(2);
    expect((await shown('/', 'route-bare'))[1]).toEqual(['block', null, null, 'block', 'adoption abandoned']);
  });
}, 180000);

// GitHub #2652. Where the author scrolls the document, the scroller the route's bar follows is the author's, as on the
// other hosts (host/painted `content_scroller`), though the shell lays it out `overflow: visible`. A projection
// looks for no scroller inside it: a strip there that scrolls sideways is not the route's, and a commit reads the
// style of nothing under it.
const AUTHORED = `routes nav
  home "/"

component Authored
  state n = 0
  action bump
    n = n + 1
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=\`\${top(nav).id}\` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=\`\${e.id}\` navigationBar="transparent" position="absolute" inset=0 display="flex" flex-direction="column" testId="route"
          header
            text "Home" role="heading" aria-level=1
          scroll document flex=1 min-height=0 testId="page"
            row overflow-x="auto" testId="strip"
              column width=900 height=40
            button \`Bump \${n}\` press=bump testId="bump"
            column height=1500
`;

for (const engine of ['chromium', 'webkit']) engineTest[engine](`a bar follows the document its author scrolls, and a commit reads no style inside that scroller (${engine})`, async () => {
  await renderedPages(AUTHORED, async (_, __, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const path = new URL(req.url).pathname, file = resolve(dist, path.slice(1));
      return new Response(Bun.file(/\.\w+$/.test(path) && existsSync(file) ? file : resolve(dist, 'index.html')));
    } });
    const browser = await suiteBrowser(engine);
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      const clear = (mark) => page.waitForFunction((mark) => document.querySelector('[data-testid="route"] > header')?.getAttribute('data-exact-clear') === mark, mark, { timeout: 5000 }).catch(() => {});
      const bar = () => page.evaluate(() => [document.documentElement.getAttribute('data-scrolldocument'), document.querySelector('[data-testid="route"] > header').getAttribute('data-exact-clear'), scrollY > 0]);
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      await clear('');
      expect(await bar()).toEqual(['', '', false]);
      await page.evaluate(() => scrollTo(0, 300));
      await clear('scrolled');
      expect(await bar()).toEqual(['', 'scrolled', true]);
      // The press's commit and the frame after it
      const read = await page.evaluate(async () => {
        const computed = globalThis.getComputedStyle, scroller = document.querySelector('[data-testid="page"]'), read = [];
        globalThis.getComputedStyle = (el, ...rest) => { if (el !== scroller && scroller.contains(el)) read.push(el.getAttribute('data-testid') ?? el.localName); return computed(el, ...rest); };
        try {
          document.querySelector('[data-testid="bump"]').click();
          await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
        } finally { globalThis.getComputedStyle = computed; }
        return [document.querySelector('[data-testid="bump"]').textContent, read];
      });
      expect(read).toEqual(['Bump 1', []]);
    } finally { await browser.close(); server.stop(true); }
  });
}, 120000);
