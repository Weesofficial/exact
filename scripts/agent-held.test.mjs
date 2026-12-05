// `clock held` (scripts/agent-held.mjs, LLP 1016.000 D9) over a stand-in session: it waits for each held target's
// count of replies to rise, never takes a request let go (or no longer counted held) for a reply, and says who had
// none past its bound. `clock until state` (the same file) over a stand-in whose state changes on the wall clock.
import { test, expect } from 'bun:test';
import { attachedClock, heldClock, inFlightNote, untilClock } from './agent-held.mjs';

/** A session whose `state` is `states[i]`, the last repeated, answered through the host's light `held` op (or,
 * `heldOp: false`, only through `state`), and whose `clock data` is recorded. */
function session(states, host = 'web', { heldOp = true, slow = 0 } = {}) {
  let i = 0;
  const said = [];
  const s = {
    now: 7, carrier: { host },
    async op(req) {
      said.push(req);
      if (req.take) return { clock: 9 };
      if (req.op === 'tags') return { epoch: 3, incarnation: 1 };
      if (req.op === 'held' && !heldOp) throw new Error('held is not carried');
      if (slow && i > 0) await new Promise((ok) => setTimeout(ok, slow));
      const st = states[Math.min(i++, states.length - 1)];
      return req.op === 'held' ? { held: (st.pending ?? []).filter((p) => p.held), heldReplies: st.heldReplies ?? {} } : st;
    },
    async clock(spec) { said.push({ clock: spec }); return { clock: s.now, settled: true }; },
  };
  return { s, said };
}
const held = (ticket, name = 'item') => ({ name, ticket, held: true });

test('it waits for the reply, then lands its work with clock data', async () => {
  const { s, said } = session([{ pending: [held(1)] }, { pending: [held(1)] }, { pending: [], heldReplies: { item: 1 } }]);
  expect(await heldClock(s, [])).toEqual({ clock: 7, settled: true });
  expect(said.at(-1)).toEqual({ clock: 'data' });
});

test('a request let go, or no longer counted held, is no reply: past the bound it names the target', async () => {
  // Superseded: a new ticket for the same target, no reply counted.
  const { s } = session([{ pending: [held(1)], heldReplies: { item: 2 } }, { pending: [held(2)], heldReplies: { item: 2 } }]);
  const started = performance.now();
  expect(await heldClock(s, ['100ms'])).toMatchObject({ settled: false, reason: 'held', held: 1, heldTargets: ['item'] });
  expect(performance.now() - started).toBeGreaterThanOrEqual(90);
  // Out of the held list for a while (a loose fetch), no reply counted.
  const { s: t } = session([{ pending: [held(1)] }, { pending: [{ name: 'item', ticket: 1 }] }]);
  expect(await heldClock(t, ['item', '50ms'])).toMatchObject({ settled: false, heldTargets: ['item'] });
});

test('a reply followed at once by another held ask of the same answer counts', async () => {
  const { s } = session([{ pending: [held(1)], heldReplies: { item: 3 } }, { pending: [held(1)], heldReplies: { item: 4 } }]);
  expect(await heldClock(s, [])).toMatchObject({ settled: true });
});

test('a named target waits alone; an unknown one, or a bound that is no duration, refuses', async () => {
  const { s } = session([{ pending: [held(1), held(2, 'feed')] }, { pending: [held(2, 'feed')], heldReplies: { item: 1 } }]);
  expect(await heldClock(s, ['item'])).toMatchObject({ settled: true });
  const { s: u } = session([{ pending: [held(1)] }]);
  await expect(heldClock(u, ['other'])).rejects.toThrow('clock held: other is not a held request in flight (held: item)');
  await expect(heldClock(u, [`${'9'.repeat(400)}s`])).rejects.toThrow('a bound is up to an hour');
});

test('with nothing held it waits for none, and says so; on Apple it takes the clock over first', async () => {
  const { s, said } = session([{ pending: [] }], 'macos');
  expect(await heldClock(s, [])).toMatchObject({ settled: true, diagnostic: 'clock held: no held request was in flight, so it waited for none' });
  expect(said[0]).toEqual({ op: 'clock', take: true });
  expect(s.now).toBe(9);
});

