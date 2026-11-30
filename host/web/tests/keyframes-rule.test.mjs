// A `keyframes` op's rule (navigation/motion.js `keyframes`): a name CSS
// reserves as an identifier, a CSS-wide keyword or `default` (CSS Values 4
// §4.2), is a string, which names the same keyframes. `CSS.escape` keeps it
// an identifier, and `insertRule("@keyframes revert{…}")` throws.
import { expect, test } from 'bun:test';
import { afterPaintPieces } from '../navigation/motion.js';

test('a keyframes rule names a reserved word as a string', () => {
  const rules = [];
  const sheet = { cssRules: rules, insertRule: rule => rules.push(rule) };
  const saved = { document: globalThis.document, CSS: globalThis.CSS };
  globalThis.document = { getElementById: () => ({ sheet }) };
  globalThis.CSS = { escape: s => s };
  try {
    const { motion } = afterPaintPieces(async () => ({}), { views: new Map() });
    for (const name of ['breathe', 'revert', 'inherit', 'default']) motion.keyframes(name, 'to{opacity:0}');
  } finally {
    Object.assign(globalThis, saved);
  }
  expect(rules).toEqual([
    '@keyframes breathe{to{opacity:0}}',
    '@keyframes "revert"{to{opacity:0}}',
    '@keyframes "inherit"{to{opacity:0}}',
    '@keyframes "default"{to{opacity:0}}',
  ]);
});
