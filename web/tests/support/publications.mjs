import { test, expect } from 'bun:test';
import { countMagentaPixels } from '../routes/covering-descendants.mjs';
import { registerRoutedForms } from './routed-forms.mjs';
import { duoGuest } from './duo-guest.mjs';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { suiteBrowser } from '../../../tools/browser/launch.mjs';
import { decodePng } from '../../../tools/browser/png.mjs';

// Hold the parser before activation. Clearing the field is an edit even
// when it leaves the same text as the original HTML.
async function clearDuringReload(page, url, html) {
  const held = Promise.withResolvers();
  const at = html.lastIndexOf('<script>');
  expect(at).toBeGreaterThan(0);
  const body = html.slice(0, at) + '<script src="/pause.js"></script>' + html.slice(at);
  await page.route(url.href, route => route.fulfill({ contentType: 'text/html', body }));
  await page.route('**/pause.js', async route => {
    await held.promise;
    await route.fulfill({ contentType: 'text/javascript', body: 'document.currentScript.remove()' });
  });
  try {
    await page.reload({ waitUntil: 'commit' });
    const draft = page.getByLabel('Draft');
    await draft.fill('Early edit');
    await draft.clear();
    expect(await page.evaluate(() => document.readyState)).toBe('loading');
  } finally {
    held.resolve();
  }
  await page.waitForLoadState();
}

async function storageChange(page, change) {
  await page.evaluate(() => {
    window.changed = new Promise(resolve => addEventListener('storage', () => resolve(), {once: true}));
  });
  await change();
  await page.evaluate(() => window.changed);
}

