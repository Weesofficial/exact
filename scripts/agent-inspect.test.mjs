// `state <name>` (agent-inspect.mjs `stateOp`, LLP 1116.007 D3.9): a state, derive or resource (or a field of the record)
// reads by name, down a dotted path, as `expect state` does, even where a view carries the name; a plain view's is the record.
import { test, expect } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { render, renderTrace, renderFrameHealthReport, renderFrameHealthMetrics, perfOp, readTrack, renderPerf, stateOp, tapRefusal, nextCommitTasks, settleBound, planLocators, perfDelta, pidTrace, scaledScreenshot } from './agent-inspect.mjs';
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { open } from './agent-session.mjs';
import { main } from './agent.mjs';
import { launchFacts } from './agent-launch.mjs';
import { compareOp } from './agent-compare.mjs';
import { checkOp } from './agent-check.mjs';
import { phoneScreenshot } from './agent-stdio.mjs';
import { decodePng, encodePng, pngDimensions, readSrgbPng } from './png.mjs';
import { pngPixels } from '../host/apple/image.mjs';

function openPhone(ask, run, options) {
  return open({ host: 'ios', device: true, ...options }, {
    openDevice: async ({ host }) => ({
      host,
      ask,
      close: async () => {},
      reveal: id => ask({ op: 'reveal', id }),
      input: (id, phase) => ask({ op: 'tap', id, phase }),
      screenshot: (path, window, film, options) => phoneScreenshot({
        udid: 'test-phone', appId: 'test.app', container: '/app/container', path, window, film, ...options, ask, run,
      }),
    }),
  });
}

