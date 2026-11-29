#!/usr/bin/env bun
import { APK_COMMAND, binaryCommand, changesAgainst, defaultRelease, publishedModule, publishStream, readBinaryInputFile, streamCandidates, streams, sunsetFor } from './publisher.mjs';
import { requireReleasePins } from '../game/inputs.mjs';
// `exact deploy` — the publisher (LLP 1030.000 D3 the verb, D4 the policies,
// D5 one library in its own process, D7 where things live; LLP 1030 D3 the
// classifier and D3a the compatibility id; LLP 1026 D11 the signed head).
// The repo has no `exact` binary; this script is the verb:
//
//   bun scripts/deploy.mjs <app> [--origin <dir|url>] [--channel <name>]
//       [--only bundle|origin] [--platform <p>]… [--variant <name>] [--snapshot <sha>] [--dirty]
//       [--release <id>] [--keys <dir>] [--json] [--yes]
//   bun scripts/deploy.mjs keygen <id> [--keys <dir>] [--json]
//
// In order, as D3 states it: **snapshot** — the app's tree must be committed
// (`--dirty` publishes the working tree and says so loudly) and the snapshot
// is `HEAD` of the repository holding the app; **bake** into a run-specific
// directory, `target/deploy/<release>/web`, never the dev server's shared
// `dist/`; existing streams need only bundle candidates from their signed
// cohorts (LLP 1030.003 §6 Q2), while new streams need target build receipts;
// **classify** against the live heads on the origin — the origin row (which
// root files change), one row per stream (what changed against that head:
// the plan, each asset; a `.wgsl` whose interface digest is the cohort's is
// an asset), and an independent binary row when compiled inputs change; **print** the table, which is the whole output of a dry run,
// the default; and with `--yes` **publish** through the origin adapter
// (`scripts/origin.mjs`): blobs first, each read back and its digest checked,
// then an immutable release record and the signed head as a conditional put
// with `seq` read under the stream's lock — never from a local file. The head
// points directly at the blobs, so no live payload path is overwritten; the
// web root's immutable release comes first and its one pointer last. A failed step
// leaves the previous head and every URL it names.
//
// The **bundle** for a platform is `app.plan` plus every asset the bake
// listed in `exact.json` (`assets/`, `deck/`, `shaders/*.wgsl`): the same
// bytes for every platform in v1. Per-platform bundles arrive with modules
// (LLP 1029). The head is signed with Ed25519 over the canonical bytes
// exactly as `update/src/envelope.rs` defines them — `signature` removed,
// keys sorted recursively, no whitespace, integers only — with the private
// key `<keys dir>/<deploy.signing.key>.pem` (PKCS#8; `--keys`,
// `EXACT_SIGNING_KEY_DIR`, default `~/.config/exact/keys`), whose public half
// must be the manifest's `deploy.signing.keys[<id>]`. `keygen` writes a fresh
// key and prints the public half to paste in; the private key never enters
// the repository. `update/tests/it/publisher.rs` reads a head this script
// produced and proves the client verifies it.
import { spawnSync } from 'node:child_process';
import { Refusal, refuse, canonicalBytes, canonicalJson, loadSigner, keygen, readAssetIndex, envelopeReport } from './deploy-signing.mjs';
export { canonicalBytes, portableAssetNames, publicKeyFromRaw, loadSigner, readAssetIndex, sealEnvelope } from './deploy-signing.mjs';
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { basename, delimiter, dirname, isAbsolute, parse, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkoutOf } from './paths.mjs';
import { buildRust, publishedSignature, rustBundle, rustPackage } from './rust.mjs';
import { appleProduction } from '../host/apple/link.mjs';
import { assertOwnTarget, bakedEntryAssets, bakeOutput, cargoReproducibilityFlags, readManifest, buildBake, bakeTarget, readBake, readBuilds, classifyArtifacts, resolveApp, shaderWatchRoots } from './app.mjs';
import { gameShells } from "../game/app/shells.mjs";
import { streamBundle, unbundledTextures } from './texture-families.mjs';
import { channelOf, channelOrigin, openOrigin, OriginUnavailable, sha256, streamPath, parseWebRoot, webRootPath, webRootStream, webReleasePath, validateChannel } from './origin.mjs';
import { admitHead, cohortReceipt, nextSeq, recoverCohort } from './deploy-heads.mjs';
export { admitHead, cohortReceipt, inspectHead } from './deploy-heads.mjs';
import { filesystemLock, removePrivateTree } from './filesystem.mjs';
import { listBuildFiles, listPublicFiles, readStaticCandidate } from '../host/web/serve.mjs';
import { BESIDE, STAGE } from '../host/web/beside.mjs';
import { withVendorReach } from './install-page.mjs';
const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const PLATFORMS = ['web', 'ios', 'macos', 'linux', 'android'];
const USAGE = 'usage: bun scripts/deploy.mjs <app> [--origin <dir|url>] [--channel <name>] [--only bundle|origin] [--platform <web|ios|macos|linux|android>]... [--variant <name>] [--snapshot <sha>] [--dirty] [--release <id>] [--keys <dir>] [--json] [--yes]\n       bun scripts/deploy.mjs keygen <id> [--keys <dir>] [--json]';
// ------------------------------------------------------------------ arguments
function parseArgs(argv) {
  const opts = { platform: [], _: [] };
  const valued = new Set(['--origin', '--channel', '--only', '--platform', '--variant', '--snapshot', '--release', '--keys']);
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--json') opts.json = true;
    else if (a === '--yes') opts.yes = true;
    else if (a === '--dirty') opts.dirty = true;
    else if (a === '--help' || a === '-h') opts.help = true;
    else if (valued.has(a)) {
      const v = argv[++i];
      if (v === undefined || v.startsWith('--')) refuse(`${a} needs a value`);
      if (a === '--platform') opts.platform.push(v);
      else opts[a.slice(2).replace(/-([a-z])/g, (_, c) => c.toUpperCase())] = v;
    } else if (a.startsWith('-')) refuse(`unknown flag ${a}\n${USAGE}`);
    else opts._.push(a);
  }
  for (const p of opts.platform) if (!PLATFORMS.includes(p)) refuse(`--platform ${p}: one of ${PLATFORMS.join(', ')}`);
  if (opts.only && opts.only !== 'bundle' && opts.only !== 'origin') refuse(`--only ${opts.only}: bundle or origin`);
  // As EXACT_VARIANT, which the flag replaces; resolveApp scopes it to the app (LLP 1030.008 D3).
  if (opts.variant) { process.env.EXACT_VARIANT = opts.variant; delete process.env.EXACT_VARIANT_APP; }
  if (opts.release && !/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(opts.release)) refuse(`--release ${opts.release}: start with a letter or digit, then use letters, digits, . _ - only (it names a directory and a file)`);
  opts.keys = resolve(opts.keys ?? process.env.EXACT_SIGNING_KEY_DIR ?? resolve(homedir(), '.config/exact/keys'));
  return opts;
}
// -------------------------------------------------------------- the snapshot
const snapshotCaptures = new WeakMap();
const inside = (root, path) => {
  const rel = relative(root, path);
  return rel === '' || (rel !== '..' && !rel.startsWith(`..${sep}`) && !isAbsolute(rel));
};
const unixPath = (path) => path.split(sep).join('/');
function canonicalPath(path) {
  const absolute = resolve(path);
  try { return realpathSync.native(absolute); } catch {
    const parent = dirname(absolute);
    return parent === absolute ? absolute : resolve(canonicalPath(parent), basename(absolute));
  }
}
/** A source snapshot omits build outputs and Exact's design corpus at explicit roots, not recursive basename patterns
 * (`assets/dist/a.png` and `fixtures/target/input.rs` remain inputs when the app carries them). */
export function sourcePaths(repo, app, exactRoot) {
  const workspace = canonicalPath(app.workspace ?? app.dir);
  const dist = ['dist', ...BESIDE.map((name) => `dist.${name}`), `dist.${STAGE}*`]; // what `dist` keeps beside it: beside.mjs
  const outputs = [resolve(repo, 'target'), resolve(repo, 'node_modules'),
    resolve(repo, '.agent-skill-sources'), resolve(repo, '.agent-skill-backups'), resolve(repo, '.llp/ship-runs'),
    canonicalPath(app.target ?? resolve(workspace, 'target')), resolve(workspace, 'target'), resolve(workspace, 'node_modules'), resolve(workspace, '.shells'), resolve(app.dir, '.shells'),
    resolve(exactRoot, 'target'), resolve(exactRoot, 'node_modules'), resolve(exactRoot, 'llp'), ...dist.map((name) => resolve(exactRoot, 'host/web', name)),
    resolve(exactRoot, 'host/apple/.build'),
    resolve(exactRoot, 'host/apple/macos/.build'), resolve(exactRoot, '.claude/worktrees')];
  // Each game owns generated products. A sibling app's cache is no more
  // source than the selected app's cache; its captured Cargo.lock is source.
  outputs.push(resolve(exactRoot, 'game/target'), resolve(exactRoot, 'game/.shells'), resolve(exactRoot, 'game/render/target'));
  for (const group of ['games', 'bench']) {
    const parent = resolve(exactRoot, 'game', group);
    if (!existsSync(parent)) continue;
    for (const entry of readdirSync(parent, {withFileTypes:true})) {
      const dir = resolve(parent, entry.name);
      if (!entry.isDirectory() || !existsSync(resolve(dir, 'app.contract'))) continue;
      for (const output of ['target', '.shells', 'artifacts', ...dist]) outputs.push(resolve(dir, output));
    }
  }
  for (const output of [...app.manifest?.game ? ['target', '.shells', 'artifacts'] : [], ...dist]) outputs.push(resolve(app.dir, output));
  const android = resolve(exactRoot, 'host/android');
  outputs.push(...['build', '.gradle', '.kotlin', 'settings-gradle.lockfile'].map(name => resolve(android, name)));
  const crashes = [];
  if (existsSync(android)) for (const entry of readdirSync(android, {withFileTypes:true})) {
    const path = resolve(android, entry.name);
    if (entry.isDirectory() && existsSync(resolve(path, 'build.gradle.kts'))) outputs.push(resolve(path, 'build'));
    // A failed Gradle JVM writes crash reports beside the root project.
    if (entry.isFile() && /^(?:hs_err_pid.*\.(?:log|mdmp)|replay_pid.*\.log)$/.test(entry.name)) crashes.push(path);
  }
  // Keep the lexical path as well as its canonical alias. In particular,
  // `target -> /shared/cache` is still the declared in-repo output root; if
  // we realpath it first, the symlink itself re-enters the source inventory.
  const roots = (paths) => [...new Set(paths.flatMap((path) => [resolve(path), canonicalPath(path)])
    .filter((path) => path !== repo && inside(repo, path))
    .map((path) => unixPath(relative(repo, path))))];
  // A fixed set of patterns keeps accumulated crash reports off Git's command line.
  const crashPatterns = roots(['hs_err_pid*.log', 'hs_err_pid*.mdmp', 'replay_pid*.log'].map(name => resolve(android, name)));
  const pathspec = ['.', ...roots(outputs).flatMap((path) => [`:(exclude,top,literal)${path}`, `:(exclude,top,glob)${path}/**`]),
    ...crashPatterns.map(path => `:(exclude,top,glob)${path}`)];
  // Standalone tools build beside their manifests. Keep these roots in memory:
  // passing every crate to Git exceeds Windows' command-line limit.
  const manifests = gitText(repo, ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--',
    'Cargo.toml', '**/Cargo.toml'], 'could not inventory Cargo output roots').split('\0').filter(Boolean);
  return { pathspec, excluded: roots([...outputs, ...crashes, ...manifests.map((manifest) => resolve(repo, dirname(manifest), 'target'))]) };
}
const SOURCE_MAX_BUFFER = 512 * 1024 * 1024;
function gitResult(repo, args, what, options = {}) {
  const result = spawnSync('git', args, { cwd: repo, maxBuffer: SOURCE_MAX_BUFFER, ...options });
  if (result.status !== 0) refuse(`${repo}: ${what}: ${String(result.stderr ?? result.error?.message ?? '').trim()}`);
  return result;
}

