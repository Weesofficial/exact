// A virtualized list that opens at its end and keeps a reader there (LLP 1172.002.001).
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { tool } from '../../tools/browser/paths.mjs';

const root = resolve(import.meta.dir, '../..');
const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
const cli = process.env.EXACT_LIST_WINDOW_CLI ?? tool(root, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
const both = 'scroll-start="end" scrollFollowEnd=true';
// A row keeps its height when older rows arrive before it.
const measured = 'height=((i + first + 300) % 3 == 0 ? 64 : ((i + first + 300) % 3 == 1 ? 40 : 96))';
const fixed = 'height=50';
const thread = (policy, row, count, list = '') => `routes nav:
  thread "/"
  detail "/detail"

component App:
  state first = 0
  state next = ${count}
  state port = 400
  state tall = 0
  state hidden = false
  action send:
    next = next + 1
  action older:
    first = first - 20
  action shrink:
    port = 250
  action forget:
    first = next - 3
  action load:
    next = 60
  action grow:
    tall = 60
  action hide:
    hidden = !hidden
  action find:
    next = next + 1
    scrollIntoView("thread", 20, block="start", behavior="smooth")
  action latest:
    scrollIntoView("thread", next, block="end")
    next = next + 1
  view:
    main navigationKey=\`\${top(nav).id}\` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=\`\${e.id}\` position="absolute" inset=0:
          row height=40 gap=4:
            button "Send" press=send testId="send"
            button "Older" press=older testId="older"
            button "Shrink" press=shrink testId="shrink"
            button "Forget" press=forget testId="forget"
            button "Load" press=load testId="load"
            button "Grow" press=grow testId="grow"
            button "Hide" press=hide testId="hide"
            button "Find" press=find testId="find"
            button "Latest" press=latest testId="latest"
            link href="/detail" testId="open":
              text "Open"
            link href="/" testId="again":
              text "Again"
          if e.name == "detail":
            text "Detail" testId="detail"
          else:
            list id="thread" virtualized=true listStyle="none" estimated-item-height=50 height=port ${policy} ${list} testId="list":
              for i in range(next - first) key=i + first:
                view ${row} testId=\`row-\${i + first}\`:
                  text \`Message \${i + first}\`
`;
// Row 52 is the one above a reader who is 30 pixels from the end.
const growing = measured.slice(0, -1) + ' + (i + first == 52 ? tall : 0))';
const apps = {
  born: thread(both, measured, 60).replace('          else:', '          elif hidden:'),
  growing: thread(both, growing, 60),
  hiding: thread(both, measured, 60).replace(/^ {12}list[^]*/m, list =>
    '            column display=(hidden ? "none" : "flex"):\n' + list.replace(/^ +/gm, '$&  ')),
  measured: thread(both, measured, 60),
  fixed: thread(both, fixed, 60),
  padded: thread(both, measured, 60, 'padding-top=12 padding-bottom=20'),
  short: thread(both, measured, 3),
  start: thread('scroll-start="end"', measured, 60),
  follow: thread('scrollFollowEnd=true', measured, 60),
  'follow-short': thread('scrollFollowEnd=true', measured, 3),
  // A column gives this list its height, and a reply gives it its rows.
  late: thread('scroll-start="end"', measured, 0).replace('height=port', 'flex=1 min-height=0'),
};
// The field under the list grows with its text.
apps.composer = apps.measured.replace('height=port', 'flex=1 min-height=0') +
  '          textarea aria-label="Message" rows=1 field-sizing="content" max-height=144 testId="field"\n';
let work, browser, server;
const pages = new Map();

function build(name, mode) {
  const key = name + '-' + mode;
  if (pages.has(key)) return pages.get(key);
  const app = join(work, key), out = join(app, 'out');
  mkdirSync(app);
  writeFileSync(join(app, 'app.contract'), apps[name]);
  writeFileSync(join(app, 'app.json'), '{"app":{"name":"Thread","id":"org.example.thread"}}');
  const args = [cli, '--static-web', 'build', app, '--out', out, '--json'];
  if (mode === 'development') args.push('--dev');
  const result = Bun.spawnSync(args, { cwd: root });
  expect(result.exitCode, key + result.stdout + result.stderr).toBe(0);
  pages.set(key, ['', 'detail'].map(route => readFileSync(join(out, route, 'index.html'), 'utf8')));
  return pages.get(key);
}

beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), 'list-end-'));
  browser = await suiteBrowser(engine);
  server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
    const key = req.headers.get('cookie')?.match(/(?:^|; )app=([^;]+)/)?.[1];
    const detail = new URL(req.url).pathname === '/detail';
    return new Response(pages.get(key)?.[Number(detail)], { headers: { 'content-type': 'text/html' } });
  } });
}, 120000);
afterAll(async () => {
  await browser?.close();
  server?.stop(true);
  if (work) rmSync(work, { recursive: true, force: true });
});

