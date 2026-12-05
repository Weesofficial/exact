// Android's APK ABIs and their NDK toolchains. Hermes overrides are target-specific.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, resolve } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { HOST_DEV, cargoEnvironment, hermesBundle } from './app.mjs';
import { ANDROID_MIN_API as API, hermesAndroidBundle } from './hermes-android.mjs';
import { linkedBakeBlobs, matchesBakeCard } from './linked-plan.mjs';

export const ANDROID_TARGET = 'aarch64-linux-android';
export const ANDROID_ABIS = { 'arm64-v8a': ANDROID_TARGET, x86_64: 'x86_64-linux-android' };
/** Production Cargo profiles for Android (LLP 1047.001 D9): speed (`release`), `balanced` and `size`. */
export const ANDROID_RELEASE_PROFILES = ['release', 'balanced', 'size'];
/** Development APKs can replace their bake. A signed release can request the same layout for one build. */
export function androidSeparateBake(env, profile, splitBake = false) {
  if (!splitBake) return profile === HOST_DEV && env.EXACT_UPDATE_TRUST !== 'production';
  if (!ANDROID_RELEASE_PROFILES.includes(profile) || !env.EXACT_KEYSTORE || env.EXACT_UPDATE_TRUST !== 'production') {
    throw new Error('--split-bake needs --bundle or a --release APK signed with an upload key and EXACT_UPDATE_TRUST=production');
  }
  return true;
}
/** Production compiler policy for Android, matching `appleProduction` (LLP 1047.001 D9). */
export function androidProduction(app, flagValue = undefined) {
  const game = !!app.manifest?.game;
  const optimize = flagValue ?? app.manifest?.host?.android?.optimize ?? (game ? 'speed' : 'balanced');
  if (!['speed', 'size', 'balanced'].includes(optimize))
    throw new Error(`agent-android: --optimize is speed, size or balanced, not ${optimize}`);
  if (game && optimize !== 'speed')
    throw new Error(`agent-android: games cannot optimize for ${optimize} because their generated Cargo workspace has no ${optimize} profile; use speed`);
  return { optimize, profile: optimize === 'speed' ? 'release' : optimize };
}
export function androidAbis(value = 'arm64-v8a') {
  const abis = [...new Set(value.split(','))];
  if (abis.some(abi => !Object.hasOwn(ANDROID_ABIS, abi))) throw new Error('--abis takes arm64-v8a, x86_64, or arm64-v8a,x86_64');
  return abis;
}
const ANDROID_LEGACY_LOCALES = { id: 'in', he: 'iw', yi: 'ji' };
/** BCP 47 tag as AAPT2 `localeFilters` qualifiers, adding Android's legacy ISO 639-1 codes (`in`, `iw`, `ji`) and
 * regional Chinese fallbacks (`b+zh+CN`, etc.) so `:canvas` and AndroidX translations matching the tag stay in the APK. */
export function androidLocaleFilters(tag) {
  const parts = String(tag).trim().split('-').filter(Boolean);
  if (!parts.length) return [];
  const lang = parts[0].toLowerCase();
  const rest = parts.slice(1).map((p) =>
    p.length === 4 && /^[A-Za-z]{4}$/.test(p) ? p[0].toUpperCase() + p.slice(1).toLowerCase()
      : p.length === 2 && /^[A-Za-z]{2}$/.test(p) ? p.toUpperCase() : p);
  const fmt = (l, r) => (r.length ? `b+${[l, ...r].join('+')}` : l);
  const out = [fmt(lang, rest)];
  if (ANDROID_LEGACY_LOCALES[lang]) out.push(fmt(ANDROID_LEGACY_LOCALES[lang], rest));
  if (lang === 'zh' && rest.length === 0) out.push('b+zh+CN', 'b+zh+HK', 'b+zh+TW');
  else if (lang === 'zh' && rest.length === 1 && rest[0] === 'Hans') out.push('b+zh+CN');
  else if (lang === 'zh' && rest.length === 1 && rest[0] === 'Hant') out.push('b+zh+TW', 'b+zh+HK');
  else if (rest.length >= 2 && rest[0].length === 4 && rest[1].length === 2) out.push(fmt(lang, [rest[1]]));
  return out;
}
/** Gradle `-PlocaleFilters=…` from `host.android.locales` (override; `[]` keeps all) or `strings/` (`reach.locales`) + `en`. */
export function androidLocaleFilterArgs(manifest, reach) {
  const explicit = manifest?.host?.android?.locales;
  const tags = Array.isArray(explicit) ? explicit : reach?.locales?.length ? ['en', ...reach.locales] : [];
  const filters = [...new Set(tags.flatMap(androidLocaleFilters))];
  return filters.length ? [`-PlocaleFilters=${filters.join(',')}`] : [];
}
export const androidSdk = (env = process.env, platform = process.platform, home = homedir()) =>
  env.ANDROID_HOME || env.ANDROID_SDK_ROOT
  || resolve(home, platform === 'darwin' ? 'Library/Android/sdk' : 'Android/Sdk');
