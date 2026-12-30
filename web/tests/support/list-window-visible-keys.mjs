import { expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../../tools/browser/launch.mjs';
import { once, rejectionMessage } from './differential.mjs';

const shape = key => `type Port = { visibleKeys: ${key}[] }
type Seen = { scroll: Port? }
`;
const status = '  derive shown = match seen.scroll { case some(p) => p.visibleKeys.join(","), case none => "none" }\n';
/** Rows of 40 px in a port of 120. */
const words = (threshold, virtual = 'estimated-item-height=40', first = 'range(60).map(n => `w${n}`)') => `${shape('string')}component App
  state words: string[] = ${first}
  state tall = 0
  state port = 120
  state clip = 400
  state there = true
  resource seen = exactGeometry("words"${threshold}) as shape Seen
${status}  action swap
    words = words.map(w => w == "w1" ? "w100" : w)
  action flip
    words = words.map(w => w == "w0" ? "w1" : w == "w1" ? "w0" : w)
  action drop
    words = words.filter(w => w != "w0")
  action grow
    tall = 80
  action flatten
    tall = -40
  action shorten
    port = 60
  action cover
    clip = 80
  action clear
    words = []
  action fill
    words = ["a", "b"]
  action leave
    there = false
  view
    column width=390
      text shown testId="status"
${['swap', 'flip', 'drop', 'grow', 'flatten', 'shorten', 'cover', 'clear', 'fill', 'leave'].map(name => `      button "${name}" press=${name} testId="${name}"\n`).join('')}      column testId="outer" width=390 height=clip overflow="hidden"
        if there
          list listStyle="none" id="words" testId="words" virtualized=true ${virtual} height=port overflow-y="auto" width=200
            for w in words key=w
              row height=(w == "w0" ? 40 + tall : 40) overflow="hidden" width=200 testId="word"
                text w
`;
/** Rows whose elements the list uses again for other rows. */
const records = `type Item = { id: number, title: string }
${shape('number')}component App
  state items: Item[] = range(60).map(n => Item(id=n, title="Row"))
  resource seen = exactGeometry("words", threshold=0.5) as shape Seen
${status}  view
    column width=390
      text shown testId="status"
      list listStyle="none" id="words" testId="words" virtualized=true estimated-item-height=40 height=120 overflow-y="auto"
        for item in items key=item.id
          column height=40
            text item.title
`;
/** Two lists swap a computed id, so the compiler cannot compare their keys with `kind`. */
const swapped = kind => `type Row = { n: number, s: string }
${shape(kind)}component App
  state first = "seen"
  state second = "other"
  state rows: Row[] = range(60).map(n => Row(n=n, s=\`w\${n}\`))
  resource seen = exactGeometry("seen", threshold=0.5) as shape Seen
${status.replace('p.visibleKeys', 'p.visibleKeys.map(k => `<${k}>`)')}  action swap
    first = first == "seen" ? "other" : "seen"
    second = second == "seen" ? "other" : "seen"
  view
    column width=390
      text shown testId="status"
      button "swap" press=swap testId="swap"
${[['first', 's'], ['second', 'n']].map(([id, key]) => `      list listStyle="none" id=${id} testId="${id}" virtualized=true estimated-item-height=40 height=120 overflow-y="auto"
        for r in rows key=r.${key}
          row height=40
            text r.s
`).join('')}`;
/** The list is in a page of an outlet, which puts its visit after the `id`. A thread can cover another. */
const routed = `${shape('string')}routes nav:
  home "/" Home render=build
  thread "/thread/:id" Thread
component App
  view
    main navigationKey=\`\${top(nav).id}\` width="100%" height="100%"
      outlet
component Home
  view
    link "Open" href="/thread/a" testId="open"
component Thread
  props
    id: string
  resource seen = exactGeometry("words", threshold=0.5) as shape Seen
${status}  view
    column position="absolute" inset=0
      text shown testId="status"
      link "Next" href="/thread/b" testId="next"
      list listStyle="none" id="words" testId="words" virtualized=true estimated-item-height=40 height=120 overflow-y="auto"
        for n in range(60) key=\`\${id}\${n}\`
          row height=40 testId="word"
            text \`\${id}\${n}\`
`;
/** The first turn divides by zero in a window of 420 px, so the page keeps its published rows. */
const refused = words('').replace(' as shape Seen\n', ` as shape Seen
  resource view = exactViewport() as shape View
  derive ratio = 1 / (view.width - 420)
`).replace('      text shown', `      if view.width > 500
        text "wide"
      text \`\${ratio}\`
      text shown`).replace('type Seen', 'type View = { width: number, height: number }\ntype Seen');

/** Every answer is waited for: the browser reports what shows a frame after the layout. */
async function drive(browser, html, act) {
  const page = await browser.newPage({ viewport: { width: 420, height: 900 } }), errors = [];
  const warnings = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => { if (message.type() === 'warning') warnings.push(message.text()); });
  try {
    await page.route('**/*', route => route.fulfill({ contentType: 'text/html', body: html }));
    await page.goto('https://window.example/');
    const settle = () => page.evaluate(() => new Promise(done => {
      let frames = 8;
      const next = () => frames-- ? requestAnimationFrame(next) : done();
      next();
    }));
    const shows = async (keys, note) => {
      await settle();
      expect(await page.getByTestId('status').textContent(), note).toBe(keys);
    };
    // What shows by the boxes of the rows, for an offset that the browser chooses.
    const agrees = async note => {
      await settle();
      const keys = await page.getByTestId('words').evaluate(list => {
        const port = list.getBoundingClientRect();
        return [...list.querySelectorAll('[data-testid=word]')].filter(row => {
          const { top, bottom, height } = row.getBoundingClientRect();
          return Math.min(bottom, port.bottom) - Math.max(top, port.top) >= height / 2;
        }).map(row => row.textContent).join(',');
      });
      expect(keys, note).not.toBe('');
      await shows(keys, note);
    };
    await act({
      page, shows, agrees, warnings,
      resize: width => page.setViewportSize({ width, height: 900 }),
      press: name => page.getByTestId(name).click(),
      scroll: top => page.getByTestId('words').evaluate((list, top) => { list.scrollTop = top; }, top),
    });
    expect(errors, 'page errors').toEqual([]);
  } finally { await page.close(); }
}

