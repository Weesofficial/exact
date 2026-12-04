// What a package's Apple implementation is built from, as `sources` in its `apple/exact.json` lists it: Swift files
// and, for an implementation that calls Objective-C, `.m` files and the Clang module that gives Swift their header
// (LLP 1156.008.001 A3). The app build (compose.mjs) and a package's own tests compile Objective-C by the rules here.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../..', import.meta.url));

/** The module map that lets Swift import `header` as module `name`
 *  (https://clang.llvm.org/docs/Modules.html#module-map-language). */
export const objcModuleMap = (name, header) => `module ${name} {\n  header ${JSON.stringify(header)}\n  export *\n}\n`;

/** The `clang` flags every package Objective-C source takes. Under ARC, a frame an exception unwinds releases what it
 *  holds only with `-fobjc-arc-exceptions` (https://clang.llvm.org/docs/AutomaticReferenceCounting.html#exceptions),
 *  so a bridge that catches `NSException` needs it. */
export const objcFlags = ['-O2', '-fobjc-arc', '-fobjc-arc-exceptions', '-fmodules'];

/** Whether an implementation has Objective-C to compile. Its `.m` files and the module Swift imports them by come
 *  together, the module with its name and header: given less, a build could only leave the files out or fail at the
 *  import. `who` names the implementation in the refusal. */
export function hasObjc({ objc, objcModule }, who) {
  const files = objc?.length > 0, text = v => typeof v === 'string' && v !== '';
  if (files && !objcModule) throw new Error(`${who} lists Objective-C sources and no objcModule for Swift to import them by`);
  if (objcModule && !files) throw new Error(`${who} lists an objcModule and no Objective-C sources`);
  if (files && !(text(objcModule.name) && text(objcModule.header))) throw new Error(`${who}'s objcModule needs a name and a header`);
  return files;
}

/**
 * The `swiftc` arguments that compile the implementation in `dir` (a path from the repository's root) into the
 * caller's executable. A package's own test links an implementation with the test's Swift instead of building an
 * app, and takes the sources from the manifest so that it builds what the app build does.
 *
 * Objective-C sources are compiled here, into a new directory in `out`. `xcrun` and `clang` are the arguments that
 * choose their SDK, target and sanitizer, which must match the caller's `swiftc`.
 */
export function implementationSources(dir, out, { xcrun = [], clang = [] } = {}) {
  const at = resolve(root, dir);
  const { swift = [], objc = [], objcModule } = JSON.parse(readFileSync(resolve(at, 'exact.json'), 'utf8')).sources ?? {};
  if (!swift.length) throw new Error(`${dir}/exact.json lists no Swift sources`);
  const sources = swift.map(f => resolve(at, f));
  if (!hasObjc({ objc, objcModule }, `${dir}/exact.json`)) return sources;
  // A directory of this call's own: nothing the caller writes into `out` can be at its path, and a second build of
  // the same sources (another sanitizer, say) keeps its own objects.
  const header = resolve(at, objcModule.header), moduleDir = mkdtempSync(resolve(out, 'objc-'));
  writeFileSync(resolve(moduleDir, 'module.modulemap'), objcModuleMap(objcModule.name, header));
  const objects = objc.map((f, i) => {
    const object = resolve(moduleDir, `${i}.o`);
    const r = spawnSync('xcrun', [...xcrun, 'clang', ...objcFlags, ...clang, '-I', dirname(header), '-c', resolve(at, f), '-o', object],
      { encoding: 'utf8', timeout: 120_000 });
    if (r.status !== 0) throw new Error(`clang ${f}: ${r.error ?? r.signal ?? ''}\n${r.stdout}\n${r.stderr}`);
    return object;
  });
  return ['-I', moduleDir, ...objects, ...sources];
}
