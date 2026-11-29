import { bindGpuProduct, bakeSelection, appCrateName, gpuModules, packageGpuInputs, packageGpuManifest, gpuView, joinMetadata, joinsGpu, settleShells } from './app-shells.mjs';
export { bindGpuProduct, bakeSelection } from './app-shells.mjs';
import { takeLock } from '../host/web/build-lock.mjs';
import { refreshCargoRustBindings } from './cargo-dep-info.mjs';
import { capturePrivacyManifest } from '../host/apple/privacy.mjs';
import { appleMetadataProblem, vendorPlistProblems } from '../host/apple/plist.mjs';
import { appleImplementations } from '../js/bake/src/typescript.mjs';
import { webHostFiles, hostModuleSources, MODULE_PRELUDE } from '../host/web-js/glue.mjs';
export { webHostFiles } from '../host/web-js/glue.mjs';
import { compilerPaths, unitDepInfo, cargoBakeInputs, cargoLibraryTarget, bakeSourceInputs, pendingSourceInputs, inputProducts, inputHashes, sourcePath, packageDirectories, directoryInputNames, buildInputCollector, binarySourceInputs, swiftTargetInputs, watchOutput } from './cargo-dep-info.mjs';
import { notificationServiceBuildInventory, notificationServiceInputChanges, notificationServiceSourceRoot } from './notification-service.mjs';
export { compilerPaths, unitDepInfo } from './cargo-dep-info.mjs';
import { LIBRARY_CACHE, directDependencies, prepareLibrary, addedSwiftPackageInputs, swiftPackageInventories, swiftPackageInputChanged } from './package-libraries.mjs';
import { ensureBun } from './bun.mjs';
import { nativeResourceMappings, nativeResourceInventory, appleAssetCatalogInventory, launchImageInventory } from '../host/apple/assets.mjs';
// Repository apps live under apps/ and normally share the checkout's Cargo workspace and target.
// An app with its own package.workspace uses that workspace's lock and target. EXACT_APP_DIR selects
// an external app for the same build, serve and drive entry points.
// scripts/app.schema.json defines the W3C manifest and Exact's app and host fields (LLP 1030 D2).
// The app field sets identity and deploy sets policy. The reader supplies derived defaults for an app without a manifest.
import { spawnSync } from '../host/apple/toolchain.mjs';
import { checkDesignName } from './forma-design-path.mjs';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, readlinkSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { basename, delimiter, dirname, isAbsolute, relative, resolve, sep, toNamespacedPath } from 'node:path';
import { pathFrom, preservePaths, samePath, within } from './paths.mjs';
import { parseColour, schemeColours } from './scheme-colours.mjs';
export { INHERITING_KEYS, cargoCheckout, checkoutPathDependencies, checkoutPathRefusal, pathFrom } from './paths.mjs';
import { homedir, tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { BINARYEN, packageGpuWasm, webGpuTools } from '../host/web/stages.mjs';
import { SHELL_SOURCES } from '../host/web/look.mjs';
import { createHash } from 'node:crypto';
import { refuse } from './deploy-signing.mjs';
import { nativeSource, prepareRustBundle } from './rust.mjs';
import { bakeOutside, buildAndroidBake, compiledBakeDir, linkable, linkedInputs, recordRustBake } from './linked-plan.mjs';
import { filesystem, installedModules, OFFLINE_MISSING, removePrivateTree, withHostDeployment } from './filesystem.mjs';
import { installedFileDependencies } from './file-dependencies.mjs';
import { holdAppOutput, startSweep } from './sweep.mjs';
import { WEB_TOOLCHAIN, WEB_STD, WEB_SIZE, WEB_RUSTFLAGS, webToolchainEnv, refuseStdLockfile, cargoEnvironment,
  appCrates, authoredWorkspace, buildCommand, cargoOnPath, claimTargetCrates, physicalPath, writtenPath,
  wholeProgram, declaredWorkspace, knownWorkspace, refuseLoose, rememberWorkspace, shellsDir, targetRustflags, windowsCrtMode, windowsFlagFingerprint } from './cargo-check.mjs';
export { WEB_TOOLCHAIN, WEB_STD, WEB_SIZE, webToolchainEnv, refuseStdLockfile, cargoEnvironment, cargoOnPath, wholeProgram } from './cargo-check.mjs';
import { configTarget, nativePackageConfig } from '../js/bake/src/package-config.mjs';
export { gpuModules } from './app-shells.mjs';
import { installProblems } from './install-page.mjs';
import { gameCargoEnv, gameDefaults, lintGame, prepareGame } from '../game/app/shells.mjs';
import { generatedInputFiles } from '../game/inputs.mjs';
import { shareTargetProblems, webShareTarget } from './share-target.mjs';
import { bakedSettings, noteBunLoaded, settingChanges } from '../js/bake/src/__exact_env.mjs';
noteBunLoaded(); // before this script starts a process: the settings Bun loaded from `.env` files (LLP 1153 D4)
cargoOnPath(); process.env.HERMES_LEAN_SYS_OFFLINE = '1';
// @ref llp/1046.006.000-render-hooks.rfc.md#d5-shaders-that-live-with-the-game
/** Explicit source roots, relative to app.json. Only packaged names reach a host. */
export function shaderRoots(app) {
  return [...(app.manifest.game ? [] : ['gpu/shaders']), ...(shaderConfig(app).shaderRoots ?? [])]
    .map(path => shaderPath(app,path));
}
function shaderConfig(app) {
  const gpu = app.manifest.gpu;
  if (gpu !== undefined) {
    const problems = validate(gpu, schema().properties.gpu, 'gpu', schema());
    if (problems.length) throw new Error(problems.join('\n'));
  }
  return gpu ?? {};
}
function shaderPath(app,path) {
  if (isAbsolute(path)) throw new Error('shader paths must be relative to app.json so source snapshots remain relocatable');
  return resolve(app.dir,path);
}
/** The game renderer's WGSL a shader may name as a prelude, by the constant
 * `exact_game_render::hooks` exports for the same files (FRAME_WGSL,
 * MATERIAL_WGSL, MATERIAL_SHADOWS_WGSL), so a game outside this repository
 * never names the SDK's source paths. */
export const ENGINE_PRELUDES = {
  'exact-game-render:frame': ['frame.wgsl'],
  'exact-game-render:material': ['frame.wgsl', 'transform.wgsl', 'custom_instance.wgsl'],
  'exact-game-render:material_shadows': ['caustics.wgsl', 'shadow_sample.wgsl', 'fade.wgsl', 'lights.wgsl', 'material_shadows.wgsl'],
};
/** One declared prelude entry's files: an engine set, or a path relative to app.json. */
function preludePaths(app, path) {
  if (path.startsWith('exact-game-render:')) {
    const files = ENGINE_PRELUDES[path];
    if (!files) throw new Error(`unknown engine prelude ${path}; one of ${Object.keys(ENGINE_PRELUDES).join(', ')}`);
    return files.map(file => resolve(ROOT, 'game/render/src/shaders', file));
  }
  return [shaderPath(app, path)];
}
/** Shared WGSL libraries prepended to a named shader, in declared order. */
export function shaderPreludeFiles(app) {
  return [...new Set(Object.values(shaderConfig(app).shaderPreludes ?? {}).flat().flatMap(path => preludePaths(app, path)))];
}
/** Directory watches also cover edits to shared prelude files. */
export function shaderWatchRoots(app) {
  return [...new Set([...shaderRoots(app), ...shaderPreludeFiles(app).map(dirname)])];
}
/** Merge flat shader packs through the same no-symlink gate as other assets. */
export function shaderFiles(app) {
  const files = new Map();
  for (const root of shaderRoots(app)) {
    const tree = filesystem({op:'tree', root, optionalRoot: root === resolve(app.dir,'gpu/shaders')});
    for (const [name, base64] of Object.entries(tree ?? {})) {
      if (!/^[A-Za-z_][A-Za-z0-9_]*\.wgsl$/.test(name)) throw new Error(`shader pack ${root}: expected a flat WGSL filename, got ${name}`);
      if (files.has(name)) throw new Error(`duplicate shader ${name} across declared roots`);
      files.set(name, Buffer.from(base64, 'base64'));
    }
  }
  for (const [stem, paths] of Object.entries(shaderConfig(app).shaderPreludes ?? {})) {
    const name = `${stem}.wgsl`;
    if (!files.has(name)) throw new Error(`shader prelude names missing shader ${name}`);
    const parts = paths.flatMap(path => preludePaths(app, path)).map(full =>
      Buffer.from(filesystem({op:'get',root:dirname(full),path:basename(full)}),'base64'));
    files.set(name, Buffer.concat([...parts.flatMap(bytes => [bytes,Buffer.from('\n')]),files.get(name)]));
  }
  return files;
}
/** Package the complete validated inventory into a private build stage. */
export function copyShaders(app, target, {replace=false} = {}) {
  const files = shaderFiles(app);
  if (replace) rmSync(target, {recursive:true, force:true});
  if (files.size) mkdirSync(target, {recursive:true});
  for (const [name, bytes] of files) writeFileSync(resolve(target,name), bytes);
}
function gpuModuleProblems(manifest) {
  const problems = [], owner = new Map();
  if (manifest.game && manifest.gpu?.modules) problems.push('gpu.modules: a game generates its one GPU module; modules name crates in an app workspace');
  for (const { name, surfaces } of gpuModules(manifest)) {
    if (!/^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/.test(name)) problems.push(`gpu.modules.${name}: a module name is lowercase letters and digits, joined by single hyphens`);
    if (!surfaces.length) problems.push(`gpu.modules.${name}: names no surface`);
    for (const surface of surfaces) {
      if (owner.has(surface)) problems.push(`gpu.modules: surface ${surface} is claimed by both ${owner.get(surface)} and ${name}`);
      owner.set(surface, name);
    }
  }
  return problems;
}
/** Existing locks are binding; the root workspace and generated game shells require theirs. */
export const cargoReproducibilityFlags = (app, workspace = app.workspace) =>
  (resolve(workspace) === ROOT || (app.manifest.game && resolve(workspace) === resolve(app.workspace)) || (existsSync(resolve(workspace, 'Cargo.toml')) && existsSync(resolve(workspace, 'Cargo.lock')))) ? ['--locked', '--offline'] : [];
/** The root workspace's `[profile.*]` tables, for a build of an app outside it
 * (LLP 1036.001 D1): passed as `--config` so nothing is copied and nothing can
 * drift. Cargo ranks config above a manifest, so an app's own copy is
 * overridden. A game's generated workspace carries its own. Empty for the root. */
export function injectedProfiles(app, workspace = app.workspace) {
  if (resolve(workspace) === ROOT || app.manifest?.game) return [];
  const profiles = Bun.TOML.parse(readFileSync(resolve(ROOT, 'Cargo.toml'), 'utf8')).profile ?? {};
  const value = v => typeof v === 'string' ? JSON.stringify(v) : String(v);
  const key = k => /^[A-Za-z0-9_-]+$/.test(k) ? k : JSON.stringify(k);
  const flags = [];
  const walk = (path, table) => {
    for (const [k, v] of Object.entries(table)) {
      if (v && typeof v === 'object' && !Array.isArray(v)) walk([...path, key(k)], v);
      else flags.push('--config', `${path.join('.')}.${key(k)}=${value(v)}`);
    }
  };
  for (const [name, table] of Object.entries(profiles)) walk(['profile', key(name)], table);
  return flags;
}
/** The root's crates.io patches as they must appear in an outside workspace
 * at `from`: each vendored crate, by a path relative to it. Two copies of taffy
 * or cosmic-text in one build fail far from the cause, so `exact new` writes
 * these and every run checks them (LLP 1036.001 D2). */
export function patchLines(from, path = pathFrom) {
  const root = Bun.TOML.parse(readFileSync(resolve(ROOT, 'Cargo.toml'), 'utf8'));
  return Object.entries(root.patch?.['crates-io'] ?? {}).map(([name, spec]) =>
    `${name} = { path = ${JSON.stringify(path(from, resolve(ROOT, spec.path)))} }`);
}
/** An outside workspace's patches and toolchain, against this checkout's.
 * Refuses with the exact text to paste rather than letting Cargo fail later
 * on a duplicate crate or a missing wasm target. Patch paths are compared by the directories they reach. */
export function outsideWorkspaceProblems(workspace) {
  const problems = [];
  const manifest = Bun.TOML.parse(readFileSync(resolve(workspace, 'Cargo.toml'), 'utf8'));
  const theirs = manifest.patch?.['crates-io'] ?? {};
  const root = Bun.TOML.parse(readFileSync(resolve(ROOT, 'Cargo.toml'), 'utf8')).patch?.['crates-io'] ?? {};
  const wrong = Object.entries(root).filter(([name, spec]) => !theirs[name]?.path || !samePath(resolve(workspace, theirs[name].path), resolve(ROOT, spec.path)));
  if (wrong.length) problems.push(`${workspace}/Cargo.toml: [patch.crates-io] must name exact2's vendored ${wrong.map(([name]) => name).join(', ')}. Use (or run \`bun exact.mjs update\` in an app \`exact new\` made):\n[patch.crates-io]\n${patchLines(workspace).join('\n')}`);
  // A nested workspace inherits the checkout's pinned toolchain from rustup.
  // An external workspace still needs its own pin.
  const localToolchain = resolve(workspace, 'rust-toolchain.toml');
  const toolchain = !existsSync(localToolchain) && under(ROOT, resolve(workspace))
    ? resolve(ROOT, 'rust-toolchain.toml') : localToolchain;
  const channel = existsSync(toolchain) ? /^channel\s*=\s*"([^"]+)"/m.exec(readFileSync(toolchain, 'utf8'))?.[1] : null;
  if (PINNED_RUST && channel !== PINNED_RUST) problems.push(`${toolchain}: ${channel ? `pins ${channel}` : 'is missing'}; exact2 builds with ${PINNED_RUST}. Copy ${resolve(ROOT, 'rust-toolchain.toml')} there (\`bun exact.mjs update\` does).`);
  return problems;
}
/** Resolve a binding lock, fetching its missing sources once without updating it. */
export function lockedMetadata(workspace, noDeps = false, env = process.env) {
  const args = ['metadata', '--locked', '--offline', ...(noDeps ? ['--no-deps'] : []), '--format-version', '1'];
  const options = { cwd: workspace, env: cargoEnvironment(env), encoding: 'utf8', maxBuffer: 1 << 26 };
  let result = spawnSync('cargo', args, options);
  if (result.status !== 0 && OFFLINE_MISSING.test(result.stderr ?? '')) {
    console.error(`${workspace}: fetching missing locked Cargo sources (cargo fetch --locked)`);
    const fetched = spawnSync('cargo', ['fetch', '--locked'], options);
    if (fetched.status === 0) result = spawnSync('cargo', args, options);
    else result.stderr += `\ncargo fetch --locked:\n${fetched.stderr || fetched.error?.message}`;
  }
  return result;
}

/** Finding an outside app never changes its lock, except to resolve the copy an offline
 * `exact new` left (below). Dependency updates are explicit. */
function checkOutsideLock(workspace) {
  let result = lockedMetadata(workspace);
  // `exact new` offline, without exact2's crates in Cargo's cache, leaves the
  // copied lock for the first build to resolve (game/new.mjs resolveOffline).
  const lock = resolve(workspace, 'Cargo.lock'), root = resolve(ROOT, 'Cargo.lock');
  if (result.status !== 0 && existsSync(lock) && existsSync(root) && readFileSync(lock).equals(readFileSync(root))) {
    console.error(`${workspace}: resolving the Cargo.lock \`exact new\` copied from exact2 (cargo metadata)`);
    const options = { cwd: workspace, env: cargoEnvironment(), stdio: ['ignore', 'ignore', 'pipe'], encoding: 'utf8' };
    const offline = spawnSync('cargo', ['metadata', '--offline', '--format-version', '1'], options);
    const resolved = offline.status === 0 ? offline : spawnSync('cargo', ['metadata', '--format-version', '1'], options);
    if (resolved.status !== 0) throw new Error(`cargo metadata in ${workspace}:\n${resolved.stderr}`);
    result = lockedMetadata(workspace);
  }
  const fix = `\`bun exact.mjs lock\` in the app re-resolves it, changing only what the manifests changed (or \`cargo metadata --offline --format-version 1\` in ${workspace})`, stale = existsSync(lock) && (result.stderr ?? '').split('\n').find(line => /^error: .*(?:cannot update the lock file|needs to be updated).*--locked/.test(line));
  if (result.status !== 0) throw new Error(stale ? `${workspace}/Cargo.lock does not match its Cargo.toml files (a workspace member, dependency or patch changed since it was resolved), and a build never changes the lock: ${fix}.\n${stale}` : `cargo metadata --locked --offline in ${workspace}:\n${result.stderr || result.error?.message}\nTo update the lock explicitly: ${fix}.`);
  // The path packages' manifests, which the lock was checked against.
  return JSON.parse(result.stdout).packages.filter(pkg => pkg.source == null).map(pkg => pkg.manifest_path).sort();
}

