// A build's own files named by their content (LLP 1153.004): a file the build makes, which only the build, a renderer
// or code the build bundles names, is written as `<stem>-<hash>.<ext>`, and a host may keep it for good. `routes.json`
// `files` maps each such file from the name it had (a chunk, which had none, from its own) to the name it is written as.
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import { resolve, sep } from 'node:path';
import { gzipSync } from 'node:zlib';
import '../../scripts/installed.mjs';
import { rolldown } from 'rolldown';
import { parseSync, Visitor } from 'rolldown/utils';

const insertHash = (name, hash) => {
  const slash = name.lastIndexOf('/'), dot = name.lastIndexOf('.');
  return dot > slash + 1 ? `${name.slice(0, dot)}-${hash}${name.slice(dot)}` : `${name}-${hash}`;
};

/** `name` with the first 8 base64url characters of `bytes`' SHA-256 before its extension: 48 bits, as Rolldown's
 * `[hash]`. Extensionless names and leading-dot basenames take the suffix at the end. */
export function contentName(name, bytes) {
  return insertHash(name, createHash('sha256').update(bytes).digest('base64url').slice(0, 8));
}

const isSafeAssetSegments = (segments) => segments.length >= 2 && segments[0] === 'assets'
  && segments.every((s, i) => s.length > 0 && s !== '.' && s !== '..' && !s.includes('\\') && !s.includes('\0') && (i === 0 || !s.startsWith('.')));

