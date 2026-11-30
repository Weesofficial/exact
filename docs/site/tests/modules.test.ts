import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { standardModules } from '../../../scripts/exact.mjs';

test('docs/modules.md lists each module that bun exact.mjs add accepts, once', () => {
  const page = readFileSync(join(import.meta.dir, '../../modules.md'), 'utf8');
  const listed = [...page.matchAll(/^\| \[?`@exact\/([a-z0-9-]+)`/gm)].map(match => match[1]);
  const accepted = standardModules();
  expect({
    missingFromThePage: accepted.filter(name => !listed.includes(name)).sort(),
    notAcceptedByAdd: listed.filter(name => !accepted.includes(name)).sort(),
    listedTwice: listed.filter((name, at) => listed.indexOf(name) !== at).sort(),
  }).toEqual({ missingFromThePage: [], notAcceptedByAdd: [], listedTwice: [] });
});