export const androidAdb = (env = process.env, platform = process.platform, home = homedir()) => {
  const tool = resolve(androidSdk(env, platform, home), platform === 'win32' ? 'platform-tools/adb.exe' : 'platform-tools/adb');
  return existsSync(tool) ? tool : 'adb';
};

/** The environment `androidBuild` needs: the NDK's clang as the target's linker and C compiler, the compiler at `API`
 * and the linker at `linkApi`. On a Windows host the NDK's prebuilt folder is `windows-x86_64`, its compilers are
 * `.cmd` scripts and its tools `.exe`. */
export function androidToolchainEnv(env = process.env, platform = process.platform, linkApi = API, target = ANDROID_TARGET) {
  let ndk = env.ANDROID_NDK_HOME;
  if (!ndk) {
    const root = resolve(androidSdk(env), 'ndk');
    const versions = existsSync(root) ? readdirSync(root).filter((v) => /^\d/.test(v)).sort((a, b) => a.localeCompare(b, undefined, { numeric: true })) : [];
    if (!versions.length) throw new Error(`no Android NDK: install one with the SDK manager (ndk;27.1.12297006), or set ANDROID_NDK_HOME (looked in ${root})`);
    ndk = resolve(root, versions.at(-1));
  }
  const windows = platform === 'win32', script = windows ? '.cmd' : '', exe = windows ? '.exe' : '';
  const bin = resolve(ndk, 'toolchains/llvm/prebuilt', { darwin: 'darwin-x86_64', win32: 'windows-x86_64' }[platform] ?? 'linux-x86_64', 'bin');
  const cc = resolve(bin, `${target}${API}-clang${script}`), linker = resolve(bin, `${target}${linkApi}-clang${script}`);
  for (const tool of [cc, linker]) if (!existsSync(tool)) throw new Error(`the NDK at ${ndk} has no ${basename(tool)}`);
  // The pinned bundle is named only against a developer's HERMES_LEAN_SYS_DIR: hermes-lean-sys checks a bundle it finds
  // itself against the pin's digest, and takes a named one as it is.
  const key = target.replaceAll('-', '_'), local = target === ANDROID_TARGET ? hermesAndroidBundle() : null;
  const hermes = env[`HERMES_LEAN_SYS_DIR_${key}`] || local || (env.HERMES_LEAN_SYS_DIR === undefined ? null : androidHermesDir(env, local, target));
  return { ...cargoEnvironment(env), ANDROID_NDK_HOME: ndk, [`CARGO_TARGET_${key.toUpperCase()}_LINKER`]: linker, [`CC_${key}`]: cc,
    [`CXX_${key}`]: resolve(bin, `${target}${API}-clang++${script}`), [`AR_${key}`]: resolve(bin, `llvm-ar${exe}`),
    // Match Hermes's static C++ runtime; c++_shared would need another library in the APK.
    [`CXXSTDLIB_${key}`]: 'c++_static', ...(hermes ? { [`HERMES_LEAN_SYS_DIR_${key}`]: hermes } : {}) };
}

/** A TypeScript data module's lean Hermes VM, for the target only (the host keeps its pinned one): the bundle
 * HERMES_LEAN_SYS_DIR_<target> names, else the arm64 one `hermes-android.mjs` installed, else the pinned
 * release's when it is installed (null when it is not). The pinned one is looked for without HERMES_LEAN_SYS_DIR, a
 * host bundle a developer names, which would otherwise answer for Android too. */
export function androidHermesDir(env = process.env, local = hermesAndroidBundle(), target = ANDROID_TARGET) {
  const named = env[`HERMES_LEAN_SYS_DIR_${target.replaceAll('-', '_')}`] ?? (target === ANDROID_TARGET ? local : null);
  if (named) return named;
  const { HERMES_LEAN_SYS_DIR, ...unhosted } = env;
  try {
    const pinned = hermesBundle(target, unhosted);
    return pinned.installed ? pinned.root : null;
  } catch (error) {
    if (error.message !== `hermes-lean-sys has no pinned bundle for ${target}`) throw error;
    return null;
  }
}

/** The Canvas build and the APK use the same free name beside the GPU libraries. */
export function androidBakeLibraryName(libraries) {
  const used = new Set(libraries.map(library => library.toLowerCase()));
  let name = 'libexactbaked.so';
  for (let index = 1; used.has(name); index++) name = `libexactbaked_${index}.so`;
  return name;
}

/** Only the preliminary manifest pass can use a production bake without a stream sequence. */
export function assertAndroidReleaseReceipt(compat, analysis) {
  const embedded = compat.embedded;
  if (embedded?.trust !== 'production') throw new Error('a signed Android release requires a production bake');
  if (analysis) return;
  const genesis = embedded.seq === 0 && embedded.genesis === true && embedded.entryDigest == null;
  const published = Number.isSafeInteger(embedded.seq) && embedded.seq > 0 && typeof embedded.entryDigest === 'string' && /^[0-9a-f]{64}$/.test(embedded.entryDigest);
  if (embedded.analysis || !(genesis || published)) {
    throw new Error('a signed Android release needs an authenticated publisher receipt or a seq-zero genesis bake');
  }
}

