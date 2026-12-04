//! Closed-type inference for Contract.
//!
//! @ref LLP 1004 D3 (closed inferred types; `Option`-only absence) / LLP 0508
//! §4 (research)
//!
//! Types come from initializers, shapes, props, and the stdlib roster; there
//! are no annotations on state. `none` alone has the type `option<?>`, and the
//! `?` is filled in by the first write that says what it holds; a `?` that
//! nothing fills is a rejection, never a guess. Every rejection carries a
//! stable id and a span.
//!
//! This crate also owns [`Scope`] and [`Ref`]: how a name resolves to a slot,
//! derive, resource, prop, parameter, action, `for` item, or `match`
//! binding. Later passes resolve names through the same code, so a name means
//! one thing everywhere.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod actions;
mod activities;
pub use activities::option_type as activity_option_type;
mod bounds;
mod calls;
mod checks;
mod component;
mod decorations;
mod each;
mod enums;
pub use enums::EnumTy;
mod failure;
mod frame;
mod frame_commands;
mod frames;
pub use frames::view_frames;
mod geometry;
mod held;
mod injects;
mod lists;
mod literals;
mod media;
mod mutations;
mod payload;
mod persist;
/// Router declaration checking and compile-time path expansion (LLP 1038 D2/D3).
pub mod placeholder;
mod posts;
pub mod records;
pub mod routes;
mod selection;
mod shadows;
mod tasks;
pub use bounds::MAX_TYPE_DEPTH;
pub use payload::{handler_arity_message, handler_parameters, handler_signature};
pub use selection::event_record;
/// The strings call and the tables it is checked against (LLP 1060).
pub mod strings;
mod uses;
mod value_match;

use checks::check_shape_cycles;
use contract_syntax::{BinOp, Component, Expr, File, Span, TemplatePart, TypeExpr, UnOp};
use exact_plan::Stdlib;
use frame::Frame;
use injects::check_injects;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// A closed type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    /// A finite vocabulary of strings, optionally named by top-level `enum`.
    Enum(EnumTy),
    /// `number`
    Number,
    /// `string`
    String,
    /// `bool`
    Bool,
    /// `unit`
    Unit,
    /// `option<T>`
    Option(Box<Ty>),
    /// `list<T>`
    List(Box<Ty>),
    /// A shape, by name.
    Record(String),
    /// An action reference with its parameter types.
    Action(Vec<Ty>),
    /// Not yet known (only inside an `option` from `none`, a `list` from
    /// `[]`, or an untyped parameter).
    Unknown,
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ty::Number => write!(f, "number"),
            Ty::String => write!(f, "string"),
            Ty::Enum(e) => enums::fmt_ty(e, f),
            Ty::Bool => write!(f, "bool"),
            Ty::Unit => write!(f, "unit"),
            Ty::Option(t) => write!(f, "option<{t}>"),
            Ty::List(t) => write!(f, "{t}[]"),
            Ty::Record(n) => write!(f, "{n}"),
            Ty::Action(ps) => write!(
                f,
                "action({})",
                ps.iter()
                    .map(|p| p.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Ty::Unknown => write!(f, "?"),
        }
    }
}

impl Ty {
    /// Whether a finite vocabulary is present, including under option/list/action.
    pub fn contains_enum(&self) -> bool {
        enums::contains(self)
    }
    /// An ordinary string, including a finite string vocabulary.
    pub fn is_string(&self) -> bool {
        matches!(self, Ty::String | Ty::Enum(_))
    }
    /// Whether any `?` remains.
    pub fn is_complete(&self) -> bool {
        match self {
            Ty::Unknown => false,
            Ty::Option(t) | Ty::List(t) => t.is_complete(),
            Ty::Action(ps) => ps.iter().all(Ty::is_complete),
            _ => true,
        }
    }
    /// The most specific type both agree on, or `None` when they conflict.
    pub fn unify(&self, other: &Ty) -> Option<Ty> {
        match (self, other) {
            (Ty::String, Ty::Enum(_)) | (Ty::Enum(_), Ty::String) => Some(Ty::String),
            (Ty::Enum(a), Ty::Enum(b)) => Some(Ty::Enum(enums::unify(a, b))),
            (Ty::Unknown, t) | (t, Ty::Unknown) => Some(t.clone()),
            (Ty::Option(a), Ty::Option(b)) => a.unify(b).map(|t| Ty::Option(Box::new(t))),
            (Ty::List(a), Ty::List(b)) => a.unify(b).map(|t| Ty::List(Box::new(t))),
            // A bare `action` prop (no parameter list) accepts an action of any arity.
            (Ty::Action(a), Ty::Action(b)) if a.is_empty() => Some(Ty::Action(b.clone())),
            (Ty::Action(a), Ty::Action(b)) if b.is_empty() => Some(Ty::Action(a.clone())),
            (Ty::Action(a), Ty::Action(b)) if a.len() == b.len() => a
                .iter()
                .zip(b)
                .map(|(x, y)| x.unify(y))
                .collect::<Option<Vec<_>>>()
                .map(Ty::Action),
            (a, b) if a == b => Some(a.clone()),
            _ => None,
        }
    }
    /// Whether a value of this type may be passed where the roster spells `spec`.
    pub fn matches_roster(&self, spec: &str) -> bool {
        match spec {
            "number" => *self == Ty::Number,
            "number | string" => matches!(self, Ty::Number | Ty::String | Ty::Enum(_)),
            "string" => matches!(self, Ty::String | Ty::Enum(_)),
            "bool" => *self == Ty::Bool,
            "any" => matches!(
                self,
                Ty::Number | Ty::String | Ty::Enum(_) | Ty::Bool | Ty::List(_)
            ),
            "list<number>" => {
                matches!(self, Ty::List(t) if matches!(**t, Ty::Number | Ty::Unknown))
            }
            _ => *self == Self::from_roster(spec) && *self != Ty::Unknown,
        }
    }
    /// The roster's return spelling as a type.
    pub fn from_roster(spec: &str) -> Ty {
        match spec {
            "number" => Ty::Number,
            "string" => Ty::String,
            "bool" => Ty::Bool,
            "Router" | "Entry" | "Geometry" | "SharedFiles" => Ty::Record(spec.into()),
            "list<Entry>" => Ty::List(Box::new(Ty::Record("Entry".into()))),
            "list<string>" => Ty::List(Box::new(Ty::String)),
            "list<number>" => Ty::List(Box::new(Ty::Number)),
            "option<string>" => Ty::Option(Box::new(Ty::String)),
            "option<ScrollMetrics>" => Ty::Option(Box::new(Ty::Record("ScrollMetrics".into()))),
            "option<number>" => Ty::Option(Box::new(Ty::Number)),
            _ => Ty::Unknown,
        }
    }
}

