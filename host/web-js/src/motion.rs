//! The kernel's motion seam, as the compiler writes it (rt.js `mo`): which
//! nodes the motion engine follows, and what it is told about each.

use super::{value_js, Em};
use crate::code::Scope;
use crate::emit::{Site, Sites};
use crate::style;
use exact_kernel::{PropId, StyleId};
use exact_plan::{BindingKind, EventKind, NodesId, Plan, Value};
use std::collections::BTreeSet;
use std::fmt::Write as _;

const MAX_STATIC_SHARED_NAMES: usize = 16;

/// Name set for static `sharedElement` arrival analysis (`shared.js`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum NameSet {
    #[default]
    None,
    Static(BTreeSet<String>),
    Dynamic,
}

impl NameSet {
    fn insert(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        match self {
            Self::Dynamic => {}
            Self::None => {
                let mut names = BTreeSet::new();
                names.insert(name.to_owned());
                *self = Self::Static(names);
            }
            Self::Static(names) => {
                names.insert(name.to_owned());
                if names.len() > MAX_STATIC_SHARED_NAMES {
                    *self = Self::Dynamic;
                }
            }
        }
    }

    fn merge(&mut self, other: &Self) {
        match (&mut *self, other) {
            (_, Self::None) | (Self::Dynamic, _) => {}
            (_, Self::Dynamic) => *self = Self::Dynamic,
            (Self::None, Self::Static(names)) => *self = Self::Static(names.clone()),
            (Self::Static(a), Self::Static(b)) => {
                a.extend(b.iter().cloned());
                if a.len() > MAX_STATIC_SHARED_NAMES {
                    *self = Self::Dynamic;
                }
            }
        }
    }
}

/// Static summary of the `sharedElement` names (and which carry a layout curve) a subtree can mount.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SharedNames {
    all: NameSet,
    curved: NameSet,
}

impl SharedNames {
    fn is_empty(&self) -> bool {
        self.all == NameSet::None
    }

    fn insert(&mut self, name: &str, has_curve: bool) {
        self.all.insert(name);
        if has_curve {
            self.curved.insert(name);
        }
    }

    fn set_dynamic(&mut self, has_curve: bool) {
        self.all = NameSet::Dynamic;
        if has_curve {
            self.curved = NameSet::Dynamic;
        }
    }

    fn merge(&mut self, other: &Self) {
        self.all.merge(&other.all);
        self.curved.merge(&other.curved);
    }

    pub(super) fn js(&self) -> Option<String> {
        match (&self.all, &self.curved) {
            (NameSet::None, _) => None,
            (NameSet::Dynamic, NameSet::None) => Some("2".into()),
            (NameSet::Dynamic, _) => Some("1".into()),
            (NameSet::Static(all), NameSet::None) => {
                let mut s = serde_json::to_string(all).unwrap();
                s.pop();
                s.push_str(",0]");
                Some(s)
            }
            (NameSet::Static(all), NameSet::Static(curved)) if all == curved => {
                Some(serde_json::to_string(all).unwrap())
            }
            (NameSet::Static(all), NameSet::Static(curved)) => {
                let mut s = serde_json::to_string(all).unwrap();
                s.pop();
                s.push(',');
                s.push_str(&serde_json::to_string(curved).unwrap());
                s.push(']');
                Some(s)
            }
            (NameSet::Static(all), NameSet::Dynamic) => Some(serde_json::to_string(all).unwrap()),
        }
    }
}

/// Per-node and per-arm `sharedElement` arrival summaries for a plan.
pub(super) struct SharedPlan {
    pub(super) has_any: bool,
    pub(super) nodes: Vec<SharedNames>,
    pub(super) arms: Vec<SharedNames>,
}

