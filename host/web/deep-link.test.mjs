// A navigation to a location whose last segment has a dot is the app's
// document, not a missing file (bsky5, b32: `/profile/jay.bsky.team` 404'd
// on the dev server); a request that is no navigation (an asset's fetch)
// still finds nothing, and a file that exists is still that file.
import {afterAll, afterEach, beforeAll, describe, test, expect, spyOn, mock} from 'bun:test';
import { EXE } from '../../scripts/paths.mjs';
import {existsSync, mkdirSync, mkdtempSync, rmSync, readFileSync, realpathSync, renameSync, writeFileSync, symlinkSync} from 'node:fs';
import {createServer} from 'node:net';
import {createServer as httpServer} from 'node:http';
import * as filesystem from '../../scripts/filesystem.mjs';
import {spawnOwned, stopAll} from '../../scripts/test-children.mjs';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {createInterface} from 'node:readline';
import {Readable} from 'node:stream';
import {createApp} from '../../game/new.mjs';
import {developmentBuildEnv} from '../../scripts/app.mjs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {acceptsHTML, appDocumentPath, DirectoryOrigin, parseWebRoot, prefersMarkdown, sha256, webReleasePath, webRootPath} from '../../scripts/origin.mjs';
import {canonicalBytes, publishRoot} from '../../scripts/deploy.mjs';
import {canonical, locationOf, matchPattern} from '../web-js/route-pattern.js';
import {buildTreeFile, buildTreeFileAsync, listPublicFiles, planRouteTable, readWebRequest, readModuleFile, serveBuildTree, serveStatic} from './serve.mjs';

test('a dotted location can be a page on an HTML navigation', async () => {
  const dist = mkdtempSync(resolve(tmpdir(), 'exact-deep-link-'));
  try {
    writeFileSync(resolve(dist, 'index.html'), '<!doctype html><title>app</title>');
    // A JS-target build's shell and route table (host/web-js/build.mjs).
    writeFileSync(resolve(dist, 'shell.html'), '<!doctype html><title>app</title>');
    writeFileSync(resolve(dist, 'routes.json'), JSON.stringify({routes: [{pattern: '/', notfound: false}, {pattern: '/profile/:handle', notfound: false}]}));
    mkdirSync(resolve(dist, 'assets'));
    writeFileSync(resolve(dist, 'assets/app.css'), 'body{}');
    const html = 'text/html,application/xhtml+xml,*/*;q=0.8';
    expect(appDocumentPath('/profile/jay.bsky.team')).toBe(false);
    expect(appDocumentPath('/profile/jay.bsky.team', true)).toBe(true);
    expect(appDocumentPath('/.exact/x', true)).toBe(false);
    expect(appDocumentPath('/profile/photos.zip', true)).toBe(false);
    const { found, status } = await readWebRequest(dist, '/profile/jay.bsky.team', html);
    expect([found?.route, status]).toEqual(['/shell.html', 404]);
    expect((await readWebRequest(dist, '/profile/jay.bsky.team')).found).toBe(null);
    expect((await readWebRequest(dist, '/assets/app.css', html)).found?.route).toBe('/assets/app.css');
    expect(buildTreeFile(dist, '/profile/jay.bsky.team', html)?.route).toBe('/shell.html');
    expect(buildTreeFile(dist, '/profile/jay.bsky.team')).toBe(null);
    // A build tree's shell is a navigation's (LLP 1153 D3.2): a fetch of a route's path, dotted or not, is no page.
    expect(buildTreeFile(dist, '/profile/alice', html)?.route).toBe('/shell.html');
    for (const accept of ['', '*/*', 'application/json']) expect(buildTreeFile(dist, '/profile/alice', accept), accept).toBe(null);
    // A missing file a page or an iframe navigates to is still missing.
    expect((await readWebRequest(dist, '/deck/missing.html', html)).found).toBe(null);
    expect((await readWebRequest(dist, '/assets/missing.pdf', html)).found).toBe(null);
    expect(buildTreeFile(dist, '/deck/missing.html', html)).toBe(null);
    expect((await readWebRequest(dist, '/assets/hero.model', html)).found).toBe(null);
    // The one dot path a build tree serves beside the install pages: the association file Apple's CDN fetches.
    mkdirSync(resolve(dist, '.well-known'));
    writeFileSync(resolve(dist, '.well-known/apple-app-site-association'), '{}');
    writeFileSync(resolve(dist, '.well-known/other'), '{}');
    expect(buildTreeFile(dist, '/.well-known/apple-app-site-association')?.route).toBe('/.well-known/apple-app-site-association');
    expect(buildTreeFile(dist, '/.well-known/other')).toBe(null);
  } finally { rmSync(dist, {recursive: true, force: true}); }
});

test('acceptsHTML reads the media type, any case, at a quality above zero', () => {
  expect(acceptsHTML('TEXT/HTML')).toBe(true);
  expect(acceptsHTML('text/html;q=0.5, */*')).toBe(true);
  expect(acceptsHTML('text/html;q=0')).toBe(false);
  expect(acceptsHTML('application/json;profile="text/html"')).toBe(false);
  expect(acceptsHTML(undefined)).toBe(false);
  expect(acceptsHTML('*/*')).toBe(false);
  expect(acceptsHTML('application/json;profile="a,text/html,b"')).toBe(false);
  expect(acceptsHTML('application/json;profile="a\\",text/html"')).toBe(false);
  expect(acceptsHTML('application/vnd.exact.envelope+json, text/html;q=0.9')).toBe(true);
});

