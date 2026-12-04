import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { HOST_WEB_GLUE, bundleHostModule } from '../../web-js/glue.mjs';
import { ALWAYS_REAL, hostHelperSource } from './stand-ins.mjs';

const root = resolve(import.meta.dir, '../../..');
// As a page with popovers has it (glue.js, or a JS target page with a dialog, a menu or a popover: navigation.js
// `placePopovers`, `stampOpenings`).
export const navigationSource = await bundleHostModule(root, 'navigation.js') + 'placePopovers();\nstampOpenings();\n';
export const wasmSource = await bundleHostModule(root, 'glue.js');
const admissionSource = await bundleHostModule(root, 'grant-admission.js');

// Browser fixtures serve the same single modules that an app build ships.
export function hostFixtureFile(path, encoding) {
  const file = path instanceof URL ? fileURLToPath(path) : resolve(path);
  const source = file === resolve(root, 'host/web/glue.js') ? wasmSource
    : file === resolve(root, 'host/web/navigation.js') ? navigationSource
    : file === resolve(root, 'host/web/grant-admission.js') ? admissionSource : null;
  return source === null ? readFileSync(path, encoding)
    : encoding ? source : Buffer.from(source);
}

/** A browser fixture uses the web host's published module names. */
export function hostFixtureModule(name) {
  return name === 'navigation.js' || HOST_WEB_GLUE.includes(name)
    ? hostFixtureFile(resolve(root, 'host/web', name)) : null;
}

import '../../../scripts/installed.mjs';
import { parseSync } from 'rolldown/utils';

const pureDeclarations = new Map(ALWAYS_REAL.flatMap(file => {
  const source = hostHelperSource(file);
  return parseSync(file, source).program.body.flatMap(entry => {
    const declaration = entry.type === 'ExportNamedDeclaration' && entry.declaration;
    return declaration?.type === 'FunctionDeclaration'
      ? [[declaration.id.name, source.slice(declaration.start, declaration.end)]] : [];
  });
}));
const pureNames = new Set(pureDeclarations.keys());

function pureDependencies(source, declared = []) {
  const used = new Set();
  (function visit(node) {
    if (!node || typeof node !== 'object') return;
    if (node.type === 'Identifier' && pureNames.has(node.name) && !declared.includes(node.name)) used.add(node.name);
    for (const value of Object.values(node)) if (value && typeof value === 'object') visit(value);
  })(parseSync('fixture.js', source).program);
  return used.size ? [...used].map(name =>
    `var ${name} = typeof ${name} === 'function' ? ${name} : (${pureDeclarations.get(name)});`).join('\n') + '\n' : '';
}

/** Script-mode VMs have no import loader; their pure host imports keep the real implementation. */
export function glueScript(source) {
  const imports = parseSync('fixture.js', source).program.body.filter(entry => entry.type === 'ImportDeclaration'
    && ALWAYS_REAL.includes(entry.source.value.split('/').at(-1)));
  for (const entry of imports.reverse()) source = source.slice(0, entry.start) + source.slice(entry.end);
  return pureDependencies(source) + source;
}

// Bundle the module graph so the VM evaluates the same input handlers the page loads after paint.
export async function inputFixtureSource() {
  const entry = resolve(root, 'host/web/input-glue.js');
  const imports = parseSync(entry, readFileSync(entry, 'utf8')).program.body.filter(node =>
    node.type === 'ImportDeclaration' && !node.specifiers.length);
  for (const file of ['./prompt-glue.js', './alert-message.js']) {
    if (!imports.some(node => node.source.value === file)) throw new Error(`input glue must retain its ${file} side-effect import`);
  }
  const bundle = await Bun.build({ entrypoints: [entry], target: 'browser', format: 'iife' });
  if (!bundle.success) throw new AggregateError(bundle.logs, 'input fixture build failed');
  return bundle.outputs[0].text();
}