/// A typed rejection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeError {
    /// Stable id.
    pub id: &'static str,
    /// What went wrong.
    pub message: String,
    /// Where.
    pub span: Span,
}

impl std::fmt::Display for TypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} [{}] {}", self.span, self.id, self.message)
    }
}

/// At most this many refusals from one check: enough to repair a file in
/// one pass, few enough to read.
pub const MAX_REFUSALS: usize = 20;

/// Independent refusals from one check, in the order they were found.
#[derive(Debug, Default)]
pub(crate) struct Sink {
    pub(crate) errors: Vec<TypeError>,
}

impl Sink {
    pub(crate) fn is_provisional(error: &TypeError) -> bool {
        // Initializer compatibility already treats unknown types as wildcards.
        error.id != "type-state-initializer"
            && !literals::is_refusal(error.id)
            && error.message.contains("`?`")
    }
    pub(crate) fn push(&mut self, e: TypeError) {
        // The use checks' refusal of a missing prop or an unknown component
        // repeats expansion's at the same use.
        fn same(id: &'static str) -> &'static str {
            match id {
                "type-missing-prop" => "syntax-missing-prop",
                "type-unknown-component" => "syntax-unknown-component",
                id => id,
            }
        }
        if self.errors.len() >= MAX_REFUSALS
            || (!self.errors.is_empty() && Self::is_provisional(&e))
            || self
                .errors
                .iter()
                .any(|x| same(x.id) == same(e.id) && x.span == e.span)
        {
            return;
        }
        self.errors.push(e);
    }

    /// The type, or `?` once the refusal is recorded.
    pub(crate) fn keep(&mut self, result: Result<Ty, TypeError>) -> Ty {
        result.unwrap_or_else(|e| {
            self.push(e);
            Ty::Unknown
        })
    }

    pub(crate) fn keep_unit(&mut self, result: Result<(), TypeError>) {
        if let Err(e) = result {
            self.push(e);
        }
    }
}

fn err<T>(id: &'static str, message: impl Into<String>, span: Span) -> Result<T, TypeError> {
    Err(TypeError {
        id,
        message: message.into(),
        span,
    })
}

/// The shapes a file declares.
#[derive(Debug, Clone, Default)]
pub struct Shapes {
    /// Checked app route table, when declared. @ref LLP 1038 D2/D3.
    pub routes: Option<exact_route::Table>,
    /// Shape name → fields in order.
    pub map: BTreeMap<String, Vec<(String, Ty)>>,
    /// Declared named `enum`s → allowed string members in order (#2290).
    pub enums: BTreeMap<String, Vec<String>>,
    /// The shapes the app declares, which `Shape(field=…)` builds
    /// (LLP 1035.005.000 D3); the compiler's own are left out.
    pub declared: std::collections::BTreeSet<String>,
    /// `fn` name → (parameter types, result type) (LLP 1017 P5).
    pub fns: BTreeMap<String, (Vec<Ty>, Ty)>,
    /// `fn` name → its parameters' names and its body, which a drag's
    /// `html=` reads for markup (LLP 1094.000 D19).
    pub(crate) fn_bodies: BTreeMap<String, (Vec<String>, contract_syntax::Expr)>,
    /// Each component's `derive` expressions, in order, which a drag's
    /// `html=` reads for markup where their names stand (LLP 1094.000 D19).
    pub(crate) derive_bodies: BTreeMap<String, Vec<contract_syntax::Expr>>,
    /// Which attribute names set style rows (lowering's table): their
    /// branches may mix a number and a string, one CSS value space.
    pub style_attr: Option<fn(&str) -> bool>,
    /// The app's strings tables, when it has them (LLP 1060 D1).
    pub strings: Option<Arc<strings::Strings>>,
    /// Action name → the first component that declares it: a statement
    /// naming one out of its scope is told where it is (LLP 1089 D10).
    pub actions: BTreeMap<String, String>,
    /// An action or `fn` named like a standard function → what it is and
    /// where it is declared (`shadows`).
    pub shadows: BTreeMap<(String, String), (&'static str, Span)>,
    /// Shape name → how deep its values can nest (LLP 1090 D2), once every
    /// shape's fields are known.
    pub depths: BTreeMap<String, u32>,
    /// Call statements refused as ambiguous (LLP 1089 D1): never checked as
    /// host commands too, so their refusal is the only one.
    pub ambiguous: std::collections::BTreeSet<Span>,
    /// The calls a child writes of a name it holds no action of
    /// (`contract_syntax::inline::free_calls`): never the root's action.
    pub free_calls: std::collections::BTreeSet<Span>,
    /// The sounds the app declares, by path (LLP 1096 D1): a literal
    /// `playSound` source names one.
    pub sounds: std::collections::BTreeSet<String>,
    /// The native modules' sends that answer nothing, by program-unique
    /// name: a statement naming one sends it (LLP 1133.004 D5).
    pub effects: std::collections::BTreeSet<String>,
    /// The native modules' sources that answer each reader's own shape,
    /// which the build checks against a widget (LLP 1126.005 D4).
    pub widget_sources: std::collections::BTreeSet<String>,
    /// A candidate in an expanded component must be judged before substitution.
    pub(crate) expanded_comparison: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Where `x.length` reads a record's field (`lists::LengthReads`).
    pub(crate) lengths: Arc<std::sync::Mutex<lists::LengthReads>>,
}

impl Shapes {
    /// Resolve a written type, refusing one no value of could cross every
    /// target ([`Shapes::bounded`]).
    pub fn resolve(&self, t: &TypeExpr) -> Result<Ty, TypeError> {
        let ty = self.resolve_unbounded(t)?;
        self.bounded(&ty, t.span())?;
        Ok(ty)
    }

    /// A field's position and borrowed type in a shape.
    pub fn field(&self, shape: &str, name: &str) -> Option<(usize, &Ty)> {
        self.map
            .get(shape)?
            .iter()
            .enumerate()
            .find(|(_, (n, _))| n == name)
            .map(|(i, (_, ty))| (i, ty))
    }
}

/// What a name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ref {
    /// A state slot, by index in the component.
    Slot(u32),
    /// A derive, by index.
    Derive(u32),
    /// A resource, by index.
    Resource(u32),
    /// A mutation, by index (its value is `option<T>`).
    Mutation(u32),
    /// An action, by index.
    Action(u32),
    /// A prop, by index.
    Prop(u32),
    /// An action parameter, by index.
    Param(u32),
    /// A `for` item, `depth` region frames out (0 = innermost).
    Item(u32),
    /// A `for` item's position, `depth` region frames out (LLP 1062 D8).
    Index(u32),
    /// A `match` binding, `depth` region frames out.
    Bound(u32),
    /// A name an inline `match` expression binds; the index is lowering's.
    Local(u32),
}

/// A stack of scopes: component declarations at the bottom, then action
/// parameters or region frames.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    // Branches own their stacks, and shared frames remain immutable.
    frames: Vec<Arc<Frame>>,
    // Inside an action's body, where geometry reads are allowed (LLP 1051.000 D2).
    action: bool,
    // The component whose declarations are the bottom frame; empty for a
    // scope of values alone.
    component: Arc<str>,
    action_captures: Option<Arc<[usize]>>,
}

