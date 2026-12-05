// Android HEIF/AVIF picked-photo regression. Run on an emulator or device:
// ANDROID_SERIAL=emulator-… bun test host/android/heif.test.mjs
import { expect, test } from 'bun:test';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { androidAdb, androidSdk } from '../../scripts/agent-android.mjs';
import { open } from '../../scripts/agent.mjs';
import { decodePng } from '../../scripts/png.mjs';
import { contractTool } from '../../scripts/tools.mjs';

const serial = process.env.ANDROID_SERIAL;
const enabled = Boolean(serial);
const root = resolve(import.meta.dir, '../..');

const SOURCE = `component HeifCheck
  state photo = ""
  state status = "idle"
  state err = ""
  action choose
    showPicker("pick")
  action picked(files: Picked[])
    match files.at(0)
      case some(f)
        photo = f.path
        status = "picked"
        err = ""
      case none
        status = "empty"
  action cancelled
    status = "cancelled"
  action loaded
    status = "loaded"
  action failed(message: string)
    status = "error"
    err = message
  view
    column width="100%" height="100%" viewport-fit="cover" background-color="light-dark(#808080, #808080)" align-items="center" justify-content="center" testId="stage"
      button press=choose testId="choose"
        text "Pick"
      input type="file" accept="image/*" id="pick" display="none" change=picked cancel=cancelled testId="pick"
      if photo != ""
        image photo testId="photo" width=256 height=256 object-fit="contain" load=loaded error=failed
`;

function appendFreeBox(bytes, payloadBytes) {
  const boxSize = payloadBytes + 8;
  const out = Buffer.alloc(bytes.length + boxSize);
  bytes.copy(out, 0);
  out.writeUInt32BE(boxSize, bytes.length);
  out.write('free', bytes.length + 4, 'ascii');
  return out;
}

/** Average RGB of a 5x5 patch centered at fractional (fx, fy) inside `box` (logical coords * scale). */
function patchRgb(png, box, scale, fx, fy) {
  const cx = Math.round((box.x + box.w * fx) * scale);
  const cy = Math.round((box.y + box.h * fy) * scale);
  let r = 0;
  let g = 0;
  let b = 0;
  let n = 0;
  for (let dy = -2; dy <= 2; dy++) {
    for (let dx = -2; dx <= 2; dx++) {
      const x = Math.min(Math.max(cx + dx, 0), png.width - 1);
      const y = Math.min(Math.max(cy + dy, 0), png.height - 1);
      const i = 4 * (y * png.width + x);
      r += png.data[i];
      g += png.data[i + 1];
      b += png.data[i + 2];
      n++;
    }
  }
  return [Math.round(r / n), Math.round(g / n), Math.round(b / n)];
}

const lum = ([r, g, b]) => 0.2126 * r + 0.7152 * g + 0.0722 * b;

/** Pick `file` through `@pick` and wait for a new `photo` path to settle into `loaded` or `error`. */
export async function pickAndWait(session, file, { timeoutMs = 30000, pollMs = 100 } = {}) {
  const before = (await session.state()).slots ?? {};
  const prevPhoto = typeof before.photo === 'string' ? before.photo : '';
  const tapReply = await session.tap('choose');
  if (!tapReply || tapReply.error || tapReply.refused || tapReply.landError || tapReply.delivery === 'unsupported') {
    throw new Error(`tap choose failed for ${file}: ${JSON.stringify(tapReply)}`);
  }
  const pickReply = await session.type('@pick', file);
  if (
    !pickReply ||
    pickReply.error ||
    pickReply.refused ||
    pickReply.landError ||
    pickReply.delivery === 'unsupported' ||
    pickReply.capability !== 'pick' ||
    pickReply.answered !== 'value'
  ) {
    throw new Error(`type @pick rejected for ${file}: ${JSON.stringify(pickReply)}`);
  }
  const deadline = Date.now() + timeoutMs;
  let last;
  for (;;) {
    last = (await session.state()).slots;
    if (last?.status === 'cancelled' || last?.status === 'empty') {
      throw new Error(`picker did not deliver ${file}: ${JSON.stringify(last)}`);
    }
    if (
      typeof last?.photo === 'string' &&
      last.photo !== '' &&
      last.photo !== prevPhoto &&
      (last.status === 'loaded' || last.status === 'error')
    ) {
      return last;
    }
    if (Date.now() >= deadline) break;
    await Bun.sleep(pollMs);
  }
  throw new Error(
    `Timed out waiting for image settle on ${file} (prevPhoto=${JSON.stringify(prevPhoto)}): ${JSON.stringify(last)}`,
  );
}