test('prefersMarkdown names text/markdown no lower than the most specific range taking text/html', () => {
  expect(prefersMarkdown('text/markdown')).toBe(true);
  expect(prefersMarkdown('text/markdown, text/html;q=0.9')).toBe(true);
  expect(prefersMarkdown('text/html, text/markdown;q=0.5')).toBe(false);
  expect(prefersMarkdown('text/markdown;q=0.5, text/*')).toBe(false);
  expect(prefersMarkdown('text/markdown;q=0.5, text/*;q=0.2, */*')).toBe(true);
  expect(prefersMarkdown('text/markdown, */*;q=0.1')).toBe(true);
  expect(prefersMarkdown('text/*, */*')).toBe(false);
  expect(prefersMarkdown('text/markdown;q=0')).toBe(false);
  expect(prefersMarkdown(undefined)).toBe(false);
});

test.each([
  'application/json;profile="a,text/markdown,b", text/html',
  'text/markdown;charset="utf-8,iso-8859-1";q=0.1, text/html',
  String.raw`application/json;profile="a\",text/markdown,b", text/html`,
])('Markdown negotiation ignores quoted delimiters: %s', accept => {
  expect(prefersMarkdown(accept)).toBe(false);
});

// Use the compiler's wire format, so the server's route reader is checked
// against what both web targets actually ship.
const sourceFor = pattern => `routes nav
  home "/"
  profile "${pattern}"
  literal "/café/report.pdf"
  asset "/assets/:name"
  notfound

component App
  view
    main
      text top(nav).url
      Field()
      Field()
component Field
  state draft = ""
  action edit(value: string)
    draft = value
  view
    input value=draft input=edit
`;
// The plan, and the shell and route table a JS-target build writes beside it (host/web-js/build.mjs).
function plan(dist, pattern) {
  const source = resolve(dist, 'routes.contract');
  writeFileSync(source, sourceFor(pattern));
  const built = spawnSync(resolve(process.env.CARGO_TARGET_DIR ?? 'target', `debug/contract${EXE}`),
    ['build', source, '-o', resolve(dist, 'app.plan')], {encoding: 'utf8'});
  if (built.error || built.status !== 0) throw new Error(`build the contract binary first: ${built.error ?? built.stderr}`);
  writeFileSync(resolve(dist, 'routes.json'), JSON.stringify({routes: planRouteTable(readFileSync(resolve(dist, 'app.plan')))}));
  writeFileSync(resolve(dist, 'shell.html'), '<!doctype html><title>shell</title>');
}

test('declared routes disambiguate file extensions on both serving paths and follow rebuilt plans', async () => {
  const dist = mkdtempSync(resolve(tmpdir(), 'exact-route-extension-'));
  try {
    writeFileSync(resolve(dist, 'index.html'), '<!doctype html><title>app</title>');
    mkdirSync(resolve(dist, 'assets'));
    writeFileSync(resolve(dist, 'assets/real.pdf'), 'real file');
    plan(dist, '/profile/:handle');
    const published = resolve(dist, 'origin'), origin = new DirectoryOrigin(published);
    await publishRoot({origin, row: {}, web: dist});
    for (const read of [async (path, accept) => (await readWebRequest(dist, path, accept)).found,
      (path, accept) => buildTreeFile(dist, path, accept),
      async (path, accept) => (await readWebRequest(published, path, accept)).found]) {
      for (const path of ['/profile/photos.zip', '/profile/photos%2Ezip', '/profile/a%2Fb.zip', '/caf%C3%A9/report.pdf']) {
        expect((await read(path, 'text/html'))?.route, path).toBe('/shell.html');
        expect(await read(path, '*/*'), path).toBe(null);
      }
      for (const path of ['/deck/missing.html', '/missing.pdf', '/profile/photos.zip/', '/profile//photos.zip',
        '/profile%2Fphotos.zip', '/caf%c3%a9/report.pdf', '/profile/a/photos.zip', '/profile/%2e%2e/photos.zip', '/profile/.hidden.zip', '/profile/a%2f.hidden.zip',
        '/profile/%00.zip', '/profile/a%5Cb.zip', '/profile/%zz.zip']) {
        expect(await read(path, 'text/html'), path).toBe(null);
      }
      expect((await read('/assets/real.pdf', 'text/html'))?.route).toBe('/assets/real.pdf');
      expect((await read('/assets/missing.pdf', 'text/html'))?.route).toBe('/shell.html');
    }
    expect((await readWebRequest(published, '/profile/photos.zip', 'text/html')).found?.immutable).toBe(false);
    plan(dist, '/changed/:handle');
    await publishRoot({origin, row: {}, web: dist});
    for (const path of ['/profile/photos.zip', '/changed/photos.zip']) {
      const expected = path.startsWith('/changed/') ? '/shell.html' : undefined;
      expect((await readWebRequest(dist, path, 'text/html')).found?.route).toBe(expected);
      expect(buildTreeFile(dist, path, 'text/html')?.route).toBe(expected && '/shell.html');
      expect((await readWebRequest(published, path, 'text/html')).found?.route).toBe(expected);
    }
    writeFileSync(resolve(dist, 'app.plan'), 'invalid plan');
    writeFileSync(resolve(dist, 'routes.json'), 'invalid route table');
    // A plan the server cannot parse leaves it a single fallback page: the shell for every page, no file for a dotted path.
    expect(await readWebRequest(dist, '/changed/alice', 'text/html')).toMatchObject({found: {route: '/shell.html'}, status: 200});
    expect(await readWebRequest(dist, '/changed/photos.zip', 'text/html')).toMatchObject({found: null, status: 404});
    expect(buildTreeFile(dist, '/changed/photos.zip', 'text/html')).toBe(null);
  } finally { rmSync(dist, {recursive: true, force: true}); }
});

