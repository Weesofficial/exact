import { expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once, rejectionMessage } from './differential.mjs';

const names = (first, count, start = 0) => JSON.stringify(Array.from({ length: count }, (_, i) => `${first}${start + i}`));
// A request route splits the release scripts. Navigation hands the lists to the shared script.
const routes = `routes nav:
  home "/" render=build
  item "/item/:id" render=request
`;
const source = `${routes}
component App:
  state changed = false
  state open = false
  state got = ""
  action change:
    changed = true
  action show:
    open = true
  action pick(value: string):
    got = \`\${got}\${value};\`
  view:
    column:
      link "Home" href="/" testId="home"
      link "Other" href="/item/other" testId="other"
      button "Change" press=change testId="change"
      button "Show" press=show testId="show"
      text got testId="got"
      list virtualized=true height=200 testId="shared":
        for name in (changed ? ${names('b', 1)} : ${names('a', 2)}) key=name:
          button name press=pick(name) testId="shared-row"
      list virtualized=true height=200 testId="long":
        for name in (changed ? ${names('r', 41)} : ${names('r', 40)}) key=name:
          text name height=40 testId="long-row"
      if top(nav).name == "item":
        text top(nav).params.id testId="id"
        list virtualized=true height=200 testId="late":
          for name in (open ? ["c", "d"] : []) key=name:
            column:
              text name testId="late-row"
              input aria-label=name testId=\`late-\${name}\`
`;

const list = (items, child = 'text name height=40 testId="long-row"', grouped = false) => {
  const rows = `      list virtualized=true height=200 testId="long":
        for name in ${items} key=name:
          ${child}`;
  return `${routes}
component App:
  view:
    column:
      link "Other" href="/item/other" testId="other"
${grouped ? '      for group in ["first", "second"] key=group:\n' + rows.replace(/^/gm, '  ') : rows}
      if top(nav).name == "item":
        text top(nav).params.id testId="id"
`;
};

const fixed = list(names('r', 40)) + `        row role="tablist":
          button "One" role="tab"
          button "Two" role="tab"
        list listStyle="inset-grouped" testId="settings":
          section:
            row:
              text "Settings"
`;
const filtered = `(top(nav).name == "item" ? ${names('r', 8, 32)} : ${names('r', 40)})`;
const editor = `row height=40:
            text name testId="long-row"
            input aria-label=name`;
const focus = once(list(filtered, editor + ' focus=record'), '  view:', `  state count = 0
  action record:
    count = count + 1
  view:`) + `        button "Destination" focus=record press=record
        text count testId="count"
`;
const events = `${routes}
component App:
  state starts = 0
  state ends = 0
  state offset = 0
  state visible = 0
  state more = false
  action prepend:
    more = true
  action start:
    starts = starts + 1
  action end:
    ends = ends + 1
  action moved(x: number, y: number, e: ScrollEvent):
    offset = y
  action seen(name: string, e: IntersectionObserverEntry):
    if name == "r7" && e.isIntersecting:
      visible = visible + 1
  view:
    column:
      link "Other" href="/item/other" testId="other"
      text \`\${starts}/\${ends}/\${offset}/\${visible}\` testId="report"
      button "Prepend" press=prepend
      list virtualized=true height=200 testId="long" scroll=moved reachstart=start reachend=end:
        for name in (more ? ${names('r', 41)} : ${names('r', 40, 1)}) key=name:
          text name height=40 testId="long-row" intersect=seen(name)
      if top(nav).name == "item":
        text top(nav).params.id testId="id"
`;

