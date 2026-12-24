//! Resolve plan admission failures to the declarations that supplied them.
use super::SourceMap;
use crate::{CompileError, RelatedLocation};
use contract_syntax::Span;
use exact_core_plan::AdmissionSite;
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{
    bytecode::Instruction, ActionsId, BindingKind, BindingsId, NodesId, Opcode, Plan, StrId,
};
use std::collections::BTreeSet;
use std::path::Path;

/// Expand shared declarations in plan order. A node-specific refusal stays
/// on its owner. An unattached binding still needs a plan-level diagnostic.
pub fn binding_declarations(
    plan: &Plan,
    mut sites: BTreeSet<AdmissionSite>,
) -> Vec<(Option<NodesId>, BindingsId)> {
    use AdmissionSite::{Binding, NodeBinding};
    let mut uses = Vec::new();
    if sites.is_empty() {
        return uses;
    }
    for (index, node) in plan.nodes.iter().enumerate() {
        let owner = NodesId(index as u32);
        for id in node.bindings.iter() {
            if sites.contains(&Binding(id)) || sites.contains(&NodeBinding(owner, id)) {
                uses.push((Some(owner), id));
            }
        }
    }
    for &(_, id) in &uses {
        sites.remove(&Binding(id));
    }
    uses.extend(sites.into_iter().filter_map(|s| match s {
        Binding(id) => Some((None, id)),
        _ => None,
    }));
    uses
}

#[path = "press_detail.rs"]
mod press_detail;

fn alert_checkbox_refusal(target: &str, span: Span) -> CompileError {
    let remedy = if target == "ios" {
        "Use a plain `dialog` without `role=\"alertdialog\"` and add `switch` to the checkbox."
    } else {
        "Keep the checkbox in a plain `dialog` by removing `role=\"alertdialog\"`."
    };
    contract_lower::LowerError {
        id: "lower-alertdialog",
        span,
        message: format!("`{target}` cannot show a checkbox in a native alert. {remedy}"),
    }
    .into()
}

pub(crate) fn check_saved_host_support(plan: &Plan, target: &str) -> Result<(), Vec<CompileError>> {
    let mut errors = Vec::new();
    if target != "web" && crate::has_mounted_reorder(plan) {
        errors.push(crate::collection::grid_refusal(target, Span::default()).into());
    }
    if !matches!(target, "macos" | "web") && exact_core_plan::alert_checkboxes(plan) {
        errors.push(alert_checkbox_refusal(target, Span::default()));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub(crate) fn section_reorder_error(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "web")).then(|| contract_lower::LowerError {
        id: "lower-reorder-collection",
        message: format!("`{target}` cannot reorder a grouped section. Remove `reorderdrop` and `reorderFor` or target iOS or web."),
        span,
    }.into())
}

impl SourceMap {
    /// Reads in the actions that survived publication pruning.
    pub fn event_fields(&self) -> &contract_lower::EventFields {
        &self.sites.event_fields
    }