test('local and published roots serve the shell, the 404 page and exact files', async () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-static-pages-'));
  const dist = resolve(dir, 'dist'), published = resolve(dir, 'origin');
  const origin = new DirectoryOrigin(published);
  let root = dist, server;
  try {
    mkdirSync(resolve(dist, 'assets'), {recursive: true});
    plan(dist, '/profile/:handle');
    const alternate = '<link rel="alternate" href="./exact.json">';
    const home = '<base href="/"><title>home</title>' + alternate;
    const shell = '<base href="/"><title>shell</title>' + alternate;
    const missing = '<base href="/"><title>missing</title>' + alternate;
    const asset = '<title>HTML asset</title>';
    const envelope = 'application/vnd.exact.envelope+json';
    writeFileSync(resolve(dist, 'index.html'), home);
    writeFileSync(resolve(dist, 'shell.html'), shell);
    writeFileSync(resolve(dist, '404.html'), missing);
    writeFileSync(resolve(dist, 'assets/page.html'), asset);
    const bytes = readFileSync(resolve(dist, 'app.plan'));
    const card = {url: './app.plan', bytes: bytes.length, sha256: sha256(bytes)};
    writeFileSync(resolve(dist, 'exact.json'), JSON.stringify({plan: card}));
    server = httpServer((req, res) => serveStatic(root, req, res));
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    const get = async (path, accept = 'text/html') => {
      const response = await fetch(`http://127.0.0.1:${server.address().port}${path}`, {headers: {accept}, redirect: 'manual'});
      return {status: response.status, body: await response.text(), headers: response.headers};
    };
    for (const files of ['both', 'shell', 'index']) {
      if (files === 'shell') rmSync(resolve(dist, '404.html'));
      if (files === 'index') rmSync(resolve(dist, 'shell.html'));
      for (const shape of ['JS release', 'wasm release', 'local wasm']) {
        const wasm = resolve(dist, 'app.wasm');
        if (shape === 'JS release') rmSync(wasm, {force: true});
        else writeFileSync(wasm, 'wasm');
        root = shape === 'local wasm' ? dist : published;
        const documentFiles = files === 'both' ? ['404.html', 'shell.html'] : files === 'shell' ? ['shell.html'] : [];
        if (shape !== 'JS release') expect(listPublicFiles(dist).filter(name => name === '404.html' || name === 'shell.html')).toEqual(documentFiles);
        let base = '/';
        if (root === published) {
          await publishRoot({origin, row: {}, web: dist});
          const pointer = parseWebRoot(await origin.get(webRootPath));
          expect(pointer.files.map(card => card.name).filter(name => name === '404.html' || name === 'shell.html')).toEqual(documentFiles);
          base = `/${webReleasePath(pointer.id)}/`;
        }
        // A file as its release holds it, and a document at a location, whose link names the envelope from the root.
        const exact = html => html.replace('<base href="/">', `<base href="${base}">`);
        const page = html => exact(html).replace('href="./exact.json"', `href="${base}exact.json"`);
        const client = page(files === 'index' ? home : shell);
        const notfound = files === 'both' ? page(missing) : client;
        const tell = "/profile/alice is a page: ask for it as a browser does, with Accept: text/html (curl -H 'Accept: text/html' …).\n";
        for (const [path, accept, status, body] of [
          ['/', 'text/html', 200, page(home)],
          ['/profile/alice', 'text/html', 200, client],
          ['/unknown/page', 'text/html', 404, notfound],
          ['/missing.png', 'text/html', 404, files === 'both' ? notfound : ''],
          ['/profile/alice', '*/*', 404, files === 'both' ? notfound : tell],
          ['/assets/page.html', 'text/html', 200, asset],
          ...documentFiles.map(name => ['/' + name, 'text/html', 200, exact(name === 'shell.html' ? shell : missing)]),
          ...['/.git/config', '/.exact/missing', '/__dev/missing', '/profile/%2Eprivate'].map(path => [path, 'text/html', 404, '']),
        ]) {
          const answer = await get(path, accept);
          expect([answer.status, answer.body], `${shape}, ${files}, ${path}, ${accept}`).toEqual([status, body]);
          if (status === 404) expect(answer.headers.get('cache-control')).toBe('no-store');
          if (path === '/profile/alice' && status === 200) {
            expect(answer.headers.get('vary')).toBe('Accept');
            expect(answer.headers.get('cache-control')).toBe('no-cache');
            expect(answer.headers.get('etag')).toBeTruthy();
          }
          if (status === 404 && body === notfound) {
            expect(answer.headers.get('content-type')).toBe('text/html');
            expect(answer.headers.get('vary')).toBe('Accept');
          }
        }
        for (const path of ['/profile/alice/', '/profile//alice']) {
          const answer = await get(path + '?from=link');
          expect([answer.status, answer.headers.get('location'), answer.headers.get('cache-control'), answer.body])
            .toEqual([301, '/profile/alice?from=link', 'no-store', '']);
        }
      }
    }
    // A native client's envelope, at a route, a dotted route and an unknown location, whichever release holds it.
    const release = `/${webReleasePath(parseWebRoot(await origin.get(webRootPath)).id)}/`;
    for (const [tree, url] of [[dist, '/app.plan'], [published, release + 'app.plan']]) {
      root = tree;
      for (const suffix of ['', ', text/html;q=0.9']) for (const path of ['/profile/alice', '/profile/photos.zip', '/unknown/page']) {
        const answer = await get(path, envelope + suffix);
        expect([answer.status, answer.headers.get('content-type'), answer.headers.get('vary'), JSON.parse(answer.body)], `${url}, ${path}, ${suffix}`)
          .toEqual([200, envelope, 'Accept', {plan: {...card, url}}]);
      }
      const absent = await get('/absent/index.html', envelope);
      expect([absent.status, absent.headers.get('content-type')], tree).toEqual([404, null]);
    }
    // The shell is the release's whose route table matched, though a publish moves the head before it is read.
    writeFileSync(resolve(dist, 'shell.html'), shell);
    await publishRoot({origin, row: {}, web: dist});
    const first = `/${webReleasePath(parseWebRoot(await origin.get(webRootPath)).id)}/`, original = filesystem.filesystemRead;
    let planRead = false, moved = false;
    const reads = spyOn(filesystem, 'filesystemRead').mockImplementation(async request => {
      // The head moves at the first read after the plan's, whatever that read asks for.
      if (planRead && !moved) {
        moved = true;
        writeFileSync(resolve(dist, 'shell.html'), shell.replace('shell', 'next'));
        await publishRoot({origin, row: {}, web: dist});
      }
      planRead ||= request.path.endsWith('/app.plan');
      return original(request);
    });
    try {
      root = published;
      expect((await get('/profile/alice')).body).toBe(shell.replace('<base href="/">', `<base href="${first}">`).replace('./exact.json', `${first}exact.json`));
      expect([moved, (await get('/profile/alice')).body.includes('<title>next</title>')]).toEqual([true, true]);
    } finally { reads.mockRestore(); }
    // A shell that is there and cannot be served is no answer yet, never the home page in its place.
    rmSync(resolve(dist, 'shell.html'));
    symlinkSync(resolve(dist, 'index.html'), resolve(dist, 'shell.html'));
    root = dist;
    expect((await get('/profile/alice')).status).toBe(503);
    // No plan declares no route: a directory with none, and a published inventory that lists none.
    const bare = resolve(dir, 'bare'), bareOrigin = resolve(dir, 'bare-origin');
    mkdirSync(bare);
    writeFileSync(resolve(bare, 'index.html'), home);
    await publishRoot({origin: new DirectoryOrigin(bareOrigin), row: {}, web: bare});
    for (const [tree, title] of [[dir, false], [bareOrigin, true]]) {
      root = tree;
      const noPlan = await get('/unknown/page');
      expect([noPlan.status, noPlan.body.includes('<title>home</title>'), noPlan.headers.get('retry-after')], tree).toEqual([404, title, null]);
    }
  } finally {
    if (server) { server.closeAllConnections(); await new Promise(ok => server.close(ok)); }
    rmSync(dir, {recursive: true, force: true});
  }
});

