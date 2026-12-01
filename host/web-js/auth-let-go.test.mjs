// Auth sessions owned by web JS mutations and resources follow the runner's let-go rules:
// superseding, resetting, failing or unmounting an answer retires its auth hold, closes its
// popup and reserved window, stops counting its ticket in flight, and drops late callbacks so
// an old source never resumes or writes a session.
import { afterAll, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { hostHelperSource, runtimeSource, stageRuntime } from '../web/tests/stand-ins.mjs';

const root = mkdtempSync(resolve(tmpdir(), 'exact-auth-let-go-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const GRANTS = 'auth.session https://login.example.com\nauth.callback https://app.example/.exact/auth/callback';

const REAL = [
  'rt.js', 'clock.js', 'resources.js', 'tree.js', 'events.js', 'pieces.js', 'mount.js',
  'strings.js', 'request-send.js', 'presence-bindings.js', 'rows.js', 'uploads.js', 'held.js',
  'overlay.js', 'roster.js', 'router.js', 'route-pattern.js', 'schedule.js', 'budget.js',
  'shape.js', 'resource-inspection.js', 'rt-link.js', 'ts-link.js', 'each.js', 'auth.js',
  'ts-fetch.js',
];

const STATED = {
  'admission.js': {
    createSecretFacade: '(store) => ({ read: false, get: k => store.get(k) ?? null, set: (k, v) => store.set(k, v), forget: k => store.set(k, null) })',
    hasGrant: '() => false',
    setAppGrantSet: 'g => g',
    overlaying: '{ on: false }',
    inOverlay: 'api => new Error(api)',
    trimGrant: 'line => line.trim()',
    grantWords: 'line => line.trim().split(/\\s+/).filter(Boolean)',
    FetchError: 'class FetchError extends Error {}',
    fetchTarget: 'input => input',
    fetchWith: '() => Promise.reject(new Error("no fetch"))',
    ownWithout: 'o => ({ ...o })',
    redirectOf: '() => "follow"',
    signalDeadline: '{ arm: () => null }',
    socketProtocols: '() => []',
  },
  'admission-data.js': { tsGrantSet: '{}' },
  'names.js': {
    sourceTypes: JSON.stringify({
      signIn: [['s'], 's'],
      cancelSync: [[], 's'],
      otherAsync: [[], 's'],
      fetchThenAuth: [['s'], 's'],
      thenAuth: [['s'], 's'],
      syncThrow: [[], 's'],
      unawaited: [['s'], 's'],
      resAuth: [['s'], 's'],
    }),
  },
};

let seq = 0;
async function makeWorld() {
  const dir = resolve(root, `run-${++seq}`);
  mkdirSync(dir);
  stageRuntime(dir, REAL, STATED, ['ts-data.js']);
  writeFileSync(resolve(dir, 'auth-glue.js'), hostHelperSource('auth-glue.js'));
  writeFileSync(resolve(dir, 'app.mjs'), `
    export const appId = 'test.auth.letgo';
    const gates = (globalThis.__testGates ??= new Map());
    export const resumed = [];
    export function answer(name, args, store) {
      if (name === 'signIn') {
        const [state] = args;
        const prepared = globalThis.__usePrepared ? prepareAuthSession() : undefined;
        return (async () => {
          const cb = await openAuthSession('https://login.example.com/authorize', {
            callback: authCallback(), state, ...(prepared ? { prepared } : {}),
          });
          resumed.push({ state, cb });
          store.set('session', state);
          return 'signed:' + state;
        })();
      }
      if (name === 'cancelSync') return 'cancelled-sync';
      if (name === 'syncThrow') throw new Error('boom');
      if (name === 'otherAsync') {
        return new Promise(ok => gates.set('otherAsync', () => ok('other-done')));
      }
      if (name === 'fetchThenAuth') {
        const [state] = args;
        const gate = new Promise(ok => gates.set('gate:' + state, ok));
        const saved = globalThis.__exact_async_context.current();
        return gate.then(() => {
          const prev = globalThis.__exact_async_context.swap(saved);
          try {
            const prepared = globalThis.__usePrepared ? prepareAuthSession() : undefined;
            return openAuthSession('https://login.example.com/authorize', {
              callback: authCallback(), state, ...(prepared ? { prepared } : {}),
            }).then(cb => {
              resumed.push({ state, cb });
              store.set('session', state);
              return 'signed:' + state;
            });
          } finally {
            globalThis.__exact_async_context.swap(prev);
          }
        });
      }
      if (name === 'thenAuth') {
        const [state] = args;
        const gate = new globalThis.__exact_async_context.Promise(ok => gates.set('then:' + state, ok));
        return gate.then(() => openAuthSession('https://login.example.com/authorize', {
          callback: authCallback(), state,
        }).then(cb => {
          resumed.push({ state, cb });
          store.set('session', state);
          return 'signed:' + state;
        }));
      }
      if (name === 'unawaited') {
        const [state] = args;
        void openAuthSession('https://login.example.com/authorize', { callback: authCallback(), state });
        return 'sync-with-unawaited';
      }
      if (name === 'resAuth') {
        const [state] = args;
        if (state === 'idle') return 'idle';
        return (async () => {
          const cb = await openAuthSession('https://login.example.com/authorize', {
            callback: authCallback(), state,
          });
          resumed.push({ state, cb });
          store.set('session', state);
          return 'res:' + state;
        })();
      }
      throw new Error('unknown ' + name);
    }
  `);
  const tsData = "import './ts-link.js';\n" + runtimeSource('ts-data.js')
    .replace("'__APP_TS__'", "'./app.mjs'")
    .replace("'__FETCH_MODULE__'", "'./ts-fetch.js'")
    .replace('__AUTH_IMPORT__', "import { install as signIn } from './auth.js';")
    .replace('__AUTH_INSTALL__', `signIn(${JSON.stringify(GRANTS)}, () => asking || authCall()?.name || '', authCall);`);
  writeFileSync(resolve(dir, 'ts-data.js'), tsData);
  writeFileSync(resolve(dir, 'held-hooks.js'), "import { answering } from './ts-fetch.js'; import { heldReply, looseFetch } from './held.js'; Object.assign(answering, { loose: looseFetch, heldReply });\n");

  const saved = ['location', 'document', 'exact', '__testGates', '__usePrepared', '__exact_ordinary', '__exact_async_context', '__exact_module', 'openAuthSession', 'authCallback', 'prepareAuthSession', 'cancelAuthSession']
    .map(k => [k, Object.getOwnPropertyDescriptor(globalThis, k)]);
  globalThis.location = new URL('https://app.example/');
  globalThis.document = { querySelector: () => null, getElementById: () => ({}), querySelectorAll: () => [] };
  globalThis.exact = {};
  globalThis.__testGates = new Map();
  globalThis.__usePrepared = false;

  await import(pathToFileURL(resolve(dir, 'held-hooks.js')).href);
  const rt = await import(pathToFileURL(resolve(dir, 'rt.js')).href);
  const auth = await import(pathToFileURL(resolve(dir, 'auth.js')).href);
  const held = await import(pathToFileURL(resolve(dir, 'held.js')).href);
  const ts = await import(pathToFileURL(resolve(dir, 'ts-data.js')).href);
  const app = await import(pathToFileURL(resolve(dir, 'app.mjs')).href);
  rt.clock.agent = true;
  ts.install(rt.data);

  const cleanup = () => {
    for (const [k, d] of saved) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  };
  return { rt, auth, held, app, gates: globalThis.__testGates, cleanup };
}

const flush = () => new Promise(r => setTimeout(r, 0));

test('replacing a sign-in mutation with a synchronous cancellation retires the auth hold and drops late callbacks', async () => {
  const w = await makeWorld();
  try {
    const slot = w.rt.sig(null, ['?', 's']);
    const signed = w.rt.mut('signed', slot, [], 's');
    const otherSlot = w.rt.sig(null, ['?', 's']);
    const other = w.rt.mut('other', otherSlot, [], 's');

    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s1']), 'sign-in');
    expect(w.auth.holds()).toHaveLength(1);
    const hold = w.auth.holds()[0];
    expect(w.rt.inflight.n).toBe(1);

    // Replace with a synchronous cancellation source that never calls openAuthSession.
    w.rt.commit(() => w.rt.M(signed, 'cancelSync', []), 'cancel-sync');
    expect(slot()).toBe('cancelled-sync');
    expect(signed.p()).toBe(false);
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);
    expect(w.held.Counting.size).toBe(0);

    // A late callback for the old ticket is rejected and never resumes the old source or writes the store.
    const late = w.auth.answer({ ticket: hold.ticket, op: 'type', text: 'https://app.example/.exact/auth/callback?code=c1&state=s1' });
    expect(late.error).toContain(`not pending: @${hold.ticket}`);
    await flush();
    expect(w.app.resumed).toEqual([]);
    expect(w.rt.Store.get('session')).toBeUndefined();

    // Another target can now open an auth session without hitting a stale 409.
    w.rt.commit(() => w.rt.M(other, 'signIn', ['s2']), 'other-sign-in');
    expect(w.auth.holds()).toHaveLength(1);
    expect(w.auth.holds()[0].name).toBe('other');
    const otherHold = w.auth.holds()[0];
    const ok = w.auth.answer({ ticket: otherHold.ticket, op: 'type', text: 'https://app.example/.exact/auth/callback?code=c2&state=s2' });
    expect(ok.error).toBeUndefined();
    await flush();
    expect(w.rt.Store.get('session')).toBe('s2');
    expect(w.rt.inflight.n).toBe(0);
  } finally {
    w.cleanup();
  }
});

test('assigning none to a pending sign-in mutation retires the auth hold and closes inflight accounting', async () => {
  const w = await makeWorld();
  try {
    const slot = w.rt.sig(null, ['?', 's']);
    const signed = w.rt.mut('signed', slot, [], 's');

    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s-none']), 'sign-in');
    const [hold] = w.auth.holds();
    expect(hold).toBeDefined();
    expect(w.rt.inflight.n).toBe(1);

    w.rt.commit(() => w.rt.W(slot, null), 'cancel-none');
    expect(signed.p()).toBe(false);
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);

    const late = w.auth.answer({ ticket: hold.ticket, op: 'type', text: 'https://app.example/.exact/auth/callback?code=c&state=s-none' });
    expect(late.error).toContain(`not pending: @${hold.ticket}`);
    await flush();
    expect(w.app.resumed).toEqual([]);
    expect(w.rt.Store.get('session')).toBeUndefined();
  } finally {
    w.cleanup();
  }
});

test('replacing a sign-in mutation with a non-auth async mutation or throwing source retires the auth hold', async () => {
  const w = await makeWorld();
  try {
    const slot = w.rt.sig(null, ['?', 's']);
    const signed = w.rt.mut('signed', slot, [], 's');

    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s-async']), 'sign-in');
    const [hold1] = w.auth.holds();
    expect(hold1).toBeDefined();
    expect(w.rt.inflight.n).toBe(1);

    // Replace with an async mutation that does not call openAuthSession.
    w.rt.commit(() => w.rt.M(signed, 'otherAsync', []), 'other-async');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(1); // only otherAsync is in flight
    w.gates.get('otherAsync')();
    await flush();
    expect(slot()).toBe('other-done');
    expect(w.rt.inflight.n).toBe(0);

    // Replace with a synchronous throw.
    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s-throw']), 'sign-in-2');
    expect(w.auth.holds()).toHaveLength(1);
    w.rt.commit(() => w.rt.M(signed, 'syncThrow', []), 'throw');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);
    expect(signed.f()).toBe(true);
  } finally {
    w.cleanup();
  }
});

