// Cargo's exact unit dep-info, including the nightly's copied products.
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { EXE } from './paths.mjs';
import { basename, dirname, isAbsolute, parse, relative, resolve, sep } from 'node:path';
import { existsSync, lstatSync, mkdirSync, statSync, readFileSync, readdirSync, readlinkSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { createHash, randomUUID } from 'node:crypto';
import { beside } from '../host/web/beside.mjs';
const under = (root, file) => {
  const child = relative(root, file);
  return child === '' || (!isAbsolute(child) && child !== '..' && !child.startsWith('..' + sep));
};

/** The nearest package's top-level tests; app directories keep their own input rules. */
export function packageTests(dir) {
  while (!existsSync(resolve(dir, 'app.json')) && !existsSync(resolve(dir, 'package.json')) && dirname(dir) !== dir) dir = dirname(dir);
  return !existsSync(resolve(dir, 'app.json')) && existsSync(resolve(dir, 'package.json')) ? resolve(dir, 'test') : null;
}

/** The package an explicit watch reads: the watched directory when it is one, else the installed
 * package (`node_modules/<name>` or `node_modules/@scope/<name>`) that holds it. */
function watchedPackage(path) {
  path = resolve(path);
  if (existsSync(resolve(path, 'package.json')) || existsSync(resolve(path, 'Cargo.toml'))) return path;
  const parts = path.split(sep), at = parts.lastIndexOf('node_modules');
  if (at < 0) return null;
  const root = parts.slice(0, at + (parts[at + 1]?.startsWith('@') ? 3 : 2)).join(sep);
  return existsSync(resolve(root, 'package.json')) ? root : null;
}

/** Resolve output aliases once for a collection of compiler inputs. */
export const outputRoots = (outputs = []) => [...new Set(outputs.filter(Boolean).map(path => outputPath(resolve(path))))];

/** Explicit package watches keep installed sources; incidental tool trees and actual outputs stay excluded. */
export function watchOutput(outputs = [], inputs = [], roots = outputRoots(outputs)) {
  const packages = [...new Set(inputs.map(watchedPackage).filter(Boolean))]
    .map(path => ({path, real:outputPath(path)})).sort((a, b) => b.path.length - a.path.length);
  const toolDirectory = name => /^(target|node_modules|\.git|\.exact|\.gradle|\.build)$/.test(name);
  const appOutput = (path, directory) => {
    const name = basename(path);
    return ((directory && /^(dist|web-dist|dist-windows|artifacts)$/.test(name))
      || beside(name) || beside(name, 'web-dist') || name === 'app.contract.d.ts')
      && (existsSync(resolve(dirname(path), 'app.json')) || existsSync(resolve(dirname(path), 'app.contract')));
  };
  return (path, directory) => {
    const name = basename(path);
    if ((directory && toolDirectory(name)) || name === '.git' || name.startsWith('.exact-js-bake-')
      || appOutput(path, directory)) return true;
    let real; try { real = outputPath(path); } catch { real = resolve(path); }
    const source = packages.find(root => under(root.path, resolve(path)) && under(root.real, real))?.real;
    // Installed packages keep their node_modules ancestors; tool directories
    // inside the package and aliases into other tool outputs remain excluded.
    for (let at = real, isDir = directory; dirname(at) !== at && !under(at, resolve(path)); at = dirname(at), isDir = true) {
      const installed = basename(at) === 'node_modules' && source && under(at, source);
      if ((isDir && toolDirectory(basename(at)) && !installed) || appOutput(at, isDir)) return true;
    }
    return (directory && toolDirectory(basename(real))) || appOutput(real, directory) || roots.some(root => under(root, real));
  };
}

/** A directory watch omits outputs and package tests; a separately named file remains an input. */
export function directoryInputNames(dir, skip = watchOutput()) {
  const tests = packageTests(dir);
  return readdirSync(dir).sort().filter(name => {
    const path = resolve(dir, name);
    let directory = false; try { directory = statSync(path).isDirectory(); } catch { /* dangling link */ }
    return !(directory && path === tests) && !skip(path, directory);
  });
}

const inputIdentity = info => info && [info.dev, info.ino, info.mode, info.size, info.mtimeMs, info.ctimeMs];

// A reader can distinguish executable inputs. Readability is tested by opening the file.
const buildMode = mode => mode & 0o170111;
const sha256 = path => createHash('sha256').update(readFileSync(path)).digest('hex');
function fileSnapshot(path, info, capture) {
  const snapshot = {identity:inputIdentity(info)};
  if (capture && info.isFile()) {
    try { snapshot.sha256 = sha256(path); }
    catch (error) { snapshot.readError = error.code; }
  }
  return snapshot;
}

/** Identity lets an unchanged file reuse its recorded hash. A replacement must match its mode, size and bytes. */
export function sameWatchedFile(path, previous, identity = inputIdentity(statSync(path, {throwIfNoEntry:false}))) {
  if (!previous?.identity || !identity || previous.unconfirmed) return false;
  if (previous.identity.every((value, i) => value === identity[i])) return true;
  if (buildMode(previous.identity[2]) !== buildMode(identity[2]) || previous.identity[3] !== identity[3] || !previous.sha256) return false;
  try { return sha256(path) === previous.sha256; } catch { return false; }
}

export function sameWatchedDirectory(previous, now, skip) {
  if (previous.error !== now.error || previous.link !== now.link || previous.via !== now.via) return false;
  if (!now.entries) return JSON.stringify(previous.identity) === JSON.stringify(now.identity);
  const included = ({name, directory}) => !skip(resolve(now.path, name), directory);
  const before = previous.entries?.filter(included), after = now.entries.filter(included);
  return before?.length === after.length && after.every((entry, i) => {
    const was = before[i];
    return entry.name === was.name && entry.directory === was.directory && entry.link === was.link && entry.via === was.via
      && entry.error === was.error && (!entry.identity || sameWatchedFile(resolve(now.path, entry.name), was, entry.identity));
  });
}

/** The links on an input path, including links in another link's target. Resolve `..` after following a link. */
export function watchLinkTrace(path) {
  let at = parse(path).root, parts = path.slice(at.length).split(sep), hops = [];
  for (let i = 0; i < parts.length; i++) {
    const name = parts[i];
    if (!name || name === '.') continue;
    if (name === '..') { at = dirname(at); continue; }
    at = resolve(at, name);
    let info; try { info = lstatSync(at); } catch { break; }
    if (!info.isSymbolicLink()) continue;
    const target = readlinkSync(at);
    hops.push([at, target]);
    if (hops.length === 40) break;
    const root = parse(target).root;
    at = root || dirname(at);
    parts = target.slice(root.length).split(sep).concat(parts.slice(i + 1));
    i = -1;
  }
  return hops.length ? JSON.stringify(hops) : undefined;
}

/** File identity detects replacement at an old mtime; directory identity would include ignored output edits. */
export function directoryInputSnapshot(path, skip = () => false, capture = true) {
  const via = watchLinkTrace(path);
  let link;
  try { if (lstatSync(path).isSymbolicLink()) link = readlinkSync(path); } catch { /* unavailable */ }
  try {
    const entries = directoryInputNames(path, skip).map(name => {
      const child = resolve(path, name);
      let target;
      try { if (lstatSync(child).isSymbolicLink()) target = readlinkSync(child); } catch { /* unavailable */ }
      const linked = target === undefined ? {} : {link:target, via:watchLinkTrace(child)};
      try {
        const info = statSync(child), directory = info.isDirectory();
        return {name, ...linked, directory, ...(!directory ? fileSnapshot(child, info, capture) : {})};
      } catch (error) { return {name, ...linked, directory:false, error:error.code}; }
    });
    return {path, ...(via ? {via} : {}), ...(link === undefined ? {} : {link}), entries};
  } catch (error) {
    if (!['EACCES', 'EPERM', 'ENOENT', 'ENOTDIR', 'ELOOP'].includes(error.code)) throw error;
    let file = {identity:null}; try { file = fileSnapshot(path, statSync(path), capture); } catch { /* unavailable */ }
    return {path, ...(via ? {via} : {}), ...(link === undefined ? {} : {link}), entries:null, error:error.code, ...file};
  }
}

/** The receipt and drive walk the same filtered entries and record links before stopping cycles. */
export function* watchedTree(paths, {outputs = [], skip = () => false, roots = outputRoots(outputs), capture = false} = {}) {
  const ancestors = new Set();
  function* visit(path, excluded, top = false) {
    let info, link;
    try {
      info = lstatSync(path);
      if (info.isSymbolicLink()) { link = readlinkSync(path); info = statSync(path); }
    } catch (error) { yield {path, link, error}; return; }
    if ((!top || info.isDirectory()) && excluded(path, info.isDirectory())) return;
    if (!info.isDirectory()) { yield {path, info, link}; return; }
    let real; try { real = realpathSync(path); } catch { real = path; }
    if (ancestors.has(real)) { yield {path, info, link, cycle:true}; return; }
    const snapshot = directoryInputSnapshot(path, excluded, capture);
    yield {path, info, link, snapshot};
    ancestors.add(real);
    try { for (const entry of snapshot.entries ?? []) yield* visit(resolve(path, entry.name), excluded); }
    finally { ancestors.delete(real); }
  }
  for (const path of paths) {
    const output = watchOutput(outputs, [path], roots);
    yield* visit(resolve(path), (path, directory) => output(path, directory) || skip(path, directory), true);
  }
}

/** Inventories keep membership and link targets even when timestamps precede the build. */
export function packageDirectories(paths, outputs = [], since = Infinity) {
  const directories = new Map();
  for (const {snapshot} of watchedTree(paths, {outputs, capture:true})) if (snapshot) directories.set(snapshot.path, snapshot);
  // A watched file's `ENOTDIR` snapshot: a directory put in its place at an old mtime still differs.
  for (const path of paths.map(path => resolve(path)).filter(path => !directories.has(path))) {
    const snapshot = directoryInputSnapshot(path);
    if (snapshot.error === 'ENOTDIR' || snapshot.error && snapshot.link !== undefined) directories.set(path, snapshot);
  }
  // Cargo first discloses some watches after compiling. Bytes first observed during that build cannot vouch for its output.
  if (since !== Infinity) for (const row of directories.values()) {
    for (const file of row.entries ?? [row]) if (file.identity?.[5] >= since) file.unconfirmed = true;
  }
  return [...directories.values()];
}

/** A dangling watched link can change its target while both targets remain absent. */
export function missingInputChanges(missing, directories) {
  const recorded = new Map(directories.map(row => [row.path, row]));
  return missing.filter(path => {
    if (existsSync(path)) return true;
    const previous = recorded.get(path);
    if (previous?.link !== undefined) return previous.via !== watchLinkTrace(path);
    return !!lstatSync(path, {throwIfNoEntry:false})?.isSymbolicLink();
  });
}

/** Capture compiler inputs by bytes, directory membership and the targets written in links. */
export function buildInputCollector({outputs, nameOf, hashes, replaced}) {
  const inputs = new Map(), absent = new Map(), directories = new Map(), links = new Map();
  let roots;
  const add = (path, optional = false, declarer = null) => {
    for (const node of watchedTree([path], {outputs, roots: roots ??= outputRoots(outputs)})) {
      const {path:input, info, link, snapshot, error} = node;
      if (replaced.has(input)) continue;
      const name = nameOf(input, declarer);
      if (link !== undefined) links.set(name, {name, path:input, target:link});
      if (error) {
        if (error.code === 'ELOOP' && link !== undefined) continue;
        if (['ENOENT', 'ENOTDIR'].includes(error.code) && (optional || link !== undefined)) { absent.set(name, input); continue; }
        throw new Error(`stale compiler dependency names missing or unreadable input ${input}; rebuild that Cargo unit`, {cause:error});
      }
      if (snapshot) {
        if (!snapshot.entries) throw new Error(`unreadable compiler input ${input}`);
        directories.set(name, {name, path:input, names:snapshot.entries.map(entry => entry.name)});
      } else if (info.isFile() && inputs.get(name)?.path !== input) inputs.set(name, {name, path:input, sha256:hashes.of(input, info)});
      else if (!node.cycle && !info.isFile()) throw new Error(`unsupported compiler input ${input}`);
    }
  };
  return {inputs, absent, directories, links, add};
}

/** The inputs of the SwiftPM targets `product` consumes (`swift package
 * describe`'s targets), added through a `buildInputCollector`. Each target's
 * whole directory is added: SwiftPM compiles every source file under it, so
 * a file added there is a new binary although no recorded file changed. */
export function swiftTargetInputs(description, packageRoot, product, add) {
  const pending = [product], seen = new Set();
  while (pending.length) {
    const name = pending.pop();
    if (seen.has(name)) continue;
    seen.add(name);
    const unit = description.targets.find(target => target.name === name);
    if (!unit) throw new Error(`Swift package has no ${name}`);
    add(resolve(packageRoot, unit.path));
    for (const resource of unit.resources ?? []) add(resolve(packageRoot, resource.path));
    pending.push(...(unit.target_dependencies ?? []));
  }
}

/** Source-owned binary inputs, relocated by root instead of the builder's
 * absolute paths. Generated products and registry caches stay with the bake. */
export function binarySourceInputs({files, directories, absent, links, inventories = [], metadata}, roots, outputs) {
  const skip = watchOutput(outputs);
  const located = path => {
    if (skip(path)) return null;
    const root = roots.find(root => under(root.contains ?? root.path, path));
    return root ? { root: root.name, path: relative(root.path, path).split(sep).join('/') } : null;
  };
  const order = (a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b));
  const capture = (rows, pathOf, rest) => rows.flatMap(row => {
    const at = located(pathOf(row));
    return at ? [{ ...at, ...rest(row) }] : [];
  }).sort((a, b) => order(a.root, b.root) || order(a.path, b.path) || order(a.kind ?? '', b.kind ?? ''));
  // The receipt holds this as JSON: an undefined field is absent there too.
  return { version: 1, metadata: JSON.parse(JSON.stringify(metadata)),
    files: capture(files, file => file.path, file => ({ sha256: file.sha256 })),
    directories: capture([...directories.values()], dir => dir.path, dir => ({ names: dir.names })),
    absent: capture([...absent.values()], path => path, () => ({})),
    links: capture([...links.values()], link => link.path, link => ({ sha256: createHash('sha256').update(link.target).digest('hex') })),
    inventories: capture(inventories, inventory => inventory.path, inventory => ({ kind: inventory.kind, identity: inventory.identity })),
  };
}