// LLP 1153 D3: a JS-target build is served as any static host serves it: a file, else for an HTML navigation a declared
// route's shell with 200, else 404.html with 404. With no 404.html a page's miss gets the shell, whose client draws
// the notfound route; a request for anything but HTML at a route's path is a miss.
test('a build tree answers a miss with 404 and its 404.html, or a page with the shell', async () => {
  const dist = mkdtempSync(resolve(tmpdir(), 'exact-hosting-rule-'));
  let server;
  try {
    plan(dist, '/profile/:handle');
    writeFileSync(resolve(dist, 'index.html'), '<title>home</title>');
    writeFileSync(resolve(dist, '404.html'), '<title>not found</title>');
    server = httpServer((req, res) => serveBuildTree(dist, req, res));
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    const get = async (path, accept = '*/*') => {
      const r = await fetch(`http://127.0.0.1:${server.address().port}${path}`, {headers: {accept}});
      return [r.status, await r.text()];
    };
    const shell = '<!doctype html><title>shell</title>', missing = '<title>not found</title>';
    expect(await get('/')).toEqual([200, '<title>home</title>']);
    expect(await get('/profile/alice', 'text/html')).toEqual([200, shell]);
    expect(await get('/profile/alice.png', 'text/html')).toEqual([200, shell]);
    for (const accept of ['*/*', 'application/json']) expect(await get('/profile/alice', accept), accept).toEqual([404, missing]);
    for (const path of ['/no/such/route', '/nope.png', '/profile/alice.png', '/profile/alice/']) expect(await get(path), path).toEqual([404, missing]);
    expect(await get('/no/such/route', 'text/html')).toEqual([404, missing]);
    rmSync(resolve(dist, '404.html'));
    expect(await get('/no/such/route', 'text/html')).toEqual([404, shell]);
    for (const path of ['/nope.png', '/no/such/route']) expect(await get(path, 'application/json'), path).toEqual([404, '']);
    // Without a 404 page, a request for a page that does not ask for HTML (curl's) is told how to ask.
    expect(await get('/profile/alice')).toEqual([404, "/profile/alice is a page: ask for it as a browser does, with Accept: text/html (curl -H 'Accept: text/html' …).\n"]);
    writeFileSync(resolve(dist, '404.md'), '# Not found\n');
    expect(await get('/profile/alice', 'text/markdown')).toEqual([404, "/profile/alice is a page: ask for it as a browser does, with Accept: text/html (curl -H 'Accept: text/html' …).\n"]);
    expect(await get('/no/such/route', 'text/markdown')).toEqual([404, '# Not found\n']);
    // Asked without `miss`, a miss is nothing, as before: the dev gallery and the tool serve only what is there.
    expect(buildTreeFile(dist, '/no/such/route', 'text/html')).toBe(null);
    expect(buildTreeFile(dist, '/no/such/route', 'text/html', {miss: true})).toMatchObject({route: '/shell.html', status: 404});
  } finally {
    if (server) { server.closeAllConnections(); await new Promise(ok => server.close(ok)); }
    rmSync(dist, {recursive: true, force: true});
  }
});

