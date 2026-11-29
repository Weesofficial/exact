// @ref LLP 1094.000 D19 — the `style` of a drag's formatted text on the JS target: the page's port of
// plan/src/drag_html/css.rs, the properties a platform's rich form keeps, each value's grammar and bounds, the
// shorthands and the canonical spelling. CSS's colours are read as `exact_color::parse` reads the ones D19 takes:
// hex, named, `rgb()`, `hsl()` and `color(display-p3 …)`.

/** The property table, in its order, which is the canonical form's. */
const PROPS = ['font-family', 'font-size', 'font-weight', 'font-style', 'font-variant-caps', 'font-stretch',
  'font-variant-ligatures', 'color', 'background-color', 'text-decoration-line', 'text-decoration-style',
  'text-decoration-color', 'vertical-align', 'letter-spacing', 'text-shadow', '-webkit-text-stroke-width',
  '-webkit-text-stroke-color', 'text-align', 'direction', 'text-indent', 'margin-left', 'margin-right', 'margin-top',
  'margin-bottom', 'line-height', 'tab-size', 'hyphens', 'white-space', 'list-style-type', 'border-top-width',
  'border-right-width', 'border-bottom-width', 'border-left-width', 'border-top-style', 'border-right-style',
  'border-bottom-style', 'border-left-style', 'border-top-color', 'border-right-color', 'border-bottom-color',
  'border-left-color', 'padding-top', 'padding-right', 'padding-bottom', 'padding-left', 'width'];
const ORDER = new Map(PROPS.map((p, i) => [p, i]));
const COLOURS = new Set(['color', 'background-color', 'text-decoration-color', '-webkit-text-stroke-color',
  'border-top-color', 'border-right-color', 'border-bottom-color', 'border-left-color']);
const SYSTEM = ['AccentColor', 'AccentColorText', 'ActiveText', 'ButtonBorder', 'ButtonFace', 'ButtonText', 'Canvas',
  'CanvasText', 'Field', 'FieldText', 'GrayText', 'Highlight', 'HighlightText', 'LinkText', 'Mark', 'MarkText',
  'SelectedItem', 'SelectedItemText', 'VisitedText'];
const SIDES = ['top', 'right', 'bottom', 'left'];
const BORDER_STYLES = ['none', 'solid', 'double', 'dotted', 'dashed'];
const NAMED = new Map('aliceblue:f0f8ff antiquewhite:faebd7 aqua:00ffff aquamarine:7fffd4 azure:f0ffff beige:f5f5dc bisque:ffe4c4 black:000000 blanchedalmond:ffebcd blue:0000ff blueviolet:8a2be2 brown:a52a2a burlywood:deb887 cadetblue:5f9ea0 chartreuse:7fff00 chocolate:d2691e coral:ff7f50 cornflowerblue:6495ed cornsilk:fff8dc crimson:dc143c cyan:00ffff darkblue:00008b darkcyan:008b8b darkgoldenrod:b8860b darkgray:a9a9a9 darkgreen:006400 darkgrey:a9a9a9 darkkhaki:bdb76b darkmagenta:8b008b darkolivegreen:556b2f darkorange:ff8c00 darkorchid:9932cc darkred:8b0000 darksalmon:e9967a darkseagreen:8fbc8f darkslateblue:483d8b darkslategray:2f4f4f darkslategrey:2f4f4f darkturquoise:00ced1 darkviolet:9400d3 deeppink:ff1493 deepskyblue:00bfff dimgray:696969 dimgrey:696969 dodgerblue:1e90ff firebrick:b22222 floralwhite:fffaf0 forestgreen:228b22 fuchsia:ff00ff gainsboro:dcdcdc ghostwhite:f8f8ff gold:ffd700 goldenrod:daa520 gray:808080 green:008000 greenyellow:adff2f grey:808080 honeydew:f0fff0 hotpink:ff69b4 indianred:cd5c5c indigo:4b0082 ivory:fffff0 khaki:f0e68c lavender:e6e6fa lavenderblush:fff0f5 lawngreen:7cfc00 lemonchiffon:fffacd lightblue:add8e6 lightcoral:f08080 lightcyan:e0ffff lightgoldenrodyellow:fafad2 lightgray:d3d3d3 lightgreen:90ee90 lightgrey:d3d3d3 lightpink:ffb6c1 lightsalmon:ffa07a lightseagreen:20b2aa lightskyblue:87cefa lightslategray:778899 lightslategrey:778899 lightsteelblue:b0c4de lightyellow:ffffe0 lime:00ff00 limegreen:32cd32 linen:faf0e6 magenta:ff00ff maroon:800000 mediumaquamarine:66cdaa mediumblue:0000cd mediumorchid:ba55d3 mediumpurple:9370db mediumseagreen:3cb371 mediumslateblue:7b68ee mediumspringgreen:00fa9a mediumturquoise:48d1cc mediumvioletred:c71585 midnightblue:191970 mintcream:f5fffa mistyrose:ffe4e1 moccasin:ffe4b5 navajowhite:ffdead navy:000080 oldlace:fdf5e6 olive:808000 olivedrab:6b8e23 orange:ffa500 orangered:ff4500 orchid:da70d6 palegoldenrod:eee8aa palegreen:98fb98 paleturquoise:afeeee palevioletred:db7093 papayawhip:ffefd5 peachpuff:ffdab9 peru:cd853f pink:ffc0cb plum:dda0dd powderblue:b0e0e6 purple:800080 rebeccapurple:663399 red:ff0000 rosybrown:bc8f8f royalblue:4169e1 saddlebrown:8b4513 salmon:fa8072 sandybrown:f4a460 seagreen:2e8b57 seashell:fff5ee sienna:a0522d silver:c0c0c0 skyblue:87ceeb slateblue:6a5acd slategray:708090 slategrey:708090 snow:fffafa springgreen:00ff7f steelblue:4682b4 tan:d2b48c teal:008080 thistle:d8bfd8 tomato:ff6347 turquoise:40e0d0 violet:ee82ee wheat:f5deb3 white:ffffff whitesmoke:f5f5f5 yellow:ffff00 yellowgreen:9acd32'.split(' ').map((e) => e.split(':')));