function walkPattern(pattern, bind, read) {
  if (!pattern) return;
  switch (pattern.type) {
    case 'Identifier': bind(pattern.name); break;
    case 'RestElement': walkPattern(pattern.argument, bind, read); break;
    case 'ArrayPattern':
      for (const element of pattern.elements) walkPattern(element, bind, read);
      break;
    case 'ObjectPattern':
      for (const property of pattern.properties) {
        if (property.computed) read?.(property.key);
        walkPattern(property.type === 'RestElement' ? property : property.value, bind, read);
      }
      break;
    case 'AssignmentPattern':
      walkPattern(pattern.left, bind, read);
      read?.(pattern.right);
      break;
  }
}

function declarationMap(source) {
  const parsed = parseSync('glue.js', source);
  if (parsed.errors.length) throw new Error(`glue.js fixture: ${JSON.stringify(parsed.errors)}`);
  const declarations = new Map(), imports = new Set(), destructured = new Set();
  for (const entry of parsed.program.body) {
    const statement = entry.type === 'ExportNamedDeclaration' || entry.type === 'ExportDefaultDeclaration' ? entry.declaration : entry;
    if (!statement) continue;
    if (statement.type === 'ImportDeclaration') for (const specifier of statement.specifiers) imports.add(specifier.local.name);
    if ((statement.type === 'FunctionDeclaration' || statement.type === 'ClassDeclaration') && statement.id) {
      declarations.set(statement.id.name, { node: statement, code: source.slice(statement.start, statement.end) });
    }
    if (statement.type === 'VariableDeclaration') for (const declaration of statement.declarations) {
      if (declaration.id.type === 'Identifier') declarations.set(declaration.id.name, {
        node: declaration.init, code: `${statement.kind} ${source.slice(declaration.start, declaration.end)};`,
      });
      else walkPattern(declaration.id, name => destructured.add(name));
    }
  }
  return { declarations, imports, destructured };
}

function requireDeclaration(declarations, name) {
  if (!declarations.has(name)) throw new Error(`glue.js fixture: missing declaration ${name}`);
  return declarations.get(name);
}

// Select declarations, not text between neighbouring functions: a new neighbour
// must not silently become part of a fixture's scope.
export function glueDeclarations(source, names) {
  const { declarations } = declarationMap(source);
  const geometry = names.includes('refresh') || names.includes('refreshSymbols')
    ? readFileSync(resolve(root, 'host/web/symbol-geometry.js'), 'utf8').replaceAll('export function ', 'function ') : '';
  const selected = names.map(name => requireDeclaration(declarations, name).code).join('\n');
  return geometry + pureDependencies(selected, names) + selected;
}

function freeReferences(root) {
  const references = [];
  function scope(parent, variable = false) {
    const bindings = new Set();
    return { parent, bindings, vars: variable ? bindings : parent.vars };
  }
  function bind(pattern, frame, bindings = frame.bindings) {
    walkPattern(pattern, name => bindings.add(name), expression => visit(expression, frame));
  }
  function visit(node, frame) {
    if (!node?.type) return;
    switch (node.type) {
      case 'Identifier': references.push({ name: node.name, frame }); return;
      case 'FunctionDeclaration':
      case 'FunctionExpression':
      case 'ArrowFunctionExpression': {
        // An `export default` declaration may have no name.
        if (node.type === 'FunctionDeclaration' && node.id) frame.bindings.add(node.id.name);
        const params = scope(frame);
        if (node.id) params.bindings.add(node.id.name);
        if (node.type !== 'ArrowFunctionExpression') params.bindings.add('arguments');
        for (const param of node.params) bind(param, params);
        visit(node.body, scope(params, true));
        return;
      }
      case 'ClassDeclaration':
      case 'ClassExpression':
        if (node.type === 'ClassDeclaration' && node.id) frame.bindings.add(node.id.name);
        frame = scope(frame);
        if (node.id) frame.bindings.add(node.id.name);
        visit(node.superClass, frame);
        visit(node.body, frame);
        return;
      case 'VariableDeclaration':
        for (const declaration of node.declarations) {
          bind(declaration.id, frame, node.kind === 'var' ? frame.vars : frame.bindings);
          visit(declaration.init, frame);
        }
        return;
      case 'CatchClause':
        frame = scope(frame);
        bind(node.param, frame);
        visit(node.body, frame);
        return;
      case 'SwitchStatement':
        visit(node.discriminant, frame);
        frame = scope(frame);
        for (const branch of node.cases) visit(branch, frame);
        return;
      case 'BlockStatement':
      case 'ForStatement':
      case 'ForInStatement':
      case 'ForOfStatement': frame = scope(frame); break;
      case 'StaticBlock': frame = scope(frame, true); break;
      case 'MemberExpression':
        visit(node.object, frame);
        if (node.computed) visit(node.property, frame);
        return;
      case 'Property':
      case 'MethodDefinition':
      case 'PropertyDefinition':
      case 'AccessorProperty':
        if (node.computed) visit(node.key, frame);
        visit(node.value, frame);
        return;
      case 'LabeledStatement': visit(node.body, frame); return;
      case 'BreakStatement':
      case 'ContinueStatement':
      case 'MetaProperty': return;
    }
    for (const value of Object.values(node)) {
      if (Array.isArray(value)) for (const child of value) visit(child, frame);
      else visit(value, frame);
    }
  }
  visit(root, scope(null, true));
  const free = new Set();
  // Resolve after the walk so that declarations later in a scope also bind earlier references.
  for (const { name, frame } of references) {
    let owner = frame;
    while (owner && !owner.bindings.has(name)) owner = owner.parent;
    if (!owner) free.add(name);
  }
  return free;
}

