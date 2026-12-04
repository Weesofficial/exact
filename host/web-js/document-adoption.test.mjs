// A served document is the runtime's own form, so adopting it writes nothing to it (LLP 1048.000 D6), as
// `host/web/tests/document.test.mjs` checks for the wasm host.
import { beforeAll, expect } from 'bun:test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { need } from '../../scripts/coverage.mjs';
import { decodePng } from '../../scripts/png.mjs';
import { chromium, suiteBrowser } from '../../scripts/agent-launch.mjs';
import { renderedPages, warmRustRenderer } from './rendered-pages.mjs';
import vectors from './served-keys.json';

const chromeTest = need('chrome', chromium().unavailable);
beforeAll(warmRustRenderer, 1_800_000);

// What adoption would otherwise write: region and row anchors, those of an arm that shows nothing among them, a
// static class beside bound rows, a paint summary, a bound `autofocus` true and false, state looks and an authored
// `opacity`. A symbol's source and mask are the renderer's, the ones the runtime's pass asks for, whose only writes are
// how the mask fits, in the symbol's style: also at a font size whose product with the look's `symbol-scale` no binary
// float holds (24 and 15.5 by 1.2), for path-only icons whose boxes are not square, one with a side no 32-bit float
// holds, and under an ancestor's weight, a text style's with and without one, and `rtl`.
const SOURCE = `routes nav
  home "/" render=build activate=idle

component Page
  state shown = true
  state picked = some("a")
  state rows = ["a", "b"]
  state focus = "input"
  state warm = false
  state hidden = false
  action press
    warm = not warm
  view
    column testId="page" padding=8 gap=4
      if shown
        text "Home"
      match picked
        case some(p)
          text \`picked \${p}\`
        case none
          text "nothing picked"
      if hidden
        text "hidden"
      for r in rows key=r
        text r
        text "after"
      column position="relative" height=40
        column position="absolute" z-index=2 inset=0 background-color="#eeeeee"
          text "above"
        text "below"
      input type="text" value="" autofocus=(focus == "input") testId="field"
      button autofocus=(focus == "submit")
        text "Go"
      column press=press background-color="#ffffff"
        :hover
          border-color = "#0066ff"
        text "look"
      text "dim" opacity=0.5
      image "symbol:add"
      image "symbol:search" font-size=20
      image "symbol:add" font-size=24
      image "symbol:add" font-size=15.5
      image "symbol:icon||0 0 13 24|M0 0H13V24H0Z|" font-size=13.5
      image "symbol:icon||0 0 1.8 24|M0 0H1.8V24H0Z|" font-size=8.5
      column font-weight=700
        image "symbol:add"
        column font-size="-exact-headline"
          image "symbol:add"
      column font-size="-exact-headline"
        image "symbol:add"
      row direction="rtl"
        image "symbol:forward-chevron"
      image "symbol:play-fill"
      column padding=8 border-width=1 color=(warm ? "#aa0000" : "#0000aa")
        text "bound"
      column padding=8 border-width=1 color="#0000aa"
        text "static"
      text "roving" tabindex=(warm ? 0 : -1) press=press
`;

// Installed before the page's scripts: watches the served document from the end of parsing, which is before the
// runtime starts, and counts each write by its kind (an attribute's name, a node put in or taken out, a text). An
// attribute set to the value it has is a write.
// `#exact-root` itself is the shell's, and the runtime marks its boot there. A write of `<html>`'s pointer mark
// restyles every element (input-glue.js), so those are counted too, and the mark the head gave is kept.
function watch() {
  const name = n => n.nodeType === 8 ? '<!---->' : n.nodeType === 3 ? '#text' : `<${n.localName}>`;
  const writes = globalThis.__writes = {}, count = kind => { writes[kind] = (writes[kind] ?? 0) + 1; };
  document.addEventListener('readystatechange', () => {
    if (document.readyState !== 'interactive') return;
    const root = document.getElementById('exact-root');
    globalThis.__startedBefore = !!globalThis.exact?.ready;
    globalThis.__input = { served: document.documentElement.dataset.exactInput ?? null, writes: 0 };
    new MutationObserver(records => { __input.writes += records.length; }).observe(document.documentElement, { attributeFilter: ['data-exact-input'] });
    new MutationObserver(records => {
      for (const m of records) {
        if (m.type === 'attributes') { if (m.target !== root) count(m.attributeName); }
        else if (m.type === 'characterData') count('text');
        else {
          for (const n of m.addedNodes) count(`+${name(n)}`);
          for (const n of m.removedNodes) count(`-${name(n)}`);
        }
      }
    }).observe(root, { subtree: true, childList: true, attributes: true, characterData: true });
  });
}

