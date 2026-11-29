#!/usr/bin/env bun
// The scroll render bench (LLP 1144 D6, D7), on an iOS simulator.
//   bun bench/scroll-render/run.mjs known [--sim <udid>] [--bundle <Scroll Render.app>]
// `known` holds the scroll-feel recorder's render inventory (host/apple/feel/render.m) and a stopped recording's
// (RenderInventoryIOS.swift) to one vocabulary on the screen of known counts (app.contract): it launches the app
// with the recorder taking inventories at rest, waits for the trace of the recording the screen makes of itself,
// reads the recorder's inventory, and fails unless the two agree with each other and with the screen's features.
// Without --sim it makes a simulator on the pinned device and runtime and deletes it after; without --bundle it
// builds the app from this checkout. It writes trace.jsonl, recording.json and known.json to its output directory.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import process from 'node:process';
import { recorderEnv } from '../../host/apple/feel/probe.mjs';

const HERE = import.meta.dirname, ROOT = resolve(HERE, '../..');
const USAGE = 'usage: bun bench/scroll-render/run.mjs known [--sim <udid>] [--bundle <Scroll Render.app>]';
/** The device and runtime the baselines are for */
export const PINNED = { device: 'com.apple.CoreSimulator.SimDeviceType.iPhone-Duo', runtime: 'com.apple.CoreSimulator.SimRuntime.iOS-27-1' };
const APP_ID = JSON.parse(readFileSync(join(HERE, 'app.json'), 'utf8')).id;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The features the screen of known counts has (app.contract): the box shadow's mask beside the mask image, and no
 * `shadow`, since Exact casts a box shadow through a path */
export const KNOWN_FEATURES = { mask: 2, group: 1, shadow: 0, corner: 1, filter: 0, rasterize: 0, material: 1 };

/** Where the recorder's inventory and the stopped recording's differ, and where either differs from the screen's
 * known features or finds no backdrop layer in its material: a list of sentences, empty when they agree. */
export function agreement(recorded, stopped, known = KNOWN_FEATURES) {
  const out = [];
  for (const key of ['mounted', 'layers', 'bounds']) {
    if (recorded[key] !== stopped[key]) out.push(`${key}: the recorder counts ${recorded[key]}, the stopped recording ${stopped[key]}`);
  }
  for (const [name, count] of Object.entries(known)) {
    const a = recorded.features?.[name], b = stopped.features?.[name];
    if (JSON.stringify(a) !== JSON.stringify(b)) out.push(`features.${name}: the recorder counts ${JSON.stringify(a)}, the stopped recording ${JSON.stringify(b)}`);
    if (a?.[0] !== count) out.push(`features.${name}: the screen has ${count}, the recorder counts ${a?.[0]}`);
  }
  for (const name of ['backdrop', 'portal']) {
    const a = recorded.private?.[name], b = stopped.private?.[name];
    if (JSON.stringify(a) !== JSON.stringify(b)) out.push(`private.${name}: the recorder counts ${JSON.stringify(a)}, the stopped recording ${JSON.stringify(b)}`);
  }
  // Only a class name tells a backdrop layer: on a runtime where the recorder finds none in a material, it is blind
  if (!Array.isArray(recorded.private?.backdrop) || recorded.private.backdrop[0] < known.material) {
    out.push(`private.backdrop: the recorder finds ${JSON.stringify(recorded.private?.backdrop)} under ${known.material} material; this runtime's backdrop layer is not CABackdropLayer`);
  }
  return out;
}

function run(bin, args, { env, timeout = 60_000, allowFailure = false } = {}) {
  const r = spawnSync(bin, args, { encoding: 'utf8', env: { ...process.env, ...env }, timeout });
  if (r.status !== 0 && !allowFailure) {
    throw new Error(`${bin} ${args.slice(0, 2).join(' ')} failed: ${(r.stderr || r.stdout || r.error?.message || `exit ${r.status}`).trim().split('\n').slice(-3).join(' ')}`);
  }
  return r.stdout?.trim() ?? '';
}
const simctl = (args, options) => run('xcrun', ['simctl', ...args], options);