export const hatchWords = (manifest, platform, h = manifest?.hatches ?? []) => (Array.isArray(h) ? [...h] : Object.keys(h).filter(w => h[w].includes(platform))).sort(); // the hatch words `platform`'s module handles (LLP 1075.003.000.001 §5; the bake's `hatches_on`): a plain list is every platform's
export const runnerOwnedSource = name => ['exactDelivery', 'exactViewport', 'exactSurface', 'exactActivities', 'startActivity', 'updateActivity', 'endActivity'].includes(name);

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));

/** Source paths inside Rust artifacts (panic locations) name no machine: the
 * toolchain's sources as std's own rlibs do (`/rustc/<commit>`), Cargo's
 * home as `cargo`, and the capture, checkout, app and target relatively, so
 * the bytes that hashes and signatures cover are the same on every machine
 * and in every checkout. Later prefixes win (rustc's rule). */
const rustcFacts = new Map();
export function rustRemapFlags(app, toolchain = null, env = process.env) {
  const cwd = app?.workspace ?? ROOT, key = `${cwd}\0${toolchain ?? env.RUSTUP_TOOLCHAIN ?? ''}`;
  const rustcEnv = toolchain ? { ...env, RUSTUP_TOOLCHAIN: toolchain } : env;
  const rustc = (...args) => spawnSync('rustc', args, { cwd, env: rustcEnv, encoding: 'utf8' }).stdout ?? '';
  if (!rustcFacts.has(key)) rustcFacts.set(key, { commit: /^commit-hash: (\S+)$/m.exec(rustc('-vV'))?.[1], sysroot: rustc('--print', 'sysroot').trim() });
  const { commit, sysroot } = rustcFacts.get(key);
  const pairs = [[resolve(env.CARGO_HOME ?? resolve(homedir(), '.cargo')), 'cargo']];
  if (sysroot && commit) pairs.push([resolve(sysroot, 'lib/rustlib/src/rust'), `/rustc/${commit}`]);
  // The source root by the physical path Cargo names its sources by (/var is /private/var), and as written, `..` and
  // all, last, so rustc's last matching prefix is the written spelling where both match one path
  if (env.EXACT_SOURCE_ROOT) for (const root of new Set([physicalPath(env.EXACT_SOURCE_ROOT), writtenPath(env.EXACT_SOURCE_ROOT)].filter(Boolean))) pairs.push([root, 'source']);
  pairs.push([ROOT, '']);
  if (app && resolve(app.workspace) !== ROOT) pairs.push([resolve(app.workspace), '']);
  if (app) pairs.push([resolve(app.target), 'target']);
  return pairs.map(([from, to]) => `--remap-path-prefix=${from}=${to}`);
}
// Every web-profile wasm build shares these flags and one set of artifacts.
export function wasmRemapFlags(app, toolchain = null) {
  // Target rustflags replace [build].rustflags: retain the game's determinism promise.
  const flags = [...rustRemapFlags(app, toolchain),
    ...(app?.manifest?.game ? ['-C', 'llvm-args=-fp-contract=off'] : []),
    ...(toolchain === WEB_TOOLCHAIN ? WEB_RUSTFLAGS : [])];
  return targetRustflags('wasm32-unknown-unknown', flags, { cwd: app?.workspace ?? ROOT });
}

// A Bun older than package.json's pin is refused before anything builds.
// Partial fixture copies of these scripts carry no package.json and no pin.
// Asking for help builds nothing, so it is answered on any Bun: an old Bun is
// exactly when someone reaches for `--help` first.
const HELP = process.argv.slice(2).some(a => a === '--help' || a === '-h' || a === 'help');
const PINNED_BUN = existsSync(resolve(ROOT, 'package.json'))
  ? JSON.parse(readFileSync(resolve(ROOT, 'package.json'), 'utf8')).packageManager?.replace(/^bun@/, '') : null;
if (process.versions.bun && PINNED_BUN && !HELP) ensureBun(PINNED_BUN);

// `exact setup` installs Binaryen privately; every build finds the same pin.
const binaryenBin = resolve(homedir(), '.cache/exact/binaryen', BINARYEN.replace(' ', '_'), 'bin');
if (existsSync(resolve(binaryenBin, process.platform === 'win32' ? 'wasm-opt.exe' : 'wasm-opt'))) process.env.PATH = `${binaryenBin}${delimiter}${process.env.PATH ?? ''}`;

/** A game's world surfaces by name, as its last GPU build declared them (`.shells/surfaces.json`); none before one. */
export function worldSurfaces(dir) {
  try { return Object.keys(JSON.parse(readFileSync(resolve(dir, '.shells/surfaces.json'), 'utf8'))); } catch { return []; }
}

/** The shell page with its world surfaces on its root (`<html data-exact-worlds="world …">`, LLP 1139.003 D1),
 * inserted into the `<html>` tag whatever its other attributes (the manifest's `lang`). */
