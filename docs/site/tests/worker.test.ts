import { expect, test } from 'bun:test';
import { prefersMarkdown as serverPrefersMarkdown } from '../../../scripts/origin.mjs';
import { site as siteConfig } from '../constants/site.ts';
import { collect, visitor } from '../worker/analytics.ts';
import createWorker, { prefersMarkdown } from '../worker/index.ts';

const HTML = { 'Content-Type': 'text/html; charset=utf-8' };
const MARKDOWN = { 'Content-Type': 'text/markdown; charset=utf-8' };
const JSON_TYPE = 'application/json; charset=utf-8';
const discovery = { Link: '</llms.txt>; rel="llms-txt"', 'X-Llms-Txt': '/llms.txt' };
// Pages' answers: a file at its path, a page at its path without .html, and 404.html for anything else.
const FILES: Record<string, [string, Record<string, string>]> = {
  '/': ['home page', HTML],
  '/index.md': ['# Home', MARKDOWN],
  '/start': ['start page', HTML],
  '/start.md': ['# Start', MARKDOWN],
  '/.exact/install/': ['install page', HTML],
  '/404.md': ['# Page not found', MARKDOWN],
  '/app.plan': ['plan', { 'Content-Type': 'application/octet-stream' }],
  '/sitemap.md': ['# Sitemap', MARKDOWN],
};
const worker = createWorker(['/', '/start']);
const env = {
  ASSETS: {
    async fetch(request: Request) {
      const { pathname } = new URL(request.url);
      if (pathname === '/start/') return new Response(null, { status: 301, headers: { Location: '/start' } });
      const [body, headers] = FILES[pathname] ?? [];
      if (body === undefined) return new Response('not found page', { status: 404, headers: { ...HTML, ...discovery } });
      if (request.headers.get('If-None-Match') === '"current"') return new Response(null, { status: 304, headers });
      return new Response(body, { headers });
    },
  },
};

async function get(path: string, headers: Record<string, string> = {}, origin = 'https://docs.example.com') {
  const response = await worker.fetch(new Request(origin + path, { headers }), env);
  return { status: response.status, type: response.headers.get('Content-Type'), vary: response.headers.get('Vary'), location: response.headers.get('Location'), robots: response.headers.get('X-Robots-Tag'), body: await response.text() };
}
const asksMarkdown = { Accept: 'text/markdown, text/html;q=0.8' };
const asksHtml = { Accept: 'text/html' };
const asksJson = { Accept: 'application/json' };
const fetcher = { 'User-Agent': 'Claude-User/1.0' };

test('a request that prefers text/markdown gets the page as Markdown, and any other its HTML', async () => {
  expect(await get('/start', asksMarkdown)).toMatchObject({ status: 200, type: MARKDOWN['Content-Type'], body: '# Start' });
  expect(await get('/', asksMarkdown)).toMatchObject({ status: 200, body: '# Home' });
  expect(await get('/start', { Accept: 'text/html, text/markdown;q=0.5' })).toMatchObject({ status: 200, type: HTML['Content-Type'], body: 'start page' });
  expect(await get('/start.md')).toMatchObject({ status: 200, vary: null, body: '# Start' });
  expect(await get('/.exact/install/', asksMarkdown)).toMatchObject({ status: 200, vary: 'Accept', body: 'install page' });
  expect(await get('/app.plan', asksMarkdown)).toMatchObject({ status: 200, vary: null, body: 'plan' });
});

test('both page representations vary by Accept and User-Agent, including 304 responses', async () => {
  for (const headers of [asksHtml, asksMarkdown, { ...asksHtml, ...fetcher }]) {
    expect(await get('/start', headers)).toMatchObject({ status: 200, vary: 'Accept, User-Agent' });
    expect(await get('/start', { ...headers, 'If-None-Match': '"current"' })).toMatchObject({ status: 304, vary: 'Accept, User-Agent' });
  }
});

test('an agent that fetches a page for a person in a chat gets its Markdown without asking', async () => {
  for (const agent of ['Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; ChatGPT-User/1.0; +https://openai.com/bot', 'Claude-User/1.0', 'Perplexity-User/1.0']) {
    expect(await get('/start', { ...asksHtml, 'User-Agent': agent })).toMatchObject({ status: 200, type: MARKDOWN['Content-Type'], body: '# Start' });
  }
  expect(await get('/start', { ...asksMarkdown, ...fetcher })).toMatchObject({ body: '# Start' });
});

