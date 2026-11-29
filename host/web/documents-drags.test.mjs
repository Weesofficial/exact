// The web's drag tracker (documents-glue.js `hearDrags`; LLP 1094.001 D2): a node a drop still waiting for its files
// was over holds a newer drag's enter until that drop lands, a leave of the newer drag cancels it, and the newer
// drag's own drop hears its enter first.
import { expect, test } from 'bun:test';

/** The tracker over one zone that hears drags while `allowed()`, with the document's drag events in hand. */
async function tracker(allowed = () => true) {
  const listeners = {}, heard = [], before = { document: globalThis.document, exact: globalThis.exact };
  const zone = { parentNode: null, isConnected: true };
  globalThis.document = { addEventListener: (type, listener) => { listeners[type] = listener; }, elementFromPoint: () => zone };
  globalThis.exact = {};
  await import(`./documents-glue.js?drags=${Date.now()}${Math.random()}`);
  for (const kind of ['dragenter', 'dragleave']) globalThis.exact.documents.hearDrags(zone, kind, allowed, () => heard.push(kind));
  const event = (target) => ({ target, clientX: 10, clientY: 20, dataTransfer: { types: ['Files'] } });
  const send = (type, target) => { const e = event(target); listeners[type](e); return e; };
  return { zone, heard, send, done: () => Object.assign(globalThis, before) };
}

test('a drop that waits holds a newer drag\'s enter at its nodes until it lands', async () => {
  const { zone, heard, send, done } = await tracker();
  try {
    send('dragenter', zone);
    const first = send('drop', zone);
    first.exactTaken = true;
    first.exactWaits();
    send('dragenter', zone);
    expect(heard).toEqual(['dragenter']);
    first.exactLands();
    expect(heard).toEqual(['dragenter', 'dragenter']);
  } finally { done(); }
});

test('a newer drag that leaves while the drop waits is neither entered nor left', async () => {
  const { zone, heard, send, done } = await tracker();
  try {
    send('dragenter', zone);
    const first = send('drop', zone);
    first.exactTaken = true;
    first.exactWaits();
    send('dragenter', zone);
    send('dragleave', zone);
    first.exactLands();
    expect(heard).toEqual(['dragenter']);
  } finally { done(); }
});

test('a newer drag that drops while the drop waits hears its enter before its drop, and once', async () => {
  const { zone, heard, send, done } = await tracker();
  try {
    send('dragenter', zone);
    const first = send('drop', zone);
    first.exactTaken = true;
    first.exactWaits();
    send('dragenter', zone);
    expect(heard).toEqual(['dragenter']);
    send('drop', zone).exactTaken = true;
    expect(heard).toEqual(['dragenter', 'dragenter']);
    first.exactLands();
    expect(heard).toEqual(['dragenter', 'dragenter']);
  } finally { done(); }
});

test('a held enter at a node the waiting drop\'s action disabled is dropped, with no leave after it', async () => {
  let allowed = true;
  const { zone, heard, send, done } = await tracker(() => allowed);
  try {
    send('dragenter', zone);
    const first = send('drop', zone);
    first.exactTaken = true;
    first.exactWaits();
    send('dragenter', zone);
    allowed = false;
    first.exactLands();
    send('dragleave', zone);
    expect(heard).toEqual(['dragenter']);
  } finally { done(); }
});

/** The tracker over one zone that hears `dragover` and takes drops (LLP 1094.000 D18), with the document's drag events,
 * the frames it asks for and what the zone heard in hand; `done()` puts the globals back. */