test.each(['playing video.png', 'playing video'])('a phone display screenshot to %s reports display geometry', async name => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-display-'));
  const png = encodePng({ width: 288, height: 192, data: new Uint8Array(288 * 192 * 4) });
  try {
    const path = join(dir, name), calls = [];
    let destination;
    const session = await openPhone(async req => {
      if (req.op === 'state') return { world: [] };
      calls.push(req);
      return { screen: { w: 144, h: 96 }, statusBar: true, generation: 1,
        safeArea: { top: 10, bottom: 6 }, front: true };
    }, (cmd, args) => {
      calls.push([cmd, ...args]);
      destination = args.at(-1);
      expect(destination).toEndWith('.png');
      writeFileSync(destination, png);
      return { status: 0 };
    });
    const reply = await session.screenshot(path);
    expect(calls).toEqual([
      { op: 'screenshot', window: 'display' },
      ['xcrun', 'devicectl', 'device', 'capture', 'screenshot', '--device', 'test-phone', '--destination', destination],
      { op: 'screenshot', window: 'display', probe: true },
    ]);
    expect(reply).toEqual({ screenshot: path, w: 144, h: 96, scale: 2, captureSpace: 'screen', statusBar: true,
      safeArea: { top: 10, bottom: 6 }, front: true, pixels: 'display', generation: 1 });
    expect(render('screenshot', reply)).toContain('pixels="display"');
    expect(readFileSync(path)).toEqual(png);
    expect(existsSync(destination)).toBe(false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a phone app screenshot and film frame copy the app-rendered PNG', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-app-picture-'));
  const png = encodePng({ width: 4, height: 4, data: new Uint8Array(4 * 4 * 4) });
  const calls = [];
  const session = await openPhone(async req => {
    if (req.op === 'state') return { world: [] };
    calls.push(req);
    return { screenshot: req.path, w: 4, h: 4, window: true, generation: 1 };
  }, (cmd, args) => {
    calls.push([cmd, ...args]);
    writeFileSync(args.at(-1), png);
    return { status: 0 };
  });
  const copy = (path, film) => [
    { op: 'screenshot', path: '/app/container/tmp/exact-agent.png', window: true, ...(film ? { film: true } : {}) },
    ['xcrun', 'devicectl', 'device', 'copy', 'from', '--quiet', '--device', 'test-phone',
      '--domain-type', 'appDataContainer', '--domain-identifier', 'test.app', '--source', 'tmp/exact-agent.png',
      '--destination', path],
  ];
  try {
    const app = join(dir, 'app.png'), movie = join(dir, 'film.png');
    expect(await session.screenshot(app, true, 'app')).toMatchObject({ screenshot: app, pixels: 'app' });
    const reply = await session.screenshot(movie, { over: 0, every: 50, window: true });
    expect(reply).toMatchObject({ screenshot: movie, pixels: 'app', frames: 1 });
    expect(calls).toEqual([...copy(app, false), ...copy(join(reply.dir, '000-0ms.png'), true)]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a failed phone display capture reports the Xcode error', async () => {
  const commands = [];
  const session = await openPhone(async () => ({ screen: { w: 414, h: 896 } }), (_cmd, args) => {
    commands.push(args[2]);
    return { status: 1, stderr: 'device disconnected\n' };
  });
  await expect(session.screenshot(join(process.cwd(), 'app.png'))).rejects.toThrow('phone screenshot (devicectl capture): device disconnected');
  expect(commands).toEqual(['capture']);
});

test('a phone captures the display with a detached viewport and a system overlay', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-fullscreen-'));
  const path = join(dir, 'fullscreen.png'), calls = [];
  const front = "the app's scene is not foreground-active";
  try {
    const session = await openPhone(async req => {
      if (req.op === 'state') return { world: [] };
      calls.push(req);
      if (req.op === 'layout') return { nodes: [] };
      return { screen: { w: 96, h: 144 }, front, generation: 1 };
    }, (_cmd, args) => {
      writeFileSync(args.at(-1), encodePng({ width: 192, height: 288, data: new Uint8Array(192 * 288 * 4) }));
      return { status: 0 };
    });
    expect(await session.screenshot(path)).toMatchObject({ w: 96, h: 144, scale: 2, pixels: 'display', front,
      note: `the capture may show another app or system overlay (${front})` });
    expect(calls).toEqual([{ op: 'screenshot', window: 'display' }, { op: 'screenshot', window: 'display', probe: true }]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a phone refreshes screen geometry when the capture is rotated', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-rotation-'));
  const path = join(dir, 'landscape.png'), calls = [];
  try {
    const session = await openPhone(async req => {
      if (req.op === 'state') return { world: [] };
      calls.push(req);
      return { screen: req.probe ? { w: 144, h: 96 } : { w: 96, h: 144 }, front: true, generation: 1 };
    }, (_cmd, args) => {
      writeFileSync(args.at(-1), encodePng({ width: 288, height: 192, data: new Uint8Array(288 * 192 * 4) }));
      return { status: 0 };
    }, { scale: 1 });
    expect(await session.screenshot(path)).toMatchObject({ w: 144, h: 96, scale: 1, pixels: 'display' });
    expect(pngDimensions(readFileSync(path))).toEqual({ width: 144, height: 96 });
    expect(calls).toEqual([{ op: 'screenshot', window: 'display' }, { op: 'screenshot', window: 'display', probe: true }]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test.each(['changed', 'unconfirmed'])('a phone reports %s focus after capturing at the same size', async focus => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-focus-'));
  const path = join(dir, 'screen.png');
  try {
    const session = await openPhone(async req => {
      if (req.op === 'state') return { world: [] };
      const screen = { w: 4, h: 4 };
      if (!req.probe) return { screen, front: true, moving: true };
      if (focus === 'unconfirmed') throw new Error('app disconnected');
      return { screen, front: "the app's scene is not foreground-active" };
    }, (_cmd, args) => {
      writeFileSync(args.at(-1), encodePng({ width: 8, height: 8, data: new Uint8Array(8 * 8 * 4) }));
      return { status: 0 };
    });
    const reply = await session.screenshot(path);
    expect(reply).toMatchObject({ w: 4, h: 4, pixels: 'display', moving: true });
    expect(reply.front).not.toBe(true);
    expect(reply.note).toContain(focus === 'changed' ? 'focus changed' : 'focus could not be confirmed');
    expect(existsSync(path)).toBe(true);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a phone keeps the display PNG when the app cannot supply its point geometry', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-no-geometry-'));
  const path = join(dir, 'screen.png'), width = 12, height = 24;
  const png = encodePng({ width, height, data: new Uint8Array(width * height * 4) });
  try {
    for (const suspended of [false, true]) {
      const calls = [];
      const session = await openPhone(async req => {
        if (req.op !== 'screenshot' || suspended) throw new Error('app suspended');
        return { screen: { w: 12, h: 6 }, front: 'the scene is inactive' };
      }, (_cmd, args) => {
        calls.push(args[2]);
        writeFileSync(args.at(-1), png);
        return { status: 0 };
      }, { scale: 1 });
      const reply = await session.screenshot(path);
      expect(calls).toEqual(['capture']);
      expect(reply).toMatchObject({ screenshot: path, w: width, h: height, pixels: 'display', scale: null });
      expect(reply.front).not.toBe(true);
      expect(reply.note).toContain('the capture may show another app or system overlay');
      expect(reply.note).toContain('native pixel size');
      expect(readFileSync(path)).toEqual(png);
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test.each([
  [375, 812, 1080, 2340, 1],
  [100, 200, 200, 401, 1.5],
  [375, 812, 1125, 2437, 3],
])('a phone scales a rounded %d×%d-point display on both axes', async (w, h, width, height, scale) => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-rounded-'));
  const path = join(dir, 'screen.png'), calls = [];
  try {
    const session = await openPhone(async req => {
      if (req.op === 'state') return { world: [] };
      calls.push(req);
      return { screen: { w, h }, front: true, generation: 1 };
    }, (_cmd, args) => {
      writeFileSync(args.at(-1), encodePng({ width, height, data: new Uint8Array(width * height * 4) }));
      return { status: 0 };
    }, { scale });
    expect(await session.screenshot(path)).toMatchObject({ w, h, scale, pixels: 'display' });
    expect(calls).toEqual([{ op: 'screenshot', window: 'display' }, { op: 'screenshot', window: 'display', probe: true }]);
    expect(pngDimensions(readFileSync(path))).toEqual({ width: Math.round(w * scale), height: Math.round(h * scale) });
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a scaled phone display screenshot keeps its Display P3 profile', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-profile-'));
  const path = join(dir, 'screen.png');
  try {
    const png = readFileSync(new URL('../apps/ui-gallery/assets/icon.png', import.meta.url));
    const original = pngPixels(png);
    const w = original.width / 2, h = original.height / 2;
    const session = await openPhone(async req => req.op === 'state' ? { world: [] } : {
      screen: { w, h }, front: true, generation: 1,
    }, (_cmd, args) => {
      writeFileSync(args.at(-1), png);
      return { status: 0 };
    }, { scale: 1 });
    expect(await session.screenshot(path)).toMatchObject({ w, h, scale: 1, pixels: 'display' });
    const resized = pngPixels(readFileSync(path));
    expect([resized.width, resized.height, resized.space]).toEqual([w, h, 3]);
    expect(resized.profile).toEqual(original.profile);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('the phone CLI captures the display before lifting a held contact', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-held-'));
  const path = join(dir, 'held.png'), calls = [], output = [];
  const log = console.log;
  try {
    writeFileSync(join(dir, 'app.json'), JSON.stringify({ name: 'Phone screenshot', app: { id: 'test.phone', name: 'Phone screenshot' } }));
    writeFileSync(join(dir, 'app.contract'), '');
    console.log = line => output.push(JSON.parse(line));
    const session = await openPhone(async req => {
      if (req.op === 'tree') return { nodes: [{ id: 7, props: { testId: 'play' } }] };
      if (req.op === 'tap') { calls.push(req.phase); return { contact: req.phase === 'down' ? 7 : false, phase: req.phase, at: [2, 2], generation: 1 }; }
      if (req.op === 'logs') return { lines: [] };
      if (req.op === 'screenshot') calls.push(req);
      return { screen: { w: 4, h: 4 }, front: true, generation: 1 };
    }, (_cmd, args) => {
      calls.push(args[2]);
      writeFileSync(args.at(-1), encodePng({ width: 8, height: 8, data: new Uint8Array(8 * 8 * 4) }));
      return { status: 0 };
    }, { storage: 'held-test' });
    expect(await main(['ios', '--device', '--app', dir, '--storage', 'held-test', '--json', 'tap play down', `screenshot '${path}'`, 'tap up'], {
      open: async () => session, driveServer: async () => null,
      resolveDevice: () => 'test-phone', exclusiveNativeStore: async (_, launch) => launch(),
    })).toBe(0);
    expect(output[1]).toMatchObject({ screenshot: path, pixels: 'display' });
    expect(calls).toEqual(['down', { op: 'screenshot', window: 'display', skipMotion: true }, 'capture',
      { op: 'screenshot', window: 'display', probe: true }, 'up']);
  } finally {
    console.log = log;
    rmSync(dir, { recursive: true, force: true });
  }
});

test('compare places the app window’s nodes on the display', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-compare-'));
  const screenshot = join(dir, 'shot.png'), reference = join(dir, 'ref.png');
  const viewport = { x: 0, y: 0, w: 10, h: 10 };
  const window = { ...viewport, y: 12 }, screen = { ...window, x: 20 };
  const session = {
    host: 'ios',
    layout: async () => ({ nodes: [{ id: 1, ...viewport }] }),
    tree: async () => ({ nodes: [{ id: 1, props: { testId: 'card' } }] }),
    op: async () => ({ node: { space: { viewport, window, screen } } }),
  };
  const width = 40, height = 32, data = new Uint8Array(width * height * 4).fill(255);
  try {
    writeFileSync(reference, encodePng({ width, height, data }));
    for (let y = screen.y; y < screen.y + screen.h; y++) {
      for (let x = screen.x; x < screen.x + screen.w; x++) data.set([0, 0, 0, 255], (y * width + x) * 4);
    }
    writeFileSync(screenshot, encodePng({ width, height, data }));
    const shot = { screenshot, w: width, h: height, captureSpace: 'screen', pixels: 'display', safeArea: { top: 4, bottom: 3 } };
    const result = await compareOp(session, reference, async () => shot);
    expect(result.text).toContain('under card [20,12 10×10]');
    expect(result.text).toContain('the top 4 (status bar) and the bottom 3 (home indicator) not scored');
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a phone check samples the display at the app window’s offset', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-check-'));
  const path = join(dir, 'check.png'), calls = [];
  try {
    const w = 40, h = 50, width = 80, height = 100;
    const data = new Uint8Array(width * height * 4).fill(255);
    for (let y = 40; y < 70; y++) {
      for (let x = 20; x < 50; x++) data.set([0, 0, 0, 255], (y * width + x) * 4);
    }
    const obs = { viewport: { w: 22, h: 20 }, scheme: 'light', target: 44,
      capture: { w: 22, h: 20, window: true, screen: { x: 8, y: 18, w, h } },
      items: [{ id: 2, x: 3, y: 3, w: 10, h: 8, text: 'Video caption', fg: [0, 0, 0, 1], size: 17, weight: 400 }] };
    const session = await openPhone(async req => {
      if (req.op === 'check') return req.release ? {} : obs;
      if (req.op === 'tree') return { nodes: [] };
      return { screen: { w, h }, front: true };
    }, (_cmd, args) => {
      calls.push(args[2]);
      writeFileSync(args.at(-1), encodePng({ width, height, data }));
      return { status: 0 };
    });
    const result = await checkOp(session, [], { shots: () => path });
    expect(calls).toEqual(['capture']);
    expect(result.check[0].findings).toEqual([expect.objectContaining({ kind: 'contrast', detail: expect.objectContaining({ bg: '#000000' }) })]);
    expect(pngDimensions(readFileSync(path))).toEqual({ width: w, height: h });
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('a phone check retries uncertain focus with a fresh observation and capture', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-phone-check-focus-'));
  const path = join(dir, 'check.png'), w = 40, h = 50;
  const pixels = value => {
    const data = new Uint8Array(w * h * 4).fill(value);
    for (let i = 3; i < data.length; i += 4) data[i] = 255;
    return encodePng({ width: w, height: h, data });
  };
  try {
    for (const recovers of [true, false]) {
      let captures = 0, observations = 0, releases = 0;
      const session = await openPhone(async req => {
        if (req.op === 'check' && req.release) { releases++; return {}; }
        if (req.op === 'check') {
          if (req.capture) observations++;
          return { viewport: { w, h }, scheme: 'light', target: 44,
            capture: { w, h, window: true, screen: { x: 0, y: 0, w, h } },
            items: [{ id: 2, x: 3, y: 3, w: 10, h: 8, text: 'Caption',
              fg: observations === 2 ? [0, 0, 0, 1] : [255, 255, 255, 1], size: 17, weight: 400 }] };
        }
        if (req.op === 'tree') return { nodes: [] };
        const front = req.probe ? recovers && captures === 2 : recovers && captures === 1;
        return { screen: { w, h }, front: front || 'the scene is inactive' };
      }, (_cmd, args) => {
        captures++;
        writeFileSync(args.at(-1), pixels(captures === 1 ? 255 : 0));
        return { status: 0 };
      });
      const result = await checkOp(session, recovers ? [] : ['both'], { shots: () => path });
      expect([observations, captures, releases]).toEqual([2, 2, 2]);
      if (recovers) {
        expect(result.check[0].findings).toEqual([expect.objectContaining({ kind: 'contrast' })]);
        expect(result.check[0].incomplete).toBeUndefined();
      } else {
        expect(result.check[0].incomplete).toContain('focus');
        expect(result.text).toContain('incomplete');
        expect(result.text).not.toContain('no findings');
      }
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test.skipIf(process.platform !== 'darwin')('compare matches the same red in Display P3 and sRGB', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-compare-color-'));
  const screenshot = join(dir, 'shot.png'), reference = join(dir, 'ref.png'), w = 20, h = 20;
  try {
    const icon = readFileSync(new URL('../apps/ui-gallery/assets/icon.png', import.meta.url));
    const { colorChunks } = decodePng(icon, { preserveColor: true });
    const patch = rgb => Uint8Array.from(Array.from({ length: w * h }, () => [...rgb, 255]).flat());
    const p3 = encodePng({ width: w, height: h, data: patch([234, 51, 35]), colorChunks });
    writeFileSync(screenshot, p3);
    writeFileSync(reference, encodePng({ width: w, height: h, data: patch([255, 0, 0]) }));
    const session = { host: 'ios', layout: async () => ({ nodes: [] }), tree: async () => ({ nodes: [] }) };
    const reply = await compareOp(session, reference, async () => ({ screenshot, w, h, pixels: 'display' }));
    expect(reply.compare.match).toBe(1);
    expect(readFileSync(screenshot)).toEqual(p3);
    const side = decodePng(readFileSync(reply.side));
    const [r, g, b] = side.data.slice(-4);
    expect(r).toBeGreaterThan(250);
    expect(g).toBeLessThan(5);
    expect(b).toBeLessThan(5);
    const reversed = await compareOp(session, screenshot, async () => ({ screenshot: reference, w, h }));
    expect(reversed.compare.match).toBe(1);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test.skipIf(process.platform !== 'darwin')('a grayscale ICC capture is converted to sRGB before comparison', () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-compare-gray-'));
  const source = join(dir, 'gray.pgm'), screenshot = join(dir, 'gray.png'), reference = join(dir, 'ref.png');
  const profiles = '/System/Library/ColorSync/Profiles', w = 2, h = 2;
  try {
    writeFileSync(source, Buffer.concat([Buffer.from(`P5\n${w} ${h}\n255\n`), Buffer.alloc(w * h, 128)]));
    expect(spawnSync('sips', ['-s', 'format', 'png', '--embedProfile', join(profiles, 'Generic Gray Profile.icc'),
      source, '--out', screenshot]).status).toBe(0);
    expect(spawnSync('sips', ['--matchTo', join(profiles, 'sRGB Profile.icc'), screenshot, '--out', reference]).status).toBe(0);
    const gray = readFileSync(screenshot);
    expect(gray[25]).toBe(0);
    expect(readSrgbPng(screenshot).data).toEqual(decodePng(readFileSync(reference)).data);
    expect(readFileSync(screenshot)).toEqual(gray);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('rotated panel captures scale on image axes and compare against rotated layout boxes', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-rotated-capture-'));
  const logical = { x: 10, y: 40, w: 60, h: 30 };
  const cases = [
    [0, 120, 200, { x: 10, y: 40, w: 60, h: 30 }],
    [90, 200, 120, { x: 130, y: 10, w: 30, h: 60 }],
    [180, 120, 200, { x: 50, y: 130, w: 60, h: 30 }],
    [270, 200, 120, { x: 40, y: 50, w: 30, h: 60 }],
  ];
  const session = {
    host: 'linux',
    layout: async () => ({ viewport: { w: 120, h: 200 }, nodes: [{ id: 1, ...logical }] }),
    tree: async () => ({ nodes: [{ id: 1, type: 'View', props: { testId: 'card' } }] }),
  };
  const picture = (w, h, box, color) => {
    const data = new Uint8Array(w * h * 16).fill(255);
    for (let y = box.y * 2; y < (box.y + box.h) * 2; y++)
      for (let x = box.x * 2; x < (box.x + box.w) * 2; x++) data.set([...color, 255], (y * w * 2 + x) * 4);
    return encodePng({ width: w * 2, height: h * 2, data });
  };
  try {
    for (const [rotation, w, h, box] of cases) {
      const shot = { screenshot: join(dir, 'shot.png'), w, h, rotation };
      const reference = join(dir, 'ref.png');
      writeFileSync(shot.screenshot, picture(w, h, box, [0, 0, 0]));
      writeFileSync(reference, picture(w, h, box, [160, 0, 0]));
      const full = scaledScreenshot(shot, 2, 'linux');
      expect(full.shrunk).toBe(false);
      const scaled = scaledScreenshot(shot, 1, 'linux');
      expect([scaled.image.width, scaled.image.height]).toEqual([w, h]);
      expect(scaled.shrunk).toBe(true);
      expect(render('screenshot', shot)).toContain(`${w}×${h}`);
      const result = await compareOp(session, reference, async () => shot);
      expect(result.compare.regions.length).toBeGreaterThan(0);
      expect(result.text).toContain(`under card [${box.x},${box.y} ${box.w}×${box.h}]`);
      expect(await session.layout()).toEqual({ viewport: { w: 120, h: 200 }, nodes: [{ id: 1, ...logical }] });
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('bounded frame report and capture controls bypass legacy perf collection', async () => {
  const asked = [];
  const s = { op: async request => { asked.push(request); return { capture: true }; }, perf: () => { throw new Error('legacy sampler must stay off'); } };
  await perfOp(s, ['frames', 'report']);
  await perfOp(s, ['frames', 'capture', 'start', '120000']);
  await perfOp(s, ['frames', 'capture', 'stop']);
  expect(asked).toEqual([{ op: 'perf', frames: true, report: true }, { op: 'perf', frames: true, capture: 'start', durationMs: 120000 }, { op: 'perf', frames: true, capture: 'stop' }]);
  for (const args of [['frames', 'report', 'all'], ['frames', 'capture', 'start', '120001'], ['frames', 'capture', 'stop', '5'], ['frames', 'capture', 'start', 'NaN']]) {
    await expect(perfOp(s, args)).rejects.toThrow();
  }
});

test('health windows use finalized cursors and preserve the source without starting legacy collection', async () => {
  const requests = [], operations = [], cursor = { version: 1 };
  const s = { op: async request => { requests.push(request); return { cursor }; }, perf: () => { throw new Error('legacy sampler'); } };
  await perfOp(s, ['frames', 'health', 'scroll', 'during', 'tap list'], 'perf frames health scroll during "tap list"', async op => { operations.push(op); });
  expect(operations).toEqual(['tap list']);
  expect(requests).toEqual([{ op: 'perf', frames: true, health: true, source: 'scroll' }, { op: 'perf', frames: true, health: true, source: 'scroll', cursor }]);
  const stale = renderFrameHealthMetrics({ source: 'app', status: 'stale', observationAgeNs: '2000000000' }).split('\n')[0];
  expect(stale).toBe('frame health · app · stale · observation age 2000.0 ms · unqualified');
  expect(renderFrameHealthMetrics({ source: 'app', status: 'inactive', observationAgeNs: null })).toContain('observation age unknown');
  const text = renderFrameHealthMetrics({ source: 'app', status: 'observing', frames: { callbacks: '3', held: '1', intervals: '1', perSecond: 120,
    missedFrames: '1', requestedSlots: '3', p99BoundsNs: [8000000, 8500000] }, work: { records: '1', late: null, latenessUnknown: 'simulator-deadlines', pending: 1, overdue: null } });
  expect(text).toContain('late unknown (simulator-deadlines) · in flight 1, overdue unknown');
  expect(text).toContain('held 1 · frame intervals 1 · 120.00 FPS · missed 1 of 3 requested slots');
  expect(text).toContain('p99 8.00–8.50 ms');
  expect(text).toContain('Core Animation commits, input latency and GPU execution remain unmeasured');
  expect(text).toContain('assessments unavailable');
  const assessed = renderFrameHealthMetrics({ source: 'app', assessments: { policy: 'exact-frame-health-policy/2',
    cadence: { result: 'fail', reason: 'skipped-refreshes', evidence: 'callback-and-owner-work-proxies', predicates: { frameIntervals: '240', skippedRefreshes: '3', lateFrames: '1', overdueFrames: '0', unclassifiedIntervals: '0' } },
    target: { result: 'restricted', reason: 'unknown', evidence: 'callback-proxy', predicates: { requestedSlots: '480', missedFrames: '240', restrictedIntervals: '12' }, context: ['simulator'] },
    contentLatency: { result: 'insufficient-evidence', reason: 'content-lateness-unobserved', evidence: 'unavailable' } } }).split('\n');
  expect(assessed.slice(1, 4)).toEqual([
    'cadence fail · skipped-refreshes (callback-and-owner-work-proxies evidence) · frame intervals 240, skipped refreshes 3 · late frames 1, overdue 0 · across schedule changes 0',
    'target rate restricted · unknown (callback-proxy evidence) · requested slots 480, missed 240 · restricted intervals 12 · at read: simulator',
    'content latency insufficient-evidence · content-lateness-unobserved (unavailable evidence)']);
  requests.length = 0;
  const unobserved = { op: async request => {
    requests.push(request);
    if (requests.length === 1) { throw Object.assign(new Error('unobserved'), { reply: { error: 'native-scroll-unobserved' } }); }
    return { cursor };
  } };
  await perfOp(unobserved, ['frames', 'health', 'scroll', 'during'], 'perf frames health scroll during "tap list"', async () => {});
  expect(requests).toEqual(Array(2).fill({ op: 'perf', frames: true, health: true, source: 'scroll' }));
  requests.length = 0;
  await expect(perfOp(unobserved, ['frames', 'health', 'scroll'])).rejects.toThrow('unobserved');
});

test('Android live windows read their baseline once the lease lends the clock, and follow the clock it returns', async () => {
  const requests = [], cursor = { version: 3 };
  const s = { host: 'android', now: 500, op: async request => {
    requests.push(request);
    if (request.capture === 'start') return { capture: true, lent: true, clock: 500 };
    if (request.capture === 'stop') return { capture: false, lent: false, clock: 1700 };
    return request.cursor ? { available: true, source: request.source, window: { kind: 'delta' } } : { available: true, cursor };
  }, perf: () => { throw new Error('legacy sampler'); } };
  const reply = await perfOp(s, ['frames', 'live', '1']);
  expect([reply.source, reply.windowFrames.source]).toEqual(['app', 'window']);
  expect(renderFrameHealthMetrics(reply)).toContain('frame health · window');
  expect(requests.map(request => request.capture ?? `${request.cursor ? 'delta' : 'health'} ${request.source}`)).toEqual(['start', 'health app', 'health window', 'delta app', 'delta window', 'stop']);
  expect(s.now).toBe(1700);
  // A capture the host cannot lend (a production bake, collection off) reads nothing
  const refused = { host: 'android', op: async request => (request.capture ? { available: false, capture: false, reason: 'collection-disabled' } : {}) };
  expect((await perfOp(refused, ['frames', 'live', '1'])).reason).toBe('collection-disabled');
  await expect(perfOp(s, ['frames', 'live', '30001'])).rejects.toThrow();
  // A manual stop's clock is the driver's from then on
  await perfOp(s, ['frames', 'capture', 'stop']);
  expect(s.now).toBe(1700);
});

test('Apple live windows read their baseline once the lease holds, use a host-side wait and release their lease on errors', async () => {
  const requests = [], cursor = { version: 1 };
  let started = false;
  const s = { host: 'ios', op: async request => {
    requests.push(request);
    if (request.capture) { started = request.capture === 'start'; return { capture: started }; }
    if (request.cursor) throw new Error('disconnected');
    // An on-demand collector collects once the lease asks it to
    return started ? { available: true, cursor } : { available: false, reason: 'collection-disabled' };
  }, perf: () => { throw new Error('legacy sampler'); } };
  await expect(perfOp(s, ['frames', 'live', '1'])).rejects.toThrow('disconnected');
  expect(requests.map(request => request.capture ?? (request.cursor ? 'delta' : 'health'))).toEqual(['health', 'start', 'health', 'delta', 'stop']);
  expect(requests.some(request => request.op === 'clock')).toBe(false);
  await expect(perfOp(s, ['frames', 'live', '30001'])).rejects.toThrow();
});

test('compact reports expose measured stages and preserve unknown evidence', () => {
  const report = { format: 'exact.frame-health/2', available: true, qualification: 'unqualified', scope: { armed: true },
    retention: { overwrittenSinceClear: '7', expiredAtRead: 2 },
    columns: ['sequence', 'capture', 'generation', 'age_us', 'flags', 'target_offset_us', 'period_us', 'requested_period_us', 'gap_us', 'callback_us',
      'before_gap_us', 'before_callback_us', 'after_offset_us', 'after_gap_us', 'after_callback_us',
      'owner_queued_offset_us', 'owner_began_offset_us', 'owner_finished_offset_us', 'main_landed_offset_us',
      'apply_began_offset_us', 'apply_finished_offset_us', 'work_target_offset_us', 'operations', 'frame_start_offset_us'],
    hitches: [['12', '1', '0', 1000, 17, 8000, 8000, 8000, 24000, 1000, 8000, 500, null, null, null,
      -10000, -9000, -5000, -3000, -3000, -1000, 0, 40, null]] };
  const text = renderFrameHealthReport(report);
  expect(text).toContain('overwritten 7');
  expect(text).toContain('last observed apply ended 1.000 ms before event');
  expect(() => renderFrameHealthReport({ ...report, padding: 'x'.repeat(4000) })).toThrow();
  expect(text).toContain('gap 24.000 ms / scheduled 8.000 ms');
  expect(text).toContain('owner queue 1.000 ms · owner wall 4.000 ms · main wait 2.000 ms · apply 2.000 ms');
  expect(text).toContain('following gap/work unknown / unknown');
  expect(text).toContain('not causal attribution');
  expect(text).toContain('since reset: ? callbacks · frame intervals ? · missed unknown · late unknown\n  frame time unmeasured · work unmeasured');
  // Exact's frames as the card's Share gives them beside the screen's: every frame's timing since the reset, and the
  // other source
  const shared = { ...report, coreSinceReload: { callbacks: '600', frameIntervals: '599', missedFrames: '2', lateFrames: '3',
      frameTimeBoundsNs: { median: [16500000, 17000000], p99: [33000000, 33500000], maximum: [48000000, null] },
      workBoundsNs: { median: [4000000, 4500000], p99: [17000000, 17500000], maximum: [20000000, 20500000] } },
    otherSources: [{ source: 'ui-update', retainedEvents: 16 }], selection: "one-source; the card's Share gives ui-update's report beside it" };
  const sharedText = renderFrameHealthReport(shared);
  expect(sharedText).toContain('since reset: 600 callbacks · frame intervals 599 · missed 2 · late 3');
  expect(sharedText).toContain('frame time median 16.50–17.00 ms, p99 33.00–33.50 ms, maximum 48.00–∞ ms · work median 4.00–4.50 ms, p99 17.00–17.50 ms, maximum 20.00–20.50 ms');
  expect(sharedText).toContain("other sources: ui-update (16 retained) · one-source; the card's Share gives ui-update's report beside it");
  const powered = structuredClone(report);
  powered.hitches[0][4] += 2 ** 23 + 2 ** 16 + 2 ** 33 + 2 ** 34 + 2 ** 36;
  expect(renderFrameHealthReport(powered)).toContain('workload motion · thermal serious · low power true');
  expect(renderFrameHealthReport({ ...report, time: { clamped: true } })).toContain('Timing values were clamped');
  const packed = structuredClone(report);
  packed.hitches[0][4] += 64;
  expect(renderFrameHealthReport(packed)).toContain('owner queue unknown · owner wall unknown');
  expect(renderTrace(report)).toBe(text);
  expect(render('perf', report)).toBe(text);
  expect(() => renderFrameHealthReport({ ...report, hitches: Array(17).fill(report.hitches[0]) })).toThrow();
  expect(() => renderFrameHealthReport({ ...report, hitches: [['bad']] })).toThrow();
  const late = { ...report, hitches: [['13', '1', '0', 1000, 128, -4000, 0, 0, 0, 0, 0, 0, null, null, null,
    null, null, null, null, null, null, null, null, -12000]] };
  expect(renderFrameHealthReport(late)).toContain('frame work target overrun');
  expect(renderFrameHealthReport(late)).toContain('work 12.000 ms · budget 8.000 ms · finished 4.000 ms past deadline');
  late.hitches[0][4] |= 64;
  expect(renderFrameHealthReport(late)).toContain('work unknown · budget unknown · finished unknown past deadline');
});

test("the screen's report gives each late frame's work against its deadline, and its neighbours' work", () => {
  const report = { format: 'exact.frame-health/2', source: 'ui-update', available: true, qualification: 'unqualified', scope: { armed: true },
    retention: { overwrittenSinceClear: '37', expiredAtRead: 0 },
    columns: ['sequence', 'capture', 'generation', 'age_us', 'flags', 'target_offset_us', 'callback_us', 'before_callback_us', 'after_offset_us', 'after_callback_us',
      'waited_us', 'exact_us', 'card_us', 'layouts'],
    hitches: [['40', '1', '1', 1329860, 2 ** 43 + 2 ** 23 + 10, 10176, 39821, 3695, 39830, 24790, 6000, 30000, 821, 412],
      ['53', '1', '1', 531878, 2 ** 23 + 2, 12258, 13461, 10607, null, null, 0, null, 0, null]] };
  const text = renderFrameHealthReport(report);
  expect(text).toContain("the screen's UI updates against UIKit's deadlines");
  expect(renderFrameHealthReport({ ...report, coreSinceReload: { callbacks: '3640', lateFrames: '95', frameTimeBoundsNs: null,
    workBoundsNs: { median: [4000000, 4500000], p99: [17000000, 17500000], maximum: [62000000, 62500000] } } }))
    .toContain('since reset: 3640 updates · late 95\n  work median 4.00–4.50 ms, p99 17.00–17.50 ms, maximum 62.00–62.50 ms');
  expect(text).toContain('#40 / capture 1 / generation 1 · 1329.860 ms ago · commit seen past its deadline');
  expect(text).toContain("work 39.821 ms · deadline 10.176 ms after its work's effective start, the commit less its work · previous update's work 3.695 ms · next update's effective start 39.830 ms after this one's, work 24.790 ms");
  const waitedPast = structuredClone(report);
  waitedPast.hitches[0][5] = -1000;
  expect(renderFrameHealthReport(waitedPast)).toContain("work 39.821 ms · deadline 1.000 ms before its work's effective start");
  expect(text).toContain('next update unseen');
  const dragged = structuredClone(report);
  dragged.hitches[0][4] += 2 ** 36;
  expect(renderFrameHealthReport(dragged)).toContain('low power false · card dragged');
  expect(text).toContain('workload none at observation · asked by the scroll pump · thermal nominal');
  expect(text).toContain("asked by none of Exact's frame clock (UIKit or the system)");
  expect(text).toContain("of its work: Exact's host phases 30.000 ms · the card's 0.821 ms · the rest 9.000 ms · nodes laid out 412 · the main thread also waited 6.000 ms in the update");
  expect(text).toContain("of its work: Exact's host phases unknown · the card's 0.000 ms · the rest unknown · nodes laid out unknown · the main thread also waited 0.000 ms");
  expect(() => renderFrameHealthReport({ ...report, columns: report.columns.slice(1) })).toThrow();
  expect(() => renderFrameHealthReport({ ...report, source: 'exact-app-display-link' })).toThrow();
});

test('log rendering skips canvas error rows and preserves journal order', () => {
  const error = { canvas: 7, error: 'journal unavailable' };
  const row = lines => ({ canvas: 7, lines });
  expect(render('logs', { lines: ['host entry'], world: [error, row(['first']), error, row(['second']), { canvas: 8, lines: null }] }))
    .toBe('host entry\nworld first\nworld second');
  expect(render('logs', { lines: [], world: [error] })).toBe('(nothing new)');
});

test('a screenshot says what it shows that the app does not on lines of their own', () => {
  const text = render('screenshot', { screenshot: 'a.png', w: 402, h: 874, painted: [{ id: 9, testId: 'menu' }], paintedNote: 'the agent painted it' });
  expect(text).toBe('screenshot a.png · 402×874 · painted=[{"id":9,"testId":"menu"}]\n  NOTE: the agent painted it');
});

const record = { slots: { liked: true, draft: '' }, derives: { left: 2 }, resources: { groceries: [{ title: 'Eggs', done: false }, { title: 'Milk', done: true }], weather: { temp: 21 } }, mediaSession: { owner: null }, transport: { state: 'stopped' }, clock: 0 };
// A session whose views are `like` and `transport` (testIds); asking `state` of anything else is refused as a missing view, as
// the driver's is. A view's answer is the whole record, as every host's is for a view that is not a world.
const session = () => {
  const asked = [];
  return { asked, state: async (target) => {
    asked.push(target);
    if (target != null && target !== 'like' && target !== 'transport') throw new Error(`no view matches ${target} by testId, label or text; targets here: like, transport`);
    return record;
  } };
};

test('a view named like a section of the record reads that section, once', async () => {
  const s = session();
  expect(await stateOp(s, ['transport'])).toEqual({ state: 'stopped' }); // a sequencer's `transport` bar: 142 KB was the record
  expect(s.asked).toEqual(['transport']);
  expect(await stateOp(session(), ['transport.state'])).toBe('stopped');
});

test('a world\'s view keeps its own answer: it has no slots', async () => {
  const world = { tick: 3, entities: [{ name: 'transport' }] };
  expect(await stateOp({ state: async () => world }, ['transport'])).toBe(world);
});

test('a view keeps `state <testId>`; a state, derive, resource or field of the record reads by name and dotted path', async () => {
  expect(await stateOp(session(), [])).toBe(record);
  expect(await stateOp(session(), ['like'])).toBe(record); // a view: the host's own answer
  expect(await stateOp(session(), ['liked'])).toBe(true);
  expect(await stateOp(session(), ['left'])).toBe(2);
  expect(await stateOp(session(), ['weather'])).toEqual({ temp: 21 });
  expect(await stateOp(session(), ['weather.temp'])).toBe(21);
  expect(await stateOp(session(), ['groceries.1.done'])).toBe(true);
  expect(await stateOp(session(), ['mediaSession'])).toEqual({ owner: null });
  const s = session();
  await stateOp(s, ['like']);
  expect(s.asked).toEqual(['like']); // a view is read once, not looked up as a name
});

test('a name that is nothing is refused with the view\'s refusal, and what the state holds; a missing field says what is there', async () => {
  await expect(stateOp(session(), ['nope'])).rejects.toThrow(/^no view matches nope .*; nor is it a state, derive, resource or field of `state`: groceries, weather, left, liked, draft/);
  await expect(stateOp(session(), ['groceries.0.price'])).rejects.toThrow('state groceries.0 has no field "price" (its fields: title, done)');
  await expect(stateOp(session(), ['liked.x'])).rejects.toThrow('state liked has no field "x" (it is true)');
  await expect(stateOp(session(), ['groceries.7'])).rejects.toThrow('state groceries has no field "7"');
});

test('a release build\'s first trace says its frames were not measured yet, and keeps its sites', () => {
  const frames = { unmeasured: 'a release build measures frames from the first agent request or trace; this is the first',
    period: { ms: null, source: 'target' }, lifetime: { presented: 0, late: 0, missed: 0, overruns: 0, segments: 0 }, window: {}, late: [], records: [] };
  const text = renderTrace({ identity: { host: 'ios', app: 'euxy' }, frames, journal: { lines: [] }, perf: { seq: 1, clock: 0, incarnation: 1, sites: [] } });
  expect(text).toContain(`frames not measured: ${frames.unmeasured}`);
  expect(text).not.toContain('presented 0');
});

// LLP 1142 D1, D2: a late frame's phases, and the build to look for when no map fits.
test('a late frame names its phases, and a trace no map fits names the host build', () => {
  const late = { t: 41210, interval: 16.67, missed: 1, overrun: 17, seq: null, batches: 2, apply: 0.3,
    phases: [{ phase: 'text', ms: 4.1, segments: 12 }, { phase: 'rows', ms: 9.4, segments: 3 }], unattributed: 3.17 };
  const frames = { period: { ms: 8.33, source: 'target' }, lifetime: { presented: 9, late: 1, missed: 1, overruns: 1, segments: 1 }, window: {}, late: [late], records: [] };
  const text = renderTrace({ identity: { host: 'macos', app: 'excord', hostBuild: { commit: 'abcdef1234567890', dirty: true, machine: 'M5' } }, frames, journal: { lines: [] },
    plan: 'ab'.repeat(32), perf: { plan: 'ab'.repeat(32), seq: 1, clock: 0, incarnation: 1, sites: [{ site: 4, source: { status: 'unavailable' } }] } });
  expect(text).toContain('no transaction range · 2 batches');
  expect(text).toContain('of its 16.67 ms: rows 9.4 (3) · text 4.1 (12) · unattributed 3.17');
  expect(text).toContain('host built from abcdef123456 (dirty) on M5');
  expect(text).toContain('no map here fits plan abababababab: pass --plan');
});

test('ink traces retain phase and coverage information without inventing frame joins', () => {
  const text = renderTrace({ identity: { host: 'apple-painted' }, presented: [1, 2], dropped: 3,
    traceEvents: [{ cat: 'ink', name: 'paint walk', dur: 1000 }, { cat: 'ink', name: 'paint walk', dur: 2000 },
      { cat: 'ink', name: 'presented', dur: 0 }] });
  expect(text).toContain('2 presented timestamps, 3 intervals/marks, 3 dropped');
  expect(text).toContain('inclusive phases, not additive; idle gaps are not classified as late');
  expect(text).toContain('paint walk: 2 spans · total 3.000 ms · p99 2.000 ms');
  expect(text).not.toContain('world trace');
});

test('--plan finds plans with a map beside them in a directory, and refuses one with none', () => {
  const dir = mkdtempSync(join(tmpdir(), 'plan-'));
  try {
    mkdirSync(join(dir, 'bake', 'dev'), { recursive: true });
    writeFileSync(join(dir, 'bake', 'dev', 'macos.plan.map.json'), '{}');
    expect(planLocators(dir)).toEqual([join(dir, 'bake', 'dev', 'macos.plan')]);
    expect(planLocators(join(dir, 'x.plan.map.json'))).toEqual([join(dir, 'x.plan')]);
    expect(() => planLocators(join(dir, 'bake', 'dev', 'empty-dir-does-not-exist'))).toThrow();
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('perf during subtracts each handler\'s dispatches and drops the ones that did not run', () => {
  const read = (n) => ({ plan: 'p', incarnation: 1, seq: n, sites: [], handlers: [{ site: 3, event: 'hover in', dispatched: n, committed: n }, { site: 5, event: 'press', dispatched: 1, committed: 0 }] });
  expect(() => perfDelta({...read(2), generation:1}, {...read(60), generation:3})).toThrow('generation 1 → 3');
  expect(perfDelta(read(2), read(60)).handlers).toEqual([{ site: 3, event: 'hover in', dispatched: 58, committed: 58 }]);
});

test('world perf during refuses replacement even when tick and restart counters match', async () => {
  const before = { tick: 12, restarted: 0, spanTicks: 4, incarnation: 'module:7', generation: 1, spans: [] };
  for (const [changed, reason] of [
    [{ incarnation: 'module:8' }, 'world incarnation'],
    [{ incarnation: 'replacement:7' }, 'world incarnation'],
    [{ generation: 2 }, 'recording generation'],
  ]) {
    let current = before;
    const s = { perf: async () => current };
    await expect(perfOp(s, ['world:world', 'during'], 'perf world:world during "clock +0"', async () => {
      current = { ...before, ...changed };
    })).rejects.toThrow(reason);
  }
});

test('world perf carries its recording cursor through the session and keeps valid spans', async () => {
  const asked = [], spans = { incarnation: 'module:7', generation: 2, spanTicks: 4, spans: [{ name: 'tick.other', count: 1 }] };
  const s = await open({ reuse: { host: 'web', browser: 'chrome', launchFacts: launchFacts({}), reset() {},
    async ask(req) {
      if (req.op === 'tree') return { nodes: [{ id: 1, props: { testId: 'world' }, depth: 0 }] };
      asked.push(req);
      return { world: { tick: 12, restarted: 0, perf: { tickSpans: spans } } };
    },
  } });
  const got = await perfOp(s, ['world:world', 'during'], 'perf world:world during "clock +0"', async () => {});
  expect(asked).toEqual([
    { op: 'state', id: 1, world: true, perf: true },
    { op: 'state', id: 1, world: true, perf: true, span_since: { incarnation: 'module:7', generation: 2, ticks: 4 } },
  ]);
  expect(got).toEqual({ target: 'world:world', tick: 12, restarted: 0, ...spans,
    from: { tick: 12, incarnation: 'module:7', generation: 2, spanTicks: 4 } });
  expect(renderPerf(got)).toContain('world incarnation module:7 · recording generation 2');
  delete spans.generation;
  await expect(s.perf('world:world')).rejects.toThrow('names no world incarnation or recording generation');
});

test('state world events uses the world seam and an optional type filter', async () => {
  const calls = [], s = {state: async (...args) => { calls.push(args); return {events:[]}; }};
  await stateOp(s, ['world','events','Hit']);
  expect(calls[0][0]).toBe('world');
  expect(calls[0][4]).toEqual({world:true, events:true, event_type:'Hit'});
  await stateOp(s, ['world','events']);
  expect(calls[1][4]).toEqual({world:true, events:true});
});

// A target covered by what may leave on a timer the frozen clock never reaches (euxy FRICTION 9): the refusal names the
// tasks still waiting and the step that runs them; with none waiting it is as it was.
test('a covered target\'s refusal names the tasks waiting on the clock', async () => {
  const covered = (tasks, clock = 0, location = 'its middle') => tapRefusal({ state: async () => ({ clock, tasks }), tree: async () => ({ nodes: [] }) }, 'go', new Error(`tap #333: node #6 covers ${location}`));
  expect((await covered({ boot: 1, splash: 900, charge: null })).message).toBe('tap #333: node #6 covers its middle; the agent\'s clock stands at 0 ms, and the app\'s tasks wait on it (`boot` at 1 ms, `splash` at 900 ms): if what covers it leaves on a timer, `clock +900` runs them');
  expect((await covered({ splash: 900 }, 0, 'the requested point')).message).toContain('clock +900');
  expect((await covered({ splash: 900 }, 1000)).message).toBe('tap #333: node #6 covers its middle');
  expect((await covered({})).message).toBe('tap #333: node #6 covers its middle');
});

// A task due a commit later (an `after(1, …)` an answer armed, euxy FRICTION 7) is what `clock settle` runs and
// `clock data` names; one due later, one spent and one past are not.
test('the tasks due a commit later are those within 1 ms of the clock', async () => {
  const session = { state: async () => ({ tasks: { importLink: 1001, later: 1002, spent: null, past: 999, now: 1000, adopt: 1000.5 } }) };
  expect(await nextCommitTasks(session, 1000)).toEqual([['adopt', 1000.5], ['importLink', 1001]]);
  expect(await nextCommitTasks(session, 2000)).toEqual([]);
});

// Past its 16 rounds, `clock settle` is not settled while a task is still due a commit later, and names it.
test('a settle that runs out of rounds says which tasks are still due', () => {
  const r = settleBound([['chain', 17]]);
  expect([r.settled, r.reason, r.tasks]).toEqual([false, 'tasks', { chain: 17 }]);
  expect(r.diagnostic).toContain('`chain` is due again at 17 ms');
});

test('work deltas retain scope and refuse reset measurement windows', () => {
  const read = n => ({plan:'p',incarnation:1,seq:n,sites:[],work:{since:4,scope:'session',timebase:'runner-clock-ms',counts:{kernelLayouts:n}},hostWork:{since:8,scope:'process',timebase:'media-clock-ms',counts:{ownerSync:n*2}}});
  const delta = perfDelta(read(3), read(9));
  expect(delta.work.counts.kernelLayouts).toBe(6);
  expect(delta.hostWork.counts.ownerSync).toBe(12);
  const reset = read(10); reset.hostWork.since = 9;
  expect(() => perfDelta(read(3), reset)).toThrow('measurement coverage changed');
  // Counting that stopped and started again between the reads, with the same start, gives no host difference either
  const resumed = read(10); resumed.hostWork.interval = 2;
  const broken = perfDelta({ ...read(3), hostWork: { ...read(3).hostWork, interval: 1 } }, resumed);
  expect(broken.work.counts.kernelLayouts).toBe(7);
  expect(broken.hostWork.unmeasured).toContain('stopped and started again');
  // One read says when host work is not being counted
  expect(renderPerf({ ...read(3), hostWork: { ...read(3).hostWork, measured: false } })).toContain('hostWork (counting stopped; totals until then)');
  expect(renderPerf({ ...read(3), hostWork: { ...read(3).hostWork, since: null, measured: false } })).toContain('hostWork: no host work measured');
  expect(() => perfDelta(read(9), read(3))).toThrow('seq went back');
  // Host work a read did not count gives no difference, and the sites' work still does
  const uncounted = read(9); uncounted.hostWork = { ...uncounted.hostWork, since: null, measured: false, counts: { ownerSync: 0 } };
  const kept = perfDelta({ ...read(3), hostWork: { ...read(3).hostWork, since: null, measured: false, counts: { ownerSync: 0 } } }, uncounted);
  expect(kept.work.counts.kernelLayouts).toBe(6);
  expect(kept.hostWork.counts).toBeUndefined();
  expect(kept.hostWork.unmeasured).toContain('EXACT_SAMPLE_FRAMES=0');
  expect(renderPerf(kept)).toContain('hostWork: not counted at the first read');
});

test('resource declarations require the state reply’s own plan digest', async () => {
  const {identifyResources} = await import('./agent-inspect.mjs');
  const maps = {get: d => d === 'new' ? {resources:{inbox:{file:'app.contract',line:7,col:3,end_col:8,component:'App'}}} : null};
  const reply = digest => ({planDigest:digest,resourceStatus:{inbox:{resource:1,source:'Inbox'}}});
  expect(identifyResources(reply('new'), maps).resourceStatus.inbox.declaration).toMatchObject({status:'compatible',file:'app.contract',line:7});
  expect(identifyResources(reply('old'), maps).resourceStatus.inbox.declaration.status).toBe('unavailable');
  expect(identifyResources(reply(undefined), maps).resourceStatus.inbox.declaration.status).toBe('unavailable');
});

test('resource declarations refuse incomplete or malformed source spans', async () => {
  const {identifyResources} = await import('./agent-inspect.mjs');
  const valid = {file:'app.contract', line:7, col:3, end_col:8, component:'App'};
  for (const bad of [{end_col:undefined}, {end_col:2}, {end_col:3.5}, {component:undefined}, {line:Number.MAX_SAFE_INTEGER+1}]) {
    const maps = {get: () => ({resources:{inbox:{...valid,...bad}}})};
    const reply = {planDigest:'same',resourceStatus:{inbox:{resource:1,source:'Inbox'}}};
    expect(identifyResources(reply, maps).resourceStatus.inbox.declaration.status).toBe('unavailable');
  }
});

test('the live world row shows reported hook work and leaves absent measurements blank', () => {
  const report = world => render('perf', { period: { ms: 16.7 }, lifetime: {}, world });
  const perf = { ticksPerFrame: { max: 2, count: 1 } };
  const prepare = { p50: 0.2, p95: 0.3, p99: 0.4, mean: 0.25, count: 4 };
  const hooks = { cpuMs: { prepare }, frame: {
    draws: { max: 3, count: 1 }, triangles: { max: 36, count: 1 }, uploadBytes: { max: 0, count: 1 },
  } };
  expect(report([{ canvas: 7, perf, renderHooks: hooks }])).toContain(
    ' · hooks prepare p50 0.2 ms p95 0.3 ms p99 0.4 ms mean 0.25 ms · draws max 3 · triangles max 36 · upload max 0 B · ticks/frame max 2');
  expect(report([{ canvas: 7, perf: {}, renderHooks: { frame: null } }])).toContain(
    ' · hooks prepare — · draws max — · triangles max — · upload max — · ticks/frame max —');
  expect(report([{ canvas: 7, perf, renderHooks: { frame: { draws: { max: 0, count: 0 } } } }])).toContain(' · draws max —');
  expect(report([{ canvas: 7, perf }])).not.toContain(' · hooks prepare');
});

// LLP 1144 D3: a scroll handler that changed the tree on every event of a fling is said once, with what to do; one that
// commits rarely, or a press, is only counted.
test('perf names a scroll handler that commits on every event', () => {
  const r = { target: 'transcript', seq: 9, clock: 0, incarnation: 1, sites: [], handlers: [
    { site: 4, event: 'scroll', dispatched: 180, committed: 180 }, { site: 5, event: 'scroll', dispatched: 180, committed: 3 }, { site: 6, event: 'press', dispatched: 40, committed: 40 }] };
  const text = render('perf', r);
  expect(text.match(/each scroll event changed the tree, and each was a runner turn/g)?.length).toBe(1);
  expect(text).toContain('scroll at site 4: 180 dispatched, 180 changed the tree\n    each scroll event');
  expect(text).not.toContain('each press event');
});

// LLP 1146 D3: each resource's asks between two reads; a host that counts none has no `resources`.
test('perf … during subtracts each resource\'s asks', () => {
  const read = (asked) => ({ plan: 'p', incarnation: 1, seq: asked, clock: 0, sites: [], resources: [{ name: 'channels', asked }, { name: 'servers', asked: 4 }] });
  expect(perfDelta(read(2), read(8)).resources).toEqual([{ name: 'channels', asked: 6 }]);
  const bare = { plan: 'p', incarnation: 1, seq: 1, clock: 0, sites: [] };
  expect(perfDelta(bare, bare).resources).toBeUndefined();
});

test('perf deltas match list members through reordering and removal', () => {
  const member = (id, asked) => ({ name: 'items', member: `items[${id}]`, asked });
  const read = resources => ({ plan: 'p', incarnation: 1, seq: 1, clock: 0, sites: [], resources });
  const before = read([member(1, 1), member(2, 5)]);
  expect(perfDelta(before, read([member(2, 5), member(1, 2)])).resources).toEqual([member(1, 1)]);
  expect(perfDelta(before, read([member(1, 2), member(3, 1)])).resources).toEqual([member(1, 1), member(3, 1)]);
});

test('layout shows what a pressed paint shows, beside the computed base', () => {
  const lines = render('layout', { viewport: { w: 400, h: 300 }, clock: 0, nodes: [], node: { id: 3, type: 'View', style: {}, press_shown: { opacity: '0.4', backgroundColor: 'rgb(0, 0, 255)', color: 'rgb(255, 0, 0)' } } });
  expect(lines).toContain('press shows opacity=0.4 background="rgb(0, 0, 255)" color="rgb(255, 0, 0)"');
});

test('a scroll track starts on a node, keeps its cursor, and its stop joins the last page', async () => {
  const requests = [];
  const fmt = 'exact.frame-health.track/1', columns = ['t_us', 'interval_us', 'missed', 'offset_cpt', 'phase'];
  let written = 2, stopped = false;
  const rowAt = i => [i * 8333, i ? 8333 : 0, 0, (i + 1) * 100, 'd'];
  const s = { host: 'ios', target: async name => ({ id: name === 'list' ? 7 : 0 }), op: async request => {
    requests.push(request);
    if (request.track === 'start') { written = 2; stopped = false; return { format: fmt, track: true, node: 7, leaseMs: request.durationMs, capacity: 4096, replaced: false }; }
    if (stopped) return { format: fmt, track: false, reason: 'no-track' };
    const from = Number(request.cursor ?? 0), to = Math.min(written, from + 1);
    if (request.track === 'stop') { stopped = true; return { format: fmt, columns, node: 7, rows: [...Array(written - from).keys()].map(k => rowAt(from + k)), cursor: String(written), more: false, dropped: 0, period_us: 16667, stopped: true }; }
    return { format: fmt, columns, node: 7, rows: from < to ? [rowAt(from)] : [], cursor: String(to), more: to < written, dropped: request.cursor === undefined ? 3 : 0, period_us: 16667 };
  } };
  await perfOp(s, ['frames', 'track', 'start', 'list', '5000']);
  expect(requests[0]).toEqual({ op: 'perf', frames: true, track: 'start', node: 7, durationMs: 5000 });
  requests.length = 0;
  const first = await perfOp(s, ['frames', 'track', 'read']);
  expect(first.rows.map(row => row[3])).toEqual([100, 200]);
  expect(first.dropped).toBe(3);
  written = 3;
  const second = await perfOp(s, ['frames', 'track', 'read']);
  expect(second.rows.map(row => row[3])).toEqual([300]);
  expect(requests.map(request => request.cursor)).toEqual([undefined, '1', '2']);
  written = 5; // two rows land; the read takes one more page, then rows arrive before the stop
  requests.length = 0;
  const origOp = s.op;
  s.op = async request => { const reply = await origOp(request); if (request.track === 'read' && !reply.more) written = 6; return reply; };
  const last = await perfOp(s, ['frames', 'track', 'stop']);
  expect(last.rows.map(row => row[3])).toEqual([400, 500, 600]);
  expect(last.stopped).toBe(true);
  expect(last.more).toBe(false);
  expect(requests.at(-1)).toMatchObject({ track: 'stop' });
  expect(renderPerf(last)).toContain('3 rows');
  // After the stop, no track: a read surfaces it, rendered.
  const none = await perfOp(s, ['frames', 'track', 'read']);
  expect(none).toMatchObject({ track: false, reason: 'no-track' });
  expect(renderPerf(none)).toContain('no track is leased');
  expect(renderPerf({ format: fmt, track: true, node: 7, leaseMs: 5000, capacity: 4096, replaced: true })).toContain('replaced');
  expect(renderPerf({ format: fmt, available: false, track: false, reason: 'virtual-clock' })).toContain('unavailable: virtual-clock');
  await expect(perfOp(s, ['frames', 'track', 'start', 'list', '120001'])).rejects.toThrow();
  await expect(perfOp(s, ['frames', 'track', 'start'])).rejects.toThrow();
  await expect(perfOp(s, ['frames', 'track', 'read', 'more'])).rejects.toThrow();
});

test('a scroll track that ends between pages surfaces no-track, not a partial page saying more', async () => {
  const fmt = 'exact.frame-health.track/1', columns = ['t_us', 'interval_us', 'missed', 'offset_cpt', 'phase'];
  const s = { host: 'ios', op: async request => request.cursor === undefined
    ? { format: fmt, columns, node: 7, rows: [[0, 0, 0, 100, 'd']], cursor: '1', more: true, dropped: 0, period_us: 16667 }
    : { format: fmt, track: false, reason: 'no-track' } };
  const read = await readTrack(s);
  expect(read).toMatchObject({ track: false, reason: 'no-track' });
  expect(read.rowsBeforeEnd).toHaveLength(1);
  expect(read.more).toBeUndefined();
});

test('a scroll track start by view id sends no tree, and cursors are kept per app session', async () => {
  const fmt = 'exact.frame-health.track/1', columns = ['t_us', 'interval_us', 'missed', 'offset_cpt', 'phase'];
  const requests = [], written = { A: 5, B: 2 };
  const s = { host: 'macos', session: 'A', target: async () => { throw new Error('a view id needs no tree'); }, op: async request => {
    requests.push({ ...request, session: s.session });
    if (request.op !== 'perf') throw new Error(`unexpected ${request.op}`);
    if (request.track === 'start') return { format: fmt, track: true, node: request.node, leaseMs: 30000, capacity: 4096, replaced: false };
    const from = Number(request.cursor ?? 0), n = written[s.session];
    return { format: fmt, columns, node: 7, rows: [...Array(Math.max(0, n - from)).keys()].map(k => [k, 0, 0, (from + k) * 100, 'd']), cursor: String(n), more: false, dropped: 0, period_us: 8333 };
  } };
  await perfOp(s, ['frames', 'track', 'start', '42']);
  expect(requests).toEqual([{ op: 'perf', frames: true, track: 'start', node: 42, durationMs: 30000, session: 'A' }]);
  s.session = 'B';
  await perfOp(s, ['frames', 'track', 'start', '43']);
  s.session = 'A';
  expect((await perfOp(s, ['frames', 'track', 'read'])).rows).toHaveLength(5);
  s.session = 'B';
  const b = await perfOp(s, ['frames', 'track', 'read']);
  expect(b.rows).toHaveLength(2);
  expect(requests.filter(r => r.track === 'read').map(r => [r.session, r.cursor])).toEqual([['A', undefined], ['B', undefined]]);
  s.session = 'A'; written.A = 6;
  expect((await perfOp(s, ['frames', 'track', 'read'])).rows.map(row => row[3])).toEqual([500]);
  expect(requests.at(-1)).toMatchObject({ session: 'A', cursor: '5' });
});

test('a stop freezes the track and the driver reads a multi-page tail to the end, dropped exact', async () => {
  const fmt = 'exact.frame-health.track/1', columns = ['t_us', 'interval_us', 'missed', 'offset_cpt', 'phase'];
  const requests = [];
  let frozen = false, released = false;
  let written = 7; const page = 2, oldest = 1; // one row overwritten before any read
  const s = { host: 'ios', session: null, op: async request => {
    requests.push(request);
    if (released) return { format: fmt, track: false, reason: 'no-track' };
    if (request.track === 'stop') { written = 13; frozen = true; } // six rows land between the last read and the stop
    const asked = Number(request.cursor ?? 0), from = Math.max(asked, oldest), to = Math.min(written, from + page);
    const more = to < written;
    if (frozen && !more) released = true;
    return { format: fmt, columns, node: 7, rows: [...Array(to - from).keys()].map(k => [from + k, 0, 0, (from + k) * 100, 'd']),
      cursor: String(to), more, dropped: from - Math.min(asked, from), period_us: 16667, ...(frozen ? { stopped: true } : {}) };
  } };
  // The stop's own tail is three pages: its first in the stop's reply, the rest read to the end.
  const out = await perfOp(s, ['frames', 'track', 'stop']);
  expect(out.rows.map(row => row[0])).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  expect(out.dropped).toBe(1);
  expect(out.more).toBe(false);
  expect(out.stopped).toBe(true);
  expect(released).toBe(true);
  expect(requests.map(r => [r.track, r.cursor])).toEqual([['read', undefined], ['read', '3'], ['read', '5'], ['stop', '7'], ['read', '9'], ['read', '11']]);
  expect(renderPerf(out)).toContain('12 rows');
});

test("tree shows Exact's picture-in-picture window on the floating image's row (LLP 1042 §9.1)", () => {
  const window = { presentation: 'window', title: 't3code://app', open: true, frame: [1051, 683, 284, 178], controls: ['minimize', 'back', 'close'], controlsShown: true };
  const text = render('tree', { epoch: 1, incarnation: 1, clock: 0, nodes: [{ id: 7, depth: 0, type: 'Image', props: { testId: 'pip' }, pictureInPicture: window }] });
  expect(text.split('\n')[1]).toBe('Image#7 [pip] pictureInPicture{window "t3code://app" open at 1051,683,284,178 controls minimize,back,close shown}');
});

test('tree shows what a node\'s drag carries, each named file with its name (LLP 1094.000 D10, D14)', () => {
  const props = { testId: 'card-1016', draggable: true, dataTransferFiles: 'assets/apple/1016.jpg\nassets/apple/1017.jpg', dataTransferNames: 'Mount Fuji.jpg\n', dataTransferText: 'Mount Fuji' };
  const text = render('tree', { epoch: 1, incarnation: 1, clock: 0, nodes: [{ id: 7, depth: 0, type: 'View', props }, { id: 8, depth: 1, type: 'View', props: { testId: 'off', draggable: false, dataTransferText: 'x' } }] });
  expect(text.split('\n').slice(1)).toEqual([
    'View#7 [card-1016] drag{image/jpeg assets/apple/1016.jpg as "Mount Fuji.jpg", image/jpeg assets/apple/1017.jpg, text/plain "Mount Fuji"}',
    '  View#8 [off]',
  ]);
  // A granted path holding a control character is quoted with its escapes, never written raw to the terminal
  const tabbed = render('tree', { epoch: 1, incarnation: 1, clock: 0, nodes: [{ id: 9, depth: 0, type: 'View', props: { draggable: true, dataTransferFiles: 'app:/data/a\tb.txt\napp:/data/c\u007fd.txt' } }] });
  expect(tabbed.split('\n')[1]).toBe('View#9 drag{text/plain "app:/data/a\\tb.txt", text/plain "app:/data/c\\u007fd.txt"}');
});

test("a world's perf prints its counters; only `state <canvas> draws` is a draw list (#207)", () => {
  // `state world.0.perf`: there `draws` is the last frame's draw count.
  const perf = { wallClock: true, pixels: [1280, 720], draws: 15, instances: 11, triangles: 5425 };
  expect(render('state', perf, { name: 'world.0.perf' }).split('\n')).toEqual(['wallClock true', 'pixels [1280,720]', 'draws 15', 'instances 11', 'triangles 5425']);
  const draws = { tick: 4, hash: '0x1', draws: [{ pass: 'opaque', draw: 'mesh', winding: 'ccw', writes: 'color' }] };
  expect(render('state', draws, { name: 'world', look: true })).toBe('tick 4 · hash 0x1\nopaque        · mesh · ccw · writes color');
});

test('trace --pid looks for a sandboxed Mac app\'s marker in its container (LLP 1030.005 D4)', async () => {
  const sandbox = '<plist><dict><key>com.apple.security.app-sandbox</key><true/></dict></plist>';
  const run = (signed) => (cmd, args) => ({ stdout: cmd === 'ps' ? (args[1] === 'comm=' ? '/b/Probe.app/Contents/MacOS/Probe\n' : 'Sat Nov 14 19:00:00 2026\n')
    : cmd === 'codesign' ? signed : cmd === 'plutil' ? 'com.example.probe\n' : cmd === 'getconf' ? '/var/folders/x/T/\n' : '' });
  await expect(pidTrace(4242, () => '/nowhere', run(sandbox))).rejects.toThrow(`no ${join(homedir(), 'Library/Containers/com.example.probe/Data/tmp/exact-trace-4242.ready')}`);
  await expect(pidTrace(4242, () => '/nowhere', run('<plist><dict/></plist>'))).rejects.toThrow('no /var/folders/x/T/exact-trace-4242.ready');
});


test('logs retain session tags and read a replacement journal from its start', async () => {
  let generation = 1, lines = ['first', 'second'];
  const calls = [];
  const carrier = {
    host: 'web', browser: 'chrome', hostLines: [], launchFacts: launchFacts({}), reset() {},
    async ask(req) {
      calls.push(req);
      return {
        generation, epoch: generation, incarnation: 1, clock: 0,
        from: Math.min(req.since, lines.length), next: lines.length, lines: lines.slice(req.since),
      };
    },
  };
  const s = await open({ reuse: carrier });
  expect((await s.logs()).generation).toBe(1);
  generation = 2;
  lines = ['replacement generation 2'];
  const reply = await s.logs();
  expect(reply.generation).toBe(2);
  expect(reply.epoch).toBe(2);
  expect(reply.lines).toEqual(lines);
  expect(calls.map(c => c.since)).toEqual([0, 2, 0]);
});