test('refused cancel keeps the live hold; refused start cleans up its speculative hold', async () => {
  const w = await makeWorld();
  try {
    const slot = w.rt.sig(null, ['?', 's']);
    const failSettle = w.rt.sig(false, 'b');
    // Throws Refusal during settle(), AFTER Sends (and openAuthSession) have already run.
    const guard = w.rt.memo(() => {
      if (failSettle()) throw new w.rt.Refusal('boom after send');
      return 1;
    }, 'n');
    const signed = w.rt.mut('signed', slot, [], 's');
    w.rt.commit(() => guard(), 'init-guard');

    // A refused commit that starts signIn must clean up its speculative hold and inflight count.
    const refusedStart = w.rt.commit(() => {
      w.rt.M(signed, 'signIn', ['s-refused-start']);
      w.rt.W(failSettle, true);
    }, 'refused-start');
    expect(refusedStart).toBe(false);
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);

    // Start a valid sign-in.
    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s-keep']), 'sign-in');
    const [hold] = w.auth.holds();
    expect(hold).toBeDefined();
    expect(w.rt.inflight.n).toBe(1);

    // A refused cancel must leave the live auth hold intact and answerable.
    const refusedCancel = w.rt.commit(() => {
      w.rt.W(slot, null);
      w.rt.W(failSettle, true);
    }, 'refused-cancel');
    expect(refusedCancel).toBe(false);
    expect(w.auth.holds()).toHaveLength(1);
    expect(w.auth.holds()[0].ticket).toBe(hold.ticket);
    expect(w.rt.inflight.n).toBe(1);

    const answered = w.auth.answer({ ticket: hold.ticket, op: 'type', text: 'https://app.example/.exact/auth/callback?code=ok&state=s-keep' });
    expect(answered.error).toBeUndefined();
    await flush();
    expect(slot()).toBe('signed:s-keep');
    expect(w.rt.Store.get('session')).toBe('s-keep');
    expect(w.rt.inflight.n).toBe(0);
  } finally {
    w.cleanup();
  }
});