impl Scope {
    /// The component this scope belongs to, for a refusal that names it.
    pub fn component(&self) -> &str {
        &self.component
    }

    /// Mark this scope as an action's body: geometry reads are allowed here
    /// and nowhere else (LLP 1051.000 D2).
    pub fn enter_action(&mut self) {
        self.action = true;
    }

    /// Leave an action's body (a walker reusing one scope across bodies).
    pub fn leave_action(&mut self) {
        self.action = false;
    }

    /// Whether this scope is an action's body.
    pub fn in_action(&self) -> bool {
        self.action
    }

    /// Push a non-region frame (component declarations, action parameters).
    pub fn push(&mut self, names: Vec<(String, Ref, Ty)>) {
        self.frames.push(Arc::new(Frame::new(names, false)));
    }

    /// Push a region frame binding at most one name (`for` item or `match` binding).
    pub fn push_region(&mut self, name: Option<(String, Ref, Ty)>) {
        self.frames
            .push(Arc::new(Frame::new(name.into_iter().collect(), true)));
    }

    /// Push a `for` row's frame: its item, and its position when named.
    pub fn push_each(&mut self, item: &str, index: Option<&str>, ty: Ty) {
        let mut names = vec![(item.to_string(), Ref::Item(0), ty)];
        names.extend(index.map(|i| (i.to_string(), Ref::Index(0), Ty::Number)));
        self.frames.push(Arc::new(Frame::new(names, true)));
    }

    /// The one value name in scope `name` most plausibly misspells. Actions
    /// are the driver's to suggest (it knows the handler's position), and a
    /// generated name (`count#2`, `x@1`) is never offered.
    pub fn suggest(&self, name: &str) -> Option<&str> {
        let names = self
            .frames
            .iter()
            .flat_map(|f| f.names.iter())
            .filter_map(|(n, _, t)| {
                (!matches!(t, Ty::Action(_)) && !n.contains(['#', '@'])).then_some(n.as_str())
            });
        contract_syntax::suggestion(name, names)
    }

    /// Add a name at the end of frame `at`, copying the frame only when
    /// another scope shares it.
    pub(crate) fn push_name_at(&mut self, at: usize, entry: (String, Ref, Ty)) {
        Arc::make_mut(&mut self.frames[at]).push_name(entry);
    }

    /// Pop the innermost frame.
    pub fn pop(&mut self) {
        self.frames.pop();
    }

    /// How many region frames are on the stack.
    pub fn region_depth(&self) -> u32 {
        self.frames.iter().filter(|f| f.region).count() as u32
    }

    /// Resolve a name. `Item`/`Bound` come back with their depth from the
    /// innermost region frame. The type borrows its immutable scope frame.
    pub fn lookup(&self, name: &str) -> Option<(Ref, &Ty)> {
        let mut depth = 0u32;
        for frame in self.frames.iter().rev() {
            if let Some(i) = frame.find(name) {
                let (_, r, t) = &frame.names[i];
                let r = match r {
                    Ref::Item(_) => Ref::Item(depth),
                    Ref::Index(_) => Ref::Index(depth),
                    Ref::Bound(_) => Ref::Bound(depth),
                    other => *other,
                };
                return Some((r, t));
            }
            if frame.region {
                depth += 1;
            }
        }
        None
    }
}

/// The inferred types of one component's declarations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ComponentTypes {
    /// The component's name.
    pub name: String,
    /// Prop types, in declaration order.
    pub props: Vec<Ty>,
    /// Slot types.
    pub slots: Vec<Ty>,
    /// Derive types.
    pub derives: Vec<Ty>,
    /// Resource types (their declared shapes).
    pub resources: Vec<Ty>,
    /// Mutation reply types, `T` (the name reads as `option<T>`).
    pub mutations: Vec<Ty>,
    /// Action parameter types, per action.
    pub actions: Vec<Vec<Ty>>,
    /// The data seam's signatures (LLP 1027 D2): for each source name a
    /// `resource` or a `send` uses, its parameter types and result type,
    /// unified across every use — a disagreement is `type-source-signature`.
    pub sources: BTreeMap<String, (Vec<Ty>, Ty)>,
}

/// Record one use of data source `source` in the component's signature
/// table, unifying with the uses before it: one source, one signature.
pub(crate) fn record_source(
    ct: &mut ComponentTypes,
    source: &str,
    params: Vec<Ty>,
    result: Ty,
    own_answer: bool,
    span: Span,
    shapes: &Shapes,
) -> Result<(), TypeError> {
    // The runner fills each reader's own shape for the sources it answers, so
    // their uses are not one signature; the plan's source table still names
    // them (LLP 1030 D7), with the first reader's row.
    if exact_plan::runner_owned_source(source) {
        ct.sources
            .entry(source.to_string())
            .or_insert((params, result));
        return Ok(());
    }
    let Some((have_params, have_result)) = ct.sources.get(source) else {
        ct.sources.insert(source.to_string(), (params, result));
        return Ok(());
    };
    if have_params.len() != params.len() {
        return err(
            "type-source-signature",
            format!(
                "`{source}` takes {} arguments here and {} elsewhere: one source, one signature",
                params.len(),
                have_params.len()
            ),
            span,
        );
    }
    let mut unified = Vec::with_capacity(params.len());
    for (i, (a, b)) in have_params.iter().zip(&params).enumerate() {
        match a.unify(b) {
            Some(u) => unified.push(u),
            None => {
                let note = records::nominal_note(b, a, shapes);
                return err(
                    "type-source-signature",
                    format!("`{source}` takes `{b}` as argument {i} here and `{a}` elsewhere: one source, one signature{note}"),
                    span,
                );
            }
        }
    }
    let result = match have_result.unify(&result) {
        Some(u) => u,
        None if own_answer => have_result.clone(),
        None => {
            let note = records::nominal_note(&result, have_result, shapes);
            return err(
                "type-source-signature",
                format!("`{source}` answers `{result}` here and `{have_result}` elsewhere: one source, one signature{note}"),
                span,
            );
        }
    };
    ct.sources.insert(source.to_string(), (unified, result));
    Ok(())
}

