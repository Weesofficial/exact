// LLP 1188 D4: check's `edge` and `hinge`, on the boxes measured on an iPhone Duo (iOS 27.1), open under a side bar.
import { expect, test } from 'bun:test';
import { judge, line } from './agent-check.mjs';
import { byRule } from './verify-findings.mjs';

const OPEN = { x: 0, y: 0, w: 951, h: 669, safe: { x: 0, y: 82, w: 867, h: 553 } };
const BOOK = [{ x: 455.5, y: 0, w: 40, h: 669 }], LAPTOP = [{ x: 0, y: 455.5, w: 669, h: 40 }];
const control = (id, x, y, w, h, more) => ({ id, owner: 0, control: 'button', sized: 'platform', x, y, w, h, ...more });
const text = (id, x, y, w, h, more) => ({ id, owner: 0, text: 'Text', size: 17, x, y, w, h, ...more });
const found = (items, obs = {}) => judge({ viewport: OPEN, owners: [OPEN], items, ...obs }, null, { host: 'ios' })
  .filter((f) => f.kind === 'edge' || f.kind === 'hinge').map((f) => `${f.kind} ${f.id}`).sort();

test('edge: what lies outside its owner\'s safe area, where no scroller can bring it in', () => {
  expect(found([
    control(1, 796, 619, 55, 34), // a floating button, 18 points into the home indicator's 34
    control(2, 796, 585, 55, 50), // at the safe area's end
    control(3, 16, 640, 835, 29, { room: { bottom: 400 } }), // a row with more of its list below it
    control(4, 16, 640, 835, 28, { room: { bottom: 3, top: 900 } }), // and one at the end of a list that leaves it there
    control(5, 860, 300, 60, 34, { room: { bottom: 400, top: 80 } }), // under the side bar, which scrolling up and down leaves there
    control(6, 0, 560, 867, 109), // a bar's fill, drawn to the owner's end with its middle clear
    control(7, 796, 639, 55, 30), // at the owner's end, its middle in the indicator's area
    control(8, 0, 0, 951, 669), // a map
    control(9, 796, 619, 55, 34, { cover: { kind: 'bar', name: 'UITabBar' } }), // covered, which says so
    control(10, 796, 619, 55, 34, { cover: { kind: 'bar', name: 'UITabBar' }, disabled: true }), // which `covered` leaves out
    control(11, 796, 619, 55, 34, { clip: { x: 796, y: 619, w: 55, h: 10 } }), // what its clips leave of it is clear
    control(15, 700, 619, 55, 34, { vis: { x: 700, y: 619, w: 0, h: 0 } }), // under a bar's height, beside its glass
    control(12, 796, 619, 55, 34, { owner: undefined }), // UIKit's own
    text(13, 16, 640, 300, 20), text(14, 300, 640, 40, 20, { of: 1 }), // a caption, and a button's own label
  ])).toEqual(['edge 1', 'edge 10', 'edge 13', 'edge 15', 'edge 4', 'edge 5', 'edge 7']);
  expect(found([control(1, 796, 619, 55, 34)], { keyboard: 405 })).toEqual([]); // the keys are over the indicator
  expect(found([control(1, 796, 0, 55, 100), control(2, 400, 619, 55, 34)], { keyboard: 660 })).toEqual(['edge 1', 'edge 2']); // an accessory bar's height is not
});