/** The app built for the simulator from this checkout: its bundle's path */
function build(out) {
  const log = join(out, 'build.log');
  const r = spawnSync('bun', ['host/apple/build.mjs', '--ios', '--no-install', '--extensions', 'none', '--json'], {
    cwd: ROOT, encoding: 'utf8', timeout: 20 * 60_000, env: { ...process.env, EXACT_APP_DIR: HERE, EXACT_FEEDBACK: '0' },
  });
  writeFileSync(log, `${r.stdout ?? ''}${r.stderr ?? ''}`);
  const line = (r.stdout ?? '').split('\n').findLast((l) => l.startsWith('{"path":'));
  if (r.status !== 0 || !line) throw new Error(`building the bench app failed; see ${log}`);
  return JSON.parse(line).path;
}

/** The trace lines of `kind` so far */
const lines = (path, kind) => existsSync(path) ? readFileSync(path, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((l) => l.k === kind) : [];

async function until(what, ms, read) {
  for (const end = Date.now() + ms; ; await sleep(100)) {
    const value = read();
    if (value) return value;
    if (Date.now() > end) throw new Error(`${what} within ${ms / 1000} s`);
  }
}

async function known({ sim, bundle }) {
  const out = resolve(ROOT, 'target/scroll-render', `known-${new Date().toISOString().replace(/[:.]/g, '-')}`);
  mkdirSync(out, { recursive: true });
  const made = !sim;
  const udid = sim ?? simctl(['create', 'Exact Scroll Render', PINNED.device, PINNED.runtime]);
  try {
    simctl(['boot', udid], { allowFailure: true });
    simctl(['bootstatus', udid, '-b'], { timeout: 300_000 });
    const app = bundle ?? build(out);
    simctl(['install', udid, app], { timeout: 120_000 });
    const tmp = join(simctl(['get_app_container', udid, APP_ID, 'data']), 'tmp');
    for (const name of existsSync(tmp) ? readdirSync(tmp) : []) if (name.startsWith('trace-recording-')) rmSync(join(tmp, name));
    const trace = join(out, 'trace.jsonl');
    const env = Object.fromEntries(Object.entries(recorderEnv(trace, { render: 'rest' })).map(([k, v]) => [`SIMCTL_CHILD_${k}`, v]));
    simctl(['launch', '--terminate-running-process', udid, APP_ID], { env });
    // The screen records itself from 1.5 s to 3 s after it mounts; its trace is saved as the recording stops
    const saved = await until('the screen saved no recording', 30_000, () => existsSync(tmp) && readdirSync(tmp).find((n) => n.startsWith('trace-recording-')));
    const recording = await until('the recording\'s trace was not whole', 5_000, () => { try { return JSON.parse(readFileSync(join(tmp, saved), 'utf8')); } catch { return null; } });
    writeFileSync(join(out, 'recording.json'), JSON.stringify(recording, null, 1));
    if (!recording.render) throw new Error('the stopped recording has no render inventory: was its view in a window?');
    writeFileSync(`${trace}.render`, JSON.stringify({ label: 'known' }));
    const inventory = await until('the recorder took no inventory', 15_000, () => lines(trace, 'inventory').at(-1));
    const differences = inventory.settled ? agreement(inventory, recording.render) : [`the recorder's inventory did not settle in ${inventory.tries} reads`];
    writeFileSync(join(out, 'known.json'), JSON.stringify({ udid, recorder: inventory, stopped: recording.render, differences }, null, 1));
    console.log(differences.length ? `the inventories disagree:\n  ${differences.join('\n  ')}` : `the inventories agree: ${inventory.mounted} mounted, ${inventory.layers} shown, features ${JSON.stringify(inventory.features)}`);
    console.log(out);
    return differences.length ? 1 : 0;
  } finally {
    simctl(['terminate', udid, APP_ID], { allowFailure: true });
    if (made) { simctl(['shutdown', udid], { allowFailure: true }); simctl(['delete', udid], { allowFailure: true }); }
  }
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const flag = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
  if (args[0] !== 'known' || args.includes('--help')) {
    console.log(USAGE);
    process.exit(args.includes('--help') ? 0 : 2);
  }
  try {
    process.exit(await known({ sim: flag('--sim'), bundle: flag('--bundle') }));
  } catch (e) {
    console.error(`scroll-render: ${e.message}`);
    process.exit(1);
  }
}