async function hoverTracker() {
  const listeners = {}, heard = [], frames = new Map(), before = { document: globalThis.document, exact: globalThis.exact, requestAnimationFrame: globalThis.requestAnimationFrame, cancelAnimationFrame: globalThis.cancelAnimationFrame };
  let rect = { left: 0, top: 0 }, next = 1;
  const zone = { parentNode: null, isConnected: true, getBoundingClientRect: () => rect, exactDrop: { allowed: () => true } };
  globalThis.document = { addEventListener: (type, listener) => { listeners[type] = listener; }, elementFromPoint: () => zone };
  globalThis.exact = {};
  globalThis.requestAnimationFrame = (f) => { frames.set(next, f); return next++; };
  globalThis.cancelAnimationFrame = (id) => frames.delete(id);
  await import(`./documents-glue.js?hover=${Date.now()}${Math.random()}`);
  // As a binding does: the record at the zone's current place, taken before any handler of the step runs
  const capture = (e) => `${e.clientX - rect.left},${e.clientY - rect.top}`;
  for (const kind of ['dragover']) globalThis.exact.documents.hearDrags(zone, kind, () => true, (e) => heard.push(`${e.clientX},${e.clientY},${e.exactAnswer}`), capture);
  const event = (target, x, y, extra = {}) => ({ target, clientX: x, clientY: y, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, dataTransfer: { types: ['Files'], effectAllowed: 'all' }, ...extra });
  const send = (type, target, x = 10, y = 20, extra) => { const e = event(target, x, y, extra); listeners[type](e); return e; };
  const frame = () => { const due = [...frames.values()]; frames.clear(); for (const f of due) f(); };
  const done = () => Object.assign(globalThis, before);
  return { zone, heard, send, frame, frames, done, move: (to) => { rect = to; } };
}

test('a zone hears where a drag is at the next frame, once for each change, with its answer', async () => {
  const { zone, heard, send, frame, done, move } = await hoverTracker();
  try {
    send('dragenter', zone, 10, 20);
    expect(heard).toEqual([]);
    frame();
    expect(heard).toEqual(['10,20,copy']);
    // Nothing changed: the next frame sends nothing
    frame();
    expect(heard).toEqual(['10,20,copy']);
    // Two native events in one frame: the latest
    send('dragover', zone, 11, 20);
    send('dragover', zone, 12, 20);
    frame();
    expect(heard).toEqual(['10,20,copy', '12,20,copy']);
    // A still drag over content that moved under it (a scroll): heard again at the frame
    move({ left: 0, top: -30 });
    frame();
    expect(heard).toEqual(['10,20,copy', '12,20,copy', '12,20,copy']);
    // A source that allows no copy: the answer is none
    send('dragover', zone, 12, 20, { dataTransfer: { types: ['Files'], effectAllowed: 'move' } });
    frame();
    expect(heard.at(-1)).toBe('12,20,none');
  } finally { done(); }
});

test('a release sends no waiting dragover, and the driver\'s probe is no drag', async () => {
  const { zone, heard, send, frame, frames, done } = await hoverTracker();
  try {
    send('dragenter', zone, 10, 20);
    send('drop', zone, 10, 20).exactTaken = true;
    expect(frames.size).toBe(0);
    frame();
    expect(heard).toEqual([]);
    // The Chrome driver's acceptance probe (agent-drag.mjs) moves nothing and asks for no frame
    send('dragover', zone, 50, 50, { exactProbe: true });
    expect(frames.size).toBe(0);
  } finally { done(); }
});

test('a drop that waits holds a newer drag\'s dragover at its nodes until it lands', async () => {
  const { zone, heard, send, frame, done } = await hoverTracker();
  try {
    send('dragenter', zone, 10, 20);
    frame();
    const first = send('drop', zone, 10, 20);
    first.exactTaken = true;
    first.exactWaits();
    send('dragenter', zone, 10, 20);
    frame();
    expect(heard).toEqual(['10,20,copy']);
    first.exactLands();
    frame();
    expect(heard).toEqual(['10,20,copy', '10,20,copy']);
  } finally { done(); }
});

/** The tracker over an outer element and an inner one inside it, each hearing `kinds` with records its binding takes at
 * its place (`rects`), with the document's drag events, the frames and the clock in hand; `done()` puts the globals
 * back. `log` lists `<element> <kind> <record> [<answer>]`. */
