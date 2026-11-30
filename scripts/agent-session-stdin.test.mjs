import { expect, test } from 'bun:test';
import { Readable } from 'node:stream';
import { main } from './agent.mjs';

function makeAttachedSession() {
  const carrier = { host: 'macos', attached: true, closed: false };
  const s = {
    carrier,
    host: 'macos',
    async op(req) {
      if (req.op === 'tags') return { generation: 1, epoch: 1, incarnation: 1, clock: 0 };
      if (req.op === 'logs') return { lines: [], from: 0, next: 0 };
      return { ok: true };
    },
    async tree() {
      return { generation: 1, epoch: 1, incarnation: 1, clock: 0, nodes: [{ id: 1, depth: 0, type: 'View', props: { testId: 'main' } }] };
    },
    async state() { return { slots: { count: 1 }, derives: {}, resources: {}, pending: [] }; },
    async close() { carrier.closed = true; },
  };
  return s;
}

test('--stdin streams ops over one persistent connection and keeps going after per-op errors (#689)', async () => {
  let opens = 0;
  const s = makeAttachedSession();
  const out = [];
  const origLog = console.log;
  console.log = line => out.push(line);
  try {
    const input = Readable.from(['tree\n', '\n', 'state\n', 'unknownop\n', 'tree\n']);
    const code = await main(['macos', '--attach', '--stdin', '--json'], {
      open: async () => { opens++; return s; },
      stdin: input,
    });
    expect(code).toBe(0);
    expect(opens).toBe(1);
    const parsed = out.map(l => JSON.parse(l));
    expect(parsed[0].nodes[0].props.testId).toBe('main');
    expect(parsed[1].slots.count).toBe(1);
    expect(parsed[2].error).toContain('unknown op: unknownop');
    expect(parsed[3].nodes[0].props.testId).toBe('main');

    await expect(main(['macos', '--attach', '--stdin', 'tree'], { open: async () => s })).rejects.toThrow(/pass no positional operations/);
  } finally {
    console.log = origLog;
  }
});
