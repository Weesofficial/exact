// A shared snapback4 dev server's head and clock, read before and during a test run (`agent-test.mjs`).

/** A `snapback4 dev` server's commit head (`seq` of `GET /changes`), asked as its first declared persona; null for
 * any other backend (no `/dev/status`: `serve`, a server of another kind), one not reached, or a refused ask. The
 * tests of a run share that server and every write before the run (sb4 farm wave 7, E1: six builds read a rerun's
 * or an earlier test's rows as an app bug), so a failed test says how many commits it began with. Advice only. */
export async function backendHead(origin, ms = 1000) {
  const get = async (path, headers) => { const r = await fetch(origin + path, { headers, signal: AbortSignal.timeout(ms) }); return r.ok ? r.json() : null; };
  try {
    const status = await get('/dev/status');
    if (typeof status?.storeId !== 'string') return null;
    const changes = await get('/changes?since=0', { 'x-snapback-persona': status.personas?.[0] ?? 'exact' });
    return Number.isInteger(changes?.seq) ? changes.seq : null;
  } catch { return null; }
}
export async function backendClock(origin, ms = 1000) {
  try {
    const response = await fetch(`${origin}/dev/status`, {signal: AbortSignal.timeout(ms)});
    const status = response.ok ? await response.json() : null;
    return typeof status?.storeId === 'string' && Number.isFinite(status.now) ? status.now : null;
  } catch { return null; }
}
export function backendClockNote(epoch, now, origin) {
  if (!Number.isFinite(epoch) || !Number.isFinite(now) || Math.abs(epoch - now) <= 86_400_000) return null;
  return `drive epoch ${new Date(epoch).toISOString()} differs from the backend clock at ${origin} (${new Date(now).toISOString()}) by more than a day; deadlines, ages and windows use different clocks. Write \`epoch now\` to follow real time, or set both clocks deliberately.`;
}
