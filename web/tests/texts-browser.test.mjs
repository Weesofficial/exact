import { afterAll, beforeAll, expect, test } from 'bun:test';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { staticPublication } from '../serve/static-publication.mjs';
import { webContentType } from '../serve/serve.mjs';
import { webPublisher } from './support/browser.mjs';

const fixture = join(import.meta.dir, '../../apps/web-fixture/texts');
const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
let browser, work;

beforeAll(async () => {
  browser = await suiteBrowser();
  work = mkdtempSync(join(tmpdir(), 'exact-texts-'));
});
afterAll(async () => {
  await browser?.close();
  if (work) rmSync(work, { recursive: true, force: true });
});

function build(app, name, flags = []) {
  const out = join(work, name);
  const result = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', out, '--json', ...flags]);
  expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
  writeFileSync(out + '.json', result.stdout);
  return out;
}

function publish(app, name, flags) {
  const serve = staticPublication(build(app, name, flags));
  return Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(request) {
    const { found, status } = await serve(new URL(request.url).pathname);
    if (!found) return new Response(null, { status });
    const headers = { 'content-type': webContentType(found.route) };
    if (found.policy) headers['content-security-policy'] = found.policy;
    return new Response(found.body, { status, headers });
  } });
}

const texts = page => page.locator('[data-testid]').allTextContents();

test('only the selected table loads and both labels survive a press', async () => {
  const server = publish(fixture, 'site');
  try {
    for (const [locale, noun, button, table] of [
      ['en-US', 'items', 'Add'],
      ['de-DE', 'Dinge', 'Mehr', 'de'],
      ['de-AT', 'Sachen', 'Add', 'de-AT'],
    ]) {
      const page = await browser.newPage({ locale });
      const requests = [];
      page.on('request', request => {
        if (request.resourceType() === 'fetch') requests.push(new URL(request.url()).pathname);
      });
      try {
        await page.goto(server.url.href);
        await page.getByText('1 ' + noun, { exact: true }).waitFor();
        expect(await texts(page), locale).toEqual(['1 ' + noun, button]);
        await page.getByTestId('run').click();
        expect(await texts(page), locale).toEqual(['2 ' + noun, button]);
        expect(requests, locale).toEqual(table ? ['/exact-texts/' + table + '.json'] : []);
      } finally {
        await page.context().close();
      }
    }
  } finally {
    server.stop(true);
  }
}, 60000);