test('a chat fetcher can omit Accept or send a wildcard range', async () => {
  expect(await get('/start', fetcher)).toMatchObject({ type: MARKDOWN['Content-Type'], body: '# Start' });
  expect(await get('/start', { ...fetcher, Accept: '*/*' })).toMatchObject({ type: MARKDOWN['Content-Type'], body: '# Start' });
});

test('a chat fetcher leaves a trailing slash for Pages to redirect', async () => {
  expect(await get('/start/', { ...asksHtml, ...fetcher })).toMatchObject({ status: 301, location: '/start' });
});

test('a chat fetcher leaves a standalone Markdown file at its own URL', async () => {
  expect(await get('/sitemap', { ...asksHtml, ...fetcher })).toMatchObject({ status: 404, type: HTML['Content-Type'] });
  expect(await get('/sitemap.md', { ...asksHtml, ...fetcher })).toMatchObject({ status: 200, body: '# Sitemap' });
});

test('a chat fetcher gets the Pages answer for installation and missing paths', async () => {
  expect(await get('/.exact/install/', fetcher)).toMatchObject({ status: 200, vary: 'Accept', body: 'install page' });
  expect(await get('/nope', fetcher)).toMatchObject({ status: 404, type: HTML['Content-Type'], body: 'not found page' });
});

test('a chat fetcher matches by its whole product name', async () => {
  for (const agent of ['ClaudeBot/1.0', 'Claude-User-Crawler/1.0', 'My-Perplexity-User/1.0', 'Claude-User.Crawler/1.0', 'Other/Claude-User']) {
    expect(await get('/start', { ...asksHtml, 'User-Agent': agent })).toMatchObject({ type: HTML['Content-Type'], body: 'start page' });
  }
});

test('a path nothing answers gets 404.md where Markdown was asked for', async () => {
  const missing = { status: 404, type: MARKDOWN['Content-Type'], body: '# Page not found' };
  expect(await get('/nope', asksMarkdown)).toMatchObject({ ...missing, vary: 'Accept' });
  expect(await get('/nope.md')).toMatchObject(missing);
  expect(await get('/nope')).toMatchObject({ status: 404, type: HTML['Content-Type'], body: 'not found page' });
  expect(await get('/nope.md', { 'If-None-Match': '"current"' })).toMatchObject(missing);
  expect(await get('/nope', { ...asksMarkdown, 'If-None-Match': '"current"' })).toMatchObject(missing);
});

test('a path nothing answers gets a JSON 404 where JSON was asked for', async () => {
  const response = await worker.fetch(new Request('https://docs.example.com/nope', { headers: asksJson }), env);
  expect([response.status, response.headers.get('Content-Type'), response.headers.get('Vary')]).toEqual([404, JSON_TYPE, 'Accept']);
  expect(await response.json()).toMatchObject({ error: { status: 404, code: 'not_found' }, links: { index: 'https://docs.example.com/llms.txt', sitemap: 'https://docs.example.com/sitemap.md', home: 'https://docs.example.com/' } });
  const html = { status: 404, type: HTML['Content-Type'], body: 'not found page' };
  expect(await get('/nope', { Accept: 'text/html, application/json;q=0.9' })).toMatchObject(html);
  expect(await get('/nope', { Accept: '*/*' })).toMatchObject(html);
  expect(await get('/nope', { Accept: 'application/json, text/markdown' })).toMatchObject({ status: 404, type: MARKDOWN['Content-Type'], body: '# Page not found' });
  expect(await get('/start', asksJson)).toMatchObject({ status: 406, type: JSON_TYPE });
});

test('a JSON HEAD 404 carries the discovery headers and has an empty body', async () => {
  const request = new Request('https://docs.example.com/nope', { method: 'HEAD', headers: asksJson });
  const response = await worker.fetch(request, env);
  expect([response.status, response.headers.get('Content-Type'), response.headers.get('Vary')]).toEqual([404, JSON_TYPE, 'Accept']);
  expect([response.headers.get('Link'), response.headers.get('X-Llms-Txt')]).toEqual([discovery.Link, discovery['X-Llms-Txt']]);
  expect(await response.text()).toBe('');
});

