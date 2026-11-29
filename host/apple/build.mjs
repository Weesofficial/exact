#!/usr/bin/env bun
import { writePrivacyManifest } from './privacy.mjs';
import { writeAppleBatchReader } from '../../kernel/build/apple-batch.mjs';
// Build the macOS, iOS, or tvOS app: Rust static library (cargo) + Swift presenter (swift build).
//   bun host/apple/build.mjs [crate=caltrain-apple] [--run] [--sandbox] [--no-live]
//   bun host/apple/build.mjs --ios [crate] [--run] [--sim <udid|name>|--pick] [--logs] [--rebuild] [--no-live]
//   bun host/apple/build.mjs --tvos|--device [crate] [--run] [--phone <udid|name>] [--archive <out.ipa>] [--unsigned] [--development]
//   bun host/apple/build.mjs [crate] --test [--ios] [--sim <udid|name>] [--only <Class,…>]
//   bun host/apple/build.mjs [crate] --bundle --distribution|--appstore [--ad-hoc]
// Add --url <http(s) URL> to connect a client to a dev server (LLP 1030.000 §7); development --run auto-discovers
// a running dev loop unless --no-live is passed (LLP 1189 D2), and reuses fresh/plan-only simulator builds unless
// --rebuild is passed (LLP 1189 D3). --release/--distribution/--archive bake production trust.
import { discoverDevLoop } from '../web/dev-discovery.mjs';
import { canPromptInteractive, resolveHumanSimulator } from './sim-pick.mjs';
import { launchAndOptionallyStream } from './sim-logs.mjs';
import { canFastSimulatorRun, tryFastSimulatorRun } from './fast-run.mjs';
import { platformWidgetEntries, widgetEntityKeys, activityEntries, hasEntries, widgetGroup, prepareWidgetCore, sharedWidgetCore, placeCoreFramework, dropLeftoverCore, entryProfiles, alarmActivity } from './widgets.mjs';
import { assembleMac, assembleIOS, buildIntents, shortcutKeys, placeMacDylibs } from './bundle.mjs';
import { embedArmReach, writeEmbedBundle } from './embed.mjs';
import { EXTENSION_KINDS, assertNotificationServiceGrants, extensionKinds, notificationService, notificationServiceDirectory, notificationServicePlatformRefusal, staleModuleCache, withoutExtensions } from './extensions.mjs';
import { buildWatch, watchCompanion, watchProfiles, watchSyncSelected } from './watch.mjs';
import { spawn, spawnSync, swiftOptimization } from './toolchain.mjs';
import { metalRequired, metalToolchainInstructions } from './metal.mjs';
import { metalVersion, svgFilterLibrary, svgFilterLibraryName } from './svg-filter.mjs';
export { metalVersion, svgFilterLibrary, svgFilterLibraryName };
import { distributionToolchain } from './sdk.mjs';
import { createHash, randomBytes } from 'node:crypto';
import { captureSwiftNames, wantsSwiftNames, writeSwiftNames } from '../../scripts/forma-names.mjs';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, relative, resolve } from 'node:path';
import { closeSync, copyFileSync, cpSync, existsSync, linkSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { armArgs, armSourceKey, armOutput, contentStamp, evictArms, hasIntentSignal, keepRoster, keptRoster, normalizeArmArgs, rosterRoutes, snapshotSources, moduleFrameworks, probeDigest } from './arms.mjs';
import { HOST_MACOS, freeSpace, ROOM_GB } from '../../scripts/filesystem.mjs';
import { documentTypes, exportedTypes, importedTypes, openingLinks, webPageTypes, browserEntitlements } from './documents.mjs';
import { appleFrameSources, appleVariantBuildDir, appClip, associatedDomains as claimedDomains, appleExecutableName, HOST_DEV, PINNED_RUST, checkModuleRoster, moduleDirectory, copyShaders, cargoProductClaims, awaitBuildOutput, cargoLibraryTarget, claimBuildOutput, appSourceKey, bakeOutput, buildBake, contractLast, bakeTarget, developmentBuildEnv, developmentURLScheme, gpuModules, hermesBundle, injectedProfiles, resolveApp, verifyBakeFiles } from '../../scripts/app.mjs';
import { copyStaticTreeIfPresent, listAssets } from '../web/serve.mjs';
import { startSweep } from '../../scripts/sweep.mjs';
import { thinTextures } from '../../scripts/texture-families.mjs';
import { bundleShaderLibraries } from './shader-libraries.mjs';
import { appleBuildRefusal, guardFlags, reportBuilt } from '../../scripts/help.mjs';
import { appleImplementations } from '../../js/bake/src/typescript.mjs';
import { loadedDylibs, rebuildArgs } from './link.mjs';
export { rebuildArgs };
import { appleConfig, buildCheckoutBins, composedModule, moduleSeam, moduleLibraryLinkArgs, packageCompiler, rosterProbe, rosterProbeMain, swiftRoot } from './compose.mjs';
import { associatedDomains, clipEntitlements, entitlementValue, grantEntitlements, grantEntitlementValues, macSigning, merchantEntitlement, signInEntitlement, signsGrant } from './presence.mjs';
import { writeDataKeys } from './data-keys.mjs';
import { alternativeNames, backgroundKeys, mediaPlistKeys, firstFrameKeys, declaredOrigin, interfaceStyle, layoutDirection, localNetworking, memoryEntitlements, modulePlist, nfcKeys, startLocation, storeKeys, transportSecurity, updateActivation, withPackageKeys, withVendorKeys } from './plist.mjs';
import { compileFixtures, packageViewFixture, iosTestRuns, macTests, onlyClasses } from './xctest.mjs';
import { APPLE_STATIC_TREES, appIcon, appleRefusals, buildInfo, iosAssets, appleAssets, appleAssetCatalogInventory, copyNativeResources, signingOrder, helperEntitlements, plistFile, wrapFramework, signedGpuProduct, assertArchiveFrameworks } from './assets.mjs';
import { auditLaunchParts, launchModules, launchPartsObjects, launchServices, serviceArgs, writeLaunchParts } from './launch-parts.mjs';
import { dylibArgs, keptModules } from './modules.mjs';
import { gathered, nativeIntentModule, launchIntentModule, pressesTools, swiftPMImports } from './intents.mjs';
import { appleLinkArgs, embedLibrary, prepareLibrary } from '../../scripts/package-libraries.mjs';
import { quiet, quietFor } from './quiet.mjs';
import { keptCrates } from './crates.mjs';
import { appleCargo } from '../../scripts/cargo-check.mjs';
import { linkedPlanArgs, placeLinkedPlan } from '../../scripts/linked-plan.mjs';
import { fitReservedPlan, repackBase, repackReceipt, reservedPlan } from './native-extras.mjs';
import { fitEntitlements, reserveEntitlements } from './sections.mjs';
import { shippedReceipt } from './buildinfo.mjs';
import { appleDeadStrip, recordMinimumOS, stripForDistribution, stripProductionExecutable, appleComposition, appleProduction, appleLaunchFrameworks, appleLaunchLinkArgs, assertCapabilityFrameworks, assertLinkedSdk, compiledTargets, deploymentTargets, iosSimulatorTarget, linksByPlan } from './link.mjs';
export { appIcon, appleEmbedOnly, iosAssets, shippedReceipt, documentTypes, exportedTypes, importedTypes, stripForDistribution, stripProductionExecutable };
import { runMac, IPAD_ORIENTATIONS, orientationKeys, allows, chooseSimulator, deviceLaunchArgs, developmentLaunchEnvironment, identity, installedBuild, macIdentity, phone, replacedNote, profile, showSimulator, simulator, simulatorAppContainer, simulators, useXcode, appleEmbedOnly, appleSdkName, compilesSwiftHost, xcodeRefusal } from './devices.mjs';
import { fileURLToPath } from 'node:url';
const root = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const run = (cmd, args, opts = {}) => {
  const r = spawnSync(...appleCargo(cmd, args, { cwd: root, ...opts,
    stdio: opts.stdio === 'ignore' ? ['ignore', 'ignore', 'pipe'] : opts.stdio ?? 'inherit' }));
  if (r.status !== 0) throw new Error(`${cmd} failed (${r.status ?? r.error?.message})${r.stderr?.length ? ': ' + String(r.stderr).trim() : ''}`);
  return r;
}; const read = (cmd, args, opts = {}) => spawnSync(...appleCargo(cmd, args, { cwd: root, encoding: 'utf8', ...opts }));
/** What `flag` says when the pinned toolchain, which a build uses whatever RUSTUP_TOOLCHAIN says, lacks `target`'s std, or null; `hasStd` says it. */
const stdRefusal = (flag, target) => read('rustup', ['target', 'list', '--installed', '--toolchain', PINNED_RUST]).stdout?.split('\n').includes(target) ? null : `${flag} needs Rust's ${target} std, which the pinned toolchain lacks. Install it with \`rustup target add ${target} --toolchain ${PINNED_RUST}\``;
const hasStd = (flag, target) => { const refusal = stdRefusal(flag, target); if (refusal) { console.error(refusal); process.exitCode = 1; } return !refusal; };
// Fail on deployment-target and sysroot warnings because Apple tools can still link incompatible inputs
// @ref LLP 1008
export const runApple = (cmd, args, opts = {}, again = false) => {
  const { cargoMessages = false, read = false, ...spawnOptions } = opts;
  const r = spawnSync(...appleCargo(cmd, args, { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, ...spawnOptions }));
  const stale = !again && r.status !== 0 && staleModuleCache(args, `${r.stdout ?? ''}\n${r.stderr ?? ''}`); // a copied or moved folder's cache: once more without it
  if (stale) { rmSync(stale, { recursive: true, force: true }); console.error(`host/apple: ${stale} was compiled at another path: removed, compiling again`); return runApple(cmd, args, opts, true); }
  if (!cargoMessages && !read) process.stdout.write(quiet(r.stdout ?? ''));
  process.stderr.write(quiet(r.stderr ?? ''));
  if (r.status !== 0) throw new Error(`${cmd} failed (${r.status ?? r.error?.message})`);
  refuseMixedTargets(cmd, args, `${r.stdout ?? ''}\n${r.stderr ?? ''}`);
  return r;
};
const refuseMixedTargets = (cmd, args, output) => {
  if (/object file .* was built for newer|using sysroot for|incompatible.*sysroot/i.test(output)) {
    console.error(`host/apple: refused mixed Apple deployment targets from ${cmd} ${args[0] ?? ''}`);
    throw new Error('Apple deployment target mismatch');
  }
};
/** A toolchain step started beside the build's own, which block: the Swift
 * host's compile under the app's Rust, the host's Rust modules under the
 * Swift link. Its output goes to `log` (nothing reads a pipe meanwhile);
 * `done` waits for it, says what it said, and refuses what runApple refuses.
 * `repeated` is a step the build runs again in the foreground, which then
 * says its own failure. A build that ends early stops it. `authored` restores paths in the log (`snapshotSources`). */
/** A build service's progress (EXACT_BUILD_STEPS=1): one `exact-step <phase>` line as each phase of an iOS/Mac build
 * reaches the point where it waits on that phase, which its worker turns into steps; nothing otherwise. Some work
 * starts earlier, beside the build (the Swift host and the app's modules compile while Cargo runs). */
const buildStep = (name) => { if (process.env.EXACT_BUILD_STEPS === '1') console.log(`exact-step ${name}`); };
function startApple(cmd, args, log, { authored, ...opts } = {}) {
  const out = openSync(log, 'w');
  const child = spawn(...appleCargo(cmd, args, { cwd: root, ...opts, stdio: ['ignore', out, out] }));
  closeSync(out);
  const exited = new Promise((settle) => {
    child.once('error', (error) => settle({ status: null, error }));
    child.once('close', (status) => settle({ status }));
  });
  const stop = () => { if (child.exitCode === null && !child.killed) child.kill(); };
  process.once('exit', stop);
  return { stop, async done({ repeated = false } = {}) {
    const r = await exited;
    process.removeListener('exit', stop);
    if (authored) writeFileSync(log, authored(readFileSync(log, 'utf8')));
    if (repeated && r.status !== 0) return false;
    const output = readFileSync(log, 'utf8');
    process.stderr.write(quiet(output));
    const stale = r.status !== 0 && staleModuleCache(args, output); if (stale) rmSync(stale, { recursive: true, force: true });
    if (r.status !== 0) throw new Error(`${cmd} failed (${r.status ?? r.error?.message})${stale ? `: ${stale} was compiled at another path and is removed; run the build again` : ''}`);
    refuseMixedTargets(cmd, args, output);
    return true;
  } };
}
// ---------------------------------------------------------------- iOS: the bundle and the simulator
/** The app's bundle identifier: the manifest's `app.id` (LLP 1030 D2 — derived once, in `scripts/app.mjs`), which was `com.exact.<crate>` before the manifest existed and still is for an app without one. */
export const bundleId = (crate = 'caltrain-apple') => resolveApp(crate).id;
const withoutSdkRoot = (env) => { delete env.SDKROOT; return env; };
/** The one Swift package (LLP 1031 D6): ExactKit and the four executables. */
export const pkg = resolve(root, 'host/apple');
/** The simulator's Rust target and Swift triple; a cross builder can name its simulator's CPU. */
export const { target: iosTarget, triple: iosTriple } = iosSimulatorTarget();
/** The Apple TV simulator's Rust target (arm64 only: Rust ships no x86_64-apple-tvos std). */
export const tvosTarget = 'aarch64-apple-tvos-sim', tvosDeviceTarget = 'aarch64-apple-tvos';
export { compiledTargets, deploymentTargets };
/** The Swift triple for an app's iOS build, at its `minimumOS` or at `os`. */
export const iosTripleFor = (app, device, tv = false, os = deploymentTargets(app).ios) =>
  tv ? `arm64-apple-tvos${os}${device ? '' : '-simulator'}` : device ? `arm64-apple-ios${os}` : `${iosTriple.split('-')[0]}-apple-ios${os}-simulator`;
export const macTriple = `${process.arch === 'arm64' ? 'arm64' : 'x86_64'}-apple-macosx`;
export const moduleTripleFor = (app, ios, device = false, tv = false, targets = deploymentTargets(app)) =>
  ios ? iosTripleFor(app, device, tv, targets.ios) : `${macTriple}${targets.macos}`;
/** App-owned Apple paths, shared by builder and launchers. @ref LLP 1036.000 §2 */
export function appleArtifacts(app, { destination = 'macos', composition, trust = process.env.EXACT_UPDATE_TRUST ?? 'development', host = false, optimize, unsigned = false } = {}) {
  if (!['macos', 'ios-simulator', 'ios', 'tvos-simulator', 'tvos'].includes(destination)) throw new Error(`unknown Apple destination ${destination}`);
  const platform = destination === 'macos' ? 'macos' : 'ios';
  composition ??= app.manifest.deploy?.store?.[platform] === '0' || (platform === 'macos' && process.env.EXACT_APPSTORE === '1') ? 'embedded' : 'updating';
  if (!['embedded', 'updating'].includes(composition) || !['development', 'production'].includes(trust)) throw new Error('invalid Apple composition or trust policy');
  const target = destination === 'macos' ? bakeTarget('macos') : destination === 'ios' ? 'aarch64-apple-ios' : destination === 'tvos-simulator' ? tvosTarget : destination === 'tvos' ? tvosDeviceTarget : iosTarget;
  const owner = resolve(process.env.EXACT_APPLE_OUTPUT ?? resolve(app.target, 'clients'), appSourceKey(app), app.id);
  const namespace = resolve(owner, destination, target, composition, trust, ...(unsigned ? ['unsigned'] : []));
  // `product` is the Swift package's; `executable`, what it is linked to, is the app's name, as Xcode's (a sample host keeps its own).
  const product = destination === 'macos' ? (host ? 'ExactHostMac' : 'ExactMac') : (host ? 'ExactHostIOS' : 'ExactIOS');
  const executable = host ? product : appleExecutableName(app, destination !== 'macos');
  const products = resolve(namespace, host ? 'host' : 'standalone');
  // The Swift host is the same code for every app, so its compile is shared:
  // one SwiftPM scratch per destination, deployment target and trust, whatever
  // the app or its composition (one per app recompiled ExactKit for each: 45–56 s
  // on an M4; one shared by trust, at each switch to or from the production
  // whole-module build: 92 s). Only the link is the app's, made under `swiftLock`
  // and copied out to its private stage before the lock is released (`scratch`).
  // Only Swift paths need compiler policy; lock and bundle lookups must not validate it.
  const swift = () => {
    optimize ??= trust === 'production' ? appleProduction(app, platform).optimize : 'speed';
    return resolve(app.target, 'apple-swift', `${destination}-${compiledTargets(app, trust)[platform]}${optimize === 'size' || optimize === 'balanced' ? `-${optimize}` : trust === 'production' ? '-whole' : ''}`);
  };
  return { owner, namespace, target, product, executable, products, composition, scratch: resolve(namespace, 'link'),
    get swift() { return swift(); }, get swiftLock() { return `${swift()}.lock`; },
    lock: resolve(owner, '.apple-build.lock'), capture: resolve(namespace, 'capture'),
    binary: resolve(products, executable), bundle: destination === 'macos'
      ? (unsigned ? resolve(namespace, `${executable}.app`) : resolve(owner, 'macos', `${host ? appleExecutableName(app) + ' Host' : executable}.app`))
      : resolve(products, `${executable}.app`),
    embed: resolve(namespace, 'embed') };
}
/** Drives launch the assembled bundle, the sample host's too: the shipped transport policy, and the app's profile's entitlements. */
export function appleRunBinary(app, host = false) {
  const paths = appleArtifacts(app, { host });
  return resolve(paths.bundle, 'Contents/MacOS', paths.executable);
}
/** Both bare product directories resolve @executable_path/../Frameworks here. */
export function publishMacFramework(framework, namespace, identity, production = false, manifests = [], macDevelopmentSign = true) {
  mkdirSync(namespace, { recursive: true });
  const stage = mkdtempSync(resolve(namespace, '.frameworks-'));
  try {
    const copy = resolve(stage, 'ExactCore.framework');
    cpSync(framework, copy, { recursive: true, verbatimSymlinks: true });
    stripProductionExecutable(resolve(copy, 'ExactCore'), { production, dsym: resolve(namespace, 'ExactCore.framework.dSYM') });
    writePrivacyManifest(resolve(copy, 'Resources'), [resolve(copy, 'ExactCore')], { mac: true, apiManifests: manifests });
    run('codesign', ['--force', '--sign', identity ?? '-', '--timestamp=none', copy], { macDevelopmentSign });
    placeAppleArtifact(stage, resolve(namespace, 'Frameworks'));
  } finally { rmSync(stage, { recursive: true, force: true }); }
}
/** An ephemeral exclusive writer claim. Never steal: even a dead PID needs
 * explicit removal after the operator verifies its owner. */
export const appleBuildLock = (app, path = appleArtifacts(app).lock) => claimBuildOutput(app, path);
/** Replace a complete directory using new inodes, restoring the previous
 * artifact if its final rename fails. Caller holds the app writer claim. */
export function placeAppleArtifact(stage, destination) {
  const parent = resolve(destination, '..');
  mkdirSync(parent, { recursive: true });
  const previous = existsSync(destination) ? mkdtempSync(resolve(parent, '.previous-')) : null;
  let moved = false, placed = false;
  try {
    if (previous) { renameSync(destination, resolve(previous, 'artifact')); moved = true; }
    renameSync(stage, destination);
    placed = true;
  } catch (error) {
    if (moved) { renameSync(resolve(previous, 'artifact'), destination); moved = false; }
    throw error;
  } finally { if (previous && (!moved || placed)) rmSync(previous, { recursive: true, force: true }); }
}
/** Capture exactly the named Cargo product the completed bake measured. */
export function captureAppleProduct(build, source, destination) {
  const product = build.products.find(p => p.path === source);
  const bytes = readFileSync(source);
  if (!product || product.bytes !== bytes.length || product.sha256 !== createHash('sha256').update(bytes).digest('hex')) {
    throw new Error(`Cargo product changed before Apple capture: ${source}`);
  }
  writeFileSync(destination, bytes);
}
/** Read the baked compatibility identity from executable bytes, before
 * codesign can add a different identifier. Plists/sidecars are not evidence. */
export function assertAppleIdentity(app, executable, compatibilityId, shared = null) {
  const linked = loadedDylibs(executable).some(name => /@rpath\/ExactCore\.framework\/(?:Versions\/A\/)?ExactCore/.test(name));
  const runtime = shared ?? resolve(dirname(executable), existsSync(resolve(dirname(executable), 'Frameworks')) ? 'Frameworks/ExactCore.framework/ExactCore' : '../Frameworks/ExactCore.framework/ExactCore');
  const bytes = readFileSync(linked ? runtime : executable, 'utf8');
  const identities = [];
  for (const match of bytes.matchAll(/\{"id":"[0-9a-f]{32}","inputs":/g)) {
    let depth = 0, quoted = false, escaped = false;
    for (let i = match.index; i < bytes.length; i++) {
      const char = bytes[i];
      if (quoted) {
        if (escaped) escaped = false;
        else if (char === '\\') escaped = true;
        else if (char === '"') quoted = false;
      } else if (char === '"') quoted = true;
      else if (char === '{' || char === '[') depth++;
      else if (char === '}' || char === ']') {
        if (--depth === 0) {
          try { identities.push(JSON.parse(bytes.slice(match.index, i + 1))); } catch { /* malformed means no identity */ }
          break;
        }
      }
    }
  }
  if (!identities.length || identities.some((m) => m.inputs.app !== app.id || (compatibilityId && m.id !== compatibilityId))) {
    throw new Error(`${executable} embedded app identity is ${[...new Set(identities.map(m => m.inputs.app))].join(', ') || 'missing'}, expected ${app.id}${compatibilityId ? ` (${compatibilityId})` : ''}`);
  }
  return identities[0].inputs.app;
}
/** Copy the app-visible static trees into a private Apple package stage.
 * Every leaf goes through the web host's no-symlink policy; `trees` maps an
 * app-relative source (notably `gpu/shaders`) to its bundle-visible name. */
export function copyAppleStaticTrees(source, target, trees = APPLE_STATIC_TREES.map(tree => [tree, tree])) {
  for (const [from, to] of trees) {
    copyStaticTreeIfPresent(resolve(source, from), resolve(target, to));
  }
}

/** Install the assembled bundle on the simulator, saying a development build put over another kind (`replacedNote`) unless the caller kept that one (`said`). */
export function install(dev, bundle, app, host = false, said = false, executable = host ? 'ExactHostIOS' : appleExecutableName(app, true)) {
  if (!bundle || !existsSync(bundle)) throw new Error('build the selected app with --ios first');
  assertAppleIdentity(app, resolve(bundle, executable));
  const replaced = !host && !said && bundle.includes('/development/') ? installedBuild(dev.udid, app.id) : null, r = read('xcrun', ['simctl', 'install', dev.udid, bundle]);
  if (r.status !== 0) throw new Error('simctl install: ' + r.stderr);
  if (replaced && replaced.trust !== 'development') console.error(replacedNote(dev.udid, app, replaced, appleArtifacts(app, { destination: 'ios-simulator', trust: 'production' }).bundle)); }

/** What a development client admits through its opening link (LLP 1030.000
 * §7): the dev server it was built against (`--url`) and a random token made
 * for this build. The scheme alone is derived from the public app id, so any
 * page could otherwise point an installed client at its own plan and logic.
 * No URL, no admission: the scheme is then not registered at all — `exact
 * install`'s builds and production bakes. */
export function developmentAdmission(app, locator) {
  let url;
  try { url = new URL(locator); } catch { return null; }
  if (!['http:', 'https:'].includes(url.protocol) || !url.hostname) return null;
  return { scheme: developmentURLScheme(app.id), origins: [url.origin], token: randomBytes(32).toString('hex') };
}

/** The opening links for `page` that this Mac's current development clients
 * admit — what a dev server's opening page offers: one per destination whose
 * placed bundle was built with `--url` at `page`'s origin, carrying that
 * build's token (its receipt keeps it). Only to a request the development
 * gate calls local (`access.local`): the token is this Mac's, as the install
 * token is, never a LAN peer's or a proxied client's (stage 10 C's canvas
 * gateway marks its requests forwarded). */
export function developmentLinks(app, page, access) {
  if (access?.local !== true) return [];
  const origin = new URL(page).origin;
  return ['macos', 'ios-simulator', 'ios'].flatMap((destination) => {
    const { bundle } = appleArtifacts(app, { destination, trust: 'development' });
    let admitted;
    try { admitted = JSON.parse(readFileSync(resolve(bundle, destination === 'macos' ? 'Contents/Resources' : '.', 'receipt.json'), 'utf8')).development; }
    catch { return []; }
    if (!admitted?.origins?.includes(origin) || !/^[0-9a-f]{64}$/.test(admitted.token ?? '')) return [];
    return [{ destination, href: `${admitted.scheme}://open?url=${encodeURIComponent(page)}&token=${admitted.token}` }];
  });
}
/** A simulator build's App ID prefix: ten characters, a Team ID's shape,
 * which HealthKit splits the identifier by (LLP 1069.008.000 D3). */
export const SIMULATOR_PREFIX = 'SIMULATORX';

export { appClip };

/** Device identity comes from the profile. Simulators need an app identity too: Keychain's default access group
 * is the application-identifier. A simulator's is `SIMULATORX.<id>`, with the bare id it had before kept as a
 * second Keychain group so items stored then still read and update in place (D3, measured).
 * `allows`: the signing profile's entitlements; `profile`: that profile. */
export const entitlements = (app, team = null, debuggable = true, reach = null, { simulator = false, prefix = team, allows = [], profile = null, distributed = false, inboxGroup = null } = {}) => {
  const prefixed = `${SIMULATOR_PREFIX}.${app.id}`;
  const dict = {
    'application-identifier': team ? `${prefix}.${app.id}` : simulator ? prefixed : app.id,
    ...(team ? { 'com.apple.developer.team-identifier': team } : {}),
    ...(simulator && !team ? { 'keychain-access-groups': [prefixed, app.id] } : {}),
    'get-task-allow': debuggable,
    ...Object.fromEntries([...browserEntitlements(app, distributed), ...memoryEntitlements(app)].map(key => [key, true])),
  };
  // The clip (`clipParent`, the app's id) is its parent's App Clip: the parent's entitlements, the App Group and
  // Keychain group of the parent's included (how a clip shares data with its app), under the clip's own
  // application-identifier (Apple, "Creating an App Clip with Xcode", the App Clip entitlement).
  Object.assign(dict, clipEntitlements(app, { prefix: prefix ?? SIMULATOR_PREFIX, profile }));
  if (hasEntries(app) && !app.widgetTV && !app.widgetHost) {
    dict['com.apple.security.application-groups'] = [widgetGroup(app)];
    const owner = app.widgetAppId ?? app.clipParent ?? app.id;
    dict['keychain-access-groups'] = [`${prefix ?? SIMULATOR_PREFIX}.${owner}`, ...(simulator && !team ? [owner] : [])];
    // An activity a server advances (LLP 1126 D9): the app alone reads the update tokens, so the extension
    // (`widgetAppId`) signs none. The value is the grant's too (`entitlementValue`), so one app with both has one.
    if (grantEntitlements(app, ['aps-environment']).length && activityEntries(app).some(entry => entry.push === true)) dict['aps-environment'] = entitlementValue('aps-environment', debuggable);
  }
  const inbox = inboxGroup ?? (app.manifest.share_target && !app.widgetAppId && !app.widgetTV && !app.widgetHost && !app.clipParent ? widgetGroup(app) : null);
  if (inbox) dict['com.apple.security.application-groups'] = [inbox];
  // @ref LLP 1038 D8 — `handle_links`' derived applinks, then the raw list; tvOS and widget extensions sign no link claim (LLP 1156.008.000 D6.2).
  const domains = app.widgetAppId ? [] : claimedDomains(app).filter((d) => !app.widgetTV || !d.startsWith('applinks:'));
  // @ref LLP 1069.006 D2 — a claimed https auth callback needs `webcredentials:` (the bake's derivation from the `auth.callback` grants, LLP 1069.008).
  const linked = app.widgetAppId ? [] : [...domains, ...associatedDomains(reach?.auth, debuggable)];
  // An App Clip is invoked from its `appclips:` domains, which its parent's entitlements list too (Apple,
  // "Associating your App Clip with your website"): each concrete `applinks:` host, in the clip in place of the
  // `applinks:`; `appclips:` takes no wildcard.
  const clips = appClip(app) && !app.widgetTV ? linked.filter((d) => d.startsWith('applinks:') && !d.startsWith('applinks:*.')).map((d) => `appclips:${d.slice('applinks:'.length)}`) : [];
  const all = [...new Set([...(app.clipParent ? linked.filter((d) => !d.startsWith('applinks:')) : linked), ...clips])];
  if (all.length) dict['com.apple.developer.associated-domains'] = all;
  const values = grantEntitlementValues(app, reach);
  for (const name of grantEntitlements(app, reach?.entitlements)) dict[name] = values[name] ?? entitlementValue(name, debuggable, dict['application-identifier']);
  Object.assign(dict, merchantEntitlement(reach, { simulator, team, allows }));
  return plistFile({ ...dict, ...signInEntitlement(reach?.auth, { simulator, team, allows }) });
};

/** `reach` as a tvOS build uses it: tvOS bakes the iOS plan, so the keys
 * and entitlements of rows not on TV go (`reach.tvOmits`, LLP 1069.008.000 D5). */
export const tvReach = (reach) => {
  const omit = new Set(reach?.tvOmits ?? []);
  if (!reach || !omit.size) return reach;
  return { ...reach, usage: Object.fromEntries(Object.entries(reach.usage ?? {}).filter(([key]) => !omit.has(key))),
    entitlements: (reach.entitlements ?? []).filter((name) => !omit.has(name)) };
};

/** The device grants' derivations (LLP 1069.008 D4), from the bake's `reach` (`bake/src/reach.rs`, over the runner's
 * one table): each usage key with the base locale's purpose. Nothing when the app grants no device. */
export const usageKeys = (reach) => {
  const usage = Object.entries(reach?.usage ?? {});
  if (!usage.length) return {};
  return {
    ...Object.fromEntries(usage.map(([key, texts]) => [key, texts[reach.base]])),
    ...Object.fromEntries((reach.flags ?? []).map((key) => [key, true])),
    ...(reach.bonjour?.length ? { NSBonjourServices: reach.bonjour } : {}),
  };
};

/** The bundle's localizations, one per strings table, the base as the development region. The system takes the app's
 * language from them, and with it the direction of the chrome it draws: UIKit's bars, AppKit's split view (#486). */
export const localizationKeys = (reach) => reach?.locales?.length ? { CFBundleDevelopmentRegion: reach.base, CFBundleLocalizations: reach.locales } : {};

/** `<tag>.lproj/InfoPlist.strings` under `dir`, one per strings table, with
 * that table's purposes (a missing translation already fell back to the
 * base in the bake, as `t` does). */
export function writeUsageStrings(reach, dir) {
  const usage = Object.entries(reach?.usage ?? {});
  if (!usage.length) return;
  for (const locale of reach.locales) {
    mkdirSync(resolve(dir, `${locale}.lproj`), { recursive: true });
    writeFileSync(resolve(dir, `${locale}.lproj`, 'InfoPlist.strings'), plistFile(Object.fromEntries(usage.map(([key, texts]) => [key, texts[locale]]))));
  }
}

/** The version inputs shared by the bundle and its baked delivery facts. */
export const bundleVersion = () => ({
  CFBundleVersion: process.env.EXACT_BUILD_NUMBER ?? '1',
  CFBundleShortVersionString: process.env.EXACT_VERSION ?? '0.1.0',
});

/** The iOS `Info.plist` from the manifest (LLP 1030 D2: one declaration; `build.mjs` consumes what it generates). The dev client's local-networking permission is `host.ios.localNetworking` (a string: the prompt); the store-required version numbers are counters bake owns, not authored. */
export const infoPlist = (app, device = false, { executable = appleExecutableName(app, true), id = app.id, name = app.displayName, development = null, icon = {}, distribution = null, distributed = false, reach = null, tv = false, clip = false } = {}) => {
  const ios = app.manifest.host?.ios ?? {};
  // tvOS reuses the manifest's iOS section; Apple TV is device family 3.
  const families = tv ? [3] : (ios.deviceFamily ?? ['iphone', 'ipad']).map((f) => (f === 'ipad' ? 2 : 1));
  const dict = { ...(app.manifest.moduleConfig ? { ExactModuleConfig: app.manifest.moduleConfig } : {}),
    CFBundleExecutable: executable,
    CFBundleIdentifier: id,
    CFBundleName: name,
    CFBundleDisplayName: name,
    CFBundlePackageType: 'APPL',
    ...bundleVersion(),
    CFBundleSupportedPlatforms: [tv ? (device ? 'AppleTVOS' : 'AppleTVSimulator') : device ? 'iPhoneOS' : 'iPhoneSimulator'],
    DTPlatformName: tv ? (device ? 'appletvos' : 'appletvsimulator') : device ? 'iphoneos' : 'iphonesimulator',
    MinimumOSVersion: ios.minimumOS ?? '17.0',
    UIDeviceFamily: families,
    UILaunchScreen: {},
    UIApplicationSceneManifest: { UIApplicationSupportsMultipleScenes: false },
    ...(tv ? {} : { CADisableMinimumFrameDurationOnPhone: true }),
  };
  // An entry of either kind makes the app the group store's writer (`ExactWidgetKinds`, empty with activities
  // alone, is what WidgetContainer.configure reads); the activity keys are ActivityKit's (LLP 1126.001 §1).
  if (!tv && id === app.id && hasEntries(app)) Object.assign(dict, { ExactAppGroup: widgetGroup(app), ExactAppIdentifier: app.id, ExactWidgetKinds: platformWidgetEntries(app).map(e => e.kind), ...widgetEntityKeys(app),
    ...(activityEntries(app).length ? { NSSupportsLiveActivities: true, ...(activityEntries(app).some(e => e.frequent === true) ? { NSSupportsLiveActivitiesFrequentUpdates: true } : {}) } : {}) });
  Object.assign(dict, transportSecurity(ios, localNetworking(ios, reach), { web: !tv }));
  if (ios.localNetworking) dict.NSLocalNetworkUsageDescription = typeof ios.localNetworking === 'string' ? ios.localNetworking : 'Connects to your dev server on the local network.';
  Object.assign(dict, backgroundKeys(ios, reach, id, tv || clip), nfcKeys(ios, tv), startLocation(app), declaredOrigin(app));
  // The schemes `canOpenURL` may ask about; iOS answers false for any other (`UIApplication.canOpenURL(_:)`)
  if (ios.queriesSchemes?.length) dict.LSApplicationQueriesSchemes = ios.queriesSchemes;
  if (!tv && !clip) Object.assign(dict, alternativeNames(ios));
  // @ref LLP 1096 D8 — the audio session's category, which ExactKit's one owner reads.
  Object.assign(dict, mediaPlistKeys(app.manifest, !tv));
  // The manifest's `file_handlers`, as on the Mac, opened in place from
  // Files ("Open in", LLP 1069.010 slice 4), and the non-system types they
  // name (Markdown) imported so Files can match them.
  if (documentTypes(app).length) {
    dict.CFBundleDocumentTypes = documentTypes(app);
    dict.LSSupportsOpeningDocumentsInPlace = true;
    const imported = importedTypes(app);
    if (imported.length) dict.UTImportedTypeDeclarations = imported;
    const exported = exportedTypes(app);
    if (exported.length) dict.UTExportedTypeDeclarations = exported;
  }
  // An App Clip is opened through its associated domains, never a URL scheme (Apple, "Choosing the right
  // functionality for your App Clip"), so the clip registers none: the full app owns the schemes and the dev link.
  if (clip) dict.NSAppClip = { NSAppClipRequestEphemeralUserNotification: false, NSAppClipRequestLocationConfirmation: false };
  else Object.assign(dict, openingLinks({ ...app, widgetTV: tv, widgetHost: id !== app.id }, 'ios', development, distributed), shortcutKeys(app, tv ? 'tvos' : 'ios'));
  Object.assign(dict, updateActivation(app));
  Object.assign(dict, usageKeys(reach), localizationKeys(reach));
  Object.assign(dict, icon);
  Object.assign(dict, distribution, orientationKeys(app.manifest.orientation), interfaceStyle(app), tv || clip ? {} : storeKeys(app, 'ios'));
  // The app's own bundle, the tvOS app too, takes its vendor keys; an App Clip and the sample host take none.
  return plistFile(withVendorKeys(withPackageKeys(dict, reach, { events: !clip }), id === app.id && !clip ? app.manifest : null, 'ios', reach?.packages));
};

/** What App Store Connect reads from a distributed bundle and Xcode would
 * have written (`--archive`): the build's toolchain (DT* keys) and the store's
 * counters, EXACT_VERSION and EXACT_BUILD_NUMBER (the version and build
 * numbers App Store Connect requires to rise). */
export function distributionKeys(sdkName = 'iphoneos') {
  return {
    ...bundleVersion(),
    ...distributionToolchain(sdkName),
    // A device requirement: a simulator bundle on an Intel Mac is x86_64.
    ...(sdkName.endsWith('simulator') ? {} : { UIRequiredDeviceCapabilities: ['arm64'] }),
    // What iOS assumes when the key is absent, written out: App Store Connect
    // requires it (all four on iPad, for multitasking).
    UISupportedInterfaceOrientations: ['UIInterfaceOrientationPortrait', 'UIInterfaceOrientationLandscapeLeft', 'UIInterfaceOrientationLandscapeRight'],
    'UISupportedInterfaceOrientations~ipad': IPAD_ORIENTATIONS,
    // Export compliance is the developer's declaration, so it is written only
    // when EXACT_NON_EXEMPT_ENCRYPTION says it (`false` for HTTPS alone).
    ...(['true', 'false'].includes(process.env.EXACT_NON_EXEMPT_ENCRYPTION) ? { ITSAppUsesNonExemptEncryption: process.env.EXACT_NON_EXEMPT_ENCRYPTION === 'true' } : {}),
  };
}

/** The manifest's `launch_handler.client_mode` (LLP 1069.010 D4): the first
 *  mode the Mac host has, as the W3C list is read; `auto` and absence are
 *  the host's default, `navigate-existing`. */
export function launchMode(app) {
  const modes = [app.manifest.launch_handler?.client_mode ?? []].flat();
  return modes.find((m) => m !== 'auto') ?? 'navigate-existing';
}

/** The SDK an Apple app records when its manifest asks for the design before
 * iOS 26 and macOS 26 (`host.<platform>.designRequiresCompatibility`): the
 * last before it. iOS 27 and macOS 27 ignore UIDesignRequiresCompatibility
 * (probed 2026-10-02: the key is read, the new design drawn); both draw the
 * design the recorded SDK had. */
export const COMPATIBLE_SDK = { ios: '18.0', macos: '15.0' };

/** Whether an app draws UIKit's or AppKit's design before 26 on `platform`;
 * refused for an app whose `minimumOS` there is 26 or later, which has no
 * earlier design to keep. */
export function designCompatible(app, platform) {
  if (!app.manifest.host?.[platform]?.designRequiresCompatibility) return false;
  const minimum = deploymentTargets(app)[platform];
  if (Number(minimum.split('.')[0]) >= 26) throw new Error(`host/apple: ${app.id}: host.${platform}.designRequiresCompatibility with minimumOS ${minimum} — an app that needs ${platform === 'ios' ? 'iOS' : 'macOS'} 26 has no earlier design to keep; remove one of them`);
  return true;
}

/** The macOS `Info.plist` for a bundled build, from the same manifest. */
export const macInfoPlist = (app, { development = null, icon = {}, reach = null, distributed = false, vendor = true } = {}) => plistFile(withVendorKeys(withPackageKeys({
  ...icon, ...(app.manifest.moduleConfig ? { ExactModuleConfig: app.manifest.moduleConfig } : {}),
  CFBundleExecutable: appleExecutableName(app),
  CFBundleIdentifier: app.id,
  CFBundleName: app.displayName,
  CFBundleDisplayName: app.displayName,
  CFBundlePackageType: 'APPL',
  ...bundleVersion(),
  LSMinimumSystemVersion: app.manifest.host?.macos?.minimumOS ?? '14.0',
  NSHighResolutionCapable: true,
  ...usageKeys(reach), ...localizationKeys(reach), // usage strings for the devices the app's grants name (LLP 1069.008)
  ...(app.manifest.host?.macos?.activationPolicy === 'accessory' ? { LSUIElement: true } : {}), // a menu-bar app (LLP 1133.025 D6)
  ...(app.manifest.host?.macos?.window ? { ExactWindow: app.manifest.host.macos.window } : {}),
  ...alternativeNames(app.manifest.host?.macos),
  ...(app.manifest.display_override?.length ? { ExactDisplayOverride: app.manifest.display_override } : {}),
  ...transportSecurity(app.manifest.host?.macos, localNetworking({}, reach)),
  ...([...documentTypes(app), ...webPageTypes(app, distributed)].length ? { CFBundleDocumentTypes: [...documentTypes(app), ...webPageTypes(app, distributed)] } : {}),
  ...(exportedTypes(app).length ? { UTExportedTypeDeclarations: exportedTypes(app) } : {}),
  // Where a launch lands (LLP 1069.010 D4) is the manifest's `launch_handler`'s, with or
  // without `file_handlers`: File ▸ New Window needs no document type. Always written, so
  // absence, `auto` and an explicit `navigate-existing` are one plist.
  ExactLaunchMode: launchMode(app),
  ...startLocation(app), ...declaredOrigin(app),
  ...updateActivation(app), ...interfaceStyle(app, true), ...layoutDirection(app), ...storeKeys(app, 'macos'),
  ...openingLinks(app, 'macos', development, distributed), ...shortcutKeys(app, 'macos'),
  ...(app.manifest.host?.macos?.oneTimeCodeAutofill === 'marked' ? { NSAutoFillRequiresTextContentTypeForOneTimeCodeOnMac: true } : {}),
}, reach), vendor ? app.manifest : null, 'macos', reach?.packages));
/** The build receipt (LLP 1030 D2): what this binary was actually built from and with — the toolchain, the SDK, the identity and profile, the entitlements as signed — written beside it, never committed, so "what did this binary contain" is answered by a file. */
export function receipt(app, fields) {
  const version = (cmd, args) => (read(cmd, args).stdout ?? '').trim().split('\n')[0];
  return JSON.stringify({
    app: { id: app.id, name: app.displayName, origin: app.origin, declared: app.declared },
    built: new Date().toISOString(), started: new Date(Date.now() - process.uptime() * 1000).toISOString(), // started: before this build read a source
    toolchain: { rustc: version('rustc', ['--version']), swift: version('swift', ['--version']), xcode: version('xcodebuild', ['-version']) },
    ...fields,
  }, null, 2) + '\n';
}


export function copyAppleGpuProducts(capture, destination, artifacts, archive = false) {
  for (const m of artifacts) {
    if (archive) cpSync(resolve(capture, `${m.framework}.framework`), resolve(destination, `${m.framework}.framework`), { recursive: true });
    else copyFileSync(resolve(capture, m.built), resolve(destination, m.load));
  }
}

export function prepareGpuProduct(product, { gpuArtifacts, sha1, app, privacyManifest, frameworkBundles, frameworkPlatform, ios, distribution, unsigned = false, preparedGpu }) {
  const artifact = gpuArtifacts.find(m => m.built === basename(product));
  if (!artifact) throw new Error(`unknown GPU product: ${product}`);
  const signed = signedGpuProduct(product, { identity: sha1, app, privacyManifest, framework: frameworkBundles ? artifact.framework : null, platform: frameworkPlatform, hardened: !ios && distribution && !unsigned, macDevelopmentSign: !ios && !distribution });
  preparedGpu.set(artifact.built, signed);
  return signed;
}

async function main(args, lockHeld = false) {
  writeAppleBatchReader();
  const refusal = appleBuildRefusal(args);
  if (process.platform === 'linux' && !args.includes('--no-install')) args = [...args, '--no-install']; // nothing to install to
  if (refusal) { console.error(refusal); process.exitCode = 1; return; }
  let launchEnv;
  try { launchEnv = developmentLaunchEnvironment(args); }
  catch (e) { console.error(e.message); process.exitCode = 1; return; }
  const device = args.includes('--device');
  // tvOS runs the iOS simulator path with tvOS's target, SDK and plist.
  const tv = args.includes('--tvos');
  const ios = device || tv || args.includes('--ios');
  // Every Mac drive needs the bundle's identity and transport policy.
  if (!ios && !args.includes('--bundle')) args = [...args, '--bundle'];
  if (tv && (args.includes('--host') || args.includes('--embed'))) { console.error('--tvos takes neither --host nor --embed'); process.exitCode = 1; return; }
  const tvTarget = device ? tvosDeviceTarget : tvosTarget, rustTarget = tv ? tvTarget : device ? 'aarch64-apple-ios' : iosTarget;
  const stdMissing = ios ? stdRefusal(tv ? '--tvos' : device ? '--device' : '--ios', rustTarget) : null; // said with the other refusals below
  const ipa = args.includes('--archive') ? resolve(process.cwd(), args[args.indexOf('--archive') + 1] ?? '') : null;
  const unsigned = args.includes('--unsigned');
  // What leaves this machine: an .ipa, or the Mac bundle `exact release` signs and notarises.
  // `--development` packages the development build `--run` installs (host-dev, development trust): an
  // agent's own iteration build that a service re-signs, not an artifact to distribute.
  const developmentArchive = args.includes('--development');
  const appstore = !ios && args.includes('--appstore'), distribution = appstore || (!!ipa && !developmentArchive) || args.includes('--distribution');
  // Experimental: an archive repack.mjs can rebuild from a later bake reserves its plan's sections (native-extras.mjs).
  const repackable = repackBase({ ios, tv, device, ipa, developmentArchive, distribution }), reservesPlan = () => repackable && !widgets, planArgs = (dir) => linkedPlanArgs(reservedPlan(dir, reservesPlan()));
  // What is stamped `release` or `archive` (buildinfo.mjs) bakes production trust, as --release does, so the stamp and
  // the trust every production policy reads (compat.json's `embedded.trust`) cannot disagree.
  if (distribution && process.env.EXACT_UPDATE_TRUST !== 'production') {
    if (process.env.EXACT_UPDATE_TRUST) console.error(`ignoring EXACT_UPDATE_TRUST=${process.env.EXACT_UPDATE_TRUST}: what is distributed bakes production trust`);
    process.env.EXACT_UPDATE_TRUST = 'production';
  }
  const packaged = extensionKinds(args), app = quietFor(resolveApp(args.find((a, i) => !a.startsWith('--') && !['--sim', '--phone', '--url', '--archive', '--optimize', '--link', '--watch-sim', '--extensions'].includes(args[i - 1]))), root);
  const notification = packaged.has('notifications') || !ios || tv || args.includes('--watchos') ? notificationService(app) : null;
  if (ios && !notification) packaged.delete('notifications');
  const notificationRefusal = notificationServicePlatformRefusal(notification, args.includes('--watchos') ? 'watchOS' : tv ? 'tvOS' : ios ? 'ios' : 'macOS'); if (notificationRefusal) { console.error(notificationRefusal.replace(notification.directory, relative(app.dir, notification.directory))); process.exitCode = 1; return; }
  if (!ios && unsigned && app.manifest.host?.macos?.presenter === 'painted') throw new Error('Mac --unsigned requires the native presenter');
  if (!ios && !args.includes('--watchos') && (args.includes('--painted-benchmark') || app.manifest.host?.macos?.presenter === 'painted')) {
    return (await import('../apple-painted/build.mjs')).buildPainted(app, args, { macInfoPlist });
  }
  // --extensions: which app extensions this build packages (a build service's quick development build leaves some out).
  buildStep('prepare');
  if (packaged.size < EXTENSION_KINDS.length) { app.manifest = withoutExtensions(app.manifest, packaged); console.log(`host/apple: extensions ${[...packaged].join(',') || 'none'} (--extensions)`); }
  // LLP 1126.004 D5: the portable emitter (intents-metadata.mjs) cannot write a control's metadata.
  if (process.platform === 'linux' && packaged.delete('controls') && app.manifest.controls?.length) console.log('host/apple: controls omitted (control-metadata): only Xcode extracts their App Intents metadata');
  if (args.includes('--watchos') && stdMissing) { console.error(stdMissing); process.exitCode = 1; return; }
  if (args.includes('--watchos')) return buildWatch(app, args, { runApple, appleArtifacts, appleBuildLock, receipt, buildParent: args => main(args, true) });
  const { optimize, profile: productionProfile } = appleProduction(app, ios ? 'ios' : 'macos', args);
  // What the manifest and the app's files refuse is said before Cargo: an app with an update store ships into a stream, so the bake refuses a production
  // build without its receipt; packaging refuses a missing icon (assets.mjs). A Mac App Store build has no store (LLP 1030.005 D3; the bake reads EXACT_APPSTORE).
  const store = `deploy.store.${ios ? 'ios' : 'macos'}`, streamed = !appstore && app.manifest.deploy?.store?.[ios ? 'ios' : 'macos'] !== '0'; if (appstore) process.env.EXACT_APPSTORE = '1'; else delete process.env.EXACT_APPSTORE;
  const refused = [...(distribution && streamed && !process.env.EXACT_UPDATE_RECEIPT && process.env.EXACT_UPDATE_GENESIS !== '1' ? [`${app.name}: what is distributed bakes production trust, and with an update store (${store} is not "0") it belongs to a stream: set EXACT_UPDATE_RECEIPT to its authenticated publisher receipt (scripts/deploy.mjs), or EXACT_UPDATE_GENESIS=1 to start a new stream`] : []), ...appleRefusals(app, tv ? 'tvos' : ios ? 'ios' : 'macos', { archive: distribution })];
  const sdkName = appleSdkName(tv ? 'tvos' : ios ? 'ios' : 'macos', device); // the SDK this build compiles with
  if (process.platform === 'darwin' && compilesSwiftHost(args)) refused.push(...[xcodeRefusal(sdkName)].filter(Boolean));
  // Everything known before Cargo is said in one run (LLP 1156.006.000 D7): Rust's std for the target first, and the
  // Hermes bundle the bake would stop on only after the others were fixed.
  if (stdMissing) refused.unshift(stdMissing);
  const hermesEarly = ios && existsSync(resolve(app.dir, 'app.ts')) && process.env.EXACT_JS_ENGINE !== 'stub' && hermesBundle(rustTarget, process.env);
  if (hermesEarly && !hermesEarly.installed) refused.push((await import('../../scripts/exact.mjs')).hermesRefusal(hermesEarly, process.env));
  if (refused.length) { console.error(refused.join('\n')); process.exitCode = 1; return; }
  const noLive = args.includes('--no-live'), forceRebuild = args.includes('--rebuild'), wantLogs = args.includes('--logs'), wantPick = args.includes('--pick');
  if (!ios && (wantLogs || wantPick)) { console.error(`${wantLogs ? '--logs' : '--pick'} is for iOS/tvOS simulator launches (--ios)`); process.exitCode = 1; return; }
  if (args.includes('--run') && !noLive && !device && !distribution && !unsigned && !ipa && !args.includes('--json') && process.env.EXACT_UPDATE_TRUST !== 'production' && !launchEnv.EXACT_DEV_PLAN) {
    const live = await discoverDevLoop(app.dir);
    if (live) { launchEnv = { ...launchEnv, EXACT_DEV_PLAN: live.url }; console.error(`host/apple: connecting to running dev loop at ${live.url} (--no-live for standalone)`); }
  }
  let chosenSim = null;
  if (ios && !device && !ipa && !args.includes('--no-install') && !args.includes('--prebuild')) {
    chosenSim = await resolveHumanSimulator(args.includes('--sim') ? args[args.indexOf('--sim') + 1] : undefined, {
      tv, app: app.id, dir: app.dir, hint: '--sim <udid|name> (or EXACT_SIM)', forcePick: wantPick,
      interactive: (args.includes('--run') || wantPick) && canPromptInteractive(args),
    });
    if (!chosenSim) return; // cancelled interactive picker
  }
  if (!existsSync(resolve(app.target, 'apple-swift'))) { const room = freeSpace(app.dir); if (room && room.gb < ROOM_GB) console.warn(`host/apple: a first build here; ${room.text}`); } // a cold build (LLP 1156.000 D3)
  // A build of this app already running (a --prebuild's) is waited for, as test and agent wait for it, and a background
  // build's failure is said by the next build (scripts/agent-build.mjs `waitForBuild`, `reportPrebuild`).
  const running = !lockHeld && !args.includes('--prebuild') && existsSync(appleArtifacts(app).lock);
  const prebuilt = existsSync(resolve(app.dir, '.exact', `${tv ? 'tvos' : ios ? 'ios' : 'macos'}-prebuild.json`));
  const agentBuild = running || prebuilt || args.includes('--prebuild') ? await import('../../scripts/agent-build.mjs') : null;
  if (running) await agentBuild.waitForBuild(app);
  if (prebuilt) await agentBuild.reportPrebuild(app, args);
  if (args.includes('--prebuild')) { process.exitCode = await agentBuild.prebuild(app, args); return; } // LLP 1116.003 D1.2
  const gallery = process.env.EXACT_UPDATE_TRUST !== 'production' && !tv && (args.includes('--widget-gallery') || process.env.EXACT_WIDGET_GALLERY === '1');
  // An entry of either kind (a widget, a Live Activity) is the extension, the shared framework, the App Group and
  // the Keychain group (LLP 1126.001 WP13); tvOS has none of them.
  let widgets = !tv && (ios ? hasEntries(app) : platformWidgetEntries(app, 'macos').length > 0);
  // Another build may take the claim first after that wait: this one waits again rather than refusing as busy.
  const release = lockHeld ? () => {} : awaitBuildOutput(app, appleArtifacts(app, { optimize }).lock, () => console.error(`waiting for the Apple build of ${app.name} already running`));
  const cleanup = [], beside = [], background = []; let aborted = false, stopPackages = () => {}; // what to remove, and the steps started beside the build, when it ends
  try {
  if (!forceRebuild && chosenSim && canFastSimulatorRun(args, { ios, device, tv, ipa, unsigned, production: process.env.EXACT_UPDATE_TRUST === 'production', distribution, packaged, gallery })) {
    const fast = await tryFastSimulatorRun({ app, dev: chosenSim, args, launchEnv, install });
    if (fast.handled) return;
  }
  const crate = app.crate(ios ? 'ios' : 'macos');
  const modules = app.modulesFor(tv ? 'tvos' : ios ? 'ios' : 'macos', tv ? 'ios' : undefined); // tvOS builds the iOS shell’s Swift sources.
  const gpuCrate = app.crate('gpu');
  const hasGpu = app.hasGpu;
  let ph, prof;
  let sha1 = unsigned ? '-' : device ? (() => {
    ph = ipa ? null : phone(args.includes('--phone') ? args[args.indexOf('--phone') + 1] : undefined, { tv });
    // Refuse missing widget groups or browser approval before building; final signing checks again.
    const required = [...browserEntitlements({ ...app, widgetTV: tv }, distribution), ...memoryEntitlements({ ...app, widgetTV: tv })];
    const pair = widgets || (!tv && app.manifest.share_target) ? entryProfiles({ app, udid: ph?.udid, phoneName: ph?.name, required }) : null;
    prof = pair?.app ?? profile(ph?.udid, app.id, required, { phoneName: ph?.name });
    return identity(prof.team, { profiles: [prof, pair?.extension, pair?.share, ...(!tv && packaged.has('watch') ? watchProfiles({ app, udid: ph?.udid, like: prof }) : [])].filter(Boolean) });
  })() : ios ? '-' : appstore ? (args.includes('--ad-hoc') ? '-' : process.env.EXACT_APPSTORE_ID ?? null) : (distribution ? process.env.EXACT_DEVELOPER_ID ?? null : macIdentity());
  const embedOnly = appleEmbedOnly(args);
  if (!ios && sha1 === '-') widgets = false;
  if (!ios && !embedOnly) macSigning(app, null, { unsigned, current: sha1, release: process.env.EXACT_UPDATE_TRUST === 'production' || distribution, distribution, store: appstore ? 'appstore' : null, preflight: true, log: () => {} });
  let macWidgets = null;
  const dylib = `lib${gpuCrate.replace(/-/g, '_')}.dylib`;
  // One load name lets the Swift presenter serve every app.
  const loadName = 'libexact_gpu.dylib';
  // Each GPU module is signed before the bake binds its digest (LLP 1009 D6).
  const moduleDylibs = gpuModules(app.manifest, ios ? (tv ? 'tvos' : 'ios') : 'macos').map(({ name }) => ({
    framework: `ExactGpu_${name.replace(/-/g, '_')}`, built: `lib${app.crate(`gpu-${name}`).replace(/-/g, '_')}.dylib`, load: `libexact_gpu_${name.replace(/-/g, '_')}.dylib` }));
  const gpuArtifacts = [...(hasGpu ? [{ built: dylib, load: loadName, framework: 'ExactGpu' }] : []), ...moduleDylibs];
  const preparedGpu = new Map();
  const webLoadName = 'libexact_web.dylib', videoLoadName = 'libexact_video.dylib';
  const soundLoadName = 'libexact_sound.dylib', svgLoadName = 'libexact_svg.dylib';
  const webBuildDir = mkdtempSync(resolve(tmpdir(), 'exact-webarm-'));
  cleanup.push(webBuildDir);
  const webBuilt = resolve(webBuildDir, webLoadName);
  const t0 = Date.now(); buildStep('cargo');
  const target = ios ? (tv ? tvTarget : device ? 'aarch64-apple-ios' : iosTarget) : bakeTarget('macos');
  const library = prepareLibrary(app.dir, target); // a package's prebuilt framework (LLP 1154 D3), fetched and checked before Cargo
  const attach = !tv && !device && !distribution && !ipa && !developmentArchive && !embedOnly && !args.includes('--host') && (process.env.EXACT_UPDATE_TRUST ?? 'development') === 'development'; // agent attach (LLP 1012.000 D2): a Mac or iOS simulator app built here to run, never one packaged or embedded, the embedding fixture, a device's or an Apple TV's
  const stampSdk = { sdk: sdkName, sdkVersion: designCompatible(app, ios ? 'ios' : 'macos') ? COMPATIBLE_SDK[ios ? 'ios' : 'macos'] : null, purpose: attach ? 'local-development' : null }; // the SDK the link records
  const destination = ios ? (tv ? (device ? 'tvos' : 'tvos-simulator') : device ? 'ios' : 'ios-simulator') : 'macos';
  const sdk = read('xcrun', ['--sdk', sdkName, '--show-sdk-path']).stdout.trim();
  const targets = deploymentTargets(app), compiled = compiledTargets(app);
  // The filter pictures' kernels (iOS; `SvgFilterMetal`), for the bundle,
  // when Xcode's Metal toolchain is installed.
  const svgFilterBuilt = ios ? svgFilterLibrary(sdkName, compiled.ios, resolve(webBuildDir, svgFilterLibraryName)) : null;
  // No SDKROOT: each Cargo call asks xcrun for its target's own (scripts/cargo-check.mjs `appleCargo`).
  const cargoEnv = {
    ...developmentBuildEnv(),
    EXACT_WATCH_SYNC: ios && !tv && watchSyncSelected(app) ? '1' : '0',
    EXACT_WIDGET_GALLERY: gallery ? '1' : '0',
    EXACT_APPLE_EXTENSIONS: [...packaged].join(','),
    // An iOS build's Mac side is its build scripts and proc macros: the host's target, as every cargo call's.
    MACOSX_DEPLOYMENT_TARGET: ios ? process.env.MACOSX_DEPLOYMENT_TARGET || HOST_MACOS : targets.macos,
    ...(ios ? tv ? { TVOS_DEPLOYMENT_TARGET: compiled.ios } : { IPHONEOS_DEPLOYMENT_TARGET: compiled.ios } : {}),
  };
  const built = () => ({ target: destination, trust: cargoEnv.EXACT_UPDATE_TRUST, signing: sha1 && sha1 !== '-' ? sha1 : 'ad-hoc' }); // `--json`'s object (help.mjs `jsonBuilt`)
  // Outside apps receive these profiles through injectedProfiles (LLP 1036.001 D1).
  const production = cargoEnv.EXACT_UPDATE_TRUST === 'production';
  const frameworkBundles = ios && (production || embedOnly);
  const frameworkPlatform = tv ? (device ? 'AppleTVOS' : 'AppleTVSimulator') : device ? 'iPhoneOS' : 'iPhoneSimulator';
  const cargoProfile = production ? productionProfile : HOST_DEV;
  // host-dev says `incremental = true`, and Cargo lets an inherited
  // CARGO_INCREMENTAL=0 (another project's shell setup) overrule the profile:
  // a touched kernel line then recompiles it whole, 17 s for 6 (an M5 Pro).
  // The profile is this build's choice, so it keeps it and says so, as
  // developmentBuildEnv does an inherited RUSTUP_TOOLCHAIN.
  if (cargoProfile === HOST_DEV && cargoEnv.CARGO_INCREMENTAL === '0') {
    console.error('ignoring CARGO_INCREMENTAL=0: a host-dev build compiles incrementally (Cargo.toml)');
    cargoEnv.CARGO_INCREMENTAL = '1';
  }
  const cargoLibDir = resolve(app.target, target, cargoProfile);
  // Named Cargo products can alias in external workspaces or two checkouts
  // sharing a target. Claim those names through bake-and-capture only.
  let bakedPlan, paths, swiftNames;
  const development = cargoEnv.EXACT_UPDATE_TRUST === 'development' && args.includes('--url') ? developmentAdmission(app, launchEnv.EXACT_DEV_PLAN) : null;
  cargoEnv.EXACT_BAKE_OUTPUT = !ios && unsigned ? resolve(bakeOutput(app, cargoEnv), 'unsigned') : bakeOutput(app, cargoEnv);
  const hermes = ios && existsSync(resolve(app.dir, 'app.ts')) && cargoEnv.EXACT_JS_ENGINE !== 'stub' && hermesBundle(target, cargoEnv);
  if (hermes && !hermes.installed) throw new Error((await import('../../scripts/exact.mjs')).hermesRefusal(hermes, cargoEnv));
  // What the bake is expected to decide (the manifest's store level). The
  // shared Swift scratch is the same whatever it decides; the composition and
  // capture directory name the Swift host's environment before the bake ends.
  const expected = appleArtifacts(app, { destination, trust: cargoEnv.EXACT_UPDATE_TRUST, optimize: production ? optimize : 'speed', unsigned: !ios && unsigned });
  const swiftBuildRoot = widgets ? resolve(expected.swift, 'widgets') : expected.swift;
  // Native packages and modules compile the same with or without widgets (nothing of theirs imports ExactKit): their
  // module cache and kept modules are the destination's, shared by both scratches and by every app built for it.
  const packagesRoot = expected.swift;
  // A development build compiles the Swift host as it compiles its Rust
  // (`host-dev`): optimized, but file by file and incrementally, so an edited
  // Swift file is a 3-second build and not the whole module's 45 (an M4; LLP
  // 1036.000 §6). SwiftPM compiles that way only in its debug configuration,
  // so the optimization is asked for on top of it. A production bake and
  // what is distributed keep the whole-module build, the smaller and faster.
  const swiftWhole = production || distribution;
  // One `swift build` per product: given two `--product` flags SwiftPM
  // builds only the last; the second build is incremental and quick.
  // A development archive (--development) ships no dSYM, so SwiftPM writes no debug info for dsymutil to gather (~5 s).
  const swiftArgs = ['build', '-c', swiftWhole ? 'release' : 'debug', '--scratch-path', swiftBuildRoot, ...(swiftWhole ? [] : ['-Xswiftc', '-O', ...appleDeadStrip]), ...(args.includes('--development') ? ['-debug-info-format', 'none'] : []),
    ...(production && optimize === 'size' ? ['-Xswiftc', '-Osize', '-Xswiftc', '-Xfrontend', '-Xswiftc', '-internalize-at-link'] : [])], executableLink = [];
  // The app's own `minimumOS` when the compiles are the floor's: recorded in each product after its link (recordMinimumOS).
  let recordedMinimum = null;
  if (ios) {
    swiftArgs.push(
      '--triple', iosTripleFor(app, device, tv, compiled.ios),
      '--sdk', sdk,
      '-Xcc', '-isysroot', '-Xcc', sdk,
      '-Xlinker', '-syslibroot', '-Xlinker', sdk,
      // SwiftPM leaves SDKROOT naming the *host* SDK — it compiled Package.swift
      // for macOS — in the environment of every tool it then spawns, and its link
      // step drives clang with `--sysroot`, which is not the flag clang reads on
      // Darwin: with no `-isysroot` of its own clang takes SDKROOT instead and
      // links an iPhone target against a MacOSX sysroot. Naming it explicitly at
      // the linker driver is what closes it (`-Xcc` reaches only compiles).
      '-Xswiftc', '-Xclang-linker', '-Xswiftc', '-isysroot',
      '-Xswiftc', '-Xclang-linker', '-Xswiftc', sdk,
    );
    // `designRequiresCompatibility`: the link records the iOS 18 SDK (macOS's
    // case below says why); this later `-platform_version` wins.
    if (designCompatible(app, 'ios')) swiftArgs.push('-Xlinker', '-platform_version', '-Xlinker', destination, '-Xlinker', targets.ios, '-Xlinker', COMPATIBLE_SDK.ios);
    // Compiled for the floor (`compiledTargets`), the executable still records the app's `minimumOS`: written into its
    // LC_BUILD_VERSION once it is linked (recordMinimumOS). As a `-platform_version` among the products' link flags it
    // made SwiftPM compile the whole host again whenever the minimum differed from the last build's (~33 s on a Linux
    // builder, expo/exact-build#176), so every product links with every app's arguments.
    else if (compiled.ios !== targets.ios) recordedMinimum = targets.ios;
  } else {
    // The same `--sysroot` on macOS: clang reads no SDK version from it, so the link recorded
    // the deployment target as the SDK (`sdk 14.0`), and AppKit, which keys its macOS 26 design
    // on the recorded SDK, drew every Exact app as on macOS 14; `-isysroot` records the SDK. The
    // triple carries `minimumOS`, as iOS's does: SwiftPM otherwise links at Package.swift's 14.
    swiftArgs.push('--triple', `${macTriple}${targets.macos}`, '-Xswiftc', '-Xclang-linker', '-Xswiftc', '-isysroot', '-Xswiftc', '-Xclang-linker', '-Xswiftc', sdk);
    // `designRequiresCompatibility`: the earlier design, by the one lever macOS
    // 27 keeps (it ignores UIDesignRequiresCompatibility) — the link records
    // the macOS 15 SDK, the last before the new design; this later
    // `-platform_version` wins over the driver's.
    if (designCompatible(app, 'macos')) swiftArgs.push('-Xlinker', '-platform_version', '-Xlinker', 'macos', '-Xlinker', targets.macos, '-Xlinker', COMPATIBLE_SDK.macos);
  }
  // SwiftPM compiles Package.swift itself for macOS before applying the iOS product triple; an iPhone
  // SDKROOT in its environment, set here or inherited, breaks that host manifest compile ("Invalid manifest").
  // The target SDK stays in the explicit Swift arguments.
  const launchPartsDir = writeLaunchParts(pkg, app), swiftEnv = (libDir, composition, link = 'all') => withoutSdkRoot({
    ...process.env, ...(launchPartsDir ? { EXACT_LAUNCH_PARTS: launchPartsDir.slice(pkg.length + 1) } : {}),
    EXACT_APPLE_INTENT_FILES: !tv && Object.values(app.manifest.intents?.tools ?? {}).some(f => (!f.doors || f.doors.includes('apple')) && Object.values(f.parameters ?? {}).some(p => p.type === 'file')) ? '1' : '0',
    EXACT_WATCH_SYNC: ios && !tv && watchSyncSelected(app) ? '1' : '0',
    EXACT_WIDGET_GALLERY: gallery ? '1' : '0', EXACT_ATTACH: attach ? '1' : '0',
    EXACT_APPLE_LINK: link, EXACT_UPDATE_TRUST: cargoEnv.EXACT_UPDATE_TRUST ?? 'development', // LLP 1047.001 D4 (link.mjs); a production build compiles no inspect mode (Package.swift)
    ...(tv ? { TVOS_DEPLOYMENT_TARGET: compiled.ios } : ios ? { IPHONEOS_DEPLOYMENT_TARGET: compiled.ios } : { MACOSX_DEPLOYMENT_TARGET: targets.macos }),
    // Package.swift's `platforms` entry, which is what SwiftPM compiles each target for (not --triple's OS version).
    ...(ios || tv ? { EXACT_IOS_DEPLOYMENT: compiled.ios } : {}),
    // Under the native build system the launch modules and ExactIOS compile at the app's minimum (Package.swift), so
    // the host shares the floor's compile (compiledTargets). Empty elsewhere, so a value left in the shell never applies.
    EXACT_LAUNCH_PARTS_TARGET: launchPartsDir && (ios || tv) && process.platform === 'linux' ? iosTripleFor(app, device, tv) : '',
    EXACT_LIB_DIR: libDir,
    EXACT_LIB: crate.replace(/-/g, '_'),
    EXACT_APP_COMPOSITION: composition,
  });
  // ExactKit is the same for every app and needs nothing of this one's Rust,
  // so its compile starts here and runs beside the bake; only the link waits
  // for the archive. Another app's build compiling the same scratch is
  // SwiftPM's own lock's; the claim below is the link's. `--embed` alone
  // builds no ExactKit/ExactIOS executable.
  cargoEnv.EXACT_FORMA_SWIFT = wantsSwiftNames(app, modules.apple, embedOnly) ? '1' : '0';
  // The compiler, by its version: part of the name of what is kept from one build to the next.
  const swiftc = read('xcrun', ['--sdk', sdkName, 'swiftc', '--version']).stdout ?? '';
  // Where SwiftPM puts its products, once it has been asked (below).
  const binAnswer = resolve(swiftBuildRoot, `bin-path-${createHash('sha256').update(JSON.stringify([swiftc, swiftArgs])).digest('hex').slice(0, 16)}`);
  // The simulator's entitlements go in its text section (below), padded for a repack base (sections.mjs reserveEntitlements).
  const entitlementsFile = (scratch, p) => resolve(scratch, `${p}-entitlements.plist${reservesPlan() ? '.reserved' : ''}`);
  const entitledArgs = (scratch, p) => ios && !device ? ['-Xlinker', '-sectcreate', '-Xlinker', '__TEXT', '-Xlinker', '__entitlements', '-Xlinker', entitlementsFile(scratch, p)] : [];
  // A development build whose last link in this scratch was this app's starts the product's build here, where
  // it only started ExactKit's compile: when the bake leaves the archive as it was, that build is the link,
  // and the half second SwiftPM takes to find nothing to do is spent beside Cargo, not after it. It holds the
  // link's claim from here; with another app linking, or anything else, the build is as it was. It links the
  // capabilities that link did (`<product>.linked`), since this build's are known only once the bake ends.
  const sole = args.includes('--host') ? null : ios ? 'ExactIOS' : 'ExactMac';
  const widgetCore = widgets ? prepareWidgetCore({ directory: resolve(pkg, '.build/widget-core'), swiftBuildRoot, swiftArgs, swiftc, triple: moduleTripleFor(app, ios, device, tv, compiled), device, platform: ios ? 'ios' : 'macos' }) : null;
  const coreFrameworkBuilt = widgetCore && existsSync(resolve(widgetCore.xcframework, 'Info.plist'));
  // A widget build links ExactCore as a framework (`sharedWidgetCore`), which an app's first build of a set
  // of ExactCore sources does not have yet. ExactKit is compiled against that framework only: an ExactCore
  // module built from source in this scratch would stay among SwiftPM's products and be found before the
  // framework, and ExactKit would be compiled against one ExactCore while the app links another. So with no
  // framework yet ExactKit is left to the product build. A module an older build left goes here, through
  // this compiler's and arguments' answer file, and again before the product builds, from the products'
  // directory itself, which other arguments share.
  if (widgetCore && existsSync(binAnswer)) dropLeftoverCore(readFileSync(binAnswer, 'utf8'));
  const earlyEnv = (link = 'all') => ({ ...swiftEnv(expected.capture, expected.composition, link),
    ...(coreFrameworkBuilt ? { EXACT_CORE_FRAMEWORK: relative(pkg, widgetCore.xcframework) } : {}) });
  const early = (() => {
    if (widgets || embedOnly || cargoProfile !== HOST_DEV || !sole || !existsSync(binAnswer)) return null;
    const bin = readFileSync(binAnswer, 'utf8');
    let was = null;
    try { was = JSON.parse(readFileSync(resolve(bin, `${sole}.linked`), 'utf8')); } catch { return null; }
    if (JSON.stringify(was.launchFrameworks) !== JSON.stringify(appleLaunchFrameworks(destination, sole)) || was.intents || (was.library ?? null) !== (library?.sha256 ?? null) || was.libDir !== expected.capture || was.lib !== crate.replace(/-/g, '_') || typeof was.link !== 'string' || !existsSync(resolve(bin, sole)) || !existsSync(resolve(expected.capture, `lib${was.lib}.a`))) return null;
    if (ios && !device && !existsSync(entitlementsFile(expected.scratch, sole))) return null;
    if (was.plan && !existsSync(resolve(expected.scratch, 'plan/app.hbc'))) return null;
    let claim;
    try { claim = claimBuildOutput(app, expected.swiftLock); } catch { return null; }
    const step = startApple('swift', [...swiftArgs, ...executableLink, ...appleLaunchLinkArgs(destination, sole), ...entitledArgs(expected.scratch, sole), ...appleLinkArgs(library, ios), ...planArgs(was.plan && resolve(expected.scratch, 'plan')), '--product', sole], resolve(webBuildDir, 'swift-compile.log'),
      { cwd: pkg, env: swiftEnv(expected.capture, expected.composition, was.link) });
    beside.push(step);
    return { claim, step };
  })();
  const hostCompile = embedOnly || early || (widgetCore && !coreFrameworkBuilt) ? null : startApple('swift', [...swiftArgs, '--target', 'ExactKit'], resolve(webBuildDir, 'swift-compile.log'),
    { cwd: pkg, env: earlyEnv() });
  if (hostCompile) beside.push(hostCompile);
  // The host's two Rust modules (SVG islands, Canvas 2D on the GPU) are the
  // same for every app too, and start with it, in the app's profile: at
  // `release` the kernel went through one codegen unit and thin LTO, 27 of
  // the 35 s a touched kernel line cost (LLP 1036.000 §5, §7). Their build
  // directory is their own, since Cargo runs one build at a time in a
  // directory and they would wait for the whole bake; what they share is
  // compiled once. Unstripped: Xcode 27's strip leaves the SVG dylib with
  // a mis-aligned LINKEDIT string pool that dyld refuses (as Cargo.toml says
  // of build scripts) and the iOS canvas module unloadable the same way
  // (2026-09-30); that crate's build.rs omits its local symbols (-Wl,-x).
  // The canvas module's shaders are Metal libraries compiled at build time:
  // without Xcode's Metal toolchain there is none, and Core Graphics draws.
  const moduleTarget = resolve(process.env.CARGO_TARGET_DIR ?? resolve(root, 'target'), 'apple-modules');
  const moduleLibDir = resolve(moduleTarget, target, cargoProfile);
  mkdirSync(moduleTarget, { recursive: true });
  startSweep(moduleTarget);
  const metalTools = metalVersion('macosx'), metal = metalTools.status === 0;
  if (!metal && metalRequired()) throw new Error(`host/apple: no Metal toolchain, and EXACT_APPLE_METAL_REQUIRED=1: the Canvas 2D GPU module needs it. ${metalToolchainInstructions()}`);
  if (!metal) console.warn(`host/apple: no Metal toolchain, so no Canvas 2D GPU module: canvases draw with Core Graphics. ${metalToolchainInstructions()}`);
  // A development build takes a module some checkout of this machine has
  // already compiled from these bytes, and keeps each one it compiles itself
  // (modules.mjs): a fresh checkout's first build is 106 → 79 s on the M4.
  const moduleEnv = { ...process.env, ...cargoEnv, [`CARGO_PROFILE_${cargoProfile.toUpperCase().replace(/-/g, '_')}_STRIP`]: 'false' };
  const kept = cargoProfile === HOST_DEV ? keptModules({ root, moduleTarget, target, profile: cargoProfile, env: moduleEnv, sdk, metal: metalTools.stdout }) : null;
  const moduleLib = {};
  // A fresh build directory takes registry and checkout crates already compiled on this machine.
  // Cargo checks each fingerprint before reuse (crates.mjs).
  const keptRegistry = cargoProfile === HOST_DEV ? keptCrates({ root, env: moduleEnv, profile: cargoProfile, app: { dir: app.dir, workspace: app.workspace } }) : null;
  const crateDir = keptRegistry && app.manifest.variant ? appleVariantBuildDir(app, moduleEnv) : app.target;
  keptRegistry?.take(crateDir, 'app');
  const buildModules = (crates, log) => {
    const started = Date.now(), compile = crates.filter(crate => !(moduleLib[crate] = kept?.find(crate)));
    for (const crate of compile) moduleLib[crate] = resolve(moduleLibDir, `lib${crate.replaceAll('-', '_')}.dylib`);
    if (compile.length) keptRegistry?.take(moduleTarget, 'modules');
    const steps = compile.map(crate => { const step = startApple('cargo', dylibArgs(crate, cargoProfile, target, moduleTarget, resolve(root, 'Cargo.toml')), resolve(webBuildDir, log.replace(/\.log$/, `-${crate}.log`)), { env: moduleEnv }); beside.push(step); return step; });
    return { async done() { await Promise.all(steps.map(step => step.done())); for (const crate of compile) kept?.keep(crate, started); if (compile.length) keptRegistry?.keep(moduleTarget, 'modules', resolve(root, 'Cargo.lock')); } };
  };
  // A production binary whose plan is its own for good (store level 0) may
  // reach neither module, and then compiles neither: its build waits for the
  // bake to say (below). Every other build starts both now.
  const fixedPlan = production && expected.composition === 'embedded';
  cargoEnv.EXACT_APPLE_LINK = linksByPlan(production, args) ? 'plan' : 'all'; // what the archive links (link.mjs)
  const hostModules = embedOnly || fixedPlan ? null : buildModules(['exact-svg-raster', ...(metal ? ['exact-canvas-vello'] : []), ...(ios ? [] : ['exact-listen'])], 'host-modules.log'); // the listener: macOS's (LLP 1133.005 §8)
  const buildReceipt = contractLast(() => buildBake(app, ios ? 'ios' : 'macos', target, { env: cargoEnv, profile: cargoProfile, link: !args.includes('--embed'), prepareGpu(product, privacyManifest) {
    return prepareGpuProduct(product, { gpuArtifacts, sha1, app, privacyManifest, frameworkBundles, frameworkPlatform, ios, distribution, unsigned, preparedGpu });
  }, captureBake(dir, output, plan) {
    if (cargoEnv.EXACT_FORMA_SWIFT === '1') swiftNames = captureSwiftNames(dir, output, plan);
  }, capture(buildReceipt) {
    const composition = buildReceipt.compat.inputs?.store?.L === '0' ? 'embedded' : 'updating';
    paths = appleArtifacts(app, { destination, composition, trust: cargoEnv.EXACT_UPDATE_TRUST, optimize: production ? optimize : 'speed', unsigned: !ios && unsigned });
    mkdirSync(paths.namespace, { recursive: true });
    const capture = mkdtempSync(resolve(paths.namespace, '.capture-'));
    cleanup.push(capture);
    // SwiftPM links again whenever the archive is a new file, and a capture's copy of it was one on every build
    // (0.5 s with nothing changed). A development capture takes a product whose bytes the last one holds from it,
    // the same file; `held` says which bytes those were.
    const heldAt = resolve(paths.namespace, 'captured-products.json'), holds = {};
    let held = {};
    if (cargoProfile === HOST_DEV) try { held = JSON.parse(readFileSync(heldAt, 'utf8')); } catch { /* the first capture */ }
    const take = (source, file) => {
      const product = buildReceipt.products.find(p => p.path === source), was = resolve(paths.capture, file);
      holds[file] = product?.sha256 ?? null;
      if (product && held[file] === product.sha256 && existsSync(was) && statSync(was).size === product.bytes) linkSync(was, resolve(capture, file));
      else captureAppleProduct(buildReceipt, source, resolve(capture, file));
    };
    take(resolve(cargoLibDir, `lib${crate.replace(/-/g, '_')}.a`), `lib${crate.replace(/-/g, '_')}.a`);
    // GPU products are the signed copies prepareGpu made (the primary and each module).
    for (const m of gpuArtifacts) {
      const source = preparedGpu.get(m.built);
      if (frameworkBundles) { cpSync(dirname(source), resolve(capture, `${m.framework}.framework`), { recursive: true }); rmSync(resolve(capture, `${m.framework}.framework`, m.framework)); }
      take(source, frameworkBundles ? `${m.framework}.framework/${m.framework}` : m.built);
    }
    bakedPlan = readFileSync(resolve(cargoEnv.EXACT_BAKE_OUTPUT, `${ios ? 'ios' : 'macos'}-${target}.plan`));
    copyAppleStaticTrees(app.dir, capture, [['assets', 'assets'], ['deck', 'deck']]);
    thinTextures(capture, buildReceipt.compat.inputs.textureFamily); // the one family the bake's roster kept, if it thinned
    copyAppleStaticTrees(resolve(cargoEnv.EXACT_BAKE_OUTPUT, `${ios ? 'ios' : 'macos'}-${target}.entries`), capture, [['plans', 'plans'], ['typescript', 'typescript'], ['activities', 'activities']]);
    copyShaders(app, resolve(capture, 'shaders'));
    // The MSL development runs recorded, compiled for this SDK (shader-libraries.mjs).
    bundleShaderLibraries(app, sdkName, capture, gpuArtifacts);
    if (buildReceipt.rust) copyStaticTreeIfPresent(buildReceipt.rust, resolve(capture, 'rust'));
    verifyBakeFiles(buildReceipt.compat, bakedPlan, listAssets(capture, true, ['typescript']));
    placeAppleArtifact(capture, paths.capture);
    writeFileSync(heldAt, JSON.stringify(holds));
  } }));
  const libDir = paths.capture;
  const bakedCompat = buildReceipt.compat;
  if (packaged.has('notifications')) assertNotificationServiceGrants(notification, bakedCompat.inputs?.grantCeiling);
  // What only a macOS provisioning profile authorizes (LLP 1133.010 D7), resolved with the widgets' signing: one
  // profile, one team, the identity of that team.
  const signing = ios ? null : macSigning(app, bakedCompat, { unsigned, current: sha1, widgets: macWidgets, release: production || distribution, distribution, store: appstore ? 'appstore' : null, sandboxed: args.includes('--sandbox') });
  const provisioning = signing?.provisioning ?? null;
  if (signing) { sha1 = signing.sha1; macWidgets = signing.widgets; widgets = !!macWidgets; }
  // What this Apple destination derives from the grants: the bake's, less what tvOS has not, and the host events its signed grants let packages take (LLP 1133.001.000 D2).
  const appleReach = modulePlist(app, tv ? tvReach(bakedCompat.reach) : bakedCompat.reach, tv ? 'tvos' : ios ? 'ios' : 'macos', buildReceipt.graph.extensions, buildReceipt.graph.contractSources, (line) => signsGrant(line, bakedCompat, ios ? undefined : provisioning));
  const level = bakedCompat.inputs?.store?.L;
  if (!['0', 'A'].includes(level)) throw new Error(`host/apple: unsupported baked store level ${level}`);
  const composition = level === '0' ? 'embedded' : 'updating';
  console.log(`host/apple: baked L=${level}; Swift ${composition} composition`);
  // The app's GPU module (LLP 1009 D2): a dylib beside the executable (in
  // the bundle's Frameworks on iOS), loaded on demand by the presenter.
  const gpuNote = [...(hasGpu ? [dylib] : []), ...moduleDylibs.map(m => m.built)].join(', ') || 'no GPU crate';
  // --embed (LLP 1031 D10, LLP 1031.000): complete brownfield artifact directory under paths.embed.
  // Static-only apps compile zero Swift; apps with arms, native modules or widgets build only those artifacts.
  const { link: appleLink, products: swiftCapabilities } = appleComposition(buildReceipt.graph, linksByPlan(production, args), app.manifest.link, bakedCompat, developmentArchive);
  const reaches = buildReceipt.graph.loads;
  const embedArms = embedOnly ? embedArmReach({ reaches, app, level }) : null;
  const settled = production && level === '0' && Array.isArray(reaches);
  const carries = (module) => embedArms ? embedArms.has(module) : (!settled || reaches.includes(module));
  const packages = appleImplementations(app.dir, tv ? 'tvos' : ios ? 'ios' : 'macos', buildReceipt.graph.extensions);
  const composing = modules.apple.length > 0 || packages.length > 0;
  const launchMods = launchModules(app.dir, app.manifest);
  const serviceDylibs = launchServices(launchMods, webBuildDir);
  const hasWeb = !tv && carries('web'), hasVideo = carries('video'), hasSound = carries('sound'), hasMidi = !tv && carries('midi'), hasSvg = carries('svg'), canvasGpu = metal && carries('canvas'), hasListen = !ios && carries('listen');
  const emitEmbed = (extra = {}) => writeEmbedBundle({ app, ios, device, tv, target, sdk, sdkName, triple: ios ? iosTripleFor(app, device, tv, compiled.ios) : moduleTripleFor(app, false), crate, libDir, paths, cleanup, buildReceipt, bakedCompat, bakedPlan, composition, optimize, production, distribution, appleLink, swiftCapabilities, gpuArtifacts, hasGpu, loadName, frameworkBundles, frameworkPlatform, svgFilterBuilt, svgFilterLibraryName, library, launchPartsDir, launchModuleNames: launchMods.map(m => m.name), alarm: ios && !tv && packaged.has('alarms') ? alarmActivity(packages) : null, appleReach, swiftc, linkRoot: paths.scratch, claimedDomains: claimedDomains(app), copyAppleGpuProducts, copyAppleStaticTrees, placeAppleArtifact, receipt, writeUsageStrings, usageKeys, runApple, ...extra });
  const embedNeedsSwift = ios && (hasWeb || hasVideo || hasSound || hasMidi || composing || serviceDylibs.length > 0 || widgets);
  if (embedOnly && embedNeedsSwift && process.platform === 'darwin') {
    const oldXcode = xcodeRefusal(sdkName);
    if (oldXcode) { console.error(oldXcode); process.exitCode = 1; return; }
  }
  if (embedOnly && !(ios && (embedNeedsSwift || hasSvg || canvasGpu))) {
    emitEmbed();
    if (args.includes('--json')) reportBuilt({ path: paths.embed, ...built() });
    return;
  }
  const t1 = Date.now(); buildStep('swift');
  // The host's loaded modules only where the plan can reach them (LLP 1047
  // D1's loaded tier; the bake's `loads`, by the runner's own rule for each):
  // a production binary at store level 0 runs the plan it was baked with and
  // no other, so a module that plan cannot reach is neither compiled nor
  // bundled. The canvas module alone is 3.9 MB of every bundle. Any other
  // build carries all four: a development plan or a later bundle may reach
  // one. Nothing is refused for a module left out: each loader says by name
  // that its module is absent, and a canvas then draws with Core Graphics.
  // @ref LLP 1098 D8 — the lock screen and Control Center show only a non-mixable playback session's media, and the audio
  // stops at the lock without the background mode: an app that claims the media session states both.
  const iosModes = app.manifest.host?.ios?.backgroundModes ?? [];
  if (ios && !tv && buildReceipt.graph.backgroundVideo && !(['playback', 'playback-mix'].includes(app.manifest.audio_session) && iosModes.includes('audio'))) throw new Error('host/apple: audiovisualBackgroundPlaybackPolicy="continuesIfPossible" needs `audio_session` set to "playback" or "playback-mix" and "audio" in `host.ios.backgroundModes` in app.json on iOS');
  if (ios && !tv && buildReceipt.graph.mediaSession && !(app.manifest.audio_session === 'playback' && iosModes.includes('audio'))) throw new Error('host/apple: a media session needs `audio_session: "playback"` and `"audio"` in `host.ios.backgroundModes` in app.json on iOS: the lock screen shows only a playback session\'s media');
  const leftOut = settled && !embedOnly ? ['canvas', 'svg', 'video', 'web', 'sound', 'midi', 'listen'].filter((module) => !reaches.includes(module)) : [];
  if (leftOut.length) console.log(`host/apple: the plan cannot change (production, store level 0) and reaches no ${leftOut.join(', ')} module: left out of this build`);
  const lateCrates = (fixedPlan || embedOnly) ? [...(carries('svg') ? ['exact-svg-raster'] : []), ...(canvasGpu ? ['exact-canvas-vello'] : []), ...(!ios && carries('listen') ? ['exact-listen'] : [])] : [];
  const lateModules = lateCrates.length ? buildModules(lateCrates, 'late-modules.log') : null;
  const env = swiftEnv(libDir, composition, appleLink);
  // The products: the standalone app, and with --host the sample host too
  // (LLP 1031 D10 — the fixture the smoke drives).
  const products = [ios ? 'ExactIOS' : 'ExactMac', ...(args.includes('--host') ? [ios ? 'ExactHostIOS' : 'ExactHostMac'] : [])];
  const product = products[0];
  const simulatorClip = ios && !device && !tv ? appClip(app) : null;
  if (simulatorClip) products.push('ExactClip');
  // The scratch is shared by every app of this destination (appleArtifacts);
  // `linkRoot` is this app's own, for what names it.
  const linkRoot = paths.scratch;
  mkdirSync(linkRoot, { recursive: true });
  const linkedPlan = buildReceipt.linkedPlan ? placeLinkedPlan(resolve(linkRoot, 'plan'), bakedPlan, readFileSync(resolve(cargoEnv.EXACT_BAKE_OUTPUT, `${ios ? 'ios' : 'macos'}-${target}.json`)), bakedCompat.id, readFileSync(resolve(buildReceipt.linkedPlan, 'app.hbc'))) : null;
  rmSync(resolve(paths.namespace, 'swift'), { recursive: true, force: true }); // the per-app scratch this replaced
  const binDir = mkdtempSync(resolve(paths.namespace, '.products-')); cleanup.push(binDir);
  // Every app of this scratch shares one ExactCore framework, whose binary holds the last app's archive: the claim on
  // the scratch is taken before it is linked and kept until the products link, and the app takes its own copy.
  const waitForSwift = () => awaitBuildOutput(app, paths.swiftLock, (owner) => console.log(`host/apple: waiting for the Swift build of ${owner} in ${swiftBuildRoot.replace(root + '/', '')}`));
  const widgetClaim = widgets ? waitForSwift() : null;
  // An iOS development core links reserved room and this app's plan is fitted into its copy (#477); a shipped one has none.
  const reserve = ios && !production && !distribution && !embedOnly && linkedPlan ? linkedPlan.dir : null;
  let core = null, shared = null;
  try {
    core = widgets ? sharedWidgetCore({ app, prepared: widgetCore, libDir, crate, env, runApple, linkedPlan, library, reserve: !!reserve }) : null;
    shared = core && { ...core, framework: placeCoreFramework(core.framework, resolve(binDir, 'ExactCore.framework'), app, ios ? 'ios' : 'macos', reserve) };
  } catch (error) { widgetClaim?.(); throw error; } finally { if (embedOnly) widgetClaim?.(); }
  if (shared) env.EXACT_CORE_FRAMEWORK = relative(pkg, shared.xcframework);
  // A Clip's executable name may also be its parent's or a sample host's.
  const clipBin = simulatorClip ? resolve(mkdtempSync(resolve(binDir, '.clip-')), simulatorClip.executable) : null;
  // Its object is linked into the products, so it compiles for their link target: the floor when the app's own minimum is
  // written after the link (`recordedMinimum`), or `ld` refuses an object newer than the link. Its generated code needs
  // only iOS 17 (intents.mjs `floor`); the metadata still reads the app's minimum.
  const intentOptions = { app, compat: bakedCompat, directory: resolve(linkRoot, 'intents'), sdkName, sdk, triple: moduleTripleFor(app, ios, device, tv, recordedMinimum ? compiled : targets), platform: ios ? 'ios' : 'macos', deployment: ios ? targets.ios : targets.macos, swiftc, runApple }, nativeIntents = [];
  let intents = embedOnly || tv || !packaged.has('intents') ? null : buildIntents(intentOptions);
  // The shared scratch links one app at a time: another app's build of this
  // destination waits here (seconds once ExactKit is compiled), and the
  // executable is in this build's private stage before the claim is let go.
  // The iframe arm (@ref LLP 1020 D3): the only artifact that links WebKit.
  // It is built beside the presenter but never linked into it; WebModule.swift
  // dlopens this file at the first iframe create commit.
  // `--sdk` and not a bare `xcrun`: xcrun exports SDKROOT for the tool it runs,
  // and the default is macosx — the same MacOSX-sysroot-for-an-iPhone-target the
  // presenter's link step hits above. The module cache stays in this app-owned
  // Swift scratch while the completed dylib remains invocation-private.
  const frameSources = appleFrameSources.map(f => resolve(root, 'host/apple/webarm', f)), ownArgs = (args) => args.filter(value => !frameSources.includes(value)), webArgs = ['--sdk', sdkName, 'swiftc', '-module-cache-path', resolve(packagesRoot, 'webarm-module-cache'), '-parse-as-library', '-emit-library', '-O', '-module-name', 'ExactWebArm', resolve(root, 'host/apple/webarm/WebArm.swift'), ...frameSources, '-o', webBuilt, '-framework', 'WebKit', '-framework', 'PDFKit']; // its other sources, a partitioned frame's browser, every frame's windows, dialogs and downloads, its pictures, a local PDF's view and its automation, its guest's inspector and its prints (LLP 1020.002), a page's given files (LLP 1020.001 D7), the other arms' arguments drop
  if (ios) {
    webArgs.push('-target', iosTripleFor(app, device, tv, compiled.ios), '-sdk', sdk);
  } else {
    webArgs.push('-target', `${process.arch === 'arm64' ? 'arm64' : 'x86_64'}-apple-macos${targets.macos}`);
  }
  // An arm is compiled once per sources, arguments and compiler, and kept in the
  // scratch path (rebuilt every time, two cost 93 s of a build at load 120): the
  // Host arms are shared; an app's module artifact stays in its own directory.
  // Each is written under this process's name and renamed because another build may
  // compile it concurrently; a cached copy is marked used so `evictArms` keeps it.
  const snapshot = snapshotSources(modules.apple, resolve(webBuildDir, 'module-sources')); if (modules.apple.length) console.log(`host/apple: the app's Swift modules compile as they are now (${modules.apple.length} copied); an edit from here on needs another build`);
  { const folder = moduleDirectory(app.dir, tv ? 'tvos' : ios ? 'ios' : 'macos'), serviceFolder = notificationServiceDirectory(app), below = (d, depth = 0) => depth > 3 || d === serviceFolder ? [] : readdirSync(d, { withFileTypes: true }).flatMap(e => e.isDirectory() && !/\.(xcframework|framework|bundle|app)$/.test(e.name) ? below(resolve(d, e.name), depth + 1) : e.isFile() && depth && e.name.endsWith('.swift') ? [resolve(d, e.name)] : []); const skipped = existsSync(folder) ? below(folder) : []; if (skipped.length) console.warn(`host/apple: ${skipped.length} Swift file${skipped.length === 1 ? '' : 's'} below ${relative(app.dir, folder)} ${skipped.length === 1 ? 'is' : 'are'} not compiled (${skipped.slice(0, 4).map(f => relative(folder, f)).join(', ')}${skipped.length > 4 ? ', …' : ''}): a module's Swift is the folder's own files, not its subfolders' (LLP 1156.002 D10)`); }
  // Where a module's Swift packages compile (LLP 1133.001 D5), this build's own: an arm's key names it `<packages>`.
  const packageDir = resolve(webBuildDir, 'packages');
  // A roster probe route's packages compile for its own target, in a directory of its own (`rosterRoutes`).
  const packageTargets = new Map([[packageDir, [sdkName, ios ? ['-target', moduleTripleFor(app, true, device, tv), '-sdk', sdk] : ['-target', moduleTripleFor(app, false)]]]]);
  const armKeyOptions = (built, extra = '') => ({ built, snapshot, packageDir, packageDirs: [...packageTargets.keys()], linkRoot, swiftc, extra, root, appDir: app.dir, swiftRootDir: swiftRoot(app) });
  const arm = (args, source, built, extra = '', own = false, optional = false, prepare = null) => { // optional: placing a failed one answers its log's path
    args = armArgs(args, built); const sources = [].concat(source), key = armSourceKey(args, sources, armKeyOptions(built, extra));
    const dir = resolve(own ? linkRoot : packagesRoot, 'arms'), cached = resolve(dir, `${key}-${basename(built)}`);
    try { const now = new Date(); utimesSync(cached, now, now); copyFileSync(cached, built); return Object.assign(async () => true, { cached }); } catch {} // none, or evicted meanwhile
    mkdirSync(dir, { recursive: true });
    const start = () => {
      if (aborted) throw new Error('host/apple: build aborted');
      const making = armOutput(dir, key, built), log = resolve(webBuildDir, `arm-${beside.length}.log`);
      const compile = startApple('xcrun', args.map(a => a === built ? making : a), log, { authored: snapshot.authored });
      beside.push(compile); return { making, log, compile };
    };
    const running = prepare ? Promise.resolve(prepare()).then(start) : Promise.resolve(start());
    running.catch(() => {}); background.push(running);
    return Object.assign(async () => {
      const { making, log, compile } = await running;
      if (!await compile.done({ repeated: optional })) return log;
      copyFileSync(making, built);
      if (!prepare || armSourceKey(args, sources, armKeyOptions(built, extra)) === key) { renameSync(making, cached); evictArms(dir, basename(built)); }
      rmSync(dirname(making), { recursive: true, force: true }); return true;
    }, { cached }); // its copy's path: a probe's roster is kept beside it
  };
  const arms = [];
  // tvOS has no WebKit, so no iframe arm there.
  if (hasWeb) arms.push(arm([...webArgs, ...(!production && !distribution ? ['-D', 'EXACT_DEVELOPMENT'] : [])], [resolve(root, 'host/apple/webarm/WebArm.swift'), ...frameSources], webBuilt));
  const videoBuilt = resolve(webBuildDir, videoLoadName);
  // The video arm and its media session (LLP 1098 D7): both sources are its key and its inputs, with MediaPlayer.
  const video = ['VideoArm.swift', 'NowPlaying.swift', 'PictureInPicture.swift', 'VideoBackgroundPlayback.swift'].map(f => resolve(root, 'host/apple/videoarm', f));
  const videoArgs = ownArgs(webArgs).flatMap(value => value === 'ExactWebArm' ? ['ExactVideoArm'] : value === resolve(root, 'host/apple/webarm/WebArm.swift') ? video : value === webBuilt ? [videoBuilt] : value === 'WebKit' ? ['AVKit', '-framework', 'MediaPlayer'] : [value]);
  if (hasVideo) arms.push(arm(videoArgs, video, videoBuilt));
  // The sound arm (LLP 1096 D8): Swift over a C mixer and AVAudioEngine's raising calls in Objective-C.
  const soundBuilt = resolve(webBuildDir, soundLoadName);
  if (hasSound) {
    const sound = (f) => resolve(root, 'host/apple/soundarm', f), triple = webArgs[webArgs.indexOf('-target') + 1], flags = ['-O2', '-fobjc-arc', '-fobjc-arc-exceptions'];
    const soundFiles = ['sound_mixer.c', 'sound_render.c', 'sound_engine.m'].map((file) => ({ file, object: resolve(packagesRoot, 'arms', `${file.replace('.', '-')}-${createHash('sha256').update(readFileSync(sound(file))).update(readFileSync(sound('sound_render.h'))).update(readFileSync(sound('sound_mixer.h'))).update(`${triple} ${sdk} ${flags.join(' ')} ${swiftc}`).digest('hex').slice(0, 16)}.o`) }));
    const prepareSound = () => Promise.all(soundFiles.filter(({ object }) => !existsSync(object)).map(({ file, object }) => {
      mkdirSync(dirname(object), { recursive: true }); const tmp = `${object}.${process.pid}.tmp`;
      const log = resolve(webBuildDir, `sound-${file}.log`), compile = startApple('xcrun', ['--sdk', sdkName, 'clang', '-c', ...flags, '-target', triple, sound(file), '-o', tmp], log);
      beside.push(compile); return compile.done().then(() => renameSync(tmp, object));
    }));
    const soundArgs = [...ownArgs(webArgs).map(value => value === 'ExactWebArm' ? 'ExactSoundArm' : value === resolve(root, 'host/apple/webarm/WebArm.swift') ? sound('SoundArm.swift') : value === webBuilt ? soundBuilt : value === 'WebKit' ? 'AVFoundation' : value), '-import-objc-header', sound('sound_render.h'), ...soundFiles.map(s => s.object)];
    arms.push(arm(soundArgs, [sound('SoundArm.swift'), sound('sound_mixer.c'), sound('sound_mixer.h'), sound('sound_render.c'), sound('sound_engine.m'), sound('sound_render.h')], soundBuilt, '', false, false, prepareSound));
  }
  // The MIDI arm (LLP 1125 D6): CoreMIDI on a thread of its own; tvOS has none.
  const midiBuilt = resolve(webBuildDir, 'libexact_midi.dylib'), midiSource = resolve(root, 'host/apple/midiarm/MIDIArm.swift'), midiRing = resolve(root, 'host/apple/midiarm/midi_ring.h');
  if (hasMidi) arms.push(arm(ownArgs(webArgs).map(value => value === 'ExactWebArm' ? 'ExactMIDIArm' : value === resolve(root, 'host/apple/webarm/WebArm.swift') ? midiSource : value === webBuilt ? midiBuilt : value === 'WebKit' ? 'CoreMIDI' : value).concat(['-import-objc-header', midiRing]), [midiSource, midiRing], midiBuilt));
  // The loose arms, each where the build carries it: [carried, built, load name, its framework on iOS].
  const looseArms = [[hasWeb, webBuilt, webLoadName, 'ExactWeb'], [hasVideo, videoBuilt, videoLoadName, 'ExactVideo'], [hasSound, soundBuilt, soundLoadName, 'ExactSound'], [hasMidi, midiBuilt, 'libexact_midi.dylib', 'ExactMIDI'], ...(ios ? [] : [[hasListen, moduleLib['exact-listen'], 'libexact_listen.dylib', null]])];
  // @ref LLP 1024 D3/D8.4 — the app's one module artifact, only when the app
  // has modules (the GPU gate): the host's table glue and the app's own
  // `modules/apple/*.swift`, one dylib under one load name. A release build
  // whose roster names a tag the artifact lacks fails here, named.
  const modulesLoadName = 'libexact_modules.dylib';
  // @ref LLP 1075.003 Q2 — the app's `data-*` words as typed keys, written
  // from app.json `data` beside the glue (built, never committed).
  const dataKeys = resolve(linkRoot, `ExactDataKeys-${app.id}.swift`);
  // @ref LLP 1133.001 D4, D5 — the modules' Swift implementations the app names, each package a Swift module of its
  // own loaded by an adapter at first use (LLP 1067.000.001), and their configuration, refused before one compiles.
  const configured = appleConfig(app, tv ? 'tvos' : ios ? 'ios' : 'macos', buildReceipt.graph.extensions, production || distribution);
  // A package that asks for AlarmKit's countdown compiles the host's metadata type into its own module, on iOS
  // only, as the extension compiles it (LLP 1133.030 D8 item 1).
  for (const p of packages) if (p.activity === 'alarmkit' && ios && !tv) p.sources = [...p.sources, resolve(root, 'host/apple/widget/AlarmAttributes.swift')];
  // Each package compiles against `ExactPackage` (host/apple/modules/ExactPackage.swift), a Swift module of its own
  // compiled first and linked into the app's module; each package links that seam.
  const seam = resolve(root, 'host/apple/modules/ExactPackage.swift');
  const composed = resolve(linkRoot, `ExactComposed-${app.id}.swift`), packageObjects = (dir) => packages.length ? [resolve(dir, 'ExactPackage.o')] : [];
  // Each package's Swift copied as it is when the build begins (an edit meanwhile lands in the next build, as the app's
  // own sources do): what it compiles from and what an arm linking it is keyed by. Each copy says where it came from
  // (`#sourceLocation`), so a diagnostic names the package's file and `#filePath` its place in the package.
  const packageCopies = packages.map(p => p.sources.map((f, i) => {
    const copy = resolve(packageDir, `src-${p.module}`, `${i}-${basename(f)}`), body = readFileSync(f, 'utf8');
    const loc = /#file(?:Path)?\b/.test(body) ? realpathSync(f) : `${p.module}/${basename(f)}`;
    mkdirSync(dirname(copy), { recursive: true });
    writeFileSync(copy, `#sourceLocation(file: ${JSON.stringify(loc)}, line: 1)\n${body}`);
    return copy;
  })), packageSources = packages.length ? [seam, ...packageCopies.flat()] : [];
  if (composing) writeFileSync(composed, composedModule(packages, modules.apple.length > 0, configured));
  if (composing) writeDataKeys(app, dataKeys, ios ? 'ios' : 'macos');
  const formaNames = composing ? writeSwiftNames(app, swiftNames, bakedPlan, linkRoot) : null; // @ref LLP 1121 D12
  const moduleSources = composing ? [...moduleSeam(resolve, root), composed, ...(existsSync(formaNames) ? [formaNames] : []), dataKeys, ...snapshot.copies] : [];
  const modulesBuilt = moduleSources.length ? resolve(webBuildDir, modulesLoadName) : null;
  const frameworkTarget = (forIos, simulator, arch) => ({ platform: forIos ? (tv ? 'tvos' : 'ios') : 'macos', variant: forIos && simulator ? (simulator === true ? 'simulator' : simulator) : undefined, arch });
  const frameworkSlice = (fw, forIos, simulator, arch) => moduleFrameworks([fw], frameworkTarget(forIos, simulator, arch));
  const frameworkSelections = new Map();
  const frameworksFor = (forIos, simulator, arch) => {
    const target = frameworkTarget(forIos, simulator, arch), key = JSON.stringify(target);
    if (!frameworkSelections.has(key)) frameworkSelections.set(key, moduleFrameworks(modules.frameworks ?? [], target));
    return frameworkSelections.get(key);
  };
  // Linker flags the manifest declares for the module artifact
  // (`host.macos.link`, `host.ios.link`; one argument each), for what an
  // archive needs but cannot say: `-lc++` for a static library with C++ inside.
  // tvOS links only what a package declares for `tvos`: AlarmKit is iOS's alone.
  const linkArgs = (forIos, os = forIos ? 'ios' : 'macos') => [...(app.manifest.host?.[os]?.link ?? [])];
  // What the arm cache must see change: the flags, and each library/interface's bytes.
  const frameworkStamp = (forIos, simulator, arch) => JSON.stringify([linkArgs(forIos), ...frameworksFor(forIos, simulator, arch).stamp]);
  const macArch = process.arch === 'arm64' ? 'arm64' : 'x86_64';
  const simulatorArch = iosTriple.startsWith('arm64') ? 'arm64' : 'x86_64', iosArch = device ? 'arm64' : simulatorArch;
  const moduleArgs = (sdkFor, targetArgs, out, forIos = false, simulator = false, arch = macArch, packagesIn = packageDir, probe = false) =>
    ['--sdk', sdkFor, 'swiftc', '-module-cache-path', resolve(packagesRoot, 'modules-module-cache'), '-parse-as-library', '-emit-library', swiftOptimization(), '-swift-version', '5', '-module-name', 'ExactAppModules', ...moduleSources, ...(packages.length ? ['-I', packagesIn, '-L', packagesIn, ...packageObjects(packagesIn)] : []), ...packageImports(packagesIn), ...(app.manifest.host?.[forIos ? 'ios' : 'macos']?.swiftPackages?.length ? ['-D', 'SWIFT_PACKAGE', ...packageLink(packagesIn)] : []), ...frameworksFor(forIos, simulator, arch).args, ...(probe ? ['-Xlinker', '-rpath', '-Xlinker', '@loader_path/Frameworks'] : []), ...linkArgs(forIos), ...moduleLibraryLinkArgs({ wrapped: forIos && (production || embedOnly) && !probe }), '-o', out, ...targetArgs];
  const moduleLibraries = modulesBuilt ? frameworksFor(ios, ios && !device, ios ? iosArch : macArch).libraries : [];
  const macTarget = ['-target', moduleTripleFor(app, false)];
  const { place: placePackages, stop: stopPkg, libraries: packageLibraries, resources: packageResources, frameworks: packageFrameworks, imports: packageImports, link: packageLink, stamp: packageStamp, products: packageProducts } = packageCompiler({ packages, packageDir, packageTargets,
    packageCopies, seam, packagesRoot, swiftc, production, distribution, ios, tv, frameworkBundles,
    app, extensions: buildReceipt.graph.extensions, swiftInputs: buildReceipt.binary.inventories, minimum: { ios: app.manifest.host?.ios?.minimumOS, tvos: app.manifest.host?.ios?.minimumOS,
      macos: app.manifest.host?.macos?.minimumOS } });
  stopPackages = stopPkg;
  let packageFrameworksAdded = false;
  const ensurePackages = async () => { await packagesReady; if (!packageFrameworksAdded) { packageFrameworksAdded = true; moduleLibraries.push(...packageFrameworks); } };
  const packagesReady = placePackages(packageDir);
  packagesReady.catch(() => {}); background.push(packagesReady);
  const appModuleTarget = ios ? ['-target', moduleTripleFor(app, true, device, tv), '-sdk', sdk] : macTarget;
  const appModuleTask = modulesBuilt ? ensurePackages().then(() => arm(moduleArgs(sdkName, appModuleTarget, modulesBuilt, ios, ios && !device, ios ? iosArch : macArch), [...moduleSources, ...packageSources], modulesBuilt, frameworkStamp(ios, ios && !device, ios ? iosArch : macArch) + packageStamp(packageDir), true)()) : null;
  appModuleTask?.catch(() => {}); if (appModuleTask) background.push(appModuleTask);
  let rosterKeys = {}; if (process.platform === 'linux') rmSync(resolve(linkRoot, 'native-probes.json'), { force: true });
  const probeless = process.platform === 'linux' && !production && !distribution && !process.env.EXACT_NATIVE_ROSTERS;
  if (probeless && modules.tags.length) console.log('host/apple: on Linux the manifest\'s native-module roster stands unprobed (EXACT_NATIVE_ROSTERS qualifies one)');
  const routes = probeless || !(modulesBuilt && modules.tags.length) ? [] : !ios ? [{ via: 'macOS', variant: false, packages: packageDir, built: resolve(webBuildDir, 'probe-' + modulesLoadName) }]
    : rosterRoutes({ tv, device, packageDir, missingSlice: (variant) => (modules.frameworks ?? []).find(fw => { try { frameworkSlice(fw, variant !== false, variant, variant === true ? simulatorArch : macArch); return false; } catch { return true; } }) }).map(route => ({ ...route, packages: `${route.packages}-probe`, built: resolve(webBuildDir, route.variant === false ? 'probe-' + modulesLoadName : `probe-roster-${route.variant === true ? 'simulator' : route.variant}`) }));
  const compileProbe = async ({ variant, built, packages: packagesIn }, probeMain = resolve(linkRoot, 'ExactRosterProbe.swift')) => {
    const place = (library, launcher) => rosterProbe({ library, launcher, built, packagesIn, packages, placePackages, swiftProducts: () => packageProducts(packagesIn),
      frameworks: frameworksFor(variant !== false, variant, variant === true ? simulatorArch : macArch).libraries });
    const probeLibrary = `${built}.dylib`;
    writeFileSync(probeMain, rosterProbeMain);
    const on = variant === true ? 'iphonesimulator' : 'macosx', catalyst = variant !== false && variant !== true && resolve(read('xcrun', ['--sdk', 'macosx', '--show-sdk-path']).stdout.trim(), 'System/iOSSupport');
    const target = variant === false ? macTarget : catalyst ? ['-target', `${macArch}-apple-ios${targets.ios}-macabi`, '-Fsystem', `${catalyst}/System/Library/Frameworks`, '-I', `${catalyst}/usr/lib/swift`, '-L', `${catalyst}/usr/lib/swift`] : ['-target', `${simulatorArch}-apple-ios${targets.ios}-simulator`, '-sdk', read('xcrun', ['--sdk', on, '--show-sdk-path']).stdout.trim()];
    if (!packageTargets.has(packagesIn)) packageTargets.set(packagesIn, [on, target]);
    await placePackages(packagesIn); if (aborted) throw new Error('host/apple: build aborted');
    const library = arm(moduleArgs(on, target, probeLibrary, variant !== false, variant, variant === true ? simulatorArch : macArch, packagesIn, true), [...moduleSources, ...packageSources], probeLibrary, frameworkStamp(variant !== false, variant, variant === true ? simulatorArch : macArch) + packageStamp(packagesIn), true, true);
    const launcher = arm(['--sdk', on, 'swiftc', '-parse-as-library', ...target, probeMain, '-o', built], [probeMain], built, '', true, true);
    return place(library, launcher);
  };
  const firstRoute = routes.find(r => !r.lacking); if (firstRoute && !firstRoute.placed) { firstRoute.placed = compileProbe(firstRoute).catch(e => () => { throw e; }); background.push(firstRoute.placed); }
  for (const svc of serviceDylibs) arms.push(arm(['--sdk', sdkName, 'swiftc', '-module-cache-path', resolve(packagesRoot, 'modules-module-cache'), ...serviceArgs(svc), ...(ios ? ['-target', iosTripleFor(app, device, tv, compiled.ios), '-sdk', sdk] : macTarget)], svc.sources, svc.built, '', true));
  await hostCompile?.done({ repeated: true });
  const needsNativeIntents = !tv && packaged.has('intents') && Boolean(modulesBuilt) && (Boolean(app.manifest.host?.[ios ? 'ios' : 'macos']?.swiftPackages?.length) || Boolean(modules.frameworks?.length) || hasIntentSignal(snapshot.copies, gathered));
  if (needsNativeIntents) {
    await appModuleTask;
    const intentArgs = moduleArgs(sdkName, appModuleTarget, modulesBuilt, ios, ios && !device, ios ? iosArch : macArch);
    const { keyArgs } = normalizeArmArgs(intentArgs, [...moduleSources, ...packageSources], armKeyOptions(modulesBuilt));
    nativeIntents.push(nativeIntentModule({ moduleName: 'ExactAppModules', binary: modulesBuilt, sources: moduleSources, args: intentArgs, keyArgs, stamp: packageStamp(packageDir), directory: resolve(linkRoot, 'native-intents'), swiftc, runApple }));
    if (nativeIntents.some(Boolean)) intents = buildIntents({ ...intentOptions, nativeModules: nativeIntents });
  }
  // The early build stands when it succeeded and the bake came out as it was expected to.
  const linkedEarly = early ? await early.step.done({ repeated: true }) && expected.capture === libDir && expected.composition === composition && expected.scratch === paths.scratch : false;
  let stripped = null;
  if (!embedOnly) {
  mkdirSync(dirname(paths.swiftLock), { recursive: true });
  if (early && expected.swiftLock !== paths.swiftLock) early.claim();
  const releaseSwift = widgetClaim ?? (early && expected.swiftLock === paths.swiftLock ? early.claim : waitForSwift());
  try {
    // SwiftPM owns its output layout. Swift Build and the native build system
    // use different directories; ask with the same destination arguments —
    // once for each compiler and arguments, since asking is half a second of
    // every build: the answer is kept in the scratch it names.
    const answer = binAnswer;
    let swiftBinDir = existsSync(answer) ? readFileSync(answer, 'utf8') : '';
    if (!swiftBinDir || !existsSync(swiftBinDir)) {
      const located = read('swift', [...swiftArgs, '--show-bin-path'], { cwd: pkg, env });
      if (located.status !== 0) throw new Error(`swift output path: ${located.error?.message ?? (located.signal ? `swift ended by ${located.signal}` : located.stderr)}`);
      swiftBinDir = located.stdout.trim();
      if (!swiftBinDir || !isAbsolute(swiftBinDir)) throw new Error('swift returned no absolute binary output path');
      mkdirSync(swiftBuildRoot, { recursive: true });
      writeFileSync(answer, swiftBinDir);
    }
    if (widgetCore) dropLeftoverCore(swiftBinDir);
    // A tool control's intent compiles against ExactToolDoor's module (controls.mjs), which a launch part may also import.
    if (!tv && packaged.has('intents') && (launchPartsDir || pressesTools(bakedCompat, intentOptions.platform))) {
      runApple('swift', [...swiftArgs, '--target', launchPartsDir ? 'ExactLaunchParts' : 'ExactToolDoor'], { cwd: pkg, env });
      if (launchPartsDir) nativeIntents.push(launchIntentModule({ pkg, conditions: ['SWIFT_PACKAGE', ...(!swiftWhole ? ['DEBUG'] : [])], binDir: swiftBinDir, sourceDirectory: launchPartsDir, framework: shared?.framework, sdkName, sdk, triple: moduleTripleFor(app, ios, device, tv), directory: resolve(linkRoot, 'native-intents'), swiftc, runApple }));
      intents = buildIntents({ ...intentOptions, nativeModules: nativeIntents, imports: swiftPMImports({ pkg, binDir: swiftBinDir, sdkName, framework: shared?.framework }) }) ?? intents;
    }
    const archive = buildReceipt.products.find(made => made.path === resolve(cargoLibDir, `lib${crate.replace(/-/g, '_')}.a`))?.sha256;
    // The linked plan, compat.json and bytecode, as the bake verified them, where this app alone links from (and its next early build).
    for (const p of products) {
      // A production executable exports one symbol. No library it loads binds to it (each takes a table of
      // functions), so its exports trie and 6,430 global symbols were dead weight: 0.6 MB of the shop benchmark's
      // executable. `exact_advance` stays, because the scroll recorder finds an Exact app by it (`feel/feel.m`);
      // it is named as a pattern, which a product without the symbol still links with.
      const unexported = production && !shared ? ['-Xlinker', '-exported_symbol', '-Xlinker', '_exact_advance*'] : [];
      const productArgs = [...swiftArgs, ...executableLink, ...appleLaunchLinkArgs(destination, p), ...unexported, ...entitledArgs(linkRoot, p), ...(intents ? ['-Xlinker', intents.object, ...intents.launchLink] : []), ...(shared ? ['-Xlinker', '-rpath', '-Xlinker', ios ? '@executable_path/Frameworks' : '@executable_path/../Frameworks'] : []), ...appleLinkArgs(library, ios, shared ? null : undefined), ...planArgs(shared ? null : linkedPlan?.dir)];
      let entitled = null;
      if (ios && !device) {
        // Simulator Security reads entitlements from the Mach-O text section.
        // Device-style entitlements in its ad-hoc signature can prevent launch.
        const owner = p === 'ExactClip' ? { id: simulatorClip.id, clipParent: app.id } : { id: p === 'ExactHostIOS' ? `${app.id}.host` : app.id };
        entitled = entitlements({...app, ...owner, widgetTV: tv, widgetHost: p === 'ExactHostIOS'}, null, true, appleReach, { simulator: true, distributed: distribution });
        const ent = resolve(linkRoot, `${p}-entitlements.plist`);
        // Written only when it differs: the early build may be reading it.
        if (!existsSync(ent) || readFileSync(ent, 'utf8') !== entitled) writeFileSync(ent, entitled); if (reservesPlan()) reserveEntitlements(ent);
      }
      // swift build does not see the Rust archive (or that plist, or a linked plan) change, so the executable is
      // dropped to be linked again: 0.4 s, and it was every build's. A development build drops only one linked from
      // other bytes, which `<product>.linked` beside it says: the archive's hash, whose it is, the plist, the plan's.
      const linked = resolve(swiftBinDir, `${p}.linked`), from = JSON.stringify({ launchFrameworks: appleLaunchFrameworks(destination, p), archive: archive ?? null, libDir, lib: env.EXACT_LIB ?? null, link: appleLink, entitled, shared: shared?.xcframework ?? null, plan: linkedPlan?.digest ?? null, ...(reservesPlan() ? { reserved: true } : {}), intents: intents?.digest ?? null, library: library?.sha256 ?? null });
      const same = cargoProfile === HOST_DEV && archive && existsSync(resolve(swiftBinDir, p)) && existsSync(linked) && readFileSync(linked, 'utf8') === from;
      if (!same) for (const stale of [p, `${p}.linked`]) rmSync(resolve(swiftBinDir, stale), { force: true });
      // The early build was this one's when nothing it linked from has changed.
      if (!(same && linkedEarly && p === sole)) runApple('swift', [...productArgs, '--product', p], { cwd: pkg, env });
      writeFileSync(linked, from);
      const executable = p === 'ExactClip' ? clipBin : resolve(binDir, p === product ? paths.executable : p);
      copyFileSync(resolve(swiftBinDir, p), executable);
      if (recordedMinimum) recordMinimumOS(executable, recordedMinimum);
      // A development device archive ships no dSYM, and its debug map (the stabs naming each object it was linked
      // from) holds paths under the app's build directory, which name the app. They go after the link: a per-app
      // -oso_prefix in the link made SwiftPM compile the scratch again for every app (expo/exact-build#177).
      const debugMap = device && args.includes('--development') ? read('strip', ['-S', executable]) : null;
      if (debugMap && debugMap.status !== 0) throw new Error(`host/apple: strip -S ${executable} failed: ${debugMap.stderr || debugMap.error?.message || debugMap.status}`);
      if (linkedPlan && !shared && reservesPlan()) fitReservedPlan(executable, linkedPlan.dir);
      if (entitled && reservesPlan()) fitEntitlements(executable, entitled); // sized as an unreserved link sizes it
      assertAppleIdentity(app, executable, bakedCompat.id, shared && resolve(shared.framework, 'ExactCore'));
      assertLinkedSdk(executable, designCompatible(app, ios ? 'ios' : 'macos') ? COMPATIBLE_SDK[ios ? 'ios' : 'macos'] : read('xcrun', ['--sdk', sdkName, '--show-sdk-version']).stdout.trim());
      // ExactNumerals uses SwiftUI only on iOS/tvOS; the Mac has no linked numerals presenter.
      const launchCapabilities = ios ? swiftCapabilities : swiftCapabilities.filter(name => name !== 'ExactNumerals');
      assertCapabilityFrameworks(executable, gallery ? [...launchCapabilities, 'ExactSnapshot'] : launchCapabilities, [...appleLaunchFrameworks(destination, p), ...(gallery ? ['SwiftUI', 'WidgetKit'] : [])]);
      stripped = stripProductionExecutable(executable, { production, ipa });
      if (stripped && !ipa) console.log(`host/apple: symbols: ${p === 'ExactClip' ? resolve(paths.products, relative(binDir, stripped.dsym)) : p === product ? resolve(paths.products, basename(stripped.dsym)) : `${basename(stripped.dsym)}, beside the host product`} (${(stripped.saved / 1048576).toFixed(1)} MB off the executable)`);
    }
    if (launchPartsDir) { auditLaunchParts(launchPartsObjects(swiftBinDir), launchMods, read); }
  } finally { releaseSwift(); }
  }
  const tSwift = Date.now(); buildStep('arms');
  await ensurePackages();
  if (appModuleTask) await appModuleTask;
  for (const placed of arms) await placed();
  if (modules.tags.length) {
    // The manifest's roster stands when no route reads the artifact's; with no artifact, it serves nothing.
    let provided = modulesBuilt ? modules.tags : [], roster = null, noSimulator = false;
    const causes = [], logs = [], failed = (did, text, log, lines = text.trim().split('\n')) => {
      writeFileSync(log, text); logs.push(log); const named = lines.filter(l => / error: |^ld: |[Uu]ndefined symbol/.test(l));
      return new Error(`does not ${did}:\n${(named.length ? named : lines.slice(-5)).slice(0, 5).map(l => `    ${l}`).join('\n')}`);
    };
    const ran = (r, log) => { if (r.status !== 0 || r.error) throw failed('run', `${r.stdout ?? ''}${r.stderr ?? ''}${r.error ? `${r.error.message}\n` : ''}exit ${r.status ?? r.signal}`, log); return r.stdout; }; // a minute is a hang: the table reads in milliseconds
    for (const route of routes) {
      if (route.lacking) { causes.push(`${route.via}: ${basename(route.lacking)} has no ${route.via} slice`); continue; }
      const log = resolve(linkRoot, `roster-probe-${route.via.replaceAll(' ', '-')}.log`);
      try {
        const placed = await (route.placed ?? compileProbe(route)), compiled = await placed();
        if (compiled !== true) throw failed('compile', readFileSync(compiled, 'utf8'), log);
        if (process.platform === 'linux' && route.variant === true) writeFileSync(resolve(linkRoot, 'native-probes.json'), JSON.stringify({ version: 1, probes: [{ app: app.name, appId: app.id, file: basename(placed.cached), cachePath: relative(root, placed.cached), probeSha256: probeDigest(placed.cached) }] }));
        const artifact = placed.artifact ?? route.built;
        let text = keptRoster(placed.cached);
        if (text === undefined && route.variant !== true) text = ran(read(artifact, [], { timeout: 60_000 }), log);
        else if (text === undefined) { // the iOS simulator named (--sim, EXACT_SIM; a name that is none is not this route's), else any booted
          const pick = args.includes('--sim') ? args[args.indexOf('--sim') + 1] : process.env.EXACT_SIM, ios = simulators().filter(d => /SimRuntime\.iOS/.test(d.runtime)), named = pick && ios.find(d => d.udid === pick || d.name === pick); let sim = named ? null : ios.find(d => d.state === 'Booted');
          if (!sim) try { sim = simulator(named?.udid ?? null); } catch (e) { noSimulator = /^no iPhone simulator/.test(e.message); throw noSimulator ? new Error('no iPhone simulator on an installed iOS runtime') : e; }
          try { text = ran(read('xcrun', ['simctl', 'spawn', sim.udid, artifact], { timeout: 60_000 }), log); } finally { if (sim.bootedHere) read('xcrun', ['simctl', 'shutdown', sim.udid]); }
        }
        try { roster = JSON.parse(text); } catch (e) { throw failed('load', `${e.message}\n${text}`, log); } keepRoster(placed.cached, text);
        if (route !== routes[0]) console.log(`host/apple: the module roster was read on ${route.via}`);
        break;
      } catch (e) { causes.push(`${route.via}: ${e.message}`); }
    }
    if (roster) {
      provided = Object.keys(roster).filter(key => key.includes('-')); // its tags: beside them, `hatches`, `extensions` and `facts`, which no tag can be
      // LLP 1024 D3's first-frame tags, which the host reads before it loads the module.
      rosterKeys = firstFrameKeys(roster, tv);
    } else if (routes.length) {
      const why = `host/apple: cannot qualify ${app.id}'s ${tv ? 'tvOS' : ios ? 'iOS' : 'macOS'} native-module roster.\n${causes.map(c => `  ${c}`).join('\n')}\n${noSimulator ? 'Install an iOS Simulator runtime (xcodebuild -downloadPlatform iOS), or add an iPhone simulator in Xcode' : 'Give each xcframework a slice for one route, or fix the failure a route names'}, and rebuild.${logs.length ? `\nLogs: ${logs.join(', ')}` : ''}`;
      const qualification = process.platform === 'linux' && existsSync(resolve(linkRoot, 'native-probes.json')) ? `\nOn Linux, set EXACT_NATIVE_ROSTERS to a simulator qualification for the compiled probe listed in ${resolve(linkRoot, 'native-probes.json')} (README.md).` : '';
      if (production) throw new Error(`${why}${qualification}\nA production build does not take the manifest's roster: a missing factory would pass, and no tag would join the first frame.`);
      console.warn(`${why}\nThe manifest's roster stands, and no tag joins the first frame (docs/recipes/native-views.md)`);
    }
    // A roster read that lacks a tag's factory fails here: another route is not tried.
    checkModuleRoster(modules.tags, provided, `host/apple ${tv ? 'tvOS' : ios ? 'iOS' : 'macOS'}`, production);
  }
  const tArms = Date.now(); buildStep('modules');
  // The SVG island module (@ref LLP 1055.000 §8 ruling 4: exact-svg-raster,
  // which SvgIsland.swift dlopens the first time a mask or filter needs pixel
  // work) and the Canvas 2D GPU module (@ref LLP 1056 §8.5: exact-canvas-vello,
  // which Canvas2DGpu.swift dlopens the first time a canvas that animates
  // draws), started above: each its own dylib, never linked into the presenter.
  await hostModules?.done();
  await lateModules?.done();
  keptRegistry?.keep(crateDir, 'app', resolve(app.workspace, 'Cargo.lock'));
  const svgBuilt = resolve(webBuildDir, svgLoadName);
  if (hasSvg) copyFileSync(moduleLib['exact-svg-raster'], svgBuilt);
  const canvasGpuLoadName = 'libexact_canvas_gpu.dylib';
  const canvasGpuBuilt = canvasGpu ? resolve(webBuildDir, canvasGpuLoadName) : null;
  if (canvasGpu) copyFileSync(moduleLib['exact-canvas-vello'], canvasGpuBuilt);
  if (args.includes('--embed')) {
    emitEmbed({ looseArms, hasSvg, svgBuilt, svgLoadName, canvasGpuBuilt, canvasGpuLoadName, modulesBuilt, modulesLoadName, moduleLibraries, packageLibraries, packageResources, serviceDylibs, rosterKeys, nativeIntents, shared });
    if (embedOnly) { if (args.includes('--json')) reportBuilt({ path: paths.embed, ...built() }); return; }
  }
  const t2 = Date.now(); buildStep('package');
  // Where the build's time went, said at its end: the app's Rust and bake; the Swift host's link, and what of its compile
  // the bake did not cover; the arms and the app's module artifact; what of the host's two Rust modules those did not
  // cover; and assembling, signing and installing.
  const seconds = (ms) => (ms / 1000).toFixed(1);
  const timing = () => `cargo ${seconds(t1 - t0)} s, swift ${seconds(tSwift - t1)} s, arms ${seconds(tArms - tSwift)} s, modules ${seconds(t2 - tArms)} s, package ${seconds(Date.now() - t2)} s`;
  const bin = resolve(binDir, paths.executable);
  const hostPaths = appleArtifacts(app, { destination, composition, trust: cargoEnv.EXACT_UPDATE_TRUST, host: true, optimize: production ? optimize : 'speed' });
  const publishProducts = () => {
    if (!ios && shared) publishMacFramework(shared.framework, paths.namespace, sha1, production, (buildReceipt.binary.privacyManifests ?? []).slice(0, 1), !distribution);
    if (args.includes('--host')) {
      const hostStage = mkdtempSync(resolve(paths.namespace, '.host-'));
      cleanup.push(hostStage);
      cpSync(binDir, hostStage, { recursive: true });
      // Each product keeps its own dSYM and not the other's.
      for (const name of [paths.executable, `${paths.executable}.app`, `${paths.executable}-Info.plist`, `${paths.executable}.dSYM`, `${paths.executable}.dSYMs`, `${paths.executable}.receipt.json`]) rmSync(resolve(hostStage, name), { recursive: true, force: true });
      for (const name of [hostPaths.product, `${hostPaths.product}.app`, `${hostPaths.product}.dSYM`, `${hostPaths.product}.dSYMs`, `${hostPaths.product}.receipt.json`]) rmSync(resolve(binDir, name), { recursive: true, force: true });
      placeAppleArtifact(hostStage, hostPaths.products);
    }
    placeAppleArtifact(binDir, paths.products);
  };

  const bundleTools = {runApple,appleArtifacts, macInfoPlist, copyAppleStaticTrees, writeUsageStrings, receipt, shippedReceipt, assertAppleIdentity, placeAppleArtifact, infoPlist, distributionKeys, copyAppleGpuProducts, entitlements, appClip};
  if (!ios) {
    const bundlePath = assembleMac({intents, shared, library, moduleLibraries, packageLibraries, packageResources, serviceDylibs, macWidgets, shareTeam: signing.shareTeam, shareProfile: signing.shareProfile, sandbox: signing.sandbox, provisioning, unsigned, triple: moduleTripleFor(app, ios, device, tv), appleReach, hasWeb, webLoadName, args, app, paths, binDir, libDir, bin, loadName, hasGpu, dylib, moduleDylibs, looseArms, hasSvg, svgLoadName, modulesLoadName, modulesBuilt, svgBuilt, canvasGpuLoadName, canvasGpuBuilt, sha1, linkRoot, swiftc, buildReceipt, development, bakedCompat, rosterKeys, production, distribution, stampSdk, products, composition, sdk, bakedPlan, cleanup}, bundleTools);
    publishProducts(); release(); rmSync(webBuildDir, { recursive: true, force: true });
    if (unsigned) console.error('Mac signing input only. Verify grants, provision, sign and notarize before distribution.');
    console.log(`host/apple: ${(unsigned ? bundlePath : paths.binary).replace(root + '/', '')} (${timing()}; ${sha1 && sha1 !== '-' ? 'signed ' + sha1.slice(0, 8) : 'ad-hoc signed'}); GPU: ${gpuNote}; web arm: ${hasWeb ? webLoadName : 'none'}${modulesBuilt ? `; modules: ${modulesLoadName}` : ''}`); if (args.includes('--json')) reportBuilt({ path: bundlePath ?? paths.binary, ...built(), ...(unsigned ? { requiresResigning: true } : {}) });
    // A live source is explicit (--url or EXACT_DEV_PLAN). The shared web output may belong to another app, and
    // TypeScript edits publish complete URL generations rather than rewriting its initial app.plan.
    if (args.includes('--run')) process.exitCode = runMac(bundlePath ? resolve(bundlePath, 'Contents/MacOS', paths.executable) : paths.binary, { ...env, ...launchEnv, EXACT_ASSETS: paths.capture });
    return;
  }
  // An app with widgets fits its plan into its own ExactCore (`reserve`), and a repack keeps its extension's binary.
  if (reservesPlan() || (repackable && shared && reserve)) Object.assign(buildReceipt, repackReceipt(app, buildReceipt.graph, shared && reserve ? [...packaged] : null));
  const { bundles, frameworkSymbols } = assembleIOS({intents, shared, library, moduleLibraries, packageLibraries, packageResources, serviceDylibs, triple: iosTripleFor(app, device, tv, compiled.ios), app, paths, binDir, bin, clipBin, device, development, appleReach, tv, bakedCompat, bakedPlan, ipa, linkRoot, swiftc, buildReceipt, rosterKeys, sdkName, production, distribution, stampSdk, libDir, gpuArtifacts, looseArms, modulesBuilt, modulesLoadName, hasSvg, svgBuilt, svgLoadName, svgFilterBuilt, svgFilterLibraryName, canvasGpuBuilt, canvasGpuLoadName, args, unsigned, prof, ph, sha1, composition, destination, target, sdk, hasGpu, dylib, alarm: ios && !tv && packaged.has('alarms') ? alarmActivity(packages) : null, notification: packaged.has('notifications') ? notification : null, watch: device && !tv && packaged.has('watch') && watchCompanion(app)}, bundleTools);
  publishProducts();
  release();
  if (!ipa && frameworkSymbols.count) console.log(`host/apple: framework symbols: ${resolve(paths.products, basename(frameworkSymbols.dir))} (${frameworkSymbols.count} frameworks, ${(frameworkSymbols.saved / 1048576).toFixed(1)} MB off them)`);
  if (ipa) {
    const payload = mkdtempSync(resolve(tmpdir(), 'exact-ipa-'));
    cleanup.push(payload);
    cpSync(paths.bundle, resolve(payload, 'Payload', basename(paths.bundle)), { recursive: true, verbatimSymlinks: true });
    mkdirSync(dirname(ipa), { recursive: true });
    rmSync(ipa, { force: true });
    run('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', resolve(payload, 'Payload'), ipa]);
    console.log(`host/apple: ${ipa} (${prof ? `signed by ${prof.name}` : 'ad-hoc signed, for re-signing'}, ${timing()}${svgFilterBuilt ? '' : '; no SVG filter kernels (no Metal toolchain)'}); symbols: ${stripped ? `${stripped.dsym} (${(stripped.saved / 1048576).toFixed(1)} MB off the executable)` : 'kept (development)'}${frameworkSymbols.count ? `, ${frameworkSymbols.dir} (${frameworkSymbols.count} frameworks, ${(frameworkSymbols.saved / 1048576).toFixed(1)} MB off them)` : ''}`);
    if (args.includes('--json')) reportBuilt({ path: ipa, ...built() }); return;
  }
  if (unsigned || args.includes('--no-install')) { if (args.includes('--run')) throw new Error('--no-install takes no --run'); console.log(`host/apple: ${paths.bundle} (${timing()}); built and signed, installed on nothing (${unsigned ? '--unsigned' : '--no-install'})`); if (args.includes('--json')) reportBuilt({ path: paths.bundle, ...built() }); return; }
  const dev = device ? ph : simulator(chosenSim?.udid ?? (args.includes('--sim') ? args[args.indexOf('--sim') + 1] : undefined), { tv, app: app.id, dir: app.dir, hint: '--sim <udid|name> (or EXACT_SIM)' });
  const place = async () => {
    // A phone installs the clip with the app that embeds it; a simulator registers it (`simctl listapps`, a launch
    // of its id) only when the nested bundle is installed itself (measured on iOS 26.5: the app's install leaves it out).
    for (const [, kind] of bundles) {
      const host = kind === 'host', clip = kind === 'clip' ? appClip(app) : null;
      const placed = clip ? resolve(paths.bundle, 'AppClips', `${clip.executable}.app`) : host ? hostPaths.bundle : paths.bundle;
      if (device) {
        if (clip) continue;
        if (!ph.reachable) throw new Error(`${ph.name} is not connected; signed bundle retained at ${placed}`);
        run('xcrun', ['devicectl', 'device', 'install', 'app', '--device', ph.udid, placed]);
      } else install(dev, placed, app, host, !!clip, clip?.executable);
    }
    console.log(`host/apple: ${paths.bundle} on ${dev.name}${dev.udid ? ` ${dev.udid}` : ''} (${timing()}); GPU: ${gpuNote}${ios && !svgFilterBuilt ? '; no SVG filter kernels (no Metal toolchain)' : ''}; web arm: ${hasWeb ? webLoadName : 'none'}${modulesBuilt ? `; modules: ${modulesLoadName} (Frameworks, signed)` : ''}`);
    if (args.includes('--json')) reportBuilt({ path: paths.bundle, ...built(), installed: { name: dev.name, udid: dev.udid ?? null } });
    if (args.includes('--run')) {
      if (device) run('xcrun', deviceLaunchArgs(ph.udid, app.id, launchEnv));
      else await launchAndOptionallyStream(dev, app.id, { ...(launchEnv.EXACT_DEV_PLAN ? { SIMCTL_CHILD_EXACT_DEV_PLAN: launchEnv.EXACT_DEV_PLAN } : {}) }, { logs: wantLogs, executable: paths.executable });
    }
  };
  await (device ? place() : (await import('../../scripts/agent-launch.mjs')).simulatorApps(dev.udid, bundles.flatMap(([, kind]) => kind === 'clip' ? [] : [kind === 'host' ? `${app.id}.host` : app.id]), place, { name: dev.name }));
  } finally { aborted = true; stopPackages(); for (const step of beside) step.stop(); await Promise.allSettled(background); for (const path of cleanup.reverse()) rmSync(path, { recursive: true, force: true }); release(); }
}

/** `--test`: the Swift host tests (LLP 1033 D4a). They link `ExactKit`,
 *  which links an app's archive, so cargo builds one first — Caltrain's by
 *  default, any app's by name. Not one of the six checks (`rules/RULES.md`
 *  caps those at six); run it when the host's own behaviour changes. With
 *  `--ios`, all tests compiled for UIKit through xcodebuild on a
 *  simulator: `--sim`/EXACT_SIM, else one that is not running (another
 *  session may be driving a booted one), shut down again only if booted here.
 *  Swift availability guards decide which shared methods run on iOS. `--only`
 *  runs the test classes it names (`onlyClasses`). */
async function test(args) {
  writeAppleBatchReader();
  const ios = args.includes('--ios');
  if (ios && !hasStd('--ios', iosTarget)) return;
  const app = resolveApp(args.find((a, i) => !a.startsWith('--') && args[i - 1] !== '--sim' && args[i - 1] !== '--only'));
  const only = args.includes('--only') ? onlyClasses(args, resolve(root, 'host/apple/tests/ExactKitTests'), ios ? 'iOS' : 'macOS') : null;
  app.prepare?.();
  const crate = app.crate(ios ? 'ios' : 'macos');
  const release = appleBuildLock(app);
  const paths = appleArtifacts(app, { composition: 'embedded' });
  let cargoRelease;
  try {
    const cargoEnv = { ...developmentBuildEnv(), CARGO_TARGET_DIR: app.target, ...(ios ? { MACOSX_DEPLOYMENT_TARGET: '14.0', IPHONEOS_DEPLOYMENT_TARGET: '17.0' } : {}) };
    const metadata = read('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: app.workspace, env: cargoEnv });
    if (metadata.status !== 0) throw new Error(`cargo metadata: ${metadata.stderr}`);
    const package_ = JSON.parse(metadata.stdout).packages.find(p => p.name === crate);
    const unit = package_ && cargoLibraryTarget(package_);
    if (!unit) throw new Error(`Cargo has no library target for ${crate}`);
    cargoRelease = claimBuildOutput(app, cargoProductClaims(app, ios ? iosTarget : 'host', [unit])[0]);
    // The development profile, as an app's build: `release` put the whole graph through LTO for a test run.
    run('cargo', ['rustc', '--crate-type', 'staticlib', ...injectedProfiles(app), '--profile', HOST_DEV, '-p', crate, '--lib', ...(ios ? ['--target', iosTarget] : [])], { cwd: app.workspace, env: cargoEnv });
    const libDir = ios ? resolve(app.target, iosTarget, HOST_DEV) : resolve(app.target, HOST_DEV);
    // The tests install the development composition as their bundle loads (TestsInstall.swift).
    const env = { ...process.env, EXACT_TESTS: '1', EXACT_LIB_DIR: libDir, EXACT_LIB: unit.name.replace(/-/g, '_'), EXACT_APP_COMPOSITION: 'embedded', EXACT_APPLE_LINK: appleComposition({ uses: [] }, false).link };
    mkdirSync(paths.namespace, { recursive: true });
    env.EXACT_SVG_METALLIB = svgFilterLibrary(ios ? 'iphonesimulator' : 'macosx', ios ? '17.0' : '14.0', resolve(paths.namespace, svgFilterLibraryName), true);
    if (ios) env.TEST_RUNNER_EXACT_SVG_METALLIB = env.EXACT_SVG_METALLIB;
    // The optional modules tests drive, built for the tests' platform as a build embeds them and named to the runner: the
    // video and WebKit arms and the Canvas 2D GPU module. A test without one is a missing prerequisite (Coverage.swift).
    const armDir = resolve(paths.namespace, 'arms');
    const arm = (name, sources, frameworks, out = resolve(armDir, `lib${name}.dylib`)) => (runApple('xcrun', ['--sdk', ios ? 'iphonesimulator' : 'macosx', 'swiftc', '-parse-as-library', '-emit-library', '-O', '-module-name', name,
      '-module-cache-path', resolve(armDir, 'cache'), ...sources, ...frameworks.flatMap(f => ['-framework', f]), '-target', ios ? iosTriple : `${macTriple}14.0`, '-o', out]), out);
    const named = ios ? 'TEST_RUNNER_' : '';
    env[`${named}EXACT_WIDGET_RELOAD_TEST`] = arm('WidgetReloadTest', [resolve(pkg, 'tests/ExactKitTests/WidgetContainerTests.swift'), '-D', 'EXACT_TEST_WIDGET_RELOAD'], ['Foundation']);
    env[`${named}EXACT_VIDEO_DYLIB`] = arm('ExactVideoArm', ['VideoArm.swift', 'NowPlaying.swift', 'PictureInPicture.swift', 'VideoBackgroundPlayback.swift'].map(f => resolve(root, 'host/apple/videoarm', f)), ['AVKit', 'MediaPlayer']);
    if (!ios) env.EXACT_MIDI_DYLIB = arm('ExactMIDIArm', [resolve(root, 'host/apple/midiarm/MIDIArm.swift'), '-import-objc-header', resolve(root, 'host/apple/midiarm/midi_ring.h')], ['CoreMIDI']); // MIDITests' loopback
    env[`${named}EXACT_TEST_WEB_MODULE`] = arm('ExactWebArm', ['WebArm.swift', ...appleFrameSources].map(f => resolve(root, 'host/apple/webarm', f)).concat(['-D', 'EXACT_DEVELOPMENT']), ['WebKit', 'PDFKit']);
    // The GPU module goes to its own tests alone: loaded, every canvas draws on the GPU (xctest.mjs).
    const modules = resolve(process.env.CARGO_TARGET_DIR ?? resolve(root, 'target'), 'apple-modules');
    run('cargo', dylibArgs('exact-canvas-vello', HOST_DEV, ios ? iosTarget : null, modules, resolve(root, 'Cargo.toml')),
      { env: { ...cargoEnv, [`CARGO_PROFILE_${HOST_DEV.toUpperCase().replace(/-/g, '_')}_STRIP`]: 'false' } });
    const canvasGpu = resolve(modules, ...(ios ? [iosTarget] : []), HOST_DEV, 'libexact_canvas_vello.dylib');
    const contractBin = buildCheckoutBins(['contract'], { exec: read, targetTriple: bakeTarget('macos'), label: 'Contract compiler build' }).bins.get('contract') ?? (() => { throw new Error('contract build reported no executable'); })();
    Object.assign(env, { EXACT_CONTRACT: contractBin, EXACT_ROOT: root }); // EXACT_ROOT: where it reads exact2's files (LLP 1174 D1)
    if (!ios) {
      compileFixtures(root, run, env, paths.namespace, 'EXACT', app.id);
      const swiftEnv = { ...env, MACOSX_DEPLOYMENT_TARGET: '14.0' }, scratch = resolve(paths.namespace, 'tests');
      runApple('swift', ['build', '--build-tests', '--scratch-path', scratch], { cwd: pkg, stdio: 'inherit', env: swiftEnv });
      return await macTests(pkg, scratch, swiftEnv, canvasGpu, only);
    }
    // The fixture's plan and hatch module (LLP 1075.003 §3.9), built for the
    // tests' simulator so they run its hatches over its routes: the glue, its
    // typed keys, its Swift.
    const fixture = resolveApp('native-fixture'), fixtureDir = resolve(paths.namespace, 'fixture-module');
    writeDataKeys(fixture, resolve(fixtureDir, 'ExactDataKeys.swift'), 'ios');
    // Its Contract under the identity of the app the tests link, which the
    // runner requires of a plan (an app's plan boots in no other app).
    const source = resolve(fixtureDir, 'app');
    mkdirSync(source, { recursive: true });
    cpSync(resolve(fixture.dir, 'app.contract'), resolve(source, 'app.contract'));
    writeFileSync(resolve(source, 'app.json'), JSON.stringify({ ...fixture.manifest, $schema: undefined, id: app.id, app: { ...fixture.manifest.app, id: app.id } }));
    env.TEST_RUNNER_EXACT_FIXTURE_PLAN = resolve(fixtureDir, 'app.plan');
    run(env.EXACT_CONTRACT, ['build', resolve(source, 'app.contract'), '-o', env.TEST_RUNNER_EXACT_FIXTURE_PLAN], { env });
    env.TEST_RUNNER_EXACT_FIXTURE_MODULE = resolve(fixtureDir, 'libexact_modules.dylib');
    writeFileSync(resolve(fixtureDir, 'ExactComposed.swift'), composedModule([], fixture.modules.apple.length > 0));
    runApple('xcrun', ['--sdk', 'iphonesimulator', 'swiftc', '-parse-as-library', '-emit-library', '-O', '-swift-version', '5', '-module-name', 'ExactAppModules',
      '-module-cache-path', resolve(fixtureDir, 'cache'), ...moduleSeam(resolve, root), resolve(fixtureDir, 'ExactComposed.swift'), resolve(fixtureDir, 'ExactDataKeys.swift'),
      ...fixture.modules.apple, '-target', iosTriple, '-o', env.TEST_RUNNER_EXACT_FIXTURE_MODULE]);
    if (!only || only.includes('PackageScreenIOSTests')) await packageViewFixture(root, fixtureDir, iosTriple, app.id, env, runApple);
    compileFixtures(root, run, env, fixtureDir, 'TEST_RUNNER_EXACT', app.id);
    if (process.env.EXACT_REQUIRED) env.TEST_RUNNER_EXACT_REQUIRED = process.env.EXACT_REQUIRED;
    const pick = args.includes('--sim') ? args[args.indexOf('--sim') + 1] : process.env.EXACT_SIM;
    const before = simulators();
    const idle = before.filter(d => /SimRuntime\.iOS/.test(d.runtime) && /^iPhone \d+ Pro$/.test(d.name) && d.state !== 'Booted');
    const newest = (d) => Number(/iOS-(\d+)-(\d+)/.exec(d.runtime)?.slice(1).join('.') ?? 0);
    const dev = simulator(pick ?? idle.sort((a, b) => newest(b) - newest(a))[0]?.udid, { hint: '--sim <udid|name> (or EXACT_SIM)' });
    const bootedHere = before.find(d => d.udid === dev.udid)?.state !== 'Booted';
    try {
      const destination = `platform=iOS Simulator,id=${dev.udid}`, derived = resolve(paths.namespace, 'ios-tests'), xcodeEnv = { ...env, IPHONEOS_DEPLOYMENT_TARGET: '17.0' };
      await iosTestRuns({ pkg, derived, destination, udid: dev.udid, env: xcodeEnv, canvasGpu, hostSource: resolve(root, 'host/apple/testhost/TestHost.swift'), triple: iosTriple, runApple, run, only });
    } finally { if (bootedHere) read('xcrun', ['simctl', 'shutdown', dev.udid]); }
  } finally { cargoRelease?.(); release(); }
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(new URL(import.meta.url))) {
  const args = guardFlags(['--ios', '--device', '--tvos', '--watchos'].some((flag) => process.argv.includes(flag)) ? 'ios' : 'mac', process.argv.slice(2));
  if (args.includes('--phone') && !args.includes('--device')) throw new Error('--phone needs --device; for a simulator use --sim <udid|name> (or EXACT_SIM)');
  useXcode(); if (args.includes('--release')) process.env.EXACT_UPDATE_TRUST = 'production';
  const earlyRefusal = args.includes('--test') ? (appleBuildRefusal(args) || (process.platform === 'darwin' && xcodeRefusal(args.includes('--ios') ? 'iphonesimulator' : 'macosx'))) : null;
  if (earlyRefusal) { console.error(earlyRefusal); process.exitCode = 1; } else (args.includes('--test') ? test(args) : main(args)).catch((error) => { console.error(error.rebuild ? `${error.message}: ${rebuildArgs(args)}` : error.message); process.exitCode = 1; });
}
