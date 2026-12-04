import { test, expect, spyOn } from 'bun:test';
import { spawnSync } from 'node:child_process';
import fs, { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { webCompiler } from './module.mjs';
import { contentNames, languageHead, safeInlineScript } from './content-names.mjs';
import { open } from '../../scripts/agent.mjs';
import { chromium } from '../../scripts/agent-launch.mjs';
import { need } from '../../scripts/coverage.mjs';

// LLP 1153.004: a build names by content each file that only it, a renderer or code it bundles names, and `routes.json`
// `files` names each. A path never names two contents: a path two builds share has the same bytes, and the entry and the
// stylesheet, whose bytes change with a text and a style, get new ones. A development build renames the same files.
test('a build names its own files by their content, and no path names two contents', () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(root, 'target/web-js-content-names-'));
  try {
    writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Names', id: 'test.names', app: { id: 'test.names', name: 'Names' } }));
    const build = (name, text, args) => {
      writeFileSync(resolve(dir, 'app.contract'), `component App\n  view\n    column\n      input type="file"\n      text "${text}"${text === 'Two' ? ' padding=7' : ''}\n`);
      const out = resolve(dir, name), result = spawnSync(process.execPath, ['host/web-js/build.mjs', 'names', '--out', out, '--render', 'none', ...args], {
        cwd: root, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8',
      });
      expect(result.status, result.stdout + result.stderr).toBe(0);
      return { out, files: JSON.parse(readFileSync(resolve(out, 'routes.json'), 'utf8')).files };
    };
    const first = build('first', 'One', ['--production']), second = build('second', 'Two', ['--production']), dev = build('dev', 'One', []);
    for (const { out, files } of [first, second, dev]) for (const name of Object.values(files)) expect(existsSync(resolve(out, name)), name).toBe(true);
    // The documents glue is renamed too: in a build with no storage, no copied file imports it.
    const renamed = ({ files }) => Object.keys(files).filter(name => files[name] !== name).sort();
    expect([renamed(first), renamed(dev)]).toEqual([['app.js', 'documents-glue.js', 'picker-glue.js', 'style.css'], renamed(first)]);
    const shared = Object.values(first.files).filter(name => Object.values(second.files).includes(name));
    expect([shared.length > 0, shared.filter(name => !readFileSync(resolve(first.out, name)).equals(readFileSync(resolve(second.out, name))))]).toEqual([true, []]);
    expect(['app.js', 'style.css'].filter(name => second.files[name] === first.files[name])).toEqual([]);
    // The bundle names each renamed file it loads by its new name, and none by its old one. It loads no sheet: only the
    // entry of a page whose plan renders a document swaps one in (build.mjs `documents`), and this plan has no route.
    const code = Object.values(first.files).filter(name => name.endsWith('.js')).map(name => readFileSync(resolve(first.out, name), 'utf8')).join('\n');
    expect([['documents-glue.js', 'picker-glue.js'].filter(name => !code.includes(first.files[name])),
      /\b(?:new URL|import|fetch|load|__files)\(\s*[`'"](?:\.\/)?(?:documents-glue\.js|picker-glue\.js|style\.css)[`'"]/.exec(code)?.[0]]).toEqual([[], undefined]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 180_000);

// The bundle rewrites a file's name where Exact's runtime names the file, not a string that only spells it or a call to it,
// such as an app's id or a launch service's config that a generated module embeds; and an app's own module not at all.
test('the bundle rewrites a reference to a renamed file, not a string that spells its name', () => {
  const files = { 'style.css': 'style-Ab12Cd34.css', 'picker-glue.js': 'picker-glue-Ef56Gh78.js', 'markdown.wasm': 'markdown-Ij90Kl12.wasm' };
  const code = (style, picker, markdown) => `const appId = "style.css", config = { url: "fetch('style.css')" }, said = 'picker-glue.js';
const label = "é"; fetch('./${style}'); import(new URL("./${picker}", import.meta.url).href); globalThis.__files('${markdown}');`;
  expect([contentNames(files, () => true).transform(code('style.css', 'picker-glue.js', 'markdown.wasm'), '/gen/x.js'),
    contentNames(files, () => false).transform(code('style.css', 'picker-glue.js', 'markdown.wasm'), '/app/x.js')])
    .toEqual([code('style-Ab12Cd34.css', 'picker-glue-Ef56Gh78.js', 'markdown-Ij90Kl12.wasm'), null]);
});

const scriptData = () => /<(?=!--|\/script[\t\n\f\r />])/i;
test('an inline script\'s strings, templates and regexes keep their values and spell no HTML script-data tag', () => {
  const rewritten = safeInlineScript('const a="<!-- <script></script>",b=`<!-- <SCRIPT>x`,c=/<!--|<\\/script>/i,d="\\\\<!--";');
  expect(scriptData().test(rewritten)).toBe(false);
  expect(new Function(`${rewritten} return [a,b,c.test("<!--"),d];`)()).toEqual([
    '<!-- <script></script>', '<!-- <SCRIPT>x', true, '\\<!--',
  ]);
});

need('chrome', chromium().unavailable)('an --inline build neutralizes HTML script-data tags without diverging from app.js and boots once', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(root, 'target/web-js-inline-script-'));
  let browser, server;
  const appDir = process.env.EXACT_APP_DIR;
  try {
    writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Inline', app: { id: 'test.inline', name: 'Inline' } }));
    // The button needs the input glue, which a build that splits its bundle loads as a chunk importing the entry's file.
    writeFileSync(resolve(dir, 'app.contract'), 'component App\n  state on = false\n  action flip\n    on = not on\n  view\n    column\n'
      + '      text "<!-- <script></script>" testId="a"\n      text "<!-- <SCRIPT>hello" testId="b"\n      button (on ? "on" : "off") testId="flip" press=flip\n');
    const out = resolve(dir, 'dist');
    const built = spawnSync(process.execPath, ['host/web-js/build.mjs', 'inline', '--out', out, '--inline', '--render', 'none'], {
      cwd: root, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8',
    });
    expect(built.status, built.stdout + built.stderr).toBe(0);
    const entryName = JSON.parse(readFileSync(resolve(out, 'routes.json'), 'utf8')).files['app.js'];
    const onDisk = readFileSync(resolve(out, entryName), 'utf8');
    const html = readFileSync(resolve(out, 'index.html'), 'utf8');
    const openTag = `<script type="module" data-entry="./${entryName}">`;
    const start = html.indexOf(openTag);
    expect(start).toBeGreaterThan(0);
    const end = html.indexOf('</script>', start + openTag.length);
    const inlined = html.slice(start + openTag.length, end);
    expect(inlined).toBe(onDisk);
    expect(scriptData().test(inlined)).toBe(false);

    server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      const p = new URL(req.url).pathname;
      const file = resolve(out, p === '/' ? 'index.html' : p.slice(1));
      return new Response(Bun.file(file));
    } });
    browser = await open({ host: 'web', url: server.url.href, webDist: out });
    // One of each: the page holds the whole bundle, so nothing it loads imports the entry's file as a second module.
    const shown = async () => { const { nodes } = await browser.tree(); return [nodes.map(n => n.props.testId).filter(Boolean), nodes.map(n => n.props.text).filter(Boolean)]; };
    expect(await shown()).toEqual([['a', 'b', 'flip'], ['<!-- <script></script>', '<!-- <SCRIPT>hello', 'off']]);
    await browser.tap('flip');
    expect(await shown()).toEqual([['a', 'b', 'flip'], ['<!-- <script></script>', '<!-- <SCRIPT>hello', 'on']]);
  } finally {
    if (appDir === undefined) delete process.env.EXACT_APP_DIR;
    else process.env.EXACT_APP_DIR = appDir;
    await browser?.close();
    server?.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
}, 180_000);

test('internal Rolldown host bundles and ambient checks ignore ancestor tsconfig.json (#2251)', async () => {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const { ambientDiagnostics } = await import('../../js/bake/src/typescript.mjs');
  const { bundleHostModule, bundleModuleGlue } = await import('./glue.mjs');
  const dir = realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-ancestor-tsconfig-')));
  try {
    // A broken enclosing monorepo tsconfig.json must not affect Exact's internal Rolldown bundles.
    writeFileSync(resolve(dir, 'tsconfig.json'), JSON.stringify({ extends: 'nonexistent-monorepo/tsconfig.base' }));
    const gen = resolve(dir, 'gen');
    mkdirSync(gen, { recursive: true });
    writeFileSync(resolve(gen, 'language-assets.js'), 'export function languageHead(n, s, e) { globalThis.__lh = [n, s, e]; }\n');
    const head = await languageHead(gen, [['en', null]], 'lang', 'app.js');
    expect(head).toContain('<script>');

    // Host glue helpers also ignore an enclosing tsconfig.json when resolving local imports.
    const fakeSdk = resolve(dir, 'sdk');
    mkdirSync(resolve(fakeSdk, 'host/web'), { recursive: true });
    writeFileSync(resolve(fakeSdk, 'host/web/dep.js'), 'export const dep = 1;\n');
    writeFileSync(resolve(fakeSdk, 'host/web/module-glue.js'), "import { dep } from './dep.js';\nexport const glue = dep;\n");
    await bundleModuleGlue(fakeSdk, resolve(dir, 'module-glue.out.js'), { production: false, minify: true });
    expect(readFileSync(resolve(dir, 'module-glue.out.js'), 'utf8')).toContain('glue');
    expect(await bundleHostModule(fakeSdk, 'module-glue.js')).toContain('glue');

    // Ambient check ignores broken ancestor tsconfig.json, while still honoring an app-local tsconfig.json.
    const app = resolve(dir, 'app');
    mkdirSync(app, { recursive: true });
    writeFileSync(resolve(app, 'app.json'), JSON.stringify({ name: 'Monorepo', app: { id: 'test.monorepo', name: 'Monorepo' } }));
    writeFileSync(resolve(app, 'app.contract'), 'component App\n  view\n    text "ok"\n');
    writeFileSync(resolve(app, 'app.ts'), "export const grants = '';\nexport function answer(): never { throw new Error('no sources'); }\n");
    expect(await ambientDiagnostics(app)).toEqual([]);
    const aliased = resolve(dir, 'aliased');
    mkdirSync(aliased, { recursive: true });
    writeFileSync(resolve(aliased, 'tsconfig.json'), JSON.stringify({ compilerOptions: { paths: { '#helper': ['./helper.ts'] } } }));
    writeFileSync(resolve(aliased, 'helper.ts'), 'export const tick = () => setInterval(() => {}, 10);\n');
    writeFileSync(resolve(aliased, 'app.ts'), 'import { tick } from "#helper";\nexport const grants = "";\nexport function answer(): never { tick(); throw new Error("no sources"); }\n');
    expect((await ambientDiagnostics(aliased)).some(d => d.file === resolve(aliased, 'helper.ts'))).toBe(true);

    if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
    const tsOut = resolve(dir, 'dist-ts');
    const tsBuild = spawnSync(process.execPath, ['host/web-js/build.mjs', 'monorepo', '--out', tsOut, '--render', 'js'], {
      cwd: root, env: { ...process.env, EXACT_APP_DIR: app }, encoding: 'utf8',
    });
    expect(tsBuild.status, tsBuild.stdout + tsBuild.stderr).toBe(0);
    // Draining `typed` before Rolldown still aggregates both TypeScript and ambient bundler errors together.
    writeFileSync(resolve(app, 'app.ts'), "export const grants = '';\nconst bad: number = 'x';\nexport function answer(): never { setInterval(() => {}, 10); throw new Error(String(bad)); }\n");
    const both = spawnSync(process.execPath, ['host/web-js/build.mjs', 'monorepo', '--out', resolve(dir, 'dist-err'), '--render', 'none'], {
      cwd: root, env: { ...process.env, EXACT_APP_DIR: app }, encoding: 'utf8',
    });
    expect(both.status).not.toBe(0);
    expect(both.stderr).toContain('TS2322');
    expect(both.stderr).toContain('setInterval');
    rmSync(resolve(app, 'app.ts'));
    const plainOut = resolve(dir, 'dist-plain');
    const plainBuild = spawnSync(process.execPath, ['host/web-js/build.mjs', 'monorepo', '--out', plainOut, '--render', 'js'], {
      cwd: root, env: { ...process.env, EXACT_APP_DIR: app }, encoding: 'utf8',
    });
    expect(plainBuild.status, plainBuild.stdout + plainBuild.stderr).toBe(0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 120_000);

test('packageOrigin caches stage package maps across repeated lookups and invalidates on edits, invalidation, or deletion (#2251)', async () => {
  const { invalidatePackageOriginCache, packageOrigin } = await import('../../js/bake/src/__exact_env.mjs');
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-package-origin-cache-'));
  const stage = resolve(dir, 'stage'), srcA = resolve(dir, 'src-a'), srcB = resolve(dir, 'src-b'), srcLonger = resolve(dir, 'src-longer-root'), app = resolve(dir, 'app');
  try {
    mkdirSync(stage, { recursive: true });
    const pkgMap = resolve(stage, '__exact_packages.json');
    const pathsMap = resolve(stage, '__exact_paths.json');
    writeFileSync(pkgMap, JSON.stringify({ packages: [['pkg-a', srcA]] }));
    writeFileSync(pathsMap, JSON.stringify({ app }));
    const fileA = resolve(stage, 'node_modules/.packages/pkg-a/index.js');
    const nmFile = resolve(stage, 'node_modules/other/index.js');

    const spy = spyOn(fs, 'readFileSync');
    try {
      // Cold lookup reads each map once; 20 warm lookups do zero disk reads.
      expect(packageOrigin(stage, fileA)).toBe(resolve(srcA, 'index.js'));
      expect(packageOrigin(stage, nmFile)).toBe(resolve(app, 'node_modules/other/index.js'));
      const coldReads = spy.mock.calls.filter(([p]) => p === pkgMap || p === pathsMap).length;
      expect(coldReads).toBe(2);
      for (let i = 0; i < 20; i++) {
        expect(packageOrigin(stage, fileA)).toBe(resolve(srcA, 'index.js'));
        expect(packageOrigin(stage, nmFile)).toBe(resolve(app, 'node_modules/other/index.js'));
      }
      expect(spy.mock.calls.filter(([p]) => p === pkgMap || p === pathsMap).length).toBe(coldReads);
    } finally { spy.mockRestore(); }

    // Same-size rewrite + explicit invalidation refreshes immediately even if timestamps match.
    writeFileSync(pkgMap, JSON.stringify({ packages: [['pkg-a', srcB]] }));
    invalidatePackageOriginCache(pkgMap);
    expect(packageOrigin(stage, fileA)).toBe(resolve(srcB, 'index.js'));

    // Rewriting with different metadata (size) refreshes automatically without manual invalidation.
    writeFileSync(pkgMap, JSON.stringify({ packages: [['pkg-a', srcLonger]] }));
    expect(packageOrigin(stage, fileA)).toBe(resolve(srcLonger, 'index.js'));

    // Removing a live cached package map evicts the cache and falls back cleanly.
    rmSync(pkgMap);
    expect(packageOrigin(stage, fileA)).toBe(resolve(app, 'node_modules/.packages/pkg-a/index.js'));

    // Malformed / null origin entry falls through instead of throwing.
    writeFileSync(pkgMap, JSON.stringify({ packages: [['pkg-a', null]] }));
    invalidatePackageOriginCache(pkgMap);
    expect(packageOrigin(stage, fileA)).toBe(resolve(app, 'node_modules/.packages/pkg-a/index.js'));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