for (const how of ['js', 'rust']) chromeTest(`adopting a page ${how === 'js' ? "Bun's renderer" : 'the render host'} served writes only how its symbols' masks fit`, async () => {
  await renderedPages(SOURCE, async (_, html, dist) => {
    // `anchored` false serves the page as a build that served no region anchors wrote it.
    let anchored = true;
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      if (path === '/' && !anchored) return new Response(html('').replaceAll('<!---->', ''), { headers: { 'content-type': 'text/html' } });
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const focused = () => document.activeElement?.dataset?.testid ?? null;
      // The served field takes the focus with no runtime to give it.
      const still = await browser.newPage({ viewport: { width: 390, height: 600 }, javaScriptEnabled: false });
      await still.goto(server.url.href);
      expect([how, await still.evaluate(focused)]).toEqual([how, 'field']);
      // And every symbol is drawn: its mask is in its style, and the page's sheet paints it.
      const masks = () => [...document.querySelectorAll('img[data-symbol-path]')].map(el => el.style.getPropertyValue('--exact-symbol-mask'));
      const served = await still.evaluate(masks);
      expect(served, how).toHaveLength(11);
      for (const mask of served) expect(mask, how).toStartWith('url("data:image/svg+xml,');
      const painted = await still.locator('img[data-symbol-path]').evaluateAll(images => images.map(el => getComputedStyle(el).maskImage));
      for (const mask of painted) expect(mask, how).toStartWith('url("data:image/svg+xml,');
      await still.close();
      // The page once adopted, having written only the `made` region anchors it was served without, and for each of
      // its 11 symbols the size and the position of the mask it was served.
      const adopted = async made => {
        anchored = !made;
        const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
        await page.addInitScript(watch);
        await page.goto(server.url.href);
        await page.waitForFunction(() => !!globalThis.exact?.ready, null, { timeout: 10000 });
        // Two frames: the commit's paint decisions and after-updates have run.
        await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
        const seen = await page.evaluate(() => ({ startedBefore: __startedBefore, writes: __writes }));
        expect(await page.evaluate(masks), how).toEqual(served);
        const writes = { ...(made ? { '+<!---->': made } : {}), style: 22 };
        expect([how, made, seen, await page.evaluate(focused)]).toEqual([how, made, { startedBefore: false, writes }, 'field']);
        return page;
      };
      await (await adopted(12)).close();
      const page = await adopted(0);
      // The pointer mark is on the page before its first element, and only a change between a finger and any other
      // pointer writes it: a finger's lift, which also shows the input piece has loaded, then a mouse, and no pen.
      const cdp = await page.context().newCDPSession(page), at = { x: 380, y: 590 };
      await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true });
      const mark = () => page.evaluate(() => document.documentElement.dataset.exactInput);
      for (const until = Date.now() + 10000; await mark() !== 'touch' && Date.now() < until;) {
        await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [at] });
        await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
      }
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...at });
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...at, x: 370, pointerType: 'pen' });
      expect([how, await page.evaluate(() => __input), await mark()]).toEqual([how, { served: 'mouse', writes: 2 }, 'mouse']);
      // A commit collects no whole tree in script, which on a long page costs each commit its length: this page
      // has no navigation root, so a walk for one (navigation.js `routeTitle`) would visit every element.
      await page.evaluate(() => {
        const collect = Element.prototype.getElementsByTagName;
        globalThis.__scans = 0;
        Element.prototype.getElementsByTagName = function (tag) { if (tag === '*') __scans++; return collect.call(this, tag); };
      });
      await page.getByText('look').click();
      await page.waitForFunction(() => getComputedStyle(document.evaluate('//*[text()="bound"]/..', document).iterateNext()).color === 'rgb(170, 0, 0)', null, { timeout: 10000 });
      expect([how, await page.evaluate(() => __scans)]).toEqual([how, 0]);
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, how);
}, 240000);