test('a JSON 404 replaces the asset fallback regardless of its content type and cancels its body', async () => {
  let cancelled = false;
  const body = new ReadableStream({ cancel() { cancelled = true; } });
  const assets = { ASSETS: { async fetch() { return new Response(body, { status: 404, headers: MARKDOWN }); } } };
  const request = new Request('https://docs.example.com/nope', { headers: asksJson });
  const response = await createWorker(['/nope']).fetch(request, assets);
  expect([response.status, response.headers.get('Content-Type'), response.headers.get('Vary'), cancelled]).toEqual([404, JSON_TYPE, 'Accept, User-Agent', true]);
});

test('a JSON 404 keeps the asset 404\'s other headers and answers when its body has failed', async () => {
  const body = new ReadableStream({ start(controller) { controller.error(new Error('broken')); } });
  const pagesHeaders = { ...HTML, ...discovery, 'Access-Control-Allow-Origin': '*', 'Cache-Control': 'no-store', ETag: '"404"' };
  const assets = { ASSETS: { async fetch() { return new Response(body, { status: 404, headers: pagesHeaders }); } } };
  const response = await worker.fetch(new Request('https://docs.example.com/nope', { headers: asksJson }), assets);
  expect([response.status, response.headers.get('Content-Type'), response.headers.get('Access-Control-Allow-Origin'), response.headers.get('Cache-Control'), response.headers.get('ETag')])
    .toEqual([404, JSON_TYPE, '*', 'no-store', null]);
  expect((await response.json()).error.code).toBe('not_found');
});

test('Accept delimiters inside quoted parameters stay in the parameter', async () => {
  expect(await get('/nope', { Accept: 'text/html, text/plain;note="a,application/json,b"' })).toMatchObject({ status: 404, type: HTML['Content-Type'] });
  expect(await get('/nope', { Accept: 'text/markdown;note="a;q=0;b", text/html;q=0.8' })).toMatchObject({ status: 404, type: MARKDOWN['Content-Type'] });
});

test('an Accept range for another charset does not apply, and one with parameters outranks one without', async () => {
  expect(await get('/nope', { Accept: 'text/html;charset=iso-8859-1;q=0, text/html, application/json;q=0.5' })).toMatchObject({ status: 404, type: HTML['Content-Type'] });
  expect(await get('/nope', { Accept: 'text/html, text/html;charset="UTF-8";q=0, application/json;q=0.5' })).toMatchObject({ status: 404, type: JSON_TYPE });
  expect(await get('/start', { Accept: 'text/markdown;variant=GFM, text/html;q=0.8' })).toMatchObject({ status: 200, type: MARKDOWN['Content-Type'] });
});

test('JSON quality comes from the most specific matching Accept range', async () => {
  expect(await get('/nope', { Accept: 'application/*, text/html;q=0' })).toMatchObject({ status: 404, type: JSON_TYPE });
  expect(await get('/nope', { Accept: 'application/*, application/json;q=0, text/html;q=0.5' })).toMatchObject({ status: 404, type: HTML['Content-Type'] });
  expect(await get('/nope', { Accept: '*/*, text/html;q=0' })).toMatchObject({ status: 404, type: JSON_TYPE });
});

test('JSON wins a missing page when it ranks above Markdown', async () => {
  expect(await get('/nope', { Accept: 'application/json, text/markdown;q=0.5' })).toMatchObject({ status: 404, type: JSON_TYPE });
  expect(await get('/nope', { Accept: 'application/json;q=0.5, text/markdown' })).toMatchObject({ status: 404, type: MARKDOWN['Content-Type'], body: '# Page not found' });
  expect(await get('/start', { Accept: 'application/json, text/markdown;q=0.5' })).toMatchObject({ status: 200, type: MARKDOWN['Content-Type'], body: '# Start' });
});

test('a missing file is answered as a missing page is, and a missing .json path with JSON when Accept prefers no type', async () => {
  const json = await get('/nope.png', asksJson);
  expect([json.status, json.type, json.vary, JSON.parse(json.body).error.code]).toEqual([404, JSON_TYPE, 'Accept', 'not_found']);
  expect(await get('/nope.png', asksMarkdown)).toMatchObject({ status: 404, type: MARKDOWN['Content-Type'], vary: 'Accept', body: '# Page not found' });
  expect(await get('/nope.png')).toMatchObject({ status: 404, type: HTML['Content-Type'], vary: 'Accept', body: 'not found page' });
  for (const headers of [{}, { Accept: '*/*' }]) expect(await get('/.well-known/mcp.json', headers)).toMatchObject({ status: 404, type: JSON_TYPE, vary: 'Accept' });
  expect(await get('/openapi.json', asksHtml)).toMatchObject({ status: 404, type: HTML['Content-Type'], body: 'not found page' });
  expect(await get('/app.plan', asksJson)).toMatchObject({ status: 200, vary: null, body: 'plan' });
});

