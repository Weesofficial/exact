import { expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { faultGrants, faultRequest, fetchOrigins, nativeFetchOrigins, resolveFaultPrefix } from './agent-test.mjs';

test('net.fetch loopback grants match loopback fault prefixes without warning and diagnose path aliases (#2298)', () => {
  const warnings = [], dir = mkdtempSync(join(tmpdir(), 'exact-loopback-origins-'));
  try {
    mkdirSync(join(dir, '.gen'), { recursive: true });
    mkdirSync(join(dir, '.exact'), { recursive: true });
    writeFileSync(join(dir, 'app.json'), '{}');
    writeFileSync(join(dir, '.exact/typescript-inputs.json'), JSON.stringify({ modules: [['app.ts', join(dir, 'app.ts')]], types: [] }));
    writeFileSync(join(dir, '.gen/admission-data.js'), 'export const tsGrantSet = { entries: [[1, "development net.fetch loopback", ["fetch-loopback"]]] };');
    writeFileSync(join(dir, 'app.ts'), "export const grants = 'net.fetch loopback';\n");
    expect(fetchOrigins(dir)).toEqual(['loopback']);
    expect(nativeFetchOrigins(dir, {})).toEqual(['loopback']);
    for (const prefix of ['http://127.0.0.1:56886/blank.html', 'http://127.2.3.4:8080/a', 'http://localhost:3000/api', 'https://[::1]:8443/x', 'http://127.0.0.1:']) {
      expect(faultRequest('fail', ['fetch', prefix], ['loopback'], s => warnings.push(s))).toEqual({ op: 'prefer', faults: { fail: prefix } });
    }
    expect(warnings).toEqual([]);
    for (const prefix of ['http://example.com/a', 'http://127.0.0.1.evil.com/a', 'ftp://localhost/a']) {
      faultRequest('fail', ['fetch', prefix], ['loopback'], s => warnings.push(s));
    }
    expect(warnings).toHaveLength(3);
    expect(() => faultRequest('fail', ['fetch', '/x'], ['loopback'])).toThrow(/loopback grant names no port/);
    expect(() => faultRequest('pass', ['fetch', 'backend'], ['loopback'])).toThrow(/loopback grant names no port/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('net.fetch self resolves relative path and self aliases on web and refuses native (#2317)', () => {
  const warnings = [], dir = mkdtempSync(join(tmpdir(), 'exact-self-origins-'));
  try {
    mkdirSync(join(dir, '.gen'), { recursive: true });
    mkdirSync(join(dir, '.exact'), { recursive: true });
    writeFileSync(join(dir, 'app.json'), '{}');
    writeFileSync(join(dir, '.exact/typescript-inputs.json'), JSON.stringify({ modules: [['app.ts', join(dir, 'app.ts')]], types: [] }));
    writeFileSync(join(dir, '.gen/admission-data.js'), 'export const tsGrantSet = { entries: [[1, "net.fetch self", ["fetch-self"]]] };');
    writeFileSync(join(dir, 'app.ts'), "export const grants = 'net.fetch self';\n");
    expect(fetchOrigins(dir)).toEqual(['self']);
    expect(nativeFetchOrigins(dir, {})).toEqual(['self']);

    expect(resolveFaultPrefix('self', ['self'], s => warnings.push(s), { host: 'web' })).toBe('/');
    expect(resolveFaultPrefix('self/api/items', ['self'], s => warnings.push(s), { host: 'web' })).toBe('/api/items');
    expect(resolveFaultPrefix('/api/items', ['self'], s => warnings.push(s), { host: 'web' })).toBe('/api/items');
    expect(resolveFaultPrefix('backend/api', ['http://127.0.0.1:4790'], s => warnings.push(s), { host: 'web' })).toBe('http://127.0.0.1:4790/api');
    expect(warnings).toEqual([]);

    expect(() => resolveFaultPrefix('/api/items', ['self'], () => {}, { host: 'ios' })).toThrow(/only available on web/);
    expect(() => resolveFaultPrefix('self', ['self'], () => {}, { host: 'macos' })).toThrow(/only available on web/);
    expect(() => resolveFaultPrefix('/api/items', ['self', 'https://api.example.com'], () => {}, { host: 'web' })).toThrow(/ambiguous between net\.fetch self/);
    expect(resolveFaultPrefix('self/api/items', ['self', 'https://api.example.com'], () => {}, { host: 'web' })).toBe('/api/items');
    expect(() => resolveFaultPrefix('self/api', ['https://api.example.com'], () => {}, { host: 'web' })).toThrow(/requires a net\.fetch self grant/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('faultGrants reads net.fetch grants under --url when webDist or EXACT_WEB_DIST names a build (#2569)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'exact-url-grants-'));
  try {
    mkdirSync(join(dir, '.gen'), { recursive: true });
    writeFileSync(join(dir, '.gen/admission-data.js'), 'export const tsGrantSet = { entries: [[1, "net.fetch self", ["fetch-self"]]] };');
    expect(faultGrants({ host: 'web', url: undefined, webDist: dir, env: {} })).toEqual(['self']);
    expect(faultGrants({ host: 'web', url: 'http://127.0.0.1:4123/', webDist: dir, env: {} })).toEqual(['self']);
    expect(faultGrants({ host: 'web', url: 'http://127.0.0.1:4123/', webDist: undefined, env: { EXACT_WEB_DIST: dir } })).toEqual(['self']);
    expect(faultGrants({ host: 'web', url: 'http://127.0.0.1:4123/', webDist: undefined, env: {} })).toEqual([]);
    expect(faultGrants({ host: 'ios', url: undefined, webDist: dir, env: { EXACT_WEB_DIST: dir } })).toEqual([]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a fault prefix past a granted origin matches it only at a path boundary, as the host matches a URL', async () => {
  const { prefixMatchesGrants } = await import('./agent-origins.mjs');
  const granted = ['http://localhost:3000', 'https://api.example.com'];
  for (const prefix of ['http://localhost:3000', 'http://localhost:3000/api', 'http://localhost:30', 'https://api.example.com/v1'])
    expect(prefixMatchesGrants(prefix, granted)).toBe(true);
  // No URL under a granted origin starts with these, so the fault changes nothing (host/web/faults.js `url.startsWith(prefix)`).
  for (const prefix of ['http://localhost:30001/api', 'https://api.example.com.evil/v1', 'https://api.example.comx'])
    expect(prefixMatchesGrants(prefix, granted)).toBe(false);
});