test('same-target supersession and same-commit cancel never leak inflight counts', async () => {
  const w = await makeWorld();
  try {
    const slot = w.rt.sig(null, ['?', 's']);
    const signed = w.rt.mut('signed', slot, [], 's');

    // Send twice on the same mutation: the first hold is retired and inflight stays 1, then 0 on answer.
    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s-first']), 'first');
    const [first] = w.auth.holds();
    expect(w.rt.inflight.n).toBe(1);

    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s-second']), 'second');
    expect(w.auth.holds()).toHaveLength(1);
    const [second] = w.auth.holds();
    expect(second.ticket).not.toBe(first.ticket);
    expect(w.rt.inflight.n).toBe(1);

    expect(w.auth.answer({ ticket: first.ticket, op: 'type', text: 'https://app.example/.exact/auth/callback?code=c1&state=s-first' }).error).toContain('not pending');
    expect(w.auth.answer({ ticket: second.ticket, op: 'type', text: 'https://app.example/.exact/auth/callback?code=c2&state=s-second' }).error).toBeUndefined();
    await flush();
    expect(w.rt.Store.get('session')).toBe('s-second');
    expect(w.rt.inflight.n).toBe(0);

    // Send and assign none in the same action: assignment wins and cleans up both hold and inflight.
    w.rt.commit(() => {
      w.rt.M(signed, 'signIn', ['s-same-commit']);
      w.rt.W(slot, null);
    }, 'send-and-reset');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);
  } finally {
    w.cleanup();
  }
});