/// A checked component file and the exact expansion its types describe.
/// Later passes borrow this result instead of repeating component expansion.
pub struct Checked<'a> {
    /// Authored declarations, retained for scopes and source locations.
    pub file: &'a File,
    /// Inferred types, including the expanded root's lifted declarations.
    pub types: Types,
    /// The root and row ownership used during inference.
    pub expanded: contract_syntax::Expanded,
}

/// Everything the checker learned.
#[derive(Debug, Clone, Default)]
pub struct Types {
    /// Shapes.
    pub shapes: Shapes,
    /// Per component, in file order.
    pub components: Vec<ComponentTypes>,
}

impl Types {
    /// The component's declaration scope: props, slots, derives, resources, actions.
    pub fn component_scope(&self, c: &Component, ct: &ComponentTypes) -> Scope {
        #[cfg(test)]
        component::SCOPE_BUILDS.with(|count| count.set(count.get() + 1));
        let mut names = Vec::new();
        for (i, p) in c.props.iter().enumerate() {
            names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
        }
        for (j, p) in c.injects.iter().enumerate() {
            let i = c.props.len() + j;
            names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
        }
        for (i, s) in c.states.iter().enumerate() {
            names.push((s.name.clone(), Ref::Slot(i as u32), ct.slots[i].clone()));
        }
        for (i, d) in c.derives.iter().enumerate() {
            names.push((d.name.clone(), Ref::Derive(i as u32), ct.derives[i].clone()));
        }
        for (i, r) in c.resources.iter().enumerate() {
            names.push((
                r.name.clone(),
                Ref::Resource(i as u32),
                ct.resources[i].clone(),
            ));
        }
        for (i, m) in c.mutations.iter().enumerate() {
            names.push((
                m.name.clone(),
                Ref::Mutation(i as u32),
                Ty::Option(Box::new(ct.mutations[i].clone())),
            ));
        }
        for (i, a) in c.actions.iter().enumerate() {
            names.push((
                a.name.clone(),
                Ref::Action(i as u32),
                Ty::Action(ct.actions[i].clone()),
            ));
        }
        let mut scope = Scope {
            component: Arc::from(c.name.as_str()),
            action_captures: c
                .actions
                .iter()
                .any(|a| calls::capture_count(a) > 0)
                .then(|| c.actions.iter().map(calls::capture_count).collect()),
            ..Scope::default()
        };
        scope.push(names);
        scope
    }
}

/// A source's argument. The seam's signature (LLP 1027 D2) is built from
/// the call sites, so a literal `[]` or `none` (or `some(…)` of one) passed
/// to a source has nothing to complete its `?` and is refused here, at the
/// argument. Any other argument is inferred as it stands: a state a later
/// action writes is `?` now and complete once every body has been checked,
/// which the seam's final pass confirms.
pub(crate) fn source_argument(
    arg: &Expr,
    source: &str,
    scope: &Scope,
    shapes: &Shapes,
) -> Result<Ty, TypeError> {
    fn untyped_literal(e: &Expr) -> bool {
        match e {
            Expr::None(_) => true,
            Expr::List(items, _) => items.iter().all(untyped_literal),
            Expr::Some(inner, _) => untyped_literal(inner),
            _ => false,
        }
    }
    let t = infer(arg, scope, shapes)?;
    if t.is_complete() || !untyped_literal(arg) {
        return Ok(t);
    }
    err(
        "type-cannot-infer",
        format!(
            "cannot infer what `{t}` passes to `{source}`: nothing here says its type; pass a typed value (a state, `some(x)`, a list from a source or `map`/`filter`)"
        ),
        arg.span(),
    )
}

/// `t`, a use's argument, as the declared type of the prop it fills
/// ([`Expr::Typed`]): `none`'s `option<?>` becomes the declared option. A
/// state's declared type, which is an `Expr::Typed` too, is refused in its
/// own words by `component::state_type` before this runs.
pub fn ascribe(
    t: &Ty,
    expr: &Expr,
    declared: &TypeExpr,
    shapes: &Shapes,
    span: Span,
    scope: &Scope,
) -> Result<Ty, TypeError> {
    let declared = shapes.resolve(declared)?;
    match fits(&declared, t, expr, scope, shapes) {
        Some(t) => Ok(t),
        None => {
            let note = records::nominal_note(t, &declared, shapes);
            err(
                "type-prop",
                format!("this argument is `{t}`, where the prop is declared `{declared}`{note}"),
                span,
            )
        }
    }
}

/// `t`, `expr`'s inferred type, as `declared` when it fits.
pub(crate) fn fits(
    declared: &Ty,
    t: &Ty,
    expr: &Expr,
    scope: &Scope,
    shapes: &Shapes,
) -> Option<Ty> {
    checks::accepts_expr(declared, expr, t, scope, shapes).then(|| {
        if declared.contains_enum() {
            declared.clone()
        } else {
            declared.unify(t).expect("accepted types unify")
        }
    })
}

/// Infer an expression's type in `scope`, refusing one no value of could
/// cross every target ([`Shapes::bounded`]): `some`, `map` and the roster's
/// options and lists are where an inferred type grows.
pub fn infer(e: &Expr, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    let t = infer_unbounded(e, scope, shapes)?;
    shapes.bounded(&t, e.span())?;
    Ok(t)
}