test('it looks through the light held op, or through state where a host has none', async () => {
  const { s, said } = session([{ pending: [held(1)] }, { pending: [], heldReplies: { item: 1 } }]);
  await heldClock(s, []);
  expect(said.filter((r) => r.op === 'state')).toEqual([]);
  const { s: t, said: told } = session([{ pending: [held(1)] }, { pending: [], heldReplies: { item: 1 } }], 'web', { heldOp: false });
  expect(await heldClock(t, [])).toMatchObject({ settled: true });
  expect(told.some((r) => r.op === 'state')).toBe(true);
});

test('its looks back off to 200 ms and the bound stays exact', async () => {
  const { s, said } = session([{ pending: [held(1)] }]);
  const started = performance.now();
  expect(await heldClock(s, ['1s'])).toMatchObject({ settled: false, reason: 'held', epoch: 3 });
  const took = performance.now() - started;
  expect(took).toBeGreaterThanOrEqual(990);
  expect(took).toBeLessThan(1150);
  // 25, 50, 100, 200, 200, 200, then what is left: about nine looks in a second, not forty.
  expect(said.filter((r) => r.op === 'held').length).toBeLessThan(13);
});

test('a missed target names held asks apart, with the clock that waits for them', () => {
  expect(inFlightNote([{ name: 'feed', ticket: 1 }, { name: 'changes', ticket: 2, held: true }]))
    .toBe('; 1 request is still in flight (feed): `clock data` waits for data, and `state` shows what is still pending; changes is held by the server: `clock held` waits for its reply');
  expect(inFlightNote([])).toBe('');
});

test('a look that answers past the bound counts nothing', async () => {
  const { s } = session([{ pending: [held(1)] }, { pending: [], heldReplies: { item: 1 } }], 'web', { slow: 150 });
  const started = performance.now();
  expect(await heldClock(s, ['50ms'])).toMatchObject({ settled: false, reason: 'held', heldTargets: ['item'] });
  expect(performance.now() - started).toBeLessThan(140);
});

test('a wait leaves no timer behind: the process exits when it returns, not at its bound', async () => {
  // In a child, so what keeps the process alive is seen: a won look's losing deadline did, until the bound.
  const script = `
    import { heldClock } from ${JSON.stringify(new URL('./agent-held.mjs', import.meta.url).href)};
    for (const [counts, bound] of [[[0, 0, 1], '5s'], [[0], '300ms']]) {
      let i = 0;
      const s = { now: 7, carrier: { host: 'web' }, async op(req) {
        if (req.op === 'tags') return {};
        const n = counts[Math.min(i++, counts.length - 1)];
        return { held: [{ name: 'item', ticket: 1, held: true }], heldReplies: { item: n } };
      }, async clock() { return { settled: true }; } };
      console.log(JSON.stringify(await heldClock(s, [bound])));
    }`;
  const started = performance.now();
  const child = Bun.spawn([process.execPath, '-e', script], { stdout: 'pipe', stderr: 'pipe' });
  const [out, err, code] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited]);
  expect(err).toBe('');
  expect(code).toBe(0);
  expect(out.trim().split('\n').map((line) => JSON.parse(line).settled)).toEqual([true, false]);
  expect(performance.now() - started).toBeLessThan(3000);
}, 10_000);

/** A session whose `gateway.state` is `before` until `after` ms of real time have passed since it was made, then
 * `ready`; it records every op, so a test sees that the clock never moved. */
function flipping(after, host = 'web', { slow = 0 } = {}) {
  const t0 = performance.now(), said = [];
  const s = {
    now: 7, carrier: { host },
    async op(req) {
      said.push(req);
      if (slow && req.op === 'state') await new Promise((ok) => setTimeout(ok, slow));
      if (req.take) return { clock: 9 };
      if (req.op === 'tags') return { epoch: 3, incarnation: 1 };
      if (req.land) return { clock: s.now };
      const state = performance.now() - t0 >= after ? 'ready' : 'identifying';
      return { resources: { gateway: { state, seq: 2 } }, slots: { rows: [{ n: -3 }], saved: state === 'ready' ? ['1', 2] : [] }, derives: {}, tasks: { record: 8, beat: 1000 } };
    },
  };
  return { s, said };
}