/** The rows on screen and the distances in CSS pixels that a reader sees. */
const visitAgain = async page => {
  await page.getByTestId('open').click();
  await page.getByTestId('detail').waitFor();
  await page.locator('[data-testid=again]:visible').last().click();
  await frames(page);
};
const read = page => page.evaluate(() => window.readThread());
const frames = page => page.evaluate(() => new Promise(done => {
  let n = 6;
  const step = () => n-- ? requestAnimationFrame(step) : done();
  step();
}));
const press = async (page, id) => { await page.evaluate(id => document.querySelector(`[data-testid=${id}]`).click(), id); await frames(page); };
const scrollTo = async (page, y) => { await page.evaluate(y => { document.querySelector('[data-testid=list]').scrollTop = y; }, y); await frames(page); };

function probe() {
  window.readThread = () => {
    const list = document.querySelector('[data-testid=list]');
    if (!list) return null;
    const port = list.getBoundingClientRect();
    const rows = Array.from(list.querySelectorAll('[data-testid^=row-]'), node => {
      const { top, bottom } = node.getBoundingClientRect();
      return { key: Number(node.dataset.testid.slice(4)), top: top - port.top, bottom: port.bottom - bottom };
    }).filter(row => row.top < port.height && row.bottom < port.height);
    return { rows, y: list.scrollTop, left: list.scrollHeight - list.clientHeight - list.scrollTop };
  };
  window.seen = [];
  // A message posted from a frame callback arrives after that frame is on screen.
  const { port1, port2 } = new MessageChannel();
  port1.onmessage = () => {
    const now = window.readThread();
    if (now?.rows.length) window.seen.push(now);
    next();
  };
  const next = () => requestAnimationFrame(() => port2.postMessage(0));
  next();
}
async function open(name, mode, run) {
  build(name, mode);
  const page = await browser.newPage({ viewport: { width: 420, height: 600 } });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    await page.addInitScript(probe);
    await page.context().addCookies([{ name: 'app', value: name + '-' + mode, url: server.url.href }]);
    await page.goto(server.url.href);
    await frames(page);
    await run(page);
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
  }
}
const atEnd = (now, key, gap = 0) => {
  expect(now.rows.at(-1).key).toBe(key);
  expect(Math.abs(now.rows.at(-1).bottom - gap), 'the last row ends the list').toBeLessThanOrEqual(1);
};
const place = (now, key) => now.rows.find(row => row.key === key)?.top;

for (const mode of ['release', 'development']) for (const name of ['measured', 'fixed', 'padded']) {
  const gap = name === 'padded' ? 20 : 0;
  const about = `${name} ${mode}: `;
  test(about + 'the first rows shown are the last of the list', () => open(name, mode, async page => {
    atEnd(await read(page), 59, gap);
    const seen = await page.evaluate(() => window.seen);
    expect(seen.length).toBeGreaterThan(0);
    const away = seen.filter(({ left, rows }) => left > 1 || rows.at(-1).key !== 59);
    expect(away.map(({ y, left }) => [y, left]), 'frames away from the end').toEqual([]);
  }));
  test(about + 'a reader at the end follows new rows and a smaller list', () => open(name, mode, async page => {
    for (const key of [60, 61, 62]) {
      await press(page, 'send');
      atEnd(await read(page), key, gap);
    }
    await press(page, 'shrink');
    atEnd(await read(page), 62, gap);
  }));
  test(about + 'a reader above the end keeps their place until they return', () => open(name, mode, async page => {
    await scrollTo(page, (await read(page)).y - 300);
    const before = await read(page), { key, top } = before.rows[1];
    expect(before.left).toBeGreaterThan(200);
    for (const action of ['send', 'older', 'send', 'older']) {
      await press(page, action);
      expect(Math.abs(place(await read(page), key) - top), `row ${key} after ${action}`).toBeLessThanOrEqual(1);
    }
    await scrollTo(page, 1e6);
    await press(page, 'send');
    atEnd(await read(page), 62, gap);
  }));
}