impl SharedPlan {
    pub(super) fn new(
        plan: &Plan,
        sites: &Sites,
        parts: &[Option<exact_web::host::template::Parts>],
    ) -> Self {
        let any_binding = plan.nodes.iter().any(|row| {
            row.bindings
                .iter()
                .map(|b| plan.binding(b))
                .any(|b| b.kind == BindingKind::Prop && b.id == PropId::SharedElement as u16)
        });
        if !any_binding {
            return Self {
                has_any: false,
                nodes: Vec::new(),
                arms: Vec::new(),
            };
        }
        let mut nodes: Vec<Option<SharedNames>> = vec![None; plan.nodes.len()];
        let mut arms: Vec<Option<SharedNames>> = vec![None; plan.arms.len()];
        fn node_has_curve(
            plan: &Plan,
            parts: &[Option<exact_web::host::template::Parts>],
            n: u32,
        ) -> bool {
            parts
                .get(n as usize)
                .and_then(Option::as_ref)
                .is_some_and(|p| {
                    p.css.contains("--exact-layout-transition:")
                        || p.looks
                            .iter()
                            .any(|(_, css)| css.contains("--exact-layout-transition:"))
                })
                || plan
                    .node(NodesId(n))
                    .bindings
                    .iter()
                    .map(|b| plan.binding(b))
                    .any(|b| {
                        b.kind == BindingKind::Style && b.id == StyleId::LayoutTransition as u16
                    })
        }
        fn eval_node(
            plan: &Plan,
            sites: &Sites,
            parts: &[Option<exact_web::host::template::Parts>],
            n: u32,
            nodes: &mut [Option<SharedNames>],
            arms: &mut [Option<SharedNames>],
        ) -> SharedNames {
            if let Some(cached) = &nodes[n as usize] {
                return cached.clone();
            }
            let mut out = SharedNames::default();
            let curved = node_has_curve(plan, parts, n);
            for b in plan
                .node(NodesId(n))
                .bindings
                .iter()
                .map(|b| plan.binding(b))
            {
                if b.kind == BindingKind::Prop && b.id == PropId::SharedElement as u16 {
                    match style::literal(plan, plan.code(b.expr))
                        .as_ref()
                        .and_then(Value::as_str)
                    {
                        Some(s) => out.insert(s, curved),
                        None => out.set_dynamic(curved),
                    }
                }
            }
            for site in sites.of_node(n) {
                match *site {
                    Site::Node(child) => {
                        out.merge(&eval_node(plan, sites, parts, child, nodes, arms))
                    }
                    Site::Region(r) => {
                        for arm in plan.regions[r as usize].arms.iter() {
                            out.merge(&eval_arm(plan, sites, parts, arm.0, nodes, arms));
                        }
                    }
                }
            }
            nodes[n as usize] = Some(out.clone());
            out
        }
        fn eval_arm(
            plan: &Plan,
            sites: &Sites,
            parts: &[Option<exact_web::host::template::Parts>],
            a: u32,
            nodes: &mut [Option<SharedNames>],
            arms: &mut [Option<SharedNames>],
        ) -> SharedNames {
            if let Some(cached) = &arms[a as usize] {
                return cached.clone();
            }
            let mut out = SharedNames::default();
            for site in sites.of_arm(a) {
                match *site {
                    Site::Node(child) => {
                        out.merge(&eval_node(plan, sites, parts, child, nodes, arms))
                    }
                    Site::Region(r) => {
                        for arm in plan.regions[r as usize].arms.iter() {
                            out.merge(&eval_arm(plan, sites, parts, arm.0, nodes, arms));
                        }
                    }
                }
            }
            arms[a as usize] = Some(out.clone());
            out
        }
        for n in 0..plan.nodes.len() as u32 {
            eval_node(plan, sites, parts, n, &mut nodes, &mut arms);
        }
        for a in 0..plan.arms.len() as u32 {
            eval_arm(plan, sites, parts, a, &mut nodes, &mut arms);
        }
        let nodes: Vec<SharedNames> = nodes.into_iter().map(Option::unwrap_or_default).collect();
        let arms: Vec<SharedNames> = arms.into_iter().map(Option::unwrap_or_default).collect();
        let has_any = nodes.iter().any(|s| !s.is_empty()) || arms.iter().any(|s| !s.is_empty());
        Self {
            has_any,
            nodes,
            arms,
        }
    }
}

