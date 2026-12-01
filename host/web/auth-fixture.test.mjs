// The authored Cancel releases the real mutation, so closing a popup never strands sign-in.
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { createServer } from 'node:http';
import { rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { serveBuildTree } from './serve.mjs';

const dist = resolve(import.meta.dir, '../../target/auth-fixture-web-test');
const devDist = resolve(import.meta.dir, '../../target/auth-fixture-web-dev-test');
const issuer = 'http://127.0.0.1:4331';
let server, devServer, fixture, origin, devOrigin;
beforeAll(async () => {
  const build = Bun.spawn(['bun', 'host/web/build.mjs', 'auth-fixture', '--out', dist, '--render', 'none'], {
    stdout: 'inherit', stderr: 'inherit',
  });
  expect(await build.exited).toBe(0);
  const devBuild = Bun.spawn(['bun', 'host/web-js/build.mjs', 'auth-fixture', '--out', devDist, '--render', 'none'], {
    stdout: 'inherit', stderr: 'inherit',
  });
  expect(await devBuild.exited).toBe(0);
  if (!await fetch(`${issuer}/fixture/log`).then(r => r.ok, () => false)) {
    fixture = Bun.spawn(['bun', 'apps/auth-fixture/fixture.mjs'], { stdout: 'ignore', stderr: 'inherit' });
    for (const end = Date.now() + 10000; Date.now() < end; await Bun.sleep(50)) {
      if (await fetch(`${issuer}/fixture/log`).then(r => r.ok, () => false)) break;
    }
  }
  server = createServer((req, res) => serveBuildTree(dist, req, res));
  await new Promise(ok => server.listen(0, '127.0.0.1', ok));
  origin = `http://127.0.0.1:${server.address().port}`;
  devServer = createServer((req, res) => serveBuildTree(devDist, req, res));
  await new Promise(ok => devServer.listen(0, '127.0.0.1', ok));
  devOrigin = `http://127.0.0.1:${devServer.address().port}`;
}, 120000);
afterAll(async () => {
  server?.close();
  devServer?.close();
  if (fixture) { fixture.kill(); await fixture.exited; }
  rmSync(dist, { recursive: true, force: true });
  rmSync(devDist, { recursive: true, force: true });
});

test('chromium: close the auth popup, Cancel, then sign in successfully', async () => {
  await fetch(`${issuer}/fixture/reset`);
  const browser = await suiteBrowser();
  const page = await browser.newPage();
  page.setDefaultTimeout(10000);
  const node = id => page.locator(`[data-testid="${id}"]`);
  try {
    await page.goto(origin);
    await node('session').waitFor();
    await page.waitForFunction(() => globalThis.exact?.ready);
    await node('prepare').click();
    await page.waitForFunction(() => document.querySelector('[data-testid=prepared]')?.textContent === 'Ready to sign in');
    const start = async () => {
      const opened = page.waitForEvent('popup');
      await node('sign-in').click();
      const popup = await opened;
      await popup.locator('#approve').waitFor();
      return popup;
    };
    const closed = await start();
    await closed.close();
    expect(await node('sign-in').isDisabled()).toBe(true);
    await node('cancel-sign-in').waitFor({ timeout: 2000 });
    expect(await node('cancel-sign-in').isEnabled()).toBe(true);
    await node('cancel-sign-in').click();
    await page.waitForFunction(() => !document.querySelector('[data-testid=sign-in]').disabled);
    expect(await node('prepare').isEnabled()).toBe(true);
    // Retry at once, with no new preparation or ten-minute wait.
    const retry = await start();
    await retry.locator('#approve').click();
    await page.waitForFunction(() => document.querySelector('[data-testid=session]')?.textContent === 'Signed in as fixture.test');
    expect(await node('session').textContent()).toBe('Signed in as fixture.test');
    expect(await node('sign-in').isEnabled()).toBe(true);
    expect(await node('cancel-sign-in').count()).toBe(0);
    const log = await fetch(`${issuer}/fixture/log`).then(r => r.json());
    expect(log.par).toBe(1);
    expect(log.token).toBe(1);
    expect(log.pkce).toBe(1);
  } finally { await browser.close(); }
}, 30000);

test('chromium: cancelling a pending sign-in closes the popup, retires the agent hold, and ignores late callbacks', async () => {
  await fetch(`${issuer}/fixture/reset`);
  const browser = await suiteBrowser();
  const page = await browser.newPage();
  page.setDefaultTimeout(10000);
  const node = id => page.locator(`[data-testid="${id}"]`);
  try {
    // 1. Real browser popup: Cancel closes the live popup and a late broadcast callback cannot sign in.
    await page.goto(origin);
    await node('session').waitFor();
    await page.waitForFunction(() => globalThis.exact?.ready);
    await node('prepare').click();
    await page.waitForFunction(() => document.querySelector('[data-testid=prepared]')?.textContent === 'Ready to sign in');
    const opened = page.waitForEvent('popup');
    await node('sign-in').click();
    const popup = await opened;
    await popup.locator('#approve').waitFor();
    const approveUrl = popup.url();
    const approved = await fetch(approveUrl, { headers: { accept: 'application/json' } }).then(r => r.json());
    expect(typeof approved.location).toBe('string');

    const closed = new Promise(resolve => popup.once('close', resolve));
    await node('cancel-sign-in').click();
    await closed;
    await page.waitForFunction(() => !document.querySelector('[data-testid=sign-in]').disabled);

    // Deliver the approved callback late over BroadcastChannel: must be ignored.
    await page.evaluate(url => new Promise(resolve => {
      const seen = new BroadcastChannel('exact-auth');
      seen.onmessage = () => { seen.close(); queueMicrotask(resolve); };
      const ch = new BroadcastChannel('exact-auth');
      ch.postMessage({ type: 'exact-auth', url });
      ch.close();
    }), approved.location);
    expect(await node('session').textContent()).toBe('Signed out');
    expect((await fetch(`${issuer}/fixture/log`).then(r => r.json())).token).toBe(0);

    // 2. Agent mode: Cancel retires the auth hold from state.pending, settles inflight, and drops a late answer.
    await fetch(`${issuer}/fixture/reset`);
    await page.goto(`${devOrigin}/?agent=1`);
    await node('session').waitFor();
    await page.waitForFunction(() => typeof globalThis.exact?.agentSettled === 'function');
    const agent = req => page.evaluate(r => globalThis.exact.agentSettled(r), req);

    await agent({ op: 'clock', settle: true });
    await node('prepare').click();
    await agent({ op: 'clock', settle: true });
    await node('sign-in').click();
    const heldSettle = await agent({ op: 'clock', settle: true });
    expect(heldSettle.reason).toBe('device');
    const beforeState = await agent({ op: 'state' });
    const hold = beforeState.pending.find(p => p.device?.capability === 'auth');
    expect(hold).toBeDefined();

    const a = hold.device.args;
    const agentApproved = await fetch(
      `${issuer}/oauth/authorize?client_id=${encodeURIComponent(a.client_id)}&request_uri=${encodeURIComponent(a.request_uri)}`,
      { headers: { accept: 'application/json' } },
    ).then(r => r.json());

    await node('cancel-sign-in').click();
    const afterSettle = await agent({ op: 'clock', settle: true });
    expect(afterSettle.settled).toBe(true);
    const afterState = await agent({ op: 'state' });
    expect(afterState.pending.filter(p => p.device?.capability === 'auth')).toEqual([]);

    const lateReply = await agent({ op: 'type', ticket: hold.ticket, text: agentApproved.location });
    expect(lateReply.error).toContain(`not pending: @${hold.ticket}`);
    await agent({ op: 'clock', settle: true });
    expect(await node('session').textContent()).toBe('Signed out');
    expect((await fetch(`${issuer}/fixture/log`).then(r => r.json())).token).toBe(0);
  } finally { await browser.close(); }
}, 30000);