/** CSS's white space, as `is_space`. */
export const isSpace = (c) => c === ' ' || c === '\t' || c === '\n' || c === '\r' || c === '\f';
const trim = (s) => s.replace(/^[ \t\n\r\f]+|[ \t\n\r\f]+$/g, '');
const lower = (s) => s.replace(/[A-Z]/g, (c) => c.toLowerCase());
const NUMBER = /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?/;
/** Where the number at `v`'s start ends (`number_end`), 0 when it starts with none. */
const numberEnd = (v) => NUMBER.exec(v)?.[0].length ?? 0;
/** `v` read as one finite CSS number, or null (`number`). */
function number(v) {
  if (!v || numberEnd(v) !== v.length) return null;
  const n = Number(v);
  return Number.isFinite(n) ? n : null;
}
/** A number in its shortest spelling to three places (`num`), rounding half away from zero as Rust's `round`. */
export function num(n) {
  const m = n * 1000, r = Math.sign(m) * Math.round(Math.abs(m)) / 1000;
  return r === 0 ? '0' : r.toFixed(3).replace(/0+$/, '').replace(/\.$/, '');
}

/** `{ decls: [[name, value]], refused: [why] }` of a `style` (`read_style`): split at each `;` outside a quoted
 * string, each declaration at its first `:`. `roles(name)` says whether `-exact-<name>` is a role. */
export function readStyle(style, roles) {
  const out = { decls: [], refused: [] };
  for (const part of splitOutsideQuotes(style, ';')) {
    const decl = trim(part);
    if (!decl) continue;
    if (decl.includes('\\') || decl.includes('/*')) { out.refused.push(`\`${decl}\` holds a comment or a backslash`); continue; }
    const colon = decl.indexOf(':');
    if (colon < 0) { out.refused.push(`\`${decl}\` is no declaration`); continue; }
    try { out.decls.push(...declaration(lower(trim(decl.slice(0, colon))), trim(decl.slice(colon + 1)), roles)); }
    catch (e) { if (e instanceof Bad) out.refused.push(e.message); else throw e; }
  }
  return out;
}

/** The canonical `style` of `decls`: `name: value;` in the table's order, the last of a property standing. */
export function canonicalStyle(decls) {
  const last = new Map();
  for (const [name, value] of decls) last.set(name, value);
  return [...last].sort((a, b) => ORDER.get(a[0]) - ORDER.get(b[0])).map(([n, v]) => `${n}: ${v};`).join(' ');
}

class Bad extends Error {}

function splitOutsideQuotes(s, at) {
  const out = [];
  let start = 0, quote = null;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (quote) { if (c === quote) quote = null; } else if (c === '"' || c === "'") quote = c;
    else if (c === at) { out.push(s.slice(start, i)); start = i + 1; }
  }
  out.push(s.slice(start));
  return out;
}

