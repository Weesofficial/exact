// Grant origin extraction and fetch-fault prefix resolution shared by agent drives and tests (#2317).
import { readFileSync, existsSync } from 'node:fs';
import { connect } from 'node:net';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { isLoopback } from '../host/web/navigation/network.js';
import { declaredSettings, settingValues } from '../js/bake/src/__exact_env.mjs';
import { backendOrigin, backendOriginSelection, literalBackendOrigin, staticFacts } from '../js/bake/src/typescript.mjs';
import { appSettings } from './app-imports.mjs';
import { faultRequest as rawFaultRequest } from './agent-prefer.mjs';

const snapbackDevice = existsSync(new URL('../snapback4/web/device-build.mjs', import.meta.url))
  ? await import('../snapback4/web/device-build.mjs')
  : null;

/** The origins a web build's sources may fetch: its data module's `net.fetch` grants, as host/web-js/build.mjs
 * writes them into the page's admission data, and its declared sources' (LLP 1162.001 D3), which the module carries
 * (none for a wasm build). */
export function fetchOrigins(dist) {
  const read = f => { try { return readFileSync(resolve(dist, '.gen', f), 'utf8'); } catch { return ''; } };
  const text = read('admission-data.js') + read('app.js');
  return [...new Set([...text.matchAll(/"(?:development )?net\.fetch (self|loopback|https?:(?:\/\/[^/"\s]+)?)[/"]/g)].map((m) => m[1]))];
}

/** The loopback ones: a backend on this machine the tests talk to. */
export const loopbackOrigins = (dist) => fetchOrigins(dist).filter((o) => /^https?:\/\/(?:127\.0\.0\.1|localhost|\[::1\])(?::\d+)?$/.test(o));

/** The source that selected the built backend, with a stale build stated explicitly. */
export function backendOriginSource(app, origin, env = process.env) {
  const dir = typeof app === 'string' ? app : app.dir;
  if (!dir) return 'built net.fetch grant';
  const selected = backendOriginSelection(dir, env);
  if (selected?.origin === origin) return selected.source;
  let code = ''; try { code = readFileSync(resolve(dir, 'app.ts'), 'utf8'); } catch { /* no TypeScript source */ }
  const literal = /\bconst\s+origin\s*=\s*['"`](https?:\/\/[^'"`]+)['"`]/.exec(code)?.[1]?.replace(/\/+$/, '');
  if (!selected && literal === origin) return 'app.ts origin literal';
  const at = value => { try { return new URL(value).origin; } catch { return null; } };
  const names = declaredSettings(dir), placeholder = name => `http://${name.toLowerCase().replaceAll('_', '-')}.setting.invalid`;
  let grants = '';
  try {
    const parse = createRequire(import.meta.url)('rolldown/utils').parseSync;
    const settings = appSettings(dir, Object.fromEntries(names.map(name => [name, placeholder(name)])));
    grants = staticFacts(settings.code, parse, { load: settings.load }).grants ?? '';
  } catch { /* a module the bake refuses: no setting is named */ }
  const fetched = new Set(grants.split('\n').map(line => /^\s*(?:development\s+)?net\.fetch\s+(\S+)/.exec(line)?.[1]).filter(Boolean).map(at));
  const setting = Object.entries(settingValues(dir, names, env)).find(([name, s]) => s && at(s.value) === origin && fetched.has(at(placeholder(name))));
  return setting ? `import.meta.env.${setting[0]} from ${setting[1].source}` : 'built net.fetch grant (rebuild after changing the backend selection)';
}

const listening = (origin, ms = 1000) => new Promise((done) => {
  const { hostname, port, protocol } = new URL(origin), socket = connect({ host: hostname.replace(/^\[|\]$/g, ''), port: Number(port || (protocol === 'https:' ? 443 : 80)) });
  const end = (ok) => { socket.destroy(); done(ok); };
  socket.setTimeout(ms, () => end(false)).once('connect', () => end(true)).once('error', () => end(false));
});

/** Before a web run, every loopback origin the app fetches is asked whether anything listens. */
export async function backendPreflight(app, dist, say = console.error) {
  const down = [];
  for (const origin of loopbackOrigins(dist)) if (!(await listening(origin))) down.push(origin);
  if (!down.length) return snapbackDevice?.devicePreflight(app, fetchOrigins(dist).filter((o) => /^https?:\/\//.test(o)));
  const what = `no backend at ${down.map(origin => `${origin} (source: ${backendOriginSource(app, origin)})`).join(', ')}: nothing listens there, and app.ts fetches it (a net.fetch grant)`;
  if (!snapbackDevice?.mountsSnapback(app)) return say(`note: ${what}; a test that loads from it fails`);
  throw new Error(`${what}. The app's Snapback client cannot open data that has never synced, so every test would fail. Start the server first, from the backend's directory (\`npx snapback4 dev --port ${new URL(down[0]).port || 80}\`, seeded if the tests read seeded rows), then run the tests again.`);
}

/** The origins a native run's fetch faults resolve against, with no web build's admission data to read. */
export function nativeFetchOrigins(dir, env = process.env) {
  let contract = ''; try { contract = readFileSync(resolve(dir, 'app.contract'), 'utf8'); } catch { /* none */ }
  const declared = [...contract.matchAll(/^\s+url\s+"(https?:\/\/[^/?#{"\s]+)/gm)].map(m => m[1]);
  let code; try { code = readFileSync(resolve(dir, 'app.ts'), 'utf8'); } catch { return [...new Set(declared)]; }
  const parse = createRequire(import.meta.url)('rolldown/utils').parseSync;
  const origin = backendOrigin(dir, env) ?? literalBackendOrigin(code, parse);
  if (origin) return [origin];
  let grants = '';
  try {
    const settings = appSettings(dir, env);
    grants = staticFacts(settings.code, parse, { load: settings.load }).grants ?? '';
  } catch { return []; }
  return [...new Set([...declared, ...grants.split('\n').map(line => /^\s*(?:development\s+)?net\.fetch\s+(self|loopback|https?:(?:\/\/[^/\s]+)?)(?:\/|\s|$)/.exec(line)?.[1]).filter(Boolean)])];
}

/** Whether `prefix` names or prefixes an http(s) loopback URL admitted by `net.fetch loopback` (LLP 1016 D6). */
const isLoopbackPrefix = (prefix) => {
  if (/^https?:(?:\/\/)?$/.test(prefix)) return true;
  try { const u = new URL(prefix); return (u.protocol === 'http:' || u.protocol === 'https:') && isLoopback(u.hostname); }
  catch { return false; }
};

/** Resolve the built grant alias (`backend`, `self`, `self/…`, `/…`) and diagnose a fault that cannot meet a granted URL. */
export function resolveFaultPrefix(prefix, origins, say = console.warn, { host } = {}) {
  const unique = [...new Set(origins.map(o => o.replace(/\/+$/, '')))];
  const hasSelf = unique.includes('self');
  if (prefix === 'self' || prefix.startsWith('self/')) {
    if (!hasSelf) throw new Error(`fetch ${JSON.stringify(prefix)} requires a net.fetch self grant; found ${unique.join(', ') || 'none'}.`);
    if (host && host !== 'web') throw new Error(`fetch ${JSON.stringify(prefix)} resolves to net.fetch self, which is only available on web (native hosts have no page origin).`);
    return prefix === 'self' ? '/' : prefix.slice('self'.length);
  }
  if (prefix === 'backend' || prefix.startsWith('backend/') || prefix.startsWith('/')) {
    const isBackend = prefix === 'backend' || prefix.startsWith('backend/');
    const tail = isBackend ? prefix.slice('backend'.length) : prefix;
    const concrete = unique.filter(origin => /^https?:\/\//.test(origin));
    const loopback = concrete.filter(origin => /^https?:\/\/(?:127\.0\.0\.1|localhost|\[::1\])(?::\d+)?$/.test(origin));
    const candidates = loopback.length ? loopback : concrete;
    if (!isBackend && hasSelf) {
      if (candidates.length === 0) {
        if (host && host !== 'web') throw new Error(`fetch ${JSON.stringify(prefix)} resolves to net.fetch self, which is only available on web (native hosts have no page origin).`);
        return prefix;
      }
      throw new Error(`fetch ${JSON.stringify(prefix)} is ambiguous between net.fetch self and ${candidates.join(', ')}; write ${JSON.stringify('self' + prefix)} for the page origin or a full URL for the backend.`);
    }
    if (candidates.length === 0 && unique.includes('loopback')) throw new Error(`fetch ${JSON.stringify(prefix)} cannot resolve a backend from net.fetch loopback because a loopback grant names no port; use a literal URL.`);
    if (candidates.length !== 1) throw new Error(`fetch ${JSON.stringify(prefix)} needs exactly one net.fetch origin; found ${candidates.length}. Use a literal URL for a multi-backend app.`);
    return tail ? candidates[0] + tail : candidates[0];
  }
  const matches = origin => origin === 'loopback' ? isLoopbackPrefix(prefix) : origin === 'self' ? false : /^https?:$/.test(origin)
    ? prefix === origin || prefix.startsWith(`${origin}//`)
    : origin.startsWith(prefix) || prefix.startsWith(origin + '/') || prefix === origin;
  if (!unique.some(matches))
    say(`warning: fetch fault prefix ${JSON.stringify(prefix)} matches no granted origin (${unique.join(', ') || 'none'}); it will not intercept the backend`);
  return prefix;
}

/** Whether a resolved fault prefix matches at least one granted origin (including relative `/…` under `net.fetch self`). */
export function prefixMatchesGrants(prefix, granted) {
  if (prefix.startsWith('/')) return granted.includes('self');
  return granted.some((o) => o === 'loopback' ? isLoopbackPrefix(prefix) : /^https?:$/.test(o)
    ? prefix === o || prefix.startsWith(`${o}//`)
    : o.startsWith(prefix) || prefix.startsWith(o + '/') || prefix === o);
}

/** `"backend"`, `"self"`, and `"/…"` follow the app's net.fetch grants at test runtime. Literal prefixes stay literal. */
export function backendFetchPrefixes(tests, origins, opts = {}) {
  const unique = [...new Set(origins.map(o => o.replace(/\/+$/, '')))];
  for (const t of tests) for (const step of t.steps) {
    if (!['fail-fetch', 'answer-fetch', 'pass-fetch', 'hold-fetch', 'release-fetch', 'answer-stream', 'pass-stream'].includes(step.op)) continue;
    step.prefix = resolveFaultPrefix(step.prefix, unique, console.warn, opts);
  }
  return tests;
}

export function faultRequest(op, args, origins = [], say = console.warn, opts = {}) {
  if (args[0] !== 'fetch' || !args[1]) return rawFaultRequest(op, args);
  return rawFaultRequest(op, [args[0], resolveFaultPrefix(args[1], origins, say, opts), ...args.slice(2)]);
}