function outputPath(path) {
  try { return realpathSync(path); }
  catch (error) {
    if (!['ENOENT', 'ENOTDIR'].includes(error.code) || dirname(path) === path) throw error;
    let link; try { link = readlinkSync(path); } catch { /* not a link */ }
    return link === undefined ? resolve(outputPath(dirname(path)), basename(path)) : outputPath(resolve(dirname(path), link));
  }
}

// Cargo follows directory links. Track their contents without reading outputs
// through an alias or opening special files the baker may never use.
// With no pre-bake snapshot, `since` rejects inputs whose change time cannot precede the bake.
export function watchedDigest(paths, outputs, options) {
  return digestWatches(paths, outputRoots(outputs), options);
}

// Reuse the resolved output roots within this scan. A later validation
// (including the scans on both sides of Cargo) resolves them again.
function digestWatches(paths, roots, { inventory = false, since = Infinity, snapshots } = {}) {
  const hash = createHash('sha256');
  const ancestors = new Set();
  let stable = true;
  const changed = info => { if (info.ctimeMs >= since) stable = false; };
  const row = (...values) => hash.update(JSON.stringify(values) + '\n');
  const visit = (path, top = false, atRoot = false, output = watchOutput([], [path], roots), entry = {}) => {
    let info, link;
    try {
      info = lstatSync(path);
      if (top || info.isSymbolicLink()) {
        const via = watchLinkTrace(path);
        if (via) { entry.via = via; row(path, 'links', via); }
      }
      if (info.isSymbolicLink()) {
        link = info;
        entry.link = readlinkSync(path);
        row(path, 'link', entry.link);
        info = statSync(path);
      }
      if (inventory && atRoot && basename(path).startsWith('.') && info.isDirectory()) return;
      const real = realpathSync(path);
      if (roots.some(root => under(root, real))) { if (!inventory) row(path, 'output'); return; }
      entry.directory = info.isDirectory();
      changed(info);
      if (link) changed(link);
      if (info.isDirectory()) {
        if (ancestors.has(real)) { row(path, 'cycle'); return; }
        const names = inventory ? readdirSync(path).sort() : directoryInputNames(path, output);
        if (!inventory) row(path, 'directory', names);
        const via = snapshots ? watchLinkTrace(path) : undefined;
        const snapshot = {path, ...(via ? {via} : {}), ...(link ? {link:entry.link} : {}), entries:[]};
        snapshots?.set(path, snapshot);
        ancestors.add(real);
        try {
          for (const name of names) {
            // Native producer sources (js/bake/src/lib.rs `sources`) and Cargo's Rust targets.
            if (inventory && (['.git', 'node_modules', 'target', 'dist'].includes(name)
              || name.startsWith('.exact-js-bake-') || name.endsWith('.test.contract')
              || (top && (name === 'dist-windows' || beside(name) || name === 'app.contract.d.ts')))) continue;
            const child = {name};
            visit(resolve(path, name), false, top, output, child);
            if (snapshots) snapshot.entries.push(child);
          }
        }
        finally { ancestors.delete(real); }
      } else if (inventory) {
        if (/\.(rs|ts|[cm]?js|json|contract|ttf|otf)$/.test(path)) row(path, 'source');
      } else if (info.isFile()) {
        const digest = sha256(path);
        row(path, 'file', buildMode(info.mode), digest);
        if (snapshots) Object.assign(entry, {identity:inputIdentity(info), sha256:digest});
      } else row(path, info.isSocket() ? 'socket' : info.isFIFO() ? 'fifo'
        : info.isBlockDevice() ? 'block-device' : info.isCharacterDevice() ? 'character-device' : 'other');
      if (snapshots && !info.isDirectory()) {
        entry.identity ??= inputIdentity(info);
        if (top) {
          const {directory, ...file} = entry;
          snapshots.set(path, {path, entries:null, error:'ENOTDIR', ...file});
        }
      }
      if (since !== Infinity) {
        changed(lstatSync(path));
        if (link) changed(statSync(path));
      }
    } catch (error) {
      if (snapshots) {
        if (info?.isDirectory()) {
          snapshots.set(path, {path, via:watchLinkTrace(path), ...(link ? {link:entry.link} : {}), entries:null, error:error.code, identity:inputIdentity(info)});
        } else if (info?.isFile()) {
          Object.assign(entry, {identity:inputIdentity(info), readError:error.code});
          if (top) snapshots.set(path, {path, via:entry.via, ...(link ? {link:entry.link} : {}), entries:null, error:'ENOTDIR', identity:entry.identity, readError:error.code});
        } else {
          Object.assign(entry, {directory:false, error:error.code});
          if (top && entry.link !== undefined) snapshots.set(path, {path, link:entry.link, via:entry.via, entries:null, error:error.code, identity:null});
        }
      }
      if (info) changed(info);
      if (link) changed(link);
      if (error.code === 'ELOOP') row(path, 'cycle');
      else if (error.code === 'ENOENT' || error.code === 'ENOTDIR') {
        row(path, 'missing');
        // A missing watch has no change time; its nearest existing parent records entry removal.
        if (since !== Infinity) {
          let parent = path;
          do { parent = dirname(parent); } while (!existsSync(parent) && dirname(parent) !== parent);
          changed(statSync(parent));
        }
      }
      // Directory watches include unused files. The baker decides which must be readable.
      else if (error.code === 'EACCES' || error.code === 'EPERM')
        row(path, 'unreadable', info?.mode, info?.size, info?.mtimeMs, info?.ctimeMs);
      else throw error;
    }
  };
  for (const path of paths) visit(path, true);
  return stable ? hash.digest('hex') : null;
}