// A built page is its route's answer whatever the request accepts. Its file keeps an escaped separator, and a lookup
// finds it by either case of the escape's hex digits.
test.each(['', '*/*', 'application/json', 'text/html'])('built pages with encoded separators or a leading dot serve for Accept: %s', async accept => {
  const dist = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-built-segment-')));
  try {
    writeFileSync(resolve(dist, 'routes.json'), JSON.stringify({routes: [{pattern: '/post/:id', render: 'build'}]}));
    for (const [location, file, ...spellings] of [['/post/a%2Fb', 'post/a%2Fb/index.html', '/post/a%2fb'], ['/post/.private', 'post/.private/index.html', '/post/%2Eprivate']]) {
      const path = resolve(dist, file);
      mkdirSync(resolve(path, '..'), {recursive: true});
      writeFileSync(path, `<title>${location}</title>`);
      for (const read of [buildTreeFile, buildTreeFileAsync]) for (const spelling of [location, ...spellings]) {
        expect((await read(dist, spelling, accept))?.path, spelling).toBe(path);
      }
    }
  } finally { rmSync(dist, {recursive: true, force: true}); }
});

test('a build tree refuses paths whose dot segments resolve to another built page', async () => {
  const dist = mkdtempSync(resolve(tmpdir(), 'exact-built-traversal-'));
  try {
    writeFileSync(resolve(dist, 'routes.json'), JSON.stringify({routes: [{pattern: '/', render: 'build'}, {pattern: '/secret', render: 'build'}]}));
    writeFileSync(resolve(dist, 'index.html'), '<title>home</title>');
    mkdirSync(resolve(dist, 'secret'));
    writeFileSync(resolve(dist, 'secret/index.html'), '<title>secret</title>');
    writeFileSync(resolve(dist, '404.html'), '<title>missing</title>');
    for (const read of [buildTreeFile, buildTreeFileAsync]) {
      expect((await read(dist, '/secret', 'text/html'))?.route).toBe('/secret/index.html');
      for (const path of ['/%2e%2e/secret', '/a/b/../../secret', '/.private/../secret', '/a%5Cb/../secret', '/%00/../secret', '/a/.. ']) {
        for (const miss of [false, true]) expect(await read(dist, path, 'text/html', {miss}), path).toBeNull();
      }
      for (const path of ['/.private', '/post/.private', '/post/%2Eprivate']) {
        expect(await read(dist, path, '*/*', {miss: true}), path).toBeNull();
      }
    }
  } finally { rmSync(dist, {recursive: true, force: true}); }
});

test('the shared pattern matcher retains the route corpus semantics without notfound', () => {
  const corpus = JSON.parse(readFileSync(new URL('../../route/tests/corpus.json', import.meta.url), 'utf8'));
  for (const {input, expected} of corpus.canonical) expect(canonical(input), input).toBe(expected);
  for (const {input, expected} of corpus.location_of) expect(locationOf(input), input).toBe(expected);
  for (const {table, location, expected} of corpus.matches) {
    const routes = corpus.tables[table].routes, params = Object.fromEntries(corpus.param_names[table].map(name => [name, '']));
    const index = matchPattern(routes, canonical(location), (name, value) => { params[name] = value; });
    const matched = index < 0 ? null : {name: routes[index].name, params};
    expect(matched, location).toEqual(expected?.name === 'notfound' ? null : expected);
  }
});

test('the JS query reader agrees with the shared route corpus', async () => {
  // The build copies navigation.js from host/web and generates names.js.
  mock.module('../web-js/navigation.js', () => import('./navigation.js'));
  mock.module('../web-js/names.js', () => ({sourceTypes: {}}));
  const {x_searchParam} = await import('../web-js/router.js');
  const {search} = JSON.parse(readFileSync(new URL('../../route/tests/corpus.json', import.meta.url), 'utf8'));
  const values = search.map(({url, name}) => x_searchParam([0, '', url, '', [], ''], name));
  expect(values).toEqual(search.map(({expected}) => expected));
});

