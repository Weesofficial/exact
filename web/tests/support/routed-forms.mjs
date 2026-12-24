import { test, expect } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export function registerRoutedForms(build, visit) {
  const config = {name:'Results', app:{id:'dev.exact.results', name:'Results'}, web_routes:{client_shell:true}};
  const shell = {'app.json':JSON.stringify(config)};
  function open(name, source, dev, inputs, run, file = 'index.html') {
    const {result, out} = build(name, source, dev, inputs);
    expect(result.exitCode, result.stdout.toString()).toBe(0);
    return visit(readFileSync(join(out, file), 'utf8'), run,
      path => path.startsWith('/assets/') ? new Response(Bun.file(join(out, path))) : undefined);
  }

  for (const dev of [false, true]) {
    test(`a routed form regains its preferred width (dev=${dev})`, async () => {
      const source = `use Sheet from "./body.contract"
routes nav:
  home "/":
    results "/results" modal sizing="form" width=640 detents="fit-content"
    plain "/plain" modal sizing="form" detents="fit-content"
    page "/page" modal sizing="page" detents="medium,large"
component App:
  state mode = "modal"
  action change(value: string):
    mode = value
  action show(url: string):
    nav = push(nav, url)
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=entry.id.toString():
            button "Results" press=show("/results")
            button "Plain" press=show("/plain")
            button "Page" press=show("/page")
        else:
          column navigationKey=entry.id.toString() navigationPresentation=mode testId="pane":
            Sheet()
            if entry.name == "results":
              button "Full" press=change("fullscreen")
              button "Clear" press=change("")
              button "Restore" press=change("modal")
`;
      const inputs = {...shell, 'body.contract':readFileSync(join(import.meta.dir,'../dimensions/sheet-stop.contract'),'utf8')};
      await open(`form-width-${dev}`, source, dev, inputs, async (page, url) => {
        const resize = width => page.setViewportSize({width,height:900});
        await resize(1024);
        await page.goto(url.href);
        const dialog = page.getByRole('dialog');
        await page.getByRole('button',{name:'Results'}).click();
        const wide = await dialog.boundingBox();
        expect(wide.width).toBe(640);
        await resize(420);
        const narrow = await dialog.boundingBox();
        expect(narrow.width).toBe(420);
        expect(narrow.height).toBeGreaterThan(wide.height);
        await resize(1024);
        expect(await dialog.boundingBox()).toEqual(wide);
        for (const name of ['Full','Clear']) {
          await page.getByRole('button',{name}).click();
          const pane = page.getByTestId('pane');
          expect(await pane.getAttribute('data-sheet-width')).toBeNull();
          expect(await pane.getAttribute('navigationdetent')).toBeNull();
        }
        await page.getByRole('button',{name:'Restore'}).click();
        expect(await dialog.boundingBox()).toEqual(wide);
        await page.keyboard.press('Escape');
        await page.getByRole('button',{name:'Plain'}).click();
        const plain = await dialog.boundingBox();
        expect(plain.width).toBe(560);
        expect(plain.height).toBe((await page.getByTestId('holder').boundingBox()).height);
        await resize(420);
        expect((await dialog.boundingBox()).width).toBe(420);
        await resize(1024);
        expect(await dialog.boundingBox()).toEqual(plain);
        await page.keyboard.press('Escape');
        await page.getByRole('button',{name:'Page'}).click();
        expect((await dialog.boundingBox()).width).toBe(1024);
      });
    });

    test(`form in a retained tab follows its own visit (dev=${dev})`, async () => {
      const source = `routes nav:
  tab home "/":
    results "/results" modal sizing="form" width=640 detents="fit-content"
  tab other "/other"
component App:
  action show:
    nav = push(nav, "/results")
  action follow(url: string):
    nav = go(nav, url)
  action switchTab:
    nav = select(nav, "other")
  view:
    main navigationKey=top(nav).id.toString() navigationBack="back" navigate=follow:
      button "Open" press=show
      button "Other" press=switchTab
      text top(nav).name testId="top"
      for tab in nav.tabs key=tab.name:
        for e in tab.stack key=e.id:
          if e.name == "results" && nav.tab == "other":
            ResultsSheet(routeKey=e.id.toString())
component ResultsSheet:
  props:
    routeKey: string
  view:
    column navigationKey=routeKey navigationPresentation="modal" testId="results":
      text "Results"
`;
      await open(`tab-form-${dev}`, source, dev, shell, async (page, url) => {
        await page.goto(url.href);
        await page.getByRole('button',{name:'Open'}).click();
        await page.getByRole('button',{name:'Other'}).click();
        expect(await page.getByTestId('top').textContent()).toBe('other');
        const results = page.getByTestId('results');
        expect(await results.getAttribute('data-sheet-width')).toBe('640');
        expect(await results.getAttribute('navigationdetent')).toBe('fit-content');
      });
    });
  }

  for (const tabs of [false,true]) {
    test(`form in a stateless document reads the URL (tabs=${tabs})`, async () => {
      const source = `routes nav:
  ${tabs ? 'tab ' : ''}home "/" render=build:
    results "/results" modal sizing="form" width=640 detents="fit-content" render=build
${tabs ? '  tab other "/other" render=build' : ''}
component App:
  view:
    main navigationKey=top(nav).id.toString() navigationBack="back":
      if top(nav).name == "results":
        Results(keyId=top(nav).id.toString(), query=searchParam(top(nav), "q"))
component Results:
  props:
    keyId: string
    query: string
  view:
    column navigationKey=keyId navigationPresentation="modal":
      text query
`;
      await open(`url-form-${tabs}`, source, false, {}, async (page, url) => {
        const errors = [];
        page.on('pageerror', error => errors.push(error.message));
        await page.goto(new URL('/results?q=Weekly',url).href);
        expect(errors).toEqual([]);
        const dialog = page.getByRole('dialog');
        expect(await dialog.textContent()).toBe('Weekly');
        expect(await dialog.getAttribute('data-sheet-width')).toBe('640');
      }, 'results/index.html');
    });
  }

  test('form in a fixed document reads the top visit', async () => {
    const source = `routes nav:
  home "/" render=build:
    results "/results" modal sizing="form" width=640 detents="fit-content" render=build
type Viewport = { width: number }
component App:
  resource viewport = exactViewport() as shape Viewport
  view:
    main navigationKey=top(nav).id.toString() navigationBack="back":
      if top(nav).name == "results":
        column navigationKey=top(nav).id.toString() navigationPresentation="modal":
          text viewport.width.toString()
`;
    await open('fixed-form', source, false, {}, async (page, url) => {
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      await page.setViewportSize({width:1000,height:900});
      const response = await page.goto(new URL('/results',url).href);
      expect(errors).toEqual([]);
      await page.getByText('1000', {exact:true}).waitFor();
      expect(await page.getByRole('dialog').getAttribute('data-sheet-width')).toBe('640');
      expect(await response.text()).not.toContain('stack:[[');
    }, 'results/index.html');
  });
}