fn infer_unbounded(e: &Expr, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    Ok(match e {
        Expr::Number(..) => Ty::Number,
        Expr::Str(..) => Ty::String,
        Expr::Bool(..) => Ty::Bool,
        Expr::Template(parts, _) => {
            for p in parts {
                if let TemplatePart::Expr(x) = p {
                    let t = infer(x, scope, shapes)?;
                    if !matches!(t, Ty::Number | Ty::String | Ty::Enum(_) | Ty::Bool) {
                        return err(
                            "type-template-part",
                            format!("a template part must be a number, string, or bool, not `{t}`"),
                            x.span(),
                        );
                    }
                }
            }
            Ty::String
        }
        Expr::None(_) => Ty::Option(Box::new(Ty::Unknown)),
        // `[a, b]`'s items unify as the arms of `?:` do (LLP 1088 §9.1).
        // `[]` is a `list<?>` as `none` is an `option<?>`: the other arm of a
        // `match` or `?:`, a declared `list<T>`, or a write into the state
        // it initializes fills the `?` through `unify`.
        Expr::List(items, _) => {
            lists::literal(items, shapes, |_, value| infer(value, scope, shapes))?
        }
        Expr::Some(inner, _) => {
            let t = infer(inner, scope, shapes)?;
            held::value(&t, inner, "`some(…)`")?;
            Ty::Option(Box::new(t))
        }
        Expr::NamedArg(_, _, span) => {
            return err(
                "type-named-argument",
                "named arguments go to a component use, a shape's call (`Row(title=…)`), `empty(…)`, `t(…)`, a canvas `surface=` binding and `share`, `scrollIntoView`, `saveFile` and the file pickers' `startIn=` and `apple.message=`; another call's arguments are positional",
                *span,
            )
        }
        Expr::Ident(name, span) => match scope.lookup(name) {
            Some((_, t)) => t.clone(),
            None => {
                let hint = if name.contains('-') {
                    " (a name may contain hyphens, as in CSS, so subtraction between two names needs spaces: `a - b`)".to_owned()
                } else {
                    scope
                        .suggest(name)
                        .map(|guess| format!("; did you mean `{guess}`?"))
                        .unwrap_or_default()
                };
                return err(
                    "type-unknown-name",
                    format!("unknown name `{name}`{hint}"),
                    *span,
                );
            }
        },
        Expr::Member(obj, field, span) => {
            let t = infer(obj, scope, shapes)?;
            match &t {
                Ty::Record(shape) => match shapes.field(shape, field) {
                    Some((_, ft)) => ft.clone(),
                    None => return Err(shapes.unknown_field(shape, field, *span)),
                },
                other => {
                    // `xs.length`, `xs.map`: the web's properties and methods.
                    let fix = match field.as_str() {
                        "error" | "data" if matches!(other, Ty::Option(_)) => {
                            ": an `option` has no `error` or `data` field; for a mutation use `failure(m)` / `failed(m)`, and unwrap an `option` with `match x { case some(v) => ... case none => ... }`".to_owned()
                        }
                        "length" | "map" | "filter" | "join" | "includes" | "startsWith"
                        | "endsWith" | "concat" | "slice" | "indexOf" | "split" | "count"
                        | "size" => {
                            format!(": {}", contract_syntax::idioms::method_fix(field))
                        }
                        _ => String::new(),
                    };
                    return err(
                        "type-not-a-record",
                        format!("`{other}` has no fields{fix}"),
                        *span,
                    )
                }
            }
        }
        Expr::Call(name, args, span) => {
            if name == "path" && !shapes.fns.contains_key(name) {
                routes::expand_path(args, *span, scope, shapes)?;
                return Ok(Ty::String);
            }
            if !shapes.fns.contains_key(name) && strings::is_text_call(name, *span, scope, shapes) {
                return strings::check_call(args, *span, scope, shapes);
            }
            if let Some(t) = failure::check(name, args, *span, scope) {
                return t;
            }
            if records::is_record_call(name, shapes) {
                return records::infer_record(name, args, *span, scope, shapes);
            }
            if let Some((params, ret)) = shapes.fns.get(name) {
                // A `fn` (LLP 1017 P5): typed like a roster call.
                if args.len() != params.len() {
                    return err(
                        "type-arity",
                        checks::call_arity(name, args.len(), params)
                            + &shadows::note(name, None, shapes),
                        *span,
                    );
                }
                for (i, (arg, want)) in args.iter().zip(params).enumerate() {
                    let t = infer(arg, scope, shapes)?;
                    if !checks::accepts_expr(want, arg, &t, scope, shapes) {
                        return err(
                            "type-argument",
                            format!(
                                "{} expects `{want}`, given `{t}`{}{}",
                                contract_syntax::idioms::argument(name, i),
                                shadows::note(name, None, shapes),
                                records::nominal_note(want, &t, shapes)
                            ),
                            arg.span(),
                        );
                    }
                }
                return Ok(ret.clone());
            }
            // @ref LLP 1038 D3 — adding roster names must not capture existing
            // scoped action/prop references, e.g. a reader's `open(path)` handler.
            if let Some((target @ (Ref::Action(_) | Ref::Prop(_)), Ty::Action(params))) =
                calls::callee(name, *span, scope, shapes)
                    .filter(|_| !routes::value_call(name, args, scope, shapes))
            {
                component::action_call(name, target, params, args, *span, scope, shapes)?
            } else if let Some(f) = Stdlib::from_name(name).filter(|f| lists::is_list_op(*f)) {
                return lists::infer_call(f, args, *span, scope, shapes);
            } else if let Some(f) = Stdlib::from_name(name) {
                routes::not_the_router(f, args, scope, shapes, *span)?;
                routes::require_table(f, shapes, *span)?;
                geometry::check_call(f, args, scope, *span)?;
                // Trailing optional parameters (`slice`'s `end`) may be
                // omitted from a call the roster resolved; lowering fills
                // their defaults (LLP 1088 D2).
                if !(f.min_arity()..=f.params().len()).contains(&args.len()) {
                    return err(
                        "type-arity",
                        checks::call_arity(
                            name,
                            args.len(),
                            f.params().iter().enumerate().map(|(i, spec)| {
                                let optional = if i >= f.min_arity() { "?" } else { "" };
                                format!("{}{optional}", checks::roster_spelling(f, spec))
                            }),
                        ),
                        *span,
                    );
                }
                let mut given = Vec::with_capacity(args.len());
                for (i, (arg, spec)) in args.iter().zip(f.params()).enumerate() {
                    if let Some(ty) = literals::check_argument(f, i, spec, args, arg)? {
                        given.push(ty);
                        continue;
                    }
                    let t = infer(arg, scope, shapes)?;
                    given.push(t.clone());
                    if !checks::roster_accepts(f, spec, &t) {
                        // @ref LLP 1116.016 D5 — the web's `String.prototype.at`.
                        let text = if f == Stdlib::At && i == 0 && t.is_string() {
                            ": for text, `s.slice(i, i + 1)`, `\"\"` past the end"
                        } else {
                            ""
                        };
                        return err(
                            "type-argument",
                            format!(
                                "{} expects `{}`, given `{t}`{text}",
                                contract_syntax::idioms::argument(name, i),
                                checks::roster_spelling(f, spec)
                            ),
                            arg.span(),
                        );
                    }
                }
                routes::location(f, args, scope, shapes)?;
                literals::check_required(f, args, *span)?;
                match (f, given.first()) {
                    // `first(list<T>)` is `option<T>` (LLP 1054.000 C4).
                    (Stdlib::First, Some(Ty::List(item))) => Ty::Option(item.clone()),
                    // `at(list<T>, number)` is `option<T>` (LLP 1006 §3).
                    (Stdlib::At, Some(Ty::List(item))) => Ty::Option(item.clone()),
                    _ => Ty::from_roster(f.returns()),
                }
            } else {
                return Err(calls::unknown_function(name, scope, shapes, *span));
            }
        }
        Expr::Unary(op, inner, span) => {
            if let Some(e) = calls::unquoted_token(*op, inner, scope, *span) {
                return Err(e);
            }
            let t = infer(inner, scope, shapes)?;
            if t == Ty::Unknown {
                return Ok(Ty::Unknown);
            }
            match (op, &t) {
                (UnOp::Neg, Ty::Number) => Ty::Number,
                (UnOp::Not, Ty::Bool) => Ty::Bool,
                _ => {
                    return err(
                        "type-operand",
                        format!("cannot apply `{op:?}` to `{t}`"),
                        *span,
                    )
                }
            }
        }
        Expr::Binary(op, a, b, span) => {
            let (ta, tb) = if matches!(op, BinOp::Eq | BinOp::Ne) {
                (enums::operand(a, b, scope, shapes)?, enums::operand(b, a, scope, shapes)?)
            } else {
                (infer(a, scope, shapes)?, infer(b, scope, shapes)?)
            };
            // An operand still `?` (a derive not yet settled in the fixpoint)
            // defers the whole expression; the fixpoint retries it.
            if ta == Ty::Unknown || tb == Ty::Unknown {
                return Ok(match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => Ty::Unknown,
                    _ => Ty::Bool,
                });
            }
            match op {
                BinOp::Add => match (&ta, &tb) {
                    (Ty::Number, Ty::Number) => Ty::Number,
                    (a, b) if a.is_string() && b.is_string() => Ty::String,
                    // @ref LLP 1116.016 D5 — `"Total: " + n` is a template.
                    (a, b)
                        if (a.is_string() && matches!(b, Ty::Number | Ty::Bool))
                            || (b.is_string() && matches!(a, Ty::Number | Ty::Bool)) =>
                    {
                        return err(
                            "type-operand",
                            format!("`+` joins two strings, given `{ta}` and `{tb}`: write a template, `` `Total: ${{n}}` `` for `\"Total: \" + n`"),
                            *span,
                        )
                    }
                    _ => {
                        return err(
                            "type-operand",
                            format!(
                                "`+` needs two numbers or two strings, given `{ta}` and `{tb}`"
                            ),
                            *span,
                        )
                    }
                },
                BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                    if ta != Ty::Number || tb != Ty::Number {
                        return err(
                            "type-operand",
                            format!("arithmetic needs numbers, given `{ta}` and `{tb}`"),
                            *span,
                        );
                    }
                    Ty::Number
                }
                // Two strings compare as JavaScript's `IsLessThan` does: in
                // UTF-16 code-unit order (LLP 1088 D1).
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if !(ta == Ty::Number && tb == Ty::Number || ta.is_string() && tb.is_string()) {
                        return err(
                            "type-operand",
                            format!(
                                "comparison needs two numbers or two strings, given `{ta}` and `{tb}`"
                            ),
                            *span,
                        );
                    }
                    Ty::Bool
                }
                BinOp::Eq | BinOp::Ne => {
                    if ta.unify(&tb).is_none() {
                        let note = records::nominal_note(&ta, &tb, shapes);
                        return err(
                            "type-operand",
                            format!("cannot compare `{ta}` with `{tb}`{note}"),
                            *span,
                        );
                    }
                    Ty::Bool
                }
                BinOp::And | BinOp::Or => {
                    if ta != Ty::Bool || tb != Ty::Bool {
                        return err(
                            "type-operand",
                            format!("`{op:?}` needs bools, given `{ta}` and `{tb}`"),
                            *span,
                        );
                    }
                    Ty::Bool
                }
            }
        }
        Expr::Ternary(..) | Expr::Match { .. } => {
            let (ta, tb) = arms(e, scope, shapes, infer)?;
            ta.unify(&tb).ok_or_else(|| disagree(e, &ta, &tb, shapes))?
        }
        Expr::Let {
            name,
            value,
            body,
            span,
        } => {
            let t = infer(value, scope, shapes)?;
            value_match::expr_cases(name, &t, body, *span)?;
            let mut inner = scope.clone();
            inner.push(vec![(name.clone(), Ref::Local(0), t)]);
            infer(body, &inner, shapes)?
        }
        Expr::Typed(value, ty, span) => {
            let t = infer(value, scope, shapes)?;
            ascribe(&t, value, ty, shapes, *span, scope)?
        }
        Expr::Arrow { span, .. } => {
            return err(
                "type-arrow-position",
                "an arrow function is only the callback of `map`, `filter` or `sortBy`: `xs.map((item, index) => …)`, `sortBy(xs, item => key)`",
                *span,
            )
        }
    })
}