function gitText(repo, args, what, options = {}) {
  return gitResult(repo, args, what, { encoding: 'utf8', ...options }).stdout;
}

function repoTop(cwd, what = 'source') {
  const top = gitText(cwd, ['rev-parse', '--show-toplevel'], `${what} is not in a git repository`).trim();
  if (!top) refuse(`${cwd}: ${what} is not in a git repository`);
  return canonicalPath(top);
}

/** Local Cargo packages outside the app and Exact repositories are source
 * inputs too. A package can inherit fields or read inputs from its workspace
 * root, so the immutable unit is its whole repository, not just its crate. */
function cargoDependencyRoots(app, exactRoot) {
  const owned = new Set([repoTop(app.dir, 'app source'), repoTop(exactRoot, 'Exact source')]);
  const repos = new Set();
  // Materialization validates both workspaces. Capture both local dependency
  // closures too, even when the app belongs to a separate enclosing workspace.
  for (const workspace of new Set([canonicalPath(app.workspace ?? app.dir), canonicalPath(exactRoot)])) {
    if (!existsSync(resolve(workspace, 'Cargo.toml'))) continue;
    const result = spawnSync('cargo', ['metadata', '--format-version', '1', ...cargoReproducibilityFlags(app, workspace)], {
      cwd: workspace, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
    });
    if (result.status !== 0) refuse(`${workspace}: cargo cannot resolve the local source graph: ${result.stderr.trim()}`);
    let metadata;
    try { metadata = JSON.parse(result.stdout); }
    catch (error) { refuse(`${workspace}: cargo metadata was not JSON: ${error.message}`); }
    for (const pkg of metadata.packages ?? []) {
      if (pkg.source !== null || typeof pkg.manifest_path !== 'string') continue;
      const packageDir = canonicalPath(dirname(pkg.manifest_path));
      const repo = repoTop(packageDir, 'local Cargo dependency');
      if (owned.has(repo)) continue;
      repos.add(repo);
    }
  }
  return [...repos].sort().map((cwd) => ({ role: 'cargo', cwd }));
}

/** Contract packages linked from outside the app and Exact repositories
 * (`"file:../ui"`, `bun link`; LLP 1091 D10) are source too: their whole
 * repository, captured beside the app's so a relative link still reaches it.
 * A registry package is not: the captured bun.lock pins its bytes, and the
 * materialized install restores exactly those. */
