// @ref LLP 1094.000 D19 — a drag's formatted text on the JS target: the page's port of `exact_plan::canonical_html`
// (plan/src/drag_html/), which the runner applies on every other host, and which plan/src/drag_html/cases.json
// checks both against. The markup is the author's, with data as escaped text and CSS values (the compiler admits
// nothing else), read into the canonical form: the vocabulary's elements with the aliases written as `b`, `i`, `s`
// and `u`, each `style` its longhands in the property table's order, whitespace collapsed as `white-space: normal`
// lays it out, runs beside a block given a `div` of their own, C0 controls but whitespace and U+007F dropped, text
// and attributes escaped. A picture is kept when it shows one of the drag's files, each once and in their order, or,
// while the files as bound are empty, one of its pictures; a link when its `href` is an absolute `http:` or `https:`
// URL, or a `mailto:` or `tel:` one.
import { httpUrlRefusal } from './url.js';
import { readStyle, canonicalStyle, isSpace } from './drag-css.js';

const ESCAPES = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
const escape = (s) => s.replace(/[&<>"']/g, (c) => ESCAPES[c]);
const NAMED = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' };
const ALIASES = { strong: 'b', em: 'i', del: 's', ins: 'u' };
const BLOCKS = new Set(['p', 'div', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'blockquote', 'pre', 'ul', 'ol', 'dl', 'hr', 'table']);
const RUNS = new Set(['b', 'i', 'u', 's', 'mark', 'small', 'sup', 'sub', 'code', 'kbd', 'span', 'br', 'a', 'img']);
const PARTS = new Set(['li', 'dt', 'dd', 'caption', 'thead', 'tbody', 'tfoot', 'tr', 'th', 'td']);
const VOID = new Set(['br', 'img', 'hr']);
const HOLDS_BLOCKS = new Set(['div', 'blockquote', 'li', 'dd', 'th', 'td']);
const HOLDS_TEXT = new Set(['p', 'div', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'blockquote', 'pre', 'li', 'dt', 'dd', 'caption', 'th', 'td']);
const ATTRS = { a: ['href'], img: ['src', 'alt', 'width', 'height'], th: ['colspan', 'rowspan'], td: ['colspan', 'rowspan'], ol: ['start'] };
const ATTR_ORDER = ['href', 'src', 'alt', 'width', 'height', 'colspan', 'rowspan', 'start', 'dir', 'style'];
const BOUNDS = { width: [0, 10000], height: [0, 10000], colspan: [1, 1000], rowspan: [1, 65534], start: [-(2 ** 31), 2 ** 31 - 1] };
const COLUMNS = 1000;
const VOCABULARY = "D19's elements: `p`, `div`, `h1` to `h6`, `blockquote`, `pre`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `hr`, `table`, `caption`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td`, `b`, `strong`, `i`, `em`, `u`, `s`, `del`, `ins`, `mark`, `small`, `sup`, `sub`, `code`, `kbd`, `span`, `br`, `a` and `img`";

class Refused extends Error {}

/** `{ html, refused }`: the canonical form of `markup`, empty when the whole was refused, and each refusal's text.
 * `roles(name)` says whether `-exact-<name>` is one of the app's colour roles. */
export function canonicalHtml(markup, files, pictures, noFiles, roles) {
  const whole = (why) => ({ html: '', refused: [`html: ${why}; the drag carries no formatted text`] });
  let tokens;
  try { tokens = tokenize(markup); } catch (e) { if (e instanceof Refused) return whole(e.message); throw e; }
  const open = [], refused = [], root = { kids: [] }, stack = [root];
  let lastFile = -1;
  for (const t of tokens) {
    const why = nest(open, t);
    if (why) return whole(why);
    const kids = stack.at(-1).kids;
    if (t.text != null) { kids.push(t.text); continue; }
    if (t.end) { const el = stack.pop(); stack.at(-1).kids.push(el); continue; }
    const attrs = [];
    let keep = true;
    for (const [attr, value] of t.attrs) {
      const kept = admit(t.tag, attr, value, files, pictures, noFiles, roles, refused);
      if (kept === false) keep = false;
      else if (kept != null) attrs.push([attr, kept]);
    }
    if (t.tag === 'img' && keep) {
      const src = attrs.find(([a]) => a === 'src')[1], file = files.indexOf(src);
      if (file >= 0) {
        if (file <= lastFile) return whole(`the picture of ${JSON.stringify(src)} comes again, or before a picture of a file listed ahead of it in \`files=\``);
        lastFile = file;
      }
    }
    attrs.sort((a, b) => ATTR_ORDER.indexOf(a[0]) - ATTR_ORDER.indexOf(b[0]));
    const el = { tag: t.tag, attrs, keep, kids: [] };
    if (!VOID.has(t.tag)) stack.push(el);
    else if (keep) kids.push(el);
  }
  if (open.length) return whole(`opens ${article(open.at(-1))} \`${open.at(-1)}\` it does not close; each piece of markup closes what it opens`);
  const writer = { out: '', refused, columnsRefused: false };
  blocks(writer, root.kids, true, false);
  return { html: writer.out, refused };
}

/** What the commit keeps of an attribute (`admit`): its canonical value, null when it is dropped, or false when the
 * element goes with it, a refused picture, or a refused link whose text stays. Each refusal is journaled. */
function admit(tag, attr, value, files, pictures, noFiles, roles, refused) {
  if (attr === 'href') {
    const why = hrefRefusal(value);
    if (!why) return value;
    refused.push(`html: a link is not an http:, https:, mailto: or tel: link (${why}), so its text goes without it`);
    return false;
  }
  if (attr === 'src') {
    if (files.includes(value) || (noFiles && pictures.includes(value))) return value;
    refused.push(`html: the picture ${JSON.stringify(value)} is none of the drag's files or pictures, so it is left out`);
    return false;
  }
  if (attr === 'style') {
    const style = readStyle(value, roles);
    for (const why of style.refused) refused.push(`html: ${why}, so it is left out`);
    const decls = style.decls.filter(([prop, v]) => {
      const why = applies(tag, prop, v);
      if (why) refused.push(`html: ${why}, so it is left out`);
      return !why;
    });
    return canonicalStyle(decls) || null;
  }
  const checked = check(attr, value);
  if (checked.ok != null) return checked.ok;
  refused.push(`html: ${checked.why}, so it is left out`);
  return null;
}

function hrefRefusal(href) {
  if (href === '') return 'it is empty';
  const colon = href.indexOf(':'), scheme = colon < 0 ? '' : href.slice(0, colon).replace(/[A-Z]/g, (c) => c.toLowerCase());
  if (scheme === 'mailto' || scheme === 'tel') {
    const rest = href.slice(colon + 1);
    return rest === '' ? 'it names no address' : /[\u0000-\u001f\u007f-\u009f ]/.test(rest) ? 'it holds a space or a control character' : null;
  }
  return httpUrlRefusal(href);
}

/** An attribute's value but `href`, `src` and `style` in its grammar and bounds (`checked`). */
function check(attr, value) {
  const v = value.replace(/^[ \t\n\f\r]+|[ \t\n\f\r]+$/g, '');
  if (attr === 'dir') {
    const dir = v.replace(/[A-Z]/g, (c) => c.toLowerCase());
    return dir === 'ltr' || dir === 'rtl' ? { ok: dir } : { why: `\`dir="${value}"\` is neither \`ltr\` nor \`rtl\`` };
  }
  if (attr === 'alt') return { ok: value };
  const [low, high] = BOUNDS[attr], n = /^-?\d{1,12}$/.test(v) ? Number(v) : null;
  return n != null && n >= low && n <= high ? { ok: String(n) } : { why: `\`${attr}="${value}"\` is not an integer from ${low} to ${high}` };
}

/** Why a declaration does not apply to `tag` (`applies`), or null. */
function applies(tag, prop, value) {
  const cell = tag === 'th' || tag === 'td';
  let ok = true, what = '';
  if (prop === 'width') [ok, what] = [cell || tag === 'table' || tag === 'img', 'cells, tables and pictures'];
  else if (prop.startsWith('padding-')) [ok, what] = [cell, 'cells'];
  else if (prop === 'list-style-type') [ok, what] = [tag === 'ul' || tag === 'ol' || tag === 'li', '`ul`, `ol` and `li`'];
  else if (prop === 'vertical-align' && ['top', 'middle', 'bottom'].includes(value)) [ok, what] = [cell, 'cells'];
  else if (prop.startsWith('border-')) [ok, what] = [cell || tag === 'hr', 'cells and `hr`'];
  return ok ? null : `\`${prop}: ${value}\` stands on a \`${tag}\`, and applies only to ${what}`;
}

/** "a" or "an" before an element's name, as it is read aloud (`article`). */
function article(name) {
  const an = ['a', 'i', 's', 'li', 'ol', 'hr', 'img', 'em', 'ins'].includes(name) || /^h\d+$/.test(name);
  return an || (/^[aeio]/.test(name) && name.length > 2) ? 'an' : 'a';
}

/** Why `child` may not stand in `parent`, inside an `a` or not (`misplaced`), or null. */
function misplaced(child, parent, inA) {
  const inside = (what) => `puts ${article(child)} \`${child}\` ${what}`;
  const at = parent ? `inside ${article(parent)} \`${parent}\`` : 'at the top';
  if (child === 'li' && parent !== 'ul' && parent !== 'ol') return inside(`${at}; an \`li\` stands only in \`ul\` or \`ol\``);
  if ((child === 'dt' || child === 'dd') && parent !== 'dl') return inside(`${at}; it stands only in \`dl\``);
  if (['caption', 'thead', 'tbody', 'tfoot'].includes(child) && parent !== 'table') return inside(`${at}; it stands only in \`table\``);
  if (child === 'tr' && !['table', 'thead', 'tbody', 'tfoot'].includes(parent)) return inside(`${at}; a \`tr\` stands only in \`table\` or its sections`);
  if ((child === 'th' || child === 'td') && parent !== 'tr') return inside(`${at}; it stands only in \`tr\``);
  if (child === 'a' && inA) return inside('inside an `a`');
  if (BLOCKS.has(child) && !(parent == null || HOLDS_BLOCKS.has(parent))) return inside(`${at}; a block stands at the top or in \`div\`, \`blockquote\`, \`li\`, \`dd\`, \`th\` or \`td\``);
  if (RUNS.has(child) && !holdsText(parent)) return inside(`${at}, which holds no text`);
  return null;
}

const holdsText = (parent) => parent == null || RUNS.has(parent) || HOLDS_TEXT.has(parent);

/** The nesting rules (`Nest::take`), or why `t` breaks them. */
function nest(open, t) {
  const parent = open.at(-1);
  if (t.text != null) {
    if (holdsText(parent) || [...t.text].every(isSpace)) return null;
    return `puts text ${parent ? `in ${article(parent)} \`${parent}\`` : 'at the top'}, which holds no text`;
  }
  if (!t.end) {
    const why = misplaced(t.tag, parent, open.includes('a'));
    if (why) return why;
    if (!VOID.has(t.tag)) open.push(t.tag);
    return null;
  }
  if (VOID.has(t.tag)) return `closes ${article(t.tag)} \`${t.tag}\`, which has no end tag`;
  if (parent === t.tag) { open.pop(); return null; }
  return parent ? `closes ${article(t.tag)} \`${t.tag}\` while ${article(parent)} \`${parent}\` is open; close the \`${parent}\` first`
    : `closes ${article(t.tag)} \`${t.tag}\` it did not open; each piece of markup closes only what it opens`;
}

/** The markup's tokens (`tokens`): `{ text }`, `{ tag, attrs: [[name, value]] }` and `{ tag, end: true }`. */
function tokenize(s) {
  const out = [];
  let text = '', at = 0;
  const flush = () => { if (text) { out.push({ text }); text = ''; } };
  while (at < s.length) {
    const c = s[at];
    if (c === '<' && at + 1 === s.length) throw new Refused('ends a piece of markup with `<`, which what follows could join into a tag; write `&lt;`');
    if (c === '<' && /[A-Za-z/!?]/.test(s[at + 1])) {
      flush();
      const [token, next] = tag(s, at);
      out.push(token);
      at = next;
    } else if (c === '&') {
      const [read, len] = reference(s, at);
      text += read;
      at += len;
    } else {
      text += c;
      at++;
    }
  }
  flush();
  return out;
}

const NUMERIC = /&#(?:[xX]([0-9A-Fa-f]+)|([0-9]+));/y, NAMED_REFERENCE = /&([A-Za-z0-9]+);/y;
/** A character reference at `s[at]`, or a lone `&`, as `[text, length]` (`reference`). */
function reference(s, at) {
  NUMERIC.lastIndex = at;
  const num = NUMERIC.exec(s);
  if (num) {
    const code = num[1] ? parseInt(num[1], 16) : parseInt(num[2], 10);
    const ok = code > 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff);
    return [ok ? String.fromCodePoint(code) : '�', num[0].length];
  }
  NAMED_REFERENCE.lastIndex = at;
  const named = NAMED_REFERENCE.exec(s);
  if (!named) return ['&', 1];
  if (!Object.hasOwn(NAMED, named[1])) throw new Refused(`writes \`&${named[1]};\`, which a drag's formatted text does not read; write the character itself, or its numeric reference`);
  return [NAMED[named[1]], named[0].length];
}

const SPACE = /[\t\n\f\r ]/;
/** The tag at `s[at]` and where reading goes on (`tag`). */
function tag(s, at) {
  let i = at + 1;
  if (s[i] === '!' || s[i] === '?') throw new Refused('has a comment or a declaration (`<!…>`), which a drag\'s formatted text does not carry');
  const end = s[i] === '/';
  if (end) i++;
  const nameEnd = (/[^A-Za-z0-9]/.exec(s.slice(i))?.index ?? s.length - i) + i;
  const name = s.slice(i, nameEnd).replace(/[A-Z]/g, (c) => c.toLowerCase());
  const tagName = Object.hasOwn(ALIASES, name) ? ALIASES[name] : name;
  if (!BLOCKS.has(tagName) && !RUNS.has(tagName) && !PARTS.has(tagName)) throw new Refused(`has a \`${name}\`, which a drag's formatted text does not carry. It takes ${VOCABULARY}`);
  i = nameEnd;
  const attrs = [];
  for (;;) {
    while (SPACE.test(s[i] ?? '')) i++;
    if (i >= s.length) throw new Refused(`leaves a \`${name}\` tag open where an interpolation stands; data stands only in text or a quoted attribute's value`);
    if (s[i] === '>') { i++; break; }
    if (s.startsWith('/>', i)) { i += 2; break; }
    if (end) throw new Refused(`gives \`</${name}>\` an attribute`);
    const attrEnd = (/[\t\n\f\r =>/]/.exec(s.slice(i))?.index ?? s.length - i) + i;
    const attr = s.slice(i, attrEnd).replace(/[A-Z]/g, (c) => c.toLowerCase());
    if (attr !== 'dir' && attr !== 'style' && !(ATTRS[tagName] ?? []).includes(attr)) {
      const takes = (ATTRS[tagName] ?? []).map((a) => `\`${a}\`, `).join('');
      throw new Refused(`gives ${article(name)} \`${name}\` a \`${attr}\`, which a drag's formatted text does not carry; it takes ${takes}\`dir\` and \`style\``);
    }
    if (attrs.some(([a]) => a === attr)) throw new Refused(`gives ${article(name)} \`${name}\` two \`${attr}\`s`);
    i = attrEnd;
    while (SPACE.test(s[i] ?? '')) i++;
    if (s[i] !== '=') throw new Refused(`gives \`${attr}\` no value`);
    i++;
    while (SPACE.test(s[i] ?? '')) i++;
    let raw;
    if (s[i] === '"' || s[i] === "'") {
      const close = s.indexOf(s[i], i + 1);
      if (close < 0) throw new Refused(`leaves \`${attr}\` unquoted at the end of the markup`);
      raw = s.slice(i + 1, close);
      i = close + 1;
    } else {
      const valueEnd = (/[\t\n\f\r >]/.exec(s.slice(i))?.index ?? -1);
      if (valueEnd < 0) throw new Refused(`puts an interpolation in \`${attr}\` without quotes; quote it, so data stays its value`);
      raw = s.slice(i, i + valueEnd);
      i += valueEnd;
    }
    let value = '', j = 0;
    while (j < raw.length) {
      if (raw[j] === '&') { const [read, len] = reference(raw, j); value += read; j += len; } else value += raw[j++];
    }
    attrs.push([attr, value]);
  }
  if (!end && tagName === 'img' && !attrs.some(([a]) => a === 'src')) throw new Refused('gives an `img` no `src`');
  return [end ? { tag: tagName, end: true } : { tag: tagName, attrs }, i];
}

/** The content of the top or of an element that holds blocks (`Writer::blocks`): runs beside a block, and every run
 * at the top, go in a `div` of their own, and text that is only whitespace between blocks is dropped. */
function blocks(w, kids, top, pre) {
  const isBlock = (n) => typeof n !== 'string' && BLOCKS.has(n.tag);
  if (!top && !kids.some(isBlock)) { w.out += flow(kids, pre, false); return; }
  let group = [];
  const anonymous = () => {
    if (group.some((n) => typeof n !== 'string' || ![...n].every(isSpace))) w.out += `<div>${flow(group, pre, false)}</div>`;
    group = [];
  };
  for (const kid of kids) {
    if (isBlock(kid)) { anonymous(); element(w, kid, pre, null); } else group.push(kid);
  }
  anonymous();
}

function element(w, el, pre, colspan) {
  pre = whiteSpace(el.attrs) ?? (pre || el.tag === 'pre');
  w.out += startTag(el, colspan);
  if (el.tag === 'hr') return;
  if (HOLDS_BLOCKS.has(el.tag)) blocks(w, el.kids, false, pre);
  else if (['ul', 'ol', 'dl', 'table', 'thead', 'tbody', 'tfoot'].includes(el.tag)) {
    for (const kid of el.kids) if (typeof kid !== 'string') element(w, kid, pre, null);
  } else if (el.tag === 'tr') row(w, el, pre);
  else w.out += flow(el.kids, pre, el.tag === 'pre');
  w.out += `</${el.tag}>`;
}

/** A row's cells (`Writer::row`), those past its 1,000th column left out and a span that passes it cut there. */
function row(w, tr, pre) {
  let column = 0;
  for (const cell of tr.kids) {
    if (typeof cell === 'string') continue;
    const span = Number(cell.attrs.find(([a]) => a === 'colspan')?.[1] ?? 1);
    if (column + span > COLUMNS && !w.columnsRefused) {
      w.columnsRefused = true;
      w.refused.push("html: a table's row passes 1,000 columns, so its cells past the 1,000th are left out");
    }
    if (column >= COLUMNS) continue;
    const cut = column + span > COLUMNS ? COLUMNS - column : null;
    column += span;
    element(w, cell, pre, cut);
  }
}

function startTag(el, colspan) {
  const attrs = el.attrs.map(([a, v]) => ` ${a}="${escape(a === 'colspan' && colspan != null ? String(colspan) : v)}"`).join('');
  return `<${el.tag}${attrs}>`;
}

/** Whether an element's own `style` keeps its whitespace; a canonical `style` holds no `;` in a value. */
function whiteSpace(attrs) {
  const style = attrs.find(([a]) => a === 'style')?.[1];
  for (const d of style?.split(';') ?? []) {
    const decl = d.replace(/^[\t\n\f\r ]+/, '');
    if (decl === 'white-space: pre') return true;
    if (decl === 'white-space: normal') return false;
  }
  return null;
}

/** Runs and text as one block lays them out (`Flow`): each run of whitespace one space, none at the block's start or
 * end or beside a line break, unless the whitespace is kept. */
function flow(nodes, pre, firstNewline) {
  const f = { out: '', pre, shown: false, space: null, firstNewline };
  const show = () => {
    if (f.space != null) { f.out = `${f.out.slice(0, f.space)} ${f.out.slice(f.space)}`; f.space = null; }
    f.shown = true;
  };
  const text = (t) => {
    if (f.pre) t = t.replace(/\r\n?/g, '\n');
    for (const c of t) {
      const first = f.firstNewline;
      f.firstNewline = false;
      if (first && c === '\n') continue;
      if ((c < ' ' && !isSpace(c)) || c === '\u007f') continue;
      if (f.pre) { show(); f.shown = c !== '\n'; f.out += ESCAPES[c] ?? c; }
      else if (isSpace(c)) { if (f.shown && f.space == null) f.space = f.out.length; }
      else { show(); f.out += ESCAPES[c] ?? c; }
    }
  };
  const node = (n) => {
    if (typeof n === 'string') { text(n); return; }
    f.firstNewline = false;
    if (n.tag === 'br') { f.space = null; f.shown = false; f.out += '<br>'; return; }
    if (n.tag === 'img') { show(); f.out += startTag(n, null); return; }
    if (!n.keep) { n.kids.forEach(node); return; }
    f.out += startTag(n, null);
    const outer = f.pre;
    f.pre = whiteSpace(n.attrs) ?? outer;
    n.kids.forEach(node);
    f.pre = outer;
    f.out += `</${n.tag}>`;
  };
  nodes.forEach(node);
  return f.out;
}
