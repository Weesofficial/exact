import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, renameSync, statSync, writeFileSync } from 'node:fs';
import { spawn, spawnSync } from '../host/apple/toolchain.mjs';
import { homedir } from 'node:os';
import { createHash } from 'node:crypto';
import { OFFLINE_MISSING, withHostDeployment } from './filesystem.mjs';
import { BUILD_SCRIPT_FAILED_LINE, buildScriptFailed, throwContractErrors } from './contract-diagnosis.mjs';
import { basename, delimiter, dirname, parse, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import process from 'node:process';
import { resolveAppleLLVM, writtenPath } from './paths.mjs';
export { writtenPath } from './paths.mjs';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));

/** Add rustup's tools when a non-interactive shell omitted them from PATH. */
export function cargoOnPath(env = process.env, home = homedir()) {
  const windows = process.platform === 'win32', separator = windows ? ';' : delimiter;
  const key = windows ? Object.keys(env).find(key => key.toLowerCase() === 'path') ?? 'PATH' : 'PATH';
  const dirs = (env[key] ?? '').split(separator).filter(Boolean);
  const names = windows ? ['cargo.exe', 'cargo'] : ['cargo'];
  const hasCargo = dir => names.some(name => Bun.which(resolve(dir, name)));
  if (dirs.some(hasCargo)) return true;
  const rustup = resolve(env.CARGO_HOME ?? resolve(home, '.cargo'), 'bin');
  if (!hasCargo(rustup)) return false;
  env[key] = [rustup, ...dirs].join(separator);
  return true;
}

/** What ships to an Apple device or an Android phone is optimized as one module: fat LTO
 * makes the stripped binary smaller than thin — 4.8% on Apple, no slower to boot, for 16 s
 * of a production build (LLP 1036.000 §8); 6.4% for Caltrain's Android library (16.6 →
 * 15.6 MB), whose release build takes about a minute longer. Said on the command line and
 * not in `[profile.release]`, which every developer tool builds with. Cargo's fingerprints
 * keep thin and fat apart: a target directory used both ways (a macOS and a Linux bake on a
 * Mac) recompiles, and never reuses the other's artifacts. */
export function wholeProgram(kind, profile) {
  return ['apple','ios','macos','tvos','android'].includes(kind) && profile === 'release' ? ['--config','profile.release.lto="fat"'] : [];
}

/** Every Cargo process Exact starts refuses implicit Hermes acquisition. */
export function cargoEnvironment(env = process.env) { return withHostDeployment({ ...env, HERMES_LEAN_SYS_OFFLINE: '1' }); }

/** The web artifacts' toolchain (LLP 1047 §6, §10): a pinned nightly builds
 * std for size, and a panic aborts without its message or location. The web
 * shows neither: wasm32-unknown-unknown has no panic output and the glue
 * reads no trap. Everything else builds with rust-toolchain.toml's stable. */
export const WEB_TOOLCHAIN = 'nightly-2026-08-21';
export const WEB_STD = ['-Zbuild-std=std,panic_abort', '-Zbuild-std-features=optimize_for_size'];
// Deprecation is stable's to judge (the hourly lane's clippy): the nightly
// deprecates names, like `fetch_update`, before stable has their successors.
export const WEB_RUSTFLAGS = ['-Zunstable-options', '-Cpanic=immediate-abort', '-Zlocation-detail=none', '-Adeprecated'];
export const WEB_SIZE = [...WEB_STD, ...WEB_RUSTFLAGS].join(' ');
/** Refuses a WEB_STD build run in `cwd` whose Cargo configuration names a lockfile. Cargo resolves std's own
 * workspace against a configured `resolver.lockfile-path` as well, not against std's Cargo.lock, so each of std's
 * dependencies that lockfile does not pin resolves afresh to its newest release, which need not compile as std's
 * (hashbrown 0.17.2 does not on WEB_TOOLCHAIN). The key takes one path for every workspace, so nothing gives std its
 * own while the author's is set. */
export function refuseStdLockfile(env, cwd, what) {
  const config = spawnSync('cargo', ['-Z', 'unstable-options', 'config', 'get', 'resolver.lockfile-path', '--color=never'], { cwd, env: { ...env, RUSTUP_TOOLCHAIN: WEB_TOOLCHAIN }, encoding: 'utf8' });
  if (config.status === 0) throw new Error(`${what}: Cargo's configuration names a lockfile (${config.stdout.trim()}), and a -Zbuild-std build resolves std's dependencies against it instead of std's own Cargo.lock, so they move to releases std need not compile with. Unset CARGO_RESOLVER_LOCKFILE_PATH, or remove resolver.lockfile-path from the Cargo configuration that sets it.`);
  if (!config.stderr?.trimEnd().endsWith('error: config value `resolver.lockfile-path` is not set')) throw new Error(`${what}: Cargo's configuration did not read: ${config.stderr || config.error?.message || `exit ${config.status}`}`);
}
/** The environment for a web build, refusing a machine without the toolchain
 * or its std sources (Cargo builds offline, so std's dependencies too). A
 * build that links wasm on a Mac also needs llvm-tools: this nightly's
 * `rust-lld` loads `libLLVM.dylib` from `rustlib/<host>/lib/`. `recheck`
 * probes std's sources despite a marker, which outlives them when Cargo's
 * cache is cleaned or std's lock changes under the same sysroot path. */
export function webToolchainEnv(env, { linksWasm = false, recheck = false } = {}) {
  const printed = spawnSync('rustc', ['--print', 'sysroot', '--print', 'host-tuple'], { env: { ...env, RUSTUP_TOOLCHAIN: WEB_TOOLCHAIN }, encoding: 'utf8' });
  const [sysroot, host = ''] = printed.status === 0 ? printed.stdout.trim().split('\n') : [];
  const needs = ['lib/rustlib/src/rust/library/Cargo.lock', ...(linksWasm && host.endsWith('-apple-darwin') ? [`lib/rustlib/${host}/lib/libLLVM.dylib`] : [])];
  if (!sysroot || !needs.every(path => existsSync(resolve(sysroot, path)))) throw new Error(
    `the web artifact builds with ${WEB_TOOLCHAIN}, its std sources and llvm-tools (LLP 1047):\n` +
    `  rustup toolchain install ${WEB_TOOLCHAIN} --profile minimal --component rust-src --component llvm-tools\n` +
    `  cargo +${WEB_TOOLCHAIN} fetch --manifest-path "$(rustc +${WEB_TOOLCHAIN} --print sysroot)/lib/rustlib/src/rust/library/Cargo.toml"`);
  // `-Zbuild-std` builds std offline, so std's own locked sources must be in
  // Cargo's cache. A successful preparation belongs to that cache and sysroot.
  const library = resolve(sysroot, 'lib/rustlib/src/rust/library');
  const home = (process.platform === 'win32' ? env.USERPROFILE : env.HOME) || homedir();
  const cargoHome = resolve(env.CARGO_HOME || resolve(home, '.cargo'));
  const marker = resolve(cargoHome, '.exact', 'web-std', createHash('sha256').update(library).digest('hex'));
  if (recheck || !existsSync(marker)) {
    const offline = spawnSync('cargo', ['metadata', '--offline', '--locked', '--format-version', '1', '--manifest-path', resolve(library, 'Cargo.toml')], { env: cargoEnvironment({ ...env, RUSTUP_TOOLCHAIN: WEB_TOOLCHAIN }), encoding: 'utf8', maxBuffer: 1 << 26 });
    let ready = offline.status === 0;
    if (!ready) {
      console.error(`${WEB_TOOLCHAIN}: std's sources are not fetched; fetching them once (cargo fetch --manifest-path …/library/Cargo.toml)`);
      ready = spawnSync('cargo', ['fetch', '--locked', '--manifest-path', resolve(library, 'Cargo.toml')], { env: cargoEnvironment({ ...env, RUSTUP_TOOLCHAIN: WEB_TOOLCHAIN }), stdio: ['ignore', 'inherit', 'inherit'] }).status === 0;
    }
    if (ready) {
      try {
        mkdirSync(dirname(marker), { recursive: true });
        writeFileSync(marker, '');
      } catch { /* a read-only Cargo home checks again next time */ }
    }
  }
  return cargoEnvironment({ ...env, RUSTUP_TOOLCHAIN: WEB_TOOLCHAIN, EXACT_WEB_SIZE: WEB_SIZE });
}

