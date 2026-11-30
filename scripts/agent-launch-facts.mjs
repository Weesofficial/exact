// Launch facts shared by the agent CLI, programmatic driver and test runner.
import { randomInt } from 'node:crypto';
import { fixtureResponse, fixtureStream, parseFaults } from '../host/web/faults.js';

export const AGENT_EPOCH = '2026-01-01T00:00:00Z';
/** The executor names `exactPage().platform` reports (`runner/src/page.rs` `Platform::name`). */
export const AGENT_PLATFORMS = ['android', 'ios', 'linux', 'macos', 'terminal', 'tvos', 'web', 'windows', 'watchos', 'headless'];

/** The fault table's launch lines (LLP 1103 D3; the runner's `Faults::parse`): `<prefix>` or `<prefix>\t<times>`, or a reload's whole entry. Refused here, before any process starts, as the host would. */
export function faultSpec(spec) {
  const lines = String(spec ?? '').split('\n').filter(l => l.trim());
  for (const line of lines) {
    const [prefix, ...fields] = line.split('\t'), counts = fields.slice(0, 4);
    if (fields[4]) {
      const o = JSON.parse(fields[4]);
      if (o && typeof o === 'object' && o.source === true) {
        if (o.message !== undefined && o.message !== null && typeof o.message !== 'string') throw new Error('fail source: message must be a string');
      } else {
        const st = o && typeof o === 'object' && o.stream !== undefined && o.status === undefined;
        if (st) { const s = fixtureStream(o.stream); if (fields[6]?.toUpperCase() === 'HEAD' && s.steps !== undefined) throw new Error('answer stream: explicit `method HEAD` cannot declare a streaming 2xx schedule'); }
        else fixtureResponse(o);
      }
    }
    if (!prefix) throw new Error('fail fetch: each fault names a non-empty URL prefix');
    if (fields.length > 7 || (fields[5] !== undefined && !/^\d+$/.test(fields[5])) || counts.some((c, i) => !(c === '-' || /^\d+$/.test(c)) && !(i === 3 && /^[01]$/.test(c)))) throw new Error(`fail fetch: an unreadable fault line: ${JSON.stringify(line)}`);
    if (counts[0] === '0') throw new Error('fail fetch: `times` is a positive integer');
  }
  const out = lines.join('\n'); if (lines.some(l => l.split('\t')[5]) && new TextEncoder().encode(out).length > 65536) throw new Error('answer fetch: launch fixtures exceed 64 KiB'); parseFaults(out); return out;
}

/** `address` as every browser carrier opens it: under the agent, with the launch facts, the drive's auth fixture,
 * whose sign-in URLs a held request shows whole (LLP 1146 D4), its storage, and hatches off when the drive turns them
 * off (LLP 1075.003.000.001 §2.6). */
export function agentPage(address, { facts, storage, env }) {
  address.searchParams.set('agent', '1');
  for (const [key, value] of Object.entries(facts)) if (key !== 'failFetch' && key !== 'substitutes' && key !== 'restoreSubstitutes') address.searchParams.set(key, value);
  if (env?.EXACT_AUTH_FIXTURE) address.searchParams.set('authFixture', env.EXACT_AUTH_FIXTURE);
  if (storage !== undefined) address.searchParams.set('storage', storage);
  if ((env?.EXACT_HATCHES ?? process.env.EXACT_HATCHES) === 'off') address.searchParams.set('hatches', 'off');
  address.href = withFaults(address.href, facts.failFetch); return address;
}

/** Mark a carried fault table (LLP 1103 D3); the carrier installs its bytes before page code. `undefined` keeps the marker. */
export function withFaults(href, failFetch) {
  if (failFetch === undefined) return href;
  failFetch = faultSpec(failFetch);
  const url = new URL(href);
  if (failFetch) url.searchParams.set('failFetch', '1'); else url.searchParams.delete('failFetch');
  return url.href;
}

/** The page address at another date at the clock's zero (a test's `reload`, LLP 1116.009 D1): `epoch` Unix ms, else the address as it is. */
export function withEpoch(href, epoch) {
  if (epoch === undefined) return href;
  const url = new URL(href);
  url.searchParams.set('epoch', String(epoch));
  return url.href;
}