export function registerPublications(build, visit, read, cli) {
  registerRoutedForms(build, visit);
  function traceBoot(out) {
    return readFileSync(join(out, 'index.html'), 'utf8')
      .replace('api=_boot(1,iu)', 'window.booted=true;$&');
  }

  function splitPage(fields, home = '') {
    // The paragraphs split the publication. The item links make the home page start lazily.
    const fill = name => Array.from({length: 45}, (_, i) =>
      `        text "${name} paragraph ${i}, long enough for a separate document."`).join('\n');
    return `routes nav:
  home "/"
  item "/item/:id"
  search "/search"
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      if top(nav).name == "home":
        link "Search" href="/search?q=shoes#results"
${home}
${Array.from({length: 12}, (_, i) => `        link "Item ${i}" href="/item/${i}"`).join('\n')}
${fill('Home')}
      if top(nav).name == "item":
        text top(nav).params.id testId="item"
${fill('Item')}
      if top(nav).name == "search":
${fields}
${fill('Search')}
component Field(name: string):
  view:
    column:
      text name
      input aria-label=name
`;
  }

  test('a split page opens with the rows and values selected by its address', async () => {
    const source = splitPage(`        if searchParam(top(nav), "q") == "shoes":
          link "Shoes" href="/item/7"
        else:
          text "No results"
        text fragment(top(nav)) testId="section"
        Field(name="First")
        Field(name="Last")`, '        input type="email" aria-label="Email"');
    const {result, out} = build('split-address', source, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    expect(JSON.parse(result.stdout).result.regions.single_session).toBe(true);
    const search = '/search?q=shoes#results';
    await visit(traceBoot(out), async (page, url) => {
      await page.goto(new URL('/item/7', url).href);
      expect(await read(page, 'item')).toBe('7');
      const checkSearch = async () => {
        expect(page.url()).toBe(new URL(search, url).href);
        expect(await read(page, 'section')).toBe('results');
        expect(await page.locator('a[href="/item/7"]').allTextContents()).toEqual(['Shoes']);
        expect(await page.locator('body').innerText()).not.toContain('No results');
      };
      // A browser can fill a field before the page's script runs.
      await page.addInitScript(() => new MutationObserver((_, seen) => {
        const field = document.querySelector('input');
        if (!field) return;
        seen.disconnect();
        field.value = 'filled';
      }).observe(document, {childList: true, subtree: true}));
      await page.goto(new URL(search, url).href);
      await checkSearch();
      expect(await page.getByRole('textbox', {name: 'First'}).inputValue()).toBe('filled');
      await page.reload();
      await checkSearch();
      await page.goto(url.href);
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      await page.evaluate(() => {
        window.openingDocument = document;
        document.querySelector('input').dispatchEvent(new Event('keydown', {bubbles: true}));
      });
      expect(await page.evaluate(() => window.booted)).toBeUndefined();
      await page.getByRole('link', {name: 'Search'}).click();
      expect(await page.evaluate(() => window.booted)).toBe(true);
      await page.waitForFunction(() => !navigation.transition);
      expect(await page.evaluate(() => window.openingDocument === document)).toBe(true);
      await checkSearch();
      expect(errors).toEqual([]);
    }, path => {
      if (path === '/item/7') return new Response(Bun.file(join(out, 'routes/1.html')));
      if (path === '/search') return new Response(Bun.file(join(out, 'search/index.html')));
      if (path.startsWith('/regions/')) return new Response(Bun.file(join(out, path)));
    });
  });

  test('materials paint alike from a split link and from the address', async () => {
    const source = splitPage(`        column backgroundMaterial=(on ? "glass" : "none") backdrop-filter="blur(4px)" testId="glass":
          text (on ? "On" : "Off")
        column backgroundMaterial="sidebar" backdrop-filter="blur(4px)" testId="bar":
          button press=toggle backgroundMaterial=(on ? "none" : "regular") testId="toggle":
            text "Toggle"
          button press=toggle backgroundMaterial="regular" background-color="#123456" testId="color":
            text "Color"
        column backgroundMaterial=(fixed ? "thin" : "none"):
          text "Fixed"
        text (searchParam(top(nav), "q") == "shoes" ? "Shoes" : "Other")`).replace('component App:\n', `component App:
  state on = false
  state fixed = false
  action toggle:
    on = !on
`);
    const {result, out} = build('split-materials', source, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    const [home, search] = ['index.html', 'search/index.html'].map(file => readFileSync(join(out, file), 'utf8'));
    expect(home).not.toContain('exact-material');
    expect(search).not.toContain('=thin]');
    const clear = ['rgba(0, 0, 0, 0)', 'none'];
    const sidebar = ['rgba(238, 238, 238, 0.7)', 'blur(30px) saturate(1.8)'];
    const regular = 'blur(30px) saturate(1)';
    const color = ['rgb(18, 52, 86)', regular];
    const off = [[clear[0], 'blur(4px)'], sidebar, ['rgba(255, 255, 255, 0.3)', regular], color];
    const on = [['rgba(255, 255, 255, 0.7)', 'blur(20px) saturate(1.5)'], sidebar, clear, color];
    for (const engine of ['chromium', 'firefox', 'webkit']) {
      const host = await suiteBrowser(engine);
      try {
        await visit(home, async (page, url) => {
          const paint = () => page.evaluate(() => ['glass', 'bar', 'toggle', 'color'].map(id => {
            const style = getComputedStyle(document.querySelector(`[data-testid=${id}]`));
            return [style.backgroundColor, style.backdropFilter.replace('saturate(100%)', 'saturate(1)')];
          }));
          for (const link of [false, true]) {
            await page.goto(new URL(link ? '/' : '/search', url).href);
            await page.evaluate(() => { window.openingDocument = document; });
            if (link) await page.getByRole('link', {name: 'Search'}).click();
            for (const [text, expected] of [['Off', off], ['On', on], ['Off', off]]) {
              await page.getByText(text, {exact: true}).waitFor();
              expect(await paint(), `${engine} link=${link} ${text}`).toEqual(expected);
              await page.getByTestId('toggle').click();
            }
            expect(await page.evaluate(() => window.openingDocument === document)).toBe(true);
          }
        }, path => {
          if (path === '/search') return new Response(search, {headers: {'content-type': 'text/html'}});
          if (path.startsWith('/regions/')) return new Response(Bun.file(join(out, path)));
        }, host);
      } finally {
        await host.close();
      }
    }
  });

  test('a progressive blur fades out downward behind sharp content', async () => {
    const stripes = Array.from({length: 40}, (_, i) => `        box width=8 height=200 background-color="${i % 2 ? '#ffffff' : '#000000'}"`).join('\n');
    const {result, out} = build('progressive-blur', `component App:
  state on = true
  action flip:
    on = !on
  view:
    column position="relative" width=320 height=200:
      row:
${stripes}
      row testId="bar" position="absolute" left=0 right=0 top=0 height=80 backgroundMaterial="progressive-blur" progressiveBlurRadius=(on ? 16 : 0):
        button press=flip testId="mark" width=40 height=24 background-color="#ff0000" aria-label="Flip"
        box testId="low" position="absolute" z-index=-2 left=4 top=40 width=24 height=24 background-color="#00ff00"
`, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    const html = readFileSync(join(out, 'index.html'), 'utf8');
    for (const engine of ['chromium', 'firefox', 'webkit']) {
      const host = await suiteBrowser(engine);
      try {
        await visit(html, async (page, url) => {
          await page.goto(url.href);
          const bar = await page.getByTestId('bar').boundingBox();
          // How far black and white stripes differ along one row, right of the button.
          const contrast = async () => {
            const {data, width} = decodePng(await page.screenshot());
            const scale = width / page.viewportSize().width;
            return [4, 20, 40, 60, 76, 79, 90].map(y => {
              const row = Math.round((bar.y + y) * scale) * width;
              const reds = Array.from({length: 200}, (_, i) => data[(row + Math.round((bar.x + 80 + i) * scale)) * 4]);
              return Math.max(...reds) - Math.min(...reds);
            });
          };
          const layer = () => page.getByTestId('bar').evaluate(node => {
            const style = getComputedStyle(node, '::after');
            return [style.backdropFilter, style.maskImage !== 'none', style.zIndex];
          });
          expect(await layer(), engine).toEqual(['blur(16px)', true, '-2147483648']);
          // Firefox and WebKit leave backdrop filters out of their screenshots.
          const painted = engine === 'chromium';
          if (painted) {
            const shown = await contrast();
            expect(shown[0], `${shown}`).toBeLessThan(40);
            expect(shown.every((value, i) => i === 0 || value >= shown[i - 1]), `${shown}`).toBe(true);
            expect(shown[4], `${shown}`).toBeGreaterThan(200);
            expect(shown.slice(5)).toEqual([255, 255]);
          }
          const mark = decodePng(await page.getByTestId('mark').screenshot());
          expect([...mark.data.subarray(0, 3)], engine).toEqual([255, 0, 0]);
          const low = decodePng(await page.getByTestId('low').screenshot());
          expect([...low.data.subarray(0, 3)], engine).toEqual([0, 255, 0]);
          await page.getByTestId('mark').click();
          expect(await layer(), engine).toEqual(['blur(0px)', true, '-2147483648']);
          if (painted) expect(await contrast()).toEqual(Array(7).fill(255));
        }, undefined, host);
      } finally {
        await host.close();
      }
    }
  });

  test('a split page reads a query passed only to a shared component', async () => {
    const source = splitPage(`        Field(name=searchParam(top(nav), "q"))
        Field(name="Last")`);
    const {result, out} = build('split-arguments', source, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    expect(JSON.parse(result.stdout).result.regions.single_session).toBe(true);
    await visit(readFileSync(join(out, 'search/index.html'), 'utf8'), async (page, url) => {
      await page.goto(new URL('/search?q=First', url).href);
      expect(await page.getByRole('textbox', {name: 'First'}).count()).toBe(1);
    });
  });

  test('a split page keeps early edits with their keys when the query reorders fields', async () => {
    const source = splitPage(`        for name in (searchParam(top(nav), "q") == "shoes" ? ["B", "A", "New", "A"] : ["A", "B", "A", "Old"]) key=name:
          Field(name=name)
        for key, i in ["a\\u000c", "a\\u000c"] key=key:
          Field(name=\`control\${i}\`)
        for n in [0.0000001] key=n:
          Field(name="small")`);
    const {result, out} = build('split-keys', source, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    expect(JSON.parse(result.stdout).result.regions.single_session).toBe(true);
    await visit(readFileSync(join(out, 'search/index.html'), 'utf8'), async (page, url) => {
      await page.addInitScript(() => new MutationObserver((_, seen) => {
        if (!document.querySelector('input[aria-label="small"]')) return;
        seen.disconnect();
        document.querySelectorAll('input').forEach((field, i) => {
          field.value = 'draft ' + i;
        });
        const b = document.querySelector('input[aria-label="B"]');
        b.focus();
        b.setSelectionRange(1, 4, 'backward');
      }).observe(document, {childList: true, subtree: true}));
      await page.goto(new URL('/search?q=shoes', url).href);
      expect(await page.locator('input').evaluateAll(fields =>
        fields.map(f => [f.ariaLabel, f.value]))).toEqual([
          ['B', 'draft 1'], ['A', 'draft 0'], ['New', ''], ['A', 'draft 2'],
          ['control0', 'draft 4'], ['control1', 'draft 5'], ['small', 'draft 6'],
        ]);
      expect(await page.getByLabel('B', {exact: true}).evaluate(f =>
        [document.activeElement === f, f.selectionStart, f.selectionEnd, f.selectionDirection]))
        .toEqual([true, 1, 4, 'backward']);
    });
  });

  test('an auto popover dismisses visible and pending tooltips and receives Escape', async () => {
    const source = `component App:
  view:
    column:
      button "Help" aria-describedby="hint"
      text "Learn more" id="hint" role="tooltip" popover="manual"
      text "Saved" id="toast" popover="manual"
      text "Choices" id="menu" popover="auto"
`;
    const {result, out} = build('tooltip-popovers', source, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    await visit(readFileSync(join(out, 'index.html'), 'utf8'), async (page, url) => {
      await page.goto(url.href);
      await page.clock.install();
      await page.clock.pauseAt(new Date(Date.now() + 1000));
      const open = () => page.locator(':popover-open').allTextContents();
      const showMenu = () => page.locator('#menu').evaluate(menu => {
        menu.showPopover();
        return document.getElementById('hint').matches(':popover-open');
      });
      const help = page.getByRole('button', {name:'Help'});
      await help.hover();
      await page.clock.runFor(380);
      const toast = page.locator('#toast');
      await toast.evaluate(node => node.showPopover());
      expect(await open()).toEqual(['Learn more', 'Saved']);
      expect(await showMenu()).toBe(false);
      expect(await open()).toEqual(['Saved', 'Choices']);
      await page.keyboard.press('Escape');
      expect(await open()).toEqual(['Saved']);

      await toast.hover();
      await help.hover();
      await showMenu();
      await page.clock.runFor(380);
      expect(await open()).toEqual(['Saved', 'Choices']);
    });
  });
  test('a draggable column preserves clicks on its button and link', async () => {
    const source = `routes nav:
  home "/" render=build
  details "/details" render=build
  notfound render=build
component App:
  state clicks = 0
  state ends = 0
  state dx = 0
  action down:
    dx = 0
  action move(e: PointerEvent):
    dx = e.offsetX
  action up:
    ends = ends + 1
  action select:
    clicks = clicks + 1
  view:
    column width=160 margin-left=32 pointerdown=down pointermove=move pointerup=up testId="row":
      button "Select" press=select
      link href="/details":
        text "Open details"
      text (clicks.toString() + "/" + ends.toString() + "/" + dx.toString()) testId="counts"
`;
    const {result, out} = build('pointer-links', source, false);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    await visit(readFileSync(join(out, 'index.html'), 'utf8'), async (page, url) => {
      await page.goto(url.href);
      const {x, y} = await page.getByTestId('row').boundingBox();
      await page.mouse.move(x + 20, y + 10);
      await page.mouse.down();
      await page.mouse.move(x + 24, y + 10);
      await page.mouse.up();
      expect(await read(page, 'counts')).toBe('1/1/24');
      await page.mouse.down();
      await page.mouse.move(x + 180, y + 10);
      await page.mouse.up();
      expect(await read(page, 'counts')).toBe('1/2/180');
      await page.mouse.move(x + 159, y + 10);
      await page.mouse.down();
      await page.mouse.move(x + 161, y + 10);
      await page.mouse.up();
      expect(await read(page, 'counts')).toBe('1/3/161');
      await page.getByText('Open details').click();
      expect(new URL(page.url()).pathname).toBe('/details');
    });
  });

  test('a client shell needs a router before startup can adopt form controls', () => {
    const source = `component App:
  state name = ""
  action edit(value: string):
    name = value
  view:
    input aria-label="Name" value=name input=edit
`;
    const config = {app:{id:'dev.exact.form',name:'Form'},web_routes:{client_shell:true}};
    const {result} = build('shell-no-router', source, false, {'app.json':JSON.stringify(config)});
    expect(result.exitCode).toBe(1);
    expect(result.stdout.toString()).toContain('web_routes.client_shell');
  });
  test('a reserved literal cannot be generated for another named route', () => {
    const manifest = {app:{id:'dev.exact.path',name:'Path'},web_routes:{reserved_literals:true,client_shell:true}};
    for (const [name, pattern, arg, valid] of [
      ['literal','/items/:id','"new"',false],
      ['dynamic','/items/:id','code',false],
      ['other','/items/:id','"newer"',true],
      ['disjoint','/items/by-id/:id','code',true],
    ]) {
      const source = `routes nav:
  home "/"
    create "/items/new"
    item "${pattern}"
component App:
  state code = "new"
  action follow(url: string):
    nav = go(nav, url)
  action choose:
    nav = push(nav, path("item", ${arg}))
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      button "Choose" press=choose
      text top(nav).name
`;
      const {result, out} = build('reserved-' + name, source, false, {'app.json':JSON.stringify(manifest)});
      const checked = Bun.spawnSync([cli, 'check', 'web', join(out, '..', 'app.contract'), '--json']);
      if (!valid) expect(checked.stdout.toString()).toContain('[route-unknown]');
      for (const run of [result, checked]) {
        expect(run.exitCode,run.stdout.toString()).toBe(valid ? 0 : 1);
        if (!valid) expect(run.stdout.toString()).toContain('/items/new is reserved for create');
      }
    }
  });
  for (const dev of [false,true]) {
    for (const [name, slots] of [['plain'], ['mixed', { large: {} }], ['named', { draft: {} }]]) {
      test(`changing zoom and reloading a stale tab preserves another tab's ${name} draft (dev=${dev})`, async () => {
        const source = `component App:
  state draft = "" persist
  state large = false persist
  state edits = 0
  action edit(value: string):
    draft = value
    edits = edits + 1
  action zoom:
    large = !large
  view:
    column:
      input value=draft input=edit aria-label="Draft" font-size=(large ? 20 : 16)
      text edits.toString() testId="edits"
      button (large ? "Shrink" : "Enlarge") press=zoom
`;
        const web_settings = slots && { version: 1, slots };
        const manifest = { app: { id: 'dev.exact.notes', name: 'Notes' }, web_settings };
        const { result, out } = build(`draft-${dev}-${name}`, source, dev, {
          'app.json': JSON.stringify(manifest),
        });
        expect(result.exitCode, result.stdout.toString()).toBe(0);
        const html = readFileSync(join(out, 'index.html'), 'utf8');
        for (const engine of ['firefox', 'chromium']) await visit(html, async (page, url) => {
          await page.goto(url.href);
          const draft = page.getByLabel('Draft');
          await draft.fill('First draft');
          const stale = await page.context().newPage();
          // Miss one notification so reload still has to displace a stale form value.
          await stale.addInitScript(() => addEventListener('storage', event => {
            if (event.newValue === '"New revision"') event.stopImmediatePropagation();
          }));
          await stale.goto(url.href);
          expect(await stale.getByLabel('Draft').inputValue()).toBe('First draft');
          await storageChange(stale, () => draft.fill('Live revision'));
          expect(await stale.getByLabel('Draft').inputValue(), engine).toBe('Live revision');
          expect(await read(stale, 'edits'), engine).toBe('0');

          await draft.fill('New revision');
          await page.reload();
          expect(await stale.getByLabel('Draft').inputValue()).toBe('Live revision');
          expect(await draft.inputValue()).toBe('New revision');
          await stale.getByRole('button', { name: 'Enlarge' }).click();
          await stale.reload();
          expect(await stale.getByLabel('Draft').inputValue(), engine).toBe('New revision');
          expect(await read(stale, 'edits'), engine).toBe('0');
          await page.goto(url.href);
          expect(await draft.inputValue(), engine).toBe('New revision');
          expect(await page.getByRole('button', { name: 'Shrink' }).count()).toBe(1);

          if (name === 'named') {
            await clearDuringReload(stale, url, html);
            expect(await read(stale, 'edits'), engine).toBe('1');
            await page.goto(url.href);
            expect(await draft.inputValue(), engine).toBe('');
          }

          const fits = slots?.draft ? 'a'.repeat(16384 - 2) : 'é'.repeat(65536 - 2);
          await draft.fill(fits);
          await draft.fill(fits + 'b');
          const encodings = await draft.evaluate(field => {
            const stringify = JSON.stringify;
            let calls = 0;
            JSON.stringify = (value, ...args) => {
              if (value === field.value) calls++;
              return stringify(value, ...args);
            };
            try { document.querySelector('button').click(); }
            finally { JSON.stringify = stringify; }
            return calls;
          });
          expect(encodings).toBe(0);
          await draft.fill('"' + fits.slice(1));
          if (slots?.draft) await draft.fill('é' + fits.slice(1));
          await page.goto(url.href);
          expect(await draft.inputValue()).toBe(fits);
          expect(await page.getByRole('button', { name: 'Enlarge' }).count()).toBe(1);
        }, undefined, await suiteBrowser(engine));
      }, 30000);
    }
    test(`storage events commit changed origin settings once (dev=${dev})`, async () => {
      const source = `component App:
  state theme = "light" persist
  state tags: string[] = ["none"] persist
  state note = "empty" persist
  action edit:
    note = "mine"
  view:
    column:
      text theme testId="theme"
      text tags.join(",") testId="tags"
      text note testId="note"
      button "Edit" press=edit
`;
      const slots = {theme: {}, tags: {}, note: {scope: 'window'}};
      const manifest = {app: {id: 'dev.exact.notes', name: 'Notes'}, web_settings: {version: 1, slots}};
      const {result, out} = build('storage-' + dev, source, dev, {'app.json': JSON.stringify(manifest)});
      expect(result.exitCode, result.stdout.toString()).toBe(0);
      const prefix = 'exact:settings:dev.exact.notes:1:';
      await visit(readFileSync(join(out, 'index.html'), 'utf8'), async (page, url) => {
        const peer = await page.context().newPage();
        await peer.goto(url.href);
        await peer.evaluate(key => localStorage.setItem(key, '"dark"'), prefix + 'theme');
        await page.goto(url.href);
        expect(await read(page, 'theme')).toBe('dark');

        // A refused window save retries once per accepted turn. It also exposes any echo write.
        await page.evaluate(() => {
          window.writes = [];
          Storage.prototype.setItem = key => {
            writes.push(key);
            throw new DOMException('Full', 'QuotaExceededError');
          };
        });
        await page.getByRole('button', {name: 'Edit'}).click();
        const check = async (theme, tags, turns) => {
          expect(await read(page, 'theme')).toBe(theme);
          expect(await read(page, 'tags')).toBe(tags);
          expect(await read(page, 'note')).toBe('mine');
          expect(await page.evaluate(() => writes)).toEqual(Array(turns).fill(prefix + 'note'));
        };
        const set = (name, raw) => storageChange(page, () =>
          peer.evaluate(([key, raw]) => localStorage.setItem(key, raw), [prefix + name, raw]));
        await set('tags', '["one","two"]');
        await check('dark', 'one,two', 2);
        await set('tags', '[ "one", "two" ]');
        await set('tags', '[123]');
        await set('theme', '{');
        await set('theme', JSON.stringify('é'.repeat(8192)));
        await set('note', '"other"');
        await set('theme:import', '"import"');
        await check('dark', 'one,two', 2);
        await storageChange(page, () => peer.evaluate(key => localStorage.removeItem(key), prefix + 'theme'));
        await check('light', 'one,two', 3);
        // Refuse one render. A retry with the same value must still reach the view.
        await page.getByTestId('theme').evaluate(node => {
          Object.defineProperty(node, 'textContent', {
            configurable: true,
            set() {
              delete this.textContent;
              throw Error('refuse theme');
            },
          });
        });
        await set('theme', '"blue"');
        await check('light', 'one,two', 3);
        await set('theme', ' "blue"');
        await check('blue', 'one,two', 4);
        await page.evaluate(key => {
          sessionStorage[key] = '"tab"';
          dispatchEvent(new StorageEvent('storage', {storageArea: sessionStorage, key, newValue: '"tab"'}));
          dispatchEvent(new StorageEvent('storage', {storageArea: localStorage, key, newValue: '"late"'}));
          dispatchEvent(new StorageEvent('storage', {storageArea: localStorage}));
        }, prefix + 'theme');
        await check('blue', 'one,two', 4);
        await storageChange(page, () => peer.evaluate(() => localStorage.clear()));
        await check('light', 'none', 5);
      });
    });
    test(`declared settings survive publication and import each typed value once (${dev ? 'development' : 'release'})`, async () => {
      const source = `component App:
  state maximum = 2 persist
  state factor = 1 persist
  state selected = "empty" persist
  action choose:
    selected = "one"
    factor = 0.5
  action increase:
    maximum = 3
  view:
    column:
      text maximum.toString() testId="maximum"
      text factor.toString() testId="factor"
      text selected testId="selected"
      button "Choose" press=choose
      button "Increase" press=increase
`;
      const old = 'vfx-editor:renderScale';
      const settings = {
        namespace:'dev.exact.editor', version:1,
        slots:{selected:{scope:'window',from:[{key:'old:selected'}]},maximum:{from:[{key:old,path:['max']}]},factor:{from:[{key:'editor:bad'}, {key:old,path:['factor']}]}}
      };
      const buildPage = (tag, id, config, cosmetic = '') => {
        const manifest = {name:'Editor',app:{id,name:'Editor'},web_settings:config};
        const {result,out} = build(`settings-${dev}-${tag}`, source + cosmetic, dev, {'app.json':JSON.stringify(manifest)});
        expect(result.exitCode,result.stdout.toString()).toBe(0);
        return readFileSync(join(out,'index.html'),'utf8');
      };
      const first=buildPage('first','dev.exact.studio',settings);
      const rebuilt=buildPage('rebuild','dev.exact.studio',settings,'      text "Help"\n');
      const peer=buildPage('peer','dev.exact.game',{...settings,slots:{maximum:{},factor:{}}});
      expect(peer).not.toContain('Object.hasOwn(item');
      const tab = {scope: 'window'};
      const windows = buildPage('windows', 'dev.exact.editor', {
        version: 1, slots: {maximum: tab, factor: tab, selected: tab},
      });
      expect(windows).not.toContain("addEventListener('storage'");
      const unrelated=buildPage('other','dev.exact.other',{version:1,slots:{factor:{}}});
      const pages=new Map([['/other',unrelated],['/game',peer],['/rebuild',rebuilt]]);
      await visit(first, async (page, url) => {
        await page.goto(new URL('/seed',url).href);
        await page.evaluate(old=>{
          localStorage.setItem(old,JSON.stringify({max:1,factor:0.75}));
          localStorage.setItem('editor:bad','{');
          localStorage.setItem('old:selected',JSON.stringify('shared'));
          sessionStorage.setItem('old:selected',JSON.stringify('tab'));
          localStorage.setItem('untouched','sentinel');
        },old);
        await page.goto(url.href);
        expect(await read(page,'maximum')).toBe('1');
        expect(await read(page,'selected')).toBe('tab');
        expect(await read(page,'factor')).toBe('0.75');
        await page.evaluate(old=>localStorage.setItem(old,JSON.stringify({max:9,factor:0.9})),old);
        await page.reload();
        expect(await read(page,'factor')).toBe('0.75');
        const stale=await page.context().newPage();
        await stale.goto(new URL('/game',url).href);
        expect(await read(stale,'factor')).toBe('0.75');
        await page.getByRole('button',{name:'Choose'}).click();
        await stale.getByRole('button',{name:'Increase'}).click();
        await page.reload();
        expect(await read(page,'selected')).toBe('one');
        await stale.goto(url.href);
        expect(await read(stale,'selected')).toBe('empty');
        expect(await stale.evaluate(()=>localStorage.getItem('exact:settings:dev.exact.editor:1:selected'))).toBeNull();
        await stale.addInitScript(()=>Object.defineProperty(window,'sessionStorage',{get(){throw new DOMException('storage unavailable','SecurityError')}}));
        await stale.reload();
        expect(await read(stale,'selected')).toBe('empty');
        await stale.close();
        for (const route of ['/rebuild','/game']) {
          await page.goto(new URL(route,url).href);
          expect(await read(page,'factor')).toBe('0.5');
          expect(await read(page,'maximum')).toBe('3');
        }
        await page.goto(new URL('/other',url).href);
        expect(await read(page,'factor')).toBe('1');
        expect(await page.evaluate(()=>localStorage.getItem('untouched'))).toBe('sentinel');
        await page.evaluate(old=>{
          localStorage.clear();
          localStorage.setItem(old,JSON.stringify({max:'wrong',factor:0.25}));
        },old);
        await page.goto(url.href);
        expect(await read(page,'maximum')).toBe('2');
        expect(await read(page,'factor')).toBe('0.25');
        await page.addInitScript(()=>Object.defineProperty(window,'localStorage',{get(){throw new DOMException('storage unavailable','SecurityError')}}));
        await page.reload();
        expect(await read(page,'factor')).toBe('1');
        await page.getByRole('button',{name:'Choose'}).click();
        expect(await read(page,'factor')).toBe('0.5');
      }, path => path==='/seed' ? new Response('<html></html>',{headers:{'content-type':'text/html'}}) : pages.has(path) ? new Response(pages.get(path),{headers:{'content-type':'text/html'}}) : undefined);
    });
    test(`a client shell keeps the visit through hash and query edits (dev=${dev})`, async () => {
      const source = `routes nav:
  home "/"
    item "/items/:id"
component App:
  action follow(url: string):
    nav = go(nav, url)
  action change:
    nav = open(nav, "/items/1?sort=a#second")
  action clear:
    nav = push(nav, "/items/1?sort=a")
  action sort:
    nav = replace(nav, "/items/1?sort=b")
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      text top(nav).id.toString() testId="visit"
      text fragment(top(nav)) testId="hash"
      text searchParam(top(nav), "sort") testId="sort"
      button "Change" press=change
      button "Clear" press=clear
      button "Sort" press=sort
      for entry in stack(nav) key=entry.id:
        column navigationKey=entry.id.toString():
          text entry.name
      box height=3000 flex-shrink=0
`;
      const config = {app:{id:'dev.exact.visit',name:'Visit'},web_routes:{client_shell:true}};
      const {result,out} = build(`shell-edit-${dev}`, source, dev, {'app.json':JSON.stringify(config)});
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.goto(new URL('/items/1?sort=a#first',url).href);
        const id = await read(page,'visit');
        const state = async () => [await read(page,'visit'),await read(page,'hash'),new URL(page.url()).hash];
        expect(await state()).toEqual([id,'first','#first']);
        await page.getByRole('button',{name:'Change'}).click();
        const changed = await state();
        await page.getByRole('button',{name:'Clear'}).click();
        const cleared = await state();
        const offset = await page.getByRole('button',{name:'Sort'}).evaluate(button => {
          scrollTo(0,400);
          const before = scrollY;
          button.click();
          return [before,scrollY];
        });
        expect(await read(page,'sort')).toBe('b');
        expect([changed,cleared,offset]).toEqual([[id,'second','#second'],[id,'',''],[400,400]]);
      }, path => path.startsWith('/assets/session.') ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`root key capture handles document keys and marks IME confirmation (dev=${dev})`, async () => {
      const source = `component App:
  state keys = ""
  action capture(k: string, event: KeyboardEvent):
    keys = keys + (event.isComposing ? "IME" : k)
    if k == "/":
      preventDefault()
      stopPropagation()
  action field(k: string, event: KeyboardEvent):
    keys = keys + "!"
  view:
    column keycapture=capture:
      input aria-label="Edit" keycapture=field
      text keys testId="keys"
`;
      // Exercise the first key before a large release page has activated.
      const rows = dev ? '' : `      text ("${'x'.repeat(512)}" + keys)\n`.repeat(48);
      const {result,out} = build(`root-keys-${dev}`, source + rows, dev);
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(traceBoot(out), async (page,url) => {
        await page.goto(url.href);
        expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);
        const field = page.getByRole('textbox');
        await field.evaluate(n => n.dispatchEvent(new Event('keydown', {bubbles:true})));
        if (!dev) expect(await page.evaluate(() => window.booted)).toBeUndefined();
        expect(await read(page,'keys')).toBe('');
        await page.keyboard.press('/');
        if (!dev) expect(await page.evaluate(() => window.booted)).toBe(true);
        expect(await read(page,'keys')).toBe('/');
        const slash = () => page.evaluate(() => document.documentElement.dispatchEvent(
          new KeyboardEvent('keydown', {key:'/',bubbles:true,cancelable:true})));
        expect(await slash()).toBe(false);
        expect(await read(page,'keys')).toBe('//');
        await field.press('a');
        await field.evaluate(n => {
          for (const flags of [{keyCode:229}, {isComposing:true}, {keyCode:13}]) {
            n.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter',bubbles:true,...flags}));
          }
        });
        expect(await read(page,'keys')).toBe('//a!IME!IME!Enter!');
        await page.evaluate(() => document.body.appendChild(document.createElement('dialog')).showModal());
        expect(await slash()).toBe(true);
        await page.evaluate(() => document.body.remove());
        expect(await slash()).toBe(true);
      });
    });
    test(`a client shell sends keys to its route host outside modal dialogs (dev=${dev})`, async () => {
      const source = `routes nav:
  home "/"
    item "/items/:id"
component App:
  state last = ""
  state releases = 0
  action release(k: string):
    releases = releases + 1
  action follow(url: string):
    nav = go(nav, url)
  action capture(k: string, event: KeyboardEvent):
    last = last + "!"
    if k == "Escape":
      stopPropagation()
  action write(k: string, event: KeyboardEvent):
    last = last + k
    if k == "q":
      close("options")
  action mark(k: string, event: KeyboardEvent):
    if k == "b":
      last = last + "."
  action choose:
    last = "selected"
  view:
    main navigationKey=top(nav).id.toString() navigate=follow keycapture=capture keydown=write keyup=release:
      text last testId="keys"
      text releases.toString() testId="releases"
      button "Focus"
      column keyup=write:
        dialog id="options" aria-label="Options" keycapture=mark keydown=write:
          button "Apply" keyup=mark
      link href="/items/1" press=choose:
        text "Select"
`;
      const manifest = {name:'Keys',app:{id:'dev.exact.keys',name:'Keys'},web_routes:{client_shell:true}};
      const {result,out} = build(`shell-keys-${dev}`, source, dev, {'app.json':JSON.stringify(manifest)});
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.goto(url.href);
        await page.evaluate(() => {
          for (const type of ['keydown','keyup']) document.body.dispatchEvent(new Event(type, {bubbles:true}));
        });
        expect(await read(page,'keys')).toBe('');
        expect(await read(page,'releases')).toBe('0');
        await page.keyboard.press('w');
        expect(await read(page,'releases')).toBe('1');
        await page.keyboard.press('Escape');
        await page.getByRole('button').focus();
        await page.keyboard.press('z');
        expect(await read(page,'keys')).toBe('!w!!z');
        const dialog = page.getByRole('dialog', {includeHidden:true});
        await dialog.evaluate(node => node.showModal());
        await page.keyboard.press('b');
        expect(await read(page,'keys')).toBe('!w!!z.b.');
        await page.keyboard.press('q');
        expect(await read(page,'keys')).toBe('!w!!z.b.q');
        // WebKit can send the release to the button after the dialog closes.
        await dialog.locator('button').dispatchEvent('keyup', {key:'q'});
        expect(await read(page,'keys')).toBe('!w!!z.b.q');
        await dialog.evaluate(node => node.show());
        await dialog.getByRole('button').press('c');
        expect(await read(page,'keys')).toBe('!w!!z.b.q!ccc');
        await dialog.evaluate(node => node.close());
        await page.getByRole('link', {name:'Select'}).click();
        expect(await read(page,'keys')).toBe('selected');
        expect(page.url()).toBe(url.href);
      }, path => path.startsWith('/assets/session.') ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`a submit handler keeps the input's flex width (dev=${dev})`, async () => {
      const source = `component App:
  state draft = ""
  state saved = ""
  state count = 0
  state shown = true
  action edit(value: string):
    draft = value
  action save:
    saved = draft
    count = count + 1
  action toggle:
    shown = !shown
  view:
    column:
      row width=500 gap=10:
        if shown:
          input value=draft input=edit submit=save flex=1 min-width=0 aria-label="Draft"
        button "Toggle" press=toggle width=50
      text saved testId="saved"
      text count.toString() testId="count"
`;
      const { result, out } = build(`submit-width-${dev}`, source, dev);
      expect(result.exitCode, result.stdout.toString()).toBe(0);
      const html = readFileSync(join(out, 'index.html'), 'utf8');
      await visit(html, async (page, url) => {
        const field = page.getByRole('textbox', { name: 'Draft' });
        // Activation can repair a missing style before the first measurement.
        await page.goto(new URL('/cold', url).href);
        expect((await field.boundingBox()).width).toBe(440);
        await page.goto(url.href);
        const toggle = page.getByRole('button', { name: 'Toggle' });
        for (const [index, value] of ['first', 'second'].entries()) {
          if (index) {
            await toggle.click();
            await field.waitFor({ state: 'detached' });
            await toggle.click();
          }
          await field.waitFor();
          expect((await field.boundingBox()).width).toBe(440);
          await field.fill(value);
          await field.press('Enter');
          await page.getByTestId('saved').filter({ hasText: value }).waitFor();
          expect(await page.getByTestId('count').textContent()).toBe(String(index + 1));
        }
      }, path => path === '/cold' ? new Response(html, {
        headers: { 'content-type': 'text/html', 'content-security-policy': "script-src 'none'" },
      }) : undefined);
    });
    test(`grouped reorder keeps both fixed sections beside a tile grid (dev=${dev})`, async () => {
      const source = readFileSync(join(import.meta.dir,
        '../../../contract/tests/fixtures/section-reorder.contract'), 'utf8')
        .replace('  view:', `  action move(item: string, before: string?):
    result = item + " moved"
  view:`) + `      list id="tiles" width=208 display="flex" flex-wrap="wrap" gap=8 reorderdrop=move:
        for tile in ["x", "y"] key=tile:
          column width=100 height=44:
            button "Move" reorderFor="tiles" touch-action="none" aria-label=tile
`;
      const {result,out} = build(`grouped-order-${dev}`,source,dev);
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.goto(url.href);
        const grip = name => page.getByRole('button',{name:'Reorder '+name,exact:true});
        const alpha = grip('Alpha');
        await page.locator('[data-reorderfor][tabindex="0"]').first().waitFor();
        const check = async (before,order) => {
          const value = 'Alpha/'+before+'/items/items';
          await page.getByTestId('result').filter({hasText:value}).waitFor();
          expect(await page.locator('section').allTextContents()).toEqual(['Profile','Agents'+order,'About']);
        };
        const drag = async target => {
          await alpha.hover();
          const box = await target.boundingBox();
          await page.mouse.down();
          await page.mouse.move(box.x+10,box.y+2,{steps:10});
          await page.mouse.up();
        };
        await drag(page.getByText('About',{exact:true}));
        await check('end','BetaGammaAlpha');
        await drag(grip('Gamma'));
        await check('Gamma','BetaAlphaGamma');
        await alpha.focus();
        const center = () => alpha.evaluate(grip => {
          const row = grip.parentElement.getBoundingClientRect();
          return row.x + row.width / 2;
        });
        const resting = await center();
        await page.keyboard.press('Space');
        expect(await center()).toBeCloseTo(resting, 1);
        for (const key of ['ArrowUp','Enter']) await page.keyboard.press(key);
        await check('Beta','AlphaBetaGamma');
        await alpha.focus();
        for (const key of ['Space','ArrowDown']) await page.keyboard.press(key);
        expect(await alpha.getAttribute('aria-pressed')).toBe('true');
        await alpha.evaluate(n => n.setAttribute('aria-disabled','true'));
        await page.keyboard.press('Enter');
        await check('Beta','AlphaBetaGamma');
        await page.getByRole('button',{name:'x',exact:true}).focus();
        for (const key of ['Space','ArrowRight','Enter']) await page.keyboard.press(key);
        await page.getByTestId('result').filter({hasText:'x moved'}).waitFor();
      }, path => ['/motion.wasm','/exact-motion.mjs'].includes(path) ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`a keyed list can reorder without a virtual rail (dev=${dev})`, async () => {
      const source = `component App:
  state result = ""
  action drop(item: string, before: string?):
    result = item + "/" + (match before { case some(other) => other, case none => "end" })
  view:
    column:
      list id="pins" virtualized=true reorderdrop=drop max-height="min(16rem, 42vh)" estimated-item-height=40:
        for id in ["a", "b", "c"] key=id:
          row height=40:
            column reorderFor="pins" touch-action="none" testId=id width=32:
              text id
      text result
`;
      const {result,out} = build(`plain-order-${dev}`,source,dev);
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.goto(url.href);
        await page.getByTestId('c').hover();
        const first = await page.getByTestId('a').boundingBox();
        expect(await page.locator('[aria-posinset]').count()).toBe(0);
        await page.mouse.down();
        await page.mouse.move(first.x+4, first.y+2, {steps:12});
        await page.mouse.up();
        await page.getByText('c/a',{exact:true}).waitFor();
      }, path => ['/motion.wasm','/exact-motion.mjs'].includes(path) ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`a bound split follows the viewport and resized width (dev=${dev})`, async () => {
      const source = `routes nav:
  home "/"
    item "/items/:id"
type Viewport = { width: number }
component App:
  resource viewport = exactViewport() as shape Viewport
  state size = 330
  action follow(url: string):
    nav = go(nav, url)
  action show:
    nav = push(nav, "/items/123")
  action resize:
    size = 360
    nav = replace(nav, "/items/123?mode=wide")
  view:
    main navigationKey=top(nav).id.toString() navigationBack="back" navigate=follow:
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column testId="list" navigationKey=entry.id.toString() navigationSplit=(viewport.width >= 769 ? size.toString() : "none"):
            button "Show" press=show
            button "Resize" visibility="visible" background-color="#ff00ff" testId="resize" press=resize
            column navigationSplit="placeholder" testId="empty":
              text "Select an item"
        if entry.name == "item":
          column navigationKey=entry.id.toString() testId="detail":
            text entry.url
            text searchParam(entry, "mode")
            scroll testId="notes" height=70:
              text "Note" height=480 flex-shrink=0
            link href="/":
              text "Overview"
`;
      const config = {name:'Catalog',app:{id:'dev.exact.catalog',name:'Catalog'},web_routes:{client_shell:true}};
      const {result,out} = build(`bound-split-${dev}`, source, dev, {'app.json':JSON.stringify(config)});
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.setViewportSize({width:800,height:600});
        await page.goto(url.href);
        const home = await page.evaluate(() => navigation.currentEntry.key);
        const list = page.getByTestId('list');
        const empty = page.getByTestId('empty');
        const detail = page.getByTestId('detail');
        expect(await empty.isVisible()).toBe(true);
        await page.getByRole('button',{name:'Show'}).click();
        expect(await empty.isVisible()).toBe(false);
        expect((await list.boundingBox()).width).toBe(330);
        expect((await detail.boundingBox()).x).toBe(330);
        await page.evaluate(() => new Promise(requestAnimationFrame));
        expect(await list.locator(':focus').allTextContents()).toEqual(['Show']);
        const notes = page.getByTestId('notes');
        expect(await notes.evaluate(el => { el.scrollTop = 80; return el.scrollTop; })).toBe(80);
        await page.getByRole('button',{name:'Resize'}).click();
        await page.evaluate(() => new Promise(requestAnimationFrame));
        expect(await notes.evaluate(el => el.scrollTop)).toBe(80);
        expect((await detail.boundingBox()).x).toBe(360);
        // The child keeps its layout box even when the pane suppresses paint and input.
        const painted = async () => countMagentaPixels(await page.screenshot());
        expect(await painted()).toBeGreaterThan(100);
        await page.setViewportSize({width:480,height:640});
        await list.waitFor({state:'hidden'});
        expect(await painted()).toBe(0);
        expect(await page.getByTestId('resize').evaluate(button => {
          const {x, y, width, height} = button.getBoundingClientRect();
          const hit = document.elementFromPoint(x + width / 2, y + height / 2);
          button.focus();
          return {pointer:button.contains(hit), focus:button.matches(':focus')};
        })).toEqual({pointer:false, focus:false});
        expect(new URL(page.url()).pathname).toBe('/items/123');
        expect(await detail.isVisible()).toBe(true);
        await page.setViewportSize({width:1200,height:640});
        await list.waitFor({state:'visible'});
        expect((await detail.boundingBox()).x).toBe(360);
        await page.getByRole('link',{name:'Overview'}).press('Enter');
        await page.waitForURL(url.href);
        expect(await page.evaluate(() => navigation.currentEntry.key)).toBe(home);
        expect(await list.locator(':focus').allTextContents()).toEqual(['Show']);
      }, path => path.startsWith('/assets/session.') ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`the bottom safe area changes at a fixed viewport size (dev=${dev})`, async () => {
      const source = `type Viewport = { safeAreaBottom: number }
component App:
  resource viewport = exactViewport() as shape Viewport
  view:
    column viewport-fit="cover":
      text viewport.safeAreaBottom.toString() testId="reading"
      box height="env(safe-area-inset-bottom)" testId="band"
`;
      const {result,out} = build(`safe-bottom-${dev}`,source,dev);
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        const cdp = await page.context().newCDPSession(page);
        const change = bottom => cdp.send('Emulation.setSafeAreaInsetsOverride', {
          insets:{top:0,right:0,bottom,left:0}
        });
        await change(34);
        await page.goto(url.href);
        await page.waitForFunction(() => document.querySelector('[data-testid=reading]')?.textContent === '34');
        await page.evaluate(() => {
          window.resizes = 0;
          addEventListener('resize', () => window.resizes++);
        });
        for (const bottom of [55,81,34,0,21]) {
          await change(bottom);
          await page.evaluate(async () => {
            for (let i=0; i<4; i++) await new Promise(requestAnimationFrame);
          });
          expect(await page.evaluate(() => window.resizes)).toBe(0);
          expect((await page.getByTestId('band').boundingBox()).height).toBe(bottom);
          expect(await page.getByTestId('reading').textContent()).toBe(String(bottom));
        }
        const probes = page.locator('html > div');
        expect(await probes.count()).toBe(1);
        await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide', {persisted:true})));
        expect(await probes.count()).toBe(1);
        await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pageshow', {persisted:true})));
        await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide')));
        expect(await probes.count()).toBe(0);
      }, path => path.startsWith('/assets/session.') ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`safe area edges can trade places at a fixed size (dev=${dev})`, async () => {
      const source = `type Viewport = { safeAreaTop: number, safeAreaRight: number, safeAreaBottom: number, safeAreaLeft: number }
component App:
  resource v = exactViewport() as shape Viewport
  view:
    column viewport-fit="cover":
      text \`\${v.safeAreaTop},\${v.safeAreaRight},\${v.safeAreaBottom},\${v.safeAreaLeft}\` testId="reading"
`;
      const {result,out} = build(`safe-edges-${dev}`,source,dev);
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        const cdp = await page.context().newCDPSession(page);
        const change = (top,right,bottom,left) => cdp.send('Emulation.setSafeAreaInsetsOverride', {
          insets:{top,right,bottom,left}
        });
        await change(11,31,23,17);
        await page.goto(url.href);
        await page.waitForFunction(() => document.querySelector('[data-testid=reading]')?.textContent === '11,31,23,17');
        const probes = page.locator('html > div');
        expect(await probes.count()).toBe(2);
        for (const edges of [[11,17,23,31],[23,17,11,31],[0,84,34,0],[20,0,0,0],[0,0,0,0]]) {
          await change(...edges);
          await page.evaluate(async () => {
            for (let i=0; i<4; i++) await new Promise(requestAnimationFrame);
          });
          expect(await page.getByTestId('reading').textContent()).toBe(edges.join(','));
        }
        // The browser override accepts only integers. Supply a fractional CSS
        // value at the same boundary as a device with three pixels per point.
        await probes.evaluateAll(async boxes => {
          for (const box of boxes) {
            box.style.cssText = box.style.cssText.replace(/env\(safe-area-inset-top[^)]*\)/g, '2.666667px');
          }
          for (let i=0; i<4; i++) await new Promise(requestAnimationFrame);
        });
        const [top] = (await page.getByTestId('reading').textContent()).split(',');
        expect(Number(top)).toBeCloseTo(8 / 3, 5);
        await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide')));
        expect(await probes.count()).toBe(0);
      }, path => path.startsWith('/assets/session.') ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`Duo Lab keeps guest document edges separate from sheet padding (dev=${dev})`, () =>
      duoGuest(build, visit, dev));

    test(`Web Owners keeps the composer above the tab bar and the sheet independent (dev=${dev})`, async () => {
      const edges = 'padding-top="var(--exact-safe-area-inset-top, 1px)" padding-right="var(--exact-safe-area-inset-right, 1px)" padding-bottom="var(--exact-safe-area-inset-bottom, 1px)" padding-left="var(--exact-safe-area-inset-left, 1px)"';
      const source = `routes nav:
  home "/"
  sheet "/sheet"
component App:
  state note = ""
  action write(value: string):
    note = value
  action follow(url: string):
    nav = go(nav, url)
  action show:
    nav = push(nav, "/sheet")
  view:
    main navigationKey=top(nav).id.toString() navigate=follow viewport-fit="cover" height="100dvh" display="flex" flex-direction="column":
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=entry.id.toString() testId="route" role="tabpanel" id="messages" --exact-safe-area-inset-bottom="0px" flex=1 min-height=0 display="flex" flex-direction="column":
            scroll flex=1 min-height=0:
              box testId="edges" ${edges}
              button "Show sheet" press=show
            row testId="composer" padding=8 padding-bottom="calc(8px + var(--exact-keyboard-inset-bottom, 0px))":
              input aria-label="Message" value=note input=write
        if entry.name == "sheet":
          column navigationKey=entry.id.toString() navigationPresentation="modal" navigationDetent="large":
            column testId="sheet" ${edges}:
              text "Sheet edges"
      row role="tablist" testId="bar" padding-bottom="var(--exact-safe-area-inset-bottom, 1px)":
        button "Messages" role="tab" aria-controls="messages" aria-selected=true
`;
      const config = {name:'Owners',app:{id:'dev.exact.owners',name:'Owners'},web_mounted_references:true,web_routes:{client_shell:true}};
      const {result,out} = build(`owners-${dev}`,source,dev,{'app.json':JSON.stringify(config)});
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      for (const engine of ['webkit','chromium']) {
        const host = await suiteBrowser(engine);
        try {
          await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
            const [top,right,bottom,left] = engine === 'chromium' ? [47,13,34,19] : [0,0,0,0];
            if (engine === 'chromium') {
              const cdp = await page.context().newCDPSession(page);
              await cdp.send('Emulation.setSafeAreaInsetsOverride',{insets:{top,right,bottom,left}});
            }
            await page.setViewportSize({width:390,height:800});
            await page.goto(url.href);
            const padding = id => page.getByTestId(id).evaluate(node => {
              const s = getComputedStyle(node);
              return [s.paddingTop,s.paddingRight,s.paddingBottom,s.paddingLeft].map(parseFloat);
            });
            const field = page.getByLabel('Message');
            await field.fill('Keep this draft');
            const checkComposer = async extra => {
              expect(await padding('edges')).toEqual([top,right,0,left]);
              expect((await padding('bar'))[2]).toBe(bottom);
              expect((await padding('composer'))[2]).toBe(8+extra);
              const bar = await page.getByTestId('bar').boundingBox();
              for (const id of ['composer','route']) {
                const rect = await page.getByTestId(id).boundingBox();
                expect(rect.y+rect.height).toBeCloseTo(bar.y,1);
              }
              expect(bar.y+bar.height).toBeCloseTo(page.viewportSize().height,1);
              expect(await field.inputValue()).toBe('Keep this draft');
            };
            await checkComposer(0);
            await page.setViewportSize({width:390,height:520});
            await checkComposer(0);
            // A desktop browser has no overlay keyboard. Change the CSS input only.
            const route = page.getByTestId('route');
            await route.evaluate(node => node.style.setProperty('--exact-keyboard-inset-bottom','216px'));
            await checkComposer(216);
            expect(await field.evaluate(node => node === document.activeElement)).toBe(true);
            await route.evaluate(node => node.style.removeProperty('--exact-keyboard-inset-bottom'));
            expect(await field.evaluate(node => node === document.activeElement)).toBe(true);
            await checkComposer(0);
            await page.getByRole('button',{name:'Show sheet'}).click();
            const dialog = page.getByRole('dialog');
            await dialog.waitFor();
            for (const [width,height] of [[390,520],[951,800],[390,800]]) {
              await page.setViewportSize({width,height});
              const rect = await dialog.boundingBox();
              expect(rect.y).toBeGreaterThanOrEqual(top);
              if (width === 390) {
                expect(rect.y+rect.height).toBeCloseTo(height,1);
                expect(await padding('sheet')).toEqual([0,right,bottom,left]);
              } else {
                expect(rect.y+rect.height).toBeLessThan(height-bottom);
                expect(await padding('sheet')).toEqual([0,0,0,0]);
              }
            }
            await page.keyboard.press('Escape');
            await page.getByTestId('sheet').waitFor({state:'detached'});
            await checkComposer(0);
          }, path => path.startsWith('/assets/') ? new Response(Bun.file(join(out,path))) : undefined, host);
        } finally {
          await host.close();
        }
      }
    });

    test(`a bound split yields to modal sheets (dev=${dev})`, async () => {
      const source = `routes nav:
  home "/"
    add "/add"
type Viewport = { width: number }
component App:
  resource viewport = exactViewport() as shape Viewport
  action follow(url: string):
    nav = go(nav, url)
  action show:
    nav = push(nav, "/add")
  action enter(k: string, event: KeyboardEvent):
    if k == "Enter" && top(nav).name == "home":
      show()
  action save(k: string, event: KeyboardEvent):
    if k == "Enter":
      preventDefault()
      nav = open(nav, "/?saved=yes")
  action dismiss(k: string, event: KeyboardEvent):
    if k == "Escape":
      close("notice")
  view:
    main navigationKey=top(nav).id.toString() navigationBack="back" navigate=follow keydown=enter:
      dialog id="notice" aria-label="Notice" keydown=dismiss:
        button "OK"
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column testId="list" navigationKey=entry.id.toString() navigationSplit=(viewport.width >= 800 ? "330" : "none"):
            text searchParam(entry, "saved")
            button "Show" press=show
        if entry.name == "add":
          column backgroundMaterial="sidebar" navigationKey=entry.id.toString() navigationPresentation=(entry.name == "add" ? "modal" : "") navigationDetent=(viewport.width >= 1000 ? "fit-content large" : viewport.width == 700 ? "medium large" : "large"):
            box testId="edges" padding-top="var(--exact-safe-area-inset-top)" padding-right="var(--exact-layout-margins-inset-right)" padding-bottom="var(--exact-safe-area-inset-bottom)" padding-left="var(--exact-safe-area-inset-left)"
            box testId="override" --exact-safe-area-inset-top="7px" padding-top="var(--exact-safe-area-inset-top)"
            input aria-label="Name" autofocus=true keydown=save testId="entry"
`;
      const config = {name:'Catalog',app:{id:'dev.exact.catalog',name:'Catalog'},web_routes:{client_shell:true}};
      const {result,out} = build(`split-sheet-${dev}`, source, dev, {'app.json':JSON.stringify(config)});
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.setViewportSize({width:1200,height:800});
        await page.goto(url.href);
        await page.getByRole('button',{name:'Show'}).click();
        const dialog = page.getByRole('dialog');
        expect(await dialog.getAttribute('aria-modal')).toBe('true');
        expect((await dialog.boundingBox()).height).toBeLessThan(100);
        // A sheet keeps its opaque ground under a material.
        expect(await dialog.evaluate(node => getComputedStyle(node).backgroundColor)).toBe('rgb(255, 255, 255)');
        expect(await page.getByTestId('list').getAttribute('inert')).toBe('');
        await page.setViewportSize({width:480,height:640});
        await page.waitForSelector('[navigationdetent=large]');
        expect((await dialog.boundingBox()).height).toBe(628);
        const cdp = await page.context().newCDPSession(page);
        const insets = {top:47, right:13, bottom:34, left:19};
        await cdp.send('Emulation.setSafeAreaInsetsOverride', {insets});
        const edges = () => page.getByTestId('edges').evaluate(node => {
          const s = getComputedStyle(node);
          return [s.paddingTop,s.paddingRight,s.paddingBottom,s.paddingLeft].map(parseFloat);
        });
        expect((await dialog.boundingBox()).y).toBe(59);
        expect(await edges()).toEqual([0,13,34,19]);
        const listTop = () => page.getByTestId('list').evaluate(node =>
          getComputedStyle(node).getPropertyValue('--exact-safe-area-inset-top').trim());
        expect(await listTop()).toBe('47px');
        const override = page.getByTestId('override');
        expect(await override.evaluate(node => getComputedStyle(node).paddingTop)).toBe('7px');
        await cdp.send('Emulation.setSafeAreaInsetsOverride', {insets:{top:0,right:56,bottom:0,left:0}});
        expect(await edges()).toEqual([0,56,0,0]);
        expect((await dialog.boundingBox()).y).toBe(12);
        await cdp.send('Emulation.setSafeAreaInsetsOverride', {insets});
        await page.setViewportSize({width:700,height:640});
        await page.waitForSelector('[navigationdetent^=medium]');
        expect((await dialog.boundingBox()).height).toBe(320);
        expect(await edges()).toEqual([0,13,34,19]);
        await page.setViewportSize({width:900,height:640});
        await page.waitForSelector('[navigationdetent=large]');
        expect(await edges()).toEqual([0,0,0,0]);
        expect((await dialog.boundingBox()).y).toBe(47);
        expect(await listTop()).toBe('47px');
        await page.setViewportSize({width:1200,height:800});
        await page.waitForSelector('[navigationdetent^=fit-content]');
        expect(await edges()).toEqual([0,0,0,0]);
        expect((await dialog.boundingBox()).height).toBeLessThan(100);
        await page.setViewportSize({width:480,height:640});
        await page.waitForSelector('[navigationdetent=large]');
        expect(await edges()).toEqual([0,13,34,19]);
        const notice = page.locator('#notice');
        await notice.evaluate(node => node.showModal());
        await page.keyboard.press('Escape');
        expect(await notice.isVisible()).toBe(false);
        expect(new URL(page.url()).pathname).toBe('/add');
        await page.keyboard.press('Escape');
        await dialog.waitFor({state:'hidden'});
        expect(new URL(page.url()).pathname).toBe('/');
        expect(await page.getByTestId('list').getAttribute('inert')).toBeNull();
        await page.getByRole('button',{name:'Show'}).click();
        await page.locator('[data-testid=entry]:focus').waitFor();
        await page.keyboard.press('Enter');
        await page.waitForURL(u=>u.pathname==='/'&&u.search==='?saved=yes');
      }, path => path.startsWith('/assets/session.') ? new Response(Bun.file(join(out,path))) : undefined);
    });
    test(`reserved paths and numbered filters retain keyed visit fragments (dev=${dev})`, async () => {
      const source = `routes nav:
  home "/"
    create "/items/new"
    item "/items/:id"
  notfound
type Viewport = { width: number }
component App:
  resource viewport = exactViewport() as shape Viewport
  state arrived = ""
  action follow(url: string):
    arrived = url
    nav = go(nav, url)
  action menu:
    showPopover("picker", source="trigger")
  state previous = ""
  action detached(event: FocusEvent):
    if viewport.width < 900 && event.relatedTarget == none:
      focus("other")
  action nextPage:
    nav = push(nav, "/items/new")
  action refine:
    nav = replace(back(nav), "/items/linked?tag=changed#note")
  action show:
    let prior = top(nav).name
    hidePopover("picker")
    nav = open(nav, "/items/new?tag-12=%26two#details")
    previous = prior
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      text top(nav).name testId="route"
      text top(nav).url testId="address"
      text arrived testId="arrived"
      text previous testId="previous"
      button "Next page" id="visit" press=nextPage
      button "Refine" press=refine
      if viewport.width >= 900:
        row focusout=detached:
          button "Sort" id="sort" pointerdown=menu
      text fragment(top(nav)) testId="hash"
      if top(nav).name == "create" && viewport.width > 0:
        scroll height=80 testId="detail-scroll":
          box height=450 flex-shrink=0
          text "Details" id="details"
        if previous != "":
          scroll height=48 testId="aux-scroll":
            box height=160 flex-shrink=0
      text searchParam(top(nav), "tag")
      button "Choose" id="trigger" press=menu
      button "Other" id="other" press=menu
      for entry in stack(nav) key=entry.id:
        column navigationKey=entry.id.toString() testId=entry.name:
          text entry.name
          if entry.name == "item" && viewport.width >= 900:
            button "Actions" id="row-actions" testId="actions" press=menu
      column popover="auto" id="picker":
        button "Filters" popovertarget="filters" id="open-filters"
        column popover="auto" id="filters":
          button "All" autofocus=true popovertarget="filters" popovertargetaction="hide"
        button "Show" press=show
        text viewport.width.toString()
`;
      const manifest = {name:'Catalog',app:{id:'dev.exact.catalog',name:'Catalog'},web_routes:{client_shell:true,reserved_literals:true,preserve_query_order:true,numbered_queries:['tag']}};
      const {result,out} = build(`reserved-paths-${dev}`, source, dev, {'app.json':JSON.stringify(manifest)});
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      const rows = JSON.parse(readFileSync(join(out,'routes.json'),'utf8'));
      expect(rows.every(row => row.document === 'index.html')).toBe(true);
      const html = readFileSync(join(out,'index.html'),'utf8');
      if (!dev) expect(html).toMatch(/src="\/assets\/session\.[0-9a-f]{12}\.js"/);
      await visit(html, async (page,url) => {
        await page.goto(new URL('/items/newer?tag-99=old&tag=first#first',url).href);
        expect(await read(page,'route')).toBe('item');
        expect(await page.getByTestId('item').isVisible()).toBe(true);
        expect(await page.locator('#picker').count()).toBe(1);
        expect(await read(page,'address')).toBe('/items/newer?tag-99=old&tag=first');
        expect(await read(page,'hash')).toBe('first');
        const resize=width=>page.setViewportSize({width,height:720});
        await resize(1200);
        await page.locator('#sort').focus();
        await resize(800);
        await page.locator('#other:focus').waitFor({timeout:1200});
        const actions=page.getByTestId('actions');
        await resize(1200);
        await actions.focus();
        await resize(800);
        await actions.waitFor({state:'detached'});
        await resize(1200);
        await actions.and(page.locator(':focus')).waitFor({timeout:2000});
        await resize(800);
        await actions.waitFor({state:'detached'});
        await page.locator('#other').focus();
        await resize(1200);
        await actions.waitFor();
        expect(await page.evaluate(()=>document.activeElement.id)).toBe('other');
        await page.getByRole('button',{name:'Choose'}).click();
        for(const key of ['Escape','Enter']){
          await page.locator('#open-filters').press('Enter');
          await page.locator('#filters button:focus').press(key);
          await page.locator('#open-filters:focus').waitFor();
        }
        await page.getByRole('button',{name:'Show'}).click();
        expect(await read(page,'previous')).toBe('item');
        expect(await read(page,'route')).toBe('create');
        expect(await read(page,'hash')).toBe('details');
        await page.locator('#details:focus').waitFor();
        expect(new URL(page.url()).hash).toBe('#details');
        const detailScroll=page.getByTestId('detail-scroll');
        await page.getByTestId('aux-scroll').evaluate(n=>n.scrollTop=60);
        await detailScroll.evaluate(n=>n.scrollTop=1);
        await Promise.all([page.waitForEvent('load'),page.evaluate(()=>location.reload())]);
        expect(await read(page,'route')).toBe('create');
        expect(await read(page,'hash')).toBe('details');
        await page.locator('#details:focus').waitFor();
        // A missing saved scroller must not reset the linked one on later mounts.
        await detailScroll.evaluate(n=>new Promise(resolve=>{
          n.append(document.createElement('span'));
          requestAnimationFrame(()=>requestAnimationFrame(resolve));
        }));
        expect(await detailScroll.evaluate(n=>n.scrollTop)).toBeGreaterThan(300);
        await page.goBack();
        expect(await read(page,'route')).toBe('item');
        expect(await read(page,'address')).toBe('/items/newer?tag-99=old&tag=first');
        expect(await page.evaluate(() => document.activeElement.id)).toBe('trigger');
        expect(await read(page,'hash')).toBe('first');
        expect(await read(page,'arrived')).toBe('/items/newer?tag-99=old&tag=first#first');
        expect(await page.locator('[data-route-traverse]').count()).toBe(0);
        await page.locator('#other').focus();
        await page.goForward();
        await page.goBack();
        expect(await page.evaluate(() => document.activeElement.id)).toBe('trigger');
        await page.evaluate(() => { location.hash = 'second'; });
        expect(await read(page,'hash')).toBe('second');
        await page.goBack();
        expect(await read(page,'hash')).toBe('first');
        await page.evaluate(() => {
          const link = document.createElement('a');
          link.href = '/items/linked#note';
          document.querySelector('main').append(link);
          link.click();
        });
        expect(await read(page,'hash')).toBe('note');
        expect(new URL(page.url()).hash).toBe('#note');
        const prior=await page.evaluate(()=>navigation.currentEntry.key);
        await page.locator('#visit').press('Enter');
        await page.getByRole('button',{name:'Refine'}).click();
        await page.waitForURL(/tag=changed/);
        expect(await page.evaluate(()=>navigation.currentEntry.key)).toBe(prior);
        expect(await page.evaluate(()=>document.activeElement.id)).toBe('visit');
      }, path => path.startsWith('/assets/session.') ? new Response(Bun.file(join(out,path))) : undefined);
    });
  }
}