export function markWorlds(html, names) {
  const value = names.join(' ').replace(/[&"<>]/g, c => ({ '&': '&amp;', '"': '&quot;', '<': '&lt;', '>': '&gt;' })[c]);
  return names.length ? html.replace(/<html\b/, `<html data-exact-worlds="${value}"`) : html;
}

/** The AT Protocol client-metadata documents an app with auth sessions
 * serves beside its callback page (LLP 1069.006 D6; after review, item 3):
 * one per `application_type`, since a document names one type and a `web`
 * client's redirect URIs are https only. `client-metadata.native` lists the
 * private-use schemes and claimed https callbacks, `client-metadata.web` the
 * origin's `/.exact/auth/callback`; each `client_id` is its own URL on the
 * manifest's origin. Nothing without an origin, or for a type with no
 * callback. The scope is the manifest's `auth.scope` (default `atproto`). */
export function authClientMetadata(app, callbacks) {
  if (!app.origin) return {};
  const origin = new URL(app.origin).origin, page = `${origin}/.exact/auth/callback`;
  const base = (type) => ({
    client_id: `${origin}/.exact/auth/client-metadata.${type}.json`, client_name: app.displayName, client_uri: origin,
    application_type: type, grant_types: ['authorization_code', 'refresh_token'], response_types: ['code'],
    scope: app.manifest.auth?.scope ?? 'atproto', token_endpoint_auth_method: 'none', dpop_bound_access_tokens: true,
  });
  const native = callbacks.filter((c) => !c.startsWith('http:') && c !== page);
  const web = callbacks.filter((c) => c === page);
  return Object.fromEntries([['client-metadata.native', native, 'native'], ['client-metadata.web', web, 'web']]
    .filter(([, uris]) => uris.length).map(([name, uris, type]) => [name, { ...base(type), redirect_uris: uris }]));
}

/** A build's module artifact against the app's roster (LLP 1024 D1, D8.4):
 * a roster tag the artifact has no factory for fails a release build, named,
 * and is a warning in development, where the node reports its status. */
export function checkModuleRoster(required, provided, where, release) {
  const missing = required.filter((tag) => !provided.includes(tag));
  if (!missing.length) return;
  const message = `${where}: the roster (app.json modules) names ${missing.join(', ')}, which the module artifact lacks${provided.length ? ` (it serves ${provided.join(', ')})` : ''}`;
  if (release) throw new Error(message);
  console.warn(`warning: ${message}; the node reports "error" at runtime`);
}
/** The app's GPU modules for the web (LLP 1009 D2, D6) into `stage`: each
 * GPU crate's wasm with wasm-bindgen's glue (its exports are the module's ABI
 * on the web), then wasm-opt; `<stem>.js` + `<stem>_bg.wasm`, the primary as
 * `gpu`, a declared module as `gpu/<name>`. `cargo` builds the crates first,
 * on stable (@ref LLP 1047: a GPU crate keeps its toolchain's std), as the wasm target's bake does
 * (the JS target has no bake); the wasm target passes false, having built them.
 * `check` validates tooling without building or packaging; wasm-opt is optional. */
export function webGpuArtifacts(app, stage, { cargo = false, check = false, env = process.env, profile = 'web', products = {} } = {}) {
  const artifacts = [...(app.hasGpu ? [{ crate: app.crate('gpu'), stem: 'gpu' }] : []),
    ...gpuModules(app.manifest, 'web').map(module => ({ crate: app.crate(`gpu-${module.name}`), stem: `gpu/${module.name}`, module }))];
  if (artifacts.length) webGpuTools(env);
  if (check) return;
  let note = '';
  for (const { crate, stem, module } of artifacts) {
    const at = gpuView(app, module);
    if (cargo) buildCommand('cargo', ['build', ...cargoReproducibilityFlags(at), ...injectedProfiles(at), ...wasmRemapFlags(at), '-p', crate,
      '--target', 'wasm32-unknown-unknown', '--profile', profile, '--lib', '--config', `profile.${profile}.strip=false`], at, cargoEnvironment({ ...env, CARGO_TARGET_DIR: app.target }), 'inherit');
    const wasm = resolve(app.target, 'wasm32-unknown-unknown', profile, crate.replace(/-/g, '_') + '.wasm');
    note += `${note ? '; ' : ''}${packageGpuWasm(crate, products[wasm] ?? wasm, stage, stem, { env, profile })}`;
  }
  return { note: note || 'no GPU crate', built: artifacts.length > 0 };
}

/** The checkout containing `dir` and its repository's common git directory. */
function checkoutOf(dir) {
  for (let at = dir; ; at = dirname(at)) {
    const git = resolve(at, '.git');
    if (existsSync(git)) {
      if (statSync(git).isDirectory()) return { top: at, common: realpathSync(git) };
      const own = resolve(at, /^gitdir: (.+)$/m.exec(readFileSync(git, 'utf8'))?.[1].trim() ?? '.');
      const common = existsSync(resolve(own, 'commondir')) ? resolve(own, readFileSync(resolve(own, 'commondir'), 'utf8').trim()) : own;
      return { top: at, common: existsSync(common) ? realpathSync(common) : common };
    }
    if (dirname(at) === at) return null;
  }
}

/** The web build's output directory: `EXACT_WEB_DIST` when set; for an app
 * selected by path or `EXACT_APP_DIR`, its own `target/web-dist` — a checkout's
 * `host/web/dist` is one slot every in-repo build writes (the checks rebuild
 * Caltrain into it), and an outside app served from it silently became
 * Caltrain (LLP 1054 O5); otherwise `host/web/dist`. */
export function webDist(app) {
  if (process.env.EXACT_WEB_DIST) return resolve(process.env.EXACT_WEB_DIST);
  if (app ? app.outside : process.env.EXACT_APP_DIR) return resolve((app ?? resolveApp()).target, 'web-dist');
  return resolve(ROOT, 'host/web/dist');
}

/** The command that rebuilds `dist` for `app`: an app outside this checkout
 * with its own runner (`exact new`) is told its own `bun exact.mjs web-build`. */
export function webBuildCommand(app, dist, flags = '', otherwise = null) {
  const quote = value => "'" + String(value).replaceAll("'", "'\\''") + "'";
  const own = app.dir ? resolve(app.dir, 'exact.mjs') : null;
  if (own && app.outside && !process.env.EXACT_WEB_DIST && existsSync(own) && !within(ROOT, own))
    return `cd ${quote(app.dir)} && bun exact.mjs web-build${flags}`;
  return otherwise ?? `EXACT_APP_DIR=${quote(app.dir)} EXACT_WEB_DIST=${quote(resolve(dist))} bun host/web/build.mjs ${app.crate('web')}${flags}`;
}

/** Refuse a target directory inside another checkout of the same repository:
 * worktrees sharing one target/ have failed with inputs that have no captured
 * source identity and with stale generated files. A private CARGO_TARGET_DIR
 * outside any checkout, or another repository's (an app consuming exact2 by
 * path), is fine. */
export function assertOwnTarget(target, workspace) {
  if (!existsSync(target)) return;
  const real = realpathSync(target), mine = checkoutOf(realpathSync(workspace)), theirs = checkoutOf(real);
  if (mine && theirs && theirs.common === mine.common && theirs.top !== mine.top) {
    throw new Error(`target directory ${target} resolves to ${real}, inside ${theirs.top}, another checkout of this repository. Give ${mine.top} its own target/ (remove the symlink), or set CARGO_TARGET_DIR to a directory outside every checkout.`);
  }
}

/** Cargo's package kind for an OS, including apps with a shared Apple crate. */
export function platformCrateKind(dir, kind) {
  return ['ios', 'macos', 'tvos'].includes(kind)
    ? (existsSync(resolve(dir, kind, 'Cargo.toml')) ? kind : 'apple') : kind;
}

/** The app `nameOrCrate` selects (`caltrain`, `caltrain-web`, …; or `EXACT_APP_DIR`): its directory, Cargo workspace,
 * target directory, crate identity (`appCrateName`), and manifest. */
export function resolveApp(nameOrCrate, { useOutput = true } = {}) {
  const path = nameOrCrate && /[\\/]|^\.\.?$/.test(String(nameOrCrate)) ? resolve(String(nameOrCrate)) : null;
  const outside = path ?? (process.env.EXACT_APP_DIR ? resolve(process.env.EXACT_APP_DIR) : null);
  if (path) nameOrCrate = undefined;
  let name = nameOrCrate ? String(nameOrCrate).replace(/-(web|apple|ios|macos|linux|windows|gpu)$/, '') : outside ? basename(outside) : 'caltrain';
  // Keep the directory selector separate from the crate identity, so a child can select this app again.
  const selector = path ?? name;
  let dir = outside ?? resolve(ROOT, 'apps', name);
  if (!outside && !existsSync(resolve(dir, 'app.contract')) && existsSync(resolve(ROOT, 'game/games', name, 'app.contract'))) dir = resolve(ROOT, 'game/games', name);
  if (!existsSync(resolve(dir, 'app.contract'))) throw new Error(`no app at ${dir} (no app.contract)${outside ? '' : '; set EXACT_APP_DIR for an app outside this repo'}`);
  preservePaths(dir);
  dir = realpathSync(dir);
  // The bake runs this checkout's TypeScript compiler and bundler (partial
  // fixture copies carry no package.json, as PINNED_BUN says).
  if (useOutput) {
    if (PINNED_BUN) installedModules();
    installedFileDependencies(dir); // builds read a file: package as of its last install
  }
  // Materialize defaults before Cargo inspects workspace members on a clean checkout.
  const manifest = claimVariant(dir, () => readManifest(dir, name));
  if (manifest.game === undefined) name = appCrateName(dir, name);
  if (dirname(dir) === resolve(ROOT, 'game/games') && manifest.game === undefined) {
    throw new Error(`${dir}/app.json: game is required for an app under game/games/`);
  }
  let workspace = ROOT, checkLock = null;
  if (manifest.game === undefined) {
    // Cargo's package.workspace can put an in-repo app in a separate lock
    // without moving its sources. Look at authored member manifests rather
    // than guessing a workspace from the app's name or enclosing directory.
    const memberDirs = [dir, ...readdirSync(dir, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => resolve(dir, entry.name))];
    const declared = declaredWorkspace(dir, memberDirs);
    // Ordinary external apps may belong to an enclosing Cargo workspace. Games
    // always use their generated workspace below and need no Cargo process here.
    const manifests = memberDirs.map(member => resolve(member, 'Cargo.toml')), known = knownWorkspace(dir, !!outside, manifests);
    if (known) workspace = known;
    else {
      if (declared) workspace = declared;
      // From the files, never `cargo locate-project`: a web verb runs no Cargo in the app (LLP 1153 D2.1). An app that
      // authored no workspace builds in the generated one (scripts/app-shells.mjs), written when a build asks (`rust`).
      else if (outside || !manifests.some(existsSync)) workspace = authoredWorkspace(dir) ?? shellsDir(dir);
      // A crate beside app.json that names no workspace, with none above to own it, joins none (LLP 1153.003 D1.1).
      if (samePath(workspace, dir) && !existsSync(resolve(dir, 'Cargo.toml'))) refuseLoose(dir);
      // EXACT_APP_DIR may name an app of this repo; only another workspace is checked, its lock when a build asks.
      if (workspace !== ROOT && workspace !== shellsDir(dir) && existsSync(resolve(workspace, 'Cargo.toml'))) {
        const problems = outsideWorkspaceProblems(workspace);
        if (problems.length) throw new Error(problems.join('\n'));
        checkLock = () => { checkLock = null; rememberWorkspace(dir, !!outside, manifests, workspace, () => checkOutsideLock(workspace)); };
      }
    }
  }
  if (manifest.game !== undefined) {
    name = manifest.game.crate.slice(0, -'-logic'.length);
    workspace = resolve(dir, '.shells');
  }
  const generated = workspace === shellsDir(dir), own = manifest.game || generated ? dir : workspace;
  const target = process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : resolve(own, 'target');
  assertOwnTarget(target, own);
  let outputUsed = false;
  const output = () => {
    if (useOutput && !outputUsed) {
      holdAppOutput(target);
      outputUsed = true;
    }
    return target;
  };
  // What a build asks for before it runs Cargo in the workspace, once: a generated workspace written current with the
  // manifest (LLP 1153 D1.3) and its copied lock resolved (the first build fetches what the cache lacks), or an
  // authored workspace's lock checked. Every build helper reads `workspace`, so every build passes here; a web
  // verb reads `dir` and `target` and runs no Cargo (D2.1). A generated app's GPU crates build in `.exact/gpu`
  // (LLP 1153.003 D5.1; `gpuWorkspace` is null without any), any other app's with its host crates.
  let rusted = false, gpuWorkspace = generated ? null : workspace;
  const rust = () => {
    if (rusted) return workspace;
    output();
    rusted = true;
    // A deploy builds its capture of the app where the app builds (scripts/deploy.mjs `materializeSnapshot`).
    if (process.env.CARGO_TARGET_DIR && own !== ROOT && !process.env.EXACT_DEPLOY_CAPSULE) claimTargetCrates(target, name, dir);
    if (generated) gpuWorkspace = settleShells(dir, manifest, name); else checkLock?.();
    return workspace;
  };
  if (useOutput) startSweep(target);
  let packages;
  const prepare = (refresh = false, options) => {
    if (manifest.game && (refresh || !packages)) {
      const metadata = prepareGame(dir, manifest.game, resolve(ROOT, 'game'), options);
      packages = metadata.packages;
      return metadata;
    }
  };
  const roster = moduleRoster(manifest.modules);
  const platformKind = kind => platformCrateKind(dir, kind);
  const crate = kind => `${name}-${platformKind(kind)}`;
  const cargoPackage = kind => {
    prepare();
    if (!packages) {
      rust();
      const result = lockedMetadata(workspace, true);
      if (result.status !== 0) throw new Error(`cargo metadata: ${result.stderr || result.error?.message}`);
      packages = JSON.parse(result.stdout).packages;
    }
    return packages.find(pkg => pkg.name === crate(kind));
  };
  return {
    name, dir, get target() { return output(); }, crate, generated, rust, outside: !!outside,
    selector,
    get workspace() { return rust(); },
    get gpuWorkspace() { rust(); return gpuWorkspace; },
    cargoPackage, prepare,
    get hasGpu() {
      if (manifest.game !== undefined) return true;
      const gpu = resolve(dir, 'gpu');
      if (generated && joinsGpu(dir, crate('gpu'))) return true;
      const pkg = existsSync(resolve(gpu, 'Cargo.toml')) && !generated ? cargoPackage('gpu') : false;
      if (pkg === false && existsSync(resolve(gpu, 'src/lib.rs'))) throw new Error(`${gpu}/src/lib.rs did not join ${generated ? '../.exact/gpu' : 'the Cargo workspace'}: add ${gpu}/Cargo.toml with package name "${crate('gpu')}"${generated ? ' and an exact-gpu dependency' : ' and list "gpu" in workspace members'}`);
      if (pkg === false || pkg && realpathSync(dirname(pkg.manifest_path)) === realpathSync(gpu)) return pkg !== false;
      const named = (() => { try { return Bun.TOML.parse(readFileSync(resolve(gpu, 'Cargo.toml'), 'utf8')).package?.name; } catch { return undefined; } })();
      throw new Error(named === crate('gpu') ? `${gpu}/Cargo.toml (${named}) is not a member of the app's Cargo workspace: add "gpu" to its members` : `${gpu}/Cargo.toml names the package ${named ?? 'nothing'}; the app's GPU module must be named ${crate('gpu')}`);
    },
    /** Native view tags and artifact sources for the selected host (LLP 1024 D1). */
    modulesFor(platform, sourcePlatform = platform) {
      const folder = moduleDirectory(dir, sourcePlatform);
      const under = suffix => existsSync(folder) ? readdirSync(folder).filter(f => f.endsWith(suffix)).sort().map(f => resolve(folder, f)) : [];
      return { tags: roster.tagsFor(platform), apple: under('.swift'), frameworks: under('.xcframework'), web: existsSync(resolve(folder, 'index.js')) ? resolve(folder, 'index.js') : null };
    },
    get modules() {
      return { ...this.modulesFor('apple'), tags: [...roster.hostsByTag.keys()], web: this.modulesFor('web').web };
    },
    /** The manifest, validated; the derived defaults when the app has none. */
    manifest,
    /** The shared app identity and Apple bundle id; Android may declare its own package. */
    id: manifest.app.id,
    /** The name people see. */
    displayName: manifest.app.name,
    /** The production origin (1023 D1's URL), or null in an app that has not declared one. */
    origin: manifest.app.origin ?? null,
    /** Whether the app declares its own manifest (false: the defaults above stand in). */
    declared: existsSync(resolve(dir, 'app.json')),
  };
}

/** Android's store identity (LLP 1030 D2); the shared id remains the default. */
export const androidPackageId = manifest => (manifest.host?.android?.id ?? manifest.app.id).replaceAll('-', '_');

/** An app's authored tests (LLP 1017 P7): `app.test.contract`, other root `*.test.contract`, then `tests/*.test.contract`. */
export function authoredTests(dir) {
  const others = readdirSync(dir).filter((n) => n.endsWith('.test.contract') && n !== 'app.test.contract').sort();
  const sub = resolve(dir, 'tests'), nested = existsSync(sub) && statSync(sub).isDirectory() ? readdirSync(sub).filter((n) => n.endsWith('.test.contract')).sort().map((n) => resolve(sub, n)) : [];
  return [...(existsSync(resolve(dir, 'app.test.contract')) ? ['app.test.contract'] : []), ...others].map((n) => resolve(dir, n)).concat(nested);
}

/** app.json's text as JSON. A byte-order mark, which some Windows editors write and JSON does not allow, is named
 * with its fix rather than left to the parser's "Unrecognized token" (expo/exact-build#190). app-cli.mjs, which
 * copied SDKs carry alone, keeps its own copy. */
export function parseManifest(text) {
  if (text.charCodeAt(0) === 0xfeff) throw new Error('starts with a byte-order mark (U+FEFF), which JSON does not allow; save it as UTF-8 without a BOM');
  return JSON.parse(text);
}
/** `app.json` from `dir`, validated — or the defaults an app had before the manifest: `com.exact.<name>`, the name capitalized. */
export function readManifest(dir, name) {
  checkDesignName(dir);
  const path = resolve(dir, 'app.json');
  const fallback = { name: name[0].toUpperCase() + name.slice(1), app: { id: `com.exact.${name}`, name: name[0].toUpperCase() + name.slice(1) }, host: {}, deploy: {} };
  const game = gameDefaults(dir);
  if (!existsSync(path) && !game) return packageGpuManifest(resolveVariant(fallback, selectedVariant(dir)), dir);
  let parsed;
  try { parsed = game ?? parseManifest(readFileSync(path, 'utf8')); } catch (e) { throw new Error(`${path}: ${e.message}`); }
  // LLP 1069.008 D4: a device's usage text is derived from its grant, never hand-written.
  const problems = validate(parsed, schema(), '', schema()).map((p) => /^host\.(ios|macos)\.permissions: /.test(p)
    ? `${p.split(':')[0]}: deleted (LLP 1069.008); declare the device in the source's grants as \`device.<name> <strings key>\` (e.g. \`device.microphone purpose.microphone\`) and put the text in strings/<locale>.json`
    // LLP 1046.008 amendment (2026-10-04): the GPU hooks crate was renamed.
    : /^game\.presentation: /.test(p)
      ? 'game.presentation is now game.render: rename the key, move presentation/ to render/, name the crate <name>-render and rename its "type" to "hooks" (LLP 1046.008, amendment of 2026-10-04)'
      // LLP 1163 D2: the dark launch colour moved into the W3C member.
      : /^background_color_dark: /.test(p) ? 'background_color_dark is now color_scheme_dark.background_color: "color_scheme_dark": { "background_color": "#000000" } (LLP 1163 D2)'
      // Expo's splash keys and a host's own launch colour: the launch colours are the manifest's on every host.
      : /^((host\.\w+\.)?(splash\w*|windowBackground|backgroundColor|launchColor)): not a known key$/i.test(p) ? `${p.split(':')[0]}: not a known key; what shows before the first frame is background_color in every colour scheme, or color_scheme_light.background_color and color_scheme_dark.background_color in one, on every host (host.ios.launchImage and host.android.launchImage add a picture)`
      : /^host\.ios\.associatedDomains: expected array, got boolean$/.test(p) ? REMOVED_DOMAINS[parsed.host.ios.associatedDomains]
      : appleMetadataProblem(p)).filter((p) => !/^host\.web\.(head(\[|: )|csp|cspReportOnly)/.test(p)).concat(webHeadProblems(parsed), webCspProblems(parsed), vendorPlistProblems(parsed));
  if (Array.isArray(parsed.host?.android?.permissions)) problems.push(...permissionProblems(parsed.host.android.permissions, dir));
  if (!problems.length) problems.push(...installProblems(parsed), ...gpuModuleProblems(parsed), ...documentTypeProblems(parsed), ...shareTargetProblems(parsed), ...protocolHandlerProblems(parsed), ...linkProblems(parsed), ...appIconProblems(parsed, dir), ...mediaArtworkProblems(parsed, dir), ...launchImageProblems(parsed, dir), ...variantProblems(parsed, dir));
  if (problems.length) throw new Error(`${path} does not conform to scripts/app.schema.json:\n  ${problems.join('\n  ')}`);
  nativeResourceMappings(parsed); nativeResourceMappings(parsed, 'ios');
  const manifest = resolveVariant({ host: {}, deploy: {}, ...parsed }, selectedVariant(dir)); // the selected variant's identity (LLP 1030.008 D2)
  launchModules(dir, manifest);
  canonicalizeDocumentExtensions(manifest);
  return packageGpuManifest(manifest, dir);
}
import { androidHostMetadata, permissionProblems } from './android-manifest.mjs';
import { DOCUMENT_UTIS, ownDocumentType, documentTypeProblems, canonicalizeDocumentExtensions } from './document-utis.mjs';
import { launchModules, moduleDirectory, moduleRoster } from './launch-modules.mjs';
export { moduleDirectory } from './launch-modules.mjs';
import { webManifestAtBase, webCspProblems, webHeadProblems } from './web-head.mjs';
import { appIconProblems, missingMediaArtwork, mediaArtworkProblems, publishedIcons } from './app-icons.mjs';
import { claimVariant, resolveVariant, selectedVariant, variantProblems } from './variants.mjs';
import { REMOVED_DOMAINS, appleLinkDomains, androidLinkFilters, linkProblems, protocolHandlerProblems, isWebScheme, rawAppleDomains } from './links.mjs';
export { DOCUMENT_UTIS, isWebScheme, ownDocumentType };

// Check both launch pictures wherever a build reads the manifest: each is a PNG
// file inside the app directory, a link out of it refused like a path (#1595).
function launchImageProblems(manifest, dir) {
  const picture = (key, src) => {
    const path = resolve(dir, src);
    if (isAbsolute(src) || !under(dir, path) || (existsSync(path) && !under(realpathSync(dir), realpathSync(path)))) {
      return [`${key}: ${src} must name a PNG inside the app directory`];
    }
    if (!existsSync(path)) return [`${key}: ${src}, the launch screen's picture, does not exist`];
    return statSync(path).isFile() ? [] : [`${key}.src: ${src} must be a PNG file`];
  };
  return ['ios', 'android'].flatMap((host) => {
    const launch = manifest.host?.[host]?.launchImage, key = `host.${host}.launchImage`, dark = launch?.color_scheme_dark?.src;
    if (launch === true) return [`${key}: true is not a picture; false shows no icon, { "src", "width" } a picture`];
    const base = launch?.src ? picture(key, launch.src) : [];
    return base.length || !dark ? base : picture(`${key}.color_scheme_dark`, dark);
  });
}

/** The W3C keys of `app.json`, as the web builds write `manifest.json`
 * (LLP 1030 D2/D10; 1030.000 D7). A browser opens files only, so
 * `inode/directory` (the Apple bake's word for a folder) leaves each file handler, and one with nothing
 * else goes; it registers neither `http` nor `https`, so those protocol handlers go too.
 * The themeable members take the W3C form (`schemeColours`, LLP 1163 D2): the
 * light colour as the base where it holds in a dark scheme too or a dark one is
 * named, the dark one under `color_scheme_dark`; a light colour named alone has
 * none, so it is left out. `background_color` is clipped to sRGB. With the
 * app's `dir` each icon gets the `sizes` and `type` of its file. */
export function webAppManifest(manifest, name, notes = [], dir = null) {
  const keys = ['name', 'short_name', 'description', 'id', 'start_url', 'display', 'display_override', 'theme_color', 'background_color', 'icons', 'lang', 'orientation', 'file_handlers', 'protocol_handlers', 'launch_handler', 'shortcuts', 'categories', 'handle_links', 'scope', 'scope_extensions'];
  let web = Object.fromEntries(keys.filter((k) => manifest[k] !== undefined).map((k) => [k, manifest[k]]));
  if (web.file_handlers) web.file_handlers = web.file_handlers.map((h) => ({ ...h, accept: Object.fromEntries(Object.entries(h.accept ?? {}).filter(([type]) => type !== 'inode/directory')) })).filter((h) => Object.keys(h.accept).length);
  if (web.protocol_handlers) web.protocol_handlers = web.protocol_handlers.filter((h) => !isWebScheme(h.protocol));
  // A shortcut's `apple` and `android` words are the native bakes' (LLP 1133.023 D11).
  if (web.shortcuts) web.shortcuts = web.shortcuts.map(({ apple, android, ...item }) => item);
  if (manifest.share_target) web.share_target = webShareTarget(manifest.share_target, notes);
  for (const member of ['background_color', 'theme_color']) {
    delete web[member];
    const { light, dark } = schemeColours(manifest, member), value = (text) => text && (member === 'background_color' ? parseColour(text, member).hex : text);
    if (light && dark) web[member] = value(light);
    if (dark && value(dark) !== value(light)) (web.color_scheme_dark ??= {})[member] = value(dark);
  }
  if (dir && web.icons) web.icons = publishedIcons(web.icons, dir);
  for (const key of ['file_handlers', 'protocol_handlers', 'shortcuts']) if (!web[key]?.length) delete web[key];
  web.name ??= name;
  web.start_url ??= '/';
  web = webManifestAtBase(web, manifest.host?.web?.base ?? '/');
  // The document's language (`<html lang>`, WCAG 3.1.1). Every app here is in
  // English, so an app that declares none is `en`.
  web.lang ??= 'en';
  return web;
}
export function nativeManifestMetadata(manifest, platform, target = '', env = process.env, development) { return {...(platform !== 'web' ? nativePackageConfig(manifest, configTarget(platform, target), env, development) : {}),app:manifest.app,host:platform === 'android' ? androidHostMetadata(manifest.host?.android) : manifest.host?.[platform]??{},icons:manifest.icons??[],...(platform === 'ios' && manifest.color_scheme_dark?.icons ? {dark_icons:manifest.color_scheme_dark.icons} : {}),...(platform === 'ios' && manifest.alternate_icons?.length ? {alternate_icons:manifest.alternate_icons} : {}),...(manifest.frame_health ? {frame_health:manifest.frame_health} : {}),...(['macos','ios','android'].includes(platform) && manifest.protocol_handlers?.length ? {protocol_handlers:manifest.protocol_handlers} : {}),...(['ios','android'].includes(platform) && manifest.orientation ? {orientation:manifest.orientation} : {}),...(['macos','ios'].includes(platform) && ['light','dark'].includes(manifest.userInterfaceStyle) ? {userInterfaceStyle:manifest.userInterfaceStyle} : {}),...(['macos','ios'].includes(platform) && manifest.categories ? {categories:manifest.categories} : {}),...linkMetadata(manifest, platform)}; }
/** The link claims a binary bakes in (LLP 1038 D8): Apple's derived `applinks:` as signed, so a changed scope alone
 * changes only the origin's file; each Android filter's host and path, so a changed scope is a new APK. */
const linkMetadata = (manifest, platform) => {
  const links = ['macos', 'ios'].includes(platform) ? appleLinkDomains(manifest) : platform === 'android' ? androidLinkFilters(manifest) : [];
  const base = manifest.host?.web?.base ?? '/';
  const webMount = platform !== 'web' && base !== '/' && manifest.app?.origin ? { origin: new URL(manifest.app.origin).origin, base } : null;
  return { ...(links.length ? { links } : {}), ...(webMount ? { webMount } : {}) };
};
let cachedSchema = null;
function schema() {
  return cachedSchema ??= JSON.parse(readFileSync(resolve(ROOT, 'scripts/app.schema.json'), 'utf8'));
}
/** Apps and package implementations share the Maven grammar (LLP 1133.008 D8 item 5). */
export function mavenProblems(value, at) {
  return value === undefined ? [] : validate(value, schema().properties.host.properties.android.properties.maven, at, schema());
}
export function swiftPackagesProblems(value, at, implementation) {
  const root = schema(), remote = root.$defs.swiftPackages;
  if (!implementation || !Array.isArray(value)) return value === undefined ? [] : validate(value, remote, at, root);
  return value.flatMap((item, i) => validate(item, item && Object.hasOwn(item, 'path') ? root.$defs.shippedSwiftPackage : remote.items, `${at}[${i}]`, root));
}
/** The subset of JSON Schema the manifest's schema uses — type, required, properties, additionalProperties, items, minItems, enum, pattern, minLength, oneOf, $ref into $defs — checked by hand so the reader needs no dependency. Every problem in one pass. */
export function validate(value, node, at, root) {
  const problems = [];
  const where = at || '(root)';
  if (node.$ref) {
    const target = node.$ref.replace(/^#\//, '').split('/').reduce((o, k) => o?.[k], root);
    if (!target) return [`${where}: schema reference ${node.$ref} does not resolve`];
    return validate(value, target, at, root);
  }
  if (node.oneOf) {
    const fits = node.oneOf.filter((alt) => validate(value, alt, at, root).length === 0);
    if (fits.length !== 1) problems.push(`${where}: ${JSON.stringify(value)} matches ${fits.length} of the allowed forms (needs exactly one)`);
    return problems;
  }
  const types = node.type ? [].concat(node.type) : null;
  const actual = value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value;
  if (types && !types.includes(actual) && !(types.includes('integer') && Number.isInteger(value))) { problems.push(`${where}: expected ${types.join(' or ')}, got ${actual}`); return problems; }
  if (node.enum && !node.enum.includes(value)) problems.push(`${where}: ${JSON.stringify(value)} is not one of ${node.enum.map((e) => JSON.stringify(e)).join(', ')}`);
  if (typeof value === 'string') {
    if (node.minLength != null && value.length < node.minLength) problems.push(`${where}: shorter than ${node.minLength}`);
    if (node.pattern && !new RegExp(node.pattern).test(value)) problems.push(`${where}: ${JSON.stringify(value)} does not match ${node.pattern}${node['x-hint'] ? `: ${node['x-hint']}` : ''}`);
  }
  if (actual === 'number' && (!Number.isFinite(value) || (node.minimum != null && value < node.minimum) || (node.exclusiveMinimum != null && value <= node.exclusiveMinimum) || (node.maximum != null && value > node.maximum))) problems.push(`${where}: outside the allowed numeric range`);
  if (actual === 'array' && node.minItems != null && value.length < node.minItems) problems.push(`${where}: fewer than ${node.minItems} items`);
  if (actual === 'array' && node.maxItems != null && value.length > node.maxItems) problems.push(`${where}: more than ${node.maxItems} items`);
  if (actual === 'array' && node['x-uniqueModuleTag']) moduleRoster(value, problems);
  if (actual === 'array' && node.items) value.forEach((v, i) => problems.push(...validate(v, node.items, `${at}[${i}]`, root)));
  if (actual === 'object') {
    if (node.maxProperties != null && Object.keys(value).length > node.maxProperties) problems.push(`${where}.${Object.keys(value)[node.maxProperties]}.name: at most ${node.maxProperties} entries`); if (node.propertyNames) for (const key of Object.keys(value)) problems.push(...validate(key, node.propertyNames, `${at}.${key}.name`, root));
    for (const key of node.required ?? []) if (!(key in value)) problems.push(`${where}: missing required ${JSON.stringify(key)}`);
    for (const [key, v] of Object.entries(value)) {
      const sub = node.properties && Object.hasOwn(node.properties, key) ? node.properties[key] : null;
      const path = at ? `${at}.${key}` : key;
      if (sub) problems.push(...validate(v, sub, path, root));
      else if (node.additionalProperties && typeof node.additionalProperties === 'object') problems.push(...validate(v, node.additionalProperties, path, root));
      else if (node.additionalProperties === false) problems.push(`${path}: not a known key`);
    }
  }
  return problems;
}

// rust-toolchain.toml pins the toolchain; an ambient RUSTUP_TOOLCHAIN (`mise exec`
// exports `stable`) would override it with one that lacks the wasm target, and
// Cargo's error names neither. Partial fixture copies carry no toolchain file.
export const PINNED_RUST = existsSync(resolve(ROOT, 'rust-toolchain.toml'))
  ? /^channel\s*=\s*"([^"]+)"/m.exec(readFileSync(resolve(ROOT, 'rust-toolchain.toml'), 'utf8'))?.[1] : null;
let ignoredToolchain = null;

/** Developer entrypoints explicitly bake unsigned-update permission. Direct Cargo/contract bakes default to production; release callers can select it here too.
 * The Rust build scripts spawn `bun`: the one that ran this script's version check leads the child's PATH. */
export function developmentBuildEnv() {
  const env = cargoEnvironment({ ...process.env, EXACT_UPDATE_TRUST: process.env.EXACT_UPDATE_TRUST ?? 'development' });
  const toolchain = env.RUSTUP_TOOLCHAIN;
  if (toolchain && PINNED_RUST && toolchain !== PINNED_RUST && !toolchain.startsWith(`${PINNED_RUST}-`)) {
    if (ignoredToolchain !== toolchain) process.stderr.write(`ignoring RUSTUP_TOOLCHAIN=${toolchain}: rust-toolchain.toml pins ${PINNED_RUST}\n`);
    ignoredToolchain = toolchain;
    delete env.RUSTUP_TOOLCHAIN;
  }
  // process.env looks up Windows names case-insensitively; spreading it into a
  // plain object does not. Preserve Path and emit only one spelling for children.
  const path = env.PATH ?? Object.entries(env).find(([key]) => key.toLowerCase() === 'path')?.[1] ?? '';
  for (const key of Object.keys(env)) if (key !== 'PATH' && key.toLowerCase() === 'path') delete env[key];
  if (process.versions.bun) env.BUN = process.execPath;
  env.PATH = [...(process.versions.bun ? [dirname(process.execPath)] : []), ...path.split(delimiter).filter(Boolean)].join(delimiter);
  return env;
}
/** Rust replacement capability baked into this platform/environment, independent
 * of release cadence and rebuild triggers. @ref LLP 1029.000 §2. */
export function rustPolicy(manifest, platform, environment = 'dev') {
  if (!['web', 'ios', 'macos', 'linux', 'android', 'windows'].includes(platform)) throw new Error(`unknown Rust replacement platform: ${platform}`);
  if (!['dev', 'prod'].includes(environment)) throw new Error(`unknown Rust replacement environment: ${environment}`);
  const policy = manifest.rust;
  if (policy !== undefined) {
    const problems = validate(policy, schema().properties.rust, 'rust', schema());
    if (problems.length) throw new Error(problems.join('\n'));
  }
  const choice = (value) => value === true ? 'auto' : value === false ? 'off' : typeof value === 'string' ? value : value?.mode;
  const surface = policy?.platforms?.[platform];
  let mode = 'auto';
  for (const value of [policy, policy?.[environment], surface, surface?.[environment]]) mode = choice(value) ?? mode;
  if (mode === 'off') return 'off';
  if (['native', 'tiered'].includes(mode) && ['web', 'ios'].includes(platform)) throw new Error(`rust: ${mode} replacement is unavailable on ${platform}; use wasm or off`);
  if (platform === 'web') return 'browser';
  if (mode !== 'auto') return mode;
  return platform === 'ios' || (platform === 'android' && environment === 'prod') ? 'wasm' : 'native';
}

/** Starting the development watcher opts into save-triggered builds; agents
 * can select manual per language and issue an explicit rebuild when ready. */
export function rebuildPolicy(manifest) {
  if (manifest.dev !== undefined) {
    const problems = validate(manifest.dev, schema().properties.dev, 'dev', schema());
    if (problems.length) throw new Error(problems.join('\n'));
  }
  return { rust: 'save', typescript: 'save', ...manifest.dev?.rebuild };
}

/** An app-specific OS opening action, not the app URL or an authentication credential. */
export const developmentURLScheme = (appId) => 'exact2-' + createHash('sha256').update(appId).digest('hex').slice(0, 32);

/** Canonical source ownership, including external apps and shared targets. */
export const appSourceKey = (app) => createHash('sha256').update(realpathSync(app.dir)).digest('hex').slice(0, 24);
/** The private directory receiving documents emitted by actual app build scripts. */
export function bakeOutput(app, env = process.env) {
  return env.EXACT_BAKE_OUTPUT ?? resolve(app.target, 'bake', appSourceKey(app), app.id, env.EXACT_UPDATE_TRUST ?? 'development');
}

/** Read and validate the receipt emitted by the app's actual target/grants bake. */
export function readBake(app, platform, target, directory = bakeOutput(app)) {
  const receipt = JSON.parse(readFileSync(resolve(directory, `${platform}-${target}.json`), 'utf8'));
  const canonical = (v) => v === null || typeof v !== 'object' ? JSON.stringify(v) : Array.isArray(v) ? `[${v.map(canonical).join(',')}]` : `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`).join(',')}}`;
  const id = createHash('sha256').update('exact2 compatibility id v1\n').update(canonical(receipt.inputs)).digest('hex').slice(0, 32);
  if (receipt.id !== id || receipt.inputs.app !== app.id || receipt.inputs.platform !== platform || receipt.target !== target || !receipt.embedded || !Array.isArray(receipt.embedded.assets)) throw new Error(`invalid baked receipt for ${app.id} ${platform} ${target}`);
  return receipt;
}

/** The cards of a build's graph that `names` picks among those its widget and activity generation makes
 * (`plans/`, `activities/` and, for a TypeScript app on Apple, the module pair under `typescript/`;
 * bake/src/widgets.rs), with their bytes. They are not the app's files: each is read from the copy the bake leaves
 * beside its receipt in `directory` and held to the digest the graph lists. */
export function bakedEntryAssets(directory, build, names) {
  const root = resolve(directory, `${build.compat.inputs.platform}-${build.compat.target}.entries`);
  return build.graph.artifacts.filter((card) => names(card.name)).map((card) => {
    const path = resolve(root, card.name);
    const bytes = path.startsWith(root + sep) && existsSync(path) ? readFileSync(path) : null;
    if (!bytes || bytes.length !== card.bytes || buildHash(bytes) !== card.sha256) {
      refuse(`${card.name}: ${path} is not the file the ${build.compat.inputs.platform} bake listed; build again`);
    }
    return { name: card.name, bytes, sha256: card.sha256 };
  });
}

/** Refuse packaging bytes that differ from the binary's complete bake receipt.
 * The usual cause is an edit while the build ran: the bake read one version of a
 * file and packaging copied another. The error's `rebuild` is true, so a build
 * can name its own command (host/apple/build.mjs). */
export function verifyBakeFiles(receipt, plan, assets) {
  const embedded = receipt.embedded;
  const ordered = (cards) => [...cards].sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
  const refuse = (what) => Object.assign(new Error(`the packaged ${what} differ${what === 'plan' ? 's' : ''} from the binary bake receipt: a source changed after the bake read it (an edit while the build ran); build again`), { rebuild: true });
  if (!embedded || !Array.isArray(embedded.assets)
      || embedded.plan?.sha256 !== createHash('sha256').update(plan).digest('hex')
      || embedded.plan?.bytes !== plan.length) {
    throw refuse('plan');
  }
  const copied = new Map(), baked = new Map();
  for (const [index, cards] of [[copied, assets], [baked, embedded.assets]]) for (const card of ordered(cards)) if (!index.has(card.name)) index.set(card.name, card);
  const same = (a, b) => a && b && ['name', 'sha256', 'bytes'].every((key) => a[key] === b[key]);
  const differ = [...new Set([...copied.keys(), ...baked.keys()])]
    .filter((name) => !same(copied.get(name), baked.get(name)));
  if (differ.length) throw refuse(`static files (${differ.slice(0, 3).join(', ')}${differ.length > 3 ? `, ${differ.length - 3} more` : ''})`);
}

// The compiler owns both the loaded files and the bundle requirements. This
// outer receipt is completed after Cargo succeeds; it is not embedded in the
// product whose inputs it describes. @ref LLP 1030 D3/D3a.
const canonicalBuild = (v) => v === null || typeof v !== 'object' ? JSON.stringify(v) : Array.isArray(v) ? `[${v.map(canonicalBuild).join(',')}]` : `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${canonicalBuild(v[k])}`).join(',')}}`;
const buildHash = (v) => createHash('sha256').update(v).digest('hex');
const under = (root, path) => {
  const child = relative(root, path);
  return child === '' || (!isAbsolute(child) && child !== '..' && !child.startsWith('..' + sep));
};
const orderedBuild = (rows) => rows.sort((a, b) => Buffer.compare(Buffer.from(canonicalBuild(a)), Buffer.from(canonicalBuild(b))));
/** A build script's call into the bake: a Contract that does not compile
 * ends the process with its diagnostics as the last thing printed, with no
 * stack after them (LLP 1054 L9); any other failure is thrown on. */