/** Link the bytes the final receipt names into a read-only image the APK's native linker can map. */
export function stageAndroidBake(out, jniLibs, toolchain, target, widgets, name, compat) {
  const {compat: baked, blobs} = linkedBakeBlobs(out, {android:true});
  if (!isDeepStrictEqual(baked, compat)) throw new Error(`${out}: compat.json differs from the final bake receipt`);
  const assets = new Map(compat.embedded.assets.map(card => [card.name, card]));
  for (const {kind} of widgets) {
    const file = `plans/${kind}.plan`;
    blobs.set(file, readFileSync(resolve(out, file)));
  }
  const library = resolve(jniLibs, name);
  const wrapper = toolchain[`CC_${target.replaceAll('-', '_')}`];
  const clang = resolve(wrapper, '..', process.platform === 'win32' ? 'clang.exe' : 'clang');
  const args = [`--target=${target}${API}`, '-shared', '-nostdlib', '-Wl,-z,max-page-size=16384',
    `-Wl,-soname,${name}`, '-x', 'assembler', '-', '-o', library];
  const snapshot = mkdtempSync(resolve(jniLibs, '.bake-'));
  try {
    const assembly = ['.section .rodata,"a",%progbits'];
    for (const [index, [file, bytes]] of [...blobs].entries()) {
      const widget = file.startsWith('plans/');
      const card = file === 'app.plan' ? compat.embedded.plan : assets.get(widget ? file : `typescript/${file}`);
      if (file !== 'compat.json' && !matchesBakeCard(bytes, card)) throw new Error(`${out}: ${file} differs from the final bake receipt`);
      const symbol = widget ? 'exact_widget_' + basename(file, '.plan') : 'exact_' + file.replaceAll('.', '_');
      writeFileSync(resolve(snapshot, String(index)), bytes);
      assembly.push('.balign 16', `.globl "${symbol}"`, `"${symbol}":`, `.quad ${bytes.length}, 0`, `.incbin "${index}"`);
    }
    const built = spawnSync(clang, args, { cwd: snapshot, input: assembly.join('\n') + '\n', encoding: 'utf8' });
    if (built.status !== 0) throw new Error(`Android bake data link failed: ${built.error?.message ?? built.stderr.trim()}`);
  } finally { rmSync(snapshot, {recursive:true, force:true}); }
  return library;
}

/** The optional sound arm: a separate ELF, never linked into libexactcanvas. */
export function soundLibraryCommand(library, env, target = ANDROID_TARGET) {
  const mixer = resolve(import.meta.dir, '../host/apple/soundarm'), arm = resolve(import.meta.dir, '../host/android/soundarm');
  const cc = env[`CC_${target.replaceAll('-', '_')}`], wrapper = /((?:aarch64|x86_64)-linux-android\d+)-clang\.cmd$/i.exec(cc);
  // spawnSync cannot execute an NDK .cmd wrapper without a shell.
  const compiler = wrapper ? [cc.replace(wrapper[0], 'clang.exe'), `--target=${wrapper[1]}`] : [cc];
  return [...compiler, '-std=gnu11', '-O2', '-fPIC', '-shared', '-Wall', '-Wextra', '-Werror',
    '-Wl,-z,max-page-size=16384', '-Wl,-soname,libexact_sound.so', '-I', mixer,
    resolve(mixer, 'sound_mixer.c'), resolve(arm, 'sound_wav.c'), resolve(arm, 'sound_arm.c'),
    '-laaudio', '-lm', '-o', library];
}

export function stageSoundLibrary(jniLibs, env, target = ANDROID_TARGET) {
  const library = resolve(jniLibs, 'libexact_sound.so');
  mkdirSync(jniLibs, { recursive: true });
  const [command, ...args] = soundLibraryCommand(library, env, target);
  const built = spawnSync(command, args, { env, stdio: 'inherit' });
  if (built.status !== 0) throw new Error('Android sound arm did not build');
  return library;
}

/** Stage `libexact_sound.so` only when development, updatable (`store != "0"`), or the plan uses `sound`. */
export function stageOptionalSoundLibrary(receipt, jniLibs, env, target = ANDROID_TARGET) {
  const usesPath = resolve(receipt.androidOut, 'uses.txt');
  const uses = existsSync(usesPath) ? readFileSync(usesPath, 'utf8').split(/\r?\n/) : [];
  const need = receipt.compat?.embedded?.trust !== 'production'
    || receipt.compat?.inputs?.store?.L !== '0' || uses.includes('sound');
  return need ? [stageSoundLibrary(jniLibs, env, target)] : [];
}
