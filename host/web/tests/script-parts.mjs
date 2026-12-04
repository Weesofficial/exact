// A script that starts its work when it is imported, as a dev loop does, cannot be imported by its tests: they run
// parts of its text with doubles around them. One rule gives a part its names. A name the part reads is one its test
// binds, one of the script's imports that the test's file lets its parts read as the script does, or one of the
// language's. A part that reads any other name is refused before it runs, by name. So a name the script comes to
// read is not found as a ReferenceError on whichever path a test reaches first, and an import a test doubles does
// not arrive as the real one when the script renames it.
import { readFileSync } from 'node:fs';
import { basename, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import '../../../scripts/installed.mjs';
import { parseSync } from 'rolldown/utils';
import { freeReferences, walkPattern } from './free-references.mjs';

// The names a part may read unbound: the globals of a context nothing was added to. Bun puts `console` in one too,
// which is the host's, and a test binds it as it binds a timer or `process`.
const LANGUAGE = new Set(runInNewContext('Object.getOwnPropertyNames(globalThis)'));
LANGUAGE.delete('console');

function parsed(name, text, what) {
  const result = parseSync(name, text);
  if (result.errors.length) throw new Error(`${name}: ${what} does not parse: ${result.errors[0].message}`);
  return result.program;
}

/** Bindings for the script's functions that a part names on a path its test does not take: calling one fails the test. */
export const unreached = (...names) => Object.fromEntries(names.map(name =>
  [name, () => { throw new Error(`${name} is called, which its test bound as unreached`); }]));

/** The script at `url`, for a test that runs parts of it. `takes` names the imports of the script that its parts read
 * as the script does; only their modules are imported here, and the script is not. */
export async function scriptParts(url, takes = []) {
  const file = fileURLToPath(url), name = basename(file), source = readFileSync(file, 'utf8');
  const line = offset => source.slice(0, offset).split('\n').length;
  // Each imported name's module, and its read of that module if `takes` names it. Each name the script's top level
  // declares: its line, and the declaration's text when the name has one to itself. Each name the script exports
  // from a list, and what it names.
  const imports = new Map(), declared = new Map(), listed = new Map();
  for (const entry of parsed(name, source, 'the script').body) {
    if (entry.type === 'ImportDeclaration') {
      const from = entry.source.value, taken = entry.specifiers.filter(specifier => takes.includes(specifier.local.name));
      for (const specifier of entry.specifiers) imports.set(specifier.local.name, { from });
      const module = taken.length ? await import(Bun.resolveSync(from, dirname(file))) : null;
      for (const specifier of taken) {
        const exported = specifier.type === 'ImportDefaultSpecifier' ? 'default'
          : specifier.type === 'ImportSpecifier' ? specifier.imported.name ?? specifier.imported.value : null;
        if (exported !== null && !(exported in module)) throw new Error(`${name}: ${from} exports no ${exported}`);
        imports.get(specifier.local.name).read = exported === null ? () => module : () => module[exported];
      }
      continue;
    }
    for (const specifier of entry.type === 'ExportNamedDeclaration' ? entry.specifiers : []) {
      listed.set(specifier.exported.name ?? specifier.exported.value, { local: entry.source ? null : specifier.local.name ?? specifier.local.value, line: line(specifier.start) });
    }
    const statement = entry.type === 'ExportNamedDeclaration' || entry.type === 'ExportDefaultDeclaration' ? entry.declaration : entry;
    if (statement?.type === 'VariableDeclaration') {
      for (const declaration of statement.declarations) {
        const code = declaration.id.type === 'Identifier' ? `${statement.kind} ${source.slice(declaration.start, declaration.end)};` : null;
        walkPattern(declaration.id, declares => declared.set(declares, { line: line(declaration.start), code }));
      }
    } else if ((statement?.type === 'FunctionDeclaration' || statement?.type === 'ClassDeclaration') && statement.id) {
      declared.set(statement.id.name, { line: line(statement.start), code: source.slice(statement.start, statement.end) });
    }
  }

  for (const taken of takes) if (!imports.has(taken)) throw new Error(`${name}: ${taken} is not an import of the script`);

  /** The reads of the imports that `text` names and `bound` does not hold, by name. A name of the script's own comes
   * before the language's: a part reads no global where the script reads its own import or declaration. `globalThis`
   * is the language's only in a context, which it then is: a function's is this process's, the host's objects on it. */
  function taken(text, bound, context = false) {
    const reads = new Map(), refused = [];
    for (const read of freeReferences(parsed(name, text, 'a part'))) {
      if (Object.hasOwn(bound, read)) continue;
      if (imports.get(read)?.read) reads.set(read, imports.get(read).read);
      else if (imports.has(read)) refused.push(`${read} (imported from ${imports.get(read).from})`);
      else if (declared.has(read)) refused.push(`${read} (declared at line ${declared.get(read).line})`);
      else if (!LANGUAGE.has(read) || (read === 'globalThis' && !context)) refused.push(read);
    }
    if (refused.length) throw new Error(`${name}: a part reads ${refused.join(', ')}, which its test does not bind`);
    return reads;
  }

  return {
    /** The script's top-level declarations of `names`, each as written less its `export`, in the script's order.
     * A name the script exports is the declaration it exports. */
    declarations(...names) {
      for (const wanted of names) {
        if (!declared.has(wanted)) throw new Error(`${name}: ${wanted} is not declared at the script's top level`);
        if (declared.get(wanted).code === null) throw new Error(`${name}: ${wanted} is declared in a pattern at line ${declared.get(wanted).line}, with other names`);
        if (listed.has(wanted) && listed.get(wanted).local !== wanted) throw new Error(`${name}: the export ${wanted} is not the declaration of that name (line ${listed.get(wanted).line})`);
      }
      return [...declared].filter(([declares]) => names.includes(declares)).map(([, { code }]) => code).join('\n');
    },
    /** The text from `from` up to the next `to`, for a part that is no whole declaration. `from` is written once in
     * the script, or once after the first `after`. */
    between(from, to, { after = null } = {}) {
      const find = (text, at) => {
        const found = source.indexOf(text, at);
        if (found < 0) throw new Error(`${name}: ${JSON.stringify(text)} is not written${at ? ` after line ${line(at)}` : ''}`);
        return found;
      };
      const begin = after === null ? 0 : find(after, 0), start = find(from, begin);
      const again = source.indexOf(from, start + 1);
      if (again >= 0) throw new Error(`${name}: ${JSON.stringify(from)} is written at lines ${line(start)} and ${line(again)}: start the part at text written once`);
      return source.slice(start, find(to, start + from.length));
    },
    /** `pattern`'s match in the script. */
    match(pattern) {
      const found = pattern.exec(source);
      if (!found) throw new Error(`${name}: nothing matches ${pattern}`);
      return found;
    },
    /** Run `body` as a function's body, with `bound`'s names and the imports it reads besides, and give what it returns. */
    run(body, bound = {}) {
      // `with` keeps an import the live binding it is in the script: each read asks the module.
      const scope = Object.create(null, Object.getOwnPropertyDescriptors(bound));
      for (const [read, value] of taken(`(function () {\n${body}\n})`, bound)) Object.defineProperty(scope, read, { get: value, enumerable: true });
      return new Function('scope', `with (scope) { return (function () {\n${body}\n})(); }`)(scope);
    },
    /** Run `text` as a script in `context`, which gains the imports the text reads besides, and give its completion value. */
    runIn(text, context) {
      for (const [read, value] of taken(text, context, true)) Object.defineProperty(context, read, { get: value, enumerable: true, configurable: true });
      return runInNewContext(text, context);
    },
  };
}
