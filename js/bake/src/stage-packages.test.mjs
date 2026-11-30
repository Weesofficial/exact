import { expect, test } from 'bun:test';
import { existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';
import { stagePackages } from './typescript.mjs';

const write = (path, text) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
};

test('stagePackages skips unreachable files inside a typescript.sources mount (#2374)', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-stage-reachable-'));
  const app = resolve(dir, 'probe');
  const lib = resolve(dir, 'lib');
  const store = resolve(dir, 'store');
  const stage = resolve(dir, 'stage');
  try {
    write(resolve(lib, 'src/greet.ts'), 'export const greet = (n: string) => `Hello ${n}`;');
    write(resolve(lib, 'src/server-only.ts'), "import { a } from 'pkga';\nimport { v } from 'dupe';\nexport const both = [a, v];\n");
    write(resolve(lib, 'node_modules/dupe/package.json'), '{"name":"dupe","version":"2.0.0","types":"index.d.ts"}');
    write(resolve(lib, 'node_modules/dupe/index.d.ts'), 'export declare const v: number;\n');
    write(resolve(store, 'pkga/node_modules/pkga/package.json'), '{"name":"pkga","version":"1.0.0","types":"index.d.ts"}');
    write(resolve(store, 'pkga/node_modules/pkga/index.d.ts'), "import type { v } from 'dupe';\nexport declare const a: typeof v;\n");
    write(resolve(store, 'pkga/node_modules/dupe/package.json'), '{"name":"dupe","version":"1.0.0","types":"index.d.ts"}');
    write(resolve(store, 'pkga/node_modules/dupe/index.d.ts'), 'export declare const v: string;\n');
    symlinkSync(resolve(store, 'pkga/node_modules/pkga'), resolve(lib, 'node_modules/pkga'));

    write(resolve(stage, 'app.ts'), "import { greet } from './shared/greet.ts';\nexport const out = greet('world');\n");
    write(resolve(stage, '__exact_entry.ts'), "export * from './app.ts';\n");
    write(resolve(stage, 'shared/greet.ts'), 'export const greet = (n: string) => `Hello ${n}`;');
    write(resolve(stage, 'shared/server-only.ts'), "import { a } from 'pkga';\nimport { v } from 'dupe';\nexport const both = [a, v];\n");
    write(resolve(stage, '__exact_paths.json'), JSON.stringify({ app, mounts: [['shared', resolve(lib, 'src')]] }));

    // Unreachable server-only.ts must not pull in conflicting dupe declarations.
    stagePackages(stage);
    expect(existsSync(resolve(stage, 'shared/node_modules/dupe'))).toBe(false);
    expect(existsSync(resolve(stage, 'shared/node_modules/pkga'))).toBe(false);

    // Once app.ts reaches server-only.ts (even type-only), both copies are staged and refused.
    write(resolve(stage, 'app.ts'), "import type { both } from './shared/server-only.ts';\nexport type Out = typeof both;\n");
    expect(() => stagePackages(stage)).toThrow(/two copies of dupe/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('stagePackages follows type-only relative imports and tsconfig paths aliases (#2374)', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-stage-paths-'));
  const app = resolve(dir, 'app');
  const stage = resolve(dir, 'stage');
  try {
    write(resolve(app, 'node_modules/tiny/package.json'), '{"name":"tiny","version":"1.0.0","types":"index.d.ts"}');
    write(resolve(app, 'node_modules/tiny/index.d.ts'), 'export type Tiny = { ok: boolean };\n');
    write(resolve(stage, 'app.ts'), "import type { Wrapped } from '@shared/types';\nexport type R = Wrapped;\n");
    write(resolve(stage, '__exact_entry.ts'), "export * from './app.ts';\n");
    write(resolve(stage, 'shared/types.ts'), "import type { Tiny } from 'tiny';\nexport type Wrapped = Tiny;\n");
    write(resolve(stage, '__exact_tsconfig.json'), JSON.stringify({ compilerOptions: { paths: { '@shared/*': ['./shared/*'] } } }));
    write(resolve(stage, '__exact_paths.json'), JSON.stringify({ app, mounts: [] }));

    stagePackages(stage);
    expect(existsSync(resolve(stage, 'node_modules/tiny/index.d.ts'))).toBe(true);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