test('a request that is not a GET or a HEAD is not negotiated', async () => {
  const response = await worker.fetch(new Request('https://docs.example.com/start', { method: 'POST', body: 'text', headers: asksMarkdown }), env);
  expect([response.status, response.headers.get('Vary'), await response.text()]).toEqual([200, null, 'start page']);
  const missing = await worker.fetch(new Request('https://docs.example.com/nope', { method: 'POST', headers: asksJson }), env);
  expect([missing.status, missing.headers.get('Content-Type'), missing.headers.get('Vary'), await missing.text()]).toEqual([404, HTML['Content-Type'], null, 'not found page']);
});

test('a page answers 406 with its HTML and Markdown URLs when Accept names no type the site serves', async () => {
  for (const accept of ['application/x-content-negotiation-probe', 'image/png', 'text/plain', 'text/html;q=0, */*;q=0']) {
    expect(await get('/start', { Accept: accept })).toEqual({
      status: 406,
      type: 'text/plain; charset=utf-8',
      vary: 'Accept, User-Agent',
      location: null,
      robots: 'noindex',
      body: 'This page is available as text/html and text/markdown only. Send an Accept header that includes one of them.\n\ntext/html: https://docs.example.com/start\ntext/markdown: https://docs.example.com/start.md\n',
    });
  }
  expect((await get('/', { Accept: 'image/png' })).body).toContain('text/html: https://docs.example.com/\ntext/markdown: https://docs.example.com/index.md\n');
  const json = await get('/start', asksJson);
  expect([json.status, json.type, JSON.parse(json.body)]).toEqual([406, JSON_TYPE, {
    error: { status: 406, code: 'not_acceptable', message: 'This page is available as text/html and text/markdown only. Send an Accept header that includes one of them.' },
    links: { html: 'https://docs.example.com/start', markdown: 'https://docs.example.com/start.md' },
  }]);
  const head = await worker.fetch(new Request('https://docs.example.com/start', { method: 'HEAD', headers: asksJson }), env);
  expect([head.status, head.headers.get('Content-Type'), await head.text()]).toEqual([406, JSON_TYPE, '']);
});