export function contractLast(build) {
  try { return build(); } catch (error) { if (!error?.contract) throw error; console.error(error.message); process.exit(1); }
}
export const HERMES_INSTALLER = resolve(ROOT, 'vendor/ibex/crates/hermes-lean-sys-installer/Cargo.toml');
/** Rust's host triple; cross targets such as iOS are named by their build. */
export function hermesTarget(os = process.platform, cpu = process.arch) {
  const arch = cpu === 'arm64' ? 'aarch64' : cpu === 'x64' ? 'x86_64' : null;
  const suffix = os === 'darwin' ? 'apple-darwin' : os === 'linux' ? 'unknown-linux-gnu' : os === 'win32' && arch === 'x86_64' ? 'pc-windows-msvc' : null;
  return arch && suffix ? `${arch}-${suffix}` : null;
}
/** The selected digest-addressed bundle; acquisition is installer-only. */
export function hermesBundle(target = hermesTarget(), env = process.env) {
  if (!target) throw new Error(`no pinned Hermes bundle target for ${process.platform}/${process.arch}`);
  const support = readFileSync(resolve(ROOT, 'vendor/ibex/crates/hermes-lean-sys/build_support.rs'), 'utf8'), tag = /RELEASE_TAG: &str = "([^"]+)"/.exec(support)?.[1];
  const blocks = [...support.matchAll(/BundlePin \{([\s\S]*?)\n    \}/g)].map(match => match[1]);
  const block = blocks.find(value => new RegExp(`target:\\s*"${target.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}"`).test(value));
  const digest = /sha256:\s*"([0-9a-f]{64})"/.exec(block ?? '')?.[1];
  if (!tag || !digest) throw new Error(`hermes-lean-sys has no pinned bundle for ${target}`);
  const cache = resolve(env.CARGO_HOME ?? resolve(env.HOME ?? homedir(), '.cargo'), 'hermes-lean-sys'), root = resolve(env.HERMES_LEAN_SYS_DIR ?? resolve(cache, tag, digest));
  const host = target === hermesTarget();
  const lean = resolve(root, 'lib', target.endsWith('-windows-msvc') ? 'hermesvmlean_a.lib' : 'libhermesvmlean_a.a'), hermesc = resolve(root, 'bin', target.endsWith('-windows-msvc') ? 'hermesc.exe' : 'hermesc');
  const required = [resolve(root, 'include'), lean, resolve(root, 'hermes-input-receipt.json'), ...(host ? [hermesc] : [])];
  const missing = required.filter(path => !existsSync(path));
  return { target, tag, digest, root, lean, hermesc, installed: missing.length === 0, missing, fix: `cargo run --manifest-path ${HERMES_INSTALLER} -- --target ${target}` };
}
/** Classification roots for Ibex's verified install-once Hermes bundles, whose digest directory is part of the
 * receipt name so a bundle update changes the bake identity, and for each target's own install
 * (`HERMES_LEAN_SYS_DIR_<target>`: the Android build names one), whose files' digests change it. */
export function hermesLeanSysRoots(env = process.env) {
  const requested = resolve(env.HERMES_LEAN_SYS_DIR
    ?? resolve(env.CARGO_HOME ?? resolve(env.HOME ?? homedir(), '.cargo'), 'hermes-lean-sys'));
  const roots = [requested, ...Object.entries(env).filter(([key, value]) => key.startsWith('HERMES_LEAN_SYS_DIR_') && value).map(([, value]) => resolve(value))].flatMap(path => [path, ...(existsSync(path) ? [realpathSync.native(path)] : [])]);
  return [...new Set(roots.flatMap(path => process.platform === 'win32' ? [path,toNamespacedPath(path)] : [path]))];
}
/** The profile a development native build compiles with (Cargo.toml): an
 * Apple app through host/apple/build.mjs, the Linux host by `linuxBuild`.
 * What ships is baked at `release`. */