/// The rows presence plays (presence-glue.js, and shared.js for a route's
/// entrance and exit, LLP 1013.001): a node whose inline declarations hold
/// one registers with presence (`presence_registration`).
pub(super) const PRESENCE_ROWS: [&str; 4] = [
    "--exact-layout-transition:",
    "--exact-exit-animation:",
    "--exact-view-transition-new:",
    "--exact-view-transition-old:",
];

impl Em<'_> {
    /// A fitted text (LLP 1116.001 D1.4) and a symbol effect (LLP 1077 D12) among a
    /// node's inline declarations: the runtime piece that scales or plays them after
    /// each tree update.
    pub(super) fn after_updates_in(&mut self, declarations: &str) {
        for (property, piece) in [
            ("--exact-fit:", "fitTexts"),
            ("--exact-symbol-effect:", "symbolEffects"),
        ] {
            if declarations.contains(property) {
                let piece = self.uses.rt(piece);
                let _ = write!(self.out, "{piece}();");
            }
        }
    }

    /// Keyframe names in `plan` that rotate outside the screen plane, either
    /// directly (`spatial`) or by inheriting a non-Z `rotate` axis (`inherited`).
    pub(super) fn spatial_svg_keyframes(
        plan: &exact_plan::Plan,
    ) -> Result<(Vec<&str>, Vec<&str>), String> {
        let mut spatial = Vec::new();
        let mut inherited = Vec::new();
        for rule in &plan.keyframes {
            let frames =
                exact_motion::Keyframes::parse(plan.str(rule.css)).map_err(|e| e.to_string())?;
            let name = plan.str(rule.name);
            if frames.spatial_rotation() {
                spatial.push(name);
            }
            if frames
                .properties()
                .contains(&exact_motion::Property::Rotate)
                && frames
                    .track(
                        exact_motion::Property::Rotate,
                        exact_motion::Value::four(0., 1., 0., 0.),
                        false,
                        &exact_motion::Easing::Linear,
                    )
                    .iter()
                    .any(|(_, _, v)| v.y != 0. || v.z != 0.)
            {
                inherited.push(name);
            }
        }
        Ok((spatial, inherited))
    }

    /// Whether a literal binding on `node_type` still needs the runtime SVG rotation guard.
    pub(super) fn needs_svg_animation_guard(
        &self,
        node_type: exact_kernel::NodeType,
        kind: BindingKind,
        id: u16,
    ) -> bool {
        node_type.is_svg_element()
            && kind == BindingKind::Style
            && matches!(
                StyleId::from_bit(id as u32),
                Some(StyleId::Animation | StyleId::ExitAnimation)
            )
            && Self::spatial_svg_keyframes(self.plan)
                .map(|(spatial, inherited)| !spatial.is_empty() || !inherited.is_empty())
                .unwrap_or(true)
    }

    /// Resolve SVG rotation eligibility with the current animation name and axis.
    pub(super) fn svg_animation(
        &mut self,
        i: u32,
        id: StyleId,
        e: &str,
        f: &str,
        scope: &Scope,
    ) -> Result<Option<String>, String> {
        let plan = self.plan;
        let row = plan.node(NodesId(i));
        if !exact_kernel::NodeType::from_wire(row.node_type)
            .is_some_and(exact_kernel::NodeType::is_svg_element)
            || !matches!(id, StyleId::Animation | StyleId::ExitAnimation)
        {
            return Ok(None);
        }
        let (spatial, inherited) = Self::spatial_svg_keyframes(plan)?;
        if spatial.is_empty() && inherited.is_empty() {
            return Ok(None);
        }
        let binding = |id: StyleId| {
            row.bindings
                .iter()
                .map(|b| plan.binding(b))
                .find(|b| b.kind == BindingKind::Style && b.id == id as u16)
        };
        let rotate = match binding(StyleId::Rotate) {
            Some(b) => self.bound(i, e, &b, scope)?,
            None => "()=>0".into(),
        };
        let say = self.uses.rt("say");
        let spatial = serde_json::to_string(&spatial).unwrap();
        let inherited = serde_json::to_string(&inherited).unwrap();
        Ok(Some(format!(
            r#"()=>{{const v=({f})(),r=String(({rotate})()).trim().split(/\s+/),axis=r.length===4?(Number(r[0])!==0||Number(r[1])!==0):r.some(w=>/^[xy]$/i.test(w)),style=document.createElement('div').style;style.animation=v??'';const names=style.animationName.split(',').map(n=>n.trim().replace(/^['"]|['"]$/g,''));if(names.some(n=>{spatial}.includes(n)||axis&&{inherited}.includes(n))){{{say}('animation refused: spatial rotation on an SVG element; animate a box around the svg');return 'none'}}return v}}"#
        )))
    }

    /// Whether node `i` binds a route's entrance or exit, which loads
    /// shared.js as a written one does (LLP 1013.001 D1).
    pub(super) fn binds_route_part(&self, i: u32) -> bool {
        let parts = [
            StyleId::ViewTransitionNew as u16,
            StyleId::ViewTransitionOld as u16,
        ];
        (self.plan.node(NodesId(i)).bindings.iter())
            .map(|b| self.plan.binding(b))
            .any(|b| b.kind == BindingKind::Style && parts.contains(&b.id))
    }

    /// The runtime function that registers node `i` with presence, if any. A bound
    /// exit takes `px`, which keeps its value from the start of each commit and
    /// loads presence even when the first value is `none`. A literal exit tracks only
    /// its region membership (`fixedExit`). Another node takes `pr`
    /// when `inline` (the declarations `rows::presence_decls` moved inline)
    /// holds one of `PRESENCE_ROWS`. The other inline declarations (a press, a
    /// fit, a timeline) belong to other pieces and load no presence.
    pub(super) fn presence_registration(&self, i: u32, inline: &str) -> Option<&'static str> {
        let declares = inline
            .split_inclusive(';')
            .any(|decl| PRESENCE_ROWS.iter().any(|row| decl.starts_with(row)));
        let bound_exit = self
            .plan
            .node(NodesId(i))
            .bindings
            .iter()
            .map(|b| self.plan.binding(b))
            .any(|b| {
                b.kind == BindingKind::Style
                    && b.id == StyleId::ExitAnimation as u16
                    && style::literal(self.plan, self.plan.code(b.expr)).is_none()
                    && crate::presence::exit_animations(self.plan, self.plan.code(b.expr), false)
                        .held
                        .values()
                        .any(Option::is_some)
            });
        if bound_exit {
            Some("px")
        } else if inline
            .split(';')
            .any(|d| d.starts_with("--exact-exit-animation:"))
        {
            Some("fixedExit")
        } else {
            (declares || self.binds_route_part(i)).then_some("pr")
        }
    }

    /// Install probes before mounting a plan with exits, bound layout transitions, or `sharedElement`, which also
    /// links shared.js.
    pub(super) fn presence_bindings(&mut self, body: &mut String) {
        if ["px", "fixedExit", "lt"]
            .iter()
            .any(|name| self.uses.names.contains(*name))
        {
            let install = self.uses.rt("usePresenceBindings");
            let probes = self.uses.rt("presenceUse");
            let _ = write!(body, "{install}({probes}());");
        }
        if self.shared.has_any {
            let install = self.uses.rt("sharedRegions");
            let shared = self.uses.rt("useShared");
            let _ = write!(body, "{install}();{shared}();");
        }
    }

    pub(super) fn shared_when_arg(&self, arms: exact_plan::ArmsRange, scope: &Scope) -> String {
        if !self.shared.has_any {
            return String::new();
        }
        let mut iter = arms.iter();
        let s0 = iter
            .next()
            .and_then(|a| self.shared.arms[a.0 as usize].js());
        let s1 = iter
            .next()
            .and_then(|a| self.shared.arms[a.0 as usize].js());
        match (s0, s1) {
            (None, None) => String::new(),
            (Some(a0), None) => format!(",{}", scope.operand(format!("[{a0}]"))),
            (a0, Some(a1)) => format!(
                ",{}",
                scope.operand(format!("[{},{}]", a0.unwrap_or_else(|| "0".into()), a1))
            ),
        }
    }

    pub(super) fn shared_arm_js(&self, arm: u32, scope: &Scope) -> Option<String> {
        self.shared
            .has_any
            .then(|| {
                self.shared.arms[arm as usize]
                    .js()
                    .map(|js| scope.operand(js))
            })
            .flatten()
    }

    pub(super) fn shared_node_js(&self, node: u32, scope: &Scope) -> Option<String> {
        self.shared
            .has_any
            .then(|| {
                self.shared.nodes[node as usize]
                    .js()
                    .map(|js| scope.operand(js))
            })
            .flatten()
    }

    /// Whether the motion engine follows node `i`: one a swipe holds, a
    /// swipe's indicator, one whose `transition` can be a spring (css.rs
    /// leaves springs to the engine), a transform drag's target, or a drag
    /// timeline's source.
    pub(crate) fn is_motion_node(&self, i: u32) -> bool {
        let plan = self.plan;
        let row = &plan.node(NodesId(i));
        let binding = |id: u16, kind: BindingKind| {
            row.bindings
                .iter()
                .map(|b| plan.binding(b))
                .find(|b| b.kind == kind && b.id == id)
        };
        let swiped = row.handlers.iter().any(|h| {
            matches!(
                plan.handler(h).event,
                EventKind::Swiperight | EventKind::Swipeleft
            )
        });
        let indicator =
            binding(PropId::SwipeIndicator as u16, BindingKind::Prop).is_some_and(|b| {
                !matches!(
                    style::literal(plan, plan.code(b.expr)),
                    Some(Value::Bool(false))
                )
            });
        let spring = binding(StyleId::Transition as u16, BindingKind::Style).is_some_and(|b| {
            match style::literal(plan, plan.code(b.expr)) {
                Some(v) => v
                    .as_str()
                    .is_some_and(|t| t.to_ascii_lowercase().contains("spring")),
                // Settled derives, state and resource answers are opaque here;
                // any computed transition can select a spring (LLP 1047 D2).
                None => true,
            }
        });
        let target = self.transforms.contains(&i);
        // A drag timeline's source: the motion piece resolves the plan's
        // timeline names (motion-glue.js `followTimelines`, LLP 1057.003 D5).
        let source = binding(StyleId::DragTimeline as u16, BindingKind::Style).is_some();
        swiped || indicator || spring || target || source || self.heights.contains(&i)
    }

    /// A node the motion engine follows (rt.js `mo`, the kernel's motion
    /// seam): one a swipe holds, a swipe's indicator, or one whose
    /// `transition` can be a spring (css.rs leaves springs to the engine).
    pub(crate) fn motion_node(&mut self, i: u32, e: &str, scope: &Scope) -> Result<(), String> {
        if !self.is_motion_node(i) {
            return Ok(());
        }
        let plan = self.plan;
        let row = &plan.node(NodesId(i));
        let binding = |id: u16, kind: BindingKind| {
            row.bindings
                .iter()
                .map(|b| plan.binding(b))
                .find(|b| b.kind == kind && b.id == id)
        };
        self.motion = true;
        let mut values = Vec::new();
        for (id, initial) in [
            (StyleId::Translate, "0"),
            (StyleId::Scale, "1"),
            (StyleId::Rotate, "0"),
            (StyleId::Opacity, "1"),
            (StyleId::Transition, "\"\""),
            (StyleId::TranslateVelocity, "null"),
        ] {
            values.push(match binding(id as u16, BindingKind::Style) {
                None => initial.to_string(),
                Some(b) => match style::literal(plan, plan.code(b.expr)) {
                    Some(v) => value_js(&v),
                    None => format!("(({})()??{initial})", self.bound(i, e, &b, scope)?),
                },
            });
        }
        let drag = self.heights.contains(&i);
        if let Some(height) = binding(StyleId::Height as u16, BindingKind::Style) {
            exact_motion::link_transitions();
            let follows =
                binding(StyleId::Transition as u16, BindingKind::Style).is_some_and(|b| {
                    style::literal(plan, plan.code(b.expr)).is_none_or(|v| {
                        v.as_str()
                            .and_then(|s| exact_motion::Transitions::parse(s).ok())
                            .is_some_and(|row| {
                                row.matching(exact_motion::Property::Height)
                                    .is_some_and(|t| {
                                        matches!(t.timing, exact_motion::TimingFunction::Spring(_))
                                    })
                            })
                    })
                });
            if follows || drag {
                values.push(match style::literal(plan, plan.code(height.expr)) {
                    Some(v) => value_js(&v),
                    None => format!("({})()", self.bound(i, e, &height, scope)?),
                });
                if drag {
                    values.push(if follows { "\"both\"" } else { "\"drag\"" }.into());
                }
            }
        }
        let mo = self.uses.rt("mo");
        let _ = write!(self.out, "{mo}({e},()=>[{}]);", values.join(","));
        Ok(())
    }

    /// Possible owners need their authored motion values registered before a
    /// drag starts. The live binding is resolved from the DOM after each commit;
    /// only a literal mismatch can rule an ancestor out here.
    pub(super) fn drag_targets(&self, prop: PropId) -> std::collections::BTreeSet<u32> {
        let plan = self.plan;
        let binding = |i: u32, prop: PropId| {
            plan.node(NodesId(i))
                .bindings
                .iter()
                .map(|b| plan.binding(b))
                .find(|b| b.kind == BindingKind::Prop && b.id == prop as u16)
        };
        let mut out = std::collections::BTreeSet::new();
        for i in 0..plan.nodes.len() as u32 {
            let Some(b) = binding(i, prop) else {
                continue;
            };
            let name = style::literal(plan, plan.code(b.expr));
            if name
                .as_ref()
                .is_some_and(|v| v.as_str().is_none_or(str::is_empty))
            {
                continue;
            }
            let mut at = self.parent_of(i);
            while let Some(p) = at {
                if let Some(id) = binding(p, PropId::Id) {
                    let id = style::literal(plan, plan.code(id.expr));
                    let possible = match (&name, &id) {
                        (_, Some(id)) if id.as_str().is_none_or(str::is_empty) => false,
                        (Some(name), Some(id)) => name.as_str() == id.as_str(),
                        _ => true,
                    };
                    if possible {
                        out.insert(p);
                    }
                }
                at = self.parent_of(p);
            }
        }
        out
    }

    pub(super) fn reorder_handle(&self, i: u32) -> bool {
        let plan = self.plan;
        plan.node(NodesId(i))
            .bindings
            .iter()
            .map(|b| plan.binding(b))
            .any(|b| b.kind == BindingKind::Prop && b.id == PropId::ReorderFor as u16)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn delegated_spring_transitions_are_not_reported_as_skipped() {
        let mut warnings = Vec::new();
        for transition in [
            "translate -exact-spring()",
            "translate -exact-spring(),\n      opacity -exact-spring()",
        ] {
            let plan = contract::compile(&format!(
                r#"component App
  view
    column
      view translate="100px 0px" transition=(
        {literal}
      )
      view translate="200px 0px" transition=(
        {literal}
      )
"#,
                literal = serde_json::to_string(transition).unwrap(),
            ))
            .unwrap();
            let emitted = crate::emit::emit(&plan, false, false).unwrap();
            assert!(emitted.motion, "{transition}");
            warnings.extend(emitted.warnings);
        }
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn computed_transitions_register_motion_without_guessing_their_values() {
        for (declarations, transition, motion) in [
            ("", "\"translate 400ms ease\"", false),
            ("", "\"none\"", false),
            ("", "\"translate -exact-spring(140, 10, 1)\"", true),
            ("  derive spring = \"translate -exact-spring(140, 10, 1)\"\n", "spring", true),
            ("  state spring = \"none\"\n", "spring", true),
            ("  derive spring = \"translate -exact-spring(140, 10, 1)\"\n  derive curve = spring\n", "curve", true),
        ] {
            let plan = contract::compile(&format!(
                "component App\n{declarations}  view\n    view translate=\"100px 0px\" transition={transition}\n"
            )).unwrap();
            let emitted = crate::emit::emit(&plan, false, false).unwrap();
            assert_eq!(emitted.motion, motion, "{declarations}{transition}");
        }
    }
}
