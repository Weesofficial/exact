// Scope analysis for test fixtures that run text taken from a module: which names the text reads from outside itself.

/** Call `bind` with each name `pattern` declares, and `read` with each expression it evaluates (a default, a computed key). */
export function walkPattern(pattern, bind, read) {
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

/** The names the syntax tree `root` reads or writes and declares nowhere within itself. */
export function freeReferences(root) {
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
