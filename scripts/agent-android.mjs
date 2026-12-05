// The Android carrier (LLP 1107) drives the headless Linux host over adb (LLP 1012, host/painted/src/agent.rs).
// The Canvas reader (LLP 1076 §3.3) answers the same protocol in Kotlin's process over a forwarded socket.
//   bun scripts/agent-android.mjs build <app> [--apk] [--release] [--write-locks] [--install] [--run]
//   bun scripts/agent.mjs android --reader --app <app> …  (EXACT_ANDROID_BIN selects an alternate APK)
//   bun scripts/agent.mjs android --app <app> …  (drive the Linux host built for the phone's ABI)
//
// An `exact new` app's `bun exact.mjs android` is `build <app> --apk --install` (`--headless`: the Linux host), and its
// `agent android` and `test android` drive the APK.
//
// For a TypeScript data module, `exact setup` installs Android Hermes from the pinned Ibex release.
// To build the bundle from an Ibex checkout, use scripts/hermes-android.mjs.
//
// The NDK comes from ANDROID_NDK_HOME, else the newest under the SDK's ndk/
// (ANDROID_HOME, else ~/Library/Android/sdk or ~/Android/Sdk); ANDROID_SERIAL
// picks a device. EXACT_FONTS overrides /system/fonts. EXACT_PAINTER overrides the CPU painter;
// the GPU painter needs a real GPU's Vulkan (an emulator's SwiftShader crashes it).
import { writeFormaNames } from './forma-names.mjs';
import { spawn, spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { inflateRawSync } from 'node:zlib';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { createConnection } from 'node:net';
import { homedir, tmpdir, userInfo } from 'node:os';
import { basename, dirname, resolve } from 'node:path';
import { adbInstallError, relaySession } from './agent-android-requests.mjs';
import { within, writeStream } from './paths.mjs';
import { packageDirectories } from './cargo-dep-info.mjs';
import { parseColour, schemeColours } from './scheme-colours.mjs';
import { missingDependencies } from './package-libraries.mjs';
import { withSeedTempFile } from './agent-secrets.mjs';
import { HOST_DEV, PINNED_RUST, androidPackageId, bakeOutput, bakeWatchEnv, buildBake, claimLive, developmentBuildEnv, hermesBundle, cargoEnvironment, copyShaders, linuxBuild, mavenProblems, resolveApp } from './app.mjs';
import { linuxBin } from './app-shells.mjs';
import { ANDROID_MIN_API } from './hermes-android.mjs';
import { ANDROID_TARGET, ANDROID_ABIS, ANDROID_RELEASE_PROFILES, androidAbis, androidLocaleFilterArgs, androidProduction, androidSeparateBake, assertAndroidReleaseReceipt, androidSdk, androidAdb as adb, androidToolchainEnv, androidHermesDir, androidBakeLibraryName, stageAndroidBake, stageOptionalSoundLibrary } from './android-abi.mjs';
export { ANDROID_TARGET, ANDROID_RELEASE_PROFILES, androidLocaleFilterArgs, androidProduction, androidSdk, androidAdb, androidToolchainEnv, androidHermesDir } from './android-abi.mjs';
import { ANDROID_PAGE_SIZE, androidCargo } from './cargo-check.mjs';
import { guardFlags, reportBuilt } from './help.mjs';
import { androidImplementations } from '../js/bake/src/typescript.mjs';
import { packageConfigs, sourceString } from '../js/bake/src/package-config.mjs';
import { recordBuiltSettings } from '../js/bake/src/__exact_env.mjs';
export { composeArgs } from './android-manifest.mjs';
import { androidLibraryArgs, backupExcludeArgs, systemWidgets, carAppService, configMetaData, assembleWithManifestPermissions, extensionFactories, mlKitInitializer, fragmentPermissions, manifestFragment, withAppLinks, withProtocolHandlers, withMetaData, withAuthCallbacks } from './android-manifest.mjs';
import { APP_ANDROID_LOCK_COMMAND, mavenRepositories, mavenRepositoryProvenance } from './android-maven.mjs';
import { androidLinkFilters, androidLinkNotes } from './links.mjs';
import { androidShareActivity } from './share-target.mjs';
import { CHANNELS_RECEIVER, androidNotificationResources, googleServices } from './android-channels.mjs';
import { pickIcon, placeRgba, readPng, resize } from './app-icons.mjs';
import { decodePng, encodePng } from './png.mjs';
import { LAYER, MASKABLE, iconBackgroundOverride, writeIconBackground } from './android-icon-background.mjs';
import { packageStaticTrees } from '../host/web/serve.mjs';
import { takeLock } from '../host/web/build-lock.mjs';
import { applyScaledBuildJobs, withSlotSync } from './build-slots.mjs';

/** The oldest Android the binary runs on (the NDK's clang wrapper names it). */
const API = ANDROID_MIN_API;
/** What a drive runs: the app's Linux host built for the phone, or on the Canvas reader (`reader`; unsaid,
 * EXACT_ANDROID_READER decides) its APK. */
export const androidBinary = (app, bin, reader = !!process.env.EXACT_ANDROID_READER) => reader ? readerApk(app)
  : resolve(app.target, ANDROID_TARGET, HOST_DEV, bin ?? linuxBin(app));
export const androidBuild = (app, bin = null) => linuxBuild(app, bin, ANDROID_TARGET);

/** SDK packages from the APK's Gradle declaration, also used by `exact setup`. */
export function androidSdkPackages(gradle = readFileSync(resolve(import.meta.dir, '../host/android/app/build.gradle.kts'), 'utf8')) {
  const sdk = /compileSdk\s*\{\s*version\s*=\s*release\((\d+)\)\s*\{\s*minorApiLevel\s*=\s*(\d+)/.exec(gradle);
  const tools = /buildToolsVersion\s*=\s*"([\d.]+)"/.exec(gradle);
  if (!sdk || !tools) throw new Error('cannot read compileSdk and buildToolsVersion from host/android/app/build.gradle.kts');
  const platform = `${sdk[1]}${Number(sdk[2]) ? `.${sdk[2]}` : ''}`;
  return [
    { name: 'Android SDK platform', version: platform, id: `platforms;android-${platform}`, path: `platforms/android-${platform}/android.jar` },
    { name: 'Android build-tools', version: tools[1], id: `build-tools;${tools[1]}`, path: `build-tools/${tools[1]}/source.properties` },
  ];
}

const STUDIO_JAVA_HOME = '/Applications/Android Studio.app/Contents/jbr/Contents/Home';

/** Gradle's JDK: JAVA_HOME, else a usable Android Studio JDK on macOS, else PATH. */
export function androidJavaEnv(env = process.env, platform = process.platform, studio = STUDIO_JAVA_HOME) {
  const suffix = platform === 'win32' ? '.exe' : '';
  const check = home => {
    const tool = name => home ? resolve(home, 'bin', name + suffix) : Bun.which(name + suffix, { PATH: env.PATH ?? '' });
    const java = tool('java'), javac = tool('javac');
    if (!java || !javac || !existsSync(java) || !existsSync(javac)) return null;
    const checked = spawnSync(java, ['-version'], { env, encoding: 'utf8', timeout: 5000 });
    const major = /version "(\d+)/.exec(`${checked.stderr ?? ''}${checked.stdout ?? ''}`)?.[1];
    return checked.status === 0 && Number(major) >= 17 ? (home ? { ...env, JAVA_HOME: home } : env) : null;
  };
  if (env.JAVA_HOME) return check(env.JAVA_HOME.replaceAll('"', ''));
  return (platform === 'darwin' ? check(studio) : null) ?? check(null);
}

export function androidJavaFix(env = process.env, platform = process.platform, studio = STUDIO_JAVA_HOME) {
  const rejected = env.JAVA_HOME ? `JAVA_HOME=${env.JAVA_HOME}`
    : platform === 'darwin' && existsSync(resolve(studio, 'bin/java')) ? `Android Studio JDK at ${studio} and java/javac on PATH` : 'java/javac on PATH';
  return `Android needs a JDK 17 or newer (${rejected} is unusable): set JAVA_HOME to a JDK directory${env.JAVA_HOME ? '' : ', or put java and javac on PATH'}`;
}

const JDK_CRASH_FIX = 'Set JAVA_HOME to JDK 17.0.16 or later in 17, 21.0.8 or later in 21, or JDK 24 or newer';

/** JDK-8335662 affects C1's AArch64 OSR entry. Check the JVM's architecture, including a JVM run under Rosetta. */
export function androidJdkRisk(settings) {
  const version = /^\s*java\.version\s*=\s*(\S+)/m.exec(settings)?.[1];
  const arch = /^\s*os\.arch\s*=\s*(\S+)/m.exec(settings)?.[1];
  const parts = /^(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:\.\d+)*(?:[-+][\w.+-]+)?$/.exec(version ?? '');
  if (!parts || !['aarch64', 'arm64'].includes(arch)) return null;
  const major = Number(parts[1]), interim = Number(parts[2] ?? 0), update = Number(parts[3] ?? 0);
  const fixed = major >= 24 || major === 17 && (interim > 0 || update >= 16) || major === 21 && (interim > 0 || update >= 8);
  if (major < 17 || fixed) return null;
  return `JDK ${version} on ${arch} can crash Gradle (JDK-8335662: C1 OSR entry, "Field too big for insn"). ${JDK_CRASH_FIX}`;
}

/** Inspect the JDK selected by androidJavaEnv without changing the caller's JVM options. */
export function androidJavaRisk(env = process.env, platform = process.platform) {
  const java = env.JAVA_HOME ? resolve(env.JAVA_HOME.replaceAll('"', ''), 'bin', platform === 'win32' ? 'java.exe' : 'java')
    : Bun.which(platform === 'win32' ? 'java.exe' : 'java', { PATH: env.PATH ?? '' });
  if (!java) return null;
  const result = spawnSync(java, ['-XshowSettings:properties', '-version'], { env, encoding: 'utf8', timeout: 5000 });
  return result.status === 0 ? androidJdkRisk(`${result.stderr ?? ''}\n${result.stdout ?? ''}`) : null;
}

function gradleCrashLogs(dir) {
  let files;
  try { files = readdirSync(dir).filter(file => /^hs_err_pid\d+\.log$/.test(file)); } catch { return; }
  for (const file of files) {
    const path = resolve(dir, file);
    let log;
    try { log = readFileSync(path, 'utf8'); } catch { continue; }
    if (log.includes('Field too big for insn') && /assembler_aarch64|LIR_Assembler::osr_entry/.test(log))
      console.error(`Gradle failed; ${path} matches the JVM crash JDK-8335662. It may be from an earlier run; check its date. ${JDK_CRASH_FIX}.`);
  }
}

function sdkManager(env, platform) {
  const root = resolve(androidSdk(env), 'cmdline-tools'), suffix = platform === 'win32' ? '.bat' : '';
  const versions = existsSync(root) ? readdirSync(root).filter(v => v !== 'latest').sort((a, b) => b.localeCompare(a, undefined, { numeric: true })) : [];
  return ['latest', ...versions].map(v => resolve(root, v, `bin/sdkmanager${suffix}`)).find(existsSync)
    ?? Bun.which(`sdkmanager${suffix}`, { PATH: env.PATH ?? '' }) ?? 'sdkmanager';
}

/** A command to run by hand: PowerShell on Windows, POSIX shells elsewhere. Setup never launches it. */
export function androidSdkFix(env = process.env, packages = androidSdkPackages(), platform = process.platform) {
  const windows = platform === 'win32', quoted = windows ? s => `'${String(s).replaceAll("'", "''")}'` : quote;
  return `${windows ? '& ' : ''}${[sdkManager(env, platform), `--sdk_root=${androidSdk(env)}`, ...packages.map(p => p.id)].map(quoted).join(' ')}`;
}

/** The API level an Android Hermes bundle was built for (its receipt's ANDROID_PLATFORM), or null. Its objects call
 * what bionic has from that level on; an API-30 bundle can call `pthread_cond_clockwait`. */
export function hermesApi(dir) {
  try {
    const flags = JSON.parse(readFileSync(resolve(dir, 'hermes-input-receipt.json'), 'utf8')).build?.flags ?? [];
    const level = flags.map((flag) => /^-DANDROID_PLATFORM=android-(\d+)$/.exec(flag)?.[1]).find(Boolean);
    return level ? Number(level) : null;
  } catch { return null; }
}

/** ANDROID_SERIAL, else one ready device. Wireless debugging can expose several transports for the same phone;
 * matching serials, Android IDs and one entry per transport corroborate their identity. */
export function androidDevice(env = process.env, run = spawnSync) {
  if (env.ANDROID_SERIAL) return env.ANDROID_SERIAL;
  const listed = run(adb(env), ['devices'], { encoding: 'utf8' });
  if (listed.error) throw new Error(`adb: ${listed.error.message} (install the SDK's platform-tools, or set ANDROID_HOME)`);
  const ready = listed.stdout.split('\n').map((l) => l.split('\t')).filter(([, s]) => s?.trim() === 'device').map(([id]) => id);
  if (!ready.length) throw new Error('no Android device or emulator is ready: start one (`emulator -avd <name>`), `adb connect <host:port>` one elsewhere, or attach a phone with USB debugging on');
  if (ready.length === 1) return ready[0];
  // `getprop` prints `unknown` for an unset serial and `settings get` prints `null` for a missing ID, both
  // with status 0: neither names a device, so neither can show two entries are one.
  const read = (id, args) => {
    const got = run(adb(env), ['-s', id, 'shell', ...args], { encoding: 'utf8', timeout: 5000 });
    const value = got.status === 0 ? got.stdout?.trim() : '';
    return value && value !== 'null' && value !== 'unknown' ? value : null;
  };
  const serials = ready.map(id => read(id, ['getprop', 'ro.serialno']));
  if (serials.every(serial => serial && serial === serials[0]) && !ready.some(id => id.startsWith('emulator-'))) {
    const identities = ready.map(id => read(id, ['settings', 'get', 'secure', 'android_id']));
    const serial = serials[0], addresses = ready.filter(id => /^\S+:\d+$/.test(id));
    const mdns = ready.filter(id => id.startsWith(`adb-${serial}-`) && id.endsWith('._adb-tls-connect._tcp'));
    const usb = ready.filter(id => id === serial);
    if (identities.every(identity => identity && identity === identities[0])
        && addresses.length <= 1 && mdns.length <= 1 && usb.length <= 1
        && addresses.length + mdns.length + usb.length === ready.length)
      return addresses[0] ?? usb[0];
  }
  throw new Error(`${ready.length} Android devices are ready (${ready.join(', ')}): set ANDROID_SERIAL to the one to use`);
}

const quote = (s) => `'${String(s).replace(/'/g, "'\\''")}'`;

/** Put the binary, the app's assets (and a local `EXACT_PLAN`) in a directory of this drive's own on the
 * device and return how to run it there: `spawn(args)` the process (stdio is the agent's), the device
 * path its screenshots are written to, and `pull(path)` to copy one here. HOME is the app's, kept
 * across drives so a named scratch store (`--storage`) survives, as on the desktop carriers; a run
 * directory is this drive's, so two drives of one app do not share a binary or a screenshot. Only
 * EXACT_* variables cross, with the device's own HOME, assets, native-module directory and fonts. A dev loop and
 * the app's server on this Mac are reached through `adb reverse` for the drive (`reversedPorts`). */
export function androidDeploy(app, bin, env, appServerUrl, backend) {
  const reverse = (tool, serial, vars) => reverseForDrive(tool, serial, reversedPorts(vars, appServerUrl, backend));
  if (bin.endsWith('.apk')) return readerDeploy(app, bin, env, reverse);
  if (env.EXACT_AGENT === 'live') throw new Error('android --live requires the reader APK. Set EXACT_ANDROID_BIN to an APK.');
  const serial = androidDevice(env), tool = adb(env);
  const base = `/data/local/tmp/exact/${app.id}`, home = `${base}/home`;
  const dir = `${base}/run-${process.pid}-${Date.now().toString(36)}`, exe = basename(bin);
  const run = (args, what) => {
    const r = spawnSync(tool, ['-s', serial, ...args], { encoding: 'utf8' });
    if (r.status !== 0) throw new Error(`adb ${what}: ${(r.stderr || r.stdout || r.error?.message || '').trim()}`);
  };
  // A drive removes its own run directory when its process ends (below); one a killed adb orphaned
  // goes after a day. HOME stays.
  run(['shell', `mkdir -p ${quote(home)} ${quote(dir)} && find ${quote(base)} -maxdepth 1 -name 'run-*' -mmin +1440 -exec rm -rf {} + ; true`], 'prepare');
  run(['push', bin, `${dir}/${exe}`], 'push the binary');
  run(['shell', `chmod 755 ${quote(`${dir}/${exe}`)}`], 'chmod');
  if (existsSync(resolve(app.dir, 'assets'))) run(['push', resolve(app.dir, 'assets'), `${dir}/`], 'push the assets');
  const vars = Object.fromEntries(Object.entries(env).filter(([k]) => k.startsWith('EXACT_')));
  // A local plan (`--plan`) is read on the device: copied there with the replacement Rust module the host
  // reads beside it (`rust/`, host/painted/src/delivery.rs), or the baked plan or logic would run instead.
  if (vars.EXACT_PLAN && existsSync(vars.EXACT_PLAN)) {
    const plan = resolve(vars.EXACT_PLAN), rust = resolve(dirname(plan), 'rust');
    run(['push', plan, `${dir}/${basename(plan)}`], 'push the plan');
    if (existsSync(rust)) run(['push', rust, `${dir}/`], 'push the plan\'s Rust module');
    vars.EXACT_PLAN = `${dir}/${basename(plan)}`;
  }
  pushSubstitutes(vars, dir, run);
  if (vars.EXACT_AGENT_STORED) {
    const remote = `${dir}/seed-${process.pid}.json`;
    withSeedTempFile(vars.EXACT_AGENT_STORED, (file) => run(['push', file, remote], 'push stored seed'));
    run(['shell', `chmod 600 ${quote(remote)}`], 'chmod stored seed');
    vars.EXACT_AGENT_STORED_FILE = remote;
    delete vars.EXACT_AGENT_STORED;
  }
  Object.assign(vars, { HOME: home, EXACT_ASSETS: dir, EXACT_NATIVE_LIBS: dir, EXACT_PAINTER: env.EXACT_PAINTER ?? 'cpu' });
  const assignments = Object.entries(vars).map(([k, v]) => `${k}=${quote(v)}`).join(' ');
  const shot = `${dir}/agent-shot.png`, { lease, release: releasePorts } = reverse(tool, serial, vars);
  return {
    serial, dir, shot, cleanup: releasePorts,
    spawn: (args = []) => {
      const command = `cd ${quote(dir)} && env ${assignments} ${[`./${exe}`, ...args].map(quote).join(' ')}; s=$?; cd / && rm -rf ${quote(dir)}; exit $s`;
      const child = lease.ports.length
        ? spawnCarrier(['headless', tool, serial, command, JSON.stringify(lease)], env)
        : spawn(tool, ['-s', serial, 'shell', '-T', command], { stdio: ['pipe', 'pipe', 'pipe'] });
      return child.on('close', releasePorts).on('error', releasePorts);
    },
    pull(path) {
      const r = spawnSync(tool, ['-s', serial, 'pull', shot, resolve(path)], { encoding: 'utf8' });
      if (r.status !== 0) throw new Error(`adb pull the screenshot: ${(r.stderr || r.stdout).trim()}`);
    },
  };
}

/** The app the shell's Gradle build packages: its name, its directory (where `modules/android` and `.exact/` are) and,
 * for a game, the manifest its shells were generated with (`.shells/app.json`, which has its `app` identity). */
export const gradleApp = app => [`-Papp=${app.name}`, `-PappDir=${app.dir}`,
  ...(app.manifest.game ? [`-PappManifest=${resolve(app.workspace, 'app.json')}`] : [])];

/** The app's `kind` crate's Cargo.toml, beside app.json or in the workspace generated for it (scripts/app-shells.mjs). */
export const crateManifest = (app, kind) => [resolve(app.dir, kind, 'Cargo.toml'), resolve(app.workspace, kind, 'Cargo.toml')].find(existsSync);

/** Only the selected package's runtime graph for `target` links Hermes. Other workspace members and host
 * procedural macros must not raise this binary's minimum API or require a bundle. */
export function usesHermes(app, kind, target = ANDROID_TARGET) {
  const env = cargoEnvironment();
  const options = { cwd: app.workspace, env, encoding: 'utf8', maxBuffer: 1 << 26 };
  const missingCrate = error => /--offline was specified|attempting to make an HTTP request|in the offline mode|offline mode \(via `--offline`\)/.test(error ?? '');
  let fetched = false;
  // A game's preparation resolves its lock before the package query can run. Its own fetch derives the lock of a
  // game that has captured none: `cargo fetch --locked` refuses the SDK lock such a game's shell starts from.
  try { app.prepare(false, { target, env }); }
  catch (error) {
    if (!missingCrate(error.message)) throw error;
    fetched = true;
    app.prepare(false, { target, env, fetch: true });
  }
  const args = ['tree', '-p', app.crate(kind), '--target', target, '-e', 'normal,no-proc-macro',
    '--prefix', 'none', '--format', '{p}', '--locked', '--offline'];
  let result = spawnSync('cargo', args, options);
  if (result.status !== 0 && !fetched && missingCrate(result.stderr)) {
    const download = spawnSync('cargo', ['fetch', '--locked', '--target', target], options);
    if (download.status !== 0) throw new Error(`${result.stderr}\ncargo fetch --locked --target ${target}:\n${download.stderr || download.error?.message}`);
    result = spawnSync('cargo', args, options);
  }
  if (result.status !== 0) throw new Error(`cargo tree for ${target}: ${result.stderr || result.error?.message}`);
  return /^exact-js v/m.test(result.stdout);
}

/** The Gradle project that holds the Canvas reader and the shell that packages one app with it. */
const READER = resolve(import.meta.dir, '../host/android');
/** Where one app's Gradle build writes: the shell's build (its staged library and assets, its APK), the reader's, and
 * Gradle's project cache and Kotlin's session files. An app of this checkout's keeps the shell's under
 * host/android/app/build/<name>; an app outside it builds under its own target directory. No two apps share any of it,
 * so builds of two apps at once neither mix outputs nor wait on one project's locks. */
export function apkDirs(app) {
  // A variant (LLP 1030.008 D5) builds beside the app, so switching does not rebuild the other's APK.
  const variant = app.manifest?.variant?.name, name = variant ? `${app.name}.${variant}` : app.name;
  const own = !within(resolve(READER, '../..'), app.dir), root = resolve(app.target, variant ? `android.${variant}` : 'android');
  return own ? { app: resolve(root, 'app'), canvas: resolve(root, 'canvas'), video: resolve(root, 'video'), widgets: resolve(root, 'widgets'), cache: resolve(root, 'gradle'), kotlin: resolve(root, 'kotlin') }
    : { app: resolve(READER, 'app/build', name), canvas: resolve(READER, 'canvas/build', name), video: resolve(READER, 'video/build', name), widgets: resolve(READER, 'widgets/build', name), cache: resolve(READER, '.gradle/apps', name), kotlin: resolve(READER, '.kotlin/apps', name) };
}
/** Refuses the deleted ORG_GRADLE_PROJECT_idSuffix by name: Gradle would read it as an unknown property and build the
 * plain package, which would look as if it worked. */
function refuseIdSuffix(env) {
  if (env.ORG_GRADLE_PROJECT_idSuffix !== undefined) throw new Error('ORG_GRADLE_PROJECT_idSuffix is deleted: declare a variant in app.json "variants" and build it with --variant <name> (LLP 1030.008)');
}
/** Where `build <app> --apk` writes the shell's build: the roster it generates (`extensions/`), the merged manifests
 * (`intermediates/`) and the APK (`outputs/apk/`). `app` is a name or a directory, resolved as the build resolves it. */
export const apkBuildDir = (app) => apkDirs(resolveApp(app)).app;
/** The APK `build <app> --apk` makes. */
const readerApk = (app) => resolve(apkDirs(app).app, 'outputs/apk/release/app-release.apk');
/** Distribution builds keep full R8 and release lint; development APKs only shrink. */
export const developmentApkArgs = (development, profile, bundle) => development && !ANDROID_RELEASE_PROFILES.includes(profile) && !bundle ? ['-PdevelopmentApk=1'] : [];
/** The APK's freshness record covers its libraries, separate bakes and Kotlin. Null without one. */
export function apkRecord(app, apk = readerApk(app)) {
  try { return JSON.parse(readFileSync(resolve(dirname(apk), 'exact-build.json'), 'utf8')); } catch { return null; }
}
/** The reader's own sources, which every APK compiles. */
export const READER_SOURCES = ['canvas/src', 'video/src', 'widgets/src', 'app/src', 'soundarm', '../apple/soundarm'].map((d) => resolve(READER, d));

const RELAY_CLEANED_ERROR = 70;

/** The reader carrier (LLP 1107 D1): install the APK and return what `androidDeploy` returns, with a process that
 * launches the app under a driver and relays the agent protocol's lines between its stdio and the app (`relay`).
 * The package is host.android.id (default app.id), a selected variant's (LLP 1030.008), and an APK whose record names
 * another package is refused. The app boots its own baked plan with its own assets, at the phone's size, in the phone's fonts, or a
 * drive's local `--plan`, pushed to the device and named by the launch extra `x_plan` (EXACT_PLAN, which the reader
 * reads as the Linux host does). A drive's launch URL (a test's `at`) is the launching intent's data, which the reader
 * boots at as a link's location. A drive's `--world` and `--size` do not reach it, and are refused (a test that names a
 * size is skipped, agent-test.mjs). A dev loop's `--url` does: the reader polls it (LLP 1122 D4),
 * through `adb reverse` when it is this Mac's loopback, as is the app's server a test runs here. */
function readerDeploy(app, apk, env, reverse) {
  if (env.EXACT_WORLD) throw new Error('android --reader: --world does not reach the reader, which boots the plan its APK bakes');
  // A launch URL (a test's `at "/item/7"`) is the launching intent's data, which the reader boots at as a link's
  // location (EXACT_LAUNCH_URL, LLP 1133.023 D15 item 3). `/` is where it boots anyway.
  const at = env.EXACT_LAUNCH_URL;
  if (at && at !== '/') env = { ...env, EXACT_AGENT_INTENT: `${env.EXACT_AGENT_INTENT ?? ''} -d ${quote(at)}`.trim() };
  if (env.EXACT_SIZE) throw new Error('android --reader: --size does not reach the reader, which runs at the phone\'s size; --headless takes it');
  if (env.EXACT_PLAN && (!existsSync(env.EXACT_PLAN) || URL.parse(env.EXACT_PLAN)?.protocol?.startsWith('http')))
    throw new Error('android --reader: --plan is a local plan file, which the drive pushes to the phone');
  // A dev loop's URL (`--url`, LLP 1122 D4): the reader polls it, as the Linux display does, through
  // `adb reverse` when it is this Mac's loopback; a file path is no URL a phone reads.
  const devUrl = env.EXACT_DEV_PLAN ? URL.parse(env.EXACT_DEV_PLAN) : null;
  if (env.EXACT_DEV_PLAN && !['http:', 'https:'].includes(devUrl?.protocol)) throw new Error('android --reader: a development plan is a dev loop\'s http(s) URL (--url), not a file');
  if (devUrl) env = { ...env, EXACT_DEV_PLAN: devUrl.href };
  refuseIdSuffix(env);
  const id = androidPackageId(app.manifest ?? { app }), built = apkRecord(app, apk)?.package; // as the Gradle shell names the package
  if (built && built !== id) throw new Error(`android --reader: ${apk} installs as ${built}, not ${id}: build it again (bun exact.mjs android${app.manifest?.variant ? ` --variant ${app.manifest.variant.name}` : ''})`);
  const serial = androidDevice(env), tool = adb(env);
  const dir = `/data/local/tmp/exact/${id}`, shot = `${dir}/reader-shot-${process.pid}.png`;
  const run = (args, what) => {
    const r = spawnSync(tool, ['-s', serial, ...args], { encoding: 'utf8' });
    if (r.status !== 0 || /^Failure/m.test(r.stdout)) throw new Error(adbInstallError(r.stderr || r.stdout || r.error?.message, `adb ${what}`));
  };
  // An APK the device already holds, byte for byte, is not installed again: an install is tens of seconds on an emulator.
  const local = createHash('sha256').update(readFileSync(apk)).digest('hex');
  const held = spawnSync(tool, ['-s', serial, 'shell', `p=$(pm path ${quote(id)} 2>/dev/null | head -n 1); [ -n "$p" ] && sha256sum "\${p#package:}"`], { encoding: 'utf8' }).stdout?.split(/\s/)[0];
  if (held !== local) run(['install', '-r', apk], `install ${apk}`);
  run(['shell', `mkdir -p ${quote(dir)}`], 'prepare');
  // The app reads the plan from the shell's directory, which it may enter but not list.
  if (env.EXACT_PLAN) {
    const plan = `${dir}/plan-${process.pid}.plan`;
    run(['push', env.EXACT_PLAN, plan], 'push the plan');
    run(['shell', `chmod 644 ${quote(plan)}`], 'chmod the plan');
    env = { ...env, EXACT_PLAN: plan };
  }
  const vars = readerVariables(env), fixture = pushSubstitutes(vars, dir, run);
  const { lease, release: releasePorts } = reverse(tool, serial, vars);
  const cleanup = code => {
    if (code !== 0 && code !== RELAY_CLEANED_ERROR) spawnSync(tool, ['-s', serial, 'shell', 'am', 'force-stop', id], { timeout: 5000 });
    if (fixture) spawnSync(tool, ['-s', serial, 'shell', 'rm', '-f', fixture], { timeout: 5000 });
    releasePorts();
  };
  const { EXACT_AGENT_STORED: storedSeed, ...publicVars } = vars;
  return {
    serial, dir, shot, cleanup,
    spawn: () => spawnCarrier(['relay', serial, id, JSON.stringify(publicVars), JSON.stringify(lease)],
      storedSeed ? { ...env, EXACT_ANDROID_RELAY_STORED: storedSeed } : env)
      .on('close', cleanup).on('error', releasePorts),
    pull(path) {
      const r = spawnSync(tool, ['-s', serial, 'pull', shot, resolve(path)], { encoding: 'utf8' });
      if (r.status !== 0) throw new Error(`adb pull the screenshot: ${(r.stderr || r.stdout).trim()}`);
      spawnSync(tool, ['-s', serial, 'shell', `rm -f ${quote(shot)}`]);
    },
  };
}

function pushSubstitutes(vars, dir, run) {
  if (!vars.EXACT_AGENT_SUBSTITUTES?.startsWith('@')) return;
  const path = vars.EXACT_AGENT_SUBSTITUTES.slice(1), remote = dir + '/' + basename(path);
  run(['push', path, remote], 'push package substitutes');
  run(['shell', 'chmod 644 ' + quote(remote)], 'chmod package substitutes');
  vars.EXACT_AGENT_SUBSTITUTES = '@' + remote;
  return remote;
}
/** What the reader reads of a drive's `env`, which reaches it as its `x_<name>` launch extras (`ExactActivity`'s
 * `environment`): EXACT_AGENT and every EXACT_AGENT_* (the store, the epoch, the locale, the seed, the fetch faults),
 * EXACT_STORE (`real`: the platform's stores, a conformance suite's), the auth fixture a test declares
 * (EXACT_AUTH_FIXTURE, LLP 1146 D4), a pushed plan, a dev loop's URL, and the update store's origin and directory
 * (LLP 1030.006 D7). */
export const readerVariables = (env) => Object.fromEntries(Object.entries(env).filter(([k]) =>
  k === 'EXACT_AGENT' || k.startsWith('EXACT_AGENT_') || ['EXACT_STORE', 'EXACT_AUTH_FIXTURE', 'EXACT_DEV_PLAN', 'EXACT_PLAN', 'EXACT_UPDATE_ORIGIN', 'EXACT_UPDATE_DIR'].includes(k)));

/** Host services reached by the driven app. EXACT_PLAN can also be a URL on headless Android.
 * EXACT_LAUNCH_URL is the app's route, and local plan files are pushed to the device. */
export const reversedPorts = (vars, appServerUrl, backend) => [...new Set([
  appServerUrl, backend, vars.EXACT_DEV_PLAN, /^https?:\/\//i.test(vars.EXACT_PLAN) ? vars.EXACT_PLAN : null, vars.EXACT_AUTH_FIXTURE, vars.EXACT_UPDATE_ORIGIN,
].map((v) => URL.parse(v ?? ''))
  .filter((url) => url && ['http:', 'https:', 'ws:', 'wss:'].includes(url.protocol) && /^(?:127(?:\.\d+){3}|localhost|\[::1\])$/.test(url.hostname))
  .map((url) => url.port || (['https:', 'wss:'].includes(url.protocol) ? '443' : '80')))];

// SQLite supplies a process lock on every desktop host. The ownership file stays outside its transaction
// so a rollback after SIGKILL cannot discard a claim for an adb change that already happened.
function withReverseState(lease, body) {
  const { Database } = import.meta.require('bun:sqlite');
  mkdirSync(lease.root, { recursive: true });
  const lock = new Database(resolve(lease.root, 'lock')), path = resolve(lease.root, 'owners.json');
  try {
    lock.exec('PRAGMA busy_timeout = 30000; BEGIN EXCLUSIVE');
    const state = existsSync(path) ? JSON.parse(readFileSync(path, 'utf8')) : {};
    const save = () => {
      const pending = resolve(lease.root, 'owners.pending');
      writeFileSync(pending, JSON.stringify(state)); renameSync(pending, path);
    };
    return body(state, save);
  } finally { lock.close(); }
}

const reverseOwner = () => ({ pid: process.pid, started: new Date().toISOString() });

// Finish the adb command and its ownership write even if the calling drive or its process group is killed.
function reverseCall(action, tool, serial, lease, ports = []) {
  const result = spawnSync(process.execPath, [import.meta.path, 'reverse', action, tool, serial, JSON.stringify(lease), JSON.stringify(ports)], { encoding: 'utf8', detached: true });
  if (result.status !== 0) throw new Error(`Android reverse ${action}: ${(result.stderr || result.error?.message || '').trim()}`);
  const reply = JSON.parse(result.stdout);
  if (reply.error) throw new Error(reply.error);
  return reply.value;
}

/** Where the drives of one adb server and device record who owns its reverse mappings. Drives
 * share the account's adb server whatever cache their environments name, so the record is under
 * the account's home directory, not `XDG_CACHE_HOME` or `HOME`. */
export function reverseRoot(serial) {
  const server = (process.env.ADB_SERVER_SOCKET ?? `tcp:${process.env.ANDROID_ADB_SERVER_ADDRESS ?? 'localhost'}:${process.env.ANDROID_ADB_SERVER_PORT ?? '5037'}`)
    .replace(/^tcp:(?:(?:localhost|127\.0\.0\.1|::1|\[::1\]):)?(\d+)$/, 'tcp:localhost:$1');
  const key = createHash('sha256').update(JSON.stringify([server, serial])).digest('hex');
  return resolve(userInfo().homedir, '.cache/exact/android-reverse', key);
}

// Existing mappings without an ownership record are external and are never removed by a drive.
function reverseForDrive(tool, serial, ports) {
  const lease = { root: reverseRoot(serial), token: randomUUID(), owner: reverseOwner(), ports: [] };
  if (ports.length) lease.ports = reverseCall('acquire', tool, serial, lease, ports);
  return { lease, release: () => releaseReverse(tool, serial, lease) };
}

function acquireReverse(tool, serial, lease, ports) {
  const run = (...args) => {
    const r = spawnSync(tool, ['-s', serial, 'reverse', ...args], { encoding: 'utf8' });
    if (r.status !== 0) throw new Error(`adb reverse ${args.join(' ')}: ${(r.stderr || r.stdout || r.error?.message || '').trim()}`);
    return r.stdout;
  };
  if (ports.length) {
    try {
      withReverseState(lease, (state, save) => {
        const present = new Map(run('--list').trim().split('\n').filter(Boolean).map(line => line.trim().split(/\s+/).slice(1, 3)));
        for (const port of ports.map(port => `tcp:${port}`)) {
          if (present.has(port) && present.get(port) !== port) {
            delete state[port]; save();
            throw new Error(`adb reverse: ${port} maps to ${present.get(port)}; needed ${port}`);
          }
          if (present.has(port) && !state[port]) continue;
          state[port] ??= { generation: randomUUID(), owners: {} };
          state[port].owners[lease.token] = lease.owner;
          lease.ports.push({ port, generation: state[port].generation });
          save(); // Keep the claim if this process dies after adb adds the mapping.
          if (!present.has(port)) {
            try { run('--no-rebind', port, port); }
            catch (error) {
              delete state[port].owners[lease.token];
              if (!Object.keys(state[port].owners).length) delete state[port];
              save();
              throw error;
            }
          }
        }
      });
    } catch (e) { releaseReverseState(tool, serial, lease); throw e; }
  }
  if (!claimLive(JSON.stringify(lease.owner))) releaseReverseState(tool, serial, lease);
  return lease.ports;
}

// Both the carrier and its parent can release a lease. Generations make retries harmless after replacement.
function releaseReverse(tool, serial, lease) {
  return !lease.ports.length || reverseCall('release', tool, serial, lease);
}

function releaseReverseState(tool, serial, lease) {
  if (!lease.ports.length) return true;
  return withReverseState(lease, (state, save) => {
    const owned = lease.ports.filter(({ port, generation }) => state[port]?.generation === generation && state[port].owners[lease.token]);
    if (!owned.length) return true;
    const listed = spawnSync(tool, ['-s', serial, 'reverse', '--list'], { encoding: 'utf8' });
    if (listed.status !== 0) return false;
    const present = new Map(listed.stdout.trim().split('\n').filter(Boolean).map(line => line.trim().split(/\s+/).slice(1, 3)));
    let released = true;
    for (const { port } of owned) {
      const others = Object.entries(state[port].owners).filter(([token, owner]) => token !== lease.token && claimLive(JSON.stringify(owner)));
      if (present.has(port) && present.get(port) !== port) delete state[port];
      else if (others.length) state[port].owners = Object.fromEntries(others);
      else if (!present.has(port) || spawnSync(tool, ['-s', serial, 'reverse', '--remove', port]).status === 0) delete state[port];
      else released = false;
      save();
    }
    return released;
  });
}

// Kill adb with its carrier: inherited pipes otherwise keep the parent's close event pending.
function spawnCarrier(args, env) {
  const grouped = process.platform !== 'win32';
  const child = spawn(process.execPath, [import.meta.path, ...args], { env, stdio: ['pipe', 'pipe', 'pipe', 'ipc'], detached: grouped });
  if (grouped) {
    const signalGroup = signal => {
      if (!child.pid) return false;
      try { process.kill(-child.pid, signal); return true; }
      catch (error) {
        if (error.code === 'ESRCH') return false;
        // Darwin's killpg can return EPERM while exiting processes or zombies still retain the group.
        if (process.platform === 'darwin' && error.code === 'EPERM') {
          const members = spawnSync('ps', ['-axo', 'pgid=,stat='], { encoding: 'utf8' });
          if (members.status === 0 && !members.stdout.trim().split('\n').some(line => {
            const [group, state] = line.trim().split(/\s+/);
            return Number(group) === child.pid && !state?.startsWith('Z') && !state?.includes('E');
          })) return false;
        }
        throw error;
      }
    };
    child.kill = (signal = 'SIGTERM') => {
      const sent = signalGroup(signal);
      if (sent) child.killed = true;
      return sent;
    };
    child.once('exit', () => signalGroup('SIGKILL'));
  } else windowsCarrier(child);
  return child;
}

// Reverse helpers must finish their ownership writes even when the carrier is killed.
export function windowsCarrier(child, killPid = process.kill.bind(process)) {
  const pipes = new Set(), kill = child.kill.bind(child);
  let stopping = false;
  const stopPipes = () => {
    stopping = true;
    for (const pid of pipes) {
      try { killPid(pid, 'SIGKILL'); pipes.delete(pid); }
      catch (error) {
        if (error.code === 'ESRCH') pipes.delete(pid);
        else console.error(`Android carrier cleanup: pid ${pid}: ${error.message}`);
      }
    }
  };
  child.on('message', message => {
    if (!Number.isSafeInteger(message?.adbPipe) || message.adbPipe <= 0) return;
    if (message.exited) pipes.delete(message.adbPipe); else pipes.add(message.adbPipe);
    if (stopping) stopPipes();
  });
  child.kill = (signal = 'SIGTERM') => { stopPipes(); return kill(signal); };
  child.once('exit', stopPipes);
}

function trackAdbPipe(child) {
  if (!child.pid || !process.send) return;
  process.send({ adbPipe: child.pid });
  child.once('exit', () => { if (process.connected) process.send({ adbPipe: child.pid, exited: true }); });
}

async function headless([tool, serial, command, encodedLease]) {
  const lease = JSON.parse(encodedLease);
  const child = spawn(tool, ['-s', serial, 'shell', '-T', command], { stdio: 'inherit' });
  trackAdbPipe(child);
  const code = await new Promise(resolve => { child.on('exit', code => resolve(code ?? 1)); child.on('error', () => resolve(1)); });
  process.exit(releaseReverse(tool, serial, lease) ? code : 1);
}

/** How long after an operation's answer a screenshot is taken: the reader draws what the operation painted over
 * the frames that follow, and a window of the top layer comes with its own animation. */
const SHOT_SETTLE_MS = 400;

/** Power and keyguard facts exposed by Android's dumpsys, including Android 10's policy delegate. */
export function androidScreenState(power, window) {
  const wakefulness = /\bmWakefulness=(\w+)/.exec(power)?.[1];
  if (!wakefulness) throw new Error('Android screen state: dumpsys power has no mWakefulness');
  const lines = window.split('\n'), heading = lines.findIndex(line => /^\s*KeyguardServiceDelegate\b/.test(line));
  let delegate = '';
  if (heading >= 0) {
    const indent = lines[heading].match(/^\s*/)[0].length;
    for (const line of lines.slice(heading + 1)) {
      if (line.trim() && line.match(/^\s*/)[0].length <= indent) break;
      delegate += line + '\n';
    }
  }
  const flag = (text, names) => {
    const values = [...text.matchAll(new RegExp(`\\b(?:${names})=(true|false)\\b`, 'g'))].map(match => match[1]);
    return values.length ? values.includes('true') : null;
  };
  const showing = flag(window, 'isKeyguardShowing|mShowingLockscreen') ?? flag(delegate, 'showing');
  const secure = flag(window, 'isKeyguardSecure') ?? flag(delegate, 'secure');
  return { wakefulness, showing, secure };
}

/** Permission activities in the focused window or focused app, including a window being replaced. */
export function androidPermissionPrompt(display) {
  for (const line of display.split('\n')) {
    if (!/^\s*m(?:CurrentFocus|FocusedApp)=/.test(line)) continue;
    const component = /\b([\w.]+\/[\w.]*\bGrantPermissionsActivity)\b/.exec(line)?.[1];
    if (component) return component;
  }
  return null;
}

function androidPermissionDialog(tool, serial) {
  // API 29 prints focus at service scope; later versions print it under each display.
  const focus = spawnSync(tool, ['-s', serial, 'shell', "dumpsys window | grep -E 'mCurrentFocus|mFocusedApp'"], { encoding: 'utf8', timeout: 5000, maxBuffer: 4 << 20 });
  const prompt = androidPermissionPrompt(focus.stdout ?? '');
  if (prompt) return prompt;
  if (focus.status !== 0) throw new Error(`Android focused activity: adb shell dumpsys window: ${(focus.error?.message || focus.stderr || focus.stdout || `exit ${focus.status}`).trim()}`);
  if (!/^\s*m(?:CurrentFocus|FocusedApp)=/m.test(focus.stdout)) throw new Error('Android focused activity: focus was unreadable (dumpsys window has neither mCurrentFocus nor mFocusedApp)');
  return null;
}

const screenDescription = ({ wakefulness, showing }) => `${wakefulness}, keyguard ${showing == null ? 'unknown' : showing ? 'showing' : 'hidden'}`;

async function prepareAndroidScreen(tool, serial) {
  const run = (...args) => {
    const result = spawnSync(tool, ['-s', serial, 'shell', ...args], { encoding: 'utf8', timeout: 5000, maxBuffer: 4 << 20 });
    if (result.status !== 0) throw new Error(`Android screen state: adb shell ${args.join(' ')}: ${(result.error?.message || result.stderr || result.stdout || `exit ${result.status}`).trim()}`);
    return result.stdout;
  };
  const read = () => androidScreenState(run('dumpsys', 'power'), run('dumpsys', 'window', 'policy'));
  let state = read();
  const initial = screenDescription(state);
  if (state.wakefulness !== 'Awake') run('input', 'keyevent', 'KEYCODE_WAKEUP');
  let dismissed = false;
  let deadline = Date.now() + 2000;
  for (;;) {
    if (state.showing && state.secure !== false) throw new Error(`Android ${state.secure ? 'secure lock screen' : 'lock screen (security unknown)'} is showing (${state.wakefulness}); unlock the device and run the drive again`);
    if (state.wakefulness === 'Awake' && !state.showing) {
      const final = screenDescription(state);
      return initial === final ? final : `${initial} → ${final}`;
    }
    const canDismiss = state.wakefulness === 'Awake' && state.showing && state.secure === false;
    if (Date.now() >= deadline && !(canDismiss && !dismissed)) throw new Error(`Android screen is not ready (${screenDescription(state)}); wake and unlock the device and run the drive again`);
    if (canDismiss) {
      run('wm', 'dismiss-keyguard');
      // Slow wake observations must not consume the first dismissal or its observation budget.
      if (!dismissed) { deadline = Date.now() + 2000; dismissed = true; }
    }
    await new Promise(resolve => setTimeout(resolve, 100));
    state = read();
  }
}

/** The reader carrier's process: launch the app with a driver's socket (the shell's `agent=<name>` extra), have
 * adb forward it, and carry the protocol's lines between this process's stdio and the app. Every line is the app's
 * to answer but `screenshot`, whose picture is the device's (`screencap`), tagged as the app tags a reply. The
 * app's own stderr (logcat's `exact` tag) is this process's. Ends when stdin does, and the app with it. */
async function relay([serial, id, vars, encodedLease]) {
  const tool = adb(), sh = (...args) => spawnSync(tool, ['-s', serial, ...args], { encoding: 'utf8' });
  const name = `exact-agent-${process.pid}`, lease = JSON.parse(encodedLease);
  const drops = `/data/local/tmp/exact/${id}/drops-${process.pid}`; // a drag in's files, where the app reads a plan
  let port, logs, socket, cleaned = false, released = true, buffered = '', exiting = false;
  const pendingWrites = new Set();
  let input = data => { buffered += data; }, onEnd = () => done(0);
  const cleanup = () => {
    if (cleaned) return released;
    cleaned = true;
    logs?.kill();
    sh('shell', 'rm', '-rf', drops);
    if (port && sh('forward', '--remove', `tcp:${port}`).status !== 0) released = false;
    sh('shell', 'am', 'force-stop', id);
    if (!releaseReverse(tool, serial, lease)) released = false;
    return released;
  };
  const say = (line) => {
    if (exiting) return;
    const writing = writeStream(process.stdout, `${line}\n`);
    pendingWrites.add(writing);
    writing.finally(() => { pendingWrites.delete(writing); });
  };
  const done = (code) => {
    if (exiting) return;
    exiting = true;
    let status;
    try { status = cleanup() ? (code === 0 ? 0 : RELAY_CLEANED_ERROR) : 1; }
    catch (error) { exiting = false; throw error; }
    process.stdin.pause();
    socket?.destroy();
    if (!pendingWrites.size) process.exit(status);
    Promise.all([...pendingWrites]).then(() => process.exit(status));
  };
  process.stdin.setEncoding('utf8');
  process.stdin.on('data', data => input(data));
  process.stdin.on('end', () => onEnd());
  if (process.stdin.readableEnded) return done(0);
  try {
    // EXACT_AGENT_INTENT: `am start` words the launch carries besides the drive's, for a drive that starts the app
    // as another app would (a share's `-a android.intent.action.SEND …`, LLP 1133.024 D5).
    const { EXACT_AGENT_INTENT: intent = '', EXACT_AGENT_STORED: argStored = '', ...launch } = JSON.parse(vars || '{}');
    const storedSeed = process.env.EXACT_ANDROID_RELAY_STORED || argStored;
    const extras = Object.entries(launch).flatMap(([k, v]) => ['--es', `x_${k.slice('EXACT_'.length).toLowerCase()}`, quote(v)]);
    if (storedSeed) extras.push('--es', 'x_agent_seed_wait', '1');
    console.error(`Android screen before launch: ${await prepareAndroidScreen(tool, serial)}`);
    sh('shell', 'am', 'force-stop', id);
    try {
      const permissionDialog = androidPermissionDialog(tool, serial);
      if (permissionDialog) console.error(`Android before launch: a permission dialog is up (${permissionDialog}); dismiss it on the device if it covers the app`);
    } catch (error) { console.error(error.message); }
    sh('logcat', '-c');
    // Clear only the app's task; a permission dialog in another task survives and is reported above.
    const lower = launch.EXACT_AGENT === 'live' ? '1' : '0';
    const started = sh('shell', ['am', 'start', '-W', '--activity-clear-task', '-n', `${id}/dev.exact.app.MainActivity`, '--es', 'agent', name, '--es', 'lower', lower, ...extras, intent].join(' '));
    if (started.status !== 0 || /Error/.test(started.stdout + started.stderr)) throw new Error(`am start ${id}: ${(started.stderr || started.stdout).trim()}`);
    port = Number(sh('forward', 'tcp:0', `localabstract:${name}`).stdout.trim());
    if (!port) throw new Error('adb forward gave no port');
    logs = spawn(tool, ['-s', serial, 'logcat', '-v', 'raw', 'exact:V', 'AndroidRuntime:E', '*:S'], { stdio: ['ignore', 'pipe', 'ignore'] });
    trackAdbPipe(logs);
    logs.stdout.pipe(process.stderr);
    // The app opens its socket as its activity is made; the forward connects when it is there.
    for (let tries = 0; !socket; tries++) {
      socket = await new Promise((r) => { const c = createConnection(port, '127.0.0.1', () => r(c)); c.once('error', () => r(null)); });
      if (!socket && tries > 50) throw new Error(`the reader opened no agent socket (${name}): is the APK built from a tree that has AgentDrive?`);
      if (!socket) await new Promise((r) => setTimeout(r, 100));
    }
    await relaySession({
      socket, storedSeed, drops, sh, quote, say, done, settleMs: SHOT_SETTLE_MS,
      onReady: (push, endInput) => {
        input = push;
        onEnd = endInput;
        const seed = buffered;
        buffered = '';
        return seed;
      },
    });
  } catch (error) { console.error(error.message); done(1); }
  finally { cleanup(); }
}

/** The SHA-256 of what an ELF64 file loads: its PT_LOAD segments' bytes, past the ELF header. AGP strips a
 * packaged library's debug symbols, which rewrites the header and nothing a segment holds, so this is the same
 * for the library a build staged and the one its APK holds, and differs for another build's (LLP 1159.002 D2). */
export function loadedImage(elf) {
  const headers = Number(elf.readBigUInt64LE(0x20)), size = elf.readUInt16LE(0x36), hash = createHash('sha256');
  for (let i = 0, count = elf.readUInt16LE(0x38); i < count; i++) {
    const at = headers + i * size;
    if (elf.readUInt32LE(at) !== 1) continue;
    const offset = Number(elf.readBigUInt64LE(at + 0x08));
    hash.update(elf.subarray(Math.max(offset, 64), offset + Number(elf.readBigUInt64LE(at + 0x20))));
  }
  return hash.digest('hex');
}

/** One file of a zip archive (an APK), stored or deflated, or null when the archive has none by that name. Read
 * here, with no `unzip`, so the build does the same on a Windows host. */
export function zipEntry(zip, name) {
  let end = zip.length - 22;
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end--;
  if (end < 0) return null;
  for (let at = zip.readUInt32LE(end + 16), left = zip.readUInt16LE(end + 10); left > 0 && zip.readUInt32LE(at) === 0x02014b50; left--) {
    const length = zip.readUInt16LE(at + 28);
    if (zip.toString('utf8', at + 46, at + 46 + length) === name) {
      const local = zip.readUInt32LE(at + 42), data = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
      const bytes = zip.subarray(data, data + zip.readUInt32LE(at + 20));
      return zip.readUInt16LE(at + 10) === 0 ? bytes : inflateRawSync(bytes);
    }
    at += 46 + length + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32);
  }
  return null;
}

/** Why an APK's library is not the one its build staged, or null (LLP 1159.002 D2): Gradle can keep an earlier
 * build's library in its merged intermediates and report the task up to date (QUEUE, "Gradle's file watching"). */
export function keptLibrary(staged, packaged, dirs, name = "libexactcanvas.so") {
  const made = loadedImage(staged), held = packaged ? loadedImage(packaged) : null;
  if (made === held) return null;
  return `the APK holds ${held ? `a ${name} that is not the one this build made (${held.slice(0, 12)} in the APK, ${made.slice(0, 12)} staged, by what each loads)` : `no ${name}`}. Gradle kept an earlier build's: delete ${dirs.join(' and ')} and build again`;
}

/** The smallest alignment of an ELF64 file's PT_LOAD segments (its program headers' p_align). */
export function loadAlignment(path) {
  const elf = readFileSync(path), headers = Number(elf.readBigUInt64LE(0x20)), size = elf.readUInt16LE(0x36);
  let least = Infinity;
  for (let i = 0, count = elf.readUInt16LE(0x38); i < count; i++) {
    if (elf.readUInt32LE(headers + i * size) === 1) least = Math.min(least, Number(elf.readBigUInt64LE(headers + i * size + 0x30)));
  }
  return least;
}

/** The capabilities the plan uses (LLP 1047 D2), one a line in `uses.txt`; none when the crate writes none. */
const planUses = (out) => out && existsSync(resolve(out, 'uses.txt')) ? readFileSync(resolve(out, 'uses.txt'), 'utf8').split('\n').filter(Boolean) : [];

/** How the reader's Gradle wrapper starts on `platform`. Windows cannot run the POSIX `gradlew`, and Bun starts a `.bat`
 * only through cmd.exe, which would reparse every argument: there the JDK runs the wrapper jar with the arguments
 * `gradlew` gives it, JAVA_OPTS and GRADLE_OPTS among them (JAVA_HOME's java, else the one on PATH). */
export function gradleWrapper(platform = process.platform, env = process.env, reader = READER) {
  if (platform !== 'win32') return [resolve(reader, 'gradlew')];
  // gradlew.bat drops the quotes a `set JAVA_HOME="C:\Program Files\…"` stores in the variable.
  const home = env.JAVA_HOME?.replaceAll('"', '');
  const java = home ? resolve(home, 'bin', 'java.exe') : 'java.exe';
  return [java, '-Xmx64m', '-Xms64m', ...jvmOptions(env.JAVA_OPTS, 'JAVA_OPTS'), ...jvmOptions(env.GRADLE_OPTS, 'GRADLE_OPTS'),
    '-Dorg.gradle.appname=gradlew', '-jar', resolve(reader, 'gradle/wrapper/gradle-wrapper.jar')];
}

/** A JVM options variable as java.exe sees it under gradlew.bat, which expands `%JAVA_OPTS% %GRADLE_OPTS%` unquoted onto
 * java's command line: split by the Microsoft C runtime's rules ("Parsing C command-line arguments", learn.microsoft.com).
 * Spaces and tabs separate words outside double quotes; only `"` quotes, and `""` inside quotes is one `"`; backslashes
 * are literal except before a `"`, where 2n of them are n and the quote still quotes, and 2n+1 are n and a literal `"`
 * (so `\"` is an escaped quote). An apostrophe is an ordinary character. With no cmd.exe between, `|`, `&` and `^` are
 * data too. An unmatched `"` is refused by the variable's name and the quote's position: a value can hold a password. */
export function jvmOptions(value = '', name = 'the JVM options') {
  const words = [];
  let word = null, quoted = false, opened = 0;
  for (let i = 0; i < value.length; i++) {
    const c = value[i];
    if (c === '\\') {
      let n = 0;
      while (value[i + n] === '\\') n++;
      if (value[i + n] !== '"') { word = (word ?? '') + '\\'.repeat(n); i += n - 1; }
      else if (n % 2) { word = (word ?? '') + '\\'.repeat(n >> 1) + '"'; i += n; }
      else { word = (word ?? '') + '\\'.repeat(n >> 1); i += n - 1; }
    } else if (c === '"') {
      if (quoted && value[i + 1] === '"') { word += '"'; i++; }
      else { quoted = !quoted; opened = i; word ??= ''; }
    } else if (!quoted && (c === ' ' || c === '\t')) {
      if (word !== null) words.push(word);
      word = null;
    } else word = (word ?? '') + c;
  }
  if (quoted) throw new Error(`${name} has an unmatched " at character ${opened + 1}`);
  if (word !== null) words.push(word);
  return words;
}

/** Relay Gradle's progress unchanged and add lock advice only after a dependency failure. Runs in a child Bun. */
async function gradleWithAdvice(command, args, advice) {
  const { spawn } = await import('node:child_process');
  const child = spawn(command, args, { stdio: ['inherit', 'pipe', 'pipe'] });
  let dependencyFailure = false, namedRepair = false;
  for (const [source, destination] of [[child.stdout, process.stdout], [child.stderr, process.stderr]]) {
    let tail = '';
    source.on('data', chunk => {
      destination.write(chunk);
      const text = (tail + chunk.toString('utf8')).replace(/\x1b\[[0-9;]*m/g, '');
      namedRepair ||= /Gradle lock lowers shell dependency/i.test(text);
      dependencyFailure ||= /dependency verification failed|dependency lock state|strict dependency locking/i.test(text);
      tail = text.slice(-256);
    });
  }
  const result = await new Promise(resolve => {
    child.once('error', error => { console.error(`could not start Gradle (${command}): ${error.message}`); resolve({ code: 1 }); });
    child.once('close', (code, signal) => resolve({ code, signal }));
  });
  if (result.code && dependencyFailure && !namedRepair) console.error(advice);
  if (result.signal) process.kill(process.pid, result.signal);
  else process.exitCode = result.code ?? 1;
}

/** Gradle in the reader with `args`, under `options` (its `env` names the JDK): whether it succeeded. A Gradle that
 * could not be started is said so. */
export function runGradle(args, options, platform = process.platform, { studio, run = spawnSync, lockAdvice } = {}) {
  const env = androidJavaEnv(options.env, platform, studio) ?? options.env;
  const risk = androidJavaRisk(env, platform);
  if (risk) console.error(`warning: ${risk}`);
  const [command, ...prefix] = gradleWrapper(platform, env);
  const invocation = lockAdvice ? [process.execPath, ['--no-env-file', '-e', `await (${gradleWithAdvice})(...JSON.parse(process.argv[1]))`, JSON.stringify([command, [...prefix, ...args], lockAdvice])]] : [command, [...prefix, ...args]];
  const gradle = run(...invocation, { cwd: READER, stdio: 'inherit', ...options, env });
  if (gradle.error) console.error(`could not start Gradle (${command}): ${gradle.error.message}`);
  if (gradle.status !== 0) gradleCrashLogs(options.cwd ?? READER);
  return gradle.status === 0;
}

const ANDROID_ICONS = ['icons-v3', LAYER, MASKABLE];
/** A CSS hex colour (#RGB, #RRGGBB or #RRGGBBAA) as an Android colour resource's #AARRGGBB. */
const androidColour = (css) => {
  const hex = css.length === 4 ? [...css.slice(1)].map((c) => c + c).join('') : css.slice(1);
  return `#${hex.slice(6) || 'ff'}${hex.slice(0, 6)}`.toUpperCase();
};

/** The launcher icon and TV banner from the manifest's `icons` (LLP 1163 D6), written as resources under `res`, and
 * the references to them: `icon` for `android:icon` and `android:roundIcon`, `banner` for `android:banner`, each null
 * when the manifest has none. D6 specifies the adaptive foreground and its bleed, the themed layer, the
 * legacy icon and the TV banner. Every refusal from the picker is thrown before anything is written. */
export function androidIcons(manifest, dir, res) {
  const problems = [], slot = (fields) => ({ formats: ['png'], native: true, ...fields });
  const pick = (fields) => { try { return pickIcon(manifest, dir, slot(fields)); } catch (error) { problems.push(error.message); return null; } };
  // A maskable too small for the adaptive icon leaves the icon to a square `any`, as iOS's slot does; with none it is refused.
  let adaptive = null, small = null;
  try { adaptive = pickIcon(manifest, dir, slot({ purposes: ['maskable'], px: LAYER, name: "Android's adaptive icon" })); } catch (error) { small = error.message; }
  const legacy = adaptive ? null : pick({ purposes: ['any'], px: 192, name: "Android's launcher icon" });
  if (small && !legacy) problems.unshift(small);
  const glyph = adaptive && pick({ purposes: ['monochrome'], px: LAYER, glyph: true, name: "Android's themed icon" });
  const banner = pick({ purposes: ['any'], shape: 16 / 9, px: 640, name: 'the Android TV banner' });
  if (problems.length) throw new Error(problems.join('\n'));
  const picked = [adaptive, legacy, glyph, banner], digests = picked.map((file) => file && createHash('sha256').update(readFileSync(file.path)).digest('hex'));
  // `files`: each picked file and its digest, which the build record keeps for a drive's staleness check (`apkChanges`).
  const refs = { icon: adaptive || legacy ? '@mipmap/exact_icon' : null, banner: banner ? '@drawable/exact_banner' : null,
    files: picked.flatMap((file, i) => file ? [{ file: file.path, sha256: digests[i] }] : []) };
  const override = iconBackgroundOverride(manifest), backdrop = schemeColours(manifest, 'background_color', null).light;
  const launch = adaptive && !override && backdrop ? androidColour(parseColour(backdrop, 'the light launch colour').hex) : null;
  const sources = picked.map((file, i) => file && [file.src, digests[i]]);
  const cacheKey = colour => createHash('sha256').update(JSON.stringify([ANDROID_ICONS, sources, colour])).digest('hex');
  let key = cacheKey(adaptive && override ? ['override', override] : launch), opaqueKey = adaptive && !override ? cacheKey(true) : null;
  if (existsSync(res) && existsSync(`${res}.key`)) {
    const cached = readFileSync(`${res}.key`, 'utf8');
    if (cached === key || (opaqueKey && cached === opaqueKey)) return refs;
  }
  // The key goes first and is written last, so a build that stops partway leaves no directory a later one accepts.
  for (const stale of [`${res}.key`, res]) rmSync(stale, { recursive: true, force: true });
  const write = (path, bytes) => { mkdirSync(dirname(resolve(res, path)), { recursive: true }); writeFileSync(resolve(res, path), bytes); };
  const onLayer = (art) => placeRgba(LAYER, LAYER, art, (LAYER - MASKABLE) / 2, (LAYER - MASKABLE) / 2);
  if (adaptive) {
    const image = decodePng(readFileSync(adaptive.path), { checkOpacity: true });
    const art = resize(image, MASKABLE, MASKABLE);
    const background = writeIconBackground(image, art, launch, write, override);
    if (opaqueKey && image.opaque) key = opaqueKey;
    write('drawable-nodpi/exact_icon_foreground.png', encodePng(onLayer(art)));
    if (glyph) {
      const placed = onLayer(resize(readPng(glyph.path), MASKABLE, MASKABLE)), white = new Uint8Array(LAYER * LAYER * 4).fill(255);
      for (let i = 3; i < white.length; i += 4) white[i] = placed.data[i];
      write('drawable-nodpi/exact_icon_monochrome.png', encodePng({ width: LAYER, height: LAYER, data: white }));
    }
    write('mipmap-anydpi/exact_icon.xml', ['<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">',
      `    <background android:drawable="${background}" />`, '    <foreground android:drawable="@drawable/exact_icon_foreground" />',
      ...(glyph ? ['    <monochrome android:drawable="@drawable/exact_icon_monochrome" />'] : []), '</adaptive-icon>', ''].join('\n'));
  }
  if (legacy) write('mipmap-xxxhdpi/exact_icon.png', encodePng(resize(readPng(legacy.path), 192, 192)));
  if (banner) write('drawable-xxxhdpi/exact_banner.png', encodePng(resize(readPng(banner.path), 640, 360)));
  mkdirSync(dirname(res), { recursive: true });
  writeFileSync(`${res}.key`, key);
  return refs;
}

/** Whether icons in the bars read dark over a CSS hex colour: its CIE lightness above 49, the threshold the painter's
 * `look::ink_on` takes for the ink on a fill. A translucent colour is taken as it would be over white. */
const lightColour = (css) => {
  const hex = css.length === 4 ? [...css.slice(1)].map((c) => c + c).join('') : css.slice(1);
  const alpha = hex.length === 8 ? parseInt(hex.slice(6), 16) / 255 : 1;
  const linear = (i) => {
    const c = (parseInt(hex.slice(i, i + 2), 16) / 255) * alpha + (1 - alpha);
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const y = 0.2126 * linear(0) + 0.7152 * linear(2) + 0.0722 * linear(4);
  return (y > 0.008856 ? 116 * Math.cbrt(y) - 16 : 903.3 * y) > 49;
};

/** How much smaller than it shows Android 12's starting window lays its icon drawable out: as an adaptive icon's
 * 108 dp layer, shown 192 dp wide where no icon background is set (and, on stock Android, cut to a circle that wide).
 * The documented "288 dp, fit in a 192 dp circle" drew a picture at two thirds of its width; this factor was measured
 * on an Android 16 emulator, an Android 14 phone (HyperOS, which does not cut it) and an Android 17 emulator. */
const SPLASH_ICON_SCALE = 108 / 192;

/** Generate the system starting window's day and night resources (LLP 1115.001 D3.6).
 * The starting window uses the device's night mode even when the app sets userInterfaceStyle.
 * Before API 31 the picture is centred on the window. Android 12+ scales and masks its splash icon. */
export function androidLaunch(manifest, res, dir = '.') {
  rmSync(res, { recursive: true, force: true });
  const named = schemeColours(manifest, 'background_color', null);
  const image = manifest.host?.android?.launchImage;
  if (!named.light && !named.dark && image === undefined) return { theme: null, files: [] };
  const colour = (scheme) => named[scheme] && parseColour(named[scheme], `the ${scheme} launch colour`).hex;
  const write = (path, body) => {
    mkdirSync(dirname(resolve(res, path)), { recursive: true });
    writeFileSync(resolve(res, path), typeof body === 'string' ? `<?xml version="1.0" encoding="utf-8"?>\n${body}` : body);
  };
  const values = (body) => `<resources>\n${body}</resources>\n`;
  const scheme = (css) => `    <color name="exact_launch">${androidColour(css)}</color>\n    <bool name="exact_launch_light">${lightColour(css)}</bool>\n`;
  const files = [], qualifier = { light: '', dark: '-night' };
  if (image) {
    const layers = (items) => `<layer-list xmlns:android="http://schemas.android.com/apk/res/android">\n${items}</layer-list>\n`;
    let picture;
    for (const s of ['light', 'dark']) {
      const asset = s === 'light' ? image : image.color_scheme_dark;
      if (asset) {
        const file = resolve(dir, asset.src), bytes = readFileSync(file);
        picture = decodePng(bytes);
        files.push({ file, sha256: createHash('sha256').update(bytes).digest('hex') });
        // Up to xxxhdpi's four pixels per dp, without enlarging the PNG.
        const px = Math.min(picture.width, Math.round(image.width * 4));
        write(`drawable${qualifier[s]}-nodpi/exact_launch_picture.png`, encodePng(resize(picture, px, Math.max(1, Math.round(picture.height * px / picture.width)))));
      }
      const size = (scale) => `android:width="${+(image.width * scale).toFixed(2)}dp" android:height="${+(image.width * picture.height / picture.width * scale).toFixed(2)}dp"`;
      if (asset) write(`drawable${qualifier[s]}/exact_launch_icon.xml`, layers(`    <item ${size(SPLASH_ICON_SCALE)} android:gravity="center" android:drawable="@drawable/exact_launch_picture" />\n`));
      write(`drawable${qualifier[s]}/exact_launch_window.xml`, layers(`    <item android:drawable="${colour(s) ? '@color/exact_launch' : '?android:attr/colorBackground'}" />\n` +
        `    <item ${size(1)} android:gravity="center" android:drawable="@drawable/exact_launch_picture" />\n`));
    }
  }
  const item = (name, value) => `        <item name="android:${name}">${value}</item>`;
  const theme = (splash, coloured) => ['    <style name="ExactAppLaunch" parent="ExactLaunch">',
    ...(image && !splash ? [item('windowBackground', '@drawable/exact_launch_window')] : coloured ? [item('windowBackground', '@color/exact_launch')] : []),
    ...(splash && coloured ? [item('windowSplashScreenBackground', '@color/exact_launch')] : []),
    ...(splash && image !== undefined ? [item('windowSplashScreenAnimatedIcon', image ? '@drawable/exact_launch_icon' : '@android:color/transparent')] : []),
    ...(coloured ? [item('windowLightStatusBar', '@bool/exact_launch_light'), item('windowLightNavigationBar', '@bool/exact_launch_light')] : []),
    '    </style>', ''].join('\n');
  // `values` declares the colour whichever scheme names it, since a resource only `values-night` has fails release lint
  // (MissingDefaultResource); the day style reads it only where the light scheme names one
  for (const s of ['light', 'dark']) {
    const declared = s === 'light' ? colour('light') ?? colour('dark') : colour('dark');
    write(`values${qualifier[s]}/exact_launch.xml`, values((declared ? scheme(declared) : '') + theme(false, !!colour(s))));
    write(`values${qualifier[s]}-v31/exact_launch.xml`, values(theme(true, !!colour(s))));
  }
  return { theme: '@style/ExactAppLaunch', files };
}

/** CI inputs shared by APK and App Bundle builds (LLP 1030.003 D6, D8). Refuse incomplete signing
 * before compiling; a bundle must use an upload key. Passwords stay in the environment, never command arguments. */
export function androidReleaseEnvironment(env = process.env, bundle = false) {
  const code = env.EXACT_BUILD_NUMBER ?? '1', version = env.EXACT_VERSION ?? '0.1.0';
  if (!/^[1-9]\d*$/.test(code) || Number(code) > 2100000000) throw new Error('EXACT_BUILD_NUMBER must be an integer from 1 to 2100000000 on Android');
  if (!version.trim()) throw new Error('EXACT_VERSION must not be empty');
  const keys = ['EXACT_KEYSTORE', 'EXACT_KEYSTORE_PASSWORD', 'EXACT_KEY_ALIAS', 'EXACT_KEY_PASSWORD'];
  if (bundle || keys.some(key => env[key] !== undefined)) {
    const missing = keys.filter(key => !env[key]);
    if (missing.length) throw new Error(`Android signing needs ${missing.join(', ')}; set all four upload-keystore variables`);
    if (!existsSync(resolve(env.EXACT_KEYSTORE)) || !statSync(resolve(env.EXACT_KEYSTORE)).isFile()) throw new Error('EXACT_KEYSTORE must name an existing keystore file');
  }
  return { ...env, EXACT_BUILD_NUMBER: code, EXACT_VERSION: version,
    ...(env.EXACT_KEYSTORE ? { EXACT_KEYSTORE: resolve(env.EXACT_KEYSTORE) } : {}) };
}

/** The app baked for the phone (`buildBake`), the GPU modules first, and each GPU library the bake built, at the
 * path Cargo gave it: a crate's `[lib] name` names the file, and the bake records that name for the host to open. */
export function bakeGpuLibraries(app, options, bake = buildBake) {
  const libraries = [];
  let image;
  bake(app, 'android', options.target ?? ANDROID_TARGET, { ...options, kind: 'android',
    androidPayload: options.androidPayload ? () => (image = androidBakeLibraryName(libraries.map(path => basename(path)))) : null,
    capture: receipt => options.capture?.(receipt, image, libraries),
    prepareGpu: (product) => { libraries.push(product); return product; } });
  return libraries;
}

/** Each GPU library copied into `jniLibs` under the name its bake recorded, where the host opens it, and the Gradle
 * argument that has the APK extract them and keep their symbols: the host checks each against its baked digest. */
export function stageGpuLibraries(libraries, jniLibs) {
  for (const library of libraries) copyFileSync(library, resolve(jniLibs, basename(library)));
  return libraries.length ? [`-PgpuModules=${libraries.map((library) => basename(library)).join(',')}`] : [];
}

export { soundLibraryCommand, stageSoundLibrary } from './android-abi.mjs';

/** Build the Canvas APK or App Bundle. Each GPU module must ship with the digest its ABI's bake recorded. */
export function buildApk(app, env, profile, writeLocks = false, bundle = false, abis = ['arm64-v8a'], splitBake = false) {
  env = androidReleaseEnvironment(env, bundle);
  const androidPayload = androidSeparateBake(env, profile, splitBake);
  const dirs = apkDirs(app);
  mkdirSync(dirname(dirs.app), { recursive: true });
  const release = takeLock(`${dirs.app}.apk.lock`, { waitMs: Infinity });
  try {
    const inventory = resolve(dirs.app, 'manifest-permissions.json');
    const readInventory = () => JSON.stringify(JSON.parse(readFileSync(inventory, 'utf8')));
    let permissions = '[]';
    try { permissions = readInventory(); } catch { /* Gradle regenerates a missing or interrupted cache. */ }
    // Gradle selects the release's libraries from the baked plan. If the merge changes,
    // repeat the whole build so its bindings, native payload and receipt describe one bake.
    for (const first of [true, false]) {
      const result = assembleApk(app, env, profile, writeLocks, bundle, abis, dirs, androidPayload, permissions,
        first && !!env.EXACT_UPDATE_RECEIPT, readInventory);
      if (result !== undefined) return result;
      permissions = readInventory();
    }
    throw new Error('Android manifest permissions changed again during packaging; rebuild the APK');
  } finally { release(); }
}

function assembleApk(app, env, profile, writeLocks, bundle, abis, dirs, androidPayload, names, analysis, mergedPermissions) {
  const java = androidJavaEnv(env);
  if (!java) throw new Error(androidJavaFix(env));
  env = java;
  const crate = app.crate('android');
  if (!app.manifest.game && !crateManifest(app, 'android')) throw new Error(`${app.dir} has no android/ crate, the app's library for the Canvas host: bun exact.mjs update adds one to an app that names android in app.json (apps/shelf/android is one)`);
  refuseIdSuffix(env);
  // The icon and banner first, so a refused one costs no compile.
  let icons;
  try { icons = androidIcons(app.manifest, app.dir, resolve(dirs.app, 'icons/res')); }
  catch (error) { for (const line of error.message.split('\n')) console.error(`${app.name}: ${line}`); return null; }
  const launch = androidLaunch(app.manifest, resolve(dirs.app, 'launch/res'), app.dir);
  // Home-screen widgets for the rows with a `system*` family (LLP 1126.003 D1); accessory-only rows are Apple's alone.
  const androidWidgets = systemWidgets(app.manifest);
  if (app.manifest.widgets?.length && !androidWidgets.length) console.warn(`${app.name}: app.json's widgets declare only accessory families, which Android has no counterpart for, so this APK has no widget`);
  const target = ANDROID_ABIS[abis[0]], bakeStarted = new Date().toISOString();
  const staged = resolve(dirs.app, 'rust'), out = resolve(staged, 'bake');
  rmSync(staged, { recursive: true, force: true });
  const built = triple => resolve(app.target, triple, profile, `lib${crate.replaceAll('-', '_')}.so`);
  const bakes = [], libraries = [];
  let gpuArgs = [];
  const bake = abi => {
    const triple = ANDROID_ABIS[abi], toolchain = androidToolchainEnv(env, process.platform, API, triple);
    return bakeGpuLibraries(app, {profile, target:triple, env:{...toolchain, EXACT_ANDROID_MANIFEST_PERMISSIONS:names}, androidPayload, record:false, analysis,
      capture: (receipt, image, modules) => {
        if (env.EXACT_KEYSTORE && (env.EXACT_UPDATE_TRUST === 'production' || receipt.compat.embedded?.trust === 'production')) {
          assertAndroidReleaseReceipt(receipt.compat, analysis);
        }
        bakes.push(receipt);
        // Snapshot the inputs to Gradle while buildBake still owns the Cargo products.
        const jniLibs = resolve(staged, 'jniLibs', abi), canvas = resolve(jniLibs, 'libexactcanvas.so');
        mkdirSync(jniLibs, {recursive:true});
        copyFileSync(built(triple), canvas);
        const args = stageGpuLibraries(modules, jniLibs);
        if (triple === target) {
          gpuArgs = args;
          mkdirSync(out, {recursive:true});
          for (const file of ['artifacts.json', 'compat.json', 'uses.txt', 'permissions.txt', 'app.module.json', 'app.sources.json']) {
            const path = resolve(receipt.androidOut, file);
            if (existsSync(path)) copyFileSync(path, resolve(out, file));
          }
        }
        const sound = stageOptionalSoundLibrary(receipt, jniLibs, toolchain, triple);
        const payload = receipt.linkedPlan ? [stageAndroidBake(receipt.linkedPlan, jniLibs, toolchain, triple, androidWidgets, image, receipt.compat)] : [];
        for (const library of [canvas, ...modules.map(path => resolve(jniLibs, basename(path))), ...sound, ...payload]) {
          if (loadAlignment(library) < 16384) throw new Error(`${abi}/${basename(library)} is not 16 KB aligned; add "${ANDROID_PAGE_SIZE}" to [target.${triple}] rustflags in the app's Cargo configuration`);
          libraries.push({ abi, library });
        }
      }});
  };
  let gpu;
  try { gpu = bake(abis[0]); }
  catch (error) { console.error(error.message); return null; }
  const extensions = JSON.parse(readFileSync(resolve(out, 'artifacts.json'), 'utf8')).extensions;
  const bound = androidImplementations(app.dir, extensions);
  const maven = mavenCoordinates(app, bound), repos = mavenRepositories(app, bound, maven);
  if (!writeLocks && !mavenLocksPresent(app, maven)) return null;
  const compat = JSON.parse(readFileSync(resolve(out, 'compat.json'), 'utf8')), development = compat.embedded?.trust !== 'production';
  let config; const release = ANDROID_RELEASE_PROFILES.includes(profile) || !development;
  try { config = packageConfigs(app.dir, 'android', { extensions, release, development, env, warn: (m) => console.warn(`${app.name}: ${m}`) }); configMetaData(config); } catch (error) { console.error(`${app.name}: ${error.message}`); return null; }
  // Firebase's options for an app that pushes (LLP 1133.004.000 D6). The file beside app.json needs no configuration
  // line, so the refusal is the push implementation's own rather than a `required` key's.
  let firebase = null;
  if (bound.some((b) => b.extension === 'push')) {
    const id = androidPackageId(app.manifest);
    firebase = googleServices(app.dir, id, config.find((c) => c.extension === 'push')?.values.googleServices);
    const missing = `google-services.json from Firebase with a client whose package_name is ${id}, beside app.json or at the path app.json "packages": {"@exact/push": {"android": {"googleServices": "<path>"}}} names`;
    if (!firebase && release) { console.error(`${app.name}: push-google-services-missing: a release build that pushes needs a ${missing}`); return null; }
    if (!firebase) console.warn(`${app.name}: push is unavailable in this development build, which finds no ${missing} (a release build refuses it)`);
  }
  try { for (const abi of abis.slice(1)) bake(abi); }
  catch (error) { console.error(error.message); return null; }
  const started = new Date().toISOString(), uses = planUses(out);
  const kotlinRoots = [...READER_SOURCES, resolve(app.dir, 'modules/android')];
  const kotlin = {paths:kotlinRoots, missing:kotlinRoots.filter(path => !existsSync(path)), watchedDirectories:packageDirectories(kotlinRoots), products:[]};
  packageStaticTrees(app.dir, resolve(staged, 'assets/app'), ['assets']);
  // The modules' shader text (LLP 1030 D8), which the host registers from `shaders/` under the asset root.
  if (gpu.length) copyShaders(app, resolve(staged, 'assets/app/shaders'));
  // The library's baked identity is the one the APK installs under, as `assertAppleIdentity` holds an Apple build to it
  // (LLP 1030.008 D2): the JavaScript and the Rust readers resolved the same variant.
  if (compat.inputs?.app !== app.id) { console.error(`${app.name}: the library's baked app id is ${compat.inputs?.app}, not ${app.id}: build it again`); return null; }
  const librariesArgs = androidLibraryArgs(app, bound, uses, env, development && !maven.length);
  // The token names its hatches read (LLP 1121 D12), beside them in the build.
  if (existsSync(resolve(app.dir, 'modules/android'))) writeFormaNames(app, 'kotlin');
  const graph = mavenGraph(app, writeLocks, maven, env, repos);
  let assembled;
  try {
    // Without file watching Gradle reads its inputs to decide what is up to date; a watcher that missed an edit
    // shipped the reader's old classes once (LLP 1159.002 D1). A daemon started in the locks' own Gradle home would
    // outlive the home.
    const gradle = tasks => runGradle(['--no-watch-fs', ...(env.CI || graph.env.GRADLE_USER_HOME ? ['--no-daemon'] : []), ...tasks, ...gradleApp(app),
      `-Pabis=${abis.join(',')}`, `-PexactDevelopment=${development ? '1' : '0'}`, `-PapplicationId=${androidPackageId(app.manifest)}`, `-PappName=${app.displayName}`,
      `-PappBuildDir=${dirs.app}`, `-PcanvasBuildDir=${dirs.canvas}`, `-PvideoBuildDir=${dirs.video}`, `-PndkPath=${env.ANDROID_NDK_HOME}`, '--project-cache-dir', dirs.cache, `-Pkotlin.project.persistent.dir=${dirs.kotlin}`,
      ...developmentApkArgs(development, profile, bundle), ...gpuArgs, ...(icons.icon ? [`-PappIcon=${icons.icon}`] : []), ...(icons.banner ? [`-PappBanner=${icons.banner}`] : []), ...(launch.theme ? [`-PappTheme=${launch.theme}`] : []), `-PwidgetsBuildDir=${dirs.widgets}`, ...librariesArgs, ...extensionArgs(app, out, config, bound, firebase, development), ...graph.args], { env: { ...env, ANDROID_HOME: androidSdk(env), ...graph.env } }, process.platform, { lockAdvice: maven.length && !writeLocks ? `${app.name}: Gradle locks or verification metadata do not match its dependencies; for an intended graph change, run ${androidLockCommand(app)}, then review and commit gradle.lockfile and gradle-verification.xml` : null });
    assembled = assembleWithManifestPermissions(gradle, bundle ? ':app:bundleRelease' : ':app:assembleRelease', { names, mergedPermissions, bakes, analysis });
    if (assembled === undefined) return undefined;
    if (assembled) graph.kept();
  } finally {
    graph.done();
  }
  if (!assembled) return null;
  const apk = bundle ? resolve(dirs.app, 'outputs/bundle/release/app-release.aab') : readerApk(app);
  const packaged = readFileSync(apk);
  for (const { abi, library } of libraries) {
    const name = basename(library), kept = keptLibrary(readFileSync(library), zipEntry(packaged, `${bundle ? 'base/' : ''}lib/${abi}/${name}`), [dirs.app, dirs.canvas], name);
    if (kept) { console.error(`exact android ${abi}: ${kept}`); return null; }
  }
  writeFileSync(resolve(dirname(apk), 'exact-build.json'), JSON.stringify({ started, package: androidPackageId(app.manifest), abis, libraries: abis.map(abi => built(ANDROID_ABIS[abi])), workspace: app.workspace ?? app.dir,
    bakeStarted, bakes: [kotlin, ...bakes.flatMap(receipt => receipt.linkedInputs ?
      [{ ...receipt.linkedInputs, products: receipt.products.filter(({path}) => receipt.linkedInputs.paths.includes(path)) }] : [])],
    sources: [...icons.files, ...launch.files] }) + '\n');
  // What its bake inlined of each setting (LLP 1153 D4), bound to the APK, for a drive to compare with their sources.
  recordBuiltSettings(apk, app, out);
  for (const receipt of bakes) {
    const path = resolve(bakeOutput(app, env), `android-${receipt.compat.target}.build.json`);
    writeFileSync(`${path}.${process.pid}.tmp`, JSON.stringify(receipt) + '\n');
    renameSync(`${path}.${process.pid}.tmp`, path);
  }
  return apk;
}

/** Where to run the lock-writing command, through the app's launcher or this repository. */
export function androidLockCommand(app) {
  if (existsSync(resolve(app.dir, 'exact.mjs'))) return `in ${quote(app.dir)}: ${APP_ANDROID_LOCK_COMMAND}`;
  // The name alone finds only `apps/<name>`; any other directory is named in EXACT_APP_DIR, said in words
  // because a shell and PowerShell assign a variable differently.
  const root = resolve(READER, '../..'), named = resolve(app.dir) === resolve(root, 'apps', app.name);
  return `in ${quote(root)}: bun scripts/agent-android.mjs build ${quote(app.name)} --apk --write-locks${named ? '' : `, with EXACT_APP_DIR set to ${quote(app.dir)}`}`;
}

/** App Kotlin and bound packages share one locked graph (LLP 1133.008 D8 item 5). */
export function mavenCoordinates(app, bound) {
  const declarations = [
    { source: `${resolve(app.dir, 'app.json')} host.android.maven`, values: app.manifest?.host?.android?.maven },
    ...bound.map(b => ({ source: `${b.mavenSource} maven`, values: b.maven })),
    ...(carAppService(bound) ? [{ source: 'carAppService', values: ['androidx.car.app:app:1.7.0'] }] : []),
  ];
  const versions = new Map();
  for (const { source, values } of declarations) {
    const problems = mavenProblems(values, source);
    if (problems.length) throw new Error(problems.join('\n'));
    for (const coordinate of values ?? []) {
      const artifact = coordinate.split(':').slice(0, 2).join(':'), previous = versions.get(artifact);
      if (previous && previous.coordinate !== coordinate) {
        throw new Error(`Maven version conflict: ${previous.source} names ${previous.coordinate}; ${source} names ${coordinate}. Use one version of ${artifact}.`);
      }
      versions.set(artifact, { coordinate, source });
    }
  }
  return [...versions.values()].map(v => v.coordinate).sort();
}

export function mavenLocksPresent(app, maven) {
  if (!maven.length || ['gradle.lockfile', 'gradle-verification.xml'].every(file => existsSync(resolve(app.dir, file)))) return true;
  console.error(`${app.name}: its modules or own Kotlin name Maven libraries (${maven.join(', ')}); before compiling, write gradle.lockfile and gradle-verification.xml by running ${androidLockCommand(app)}, and keep them with the app`);
  return false;
}

/** Gradle reads verification metadata only from its root project. A build or a lock report holds that
 * location until Gradle exits. The writer resolves cold so a fresh build can verify every download. */
export function mavenGraph(app, writeLocks, maven, env, repos = [], reader = READER) {
  const placed = resolve(reader, 'gradle/verification-metadata.xml');
  if (!maven.length) return { args: [], env: {}, kept() {}, done() {} };
  if (writeLocks && repos.length) console.error(mavenRepositoryProvenance(repos));
  const lock = resolve(app.dir, 'gradle.lockfile'), checksums = resolve(app.dir, 'gradle-verification.xml');
  mkdirSync(resolve(reader, '.gradle'), { recursive: true });
  const release = takeLock(resolve(reader, '.gradle/verification.lock'), { waitMs: Infinity });
  let home;
  const done = () => {
    try { rmSync(placed, { force: true }); if (home) rmSync(home, { recursive: true, force: true }); }
    finally { release(); }
  };
  try {
    rmSync(placed, { force: true });
    if (existsSync(checksums)) copyFileSync(checksums, placed);
    home = writeLocks ? coldGradleHome(env) : null;
  } catch (error) { done(); throw error; }
  return {
    args: [`-Pmaven=${maven.join(',')}`, ...(repos.length ? [`-PmavenRepositories=${JSON.stringify(repos)}`] : []), `-PmavenLock=${lock}`, `-PandroidLockCommand=${androidLockCommand(app)}`, ...(writeLocks ? ['--write-locks', '--write-verification-metadata', 'sha256'] : ['--dependency-verification=strict'])],
    env: home ? { GRADLE_USER_HOME: home } : {},
    kept() { if (writeLocks && existsSync(placed)) writeFileSync(checksums, readFileSync(placed, 'utf8').replaceAll('\r\n', '\n')); },
    done,
  };
}

/** A new Gradle user home for writing the locks, with nothing resolved in it, as a fresh machine's is. Gradle writes a
 * checksum for each file it fetches, and from a warm cache it fetches fewer than a fresh machine's strict build
 * verifies (a BOM's `.module` beside its `.pom`, another version's parent POM), so checksums written warm fail there.
 * It keeps what is configuration or the tool, never a dependency: the home's `gradle.properties` and init scripts
 * (`init.gradle`, `init.gradle.kts`, `init.d`: proxies, mirrors, credentials, JVM options) copied, and the wrapper's
 * distributions linked, so Gradle is not downloaded again. The caller removes it. */
export function coldGradleHome(env = process.env) {
  const warm = env.GRADLE_USER_HOME || resolve(homedir(), '.gradle');
  const home = mkdtempSync(resolve(tmpdir(), 'exact-gradle-locks-'));
  for (const kept of ['gradle.properties', 'init.gradle', 'init.gradle.kts', 'init.d']) {
    if (existsSync(resolve(warm, kept))) cpSync(resolve(warm, kept), resolve(home, kept), { recursive: true });
  }
  mkdirSync(resolve(warm, 'wrapper/dists'), { recursive: true });
  mkdirSync(resolve(home, 'wrapper'));
  // A junction on Windows, which needs no privilege to make.
  symlinkSync(resolve(warm, 'wrapper/dists'), resolve(home, 'wrapper/dists'), 'junction');
  return home;
}

/** What the modules the app uses add to the APK (LLP 1133.001 D4, D5; LLP 1133.002 D6): each bound implementation's
 * Kotlin with the roster that names them (`exact.app.ExactExtensions`, written here, never committed) and each one's
 * configuration (`config`, `packageConfigs`', which `ExtensionContext.config` reads), and the permissions the app's
 * grant lines derive (the bake's `reach.android`) with those its names derive, and the components its packages'
 * manifest fragments declare with the meta-data the configuration fills, as Gradle properties. */
export function extensionArgs(app, out, config, bound, firebase, development) {
  const generated = resolve(apkDirs(app).app, 'extensions');
  rmSync(generated, { recursive: true, force: true });
  let permissions = [], services = {}, features = [], callbacks = [], reach = null;
  try {
    reach = JSON.parse(readFileSync(resolve(out, 'compat.json'), 'utf8')).reach;
    permissions = reach?.android ?? [];
    callbacks = reach?.auth?.callbacks ?? [];
    // The reader's foreground services the lines declare, with their purposes' text (LLP 1133.033 D2).
    services = reach?.androidServices ?? {};
    // Hardware the lines use where it is present, never required (LLP 1133.037 D17: USB host mode).
    features = reach?.androidFeatures ?? [];
  } catch { /* no bake output: none */ }
  // And what the module names the app calls derive beside their lines (`android_entry`'s `permissions.txt`, LLP 1133.018 D11).
  try { permissions = [...new Set([...permissions, ...readFileSync(resolve(out, 'permissions.txt'), 'utf8').split('\n').filter(Boolean)])].sort(); } catch { /* none */ }
  // Install-time permissions declared by the app and its packages (LLP 1133.030 D9).
  // A live activity's notification asks to be promoted (Android 16's Live Updates, LLP 1126 D13): a normal
  // permission, which the person can still turn off in Settings.
  const promoted = reach?.androidActivities?.length ? ['android.permission.POST_PROMOTED_NOTIFICATIONS'] : [];
  const declared = fragmentPermissions(bound, app.manifest?.host?.android?.permissions, app.dir);
  permissions = [...new Set([...permissions, ...declared, ...promoted])].sort();
  const car = carAppService(bound), carOwner = car && bound.find(b => b.manifest?.carAppService === car);
  if (bound.length) {
    mkdirSync(resolve(generated, 'exact/app'), { recursive: true });
    writeFileSync(resolve(generated, 'exact/app/ExactExtensions.kt'), ['// Written by scripts/agent-android.mjs (LLP 1133.001 D5); never edited.', 'package exact.app', '',
      'class ExactExtensions : dev.exact.canvas.ExtensionRoster {',
      '    override val extensions: Map<String, (dev.exact.canvas.ExtensionContext) -> dev.exact.canvas.ExactExtension> = mapOf(',
      ...extensionFactories(bound), '    )',
      // Each view a package serves, by the extension that makes it (LLP 1133.001 D1).
      `    override val views: Map<String, String> = mapOf(${bound.flatMap((b) => (b.views ?? []).map((tag) => `${JSON.stringify(tag)} to ${JSON.stringify(b.extension)}`)).join(', ')})`,
      // The extensions made after the reader's first frame, not at their first call (LLP 1133.015 D16 item 1).
      `    override val startAtLoad: List<String> = listOf(${bound.filter((b) => b.start).map((b) => JSON.stringify(b.extension)).join(', ')})`,
      // Each extension's configuration as JSON (LLP 1133.021 §9 item 7).
      `    override val config: Map<String, String> = mapOf(${config.filter((c) => bound.some((b) => b.extension === c.extension) && Object.keys(c.values).length).map((c) => `${JSON.stringify(c.extension)} to ${sourceString(JSON.stringify(c.values), 'kotlin')}`).join(', ')})`,
      '}', ...mlKitInitializer(bound), ''].join('\n'));
  }
  // The app’s and packages’ queries and the packages’ components, under the allow-list (LLP 1133.030 D9), with
  // the app's privacy policy for an activity that shows it (LLP 1133.026 D4), and the vendor meta-data the packages'
  // configuration fills (`configMetaData`).
  // The notification channels, strings, sounds and small icon (LLP 1133.004.000 D1, D3), and Firebase's options for
  // an app that pushes (D6), for an app that grants notifications, with the receiver that makes the channels again
  // when the app is updated.
  const notify = androidNotificationResources(app.manifest, app.dir, resolve(apkDirs(app).app, 'notify/res'), { channels: reach?.androidChannels, locales: reach?.locales, base: reach?.base, firebase, activities: reach?.androidActivities });
  if (notify && !notify.icon) console.warn(`${app.name}: app.json's icons have no "monochrome" one, so its notifications show the platform's generic glyph in the status bar; add a white glyph on a transparent background with "purpose": "monochrome"`);
  // The share target's and the protocol handlers' filters on the app's activity (LLP 1133.024 D5, LLP 1038 D8), inside
  // the same `<application>`. A production build is Android's distribution: it registers `distribution_only` handlers.
  // The App Links `handle_links` claims (LLP 1038 D8), its https auth callbacks excluded.
  const links = androidLinkFilters(app.manifest, callbacks);
  for (const note of androidLinkNotes(app.manifest, links, { callbacks, signsIn: !!reach?.auth?.sessions || callbacks.some((c) => c.startsWith('https:')) })) console.warn(`${app.name}: ${note}`);
  const fragment = withAuthCallbacks(withAppLinks(withProtocolHandlers(withMetaData(manifestFragment(bound, { appQueries: app.manifest?.host?.android?.queries, appRemoveProviders: app.manifest?.host?.android?.removeProviders, appCallbacks: app.manifest?.host?.android?.callbacks, applicationId: androidPackageId(app.manifest ?? { app }), privacyPolicy: app.manifest?.privacy_policy ?? null }), [...configMetaData(config), ...(androidShareActivity(app.manifest?.share_target) ?? []), ...(notify ? CHANNELS_RECEIVER : [])]), app.manifest, !development), links), callbacks), fragmentFile = resolve(apkDirs(app).app, 'manifest-fragment.xml');
  rmSync(fragmentFile, { force: true });
  if (fragment) { mkdirSync(dirname(fragmentFile), { recursive: true }); writeFileSync(fragmentFile, fragment); }
  return [...(bound.length ? [`-PextensionDirs=${[...bound.flatMap((b) => b.dirs), generated].join(',')}`] : []), ...(permissions.length ? [`-Ppermissions=${permissions.join(',')}`] : []),
    ...(car ? [`-PcarSourceDirs=${carOwner.dirs.join(',')}`, `-PcarMapTemplates=${declared.includes('androidx.car.app.MAP_TEMPLATES') ? 1 : 0}`, `-PcarDeclaration=${carOwner.mavenSource}`] : []), ...(fragment ? [`-PmanifestFragment=${fragmentFile}`] : []), ...(Object.keys(services).length ? [`-PforegroundServices=${JSON.stringify(services)}`] : []),
    ...(features.length ? [`-PandroidFeatures=${features.join(',')}`] : []), ...backupExcludeArgs(bound, app.manifest?.host?.android?.backupExclude, apkDirs(app).app), ...androidLocaleFilterArgs(app.manifest, reach)];
}

/** The `am start` arguments that launch the app `id`, following the dev loop at `url` when there is one (LLP 1122 D4):
 * `-S` stops a running reader first, since it reads its launch extras once per process. */
export const launchArgs = (id, url = null) =>
  ['shell', 'am', 'start', '-W', ...(url ? ['-S'] : []), '-n', `${id}/dev.exact.app.${url ? 'DevLoop' : 'MainActivity'}`, ...(url ? ['--es', 'x_dev_plan', url] : [])];

/** `--install` (`--run`: and launch it): the APK onto the device `androidDevice` names. With none ready the build
 * stands and says how to install it; several entries must be one phone’s transports or name ANDROID_SERIAL. `url`
 * (`--url`) is a dev loop the launched app follows; a loop on this Mac's loopback is reversed onto the device, and the
 * mapping stays after this command, as the app keeps polling the loop. The exit code. */
function installApk(app, apk, { run = false, url = null, built = 0, installed: onInstalled = () => {} } = {}) {
  let serial;
  try { serial = androidDevice(); } catch (error) {
    if (/^no Android device/.test(error.message)) { console.error(`built in ${(built / 1000).toFixed(1)} s; not installed: ${error.message}`); return run ? 1 : 0; }
    console.error(error.message);
    return 1;
  }
  const id = androidPackageId(app.manifest ?? { app }), started = Date.now();
  const installed = spawnSync(adb(), ['-s', serial, 'install', '-r', apk], { encoding: 'utf8' });
  if (installed.status !== 0 || /^Failure/m.test(installed.stdout)) { console.error(adbInstallError(installed.stderr || installed.stdout)); return 1; }
  console.error(`built in ${(built / 1000).toFixed(1)} s, installed on ${serial} as ${id} in ${((Date.now() - started) / 1000).toFixed(1)} s`);
  onInstalled(serial);
  if (!run) return 0;
  for (const port of url ? reversedPorts({ EXACT_DEV_PLAN: url }) : []) {
    const reversed = spawnSync(adb(), ['-s', serial, 'reverse', `tcp:${port}`, `tcp:${port}`], { encoding: 'utf8' });
    if (reversed.status !== 0) { console.error(`adb reverse tcp:${port}: ${(reversed.stderr || reversed.stdout).trim()}`); return 1; }
    console.error(`${serial} reaches this Mac's port ${port} (adb reverse; adb reverse --remove tcp:${port} drops it)`);
  }
  let launched;
  for (let attempt = 0; attempt < 3; attempt++) {
    launched = spawnSync(adb(), ['-s', serial, ...launchArgs(id, url)], { encoding: 'utf8' });
    // After a reinstall the launcher can start the app again between `-S`'s stop and this start, which then reaches
    // that process as a new intent, whose extras it no longer reads: stop it and start again.
    if (!url || !/delivered to currently running top-most instance/.test(launched.stdout)) break;
  }
  if (launched.status !== 0 || /Error/.test(launched.stdout + launched.stderr)) { console.error(`am start: ${(launched.stderr || launched.stdout).trim()}`); return 1; }
  if (url) console.error(`${id} follows ${url}: a Contract or app.ts save reloads it with its state; a native change needs a new APK`);
  return 0;
}

/** `verify android`'s build (scripts/verify.mjs): the APK, built when it is missing or older than its sources, as a
 * drive would refuse it. Null when fresh, else what the build said (its last lines when it failed). */
export async function apkBuildFirst(app) {
  const { apkChanges } = await import('./agent-stdio.mjs'), { bakedSettingChanges } = await import('./agent-launch.mjs'), apk = readerApk(app);
  const why = !existsSync(apk) ? 'no APK yet' : apkChanges(app, apk).length ? 'the APK is older than its sources'
    : bakedSettingChanges(apk, app).length ? 'a setting changed since the APK was built'
      : (apkRecord(app, apk)?.package ?? androidPackageId(app.manifest)) !== androidPackageId(app.manifest) ? 'the APK installs as another package' : null;
  if (!why) return null;
  const abis = apkRecord(app, apk)?.abis ?? ['arm64-v8a'];
  console.error(`building the APK (${why}): bun exact.mjs android --abis ${abis.join(',')}`);
  const started = Date.now(), r = spawnSync(process.execPath, [import.meta.path, 'build', app.dir, '--apk', '--abis', abis.join(',')], { encoding: 'utf8', maxBuffer: 256 << 20 });
  const lines = `${r.stdout ?? ''}${r.stderr ?? ''}`.split('\n').filter((l) => l.trim());
  return { ms: Date.now() - started, code: r.status ?? 1, said: r.status ? lines.slice(-20) : [`built the APK in ${((Date.now() - started) / 1000).toFixed(1)} s`], warnings: [] };
}

/** `verify android`'s look at a screen: the host has no `check` observation yet, so each scheme's screen is captured,
 * `unchecked`, as Windows' is (the device's pixels, shrunk to a pixel a point as check keeps an iOS capture). */
export async function androidCaptures(s, { screen, shot, failed }) {
  const [{ decodePng, encodePng, shrink }, { tmpdir }] = await Promise.all([import('./png.mjs'), import('node:os')]);
  const seen = (await s.layout().catch(() => null))?.viewport ?? {}, vp = { w: Math.round(seen.w), h: Math.round(seen.h) }, runs = [];
  for (const scheme of ['light', 'dark']) {
    await s.prefer({ 'prefers-color-scheme': scheme });
    await s.clock('settle');
    const path = shot?.(vp, scheme) ?? resolve(tmpdir(), `exact-verify-${process.pid}-${scheme}.png`);
    await s.carrier.screenshot(path);
    const png = decodePng(readFileSync(path)), scale = vp.w ? png.width / vp.w : 1;
    if (scale > 1) writeFileSync(path, encodePng(shrink(png, Math.round(png.width / scale), Math.round(png.height / scale))));
    runs.push({ screen, size: [vp.w, vp.h], scheme, asked: scheme, unchecked: true, ...(shot?.(vp, scheme) ? { shot: path } : {}), findings: [], accepted: [], lines: failed, hidden: 0, advice: [] });
  }
  await s.prefer({ 'prefers-color-scheme': 'light' });
  return runs;
}

if (import.meta.main && process.argv[2] === 'reverse') {
  const [action, tool, serial, encodedLease, ports] = process.argv.slice(3), lease = JSON.parse(encodedLease);
  try {
    const value = action === 'acquire' ? acquireReverse(tool, serial, lease, JSON.parse(ports)) : releaseReverseState(tool, serial, lease);
    console.log(JSON.stringify({ value }));
  } catch (error) { console.log(JSON.stringify({ error: error.message })); }
} else if (import.meta.main && process.argv[2] === 'headless') {
  await headless(process.argv.slice(3)).catch((e) => { console.error(e.message); process.exit(1); });
} else if (import.meta.main && process.argv[2] === 'relay') {
  // The reader carrier's own process (`readerDeploy`): not a verb a person runs.
  await relay(process.argv.slice(3)).catch((e) => { console.error(e.message); process.exit(1); });
} else if (import.meta.main) {
  const args = guardFlags('android', process.argv.slice(2));
  const [verb, name] = args.filter((arg) => !arg.startsWith('--'));
  if (verb !== 'build' || !name) {
    console.error('usage: bun scripts/agent-android.mjs build <app> [--apk [--install | --run]] [--headless]   (then: bun scripts/agent.mjs android [--reader] --app <app> …; --apk: the app on the Canvas reader, host/android/README.md; --headless: the Linux host for Android, never the APK)');
    process.exit(2);
  }
  // `--headless` wins: an app's `bun exact.mjs android --headless` asks for the Linux host its verb's `--apk` would replace.
  const bundle = args.includes('--bundle');
  if (bundle && (args.includes('--headless') || args.includes('--run'))) throw new Error('--bundle takes neither --headless nor --run');
  if (args.includes('--no-install') && args.includes('--run')) throw new Error('--no-install takes no --run');
  const url = args.includes('--url') ? args[args.indexOf('--url') + 1] : null;
  if (url !== null && (!args.includes('--run') || args.includes('--headless'))) throw new Error('--url is the dev loop the launched APK follows: it goes with --run, not --headless');
  if (url !== null && !['http:', 'https:'].includes(URL.parse(url ?? '')?.protocol)) throw new Error(`--url takes a dev loop's http(s) URL (bun exact.mjs web prints it), not ${url}`);
  if (bundle) process.env.EXACT_UPDATE_TRUST = 'production';
  const apkWanted = (bundle || args.includes('--apk')) && !args.includes('--headless');
  if (args.includes('--split-bake') && !apkWanted) throw new Error('--split-bake needs an APK or App Bundle release build');
  if (args.includes('--abis') && !apkWanted) throw new Error('--abis takes an APK or bundle build, not --headless');
  if (args.includes('--optimize') && !apkWanted) throw new Error('--optimize takes an APK or bundle build, not --headless');
  const abis = androidAbis(args.includes('--abis') ? args[args.indexOf('--abis') + 1] : undefined);
  const targets = abis.map(abi => ANDROID_ABIS[abi]);
  // Check the pinned toolchain's targets; without rustup, Cargo reports a missing target itself.
  const rustup = spawnSync('rustup', ['target', 'list', '--installed', '--toolchain', PINNED_RUST], { encoding: 'utf8' });
  for (const target of targets) if (rustup.status === 0 && !rustup.stdout.split('\n').includes(target)) {
    console.error(`the pinned toolchain ${PINNED_RUST} has no ${target} target: rustup target add ${target} --toolchain ${PINNED_RUST}`);
    process.exit(1);
  }
  const app = resolveApp(name);
  // A headless build makes the app's Linux host for the phone: an app with none is refused before anything compiles.
  let hostBin;
  if (!apkWanted) try { hostBin = linuxBin(app); } catch (error) { console.error(error.message); process.exit(1); }
  // A TypeScript app's library links the Android Hermes bundle: said before minutes of compiling, not at the link.
  const typescript = new Map(targets.map(target => [target, usesHermes(app, apkWanted ? 'android' : 'linux', target)]));
  for (const [target, needed] of typescript) if (needed && !androidHermesDir(process.env, undefined, target)) {
    let fix;
    try { fix = hermesBundle(target).fix; }
    catch (error) {
      if (error.message !== `hermes-lean-sys has no pinned bundle for ${target}`) throw error;
      fix = `set HERMES_LEAN_SYS_DIR_${target.replaceAll('-', '_')} to a validated bundle directory`;
    }
    console.error(`${app.name}'s TypeScript needs the ${target} Hermes bundle: ${fix}`);
    process.exit(1);
  }
  const hermes = androidHermesDir(process.env, undefined, targets[0]);
  // An executable resolves every symbol at its link, so the headless host with Hermes links at the bundle's API level
  // when that is above `API`. The APK's library is a shared object, whose symbols the device resolves when it loads it.
  const linkApi = !apkWanted && typescript.get(targets[0]) ? Math.max(API, hermesApi(hermes) ?? API) : API;
  // With what the bake watches named (`bakeWatchEnv`), and the same Bun/Cargo env (`developmentBuildEnv`) as Apple builds.
  const env = { ...androidToolchainEnv(developmentBuildEnv(), process.platform, linkApi, targets[0]), ...bakeWatchEnv(app), CARGO_TARGET_DIR: app.target };
  if (apkWanted) {
    const trust = process.env.EXACT_UPDATE_TRUST ?? 'development', install = !bundle && !args.includes('--no-install') && (args.includes('--install') || args.includes('--run'));
    // What needs no compile to know is refused before it (LLP 1156.006.000 D8): a dependency the bake would miss after
    // Rust had built, and two ready devices with none chosen. No device at all still lets the build stand.
    const absent = missingDependencies(app.dir);
    if (absent.length) { console.error(`${app.name} depends on ${absent.join(', ')}, which ${absent.length > 1 ? 'are' : 'is'} not installed: run bun install`); process.exit(1); }
    if (install) try { androidDevice(); } catch (error) { if (!/^no Android device/.test(error.message)) { console.error(error.message); process.exit(1); } }
    const started = Date.now(), opt = args.indexOf('--optimize'), prod = androidProduction(app, opt >= 0 ? args[opt + 1] : undefined);
    const apk = withSlotSync('native-build', { label: `${app.name} (android)`, worktree: app.dir }, () => buildApk(app, applyScaledBuildJobs(env).env, bundle || args.includes('--release') ? prod.profile : HOST_DEV, args.includes('--write-locks'), bundle, abis, args.includes('--split-bake')));
    if (!apk) process.exit(1);
    console.log(apk);
    // `--json`'s object once the install is done: `installed` names the device, or is null when none was ready.
    let serial = null;
    const code = install ? installApk(app, apk, { run: args.includes('--run'), url, built: Date.now() - started, installed: (s) => { serial = s; } }) : 0;
    if (!code && args.includes('--json')) reportBuilt({ path: apk, target: 'android', trust, ...(install ? { installed: serial } : {}) });
    process.exit(code);
  }
  const [cmd, ...rest] = androidBuild(app, hostBin), binary = androidBinary(app, hostBin, false);
  const built = withSlotSync('native-build', { label: `${app.name} (android-headless)`, worktree: app.dir }, () => spawnSync(...androidCargo(cmd, rest, { cwd: app.workspace ?? app.dir, env: applyScaledBuildJobs(env).env, stdio: 'inherit' })));
  if (built.status === 0 && !existsSync(binary)) { console.error(`the Android build did not make ${binary}`); process.exit(1); }
  if (built.status === 0) { recordBuiltSettings(binary, app); console.log(binary); if (args.includes('--json')) reportBuilt({ path: binary, target: 'android', trust: process.env.EXACT_UPDATE_TRUST ?? 'development' }); }
  process.exit(built.status ?? 1);
}