test('clock until state waits on the wall clock, the clock frozen, until the value holds', async () => {
  const { s, said } = flipping(120);
  const started = performance.now();
  const r = await untilClock(s, 'until state gateway.state == "ready" within 2000');
  expect(r).toEqual({ clock: 7, real: expect.any(Number), until: 'met', value: 'ready' });
  expect(performance.now() - started).toBeGreaterThanOrEqual(110);
  expect(r.real).toBeLessThan(1000);
  // Reads, each after landing what arrived: no clock op moved the app's time. Each compares the state revealed; the value
  // said is read once more masked, so a password field's text is never printed (LLP 1156.001 D6).
  const ops = said.slice(0, -1);
  expect(ops.length).toBeGreaterThanOrEqual(4);
  ops.forEach((q, i) => expect(q).toEqual(i % 2 ? { op: 'state', reveal: true } : { op: 'clock', land: true }));
  expect(said.at(-1)).toEqual({ op: 'state', reveal: false });
  // Already true: met at the first look. A list index, a negative number.
  expect(await untilClock(flipping(0).s, 'until state rows.0.n == -3 within 10')).toMatchObject({ until: 'met', value: -3 });
  // The path as `expect state` takes it, a space before a dot: refused with the grammar alone before.
  expect(await untilClock(flipping(0).s, 'until state rows.0 .n == -3 within 10')).toMatchObject({ until: 'met', value: -3 });
  await expect(untilClock(flipping(60_000).s, 'until state gateway .state=="ready" within 10')).rejects.toThrow(/^clock until state gateway\.state == "ready" within 10: gateway\.state was "identifying"/);
});

test('clock until state compares a list of scalars whole (LLP 1156.006.000 D5)', async () => {
  expect(await untilClock(flipping(0).s, 'until state saved == ["1",2] within 10')).toMatchObject({ until: 'met', value: ['1', 2] });
  expect(await untilClock(flipping(60_000).s, 'until state saved == [] within 10')).toMatchObject({ until: 'met', value: [] });
  // A list of the same length in another order, a prefix and a scalar are each a miss, said masked.
  for (const literal of ['[2,"1"]', '["1"]', '"1"']) await expect(untilClock(flipping(0).s, `until state saved == ${literal} within 10`)).rejects.toThrow('saved was ["1",2]');
  await expect(untilClock(flipping(0).s, 'until state saved == [[1]] within 10')).rejects.toThrow('a list of them): [[1]] is not one');
  await expect(untilClock(flipping(0).s, 'until state saved == {"a":1} within 10')).rejects.toThrow('is not one');
});

test('a miss fails at its bound naming the last value; a missing field is named as one', async () => {
  const started = performance.now();
  await expect(untilClock(flipping(60_000).s, 'until state gateway.state == "ready" within 150')).rejects.toThrow(
    /^clock until state gateway\.state == "ready" within 150: gateway\.state was "identifying" after \d+ ms of real time, the clock frozen at 7 ms; `record` is due a commit later \(an `after\(1, …\)`\), which the frozen clock never reaches: `clock settle` or `clock \+1` before this step runs it$/);
  expect(performance.now() - started).toBeGreaterThanOrEqual(145);
  await expect(untilClock(flipping(0).s, 'until state gateway.user == null within 60')).rejects.toThrow('gateway has no field "user"');
});

/** A session holding a password field: `secret` revealed, bullets masked. `masked` answers the masked read. */
function guarded(masked = (state) => state) {
  const secret = 'synthetic-password-value';
  const s = {
    now: 7, carrier: { host: 'web' },
    async op(req) {
      if (req.land) return { clock: s.now };
      const form = { password: req.reveal ? secret : '••••', user: 'ada' };
      return req.reveal ? { slots: { form }, tasks: {} } : masked({ slots: { form }, tasks: {} });
    },
  };
  return { s, secret };
}

