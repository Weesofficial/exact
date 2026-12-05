import { bundledAsset, grantWords, trimGrant, knownFolderPath } from '../web/grant-admission.js';
import { asyncContext, bundleOptions, developmentLocalNetwork, lowered, webImplementations } from '../../js/bake/src/typescript.mjs';
import { webPackageEntries } from '../../js/bake/src/package-config.mjs';
import { buildPageFiles, renderEntryPages, writeCrawlerFiles } from '../web/crawl.mjs';
import { launchModules, moduleRoster } from '../../scripts/launch-modules.mjs';
import { bakeWatchEnv, cargoEnvironment, checkModuleRoster, hatchWords, injectedProfiles, moduleDirectory, readManifest, resolveApp, webAppManifest, webToolchainEnv } from '../../scripts/app.mjs';
import { authoredWebBake, webRendererHost, rustDataOf } from '../../scripts/app-shells.mjs';
import { namesApp } from '../../scripts/variants.mjs';
import { webIconLinks, webThemeColors } from '../../scripts/app-icons.mjs';
import { webAudioSession, webCspFile, webHead } from '../../scripts/web-head.mjs';
import { appSourceFiles } from '../../scripts/app-imports.mjs';
import { installedFileDependencies } from '../../scripts/file-dependencies.mjs';
// The web build's JS target: `bun host/web-js/build.mjs <app> [--plan <baked app.plan>] [--out <dir>]`.
// exact-web-js compiles the Contract or a baked plan with build-time answers to app.js and app.css.
// Rolldown bundles the interactive entry with the runtime. The shell includes the host’s base sheet,
// the app’s static classes and module preloads, so a served page fetches its entry as the document streams.
// Rust data can load after first pixel, and the agent adapter loads only under `?agent`.
import { spawn, spawnSync } from 'node:child_process';
import { sourceProvenance } from '../../scripts/install-page.mjs';
import { createHash } from 'node:crypto';
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, normalize, posix, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { brotliCompressSync, constants } from 'node:zlib';
import '../../scripts/installed.mjs';
import { transformSync, parseSync, Visitor } from 'rolldown/utils';
import { copyGpuCache } from './gpu-cache.mjs';
import { absent, analyze, planRules, rootOf, tokens as pageTokens, written } from './page-style.mjs';
import { writers } from './writers.mjs';
import { namesStream } from './stream-names.mjs';
import { bindRuntimeConstants, bundleHostModule, copyBytes, developmentStatePrefix, localImports, releaseStatePrefix, stageHostGlue, writeFalse } from './glue.mjs';
import { gateAgent } from './agent-gate.mjs';
import { collectMediaAssetHashes, contentName, contentNames, createAssetHasher, inlineScript, languageHead, noopAssetHasher, rewriteCssAssets, rewriteHtmlHrefAssets, rewriteManifestAssets, rewriteSoundTable, splitLanguages } from './content-names.mjs';
import { buildEditor, buildFlow, buildMarkdown, buildModule, buildMotion, moduleSources, undeclaredRustData, fresh, recordFrameAssets, frameAnswer, frameFixture, frameURL, leafTaken, givenModule, moduleGrants, moduleHostImports, webCompiler, inspectHooked, withInspectHooks, withoutDev, withRuntimeStamp, sizeWarning, entrySizeReport } from './module.mjs';
import { appDigest, developmentStore } from '../../scripts/agent-launch.mjs';
import { productionManifestImports, settingLines } from '../../js/bake/src/__exact_env.mjs';
import { colorSchemeMeta, interfaceStyle, launchBackground, launchSplash, schemeHead, withInterfaceStyle, withLook } from '../web/look.mjs';
import { packageStaticTrees } from '../web/serve.mjs';
import { prepareWebOutput, requireWebInputs, requireWebOutput, webBuildPath, webPathArgument } from '../../scripts/web-build.mjs';
const here = dirname(fileURLToPath(import.meta.url)), root = resolve(here, '../..');
const args = process.argv.slice(2);
// As with EXACT_APP_DIR, the app's path leaves its build products outside the source directory.
const given = args[0] && /[\\/]|^\.\.?$/.test(args[0]) ? resolve(args[0]) : null;
if (given) process.env.EXACT_APP_DIR = given;
const app = given ? basename(given) : args[0];
const opt = (name) => { const i = args.indexOf(name); return i < 0 ? null : args[i + 1]; };
if (!app) { console.error('usage: bun host/web-js/build.mjs <app> [--plan <app.plan> | --contract <file> | --frame <file>] [--out <dir>] [--inline] [--render rust|js|none] [--check]'); process.exit(2); }
const callerCwd = process.cwd();
const appDir = process.env.EXACT_APP_DIR ? resolve(process.env.EXACT_APP_DIR) : resolve(root, 'apps', app);
const pathOption = (flag, base = callerCwd) => webPathArgument(args, base, flag);
// `--frame` names a file inside the owning app (docs/contract-for-agents.md); the other path flags resolve from the caller.
const inputFlags = { '--plan': pathOption('--plan'), '--contract': pathOption('--contract'), '--data': pathOption('--data'), '--frame': pathOption('--frame', appDir) };
const planPath = inputFlags['--plan']?.path, contractPath = inputFlags['--contract']?.path;
const dataPath = inputFlags['--data']?.path, frame = inputFlags['--frame']?.path;
const defaultOut = frame ? resolve('/tmp/exact-web-js-frames', createHash('sha256').update(frame).digest('hex')) : `/tmp/exact-web-js-dist/${app}`;
const output = pathOption('--out') ?? webBuildPath(callerCwd, defaultOut);
const out = output.path, gen = resolve(out, '.gen');
requireWebOutput(output, inputFlags);
// Before anything reads a package: the dev loop runs this build directly, not through resolveApp (#115).
try { installedFileDependencies(appDir); } catch (error) { console.error(`error: ${error.message}`); process.exit(1); }
const manifest = readManifest(appDir, app);
const servedFrame = frame && args.includes('--serve-frame');
const siteBase = servedFrame ? frameURL(basename(frame, '.contract')) + '/' : manifest.host?.web?.base ?? "/";
if (siteBase !== "/" && planPath) throw new Error("host.web.base: native update bakes require /; build the standalone JS site without --plan");
// Bun's runtime transpiler cache keys a module by its text and keeps the
// imports this build's mount resolver gives it (below), so the same file at
// another place (a second checkout, a moved mount) would resolve back into
// the first. A build through mounts runs without that cache: it starts again
// that way before it touches anything.
if (process.env.BUN_RUNTIME_TRANSPILER_CACHE_PATH !== '0') {
  const mounts = manifest.typescript?.sources ?? {};
  if (Object.keys(mounts).length) {
    const again = spawnSync(process.execPath, process.argv.slice(1), { stdio: 'inherit', env: { ...process.env, BUN_RUNTIME_TRANSPILER_CACHE_PATH: '0' } });
    process.exit(again.status ?? 1);
  }
}
// Delivery supplies a plan to carry the bake's origin files and head links into the release (LLP 1071 §7).
// A standalone release compiles the app's own Contract and writes its web manifest (LLP 1153 D3.6).
const production = args.includes('--production');
if (frame && (production || planPath || contractPath || dataPath)) {
  console.error('--frame takes one app-owned Contract file for a development build'); process.exit(2);
}
const sizes = args.includes('--sizes');
// `--dev` (host/web-js/dev.mjs) links the typed state checkpoint hooks.
const devReload = args.includes('--dev') || !!servedFrame;
if (production && devReload) { console.error('--production and --dev are mutually exclusive'); process.exit(2); }
if (production && (process.env.EXACT_UPDATE_TRUST ?? 'production') !== 'production') { console.error(`--production builds under EXACT_UPDATE_TRUST=production, not ${process.env.EXACT_UPDATE_TRUST}`); process.exit(2); }
if (production) process.env.EXACT_UPDATE_TRUST = 'production';
// `--check` (`exact.mjs contract build app.contract`): this target's compile of the plan and app.ts's type check, saying nothing else.
const checkOnly = args.includes('--check');
// The wrapper's --check compiles the plan to select artifacts, without building them or checking TypeScript.
const prerequisitesOnly = args.includes('--prerequisites');
const revision = production ? null : sourceProvenance(appDir);
requireWebInputs(inputFlags);
prepareWebOutput(output, inputFlags);
mkdirSync(gen);
const input = planPath ?? contractPath ?? resolve(appDir, 'app.contract'), planFile = planPath ?? resolve(gen, 'app.plan');
const manifestNotes = [];
// The selected variant's name and icons (LLP 1030.008 D9); its development store is its own.
const selected = manifest.variants ? readManifest(appDir, app) : manifest;
const webManifest = webAppManifest(selected, selected.app?.name ?? selected.name, manifestNotes, appDir);
for (const note of manifestNotes) console.log(note);
// Rust data: the app's own module (`rust.module`), or a module generated
// from the source app.json's `rust.data` names (host/web-js/module.mjs).
const rustData = rustDataOf(manifest);
const rust = !!manifest.rust?.module || !!rustData;
const undeclared = !rust && undeclaredRustData(app, appDir, manifest);
if (undeclared) { console.error(undeclared); process.exit(1); }
// A Rust worker is native only (LLP 1027.002 §7): on the web the Rust source runs inline, and the build says so.
if (rust && (process.env.EXACT_RUST_PLACEMENT ?? manifest.rust?.platforms?.web?.placement ?? manifest.rust?.placement) === 'worker') {
  console.warn(`warning: ${appDir}: rust.placement worker runs inline on web: a Rust worker is native only (LLP 1027.002 §7)`);
}
// A TypeScript source (`app.ts`) runs in the page, bundled with it; beside a
// Rust one (LLP 1027.002), the Rust module answers what it owns and the
// TypeScript module the rest (ts-data.js, rust-data.js). A synthetic plan
// over another app's sources (`--data`) asks the Rust module only.
const ts = existsSync(resolve(appDir, 'app.ts')) && !(rust && dataPath); if (!ts && !existsSync(resolve(appDir, 'app.ts'))) rmSync(resolve(appDir, '.exact/typescript-inputs.json'), { force: true });
const fixture = frameFixture(appDir, frame);
if (fixture && !ts) { console.error(`error: ${fixture} supplies TypeScript answers and needs the app's app.ts`); process.exit(1); }
const appTypes = ts && (frame || (contractPath && !planPath && !dataPath && input !== resolve(appDir, 'app.contract')));
const mixed = rust && ts;
// The manifest's `typescript.sources` mounts (js/bake/src/lib.rs `mounts`):
// `./<name>/…` from the app's own modules resolves into that directory in
// every load this build makes (the module read below, the server and page
// bundles), as the type check's capture lays it out.
// Resolve relative mounts from app.json's directory and name that base when a mount is missing.
function mountDir(name, path) {
  try { return realpathSync(resolve(appDir, path)); } catch (e) {
    const driver = /(^|\/)snapback4\/ts\/?$/.test(path) ? `; this checkout's Snapback driver is "${relative(appDir, resolve(root, 'snapback4/ts'))}" from there` : '';
    console.error(`error: app.json typescript.sources.${name}: "${path}" is resolved from the app's directory, ${appDir}, to ${resolve(appDir, path)}, which ${e.code === 'ENOENT' ? 'does not exist' : `cannot be read (${e.code ?? e.message})`}${driver}`);
    process.exit(1);
  }
}
const tsMounts = Object.entries(manifest.typescript?.sources ?? {}).map(([name, path]) => [name, mountDir(name, path)]);
// A checkout without the Snapback client has no driver for an app to mount.
const snapbackDriver = existsSync(resolve(root, 'snapback4/ts')) ? realpathSync(resolve(root, 'snapback4/ts')) : null;
if (tsMounts.some(([, dir]) => dir === snapbackDriver) && !existsSync(resolve(appDir, 'assets/snapback4.wasm'))) {
  console.error(`warning: the app mounts Snapback's driver, and assets/snapback4.wasm, the device it loads by default, is missing (the page will fail with HTTP 404 for /assets/snapback4.wasm). From the app's directory: node ${resolve(root, 'snapback4/web/build.mjs')} assets/snapback4.wasm`);
}
// As the bake refuses them (js/bake/src/lib.rs `mounts`): a file reachable
// through two mounts would have two places in the layout.
for (const [i, [a, aDir]] of tsMounts.entries()) for (const [b, bDir] of tsMounts.slice(i + 1)) {
  if (aDir === bDir || aDir.startsWith(bDir + sep) || bDir.startsWith(aDir + sep)) {
    console.error(`error: typescript.sources.${a} and typescript.sources.${b} overlap; mount directories that do not contain each other`);
    process.exit(1);
  }
}
const appRoots = [...new Set([resolve(appDir), realpathSync(appDir)])];
const within = (path, dir) => path === dir || path.startsWith(dir + sep);
// A classic host script the build copies as it is (`audio-session.js`, `auth-callback.js`), gated in a release as the
// `.gen` loop gates the rest (LLP 1069.007 D2)
const hostCopy = path => production ? gateAgent(readFileSync(resolve(root, path), 'utf8'), basename(path), { sourceType: 'script' }) : readFileSync(resolve(root, path));
// Where a file sits in the captured layout (the app at the root, each mount
// under its name), and back: an import resolves there, from any importer.
const logical = path => {
  const mount = tsMounts.find(([, dir]) => within(path, dir));
  if (mount) return join(mount[0], relative(mount[1], path));
  const root = appRoots.find(dir => within(path, dir));
  return root === undefined ? null : relative(root, path);
};
const physical = path => {
  const [first, ...rest] = path.split(sep);
  const mount = tsMounts.find(([name]) => name === first);
  return mount ? resolve(mount[1], ...rest) : resolve(appRoots[0], path);
};
function mounted(spec, importer) {
  if (!tsMounts.length || !importer || !/^\.\.?\//.test(spec)) return null;
  const from = logical(dirname(importer));
  if (from === null) return null;
  const target = normalize(join(from, spec));
  if (target === '..' || target.startsWith('..' + sep) || isAbsolute(target)) return null;
  const base = physical(target);
  return [base, `${base}.ts`, `${base}.js`, resolve(base, 'index.ts')].find(path => statSync(path, { throwIfNoEntry: false })?.isFile()) ?? null;
}
const devLogic = [];
// Native modules (LLP 1024): the app's module artifact, `modules/web/` beside
// the page as `modules/`, with the web host's adapter (native.js).
const pageModuleEntry = resolve(moduleDirectory(appDir, 'web'), 'index.js');
const pageModules = existsSync(pageModuleEntry);
// The page module's container, app and window hatches (LLP 1075.003.000 §3.7, 1075.003.000.001 §2.1): their glue loads
// only for a page module that exports one. Bun’s parser finds the hatch names;
// an `export *` may export one.
const pageSource = pageModules ? readFileSync(pageModuleEntry, 'utf8') : '';
const pageExports = pageModules ? new Bun.Transpiler({ loader: 'js' }).scan(pageSource) : { exports: [], imports: [] };
const containerHatches = pageExports.exports.some(n => ['navigation', 'route', 'routeEnded', 'tabs', 'app', 'appEnded', 'window', 'windowEnded'].includes(n))
  || /\bexport\s*\*\s*from\b/.test(pageSource);
// Package registries declare their surfaces; the primary's are read from its compiled module.
const gpuLib = resolve(appDir, 'gpu/src/lib.rs');
const { gpuModules, webGpuArtifacts, copyShaders, shaderWatchRoots } = await import('../../scripts/app.mjs');
const { gpuView, gpuWorkspaceInputs, unregisteredSurfaces } = await import('../../scripts/app-shells.mjs');
const declaredGpu = gpuModules(manifest, 'web');
const hasGpuArtifacts = existsSync(gpuLib) || declaredGpu.length > 0;
const frameGpuCrates = [];
let gpuSurfaces = existsSync(gpuLib) ? null : [];
if (hasGpuArtifacts && prerequisitesOnly) webGpuArtifacts(resolveApp(app), null, { check: true });
if (hasGpuArtifacts && !checkOnly && !prerequisitesOnly) {
  const target = resolveApp(app), cache = resolve(target.target, 'web-js-gpu', target.name);
  const crates = [...(existsSync(gpuLib) ? [['gpu', target.crate('gpu')]] : []),
    ...declaredGpu.map(({ name }) => [`gpu/${name}`, target.crate(`gpu-${name}`)])];
  if (servedFrame) frameGpuCrates.push(...crates.map(([, crate]) => crate));
  const gpuInputs = shaderWatchRoots(target).filter(existsSync);
  try {
    for (const module of [...(existsSync(gpuLib) ? [null] : []), ...declaredGpu]) {
      gpuInputs.push(...gpuWorkspaceInputs(gpuView(target, module)));
      if (module?.package) gpuInputs.push(module.declaration, resolve(module.root, module.crate, 'Cargo.lock'));
    }
    const roster = JSON.stringify(crates);
    copyGpuCache(cache, out, {
      fresh: dir => existsSync(resolve(dir, '.modules.json')) && readFileSync(resolve(dir, '.modules.json'), 'utf8') === roster && crates.every(([stem, crate]) => fresh(resolve(dir, `${stem}_bg.wasm`), resolve(target.target, 'wasm32-unknown-unknown/web', `${crate.replace(/-/g, '_')}.d`), gpuInputs)),
      build: stage => {
        const gpu = webGpuArtifacts(target, stage, { cargo: true });
        if (!gpu.built) throw new Error(gpu.note);
        copyShaders(target, resolve(stage, 'shaders'));
        writeFileSync(resolve(stage, '.modules.json'), roster);
      },
    });
    if (existsSync(gpuLib)) {
      const glue = await import(pathToFileURL(resolve(out, 'gpu.js')).href);
      glue.initSync({ module: readFileSync(resolve(out, 'gpu_bg.wasm')) });
      if (typeof glue.gpu_surfaces !== 'function') throw new Error(`${target.crate('gpu')}: its module exports no gpu_surfaces (exact_gpu::module!)`);
      gpuSurfaces = JSON.parse(glue.gpu_surfaces());
    }
  } catch (error) { console.error(`${app}: ${error.message}`); process.exit(1); }
}
gpuSurfaces = [...gpuSurfaces ?? [], ...declaredGpu.flatMap(m => m.surfaces)];
// A Rust module says whether it draws only when it loads. With none, an omitted package surface needs either the
// app's GPU module or app.ts's resolved `draw` export; otherwise the compiler leaves it undrawn (LLP 1153.003 D5.8).
const unregistered = rust ? [] : unregisteredSurfaces(manifest, 'web').filter(name => !gpuSurfaces.includes(name));
// The compiler, run as its built binary when nothing it was built from
// changed (module.mjs `fresh`; `cargo run`'s own check costs ~0.4 s an edit),
// or as the one another checkout of this machine built from these sources.
// Where only Cargo could build it and Rust is missing, said as that, not as a failed check (LLP 1174 D5).
const rustMissing = (error) => { if (!error.rustMissing) throw error; error.say(); process.exit(); };
let compiler;
try { compiler = webCompiler(checkOnly ? { sayKept() {} } : undefined); } catch (error) { rustMissing(error); }
let planCosts = ''; // the compiler's line of plan code by component, for the size warning at the end
function compilePlan(undrawn, source = input) {
  rmSync(resolve(gen, 'canvas2d.flag'), { force: true });
  const cargo = spawnSync(compiler.cmd, [...compiler.pre, 'js', source, '-o', gen, '--app', appDir, ...(frame && source === input ? ['--frame', frame] : []), ...(appTypes ? ['--app-types'] : []), ...(production ? [] : ['--sites']), ...(devReload ? ['--dev-reload'] : []), ...(sizes ? ['--sizes'] : [])], { cwd: root, stdio: checkOnly ? ['ignore', 'ignore', 'pipe'] : ['inherit', 'pipe', 'inherit'], encoding: 'utf8', maxBuffer: 64 << 20, env: { ...compiler.env, EXACT_JS_GPU_SURFACES: (gpuSurfaces ?? []).join(','), EXACT_JS_UNREGISTERED_SURFACES: undrawn.join(',') } });
  if (!checkOnly) { process.stdout.write(cargo.stdout ?? ''); planCosts = /^ *own plan code by component[^\n]*/m.exec(cargo.stdout ?? '')?.[0].trim() ?? planCosts; }
  if (cargo.status !== 0) { if (checkOnly) process.stderr.write(cargo.stderr ?? ''); process.exit(cargo.status ?? 1); }
  compiler.done();
}
compilePlan(ts ? [] : unregistered);
// The compiler's output is the app's own code (`app.js`, `names.js`), as are the copies made of it, but for a host
// file it writes (`paint.js`); every other file the build puts in `.gen` is the host's
const appFiles = new Set(readdirSync(gen).filter(f => f.endsWith('.js') && !existsSync(resolve(here, f)) && !existsSync(resolve(root, 'host/web', f))));
const leaves = [['markdown', buildMarkdown, 'markdown.wasm'], ['motion', buildMotion, 'motion.wasm'], ['editor', buildEditor, 'markup-editor.wasm'], ['flow', buildFlow, 'textflow.wasm']]
  .filter(([flag]) => existsSync(resolve(gen, `${flag}.flag`)));
if (!checkOnly || prerequisitesOnly || mixed) {
  // Not for a leaf built and fresh, or a tool set's (LLP 1174 D5). A check of a mixed app builds its Rust module.
  if (rust || leaves.some(([flag]) => !leafTaken(flag))) webToolchainEnv(process.env);
  if (prerequisitesOnly) process.exit(0);
}
// The checked capture of app.ts and what it imports (typecheck, below): the
// page and its server render bundle it, never the app's own directory.
const tsStage = resolve(realpathSync(gen), 'typescript'), pageAppTs = resolve(tsStage, fixture ? '__exact_frame.ts' : 'app.ts');
// App generation may create files imported by app.ts: an authored web crate's build script runs first.
const webCrate = resolve(appDir, 'web');
if (ts && authoredWebBake(webCrate)) {
  // With what its bake watches named, as every baking build is (`bakeWatchEnv`): unset, a check reruns it every time.
  // The workspace's lock is checked first, as every build's is, and `--locked` keeps the check from rewriting it (LLP 1153 D2.1).
  resolveApp(appDir).rust();
  const r = spawnSync('cargo', ['check', '-q', '--locked', '--manifest-path', resolve(webCrate, 'Cargo.toml'), '--message-format=json-render-diagnostics'], { cwd: root, stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', maxBuffer: 1 << 26, env: { ...process.env, ...bakeWatchEnv({ dir: appDir, manifest }) } });
  for (const line of (r.stdout ?? '').split('\n').filter(Boolean)) { const m = JSON.parse(line); if (m.reason === 'compiler-message' && m.message.rendered) process.stderr.write(m.message.rendered); }
  if (r.status !== 0) { console.error(`${app}: its web build script failed`); process.exit(1); }
}
// The Rust module the page runs, built once: the one this build was given (module.mjs `givenModule`), or else the
// app's own, which a check, shipping none, builds as a dev one.
let rustModule; const builtModule = () => rustModule ??= givenModule(dataPath, planPath && dirname(planPath), production)
  ?? buildModule(app, resolve(gen, 'rust-module'), existsSync(resolve(gen, 'canvas2d.flag')), appDir, { dev: devReload || checkOnly });
// Beside app.ts, the sources the module carries (its crate's RUST_SOURCES, logic/abi/src/sources.rs) are Rust's and
// every other is app.ts's, as `exact_data::Mixed` routes them natively (LLP 1153.003 D2); app.ts is checked against
// declarations without them. Read from the module, they need no host bake, so no JavaScript engine.
let rustSources = null;
if (mixed) {
  resolveApp(appDir).rust(); // the workspace an app's own module crate may join, written and its lock checked
  try { rustSources = await moduleSources(builtModule(), readManifest(appDir, app)); } catch (error) { console.error(`${app}: ${error.message}`); process.exit(1); }
  if (!rustSources) { console.error(`${app}: its Rust module beside app.ts does not say which sources it answers: add \`exact_logic_abi::export_sources!(<data crate>::RUST_SOURCES);\` to the crate rust.module.package names`); process.exit(1); }
  const r = spawnSync(compiler.cmd, [...compiler.pre, 'declarations', input.endsWith('.plan') ? input : resolve(gen, 'app.plan'), '-o', gen, '--app', appDir, '--rust-sources', JSON.stringify(rustSources), ...(appTypes ? ['--app-types'] : [])], { cwd: root, stdio: ['ignore', 'inherit', 'inherit'], env: compiler.env });
  if (r.status !== 0) process.exit(r.status ?? 1);
}
// `app.ts` is captured and type-checked as the native bake does it: the
// same configuration and check (js/bake/src/typescript.mjs) over the same
// capture and entry, against this plan's declarations, so an app.ts the web
// builds is one every host builds, refused with the same diagnostics (calc
// F2, calendar F9/F11). The type check drains before Rolldown bundles
// the capture, then both errors report together. The capture is the module's one graph: its
// syntax answers appId and grants (`staticFacts`), its bundle the exports, and the page
// and server bundles replay its resolutions (`replayCaptured`): no app or
// package code runs in this process. Under `--data` (a conformance fixture's synthetic plan over
// another app's sources) it is captured but not checked: against the
// fixture's declarations every source that app answers is unknown.
// The check's errors, then its warnings: what `contract build` and a drive's summary read, warnings after refusals.
const sayWarnings = (warnings) => { for (const warning of warnings ?? []) console.warn(warning); };
const captured = ts ? await typecheck(!dataPath).catch((error) => {
  console.error(error.code === 'backend-selection' ? `error [backend-selection]: ${error.message}`
    : `error: ${app}: ${error.message ?? error}`);
  sayWarnings(error.warnings);
  process.exit(1);
}) : null;
if (checkOnly) {
  const typeError = await captured?.typed;
  if (typeError) console.error(`${String(typeError.message ?? typeError).trimEnd()}\nerror: ${app}: app.ts failed the type check every host's build runs`);
  sayWarnings(captured?.warnings);
  process.exit(typeError ? 1 : 0);
}
// Each setting the app-local modules read, as inlined, and its source (`configure`; LLP 1153 D4).
if (ts) for (const line of settingLines(JSON.parse(readFileSync(resolve(tsStage, '__exact_env.json'), 'utf8')))) console.log(line);
// The Contract supplies the types needed to resolve app.ts's exports. Emit from that same plan once those exports
// are known, so re-exports without `draw` leave omitted package surfaces undrawn without recompiling the Contract.
if (ts && unregistered.length && !captured.facts.exported.includes('draw')) {
  compilePlan(unregistered, planFile);
}
const plan = readFileSync(resolve(gen, 'app.js'), 'utf8'), contentFiles = {}, languages = splitLanguages(plan, contentFiles, out);
if (!servedFrame) packageStaticTrees(appDir, out, ['assets', 'deck']);
if (ts) for (const { name, path, file } of (await import(resolve(root, 'js/bake/src/typescript.mjs'))).capturedAssets(tsStage)) copyBytes(file, resolve(out, 'assets', name, path));
const assets = servedFrame ? noopAssetHasher() : createAssetHasher(out, contentFiles);
writeFileSync(resolve(out, 'manifest.json'), JSON.stringify(rewriteManifestAssets(webManifest, assets, siteBase), null, 2) + '\n');
const runtime = ['rt.js', 'clock.js', 'resources.js', 'tree.js', 'events.js', 'pieces.js', 'mount.js', 'strings.js', 'request-send.js', 'presence-bindings.js', 'rows.js', 'resource-inspection.js', 'rt-link.js', 'generation-reload.js', 'elements.js', 'editor.js', 'live-time.js', 'font-family.js', 'observers.js', 'grid.js', 'overlay.js', 'roster.js', 'router.js', 'route-pattern.js', 'schedule.js', 'each.js', 'timer-waits.js', 'timer-observations.js', 'budget.js', 'shape.js', 'pointer.js', 'document.js', 'document-scroll.js', 'head-tags.js', 'theme-color.js', 'media.js', 'links.js', 'commands.js', 'focus.js', 'backdrop.js', 'persist.js', 'chosen.js', 'modes.js', 'follow.js', 'zoom.js', 'portal.js', 'beat.js', 'regions.js', 'declarations.js', 'said.js', 'held.js', 'uploads.js', 'lower.js'];
if (languages) runtime.push('language-assets.js', 'chosen-language.js', 'fetch-table.js', 'sha256.js');
const stageJs = (from, to = from) => writeFileSync(resolve(gen, to), localImports(readFileSync(resolve(here, from), 'utf8')));
for (const f of runtime) stageJs((f === 'timer-observations.js' || f === 'sha256.js') ? '../web/' + f : f, f);
if (production) writeFileSync(resolve(gen, 'resources.js'), readFileSync(resolve(gen, 'resources.js'), 'utf8').replace("import { takeSourceFault, takeSourceAnswer } from './faults.js';", 'const takeSourceFault = () => null, takeSourceAnswer = () => null;'));
if (siteBase !== '/') {
  // Specialize the URL boundaries only. Root builds keep the ordinary runtime's bytes.
  writeFileSync(resolve(gen, 'site.js'), readFileSync(resolve(here, 'site.js'), 'utf8').replace('__EXACT_SITE_BASE__', JSON.stringify(siteBase)));
  runtime.push('site.js');
  const edits = [
    ['rt.js', "export { animationClocks, launchVisits } from './navigation.js';", `export { animationClocks } from './navigation.js';
import { launchVisits as browserVisits } from './navigation.js';
import { appLocation } from './site.js'; export const launchVisits = () => browserVisits().map(appLocation);`],
    ['rt.js', 'export const launchLocation = pageLocation;', 'export const launchLocation = () => appLocation(pageLocation());'],
    ['router.js', 'import { canonical, fragmentOf,', 'import { fragmentOf,'], ['document.js', 'import { canonical } from "./route-pattern.js";', 'import { appLocation, siteCanonical as canonical } from "./site.js";'],
    ['router.js', 'export { canonical };', `import { canonical, appLocation, siteLocation } from './site.js';
export { canonical };`],
    ['router.js', 'index = matchPattern(Routes, url, (name, value) => { params[Names.indexOf(name)] = value; });', 'index = url.startsWith("/") ? matchPattern(Routes, url, (name, value) => { params[Names.indexOf(name)] = value; }) : -1;'],
    ['document.js', 'projectRoots(history, dispatchNavigation, say, After, hostBack, hostGo, routeMatches, canonical);',
      'projectRoots(history, location => dispatchNavigation(appLocation(location)), say, After, hostBack && ((id, location, visit) => hostBack(id, location && appLocation(location), visit)), hostGo && ((location, visit) => hostGo(appLocation(location), visit)), routeMatches && (href => routeMatches(appLocation(href))), canonical);'],
    ['router.js', 'url: top[5] ? `${top[2]}#${top[5]}` : top[2]', 'url: siteLocation(top[5] ? `${top[2]}#${top[5]}` : top[2])'],
    ['router.js', '[e[0], e[2]]', '[e[0], siteLocation(e[2])]'], ['router.js', 'map(d => [d.url, d.tab])', 'map(d => [siteLocation(d.url), d.tab])'],
    ['router.js', 'shown[2] + href : a.href', 'siteLocation(shown[2]) + href : a.href'],
    ['router.js', 'm = matchRoute(canonical(to))', 'm = matchRoute(canonical(appLocation(to)))'],
    ['router.js', 'canonical(to) === shown?.[2]', 'canonical(appLocation(to)) === shown?.[2]'],
    ['router.js', 'const target = to + url.hash;', 'const target = appLocation(to + url.hash);'],
    ['elements.js', readFileSync(resolve(here, 'elements.js'), 'utf8').match(/let Release;[\s\S]*? : v;/)[0], `export { siteAsset as releaseAsset } from './site.js';`], ['document.js', 'const MOUNTED = null;', `import { siteHref as MOUNTED } from './site.js';`],
  ];
  for (const [file, from, to] of edits) {
    const path = resolve(gen, file), source = readFileSync(path, 'utf8');
    if (!source.includes(from)) throw new Error(`${file} has no URL boundary to mount: ${from}`);
    writeFileSync(path, source.replace(from, to));
  }
}
const mediaHashes = collectMediaAssetHashes(plan, assets);
const releasePrefix = production ? releaseStatePrefix(opt('--resolved-app-id') ?? selected.app.id) : null;
bindRuntimeConstants(gen, [['document.js', 'ORIGIN', manifest.app?.origin], ['elements.js', 'ASSET_HASHES', mediaHashes],
  ['rt.js', 'RELEASE_STATE', releasePrefix]]);
// The live table's runtime is the dev loop's build's alone.
if (!devReload) writeFileSync(resolve(gen, 'modes.js'), withoutDev(readFileSync(resolve(here, 'modes.js'), 'utf8')));
// Inspect mode's hooks in the runtime are the dev loop's build's alone (module.mjs `withInspectHooks`).
if (devReload) for (const f of inspectHooked) writeFileSync(resolve(gen, f), withInspectHooks(f, readFileSync(resolve(here, f), 'utf8')));
const treeFlags = [...!hasGpuArtifacts ? ['GPU_PLACEMENT'] : [], ...!writers(plan, []).writes('a:href') ? ['LINK_HREFS'] : []];
if (treeFlags.length) {
  const tree = resolve(gen, 'tree.js');
  writeFileSync(tree, writeFalse(readFileSync(tree, 'utf8'), 'host/web-js/tree.js', treeFlags));
}
// The arms sheet's host stamp (lower.js, LLP 1071.001 part B): a digest of the runtime array above as copied (the mode
// and inspect transforms included), lower.js's own unstamped source among it; not the files copied after this.
{ const lower = readFileSync(resolve(here, 'lower.js'), 'utf8'); writeFileSync(resolve(gen, 'lower.js'), withRuntimeStamp(lower, runtime.map(f => ({ path: f, text: f === 'lower.js' ? lower : readFileSync(resolve(gen, f), 'utf8') })))); }
// Canvas 2D surfaces (a loaded chunk: this runtime's engine over the web host's own replayer) are drawn by the Rust
// data module, or by a TypeScript source's `draw` in the page (ts-draw.js, in the same chunk).
const canvas2d = existsSync(resolve(gen, 'canvas2d.flag'));
copyBytes(resolve(here, 'canvas2d.js'), resolve(gen, 'canvas2d.js'));
// An image's pictures in the browser's floating window, loaded on first use (commands.js, LLP 1042 §9).
copyBytes(resolve(here, 'picture-in-picture.js'), resolve(gen, 'picture-in-picture.js'));
// `exactTime`: the runner's reserved source (runner/src/time.rs), answered before the app's, as the web host tells the
// wasm runner (navigation.js). The whole map: its type strings hold braces, so a source sorted before it (`advance`, a
// nested shape) once hid `exactTime` and its app could not boot.
const sources = JSON.parse(plan.match(/export const sources=(\{.*?\});export const wait=/)?.[1] ?? '{}');
const time = Object.hasOwn(sources, 'exactTime');
// Done once ahead of the first render (mount.js `ahead`): the first `Intl` read, the safe-area probe. `symbolsFirst`: the plan binds an image's source, and `exact.ready` is its first render's wait for symbols.js (image-source.js `first`).
// `pictures`: the plan links an image module. Such a plan's first render takes `ahead`'s task whatever work that has: started in the task that swaps a served page's sheet for the plan's, it would hold the restyle the swap asks for.
const symbolsFirst = plan.includes('export{first}from"./image-source.js"'), pictures = /from"\.\/(symbols|image-pass)\.js"/.test(plan), once = [time && 'reportPlace', /"safeArea[A-Z]/.test(plan) && 'environment'].filter(Boolean);
// A native module's names and extensions (modules.js, LLP 1133.002 D13): each extension's web implementation is a chunk
// of its own, `ext-<name>.js`, loaded outside the agent on first use; an extension with none answers by name.
const moduleFlag = existsSync(resolve(gen, 'modules.flag')) ? JSON.parse(readFileSync(resolve(gen, 'modules.flag'), 'utf8')) : { extensions: {}, sources: [] };
if (Object.keys(moduleFlag.extensions).length) {
  const entries = webPackageEntries(appDir, moduleFlag.extensions, production, m => console.warn(`${app}: ${m}`));
  for (const [extension, code] of entries) writeFileSync(resolve(gen, `ext-${extension}.js`), code);
}
// A source a data module answers: not one the runtime reserves (`exact…`), nor a native module's.
const asks = Object.keys(sources).some(name => !/^exact[A-Z]/.test(name) && !moduleFlag.sources.includes(name));
// A Rust data module is called only for a source the plan asks or a canvas it draws (rust-data.js `install`), so a
// production page whose plan does neither does not link it, nor the grant parser it would bring (LLP 1047.002 D3).
// A development page links it (LLP 1047 D7).
const rustLinked = rust && (!production || asks || canvas2d);
// A file input, `saveFile` or `share` (files.js), registered before any press.
const files = existsSync(resolve(gen, 'files.flag'));
// A declared sound or a sound command (sounds.js, LLP 1096 D5): the flag is the plan's table.
const soundTable = existsSync(resolve(gen, 'sounds.flag')) ? rewriteSoundTable(readFileSync(resolve(gen, 'sounds.flag'), 'utf8'), assets) : null;
// `wakelock` on any element (wakelock.js, LLP 1125 D11).
const wakelock = existsSync(resolve(gen, 'wakelock.flag'));
// A node with `draggable` (drag.js, LLP 1094.000 D2, D3).
const drag = existsSync(resolve(gen, 'drag.flag'));
// The kernel's colour roles as the page writes each, which a drag's formatted text names (drag.js, D19).
const dragRoles = drag ? JSON.stringify(JSON.parse(readFileSync(resolve(gen, 'drag.flag'), 'utf8') || '{}').roles ?? {}) : '{}';
// `orientationlock` on any element (orientationlock.js, LLP 1133.029 D7).
const orientationlock = existsSync(resolve(gen, 'orientationlock.flag'));
// A dialog, an alertdialog, a menu or a popover (prompt-glue.js, alert-message.js, menu-rows.js; LLP 1047.002 D1).
const dialogs = existsSync(resolve(gen, 'dialogs.flag'));
async function typecheck(checking) {
  if (fixture && existsSync(resolve(appDir, '__exact_frame.ts'))) throw new Error('__exact_frame.ts is reserved for the preview frame');
  const { configure, check, capturedSources, staticFacts, valueExports, CODE_WARNINGS } = await import(resolve(root, 'js/bake/src/typescript.mjs'));
  const libraries = resolve(dirname(fileURLToPath(import.meta.resolve(`@typescript/typescript-${process.platform}-${process.arch}/package.json`))), 'lib');
  const declarations = readFileSync(resolve(gen, 'app.contract.d.ts'), 'utf8');
  // Checks keep declarations in their stage (LLP 1172.010 E11). An ordinary
  // development build of the app's own entry also refreshes the editor's copy. An alternate entry keeps its types in the stage.
  if (checking && !production && !appTypes && process.env.EXACT_WEB_TYPES !== 'private') {
    const beside = resolve(appDir, 'app.contract.d.ts');
    const before = existsSync(beside) ? readFileSync(beside, 'utf8') : null;
    if (before !== declarations) {
      writeFileSync(beside, declarations);
      console.error(`app.contract.d.ts: ${before === null ? 'written' : 'regenerated, since a source\'s signature changed'} (the types app.ts imports)`);
    }
  }
  // The bake's capture (js/bake/src/lib.rs `sources`): the app's TypeScript,
  // JavaScript and JSON, and each `typescript.sources` mount under its name.
  const stage = resolve(gen, 'typescript');
  // This build's own output may sit inside the app (`--out <app>/web-out`):
  // it is no source, and the stage is inside it (review r4a 2).
  const output = realpathSync(out);
  const mounts = Object.entries(manifest.typescript?.sources ?? {}).map(([name, path]) => [name, mountDir(name, path)]);
  const capturedSettings = new Map();
  const files = appSourceFiles(appDir, { manifest, mounts, output });
  if (fixture) files.set(fixture, resolve(realpathSync(appDir), fixture));
  for (const [file, path] of files) {
    mkdirSync(dirname(resolve(stage, file)), { recursive: true });
    copyBytes(path, resolve(stage, file));
    if ((file === fixture || /\.(ts|[cm]?js)$/.test(file)) && !file.endsWith('.d.ts')) capturedSettings.set(file, readFileSync(path, 'utf8'));
  }
  writeFileSync(resolve(stage, 'app.contract.d.ts'), declarations);
  // The bake's optional data exports (js/bake/src/lib.rs `OPTIONAL_ENTRY`).
  // The web host supplies its own Canvas 2D seam.
  const optional = "import type { Overlay } from './app.contract.d.ts';\ntype Optional<K extends string> = K extends keyof typeof app ? (typeof app)[K] : undefined;\nexport const overlay: Overlay | undefined = (app as { overlay?: unknown }).overlay as Optional<'overlay'>;\nexport const tools = (app as { tools?: unknown }).tools as Optional<'tools'>;\n";
  const { app: { id } } = readManifest(appDir, app); // The page's id is app.json's; app.ts's own is checked against it below.
  const answerType = appTypes ? readFileSync(resolve(gen, 'entry-answer.ts'), 'utf8') : "import type { TypeScriptAnswer } from './app.contract.d.ts';";
  if (fixture) writeFileSync(pageAppTs, frameAnswer(fixture, answerType));
  const provider = fixture ? './__exact_frame' : './app';
  writeFileSync(resolve(stage, '__exact_entry.ts'), `import * as app from '${provider}';\n${answerType}\nexport const appId: string = ${JSON.stringify(id)};\nexport const grants: string = app.grants;\nexport const answer: TypeScriptAnswer = app.answer;\n` + optional
    + "export const draw: ((...call: never) => unknown) | undefined = (app as { draw?: unknown }).draw as Optional<'draw'>;\nexport const surfaces = (app as { surfaces?: unknown }).surfaces as Optional<'surfaces'>;\n");
  writeFileSync(resolve(stage, '__exact_paths.json'), JSON.stringify({ app: realpathSync(appDir), mounts, target: 'web', privateInputs: !!appTypes }));
  writeFileSync(resolve(stage,'__exact_backend_source.json'), JSON.stringify(Object.fromEntries(capturedSettings)));
  const real = realpathSync(stage);
  if (real !== tsStage) throw new Error(`the TypeScript stage moved: ${real}`);
  const { rolldown } = await import('rolldown');
  const metadata = await configure(real, false, parseSync, true, rolldown, basename(pageAppTs), production);
  const backendWarning=JSON.parse(readFileSync(resolve(real,'__exact_backend.json'),'utf8')).warning;
  if (backendWarning) console.warn(`warning: ${backendWarning}`);
  // The packages whose declarations the check reads (typescript.mjs
  // `stagePackages`) are inputs the dev loop watches too, as it watches the
  // Contract packages the compile read: a changed `.d.ts` checks app.ts again.
  if (devReload) {
    // Each package's own tree, and the entry it is installed as (a link
    // retargeted, or a reinstall, is an edit there).
    const read = JSON.parse(readFileSync(resolve(real, '__exact_declarations.json'), 'utf8')).packages;
    const listed = resolve(gen, 'dev-sources.json');
    const sources = existsSync(listed) ? JSON.parse(readFileSync(listed, 'utf8')) : {};
    sources.trees = [...new Set([...(sources.trees ?? []), ...read.map(([, , dir]) => dir)])];
    sources.shallow = [...(sources.shallow ?? []), ...read.map(([, installed]) => [dirname(installed), basename(installed)])];
    writeFileSync(listed, JSON.stringify(sources));
  }
  // The clock, randomness and timers, refused at build in the modules
  // app.ts reaches, as the native bake's bundler refuses them
  // (js/bake/src/typescript.mjs `ambientRefusals`). A graph that does not
  // bundle from the capture is refused, as the native bake refuses it.
  // Both run, and every diagnostic is reported, as the resident compiler joins them.
  const why = [];
  // Whether a module can ask for a stream (LLP 1047.003 D5); the page's and the server's bundles load no other module.
  let streams = false;
  const streamNames = { name: 'stream-names', transform(code, id) { streams ||= namesStream(code, id); return null; } };
  const typed = checking ? check(real, resolve(libraries, 'tsc'), libraries).then(() => null, error => error) : Promise.resolve(null);
  await typed;
  let failed;
  rmSync(resolve(real, CODE_WARNINGS), { force: true });
  try {
    const bundle = await rolldown({ ...bundleOptions, cwd: real, input: resolve(real, '__exact_entry.ts'), tsconfig: resolve(real, '__exact_tsconfig.json'),
      logLevel: 'silent', plugins: [capturedSources(real, why), streamNames] });
    try { await bundle.generate({ format: 'esm' }); } finally { await bundle.close(); }
  } catch (error) { failed = error; }
  // Each use of `Function` or `eval`, whose code from a string throws on every host (js/bake/src/__exact_portable.mjs):
  // a diagnostic in the compiler's form, as `contract build` and a drive's summary read it, said after any error.
  let warnings = [];
  try { warnings = JSON.parse(readFileSync(resolve(real, CODE_WARNINGS), 'utf8')); } catch { /* a bundle that failed may have written none */ }
  if (failed || why.length) {
    const errors = [failed, ...why.map(line => new Error(line)), await typed].filter(Boolean);
    throw Object.assign(new Error(errors.map(e => e.message ?? String(e)).join('\n')), { warnings });
  }
  const { names: exported, appId } = await valueExports(real, libraries, metadata);
  // The packages whose code it captured are inputs the dev loop watches, as
  // their declarations are: each package's tree, and each place it is
  // installed (a link retargeted, or a reinstall, is an edit there).
  if (devReload) {
    const listed = resolve(gen, 'dev-sources.json');
    const sources = existsSync(listed) ? JSON.parse(readFileSync(listed, 'utf8')) : {};
    const packages = JSON.parse(readFileSync(resolve(real, '__exact_packages.json'), 'utf8')).packages;
    sources.trees = [...new Set([...(sources.trees ?? []), ...packages.map(([, dir]) => dir)])];
    sources.shallow = [...(sources.shallow ?? []), ...packages.flatMap(([, , installed]) => installed.map(path => [dirname(path), basename(path)]))];
    writeFileSync(listed, JSON.stringify(sources));
  }
  return { facts: { grants: staticFacts(readFileSync(resolve(real, 'app.ts'), 'utf8'), parseSync).grants, appId, exported, streams }, typed, warnings };
}
const tsDraws = canvas2d && captured?.facts.exported.includes('draw');
// A Rust module says whether it draws only when it loads (canvas2d.js says so then); with none, a surface no GPU module
// registers and app.ts does not draw would stay blank.
if (canvas2d && !rust && !tsDraws && gpuSurfaces) {
  const names = readFileSync(resolve(gen, 'canvas2d.flag'), 'utf8').split('\n').filter(Boolean);
  console.error(`${app}: nothing draws the canvas surface${names.length === 1 ? '' : 's'} ${names.join(', ')}: ${existsSync(gpuLib) ? `the GPU module registers ${gpuSurfaces.join(', ') || 'no surface'}` : 'the app has no GPU module'}, and ${ts ? 'app.ts exports no `draw`' : 'it has no data source to draw on Canvas 2D'}`);
  process.exit(1);
}
if (tsDraws) writeFileSync(resolve(gen, 'ts-draw.js'), readFileSync(resolve(here, 'ts-draw.js'), 'utf8').replace('__APP_TS__', pageAppTs).replace('__RECORDER__', resolve(root, 'canvas/recorder.js')));
if (tsDraws) writeFileSync(resolve(gen, 'path2d.js'), 'export const browserPath2D = globalThis.Path2D;\n');
writeFileSync(resolve(gen, 'draw.js'), tsDraws ? "export { drawer } from './ts-draw.js';\n" : 'export const drawer = null;\n');
const normalizeGrants = (label, spec, stem) => {
  const file = resolve(gen, `${stem}.grants`);
  writeFileSync(file, spec);
  const result = spawnSync(compiler.cmd, [...compiler.pre, 'normalize-grants', file], { cwd: root, encoding: 'utf8', env: compiler.env });
  if (result.status !== 0) { console.error(result.stderr); process.exit(result.status ?? 1); }
  const set = JSON.parse(result.stdout);
  if (set.error) throw new Error(`grant-parse: ${label}: ${set.error}`);
  return set;
};
const tsModule = captured?.facts ?? null;
const grants = ts ? developmentLocalNetwork(String(tsModule.grants ?? '')) : '';
// What the native bake refuses of the module (js/bake/src/lib.rs `bake_in`,
// bake/src/receipt.rs), refused here as well, so the web loop fails where a
// native build would (files diary F13).
if (ts) {
  const resolved = readManifest(appDir, app);
  const problems = [
    ...['__exact_backend_source.json', '__exact_backend.json', '__exact_code_warnings.json', '__exact_packages.json', '__exact_entry.ts', '__exact_tsconfig.json', '__exact_config.mjs', '__exact_binding.mjs', '__exact_env.mjs', '__exact_launch_setting.mjs', '__exact_portable.mjs', '__exact_facts.mjs', '__exact_grants.json', '__exact_env.json', '__exact_env_values.json', '__exact_paths.json', '__exact_declarations.json', '__exact_canvas.js', '__exact_canvas.d.ts', 'app.js']
      .filter(name => existsSync(resolve(appDir, name))).map(name => `${name} is reserved for the producer`),
    // The launch module's name (LLP 1153.002) with any extension, or a directory, as the native bake refuses it.
    ...readdirSync(appDir).filter(name => name === '__exact_launch' || name.startsWith('__exact_launch.')).map(name => `${name}: __exact_launch is the producer's launch module; rename it`),
    ...tsModule.exported.includes('draw') !== tsModule.exported.includes('surfaces') ? ['app.ts exports `draw` and `surfaces` together, or neither (LLP 1056 D1)'] : [],
    ...!namesApp(tsModule.appId, resolved) ? [`app.ts's appId is ${JSON.stringify(tsModule.appId)}, but app.json's "app": { "id" } is ${JSON.stringify(resolved.variant?.base ?? resolved.app.id)} (its top-level "id" is the web manifest's, another field)${resolved.variant ? ` and its variant ${resolved.variant.name}'s is ${JSON.stringify(resolved.app.id)}: export either id` : ': export that id'}, or none`] : [],
  ];
  if (problems.length) { console.error(problems.map(p => `error: ${p}`).join('\n')); process.exit(1); }
}
const tsGrantSet = normalizeGrants(ts ? 'app.ts' : 'TypeScript', grants, 'typescript');
let moduleStorage = false, rustGrants = '', rustHost = { loader: 'rust-data.js', clock: false }, rustGrantSet = normalizeGrants('Rust module', '', 'rust');
if (rustLinked) {
  mkdirSync(resolve(out, 'rust/wasm'), { recursive: true });
  const built = builtModule();
  copyBytes(built, resolve(out, 'rust/wasm/app.module.wasm'));
  // What the copy the page loads imports of the host, which the entry links the answers to.
  rustHost = moduleHostImports(resolve(out, 'rust/wasm/app.module.wasm'));
  if (devReload) devLogic.push(['rust', rustHost.sha256]);
  rustGrants = await moduleGrants(resolve(out, 'rust/wasm/app.module.wasm'), { production });
  rustGrantSet = normalizeGrants(ts ? 'Rust module' : 'app', rustGrants, 'rust');
  moduleStorage = rustGrantSet.entries.some(([, , grant]) => ['fs-read', 'fs-write', 'sqlite-open'].includes(grant?.[0]));
}
// The granted secrets: a launch whose store holds one passes over a store reader's build-time answer (store-reader.js).
// A page whose app grants none ships none of it. Plain two-word `secret.keep <name>` lines are recorded separately for
// authored-test seeding (LLP 1018.000 D2), excluding presence-locked grants.
const secretNames = [...new Set([...tsGrantSet.entries, ...rustGrantSet.entries].filter(([, , grant]) => grant?.[0] === 'secret-keep').map(([, , grant]) => grant[1]))];
const plainSecretNames = [...new Set([...tsGrantSet.entries, ...rustGrantSet.entries].map(([, source]) => grantWords(source)).filter(w => w.length === 2 && w[0] === 'secret.keep').map(w => w[1]))];
writeFileSync(resolve(gen, 'admission-data.js'), `import {createGrantSet} from './admission.js';export const tsGrantSet=createGrantSet(${JSON.stringify(tsGrantSet)}),rustGrantSet=createGrantSet(${JSON.stringify(rustGrantSet)}),plainSecretGrants=${JSON.stringify(plainSecretNames)};\n`);
// The app's launch modules that have a web service.
const launchWeb = launchModules(appDir, manifest, ['web']);
if (launchWeb.length) {
  const marks = readFileSync(resolve(here, 'marks.js'), 'utf8');
  writeFileSync(resolve(gen, 'marks.js'), siteBase === '/' ? marks : marks.replace('function route(url) {', `import { appLocation } from './site.js';\nfunction route(url) {\n  url = appLocation(url);`));
}
// Held fetches and fetches tied to no answer (LLP 1016.000 D9): ts-fetch.js counts them through held.js, which it
// does not import. Each entry imports this first, so a fetch an app module makes as it loads is counted too.
if (ts) writeFileSync(resolve(gen, 'held-hooks.js'), "import { answering } from './ts-fetch.js'; import { heldReply, looseFetch } from './held.js'; Object.assign(answering, { loose: looseFetch, heldReply });\n");
const rustAdmissionImports = rustLinked ? ["import { setAppGrantSet } from './admission.js'; import { tsGrantSet, rustGrantSet } from './admission-data.js';"] : [];
const rustAdmission = rustLinked ? [
  'data.grants = setAppGrantSet(tsGrantSet, rustGrantSet);',
] : [];
// The web host's base stylesheet, as its build writes it (comments out).
// Whitespace before a `:` stays: in a selector it is a descendant's pseudo-class.
// In the build's look (LLP 1115.000 D4 part B; host/web/look.mjs): the shell's own sheet, or the neutral one after it.
// A fixed `userInterfaceStyle` is the root's `color-scheme` there, and the head's meta below.
const shell = withInterfaceStyle(withLook(readFileSync(resolve(root, 'host/web/index.html'), 'utf8')), interfaceStyle(manifest));
const base = shell.match(/<style>([\s\S]*?)<\/style>/)[1]
  .replace(/\/\*[\s\S]*?\*\//g, '').replace(/\s*\n\s*/g, '').replace(/\s*([{};,>])\s*/g, '$1').replace(/:\s+/g, ':').replace(/;}/g, '}');
const compiled = rewriteCssAssets(readFileSync(resolve(gen, 'app.css'), 'utf8'), assets);
// The declared faces, which app.css begins with (src/faces.rs), are a sheet of their own in the shell's head, which
// every page composed over the shell keeps, and are in no sheet a rendered page swaps (main.js, below). A rule added
// once the page has loaded is a new face to Chromium, which asks for its file again and decides `font-display:
// optional` again: text in the font falls back for the page view where a host revalidates the file or sends it
// uncached, and text in the fallback, its file late, turns to the font where the file is cached (expo/exact#3490).
const faces = /^(?:@font-face\{(?:[^}"]|"(?:[^"\\]|\\.)*")*\})*/.exec(compiled)[0], css = compiled.slice(faces.length);
if (css.includes('@font-face{') && analyze(css).some(([wrap, rule]) => !wrap && rule.startsWith('@font-face{'))) throw new Error('host/web-js/build.mjs: app.css no longer begins with its @font-face rules');
// The build's own files named by their content (LLP 1153.004, content-names.mjs). The launch services first: main.js,
// below, names them, and a copied file never does (checked where the copies are named). The sheet's name is known
// only once `cutSheet`, below, has cut it as the entry renders; until then main.js names it `__EXACT_SHEET__`.
const services = launchWeb.map(m => [`launch/${m.name}/service.js`, readFileSync(m.web)]);
for (const [name, bytes] of services) contentFiles[name] = contentName(name, bytes);
// A source granted `auth.session` signs in through the system browser (auth.js, LLP 1069.006), as
// `@exact/sign-in` does for one granted `auth.apple` or `auth.google` (LLP 1133.014 D8).
const auth = tsGrantSet.entries.some(([, source]) => ['auth.session', 'auth.apple', 'auth.google'].includes(grantWords(source)[0]));
// The TypeScript seam (ts-data.js, ts-fetch.js, admission.js, app.ts and what they bring) is a chunk loaded at the
// page's first ask (LLP 1047.003 D6), where the build proves only a resource's ask reaches it: a production page whose
// plan sends nothing, whose app.ts exports no tools, overlay or draw, beside no Rust module, page module or sign-in,
// and with pages made at build to start from. A page with no checkpoint (a shell) loads it before its first render.
const exportedNames = captured?.facts.exported ?? [];
// A plan with no route rendered at build, per request or cached, nor a not-found one, is only served its shell (serve.rs).
const { planRouteTable } = await import('../web/serve.mjs'), planRoutes = planRouteTable(readFileSync(planFile)), documents = planRoutes.some(r => r.notfound || r.render !== 'client');
// A plan that reads the viewport reads the keyboard's height as its first render starts (facts.js `layoutFacts`), which
// brings layout up to date: after a served page's sheet is swapped for the plan's, that is the whole page's restyle.
// The read is made once ahead, so the restyle is that task's. The safe-area probe, where the plan has one, is such a read.
if (documents && Object.hasOwn(sources, 'exactViewport') && !once.includes('environment')) once.push('keyboardInset');
const seamLazy = production && ts && !existsSync(resolve(gen, 'sends.flag')) && !rust && !pageModules && !auth
  && !['tools', 'overlay', 'draw'].some(name => exportedNames.includes(name)) && !args.includes('--inline') && opt('--render') !== 'none'
  && JSON.parse(readFileSync(resolve(gen, 'pages.json'), 'utf8')).length > 0;
writeFileSync(resolve(gen, 'main.js'), [
  ...(documents ? ["import './page-checkpoint.js';"] : []), ...(ts && !seamLazy ? ["import './held-hooks.js';"] : []),
  ...(ts || rustLinked ? ["import './store.js';"] : []), // the store's persistence, for the only code that uses it
  ...(!ts && rustLinked ? ["import { canvasCommitted } from './rt.js'; import { rt as Link } from './rt-link.js'; Link.canvasCommitted = canvasCommitted;"] : []), // a Rust request's canvas capture (admission.js; ts-link.js for app.ts)
  ...(rustHost.clock ? ["import './rust-link.js';"] : []), // what answers the clock and the seed a Rust module imports (rust-host.js)
  `import app, { sources, wait${symbolsFirst ? ', first' : ''} } from './app.js';`, ...(once.some(piece => piece !== 'reportPlace') ? [`import { ${once.filter(piece => piece !== 'reportPlace')} } from './navigation.js';`] : []),
  ...(devReload ? ["import { prepareDev } from './checkpoint.js';", "const finishDev = prepareDev();"] : []),
  ...(files ? ["import './files.js';"] : []),
  ...(soundTable ? [`import { install as sounds } from './sounds.js'; sounds(${soundTable});`] : []),
  ...(wakelock ? ["import { install as wakelock } from './wakelock.js'; wakelock();"] : []),
  ...(drag ? [`import { install as drag } from './drag.js'; import { PropHooks as dragHooks, say as dragSay } from './rt.js'; drag({ PropHooks: dragHooks, say: dragSay, roles: ${dragRoles} });`] : []),
  ...(orientationlock ? ["import { install as orientationlock } from './orientationlock.js'; orientationlock();"] : []),
  // A prompt's Return, a grouped alert's message box and a menu row's popover (host/web): glue a plan with a dialog, an
  // alert, a menu or a popover needs on the page; until LLP 1047.002 commands.js carried them for every page.
  ...(dialogs ? ["import './prompt-glue.js'; import './alert-message.js'; import './menu-rows.js'; globalThis.exact?.menuRows?.();"] : []),
  // Dialogs' and popovers' openings ordered, and popovers placed (navigation.js); a hatch's field composing (hatches.js).
  ...(dialogs || pageModules ? ["import { placePopovers, stampOpenings } from './navigation.js'; stampOpenings(); placePopovers();"] : launchWeb.length || Object.keys(moduleFlag.extensions).length ? ["import { stampOpenings } from './navigation.js'; stampOpenings();"] : []), ...(pageModules ? ["import { watchComposing } from './hatches.js'; watchComposing();"] : []),
  // What this entry names from the runtime is what the bundle keeps (LLP 1047.002 D4). A production page names what
  // its own lines below use and what production glue reads from `globalThis.exact` (`journal`, `clock`: arrange.js;
  // `views`: media-glue.js; `viewId`: navigation.js; `After`: motion.js); the agent adapter, inspect and the dev
  // loop read the rest, so a development page names them too.
  `import { data, journal, clock, commit, inflight, Views, viewId, After, Clocked, R, resolvedLocale, Resources${pageModules && !ts ? ', painted' : ''}${once.length || pictures ? ', ahead' : ''}${production ? '' : ', DEVELOPMENT_STORE, Kept, statePrefix, agentMode, advance, heldAsks, heldReplies, Mutations, writeRecords, goTo'} } from './rt.js';`,
  ...(!production ? [`if (DEVELOPMENT_STORE) globalThis.__exactSeedStored?.(statePrefix(), Kept('secret'), ${JSON.stringify(plainSecretNames)});`] : []),
  `data.appId = ${JSON.stringify(readManifest(appDir, app).app.id)};`,
  ...(secretNames.length ? [`import { install as secrets } from './store-reader.js'; secrets(${JSON.stringify(secretNames)});`] : []),
  ...(production ? [] : ["import { develop } from './perf.js';"]),
  // A data module's answers, watched from before the app asks (seam.js).
  ...(production || !asks ? [] : ["import { seam } from './perf.js';", 'seam();']),
  ...(time ? [
    "import { timeFields } from './facts.js';",
    "import { reportTime, reportPlace } from './navigation.js';",
    "data.reserved = { exactTime: (_, a, name) => {",
    "  const [epochAtZero, utcOffset] = reportTime(clock.now), [locale, timeZone, seed, formatLocale] = reportPlace().split('\\0');",
    "  return timeFields(name, { epochAtZero, utcOffset, locale, timeZone, seed: Number(seed), formatLocale: formatLocale || locale, resolvedLocale: resolvedLocale() });",
    "} };",
    // The zone's offset follows the clock (habits F6): a timer, a `then` or the agent's `clock` that finds the offset
    // at its instant changed (a DST change, a new zone) answers `exactTime` again first (LLP 1027.000.000 D2).
    "let told = reportTime(clock.now)[1];",
    "Clocked.push(() => { const o = reportTime(clock.now)[1]; if (o === told) return; told = o; commit(() => { for (const r of Resources) if (r.source === 'exactTime' || r.clock) R(r); }, 'time'); });",
  ] : []),
  ...(ts ? ["import './ts-link.js';", ...(!production ? ["import './ts-seed.js';"] : []), ...(seamLazy ? [
    "import { seam } from './ts-load.js';",
    'const loadSeam = seam(data, inflight, journal, clock);',
  ] : [`import { install as ts${production ? '' : ', watchState'} } from './ts-data.js';`, `ts(data, ${JSON.stringify(rustSources)}${pageModules ? ", () => import('./native.js')" : ''});`, "import { answering } from './ts-fetch.js';"])] : []),
  // File commands can run before the lazy Rust module has loaded.
  ...rustAdmissionImports, ...rustAdmission,
  ...(ts && !production ? ['globalThis.exact = Object.assign(globalThis.exact ?? {}, { watchState });'] : []),
  // The schemes `openURL` may hand to the browser beyond its own (app.json `open_url`, navigation.js `declaredScheme`).
  ...(manifest.open_url?.schemes?.length ? [`globalThis.exact = Object.assign(globalThis.exact ?? {}, { openSchemes: ${JSON.stringify(manifest.open_url.schemes)} });`] : []),
  // Before the first render, whose hatched nodes read them (hatches.js `ht`, `page`): the hatch words the web handles,
  // when app.json gives words their platforms (LLP 1075.003.000.001 §4.3, §5: a word it leaves out is shown and never
  // called), and whether the app has a page module at all (none: no module artifact is asked for).
  ...(hasGpuArtifacts ? [`globalThis.exact = Object.assign(globalThis.exact ?? {}, { compat: { inputs: { gpuModules: ${JSON.stringify(Object.fromEntries(declaredGpu.map(m => [m.name, m.surfaces])))} } }, production: ${production} });`] : []),
  `globalThis.exact = Object.assign(globalThis.exact ?? {}, { pageModule: ${pageModules}${manifest.hatches && !Array.isArray(manifest.hatches) ? `, hatchWords: ${JSON.stringify(hatchWords(manifest, 'web'))}` : ''} });`,
  // Launch marks install before the app boots; marks.js loads the services after startup.
  ...(launchWeb.length ? ["import { install as launchMarks } from './marks.js';", `const marks = launchMarks(${JSON.stringify(launchWeb.map(m => ({ name: m.name, url: `./${contentFiles[`launch/${m.name}/service.js`]}`, config: { ...(manifest.moduleConfig?.[m.name] ?? {}), 'app.CFBundleIdentifier': manifest.app?.id, 'app.CFBundleName': manifest.app?.name, 'app.CFBundleShortVersionString': manifest.version, 'fact.development': !production } })))});`] : []),
  ...(languages ? [`import {languageTables} from './app.js'; import {prepareLanguages, renderedAnswers} from './language-assets.js'; const inLanguage = prepareLanguages(languageTables, ${args.includes('--inline') ? 'document.baseURI' : 'import.meta.url'});`] : []),
  "const start = () => {",
  "  const state = app();",
  ...(launchWeb.length ? ["  marks.mounted();"] : []), ...(pageModules && !ts ? ["  if (typeof requestAnimationFrame === 'function') painted().then(() => import('./native.js')).then(m => m.pageModule({ changed() {}, agent: clock.agent, now: () => clock.now })).catch(e => journal.push(`t=${clock.now} native: ${e.message}`)); // with no app.ts to connect the page module (ts-data.js)"] : []),
  ...(devReload ? ["  finishDev(); globalThis.__exactDevFirstCommit?.();"] : []),
  `  globalThis.exact = Object.assign(globalThis.exact ?? {}, { ready: true, journal, clock, views: Views, viewId, After${production ? '' : ', advance, commit, data, state, inflight, heldAsks, heldReplies, resources: Resources, mutations: Mutations, writes: writeRecords'} });`,
  // A development page counts its work and samples its frames (LLP 1079); the agent adapter, only when the agent drives it,
  // else its passive reads, which the dev loop's attach bridge loads once a person allows an agent (LLP 1012.000 D2).
  // The served plan's digest, which a development page's `perf` names (LLP 1079 D2).
  ...(production ? [] : [`  globalThis.exact.plan = ${JSON.stringify(createHash('sha256').update(readFileSync(planFile)).digest('hex'))};`, "  globalThis.exact.goTo = goTo;", "  develop(globalThis.exact).catch(console.error);", "  if (clock.agent) globalThis.exact.ready = import('./agent.js').then(m => m.install(globalThis.exact));", "  else globalThis.exact.attachReads = () => import('./agent.js').then(m => m.install(globalThis.exact, { passive: true }));"]),
  ...(languages && containerHatches ? ["  requestAnimationFrame(() => requestAnimationFrame(() => import('./hatches.js').then(m => m.containers())));"] : []),
  symbolsFirst ? "  const owed = first(); if (owed) { const was = globalThis.exact.ready; globalThis.exact.ready = owed.then(() => was === true ? (globalThis.exact.ready = true) : was); } booted?.(owed);" : "  booted?.();",
  "};",
  // The declared fonts are the stylesheet's `font-display: optional` faces (src/faces.rs): a face first needed while it
  // still loads is never used on the page, so with a slow or uncached font file the page kept the fallback for good,
  // where the wasm host waits up to 100 ms for its faces before its first render (glue.js prepareFonts). The first
  // render here waits the same way: each face loads, for at most 100 ms, and one loaded by then is used.
  // Only the plan's own faces (`ExactPlanStack<n>`, exact_web::host::fonts), never another stylesheet's. While it
  // waits, `exact.ready` is a promise the boot settles, so a reader that finds the TypeScript data's early
  // `globalThis.exact` (the dev client, inspect) waits for the runtime rather than reading a half-made one.
  "const faces = typeof document === 'object' && document.fonts ? [...document.fonts].filter(f => /^\"?ExactPlanStack\\d+\"?$/.test(f.family) && f.status !== 'loaded') : [];",
  "const fonts = faces.length ? Promise.race([Promise.all(faces.map(f => f.load().catch(() => {}))), new Promise(r => setTimeout(r, 100))]) : null;",
  "let booted; if (fonts) (globalThis.exact ??= {}).ready = new Promise(r => { booted = r; });",
  // What armed itself at module load (sounds' output, a native page module's connection) reads `clock.agent` in a
  // callback that a font wait lets run before the first render, where `mount` sets it: set it now. A production page
  // never enters agent mode (LLP 1069.007 D2): its entry leaves `clock.agent` false here and below, and holds no early
  // animation.
  ...(production ? [] : ["if (fonts) clock.agent = agentMode();"]),
  // A rendered page's sheet holds only what its document can match (LLP 1048.007 D4): the plan's sheet (style.css,
  // below) replaces it before the first render, and a failed load leaves it; the language deadline of a page with
  // language files can let the first render go on while style.css is still on its way (`go`, below). One task swaps
  // them, so no frame is styled by both or by neither, and neither declares a face (above). High priority keeps the
  // nonmatching sheet from loading last; setting the loaded sheet's media list, not the link's, keeps WebKit from
  // fetching a no-store sheet again.
  ...(documents ? ["const page = typeof document === 'object' && document.querySelector('style[data-exact-page]');",
  "const sheet = page && new Promise(r => { const l = Object.assign(document.createElement('link'), { rel: 'stylesheet', media: 'not all', fetchPriority: 'high', href: './__EXACT_SHEET__' }); l.onload = () => { l.sheet.media.mediaText = 'all'; page.remove(); r(); }; l.onerror = r; page.before(l); });",
  // A waiting page's answers past 1 KB are named, not held (LLP 1048.007 D10): the capture script fetched them as it
  // imported this; the first render waits for them. Where they do not come (no longer kept, a failed fetch, a body
  // that cannot be read) the element stays empty, and the page is built afresh (page-checkpoint.js `read`).
  `const named = typeof document === 'object' && document.querySelector('script[type=\"application/vnd.exact.checkpoint\"]${languages ? '' : '[data-src]'}');`,
  languages ? "const answers = named && renderedAnswers(named);" : "const answers = named && (globalThis.exact?.answers ?? fetch(named.dataset.src).then(r => r.ok ? r.text() : null).catch(() => null)).then(t => { if (t) named.textContent = t; });"] : ['const sheet = null, answers = null;']),
  // Agent random streams initialize synchronously in ts-seed.js before app.ts evaluates (LLP 1195.000 D2.5).
  `const seeded = ${production ? 'null' : "agentMode() && new URL(location.href).searchParams.has('failFetch') ? import('./agent-names.js').then(m => { globalThis.__exactSourceTypes = m.sourceTypes; }) : null"};`,
  // The language deadline bounds the waits, not the one-time work, which then has its own task with the sheets there are.
  `const aheadOf = ${once.length || pictures ? `waits => ahead([${once}], waits)` : '() => null'}, prepared = ${languages ? 'null' : 'aheadOf([fonts, sheet, answers, seeded])'};`,
  `if ((sheet || answers || seeded || prepared${languages ? " || inLanguage" : ""}) && !fonts) { (globalThis.exact ??= {}).ready = new Promise(r => { booted = r; });${production ? '' : ' clock.agent = agentMode();'} }`,
  languages ? `const go = (f, module) => { const waits = Promise.all([answers, Promise.race([Promise.all([fonts, sheet, seeded, module]), globalThis.exact.languageLaunch.deadline])]); return (aheadOf([waits]) ?? waits).then(() => inLanguage(f)).catch(e => { const l = globalThis.exact.languageLaunch; l?.finish(); l?.report('adoption failed: ' + e, document.documentElement.lang); throw e; }); };` : `const waits = [fonts, sheet, answers, seeded, prepared].filter(Boolean), go = f => waits.length ? Promise.all(waits).then(f) : f();`,
  // Under the agent, an animation the first renders start (an indeterminate progress's turn) is held at the clock it
  // began at after each commit, before a frame shows it, until agent.js, which loads after the first render, takes it
  // (its `register`): never left on the browser's clock, nor turned on the compositor first (LLP 1069.001: a spinner
  // follows the agent's clock), as the wasm host holds each commit's at once.
  ...(production ? [] : ["if (agentMode()) { const early = (globalThis.exact ??= {}).early = new WeakMap(); After.push(globalThis.exact.holdEarly = () => { for (const a of document.getAnimations()) if (!early.has(a) && a.playState === 'running' && a.timeline instanceof DocumentTimeline) { early.set(a, clock.now); a.pause(); a.currentTime = 0; } }); }"]),
  ...(rustLinked ? [
    // Rust data: loaded after first pixel, asked synchronously once ready; a plan with a resource that has no compiled
    // value waits for it. Counted in flight, so `clock settle` waits for the source to be ready.
    // One that did not load (its chunk, its fetch, its binding) is said once in the journal, as LLP 1027.007 §5 has
    // a failed load reported once. Once the app has started, with what the module owns not ready (its compiled
    // value or placeholder shown), each such source fails when asked, as one whose call failed (LLP 1071 §7): the
    // resource keeps what it shows and `failed` is true. A mixed app starts anyway, app.ts answering the rest.
    "let unloaded = null;",
    `const load = () => import('./${rustHost.loader}')` + ".then(m => m.install(data, sources)).catch(e => { unloaded = `the Rust module did not load: ${e?.message ?? e}`; journal.push(`t=${clock.now} ${unloaded}`); }).finally(() => inflight.n--);",
    "const fail = () => { if (!unloaded) return; const ts = data.ts, owns = data.rustSources; data.answer = (source, ...a) => { if (!ts || owns.has(source)) throw new Error(unloaded); return ts(source, ...a); }; for (const f of data.q.splice(0)) f(); };",
    "inflight.n++;",
    `if (wait || ${mixed}) ${languages ? "{ const module = load(); go(() => { start(); module.then(fail); }, module); }" : "load().then(() => go(() => { start(); fail(); }));"} else go(() => { start(); requestAnimationFrame(() => setTimeout(() => load().then(fail))); });`,
  ] : [seamLazy ? `if (typeof document === 'object' && !document.querySelector('script[type="application/vnd.exact.checkpoint"]')) ${languages ? "go(start, loadSeam());" : "loadSeam().then(() => go(start));"} else go(start);` : 'go(start);']),
  // After the first render, which a font wait may defer (`containers()` reads the runtime's `globalThis.exact`).
  ...(containerHatches && !languages ? ["go(() => requestAnimationFrame(() => requestAnimationFrame(() => import('./hatches.js').then(m => m.containers()))));"] : []),
  // The chunks no head preloads run when a piece is first used, which may be offline. The entry prepares them as it
  // starts: a `modulepreload` each, not run, at low priority behind the sheet and the fonts its first render waits
  // for (asked for above). So none competes with the entry for the link, and one the first render needs is already
  // being fetched when it asks. A document that waited for the reader (no preload in its head) prepares them the same
  // way.
  // `prepareChunks`, below, writes their names here as Rolldown renders the entry.
  `for (const name of __EXACT_DEFERRED_CHUNKS__) document.head.append(Object.assign(document.createElement('link'), { rel: 'modulepreload', fetchPriority: 'low', href: new URL(name, import.meta.url).href }));`,
].join('\n'));
for (const f of ['agent.js', 'check.js', 'perf.js', 'seam.js', 'ts-seed.js', 'rust-data.js', 'rust-host.js', 'rust-link.js', 'canvas-capture.js', 'list.js', 'list-slack.js', 'list-text.js', 'served-keys.js', 'facts.js', 'output.js', 'store.js', 'fetches.js', 'modules.js', 'declared-values.js', 'permissions.js', 'sheets.js', 'samples.js', 'wakes.js', 'reach.js', 'devices.js', 'members.js', 'arrival.js', 'calls.js', 'update.js', 'spans.js', 'package-session.js', 'views.js', 'pictures.js', 'markdown.js', 'image-link.js', 'symbols-link.js', 'symbols.js', 'image-source.js', 'image-pass.js', 'motion.js', 'drag-target.js', 'transform.js', 'svg-transform.js', 'dataset.js', 'format.js', 'format-locale.js', 'hatches.js', 'arrange.js', 'reorder.js', 'flow.js', 'native.js', 'shared.js', 'store-reader.js', 'iframes.js', 'list-items.js', 'button-fill.js']) stageJs(f);
const checkpointSource = readFileSync(resolve(here, 'page-checkpoint.js'), 'utf8'), checkpointFaultImport = "import { checkpointFaults } from '../web/faults.js';", checkpointModule = 'const PAGE_MODULE = true;';
for (const [line, what] of [[checkpointFaultImport, 'imports checkpointFaults'], [checkpointModule, 'says whether the app has a page module']]) if (!checkpointSource.includes(line)) throw new Error(`page-checkpoint.js no longer ${what}`);
// A plan with no page module links no `replay` (page-checkpoint.js), which marks an early act's copy for one.
writeFileSync(resolve(gen, 'page-checkpoint.js'), localImports((production ? checkpointSource.replace(checkpointFaultImport, 'const checkpointFaults = () => [];') : checkpointSource).replace(checkpointModule, `const PAGE_MODULE = ${pageModules};`)));
// Code other than the compiled plan and Exact's own that writes inside #exact-root, where the page has any: it may
// write any element, so the page keeps all that the plan alone would leave out.
const otherWriter = pageModules ? 'its page module (modules/web/index.js), which hatches go through,'
  : launchWeb.length ? `its launch service ${launchWeb[0].name}`
  : Object.keys(moduleFlag.extensions).length ? `its native module ${Object.keys(moduleFlag.extensions)[0]}'s view` : null;
// The behaviours a flag says the plan cannot use (input.flag, navigation.flag; LLP 1047.002 D2.1, D4.2), which the page
// leaves out; `left-out.json` names them for the hourly check (conform-cut.mjs).
const unusedOf = flag => otherWriter ? [] : readFileSync(resolve(gen, flag), 'utf8').split('\n').filter(Boolean);
writeFileSync(resolve(gen, 'left-out.json'), JSON.stringify([...unusedOf('navigation.flag'), ...unusedOf('input.flag')]));
// The web host's own pieces the runtime loads (glue.mjs).
stageHostGlue(root, gen, unusedOf('input.flag'));
// The input piece imports the dialog glue for the wasm host; this page imports it where the plan has a dialog (main.js,
// above).
{
  const file = resolve(gen, 'input-glue.js'), lines = ['import "./prompt-glue.js";', 'import "./alert-message.js";'];
  const code = readFileSync(file, 'utf8');
  for (const line of lines) if (!code.includes(line)) throw new Error(`host/web/input-glue.js: build.mjs replaces a line it no longer has: ${line}`);
  writeFileSync(file, lines.reduce((text, line) => text.replace(line, ''), code));
}
// Keep navigation one runtime module and admission a separate lazy module on the JS target.
writeFileSync(resolve(gen, 'navigation.js'), await bundleHostModule(root, 'navigation.js', { grants: true, production, hrefBase: siteBase, unused: unusedOf('navigation.flag') }));

const [grantModule, networkModule] = await Promise.all([
  import('../web/grant-admission.js'),
  import('../web/navigation/network.js'),
]);
const networkNames = Object.keys(grantModule)
  .filter(name => name in networkModule && Object.is(grantModule[name], networkModule[name]));
const grantNames = Object.keys(grantModule).filter(name => !networkNames.includes(name));
writeFileSync(resolve(gen, 'grant-network.js'), await bundleHostModule(root, 'navigation/network.js', { production }));
// A production page whose every grant set is empty (no TypeScript grant, no Rust module, no native module, no page
// module, no declared source) admits nothing, and says so without the parser (LLP 1047.002 D3): each export of admission answers as it
// does for the empty set the compiler normalized (`admission-data.js` holds the same one), and the parser is not
// linked. A name admission exports that this table lacks fails the build, so a new check is answered here before a
// page ships without it. Development pages keep the parser (LLP 1047 D7).
// A source declared in Contract carries its origin as its grant (fetches.js, LLP 1162.001 D3).
const declared = plan.includes('from"./fetches.js"');
const admitsNothing = production && !tsGrantSet.error && tsGrantSet.entries.length === 0 && !rustLinked && !Object.keys(moduleFlag.extensions).length && !pageModules && !declared;
const fetchSelfGranted = [tsGrantSet, rustGrantSet].some(set => set.entries?.some(([, , grant]) => grant?.[0] === 'fetch-self'));
const netGranted = [tsGrantSet, rustGrantSet].some(set => (set.entries ?? []).some(([, , grant]) => /^(fetch|websocket)(-|$)/.test(grant?.[0] ?? '')));
const streams = !!captured?.facts.streams;
const fetchRefused = production && ts && !netGranted && !streams;
const emptyGrantAdmission = () => {
  const answers = {
    bundledAsset: bundledAsset.toString(), trimGrant: trimGrant.toString(), grantWords: grantWords.toString(), knownFolderPath: knownFolderPath.toString(),
    createGrantSet: '() => EMPTY', scopedGrantSet: '() => EMPTY', unionGrantSets: '() => EMPTY',
    grantError: '() => null', rawGrantText: "() => ''", hasGrant: '() => false',
    sameOriginRequest: 'request => request', fetchConnectSrc: '() => null', admitsFetchHop: '() => false', isSelfGrant: '() => false', selfWithoutPage: '() => false', admittingGrant: '() => null', admitsNetwork: '() => false', admitsSecret: '() => false', coversPath: '() => false',
    // Scoped to any source name, the empty set declares what it declares whole: nothing.
    sameGrantDeclaration: "(set, source) => typeof source === 'string'",
    // No grant admits a WebSocket stream, so no protocol is ever offered to one.
    socketProtocols: "(value) => { if (value === undefined) return []; throw new TypeError('exactProtocols: no grant admits a WebSocket stream'); }",
  };
  const missing = grantNames.filter(name => !(name in answers));
  if (missing.length) throw new Error(`host/web/grant-admission.js: admission exports ${missing.join(', ')}, which build.mjs's empty-set admission does not answer`);
  return ['// Generated: the grant admission of a page that admits nothing (LLP 1047.002 D3). Every set is the empty set the compiler normalized.',
    `const EMPTY = /* @__PURE__ */ Object.freeze({ ...${JSON.stringify(tsGrantSet)}, entries: /* @__PURE__ */ Object.freeze([]) });`,
    ...grantNames.map(name => `export const ${name} = ${answers[name]};`),
    ...(networkNames.length ? [`export { ${networkNames.join(', ')} } from './grant-network.js';`] : [])].join('\n');
};
// The agent adapter reads its own copies of the modules it shares with the
// entry: a module lives in one chunk, so what only the agent reads from
// navigation.js (the environment and page observations) or names.js
// (every slot's type) would otherwise ride in every page's entry module.
copyBytes(resolve(root, 'host/web/frame-messages.js'), resolve(gen, 'frame-messages.js'));
for (const f of ['navigation.js', 'names.js']) {
  copyBytes(resolve(gen, f), resolve(gen, 'agent-' + f));
  if (appFiles.has(f)) appFiles.add('agent-' + f);
}
writeFileSync(resolve(gen, 'agent.js'), localImports(readFileSync(resolve(gen, 'agent.js'), 'utf8').replace("from './names.js'", "from './agent-names.js'").replace("from './navigation.js'", "from './agent-navigation.js'")));
if (siteBase !== '/' && auth) throw new Error('host.web.base: auth callbacks currently require /; remove the base or use an app without auth.session, auth.apple or auth.google');
// A page whose modules never spell `exactStream` is built without the stream reader (LLP 1047.003 D5): its fetch
// refuses the option by name, and `opener` loads no chunk. An upload is a stream (`exactUploadProgress`, LLP 1016.000
// D10), so neither makes one: rt.js keeps its empty ledger and uploads.js is not linked (LLP 1047.002 D3).
const STREAM_REFUSAL = 'fetch() with exactStream: no module app.ts reaches spells exactStream, so this page was built without the stream reader; write exactStream by name where the options are made';
const refusalLine = 'export const STREAM_REFUSAL = null;', streamImport = "import('./ts-stream.js')";
const uploadsImport = "import { ledger, requestKey } from './uploads.js';";
// A production page whose sources hold no storage grant (the kinds ts-data.js `storageOf` admits) keeps its refusals
// alone: the adapters, the SQLite handles and the topics a write tells the app's other tabs are not linked (LLP
// 1047.002 D3).
const storageGrants = tsGrantSet.entries.some(([, , grant]) => ['fs-read', 'fs-write', 'sqlite-open'].includes(grant?.[0]));
const storageFlag = 'const STORAGE_GRANTED = true;';
const tsData = localImports(readFileSync(resolve(here, 'ts-data.js'), 'utf8'));
for (const line of [uploadsImport, storageFlag, streamImport]) if (!tsData.includes(line)) throw new Error(`host/web-js/ts-data.js: build.mjs replaces a line it no longer has: ${line}`);
if (ts) writeFileSync(resolve(gen, 'ts-data.js'), localImports((seamLazy ? "import './held-hooks.js';\n" : '') + tsData.replace("'__APP_TS__'", () => JSON.stringify(pageAppTs))
  .replace(uploadsImport, streams ? uploadsImport : "import { data as runtime } from './rt.js'; const ledger = runtime.uploads, requestKey = () => undefined;")
  .replace(streamImport, streams ? streamImport : 'Promise.reject(new Error("this page was built without the stream reader"))')
  .replace(storageFlag, production && !storageGrants ? 'const STORAGE_GRANTED = false;' : storageFlag)
  .replace('const appId = source.appId;', `const appId = ${JSON.stringify((await import('../../scripts/app.mjs')).readManifest(appDir, app).app.id)};`)
  .replace('__AUTH_IMPORT__', auth ? "import { install as signIn } from './auth.js';" : '')
  .replace('__AUTH_INSTALL__', auth ? `signIn(${JSON.stringify(grants)}, () => asking || authCall()?.name || '', authCall);` : '')
  .replace("'__FETCH_MODULE__'", JSON.stringify(fetchRefused ? './ts-fetch-refused.js' : './ts-fetch-live.js'))));
writeFileSync(resolve(gen, 'grant-admission.js'), admitsNothing ? emptyGrantAdmission() : await bundleHostModule(root, 'grant-admission.js', { production }));
// With nothing admitted no request leaves the page's origin, so the driver's faults (LLP 1103), which fail a request
// that would have gone out, have nothing to fail: `fetchWith` keeps its asset path and loses faults.js.
// Likewise the local network's reach and redirect gates (address-space.js, LLP 1133.036 D6), which check a tool's, a
// wake's or the device's request and pass the app's: with no module there is no origin but the app.
let admission = readFileSync(resolve(here, 'admission.js'), 'utf8');
// Bundled fetches use the document's asset base, including its generation,
// while the authored /assets/ path still qualifies without a network grant.
if (siteBase !== '/') admission = admission.replace('new URL(String(input), globalThis.location?.href)',
  `new URL(String(input).slice(1), globalThis.document?.baseURI ?? new URL(${JSON.stringify(siteBase)}, globalThis.location?.href))`);
const stubbed = [
  ["import { answeredFetch, countFault, countHoldTimeout, delayFixture, faultMessage, matchFault, matchHold, parkFetch } from '../web/faults.js';", "const matchFault = () => false, matchHold = () => false, parkFetch = () => {}, countFault = () => {}, countHoldTimeout = () => {}, delayFixture = () => {}, faultMessage = () => '', answeredFetch = () => null;"],
  ["import { redirectFor, reachRefusal, UNATTRIBUTED } from '../web/address-space.js';", "const redirectFor = (origin, redirect) => redirect, reachRefusal = () => null, UNATTRIBUTED = 'unattributed';"],
].reduce((text, [line, stub]) => {
  if (!admission.includes(line)) throw new Error(`host/web-js/admission.js: build.mjs replaces a line it no longer has: ${line}`);
  return admitsNothing ? text.replace(line, stub) : text;
}, admission);
writeFileSync(resolve(gen, 'admission.js'), localImports(stubbed));
// A production page whose sources hold no network grant binds their `fetch` to the app's own assets and the refusal by
// name (LLP 1047.002 D3): `fetchWith` admits an asset GET and refuses the rest for the empty network set, counted on its
// answer as any fetch is (`ordinary`), so ts-fetch.js's request paths (options, streams, uploads, bodies from files) are
// never linked. The realm it binds (the clock, the timers, the refused globals) stays with the module.
if (fetchRefused) writeFileSync(resolve(gen, 'ts-fetch-refused.js'), [
  '// Generated: `fetch` for sources with no network grant (LLP 1047.002 D3): the app\'s own assets, else the refusal by name.',
  "import { fetchWith } from './admission.js'; import { ordinary, owned, fetchReply, STREAM_REFUSAL, useFetch } from './ts-fetch.js'; import { tsGrantSet } from './admission-data.js';",
  `export const fetch = (input, init) => init?.exactStream !== undefined ? owned(Promise.reject(new TypeError(STREAM_REFUSAL))) : init?.exactStreamOpen !== undefined && init.exactStreamOpen !== false ? owned(Promise.reject(new TypeError(init.exactStreamOpen === true ? "exactStreamOpen reports an HTTP stream's response head on open: give exactStream too" : "exactStreamOpen is true or false"))) : fetchReply(ordinary(() => fetchWith(tsGrantSet, input, init))); useFetch(fetch);`, ''].join('\n'));
const tsFetch = readFileSync(resolve(here, 'ts-fetch.js'), 'utf8');
if (!tsFetch.includes(refusalLine)) throw new Error(`host/web-js/ts-fetch.js: build.mjs replaces a line it no longer has: ${refusalLine}`);
writeFileSync(resolve(gen, 'ts-fetch.js'), streams ? tsFetch : tsFetch.replace(refusalLine, `export const STREAM_REFUSAL = ${JSON.stringify(STREAM_REFUSAL)};`));
for (const f of ['ts-body-from.js', 'ts-fetch-live.js', 'ts-link.js', 'ts-load.js', 'ts-stream.js', 'ts-sqlite.js', 'auth.js', 'files.js', 'url.js', 'sounds.js', 'wakelock.js', 'drag.js', 'drag-html.js', 'drag-css.js', 'orientationlock.js', 'transport.js', 'clockin.js', 'midi.js']) stageJs(f);
// The server bundle a JavaScript render runs (render.mjs), one script per VM context.
let renderOrigin;
try { const u = new URL(manifest.app?.origin); if (['http:', 'https:'].includes(u.protocol)) renderOrigin = u.origin; } catch { /* No configured origin. */ }
writeFileSync(resolve(gen, 'main-server.js'), [
  ...(ts ? ["import './held-hooks.js';"] : []),
  `import app${rustLinked || declared ? `, { ${[rustLinked && 'sources', declared && 'prepareSources'].filter(Boolean).join(', ')} }` : ''} from './app.js';`,
  ...(soundTable ? [`import { install as sounds } from './sounds.js'; sounds(${soundTable});`] : []),
  // A drag's data is admitted before the page is written, as the browser entry admits it (drag.js).
  ...(drag ? [`import { install as drag } from './drag.js'; import { PropHooks as dragHooks, say as dragSay } from './rt.js'; drag({ PropHooks: dragHooks, say: dragSay, document: null, roles: ${dragRoles} });`] : []),
  "import { data, clock, inflight, Resources, Mutations, routeAt, Head, canSetStatus, resolvedLanguage, res, commit, refused, Hooks } from './rt.js'; import { answersAtWork, looseOut } from './held.js';",
  "import { types, sourceTypes, pages, viewportMedia, activation, markdownPaths } from './names.js';",
  "import { segmentOf } from './route-pattern.js';",
  ...(siteBase === '/' ? [] : ["import { appLocation } from './site.js';"]),
  ...(existsSync(resolve(gen, 'markdown.flag')) ? ["import { compileReaders } from './markdown.js';", 'globalThis.__markdown = () => compileReaders(markdownPaths, planResources.map(g => g.r));'] : []),
  "import { viewportFacts } from './facts.js';",
  "import { answers } from './checkpoint.js';",
  "import { markBars, routeTitle } from './navigation.js';",
  "import { markRoutes } from './document.js';",
  ...(ts ? ["import './ts-link.js';", "import { unfinishedIO } from './ts-fetch.js';"] : []),
  ...(rustHost.clock ? ["import './rust-link.js';"] : []),
  ...(rustLinked ? [`import { install } from './${rustHost.loader}';`] : []),
  ...rustAdmissionImports,
  // `exactTime` is a fact of the reader's device, which a render has not got: it answers as the runner does before a
  // host says the date (runner/src/time.rs, as the Rust renderer does), the unknown date in UTC, never the app's
  // source (LLP 1039 D1). The runtime answers the reader's when it adopts the page.
  ...(time ? [
    "import { resolvedLocale } from './rt.js'; import { timeFields } from './facts.js';",
    "data.reserved = { exactTime: (_, a, name) => timeFields(name, { epochAtZero: 0, utcOffset: 0, locale: 'en-US', timeZone: 'UTC', seed: 0, formatLocale: 'en-US', resolvedLocale: resolvedLocale() }) };",
  ] : []),
  // Two steps, so a server can send the page's head between them
  // (render.mjs): the app starts and names its route, then settles.
  `globalThis.__exactRenderOrigin = ${JSON.stringify(renderOrigin)}; globalThis.__exactPages = pages;`,
  'let t0, route, planResources;',
  'const prepare = async () => {',
  ...(ts ? [`  (await import('./ts-data.js')).install(data, ${JSON.stringify(rustSources)});`] : []),
  ...rustAdmission,
  ...(rustLinked ? ['  await install(data, sources, async p => __files(p));'] : []),
  ...(declared ? ['  prepareSources();'] : []),
  '};',
  // Enumeration asks only its source, through the resource executor, with no app boot (LLP 1048.000 D2).
  // Its answer is each value with its location, the value a path segment as `path(…)` makes it, or why the route's
  // pattern can't hold it.
  'globalThis.__pages = async (pattern, source, args, deadline) => {',
  '  const end = performance.now() + deadline;',
  '  await prepare();',
  // A parse that immediately asks again must meet the bound on every turn (host/render/src/pages.rs).
  '  const parse = data.parse;',
  '  if (parse) data.parse = (...args) => { if (performance.now() >= end) throw new Error("it didn\'t answer before the deadline"); return parse(...args); };',
  '  let listed;',
  '  if (commit(() => { listed = res("pages", source, () => args, undefined, undefined, "[s", []); listed(); }, "pages") === false) throw refused();',
  '  const r = listed.r;',
  '  while (r.settled === undefined && !r.failed) {',
  '    if (performance.now() >= end) throw new Error("it didn\'t answer before the deadline");',
  '    if (r.ticket?.refused || r.ticket?.call?.refused || r.ticket?.ctl?.refused) throw new Error(String(r.ticket.refused ?? r.ticket.call?.refused ?? r.ticket.ctl?.refused));',
  '    await new Promise(resolve => setTimeout(resolve, 1));',
  '  }',
  '  if (r.failed) throw new Error(r.error);',
  "  return r.value.map(value => { try { return { value, location: pattern.split('/').map(s => s[0] === ':' ? segmentOf(value) : s).join('/') }; } catch (error) { return { value, error: error?.message ?? String(error) }; } });",
  '};',
  'globalThis.__start = async () => {',
  '  t0 = performance.now();',
  '  await prepare();',
  // Types and Markdown paths index the declared resources. Resources holds list members instead of their aggregate.
  '  planResources = app()[2];',
  siteBase === '/' ? '  route = routeAt(location.pathname + location.search);' : '  route = routeAt(appLocation(location.pathname + location.search));',
  '  const [render, activate] = pages[route] ?? ["build", "inferred"];',
  // `language`: the resolved table's `lang` and `dir`, which the page's head carries (render.mjs `headOf`).
  '  return { activate: ["idle", "interaction", "never"].includes(activate) ? activate : "inferred", policy: render, notfound: !!pages[route]?.[2], readsViewport: activation.viewport, readsInput: activation.input, canSetStatus: canSetStatus(), language: resolvedLanguage() };',
  '};',
  // A render waits for work in flight, as the render host settles (host/render/src/lib.rs `settle`, LLP 1048.000 D9):
  // requests and streams before their first message (`inflight`), a source not ready yet, an answer's I/O and timers
  // (`answersAtWork`), a fetch tied to no answer. An answer waiting on nothing the render runs stays pending. A page
  // that can declare a status also waits for work a let-go answer or one past its answer still has out.
  'globalThis.__render = async (deadline, waitStatus = true) => {',
  '  const end = t0 + deadline;',
  `  const unfinished = () => answersAtWork(true)${ts ? ' || unfinishedIO()' : ''};`,
  // A stream or long poll holds the page until its first message, as on the render host (runner.rs `in_flight`): a long
  // poll's reply that carries none (a 204, a 503 to wait out) takes it out of `inflight`, for clocks, but not here.
  // A stream refused storage or visitor credentials started no request, and holds nothing.
  '  const unmessaged = t => !!t && (!!t.stream || !!t.req?.stream) && !t.messages && !t.closed && !t.refused && !t.ctl?.refused;',
  '  const outstanding = () => inflight.n > 0 || Resources.some(r => r.waiting || (r.pending() && unmessaged(r.ticket))) || answersAtWork() || looseOut() || (waitStatus && unfinished());',
  '  do await new Promise(r => setTimeout(r, 1)); while (outstanding() && performance.now() < end);',
  '  markBars(document.getElementById("exact-root")); // the bars the glue marks, so their symbols are the size they will be',
  '  markRoutes(document.getElementById("exact-root")); Hooks.documentScroll?.mark(); // a hidden route\'s page scroller is off the page',
  '  const hero = document.heroPreload(); // before the root is written: it marks the hero <img>',
  '  return { root: document.rootHTML(resolvedLanguage()?.[1]), hero, title: Head.headTitle ?? routeTitle(document.getElementById("exact-root")), description: Head.headDescription, image: Head.headImage, canonical: Head.headCanonical, robots: Head.headRobots, themeColor: Head.headThemeColor,',
  // The manifest's origin, against which a crawler's URLs are made absolute (page.rs `page_head`).
  `    origin: ${JSON.stringify(manifest.app?.origin ?? null)}, status: Head.headStatus ?? null, time: clock.now, ...answers(planResources, types[2], sourceTypes),`,
  // Each resource whose source failed, with its message: the server's log names it (render.mjs), as the page cannot.
  '    failed: Resources.filter(r => r.failed).map(r => `${r.name}: ${r.error}`),',
  // Each pending resource deferred to the reader's device, by its request or call, for the log.
  '    refused: Resources.filter(r => r.pending() && (r.ticket?.refused || (r.ticket?.call ?? r.ticket?.ctl)?.refused)).map(r => [r.name, r.ticket.refused ?? (r.ticket.call ?? r.ticket.ctl).refused]),',
  // `continuing`: work that outlives the render, whatever it waited for (a page with no status does not wait for an
  // answered source's I/O): the client asks every answer again (render.mjs `revalidate`). The answers the client asks
  // again one at a time are in `answers`' `open` (checkpoint.js).
  '    pending: Resources.filter(r => r.pending()).map(r => r.name), outstanding: outstanding(), continuing: outstanding() || unfinished(), scrollDocument: document.documentElement.hasAttribute("data-scrolldocument"), render: performance.now() - t0,',
  // What an inferred activation reads (LLP 1048.007 D1): what is still due, the sources read, the viewport's comparisons as the render saw them.
  '    due: clock.timers.length > 0 || Mutations.some(m => m.due < Infinity || m.next < Infinity), activation, zoned: !!globalThis.__exactZone,',
  // Only a TypeScript source is held to no clock and no Math.random (ts-fetch.js): a Rust module's page is never kept.
  `    rust: ${rustLinked},`,
  '    wake: viewportMedia.map(([query, holds]) => [query, holds(viewportFacts())]) };',
  '};',
].join('\n'));
copyBytes(resolve(here, 'checkpoint.js'), resolve(gen, 'checkpoint.js'));
// A release admits no agent mode (LLP 1069.007 D2): every read of `?agent` is
// guarded by an AGENT_ADMITTED its file declares, written false here, as
// host/web/build.mjs gates the wasm host's. Lazy host modules pass through the
// same gate. Every file but the app's (`appFiles`) is held to it, the entries
// this build writes among them: the app's lookups of its own `agent` read no
// query.
if (production) for (const f of readdirSync(gen).filter(f => f.endsWith('.js'))) {
  const code = readFileSync(resolve(gen, f), 'utf8');
  writeFileSync(resolve(gen, f), gateAgent(code, f, { host: !appFiles.has(f) }));
}
// Development apps share the dev server's origin, so the app directory's digest keys their storage (LLP 1116.004 D8).
if (!production) for (const f of readdirSync(gen).filter(f => f.endsWith('.js'))) {
  const code = readFileSync(resolve(gen, f), 'utf8'), scoped = developmentStore(code, realpathSync(appDir), selected.variant?.name);
  if (scoped !== code) writeFileSync(resolve(gen, f), scoped);
}
// A build that renders nothing (the dev loop's) makes no server bundle. Pages render with the app's native render
// entry where it has one (`<app>-render`, in an authored crate), else under Bun (LLP 1153 D3.5).
const renderBin = `${app}-render`;
const renderAt = webRendererHost(appDir, renderBin);
const how = opt('--render') ?? (renderAt ? 'rust' : 'js');
if (siteBase !== '/' && how === 'rust') throw new Error('host.web.base: the Rust renderer requires /; use --render js or --render none');
// Inject only into the app's module graph (the capture, under gen), never the copied host runtime. Oxc resolves
// lexical bindings, so an authored local `fetch` stays local.
const generatedRoots = [gen, realpathSync(gen)];
const inside = (path, root) => { const child = relative(root, path); return child === '' || !isAbsolute(child) && child !== '..' && !child.startsWith('..' + sep); };
const ownGeneratedModule = id => isAbsolute(id) && !inside(id, tsStage) && generatedRoots.some(root => inside(id, root));
// Both bundles lower `async` so an answer's context survives its awaits (`asyncContext`, LLP 1133.002 D14). Rolldown supplies
// every helper the lowering emits. A native module's web implementation is the page's, as an app's own page module is.
const implementationRoots = [...webImplementations(appDir, moduleFlag.extensions).values()].map(at => dirname(realpathSync(at)));
const scopedModule = (code, id) => {
  if (!ts || !isAbsolute(id) || !/\.[cm]?[jt]sx?$/.test(id)) return null;
  if (ownGeneratedModule(id)) return null;
  if (implementationRoots.some(root => inside(id, root) || inside(realpathSync(id), root))) return null;
  // And ts-fetch.js's bindings: the clock and Math.random refused by name (LLP 1027.000 D3), an answer's own timers
  // (D1) with every other timer refused, the scheduler's yield (LLP 1141.001 D10), the browser's own I/O refused,
  // as the wasm target's realm refuses it, and code from a string, which throws as on Hermes (`eval`, which no
  // import may bind, is imported under a fresh name below).
  const bound = ['fetch', 'Date', 'Math', 'Intl', 'setTimeout', 'setInterval', 'requestAnimationFrame', 'requestIdleCallback',
    'clearTimeout', 'clearInterval', 'cancelAnimationFrame', 'cancelIdleCallback', 'performance', 'scheduler', 'process', 'crypto', 'AbortSignal',
    'Function', 'Promise', 'queueMicrotask', 'Response', 'exactHost', 'exactProcess'];
  // The DOM, unshimmed Node globals, and absent I/O constructors match Hermes (LLP 1195.000 D1.3, D1.4).
  const absent = ['window', 'self', 'frames', 'parent', 'top', 'opener', 'document', 'navigator', 'location', 'history', 'localStorage', 'sessionStorage',
    'indexedDB', 'HTMLElement', 'Element', 'getComputedStyle', 'customElements', 'alert', 'Buffer', 'global', 'XMLHttpRequest', 'WebSocket', 'EventSource'];
  // The stage's normalized configuration, never one found beside the file: a
  // mount's own `tsconfig.json` may extend a file outside the mount.
  const transformed = transformSync(id, code, { tsconfig: resolve(tsStage, '__exact_tsconfig.json'),
    ...lowered, helpers: { mode: 'Runtime' } });
  if (transformed.errors.length) throw new Error(transformed.errors.map(e => e.message).join('\n'));
  // Choose the alias after JSX lowering, which turns tags and pragma references into identifiers.
  const names = new Set();
  new Visitor({ Identifier: node => names.add(node.name) }).visit(parseSync(id, transformed.code).program);
  let evalName = '__exact_eval';
  for (let suffix = 1; names.has(evalName); suffix++) evalName = `__exact_eval${suffix}`;
  // `define` makes a free `eval` (`eval(…)`, `(0, eval)(…)`) this fresh name, which inject imports as ts-fetch.js's
  // stand-in: an import, so a parameter or local named `globalThis` cannot stand between. Rolldown's type comment says
  // define runs after inject; in one transform as here (rolldown 1.2.9), inject still imports the name define wrote.
  // Pinned by host/web-js/build.test.mjs "a page rendered at build runs no code from a string…".
  const result = transformSync(id, transformed.code, { tsconfig: false, define: { eval: evalName, 'import.meta.exactPageAdmits': 'undefined' }, inject: { ...Object.fromEntries(bound.map(name => [name, [resolve(gen, name === 'fetch' && fetchRefused ? 'ts-fetch-refused.js' : 'ts-fetch.js'), name]])),
    ...Object.fromEntries(absent.map(name => [name, [resolve(gen, 'ts-fetch.js'), 'absent']])),
    [evalName]: [resolve(gen, 'ts-fetch.js'), 'eval'], globalThis: [resolve(gen, 'ts-fetch.js'), 'appGlobal'] } });
  if (result.errors.length) throw new Error(result.errors.map(e => e.message).join('\n'));
  return result.code;
};
// Both bundles take app.ts and its packages from the checked capture alone.
const replay = ts ? (await import(resolve(root, 'js/bake/src/typescript.mjs'))).replayCaptured(tsStage,
  generatedRoots.flatMap(root => ['ts-fetch.js', fetchRefused ? 'ts-fetch-refused.js' : 'ts-fetch-live.js'].map(name => resolve(root, name)))) : null;
// Optional hooks keep their static accesses for tree-shaking. Only generated glue suppresses their missing-export warnings.
const optionalHookWarning = (id, message) => generatedRoots.some(root => id === resolve(root, 'ts-data.js'))
  && /Import ["`](?:kept|overlay|tools)["`] will always be undefined because there is no matching export/.test(message);
const { rolldown, RolldownMagicString } = await import('rolldown');
const scopedPlugins = () => [...(replay ? [replay.rolldown] : []),
  { name: 'exact-mounts', resolveId: (source, importer) => mounted(source, importer), load: production ? productionManifestImports(appDir) : undefined },
  // Under an `--out` inside the app, the nearest package.json to Exact's modules is the app's, whose `"sideEffects": false`
  // would drop each one a bundle imports only to run (ts-link.js). A hook's `true` has Rolldown read the module's own
  // statements whatever a package says; `treeshake.moduleSideEffects` would also hold one imported and unused (faults.js).
  { name: 'exact-own-effects', transform: (_code, id) => ownGeneratedModule(id) ? { moduleSideEffects: true } : null },
  { name: 'source-grants', transform: scopedModule }, asyncContext()];
const onLog = (level, log) => {
  if (level === 'warn' && log.code === 'IMPORT_IS_UNDEFINED' && optionalHookWarning(log.id, log.message)) return;
  console.error(log.message);
};
// The renderer uses vm.Script, which cannot parse import.meta. Inline dynamic imports into its single script.
const markdownReaders = existsSync(resolve(gen, 'markdown.flag'));
// What this build is, for exactDelivery(): the version the build names, and whether it is a production one (`--production`).
const version = { version: process.env.EXACT_VERSION ?? '', buildNumber: process.env.EXACT_BUILD_NUMBER ?? '', production };
const { choosesScheme, commitTraps = false } = await import(pathToFileURL(resolve(gen, 'names.js')).href);
const versionDefines = { 'globalThis.__exactFetchSelf': String(fetchSelfGranted), 'globalThis.__exactVersion': JSON.stringify(version.version), 'globalThis.__exactBuildNumber': JSON.stringify(version.buildNumber), 'globalThis.__exactProduction': JSON.stringify(version.production), 'globalThis.__exactCommitTraps': String(commitTraps) };
const literalModuleURLs = code => [...code.matchAll(/new\s+URL\(\s*['"]([^'":/#][^'"]*)['"]\s*,\s*import\.meta\.url\s*\)/g)].map(match => match[1]);
const moduleImports = code => new Bun.Transpiler({ loader: 'js' }).scanImports(code).map(entry => entry.path).filter(path => path.startsWith('.'));
const publicDependency = (from, specifier) => posix.resolve('/', posix.dirname(from), specifier).slice(1);
// The files the build copies for `roots` and their imports: each one's name, the bytes it is written with, and the
// names it gives other files. A dependency with no source here is one the build writes itself (checked when written).
async function lazyModules(roots, omit = []) {
  const { webHostFiles } = await import('../../scripts/app.mjs');
  // These modules were built for this JS runtime and have already passed its
  // production gate. The wasm inventory belongs to a different build.
  const inventory = { ...webHostFiles(),
    'navigation.js': resolve(gen, 'navigation.js'), 'grant-admission.js': resolve(gen, 'grant-admission.js'), 'grant-network.js': resolve(gen, 'grant-network.js'),
    ...(hasGpuArtifacts ? { 'gpu-glue.js': resolve(gen, 'gpu-glue.js'), ...(declaredGpu.length ? { 'gpu-modules.js': resolve(gen, 'gpu-modules.js') } : {}) } : {}),
  }, queue = roots.map(name => ({ name, source: inventory[name] })), planned = new Map();
  while (queue.length) {
    const { name, source } = queue.shift();
    if (planned.has(name)) continue;
    if (!source) { planned.set(name, { bytes: null, names: [] }); continue; }
    const from = resolve(root, source), code = name.endsWith('.js') || name.endsWith('.mjs') ? readFileSync(from, 'utf8') : null;
    // The adapters' own storage-environment.js names the app's development store, as the page's chunk does (above).
    // A package's file is no host file (`host: false`): the gate holds Exact's own code
    const bytes = code == null ? readFileSync(from) : within(from, gen) ? code
      : production ? gateAgent(code, name, { host: !relative(root, from).split(sep).includes('node_modules') }) : developmentStore(code, realpathSync(appDir), selected.variant?.name);
    const names = [];
    if (code != null) for (const specifier of [...moduleImports(code), ...literalModuleURLs(code)]) {
      const dependency = publicDependency(name, specifier);
      if (omit.includes(dependency)) continue;
      if (dependency.startsWith('..')) throw new Error(`${name}: lazy dependency leaves the build root: ${specifier}`);
      const sibling = resolve(dirname(from), specifier);
      names.push(dependency);
      queue.push({ name: dependency, source: inventory[dependency] ?? (existsSync(sibling) ? sibling : null) });
    }
    planned.set(name, { bytes, names });
  }
  return planned;
}
// Write `planned` (lazyModules), each file under its content name if it has one.
function writeLazyModules(planned) {
  for (const [name, { bytes }] of planned) {
    if (bytes == null) {
      if (!existsSync(resolve(out, name))) throw new Error(`lazy module dependency ${name} has no build source`);
      continue;
    }
    const to = resolve(out, contentFiles[name] ?? name);
    mkdirSync(dirname(to), { recursive: true }); writeFileSync(to, bytes);
  }
}

// The web host's own picker and storage adapters beside the page, fetched on
// first use (files.js; a source's `storage`, ts-data.js and rust-data.js; an
// `app:/` image's file, symbols.js, or media element's, media.js; a module
// implementation's files, modules.js; a module view's `app:/` file, native.js):
// what host/web/build.mjs ships.
const extensionFiles = Object.keys(moduleFlag.extensions).length > 0;
const storageLazy = files || moduleStorage || extensionFiles || pageModules || storageGrants ? await lazyModules(
  [resolve(gen, 'symbols.js'), files && resolve(gen, 'files.js'), (moduleStorage || storageGrants) && resolve(gen, 'admission.js'), storageGrants && resolve(gen, 'ts-data.js'),
    extensionFiles && resolve(gen, 'modules.js'), (pageModules || extensionFiles) && resolve(gen, 'native.js')].filter(Boolean)
    .flatMap(seed => literalModuleURLs(readFileSync(seed, 'utf8'))).map(specifier => specifier.replace(/^\.\//, ''))) : null;
// gpu-glue.js names itself (its timing filter) and the GPU files it loads by names it makes: none of them is renamed.
if (hasGpuArtifacts) {
  writeFileSync(resolve(gen, 'gpu-glue.js'), await bundleHostModule(root, 'gpu-glue.js', { production }));
  if (declaredGpu.length) writeFileSync(resolve(gen, 'gpu-modules.js'), await bundleHostModule(root, 'gpu-modules.js', { production }));
}
const gpuLazy = hasGpuArtifacts ? await lazyModules(['gpu-glue.js', ...(declaredGpu.length ? ['gpu-modules.js'] : [])],
  manifest.game?.render?.workers === true ? [] : ['gpu-jobs.js']) : null;
const copiedNames = new Set([...storageLazy?.values() ?? [], ...gpuLazy?.values() ?? []].flatMap(file => file.names));
// The leaf modules the plan uses, built at once: Markdown's pieces, the
// motion engine (host/web-js/motion), the Markdown editor's rules
// (exact-markdown-editor) and the exclusions walker (exact-textflow's
// `textflow-web`), each beside its chunk.
const leafFiles = await Promise.all(leaves.map(async ([, build, name]) => [name, readFileSync(await build())])).catch(rustMissing);
// The rest of the build's own files named by their content, before the code that names them is bundled, so that each
// chunk's name covers the names it holds. A file a copied file names keeps its name.
for (const name of ['style.css', ...services.map(([name]) => name)]) {
  if (copiedNames.has(name)) throw new Error(`host/web-js/build.mjs: a copied file names ${name}, which main.js names by its content`);
}
const named = (name, bytes) => copiedNames.has(name) ? name : contentFiles[name] = contentName(name, bytes);
const audioSession = manifest.audio_session ? [['audio-session.js', hostCopy('host/web/audio-session.js')]] : [];
const bindPlan = rust ? readFileSync(resolve(gen, 'app.bind.plan')) : null;
if (bindPlan && bindPlan.length + 9 > (16 << 20)) throw new Error(`app.bind.plan is ${bindPlan.length} bytes, exceeding the 16 MiB Rust logic ABI bind limit`);
for (const [name, bytes] of [
  ...leafFiles,
  // The module binds with the plan's source declarations, not UI tables or baked answers.
  ...(bindPlan ? [['app.bind.plan', bindPlan]] : []),
  ...audioSession,
  // Launch modules' web services, which marks.js imports after startup.
  ...services,
]) {
  const to = resolve(out, named(name, bytes));
  mkdirSync(dirname(to), { recursive: true });
  writeFileSync(to, bytes);
}
// The copies, which writeLazyModules writes below under the names given here.
for (const [name, { bytes }] of storageLazy ?? []) if (bytes != null) named(name, bytes);
// Exact's own modules, where the bundles rewrite a quoted old name: not the app's TypeScript or the compiled contract,
// whose strings are the author's.
const exactModule = id => generatedRoots.some(root => inside(id, root) && id !== resolve(root, 'app.js')) && !inside(id, tsStage);
// The sheet (LLP 1047.003 D1): the whole sheet's rules but those that need, inside `#exact-root`, a tag or an
// attribute that neither the compiled plan nor Exact's code the page runs writes (page-style.mjs `absent`,
// writers.mjs). That code is Exact's modules that Rolldown puts in either bundle, read as staged (the app's
// TypeScript reaches no DOM: `scopedModule`), the files copied beside the page, and the development inspector the dev
// loop serves beside it, read in every build. A page with an `otherWriter` keeps every rule, and the build says so.
const shipped = [];
let rules = analyze(base + css), sheet = base + css, unused = new Set();
function cutSheet(chunks) {
  if (otherWriter) console.log(`style.css keeps every rule (${(Buffer.byteLength(sheet) / 1024).toFixed(1)} KB): ${otherWriter} may write any element inside #exact-root (LLP 1047.003 D1)`);
  else {
    const modules = [...new Set([...shipped, ...chunks].flatMap(chunk => Object.keys(chunk.modules)))].filter(exactModule);
    const copied = [...storageLazy ?? [], ...gpuLazy ?? []].map(([name, { bytes }]) => [name, bytes]).concat(leafFiles, audioSession)
      .filter(([name, bytes]) => name.endsWith('.js') && bytes != null).map(([name, bytes]) => [name, String(bytes)]);
    const inspector = ['inspect-dev.js', readFileSync(resolve(root, 'host/web-js/inspect-dev.js'), 'utf8')];
    unused = absent(rules, writers(plan, [...modules.map(id => [relative(gen, id), readFileSync(id, 'utf8')]), ...copied, inspector]).writes);
    rules = planRules(rules, unused);
    sheet = written(rules);
  }
  return contentFiles['style.css'] = contentName('style.css', sheet);
}
if (how !== 'none' || markdownReaders) {
  const b = await rolldown({ ...bundleOptions, input: resolve(gen, 'main-server.js'), tsconfig: ts ? resolve(tsStage, '__exact_tsconfig.json') : false,
    transform: { ...bundleOptions.transform, define: { ...bundleOptions.transform.define, ...versionDefines, 'globalThis.__exactRender': 'true', 'import.meta.exactPageAdmits': 'globalThis.fetch.admitsPageOrigin', 'import.meta.url': JSON.stringify(pathToFileURL(resolve(out, 'app.js')).href) } },
    plugins: [...scopedPlugins(), contentNames(contentFiles, exactModule)], logLevel: 'warn', onLog });
  try { shipped.push(...(await b.write({ file: resolve(gen, 'server.js'), format: 'iife', codeSplitting: false })).output.filter(file => file.type === 'chunk')); }
  finally { await b.close(); }
}
if (languages) {
  writeFileSync(resolve(gen, 'app.js'), languages.page);
  appendFileSync(resolve(gen, 'strings.js'), '\nexport { LocaleSlot };\n');
  appendFileSync(resolve(gen, 'mount.js'), '\nexport { adoptAll };\n');
}
// The page's module and its chunks: Rolldown, the repo's app bundler, whose
// minifier leaves the entry 6–10% smaller than Bun's after brotli (RealWorld
// 25.8 → 23.6 KB, the feed bench's 30.9 → 27.9, the grid's 19.3 → 18.1),
// bytes a page downloads before its runtime is up.
const preloadModules = [];
let seamChunk = null, storeKeyChunk = null, symbolsChunk = null;
// What a page preloads from its head: the entry and the chunks it imports statically, which run as it starts.
const eagerChunks = (entry, imports) => {
  const eager = [];
  for (const queue = [entry]; queue.length;) {
    const name = queue.pop();
    if (eager.includes(name) || !imports(name)) continue;
    eager.push(name);
    queue.push(...imports(name));
  }
  return eager;
};
// The chunks the entry prepares as it starts (main.js, above): every chunk its head does not preload. Their names, and
// the sheet's, are written into the entry as Rolldown renders it, before it is minified and named, so the entry's
// bytes, and any name made from them, cover them. Rolldown has rendered every chunk's modules by then.
const prepareChunks = { name: 'exact-prepare-chunks', renderChunk(code, chunk, _options, meta) {
  if (!chunk.isEntry) return null;
  const eager = eagerChunks(chunk.fileName, name => meta.chunks[name]?.imports);
  const deferred = Object.keys(meta.chunks).filter(name => !eager.includes(name)).sort();
  const edits = new RolldownMagicString(code), sheetName = cutSheet(Object.values(meta.chunks)); // cut either way; named only by a rendered page's entry
  for (const [place, value] of [['__EXACT_DEFERRED_CHUNKS__', JSON.stringify(deferred)], ...(documents ? [['__EXACT_SHEET__', sheetName]] : [])]) {
    const at = code.indexOf(place);
    if (at < 0 || code.indexOf(place, at + place.length) >= 0) throw new Error(`host/web-js/build.mjs: the entry has no one place for ${place}`);
    edits.overwrite(at, at + place.length, value);
  }
  return sizes ? { code: edits.toString(), map: edits.generateMap({ source: chunk.fileName, hires: 'boundary', includeContent: false }).toString() } : edits.toString();
} };
{
  const b = await rolldown({ ...bundleOptions, input: resolve(gen, 'main.js'), tsconfig: ts ? resolve(tsStage, '__exact_tsconfig.json') : false, transform: { ...bundleOptions.transform, define: { ...bundleOptions.transform.define, ...versionDefines, 'import.meta.exactPageAdmits': 'undefined', 'globalThis.__exactRender': 'false' } },
    plugins: [...scopedPlugins(), contentNames(contentFiles, exactModule), prepareChunks, ...(args.includes('--inline') ? [inlineScript()] : [])], logLevel: 'warn', onLog });
  // In a development reload build, put the TypeScript data module and every
  // helper it imports in one chunk the page really loads. Its emitted bytes,
  // rather than watcher filenames or source mtimes, are the logic revision.
  const fromData = (id, getModuleInfo, seen = new Set()) => {
    if (id === pageAppTs) return true;
    if (seen.has(id)) return false;
    seen.add(id);
    return (getModuleInfo(id)?.importers ?? []).some(parent => fromData(parent, getModuleInfo, seen));
  };
  // The entry leads with V8's explicit compile hint (LLP 1071 §7, generated code at scale): Chrome compiles every
  // function in it eagerly, and a module it fetches (not `--inline`'s) as it streams in, on a background thread, not
  // each on the main thread at its first call, as a large app's mount calls most of them (the Bluesky clone's release
  // page: runtime up at 1.7–1.9 s, 0.5 s with it; ~23 MB more heap). Other browsers read a comment.
  const built = await b.write({ dir: out, format: 'esm', minify: true,
    ...(sizes ? { sourcemap: 'hidden', sourcemapExcludeSources: true, plugins: [{ name: 'exact-launch-sizes', generateBundle(_, bundle) {
      for (const chunk of Object.values(bundle)) if (chunk.type === 'chunk') {
        if (chunk.isEntry) console.log(entrySizeReport(chunk, out));
        delete bundle[chunk.sourcemapFileName];
      }
    } }] } : {}), comments: false, entryFileNames: 'app-[hash].js', chunkFileNames: '[name]-[hash].js',
    // The seam's chunk too (LLP 1047.003 D6): a page loads it to answer at once.
    postBanner: (chunk) => chunk.isEntry || chunk.moduleIds.includes(resolve(gen, 'ts-data.js')) ? '//# allFunctionsCalledOnLoad' : undefined,
    // An `--inline` build is one bundle: its page holds the entry, so a chunk that imported the entry's file would run
    // the app a second time. A development reload's logic revision is then the whole entry's bytes.
    ...(args.includes('--inline') ? { codeSplitting: false } : devReload && ts ? { manualChunks: (id, { getModuleInfo }) => fromData(id, getModuleInfo) ? 'dev-data' : undefined } : {}) });
  if (devReload && ts) for (const chunk of built.output.filter(file => file.type === 'chunk' && Object.keys(file.modules).includes(pageAppTs))) {
    devLogic.push(['typescript', createHash('sha256').update(readFileSync(resolve(out, chunk.fileName))).digest('hex')]);
  }
  const chunks = new Map(built.output.filter(file => file.type === 'chunk').map(file => [file.fileName, file]));
  const entry = built.output.find(file => file.type === 'chunk' && file.isEntry);
  preloadModules.push(...eagerChunks(entry.fileName, name => chunks.get(name)?.imports));
  // The shell, which cannot paint before the seam answers, preloads it too, marked so a page made from the shell does not (LLP 1047.003 D6,
  // page.rs `ASKS`), and symbols.js alike, fetched for a source that names a symbol and run when one does (`symbolsFirst`). The store's key is in a chunk of its own, which a file grant's head names.
  [seamChunk, storeKeyChunk, symbolsChunk] = ['ts-data.js', 'storage-environment.js', 'symbols.js'].map(f => built.output.find(file => file.type === 'chunk' && !file.isEntry && file.moduleIds.includes(resolve(gen, f)))?.fileName ?? null);
  // The entry under the name it had, and each chunk, which had no other, under its own.
  for (const name of chunks.keys()) contentFiles[name === entry.fileName ? 'app.js' : name] = name;
  // The entry's bytes by source module, as Rolldown rendered them before minification (shares, not a ledger), for
  // `scripts/metrics.mjs --web-bytes` (LLP 1047.002 D5): what of the runtime an app's plan reached.
  const moduleName = (id) => { const name = relative(gen, id); return name.startsWith('..') ? basename(id) : name; };
  writeFileSync(resolve(gen, 'modules.json'), JSON.stringify(Object.fromEntries(Object.entries(entry.modules).map(([id, m]) => [moduleName(id), m.renderedLength]).filter(([, n]) => n > 0).sort((a, b) => b[1] - a[1]))));
  // Compress each tree-shaken module alone for attribution (LLP 1172.011 E1). These shares do not add up to a chunk:
  // its minifier and compressor also share names and strings across modules.
  if (production) {
    const moduleBytes = {};
    for (const chunk of built.output.filter(file => file.type === 'chunk')) {
      moduleBytes[chunk.fileName] = Object.fromEntries(Object.entries(chunk.modules).filter(([, m]) => m.renderedLength > 0).map(([id, m]) => {
        const code = Buffer.from(transformSync('module.js', m.code, { minify: true }).code);
        return [moduleName(id), brotliCompressSync(code, { params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: code.length } }).length];
      }));
    }
    writeFileSync(resolve(gen, 'module-bytes.json'), JSON.stringify(moduleBytes));
  }
  await b.close();
}

// The host bootstrap can restore appearance while the app module waits for activation.
const schemeKey = (releasePrefix ?? developmentStatePrefix(appDigest(realpathSync(appDir)))) + '#scheme';
const schemeMeta = schemeHead(choosesScheme ? schemeKey : null, { development: !production });
// A development build admits agent mode (LLP 1069.007 D2) and says so before the title, which both renderers keep: the capture script, the same
// text in every build, starts a page that waits for the reader under `?agent` only then, and connects the page module the head names (`exact-native`).
const agentMeta = production ? '' : '<meta name="exact-agent" content="admitted">\n';
const attr = (t) => String(t).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
// The manifest's favicons and Apple touch icon, else the shell's default favicon (LLP 1163 D7).
const icon = rewriteHtmlHrefAssets(webIconLinks(manifest, appDir, shell.match(/<link rel="icon"[^>]*>/)[0]), assets);
const viewport = existsSync(resolve(gen, 'viewport.txt')) ? readFileSync(resolve(gen, 'viewport.txt'), 'utf8') : 'width=device-width, initial-scale=1';
// Declared fonts: a preload each, from the head (LLP 1019; the faces are `faces`, above).
const fonts = existsSync(resolve(gen, 'preloads.html')) ? rewriteHtmlHrefAssets(readFileSync(resolve(gen, 'preloads.html'), 'utf8'), assets) : '';
// modulepreload fills the document's module map without evaluating the pieces that import() activates later, even when
// HTTP caching is disabled. A page with a file grant preloads what its first read loads (ts-data.js `files`).
const storagePreloads = tsGrantSet.entries.some(([, , grant]) => ['fs-read', 'fs-write'].includes(grant?.[0])) ? [storeKeyChunk, ...['storage-fs.js', 'storage-environment.js', 'grant-admission.js'].map(f => contentFiles[f] ?? f)].filter(f => f && f !== seamChunk && !preloadModules.includes(f)) : [];
const splash = launchSplash(manifest, appDir, out, contentFiles), preloads = fonts + splash.preloads + [...preloadModules.filter(f => !args.includes('--inline') || f !== contentFiles['app.js']), ...storagePreloads].map(f => `<link rel="modulepreload" href="./${f}">\n`).join('') + [seamChunk, symbolsFirst && symbolsChunk].filter(Boolean).map(f => `<link rel="modulepreload" href="./${f}" data-exact-asks>\n`).join('');
// A rendered page carries only the rules its document can match (page-style.mjs, LLP 1048.007 D4); the runtime adds
// the sheet before its first render (main.js). A renderer reads each rule's first three fields (page.rs); the cut's
// tokens are for the checks that no element inside the root has one (conform.mjs, document-checkpoints.test.mjs).
writeFileSync(resolve(out, contentFiles['style.css']), sheet);
writeFileSync(resolve(gen, 'page-style.json'), JSON.stringify(rules.map(rule => rule.slice(0, 3))));
writeFileSync(resolve(gen, 'sheet-cut.json'), JSON.stringify([...unused].sort()));
// The app's part of the render server's CSP (LLP 1048.000 D11), which it reads at start.
const storeKey = (releasePrefix ?? developmentStatePrefix(appDigest(selected.variant?.name ? realpathSync(appDir) + '#' + selected.variant.name : realpathSync(appDir)))) + '#locale';
const languageScript = languages ? await languageHead(gen, languages.names, languages.choosesLocale ? storeKey : null, contentFiles['app.js']) : '';
const cspFile = webCspFile(manifest);
if (cspFile) writeFileSync(resolve(gen, 'csp.json'), cspFile);
// app.json's `host.web.head` goes after the sheet, where no search for the shell's places (its sheet, preloads and
// title) can find a tag in an entry's text; every page composed over the shell keeps it (LLP 1048.000 D3).
writeFileSync(resolve(out, 'index.html'), `<!doctype html>
<html lang="${attr(webManifest.lang)}">
<meta charset="utf-8">
<base href="${siteBase}">
${agentMeta}${pageModules ? '<meta name="exact-native" content="./modules/index.js">\n' : ''}${schemeMeta}<title>${attr(manifest.name)}</title>
<meta name="viewport" content="${viewport}">
${!planPath ? webThemeColors(manifest).map(l => l + '\n').join('') : ''}${colorSchemeMeta(interfaceStyle(manifest))}${icon}
${preloads}${faces && `<style data-exact-faces>${faces}</style>\n`}<style>${sheet}${launchBackground(manifest)}${splash.css}</style>
${languageScript}${webHead(manifest)}<div id="exact-root"${manifest.audio_session ? ` data-audio-session="${manifest.audio_session}"` : ''}></div>
${webAudioSession(manifest, contentFiles['audio-session.js'])}${args.includes('--inline')
  // The entry, marked so a renderer finds it (page.rs `js_entry`); an inline one names the external one, which a rendered
  // page's capture script imports.
  ? `<script type="module" data-entry="./${contentFiles['app.js']}">${readFileSync(resolve(out, contentFiles['app.js']), 'utf8')}</script>`
  : `<script type="module" data-entry src="./${contentFiles['app.js']}"></script>`}
`);
if (production && !planPath) {
  // No bake, so no envelope to link: the web manifest written above, as a bake's page links it.
  const links = ['<link rel="manifest" href="./manifest.json">'];
  writeFileSync(resolve(out, 'index.html'), readFileSync(resolve(out, 'index.html'), 'utf8').replace(/(<meta name="viewport"[^>]*>\n)/, `$1${links.map(l => l + '\n').join('')}`));
} else if (production) {
  const bake = dirname(planPath);
  const links = readFileSync(resolve(bake, 'index.html'), 'utf8').match(/^<(?:link rel="(?:alternate|manifest)"|meta name="theme-color")[^>]*>$/gm) ?? [];
  writeFileSync(resolve(out, 'index.html'), readFileSync(resolve(out, 'index.html'), 'utf8').replace(/(<meta name="viewport"[^>]*>\n)/, `$1${links.map(l => l + '\n').join('')}`)); // its `<html lang>` is already the manifest's, as the bake's is
  for (const f of ['exact.json', 'assets.json', 'manifest.json', 'robots.txt', 'sitemap.xml', '.well-known', '.exact', 'rust', 'plans', 'activities']) if (existsSync(resolve(bake, f))) copyBytes(resolve(bake, f), resolve(out, f));
  // The page links what the module read above imports, so a bake whose module changed since is refused.
  if (rustLinked && moduleHostImports(resolve(out, 'rust/wasm/app.module.wasm')).sha256 !== rustHost.sha256) throw new Error(`${app}: the bake's Rust module changed while this build read it: build again`);
  if (existsSync(resolve(out, 'manifest.json'))) writeFileSync(resolve(out, 'manifest.json'), JSON.stringify(rewriteManifestAssets(JSON.parse(readFileSync(resolve(out, 'manifest.json'), 'utf8')), assets, siteBase), null, 2) + '\n');
  // What the envelope names beside the plan and assets, for a native client
  // following the page's link (LLP 1023 D1): the Rust module's files (above,
  // the bytes this page loads) and a TypeScript module's, under `module/`,
  // since this root's `app.js` is its runtime.
  const envelope = existsSync(resolve(bake, 'exact.json')) && JSON.parse(readFileSync(resolve(bake, 'exact.json'), 'utf8'));
  if (envelope?.module) {
    mkdirSync(resolve(out, 'module'), { recursive: true });
    for (const card of Object.values(envelope.module)) {
      const name = card.url.replace(/^\.\//, '');
      copyBytes(resolve(bake, name), resolve(out, 'module', name));
      card.url = `./module/${name}`;
    }
    writeFileSync(resolve(out, 'exact.json'), JSON.stringify(envelope) + '\n');
  }
}
// The web's auth callback page (host/web/build.mjs does the same for the wasm target).
if (auth) {
  mkdirSync(resolve(out, '.exact/auth'), { recursive: true });
  copyBytes(resolve(root, 'host/web/auth-callback.html'), resolve(out, '.exact/auth/callback'));
  writeFileSync(resolve(out, '.exact/auth/callback.js'), hostCopy('host/web/auth-callback.js'));
  const { authClientMetadata } = await import('../../scripts/app.mjs');
  const callbacks = tsGrantSet.entries.map(([, source]) => source).filter(l => l.startsWith('auth.callback ')).map(l => trimGrant(l.slice(14)));
  const docs = authClientMetadata({ origin: manifest.app?.origin ?? null, displayName: manifest.app?.name ?? manifest.name, manifest }, callbacks);
  for (const [name, doc] of Object.entries(docs)) writeFileSync(resolve(out, `.exact/auth/${name}.json`), JSON.stringify(doc, null, 2) + '\n');
}
// A production bake supplies the complete association files, including credentials. Otherwise derive the link
// files from this build's manifest and callbacks (LLP 1038 D8; LLP 1030 D1).
if (!(production && planPath)) {
  const { writeLinkFiles } = await import('../web/association.mjs');
  const grants = [tsGrantSet, rustGrantSet].flatMap((set) => (set.entries ?? []).map(([, source]) => source));
  const callbacks = grants.filter((l) => l.startsWith('auth.callback ')).map((l) => trimGrant(l.slice(14)));
  for (const line of writeLinkFiles(out, { manifest, id: manifest.app.id, origin: manifest.app.origin ?? null }, { callbacks, webManifest })) console.error(line);
}
// The app's GPU module (LLP 1009 D2), built here as the wasm target's build
// makes it, with the web host's glue: a loaded capability.
// Built again only when something a module was built from changed (Cargo's
// dep-info, module.mjs `fresh`): the bindings and wasm-opt with it.
if (gpuLazy) writeLazyModules(gpuLazy);
if (pageModules) {
  const modules = resolve(out, 'modules');
  copyBytes(moduleDirectory(appDir, 'web'), modules);
  // The artifact may import helpers or load data at stable URLs. Hash the copied tree the page loads: its files, never a link, which the server sends nothing for.
  if (devReload) {
    const files = [];
    const visit = dir => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const file = resolve(dir, entry.name);
        if (entry.isDirectory()) visit(file);
        else if (entry.isFile()) files.push([relative(modules, file).split(sep).join('/'), createHash('sha256').update(readFileSync(file)).digest('hex')]);
      }
    };
    visit(modules);
    devLogic.push(['native', createHash('sha256').update(JSON.stringify(files.sort(([a], [b]) => a.localeCompare(b)))).digest('hex')]);
  }
}
if (servedFrame) await recordFrameAssets(gen, appDir, manifest, rustLinked && builtModule(), frameGpuCrates);
if (devReload) writeFileSync(resolve(out, '.exact-dev-logic.json'), JSON.stringify({ version: 1, modules: devLogic.sort(([a], [b]) => a.localeCompare(b)) }) + '\n');
if (storageLazy) writeLazyModules(storageLazy);
// The plan beside the pages: a render server (either renderer) reads it.
copyBytes(planFile, resolve(out, 'app.plan'));
writeFileSync(resolve(out, 'app.version.json'), JSON.stringify(version) + '\n');
// A development build's source map for that plan, for the agent driver only
// (LLP 1012.001.000 D6): never in a production build, never a stale one.
rmSync(resolve(out, 'app.plan.map.json'), { force: true });
if (!production && !planPath && existsSync(resolve(gen, 'app.plan.map.json'))) copyBytes(resolve(gen, 'app.plan.map.json'), resolve(out, 'app.plan.map.json'));
// The install pages and their data (LLP 1030.003 D6a), as the wasm build
// writes them (a release over a bake carries its bake's, above). The build is
// named by the program's bytes: the plan and the page's module.
if (!production || !planPath) {
  const [{ readManifest }, { writeInstallPages }] = await Promise.all([import('../../scripts/app.mjs'), import('../../scripts/install-page.mjs')]);
  // A release is `--production`'s, so otherwise this is a development build
  // whatever the shell's EXACT_UPDATE_TRUST; with no bake receipt its reach is unknown.
  const [source, changes] = await revision ?? [null, null];
  const id = createHash('sha256').update(readFileSync(resolve(out, 'app.plan'))).update(readFileSync(resolve(out, contentFiles['app.js']))).digest('hex');
  writeInstallPages(out, readManifest(appDir, app), { id, source, dirty: changes === null ? null : !!changes, builtAt: production ? null : new Date().toISOString(),
    mode: production ? 'Release build' : 'Development build' });
}
// The type check, which ran while the page bundled: its diagnostics are the
// native bake's (host/web/build.mjs keeps them in its summary).
const typeError = await captured?.typed;
if (typeError) console.error(`${typeError.message ?? typeError}\nerror: ${app}: app.ts failed the type check every host's build runs`);
sayWarnings(captured?.warnings);
if (typeError) process.exit(1);
// Pages at build (LLP 1048.000): `--render rust` (the default where the app
// has one) runs the app's native render entry (`<app>-render`, exact_render)
// over this shell; `--render js` runs this runtime under Bun (render.mjs).
// Either page adopts. `--render none` renders nothing: the dev loop's, where
// every route is the shell and the page builds itself (a render entry
// rebuilds on every Contract edit, since its crate bakes the plan).
const pages = JSON.parse(readFileSync(resolve(gen, 'pages.json'), 'utf8'));
// The shell, before a rendered home page replaces index.html: what a host
// serves for a route with no page of its own, and what a page is composed
// over (a render server's, too). And the route table a host serves by
// (LLP 1153 D3: host/web/serve.mjs `buildTreeFile` applies it).
copyBytes(resolve(out, 'index.html'), resolve(out, 'shell.html'));
const routes = planRoutes.map(({ name, pattern, render, notfound }) => ({ name, pattern, render, notfound }));
// And the files named by their content, which a host may keep for good (LLP 1153.004 D4, D6).
writeFileSync(resolve(out, 'routes.json'), JSON.stringify({ ...(siteBase === '/' ? {} : { base: siteBase }), origin: renderOrigin, routes, files: contentFiles, ...(mediaHashes ? { mediaAssets: mediaHashes } : {}) }, null, 2) + '\n');
const webTags = moduleRoster(manifest.modules).tagsFor('web');
if (webTags.length) {
  const { webModuleTags } = await import('./module.mjs');
  const tags = await webModuleTags(out, siteBase, webTags, production);
  if (tags) checkModuleRoster(webTags, tags, 'web', production);
}
// Compile known reader text even when the development build emits only a shell.
if (markdownReaders) {
  const { boundedMarkdown, markdownAt, renderer } = await import('./render.mjs');
  const { kept: prepared, bytes, left } = boundedMarkdown(await renderer(out, { closed: true }).markdown(), 256 * 1024);
  if (prepared.length) {
    const data = JSON.stringify(prepared).replace(/</g, '\\u003c');
    const tag = `<script type="application/vnd.exact.markdown">${data}</script>`;
    // Before the shell's own entry, not the first module script: a head entry may be one, or a script's text spell one.
    for (const file of ['index.html', 'shell.html']) {
      const path = resolve(out, file), html = readFileSync(path, 'utf8'), at = markdownAt(html);
      if (at >= 0) writeFileSync(path, html.slice(0, at) + tag + html.slice(at));
    }
    console.log(`${app}: ${prepared.length} Markdown sources compiled, ${Math.ceil(bytes / 1024)} KB in each page`);
  }
  if (left) console.log(`${app}: ${left} Markdown sources past 256 KB are left to the parser`);
}
if (pages.length && !opt('--render') && !renderAt) console.log(`${app}: no ${renderBin} entry, so its pages render under Bun (--render js)`);
if (pages.length && how === 'rust') {
  const bin = renderBin;
  if (!renderAt) { console.error(`--render rust: ${app} has no ${bin} entry; use --render js`); process.exit(1); }
  const plan = resolve(out, 'app.plan');
  // The render entry runs here as a build tool, in the app's own workspace and target (an authored app outside the
  // repository has its own, LLP 1153 D1.4): the development profile, which the Linux host an agent drives shares.
  const renderApp = resolveApp(appDir);
  const r = spawnSync('cargo', ['run', ...injectedProfiles(renderApp), '--profile', 'host-dev', '-q', '-p', `${app}-${renderAt}`, '--bin', bin, '--', '--plan', plan, '--name', manifest.name, ...(manifest.app?.origin ? ['--origin', manifest.app.origin] : []), '--shell', resolve(out, 'index.html'), '--build'],
    { cwd: renderApp.workspace, encoding: 'utf8', maxBuffer: 256 << 20, env: cargoEnvironment({ ...process.env, TZ: 'UTC', CARGO_TARGET_DIR: renderApp.target, EXACT_UPDATE_TRUST: 'development' }) });
  let docs;
  try { docs = renderEntryPages(bin, r); } catch (e) { console.error(e.message); process.exit(1); }
  const files = buildPageFiles(out, docs, routes);
  for (const [i, doc] of docs.entries()) {
    const file = files[i];
    mkdirSync(dirname(resolve(out, file)), { recursive: true });
    writeFileSync(resolve(out, file), doc.page);
  }
  writeCrawlerFiles(out, docs, manifest.app?.origin, routes);
  console.log(`${out}: ${pages.length} pages rendered by ${bin}`);
} else if (pages.length && how === 'js') {
  const r = spawnSync('bun', [resolve(here, 'render.mjs'), out, '--build'], { cwd: root, stdio: 'inherit', env: { ...process.env, TZ: 'UTC' } });
  if (r.status !== 0) process.exit(1);
} else if (how !== 'none' && routes.length) {
  writeCrawlerFiles(out, [], null, routes, siteBase); // robots.txt alone: no page made at build to list
}
// A page made at build holds the plan's own elements, as a renderer wrote them. One with a tag or an attribute the
// sheet was cut for means writers.mjs missed a writer, and the page would show that element unstyled. Only the root
// is read: a head entry's script may spell any tag.
const lost = !unused.size || how === 'none' ? [] : readdirSync(out, { recursive: true, withFileTypes: true }).filter(e => e.isFile() && e.name.endsWith('.html')).flatMap(entry => {
  const path = resolve(entry.parentPath, entry.name), cut = [...pageTokens(rootOf(readFileSync(path, 'utf8')))].filter(t => unused.has(t));
  return cut.length ? [`error: ${relative(out, path)} has ${cut.join(', ')}, which the sheet's rules were left out for (host/web-js/writers.mjs)`] : [];
});
if (lost.length) { for (const line of lost) console.error(line); process.exit(1); }
const builtBytes = statSync(resolve(out, contentFiles['app.js'])).size;
console.log(`${out}: ${contentFiles['app.js']} ${builtBytes} B, built`);
const large = sizeWarning(contentFiles['app.js'], builtBytes, planCosts); if (large) console.error(large);