export const HOST_DEV = 'host-dev';
export const appleFrameSources = ['FrameAutomation.swift', 'FrameBrowser.swift', 'FrameCapture.swift', 'FrameFiles.swift', 'FrameInsets.swift', 'FrameInspector.swift', 'FramePDF.swift', 'FramePrint.swift', 'FrameWindows.swift', 'ScriptMessageQueue.swift'];
const linuxTarget = app => app.hasGpu || gpuModules(app.manifest, 'linux').length ? bakeTarget('linux') : null;
/** The Linux host an agent drives: the app's development executable, or
 * another binary of its Linux crate (`<app>-render`). */
export const linuxBinary = (app, bin = app.crate('linux')) => resolve(app.target, linuxTarget(app) ?? '', HOST_DEV, bin);
/** The command that builds it. An app outside this repo gets the root's profiles on the command line, as its Apple build does (injectedProfiles). */
export const linuxBuild = (app, bin = null, target = linuxTarget(app)) => ['cargo', 'build', ...injectedProfiles(app), '--profile', HOST_DEV, '-p', app.crate('linux'), ...(target ? ['--target', target] : []), ...(bin ? ['--bin', bin] : [])];
/** What an iOS bundle's root holds beside the executable, which a name the same but for case would collide with
 * (expo/exact-build#89): its own files and folders, the static trees (`APPLE_STATIC_TREES`), localizations and icons. */
const BUNDLE_ROOT = new Set(['assets', 'deck', 'shaders', 'exact-metal', 'rust', 'plans', 'typescript', 'activities', 'frameworks', 'plugins',
  'extensions', 'appclips', 'watch', 'info.plist', 'pkginfo', '_codesignature', 'embedded.mobileprovision', 'sc_info', 'receipt.json', 'assets.car', 'metadata.appintents', 'exactsvgfilter.metallib', 'privacyinfo.xcprivacy', 'exactresources']);
const inBundleRoot = (name) => BUNDLE_ROOT.has(name.toLowerCase()) || /\.(lproj|metallib|bundle|framework|appex)$|^appicon.*\.png$/i.test(name);
/** The executable (and Apple bundle) as Xcode and Visual Studio name a project's: the app's name, less what a file name cannot carry (LLP 1030 D2); `windowsFile` is a Windows build's name for a Cargo product. */
export const executableName = (app) => app.displayName.replace(/[<>:"/\\|?*\x00-\x1f]/g, '-').replace(/^[. ]+|[. ]+$/g, '') || app.id.split('.').pop();
/** Match CFBundle's decomposed executable path so codesign excludes the main executable from its resource seal (directory
 * traversal preserves the file name's spelling).
 * `flat`: an iOS or tvOS executable, at the bundle's root, takes an " App" suffix when its name is one of the root's
 * entries (an app called "Assets"), so the app builds; a Mac executable sits alone in Contents/MacOS and keeps its name. */
export const appleExecutableName = (app, flat = false) => {
  const name = executableName(app);
  return (flat && inBundleRoot(name) ? `${name} App` : name).normalize('NFD');
};
/** The associated domains an iOS or iPadOS build signs from the manifest (LLP 1038 D8): the `applinks:` that
 * `handle_links` derives, then the raw `host.ios.associatedDomains` list. */
export const associatedDomains = (app) => [...new Set([...appleLinkDomains(app.manifest), ...rawAppleDomains(app.manifest)])];
/** The App Clip `host.ios.appClip` declares, or null: its bundle id (`<app id>.Clip`, as Xcode names one), its
 * name (the app's) and the executable's name. An App Clip is an app (LLP 1126 D12): the clip bundle runs the whole
 * app under this second identity, using the same executable target. The web build names its id in the origin's
 * `apple-app-site-association` (LLP 1030). */
export const appClip = (app) => {
  const clip = app.manifest.host?.ios?.appClip;
  if (!clip) return null;
  const id = clip.id ?? `${app.id}.Clip`, name = clip.name ?? app.displayName;
  return { id, name, executable: appleExecutableName({ id, displayName: name ?? '' }, true) };
};
export const windowsFile = (app, path) => basename(path) === `${app.crate('windows')}.exe` ? `${executableName(app)}.exe` : basename(path);
export function bakeTarget(platform) {
  if (platform === 'web') return 'wasm32-unknown-unknown';
  if (platform === 'ios') return 'aarch64-apple-ios';
  // Ask the pinned toolchain's rustc for the host triple, which names the build's output folder (the Linux host builds on macOS too); the pinned rustc answers even when rustup has no default.
  const result = spawnSync('rustc', ['-vV'], { cwd: ROOT, env: PINNED_RUST ? { ...process.env, RUSTUP_TOOLCHAIN: PINNED_RUST } : process.env, encoding: 'utf8' });
  const host = /^host: (.+)$/m.exec(result.stdout ?? '')?.[1];
  if (result.status === 0 && host) return host;
  const install = PINNED_RUST ? `run \`rustup toolchain install ${PINNED_RUST}\`` : 'install a Rust toolchain', blind = 'so the build cannot tell which host triple names its output folder';
  const why = result.error ? `could not start (${result.error.message}), ${blind}. Install rustup (https://rustup.rs) or put its \`rustc\` on PATH` : result.status === 0 ? `printed no \`host:\` line, ${blind}. Check that the \`rustc\` on PATH is rustup's` : `failed (${[result.stderr?.trim(), result.signal && `signal ${result.signal}`].filter(Boolean).join('; ') || `exit ${result.status}`}), ${blind}. To fix it, ${install}`;
  throw new Error(`\`rustc -vV\` ${why}, then build again.`);
}
/** Cargo's metadata for a development bake, asked once for a lock and a set of
 * manifests (0.17 s of every build): kept in the target directory with the
 * size and time of the lock, the toolchain file and every path crate's
 * manifest, and asked again when one differs. A production bake asks. */
function bakeMetadata(app, target, env) {
  const args = ['metadata', ...cargoReproducibilityFlags(app), '--format-version', '1', '--filter-platform', target];
  const ask = () => buildCommand('cargo', args, app, env).stdout;
  if (env.EXACT_UPDATE_TRUST === 'production') return JSON.parse(ask());
  const seen = (path) => { try { const info = statSync(path); return [info.mtimeMs, info.size]; } catch { return null; } };
  const fixed = ['Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml', '.cargo/config.toml'].map(file => resolve(app.workspace, file));
  const kept = resolve(app.target, 'bake-metadata', `${buildHash(canonicalBuild([args, app.workspace, env.CARGO_TARGET_DIR ?? null, env.CARGO_BUILD_BUILD_DIR ?? null, env.RUSTUP_TOOLCHAIN ?? null, env.CARGO_HOME ?? null])).slice(0, 16)}.json`);
  try {
    const was = JSON.parse(readFileSync(kept, 'utf8'));
    if (was.watched.every(([path, at]) => canonicalBuild(seen(path)) === canonicalBuild(at))) return was.metadata;
  } catch { /* none kept, or not as it was */ }
  const text = ask(), metadata = JSON.parse(text);
  const watched = [...fixed, ...metadata.packages.filter(p => p.source === null).map(p => p.manifest_path)].map(path => [path, seen(path)]);
  mkdirSync(dirname(kept), { recursive: true });
  writeFileSync(`${kept}.${process.pid}.tmp`, JSON.stringify({ watched, metadata })); renameSync(`${kept}.${process.pid}.tmp`, kept);
  return metadata;
}
/** Where Cargo keeps an Apple variant's generated Rust, whose bytes its receipt checks (LLP 1030.008 D4). */
export function appleVariantBuildDir(app, env) {
  const metadata = buildCommand('cargo', ['metadata', '--no-deps', '--format-version', '1'], app, { ...env, CARGO_TARGET_DIR: app.target });
  return resolve(JSON.parse(metadata.stdout).build_directory, 'variants', app.id);
}
function buildGraph(app, target, kind, env, platform, prepared) {
  const gpu = app.hasGpu, gpuApp = gpuView(app);
  const hostMetadata = prepared?.workspace_root === app.workspace ? prepared : bakeMetadata(app, target, env);
  const declared = gpuModules(app.manifest, target.includes('-tvos') ? 'tvos' : target.includes('-watchos') ? 'watchos' : platform);
  const workspaces = new Map(), cargoGraphs = new Map([[app.workspace, hostMetadata]]);
  const collect = at => {
    const extra = bakeMetadata(at, target, env);
    cargoGraphs.set(at.workspace, extra);
    return extra;
  };
  let metadata = gpuApp !== app && (gpu || declared.some(m => !m.package)) ? joinMetadata(hostMetadata, collect(gpuApp)) : hostMetadata;
  for (const module of declared.filter(m => m.package)) {
    const at = gpuView(app, module), extra = collect(at);
    for (const pkg of extra.packages) if (pkg.name === app.crate(`gpu-${module.name}`)) workspaces.set(pkg.id, at);
    metadata = joinMetadata(metadata, extra);
  }
  const packages = new Map(metadata.packages.map((p) => [p.id, p]));
  const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));
  const root = metadata.packages.find((p) => p.name === app.crate(kind));
  const surface = gpu && metadata.packages.find((p) => p.name === app.crate('gpu'));
  if (!root) throw new Error(`Cargo has no ${app.crate(kind)} target`);
  if (gpu && !surface) throw new Error(`Cargo has no GPU surface ${app.crate('gpu')}`);
  const modules = declared.map(({name}) => metadata.packages.find((p) => p.name === app.crate(`gpu-${name}`))
    ?? (() => { throw new Error(`gpu.modules.${name}: Cargo has no ${app.crate(`gpu-${name}`)}`); })());
  const roles = new Map(), pending = [[root.id, target], ...[surface, ...modules].filter(Boolean).map((pkg) => [pkg.id, target])];
  while (pending.length) {
    let [id, role] = pending.pop();
    const pkg = packages.get(id), node = nodes.get(id);
    if (!pkg || !node) throw new Error(`incomplete Cargo dependency graph: ${id}`);
    if (pkg.targets.some((t) => t.kind.includes('proc-macro'))) role = 'host';
    const known = roles.get(id) ?? new Set(); if (known.has(role)) continue;
    known.add(role); roles.set(id, known);
    for (const dep of node.deps) if (dep.dep_kinds.some((k) => k.kind === null)) pending.push([dep.pkg, role]);
  }
  return { metadata, packages, root, surface, modules, roles, workspaces, cargoGraphs };
}
/** What a build writes, known before Cargo runs. A directory watch excludes these from every inventory. */
const buildOutputs = (app, graph, env) => [app.target, graph.metadata.target_directory, graph.metadata.build_directory,
  env.CARGO_BUILD_BUILD_DIR, env.EXACT_BAKE_OUTPUT, env.EXACT_WINDOWS_OUTPUT, env.EXACT_WEB_DIST ?? webDist(app),
  ...['dist', 'web-dist', 'dist-windows', 'artifacts'].map(name => resolve(app.dir, name))].filter(Boolean).map(path => resolve(path));