    /// Name each authored construct that `target` cannot run.
    pub(crate) fn check_host_support(
        &self,
        target: &str,
        plan: &Plan,
    ) -> Result<(), Vec<CompileError>> {
        let sites = self.unpruned().map_or(&self.sites, |(_, map)| &map.sites);
        let mut errors = Vec::new();
        let refusal = |id, span, message| {
            CompileError::from(contract_lower::LowerError { id, message, span })
        };
        if let Some(error) = sites
            .form_width
            .and_then(|span| crate::module_targets::form_width_refusal(target, span))
        {
            errors.push(error);
        }
        let split = sites.split_read;
        if let Some(span) = split.filter(|_| !crate::module_targets::can_read_split(target)) {
            errors.push(refusal(
                "route-split-target",
                span,
                Plan::SPLIT_REMEDY.into(),
            ));
        }
        if let Some(span) = sites.list_selection.filter(|_| target != "macos") {
            errors.push(crate::module_targets::list_selection_refusal(target, span));
        }
        if let Some(span) = sites.textarea_dismissal.filter(|_| target != "ios") {
            errors.push(refusal(
                "lower-attr-tag", span,
                format!("`{target}` cannot dismiss the keyboard by dragging a `textarea`. Omit `keyboardDismissMode`. To dismiss explicitly, call `blur()` from a Done button."),
            ));
        }
        if let Some(error) = sites
            .list_action
            .and_then(|span| crate::module_targets::list_action_refusal(target, span))
        {
            errors.push(error);
        }
        if target == "web" {
            return self.resolve_refusals(errors);
        }
        if matches!(target, "ios" | "macos") && !sites.share_paths.is_empty() {
            let message = format!(
                "`{target}` cannot share files yet. `exactPage().canShareFiles` is false even with `fs.read`. \
                 Share text with `text=` or a picture with `files=[\"#id\"]`."
            );
            for &span in &sites.share_paths {
                errors.push(refusal("share-file-target", span, message.clone()));
            }
        }
        if let Some(span) = sites.atoms {
            errors.push(refusal(
                "lower-atom-field", span,
                format!("`{target}` cannot draw inline atoms. Remove `atoms` and `atomFaces` to show the source or target web."),
            ));
        }
        for (tag, uses) in &sites.svg_filters {
            let mut uses = uses.iter().copied();
            let Some(span) = uses.next() else { continue };
            let message = format!(
                "`{target}` cannot draw SVG `{tag}`. Remove the inline filter and its references or target web."
            );
            let mut error = refusal("lower-svg-content", span, message);
            error.related = uses
                .map(|span| RelatedLocation {
                    span,
                    file: None,
                    note: format!("Another use of `{tag}`."),
                })
                .collect();
            errors.push(error);
        }
        for &span in &sites.grid_reorder {
            errors.push(crate::collection::grid_refusal(target, span).into());
        }
        for &span in &sites.frame_sizing {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!(
                    "`{target}` does not support `frame-sizing`. Omit `frame-sizing` or target web."
                ),
            ));
        }
        if let Some(span) = sites.scale_pair {
            errors.push(refusal(
                "lower-keyframes",
                span,
                format!("`{target}` cannot play two-factor `scale` keyframes. Use one factor for both axes or target web."),
            ));
        }
        if let Some(span) = sites.backdrop {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!(
                    "`{target}` cannot paint a dialog's `::backdrop`. Omit the part or target web."
                ),
            ));
        }
        if target != "macos" {
            for &span in &sites.alert_checkboxes {
                errors.push(alert_checkbox_refusal(target, span));
            }
        }
        let detail = sites.event_fields.get("MouseEvent.detail");
        if let Some(read) = detail.filter(|_| matches!(target, "ios" | "android")) {
            let plan = self.unpruned().map_or(plan, |(plan, _)| plan);
            if let Some((node, kind)) = press_detail::unsupported(plan, &read.actions, target) {
                errors.push(refusal(
                    "mouse-detail-target", sites.nodes[node].span,
                    format!("On `{target}` a native {kind} supplies no pointer count for `press`. Omit `MouseEvent.detail` here or use an ordinary button in the page."),
                ));
            }
        }
        let counts = matches!(target, "macos" | "ios" | "android");
        if let Some(read) = detail.filter(|_| !counts) {
            errors.push(refusal(
                "mouse-detail-target", read.first,
                format!("`{target}` cannot distinguish clicks from keyboard or assistive presses. Omit `MouseEvent.detail` or target web, macOS, iOS or Android."),
            ));
        }
        if let Some(read) = sites.event_fields.get("FocusEvent.within") {
            errors.push(refusal(
                "focus-within-target", read.first,
                format!("`{target}` does not report the other focused element. Comparing whole events also reads `FocusEvent.within`. Use the ID fields or target web."),
            ));
        }
        if let Some(span) = sites.section_reorder {
            errors.extend(section_reorder_error(target, span));
        }
        if let Some(span) = sites.interest.filter(|_| target != "macos") {
            errors.push(refusal(
                "lower-attr-tag", span,
                format!("`interestfor` needs hover and keyboard tooltip presentation on `{target}`. Use `aria-describedby` for help text or an explicit `showPopover` on hosts with popovers."),
            ));
        }
        use exact_plan::EventKind::{Focusin, Focusout, Press};
        if target != "macos"
            && plan
                .handlers
                .iter()
                .any(|h| matches!(h.event, Focusin | Focusout))
        {
            let mut cache = Default::default();
            let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(plan, &mut cache);
            let mut owners = BTreeSet::new();
            let mut forms = BTreeSet::new();
            for (index, node) in plan.nodes.iter().enumerate() {
                // A form can observe its fields even when it also has a submit button.
                if node.node_type == NodeType::TextInput as u8 {
                    forms.extend(mounts.ancestors(&node));
                    continue;
                }
                if !(matches!(
                    NodeType::from_wire(node.node_type),
                    Some(NodeType::Control | NodeType::Pressable)
                ) || exact_core_plan::binds_focus_or_link(plan, &node)
                    || node.handlers.iter().any(|h| plan.handler(h).event == Press))
                {
                    continue;
                }
                // A shared child can bubble to each call site, including slot fills.
                owners.insert(NodesId(index as u32));
                owners.extend(mounts.ancestors(&node));
            }
            for &owner in owners.difference(&forms) {
                for id in plan.node(owner).handlers.iter() {
                    let event = plan.handler(id).event;
                    let name = match event {
                        Focusin => "focusin",
                        Focusout => "focusout",
                        _ => continue,
                    };
                    let index = owner.0 as usize;
                    if let Some(span) = self
                        .handler_source(index, event)
                        .map(|(_, s)| s)
                        .or_else(|| self.node(index).map(|(_, (s, _))| s))
                    {
                        errors.push(refusal("lower-attr-tag", span, format!(
                                "`{target}` cannot deliver `{name}` from a non-field control. Select the pane explicitly with `press` or target macOS or web."
                            )));
                    }
                }
            }
        }
        self.resolve_refusals(errors)
    }

    fn resolve_refusals(&self, errors: Vec<CompileError>) -> Result<(), Vec<CompileError>> {
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors
                .into_iter()
                .map(|e| self.sources.resolve(e))
                .collect())
        }
    }

    /// Resolve a host style key that already names the node that rejected it.
    pub fn named_binding_source(&self, index: usize, name: &str) -> Option<(&Path, Span)> {
        let (kind, id) = style_id_by_key(name)
            .map(|id| (BindingKind::Style, id as u16))
            .or_else(|| prop_id_by_key(name).map(|id| (BindingKind::Prop, id)))?;
        self.binding_source(index, kind, id)
            .or_else(|| self.node(index).map(|(file, (start, _))| (file, start)))
    }

    /// Locate a refusal reported only by its admission key. A specific site
    /// takes precedence even when it has no corresponding source declaration.
    pub fn admission_key_ranges(
        &self,
        plan: &Plan,
        host: &str,
        key: &str,
    ) -> Vec<exact_diag::Range> {
        use AdmissionSite::{Binding, Handler, Node};
        if let Some(name) = key.strip_prefix("command.") {
            return self.command_ranges(plan, host, name);
        }
        let attribute = key.strip_prefix("value.").unwrap_or(key);
        let binding = attribute
            .strip_prefix("style.")
            .and_then(style_id_by_key)
            .map(|id| (BindingKind::Style, id as u16))
            .or_else(|| {
                let name = attribute.strip_prefix("prop.")?;
                prop_id_by_key(name).map(|id| (BindingKind::Prop, id))
            });
        let mut sites = BTreeSet::new();
        if let Some((kind, wire)) = binding {
            for (idx, b) in plan.bindings.iter().enumerate() {
                if b.kind == kind && b.id == wire {
                    sites.insert(Binding(BindingsId(idx as u32)));
                }
            }
        } else if let Some(name) = key.strip_prefix("handlers.event.") {
            for (idx, node) in plan.nodes.iter().enumerate() {
                for id in node.handlers.iter() {
                    let event = plan.handler(id).event;
                    if format!("{event:?}").eq_ignore_ascii_case(name) {
                        sites.insert(Handler(NodesId(idx as u32), id));
                    }
                }
            }
        } else if let Some(name) = key.strip_prefix("node.") {
            for (idx, node) in plan.nodes.iter().enumerate() {
                let audio =
                    name == "video" && exact_core_plan::native_tables::is_audio(plan, &node);
                if !audio
                    && NodeType::from_wire(node.node_type)
                        .is_some_and(|ty| ty.name().eq_ignore_ascii_case(name))
                {
                    sites.insert(Node(NodesId(idx as u32)));
                }
            }
        } else if key == "regions.container" {
            // A direct conditional can lift the root SVG into one drawing per arm.
            for (idx, node) in plan.nodes.iter().enumerate() {
                if node.parent.is_none()
                    && node.node_type == NodeType::Svg as u8
                    && node
                        .arm
                        .is_some_and(|arm| plan.region(plan.arm(arm).region).parent.is_none())
                {
                    sites.insert(Node(NodesId(idx as u32)));
                }
            }
        }
        self.admission_ranges(plan, &sites)
    }

    /// Each authored call once, including uses of an imported alias.
    fn call_sites(
        &self,
        plan: &Plan,
        actions: impl Iterator<Item = ActionsId>,
        matches: impl Fn(Instruction, StrId) -> bool,
    ) -> BTreeSet<(&Path, Span)> {
        let mut sites = BTreeSet::new();
        for id in actions {
            let body = plan.code_at(plan.action(id).body);
            for op in exact_plan::bytecode::instructions_of(body).flatten() {
                let name = match op.op {
                    Opcode::Command => op.args[0],
                    Opcode::Send => op.args[1],
                    _ => continue,
                };
                if matches(op, StrId(name as u32)) {
                    sites.extend(self.command(id, op.pc));
                }
            }
        }
        sites
    }

    /// An unsupported overload shares its spelling with calls the host can run.
    fn command_ranges(&self, plan: &Plan, host: &str, name: &str) -> Vec<exact_diag::Range> {
        use exact_core_plan::{native_action_entries, AdmissionHost::AppKit};
        let clipboard = name == "copyText" && plan.module_named(name).is_none();
        let command = |ins: Instruction, id| {
            let called = plan.str(id);
            let arity = ins.args[1];
            ins.op == Opcode::Command
                && match name {
                    _ if clipboard => exact_core_plan::clipboard_command(plan, called),
                    "openURL.reply" => called == "openURL" && arity == 2,
                    "setSelectionRange.direction" => called == "setSelectionRange" && arity == 4,
                    _ if host == "macos" && AppKit.is_text_export(plan, called, arity) => {
                        name == "saveFile.text"
                    }
                    _ => called == name,
                }
        };
        let sites = if clipboard || name == "saveFile.text" {
            self.call_sites(plan, native_action_entries(plan), command)
        } else {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            self.call_sites(plan, actions, command)
        };
        self.site_ranges(sites)
    }

    /// A module refusal names the source shared by calls and resources.
    /// A send refusal covers only the matching `send` calls.
    pub fn admission_ranges(
        &self,
        plan: &Plan,
        ids: &BTreeSet<AdmissionSite>,
    ) -> Vec<exact_diag::Range> {
        use AdmissionSite::{Binding, ModuleSource, NodeBinding, Send};
        let locate = |site| self.admission_source(plan, site);
        let mut sites: BTreeSet<_> = ids.iter().copied().filter_map(locate).collect();
        if ids.iter().any(|s| matches!(s, ModuleSource(_) | Send(_))) {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            sites.extend(self.call_sites(plan, actions, |op, name| {
                ids.contains(&ModuleSource(name))
                    || (op.op == Opcode::Send && ids.contains(&Send(name)))
            }));
            for (index, resource) in plan.resources.iter().enumerate() {
                if ids.contains(&ModuleSource(resource.source)) {
                    sites.extend(self.resource_source(exact_plan::ResourcesId(index as u32)));
                }
            }
        }
        let shared = ids.iter().copied().filter(|s| matches!(s, Binding(_)));
        for (node, id) in binding_declarations(plan, shared.collect()) {
            sites.extend(node.and_then(|n| locate(NodeBinding(n, id))));
        }
        self.site_ranges(sites)
    }

    fn site_ranges(&self, sites: BTreeSet<(&Path, Span)>) -> Vec<exact_diag::Range> {
        sites
            .into_iter()
            .filter_map(|(file, span)| {
                let (_, text, _) = self.source_at(span)?;
                let (start, end) = crate::edits::span_byte_range(text, span)?;
                Some(exact_diag::Range::in_text(
                    file.to_string_lossy(),
                    text,
                    start,
                    end,
                ))
            })
            .collect()
    }
}

fn style_id_by_key(name: &str) -> Option<StyleId> {
    let kebab = name.replace('_', "-");
    StyleId::ALL.iter().copied().find(|id| {
        let s = id.name();
        s == name || s == kebab || s.trim_start_matches('-') == kebab
    })
}

fn prop_id_by_key(name: &str) -> Option<u16> {
    PropId::ALL
        .iter()
        .find(|id| id.name().eq_ignore_ascii_case(name))
        .map(|&id| id as u16)
}