test('empty catalogs resolve ordered language preferences without loading messages', async () => {
  const app = join(work, 'languages');
  mkdirSync(join(app, 'strings'), { recursive: true });
  cpSync(join(fixture, 'app.json'), join(app, 'app.json'));
  writeFileSync(join(app, 'app.contract'), `component App:
  resource clock = exactTime()
  view:
    column:
      text clock.locale testId="raw"
      text clock.resolvedLocale testId="table"
`);
  for (const tag of ['en', 'ja', 'zh-Hans']) writeFileSync(join(app, 'strings', tag + '.json'), '{}');
  const server = publish(app, 'language-site');
  const page = await browser.newPage({ locale: 'fr-FR' });
  const requests = [];
  page.on('request', request => { if (request.resourceType() === 'fetch') requests.push(request.url()); });
  try {
    const cases = [
      [['fr-FR', 'ja-JP', 'zh-Hans'], 'ja'],
      [['fr-FR', 'ZH-hans-CN', 'ja-JP'], 'zh-Hans'],
      [['fr-FR', 'en-JP', 'ja'], 'en'],
      [['fr-FR', 'ja-' + 'a-'.repeat(100000), 'zh-Hans'], 'zh-Hans'],
      [['fr-FR', 'it'], 'en'],
    ];
    await page.addInitScript(lists => {
      Object.defineProperty(navigator, 'languages', { value: lists[location.search.slice(1)] });
    }, cases.map(([languages]) => languages));
    for (const [i, [, table]] of cases.entries()) {
      await page.goto(server.url.href + '?' + i);
      expect(await texts(page)).toEqual(['fr-FR', table]);
      expect(await page.locator('html').getAttribute('lang')).toBe(table);
    }
    expect(requests).toEqual([]);
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60000);

test('a pending translation leaves the clock and text in the same locale', async () => {
  const app = join(work, 'clock');
  cpSync(fixture, app, { recursive: true });
  writeFileSync(join(app, 'app.contract'), `component App:
  resource clock = exactTime()
  view:
    column:
      text clock.resolvedLocale testId="locale"
      text t("count", n="2") testId="count"
      text t("__proto__") testId="base"
      text t("constructor") testId="fallback"
`);
  const en = join(app, 'strings/en.json');
  writeFileSync(en, JSON.stringify({
    ...JSON.parse(readFileSync(en)),
    ['__proto__']: 'Label </script>',
    constructor: 'Build',
    count: '{ $n } items \\{n\\}',
  }));
  const server = publish(app, 'clock-site', ['--dev']);
  const page = await browser.newPage({ locale: 'de-DE' });
  const pending = Promise.withResolvers();
  const requests = [];
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/exact-texts/*', async route => {
    const path = new URL(route.request().url()).pathname;
    requests.push(path);
    if (path.endsWith('/de.json')) await pending.promise;
    await route.continue();
  });
  const change = (...tags) => page.evaluate(speak, tags);
  const shown = async (locale, count) => {
    await page.getByText(locale, { exact: true }).waitFor();
    expect(await texts(page)).toEqual([locale, count, 'Label </script>', 'Build']);
    expect(await page.locator('html').getAttribute('lang')).toBe(locale);
  };
  try {
    const started = page.waitForRequest('**/exact-texts/de.json');
    await page.goto(server.url.href);
    await started;
    await shown('en', '2 items {n}');
    await change('de-CH');
    await change('fr', 'de-AT');
    await shown('de-AT', '2 Sachen');
    pending.resolve();
    await change('fr', 'DE-de', 'de-AT');
    await shown('de', '2 Dinge');
    await change('fr');
    await shown('en', '2 items {n}');
    await change('de-AT');
    await shown('de-AT', '2 Sachen');
    expect(requests).toEqual(['/exact-texts/de.json', '/exact-texts/de-AT.json']);
    expect(errors).toEqual([]);
  } finally {
    pending.resolve();
    await page.context().close();
    server.stop(true);
  }
}, 60000);

function localized(name, manifest, source, strings) {
  const app = join(work, name);
  mkdirSync(join(app, 'strings'), { recursive: true });
  writeFileSync(join(app, 'app.json'), JSON.stringify({
    ...JSON.parse(readFileSync(join(fixture, 'app.json'))), ...manifest,
  }));
  writeFileSync(join(app, 'app.contract'), source);
  for (const [locale, table] of Object.entries(strings)) {
    writeFileSync(join(app, 'strings', locale + '.json'), JSON.stringify(table));
  }
  return app;
}
const greetings = { en: { hi: 'Hello' }, fr: { hi: 'Bonjour' }, ar: { hi: 'مرحبا' } };
const greeting = clock => `component App:
${clock ? '  resource clock = exactTime()\n' : ''}  view:
    column:
      text t("hi") testId="hi"
${clock ? '      text clock.resolvedLocale testId="locale"\n' : ''}`;
const speak = tags => {
  const languages = Array.isArray(tags) ? tags : [tags];
  Object.defineProperty(navigator, 'language', { value: languages[0], configurable: true });
  Object.defineProperty(navigator, 'languages', { value: languages, configurable: true });
  dispatchEvent(new Event('languagechange'));
  return document.documentElement.lang;
};
const spoken = page => page.getByTestId('hi').evaluate(hi => {
  const root = document.documentElement;
  return {
    hi: hi.textContent,
    lang: (hi.closest('[lang]') ?? hi.getRootNode().host).lang,
    direction: getComputedStyle(hi).direction,
    document: [root.lang, root.dir],
  };
});
const shows = (page, hi) => page.getByText(hi, { exact: true }).waitFor();

// Enough pages for the publisher to split the routes between workers.
const routed = `routes nav:
  home "/" render=build
  item "/item/:id" render=build pages=range(16).map(n => n.toString())

component App:
  resource clock = exactTime()
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      text t("hi") testId="hi"
      text clock.resolvedLocale testId="locale"
      link "Item" href=path("item", "1")
`;
const coldRoute = `routes nav:
  home "/" render=build
  detail "/detail" render=request

component App:
  state expanded = false
  action toggle:
    expanded = !expanded
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      text t("hi") testId="hi"
      if top(nav).name == "home":
        link "Detail" href=path("detail")
        button press=toggle:
          text "Expand"
        if expanded:
          text "More"
      else:
        link "Home" href=path("home")
`;
for (const [kind, source, flags] of [
  ['text', greeting(false)], ['clock', greeting(true)],
  ['development', greeting(false), ['--dev']], ['routed', routed], ['cold route', coldRoute],
]) {
  test(`the document language follows the text (${kind})`, async () => {
    const name = 'spoken-' + kind;
    const app = localized(name, { lang: 'en-GB' }, source, greetings);
    const server = publish(app, name + '-site', flags);
    const errors = [];
    const expectSpoken = async (page, hi, lang, direction) => {
      if (kind === 'clock' || kind === 'routed') {
        await page.waitForFunction(tag => document.querySelector('[data-testid=locale]')?.textContent === tag,
          lang === 'en-GB' ? 'en' : lang);
      } else {
        await shows(page, hi);
      }
      expect(await spoken(page)).toEqual({ hi, lang, direction, document: [lang, direction] });
    };
    try {
      const page = await browser.newPage({ locale: 'ar-EG' });
      page.on('pageerror', error => errors.push(error.message));
      try {
        await page.goto(server.url.href);
        await expectSpoken(page, 'مرحبا', 'ar', 'rtl');
        if (kind === 'cold route') {
          const { result } = JSON.parse(readFileSync(join(work, name + '-site.json')));
          expect(result.regions.entries['index.html'].route).toBe('home');
          await page.getByText('Expand').click();
          await shows(page, 'More');
        }
        if (kind === 'routed') {
          await page.getByText('Item').click();
          await page.waitForURL('**/item/1');
          await expectSpoken(page, 'مرحبا', 'ar', 'rtl');
        }
        // An observer of the label must see the matching language.
        await page.evaluate(() => {
          globalThis.seen = [];
          const hi = document.querySelector('[data-testid=hi]');
          const observer = new MutationObserver(() => seen.push([hi.textContent, document.documentElement.lang]));
          observer.observe(hi, { subtree: true, childList: true, characterData: true });
        });
        const visits = [
          ['fr-FR', 'Bonjour', 'fr', 'ltr'],
          ['fra', 'Hello', 'en-GB', 'ltr'],
          ['ar', 'مرحبا', 'ar', 'rtl'],
          ['en-US', 'Hello', 'en-GB', 'ltr'],
        ];
        for (const [tag, ...expected] of visits) {
          const lang = await page.evaluate(speak, tag);
          // All but the first switch reuse a table already on the page.
          if (tag !== 'fr-FR') expect(lang).toBe(expected[1]);
          await expectSpoken(page, ...expected);
        }
        expect(await page.evaluate(() => seen)).toEqual(visits.map(([, hi, lang]) => [hi, lang]));
      } finally {
        await page.context().close();
      }
      expect(errors).toEqual([]);
    } finally {
      server.stop(true);
    }
  }, 60000);
}

test.each(['text', 'clock'])('a refused route change rolls back the language of a departing field (%s)', async kind => {
  const name = 'blur-' + kind;
  const app = localized(name, {}, `routes nav:
  tab home "/" render=build
  tab other "/other" render=build

component App:
${kind === 'clock' ? '  resource clock = exactTime()\n' : ''}  state message = "waiting"
  action leave:
    message = "blurred"
  action next:
    nav = select(nav, "other")
  view:
    column:
      input value=message blur=leave aria-label="Field"
      text t("hi") testId="hi"
${kind === 'clock' ? '      text clock.resolvedLocale\n' : ''}      button press=next retainFocus=true:
        text "Other"
`, greetings);
  const server = publish(app, name + '-site');
  const page = await browser.newPage({ locale: 'ar' });
  try {
    await page.goto(server.url.href);
    await shows(page, 'مرحبا');
    const result = await page.evaluate(() => {
      const field = document.querySelector('input');
      field.focus();
      field.addEventListener('blur', () => {
        Object.defineProperty(navigator, 'language', { value: 'en' });
        Object.defineProperty(navigator, 'languages', { value: ['en'] });
        dispatchEvent(new Event('languagechange'));
      }, { capture: true, once: true });
      let attempted;
      history.pushState = () => {
        attempted = field.value;
        throw new DOMException('Refused', 'SecurityError');
      };
      document.querySelector('button').click();
      // Read before the queued language change runs.
      const root = document.documentElement;
      return [attempted, field.value, document.querySelector('[data-testid=hi]').textContent, root.lang, root.dir];
    });
    expect(result).toEqual(['blurred', 'waiting', 'مرحبا', 'ar', 'rtl']);
    await shows(page, 'Hello');
    expect(await spoken(page)).toEqual({ hi: 'Hello', lang: 'en', direction: 'ltr', document: ['en', 'ltr'] });
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60000);

test('a clock can select the page language without fetching messages', async () => {
  const app = localized('clock-only', { strings: { base: 'ur' } }, `component App:
  resource clock = exactTime()
  view:
    text clock.resolvedLocale == "ur" ? "سلام" : "Hello" testId="hi"
`, { ur: { hi: 'سلام' }, en: { hi: 'Hello' } });
  const server = publish(app, 'clock-only-site');
  const page = await browser.newPage({ locale: 'en' });
  const requests = [];
  page.on('request', request => {
    if (request.resourceType() === 'fetch') requests.push(request.url());
  });
  try {
    const published = name => readFileSync(join(work, 'clock-only-site', name), 'utf8');
    expect(published('index.html')).toContain('<html lang="ur" dir="rtl">');
    expect(published('404.html')).toContain('<html lang="en">');
    await page.goto(server.url.href);
    await shows(page, 'Hello');
    expect(await spoken(page)).toEqual({ hi: 'Hello', lang: 'en', direction: 'ltr', document: ['en', 'ltr'] });
    await page.evaluate(speak, 'ur-PK');
    await shows(page, 'سلام');
    expect(await spoken(page)).toEqual({ hi: 'سلام', lang: 'ur', direction: 'rtl', document: ['ur', 'rtl'] });
    expect(requests).toEqual([]);
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60000);

test('cold inspection keeps the published text and language', async () => {
  const app = localized('cold', {}, greeting(false), greetings);
  const server = publish(app, 'cold-site', ['--dev']);
  const page = await browser.newPage({ locale: 'ar' });
  try {
    await page.addInitScript(() => {
      globalThis.exactSessionCold = true;
      globalThis.loads = [];
      globalThis.fetch = async url => {
        loads.push(url);
        return Response.json({ hi: 'Translated' });
      };
    });
    await page.goto(server.url.href);
    await page.evaluate(speak, 'fr');
    expect(await page.evaluate(() => loads)).toEqual([]);
    expect(await spoken(page)).toEqual({ hi: 'Hello', lang: 'en', direction: 'ltr', document: ['en', ''] });
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60000);

test('a pending table leaves the document in the base language', async () => {
  const app = localized('pending', {}, greeting(false), greetings);
  const server = publish(app, 'pending-site');
  const page = await browser.newPage({ locale: 'ar-EG' });
  const pending = Promise.withResolvers();
  await page.route('**/exact-texts/*', async route => {
    await pending.promise;
    await route.continue();
  });
  try {
    const started = page.waitForRequest('**/exact-texts/ar.json');
    await page.goto(server.url.href);
    await started;
    expect(await spoken(page)).toEqual({ hi: 'Hello', lang: 'en', direction: 'ltr', document: ['en', ''] });
    pending.resolve();
    await shows(page, 'مرحبا');
    expect(await spoken(page)).toEqual({ hi: 'مرحبا', lang: 'ar', direction: 'rtl', document: ['ar', 'rtl'] });
  } finally {
    pending.resolve();
    await page.context().close();
    server.stop(true);
  }
}, 60000);

for (const [kind, base, hostLang, hostDir, shadow] of [
  ['fragment', 'ur', 'nl', 'ltr', false], ['fragment', 'ur', 'nl', 'ltr', true],
  ['embed', 'ur', 'nl', 'ltr', false], ['embed', 'fr', 'ar', 'rtl', true],
]) {
  const name = [kind, base, shadow ? 'shadow' : 'light'].join('-');
  test(`${name} sets its own language and direction inside ${hostLang}`, async () => {
    const hi = base === 'ur' ? 'سلام' : 'Bonjour';
    const direction = base === 'ur' ? 'rtl' : 'ltr';
    const app = localized(name, { strings: { base } }, greeting(false), {
      [base]: { hi }, en: { hi: 'Hello' },
    });
    const site = build(app, name + '-site', kind === 'embed' ? ['--embed'] : ['--fragment', 'greeting']);
    let inside = kind === 'fragment' ? readFileSync(join(site, 'index.html'), 'utf8') : '';
    if (kind === 'fragment' && shadow) inside = `<template shadowrootmode="open">${inside}</template>`;
    const script = kind === 'embed'
      ? '<script type="module">import { mount } from "/index.js";'
        + `mount(document.getElementById("greeting"), { shadow: ${shadow} });</script>`
      : '';
    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === '/') return new Response(
        `<!doctype html><html lang="${hostLang}" dir="${hostDir}"><meta charset="utf-8"><body><div id="greeting">${inside}</div>${script}</body></html>`,
        { headers: { 'content-type': 'text/html' } });
      const file = Bun.file(join(site, path));
      return await file.exists() ? new Response(file) : new Response(null, { status: 404 });
    } });
    const page = await browser.newPage({ locale: 'ja' });
    try {
      await page.goto(server.url.href);
      await shows(page, hi);
      const initial = { hi, lang: base, direction, document: [hostLang, hostDir] };
      expect(await spoken(page)).toEqual(initial);
      await page.evaluate(speak, 'en-US');
      await shows(page, 'Hello');
      expect(await spoken(page)).toEqual({ hi: 'Hello', lang: 'en', direction: 'ltr', document: [hostLang, hostDir] });
      await page.evaluate(speak, base);
      await shows(page, hi);
      expect(await spoken(page)).toEqual(initial);
    } finally {
      await page.context().close();
      server.stop(true);
    }
  }, 60000);
}

test('a literal route activates only when it reads the locale', async () => {
  const app = join(work, 'routes');
  cpSync(fixture, app, { recursive: true });
  writeFileSync(join(app, 'app.contract'), `routes nav:
  home "/" render=build
  about "/about" render=build

component App:
  view:
    column:
      if top(nav).name == "about":
        text t("add")
      else:
        link href=path("about"):
          text "About"
`);
  const server = publish(app, 'routed');
  const page = await browser.newPage({ locale: 'de-DE' });
  try {
    await page.goto(server.url.href);
    expect(await page.locator('script').count()).toBe(0);
    const { result } = JSON.parse(readFileSync(join(work, 'routed.json')));
    expect(result.static_route_reasons['about/index.html'].slot).toBe('#locale');
    await page.getByText('About').click();
    await page.getByText('Mehr').waitFor();
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60000);

const preference = () => localStorage.getItem('exact:locale:dev.exact.web.texts');

// Wait for the first frame after the response has been parsed, even on a refused turn.
function observeTable(page) {
  return page.evaluate(() => {
    const parse = Response.prototype.json;
    window.settled = new Promise(resolve => {
      Response.prototype.json = async function() {
        const table = await parse.call(this);
        requestAnimationFrame(() => resolve());
        return table;
      };
    });
  });
}

async function picker(name, source, check) {
  const app = join(work, name);
  cpSync(fixture, app, { recursive: true });
  writeFileSync(join(app, 'app.contract'), source);
  const manifest = join(app, 'app.json');
  writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest)), lang: 'fr' }));
  const server = publish(app, name + '-site');
  const page = await browser.newPage({ locale: 'en-US' });
  const errors = [], requests = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('request', request => {
    if (request.resourceType() === 'fetch') requests.push(new URL(request.url()).pathname);
  });
  try {
    await check(page, server.url, requests);
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    server.stop(true);
  }
}

