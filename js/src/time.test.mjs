// js/src/time.js's AbortSignal.timeout, as Hermes runs it, against Web IDL's [EnforceRange] unsigned long long: the
// shim runs in a context of its own, over an AbortSignal of its own, with an answer's timers on a clock at 0.
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { createContext, runInContext } from 'node:vm';

const source = readFileSync(new URL('./time.js', import.meta.url), 'utf8');

function realm() {
  const context = createContext({ AbortController, AbortSignal: class extends AbortSignal {}, DOMException });
  runInContext(source, context);
  runInContext('__exact_time.timers(() => ({}), () => "0", () => undefined, () => {}, () => null);', context);
  return context;
}

test('AbortSignal.timeout truncates its delay before the range check, as [EnforceRange] converts it', () => {
  const said = runInContext(`[-0.5, -0.9, -0, 0, 1.5, -1, NaN, Infinity, 2 ** 53].map(ms => {
    try { return AbortSignal.timeout(ms).aborted; } catch (e) { return e.name; }
  })`, realm());
  expect(said).toEqual([false, false, false, false, false, 'TypeError', 'TypeError', 'TypeError', 'TypeError']);
});