test('stale async and plain-then continuations cannot open a hold or displace a newer live hold', async () => {
  const w = await makeWorld();
  try {
    const slot = w.rt.sig(null, ['?', 's']);
    const signed = w.rt.mut('signed', slot, [], 's');

    // Start fetchThenAuth (awaits gate), then supersede it with a live signIn.
    w.rt.commit(() => w.rt.M(signed, 'fetchThenAuth', ['s-old']), 'old');
    w.rt.commit(() => w.rt.M(signed, 'signIn', ['s-live']), 'live');
    const [liveHold] = w.auth.holds();
    expect(liveHold.device.args.state).toBe('s-live');

    // Old gate resolves: old continuation tries to call openAuthSession and must neither replace s-live nor hold.
    w.gates.get('gate:s-old')();
    await flush();
    expect(w.auth.holds()).toHaveLength(1);
    expect(w.auth.holds()[0].ticket).toBe(liveHold.ticket);

    // Cancel s-live, then test a let-go plain `.then()` calling openAuthSession.
    w.rt.commit(() => w.rt.W(slot, null), 'cancel-live');
    expect(w.auth.holds()).toEqual([]);

    w.rt.commit(() => w.rt.M(signed, 'thenAuth', ['s-then']), 'then');
    w.rt.commit(() => w.rt.W(slot, null), 'cancel-then');
    w.gates.get('then:s-then')();
    await flush();
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.Store.get('session')).toBeUndefined();
  } finally {
    w.cleanup();
  }
});