test('hinge: what a division crosses and no scroller holds, by what its clips leave of it', () => {
  const items = [
    control(1, 210, 410, 217, 35), control(2, 440, 410, 217, 35), // a timer's Start, and its Reset across the hinge
    text(3, 307, 273, 253, 113), // its time
    text(4, 16, 100, 835, 20, { ink: { x: 16, y: 100, w: 200, h: 20 } }), // a short line in a box as wide as the page
    control(5, 16, 200, 835, 52, { scrolls: true, room: { bottom: 40 } }), // a row
    control(9, 16, 260, 835, 52, { scrolls: true }), // and one of a form that fits
    control(10, 440, 320, 44, 44, { scrolls: true }), text(11, 383, 320, 188, 80, { scrolls: true }), // whose button lies in the division, and whose time crosses it
    control(6, 0, 0, 951, 669),
    control(8, 440, 560, 217, 35, { cover: { kind: 'alert', name: 'a system alert' } }),
    control(7, 440, 500, 217, 35, { cover: { kind: 'node', by: 9, name: 'View' } }), // a banner over its middle does not mend it
  ];
  expect(found(items, { divisions: BOOK })).toEqual(['hinge 10', 'hinge 11', 'hinge 2', 'hinge 3', 'hinge 7']);
  expect(found(items)).toEqual([]); // flat
  expect(found([control(1, 440, 410, 217, 35)], { divisions: [{ x: 455.5, y: 0, w: 40, h: 300 }] })).toEqual([]); // past the division's end
  const tall = { x: 0, y: 0, w: 669, h: 951, safe: { x: 0, y: 82, w: 669, h: 786 } };
  expect(found([control(1, 111, 526, 217, 34), text(2, 208, 389, 253, 113)], { viewport: tall, owners: [tall], divisions: LAPTOP })).toEqual(['hinge 2']);
});