// `names`' declarations with every module declaration they read, in source order, so a fixture runs them over the
// module's own state and guards, and a name they come to read needs no teaching. `supplied`: the bindings the fixture
// declares around them, its doubles and what its page imports; a read of an import outside it throws, naming the reader.
export function glueClosure(source, names, supplied = []) {
  const { declarations, imports, destructured } = declarationMap(source);
  const selected = new Set(), external = new Set(supplied);
  function select(name) {
    if (external.has(name) || selected.has(name)) return;
    selected.add(name);
    for (const read of freeReferences(declarations.get(name).node)) {
      if (external.has(read)) continue;
      if (imports.has(read)) throw new Error(`glue.js fixture: ${name} reads the import ${read}: supply it`);
      else if (destructured.has(read)) throw new Error(`glue.js fixture: ${name} reads the destructured binding ${read}: supply it`);
      else if (declarations.has(read)) select(read);
    }
  }
  for (const name of names) {
    requireDeclaration(declarations, name);
    select(name);
  }
  return [...declarations].filter(([name]) => selected.has(name)).map(([, declaration]) => declaration.code).join('\n');
}

// For a page served beside `source` that runs `text`, taken from it, over the real modules. `code`: the source's import
// declarations narrowed to the bindings the text reads, so an import the source comes to read arrives with it.
// `names`: those bindings, which `glueStandIns` takes as `imported`. `modules`: the specifiers of the modules the page
// serves, when it cannot serve them all. An import from any other is not taken, and the page binds its name itself.
export function glueImports(source, text, modules) {
  const parsed = parseSync('fixture.js', text);
  if (parsed.errors.length) throw new Error(`glue.js fixture: the text does not parse: ${parsed.errors[0].message}`);
  const read = freeReferences(parsed.program), names = [], declarations = [];
  for (const entry of parseSync('glue.js', source).program.body) {
    if (entry.type !== 'ImportDeclaration' || modules && !modules.includes(entry.source.value)) continue;
    const taken = entry.specifiers.filter(specifier => read.has(specifier.local.name));
    const written = specifier => source.slice(specifier.start, specifier.end), from = `from ${source.slice(entry.source.start, entry.source.end)};`;
    // A default or a namespace specifier stands outside the braces the named ones share.
    const named = taken.filter(specifier => specifier.type === 'ImportSpecifier');
    for (const specifier of taken) if (specifier.type !== 'ImportSpecifier') declarations.push(`import ${written(specifier)} ${from}`);
    if (named.length) declarations.push(`import { ${named.map(written).join(', ')} } ${from}`);
    names.push(...taken.map(specifier => specifier.local.name));
  }
  return { names, code: declarations.join('\n') };
}