const half = async ({ shows, agrees, scroll }) => {
  await shows('w0,w1,w2', 'the first rows');
  await scroll(20);
  await shows('w0,w1,w2,w3', '20 of 40 pixels');
  await scroll(21);
  await shows('w1,w2,w3', '19 of 40 pixels');
  await scroll(1000);
  await agrees('rows that the scroll mounts');
  await scroll(0);
  await shows('w0,w1,w2', 'rows that come back');
};
const edits = async ({ shows, press }) => {
  await press('swap');
  await shows('w0,w100,w2', 'another row behind the same first row');
  await press('grow');
  await shows('w0', 'the first row fills the port');
  await press('drop');
  await shows('w100,w2,w3', 'the first row is gone');
  await press('shorten');
  await shows('w100,w2', '20 of 40 pixels of a shorter port');
  await press('clear');
  await shows('', 'a list without rows');
  await press('leave');
  await shows('none', 'no list');
};
const order = async ({ shows, press }) => {
  await press('flip');
  await shows('w1,w0,w2', 'the order of the list');
  await press('cover');
  await shows('w1,w0', 'an outer box cuts the third row');
};
const above = async ({ agrees, shows, press, scroll }) => {
  await scroll(80);
  await shows('w2,w3,w4');
  await press('grow');
  await agrees('a first row that wraps to 80 pixels more');
};
const touching = async ({ shows, press, scroll }) => {
  await shows('w0,w1,w2', 'a row that only touches the edge does not show');
  await scroll(1);
  await shows('w0,w1,w2,w3', 'one pixel shows');
  await scroll(0);
  await press('flatten');
  await shows('w1,w2,w3', 'a row without height');
};

const empty = async ({ shows, press }) => {
  await shows('', 'laid out without rows');
  await press('fill');
  await shows('a,b', 'the first rows');
};
const later = async ({ shows, resize, scroll }) => {
  await shows('none', 'no turn was accepted');
  await resize(430);
  await shows('w0,w1,w2', 'the first accepted turn');
  await scroll(40);
  await shows('w1,w2,w3', 'a scroll after it');
};
const reuse = async ({ shows, scroll }) => {
  await shows('0,1,2', 'number keys');
  await scroll(400);
  await shows('10,11,12', 'elements that other rows used');
};

