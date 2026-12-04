// js/src/blob.js's FormData and Request, as Hermes runs them, against the HTML and Fetch standards: the shim
// runs in a context of its own, which has no Blob or FormData, so it installs its classes there.
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { createContext, runInContext } from 'node:vm';

const source = readFileSync(new URL('./blob.js', import.meta.url), 'utf8');

function realm() {
  const context = createContext({ TextEncoder, TextDecoder, Headers, AbortController, URLSearchParams });
  runInContext(source, context);
  runInContext(`globalThis.blob = __exact_blob({ DateNow: () => 0, copyBytes: data => data.slice(0) });`, context);
  return context;
}

test('a multipart field name has its line breaks made CRLF before they are escaped, a filename none', () => {
  const text = runInContext(`(() => {
    const form = new FormData();
    form.append('a\\nb', 'x');
    form.append('c\\rd', 'y');
    form.append('e\\r\\nf', 'z');
    form.append('g', new Blob(['w']), 'n\\nm');
    const body = blob.extractBody(form);
    return new TextDecoder().decode(body.bytes);
  })()`, realm());
  const names = [...text.matchAll(/; name="([^"]*)"(?:; filename="([^"]*)")?/g)].map(m => m.slice(1).filter(Boolean));
  expect(names).toEqual([['a%0D%0Ab'], ['c%0D%0Ad'], ['e%0D%0Af'], ['g', 'n%0Am']]);
});

test('a Request from a Request takes its body for a null init body, and uses it only once every check has passed', async () => {
  const context = realm();
  const result = await runInContext(`(async () => {
    const said = f => { try { return f(); } catch (e) { return e.name + ': ' + e.message; } };
    const text = r => r.text().catch(e => e.name + ': ' + e.message);
    const post = () => new Request('https://x.test', { method: 'POST', body: 'a' });
    const refused = post(), checks = [
      said(() => new Request(refused, { method: 'GET' })),
      said(() => new Request(refused, { redirect: 'bogus' })),
      said(() => new Request(refused, { method: 'HEAD', body: null })),
    ];
    const input = post(), carried = new Request(input, { body: null });
    const fetched = post(), unwrapped = blob.unwrapRequest(fetched, { body: null }), checked = fetched.bodyUsed;
    unwrapped.take();
    return [checks, refused.bodyUsed, await text(refused), input.bodyUsed, await text(carried),
      checked, fetched.bodyUsed, unwrapped.init.body && new TextDecoder().decode(unwrapped.init.body)];
  })()`, context);
  expect(result).toEqual([
    [
      'TypeError: Request with GET/HEAD method cannot have body',
      'TypeError: Request: redirect must be follow, manual or error',
      'TypeError: Request with GET/HEAD method cannot have body',
    ],
    false, 'a', true, 'a', false, true, 'a',
  ]);
});