/** Cargo's unused-patch diagnostics for the patches every outside workspace must carry (LLP 1036.001 D2).
 * Match both package and canonical path; an author's patch with the same name still needs attention.
 * Cargo shares one help block across consecutive unused patches, so keep it if any of them is the author's. */
export function cargoDiagnosticFilter(write) {
  const real = path => { try { return realpathSync(path); } catch { return resolve(path); } };
  const required = new Set(Object.entries(Bun.TOML.parse(readFileSync(resolve(ROOT, 'Cargo.toml'), 'utf8')).patch?.['crates-io'] ?? {})
    .map(([name, spec]) => `${name} ${real(resolve(ROOT, spec.path))}`));
  const hint = [
    'help: Check that the patched package version and available features are compatible',
    '      with the dependency requirements. If the patch has a different version from',
    '      what is locked in the Cargo.lock file, run `cargo update` to use the new',
    '      version. This may also occur with an optional dependency that is not enabled.',
  ];
  let pending = '', patches = false, kept = false, help = 0;
  const line = text => {
    const plain = text.replace(/\x1b\[[0-9;]*m/g, '').replace(/\r?\n$/, '');
    const unused = /^warning: patch `(\S+) v\S+ \((.+)\)` was not used in the crate graph$/.exec(plain);
    if (unused) {
      patches = true; help = 0;
      if (required.has(`${unused[1]} ${real(unused[2])}`)) return;
      kept = true;
    } else if (patches && plain === hint[help]) {
      const keep = kept;
      if (++help === hint.length) { patches = false; kept = false; help = 0; }
      if (!keep) return;
    } else { patches = false; kept = false; help = 0; }
    write(text);
  };
  return {
    write(text) {
      pending += text;
      let end;
      while ((end = pending.indexOf('\n')) >= 0) {
        line(pending.slice(0, end + 1)); pending = pending.slice(end + 1);
      }
    },
    end() { if (pending) line(pending); pending = ''; },
  };
}

/** A child drains stderr while the synchronous bake waits, forwarding progress immediately. Stdout stays Cargo's
 * JSON. The relay inherits the build environment without loading another workspace's settings from .env. */
export function cargoDiagnosticsCommand(command, args, options) {
  return command === 'cargo' && options.stdio?.[2] === 'inherit'
    ? [process.execPath, ['--no-env-file', fileURLToPath(import.meta.url), ...args], options] : [command, args, options];
}

/** Run a build in the app's workspace. A recovery gets the failed Cargo output before diagnostics are reported. */
export function buildCommand(command, args, app, env, stderr = 'pipe', recover) {
  if (command === 'cargo') env = cargoEnvironment(env);
  const options = { cwd: app.workspace, env, stdio: ['ignore', 'pipe', stderr], encoding: 'utf8', maxBuffer: 128 * 1024 * 1024 };
  const run = () => spawnSync(...cargoDiagnosticsCommand(...windowsCargo(...androidCargo(...appleCargo(command, args, options)))));
  let result = run();
  // Cargo fetches locked sources once when an offline build needs them (LLP 1054 O2).
  if (command === 'cargo' && result.status !== 0 && OFFLINE_MISSING.test(result.stderr ?? '')) {
    console.error(`${app.name}: Cargo's sources are not all fetched; fetching the locked ones (cargo fetch --locked) and trying again`);
    const fetched = spawnSync('cargo', ['fetch', '--locked'], { cwd: app.workspace, env, stdio: ['ignore', 'inherit', 'inherit'] });
    if (fetched.status === 0) result = run();
  }
  if (result.error || (result.status !== 0 && !recover?.(result))) {
    if (command === 'cargo') throwContractErrors(app, args, result, ROOT);
    const said = args.filter((arg, i) => arg !== '--config' && args[i - 1] !== '--config').join(' ');
    const out = (result.stdout ?? '').split('\n').filter(line => !line.includes('"reason":')).join('\n').slice(-4000);
    throw new Error(`${command} ${said} failed: ${result.error?.message ?? result.stderr ?? `exit ${result.signal ?? result.status} (see diagnostics above)`}${out.trim() ? `\n${out}` : ''}`);
  }
  return result;
}

async function streamCargo(args) {
  const child = spawn('cargo', args, { stdio: ['ignore', 'inherit', 'pipe'] });
  const ended = new Promise((ok, fail) => { child.once('error', fail); child.once('close', (code, signal) => ok({ code, signal })); });
  const handlers = ['SIGINT', 'SIGTERM', 'SIGHUP'].map(signal => {
    const handler = () => child.kill(signal);
    process.on(signal, handler); return [signal, handler];
  });
  const filter = cargoDiagnosticFilter(text => process.stderr.write(text));
  // Whether a build script failed, which the caller cannot read from the stderr this streams (contract-diagnosis.mjs),
  // read from whole lines however the stream splits them
  let partial = '', failed = false;
  try {
    child.stderr.setEncoding('utf8');
    for await (const text of child.stderr) {
      filter.write(text);
      const lines = (partial + text).split('\n');
      partial = lines.pop();
      failed ||= lines.some(buildScriptFailed);
    }
    filter.end();
    failed ||= buildScriptFailed(partial);
    const { code, signal } = await ended;
    if (failed && (signal || code !== 0)) process.stdout.write(`${BUILD_SCRIPT_FAILED_LINE}\n`);
    for (const [signal, handler] of handlers) process.off(signal, handler);
    if (signal) process.kill(process.pid, signal); else process.exitCode = code;
  } finally { for (const [signal, handler] of handlers) process.off(signal, handler); }
}

if (import.meta.main) await streamCargo(process.argv.slice(2));

/** What `resolveApp` asked Cargo of an outside app's authored workspace (`cargo metadata --locked`, ~0.1 s), asked when a
 * build first reads `app.workspace` (LLP 1153 D2.1: a web verb never does), kept while the files Cargo reads for it are
 * as they were (`cargoInputs`): in this process, and for the next in the app's `.exact/cargo-check.json`. The workspace
 * itself is found from the files (`authoredWorkspace`), never by `cargo locate-project`. */
const outsideChecks = new Map();
/** The files whose size and time decide the answer: the app's crate manifests (`manifests`), a `Cargo.toml` above the
 * app, where a workspace could start; the workspace's manifest, lock and toolchain pin, and each manifest its `members`
 * name, a glob's too; Cargo's configuration, the workspace's, its parents' and `CARGO_HOME`'s; exact2's manifest and pin
 * (`outsideWorkspaceProblems` holds the workspace's to them); and each path package's manifest `cargo metadata` listed,
 * with each `Cargo.toml` above it, where the workspace it inherits from is. */
function cargoInputs(dir, manifests, workspace, packages) {
  dir = realpathSync(dir);
  const above = [], configs = [];
  for (let at = dirname(dir); at !== dirname(at); at = dirname(at)) above.push(resolve(at, 'Cargo.toml'));
  for (let at = workspace; ; at = dirname(at)) { configs.push(resolve(at, '.cargo/config.toml'), resolve(at, '.cargo/config')); if (at === dirname(at)) break; }
  const home = process.env.CARGO_HOME ?? resolve(homedir(), '.cargo');
  let members = [];
  try {
    members = (Bun.TOML.parse(readFileSync(resolve(workspace, 'Cargo.toml'), 'utf8')).workspace?.members ?? [])
      .flatMap(pattern => [...new Bun.Glob(`${pattern}/Cargo.toml`).scanSync({ cwd: workspace, absolute: true, onlyFiles: true })]).sort();
  } catch { /* an unreadable manifest is the signature's own '-' */ }
  const inherited = new Set();
  for (const manifest of packages) for (let at = dirname(dirname(manifest)); at !== dirname(at); at = dirname(at)) inherited.add(resolve(at, 'Cargo.toml'));
  return [...manifests, ...above, ...['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'].map(file => resolve(workspace, file)), `members ${members.join(' ')}`, ...members,
    ...configs, resolve(home, 'config.toml'), resolve(home, 'config'), resolve(ROOT, 'Cargo.toml'), resolve(ROOT, 'rust-toolchain.toml'), ...packages, ...[...inherited].sort()];
}
/** Each file's size and time, or that it is missing; a line that names no file (`members …`) as it is. */
const fileSignature = (paths) => paths.map(path => { if (path.startsWith('members ')) return path; try { const s = statSync(path); return `${s.size}:${s.mtimeMs}`; } catch { return '-'; } }).join('\n');
export function knownWorkspace(dir, outside, manifests) {
  const key = `${dir}\0${outside}`;
  try {
    const known = outsideChecks.get(key) ?? JSON.parse(readFileSync(resolve(dir, '.exact/cargo-check.json'), 'utf8'));
    if (known.key !== key || typeof known.workspace !== 'string' || !Array.isArray(known.packages)) return null;
    if (known.signature !== fileSignature(cargoInputs(dir, manifests, known.workspace, known.packages))) return null;
    outsideChecks.set(key, known);
    return known.workspace;
  } catch { return null; }
}
/** Remembers what `check` found for `workspace` (the path packages' manifests), unless a file it read may have changed
 * while it ran, when Cargo may have read either version: the inputs it was known to read (with the path packages the
 * last check found) differ before and after it, a path package's manifest is gone, or any input was written since it
 * started (a second's slack for the clock). */
export function rememberWorkspace(dir, outside, manifests, workspace, check) {
  const key = `${dir}\0${outside}`;
  let earlier = outsideChecks.get(key)?.packages;
  try { earlier ??= JSON.parse(readFileSync(resolve(dir, '.exact/cargo-check.json'), 'utf8')).packages; } catch { /* none yet */ }
  if (!Array.isArray(earlier)) earlier = [];
  const started = Date.now(), before = fileSignature(cargoInputs(dir, manifests, workspace, earlier)), packages = check();
  if (fileSignature(cargoInputs(dir, manifests, workspace, earlier)) !== before || !packages.every(path => existsSync(path))) return;
  const inputs = cargoInputs(dir, manifests, workspace, packages);
  if (inputs.some(path => { try { return statSync(path).mtimeMs >= started - 1000; } catch { return false; } })) return;
  const known = { key, workspace, packages, signature: fileSignature(inputs) };
  outsideChecks.set(key, known);
  try { mkdirSync(resolve(dir, '.exact'), { recursive: true }); const at = resolve(dir, `.exact/cargo-check.json.${process.pid}`); writeFileSync(at, JSON.stringify(known)); renameSync(at, resolve(dir, '.exact/cargo-check.json')); } catch { /* asked again next time */ }
}

/** Claims, for the app in `dir`, the crate names `<name>-*` in a target directory apps share (`CARGO_TARGET_DIR`), and
 * refuses them while another app's directory holds them. Cargo puts each crate's library and dep-info in the target
 * under the crate's name alone, and the Apple build claims a crate by its name, so two apps whose crates share names
 * would each read the other's build as its own changed inputs, and each be refused as busy while the other builds. An
 * app whose directory is gone has given its names up. */
export function claimTargetCrates(target, name, dir) {
  dir = realpathSync(dir);
  const record = resolve(target, '.exact-crates', name);
  let holder = null;
  try { holder = readFileSync(record, 'utf8').trim(); } catch { /* unclaimed */ }
  if (holder === dir) return;
  if (holder && existsSync(resolve(holder, 'app.contract')) && realpathSync(holder) !== dir) {
    throw new Error(`${target} (CARGO_TARGET_DIR) holds the crates ${name}-* of the app in ${holder}, and the app in ${dir} names its crates the same: each build would overwrite the other's. Give each app its own CARGO_TARGET_DIR, or unset it to build in each app's target/.`);
  }
  mkdirSync(dirname(record), { recursive: true });
  const at = `${record}.${process.pid}`;
  writeFileSync(at, `${dir}\n`);
  renameSync(at, record);
}

/** The generated native workspace of an app that authored none (LLP 1153 D1): under its `.exact/`, which is ignored. */
export const shellsDir = (dir) => resolve(dir, '.exact/shells');
/** The generated workspace of the app's GPU crates, which resolve apart from the host's (LLP 1153.003 D5.1). */
export const gpuShellsDir = (dir) => resolve(dir, '.exact/gpu');
/** What a crate beside app.json writes as `package.workspace` to join each generated workspace (LLP 1153.003 D1.1). */
export const MEMBER_OF = { host: '../.exact/shells', gpu: '../.exact/gpu' };
const readToml = (path) => { try { return Bun.TOML.parse(readFileSync(path, 'utf8')); } catch { return null; } };
/** The host crates an app writes beside app.json: each one only its host's build reads. */
export const HOST_CRATES = ['apple', 'ios', 'macos', 'linux', 'web', 'windows', 'android'];
/** The crates one level below app.json, each `{ dir, manifest, name, joins }`: `joins` is `host` or `gpu` for a crate
 * whose `package.workspace` names that generated workspace, else null. A hidden directory, `node_modules` and `target`
 * hold none of the app's crates. */
export function appCrates(dir) {
  let entries = [];
  try { entries = readdirSync(dir, { withFileTypes: true }); } catch { return []; }
  return entries.filter(entry => entry.isDirectory() && !entry.name.startsWith('.') && !['node_modules', 'target'].includes(entry.name))
    .map(entry => resolve(dir, entry.name)).filter(crate => existsSync(resolve(crate, 'Cargo.toml'))).sort()
    .map(crate => {
      const pkg = readToml(resolve(crate, 'Cargo.toml'))?.package;
      const declared = typeof pkg?.workspace === 'string' ? pkg.workspace.replace(/\/+$/, '') : null;
      const joins = Object.keys(MEMBER_OF).find(kind => declared === MEMBER_OF[kind]) ?? null;
      return { dir: crate, manifest: resolve(crate, 'Cargo.toml'), name: pkg?.name ?? null, joins };
    });
}
/** The directory of the package `name` that the app's host crates at `dir` build with, linked by path, which may be
 * another app's, as Unsaid links Hello's data crate (LLP 1153.003 D2), or null when none does: through a normal or
 * build dependency of that name or one renamed to it, given its own `path` or inheriting one from the crate's
 * workspace, found as Cargo finds it and read without a build's lock check; a test's dev-dependency is not what a
 * host builds. Two host crates linking different directories under that name are refused. */
export function linkedCrate(dir, name) {
  const found = new Set();
  for (const crate of appCrates(dir).filter(crate => HOST_CRATES.includes(basename(crate.dir)))) {
    const manifest = readToml(crate.manifest) ?? {};
    const tables = [manifest, ...Object.values(manifest.target ?? {})]
      .flatMap(table => [table.dependencies, table['build-dependencies']]);
    let workspace;
    for (const [key, dep] of tables.flatMap(table => Object.entries(table ?? {}))) {
      if (dep?.workspace === true) workspace ??= cargoWorkspace(crate.dir, manifest);
      const from = dep?.workspace === true ? workspace?.dependencies[key] : dep, base = dep?.workspace === true ? workspace?.root : crate.dir;
      if ((from?.package ?? key) === name && typeof from?.path === 'string') found.add(resolve(base, from.path));
    }
  }
  if (found.size > 1) throw new Error(`${dir}: its host crates link ${name} from ${[...found].join(' and ')}; link one directory`);
  return found.size ? [...found][0] : null;
}

/** The workspace of the crate at `crate` (its parsed `manifest`), `{ root, dependencies }`, as Cargo finds it: the
 * one `package.workspace` names, else the nearest directory with a `[workspace]`, the crate's own first; or null. */
function cargoWorkspace(crate, manifest) {
  const named = typeof manifest.package?.workspace === 'string' ? resolve(crate, manifest.package.workspace) : null;
  for (let at = named ?? crate; ; at = dirname(at)) {
    const workspace = readToml(resolve(at, 'Cargo.toml'))?.workspace;
    if (workspace) return { root: at, dependencies: workspace.dependencies ?? {} };
    if (named || dirname(at) === at) return null;
  }
}
/** The refusal of a crate beside app.json that joins neither generated workspace, with the line to add. */
export const notAMember = (crate) => `${crate.manifest}: a crate beside app.json joins the app's generated workspace. Add, under [package], workspace = "${MEMBER_OF.host}" (a GPU crate: workspace = "${MEMBER_OF.gpu}"). An app that writes its own host crates writes their workspace too, a Cargo.toml beside app.json (docs/reference.md, "An authored workspace").`;
/** The workspace the crates beside app.json name in `package.workspace` (LLP 1153.003 D1): an authored one; the
 * generated host workspace when they name only the generated ones (host builds use `.exact/shells`, GPU builds
 * `.exact/gpu`, so a GPU crate alone leaves the host crates generated, D1.2); or null when they name none. */
export function declaredWorkspace(dir, memberDirs) {
  const generated = [shellsDir(dir), gpuShellsDir(dir)];
  const declared = [...new Set(memberDirs.flatMap(member => {
    const path = resolve(member, 'Cargo.toml');
    const owner = existsSync(path) ? Bun.TOML.parse(readFileSync(path, 'utf8')).package?.workspace : undefined;
    if (owner === undefined) return [];
    const at = resolve(member, owner);
    return [generated.includes(at) ? at : realpathSync(resolve(realpathSync(member), owner))];
  }))];
  const authored = declared.filter(at => !generated.includes(at));
  if (authored.length > 1 || authored.length && authored.length < declared.length) throw new Error(`${dir}: app crates declare different Cargo workspaces: ${declared.join(', ')}${authored.length < declared.length ? `. An app's own crates join ${generated.map(at => relative(dir, at)).join(' or ')}, or all name the app's authored workspace` : ''}`);
  return authored[0] ?? (declared.length ? shellsDir(dir) : null);
}
/** Refuses a crate beside app.json that joins no generated workspace (LLP 1153.003 D1.1). */
export function refuseLoose(dir) {
  const loose = appCrates(dir).find(crate => !crate.joins);
  if (loose) throw new Error(notAMember(loose));
}
/** Whether the workspace at `root` owns the package at `path`, as Cargo reads it: a `members` glob names it, or a
 * member depends on it by a path under the root (Cargo's automatic membership), and `exclude` (a prefix or a glob)
 * does not name it. Read from the files alone. */
function owns(root, workspace, path) {
  const under = (p) => { const rel = relative(root, p).split(sep).join('/'); return rel && !rel.startsWith('..') ? rel : null; };
  const excluded = (rel) => (workspace.exclude ?? []).some(pattern => { const prefix = pattern.replace(/\/+$/, ''); return rel === prefix || rel.startsWith(prefix + '/') || new Bun.Glob(prefix).match(rel); });
  const rel = under(path);
  if (!rel || excluded(rel)) return false;
  if ((workspace.members ?? []).some(pattern => new Bun.Glob(pattern.replace(/\/+$/, '')).match(rel))) return true;
  // The members' path dependencies under the root, transitively, each a member unless excluded.
  const seen = new Set(), queue = (workspace.members ?? []).flatMap(pattern => [...new Bun.Glob(`${pattern.replace(/\/+$/, '')}/Cargo.toml`).scanSync({ cwd: root, absolute: true, onlyFiles: true })].map(dirname));
  while (queue.length) {
    const member = queue.shift();
    if (seen.has(member)) continue;
    seen.add(member);
    const manifest = readToml(resolve(member, 'Cargo.toml'));
    // Its three dependency tables, each target's three, and a dependency inherited from the workspace's table.
    const tables = [manifest, ...Object.values(manifest?.target ?? {})].flatMap(t => ['dependencies', 'dev-dependencies', 'build-dependencies'].map(k => t?.[k] ?? {}));
    for (const table of tables) {
      for (const [name, spec] of Object.entries(table)) {
        const dep = spec?.workspace === true ? { ...workspace.dependencies?.[name], from: root } : { ...spec, from: member };
        if (!dep?.path) continue;
        const at = resolve(dep.from, dep.path), depRel = under(at);
        if (!depRel || excluded(depRel)) continue;
        if (at === path) return true;
        queue.push(at);
      }
    }
  }
  return false;
}
/** The authored Cargo workspace an app builds in, read from the files alone (no `cargo locate-project`: a web verb runs
 * no Cargo, LLP 1153 D2.1), as Cargo would find it: the app's own `Cargo.toml` when it declares `[workspace]`; the
 * workspace a package names (`package.workspace`, the app's or a crate's beside app.json); else the nearest enclosing
 * workspace whose `members` own the app or one of its crates; else the app itself, a root of its own package or
 * crates. `null` when the app authored no Cargo manifest at all, or its crates join the generated workspaces
 * (LLP 1153.003 D1.1): its workspace is generated (scripts/app-shells.mjs). An enclosing workspace that does not
 * list the app (another repository the app sits in) is not the app's. */
export function authoredWorkspace(dir) {
  dir = realpathSync(dir);
  const own = readToml(resolve(dir, 'Cargo.toml'));
  if (own?.workspace !== undefined) return dir;
  if (own?.package?.workspace) return resolve(dir, own.package.workspace);
  const listed = appCrates(dir);
  if (!own && listed.some(crate => crate.joins)) return null;
  const crates = listed.map(crate => crate.dir);
  for (const crate of crates) { const declared = readToml(resolve(crate, 'Cargo.toml'))?.package?.workspace; if (declared) return resolve(crate, declared); }
  if (!own && !crates.length) return null;
  for (let at = dirname(dir); at !== dirname(at); at = dirname(at)) {
    const workspace = readToml(resolve(at, 'Cargo.toml'))?.workspace;
    if (workspace && [dir, ...crates].some(path => owns(at, workspace, path))) return at;
  }
  return dir;
}

/** The Cargo configuration files a build in `cwd` reads, lowest precedence first: `$CARGO_HOME`'s, then each `.cargo/`
 * from the root down to `cwd`, `config` before `config.toml` in each
 * (https://doc.rust-lang.org/cargo/reference/config.html#hierarchical-structure). Each `{ path, configuration }`;
 * an invalid one is refused, saying it could not `purpose`. */
function cargoConfigurations(cwd, env, purpose, includes = false) {
  const directories = [];
  for (let at = resolve(cwd); ; at = dirname(at)) {
    directories.push(at);
    if (at === dirname(at)) break;
  }
  const home = env.CARGO_HOME ?? resolve(homedir(), '.cargo');
  function read(path, stack) {
    const real = realpathSync(path);
    if (stack.includes(real)) throw new Error(`Cargo configuration includes itself: ${path}`);
    let configuration;
    try { configuration = Bun.TOML.parse(readFileSync(path, 'utf8')); }
    catch { throw new Error(`Cannot ${purpose} because Cargo configuration ${path} is unreadable or invalid. Fix its TOML before building.`); }
    const included = includes ? (configuration.include ?? []).flatMap(item => {
      const file = resolve(dirname(path), typeof item === 'string' ? item : item.path);
      return item.optional && !existsSync(file) ? [] : read(file, [...stack, real]);
    }) : [];
    return [...included, { path, configuration }];
  }
  return [...new Set([home, ...directories.reverse().map(at => resolve(at, '.cargo'))])].flatMap(directory => {
    const path = ['config', 'config.toml'].map(name => resolve(directory, name)).find(existsSync);
    return path ? read(path, []) : [];
  });
}

/** The environment Cargo gives build scripts, including its config's [env] table. */
export function cargoBuildEnv(cwd, env) {
  const entries = new Map();
  for (const {path, configuration} of cargoConfigurations(cwd, env, 'read the build environment', true)) {
    for (const [name, entry] of Object.entries(configuration.env ?? {})) {
      const previous = entries.get(name);
      entries.set(name, typeof entry === 'string' ? {value:entry, path}
        : {...previous, ...entry, path:entry.value === undefined ? previous?.path : path});
    }
  }
  const result = {...env};
  for (const [name, {value, force, relative, path}] of entries) {
    if (force || result[name] === undefined) {
      result[name] = relative ? resolve(dirname(path), '..', value) : value;
    }
  }
  return result;
}

/** `path` as the system reaches it, or null when a part of it cannot be read. Windows collapses a `..` before it
 * opens a path, as `path.resolve` does; POSIX follows each link before a later `..`, which `path.resolve`, and Bun's
 * `realpathSync.native`, collapse first, so there a path with `..` is followed part by part, split at `/` alone. Bun
 * 1.4.2's `realpathSync` cannot read a POSIX name that holds a backslash, which the system and Node read, so such a
 * path gives null here and its root is remapped only as written. */
export function physicalPath(path) {
  const written = writtenPath(path), { root } = parse(written);
  const parts = written.slice(root.length).split(/\/+/).filter(part => part && part !== '.');
  try {
    if (process.platform === 'win32' || !parts.includes('..')) return realpathSync.native(resolve(written));
    let at = realpathSync.native(root);
    for (const part of parts) at = part === '..' ? dirname(at) : realpathSync.native(resolve(at, part));
    return at;
  } catch { return null; }
}

/** The `--config` that gives `target` the rustflags `flags` beside those its Cargo configuration gives it. A TOML array
 * keeps an argument with a space whole, and Cargo appends it to a configured array. Cargo refuses to merge an array
 * into a configured string ("expected string, but found array"), so over a string the flags are one string, the
 * configured flags first, which replaces it; a flag with a space cannot join one. */
export function targetRustflags(target, flags, { cwd = process.cwd(), env = process.env } = {}) {
  const configured = cargoConfigurations(cwd, env, `pass ${target}'s rustflags`).findLast(({ configuration }) => configuration.target?.[target]?.rustflags !== undefined);
  const value = configured?.configuration.target[target].rustflags;
  if (typeof value !== 'string') return ['--config', `target.${target}.rustflags=${JSON.stringify(flags)}`];
  const spaced = flags.find(flag => /\s/.test(flag));
  if (spaced) throw new Error(`${configured.path}: [target.${target}] rustflags is a string, which Cargo splits at whitespace, so the build cannot add ${spaced} to it; write it as an array, rustflags = ${JSON.stringify(value.trim().split(/\s+/).filter(Boolean))}`);
  return ['--config', `target.${target}.rustflags=${JSON.stringify([value.trim(), ...flags].filter(Boolean).join(' '))}`];
}

/** Make Apple's deployment environment part of every target unit's Cargo hash. Add to each existing flags source
 * so Cargo keeps choosing and merging flags itself; introducing a target table would hide `build.rustflags`. */
export function appleCargo(command, arguments_, options = {}, platform = process.platform) {
  const separator = arguments_.indexOf('--'), at = separator < 0 ? arguments_.length : separator;
  const cargoArgs = arguments_.slice(0, at);
  const targets = cargoArgs.flatMap((arg, index) => arg === '--target' && index + 1 < at ? [cargoArgs[index + 1]]
    : arg.startsWith('--target=') ? [arg.slice('--target='.length)] : []);
  const apple = command === 'cargo' && (targets.some(value => value.includes('-apple-')) ||
    !targets.length && platform === 'darwin' && ['build', 'rustc', 'check', 'test', 'clippy'].includes(cargoArgs[0]));
  if (!apple) return [command, arguments_, options];
  const environment = { ...(options.env ?? process.env) };
  // The diagnostics relay starts in the workspace, and Cargo runs build scripts in their packages.
  if (platform === 'linux') resolveAppleLLVM(environment);
  // LIBSQLITE3_FLAGS is global to a Cargo invocation. Recompute it for each
  // destination, including a nested Mac bake after an iOS compile.
  const sqliteFlags = ['-DSQLITE_ENABLE_LOCKING_STYLE=0', '-Dfstatfs=exact_sqlite_fstatfs'];
  const flags = (environment.LIBSQLITE3_FLAGS ?? '').split(/\s+/).filter(flag => flag && !sqliteFlags.includes(flag));
  if (targets.some(target => /-apple-(ios|tvos|watchos)(?:-|$)/.test(target))) flags.push(...sqliteFlags);
  if (flags.length) environment.LIBSQLITE3_FLAGS = flags.join(' ');
  else delete environment.LIBSQLITE3_FLAGS;
  // No SDKROOT, whatever the caller inherited: rustc and cc-rs ask xcrun for each target's own SDK. One left here
  // reaches the build scripts' C and C++ compiles for the Mac too, where cc-rs passes no -isysroot and clang takes
  // SDKROOT: an iOS SDK there fails `-Werror` (aws-lc-sys's probes) on -Wincompatible-sysroot.
  delete environment.SDKROOT;
  const sources = new Map(), configuredEnvironment = new Map();
  for (const { path, configuration } of cargoConfigurations(options.cwd ?? process.cwd(), environment, 'track Apple deployment targets')) {
    if (configuration.build?.rustflags !== undefined) sources.set('build.rustflags', configuration.build.rustflags);
    for (const [selector, target] of Object.entries(configuration.target ?? {})) {
      if (target.rustflags !== undefined) sources.set(`target.${JSON.stringify(selector)}.rustflags`, target.rustflags);
    }
    for (const [name, value] of Object.entries(configuration.env ?? {})) {
      const previous = configuredEnvironment.get(name);
      configuredEnvironment.set(name, typeof value === 'string' ? { value, path, table: false } : { ...previous, ...value, path, table: true });
    }
  }
  const minimums = ['MACOSX_DEPLOYMENT_TARGET', 'IPHONEOS_DEPLOYMENT_TARGET', 'TVOS_DEPLOYMENT_TARGET', 'WATCHOS_DEPLOYMENT_TARGET'];
  const values = minimums.map(name => {
    const setting = configuredEnvironment.get(name);
    if (!setting || environment[name] !== undefined && !setting.force) return environment[name] ?? '';
    return setting.relative ? resolve(dirname(dirname(setting.path)), setting.value) : setting.value;
  });
  const prefix = '--cfg=exact_apple_deployment_targets=';
  const flag = prefix + JSON.stringify(values.join(':'));
  const flagVariable = name => ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS'].includes(name) || /^CARGO_TARGET_.+_RUSTFLAGS$/.test(name);
  const append = (value, name) => {
    const separator = name === 'CARGO_ENCODED_RUSTFLAGS' ? '\x1f' : ' ';
    const flags = (separator === ' ' ? value.trim().split(/\s+/) : value.split(separator)).filter(value => value && !value.startsWith(prefix));
    return [...flags, flag].join(separator);
  };
  const configurationArgs = [];
  const set = (key, value) => configurationArgs.push('--config', `${key}=${JSON.stringify(value)}`);
  for (const name of Object.keys(environment).filter(flagVariable)) environment[name] = append(environment[name], name);
  for (const [name, setting] of configuredEnvironment) {
    if (flagVariable(name)) set(`env.${name}${setting.table ? '.value' : ''}`, append(setting.value, name));
  }
  if (!sources.has('build.rustflags')) sources.set('build.rustflags', []);
  for (const [key, flags] of sources) {
    const selector = key.startsWith('target.') ? JSON.parse(key.slice(7, -10)) : null;
    const variable = selector === null ? 'CARGO_BUILD_RUSTFLAGS' : /^[\w-]+$/.test(selector) ? `CARGO_TARGET_${selector.toUpperCase().replaceAll('-', '_')}_RUSTFLAGS` : null;
    // Keep the config source for variables in [env]: Cargo exports them after resolving its own flags
    if (variable && environment[variable] !== undefined) continue;
    if (typeof flags === 'string') set(key, append(flags, 'RUSTFLAGS'));
    else if (Array.isArray(flags) && flags.every(value => typeof value === 'string')) set(key, [flag]);
    else throw new Error(`Cannot track Apple deployment targets because Cargo ${key} is not a string or string array. Fix its configuration before building.`);
  }
  return [command, [...cargoArgs, ...configurationArgs, ...arguments_.slice(at)], { ...options, env: environment }];
}

/** The link argument that aligns an Android library's LOAD segments to 16 KB, which a device with 16 KB pages needs
 * to run it outside page-size compatibility mode (https://developer.android.com/guide/practices/page-sizes); NDKs
 * before r28 align to 4 KB. */
export const ANDROID_PAGE_SIZE = '-Clink-arg=-Wl,-z,max-page-size=16384';

/** C++ exception support for C++ that a build script compiles (`CXXSTDLIB_aarch64_linux_android`, `androidToolchainEnv`):
 * the NDK's libc++_static.a leaves `__cxa_throw` and the `std` exceptions' typeinfo to libc++abi.a, and a shared library
 * links with them undefined, so the device refuses to load it. An archive, so a library without C++ takes nothing. */
const ANDROID_CXXABI = '-Clink-arg=-lc++abi';

/** A Cargo run for an Android target with ANDROID_PAGE_SIZE and ANDROID_CXXABI added to every rustflags source
 * it may use, and none made: CARGO_ENCODED_RUSTFLAGS or RUSTFLAGS when set, the target's own variable when set, and `build.rustflags`
 * through `--config`, which Cargo joins with the configuration's array and CARGO_BUILD_RUSTFLAGS. A new target source
 * would displace `build.rustflags` (a game's `-fp-contract=off`), and a variable would reach the host Cargo runs that
 * build scripts start, whose linker refuses the argument. Other runs pass through. */
export function androidCargo(command, arguments_, options = {}) {
  const target = arguments_.find((value, index) => value.startsWith('--target=') || arguments_[index - 1] === '--target')?.replace(/^--target=/, '');
  if (command !== 'cargo' || !target?.endsWith('-linux-android')) return [command, arguments_, options];
  const environment = { ...(options.env ?? process.env) };
  const add = (value, separator) => [value, ...[ANDROID_PAGE_SIZE, ANDROID_CXXABI].filter((flag) => !value.split(separator).includes(flag))].filter(Boolean).join(separator);
  if (environment.CARGO_ENCODED_RUSTFLAGS !== undefined) environment.CARGO_ENCODED_RUSTFLAGS = add(environment.CARGO_ENCODED_RUSTFLAGS, '\x1f');
  else if (environment.RUSTFLAGS !== undefined) environment.RUSTFLAGS = add(environment.RUSTFLAGS.trim(), ' ');
  const own = `CARGO_TARGET_${target.toUpperCase().replaceAll('-', '_')}_RUSTFLAGS`;
  if (environment[own] !== undefined) environment[own] = add(environment[own].trim(), ' ');
  const separator = arguments_.indexOf('--'), at = separator < 0 ? arguments_.length : separator;
  return [command, [...arguments_.slice(0, at), '--config', `build.rustflags=${JSON.stringify([ANDROID_PAGE_SIZE, ANDROID_CXXABI])}`, ...arguments_.slice(at)], { ...options, env: environment }];
}

/** Statically link the MSVC C/C++ runtime into Windows release binaries that do not link Hermes
 * (`expo/exact#2192`), so the executable runs without the Visual C++ Redistributable DLLs. */
export const WINDOWS_STATIC_CRT = '-Ctarget-feature=+crt-static';

const splitEnvSpaceFlags = value => String(value).split(' ').map(token => token.trim()).filter(Boolean);
const splitConfigSpaceFlags = value => String(value).trim().split(/[ \t\r\n]+/).filter(Boolean);
const splitEncodedFlags = value => value === '' ? [] : String(value).split('\x1f');
const envKeys = (environment, upper) => Object.keys(environment).filter(key => key.toUpperCase() === upper);
const envEntry = (environment, upper) => {
  const keys = envKeys(environment, upper);
  const key = keys.find(candidate => candidate === upper) ?? keys[0];
  return key === undefined ? null : { key, value: environment[key] };
};
const flagTokens = (flags, { encoded = false, fromConfig = false } = {}) => {
  if (typeof flags === 'string') return encoded ? splitEncodedFlags(flags) : fromConfig ? splitConfigSpaceFlags(flags) : splitEnvSpaceFlags(flags);
  return Array.isArray(flags) ? flags : [];
};
const mergeFlagSource = (previous, next) => Array.isArray(previous) && Array.isArray(next) ? [...previous, ...next] : next;
const hasCrtStaticFlag = (tokens, sign) => {
  const wanted = `${sign}crt-static`;
  const featureList = value => /^target[-_]feature=(.+)$/.exec(value)?.[1] ?? null;
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i].trim();
    let list = null;
    if (token.startsWith('-C') && token.length > 2) list = featureList(token.slice(2));
    else if (token.startsWith('--codegen=')) list = featureList(token.slice('--codegen='.length));
    else if ((token === '-C' || token === '--codegen') && i + 1 < tokens.length) list = featureList(tokens[++i].trim());
    if (list && list.split(',').includes(wanted)) return true;
  }
  return false;
};

