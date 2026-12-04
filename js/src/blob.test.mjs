// js/src/blob.js's FormData, as Hermes runs it, against the HTML standard's multipart/form-data encoding: the shim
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