/** A value split at white space outside parentheses and quotes (`words`). */
function words(value) {
  const out = [];
  let word = '', depth = 0, quote = null;
  for (const c of value) {
    if (quote) { if (c === quote) quote = null; word += c; } else if (c === '"' || c === "'") { quote = c; word += c; }
    else if (c === '(') { depth++; word += c; } else if (c === ')') { depth--; word += c; }
    else if (isSpace(c) && depth === 0) { if (word) out.push(word); word = ''; } else word += c;
  }
  if (word) out.push(word);
  return out;
}

const four = (v) => v.length === 1 ? [v[0], v[0], v[0], v[0]] : v.length === 2 ? [v[0], v[1], v[0], v[1]]
  : v.length === 3 ? [v[0], v[1], v[2], v[1]] : v.length === 4 ? v : null;
const lineOrder = (lines) => ['underline', 'line-through'].filter((l) => lines.includes(l)).join(' ');

/** One declaration's longhands, or a `Bad` with why it is refused (`declaration`). */
function declaration(name, value, roles) {
  const bad = (what) => new Bad(`\`${name}: ${value}\` is not ${what}`);
  if (lower(value).includes('url(')) throw new Bad(`\`${name}: ${value}\` names a URL, which a drag's formatted text does not carry`);
  if (name === 'text-decoration') {
    const out = [['text-decoration-line', 'none'], ['text-decoration-style', 'solid']], lines = [];
    for (const word of words(value)) {
      const w = lower(word);
      if (w === 'none') continue;
      if (w === 'underline' || w === 'line-through') lines.push(w);
      else if (['solid', 'double', 'dotted', 'dashed', 'wavy'].includes(w)) out[1][1] = w;
      else {
        const c = colour(word, roles);
        if (c == null) throw bad('a text decoration');
        out.push(['text-decoration-color', c]);
      }
    }
    if (lines.length) out[0][1] = lineOrder(lines);
    return out;
  }
  if (name === 'margin' || name === 'padding') {
    const v = four(words(value));
    if (!v) throw bad('one to four lengths');
    return ['top', 'right', 'bottom', 'left'].map((side, i) => one(`${name}-${side}`, v[i], roles));
  }
  if (name === 'border-width' || name === 'border-style' || name === 'border-color') {
    const v = four(words(value));
    if (!v) throw bad('one to four values');
    return SIDES.map((side, i) => one(`border-${side}-${name.slice(7)}`, v[i], roles));
  }
  if (name === 'border' || /^border-(top|right|bottom|left)$/.test(name)) {
    const sides = name === 'border' ? SIDES : [name.slice(7)];
    let width = 'medium', style = 'none', col = null;
    for (const word of words(value)) {
      const w = lower(word);
      if (BORDER_STYLES.includes(w)) style = w;
      else if (borderWidth(w) != null) width = w;
      else {
        const c = colour(word, roles);
        if (c == null) throw bad('a border');
        col = c;
      }
    }
    const out = [];
    for (const side of sides) {
      out.push(one(`border-${side}-width`, width, roles), one(`border-${side}-style`, style, roles));
      if (col != null) out.push([`border-${side}-color`, col]);
    }
    return out;
  }
  if (name === '-webkit-text-stroke') {
    return words(value).map((word) => {
      const c = colour(word, roles);
      return c != null ? ['-webkit-text-stroke-color', c] : one('-webkit-text-stroke-width', word, roles);
    });
  }
  if (ORDER.has(name)) return [one(name, value, roles)];
  throw new Bad(`\`${name}\` is a property a drag's formatted text does not carry`);
}

const KEYWORDS = {
  'font-style': ['normal', 'italic', 'oblique'], 'font-variant-caps': ['normal', 'small-caps'],
  'font-variant-ligatures': ['normal', 'none'], 'text-decoration-style': ['solid', 'double', 'dotted', 'dashed', 'wavy'],
  'text-align': ['left', 'right', 'center', 'justify', 'start', 'end'], direction: ['ltr', 'rtl'],
  hyphens: ['none', 'auto'], 'white-space': ['normal', 'pre'],
  'list-style-type': ['disc', 'circle', 'square', 'decimal', 'lower-alpha', 'upper-alpha', 'lower-roman', 'upper-roman', 'none'],
};