const targetCfgCache = new Map();
function targetCfgFacts(target) {
  if (targetCfgCache.has(target)) return targetCfgCache.get(target);
  const rawArch = target.split('-')[0], arch = rawArch === 'i686' ? 'x86' : rawArch;
  const fallback = {
    booleans: new Set(['windows']),
    values: new Map([
      ['target_os', new Set(['windows'])], ['target_env', new Set(['msvc'])],
      ['target_family', new Set(['windows'])], ['target_vendor', new Set(['pc'])],
      ['target_arch', new Set([arch])], ['target_pointer_width', new Set([arch === 'x86' ? '32' : '64'])],
      ['target_endian', new Set(['little'])],
    ]),
    knownKeys: new Set(['windows', 'unix', 'target_os', 'target_env', 'target_family', 'target_vendor', 'target_arch', 'target_pointer_width', 'target_endian']),
  };
  const probe = spawnSync('rustc', ['--target', target, '--print', 'cfg'], { encoding: 'utf8' });
  if (probe.status !== 0 || !probe.stdout.trim()) { targetCfgCache.set(target, fallback); return fallback; }
  const booleans = new Set(), values = new Map();
  for (const line of probe.stdout.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const eq = trimmed.indexOf('=');
    if (eq < 0) booleans.add(trimmed);
    else {
      const k = trimmed.slice(0, eq), v = trimmed.slice(eq + 1).replace(/^"|"$/g, '');
      if (!values.has(k)) values.set(k, new Set());
      values.get(k).add(v);
    }
  }
  const facts = { booleans, values, knownKeys: new Set([...fallback.knownKeys, 'target_feature', ...booleans, ...values.keys()]) };
  targetCfgCache.set(target, facts);
  return facts;
}