test('setLocale commits a choice once, ignores late tables after reset and survives reload', async () => {
  await picker('picker', `component App:
  resource clock = exactTime()
  state invalid = "bad_tag"
  action german:
    setLocale("de-AT")
    setLocale("de-DE")
  action system:
    setLocale("")
  action refused:
    setLocale("de-AT")
    setLocale(invalid)
  view:
    column:
      text t("count", n="1") testId="label"
      button press=german testId="german":
        text t("add")
      text clock.resolvedLocale testId="resolved"
      button "System" press=system
      button "Refused" press=refused
`, async (page, url, requests) => {
    const press = name => page.getByRole('button', { name, exact: true }).click();
    const german = () => page.getByTestId('german').click();
    const shown = async (label, button, locale) => {
      await page.getByText(label, { exact: true }).waitFor();
      expect(await texts(page)).toEqual([label, button, locale]);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe(locale);
    };
    const pending = Promise.withResolvers();
    await page.route('**/exact-texts/de.json', async route => {
      await pending.promise;
      await route.continue();
    });
    try {
      await page.goto(url.href);
      await shown('1 items', 'Add', 'en');
      await page.evaluate(() => {
        window.writes = [];
        const set = Storage.prototype.setItem;
        Storage.prototype.setItem = function(key, value) {
          window.writes.push(value);
          return set.call(this, key, value);
        };
      });
      await observeTable(page);
      await press('Refused');
      expect(await page.evaluate(preference)).toBeNull();
      const started = page.waitForRequest('**/exact-texts/de.json');
      await german();
      await started;
      await german();
      expect(await page.evaluate(() => window.writes)).toEqual(['de-DE']);
      await press('System');
      expect(await page.evaluate(preference)).toBeNull();
      pending.resolve();
      await page.evaluate(() => window.settled);
      await shown('1 items', 'Add', 'en');
      await german();
      await shown('1 Dinge', 'Mehr', 'de');
      expect(requests).toEqual(['/exact-texts/de.json']);
      expect(await page.evaluate(preference)).toBe('de-DE');
      await page.reload();
      await shown('1 Dinge', 'Mehr', 'de');
      await page.evaluate(() => {
        Object.defineProperty(navigator, 'language', { value: 'fr-FR' });
        Object.defineProperty(navigator, 'languages', { value: ['fr-FR', 'de-AT'] });
        dispatchEvent(new Event('languagechange'));
      });
      await shown('1 Dinge', 'Mehr', 'de');
      await press('System');
      await shown('1 Sachen', 'Add', 'de-AT');
      expect(await page.evaluate(preference)).toBeNull();
      await page.reload();
      await shown('1 items', 'Add', 'en');
    } finally {
      pending.resolve();
    }
  });
}, 60000);