/** The backend origin the bake in `baked` selected (its app.module.json), or null for a bake with no TypeScript module. */
export function bakedBackendOrigin(baked) {
  const moduleReceipt = resolve(baked, 'app.module.json');
  return existsSync(moduleReceipt) ? JSON.parse(readFileSync(moduleReceipt, 'utf8')).backendOrigin : null;
}
function completeBuild(app, platform, target, graph, messages, roots, env, prepared = new Map(), generatedInputs = {products:[], watchedDirectories:[]}, privacyManifests = [], since = Infinity, captureBake) {
  const scripts = messages.filter((m) => m.reason === 'build-script-executed' && graph.roles.has(m.package_id));
  const targetDirs = [app.target, graph.metadata.build_directory].map(dir => resolve(dir, target));
  const roleOf = (path) => targetDirs.some(dir => under(dir, path)) ? target : 'host';
  const generated = scripts.map((m) => ({ path: resolve(m.out_dir), pkg: graph.packages.get(m.package_id), role: roleOf(m.out_dir) })).sort((a,b) => b.path.length-a.path.length);
  const rootOutput = generated.find((g) => g.pkg.id === graph.root.id && g.role === target)?.path;
  if (!rootOutput) throw new Error('Cargo did not report the selected target bake output');
  const baked = existsSync(resolve(rootOutput, 'compat.json')) ? rootOutput : env.EXACT_BAKED /* a bake before Cargo keeps the plan and its receipts apart (linked-plan.mjs) */, compat = JSON.parse(readFileSync(resolve(baked, 'compat.json'), 'utf8'));
  if (compat.target !== target || compat.inputs.platform !== platform || compat.inputs.app !== app.id) throw new Error('actual bake receipt names another target, platform or app');
  const bundleGraph = JSON.parse(readFileSync(resolve(baked, 'artifacts.json'), 'utf8'));
  const backendOrigin = bakedBackendOrigin(baked);
  // Recreate packaging outputs from Cargo's actual bake, even on a cache hit.
  // A build script must never watch its own receipt: writing it dirties every next build.
  const stem = `${platform}-${target}`;
  for (const [file, suffix] of [['compat.json', '.json'], ['app.plan', '.plan'], ['artifacts.json', '.artifacts.json']]) writeFileSync(resolve(env.EXACT_BAKE_OUTPUT, stem + suffix), readFileSync(resolve(baked, file)));
  // A development bake's source map, for the agent driver only (LLP 1012.001.000 D6); none is carried stale.
  const map = resolve(baked, 'app.plan.map.json'), mapCopy = resolve(env.EXACT_BAKE_OUTPUT, stem + '.plan.map.json');
  if (existsSync(map)) writeFileSync(mapCopy, readFileSync(map)); else rmSync(mapCopy, { force: true });
  const replaced = new Set(['app.plan','compat.json','artifacts.json'].map((n) => resolve(rootOutput,n)));
  const packages = [...graph.roles.keys()].map((id) => graph.packages.get(id));
  const locations = packages.map((p) => ({ path: dirname(p.manifest_path), name:`crate:${p.name}@${p.version}` })).sort((a,b) => b.path.length-a.path.length);
  const hermesLeanRoots = hermesLeanSysRoots(env);
  // Index roots once; each input walks ancestors to the nearest declaring root.
  const rootsAt = (roots) => { const at = new Map(); for (const root of roots) if (!at.has(root.path)) at.set(root.path, root); return at; };
  // Each installed direct dependency, where it is installed and where its files really are: Bun links each file of a
  // file: package outside the app (a compiler reads the source), and copies one inside it into node_modules.
  const dependencies = directDependencies(app.dir).flatMap(({ name, root }) => [realpathSync(root), dirname(realpathSync(resolve(root, 'package.json')))].map(path => ({ path, name }))).sort((a,b) => b.path.length-a.path.length);
  const generatedAt = rootsAt(generated), locatedAt = rootsAt(locations), installedAt = rootsAt(dependencies);
  const rootOf = (roots, path) => { for (let at = path; ; at = dirname(at)) { const root = roots.get(at); if (root || dirname(at) === at) return root; } };
  // A path outside every root a package's compile or build script names (`../../.env` beside a path dependency's own
  // repository) is named from that package, with `/` on every host.
  const outsideName = (path, pkg) => `crate:${pkg.name}@${pkg.version}/${relative(dirname(pkg.manifest_path),path).split(sep).join('/')}`;
  const nameOf = (path, declarer = null) => {
    path = sourcePath(resolve(path));
    const made = rootOf(generatedAt, path);
    if (made) return `generated:${made.pkg.name}:${made.role}/${relative(made.path,path)}`;
    const pkg = rootOf(locatedAt, path);
    if (pkg) return `${pkg.name}/${relative(pkg.path,path)}`;
    const hermesLeanRoot = hermesLeanRoots.find(root => under(root,path));
    if (hermesLeanRoot) return `hermes-lean-sys/${relative(hermesLeanRoot,path)}`;
    if (under(LIBRARY_CACHE,path)) return `package-library/${relative(LIBRARY_CACHE,path)}`; // by its hash and target (package-libraries.mjs)
    const installed = rootOf(installedAt, path);
    if (installed) return `package/${installed.name}/${relative(installed.path,path)}`;
    if (under(app.dir,path)) return `app/${relative(app.dir,path)}`;
    if (under(ROOT,path)) return `exact/${relative(ROOT,path)}`;
    if (under(graph.metadata.workspace_root,path)) return `workspace/${relative(graph.metadata.workspace_root,path)}`;
    if (declarer) return outsideName(path, declarer);
    throw new Error(`compiler input has no captured source identity: ${path}`);
  };
  const inventories = notificationServiceBuildInventory(app.dir, compat.inputs.notificationService, nameOf);
  const hashes = inputHashes(app, env), optionalInputs = new Set();
  const watchOutputs = [...buildOutputs(app, graph, env), env.OUT_DIR, baked, ...scripts.map(script => script.out_dir)].filter(Boolean).map(path => resolve(path));
  const {inputs, absent, directories, links, add} = buildInputCollector({outputs:watchOutputs, nameOf, hashes, replaced});
  const sourceInputs = new Set(['assets', 'deck'].map(path => resolve(app.dir, path)).concat(shaderRoots(app)));
  const normalizeEnv = ([key,value]) => [key, value == null ? null : ['OUT_DIR','CARGO_MANIFEST_DIR'].includes(key) ? nameOf(value) : buildHash(value)];
  const units = [], usedPackages = new Set();
  for (const m of messages.filter((m) => m.reason === 'compiler-artifact' && !m.target.kind.includes('custom-build') && graph.roles.has(m.package_id))) {
    const role = roleOf(m.filenames[0]); if (!graph.roles.get(m.package_id).has(role)) continue;
    usedPackages.add(m.package_id);
    const dep = readFileSync(unitDepInfo(m,m.cargo.workspace,m.cargo.metadata), 'utf8');
    for (const path of compilerPaths(dep,m.cargo.workspace)) add(path, false, graph.packages.get(m.package_id));
    const environment = dep.split('\n').filter((s) => s.startsWith('# env-dep:')).map((s) => { const pair=s.slice(10),at=pair.indexOf('=');return at<0?[pair,null]:[pair.slice(0,at),pair.slice(at+1)]; }).map(normalizeEnv);
    units.push({package:graph.packages.get(m.package_id).name,role,target:m.target.name,kind:m.target.kind,features:m.features,profile:m.profile,environment});
  }
  const builders = [];
  // The script's stdout: `output` beside `out`, or `run/stdout` in Cargo's new build-dir layout (the web toolchain's).
  const scriptOutput = (m) => readFileSync([resolve(m.out_dir,'../output'), resolve(m.out_dir,'../run/stdout')].find(existsSync) ?? resolve(m.out_dir,'../output'),'utf8');
  // A Contract file the root crate's bake reads is a plan input. The `rust.data` crate's build script reads the same
  // Contract files to write the view's records as Rust structs: only their source signatures cross into its behaviour,
  // and the plan's `requires.sources` compares those with the cohort's, so the Contract files are not its binary's
  // evidence. Anything else it watches is, though the root reads it too (LLP 1030.007 D3).
  const watched = (m, pkg) => scriptOutput(m).split('\n').flatMap(line => { const w = /^cargo::?(?:rerun-if-changed|metadata=exact-optional-input)=(.*)$/.exec(line); return w ? [resolve(dirname(pkg.manifest_path), w[1])] : []; });
  const contractInputs = new Set(scripts.filter(m => m.package_id === graph.root.id).flatMap(m => watched(m, graph.root)).filter(path => path.endsWith('.contract')));
  const dataCrate = app.manifest?.rust?.data?.crate;
  for (const m of scripts) {
    if(!usedPackages.has(m.package_id))continue;
    const role = roleOf(m.out_dir); if (!graph.roles.get(m.package_id).has(role)) continue;
    const pkg = graph.packages.get(m.package_id);
    const compilers = messages.filter(unit => unit.reason === 'compiler-artifact' && unit.package_id === pkg.id && unit.cargo === m.cargo && unit.target.kind.includes('custom-build'));
    if (!compilers.length) throw new Error(`Cargo did not report compiler inputs for ${pkg.name}'s build script`);
    for (const compiler of compilers) {
      const dep = readFileSync(unitDepInfo(compiler,compiler.cargo.workspace,compiler.cargo.metadata), 'utf8');
      for (const path of compilerPaths(dep,compiler.cargo.workspace)) add(path, false, pkg);
    }
    const output = scriptOutput(m); const environment = [];
    if (resolve(m.out_dir) === rootOutput && baked === rootOutput) captureBake?.(baked, output, compat.embedded?.plan?.sha256);
    for (const line of output.split('\n')) {
      const changed = /^cargo::?(rerun-if-changed|metadata=exact-optional-input)=(.*)$/.exec(line);
      if (changed) sourceInputs.add(resolve(dirname(pkg.manifest_path), changed[2]));
      // The app's plan/manifest/static watches are inputs of replaceable
      // artifacts. Its generated entry and typed metadata are binary inputs.
      // Windows freshness also needs the replaceable sources, outside the binary fingerprint.
      // An optional design the app's own bake looked for and did not find (Cargo
      // does not watch it) is a replaceable input too, kept for its existence.
      const path = changed && resolve(dirname(pkg.manifest_path), changed[2]);
      if (changed && pkg.id === graph.root.id && platform !== 'windows' && changed[1] === 'metadata=exact-optional-input') optionalInputs.add(path);
      else if (changed && pkg.id !== graph.root.id && !shaderRoots(app).some(root => under(root, path)) && !(pkg.name === dataCrate && contractInputs.has(path))) add(path, true, pkg);
      const variable = /^cargo::?rerun-if-env-changed=(.*)$/.exec(line)?.[1];
      if (variable && !variable.startsWith('EXACT_') && !['OUT_DIR','CARGO_MANIFEST_DIR'].includes(variable)) environment.push(normalizeEnv([variable,env[variable]??null]));
    }
    // A linked native archive is an input too; Rust dep-info cannot name its C/ObjC bytes.
    for (const raw of m.linked_paths) {
      const dir = raw.replace(/^native=/, '');
      if (under(resolve(m.out_dir), resolve(dir))) { for (const file of readdirSync(dir)) if (/\.(a|o|dylib|so|lib|obj|dll)$/.test(file)) add(resolve(dir,file)); }
      else if (under(LIBRARY_CACHE, resolve(dir))) add(resolve(dir)); // a package's library, which the product carries
    }
    builders.push({package:pkg.name,role,cfgs:m.cfgs,environment:orderedBuild(environment),libraries:m.linked_libs,env:m.env.filter(([key])=>!key.startsWith('EXACT_')).map(normalizeEnv)});
  }
  for (const pkg of packages) if(usedPackages.has(pkg.id))add(pkg.manifest_path);
  for (const workspace of graph.cargoGraphs.keys()) for (const file of ['Cargo.toml', 'Cargo.lock']) add(resolve(workspace, file));
  for (const file of packageGpuInputs(app.manifest)) add(file);
  add(resolve(app.dir,'.exact/backend-origin'),true); // the bake's backend selection, by bytes or absence
  for (const file of app.manifest?.env?.length ? ['.env.local', '.env'] : []) add(resolve(app.dir, file), true); // its settings' files (LLP 1153 D4), likewise
  // Watch absent art without a missing Cargo input that dirties every build.
  if (app.manifest.game) add(resolve(app.dir, 'art'), true);
  if (app.manifest.game?.render && graph.surface) {
    add(resolve(app.dir, 'render/Cargo.toml'));
    add(resolve(app.dir, 'render/src'), true);
    add(resolve(app.dir, 'render/build.rs'), true);
  }
  if (platform === 'macos' || platform === 'ios') {
    add(resolve(app.dir, 'Package.resolved'), true);
    add(resolve(ROOT, 'host/apple/privacy.mjs'));
    const os = target.includes('-tvos') ? 'tvos' : platform, implementations = appleImplementations(app.dir, os, bundleGraph.extensions ?? {}, bundleGraph.contractSources ?? []);
    privacyManifests.push(...implementations.map(p => capturePrivacyManifest(p.privacyManifest)));
    inventories.push(...swiftPackageInventories(app, implementations, os));
    const packageRoot=resolve(ROOT,'host/apple');
    const swiftEnv = {...env, EXACT_APP_COMPOSITION: compat.inputs.store.L === '0' ? 'embedded' : 'updating'}; delete swiftEnv.SDKROOT;
    // Cache SwiftPM's description by manifest, composition and source inventory.
    const tree=(dir)=>readdirSync(dir,{withFileTypes:true}).flatMap((e)=>e.isDirectory()?tree(resolve(dir,e.name)):[resolve(dir,e.name)]).sort();
    const described=resolve(app.target,'apple-swift',`package-${buildHash(canonicalBuild([readFileSync(resolve(packageRoot,'Package.swift'),'utf8'),swiftEnv.EXACT_APP_COMPOSITION,swiftEnv.EXACT_TESTS??null,swiftEnv.EXACT_WIDGET_GALLERY??null,tree(resolve(packageRoot,'Sources')).map((f)=>relative(packageRoot,f))])).slice(0,16)}.json`);
    if(!existsSync(described)) {
      mkdirSync(dirname(described),{recursive:true});
      writeFileSync(`${described}.${process.pid}.tmp`,buildCommand('swift',['package','--package-path',packageRoot,'describe','--type','json'],app,swiftEnv).stdout);
      renameSync(`${described}.${process.pid}.tmp`,described);
      const kept=readdirSync(dirname(described)).filter((f)=>/^package-[0-9a-f]{16}\.json$/.test(f)).map((f)=>resolve(dirname(described),f)).sort((a,b)=>statSync(b).mtimeMs-statSync(a).mtimeMs);
      for(const old of kept.slice(6))rmSync(old,{force:true});
    }
    const swift=JSON.parse(readFileSync(described,'utf8'));
    swiftTargetInputs(swift,packageRoot,platform==='ios'?'ExactIOS':'ExactMac',add);
    add(resolve(packageRoot,'Package.swift'));add(resolve(packageRoot,'webarm/WebArm.swift'));for (const file of appleFrameSources) add(resolve(packageRoot, 'webarm', file));add(resolve(packageRoot,'videoarm/VideoArm.swift'));add(resolve(packageRoot,'videoarm/PictureInPicture.swift'));add(resolve(packageRoot,'videoarm/VideoBackgroundPlayback.swift'));add(resolve(packageRoot,'build.mjs'));add(resolve(packageRoot,'assets.mjs'));add(resolve(packageRoot,'bundle.mjs'));add(resolve(packageRoot,'extensions.mjs'));add(resolve(packageRoot,'widgets.mjs'));add(resolve(packageRoot,'intents.mjs'));add(resolve(packageRoot,'controls.mjs'));
    const entries=platform==='ios'&&(app.manifest.widgets?.length||app.manifest.live_activities?.length); if(entries)add(resolve(packageRoot,'widget'),true); if(entries||env.EXACT_WIDGET_GALLERY==='1')add(resolve(packageRoot,'Sources/ExactSnapshot'),true);
  }
  if(platform==='web') {
    for(const path of [...Object.values(webHostFiles('base','rust','gpu',...(gpuModules(app.manifest,'web').length?['gpuModules']:[]),...(app.manifest.game?.render?.workers===true?['gpuJobs']:[]))).filter(path => !path.startsWith('target/web-host/')),...hostModuleSources(ROOT),'host/web-js/glue.mjs','host/web-js/agent-gate.mjs','scripts/app.mjs','scripts/rust.mjs',...SHELL_SOURCES,'host/web/build.mjs','package.json','bun.lock']) add(resolve(ROOT,path));
    if (existsSync(resolve(app.dir, 'app.ts'))) {
      // The TS producer is a build dependency, outside the runtime Cargo graph.
      // Its canonical API declaration still determines the accepted app module.
      add(resolve(ROOT, 'vendor/ibex/crates/ibex2/src/bindings/storage.d.ts'));
      for (const path of [...Object.values(webHostFiles('module')).filter(path => !path.startsWith('target/web-host/')), ...MODULE_PRELUDE]) add(resolve(ROOT, path));
    }
    if (existsSync(resolve(app.dir, 'app.ts')) || /^\s*(?:fs\.|sqlite\.)/m.test(compat.inputs.grantCeiling ?? '')) {
      for (const path of [...Object.values(webHostFiles('storage')),
        'package.json', 'bun.lock', 'node_modules/@sqlite.org/sqlite-wasm/package.json']) add(resolve(ROOT, path));
    }
  }
  const nativeResources = ['macos', 'ios'].includes(platform) ? nativeResourceInventory(app, null, platform) : []; // `host.<platform>.resources` (iOS's serve tvOS): an edit is a new binary
  const assetCatalogApp = ['macos', 'ios'].includes(platform) ? { dir: app.dir, platform: target.includes('-tvos') ? 'tvos' : platform, appleIcons: bundleGraph.appleIcons ?? [], manifest: { host: app.manifest.host, alternate_icons: app.manifest.alternate_icons } } : null;
  const appleAssetCatalogs = assetCatalogApp ? appleAssetCatalogInventory(assetCatalogApp, assetCatalogApp.platform) : [];
  if (assetCatalogApp) for (const path of [resolve(app.dir, platform, 'modules'), resolve(app.dir, 'modules/apple')]) {
    if (existsSync(path)) directories.set(nameOf(path), {path, names: directoryInputNames(path, watchOutput(watchOutputs))});
    else absent.set(nameOf(path), path);
  }
  for (const entry of appleAssetCatalogs) add(resolve(app.dir, entry.path));
  // The launch screen's picture: its bytes are the binary's, and packaging draws the ones recorded.
  const launchImage = platform === 'ios' ? launchImageInventory(app) : null;
  const picture = platform === 'android' ? app.manifest.host?.android?.launchImage : launchImage;
  for (const src of [picture?.src, picture?.color_scheme_dark?.src, ...(platform === 'windows' ? (app.manifest.icons ?? []).map(i => i.src) : [])]) if (src) add(resolve(app.dir, src), platform === 'windows'); if (platform === 'windows') for (const f of ['scripts/app-icons.mjs', 'host/windows/build.mjs']) add(resolve(ROOT, f));
  const metadata={...(appleAssetCatalogs.length ? {appleAssetCatalogs} : {}),...(launchImage ? {launchImage} : {}),...(nativeResources.length ? {nativeResources} : {}),...(env.EXACT_APPLE_EXTENSIONS!==undefined?{appleExtensions:env.EXACT_APPLE_EXTENSIONS.split(',').filter(Boolean)}:{}),...(platform === 'windows' && env.EXACT_WINDOWS_ICON_RES && existsSync(env.EXACT_WINDOWS_ICON_RES) ? {windowsIcon:buildHash(readFileSync(env.EXACT_WINDOWS_ICON_RES))} : {}),...nativeManifestMetadata(app.manifest, platform, target, env, compat.embedded?.trust !== 'production'),delivery:compat.delivery,store:compat.inputs.store,keys:compat.inputs.keys};
  const configuration={target,units:orderedBuild([...new Map(units.map(u=>[canonicalBuild(u),u])).values()]),builders:orderedBuild([...new Map(builders.map(u=>[canonicalBuild(u),u])).values()]),rustc:buildCommand('rustc',['-vV'],app,env).stdout,flags:{...Object.fromEntries(['RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','MACOSX_DEPLOYMENT_TARGET','IPHONEOS_DEPLOYMENT_TARGET','TVOS_DEPLOYMENT_TARGET','WATCHOS_DEPLOYMENT_TARGET'].map((k)=>[k,env[k]??null])),...(env.EXACT_WEB_LINK?{EXACT_WEB_LINK:env.EXACT_WEB_LINK}:{}),...(env.EXACT_WEB_SIZE?{EXACT_WEB_SIZE:env.EXACT_WEB_SIZE}:{}),...windowsFlagFingerprint(platform,target,env,[...graph.cargoGraphs.keys()])}};
  for (const captured of privacyManifests) {
    const name = nameOf(captured.path); inputs.delete(name); absent.delete(name);
    if (captured.bytes === null) absent.set(name, captured.path); else inputs.set(name, { name, path: captured.path, sha256: buildHash(Buffer.from(captured.bytes, 'base64')) });
  }
  const files=[...inputs.values()].sort((a,b)=>a.name<b.name?-1:a.name>b.name?1:0);
  const fingerprint = {
    directories:orderedBuild([...directories].map(([name, {names}]) => ({name, names}))),
    links:orderedBuild([...links.values()].map(({name, target}) => ({name, target}))),
    files:files.map(({name, sha256}) => ({name, sha256})),
    absent:[...absent.keys()].sort(), inventories:inventories.map(({name,kind,identity})=>({name,kind,identity})), configuration, metadata,
  };
  const sourceInputsRecord = binarySourceInputs({files, directories, absent, links, inventories, metadata}, [
    {name:'app',path:app.dir}, {name:'exact',path:ROOT}, {name:'workspace',path:graph.metadata.workspace_root},
    ...packages.filter(pkg => pkg.source === null).map(pkg => ({name:'workspace',path:graph.metadata.workspace_root, contains:dirname(pkg.manifest_path)})),
  ], watchOutputs);
  const products=roots.flatMap((r)=>messages.filter((m)=>m.reason==='compiler-artifact'&&m.package_id===r.package&&m.target.name===r.name).flatMap((m)=>m.filenames)).filter((p)=>!p.endsWith('.d')&&!p.endsWith('.dSYM')).map((path)=>prepared.get(path)??path).map((path)=>{const info=statSync(path);return {path,bytes:info.size,sha256:hashes.of(path,info)};})
    .concat(generatedInputs.products);
  hashes.save();
  const sourceRecord = platform === 'windows' ? {sourceInputs:bakeSourceInputs(app, sourceInputs, watchOutputs)} : {};
  return {version:1,backendOrigin,...sourceRecord,watchedDirectories:[...packageDirectories([...sourceInputs],watchOutputs,since), ...generatedInputs.watchedDirectories],...(platform==='android'?{androidOut:baked}:{}),...(env.EXACT_RUST_BUNDLE?{rust:resolve(baked,'rust')}:{}),...(optionalInputs.size?{optionalInputs:[...optionalInputs].sort()}:{}),...(baked!==rootOutput?{linkedPlan:baked,linkedInputs:linkedInputs(baked)}:{}),...bakedSettings(baked,app.dir),trust:env.EXACT_UPDATE_TRUST??'development',compat,graph:bundleGraph,binary:{sourceInputs:sourceInputsRecord,...(privacyManifests.length ? {privacyManifests} : {}),...(assetCatalogApp ? {assetCatalogApp} : {}),...(nativeResources.length ? {nativeResourceApp:{dir:app.dir,manifest:app.manifest,platform}} : {}),sha256:buildHash(canonicalBuild(fingerprint)),...fingerprint,inventories,inputs:files,watchOutputs,links:[...links.values()],directories:[...directories.values()],missing:[...absent.values()]},products};
}
// The permanent companion inode owns exclusion; the JSON claim is only its diagnostic record.
export function claimBuildOutput(app, path) {
  mkdirSync(resolve(path, '..'), { recursive: true });
  let unlock;
  try { unlock = takeLock(`${path}.flock`, { waitMs: 0 }); }
  catch (error) {
    if (error.code !== 'ELOCKED') throw error;
    let held = 'another build'; try { held = readFileSync(path, 'utf8').trim(); } catch {}
    throw new Error(`Apple build busy for ${app.id}: ${held} (${path})`);
  }
  try { writeFileSync(path, JSON.stringify({ pid: process.pid, app: app.id, source: realpathSync(app.dir), started: new Date().toISOString() }) + '\n'); }
  catch (error) { unlock(); throw error; }
  let held = true;
  const release = () => {
    if (!held) return;
    held = false; process.removeListener('exit', release);
    try { rmSync(path, { force: true }); } finally { unlock(); }
  };
  process.once('exit', release);
  return release;
}
/** A claim on an output several apps share and each holds briefly (the Swift
 * scratch): wait for a live owner instead of refusing. `waiting` hears the
 * owner's app once. */