/** Evaluate a Cargo `target.'cfg(...)'` selector against `rustc --target <target> --print cfg`.
 * Returns `true` (matches), `false` (does not match), or `null` (unknown predicate). */
function evaluateWindowsMsvcCfg(selector, target) {
  if (!selector.startsWith('cfg(') || !selector.endsWith(')')) return false;
  const { booleans, values, knownKeys } = targetCfgFacts(target);
  const body = selector.slice(4, -1).trim();
  let at = 0;
  const skip = () => { while (at < body.length && /\s/.test(body[at])) at++; };
  const parseExpr = () => {
    skip();
    const ident = /^[A-Za-z_][A-Za-z0-9_]*/.exec(body.slice(at))?.[0];
    if (!ident) return null;
    at += ident.length; skip();
    if (body[at] === '(') {
      at++;
      const items = [];
      for (;;) {
        skip();
        if (at >= body.length) return null;
        if (body[at] === ')') { at++; break; }
        items.push(parseExpr());
        skip();
        if (body[at] === ',') { at++; continue; }
        if (body[at] === ')') { at++; break; }
        return null;
      }
      if (ident === 'not') return items.length === 1 && items[0] !== null ? !items[0] : null;
      if (ident === 'all') return items.includes(false) ? false : items.includes(null) ? null : true;
      if (ident === 'any') return items.includes(true) ? true : items.includes(null) ? null : false;
      return null;
    }
    if (body[at] === '=') {
      at++; skip();
      if (body[at] !== '"') return null;
      const end = body.indexOf('"', at + 1);
      if (end < 0) return null;
      const value = body.slice(at + 1, end);
      at = end + 1;
      if (ident === 'target_feature' && value === 'crt-static') return null;
      return knownKeys.has(ident) ? (values.get(ident)?.has(value) ?? false) : null;
    }
    return knownKeys.has(ident) ? booleans.has(ident) : null;
  };
  const result = parseExpr();
  skip();
  return at === body.length ? result : null;
}

