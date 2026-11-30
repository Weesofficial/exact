// `session <label>` (expo/exact#2342): `s.use` over a carrier that routes by label, and the CLI op over it.
import { expect, test } from 'bun:test';
import { open } from './agent-session.mjs';
import { main } from './agent.mjs';

/** A carrier over two windows' sessions, each with its own clock and journal, routed by the request's label as
 * `Agent.handle` routes it; an unknown label is refused with the labels, as the Mac host answers. */
function windows({ host = 'macos', labels = ['main', 'settings'], ...rest } = {}) {
  const asked = [], clocks = Object.fromEntries(labels.map((l, i) => [l, 100 * (i + 1)])), journals = Object.fromEntries(labels.map((l) => [l, 0]));
  const state = { session: null };
  const carrier = {
    host, state, hostLines: [], close: async () => {}, ...rest,
    ask: async (req, label = state.session) => {
      asked.push({ ...req, session: label });
      const at = label ?? labels[0];
      if (!(at in clocks)) return { error: `no session ${at}`, sessions: labels };
      if (req.op === 'tags') return { generation: 1, epoch: 1, incarnation: 1, clock: clocks[at] };
      if (req.op === 'logs') return { lines: [], from: req.since, next: journals[at] };
      return {};
    },
  };
  return { asked, journals, opened: () => open({ host: 'ios', device: true }, { openDevice: async () => carrier }) };
}

test('session moves later requests, the clock and each journal cursor to the labelled window', async () => {
  const { asked, journals, opened } = windows();
  const s = await opened();
  expect(s.session).toBe('main');
  journals.main = 3;
  await s.logs();
  expect(await s.use('settings')).toEqual({ session: 'settings', generation: 1, epoch: 1, incarnation: 1, clock: 200 });
  expect([s.session, s.now]).toEqual(['settings', 200]);
  journals.settings = 2;
  await s.logs();
  await s.use('main');
  expect(s.now).toBe(100);
  await s.logs();
  expect(asked.filter((r) => r.op === 'logs').map((r) => [r.session, r.since])).toEqual([[null, 0], ['settings', 0], ['main', 3]]);
  await expect(s.use('compose')).rejects.toThrow("session compose: no window has that label; this app's windows are main, settings");
  expect(s.session).toBe('main');
  // `across` visits each label it can reach, passes over one that has gone, and comes back.
  await s.use('settings');
  expect(await s.across(['main', 'compose', 'settings'], async (label) => [`${label}:${s.session}`])).toEqual(['main:main', 'settings:settings']);
  expect(s.session).toBe('settings');
});

test('session is refused where it cannot route, and while input is held', async () => {
  const hosted = await windows({ host: 'host', labels: ['a', 'b'], sessions: ['a', 'b'] }).opened();
  expect(hosted.session).toBe('a');
  await expect(hosted.use('c')).rejects.toThrow("session c: no session has that label; this app's sessions are a, b");
  const linux = windows({ host: 'linux' }), one = await linux.opened();
  expect((await one.use('main')).session).toBe('main');
  expect(linux.asked.at(-1)).toEqual({ op: 'tags', session: null });
  await expect(one.use('settings')).rejects.toThrow('session settings: the linux host has one window, main');
  await expect((await windows({ host: 'web' }).opened()).use('main')).rejects.toThrow('a web drive reads one tab');
  await expect((await windows({ attached: { session: 'main' } }).opened()).use('settings')).rejects.toThrow('the window the person approved');
  const wheel = await windows({ holding: () => 'a wheel is held: `tap <target> wheel 0 0 release` lifts it first' }).opened();
  await expect(wheel.use('settings')).rejects.toThrow('session settings: a wheel is held');
  const s = await windows().opened();
  s.contact = { x: 1, y: 2 };
  await expect(s.use('settings')).rejects.toThrow('a contact is down: tap up or tap cancel first');
  s.contact = null; s.held = 'tap #3 drag';
  await expect(s.use('settings')).rejects.toThrow("a drag's finger is down (tap #3 drag)");
  expect(s.session).toBe('main');
});

test('the session op takes one label, bare or quoted, and prints the label it moved to', async () => {
  const say = console.log, lines = [], used = [];
  console.log = (text) => lines.push(text);
  const s = { use: async (label) => (used.push(label), { session: label, generation: 2, epoch: 1, clock: 40 }), close() {} };
  const drive = (...ops) => main(['web', ...ops], { open: async () => s, driveServer: async () => null });
  try {
    expect(await drive('session settings', 'session "my window"')).toBe(0);
    expect(used).toEqual(['settings', 'my window']);
    expect(lines).toEqual(['session settings · generation 2 · epoch 1 · clock 40 ms', 'session my window · generation 2 · epoch 1 · clock 40 ms']);
    for (const op of ['session', 'session main settings']) await expect(drive(op)).rejects.toThrow('session <label>: one label');
  } finally { console.log = say; }
});