test('a page still answers no Accept, a wildcard, a browser, and a chat fetcher that asks for another type', async () => {
  for (const accept of [undefined, '', ' ', '*/*', 'text/*', 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8', 'application/json, */*;q=0.1']) {
    expect([accept, await get('/start', accept === undefined ? {} : { Accept: accept })]).toMatchObject([accept, { status: 200, body: 'start page' }]);
  }
  expect(await get('/start', { ...asksJson, ...fetcher })).toMatchObject({ status: 200, type: MARKDOWN['Content-Type'], body: '# Start' });
});

test('files, Markdown URLs, other paths and missing pages ignore an Accept the site cannot serve', async () => {
  expect(await get('/app.plan', asksJson)).toMatchObject({ status: 200, body: 'plan' });
  expect(await get('/start.md', asksJson)).toMatchObject({ status: 200, body: '# Start' });
  expect(await get('/.exact/install/', { Accept: 'image/png' })).toMatchObject({ status: 200, body: 'install page' });
  expect(await get('/nope', { Accept: 'image/png' })).toMatchObject({ status: 404, type: HTML['Content-Type'], body: 'not found page' });
  expect(await get('/nope', asksJson)).toMatchObject({ status: 404, type: JSON_TYPE });
});

test('a page\'s Markdown copy names the page as its canonical URL, and other Markdown files name none', async () => {
  const link = async (path: string, method = 'GET') => (await worker.fetch(new Request(`https://docs.example.com${path}`, { method }), env)).headers.get('Link');
  const canonical = (path: string) => (siteConfig.origin ? `<${siteConfig.origin}${path}>; rel="canonical"` : null);
  for (const method of ['GET', 'HEAD']) {
    expect(await link('/start.md', method)).toBe(canonical('/start'));
    expect(await link('/index.md', method)).toBe(canonical('/'));
  }
  for (const path of ['/sitemap.md', '/404.md', '/nope.md']) expect([path, await link(path)]).toEqual([path, null]);
});

test('the worker and the server read Accept alike', () => {
  for (const accept of ['', '*/*', 'text/html', 'text/markdown', 'text/markdown, */*', 'text/markdown;q=0.9, text/html', 'text/markdown;q=0.5, text/*;q=0.5', 'TEXT/MARKDOWN ; Q=0.7, */*;q=0.8', 'text/markdown;q=0, */*', 'text/plain, text/markdown;q=0.1', 'text/markdown;q=0, text/markdown', 'text/markdown, text/markdown;q=0', 'text/html;q=0, text/html, text/markdown;q=0.5']) {
    expect([accept, prefersMarkdown(accept)]).toEqual([accept, serverPrefersMarkdown(accept)]);
  }
});

test('only the site origin is indexed', async () => {
  const { site } = await import('../constants/site.ts');
  expect((await get('/start', {}, 'https://pr-12.exact-docs.pages.dev')).robots).toBe('noindex');
  if (site.origin) expect((await get('/start', {}, site.origin)).robots).toBeNull();
});

const HOST = 'exact.expo.dev';
const UA = 'Mozilla/5.0 (Macintosh) Safari/605.1.15';
function posted(event: unknown, { host = HOST, method = 'POST', agent = UA }: { host?: string; method?: string; agent?: string } = {}) {
  const request = new Request(`https://${host}/_event`, { method, headers: { 'User-Agent': agent, 'CF-Connecting-IP': '203.0.113.7' }, body: method === 'POST' ? JSON.stringify(event) : undefined });
  Object.defineProperty(request, 'cf', { value: { country: 'NL', regionCode: 'NH', city: 'Amsterdam' } });
  return request;
}
const view = { name: 'page_view', session: 42, params: { page_location: `https://${HOST}/start`, page_title: 'Start', page_referrer: 'https://www.google.com/search?q=private' } };

async function forwarded(request: Request, env: { GA4_API_SECRET?: string } = { GA4_API_SECRET: 'secret' }) {
  const sent: { url: string; body: any }[] = [];
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string, init: RequestInit) => { sent.push({ url: String(url), body: JSON.parse(String(init.body)) }); return new Response(null, { status: 204 }); }) as typeof fetch;
  try {
    const response = await collect(request, env, new URL(request.url), HOST);
    return { status: response.status, sent };
  } finally { globalThis.fetch = real; }
}

test('an analytics event goes to GA4 with a daily visitor digest, its allowed parameters and a coarse location', async () => {
  const { status, sent } = await forwarded(posted({ ...view, params: { ...view.params, email: 'a@example.com' } }));
  expect(status).toBe(204);
  expect(sent.length).toBe(1);
  expect(sent[0].url).toBe('https://www.google-analytics.com/mp/collect?measurement_id=G-L6GVXZ5W6J&api_secret=secret');
  expect(sent[0].body).toEqual({
    client_id: expect.stringMatching(/^\d+\.\d+$/),
    user_location: { country_id: 'NL', region_id: 'NL-NH', city: 'Amsterdam' },
    events: [{ name: 'page_view', params: { session_id: 42, engagement_time_msec: 1, page_location: `https://${HOST}/start`, page_title: 'Start', page_referrer: 'https://www.google.com/search' } }],
  });
  expect(JSON.stringify(sent[0].body)).not.toContain('203.0.113.7');
});

test('the visitor digest changes with the day, the address, the browser and the secret', async () => {
  const id = (secret: string, day: string, address: string, agent: string) => visitor(secret, day, address, agent);
  const base = await id('secret', '2026-12-02', '203.0.113.7', UA);
  expect(await id('secret', '2026-12-02', '203.0.113.7', UA)).toBe(base);
  for (const other of [id('secret', '2026-12-03', '203.0.113.7', UA), id('secret', '2026-12-02', '203.0.113.8', UA), id('secret', '2026-12-02', '203.0.113.7', 'Mozilla/5.0 Firefox'), id('other', '2026-12-02', '203.0.113.7', UA)]) {
    expect(await other).not.toBe(base);
  }
});

test('analytics forwards nothing without the secret, from another host, from automation, or for an event the site does not send', async () => {
  const cases: [string, Request, { GA4_API_SECRET?: string }?][] = [
    ['no secret', posted(view), {}],
    ['a preview host', posted(view, { host: 'pr-1.exact-docs.pages.dev' })],
    ['headless Chrome', posted(view, { agent: 'Mozilla/5.0 HeadlessChrome/131.0' })],
    ['an unknown event', posted({ ...view, name: 'purchase' })],
    ['no session', posted({ ...view, session: undefined })],
    ['another page host', posted({ ...view, params: { ...view.params, page_location: 'https://example.com/start' } })],
    ['no page', posted({ ...view, params: { page_title: 'Start' } })],
    ['not JSON', new Request(`https://${HOST}/_event`, { method: 'POST', headers: { 'User-Agent': UA }, body: '{' })],
  ];
  for (const [label, request, env] of cases) expect([label, await forwarded(request, env)]).toEqual([label, { status: 204, sent: [] }]);
  expect((await forwarded(posted(view, { method: 'GET' }))).status).toBe(405);
});

test('the worker answers the event path itself', async () => {
  const response = await worker.fetch(new Request('https://docs.example.com/_event', { method: 'POST', body: JSON.stringify(view) }), env);
  expect([response.status, response.headers.get('Cache-Control')]).toEqual([204, 'no-store']);
});

const HIT = {
  url: 'https://exact.expo.dev/recipes/tabs',
  hierarchy: { lvl0: 'Recipes', lvl1: 'Recipe: tabs', lvl2: 'Badges', lvl3: null },
  description: 'Tabs with badges.',
  content: 'Write badge on a tab.',
};
const ITEM = { '@type': 'TechArticle', name: 'Recipes > Recipe: tabs > Badges', url: HIT.url, description: HIT.description, text: HIT.content };

function edgeCache() {
  const stored = new Map<string, Response>();
  return {
    async match(key: Request) { return stored.get(key.url)?.clone(); },
    async put(key: Request, response: Response) { stored.set(key.url, response); },
  };
}

type Asked = { method?: string; origin?: string; path?: string; body?: unknown; headers?: Record<string, string> };

async function asked(init: Asked, search: () => Response = () => Response.json({ hits: [HIT] }), cache = edgeCache()) {
  const queries: any[] = [];
  const real = globalThis.fetch;
  globalThis.fetch = (async (_url: string, request: RequestInit) => { queries.push(JSON.parse(String(request.body))); return search(); }) as typeof fetch;
  Object.assign(globalThis, { caches: { default: cache } });
  try {
    const body = typeof init.body === 'string' ? init.body : init.body === undefined ? undefined : JSON.stringify(init.body);
    const url = `${init.origin ?? 'https://docs.example.com'}${init.path ?? '/ask'}`;
    const response = await worker.fetch(new Request(url, { method: init.method ?? 'POST', headers: init.headers, body }), env);
    const header = (name: string) => response.headers.get(name);
    return { status: response.status, type: header('Content-Type'), caching: header('Cache-Control'), robots: header('X-Robots-Tag'), text: await response.text(), queries };
  } finally {
    globalThis.fetch = real;
    Reflect.deleteProperty(globalThis, 'caches');
  }
}

const events = (text: string) => text.trim().split('\n\n').map(block => {
  const [event, data] = block.split('\n');
  return [event.slice('event: '.length), JSON.parse(data.slice('data: '.length))];
});

test('POST /ask answers an NLWeb query with the documentation search results, kept out of search indexes and analytics', async () => {
  const { status, type, robots, text, queries } = await asked({ origin: siteConfig.origin, body: { query: { text: ' tab badges ' }, meta: { version: '0.55' } } });
  expect([status, type, robots]).toEqual([200, JSON_TYPE, 'noindex']);
  expect(JSON.parse(text)).toEqual({ _meta: { response_type: 'answer', response_format: 'conversational_search', version: '0.55' }, results: [ITEM] });
  expect(queries).toMatchObject([{ query: 'tab badges', hitsPerPage: 10, removeWordsIfNoResults: 'none', analytics: false }]);
});

test('/ask streams NLWeb events when prefer.streaming is true or a GET accepts text/event-stream', async () => {
  const expected = [
    ['start', { _meta: { response_type: 'answer', response_format: 'conversational_search', version: '0.55', streaming: true } }],
    ['result', { index: 0, item: ITEM }],
    ['complete', { _meta: { response_type: 'answer', response_format: 'conversational_search', version: '0.55' } }],
  ];
  for (const request of [{ body: { query: { text: 'tabs' }, prefer: { streaming: true } } }, { method: 'GET', path: '/ask?query=tabs', headers: { Accept: 'text/event-stream' } }]) {
    const { status, type, text } = await asked(request);
    expect([status, type]).toEqual([200, 'text/event-stream; charset=utf-8']);
    expect(events(text)).toEqual(expected);
  }
  expect(JSON.parse((await asked({ method: 'GET', path: '/ask?query=tabs' })).text).results).toEqual([ITEM]);
});

test('/ask keeps a GET answer for five minutes under its normalized query, and no failed search', async () => {
  const cache = edgeCache();
  const first = await asked({ method: 'GET', path: '/ask?query=Tab%20%20Badges' }, undefined, cache);
  const again = await asked({ method: 'GET', path: '/ask?query=tab+badges' }, undefined, cache);
  expect([first.caching, first.queries.length, again.queries.length, again.text]).toEqual(['public, max-age=300', 1, 0, first.text]);
  const outage = await asked({ method: 'GET', path: '/ask?query=sheets' }, () => new Response(null, { status: 503 }), cache);
  const after = await asked({ method: 'GET', path: '/ask?query=sheets' }, undefined, cache);
  expect([outage.status, outage.caching, after.status, after.queries.length]).toEqual([500, 'no-store', 200, 1]);
});

test('/ask answers an NLWeb failure for a malformed query, no results, and a search outage', async () => {
  const failure = async (init: Asked, search?: () => Response) => {
    const { status, text } = await asked(init, search);
    return [status, JSON.parse(text)._meta.response_type, JSON.parse(text).error.code];
  };
  expect(await failure({ body: '{' })).toEqual([400, 'failure', 'INVALID_QUERY']);
  expect(await failure({ body: { query: { text: '  ' } } })).toEqual([400, 'failure', 'INVALID_QUERY']);
  expect(await failure({ body: { prefer: { streaming: false } } })).toEqual([400, 'failure', 'INVALID_QUERY']);
  expect(await failure({ body: { query: { text: 'x'.repeat(513) } } })).toEqual([400, 'failure', 'INVALID_QUERY']);
  expect(await failure({ body: { query: { text: 'mars' } } }, () => Response.json({ hits: [] }))).toEqual([200, 'failure', 'NO_RESULTS']);
  expect(await failure({ body: { query: { text: 'tabs' } } }, () => new Response(null, { status: 503 }))).toEqual([500, 'failure', 'INTERNAL_ERROR']);
  const none = await asked({ body: { query: { text: 'mars' } } }, () => Response.json({ hits: [] }));
  expect(JSON.parse(none.text).error.message).not.toContain('mars');
  const streamed = await asked({ body: { query: { text: 'mars' }, prefer: { streaming: true } } }, () => Response.json({ hits: [] }));
  expect(events(streamed.text).map(([event]) => event)).toEqual(['start', 'error', 'complete']);
});

test('/ask refuses a body over 16384 bytes and reads no more of it than that', async () => {
  const posted = async (headers: Record<string, string>) => {
    let pulls = 0;
    const body = new ReadableStream({ pull(controller) { if (++pulls > 10) controller.close(); else controller.enqueue(new Uint8Array(4096)); } }, { highWaterMark: 0 });
    const response = await worker.fetch(new Request('https://docs.example.com/ask', { method: 'POST', headers, body, duplex: 'half' } as RequestInit), env);
    return [response.status, (await response.json()).error.code, pulls];
  };
  expect(await posted({ 'Content-Length': '16385' })).toEqual([413, 'INVALID_QUERY', 0]);
  expect(await posted({})).toEqual([413, 'INVALID_QUERY', 5]);
});

test('/ask allows cross-origin calls and names its methods for any other', async () => {
  const preflight = await worker.fetch(new Request('https://docs.example.com/ask', { method: 'OPTIONS' }), env);
  expect([preflight.status, preflight.headers.get('Access-Control-Allow-Origin')]).toEqual([204, '*']);
  const put = await worker.fetch(new Request('https://docs.example.com/ask', { method: 'PUT', body: '{}' }), env);
  expect([put.status, put.headers.get('Allow')]).toEqual([405, 'GET, POST, OPTIONS']);
});