const pairs = {
  string: ['<w0>,<w1>,<w2>', ''],
  number: ['', '<0>,<1>,<2>'],
};
const mismatch = (kind, mode) => async ({ shows, press, warnings }) => {
  const said = [];
  for (const turn of [0, 1, 0, 1]) {
    await shows(pairs[kind][turn], `${kind} keys of the ${['first', 'second'][turn]} list`);
    said.push(warnings.length);
    await press('swap');
  }
  const wrong = mode === 'development' ? 1 : 0;
  expect(said, 'one warning, once the other keys arrive').toEqual(kind === 'string' ? [0, wrong, wrong, wrong] : [wrong, wrong, wrong, wrong]);
  for (const text of warnings) {
    expect(text).toContain(`\`visibleKeys\` is declared \`${kind}[]\``);
    expect(text).toContain('the list "seen" have keys of another type');
  }
};

/** A covered page stays in the document, so the status and the list of the open one come last. */
const visits = async page => {
  const status = keys => page.waitForFunction(keys =>
    [...document.querySelectorAll('[data-testid=status]')].at(-1)?.textContent === keys, keys, { timeout: 5000 });
  await page.getByTestId('open').click();
  await status('a0,a1,a2');
  await page.getByTestId('words').evaluate(list => { list.scrollTop = 80; });
  await status('a2,a3,a4');
  await page.getByTestId('next').click();
  await status('b0,b1,b2');
  await page.goBack();
  await status('a2,a3,a4');
};

export function registerVisibleKeys({ cli, engine }) {
  test('a virtualized list reports the keys of the rows that show', async () => {
    const work = mkdtempSync(join(tmpdir(), 'list-visible-'));
    const browser = await suiteBrowser(engine);
    try {
      writeFileSync(join(work, 'app.json'), JSON.stringify({ app: { id: 'test.visible', name: 'Visible' } }));
      const build = async (source, mode) => {
        const out = mkdtempSync(join(work, 'out-')) + '/site';
        writeFileSync(join(work, 'app.contract'), source);
        const args = [cli, '--static-web', 'build', work, '--out', out, '--json'];
        if (mode === 'development') args.push('--dev');
        const result = Bun.spawnSync(args);
        expect(result.exitCode, String(result.stdout) + String(result.stderr)).toBe(0);
        return await Bun.file(join(out, 'index.html')).text();
      };
      let page, any, reused, held, other;
      for (const mode of ['release', 'development']) {
        page = await build(words(', threshold=0.5'), mode);
        const plain = await build(words(', threshold=0.5', ''), mode);
        any = await build(words(''), mode);
        reused = await build(records, mode);
        expect(reused).toContain('windowTakePool');
        await Promise.all([half, edits, order, above].flatMap(act => [page, plain].map(html => drive(browser, html, act))));
        await drive(browser, any, touching);
        await drive(browser, await build(words('', undefined, '[]'), mode), empty);
        await drive(browser, reused, reuse);
        for (const kind of ['string', 'number']) {
          other = await build(swapped(kind), mode);
          await drive(browser, other, mismatch(kind, mode));
        }
        await drive(browser, await build(routed, mode), ({ page }) => visits(page));
        held = await build(refused, mode);
        expect(held).toContain('restoringWindow');
        await drive(browser, held, later);
      }
      const seeds = [
        [page, '{threshold:least}', '{threshold:0}', half, '20 of 40 pixels'],
        [reused, 'if(rows.get(row)===key)continue;', 'if(rows.has(row))continue;', reuse, 'elements that other rows used'],
        [any, 'if(empty===flat.has(target))continue;', 'continue;', touching, 'a row without height'],
        [held, "rail?.dataset.k==='window-rail'?rail:node", 'node', later, 'the first accepted turn'],
        [other, 'typeof key===kind', 'true', mismatch('number', 'development'), 'number keys of the first list'],
        [page, 'order.filter(row=>shown.has(row))', '[...shown]', order, 'the order of the list'],
      ];
      await Promise.all(seeds.map(async ([html, text, replacement, act, refusal]) =>
        expect(await rejectionMessage(drive(browser, once(html, text, replacement), act)), text).toMatch(refusal)));
    } finally {
      await browser.close();
      rmSync(work, { recursive: true, force: true });
    }
  }, 120000);
}