/// The two arms of a ternary or a `match`, each typed by `leaf` once the
/// condition is a bool or the subject an option.
pub(crate) fn arms(
    e: &Expr,
    scope: &Scope,
    shapes: &Shapes,
    leaf: fn(&Expr, &Scope, &Shapes) -> Result<Ty, TypeError>,
) -> Result<(Ty, Ty), TypeError> {
    match e {
        Expr::Ternary(c, a, b, _) => {
            // Naming the type defers a condition still `?` (a derive the fixpoint has
            // not settled) the way `Binary` does: the message carries `?`, the
            // round skips it, and the strict pass reports what never types.
            let tc = infer(c, scope, shapes)?;
            if tc != Ty::Bool {
                return err(
                    "type-condition",
                    format!("a condition must be a bool, given `{tc}`"),
                    c.span(),
                );
            }
            Ok((leaf(a, scope, shapes)?, leaf(b, scope, shapes)?))
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => {
            let ts = infer(subject, scope, shapes)?;
            let Ty::Option(inner) = ts else {
                return err(
                    "type-match-subject",
                    format!("`match` needs an option, given `{ts}`"),
                    subject.span(),
                );
            };
            let mut inner_scope = scope.clone();
            inner_scope.push(vec![(var.clone(), Ref::Local(0), (*inner).clone())]);
            Ok((
                leaf(some, &inner_scope, shapes)?,
                leaf(none, scope, shapes)?,
            ))
        }
        _ => unreachable!("a ternary or a `match`"),
    }
}

/// Two arm types where one was needed.
pub(crate) fn disagree(e: &Expr, ta: &Ty, tb: &Ty, shapes: &Shapes) -> TypeError {
    let what = match e {
        Expr::Match { .. } => "`match` arms disagree",
        _ => "branches disagree",
    };
    let note = records::nominal_note(ta, tb, shapes);
    TypeError {
        id: "type-branches",
        message: format!("{what}: `{ta}` and `{tb}`{note}"),
        span: e.span(),
    }
}

/// Check shared shapes and functions, including a module without a root component.
/// Navigation uses the same declaration rules as executable compilation.
/// `strings` are the app's tables, which a `t(...)` in a `fn` body is checked against.
pub fn check_declarations(
    file: &File,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Shapes, TypeError> {
    let mut shapes = Shapes {
        strings,
        ..Shapes::default()
    };
    for c in &file.components {
        let derives = c.derives.iter().map(|d| d.expr.clone()).collect();
        shapes.derive_bodies.insert(c.name.clone(), derives);
        for a in &c.actions {
            shapes
                .actions
                .entry(a.name.clone())
                .or_insert_with(|| c.name.clone());
        }
    }
    shadows::declare(file, &mut shapes);
    shapes.sounds = file.sounds.iter().map(|s| s.source.clone()).collect();
    shapes.effects = (file.modules.iter())
        .filter(|m| m.kind == contract_syntax::ModuleKind::Send && m.answers.is_none())
        .map(|m| m.name.clone())
        .collect();
    shapes.widget_sources = (file.modules.iter())
        .filter(|m| m.answers_widget().is_some())
        .map(|m| m.name.clone())
        .collect();
    routes::declare(file, &mut shapes)?;
    selection::declare(&mut shapes);
    geometry::declare(&mut shapes);
    decorations::declare(&mut shapes);
    failure::declare(&mut shapes);
    for s in &file.shapes {
        if shapes.map.contains_key(&s.name) {
            // A compiler-declared shape (`Geometry`, `Failure`, `Router`, …) is not a second declaration
            // of the app's own (authoring bench).
            let message = if shapes.declared.contains(&s.name) {
                format!("shape `{}` declared twice", s.name)
            } else {
                format!(
                    "`{}` is a shape the compiler declares; name the app's shape another way",
                    s.name
                )
            };
            return err("type-duplicate-shape", message, s.span);
        }
        shapes.map.insert(s.name.clone(), Vec::new());
        shapes.declared.insert(s.name.clone());
    }
    enums::declare(&file.enums, &mut shapes)?;
    check_shape_cycles(file, &shapes)?;
    for s in &file.shapes {
        let mut fields = Vec::new();
        for f in &s.fields {
            let holder = format!("field `{}` of shape `{}`", f.name, s.name);
            fields.push((f.name.clone(), shapes.resolve_value(&f.ty, &holder)?));
        }
        shapes.map.insert(s.name.clone(), fields);
    }
    shapes.measure_shapes();
    for s in &file.shapes {
        shapes.bounded(&Ty::Record(s.name.clone()), s.span)?;
    }
    // Check `fn` signatures before bodies, which see only their parameters (LLP 1017 P5).
    // Calls expand bodies in place, so cycles are refused.
    // A `fn` shadows its roster namesake so adding a roster entry preserves existing calls.
    for f in &file.fns {
        // @ref LLP 1035.005.000 D3 — `Name(…)` builds a declared shape.
        if shapes.declared.contains(&f.name)
            || shapes.enums.contains_key(&f.name)
            || records::COMPILER_RECORDS.contains(&f.name.as_str())
        {
            return err(
                "type-fn-shape-name",
                format!(
                    "`fn {}` has a shape's name, and `{}(field=…)` builds that shape: pick another",
                    f.name, f.name
                ),
                f.span,
            );
        }
        if shapes.fns.contains_key(&f.name) {
            return err(
                "type-duplicate-fn",
                format!("`fn {}` declared twice", f.name),
                f.span,
            );
        }
        let mut params = Vec::new();
        for p in &f.params {
            let Some(t) = &p.ty else {
                return err(
                    "type-fn-param",
                    format!("parameter `{}` of `fn {}` needs a type", p.name, f.name),
                    p.span,
                );
            };
            params.push(
                shapes.resolve_value(t, &format!("parameter `{}` of `fn {}`", p.name, f.name))?,
            );
        }
        let ret = shapes.resolve_value(&f.ret, &format!("the result of `fn {}`", f.name))?;
        shapes.fns.insert(f.name.clone(), (params, ret));
        let names = f.params.iter().map(|p| p.name.clone()).collect();
        shapes
            .fn_bodies
            .insert(f.name.clone(), (names, f.body.clone()));
    }
    for f in &file.fns {
        let (params, ret) = &shapes.fns[&f.name];
        let mut scope = Scope::default();
        scope.push(
            f.params
                .iter()
                .enumerate()
                .map(|(i, p)| (p.name.clone(), Ref::Local(i as u32), params[i].clone()))
                .collect(),
        );
        let t = infer(&f.body, &scope, &shapes)?;
        if !checks::accepts_expr(ret, &f.body, &t, &scope, &shapes) {
            let note = records::nominal_note(ret, &t, &shapes);
            return err(
                "type-fn-return",
                format!(
                    "`fn {}` declares `{ret}` but its body is `{t}`{note}",
                    f.name
                ),
                f.body.span(),
            );
        }
    }
    checks::check_function_cycles(file)?;
    Ok(shapes)
}

/// Check a file: shared declarations, then every component. The first
/// refusal, as [`check_all`] orders them.
pub fn check(file: &File, style_attr: fn(&str) -> bool) -> Result<Checked<'_>, TypeError> {
    check_with_sites(file, false, style_attr, None).map_err(|mut all| all.swap_remove(0))
}

/// Check a file and report every independent refusal (at most
/// [`MAX_REFUSALS`]), call sites first; `mapped` retains source provenance.
/// `style_attr` says which attribute names set style rows; `strings` are the
/// app's tables, which `t(...)` is checked against.
pub fn check_all(
    file: &File,
    mapped: bool,
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Checked<'_>, Vec<TypeError>> {
    check_with_sites(file, mapped, style_attr, strings)
}

fn check_with_sites(
    file: &File,
    capture_sites: bool,
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Checked<'_>, Vec<TypeError>> {
    if file.components.is_empty() {
        return Err(vec![TypeError {
            id: "analyze-no-component",
            message: "a file needs a component".into(),
            span: Span::point(1, 1),
        }]);
    }
    let mut shapes = check_declarations(file, strings).map_err(|e| vec![e])?;
    shapes.style_attr = Some(style_attr);
    // A call naming both a host command and an action in its component's
    // scope, refused before anything expands (LLP 1089 D1).
    let ambiguous = contract_syntax::inline::calls::ambiguous(file);
    shapes.ambiguous = ambiguous.iter().map(|a| a.span).collect();
    shapes.free_calls = contract_syntax::inline::free_calls(file);
    let mut types = Types {
        shapes,
        components: Vec::new(),
    };
    let root = &file.components[0];
    // The root's entry stands in until the root itself is checked.
    types.components.push(ComponentTypes {
        name: root.name.clone(),
        props: root
            .props
            .iter()
            .chain(&root.injects)
            .map(|p| {
                p.ty.as_ref()
                    .and_then(|t| types.shapes.resolve(t).ok())
                    .unwrap_or(Ty::Unknown)
            })
            .collect(),
        ..ComponentTypes::default()
    });
    let mut sink = Sink::default();
    for a in &ambiguous {
        sink.push(TypeError {
            id: contract_syntax::inline::calls::Ambiguous::ID,
            message: a.message(),
            span: a.span,
        });
    }
    posts::check_targets(file, &types.shapes.ambiguous, &mut sink);
    // Each component's calls of its own actions, expanded in its own scope
    // before any body is checked (LLP 1089 D7): a child's body holds them.
    let (called, refused) = contract_syntax::inline::calls::expand_file(file);
    for e in refused {
        sink.push(TypeError {
            id: e.id,
            message: e.message,
            span: e.span,
        });
    }
    check_children(&called, &mut types, &mut sink);
    let mut child_uses = Sink::default();
    let mut refused_bindings = uses::check_child_uses(file, &types, &mut child_uses);
    // The root is checked against its inlined view, so a handler's real call
    // site (behind a child's prop) types the action's parameters.
    // The expanded root (LLP 1017 P4c): the inlined view plus every stateful
    // child's own declarations, lifted in — what lowering will lower.
    // A use that cannot be expanded is refused and left out; the rest of the
    // root is still checked, what it lacked reading as `?`.
    if called.components.len() > 1 {
        types.shapes.expanded_comparison = Some(Arc::default());
    }
    let mut before_expansion = sink.errors.len();
    let (mut expanded, independent) = loop {
        let (expanded, refused) =
            contract_syntax::expand_checked(&called, capture_sites, &refused_bindings);
        for e in refused {
            sink.push(TypeError {
                id: e.id,
                message: e.message,
                span: e.span,
            });
        }
        for error in &child_uses.errors {
            sink.push(error.clone());
        }
        let (independent, provider_errors) = check_root(
            file,
            &mut types,
            &expanded,
            &mut sink,
            &mut refused_bindings,
        );
        if provider_errors.is_empty() {
            break (expanded, independent);
        }
        // Provider types depend on expanded handlers. Once their scopes are
        // known, replace a refused value only where a data inject reads it.
        sink.errors.truncate(before_expansion);
        for error in provider_errors {
            sink.push(error);
        }
        before_expansion = sink.errors.len();
    };
    enums::check_authored_root(&called, &expanded, &mut types, &mut sink);
    persist::check(file, &types, &expanded, &mut sink);
    // What lowering lowers: each caller's names renamed apart from what its
    // callees read, after the checks spoke in the author's (LLP 1089 D7).
    contract_syntax::hygiene(&mut expanded, file);
    if sink.errors.is_empty() {
        Ok(Checked {
            file,
            types,
            expanded,
        })
    } else {
        let mut errors = uses::prefer_call_sites(sink.errors, independent, file, &types, &expanded);
        for e in &mut errors {
            uses::routes_owner(e, file);
        }
        Err(errors)
    }
}

/// Children are views over their props, checked standalone before the
/// root inlines them, so an error in a child is reported in its own terms.
fn check_children(file: &File, types: &mut Types, sink: &mut Sink) {
    // A resource over a data-sized list remains the root's (LLP 1035.005.004 D1).
    for c in file.components.iter().skip(1) {
        let listed = c.resources.iter().find(|r| r.each.is_some());
        if let Some(listed) = listed {
            let span = listed.span;
            sink.push(TypeError {
                id: "type-child-resource",
                // The rule and the root lead (chess #3): a root written
                // below its helpers reads as the child.
                message: tasks::child_owns(&file.components[0].name, c),
                span,
            });
        }
        if let Some(e) = tasks::reads_own_request(c) {
            sink.push(e);
        }
        if let Some(e) = tasks::foreign_source(file, c) {
            sink.push(e);
        }
    }
    for index in 1..file.components.len() {
        let ct = component::subtree::check(file, index, types, sink);
        types.components.push(ct);
    }
}

/// Check the expanded root and return the boundary between independent
/// errors and errors substitution may have caused, plus newly refused providers.
fn check_root(
    file: &File,
    types: &mut Types,
    expanded: &contract_syntax::Expanded,
    sink: &mut Sink,
    refused_bindings: &mut BTreeSet<Span>,
) -> (usize, Vec<TypeError>) {
    for u in &expanded.owned_uses {
        if let Some(repeat) = u.repeat {
            sink.push(tasks::repeated_owner(file, u, repeat));
        }
    }
    (tasks::starts_from_request(expanded).into_iter()).for_each(|e| sink.push(e));
    let independent = sink.errors.len();
    types.components[0] = component::check_component(
        &expanded.root,
        types,
        &component::Expansion::checked(expanded, file, types),
        &[],
        sink,
    );
    // @ref LLP 1048.000 D2 — each route's `pages=` source, in the root's seam.
    for row in file.routes.iter().flat_map(|r| &r.rows) {
        for field in row.fields.iter().filter(|f| f.name == "pages") {
            sink.keep_unit(routes::pages_source(
                row,
                field,
                &mut types.components[0],
                &types.shapes,
            ));
        }
    }
    let scope = types.component_scope(&expanded.root, &types.components[0]);
    let root = &file.components[0];
    uses::check_uses(&root.view, &scope, types, file, sink);
    // The plan has no type for an action. A used child's derive that holds
    // one is substituted where it binds it; the root's is lowered as a value.
    for (d, t) in expanded
        .root
        .derives
        .iter()
        .zip(&types.components[0].derives)
    {
        sink.keep_unit(held::value(t, &d.expr, "a derive of the root"));
    }
    let invalid = check_injects(root, &scope, types, file, sink, refused_bindings);
    (independent, invalid)
}

#[cfg(test)]
mod d11_diagnostic_tests {
    #[test]
    fn option_error_and_data_fields_name_failure_and_match() {
        for field in ["error", "data"] {
            let src = format!(
                "component App\n  state m: option<string> = none\n  view\n    text m.{field}\n"
            );
            let file = contract_syntax::parse(&src).unwrap();
            let err = crate::check(&file, |_| false)
                .err()
                .expect("expected type error");
            assert_eq!(err.id, "type-not-a-record", "{err:?}");
            assert!(
                err.message.contains("failure(m)") && err.message.contains("case some(v)"),
                "{err:?}"
            );
        }
    }
}

#[cfg(test)]
mod scope_tests;
