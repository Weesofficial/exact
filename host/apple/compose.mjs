import { createHash, randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { copyFileSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync, statSync, symlinkSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { basename, dirname, isAbsolute, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { within } from '../../scripts/paths.mjs';
import { directDependencies, swiftPackageFiles, swiftPackageInventories, swiftPackageOutputs } from '../../scripts/package-libraries.mjs';
import { spawn, spawnSync, swiftOptimization } from './toolchain.mjs';
import { evictArms, isPathSensitive, packageKeyArgs, probeDigest } from './arms.mjs';
import { hasObjc, objcFlags, objcModuleMap } from './package-sources.mjs';
import { staleModuleCache } from './extensions.mjs';
import { swiftPackagesProblems } from '../../scripts/app.mjs';
import { baseManifest } from '../../scripts/variants.mjs';
import { appleImplementations, moduleInterfaces } from '../../js/bake/src/typescript.mjs';
import { packageConfig, sourceString } from '../../js/bake/src/package-config.mjs';
import { machOType } from './assets.mjs';
import { capturePrivacyManifest } from './privacy.mjs';
const exactRoot = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const resolvedSdkRoots = new Map(), resolvedToolchainRoots = new Map();
// The Swift that composes an app's module with its packages' implementations (LLP 1133.001 D5), which
// host/apple/build.mjs writes beside the module's sources and never commits.

/** The module side's fixed Swift, in `root`: the table, its view entries, the hatch bindings, extensions and service query,
 * and ExactCore's walk to an app file through no link, which an extension's `file` takes too. */
export const moduleSeam = (resolve, root) => ['ExactNativeModule.swift', 'ExactNativeViews.swift', 'ExactNativeTabs.swift', 'ExactForma.swift', 'ExactExtensions.swift', 'ExactServices.swift', 'ExactPackageLibrary.swift']
  .map(f => resolve(root, 'host/apple/modules', f)).concat(resolve(root, 'host/apple/Sources/ExactCore/AppFileWalk.swift'));

/** Wrapped module libraries find their dependencies in sibling frameworks, including when dlopened by a host with no run path. */
export function moduleLibraryLinkArgs({ wrapped = false, module = null } = {}) {
  const name = module ?? 'ExactModules';
  const install = wrapped ? `@rpath/${name}.framework/${name}` : `@rpath/${module ? `lib${module}` : 'libexact_modules'}.dylib`;
  return ['-Xlinker', '-rpath', '-Xlinker', wrapped ? '@loader_path/..' : '@loader_path',
    '-Xlinker', '-install_name', '-Xlinker', install];
}

export const rosterProbeMain = `import Foundation
@main enum ExactRosterProbe {
  static func main() {
    let path = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
        .appendingPathComponent("libexact_modules.dylib").path
    guard let library = dlopen(path, RTLD_NOW | RTLD_LOCAL),
          let entry = dlsym(library, "exact_native_abi") else { fatalError(String(cString: dlerror())) }
    let table = unsafeBitCast(entry, to: (@convention(c) () -> UnsafeRawPointer).self)()
    print(String(cString: table.load(fromByteOffset: 8, as: UnsafePointer<CChar>.self)))
  }
}
`;

/** Keep the runnable probe and all its dependencies together after the build's temporary files go.
 * Qualification covers the whole directory, including packages restored from their compilation cache. */
export function rosterProbe({ library, launcher, built, packagesIn, packages, placePackages, frameworks, swiftProducts = () => [] }) {
  const placed = async () => {
    const ready = await library();
    if (ready !== true) return ready;
    if (launcher) {
      const ready = await launcher();
      if (ready !== true) return ready;
    }
    await placePackages(packagesIn);
    const name = `${basename(built)}-artifact`, dir = dirname(library.cached);
    const making = resolve(dir, `${name}.${process.pid}.tmp`);
    rmSync(making, { recursive: true, force: true });
    mkdirSync(making, { recursive: true });
    try {
      copyFileSync(launcher ? `${built}.dylib` : built, resolve(making, 'libexact_modules.dylib'));
      if (launcher) copyFileSync(built, resolve(making, 'ExactRosterProbe'));
      for (const p of packages) copyFileSync(resolve(packagesIn, `${p.module}.dylib`), resolve(making, `lib${p.module}.dylib`));
      for (const product of swiftProducts()) {
        for (const lib of product.libraries) copyFileSync(lib.built, resolve(making, lib.load));
        for (const fw of product.frameworks) cpSync(fw.placed, resolve(making, 'Frameworks', basename(fw.placed)), { recursive: true, dereference: true });
        for (const resource of product.resources) cpSync(resource, resolve(making, basename(resource)), { recursive: true });
      }
      for (const fw of frameworks) cpSync(fw.placed, resolve(making, 'Frameworks', basename(fw.placed)), { recursive: true, dereference: true });
      placed.cached = resolve(dir, `${probeDigest(making).slice(0, 16)}-${name}`);
      if (!existsSync(placed.cached)) {
        try { renameSync(making, placed.cached); }
        catch (error) { if (!existsSync(placed.cached)) throw error; }
      }
      const now = new Date();
      utimesSync(placed.cached, now, now);
      placed.artifact = resolve(placed.cached, launcher ? 'ExactRosterProbe' : 'libexact_modules.dylib');
      evictArms(dir, name);
      return true;
    } finally { rmSync(making, { recursive: true, force: true }); }
  };
  return placed;
}

/** Link declared system frameworks even when only an Objective-C category uses them. Frameworks introduced
 * above the app's minimum OS are weak-linked; the package checks `#available` before using them (LLP 1133.016 D15). */
export function systemFrameworks(packages, os, minimum) {
  const above = (version) => { const [a, b] = [version, minimum ?? '0'].map(v => String(v).split('.').map(Number)); for (let i = 0; i < 3; i++) if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0); return false; };
  const names = new Map();
  for (const p of packages) for (const [name, at] of Object.entries(p.frameworks ?? {})) {
    if (at?.[os]) names.set(name, names.get(name) || above(at[os]));
  }
  return [...names].sort(([a], [b]) => a.localeCompare(b)).flatMap(([name, weak]) => weak
    ? ['-Xlinker', '-weak_framework', '-Xlinker', name] : ['-framework', name]);
}

/** Each package exports a retained implementation through the shared seam (LLP 1067.000.001 D1). */
export function packageAdapter(p) {
  return `import ExactPackage
@_cdecl("exact_package_create")
public func exactPackageCreate(_ raw: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer {
    let context = Unmanaged<ExactPackageContext>.fromOpaque(raw).takeUnretainedValue()
    let impl = ${p.className}(context: context)
    return Unmanaged.passRetained(ExactPackageImplementation(impl${p.authenticator ? ', authenticator: impl' : ''})).toOpaque()
}
`;
}

/** Each used package's configuration for an Apple `target` (`ios`, `macos` or `tvos`), by extension, refused as
 * package-config.mjs says; `release` is a production or distributed build. */
export const appleConfig = (app, target, extensions, release) =>
  packageConfig(app.dir, target, { extensions, release, development: !release, warn: (m) => console.warn(`${app.name}: ${m}`) });

/** The initial library contains metadata and factories, without importing a package's implementation, and each
 * package's configuration (`config`, [appleConfig]'s) as JSON, which `ExactPackageContext.config` reads. */
export function composedModule(packages, ownModule, config = new Map()) {
  const authenticator = packages.find(p => p.authenticator);
  const lines = ['// Written by host/apple/build.mjs; never edited.'];
  lines.push(`let exactAuthenticator: String? = ${authenticator ? JSON.stringify(authenticator.extension) : 'nil'}`);
  lines.push(`let exactStartAtLoad: [String] = [${packages.filter(p => p.start).map(p => JSON.stringify(p.extension)).join(', ')}]`);
  const members = packages.flatMap(p => (p.credentialMembers ?? []).map(name => `${JSON.stringify(name)}: ${JSON.stringify(p.extension)}`));
  lines.push(`let exactCredentialMembers: [String: String] = [${members.join(', ') || ':'}]`);
  lines.push(`let exactExtensions: [String: (ExactModule, String) -> ExactExtensionAdapter] = [${packages.map(p => `${JSON.stringify(p.extension)}: { ExactPackageLibrary.adapter($0, ${JSON.stringify(p.extension)}, module: ${JSON.stringify(p.module)}, session: $1) }`).join(', ') || ':'}]`);
  lines.push(`let exactPackageModules: [String: String] = [${packages.map(p => `${JSON.stringify(p.extension)}: ${JSON.stringify(p.module)}`).join(', ') || ':'}]`);
  const configured = packages.filter(p => Object.keys(config.get(p.extension) ?? {}).length);
  lines.push(`let exactPackageConfig: [String: String] = [${configured.map(p => `${JSON.stringify(p.extension)}: ${sourceString(JSON.stringify(config.get(p.extension)), 'swift')}`).join(', ') || ':'}]`);
  const views = packages.flatMap(p => (p.views ?? []).map(tag => `${JSON.stringify(tag)}: ExactNativeFactory(trackProps: ${JSON.stringify(p.trackProps?.[tag] ?? [])}, package: { try ExactExtensions.view($0, ${JSON.stringify(p.extension)}, ${JSON.stringify(tag)}, id: $1, props: $2, events: $3) })`));
  lines.push(`let exactPackageViews: [String: ExactNativeFactory] = [${views.join(', ') || ':'}]`);
  if (!ownModule) lines.push('final class ExactComposedModule: ExactModule {}', 'let exactModule: ExactModule.Type = ExactComposedModule.self');
  return lines.join('\n') + '\n';
}

/** Compile each package against the seam's link stub, then link its independent library.
 * The final app library supplies the seam; the stub permits app Swift to import a package
 * without a build-time link cycle (LLP 1067.000.001 D1, D5). */
export function packageCompiler({ packages, packageDir, packageTargets, packageCopies, seam, packagesRoot, swiftc, production, distribution, ios, tv, frameworkBundles = ios && production, minimum, app, extensions, swiftInputs }) {
  const compilesObjc = p => hasObjc(p, `${p.extension}'s Apple implementation`);
  packages.forEach(compilesObjc); // a half-declared bridge is refused before anything compiles
  const destination = tv ? 'tvos' : ios ? 'ios' : 'macos';
  // The OS a package directory compiles for: the build's own, or a roster probe route's, which its triple names.
  const osOf = (dir, flags = packageTargets.get(dir)[1]) => dir === packageDir ? destination : /-apple-(tvos|ios)/.exec(flags[flags.indexOf('-target') + 1])?.[1] ?? 'macos';
  const cache = { snapshots: new Map(), manifests: new Map(), destination };
  const graph = app ? appSwiftPackageGraph(app, packages, extensions, cache) : swiftPackageGraph(app, packages, cache);
  if (swiftInputs) {
    const captured = swiftInputs.filter(i => i.kind === 'swift-package').map(i => i.identity);
    const current = swiftPackageInventories(app, packages, destination, cache.snapshots).map(i => i.identity);
    const changed = [...captured.filter(row => !current.some(i => isDeepStrictEqual(i, row))), ...current.filter(row => !captured.some(i => isDeepStrictEqual(i, row)))];
    if (changed.length) throw new Error(`${changed[0].interface}/${changed[0].directory} changed after its bake. Run the build again.`);
  }
  if (graph.length) assertSwiftLock(app, graph);
  const placed = new Map();
  const productsByDirectory = new Map(), keysByDirectory = new Map(), resources = [], frameworks = [];
  const swiftRootDir = app ? swiftRoot(app) : undefined;
  let tmpNonce = 0, cacheGen = 0, stopped = false;
  const stoppers = new Set();
  const stopAllPlacements = () => { stopped = true; for (const fn of stoppers) fn(); };
  const makeRunner = () => {
    const children = new Set();
    let aborted = false;
    const stop = () => { aborted = true; for (const c of children) if (c.exitCode === null && !c.killed) c.kill(); };
    stoppers.add(stop);
    const run = args => new Promise((accept, reject) => {
      if (aborted || stopped) return reject(new Error('host/apple: package compilation aborted'));
      const child = spawn('xcrun', args, { stdio: ['ignore', 'pipe', 'pipe'] });
      if (children.size === 0) process.once('exit', stop);
      children.add(child);
      let stderr = '', stdout = '', settled = false;
      child.stdout?.on('data', chunk => { stdout += chunk; });
      child.stderr?.on('data', chunk => { stderr += chunk; });
      const finish = (status, error) => {
        if (settled) return;
        settled = true;
        children.delete(child);
        if (children.size === 0) process.removeListener('exit', stop);
        if (status === 0 && !error) return accept();
        const output = `${stdout}${stderr}${error?.message ?? ''}`;
        const err = new Error(`host/apple: package compilation failed:\n${stderr || error?.message || stdout}`);
        err.staleCache = staleModuleCache(args, output);
        reject(err);
      };
      child.once('error', error => finish(null, error));
      child.once('close', status => finish(status, null));
    });
    return { run, stop, isAborted: () => aborted || stopped, release: () => { stoppers.delete(stop); process.removeListener('exit', stop); } };
  };
  const flags = (dir, cachePath) => ['--sdk', packageTargets.get(dir)[0], 'swiftc',
    '-module-cache-path', cachePath,
    '-parse-as-library', swiftOptimization(), '-swift-version', '5', ...packageTargets.get(dir)[1]];
  const objectArgs = (name, sources, dir, cachePath, linkName = name) => [...flags(dir, cachePath), '-wmo', '-module-name', name,
    ...(linkName ? ['-module-link-name', linkName] : []),
    '-emit-module', '-emit-module-path', resolve(dir, `${name}.swiftmodule`),
    '-I', dir, '-c', ...sources, '-o', resolve(dir, `${name}.o`)];
  const copies = new Set(packageCopies?.flat());
  const kept = async (name, args, sources, imports, dir, compile, keyOptions) => {
    const sourceTexts = sources.map(f => readFileSync(f, 'utf8'));
    const pathSensitive = Boolean(keyOptions?.pathSensitive) || sourceTexts.some(isPathSensitive);
    const keyArgs = packageKeyArgs(args, dir, packageDir, copies, name, { root: exactRoot, appDir: app?.dir, swiftRootDir, pathSensitive });
    const key = createHash('sha256').update(JSON.stringify([name, keyArgs, sourceTexts, imports, swiftc])).digest('hex').slice(0, 20);
    const uncached = () => ({ key: `uncached-${randomUUID()}`, cached: false });
    const entry = resolve(packagesRoot, 'packages-kept', `${name}-${key}`);
    const outputs = d => readdirSync(d).filter(f => f.startsWith(`${name}.`) && !f.endsWith('.d'));
    if (keyOptions?.allowCache !== false && existsSync(entry)) {
      for (const f of outputs(entry)) copyFileSync(resolve(entry, f), resolve(dir, f));
      return { key, cached: true };
    }
    await compile();
    if (keyOptions?.allowCache === false || (keyOptions?.canCache && !keyOptions.canCache())) return uncached();
    const making = `${entry}.${process.pid}.${++tmpNonce}.tmp`;
    rmSync(making, { recursive: true, force: true });
    mkdirSync(making, { recursive: true });
    for (const f of outputs(dir)) copyFileSync(resolve(dir, f), resolve(making, f));
    try { renameSync(making, entry); }
    catch { rmSync(making, { recursive: true, force: true }); }
    return { key, cached: true };
  };
  const objcSkipDir = new Set(['.git', 'node_modules', 'target', '.build']);
  const objcSkipFile = name => /\.(?:swift|md)$/i.test(name) || name === 'exact.json' || name === 'package.json' || name === '.DS_Store';
  const sdkRootOf = (sdkName, explicitSdk) => {
    if (explicitSdk) { try { return realpathSync(explicitSdk); } catch { return null; } }
    if (!resolvedSdkRoots.has(sdkName)) {
      const out = spawnSync('xcrun', ['--sdk', sdkName, '--show-sdk-path'], { encoding: 'utf8' });
      const raw = out.status === 0 ? out.stdout.trim() : '';
      let real = null;
      if (raw) { try { real = realpathSync(raw); } catch {} }
      resolvedSdkRoots.set(sdkName, real);
    }
    return resolvedSdkRoots.get(sdkName);
  };
  const toolchainRootOf = sdkName => {
    if (!resolvedToolchainRoots.has(sdkName)) {
      const out = spawnSync('xcrun', ['--sdk', sdkName, '--find', 'clang'], { encoding: 'utf8' });
      const clang = out.status === 0 ? out.stdout.trim() : '';
      let real = null;
      if (clang) { try { real = realpathSync(resolve(dirname(clang), '..')); } catch {} }
      resolvedToolchainRoots.set(sdkName, real);
    }
    return resolvedToolchainRoots.get(sdkName);
  };
  const isWithin = (p, root) => Boolean(root) && (p === root || p.startsWith(root + sep));
  const tzStampOf = ms => `${process.env.TZ ?? ''}|${new Date(ms).toString()}`;
  const tokenizeMake = str => {
    const out = [];
    let cur = '';
    for (let k = 0; k < str.length; k++) {
      const ch = str[k];
      if (ch === '\\') {
        let run = 1;
        while (k + run < str.length && str[k + run] === '\\') run++;
        const next = str[k + run];
        if (next === ' ' || next === '#' || next === ':') {
          cur += '\\'.repeat(Math.floor(run / 2));
          if (run % 2 === 1) { cur += next; k += run; }
          else k += run - 1;
        } else {
          cur += '\\'.repeat(run);
          k += run - 1;
        }
      } else if (ch === '$' && str[k + 1] === '$') {
        cur += '$'; k++;
      } else if (/\s/.test(ch)) {
        if (cur) { out.push(cur); cur = ''; }
      } else {
        cur += ch;
      }
    }
    if (cur) out.push(cur);
    return out;
  };
  const parseMakeDeps = text => {
    const joined = text.replace(/\\\r?\n/g, ' ');
    const rules = [];
    for (const rawLine of joined.split(/\r?\n/)) {
      const line = rawLine.replace(/^\s+/, '');
      if (!line) continue;
      let colon = -1;
      for (let k = 0; k < line.length; k++) {
        if (line[k] === '\\') { k++; continue; }
        if (line[k] === ':') { colon = k; break; }
      }
      if (colon < 0) return null;
      const targets = tokenizeMake(line.slice(0, colon));
      const deps = tokenizeMake(line.slice(colon + 1));
      if (!targets.length) return null;
      rules.push({ targets, deps });
    }
    return rules.length ? rules : null;
  };
  const objcSnapshots = new Map();
  const snapshotObjc = p => {
    if (objcSnapshots.has(p.module)) return objcSnapshots.get(p.module);
    const headerPath = resolve(p.objcModule.header);
    const headerDir = dirname(headerPath);
    const entries = new Map(); // logical path -> { path, real, sha256, mtimeMs, tzStamp, text }
    const byReal = new Map(); // canonical realpath -> { sha256, mtimeMs, tzStamp, text }
    const queue = [];
    const addFile = filePath => {
      const abs = resolve(filePath);
      if (entries.has(abs)) return;
      let st, real;
      try { st = statSync(abs); if (!st.isFile()) return; real = realpathSync(abs); } catch { return; }
      let content = byReal.get(real);
      if (!content) {
        const buf = readFileSync(real);
        const mtimeMs = Math.floor(st.mtimeMs);
        content = { sha256: createHash('sha256').update(buf).digest('hex'), mtimeMs, tzStamp: tzStampOf(mtimeMs), text: buf.toString('latin1') };
        byReal.set(real, content);
      }
      entries.set(abs, { path: abs, real, ...content });
      queue.push({ path: abs, text: content.text });
    };
    addFile(headerPath);
    for (const src of p.objc) addFile(src);
    // Capture local #include/#import closure (including ../Shared/*.inc, hidden files, and symlinks)
    // without copying or mutating the authored include layout.
    const includeRe = /^[ \t]*#[ \t]*(?:include|import|include_next)[ \t]*(?:"([^"]+)"|<([^>]+)>)/gm;
    while (queue.length) {
      const cur = queue.shift();
      let m;
      includeRe.lastIndex = 0;
      while ((m = includeRe.exec(cur.text))) {
        const target = m[1] ?? m[2];
        const bases = m[1] ? [dirname(cur.path), headerDir] : [headerDir];
        for (const base of bases) {
          const cand = isAbsolute(target) ? target : resolve(base, target);
          if (existsSync(cand)) { addFile(cand); break; }
        }
      }
    }
    // Also scan headerDir and source dirs (preserving logical paths for symlinks, cycle-guarded by ancestor realpath).
    const walkedLogicalDirs = new Set();
    const walkDir = (dir, ancestors = new Set()) => {
      const absDir = resolve(dir);
      if (walkedLogicalDirs.has(absDir)) return;
      let real;
      try { real = realpathSync(absDir); } catch { return; }
      if (ancestors.has(real)) return;
      walkedLogicalDirs.add(absDir);
      const nextAncestors = new Set(ancestors);
      nextAncestors.add(real);
      let dirEntries;
      try { dirEntries = readdirSync(absDir, { withFileTypes: true }); } catch { return; }
      for (const e of dirEntries.sort((a, b) => a.name.localeCompare(b.name))) {
        const full = resolve(absDir, e.name);
        let st;
        try { st = statSync(full); } catch { continue; }
        if (st.isDirectory()) { if (!objcSkipDir.has(e.name)) walkDir(full, nextAncestors); }
        else if (st.isFile() && !objcSkipFile(e.name)) addFile(full);
      }
    };
    walkDir(headerDir);
    for (const src of p.objc) walkDir(dirname(src));
    const records = [...entries.values()];
    const splicedTexts = records.map(r => r.text.replace(/\\\r?\n/g, ''));
    const usesHasInclude = splicedTexts.some(t => /\b__has_include(?:_next)?\b/.test(t));
    const usesComputedInclude = splicedTexts.some(t => /^[ \t]*#[ \t]*(?:include|import|include_next)[ \t]*[^"<\s]/m.test(t));
    const hasTokenPaste = splicedTexts.some(t => t.includes('##') || t.includes('%:%:'));
    const pathSensitive = hasTokenPaste || splicedTexts.some(t => /\b(?:__FILE__|__FILE_NAME__|__BASE_FILE__|__builtin_FILE|assert|NSAssert|__TIMESTAMP__)\b/.test(t));
    const usesTimestamp = hasTokenPaste || splicedTexts.some(t => /\b__TIMESTAMP__\b/.test(t));
    const labelOf = file => {
      if (pathSensitive) return file;
      if (app?.dir && (file === app.dir || file.startsWith(app.dir + sep))) return `app:${relative(app.dir, file).split(sep).join('/')}`;
      if (file === exactRoot || file.startsWith(exactRoot + sep)) return `exact:${relative(exactRoot, file).split(sep).join('/')}`;
      return `rel:${relative(headerDir, file).split(sep).join('/')}`;
    };
    const rootPairs = [];
    for (const raw of new Set([headerDir, ...p.objc.map(s => dirname(resolve(s)))])) {
      try { rootPairs.push([raw, realpathSync(raw)]); } catch {}
    }
    const canonEntries = new Map();
    for (const r of records) {
      canonEntries.set(r.path, r.real);
      for (const [rawRoot, realRoot] of rootPairs) {
        if (isWithin(r.path, rawRoot)) canonEntries.set(resolve(realRoot, relative(rawRoot, r.path)), r.real);
      }
      const parent = dirname(r.path);
      try {
        if (!lstatSync(parent).isSymbolicLink()) canonEntries.set(resolve(realpathSync(parent), basename(r.path)), r.real);
      } catch {}
    }
    const digest = records
      .map(r => usesTimestamp
        ? [labelOf(r.path), labelOf(r.real), r.sha256, r.mtimeMs, r.tzStamp]
        : [labelOf(r.path), labelOf(r.real), r.sha256])
      .sort(([a, ar], [b, br]) => a.localeCompare(b) || ar.localeCompare(br));
    const snap = { headerPath, headerDir, entries, canonEntries, digest, pathSensitive, usesTimestamp, uncacheable: usesHasInclude || usesComputedInclude };
    objcSnapshots.set(p.module, snap);
    return snap;
  };
  const objcUnchanged = (snap, extraDeps = []) => {
    for (const r of snap.entries.values()) {
      try {
        if (realpathSync(r.path) !== r.real) return false;
        const st = statSync(r.path);
        if (snap.usesTimestamp) {
          const mtimeMs = Math.floor(st.mtimeMs);
          if (mtimeMs !== r.mtimeMs || tzStampOf(mtimeMs) !== r.tzStamp) return false;
        }
        if (createHash('sha256').update(readFileSync(r.path)).digest('hex') !== r.sha256) return false;
      } catch { return false; }
    }
    for (const dep of extraDeps) {
      const abs = resolve(dep);
      let real;
      try { real = realpathSync(abs); } catch { return false; }
      const known = snap.entries.get(abs)?.real ?? snap.canonEntries.get(abs);
      if (!known || known !== real) return false;
    }
    return true;
  };
  const verifyDepfile = (depPath, expectedTarget, snap, requiredReals, allowedRoots, allowedReals = new Set()) => {
    if (!existsSync(depPath)) return false;
    const rules = parseMakeDeps(readFileSync(depPath, 'utf8'));
    if (!rules || !rules.length) return false;
    let targetReal;
    try { targetReal = realpathSync(expectedTarget); } catch { return false; }
    let matchedTargetWithRequired = false;
    const localDeps = [];
    for (const rule of rules) {
      const targetMatched = rule.targets.some(target => { try { return realpathSync(target) === targetReal; } catch { return false; } });
      let ruleRequired = false;
      for (const dep of rule.deps) {
        let real;
        try { real = realpathSync(dep); } catch { return false; }
        if (requiredReals.has(real)) ruleRequired = true;
        if (allowedReals.has(real) || allowedRoots.some(root => isWithin(real, root))) continue;
        localDeps.push(dep);
      }
      if (targetMatched && ruleRequired) matchedTargetWithRequired = true;
    }
    return matchedTargetWithRequired && objcUnchanged(snap, localDeps);
  };
  const libraries = packages.map(p => ({ module: p.module, load: `lib${p.module}.dylib`, framework: p.module,
    built: resolve(packageDir, `${p.module}.dylib`), placed: resolve(packageDir, `${p.module}.framework`),
    privacyManifest: p.privacyManifest }));
  const placeImpl = async dir => {
    const runner = makeRunner();
    let cachePath = dir === packageDir ? resolve(packagesRoot, 'modules-module-cache') : resolve(packagesRoot, `probe-module-cache-${basename(dir)}`);
    const nextCache = () => { cachePath = resolve(dir, `retry-module-cache-${++cacheGen}`); return cachePath; };
    try {
    mkdirSync(dir, { recursive: true });
    const wrapped = dir === packageDir && frameworkBundles;
    const os = osOf(dir) === 'macos' ? 'macos' : 'ios'; // tvOS reads the manifest's iOS section
    const platform = dir !== packageDir && packageTargets.get(dir)[1].some(arg => arg.endsWith('-macabi')) ? 'maccatalyst' : osOf(dir);
    const traitChecks = [];
    const declarations = swiftPackageGraph({ dir: app?.dir, manifest: { host: { [os]: app?.manifest.host?.[os] } } }, packages, { ...cache, traitChecks }, platform);
    verifySwiftCopies(cache.snapshots);
    const product = declarations.length ? buildSwiftDependencies({ app, graph, declarations, traitChecks,
      compile: flags(dir, cachePath).slice(3), sdkName: packageTargets.get(dir)[0], directory: dir, wrapped }) : null;
    if (product) {
      verifySwiftCopies(cache.snapshots);
      for (const library of product.libraries) library.privacyManifestPaths = packages
        .filter(p => p.swiftPackages?.length).map(p => p.privacyManifest);
      productsByDirectory.set(dir, [product]);
      if (dir === packageDir) {
        libraries.push(...product.libraries);
        frameworks.push(...product.frameworks);
        resources.push(...product.resources);
      }
    }
    if (!packages.length) return;
    const coreName = wrapped ? '@rpath/ExactModules.framework/ExactModules' : '@rpath/libexact_modules.dylib';
    const buildCondition = production || distribution ? [] : ['-D', 'EXACT_DEVELOPMENT'];
    const seamArgs = cp => [
      [...objectArgs('ExactPackage', [seam], dir, cp, null), ...buildCondition],
      [...flags(dir, cp), ...buildCondition, '-module-name', 'ExactPackage', '-emit-module',
        '-emit-module-path', resolve(dir, 'ExactPackage.swiftmodule'),
        '-emit-tbd', '-emit-tbd-path', resolve(dir, 'ExactPackage.tbd'),
        '-Xfrontend', '-tbd-install_name', '-Xfrontend', coreName, seam],
    ];
    const [seamObject, stub] = seamArgs(cachePath);
    const compileSeam = async () => {
      try { await runner.run(seamObject); await runner.run(stub); }
      catch (err) {
        if (!err.staleCache) throw err;
        // Retry in an isolated cache generation rather than deleting a cache another concurrent placement may read.
        const [retryObj, retryStub] = seamArgs(nextCache());
        await runner.run(retryObj); await runner.run(retryStub);
      }
    };
    const { key: seamKey } = await kept('ExactPackage', [...seamObject, ...stub], [seam], [], dir, compileSeam);
    copyFileSync(resolve(dir, 'ExactPackage.tbd'), resolve(dir, 'libexact_modules.tbd'));
    const packageKeys = new Map();
    const productImportRoots = [];
    if (product?.imports) {
      for (let k = 0; k < product.imports.length; k++) {
        if (['-I', '-F', '-Fsystem'].includes(product.imports[k]) && product.imports[k + 1]) {
          try { productImportRoots.push(realpathSync(product.imports[k + 1])); } catch {}
        }
      }
    }
    const compilePackage = async (p, i, cp) => {
      const adapter = resolve(dir, `adapter-${p.module}.swift`);
      writeFileSync(adapter, packageAdapter(p));
      const sources = [...packageCopies[i], adapter];
      // Compile package Objective-C sources via Clang module.modulemap + -I (LLP 1156.008.001 A3).
      const objcImports = [], objcObjects = [], objcInputs = [];
      let objcSnap = null, objcCacheable = true, objcSdkInfo = null, objcModuleMapReal = null;
      if (compilesObjc(p)) {
        const objcDir = resolve(dir, `objc-${p.module}`);
        rmSync(objcDir, { recursive: true, force: true });
        mkdirSync(objcDir, { recursive: true });
        const snap = snapshotObjc(p);
        objcSnap = snap;
        objcCacheable = !snap.uncacheable;
        const moduleMapPath = resolve(objcDir, 'module.modulemap');
        writeFileSync(moduleMapPath, objcModuleMap(p.objcModule.name, snap.headerPath));
        objcModuleMapReal = realpathSync(moduleMapPath);
        objcImports.push('-I', objcDir);
        objcInputs.push([p.objcModule.name, basename(snap.headerPath), snap.digest]);
        const [sdkName, targetFlags] = packageTargets.get(dir);
        const targetAt = targetFlags.indexOf('-target'), sdkAt = targetFlags.indexOf('-sdk');
        const clangTarget = targetAt >= 0 ? ['-target', targetFlags[targetAt + 1]] : [];
        const clangSdk = sdkAt >= 0 ? ['-isysroot', targetFlags[sdkAt + 1]] : [];
        const clangFsys = [];
        for (let k = 0; k < targetFlags.length; k++) if (targetFlags[k] === '-Fsystem') clangFsys.push('-iframework', targetFlags[k + 1]);
        objcSdkInfo = { sdkName, explicitSdk: clangSdk[1] };
        const clangRoots = () => [sdkRootOf(sdkName, clangSdk[1]), toolchainRootOf(sdkName), existsSync(cp) ? realpathSync(cp) : null].filter(Boolean);
        for (let j = 0; j < p.objc.length; j++) {
          const src = p.objc[j];
          const srcReal = realpathSync(src);
          const objName = `${p.module}_objc_${j}`;
          const objPath = resolve(dir, `${objName}.o`);
          const depPath = resolve(objcDir, `${objName}.d`);
          const clangArgs = ['--sdk', sdkName, 'clang', ...objcFlags, `-fmodules-cache-path=${cp}`, ...clangTarget, ...clangSdk, ...clangFsys,
            '-I', snap.headerDir, '-MD', '-MF', depPath, '-c', src, '-o', objPath];
          const objResult = await kept(objName, clangArgs, [src], [snap.digest], dir, () => {
            rmSync(depPath, { force: true });
            return runner.run(clangArgs);
          }, {
            pathSensitive: snap.pathSensitive,
            allowCache: !snap.uncacheable,
            canCache: () => verifyDepfile(depPath, objPath, snap, new Set([srcReal]), clangRoots()),
          });
          objcCacheable &&= objResult.cached;
          objcObjects.push(objPath);
          objcInputs.push(objResult.key);
        }
      }
      const sdkImports = p.swiftPackages?.length ? ['-D', 'SWIFT_PACKAGE', ...product.imports] : [];
      const swiftDepArgs = objcSnap ? ['-emit-dependencies'] : [];
      const swiftObjPath = resolve(dir, `${p.module}.o`);
      const swiftObjDepPath = resolve(dir, `${p.module}.d`);
      const object = [...objectArgs(p.module, sources, dir, cp), ...objcImports, ...sdkImports, ...swiftDepArgs, ...buildCondition];
      const pkgOs = osOf(dir);
      const floor = minimum && typeof minimum === 'object' ? minimum[pkgOs] : minimum;
      const link = [...flags(dir, cp), '-emit-library', swiftObjPath, ...objcObjects,
        '-L', dir, '-lexact_modules', ...systemFrameworks([p], pkgOs, floor),
        ...moduleLibraryLinkArgs({ wrapped, module: p.module }), ...(p.swiftPackages?.length ? product.link : []), '-o', resolve(dir, `${p.module}.dylib`)];
      const sourceReals = new Set(sources.map(s => realpathSync(s)));
      const pkgResult = await kept(p.module, [...object, ...link], sources, [seamKey, product?.digest, ...objcInputs], dir, async () => {
        rmSync(swiftObjDepPath, { force: true });
        await runner.run(object);
        await runner.run(link);
      }, objcSnap ? {
        pathSensitive: objcSnap.pathSensitive,
        allowCache: objcCacheable,
        canCache: () => {
          const seamReals = readdirSync(dir)
            .filter(f => f.startsWith('ExactPackage.') || f.startsWith('libexact_modules.'))
            .map(f => { try { return realpathSync(resolve(dir, f)); } catch { return null; } })
            .filter(Boolean);
          const allowedReals = new Set([...sourceReals, objcModuleMapReal, ...seamReals]);
          const roots = [sdkRootOf(objcSdkInfo.sdkName, objcSdkInfo.explicitSdk), toolchainRootOf(objcSdkInfo.sdkName), existsSync(cp) ? realpathSync(cp) : null, ...(p.swiftPackages?.length ? productImportRoots : [])].filter(Boolean);
          return objcCacheable && verifyDepfile(swiftObjDepPath, swiftObjPath, objcSnap, sourceReals, roots, allowedReals);
        },
      } : undefined);
      packageKeys.set(p.module, pkgResult.key);
      copyFileSync(resolve(dir, `${p.module}.dylib`), resolve(dir, `lib${p.module}.dylib`));
    };
    const jobs = Math.max(1, Math.min(packages.length, Number(process.env.EXACT_SWIFT_JOBS) || Math.min(availableParallelism(), 4)));
    let cursor = 0;
    const failed = [];
    let staleCache = null;
    await Promise.all(Array.from({ length: jobs }, async () => {
      while (!runner.isAborted() && cursor < packages.length) {
        const i = cursor++;
        try { await compilePackage(packages[i], i, cachePath); }
        catch (err) {
          failed.push({ i, err });
          if (err.staleCache) staleCache ??= err.staleCache;
          else { runner.stop(); break; }
        }
      }
    }));
    if (failed.length && staleCache && failed.every(f => f.err.staleCache) && !runner.isAborted()) {
      const retryCache = nextCache();
      for (const { i } of failed) await compilePackage(packages[i], i, retryCache);
    } else if (failed.length) {
      throw failed[0].err;
    }
    keysByDirectory.set(dir, packageKeys);
    } finally { runner.release(); }
  };
  const place = dir => {
    if (!placed.has(dir)) {
      const promise = placeImpl(dir).catch(err => { placed.delete(dir); throw err; });
      placed.set(dir, promise);
    }
    return placed.get(dir);
  };
  const objcImports = dir => packages.filter(compilesObjc).flatMap(p => ['-I', resolve(dir, `objc-${p.module}`)]);
  const imports = dir => [...(productsByDirectory.get(dir) ?? []).flatMap(p => p.imports), ...objcImports(dir)];
  const link = dir => (productsByDirectory.get(dir) ?? []).flatMap(p => p.link);
  const stamp = dir => JSON.stringify([
    ...packages.map(p => [p.module, keysByDirectory.get(dir)?.get(p.module) ?? null,
      createHash('sha256').update(readFileSync(resolve(dir, `${p.module}.dylib`))).digest('hex')]),
    ...(productsByDirectory.get(dir) ?? []).map(p => p.digest),
  ]);
  return { graph, place, stop: stopAllPlacements, libraries, frameworks, resources, imports, link, stamp, products: dir => productsByDirectory.get(dir) ?? [] };
}

const swiftPathIdentity = path => basename(path).replace(/\.git$/i, '').toLowerCase();
const swiftIdentity = url => swiftPathIdentity(new URL(url).pathname);
const swiftURL = url => url.replace(/\/+$/, '').replace(/\.git$/i, '');

function swiftPackageSnapshot(app, owner, snapshots) {
  if (snapshots.has(owner)) return snapshots.get(owner);
  const generated = swiftPackageOutputs(app, owner), omitted = [];
  const digest = swiftPackageFiles(app.dir, owner, undefined, omitted, generated);
  const cache = resolve(swiftRoot(app), 'sources');
  mkdirSync(cache, { recursive: true });
  // A changed copy can still have a reader. Publish a fresh generation beside it.
  let path;
  for (let generation = 0; ; generation++) {
    const parent = resolve(cache, generation ? `${digest}-${generation}` : digest);
    mkdirSync(parent, { recursive: true });
    path = resolve(parent, basename(realpathSync(owner)));
    if (!lstatSync(path, { throwIfNoEntry: false })) {
      const making = mkdtempSync(resolve(cache, 'copy-'));
      try {
        if (swiftPackageFiles(app.dir, owner, making, [], generated) !== digest) throw new Error(`${owner} changed while copying the Swift package. Run the build again.`);
        try { renameSync(making, path); break; }
        catch (error) { if (!lstatSync(path, { throwIfNoEntry: false })) throw error; }
      } finally { rmSync(making, { recursive: true, force: true }); }
    }
    try {
      if (lstatSync(path).isDirectory() && swiftPackageFiles(null, path, undefined, omitted) === digest) break;
    } catch { /* A damaged copy is skipped, including one with a broken link. */ }
  }
  const snapshot = { path: realpathSync(path), digest, omitted, generated };
  snapshots.set(owner, snapshot);
  return snapshot;
}

function verifySwiftCopies(snapshots) {
  for (const [owner, { path, digest, omitted }] of snapshots) {
    if (swiftPackageFiles(null, path, undefined, omitted) !== digest) throw new Error(`${owner}: the cached Swift package changed during the build. Run the build again.`);
  }
}

// SwiftPM resolves a dependency's relative paths from its declared directory. dump-package
// runs it as the root and canonicalizes that directory. Keep the declared path for both.
function dumpShippedPackage(app, root, directory) {
  const scratch = resolve(swiftRoot(app), 'inspect');
  const dump = path => JSON.parse(swiftRun(['package', '--package-path', path, '--scratch-path', scratch, 'dump-package'], path));
  if (directory === realpathSync(directory)) return dump(directory);
  mkdirSync(scratch, { recursive: true });
  const view = mkdtempSync(resolve(scratch, 'manifest-'));
  try {
    let source = root, dest = view;
    for (const part of [...relative(root, directory).split('/'), null]) {
      for (const name of readdirSync(source)) {
        if (name === part) mkdirSync(resolve(dest, name));
        else symlinkSync(resolve(source, name), resolve(dest, name));
      }
      if (!part) break;
      source = resolve(source, part);
      dest = resolve(dest, part);
    }
    const manifest = dump(dest);
    for (const dep of manifest.dependencies) {
      const local = dep.fileSystem?.[0];
      if (local && within(view, local.path)) {
        local.path = resolve(root, relative(view, local.path));
        local.identity = swiftPathIdentity(local.path);
      }
    }
    return manifest;
  } finally { rmSync(view, { recursive: true, force: true }); }
}

function shippedSwiftPackage(app, impl, value, { snapshots, manifests }, claim, platform, checks) {
  const owner = impl.swiftPackageRoot, source = impl.swiftPackagesSource;
  const snapshot = swiftPackageSnapshot(app, owner, snapshots);
  const original = path => resolve(owner, relative(snapshot.path, path));
  const manifest = resolve(snapshot.path, relative(owner, source));
  if (!within(snapshot.path, manifest) || !within(snapshot.path, realpathSync(manifest))) throw new Error(`${source} escapes the package directory ${owner}`);
  if (!isDeepStrictEqual(JSON.parse(readFileSync(manifest)).swiftPackages, impl.swiftPackages)) throw new Error(`${source} changed while capturing Swift packages. Run the build again.`);
  const inspected = new Map();
  function inspect(directory, identity = swiftPathIdentity(directory)) {
    if (!within(snapshot.path, directory) || existsSync(directory) && !within(snapshot.path, realpathSync(directory))) throw new Error(`${source}: ${directory} escapes the shipped package`);
    const physical = existsSync(directory) ? realpathSync(directory) : directory;
    for (const name of snapshot.omitted) {
      const link = resolve(snapshot.path, name);
      // A workspace install beside Package.swift can be unrelated. It stays out
      // of the copy. A Swift dependency that actually names it is refused here.
      const workspaceInstall = /(?:^|\/)node_modules\/(?:@[^/]+\/)?[^/]+$/.test(name);
      if (within(link, directory) || (!workspaceInstall && within(physical, link))) throw new Error(`${resolve(owner, name)} escapes the package directory ${owner} or has no target`);
    }
    const file = resolve(directory, 'Package.swift');
    if (!existsSync(file) || !statSync(file).isFile()) throw new Error(`${original(directory)} has no Package.swift`);
    claim(identity, resolve(realpathSync(owner), relative(snapshot.path, physical)), source);
    if (inspected.has(directory)) return inspected.get(directory);
    if (!manifests.has(directory)) {
      try {
        manifests.set(directory, dumpShippedPackage(app, snapshot.path, directory));
      } catch (error) { throw new Error(`${original(file)}: ${error.message}`); }
    }
    const description = manifests.get(directory), locals = new Map();
    const pkg = { description, locals, file: original(file), identity };
    inspected.set(directory, pkg);
    for (const dependency of description.dependencies) {
      const local = dependency.fileSystem?.[0];
      if (local) {
        locals.set((local.nameForTargetDependencyResolutionOnly ?? local.identity).toLowerCase(), { traits: local.traits, load: () => inspect(local.path, local.identity) });
        continue;
      }
      const dep = dependency.sourceControl?.[0], url = dep?.location.remote?.[0]?.urlString;
      const version = dep?.requirement.exact?.[0];
      if (!url || !version) throw new Error(`${original(file)}: ${url ?? JSON.stringify(dependency)} must be a remote URL at an exact version or a package inside ${owner}`);
      if (!impl.swiftPackages.some(p => p.url && swiftURL(p.url) === swiftURL(url) && p.exactVersion === version)) {
        throw new Error(`${original(file)}: list ${url} at exactVersion ${version} in ${source}`);
      }
    }
    return pkg;
  }
  const directory = resolve(dirname(manifest), value.path), pkg = inspect(directory);
  for (const name of value.products) if (!pkg.description.products.some(p => p.name === name)) throw new Error(`${pkg.file} does not declare product ${name} requested by ${source}`);
  if (platform) checks.push({ pkg, names: value.products, platform });
  return { ...value, path: directory, digest: snapshot.digest };
}

// SwiftPM evaluates the manifest on the build machine. Its platform conditions
// select edges and settings on the destination, independently of that machine.
function checkSwiftSettings(checks, resolved) {
  const seen = new Map(), host = process.platform === 'darwin' ? 'macos' : process.platform;
  let usesTraits = false;
  function use(pkg, names, destination, requested) {
    const declared = pkg.description.traits ?? [];
    usesTraits ||= declared.length > 0;
    const traits = new Set(resolved ? resolved.get(pkg.identity) : requested);
    if (!resolved) for (const name of traits) {
      for (const implied of declared.find(t => t.name === name)?.enabledTraits ?? []) traits.add(implied);
    }
    const traitKey = JSON.stringify([...traits].sort());
    for (const name of names) visit(pkg.description.products.find(p => p.name === name), destination);
    function visit(item, os) {
      if (!item) return;
      if (item.type === 'macro' || item.type === 'plugin') os = host;
      const key = os + traitKey;
      if (!seen.has(item)) seen.set(item, new Set());
      if (seen.get(item).has(key)) return;
      seen.get(item).add(key);
      const applies = condition => (!condition?.platformNames?.length || condition.platformNames.includes(os))
        && (!condition?.traits?.length || condition.traits.some(t => traits.has(t)));
      if (item.settings?.some(s => Object.hasOwn(s.kind, 'unsafeFlags') && applies(s.condition))) throw new Error(`${pkg.file}: ${item.name} uses unsafeFlags`);
      const target = name => pkg.description.targets.find(t => t.name === name);
      for (const name of item.targets ?? []) visit(target(name), os);
      function product(name, owner, platform) {
        const dependency = pkg.locals.get((owner ?? name).toLowerCase());
        // Before tools 5.2 SwiftPM looked up an unqualified product in every dependency.
        const legacy = Bun.semver.order(pkg.description.toolsVersion._version, '5.2.0') < 0;
        const candidates = dependency ? [dependency] : !owner && legacy ? pkg.locals.values() : [];
        for (const dep of candidates) use(dep.load(), [name], platform,
          (dep.traits ?? [{ name: 'default' }]).filter(t => applies(t.condition)).map(t => t.name));
      }
      for (const dependency of item.dependencies ?? []) {
        const args = dependency.target ?? dependency.byName ?? dependency.product;
        if (!applies(args.at(-1))) continue;
        if (dependency.product) product(args[0], args[1], os);
        else if (target(args[0])) visit(target(args[0]), os);
        else product(args[0], undefined, os);
      }
      for (const { plugin } of item.pluginUsages ?? []) {
        if (plugin[1]) product(plugin[0], plugin[1], host);
        else visit(target(plugin[0]), host);
      }
    }
  }
  for (const { pkg, names, platform } of checks) use(pkg, names, platform, ['default']);
  return usesTraits;
}

// Different consumers can enable different traits on the same package. SwiftPM
// reports their union for the generated root after resolving the locked graph.
function checkResolvedSwiftTraits(checks, dir, scratch) {
  if (!checks.length) return;
  const args = ['package', '--disable-automatic-resolution', ...(scratch ? ['--scratch-path', scratch] : []), 'show-dependencies', '--format', 'json'];
  const traits = new Map();
  function collect(pkg) {
    traits.set(pkg.identity, pkg.traits ?? []);
    for (const child of pkg.dependencies) collect(child);
  }
  collect(JSON.parse(swiftRun(args, dir)));
  checkSwiftSettings(checks, traits);
}

/** One graph for both Apple destinations and the app's own Swift (LLP 1133.001 D9). */
export function swiftPackageGraph(app, bound = [], cache = { snapshots: new Map(), manifests: new Map() }, building) {
  const declarations = ['ios', 'macos'].map(os => ({ source: `${resolve(app?.dir ?? '.', 'app.json')} host.${os}.swiftPackages`, values: app?.manifest?.host?.[os]?.swiftPackages }));
  for (const impl of bound) declarations.push({ source: `${impl.swiftPackagesSource ?? impl.extension} swiftPackages`, values: impl.swiftPackages, impl });
  const graph = new Map(), origins = new Map(), checks = [];
  function claim(identity, location, source) {
    const previous = origins.get(identity);
    if (previous && previous.location !== location) throw new Error(`Swift package conflict: ${previous.source} requests ${previous.location}; ${source} requests ${location}. Use one source of ${identity}.`);
    origins.set(identity, { location, source });
  }
  for (const { source, values, impl } of declarations) {
    const problems = swiftPackagesProblems(values, source, !!impl?.swiftPackageRoot);
    if (problems.length) throw new Error(problems.join('\n'));
    const target = impl?.swiftPackageTarget ?? cache.destination ?? 'macos';
    const platform = building ?? (!cache.destination || cache.destination === target ? target : null);
    for (const declared of values ?? []) {
      const value = declared.path ? shippedSwiftPackage(app, impl, declared, cache, claim, platform, checks) : declared;
      const identity = value.path ? swiftPathIdentity(value.path) : swiftIdentity(value.url);
      if (value.url) claim(identity, `${swiftURL(value.url)} at ${value.exactVersion}`, source);
      graph.set(identity, { ...value, identity, source, products: [...new Set([...(graph.get(identity)?.products ?? []), ...value.products])].sort() });
    }
  }
  if (checkSwiftSettings(checks)) cache.traitChecks?.push(...checks);
  return [...graph.values()].sort((a, b) => a.identity.localeCompare(b.identity));
}

/** Apple targets the app ships: explicit manifest platforms win (`ios` covers tvOS); authored crates infer only when the manifest declares none. */
function appleTargets(app) {
  const base = app?.manifest?.[baseManifest] ?? app?.manifest;
  const keys = [base?.host, base?.deploy?.store, base?.deploy?.binaries].flatMap(table => Object.keys(table ?? {}));
  if (keys.length) return [...(keys.includes('ios') ? ['ios', 'tvos'] : []), ...(keys.includes('macos') ? ['macos'] : [])];
  const authored = kinds => Boolean(app?.dir) && kinds.some(k => existsSync(resolve(app.dir, k, 'Cargo.toml')));
  return [...(authored(['apple', 'ios', 'tvos']) ? ['ios', 'tvos'] : []), ...(authored(['apple', 'macos']) ? ['macos'] : [])];
}

/** Bind only interfaces in the compiled plan, including views reached through Contract libraries. */
export function appSwiftPackageGraph(app, bound = [], extensions, cache = { snapshots: new Map(), manifests: new Map() }) {
  if (extensions && !swiftPackageGraph(app, bound, cache).length) return [];
  const targets = appleTargets(app);
  if (!extensions) {
    if (!targets.length) return swiftPackageGraph(app, bound, cache);
    extensions = swiftLockExtensions(app);
  }
  return swiftPackageGraph(app, [...bound, ...targets.flatMap(os => appleImplementations(app.dir, os, extensions))], cache);
}

/** Build host binaries of this checkout under an explicit target directory and host target, returning their paths from
 * Cargo's JSON artifact messages so an ancestor `.cargo/config.toml`, `CARGO_BUILD_TARGET`, or `.exe` suffix cannot misplace them. */
export function buildCheckoutBins(packages, { target = resolve(process.env.CARGO_TARGET_DIR || resolve(exactRoot, 'target')), env = process.env, label = 'Host tool build', targetTriple = 'host-tuple', exec = spawnSync } = {}) {
  const buildEnv = { ...env, EXACT_ROOT: exactRoot };
  delete buildEnv.CARGO_BUILD_TARGET;
  const args = ['build', '-q', '--target-dir', target, '--target', targetTriple, ...packages.flatMap(p => ['-p', p]), '--bins', '--message-format=json'];
  const result = exec('cargo', args, { cwd: exactRoot, env: buildEnv, encoding: 'utf8', maxBuffer: 1 << 26 });
  if (result.status !== 0) throw new Error(`${label} failed:\n${result.stderr ?? result.error?.message ?? ''}\n${result.stdout ?? ''}`);
  const bins = new Map();
  for (const line of (result.stdout ?? '').split('\n')) {
    if (!line.startsWith('{')) continue;
    let message;
    try { message = JSON.parse(line); } catch { continue; }
    if (message.reason === 'compiler-artifact' && message.target?.kind?.includes('bin') && typeof message.executable === 'string') {
      bins.set(message.target.name, message.executable);
    }
  }
  return { bins, env: buildEnv };
}

function swiftLockExtensions(app) {
  if (!app.manifest?.app?.id) return {};
  const dependencies = new Set(directDependencies(app.dir).map(p => p.name));
  if (!moduleInterfaces(app.dir).some(i => dependencies.has(i.name))) return {};
  const dir = resolve(swiftRoot(app), 'plan');
  mkdirSync(dir, { recursive: true });
  const { bins, env } = buildCheckoutBins(['contract', 'exact-bake'], { label: 'Swift package discovery' });
  const run = (command, args) => {
    const result = spawnSync(command, args, { cwd: exactRoot, env, encoding: 'utf8', maxBuffer: 1 << 26 });
    if (result.status !== 0) throw new Error(`Swift package discovery failed:\n${result.stderr ?? result.error?.message ?? ''}\n${result.stdout ?? ''}`);
    return result.stdout;
  };
  const tool = name => bins.get(name) ?? (() => { throw new Error(`Swift package discovery failed: Cargo reported no ${name} executable`); })();
  const plan = resolve(dir, 'app.plan'), compat = resolve(dir, 'compat.json');
  run(tool('contract'), ['build', resolve(app.dir, 'app.contract'), '-o', plan]);
  writeFileSync(compat, '{"inputs":{}}');
  return JSON.parse(run(tool('exact-bake'), ['graph', plan, compat, 'aarch64-apple-darwin', app.dir])).extensions;
}
const lockAdvice = app => `${resolve(app.dir, 'Package.resolved')}: run bun exact.mjs lock in ${app.dir}, then review and commit Package.resolved`;
export function assertSwiftLock(app, graph) {
  const remote = graph.filter(p => p.url);
  if (!remote.length) return null;
  let lock;
  try { lock = JSON.parse(readFileSync(resolve(app.dir, 'Package.resolved'), 'utf8')); }
  catch { throw new Error(`Swift packages need a lock; ${lockAdvice(app)}`); }
  if (![2, 3].includes(lock.version) || !Array.isArray(lock.pins)) throw new Error(`Invalid Swift package lock; ${lockAdvice(app)}`);
  for (const p of remote) {
    const pin = lock.pins.find(pin => pin.identity === p.identity);
    if (!pin || pin.state?.version !== p.exactVersion || swiftURL(pin.location ?? '') !== swiftURL(p.url) || !/^[0-9a-f]{40}$/.test(pin.state?.revision ?? '')) {
      throw new Error(`${p.source} requests ${p.url} at ${p.exactVersion}, which differs from the lock; ${lockAdvice(app)}`);
    }
  }
  return readFileSync(resolve(app.dir, 'Package.resolved'));
}
const products = declarations => declarations.flatMap(p => p.products.map(name => `.product(name: ${JSON.stringify(name)}, package: ${sourceString(p.identity, 'swift')})`));
function swiftManifest(graph, name, declarations, compile = [], link = []) {
  const triple = compile[compile.indexOf('-target') + 1] ?? '';
  const os = /-apple-(macosx?|ios|tvos)([\d.]+)/.exec(triple);
  const floors = { macos: '14.0', ios: '17.0', tvos: '17.0' };
  if (os) floors[os[1].startsWith('macos') ? 'macos' : os[1]] = os[2].includes('.') ? os[2] : `${os[2]}.0`;
  return `// swift-tools-version:5.9
import PackageDescription
let package = Package(name: "ExactSwiftProducts", platforms: [.macOS("${floors.macos}"), .iOS("${floors.ios}"), .tvOS("${floors.tvos}")],
  products: [.library(name: ${JSON.stringify(name)}, type: .dynamic, targets: [${JSON.stringify(name)}])],
  dependencies: [${graph.map(p => p.path ? `.package(path: ${sourceString(p.path, 'swift')})` : `.package(url: ${JSON.stringify(p.url)}, exact: ${JSON.stringify(p.exactVersion)})`).join(', ')}],
  targets: [.target(name: ${JSON.stringify(name)}, dependencies: [${products(declarations).join(', ')}], path: "Sources",
    swiftSettings: [.unsafeFlags(${JSON.stringify(compile)})], linkerSettings: [.unsafeFlags(${JSON.stringify(link)})])])
`;
}
export const swiftRoot = app => resolve(app.target ?? resolve(app.dir, '.exact'), 'swift-packages', createHash('sha256').update(JSON.stringify([app.dir, app.id ?? app.manifest?.app?.id])).digest('hex').slice(0, 16));
function swiftRun(args, cwd) {
  const env = { ...process.env }; delete env.SDKROOT;
  const result = spawnSync('swift', args, { cwd, env, encoding: 'utf8', maxBuffer: 1 << 26 });
  if (result.status !== 0) throw new Error(`Swift package ${args[0]} failed:\n${result.stdout ?? ''}${result.stderr ?? result.error?.message ?? ''}`);
  return result.stdout;
}
export function lockSwiftPackages(app) {
  const cache = { snapshots: new Map(), manifests: new Map(), traitChecks: [] };
  const graph = appSwiftPackageGraph(app, [], undefined, cache);
  if (!graph.length) return null;
  const dir = resolve(swiftRoot(app), 'resolve');
  mkdirSync(resolve(dir, 'Sources'), { recursive: true });
  writeFileSync(resolve(dir, 'Sources/Resolve.swift'), 'public enum ExactResolve {}\n');
  writeFileSync(resolve(dir, 'Package.swift'), swiftManifest(graph, 'ExactResolve', graph));
  const lock = resolve(app.dir, 'Package.resolved'), generated = resolve(dir, 'Package.resolved');
  const remote = graph.some(p => p.url);
  if (remote && existsSync(lock)) copyFileSync(lock, generated);
  if (!remote) rmSync(generated, { force: true });
  verifySwiftCopies(cache.snapshots);
  swiftRun(['package', 'resolve'], dir);
  checkResolvedSwiftTraits(cache.traitChecks, dir);
  verifySwiftCopies(cache.snapshots);
  if (!remote) {
    if (existsSync(generated)) throw new Error(`SwiftPM resolved a remote dependency of a local-only graph in ${generated}`);
    if (!existsSync(lock)) return null;
    rmSync(lock);
    return `${lock}: removed (only local Swift packages)`;
  }
  const next = readFileSync(generated), was = existsSync(lock) && readFileSync(lock).equals(next);
  const temporary = `${lock}.${process.pid}.tmp`;
  writeFileSync(temporary, next); renameSync(temporary, lock);
  assertSwiftLock(app, graph);
  return `${lock}: ${was ? 'current; no changes' : 'resolved'}`;
}

export function swiftResourceOverlay(bin) {
  const roots = [], directory = resolve(bin, 'resource-accessors');
  for (const target of readdirSync(bin).filter(name => name.endsWith('.build'))) {
    for (const name of ['resource_bundle_accessor.swift', 'resource_bundle_accessor.m']) {
      const source = resolve(bin, target, 'DerivedSources', name);
      if (!existsSync(source)) continue;
      // SwiftPM's command-line layout puts bundles beside its products. Signed Mac apps use Contents/Resources.
      const contents = readFileSync(source, 'utf8')
        .replaceAll('Bundle.main.bundleURL', '(Bundle.main.resourceURL ?? Bundle.main.bundleURL)')
        .replaceAll('[NSBundle mainBundle] bundleURL', '[NSBundle mainBundle] resourceURL');
      const copy = resolve(directory, target, name);
      mkdirSync(resolve(directory, target), { recursive: true });
      if (!existsSync(copy) || readFileSync(copy, 'utf8') !== contents) writeFileSync(copy, contents);
      roots.push({ type: 'file', name: source, 'external-contents': copy });
    }
  }
  if (!roots.length) return [];
  const overlay = resolve(directory, 'overlay.json'), contents = JSON.stringify({ version: 0, roots });
  if (!existsSync(overlay) || readFileSync(overlay, 'utf8') !== contents) writeFileSync(overlay, contents);
  return ['-Xswiftc', '-vfsoverlay', '-Xswiftc', overlay, '-Xcc', '-ivfsoverlay', '-Xcc', overlay];
}

export function swiftPrivacyManifests(roots) {
  const paths = roots.flatMap(root => readdirSync(root, { recursive: true })
    .filter(file => basename(file) === 'PrivacyInfo.xcprivacy').map(file => resolve(root, file)));
  return [...new Set(paths)].sort().map(capturePrivacyManifest);
}

/** All consumers link one dynamic SwiftPM product, so an SDK's static state has one owner.
 * SwiftPM keeps its checksum verification and builds only the app's resolved versions. */
function buildSwiftDependencies({ app, graph, declarations, traitChecks, compile, sdkName, directory, wrapped }) {
  const name = 'ExactSwiftDependencies', link = [...moduleLibraryLinkArgs({ wrapped, module: name }),
    '-Xlinker', '-headerpad_max_install_names'];
  const output = resolve(directory, `lib${name}.dylib`);
  const locked = assertSwiftLock(app, graph);
  // Invocation-private module-cache paths do not identify the app's dependency build.
  const options = args => args.map(arg => isAbsolute(arg) ? '<path>' : arg);
  const key = createHash('sha256').update(JSON.stringify([graph, declarations, name, options(compile), options(link), sdkName])).digest('hex').slice(0, 20);
  const dir = resolve(swiftRoot(app), key), sourceDir = resolve(dir, 'Sources');
  mkdirSync(sourceDir, { recursive: true });
  const source = resolve(sourceDir, 'Dependencies.swift'), content = 'public enum ExactSwiftDependencies {}\n';
  if (!existsSync(source) || readFileSync(source, 'utf8') !== content) writeFileSync(source, content);
  writeFileSync(resolve(dir, 'Package.swift'), swiftManifest(graph, name, declarations, compile, link));
  const lock = resolve(dir, 'Package.resolved');
  if (locked) writeFileSync(lock, locked);
  const at = compile.indexOf('-target'), sdkAt = compile.indexOf('-sdk');
  // The shared product supplies every consumer with the same SDK artifacts and Clang module maps.
  const scratch = resolve(swiftRoot(app), 'build', key);
  const args = ['build', '--build-system', 'native', '--scratch-path', scratch, '--disable-build-manifest-caching', '--disable-automatic-resolution', '--resolver-fingerprint-checking', 'strict', '-c', 'release',
    ...(at >= 0 ? ['--triple', compile[at + 1]] : []), ...(sdkAt >= 0 ? ['--sdk', compile[sdkAt + 1]] : []), '--product', name];
  const bin = swiftRun([...args, '--show-bin-path'], dir).trim(), installAt = link.indexOf('-install_name');
  try {
    checkResolvedSwiftTraits(traitChecks, dir, scratch);
    swiftRun([...args, '--print-manifest-job-graph'], dir);
    const plan = JSON.parse(readFileSync(resolve(bin, 'description.json'), 'utf8'));
    const inputs = new Set(Object.values(plan.swiftCommands).find(c => c.moduleName === name)?.inputs?.map(input => input.name));
    const binary = path => path.endsWith('.framework') ? resolve(path, basename(path, '.framework')) : path.endsWith('.a') ? path : null;
    const staticLibraries = Object.values(plan.copyCommands ?? {}).flatMap(copy => copy.outputs.flatMap(({ name }) => {
      const output = binary(name);
      if (!output || !inputs.has(name)) return [];
      // The plan is available before SwiftPM has copied the archive.
      const original = copy.inputs?.find(input => input.kind !== 'virtual' && basename(input.name) === basename(name));
      const source = original && binary(original.name);
      return source && machOType(source) !== 6 ? [output] : [];
    }));
    // Force-load every member so consumers can link symbols the shared product leaves unreferenced.
    // Pass -force_load to clang before SwiftPM's inputs and use the same archive path
    // so ld64.lld loads each member once, including when -ObjC is present.
    if (staticLibraries.length) writeFileSync(resolve(dir, 'Package.swift'), swiftManifest(graph, name, declarations, compile,
      [...link, ...[...new Set(staticLibraries)].flatMap(path => ['-Xclang-linker', '-force_load', '-Xclang-linker', path])]));
    swiftRun([...args, ...swiftResourceOverlay(bin)], dir);
  }
  catch (error) { if (!locked) throw error; throw new Error(`${error.message}\n${lockAdvice(app)}`); }
  if (locked ? !existsSync(lock) || !readFileSync(lock).equals(locked) : existsSync(lock)) throw new Error(`SwiftPM changed the build's lock; ${lockAdvice(app)}`);
  if (installAt >= 0) swiftRunTool(['install_name_tool', '-id', link[installAt + 2], resolve(bin, `lib${name}.dylib`)]);
  copyFileSync(resolve(bin, `lib${name}.dylib`), output);
  const imports = ['-I', bin, '-I', resolve(bin, 'Modules'), '-F', bin];
  // The native build plan carries the Clang module maps and headers that consumers of this Swift module need.
  const description = JSON.parse(readFileSync(resolve(bin, 'description.json'), 'utf8'));
  const command = Object.values(description.swiftCommands).find(c => c.moduleName === name);
  if (!command) throw new Error(`SwiftPM supplied no compiler context for ${name}`);
  for (let i = 0; i < command.otherArguments.length; i++) {
    const arg = command.otherArguments[i];
    if (['-I', '-F', '-Fsystem', '-Xcc'].includes(arg)) imports.push(arg, command.otherArguments[++i]);
  }
  const libraries = [{ built: output, load: `lib${name}.dylib`, framework: name, placed: resolve(directory, `${name}.framework`), swiftPackage: true }], frameworks = [], resources = [];
  const artifactDir = resolve(dirname(output), `${basename(output)}-dependencies`);
  mkdirSync(artifactDir, { recursive: true });
  for (const entry of readdirSync(bin)) {
    const from = resolve(bin, entry);
    if (entry.endsWith('.dylib') && entry !== `lib${name}.dylib`) {
      const framework = entry.replace(/^lib/, '').replace(/\.dylib$/, '');
      const built = resolve(artifactDir, entry); copyFileSync(from, built);
      libraries.push({ built, load: entry, framework, placed: resolve(artifactDir, `${framework}.framework`), swiftPackage: true });
    } else if (entry.endsWith('.framework') && machOType(resolve(from, basename(entry, '.framework'))) === 6) {
      frameworks.push({ placed: from, link: basename(entry, '.framework'), swiftPackage: true });
    } else if (/\.(bundle|resources)$/.test(entry)) resources.push(from);
  }
  if (existsSync(resolve(bin, 'PackageFrameworks'))) {
    imports.push('-F', resolve(bin, 'PackageFrameworks'));
    for (const entry of readdirSync(resolve(bin, 'PackageFrameworks'))) {
      const placed = resolve(bin, 'PackageFrameworks', entry), name = basename(entry, '.framework');
      if (entry.endsWith('.framework') && machOType(resolve(placed, name)) === 6) frameworks.push({ placed, link: name, swiftPackage: true });
    }
  }
  const privacyRoots = [bin];
  for (let i = 0; i < imports.length; i++) {
    if (['-F', '-Fsystem'].includes(imports[i]) && existsSync(imports[i + 1])) privacyRoots.push(imports[++i]);
  }
  const privacyManifests = swiftPrivacyManifests([...new Set(privacyRoots)]);
  for (const library of libraries) library.privacyManifests = privacyManifests;
  const paths = swiftRunTool(['otool', '-l', output]);
  for (const path of ['@loader_path/../Frameworks', '@loader_path/Frameworks']) {
    if (!paths.includes(`path ${path} (offset`)) swiftRunTool(['install_name_tool', '-add_rpath', path, output]);
  }
  if (wrapped) {
    for (const lib of libraries) swiftRunTool(['install_name_tool', '-id', `@rpath/${lib.framework}.framework/${lib.framework}`, lib.built]);
    for (const file of libraries.map(lib => lib.built)) for (const lib of libraries) {
      swiftRunTool(['install_name_tool', '-change', `@rpath/${lib.load}`, `@rpath/${lib.framework}.framework/${lib.framework}`, file]);
    }
  }
  const hash = createHash('sha256').update(locked ?? '');
  for (const lib of libraries) hash.update(lib.load).update(readFileSync(lib.built));
  for (const fw of frameworks) hash.update(fw.link).update(readFileSync(resolve(fw.placed, fw.link)));
  const digest = hash.digest('hex');
  const consumerLink = [...libraries.flatMap(lib => ['-L', dirname(lib.built), `-l${lib.load.slice(3, -6)}`]),
    ...frameworks.flatMap(fw => ['-F', dirname(fw.placed), '-framework', fw.link])];
  if (frameworks.length && sdkName === 'macosx') consumerLink.push('-Xlinker', '-rpath', '-Xlinker', '@loader_path/../Frameworks');
  return { bin, imports, link: consumerLink, libraries, frameworks, resources, digest };
}
function swiftRunTool(args) {
  const result = spawnSync('xcrun', args, { encoding: 'utf8' });
  if (result.status !== 0) throw new Error(`Swift package link failed: ${result.stderr ?? result.error?.message}`);
  return result.stdout;
}