function sourceInventory(app, outputs) {
  const inventory = {
    paths: [app.dir, ...Object.values(app.manifest.typescript?.sources ?? {}).map(path => resolve(app.dir, path))],
    outputs: [...outputs, ...['macos', 'ios'].flatMap(platform => (app.manifest.host?.[platform]?.resources ?? []).map(({from}) => resolve(app.dir, from)))],
  };
  inventory.sha256 = watchedDigest(inventory.paths, inventory.outputs, {inventory:true});
  return inventory;
}

/** Sources checked for a packaged drive, outside the binary fingerprint.
 * Guarded watches share Cargo's bake revision; the inventory detects new
 * imports and Cargo targets. Include optional asset roots even when Cargo
 * omits their missing-file watches. */
export function bakeSourceInputs(app, paths, outputs) {
  outputs = [...new Set(outputs.filter(Boolean).map(path => resolve(path)))];
  const inventory = sourceInventory(app, outputs), roots = outputRoots(outputs);
  return {inputs:[...new Set(paths)].sort().map(path => ({path, sha256:digestWatches([path], roots)})), outputs, inventory};
}

export function pendingSourceInputs(record) {
  const roots = outputRoots(record.outputs);
  const changed = record.inputs.filter(({path, sha256}) => digestWatches([path], roots) !== sha256).map(({path}) => path);
  const inventory = record.inventory;
  if (watchedDigest(inventory.paths, inventory.outputs, {inventory:true}) !== inventory.sha256) changed.push('app source inventory');
  return changed;
}