async function pageTracker(kinds = ['dragenter', 'dragover', 'dragleave']) {
  const listeners = {}, log = [], frames = new Map(), rects = { outer: { left: 0, top: 0 }, inner: { left: 5, top: 5 } };
  const before = { document: globalThis.document, exact: globalThis.exact, requestAnimationFrame: globalThis.requestAnimationFrame, cancelAnimationFrame: globalThis.cancelAnimationFrame, performance: globalThis.performance };
  let next = 1, now = 0, hit;
  const outer = { name: 'outer', parentNode: null, isConnected: true, allowed: true }, inner = { name: 'inner', parentNode: outer, isConnected: true, allowed: true };
  outer.contains = (el) => el === outer || el === inner;
  inner.contains = (el) => el === inner;
  hit = inner;
  globalThis.document = { addEventListener: (type, listener) => { listeners[type] = listener; }, elementFromPoint: () => hit };
  globalThis.exact = {};
  globalThis.requestAnimationFrame = (f) => { frames.set(next, f); return next++; };
  globalThis.cancelAnimationFrame = (id) => frames.delete(id);
  globalThis.performance = { now: () => now };
  await import(`./documents-glue.js?page=${Date.now()}${Math.random()}`);
  const handlers = { outer: {}, inner: {} };
  for (const el of [outer, inner]) {
    const capture = (e) => `${e.clientX - rects[el.name].left},${e.clientY - rects[el.name].top}`;
    for (const kind of kinds) {
      globalThis.exact.documents.hearDrags(el, kind, () => el.allowed, (e) => {
        log.push(`${el.name} ${kind} ${e.exactLine}${kind === 'dragover' ? ` ${e.exactAnswer}` : ''}`);
        handlers[el.name][kind]?.(e);
      }, capture);
    }
  }
  const event = (target, x, y, extra = {}) => ({ target, clientX: x, clientY: y, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, dataTransfer: { types: ['Files'], effectAllowed: 'all' }, ...extra });
  const send = (type, target, x = 10, y = 20, extra) => { const e = event(target, x, y, extra); listeners[type](e); return e; };
  const frame = () => { const due = [...frames.values()]; frames.clear(); for (const f of due) f(); };
  const done = () => Object.assign(globalThis, before);
  return { outer, inner, log, rects, handlers, send, frame, frames, done, at: (el) => { hit = el; }, wait: (ms) => { now += ms; } };
}

test('every element hears the record taken before any handler of the frame ran', async () => {
  const { outer, inner, log, rects, handlers, send, frame, done } = await pageTracker(['dragover']);
  try {
    send('dragenter', inner, 10, 20);
    // The inner element's action moves its ancestor: the ancestor still hears where the drag was over it at the frame
    handlers.inner.dragover = () => { rects.outer = { left: -30, top: 0 }; };
    frame();
    expect(log).toEqual(['inner dragover 5,15 none', 'outer dragover 10,20 none']);
    // At the next frame the ancestor's own record changed with the move, and the inner one's did not
    handlers.inner.dragover = undefined;
    frame();
    expect(log.slice(2)).toEqual(['outer dragover 40,20 none']);
  } finally { done(); }
});

test('a drop nothing takes holds a newer drag\'s enter until its own leave has gone out', async () => {
  const { inner, log, send, done } = await pageTracker(['dragenter', 'dragleave']);
  try {
    send('dragenter', inner, 10, 20);
    send('drop', inner, 10, 20);
    // The newer drag comes over the element before the drop's deferred leave
    send('dragenter', inner, 12, 20);
    expect(log).toEqual(['inner dragenter 5,15', 'outer dragenter 10,20']);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(log.slice(2)).toEqual(['inner dragleave 5,15', 'outer dragleave 10,20', 'inner dragenter 7,15', 'outer dragenter 12,20']);
  } finally { done(); }
});

test('a release takes its target and every record before any crossing handler runs', async () => {
  const { outer, inner, log, rects, handlers, send, done } = await pageTracker(['dragenter', 'dragleave']);
  try {
    inner.exactDrop = { allowed: () => inner.allowed, capture: (e) => `${e.clientX - rects.inner.left},${e.clientY - rects.inner.top}` };
    send('dragenter', outer, 10, 20);
    // The release lands on the inner element, whose enter moves both elements: each still hears where it was
    handlers.inner.dragenter = () => { rects.inner = { left: 50, top: 50 }; rects.outer = { left: 50, top: 50 }; };
    const drop = send('drop', inner, 10, 20);
    expect(log).toEqual(['outer dragenter 10,20', 'inner dragenter 5,15']);
    expect(drop.exactDropAt).toEqual({ el: inner, line: '5,15' });
  } finally { done(); }
});