export function launchFacts({seed, locale, formatLocale, timeZone, epoch, platform, failFetch, substitutes, restoreSubstitutes, env = {}}) {
  // `new`: a seed of this launch's own, drawn here once (as `--epoch now` reads the clock), for a drive against
  // a backend that remembers the ids a client made; `logs` names it, so `--seed <it>` replays the drive.
  seed = seed ?? env.EXACT_AGENT_SEED ?? 1;
  seed = seed === 'new' ? randomInt(2 ** 32) : Number(seed);
  // An ISO date, Unix milliseconds or `now` (the machine's clock, read here, once); hosts are told milliseconds.
  epoch = String(epoch ?? env.EXACT_AGENT_EPOCH ?? AGENT_EPOCH);
  epoch = epoch === 'now' ? Date.now() : /^\d+$/.test(epoch) ? Number(epoch) : /^\d{4}-\d\d-\d\d(T|$)/.test(epoch) ? Date.parse(epoch) : NaN;
  if (!Number.isSafeInteger(epoch) || epoch < 0) throw new Error('epoch: an ISO date, Unix milliseconds at or after 1970, or now');
  locale = locale ?? env.EXACT_AGENT_LOCALE ?? 'en-US';
  timeZone = timeZone ?? env.EXACT_AGENT_TIME_ZONE ?? 'UTC';
  // Below 2^32, as every host draws it (LLP 1116.005 D5): refused, not wrapped.
  if (!Number.isSafeInteger(seed) || seed < 0 || seed >= 2 ** 32) throw new Error('seed: a whole number from 0 through 2^32 - 1 (4294967295), or new');
  // Refuse malformed drive input before starting a process on any host.
  locale = Intl.getCanonicalLocales(locale)[0];
  if (!locale) throw new Error('locale: a BCP 47 language tag');
  new Intl.DateTimeFormat(locale, {timeZone}).format(0);
  // The Region's format apart from the language (`exactTime().formatLocale`); unsaid, the hosts answer the locale.
  formatLocale = formatLocale ?? env.EXACT_AGENT_FORMAT_LOCALE;
  if (formatLocale !== undefined) formatLocale = Intl.getCanonicalLocales(formatLocale)[0];
  platform = platform ?? env.EXACT_AGENT_PLATFORM;
  if (platform !== undefined && !AGENT_PLATFORMS.includes(platform)) throw new Error(`platform: unknown platform ${JSON.stringify(platform)}; choose from ${AGENT_PLATFORMS.join(', ')}`);
  failFetch = faultSpec(failFetch ?? env.EXACT_AGENT_FAIL_FETCH);
  return {seed, locale, timeZone, epoch, ...(platform ? {platform} : {}), ...(substitutes ? {substitutes: {...substitutes}} : {}), ...(restoreSubstitutes ? {restoreSubstitutes: true} : {}), ...(formatLocale ? {formatLocale} : {}), ...(failFetch ? {failFetch} : {})};
}

export function launchEnvironment(facts, host) {
  return {...(facts.substitutes && host !== 'web' ? {EXACT_AGENT_SUBSTITUTES: JSON.stringify({ values: facts.substitutes, restore: !!facts.restoreSubstitutes, target: host })} : {}), ...(host !== 'web' ? {TZ: facts.timeZone} : {}), EXACT_AGENT_SEED: String(facts.seed), EXACT_AGENT_LOCALE: facts.locale, EXACT_AGENT_TIME_ZONE: facts.timeZone, EXACT_AGENT_EPOCH: String(facts.epoch), ...(facts.formatLocale ? {EXACT_AGENT_FORMAT_LOCALE: facts.formatLocale} : {}), ...(facts.platform ? {EXACT_AGENT_PLATFORM: facts.platform} : {}), ...(facts.failFetch ? {EXACT_AGENT_FAIL_FETCH: facts.failFetch} : {})};
}

/** When `prefer platform` runs on a different host, check whether a mounted native view or hatch is unavailable here. */
export function unsupportedPlatformView(nodes, manifest, scope, preferred, line, testName) {
  if (!preferred || preferred === scope || !manifest || !Array.isArray(nodes)) return null;
  const modules = new Map();
  for (const item of Array.isArray(manifest.modules) ? manifest.modules : []) {
    if (typeof item === 'string') modules.set(item, null);
    else if (item?.tag) modules.set(item.tag, Array.isArray(item.hosts) ? item.hosts : null);
  }
  const hatches = manifest.hatches && !Array.isArray(manifest.hatches) && typeof manifest.hatches === 'object' ? manifest.hatches : null;
  for (const node of nodes) {
    if (node.type === 'NativeView') {
      const tag = node.props?.nativeViewModuleName ?? node.module;
      if (tag && modules.has(tag)) {
        const hosts = modules.get(tag);
        if (hosts && !hosts.includes(scope)) {
          return `line ${line}: prefer platform ${JSON.stringify(preferred)} mounted native view ${JSON.stringify(tag)}, which ${scope} does not provide (only ${hosts.join(', ')}); scope this test with \`test ${JSON.stringify(testName)} on ${hosts.join(', ')}\``;
        }
        if (scope === 'linux' && (!hosts || !hosts.includes('linux'))) {
          return `line ${line}: prefer platform ${JSON.stringify(preferred)} mounted native view ${JSON.stringify(tag)}, which ${scope} does not provide; scope this test with \`test ${JSON.stringify(testName)} on ${preferred}\``;
        }
      }
    }
    const word = node.props?.hatch;
    if (word && hatches && Array.isArray(hatches[word]) && !hatches[word].includes(scope)) {
      return `line ${line}: prefer platform ${JSON.stringify(preferred)} mounted hatch ${JSON.stringify(word)}, which ${scope} does not provide (only ${hatches[word].join(', ')}); scope this test with \`test ${JSON.stringify(testName)} on ${hatches[word].join(', ')}\``;
    }
  }
  return null;
}