test('clock until state never says a revealed value, when the masked read fails or no longer has it', async () => {
  const { secret } = guarded();
  const said = (spec, masked) => untilClock(guarded(masked).s, spec).then(() => '', (e) => e.message);
  const fails = () => { throw new Error('transport'); };
  const removed = () => ({ slots: { form: { user: 'ada' } }, tasks: {} });
  const cases = [
    ['until state form.password == "other" within 10', undefined, 'form.password was "••••"'],
    ['until state form.password == "other" within 10', fails, 'form.password could not be read masked'],
    ['until state form.password == "other" within 10', removed, 'form.password could not be read masked'],
    ['until state form.password.length == 3 within 10', undefined, 'form.password has no field "length" (it is "••••")'],
    ['until state form.password.length == 3 within 10', fails, 'form.password has no field "length" (it is a string)'],
    ['until state form.pin == 3 within 10', fails, 'form has no field "pin" (it is a record of password, user)'],
  ];
  for (const [spec, masked, says] of cases) {
    const message = await said(spec, masked);
    expect(message).toContain(says);
    expect(message).not.toContain(secret);
  }
  // Met, its value is the masked one, or none when that read fails.
  expect(await untilClock(guarded().s, `until state form.password == "${secret}" within 10`)).toMatchObject({ until: 'met', value: '••••' });
  expect(await untilClock(guarded(fails).s, `until state form.password == "${secret}" within 10`)).not.toHaveProperty('value');
});

test('a look that answers past the bound counts nothing, a value met late included', async () => {
  const started = performance.now();
  await expect(untilClock(flipping(0, 'web', { slow: 300 }).s, 'until state gateway.state == "ready" within 50')).rejects.toThrow(
    'clock until state gateway.state == "ready" within 50: no look answered within the bound after');
  expect(performance.now() - started).toBeLessThan(250);
});

test('clock until state refuses what is not its form; on Apple it takes the clock over first', async () => {
  const { s, said } = flipping(0, 'ios');
  expect(await untilClock(s, 'until state gateway.state == "ready" within 10')).toMatchObject({ clock: 9, until: 'met' });
  expect(said[0]).toEqual({ op: 'clock', take: true });
  for (const [spec, says] of [
    ['until state gateway.state == ready within 10', 'ready is not one'],
    ['until state gateway == {} within 10', '{} is not one'],
    ['until state gateway == 1e400 within 10', '1e400 is not one'],
    ['until state gateway.state == "ready"', 'not `clock until state'],
    ['until state gateway state == "ready" within 10', 'not `clock until state gateway state'], // a space not before a dot
    ['until state gateway.state == 1 within 0', 'a bound is 1 ms up to an hour'],
    ['until state nothing == 1 within 10', 'no state named "nothing" (gateway, rows, saved)'],
  ]) await expect(untilClock(flipping(0).s, spec)).rejects.toThrow(says);
});

/** An attached session (LLP 1012.000 D3): `states(ms)` is its masked state `ms` after the wait began, answered `delay`
 *  ms after each read, or never once `hangAfter` reads have answered; what it was asked, and whether it was abandoned. */
function attached(states, { delay = 0, hangAfter = Infinity, failAfter = Infinity, block = 0 } = {}) {
  const t0 = performance.now(), asked = [];
  let abandoned = null, answered = 0;
  const s = {
    carrier: { host: 'ios', abandon: (why) => { abandoned = why; } },
    async op(req) {
      asked.push(req);
      if (answered >= hangAfter) return new Promise(() => {});
      if (answered >= failAfter) throw new Error('the app closed the attach connection (Detach Agent, the window closed, or the app quit)');
      answered += 1;
      // The driver's event loop held up past the deadline (a long synchronous step): the reply is there, but late.
      if (block) { const until = performance.now() + block; while (performance.now() < until); }
      if (delay) await new Promise((ok) => setTimeout(ok, delay));
      return structuredClone(states(performance.now() - t0));
    },
  };
  return { s, asked, abandoned: () => abandoned };
}