function collectWindowsCargoConfig(cwd, environment, cargoArgs, targets) {
  const sources = new Map();
  const ingest = configuration => {
    if (configuration.build?.rustflags !== undefined) {
      sources.set('build.rustflags', mergeFlagSource(sources.get('build.rustflags'), configuration.build.rustflags));
    }
    for (const [selector, target] of Object.entries(configuration.target ?? {})) {
      if (target?.rustflags === undefined) continue;
      if (targets.includes(selector) || targets.some(t => evaluateWindowsMsvcCfg(selector, t) !== false)) {
        const key = `target.${JSON.stringify(selector)}.rustflags`;
        sources.set(key, mergeFlagSource(sources.get(key), target.rustflags));
      }
    }
  };
  for (const { configuration } of cargoConfigurations(cwd, environment, 'configure Windows CRT', true)) ingest(configuration);
  for (let i = 0; i < cargoArgs.length; i++) {
    const arg = cargoArgs[i];
    const spec = arg === '--config' ? cargoArgs[++i] : arg.startsWith('--config=') ? arg.slice('--config='.length) : null;
    if (!spec) continue;
    try {
      const parsed = spec.includes('=') ? Bun.TOML.parse(spec) : existsSync(resolve(cwd, spec)) ? Bun.TOML.parse(readFileSync(resolve(cwd, spec), 'utf8')) : null;
      if (parsed) ingest(parsed);
    } catch {}
  }
  return sources;
}

