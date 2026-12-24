import {afterAll, beforeAll, expect, test} from 'bun:test';
import {copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
let browser, dir;

beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), 'exact-published-pages-'));
  browser = await suiteBrowser();
});
afterAll(async () => {
  await browser?.close();
  if (dir) rmSync(dir, {recursive: true, force: true});
});

function publish(name, source, dev) {
  const app = join(dir, name), out = join(app, dev ? 'development' : 'release');
  mkdirSync(app, {recursive: true});
  copyFileSync(join(root, 'apps/hello/app.json'), join(app, 'app.json'));
  writeFileSync(join(app, 'app.contract'), source);
  const build = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app,
    '--out', out, '--json', ...(dev ? ['--dev'] : [])], {cwd: root});
  expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
  return out;
}

// Publishes `source` in both modes and runs `check` on the page at `path`. A page may not report
// an error.
function published(title, name, source, path, check) {
  test(title, async () => {
    for (const dev of [false, true]) {
      const site = publish(name, source, dev);
      const server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
        const {pathname} = new URL(request.url);
        const file = Bun.file(join(site, /\.\w+$/.test(pathname) ? pathname : join(pathname, 'index.html')));
        return await file.exists() ? new Response(file) : new Response(null, {status: 404});
      }});
      const context = await browser.newContext(), page = await context.newPage(), errors = [];
      page.setDefaultTimeout(5000);
      page.on('pageerror', error => errors.push(error.message));
      try {
        await page.goto(new URL(path, server.url).href);
        await check(page, dev ? 'development' : 'release');
        expect(errors).toEqual([]);
      } finally {
        await context.close();
        server.stop(true);
      }
    }
  }, 120000);
}

const heading = (page, name) => page.getByRole('heading', {name, exact: true}).waitFor();
const rows = page => page.getByTestId('row').allTextContents();

// A release gives a route its own file only when that saves enough.
const prose = Array.from({length: 45}, (_, i) =>
  `        text "Paragraph ${i}, long enough for a route to get a file of its own."`).join('\n');
const sections = (shared, second) => `
component App:
  state count = 0
  action next:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
${shared}
      if top(nav).name == "home":
        h1 "Home"
        link "Second" href="/second"
        button "Next" press=next
        text \`\${count}\` testId="count"
${prose}
      if top(nav).name == "second":
        h1 "Second"
        link "Home" href="/"
        button "Next" press=next
${second}
${prose}
`;
const requested = `routes nav:
  home "/"
  second "/second" render=request
  notfound render=build
`;
const depth = '      text `Depth ${depth(nav)}`';
const repeated = `        for i in range(3) key=i:
          text \`\${count}\` testId="row"`;

const boxed = `        column:\n${repeated.replaceAll(/^/gm, '  ')}`;
const tabbed = routes => routes.replace('home', 'tab home').replace('second', 'tab second');
const doubled = source => source.replace('  action next', '  derive double = count * 2\n  action next');
const mark = `component Mark(words: string):
  view:
    text words testId="row"
`;
for (const [what, name, source, before, after] of [
  ['a loop', 'request-loop', requested + sections(depth, boxed), ['0', '0', '0'], ['1', '1', '1']],
  ['tabs', 'request-tabs', doubled(tabbed(requested) + sections(depth, '        text `${double}` testId="row"')),
    ['0'], ['2']],
  ['a component', 'request-component', requested + sections(depth,
    '        Mark(words="still")\n        Mark(words=`${count}`)') + mark, ['still', '0'], ['still', '1']],
]) published(`a link shows its page on a site with a request-rendered route, a depth and ${what}`,
  name, source, '/',
  async page => {
    await page.getByRole('link', {name: 'Second'}).click();
    await heading(page, 'Second');
    expect(await rows(page)).toEqual(before);
    await page.getByRole('button', {name: 'Next'}).click();
    expect(await rows(page)).toEqual(after);
    await page.getByRole('link', {name: 'Home'}).click();
    await heading(page, 'Home');
    expect(new URL(page.url()).pathname).toBe('/');
  });

published('typed text stays in its component when the one before it goes',
  'typed-components', tabbed(requested).replace(' render=request', '') + sections('', `${boxed}
        if count == 0:
          Entry()
        Entry()`) + `component Entry():
  view:
    column:
      input aria-label="Entry"
`, '/second',
  async page => {
    const fields = page.getByRole('textbox');
    await fields.nth(0).fill('first');
    await fields.nth(1).fill('second');
    await page.getByRole('button', {name: 'Next'}).click();
    expect(await rows(page)).toEqual(['1', '1', '1']);
    expect(await fields.evaluateAll(nodes => nodes.map(node => node.value))).toEqual(['second']);
  });