test('a reader at the end stays there while a field under the list grows with its text', () => open('composer', 'release', async page => {
  const field = page.getByTestId('field'), heights = [];
  // `fill` replaces the whole text, as a paste over a selection does.
  for (const lines of [1, 6, 3, 9]) {
    await field.fill('line\n'.repeat(lines - 1) + 'line');
    await frames(page);
    atEnd(await read(page), 59);
    heights.push((await field.boundingBox()).height);
  }
  expect(heights[1]).toBeGreaterThan(heights[0]);
  await scrollTo(page, (await read(page)).y - 300);
  const { key, top } = (await read(page)).rows[1];
  await field.fill('line');
  await frames(page);
  expect(Math.abs(place(await read(page), key) - top), 'a reader above the end').toBeLessThanOrEqual(1);
}));

test('a slow scroll up is never pulled back while rows arrive', () => open('measured', 'release', async page => {
  await page.mouse.move(200, 300);
  await page.evaluate(() => { window.seen.length = 0; });
  for (let i = 0; i < 24; i++) {
    await page.mouse.wheel(0, i < 8 ? -1 : -9);
    if (i % 4 === 3) await page.evaluate(() => document.querySelector('[data-testid=send]').click());
  }
  await frames(page);
  const seen = await page.evaluate(() => window.seen);
  const last = await read(page);
  expect(last.left, 'the reader left the end').toBeGreaterThan(100);
  // A row that is measured above the reader moves the offset, so the rows on screen are compared.
  const from = seen.findIndex(({ left }) => left > 1);
  expect(from).toBeGreaterThanOrEqual(0);
  for (let i = from + 1; i < seen.length; i++) {
    const { key, top } = seen[i - 1].rows[1];
    expect(place(seen[i], key) ?? Infinity, `row ${key} in frame ${i}`).toBeGreaterThanOrEqual(top - 1);
  }
}));