function parseAssetRef(raw) {
  if (typeof raw !== 'string' || !raw.includes('assets/')) return null;
  const q = raw.search(/[?#]/), base = q < 0 ? raw : raw.slice(0, q), suffix = q < 0 ? '' : raw.slice(q);
  const match = /^(\.\/|\/)?(assets\/.+)$/.exec(base);
  if (!match) return null;
  const prefix = match[1] ?? '', encoded = match[2];
  if (!isSafeAssetSegments(encoded.split('/'))) return null;
  let decoded;
  try { decoded = decodeURIComponent(encoded); } catch { return null; }
  if (!isSafeAssetSegments(decoded.split('/')) || /\.html?$/i.test(decoded)) return null;
  return { prefix, encoded, decoded, suffix };
}

/** No-op asset hasher for `--serve-frame` builds whose `/assets/` are served live from `appDir`. */
export const noopAssetHasher = () => ({ hash: () => null, rewrite: (v) => v });

/** Lazily content-hash author files under `out/assets/` while keeping their fixed-name copies on disk (LLP 1153.004).
 * Each hashed copy is written beside the original and recorded in `contentFiles` (`routes.json` `files`) so hosts serve
 * it as `immutable` while fixed-name paths keep working with `no-cache`. */
export function createAssetHasher(out, contentFiles) {
  const cache = new Map();
  let rootChecked = false, assetsRoot = null;
  const ensure = (decoded) => {
    if (cache.has(decoded)) return cache.get(decoded);
    if (!rootChecked) {
      rootChecked = true;
      const dir = resolve(out, 'assets');
      assetsRoot = existsSync(dir) ? realpathSync(dir) : null;
    }
    if (!assetsRoot) { cache.set(decoded, null); return null; }
    const src = resolve(out, decoded);
    if (!statSync(src, { throwIfNoEntry: false })?.isFile() || !realpathSync(src).startsWith(assetsRoot + sep)) {
      cache.set(decoded, null);
      return null;
    }
    const bytes = readFileSync(src);
    const hash = createHash('sha256').update(bytes).digest('base64url').slice(0, 8);
    const hashed = insertHash(decoded, hash);
    const dst = resolve(out, hashed);
    if (existsSync(dst) && !readFileSync(dst).equals(bytes)) {
      cache.set(decoded, null);
      return null;
    }
    if (!existsSync(dst)) writeFileSync(dst, bytes);
    contentFiles[decoded] = hashed;
    const entry = { rel: decoded, hashed, hash };
    cache.set(decoded, entry);
    return entry;
  };
  return {
    hash(raw) {
      const ref = parseAssetRef(raw);
      return ref ? ensure(ref.decoded) : null;
    },
    rewrite(raw) {
      const ref = parseAssetRef(raw);
      if (!ref) return raw;
      const entry = ensure(ref.decoded);
      if (!entry) return raw;
      const path = ref.encoded === ref.decoded ? entry.hashed : entry.hashed.split('/').map(encodeURIComponent).join('/');
      return `${ref.prefix}${path}${ref.suffix}`;
    },
  };
}

/** Rewrite static `assets/` references inside CSS `url(...)` functions, skipping comments and other strings. */
export function rewriteCssAssets(css, assets) {
  if (!css || !css.includes('assets/')) return css;
  let out = '', kept = 0, i = 0;
  const n = css.length;
  const skipString = (q) => {
    i++;
    while (i < n && css[i] !== q) i += css[i] === '\\' ? 2 : 1;
    if (i < n) i++;
  };
  while (i < n) {
    const c = css[i];
    if (c === '/' && css[i + 1] === '*') {
      const end = css.indexOf('*/', i + 2);
      i = end < 0 ? n : end + 2;
    } else if (c === '"' || c === "'") {
      skipString(c);
    } else if ((c === 'u' || c === 'U') && /^url\(/i.test(css.slice(i, i + 4)) && (i === 0 || !/[A-Za-z0-9_-]/.test(css[i - 1]))) {
      i += 4;
      while (i < n && /\s/.test(css[i])) i++;
      if (i < n && (css[i] === '"' || css[i] === "'")) {
        const q = css[i], start = i + 1;
        skipString(q);
        const end = i - 1;
        if (end >= start && css[end] === q) {
          const raw = css.slice(start, end);
          if (!raw.includes('\\')) {
            const next = assets.rewrite(raw);
            if (next !== raw) { out += css.slice(kept, start) + next; kept = end; }
          }
        }
      } else {
        const start = i;
        while (i < n && !/[\s)]/.test(css[i])) i += css[i] === '\\' ? 2 : 1;
        const raw = css.slice(start, i);
        if (raw && !raw.includes('\\')) {
          const next = assets.rewrite(raw);
          if (next !== raw) { out += css.slice(kept, start) + next; kept = i; }
        }
      }
    } else {
      i++;
    }
  }
  return kept ? out + css.slice(kept) : css;
}

/** Rewrite static `assets/` `href` attributes on `<link>` tags (font preloads and app icons). */
export function rewriteHtmlHrefAssets(html, assets) {
  if (!html || !html.includes('assets/')) return html;
  return html.replace(/(<link\b[^>]*?\bhref=)(["'])([^"']+)\2/gi, (match, before, quote, href) => {
    const decoded = href.replace(/&amp;/g, '&');
    const next = assets.rewrite(decoded);
    return next === decoded ? match : `${before}${quote}${next.replace(/&/g, '&amp;')}${quote}`;
  });
}

/** Rewrite `assets/` icon and screenshot URLs in a web app manifest, respecting non-root `siteBase`. */
export function rewriteManifestAssets(manifest, assets, siteBase = '/') {
  const rewriteSrc = (src) => {
    if (typeof src !== 'string') return src;
    if (siteBase !== '/' && src.startsWith(siteBase)) {
      const rest = src.slice(siteBase.length), next = assets.rewrite(rest);
      return next === rest ? src : siteBase + next;
    }
    return assets.rewrite(src);
  };
  const mapIcons = (list) => list?.map((entry) => (entry && typeof entry.src === 'string' ? { ...entry, src: rewriteSrc(entry.src) } : entry));
  return {
    ...manifest,
    ...(manifest.icons ? { icons: mapIcons(manifest.icons) } : {}),
    ...(manifest.screenshots ? { screenshots: mapIcons(manifest.screenshots) } : {}),
    ...(manifest.shortcuts ? { shortcuts: manifest.shortcuts.map((s) => (s?.icons ? { ...s, icons: mapIcons(s.icons) } : s)) } : {}),
  };
}

/** Attach content-hashed fetch URLs as a 4th element on `sounds.flag` rows so `sounds.js` keeps authored names for
 * lookup and journaling while fetching immutable URLs. */
export function rewriteSoundTable(rawJson, assets) {
  const rows = JSON.parse(rawJson);
  let changed = false;
  const next = rows.map((row) => {
    const hashed = assets.rewrite(row[0]);
    if (hashed === row[0]) return row;
    changed = true;
    return [row[0], row[1], row[2], hashed];
  });
  return changed ? JSON.stringify(next) : rawJson;
}

const isMediaAttr = (tag, prop) => (prop === 'src' && (tag === 'img' || tag === 'video' || tag === 'audio'))
  || (prop === 'poster' && tag === 'video')
  || (prop === 'mediaArtwork' && (tag === 'video' || tag === 'audio'));

const propKey = (prop) => (prop.key?.type === 'Literal' ? String(prop.key.value) : prop.key?.type === 'Identifier' && !prop.computed ? prop.key.name : null);

/** Collect `{ 'assets/...': '<hash>' }` for non-HTML `assets/` files referenced by media elements in compiled `app.js`
 * (including mount-template parameters and dynamic `P` bindings), leaving non-media paths untouched. */
export function collectMediaAssetHashes(planCode, assets) {
  if (!planCode || !planCode.includes('assets/')) return null;
  const program = parseSync('app.js', planCode).program;
  const candidates = new Set(), paramSinks = new Set(), excludedLiterals = new Set();
  const calls = [], allStrings = [];
  let hasDynamicMedia = false;

  const isStaticStringExpr = (node) => {
    if (!node) return false;
    if (node.type === 'Literal') return typeof node.value === 'string' || node.value === null;
    if (node.type === 'TemplateLiteral') return node.expressions.length === 0;
    if (node.type === 'ConditionalExpression') return isStaticStringExpr(node.consequent) && isStaticStringExpr(node.alternate);
    if (node.type === 'LogicalExpression') return isStaticStringExpr(node.left) && isStaticStringExpr(node.right);
    return false;
  };
  const collectExprStrings = (node, into = candidates) => {
    if (!node || typeof node !== 'object') return;
    if (node.type === 'Literal' && typeof node.value === 'string') { into.add(into === excludedLiterals ? node.start : node.value); return; }
    if (node.type === 'TemplateLiteral' && node.expressions.length === 0 && node.quasis[0]?.value?.cooked != null) {
      into.add(into === excludedLiterals ? node.start : node.quasis[0].value.cooked);
      return;
    }
    for (const k in node) {
      const v = node[k];
      if (Array.isArray(v)) for (const item of v) collectExprStrings(item, into);
      else if (v && typeof v === 'object' && typeof v.type === 'string') collectExprStrings(v, into);
    }
  };

  const scopes = [{ name: null, params: new Map(), vars: new Map() }];
  const lookupVar = (name) => {
    for (let i = scopes.length - 1; i >= 0; i--) if (scopes[i].vars.has(name)) return scopes[i].vars.get(name);
    return undefined;
  };
  const currentFn = () => {
    for (let i = scopes.length - 1; i >= 0; i--) if (scopes[i].name) return scopes[i];
    return null;
  };

  const walk = (node, parentVarName = null) => {
    if (!node || typeof node !== 'object') return;
    if (node.type === 'Literal' && typeof node.value === 'string') {
      allStrings.push([node.start, node.value]);
      return;
    }
    if (node.type === 'TemplateLiteral' && node.expressions.length === 0 && node.quasis[0]?.value?.cooked != null) {
      allStrings.push([node.start, node.quasis[0].value.cooked]);
      return;
    }
    if (node.type === 'FunctionDeclaration' || node.type === 'FunctionExpression' || node.type === 'ArrowFunctionExpression') {
      const fnName = node.id?.name ?? parentVarName;
      const params = new Map();
      for (let i = 0; i < (node.params?.length ?? 0); i++) if (node.params[i]?.type === 'Identifier') params.set(node.params[i].name, i);
      scopes.push({ name: fnName, params, vars: new Map() });
      walk(node.body);
      scopes.pop();
      return;
    }
    if (node.type === 'VariableDeclarator') {
      const varName = node.id?.type === 'Identifier' ? node.id.name : null;
      if (varName && node.init?.type === 'CallExpression' && node.init.callee?.type === 'Identifier' && node.init.callee.name === 'h'
        && node.init.arguments[1]?.type === 'Literal' && typeof node.init.arguments[1].value === 'string') {
        scopes.at(-1).vars.set(varName, node.init.arguments[1].value);
      }
      walk(node.id);
      walk(node.init, varName);
      return;
    }
    if (node.type === 'CallExpression' && node.callee?.type === 'Identifier') {
      const callee = node.callee.name;
      const enclosing = currentFn();
      if (callee === 'h' && node.arguments[1]?.type === 'Literal' && typeof node.arguments[1].value === 'string' && node.arguments[3]?.type === 'ObjectExpression') {
        const tag = node.arguments[1].value;
        for (const prop of node.arguments[3].properties) {
          if (prop.type !== 'Property') continue;
          const key = propKey(prop);
          if (!key) continue;
          if (isMediaAttr(tag, key)) {
            if (prop.value?.type === 'Literal' && typeof prop.value.value === 'string') candidates.add(prop.value.value);
            else if (prop.value?.type === 'Identifier' && enclosing?.params.has(prop.value.name)) paramSinks.add(`${enclosing.name}\0${enclosing.params.get(prop.value.name)}`);
            else hasDynamicMedia = true;
          } else if ((tag === 'iframe' && key === 'src') || key === 'href' || key.startsWith('data-datatransfer')) {
            if (prop.value?.type === 'Literal') excludedLiterals.add(prop.value.start);
          }
        }
      } else if (callee === 'P' && node.arguments[1]?.type === 'Literal' && typeof node.arguments[1].value === 'string') {
        const prop = node.arguments[1].value;
        const elTag = node.arguments[0]?.type === 'Identifier' ? lookupVar(node.arguments[0].name) : undefined;
        const target = prop === 'poster' || prop === 'mediaArtwork' ? elTag === undefined || elTag === 'video' || elTag === 'audio'
          : prop === 'src' ? elTag === 'img' || elTag === 'video' || elTag === 'audio' || (elTag === undefined && node.arguments[0]?.type !== 'Literal') : false;
        if (target) {
          const fn = node.arguments[2];
          collectExprStrings(fn);
          const body = fn?.type === 'ArrowFunctionExpression' || fn?.type === 'FunctionExpression' ? fn.body : fn;
          if (!isStaticStringExpr(body)) hasDynamicMedia = true;
        }
      } else if (callee === 'hd') {
        for (const arg of node.arguments) collectExprStrings(arg, excludedLiterals);
      } else {
        calls.push({ callee, args: node.arguments, enclosing });
      }
    }
    for (const k in node) {
      if (k === 'start' || k === 'end') continue;
      const v = node[k];
      if (Array.isArray(v)) for (const item of v) walk(item);
      else if (v && typeof v === 'object' && typeof v.type === 'string') walk(v);
    }
  };
  walk(program);

  for (let grew = true; grew;) {
    grew = false;
    for (const call of calls) {
      for (let i = 0; i < call.args.length; i++) {
        if (!paramSinks.has(`${call.callee}\0${i}`)) continue;
        const arg = call.args[i];
        if (arg?.type === 'Literal' && typeof arg.value === 'string') candidates.add(arg.value);
        else if (arg?.type === 'Identifier' && call.enclosing?.params.has(arg.name)) {
          const key = `${call.enclosing.name}\0${call.enclosing.params.get(arg.name)}`;
          if (!paramSinks.has(key)) { paramSinks.add(key); grew = true; }
        } else {
          hasDynamicMedia = true;
        }
      }
    }
  }

  if (hasDynamicMedia) {
    for (const [start, value] of allStrings) if (!excludedLiterals.has(start)) candidates.add(value);
  }

  const hashes = {};
  for (const raw of candidates) {
    const entry = assets.hash(raw);
    if (entry) hashes[entry.rel] = entry.hash;
  }
  return Object.keys(hashes).length ? hashes : null;
}

/** A Rolldown plugin that writes each renamed file's new name where one of Exact's own modules (`own(id)`) names it: a
 * string literal that is its old name, with or without `./`, as the first argument of `new URL(…)`, `import(…)`, or a
 * call to `fetch`, `load` or `__files`, the calls the runtime names its files in. It reads the module's syntax, so a
 * string that only spells a name or a call is left as it is: a generated module embeds author values (an app's id, a
 * launch service's config). Rolldown then names each chunk from bytes that hold the new names. The names are read now,
 * before the bundle names the entry. */
export function contentNames(files, own) {
  const names = Object.keys(files);
  if (!names.length) return { name: 'exact-content-names' };
  const CALLS = new Set(['fetch', 'load', '__files']);
  return { name: 'exact-content-names', transform(code, id) {
    if (!own(id) || !names.some(name => code.includes(name))) return null;
    const edits = [];
    const named = node => {
      const name = node?.type === 'Literal' && typeof node.value === 'string' ? node.value.replace(/^\.\//, '') : null;
      if (name !== null && Object.hasOwn(files, name)) edits.push([node.start, node.end, `${code[node.start]}${node.value.slice(0, -name.length)}${files[name]}${code[node.start]}`]);
    };
    new Visitor({
      NewExpression: node => { if (node.callee.type === 'Identifier' && node.callee.name === 'URL') named(node.arguments[0]); },
      ImportExpression: node => named(node.source),
      CallExpression: node => {
        const callee = node.callee.type === 'MemberExpression' && !node.callee.computed ? node.callee.property : node.callee;
        if (callee.type === 'Identifier' && CALLS.has(callee.name)) named(node.arguments[0]);
      },
    }).visit(parseSync(id, code).program);
    let renamed = code;
    for (const [from, to, literal] of edits.sort((a, b) => b[0] - a[0])) renamed = renamed.slice(0, from) + literal + renamed.slice(to);
    return edits.length ? renamed : null;
  } };
}

/** The name the build at `dist` writes the file `name` under: its content name, or `name` itself when the file keeps its
 * name or the build has no table. */
export function builtFile(dist, name) {
  const table = resolve(dist, 'routes.json');
  return (existsSync(table) && JSON.parse(readFileSync(table, 'utf8')).files?.[name]) || name;
}

/** Split the browser's copy of the compiled strings initializer only when the other tables save a request's worth.
 * Read its argument from the program's syntax: a translation can contain any of the program's punctuation. */
export function splitLanguages(plan, files, out) {
  if (!plan.includes('strings([[')) return null;
  const {body} = parseSync('app.js', plan).program;
  const app = body.find(node => node.type === 'ExportDefaultDeclaration').declaration;
  const init = app.body.body.find(node => node.expression?.callee?.name === 'strings')?.expression.arguments[0];
  if (!init || init.elements.length < 2) return null;
  const others = plan.slice(init.elements[1].start, init.end - 1);
  if (gzipSync('[' + others + ']').length < 4096) return null;
  const rows = JSON.parse(plan.slice(init.start, init.end));
  for (const row of rows.slice(1)) {
    const name = `strings-${row[0]}.json`, bytes = JSON.stringify(row[2]);
    row[2] = files[name] = contentName(name, bytes);
    writeFileSync(resolve(out, row[2]), bytes);
  }
  let page = plan.slice(0, init.start) + 'languageTables' + plan.slice(init.end);
  const choice = body.find(node => node.type === 'ImportDeclaration' && node.source.value === './chosen.js');
  if (choice) page = page.slice(0, choice.source.start) + '"./chosen-language.js"' + page.slice(choice.source.end);
  return {
    page: page + '\nexport const languageTables=' + JSON.stringify(rows) + ';\n',
    choosesLocale: !!choice,
    names: rows.map(([name, , file]) => [name, typeof file === 'string' ? file : null]),
  };
}

/** The shell and both renderers carry this script among their CSP-hashed head entries. It is bundled from `gen`'s
 * modules, which a release has gated by then (build.mjs), so a release's head keeps no read of a drive's `locale`
 * (language-assets.js `hostLanguage`; LLP 1069.007 D2). */
export async function languageHead(gen, names, storage, entry) {
  const input = resolve(gen, 'language-head.js');
  writeFileSync(input, `import {languageHead} from './language-assets.js'; languageHead(${JSON.stringify(names)},${JSON.stringify(storage)},${JSON.stringify('./' + entry)});`);
  const build = await rolldown({ input, tsconfig: false, treeshake: { moduleSideEffects: false } });
  try {
    const {output} = await build.generate({format: 'iife', minify: true, codeSplitting: false});
    return `<script>${output[0].code.trim()}</script>\n`;
  } finally { await build.close(); }
}

// HTML Living Standard §13.2.5 ("Script data state" through "Script data double escape end state"): `<!--` enters
// script-data escaped state where a later `<script` prevents `</script>` from ending the element (scripts/web-head.mjs).
const SCRIPT_DATA_TAG = /<(?=!--|\/script[\t\n\f\r />])/gi;

/** Neutralize HTML script-data hazards (`<!--` and `</script`) inside JS strings, untagged templates, and regexes so
 * the minified entry chunk is safe verbatim inside `<script type="module">` and matches its on-disk bytes. */
export function safeInlineScript(code, fileName = 'app.js') {
  SCRIPT_DATA_TAG.lastIndex = 0;
  if (!SCRIPT_DATA_TAG.test(code)) return code;
  const edits = [];
  const escapeRange = (from, to) => {
    const slice = code.slice(from, to);
    SCRIPT_DATA_TAG.lastIndex = 0;
    if (!SCRIPT_DATA_TAG.test(slice)) return;
    edits.push([from, to, slice.replace(SCRIPT_DATA_TAG, (_, offset) => {
      let slashes = 0;
      for (let i = offset - 1; i >= 0 && slice[i] === '\\'; i--) slashes++;
      return slashes % 2 ? 'x3c' : '\\x3c';
    })]);
  };
  const tagged = new Set();
  new Visitor({
    TaggedTemplateExpression: node => { if (node.quasi) tagged.add(node.quasi); },
    Literal: node => {
      if (typeof node.value === 'string') escapeRange(node.start + 1, node.end - 1);
      else if (node.regex) escapeRange(node.start + 1, node.end);
    },
    TemplateLiteral: node => {
      if (tagged.has(node)) return;
      for (const q of node.quasis) escapeRange(q.start, q.end);
    },
  }).visit(parseSync(fileName, code).program);
  let out = code;
  for (const [from, to, rep] of edits.sort((a, b) => b[0] - a[0])) out = out.slice(0, from) + rep + out.slice(to);
  SCRIPT_DATA_TAG.lastIndex = 0;
  if (SCRIPT_DATA_TAG.test(out)) throw new Error(`${fileName}: inline script still contains an HTML script-data tag`);
  return out;
}

/** A Rolldown plugin that rewrites the entry chunk for `--inline` after minification so disk and inline bytes match. */
export function inlineScript() {
  return { name: 'exact-inline-script', generateBundle(_, bundle) {
    for (const chunk of Object.values(bundle)) {
      if (chunk.type === 'chunk' && chunk.isEntry) chunk.code = safeInlineScript(chunk.code, chunk.fileName);
    }
  } };
}
