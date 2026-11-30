import { writePrivacyManifest } from './privacy.mjs';
// Apple bundle assembly. The build owns compilation and artifact publication.
// @ref LLP 1126 D2/D8 — an extension is packaged inside its app's cohort.
import { packageActivityArm, assertActivityRefusals } from './activities.mjs';
import { packageWidgets, packageAlarmExtension, widgetId, entryProfiles, activityEntries, platformWidgetEntries, macWidgetGroup, macWidgetEntitlements, widgetGroup, widgetAppKeys } from './widgets.mjs';
import { packageNotificationService, packageShareExtension, notificationServiceEntitlements, notificationServiceProfile, shareInfo, shareId, macShareEntitlements } from './extensions.mjs';
import { createHash } from 'node:crypto';
import { spawnSync } from './toolchain.mjs';
import { repackBase } from './native-extras.mjs';
import { resolve, basename, dirname } from 'node:path';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { verifyBakeFiles } from '../../scripts/app.mjs';
import { unclaimedNote } from '../../scripts/links.mjs';
import { webRefusal, browserEntitlements } from './documents.mjs';
import { memoryEntitlements, alarmKeys } from './plist.mjs';
import { listAssets } from '../web/serve.mjs';
import { appIcon, buildInfo, iosAssets, appleAssets, appleAssetsKey, bakedAssetInputs, copyNativeResources, IOS_RESOURCE_ROOT, iosBundleGrants, iosExecutableRefusal, shareIosResources, iconFiles, launchImageFiles, signingOrder, helperEntitlements, wrapFramework, assertArchiveFrameworks, plistFile } from './assets.mjs';
import { allows, profile, identity, embeddedProfile, installedProfiles } from './devices.mjs';
import { grantEntitlements, grantEntitlementValues, macHostIdentity, namedClip } from './presence.mjs';
import { stripForDistribution, stripProductionExecutable } from './link.mjs';
import { assertLibraryNames, placeLibrary } from '../../scripts/package-libraries.mjs';
import { embedWatch, watchProfiles, watchSyncKeys, watchSyncSelected } from './watch.mjs';
import { fileURLToPath } from 'node:url';
// The App Intents module the bundle places, built before the executable links it (LLP 1133.023 D8).
export { buildIntents, shortcutKeys } from './intents.mjs';
import { offeredControls } from './controls.mjs';
const root = resolve(fileURLToPath(new URL('../..', import.meta.url)));