/** One longhand's canonical value (`one`). */
function one(prop, value, roles) {
  const v = lower(trim(value)), keyword = (set) => set.includes(v) ? v : null;
  let c = null;
  if (COLOURS.has(prop)) c = colour(trim(value), roles);
  else if (KEYWORDS[prop]) c = keyword(KEYWORDS[prop]);
  else if (/^border-.*-style$/.test(prop)) c = keyword(BORDER_STYLES);
  else if (/^border-.*-width$/.test(prop)) c = borderWidth(v);
  else if (prop.startsWith('padding-') || prop === '-webkit-text-stroke-width') c = length(v, false, 0);
  else if (prop.startsWith('margin-') || prop === 'text-indent') c = length(v, false, -10000);
  else switch (prop) {
    case 'font-family': c = family(value); break;
    case 'font-size': c = fontSize(v); break;
    case 'font-weight': {
      const w = v === 'normal' ? 400 : v === 'bold' ? 700 : number(v);
      c = w != null && w >= 100 && w <= 900 ? num(w) : null;
      break;
    }
    case 'font-stretch': c = stretch(v); break;
    case 'text-decoration-line': {
      const parts = words(v);
      c = parts.length === 1 && parts[0] === 'none' ? 'none'
        : parts.length && parts.every((p) => p === 'underline' || p === 'line-through') ? lineOrder(parts) : null;
      break;
    }
    case 'vertical-align': c = keyword(['baseline', 'super', 'sub', 'top', 'middle', 'bottom']) ?? length(v, false, -10000); break;
    case 'letter-spacing': c = keyword(['normal']) ?? length(v, false, -10000); break;
    case 'text-shadow': c = shadow(value, roles); break;
    case 'line-height': c = lineHeight(v); break;
    case 'tab-size': {
      const n = number(v);
      c = n != null && n >= 0 && n <= 1000 ? num(n) : length(v, false, 0);
      break;
    }
    case 'width': c = length(v, true, 0); break;
  }
  if (c == null && COLOURS.has(prop) && v.startsWith('-exact-')) throw new Bad(`\`${prop}: ${trim(value)}\` names none of Exact's colour roles`);
  if (c == null) throw new Bad(`\`${prop}: ${trim(value)}\` is outside the property's values`);
  return [prop, c];
}

/** A length in canonical spelling (`length`): `px`, or `em` or `rem` kept, or `%` where `percent`; within ±10,000 px,
 * and at least `min` px. */
function length(v, percent, min) {
  if (v === '0') return '0px';
  const end = numberEnd(v), n = number(v.slice(0, end)), unit = v.slice(end);
  if (n == null) return null;
  const units = { px: [n, 'px'], pt: [n * 4 / 3, 'px'], pc: [n * 16, 'px'], in: [n * 96, 'px'], cm: [n * 96 / 2.54, 'px'],
    mm: [n * 96 / 25.4, 'px'], em: [n, 'em'], rem: [n, 'rem'] };
  if (percent) units['%'] = [n, '%'];
  if (!Object.hasOwn(units, unit)) return null;
  const [value, u] = units[unit], px = u === 'px' ? value : u === '%' ? 0 : value * 16;
  if (px < min || px > 10000 || (u === '%' && (value < 0 || value > 1000))) return null;
  return `${num(value)}${u}`;
}

const SIZES = { 'xx-small': 0.6, 'x-small': 0.75, small: 0.889, medium: 1, large: 1.2, 'x-large': 1.5, 'xx-large': 2, 'xxx-large': 3 };
function fontSize(v) {
  if (Object.hasOwn(SIZES, v)) return `${num(SIZES[v])}rem`;
  if (v === 'larger') return '1.2em';
  if (v === 'smaller') return '0.833em';
  let canonical;
  if (v.endsWith('%')) {
    const p = number(v.slice(0, -1));
    if (p == null) return null;
    canonical = `${num(p / 100)}em`;
  } else canonical = length(v, false, 0);
  if (canonical == null) return null;
  const end = numberEnd(canonical), n = number(canonical.slice(0, end)), px = canonical.slice(end) === 'px' ? n : n * 16;
  return px >= 1 && px <= 1000 ? canonical : null;
}

const STRETCH = { 'ultra-condensed': 50, 'extra-condensed': 62.5, condensed: 75, 'semi-condensed': 87.5, normal: 100,
  'semi-expanded': 112.5, expanded: 125, 'extra-expanded': 150, 'ultra-expanded': 200 };