// The compiler inlines a component with one use.
const still = `component Still():
  view:
    text "beside" testId="row"
`;
published('a loop over fixed values keeps the components beside its text',
  'tab-loop', tabbed(requested).replace(' render=request', '') + sections(`      column:
        for i in range(3) key=i:
          text \`\${count}\` testId="row"
          Still()
          Still()`, '') + still, '/',
  async page => {
    await page.getByRole('button', {name: 'Next'}).click();
    await page.getByTestId('count').filter({hasText: '1'}).waitFor();
    expect(await rows(page)).toEqual(Array(3).fill(['1', 'beside', 'beside']).flat());
  });

published('loops on a site with tabs keep one selected row and the components after them',
  'tab-selection', tabbed(requested).replace(' render=request', '') + sections(`      column:
        for i in range(size) key=i:
          text (count == i ? "Selected" : "Other") testId="choice"
      column:
        for i in range(size) key=i:
          text (count == i ? "Selected" : "Other")
        Still()
        Still()`, '').replace('  action next', '  state size = 5\n  action next') + still, '/',
  async page => {
    const selected = async () => (await page.getByTestId('choice').allTextContents())
      .flatMap((text, i) => text === 'Selected' ? [i] : []);
    expect(await rows(page)).toEqual(['beside', 'beside']);
    for (const [i, name] of ['Second', 'Home', null].entries()) {
      await page.getByRole('button', {name: 'Next'}).click();
      expect(await selected()).toEqual([i + 1]);
      if (!name) break;
      await page.getByRole('link', {name}).click();
      await heading(page, name);
    }
  });