const contractCompilers = new Map();
export function contractCompiler(exactRoot) {
  const root = canonicalPath(exactRoot);
  const target = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
  assertOwnTarget(target, root);
  const key = JSON.stringify([root, target, process.env.CARGO_BUILD_TARGET ?? null]);
  if (contractCompilers.has(key)) return contractCompilers.get(key);
  const result = spawnSync('cargo', ['build', '--locked', '--offline', '-q', '--manifest-path', resolve(root, 'Cargo.toml'), '-p', 'contract', '--bin', 'contract', '--message-format=json-render-diagnostics'], {
    cwd: root, env: { ...process.env, CARGO_TARGET_DIR: target }, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  if (result.status !== 0) refuse(`${root}: could not build the Contract compiler: ${(result.stderr || result.error?.message || '').trim()}`);
  const artifacts = result.stdout.split('\n').filter(Boolean).map(line => JSON.parse(line));
  const binary = artifacts.find(message => message.reason === 'compiler-artifact' && message.target.name === 'contract' && message.target.kind.includes('bin'))?.executable;
  if (!binary) refuse(`${root}: Cargo did not report the Contract compiler executable`);
  contractCompilers.set(key, binary);
  return binary;
}

function contractSources(appDir, exactRoot, env = process.env, compiler = contractCompiler(exactRoot)) {
  // A compiler built into a private CARGO_TARGET_DIR is outside the checkout it reads (LLP 1174 D1), so it is named.
  const root = existsSync(resolve(exactRoot, 'contract/cli/Cargo.toml')) ? { EXACT_ROOT: canonicalPath(exactRoot) } : {};
  const result = spawnSync(compiler, ['sources', resolve(appDir, 'app.contract')], {
    cwd: exactRoot, env: { ...env, ...root }, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  let graph;
  try { graph = JSON.parse(result.stdout); }
  catch { refuse(`${appDir}: contract sources did not answer: ${(result.stderr || '').trim()}`); }
  if (graph.errors?.length) refuse(`${appDir}/app.contract does not load: ${graph.errors.map((e) => e.message).join('; ')}`);
  return graph;
}

export function unrelocatableContractDependency(spec) {
  return typeof spec === 'string' && (spec.startsWith('link:')
    || (spec.startsWith('file:') && parse(spec.slice(5)).root !== ''));
}

export function installedContractPackage(appDir, packageRoot) {
  return relative(canonicalPath(appDir), packageRoot).split(sep).slice(0, -1).includes('node_modules');
}

export function assertCapturedContractSources(graph, sourceRoot) {
  const root = realpathSync.native(sourceRoot);
  // A consulted path that does not exist is a place resolution looked and
  // found nothing (a nearer install candidate): nothing there to capture.
  const paths = [...graph.sources.filter((source) => source.origin !== 'builtin').map((source) => source.path),
    ...graph.consulted.filter((path) => typeof path !== 'string' || existsSync(path))];
  for (const path of paths) {
    if (typeof path !== 'string' || !isAbsolute(path)) refuse(`${path}: a Contract source is not an absolute filesystem path`);
    const file = realpathSync.native(path);
    // Windows relative() folds case even in a case-sensitive directory.
    if (!inside(root, file) || resolve(root, relative(root, file)) !== file)
      refuse(`${path}: a Contract source outside the captured snapshot`);
  }
}

function packageDependencies(root) {
  const manifest = resolve(root, 'package.json');
  if (!existsSync(manifest)) return [];
  const pkg = JSON.parse(readFileSync(manifest, 'utf8'));
  return Object.entries({ ...pkg.dependencies, ...pkg.devDependencies, ...pkg.optionalDependencies });
}

export function assertCapturedPackageDependencies(root, sourceRoot) {
  const captured = realpathSync.native(sourceRoot), visited = new Set();
  const checked = path => {
    const file = realpathSync.native(path);
    if (!inside(captured, file) || resolve(captured, relative(captured, file)) !== file)
      refuse(`${path}: a local package dependency outside the captured snapshot`);
    return file;
  };
  const walk = path => {
    const file = checked(path);
    if (visited.has(file)) return;
    visited.add(file);
    // Bun can link individual files while the package directory stays inside.
    if (statSync(file).isDirectory()) for (const name of readdirSync(file)) walk(resolve(file, name));
  };
  for (const [name, spec] of packageDependencies(root)) {
    if (typeof spec !== 'string' || !/^(file|link):/.test(spec)) continue;
    for (let at = root; inside(captured, at); at = dirname(at)) {
      const installed = resolve(at, 'node_modules', name);
      if (!existsSync(installed)) continue;
      if (spec.startsWith('file:')) checked(resolve(root, spec.slice(5)));
      walk(installed);
      break;
    }
  }
}

function contractPackageRoots(app, exactRoot, compiler) {
  // Only relative file: paths move with the snapshot. Check every manifest
  // whose lockfile materializeSnapshot can install before reading packages.
  for (const root of new Set([exactRoot, app.workspace ?? app.dir, app.dir])) {
    for (const [name, spec] of packageDependencies(root)) {
      if (unrelocatableContractDependency(spec))
        refuse(`${resolve(root, 'package.json')}: "${name}": "${spec}" would be read live after the snapshot; use a relative \`file:\` path`);
    }
  }
  const owned = new Set([repoTop(app.dir, 'app source'), repoTop(exactRoot, 'Exact source')]);
  const repos = new Set();
  for (const pkg of contractSources(app.dir, exactRoot, process.env, compiler).packages) {
    if (installedContractPackage(app.dir, pkg.root)) continue;
    const repo = repoTop(pkg.root, `Contract package ${pkg.name}`);
    if (!owned.has(repo)) repos.add(repo);
  }
  return [...repos].sort().map((cwd) => ({ role: 'contract', cwd }));
}

function parseTreeEntries(repo, env, tree) {
  const listed = gitText(repo, ['ls-tree', '-rz', '-l', '--full-tree', tree], `could not inventory captured tree ${tree}`, { env });
  return listed.split('\0').filter(Boolean).map((line) => {
    const match = /^(\d{6}) ([a-z]+) ([0-9a-f]+)\s+(\d+|-)\t([\s\S]+)$/.exec(line);
    if (!match) refuse(`${repo}: malformed entry in captured tree ${tree}`);
    return { mode: match[1], type: match[2], oid: match[3], bytes: match[4] === '-' ? null : Number(match[4]), name: match[5] };
  });
}

/** Refuse captured objects that could lead checkout outside the private
 * source root. Regular files are materialized by checkout-index below so Git
 * clean/smudge filters (including LFS-style pointers) keep their worktree form. */
function validateCapturedTree(source, sources, env, tree) {
  const entries = parseTreeEntries(source.repo, env, tree);
  const absoluteLinks = [];
  for (const entry of entries.filter((item) => item.type === 'commit')) {
    const nested = canonicalPath(resolve(source.repo, entry.name));
    if (!sources.some((candidate) => candidate.repo === nested)) {
      refuse(`${source.repo}: ${entry.name} is an uncaptured Git submodule; run git submodule update --init ${entry.name}`);
    }
  }
  for (const entry of entries.filter((item) => item.type === 'blob')) {
    if (entry.mode === '100644' || entry.mode === '100755') continue;
    if (entry.mode !== '120000') refuse(`${source.repo}: captured source ${entry.name} has unsupported Git mode ${entry.mode}`);
    const content = gitResult(source.repo, ['cat-file', 'blob', entry.oid], `could not read captured symlink ${entry.name}`, { env }).stdout;
    const target = content.toString('utf8');
    if (!Buffer.from(target).equals(content) || !target || target.includes('\0')) refuse(`${source.repo}: captured symlink ${entry.name} has a non-text target`);
    // Resolve against the captured repository layout only. realpath here
    // would traverse a live sibling link after the tree was frozen and could
    // redirect an otherwise immutable absolute-link relocation.
    const originalTarget = resolve(source.repo, dirname(entry.name), target);
    if (!sources.some((candidate) => inside(candidate.repo, originalTarget))) {
      refuse(`${source.repo}: captured symlink ${entry.name}${isAbsolute(target) ? ' has an absolute target that' : ''} escapes the captured source repositories`);
    }
    if (isAbsolute(target)) absoluteLinks.push({ name: entry.name, originalTarget });
  }
  const files = new Set(entries.filter(entry => entry.mode === '100644' || entry.mode === '100755').map(entry => entry.name));
  const checkoutLinks = new Set(entries.filter(entry => entry.mode === '120000'
    && /(?:^|\/)\.exact\/checkout$/.test(entry.name)
    && ['app.json', 'exact.mjs', 'app.contract'].some(file => files.has(entry.name.replace(/\.exact\/checkout$/, file))))
    .map(entry => entry.name));
  return { absoluteLinks, checkoutLinks };
}

function addCapturedPaths(repo, env, paths, force, what) {
  if (!paths.length) return;
  gitResult(repo, ['--literal-pathspecs', 'add', ...(force ? ['--force'] : []), '--all',
    '--pathspec-from-file=-', '--pathspec-file-nul'], what,
  { env, input: Buffer.from(`${[...new Set(paths)].sort().join('\0')}\0`) });
}

function captureRepository(source, sources, captureRoot, stagedRoot, common, app, exactRoot) {
  const scratch = mkdtempSync(resolve(captureRoot, '.git-index-'));
  const objects = resolve(scratch, 'objects');
  mkdirSync(objects);
  const originalObjects = canonicalPath(resolve(source.repo,
    gitText(source.repo, ['rev-parse', '--git-path', 'objects'], 'could not locate Git objects').trim()));
  const env = { ...process.env };
  for (const name of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_COMMON_DIR', 'GIT_INDEX_FILE', 'GIT_OBJECT_DIRECTORY']) delete env[name];
  env.GIT_INDEX_FILE = resolve(scratch, 'index');
  env.GIT_OBJECT_DIRECTORY = objects;
  env.GIT_ALTERNATE_OBJECT_DIRECTORIES = [originalObjects, process.env.GIT_ALTERNATE_OBJECT_DIRECTORIES].filter(Boolean).join(delimiter);
  try {
    const { pathspec, excluded } = sourcePaths(source.repo, app, exactRoot);
    const tracked = gitText(source.repo, ['ls-files', '-z', '--cached'], 'could not inventory tracked output conflicts').split('\0');
    const hidden = tracked.find(path => excluded.some(root => path === root || path.startsWith(`${root}/`)));
    if (hidden) refuse(`${source.repo}: tracked source ${hidden} lies beneath an inferred output root; move the source or declare a different output root`);
    gitResult(source.repo, ['read-tree', source.commit], 'could not start the captured Git tree', { env });
    if (excluded.length) gitResult(source.repo, ['--literal-pathspecs', 'rm', '-r', '-f', '--cached', '--ignore-unmatch',
      '--pathspec-from-file=-', '--pathspec-file-nul'], 'could not remove generated outputs from the captured tree',
    { env, input: Buffer.from(`${excluded.join('\0')}\0`) });
    const allowed = (path) => !excluded.some((root) => path === root || path.startsWith(`${root}/`));
    const committed = gitText(source.repo, ['ls-tree', '-rz', '--name-only', source.commit],
      'could not inventory committed source').split('\0').filter((path) => path && allowed(path));
    const ordinary = gitText(source.repo, ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', ...pathspec],
      'could not inventory tracked and untracked source').split('\0').filter((path) => path && allowed(path));
    // Keep committed deletions so git add removes them from the private index.
    // A staged addition absent from disk is in neither HEAD nor this capture.
    // lstat preserves dangling symlinks; other filesystem errors still fail.
    const present = ordinary.filter(path => {
      try { lstatSync(resolve(source.repo, path)); return true; }
      catch (error) { if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return false; throw error; }
    });
    // Force inventoried paths beneath newly ignored parents.
    addCapturedPaths(source.repo, env, [...committed, ...present], true, 'could not capture tracked and untracked source');
    // Gitignore is not a source/output declaration: build.rs or another
    // committed tool can read beneath an ignored directory. Capture every
    // ignored file except the precise roots in sourcePaths.
    const ignored = gitText(source.repo, ['ls-files', '-z', '--others', '--ignored', '--exclude-standard', '--',
      ...pathspec], 'could not inventory ignored source inputs').split('\0').filter((path) => path && allowed(path));
    addCapturedPaths(source.repo, env, ignored, true, 'could not capture ignored source inputs');
    const tree = gitText(source.repo, ['write-tree'], 'could not freeze the captured source tree', { env }).trim();
    const status = gitText(source.repo,
      ['diff-tree', '-r', '--no-commit-id', '--name-status', '-z', '--no-renames', source.commit, tree, '--', ...pathspec],
      'could not inventory captured changes', { env }).split('\0').filter(Boolean);
    if (status.length % 2 !== 0) refuse(`${source.repo}: malformed captured change inventory`);
    const changes = [];
    const { absoluteLinks, checkoutLinks } = validateCapturedTree(source, sources, env, tree);
    for (let index = 0; index < status.length; index += 2) {
      // The bootstrap link is captured and relocated, but its machine-local target is not an authored edit.
      if (!checkoutLinks.has(status[index + 1])) changes.push(`${status[index].padEnd(2)} ${status[index + 1]}`);
    }
    const destination = resolve(stagedRoot, relative(common, source.repo));
    if (!inside(stagedRoot, destination)) refuse(`${source.repo}: cannot be placed under the private source root`);
    mkdirSync(destination, { recursive: true });
    gitResult(source.repo, ['checkout-index', '--all', '--force', `--prefix=${destination}${sep}`],
      'could not materialize the captured source tree', { env });
    // An absolute link into a captured repository has safe source semantics,
    // but its literal checkout would point back at the live tree. Relocate it
    // to the corresponding captured path before any bake can observe it.
    for (const link of absoluteLinks) {
      const path = resolve(destination, link.name);
      const target = resolve(stagedRoot, relative(common, link.originalTarget));
      if (!inside(destination, path) || !inside(stagedRoot, target)) refuse(`${source.repo}: captured symlink ${link.name} cannot be relocated safely`);
      rmSync(path);
      symlinkSync(relative(dirname(path), target) || '.', path);
    }
    return { ...source, tree, pathspec,
      workingSha256: sha256(Buffer.from(`exact2 working source tree v3\n${tree}\n`)), changes };
  } finally { removePrivateTree(scratch); }
}

/** The snapshot (LLP 1030.000 D3 item 1): capture every repository and every
 * dirty source byte the bake can read. Ignored files are source too, outside
 * the precise roots sourcePaths excludes. */
export function snapshotOf(app, opts, exactRoot) {
  app.prepare?.(true);
  exactRoot ??= existsSync(resolve(app.dir, 'exact.mjs')) ? checkoutOf(app.dir) : ROOT;
  const compiler = opts.compiler ? resolve(opts.compiler) : contractCompiler(exactRoot);
  const sourceRoots = [
    { role: 'app', cwd: canonicalPath(app.dir) },
    { role: 'exact2', cwd: canonicalPath(exactRoot) },
    ...shaderWatchRoots(app).filter(existsSync).map(cwd => ({role:'shaders',cwd:canonicalPath(cwd)})),
  ];
  const repos = new Map();
  const discover = (sourceRoots) => {
    for (const { role, cwd } of sourceRoots) {
      const repo = repoTop(cwd, `source for ${role}`);
      const existing = repos.get(repo);
      if (existing) { existing.roles.add(role); continue; }
      const commit = gitText(repo, ['rev-parse', 'HEAD'], 'git has no HEAD commit to snapshot').trim();
      if (!/^[0-9a-f]{40}$/.test(commit)) refuse(`${repo}: git has no HEAD commit to snapshot`);
      repos.set(repo, { repo, roles: new Set([role]), commit });
      // Source dependencies can themselves contain initialized submodules.
      // Capture their bytes and provenance too; never fetch or silently omit them.
      for (const row of gitText(repo, ['ls-files', '--stage', '-z'], 'could not inventory source submodules').split('\0')) {
        const match = /^160000 [0-9a-f]+ 0\t([\s\S]+)$/.exec(row);
        if (!match) continue;
        const nested = canonicalPath(resolve(repo, match[1]));
        if (!existsSync(nested) || !readdirSync(nested).length) refuse(`${repo}: uninitialized submodule ${match[1]}; run git submodule update --init ${match[1]}`);
        if (repoTop(nested, 'initialized source submodule') !== nested) refuse(`${repo}: uninitialized source submodule ${match[1]}; run git submodule update --init ${match[1]}`);
        sourceRoots.push({role:'submodule', cwd:nested});
      }
    }
  };
  discover(sourceRoots);
  discover(cargoDependencyRoots(app, exactRoot));
  discover(contractPackageRoots(app, exactRoot, compiler));
  const sourceList = [...repos.values()].map((source) => ({ ...source,
    roles: [...source.roles].sort() }));
  const common = commonParent(sourceList.map((source) => source.repo));
  // Keep even the pre-run capture outside every live repository. Cargo walks
  // ancestor directories for configuration, so a stage beneath `target/`
  // would still let a mutable checkout influence the supposedly frozen bake.
  const stable = typeof opts.captureRoot === 'function' ? opts.captureRoot(sourceList) : opts.captureRoot;
  const captureRoot = stable ? stableCaptureRoot(sourceList, stable) : privateCaptureRoot(sourceList);
  const stagedSourceRoot = resolve(captureRoot, 'source');
  mkdirSync(stagedSourceRoot);
  try {
    const captured = sourceList.map((source) => captureRepository(source, sourceList, captureRoot,
      stagedSourceRoot, common, app, exactRoot));
    // At a stable path, staged files keep their live mtimes: Cargo's mtime
    // checks (rerun-if-changed) then see only real edits between runs.
    if (stable) for (const source of sourceList) keepLiveMtimes(source.repo, resolve(stagedSourceRoot, relative(common, source.repo)));
    const changes = captured.flatMap((source) => source.changes.map((change) => `${source.roles.join('+')} ${change}`));
    if (changes.length && !opts.dirty) refuse(`the source repository${captured.length === 1 ? '' : 'ies'} this bake reads ${captured.length === 1 ? 'has' : 'have'} uncommitted or ignored source files:\n  ${changes.join('\n  ')}\ncommit them, or pass --dirty to publish those captured bytes (the table says so loudly)`);
    const id = captured.length === 1 && changes.length === 0 ? captured[0].commit
      : sha256(Buffer.from(`exact2 source snapshot v3\n${captured.map((source) => `${source.roles.join('+')} ${source.commit} ${source.workingSha256}`).join('\n')}\n`)).slice(0, 40);
    if (opts.snapshot && !id.startsWith(opts.snapshot.toLowerCase())) refuse(`the source snapshot is ${id}, not --snapshot ${opts.snapshot}: the dry run and its --yes must name the same complete source set (LLP 1030.000 D3)`);
    const sources = captured.map(({ repo, roles, commit, workingSha256, changes: sourceChanges }) => ({ repo, roles, commit, workingSha256, changes: sourceChanges }));
    const snapshot = { id, commit: sources[0].commit, dirty: changes.length > 0, changes, repo: sources[0].repo, sources };
    snapshotCaptures.set(snapshot, { sources: captured, common, captureRoot, stagedSourceRoot, compiler,
      compilerTarget: resolve(exactRoot, process.env.CARGO_TARGET_DIR ?? 'target'),
      appDir: canonicalPath(app.dir), appWorkspace: canonicalPath(app.workspace ?? app.dir), exactRoot: canonicalPath(exactRoot) });
    return snapshot;
  } catch (error) {
    removePrivateTree(captureRoot);
    throw error;
  }
}

function commonParent(paths) {
  let common = dirname(paths[0]);
  while (!paths.every((path) => inside(common, path))) {
    const parent = dirname(common);
    if (parent === common) refuse(`source repositories on unrelated filesystem roots cannot share one materialized bake: ${paths.join(', ')}`);
    common = parent;
  }
  return common;
}

/** Allocate a private capture that is proved not to sit beneath any mutable
 * source checkout. TMPDIR is caller-controlled and commonly points at a
 * project-local target directory, so it is only a candidate, never trust. */
function privateCaptureRoot(sources) {
  let problem = '';
  for (const base of [...new Set([tmpdir(), resolve(sep, 'tmp')])]) {
    let candidate;
    try { candidate = canonicalPath(mkdtempSync(resolve(base, 'exact-source-capture-'))); }
    catch (error) { problem = `${base}: ${error.message}`; continue; }
    if (!sources.some((source) => inside(source.repo, candidate))) return candidate;
    problem = `${candidate} is inside a captured source repository`;
    rmSync(candidate, { recursive: true, force: true });
  }
  refuse(`could not allocate a source capture outside the live repositories${problem ? `: ${problem}` : ''}`);
}

/** A caller-chosen capture root at a stable path (warm diagnostics keep Cargo's
 * path-keyed cache valid across runs), under the same rule as a private one:
 * never beneath a captured source repository. Emptied and recreated. */
function stableCaptureRoot(sources, at) {
  if (existsSync(at)) removePrivateTree(at);
  mkdirSync(at, { recursive: true });
  const root = canonicalPath(at);
  if (sources.some((source) => inside(source.repo, root))) {
    removePrivateTree(root);
    refuse(`${root} is inside a captured source repository`);
  }
  return root;
}

/** Directories too, each after its entries: Cargo's scan of a watched
 * directory (`rerun-if-changed=shaders`) reads the directories' own mtimes. */
function keepLiveMtimes(repo, staged) {
  if (!existsSync(staged)) return;
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (!entry.isDirectory() && !entry.isFile()) continue;
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      try {
        const live = statSync(resolve(repo, relative(staged, path)));
        if (entry.isDirectory() ? live.isDirectory() : live.isFile()) utimesSync(path, live.atime, live.mtime);
      } catch { /* staged only */ }
    }
  };
  walk(staged);
}

/** Keep Git discovery and compiler paths inside the private snapshot boundary;
 * shipping bakes ignore a proof profile inherited from the caller's shell. */
function sealedSourceEnv(sourceRoot, extra = {}) {
  const env = { ...process.env, ...extra, EXACT_GAME_PROOF_PROFILE: 'release', EXACT_SOURCE_ROOT: sourceRoot };
  // A selected variant names the live app's directory; the captured process resolves the captured one.
  delete env.EXACT_VARIANT_APP;
  for (const name of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_COMMON_DIR', 'GIT_INDEX_FILE',
    'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES']) delete env[name];
  env.GIT_CEILING_DIRECTORIES = sourceRoot;
  env.GIT_DISCOVERY_ACROSS_FILESYSTEM = '0';
  return env;
}

/** Prove Cargo will consume only the captured tree. Cargo canonicalizes path
 * dependencies in its own graph, so this catches absolute paths and symlink
 * aliases that would otherwise lead a staged build back into a live checkout. */
function assertMaterializedCargoClosure(workspaces, sourceRoot, target, app) {
  const capturedRoot = canonicalPath(sourceRoot);
  for (const workspace of [...new Set(workspaces)]) {
    if (!existsSync(resolve(workspace, 'Cargo.toml'))) continue;
    const result = spawnSync('cargo', ['metadata', '--format-version', '1', ...cargoReproducibilityFlags(app, workspace)], {
      cwd: workspace, env: sealedSourceEnv(sourceRoot, { CARGO_TARGET_DIR: target }), encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
    });
    if (result.status !== 0) refuse(`${workspace}: materialized Cargo graph does not resolve: ${result.stderr.trim()}`);
    let metadata;
    try { metadata = JSON.parse(result.stdout); }
    catch (error) { refuse(`${workspace}: materialized cargo metadata was not JSON: ${error.message}`); }
    for (const pkg of metadata.packages ?? []) {
      if (pkg.source !== null) continue;
      const inputs = [['manifest', pkg.manifest_path],
        ...(pkg.targets ?? []).map((target) => [`target ${target.name ?? '(unnamed)'}`, target.src_path])];
      for (const [kind, input] of inputs) {
        if (typeof input !== 'string') refuse(`${workspace}: materialized Cargo package ${pkg.name ?? '(unnamed)'} has no ${kind} path`);
        const path = canonicalPath(input);
        if (!inside(capturedRoot, path)) {
          refuse(`${workspace}: materialized Cargo package ${pkg.name ?? '(unnamed)'} ${kind} resolves outside the captured source root at ${path}`);
        }
      }
    }
  }
}

/** Bind the already-materialized capture to this run. Source stays in its
 * private temporary root so Cargo cannot discover live ancestor config.
 * `cache` is the Cargo target a deploy into an explicit target builds in. */
export function materializeSnapshot(snapshot, run, app, cache = null) {
  const capture = snapshotCaptures.get(snapshot);
  if (!capture) refuse('the source snapshot was not captured by this deploy process and cannot be materialized');
  const sourceRoot = capture.stagedSourceRoot;
  // An invalid gitfile is a hard discovery boundary for a child that clears
  // the Git ceiling; an empty .git directory is skipped when an outer repo exists.
  writeFileSync(resolve(sourceRoot, '.git'), 'exact deploy source boundary\n', { flag: 'wx' });
  const destinations = new Map();
  for (const source of capture.sources) {
    const destination = resolve(sourceRoot, relative(capture.common, source.repo));
    if (!inside(sourceRoot, destination)) refuse(`source repository ${source.repo} cannot be placed under the private run`);
    destinations.set(source.repo, destination);
  }
  const stagedPath = (path) => {
    const source = capture.sources.filter((candidate) => inside(candidate.repo, path)).sort((a, b) => b.repo.length - a.repo.length)[0];
    if (!source) refuse(`${path} is not in the captured source repositories`);
    return resolve(destinations.get(source.repo), relative(source.repo, path));
  };
  const dir = stagedPath(capture.appDir);
  const workspace = stagedPath(capture.appWorkspace);
  const exactRoot = stagedPath(capture.exactRoot);
  // An explicitly supplied Cargo target is already the caller's chosen
  // isolation boundary (a diagnostic's throwaway checkout builds in its
  // own). Otherwise keep absolute source paths out of the live target by
  // giving this materialized generation its own cache.
  const target = cache ?? (process.env.CARGO_TARGET_DIR ? canonicalPath(process.env.CARGO_TARGET_DIR) : resolve(run, 'cargo-target'));
  const manifest = readManifest(dir, app.name);
  // A game without its own Cargo.lock resolves against the captured SDK lock
  // (game/app/shells.lock), still locked and offline.
  if (manifest.game) gameShells(dir, manifest.game, resolve(exactRoot, 'game'));
  // node_modules is an output, never captured: a TypeScript app's bake runs Rolldown from it, ships SQLite WASM out of it,
  // and a module package's crate is under it (LLP 1133.001 D9). Install exactly what the captured bun.lock pins, from
  // Bun's cache, into the captured tree, before the Cargo closure is asserted.
  for (const root of new Set([exactRoot, workspace, dir])) {
    if (!existsSync(resolve(root, 'package.json')) || !existsSync(resolve(root, 'bun.lock'))) continue;
    const installed = spawnSync(process.execPath, ['install', '--frozen-lockfile', '--prefer-offline'], {
      cwd: root, env: sealedSourceEnv(sourceRoot), stdio: ['ignore', 'pipe', 'pipe'], encoding: 'utf8' });
    if (installed.status !== 0) refuse(`${root}: bun install --frozen-lockfile failed in the captured source: ${(installed.stderr || installed.stdout || installed.error?.message || '').trim()}`);
  }
  for (const root of new Set([exactRoot, workspace, dir])) assertCapturedPackageDependencies(root, sourceRoot);
  assertMaterializedCargoClosure([workspace, exactRoot], sourceRoot, target, {workspace, manifest});
  // Every Contract file the bake will read is in the captured tree: an
  // installed library that still leads outside it is live bytes (LLP 1091 D10).
  assertCapturedContractSources(contractSources(dir, exactRoot, sealedSourceEnv(sourceRoot, { CARGO_TARGET_DIR: capture.compilerTarget }), capture.compiler), sourceRoot);
  return {
    exactRoot, sourceRoot,
    // Identity and policy are deliberately not copied from the launcher's
    // already-loaded module graph. The captured deploy process resolves them.
    app: { name: app.name, dir, workspace, target,
      crate: (kind) => `${app.name}-${kind}` },
  };
}

/** Release only the private capture owned by this process's snapshot. */
export function disposeSnapshot(snapshot) {
  const capture = snapshotCaptures.get(snapshot);
  if (!capture) return;
  removePrivateTree(capture.captureRoot);
  snapshotCaptures.delete(snapshot);
}

/** A private bake directory independent of the correlation id. Explicitly
 * reusing `--release` can never make one process remove another's stage. */
export function deployRun(target, release) {
  const root = resolve(target, 'deploy');
  mkdirSync(root, { recursive: true });
  return mkdtempSync(resolve(root, `${release}-`));
}

// ------------------------------------------------------------------ the bake

// The output path is watched by the bake. Keep it with the owning Cargo cache;
// only completed, validated receipts enter a publication's private directory.
function deployBakeEnv(app, sourceRoot) {
  return sealedSourceEnv(sourceRoot, { CARGO_TARGET_DIR: app.target, EXACT_UPDATE_TRUST: 'production',
    EXACT_BAKE_OUTPUT: bakeOutput(app, { EXACT_UPDATE_TRUST: 'production' }) });
}

export function copyBake(app, run, build, directory) {
  cohortReceipt(build);
  const { platform } = build.compat.inputs, target = build.compat.target;
  const stem = `${platform}-${target}`, receipt = readBake(app, platform, target, directory);
  if (build.trust !== 'production' || canonicalJson(receipt) !== canonicalJson(build.compat)) refuse('the completed deploy bake does not match its production receipt');
  const plan = readFileSync(resolve(directory, `${stem}.plan`));
  const graph = readFileSync(resolve(directory, `${stem}.artifacts.json`));
  if (sha256(plan) !== receipt.embedded.plan.sha256 || plan.length !== receipt.embedded.plan.bytes
    || canonicalJson(JSON.parse(graph)) !== canonicalJson(build.graph)) refuse('the completed deploy bake does not match its plan or graph');
  for (const product of build.products) {
    const bytes = readFileSync(product.path);
    if (bytes.length !== product.bytes || sha256(bytes) !== product.sha256) refuse(`${product.path}: the completed deploy product changed; build again`);
  }
  const entries = bakedEntryAssets(directory, build, name => /^(plans|typescript|activities)\//.test(name));
  const destination = resolve(run, 'bake');
  mkdirSync(destination, { recursive: true });
  for (const [suffix, bytes] of [['.json', JSON.stringify(receipt)], ['.plan', plan], ['.artifacts.json', graph]]) writeFileSync(resolve(destination, stem + suffix), bytes);
  const entryRoot = resolve(destination, `${stem}.entries`);
  rmSync(entryRoot, { recursive: true, force: true });
  for (const { name, bytes } of entries) {
    const path = resolve(entryRoot, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, bytes);
  }
  writeFileSync(resolve(destination, `${stem}.build.json`), JSON.stringify(build) + '\n');
}

/** The web root on the JS target (LLP 1071 §7): the wasm bake's plan compiled into `<run>/web-js` (`host/web-js/build.mjs
 * --production`) with the bake's origin files, so the root and every stream share one plan; with no bake (`web` null,
 * LLP 1153 D3.6), the app's own Contract, with no envelope. The directory; a JS build that fails refuses the deploy. */
function bakeJs(app, run, web, exactRoot, sourceRoot) {
  const out = resolve(run, 'web-js');
  const env = sealedSourceEnv(sourceRoot, { CARGO_TARGET_DIR: app.target, EXACT_UPDATE_TRUST: 'production', EXACT_APP_DIR: app.dir });
  const r = spawnSync(process.execPath, [resolve(exactRoot, 'host/web-js/build.mjs'), app.name, ...(web ? ['--plan', resolve(web, 'app.plan')] : []), '--out', out, '--production'], {
    cwd: exactRoot, env, stdio: ['ignore', 'pipe', 'pipe'], encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  if (r.status === 0) { process.stderr.write(`web root: the JS target (${out})\n`); return out; }
  const reason = `${r.stderr ?? ''}`.trim().split('\n').filter((l) => !/^\s*(Compiling|Finished|Running|warning)/.test(l)).slice(-3).join('; ');
  refuse(`the web root's JS build failed: ${reason}`);
}

/** Bake the web app into `<run>/web` (`host/web/build.mjs` with `EXACT_WEB_DIST`): its output goes to stderr so stdout stays the table. Returns the directory. */
export function bake(app, run, exactRoot, sourceRoot) {
  mkdirSync(run, { recursive: true });
  const web = resolve(run, 'web');
  const env = { ...deployBakeEnv(app, sourceRoot), EXACT_WEB_DIST: web };
  if (app.workspace === exactRoot) delete env.EXACT_APP_DIR;
  else env.EXACT_APP_DIR = app.dir;
  // An app's bake needs no wasm (`--bake`: the build script's outputs and the
  // origin files; its web root is the JS build, below); a game's web root
  // is the wasm build (LLP 1071 §8).
  const r = spawnSync(process.execPath, [resolve(exactRoot, 'host/web/build.mjs'), app.crate('web'), app.manifest.game === undefined ? '--bake' : '--wasm'], {
    cwd: exactRoot, env, stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  if (r.stdout) process.stderr.write(r.stdout);
  if (r.status !== 0) refuse(`the bake failed: host/web/build.mjs ${app.crate('web')} exited ${r.status ?? r.signal}`);
  if (!existsSync(resolve(web, 'exact.json'))) refuse(`the bake wrote no exact.json under ${web}`);
  const receipt = resolve(env.EXACT_BAKE_OUTPUT, 'web-wasm32-unknown-unknown.build.json');
  if (!existsSync(receipt)) refuse('the web build emitted no completed graph receipt');
  const build = JSON.parse(readFileSync(receipt, 'utf8'));
  if (build?.compat?.inputs?.platform !== 'web' || build.compat.target !== 'wasm32-unknown-unknown') refuse('the completed web receipt names another platform or target');
  copyBake(app, run, build, env.EXACT_BAKE_OUTPUT);
  return web;
}

/** The bundle the bake produced (LLP 1023 D2's cards with their bytes): the plan and every asset its asset index lists — the same bytes for every platform in v1. */
function readBundle(web, app) {
  const envelope = JSON.parse(readFileSync(resolve(web, 'exact.json'), 'utf8'));
  if (envelope.app?.id !== app.id || envelope.app?.name !== app.displayName) {
    refuse(`${web}/exact.json names ${JSON.stringify(envelope.app ?? null)}, not the captured app ${JSON.stringify({ id: app.id, name: app.displayName })}`);
  }
  const plan = readFileSync(resolve(web, 'app.plan'));
  if (sha256(plan) !== envelope.plan.sha256) refuse(`${web}/app.plan is not the plan exact.json names`);
  const listed = envelope.assets ? readAssetIndex(envelope.assets, readFileSync(resolve(web, 'assets.json'))) : [];
  const assets = listed.map((card) => {
    const bytes = readFileSync(resolve(web, card.name));
    if (sha256(bytes) !== card.sha256) refuse(`${web}/${card.name} is not the asset exact.json names`);
    return { name: card.name, sha256: card.sha256, bytes };
  });
  return { envelope, plan: { sha256: envelope.plan.sha256, bytes: plan, formatVersion: envelope.plan.formatVersion, kernelSchema: envelope.plan.kernelSchema }, assets };
}

/** Hold each platform's bake graph to the bundle its stream publishes. A TypeScript app's widget and activity
 * generation lists its module pair (`typescript/`, bake/src/widgets.rs), which the web bundle carries as its own
 * module instead: that platform's bundle (`bundle.platforms`) adds the pair its bake made, and leaves out the
 * texture families its devices do not read (scripts/texture-families.mjs). Any other difference refuses. */
export function holdBundles(bundle, builds, directory) {
  const cards = (b) => canonicalJson([{ name: 'app.plan', sha256: b.plan.sha256, bytes: b.plan.bytes.length },
    ...b.assets.map((a) => ({ name: a.name, sha256: a.sha256, bytes: a.bytes.length }))].sort((a, c) => a.name.localeCompare(c.name)));
  const { platforms, ...base } = bundle;
  for (const [platform, build] of Object.entries(builds)) {
    const pair = bakedEntryAssets(directory, build, (name) => name.startsWith('typescript/'));
    const unbundled = unbundledTextures(base.assets.map((a) => a.name), build.compat.inputs?.textureFamily);
    if (pair.length || unbundled.size) bundle.platforms = { ...bundle.platforms, [platform]: { ...base, assets: [...base.assets.filter((a) => !unbundled.has(a.name)), ...pair], thinned: base.assets.filter((a) => unbundled.has(a.name)) } };
    const graph = build.graph.artifacts.map(({ name, sha256, bytes }) => ({ name, sha256, bytes })).sort((a, c) => a.name.localeCompare(c.name));
    if (canonicalJson(graph) !== cards(bundle.platforms?.[platform] ?? base)) refuse(`${platform} bake graph differs from the packaged bundle`);
  }
}

/** Compile the actual target/grants producer. Analysis artifacts have no
 * launchable production sequence; publication returns the receipt for a
 * subsequent strict release bake. */
export function buildFor(app, platform, sourceRoot, run) {
  const target = bakeTarget(platform);
  const env = deployBakeEnv(app, sourceRoot);
  // By target, not platform: on a Mac the Linux host builds for this Mac's
  // own triple, and with another deployment target it and the macOS bake
  // rebuilt each other's crates (objc2 records MACOSX_DEPLOYMENT_TARGET).
  const apple = platform === 'ios' ? 'ios' : target.includes('-apple-darwin') ? 'macos' : null;
  if (apple) {
    const sdk = spawnSync('xcrun', ['--sdk', apple === 'ios' ? 'iphoneos' : 'macosx', '--show-sdk-path'], {encoding:'utf8'});
    if (sdk.status !== 0) refuse(`the ${apple} SDK is unavailable: ${sdk.stderr}`);
    env[apple === 'ios' ? 'IPHONEOS_DEPLOYMENT_TARGET' : 'MACOSX_DEPLOYMENT_TARGET'] = apple === 'ios' ? '17.0' : '14.0';
    env.EXACT_APPLE_LINK = 'plan'; // a compatibility input: link as the production archive does (host/apple/link.mjs)
  }
  const build = buildBake(app, platform, target, {env, analysis:true, profile: ['ios', 'macos'].includes(platform) ? appleProduction(app, platform).profile : 'release'});
  copyBake(app, run, build, env.EXACT_BAKE_OUTPUT);
  return build;
}

export { classifyArtifacts } from './app.mjs';

// --------------------------------------------------------------- classifying

/** Native deployment targets, including binary-only L=0: what `deploy.store` and `deploy.binaries` name, else what `host` names (LLP 1153 D1.1). An explicit selection omits unselected targets before validation. */
export function nativePlatforms(manifest, selection = []) {
  const deploy = manifest.deploy ?? {};
  const named = [...new Set([...Object.keys(deploy.store ?? {}), ...Object.keys(deploy.binaries ?? {})])].filter((p) => p !== 'web');
  const candidates = named.length ? named : Object.keys(manifest.host ?? {});
  const selected = candidates.filter((p) => !selection.length || selection.includes(p));
  const unknown = named.filter((p) => selected.includes(p) && !PLATFORMS.includes(p));
  if (unknown.length) refuse(`app.json names the platform${unknown.length > 1 ? 's' : ''} ${unknown.join(', ')} under deploy; this repo builds ${PLATFORMS.join(', ')}`);
  return PLATFORMS.filter((p) => p !== 'web' && selected.includes(p));
}
/** Whether the manifest names a native platform, under `host` or `deploy`; one that names none ships the web root alone, with no stream and no envelope, and its deploy bakes nothing (LLP 1153 D1.5, D3.6). */
export const namesNative = (manifest) => [manifest.host, manifest.deploy?.store, manifest.deploy?.binaries].some((table) => Object.keys(table ?? {}).some((p) => p !== 'web'));

/** The table (LLP 1030 D3; 1030.000 D3 item 3): the origin row, a row per stream, a binary row per stream whose cohort this snapshot is not. Nothing is written. */
export async function classify({ app, opts, origin, channel, snapshot, release, web, bundle, compat, builds, platforms, wantOrigin, candidates = new Map(), knownStreams = [], anchors = new Map() }) {
  const notes = [];
  if (snapshot.dirty) {
    const shown = snapshot.changes.slice(0, 20);
    const remainder = snapshot.changes.length - shown.length;
    notes.push(`UNCOMMITTED CHANGES under ${relative(snapshot.repo, app.dir) || '.'} are in this snapshot (--dirty): ${shown.join(', ')}${remainder ? `, … and ${remainder} more (all are in --json)` : ''}`);
  }
  const rows = [];

  if (wantOrigin) {
    const files = { new: [], changed: [], current: [], removed: [] };
    let unavailable = null;
    try {
      const before = await origin.get(webRootPath);
      const previous = before ? parseWebRoot(before) : null;
      const names = webRootFiles(web);
      const oldNames = previous ? previous.files.map((f) => f.name)
        : origin.dir && existsSync(origin.dir) ? listPublicFiles(origin.dir) : [];
      for (const rel of names) {
        const bytes = readStaticCandidate(web, rel);
        const card = previous?.files.find((f) => f.name === rel);
        const have = await origin.get(previous ? `${webReleasePath(previous.id)}/${rel}` : rel);
        if (!have || previous && !card) files.new.push(rel);
        else if (previous ? card.sourceSha256 !== sha256(bytes) || card.sha256 !== sha256(have) || card.bytes !== have.length : !have.equals(bytes)) files.changed.push(rel);
        else files.current.push(rel);
      }
      files.removed = oldNames.filter((name) => !names.includes(name));
      // A fixed-file root is never a completed release, even when bytes match.
      if (!previous && !files.new.length && !files.changed.length && names.length) {
        files.changed.push(files.current.shift());
      }
    } catch (error) { if (!(error instanceof OriginUnavailable)) throw error; unavailable = error.message; }
    rows.push({ kind: 'origin', compatibilityId: compat.web?.id ?? null,
      action: unavailable ? 'unavailable' : files.new.length + files.changed.length + files.removed.length ? 'publish' : 'current', files,
      ...(unavailable ? { reason: unavailable } : {}) });
  }

  // This snapshot's own cohorts, and a stream a production receipt starts (an Android APK's, LLP 1030.007 D4).
  const own = [...platforms.filter(platform => compat[platform]).map(platform=>({platform,compatibilityId:compat[platform].id})),
    ...knownStreams.filter(s=>s.build&&!s.head&&!compat[s.platform]).map(s=>({platform:s.platform,compatibilityId:s.stream.compatibilityId}))];
  const declared = app.manifest.deploy?.streams?.filter(s=>s.channel===channel) ?? null;
  let others=[];
  if(platforms.some(p=>compat[p]?.inputs?.store?.L!=='0')) {
    try {
      const listed=declared?.map(s=>s.compatibilityId) ?? await origin.list(`.exact/${channel}`);
      if(listed===null && origin.kind==='https') notes.push('stream discovery is unavailable; name deploy.streams to classify older cohorts');
      others=(listed??[]).filter(id=>!(channel===webRootStream.channel && id===webRootStream.compatibilityId)&&!own.some(o=>o.compatibilityId===id));
    } catch(error) { if(!(error instanceof OriginUnavailable))throw error;notes.push(`stream discovery unavailable: ${error.message}`); }
  }
  const binary = new Map();
  const keyId=app.manifest.deploy?.signing?.key;
  const signingKey=keyId?{id:keyId,public:app.manifest.deploy.signing.keys?.[keyId]}:null;
  for(const item of [...own,...others.map(compatibilityId=>({platform:null,compatibilityId}))]) {
    let {platform,compatibilityId}=item;
    const stream={channel,compatibilityId};
    if(platform && compat[platform]?.inputs?.store?.L==='0') {binary.set(platform,{compatibilityId,reason:'store.L=0: links no update store; deliver changes in the platform binary'});continue;}
    const known = knownStreams.find(s => s.stream.compatibilityId === compatibilityId);
    let head,record,admission;
    try {
      head=await origin.head(stream);
      admission=head?await admitHead(origin,head,app,stream):null;
      if (!(admission?.usable && admission.authenticated && admission.cohort)) {
        record = await recoverCohort(origin, app, stream, admission, known?.build ?? builds?.[platform]);
      }
    }
    catch(error) {
      if(!(error instanceof OriginUnavailable))throw error;
      rows.push({kind:'stream',platform,channel,compatibilityId,cohort:null,head:null,action:'unavailable',changes:[],reason:error.message});continue;
    }
    if(!head&&!record&&!platform&&!declared)continue;
    const frozen=(admission?.authenticated ? admission.cohort : null) ?? record?.cohort;
    platform ??= frozen?.compat?.inputs?.platform ?? record?.platform ?? known?.platform ?? null;
    if(opts.platform?.length&&platform&&!opts.platform.includes(platform))continue;
    if(platform&&compat[platform]?.inputs?.store?.L==='0')continue;
    const update = candidates.get(compatibilityId);
    if (update?.note) notes.push(update.note);
    const candidate=update?.build ?? builds?.[platform];
    // No stream yet: the build that will embed the initial publication owns
    // the capabilities. Existing streams require their signed frozen receipt.
    // A stream a production receipt starts is that binary's cohort.
    const started=!head&&!record&&known?.build?known:null;
    const installed=frozen ?? started?.cohort ?? (!head&&!record&&candidate?cohortReceipt(candidate):null);
    if(started) notes.push(`${platform} stream ${compatibilityId.slice(0,8)} starts from the production build receipt ${anchors.get(compatibilityId) ?? '(its path not given)'}: binary ${started.cohort.binary.slice(0,12)}`);
    const inputs=installed?.compat.inputs ?? compat[platform]?.inputs;
    const selectedBundle=update?.bundle ?? streamBundle(bundle,platform,inputs);
    const check=classifyArtifacts(candidate,installed,signingKey,selectedBundle.assets);
    if (update?.reason) { check.bundle = false; check.missing = [update.reason]; }
    if (!update && check.bundle && installed.binaryInputs && (head || record)) {
      try { await readBinaryInputFile(origin, installed, known?.build ?? builds?.[platform]); }
      catch (error) {
        if (!(error instanceof Refusal)) throw error;
        check.bundle = false;
        check.missing = [error.message];
      }
    }
    // A plan whose first frame the binary's own data crate baked is for the binary built from that crate (LLP 1030.007
    // D5): an older binary keeps its bundle, and only a new binary carries the change.
    if (update?.nativeData?.length) { check.bundle = false; check.warnings = []; check.missing = [`its binary predates these native sources: ${update.nativeData.join(', ')}`]; }
    const changes=admission?.usable?changesAgainst(selectedBundle,admission.head,sunsetFor(app,stream)):head?[{name:'exact.json',change:'repair',note:admission.problem}]:changesAgainst(selectedBundle,null,sunsetFor(app,stream));
    let seq=admission?.seq;
    if(changes.length && (check.bundle || item.platform)) {
      try {seq=await nextSeq(origin,app,stream,admission,`the head at ${origin.describe()}/${streamPath(stream)}/exact.json`);}
      catch(error) {
        if(!(error instanceof OriginUnavailable))throw error;
        rows.push({kind:'stream',platform,channel,compatibilityId,cohort:null,head:null,action:'unavailable',changes:[],reason:error.message});continue;
      }
    }
    if(admission&&!admission.usable)notes.push(`the head of ${streamPath(stream)} is unusable: ${admission.problem}`);
    notes.push(...check.warnings);
    rows.push({kind:'stream',platform,channel,compatibilityId,
      cohort:inputs?{L:inputs.store?.L??'?',E:inputs.executors??[]}:null,
      head:head?{seq:admission.seq,sha256:head.sha256,release:head.json.release??null,...(!admission.usable?{unusable:admission.problem}:{})}:null,
      action:check.bundle?(changes.length?'bundle':'current'):'binary',seq,changes:check.bundle?changes:[],
      ...(check.bundle?{receipt:installed}:{reason:check.missing.join('; ')}),
    });
    const pending=candidate?.pendingInputs ?? [], listed=pending.length>12?`${pending.slice(0,12).join(', ')} and ${pending.length-12} more (all are in --json)`:pending.join(', ');
    if (pending.length) binary.set(platform, { compatibilityId, pendingInputs: pending, reason: platform==='android'
      ? `native inputs differ from the APK's: ${listed}; ${binaryCommand(app,'android')}`
      : `binary inputs changed: ${listed}; a native bake determines the new compatibility id` });
    else if(candidate&&compat[platform]&&(check.binary||!head&&!record)) binary.set(platform,{compatibilityId:compat[platform].id,reason:`binary inputs ${installed?.binary===candidate.binary.sha256?'have no previous release':'changed'}; compatibility id ${installed?.compat.id===candidate.compat.id?'unchanged':`moves to ${candidate.compat.id}`}`});
  }
  // Android's binary is the APK, which its own verb builds (LLP 1030.006 D6, LLP 1030.007 D5).
  if(platforms.includes('android')) {
    const apk=binaryCommand(app,'android');
    const android=rows.filter(r=>r.kind==='stream'&&r.platform==='android');
    if(app.manifest.deploy?.store?.android!=='A') binary.set('android',{compatibilityId:null,reason:`deploy.store.android is "0": the APK links no update store; deliver changes in ${apk}`});
    else if(!android.length) binary.set('android',{compatibilityId:null,reason:`no Android stream on ${channel} and no production APK receipt to start one: ${apk}, with EXACT_UPDATE_GENESIS=1 for a new stream; then deploy or push publishes its first update`});
    else for(const row of android.filter(r=>r.action==='binary')) row.reason=`${row.reason}; ${apk}`;
  }
  for(const [platform,card] of binary) rows.push({kind:'binary',platform,action:'binary',...card});

  return { release, snapshot: { id: snapshot.id ?? snapshot.commit, commit: snapshot.commit, dirty: snapshot.dirty, changes: snapshot.changes,
    ...(snapshot.sources ? { sources: snapshot.sources.map(({ roles, commit, workingSha256 }) => ({ roles, commit, workingSha256 })) } : {}) },
  app: { id: app.id, name: app.displayName }, channel, origin: { kind: origin.kind, location: origin.describe() }, dryRun: !opts.yes, notes, rows,
  // What the app can reach (LLP 1069.008 D7): the bake's rows, the same union on every platform, and the vendor keys.
  reach: withVendorReach((compat.web ?? Object.values(compat).find((c) => c?.reach))?.reach?.rows ?? null, app.manifest) };
}

/** The reach table (LLP 1069.008 D7): each grant line, its purpose in the
 * base locale, and what enforces it: the runtime, the OS, or only a native
 * module's declaration. */
export function renderReach(rows) {
  if (!rows?.length) return [];
  const width = (key, cap) => Math.min(cap, Math.max(key.length, ...rows.map((r) => (r[key] ?? '—').length + (key === 'purpose' && r.purpose ? 2 : 0))));
  const g = width('grant', 44), p = width('purpose', 44);
  return ['what this app can reach:', `  ${'reach'.padEnd(g)}  ${'purpose'.padEnd(p)}  enforced by`,
    ...rows.map((r) => `  ${r.grant.padEnd(g)}  ${(r.purpose ? JSON.stringify(r.purpose) : '—').padEnd(p)}  ${r.enforced}`)];
}

// ------------------------------------------------------------------ printing

/** The table in D3's shape: the release line, one row per line with its carrier on the right. */
export function renderTable(table) {
  const line = (label, detail, action) => `${label.padEnd(8)} ${detail.padEnd(60)} → ${action}`;
  const out = [`release ${table.release} · snapshot ${(table.snapshot.id ?? table.snapshot.commit).slice(0, 12)}${table.snapshot.dirty ? ' (DIRTY)' : ''} · channel ${table.channel} · origin ${table.origin.location}${table.origin.kind === 'https' ? ' (read-only)' : ''}`];
  for (const note of table.notes) out.push(`!! ${note}`);
  for (const row of table.rows) {
    if (row.kind === 'origin') {
      const f = row.files;
      if (row.action === 'unavailable') { out.push(line('origin', `web app: ${row.reason}`, 'unavailable')); continue; }
      const summary = [f.new.length ? `${f.new.length} new` : '', f.changed.length ? `${f.changed.length} changed` : '', f.current.length ? `${f.current.length} current` : '', f.removed?.length ? `${f.removed.length} removed` : ''].filter(Boolean).join(', ');
      const named = [...f.changed, ...f.new, ...(f.removed ?? [])].filter((n) => !n.startsWith('assets/') && !n.startsWith('deck/') && !n.startsWith('shaders/')).slice(0, 6);
      out.push(line('origin', `web app${row.compatibilityId ? ` (cohort ${row.compatibilityId.slice(0, 8)})` : ''}: ${summary}${named.length ? ` — ${named.join(', ')}` : ''}`, row.action === 'publish' ? 'publish (atomic web root)' : 'current'));
      continue;
    }
    if (row.kind === 'binary') {
      out.push(line(row.platform, row.reason, 'binary'));
      continue;
    }
    const cohort = row.cohort ? ` (L=${row.cohort.L}, E={${row.cohort.E.join(',')}})` : '';
    const head = row.head ? ` — head seq ${row.head.seq}${row.head.release ? ` (${row.head.release})` : ''}` : ' — no head';
    out.push(`${(row.platform ?? '?').padEnd(8)} stream ${row.compatibilityId.slice(0, 8)}${cohort}${head}`);
    if (row.action === 'unavailable') { out.push(line('', row.reason, 'unavailable')); continue; }
    if (row.action === 'binary') { out.push(line('', row.reason, 'binary')); continue; }
    if (row.action === 'current') { out.push(line('', 'app.plan and every asset as the head names them', `current (seq ${row.seq})`)); continue; }
    const assets = row.changes.filter((c) => c.name !== 'app.plan');
    const detail = !row.head
      ? `app.plan, ${assets.length} asset${assets.length === 1 ? '' : 's'}: new`
      : row.changes.map((c) => `${c.name} ${c.change}${c.note ? ` (${c.note})` : ''}`).join(', ');
    out.push(line('', detail, `bundle seq ${row.seq}`));
  }
  const binaries = table.rows.filter((r) => r.action === 'binary'), names = (rows) => [...new Set(rows.map((r) => [r.platform ?? '?', r.compatibilityId?.slice(0, 8)].filter(Boolean).join(' ')))].join(', ');
  const apks = binaries.filter((r) => r.platform === 'android'), later = binaries.filter((r) => r.platform !== 'android');
  if (later.length) out.push(`binary needed: ${names(later)} — a later verb (LLP 1030.000 §6); independently safe bundle rows still publish`);
  if (apks.length) out.push(`new APK needed: ${names(apks)} — ${APK_COMMAND}; independently safe bundle rows still publish`);
  out.push(...renderReach(table.reach));
  return out.join('\n');
}

// ---------------------------------------------------------------- publishing

/** A web root's public files: the wasm build's allowlist, and a JS-target
 * root's whole tree besides (its content-named chunks and rendered pages;
 * no dot path but the allowlist's, so never its `.gen`). */
function webRootFiles(web) {
  const names = new Set(listPublicFiles(web));
  // A JS-target build publishes its whole tree, less a development source map:
  // it names the app's source files, and publication omits it (README, maps).
  if (!existsSync(resolve(web, 'app.wasm'))) for (const name of listBuildFiles(web)) if (!name.endsWith('.plan.map.json')) names.add(name);
  return [...names].sort();
}

/** Capture one complete web graph. The identity binds every original byte
 * and this encoding version; generated links all name that immutable tree. */
export function webRelease(web) {
  const files = webRootFiles(web).map((name) => ({ name, body: readStaticCandidate(web, name) }));
  const source = files.map(({ name, body }) => ({ name, sha256: sha256(body) }));
  const id = sha256(canonicalBytes({ webRoot: 1, source }));
  const prefix = `/${webReleasePath(id)}/`;
  let report = null;
  for (const file of files) {
    file.sourceSha256 = sha256(file.body);
    if (file.name === 'index.html') {
      const html = file.body.toString('utf8');
      // @ref LLP 1038 D7 — a bake anchors deep locations at /; a published
      // page anchors assets in its captured release, keeping the location.
      const base = /<base\s+href=["']\/["']\s*\/?\s*>/i;
      if (/<base\b/i.test(html.replace(base, ''))) refuse('the baked index defines a non-root or duplicate base URL');
      file.body = Buffer.from(base.test(html) ? html.replace(base, `<base href="${prefix}">`)
        : html.replace(/(<meta charset="utf-8">)/i, `$1\n<base href="${prefix}">`));
      if (!file.body.toString('utf8').includes('<base ')) file.body = Buffer.from(`<base href="${prefix}">\n${html}`);
      file.body = Buffer.from(file.body.toString().replace('href="./exact.json"', `href="${prefix}exact.json"`));
    } else if (file.name.endsWith('.html') && /<base\s+href=["']\/["']\s*\/?\s*>/i.test(file.body.toString('utf8'))) {
      // A JS-target root's other documents (its rendered pages, the shell)
      // anchor in the release as index.html does.
      file.body = Buffer.from(file.body.toString('utf8').replace(/<base\s+href=["']\/["']\s*\/?\s*>/i, `<base href="${prefix}">`));
    } else if (file.name === 'manifest.json') {
      const manifest = JSON.parse(file.body.toString('utf8'));
      // Manifest navigation remains canonical after moving the manifest
      // itself. W3C appmanifest resolves id against the start URL's origin;
      // other navigation members resolve against the manifest URL.
      const origin = 'https://exact.invalid';
      const canonical = (value) => {
        if (typeof value !== 'string' || !value) return value;
        const url = new URL(value, origin + '/manifest.json');
        return url.origin === origin ? url.pathname + url.search + url.hash : value;
      };
      for (const key of ['start_url', 'scope', 'id']) if (key in manifest) manifest[key] = canonical(manifest[key]);
      manifest.start_url ||= '/';
      const asset = (row) => {
        if (typeof row?.src !== 'string') return;
        const url = new URL(row.src, origin + '/manifest.json');
        const name = decodeURIComponent(url.pathname.slice(1));
        if (url.origin === origin && files.some((f) => f.name === name)) row.src = prefix + name.split('/').map(encodeURIComponent).join('/') + url.search + url.hash;
      };
      for (const row of [...(manifest.icons ?? []), ...(manifest.screenshots ?? [])]) asset(row);
      for (const shortcut of manifest.shortcuts ?? []) {
        shortcut.url = canonical(shortcut.url);
        for (const icon of shortcut.icons ?? []) asset(icon);
      }
      if (manifest.share_target?.action) manifest.share_target.action = canonical(manifest.share_target.action);
      for (const row of manifest.protocol_handlers ?? []) row.url = canonical(row.url);
      for (const row of manifest.file_handlers ?? []) row.action = canonical(row.action);
      file.body = Buffer.from(JSON.stringify(manifest));
    } else if (file.name === 'exact.json') {
      // The index is published as built: its cards resolve against its own URL.
      const envelope = JSON.parse(file.body.toString('utf8'));
      const index = envelope.assets && files.find((f) => f.name === 'assets.json');
      if (envelope.assets && !index) refuse('web envelope names an asset index the build does not hold');
      for (const card of [envelope.plan, ...(index ? readAssetIndex(envelope.assets, index.body, { bounded: false }) : [])]) {
        const name = card === envelope.plan ? 'app.plan' : card.name;
        const captured = files.find((f) => f.name === name);
        if (!captured || card.sha256 !== sha256(captured.body) || card.bytes !== captured.body.length) refuse(`web envelope does not bind ${name}`);
      }
      envelope.plan.url = prefix + 'app.plan';
      if (envelope.assets) envelope.assets.url = prefix + 'assets.json';
      file.body = canonicalBytes(envelope);
      // Said, never refused: a browser loads a root whatever its envelope weighs.
      report = `the web root's ${envelopeReport(file.body.length, index ? index.body.length : null, envelope.assets?.count ?? 0)}`;
    }
  }
  const pointer = { webRoot: 1, id, files: files.map(({ name, body, sourceSha256 }) => ({ name, sourceSha256, sha256: sha256(body), bytes: body.length })) };
  return { pointer, files, report };
}

/** Every payload lands immutably and is read back before the only mutable
 * pointer moves. A failed or concurrent publish cannot damage the prior graph. */
export async function publishRoot({ origin, row, web, log = () => {} }) {
  const { pointer, files, report } = webRelease(web);
  return origin.withLock(webRootStream, async () => {
    const before = await origin.get(webRootPath);
    if (before && parseWebRoot(before).id === pointer.id) {
      const complete = await Promise.all(pointer.files.map(async (card) => {
        const have = await origin.get(`${webReleasePath(pointer.id)}/${card.name}`);
        return have && sha256(have) === card.sha256 && have.length === card.bytes;
      }));
      if (complete.every(Boolean)) return { ...row, action: 'current', root: pointer.id };
    }
    for (const file of files) {
      const path = `${webReleasePath(pointer.id)}/${file.name}`;
      await origin.put(path, file.body, { immutable: true });
      const have = await origin.get(path);
      if (!have?.equals(file.body)) refuse(`web release readback failed: ${path}`);
    }
    const bytes = canonicalBytes(pointer);
    try { await origin.putHead(webRootStream, bytes, { previousDigest: before ? sha256(before) : null }); }
    catch (error) {
      // A transport failure after commit is success only when exact readback
      // proves this pointer won; otherwise preserve the original refusal.
      if (!(await origin.get(webRootPath))?.equals(bytes)) throw error;
    }
    log(`  origin: ${files.length} immutable files verified; atomic web root ${pointer.id.slice(0, 12)}${report ? `; ${report}` : ''}`);
    return { ...row, action: 'published', root: pointer.id, written: files.map((f) => f.name) };
  });
}

// -------------------------------------------------------------------- deploy

async function deployCaptured(opts, capsule) {
  if (capsule?.version !== 1 || typeof capsule.run !== 'string'
    || typeof capsule.sourceRoot !== 'string' || typeof capsule.exactRoot !== 'string'
    || typeof capsule.release !== 'string' || !capsule.snapshot || !capsule.app
    || !Array.isArray(capsule.snapshot.sources)
    || capsule.snapshot.sources.some((source) => typeof source?.repo !== 'string')) {
    refuse('the private deploy capsule is malformed');
  }
  const run = canonicalPath(capsule.run);
  const sourceRoot = canonicalPath(capsule.sourceRoot);
  const exactRoot = canonicalPath(capsule.exactRoot);
  const liveRepos = capsule.snapshot.sources.map((source) => canonicalPath(source.repo));
  if (basename(sourceRoot) !== 'source' || !basename(dirname(sourceRoot)).startsWith('exact-source-capture-')
    || liveRepos.some((repo) => inside(repo, sourceRoot)) || !inside(sourceRoot, exactRoot)
    || inside(run, sourceRoot) || inside(sourceRoot, run) || exactRoot !== canonicalPath(ROOT)) {
    refuse('the private deploy capsule does not name this captured source tree');
  }
  process.env.CARGO_TARGET_DIR = canonicalPath(capsule.app.target);
  if (capsule.app.external) process.env.EXACT_APP_DIR = canonicalPath(capsule.app.dir);
  else delete process.env.EXACT_APP_DIR;
  // A path names the live tree; a name must retain the caller's crate identity.
  const selector = opts._[0];
  const app = resolveApp(/[\\/]|^\.\.?$/.test(selector ?? '') ? capsule.app.dir : selector);
  requireReleasePins(app);
  if (canonicalPath(app.dir) !== canonicalPath(capsule.app.dir)
    || canonicalPath(app.workspace) !== canonicalPath(capsule.app.workspace)) {
    refuse('the captured app resolver does not select the app and workspace frozen by the launcher');
  }
  const snapshot = capsule.snapshot;
  const release = capsule.release;
  const channel = opts.channel ?? channelOf(app.manifest);
  validateChannel(channel);
  const originSpec = opts.origin ?? channelOrigin(app.manifest, channel) ?? app.origin;
  if (!originSpec) refuse(`no origin for the channel ${channel}: pass --origin <dir|url> or name deploy.channels.${channel} in app.json`);
  const origin = openOrigin(originSpec);
  // An origin that holds only update streams (AppDrop) publishes no web root.
  if (origin.servesWeb === false && (opts.only === 'origin' || opts.platform.includes('web'))) refuse(`${origin.describe()} holds update streams, not a web app: publish the web root to another origin`);
  // Nor does a variant, on any origin: it would replace the site with the variant's build (LLP 1030.008 D7).
  const variant = app.manifest.variant?.name;
  if (variant && (opts.only === 'origin' || opts.platform.includes('web'))) refuse(`variant ${variant} publishes no web root or association files (LLP 1030.008 D7): deploy its native streams, or the app without --variant`);
  const wantOrigin = !variant && origin.servesWeb !== false && opts.only !== 'bundle' && (!opts.platform.length || opts.platform.includes('web'));
  const platforms = opts.only === 'origin' ? [] : nativePlatforms(app.manifest, opts.platform);
  if (!wantOrigin && !platforms.length) refuse(`nothing to classify: ${opts.only ? `--only ${opts.only}` : ''} ${opts.platform.length ? `--platform ${opts.platform.join(',')}` : ''} leaves no row`);
  const log = (text) => process.stderr.write(`${text}\n`);

  // Refuse before the bake what the bake cannot fix: a read-only origin, a missing or mismatched key.
  if (opts.yes && !origin.writable) refuse(`${origin.describe()} is an https origin, read-only in v1: point --origin at the directory the host serves (an object-store adapter with a conditional put is owed)`);
  const signer = opts.yes && platforms.length ? loadSigner(app, opts.keys) : null;
  if (signer) log(`signing as ${signer.keyId} (${signer.path})`);
  if (signer) origin.useSigner?.(signer);

  const env = sealedSourceEnv(sourceRoot, { CARGO_TARGET_DIR: app.target, EXACT_UPDATE_TRUST: 'production' });
  // The live app's production receipts can restore a missing cohort. An Android receipt
  // also starts its stream (LLP 1030.006 D6, LLP 1030.007 D4).
  const receipts = capsule.receipts;
  if (!Array.isArray(receipts) || receipts.some((r) => typeof r?.path !== 'string' || r.build?.version !== 1 || r.build.compat?.inputs?.app !== app.id)) refuse('the private deploy capsule names malformed production receipts');
  const knownStreams = platforms.length ? await streams(origin, app, channel, { deploying: true, platforms, builds: receipts.map((r) => r.build) }) : [];
  const anchors = new Map(receipts.map((r) => [r.build.compat.id, r.path]));
  const nativeBakes = platforms.filter(platform => platform !== 'android' && (!knownStreams.some(s => s.platform === platform && s.cohort)
    || knownStreams.some(s => s.platform === platform && s.needsEvidenceBake)));
  const webOnly = app.manifest.game === undefined && !namesNative(app.manifest);
  log(`snapshot ${snapshot.id}${snapshot.sources.length > 1 ? ` (${snapshot.sources.map((source) => `${source.roles.join('+')} ${source.commit.slice(0, 7)}`).join(', ')})` : ''}${snapshot.dirty ? ' + uncommitted changes (--dirty)' : ''}; ${webOnly ? 'building the web root, no stream named,' : 'baking'} into ${run}`);
  const web = webOnly ? null : bake(app, run, exactRoot, sourceRoot);
  const webRoot = wantOrigin && app.manifest.game === undefined ? bakeJs(app, run, web, exactRoot, sourceRoot) : web;
  const bundle = webOnly ? null : readBundle(web, app);
  const builds = webOnly ? {} : {web:readBuilds(app,{EXACT_UPDATE_TRUST:'production',EXACT_BAKE_OUTPUT:resolve(run,'bake')}).find(r=>r.compat.inputs.platform==='web')};
  if(!webOnly&&!builds.web)refuse('the web build emitted no completed graph receipt');
  for(const platform of nativeBakes)builds[platform]=buildFor(app,platform,sourceRoot,run);
  const compat=Object.fromEntries(Object.entries(builds).map(([p,r])=>[p,r.compat]));
  if (!webOnly) holdBundles(bundle, builds, resolve(run, 'bake'));
  if (!webOnly && rustPackage(app) && nativeBakes.length) {
    const held = bundle.platforms ?? {};
    bundle.platforms = {};
    const env = sealedSourceEnv(sourceRoot, {CARGO_TARGET_DIR:app.target,EXACT_UPDATE_TRUST:'production'});
    const nativeTargets = [...new Set(nativeBakes.filter(p=>['native','tiered'].includes(builds[p].compat.inputs.rustMode)).map(p=>builds[p].compat.target))];
    const variants = new Map();
    for (const target of nativeTargets.length ? nativeTargets : [null]) variants.set(target, await buildRust(app,{compat:builds.web.compat,env,nativeTarget:target,plan:bundle.plan.bytes,profile:'release'}));
    for (const platform of nativeBakes) {
      const build=builds[platform];
      let produced=variants.get(build.compat.target) ?? variants.values().next().value;
      // The signed module of the stream's last published release stands for
      // identical code signed with the same certificate (rust.mjs).
      const signed=['native','tiered'].includes(build.compat.inputs.rustMode) && build.compat.target.includes('apple');
      const reused=signed && publishedSignature(produced?.variants.native?.bytes, await publishedModule(origin, app, {channel, compatibilityId:build.compat.id}));
      if (reused) { produced={...produced,variants:{...produced.variants,native:{...produced.variants.native,bytes:reused}}}; log(`  ${platform}: the published Rust module's signature stands (same code, same certificate)`); }
      const result=rustBundle(app,held[platform] ?? bundle,build,produced);
      builds[platform]=result.build; bundle.platforms[platform]=result.bundle;
    }
  }
  if (!webOnly) log(`compatibility ids: ${Object.entries(compat).map(([p, c]) => `${p} ${c.id}`).join(', ')}`);

  for (const stream of knownStreams) {
    const baked = builds[stream.platform];
    if (stream.needsEvidenceBake && baked?.compat.id === stream.stream.compatibilityId) stream.build = baked;
  }
  const updates = await streamCandidates(app, origin, knownStreams.filter(s => s.cohort), env, { snapshot: { bundle, compat: builds.web?.compat, graph: builds.web?.graph } });
  const candidates = new Map(updates.map(update => [update.row.compatibilityId, update]));
  const table = await classify({ app, opts, origin, channel, snapshot, release, web: webRoot, bundle, compat, builds, platforms, wantOrigin, candidates, knownStreams, anchors });
  if (webOnly) table.notes.push('app.json names no native platform under host or deploy, so this publishes the web root alone: no stream, and no envelope for a native client');
  if (!opts.json) console.log(renderTable(table));

  if (!opts.yes) {
    if (opts.json) console.log(JSON.stringify(table));
    else console.log('dry run: nothing written — add --yes to publish');
    return 0;
  }

  const published = [];
  const refused = [];
  const failed = [];
  log('publishing');
  for (const row of table.rows) {
    if (row.kind === 'origin') {
      if (row.action === 'unavailable') { failed.push({ kind: 'origin', error: row.reason }); log(`  origin: unavailable — ${row.reason}`); continue; }
      if (row.action !== 'publish') { published.push({ ...row, action: 'current' }); continue; }
      // A step that fails leaves what was there (D3 item 5); the run goes on to the next row and exits 1.
      try { published.push(await publishRoot({ origin, row, web: webRoot, log })); } catch (e) { failed.push({ kind: 'origin', error: e.message }); log(`  origin: failed — ${e.message}`); }
      continue;
    }
    const name = [row.platform ?? '?', row.kind, row.compatibilityId?.slice(0, 8)].filter(Boolean).join(' ');
    if (row.action === 'unavailable') { failed.push({ platform: row.platform, compatibilityId: row.compatibilityId, error: row.reason }); log(`  ${name}: unavailable — ${row.reason}`); continue; }
    if (row.action === 'binary') { refused.push({ platform: row.platform, compatibilityId: row.compatibilityId, reason: row.reason }); log(`  ${name}: refused — ${row.reason}`); continue; }
    try {
      const update = candidates.get(row.compatibilityId);
      const recoveryBuild = knownStreams.find(s => s.stream.compatibilityId === row.compatibilityId)?.build ?? builds[row.platform];
      const result = await publishStream({ origin, row, bundle: update?.bundle ?? streamBundle(bundle, row.platform, (row.receipt?.compat ?? compat[row.platform])?.inputs), compat: row.receipt?.compat ?? compat[row.platform],
        app, signer, release, snapshot: table.snapshot, opts, log, build: update?.build ?? builds[row.platform], recoveryBuild });
      published.push(result);
      log(result.action === 'published' ? `  ${name}: head seq ${result.seq} (${result.head.sha256.slice(0, 12)}), previous ${result.previous ? result.previous.slice(0, 12) : 'none'}` : `  ${name}: ${result.note}`);
    } catch (e) {
      failed.push({ platform: row.platform, compatibilityId: row.compatibilityId, error: e.message });
      log(`  ${name}: failed — ${e.message}; ${e.headOutcomeUnknown ? 'the head outcome is unknown and must be inspected' : "this release's head is not visible"}`);
    }
  }
  const outcome = { ...table, dryRun: false, published, refused, failed };
  if (opts.json) console.log(JSON.stringify(outcome));
  else {
    const heads = published.filter((p) => p.kind === 'stream' && p.action === 'published');
    console.log(`published ${release}: ${heads.length} head${heads.length === 1 ? '' : 's'}${published.some((p) => p.kind === 'origin' && p.action === 'published') ? ', the web root' : ''}${published.some((p) => p.kind === 'appdrop' && p.action === 'published') ? ', an AppDrop version' : ''}${refused.length ? `; ${refused.length} refused (binary)` : ''}${failed.length ? `; ${failed.length} FAILED` : ''}`);
  }
  return failed.length ? 1 : 0;
}

/** An explicitly supplied `CARGO_TARGET_DIR` outside the live repositories
 * is one cache for every deploy its caller runs (the deploy smoke's calls).
 * Cargo keys path crates by path and mtime, so a capture at a fresh private
 * path rebuilt every crate on every call. These deploys take turns, capture
 * at one path inside that target with the live mtimes, and build in a Cargo
 * cache beside it that no other build shares — one of each per set of
 * captured repositories, which fixes every absolute path a build records.
 * What is captured, and how it is frozen, is unchanged. */
async function deploy(opts) {
  const locatedApp = resolveApp(opts._[0]);
  if ((locatedApp.manifest.host?.web?.base ?? "/") !== "/") throw new Error("host.web.base: deploy and the signed update store require /; publish the web-build directory at its configured base with a static host or serve");
  requireReleasePins(locatedApp);
  const target = process.env.CARGO_TARGET_DIR ? canonicalPath(process.env.CARGO_TARGET_DIR) : null;
  if (!target || [locatedApp.dir, ROOT].some((dir) => inside(repoTop(dir), target))) return launch(locatedApp, opts);
  const cache = resolve(target, 'deploy');
  const layout = (sources) => sha256(sources.map((source) => source.repo).sort().join('\0')).slice(0, 16);
  mkdirSync(cache, { recursive: true });
  let entered = false;
  try {
    return await filesystemLock(cache, 'held/.lock', () => {
      entered = true;
      return launch(locatedApp, opts, {
        captureRoot: (sources) => resolve(cache, `exact-source-capture-${layout(sources)}`),
        target: (sources) => resolve(cache, `cargo-${layout(sources)}`),
      });
    });
  } catch (error) {
    if (!entered && error.message.includes('locked by another')) refuse(`another deploy is using the Cargo target ${target}; wait for it, or give this one its own CARGO_TARGET_DIR`);
    throw error;
  }
}

/** The live app's production receipts for native binaries with an update store. */
function productionReceipts(app) {
  const env = { EXACT_UPDATE_TRUST: 'production' }, directory = bakeOutput(app, env);
  return readBuilds(app, env).filter(({ trust, compat: { inputs } }) => trust === 'production' && inputs.platform !== 'web' && inputs.store?.L !== '0')
    .map((build) => ({ path: resolve(directory, `${build.compat.inputs.platform}-${build.compat.target}.build.json`), build }));
}

/** The live module graph is only a launcher: freeze and relocate all source,
 * then execute the publisher itself from that captured Exact tree. This keeps
 * app resolution, bake, classification, signing, and publication on one
 * immutable implementation even when the checkout changes during the run. */
function launch(locatedApp, opts, cache = {}) {
  const snapshot = snapshotOf(locatedApp, { ...opts, captureRoot: cache.captureRoot });
  try {
    const release = opts.release ?? defaultRelease(snapshot.id);
    const run = deployRun(locatedApp.target, release);
    const materialized = materializeSnapshot(snapshot, run, locatedApp, cache.target?.(snapshot.sources));
    const capsule = {
      version: 1, snapshot, release, run, sourceRoot: materialized.sourceRoot,
      exactRoot: materialized.exactRoot,
      app: {
        name: locatedApp.name, dir: materialized.app.dir, live: canonicalPath(locatedApp.dir),
        workspace: materialized.app.workspace, target: materialized.app.target,
        external: canonicalPath(locatedApp.workspace) !== canonicalPath(ROOT),
      },
      // The captured process bakes into its own target.
      receipts: productionReceipts(locatedApp),
    };
    const capsulePath = resolve(materialized.sourceRoot, '.deploy-capsule.json');
    writeFileSync(capsulePath, `${JSON.stringify(capsule)}\n`, { flag: 'wx', mode: 0o600 });
    const env = sealedSourceEnv(materialized.sourceRoot, {
      CARGO_TARGET_DIR: materialized.app.target,
      EXACT_DEPLOY_CAPSULE: capsulePath,
    });
    const child = spawnSync(process.execPath,
      [canonicalPath(resolve(materialized.exactRoot, 'scripts/deploy.mjs')), ...process.argv.slice(2)],
      { cwd: process.cwd(), env, stdio: 'inherit' });
    const consumed = !existsSync(capsulePath);
    if (child.error) refuse(`could not execute the captured deploy publisher: ${child.error.message}`);
    if (child.status === null) refuse(`the captured deploy publisher ended on signal ${child.signal ?? 'unknown'}`);
    if (!consumed) refuse('the captured deploy publisher exited without consuming its private capsule');
    return child.status;
  } finally {
    disposeSnapshot(snapshot);
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.help || !opts._.length) { console.log(USAGE); return opts.help ? 0 : 2; }
  if (opts._[0] === 'keygen') return keygen(opts, USAGE);
  const capsulePath = process.env.EXACT_DEPLOY_CAPSULE;
  if (capsulePath) {
    delete process.env.EXACT_DEPLOY_CAPSULE;
    let capsule;
    try { capsule = JSON.parse(readFileSync(capsulePath, 'utf8')); }
    catch (error) { refuse(`could not read the private deploy capsule: ${error.message}`); }
    rmSync(capsulePath, { force: true });
    return deployCaptured(opts, capsule);
  }
  return deploy(opts);
}

if (process.argv[1] && canonicalPath(process.argv[1]) === canonicalPath(fileURLToPath(import.meta.url))) {
  main().then((code) => { process.exitCode = code; }, (e) => {
    if (e instanceof Refusal) { console.error(`exact deploy: ${e.message}`); process.exitCode = 1; }
    else { console.error(e); process.exitCode = 1; }
  });
}