// Inert stand-ins for the module bindings of glue.js that `names`' declarations read, for a page that runs them: the
// page declares its own doubles and the declarations in a block under these, so a binding the glue comes to read is
// one that does nothing, not a ReferenceError the fixture must be taught. A stand-in is any function or object: called
// or read it gives itself, iterated nothing, awaited itself. `imported`: what the page imports beside them, at their scope.
export function glueStandIns(source, names, imported = []) {
  const top = new Set();
  for (const entry of parseSync('glue.js', source).program.body) {
    const statement = entry.type === 'ExportNamedDeclaration' ? entry.declaration : entry;
    if (statement?.id?.name) top.add(statement.id.name);
    if (statement?.type === 'VariableDeclaration') for (const d of statement.declarations) if (d.id.type === 'Identifier') top.add(d.id.name);
    if (entry.type === 'ImportDeclaration') for (const s of entry.specifiers) top.add(s.local.name);
  }
  const read = new Set();
  (function visit(node) {
    if (!node || typeof node !== 'object') return;
    if (node.type === 'Identifier' && top.has(node.name) && !pureNames.has(node.name) && !names.includes(node.name) && !imported.includes(node.name)) read.add(node.name);
    for (const value of Object.values(node)) if (value && typeof value === 'object') visit(value);
  })(parseSync('glue.js', glueDeclarations(source, names)).program);
  return "const standIn = new Proxy(function () {}, { get: (_, k) => k === Symbol.iterator ? function* () {} : k === 'then' || typeof k === 'symbol' ? undefined : standIn, apply: () => standIn });\n"
    + (read.size ? `const ${[...read].map(name => `${name} = standIn`).join(', ')};\n` : '');
}

export function checkedGlueCall(call) {
  return (...args) => {
    try { return call(...args); }
    catch (error) {
      if (error instanceof ReferenceError) throw new Error(`glue.js fixture: supply the module binding used by ${call.name}: ${error.message}`, { cause: error });
      throw error;
    }
  };
}

export function glueCase(source, name) {
  const parsed = parseSync('glue.js', source);
  let found;
  function visit(node) {
    if (!node || typeof node !== 'object') return;
    if (node.type === 'SwitchCase' && node.test?.value === name) {
      found = source.slice(node.start, node.end);
      const start = node.consequent[0]?.start ?? node.end;
      const statements = source.slice(start, node.end), dependencies = pureDependencies(statements);
      if (dependencies.trim()) found = source.slice(node.start, start) + `{\n${dependencies}${statements}\n}`;
      return;
    }
    for (const value of Object.values(node)) {
      if (Array.isArray(value)) value.forEach(visit);
      else if (value && typeof value === 'object') visit(value);
    }
  }
  visit(parsed.program);
  if (!found) throw new Error(`glue.js fixture: missing case ${name}`);
  return found;
}

// The symbol rules and their registered properties for fixtures that omit the shell.
export function symbolSheet() {
  const shell = readFileSync(resolve(root, 'host/web/index.html'), 'utf8');
  const lines = shell.split('\n').filter(line =>
    /^  @property --exact-(?:tint|tint-size|object-position|symbol-(?:mask|fit|position)) /.test(line)
    || /^  :where\(#exact-root[ )] ?img\[data-symbol-(?:path|file)\]/.test(line)
    || line.startsWith('  @media (forced-colors: active) { #exact-root#exact-root img:is([data-exact-tinted], [data-symbol-path])'));
  if (lines.length !== 12) throw new Error(`symbol fixture: the shell's symbol rules moved (${lines.length} of 12 lines found)`);
  return lines.join('\n');
}

// Select a nested expression or statement without depending on the printer's layout.
export function glueNode(source, select) {
  let found;
  function visit(node) {
    if (found || !node || typeof node !== 'object') return;
    found = select(node);
    if (found) return;
    for (const value of Object.values(node)) {
      if (Array.isArray(value)) value.forEach(visit);
      else if (value && typeof value === 'object') visit(value);
    }
  }
  visit(parseSync('glue.js', source).program);
  if (!found) throw new Error('glue.js fixture: missing selected node');
  return source.slice(found.start, found.end);
}