function checkWindowsCrtConflict(mode, tokens, source) {
  if (mode === 'static' && hasCrtStaticFlag(tokens, '-')) {
    throw new Error(`Windows static-CRT release conflicts with -crt-static in ${source}; remove -crt-static to build a standalone executable.`);
  }
  if (mode === 'dynamic' && hasCrtStaticFlag(tokens, '+')) {
    throw new Error(`Windows Hermes build requires dynamic MSVC CRT, which conflicts with +crt-static in ${source}; remove +crt-static when building this app.`);
  }
}

const HERMES_TREE_LINES = [
  /^exact-js\s/,
  /^hermes-lean-sys\s.*\[(?:[^\]]*,)?(?:link|link-lean)(?:,[^\]]*)?\]/,
  /^ibex2\s.*\[(?:[^\]]*,)?bindings(?:,[^\]]*)?\]/,
];

/** Ask Cargo's own resolver whether a package's Windows MSVC target runtime dependency tree links Hermes
 * (`exact-js`, `hermes-lean-sys` with `link`/`link-lean`, or `ibex2` with `bindings`). Uses `cargo tree`
 * under the proposed static-CRT flags so resolver 1/2/3, platform cfgs, and `cfg(target_feature = "crt-static")`
 * match the actual compile. */
export function packageLinksWindowsHermes(pkgName, cwd, target, env, reproFlags = []) {
  const treeArgs = ['tree', ...reproFlags, '-p', pkgName, '--target', target, '-e', 'normal,no-proc-macro', '--prefix', 'none', '-f', '{p} [{f}]'];
  const probeEnv = cargoEnvironment({ ...env, EXACT_WINDOWS_CRT: 'probe-static' });
  const run = () => spawnSync(...windowsCargo('cargo', treeArgs, { cwd, env: probeEnv, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 }));
  let result = run();
  if (result.status !== 0 && OFFLINE_MISSING.test(result.stderr ?? '')) {
    const fetched = spawnSync('cargo', ['fetch', '--locked'], { cwd, env: probeEnv, stdio: ['ignore', 'inherit', 'inherit'] });
    if (fetched.status === 0) result = run();
  }
  if (result.error || result.status !== 0) {
    throw new Error(`cargo tree -p ${pkgName} --target ${target} failed: ${result.error?.message ?? result.stderr ?? `exit ${result.status}`}`);
  }
  return result.stdout.split(/\r?\n/).some(line => HERMES_TREE_LINES.some(pattern => pattern.test(line)));
}