afterEach(() => stopAll());
// Hold producer replies so navigation can be tested before admission and after a host rebuild. The loop
// starts a producer when an asynchronous `cargo build` of it ends, which can be after it listens or says
// `rebuilt`, so an `admit` may be typed before the producer it is for has started: the nth `admit` releases
// the nth producer, in either order.
const holdProducer = `
import {ChildProcess} from 'node:child_process';
const spawn = ChildProcess.prototype.spawn, releases = new Set();
let admitted = 0, started = 0;
process.stdin.on('data', input => {
  admitted += String(input).split(/\\s+/).filter(word => word === 'admit').length;
  for (const release of releases) release();
});
ChildProcess.prototype.spawn = function(options) {
  const result = spawn.call(this, options);
  if (options.file.endsWith('/exact-js-bake') && options.args.includes('--serve')) {
    const stream = this.stdout, emit = stream.emit, buffered = [], turn = ++started;
    stream.emit = function(event, ...args) {
      if (admitted < turn && event === 'data') { buffered.push(args); return true; }
      return emit.call(this, event, ...args);
    };
    const release = () => {
      if (admitted < turn) return;
      releases.delete(release);
      for (const args of buffered.splice(0)) emit.call(stream, 'data', ...args);
    };
    releases.add(release);
    this.once('exit', () => releases.delete(release));
  }
  return result;
};
`;
// The wasm loop's case is in the slow lane (EXACT_SLOW_TESTS=1). A new app compiles its wasm crates cold, and
// its loop's first start compiles the loop's tools cold: preparation, 7 to 10 minutes on a 36-core Mac at load
// 300 to 600, which PREPARATION bounds at three times that. The test bounds each wait on the prepared loop.
const SLOW = process.env.EXACT_SLOW_TESTS === '1';
const PREPARATION = 1_800_000;
for (const wasm of [false, true]) describe.skipIf(wasm && !SLOW)(`${wasm ? 'wasm' : 'JS'} dev routes`, () => {
  let dir, app, dist, source, env, preload, built, generations;
  const root = resolve(import.meta.dir, '../..');
  const sequence = frame => wasm ? frame.seq : frame.reload;
  beforeAll(async () => {
    dir = mkdtempSync(resolve(tmpdir(), 'exact-deep-link-dev-'));
    app = resolve(dir, 'deep-links'); dist = resolve(dir, 'dist');
    if (wasm) {
      preload = resolve(dir, 'hold-producer.mjs');
      writeFileSync(preload, holdProducer);
      createApp(app, {id: 'com.exact.deep-links', title: 'Deep links'});
      writeFileSync(resolve(app, 'app.ts'), "export const appId = 'com.exact.deep-links';\nexport const grants = '';\nexport const answer = () => { throw new Error('no sources'); };\n");
      // The loop keeps the generations it publishes in the checkout's target, under dev.mjs's `generationCache` key.
      generations = resolve(root, 'target/dev-generations', createHash('sha256').update(canonicalBytes({app: 'com.exact.deep-links', path: realpathSync(app), dist})).digest('hex'));
    } else {
      mkdirSync(app);
      writeFileSync(resolve(app, 'app.json'), JSON.stringify({name: 'Deep links', app: {id: 'com.exact.deep-links', name: 'Deep links'}}));
    }
    source = resolve(app, 'app.contract');
    writeFileSync(source, sourceFor('/profile/:handle'));
    env = {...developmentBuildEnv(), EXACT_APP_DIR: app, EXACT_WEB_DIST: dist,
      EXACT_UPDATE_TRUST: 'development', EXACT_WEB_LINK: 'all', EXACT_DEV_BAKE: resolve(dist, 'bake.json')};
    const began = performance.now();
    await new Promise((ok, no) => {
      const child = spawnOwned(process.execPath, ['host/web/build.mjs', app, '--render', 'none', ...(wasm ? ['--wasm'] : [])], {cwd: root, env, stdio: ['ignore', 'pipe', 'pipe']});
      let said = '';
      const hear = data => { said = (said + data).slice(-12000); };
      child.stdout.on('data', hear); child.stderr.on('data', hear);
      child.once('error', no);
      child.once('exit', code => code === 0 ? ok() : no(new Error(`fixture preparation failed: ${said}`)));
    });
    built = performance.now() - began;
    // A loop listens before its tools are built: it compiles the module producer into the app's own target
    // (dev.mjs `toolingEnv`) while it serves, minutes for a new app. So the loop runs here once to its first
    // generation, by which every tool is built where a later start finds it.
    if (wasm) await withLoop({hold: false, listen: PREPARATION, wait: PREPARATION}, ({next}) => next(frame => sequence(frame) > 0));
  }, PREPARATION);
  // The wasm app's target is 4 GB in 11,000 files: up to 5 s to remove on a loaded machine, a hook's default cap.
  afterAll(async () => { await stopAll(); for (const path of [dir, generations]) if (path) rmSync(path, {recursive: true, force: true}); }, 60_000);

  // Runs `use` on the app's loop and its event stream, then ends both. The loop says its address within
  // `listen` ms. `next` resolves with the first frame its predicate takes and rejects with a frame's error;
  // `wait` ms bounds each call and what follows it until the next.
  const withLoop = async ({hold, listen, wait}, use) => {
    const listener = createServer();
    await new Promise(ok => listener.listen(0, '127.0.0.1', ok));
    const port = listener.address().port;
    await new Promise(ok => listener.close(ok));
    const url = `http://127.0.0.1:${port}`;
    const dev = spawnOwned(process.execPath, [...(hold ? ['--preload', preload] : []), 'host/web/dev.mjs', '--app', app, '--port', String(port), ...(wasm ? ['--wasm'] : [])],
      {cwd: root, env, stdio: ['pipe', 'pipe', 'pipe']});
    const controller = new AbortController();
    let streamTimer;
    try {
      await new Promise((ok, no) => {
        let said = '';
        const finish = error => {
          clearTimeout(timer); dev.off('exit', exited);
          dev.stdout.off('data', hear); dev.stderr.off('data', hear);
          dev.stdout.resume(); dev.stderr.resume();
          error ? no(error) : ok();
        };
        const timer = setTimeout(() => finish(new Error(`dev did not listen: ${said}`)), listen);
        const exited = code => finish(new Error(`dev exited ${code}: ${said}`));
        const hear = data => { said = (said + data).slice(-12000); if (said.includes(url + '/')) finish(); };
        dev.stdout.on('data', hear); dev.stderr.on('data', hear); dev.once('exit', exited);
      });
      const bound = () => { clearTimeout(streamTimer); streamTimer = setTimeout(() => controller.abort(new Error('dev build notification did not arrive')), wait); };
      // An abort ends the fetch, but a line iterator over its body does not end with it: race the two.
      const aborted = new Promise((_, no) => controller.signal.addEventListener('abort', () => no(controller.signal.reason), {once: true}));
      aborted.catch(() => {});
      bound();
      // Bun's fetch gives up on a response that is quiet for 5 minutes, its default timeout, and a cold producer
      // build can be quiet for longer: `timeout: false` leaves the deadline to `bound`.
      const response = await fetch(url + (wasm ? '/__dev' : '/__dev/page'), {signal: controller.signal, timeout: false});
      const lines = createInterface({input: Readable.fromWeb(response.body)})[Symbol.asyncIterator]();
      const next = async predicate => {
        bound();
        for (;;) {
          const {value: line, done} = await Promise.race([lines.next(), aborted]);
          if (done) throw new Error('dev event stream closed');
          if (!line.startsWith('data: ')) continue;
          const frame = JSON.parse(line.slice(6));
          if (frame.error) throw new Error(frame.error);
          if (predicate(frame)) return frame;
        }
      };
      return await use({dev, url, next});
    } finally {
      clearTimeout(streamTimer); controller.abort();
      await dev.stop(30_000);
    }
  };
  test('serves admitted routes after an edit and reports a failed rebuild', async () => {
    // A wasm loop's longest step is `r`'s rebuild, the fixture's own build again with nothing changed (44 s
    // where the build took 153 s): each wait on its stream is as long as that build took here, and no shorter
    // than 2 minutes.
    const wait = wasm ? Math.max(120_000, built) : 30_000;
    await withLoop({hold: wasm, listen: 30_000, wait}, async ({dev, url, next: nextBuild}) => {
      const status = async (path, accept = 'text/html') => (await fetch(url + path, {headers: {accept}, signal: AbortSignal.timeout(30_000)})).status;
      let initial;
      if (wasm) {
        const hello = await nextBuild(frame => frame.hello);
        expect(hello.ready).toBe(false);
        const duringAdmission = async () => {
          expect(await status('/')).toBe(200);
          expect(await status('/exact.json')).toBe(404);
          return status('/profile/photos.zip');
        };
        const startup = await duringAdmission();
        dev.stdin.write('admit\n');
        const first = await nextBuild(frame => sequence(frame) > 0);
        dev.stdin.write('r\n');
        await nextBuild(frame => frame.rebuilt);
        const rebuilt = await duringAdmission();
        dev.stdin.write('admit\n');
        initial = await nextBuild(frame => sequence(frame) > sequence(first));
        expect([startup, rebuilt]).toEqual([200, 200]);
      } else initial = await nextBuild(frame => sequence(frame) > 0);
      expect(await status('/profile/photos.zip')).toBe(200);
      expect(await status('/deck/missing.html')).toBe(404);
      expect(await status('/missing.pdf')).toBe(404);
      expect(await status('/profile/photos.zip', '*/*')).toBe(404);
      const before = readFileSync(resolve(dist, 'app.plan'));
      writeFileSync(source, sourceFor('/changed/:handle'));
      const changed = await nextBuild(frame => sequence(frame) > sequence(initial));
      if (wasm) {
        expect(changed.digest).not.toBe(initial.digest);
        expect(readFileSync(resolve(dist, 'app.plan')).equals(before)).toBe(true);
        expect(existsSync(generations)).toBe(true); // `afterAll` removes what the loop wrote
      }
      expect(await status('/changed/photos.zip')).toBe(200);
      expect(await status('/profile/photos.zip')).toBe(404);
      writeFileSync(source, 'invalid contract !!!');
      await expect(nextBuild(frame => sequence(frame) > sequence(changed))).rejects.toThrow('syntax-expected-declaration');
      expect(dev.exitCode).toBe(null);
      expect(await status('/changed/photos.zip')).toBe(200);
    });
  }, wasm ? 900_000 : 300_000);
});

