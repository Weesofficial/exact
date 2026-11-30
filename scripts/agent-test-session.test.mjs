// An authored test's `session <label>` step (expo/exact#2342): the runner moves the drive, and its failure checks read
// every session the test visited.
import { beforeAll, test, expect } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';

const root = fileURLToPath(new URL('..', import.meta.url));

beforeAll(() => {
  const built = spawnSync('cargo', ['build', '-q', '-p', 'contract', '--bin', 'contract'], { cwd: root, encoding: 'utf8' });
  if (built.status !== 0) throw new Error(`building the Contract compiler failed:\n${built.stderr}`);
}, 600_000);

test('a test moves between windows, and expect no failures reads each window it visited', () => {
  mkdirSync(join(root, 'target'), { recursive: true });
  const dir = mkdtempSync(join(root, 'target/session-test-'));
  const file = join(dir, 'app.test.contract'), script = join(dir, 'check.mjs');
  writeFileSync(join(dir, 'app.contract'), 'component App\n  view\n    text "Test"\n');
  writeFileSync(file, `test "save in settings breaks main"
  tap "open-settings"
  session settings
  tap "save"
  expect no failures
test "settings alone"
  tap "open-settings"
  session settings
  session main
  expect no failures
test "unknown window"
  session compose
`);
  writeFileSync(script, `
    import assert from 'node:assert/strict';
    import { mock } from 'bun:test';
    const visits = [];
    mock.module(${JSON.stringify(fileURLToPath(new URL('./agent.mjs', import.meta.url)))}, () => ({open: async () => {
      // Two windows' sessions; \`save\` in settings makes main's resource refuse (a store write main reads).
      const refused = {main: 0}, sessions = {main: true};
      let label = 'main';
      const s = {
        host: 'macos', now: 0,
        get session() { return label; },
        async use(to) { if (!sessions[to]) throw new Error('session ' + to + ': no window has that label; this app\\'s windows are ' + Object.keys(sessions).join(', ')); label = to; visits.push(to); return {session: to}; },
        async across(labels, f) { const home = label, out = []; for (const l of labels) { label = l; out.push(...await f(l)); } label = home; return out; },
        state: async () => ({slots: {}, failures: refused[label] ? {feed: {count: refused[label]}} : {}, failed: {}, mutationRequests: 0, pending: []}),
        op: async (req) => req.op === 'state' ? s.state() : {lines: [], next: 0, clock: 0},
        clock: async () => ({settled: true}),
        tap: async (target) => { if (target === 'open-settings') sessions.settings = true; if (target === 'save') refused.main++; return {tapped: 1, delivery: 'substituted'}; },
        landed: (r) => r, declaration: async () => null, logs: async () => ({lines: []}), close: async () => {},
      };
      return s;
    }}));
    const {runTests} = await import(${JSON.stringify(fileURLToPath(new URL('./agent-test.mjs', import.meta.url)))});
    const r = await runTests({host: 'macos', app: ${JSON.stringify(dir)}, file: ${JSON.stringify(file)}, url: 'https://fixture.test/'});
    const failure = (name) => r.results.find((t) => t.name === name).failures.join(' ');
    assert.match(failure('save in settings breaks main'), /line 5: expected no failures the test did not arrange; in session main, resource feed was refused once/);
    assert.equal(failure('settings alone'), '');
    assert.match(failure('unknown window'), /line 12: session compose: no window has that label; this app's windows are main/);
    assert.deepEqual(visits, ['settings', 'settings', 'main']);
    assert.deepEqual([r.passed, r.failed], [1, 2]);
  `);
  try {
    const r = spawnSync(process.execPath, [script], { cwd: root, encoding: 'utf8', timeout: 60_000 });
    expect(r.status, r.stdout + r.stderr).toBe(0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
}, 60_000);
