// The dev loop on the JS target (LLP 1071): what `host/web/dev.mjs` runs for
// an app the JS target takes, so a developer runs the runtime the app ships.
// An edit — the Contract, TypeScript, Rust data or GPU sources, assets, or
// this runtime and compiler — rebuilds the app (`host/web-js/build.mjs
// --render none`, into a stage renamed over dist/, so a request sees the old
// build or the new one). Cargo checks the Rust module's inputs, including
// generated shapes, and reuses unchanged artifacts. Every open page reloads:
// the plan is compiled ahead of time, so a new plan is a new program.
// The old page checkpoints the wasm loop's carried set to this server
// immediately before that reload; the next document consumes it once.
// A build that fails shows its errors in the page and the page keeps the last good build.
// `host/web/dev.mjs --wasm` is the resident wasm loop (a plan restarts in
// place in ~20 ms, state carried).
import { spawn, spawnSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { createServer, request } from 'node:http';
import { copyFileSync, existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, utimesSync, watch as fsWatch, writeFileSync } from 'node:fs';
import { basename, dirname, relative, resolve, sep } from 'node:path';
import { acceptsHTML, appDocumentPath, webRequestURL } from '../../scripts/origin.mjs';
import { appDigest, compilerError, compilerWarnings, INPUT_TREE, OUTPUT, listenOn, oneScheme } from '../../scripts/agent-launch.mjs';
import { builtSettings } from '../../js/bake/src/__exact_env.mjs';
import { alsoOnIPv6Loopback, appManifestDigest, appSources, buildFileCards, listenDelay, replaceBuild, saveTrace, sendStaticBody, watchLauncher, webContentType } from '../web/serve.mjs';
import { sendDevBody } from '../web/compression.mjs';
import { generationFile, generationOf, generationPath, servedFile } from '../web/generations.mjs';
import { besidePattern } from '../web/beside.mjs';
import { agentParameters, editQuery } from '../web/navigation/agent-parameters.js';
import { cargoContractReads, changedContractReads, contractReadReceipt } from '../../scripts/web-build.mjs';
import { partitionWebRoots, webSourceRoots } from '../web/build.mjs';
import { cargoEnvironment, shaderWatchRoots } from '../../scripts/app.mjs';
import { within } from '../../scripts/paths.mjs';
import { localInstaller } from '../web/local-install.mjs';
import { attachDevControls, createLaunchGate } from '../web/dev-keys.mjs';
import { designPath, frameOnlyByTool, formaServer } from '../../scripts/forma-server.mjs';
import { pluginOnLoopback } from '../../scripts/forma-remote.mjs';
import { projectCanvas } from '../../scripts/forma-canvas.mjs';
import { mapCard, residentPlanMaps } from '../../scripts/forma-inspect.mjs';
import { serveCommands, serveReport, streamFrame } from '../../scripts/forma-builds.mjs';
import { EXE, depInfoOf, fresh, freshCompiler, webCompiler, webCompilerFrom } from './module.mjs';
import { RustMissing, launch, rustMissing, toolEnv } from '../../scripts/tools.mjs';
import { hostModuleSources } from './glue.mjs';
import { engagement, whenRendered } from '../web/engagement.js';
import { schemeHead } from '../web/look.mjs';
import { INSPECT_EVENTS } from './inspect-dev.js';
import { frameLoops, galleryLoop } from './dev-gallery.mjs';
import { inlineWhy as inlineWhyOf, same, sameShape } from './dev-inline.mjs';
import { DEV_STATUS_TYPE, FAILED, PHASE, gist } from '../web/dev-phase.mjs';
import { startupBuilds, stopBuildTree } from '../web/dev-startup.mjs';
import { findMovedInput, watchDirectoryInputs } from '../web/dev-watch.mjs';
import { devAttach } from './dev-attach.mjs';
import { fileURLToPath } from 'node:url';
import { declaredSources, installedFileDependencies } from '../../scripts/file-dependencies.mjs';

const CHECKPOINT_BYTES = 16 * 1024 * 1024, CHECKPOINTS = 8;

const root = resolve(fileURLToPath(new URL('../..', import.meta.url)));
// (What a build in `dist` keeps beside it, `dist.gen` and the rest, is no source: beside.mjs.)
const skipped = new RegExp(String.raw`(^|\/)(target|dist|${besidePattern()}|node_modules|conformance)(\/|$)|(^|\/)\.|\.md$`);
// Input rules and manifest paths use `/`, while fs.watch reports native separators.
const watch = (path, options, notify) => fsWatch(path, options, (event, name) => notify(event, name == null ? name : name.replaceAll(sep, '/')));
const backendFile = (name) => /^\.exact(?:\/backend-origin)?$/.test(name);
/** The files beside app.json a setting is read from (`import.meta.env`, LLP 1153 D4): inputs, though dot files. */
const settingsFile = (name) => /^\.env(?:\.local)?$/.test(name);
/** Whether an entry or its link target changed from `since` (ms) until now.
 * A replaced link counts even when its target is older. Status changes also
 * catch an older file renamed over an input. Future timestamps do not prove an
 * edit. A missing path throws; callers handle its absence. */
const changedSince = (path, since) => {
  const entry = lstatSync(path), now = Date.now() + 1;
  const stats = entry.isSymbolicLink() ? [entry, statSync(path)] : [entry];
  return stats.some(s => [s.mtimeMs, s.ctimeMs].some(t => t >= since && t <= now));
};
/** Whether a watcher's event for `path` is an edit since `since`: macOS reports a build's reads of a tree (the assets it
 * copies) as events too, and a path unchanged since then is none. A path that is gone is an edit. */
const movedSince = (path, since) => { try { return changedSince(path, since); } catch { return true; } };
/** The inputs that moved while a build ran, as its set-aside line names them (stage 15 D1.5): each by its path under
 * the app (a package's as it lies), three at most and how many more; "an input" when none was seen by name. */
const movedWords = (paths, dir) => {
  const names = [...new Set(paths)].map((p) => (relative(dir, p).startsWith('..') ? p : relative(dir, p)) || '.');
  if (!names.length) return 'an input';
  const shown = names.slice(0, 3).join(', ');
  return names.length > 3 ? `${shown} and ${names.length - 3} more` : shown;
};

let building = null; // the build in flight, stopped with the server
/** Stop the build in flight and what it runs (its own process group). */
const stopBuild = (signal = 'SIGTERM') => {
  if (!building) return;
  if (process.platform === 'win32') { void stopBuildTree(building); return; }
  const pid = building.pid;
  try { process.kill(-pid, signal); } catch { building.kill(signal); }
  // One that does not stop is killed in 5 s, its group with it (not once
  // it is gone: its group id could be another's by then).
  if (signal !== 'SIGKILL') building.escalate ??= setTimeout(() => { try { process.kill(-pid, 'SIGKILL'); } catch { /* gone */ } }, 5000).unref();
};
// The sources the last build read that were there as the next began (one
// absent when consulted is no source gone).
let lastSources = [];

/** The Contract packages a build read (LLP 1091 D10), outside the app and
 * its skipped `node_modules`: the dev loop watches them too. */
function devPackages(stage) {
  try {
    const sources = JSON.parse(readFileSync(resolve(stage, '.gen', 'dev-sources.json'), 'utf8'));
    const files = sources.sources ?? [], packages = sources.packages ?? [];
    const packageFiles = files.filter(path => packages.some(dir => within(dir, path)));
    return { trees: sources.trees ?? [], sources: files, shallow: [
      ...(sources.shallow ?? []), ...packageFiles.map(path => [dirname(path), basename(path)]),
    ] };
  } catch { return { trees: [], shallow: [], sources: [] }; }
}

/** The development build's design (`exact-web-js --dev-reload`'s
 * `dev-design.json`: structure, digest, tokens), or null. */
function devDesign(stage) {
  try { return JSON.parse(readFileSync(resolve(stage, '.gen', 'dev-design.json'), 'utf8')); } catch { return null; }
}

/** The SHA-256 of the design file a build in `dir` was compiled from, as
 * its source map records it (LLP 1122 D5), or null. */
function mapDesignSource(app, dir) {
  try {
    const file = realpathSync(designPath(app.dir));
    return JSON.parse(readFileSync(resolve(dir, 'app.plan.map.json'), 'utf8')).sources?.find((s) => { try { return realpathSync(s.file) === file; } catch { return false; } })?.sha256 ?? null;
  } catch { return null; }
}

/** One build of `app` into `dist` through a stage under the app's ignored
 * target/ (as the wasm build stages); resolves to null or the build's
 * errors (what the JS target refused, or a compile error). `keep(design,
 * logic)`, when it says so, keeps the build in `dist` (a value-only design
 * edit, LLP 1121 stage 4: the page takes a batch instead). `superseded()`,
 * when it says so as the build ends (an input moved since it began, or it
 * was stopped for one), or a source it read moved since, leaves `dist` as
 * it was and resolves `{superseded}`: what it read is older than the files.
 * With none, it is published whatever moved. `cancelled()` still sets it
 * aside during shutdown, including the final startup attempt. */
function build(app, dist, keep = () => false, compiler = null, superseded = null, cancelled = () => false) {
  // One stage per dist: two loops on one target/ (two apps outside a workspace, or one CARGO_TARGET_DIR) never
  // build into each other's.
  const stage = resolve(app.target, 'web-js-dev-stage', createHash('sha256').update(resolve(dist)).digest('hex').slice(0, 16));
  rmSync(stage, { recursive: true, force: true });
  // The app's `file:` packages as their directories hold them, before the build begins: installed during it, they
  // would be sources moved since it began, and it would be set aside (#115).
  try { installedFileDependencies(app.dir); } catch (error) { return Promise.resolve({ packages: devPackages(stage), error: error.message }); }
  const began = Date.now(), sources = appSources(app.dir, resolve(dist)).digest;
  // The app's own inputs beside its Contract sources, and which were there.
  const own = [designPath(app.dir) ?? resolve(app.dir, 'app.forma'), resolve(app.dir, 'app.ts'), resolve(app.dir, 'app.json'), resolve(app.dir, '.exact/backend-origin'), resolve(app.dir, '.env.local'), resolve(app.dir, '.env')];
  const there = new Set(own.filter((path) => existsSync(path)));
  const known = new Set(lastSources.filter((path) => existsSync(path)));
  return new Promise((done) => {
    // The JS target's build itself, rendering no pages (every route is the
    // shell), with the completion marker host/web/build.mjs writes.
    const child = building = spawn(process.execPath, [resolve(root, 'host/web-js/build.mjs'), app.name, '--out', stage, '--render', 'none', '--dev'],
      { cwd: root, env: { ...process.env, EXACT_APP_DIR: app.dir, ...(compiler ? { EXACT_WEB_COMPILER: compiler } : {}) }, stdio: ['ignore', 'pipe', 'pipe'], detached: process.platform !== 'win32', windowsHide: true });
    let log = '';
    child.stdout.on('data', (d) => { log += d; });
    child.stderr.on('data', (d) => { log += d; });
    // EXACT_DEV_BUILD_HOLD_MS (a test's): the build's end taken that much later, as a slow one ends.
    const hold = Number(process.env.EXACT_DEV_BUILD_HOLD_MS) || 0;
    // Its end is its whole group's (cargo and the compilers it ran, which
    // outlive a stopped leader for a moment, holding Cargo's lock): waited
    // for, 5 s at most before they are killed.
    const groupGone = (then, until = Date.now() + 5000) => {
      try { process.kill(-child.pid, 0); } catch (e) { if (e.code === 'ESRCH') { clearTimeout(child.escalate); return then(); } }
      if (Date.now() > until) { try { process.kill(-child.pid, 'SIGKILL'); } catch { /* gone */ } }
      setTimeout(() => groupGone(then, until), 20);
    };
    child.on('exit', (code) => groupGone(() => setTimeout(() => {
      building = null;
      const packages = devPackages(stage);
      // Or a source it read moved since it began (a watcher's event can come
      // after the build ends): its compiler sources (one gone is moved), and
      // the design, app.ts, app.json, the backend's origin and the settings
      // files .env.local and .env (one come or gone is moved), by their times. Asked again just before it is
      // published or kept, after the work before that.
      const since = (path) => changedSince(path, began);
      lastSources = packages.sources;
      const newer = () => packages.sources.some((path) => { try { return since(path); } catch { return known.has(path); } })
        || own.some((path) => { try { lstatSync(path); } catch { return there.has(path); } return !there.has(path) || since(path); });
      const setAside = () => { rmSync(stage, { recursive: true, force: true }); done({ superseded: true, packages }); };
      const moved = () => cancelled() || (superseded && (superseded() || newer()));
      // A failed one too: its errors may be of files since edited.
      if (moved()) return setAside();
      // The one line a build says when it rewrote the types app.ts imports, built or not (LLP 1116.001 D4.5).
      const types = /^app\.contract\.d\.ts: .*$/m.exec(log)?.[0];
      if (types) console.log(types);
      // What it said: its last 12 lines, or from the compiler's first error when those leave it out.
      const said = log.split('\n').filter((l) => l.trim() && !/^\s*(Compiling|Finished|Running|warning)/.test(l) && !compilerWarnings(l).length), first = said.findIndex(compilerError);
      if (code !== 0) { rmSync(stage, { recursive: true, force: true }); return done({ packages, error: said.slice(first >= 0 ? Math.min(first, Math.max(0, said.length - 12)) : -12).join('\n') || `build exited ${code}` }); }
      let cargo, roots;
      try { roots = webSourceRoots(app, true); cargo = cargoContractReads(roots, began); }
      catch (error) { rmSync(stage, { recursive: true, force: true }); return done({ packages, error: error.message }); }
      packages.roots = roots;
      const files = roots.filter(root => root.file).map(root => root.file);
      packages.sources = [...new Set([...packages.sources, ...files])];
      lastSources = packages.sources;
      if (changedContractReads(cargo).length) return setAside();
      const logic = readFileSync(resolve(stage, '.exact-dev-logic.json'), 'utf8').trim();
      const design = devDesign(stage), designSource = mapDesignSource(app, stage);
      if (keep(design, logic)) {
        return setImmediate(() => {
          if (moved() || changedContractReads(cargo).length) return setAside();
          rmSync(stage, { recursive: true, force: true }); done({ error: null, logic, packages, design, designSource, kept: true, warnings: compilerWarnings(log) });
        });
      }
      let filesBuilt;
      try {
        // `sources` as host/web/build.mjs records it: null when a file came or went while it built.
        const after = appSources(app.dir, resolve(dist)).digest;
        filesBuilt = buildFileCards(stage);
        writeFileSync(resolve(stage, '.exact-build.json'), JSON.stringify({ exactBuild: 1, target: 'js', app: { id: app.id, name: app.displayName },
          manifestSha256: appManifestDigest(app), files: filesBuilt, sources: after === sources ? after : null,
          reads: { contract: contractReadReceipt(resolve(stage, '.gen')), cargo }, ...builtSettings(stage) }) + '\n');
      } catch (error) { rmSync(stage, { recursive: true, force: true }); return done({ packages, error: error.message }); }
      // Once more after the watchers' events queued meanwhile are taken.
      setImmediate(() => {
        if (moved() || changedContractReads(cargo).length) return setAside();
        replaceBuild(stage, dist);
        done({ error: null, logic, packages, design, designSource, files: filesBuilt, warnings: compilerWarnings(log) });
      });
    }, hold)));
  });
}

const mtimeMs = (path) => { try { return statSync(path).mtimeMs; } catch { return null; } };

/** Copy the compiler at `path`, and its dep-info, to `copy`, dated `built`
 * (ms), the date it must have before and after, as its dep-info must keep
 * its own (Cargo rewrites it in place): each file written whole, dated,
 * then renamed. Where that fails, the copy stays as it was. */
function copyCompiler(path, copy, built) {
  const temp = `${copy}.${process.pid}.tmp`, tempDep = `${temp}.d`;
  try {
    const dep = mtimeMs(depInfoOf(path));
    if (mtimeMs(path) !== built || dep === null) throw new Error('built again');
    copyFileSync(path, temp);
    utimesSync(temp, new Date(built), new Date(built));
    copyFileSync(depInfoOf(path), tempDep);
    if (mtimeMs(path) !== built || mtimeMs(depInfoOf(path)) !== dep || !readFileSync(tempDep, 'utf8').endsWith('\n')) throw new Error('built again');
    renameSync(tempDep, depInfoOf(copy));
    renameSync(temp, copy);
  } catch { rmSync(temp, { force: true }); rmSync(tempDep, { force: true }); }
}
/** Where `app`'s builds take the loop's compiler copy (`copyCompiler`). */
const compilerCopy = (app) => resolve(app.target, `web-js-dev-compiler-${app.name.replace(/[^\w.-]/g, '_')}${EXE}`);

/** Build `app` on the JS target and serve it with reload, until the process ends. */
export async function devJs({ app, dist, port, host, origins, gate, lan, allowHosts = [], remoteAsked = { remote: null, tunnel: null, plugin: false, hosts: [] }, residentPort = 0, pairTtlMs, devFlags = {} }) {
  let stopping = false, shutdown = null, controls = null;
  // A design (`exact-web-js design`), read from the compiler with no build: a value-only edit's and a scrub's.
  // Optimised (host-dev), built as the loop starts and again after any edit that is not a design's, so it is the
  // compiler the builds use; until it is, the debug compiler answers. A verified tool set can supply the reader
  // while the optimized build is stale (LLP 1174 D5).
  const ownTool = resolve(process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : resolve(root, 'target'), `host-dev/exact-web-js${EXE}`);
  const tool = { path: ownTool, ready: false, built: null, child: null, cleaner: null };
  const readerCompiler = () => webCompilerFrom(process.env, { rehash: true });
  let checkedUntil = 0, current = false;
  const toolCurrent = () => {
    if (tool.path === ownTool) return fresh(ownTool, depInfoOf(ownTool));
    // A scrub can ask on every frame.
    if (performance.now() >= checkedUntil) {
      current = readerCompiler()?.path === tool.path;
      checkedUntil = performance.now() + 1000;
    }
    return current;
  };
  const patcher = { child: null, path: null, identity: null, asks: null, n: 0 };
  const toolExits = new Set(), readers = new Set();
  const stopGroup = child => {
    const exit = stopBuildTree(child);
    toolExits.add(exit);
    void exit.finally(() => toolExits.delete(exit));
    return exit;
  };
  const stopCompilers = () => {
    for (const child of [building, tool.child, tool.cleaner, patcher.child, ...readers]) stopGroup(child);
    return Promise.all(toolExits);
  };
  const startup = startupBuilds();
  startup.handoff(() => shutdown ??= (async () => { stopping = true; await stopCompilers(); process.exit(); })());
  const budget = /\|\s*Dev restart[^|]*\|\s*([^|\n]+)/.exec(readFileSync(resolve(root, 'rules/RULES.md'), 'utf8'))?.[1].trim() ?? '?';
  const t0 = Date.now();
  // A first build that fails (a refusal or a compile error) serves its
  // errors in the page and builds again at the next edit. One an app source
  // moved during (the watchers come after it) is built again before the
  // loop serves anything.
  // At most three times: a build that writes one of its own inputs (a
  // build script's generated file) is served after that, and built again
  // once the watchers are on.
  let built, startMoved = false;
  for (let moved = false, tries = 1; ; moved = false, tries++) {
    const begun = Date.now();
    const earlyWatch = (base, input) => watch(base, { recursive: true }, (_, name) => {
      if (!moved && name && input(name) && movedSince(resolve(base, name), begun)) moved = true;
    });
    const early = [
      earlyWatch(app.dir, name => (!skipped.test(name) && name !== 'app.contract.d.ts') || backendFile(name) || settingsFile(name)),
      earlyWatch(resolve(root, 'host/web-js'), name => !skipped.test(name)),
    ];
    try { built = await build(app, dist, () => false, null, tries < 3 ? () => moved : null, () => stopping); } finally { for (const w of early) w.close(); }
    if (stopping) await shutdown;
    startMoved = moved;
    if (!built.superseded) break;
    console.log('a source moved while the first build ran: building again');
  }
  let error = built.error, logicRevision = built.logic ?? '';
  // The page's own plan's source map (LLP 1122 T2b, the JS target), kept
  // after each build by that plan's digest (the SHA-256 of dist's app.plan,
  // which the page says as `planDigest` and the map must name), the 8 last:
  // a selection on the page is joined to it, and an outline drawn from it.
  const pageMaps = new Map();
  const keepPageMap = () => {
    try {
      const digest = createHash('sha256').update(readFileSync(resolve(dist, 'app.plan'))).digest('hex'), bytes = readFileSync(resolve(dist, 'app.plan.map.json'));
      if (JSON.parse(bytes).digest !== digest) return;
      pageMaps.delete(digest); pageMaps.set(digest, bytes);
      for (const old of [...pageMaps.keys()].slice(0, Math.max(0, pageMaps.size - 8))) pageMaps.delete(old);
    } catch { /* no map: a selection on that plan is read-only */ }
  };
  // (What dist serves, built now or kept from before a failed build.)
  keepPageMap();
  // The design the builds run now, with the SHA-256 of the design file's
  // bytes it was compiled from (LLP 1122 D5: an inspected token's edit is
  // offered only while they are the file's): a value-only edit's, or a
  // build's (a native on the resident producer may keep its plan and take
  // it as a batch); null at start, for the plan's own design (the join
  // reads the map's).
  let served = null;
  // The compiler's warnings (LLP 1116.004 D7) when they change, not again at each save that leaves them.
  let warned = '';
  const warn = (warnings) => {
    if (!warnings || warnings.join('\n') === warned) return;
    if (warnings.length) console.log(oneScheme(warnings).join('\n'));
    else console.log('the compiler warns of nothing now');
    warned = warnings.join('\n');
  };
  if (error) console.log(`JS target: ${app.name} does not build; its errors show in the page\n${error}`);
  else console.log(`JS target: ${app.name} built in ${Date.now() - t0} ms`);
  warn(built.warnings);
  // Ready lines wait for the server to answer (and its doors), as a test or an agent connects on them.
  let listening = false; const held = [], sayReady = (line) => { if (listening) console.log(line); else held.push(line); };
  // The design server's wire, once made below (a rebuild may come first).
  let mounting = false, forma = null, doors = null, mounted = null, wanted = null, changing = Promise.resolve();
  const clients = new Set();
  // A batch to a page behind waits, then the latest design's notice goes instead (forma-builds.mjs).
  const push = (m) => { for (const res of clients) if (m.kind === 'forma-batch') streamFrame(res, JSON.stringify(m), () => snapshot && notice(snapshot)); else res.write(`data: ${JSON.stringify(m)}\n\n`); };
  // The live table (LLP 1121 stage 4): the design the page in dist was built
  // with, and the one the pages run after value-only edits since.
  let design = built.design ?? null, snapshot = null;
  // The SHA-256 of the design file's bytes `design` was compiled from, which
  // a scrub's frame must have been folded over to be patched on it.
  let designFrom = built.designSource ?? null;
  // A snapshot's notice keeps a scrub frame's mark (*1.11*).
  const notice = (s) => ({ kind: 'forma-batch', structure: s.structure, base: s.design, design: s.design, tokens: [], ...(s.scrub ? { scrub: s.scrub } : {}) });
  // A batch larger than this, in UTF-8 bytes, goes as the snapshot's notice
  // instead, as the resident loop sends it (host/web/dev.mjs DESIGN_FRAME):
  // a native host's event frames are bounded (PlanURL.swift's 64 KiB).
  const framed = (batch) => (Buffer.byteLength(JSON.stringify(batch)) > 32 * 1024 ? notice(snapshot) : batch);
  // A scrub (LLP 1121 stage 4, commit 6): the design the pages run while it
  // previews, and the snapshot it put aside; the next build, or its end,
  // sends them on from it.
  // `released`: that scrub is being written; the build of what it writes
  // goes from it, and ends it.
  let scrubbed = null, aside = null, released = false;
  // The released scrub's build carries the mark its release took (above its
  // frames, *1.11*), so a late fetch of one of them never shows over it; the
  // scrub ends with it.
  const releasedMark = () => { const mark = released?.id ? released : undefined; scrubbed = null; aside = null; released = false; return mark; };
  // What a failed build said: each error with the lines that explain it (a
  // linker's `ld:` and `Undefined symbols` lines, its notes, the command line
  // cut short), then its last lines.
  const readerFailure = (text) => {
    const lines = text.trim().split('\n'), out = [];
    const cut = (l) => (l.length > 300 ? `${l.slice(0, 300)} …` : l);
    lines.forEach((l, i) => {
      if (!/^error|^\s*(= note|note:)|ld: |Undefined symbols|undefined reference|duplicate symbol|referenced from|clang: error|linker command failed/.test(l)) return;
      out.push(cut(l));
      // The symbols and where they were wanted.
      if (/Undefined symbols/.test(l)) out.push(...lines.slice(i + 1, i + 9).map(cut));
    });
    out.push(...lines.slice(-4).map(cut));
    return [...new Set(out)].slice(0, 60).join('\n');
  };
  // A link that wants `.llvm.<hash>` symbols of a crate's own objects is
  // that crate's incremental state gone stale (the checkout's sources moved
  // under it, as a branch switch does, host-dev being incremental): each
  // workspace crate whose object or archive wanted such a symbol (macOS
  // ld's `referenced from`, LLD's `referenced by`, GNU ld's `in function`,
  // read per symbol) is cleaned from host-dev and the reader built again,
  // once. Cargo's lock on target/ keeps the clean from
  // running under another build there.
  const workspace = () => {
    const meta = spawnSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: root, encoding: 'utf8', maxBuffer: 64 << 20 });
    try { return new Map(JSON.parse(meta.stdout).packages.map((p) => [p.name.replaceAll('-', '_'), p.name])); } catch { return new Map(); }
  };
  const staleCrates = (text, packages) => {
    const crates = new Set(), lines = text.split('\n');
    const collect = (l) => { for (const m of l.matchAll(/\b(?:lib)?([a-z_][a-z0-9_]*)-[0-9a-f]{16}\b/g)) crates.add(m[1]); };
    const header = /"([^"]+)", referenced from:|undefined (?:hidden )?symbol: (\S+)/;
    lines.forEach((l, i) => {
      // macOS ld's and LLD's: a missing symbol, then the lines that want it.
      const block = header.exec(l);
      if (block) {
        if (!/\.llvm\.\d+/.test(block[1] ?? block[2])) return;
        for (let j = i + 1; j < lines.length && lines[j].trim() && !header.test(lines[j]); j++) collect(lines[j]);
        return;
      }
      // GNU ld's: the object on the line, or the `in function` line above.
      const gnu = /undefined reference to [`'"]([^`'"]+)/.exec(l);
      if (gnu && /\.llvm\.\d+/.test(gnu[1])) {
        collect(l);
        if (i > 0 && /in function/.test(lines[i - 1])) collect(lines[i - 1]);
      }
    });
    return [...crates].map((c) => packages.get(c)).filter(Boolean);
  };
  let cleaned = false, readerHolds = 0;
  const buildTool = () => {
    if (stopping) return;
    tool.ready = false;
    const waited = tool.child || tool.cleaner;
    stopGroup(tool.child);
    const missing = rustMissing(), ownFresh = fresh(ownTool, depInfoOf(ownTool));
    if (missing || !ownFresh) {
      const selected = readerCompiler();
      if (selected?.set?.manifest.verifiedBuild === true || missing) {
        Object.assign(tool, { path: selected?.path ?? ownTool, ready: !!selected || ownFresh, built: null, child: null });
        current = tool.ready;
        checkedUntil = performance.now() + 1000;
        if (tool.ready) console.log(`design reader ready${selected?.set ? " (a tool set's)" : ''}`);
        else new RustMissing('exact-web-js').say(false, '', line => console.log(`the design reader did not build (design edits take the full build):\n${line}`));
        if (waited) resumeAfterReader();
        return;
      }
    }
    tool.path = ownTool;
    const started = new Date();
    // In the scripts' Cargo environment (`cargoEnvironment`): Cargo builds ibex2 and all above it again whenever a
    // build into host-dev names another macOS deployment target than the last, and a design edit waits that out.
    const child = tool.child = spawn('cargo', ['build', '-q', '--profile', 'host-dev', '-p', 'exact-web-js'], { cwd: root, env: cargoEnvironment(), stdio: ['ignore', 'ignore', 'pipe'], detached: process.platform !== 'win32', windowsHide: true });
    let err = '';
    child.stderr.on('data', (d) => { err = (err + d).slice(-64000); });
    child.on('error', (e) => { if (tool.child === child) { tool.child = null; console.log(`the design reader did not build (design edits take the full build): ${e.message}`); resumeAfterReader(); } });
    // EXACT_DEV_READER_HOLD_MS (a test's): the loop's first reader build taken that much later, as a slow one ends
    // (only the first: one built again because a cold build left its inputs newer is not held twice).
    const hold = readerHolds++ === 0 ? Number(process.env.EXACT_DEV_READER_HOLD_MS) || 0 : 0;
    child.on('exit', (code, signal) => setTimeout(() => {
      if (stopping || tool.child !== child) return;
      tool.child = null;
      tool.ready = code === 0 && existsSync(tool.path);
      // Dated to the build's start, as Cargo dates its fingerprints: a
      // source saved while it compiled makes it stale (`fresh`).
      if (tool.ready) { try { utimesSync(tool.path, started, started); } catch { tool.ready = false; } }
      // For the builds' copy: the date this build gave it, while it still has
      // it (not on a filesystem that keeps a coarser one: the debug compiler).
      tool.built = tool.ready && mtimeMs(tool.path) === started.getTime() ? started.getTime() : null;
      const stale = !tool.ready && !signal && !cleaned && !stopping ? staleCrates(err, workspace()) : [];
      if (stale.length) {
        cleaned = true;
        console.log(`the design reader did not link (stale incremental state in ${stale.join(', ')}): cleaning ${stale.length === 1 ? 'it' : 'them'} from host-dev and building it again`);
        // A group of its own, which the loop's stop ends too.
        const clean = tool.cleaner = spawn('cargo', ['clean', '-q', '--profile', 'host-dev', ...stale.flatMap((c) => ['-p', c])], { cwd: root, stdio: 'ignore', detached: process.platform !== 'win32', windowsHide: true });
        clean.on('exit', (code) => {
          if (tool.cleaner !== clean) return;
          tool.cleaner = null;
          if (stopping) return;
          if (code === 0) buildTool();
          else { console.log(`the design reader did not build (design edits take the full build): cleaning ${stale.join(', ')} failed`); resumeAfterReader(); }
        });
        return;
      }
      if (!tool.ready && !signal) console.log(`the design reader did not build (design edits take the full build):\n${readerFailure(err)}`);
      if (tool.ready) console.log('design reader ready'); // (until then a live proposal is taken as a rebuild, dev-inline.mjs)
      resumeAfterReader();
    }, hold));
  };
  // Ready, and built from the compiler's sources as they are (a compiler
  // edit the loop does not watch, under contract/ or kernel/, rebuilds it).
  const toolFresh = () => {
    if (!tool.ready) return false;
    if (toolCurrent()) return true;
    buildTool();
    return false;
  };
  // The same, starting nothing: for what a request below write scope reaches
  // (`propose`'s class, stage 10 A1), which may not start a build.
  const toolReady = () => tool.ready && toolCurrent();
  buildTool();
  const runReader = async (args, { text, readOnly = false } = {}) => {
    const inspect = text === undefined;
    const read = () => new Promise((done, failed) => {
      if (stopping) return done({ error: 'the dev loop is stopping' });
      let compiler;
      try {
        if (readOnly && !toolReady()) return done({ error: 'the design reader is not built' });
        compiler = readOnly || toolFresh() ? launch(tool.path) : webCompiler({ rehash: true });
      } catch (error) { return done({ error: error.message }); }
      // The Cargo fallback can start compilers of its own.
      const child = spawn(compiler.cmd, [...compiler.pre, ...args], { cwd: root, env: compiler.env,
        stdio: inspect ? ['ignore', 'ignore', 'pipe'] : ['pipe', 'pipe', 'pipe'], detached: process.platform !== 'win32', windowsHide: true });
      readers.add(child);
      const untrack = () => readers.delete(child);
      let out = '', err = '';
      child.once('error', error => { untrack(); failed(error); });
      child.once('close', code => {
        untrack();
        if (inspect && child.pid) compiler.done();
        done({ code, out, err });
      });
      child.stdout?.on('data', d => { out += d; });
      child.stderr?.on('data', d => { err += d; });
      child.stdin?.on('error', () => {});
      child.stdin?.end(text);
    });
    try { return await read(); } catch {
      // A selected set can be evicted before the next freshness check.
      checkedUntil = 0;
      try { return await read(); } catch (error) { return { error: error.message }; }
    }
  };
  // The page's inspect table (LLP 1122 T2b, inspect.rs), made for dist's
  // plan when the page first asks (seconds for a large app, so no build
  // makes it), kept by the plan's digest, the 4 last; it names that plan,
  // and one made while dist moved on is not served.
  const tables = new Map();
  const inspectTable = (digest, plan = resolve(dist, 'app.plan')) => {
    if (stopping) return Promise.resolve(null);
    if (!tables.has(digest)) {
      // Another loop on this target can make a table for the same plan.
      const out = resolve(app.target, `inspect-${digest}-${process.pid}.json`);
      const pending = runReader(['inspect-table', plan, out]).then(({ code, err, error }) => {
        let bytes = null;
        try { bytes = code === 0 ? readFileSync(out) : null; if (bytes && JSON.parse(bytes).plan !== digest) bytes = null; } catch { bytes = null; }
        rmSync(out, { force: true });
        if (!bytes) {
          if (tables.get(digest) === pending) tables.delete(digest);
          const message = error ?? err.trim().split('\n').slice(-3).join('\n');
          if (message) console.log(`inspect table: ${message}`);
        }
        return bytes;
      });
      tables.set(digest, pending);
      for (const old of [...tables.keys()].slice(0, Math.max(0, tables.size - 4))) tables.delete(old);
    }
    return tables.get(digest);
  };
  // `readOnly` (what a request below write scope reaches): the built reader
  // only, as it is, never a build or the `cargo run` fallback.
  const designOf = async (text, { readOnly = false } = {}) => {
    const { code, out, err, error } = await runReader(['design', resolve(app.dir, 'app.contract'), '-'], { text, readOnly });
    if (error) return { error };
    try { return code === 0 ? JSON.parse(out) : { error: err.trim().split('\n').slice(-6).join('\n') || `the compiler exited ${code}` }; } catch (e) { return { error: e.message }; }
  };
  // The design's shape and the plan's structure (a profile colour's value
  // is in it) as a kept build requires, and each token's accent.
  // A token the page writes inline (`inline`: no property sets it in place,
  // LLP 1121 stage 6) builds when its value moves.
  // A fast batch is checked by the full build after it (its verifying build): the
  // design's module inputs and its compile; a value-only edit during that
  // build is sent at once and checked after it.
  let designing = false;
  // Input changes seen, counted: a build that began before the last one
  // read older files, and is set aside (`superseded`), never published.
  // An edit stops the build in flight, once in a burst and only while it
  // is young (under 2 s, and under half the last build's time): one past
  // that finishes, set aside, so sustained edits never starve a build.
  // Builds set aside in a row past three are said: an input that moves in
  // every build (a build that writes one of its own) is never published.
  let inputs = 0, buildBegan = 0, lastBuildMs = 0, stopped = false, asideRun = 0;
  // The paths that moved since the full build in flight began: what its set-aside line names (stage 15 D1.5).
  const movedSinceBuild = new Set();
  // A value-only edit waiting for the design reader to build again (it does after every other edit): it reads the
  // edit then, in seconds, where the full build it would otherwise take is minutes on a large app, said nowhere until
  // it ended (the third hands-on pass: 343 s, the canvas on the old value). A reader that fails gives it the full build.
  let readerWait = false;
  const resumeAfterReader = () => { if (!readerWait || stopping) return; readerWait = false; rebuild(); };
  const stopYoungBuild = () => {
    const age = Date.now() - buildBegan;
    if (!building || building.exitCode !== null || building.signalCode !== null || stopped || age >= 2000 || (lastBuildMs && age >= lastBuildMs / 2)) return;
    stopped = true;
    console.log(`edit → the build in flight stopped after ${age} ms (aborted): an input moved`);
    stopBuild();
  };
  // The files edited since the last build, by path: only design files may
  // be a value-only edit.
  const edited = new Set(), appeared = new Set();
  // `seq` counts the builds published: none while the first has failed.
  let seq = error ? 0 : 1, saved = 0, written = 0, again = false, timer = null, since = t0;
  // `.exact/backend-origin`'s bytes when the last build began (null: none).
  const backendOf = () => { try { return readFileSync(resolve(app.dir, '.exact/backend-origin'), 'utf8'); } catch { return null; } };
  let backendSeen = backendOf();
  const pageEpoch = randomBytes(12).toString('hex');
  let publishedGeneration = !error && generationOf(dist);
  const pending = new Map(); // the last reloads published, by seq: when the edit was written (a ctime since the last build began, else when seen), seen and published
  // The variant gallery (dev-gallery.mjs), started by its first page: told of each publication after it is out.
  const previewOptions = { app, root, appDist: dist, channel: () => forma?.channel, design: () => design?.digest ?? null, idleMs: Number(process.env.EXACT_DEV_GALLERY_IDLE_MS) || undefined,
    // (The reader's binary while it is fresh, asked without building it or the reader again; else no table yet.)
    tableTool: () => (tool.ready && tool.path && toolCurrent() ? launch(tool.path) : null),
    compiler: () => { const copy = compilerCopy(app); return freshCompiler(copy) ? copy : null; },
  };
  const gallery = galleryLoop({ ...previewOptions,
    client: (n, epoch, numbered) => client(n, null, { epoch, numbered, base: '/__dev/gallery', stream: '/__dev/gallery/stream', page: 'gallery' }) });
  const frames = frameLoops({ ...previewOptions, files: built.files, readDesigns: async request => {
    const answer = await patcherAsk(request);
    if (!answer.fallback || stopping) return answer;
    const read = await runReader(['frame-designs', resolve(app.dir, 'app.contract')], { text: JSON.stringify(request) });
    try { return JSON.parse(read.out); } catch { return { fallback: true }; }
  },
    client: (n, base, epoch, numbered) => client(n, null, { base, epoch, numbered, stream: base + '/stream', key: base }) });
  const rebuild = async ({ force = false } = {}) => {
    // A burst a build already took (its timer still armed) is no edit.
    if (stopping || (!force && !edited.size)) return;
    const t = Date.now(), at = edited.size ? saved : t, wrote = edited.size ? written : t;
    // A path that existed during the save and is gone by now (an editor's
    // or sed's temporary file) edited nothing; one already gone when its
    // event came (a deleted asset) is an edit.
    const designs = [...edited].filter((path) => path.endsWith('.forma'));
    const designOnly = designs.length > 0 && [...edited].every((path) => path.endsWith('.forma') || (!existsSync(path) && appeared.has(path)));
    // A value-only design edit (LLP 1121 stage 4): its design from the
    // compiler, no build, sent as a batch; the page in dist stays, as a kept
    // build's does; the full build after it checks what the read cannot (the
    // modules' inputs, the whole compile). One that moves the design's shape
    // (or fails) builds. Only the app's own design: another .forma may be
    // any build's input.
    const file = designPath(app.dir);
    if (mounting) void mountForma(file).catch(failedMount);
    const fast = designOnly && design && designs.every((path) => path === file);
    // A value-only edit reads its design and sends its batch whatever builds
    // meanwhile (that build is set aside); any other waits for it.
    if (designing || (building && !fast)) { again = true; return; }
    if (fast && !toolFresh() && (tool.child || tool.cleaner)) {
      if (!readerWait) console.log('edit → waiting for the design reader, building again, to read it');
      readerWait = true;
      return;
    }
    // Kept until a build lands: a failed one's edits are the next build's too.
    const pendingEdits = [...edited], pendingAppeared = [...appeared];
    if (designOnly && file && designs.every(path => path === file)) {
      try { void frames.designEdit(readFileSync(file, 'utf8')); } catch { frames.changed(); }
    } else frames.changed(pendingEdits);
    edited.clear(); appeared.clear();
    // Whatever waited for the reader is this pass's now (a build that fails keeps it for the next edit, as any).
    readerWait = false;
    let checking = false; // the build below checks a batch the read sent
    if (fast && toolFresh()) {
      designing = true;
      let next;
      let text = null;
      const readAt = inputs;
      try { next = existsSync(file) ? await designOf(text = readFileSync(file, 'utf8')) : { error: 'no design' }; } catch (e) { next = { error: e.message }; } finally { designing = false; }
      // The loop stopped while it read: no build follows.
      if (stopping) return;
      // An edit came while it read (its event, or the file's bytes, which an
      // event can trail): this read is behind it, and the next one, with
      // that edit's, runs now (not after a build in flight).
      let still = false;
      try { still = text === null ? !existsSync(file) : readFileSync(file, 'utf8') === text; } catch { /* gone */ }
      if (inputs !== readAt || !still) {
        edited.add(file);
        for (const p of pendingEdits) edited.add(p);
        for (const p of pendingAppeared) appeared.add(p);
        again = false;
        return rebuild();
      }
      if (!next.error && sameShape(design, next)) {
        checking = true;
        const from = scrubbed ?? design;
        design = next;
        served = { digest: design.digest ?? null, source: designFrom = createHash('sha256').update(text).digest('hex') };
        const keep = scrubbed && released ? releasedMark() : undefined;
        const committed = { kind: 'forma-snapshot', structure: design.shape, base: null, design: design.digest, tokens: design.tokens, scrub: keep };
        if (scrubbed) aside = committed; else { snapshot = committed; const kept = design.digest; setImmediate(() => gallery.designKept(kept)); } // (the gallery: a kept design, never a scrub's, once the batch below is out)
        const tokens = design.tokens.filter((tk, i) => !same(tk, from.tokens[i]));
        if (tokens.length && !scrubbed) {
          console.log(`edit → batch ready ${Date.now() - at} ms (design read in ${Date.now() - t} ms, no build) · ${tokens.length} token${tokens.length === 1 ? '' : 's'} to ${clients.size} page${clients.size === 1 ? '' : 's'}, no reload`);
          const batch = framed({ kind: 'forma-batch', structure: design.shape, base: from.digest, design: design.digest, tokens, scrub: keep });
          push(batch);
          forma?.channel.broadcast(batch);
        }
        // A check already under way is set aside, and done again after it.
        if (building) { for (const p of pendingEdits) edited.add(p); for (const p of pendingAppeared) appeared.add(p); again = true; return; }
      }
    }
    if (building) { for (const p of pendingEdits) edited.add(p); for (const p of pendingAppeared) appeared.add(p); again = true; return; }
    // An edit (or a set-aside build's edits) came while its design read:
    // the next pass takes them all, and starts the one build.
    if (again || edited.size) {
      for (const p of pendingEdits) edited.add(p);
      for (const p of pendingAppeared) appeared.add(p);
      again = false;
      return rebuild();
    }
    // The design reader's compiler is this build's too: a copy (Cargo
    // replaces even a fresh binary), taken while it is done and fresh, then
    // kept while it is fresh, so a build while the reader builds again (as
    // it does below, after every edit) takes it as well.
    // The app's own (apps in the tree share a target/).
    const copy = compilerCopy(app);
    // Only the binary this loop's own build left (another loop on this
    // target/ may have linked one since, not yet dated to its start).
    if (tool.ready && tool.built !== null && freshCompiler(tool.path)) copyCompiler(tool.path, copy, tool.built);
    const explicit = process.env.EXACT_WEB_COMPILER;
    const compiler = explicit && freshCompiler(explicit) ? explicit : freshCompiler(copy) ? copy : null;
    // Anything else may move the compiler: the design tool is built again.
    if (!designOnly) buildTool();
    // What a full build reads from disk is what changed since it began.
    since = t;
    backendSeen = backendOf();
    const hadError = error, began = inputs;
    movedSinceBuild.clear();
    const keep = (next, logic) => designOnly && design && next && logic === logicRevision
      && next.structure === design.structure && next.tokens.length === design.tokens.length
      && next.tokens.every((t, i) => t.name === design.tokens[i].name && String(t.accent) === String(design.tokens[i].accent) && (!t.inline || same(t, design.tokens[i])));
    buildBegan = Date.now();
    console.log(`edit → building${checking ? ' (checking the batch)' : ''}`);
    built = await build(app, dist, keep, compiler, () => inputs !== began, () => stopping);
    if (stopping) return;
    if (built.superseded && ++asideRun === 3) console.log('edit → three builds in a row set aside: an input moves during every build (does one write its own input?)');
    if (!built.superseded) { stopped = false; lastBuildMs = Date.now() - buildBegan; asideRun = 0; }
    // An input moved while it built (a value-only edit's batch included):
    // what it read is behind the files, and nothing of it is published (not
    // dist, which a fresh page loads, nor the design or a reload). The
    // edits it took are the next build's, with those since.
    if (built.superseded) {
      console.log(`edit → a build superseded after ${Date.now() - t} ms, set aside: ${movedWords([...movedSinceBuild], app.dir)} moved while it built`);
      watchPackages(built.packages);
      for (const p of pendingEdits) edited.add(p);
      for (const p of pendingAppeared) appeared.add(p);
      if (!timer) { again = false; rebuild(); }
      return;
    }
    error = built.error;
    // The design the pages run now (a scrub's preview, or its end, may have
    // come while it built).
    const from = scrubbed ?? design;
    watchPackages(built.packages);
    // A repair clears the page's error.
    if (!error && hadError) push({ error: null });
    if (error) {
      for (const p of pendingEdits) edited.add(p);
      for (const p of pendingAppeared) appeared.add(p);
      console.log(`build failed in ${Date.now() - t} ms; the page keeps the last good build\n${error}`); push({ error });
    }
    else if (built.kept) {
      const tokens = built.design.tokens.filter((t, i) => !same(t, from.tokens[i]));
      design = built.design;
      served = { digest: design.digest ?? null, source: designFrom = built.designSource };
      // While a scrub previews the pages stay on it: this changes only what
      // its end restores. A released scrub's build goes from it, and ends it.
      const keep = scrubbed && released ? releasedMark() : undefined;
      const committed = { kind: 'forma-snapshot', structure: design.shape, base: null, design: design.digest, tokens: design.tokens, scrub: keep };
      if (scrubbed) aside = committed; else { snapshot = committed; const kept = design.digest; setImmediate(() => gallery.designKept(kept)); }
      // A batch sent before this build: it checked out, and stands.
      if (fast && !tokens.length) console.log(`edit → checked in ${Date.now() - t} ms · the batch stands`);
      if (tokens.length && !scrubbed) {
        console.log(`edit → batch ready ${Date.now() - at} ms (built in ${Date.now() - t} ms) · ${tokens.length} token${tokens.length === 1 ? '' : 's'} to ${clients.size} page${clients.size === 1 ? '' : 's'}, no reload`);
        const batch = framed({ kind: 'forma-batch', structure: design.shape, base: from.digest, design: design.digest, tokens, scrub: keep });
        push(batch);
        // The one source of batches: the resident loop's devices and Linux
        // take them through the channel's polled streams.
        forma?.channel.broadcast(batch);
      }
    }
    else {
      // A reload ends a scrub's preview: the pages boot the committed design.
      // The scrub ends too: a frame folded on its sources would leave this edit out.
      forma?.compete();
      scrubbed = null; aside = null; released = false;
      const next = built.design ?? null;
      keepPageMap();
      // The page reloads; a native build on the resident producer, whose
      // plan this edit may leave as it was (an accent's companion rules are
      // the JS target's own), takes the values as a batch when the design's
      // shape held, and the snapshot stays its to fetch.
      const shaped = from && next && from.shape === next.shape && from.tokens.length === next.tokens.length && next.tokens.every((tk, i) => tk.name === from.tokens[i].name);
      design = next;
      designFrom = built.designSource ?? null;
      snapshot = shaped ? { kind: 'forma-snapshot', structure: next.shape, base: null, design: next.digest, tokens: next.tokens } : null;
      // A native build on the resident producer keeps its plan and takes
      // this design as a batch only when its shape held: then it is served,
      // from the bytes compiled; else no build runs it but on its own plan.
      served = shaped ? { digest: next.digest ?? null, source: built.designSource } : null;
      const changedTokens = shaped ? next.tokens.filter((tk, i) => !same(tk, from.tokens[i])) : [];
      if (changedTokens.length) forma?.channel.broadcast(framed({ kind: 'forma-batch', structure: next.shape, base: from.digest, design: next.digest, tokens: changedTokens }));
      logicRevision = built.logic;
      publishedGeneration = generationOf(dist);
      sayReady(`edit → plan ready ${Date.now() - at} ms (rebuilt in ${Date.now() - t} ms) · ${clients.size} page${clients.size === 1 ? '' : 's'} reloading`);
      warn(built.warnings); pending.set(++seq, { written: wrote, seen: at, published: Date.now() }); while (pending.size > 8) pending.delete(pending.keys().next().value);
      push({ reload: seq, revision: logicRevision }); gallery.appChanged(); // after the app's reload is published
    }
    if (again) { again = false; rebuild(); }
  };
  // An editor's temporary name for a design or preview source beside it: the file's
  // name with `.tmp` (and a hex or numeric suffix, a pid or a hash), `.swp`,
  // `.swx`, `~`, JetBrains' or Emacs's marks; anchored, so no other file
  // named after it (`app.forma.tmp.png`) is one.
  const TEMPORARY = /^(?:\.?(.+\.(?:forma|contract|fixture\.mts))(?:\.tmp(?:[.-][0-9a-f]+)?|\.sw[px]|~|___jb_(?:tmp|old)___)|#(.+\.(?:forma|contract|fixture\.mts))#|\.#(.+\.(?:forma|contract|fixture\.mts)))$/;
  const temporaryOfSource = (path) => {
    const m = TEMPORARY.exec(basename(path));
    const source = m && (m[1] ?? m[2] ?? m[3]);
    if (!source) return false;
    if (source.endsWith('.fixture.mts')) return within(resolve(app.dir, 'frames'), path);
    return (source.endsWith('.forma') || within(resolve(app.dir, 'frames'), path)) && existsSync(resolve(dirname(path), source));
  };
  const outputIsInput = (name) => {
    const path = resolve(app.dir, name);
    if (INPUT_TREE.test(name) || JSON.stringify(app.manifest ?? {}).includes(name)
      || shaderWatchRoots(app).some(root => within(root, path))) return true;
    for (let at = dirname(path); at !== app.dir && within(app.dir, at); at = dirname(at)) {
      if (existsSync(resolve(at, 'Cargo.toml'))) return true;
    }
    return false;
  };
  // A build reading a tree (the assets it copies) is reported too on macOS:
  // a path not modified since the last build started is no edit.
  const changed = (base, skip = skipped, fresh = true, only = null, scanRoot = base) => (_, name) => {
    if (stopping) return;
    let path = resolve(base, name ?? '');
    const appDir = base === app.dir;
    const isFrameOnly = (n, p) => appDir && (n === 'frames' || (n?.startsWith('frames/') && (n.endsWith('.contract') || n.endsWith('.fixture.mts')))) && !compilerInput(p);
    // Skip build outputs, editor temporaries, and generated app.contract.d.ts; keep compiler inputs, settings, and backend-origin.
    const ignored = (n, p) => ((skip.test(n) || skipCargoTarget(p)) && !compilerInput(p) && !(appDir && (backendFile(n) || settingsFile(n))))
      || (appDir && (n === 'app.contract.d.ts' || (OUTPUT.test(n) && !outputIsInput(n)))) || temporaryOfSource(p);
    if (name && ignored(name, path)) return;
    let backendMoved = false;
    if (appDir && name && backendFile(name)) { if (backendOf() === backendSeen) return; backendMoved = true; }
    // A nameless watch event (e.g. Windows ReadDirectoryChangesW overflow during target/ writes) is an edit only if an input moved.
    if (fresh && !name) {
      if (only) { if (!movedSince(only, since)) return; path = only; }
      else if (appDir && backendOf() !== backendSeen) { path = resolve(app.dir, '.exact/backend-origin'); backendMoved = true; }
      else {
        const hit = findMovedInput(scanRoot, since, { movedSince, sources: presentSources,
          skipSource: (src) => appDir && (src === resolve(app.dir, 'app.contract.d.ts') || backendFile(relative(base, src).replaceAll(sep, '/'))),
          skipDir: (rel, full) => skip.test(rel) || skipCargoTarget(full),
          isSkipped: (rel, full) => ignored(rel, full) || isFrameOnly(rel, full) });
        if (!hit) return;
        name = relative(scanRoot, hit).replaceAll(sep, '/');
        path = scanRoot === base ? hit : resolve(base, name);
      }
    }
    // A package's events are all edits: a link replaced by one to an older file is newer than nothing.
    if (fresh && name && !backendMoved && !movedSince(path, since)) return;
    if (isFrameOnly(name, path)) { if (name !== 'frames') frames.changed([path]); return; }
    if (!timer) written = saved = Date.now();
    edited.add(path);
    // A resident start that failed is tried again at the next request after
    // an edit: any, once it has exited; one to the app, which it builds
    // again, while it runs.
    if (!residentChild || base === app.dir) starting.failure = null;
    // A build in flight read older files: set aside, and stopped while young.
    inputs++; movedSinceBuild.add(path);
    stopYoungBuild();
    // Made since the last build began (a temporary), not an input it had:
    // only such a file gone again edited nothing.
    try { const info = statSync(path); if (info.ctimeMs >= since) written = Math.min(written, info.ctimeMs);
      if (info.birthtimeMs >= since) appeared.add(path); } catch { /* gone */ }
    clearTimeout(timer);
    // An editor's save is one burst of events, well inside 5 ms; an event
    // after the build starts builds again (`again`).
    timer = setTimeout(() => { timer = null; rebuild(); }, 5);
  };
  // The resident loop's start as a native client sees it (dtool2's pass 3
  // #8): the step it is on (its `phase: ` lines), whether it is up, and the
  // error a start that failed ended with, until an edit.
  const starting = { phase: null, ready: false, failure: null, waiting: new Set() };
  let resident = null, residentChild = null;
  // The app's sources, and the runtime and compiler it builds with.
  const watchers = [watch(app.dir, { recursive: true }, changed(app.dir)), watch(resolve(root, 'host/web-js'), { recursive: true }, changed(resolve(root, 'host/web-js')))];
  for (const file of new Set([...hostModuleSources(root, ['host/web/navigation.js']),
    ...['index.html', 'neutral.css', 'look.mjs', 'scheme.js'].map(name => `host/web/${name}`)])) {
    const path = resolve(root, file);
    watchers.push(watch(path, {}, changed(dirname(path), skipped, true, path)));
  }
  // Compiler source trees and recorded files, wherever installed or linked.
  const packages = new Set(), packageEntries = new Map();
  const compilerSources = new Set(), presentSources = new Set();
  let skipCargoTarget = () => false;
  // A source, or a directory holding one (its event names the directory).
  const compilerInput = path => compilerSources.has(path) || [...compilerSources].some(s => s.startsWith(path + sep));
  const watchPackages = ({ trees = [], shallow = [], sources = [], roots } = {}) => {
    // A successful build replaces the input set. A failed build can still
    // report new reads whose next edit will repair it.
    if (roots) { compilerSources.clear(); presentSources.clear(); }
    for (const source of sources) { const full = resolve(source); compilerSources.add(full); if (existsSync(full)) presentSources.add(full); }
    for (const own of ['.env', '.env.local', 'app.forma', 'app.json', 'app.ts']) { const full = resolve(app.dir, own); if (existsSync(full)) presentSources.add(full); }
    for (const dir of trees) {
      if (packages.has(dir) || !existsSync(dir)) continue;
      packages.add(dir);
      // TypeScript and Rust discover sources within these trees.
      watchers.push(watch(dir, { recursive: true }, changed(dir, /(^|\/)node_modules(\/|$)/, false)));
    }
    // Group the Contract compiler's reads and install links by their parent.
    // Watching the named entries also catches replacements and missing imports.
    const directories = new Map();
    for (const [dir, name] of shallow) {
      if (!directories.has(dir)) directories.set(dir, new Set());
      directories.get(dir).add(name);
    }
    for (const [dir, old] of packageEntries) {
      const names = directories.get(dir);
      if (!roots && !names) continue;
      if (!roots) for (const name of old.names) names.add(name);
      if (names?.size === old.names.size && [...names].every(name => old.names.has(name))) {
        directories.delete(dir);
        continue;
      }
      old.watch.close();
      packageEntries.delete(dir);
    }
    for (const [dir, names] of directories) {
      const notify = changed(dir, /^$/, false);
      const handle = watchDirectoryInputs(dir, name => notify(null, name), { readNames: () => names });
      packageEntries.set(dir, { names, watch: handle });
    }
    // Cargo reads can produce macOS notifications too. Its sources need a
    // changed entry or link target, rather than every notification. An
    // installed `file:` package is watched at its declared directory too,
    // where its files are edited: an install of links reports none of that.
    const watchCargo = (dir, at, file) => {
      const key = `cargo:${at}:${file ?? ''}`;
      if (packages.has(key) || !existsSync(at)) return;
      packages.add(key);
      const notify = changed(dir, skipped, true, file ? resolve(at, basename(file)) : null, at);
      watchers.push(watch(at, { recursive: !file }, (event, name) => {
        if (file && !name) name = basename(file);
        if (file && name !== basename(file)) return;
        const path = resolve(dir, name ?? '');
        if (/(?:^|[\\/])\.exact[\\/]shells(?:[\\/]|$)/.test(path)) return;
        if (name && !compilerInput(path) && !existsSync(path)) return;
        notify(event, name);
      }));
    };
    if (!roots) return;
    const { active, skipTarget } = partitionWebRoots(roots);
    skipCargoTarget = skipTarget;
    const declared = declaredSources(app.dir);
    for (const input of active) {
      const file = input.file, dir = file ? dirname(file) : input, source = declared(dir);
      watchCargo(dir, dir, file);
      if (source && source !== dir) watchCargo(dir, source, file);
    }
  };
  watchPackages(built.packages);
  // The first build was served though a source moved during its last try:
  // built again now, its edits seen by the watchers from here.
  if (startMoved) { edited.add(resolve(app.dir, 'app.contract')); rebuild(); }
  // The one TypeScript configuration app.ts is checked with (js/bake/src/typescript.mjs).
  watchers.push(watch(resolve(root, 'js/bake/src/typescript.mjs'), {}, changed(resolve(root, 'js/bake/src'), skipped, true, resolve(root, 'js/bake/src/typescript.mjs'))));
  // The page's side: reload on a new build, the errors of a failed one in an
  // overlay, and a beacon when the reloaded page's runtime is up. Its build
  // channel (as host/web/dev.js's): a pin's scheme is the system's, a rule
  // beneath the app's `setScheme`; its status is what paints, sent again
  // once a turn when the app's own commands move it.
  // A checkpoint the server refuses (403: a canvas below `write`, LLP 1121
  // stage 10 C) reloads afresh, so a reader still sees the new build.
  // A reload waits while text composes, a pointer is down or a drag is under way, then takes the newest build
  // (`replacementBoundary`).
  // A stream names its loop in its event id, and a loop counts the builds it has published. Another loop's build is
  // new whatever its number. A loop that has published none (0) leaves the page its document and ends a reload held
  // for the loop before it.
  // A gallery page's (dev-gallery.mjs): its own stream, design and checkpoint routes, `page: 'gallery'`, no `navigate`.
  const client = (n, revision, { base = '/__dev', stream = '/__dev/page', page = null, key = page, epoch = pageEpoch, numbered = true } = {}) => `<script>(()=>{const fetch=globalThis.fetch.bind(globalThis),seq=${n},logicRevision=${JSON.stringify(revision)},es=new EventSource('${stream}');let reloading=false,latest;const boundary=globalThis.__exactDevReplacement=(${replacementBoundary.toString()})(${engagement.toString()});Promise.resolve().then(()=>ready()).then(()=>Object.assign(globalThis.exact,{replacementBoundary:boundary,devError:show}));
let overlay;
const errors=new Map(),show=(message,source='app')=>{
  if(message)errors.set(source,message);else if(!errors.delete(source))return;
  if(!errors.size){overlay?.remove();overlay=null;return}
  if(!overlay){
    overlay=document.body.appendChild(document.createElement('pre'));
    overlay.style='position:fixed;left:0;right:0;bottom:0;margin:0;padding:12px;background:#300;color:#fdd;font:12px/1.4 ui-monospace,monospace;white-space:pre-wrap;z-index:2147483647';
    overlay.onclick=()=>{errors.clear();overlay.remove();overlay=null};
  }
  overlay.textContent=[...errors.values()].join('\\n\\n')+'\\n(click to dismiss)';
};
const encode=v=>typeof v==='number'&&(!Number.isFinite(v)||Object.is(v,-0))?{$exactNumber:Object.is(v,-0)?'-0':String(v)}:Array.isArray(v)?v.map(encode):v;
const capture=logic=>{const x=globalThis.exact;return{generation:x.clock.generation,epoch:x.clock.epoch,time:x.clock.now,slots:[...x.state[0],...[...(globalThis.__exactDevPanels?.live??[])].filter(s=>!s.n.gone)].map(s=>[s.n.devName,s.n.devType,encode(s())]).concat(globalThis.__exactDevPanels?.left()??[]),answers:logic?[]:x.resources.filter(r=>!r.owned&&!r.failed&&!r.ticket&&!r.waiting&&!r.ov&&r.settled!==undefined).map(r=>[r.name,r.source,encode(r.settled),encode(r.value),r.devType,!!r.store]),carryAnswers:!logic,modes:ch.before?.mode??x.modes?.read()??null,...globalThis.__exactDevRecords()}};
const restored=document.querySelector('script[type="application/vnd.exact.dev-checkpoint"]'),q=new URLSearchParams(location.search),devKeys=new Set(${JSON.stringify(agentParameters)}),admission=['','1'].includes(q.get('agent'))?[...q].filter(([k])=>devKeys.has(k)):null;
if(restored){const restoredSeq=Number(restored.dataset.seq);console.info('exact dev reload: restored',restoredSeq);const t=setInterval(()=>{const b=document.getElementById('exact-root')?.dataset.bootMs;if(b!=null){clearInterval(t);Promise.resolve(globalThis.exact?.ready).then(()=>{console.info('exact dev reload: runtime up',restoredSeq);fetch('${base}/reloaded?seq='+restoredSeq+'&boot='+b+'&at='+Date.now(),{method:'POST'})})}},2)}
const ready=()=>globalThis.exact?Promise.resolve(globalThis.exact.ready):new Promise(ok=>{const t=setInterval(()=>{if(globalThis.exact){clearInterval(t);Promise.resolve(globalThis.exact.ready).then(ok)}},2)});
let liveQ=Promise.resolve(),liveStatus=null;const live=m=>{liveQ=liveQ.then(async()=>{const x=await ready().then(()=>globalThis.exact),was=x?.designDigest;let sc=m.scrub;const out=x?.design?.(m);if(out?.live==='stale'){const r=await fetch('${base}/design',{cache:'no-store'});if(r.status===200){const f=await r.json();sc=f.scrub;x.design(f)}}if(x?.designDigest!==was&&ch.nonce){clearTimeout(liveStatus);if(sc)liveStatus=setTimeout(status,150);else status()}}).catch(e=>console.error('exact dev:',e))};
const ch={nonce:null,registered:null,revision:null,before:null,told:null},cp=window!==parent&&/^exact-copy-\\d{1,2}$/.test(window.name),bk=${key ? `(cp?'exact.dev.build:'+window.name:'exact.dev.build')+':${key}'` : "cp?'exact.dev.build:'+window.name:'exact.dev.build'"},bid=(async()=>{const fresh=()=>'web-js-'+crypto.getRandomValues(new Uint32Array(2)).join('');let i;try{i=sessionStorage.getItem(bk)}catch{return fresh()}const t=typeof BroadcastChannel==='function'?new BroadcastChannel('exact.dev.build'):null;if(i&&t){const mine=i;if(await new Promise(done=>{t.onmessage=e=>{if(e.data==='taken:'+mine)done(true)};t.postMessage('who:'+mine);setTimeout(()=>done(false),60)}))i=null}i??=fresh();if(t){const own=i;t.onmessage=e=>{if(e.data==='who:'+own)t.postMessage('taken:'+own)}}try{sessionStorage.setItem(bk,i)}catch{}return i})(),post=(n,b,ms)=>fetch('/__dev/report',{method:'POST',body:JSON.stringify({nonce:n,...b}),...(ms?{signal:AbortSignal.timeout(ms)}:{})}),rep=b=>{const{nonce:n,registered:r}=ch;if(!n)return Promise.resolve();if(ch.queue?.n!==n)ch.queue={n,tail:Promise.resolve()};const q=ch.queue;return q.tail=q.tail.then(async()=>{if(!(await r)||ch.nonce!==n||ch.registered!==r)return;if(!ch.owns||latest)delete b.rendered;await post(n,b,10000).catch(()=>{})})};
let rendered=false;globalThis.__exactDevFirstCommit=()=>{delete globalThis.__exactDevFirstCommit;if(${numbered})(${whenRendered.toString()})(()=>{rendered=true;if(ch.owns&&!latest)status()})};
const here=()=>{const at=location.pathname+location.search+location.hash;return at.length<=2048&&/^\\/(?![/\\\\])[\\x21-\\x5b\\x5d-\\x7e]*$/.test(at)?at:null};
const asked=()=>{const p=ch.pin,k=globalThis.exact?.asked??{};if(!cp||!p)return null;const o={},val=f=>k[f]?.value;if(p.scheme&&val('scheme')!=null&&val('scheme')!==p.scheme)o.scheme=String(val('scheme')).slice(0,32);if(p.rootFontSize&&val('rootFontSize')!=null&&val('rootFontSize')!==p.rootFontSize)o.rootFontSize=String(val('rootFontSize')).slice(0,64);const md=Object.fromEntries(Object.keys(p.mode??{}).filter(a=>val('mode:'+a)!=null&&val('mode:'+a)!==p.mode[a]&&a.length<=64&&String(val('mode:'+a)).length<=64).map(a=>[a,val('mode:'+a)]));if(Object.keys(md).length&&new TextEncoder().encode(JSON.stringify(md)).length<=800)o.mode=md;return Object.keys(o).length?o:null};
const facts=()=>{const s=getComputedStyle(document.documentElement),cs=s.colorScheme,x=globalThis.exact;return{kind:'status',scheme:/dark/.test(cs)&&!/light/.test(cs)?'dark':/light/.test(cs)&&!/dark/.test(cs)?'light':x?.systemScheme??(matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'),contrast:matchMedia('(prefers-contrast: more)').matches?'more':matchMedia('(prefers-contrast: less)').matches?'less':'no-preference',mode:x?.modes?.read?.()??null,rootFontSize:parseFloat(s.fontSize),plan:null,planDigest:x?.plan??null,design:x?.designDigest??null,revision:ch.revision,location:here(),rendered:ch.owns&&rendered&&!latest?seq:undefined,app:asked()??undefined}},status=()=>{clearTimeout(liveStatus);liveStatus=null;const b=facts();ch.told=JSON.stringify(b);rep(b)};for(const q of['(prefers-color-scheme: dark)','(prefers-contrast: more)','(prefers-contrast: less)'])matchMedia(q).addEventListener?.('change',()=>{if(ch.nonce)status()});
let gate=null,held=(()=>{try{return sessionStorage.getItem('exact.dev.inspect${key ? `:${key}` : ''}')!=null}catch{return false}})();const early=()=>{for(const id of['exact-inspect-early','exact-inspect-early-shield'])document.getElementById(id)?.remove()},letGo=exit=>{held=false;early();try{const k=sessionStorage.getItem('exact.dev.inspect${key ? `:${key}` : ''}');if(exit&&k)sessionStorage.setItem('exact.dev.inspect${key ? `:${key}` : ''}.left',k);sessionStorage.removeItem('exact.dev.inspect${key ? `:${key}` : ''}')}catch{}};if(held){const sh=document.head.appendChild(Object.assign(document.createElement('style'),{id:'exact-inspect-early-shield',textContent:'iframe, frame, embed, object { pointer-events: none !important; }'}));const c=Object.assign(document.createElement('div'),{id:'exact-inspect-early'});c.style.cssText='position:fixed;inset:0;z-index:2147483644;background:transparent;touch-action:none';(document.body??document.documentElement).append(c)}for(const ty of ${JSON.stringify([...INSPECT_EVENTS, 'pointermove', 'focusin'])})addEventListener(ty,e=>{if(gate)return gate(e);if(!held)return;if(ty==='keydown'&&e.key==='Escape')letGo(true);if((ty==='focusin'||ty==='blur')&&document.activeElement?.tagName==='IFRAME')document.activeElement.blur();e.preventDefault();e.stopImmediatePropagation()},{capture:true,passive:false});
let at=null,am=null;const attacher=()=>am??=import('/__dev/attach.js').then(m=>m.install({fetch,doc:()=>at})).catch(e=>{am=null;throw e});addEventListener('keydown',e=>{if(at&&e.isTrusted&&e.altKey&&e.shiftKey&&e.code==='KeyA'){e.preventDefault();attacher().then(a=>a.toggle()).catch(e=>console.info('exact: Agent Attach: '+e))}},true);
const inspector=ready().then(()=>import('/__dev/inspect.js')).then(m=>{m.install({${key ? `key:'exact.dev.inspect:${key}',` : ''}fetch${key && !page ? `: (url,options)=>fetch(url==='dev-inspect.json'?'${base}/dev-inspect.json':url==='/__dev/design'?'${base}/design':url,options)` : ''},report:rep,status:async()=>status(),facts:()=>({plan:null,design:globalThis.exact?.designDigest??null,revision:ch.revision}),nonce:()=>ch.nonce});gate=m.gate;return m}).catch(e=>{letGo(false);throw e});
let due=false;const moved=()=>{if(due||!ch.nonce)return;due=true;setTimeout(()=>{due=false;const b=facts();if(JSON.stringify(b)!==ch.told){ch.told=JSON.stringify(b);rep(b)}},0)},seen=new MutationObserver(moved);if(cp)ready().then(()=>{globalThis.exact.onAsked=moved});seen.observe(document.documentElement,{attributes:true,attributeFilter:['style','data-x-modes']});seen.observe(document.head,{childList:true,subtree:true,characterData:true});for(const k of['pushState','replaceState']){const w=history[k];history[k]=function(...a){const o=w.apply(this,a);moved();return o}}addEventListener('popstate',moved);addEventListener('hashchange',moved);
const nav=m=>{liveQ=liveQ.then(async()=>{await ready();const mine=()=>m.stream===ch.nonce;if(!mine())return;const x=globalThis.exact,u=new URL(m.location,location.origin),to=u.pathname+u.search,no=d=>{if(mine())rep({kind:'unsupported',what:'navigate',detail:String(d).slice(0,1024),revision:m.seq})};if(u.origin!==location.origin||u.pathname.startsWith('//'))return no("the location is no path on this page's origin");const there=()=>history.state?.url===to||location.pathname+location.search===to,before=history.state?.url;try{if(!there()){const why=typeof x?.goTo==='function'?x.goTo(to):'this page has no router';if(why)return no(why)}for(let i=0;i<100&&!there()&&history.state?.url===before;i++)await new Promise(ok=>setTimeout(ok,10));if(mine()&&there()&&u.hash!==location.hash)history.replaceState(history.state,'',location.origin+location.pathname+location.search+u.hash)}catch(e){return no(String(e))}moved()}).catch(e=>console.error('exact dev:',e))};
const pin=m=>{liveQ=liveQ.then(async()=>{await ready();const r=document.documentElement.style,p=m.pin,x=globalThis.exact,was=x.held;let rm=0;x.held=cp&&p?Object.fromEntries([['scheme',!!p.scheme],['rootFontSize',!!p.rootFontSize],...Object.keys(p.mode??{}).map(a=>['mode:'+a,true])]):null;ch.before??={fontSize:r.fontSize,hostFont:r.getPropertyValue('--exact-host-font-size'),mode:x?.modes?.read?.()??{}};const sh=document.getElementById('exact-dev-pin')??document.head.appendChild(Object.assign(document.createElement('style'),{id:'exact-dev-pin'}));const fx=document.querySelector('meta[name="color-scheme"]')?.content,sc=p?.scheme&&(cp||!['light','dark'].includes(fx))?p.scheme:null;sh.textContent=sc?':root{color-scheme:'+sc+(cp?'!important':'')+'}':'';if(cp)x.asked?.scheme?.apply();if((x.systemScheme??null)!==sc){x.systemScheme=sc;dispatchEvent(new Event('resize'))}r.removeProperty('font-size');if(cp&&p?.rootFontSize)r.setProperty('font-size',p.rootFontSize+'px','important');else r.fontSize=p?.rootFontSize?p.rootFontSize+'px':ch.before.fontSize;if(p?.rootFontSize)r.setProperty('--exact-host-font-size',r.fontSize);else if(ch.before.hostFont)r.setProperty('--exact-host-font-size',ch.before.hostFont);else r.removeProperty('--exact-host-font-size');const last=ch.pin?.mode??{},back=Object.fromEntries(Object.entries(ch.before.mode??{}).filter(([a])=>a in last&&!(a in(p?.mode??{}))&&!(cp&&x.asked?.['mode:'+a]))),mode=Object.entries(p?(cp?{...back,...(p.mode??{})}:{...ch.before.mode,...(p.mode??{})}):back);if(mode.length&&x?.modes?.set){const why=x.modes.set(mode);if(why){rm=1;rep({kind:'unsupported',what:'pin.mode',detail:why,revision:m.revision});if(!cp)x.modes.set(Object.entries(ch.before.mode));if(x.held){for(const k of Object.keys(x.held))if(k.startsWith('mode:'))delete x.held[k];for(const [k,on]of Object.entries(was??{}))if(on&&k.startsWith('mode:'))x.held[k]=true}}dispatchEvent(new Event('resize'))}if(p?.contrast)rep({kind:'unsupported',what:'pin.contrast',detail:"a web page cannot pin the browser's contrast",revision:m.revision});for(const [f,on]of Object.entries(was??{}))if(on&&!x.held?.[f])x.asked?.[f]?.apply();if(!p)ch.before=null;ch.pin=p?(cp&&rm?{...p,mode:last}:p):null;ch.revision=m.revision;status()}).catch(e=>console.error('exact dev:',e))};
es.addEventListener('error',()=>am?.then(a=>a.reset()));es.onmessage=e=>{const m=JSON.parse(e.data),other=!!e.lastEventId&&e.lastEventId!=='${epoch}',newer=m.reload>(other?0:seq);if(newer)latest=m;else if(other&&m.reload===0)latest=null;if('attach' in m&&m.attach!==at){at=window===parent&&!admission?m.attach:null;am?.then(a=>a.reset())}if(String(m.kind).startsWith('attach-')){if(at)attacher().then(a=>a.frame(m));return}if(m.kind==='forma-batch'||m.kind==='forma-snapshot'){live(m);return}if(m.kind==='pin'){pin(m);return}if(m.kind==='navigate'){m.stream=ch.nonce;nav(m);return}if(m.kind==='inspect'||m.kind==='outline'||m.kind==='hold'){m.stream=ch.nonce;inspector.then(i=>i.frame(m)).catch(e=>rep({kind:'unsupported',what:m.kind,detail:String(e)}));return}if(m.nonce&&m.nonce!==ch.nonce){const n=ch.nonce=m.nonce;ch.owns=e.lastEventId==='${epoch}';ch.registered=ready().then(async()=>{const id=await bid,got=await post(n,{kind:'register',id,host:'web-js',capabilities:${page ? `['pin','inspect','copies','hold'],page:'${page}'` : "['pin','inspect','copies','hold','navigate']"},plan:null,planDigest:globalThis.exact?.plan??null,design:globalThis.exact?.designDigest??null}),ok=got.ok;if(!ok)console.warn('exact dev: the dev loop refused the register of this page ('+got.status+'), so no tool sees it');if(ok&&window!==parent)parent.postMessage({type:'exact-build',id},'*');return ok}).catch(e=>{console.warn('exact dev: this page could not register with the dev loop, so no tool sees it: '+e);return false});status()}if(m.error!==undefined)show(m.error);if(newer&&!reloading)reload()};
// The back-forward cache kept this document: a reload its leaving abandoned runs now.
addEventListener('pageshow',e=>{if(e.persisted&&latest&&!reloading)reload()});
const reload=()=>{reloading=true;if(!globalThis.exact){location.reload();return}ready().then(async()=>{let m;
// Clock ticks alone do not change the state handed to the new document.
const stable=({time,...state})=>JSON.stringify(state);
for(;;){
  boundary.thaw();
  const clear=boundary.wait();
  if(boundary.pending)console.info('exact dev reload: held',boundary.pending);
  if(!await clear||!latest){reloading=false;return}
  boundary.freeze();
  m=latest;
  const logic=m.revision!==logicRevision,checkpoint=capture(logic),state=stable(checkpoint),id=crypto.getRandomValues(new Uint32Array(4)).join('-');
  console.info('exact dev reload: checkpoint',m.reload);
  const saved=await fetch('${base}/checkpoint?id='+id+'&seq='+m.reload+'&revision='+encodeURIComponent(m.revision??''),{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(checkpoint)});
  // Input and builds can arrive during the handoff. Only a current checkpoint may leave this document.
  if(boundary.reason||m!==latest||stable(capture(logic))!==state)continue;
  if(saved.status===403){console.info('exact dev reload: no checkpoint at this scope; a fresh load');location.reload();return}
  if(!saved.ok)throw new Error('checkpoint handoff answered '+saved.status);
  // The app's own query stays as written (editQuery); a drive's parameters the address lost are put back.
  const has=new URLSearchParams(location.search),lost=(admission??[]).filter(([k])=>!has.has(k));
  location.replace(location.pathname+(${editQuery})(location.search,['__exactDev'],[['__exactDev',id],...lost])+location.hash);return;
}
}).catch(e=>{boundary.thaw();reloading=false;console.error('exact dev reload: current page retained; checkpoint handoff failed',e)})}})()</script>`;
  const checkpoints = new Map();
  /** A scrub's design: the compiler's, with its text in place of the design file's; written nowhere. */
  const scrubDesign = designOf;
  // A scrub's frames patched (forma-scrub.mjs `patch`), by the optimised
  // reader resident (`exact-web-js design-serve`): the app compiled once per
  // committed design, each frame's folded rows set on that plan, compiling
  // nothing. Started at a scrub's first frame, again after the reader
  // builds again; a frame it cannot patch is compiled whole instead.
  const patcherAsk = (request) => new Promise((done) => {
    if (stopping) return done({ fallback: true });
    if (!toolFresh()) return done({ fallback: true });
    const executable = statSync(tool.path, { throwIfNoEntry: false });
    if (!executable) return done({ fallback: true });
    const identity = `${executable.dev}:${executable.ino}:${executable.mtimeMs}:${executable.size}`;
    if (!patcher.child || patcher.path !== tool.path || patcher.identity !== identity) {
      stopGroup(patcher.child);
      const child = patcher.child = spawn(tool.path, ['design-serve', resolve(app.dir, 'app.contract')], { cwd: root, env: toolEnv(), stdio: ['pipe', 'pipe', 'ignore'], detached: process.platform !== 'win32', windowsHide: true });
      patcher.path = tool.path;
      patcher.identity = identity;
      const asks = patcher.asks = new Map();
      let buffered = '';
      child.stdin.on('error', () => {});
      child.stdout.on('data', (d) => {
        buffered += d;
        const lines = buffered.split('\n');
        buffered = lines.pop();
        for (const line of lines) { try { const r = JSON.parse(line); asks.get(r.id)?.(r); asks.delete(r.id); } catch { /* not a reply */ } }
      });
      const end = () => {
        if (patcher.child === child) patcher.child = null;
        for (const answer of asks.values()) answer({ fallback: true });
        asks.clear();
      };
      child.once('exit', end);
      child.once('error', end);
    }
    const id = ++patcher.n;
    patcher.asks.set(id, done);
    patcher.child.stdin.write(`${JSON.stringify({ id, ...request })}\n`);
  });
  /** A scrub's frame patched: `{fallback}` when it must be compiled instead. */
  async function scrubPatch(values, frame, files) {
    // Folded over files the committed design was not built from (a write
    // whose build has not landed): compiled instead.
    if (!design || files?.[relative(app.dir, designPath(app.dir))] !== designFrom) return { fallback: true };
    const base = design, next = await patcherAsk({ key: `${base.shape} ${base.digest}`, patch: values.map(({ name, css }) => [name, css]) });
    if (!next.tokens || design !== base) return { fallback: true };
    // The committed design's rows, those it patched set again.
    const rows = new Map(next.tokens.map((t) => [t.name, t]));
    return scrubShow({ ...base, digest: next.digest, structure: next.structure ?? base.structure, tokens: base.tokens.map((t) => rows.get(t.name) ?? t) }, frame, { patch: values.map(({ name, css }) => [name, css]) });
  }
  /** The patched frame shown, against its texts compiled whole: `{mismatch}`
   * naming the first token that differs. */
  async function scrubVerify(texts) {
    const file = relative(app.dir, designPath(app.dir)), shown = scrubbed;
    if (!(file in texts) || !shown) return {};
    const next = await scrubDesign(texts[file]);
    if (scrubbed !== shown) return {};
    if (next.error) return { error: next.error };
    const i = next.tokens.findIndex((t, i) => JSON.stringify(t) !== JSON.stringify(shown.tokens[i]));
    const mismatch = i >= 0 ? `\`${next.tokens[i].name}\`: compiled ${JSON.stringify(next.tokens[i])}, patched ${JSON.stringify(shown.tokens[i])}`
      : next.tokens.length !== shown.tokens.length || next.digest !== shown.digest || next.shape !== shown.shape || next.structure !== shown.structure ? 'the designs differ' : null;
    if (mismatch) console.log(`scrub: the patched frame is not its compile (${mismatch}); the pages get the committed design back`);
    return mismatch ? { mismatch } : frames.verify(texts[file]);
  }
  /** Preview a scrub's texts: a batch from the design the pages run, as a
   * value-only edit sends one, and its snapshot for a page that asks. */
  async function scrubPreview(texts, frame) {
    const file = relative(app.dir, designPath(app.dir));
    // Texts that leave the design file as it is: the committed design.
    if (!(file in texts)) { scrubRestore(frame); return {}; }
    const next = await scrubDesign(texts[file]);
    if (next.error) return next;
    return scrubShow(next, frame, { text: texts[file] });
  }
  /** Show a scrub's design `next` on the pages, its batch and snapshot
   * marked `frame` (*1.10*). */
  async function scrubShow(next, frame, request) {
    const from = scrubbed ?? design;
    if (!from || from.shape !== next.shape || from.tokens.length !== next.tokens.length
      || next.tokens.some((t, i) => t.name !== from.tokens[i].name || String(t.accent) !== String(from.tokens[i].accent))) return { error: 'it changes the design\'s shape: a rebuild applies on release' };
    // The plan's structure as a kept build needs it (the base scale's
    // declarations among it, `modes::structure`): a frame that moves it would
    // name what the page's sheet lacks.
    if (from.structure !== next.structure) return { error: 'it changes the plan\'s structure (the base scale\'s declarations): a rebuild applies on release' };
    // A token the page writes inline has no property to preview through.
    const inline = next.tokens.find((t, i) => t.inline && !same(t, from.tokens[i]));
    if (inline) return { error: `\`${inline.name}\` is written inline on this page (${inline.writer ?? 'a font weight, an SVG attribute'}): a rebuild applies on release` };
    const previews = await frames.preview(request, frame, () => (scrubbed ?? design) === from);
    if (previews.error || previews.fallback) return previews;
    if (!scrubbed) aside = snapshot;
    // A new preview is no released scrub's.
    scrubbed = next;
    released = false;
    snapshot = { kind: 'forma-snapshot', structure: next.shape, base: null, design: next.digest, tokens: next.tokens, scrub: frame };
    const tokens = next.tokens.filter((t, i) => !same(t, from.tokens[i]));
    if (tokens.length) {
      const batch = framed({ kind: 'forma-batch', structure: next.shape, base: from.digest, design: next.digest, tokens, scrub: frame });
      push(batch);
      forma?.channel.broadcast(batch);
    }
    return {};
  }
  /** Why a live proposal's texts would not apply in place on these pages
   * (dev-inline.mjs): the built reader only, so a proposal never waits on a
   * compile; with none yet, a rebuild is assumed. */
  const inlineWhy = async texts => {
    const file = relative(app.dir, designPath(app.dir));
    const why = await inlineWhyOf({ texts, file, ready: toolReady, read: text => scrubDesign(text, { readOnly: true }), pages: () => scrubbed ?? design, same });
    return why ?? (file in texts ? frames.inlineWhy(texts[file]) : null);
  };
  /** A scrub ended without its write: the pages back on the committed design. */
  function scrubRestore(frame) {
    released = false;
    frames.restore(frame);
    if (!scrubbed || !design) return;
    const from = scrubbed;
    scrubbed = null;
    // The committed design's snapshot (a page fetching it applies nothing new).
    snapshot = { ...(aside ?? { kind: 'forma-snapshot', structure: design.shape, base: null, design: design.digest, tokens: design.tokens }), scrub: frame };
    aside = null; const kept = design.digest; setImmediate(() => gallery.designKept(kept)); // an edit kept meanwhile reaches the gallery, after the restore's batch
    const tokens = design.tokens.filter((t, i) => !same(t, from.tokens[i]));
    if (!tokens.length) return;
    const batch = framed({ kind: 'forma-batch', structure: design.shape, base: from.digest, design: design.digest, tokens, scrub: frame });
    push(batch);
    forma?.channel.broadcast(batch);
  }
  // The install pages (LLP 1030.003 D6a) and, from a loopback page on a Mac,
  // the local iOS build (D6b): this server's, since only it sees the real
  // peer (a forwarded request's is loopback).
  const launchGate = createLaunchGate();
  const installer = localInstaller({ app: () => app, origins, port, gate, listener: { host, port }, launchGate });
  // An agent attached to a tab a person has open here, once they allow it there (LLP 1012.000 D2).
  const attach = devAttach({ port, root });
  const residentMaps = residentPlanMaps(port);
  // Serialize lock and listener handover across deletion, recreation and manifest changes.
  function mountForma(path) {
    if (wanted === path && !forma?.down) return changing;
    wanted = path;
    changing = changing.catch(() => {}).then(async () => {
      if (mounted === wanted && !forma?.down) return;
      const previous = forma, oldDoors = doors;
      forma = doors = mounted = null;
      if (previous) {
        for (const owner of previous.channel.owners()) previous.channel.clear(owner);
        await Promise.all([previous.close(), oldDoors?.close()]);
      }
      if (wanted && !stopping) {
        forma = formaServer({ appDir: app.dir, waitLock: true, waiterLost: () => { if (!stopping && forma?.down) void mountForma(designPath(app.dir)).catch(failedMount); }, pairTtlMs, remote: () => doors?.list() ?? [], live: true, page: `http://127.0.0.1:${port}`, sourceMap: (digest) => (digest ? residentMaps.map(digest) ?? pageMaps.get(digest) ?? gallery.map(digest) : residentMaps.map()) ?? null, designServed: () => (scrubbed ? null : served), scrub: { patch: scrubPatch, verify: scrubVerify, preview: scrubPreview, restore: scrubRestore, released: (frame) => { frames.released(frame); released = scrubbed != null && (frame ?? true); }, inline: inlineWhy } });
        mounted = wanted;
        forma.channel.greet(() => snapshot && notice(snapshot));
        doors = projectCanvas(forma, remoteAsked, `http://127.0.0.1:${port}`, listening, listening ? e => console.error(`Forma remote: ${e.message}`) : failedMount);
      }
      // EventSource reconnects with this channel's nonce while the document keeps its state.
      for (const res of clients) res.end();
      gallery.reconnect(); frames.reconnect();
    }).catch(error => { if (wanted === path) wanted = undefined; throw error; });
    return changing;
  }
  const server = createServer({ maxHeaderSize: 128 * 1024 }, async (req, res) => {
    // Every HTML answer is framed by the design tool only (LLP 1122 T2).
    frameOnlyByTool(res);
    // A sandboxed page's (a Figma plugin's) wire request, with --allow-plugin-origin (stage 10b): the wire's, before the gate.
    const url = webRequestURL(req.url);
    const wire = url && (url.pathname === '/__forma' || url.pathname.startsWith('/__forma/'));
    const access = gate.check(req);
    if (wire && !stopping && (access.allowed || remoteAsked.plugin)) {
      try { await mountForma(designPath(app.dir)); }
      catch (error) { console.error(error.message); res.writeHead(503); res.end(); return; }
    }
    if (remoteAsked.plugin && forma && await pluginOnLoopback(forma, req, res)) return;
    if (!access.allowed) { res.writeHead(421, { 'cache-control': 'no-store' }); res.end(); return; }
    if (!url || (wire && !forma)) { res.writeHead(404, { 'cache-control': 'no-store' }); res.end(); return; }
    if (forma && await forma.handle(req, res, url, access)) return;
    if (await installer.handle(req, res, url, access)) return;
    if (await attach.handle(req, res, url)) return;
    // The build channel (LLP 1122 D4): the page's stream gives it a nonce;
    // reports come up by POST; a build with no stream here (the resident
    // loop's devices, Linux) opens a polled one.
    // The page's inspect table, for the plan dist serves now, or (beside a page's generation base) the plan of the
    // build that page booted (host/web/generations.mjs).
    const inspectAt = generationPath(url.pathname);
    if ((url.pathname === '/dev-inspect.json' || (inspectAt && inspectAt !== 'bad' && inspectAt.path === '/dev-inspect.json')) && req.method === 'GET') {
      let digest = null, plan = resolve(dist, 'app.plan');
      if (inspectAt) {
        // That build's plan, read whole from it (generationFile: its own rules, no link out), into a file of this
        // loop's for the table's compiler.
        const kept = await generationFile(dist, inspectAt.id, '/app.plan');
        if (typeof kept === 'string' || !kept) { res.writeHead(kept === 'gone' ? 410 : kept === 'busy' ? 503 : 404, { 'cache-control': 'no-store' }); return res.end(); }
        digest = createHash('sha256').update(kept.body).digest('hex');
        // (a name of its own, made anew, never through a link there; gone once its table is made)
        plan = resolve(app.target, `inspect-plan-${digest}-${process.pid}-${randomBytes(6).toString('hex')}.plan`);
        writeFileSync(plan, kept.body, { flag: 'wx' });
      } else try { digest = createHash('sha256').update(readFileSync(plan)).digest('hex'); } catch { /* no build */ }
      const bytes = digest && await inspectTable(digest, plan).finally(() => { if (inspectAt) rmSync(plan, { force: true }); });
      if (!bytes) { res.writeHead(503, { 'cache-control': 'no-store' }); return res.end(); }
      res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
      return res.end(bytes);
    }
    // Inspect mode's half in the page (LLP 1122 T2b, the JS target): the
    // dev client loads it; it is in no build. It may write inside the root,
    // so every build reads it for what the sheet keeps (build.mjs `cutSheet`).
    if (url.pathname === '/__dev/inspect.js' && (req.method === 'GET' || req.method === 'HEAD')) {
      res.writeHead(200, { 'content-type': 'text/javascript; charset=utf-8', 'cache-control': 'no-store' });
      return res.end(req.method === 'HEAD' ? undefined : readFileSync(resolve(root, 'host/web-js/inspect-dev.js')));
    }
    if (await frames.handle(req, res, url) || await gallery.handle(req, res, url)) return;
    if (url.pathname === '/__dev/report' && req.method === 'POST') {
      if (!forma) { res.writeHead(404, { 'cache-control': 'no-store' }); res.end(); return; }
      await serveReport(forma.channel, req, res);
      return;
    }
    if ((url.pathname === '/__dev/hello' || url.pathname === '/__dev/commands') && req.method === 'GET') {
      if (!forma) { res.writeHead(404, { 'cache-control': 'no-store' }); res.end(); return; }
      serveCommands(forma.channel, url, res);
      return;
    }
    if (url.pathname === '/__dev/page') {
      res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-store', connection: 'keep-alive' });
      const opened = forma?.channel.open(frame => res.write(`data: ${JSON.stringify(frame)}\n\n`), { map: digest => pageMaps.get(digest), sequence: () => seq }), doc = attach.stream(req, frame => res.write(`data: ${JSON.stringify(frame)}\n\n`));
      // Ended once, by whichever close comes first: under Bun a request on a socket handed to the server
      // (emit('connection'): the TLS door's, an old [::1] door's) never fires req 'close'; its res 'close' does.
      let done = false;
      const end = () => { if (done) return; done = true; opened?.close(); attach.ended(doc); clients.delete(res); };
      req.on('close', end);
      res.on('close', end);
      res.write(`id: ${pageEpoch}\ndata: ${JSON.stringify({ ...(error ? { error } : {}), reload: seq, revision: logicRevision, ...(opened ? { nonce: opened.nonce } : {}), attach: doc?.token ?? null })}\n\n`);
      // The design the pages run, after value-only edits since the build.
      if (snapshot) res.write(`data: ${JSON.stringify(notice(snapshot))}\n\n`);
      clients.add(res);
      console.log(`page connected (${clients.size})`);
      return;
    }
    if (url.pathname === '/__dev/design' && (req.method === 'GET' || req.method === 'HEAD')) {
      if (!snapshot) { res.writeHead(204, { 'cache-control': 'no-store' }); res.end(); return; }
      res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
      res.end(req.method === 'HEAD' ? undefined : JSON.stringify(snapshot));
      return;
    }
    if (url.pathname === '/__dev/checkpoint' && req.method === 'POST') {
      const id = url.searchParams.get('id') ?? '', n = Number(url.searchParams.get('seq')), revision = url.searchParams.get('revision') ?? '', chunks = [];
      if (!/^\d+(?:-\d+){3}$/.test(id) || !Number.isSafeInteger(n)) { res.writeHead(400); res.end(); return; }
      // Bounded: a checkpoint is at most the hosts' 16 MiB surface carry, and the
      // loop keeps the newest few (a page reloads one at a time).
      let size = 0, over = false;
      req.on('data', chunk => { size += chunk.length; if (size > CHECKPOINT_BYTES) over = true; else chunks.push(chunk); });
      req.on('end', () => {
        if (over) { res.writeHead(413); res.end(); return; }
        try {
          const text = Buffer.concat(chunks).toString('utf8'); JSON.parse(text);
          checkpoints.delete(id); checkpoints.set(id, { seq: n, revision, text });
          while (checkpoints.size > CHECKPOINTS) checkpoints.delete(checkpoints.keys().next().value);
          res.writeHead(204); res.end();
        } catch { res.writeHead(400); res.end(); }
      });
      return;
    }
    if (url.pathname === '/__dev/reloaded') {
      const n = Number(url.searchParams.get('seq')), edit = pending.get(n), at = Number(url.searchParams.get('at'));
      if (edit?.seen && at) {
        const total = Math.round(at - edit.written), watch = Math.round(edit.seen - edit.written);
        const build = edit.published - edit.seen, reload = at - edit.published;
        console.log(`  → page: runtime up ${url.searchParams.get('boot')} ms after its script; edit → first frame in the DOM ${total} ms: the watcher ${watch} ms, the rebuild ${build} ms, the reload ${reload} ms (budget ${budget})`);
        console.log(`reloaded seq=${n} total_ms=${total} seen_at=${edit.seen} published_at=${edit.published}`);
      }
      res.writeHead(204); res.end(); return;
    }
    if (url.pathname === '/__exact/trace' && req.method === 'POST') return saveTrace(req, res, { app, dist, root });
    if (req.method !== 'GET' && req.method !== 'HEAD') { res.writeHead(405); res.end(); return; }
    // A native client opening this URL (`build.mjs --url`, `/__dev/open`,
    // `exact run`) reads the envelope, the dev generations and their event
    // stream (LLP 1023), which the resident loop's producers make: forwarded
    // to it (below), started at the first such request.
    const discovery = url.pathname === '/exact.json' || (url.pathname === '/' && (req.headers.accept ?? '').includes('application/vnd.exact.envelope+json'));
    if (discovery || url.pathname === '/__dev' || url.pathname === '/__dev/open' || url.pathname.startsWith('/__dev/generation/')) { forward(req, res, discovery); return; }
    // From the build the page booted (host/web/generations.mjs): a document names its generation in its base, and
    // its scripts, chunks and plan are read from that build while the next one is put in place.
    const served = await frames.unattributedFile(req, url.pathname) ?? await servedFile(dist, url.pathname, req.headers.accept);
    if (served.status === 301) { res.writeHead(301, { location: served.location + url.search, 'cache-control': 'no-store' }); res.end(); return; }
    if (served.status === 410 || served.status === 400 || served.status === 503) { res.writeHead(served.status, { 'cache-control': 'no-store', ...(served.status === 503 ? { 'retry-after': '1' } : {}) }); res.end(); return; }
    // A miss is a 404, with the build's page for one where it has one (serve.mjs `buildTreeFile`).
    const found = served.body ? served : null;
    // No build yet (the first failed): a blank page that shows the errors and reloads when one lands.
    if (!found && error && (url.pathname === '/' || appDocumentPath(url.pathname, acceptsHTML(req.headers.accept)))) { res.writeHead(200, { 'content-type': 'text/html', 'cache-control': 'no-store' }); res.end(`<!doctype html><meta charset="utf-8">${schemeHead(`exact.state.@${appDigest(realpathSync(app.dir))}/#scheme`, { development: true })}<body>${client(seq, logicRevision)}`); return; }
    if (!found) { res.writeHead(404, { 'cache-control': 'no-store' }); res.end(); return; }
    let body = installer.page(found.route, found.body, access);
    if (found.route.endsWith('.html')) {
      body = body.toString();
      const id = url.searchParams.get('__exactDev'), carried = id && checkpoints.get(id);
      if (carried) {
        // A HEAD or a failed document load must leave the handoff available to a retry. The bounded map evicts it.
        let text = carried.text;
        if (carried.revision !== String(logicRevision ?? '')) {
          const c = JSON.parse(text);
          if (c.carryAnswers || c.answers?.length) { c.carryAnswers = false; c.answers = []; text = JSON.stringify(c); }
        }
        const checkpoint = `<script type="application/vnd.exact.dev-checkpoint" data-seq="${carried.seq}">${text.replaceAll('<', '\\u003c')}</script><script>history.replaceState(history.state,'',location.pathname+(${editQuery})(location.search,['__exactDev'])+location.hash)</script>`;
        body = body.replace('<script type="module"', () => checkpoint + '<script type="module"');
      }
      body += client(seq, logicRevision, { numbered: !!found.id && found.id === publishedGeneration && !/^\/(assets|deck)\//.test(found.route) });
    }
    sendDevBody(req, res, found.route, body, { 'content-type': webContentType(found.route) }, sendStaticBody, found.status);
  });
  // The attach channel's driver (dev-attach.mjs); an upgrade to anything else is closed, as with no listener.
  server.on('upgrade', (req, socket, head) => { if (!attach.upgrade(req, socket, head)) socket.destroy(); });
  // The resident loop's producers (host/web/dev.mjs `--serve-as`: the
  // resident compiler, the TypeScript and Rust module producers, the
  // envelope and generations) on a loopback port, into their own dist; a
  // native client's requests are forwarded as they came (Host included, so
  // the pages it serves name this URL). Its wasm build is internal.
  const residentLoop = () => resident ??= new Promise((ok, fail) => {
    // A named port's next one (an assigned range holds both), else a free one.
    const probe = createServer();
    listenOn(probe, residentPort).then(() => {
      const internal = probe.address().port;
      probe.close(() => {
        console.log(`native client: starting the resident loop's producers (loopback :${internal})`);
        // (one per dist, as the stage: its parent made here, since the publication's lock sits beside it)
        const residentDist = resolve(app.target, 'web-dist-resident', createHash('sha256').update(resolve(dist)).digest('hex').slice(0, 16));
        mkdirSync(dirname(residentDist), { recursive: true });
        // (EXACT_DEV_RESIDENT_SCRIPT: a test's stand-in resident)
        residentChild = spawn(process.execPath, [process.env.EXACT_DEV_RESIDENT_SCRIPT || resolve(root, 'host/web/dev.mjs'), '--app', app.name, '--wasm', '--port', String(internal), '--serve-as', String(port), ...(lan ? ['--lan'] : []), ...allowHosts.flatMap((name) => ['--allow-host', name])],
          { cwd: root, env: { ...process.env, EXACT_APP_DIR: app.dir, EXACT_WEB_DIST: residentDist, EXACT_BAKE_OUTPUT: `${residentDist}-bake`, EXACT_LAUNCHER_PID: String(process.pid), EXACT_MAP_FD: '3' }, stdio: ['ignore', 'pipe', 'pipe', 'pipe'] });
        // Its errors as before (piped, so a slow terminal holds it back), the
        // last of them kept: what a start that fails says to the client.
        let errors = '';
        residentChild.stderr.pipe(process.stderr, { end: false });
        residentChild.stderr.on('data', (d) => { errors = (errors + d).slice(-8000); });
        // Its plans and their maps' cards, on the pipe given for that alone.
        let cards = '';
        residentChild.stdio[3].on('data', (d) => {
          cards += d; const lines = cards.split('\n'); cards = lines.pop();
          for (const l of lines) { const card = mapCard(l); if (card) void residentMaps.keep(internal, card); }
        });
        let buf = '';
        residentChild.stdout.on('data', (d) => {
          buf += d; const lines = buf.split('\n'); buf = lines.pop();
          for (const l of lines) {
            console.log(`  [resident] ${l}`);
            // A step it said failed before its first plan is the start's error;
            // the resident stays, and builds again at an edit.
            if (l.startsWith(FAILED)) {
              if (!starting.ready) { starting.failure = l.slice(FAILED.length); for (const w of starting.waiting) w(); starting.waiting.clear(); }
            }
            else if (l.startsWith(PHASE)) starting.phase = l.slice(PHASE.length);
            if (/^(?:plan ready|module generation ready|Rust generation \w+ ready)/.test(l)) { starting.ready = true; starting.failure = null; ok(internal); }
          }
        });
        // At `close`, its last lines read: a failed step it said is the error.
        residentChild.on('close', (code) => {
          const why = `the resident loop exited ${code}`;
          if (!starting.ready && code && rustMissing()) process.exitCode ||= code;
          if (!starting.ready) starting.failure ??= errors.trim() ? `${why}: ${gist(errors)}` : why;
          resident = null; residentChild = null; starting.ready = false; starting.phase = null; fail(new Error(why));
        });
      });
    }).catch(error => { resident = null; starting.failure = `the resident loop could not start: ${error.message}`; fail(error); });
  });
  const forward = (req, res, discovery = false) => {
    // Discovery while the resident starts is answered now with what it is
    // doing (application/vnd.exact.dev-status+json, llp/1023.001): not held
    // for the minutes a first build takes; the rest waits for it, as before.
    // After a start failed every request has its error, and none starts it
    // again until an edit.
    if (starting.failure || (discovery && !starting.ready)) {
      if (!starting.failure) void residentLoop().catch(() => {});
      const failed = starting.failure != null;
      const message = failed ? starting.failure : starting.phase ?? 'starting the dev loop\'s native producers (the first run builds them: a few minutes)';
      res.writeHead(failed ? 500 : 503, { 'content-type': DEV_STATUS_TYPE, 'cache-control': 'no-store', ...(failed ? {} : { 'retry-after': '2' }) });
      res.end(JSON.stringify({ exact: 1, status: failed ? 'failed' : 'preparing', message }));
      return;
    }
    const failedNow = (res) => {
      if (res.headersSent || res.destroyed) return;
      res.writeHead(500, { 'content-type': DEV_STATUS_TYPE, 'cache-control': 'no-store' });
      res.end(JSON.stringify({ exact: 1, status: 'failed', message: starting.failure ?? 'the resident loop stopped' }));
    };
    // A device gone ends its forwarded stream too (the resident's relay
    // stops), and one gone while the resident loop starts opens none.
    let out = null, gone = false;
    // A step the resident says failed while this waits answers it (the resident stays).
    const fail = () => failedNow(res);
    starting.waiting.add(fail);
    res.on('close', () => { gone = true; starting.waiting.delete(fail); out?.destroy(); });
    residentLoop().then((internal) => {
      starting.waiting.delete(fail);
      if (gone || res.destroyed || res.headersSent) return;
      out = request({ host: '127.0.0.1', port: internal, method: req.method, path: req.url, headers: req.headers }, (answer) => { res.writeHead(answer.statusCode, answer.headers); answer.pipe(res); });
      out.on('error', () => { if (!res.headersSent) res.writeHead(502); res.end(); });
      req.pipe(out);
    }, () => { starting.waiting.delete(fail); if (!gone) failedNow(res); });
  };
  const stop = () => shutdown ??= (async () => {
    stopping = true;
    clearTimeout(timer); timer = null;
    const buildExit = stopCompilers();
    for (const entry of packageEntries.values()) entry.watch.close();
    for (const w of watchers) w.close(); residentChild?.kill('SIGTERM'); server.close(); server.closeAllConnections?.();
    // The design server lets go of its lock before this exits.
    await changing.catch(() => {});
    await Promise.all([buildExit, forma?.close(), doors?.close(), gallery.stop(), frames.stop(), controls?.stop()]);
    // A local iOS build in flight is stopped and waited for, as the resident loop does.
    const install = installer.child;
    if (install && install.exitCode === null && install.signalCode === null) { const exit = new Promise((ok) => install.once('exit', ok)); install.kill('SIGTERM'); await exit; }
    process.exit(process.exitCode ?? 0);
  })();
  const failedMount = e => { console.error(`cannot mount Forma: ${e.message}`); if (!listening) { process.exitCode = 1; void stop(); } };
  startup.handoff(stop);
  watchLauncher(stop);
  await listenDelay();
  // (and on [::1], for a localhost URL: the design tool's canvas)
  const six = await alsoOnIPv6Loopback(server, port).catch(async (e) => { console.error(`cannot listen on [::1]:${port}: ${e.code} (another server there would answer a localhost URL; --port <n> picks another)`); stopping = true; stopGroup(tool.child); stopGroup(tool.cleaner); await forma?.close(); process.exit(1); });
  await new Promise((ok, fail) => { server.on('error', fail); server.listen(port, host, ok); })
    .catch(async (e) => { console.error(`cannot listen on ${host}:${port}: ${e.code ?? e.message}${e.code === 'EADDRINUSE' ? ' (another dev loop? --port <n> picks another)' : ''}`); six?.close(); stopping = true; stopGroup(tool.child); stopGroup(tool.cleaner); await forma?.close(); process.exit(1); });
  mounting = true;
  await mountForma(designPath(app.dir)).catch(failedMount);
  if (remoteAsked.remote || remoteAsked.tunnel != null || remoteAsked.relay) await doors?.ready;
  const urls = origins.map((o) => `${o.origin}/`);
  console.log(urls.join('\n'));
  console.log(urls.map(url => `  Open in native: ${url}__dev/open`).join('\n'));
  if (allowHosts.length) console.log(`  also answering to ${allowHosts.join(', ')} (--allow-host)`);
  console.log(`  (dev loop on the JS target: ${app.dir.replace(root + '/', '')} and host/web-js rebuild and reload the page; a native client's requests go to the resident loop's producers, started at the first; ${lan ? 'LAN bind — any peer on this network can read the app and its compile errors' : 'loopback only — --lan to serve a phone on this network'}; ctrl-c to stop)`);
  console.log('  (⌥⇧A in a page here turns Agent Attach on in it: `bun exact.mjs agent web --attach …` reads that tab once you allow it there)');
  // Said once the server answers, not at the first build: a test or an agent takes it as the cue to connect.
  console.log('plan ready');
  listening = true; for (const line of held.splice(0)) console.log(line);
  controls = attachDevControls({
    app, root, url: `http://127.0.0.1:${port}/`, wasm: false, flags: devFlags, launchGate,
    onReload: () => { void rebuild({ force: true }); },
    onStop: stop,
  });
  await new Promise(() => {});
}

/** A reload commits between interactions (LLP 1029.000.002 D7, D9): it waits for whatever `engagement`
 * (host/web/engagement.js, the wasm host's too) says the person holds. The new document keeps no field, so it
 * always waits for a composition to end. Written into the dev page's script as source with `engagement`'s, so it
 * names nothing else outside itself. */
function replacementBoundary(engagement) {
  let waiter = null, queued = false, frozen = false;
  const commits = [];
  const thaw = () => {
    frozen = false;
    for (const commit of commits.splice(0)) commit();
  };
  const channel = new MessageChannel();
  const settle = () => {
    if (waiter && !queued && !held()) {
      queued = true;
      channel.port2.postMessage(null);
    }
  };
  // Before `engagement` hears it: a document that leaves drops what it deferred.
  addEventListener('pagehide', () => {
    commits.length = 0;
    frozen = false;
    waiter?.(false); waiter = null;
  }, true);
  // The person's input ends a checkpoint's freeze: what it changes is in the next one.
  const held = engagement(e => { if (e) thaw(); settle(); });
  channel.port1.onmessage = () => {
    queued = false;
    if (waiter && !held()) {
      const resolve = waiter;
      waiter = null;
      resolve(true);
    }
  };
  for (const type of ['input', 'change', 'keydown', 'click', 'wheel', 'focusin', 'focusout']) addEventListener(type, thaw, true);
  return {
    freeze() { frozen = true; },
    thaw,
    defer(commit) {
      if (!frozen) return false;
      commits.push(commit);
      return true;
    },
    get pending() { return waiter ? held() : null; },
    get reason() { return held(); },
    wait() {
      waiter?.(false);
      return new Promise(resolve => { waiter = resolve; settle(); });
    },
  };
}
