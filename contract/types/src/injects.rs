//! Provider checks along component paths, bounded by emitted site depth.

use super::{err, infer, Ref, Scope, Ty, TypeError, Types};
use crate::checks::can_unify;
use contract_syntax::{Binding, File, Node};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

struct InjectCache<'a> {
    component_index: HashMap<&'a str, usize>,
    scopes: HashMap<usize, Scope>,
    /// For non-`slot` components, the minimum `(depth, site_depth)` that has already
    /// succeeded under a given `(component_index, providers_signature)`. A subsequent
    /// visit with the same signature and `depth <= min_depth && site_depth <= min_site_depth`
    /// is guaranteed to stay within both depth bounds and check identical injects.
    checked: HashMap<(usize, u64), (u32, usize)>,
    /// Closed-interface components kept unexpanded during frontend checking (`LLP 1243.002`
    /// Wave 4): their bodies have zero `provide`/`inject` and are bounded DAGs (<= 16), so
    /// their `slot` fills are checked directly in the caller's scope without exponential
    /// re-traversal of multi-yield `slot` wrappers.
    unexpanded: &'a std::collections::BTreeSet<String>,
}

/// Incremental provider scope: O(1) lookup by name and O(1) signature hash,
/// avoiding O(P) linear scans and O(P log P) hashing at every `Node::Use`.
struct ProvideEnv<'a> {
    stack: Vec<Provider<'a>>,
    by_name: HashMap<&'a str, Vec<usize>>,
    /// Incremental generation counter per distinct provider-frame stack shape.
    /// Two sibling uses at the same provider frame share the exact same `sig` in O(1).
    sig: u64,
    sig_stack: Vec<u64>,
}

impl<'a> ProvideEnv<'a> {
    fn from_vec(items: Vec<Provider<'a>>) -> Self {
        let mut env = Self {
            stack: Vec::with_capacity(items.len()),
            by_name: HashMap::with_capacity(items.len()),
            sig: 0,
            sig_stack: Vec::new(),
        };
        for p in items {
            env.push(p);
        }
        env
    }

    fn snapshot(&self) -> Vec<Provider<'a>> {
        self.stack.clone()
    }

    fn len(&self) -> usize {
        self.stack.len()
    }

    fn push(&mut self, p: Provider<'a>) {
        let idx = self.stack.len();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.sig.hash(&mut h);
        p.binding.name.hash(&mut h);
        p.computed_action.hash(&mut h);
        p.binding.span.hash(&mut h);
        p.ty_hash.hash(&mut h);
        self.sig_stack.push(self.sig);
        self.sig = h.finish();
        self.by_name
            .entry(p.binding.name.as_str())
            .or_default()
            .push(idx);
        self.stack.push(p);
    }

    fn truncate(&mut self, len: usize) {
        while self.stack.len() > len {
            let p = self.stack.pop().unwrap();
            self.sig = self.sig_stack.pop().unwrap_or(0);
            if let Some(indices) = self.by_name.get_mut(p.binding.name.as_str()) {
                indices.pop();
                if indices.is_empty() {
                    self.by_name.remove(p.binding.name.as_str());
                }
            }
        }
    }

    fn get(&self, name: &str) -> Option<&Provider<'a>> {
        let idx = *self.by_name.get(name)?.last()?;
        Some(&self.stack[idx])
    }
}

impl<'a> InjectCache<'a> {
    fn new(file: &'a File, unexpanded: &'a std::collections::BTreeSet<String>) -> Self {
        let mut component_index = HashMap::with_capacity(file.components.len());
        for (idx, c) in file.components.iter().enumerate() {
            component_index.entry(c.name.as_str()).or_insert(idx);
        }
        Self {
            component_index,
            scopes: HashMap::new(),
            checked: HashMap::new(),
            unexpanded,
        }
    }

    fn scope(&mut self, target: usize, types: &Types, file: &File) -> Scope {
        self.scopes
            .entry(target)
            .or_insert_with(|| {
                types.component_scope(&file.components[target], &types.components[target])
            })
            .clone()
    }
}

#[derive(Clone)]
struct Provider<'a> {
    binding: &'a Binding,
    ty: Ty,
    ty_hash: u64,
    computed_action: bool,
}

impl<'a> Provider<'a> {
    fn new(
        binding: &'a Binding,
        scope: &Scope,
        types: &Types,
        file: &File,
    ) -> Result<Self, TypeError> {
        let ty = infer(&binding.expr, scope, &types.shapes)?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{ty:?}").hash(&mut h);
        Ok(Self {
            binding,
            ty,
            ty_hash: h.finish(),
            computed_action: super::uses::computed_action(&binding.expr, scope, types, file),
        })
    }
}

/// Only explicit slot bindings augment the caller's providers (LLP 1243.002 D4).
#[derive(Clone)]
struct Fill<'a> {
    nodes: &'a [Node],
    scope: Scope,
    provides: Vec<Provider<'a>>,
    exposes: Vec<Provider<'a>>,
    outer: Option<Box<Fill<'a>>>,
}