/** What had failed when a test launched: nothing (LLP 1146 D4). */
export const NO_FAILURES = Object.freeze({ failures: {}, failed: {}, mutations: {}, faults: {}, sourceFaultMessages: {}, journal: 0 });

const faultMarkKey = (f) => f.family === 'stream' || f.family === 'source' || f.method !== undefined
  ? JSON.stringify([f.family ?? 'fetch', f.prefix, f.method ?? null])
  : f.prefix;

const faultFailureCount = (f) => f.failureHits ?? (
  f.family === 'source' ? f.hits
    : f.stream ? (f.stream.body !== undefined && f.stream.status >= 400 ? f.hits : 0)
    : !f.response || f.response.status >= 400 ? f.hits : 0
);

/** What has failed so far, to compare with an earlier mark (`unarranged`): each resource's refusals (`state.failures`,
 * a development build's) and its latest reason, each send's failure, how often each fault fired, and the journal's cursor. */
export async function failureMark(s) {
  const state = await s.state();
  const journal = (await s.op({ op: 'logs', since: Number.MAX_SAFE_INTEGER }).catch(() => null))?.next ?? 0;
  const list = state.faults ?? [];
  return {
    failures: Object.fromEntries(Object.entries(state.failures ?? {}).map(([name, f]) => [name, f.count])),
    failed: state.failed ?? {},
    mutations: state.mutationFailures ?? {},
    faults: Object.fromEntries(list.map((f) => [faultMarkKey(f), faultFailureCount(f)])),
    sourceFaultMessages: Object.fromEntries(list.filter((f) => f.family === 'source').map((f) => [faultMarkKey(f), f.message ?? 'source failed (driver fault)'])),
    journal,
  };
}

/** The failures between two marks that the test did not arrange (LLP 1146 D4): a resource refused while no fault
 * fired (a fault's failures are the test's), a send that failed whose name no `expect refusal` gives and no source
 * fault arranged, and the runner's churn alerts. One line each. */
export function unarranged(was, now, { refusals = [], churn = [] } = {}) {
  const out = [];
  const faulted = Object.entries(now.faults).some(([key, hits]) => hits > (was.faults[key] ?? 0));
  if (!faulted) {
    for (const [name, count] of Object.entries(now.failures)) {
      if (refusals.includes(name)) continue;
      const more = count - (was.failures[name] ?? 0);
      if (more > 0) out.push(`resource ${name} was refused ${more === 1 ? 'once' : `${more} times`}${now.failed[name] ? ` (${now.failed[name]})` : ''}`);
    }
    // A host that counts no refusals still names what failed.
    for (const [name, why] of Object.entries(now.failed)) if (!refusals.includes(name) && !(name in now.failures) && !(name in was.failed)) out.push(`resource ${name} failed (${why})`);
  }
  const firedSourceMessages = new Set(
    Object.entries(now.sourceFaultMessages ?? {})
      .filter(([key]) => (now.faults[key] ?? 0) > (was.faults[key] ?? 0))
      .map(([, message]) => message),
  );
  for (const [name, f] of Object.entries(now.mutations)) {
    if (refusals.includes(name) || JSON.stringify(f) === JSON.stringify(was.mutations[name])) continue;
    if (f.code === 'error' && firedSourceMessages.has(f.message)) continue;
    out.push(`send ${name} failed (${f.code}: ${f.message})`);
  }
  return [...out, ...churn];
}

/** The runner's churn alerts in journal lines (`query.rs` `count_churn`), without their time stamps. */
export function churnLines(lines) {
  return (Array.isArray(lines) ? lines : []).map(String).filter((l) => / was asked \d+ times in a second/.test(l)).map((l) => l.replace(/^t=\S+\s+/, ''));
}
