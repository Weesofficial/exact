#!/bin/sh
':' //; if [ -n "$BUN" ]; then exec "$BUN" "$0" "$@"; elif [ -x "$HOME/.bun-1.4.2/bin/bun" ]; then exec "$HOME/.bun-1.4.2/bin/bun" "$0" "$@"; elif command -v bun >/dev/null 2>&1; then exec bun "$0" "$@"; else exec "$HOME/.bun/bin/bun" "$0" "$@"; fi
// exact — build, run and install Exact apps.
//
//   exact run <app> [file …]     build if stale, launch in the foreground
//   exact install <app>          a real .app in ~/Applications, plus a shim
//   exact release <app>          sign for distribution, notarise, staple, package
//   exact appstore <app>         the Mac App Store's .pkg (--ad-hoc: its configuration, to open here)
//   exact new <path> [--update]  an app outside this repo, ready to run
//   exact new <path> --game      a game outside this repo, ready to run
//   exact new <path> --snapback  an app wired to the Snapback backend above it
//   exact snapback <app>         wire an app to that backend (its exact.mjs's `snapback`)
//
// The two things this exists to get right, because they are the two that make
// a Mac GUI app awkward from a shell:
//
//   1. **Bundle identity.** A bare Mach-O has no Info.plist, so it has no
//      name, no document types, no Dock tile, and Launch Services cannot find
//      it — `open -a` fails and Open With never lists it. `run` and `install`
//      both launch `<Name>.app/Contents/MacOS/<Name>`: the executable inside
//      a bundle, which *is* the app, with stdout still attached to the
//      terminal that started it. @ref LLP 1033 D2
//   2. **Where the file argument goes.** `exact run markdown README.md` and
//      `mdview README.md` and a Finder double-click are three different OS
//      routes; all three end at the app's `open-file` node (LLP 1033 D3).
//      `run` passes paths as arguments; the installed shim goes through
//      `open`, which hands them to an already-running copy instead of
//      starting a second one.
//
// The shim is a shell script, not a symlink: a symlink into a bundle is a
// second executable path for the same binary, and macOS gives it the bundle
// identity of whatever the *symlink* is beside — which is not the app.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statfsSync, symlinkSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { createHash } from 'node:crypto';
// see: removable (LLP 1172.021)
if (import.meta.main && process.argv[2] === 'see') {
  process.exit(spawnSync(process.execPath, [fileURLToPath(new URL('./see/main.mjs', import.meta.url)), ...process.argv.slice(3)], {stdio: 'inherit'}).status ?? 2);
}
if (import.meta.main && process.argv[2] === 'status' && !process.argv.includes('--help')) {
  const {readStatus, formatStatus} = await import('../game/status.mjs');
  const {resolve} = await import('node:path');
  console.log(formatStatus(readStatus(resolve(process.argv[3] ?? '.'))));
  process.exit(0);
}
const { BINARYEN, binaryenVersion, binaryenArchive } = await import('../host/web/stages.mjs');
export { binaryenVersion, binaryenArchive };
const { freeSpace, ROOM_GB } = await import('./filesystem.mjs');
import { basename, delimiter, dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { webCompilesRust } from './app-shells.mjs';
import { grantAdvice } from './grant-advice.mjs';
import { checkoutPath, linkCheckout } from './paths.mjs';
import { installedFileDependencies } from './file-dependencies.mjs';
import { addOutside, installIn, outsideSpecifier } from './package-manager.mjs';
import { builtContract, compilerCargo, contractTool, hostTriple, launch, prebuildCompilerSpawn, prebuiltWebTools, rustMissing, sweepCompilerTarget } from './tools.mjs';
export { grantAdvice, grantLines } from './grant-advice.mjs';
const { cargoEnvironment, appleExecutableName, HERMES_INSTALLER, hermesBundle, hermesTarget, pathFrom, readManifest, resolveApp, WEB_TOOLCHAIN, webToolchainEnv } = await import('./app.mjs');
const { applyPattern, createApp, createGame, patternList, rustApp, UNCACHED_CRATES, wireSnapback } = await import('../game/new.mjs');
const { gameDefaults, prepareContractGame, sdkFetch } = await import('../game/app/shells.mjs');
const { HOST_SDKS, HOST_SWIFT, appleSdkName, developerDir, xcodeRefusal } = await import('../host/apple/devices.mjs');
const { appleArtifacts, assertAppleIdentity } = await import('../host/apple/build.mjs');
const { closeFilesystemReader } = await import('./filesystem.mjs');
const { builtAppMatches, jsTargetBuild } = await import('../host/web/serve.mjs');
const { signRelease } = await import('../host/apple/assets.mjs');
const { appleCrossReport, CROSS_IOS_ROWS, hasCrossSdk, iosSimulatorTarget } = await import('../host/apple/sdk.mjs');
const { chromium } = await import('./agent-launch.mjs');
const { androidLockCommand, usesHermes, crateManifest, androidSdk, androidSdkPackages, androidSdkFix, androidJavaEnv, androidJavaFix, androidJavaRisk, androidToolchainEnv } = await import('./agent-android.mjs');
const { hermesAndroidBundle } = await import('./hermes-android.mjs');
const { guardFlags, helpText } = await import('./help.mjs');
const { contractHelpRequested, lockApp } = await import('./app-cli.mjs');
const { backendOrigin, literalBackendOrigin } = await import('../js/bake/src/typescript.mjs');
// Snapback's client (snapback4/) is optional: a checkout without it builds every app that does not mount it.
const snapbackDevice = existsSync(new URL('../snapback4/web/device-build.mjs', import.meta.url)) ? await import('../snapback4/web/device-build.mjs') : null;
const { generate: gameVocabulary } = await import('../game/vocab.mjs');
const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
/** The app's assembled bundle in this repo — `host/apple/build.mjs --bundle`'s one stable output. */
export const bundleOf = (app) => appleArtifacts(app).bundle;
/** The executable inside a bundle: what a terminal launches to keep stdio. */
export const executableIn = (bundle, app) => resolve(bundle, 'Contents/MacOS', appleExecutableName(app));
const { install, uninstall } = await import('./exact-install.mjs');
export const { binDirectory, commandOf, installedAt } = await import('./exact-install.mjs');

/** The targets this host cross-compiles its Apple destinations for, each needing the pinned toolchain's Rust std and, for
 * TypeScript, a Hermes bundle, and only for its destination: on a Mac with Xcode; on Linux with the cross SDK (an ARM simulator). */
export function appleCrossTargets(os = process.platform, cpu = process.arch) {
  if (!['darwin', 'linux'].includes(os)) return [];
  return [
    { target: os === 'linux' ? iosSimulatorTarget(process.env.EXACT_IOS_SIM_ARCH ?? 'arm64').target : cpu === 'x64' ? 'x86_64-apple-ios' : 'aarch64-apple-ios-sim', destination: 'iOS Simulator' },
    { target: 'aarch64-apple-ios', destination: 'iOS device' },
    ...(os === 'darwin' ? [{ target: 'aarch64-apple-tvos-sim', destination: 'tvOS Simulator' }] : []),
  ];
}
/** The cross targets `setup` installs: the simulators', and the iOS device's wherever a device build can run (Xcode
 * with the iphoneos SDK), so a first device build finds them without a second command. */
export const appleSetupTargets = (os = process.platform, cpu = process.arch, device = iphoneosSdk(os)) =>
  appleCrossTargets(os, cpu).map(entry => entry.target).filter(target => device || target !== 'aarch64-apple-ios');
/** Whether Xcode's iphoneos SDK is here: an iOS device build can run. The
 * Xcode the Apple build selects (host/apple/devices.mjs `useXcode`: Xcode.app
 * when xcode-select names the Command Line Tools) is the one asked. */
function iphoneosSdk(os = process.platform) {
  if (os !== 'darwin') return os === 'linux' && hasCrossSdk('iphoneos');
  const selected = spawnSync('xcode-select', ['-p'], {encoding: 'utf8'}).stdout?.trim() ?? '';
  const xcode = '/Applications/Xcode.app/Contents/Developer';
  const env = !process.env.DEVELOPER_DIR && selected.includes('CommandLineTools') && existsSync(xcode) ? {...process.env, DEVELOPER_DIR: xcode} : process.env;
  return spawnSync('xcrun', ['--sdk', 'iphoneos', '--show-sdk-path'], {encoding: 'utf8', env}).status === 0;
}

// Locked always: the installer's own lock is committed, and a check must
// neither rewrite it nor fetch crates (`--offline`); HERMES_LEAN_SYS_OFFLINE
// only constrains the Hermes resolver, not Cargo.
const hermesInstallerArguments = (check, targets = []) => [
  'run', '--locked', ...(check ? ['--offline'] : []), '--manifest-path', HERMES_INSTALLER, '--',
  ...(check ? ['--check'] : []), ...targets.flatMap(target => ['--target', target]),
];
/** Ask the vendored resolver itself whether the host bundle (and `targets`, each
 * validated against the host compiler) is installed and valid. */
export function checkHermesBundles(env = process.env, execute = spawnSync, os = process.platform, cpu = process.arch, targets = []) {
  const host = hermesTarget(os, cpu);
  if (!host) return { ok: false, message: `no pinned bundle exists for ${os}/${cpu}`, fix: '' };
  const args = hermesInstallerArguments(true, targets);
  const result = execute('cargo', args, { cwd: ROOT, encoding: 'utf8', env: cargoEnvironment(env) });
  const stderr = result.stderr?.trim().split(/\r?\n/).filter(Boolean).at(-1);
  const message = [result.stdout?.trim(), stderr, result.error?.message].filter(Boolean).join('\n');
  const install = ['cargo', ...hermesInstallerArguments(false, targets)].join(' ');
  return { ok: result.status === 0, message: message || `cargo exited ${result.status ?? 'without a status'}`, fix: install };
}
/** Probe replacements: `rustup which cargo` names the toolchain's cargo, which also refuses +toolchain. */
export function cargoProxyFault(pin, env = process.env, execute = spawnSync, os = process.platform) {
  const args = [`+${pin}`, '--version'], options = { env, encoding: 'utf8' };
  const output = r => `${r.stdout ?? ''}\n${r.stderr ?? ''}`, refuses = r => output(r).includes(`no such command: \`+${pin}\``);
  const probe = execute('cargo', args, options);
  if (probe.status === 0 || !refuses(probe)) return null;
  const PATH = env.PATH ?? Object.entries(env).find(([key]) => key.toLowerCase() === 'path')?.[1] ?? '';
  const names = name => os === 'win32' ? [`${name}.exe`, name] : [name];
  const which = name => names(name).map(file => Bun.which(file, { PATH })).find(Boolean);
  const cargo = which('cargo'), rustup = which('rustup');
  if (!cargo || !rustup) return null;
  const dirs = new Set([dirname(rustup), resolve(env.CARGO_HOME || resolve(env.HOME || env.USERPROFILE || homedir(), '.cargo'), 'bin'), dirname(realpathSync(rustup))]);
  const fault = `${cargo} is not rustup's cargo and refuses +${pin}`;
  for (const dir of dirs) {
    if (dir === dirname(cargo)) continue;
    const candidate = names('cargo').map(name => resolve(dir, name)).find(file => existsSync(file));
    const result = candidate && execute(candidate, args, options);
    if (result && !refuses(result) && (result.status === 0 || /toolchain '[^'\r\n]+' is not installed/.test(output(result)))) return `${fault}: put ${dir} before ${dirname(cargo)} on PATH`;
  }
  return `${fault}: no working rustup cargo proxy found (checked ${[...dirs].join(', ')}). Repair or install rustup's proxies, then put their directory first on PATH`;
}
/** The Android Hermes bundle a TypeScript app's library links: one `scripts/hermes-android.mjs` installed, which the
 * Android build prefers, else the pinned release's, as the vendored resolver validates it. */
export function androidHermes(env = process.env, execute = spawnSync, local = hermesAndroidBundle()) {
  if (local) return { ok: true, have: 'installed by scripts/hermes-android.mjs', fix: '' };
  const pinned = checkHermesBundles(env, execute, process.platform, process.arch, ['aarch64-linux-android']);
  return { ok: pinned.ok, have: pinned.ok ? 'verified by hermes-lean-sys' : 'not installed or invalid', fix: pinned.fix };
}
/** Cheap assertion on the executable's baked identity, shared with the driver. */
function refuseForeignBundle(app, bundle) {
  assertAppleIdentity(app, executableIn(bundle, app));
}
/** Build the app's macOS bundle. Cargo and SwiftPM decide what is stale; this always asks them. */
function build(app, { quiet = false, distribution = false, identity = null, appstore = null } = {}) {
  const r = spawnSync(process.execPath, [resolve(ROOT, 'host/apple/build.mjs'), app.crate('apple'), '--bundle', ...(appstore ? ['--appstore', ...(appstore.adHoc ? ['--ad-hoc'] : [])] : distribution ? ['--distribution'] : [])], {
    cwd: ROOT,
    stdio: quiet ? ['inherit', 'ignore', 'inherit'] : 'inherit',
    // What is distributed bakes production trust (host/apple/build.mjs); a local build, development.
    env: { ...(distribution || appstore ? {} : { EXACT_UPDATE_TRUST: 'development' }), ...process.env, ...(identity ? { [appstore ? 'EXACT_APPSTORE_ID' : 'EXACT_DEVELOPER_ID']: identity, EXACT_RUST_SIGN_IDENTITY: identity } : {}) },
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
  const bundle = bundleOf(app);
  if (!existsSync(bundle)) throw new Error(`host/apple/build.mjs left no bundle at ${bundle}`);
  refuseForeignBundle(app, bundle);
  return bundle;
}
/** The loop's plan, checked against the app's identity before native launch. */
export async function devPlan(app) {
  if (process.env.EXACT_DEV_PLAN) return { path: process.env.EXACT_DEV_PLAN, why: 'EXACT_DEV_PLAN' };
  const dist = process.env.EXACT_WEB_DIST ?? (await import('./web-build.mjs')).loopWebDist(app, 'wasm');
  const plan = resolve(dist, 'app.plan');
  if (!existsSync(plan)) return { path: null, why: `no dev server has built into ${dist.replace(ROOT + '/', '')}` };
  if (!await builtAppMatches(dist, app).finally(closeFilesystemReader)) return { path: null, why: `${dist.replace(ROOT + '/', '')} holds another app's build` };
  if (jsTargetBuild(dist)) return { path: null, why: `the dev server runs ${app.name} on the JS target; a native window live-reloads from the wasm loop (bun host/web/dev.mjs --app ${app.name} --wasm)` };
  return { path: plan, why: null };
}
/** `exact run` — the foreground app: its log is this terminal's, and ^C ends it. */
async function run(app, files) {
  const bundle = build(app);
  const documents = files.map((f) => resolve(process.cwd(), f));
  for (const document of documents) if (!existsSync(document)) throw new Error(`no such file: ${document}`);
  const dev = await devPlan(app);
  console.log(dev.path
    ? `live reload: watching ${dev.path.replace(ROOT + '/', '')} — edit ${app.name}/app.contract and this window restarts from it`
    : `live reload: off (${dev.why}). Start it with: bun host/web/dev.mjs --app ${app.name}`);
  const child = spawn(executableIn(bundle, app), documents, {
    stdio: 'inherit',
    // Use the merged shader/asset generation captured by this bake.
    env: { ...process.env, EXACT_ASSETS: appleArtifacts(app).capture, ...(dev.path ? { EXACT_DEV_PLAN: dev.path } : {}) },
  });
  for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => child.kill(signal));
  child.on('exit', (code, signal) => process.exit(signal ? 1 : code ?? 0));
}
/** A tool this verb depends on, run to completion. A failure here is the
 *  end of the verb: half a signed bundle is worse than none. */
function sh(cmd, args) {
  const r = spawnSync(cmd, args, { stdio: 'inherit' });
  if (r.status !== 0) throw new Error(`${cmd} ${args[0]} failed (exit ${r.status ?? 'signal'})`);
  return r;
}
/** The identity a distributed build must be signed with.
 *
 * Not the same certificate a local build uses. "Apple Development" signs
 * something you run on your own machines; Apple will not notarise it, and an
 * un-notarised app is refused on a machine that downloaded it. Only
 * "Developer ID Application" is for distribution outside the App Store. */
function developerID() {
  if (process.env.EXACT_DEVELOPER_ID) return process.env.EXACT_DEVELOPER_ID;
  const found = spawnSync('security', ['find-identity', '-v', '-p', 'codesigning'], { encoding: 'utf8' }).stdout ?? '';
  return /\b([0-9A-F]{40})\s+"Developer ID Application: /.exec(found)?.[1] ?? null;
}
/** `exact release` — the build a teammate can actually open.
 *
 * Three things separate this from `install`, and all three are required by
 * the next one: a Developer ID signature, the hardened runtime with a secure
 * timestamp, and Apple's notarisation stapled to the artifact. Skip any and
 * macOS refuses the app on a machine that downloaded it — which is what the
 * unsigned build's "cannot be opened because the developer cannot be
 * verified" is.
 *
 * Credentials are never arguments here. `notarytool` keeps them in the
 * keychain (`xcrun notarytool store-credentials`), and this passes the
 * profile's name; an app-specific password on a command line ends up in the
 * shell history and the process table. */
export const releaseArtifacts = (app, out) => { const name = appleExecutableName(app); return { name, staged: resolve(out, `${name}.app`), symbols: resolve(out, `${name}.dSYM`), zip: resolve(out, `${name}.zip`), dmg: resolve(out, `${name}.dmg`) }; };
function release(app) {
  const identity = developerID();
  if (!identity) {
    throw new Error(`no "Developer ID Application" certificate is on this Mac, and notarisation needs one.
  An "Apple Development" certificate is not it — Apple will not notarise a build signed with one.
  Get it from https://developer.apple.com/account/resources/certificates (a paid Apple Developer
  account), download it, and open it once so it lands in the login keychain. Then run this again.
  EXACT_DEVELOPER_ID=<sha1> names one explicitly.`);
  }
  const profile = process.env.EXACT_NOTARY_PROFILE ?? 'exact-notary';
  // The whole-module Swift host and the receipt a shipped bundle carries (host/apple/build.mjs).
  const bundle = build(app, { distribution: true, identity });
  const out = resolve(app.target, 'dist', app.name);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const { name: artifact, staged, symbols, zip, dmg } = releaseArtifacts(app, out);
  sh('/usr/bin/ditto', [bundle, staged]);
  // The production build already stripped the executable; keep its matching dSYM with the release.
  sh('/usr/bin/ditto', [`${appleArtifacts(app, { trust: 'production' }).binary}.dSYM`, symbols]);
  console.log(`symbols: ${symbols}`);
  // Sign inside out, with the hardened runtime and a timestamp, which notarisation
  // requires: a build without them is rejected at submission rather than at launch.
  // The entitlements come from the bake receipt inside the bundle (`signRelease`:
  // the app's grants derive its own, LLP 1069.008 D4, D9; an extension keeps its own).
  const built = JSON.parse(readFileSync(resolve(bundle, 'Contents/Resources/receipt.json'), 'utf8'));
  signRelease(staged, { compat: built.build?.compat, manifest: app.manifest, identity, id: app.id, scratch: out });
  sh('codesign', ['--verify', '--deep', '--strict', '--verbose=1', staged]);

  // A zip is what notarytool takes for an app; ditto and not zip, which
  // mangles the bundle's symlinks and its signature.
  sh('/usr/bin/ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', staged, zip]);

  const notarise = (artifact, label) => {
    console.log(`notarising ${label} — Apple's turn, usually a minute or two`);
    // Both streams: notarytool reports progress on stdout and failures on stderr.
    const submit = spawnSync('xcrun', ['notarytool', 'submit', artifact, '--keychain-profile', profile, '--wait'], { encoding: 'utf8' });
    const said = `${submit.stdout ?? ''}${submit.stderr ?? ''}`;
    process.stdout.write(said);
    const id = /id: ([0-9a-f-]{36})/.exec(said)?.[1];
    if (submit.status === 0 && /status: Accepted/.test(said)) return;
    if (/Keychain (profile|password item)/i.test(said)) {
      throw new Error(`no notarytool credentials named "${profile}". Store them once:
  xcrun notarytool store-credentials ${profile} --apple-id <your-apple-id> --team-id <TEAMID> --password <app-specific-password>
  The password is an app-specific one from https://account.apple.com, not your Apple ID password.
  EXACT_NOTARY_PROFILE names a different profile.`);
    }
    if (id) { console.error(`\nwhat Apple objected to (submission ${id}):`); spawnSync('xcrun', ['notarytool', 'log', id, '--keychain-profile', profile], { stdio: 'inherit' }); }
    throw new Error('notarisation did not come back Accepted; nothing was stapled');
  };
  notarise(zip, app.displayName);
  // Staple the ticket into the app, then sign, notarise and staple the DMG (LLP 1156.007 §5.1).
  sh('xcrun', ['stapler', 'staple', staged]);
  const image = mkdtempSync(resolve(out, '.dmg-'));
  sh('/usr/bin/ditto', [staged, resolve(image, `${artifact}.app`)]);
  symlinkSync('/Applications', resolve(image, 'Applications'));
  sh('hdiutil', ['create', '-volname', app.displayName, '-srcfolder', image, '-ov', '-format', 'UDZO', '-quiet', dmg]);
  rmSync(image, { recursive: true, force: true });
  sh('codesign', ['--force', '--sign', identity, '--timestamp', dmg]);
  notarise(dmg, `${artifact}.dmg`);
  sh('xcrun', ['stapler', 'staple', dmg]);
  // The zip carries no ticket of its own; rebuild it from the stapled app.
  rmSync(zip, { force: true });
  sh('/usr/bin/ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', staged, zip]);

  // What a teammate's Mac will decide, asked here rather than discovered
  // there. `spctl` is the same assessment Gatekeeper makes.
  const assess = spawnSync('spctl', ['--assess', '--type', 'execute', '--verbose=2', staged], { encoding: 'utf8' });
  const verdict = `${assess.stdout ?? ''}${assess.stderr ?? ''}`.trim();
  console.log(`\n${app.displayName} ${assess.status === 0 ? 'is accepted by Gatekeeper' : 'is NOT accepted by Gatekeeper'}: ${verdict}`);
  console.log(`  ${dmg}`);
  console.log(`  ${zip}`);
  if (assess.status !== 0) throw new Error('the artifacts were built but Gatekeeper refuses them; do not send these');
}
/** `exact list` — every app in this repo, its command, and whether it is installed. */
function list() {
  const apps = readdirSync(resolve(ROOT, 'apps')).filter((name) => existsSync(resolve(ROOT, 'apps', name, 'app.contract')));
  const rows = apps.map((name) => { const app = resolveApp(name); return [name, commandOf(app), existsSync(installedAt(app)) ? installedAt(app).replace(homedir(), '~') : '—']; });
  const width = (i) => Math.max(...rows.map((r) => r[i].length), ['app', 'command', 'installed'][i].length);
  const line = (r) => `  ${r[0].padEnd(width(0))}  ${r[1].padEnd(width(1))}  ${r[2]}`;
  console.log(line(['app', 'command', 'installed']));
  for (const row of rows) console.log(line(row));
}
/** Install the versions declared by the SDK, once per machine. `appDir`: the app whose platform build is checked. */
export async function setup({check = false, platform = null, device = false, appDir = process.env.EXACT_APP_DIR ?? (existsSync('app.contract') ? process.cwd() : null)} = {}) {
  // Steps only a game needs (its SDK lock, the engine's rustdoc for `game vocab`): a failure is named, not fatal.
  const gameFailures = [], web = platform === 'web';
  if (!check && !web) { const room = freeSpace(homedir()); if (room && room.gb < ROOM_GB) console.warn(`exact setup: ${room.text}`); }
  const pin = Bun.TOML.parse(readFileSync(resolve(ROOT, 'rust-toolchain.toml'), 'utf8')).toolchain;
  const run = (cmd, args, options = {}) => {
    console.log([cmd, ...args].join(' '));
    const result = spawnSync(cmd, args, {cwd: ROOT, stdio: 'inherit', env: cargoEnvironment(), ...options});
    if (result.status !== 0) throw new Error(`${cmd} failed: ${result.error?.message ?? result.status}`);
  };
  const output = (cmd, args) => {
    const result = spawnSync(cmd, args, {cwd: ROOT, encoding: 'utf8'});
    return result.status === 0 ? result.stdout.trim() : '';
  };
  const prebuilt = web && appDir && rustMissing() && !webCompilesRust(resolveApp(resolve(appDir), { useOutput: false })) && prebuiltWebTools({ download: !check });
  if (!check && !prebuilt && !output('rustup', ['--version'])) throw new Error('rustup is not on PATH, so setup installed nothing: install it from https://rustup.rs, then rerun exact setup');
  // Whether the app links Hermes as its build decides: iOS by app.ts (host/apple/build.mjs), the rest by their crate's cargo graph; null outside an app.
  const app = appDir && ['android', 'ios', 'macos', 'linux'].includes(platform) ? resolveApp(resolve(appDir)) : null, kind = platform === 'macos' ? 'apple' : platform;
  const hermes = !app ? null : platform === 'ios' ? existsSync(resolve(app.dir, 'app.ts')) : app.manifest.game || crateManifest(app, kind) ? usesHermes(app, kind, platform === 'android' ? undefined : hermesTarget()) : null;
  if (!check && !prebuilt) {
    run('rustup', ['toolchain', 'install', pin.channel, '--profile', pin.profile,
      ...pin.components.flatMap(c => ['--component', c]), ...pin.targets.flatMap(t => ['--target', t])]);
    const proxy = cargoProxyFault(pin.channel);
    if (proxy) throw new Error(`${proxy}, then rerun exact setup`);
    const bindgen = Bun.TOML.parse(readFileSync(resolve(ROOT, 'game/Cargo.toml'), 'utf8')).workspace.dependencies['wasm-bindgen'].replace(/^=/, '');
    const version = BINARYEN.replace(' ', '_');
    const binaryen = resolve(homedir(), '.cache/exact/binaryen', version);
    // The nightly builds the web's wasm: with -Zbuild-std from rust-src for size, and without it (a --wasm dev build) from its own wasm32 std.
    // A game's web bake lints its logic on the same nightly, so it takes clippy too.
    run('rustup', ['toolchain', 'install', WEB_TOOLCHAIN, '--profile', 'minimal', '--component', 'rust-src', '--component', 'llvm-tools', '--component', 'clippy', '--target', 'wasm32-unknown-unknown']);
    webToolchainEnv(process.env, { recheck: true }); // Fetch the nightly standard library's locked sources too.
    if (output('wasm-bindgen', ['--version']) !== `wasm-bindgen ${bindgen}`)
      run('cargo', [`+${pin.channel}`, 'install', 'wasm-bindgen-cli', '--version', bindgen, '--locked', '--force']);
    if (binaryenVersion(output('wasm-opt', ['--version'])) !== BINARYEN) {
      const name = binaryenArchive(version);
      const url = `https://github.com/WebAssembly/binaryen/releases/download/${version}/${name}`;
      const stage = mkdtempSync(resolve(tmpdir(), 'exact-binaryen-'));
      try {
        const archive = resolve(stage, name), sum = `${archive}.sha256`;
        run('curl', ['-fL', '--retry', '3', '-o', archive, url]);
        run('curl', ['-fL', '--retry', '3', '-o', sum, `${url}.sha256`]);
        const expected = readFileSync(sum, 'utf8').trim().split(/\s+/)[0], bytes = readFileSync(archive);
        if (createHash('sha256').update(bytes).digest('hex') !== expected) throw new Error('Binaryen checksum mismatch');
        mkdirSync(binaryen, {recursive: true});
        run('tar', ['-xzf', '-', '--strip-components=1'], {cwd: binaryen, input: bytes, stdio: ['pipe', 'inherit', 'inherit']});
        process.env.PATH = `${resolve(binaryen, 'bin')}${delimiter}${process.env.PATH ?? ''}`;
      } finally { rmSync(stage, {recursive: true, force: true}); }
    }
  }
  if (!check) {
    run(process.execPath, ['install', '--frozen-lockfile']);
    if (!web) {
      if (!hermesTarget()) throw new Error(`the pinned Hermes release has no host bundle for ${process.platform}/${process.arch}`);
      run('cargo', hermesInstallerArguments(false));
      // Simulator bundles separately: a failed cross download must not undo the
      // host install every build needs; `setup --check` reports it on its own row.
      // Each its own run: the installer stops at its first failed target, so a
      // device download that fails must not take the simulators' with it.
      const apple = appleSetupTargets();
      for (const target of apple) {
        if (spawnSync('cargo', hermesInstallerArguments(false, [target]), {cwd: ROOT, stdio: 'inherit', env: cargoEnvironment(process.env)}).status !== 0) {
          console.error(`exact setup: the ${target} Hermes bundle did not install; Apple TypeScript builds for it will name the command`);
        }
      }
      // The same Apple targets' Rust std: rust-toolchain.toml adds only the web's.
      if (apple.length) run('rustup', ['target', 'add', ...apple, '--toolchain', pin.channel]);
      // Android, where its SDK is (LLP 1107): the Rust target the APK's library builds for, and the Hermes bundle a
      // TypeScript app's library links, which, like the simulators', may fail without failing setup.
      if (existsSync(androidSdk())) {
        run('rustup', ['target', 'add', 'aarch64-linux-android', '--toolchain', pin.channel]);
        if (spawnSync('cargo', hermesInstallerArguments(false, ['aarch64-linux-android']), {cwd: ROOT, stdio: 'inherit', env: cargoEnvironment(process.env)}).status !== 0)
          console.error('exact setup: the aarch64-linux-android Hermes bundle did not install; an Android TypeScript build will name the command');
      }
    }
    // The Chromium builds `chromium()` launches unless CHROME names another: the revision the pinned Playwright drives.
    // A no-op when both are here; a failed download leaves the Chrome row to fail the run.
    if (!process.env.CHROME) {
      const browsers = [process.execPath, resolve(ROOT, 'node_modules/playwright-core/cli.js'), 'install', 'chromium', 'chromium-headless-shell'];
      console.log(browsers.join(' '));
      if (spawnSync(browsers[0], browsers.slice(1), {cwd: ROOT, stdio: 'inherit'}).status !== 0) console.error("exact setup: Playwright's Chromium did not install");
    }
    // Every bake resolves offline and locked: the checkout's crates, and the game SDK's for a game's shell.
    if (!prebuilt) run('cargo', [`+${pin.channel}`, 'fetch', '--locked', '--manifest-path', resolve(ROOT, 'Cargo.toml')]);
    if (!web) {
      console.log('cargo fetch (the game SDK lock, game/app/shells.lock)');
      const fetched = sdkFetch();
      if (!fetched.ok) gameFailures.push(`cargo fetch of the game SDK lock (game/app/shells.lock) failed${fetched.message ? `: ${fetched.message}` : ''}`);
      // `game vocab` reads the engine's rustdoc; built here, a first lookup skips the cold build.
      else {
        console.log('cargo rustdoc -p exact-game (for exact game vocab)');
        try { gameVocabulary(); }
        catch (error) { gameFailures.push(`the engine rustdoc for game vocab did not build:\n${error.message.trim().split('\n').slice(-3).join('\n')}`); }
      }
    }
  }
  const rows = sdkReport(process.env, { only: platform, device, prebuilt });
  const report = prebuilt ? rows : [...(platform ? await platformReport(platform, rows, { device, hermes }) : rows), cratesRow()];
  if (platform === 'android') report.push(...rows.filter(row => row.name === 'Android JDK JIT'));
  printReport(report);
  if (check && process.platform === 'darwin' && !device && (!platform || platform === 'ios')) await (await import('../host/apple/touches.mjs')).checkSimulatorAccessibility(appDir, app?.id);
  const missing = report.filter(row => row.required && !row.ok);
  if (missing.length) throw new Error(`${missing.map(row => row.name).join(', ')} ${missing.length === 1 ? 'is' : 'are'} missing or differ; run exact setup (it installs what it can and names the rest)`);
  if (prebuilt) { console.log('Web tools ready for this app.'); return; }
  for (const failure of gameFailures) console.error(`exact setup: ${failure}`);
  // "Ready" is said only of what is: a row some apps need is named with the apps it holds back.
  const needed = [...report.filter(row => !row.ok).map(row => `${row.need} (${row.name})`), ...(gameFailures.length ? ['games (the steps named above)'] : [])];
  console.log(needed.length
    ? `SDK tools ready, except for ${needed.join('; ')}. Build scripts select the pinned stable/nightly without changing rustup default.`
    : 'SDK tools ready. Build scripts select the pinned stable/nightly without changing rustup default.');
}
/** Whether Cargo's cache holds every source exact2's lock names. Its tools build `--locked --offline`, and offline
 * Cargo resolves the whole lock, so a single missing crate stops the first of them (a clean CI worker's, with
 * "no matching package named `wat` found"). Setup's own row, not `sdkReport`'s: a build fetches what is missing
 * once, and a platform's first build must not be refused for it. `manifest` is the workspace's (a test's own). */
export function cratesRow(env = process.env, manifest = resolve(ROOT, 'Cargo.toml')) {
  const fetched = spawnSync('cargo', ['fetch', '--locked', '--offline', '--manifest-path', manifest], { cwd: ROOT, encoding: 'utf8', env: cargoEnvironment(env) });
  const said = (fetched.stderr ?? '').split('\n').find(line => line.startsWith('error: '))?.slice(7);
  return { name: 'Cargo crates', have: fetched.status === 0 ? 'in Cargo cache' : said ?? fetched.error?.message ?? 'not all fetched',
    want: "exact2's Cargo.lock", ok: fetched.status === 0, fix: `cargo fetch --locked --manifest-path ${manifest} (exact setup does)`, required: true, need: null };
}
/** Every prerequisite at once (LLP 1086 D6): what is installed, what the SDK
 * pins, and, for what only some apps need, which ones. A row is `required`
 * when no app here builds without it. */
/** The report's rows a platform's build reads (LLP 1153 D1.2, D1.6): the web's include the stable toolchain,
 * its wasm tools, Bun, node_modules and Chrome; native platforms add their SDKs, Hermes and Rust targets. */
export function platformRowNames(platform, { os = process.platform, cpu = process.arch, device = false } = {}) {
  const host = `Hermes bundle (${hermesTarget(os, cpu)})`, ios = device ? 'aarch64-apple-ios' : appleCrossTargets(os, cpu)[0]?.target;
  const rows = platform === 'android' ? [...androidSdkPackages().map(p => p.name), 'Android NDK', 'Android JDK', 'Hermes bundle (aarch64-linux-android)'] : ({
    web: ['web nightly', 'web nightly wasm32', 'wasm-bindgen', 'wasm-opt', 'Chrome'],
    ios: [...(os === 'linux' ? CROSS_IOS_ROWS : ['Xcode', 'iOS SDK']), `Hermes bundle (${ios})`, `Rust ${ios}`],
    macos: ['Xcode', host],
    linux: [host],
  }[platform] ?? []);
  return [...new Set(['rustup', 'Rust', 'Bun', 'node_modules', ...rows])];
}
/** The rows of `rows` a platform's build reads (`device`: an iOS build for a phone, whose Hermes bundle is the device's),
 * and for Android its Rust target (scripts/agent-android.mjs finds them, or says what to install). A Hermes row holds
 * back only an app that links Hermes (`hermes`); outside an app (null) it is needed only for TypeScript apps. */
export async function platformReport(platform, rows, { device = false, hermes = null } = {}) {
  const linked = row => !row.name.startsWith('Hermes bundle') || hermes ? row : hermes === false ? { ...row, ok: true, have: 'not linked by this app', fix: '' } : { ...row, required: false, need: 'TypeScript apps' };
  const own = rows.filter(row => platformRowNames(platform, { device }).includes(row.name)).map(row => linked({ ...row, required: true }));
  const row = (name, ok, have, want, fix) => ({ name, have, want, ok, fix, required: true, need: null });
  // The pinned toolchain's targets: the workspace builds with it, and the app directory pins none of its own.
  const pin = Bun.TOML.parse(readFileSync(resolve(ROOT, 'rust-toolchain.toml'), 'utf8')).toolchain.channel;
  const targets = () => spawnSync('rustup', [`+${pin}`, 'target', 'list', '--installed'], { encoding: 'utf8' }).stdout ?? '';
  if (platform === 'windows') {
    const msvc = /-pc-windows-msvc$/m.test(targets());
    own.push(row('Rust target (MSVC)', msvc, msvc ? 'installed' : 'missing', 'a *-pc-windows-msvc target', `rustup target add x86_64-pc-windows-msvc --toolchain ${pin} (or aarch64-pc-windows-msvc)`));
  }
  if (platform !== 'android') return own;
  const android = /^aarch64-linux-android$/m.test(targets());
  own.push(row('Rust target aarch64-linux-android', android, android ? 'installed' : 'missing', 'aarch64-linux-android', `rustup target add aarch64-linux-android --toolchain ${pin}`));
  return own;
}
/** Every row, or with `only` a platform's rows alone (`platformRowNames`), the others' checks skipped. `device` and
 * `tv` name the build's destination (a phone's or a simulator's SDK, an Apple TV's); `swift` false, a build that
 * compiles no Swift host. */
export function sdkReport(env = process.env, { only = null, device = false, tv = false, swift = true, prebuilt = false } = {}) {
  const wanted = prebuilt ? new Set(['Bun', 'node_modules', 'Chrome']) : only ? new Set(platformRowNames(only, { device })) : null;
  const want = (...names) => !wanted || names.some(name => wanted.has(name));
  const pin = Bun.TOML.parse(readFileSync(resolve(ROOT, 'rust-toolchain.toml'), 'utf8')).toolchain;
  const bindgen = Bun.TOML.parse(readFileSync(resolve(ROOT, 'game/Cargo.toml'), 'utf8')).workspace.dependencies['wasm-bindgen'].replace(/^=/, '');
  const output = (cmd, args) => {
    const result = spawnSync(cmd, args, {cwd: ROOT, encoding: 'utf8', env: cmd === 'cargo' ? cargoEnvironment(env) : env});
    return result.status === 0 ? result.stdout.trim() : '';
  };
  const row = (name, have, want, ok, fix, need = null) => ({name, have: have || 'missing', want, ok, fix, required: !need, need});
  const rows = [];
  if (prebuilt) rows.push(row('Prebuilt web tools', hostTriple(), 'matching this checkout', true, ''));
  else {
    const rustup = output('rustup', ['--version']);
    rows.push(row('rustup', rustup.split(' ')[1], 'any', !!rustup, 'install rustup from https://rustup.rs'));
    const rust = output('rustc', [`+${pin.channel}`, '--version']).split(' ')[1];
    // Cargo apart from rustc: a PATH can put another cargo first and leave rustup's rustc.
    const proxy = cargoProxyFault(pin.channel, env);
    rows.push(row('Rust', proxy ? "another cargo first on PATH" : rust, pin.channel, rust === pin.channel && !proxy, proxy || 'exact setup'));
  }
  const nightlyRoot = want('web nightly', 'web nightly wasm32', 'web nightly clippy') ? output('rustc', [`+${WEB_TOOLCHAIN}`, '--print', 'sysroot']) : '';
  const nightly = !!nightlyRoot && existsSync(resolve(nightlyRoot, 'lib/rustlib/src/rust/library/Cargo.toml'));
  if (want('web nightly')) rows.push(row('web nightly', nightlyRoot ? (nightly ? WEB_TOOLCHAIN : 'no rust-src') : '', `${WEB_TOOLCHAIN} + rust-src`, nightly, 'exact setup'));
  // An app's web build makes its own std (-Zbuild-std); a GPU module's and a --wasm dev build use the prebuilt one.
  const nightlyWasm = !!nightlyRoot && existsSync(resolve(nightlyRoot, 'lib/rustlib/wasm32-unknown-unknown'));
  if (want('web nightly wasm32')) rows.push(row('web nightly wasm32', nightlyWasm ? 'installed' : '', `${WEB_TOOLCHAIN} wasm32-unknown-unknown`, nightlyWasm, 'exact setup', 'GPU modules and --wasm builds'));
  // A game's web bake runs the determinism lints under the nightly (game/app/shells.mjs lintGame).
  if (want('web nightly clippy')) {
    const nightlyClippy = !!nightlyRoot && output('cargo', [`+${WEB_TOOLCHAIN}`, 'clippy', '--version']) !== '';
    rows.push(row('web nightly clippy', nightlyClippy ? 'installed' : '', `${WEB_TOOLCHAIN} clippy`, nightlyClippy, 'exact setup', "games' web builds"));
  }
  // A game's shell resolves offline against the SDK lock; a crate missing from Cargo's cache stops its first bake.
  if (want('game SDK crates')) {
    const crates = sdkFetch({offline: true, env});
    rows.push(row('game SDK crates', crates.ok ? 'in Cargo cache' : (/no matching package named `[^`]+`/.exec(crates.message)?.[0] ?? 'not all fetched'), 'game/app/shells.lock', crates.ok, 'exact setup', 'games'));
  }
  const bun = JSON.parse(readFileSync(resolve(ROOT, 'package.json'), 'utf8')).engines.bun;
  if (want('Bun')) rows.push(row('Bun', process.versions.bun, bun, Bun.semver.satisfies(process.versions.bun, bun), `use Bun ${bun} (README, Quick start)`));
  if (want('wasm-bindgen')) {
    const bindgenHave = output('wasm-bindgen', ['--version']);
    rows.push(row('wasm-bindgen', bindgenHave, `wasm-bindgen ${bindgen}`, bindgenHave === `wasm-bindgen ${bindgen}`, 'exact setup'));
  }
  if (want('wasm-opt')) {
    const opt = binaryenVersion(output('wasm-opt', ['--version']));
    rows.push(row('wasm-opt', opt, BINARYEN, opt === BINARYEN, 'exact setup'));
  }
  const modules = !modulesMissing();
  if (want('node_modules')) rows.push(row('node_modules', modules ? 'installed' : '', 'bun.lock', modules, `bun install --frozen-lockfile in ${ROOT}`));
  if (want('Chrome')) {
    // Both pinned builds: the headless shell, and the full build a GPU app's drive or a `perf` need launches. Without
    // node_modules there is no Playwright to name them: the row is missing, as node_modules' is.
    const browsers = (() => { try { return (env.CHROME ? [[]] : [[], ['gpu']]).map(needs => chromium({ environment: env, needs })); }
      catch { return [{ unavailable: 'no playwright-core in node_modules' }]; } })();
    const missing = browsers.filter(browser => browser.unavailable).map(browser => browser.unavailable.split(';')[0]);
    rows.push(row('Chrome', missing.length ? '' : browsers[0].executable, "Playwright's pinned Chromium and its headless shell, or CHROME", !missing.length,
      `exact setup, or set CHROME to a browser (docs/testing.md, Browsers): ${missing.join('; ')}`));
  }
  if (process.platform === 'darwin' && want('Xcode')) {
    // A whole report's Xcode row is the Mac's; iOS has its own row (LLP 1086 D6).
    const platform = !only || only === 'macos' ? 'macos' : tv ? 'tvos' : 'ios';
    const developer = developerDir(env), sdkName = appleSdkName(platform, device);
    const inXcode = (cmd, args) => spawnSync(cmd, args, { cwd: ROOT, encoding: 'utf8', env: { ...env, DEVELOPER_DIR: developer } });
    const built = inXcode('xcodebuild', ['-version']), version = built.status === 0 ? built.stdout.trim().split('\n')[0] : '';
    const need = HOST_SDKS[platform], refused = !version
      ? (built.stderr?.trim() || built.stdout?.trim() || built.error?.message || null)
      : swift ? xcodeRefusal(sdkName, inXcode, developer) : null;
    rows.push(row('Xcode', version ? `${version} (${developer})` : developer, swift ? `${platform} SDK ${need}+, Swift ${HOST_SWIFT}+` : 'Xcode.app', !!version && !refused,
      refused ?? `install Xcode${swift ? ` ${need} or later` : ''}, then sudo xcode-select -s /path/to/Xcode.app (or set DEVELOPER_DIR to its Contents/Developer)`, 'macOS and iOS'));
  }
  if (process.platform === 'darwin' && want('iOS SDK')) {
    const developer = developerDir(env), sdkName = appleSdkName(tv ? 'tvos' : 'ios', device);
    const run = (cmd, args) => spawnSync(cmd, args, { encoding: 'utf8', env: { ...env, DEVELOPER_DIR: developer } });
    const sdk = run('xcrun', ['--sdk', sdkName, '--show-sdk-version']).stdout?.trim();
    const refused = swift ? xcodeRefusal(sdkName, run, developer) : null;
    rows.push(row('iOS SDK', sdk, swift ? `${HOST_SDKS[tv ? 'tvos' : 'ios']} or later (${sdkName})` : sdkName,
      !!sdk && !refused, refused ?? 'install Xcode and select it with DEVELOPER_DIR', tv ? 'tvOS' : 'iOS'));
  }
  // Native builds resolve Apple's clang via xcrun --find; another clang earlier on PATH is only informational.
  if (process.platform === 'darwin' && want('clang on PATH')) {
    const xcode = output('xcrun', ['--find', 'clang']), onPath = Bun.which('clang', { PATH: env.PATH ?? '' });
    const other = onPath && xcode && !['/usr/bin', dirname(xcode)].includes(dirname(realpathSync(onPath)));
    rows.push(row('clang on PATH', xcode ? (other ? `${xcode} (PATH has ${onPath})` : "Xcode's") : (onPath ?? 'missing'), "Xcode's (xcrun --find clang)", !!xcode,
      'install Xcode Command Line Tools (`xcode-select --install`)', 'iOS and macOS builds'));
  } else if (process.platform === 'linux' && want(...CROSS_IOS_ROWS)) rows.push(...appleCrossReport(env, spawnSync, device ? ['iphoneos'] : undefined));
  // Native builds and captures take tens of gigabytes; a full disk fails them midway (LLP 1156.000 D3).
  if (!only) { const room = freeSpace(homedir()); if (room) rows.push(row('Free disk', `${room.gb} GB`, `${ROOM_GB} GB for a cold native build`, room.gb >= ROOM_GB, room.text, 'native builds')); }
  const hostName = `Hermes bundle (${hermesTarget() ?? 'no host bundle'})`;
  if (want(hostName)) {
    const host = checkHermesBundles(env);
    rows.push(row(
      hostName,
      host.ok ? 'verified by hermes-lean-sys' : host.message,
      'the pinned Ibex release', host.ok, host.fix,
      // Only a native host's TypeScript data sources run Hermes; the web runs them in the browser
      // (builders read a bare MISSING here as a blocker for a web-only app: bench diaries, 2026-10-07).
      'TypeScript data sources on native hosts (macOS, iOS, Linux); not the web',
    ));
  }
  let installed;
  for (const {target, destination} of appleCrossTargets()) {
    if (want(`Rust ${target}`)) {
      installed ??= output('rustup', ['target', 'list', '--installed', '--toolchain', pin.channel]).split('\n');
      const std = installed.includes(target);
      rows.push(row(`Rust ${target}`, std ? 'installed' : '', pin.channel, std, `rustup target add ${target} --toolchain ${pin.channel}`, destination));
    }
    if (!want(`Hermes bundle (${target})`)) continue;
    const cross = checkHermesBundles(env, spawnSync, process.platform, process.arch, [target]);
    rows.push(row(`Hermes bundle (${target})`, cross.ok ? 'verified by hermes-lean-sys' : 'not installed or invalid',
      'the pinned Ibex release', cross.ok, cross.fix, `${destination} TypeScript`));
  }
  if (only === 'android' || (!only && existsSync(androidSdk(env)))) for (const pkg of androidSdkPackages()) {
    if (want(pkg.name)) {
      const installed = existsSync(resolve(androidSdk(env), pkg.path));
      rows.push(row(pkg.name, installed ? pkg.version : '', pkg.version, installed, androidSdkFix(env, [pkg]), 'Android'));
    }
  }
  // Android, where its SDK is (LLP 1107), in the whole report: what `bun exact.mjs android` needs besides it
  // (`platformReport` checks the same for a first Android build).
  if (only === 'android' || !only && existsSync(androidSdk(env))) {
    const java = androidJavaEnv(env);
    rows.push(row('Android JDK', java ? java.JAVA_HOME ?? 'java and javac on PATH' : '', 'JDK 17 or newer', !!java, java ? '' : androidJavaFix(env), 'Android'));
    const risk = java && androidJavaRisk(java);
    if (risk) rows.push(row('Android JDK JIT', java.JAVA_HOME ?? 'java on PATH', 'JDK without JDK-8335662', false, risk, 'Android'));
    let ndk = '', fault = '';
    try { ndk = androidToolchainEnv(env).ANDROID_NDK_HOME; } catch (error) { fault = error.message; }
    rows.push(row('Android NDK', ndk, 'NDK with the aarch64 toolchain', !!ndk, fault, 'Android'));
  }
  if (only === 'android' || !only && existsSync(androidSdk(env))) {
    const target = output('rustup', ['target', 'list', '--installed', '--toolchain', pin.channel]).split('\n').includes('aarch64-linux-android');
    rows.push(row('Rust aarch64-linux-android', target ? 'installed' : '', pin.channel, target, 'exact setup', 'Android'));
    const bundle = androidHermes(env);
    rows.push(row('Hermes bundle (aarch64-linux-android)', bundle.have, 'the pinned Ibex release', bundle.ok, bundle.fix, 'Android TypeScript'));
  }
  return rows;
}
/** The install-once, digest-addressed Ibex bundle selected by hermes-lean-sys. */
export function hermesSources(env = process.env) {
  const bundle = hermesBundle(hermesTarget(), env);
  return {
    hermesc: existsSync(bundle.hermesc) ? bundle.hermesc : '', hermescOk: existsSync(bundle.hermesc),
    engine: bundle.installed ? bundle.root : '', engineOk: bundle.installed,
    fix: bundle.fix,
  };
}
/** The table, then one line per thing to do. */
export function printReport(rows, {onlyMissing = false} = {}) {
  const shown = onlyMissing ? rows.filter(row => !row.ok) : rows;
  for (const row of shown) {
    const mark = row.ok ? 'ok     ' : row.required ? 'MISSING' : 'needed ';
    console.log(`${mark} ${row.name}: ${row.have} (SDK ${row.want})${row.need ? ` — for ${row.need}` : ''}${row.ok ? '' : `\n          ${row.fix}`}`);
  }
}
const COMPILER = resolve(ROOT, 'target/debug', process.platform === 'win32' ? 'contract.exe' : 'contract');
/** `exact new` starts the compiler's build apart from this shell, so the builder's first `contract vocab` or
 * `contract build` does not wait the minute a cold one takes (a port's first lookup, 67 s). A fresh one is a no-op. */
function prebuildCompiler() {
  const { pre, env } = compilerCargo('build');
  const child = prebuildCompilerSpawn(pre, env);
  if (!child) return;
  if (!existsSync(COMPILER)) console.log(`\nBuilding the Contract compiler in the background${process.platform === 'win32' ? '' : ` (pid ${child.pid})`}, so \`contract\` answers at once when you need it.`);
}

/** `exact contract …` runs this checkout's compiler from anywhere (LLP 1086 D4), with the tool selection in
 * LLP 1174 D5. Cargo builds with the pinned toolchain in this checkout's target directory. */
export async function contract(args, env = process.env, { debug } = {}) {
  // `build --json` is one JSON array on stdout and nothing on stderr: the compiler's diagnostics, then app.ts's.
  const jsonOutput = args.includes('--json'), json = args[0] === 'build' && jsonOutput;
  // A build of an app's `app.contract` refreshes the types its `app.ts` imports (LLP 1116.001 D4.5); of unsaved text
  // (`--stdin`), whose types no file holds, neither refreshes them nor type-checks app.ts.
  const input = args[0] === 'build' && !args.includes('--stdin') ? args.slice(1).find((arg, i, rest) => !arg.startsWith('-') && rest[i - 1] !== '-o') : null;
  // The Forma server catches compiler panics, which requires the debug profile's unwinding (LLP 1174 D5).
  const preferDebug = args[0] === 'forma' && args[1] === 'serve';
  const tool = contractTool({ env, json, file: input ?? '', preferDebug, debug });
  if (!tool || !prepareContractGame(args)) return 1;
  const result = spawnSync(tool.cmd, [...tool.pre, ...args], {stdio: ['inherit', json ? 'pipe' : 'inherit', 'inherit'], env: tool.env, encoding: 'utf8', maxBuffer: 1 << 26});
  if (result.error) throw new Error(`${tool.cmd}: ${result.error.message}${tool.cmd === 'cargo' ? ' (install rustup from https://rustup.rs)' : ''}`);
  // Cargo's own failures exit 101; one that is not rustup's refuses `+<pin>` before the compiler runs.
  if (result.status === 101 && tool.cmd === 'cargo') { const fault = cargoProxyFault(tool.pin, tool.env); if (fault) console.error(`exact contract: ${fault}`); }
  if (tool.cmd === 'cargo' && result.status === 0 && !jsonOutput) sweepCompilerTarget(tool);
  if (result.status === 0 && input && basename(input) === 'app.contract') {
    const dir = dirname(resolve(input));
    refreshTypes(dir, tool.cmd === 'cargo' ? launch(COMPILER) : tool, {quiet: json});
    // `--errors-only` leaves out the check's warnings in either form: captured, then said without them.
    const errorsOnly = args.includes('--errors-only'), checked = checkTypes(dir, {capture: json || errorsOnly});
    if (!json && errorsOnly) process.stderr.write(checked.report.split(/(?<=\n)/).filter((line) => !line.startsWith('warning: ') && !/^.+:\d+:\d+ warning \[[\w-]+\] /.test(line)).join(''));
    if (!json) return checked.status;
    const diagnostics = JSON.parse(result.stdout);
    if (checked.status) diagnostics.push(...typeDiagnostics(checked.report, dir));
    // The check's warnings, after every refusal as the compiler's are (LLP 1116 D6), unless `--errors-only`.
    if (!errorsOnly) diagnostics.push(...checkWarnings(checked.report, dir));
    diagnostics.sort((a, b) => (a.severity === 'warning') - (b.severity === 'warning'));
    process.stdout.write(`${JSON.stringify(diagnostics)}\n`);
    return checked.status;
  }
  if (json) process.stdout.write(result.stdout ?? '');
  return result.status ?? 1;
}
/** A path as a shell reads it back: bare when it is plain, else single-quoted (a space in a folder's name). */
export const shellPath = (path) => (/^[\w./@:+-]+$/.test(path) ? path : `'${path.replaceAll("'", "'\\''")}'`);
/** An Apple build's refusal when `bundle` (`hermesBundle`) is not installed (LLP 1168.000 D4.5). One that setup installs
 *  (`appleSetupTargets`, matched by bundle: both simulator triples are one) names this checkout's setup first, which a
 *  copied checkout or a fresh HOME needs too, then the installer's line for it alone; another (the tvOS device's) that line. */
export function hermesRefusal(bundle, env = process.env) {
  const setup = appleSetupTargets().some((target) => hermesBundle(target, env).digest === bundle.digest); // HERMES_LEAN_SYS_DIR is one root for all
  return setup
    ? `the pinned Hermes bundle for ${bundle.target} is not installed: \`bun ${shellPath(resolve(ROOT, 'scripts/exact.mjs'))} setup\` installs it and the rest a native build needs (a copied checkout or a fresh HOME needs it too); this bundle alone:\n  ${bundle.fix}`
    : `the pinned Hermes bundle for ${bundle.target} is not installed, and exact setup does not install this one: install it once with:\n  ${bundle.fix}`;
}

/** Whether this checkout's node_modules is missing (Bun on Windows writes `rolldown.exe` and `rolldown.bunx`):
 * every build's type check imports rolldown from it, and without it Bun's auto-install spins at full CPU with no
 * output rather than failing (the chat bench's first 20 minutes). */
export const modulesMissing = (root = ROOT) => !['rolldown', 'rolldown.exe'].some(bin => existsSync(resolve(root, 'node_modules/.bin', bin)));
/** What a command that needs node_modules says in its place. */
export const modulesRefusal = (root = ROOT) => `exact's node_modules is missing: run \`bun install --frozen-lockfile\` in ${root} (every build's type check imports rolldown from it)`;

/** `app.ts` against the plan just built, by the type check every host's build runs (the web JS
 * target's `--check`), so a TypeScript error surfaces at the build an author runs most, not at an
 * iOS build. Its report goes to stderr, or is returned as `report` when `capture` (`--json`). Supervised
 * (scripts/check-supervise.mjs): a check that outlasts its bound, or outlives its caller, is stopped, its process
 * group with it; one this checkout's node_modules is missing for is refused before it starts. `builder`: the check's
 * script (a test's stand-in); `root`: the checkout whose node_modules it needs. */
export function checkTypes(dir, {capture = false, builder = resolve(ROOT, 'host/web-js/build.mjs'), root = ROOT} = {}) {
  // An app's directory alone: the check is the app build's, which reads its app.json.
  if (!existsSync(resolve(dir, 'app.ts')) || !existsSync(resolve(dir, 'app.json'))) return {status: 0, report: ''};
  if (modulesMissing(root)) {
    const report = `error: ${modulesRefusal(root)}\n`;
    if (!capture) process.stderr.write(report);
    return {status: 1, report};
  }
  const out = mkdtempSync(resolve(tmpdir(), 'exact-check-'));
  try {
    const r = spawnSync(process.execPath, [resolve(ROOT, 'scripts/check-supervise.mjs'), String(process.pid), builder, basename(dir), '--check', '--out', out], { stdio: ['ignore', capture ? 'pipe' : 2, capture ? 'pipe' : 2], encoding: 'utf8', maxBuffer: 1 << 26, env: { ...process.env, EXACT_APP_DIR: dir } });
    return {status: r.status ?? 1, report: `${r.stdout ?? ''}${r.stderr ?? ''}`};
  } finally { rmSync(out, { recursive: true, force: true }); }
}
/** Compiler and TypeScript diagnostics from the web target's check, as `build --json` reports them. */
export function typeDiagnostics(report, dir) {
  const found = [], at = (file) => relative(process.cwd(), resolve(dir, file));
  for (const line of report.split(/\r?\n/)) {
    if (line.startsWith('warning: ') || /^.+:\d+:\d+ warning \[[\w-]+\] /.test(line)) continue;
    const located = /^(.+):(\d+):(\d+) \[([\w-]+)\] (.*)$/.exec(line);
    if (located) { const [, file, n, col, id, message] = located; found.push({id, severity: 'error', message, file: at(file), line: +n, col: +col, end_col: +col, related: []}); continue; }
    if (/^\s*(?:\d+\s*)?\|/.test(line)) continue; // The source excerpt under a Contract diagnostic.
    const refusal = /^error \[([\w-]+)\]: (.*)$/.exec(line);
    if (refusal) { found.push({id: refusal[1], severity: 'error', message: refusal[2], file: at('app.ts'), line: 0, col: 0, end_col: 0, related: []}); continue; }
    const m = /^(.+?)\((\d+),(\d+)\): error (TS\d+): (.*)$/.exec(line);
    if (m) found.push({id: `typescript-${m[4]}`, severity: 'error', message: m[5], file: at(m[1]), line: Number(m[2]), col: Number(m[3]), end_col: Number(m[3]), related: []});
    else if (line.trim() && !/^error: .*: app\.ts failed the type check/.test(line)) {
      if (found.length) found.at(-1).message += `\n${line}`;
      else found.push({id: 'typescript-check', severity: 'error', message: line, file: at('app.ts'), line: 0, col: 0, end_col: 0, related: []});
    }
  }
  return found.length ? found : [{id: 'typescript-check', severity: 'error', message: 'app.ts failed the type check every host\'s build runs', file: at('app.ts'), line: 0, col: 0, end_col: 0, related: []}];
}
/** The check's warnings as `build --json` diagnostics of severity `"warning"`: a diagnostic in the compiler's form,
 * `file:line:col warning [id] text` (a use of `Function` or `eval`, #128), at its place, and a `warning: …` line (the
 * backend's origin) on app.ts. */
export function checkWarnings(report, dir) {
  const at = (file) => relative(process.cwd(), resolve(dir, file));
  return report.split(/\r?\n/).flatMap((line) => {
    const m = /^(.+):(\d+):(\d+) warning \[([\w-]+)\] (.*)$/.exec(line);
    if (m) return [{id: m[4], severity: 'warning', message: m[5], file: existsSync(resolve(dir, m[1])) ? at(m[1]) : m[1], line: Number(m[2]), col: Number(m[3]), end_col: Number(m[3]), related: []}];
    return line.startsWith('warning: ') ? [{id: 'typescript-warning', severity: 'warning', message: line.slice('warning: '.length), file: at('app.ts'), line: 0, col: 0, end_col: 0, related: []}] : [];
  });
}
/** The types `app.ts` imports, `contract types app.contract -o app.contract.d.ts`, rewritten
 * only when they changed: when a source's signature did (LLP 1116.001 D4.5). The web build and
 * the native development bake write the same file the same way, so a builder never runs the
 * step. Reports a rewrite in one line on stderr, so `--json` stays the build's reply;
 * returns whether it wrote. The default compiler is the one `exact contract` would run. */
export function refreshTypes(dir, tool, {quiet = false} = {}) {
  const ts = resolve(dir, 'app.ts'), out = resolve(dir, 'app.contract.d.ts');
  if (!existsSync(ts)) return false;
  if (tool === undefined) tool = contractTool();
  if (!tool) return false;
  const types = spawnSync(tool.cmd, [...tool.pre, 'types', resolve(dir, 'app.contract')], {encoding: 'utf8', maxBuffer: 1 << 26, env: tool.env});
  if (types.status !== 0) return false;
  const text = types.stdout;
  const before = existsSync(out) ? readFileSync(out, 'utf8') : null;
  if (before === text) return false;
  writeFileSync(out, text);
  if (!quiet) console.error(`app.contract.d.ts: ${before === null ? 'written' : 'regenerated, since a source\'s signature changed'} (the types app.ts imports)`);
  return true;
}
/** `exact new`: check the machine first, since a game's or a Snapback app's scaffold needs Cargo (an app's does
 * not); then write it and say what its builds will still need. */
async function newApp(path, {update = false, without = null, with: platforms = [], game = false, assets = false, rust = false, snapback = null, title, id} = {}) {
  if (update) {
    console.log(createApp(path, {update, without, with: platforms}));
    const manifest = resolve(path, 'app.json');
    if (existsSync(manifest) && Object.values(readManifest(resolve(path), basename(resolve(path))).typescript?.sources ?? {}).some(p => /(?:^|\/)snapback4\/ts\/?$/.test(p)))
      console.log(wireSnapback(path, {artifactOnly:true}));
    // A file names what it uses (LLP 1091 D1): an app written before module
    // scope gets the `use` lines its files lack, as `contract fmt --uses` writes them.
    if (await contract(['fmt', '--uses', resolve(path, 'app.contract')]) !== 0)
      console.log('The `use` lines above that no rule writes are the author\'s; `bun exact.mjs contract build app.contract` names them.');
    return;
  }
  if (game && !path) throw new Error('Usage: exact new <path> --game [--assets] (the last part names the game: lowercase-hyphenated, no host suffix)');
  // The web's rows alone for an app (LLP 1153 D1.6); a native platform's are checked by the verb that first needs it.
  const prebuilt = !game && !rust && !snapback && prebuiltWebTools();
  const report = sdkReport(process.env, game ? {} : { only: 'web', prebuilt });
  // An app compiles no Rust to be made, so a machine without it (an agent's sandbox for a build service) can make one;
  // a game resolves its crates now, and a Snapback app wires a device build.
  const noRust = report.some(row => row.name === 'rustup' && !row.ok);
  if (noRust && (game || snapback || rust)) {
    printReport(report, {onlyMissing: true});
    throw new Error('exact new needs Rust (rustup) to build exact2\'s own tools, the compiler among them; install it, then run exact new again');
  }
  // A game is a path here, as an app is: `game/new.mjs` alone takes a bare name for game/games.
  const created = game ? createGame(resolve(path), undefined, {assets}) : createApp(path, {snapback, title, id, with: platforms, rust});
  // A game's cache note is what to do next, so it comes after the compiler's line and the table.
  const note = created.indexOf(`\n${UNCACHED_CRATES}`);
  console.log(note < 0 ? created : created.slice(0, note));
  const canBuildTools = !noRust && !rustMissing();
  if (canBuildTools && !builtContract()) prebuildCompiler();
  // A Rust app's generated workspace, written now so that cargo and an editor work in data/ before the first build
  // (LLP 1153.003 D1.7); its lock stays exact2's until data/ needs a version exact2's lacks. The first line and
  // app-cli's note on the GPU module; the app stands either way, so a failure says what to run.
  if (rust) {
    try {
      const said = (await lockApp(resolve(path))).split('\n');
      console.log([said[0], ...said.slice(1).filter(line => line.startsWith('The GPU module'))].join('\n'));
    } catch (error) {
      console.log(`\nThe app is made, but its Cargo.lock could not be resolved: ${error.message}\nRun bun exact.mjs lock in it once Cargo can fetch.`);
    }
  }
  if (report.some(row => !row.ok)) {
    // Builders read a bare "still needs" list as the reason a later command failed (bench diaries,
    // 2026-10-07/08): say when nothing on it blocks the app.
    const blocking = report.some(row => !row.ok && row.required);
    // An app's table is the web's alone: say so, or a builder reads it as what its iPhone or Mac build lacks.
    console.log(blocking
      ? game ? '\nThis machine still needs (exact setup --check shows the whole table):'
        : '\nFor the web (bun exact.mjs web, test web, verify), this machine still needs (exact setup --check shows the whole table):'
      : '\nThe app was created; nothing below blocks it. Each is needed only for what it names (exact setup --check shows the whole table):');
    printReport(report, {onlyMissing: true});
  }
  // The table above is the web's (LLP 1153 D1.6): a platform the app names is checked before its first build.
  const shown = shellPath(resolve(ROOT, 'scripts/exact.mjs'));
  for (const platform of game ? [] : platforms ?? []) console.log(`Before the first ${platform} build: bun ${shown} setup --check --platform ${platform} names what it lacks (the Xcode or SDK it needs among them).`);
  // Exact Build where this machine lacks the Apple tools exact setup does not install: Xcode, or Linux's cross SDK.
  const appleTools = process.platform === 'linux' ? CROSS_IOS_ROWS : ['Xcode', 'iOS SDK'];
  if (!game && (!['darwin', 'linux'].includes(process.platform) || sdkReport(process.env, { only: 'ios', device: true }).some(row => appleTools.includes(row.name) && !row.ok))) console.log(`\nThis machine lacks ${process.platform === 'linux' ? 'the Apple cross SDK and its tools' : 'Xcode'}, so it cannot build the app for iPhone. Exact Build builds it in the cloud, and AppDrop installs it on a phone: https://exact.appdrop.app/agents.md is the guide for an agent, https://exact.appdrop.app/docs the API.`);
  if (note >= 0) console.log(created.slice(note));
  if (prebuilt) console.log('\nMatching prebuilt tools are ready for Contract checks and web builds.');
  else if (!canBuildTools) console.log('\nA matching prebuilt tool set lets you run `bun exact.mjs contract build app.contract` and build a Contract and TypeScript app for the web. Native builds and apps with Rust code need Rust locally or a build service.');
}

const USAGE = `exact — run an Exact app from the command line (macOS)

  exact run <app> [file …]     build and launch it here; ^C ends it
  exact install <app>          put it in ~/Applications and its name on PATH
  exact release <app>          sign with a Developer ID, notarise, staple, package
  exact appstore <app>         the Mac App Store's .pkg; --ad-hoc: signed ad hoc, to open here
  exact uninstall <app>        take both away
  exact setup [--check [--platform <host> [--device]]]
                              install pinned Rust, wasm-bindgen, Binaryen and
                               this machine's host/iOS/tvOS Hermes bundles;
                               fetch the crates every bake reads offline;
                               build the engine rustdoc that game vocab reads
  exact setup --platform web   install pinned stable/nightly Rust, wasm-bindgen,
                               Binaryen, node_modules, Chromium and the locked
                               crates for web builds and test web
  exact add <module> [<app>]   a standard module (geolocation) or another package: its dependency, installed
  exact hatch <word> [<app>]   an access hatch: a stub for each target the app builds (Kotlin for android/)
                               (--app, --window for those scopes), and app.json's entry
  exact list                   the apps in this repo
  exact new <path> [--update]  a new app outside this repo, using this checkout;
                               --update follows a moved checkout or a new patch
  exact new <path> --name <name> --bundle-id <id>
                               the same, named: the name people see and the
                               reverse-DNS bundle id (set both before a build)
  exact new <path> --with ios,mac,linux,android,windows
                               the same, with these native platforms named in
                               app.json now (a native verb names its own later)
  exact new <path> --snapback [--port <n>] [--online]
                               a new app wired to a Snapback backend in the
                               directory above (a guestbook to start from; the
                               origin's port, 4400 unless --port)
  exact snapback <app> [--port <n>] [--online] [--rebuild [--artifact-only]]
                               wire an app to the backend above it; --port moves
                               its loopback origin, grants and test fetch prefixes
                               (both need the Snapback client in this checkout's
                               snapback4/, which the repository does not include)
  exact new <path> --game      a new game (game/README.md): a Rust world under
                               Contract's menus, with the same exact.mjs verbs;
                               --assets declares game.assets
  exact game vocab [<name>]   component fields, evaluated defaults and World verbs, from rustdoc
  exact contract <args…>       the Contract compiler (build, types, vocab, …),
                               with paths relative to where you run it
  exact docs <heading words>   the one section of the guides and recipes with
                               that heading, with its path and line
  exact forma check|eval|ir|fmt <app>  the app's design (app.forma): checked,
                               its tokens in one mode (eval --mode dark-style=dim),
                               its IR, forma.json (ir -o <file>), or its layout (fmt)
  exact forma serve <app>     the design server alone (development only): /__forma
  exact forma op <url> <request JSON>|subscribe  its scripted client
  exact forma pair <url> --scope read|propose|write [--name <n>]  a pairing code for a remote client
  exact forma tool [<app>] [--via <dev url>]  the design tool, at http://127.0.0.1:7740/__forma/tool/
  exact forma import css <stylesheet> [--app <app>]  its custom properties into app.forma, between
                               markers a later import of the same file rewrites
  exact forma import shadcn|tailwind|dtcg|pen|astryx <source> <url> --app <app>  a theme as held proposals
                               (astryx: bun scripts/astryx-tokens.mjs resolves its pinned package first)
  exact forma export dtcg <app> [-o <file>]  the design as DTCG 2025.10; its baseline in .exact/

An app is a directory under apps/ (or EXACT_APP_DIR for one outside this repo).
EXACT_BIN_DIR names where a shim goes; the default is the first of ~/.local/bin,
/usr/local/bin, ~/bin that is already on PATH.

release needs a "Developer ID Application" certificate and notarytool
credentials in the keychain; it says how to get each if one is missing.
EXACT_DEVELOPER_ID and EXACT_NOTARY_PROFILE name them explicitly.`;

export const packageSpecifier = (dir, short, root = ROOT) => `file:${pathFrom(dir, resolve(root, 'packages', short))}`;
const readJsonFile = (path) => { try { return JSON.parse(readFileSync(path, 'utf8')); } catch { return null; } };
// A standard module (an interface), or a TypeScript library of exact2's own (`@exact/oauth`, LLP 1146 D5).
export const standardModules = (root = ROOT) => readdirSync(resolve(root, 'packages')).filter((p) => readJsonFile(resolve(root, 'packages', p, 'exact.json'))?.kind === 'interface'
  || readJsonFile(resolve(root, 'packages', p, 'package.json'))?.exports?.['.']?.types !== undefined);
/** `exact add <module> [<app>]` (LLP 1133.001 D8): the app depends on one of exact2's standard modules by a path into
 *  this checkout, as an app consumes exact2 by path, so the module never differs from the SDK it compiles against. */
export function add(args, say = console.log) {
  const [module, name] = args.filter(a => !a.startsWith('--')), short = String(module ?? '').replace(/^@exact\//, '');
  const standard = standardModules();
  if (!standard.includes(short) && !outsideSpecifier(module)) throw new Error(`add: ${module ? `no standard module ${module}` : 'name a module'}; exact2's are ${standard.join(', ')} (bun exact.mjs add geolocation), and another package is a directory or a registry name with its scope or version (bun exact.mjs add ../maplibre-exact)`);
  if (!name && !process.env.EXACT_APP_DIR) throw new Error('add: name the app (bun scripts/exact.mjs add geolocation <app>), or run bun exact.mjs add in it');
  const app = resolveApp(name), at = resolve(app.dir, 'package.json'), manifest = readJsonFile(at);
  if (!manifest) throw new Error(`add: ${app.dir} has no package.json; an app exact new made has one`);
  const { retargeted } = linkCheckout(app.dir, checkoutPath(ROOT), checkoutPath(ROOT));
  if (!standard.includes(short)) return say(addOutside(app.dir, module, !args.includes('--no-install')));
  const key = `@exact/${short}`, spec = packageSpecifier(app.dir, short);
  if (manifest.dependencies?.[key] !== spec) writeFileSync(at, JSON.stringify({ ...manifest, dependencies: { ...manifest.dependencies, [key]: spec } }, null, 2) + '\n');
  const { manager, installed } = installIn(app.dir, `add: ${key} is in its package.json`, !args.includes('--no-install'));
  if (retargeted && installed) installedFileDependencies(app.dir);
  const grants = readJsonFile(resolve(ROOT, 'packages', short, 'exact.json'))?.grants ?? [];
  say(`add: ${key} is ${spec}${installed ? '' : `, not installed: run ${manager} install`}. Name what you use: use … from "${key}" in app.contract, or import from it in app.ts${grants.length ? `; and in app.ts grant ${grantAdvice(grants)} (bun exact.mjs docs a capability that asks permission)` : ''}.`);
  const maven = readJsonFile(resolve(ROOT, 'packages', short, 'android/exact.json'))?.maven ?? [];
  if (maven.length) say(`For Android, after importing the package, run: ${androidLockCommand(app)}`);
}
/** `exact hatch <word> [<app>]`, `exact hatch --app [<app>]`, `exact hatch --window [<app>]` (LLP 1075.003.000.001 §5):
 *  an access hatch's stub for each target the app builds. A word is added to app.json `hatches` with the platforms
 *  stubs were written for; each stub has the hatch's moments, an end that undoes what built added, a region and one
 *  diagnostics line, and says what a hatched node gives up there. An app with no module gets each platform's. The
 *  files are the app's from then on. The app is `<app>`, or `EXACT_APP_DIR`'s (an app `exact new` made). */
export function hatch(args, say = console.log) {
  const scope = args.includes('--app') ? 'app' : args.includes('--window') ? 'window' : 'element';
  const names = args.filter(a => !a.startsWith('--')), word = scope === 'element' ? names.shift() : null;
  if (scope === 'element' && !/^[a-z][a-z0-9-]*$/.test(word ?? '')) throw new Error('hatch: name a word, a lowercase letter followed by lowercase letters, digits or "-" (exact hatch avatar), or --app, or --window');
  const app = resolveApp(names[0]), dir = app.dir, manifestPath = resolve(dir, 'app.json');
  const manifest = existsSync(manifestPath) ? app.manifest : {}, raw = existsSync(manifestPath) ? JSON.parse(readFileSync(manifestPath, 'utf8')) : {};
  const title = String(manifest.app?.name ?? manifest.name ?? app.name).replace(/[\r\n\u2028\u2029]+/g, ' ');
  const camel = (word ?? scope).replace(/-([a-z])/g, (_, c) => c.toUpperCase()).replaceAll('-', '_'), Camel = camel[0].toUpperCase() + camel.slice(1);
  const wrote = [], todo = [];
  const write = (path, text) => { if (existsSync(path)) return false; mkdirSync(resolve(path, '..'), { recursive: true }); writeFileSync(path, text); wrote.push(path); return true; };
  // A line added above a marker in a file this verb wrote; in a module of the app's own there is none, and the line is shown.
  const mark = (path, marker, line, why) => {
    const text = readFileSync(path, 'utf8'), at = text.indexOf(marker);
    if (text.includes(line.trim())) return;
    if (at < 0) return todo.push(`${path}: ${why}\n    ${line.trim()}`);
    const start = text.lastIndexOf('\n', at) + 1;
    writeFileSync(path, text.slice(0, start) + line + '\n' + text.slice(start));
  };
  const platforms = [];
  // A platform is the app's when it has the crate (an app before LLP 1153 D1) or names the host in app.json, whose
  // crates are generated (scripts/app-shells.mjs) and read the stubs from modules/ as an authored crate does.
  const has = (crate, ...hosts) => existsSync(resolve(dir, crate)) || hosts.some(h => manifest.host?.[h]);
  if (has('apple', 'ios', 'macos')) {
    platforms.push(...['ios', 'macos'].filter(p => !manifest.host || manifest.host[p]));
    // Its Swift sources, beside which it may keep directories and assets.
    const mod = resolve(dir, 'modules/apple'), sources = existsSync(mod) ? readdirSync(mod, { withFileTypes: true }).filter(e => e.isFile() && e.name.endsWith('.swift')).map(e => resolve(mod, e.name)) : [];
    const has = sources.length > 0;
    const main = has ? sources.find(f => readFileSync(f, 'utf8').includes('// exact:element')) ?? sources[0] : resolve(mod, 'Hatches.swift');
    if (!has) write(main, `// ${title}'s native module on Apple: its access hatches. Written by \`exact hatch\`; yours from here.
// A hatch is handed the platform object Exact built (a view, a window), configures it, and changes Contract
// state only by acting on authored nodes: click(), focus(), blur(), input(text). The app works without it
// (EXACT_HATCHES=off in a development build). \`perf hatches\`, \`state\` and \`logs\` show what each one did.
#if os(macOS)
import AppKit
#else
import UIKit
#endif

final class AppHatches: ExactModule {
    override func element(_ element: ExactElement) {
        // exact:element (exact hatch adds a word's line above this one)
    }

    override func elementEnded(_ element: ExactElement) {
        // exact:elementEnded
    }

    override func app(_ app: ExactApp) {
        // exact:app
    }

    override func appEnded(_ app: ExactApp) {
        // exact:appEnded
    }

    override func window(_ window: ExactWindow) {
        // exact:window
    }

    override func windowEnded(_ window: ExactWindow) {
        // exact:windowEnded
    }
}

let exactModule: ExactModule.Type = AppHatches.self
`);
    const stub = resolve(mod, `${Camel}Hatch.swift`);
    if (scope === 'element') {
      write(stub, `// The \`${word}\` hatch on Apple: a node marked hatch="${word}" hands this code its view. Yours to edit.
// What it gives up: on iOS a hatched node is a view of its own, not a flat leaf, and its list row is not
// reused unless the hatch sets \`element.reusable\` and undoes what it adds. On macOS, nothing beyond the call.
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Built (\`element.isNew\`) and changed (a \`data-*\` word moved): configure what Exact made, above Exact's own.
func ${camel}Hatch(_ element: ExactElement) {
    guard let view = element.view else { return }
    if element.isNew {
        // Say what you add, bound to it, so the agent's tree shows whose it is:
        // element.owns(view: added, "what it is and why")
        element.diagnostics.log("built on \\(type(of: view))")
    }
}

/// The node is leaving, its view still there: take back everything built added.
func ${camel}HatchEnded(_ element: ExactElement) {
}
`);
      mark(main, '// exact:elementEnded', `        if element.hatch == .${camel} { ${camel}HatchEnded(element) }`, 'call it from your module\'s elementEnded(_:)');
      mark(main, '// exact:element ', `        if element.hatch == .${camel} { ${camel}Hatch(element) }`, 'call it from your module\'s element(_:)');
    } else {
      const type = scope === 'app' ? 'ExactApp' : 'ExactWindow';
      write(stub, `// The ${scope} hatch on Apple (LLP 1075.003.000.001 §2.1). Yours to edit.
// ${scope === 'app' ? '`app.application` is nil unless the embedder gave this session the process; `app.prefersColorScheme` and the other facts are the ones Contract sees.' : '`window.window` is nil unless the window is this session\'s own (`window.exclusive`); its frame and moments are always there.'}
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// When the hatches connect (\`${scope}.isNew\`), and when ${scope === 'app' ? 'a fact changes' : 'its size or safe area changes'}.
func ${scope}Hatch(_ ${scope}: ${type}) {
    ${scope === 'app' ? '// app.owns(appearance: "what you set app-wide")\n    // The root node\'s data-* words, each declared in app.json `data`: app.data[.booted] for data-booted.' : '// window.owns(recognizer: added, "what it does", surface: true)'}
}

/// ${scope === 'app' ? 'The session is ending or reloading' : 'The session is leaving the window'}: undo what the hatch set.
func ${scope}HatchEnded(_ ${scope}: ${type}) {
}
`);
      mark(main, `// exact:${scope}Ended`, `        ${scope}HatchEnded(${scope})`, `call it from your module's ${scope}Ended(_:)`);
      mark(main, `// exact:${scope}\n`, `        ${scope}Hatch(${scope})`, `call it from your module's ${scope}(_:)`);
    }
  }
  if (has('web', 'web')) {
    platforms.push('web');
    const mod = resolve(dir, 'modules/web'), main = resolve(mod, 'index.js');
    write(main, `// ${title}'s page module: its access hatches on the web. Written by \`exact hatch\`; yours from here.
// A hatch is handed the DOM element Exact built, configures it, and changes Contract state only by acting on
// authored nodes: e.click(), e.focus(), e.blur(), e.input(text). The app works without it (?hatches=off on a
// development page). \`perf hatches\`, \`state\` and \`logs\` show what each one did.
const hatches = {};
// exact:hatches (exact hatch adds a word's line above this one)

export function element(e) { hatches[e.hatch]?.element?.(e); }
export function elementEnded(e) { hatches[e.hatch]?.elementEnded?.(e); }
`);
    const file = `hatch-${word ?? scope}.js`;
    if (scope === 'element') {
      write(resolve(mod, file), `// The \`${word}\` hatch on the web: a node marked hatch="${word}" hands this code its element. Yours to edit.
// What it gives up: nothing beyond the call. Leave the node's own box, position and children to Exact.
/** Built (\`e.isNew\`) and changed (a \`data-*\` word moved, in \`e.data\`). */
export function element(e) {
  if (e.isNew) {
    // Say what you add, bound to it, so the agent's tree shows whose it is:
    // e.owns(added, 'what it is and why');
    e.diagnostics.log(\`built on <\${e.element.localName}>\`);
  }
}
/** The node is leaving: take back everything built added. */
export function elementEnded(e) {
}
`);
      mark(main, '// exact:hatches', `import * as ${camel}Hatch from './${file}';\nhatches[${JSON.stringify(word)}] = ${camel}Hatch;`, 'import it and call its element and elementEnded from yours');
    } else {
      write(resolve(mod, file), `// The ${scope} hatch on the web (LLP 1075.003.000.001 §2.1). Yours to edit.
// ${scope === 'app' ? 'The page is the app\'s own: its facts (`a.prefersColorScheme`, `a.visibilityState`, …) are the ones Contract sees;\n// `a.data` holds the root node\'s data-* words, each declared in app.json `data`.' :'The page\'s window; `w.frame` is its inner size. Reach the global as `globalThis` in a file that exports `window`.'}
/** When the page module connects (\`isNew\`), and when ${scope === 'app' ? 'a fact changes' : 'its size changes'}. */
export function built(${scope[0]}) {
}
/** The page is going: undo what the hatch set. */
export function ended(${scope[0]}) {
}
`);
      mark(main, '// exact:hatches', `import * as ${scope}Hatch from './${file}';\nexport function ${scope}(x) { ${scope}Hatch.built(x); }\nexport function ${scope}Ended(x) { ${scope}Hatch.ended(x); }`, `import it and export ${scope} and ${scope}Ended from yours`);
    }
  }
  if (has('linux', 'linux', 'windows')) {
    // Linux, and Windows and Android over the same presenter: one file the app's Linux crate includes (a generated
    // crate's bake writes it in; an authored one's build.rs, as apps/native-fixture/linux/build.rs: rust_hatch_entry).
    platforms.push(...(has('linux', 'linux') ? ['linux'] : []), ...(manifest.host?.windows ? ['windows'] : []));
    const main = resolve(dir, 'modules/linux/hatches.rs'), snake = (word ?? scope).replaceAll('-', '_');
    if (write(main, `// ${title}'s hatches on a painting host (Linux, and Windows over the same presenter). Written by
// \`exact hatch\`; yours from here. There is no platform object here: a hatch draws into its node's overlay
// (a whole recording that replaces the last), observes the input that lands in its box, and changes Contract
// state only by acting on authored nodes: click(), focus(), blur(), input(text).
use exact_painted::hatches::{App, Context, Element, Hatches, Window};

#[derive(Default)]
pub struct AppHatches;

impl Hatches for AppHatches {
    fn element(&mut self, element: &Element, context: &mut Context<'_, Self>) {
        match element.hatch() {
            // exact:element (exact hatch adds a word's arm above this one)
            _ => {}
        }
        let _ = context;
    }

    fn element_ended(&mut self, element: &Element, context: &mut Context<'_, Self>) {
        match element.hatch() {
            // exact:elementEnded
            _ => {}
        }
        let _ = context;
    }

    fn app(&mut self, app: &App, context: &mut Context<'_, Self>) {
        // exact:app
        let _ = (app, context);
    }

    fn app_ended(&mut self, app: &App, context: &mut Context<'_, Self>) {
        // exact:appEnded
        let _ = (app, context);
    }

    fn window(&mut self, window: &Window, context: &mut Context<'_, Self>) {
        // exact:window
        let _ = (window, context);
    }

    fn window_ended(&mut self, window: &Window, context: &mut Context<'_, Self>) {
        // exact:windowEnded
        let _ = (window, context);
    }
}

pub type ExactHatches = AppHatches;

// exact:functions (exact hatch adds a word's functions above this line)
`)) {
      // The crate's build script includes the file. One that asks for its hatches only has to run again (a new mtime),
      // as a generated crate's does (.exact/shells, scripts/app-shells.mjs).
      const build = resolve(dir, 'linux/build.rs'), text = existsSync(build) ? readFileSync(build, 'utf8') : '';
      const shells = ['linux', 'windows'].map(kind => resolve(dir, '.exact/shells', kind, 'build.rs')).filter(existsSync);
      if (!existsSync(resolve(dir, 'linux'))) for (const file of shells) writeFileSync(file, readFileSync(file));
      else if (/\brust_hatch(es|_entry)\b/.test(text)) writeFileSync(build, text);
      else todo.push(`${build}: include the hatches in the app's Linux crate, as apps/native-fixture/linux/build.rs does\n    contract::native::rust_hatch_entry(&app_dir, &manifest, &target) gives the entry's text and the run call its main makes`);
    }
    if (scope === 'element') {
      mark(main, '// exact:functions', `/// The \`${word}\` hatch: built (\`element.is_new()\`) and changed (a \`data-*\` word or the box's size moved).
/// What it gives up here: nothing beyond the call.
#[allow(non_snake_case)]
fn ${snake}_hatch<H: Hatches>(element: &Element, _context: &mut Context<'_, H>) {
    if element.is_new() {
        // element.overlay().draw(|c, w, h| { c.set_fill_style_str("#f59e0b"); c.fill_rect(0.0, 0.0, w, h); });
        element.diagnostics().log("built");
    }
}

/// The node has left: stop what the hatch started for it.
#[allow(non_snake_case)]
fn ${snake}_hatch_ended<H: Hatches>(_element: &Element, _context: &mut Context<'_, H>) {}
`, 'add its functions to your hatches file');
      mark(main, '// exact:elementEnded', `            ${JSON.stringify(word)} => ${snake}_hatch_ended(element, context),`, 'call it from your element_ended');
      mark(main, '// exact:element ', `            ${JSON.stringify(word)} => ${snake}_hatch(element, context),`, 'call it from your element');
    }
  }
  if (has('android', 'android')) {
    // Android's reader runs the app's Kotlin beside its Rust (LLP 1115.001.000 D4): one class, exact.app.Hatches,
    // compiled into the APK from modules/android. The app's Android crate writes its install (android_entry).
    platforms.push('android');
    const main = resolve(dir, 'modules/android/Hatches.kt');
    write(main, `package exact.app

import dev.exact.canvas.ExactApp
import dev.exact.canvas.ExactElement
import dev.exact.canvas.ExactHatches
/**
 * ${title.replaceAll('*/', '* /')}'s hatches on Android. Written by \`exact hatch\`; yours from here. Called on the main thread. A node is
 * painted by exact2: a hatch has its box and words, acts on it as a person would (click, focus, blur, input), hears
 * its input (observe), shows a view of its own in its box (host), and keeps time by exact2's clock (frames, after).
 */
class Hatches : ExactHatches() {
    override fun element(element: ExactElement) {
        when (element.hatch) {
            // exact:element (exact hatch adds a word's arm above this one)
        }
    }

    override fun elementEnded(element: ExactElement) {
        when (element.hatch) {
            // exact:elementEnded
        }
    }

    override fun app(app: ExactApp) {
        // exact:app
    }

    // exact:functions (exact hatch adds a word's functions above this line)
}
`);
    if (scope === 'element') {
      mark(main, '// exact:functions', `    /** The \`${word}\` hatch: built (\`element.isNew\`) and changed (a \`data-*\` word or the box's size moved). */
    private fun ${camel}(element: ExactElement) {
        if (element.isNew) element.diagnostics.log("built")
    }

    /** The node has left: stop what the hatch started for it. */
    private fun ${camel}Ended(element: ExactElement) {}
`, 'add its functions to your Hatches class');
      mark(main, '// exact:elementEnded', `            ${JSON.stringify(word)} -> ${camel}Ended(element)`, 'call it from your elementEnded');
      mark(main, '// exact:element ', `            ${JSON.stringify(word)} -> ${camel}(element)`, 'call it from your element');
    }
    // The generated Android crate writes the install itself (js/bake/src/android.rs); an authored one must.
    const build = resolve(dir, 'android/build.rs');
    if (existsSync(resolve(dir, 'android')) && !/\bandroid_entry\b/.test(existsSync(build) ? readFileSync(build, 'utf8') : '')) {
      todo.push(`${build}: write the hatches' install, as apps/caltrain/android/build.rs does\n    contract::native::android_entry(&app_dir, &manifest, &plan, &out_dir), then canvas_jni!(Data, hatches = crate::exact_hatches())`);
    }
  }
  if (!platforms.length) throw new Error(`hatch: ${app.name} builds no target a hatch can be written for: name a host in app.json (web, ios, macos, android)`);
  if (scope === 'element') {
    // The declaration (§5): the word, with the platforms a stub was written for. A list means every platform.
    const had = raw.hatches;
    if (Array.isArray(had)) { if (!had.includes(word)) had.push(word); }
    else raw.hatches = { ...(had ?? {}), [word]: [...new Set([...(had?.[word] ?? []), ...platforms])] };
    writeFileSync(manifestPath, JSON.stringify(raw, null, 2) + '\n');
  }
  // The app hatch reads state only through the root's data-* words, and a word app.json `data` lacks fails the bake.
  const declare = scope === 'app' && !Array.isArray(raw.data);
  if (declare) {
    raw.data = [];
    writeFileSync(manifestPath, JSON.stringify(raw, null, 2) + '\n');
  }
  say(`${scope === 'element' ? `hatch="${word}"` : `the ${scope} hatch`} for ${platforms.join(', ')}${wrote.length ? `:\n  wrote ${wrote.map(f => f.slice(dir.length + 1)).join('\n  wrote ')}` : ': its files were already there'}`);
  if (scope === 'element') say(`  app.json hatches: ${JSON.stringify(raw.hatches)}\n  mark a node in app.contract: column hatch="${word}"`);
  if (scope === 'app') say(`  app.json data: ${JSON.stringify(raw.data)}${declare ? ' (added)' : ''}: name each data-* word on the root that the hatch reads ("booted" for data-booted); Swift reads it as app.data[.booted]`);
  for (const line of todo) say(`  to do, in ${line}`);
  return { wrote, todo, platforms };
}
/** `exact.mjs pattern [<name>] [--force]` (LLP 1116.001 D3): the starter patterns, or one written
 * into the app (`EXACT_APP_DIR`, else this directory) with the types its app.ts imports. */
export function pattern(args, say = console.log) {
  const name = args.find(arg => !arg.startsWith('-'));
  if (!name) return say(patternList());
  const dir = process.env.EXACT_APP_DIR ?? process.cwd();
  // A pattern is a view and its app.ts: beside a Rust data crate it would make the app mixed and drop the view's shapes.
  if (rustApp(dir)) throw new Error('exact pattern: a pattern writes app.ts, and this app\'s data is Rust (data/); read a pattern with `bun exact.mjs pattern` and port its sources to data/src/lib.rs');
  say(`App: ${resolve(dir)}`);
  const { said, next } = applyPattern(dir, name, { force: args.includes('--force') });
  say(said);
  refreshTypes(dir);
  say(next);
}
/** The guides `docs` reads, in the order a tie is settled: what a builder looks a section up in. */
const GUIDES = ['docs/start-here.md', 'docs/start-here-site.md', 'docs/contract-for-agents.md', 'docs/contract-grammar.md', 'docs/agent-pitfalls.md', 'docs/game-pitfalls.md', 'docs/reference.md'];
const SECTION_LINES = 120;
/** Whether a line opens or closes a code fence (CommonMark: an opening fence's info string has no backtick). */
const fenced = (line, open) => open ? /^\s*```+\s*$/.test(line) : /^\s*```+[^`]*$/.test(line);
/** A Markdown file's lines, each line's kind (`head`, `code` in a fence, `text`), and its headings with the line each
 *  one's section ends on (`to`, the next heading of its level or above) and its own text ends on (`own`, the next heading). */
function sections(text) {
  const lines = text.split('\n'), kinds = [], heads = [];
  let fence = false;
  lines.forEach((line, i) => {
    const toggles = fenced(line, fence);
    const m = !fence && !toggles && /^(#{1,6})\s+(.*)/.exec(line);
    if (m) heads.push({ level: m[1].length, title: m[2].trim(), from: i });
    kinds.push(m ? 'head' : fence || toggles ? 'code' : 'text');
    if (toggles) fence = !fence;
  });
  for (const [i, h] of heads.entries()) {
    h.to = heads.slice(i + 1).find(n => n.level <= h.level)?.from ?? lines.length;
    h.own = heads[i + 1]?.from ?? lines.length;
  }
  return { lines, kinds, heads };
}
/** A query (its words singular, by one space) whose section ranking alone misses, because it is said in passing more
 *  densely elsewhere or its section says it in other words ("dark mode": light and dark), and its section's heading. */
const TOPICS = {
  log: 'The driver\'s operations', sheet: 'Recipe: a navigation stack', push: 'Recipe: a navigation stack',
  'tab bar': 'Recipe: tabs', 'back button': 'Recipe: a navigation stack', share: 'Host commands',
  'dark mode': 'Recipe: theme: colours, light and dark, icons', colour: 'Recipe: theme: colours, light and dark, icons',
  // An icon's `svg` file; a drawing in a row (the waveform recipe) is `docs waveform`.
  svg: 'Recipe: theme: colours, light and dark, icons',
  'safe area': 'Declarations',
  // A module's `func call`; the tools recipe's title says "calls" of tool lines, which `docs tool` finds.
  call: 'Answer a native call in Swift or Kotlin',
  // Said densely in passing elsewhere: the declared sources' bullets, a native module's `later(…)`.
  optimistic: 'Optimistic writes: the overlay', later: 'Rust data sources',
  font: 'Recipe: app.json, assets and modules', image: 'Recipe: app.json, assets and modules',
  deploy: 'Recipe: porting an app, a release build, splitting the work',
  accessibility: 'Native views: accessibility', strings: 'Recipe: app.json, assets and modules',
  list: 'Recipe: list rows: search, swipe, filter and long-press', swipe: 'Recipe: list rows: search, swipe, filter and long-press', midi: 'MIDI: `exactMIDI`, `sendMIDI`, `midimessage`',
  'sign-in provider': 'Sign-in providers (`@exact/oauth`)', transition: 'Recipe: motion', storage: 'Recipe: files, SQLite and grants', 'text overflow': 'Porting a React Native app',
};

const STOP = new Set(['a', 'an', 'and', 'by', 'for', 'in', 'it', 'its', 'of', 'on', 'or', 'the', 'to', 'you']);
/** Type keywords (contract-grammar.md, "Expressions and types"): `strings` is app.json's key, never stemmed onto `: string`. */
const TYPES = new Set(['number', 'string', 'bool', 'unit', 'action', 'option']);
/** Words as whole words, one after another by spaces or hyphens, singular or plural (`sheets` finds `sheet`): `logs` is
 *  not in "catalogs". */
const singular = w => w.length > 3 && /[^s]s$/i.test(w) && !TYPES.has(w.slice(0, -1).toLowerCase()) ? w.slice(0, -1) : w;
const wholeWords = (...words) => new RegExp(`(?<![a-z0-9_])${words.map(w => singular(w).replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('[\\s-]+')}s?(?![a-z0-9_])`, 'gi');
/** A line's weighted mentions of a word: code (in a fence or backticks) defines it, prose mentions it, and a piece of a
 *  longer hyphenated name (`font-variant-numeric` for `font`, `syntax-call-cycle` for `call`) is not the word. */
function mentions(line, kind, re) {
  let n = 0;
  for (const m of line.matchAll(re)) {
    if (line[m.index - 1] === '-' || line[m.index + m[0].length] === '-') continue;
    n += kind === 'code' || line.slice(0, m.index).split('`').length % 2 === 0 ? 3 : 1;
  }
  return n;
}
/** Whether a section is a table of contents: in-page links alone, which name every section's words and are about none
 *  (`docs sound midi and media` printed the guide's Contents, not its section). */
const contents = (f, h) => {
  const body = f.lines.slice(h.from + 1, h.own).filter(line => line.trim());
  return body.length > 0 && body.every(line => /^\s*([-*]|\d+\.)\s+\[[^\]]*\]\(#[^)]*\)\s*$/.test(line));
};
/** `exact.mjs docs <words>`: the section of the guides and recipes that holds every word, as a whole word, most densely
 * (mentions in headings and code weigh more; a recipe, a section on its topic, more again), with its path and line, so a
 * lookup is one call. A section whose heading holds the words prints from its heading, its subsections too; any other
 * from its first paragraph that mentions one. Up to SECTION_LINES lines; the next matches by path and line. */
export function docs(words, say = console.log) {
  if (!words.length) return say(`docs: name words of a heading, as in: bun exact.mjs docs tabular numbers\nIt reads ${GUIDES.map(g => g.slice(5)).join(', ')} and recipes/.`);
  // Each word, and several written together, which count again.
  const res = words.map(w => wholeWords(w)), together = words.length > 1 ? wholeWords(...words) : null;
  const recipes = readdirSync(resolve(ROOT, 'docs/recipes')).filter(f => f.endsWith('.md')).sort().map(f => `docs/recipes/${f}`);
  const units = [], topic = TOPICS[words.map(w => singular(w).toLowerCase()).join(' ')];
  for (const path of [...GUIDES, ...recipes]) {
    const f = { path, shown: relative(process.cwd(), resolve(ROOT, path)), ...sections(readFileSync(resolve(ROOT, path), 'utf8')) };
    for (const h of f.heads) {
      if (contents(f, h)) continue;
      const counts = res.map(re => { let n = 0; for (let i = h.from; i < h.own; i++) n += mentions(f.lines[i], f.kinds[i], re); return n; });
      // The words written together are the phrase, a CSS name's hyphens included (`text overflow` is `text-overflow`,
      // whose pieces alone are not the words); the query's own section (TOPICS) is a match however it says the words.
      let joined = 0;
      if (together) for (let i = h.from; i < h.own; i++) joined += mentions(f.lines[i], f.kinds[i], together);
      if (counts.some(n => n === 0) && !joined && topic !== h.title) continue;
      // A heading is on the words when they are half its own words or more ("Tabular numbers", "Recipe: motion"), or
      // when it is a recipe's title that holds them all ("Recipe: files, SQLite and grants"); not when a section's
      // heading only says one ("Before you call it done").
      const recipe = path.includes('/recipes/'), own = h.title.replace(/^Recipe:/, '').toLowerCase().match(/[a-z0-9_-]+/g)?.filter(w => !STOP.has(w)) ?? [];
      const titled = res.every(re => h.title.match(re)) && (words.length * 2 >= own.length || (recipe && h.level === 1));
      // A section whose first paragraph names the words is about them ("A Cancel/Save sheet" opens the navigation stack's).
      let first = h.from + 1;
      while (first < h.own && f.lines[first].trim() === '') first++;
      let last = first;
      while (last < h.own && !(f.kinds[last] === 'text' && f.lines[last].trim() === '')) last++;
      const opens = res.every(re => f.lines.slice(first, last).some((line, i) => mentions(line, f.kinds[first + i], re)));
      const density = (counts.reduce((a, b) => a + b, 0) + 2 * joined) / (h.own - h.from + 8);
      // A heading that is the words ("Tabular numbers") comes ahead of every section that only mentions them, one that
      // links to it included; the query's own section comes first of all.
      const exact = own.map(singular).join(' ') === words.map(w => singular(w).toLowerCase()).filter(w => !STOP.has(w)).join(' ');
      units.push({ f, h, titled, score: topic === h.title ? Infinity : density * (recipe ? 1.5 : 1) * (titled ? 3 : 1) * (exact ? 1e6 : 1) * (opens ? 1.5 : 1) * (joined ? 3 : 1) });
    }
  }
  if (!units.length) return say(`docs: no section of the guides holds ${words.map(w => `"${w}"`).join(' and ')} as words; try fewer, or bun exact.mjs contract vocab <name>`);
  units.sort((a, b) => b.score - a.score);
  const at = (f, line) => `${f.shown}:${line + 1}`;
  const [{ f, h, titled }] = units;
  // The paragraph or list item (outside a fence: from the blank line before it) where a word is first mentioned; none
  // when only the heading holds them.
  let from = titled ? -1 : f.lines.findIndex((line, i) => i > h.from && i < h.own && res.some(re => mentions(line, f.kinds[i], re)));
  const whole = from < 0;
  let end = Math.min(h.to, h.from + SECTION_LINES), where = '';
  if (whole) from = h.from;
  else {
    const starts = i => f.kinds[i] === 'text' && /^\s*([-*]|\d+\.)\s/.test(f.lines[i]);
    while (from - 1 > h.from && !starts(from) && !(f.lines[from - 1].trim() === '' && f.kinds[from - 1] === 'text')) from--;
    end = Math.min(h.own, from + SECTION_LINES);
    where = `, under "${h.title}"`;
  }
  const cut = end < (whole ? h.to : h.own) ? `\n… to ${at(f, (whole ? h.to : h.own) - 1)}` : '';
  const also = units.slice(1, 9).map(u => `${at(u.f, u.h.from)} ${u.h.title}`);
  say(`${at(f, from)}${where}\n${f.lines.slice(from, end).join('\n').trimEnd()}${cut}${also.length ? `\nAlso: ${also.join(' · ')}` : ''}`);
}
async function main(argv) {
  const [verb, name, ...rest] = argv;
  if (verb === 'tamber') { console.error('exact: rename the tamber verb to forma: use `exact forma`'); return process.exit(2); }
  if (!verb || verb === '--help' || verb === '-h' || verb === 'help') return console.log(USAGE);
  if (verb !== 'contract' && argv.some(arg => arg === '--help' || arg === '-h')) return console.log(helpText(verb, { all: argv.includes('all') }) ?? USAGE);
  if (verb === 'game' && name === 'vocab') return import('../game/vocab.mjs').then(m => m.main(rest));
  if (verb === 'status' || verb === 'web' && rest.includes('--ready')) {
    const {readStatus, formatStatus, waitReady} = await import('../game/status.mjs');
    const dir = name ? resolve(name) : process.cwd();
    if (verb === 'status') return console.log(formatStatus(readStatus(dir)));
    const row = await waitReady(dir, {timeout:Number(rest.includes('--timeout') ? rest[rest.indexOf('--timeout') + 1] : 600)});
    return console.log(`READY ${row.url}`);
  }
  if (verb === 'setup') {
    const flags = argv.slice(1);
    const at = flags.indexOf('--platform'), platform = at < 0 ? null : flags[at + 1];
    const rest = flags.filter((_, i) => i !== at && i !== at + 1 || at < 0);
    if (rest.some(flag => !['--check', '--device'].includes(flag)) || at >= 0 && (!flags.includes('--check') && platform !== 'web' || !['ios', 'macos', 'android', 'web', 'linux', 'windows'].includes(platform)) || flags.includes('--device') && platform !== 'ios')
      throw new Error(`Usage: exact setup [--check [--platform ios|macos|android|web|linux|windows [--device]]], or exact setup --platform web${platform && platform !== 'web' ? `\n  --platform ${platform} only checks: run exact setup, then exact setup --check --platform ${platform}, which names what is left to install` : ''}`);
    // iOS also builds on Linux with the cross SDK, whose rows the check reports (app-shells.mjs bringPlatform agrees).
    if (platform === 'macos' && process.platform !== 'darwin' || platform === 'ios' && !['darwin', 'linux'].includes(process.platform)) throw new Error(`${platform} needs a Mac with Xcode${platform === 'ios' ? ', or Linux with the Apple cross SDK' : ''}`);
    return setup({check:flags.includes('--check'), platform, device:flags.includes('--device')});
  }
  if (verb === 'list') return list();
  if (verb === 'contract') return process.exit(contractHelpRequested(argv.slice(1)) ? (console.log(helpText('contract')), 0) : await contract(argv.slice(1)));
  // An app's design on its own (LLP 1121 D2): the compiler's `forma` verbs.
  if (verb === 'forma' && (argv.includes('--help') || argv.includes('-h'))) return console.log(helpText('forma'));
  // The design server's wire and its scripted client (LLP 1121 D13): development only.
  if (verb === 'forma' && name === 'serve') return import('./forma-server.mjs').then(m => m.serveAlone(rest)).then(code => process.exit(code));
  // A stylesheet's custom properties written into app.forma (LLP 1153 D6): the compiler's, with no server.
  if (verb === 'forma' && name === 'import' && rest[0] === 'css') return process.exit(await contract(['forma', ...argv.slice(1)]));
  if (verb === 'forma' && name === 'import') return import('./forma-server.mjs').then(m => m.importTheme(rest)).then(code => process.exit(code));
  if (verb === 'forma' && name === 'op') return import('./forma-server.mjs').then(m => m.op(rest)).then(code => process.exit(code));
  if (verb === 'forma' && name === 'pair') return import('./forma-pairing.mjs').then(m => m.pairCode(rest)).then(code => process.exit(code));
  if (verb === 'forma' && name === 'tool') return import('./forma-server.mjs').then(m => m.toolCommand(rest)).then(code => process.exit(code));
  if (verb === 'forma') return process.exit(await contract(['forma', ...argv.slice(1)]));
  if (verb === 'hatch') return hatch(guardFlags('hatch', argv.slice(1)));
  if (verb === 'add') return add(guardFlags('add', argv.slice(1)));
  if (verb === 'pattern') return pattern(guardFlags('pattern', argv.slice(1)));
  // Words, never flags: a CSS name (`-exact-exit-animation`) is one, and --help was answered above.
  if (verb === 'docs') return docs(argv.slice(1));
  if (verb === 'new') {
    // Flags may come before the path: `exact new --game ./my-game`.
    const args = guardFlags(argv.includes('--update') ? 'update' : 'new', argv.slice(1)), port = args.indexOf('--port'), without = args.indexOf('--without');
    const titled = args.indexOf('--name'), bundle = args.indexOf('--bundle-id');
    // `--with` repeats and adds, as the other list flags do (agent's --bind, serve's --allow-host); a one-value flag
    // given twice is refused rather than read once.
    const arg = (flag) => args.flatMap((given, i) => given === flag ? [i] : []), withs = arg('--with'); // each place it is given
    for (const flag of ['--name', '--bundle-id', '--port', '--without'])
      if (arg(flag).length > 1) throw new Error(`exact new: ${flag} is given twice; it takes one value${flag === '--without' ? ' (run update once per platform)' : ''}`);
    const values = new Set([port, without, ...withs, titled, bundle].filter(i => i >= 0).map(i => i + 1));
    const path = args.find((arg, i) => !arg.startsWith('--') && !values.has(i));
    for (const [at, flag, example] of [[titled, '--name', '"Field Log"'], [bundle, '--bundle-id', 'com.yourcompany.fieldlog']])
      if (at >= 0 && (!args[at + 1] || args[at + 1].startsWith('--'))) throw new Error(`exact new: ${flag} takes a value, as in ${flag} ${example}`);
    if ((titled >= 0 || bundle >= 0) && args.includes('--game')) throw new Error('exact new: --name and --bundle-id name an app; a game takes its name and id from its app.json');
    if (args.includes('--rust') && args.includes('--game')) throw new Error('exact new: --rust makes an app whose data is Rust; a game is Rust already (--game)');
    if (args.includes('--online') && !args.includes('--snapback')) throw new Error('exact new: --online requires --snapback and an existing backend schema');
    if (port >= 0 && !args.includes('--snapback')) throw new Error('exact new: --port is the Snapback origin’s, with --snapback');
    if (without >= 0 && !args[without + 1]) throw new Error('update --without: name the platform, as in --without linux');
    if (withs.some(i => !args[i + 1] || args[i + 1].startsWith('--'))) throw new Error('--with: name the platforms, as in --with ios,mac');
    // `mac` is the verb's spelling; the manifest's key is `macos` (scripts/app-shells.mjs PLATFORMS).
    const platforms = [...new Set(withs.flatMap(i => args[i + 1].split(',')).map(p => p.trim()).filter(Boolean).map(p => p === 'mac' ? 'macos' : p))];
    const snapback = args.includes('--snapback') ? { port: port >= 0 ? args[port + 1] : undefined, online: args.includes('--online') } : null;
    return newApp(path, {update: args.includes('--update'), without: without >= 0 ? (args[without + 1] === 'mac' ? 'macos' : args[without + 1]) : null, with: platforms, game: args.includes('--game'), assets: args.includes('--assets'), rust: args.includes('--rust'), snapback, title: titled >= 0 ? args[titled + 1] : undefined, id: bundle >= 0 ? args[bundle + 1] : undefined});
  }
  if (verb === 'backend') {
    const dir = resolve(name), parent = resolve(dir, '..');
    const source = readFileSync(resolve(dir, 'app.ts'), 'utf8');
    const origin = backendOrigin(dir) ?? literalBackendOrigin(source, (await import('rolldown/utils')).parseSync);
    if (!origin) throw new Error('exact backend: app.ts needs a literal const origin (bun exact.mjs snapback --port N writes it)');
    const url = new URL(origin);
    if (!['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname)) throw new Error('exact backend: the origin must be loopback to launch a local server');
    const args = argv.slice(2);
    if (!args.length) args.push('dev');
    if (args.includes('--port')) throw new Error('exact backend: set the origin once with bun exact.mjs snapback --port N');
    const result = spawnSync(process.execPath, [resolve(parent, 'node_modules/snapback4/bin/snapback4.js'), ...args, '--port', url.port || (url.protocol === 'https:' ? '443' : '80')], { cwd: parent, stdio: 'inherit' });
    if (result.error) throw result.error;
    process.exitCode = result.status ?? 1;
    return;
  }
  if (verb === 'snapback') {
    if (!name) { console.error('exact snapback: name the app\'s directory (its exact.mjs passes it: bun exact.mjs snapback)'); process.exit(2); }
    if (argv.includes('--artifact-only') && !argv.includes('--rebuild')) throw new Error('exact snapback: --artifact-only requires --rebuild');
    const args = guardFlags('snapback', argv.slice(1)), port = args.indexOf('--port');
    const dir = resolve(args[0]), app = { dir, manifest: readManifest(dir, basename(dir)) };
    // Always ask Cargo to validate its inputs; cached or unstamped bytes never block repair.
    console.log(wireSnapback(dir, { port: port < 0 ? null : args[port + 1] ?? '', online: args.includes('--online') ? true : null, artifactOnly: args.includes('--artifact-only'), rebuild: args.includes('--rebuild') }));
    app.manifest = readManifest(dir, basename(dir));
    const updated = readFileSync(resolve(dir, 'app.ts'), 'utf8');
    const nextOrigin = backendOrigin(dir) ?? literalBackendOrigin(updated, (await import('rolldown/utils')).parseSync);
    await snapbackDevice.devicePreflight(app, nextOrigin ? [nextOrigin] : []);
    return;
  }
  if (verb === 'dev') { if (!name) { console.error('exact dev: name an app (exact list)'); process.exit(2); } const r = spawnSync(process.execPath, [resolve(ROOT, 'host/web/dev.mjs'), '--app', name, ...rest], { stdio: 'inherit' }); process.exit(r.status ?? 1); }
  if (!['run', 'install', 'uninstall', 'release', 'appstore'].includes(verb)) { console.error(`exact: no verb ${verb}\n\n${USAGE}`); process.exit(2); }
  if (!name) { console.error(`exact ${verb}: name an app (exact list)`); process.exit(2); }
  // An app outside the repository (EXACT_APP_DIR, or a path): a bare `run` of one that names no native platform runs
  // its web loop, on any OS; otherwise the Mac is named the first time (LLP 1153 D1.2).
  const outsideDir = process.env.EXACT_APP_DIR ? resolve(process.env.EXACT_APP_DIR) : /[\\/]|^\.\.?$/.test(name) ? resolve(name) : null;
  const outsideApp = verb !== 'uninstall' && outsideDir && existsSync(resolve(outsideDir, 'app.contract')) && !gameDefaults(outsideDir);
  const outsideManifest = outsideApp && existsSync(resolve(outsideDir, 'app.json')) ? readManifest(outsideDir, basename(outsideDir)) : {};
  if (outsideApp && verb === 'run' && !Object.keys(outsideManifest.host ?? {}).some(p => ['ios', 'macos', 'tvos', 'linux', 'android', 'windows'].includes(p))) {
    console.error(`${basename(outsideDir)} names no native platform (app.json host): running its web loop; bun exact.mjs mac --run names the Mac and builds it`);
    const web = spawnSync(process.execPath, [resolve(ROOT, 'host/web/dev.mjs'), '--app', outsideDir, ...rest], { stdio: 'inherit', env: { ...process.env, EXACT_APP_DIR: outsideDir } });
    process.exit(web.status ?? 1);
  }
  if (process.platform === 'win32') { console.error(`exact ${verb} is macOS's; on Windows, bun exact.mjs windows --run in the app builds and opens it (--release for the build that ships)`); process.exit(2); }
  if (process.platform !== 'darwin') { console.error(`exact ${verb} is macOS's; on Linux build the app's own executable (cargo build --profile host-dev -p ${name}-linux to drive it, --release to ship it)`); process.exit(2); }
  if (outsideApp) {
    const { bringPlatform, namesPlatform } = await import('./app-shells.mjs'), manifest = outsideManifest;
    const named = namesPlatform(manifest, 'macos');
    const brought = await bringPlatform(outsideDir, 'macos', { report: named ? null : await platformReport('macos', sdkReport(process.env, { only: 'macos' })).catch(error => ({ error: String(error.message ?? error) })) });
    if (brought.refused) { console.error(brought.refused); process.exit(1); }
    for (const line of brought.lines) console.error(line);
    process.env.EXACT_APP_DIR = outsideDir;
  }
  const app = (await import('./variants.mjs')).withoutVariant(verb, resolveApp(name), rest);
  if (verb === 'run') return run(app, rest);
  // `--release` on `install` is the same path, since that is what it is for.
  if (verb === 'release' || (verb === 'install' && rest.includes('--release'))) return release(app);
  if (verb === 'appstore') return (await import('../host/apple/appstore.mjs')).appstore(app, { adHoc: rest.includes('--ad-hoc'), out: resolve(app.target, 'dist', `${app.name}-appstore`), build: (app, { adHoc, identity }) => build(app, { appstore: { adHoc }, identity }) });
  if (verb === 'install') return install(app, build(app));
  return uninstall(app);
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { await main(process.argv.slice(2)); }
  catch (e) { console.error(`exact: ${e.message}`); process.exit(1); }
}
