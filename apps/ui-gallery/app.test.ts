// `bun test apps/ui-gallery`: the page's reader of the gallery module's sidebar bar height, through the resource's own
// answer. The module's measuring is SidebarBarHeightTests.swift's.
import { expect, test } from 'bun:test';
import { answer } from './app.ts';

type Reply = { height?: number };

// A module whose `call` gives `now` (or throws it, when it is an Error) and whose `later` gives what `later` makes
function module(now: Reply | Error, later: () => Promise<Reply> = () => Promise.reject(new Error('not asked'))) {
  const asked: string[] = [];
  return {
    asked,
    native: {
      available: true,
      watch: (topic: string) => { asked.push(`watch ${topic}`); },
      call: (request: { op: string }) => {
        asked.push(`call ${request.op}`);
        if (now instanceof Error) throw now;
        return now;
      },
      later: (request: { op: string }) => { asked.push(`later ${request.op}`); return later(); },
    },
  };
}

const height = (native: unknown, platform = 'ios') => (answer as Function)('sidebarBarHeight', [platform], {}, {}, native);

test("before the module's first check the page waits for the settled height, and takes 0 where the request is refused", async () => {
  const waits = module({}, () => Promise.resolve({ height: 58 }));
  expect(await height(waits.native)).toBe(58);
  expect(waits.asked).toEqual(['watch gallery-sidebar-bar', 'call sidebarBarHeight', 'later sidebarBarHeight']);

  const refused = module({}, () => Promise.reject(new Error('no worker')));
  expect(await height(refused.native)).toBe(0);
});

test('once settled the page takes the height at once, and 0 where the module refuses the call or is not on iOS', () => {
  const settled = module({ height: 58 });
  expect(height(settled.native)).toBe(58);
  expect(settled.asked).toEqual(['watch gallery-sidebar-bar', 'call sidebarBarHeight']);

  expect(height(module(new Error('not loaded')).native)).toBe(0);
  expect(height(module({ height: 58 }).native, 'android')).toBe(0);
});