test('a lost exit ends the hover a second after the last native event, and the next event brings it back', async () => {
  const { inner, log, send, frame, frames, done, wait } = await pageTracker(['dragover', 'dragleave']);
  try {
    send('dragenter', inner, 10, 20);
    frame();
    expect(log).toEqual(['inner dragover 5,15 none', 'outer dragover 10,20 none']);
    // The element the drag entered is removed: the browser's leave at it reaches no listener here
    inner.isConnected = false;
    wait(500);
    frame();
    expect(frames.size).toBe(1);
    wait(600);
    frame();
    expect(log.slice(2)).toEqual(['outer dragleave 10,20']);
    expect(frames.size).toBe(0);
    // The drag was still there after all: its next native event finds the chain again
    inner.isConnected = true;
    send('dragover', inner, 10, 20);
    expect(log.slice(3)).toEqual([]);
    frame();
    expect(log.slice(3)).toEqual(['inner dragover 5,15 none', 'outer dragover 10,20 none']);
  } finally { done(); }
});

test('a point no element is under sends nothing, and the frames go on', async () => {
  const { inner, log, send, frame, frames, done, at } = await pageTracker(['dragover']);
  try {
    send('dragenter', inner, 10, 20);
    at(null);
    frame();
    expect(log).toEqual([]);
    expect(frames.size).toBe(1);
    at(inner);
    frame();
    expect(log).toEqual(['inner dragover 5,15 none', 'outer dragover 10,20 none']);
  } finally { done(); }
});

test('no frame is asked for once no element on the page hears dragover', async () => {
  const { outer, inner, send, frames, done } = await pageTracker(['dragover']);
  try {
    outer.isConnected = inner.isConnected = false;
    send('dragenter', inner, 10, 20);
    expect(frames.size).toBe(0);
  } finally { done(); }
});

test('the agent\'s drop runs no frame between its move and its release', async () => {
  const { inner, log, send, frame, frames, done } = await pageTracker(['dragover']);
  try {
    globalThis.exact.documents.releasing(true);
    send('dragenter', inner, 10, 20);
    send('dragover', inner, 10, 20);
    expect(frames.size).toBe(0);
    send('drop', inner, 10, 20);
    frame();
    expect(log).toEqual([]);
    // The next drag is followed again
    send('dragenter', inner, 10, 20);
    expect(frames.size).toBe(1);
  } finally { done(); }
});

test('an inner action that disables its ancestor stops the ancestor\'s dragover', async () => {
  const { outer, inner, log, handlers, send, frame, done } = await pageTracker(['dragover']);
  try {
    send('dragenter', inner, 10, 20);
    handlers.inner.dragover = () => { outer.allowed = false; };
    frame();
    expect(log).toEqual(['inner dragover 5,15 none']);
  } finally { done(); }
});

test('a frame takes its enters\' records and its dragover records before any of its handlers runs', async () => {
  const { outer, inner, log, rects, handlers, send, frame, done, at } = await pageTracker(['dragenter', 'dragover']);
  try {
    at(outer);
    send('dragenter', outer, 10, 20);
    frame();
    // Content moved the inner element under the still drag: its enter moves it again, which is the next frame's
    at(inner);
    handlers.inner.dragenter = () => { rects.inner = { left: 5, top: -25 }; };
    frame();
    expect(log.slice(-2)).toEqual(['inner dragenter 5,15', 'inner dragover 5,15 none']);
    frame();
    expect(log.slice(-1)).toEqual(['inner dragover 5,45 none']);
  } finally { done(); }
});

test('a point no element is under empties the chain, and the drag found again starts new visits', async () => {
  const { inner, log, send, frame, done, at } = await pageTracker(['dragenter', 'dragover', 'dragleave']);
  try {
    send('dragenter', inner, 10, 20);
    frame();
    const before = log.length;
    at(null);
    frame();
    expect(log.slice(before)).toEqual(['inner dragleave 5,15', 'outer dragleave 10,20']);
    at(inner);
    frame();
    expect(log.slice(before + 2)).toEqual(['inner dragenter 5,15', 'outer dragenter 10,20', 'inner dragover 5,15 none', 'outer dragover 10,20 none']);
  } finally { done(); }
});

test('the first element to hear dragover during a drag starts the frames', async () => {
  const { inner, outer, send, frames, done } = await pageTracker(['dragenter']);
  try {
    send('dragenter', inner, 10, 20);
    expect(frames.size).toBe(0);
    globalThis.exact.documents.hearDrags(outer, 'dragover', () => true, () => {}, () => '');
    expect(frames.size).toBe(1);
  } finally { done(); }
});