test('a long page without translated labels restores its choice before input', async () => {
  await picker('switch-only', `routes nav:
  home "/" render=build
component App:
  state count = 1
  action change:
    setLocale("de")
  view:
    column:
      button "Switch" press=change
${Array.from({ length: 320 }, (_, i) => `      if count > ${i}:\n        text \`Row ${i} of a long page, now \${count}\``).join('\n')}
`, async (page, url, requests) => {
    await page.addInitScript(() => localStorage.setItem('exact:locale:dev.exact.web.texts', 'de-AT-1901'));
    await page.goto(url.href);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de-AT');
    await page.getByText('Switch').click();
    expect(await page.evaluate(preference)).toBe('de');
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    expect(requests).toEqual([]);
  });
}, 60000);

test('a clock without translated labels follows a valid choice without loading a table', async () => {
  await picker('picker-clock', `component App:
  resource clock = exactTime()
  action change:
    setLocale("DE-ch")
  view:
    column:
      text clock.resolvedLocale
      button "Switch" press=change
`, async (page, url, requests) => {
    await page.addInitScript(() => {
      localStorage.setItem('exact:locale:dev.exact.web.texts', 'de--AT');
    });
    const response = await page.goto(url.href);
    expect((await response.text()).match(/<html lang="([^"]+)"/)?.[1]).toBe('en');
    await page.getByText('en', { exact: true }).waitFor();
    await page.getByText('Switch').click();
    await page.getByText('de', { exact: true }).waitFor();
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    expect(requests).toEqual([]);
  });
}, 60000);

test('a picker on the settings route changes the language on the home route', async () => {
  await picker('settings', `routes nav:
  home "/" render=build
  settings "/settings" render=build
component App:
  action change:
    setLocale("de")
  view:
    column:
      text t("add")
      if top(nav).name == "settings":
        button "Switch" press=change
`, async (page, url) => {
    const settings = new URL('/settings', url).href;
    await page.goto(settings);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('en');
    await page.getByText('Switch').click();
    await page.getByText('Mehr').waitFor();
    await page.goto(url.href);
    await page.getByText('Mehr').waitFor();
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    expect(await page.getByText('Switch').count()).toBe(0);
    await page.addInitScript(() => {
      Object.defineProperty(window, 'localStorage', { get() { throw new DOMException('Disabled', 'SecurityError'); } });
    });
    await page.goto(settings);
    await page.getByText('Add').waitFor();
    await page.getByText('Switch').click();
    await page.getByText('Mehr').waitFor();
  });
}, 60000);

for (const clock of [true, false]) {
  test(`a failed fetch and refused render retry ${clock ? 'with' : 'without'} a clock`, async () => {
    await picker('retry-' + clock, `component App:
  ${clock ? 'resource clock = exactTime()' : ''}
  state allowed = false
  derive value = 10 / ((${clock ? 'clock.resolvedLocale == "de"' : 't("add") == "Mehr"'} && !allowed) ? 0 : 1)
  action change:
    setLocale("de")
  action allow:
    allowed = true
  view:
    column:
      ${clock ? 'text clock.resolvedLocale testId="locale"' : ''}
      text t("add") testId="label"
      text value.toString()
      button "Switch" press=change
      button "Allow" press=allow
`, async (page, url, requests) => {
      await page.route('**/exact-texts/de.json', route => route.fulfill({ status: 503 }), { times: 1 });
      await page.goto(url.href);
      const failed = page.waitForEvent('console', message => message.text().includes('did not load'));
      const press = () => page.getByText('Switch').click();
      await press();
      await failed;
      expect(await page.evaluate(preference)).toBe('de');
      await observeTable(page);
      await press();
      await page.evaluate(() => window.settled);
      expect(await texts(page)).toEqual(clock ? ['en', 'Add'] : ['Add']);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('en');
      await page.getByText('Allow').click();
      expect(await texts(page)).toEqual(clock ? ['de', 'Mehr'] : ['Mehr']);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
      expect(requests).toEqual(['/exact-texts/de.json', '/exact-texts/de.json']);
    });
  }, 60000);
}

test('a gated clock publishes a ready language when it opens', async () => {
  await picker('gated', `component App:
  state enabled = false
  resource clock = exactTime() when enabled
  action change:
    setLocale("de")
  action open:
    enabled = true
  view:
    column:
      text clock.resolvedLocale testId="locale"
      text t("add") testId="label"
      button "Switch" press=change
      button "Enable" press=open
`, async (page, url) => {
    await page.goto(url.href);
    await observeTable(page);
    await page.getByText('Switch').click();
    await page.evaluate(() => window.settled);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('en');
    expect(await texts(page)).toEqual(['', 'Add']);
    await page.getByText('Enable').click();
    expect(await texts(page)).toEqual(['de', 'Mehr']);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
  });
}, 60000);

for (const clock of [true, false]) {
  test(`a route guard sees the new language on replay ${clock ? 'with' : 'without'} a clock`, async () => {
    // The mutation selects a shared session. The detail view loads in its own module.
    await picker('redirect-' + clock, `routes nav:
  home "/":
    when allowed else redirect settings
  settings "/settings"
  notfound
type Reply = { ok: bool }
component App:
  ${clock ? 'resource clock = exactTime()' : ''}
  derive allowed = t("add") == "Add"
  mutation saved as shape Reply
  action change:
    setLocale("de")
  view:
    column:
      ${clock ? 'text clock.resolvedLocale testId="locale"' : ''}
      text t("add") testId="label"
      button "Switch" press=change
      if top(nav).name == "settings":
        column:
          text "Detail"
          text "${'x'.repeat(1300)}"
`, async (page, url) => {
      await page.goto(url.href);
      const view = page.waitForRequest('**/regions/*.js');
      await page.getByText('Switch').click();
      await view;
      await page.getByText('Detail').waitFor();
      expect(await texts(page)).toEqual(clock ? ['de', 'Mehr'] : ['Mehr']);
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    });
  }, 60000);
}

test('a scriptless route keeps the manifest language beside a live picker', async () => {
  await picker('static', `routes nav:
  home "/" render=build
  settings "/settings" render=build
component App:
  action change:
    setLocale("de")
  view:
    column:
      if top(nav).name == "settings":
        button "Switch" press=change
      else:
        text "Accueil"
`, async (page, url) => {
    await page.goto(new URL('/settings', url).href);
    await page.getByText('Switch').click();
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
    await page.goto(url.href);
    expect(await page.locator('script').count()).toBe(0);
    expect(await page.evaluate(() => document.documentElement.lang)).toBe('fr');
  });
}, 60000);

test('a choice made on a request route reaches home during a pending fetch', async () => {
  await picker('request', `routes nav:
  home "/" render=build
  settings "/settings" render=request
  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  action change:
    setLocale("de")
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      link href="/":
        text "Home"
      link href="/settings":
        text "Settings"
      if top(nav).name == "home":
        text t("add") testId="label"
      if top(nav).name == "settings":
        button "Switch" press=change
`, async (page, url, requests) => {
    const pending = Promise.withResolvers();
    await page.route('**/exact-texts/de.json', async route => {
      await pending.promise;
      await route.continue();
    });
    try {
      await page.goto(url.href);
      await page.getByText('Settings').click();
      const started = page.waitForRequest('**/exact-texts/de.json');
      await page.getByText('Switch').click();
      await started;
      expect(await page.evaluate(preference)).toBe('de');
      await page.getByText('Home').click();
      await page.getByText('Add', { exact: true }).waitFor();
      pending.resolve();
      await page.getByText('Mehr', { exact: true }).waitFor();
      expect(await page.evaluate(() => document.documentElement.lang)).toBe('de');
      expect(requests).toEqual(['/exact-texts/de.json']);
      await page.reload();
      await page.getByText('Mehr', { exact: true }).waitFor();
    } finally {
      pending.resolve();
    }
  });
}, 60000);

test('a language picker changes direction with the selected table and reset', async () => {
  const app = localized('directions', { lang: 'fr' }, `component App:
  resource clock = exactTime()
  action arabic:
    setLocale("ar-EG")
  action system:
    setLocale("")
  view:
    column:
      text t("hi") testId="hi"
      text clock.resolvedLocale testId="locale"
      button "Arabic" press=arabic
      button "System" press=system
`, greetings);
  const server = publish(app, 'directions-site');
  const page = await browser.newPage({ locale: 'en' });
  try {
    await page.goto(server.url.href);
    expect(await spoken(page)).toEqual({ hi: 'Hello', lang: 'en', direction: 'ltr', document: ['en', ''] });
    for (const [button, hi, lang, direction] of [
      ['Arabic', 'مرحبا', 'ar', 'rtl'], ['System', 'Hello', 'en', 'ltr'],
    ]) {
      await page.getByText(button, { exact: true }).click();
      await shows(page, hi);
      expect(await page.getByTestId('locale').textContent()).toBe(lang);
      expect(await spoken(page)).toEqual({ hi, lang, direction, document: [lang, direction] });
    }
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60000);