/// Check the concrete provider path to every inject after component typing:
/// `provides` is the root's `provide` section, `scope` its scope.
pub(super) fn check_injects<'a>(
    nodes: &'a [Node],
    provides: &'a [Binding],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    unexpanded: &'a std::collections::BTreeSet<String>,
) -> Result<(), TypeError> {
    // Fast path: if the file has no `provide`/`inject` anywhere and only one component
    // (the root, so no component inlining depth or slot fills exist), `check_injects` is a
    // no-op — avoid 254+ recursive `Node::Match` frames on small debug stacks.
    if file.components.len() <= 1 && provides.is_empty() {
        return Ok(());
    }
    let mut provided = Vec::with_capacity(provides.len());
    for b in provides {
        provided.push(Provider::new(b, scope, types, file)?);
    }
    let mut env = ProvideEnv::from_vec(provided);
    let mut cache = InjectCache::new(file, unexpanded);
    check_inject_nodes(nodes, scope, types, file, &mut env, None, 0, 0, &mut cache)
}

#[allow(clippy::too_many_arguments)]
fn check_inject_nodes<'a>(
    nodes: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a>>,
    depth: u32,
    site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    for node in nodes {
        let is_site = !matches!(node, Node::Use { .. } | Node::Children { .. });
        if is_site && site_depth >= 256 {
            return err(
                "syntax-inline-depth",
                "inlined views nest more than 256 sites deep",
                node.span(),
            );
        }
        let next_site_depth = site_depth + usize::from(is_site);
        match node {
            Node::Element { children, .. } => {
                check_inject_nodes(
                    children,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
            }
            Node::Use {
                name,
                children,
                span,
                ..
            } => check_inject_use(
                name,
                children,
                *span,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::Children { .. } | Node::Slot { .. } => {
                if let Some(fill) = fill {
                    let name = match node {
                        Node::Slot { name, .. } => name.as_deref(),
                        _ => None,
                    };
                    check_inject_fill(fill, name, types, file, depth, next_site_depth, cache)?;
                }
            }
            Node::When {
                then, otherwise, ..
            } => {
                check_inject_nodes(
                    then,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
                check_inject_nodes(
                    otherwise,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
            }
            Node::Each {
                var,
                index,
                list,
                body,
                ..
            } => check_inject_each(
                var,
                index.as_deref(),
                list,
                body,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::Match {
                subject,
                some,
                none,
                ..
            } => check_inject_match(
                subject,
                some,
                none,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::MatchArms {
                subject,
                outcome,
                arms,
                ..
            } => check_inject_match_arms(
                subject,
                outcome.as_deref(),
                arms,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::Let {
                name, value, body, ..
            } => check_inject_let(
                name,
                value,
                body,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::WithStyle { body, .. } | Node::Section { body, .. } => {
                check_inject_nodes(
                    body,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
            }
            Node::Empty(_) | Node::Hole(_) => {}
        }
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_use<'a>(
    name: &str,
    children: &'a [Node],
    span: contract_syntax::Span,
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    // A use of an unknown component was refused and never expanded.
    let Some(&target) = cache.component_index.get(name) else {
        return Ok(());
    };
    let target_c = &file.components[target];
    let target_t = &types.components[target];
    for (j, inject) in target_c.injects.iter().enumerate() {
        let want = &target_t.props[target_c.props.len() + j];
        let action = matches!(want, Ty::Action(_));
        let provider = provides
            .get(&inject.name)
            .filter(|p| action || !file.is_preview_fallback(p.binding));
        let Some(provider) = provider else {
            // Defaults are checked once at their declarations. Expansion
            // reports missing required providers across all paths to a use.
            continue;
        };
        let Provider {
            binding,
            ty: got,
            computed_action,
            ..
        } = provider;
        if action {
            super::uses::check_action_binding(
                &binding.name,
                &binding.expr,
                binding.span,
                *computed_action,
                true,
            )?;
        }
        if !can_unify(want, got) {
            return err(
                "type-provide",
                format!(
                    "the provided `{}` is `{got}`, but `{name}` injects `{want}`",
                    inject.name
                ),
                binding.span,
            );
        }
    }
    if depth >= 32 {
        return err(
            "syntax-inline-depth",
            format!("component `{name}` nests too deeply (a cycle?)"),
            span,
        );
    }
    // Closed-interface components kept unexpanded have zero `provide`/`inject` and
    // form a bounded acyclic DAG (<= 16), so their slot fills can be checked once
    // directly in the caller's environment without exponentially re-walking
    // multi-yield `slot` wrappers (`LLP 1243.002` D4 / Wave 4).
    if cache.unexpanded.contains(name) {
        if !children.is_empty() {
            check_inject_nodes(
                children,
                scope,
                types,
                file,
                provides,
                fill,
                depth + 1,
                next_site_depth,
                cache,
            )?;
        }
        return Ok(());
    }
    // Only memoize components that do not declare a `slot`: a `slot`
    // component's view renders the caller's particular `fill` in its
    // captured caller context, so a valid first use must never suppress
    // a refusal inside a later use's fill (`LLP 1243.000` D2.8).
    let memo_key = (!target_c.slot).then_some((target, provides.sig));
    if let Some(key) = memo_key {
        if let Some(&(ok_depth, ok_site_depth)) = cache.checked.get(&key) {
            if depth <= ok_depth && next_site_depth <= ok_site_depth {
                return Ok(());
            }
        }
    }
    let target_scope = cache.scope(target, types, file);
    let exposes = target_c
        .exposes
        .iter()
        .map(|b| Provider::new(b, &target_scope, types, file))
        .collect::<Result<_, _>>()?;
    let child_fill = target_c.slot.then(|| Fill {
        nodes: children,
        scope: scope.clone(),
        provides: provides.snapshot(),
        exposes,
        outer: fill.cloned().map(Box::new),
    });
    let outer = provides.len();
    for b in &target_c.provides {
        provides.push(Provider::new(b, &target_scope, types, file)?);
    }
    let checked = check_inject_nodes(
        &target_c.view,
        &target_scope,
        types,
        file,
        provides,
        child_fill.as_ref(),
        depth + 1,
        next_site_depth,
        cache,
    );
    provides.truncate(outer);
    checked?;
    if let Some(key) = memo_key {
        let entry = cache.checked.entry(key).or_insert((depth, next_site_depth));
        entry.0 = entry.0.max(depth);
        entry.1 = entry.1.max(next_site_depth);
    }
    Ok(())
}

#[inline(never)]
fn check_inject_fill<'a>(
    fill: &Fill<'a>,
    name: Option<&str>,
    types: &Types,
    file: &'a File,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let mut env = ProvideEnv::from_vec(fill.provides.clone());
    if name.is_none() {
        for p in &fill.exposes {
            env.push(p.clone());
        }
    }
    for node in fill.nodes {
        let nodes = match (node, name) {
            (Node::Section { name, body, .. }, Some(slot)) if name == slot => body.as_slice(),
            (Node::Section { .. }, _) | (_, Some(_)) => continue,
            _ => std::slice::from_ref(node),
        };
        check_inject_nodes(
            nodes,
            &fill.scope,
            types,
            file,
            &mut env,
            fill.outer.as_deref(),
            depth,
            next_site_depth,
            cache,
        )?;
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_each<'a>(
    var: &str,
    index: Option<&str>,
    list: &contract_syntax::Expr,
    body: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let ty = infer(list, scope, &types.shapes)?;
    let (Ty::List(item) | Ty::BoundedList(item, _)) = ty else {
        return err(
            "type-each-list",
            format!("`for` needs a list, given `{ty}`"),
            list.span(),
        );
    };
    let mut inner = scope.clone();
    inner.push_each(var, index, *item);
    check_inject_nodes(
        body,
        &inner,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_match<'a>(
    subject: &contract_syntax::Expr,
    some: &'a (String, Vec<Node>),
    none: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let ty = infer(subject, scope, &types.shapes)?;
    let Ty::Option(item) = ty else {
        return err(
            "type-match-subject",
            format!("`match` needs an option, given `{ty}`"),
            subject.span(),
        );
    };
    let mut inner = scope.clone();
    inner.push_region(Some((some.0.clone(), Ref::Bound(0), *item)));
    check_inject_nodes(
        &some.1,
        &inner,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )?;
    let mut none_scope = scope.clone();
    none_scope.push_region(None);
    check_inject_nodes(
        none,
        &none_scope,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_match_arms<'a>(
    subject: &contract_syntax::Expr,
    outcome: Option<&contract_syntax::ast::vnext::OutcomeSubject>,
    arms: &'a [contract_syntax::ViewMatchArm],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let kind = crate::match_arms::classify(subject, outcome, scope, &types.shapes)?;
    for arm in arms {
        let mut inner = scope.clone();
        inner.push_region(None);
        let binds = crate::match_arms::arm_bindings_lenient(&kind, &arm.pattern, &types.shapes);
        if !binds.is_empty() {
            inner.push(
                binds
                    .into_iter()
                    .enumerate()
                    .map(|(i, (b, t))| (b, Ref::Local(i as u32), t))
                    .collect(),
            );
        }
        check_inject_nodes(
            &arm.body,
            &inner,
            types,
            file,
            provides,
            fill,
            depth,
            next_site_depth,
            cache,
        )?;
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_let<'a>(
    name: &str,
    value: &contract_syntax::Expr,
    body: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let ty = infer(value, scope, &types.shapes).unwrap_or(Ty::Unknown);
    let mut inner = scope.clone();
    inner.push(vec![(name.to_owned(), Ref::Local(0), ty)]);
    check_inject_nodes(
        body,
        &inner,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )
}
