/**
 * The tools from Rust that exact2's scripts run (LLP 1174): the Contract compiler (`contract`), the web compiler
 * (`exact-web-js`), the filesystem helper the web build's file inventory runs (`exact-filesystem`) and the web's four
 * leaf modules. An app with no Rust of its own needs nothing else from Rust, so a
 * set of them built for one machine triple lets that app be checked and web-built without Rust.
 *
 * Each executable reads exact2's files (the standard modules, the bake's TypeScript analysis) from the checkout
 * `EXACT_ROOT` names, so one kept for the machine, built in another checkout or taken from a set reads this checkout's
 * files (D1).
 *
 * A set is matched by the bytes it was built from (D3): its manifest lists, for each product, every input in the
 * checkout (Cargo's dep-info, each path crate's manifest, the build scripts and what they watch), the recipe a script
 * adds, the product's closure in `Cargo.lock` and the workspace manifest without its member lists. A checkout takes a
 * product when every input's bytes are its own. Sets live in `~/.cache/exact/tools/<triple>/`; `bun scripts/tools.mjs
 * keep` builds one from this checkout's committed sources (D4.1).
 *
 * @ref LLP 1174 D1 D3 D4 D5
 */
import { spawn, spawnSync } from 'node:child_process';
import { createHash, createPrivateKey, createPublicKey, sign, verify } from 'node:crypto';
import { parseArgs } from 'node:util';
import { accessSync, chmodSync, constants, copyFileSync, existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { compilerPaths, cargoInputPaths, crateDir, depInfoOf, freshCompiler } from './cargo-dep-info.mjs';
export { freshCompiler } from './cargo-dep-info.mjs';
import { cargoEnvironment, cargoOnPath } from './cargo-check.mjs';
import { builtFilesystemHelper, filesystemLock, offlineMiss } from './filesystem.mjs';
import { digest, lockClosure, seen, workspaceManifest } from './kept.mjs';
import { EXE, within } from './paths.mjs';
import { canonicalBytes } from './deploy-signing.mjs';
import { startSweep } from './sweep.mjs';

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

/** `env` for a tool run for this checkout: `EXACT_ROOT` names it, over any the caller inherited. */
export const toolEnv = (env = process.env) => ({ ...env, EXACT_ROOT: ROOT });

/** A tool to run: its command and leading arguments, the environment to run it in, and `done()`, for when it ends. */
export const launch = (cmd, pre = [], done = () => {}, env = process.env) => ({ cmd, pre, env: toolEnv(env), done });

/** The packages whose source roots the web build's receipt holds (host/web/build.mjs `webSourceRoots`). */
export const WEB_CRATES = ['exact-web-js', 'exact-web', 'exact-js-bake', 'exact-markdown-editor', 'exact-web-js-motion', 'exact-textflow'];
const WORKSPACE_INPUTS = ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo/config.toml', '.cargo/config'];
const NATIVE_RECIPE = ['rust-toolchain.toml', '.cargo/config.toml'];
const HELPER_RECIPE = ['scripts/filesystem.mjs', 'scripts/rustc/exact-rustc'];
const CROSS_RECIPE = ['scripts/tools.mjs', 'scripts/rustc/exact-linux-cc'];
const LEAF_RECIPE = ['host/web-js/module.mjs', 'scripts/cargo-check.mjs', '.cargo/config.toml'];

const TRIPLES = { 'darwin-arm64': 'aarch64-apple-darwin', 'darwin-x64': 'x86_64-apple-darwin', 'linux-x64': 'x86_64-unknown-linux-gnu', 'linux-arm64': 'aarch64-unknown-linux-gnu', 'win32-x64': 'x86_64-pc-windows-msvc', 'win32-arm64': 'aarch64-pc-windows-msvc' };
/** This machine's target triple, as Rust names it, without asking rustc. */
export const hostTriple = () => TRIPLES[`${process.platform}-${process.arch}`] ?? `${process.arch}-${process.platform}`;

const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
const home = (env) => env.HOME ?? env.USERPROFILE ?? homedir();
const cacheDir = (env = process.env, triple = hostTriple()) => resolve(home(env), '.cache/exact/tools', triple);
const pin = () => Bun.TOML.parse(readFileSync(resolve(ROOT, 'rust-toolchain.toml'), 'utf8')).toolchain.channel;
const short = (commit) => commit?.slice(0, 12) ?? 'an unknown commit';

/** Whether this machine cannot build exact2's Rust: no `cargo`, or not the pinned toolchain (D5). */
export function rustMissing(env = process.env) {
  if (!cargoOnPath({ ...env }, home(env))) return true;
  return !existsSync(resolve(env.RUSTUP_HOME ?? resolve(home(env), '.rustup'), 'toolchains', `${pin()}-${hostTriple()}`));
}

/** Whether a fetched set may run here: only where Rust is missing, or where `EXACT_TOOLS_ORIGIN` names an origin;
 * never under `none` (D5). */
export function fetchedAllowed(env = process.env) {
  const origin = env.EXACT_TOOLS_ORIGIN;
  return origin !== 'none' && (!!origin || rustMissing(env));
}

/** The sets in this machine's cache, newest first, each `{ dir, manifest }`. */
function sets(env = process.env, triple = hostTriple()) {
  const dir = cacheDir(env, triple);
  let names;
  try { names = readdirSync(dir).filter(n => !n.includes('.')); } catch { return []; }
  return names.flatMap(name => {
    try { return [{ dir: resolve(dir, name), manifest: JSON.parse(readFileSync(resolve(dir, name, 'manifest.json'), 'utf8')) }]; } catch { return []; }
  }).sort((a, b) => (b.manifest.built ?? 0) - (a.manifest.built ?? 0));
}

/** Where product `name` of a set differs from this checkout: the first input whose bytes are not its own, or the
 * closure or workspace manifest; null when it matches. */
function differs(product, root = ROOT) {
  for (const [file, bytes] of product.inputs) if (digest(resolve(root, file)) !== bytes) return file;
  try {
    if (JSON.stringify(lockClosure(root, product.crate)) !== JSON.stringify(product.closure)) return `Cargo.lock (${product.crate}'s closure)`;
    if (sha(JSON.stringify(workspaceManifest(root))) !== product.workspace) return 'Cargo.toml (the workspace manifest)';
  } catch (error) { return error.message; }
  return null;
}

/** What a checkout saw of a matched product's inputs; while it is unchanged the product is not hashed again (D3). */
const glance = (entry, product) => sha(JSON.stringify([entry, product.inputs.map(([file]) => seen(resolve(ROOT, file))), seen(resolve(ROOT, 'Cargo.lock')), seen(resolve(ROOT, 'Cargo.toml'))]));
const stampOf = (name, env) => resolve(ROOT, env.CARGO_TARGET_DIR || 'target', 'tools', `${name}.json`);

function productFile(set, name, product) {
  try {
    const path = resolve(set.dir, product.file);
    if (!statSync(path).isFile()) return null;
    if (process.platform !== 'win32' && EXECUTABLES.includes(name)) accessSync(path, constants.X_OK);
    return path;
  } catch { return null; }
}

/**
 * Product `name` from the newest set in this machine's cache that `source` made (`built` here by `keep`, or
 * `fetched`) and whose inputs are this checkout's bytes: `{ path, set, product }`, or null.
 */
export function fromSet(name, source, env = process.env, { requireVerifiedBuild = false, rehash = false } = {}) {
  const stamp = stampOf(name, env);
  if (!requireVerifiedBuild && !rehash) try {
    const last = JSON.parse(readFileSync(stamp, 'utf8'));
    const set = { dir: last.entry, manifest: JSON.parse(readFileSync(resolve(last.entry, 'manifest.json'), 'utf8')) };
    const product = set.manifest.products[name];
    if (within(cacheDir(env), set.dir) && set.manifest.source === source && glance(last.entry, product) === last.glance) {
      const path = productFile(set, name, product);
      if (path) return { path, set, product };
    }
  } catch {}
  for (const set of sets(env)) {
    const product = set.manifest.products?.[name];
    if (set.manifest.source !== source || !product) continue;
    if (requireVerifiedBuild && set.manifest.verifiedBuild !== true) continue;
    const path = productFile(set, name, product);
    if (!path || differs(product)) continue;
    try {
      mkdirSync(dirname(stamp), { recursive: true });
      writeFileSync(stamp, JSON.stringify({ entry: set.dir, glance: glance(set.dir, product) }));
    } catch {}
    return { path, set, product };
  }
  return null;
}

// The checkout pins its producer. A mirror supplies bytes and cannot choose a key.
const TOOLS_ORIGIN = null;
const PRODUCER_KEYS = [];
const fetchMisses = new Map();
const lookupKey = (env, name) => JSON.stringify([cacheDir(env), env.EXACT_TOOLS_ORIGIN || TOOLS_ORIGIN, name]);

/** A fetched product from the cache or the tools origin, when this machine accepts one. */
export function fetchedTool(name, env = process.env, download = true, { rehash = false } = {}) {
  if (!fetchedAllowed(env)) return null;
  const cached = fromSet(name, 'fetched', env, { rehash });
  if (cached || !download) return cached;
  const origin = env.EXACT_TOOLS_ORIGIN || TOOLS_ORIGIN;
  if (!origin) return null;
  const attempt = lookupKey(env, name);
  if (Date.now() - (fetchMisses.get(attempt)?.time ?? 0) < 30_000) return null;
  // Callers choose tools synchronously. Only a cold origin lookup needs a child.
  const fetch = spawnSync(process.execPath, [fileURLToPath(import.meta.url), 'fetch', name], { env, cwd: ROOT, encoding: 'utf8', stdio: ['ignore', 'ignore', 'pipe'] });
  if (fetch.status === 0) {
    const installed = fromSet(name, 'fetched', env);
    if (installed) return installed;
  }
  const reason = fetch.error?.message || fetch.stderr?.trim().replace(/^tools: /, '') || `the tools origin has no matching ${name} for ${hostTriple()}`;
  fetchMisses.set(attempt, { time: Date.now(), reason });
  if (!rustMissing(env)) console.warn(`tools: ${reason}`);
  return null;
}

/** Product `name` from a set built here, then from a fetched set where one may run (LLP 1174 D5). */
export const fromSets = (name, env = process.env, download = true) => fromSet(name, 'built', env) ?? fetchedTool(name, env, download);

/** Thrown where product `name` would need Cargo and Rust is missing: says why no set matched, the newest set's commit
 * (and how to check it out, when the tree is clean), then how to install Rust (D5). Its message is one
 * `error [rust-missing]: …` line, the form `contract build --json` keeps the id of. */
export class RustMissing extends Error {
  constructor(name, env = process.env, reason) {
    const newest = sets(env).find(set => set.manifest.products?.[name]);
    let why = `no tool set on this machine has it (${cacheDir(env).replace(home(env), '~')})`, commit = '';
    if (reason) why = reason;
    else if (newest) {
      const product = newest.manifest.products[name], built = short(newest.manifest.commit);
      const path = productFile(newest, name, product), at = path && differs(product);
      if (!path) why = `the tool set built at ${built} is missing ${product.file}`;
      else why = at ? `${at} differs from the newest tool set's, built at ${built}` : `the tool set built at ${built} that matches was fetched, and EXACT_TOOLS_ORIGIN=none runs none`;
      // Its commit to check out, when that moves nothing of the author's and is not where the checkout is.
      const git = (...args) => spawnSync('git', ['-C', ROOT, ...args], { encoding: 'utf8' });
      const clean = git('status', '--porcelain', '--untracked-files=no');
      if (at && newest.manifest.commit && clean.status === 0 && clean.stdout === '' && git('rev-parse', 'HEAD').stdout.trim() !== newest.manifest.commit)
        commit = `; \`git -C ${ROOT} checkout ${newest.manifest.commit}\` brings this checkout to that set's sources`;
    }
    const remote = fetchMisses.get(lookupKey(env, name));
    if (remote) why += `. The tools lookup reported ${remote.reason}`;
    super(`error [rust-missing]: ${name} builds with Rust, which this machine does not have (cargo, with the pinned toolchain ${pin()}), and ${why}${commit}. Install Rust with rustup (https://rustup.rs), then run bun ${resolve(ROOT, 'scripts/exact.mjs')} setup`);
    this.rustMissing = true;
  }
  /** Says it on stderr, or, for `contract build --json`, as that reply's one diagnostic, at `file`. */
  say(json = false, file = '') {
    if (!json) console.error(this.message);
    else process.stdout.write(`${JSON.stringify([{ id: 'rust-missing', severity: 'error', message: this.message.replace(/^error \[rust-missing\]: /, ''), file, line: 0, col: 0, end_col: 0, related: [] }])}\n`);
  }
}

/** The compiler and its set, if any (LLP 1174 D5). A set built here takes precedence over a fresh debug build when
 * it passed the build's committed-sources check and its inputs still match by content. Callers that need unwinding or supply dev
 * build flags take a fresh debug build first.
 * A kept product comes next where the caller has one, then a fetched set where one may run. */
export function compilerFrom(name, debug, env = process.env, { preferDebug = false, kept, rehash = false } = {}) {
  const local = freshCompiler(debug) ? { path: debug, set: null } : null;
  if (local && (preferDebug || env.RUSTFLAGS !== undefined || env.CARGO_ENCODED_RUSTFLAGS !== undefined ||
    Object.keys(env).some(key => key.startsWith('CARGO_PROFILE_DEV_') && env[key] !== undefined))) return local;
  const built = fromSet(name, 'built', env, { requireVerifiedBuild: !!local, rehash });
  if (built || local) return built ?? local;
  const path = kept?.();
  return path ? { path, set: null } : fetchedTool(name, env, true, { rehash });
}

const CONTRACT = resolve(ROOT, 'target/debug', `contract${EXE}`);
/** The Contract compiler built already, to `launch`, from where `compilerFrom` takes it. */
export function builtContract(env = process.env, { preferDebug = false, debug = CONTRACT } = {}) {
  const path = compilerFrom('contract', debug, env, { preferDebug })?.path;
  return path ? launch(path, [], undefined, env) : null;
}

export function compilerCargo(verb, env = process.env, targetDir) {
  const clean = cargoEnvironment(env), channel = pin();
  delete clean.RUSTUP_TOOLCHAIN;
  if (targetDir) clean.CARGO_TARGET_DIR = resolve(ROOT, targetDir);
  else delete clean.CARGO_TARGET_DIR;
  const args = [`+${channel}`, verb, '-q', '--manifest-path', resolve(ROOT, 'Cargo.toml'), '-p', 'contract'];
  if (verb === 'run') args.push('--');
  return { ...launch('cargo', args, undefined, clean), pin: channel };
}

/** Start `cargo <pre>` in the background so it outlives the caller without opening a console window on Windows.
 * On Windows, a detached console child opens a window for each `rustc` it spawns, while an attached child ends
 * with Bun's kill-on-close job; `cmd /d /s /c "start "" /b ..."` hands cargo off to a hidden console outside
 * the job and exits immediately. When the checkout path contains `%` on a non-UNC drive, `cwd: root` with a
 * relative `Cargo.toml` keeps it out of cmd's `%VAR%` expansion. Returns null if cmd cannot safely pass the args. */
export function prebuildCompilerSpawn(pre, env, { platform = process.platform, root = ROOT, comspec = process.env.ComSpec ?? 'cmd.exe', spawnTool = spawn } = {}) {
  if (platform !== 'win32') {
    const child = spawnTool('cargo', pre, { detached: true, stdio: 'ignore', env });
    child.on?.('error', () => {});
    child.unref?.();
    return child;
  }
  const unsafe = /["%\r\n]/;
  const manifest = resolve(root, 'Cargo.toml');
  const useRelative = unsafe.test(manifest) && !/^\\\\/.test(root);
  const winArgs = useRelative ? pre.map((arg) => (arg === manifest ? 'Cargo.toml' : arg)) : pre;
  if (winArgs.some((arg) => unsafe.test(arg))) return null;
  const command = `"start "" /b ${['cargo', ...winArgs].map((arg) => `"${arg}"`).join(' ')}"`;
  const child = spawnTool(comspec, ['/d', '/s', '/c', command], {
    ...(useRelative ? { cwd: root } : {}), stdio: 'ignore', env, windowsHide: true, windowsVerbatimArguments: true,
  });
  child.on?.('error', () => {});
  return child;
}

/** Cargo resolves its output directories from the caller's environment and configuration. */
export function sweepCompilerTarget({ pin, env }) {
  if (process.platform === 'win32') return;
  try {
    const target = resolve(realpathSync(ROOT), 'target');
    if (!existsSync(target)) return;
    const realTarget = realpathSync(target);
    if (realTarget !== target) return;
    const metadata = spawnSync('cargo', [`+${pin}`, 'metadata', '--format-version', '1', '--no-deps', '--offline', '--locked',
      '--manifest-path', resolve(ROOT, 'Cargo.toml')], { env, encoding: 'utf8', maxBuffer: 1 << 26 });
    if (metadata.status !== 0) return;
    const { target_directory: output, build_directory: build = output } = JSON.parse(metadata.stdout);
    if (realpathSync(output) === realTarget && (build === output || realpathSync(build) === realTarget)) startSweep(realTarget);
  } catch (error) { console.error(`warning: could not start the target sweep (${error.message})`); }
}

/** Select a fresh Contract compiler, building with the pinned Cargo when needed (D5).
 * A Rust-less machine receives the diagnostic in the form requested by the caller. */
export function contractTool({ env = process.env, json = false, file = '', preferDebug = false, targetDir,
  debug = targetDir ? resolve(ROOT, targetDir, 'debug', `contract${EXE}`) : CONTRACT } = {}) {
  const built = builtContract(env, { preferDebug, debug });
  if (built) return built;
  if (rustMissing(env)) { new RustMissing('contract', env).say(json, file); return null; }
  if (!existsSync(debug)) console.error('exact contract: building the Contract compiler once (about a minute on a cold checkout; `exact new` starts it in the background)…');
  // Built before and stale, as after a pull: Cargo runs quietly, so say why the wait (LLP 1156.006.000 D11).
  else console.error('exact contract: rebuilding the Contract compiler, since its sources changed (about a minute)…');
  return compilerCargo('run', env, targetDir);
}

/** Cargo's metadata for `webSourceRoots` and the tool set's input directories. The recorded paths are relative to
 * the checkout so another checkout can read them as its own (`setMetadata`). */
function recordMetadata(root, env) {
  if (rustMissing(env)) throw new Error(`tools keep builds the set, with Rust: install it with rustup (https://rustup.rs) and the pinned toolchain ${pin()}`);
  const result = spawnSync('cargo', ['metadata', '--locked', '--format-version', '1'], { cwd: root, env: cargoEnvironment(env), encoding: 'utf8', maxBuffer: 128 << 20 });
  if (result.status !== 0) throw new Error(`cargo metadata: ${result.stderr}${offlineMiss(result.stderr)}`);
  const metadata = JSON.parse(result.stdout), packages = new Map(metadata.packages.map(pkg => [pkg.id, pkg]));
  const nodes = new Map(metadata.resolve.nodes.map(node => [node.id, node]));
  const reachable = names => {
    const seenIds = new Set(), pending = names.map(name => metadata.packages.find(pkg => pkg.name === name).id);
    while (pending.length) {
      const id = pending.pop(); if (seenIds.has(id)) continue; seenIds.add(id);
      for (const dep of nodes.get(id)?.deps ?? []) if (dep.dep_kinds.some(kind => kind.kind !== 'dev')) pending.push(dep.pkg);
    }
    return [...seenIds].sort();
  };
  const local = ids => ids.map(id => packages.get(id)).filter(pkg => !pkg.source && within(root, pkg.manifest_path));
  const ids = reachable(WEB_CRATES);
  const record = {
    packages: ids.map(id => { const { name, source, manifest_path, targets } = packages.get(id); return source ? { id, name, source } : { id, name, source: null, manifest_path, targets: targets.map(({ name, kind, src_path }) => ({ name, kind, src_path })) }; }),
    resolve: { nodes: ids.map(id => ({ id, deps: (nodes.get(id)?.deps ?? []).map(({ pkg, dep_kinds }) => ({ pkg, dep_kinds: dep_kinds.map(({ kind }) => ({ kind })) })) })) },
  };
  const text = JSON.stringify(record).replaceAll(JSON.stringify(root).slice(1, -1), '<root>');
  const inputs = ['Cargo.toml', 'Cargo.lock', ...local(ids).map(pkg => relative(root, pkg.manifest_path))];
  const dirs = local(reachable([...EXECUTABLES, ...WEB_CRATES, 'exact-web-capabilities']))
    .map(pkg => relative(root, dirname(pkg.manifest_path)) || '.');
  return { metadata: { record: JSON.parse(text), inputs }, dirs };
}

/** The Cargo metadata the set the web compiler is taken from recorded for `WEB_CRATES` (null when its inputs differ
 * here), in this checkout's paths: what the web build reads in place of asking Cargo (D5). */
export function setMetadata(set, root = ROOT) {
  const recorded = set?.manifest.metadata;
  if (!recorded || recorded.inputs.some(([file, bytes]) => digest(resolve(root, file)) !== bytes)) return null;
  const metadata = JSON.parse(JSON.stringify(recorded.record).replaceAll('<root>', JSON.stringify(root).slice(1, -1)));
  return { ...metadata, workspace_root: root, target_directory: resolve(root, 'target') };
}

/** The nearest directory at or above `file`, inside the checkout, holding a `Cargo.toml`. */
function crateOf(file) {
  for (let dir = dirname(file); within(ROOT, dir) && dir !== ROOT; dir = dirname(dir)) if (existsSync(resolve(dir, 'Cargo.toml'))) return dir;
  return null;
}

/**
 * A product's inputs in the checkout, relative to it: every file Cargo's dep-info lists outside the target
 * directories `skip` (a generated source is not one: what generates it is listed instead), each path crate's
 * manifest, each of those crates' build script with what it includes and watches (from the build directories
 * `buildDirs`), and `recipe`, the files a script adds to Cargo's inputs. Sources outside the checkout (the registry's,
 * the toolchain's) are pinned by the closure and the toolchain the manifest declares.
 */
function inputsOf({ depInfo, buildDirs, skip, recipe }) {
  const files = new Set(recipe.filter(file => existsSync(resolve(ROOT, file)))), crates = new Set();
  const take = (path) => {
    if (skip.some(dir => within(dir, path)) || !within(ROOT, path)) return;
    files.add(relative(ROOT, path));
    const crate = crateOf(path);
    if (crate) crates.add(crate);
  };
  for (const path of compilerPaths(readFileSync(depInfo, 'utf8'), ROOT)) take(path);
  for (const crate of [...crates]) {
    files.add(relative(ROOT, resolve(crate, 'Cargo.toml')));
    const manifest = Bun.TOML.parse(readFileSync(resolve(crate, 'Cargo.toml'), 'utf8'));
    const script = manifest.package?.build ?? (existsSync(resolve(crate, 'build.rs')) ? 'build.rs' : null);
    if (!script) continue;
    take(resolve(crate, script));
    const name = manifest.package.name, list = (dir) => { try { return readdirSync(dir); } catch { return []; } };
    // A unit is `<package>-<hash>` (stable Cargo's build directory) or `<package>/<hash>` (the web nightly's).
    const units = buildDirs.flatMap(builds => list(builds).flatMap(dir => dir === name ? list(resolve(builds, dir)).map(hash => resolve(builds, dir, hash))
      : dir.replace(/-[0-9a-f]+$/, '') === name ? [resolve(builds, dir)] : []));
    for (const unit of units) {
      for (const dir of [unit, resolve(unit, 'out')]) for (const file of list(dir).filter(f => /^build_script_build(-[0-9a-f]+)?\.d$/.test(f))) {
        for (const path of compilerPaths(readFileSync(resolve(dir, file), 'utf8'), ROOT)) take(path);
      }
      for (const output of [resolve(unit, 'output'), resolve(unit, 'run/stdout')].filter(existsSync)) {
        for (const path of cargoInputPaths(readFileSync(output, 'utf8'), crate)) take(path);
      }
    }
  }
  return [...files].sort();
}

const LINUX_TOOLS = 'x86_64-unknown-linux-gnu';
const buildsToolSet = triple => triple === hostTriple() || (hostTriple() === 'aarch64-apple-darwin' && triple === LINUX_TOOLS);

/** Build all seven products for one machine. The Mac producer also builds the Linux
 * executables with Zig. The four wasm modules are identical for both machines. */
async function buildProducts(triple) {
  const host = /^host: (.+)$/m.exec(spawnSync('rustc', ['-vV'], { cwd: ROOT, encoding: 'utf8' }).stdout ?? '')?.[1];
  if (host !== hostTriple()) throw new Error(`rustc builds for ${host}, and this machine's tool sets are ${hostTriple()}'s`);
  const cross = triple !== host;
  if (!buildsToolSet(triple)) throw new Error(`cannot build a ${triple} tool set on ${host}`);
  const target = process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : resolve(ROOT, 'target');
  const env = cargoEnvironment();
  delete env.RUSTUP_TOOLCHAIN;
  const recipe = cross ? [...NATIVE_RECIPE, ...CROSS_RECIPE] : NATIVE_RECIPE;
  if (cross) {
    env.PATH = [resolve(ROOT, 'scripts/rustc'), env.PATH].join(':');
    env.CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER = 'exact-linux-cc';
    env.CRATE_CC_NO_DEFAULTS = '1';
    env.CC_x86_64_unknown_linux_gnu = 'exact-linux-cc';
    env.CXX_x86_64_unknown_linux_gnu = 'exact-linux-cc -x c++';
  }
  const products = {}, files = new Map();
  for (const crate of EXECUTABLES) {
    const nativeHelper = !cross && crate === 'exact-filesystem';
    const profile = nativeHelper ? 'dev' : 'host-dev';
    console.log(`tools: building ${crate} (${triple}, ${profile})`);
    let file, depInfo, buildDirs, inputs = recipe;
    if (nativeHelper) {
      const helper = builtFilesystemHelper();
      const directory = resolve(helper.directory, 'debug');
      file = helper.path;
      // A reused capture must still match the build whose dep-info we read.
      const binary = resolve(directory, crate + EXE);
      if (!existsSync(binary) || sha(readFileSync(binary)) !== sha(readFileSync(file))) throw new Error(`${binary} is not the helper ${file}, so its dep-info cannot name that helper's inputs`);
      depInfo = depInfoOf(binary);
      buildDirs = [resolve(directory, 'build')];
      inputs = [...recipe, ...HELPER_RECIPE];
    } else {
      const args = [cross ? 'rustc' : 'build', '--locked', '-q', '--profile', profile, '-p', crate, '--bin', crate, '--message-format=json-render-diagnostics', '--target', triple];
      if (cross) args.push('--', '-C', 'strip=symbols');
      const built = spawnSync('cargo', args, { cwd: ROOT, env, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'inherit'] });
      if (built.status !== 0) throw new Error(`${crate} did not build for ${triple}`, { cause: built.error });
      const artifact = built.stdout.split('\n').filter(Boolean).map(line => JSON.parse(line))
        .find(message => message.reason === 'compiler-artifact' && message.target.name === crate && message.target.kind.includes('bin'));
      file = artifact?.executable ?? artifact?.filenames.find(name => basename(name) === crate + EXE);
      if (!file) throw new Error(`Cargo did not report the ${crate} executable for ${triple}`);
      const directory = dirname(file);
      depInfo = depInfoOf(file);
      buildDirs = [resolve(directory, 'build')];
      if (directory !== resolve(target, profile)) buildDirs.push(resolve(target, profile, 'build'));
    }
    files.set(crate, file);
    products[crate] = { file: crate, crate, profile, toolchain: pin(),
      inputs: inputsOf({ depInfo, buildDirs, skip: [target], recipe: inputs }) };
  }
  const { leafRecipes } = await import('../host/web-js/module.mjs');
  for (const leaf of await leafRecipes()) {
    files.set(leaf.name, leaf.wasm);
    products[leaf.name] = { file: leaf.name, crate: leaf.crate, profile: leaf.profile, toolchain: leaf.toolchain, flags: leaf.flags, wasmOpt: leaf.wasmOpt,
      inputs: inputsOf({ depInfo: leaf.depInfo, buildDirs: leaf.buildDirs, skip: [target], recipe: LEAF_RECIPE }) };
  }
  return { products, files };
}

function committedInputs(root, inputs) {
  const dirty = gitAt(root, 'status', '--porcelain', '--untracked-files=normal', '--', ...new Set(inputs));
  if (dirty) throw new Error(`tools keep keeps committed sources only:\n${dirty}`);
}

function dirtyPaths(root) {
  const entries = gitAt(root, 'status', '--porcelain', '--untracked-files=normal', '-z').split('\0');
  const paths = [];
  for (let i = 0; entries[i]; i++) {
    const entry = entries[i];
    paths.push(entry.slice(3));
    if (/[RC]/.test(entry.slice(0, 2))) paths.push(entries[++i]);
  }
  return paths;
}

export async function keep(triple = hostTriple(), { root = ROOT, env = process.env, build = buildProducts, readMetadata = recordMetadata } = {}) {
  // Any case: Windows reads environment names without it, so Cargo takes `RustFlags` as `RUSTFLAGS`.
  const override = Object.keys(env).find(name => /^(RUSTFLAGS|CARGO_(ENCODED_RUSTFLAGS|BUILD_RUSTFLAGS|TARGET_.+_RUSTFLAGS|PROFILE_.*|BUILD_DEP_INFO_BASEDIR))$/i.test(name));
  if (override) throw new Error(`tools keep refuses while ${override} is set`);
  const commit = gitAt(root, 'rev-parse', 'HEAD');
  const initiallyDirty = dirtyPaths(root);
  const { metadata, dirs } = readMetadata(root, env);
  const recipe = triple === hostTriple() ? HELPER_RECIPE : CROSS_RECIPE;
  committedInputs(root, [...WORKSPACE_INPUTS, ...recipe, ...LEAF_RECIPE, ...dirs]);
  const { products, files } = await build(triple);
  const inputs = [...new Set([...Object.values(products).flatMap(product => product.inputs), ...metadata.inputs])];
  const workspace = sha(JSON.stringify(workspaceManifest(root)));
  for (const product of Object.values(products)) {
    product.closure = lockClosure(root, product.crate);
    product.workspace = workspace;
    product.target = triple;
  }
  const hashes = new Map(inputs.map(file => [file, digest(resolve(root, file))]));
  const hashed = files => files.map(file => [file, hashes.get(file)]);
  for (const product of Object.values(products)) product.inputs = hashed(product.inputs);
  metadata.inputs = hashed(metadata.inputs);
  committedInputs(root, [...WORKSPACE_INPUTS, ...inputs]);
  // After the status: a commit made before it leaves the status clean, so only HEAD shows it.
  if (gitAt(root, 'rev-parse', 'HEAD') !== commit) throw new Error('HEAD changed while building the tool set. No set was kept.');
  const inputPaths = inputs.map(file => resolve(root, file));
  const dirty = initiallyDirty.find(file => {
    const path = resolve(root, file);
    return inputPaths.some(input => within(path, input) || within(input, path));
  });
  if (dirty) throw new Error(`tools keep keeps committed sources only: ${dirty} was dirty before the build`);
  const manifest = { version: 1, triple, commit, source: 'built', verifiedBuild: true, built: Date.now(), products, metadata };
  const id = sha(JSON.stringify(Object.entries(products).map(([name, product]) => [name, product.inputs, product.closure, product.workspace]))).slice(0, 24);
  const dir = cacheDir(env, triple), entry = resolve(dir, id), making = `${entry}.${process.pid}`;
  rmSync(making, { recursive: true, force: true });
  mkdirSync(making, { recursive: true });
  for (const [name, file] of files) {
    const kept = resolve(making, name);
    copyFileSync(file, kept);
    // The executables are kept stripped; the profile is not, so its builds stay incremental.
    if (!name.endsWith('.wasm')) {
      chmodSync(kept, 0o755);
      if (triple === hostTriple() && spawnSync('strip', [kept]).status !== 0) console.warn(`tools: ${name} kept unstripped (strip failed)`);
    }
    const bytes = readFileSync(kept);
    products[name].sha256 = sha(bytes);
    products[name].size = bytes.length;
  }
  writeFileSync(resolve(making, 'manifest.json'), `${JSON.stringify(manifest, null, 1)}\n`);
  rmSync(entry, { recursive: true, force: true });
  renameSync(making, entry);
  // The newest four sets of this triple: a set is about 100 MB.
  for (const { dir: old } of sets(env, triple).slice(4)) rmSync(old, { recursive: true, force: true });
  console.log(`tools: kept the set for ${short(commit)} in ${entry.replace(homedir(), '~')}`);
  for (const [name, product] of Object.entries(products)) console.log(`  ${name}: ${(product.size / 1e6).toFixed(1)} MB, ${product.inputs.length} inputs`);
  return { dir: entry, manifest };
}

/** Authenticate before using any path or input named by a remote manifest (LLP 1174 D4.2). */
export function readToolManifest(bytes, id, triple, publicKey) {
  if (sha(bytes) !== id) throw new Error('tool manifest digest differs from its lookup');
  const manifest = JSON.parse(bytes.toString('utf8'));
  if (manifest.kind !== 'exact-tool-set' || manifest.version !== 1 || manifest.triple !== triple || manifest.source !== 'fetched')
    throw new Error(`tool manifest is not a version 1 set for ${triple}`);
  const signature = Buffer.from(manifest.signature ?? '', 'base64');
  const keys = Array.isArray(publicKey) ? publicKey : [publicKey];
  const message = canonicalBytes(manifest);
  if (signature.length !== 64 || !keys.some(key => key.asymmetricKeyType === 'ed25519' && verify(null, message, key, signature)))
    throw new Error('tool manifest signature does not match the producer key');
  return manifest;
}

const EXECUTABLES = ['contract', 'exact-web-js', 'exact-filesystem'];
const LEAVES = ['markdown.wasm', 'motion.wasm', 'markup-editor.wasm', 'textflow.wasm'];
const TOOL_FILES = [...EXECUTABLES, ...LEAVES];

/** A complete web toolchain for a machine without Rust. A setup check reads only its cache. */
export function prebuiltWebTools({ download = false, env = process.env } = {}) {
  if (!rustMissing(env)) return false;
  return TOOL_FILES.every(name => {
    const match = fromSets(name, env, download);
    return !!match && (name !== 'exact-web-js' || !!setMetadata(match.set));
  });
}

function runProducts({ dir, manifest }, root) {
  const linux = manifest.triple === LINUX_TOOLS && hostTriple() !== LINUX_TOOLS;
  for (const name of LEAVES) {
    const product = manifest.products[name];
    if (!product || product.file !== name) throw new Error(`missing ${name} in the built tool set`);
    new WebAssembly.Module(readFileSync(resolve(dir, name)));
  }
  const digests = EXECUTABLES.map(name => {
    const product = manifest.products[name];
    if (product?.file !== name || !/^[a-f0-9]{64}$/.test(product.sha256)) throw new Error(`invalid product for ${name}`);
    return `${product.sha256}  ${name}`;
  }).join('\n');
  const commit = manifest.commit;
  if (!/^[a-f0-9]{40}(?:[a-f0-9]{24})?$/.test(commit)) throw new Error('the tools verifier needs a Git commit');

  // Hold the verifier's worktree at the build revision until the three Linux tools finish.
  const unpack = `
test "$(uname -s)/$(uname -m)" = Linux/x86_64
tools="$work/products"
mkdir "$tools"
tar -xzf - -C "$tools"
tree="$HOME/projects/exact-tools-verifier"
if [ ! -d "$tree" ]; then echo "missing Linux verifier worktree: $tree" >&2; exit 1; fi
admin=$(git -C "$tree" rev-parse --absolute-git-dir)
common=$(git -C "$tree" rev-parse --path-format=absolute --git-common-dir)
if [ "$admin" = "$common" ] || [ -n "$(git -C "$tree" rev-parse --show-prefix)" ]; then echo "Linux verification needs a linked worktree" >&2; exit 1; fi
exec 9>"$admin/tools-verify.lock"
flock -x 9
branch=$(git -C "$tree" rev-parse --abbrev-ref HEAD)
changes=$(git -C "$tree" status --porcelain)
if [ "$branch" != HEAD ] || [ -n "$changes" ]; then
  echo "Linux verifier worktree must be clean and detached: $tree" >&2
  exit 1
fi
if ! git -C "$tree" cat-file -e '${commit}^{commit}' 2>/dev/null; then
  GIT_TERMINAL_PROMPT=0 git -C "$tree" fetch --quiet --no-tags origin '${commit}'
fi
git -C "$tree" switch --quiet --detach '${commit}'
export EXACT_ROOT="$tree"`;
  const probe = `set -eu
work=$(mktemp -d /tmp/exact-tools-run.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
cd "$work"
${linux ? unpack : ''}
(cd "$tools" && ${linux ? 'sha256sum' : 'shasum -a 256'} -c - >&2 <<'DIGESTS'
${digests}
DIGESTS
)
printf 'component App\n  view\n    text "Hello"\n' > app.contract
"$tools/contract" build app.contract -o app.plan >&2
"$tools/exact-web-js" js app.plan -o web >&2
printf '{"op":"inventory","root":"%s/web"}\n' "$work" | "$tools/exact-filesystem"`;
  const pipe = `tar -czf - -C "$tools" ${EXECUTABLES.join(' ')} | ssh -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=2 expo-build-1000 "$1"`;
  const command = linux ? ['bash', '-o', 'pipefail', '-c', pipe, 'verify-linux', probe] : ['sh', '-c', probe];
  const ran = spawnSync(command[0], command.slice(1), {
    env: { ...process.env, COPYFILE_DISABLE: '1', tools: dir, EXACT_ROOT: root },
    stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8',
  });
  if (ran.status !== 0) throw new Error(`tool verification failed for ${manifest.triple}: ${ran.error?.message ?? ran.signal ?? ran.status}`);
  if (!(JSON.parse(ran.stdout).value?.['app.js']?.bytes > 0)) throw new Error('the compilers and filesystem helper did not produce and inventory app.js');
}

/** Make every product and its signed manifest available before publishing either lookup. */
export async function publishToolSet(origin, set, privateKey, newer = []) {
  const { blobPath, streamPath } = await import('./origin.mjs');
  if (privateKey.asymmetricKeyType !== 'ed25519') throw new Error('the tools producer needs an Ed25519 private key');
  const { manifest, dir } = set;
  const { commit } = manifest;
  if (!/^[0-9a-f]{40}(?:[0-9a-f]{24})?$/.test(commit)) throw new Error('tool lookup needs a full Git commit');
  if (manifest.source !== 'built' || !buildsToolSet(manifest.triple)) throw new Error('only a set built on this producer can be published');
  const stream = { channel: 'tools', compatibilityId: manifest.triple }, base = streamPath(stream);
  const remote = { ...manifest, kind: 'exact-tool-set', source: 'fetched' };
  remote.signature = sign(null, canonicalBytes(remote), privateKey).toString('base64');
  const bytes = Buffer.from(JSON.stringify(remote)), id = sha(bytes);
  for (const [name, product] of Object.entries(manifest.products)) {
    if (basename(product.file) !== product.file || !within(dir, resolve(dir, product.file))) throw new Error(`invalid product file for ${name}`);
    const body = readFileSync(resolve(dir, product.file));
    if (body.length !== product.size || sha(body) !== product.sha256) throw new Error(`${name} differs from the built tool set`);
    await origin.put(blobPath(product.sha256), body, { immutable: true });
  }
  await origin.put(`${base}/manifests/${id}.json`, bytes, { immutable: true });
  await recordCommit(origin, stream, base, commit, id, newer);
  return id;
}

function manifestId(value) {
  if (typeof value !== 'string' || !/^[0-9a-f]{64}$/.test(value)) throw new Error('invalid tool manifest digest in lookup');
  return value;
}

const recentSets = bytes => bytes === null ? [] : recentList(JSON.parse(bytes.toString('utf8')));
function recentList(list) {
  if (!Array.isArray(list)) throw new Error('recent tool lookup must be an array');
  return list.map(manifestId);
}

function checkToolFiles(manifest) {
  if (!/^[0-9a-f]{40}(?:[0-9a-f]{24})?$/.test(manifest.commit)) throw new Error('invalid Git commit in signed tool manifest');
  const inputsValid = inputs => Array.isArray(inputs) && inputs.length > 0 && inputs.every(([file, hash]) =>
    typeof file === 'string' && !file.includes(':') && !file.split(/[\\/]/).some(part => !part || part === '.' || part === '..') && /^[0-9a-f]{64}$/.test(hash));
  for (const [name, product] of Object.entries(manifest.products)) {
    if (!TOOL_FILES.includes(name) || product.file !== name || !Number.isSafeInteger(product.size) || product.size < 1 ||
        !/^[0-9a-f]{64}$/.test(product.sha256) || !inputsValid(product.inputs)) throw new Error(`invalid product in signed tool manifest: ${name}`);
  }
  if (manifest.metadata && !inputsValid(manifest.metadata.inputs)) throw new Error('invalid inputs in signed tool metadata');
}

/** Another process sees the set only once all its blobs match the signed manifest. */
async function installSet(origin, cache, id, bytes, manifest) {
  const { blobPath } = await import('./origin.mjs');
  mkdirSync(cache, { recursive: true });
  const entry = resolve(cache, id), temp = mkdtempSync(entry + '.');
  try {
    for (const [name, product] of Object.entries(manifest.products)) {
      const body = await origin.get(blobPath(product.sha256));
      if (body?.length !== product.size || sha(body) !== product.sha256) throw new Error(`${name} differs from its signed tool manifest`);
      const path = resolve(temp, product.file);
      writeFileSync(path, body);
      if (EXECUTABLES.includes(name)) chmodSync(path, 0o755);
    }
    writeFileSync(resolve(temp, 'manifest.json'), bytes);
    try { renameSync(temp, entry); }
    catch (error) {
      // A simultaneous fetch may have published the same complete set.
      if (!['ENOTEMPTY', 'EEXIST', 'EPERM'].includes(error.code) ||
          !readFileSync(resolve(entry, 'manifest.json')).equals(bytes)) throw error;
      // Restore any cached product that disappeared between runs.
      for (const { file } of Object.values(manifest.products)) {
        try { linkSync(resolve(temp, file), resolve(entry, file)); }
        catch (linkError) { if (linkError.code !== 'EEXIST') throw linkError; }
      }
    }
  } finally { rmSync(temp, { recursive: true, force: true }); }
}

/** Look up HEAD first. Recent sets can match a fork or edits outside the requested product. */
export async function fetchToolSet(origin, name, keys, env = process.env) {
  const { streamPath } = await import('./origin.mjs');
  const triple = hostTriple(), base = streamPath({ channel: 'tools', compatibilityId: triple });
  if (!TOOL_FILES.includes(name)) throw new Error(`unknown tool ${name}`);
  if (!keys.length) throw new Error('this checkout has no tools producer public key');
  const tried = new Set();
  let firstMismatch;
  async function take(id) {
    if (tried.has(id)) return false;
    tried.add(id);
    const bytes = await origin.get(`${base}/manifests/${id}.json`);
    if (!bytes) return false;
    const manifest = readToolManifest(bytes, id, triple, keys);
    checkToolFiles(manifest);
    const product = manifest.products[name];
    if (!product) return false;
    const at = differs(product);
    if (at) {
      firstMismatch ??= { at, commit: manifest.commit };
      return false;
    }
    await installSet(origin, cacheDir(env, triple), id, bytes, manifest);
    return true;
  }
  const head = spawnSync('git', ['-C', ROOT, 'rev-parse', 'HEAD'], { encoding: 'utf8', env }).stdout?.trim();
  let builtHead = false;
  if (/^[0-9a-f]{40}(?:[0-9a-f]{24})?$/.test(head ?? '')) {
    const mapped = await origin.get(`${base}/commits/${head}.json`);
    builtHead = mapped !== null;
    if (builtHead && await take(manifestId(JSON.parse(mapped.toString('utf8'))))) return true;
  }
  for (const id of recentSets(await origin.get(`${base}/recent.json`)).slice(0, 8)) if (await take(id)) return true;
  if (firstMismatch) {
    const { at, commit } = firstMismatch;
    let reason = `${at} differs from the tool set built at ${short(commit)}`;
    if (head && !builtHead && head !== commit) {
      const status = spawnSync('git', ['-C', ROOT, 'status', '--porcelain'], { encoding: 'utf8', env });
      if (status.status === 0 && !status.stdout.trim()) reason += `. Run git -C "${ROOT}" checkout ${commit} to use its sources`;
    }
    throw new Error(reason);
  }
  return false;
}

async function fetchProduct(name) {
  const spec = process.env.EXACT_TOOLS_ORIGIN || TOOLS_ORIGIN;
  if (!spec || !fetchedAllowed()) return false;
  if (!/^https?:\/\//.test(spec)) throw new Error('a tools origin needs an HTTP or HTTPS URL');
  const { HttpsOrigin } = await import('./origin.mjs');
  return fetchToolSet(new HttpsOrigin(spec), name, PRODUCER_KEYS.map(pem => createPublicKey(pem)));
}

async function recordCommit(origin, stream, base, commit, id, newer) {
  const path = `${base}/recent.json`;
  await origin.withLock(stream, async () => {
    // An object store has no lock: recent.json is replaced only if no other publisher replaced it since it was read.
    for (let attempt = 1; ; attempt++) {
      const read = await origin.getVersion(path);
      const recent = recentSets(read.bytes);
      // Backfill can finish after a newer set. Keep the eight most recent
      // distinct input states in main's order, including a tip that reverts.
      const ordered = new Set();
      for (const revision of newer) {
        const mapped = await origin.get(`${base}/commits/${revision}.json`);
        if (mapped !== null) ordered.add(manifestId(JSON.parse(mapped.toString('utf8'))));
        if (ordered.size === 8) break;
      }
      ordered.add(id);
      for (const previous of recent) ordered.add(previous);
      await origin.put(`${base}/commits/${commit}.json`, Buffer.from(JSON.stringify(id)));
      if (await origin.replace(path, Buffer.from(JSON.stringify([...ordered].slice(0, 8))), read.version)) return;
      if (attempt === 5) throw new Error(`${path} changed under each of five attempts to replace it`);
    }
  });
}

function gitAt(tree, ...args) {
  const r = spawnSync('git', ['-C', tree, ...args], { encoding: 'utf8', maxBuffer: 32 << 20 });
  if (r.status !== 0) throw new Error(`git ${args[0]}: ${r.error?.message ?? r.stderr.trim()}`);
  return args.includes('-z') ? r.stdout : r.stdout.trim();
}

function cleanRevision(tree) {
  if (gitAt(tree, 'status', '--porcelain', '--untracked-files=normal')) throw new Error(`publish needs a clean producer checkout: ${tree}`);
  return gitAt(tree, 'rev-parse', 'HEAD');
}

function matchesRevision(manifest, tree) {
  return Object.values(manifest.products).every(product => !differs(product, tree)) && !!setMetadata({ manifest }, tree);
}

async function buildIn(tree, commit, triple) {
  if (tree === ROOT) return keep(triple);
  const env = { ...process.env, CARGO_TARGET_DIR: resolve(tree, 'target'), EXACT_ROOT: tree };
  for (const args of [['install', '--frozen-lockfile'], ['scripts/tools.mjs', 'keep', ...(triple === hostTriple() ? [] : ['--target', triple])]]) {
    const run = spawnSync(process.execPath, args, { cwd: tree, stdio: 'inherit', env });
    if (run.status !== 0) throw new Error(`bun ${args.join(' ')} failed for ${short(commit)}`);
  }
  const set = sets(process.env, triple).find(({ manifest }) => manifest.source === 'built' && manifest.commit === commit && manifest.triple === triple && matchesRevision(manifest, tree));
  if (!set) throw new Error(`keep produced no tool set for ${short(commit)}`);
  return set;
}

async function publishRevision(tree, origin, privateKey, triple, commit, newer = []) {
  const { streamPath } = await import('./origin.mjs');
  const stream = { channel: 'tools', compatibilityId: triple }, base = streamPath(stream);
  const checkRevision = () => {
    if (cleanRevision(tree) !== commit) throw new Error('producer checkout changed during publication');
  };
  checkRevision();
  const reused = await withPublication(origin, async () => {
    const exact = await origin.get(`${base}/commits/${commit}.json`);
    const recent = recentSets(await origin.get(`${base}/recent.json`));
    const candidates = new Set(exact === null ? recent : [manifestId(JSON.parse(exact.toString('utf8'))), ...recent]);
    const publicKey = createPublicKey(privateKey);
    for (const id of candidates) {
      const bytes = await origin.get(`${base}/manifests/${id}.json`);
      if (!bytes) throw new Error(`missing published tool manifest ${id}`);
      const manifest = readToolManifest(bytes, id, triple, publicKey);
      if (!matchesRevision(manifest, tree)) continue;
      checkRevision();
      await recordCommit(origin, stream, base, commit, id, newer);
      console.log(`tools: ${short(commit)} matches published set ${id}`);
      return true;
    }
    return false;
  });
  if (reused) return;
  const set = await buildIn(tree, commit, triple);
  if (set.manifest.commit !== commit) throw new Error('producer checkout changed during build');
  if (set.manifest.triple !== triple) throw new Error(`candidate set belongs to ${set.manifest.triple}, expected ${triple}`);
  runProducts(set, tree);
  checkRevision();
  const id = await withPublication(origin, () => publishToolSet(origin, set, privateKey, newer));
  console.log(`tools: published ${triple} set ${id} for ${short(commit)}`);
}

/** The origin a publisher writes: a directory, or an object store's S3 endpoint (`s3+https://<endpoint>/<bucket>`).
 * Readers fetch the store's public https URL instead, which is read-only here. */
async function openToolsOrigin(spec) {
  const { DirectoryOrigin, ObjectStoreOrigin } = await import('./origin.mjs');
  if (/^s3\+https?:\/\//.test(spec)) return new ObjectStoreOrigin(spec);
  if (/^[a-z][a-z\d+.-]*:\/\//i.test(spec)) throw new Error(`${spec}: publish to a directory or to a bucket's S3 endpoint, s3+https://<endpoint>/<bucket>; its public https URL is for readers`);
  return new DirectoryOrigin(spec);
}

/** Every publisher holds the producer key, so all run on the producer's Mac (D4.2). There they and the pruner of one
 * origin take turns through this lock, so a pruning pass never sees a set half-published. */
export async function withPublication(origin, fn, env = process.env) {
  const root = resolve(home(env), '.cache/exact/tools/.publish'), name = sha(origin.describe()).slice(0, 32);
  mkdirSync(resolve(root, name), { recursive: true });
  for (let waited = 0; ; waited += 1000) {
    let started = false;
    try { return await filesystemLock(root, `${name}/.lock`, () => { started = true; return fn(); }); }
    catch (error) {
      // The lock is taken without blocking; another holder is waited out for up to an hour.
      if (started || !/locked by another publisher/.test(error.message) || waited >= 3_600_000) throw error;
      if (waited === 0) console.error(`tools: waiting for another publisher or pruner of ${origin.describe()}`);
      await Bun.sleep(1000);
    }
  }
}

const DAY = 86_400_000;
const PRUNED = '.exact/tools/pruned.json';
// What a manifest (content-addressed) or a lookup at an object-store ETag names, kept across a watcher's passes.
const named = new Map();

/** `fn` over `items`, sixteen at a time. After a failure nothing more starts, and it rejects only once every call
 * started has finished, so no delete outlives the publication lock its caller holds. */
async function eachLimited(items, fn, limit = 16) {
  const results = [];
  let next = 0, failed = false;
  const settled = await Promise.allSettled(Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (!failed && next < items.length) {
      const i = next++;
      try { results[i] = await fn(items[i]); } catch (error) { failed = true; throw error; }
    }
  }));
  const failure = settled.find(({ status }) => status === 'rejected');
  if (failure) throw failure.reason;
  return results;
}

// Everything a tools origin holds. Anything else means it is shared, and a blob no tool manifest names may be another's.
const TOOL_FILE = /^\.exact\/(?:blobs\/[0-9a-f]{64}|tools\/pruned\.json|tools\/[a-z0-9_]+(?:-[a-z0-9_]+)+\/(?:manifests\/[0-9a-f]{64}\.json|commits\/[0-9a-f]{40}(?:[0-9a-f]{24})?\.json|recent\.json|\.lock))$/;

/**
 * One pruning pass (D4.2). What may go is a commit lookup older than the retention, a manifest older than it that no
 * recent.json and no lookup names, and a blob no manifest names, judged by everything present when the pass begins.
 * A pass deletes only what the previous pass, at least a day earlier, also found could go, lookups first, then
 * manifests, then blobs, and records the rest for the next. So anything a reader has just read a reference to stays a
 * day after the reference goes, and a pass that stops part way leaves nothing the next may take at once. The caller
 * holds `withPublication`, so no publisher writes during the pass.
 */
export async function pruneOrigin(origin, { now = Date.now(), retention = 90 * DAY } = {}) {
  const stamp = await origin.get(PRUNED);
  const last = stamp ? JSON.parse(stamp.toString('utf8')) : { at: -Infinity, condemned: [] };
  if (stamp && (!Number.isFinite(last.at) || !Array.isArray(last.condemned))) throw new Error(`${PRUNED} is not a pruning record`);
  if (now - last.at < DAY) return null;
  const files = await origin.files('.exact');
  const foreign = files.find(({ path }) => !TOOL_FILE.test(path));
  if (foreign) throw new Error(`${origin.describe()} holds ${foreign.path}: pruning deletes blobs no tool manifest names, so tool sets need an origin of their own`);
  const lookups = [], manifests = [], blobs = [], recents = [];
  for (const file of files) {
    let m;
    if ((m = /^\.exact\/blobs\/([0-9a-f]{64})$/.exec(file.path))) blobs.push({ ...file, digest: m[1] });
    else if ((m = /^\.exact\/tools\/([^/]+)\/manifests\/([0-9a-f]{64})\.json$/.exec(file.path))) manifests.push({ ...file, key: `${m[1]}/${m[2]}`, cache: file.path });
    else if ((m = /^\.exact\/tools\/([^/]+)\/commits\/[0-9a-f]+\.json$/.exec(file.path))) lookups.push({ ...file, triple: m[1], cache: file.version && `${file.path} ${file.version}` });
    else if ((m = /^\.exact\/tools\/([^/]+)\/recent\.json$/.exec(file.path))) recents.push({ ...file, triple: m[1] });
  }
  // Every read comes before the first delete: a file that cannot be read stops the pass.
  const names = (file, parse) => {
    const key = file.cache && JSON.stringify([origin.describe(), file.cache]);
    if (key && named.has(key)) return named.get(key);
    return origin.get(file.path).then(bytes => {
      if (bytes === null) throw new Error(`${file.path} disappeared during pruning`);
      const value = parse(JSON.parse(bytes.toString('utf8')));
      if (key) named.set(key, value);
      return value;
    });
  };
  const kept = new Set();
  for (const [i, ids] of (await eachLimited(recents, file => names(file, recentList))).entries())
    for (const id of ids) kept.add(`${recents[i].triple}/${id}`);
  for (const [i, id] of (await eachLimited(lookups, file => names(file, manifestId))).entries()) kept.add(`${lookups[i].triple}/${id}`);
  const digests = new Set((await eachLimited(manifests, file => names(file, ({ products }) => {
    const listed = products && typeof products === 'object' ? Object.values(products) : [];
    if (!listed.length || listed.some(product => !/^[0-9a-f]{64}$/.test(product?.sha256))) throw new Error(`${file.path} does not name its blobs`);
    return listed.map(({ sha256 }) => sha256);
  }))).flat());
  const groups = [
    lookups.filter(({ modified }) => now - modified > retention),
    manifests.filter(({ key, modified }) => !kept.has(key) && now - modified > retention),
    blobs.filter(({ digest }) => !digests.has(digest)),
  ];
  const condemned = new Set(last.condemned), counts = [];
  for (const group of groups) {
    const due = group.filter(({ path }) => condemned.has(path));
    await eachLimited(due, ({ path }) => origin.delete(path));
    counts.push(due.length);
  }
  const next = groups.flat().filter(({ path }) => !condemned.has(path)).map(({ path }) => path);
  await origin.put(PRUNED, Buffer.from(JSON.stringify({ at: now, condemned: next })));
  return { lookups: counts[0], manifests: counts[1], blobs: counts[2], condemned: next.length };
}

async function prune(origin) {
  const pruned = await withPublication(origin, () => pruneOrigin(origin));
  if (pruned) console.log(`tools: pruned ${pruned.lookups} commit lookups, ${pruned.manifests} manifests and ${pruned.blobs} blobs from ${origin.describe()}; ${pruned.condemned} more go at the next pass unless named again`);
  return pruned;
}

/** One poll of the private producer worktree. Persist skipped commits before
 * checking one out. A build interrupted after publication can reuse its signed set. */
export async function publishWatchedTip(tree, stateFile, tip, publishOne, retryAt, now = Date.now) {
  let state = existsSync(stateFile) ? JSON.parse(readFileSync(stateFile, 'utf8')) : { tip: null, pending: [] };
  const save = () => {
    writeFileSync(stateFile + '.tmp', JSON.stringify(state));
    renameSync(stateFile + '.tmp', stateFile);
  };
  if (tip !== state.tip) {
    const range = state.tip ? gitAt(tree, 'rev-list', '--first-parent', '--boundary', `${state.tip}..${tip}`).split('\n') : [tip];
    let prior = state.pending;
    if (state.tip && !range.includes('-' + state.tip)) {
      const history = new Set(gitAt(tree, 'rev-list', '--first-parent', tip).split('\n'));
      prior = prior.filter(commit => history.has(commit));
    }
    state = { tip, pending: [...new Set([tip, ...range.filter(c => c && !c.startsWith('-')), ...prior])] };
    save();
  }
  const readyAt = now();
  const commit = state.pending.find(c => (retryAt.get(c) ?? 0) <= readyAt);
  if (!commit) return null;
  if (gitAt(tree, 'rev-parse', '--abbrev-ref', 'HEAD') !== 'HEAD') throw new Error(`tools watch needs a detached worktree: ${tree}`);
  if (cleanRevision(tree) !== commit) gitAt(tree, 'switch', '--detach', commit);
  const newer = commit === tip ? [] : gitAt(tree, 'rev-list', '--first-parent', `${commit}..${tip}`).split('\n');
  try { await publishOne(commit, newer); }
  catch (error) {
    retryAt.set(commit, now() + 60_000);
    return { commit, error };
  }
  retryAt.delete(commit);
  state.pending = state.pending.filter(c => c !== commit);
  save();
  return { commit };
}

async function watchProducer(tree, origin, privateKey, triple) {
  if (existsSync(tree)) {
    if (realpathSync(tree) !== realpathSync(gitAt(tree, 'rev-parse', '--show-toplevel'))) throw new Error(`tools watch needs the root of a worktree: ${tree}`);
    if (gitAt(tree, 'rev-parse', '--path-format=absolute', '--git-common-dir') !== gitAt(ROOT, 'rev-parse', '--path-format=absolute', '--git-common-dir'))
      throw new Error(`${tree} is not a worktree of ${ROOT}`);
  } else {
    gitAt(ROOT, 'worktree', 'add', '--detach', tree, 'HEAD');
  }
  const admin = gitAt(tree, 'rev-parse', '--absolute-git-dir');
  if (admin === gitAt(ROOT, 'rev-parse', '--absolute-git-dir') || admin === gitAt(tree, 'rev-parse', '--path-format=absolute', '--git-common-dir'))
    throw new Error('tools watch needs its own linked worktree');
  if (gitAt(tree, 'rev-parse', '--abbrev-ref', 'HEAD') !== 'HEAD') throw new Error(`tools watch needs a detached worktree: ${tree}`);
  const key = sha(JSON.stringify([origin.describe(), triple]));
  const state = resolve(admin, `tools-${key}.json`), retryAt = new Map();
  for (;;) {
    try {
      const attempt = await filesystemLock(admin, 'tools-watch/.lock', async () => {
        gitAt(tree, 'fetch', '--quiet', 'origin', '+refs/heads/main:refs/remotes/origin/main');
        const tip = gitAt(tree, 'rev-parse', 'refs/remotes/origin/main');
        return publishWatchedTip(tree, state, tip, (commit, newer) => publishRevision(tree, origin, privateKey, triple, commit, newer), retryAt);
      });
      if (attempt?.error) console.error(`tools watch: ${short(attempt.commit)}: ${attempt.error.message}`);
      await prune(origin);
      if (attempt) continue;
    } catch (error) { console.error(`tools watch: ${error.message}`); }
    await Bun.sleep(60_000);
  }
}

async function publish(args) {
  const { values } = parseArgs({ args, options: { target: { type: 'string' }, origin: { type: 'string' }, key: { type: 'string' }, watch: { type: 'boolean' }, worktree: { type: 'string' } } });
  if (!values.origin || !values.key) throw new Error('publish needs --origin <directory or s3+https://endpoint/bucket> and --key <producer.pem>');
  if (values.worktree && !values.watch) throw new Error('--worktree belongs to publish --watch');
  const triple = values.target ?? hostTriple();
  if (hostTriple() !== 'aarch64-apple-darwin' || !buildsToolSet(triple)) throw new Error(`cannot publish a ${triple} tool set from ${hostTriple()}`);
  const origin = await openToolsOrigin(values.origin), privateKey = createPrivateKey(readFileSync(values.key));
  if (privateKey.asymmetricKeyType !== 'ed25519') throw new Error('the tools producer needs an Ed25519 private key');
  if (values.watch) {
    const tree = resolve(values.worktree ?? resolve(ROOT, '..', basename(ROOT) + '-tools-producer' + (triple === hostTriple() ? '' : '-' + triple)));
    await watchProducer(tree, origin, privateKey, triple);
  } else await publishRevision(ROOT, origin, privateKey, triple, cleanRevision(ROOT));
}

const USAGE = `usage: bun scripts/tools.mjs keep [--target <triple>]
       bun scripts/tools.mjs publish --origin <origin> --key <producer.pem> [--target <triple>] [--watch [--worktree <directory>]]
       bun scripts/tools.mjs prune --origin <origin>

keep  build this checkout's tool set (the Contract compiler, the web compiler, the
      filesystem helper and the web's four leaf modules) from its committed sources, and keep it in
      ~/.cache/exact/tools/<triple>/, where a checkout with the same input bytes
      takes it in place of building with Rust (LLP 1174). On Apple Silicon,
      --target x86_64-unknown-linux-gnu builds a Linux set with Zig for glibc 2.31 or later.
publish  sign and publish this revision’s tool set, or record its commit against a matching published set.
         --target x86_64-unknown-linux-gnu runs the Linux executables on expo-build-1000
         over SSH before the Mac signs the set. The verifier uses a clean, detached linked
         worktree at ~/projects/exact-tools-verifier on that machine.
         --watch follows origin/main in a dedicated detached worktree, publishing the tip first
         and filling skipped commits newest first. The default worktree is a sibling named
         <checkout>-tools-producer, suffixed with the triple for a cross build. An existing worktree must be clean and detached.
         It prunes the origin once a day.
         The origin is a directory, or a bucket's S3 endpoint, s3+https://<endpoint>/<bucket>, written with
         the token in EXACT_S3_ACCESS_KEY_ID and EXACT_S3_SECRET_ACCESS_KEY (EXACT_S3_REGION, default auto).
prune    delete what the origin keeps past 90 days: commit lookups, the manifests no lookup or recent
         set names, then the blobs no manifest names. At most once a day.`;

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [verb, ...args] = process.argv.slice(2);
  // Not awaited at the top level: this module is in an import cycle with filesystem.mjs, and with a top-level await
  // a dynamic import of a module in that cycle waits for this module's evaluation, so `keep` never finishes.
  if (verb === 'keep' || verb === 'publish' || verb === 'fetch' || verb === 'prune') {
    const run = async () => {
      if (verb === 'publish') return publish(args);
      if (verb === 'prune') {
        const { values } = parseArgs({ args, options: { origin: { type: 'string' } } });
        if (!values.origin) throw new Error('prune needs --origin <origin>');
        if (!await prune(await openToolsOrigin(values.origin))) console.log('tools: the origin was pruned less than a day ago');
        return;
      }
      if (verb === 'fetch') { if (!await fetchProduct(args[0])) process.exitCode = 1; return; }
      const { values } = parseArgs({ args, options: { target: { type: 'string' } } });
      return keep(values.target);
    };
    run().catch((error) => { console.error(`tools: ${error.message}`); process.exit(1); });
  } else {
    console.log(USAGE);
    process.exit(verb === '--help' || verb === '-h' ? 0 : 2);
  }
}