function stretch(v) {
  const p = Object.hasOwn(STRETCH, v) ? STRETCH[v] : v.endsWith('%') ? number(v.slice(0, -1)) : null;
  return p != null && p >= 50 && p <= 200 ? `${num(p)}%` : null;
}

function lineHeight(v) {
  if (v === 'normal') return 'normal';
  const n = number(v);
  if (n != null) return n >= 0 && n <= 100 ? num(n) : null;
  if (v.endsWith('%')) {
    const p = number(v.slice(0, -1));
    return p != null && p >= 0 && p <= 10000 ? num(p / 100) : null;
  }
  return length(v, false, 0);
}

const borderWidth = (v) => v === 'thin' ? '1px' : v === 'medium' ? '3px' : v === 'thick' ? '5px' : length(v, false, 0);

/** One shadow (`shadow`): two or three lengths and a colour, either side. */
function shadow(value, roles) {
  const parts = words(trim(value));
  if (parts.length === 1 && lower(parts[0]) === 'none') return 'none';
  const lengths = [];
  let col = null;
  for (const part of parts) {
    const l = length(lower(part), false, -10000);
    if (l != null) {
      if (col != null && lengths.length) return null;
      lengths.push(l);
    } else if (col == null) {
      col = colour(part, roles);
      if (col == null) return null;
    } else return null;
  }
  if (lengths.length < 2 || lengths.length > 3 || lengths[2]?.startsWith('-')) return null;
  return `${lengths.join(' ')}${lengths.length === 2 ? ' 0px' : ''}${col != null ? ` ${col}` : ''}`;
}

/** A family list (`family`): each name quoted, the generic families bare. */
function family(value) {
  const out = [];
  for (const part of splitOutsideQuotes(value, ',')) {
    const name = trim(part), m = /^"(.*)"$|^'(.*)'$/s.exec(name), bare = trim(m ? m[1] ?? m[2] : name);
    if (!bare || /["'\;<>]/.test(bare)) return null;
    const generic = lower(bare);
    if (!m && ['system-ui', 'serif', 'sans-serif', 'monospace'].includes(generic)) out.push(generic);
    else out.push(`"${bare.split(/[ \t\n\r\f]+/).filter(Boolean).join(' ')}"`);
  }
  return out.length ? out.join(', ') : null;
}

/** A colour in canonical spelling (`colour`): `#rrggbb` or `#rrggbbaa`, `color(display-p3 r g b / a)`, or a role. */
export function colour(value, roles) {
  const v = trim(value);
  const system = SYSTEM.find((s) => lower(s) === lower(v));
  if (system) return system;
  if (lower(v.slice(0, 7)) === '-exact-') {
    const name = lower(v.slice(7));
    return roles(name) ? `-exact-${name}` : null;
  }
  const open = v.indexOf('(');
  if (open >= 0 && !['rgb', 'rgba', 'hsl', 'hsla', 'color'].includes(trim(lower(v.slice(0, open))))) return null;
  const c = parseColour(v);
  if (!c) return null;
  if (c.p3) return `color(display-p3 ${num(c.p3[0])} ${num(c.p3[1])} ${num(c.p3[2])} / ${num(c.alpha)})`;
  const hex = (x) => x.toString(16).padStart(2, '0'), a = Math.min(255, Math.max(0, Math.round(c.alpha * 255)));
  return `#${hex(c.r)}${hex(c.g)}${hex(c.b)}${a === 255 ? '' : hex(a)}`;
}

/** `exact_color::parse` for the forms D19 reads: `{ r, g, b, alpha }` of 8-bit channels, `{ p3, alpha }`, or null. */
function parseColour(input) {
  const s = lower(trim(input));
  if (s === 'transparent') return { r: 0, g: 0, b: 0, alpha: 0 };
  if (s.startsWith('#')) return hexColour(s.slice(1));
  const open = s.indexOf('(');
  if (open >= 0) {
    if (!s.endsWith(')')) return null;
    const name = s.slice(0, open), body = s.slice(open + 1, -1);
    return name === 'color' ? displayP3(body) : legacy(name, body);
  }
  const named = NAMED.get(s);
  return named ? { ...hexColour(named) } : null;
}

function hexColour(hex) {
  if (!/^[0-9a-f]*$/.test(hex) || ![3, 4, 6, 8].includes(hex.length)) return null;
  const short = hex.length < 6, at = (i) => short ? parseInt(hex[i], 16) * 17 : parseInt(hex.slice(2 * i, 2 * i + 2), 16);
  return { r: at(0), g: at(1), b: at(2), alpha: (hex.length === 4 || hex.length === 8 ? at(3) : 255) / 255 };
}

const SPACE = /[ \t\n\r\f]/;
/** `a, b, c[, d]` or `a b c [/ d]` (`args`): `[parts, alpha]`, or null. */
function args(body) {
  body = trim(body);
  if (body.includes(',')) {
    const parts = body.split(',').map(trim);
    if (parts.some((p) => !p || p.includes(' ') || p.includes('/') || p === 'none')) return null;
    return parts.length === 3 ? [parts, null] : parts.length === 4 ? [parts.slice(0, 3), parts[3]] : null;
  }
  const slash = body.indexOf('/'), main = slash < 0 ? body : body.slice(0, slash), alpha = slash < 0 ? null : trim(body.slice(slash + 1));
  const parts = main.split(SPACE).filter(Boolean);
  return parts.length === 3 && alpha !== '' ? [parts, alpha] : null;
}

const ANGLES = [['deg', 1], ['grad', 0.9], ['rad', 180 / Math.PI], ['turn', 360]];
/** A component (`component`): `{ num }`, `{ pct }` or `{ angle }` in degrees, or null. */
function component(t) {
  if (t === 'none') return { num: 0 };
  if (t.endsWith('%')) { const p = cssNumber(t.slice(0, -1)); return p == null ? null : { pct: p }; }
  for (const [unit, per] of ANGLES) {
    if (t.endsWith(unit)) { const n = cssNumber(t.slice(0, -unit.length)); return n == null ? null : { angle: n * per }; }
  }
  const n = cssNumber(t);
  return n == null ? null : { num: n };
}
const cssNumber = (t) => /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(t) && Number.isFinite(Number(t)) ? Number(t) : null;
const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x));