// A link, a head and bound rows, adopted with no write: the link keeps the one `data-view` it is served, the head the
// comment served at its place, a lowered style its inline rows and a bound `rotate` of `none` its zero angle; a
// bound row's paint fact is no attribute, and a bound `gap` writes a native button's face rows on that button alone:
// not on a box, nor on a button whose appearance is `none`. What the
// runtime writes beside a bound row is served with it: the property a bound font size keeps its text style's leading
// in while the line height is bound too (conditional on a control's shell where the runtime's template has one, and
// the row's own value while the row holds none), a bound top border's mark, and the sizing mark of a picture, once
// for rows that disagree. An element's bound `id` is the id it is served with, and a reference to it its author's
// unless a literal id has that name. A bound `z-index` is served as the attribute the paint pass reads: its integer,
// clamped, on a box it applies to and on one it does not, and none while it is `auto` or out of the row's range.
const BOUND = `routes nav
  home "/" render=build activate=idle

component Page
  state s = "a"
  state turn = "none"
  state g = 8
  state off = false
  state size = "-exact-title1"
  state lead = 2
  state edge = 1
  state ar = 2
  state gid = "shade"
  state sid = "icon"
  state tid = "tone"
  state many = true
  state plain = "none"
  state pick = "a"
  state day = "2026-01-02"
  state layer = 20
  state top = 2147483647
  state far = 3000000000
  state lift = "5"
  state flat = "auto"
  action press
    s = "b"
    turn = "45deg"
    layer = 31
    lift = "auto"
    flat = "7"
  view
    column testId="page"
      head title=(s == "a" ? "Adopt" : "Pressed")
      link href="/x"
        text "x"
      text "lowered" color=(s == "a" ? "#000000" : "#007aff") font-weight=(s == "b" ? 600 : 400) testId="lowered"
      view width=10 height=10 rotate=turn testId="turned"
      column gap=g
        text "g1"
        text "g2"
      button "press" disabled=off press=press testId="press"
      button "native" buttonStyle="bordered" gap=g
      button "bare" appearance="none" gap=g
      text "styled" font-size=size line-height=lead
      column border-top-width=edge border-top-style="solid"
        text "edged"
      image "assets/caltrain.png" width=32 aspect-ratio=ar flex-grow=(off ? 1 : none)
      svg viewBox="0 0 24 24" width=16 height=16
        defs
          linearGradient id=gid testId="shade"
            stop offset=0 stop-color="#000000"
            stop offset=1 stop-color="#ffffff"
          linearGradient id="again" href="#shade" testId="again"
        path d="M0 0H24V24H0Z" fill="url(#shade)" testId="shaded"
      svg id=sid viewBox="0 0 24 24" width=16 height=16 testId="icon"
        defs
          linearGradient id="tone" testId="literal"
            stop offset=0 stop-color="#000000"
        g
          linearGradient id=tid testId="taken"
            stop offset=0 stop-color="#ffffff"
          path d="M0 0H24V24H0Z" fill="url(#tone)" testId="toned"
      svg viewBox="0 0 24 24" width=16 height=16
        use href="#icon" testId="instance"
      select value=pick multiple=many font-size=size line-height=lead aria-label="many"
        option "A" value="a"
      input type="date" value=day appearance=plain font-size=size line-height=lead aria-label="day"
      text "unheld" font-size=size line-height=(off ? 2 : none) font-weight=(off ? 600 : none)
      view
        view z-index=layer testId="unapplied"
      column position="relative"
        view position="relative" z-index=layer testId="layered"
        view position="relative" z-index=lift testId="lift"
        view position="relative" z-index=flat testId="flat"
        view position="relative" z-index=top testId="top"
        view position="relative" z-index=far testId="far"
`;