/** Decide the Windows MSVC CRT mode (`'static'`, `'dynamic'`, or `null`) for `buildBake`.
 * Release builds without Hermes link the CRT statically; Hermes builds keep the dynamic CRT and refuse
 * conflicting `+crt-static` flags. Non-release builds return `null` unless user flags enable `+crt-static`. */
export function windowsCrtMode(platform, target, profile, units, env, reproFlagsOf) {
  if (platform !== 'windows' || !target?.endsWith('-windows-msvc')) return null;
  const release = (profile ?? 'release') === 'release';
  if (!release) {
    const hasStatic = units.some(({ cwd }) => {
      const sources = collectWindowsCargoConfig(cwd, env, [], [target]);
      const targetVar = `CARGO_TARGET_${target.toUpperCase().replaceAll('-', '_')}_RUSTFLAGS`;
      const envHasStatic = ['CARGO_ENCODED_RUSTFLAGS', 'RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', targetVar].some(upper => {
        const entry = envEntry(env, upper);
        return entry && hasCrtStaticFlag(flagTokens(entry.value, { encoded: upper === 'CARGO_ENCODED_RUSTFLAGS' }), '+');
      });
      const srcStatic = [...sources.values()].some(flags => hasCrtStaticFlag(flagTokens(flags, { fromConfig: true }), '+'));
      return envHasStatic || srcStatic;
    });
    if (!hasStatic) return null;
  }
  const linksHermes = units.some(({ name, cwd }) => packageLinksWindowsHermes(name, cwd, target, env, reproFlagsOf(cwd)));
  if (linksHermes) return 'dynamic';
  return release ? 'static' : null;
}

