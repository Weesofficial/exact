import { afterAll, expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { EOL, tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { scriptParts, unreached } from './script-parts.mjs';

// A script no test could import: it throws, and so does the module it imports for its effect.
const directory = mkdtempSync(join(tmpdir(), 'exact-script-parts-'));
afterAll(() => rmSync(directory, { recursive: true, force: true }));
const script = (name, text) => { writeFileSync(join(directory, name), text); return pathToFileURL(join(directory, name)); };
script('starts.mjs', "throw new Error('starts.mjs was imported');\n");
script('total.mjs', 'export let total = 0;\nexport const add = by => { total += by; };\n');
const loop = await scriptParts(script('loop.mjs', `import assert from 'node:assert/strict';
import { join, sep as separator, basename as escape } from 'node:path';
import * as os from 'node:os';
import { total, add } from './total.mjs';
import './starts.mjs'; import { spawn as startChild } from 'node:child_process';
let count = 0;
const { limit, floor = 0 } = { limit: 3 };
export function step(by) { count += by; return join('at', String(count)); }
const over = () => count > limit, unescape = text => text;
throw new Error('loop.mjs was imported');
`), ['assert', 'join', 'separator', 'escape', 'os', 'total', 'add']);
const step = loop.declarations('step');
// A module whose export `inner` is another declaration than the one of that name.
const lists = await scriptParts(script('lists.mjs', 'function inner() {}\nfunction own() {}\nconst outer = () => inner();\nexport { outer as inner, own };\n'));

test('a part reads its test\'s bindings, then the imports its file lets it take, then the language', () => {
  expect(loop.run('return [join("a", "b"), separator, os.EOL, typeof assert.equal, Math.max(1, 2)];')).toEqual([join('a', 'b'), sep, EOL, 'function', 2]);
  expect(loop.run('return join("a", "b");', { join: (...parts) => parts.join('+') })).toBe('a+b');
  const context = { count: 1 };
  expect(loop.runIn(`${step}\nstep(2);`, context)).toBe(join('at', '3'));
  expect(context.count).toBe(3);
  expect(context.join).toBe(join);
  const doubled = { count: 1, join: (...parts) => parts.join('+') };
  expect(loop.runIn(`${step}\nstep(2);`, doubled)).toBe('at+3');
  // A binding its object does not enumerate is a binding all the same.
  expect(loop.run('return process.pid;', Object.defineProperty({}, 'process', { value: { pid: -1 } }))).toBe(-1);
  // An import that has a global's name is the import.
  expect(loop.run('return escape("a/b c");')).toBe('b c');
  expect(loop.runIn('escape("a/b c");', {})).toBe('b c');
});

test('a part reads an import as the script does, after the module changes it', () => {
  const before = loop.run('return total;');
  expect(loop.run('add(2); const first = total; add(3); return [first, total];')).toEqual([before + 2, before + 5]);
  expect(loop.runIn('add(1); const first = total; add(1); [first, total];', {})).toEqual([before + 6, before + 7]);
});

test('a part that reads any other name is refused before it runs, by name', () => {
  const ran = [];
  expect(() => loop.run(`ran.push(1);\n${step}\nreturn step(1) + floor + nowhere;`, { ran }))
    .toThrow('loop.mjs: a part reads count (declared at line 6), floor (declared at line 7), nowhere, which its test does not bind');
  expect(() => loop.runIn(`ran.push(1);\n${loop.declarations('over')}\nover() || process.exit();`, { ran }))
    .toThrow('loop.mjs: a part reads count (declared at line 6), limit (declared at line 7), process, which its test does not bind');
  expect(ran).toEqual([]);
  // An import the file does not let its parts take is refused under the name the script gives it.
  expect(() => loop.run('return startChild("true");')).toThrow('loop.mjs: a part reads startChild (imported from node:child_process), which its test does not bind');
  expect(() => loop.runIn('startChild("true");', { ran })).toThrow('loop.mjs: a part reads startChild (imported from node:child_process), which its test does not bind');
  expect(loop.run('return startChild("true");', { startChild: command => command })).toBe('true');
  // The host's objects are the test's to bind, in a function as in a context.
  expect(() => loop.run('return [console, setTimeout];')).toThrow('loop.mjs: a part reads console, setTimeout, which its test does not bind');
  // A function's `globalThis` holds them too, so it is the test's to bind; a context's is the context.
  expect(() => loop.run('return globalThis.process;')).toThrow('loop.mjs: a part reads globalThis, which its test does not bind');
  expect(loop.runIn('typeof globalThis.process;', {})).toBe('undefined');
  // A name the script declares is the script's, though the language has a global of that name.
  expect(() => loop.run('return unescape("%41");')).toThrow('loop.mjs: a part reads unescape (declared at line 9), which its test does not bind');
  expect(() => loop.run('return (')).toThrow('loop.mjs: a part does not parse: ');
});

test('a part is the declarations its test names, or text the script writes once', () => {
  expect(step).toBe("function step(by) { count += by; return join('at', String(count)); }");
  expect(loop.declarations('unescape', 'step', 'count')).toBe(`let count = 0;\n${step}\nconst unescape = text => text;`);
  expect(() => loop.declarations('gone')).toThrow("loop.mjs: gone is not declared at the script's top level");
  expect(() => loop.declarations('limit')).toThrow('loop.mjs: limit is declared in a pattern at line 7, with other names');
  expect(lists.declarations('own')).toBe('function own() {}');
  expect(() => lists.declarations('inner')).toThrow('lists.mjs: the export inner is not the declaration of that name (line 4)');
  expect(loop.between('count >', ',', { after: 'const over' })).toBe('count > limit');
  expect(() => loop.between('function gone(', '}')).toThrow('loop.mjs: "function gone(" is not written');
  expect(() => loop.between('function step(', 'function gone(')).toThrow('loop.mjs: "function gone(" is not written after line 8');
  expect(() => loop.between('count +=', ';', { after: 'const over' })).toThrow('loop.mjs: "count +=" is not written after line 9');
  expect(() => loop.between('count', ';')).toThrow('loop.mjs: "count" is written at lines 6 and 8: start the part at text written once');
  expect(loop.match(/^const over = (.*?),/m)[1]).toBe('() => count > limit');
  expect(() => loop.match(/^const under = /m)).toThrow('loop.mjs: nothing matches /^const under = /m');
});

test('a script that imports what its module does not export is refused', async () => {
  await expect(scriptParts(script('broken.mjs', "import { nothing } from 'node:path';\n"), ['nothing'])).rejects.toThrow('broken.mjs: node:path exports no nothing');
  await expect(scriptParts(script('broken.mjs', "import { nothing } from 'node:path';\n"), ['join'])).rejects.toThrow('broken.mjs: join is not an import of the script');
  await expect(scriptParts(script('torn.mjs', 'function (\n'))).rejects.toThrow('torn.mjs: the script does not parse: ');
});

test('an unreached binding fails its caller by name', () => {
  const { produce, publish } = unreached('produce', 'publish');
  expect(() => publish()).toThrow('publish is called, which its test bound as unreached');
  expect(() => loop.run('return typeof produce;', { produce })).not.toThrow();
});