test('resource argument change, closed gate, list removal, and unawaited sync open all retire auth holds', async () => {
  const w = await makeWorld();
  try {
    const arg = w.rt.sig('r1', 's');
    const gate = w.rt.sig(true, 'b');
    const argsFn = () => [arg()];
    argsFn.gate = () => gate();
    const r = w.rt.res('authRes', 'resAuth', argsFn, undefined, undefined, 's', 'ph');

    w.rt.commit(() => r(), 'ask-r1');
    expect(w.auth.holds()).toHaveLength(1);
    expect(w.rt.inflight.n).toBe(1);

    // Closing `when` gate retires the hold.
    w.rt.commit(() => w.rt.W(gate, false), 'close-gate');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);

    // Reopening starts a fresh hold; changing arguments to synchronous 'idle' retires it.
    w.rt.commit(() => w.rt.W(gate, true), 'open-gate');
    expect(w.auth.holds()).toHaveLength(1);
    w.rt.commit(() => w.rt.W(arg, 'idle'), 'to-idle');
    expect(r()).toBe('idle');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);

    // Removing a `resEach` list element retires its auth hold after `stood`.
    const items = w.rt.sig(['e1'], ['[', 's']);
    const each = w.rt.resEach('eachAuth', 'resAuth', items, x => x, x => [x], ['[', 's'], 's', 'ph');
    w.rt.commit(() => each(), 'mount-each');
    expect(w.auth.holds()).toHaveLength(1);
    expect(w.rt.inflight.n).toBe(1);

    w.rt.commit(() => w.rt.W(items, []), 'remove-each');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);

    // Unawaited openAuthSession inside a synchronous return does not strand a hold.
    const slot = w.rt.sig(null, ['?', 's']);
    const m = w.rt.mut('unawaitedMut', slot, [], 's');
    w.rt.commit(() => w.rt.M(m, 'unawaited', ['s-orphan']), 'unawaited');
    expect(slot()).toBe('sync-with-unawaited');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);
  } finally {
    w.cleanup();
  }
});

test('instanced mutations and parallel mutations track owner identity and unmount', async () => {
  const w = await makeWorld();
  try {
    const group = w.rt.ownedMut('signed#0');
    let m1, m2, s1, s2;
    const scope1 = w.rt.scope(() => {
      s1 = w.rt.sig(null, ['?', 's']);
      m1 = w.rt.ownMut(group, name => w.rt.mut(name, s1, [], 's'));
    });
    const scope2 = w.rt.scope(() => {
      s2 = w.rt.sig(null, ['?', 's']);
      m2 = w.rt.ownMut(group, name => w.rt.mut(name, s2, [], 's'));
    });

    // Two distinct instances share declared name 'signed': the second must receive 409, not supersede the first.
    w.rt.commit(() => w.rt.M(m1, 'signIn', ['inst-1']), 'inst-1');
    expect(w.auth.holds()).toHaveLength(1);
    const [hold1] = w.auth.holds();

    w.rt.commit(() => w.rt.M(m2, 'signIn', ['inst-2']), 'inst-2-conflict');
    await flush();
    expect(m2.f()).toBe(true);
    expect(w.auth.holds()).toHaveLength(1);
    expect(w.auth.holds()[0].ticket).toBe(hold1.ticket);

    // Unmounting instance 1 retires its hold so instance 2 can open cleanly.
    w.rt.commit(() => w.rt.end(scope1), 'unmount-1');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);

    w.rt.commit(() => w.rt.M(m2, 'signIn', ['inst-2-ok']), 'inst-2-ok');
    expect(w.auth.holds()).toHaveLength(1);
    w.rt.commit(() => w.rt.end(scope2), 'unmount-2');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);

    // Parallel mutation: a concurrent non-auth send keeps the first send's auth hold alive; unmount retires it.
    const pGroup = w.rt.ownedMut('par#0');
    let pm, ps;
    const pScope = w.rt.scope(() => {
      ps = w.rt.sig(null, ['?', 's']);
      pm = w.rt.ownMut(pGroup, name => w.rt.mut(name, ps, [], 's', 2));
    });
    w.rt.commit(() => w.rt.M(pm, 'signIn', ['par-1']), 'par-auth');
    expect(w.auth.holds()).toHaveLength(1);
    w.rt.commit(() => w.rt.M(pm, 'otherAsync', []), 'par-other');
    expect(w.auth.holds()).toHaveLength(1);
    w.gates.get('otherAsync')();
    await flush();
    expect(ps()).toBe('other-done');
    expect(w.auth.holds()).toHaveLength(1);

    w.rt.commit(() => w.rt.end(pScope), 'unmount-par');
    expect(w.auth.holds()).toEqual([]);
    expect(w.rt.inflight.n).toBe(0);
  } finally {
    w.cleanup();
  }
});