test('pickAndWait rejects failed driver replies and stale previous picks', async () => {
  const staleLoaded = { photo: 'app:/tmp/picked/2-picked.heic', status: 'loaded', err: '' };
  await expect(
    pickAndWait(
      {
        state: async () => ({ slots: staleLoaded }),
        tap: async () => ({ error: 'not hit' }),
        type: async () => ({ capability: 'pick', answered: 'value' }),
      },
      'photo-free.heic',
    ),
  ).rejects.toThrow(/tap choose failed/);

  await expect(
    pickAndWait(
      {
        state: async () => ({ slots: staleLoaded }),
        tap: async () => ({ tapped: 1, delivery: 'activation' }),
        type: async () => ({ error: 'rejected' }),
      },
      'photo-free.heic',
    ),
  ).rejects.toThrow(/type @pick rejected/);

  const staleError = { photo: 'app:/tmp/picked/4-picked.heic', status: 'error', err: 'decode failed' };
  await expect(
    pickAndWait(
      {
        state: async () => ({ slots: staleError }),
        tap: async () => ({ tapped: 1, delivery: 'activation' }),
        type: async () => ({ capability: 'pick', answered: 'cancel' }),
      },
      'pq.avif',
    ),
  ).rejects.toThrow(/type @pick rejected/);

  await expect(
    pickAndWait(
      {
        state: async () => ({ slots: staleLoaded }),
        tap: async () => ({ tapped: 1, delivery: 'activation' }),
        type: async () => ({ capability: 'pick', answered: 'value', delivery: 'substituted' }),
      },
      'photo-free.heic',
      { timeoutMs: 20, pollMs: 5 },
    ),
  ).rejects.toThrow(/Timed out waiting for image settle/);

  await expect(
    pickAndWait(
      {
        state: async () => ({ slots: staleError }),
        tap: async () => ({ tapped: 1, delivery: 'activation' }),
        type: async () => ({ capability: 'pick', answered: 'value', delivery: 'substituted' }),
      },
      'pq.avif',
      { timeoutMs: 20, pollMs: 5 },
    ),
  ).rejects.toThrow(/Timed out waiting for image settle/);

  let reads = 0;
  await expect(
    pickAndWait(
      {
        state: async () => ({
          slots: reads++ === 0 ? staleLoaded : { photo: staleLoaded.photo, status: 'cancelled', err: '' },
        }),
        tap: async () => ({ tapped: 1, delivery: 'activation' }),
        type: async () => ({ capability: 'pick', answered: 'value', delivery: 'substituted' }),
      },
      'photo-free.heic',
    ),
  ).rejects.toThrow(/picker did not deliver/);

  const sequence = [
    staleLoaded,
    staleLoaded,
    { photo: 'app:/tmp/picked/3-picked.heic', status: 'picked', err: '' },
    { photo: 'app:/tmp/picked/3-picked.heic', status: 'loaded', err: '' },
  ];
  let idx = 0;
  const settled = await pickAndWait(
    {
      state: async () => ({ slots: sequence[Math.min(idx++, sequence.length - 1)] }),
      tap: async () => ({ tapped: 1, delivery: 'activation' }),
      type: async () => ({ capability: 'pick', answered: 'value', delivery: 'substituted' }),
    },
    'photo-free.heic',
    { timeoutMs: 500, pollMs: 1 },
  );
  expect(settled).toEqual({ photo: 'app:/tmp/picked/3-picked.heic', status: 'loaded', err: '' });
});