published('a press stays on the page that a link from a request-rendered route opened',
  'request-return', requested + sections('', repeated), '/second',
  async page => {
    await page.getByRole('link', {name: 'Home'}).click();
    await heading(page, 'Home');
    const entries = await page.evaluate(() => history.length);
    await page.getByRole('button', {name: 'Next'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=count]')?.textContent === '1');
    expect(new URL(page.url()).pathname).toBe('/');
    expect(await page.evaluate(() => history.length)).toBe(entries);
  });

published('keyed rows that read the address appear once',
  'address-rows', `routes nav:
  home "/" render=build
  item "/item/:id" render=build pages=["p1", "p2"]
component App:
  view:
    column:
      for i in [1, 2, 3] key=i:
        text top(nav).url testId="row" opacity=(top(nav).fragment == "dim" ? 0.5 : 1)
        Mark(words=top(nav).fragment)
        Mark(words="still")
      box overflow="hidden" height=20 scrollTop=10:
        text "A box that opens scrolled" height=80
component Mark(words: string):
  view:
    text words testId="mark"
`, '/item/p1',
  async (page, mode) => {
    const opacity = () => page.getByTestId('row')
      .evaluateAll(nodes => nodes.map(node => getComputedStyle(node).opacity));
    expect(await rows(page)).toEqual(['/item/p1', '/item/p1', '/item/p1']);
    if (mode === 'development') return; // Its session does not follow a new fragment.
    await page.evaluate(() => new Promise(done => {
      addEventListener('hashchange', done, {once: true});
      location.hash = 'dim';
    }));
    expect(await opacity()).toEqual(['0.5', '0.5', '0.5']);
    expect(await rows(page)).toEqual(['/item/p1', '/item/p1', '/item/p1']);
    expect(await page.getByTestId('mark').allTextContents())
      .toEqual(['dim', 'still', 'dim', 'still', 'dim', 'still']);
  });

published('components keep their place beside and inside a pointer condition',
  'pointer-places', `type Device = { pointer: string }
component App:
  resource device = exactViewport() as shape Device
  state count = 0
  action next:
    count = count + 1
  view:
    column:
      button "Next" press=next
      text "one" testId="row"
      text "two" testId="row"
      Mark(words="three")
      if device.pointer == "coarse":
        text "Tap"
      else:
        column:
          Mark(words="four")
          text "five" testId="row"
      Mark(words=\`six \${count}\`)
      Frame():
        text "ten" testId="row"
      Frame():
        text "eleven" testId="row"
component Frame:
  slot
  resource device = exactViewport() as shape Device
  view:
    column:
      if device.pointer == "coarse":
        text "Tap"
      else:
        column:
          text "seven" testId="row"
          text "eight" testId="row"
          text "nine" testId="row"
          children
` + mark, '/',
  async page => {
    const shown = count => ['one', 'two', 'three', 'four', 'five', `six ${count}`,
      'seven', 'eight', 'nine', 'ten', 'seven', 'eight', 'nine', 'eleven'];
    expect(await rows(page)).toEqual(shown(0));
    await page.getByRole('button', {name: 'Next'}).click();
    expect(await rows(page)).toEqual(shown(1));
  });

published('a measured list is the only box, and the app places it', 'manual-list', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build

component App:
  state seen = 0
  action follow(url: string):
    nav = go(nav, url)
  action see:
    seen = seen + 1
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        h1 "Home"
        link "Detail" href="/detail"
        button \`Seen \${seen}\` press=see
        list virtualized=true height=200 estimated-item-height=30 scroll-restoration="manual" testId="own":
          for i in range(500) key=i:
            text \`Card \${i}\`
      if top(nav).name == "detail":
        h1 "Detail"
`, '/',
  async page => {
    const place = () => page.getByTestId('own').evaluate(node => node.scrollTop);
    await page.getByTestId('own').evaluate(node => { node.scrollTop = 3000; });
    await page.getByText('Card 0', {exact: true}).waitFor({state: 'detached'});
    await page.getByRole('link', {name: 'Detail'}).click();
    await heading(page, 'Detail');
    await page.goBack();
    await page.getByText('Card 0', {exact: true}).waitFor();
    expect(await place()).toBe(0);
  });

published('a wheel on a box that the app places leaves a waiting feed its place', 'manual-late', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build

component App:
  state ready = false
  action follow(url: string):
    nav = go(nav, url)
  action fill:
    ready = true
  view:
    column height="100%" navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        row overflow-x="auto" width=300 height=60 flex-shrink=0 scroll-restoration="manual" testId="own":
          for i in range(30) key=i:
            text \`Card \${i}\` width=100 flex-shrink=0
        button "Fill" press=fill
        scroll flex=1 min-height=0 testId="feed":
          if ready:
            for i in range(100) key=i:
              text \`Line \${i}\` height=20
      if top(nav).name == "detail":
        link "Home" href="/"
`, '/',
  async page => {
    const own = page.getByTestId('own'), feed = page.getByTestId('feed');
    const fill = () => page.getByRole('button', {name: 'Fill'}).evaluate(node => node.click());
    await fill();
    await page.getByText('Line 99', {exact: true}).waitFor({state: 'attached'});
    await feed.evaluate(node => { node.scrollTop = 400; });
    await page.reload();
    await own.hover();
    await page.mouse.wheel(150, 0);
    await page.waitForFunction(() => document.querySelector('[data-testid=own]').scrollLeft === 150);
    await fill();
    await page.waitForFunction(() => document.querySelector('[data-testid=feed]').scrollTop === 400);
    expect(await own.evaluate(node => node.scrollLeft)).toBe(150);
  });

published('Back puts a box where it was, unless the app places it',
  'manual-place', `routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build

component App:
  state place = 100
  action follow(url: string):
    nav = go(nav, url)
  action first:
    place = 0
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        h1 "Home"
        link "Detail" href="/detail"
        button "First card" press=first
        row overflow-x="auto" width=300 testId="kept":
          for i in range(20) key=i:
            text \`Card \${i}\` width=100 flex-shrink=0
        row overflow-x="auto" width=300 scrollLeft=place scroll-restoration="manual" testId="own":
          for i in range(20) key=i:
            text \`Card \${i}\` width=100 flex-shrink=0
      if top(nav).name == "detail":
        h1 "Detail"
        link "Home" href="/"
`, '/',
  async page => {
    const boxes = ['kept', 'own'].map(id => page.getByTestId(id));
    const places = () => Promise.all(boxes.map(box => box.evaluate(node => node.scrollLeft)));
    for (const box of boxes) await box.evaluate(node => { node.scrollLeft = 500; });
    await page.getByRole('link', {name: 'Detail'}).click();
    await heading(page, 'Detail');
    await page.goBack();
    await heading(page, 'Home');
    await page.waitForFunction(() =>
      document.querySelector('[data-testid=kept]').scrollLeft === 500);
    expect(await places()).toEqual([500, 100]);
    await page.getByRole('button', {name: 'First card'}).click();
    await page.waitForFunction(() =>
      document.querySelector('[data-testid=own]').scrollLeft === 0);
  });