test('a short list starts at the top, and follows once it overflows', async () => {
  for (const name of ['short', 'follow-short']) await open(name, 'release', async page => {
    const { rows, y } = await read(page);
    expect([rows.length, rows[0].top, y], name).toEqual([3, 0, 0]);
    for (let i = 0; i < 6; i++) await press(page, 'send');
    atEnd(await read(page), 8);
  });
  for (const name of ['short', 'follow-short']) for (const again of [false, true]) await open(name, 'release', async page => {
    if (again) await visitAgain(page);
    await press(page, 'load');
    atEnd(await read(page), 59);
  });
});
test('a list that appeared while the reader was away opens at its end on Back', () => open('born', 'release', async page => {
  expect(await read(page)).toBeNull();
  await page.getByTestId('open').click();
  await page.getByTestId('detail').waitFor();
  await press(page, 'hide');
  await page.goBack();
  await frames(page);
  atEnd(await read(page), 59);
}));
test('a list that loses most of its rows follows again only for a reader who was at its end', async () => {
  for (const up of [0, 300]) await open('measured', 'release', async page => {
    if (up) await scrollTo(page, (await read(page)).y - up);
    await press(page, 'forget');
    const { rows, y } = await read(page);
    expect([rows.map(row => row.key), y]).toEqual([[57, 58, 59], 0]);
    for (let i = 0; i < 6; i++) await press(page, 'send');
    if (up) expect((await read(page)).y, 'the browser moved this reader, not the reader').toBe(0);
    else atEnd(await read(page), 65);
  });
});
test('a row that grows above a reader near the end does not pin them', () => open('growing', 'release', async page => {
  await scrollTo(page, (await read(page)).y - 30);
  const { key, top } = (await read(page)).rows[0];
  expect(key).toBe(53);
  for (const id of ['grow', 'send', 'send']) {
    await press(page, id);
    expect(Math.abs(place(await read(page), key) - top), `row ${key} after ${id}`).toBeLessThanOrEqual(1);
  }
}));
test('a list that was hidden is still at its end', () => open('hiding', 'release', async page => {
  for (const id of ['hide', 'send', 'send', 'hide']) await press(page, id);
  atEnd(await read(page), 61);
}));
test('a reveal wins over the end, and one that lands there stays', () => open('fixed', 'release', async page => {
  await press(page, 'latest');
  atEnd(await read(page), 60);
  await press(page, 'send');
  atEnd(await read(page), 61);
  // Another row arrives before the smooth scroll has moved.
  await page.evaluate(() => { for (const id of ['find', 'send']) document.querySelector(`[data-testid=${id}]`).click(); });
  await page.waitForFunction(() => Math.abs(window.readThread().rows.find(row => row.key === 20)?.top) <= 1, null, { timeout: 10000 });
  await press(page, 'send');
  expect(Math.abs(place(await read(page), 20))).toBeLessThanOrEqual(1);
}));
test('scroll-start alone opens at the end and does not follow', () => open('start', 'release', async page => {
  const { rows, left } = await read(page);
  expect(left).toBeLessThanOrEqual(1);
  await press(page, 'send');
  const now = await read(page);
  expect(Math.abs(place(now, rows[1].key) - rows[1].top)).toBeLessThanOrEqual(1);
  expect(now.left).toBeGreaterThan(30);
}));
test('rows that load after the page still open at the end', () => open('late', 'release', async page => {
  expect((await read(page)).rows).toEqual([]);
  await press(page, 'load');
  atEnd(await read(page), 59);
  await scrollTo(page, 0);
  await press(page, 'send');
  expect((await read(page)).y).toBe(0);
}));
test('scrollFollowEnd alone opens at the start and follows from the end', () => open('follow', 'release', async page => {
  expect((await read(page)).y).toBe(0);
  await press(page, 'send');
  expect((await read(page)).y).toBe(0);
  await scrollTo(page, 1e6);
  await press(page, 'send');
  atEnd(await read(page), 61);
}));
test('Back restores the reader’s place, and a new visit opens at the end', () => open('measured', 'release', async page => {
  await scrollTo(page, (await read(page)).y - 500);
  const { key, top } = (await read(page)).rows[1];
  await page.getByTestId('open').click();
  await page.getByTestId('detail').waitFor();
  await page.goBack();
  await frames(page);
  expect(Math.abs(place(await read(page), key) - top)).toBeLessThanOrEqual(1);
  await visitAgain(page);
  atEnd(await read(page), 59);
}));

test('a list that cannot hold its end is refused, and others carry none of its code', () => {
  const app = join(work, 'refused');
  mkdirSync(app);
  writeFileSync(join(app, 'app.json'), '{"app":{"name":"Thread","id":"org.example.thread"}}');
  const check = source => {
    writeFileSync(join(app, 'app.contract'), source);
    const out = join(app, 'out');
    const result = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', out, '--json'], { cwd: root });
    return [result.exitCode, result.stdout.toString() + result.stderr, out];
  };
  const grown = `component App:
  view:
    column:
      list virtualized=true listStyle="none" estimated-item-height=50 display="block" max-height="none" scroll-start="end":
        for i in range(60) key=i:
          view height=50:
            text i.toString()
`;
  const refused = [
    [grown, 'grows with its page'],
    [apps.measured.replace('height=port', 'height=port scroll-snap-type="y mandatory"'), 'draws every row'],
    [apps.measured.replace('scrollFollowEnd=true', 'scrollFollowEnd=(next > 3)'), '`true` or `false`'],
  ];
  for (const [source, why] of refused) {
    const [code, output] = check(source);
    expect(code, why).not.toBe(0);
    expect(output).toContain(why);
  }
  const [code, output, out] = check(apps.measured.replace(both, ''));
  expect(code, output).toBe(0);
  const html = readFileSync(join(out, 'index.html'), 'utf8');
  for (const name of ['windowStay', 'windowHold', '_endVisit']) expect(html).not.toContain(name);
});