test('what a scroller can bring out from under a control that stays is no overlap', () => {
  const overlaps = (more, button = {}) => judge({ viewport: OPEN, owners: [OPEN], items: [control(1, 796, 585, 55, 50, button), text(2, 700, 590, 140, 20, more)] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'overlap').length;
  expect(overlaps({ room: { bottom: 60 } })).toBe(0); // a row passing under a floating button
  expect(overlaps({ room: { top: 900, bottom: 10 } })).toBe(1); // the last one, which no scrolling leaves clear of it
  expect(overlaps({ x: 800, w: 100, room: { bottom: 60 } })).toBe(1); // nor one that ends past the safe area
  expect(overlaps({})).toBe(1);
  expect(overlaps({ control: 'button', sized: 'platform', room: { bottom: 60 } })).toBe(0); // whichever of two controls is first
  expect(overlaps({ id: 0, control: 'button', sized: 'platform', room: { bottom: 60 } })).toBe(0);
  expect(overlaps({ room: { bottom: 60 } }, { room: { bottom: 60 } })).toBe(1); // the two move together
});

test('a control\'s label goes with it over what scrolls under it', () => {
  const overlaps = (row, label) => judge({ viewport: OPEN, owners: [OPEN], items: [
    control(1, 796, 585, 55, 50), text(3, 806, 600, 35, 20, { of: 1, ...label }), text(2, 700, 605, 140, 20, row),
  ] }, null, { host: 'ios' }).filter((f) => f.kind === 'overlap').length;
  expect(overlaps({ room: { bottom: 60 } })).toBe(0);
  expect(overlaps({ room: { bottom: 30 } })).toBe(2); // enough for the label and not for the button
  expect(overlaps({ room: { bottom: 60 } }, { of: 9 })).toBe(1); // another text stays in its way
  expect(overlaps({ room: { bottom: 60 } }, { of: 9, room: { bottom: 60 } })).toBe(1);
});

test('each says what it found and where to read what to write', () => {
  const said = judge({ viewport: OPEN, owners: [OPEN], divisions: BOOK, items: [control(1, 796, 619, 55, 34), control(2, 440, 410, 217, 35)] }, null, { host: 'ios' })
    .map((f) => line(f, new Map([[1, { props: { testId: 'add' } }], [2, { props: { testId: 'reset' } }]])));
  expect(said).toEqual([
    '  edge     add [796,619 55×34]: 18 pt of it lie outside the safe area, which ends 34 pt from the bottom; place it in the safe area (contract vocab edges)',
    '  hinge    reset [440,410 217×35]: the hinge runs through it (x 456 to 496 pt); move it to one side of the hinge (contract vocab edges)',
  ]);
});

test('a control passing its scroller\'s end is judged by its box', () => {
  const targets = (more) => judge({ viewport: OPEN, owners: [OPEN], target: 44, items: [control(1, 16, 620, 400, 60, { sized: 'author', reach: [[16, 620, 416, 635]], ...more })] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'target').length;
  expect(targets({ passing: true })).toBe(0);
  expect(targets({})).toBe(1);
  expect(targets({ passing: true, w: 24 })).toBe(1); // narrow wherever it is
});

test('a text scrolled under a control that stays is read where the control is not', () => {
  const add = control(1, 796, 585, 55, 50), save = control(1, 16, 583, 835, 44);
  // White, and blue where the control is
  const contrast = (c, row) => {
    const data = new Uint8Array(OPEN.w * OPEN.h * 4).fill(255);
    for (let y = c.y; y < c.y + c.h; y++) for (let x = c.x; x < c.x + c.w; x++) data.set([0, 136, 255], (y * OPEN.w + x) * 4);
    return judge({ viewport: OPEN, owners: [OPEN], items: [c, text(2, 40, 593, 807, 18, row)] }, { width: OPEN.w, height: OPEN.h, data }, { host: 'ios' })
      .filter((f) => f.kind === 'contrast').map((f) => f.detail.bg);
  };
  const ink = [60, 60, 67, 0.6], room = { bottom: 60 };
  expect(contrast(save, { fg: ink, room })).toEqual([]); // a label over the page, under Save's fill
  expect(contrast(save, { fg: ink })).toEqual(['#0088ff']); // drawn there for good
  expect(contrast(add, { fg: [200, 200, 200, 1], room })).toEqual(['#ffffff']); // too light for the page, though its end is under Add
});

test('the hinge through a part of more than one line after a scroller names an arrangement', () => {
  const node = (id, parent, type, children = [], props = {}) => [id, { id, parent, type, children, props }];
  const nodes = new Map([
    node(1, null, 'View', [2, 3, 4, 5], { navigationKey: '1' }), node(2, 1, 'View', [], { testId: 'top' }), node(3, 1, 'ScrollView', [], { testId: 'score' }),
    node(4, 1, 'View', [10, 11, 12], { testId: 'player' }), node(10, 4, 'Text'), node(11, 4, 'View'), node(12, 4, 'View'),
    node(5, 1, 'View', [20, 21, 22], { testId: 'composer' }), node(20, 5, 'Input'), node(21, 5, 'View'), node(22, 5, 'View'),
  ]);
  const hints = (items, divisions = BOOK) => judge({ viewport: OPEN, owners: [OPEN], divisions, items }, null, { host: 'ios', nodes })
    .filter((f) => f.kind === 'hinge').map((f) => `${f.id} ${f.detail.part ?? ''} ${/vocab (\w+)/.exec(f.hint)[1]}`);
  expect(hints([text(10, 300, 520, 300, 20), control(11, 300, 560, 100, 44), control(12, 470, 560, 100, 44)]))
    .toEqual(['10 4 arrangement', '12 4 arrangement']); // the player's title and its Next, on two lines
  expect(hints([control(11, 300, 560, 100, 44), control(12, 470, 560, 100, 44)])).toEqual(['12  edges']); // one line: a bar
  expect(hints([control(20, 16, 600, 700, 44), control(21, 730, 600, 100, 44)])).toEqual(['20  edges']); // a composer
  expect(hints([control(2, 300, 90, 400, 44), text(30, 300, 140, 400, 20, { of: 2 })])).toEqual(['2  edges']); // before the scroller
  const player = [text(10, 300, 520, 300, 20), control(11, 300, 560, 100, 44), control(12, 470, 560, 100, 44)];
  expect(hints([control(20, 16, 600, 700, 44), control(21, 730, 600, 100, 44), control(22, 16, 900, 44, 44, { cover: { kind: 'offscreen' } })]))
    .toEqual(['20  edges']); // a composer with a control below the screen
  expect(hints(player.map((it) => ({ ...it, y: it.y - 100 })), LAPTOP)).toEqual(['11  edges', '12  edges']); // a hinge across the screen
  const f = judge({ viewport: OPEN, owners: [OPEN], divisions: BOOK, items: player }, null, { host: 'ios', nodes }).find((x) => x.kind === 'hinge' && x.id === 10);
  expect(f.hint).toBe('move it to one side of the hinge: put just player and then score in a box with its own size and the route\'s whole width, and split it only while the phone is open, with `arrangement=(viewport.horizontalViewportSegments == 2 ? "split" : "none")`. Open, the two then stand either side of the hinge; closed, they stay stacked, since a split on the outer display shows only player (contract vocab arrangement)');
  for (const [where, change] of [['in a dialog', (n) => n.get(4).props.semanticTag = 'dialog'], ['in a scroller', (n) => n.get(1).type = 'ScrollView'],
    ['already arranged', (n) => n.get(1).props.arrangement = 'split'], ['beside a route', (n) => n.get(3).props.navigationKey = '2'], ['portaled', (n) => n.get(4).props.portal = 'elsewhere'],
    ['in a root that scrolls', (n) => { n.set(0, { id: 0, parent: null, type: 'ScrollView', children: [1], props: {} }); n.get(1).parent = 0; }]]) {
    const copy = new Map([...nodes].map(([id, n]) => [id, { ...n, props: { ...n.props } }]));
    change(copy);
    const g = judge({ viewport: OPEN, owners: [OPEN], divisions: BOOK, items: player }, null, { host: 'ios', nodes: copy }).find((x) => x.kind === 'hinge' && x.id === 10);
    expect(`${where}: ${/vocab (\w+)/.exec(g.hint)[1]}`).toBe(`${where}: edges`);
  }
});

test('a rule\'s findings whose remedies are on two pages are two groups', () => {
  const l = (who, page) => `  hinge    ${who} [0,0 9×9]: the hinge runs through it (x 456 to 496 pt); move it to one side of the hinge (contract vocab ${page})`;
  const out = byRule([l('save', 'edges'), l('next', 'arrangement'), l('time', 'edges'), l('play', 'arrangement'), l('send', 'edges')]);
  expect(out.filter((x) => /^  \S+ ×\d+$/.test(x))).toEqual(['  hinge ×3', '  hinge ×2']);
  expect(out[1]).toContain('save'); expect(out[4]).toContain('next');
});

test('items in distinct popover layers or hidden behind opaque sibling bars do not overlap (LLP 1156.008.000 D8.3)', () => {
  const overlaps = (items) => judge({ viewport: OPEN, owners: [OPEN], items }, null, { host: 'ios' })
    .filter((f) => f.kind === 'overlap');
  // Open popover item over base-layer control and text (partially crossing): different layers, no overlap.
  expect(overlaps([
    control(1, 100, 100, 120, 44),
    text(2, 105, 110, 100, 20),
    control(3, 140, 110, 120, 44, { layer: 50 }),
    text(4, 145, 115, 100, 20, { layer: 50 }),
  ])).toEqual([]);
  // Two controls inside the same popover layer still collide.
  expect(overlaps([
    control(3, 100, 100, 120, 44, { layer: 50 }),
    control(4, 110, 105, 120, 44, { layer: 50 }),
  ])).toHaveLength(1);
  // Scroll row control hidden behind an opaque authored tab bar: no overlap (boxes partially cross so neither holds the other).
  const bar = { by: 90, x: 0, y: 580, w: 951, h: 89 };
  expect(overlaps([
    control(10, 20, 595, 100, 44, { on: 90, solid: true }),
    control(20, 60, 595, 200, 44, { beneath: bar }),
    text(21, 60, 605, 160, 20, { beneath: bar }),
  ])).toEqual([]);
  // Opaque card nested inside a transparent overlay wrapper still hides what lies beneath the wrapper.
  const nestedNodes = new Map([[90, { parent: 1, children: [91] }], [91, { parent: 90, children: [10] }]]);
  expect(judge({ viewport: OPEN, owners: [OPEN], items: [
    control(10, 20, 595, 100, 44, { on: 91, solid: true }),
    control(20, 60, 595, 200, 44, { beneath: bar }),
  ] }, null, { host: 'ios', nodes: nestedNodes }).filter((f) => f.kind === 'overlap')).toEqual([]);
  // Translucent overlay does not hide what lies behind it.
  expect(overlaps([
    control(10, 20, 595, 100, 44, { on: 90 }),
    control(20, 60, 595, 200, 44, { beneath: bar }),
  ])).toHaveLength(1);
});

test('inline run foregrounds are checked for contrast even when the paragraph ink passes', () => {
  const item = text(1, 16, 100, 200, 20, {
    text: 'Lead DimDark',
    fg: [255, 255, 255, 1],
    bg: [0, 0, 0, 1],
    fgRuns: [
      { fg: [255, 255, 255, 1], size: 17, weight: 400, text: 'Lead ' },
      { fg: [16, 16, 18, 1], size: 17, weight: 400, text: 'DimDark' },
    ],
  });
  const findings = judge({ viewport: OPEN, owners: [OPEN], scheme: 'dark', items: [item] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast');
  expect(findings).toHaveLength(1);
  expect(findings[0].text).toBe('DimDark');
  expect(findings[0].detail.fg).toBe('#101012');
});

test('inline runs use their own role floor, skip invisible runs, and work over transparent or overridden paragraph ink', () => {
  // Authored mid-gray inline run (~3.8:1 on black) inside a tertiary-label paragraph must fail the 4.5:1 floor
  // rather than inheriting the paragraph's relaxed tertiary system-role floor.
  const authoredUnderRole = text(1, 16, 100, 240, 20, {
    text: 'Muted Custom',
    fg: [235, 235, 245, 0.3],
    fgRole: 'tertiaryLabel',
    bg: [0, 0, 0, 1],
    fgRuns: [
      { fg: [235, 235, 245, 0.3], role: 'tertiaryLabel', size: 17, weight: 400, text: 'Muted ' },
      { fg: [105, 105, 105, 1], size: 17, weight: 400, text: 'Custom' },
    ],
  });
  const roleFindings = judge({ viewport: OPEN, owners: [OPEN], scheme: 'dark', items: [authoredUnderRole] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast');
  expect(roleFindings).toHaveLength(1);
  expect(roleFindings[0].text).toBe('Custom');

  // Transparent paragraph ink with a visible low-contrast inline run is still checked.
  const transparentBase = text(2, 16, 140, 240, 20, {
    text: 'Visible',
    fg: [0, 0, 0, 0],
    bg: [0, 0, 0, 1],
    fgRuns: [{ fg: [24, 24, 24, 1], size: 17, weight: 400, text: 'Visible' }],
  });
  expect(judge({ viewport: OPEN, owners: [OPEN], scheme: 'dark', items: [transparentBase] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast')).toHaveLength(1);

  // Base paragraph ink fully overridden by visible passing runs produces no false positive,
  // and a zero-opacity run in fgRuns is ignored.
  const overriddenAndInvisible = text(3, 16, 180, 240, 20, {
    text: 'Passing',
    fg: [0, 0, 0, 1],
    bg: [0, 0, 0, 1],
    fgRuns: [
      { fg: [255, 255, 255, 1], size: 17, weight: 400, text: 'Passing' },
      { fg: [0, 0, 0, 0], size: 17, weight: 400, text: 'Hidden' },
    ],
  });
  expect(judge({ viewport: OPEN, owners: [OPEN], scheme: 'dark', items: [overriddenAndInvisible] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast')).toEqual([]);
});

test('inline run own background, fixed authored ink matching a system RGBA, and fitted run size are judged accurately', () => {
  // White text on a white inline pill inside a black paragraph fails at 1:1 against the pill's own background.
  const inlinePill = text(1, 16, 100, 240, 20, {
    text: 'Before WhitePill',
    fg: [255, 255, 255, 1],
    bg: [0, 0, 0, 1],
    fgRuns: [
      { fg: [255, 255, 255, 1], size: 17, weight: 400, text: 'Before ' },
      { fg: [255, 255, 255, 1], bg: [255, 255, 255, 1], fixed: true, size: 17, weight: 400, text: 'WhitePill' },
    ],
  });
  const pillFindings = judge({ viewport: OPEN, owners: [OPEN], scheme: 'dark', items: [inlinePill] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast');
  expect(pillFindings).toHaveLength(1);
  expect(pillFindings[0].text).toBe('WhitePill');
  expect(pillFindings[0].detail.bg).toBe('#ffffff');

  // Authored `#ebebf54d` in dark mode matches tertiaryLabel RGBA, but `fixed: true` prevents role exemption.
  const authoredMatchesTertiary = text(2, 16, 140, 240, 20, {
    text: 'FixedDim',
    fg: [235, 235, 245, 0.3],
    fgFixed: true,
    bg: [0, 0, 0, 1],
  });
  expect(judge({ viewport: OPEN, owners: [OPEN], scheme: 'dark', items: [authoredMatchesTertiary] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast')).toHaveLength(1);

  // Fitted 24pt paragraph drawn at 18pt uses 18pt (4.5:1 floor), failing `#888888` on white (3.54:1).
  const fittedSmall = text(3, 16, 180, 240, 24, {
    text: 'Fitted',
    size: 24,
    fg: [136, 136, 136, 1],
    bg: [255, 255, 255, 1],
    fgRuns: [{ fg: [136, 136, 136, 1], fixed: true, size: 18, weight: 400, text: 'Fitted' }],
  });
  const fittedFindings = judge({ viewport: OPEN, owners: [OPEN], scheme: 'light', items: [fittedSmall] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast');
  expect(fittedFindings).toHaveLength(1);
  expect(fittedFindings[0].detail.need).toBe(4.5);

  // Inline pill does not inherit paragraph's `onAccentFill` 3:1 floor: 17pt `#888888` on white fails 4.5:1.
  const pillOnAccent = text(4, 16, 220, 240, 20, {
    text: 'Pill',
    onAccentFill: true,
    fg: [255, 255, 255, 1],
    bg: [0, 122, 255, 1],
    fgRuns: [{ fg: [136, 136, 136, 1], bg: [255, 255, 255, 1], fixed: true, size: 17, weight: 400, text: 'Pill' }],
  });
  const pillAccentFindings = judge({ viewport: OPEN, owners: [OPEN], scheme: 'light', items: [pillOnAccent] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast');
  expect(pillAccentFindings).toHaveLength(1);
  expect(pillAccentFindings[0].detail.need).toBe(4.5);

  // Shared group opacity applies once: black text on white pill at 0.5 group opacity over black renders 5.28:1 (passes 4.5:1).
  const groupFadedPill = text(5, 16, 260, 240, 20, {
    text: 'FadedPill',
    fg: [0, 0, 0, 1],
    bg: [0, 0, 0, 1],
    fgRuns: [{ fg: [0, 0, 0, 1], bg: [255, 255, 255, 1], groupAlpha: 0.5, fixed: true, size: 17, weight: 400, text: 'FadedPill' }],
  });
  expect(judge({ viewport: OPEN, owners: [OPEN], scheme: 'dark', items: [groupFadedPill] }, null, { host: 'ios' })
    .filter((f) => f.kind === 'contrast')).toEqual([]);
});