/** Fingerprint fields for Windows CRT selection and effective Windows rustflags (`scripts/app.mjs` receipt). */
export function windowsFlagFingerprint(platform, target, env, workspaces) {
  if (platform !== 'windows') return {};
  const dirs = Array.isArray(workspaces) ? [...new Set(workspaces)] : [workspaces];
  const targetVar = `CARGO_TARGET_${target.toUpperCase().replaceAll('-', '_')}_RUSTFLAGS`;
  const envFlags = Object.fromEntries(['CARGO_ENCODED_RUSTFLAGS', 'RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', targetVar]
    .map(upper => [upper, envEntry(env, upper)?.value ?? null]).filter(([, value]) => value !== null));
  const configFlags = Object.fromEntries(dirs.sort().map((cwd, index) => {
    const sources = collectWindowsCargoConfig(cwd, env, [], [target]);
    return [dirs.length === 1 ? 'workspace' : `workspace-${index}`, Object.fromEntries([...sources.entries()].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0))];
  }).filter(([, entries]) => Object.keys(entries).length));
  return {
    ...(env.EXACT_WINDOWS_CRT ? { EXACT_WINDOWS_CRT: env.EXACT_WINDOWS_CRT } : {}),
    ...(Object.keys(envFlags).length || Object.keys(configFlags).length
      ? { windowsRustflags: { env: envFlags, config: configFlags } } : {}),
  };
}

/** Apply `EXACT_WINDOWS_CRT` (`'static'`, `'dynamic'`, or `'probe-static'`) to a Windows MSVC Cargo
 * invocation, preserving Cargo's rustflags precedence, argument boundaries, and fallthrough from
 * empty target tables to `build.rustflags` (such as a game's `-fp-contract=off`). */
export function windowsCargo(command, arguments_, options = {}) {
  const separator = arguments_.indexOf('--'), at = separator < 0 ? arguments_.length : separator;
  const cargoArgs = arguments_.slice(0, at);
  const targets = cargoArgs.flatMap((arg, index) => arg === '--target' && index + 1 < at ? [cargoArgs[index + 1]]
    : arg.startsWith('--target=') ? [arg.slice('--target='.length)] : []);
  const environment = { ...(options.env ?? process.env) };
  const mode = envEntry(environment, 'EXACT_WINDOWS_CRT')?.value;
  const allowed = mode === 'probe-static' ? ['build', 'rustc', 'check', 'test', 'clippy', 'tree'] : ['build', 'rustc', 'check', 'test', 'clippy'];
  if (command !== 'cargo' || !['static', 'dynamic', 'probe-static'].includes(mode)
    || !allowed.includes(cargoArgs[0])
    || !targets.length || !targets.every(value => value.endsWith('-windows-msvc'))) {
    return [command, arguments_, options];
  }
  const cwd = options.cwd ?? process.cwd();
  const sources = collectWindowsCargoConfig(cwd, environment, cargoArgs, targets);
  const appendTokens = (tokens, delimiter) => (tokens.includes(WINDOWS_STATIC_CRT) ? tokens : [...tokens, WINDOWS_STATIC_CRT]).join(delimiter);
  const configurationArgs = [];
  const set = (key, value) => configurationArgs.push('--config', `${key}=${JSON.stringify(value)}`);
  const inject = mode === 'static' || mode === 'probe-static';
  const applyTopEnvVar = (upper, encoded) => {
    const entry = envEntry(environment, upper);
    if (entry === null) return false;
    const tokens = flagTokens(entry.value, { encoded });
    checkWindowsCrtConflict(mode, tokens, entry.key);
    if (inject && !(mode === 'probe-static' && hasCrtStaticFlag(tokens, '-'))) {
      for (const key of envKeys(environment, upper)) {
        environment[key] = appendTokens(flagTokens(environment[key], { encoded }), encoded ? '\x1f' : ' ');
      }
    }
    return true;
  };
  // Cargo gives CARGO_ENCODED_RUSTFLAGS, then RUSTFLAGS, absolute precedence even when empty.
  if (applyTopEnvVar('CARGO_ENCODED_RUSTFLAGS', true) || applyTopEnvVar('RUSTFLAGS', false)) {
    return [command, [...cargoArgs, ...configurationArgs, ...arguments_.slice(at)], { ...options, env: environment }];
  }
  // Target-level sources win over build.rustflags ONLY when non-empty; leave empty ones untouched so
  // Cargo keeps falling through to build.rustflags (e.g. a game's `-fp-contract=off`).
  const nonEmptyTargetVars = new Set(), matchedTargets = new Set();
  for (const target of targets) {
    const upper = `CARGO_TARGET_${target.toUpperCase().replaceAll('-', '_')}_RUSTFLAGS`;
    const entry = envEntry(environment, upper);
    const tokens = entry !== null ? flagTokens(entry.value) : [];
    if (tokens.length) {
      nonEmptyTargetVars.add(upper);
      matchedTargets.add(target);
      checkWindowsCrtConflict(mode, tokens, entry.key);
      if (inject && !(mode === 'probe-static' && hasCrtStaticFlag(tokens, '-'))) {
        for (const key of envKeys(environment, upper)) environment[key] = appendTokens(flagTokens(environment[key]), ' ');
      }
    }
  }
  for (const [key, flags] of sources) {
    if (!key.startsWith('target.')) continue;
    const selector = JSON.parse(key.slice(7, -10));
    const variable = /^[\w-]+$/.test(selector) ? `CARGO_TARGET_${selector.toUpperCase().replaceAll('-', '_')}_RUSTFLAGS` : null;
    if (typeof flags !== 'string' && !(Array.isArray(flags) && flags.every(value => typeof value === 'string'))) {
      throw new Error(`Cannot configure Windows CRT because Cargo ${key} is not a string or string array. Fix its configuration before building.`);
    }
    const tokens = flagTokens(flags, { fromConfig: true });
    if (!tokens.length) continue; // Empty target rustflags fall through to build.rustflags.
    // Always check configured target rustflags even when the target env var is also set (Cargo merges both).
    checkWindowsCrtConflict(mode, tokens, key);
    for (const target of targets) {
      if (selector === target || evaluateWindowsMsvcCfg(selector, target) === true) matchedTargets.add(target);
    }
    if (variable && nonEmptyTargetVars.has(variable)) continue;
    if (inject && !(mode === 'probe-static' && hasCrtStaticFlag(tokens, '-'))) {
      if (typeof flags === 'string') set(key, appendTokens(tokens, ' '));
      else if (!flags.includes(WINDOWS_STATIC_CRT)) set(key, [WINDOWS_STATIC_CRT]);
    }
  }
  if (matchedTargets.size < targets.length) {
    const buildEnv = envEntry(environment, 'CARGO_BUILD_RUSTFLAGS');
    const buildTokens = buildEnv !== null ? flagTokens(buildEnv.value) : [];
    const flags = sources.get('build.rustflags') ?? [];
    if (typeof flags !== 'string' && !(Array.isArray(flags) && flags.every(value => typeof value === 'string'))) {
      throw new Error('Cannot configure Windows CRT because Cargo build.rustflags is not a string or string array. Fix its configuration before building.');
    }
    const configTokens = flagTokens(flags, { fromConfig: true });
    // Cargo can merge CARGO_BUILD_RUSTFLAGS with configured build.rustflags: check both for conflicts.
    if (buildTokens.length) checkWindowsCrtConflict(mode, buildTokens, buildEnv.key);
    if (configTokens.length) checkWindowsCrtConflict(mode, configTokens, 'build.rustflags');
    if (buildTokens.length) {
      if (inject && !(mode === 'probe-static' && hasCrtStaticFlag(buildTokens, '-'))) {
        for (const key of envKeys(environment, 'CARGO_BUILD_RUSTFLAGS')) environment[key] = appendTokens(flagTokens(environment[key]), ' ');
      }
    } else if (inject && !(mode === 'probe-static' && hasCrtStaticFlag(configTokens, '-'))) {
      if (typeof flags === 'string') set('build.rustflags', appendTokens(configTokens, ' '));
      else if (!flags.includes(WINDOWS_STATIC_CRT)) set('build.rustflags', [WINDOWS_STATIC_CRT]);
    }
  }
  return [command, [...cargoArgs, ...configurationArgs, ...arguments_.slice(at)], { ...options, env: environment }];
}
