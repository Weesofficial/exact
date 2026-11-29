// LLP 1094.000 D19: the page's port of the canonical form agrees with the runner's, case for case, on the file of
// cases every host's tests read (plan/src/drag_html/cases.json), and `cssValue` with the roster's.
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { canonicalHtml } from './drag-html.js';
import { x_cssValue } from './roster.js';

const cases = JSON.parse(readFileSync(new URL('../../plan/src/drag_html/cases.json', import.meta.url), 'utf8'));
const roles = (name) => cases.roles.includes(name);
const canonical = (markup, noFiles) => canonicalHtml(markup, cases.files, cases.pictures, noFiles, roles);

test('each case gives the canonical form and refusals the runner gives', () => {
  const wrong = cases.cases.flatMap((c) => {
    const got = canonical(c.markup, !!c.noFiles);
    return got.html === c.html && JSON.stringify(got.refused) === JSON.stringify(c.refused) ? [] : [{ name: c.name, got, want: { html: c.html, refused: c.refused } }];
  });
  expect(wrong).toEqual([]);
});

test('the canonical form of a canonical form is itself', () => {
  for (const c of cases.cases.filter((c) => c.html)) expect([c.name, canonical(c.html, !!c.noFiles)]).toEqual([c.name, { html: c.html, refused: [] }]);
});

test('cssValue keeps what the runner keeps, and drops a lone surrogate', () => {
  expect(x_cssValue('red; font-size: 9000px')).toBe('red font-size 9000px');
  expect(x_cssValue('color(display-p3 1 0.5 0 / 50%), "x" <y> &z \\ \'q\' *')).toBe('color(display-p3 1 0.5 0 / 50%), x y z  q ');
  expect(x_cssValue('Noto Sans 日本語 ')).toBe('Noto Sans 日本語 ');
  expect(x_cssValue('tab\tnew\nline\u007f')).toBe('tabnewline');
  expect(x_cssValue('a\ud800b\udc00c😀')).toBe('abc😀');
});