test('HTTP route caches read each plan asynchronously once and refresh after edits', async () => {
  const dist = mkdtempSync(resolve(tmpdir(), 'exact-route-cache-'));
  const sync = spyOn(filesystem, 'filesystem'), reads = spyOn(filesystem, 'filesystemRead');
  let server;
  try {
    writeFileSync(resolve(dist, 'index.html'), '<title>app</title>');
    plan(dist, '/profile/:handle');
    server = httpServer((req, res) => serveBuildTree(dist, req, res));
    await new Promise(ok => server.listen(0, '127.0.0.1', ok));
    const url = `http://127.0.0.1:${server.address().port}`;
    const tree = async path => (await fetch(url + path, {headers: {accept: 'text/html'}})).status;
    const staticRead = async path => (await readWebRequest(dist, path, 'text/html')).status;
    // A build's tree reads its route table from routes.json; a static origin from the plan.
    for (const [read, table] of [[tree, 'routes.json'], [staticRead, 'app.plan']]) {
      sync.mockClear(); reads.mockClear();
      expect(await read('/profile/photos.zip')).toBe(200);
      const planReads = () => reads.mock.calls.filter(([request]) => request.path === table).length;
      expect(sync.mock.calls.length).toBe(0);
      expect(planReads()).toBe(1);
      expect(await read('/profile/photos.zip')).toBe(200);
      expect(await read('/deck/missing.html')).toBe(404);
      expect(planReads()).toBe(1);
      plan(dist, '/changed/:handle');
      expect(await read('/changed/photos.zip')).toBe(200);
      expect(await read('/profile/photos.zip')).toBe(404);
      expect(planReads()).toBe(2);
      renameSync(dist, dist + '.previous');
      mkdirSync(dist);
      writeFileSync(resolve(dist, 'index.html'), '<title>replacement</title>');
      plan(dist, '/replaced/:handle');
      expect(await read('/replaced/photos.zip')).toBe(200);
      expect(await read('/changed/photos.zip')).toBe(404);
      expect(planReads()).toBe(3);
      rmSync(dist + '.previous', {recursive: true, force: true});
      plan(dist, '/profile/:handle');
    }
  } finally {
    sync.mockRestore(); reads.mockRestore();
    if (server) { server.closeAllConnections(); await new Promise(ok => server.close(ok)); }
    rmSync(dist + '.previous', {recursive: true, force: true});
    rmSync(dist, {recursive: true, force: true});
  }
});