const run = (cmd, args, opts = {}) => {
  const r = spawnSync(cmd, args, { cwd: root, ...opts, stdio: opts.stdio === 'ignore' ? ['ignore', 'ignore', 'pipe'] : opts.stdio ?? 'inherit' });
  if (r.status !== 0) throw new Error(`${cmd} failed (${r.status ?? r.error?.message})${r.stderr?.length ? ': ' + String(r.stderr).trim() : ''}`);
  return r;
};
export function placeMacDylibs(directory, libraries) {
  for (const library of libraries) {
    const destination = resolve(directory, library.load);
    rmSync(destination, { force: true });
    copyFileSync(library.built, destination);
  }
}
function placeSwiftResources(directory, resources) {
  for (const from of new Set(resources)) cpSync(from, resolve(directory, basename(from)), { recursive: true });
}
function libraryPrivacyManifests(library, captured) {
  const paths = new Set([library?.privacyManifest, ...(library?.privacyManifestPaths ?? [])]);
  return [...captured.filter(manifest => paths.has(manifest.path)), ...(library?.privacyManifests ?? [])];
}
export function assembleMac({intents, shared, library, moduleLibraries = [], packageLibraries = [], packageResources = [], serviceDylibs, macWidgets, shareTeam = null, shareProfile = null, provisioning = null, sandbox = null, unsigned = false, triple, appleReach, hasWeb, webLoadName, args, app, paths, binDir, libDir, bin, loadName, hasGpu, dylib, moduleDylibs, looseArms, hasSvg, svgLoadName, modulesLoadName, modulesBuilt, svgBuilt, canvasGpuLoadName, canvasGpuBuilt, sha1, linkRoot, swiftc, buildReceipt, development, bakedCompat, rosterKeys, production, distribution, stampSdk, products, composition, sdk, bakedPlan, cleanup}, {runApple, appleArtifacts, macInfoPlist, copyAppleStaticTrees, writeUsageStrings, receipt, shippedReceipt, assertAppleIdentity, placeAppleArtifact, infoPlist, distributionKeys, copyAppleGpuProducts, entitlements}) {
    const sign = args => run('codesign', args, { stdio: 'ignore', macDevelopmentSign: !distribution });
    assertLibraryNames([library, ...moduleLibraries, ...packageLibraries, shared && { placed: shared.framework }].filter(Boolean));
    // `--bundle`'s assembled `.app`, when one was asked for: what `--run`
    // then launches, so the running process has the app's bundle identity —
    // its Info.plist, its document types, its Dock tile (LLP 1033 D2).
    let bundlePath = null;
    const symbols = resolve(binDir, `${paths.executable}.dSYMs`);
    if (production) rmSync(symbols, { recursive: true, force: true });
    const { team: widgetTeam = null, profiles = null } = macWidgets ?? {};
    // The share extension's group is the team's, as the widgets' is (LLP 1133.024 D4): ad hoc, the app has no inbox.
    const team = widgetTeam ?? shareTeam;
    if (app.manifest.share_target && !team) console.log('Mac share extension: this build is signed ad hoc (EXACT_IDENTITY=-); building without it (LLP 1133.024 D4).');
    const shareGroup = app.manifest.share_target && team ? macWidgetGroup(app, team) : null;
    const widgetKeys = { ...shareInfo(app, shareGroup), ...(shared ? widgetAppKeys(app, 'macos', {
      group: macWidgetGroup(app, team), keychain: profiles?.keychain,
      generation: createHash('sha256').update(JSON.stringify([bakedCompat.id, buildReceipt.graph.artifacts])).digest('hex'),
    }) : {}) };
    if (shared && !profiles) console.log('Mac widgets: no shared Keychain profiles; entries with requiresSecrets show the placeholder (LLP 1126.001 §5 Q5).');
    // What a macOS profile authorizes (LLP 1133.010 D7) is signed beside the widgets' group, under the one profile, and
    // `mac --sandbox`'s App Sandbox entitlements beside both (LLP 1030.005 D4).
    const own = { ...provisioning?.entitlements, ...sandbox };
    const ent = shared || shareGroup || provisioning || sandbox ? resolve(linkRoot, 'mac-entitlements.plist') : null;
    if (ent) writeFileSync(ent, shared || shareGroup ? macWidgetEntitlements({ app, team, profiles, extra: own }) : plistFile(own));
    // Replace the dylib, never overwrite it in place: a running app may still
    // have the old one mapped, and rewriting a mapped, ad-hoc-signed file poisons
    // the kernel's cached signature for that inode — every later dlopen dies with
    // SIGKILL (Code Signature Invalid). A new file is a new inode.
    const gpuDest = resolve(binDir, loadName);
    rmSync(gpuDest, { force: true });
    if (hasGpu) copyFileSync(resolve(libDir, dylib), gpuDest);
    for (const m of moduleDylibs) { rmSync(resolve(binDir, m.load), { force: true }); copyFileSync(resolve(libDir, m.built), resolve(binDir, m.load)); }
    const loaded = [...looseArms.filter(([has]) => has).map(([, , name]) => name), ...(hasSvg ? [svgLoadName] : [])];
    for (const [has, built, name] of looseArms) { rmSync(resolve(binDir, name), { force: true }); if (has) copyFileSync(built, resolve(binDir, name)); }
    rmSync(resolve(binDir, modulesLoadName), { force: true });
    if (modulesBuilt) copyFileSync(modulesBuilt, resolve(binDir, modulesLoadName));
    placeMacDylibs(binDir, [...serviceDylibs, ...packageLibraries]);
    placeSwiftResources(binDir, packageResources);
    rmSync(resolve(binDir, svgLoadName), { force: true });
    if (hasSvg) copyFileSync(svgBuilt, resolve(binDir, svgLoadName));
    rmSync(resolve(binDir, canvasGpuLoadName), { force: true });
    if (canvasGpuBuilt) copyFileSync(canvasGpuBuilt, resolve(binDir, canvasGpuLoadName));
    // The app's kept secrets live in the login keychain, whose ACL trusts the
    // creating app by its code signature (LLP 1018 D7): signed with the team's
    // identity a rebuild keeps them; ad-hoc, every rebuild is a new app and
    // the keychain asks again — before the first frame.

    // The bundle's plist — what a `.app` would carry when one is assembled —
    // is written beside the bare executable under its product's name, never
    // as `Info.plist`: codesign treats an `Info.plist` adjacent to a bare
    // Mach-O as a bundle's and seals the whole directory (169 files), so the
    // next write there — the receipt, another product, another app's plist —
    // fails verification and the binary is killed at launch (Weird Castle's
    // manifest found it). The signing identifier is the app's id, explicit,
    // so two apps built here are two identities to the keychain (LLP 1018 D7).
    rmSync(resolve(binDir, 'Info.plist'), { force: true });
    rmSync(resolve(binDir, '_CodeSignature'), { recursive: true, force: true });
    const assetKeys = appleAssets(app, binDir, { platform: 'macos', kept: { dir: resolve(linkRoot, 'assets'), stamp: swiftc }, icons: buildReceipt.graph.appleIcons ?? [], expected: buildReceipt.binary.metadata.appleAssetCatalogs ?? [] });
    writeFileSync(resolve(binDir, `${paths.executable}-Info.plist`), macInfoPlist(app, { development, distributed: distribution, reach: appleReach, icon: { ...widgetKeys, ...rosterKeys, ...assetKeys, ...buildInfo(app, { root, production: production || distribution, ...stampSdk }) } }));
    // Xcode's strip can leave Rust dylibs with a LINKEDIT string pool dyld refuses (build.mjs).
    // The listener is the Mac-only loose arm, with no iOS framework.
    const unstripped = [svgLoadName, canvasGpuLoadName, ...looseArms.filter(([, , , framework]) => framework === null).map(([, , name]) => name)];
    for (const file of new Set([...loaded, ...(hasWeb ? [webLoadName] : []), ...(modulesBuilt ? [modulesLoadName] : []), ...(canvasGpuBuilt ? [canvasGpuLoadName] : []), ...serviceDylibs.map(svc => svc.load), ...packageLibraries.map(p => p.load)])) {
      stripProductionExecutable(resolve(binDir, file), { production, dsym: resolve(symbols, `${file}.dSYM`), strip: !unstripped.includes(file) });
      sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', resolve(binDir, file)]);
    }
    sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', '--identifier', app.id, bin]);
    for (const p of products.slice(1)) sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', '--identifier', `${app.id}.${p.toLowerCase()}`, resolve(binDir, p)]);
    // The receipt beside it (LLP 1030 D2).
    writeFileSync(resolve(binDir, 'receipt.json'), receipt(app, { compatibilityId:bakedCompat.id, build:buildReceipt, composition, platform: 'macos', target: process.arch === 'arm64' ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin', sdk, identity: sha1 ?? 'ad-hoc', profile: provisioning ? { name: provisioning.profile.name, team: provisioning.profile.team, expires: provisioning.profile.expires } : profiles ? { name: profiles.app.name, team, expires: profiles.app.expires } : null, entitlements: ent ? readFileSync(ent, 'utf8') : null, gpu: hasGpu ? dylib : null, development }));
    // A local .app gives Launch Services an owner for development links, and is what `--run` launches (a bare executable has no Info.plist).
    // A profile's entitlements hold only in a bundle that embeds it.
    // What runs beside an executable in its bundle's MacOS directory: the app's and the sample host's.
    const beside = [...loaded, ...(canvasGpuBuilt ? [canvasGpuLoadName] : []), ...(modulesBuilt ? [modulesLoadName] : []), ...serviceDylibs.map(svc => svc.load), ...packageLibraries.map(p => p.load), ...(hasGpu ? [loadName] : []), ...moduleDylibs.map(m => m.load)];
    if (shared || provisioning || unsigned || args.includes('--bundle') || args.includes('--run') || buildReceipt.binary.metadata.appleAssetCatalogs?.length) {
      const bundleDestination = unsigned ? paths.bundle : appleArtifacts(app).bundle;
      const output = resolve(bundleDestination, '..');
      mkdirSync(output, { recursive: true });
      // Assemble beside the stable app path, then replace atomically (LLP 1033 D2).
      const stage = mkdtempSync(resolve(output, '.build-'));
      cleanup.push(stage);
      const bundle = resolve(stage, basename(bundleDestination)), contents = resolve(bundle, 'Contents');
      const executables = resolve(contents, 'MacOS'), resources = resolve(contents, 'Resources');
      mkdirSync(executables, { recursive: true });
      mkdirSync(resources);
      for (const file of [paths.executable, ...beside]) copyFileSync(resolve(binDir, file), resolve(executables, file));
      writeFileSync(resolve(contents, 'Info.plist'), macInfoPlist(app, { development, distributed: distribution, reach: appleReach, icon: { ...widgetKeys, ...rosterKeys, ...assetKeys, ...buildInfo(app, { root, production: production || distribution, ...stampSdk }) } }));
      copyAppleStaticTrees(paths.capture, resources);
      placeSwiftResources(resources, packageResources);
      for (const file of ['Assets.car', ...(assetKeys.CFBundleIconFile ? [`${assetKeys.CFBundleIconFile}.icns`] : [])]) if (existsSync(resolve(binDir, file))) copyFileSync(resolve(binDir, file), resolve(resources, file));
      verifyBakeFiles(bakedCompat, bakedPlan, listAssets(resources, true, ['typescript']));
      writeFileSync(resolve(contents, 'Info.plist'), macInfoPlist(app, { development, distributed: distribution, reach: appleReach, icon: { ...widgetKeys, ...rosterKeys, ...appIcon(app, resources, 'macos'), ...assetKeys, ...buildInfo(app, { root, production: production || distribution, ...stampSdk }) } }));
      writeUsageStrings(appleReach, resources);
      if (provisioning) copyFileSync(provisioning.profile.path, resolve(contents, 'embedded.provisionprofile'));
      intents?.place(resources); // LLP 1133.023 D8: the faces' App Intents metadata
      const whole = readFileSync(resolve(binDir, 'receipt.json'), 'utf8');
      writeFileSync(resolve(resources, 'receipt.json'), distribution ? shippedReceipt(whole) : whole);
      // Preserve the GPU artifact signatures that the baked receipt names.
      for (const file of [...loaded, ...(canvasGpuBuilt ? [canvasGpuLoadName] : []), ...(modulesBuilt ? [modulesLoadName] : []), ...serviceDylibs.map(svc => svc.load), ...packageLibraries.map(p => p.load)]) sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', resolve(executables, file)]);
      copyNativeResources(app, contents, buildReceipt.binary.metadata.nativeResources ?? []);
      // Prebuilt frameworks keep their linker output and are signed before the bundle (LLP 1154 D3).
      placeMacLibraries(resolve(contents, 'Frameworks'), { library, moduleLibraries },
        (placed) => sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', placed]),
        (lib, placed) => stripProductionExecutable(resolve(placed, lib.link), { production, dsym: resolve(symbols, `${basename(placed)}.dSYM`), strip: false }));
      if (shared) {
        const frameworks = resolve(contents, 'Frameworks');
        mkdirSync(frameworks, { recursive: true });
        cpSync(shared.framework, resolve(frameworks, 'ExactCore.framework'), { recursive: true, verbatimSymlinks: true });
        writePrivacyManifest(resolve(frameworks, 'ExactCore.framework/Resources'), [resolve(frameworks, 'ExactCore.framework/ExactCore')], { mac: true, apiManifests: (buildReceipt.binary.privacyManifests ?? []).slice(0, 1) });
        if (profiles) copyFileSync(profiles.app.path, resolve(contents, 'embedded.provisionprofile'));
        packageWidgets({ app, bundle, shared, directory: linkRoot, sdk, triple, platform: 'macos',
          runApple, production: production || distribution, symbols, profile: profiles?.extension,
          entitlements: macWidgetEntitlements({ app, team, profiles, extension: true }),
          sign: (extension, path) => sign(['--force', '--sign', sha1, '--timestamp=none', '--entitlements', path, extension]) });
        for (const name of readdirSync(frameworks)) {
          if (name.endsWith('.framework') && ![library, ...moduleLibraries].some(lib => name === basename(lib?.placed ?? ''))) stripProductionExecutable(resolve(frameworks, name, basename(name, '.framework')), { production, dsym: resolve(symbols, `${name}.dSYM`) });
          sign(['--force', '--sign', sha1, '--timestamp=none', resolve(frameworks, name)]);
        }
      }
      if (shareGroup) packageShareExtension({ app, bundle, directory: linkRoot, sdk, triple, platform: 'macos', group: shareGroup, runApple, production, symbols, profile: shareProfile, entitlements: macShareEntitlements(shareGroup, shareProfile, shareId(app)),
        sign: (extension, path) => sign(['--force', '--sign', sha1, '--timestamp=none', '--entitlements', path, extension]) });
      const nativeRoots = (app.manifest.host?.macos?.resources ?? []).map(({to}) => resolve(contents, to)), order = signingOrder(bundle, bakedCompat);
      // A runtime exception's target is checked here, not first at release (LLP 1069.008 D9); a development build signs without the hardened runtime, so with no entitlements.
      helperEntitlements(bundle, app.manifest, bakedCompat, order);
      for (const file of order.filter(file => nativeRoots.some(root => file === root || file.startsWith(root + '/')))) sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', file]);
      writePrivacyManifest(resources, [paths.executable, ...loaded, ...(canvasGpuBuilt ? [canvasGpuLoadName] : []), ...(modulesBuilt ? [modulesLoadName] : []), ...serviceDylibs.map(svc => svc.load), ...packageLibraries.map(p => p.load), ...(hasGpu ? [loadName] : []), ...moduleDylibs.map(m => m.load)].map(name => resolve(executables, name)), { mac: true,
        manifests: [...(buildReceipt.binary.privacyManifests ?? []), ...packageLibraries.flatMap(p => p.privacyManifests ?? [])] });
      sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', ...(ent ? ['--entitlements', ent] : []), bundle]);
      const placed = bundleDestination;
      assertAppleIdentity(app, resolve(executables, paths.executable), bakedCompat.id, shared && resolve(contents, 'Frameworks/ExactCore.framework/ExactCore'));
      placeAppleArtifact(bundle, placed);
      rmSync(stage, { recursive: true, force: true });
      bundlePath = placed;
      if (!unsigned) console.log(`local client: ${placed}\n  ${development ? `Open this app once to register its opening link for ${development.origins[0]}.` : 'No development opening link: build with --url <dev server URL> to register one.'}`);
    }
    // The sample host (LLP 1031 D10) is a bundle beside the app's, as on iOS: its executable over the app's resources
    // and frameworks, under the app's profile and entitlements when the app's build has a profile, so what a profile
    // grants (iCloud, push, a keychain group) holds in its sessions too (#396).
    if (products.includes('ExactHostMac')) {
      const signedBy = provisioning?.profile ?? profiles?.app ?? null, host = macHostIdentity(app, signedBy);
      const destination = appleArtifacts(app, { host: true }).bundle;
      mkdirSync(dirname(destination), { recursive: true });
      const stage = mkdtempSync(resolve(dirname(destination), '.host-'));
      cleanup.push(stage);
      const bundle = resolve(stage, basename(destination)), contents = resolve(bundle, 'Contents');
      const executables = resolve(contents, 'MacOS'), resources = resolve(contents, 'Resources'), plist = resolve(contents, 'Info.plist');
      mkdirSync(executables, { recursive: true });
      mkdirSync(resources);
      for (const file of ['ExactHostMac', ...beside]) copyFileSync(resolve(binDir, file), resolve(executables, file));
      // The app's plist under the host's name and identity, with no document type, link scheme or vendor key: those are the app's.
      writeFileSync(plist, macInfoPlist(app, { distributed: distribution, reach: appleReach, vendor: false, icon: { ...rosterKeys, ...assetKeys, ...buildInfo(app, { root, production: production || distribution, ...stampSdk }) } }));
      for (const key of ['CFBundleDocumentTypes', 'UTExportedTypeDeclarations', 'CFBundleURLTypes']) spawnSync('plutil', ['-remove', key, plist], { stdio: 'ignore' });
      for (const [key, value] of [['CFBundleExecutable', 'ExactHostMac'], ['CFBundleIdentifier', host.id], ['CFBundleName', host.name], ['CFBundleDisplayName', host.name]]) run('plutil', ['-replace', key, '-string', value, plist]);
      copyAppleStaticTrees(paths.capture, resources);
      placeSwiftResources(resources, packageResources);
      for (const file of ['Assets.car', ...(assetKeys.CFBundleIconFile ? [`${assetKeys.CFBundleIconFile}.icns`] : [])]) if (existsSync(resolve(binDir, file))) copyFileSync(resolve(binDir, file), resolve(resources, file));
      verifyBakeFiles(bakedCompat, bakedPlan, listAssets(resources, true, ['typescript']));
      writeUsageStrings(appleReach, resources);
      copyFileSync(resolve(binDir, 'receipt.json'), resolve(resources, 'receipt.json'));
      if (signedBy) copyFileSync(signedBy.path, resolve(contents, 'embedded.provisionprofile'));
      for (const file of [...loaded, ...(canvasGpuBuilt ? [canvasGpuLoadName] : []), ...(modulesBuilt ? [modulesLoadName] : []), ...serviceDylibs.map(svc => svc.load), ...packageLibraries.map(p => p.load)]) sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', resolve(executables, file)]);
      copyNativeResources(app, contents, buildReceipt.binary.metadata.nativeResources ?? []);
      const frameworks = resolve(contents, 'Frameworks');
      placeMacLibraries(frameworks, { library, moduleLibraries }, (placed) => sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', placed]));
      if (shared) {
        mkdirSync(frameworks, { recursive: true });
        cpSync(shared.framework, resolve(frameworks, 'ExactCore.framework'), { recursive: true, verbatimSymlinks: true });
        sign(['--force', '--sign', sha1, '--timestamp=none', resolve(frameworks, 'ExactCore.framework')]);
      }
      const nativeRoots = (app.manifest.host?.macos?.resources ?? []).map(({to}) => resolve(contents, to)), order = signingOrder(bundle, bakedCompat);
      helperEntitlements(bundle, app.manifest, bakedCompat, order);
      for (const file of order.filter(file => nativeRoots.some(root => file === root || file.startsWith(root + '/')))) sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', file]);
      sign(['--force', '--sign', sha1 ?? '-', '--timestamp=none', ...(ent ? ['--entitlements', ent] : []), bundle]);
      assertAppleIdentity(app, resolve(executables, 'ExactHostMac'), bakedCompat.id, shared && resolve(frameworks, 'ExactCore.framework/ExactCore'));
      placeAppleArtifact(bundle, destination);
      console.log(`sample host: ${destination} (${host.id}${signedBy ? `, under "${signedBy.name}"` : ''})`);
    }
    if (unsigned && !bundlePath) throw new Error('Mac --unsigned produced no .app bundle');
    return bundlePath;
}
/** The app's prebuilt frameworks (LLP 1154 D3), its own and its native modules' dynamic xcframeworks, each placed in
 * `frameworks` and signed (`sign`) before the bundle; `each` sees each one first. The Mac app and its sample host both
 * carry them: the module code in either loads them from `@loader_path/../Frameworks`. */
export function placeMacLibraries(frameworks, { library, moduleLibraries = [] }, sign, each = () => {}) {
  return [...(library ? [library] : []), ...moduleLibraries].map((lib) => {
    const placed = placeLibrary(lib, frameworks);
    each(lib, placed);
    sign(placed);
    return placed;
  });
}

export function assembleIOS({intents, shared, library, moduleLibraries = [], packageLibraries = [], packageResources = [], serviceDylibs, triple, app, paths, binDir, bin, clipBin, device, development, appleReach, tv, bakedCompat, bakedPlan, ipa, linkRoot, swiftc, buildReceipt, rosterKeys, sdkName, production, distribution, stampSdk, libDir, gpuArtifacts, looseArms, modulesBuilt, modulesLoadName, hasSvg, svgBuilt, svgLoadName, svgFilterBuilt, svgFilterLibraryName, canvasGpuBuilt, canvasGpuLoadName, args, unsigned, prof, ph, sha1, composition, destination, target, sdk, hasGpu, dylib, alarm = null, notification = null, watch = false}, {runApple, appleArtifacts, macInfoPlist, copyAppleStaticTrees, writeUsageStrings, receipt, shippedReceipt, assertAppleIdentity, placeAppleArtifact, infoPlist, distributionKeys, copyAppleGpuProducts, entitlements, appClip}) {
  assertLibraryNames([library, ...moduleLibraries, ...packageLibraries, shared && { placed: shared.framework }].filter(Boolean));
  // The bundle, assembled from scratch (new inodes, see above), with the app's assets (a phone reads no other
  // machine's paths); ad-hoc signed for a simulator, signed with the team's identity, profile, and entitlements for a phone.
  iosBundleGrants(app.manifest, bakedCompat.inputs?.grantCeiling);
  iosExecutableRefusal(app.manifest, paths.executable);
  const bundle = resolve(binDir, basename(paths.bundle));
  // Keep framework symbols outside the bundle, beside the app's own dSYM (build.mjs).
  const symbols = production ? `${ipa ? ipa.replace(/\.ipa$/, '') : resolve(binDir, paths.executable)}.dSYMs` : null, frameworkSaved = new Map();
  if (symbols) rmSync(symbols, { recursive: true, force: true });
  mkdirSync(resolve(bundle, 'Frameworks'), { recursive: true });
  if (shared) cpSync(shared.framework, resolve(bundle, 'Frameworks/ExactCore.framework'), { recursive: true });
  copyFileSync(bin, resolve(bundle, paths.executable));
  writeFileSync(resolve(bundle, 'Info.plist'), infoPlist(app, device, { development, distributed: distribution, reach: appleReach, tv }));
  const refused = webRefusal(app, distribution, tv);
  if (refused) console.log(refused);
  const unclaimed = tv && unclaimedNote(app.manifest, 'tvos');
  if (unclaimed) console.log(unclaimed);
  // The GPU crate's shaders (LLP 1030 D8): files the presenter registers
  // with the module before a surface is created, never strings in the dylib.
  copyAppleStaticTrees(paths.capture, bundle);
  // `host.ios.resources`, before anything is signed: `bundle:/` (LLP 1133.007 D6).
  copyNativeResources(app, resolve(bundle, IOS_RESOURCE_ROOT), buildReceipt.binary.metadata.nativeResources ?? [], 'ios');
  verifyBakeFiles(bakedCompat, bakedPlan, listAssets(bundle, true, ['typescript']));
  const assetKeys = iosAssets(app, bundle, device, { tv, catalog: production, requireIcon: distribution, kept: { dir: resolve(linkRoot, 'assets'), stamp: swiftc }, ...bakedAssetInputs(buildReceipt.graph), expected: buildReceipt.binary.metadata.appleAssetCatalogs ?? [], ...(tv ? {} : { expectedLaunchImage: buildReceipt.binary.metadata.launchImage ?? null }) });
  // Experimental: a development archive records what its icons were made from and the keys they gave Info.plist, so a
  // repack (repack.mjs) whose icon inputs are the same takes the base's icons instead of drawing them again.
  if (repackBase({ ios: true, tv, device, ipa, developmentArchive: args.includes('--development'), distribution: distribution || production })) buildReceipt.assets = { key: appleAssetsKey(app, { platform: 'ios', device, catalog: production, stamp: swiftc, ...bakedAssetInputs(buildReceipt.graph) }), keys: assetKeys, stamp: swiftc };
  const stamp = { ...rosterKeys, ...(production ? distributionKeys(sdkName) : {}), ...buildInfo(app, { root, archive: !!ipa && distribution, production: production || distribution, ...stampSdk }) };
  writeFileSync(resolve(bundle, 'Info.plist'), infoPlist(app, device, { development, distributed: distribution, reach: appleReach, icon: { ...assetKeys, ...(!tv ? watchSyncKeys(app, bakedCompat.inputs?.grantCeiling) : {}) }, distribution: stamp, tv }));
  if (!tv && watchSyncSelected(app)) writeFileSync(resolve(bundle, 'watch-sync.plan'), bakedPlan);
  if (shared) run('plutil', ['-insert', 'ExactWidgetGeneration', '-string', createHash('sha256').update(JSON.stringify([bakedCompat.id, buildReceipt.graph.artifacts])).digest('hex'), resolve(bundle, 'Info.plist')]);
  writeUsageStrings(appleReach, bundle);
  // AlarmKit's countdown is a Live Activity the extension draws (LLP 1133.030 D8 item 2).
  for (const [key, value] of Object.entries(alarmKeys(alarm, tv))) run('plutil', ['-replace', key, '-bool', String(value), resolve(bundle, 'Info.plist')]);
  intents?.place(bundle); // LLP 1133.023 D8: the faces' App Intents metadata
  placeSwiftResources(bundle, packageResources);
  copyAppleGpuProducts(libDir, resolve(bundle, 'Frameworks'), gpuArtifacts, production);
  for (const [has, built, name] of looseArms) if (has) copyFileSync(built, resolve(bundle, 'Frameworks', name));
  for (const lib of [...(library ? [library] : []), ...moduleLibraries]) placeLibrary(lib, resolve(bundle, 'Frameworks')); // signed below (LLP 1154 D3)
  if (modulesBuilt) copyFileSync(modulesBuilt, resolve(bundle, 'Frameworks', modulesLoadName));
  for (const svc of [...serviceDylibs, ...packageLibraries]) copyFileSync(svc.built, resolve(bundle, 'Frameworks', svc.load));
  if (hasSvg) copyFileSync(svgBuilt, resolve(bundle, 'Frameworks', svgLoadName));
  if (svgFilterBuilt) copyFileSync(svgFilterBuilt, resolve(bundle, svgFilterLibraryName));
  if (canvasGpuBuilt) copyFileSync(canvasGpuBuilt, resolve(bundle, 'Frameworks', canvasGpuLoadName));
  // A sibling bundle runs the app's executable target over the app's frameworks, assets and resources from an
  // Info.plist of its own: the sample host (`--host`) and the App Clip (LLP 1126 D12: an App Clip is an app, the
  // whole one, under a second identity). `bundles` is signed in order: the clip before the app that holds it.
  const sibling = (path, executable, plist) => {
    mkdirSync(resolve(path, 'Frameworks'), { recursive: true });
    copyFileSync(executable[0], resolve(path, executable[1]));
    writeFileSync(resolve(path, 'Info.plist'), plist);
    writeUsageStrings(appleReach, path);
    copyAppleStaticTrees(paths.capture, path);
    placeSwiftResources(path, packageResources);
    shareIosResources(app.manifest, bundle, path);
    if (existsSync(resolve(bundle, 'Assets.car'))) copyFileSync(resolve(bundle, 'Assets.car'), resolve(path, 'Assets.car'));
    for (const f of readdirSync(resolve(bundle, 'Frameworks'))) cpSync(resolve(bundle, 'Frameworks', f), resolve(path, 'Frameworks', f), { recursive: true });
    if (svgFilterBuilt) copyFileSync(svgFilterBuilt, resolve(path, svgFilterLibraryName));
  };
  const clip = tv ? null : appClip(app);
  // The clip's bundle gets the resources folder too; the sample host's executable is `ExactHostIOS`.
  if (clip) iosExecutableRefusal(app.manifest, clip.executable, 'host.ios.appClip.name');
  const bundles = [[bundle, 'app']];
  if (clip) {
    const clipBundle = resolve(bundle, 'AppClips', `${clip.executable}.app`);
    sibling(clipBundle, [device ? bin : clipBin, clip.executable], infoPlist(app, device, { distributed: distribution, executable: clip.executable, id: clip.id, name: clip.name, clip: true, reach: appleReach, icon: assetKeys, distribution: stamp }));
    // The clip's plist names the app's icon files and launch image, so it holds them too, not only Assets.car (expo/exact-build#7).
    for (const file of [...iconFiles(assetKeys, bundle), ...launchImageFiles(assetKeys, bundle)]) copyFileSync(resolve(bundle, file), resolve(clipBundle, file));
    bundles.unshift([clipBundle, 'clip']);
  }
  if (args.includes('--host')) {
    const hostBundle = resolve(binDir, 'ExactHostIOS.app');
    // The sample host takes no development link: it would share the scheme.
    sibling(hostBundle, [resolve(binDir, 'ExactHostIOS'), 'ExactHostIOS'], infoPlist(app, device, { distributed: distribution, executable: 'ExactHostIOS', id: `${app.id}.host`, name: 'Host (not Exact)', reach: appleReach, icon: { ...rosterKeys, ...(assetKeys.NSAccentColorName ? { NSAccentColorName: assetKeys.NSAccentColorName } : {}) }, distribution: buildInfo(app, { root, production: production || distribution, ...stampSdk }) }));
    bundles.push([hostBundle, 'host']);
  }
  // A grant's signing entitlement needs a profile that allows it, which a
  // team wildcard never does for HealthKit (LLP 1069.008.000 D4).
  const required = appleReach?.entitlements ?? [], appRequired = [...required, ...browserEntitlements({ ...app, widgetTV: tv }, distribution), ...memoryEntitlements({ ...app, widgetTV: tv })];
  const values = grantEntitlementValues(app, appleReach);
  // With entries, the app's and the extension's profiles together, each granting the shared groups (LLP 1126.001 WP13).
  const provisioned = device && !unsigned && (shared || (!tv && app.manifest.share_target)) ? entryProfiles({ app, udid: ph?.udid, required: appRequired, values }) : null;
  const appProfile = device && !unsigned ? provisioned?.app ?? (allows(prof, appRequired, values) ? prof : profile(ph?.udid, app.id, appRequired, { values })) : null;
  if (distribution && clip && appProfile && !namedClip(app, appProfile)) console.error(`host/apple: the app's profile "${appProfile.name}" does not let the app name its App Clip ${clip.id}, as App Store Connect asks (ITMS-90876). A profile made before the clip's App ID was registered cannot: make it again.`);
  // The clip's profile is for its own App ID, of the app's profile's team, prefix and method, as the extension's is.
  const profiles = { host: () => profile(ph?.udid, `${app.id}.host`, required, { values: grantEntitlementValues({ id: `${app.id}.host` }, appleReach) }), clip: () => embeddedProfile(ph?.udid, clip.id, appProfile, [...grantEntitlements({ ...app, clipParent: app.id }, required), 'com.apple.developer.parent-application-identifiers', 'com.apple.developer.on-demand-install-capable']) };
  const packageManifests = (buildReceipt.binary.privacyManifests ?? []).slice(1);
  // `watch`: a device build embeds the watch app, signed with profiles of the app's team, prefix and method.
  const companion = watch && appProfile ? watchProfiles({ app, udid: ph?.udid, like: appProfile }) : [];
  for (const [assembled, kind] of bundles) {
    const id = kind === 'host' ? `${app.id}.host` : kind === 'clip' ? clip.id : app.id, executable = kind === 'host' ? 'ExactHostIOS' : kind === 'clip' ? clip.executable : paths.executable;
    const keptSymbols = ipa || kind !== 'host' ? symbols : resolve(binDir, `${executable}.dSYMs`);
    const signingProfile = appProfile ? (kind === 'app' ? appProfile : profiles[kind]()) : null;
    const controls = kind === 'app' && !tv ? offeredControls(bakedCompat, 'ios') : [];
    // An extension without widgets or activities (an alarm's countdown, controls) takes the app's team's profile for its id.
    const alarmProfile = signingProfile && !shared && (alarm || controls.length) && !tv && kind === 'app' ? embeddedProfile(ph?.udid, widgetId(app), signingProfile) : null;
    const signingIdentity = signingProfile ? identity(signingProfile.team, { profiles: [signingProfile, ...(kind === 'app' ? [provisioned?.extension, provisioned?.share, alarmProfile, ...companion] : [])].filter(Boolean) }) : sha1;
    const ent = resolve(binDir, kind === 'app' ? 'entitlements.plist' : `${kind}-entitlements.plist`);
    if (signingProfile) copyFileSync(signingProfile.path, resolve(assembled, 'embedded.mobileprovision'));
    // Unsigned, the re-signer's profile decides; ask for no debugger, as a distribution profile grants none.
    writeFileSync(ent, entitlements({ ...app, id, widgetTV: tv, widgetHost: kind === 'host', ...(kind === 'clip' ? { clipParent: app.id } : {}) }, signingProfile?.team, signingProfile?.dev ?? !unsigned, appleReach, { simulator: !device, prefix: signingProfile?.prefix, allows: signingProfile?.entitlements ?? [], profile: signingProfile, distributed: distribution }));
    if (shared && kind === 'app') {
      const group = JSON.parse(runApple('plutil', ['-convert', 'json', '-o', '-', ent], { read: true }).stdout)['keychain-access-groups'][0];
      const keys = widgetAppKeys(app, 'ios', { group: widgetGroup(app), keychain: group });
      for (const key of ['ExactKeychainAccessGroup', 'ExactWidgetTypeScript']) runApple('plutil', ['-insert', key, typeof keys[key] === 'boolean' ? '-bool' : '-string', String(keys[key]), resolve(assembled, 'Info.plist')]);
    }
    verifyBakeFiles(bakedCompat, bakedPlan, listAssets(assembled, true, ['typescript']));
    assertAppleIdentity(app, resolve(assembled, executable), bakedCompat.id);
    const whole = receipt(app, { compatibilityId: bakedCompat.id, build: buildReceipt, composition,
      platform: destination, target, sdk, identity: signingIdentity,
      profile: signingProfile ? { name: signingProfile.name, team: signingProfile.team, expires: signingProfile.expires } : null,
      entitlements: readFileSync(ent, 'utf8'), gpu: hasGpu ? dylib : null, development: kind === 'app' ? development : null });
    writeFileSync(resolve(assembled, 'receipt.json'), production ? shippedReceipt(whole) : whole);
    if (production) {
      const beside = kind === 'clip' && !device ? clipBin : ipa && kind === 'app' ? ipa.replace(/\.ipa$/, '') : resolve(binDir, executable);
      mkdirSync(dirname(beside), { recursive: true }); writeFileSync(`${beside}.receipt.json`, whole);
      const platform = tv ? (device ? 'AppleTVOS' : 'AppleTVSimulator') : device ? 'iPhoneOS' : 'iPhoneSimulator';
      for (const [loose, name] of [
        ...looseArms.map(([, , load, framework]) => [load, framework]),
        [modulesLoadName, 'ExactModules'], [svgLoadName, 'ExactSvg'], [canvasGpuLoadName, 'ExactCanvasGpu'],
        ...serviceDylibs.map(svc => [svc.load, svc.framework]), ...packageLibraries.map(p => [p.load, p.framework]),
      ]) {
        const library = packageLibraries.find(p => p.framework === name);
        wrapFramework(resolve(assembled, 'Frameworks'), loose, name, app, platform, {
          apiManifests: (buildReceipt.binary.privacyManifests ?? []).slice(0, 1), modules: name === 'ExactModules' || !!library,
          manifests: libraryPrivacyManifests(library, packageManifests),
        });
      }
    }
    if (shared && kind === 'app' && activityEntries(app).length) packageActivityArm({ app, bundle: assembled, shared, sdk, triple, device, runApple });
    // Controls alone share the extension an alarm's countdown would have had to itself.
    if ((shared || controls.length) && kind === 'app') packageWidgets({ app, bundle: assembled, shared, directory: linkRoot, sdk, triple, device, alarm: tv ? null : alarm, controls,
      runApple, production: production || distribution, symbols: keptSymbols ?? linkRoot, profile: provisioned?.extension ?? alarmProfile,
      // The extension's identifier and shared Keychain group under its own profile's prefix (entryProfiles refused a pair whose prefixes differ);
      // an extension of controls alone shares neither.
      entitlements: entitlements(shared ? { ...app, id: widgetId(app), widgetAppId: app.id } : { id: widgetId(app), manifest: {} }, signingProfile?.team, signingProfile?.dev ?? !unsigned, null, { simulator: !device, prefix: provisioned?.extension?.prefix ?? signingProfile?.prefix }),
      sign: (extension, ent) => run('codesign', ['--force', '--sign', signingIdentity, '--timestamp=none', ...(device ? ['--entitlements', ent] : []), extension], { stdio: 'ignore' }) });
    if (kind === 'app' && tv && app.manifest.share_target) console.log('Share extension: not built for tvOS, which has no share sheet (LLP 1133.024 D4).');
    if (kind === 'app' && !tv && app.manifest.share_target) {
      const group = widgetGroup(app), share = provisioned?.share;
      for (const [key, value] of Object.entries(shareInfo(app, group))) runApple('plutil', ['-replace', key, '-string', value, resolve(assembled, 'Info.plist')]);
      // The extension writes the inbox. Only the app and its widgets use the app's Keychain group.
      const owner = { id: shareId(app), manifest: {} };
      packageShareExtension({ app, bundle: assembled, directory: linkRoot, sdk, triple, device, group, runApple, production: production || distribution, symbols: keptSymbols ?? linkRoot, profile: share,
        entitlements: entitlements(owner, share?.team, share?.dev ?? !unsigned, null, { simulator: !device, prefix: share?.prefix, inboxGroup: group }),
        sign: (extension, ent) => run('codesign', ['--force', '--sign', signingIdentity, '--timestamp=none', ...(device ? ['--entitlements', ent] : []), extension], { stdio: 'ignore' }) });
    }
    if (!shared && !controls.length && alarm && !tv && kind === 'app') packageAlarmExtension({ app, bundle: assembled, directory: linkRoot, sdk, triple, device, runApple, alarm, production, symbols: keptSymbols ?? linkRoot,
      profile: alarmProfile,
      entitlements: entitlements({ ...app, id: widgetId(app), widgetAppId: app.id }, signingProfile?.team, signingProfile?.dev ?? !unsigned, null, { simulator: !device, prefix: signingProfile?.prefix }),
      sign: (extension, ent) => run('codesign', ['--force', '--sign', signingIdentity, '--timestamp=none', ...(device ? ['--entitlements', ent] : []), extension], { stdio: 'ignore' }) });
    if (watch && kind === 'app') embedWatch(app, { parent: assembled, namespace: paths.namespace, device, production, symbols: resolve(keptSymbols ?? linkRoot, 'Watch'),
      signing: appProfile ? { identity: signingIdentity, profiles: companion } : null, runApple, receipt });
    if (notification && kind === 'app') {
      const appEntitlements = JSON.parse(runApple('plutil', ['-convert', 'json', '-o', '-', ent], { read: true }).stdout);
      const serviceEntitlements = notificationServiceEntitlements(notification, appEntitlements);
      const serviceProfile = device && !unsigned ? notificationServiceProfile({ service: notification, appProfile: signingProfile, udid: ph?.udid,
        entitlements: serviceEntitlements, installed: installedProfiles() }) : null;
      packageNotificationService({ service: notification, identity: bakedCompat.inputs.notificationService, app, bundle: assembled, directory: linkRoot, sdk, triple, device, runApple,
        production: production || distribution, symbols: keptSymbols ?? linkRoot, profile: serviceProfile,
        entitlements: serviceEntitlements,
        sign: (extension, serviceEntitlementPath) => run('codesign', ['--force', '--sign', signingIdentity, '--timestamp=none', ...(device ? ['--entitlements', serviceEntitlementPath] : []), extension], { stdio: 'ignore' }) });
    }
    // Swift frameworks are stripped before signing. Rust modules and prebuilt frameworks keep their linker output:
    // Xcode's strip can make Rust dylibs unloadable. GPU frameworks keep their authenticated bytes too.
    // An App Clip's frameworks are the app's bytes: the same dSYMs.
    if (production) for (const f of readdirSync(resolve(assembled, 'Frameworks')).filter(f => f.endsWith('.framework'))) {
      const unstripped = gpuArtifacts.some(m => f === `${m.framework}.framework`)
        || ['ExactSvg.framework', 'ExactCanvasGpu.framework', basename(library?.placed ?? ''), ...moduleLibraries.map(lib => basename(lib.placed))].includes(f);
      frameworkSaved.set(f, stripForDistribution(resolve(assembled, 'Frameworks', f, basename(f, '.framework')), resolve(keptSymbols, `${f}.dSYM`), { strip: !unstripped }).saved);
    }
    const loose = [];
    for (const name of readdirSync(resolve(assembled, 'Frameworks'))) {
      const file = resolve(assembled, 'Frameworks', name);
      if (name.endsWith('.dylib')) loose.push(file);
      else if (name.startsWith('Exact') && name.endsWith('.framework') && name !== basename(library?.placed ?? '') && !gpuArtifacts.some(m => name === `${m.framework}.framework`)) {
        const library = packageLibraries.find(p => `${p.framework}.framework` === name);
        writePrivacyManifest(file, [resolve(file, basename(name, '.framework'))], {
          modules: name === 'ExactModules.framework' || !!library, apiManifests: (buildReceipt.binary.privacyManifests ?? []).slice(0, 1),
          manifests: libraryPrivacyManifests(library, packageManifests),
        });
      }
    }
    writePrivacyManifest(assembled, [resolve(assembled, executable), ...loose], {
      manifests: [...(buildReceipt.binary.privacyManifests ?? []).slice(0, 1), ...(loose.some(file => file.endsWith(modulesLoadName)) ? packageManifests : []),
        ...packageLibraries.filter(p => loose.some(file => basename(file) === p.load)).flatMap(p => libraryPrivacyManifests(p, packageManifests))] });
    for (const f of readdirSync(resolve(assembled, 'Frameworks')).filter(f => !gpuArtifacts.some(m => f === (production ? `${m.framework}.framework` : m.load)))) run('codesign', ['--force', '--sign', signingIdentity, '--timestamp=none', resolve(assembled, 'Frameworks', f)], { stdio: 'ignore' });
    if (production) assertArchiveFrameworks(resolve(assembled, 'Frameworks'));
    if (ipa) assertActivityRefusals(assembled, runApple, app, bakedCompat.inputs?.grantCeiling);
    run('codesign', ['--force', '--sign', signingIdentity, '--timestamp=none', ...(device ? ['--entitlements', ent] : []), assembled], { stdio: 'ignore' });
  }
  return { bundles, frameworkSymbols: { dir: symbols, count: frameworkSaved.size, saved: [...frameworkSaved.values()].reduce((sum, saved) => sum + saved, 0) } };
}