function alphaValue(t) {
  if (t == null) return 1;
  const c = component(t);
  if (!c || c.angle != null) return null;
  return clamp(c.pct != null ? c.pct / 100 : c.num, 0, 1);
}

function legacy(name, body) {
  const read = args(body);
  if (!read) return null;
  const [parts, alphaPart] = read, c = parts.map(component), a = alphaValue(alphaPart), commas = body.includes(',');
  if (c.some((x) => !x) || a == null) return null;
  if (name === 'rgb' || name === 'rgba') {
    const pct = c.filter((x) => x.pct != null).length;
    if (commas && pct !== 0 && pct !== 3) return null;
    if (c.some((x) => x.angle != null)) return null;
    const v = c.map((x) => clamp(x.num != null ? x.num : x.pct * 255 / 100, 0, 255));
    return { r: channel(v[0]), g: channel(v[1]), b: channel(v[2]), alpha: a };
  }
  if (name === 'hsl' || name === 'hsla') {
    if (c[0].pct != null) return null;
    const h = c[0].num ?? c[0].angle;
    const frac = (x) => x.pct != null ? clamp(x.pct / 100, 0, 1) : x.num != null && !commas ? clamp(x.num / 100, 0, 1) : null;
    const s = frac(c[1]), l = frac(c[2]);
    if (s == null || l == null) return null;
    const [r, g, b] = hsl(h, s, l);
    return { r: channel(r * 255), g: channel(g * 255), b: channel(b * 255), alpha: a };
  }
  return null;
}

const channel = (v) => Math.round(clamp(v, 0, 255));

function hsl(h, s, l) {
  let hue = h % 360;
  if (hue < 0) hue += 360;
  const f = (n) => {
    const k = (n + hue / 30) % 12, a = s * Math.min(l, 1 - l);
    return l - a * clamp(Math.min(k - 3, 9 - k), -1, 1);
  };
  return [f(0), f(8), f(4)];
}

/** `color(display-p3 r g b [/ a])`, its components as written (`wide`). */
function displayP3(body) {
  const rest = body.replace(/^[ \t\n\r\f]+/, ''), end = rest.search(SPACE);
  if (end < 0 || rest.slice(0, end) !== 'display-p3' || rest.slice(end).includes(',')) return null;
  const read = args(rest.slice(end));
  if (!read) return null;
  const c = read[0].map(component), a = alphaValue(read[1]);
  if (c.some((x) => !x || x.angle != null) || a == null) return null;
  return { p3: c.map((x) => x.num != null ? x.num : x.pct / 100), alpha: a };
}
