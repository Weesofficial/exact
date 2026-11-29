// The roster's pure entries (runner/src/stdlib.rs) on the JS target, re-exported by rt.js, which keeps the ones that
// read its state (`x_performanceNow`, the router's, `t`); budget.js holds the ones that build a string past MAX_STRING's reach.
export const x_length = v => v.length;
export const x_isEmpty = v => v.length === 0;
export const x_floor = Math.floor;
export const x_max = Math.max, x_min = Math.min;
// Numbers print as JavaScript prints them (`push_number`), `-0` as `0`.
export const x_toString = v => String(v);
export const x_startsWith = (a, b) => a.startsWith(b), x_endsWith = (a, b) => a.endsWith(b);
export const x_trim = s => s.trim();
/** `cssValue` (LLP 1094.000 D19; `css_value` in plan/src/drag_html/css.rs): ASCII letters and digits, U+0020,
 * `# . , % - / ( )` and every character from U+00A0 up but a lone surrogate, which the `u` flag reads as its own. */
export const x_cssValue = s => s.replace(/[^A-Za-z0-9 #.,%\-/()\u{a0}-\u{d7ff}\u{e000}-\u{10ffff}]/gu, "");
export const x_first = l => l.length ? l[0] : null;
/** `Array.prototype.at`, `none` where JavaScript answers undefined (`Stdlib::At`). */
export const x_at = (l, i) => { const v = l.at(i); return v === undefined ? null : v; };
// LLP 1102 §3.1–§3.4 (runner/src/stdlib.rs `js_round`, `parse_number`, `calendar_diff`).
export const x_ceil = Math.ceil, x_round = Math.round;
// The native runners' `libm` and the engine's `Math` may differ in the last bits (format.json `sin`).
export const x_sin = Math.sin, x_cos = Math.cos;
/** `parseNumber`: `trim`'s whitespace, a sign, digits and an optional fraction (or a fraction alone), an optional exponent;
 * `Number()`'s correctly rounded value, or null for other text, a result past the largest finite, or a nonzero numeral
 * that rounds to zero. `\d` without the `u` flag is ASCII only, as the runner's grammar is. */
export const x_parseNumber = s => {
  const t = s.trim(), m = /^[+-]?(\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.exec(t);
  if (!m) return null;
  const n = Number(t);
  return Number.isFinite(n) && (n !== 0 || !/[1-9]/.test(m[1])) ? n : null;
};
import { isoDate } from "./format.js";
const before = (a, b) => a[0] < b[0] || a[0] === b[0] && (a[1] < b[1] || a[1] === b[1] && a[2] < b[2]);
/** `calendarDiff`: whole years or months counted as an age is (Temporal's `PlainDate.until`), negated when `to` is
 * earlier; a zero count is +0, as the runner's integer is. */
export const x_calendarDiff = (from, to, unit) => {
  let a = isoDate(from), b = isoDate(to), sign = 1;
  if (!a || !b) return null;
  if (before(b, a)) [a, b, sign] = [b, a, -1];
  const n = unit === "months" ? (b[0] - a[0]) * 12 + b[1] - a[1] - (b[2] < a[2] ? 1 : 0)
    : b[0] - a[0] - (b[1] < a[1] || b[1] === a[1] && b[2] < a[2] ? 1 : 0);
  return n && sign * n;
};
export { x_formatTime, x_formatDate, x_formatDay, x_formatNumber, x_toFixed, x_formatDecimal } from "./format.js";