test('an attached wait never takes, lands or settles the clock: anything but its waits is live-clock', async () => {
  const { s, asked } = attached(() => ({ clock: 5, slots: { n: 1 }, pending: [] }));
  for (const spec of ['settle', '+100', '1000', 'take', 'data', '+1 real']) await expect(attachedClock(s, spec)).rejects.toThrow('clock: live-clock');
  expect(asked).toEqual([]);
  expect(await attachedClock(s, 'until state n == 1 within 100')).toMatchObject({ clock: 5, until: 'met', value: 1 });
  expect(asked).toEqual([{ op: 'state' }]); // masked: never `reveal`, never `clock`
});

test('clock until state watches the app\'s own clock go by, and a miss says the last value read', async () => {
  const { s } = attached((ms) => ({ clock: 1000 + ms, slots: { phase: ms > 120 ? 'ready' : 'connecting' } }));
  const met = await attachedClock(s, 'until state phase == "ready" within 1000');
  expect(met).toMatchObject({ until: 'met', value: 'ready' });
  expect(met.clock).toBeGreaterThan(1120);
  const { s: late } = attached(() => ({ clock: 1, slots: { phase: 'connecting' } }));
  await expect(attachedClock(late, 'until state phase == "ready" within 120')).rejects.toThrow(/phase was "connecting" after 1\d\d ms of the app's own wall clock/);
});

test('clock until state refuses a masked value, and a literal that is the mask', async () => {
  const { s } = attached(() => ({ clock: 1, slots: { keyDraft: '•••', form: { key: '•••', name: 'a' } } }));
  await expect(attachedClock(s, 'until state keyDraft == "sk-1" within 100')).rejects.toThrow('masked: it holds a password field\'s value');
  await expect(attachedClock(s, 'until state form == "x" within 100')).rejects.toThrow('masked');
  await expect(attachedClock(s, 'until state form.name == "•••" within 100')).rejects.toThrow('masked');
  expect(await attachedClock(s, 'until state form.name == "a" within 100')).toMatchObject({ until: 'met' });
});

test('a read still out at the deadline retires the connection, and the miss says no read answered', async () => {
  const w = attached(() => ({ clock: 1, slots: { n: 0 } }), { hangAfter: 0 });
  const started = performance.now();
  await expect(attachedClock(w.s, 'until state n == 1 within 80')).rejects.toThrow('no read answered within the bound');
  expect(performance.now() - started).toBeLessThan(200);
  expect(w.abandoned()).toMatch(/state read was not answered before the wait's 80 ms deadline/);
  const r = attached(() => ({ clock: 1, pending: [{ name: 'a', ticket: 1 }] }), { hangAfter: 0 });
  expect(await attachedClock(r.s, 'replies 60ms')).toEqual({ clock: null, settled: false, pending: null, waitedMs: expect.any(Number) });
  expect(r.abandoned()).toBeTruthy();
});

test('clock held counts each target\'s replies rising; a target let go is no reply', async () => {
  const held = (name, ticket) => ({ name, ticket, held: true });
  const { s } = attached((ms) => ms < 80 ? { clock: 1, pending: [held('feed', 1), held('chat', 2)], heldReplies: { feed: 3 } }
    : { clock: 2, pending: [held('chat', 2)], heldReplies: { feed: 4 } });
  expect(await attachedClock(s, 'held feed 2s')).toMatchObject({ clock: 2, settled: true, held: 1 });
  const { s: all } = attached((ms) => ms < 80 ? { clock: 1, pending: [held('feed', 1), held('chat', 2)], heldReplies: { feed: 3 } }
    : { clock: 2, pending: [], heldReplies: { feed: 4 } });
  // chat stopped being held without a reply counted: not a reply.
  expect(await attachedClock(all, 'held 300ms')).toMatchObject({ settled: false, reason: 'held', heldTargets: ['chat'] });
  await expect(attachedClock(all, 'held nope')).rejects.toThrow('nope is not a held request in flight');
  const { s: none } = attached(() => ({ clock: 1, pending: [] }));
  expect(await attachedClock(none, 'held')).toMatchObject({ settled: true, diagnostic: 'clock held: no held request was in flight, so it waited for none' });
});

test('clock replies reports the first read with no data request in flight, not counting held, timer or device ones', async () => {
  const waiting = [{ name: 'held', ticket: 1, held: true }, { name: 'later', ticket: 2, timer: 9000 }, { name: 'mic', ticket: 3, device: { capability: 'audio' } }];
  const { s } = attached((ms) => ({ clock: 100 + ms, pending: ms < 100 ? [{ name: 'board', ticket: 4 }, ...waiting] : waiting }));
  const r = await attachedClock(s, 'replies');
  expect(r).toMatchObject({ settled: true, pending: [] });
  expect(r.waitedMs).toBeGreaterThanOrEqual(90);
  const { s: busy } = attached(() => ({ clock: 7, pending: [{ name: 'board', ticket: 4 }] }));
  expect(await attachedClock(busy, 'replies 120ms')).toMatchObject({ clock: 7, settled: false, pending: [{ name: 'board', ticket: 4 }] });
  const { s: blind } = attached(() => ({ clock: 7 }));
  await expect(attachedClock(blind, 'replies')).rejects.toThrow('clock replies: unsupported');
  await expect(attachedClock(blind, 'replies board')).rejects.toThrow('names none');
});

test('a reply the driver reaches only after the deadline is not counted, and retires the connection', async () => {
  const r = attached(() => ({ clock: 1, pending: [] }), { block: 60 });
  expect(await attachedClock(r.s, 'replies 20ms')).toMatchObject({ clock: null, settled: false, pending: null });
  expect(r.abandoned()).toMatch(/not answered before the wait's 20 ms deadline/);
});

test('a connection that ends mid-wait keeps what the wait saw, and says why it stopped', async () => {
  const gone = 'the app closed the attach connection';
  const r = attached(() => ({ clock: 4, pending: [{ name: 'board', ticket: 1 }] }), { failAfter: 2 });
  expect(await attachedClock(r.s, 'replies 2s')).toMatchObject({ clock: 4, settled: false, pending: [{ name: 'board', ticket: 1 }], ended: expect.stringContaining(gone) });
  const u = attached(() => ({ clock: 4, slots: { phase: 'connecting' } }), { failAfter: 1 });
  await expect(attachedClock(u.s, 'until state phase == "ready" within 2000')).rejects.toThrow(/phase was "connecting" after \d+ ms of the app's own wall clock; it stopped there: the app closed/);
  const h = attached(() => ({ clock: 4, pending: [{ name: 'feed', ticket: 1, held: true }] }), { failAfter: 1 });
  expect((await attachedClock(h.s, 'held 2s')).diagnostic).toMatch(/the server still holds feed.*the wait stopped: the app closed/);
});

test('clock held refuses a state with no pending, counts own replies only, and tells a target let go from one held', async () => {
  const { s: blind } = attached(() => ({ clock: 5 }));
  await expect(attachedClock(blind, 'held')).rejects.toThrow('clock held: unsupported');
  const { s: ctor } = attached((ms) => ({ clock: 1, pending: [{ name: 'constructor', ticket: 1, held: true }], ...(ms > 60 ? { heldReplies: { constructor: 1 } } : {}) }));
  expect(await attachedClock(ctor, 'held constructor 1s')).toMatchObject({ settled: true });
  const held = (name) => ({ name, ticket: 1, held: true });
  const { s: mixed } = attached((ms) => ({ clock: 1, pending: ms < 40 ? [held('feed'), held('chat')] : [held('feed')] }));
  expect((await attachedClock(mixed, 'held 200ms')).diagnostic).toMatch(/the server still holds feed.*; chat is no longer held, with no reply counted/);
});

test('a wait reports the wall clock the observation took, where the state has one', async () => {
  const { s } = attached(() => ({ clock: 100, observation: { clock: 2500, wall: 2500 }, pending: [] }));
  expect(await attachedClock(s, 'replies')).toMatchObject({ clock: 2500, settled: true });
});

test('a held target named as an object\'s own key counts its replies from 0, as the attached wait does', async () => {
  const { s } = session([{ pending: [held(1, 'constructor')] }, { pending: [], heldReplies: { constructor: 1 } }]);
  expect(await heldClock(s, ['constructor', '1s'])).toMatchObject({ settled: true });
});