for (const how of ['js', 'rust']) chromeTest(`adopting a link, a head and bound rows ${how === 'js' ? "Bun's renderer" : 'the render host'} served writes nothing`, async () => {
  await renderedPages(BOUND, async (_, html, dist) => {
    // A link is served its `data-view` once: a repeated attribute is a parse error.
    expect([how, /<a [^>]*>/.exec(html(''))[0].match(/ data-view\b/g)]).toEqual([how, [' data-view']]);
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.addInitScript(watch);
      await page.goto(server.url.href);
      await page.waitForFunction(() => !!globalThis.exact?.ready, null, { timeout: 10000 });
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      expect([how, await page.evaluate(() => __writes)]).toEqual([how, {}]);
      // A paint and an `href` that name a bound id reach its element, an SVG included. A literal id answers before
      // a bound one of its value.
      const named = await page.evaluate(() => {
        const to = url => document.getElementById(/#([^"')]+)/.exec(url)?.[1])?.dataset.testid;
        const fill = id => to(getComputedStyle(document.querySelector(`[data-testid="${id}"]`)).fill);
        const href = id => to(document.querySelector(`[data-testid="${id}"]`).getAttribute('href'));
        return [fill('shaded'), href('again'), fill('toned'), href('instance')];
      });
      expect([how, named]).toEqual([how, ['shade', 'shade', 'literal', 'icon']]);
      const layers = () => page.evaluate(() => ['unapplied', 'layered', 'lift', 'flat', 'top', 'far'].map(id => {
        const box = document.querySelector(`[data-testid="${id}"]`);
        return [box.getAttribute('data-exact-zi'), getComputedStyle(box).zIndex];
      }));
      expect([how, await layers()]).toEqual([how, [['20', '20'], ['20', '20'], ['5', '5'], [null, 'auto'], ['2147483645', '2147483645'], [null, 'auto']]]);
      // The adopted head and rows follow their state: the served comment is the head's, the lowered rows give
      // way to their arm's class, and the angle is the bound one.
      await page.getByTestId('press').click();
      await page.waitForFunction(() => document.title === 'Pressed', null, { timeout: 10000 });
      const shown = await page.evaluate(() => {
        const lowered = document.querySelector('[data-testid="lowered"]'), style = getComputedStyle(lowered);
        return [style.color, style.fontWeight, lowered.style.color, getComputedStyle(document.querySelector('[data-testid="turned"]')).rotate,
          [...document.querySelector('[data-testid="page"]').childNodes].filter(n => n.nodeType !== 1).map(n => n.nodeType)];
      });
      expect([how, shown]).toEqual([how, ['rgb(0, 122, 255)', '600', '', '45deg', [8]]]);
      expect([how, await layers()]).toEqual([how, [['31', '31'], ['31', '31'], [null, 'auto'], ['7', '7'], ['2147483645', '2147483645'], [null, 'auto']]]);
    } finally { await browser.close(); server.stop(true); }
  }, { 'assets/caltrain.png': readFileSync(resolve(import.meta.dir, '../../apps/caltrain/assets/caltrain.png')) }, {}, how);
}, 240000);

// An SVG element's literal `id` is served under the DOM id the runtime's template gives its plan node, which is not
// its view's once a keyed list or a repeated component comes before it. Adoption then writes no `id`, `href` or
// `style`, and each reference names its element before and after: a literal and a bound `fill`, a `stroke`, a
// `clip-path`, a `mask`, a `filter`, a marker and an `href`, in the page and in a component a list shows three times,
// and a literal `fill` mounted once the page is adopted.
const IDS = `routes nav
  home "/" render=build activate=idle

component Page
  state items = ["a", "b"]
  state copies = ["one", "two", "three"]
  state on = true
  state more = false
  action press
    more = true
  view
    column
      for t in items key=t
        text t
      svg viewBox="0 0 100 60" width=100 height=60 testId="chart"
        defs
          linearGradient id="fade"
            stop offset=0 stop-color="#ff0000"
            stop offset=1 stop-color="#0000ff"
          linearGradient id="again" href="#fade" testId="again"
          clipPath id="plot"
            rect width=90 height=60
          mask id="hole"
            rect width=100 height=60 fill="#ffffff"
          filter id="soft"
            feGaussianBlur stdDeviation=0
          marker id="dot" markerWidth=4 markerHeight=4 refX=2 refY=2
            circle cx=2 cy=2 r=2 fill="#000000"
        rect width=100 height=20 fill="url(#fade)" testId="static"
        rect y=20 width=100 height=10 fill=(on ? "url(#fade)" : "none") testId="bound"
        if more
          rect y=30 width=100 height=10 fill="url(#fade)" testId="late"
        polyline points="5,45 50,55 95,45" fill="none" stroke="url(#fade)" stroke-width=2 clip-path="url(#plot)" mask="url(#hole)" filter="url(#soft)" marker-end="url(#dot)" testId="lined"
      for c in copies key=c
        Swatch(name=c)
      button "more" press=press testId="more"

component Swatch
  props
    name: string
  view
    svg viewBox="0 0 100 40" width=100 height=40 testId=name
      defs
        linearGradient id="tint"
          stop offset=0 stop-color="#00aa00"
      rect width=100 height=40 fill="url(#tint)" testId=\`\${name}-fill\`
`;

