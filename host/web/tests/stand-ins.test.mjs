import { afterAll, expect, test } from 'bun:test';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import vm from 'node:vm';
import { parseSync } from 'rolldown/utils';
import * as fixtures from './stand-ins.mjs';
import * as glue from './glue-fixture.mjs';

const webJs = resolve(import.meta.dir, '../../web-js');
const dir = mkdtempSync(resolve(tmpdir(), 'exact-pure-helpers-'));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

test('a staged loader shares a pending promise and retries a refused load', async () => {
  fixtures.stageRuntime(dir, ['pieces.js']);
  const { loadOnce } = await import(resolve(dir, 'load-once.js'));
  const cache = {};
  let attempts = 0, refuse;
  const first = loadOnce(cache, 'piece', () => { attempts++; return new Promise((_, reject) => { refuse = reject; }); });
  expect(first).toBeInstanceOf(Promise);
  expect(loadOnce(cache, 'piece', () => { throw Error('loaded twice'); })).toBe(first);
  refuse(Error('offline'));
  await expect(first).rejects.toThrow('offline');
  expect(cache.piece).toBeNull();
  expect(await loadOnce(cache, 'piece', () => { attempts++; return 7; })).toBe(7);
  expect(attempts).toBe(2);
});

test('every web host import in the JS runtime has a real helper or a complete stand-in', () => {
  for (const file of readdirSync(webJs).filter(file => file.endsWith('.js'))) {
    const source = readFileSync(resolve(webJs, file), 'utf8');
    const imports = parseSync(file, source).program.body.filter(entry => entry.type === 'ImportDeclaration'
      && /^\.\.\/web\/[^/]+\.js$/.test(entry.source.value));
    if (!imports.length) continue;
    const staged = fixtures.runtimeSource(file), standIns = fixtures.standIns([file]);
    for (const entry of imports) {
      const name = entry.source.value.split('/').at(-1);
      expect(staged, `${file}: ${name}`).not.toContain(entry.source.raw);
      if (fixtures.ALWAYS_REAL.includes(name)) {
        expect(standIns.get(name), `${file}: ${name}`).toBe(fixtures.hostHelperSource(name));
        continue;
      }
      const stub = standIns.get(name);
      expect(stub, `${file}: ${name}`).toBeDefined();
      const exports = new Set(parseSync(name, stub).program.body.flatMap(entry => {
        const declaration = entry.type === 'ExportNamedDeclaration' && entry.declaration;
        return declaration?.id ? [declaration.id.name] : declaration?.declarations?.map(d => d.id.name) ?? [];
      }));
      for (const specifier of entry.specifiers) {
        expect(specifier.type, `${file}: ${name}`).toBe('ImportSpecifier');
        expect(exports.has(specifier.imported.name), `${file}: ${name} exports ${specifier.imported.name}`).toBe(true);
      }
    }
  }
});

test('extracted declarations and script VMs retain pure imports and supplied wrappers', async () => {
  const { loadOnce } = await import(new URL('../load-once.js', import.meta.url).href);
  const source = "import { loadOnce } from '../load-once.js';\nfunction read(cache, load) { return loadOnce(cache, 'piece', load); }";
  for (const script of [glue.glueDeclarations(source, ['read']), glue.glueScript(source)]) {
    const read = vm.runInNewContext(glue.glueStandIns(source, ['read']) + script + '\nread');
    const cache = {};
    const first = read(cache, () => 9);
    expect(typeof first.then).toBe('function');
    expect(await first).toBe(9);
    expect(read(cache, () => 10)).toBe(first);
    let calls = 0;
    const wrapped = new Function('loadOnce', script + '\nreturn read;')((...args) => { calls++; return loadOnce(...args); });
    expect(await wrapped({}, () => 11)).toBe(11);
    expect(calls).toBe(1);
  }
});

test('the declaration closure retains state and follows only free references', () => {
  const source = `
    import { driver } from './driver.js';
    const local = unexpected(), parameter = unexpected(), member = unexpected(), key = unexpected();
    const hidden = unexpected(), supplied = () => hidden;
    export const seed = 2, counter = { value: seed };
    function next() { return ++counter.value; }
    export function run(parameter) {
      const { local = next() } = parameter;
      return { key: local + parameter.member + supplied() };
    }
    function missing() { return driver(); }
  `;
  const script = glue.glueClosure(source, ['run'], ['supplied']);
  const run = new Function('supplied', script + '\nreturn run;')(() => 10);
  expect([run({ member: 5 }), run({ member: 5 })]).toEqual([{ key: 18 }, { key: 19 }]);
  expect(() => glue.glueClosure(source, ['missing'])).toThrow('glue.js fixture: missing reads the import driver: supply it');
});

test('extracted text takes from its source only the imports it reads free, as the source writes them', () => {
  const source = `
    import fallback, { driver, spare as other, unread, shadowed } from './driver.js';
    import * as tools from "./tools.js";
    import './effect.js';
    export function run(shadowed) { return driver(other, tools.pick, fallback, shadowed.unread); }
  `;
  expect(glue.glueImports(source, glue.glueDeclarations(source, ['run']))).toEqual({
    names: ['fallback', 'driver', 'other', 'tools'],
    code: "import fallback from './driver.js';\nimport { driver, spare as other } from './driver.js';\nimport * as tools from \"./tools.js\";",
  });
  expect(glue.glueImports(source, 'const local = 1;')).toEqual({ names: [], code: '' });
  expect(() => glue.glueImports(source, 'function (')).toThrow('glue.js fixture: the text does not parse: ');
});

test('a page that serves only some modules takes only their imports, under a default export with no name', () => {
  const source = `
    import fallback, { driver } from './driver.js';
    import * as tools from './tools.js';
    export function run(request) {
      switch (request.op) { case 'state': return driver(tools.pick, fallback, document.title); }
    }
  `;
  const text = `const tools = {};\nexport default function (request) { switch (request.op) { ${glue.glueCase(source, 'state')} } }`;
  expect(glue.glueImports(source, text, ['./tools.js'])).toEqual({ names: [], code: '' });
  expect(glue.glueImports(source, text.replace('const tools = {};', ''), ['./tools.js'])).toEqual({ names: ['tools'], code: "import * as tools from './tools.js';" });
  expect(glue.glueImports(source, text, ['./driver.js', './tools.js']).names).toEqual(['fallback', 'driver']);
  expect(glue.glueImports(source, 'export default class { run() { return driver; } }').names).toEqual(['driver']);
});