export function registerSplitLists({ cli, root, frames, browser }) {
  const visit = async (files, path, act, html = files) => {
    const page = await browser().newPage({ viewport: { width: 420, height: 800 } }), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    try {
      await page.route('**/*', route => {
        const { pathname } = new URL(route.request().url());
        if (pathname.startsWith('/regions/')) return route.fulfill({ contentType: 'text/javascript', body: files(pathname.slice(1)) });
        return route.fulfill({ contentType: 'text/html', body: html(pathname === '/' ? 'index.html' : 'routes/1.html') });
      });
      await page.goto('https://window.example' + path);
      const rows = async list => {
        await frames(page);
        return page.getByTestId(list + '-row').allTextContents();
      };
      const scroll = top => page.getByTestId('long').first().evaluate((list, top) => { list.scrollTop = top; }, top);
      const whole = async (last, note) => {
        await scroll(0);
        expect((await rows('long')).slice(0, 5), note).toEqual(['r0', 'r1', 'r2', 'r3', 'r4']);
        await scroll(1e6);
        const end = await rows('long');
        expect(end.at(-1), note).toBe(last);
        expect(new Set(end).size, note + ': each row is mounted once').toBe(end.length);
        await scroll(0);
      };
      const navigate = async () => {
        await page.getByTestId('other').click();
        await page.getByTestId('id').filter({ hasText: 'other' }).waitFor();
      };
      await act({ page, rows, scroll, whole, navigate });
      expect(errors).toEqual([]);
    } finally { await page.close(); }
  };

  const journey = item => async ({ page, rows, whole, navigate }) => {
    expect(await rows('shared'), 'the first script adopts the published rows').toEqual(['a0', 'a1']);
    await whole('r39', 'first script');
    await page.getByTestId('shared-row').first().click();
    expect(await page.getByTestId('got').textContent(), 'an adopted row answers a press').toBe('a0;');
    await page.getByTestId('change').click();
    expect(await rows('shared'), 'a change removes the published rows').toEqual(['b0']);
    if (item) {
      expect(await rows('late')).toEqual([]);
      await page.getByTestId('show').click();
      expect(await rows('late')).toEqual(['c', 'd']);
      await page.getByTestId('late-d').fill('typed');
    }
    await navigate();
    expect(await rows('shared'), 'the next script adopts the rows of the first').toEqual(['b0']);
    await page.getByTestId('shared-row').click();
    expect(await page.getByTestId('got').textContent()).toBe('a0;b0;');
    if (item) {
      expect(await rows('late'), 'the next script adopts a list published empty').toEqual(['c', 'd']);
      expect(await page.getByTestId('late-d').inputValue(), 'an adopted row keeps its text').toBe('typed');
    }
    await whole('r40', 'next script');
    await page.getByTestId('home').click();
    await page.getByTestId('id').waitFor({ state: 'detached' });
    expect(await rows('shared')).toEqual(['b0']);
  };

  const publish = async (contract, mode, check) => {
    const app = mkdtempSync(join(tmpdir(), 'list-window-split-')), out = join(app, 'site');
    try {
      writeFileSync(join(app, 'app.json'), JSON.stringify({ app: { id: 'com.example.lists', name: 'Lists' } }));
      writeFileSync(join(app, 'app.contract'), contract);
      const built = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', out, '--json', ...(mode === 'development' ? ['--dev'] : [])], { cwd: root });
      expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
      if (mode === 'release') expect(JSON.parse(built.stdout.toString()).result.regions.continuation).toBeString();
      await check(file => readFileSync(join(out, file), 'utf8'));
    } finally { rmSync(app, { recursive: true, force: true }); }
  };

  test('release scripts of a split site scroll a list with fixed data', () =>
    publish(fixed, 'release', read => visit(read, '/', async ({ page, rows, whole, navigate }) => {
      expect(await rows('long')).not.toContain('r39');
      const port = await page.getByTestId('long').elementHandle();
      await whole('r39', 'first script');
      await navigate();
      expect(await port.evaluate(node => node.isConnected)).toBe(true);
      await whole('r39', 'next script');
      await page.getByRole('tab', { name: 'One' }).press('ArrowRight');
      expect(await page.evaluate(() => document.activeElement.textContent)).toBe('Two');
      const settings = page.getByTestId('settings');
      expect(await settings.evaluate(node => getComputedStyle(node).getPropertyValue('--exact-background'))).not.toBe('');
    })), 60000);

  for (const [kind, contract] of [
    ['plain', list(filtered, editor)],
    ['with a symbol', list(filtered, editor + '\n            image "symbol:star" alt=""')],
    ['inside a keyed group', list(filtered, editor, true)],
  ]) test(`a split site keeps a scrolled draft (${kind}) when navigation filters the list`, () =>
    publish(contract, 'release', read => visit(read, '/', async ({ page, scroll, navigate }) => {
      const list = page.getByTestId('long').first();
      const original = await list.elementHandle();
      await scroll(1e6);
      await frames(page);
      expect(await list.getByTestId('long-row').last().textContent()).toBe('r39');
      const field = list.getByLabel('r38');
      await field.fill('typed');
      const input = await field.elementHandle();
      await navigate();
      await frames(page);
      expect(await list.getByTestId('long-row').first().textContent()).toBe('r32');
      expect(await list.evaluate((node, old) => node === old, original)).toBe(true);
      expect(await field.evaluate((node, old) => node === old, input)).toBe(true);
      expect(await field.inputValue()).toBe('typed');
    })), 60000);

  test('a split site keeps row focus handlers when the destination adds a second handler', () =>
    publish(focus, 'release', read => visit(read, '/', async ({ page, scroll, navigate }) => {
      await scroll(1e6);
      const field = page.getByLabel('r38');
      await field.focus();
      await navigate();
      expect(await page.getByTestId('count').textContent()).toBe('1');
      await field.focus();
      expect(await page.getByTestId('count').textContent()).toBe('2');
    })), 60000);

  test('a split site keeps edge, scroll and intersection events on a shared list', () =>
    publish(events, 'release', read => visit(read, '/', async ({ page, scroll, navigate }) => {
      const report = async () => {
        await frames(page);
        return page.getByTestId('report').textContent();
      };
      expect(await report()).toBe('1/0/0/0');
      const row = await page.getByText('r7', { exact: true }).elementHandle();
      await navigate();
      expect(await report()).toBe('1/0/0/0');
      await scroll(100);
      expect(await report()).toBe('1/0/100/1');
      expect(await row.evaluate(node => node.isConnected)).toBe(true);
      await scroll(1e6);
      expect(await report()).toBe('1/1/1400/1');
      await scroll(0);
      expect(await report()).toBe('1/1/0/1');
      await page.getByText('Prepend').click();
      expect(await report()).toBe('2/1/0/1');
    })), 60000);

  test('a split site leaves a complete fixed list script-free', async () => {
    for (const count of [0, 6]) {
      const short = list(`range(${count})`, 'text `r${name}` height=40 testId="long-row"');
      await publish(short, 'release', read => {
        const html = read('index.html');
        expect(html.match(/data-testid="long-row"/g) ?? []).toHaveLength(count);
        expect(html.match(/role="listitem"/g) ?? []).toHaveLength(count);
        expect(html.includes('<script')).toBe(false);
      });
    }
  }, 60000);

  test('a split site completes a list taller than the published snapshot', () =>
    publish(once(list(names('r', 40)), 'height=200', 'height=1600'), 'release', read =>
      visit(read, '/', async ({ rows }) => {
        expect(await rows('long')).toEqual(JSON.parse(names('r', 40)));
      })), 60000);

  for (const mode of ['release', 'development']) test(`${mode} scripts of a split site share each virtualized list`, () =>
    publish(source, mode, async read => {
      await visit(read, '/item/first', journey(true));
      await visit(read, '/', journey(false));
      if (mode === 'development') return;
      const listening = file => once(read(file), 'hidden=true;windowDropTree(r);', 'hidden=true;');
      expect(await rejectionMessage(visit(read, '/item/first', journey(true), listening)))
        .toMatch('next script: each row is mounted once');
    }), 60000);
}
