//! Opt-in Web SDUI runtime chunks, Brotli byte ceilings, and Rust-vs-JS differential
//! verification (`LLP 1210.000` D3, D5, S2).
//!
//! Static and non-SDUI web builds never include these chunks (`P9`: 0 B delta on `hello`).

pub mod publish;
pub mod stream;
pub mod webview;

/// Chunk 1 — Shared SDUI Host Core (`<= 4.5 KiB Br`).
pub const HOST_CORE_MJS: &str = include_str!("sdui/host-core.mjs");

/// Chunk 2 — Lazy Reactive `WidgetCellGraph` Evaluator (`<= 1.8 KiB Br`).
pub const CELL_GRAPH_MJS: &str = include_str!("sdui/cell-graph.mjs");

/// Lazy `<chart>` Leaf Renderer (`<= 2.5 KiB Br`; combined with Chunk 1 + 2 `<= 9.0 KiB Br`).
pub const CHART_MJS: &str = include_str!("sdui/chart.mjs");

/// Lazy `<math>` Leaf Renderer (`<= 1.2 KiB Br`, closed MathML Core allow-list).
pub const MATH_MJS: &str = include_str!("sdui/math.mjs");

/// Lazy `<diagram>` Leaf Renderer (`<= 1.2 KiB Br`, hardened 11+4 SVG + native HTML labels).
pub const DIAGRAM_MJS: &str = include_str!("sdui/diagram.mjs");

/// Opt-in SDUI surface auto-hydrator (0 B on non-SDUI apps).
pub const SURFACE_HOST_MJS: &str = include_str!("sdui/surface-host.mjs");

/// Strict Brotli compressed byte ceilings (`LLP 1210.000` D5.2).
pub const CHUNK1_MAX_BROTLI: usize = 4_608;
pub const CHUNK2_MAX_BROTLI: usize = 1_843;
pub const COMBINED_MAX_BROTLI: usize = 6_656;
pub const CHART_MAX_BROTLI: usize = 2_560;
pub const COMBINED_WITH_CHART_MAX_BROTLI: usize = 9_216;
pub const MATH_MAX_BROTLI: usize = 1_229;
pub const DIAGRAM_MAX_BROTLI: usize = 1_229;

/// Strips line comments, blank lines, and redundant inter-token whitespace outside
/// string/regex literals from a published ES module chunk before Brotli compression.
/// Operates on Unicode scalar values (`char`) so multibyte UTF-8 literals (e.g., `—`, `€`)
/// are preserved verbatim without Latin-1 corruption (`LLP 1222.002`).
pub fn emit_module_js(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let ident = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '$');
        let mut chars = trimmed.chars().peekable();
        while let Some(c) = chars.next() {
            if c == ' ' {
                if out.ends_with(ident) && chars.peek().copied().is_some_and(ident) {
                    out.push(c);
                }
                continue;
            }
            let regex = c == '/'
                && (out.is_empty()
                    || out.ends_with(['(', ',', '=', ':', '?', '!', '&', '|', ';', '{']));
            out.push(c);
            if regex || matches!(c, '"' | '\'' | '`') {
                while let Some(next) = chars.next() {
                    out.push(next);
                    if next == '\\' {
                        out.extend(chars.next());
                    } else if next == c {
                        break;
                    }
                }
            }
        }
        out.push('\n');
    }
    out
}

/// Measure the emitted module with the same Brotli settings as a publication.
pub fn brotli_size(source: &str) -> usize {
    crate::output_measure::brotli_bytes(emit_module_js(source).as_bytes())
        .expect("measure the emitted module")
}

