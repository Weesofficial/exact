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