test('androidAdb reuses Android SDK lookup across env vars and platforms', () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-android-adb-'));
  try {
    const makeAdb = (sdkDir, name = 'adb') => {
      const bin = join(sdkDir, 'platform-tools', name);
      mkdirSync(join(sdkDir, 'platform-tools'), { recursive: true });
      writeFileSync(bin, '');
      return bin;
    };
    const envHome = join(dir, 'env-home');
    const envRoot = join(dir, 'env-root');
    const fakeHome = join(dir, 'user-home');
    const envHomeAdb = makeAdb(envHome);
    const envRootAdb = makeAdb(envRoot);
    const macAdb = makeAdb(join(fakeHome, 'Library/Android/sdk'));
    const linuxAdb = makeAdb(join(fakeHome, 'Android/Sdk'));
    const winAdb = makeAdb(join(fakeHome, 'Android/Sdk'), 'adb.exe');

    expect(androidAdb({ ANDROID_HOME: envHome, ANDROID_SDK_ROOT: envRoot }, 'darwin', fakeHome)).toBe(envHomeAdb);
    expect(androidAdb({ ANDROID_SDK_ROOT: envRoot }, 'darwin', fakeHome)).toBe(envRootAdb);
    expect(androidAdb({ ANDROID_HOME: '', ANDROID_SDK_ROOT: envRoot }, 'darwin', fakeHome)).toBe(envRootAdb);
    expect(androidSdk({}, 'darwin', fakeHome)).toBe(join(fakeHome, 'Library/Android/sdk'));
    expect(androidAdb({}, 'darwin', fakeHome)).toBe(macAdb);
    expect(androidAdb({}, 'linux', fakeHome)).toBe(linuxAdb);
    expect(androidAdb({}, 'win32', fakeHome)).toBe(winAdb);
    expect(androidAdb({ ANDROID_HOME: join(dir, 'missing-sdk') }, 'darwin', fakeHome)).toBe('adb');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test.skipIf(!enabled)('picked rotated HEIC and AVIF draw upright on Android', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-android-heif-'));
  const tool = androidAdb();
  const adb = (...args) => execFileSync(tool, ['-s', serial, ...args], { encoding: 'utf8', timeout: 30000 });
  const run = (bin, args, env = process.env) =>
    execFileSync(bin, args, { cwd: root, env, encoding: 'utf8', timeout: 600000, maxBuffer: 32 << 20 });

  let session;
  try {
    const sourcePath = join(dir, 'heif-check.contract');
    const planPath = join(dir, 'heif-check.plan');
    writeFileSync(sourcePath, SOURCE);
    const compiler = contractTool();
    if (!compiler) throw new Error('Contract compiler unavailable');
    run(compiler.cmd, [...compiler.pre, 'build', sourcePath, '-o', planPath], compiler.env);

    const api = Number(adb('shell', 'getprop', 'ro.build.version.sdk').trim());
    const abi = adb('shell', 'getprop', 'ro.product.cpu.abi').trim();
    expect(Number.isInteger(api) && api >= 29).toBe(true);
    expect(abi.length).toBeGreaterThan(0);
    if (!process.env.EXACT_ANDROID_BIN) {
      run('bun', ['scripts/agent-android.mjs', 'build', 'material-specimens', '--apk', '--abis', abi, '--install']);
    }

    const orient6 = resolve(root, 'host/apple/tests/ExactKitTests/ColorFixtures/gainmap-orient6.heic');
    const photoHeic = resolve(root, 'scripts/fixtures/picker/photo.heic');
    const pqAvif = resolve(root, 'apps/ui-gallery/assets/pq.avif');
    const photoBytes = readFileSync(photoHeic);
    const photoFree = join(dir, 'photo-free.heic');
    writeFileSync(photoFree, appendFreeBox(photoBytes, 300 * 1024));
    const corrupt = join(dir, 'corrupt.heic');
    writeFileSync(corrupt, Buffer.concat([photoBytes.subarray(0, 24), Buffer.from('not-a-valid-heic-payload')]));

    session = await open({
      host: 'android',
      reader: true,
      app: 'material-specimens',
      plan: planPath,
    });

    const capture = async (name) => {
      await session.clock('settle');
      const layout = await session.layout('photo');
      const shot = join(dir, `${name}.png`);
      await session.screenshot(shot);
      const png = decodePng(readFileSync(shot));
      const box = layout.node.space.viewport;
      const scale = png.width / layout.viewport.w;
      return { png, box, scale, viewport: layout.viewport };
    };

    // 1. Rotated HEIC (orientation 6: stored 256x64, upright 64x256 portrait) via app:/tmp/picked/.
    const s1 = await pickAndWait(session, orient6);
    expect(s1.photo).toMatch(/^app:\/tmp\/picked\/.*\.heic$/);
    expect(s1.status).toBe('loaded');
    expect(s1.err).toBe('');
    const c1 = await capture('orient6');
    const leftMargin = patchRgb(c1.png, c1.box, c1.scale, 0.12, 0.5);
    const rightMargin = patchRgb(c1.png, c1.box, c1.scale, 0.88, 0.5);
    const topBand = patchRgb(c1.png, c1.box, c1.scale, 0.5, 0.08);
    const brightGrayBand = patchRgb(c1.png, c1.box, c1.scale, 0.5, 0.58);
    const bottomOrangeBand = patchRgb(c1.png, c1.box, c1.scale, 0.5, 0.92);
    const diag = JSON.stringify({
      png: [c1.png.width, c1.png.height],
      viewport: c1.viewport,
      box: c1.box,
      leftMargin,
      rightMargin,
      topBand,
      brightGrayBand,
      bottomOrangeBand,
    });
    for (const ch of [...leftMargin, ...rightMargin]) {
      expect(Math.abs(ch - 128), `orient6 margins ${diag}`).toBeLessThanOrEqual(8);
    }
    expect(Math.abs(topBand[0] - topBand[2]), `orient6 top ${diag}`).toBeLessThanOrEqual(15);
    expect(lum(brightGrayBand) - lum(topBand), `orient6 gray ramp ${diag}`).toBeGreaterThan(90);
    expect(Math.abs(brightGrayBand[0] - brightGrayBand[2]), `orient6 gray neutral ${diag}`).toBeLessThanOrEqual(15);
    expect(bottomOrangeBand[0] - bottomOrangeBand[2], `orient6 bottom warm ${diag}`).toBeGreaterThan(80);
    expect(bottomOrangeBand[0], `orient6 bottom red ${diag}`).toBeGreaterThan(180);

    // 2. Landscape picker photo.heic and copy with appended 300 KiB `free` box.
    const s2 = await pickAndWait(session, photoHeic);
    expect(s2.photo).toMatch(/^app:\/tmp\/picked\/.*\.heic$/);
    expect(s2.photo).not.toBe(s1.photo);
    expect(s2.status).toBe('loaded');
    const c2 = await capture('photo');
    const sky = patchRgb(c2.png, c2.box, c2.scale, 0.5, 0.22);
    const sun = patchRgb(c2.png, c2.box, c2.scale, 0.68, 0.42);
    const water = patchRgb(c2.png, c2.box, c2.scale, 0.68, 0.62);
    const pine = patchRgb(c2.png, c2.box, c2.scale, 0.15, 0.78);
    expect(sky[2] - sky[0]).toBeGreaterThan(20);
    expect(sun[0] - sun[2]).toBeGreaterThan(40);
    expect(water[0] - water[2]).toBeGreaterThan(20);
    expect(lum(pine)).toBeLessThan(60);

    const s2Free = await pickAndWait(session, photoFree);
    expect(s2Free.photo).toMatch(/^app:\/tmp\/picked\/.*\.heic$/);
    expect(s2Free.photo).not.toBe(s2.photo);
    expect(s2Free.status).toBe('loaded');
    const c2Free = await capture('photo-free');
    const skyFree = patchRgb(c2Free.png, c2Free.box, c2Free.scale, 0.5, 0.22);
    const sunFree = patchRgb(c2Free.png, c2Free.box, c2Free.scale, 0.68, 0.42);
    const waterFree = patchRgb(c2Free.png, c2Free.box, c2Free.scale, 0.68, 0.62);
    for (let i = 0; i < 3; i++) {
      expect(Math.abs(skyFree[i] - sky[i])).toBeLessThanOrEqual(3);
      expect(Math.abs(sunFree[i] - sun[i])).toBeLessThanOrEqual(3);
      expect(Math.abs(waterFree[i] - water[i])).toBeLessThanOrEqual(3);
    }

    // 3. Corrupt HEIC fails cleanly without crashing.
    const sBad = await pickAndWait(session, corrupt);
    expect(sBad.photo).toMatch(/^app:\/tmp\/picked\/.*\.heic$/);
    expect(sBad.photo).not.toBe(s2Free.photo);
    expect(sBad.status).toBe('error');

    // 4. AVIF: upright horizontal luminance bands on API 31+, refused on API < 31.
    const sAvif = await pickAndWait(session, pqAvif);
    expect(sAvif.photo).toMatch(/^app:\/tmp\/picked\/.*\.avif$/);
    expect(sAvif.photo).not.toBe(sBad.photo);
    if (api >= 31) {
      expect(sAvif.status).toBe('loaded');
      const cAvif = await capture('avif');
      const left = patchRgb(cAvif.png, cAvif.box, cAvif.scale, 0.08, 0.5);
      const right = patchRgb(cAvif.png, cAvif.box, cAvif.scale, 0.92, 0.5);
      expect(lum(left)).toBeLessThan(30);
      expect(lum(right)).toBeGreaterThan(190);
    } else {
      expect(sAvif.status).toBe('error');
    }
  } finally {
    if (session) await session.close();
    rmSync(dir, { recursive: true, force: true });
  }
}, 720000);