for (const how of ['js', 'rust']) chromeTest(`literal SVG ids after a keyed list that ${how === 'js' ? "Bun's renderer" : 'the render host'} served adopt with no write, and their references paint`, async () => {
  await renderedPages(IDS, async (_, html, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      // The authored id of the element each reference names, and what is painted, from one capture: the chart's
      // three rows at a tenth, half and nine tenths of its width, and each copy's middle.
      const read = async page => {
        const [named, boxes] = await page.evaluate(() => {
          const to = url => document.getElementById(/#([^"')]+)/.exec(url)?.[1])?.dataset.exactId ?? null;
          const at = id => document.querySelector(`[data-testid="${id}"]`), style = id => getComputedStyle(at(id));
          const lined = style('lined');
          return [[to(style('static').fill), to(style('bound').fill), to(at('again').getAttribute('href')),
            ...[lined.stroke, lined.clipPath, lined.maskImage, lined.filter, lined.markerEnd].map(to),
            ...['one', 'two', 'three'].map(copy => to(style(`${copy}-fill`).fill))],
          ['chart', 'one', 'two', 'three'].map(id => { const { x, y, width, height } = at(id).getBoundingClientRect(); return [x, y, width, height]; })];
        });
        const png = decodePng(await page.screenshot());
        const pixels = ([left, top, width, height], points) => points.map(([x, y]) => {
          const from = (Math.floor(top + height * y) * png.width + Math.floor(left + width * x)) * 4;
          return [...png.data.slice(from, from + 3)].join(' ');
        });
        const rows = [1 / 6, 5 / 12, 7 / 12].flatMap(y => [0.1, 0.5, 0.9].map(x => [x, y]));
        return { named, painted: [pixels(boxes[0], rows), ...boxes.slice(1).map(box => pixels(box, [[0.5, 0.5]]))] };
      };
      const references = ['fade', 'fade', 'fade', 'fade', 'plot', 'hole', 'soft', 'dot', 'tint', 'tint', 'tint'];
      const still = await browser.newPage({ viewport: { width: 390, height: 600 }, javaScriptEnabled: false });
      await still.goto(server.url.href);
      const served = await read(still);
      await still.close();
      // The gradient runs red to blue across the two rows that are filled, over the white page the third row shows.
      const [chart, ...copies] = served.painted, across = ['red', 'between', 'blue'];
      const tone = pixel => { const [r, , b] = pixel.split(' ').map(Number); return r > 2 * b ? 'red' : b > 2 * r ? 'blue' : 'between'; };
      expect([how, served.named, chart.slice(0, 6).map(tone), chart.slice(6), copies]).toEqual([how, references, [...across, ...across],
        Array(3).fill('255 255 255'), Array(3).fill(['0 170 0'])]);
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.addInitScript(watch);
      await page.goto(server.url.href);
      await page.waitForFunction(() => !!globalThis.exact?.ready, null, { timeout: 10000 });
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      expect([how, await page.evaluate(() => __writes), await read(page)]).toEqual([how, {}, served]);
      // A reference the runtime builds later names the served gradient by its class, and fills the third row.
      await page.getByTestId('more').click();
      await page.waitForFunction(() => !!document.querySelector('[data-testid="late"]'), null, { timeout: 10000 });
      const late = await read(page), built = await page.evaluate(() => {
        const fill = getComputedStyle(document.querySelector('[data-testid="late"]')).fill;
        return document.getElementById(/#([^"')]+)/.exec(fill)?.[1])?.dataset.exactId;
      });
      expect([how, built, late.named, late.painted[0].slice(0, 6), late.painted[0].slice(6).map(tone), late.painted.slice(1)])
        .toEqual([how, 'fade', references, chart.slice(0, 6), across, copies]);
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, how);
}, 240000);

// Rows that wait for a later slice of adoption are decided by their served paint summaries (paint.js `paintWait`). A
// filled button that a bound `disabled` dims stacks by the host's policy, which its summary says: the passes before it
// adopts leave its served `data-exact-policy` and `isolation` alone. A row that a bound `opacity` stacks says so
// beside a `z-index` that does not apply to it, and is given no `isolation` to trap its child's. A row with a bound
// `z-index` is served the attribute the paint pass reads once the row adopts.
const WAITING = `routes nav
  home "/" render=build activate=idle

component Page
  state off = true
  state fade = 0.5
  state layer = 3
  state items = ${JSON.stringify(Array.from({ length: 80 }, (_, i) => `r${i}`))}
  view
    column
      view
        for item in items key=item
          view opacity=fade z-index=1 height=2
            view position="absolute" z-index=-1 width=2 height=2
      column
        for item in items key=item
          view position="relative" z-index=layer height=1
      for item in items key=item
        button item disabled=off buttonStyle="filled"
`;

for (const how of ['js', 'rust']) chromeTest(`rows ${how === 'js' ? "Bun's renderer" : 'the render host'} served adopt in later slices with no write`, async () => {
  await renderedPages(WAITING, async (_, html, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.addInitScript(watch);
      // The page's clock gains a millisecond at each reading, so the boot's 16 ms of adoption end after a few rows
      // (mount.js `AdoptBy`) and the rest wait. `__waited` counts them: paint.js marks each (`$paintWaiting`).
      await page.addInitScript(() => {
        let read = 0;
        const now = performance.now.bind(performance);
        performance.now = () => now() + ++read;
        globalThis.__waited = 0;
        Object.defineProperty(Element.prototype, '$paintWaiting', { configurable: true, get: () => undefined,
          set(waits) { __waited += +waits; Object.defineProperty(this, '$paintWaiting', { configurable: true, writable: true, value: waits }); } });
      });
      await page.goto(server.url.href);
      await page.waitForFunction(() => !!globalThis.exact?.ready, null, { timeout: 10000 });
      await page.waitForFunction(() => document.querySelector('#exact-root button:last-of-type').$exactTree === true, null, { timeout: 30000 });
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      expect([how, await page.evaluate(() => __waited > 0), await page.evaluate(() => __writes)]).toEqual([how, true, {}]);
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, how);
}, 240000);

// A head's place is a comment, which is no content of its parent: a link that holds a head beside its text is a text
// link, in the accent colour.
const NEVER = `routes nav
  home "/" render=build activate=never

component Page
  view
    column
      link href="/a" testId="plain"
        text "a"
      link href="/b" testId="headed"
        head description="A page"
        text "b"
`;

for (const how of ['js', 'rust']) chromeTest(`a head's place ${how === 'js' ? "Bun's renderer" : 'the render host'} served is no content of a text link`, async () => {
  await renderedPages(NEVER, async (_, html, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.goto(server.url.href);
      const [plain, headed, places] = await page.evaluate(() => [...['plain', 'headed'].map(id => getComputedStyle(document.querySelector(`[data-testid="${id}"]`)).color),
        [...document.querySelector('[data-testid="headed"]').childNodes].map(n => n.nodeType)]);
      expect([how, places, headed]).toEqual([how, [8, 1], plain]);
      expect(plain).not.toBe(await page.evaluate(() => getComputedStyle(document.getElementById('exact-root')).color));
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, how);
}, 240000);

// A head's place is an empty comment, as a region's anchor is, and each takes the next comment as the plan reaches
// it: heads alone in an `if`, beside a region's anchors, in a `match` arm, first and last in a row, and a row that is
// only a head. The page adopts with no write, and each head gives its field while it is the innermost: `press` moves
// every head's state and drops a row, `clear` ends the rows and the match's arm, and `hide` the `if`.
const PLACES = `routes nav
  home "/" render=build activate=idle

component Page
  state s = "a"
  state shown = true
  state picked = some("p")
  state rows: string[] = ["x", "y"]
  action press
    s = "b"
    rows = ["x"]
  action clear
    rows = []
    picked = none
  action hide
    shown = false
  view
    column testId="page"
      head title=\`outer \${s}\`
      if shown
        head title=\`when \${s}\`
        head image=\`/when-\${s}.png\`
      head description=\`after \${s}\`
      match picked
        case some(p)
          text "matched"
          head description=\`\${p} \${s}\`
        case none
          text "none"
      for r in rows key=r
        head robots=\`\${r} \${s}\`
        text r
      for r in rows key=r
        text r
        head canonical=\`/\${r}/\${s}\`
      for r in rows key=r
        head image=\`/\${r}-\${s}.png\`
      button "press" press=press testId="press"
      button "clear" press=clear testId="clear"
      button "hide" press=hide testId="hide"
`;

for (const how of ['js', 'rust']) chromeTest(`heads among regions and rows that ${how === 'js' ? "Bun's renderer" : 'the render host'} served adopt with no write and follow their state`, async () => {
  await renderedPages(PLACES, async (_, html, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.addInitScript(watch);
      await page.goto(server.url.href);
      await page.waitForFunction(() => !!globalThis.exact?.ready, null, { timeout: 10000 });
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      expect([how, await page.evaluate(() => __writes)]).toEqual([how, {}]);
      // The page's title, description, robots, canonical and image, and its column's children: `c` a comment, `e` an
      // element.
      const read = () => page.evaluate(() => {
        const tag = (selector, value = 'content') => document.querySelector(selector)?.getAttribute(value).replace(/^https?:\/\/[^/]+/, '') ?? null;
        return [document.title, tag('meta[name="description"]'), tag('meta[name="robots"]'), tag('link[rel="canonical"]', 'href'), tag('meta[property="og:image"]'),
          [...document.querySelector('[data-testid="page"]').childNodes].map(n => n.nodeType === 8 ? 'c' : 'e').join('')];
      });
      // Each step waits for the one tag it is sure to change.
      const step = async (id, changed) => {
        if (id) await page.getByTestId(id).click();
        await page.waitForFunction(changed, null, { timeout: 10000 });
        return [how, id, await read()];
      };
      const [row, last, only] = ['ccec', 'cecc', 'ccc'], list = rows => `c${rows}c`;
      expect(await step(null, () => true)).toEqual([how, null, ['when a', 'p a', 'y a', '/y/a', '/y-a.png',
        ['c', 'cccc', 'c', 'cecc', list(row + row), list(last + last), list(only + only), 'eee'].join('')]]);
      expect(await step('press', () => document.title === 'when b')).toEqual([how, 'press', ['when b', 'p b', 'x b', '/x/b', '/x-b.png',
        ['c', 'cccc', 'c', 'cecc', list(row), list(last), list(only), 'eee'].join('')]]);
      expect(await step('clear', () => !document.querySelector('meta[name="robots"]'))).toEqual([how, 'clear', ['when b', 'after b', null, null, '/when-b.png',
        ['c', 'cccc', 'c', 'cec', list(''), list(''), list(''), 'eee'].join('')]]);
      expect(await step('hide', () => document.title === 'outer b')).toEqual([how, 'hide', ['outer b', 'after b', null, null, null,
        ['c', 'cc', 'c', 'cec', list(''), list(''), list(''), 'eee'].join('')]]);
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, how);
}, 240000);

// A view that is only a head is served as the head's comment alone, which the runtime adopts as it does a root that
// holds an element.
for (const how of ['js', 'rust']) chromeTest(`a view that is only a head, which ${how === 'js' ? "Bun's renderer" : 'the render host'} served, adopts with no write`, async () => {
  await renderedPages('routes nav\n  home "/" render=build activate=idle\n\ncomponent Page\n  view\n    head title="Only"\n', async (_, html, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.addInitScript(watch);
      await page.goto(server.url.href);
      await page.waitForFunction(() => document.getElementById('exact-root').dataset.bootMs != null, null, { timeout: 10000 });
      expect([how, await page.evaluate(() => [__writes, [...document.getElementById('exact-root').childNodes].map(n => n.nodeType), document.title,
        exact.journal.some(line => line.endsWith('adopted the document'))])]).toEqual([how, [{}, [8], 'Only', true]]);
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, how);
}, 240000);

// A virtualized list's fixed children and its rows carry their regions' anchors as any element's do, and with fixed
// children the list keeps an anchor at each end of its window of rows (list.js), where the page serves both: also
// around a window with no row. The reader's page makes the window's rows its own, and writes their attributes.
const LIST = `routes nav
  home "/" render=build activate=idle

component Page
  state shown = true
  state items = [1000000000000000000000, 0.0000001]
  state labels = ${JSON.stringify(vectors.ordinary.map(([, key]) => key))}
  state gone: string[] = []
  view
    column
      list virtualized=true height=200 appearance="none" testId="rows"
        if shown
          text "before"
        for item in items key=item
          column
            if shown
              text \`\${item}\`
        if shown
          text "after"
      list virtualized=true height=200 appearance="none" testId="empty"
        if shown
          text "before"
        for item in gone key=item
          text item
        if shown
          text "after"
      list virtualized=true height=200 appearance="none" testId="labels"
        for item in labels key=item
          text item height=20
      column testId="ordinary"
        for item in labels key=item
          text item
`;

for (const how of ['js', 'rust']) chromeTest(`adopting a virtualized list ${how === 'js' ? "Bun's renderer" : 'the render host'} served keeps its rows and anchors`, async () => {
  await renderedPages(LIST, async (_, html, dist) => {
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.addInitScript(watch);
      await page.addInitScript(() => {
        document.addEventListener('readystatechange', () => {
          if (document.readyState !== 'interactive') return;
          globalThis.servedRows = [...document.querySelectorAll('[data-listitemkey]')]
            .map(row => [row, row.firstElementChild, row.dataset.listitemkey]);
          globalThis.ordinaryRows = [...document.querySelector('[data-testid="ordinary"]').children];
        });
      });
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      // Each list's children: `c` a region's anchor, `A` and `B` the window's own two, `r` a row, `s` a spacer and
      // `f` a fixed child.
      const lists = await page.evaluate(() => ['rows', 'empty'].map(id => {
        const list = document.querySelector(`[data-testid="${id}"]`), { a, b } = list.$list.fixed;
        return [...list.childNodes].map(n => n === a ? 'A' : n === b ? 'B' : n.nodeType === 8 ? 'c'
          : n.getAttribute('role') === 'listitem' ? 'r' : n.hasAttribute('data-exact-list-spacer') ? 's' : 'f').join('').replaceAll('s', '');
      }));
      expect(await page.evaluate(() => servedRows.slice(0, 2).map(([row, child, key]) =>
        [key, row.isConnected && row.firstElementChild === child]))).toEqual([['n:1e+21', true], ['n:1e-7', true]]);
      expect([how, (await page.evaluate(() => __writes))['+<!---->'] ?? 0, lists]).toEqual([how, 0, ['cfcArrBcfc', 'cfcABcfc']]);
      expect(await page.evaluate(() => servedRows.slice(2).map(([row, child, key]) =>
        [key, row.isConnected && row.firstElementChild === child]))).toEqual(vectors.ordinary.map(([, , , key]) => [key, true]));
      expect(await page.evaluate(() => ordinaryRows.map(row =>
        [row.textContent, row.isConnected, row.hasAttribute('data-listitemkey')]))).toEqual(vectors.ordinary.map(([, key]) => [key, true, false]));
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, how);
}, 240000);

const LEGACY_LIST_KEYS = `routes nav
  home "/" render=build activate=idle

component Page
  state items = ["-", "%2D"]
  state selected = ""
  action choose(item: string)
    selected = item
  view
    column
      list virtualized=true height=200 appearance="none"
        for item in items key=item
          button item press=choose(item)
      text selected testId="selected"
`;

chromeTest('a legacy raw string key cannot take the place of a different escaped key', async () => {
  await renderedPages(LEGACY_LIST_KEYS, async (_, html, dist) => {
    const legacy = ['s:-', 's:%2D'];
    let count = 0;
    const served = html('').replace(/data-listitemkey="[^"]*"/g, () => `data-listitemkey="${legacy[count++]}"`);
    expect(count).toBe(legacy.length);
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: req => {
      const path = new URL(req.url).pathname;
      return path === '/' ? new Response(served, { headers: { 'content-type': 'text/html' } })
        : new Response(Bun.file(resolve(dist, path.slice(1))));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 390, height: 600 } });
      await page.addInitScript(() => {
        document.addEventListener('readystatechange', () => {
          if (document.readyState !== 'interactive') return;
          globalThis.legacyButtons = [...document.querySelectorAll('[data-listitemkey] button')];
          globalThis.legacyButtons[1].click();
        });
      });
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      expect(await page.evaluate(() => ({
        connected: legacyButtons.map(button => button.isConnected),
        selected: document.querySelector('[data-testid="selected"]').textContent,
        dropped: exact.journal.some(line => line.endsWith('document: an early click was dropped (its element is gone)')),
      }))).toEqual({ connected: [false, false], selected: '', dropped: true });
      expect(await page.getByRole('button').allTextContents()).toEqual(['-', '%2D']);
      await page.getByRole('button', { name: '%2D', exact: true }).click();
      await page.waitForFunction(() => document.querySelector('[data-testid="selected"]').textContent === '%2D', null, { timeout: 10000 });
    } finally { await browser.close(); server.stop(true); }
  });
}, 240000);