/** A development receipt names four thousand inputs by SHA-256, on every build,
 * and nearly all of them are the files they were at the last one: reading them
 * again was 0.3 s of a 2.5 s build with nothing changed. Each hash is kept in
 * the target directory with its size, modification and change times, and file
 * identity. Restoring a modification time must not reuse an old digest.
 * A production receipt reads every byte. */
export function inputHashes(app, env) {
  const kept = resolve(app.target, 'bake-input-hashes.json'), production = env.EXACT_UPDATE_TRUST === 'production';
  let known = {}, grew = false;
  if (!production) try { known = JSON.parse(readFileSync(kept, 'utf8')); } catch { /* none yet */ }
  const used = {};
  return {
    of(path, info) {
      const was = known[path];
      const now = was && was[0] === info.mtimeMs && was[1] === info.size && was[3] === info.ctimeMs && was[4] === info.ino && was[5] === info.dev
        ? was : [info.mtimeMs, info.size, createHash('sha256').update(readFileSync(path)).digest('hex'), info.ctimeMs, info.ino, info.dev];
      if (now !== was) grew = true;
      used[path] = now;
      return now[2];
    },
    save() {
      if (production || !grew) return;
      // Every app of a checkout shares the file; one that has grown past any of them starts again from this build's.
      const next = Object.keys(known).length > 40_000 ? used : { ...known, ...used };
      writeFileSync(`${kept}.${process.pid}.tmp`, JSON.stringify(next)); renameSync(`${kept}.${process.pid}.tmp`, kept);
    },
  };
}