export function awaitBuildOutput(app, path, waiting) {
  const pause = new Int32Array(new SharedArrayBuffer(4));
  for (let told = false; ; Atomics.wait(pause, 0, 0, 200)) {
    try { return claimBuildOutput(app, path); }
    catch (error) {
      if (!/^Apple build busy for /.test(error.message)) throw error;
      // The message carries the owner's claim: its app, not the one waiting.
      if (!told) { told = true; waiting?.(/"app":"([^"]+)"/.exec(error.message)?.[1] ?? 'another app'); }
    }
  }
}
export function claimLive(text) {
  let claim;
  try { claim = JSON.parse(text); } catch { return true; } // unreadable: never guess
  if (!Number.isSafeInteger(claim.pid) || claim.pid <= 0) return true;
  try { process.kill(claim.pid, 0); } catch (error) { if (error.code === 'ESRCH') return false; } // gone (EPERM: alive, another user's)
  const ps = spawnSync('ps', ['-o', 'stat=', '-o', 'lstart=', '-p', String(claim.pid)], { encoding: 'utf8', env: { ...process.env, LC_ALL: 'C' } });
  const [status, ...since] = (ps.stdout ?? '').trim().split(/\s+/);
  if (ps.status === 0 && status.startsWith('Z')) return false;
  const started = Date.parse(since.join(' '));
  if (ps.status !== 0 || !Number.isFinite(started)) return true; // running, and `ps` cannot say since when: never guess
  return !(started > Date.parse(claim.started) + 1000); // `lstart` has whole seconds: a holder started after its claim is a reused pid
}
export { cargoLibraryTarget } from './cargo-dep-info.mjs';
export const cargoProductClaims = (app, target, units) => [...new Set(units.map(unit =>
  resolve(app.target, target.endsWith('-linux-android') ? '.android-cargo-locks' : '.apple-cargo-locks', target, `lib${unit.name.replace(/-/g, '_')}.lock`)))].sort();

/** What an app's bake watches besides its sources (its asset roots that exist, whether a backend origin is chosen, which of the settings files `.env.local` and `.env` exist); unset, a missing one stays an input where the app holds its build output, and every build reruns the script and relinks (bake/src/receipt/watch.rs). Every baking build passes it. `app`: its `dir`, `manifest`. */
export const bakeWatchEnv = app => ({ EXACT_ASSET_ROOTS: ['assets', 'deck', ...(app.manifest.game ? [] : ['gpu/shaders'])].filter(root => (root === 'assets' && app.manifest.game && (app.manifest.game.assets === true || existsSync(resolve(app.dir, 'art')))) || existsSync(resolve(app.dir, root))).join(','), EXACT_BACKEND_SELECTION: existsSync(resolve(app.dir, '.exact/backend-origin')) ? 'present' : 'absent', EXACT_ENV_FILES: ['.env.local', '.env'].filter(file => existsSync(resolve(app.dir, file))).join(',') });
/** The dev loop's bake driver (host/web/dev.mjs): an app's `<app>-dev` bin (`devBin`), else `exact-dev`, on host-dev (seconds after an edit, not release's minute), with `bakeWatchEnv` (nothing rebuilt when nothing changed): its cargo args before `--`, cwd and env over `env`. */
export const devBinRun = (app, devBin, env) => ({ args: ['run', '-q', ...(devBin ? injectedProfiles(app) : []), '--profile', HOST_DEV, '-p', devBin ? app.crate('web') : 'exact-web', '--bin', devBin ?? 'exact-dev'], cwd: devBin ? app.workspace : ROOT, env: { ...env, ...bakeWatchEnv(app) } });
/** Build the target and optional GPU, returning Cargo's actual receipt. `check` builds no linked product; `options.kind` selects a crate kind independently of the receipt's platform. */
export function buildBake(app, platform, target, options = {}) {
  const started = Date.now();
  launchModules(app.dir, app.manifest, [options.kind === 'android' ? 'android' : platform]);
  // `kind` names another crate for the platform's cohort: Android's Canvas host bakes as Linux from `<app>-android`.
  const kind=options.kind??platformCrateKind(app.dir,platform), apple=['apple','ios','macos','tvos'].includes(kind);
  let env=withHostDeployment({...process.env,...options.env});env.CARGO_TARGET_DIR=app.target;env.EXACT_BAKE_OUTPUT=options.output??bakeOutput(app,env);
  env.EXACT_RUST_BINDINGS = '1';
  const privacyManifests = apple ? [capturePrivacyManifest(resolve(app.dir, 'PrivacyInfo.xcprivacy'))] : [], watch = target.includes('apple-watchos');
  if(platform==='web'||watch){env=webToolchainEnv(env,{linksWasm:target==='wasm32-unknown-unknown'&&!options.check});refuseStdLockfile(env,app.dir,app.name);}
  if(app.manifest.game)env=gameCargoEnv(env);if(options.analysis && env.EXACT_UPDATE_TRUST==='production')env.EXACT_BAKE_ANALYSIS='1';else delete env.EXACT_BAKE_ANALYSIS;
  mkdirSync(env.EXACT_BAKE_OUTPUT,{recursive:true});
  if(platform!=='web')prepareLibrary(app.dir,target); // a package's library, fetched and checked before Cargo links it (LLP 1154 D3)
  const rustBundle=prepareRustBundle(app,platform,target,env);if(rustBundle)env.EXACT_RUST_BUNDLE=rustBundle;
  const native=platform==='web'?null:nativeSource(app,env); // what the binary compiles its Rust from (Swappable::with_native)
  if(native)env.EXACT_NATIVE_SOURCE=native;else delete env.EXACT_NATIVE_SOURCE;
  const prepared = app.prepare?.(true, { target, env });
  if (apple && app.manifest.variant) env.CARGO_BUILD_BUILD_DIR = appleVariantBuildDir(app, env);
  const graph=buildGraph(app,target,kind,env,platform,prepared),messages=[],roots=[];
  // Production-profile game bakes (web, Apple, release Linux, deploy) hold the
  // logic to determinism lints; the gpu-dev loop runs them in its preceding check.
  if(app.manifest.game&&(options.profile??'')!=='gpu-dev')lintGame(app.dir,app.manifest.game,{env});
  const gpuPackage=(pkg)=>pkg.id===graph.surface?.id||graph.modules.some((m)=>m.id===pkg.id), moduleProducts={}, preparedProducts=new Map();
  let generatedInputs = {products:[], watchedDirectories:[]};
  delete env.EXACT_GPU_PRODUCT; delete env.EXACT_GPU_MODULES; delete env.EXACT_GPU_WEB_PRODUCTS; delete env.EXACT_BAKE_INPUTS;
  if (options.part && !bindGpuProduct(options.profile, env.EXACT_UPDATE_TRUST) && graph.surface) {
    const extension = target.includes('apple') ? 'dylib' : target.includes('windows') ? 'dll' : 'so';
    env.EXACT_GPU_DEVELOPMENT = `lib${cargoLibraryTarget(graph.surface).name.replaceAll('-','_')}.${extension}`;
  } else delete env.EXACT_GPU_DEVELOPMENT;
  if (options.part && (kind !== 'linux' || bindGpuProduct(options.profile, env.EXACT_UPDATE_TRUST))) throw new Error('partial bakes require development gpu-dev Linux');
  const selected = bakeSelection(graph, options.part).map(pkg => {
    const unit = pkg.id === graph.root.id && ['linux','windows'].includes(kind) ? pkg.targets.find(t => t.kind.includes('bin')) : cargoLibraryTarget(pkg);
    if (!unit) throw new Error(`Cargo has no buildable target for ${pkg.name}`);
    return {pkg, unit};
  });
  const windowsCrt=windowsCrtMode(platform,target,options.profile,selected.map(({pkg})=>({name:pkg.name,cwd:(graph.workspaces.get(pkg.id)??(gpuPackage(pkg)?gpuView(app):app)).workspace})),env,cwd=>cargoReproducibilityFlags(app,cwd));
  if(windowsCrt)env.EXACT_WINDOWS_CRT=windowsCrt;else delete env.EXACT_WINDOWS_CRT; options.beforeBuild?.({staticCrt:windowsCrt==='static'});
  const releases = [];
  try {
    if (apple || kind === 'android' || ['web', 'windows'].includes(platform)) for (const path of cargoProductClaims(app, target, selected.map(({unit}) => unit))) {
      releases.push(awaitBuildOutput(app, path, owner => console.error(`waiting for the ${platform} build of ${owner}`)));
    }
  for(const {pkg,unit} of selected) {
    if (pkg.id === graph.root.id && pkg.targets.some(t => t.kind.includes('custom-build'))) env.EXACT_BAKE_PACKAGE_DIR = realpathSync(dirname(pkg.manifest_path));
    const profile = (gpuPackage(pkg) ? options.gpuProfile : null) ?? options.profile ?? (platform === 'web' ? 'web' : 'release');
    refreshCargoRustBindings(env.CARGO_TARGET_DIR,target,profile,[...graph.packages.values()],env,graph.metadata.build_directory);
    // The GPU bake can create the first asset directory (for a typed level).
    Object.assign(env, bakeWatchEnv(app));
    // The app's own web artifact builds std for size; a GPU crate keeps the toolchain's std.
    const sized=platform==='web'&&!gpuPackage(pkg);
    // An Apple app's crate is an rlib to Cargo, so `--workspace` builds type-check it without
    // bundling its whole dependency graph into a 700 MB archive nobody reads. The archive the
    // app links is asked for here, where it is built to be launched.
    const archive=apple&&pkg.id===graph.root.id, at=graph.workspaces.get(pkg.id)??(gpuPackage(pkg)?gpuView(app):app);
    const whole=wholeProgram(kind,options.profile??'release');
    const args=[archive?'rustc':options.check?'check':'build',...(archive?['--crate-type','staticlib']:[]),...cargoReproducibilityFlags(at),...injectedProfiles(at),...whole,...(sized||watch?WEB_STD:[]),...(target==='wasm32-unknown-unknown'?wasmRemapFlags(at,sized?WEB_TOOLCHAIN:null):[]),'-p',pkg.name,'--target',target,'--profile',profile,...(['linux','windows'].includes(kind)&&pkg.id===graph.root.id?['--bin',unit.name]:['--lib']),...(gpuPackage(pkg)?['--config',`profile.${profile}.strip=false`]:[]),'--message-format=json-render-diagnostics'];
    const outputs = buildOutputs(app,graph,env);
    delete env.EXACT_BAKED;
    if (archive && options.link && !env.EXACT_RUST_BUNDLE && linkable(app,pkg)) {
      env.EXACT_BAKED = bakeOutside(app,platform,target,env,dir =>
        buildCommand('cargo',['build',...args.slice(3)],at,{...env,EXACT_BAKED:dir},'inherit'),
      {cargoArgs:[...whole,'--profile',profile],outputs});
    }
    const android = kind === 'android' && pkg.id === graph.root.id && options.androidPayload;
    if (android && app.manifest.game) generatedInputs = inputProducts(['app.json', 'keys.json', 'surfaces.json'].map(file => resolve(app.dir, '.shells', file)), app.dir, outputs);
    const recordInputs = pkg.id === graph.root.id ? cargoBakeInputs(pkg,target,profile,env,platform === 'windows' ? app : null) : () => {};
    const shared = archive && env.EXACT_BAKED && !existsSync(resolve(app.dir,'data/Cargo.toml')) && env.CARGO_TARGET_DIR ? compiledBakeDir(env.EXACT_BAKED, resolve(env.CARGO_TARGET_DIR,'bake-compiled')) : null;
    const {result, dir} = android ? buildAndroidBake(app,pkg,target,env,at.workspace,outputs,options.androidPayload(),(cargoEnv,recover) => buildCommand('cargo',args,at,cargoEnv,'inherit',recover)) :
      {result:buildCommand('cargo',args,at,shared?{...env,EXACT_BAKED:shared}:env,'inherit')};
    const cargo = { workspace: at.workspace, metadata: graph.cargoGraphs.get(at.workspace) };
    const output=result.stdout.split('\n').filter(Boolean).map(line => ({...JSON.parse(line), cargo}));messages.push(...output);roots.push({package:pkg.id,name:unit.name});
    recordInputs(output);
    if (dir) env.EXACT_BAKED = dir;
    else if (env.EXACT_BAKED) recordRustBake(env, outputs);
    // Generated host inputs can postdate the build's start; bind their bytes before host compilation.
    if (apple && app.manifest.game && pkg.id === graph.surface?.id) generatedInputs = inputProducts([
      graph.root.manifest_path, ...graph.root.targets.map(t => t.src_path),
      ...['app.json', 'keys.json', 'surfaces.json'].map(file => resolve(app.dir, '.shells', file)),
      ...generatedInputFiles(app.dir),
    ], app.dir, buildOutputs(app,graph,env));
    if (gpuPackage(pkg) && platform !== 'web') {
      const product = output.filter(m => m.reason === 'compiler-artifact' && m.package_id === pkg.id)
        .flatMap(m => m.filenames).find(path => /\.(so|dylib|dll)$/.test(path));
      if (!product) throw new Error(`GPU product missing for ${pkg.name}`);
      // A host may prepare (sign) a copy; that copy is the product from here on.
      // Cargo's messages keep Cargo's file: its rustc dep-info is found beside it.
      const prepared = options.prepareGpu?.(product, privacyManifests[0]) ?? product;
      if (prepared !== product) preparedProducts.set(product, prepared);
      // Each module's signed digest is bound beside the primary's (LLP 1009 D6).
      const module = gpuModules(app.manifest).find(({name}) => app.crate(`gpu-${name}`) === pkg.name);
      if (module) { moduleProducts[module.name] = prepared; env.EXACT_GPU_MODULES = JSON.stringify(moduleProducts); }
      else if (!options.part || bindGpuProduct(options.profile, env.EXACT_UPDATE_TRUST)) env.EXACT_GPU_PRODUCT = prepared;
    }
    // The web's bake binds no GPU digest but reads each wasm product's surface arguments (expo/exact#176).
    if (gpuPackage(pkg) && platform === 'web') env.EXACT_GPU_WEB_PRODUCTS = JSON.stringify([...JSON.parse(env.EXACT_GPU_WEB_PRODUCTS ?? '[]'), ...output.filter(m => m.reason === 'compiler-artifact' && m.package_id === pkg.id).flatMap(m => m.filenames).filter(f => f.endsWith('.wasm'))]);
  }
  if (options.part === 'gpu') {
    // The proof completes the independent input/product receipt. There is no
    // host bake output to classify when only the surface graph was selected.
    return {products:messages.filter(m=>m.reason==='compiler-artifact' && bakeSelection(graph,'gpu').some(pkg=>pkg.id===m.package_id)).flatMap(m=>m.filenames).map(f=>preparedProducts.get(f)??f)};
  }
  const receipt=completeBuild(app,platform,target,graph,messages,roots,env,preparedProducts,generatedInputs,privacyManifests,started,options.captureBake);
  if (options.record !== false) writeFileSync(resolve(env.EXACT_BAKE_OUTPUT,`${platform}-${target}.build.json`),JSON.stringify(receipt)+'\n');
  options.capture?.(receipt);
  return receipt;
  } finally { for (const release of releases.reverse()) release(); }
}
/** Read completed binary-producing receipts only; absent platforms remain
 * unbuilt rather than acquiring a second, guessed compatibility identity. */