for (const failure of ['published plan', 'published head', 'published pointer', 'published shell', 'local plan', 'local shell', 'tree plan']) {
  test(`a failed ${failure} read is no answer yet, and is asked again without a file change`, async () => {
    const dist = mkdtempSync(resolve(tmpdir(), 'exact-route-read-failure-'));
    const original = filesystem.filesystemRead;
    let reads, server;
    try {
      writeFileSync(resolve(dist, 'index.html'), '<title>app</title>');
      plan(dist, '/profile/:handle');
      const published = failure.startsWith('published');
      const root = published ? resolve(dist, 'origin') : dist;
      if (published) await publishRoot({origin: new DirectoryOrigin(root), row: {}, web: dist});
      const serve = failure === 'tree plan' ? serveBuildTree : serveStatic;
      server = httpServer((req, res) => serve(root, req, res));
      await new Promise(ok => server.listen(0, '127.0.0.1', ok));
      // Local static reads and a build tree's route table retry four times inside one request; published reads fail
      // closed immediately.
      let remaining = failure.startsWith('local') || failure === 'tree plan' ? 4 : 1, pointers = 0;
      reads = spyOn(filesystem, 'filesystemRead').mockImplementation(request => {
        // The head's first read is the file's, its second the plan's.
        const selected = failure === 'published head' || failure === 'published pointer' ? request.path === webRootPath && ++pointers === (failure === 'published head' ? 1 : 2)
          : failure === 'tree plan' ? request.path === 'routes.json'
            : failure.endsWith('shell') ? request.path.endsWith('shell.html')
              : request.path === 'app.plan' || request.path.endsWith('/app.plan');
        // A release's file that its inventory lists and the read does not find is not read either.
        if (remaining && selected) { remaining--; if (failure === 'published shell') return null; throw new Error('injected EMFILE'); }
        return original(request);
      });
      const unavailable = await fetch(`http://127.0.0.1:${server.address().port}/profile/photos.zip`, {headers: {accept: 'text/html'}});
      expect([unavailable.status, unavailable.headers.get('retry-after'), unavailable.headers.get('cache-control'), await unavailable.text()])
        .toEqual([503, '1', 'no-store', '']);
      expect(remaining).toBe(0);
      const read = async path => failure === 'tree plan'
        ? (await buildTreeFileAsync(root, path, 'text/html'))?.route
        : (await readWebRequest(root, path, 'text/html')).found?.route;
      expect(await read('/index.html')).toBe('/index.html');
      expect(await read('/profile/photos.zip')).toBe('/shell.html');
      expect(await read('/deck/missing.html')).toBe(undefined);
      if (failure === 'tree plan') {
        // A route table that stays unreadable is no answer yet when serving (503), never a page's miss; one read that
        // fails is asked again, and the route's shell served.
        writeFileSync(resolve(dist, 'routes.json'), readFileSync(resolve(dist, 'routes.json'), 'utf8') + '\n');
        remaining = 4;
        expect(await buildTreeFileAsync(root, '/profile/photos.zip', 'text/html', {miss: true})).toEqual({status: 503});
        writeFileSync(resolve(dist, 'routes.json'), readFileSync(resolve(dist, 'routes.json'), 'utf8') + '\n');
        remaining = 1;
        expect([await read('/profile/photos.zip'), remaining]).toEqual(['/shell.html', 0]);
      }
    } finally {
      reads?.mockRestore();
      if (server) { server.closeAllConnections(); await new Promise(ok => server.close(ok)); }
      rmSync(dist, {recursive: true, force: true});
    }
  });
}


test('the live module route refuses absolute slices, empty segments, traversal and escaping symlinks', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-module-path-'));
  try {
    const module = resolve(dir, 'modules'); mkdirSync(module);
    const entry = resolve(module, 'index.js'); writeFileSync(entry, 'export const ok = true;');
    const outside = resolve(dir, 'secret.js'); writeFileSync(outside, 'private');
    symlinkSync(outside, resolve(module, 'escape.js'));
    symlinkSync(entry, resolve(module, 'inside.js'));
    expect(readModuleFile(entry, '/modules/index.js').toString()).toBe('export const ok = true;');
    expect(readModuleFile(entry, '/modules/inside.js').toString()).toBe('export const ok = true;');
    for (const path of [`/modules/${outside}`, '/modules//index.js', '/modules/a//b.js', '/modules/../secret.js', '/modules/escape.js']) expect(readModuleFile(entry, path)).toBe(null);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