/** Products consumed by a later build step, captured before that step reads them. Their directories'
 * inventories omit `outputs` and tool trees, as the freshness walk over them does. */
export function inputProducts(paths, root, outputs = []) {
  const products = [...new Set(paths)].filter(existsSync).map(path => {
    const bytes = readFileSync(path);
    return {path, bytes:bytes.length, sha256:createHash('sha256').update(bytes).digest('hex'), input:true};
  });
  const directories = new Map(), output = watchOutput(outputs, [root]);
  for (const {path} of products) for (let dir = dirname(path); dir !== root && under(root, dir); dir = dirname(dir)) {
    if (!directories.has(dir)) directories.set(dir, directoryInputSnapshot(dir, output));
  }
  return {products, watchedDirectories:[...directories.values()]};
}

/** A bake's file watches, including optional inputs tracked by the builder rather than Cargo's recursive scan. */
export function cargoInputPaths(stdout, base) {
  return [...new Set(stdout.split('\n').flatMap(line => {
    const path = /^cargo::?(?:rerun-if-changed|metadata=exact-optional-input)=(.*)$/.exec(line)?.[1];
    return path === undefined ? [] : [resolve(base, path)];
  }))].sort();
}

/** Cargo library filenames use the target name even when the package has another name. */
export const cargoLibraryTarget = pkg => pkg.targets.find(target =>
  target.kind.some(kind => ['cdylib', 'staticlib', 'rlib', 'lib'].includes(kind)));

/** Supply Cargo with a content revision for the selected bake, then retain
 * its actual watches after success. File watches still serve direct Cargo. */
export function cargoBakeInputs(pkg, target, profile, env, app = null) {
  if (!pkg.targets.some(t => t.kind.includes('custom-build'))) return () => {};
  env.EXACT_BAKE_PACKAGE_DIR = realpathSync(dirname(pkg.manifest_path));
  if (env.EXACT_BAKED) return () => {};
  const key = createHash('sha256').update(JSON.stringify([pkg.manifest_path, target, profile])).digest('hex');
  const file = resolve(env.CARGO_TARGET_DIR, 'bake-inputs', key + '.json');
  let previous;
  try { previous = JSON.parse(readFileSync(file, 'utf8')); }
  catch (error) { if (error.code !== 'ENOENT' && !(error instanceof SyntaxError)) throw error; }
  if (previous?.version !== 2) previous = null;
  const outputs = [env.CARGO_TARGET_DIR, env.CARGO_BUILD_BUILD_DIR, env.EXACT_BAKE_OUTPUT, env.OUT_DIR].filter(Boolean).map(path => resolve(path));
  const digest = previous ? watchedDigest(previous.paths, [...outputs, ...previous.outputs]) : null;
  const inventory = app ? sourceInventory(app, [...outputs, ...(previous?.outputs ?? [])]).sha256 : null;
  // Keep the revision Cargo consumed when the bake discovers new watches.
  // A new revision must not be a content digest: inputs can change during Cargo,
  // then be restored to the pre-build bytes after Cargo consumed that revision.
  const revision = digest !== null && digest === previous.digest && inventory === previous.inventory ? previous.revision : randomUUID();
  env.EXACT_BAKE_INPUTS = revision;
  return messages => {
    const script = messages.find(m => m.reason === 'build-script-executed' && m.package_id === pkg.id);
    if (!script) return;
    const stdout = [resolve(script.out_dir, '../output'), resolve(script.out_dir, '../run/stdout')].find(existsSync);
    const paths = cargoInputPaths(readFileSync(stdout, 'utf8'), dirname(pkg.manifest_path));
    const outDirs = [...new Set(messages.filter(m => m.reason === 'build-script-executed').map(m => m.out_dir))].sort();
    const record = {version:2, paths, outputs:outDirs, digest:watchedDigest(paths, [...outputs, ...outDirs]),
      inventory:app ? sourceInventory(app, [...outputs, ...outDirs]).sha256 : null, revision};
    mkdirSync(dirname(file), {recursive:true});
    writeFileSync(`${file}.${process.pid}.tmp`, JSON.stringify(record));
    renameSync(`${file}.${process.pid}.tmp`, file);
  };
}