export function readBuilds(app, env = process.env) {
  const directory=bakeOutput(app,env);if(!existsSync(directory))return [];
  return readdirSync(directory).filter((name)=>name.endsWith('.build.json')).map((name)=>JSON.parse(readFileSync(resolve(directory,name),'utf8'))).filter((r)=>r.version===1&&r.compat?.inputs?.app===app.id);
}
/** The shared dev/deploy comparison (LLP 1030 D3). A new binary and a safe
 * bundle are independent results. Compatibility-id equality decides neither. */
export function classifyArtifacts(candidate, cohort, signingKey = null, delivery = candidate?.graph?.artifacts) {
  if (!candidate?.graph?.artifacts || !cohort?.sources || !cohort?.compat?.inputs) return {binary:true,bundle:false,missing:['bake graph: the installed cohort has no authenticated capability receipt'],warnings:[]};
  const have=cohort.compat.inputs;
  const needsBinary = missingMediaArtwork(have, delivery), missing = [...needsBinary];
  if(candidate.trust==='production'&&have.store?.L!=='0') {
    if(!signingKey||have.keys?.[signingKey.id]!==signingKey.public)missing.push(`envelope: signing key ${signingKey?.id??'(not selected)'} is not carried by this cohort`);
  }
  for(const artifact of candidate.graph.artifacts) for(const [key,need] of Object.entries(artifact.requires)) {
    const fail=(detail,proof=true)=>{const said=`${artifact.name}: ${key}${detail}`;missing.push(said);if(proof)needsBinary.push(said);};
    if(key==='sources') {
      for(const [name,shape] of Object.entries(need)) if(canonicalBuild(cohort.sources[name]??null)!==canonicalBuild(shape)) fail(`.${name} (missing source or different parameter/result shape)`);
    } else if(key==='surfaceCalls') {
      for(const [name,arities] of Object.entries(need)) for(const arity of arities) if(!cohort.surfaceCalls?.[name]?.includes(arity)) fail(`.${name}/${arity} (not demanded by the installed plan)`);
    } else if(key==='gpuSurfaces') {
      for(const surface of need) if(!have.gpuSurfaces?.some(s=>canonicalBuild(s)===canonicalBuild(surface))) fail(`.${surface.name} (interface ${surface.interface})`);
    } else if(key==='appleRasterIcons') {
      for(const [svg, rendition] of Object.entries(need)) if(canonicalBuild(have[key]?.[svg]??null)!==canonicalBuild(rendition)) fail(`.${svg} (requires the installed SVG rendition)`);
    } else if(key==='executors'||key==='hatches') { for(const item of need) if(!have[key]?.includes(item)) fail(key==='hatches'?`.${item} (handled by this platform's module, not by the installed one)`:`.${item}`); // hatches: LLP 1075.003.000.001 §4.3, a cohort from before the capability handles none
    } else if(key==='appleUses') { /* LLP 1047.001 D13: what the binary was composed from, as a subset; a cohort that names no set links everything, and a capability its roster predates was in its core */ if(Array.isArray(have.linked)) for(const item of need) if(!have.linked.includes(item)&&(!Array.isArray(have.linkRoster)||have.linkRoster.includes(item))) fail(`.${item} (not linked into the installed binary; that needs a new binary)`);
    } else if(['androidUses','androidExtensions','androidPermissions'].includes(key)) { /* LLP 1030.006 D4a: what the APK was composed from, as a subset */ for(const item of need) if(!have.androidLinked?.[key.slice(7).toLowerCase()]?.includes(item)) fail(`.${item} (not in the installed APK; that needs a new APK)`); } else if(key==='hermesBytecode') { if(have[key]!==need) fail(` (the module is Hermes bytecode ${need}; this cohort's APK runs ${have[key]??'none'}, which needs a new APK)`); } else if(key==='typescriptRuntime') { if(!((have[key]??0)>=need)) fail(` (requires a prelude of runtime ${need} or later; this cohort's is ${have[key]??0})`); /* LLP 1108 D6 R2: an older prelude ignores exactBodyFrom */ } else if(key==='grantCeiling') {
      const grants=new Set((have.grantCeiling??'').split('\n').filter(Boolean));
      if(need===null||have.grantCeiling===null) fail(' (unknown baked grants)',false);
      else for(const grant of need.split('\n').filter(Boolean)) if(!grants.has(grant)) fail(` (${grant})`);
    } else if(canonicalBuild(have[key]??null)!==canonicalBuild(need)) fail(` (requires ${canonicalBuild(need)})`);
  }
  const changed=candidate.binary.sha256!==cohort.binary || (candidate.pendingInputs?.length ?? 0)>0;
  const warnings=[];
  if(changed&&!candidate.graph.artifacts.some(a=>a.name==='rust/app.module.json')&&canonicalBuild(candidate.compat.inputs.dataCrate)!==canonicalBuild(have.dataCrate)&&Object.keys(candidate.graph.sources).some(n=>!runnerOwnedSource(n)&&cohort.sources[n])) warnings.push(`same name, same shape, new native code: cohort ${cohort.compat.id} will run the old code`);
  if(changed&&Object.keys(candidate.graph.surfaceCalls??{}).length) warnings.push(`same surface name and arity: cohort ${cohort.compat.id} retains its old GPU implementation`);
  return {binary:changed,bundle:missing.length===0&&have.store?.L!=='0',missing:have.store?.L==='0'?['store.L=0: this binary has no bundle carrier']:missing,needsBinary:have.store?.L==='0'?[]:needsBinary,warnings};
}

/** Overlay the resident compiler's plan graph with the complete static
 * candidate captured by dev. Reflected shader interfaces are required. */
export function developmentCandidate(build, plan, assets, surfaces) {
  const node=build.graph.artifacts.find(a=>a.name==='app.plan');
  if(node?.sha256!==plan.sha256||node.bytes!==plan.bytes) throw new Error('the candidate plan and its compiler graph differ');
  return {...build,graph:{...build.graph,artifacts:[node,...assets.map(asset=>{
    const stem=asset.name.startsWith('shaders/')&&asset.name.endsWith('.wgsl')?asset.name.slice(8,-5):null;
    if(stem!==null&&!surfaces.has(stem)) throw new Error(`shader ${stem} has no reflected interface`);
    return {...asset,kind:'bundle',requires:stem===null?{}:{gpuSurfaces:[{name:stem,interface:surfaces.get(stem)}]}};
  })]}};
}

/** Source staleness is provisional until the next actual bake. These paths
 * came from the previous compiler receipt, including absent watched inputs.
 * `includeSources` also checks replaceable artifacts for a packaged Windows drive. */
export function pendingBuildInputs(build, { includeSources = false, launch } = {}) {
  const changed=[];
  try {if(build.binary.assetCatalogApp && canonicalBuild(appleAssetCatalogInventory(build.binary.assetCatalogApp, build.binary.assetCatalogApp.platform)) !== canonicalBuild(build.binary.metadata.appleAssetCatalogs ?? [])) changed.push('Apple asset catalogs');} catch {changed.push('Apple asset catalogs');}
  const resources=build.binary.nativeResourceApp, resourceKey=`host.${resources?.platform ?? 'macos'}.resources`; try {if(resources && canonicalBuild(nativeResourceInventory(resources, null, resources.platform)) !== canonicalBuild(build.binary.metadata.nativeResources)) changed.push(resourceKey);} catch {changed.push(resourceKey);}
  for(const file of build.binary.inputs) {
    try {if(!statSync(file.path).isFile()||buildHash(readFileSync(file.path))!==file.sha256)changed.push(file.name);}
    catch {changed.push(file.name);}
  }
  for(const path of [...build.binary.missing, ...(build.optionalInputs ?? [])])if(existsSync(path))changed.push(path);
  for(const {name} of build.settings?settingChanges(build.settings.env,process.env,build.settings.dir,{launch:launch??(['macos','windows'].includes(build.compat?.inputs?.platform)?process.env:null),windows:build.compat?.inputs?.platform==='windows'}):[])changed.push(`import.meta.env.${name}`); // a setting the module inlined, as its sources give it now (LLP 1153 D4); a marked name `launch`, the environment a drive starts the app with, sets is the launch's (LLP 1153.002 D2): unsaid, this one on a Mac or Windows, which a desktop process inherits
  const output = watchOutput(build.binary.watchOutputs, build.binary.directories.map(({path}) => path));
  for(const {path,names} of build.binary.directories) {
    try {if(!statSync(path).isDirectory()||canonicalBuild(directoryInputNames(path,output))!==canonicalBuild(names))changed.push(path);}
    catch {changed.push(path);}
  }
  for (const link of build.binary.links ?? []) {
    try { if (readlinkSync(link.path) !== link.target) changed.push(link.path); } catch { changed.push(link.path); }
  }
  const apple = build.binary.assetCatalogApp;
  if (apple) changed.push(...addedSwiftPackageInputs(apple.dir, apple.platform, build.graph?.extensions, build.binary.inventories));
  for (const inventory of build.binary.inventories ?? []) {
    if (inventory.kind === 'swift-package') { if (swiftPackageInputChanged(inventory.path, inventory.identity)) changed.push(inventory.name); }
    else for (const name of notificationServiceInputChanges(inventory.path, inventory.identity)) changed.push(name===notificationServiceSourceRoot?inventory.name:`${inventory.name}/${name}`);
  }
  if (includeSources) changed.push(...pendingSourceInputs(build.sourceInputs));
  return changed;
}

/** Diagnostics that edit inputs run on the deploy snapshot's closed source
 * graph. Build outputs and child process state belong to this invocation.
 * `warm` keeps one Cargo target per checkout and app between runs: the capture
 * and run directories sit at stable paths (Cargo keys path crates by path),
 * staged files keep the live files' mtimes (so only real edits rebuild), and
 * a lock refuses a concurrent run on the same directories. */
export async function withAppFixture(app, use, { warm = false } = {}) {
  const key = createHash('sha256').update(`${realpathSync(ROOT)}\0${app.dir}`).digest('hex').slice(0, 16);
  if (!warm) return fixtureRun(app, use, realpathSync(mkdtempSync(resolve(tmpdir(), 'exact-diagnostic-'))), null);
  const run = resolve(realpathSync(tmpdir()), `exact-diagnostic-${key}`);
  mkdirSync(run, { recursive: true });
  // An OS lock a helper process holds: released however this process ends, never mistaken for a reused process id.
  const { filesystemLock } = await import('./filesystem.mjs');
  let entered = false;
  try {
    return await filesystemLock(run, 'held/.lock', () => { entered = true; return fixtureRun(app, use, run, key); });
  } catch (error) {
    if (!entered && error.message.includes('locked by another')) throw new Error(`another diagnostic run is using ${run}; wait for it`);
    throw error;
  }
}
async function fixtureRun(app, use, run, key) {
  const started = Date.now(), warm = key !== null;
  const { snapshotOf, materializeSnapshot, disposeSnapshot } = await import('./deploy.mjs');
  let snapshot;
  try {
    snapshot = snapshotOf(app, { dirty: true, ...(warm ? { captureRoot: resolve(realpathSync(tmpdir()), `exact-capture-${key}`) } : {}) }, ROOT);
    // materializeSnapshot honors the caller's target override. Scope this synchronous call to the diagnostic's private target, then restore it.
    const previousTarget = process.env.CARGO_TARGET_DIR;
    let fixture;
    try {
      process.env.CARGO_TARGET_DIR = resolve(run, 'target');
      fixture = materializeSnapshot(snapshot, run, app);
    } finally {
      if (previousTarget === undefined) delete process.env.CARGO_TARGET_DIR;
      else process.env.CARGO_TARGET_DIR = previousTarget;
    }
    // Hermes (js/build.rs) is provisioned beside the checkout, in `ibex`; a capture has none there, so a TypeScript app's bake failed in it. Link the
    // live checkout's, as that layout expects.
    const ibex = resolve(dirname(ROOT), 'ibex'), besideCapture = resolve(dirname(fixture.exactRoot), 'ibex');
    if (existsSync(ibex) && !existsSync(besideCapture)) symlinkSync(ibex, besideCapture);
    const env = { ...process.env, EXACT_APP_DIR: fixture.app.dir, EXACT: fixture.exactRoot, EXACT2: fixture.exactRoot,
      CARGO_TARGET_DIR: resolve(run, 'target'), EXACT_WEB_DIST: resolve(fixture.exactRoot, 'host/web/dist'),
      EXACT_BAKE_OUTPUT: resolve(run, 'bake'), EXACT_UPDATE_DIR: resolve(run, 'update'),
      EXACT_DIAGNOSTIC_ROOT: fixture.exactRoot, GIT_CEILING_DIRECTORIES: dirname(fixture.sourceRoot),
      GIT_DISCOVERY_ACROSS_FILESYSTEM: '0', EXACT_DIAGNOSTIC_SOURCE: JSON.stringify({
        app: { name: app.name, id: app.id, dir: app.dir }, snapshot: snapshot.id, started,
        sources: snapshot.sources.map(({ repo, roles, commit, workingSha256 }) => ({ repo, roles, commit, workingSha256 })),
      }) };
    for (const name of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_COMMON_DIR', 'GIT_INDEX_FILE',
      'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES', 'EXACT_DEPLOY_CAPSULE',
      'EXACT_UPDATE_RECEIPT', 'EXACT_UPDATE_GENESIS', 'EXACT_UPDATE_ORIGIN', 'EXACT_GPU_DYLIB', 'EXACT_RUST_BUNDLE', 'EXACT_NATIVE_SOURCE',
      'EXACT_DEV_PLAN', 'EXACT_PLAN', 'EXACT_ASSETS']) delete env[name];
    const barrier = resolve(fixture.sourceRoot, '.git');
    if (readFileSync(barrier, 'utf8') !== 'exact deploy source boundary\n') throw new Error('unexpected diagnostic Git boundary');
    rmSync(barrier);
    const git = (args) => {
      const result = spawnSync('git', ['-c', 'gc.auto=0', '-c', 'maintenance.auto=false', '-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false',
        '-c', 'user.name=Exact diagnostic', '-c', 'user.email=diagnostic@exact.invalid', ...args],
      { cwd: fixture.sourceRoot, env, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
      if (result.status !== 0) throw new Error(`diagnostic git ${args[0]}: ${result.stderr || result.error?.message}`);
      return result.stdout;
    };
    // The capture's installed node_modules is an output, as in the live checkout.
    const installed = [...new Set([fixture.exactRoot, fixture.app.workspace])].map((root) => `:(exclude)${relative(fixture.sourceRoot, resolve(root, 'node_modules'))}`);
    for (const args of [['init', '-q', '-b', 'main'], ['add', '-f', '-A', '--', '.', ...installed], ['commit', '-qm', 'Captured diagnostic source']]) git(args);
    const manifest = readManifest(fixture.app.dir, app.name);
    return await use({ ...fixture, run, env, git, snapshot, app: { ...app, ...fixture.app,
      target: env.CARGO_TARGET_DIR, manifest, id: manifest.app.id, displayName: manifest.app.name,
      origin: manifest.app.origin ?? null } });
  } finally {
    try { if (snapshot) disposeSnapshot(snapshot); }
    finally {
      if (!warm) removePrivateTree(run);
      else for (const entry of readdirSync(run)) if (entry !== 'target' && entry !== 'held') removePrivateTree(resolve(run, entry));
    }
  }
}