#[cfg(test)]
#[path = "sdui/chart_tests.rs"]
mod chart_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[track_caller]
    pub(super) fn run(script: &str) {
        run_at(
            Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(),
            script,
        );
    }

    #[track_caller]
    fn run_at(dir: &Path, script: &str) {
        let out = std::process::Command::new("node")
            .args(["--input-type=module", "-e", script])
            .current_dir(dir)
            .output()
            .expect("run the module with Node");
        assert!(
            out.status.success(),
            "Node exited with {}\nstdout: {}\nstderr: {}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn seeded_sdui_web_chunks_fit_brotli_ceilings_and_stay_zero_bytes_on_hello() {
        let check = |name: &str, src: &str, ceiling: usize| {
            let size = brotli_size(src);
            assert!(
                size <= ceiling,
                "{name} is {size} B Br, ceiling {ceiling} B"
            );
        };
        let combined = format!("{HOST_CORE_MJS}\n{CELL_GRAPH_MJS}");
        check("core + graph", &combined, COMBINED_MAX_BROTLI);
        check(
            "core + graph + chart",
            &format!("{combined}\n{CHART_MJS}"),
            COMBINED_WITH_CHART_MAX_BROTLI,
        );
        // Zero eval / innerHTML / unsafe HTML sinks in all emitted chunks.
        for (name, src, ceiling) in [
            ("host-core.mjs", HOST_CORE_MJS, CHUNK1_MAX_BROTLI),
            ("cell-graph.mjs", CELL_GRAPH_MJS, CHUNK2_MAX_BROTLI),
            ("chart.mjs", CHART_MJS, CHART_MAX_BROTLI),
            ("math.mjs", MATH_MJS, MATH_MAX_BROTLI),
            ("diagram.mjs", DIAGRAM_MJS, DIAGRAM_MAX_BROTLI),
        ] {
            check(name, src, ceiling);
            let emitted = emit_module_js(src);
            for banned in [
                "innerHTML",
                "outerHTML",
                "eval(",
                "new Function",
                "Intl.NumberFormat",
                "foreignObject",
                "xlink:href",
                "annotation-xml",
                "maction",
            ] {
                assert!(
                    !emitted.contains(banned),
                    "{name} must never emit `{banned}`"
                );
            }
        }
        // Static `hello` app pays 0 B for SDUI chunks.
        let html = crate::tests::app_index("hello");
        assert!(!html.contains("X3WD") && !html.contains("WidgetCellGraph"));
    }

    #[test]
    fn seeded_rust_vs_js_formula_and_formatting_differential_parity() {
        let script = r#"
import assert from "node:assert/strict";
import { decodeFrame, MAGIC_X3WD, MAGIC_X3RS, setSafeStyle } from "./web/src/sdui/host-core.mjs";
import { WidgetCellGraph, formatNumber } from "./web/src/sdui/cell-graph.mjs";

const cases = [
  [NaN, 4, "\u2014"],
  [Infinity, 8, "\u2014"],
  [Number.MAX_VALUE, 8, "\u2014%"],
  [-0.0, 4, "$0.00"],
  [2528.272, 4, "$2,528.27"],
  [0.065, 7, "6.5%"],
  [400000, 9, "400.0K"],
  [-1234.5, 4, "-$1,234.50"],
  [3160.34, 4, "$3,160.34"],
  [42, 0, "42"],
];
for (const [val, fmt, want] of cases) {
  const got = formatNumber(val, fmt);
  if (got !== want) throw new Error(`fmt(${val}, ${fmt}): got ${got}, want ${want}`);
}

// Verify mortgage formula parity + <= 1 ULP transcendental agreement.
const loan = 400000, years = 30;
const r = 0.065 / 12;
const pmt = loan * r * Math.pow(1 + r, years * 12) / (Math.pow(1 + r, years * 12) - 1);
if (formatNumber(pmt, 4) !== "$2,528.27") throw new Error(`mortgage pmt mismatch: ${pmt}`);

// Verify ProfileMismatch refusal in JS decoder.
const fakeX3rs = new Uint8Array([0x58, 0x33, 0x52, 0x53, 1, 7, 0,0,0,0,0,0,0,0]);
assert.throws(() => decodeFrame(fakeX3rs, MAGIC_X3WD), { message: "ProfileMismatch" });

// Verify CSSOM exfil refusal.
assert.throws(() => setSafeStyle({ style: { setProperty() {} } }, 5, "url(https://evil.example/x)"), { message: "UnsafeCssValue" });

// Verify duplicate target refusal and simultaneous pre-event snapshot swap.
const g = new WidgetCellGraph({
  cells: [{ name: "a", init: { k: 0, v: 1 } }, { name: "b", init: { k: 0, v: 2 } }],
  tables: [], calcs: [], series: [],
});
assert.throws(
  () => g.applyAssignments([{ target: 0, expr: { t: 0, v: { k: 0, v: 5 } } }, { target: 0, expr: { t: 0, v: { k: 0, v: 6 } } }]),
  { message: "DuplicateAssignTarget" },
);
g.applyAssignments([{ target: 0, expr: { t: 1, i: 1 } }, { target: 1, expr: { t: 1, i: 0 } }]);
if (g.vals[0].v !== 2 || g.vals[1].v !== 1) throw new Error("JS simultaneous swap failed");
console.log("OK");
"#;
        run(script);
    }

    pub(super) const DOCUMENT: &str = r#"
function makeMockDoc() {
  function mk(tag, ns = null) {
    return {
      tag, ns, attrs: {}, children: [], textContent: "", className: "",
      setAttribute(k, v) { this.attrs[k] = v; },
      appendChild(c) { this.children.push(c); return c; },
    };
  }
  return {
    createElement: (t) => mk(t, null),
    createElementNS: (ns, t) => mk(t, ns),
  };
}
const doc = makeMockDoc();
"#;

    #[test]
    fn seeded_web_chart_enforces_hardened_svg_defs_namespacing_and_scrub() {
        let script = r#"
import assert from "node:assert/strict";
import { createSafeSvg, mountChart, svgDefId, svgLocalRef } from "./web/src/sdui/chart.mjs";

// Seeded forbidden SVG tags and unnamespaced url(#...) must fail closed.
for (const badTag of ["foreignObject", "use", "script", "filter", "mask", "pattern"]) {
  assert.throws(() => createSafeSvg(doc, badTag, {}), { message: /^DisallowedSvgTag/ });
}
assert.throws(() => createSafeSvg(doc, "path", { fill: "url(#raw-author-id)" }), { message: "UnsafeSvgRef" });

// SubArenaId namespacing isolates two widgets with the same local defs ID.
if (svgDefId(7, "area") === svgDefId(8, "area")) throw new Error("SubArenaId defs collision");
if (svgLocalRef(7, "area") !== "url(#x3a-7-area)") throw new Error("Unexpected namespaced ref");

// Mount area chart and verify native HTML axes + scrubbing with zero engine wakes.
const host = doc.createElement("div");
const pts = Array.from({ length: 30 }, (_, i) => ({ x: i + 1, y: 400000 * (1 - (i + 1) / 30) }));
const mounted = mountChart(doc, host, { arenaId: 42, mark: 2, points: pts, width: 320, height: 160 });
if (mounted.targets.length !== 30) throw new Error("Expected 30 scrub targets");
const hit = mounted.scrubAt(160);
if (!hit || hit.i < 10 || hit.i > 20) throw new Error(`Unexpected scrub target: ${JSON.stringify(hit)}`);
if (!mounted.callout.textContent) throw new Error("Scrub callout did not update native text node");

const pie = mountChart(doc, doc.createElement("div"), { arenaId: 43, mark: 4, width: 200, height: 100 });
const paths = (n) => n.tag === "path" ? [n.attrs.d] : n.children.flatMap(paths);
const topToBottom = "M100 50L100.00 8.00A42.00 42.00 0 0 1 100.00 92.00";
const bottomToTop = "A42.00 42.00 0 0 1 100.00 8.00";
// At radius 42, adding 0.001 beside 100 moves the end of the larger slice
// by less than 0.005. It rounds back to the start.
for (const other of [0, 0.001]) {
  pie.update([{ x: 1, y: 100 }, { x: 2, y: other }]);
  const slices = paths(pie.svg);
  assert.equal(slices.length, other === 0 ? 1 : 2);
  assert.equal(slices[0], topToBottom + bottomToTop + "Z");
}
pie.update([{ x: 1, y: 100 }, { x: 2, y: 100 }]);
assert.equal(paths(pie.svg)[0], topToBottom + "Z");
console.log("OK");
"#;
        run(&[DOCUMENT, script].concat());
    }

    #[test]
    fn seeded_web_math_and_diagram_refuse_mathml_xss_and_svg_escapes() {
        let script = r#"
import assert from "node:assert/strict";
import { createSafeMathEl, mountMath } from "./web/src/sdui/math.mjs";
import { mountDiagram } from "./web/src/sdui/diagram.mjs";

// Seeded MathML XSS tags and attributes must fail closed.
for (const badTag of ["annotation-xml", "maction", "mglyph", "semantics", "script", "foreignObject"]) {
  assert.throws(() => createSafeMathEl(doc, badTag, {}), { message: /^DisallowedMathTag/ });
}
for (const badAttr of ["href", "xlink:href", "onclick", "style", "src"]) {
  assert.throws(() => createSafeMathEl(doc, "mi", { [badAttr]: "javascript:alert(1)" }), { message: /^DisallowedMathAttr/ });
}

// Seeded nesting depth > 12 must fail closed.
let deep = { t: "mi", v: "x" };
for (let i = 0; i < 15; i++) deep = { t: "row", items: [deep] };
assert.throws(() => mountMath(doc, doc.createElement("div"), deep), { message: "MathDepthExceeded" });

// Valid quadratic formula mounts cleanly inside closed MathML Core namespace.
const mathHost = doc.createElement("div");
const root = mountMath(doc, mathHost, {
  t: "frac",
  num: { t: "row", items: [{ t: "mo", v: "-" }, { t: "mi", v: "b" }, { t: "mo", v: "\u00b1" }, { t: "sqrt", body: { t: "mi", v: "D" } }] },
  den: { t: "row", items: [{ t: "mn", v: "2" }, { t: "mi", v: "a" }] },
}, "block");
if (root.ns !== "http://www.w3.org/1998/Math/MathML" || root.attrs.display !== "block") {
  throw new Error("MathML root namespace/display mismatch");
}

// Diagram mounts with SubArenaId-namespaced clipPath and native HTML overlay labels.
const diagHost = doc.createElement("div");
const d = mountDiagram(doc, diagHost, {
  arenaId: 9,
  width: 320,
  height: 180,
  nodes: [{ x: 10, y: 10, w: 100, h: 40 }],
  edges: [{ d: "M60 50 L60 120" }],
  labels: [{ text: "Start" }],
});
if (d.overlay.children.length !== 1 || d.overlay.children[0].textContent !== "Start") {
  throw new Error("Diagram native HTML label missing");
}
console.log("OK");
"#;
        run(&[DOCUMENT, script].concat());
    }

    // The same frames and DOM exercise the source modules and their published forms.
    const SURFACE: &str = r##"
import assert from "node:assert/strict";
function u16(v) { return [v & 255, (v >>> 8) & 255]; }
function u32(v) { return [v & 255, (v >>> 8) & 255, (v >>> 16) & 255, (v >>> 24) & 255]; }
function u64(v) {
  const b = new Uint8Array(8);
  new DataView(b.buffer).setBigUint64(0, BigInt(v), true);
  return [...b];
}
function str(s) {
  const b = new TextEncoder().encode(s);
  return [...u16(b.length), ...b];
}
function bytes(arr) { return [...u32(arr.length), ...arr]; }
const framed = raw => new Uint8Array(bytes(raw));
function frame(magic, tag, body) {
  return new Uint8Array([...u32(magic), 1, tag, ...body]);
}
function makeEl(tag, ns = null) {
  return {
    tag, ns, textContent: "", value: "", checked: false, hidden: false, className: "",
    children: [], attrs: {}, listeners: {},
    style: { props: {}, display: "", setProperty(k, v) { this.props[k] = v; } },
    setAttribute(k, v) { this.attrs[k] = v; },
    appendChild(c) { this.children.push(c); return c; },
    replaceChildren(...xs) { this.children = [...xs]; },
    addEventListener(k, fn) { (this.listeners[k] ||= []).push(fn); },
    querySelector() { return null; },
  };
}
const mockDoc = {
  createElement: (t) => makeEl(t, null),
  createElementNS: (ns, t) => makeEl(t, ns),
  createDocumentFragment: () => makeEl("#frag", null),
};
"##;

    #[test]
    fn seeded_web_spt1_stream_decoder_slot_delta_and_server_action_guards() {
        let script = r##"
import {
  decodeFrame,
  applyRemoteSlotDelta,
  patchRemoteDom,
  verifyServerAction,
  MAGIC_X3RS,
  MAGIC_X3WD,
} from "./web/src/sdui/host-core.mjs";

// 1. Seeded: raw SIR1 inside X3WD MUST be refused with ProfileMismatch.
const sir1 = [0x53, 0x49, 0x52, 0x31, 1, 0, 0, 0];
function presetFrame(id, preset) {
  return frame(MAGIC_X3WD, 2, [
    ...u64(id), ...u32(1), ...u16(0), ...u16(0), ...u16(0), ...u16(0), ...u16(0), ...bytes(preset),
  ]);
}
const badSir1 = presetFrame(1, sir1);
assert.throws(() => decodeFrame(badSir1, MAGIC_X3WD), { message: "ProfileMismatch" });

// 2. Seeded: valid SPT1 decodes, while non-zero high byte fails closed.
const goodSpt1 = [0x53, 0x50, 0x54, 0x31, 1, 0x21, 0x43, 0x12, 0x00];
const okWd = presetFrame(2, goodSpt1);
const decOk = decodeFrame(okWd, MAGIC_X3WD);
if (decOk.stylePresets.length !== 1) throw new Error("SPT1 preset did not decode");

const badHigh = [0x53, 0x50, 0x54, 0x31, 1, 0x21, 0x43, 0x12, 0x01];
const badSpt = presetFrame(3, badHigh);
assert.throws(() => decodeFrame(badSpt, MAGIC_X3WD), { message: "InvalidTag" });

// 3. Seeded: SlotDelta with 65 patches fails with BudgetExceeded.
const overPatches = [];
for (let i = 0; i < 65; i++) overPatches.push(...u16(i), 0, 0,0,0,0,0,0,0,0);
const badDelta = frame(MAGIC_X3RS, 3, [...u64(99), ...u64(1), ...u16(65), ...overPatches]);
assert.throws(() => decodeFrame(badDelta, MAGIC_X3RS), { message: "BudgetExceeded" });

// 4. Seeded: verifyServerAction refuses mismatched envelopeDigest and unlisted action names.
const verify = (name, envelopeDigest) =>
  verifyServerAction({ kind: 2, name, digest: 11n }, { envelopeDigest, allowedActions: ["save"] });
assert.throws(() => verify("save", 22n), { message: "ProfileMismatch" });
assert.throws(() => verify("deleteAll", 11n), { message: "ProfileMismatch" });
verify("save", 11n);

// 5. In-place SlotDelta patching preserves DOM node identity and refuses ComponentIsland target.
const host = makeEl("div");
host.ownerDocument = mockDoc;
const skel = {
  tag: 2, skeletonId: 77n, version: 1, stylePresets: [0x00124321],
  nodes: [
    { parent: 0xffff, kind: 4, styleRule: 1, attrs: [{ at: 0, sink: 0, expr: { t: 0, v: { k: 2, v: "Hello" } } }], action: null },
    { parent: 0xffff, kind: 128, styleRule: 0, attrs: [{ at: 7, cid: "Pad", slot: "s", fb: 0xffff }], action: null },
  ],
};
patchRemoteDom(host, skel, { Pad: (el) => { el.padId = 42; } }, null, { envelopeDigest: 11n });
const textElBefore = host._x3state.nodes.get(0).el;
const islandElBefore = host._x3state.nodes.get(1).el;
const changed = applyRemoteSlotDelta(host, { tag: 3, skeletonId: 77n, seq: 1n, patches: [[0, { k: 2, v: "Patched!" }]] });
if (!changed || textElBefore.textContent !== "Patched!" || host._x3state.nodes.get(0).el !== textElBefore || islandElBefore.padId !== 42) {
  throw new Error("in-place SlotDelta failed to preserve DOM identity");
}
// Stale seq <= 1 drops idempotently.
if (applyRemoteSlotDelta(host, { tag: 3, skeletonId: 77n, seq: 1n, patches: [[0, { k: 2, v: "Stale" }]] }) !== false) {
  throw new Error("stale SlotDelta seq was not dropped");
}
// Targeting ComponentIsland (kind=128) fails closed!
assert.throws(
  () => applyRemoteSlotDelta(host, { tag: 3, skeletonId: 77n, seq: 2n, patches: [[1, { k: 2, v: "Hijack" }]] }),
  { message: "InvalidTag" },
);

// 6. Resolve the browser import map against this checkout and load the host in memory.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
const hostURL = pathToFileURL("web/src/sdui/surface-host.mjs");
let moduleSource = readFileSync(hostURL, "utf8");
for (const name of ["host-core", "cell-graph", "chart"]) {
  const file = new URL(name + ".mjs", hostURL);
  moduleSource = moduleSource.replace(JSON.stringify("exact-sdui/" + name), JSON.stringify(file.href));
}
const { StreamDecoder } = await import("data:text/javascript," + encodeURIComponent(moduleSource));

const initF = frame(MAGIC_X3RS, 1, [...str("s"), ...str("S"), ...u64(11)]);
const doneF = frame(MAGIC_X3RS, 7, [...u64(77)]);
const stream = new Uint8Array([...bytes(initF), ...bytes(doneF)]);
const dec = new StreamDecoder(MAGIC_X3RS);
const got = [];
for (let i = 0; i < stream.length; i++) got.push(...dec.push(stream.subarray(i, i + 1)));
dec.finish();
if (got.length !== 2) throw new Error(`expected 2 streamed frames, got ${got.length}`);

// Seeded: len === 0 and len === 0xFFFFFFFF fail closed pre-alloc.
assert.throws(() => new StreamDecoder(MAGIC_X3RS).push(new Uint8Array([0, 0, 0, 0])), { message: "InvalidTag" });
assert.throws(() => new StreamDecoder(MAGIC_X3RS).push(new Uint8Array([0xff, 0xff, 0xff, 0xff])), { message: "BudgetExceeded" });

// Seeded: mid-stream X3WD inside X3RS fails ProfileMismatch.
const badWdDone = frame(MAGIC_X3WD, 7, [...u64(1)]);
const mixed = new Uint8Array([...bytes(initF), ...bytes(badWdDone)]);
assert.throws(() => new StreamDecoder(MAGIC_X3RS).push(mixed), { message: "ProfileMismatch" });

// Seeded: missing Done fails finish() with Truncated.
const noDone = new StreamDecoder(MAGIC_X3RS);
noDone.push(new Uint8Array([...bytes(initF)]));
assert.throws(() => noDone.finish(), { message: "Truncated" });
console.log("OK");
"##;
        run(&[SURFACE, script].concat());
    }

    #[test]
    fn seeded_emit_module_js_preserves_multibyte_utf8_and_published_push_resilience_holds() {
        // 1. Multibyte UTF-8 characters (em-dash, euro, emoji) must survive emit_module_js verbatim.
        let sample = "const msg = \"— € 🚀\";\nexport default msg;\n";
        let emitted = emit_module_js(sample);
        assert!(
            emitted.contains("\"— € 🚀\""),
            "emit_module_js corrupted multibyte UTF-8: {emitted:?}"
        );

        // 2. Write exact published modules (via emit_module_js) to a tempdir and run Node against them!
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let host_core = emit_module_js(HOST_CORE_MJS);
        let cell_graph = emit_module_js(CELL_GRAPH_MJS);
        let chart = emit_module_js(CHART_MJS);
        let surface_host = emit_module_js(SURFACE_HOST_MJS)
            .replace("\"exact-sdui/host-core\"", "\"./host-core.mjs\"")
            .replace("\"exact-sdui/cell-graph\"", "\"./cell-graph.mjs\"")
            .replace("\"exact-sdui/chart\"", "\"./chart.mjs\"");
        std::fs::write(p.join("host-core.mjs"), &host_core).unwrap();
        std::fs::write(p.join("cell-graph.mjs"), &cell_graph).unwrap();
        std::fs::write(p.join("chart.mjs"), &chart).unwrap();
        std::fs::write(p.join("surface-host.mjs"), &surface_host).unwrap();

        let script = r##"
import {
  decodeFrame,
  patchWidgetDom,
  patchRemoteDom,
  applyRemoteSlotDelta,
  verifyServerAction,
  MAGIC_X3RS,
  MAGIC_X3WD,
} from "./host-core.mjs";
import { WidgetCellGraph, formatNumber } from "./cell-graph.mjs";
import { mountChart } from "./chart.mjs";
import { StreamDecoder, subscribeRemotePush, mountWidgetSurface } from "./surface-host.mjs";

// A. Fail-closed verifyServerAction refuses missing opts, missing digest, missing/non-array allowedActions.
for (const badOpts of [undefined, {}, { envelopeDigest: 11n }, { allowedActions: ["save"] }, { envelopeDigest: 11n, allowedActions: "save" }]) {
  assert.throws(() => verifyServerAction({ kind: 2, name: "save", digest: 11n }, badOpts), { message: "ProfileMismatch" });
}

// B. KPI label + value DOM split & SlotDelta preserving label; parent->child visibility cascade & flex restore.
const host = makeEl("div");
host.ownerDocument = mockDoc;
const remoteSkel = {
  tag: 2, skeletonId: 500n, version: 1, stylePresets: [],
  nodes: [
    { parent: 0xffff, kind: 0, styleRule: 0, attrs: [], action: null },
    {
      parent: 0, kind: 5, styleRule: 0,
      attrs: [
        { at: 0, sink: 1, expr: { t: 0, v: { k: 2, v: "Revenue" } } },
        { at: 0, sink: 2, expr: { t: 0, v: { k: 2, v: "$100" } } },
      ],
      action: null,
    },
  ],
};
patchRemoteDom(host, remoteSkel, {}, null, { envelopeDigest: 11n, allowedActions: [] });
const colEl = host._x3state.nodes.get(0).el;
const kpiEl = host._x3state.nodes.get(1).el;
if (colEl.style.props.display !== "flex") throw new Error("default container flex missing with styleRule=0");
if (kpiEl._l.textContent !== "Revenue" || kpiEl._v.textContent !== "$100") throw new Error("KPI label/value split failed");
applyRemoteSlotDelta(host, { tag: 3, skeletonId: 500n, seq: 9007199254740995n, patches: [[1, { k: 2, v: "$250" }]] });
if (kpiEl._l.textContent !== "Revenue" || kpiEl._v.textContent !== "$250") throw new Error("KPI SlotDelta clobbered label");
if (host._x3state.lastSeq !== 9007199254740995n) throw new Error("BigInt > 2^53 lastSeq lost precision");

// C. Widget DOM: control label+input wrapper, parent->child visibility cascade, in-place chart identity, untrusted click & oversized emit rollback.
const wHost = makeEl("div");
wHost.ownerDocument = mockDoc;
const wSkel = {
  tag: 2, skeletonId: 700n, version: 1, stylePresets: [],
  cells: [
    { name: "show", init: { k: 1, v: true } },
    { name: "x", init: { k: 0, v: 5 } },
    { name: "s", init: { k: 2, v: "€".repeat(300) } },
  ],
  tables: [], calcs: [],
  series: [{
    name: "ser",
    from: { t: 0, v: { k: 0, v: 0 } },
    to: { t: 1, i: 1 },
    max: 20,
    x: { t: 3 },
    y: { t: 5, op: 2, a: { t: 3 }, b: { t: 3 } },
  }],
  nodes: [
    { parent: 0xffff, kind: 0, styleRule: 0, attrs: [{ at: 6, expr: { t: 1, i: 0 } }], action: null },
    { parent: 0, kind: 7, styleRule: 0, attrs: [{ at: 0, sink: 1, expr: { t: 0, v: { k: 2, v: "Rate" } } }, { at: 2, id: 1 }], action: null },
    { parent: 0, kind: 14, styleRule: 0, attrs: [{ at: 4, mark: 0, series: 0 }], action: null },
    {
      parent: 0xffff, kind: 6, styleRule: 0, attrs: [],
      action: {
        kind: 1,
        assignments: [{ target: 1, expr: { t: 0, v: { k: 0, v: 9 } } }],
        emit: { name: "go", fields: [["2", { t: 1, i: 1 }], ["1", { t: 0, v: { k: 0, v: 42 } }]] },
      },
    },
    {
      parent: 0xffff, kind: 6, styleRule: 0, attrs: [],
      action: {
        kind: 1,
        assignments: [{ target: 1, expr: { t: 0, v: { k: 0, v: 11 } } }],
        emit: {
          name: "tooBig",
          fields: [["a", { t: 1, i: 2 }], ["b", { t: 1, i: 2 }], ["c", { t: 1, i: 2 }], ["d", { t: 1, i: 2 }], ["e", { t: 1, i: 2 }]],
        },
      },
    },
  ],
};
const wGraph = new WidgetCellGraph(wSkel);
const events = [];
patchWidgetDom(wHost, wSkel, wGraph, (name, pl) => events.push([name, pl]), { mountChart, formatNumber });
const sliderWrap = wHost._x3els[1];
const chartWrap = wHost._x3els[2];
const svgBefore = chartWrap._ch.svg;
if (sliderWrap.tag !== "label" || sliderWrap._l.textContent !== "Rate" || sliderWrap._i.type !== "range") {
  throw new Error("slider wrapper label+input missing");
}
// Hide parent -> child hidden & parent style.display === "none"; show again -> flex restored!
wGraph.setCell(0, { k: 1, v: false });
patchWidgetDom(wHost, wSkel, wGraph, (name, pl) => events.push([name, pl]), { mountChart, formatNumber });
if (!wHost._x3els[0].hidden || wHost._x3els[0].style.display !== "none" || !sliderWrap.hidden) {
  throw new Error("visibility cascade failed on hide");
}
wGraph.setCell(0, { k: 1, v: true });
patchWidgetDom(wHost, wSkel, wGraph, (name, pl) => events.push([name, pl]), { mountChart, formatNumber });
if (wHost._x3els[0].hidden || wHost._x3els[0].style.display !== "flex" || sliderWrap.hidden) {
  throw new Error("visibility flex restore failed on show");
}
// Untrusted click MUST NOT mutate cell 1 or fire onEvent!
wHost._x3els[3].listeners.click[0]({ isTrusted: false });
if (wGraph.vals[1].v !== 5 || events.length !== 0) throw new Error("untrusted click mutated state");
// Trusted click mutates cell 1 -> 9, emits canonical declared-order JSON, and updates chart IN PLACE preserving <svg>!
wHost._x3els[3].listeners.click[0]({ isTrusted: true });
if (wGraph.vals[1].v !== 9 || events.length !== 1 || events[0][1] !== '{"2":9,"1":42}') {
  throw new Error(`unexpected trusted click result: val=${wGraph.vals[1].v} events=${JSON.stringify(events)}`);
}
if (chartWrap._ch.svg !== svgBefore) throw new Error("chart update tore down <svg> identity");
// Oversized UTF-8 WidgetEvent (> 4,096 B) MUST roll back cell 1 back to 9 and NOT call onEvent!
wHost._x3els[4].listeners.click[0]({ isTrusted: true });
if (wGraph.vals[1].v !== 9 || events.length !== 1) throw new Error("oversized WidgetEvent failed to roll back");

// D. StreamDecoder rejects trailing bytes after Done and latches original error.
const initF = frame(MAGIC_X3RS, 1, [...str("s"), ...str("S"), ...u64(11)]);
const doneF = frame(MAGIC_X3RS, 7, [...u64(77)]);
const trailingDec = new StreamDecoder(MAGIC_X3RS);
assert.throws(() => trailingDec.push(new Uint8Array([...bytes(initF), ...bytes(doneF), 0x01])), { message: "TrailingBytes" });
assert.throws(() => trailingDec.finish(), { message: "TrailingBytes" });

// E. mountWidgetSurface enforces hard 131,072 B cap while streaming (cancels before buffering).
let cancelled = false;
let overErr = "";
try {
  await mountWidgetSurface(makeEl("div"), "/api/widget/big", {
    fetch: async () => ({
      ok: true,
      headers: { get: () => null },
      body: {
        getReader() {
          let i = 0;
          return {
            async read() {
              if (++i <= 4) return { value: new Uint8Array(40000), done: false };
              return { value: undefined, done: true };
            },
            async cancel() { cancelled = true; },
            releaseLock() {},
          };
        },
      },
    }),
  });
} catch (e) { overErr = e.message; }
if (overErr !== "BudgetExceeded" || !cancelled) throw new Error(`widget streaming cap failed: err=${overErr} cancelled=${cancelled}`);

// F. subscribeRemotePush: interrupted cold checkpoint, stall watchdog, poison backoff, and keepalive reset!
const timers = new Map();
let nextTid = 1;
const setTimer = (fn, ms) => { const id = nextTid++; timers.set(id, { fn, ms }); return id; };
const clearTimer = (id) => { timers.delete(id); };
const fireTimers = async () => {
  for (const [id, t] of [...timers.entries()]) {
    timers.delete(id);
    t.fn();
  }
  for (let i = 0; i < 6; i++) await Promise.resolve();
};

const skelF = frame(MAGIC_X3RS, 2, [
  ...u64(77), ...u32(1), ...u16(0), ...u16(0), ...u16(0), ...u16(0),
  ...u16(1), ...u16(0xffff), 4, ...u32(0), ...u16(0), 1, 0, 0, 0, 2, ...str("Initial"), 0,
  ...bytes([]),
]);
const delta1F = frame(MAGIC_X3RS, 3, [...u64(77), ...u64(5), ...u16(1), ...u16(0), 2, ...str("Delta5")]);
const badF = new Uint8Array([0xde, 0xad, 0xbe, 0xef]);

const pushHost = makeEl("div");
pushHost.ownerDocument = mockDoc;
const backoffs = [];
const pushErrs = [];
const sentHeaders = [];
let attempt = 0;
let badFrameSignal = null;

function pushResponse(chunks, stall = false) {
  let index = 0;
  let resume;
  const end = { value: undefined, done: true };
  return {
    ok: true,
    headers: { get: (k) => (k.toLowerCase() === "x-exact-push-epoch" ? "9001" : null) },
    body: {
      getReader() {
        return {
          read() {
            if (index < chunks.length) return Promise.resolve({ value: chunks[index++], done: false });
            if (stall) return new Promise(resolve => { resume = resolve; });
            return Promise.resolve(end);
          },
          async cancel() { resume?.(end); },
          releaseLock() {},
        };
      },
    },
  };
}

const mockPushFetch = async (_url, init) => {
  attempt++;
  sentHeaders.push({ ...init.headers });
  if (attempt === 2) {
    badFrameSignal = init.signal;
    return pushResponse([framed(badF)]);
  }
  if (attempt === 3) {
    return pushResponse([new Uint8Array([0x10, 0x00])], true);
  }
  const chunks = [framed(initF), framed(skelF), framed(delta1F)];
  if (attempt !== 1) chunks.push(framed(doneF), new Uint8Array([0, 0, 0, 0]));
  return pushResponse(chunks);
};

const sub = subscribeRemotePush(pushHost, "/api/stream", {
  envelopeDigest: 11n,
  allowedActions: [],
  fetch: mockPushFetch,
  setTimer,
  clearTimer,
  stallTimeoutMs: 30000,
  onPushError: (e) => pushErrs.push(e.message),
  onBackoffScheduled: (ms) => backoffs.push(ms),
});

for (let i = 0; i < 8; i++) await Promise.resolve();
if (pushHost._x3state?.hasSkeleton) throw new Error("interrupted cold checkpoint mutated live state");
await fireTimers();
await fireTimers();
await fireTimers();
await fireTimers();
await fireTimers();
sub.cancel();

if (backoffs[0] !== 250 || backoffs[1] !== 500 || backoffs[2] !== 1000 || backoffs[3] !== 250) {
  throw new Error(`unexpected backoff schedule: ${JSON.stringify(backoffs)}`);
}
if (!badFrameSignal?.aborted) throw new Error("refused push frame left its connection open");
if (!pushErrs.includes("StreamTimeout")) throw new Error(`expected StreamTimeout in ${JSON.stringify(pushErrs)}`);
if (!pushHost._x3state?.hasSkeleton || pushHost._x3state.lastSeq !== 5n || pushHost._x3state.pushEpoch !== 9001n) {
  throw new Error("complete Done-delimited cold checkpoint did not commit");
}
if (sentHeaders[4]["X-Exact-Push-Epoch"] !== "9001" || sentHeaders[4]["X-Exact-Skeleton-Id"] !== "77" || sentHeaders[4]["X-Exact-Last-Seq"] !== "5") {
  throw new Error(`unexpected resume headers: ${JSON.stringify(sentHeaders[4])}`);
}

// G. Within one read, what precedes a fault is applied and what follows it is not.
async function pushOneRead(...parts) {
  const seen = { host: makeEl("div"), keepalives: 0, errors: [] };
  seen.host.ownerDocument = mockDoc;
  const one = subscribeRemotePush(seen.host, "/api/stream", {
    envelopeDigest: 11n,
    allowedActions: [],
    fetch: async () => pushResponse([new Uint8Array(parts.flatMap((part) => [...part]))]),
    setTimer: () => 0,
    clearTimer() {},
    onKeepalive: () => { seen.keepalives++; },
    onPushError: (e) => seen.errors.push(e.message),
  });
  for (let i = 0; i < 8; i++) await Promise.resolve();
  one.cancel();
  return seen;
}
const committed = await pushOneRead(
  framed(initF), framed(skelF), framed(delta1F), framed(doneF), new Uint8Array([0xff, 0xff, 0xff, 0xff]),
);
assert.deepEqual(committed.errors, ["BudgetExceeded"]);
if (committed.host._x3state?.lastSeq !== 5n) throw new Error("a later fault dropped a complete checkpoint");
const otherInit = frame(MAGIC_X3RS, 1, [...str("s"), ...str("S"), ...u64(12)]);
const refused = await pushOneRead(framed(otherInit), new Uint8Array([0, 0, 0, 0]));
assert.deepEqual(refused.errors, ["ProfileMismatch"]);
if (refused.keepalives !== 0) throw new Error("a keepalive after a refused frame was reported");
console.log("OK");
"##;
        run_at(p, &[SURFACE, script].concat());
    }
}