export function compilerPaths(text, workspace) {
  const first = text.replace(/\\\r?\n/g, '').split('\n')[0];
  const at = first.indexOf(': ');
  if (at < 0) throw new Error('rustc dep-info has no dependency rule');
  const paths = []; let word = '', escape = false;
  const dependencies = first.slice(at + 2);
  // Nearly every rule has no escape in it, and a receipt reads three hundred of them, each twice.
  if (!dependencies.includes('\\')) return dependencies.split(/\s+/).filter(Boolean).map(path => resolve(workspace, path));
  for (let index = 0; index < dependencies.length; index++) {
    const ch = dependencies[index];
    if (escape) { word += ch; escape = false; }
    // rustc escapes spaces in dep-info but leaves Windows path separators raw.
    else if (ch === '\\' && (process.platform !== 'win32' || /[\s#]/.test(dependencies[index + 1] ?? ''))) escape = true;
    else if (/\s/.test(ch)) { if (word) { paths.push(resolve(workspace, word)); word = ''; } }
    else word += ch;
  }
  if (escape) throw new Error('rustc dep-info has a truncated escape');
  if (word) paths.push(resolve(workspace, word));
  return paths;
}
// One file under two spellings (macOS's /tmp and /private/tmp, a linked
// checkout) is one file: a path that differs as written is compared as the
// file system resolves it (LLP 1143 D6), and only then, since a receipt reads
// hundreds of rules.
// rustc records relative inputs against Cargo's workspace root, even when
// EXACT_APP_DIR makes the invoking directory a nested app in that workspace.
export function unitDepInfo(message, workspace, metadata) {
  const realPaths = new Map();
  // A path the file system will not resolve (unreadable, a link loop) is compared as written.
  const real = path => { let r = realPaths.get(path); if (r === undefined) { try { r = outputPath(path); } catch { r = path; } realPaths.set(path, r); } return r; };
  const holds = (paths, want) => paths.includes(want) || paths.some(path => real(path) === real(want));
  // Cargo reports copied roots in target_directory and units in build_directory.
  // When the directories nest, the more specific root identifies the file.
  const targetDir = metadata && real(metadata.target_directory), buildDir = metadata && real(metadata.build_directory);
  const intermediate = file => metadata && under(targetDir, real(file))
      && (!under(buildDir, real(file)) || targetDir.length > buildDir.length)
    ? resolve(metadata.build_directory, relative(targetDir, real(file))) : file;
  const source = resolve(message.target.src_path);
  // rustc leaves the single output path raw, but escapes dependency paths.
  // In a build directory copied from another checkout (Cargo still finds its
  // units fresh), each .d file names itself at the same place under the old root.
  let builtAt;
  const names = (dep, candidate) => {
    const output = dep.slice(0, dep.indexOf(': ')), written = resolve(workspace, output);
    if (!holds([written], candidate) && !holds(compilerPaths('unit: ' + output, workspace), candidate)) {
      const tail = metadata && under(buildDir, real(candidate)) && sep + relative(buildDir, real(candidate));
      if (tail && written.endsWith(tail)) builtAt ??= written.slice(0, -tail.length);
      return false;
    }
    return holds(compilerPaths(dep, workspace), source);
  };
  const sameBytes = (product, file) => product === file || existsSync(product)
    && statSync(product).size === statSync(file).size && readFileSync(product).equals(readFileSync(file));
  // Only Unix-style library archives/shared libs carry Cargo's `lib` prefix; Windows DLLs, MSVC
  // `.lib` staticlibs, `.wasm`, and executables do not (so a crate named `libfoo` keeps `libfoo.d`).
  const isCopiedArtifact = path => /\.(wasm|rlib|a|dylib|so|dll)$/.test(path) || (/\.lib$/.test(path) && !/\.dll\.lib$/.test(path));
  const hasLibPrefix = (path, executable) => !executable && /\.(rlib|rmeta|a|dylib|so)$/.test(path);
  const depStem = (unit, stripLib) => (stripLib ? unit.replace(/^lib/, '') : unit);
  for (const file of message.filenames) {
    const executable = file === message.executable || message.target.kind?.includes('custom-build');
    const extension = executable ? (file.endsWith('.exe') ? '.exe' : '') : (/\.[^.]+$/.exec(basename(file))?.[0] ?? '');
    const stem = depStem(extension ? basename(file, extension) : basename(file), hasLibPrefix(file, executable));
    // Selected libraries are copied out of deps; Cargo's sibling summary .d
    // omits env-dep rows. Read rustc's exact unit file, also on a cache hit,
    // when the product beside it is the reported file's bytes: another
    // toolchain building into this profile directory (the JS target's GPU
    // crate on stable; the web nightly's units sit under build/) leaves a
    // deps/<stem>.d for a unit this build did not produce.
    for (const candidate of [resolve(dirname(intermediate(file)), 'deps', stem + '.d'), resolve(dirname(intermediate(file)), stem + '.d')]) {
      if (!existsSync(candidate)) continue;
      if (names(readFileSync(candidate, 'utf8'), candidate) && sameBytes(resolve(dirname(candidate), basename(file)), file)) return candidate;
    }
  }
  const sameFile = (a, b) => {
    if (a === b) return true;
    const sa = statSync(a, { bigint: true }), sb = statSync(b, { bigint: true });
    return sa.ino !== 0n && sa.dev === sb.dev && sa.ino === sb.ino;
  };
  const resolveMatch = (matches, targetName) => {
    if (matches.length === 1) return matches[0].candidate;
    if (matches.length > 1) {
      const linked = matches.filter(m => m.linked);
      if (linked.length === 1) return linked[0].candidate;
      throw new Error(`ambiguous rustc unit dep-info for ${targetName}`);
    }
    return null;
  };
  // Cargo copies libraries and executables out of deps, and aliases build scripts
  // in their build directory. Match the copied bytes; refuse ambiguous evidence.
  const custom = message.target.kind?.includes('custom-build');
  for (const file of message.filenames.filter(path => isCopiedArtifact(path) || path === message.executable || custom)) {
    const directory = custom ? dirname(intermediate(file)) : resolve(dirname(intermediate(file)), 'deps');
    if (!existsSync(directory)) continue;
    const executable = custom || file === message.executable;
    const extension = executable ? (file.endsWith('.exe') ? '.exe' : '') : file.slice(file.lastIndexOf('.'));
    const stem = executable ? message.target.name.replaceAll('-', '_') : basename(file, extension);
    const bytes = readFileSync(file), matches = [];
    for (const name of readdirSync(directory)) {
      if (!name.startsWith(stem + '-') || (!executable && !name.endsWith(extension))) continue;
      const unit = depStem(extension ? name.slice(0, -extension.length) : name, hasLibPrefix(file, executable));
      if (!/^[a-f0-9]+$/.test(unit.slice(unit.lastIndexOf('-') + 1))) continue;
      const product = resolve(directory, name);
      if (statSync(product).size !== bytes.length || !readFileSync(product).equals(bytes)) continue;
      const candidate = resolve(directory, unit + '.d');
      if (!existsSync(candidate)) continue;
      if (names(readFileSync(candidate, 'utf8'), candidate)) matches.push({ candidate, linked: sameFile(product, file) });
    }
    const found = resolveMatch(matches, message.target.name);
    if (found) return found;
  }
  // Cargo 1.100 places units under build/<package>/<hash>/out; copied products
  // (libraries and executables) report only their copied path.
  const pkg = metadata?.packages?.find(p => p.id === message.package_id);
  for (const file of message.filenames.filter(path => isCopiedArtifact(path) || path === message.executable)) {
    if (!pkg) continue;
    const directory = resolve(dirname(intermediate(file)), 'build', pkg.name);
    if (!existsSync(directory)) continue;
    const executable = file === message.executable;
    const bytes = readFileSync(file), matches = [], extension = executable ? (file.endsWith('.exe') ? '.exe' : '') : file.slice(file.lastIndexOf('.'));
    for (const hash of readdirSync(directory)) {
      if (!/^[a-f0-9]+$/.test(hash)) continue;
      const out = resolve(directory, hash, 'out');
      if (!existsSync(out)) continue;
      const stem = executable ? message.target.name.replaceAll('-', '_') : basename(file, extension);
      for (const name of readdirSync(out).filter(name => name === `${stem}${extension}` || name === `${stem}-${hash}${extension}`)) {
        const product = resolve(out, name);
        const unit = extension ? name.slice(0, -extension.length) : name;
        const candidate = resolve(out, depStem(unit, hasLibPrefix(file, executable)) + '.d');
        if (!existsSync(candidate) || statSync(product).size !== bytes.length || !readFileSync(product).equals(bytes)) continue;
        if (names(readFileSync(candidate, 'utf8'), candidate)) matches.push({ candidate, linked: sameFile(product, file) });
      }
    }
    const found = resolveMatch(matches, message.target.name);
    if (found) return found;
  }
  const searched = metadata ? `; searched target directory ${metadata.target_directory}${buildDir !== targetDir ? ` and build directory ${metadata.build_directory}` : ''}` : '';
  const fix = builtAt ? `${metadata.build_directory} was built at ${builtAt}: delete it and build again` : 'rebuild the stale Cargo unit or use a private target directory';
  throw new Error(`no matching rustc unit dep-info for ${message.target.name}${searched}; ${fix}`);
}

/** Rust's canonical source and Cargo's package roots must use the same Windows spelling. */
export const sourcePath = (path, platform = process.platform) => platform === 'win32'
  ? path.replace(/^\\\\\?\\([A-Za-z]:\\)/, '$1').replace(/^\\\\\?\\UNC\\/i, '\\\\') : path;

/** The dep-info Cargo writes beside binary `product`: `<name>.d`, beside
 * `<name>` or `<name>.exe` alike. */
export const depInfoOf = (product) => product.replace(/\.exe$/i, '') + '.d';
/** The package directory of a source a dep-info lists: the nearest ancestor
 * holding a `[package]` `Cargo.toml` (skipping workspace-only manifests and
 * build-script outputs under `build/.../out/`). */
export function crateDir(file, manifests = new Map()) {
  if (buildScriptDir(file)) return null;
  for (let at = dirname(resolve(file)); ; at = dirname(at)) {
    const manifest = resolve(at, 'Cargo.toml');
    if (!manifests.has(manifest)) {
      let hasPackage = false;
      if (existsSync(manifest)) {
        try { hasPackage = Boolean(Bun.TOML.parse(readFileSync(manifest, 'utf8'))?.package); }
        catch { hasPackage = false; }
      }
      manifests.set(manifest, hasPackage);
    }
    if (manifests.get(manifest)) return at;
    if (at === dirname(at)) return null;
  }
}
/** The build script directory of a file under its `out/`, in either
 * Cargo layout and by either separator. null for others. */
export const buildScriptDir = (file) => /^(.*[\\/]build[\\/][^\\/]+(?:[\\/][0-9a-f]+)?)[\\/]out[\\/]/.exec(file)?.[1] ?? null;

/** Cargo's build-script stdout in the stable and nightly directory layouts. */
export const buildScriptOutput = dir => [resolve(dir, 'output'), resolve(dir, 'run/stdout')].find(existsSync);

/** Manifests and locks are Cargo inputs even though rustc does not list them. */
function manifestInputs(dirs) {
  const inputs = new Set(), manifests = new Map();
  const manifest = dir => {
    const path = resolve(dir, 'Cargo.toml');
    if (!manifests.has(path)) manifests.set(path, existsSync(path) ? Bun.TOML.parse(readFileSync(path, 'utf8')) : null);
    return manifests.get(path);
  };
  for (const dir of dirs) {
    inputs.add(resolve(dir, 'Cargo.toml'));
    let workspace = dir;
    const declared = manifest(dir)?.package?.workspace;
    if (declared) workspace = resolve(dir, declared);
    else for (let at = dir; ; at = dirname(at)) {
      if (manifest(at)?.workspace) { workspace = at; break; }
      if (at === dirname(at)) break;
    }
    inputs.add(resolve(workspace, 'Cargo.toml'));
    const lock = resolve(workspace, 'Cargo.lock');
    if (existsSync(lock)) inputs.add(lock);
  }
  return [...inputs];
}

/** Whether `product` is newer than everything Cargo's dep-info `dep` says
 * it was built from, its manifests and locks, and what the build scripts declared
 * (`cargo:rerun-if-changed`, beside each `out/` it read). */
export function fresh(product, dep, also = []) {
  try {
    const text = readFileSync(dep, 'utf8');
    const files = text.slice(text.indexOf(': ') + 2).trim().split(/(?<!\\)\s+/).map(f => f.replace(/\\ /g, ' '));
    // A build script's relative paths are its package's: the package is
    // found by name among the crate roots the dep-info lists.
    const roots = new Map(), packageManifests = new Map();
    for (const f of files) {
      const dir = crateDir(f, packageManifests);
      if (dir && !roots.has(dir)) roots.set(dir, /^name\s*=\s*"([^"]+)"/m.exec(readFileSync(resolve(dir, 'Cargo.toml'), 'utf8'))?.[1]);
    }
    const built = statSync(product).mtimeMs;
    // A build that backdates `product` to its start still lets build scripts write
    // `out/` before Cargo writes `dep`, while catching later edits to `out/` and
    // any source or `rerun-if-changed` edit made during the build.
    const finished = Math.max(built, statSync(dep).mtimeMs);
    // A directory is watched whole, as Cargo scans one.
    const newerThan = (f, limit) => { const st = statSync(f); return st.mtimeMs > limit || (st.isDirectory() && readdirSync(f).some(n => newerThan(resolve(f, n), limit))); };
    const newer = f => newerThan(f, built);
    if ([...also, ...manifestInputs(roots.keys())].some(newer)) return false;
    const byName = new Map([...roots].map(([dir, name]) => [name, dir]));
    const rerun = [];
    for (const o of new Set(files.map(buildScriptDir).filter(Boolean))) {
      const name = /[\\/]build[\\/](.+?)(?:-[0-9a-f]+|[\\/][0-9a-f]+)$/.exec(o)?.[1];
      const dir = byName.get(name);
      const output = buildScriptOutput(o);
      for (const m of readFileSync(output, 'utf8').matchAll(/^cargo:(?::)?rerun-if-changed=(.+)$/gm)) rerun.push(resolve(dir, m[1]));
    }
    return !rerun.some(newer) && !files.some(f => newerThan(f, buildScriptDir(f) ? finished : built));
  } catch { return false; }
}

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const CONTRACT = resolve(ROOT, 'target/debug', `contract${EXE}`);

const bindingRecords = stdout => stdout.split('\n').flatMap(line => {
  const match = /^cargo::?metadata=exact-rust-(shapes|modules)=(.+)$/.exec(line);
  return match ? [{ ...JSON.parse(match[2]), kind: match[1] }] : [];
});

/** Contract reads are dev-loop inputs, separate from Cargo's generated Rust watch. */
export function rustBindingInputs(stdout) {
  return bindingRecords(stdout).flatMap(record => [record.source,
    ...(record.inputs && existsSync(record.inputs) ? JSON.parse(readFileSync(record.inputs, 'utf8')) : [])]);
}

function writeBindingOutput(path, text) {
  try {
    if (readFileSync(path, 'utf8') === text) return;
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  const temp = `${path}.${randomUUID()}.tmp`;
  try { writeFileSync(temp, text, { flag: 'wx' }); renameSync(temp, path); }
  finally { rmSync(temp, { force: true }); }
}

/** Refresh a data crate's generated Rust before checking Cargo's inputs.
 * The build script declares this projection in its stdout; unrelated watches
 * still belong to Cargo. Unchanged bindings retain their bytes and mtime. */
export function refreshRustBindings(output, env = process.env, packages = null) {
  const stdout = readFileSync(output, 'utf8');
  const records = bindingRecords(stdout);
  for (const record of records) {
    if (packages && !packages.has(resolve(record.package))) continue;
    const path = resolve(output, output.endsWith('stdout') ? '../../out' : '../out', `${record.kind}.rs`);
    const built = freshCompiler(CONTRACT);
    const run = command => spawnSync(built ? CONTRACT : 'cargo', built ? [command, record.source]
      : ['run', '-q', '-p', 'contract', '--bin', 'contract', '--', command, record.source], {
      cwd: ROOT, env: { ...env, CARGO_TARGET_DIR: resolve(ROOT, 'target'), EXACT_ROOT: ROOT },
      encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
    });
    // This graph can change while the generated Rust stays identical. Cargo's
    // stdout then stays unchanged, so the watcher reads the refreshed sidecar.
    if (record.inputs) {
      const graph = run('sources');
      if (graph.stdout) {
        const { sources, consulted } = JSON.parse(graph.stdout);
        const paths = [...new Set([record.source, ...sources.map(s => s.path).filter(isAbsolute), ...consulted])].sort();
        writeBindingOutput(record.inputs, JSON.stringify(paths));
      }
    }
    const result = run(record.kind === 'modules' ? 'module-rust' : 'rust');
    if (result.status !== 0) {
      // A previous configuration can name a removed or invalid entry. A missing
      // watched output makes Cargo run the generator selected by this build;
      // that generator reports errors for an entry that is still selected.
      rmSync(path, { force: true });
      continue;
    }
    writeBindingOutput(path, result.stdout);
  }
}

/** Refresh only build scripts in this Cargo graph, in both Cargo layouts. */
export function refreshCargoRustBindings(targetDir, target, profile, packages, env, buildDir = targetDir) {
  const roots = new Set(packages.map(pkg => resolve(dirname(pkg.manifest_path))));
  const names = new Set(packages.map(pkg => pkg.name));
  const directory = profile === 'dev' ? 'debug' : profile;
  const builds = new Set([targetDir, buildDir].filter(Boolean).flatMap(root => [resolve(root, target, directory, 'build'), resolve(root, directory, 'build')]));
  for (const build of builds) {
    if (!existsSync(build)) continue;
    for (const entry of readdirSync(build, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const path = resolve(build, entry.name);
      const dirs = names.has(entry.name) ? readdirSync(path).map(hash => resolve(path, hash))
        : names.has(entry.name.replace(/-[0-9a-f]+$/, '')) ? [path] : [];
      for (const dir of dirs) {
        const output = buildScriptOutput(dir);
        if (output) refreshRustBindings(output, env, roots);
      }
    }
  }
}

/** `fresh`, for a compiler binary: also stale after an edit to the lockfile
 * or to the manifest of the workspace or of any crate it was built from. */
export function freshCompiler(product) {
  return fresh(product, depInfoOf(product), [resolve(ROOT, 'Cargo.lock'), resolve(ROOT, 'Cargo.toml')]);
}
