//! Run the chart module on a small DOM in Node.

use super::tests::{run, DOCUMENT};

/// A chart of 200 by 200 that takes presses.
const CHART: &str = r#"
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { mountChart } from "./web/src/sdui/chart.mjs";
const LINE = 0, BAR = 1, SCATTER = 3, PIE = 4;
const format = (v) => (assert(Number.isFinite(v)), String(v));
const mount = (mark, points, box = { left: 0, top: 0, width: 200, height: 200 }) => {
  const live = { ...doc, createElementNS: (ns, tag) => Object.assign(doc.createElementNS(ns, tag), {
    addEventListener(kind, listener) { this[kind] = listener; },
    getBoundingClientRect: () => box,
  }) };
  const chart = mountChart(live, doc.createElement("div"), { arenaId: 1, mark, width: 200, height: 200, points, format });
  chart.press = (clientX, clientY) => {
    chart.svg.pointerdown({ clientX, clientY });
    return chart.callout.textContent;
  };
  return chart;
};
const all = (n, tag) => [...(n.tag === tag ? [n] : []), ...n.children.flatMap((c) => all(c, tag))];
"#;

/// `exact-sdui-host` draws the same table (`sdui/server/tests/charts.rs`).
#[test]
fn web_chart_bars_rise_and_fall_from_zero() {
    let script = r#"
for (const { values, scale, bars } of JSON.parse(readFileSync("sdui/server/tests/chart_bars.json", "utf8"))) {
  const chart = mount(BAR, values.map((y, x) => ({ x, y })));
  const plot = all(chart.svg, "g")[1];
  assert.deepEqual(all(plot, "rect").map(({ attrs }) => [+attrs.y, +attrs.height]), bars, `${values}`);
  const axes = chart.root.children[2].children.map((label) => label.textContent);
  assert.deepEqual(axes.slice(0, 2).map(Number), scale, `${values}`);
}
"#;
    run(&[DOCUMENT, CHART, script].concat());
}

#[test]
fn web_chart_presses_find_the_slice_or_dot_under_the_pointer() {
    let script = r#"
const quarters = [1, 2, 3, 4].map((x) => ({ x, y: 1 }));
const pie = mount(PIE, quarters);
for (const [x, y, label] of [
  [145, 55, "1: 1"], [145, 145, "2: 1"], [55, 145, "3: 1"], [55, 55, "4: 1"],
  [100, 9, "1: 1"], [99, 9, "4: 1"], [3, 3, ""], [100, 7, ""],
]) assert.equal(pie.press(x, y), label, `${x}, ${y}`);
// The drawing keeps its shape and sits in the middle of a wider box.
const wide = mount(PIE, quarters, { left: 10, top: 20, width: 300, height: 100 });
assert.equal(wide.press(10 + 150 + 22, 20 + 50 - 22), "1: 1");
assert.equal(wide.press(10 + 150 - 60, 20 + 50 - 22), "");

const dots = mount(SCATTER, [{ x: 1, y: 1 }, { x: 1, y: 3 }, { x: 2, y: 2 }]);
assert.equal(dots.press(8, 192), "1: 1");
assert.equal(dots.press(8, 8), "1: 3");
assert.equal(dots.press(192, 100), "2: 2");
// Bars stay a matter of x alone.
const bars = mount(BAR, [{ x: 1, y: 1 }, { x: 2, y: 9 }]);
assert.equal(bars.press(60, 9), "1: 1");
// Each side of a step belongs to its own point.
const step = mount(LINE, [{ x: 0, y: 10 }, { x: 1, y: 10 }, { x: 1, y: 20 }, { x: 2, y: 20 }]);
assert.equal(step.press(90, 9), "1: 10");
assert.equal(step.press(110, 9), "1: 20");
assert.equal(step.scrubAt(NaN), null);
"#;
    run(&[DOCUMENT, CHART, script].concat());
}

#[test]
fn web_chart_updates_keep_the_selected_point() {
    let script = r#"
const line = mount(LINE, [{ x: 1, y: 10 }, { x: 2, y: 20 }]);
const shown = () => [line.callout.textContent, all(line.svg, "line")[0].attrs.opacity];
line.update([{ x: 1, y: 10 }, { x: 2, y: 30 }]);
assert.deepEqual(shown(), ["", "0"], "nothing was selected");
line.scrubAt(192);
line.update([{ x: 1, y: 10 }, { x: 2, y: 50 }]);
assert.deepEqual(shown(), ["2: 50", "1"]);
line.update([{ x: 0, y: 5 }, { x: 1, y: 10 }, { x: 2, y: 50 }, { x: 4, y: 0 }]);
assert.deepEqual(shown(), ["2: 50", "1"], "an earlier day moved it on");
assert.equal(all(line.svg, "line")[0].attrs.x1, "100.00");
for (const gone of [[{ x: 1, y: 10 }], []]) {
  line.update([{ x: 1, y: 10 }, { x: 2, y: 50 }]);
  line.scrubAt(192);
  line.update(gone);
  assert.deepEqual(shown(), ["", "0"]);
}
const kept = [{ x: 1, y: 10 }, { x: 2, y: 50 }];
line.update(kept);
line.scrubAt(192);
kept[1].y = 60;
line.update(kept);
assert.deepEqual(shown(), ["2: 60", "1"], "a point changed in place");
const dots = mount(SCATTER, [{ x: 1, y: 1 }, { x: 1, y: 3 }, { x: 2, y: 2 }]);
dots.press(8, 8);
dots.update([{ x: 1, y: 1 }, { x: 1, y: 4 }, { x: 2, y: 2 }]);
assert.equal(dots.callout.textContent, "1: 4", "of two dots above one x");
"#;
    run(&[DOCUMENT, CHART, script].concat());
}