test('a newer drag that moved off a node while it was held hears no enter there when the drop lands', async () => {
  const { outer, inner, log, send, done, at } = await pageTracker(['dragenter', 'dragleave']);
  try {
    send('dragenter', inner, 10, 20);
    const first = send('drop', inner, 10, 20);
    first.exactTaken = true;
    first.exactWaits();
    send('dragenter', inner, 10, 20);
    expect(log).toEqual(['inner dragenter 5,15', 'outer dragenter 10,20']);
    // Content moved under the newer drag: the inner element is no longer under its point when the drop lands
    at(outer);
    first.exactLands();
    expect(log.slice(2)).toEqual(['outer dragenter 10,20']);
  } finally { done(); }
});

test('a failed drop\'s leave carries its release record', async () => {
  const { inner, log, rects, send, done } = await pageTracker(['dragenter', 'dragleave']);
  try {
    send('dragenter', inner, 10, 20);
    const drop = send('drop', inner, 10, 20);
    drop.exactTaken = true;
    drop.exactWaits();
    rects.inner = { left: 50, top: 50 };
    drop.exactLeave();
    expect(log.slice(2)).toEqual(['inner dragleave 5,15', 'outer dragleave 10,20']);
  } finally { done(); }
});

test('the agent\'s held drag outlasts the native silence, and its release holds the frames until the driver ends it', async () => {
  const { inner, log, send, frame, frames, done, wait } = await pageTracker(['dragover', 'dragleave']);
  try {
    globalThis.exact.documents.holds(true);
    send('dragenter', inner, 10, 20);
    frame();
    inner.isConnected = false;
    wait(5000);
    frame();
    expect(log).toEqual(['inner dragover 5,15 none', 'outer dragover 10,20 none'], 'held: no lost exit');
    globalThis.exact.documents.holds(false);
    inner.isConnected = true;
    globalThis.exact.documents.releasing(true);
    send('dragover', inner, 12, 20);
    wait(5000);
    send('dragover', inner, 12, 20);
    expect(frames.size).toBe(0);
    // The driver's release came to nothing (no drop, no leave): ending the hold asks for the frame at once
    globalThis.exact.documents.releasing(false);
    expect(frames.size).toBe(1);
  } finally { done(); }
});

test('a release Chrome refused ends the hover at the driver\'s word, and no frame follows', async () => {
  const { inner, log, send, frame, frames, done } = await pageTracker(['dragover', 'dragleave']);
  try {
    send('dragenter', inner, 10, 20);
    frame();
    globalThis.exact.documents.releasing(true);
    globalThis.exact.documents.endHover();
    globalThis.exact.documents.releasing(false);
    expect(log.slice(2)).toEqual(['inner dragleave 5,15', 'outer dragleave 10,20']);
    expect(frames.size).toBe(0);
  } finally { done(); }
});

test('a drop that lands while the newer drag is over no element opens no held visit', async () => {
  const { inner, log, send, done, at } = await pageTracker(['dragenter', 'dragleave']);
  try {
    send('dragenter', inner, 10, 20);
    const first = send('drop', inner, 10, 20);
    first.exactTaken = true;
    first.exactWaits();
    send('dragenter', inner, 10, 20);
    at(null);
    first.exactLands();
    expect(log).toEqual(['inner dragenter 5,15', 'outer dragenter 10,20']);
  } finally { done(); }
});

test('an enter an earlier enter made refuse goes nowhere and owes no leave', async () => {
  const { outer, inner, log, handlers, send, done } = await pageTracker(['dragenter', 'dragleave']);
  try {
    handlers.inner.dragenter = () => { outer.allowed = false; };
    send('dragenter', inner, 10, 20);
    expect(log).toEqual(['inner dragenter 5,15']);
    outer.allowed = true;
    send('dragleave', inner, 10, 20);
    expect(log).toEqual(['inner dragenter 5,15', 'inner dragleave 5,15']);
  } finally { done(); }
});

test('an element refused its enter at the release hears no leave when the drop fails', async () => {
  const { outer, inner, log, handlers, send, done } = await pageTracker(['dragenter', 'dragleave']);
  try {
    // The release comes over both: the inner element's enter makes the outer refuse, so the outer hears no enter
    handlers.inner.dragenter = () => { outer.allowed = false; };
    const drop = send('drop', inner, 10, 20);
    drop.exactTaken = true;
    expect(log).toEqual(['inner dragenter 5,15']);
    outer.allowed = true;
    drop.exactLeave();
    expect(log).toEqual(['inner dragenter 5,15', 'inner dragleave 5,15']);
  } finally { done(); }
});
