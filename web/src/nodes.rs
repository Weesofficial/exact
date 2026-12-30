//! Every generated kind has a web disposition. The element's namespace is
//! data in both the static markup and the live row (LLP 1172.011 E3).
use exact_kernel_style::{NodeType, PropId, PropList, StyleId};
use exact_plan::{EventKind, NodesRow, Opcode};

pub(crate) const SVG: &str = "http://www.w3.org/2000/svg";
pub(crate) const HTML: &str = "http://www.w3.org/1999/xhtml";
const SELECT_ROLE: &str = "combobox";
pub(crate) const FILE_INPUT: &str =
    "file inputs need picker and file-record delivery; use an app web module with pickFiles";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    Element(&'static str, &'static str),
    Behaviour(&'static str),
    FilterPrimitive,
}

pub(crate) fn heading_tag(props: &exact_kernel_style::PropList) -> Result<Option<String>, String> {
    let level = props.heading();
    if level.is_some_and(|n| !(1..=6).contains(&n)) {
        return Err("Heading level must be 1 to 6".into());
    }
    Ok(level.map(|n| format!("h{n}")))
}

/// The compiler colours a link of text. Any other is the author's row or button, which inherits
/// (LLP 1115). A `role="link"` that the author writes keeps the browser's colour; every link has
/// that role unwritten.
pub(crate) fn inherits_ink(
    plan: &crate::plan::Plan,
    site: usize,
    node: &NodesRow,
    tag: &str,
) -> bool {
    tag == "a"
        && crate::mode::style(plan, node, StyleId::TextColor).is_none()
        && !super::props::binding(plan, site, PropId::AccessibilityRole)
            .is_some_and(|b| b.written && crate::plan::literal_string(plan, b.expr) == Some("link"))
}

pub(crate) fn default_css(kind: NodeType, tag: &str, explicit_overflow: bool) -> &'static str {
    match (kind, explicit_overflow) {
        (NodeType::View, _) if tag == "fieldset" => {
            "margin:0;padding:0;border:0;min-inline-size:0;"
        }
        (NodeType::View, _) if tag == "legend" => "padding:0;",
        (NodeType::List | NodeType::ScrollView, false) => "overflow-y:auto;",
        (NodeType::Canvas, _) => crate::drawing::WRAPPER,
        _ => "",
    }
}

pub(crate) const fn disposition(kind: NodeType) -> Disposition {
    use Disposition::*;
    use NodeType::*;
    match kind {
        View | Text | ScrollView | List => Element("div", HTML),
        Image => Element("img", HTML),
        TextInput => Element("input", HTML),
        Pressable | Control => Element("button", HTML),
        Svg | SvgViewport => Element("svg", SVG),
        SvgGroup => Element("g", SVG),
        SvgPath => Element("path", SVG),
        SvgPolyline => Element("polyline", SVG),
        SvgPolygon => Element("polygon", SVG),
        SvgCircle => Element("circle", SVG),
        SvgLine => Element("line", SVG),
        SvgRect => Element("rect", SVG),
        SvgEllipse => Element("ellipse", SVG),
        SvgDefs => Element("defs", SVG),
        SvgLinearGradient => Element("linearGradient", SVG),
        SvgRadialGradient => Element("radialGradient", SVG),
        SvgStop => Element("stop", SVG),
        SvgUse => Element("use", SVG),
        SvgSymbol => Element("symbol", SVG),
        SvgClipPath => Element("clipPath", SVG),
        SvgText => Element("text", SVG),
        SvgTSpan => Element("tspan", SVG),
        SvgMarker => Element("marker", SVG),
        SvgMask => Element("mask", SVG),
        SvgPattern => Element("pattern", SVG),
        SvgForeignObject => Element("foreignObject", SVG),
        SvgFilter => Element("filter", SVG),
        SvgFe => FilterPrimitive,
        Head => Element("template", HTML),
        NativeView => Behaviour("a native module needs its own web implementation"),
        Canvas => Behaviour("a drawing surface needs its renderer and lifecycle"),
        WebView => Element("iframe", HTML),
        Video => Element("video", HTML),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Any,
    Input,
    FormControl,
    Type,
    Disableable,
    Field,
    Value,
    Button,
    Dialog,
    Html(&'static [&'static str]),
    Image,
    Link,
    Svg(&'static str),
}

impl Target {
    pub(super) fn accepts(self, tag: &str, namespace: &str) -> bool {
        let form_control = || matches!(tag, "input" | "textarea" | "button" | "select");
        match self {
            Target::Any => true,
            Target::Input => matches!(tag, "input" | "textarea"),
            Target::Type if namespace == SVG => matches!(
                tag,
                "feColorMatrix" | "feTurbulence" | "feFuncR" | "feFuncG" | "feFuncB" | "feFuncA"
            ),
            Target::Type => form_control() || tag == "source",
            Target::FormControl => form_control(),
            Target::Disableable => {
                form_control() || matches!(tag, "option" | "optgroup" | "fieldset")
            }
            Target::Field => matches!(tag, "input" | "textarea" | "select"),
            Target::Value => matches!(tag, "input" | "textarea" | "select" | "option" | "progress"),
            Target::Button => matches!(tag, "button" | "input"),
            Target::Dialog => tag == "dialog",
            Target::Html(tags) => namespace == HTML && tags.contains(&tag),
            Target::Image => tag == "img",
            Target::Link => matches!(tag, "a" | "use" | "image"),
            Target::Svg(tags) => {
                namespace == SVG && tags.split_ascii_whitespace().any(|t| t == tag)
            }
        }
    }
}

pub(crate) fn is_void(tag: &str) -> bool {
    matches!(tag, "input" | "img" | "hr" | "source")
}

pub(crate) fn keep_style(tag: &str, id: u16, written: bool) -> bool {
    // Native material and safe-area ownership have no CSS effect. Web
    // insets still come from the authored env() and local inset lengths.
    use exact_kernel_style::StyleId;
    if matches!(
        StyleId::from_bit(id.into()),
        Some(
            StyleId::GlassTint
                | StyleId::ControlSize
                | StyleId::SafeArea
                | StyleId::ScrollEdgeEffect
                | StyleId::ScrollEdgeEffectHidden
        )
    ) {
        return false;
    }
    match (tag, written) {
        (_, true) => true,
        ("option" | "optgroup" | "datalist" | "source", false) => {
            id != exact_kernel_style::StyleId::Display as u16
        }
        // The browser fixes an open modal dialog to the viewport.
        // It also scrolls a tall one, which a native sheet leaves to its `scroll`.
        ("dialog", false) => !matches!(
            StyleId::from_bit(id.into()),
            Some(StyleId::PositionType | StyleId::Display | StyleId::FlexDirection)
        ),
        ("hr", false) => false,
        _ => true,
    }
}

/// Native control selection is a row, shared by cold and live projection.
fn control_row(kind: exact_kernel_style::ControlKind) -> Result<&'static str, String> {
    use exact_kernel_style::ControlKind::*;
    Ok(match kind {
        Button => "button",
        Progress | ProgressBar => "progress",
        Select => "select",
        Checkbox | Switch | File | Range | Stepper | Date | Time | DateTimeLocal | Color => "input",
        Radio => {
            return Err(
                "control Radio projection: radio needs controlled group selection; use a select"
                    .into(),
            )
        }
    })
}

/// Whether the element is a `select multiple`, whose options hold its state. Its `change` listener
/// keeps the browser's selection to them, so the control writer leaves it alone.
pub(crate) fn several(plan: &exact_plan::Plan, site: usize) -> bool {
    super::props::binding(plan, site, PropId::Multiple).is_some()
        && super::props::direct(plan, site, PropId::Type) == Some("select")
}

/// Whether the document can show a `select multiple`. Its script starts with the page: at the next
/// press, a choice made before the script would come too late for that press's action.
pub(crate) fn shows_several(plan: &crate::plan::Plan) -> bool {
    let mut nodes = plan.nodes.iter().enumerate();
    nodes.any(|(site, node)| several(plan, site) && crate::regions::emitted_node(plan, &node))
}

/// The role that the browser gives a select.
pub(crate) fn select_role(plan: &crate::plan::Plan, site: usize) -> &'static str {
    crate::control_emission::choose(several(plan, site), "listbox", SELECT_ROLE)
}

// Returning to the implicit role must clear the previous attribute on a retained select.
pub(crate) fn live_select_role(
    plan: &crate::plan::Plan,
    code: exact_plan::Code,
    implicit: &str,
    scope: &crate::expr::Scope,
) -> Result<String, String> {
    let mut scope = scope.clone();
    scope.finite_items = true;
    let (role, _) = crate::expr::finite(plan, code, &scope, &mut |v| match v.as_str() {
        Some(role) if role == implicit => Ok("null".into()),
        Some(role) => Ok(crate::resource::quote(role)),
        None => Err("A select role needs text".into()),
    })?;
    Ok(role)
}

/// A run of its paragraph is inline, as the live host makes it: a link where
/// it has an `href`, its own semantic element (`strong`, `em`), else a `span`.
pub(crate) fn inline_run(tag: &str, href: bool) -> &str {
    match tag {
        _ if href => "a",
        "div" => "span",
        _ => tag,
    }
}

/// The semantic tags that name their own HTML element.
const SEMANTIC: &[&str] = &[
    "a", "option", "optgroup", "datalist", "time", "hr", "main", "label", "section", "article",
    "aside", "nav", "source", "header", "footer", "dialog", "progress", "ul", "ol", "li", "span",
    "strong", "em", "table", "caption", "form", "fieldset", "legend", "details", "summary",
    "thead", "tbody", "tfoot", "tr", "th", "td", "dl", "dt", "dd",
];

/// Why the web refuses a canvas whose surface has no drawer. The document and its script both ask.
pub(crate) fn undrawn(plan: &crate::plan::Plan, node: &NodesRow) -> Option<String> {
    let surface = plan.surface(node.surface?);
    let drawn = plan.facts.drawings.admits(plan, node) || plan.facts.worlds.admits(plan, node);
    (!drawn).then(|| contract::surfaces::undrawn(plan.str(surface.name)))
}

pub(crate) fn element(kind: NodeType, props: &PropList) -> Result<(&str, &'static str), String> {
    super::props::editor_scope(
        kind == NodeType::Control
            && !matches!(
                props.str(PropId::Type),
                Some("date" | "time" | "datetime-local")
            ),
        props.contains(PropId::Editable),
    )?;
    let (tag, ns) = match disposition(kind) {
        Disposition::Element(tag, ns) => (tag, ns),
        Disposition::FilterPrimitive => {
            let tag = props
                .str(PropId::Fe)
                .ok_or("missing SVG filter primitive")?;
            if !contract_lower::tags::tag(tag).is_some_and(|t| t.node_type == NodeType::SvgFe) {
                return Err(format!("unknown SVG filter primitive `{tag}`"));
            }
            (tag, SVG)
        }
        Disposition::Behaviour(why) => return Err(format!("{kind:?} projection: {why}")),
    };
    if kind == NodeType::Image {
        let source = props.str(PropId::ImageSource).unwrap_or_default();
        if source.starts_with("symbol:") {
            return Ok(("svg", SVG));
        }
    }
    if kind == NodeType::Control {
        let control =
            exact_kernel_style::control::control_kind(kind, props).expect("a control has its kind");
        return Ok((control_row(control)?, HTML));
    }
    if kind == NodeType::Pressable && props.str(PropId::Href).is_some() {
        return Ok(("a", HTML));
    }
    if let Some(semantic) = props.str(PropId::SemanticTag) {
        if kind == NodeType::Video && semantic == "audio" {
            return Ok(("audio", HTML));
        }
        if kind == NodeType::TextInput && semantic == "textarea" {
            return Ok(("textarea", HTML));
        }
        if semantic == "remote-surface" {
            return Ok(("exact-slot", HTML));
        }
        if semantic == "widget-surface" {
            return Ok(("div", HTML));
        }
        if ns != HTML || !SEMANTIC.contains(&semantic) {
            return Err(format!("semantic element {semantic} needs its web cases"));
        }
        return Ok((semantic, ns));
    }
    Ok((tag, ns))
}

fn changing_inputs(plan: &crate::plan::Plan, codes: Vec<exact_plan::Code>) -> bool {
    plan.any_instruction(codes, |op| {
        op.op == exact_plan::Opcode::LoadResource
            || op.op == exact_plan::Opcode::LoadSlot
                && (plan.router == Some(exact_plan::SlotsId(op.args[0] as u32))
                    || plan.actions.iter().any(|a| {
                        crate::active::access(plan, a.body, exact_plan::Opcode::StoreSlot)
                            .contains(&(op.args[0] as u32))
                    }))
    })
}
fn changing_control_membership(plan: &crate::plan::Plan, arm: Option<exact_plan::ArmsId>) -> bool {
    plan.arm_path(arm).any(|(_, id)| {
        let region = plan.region(id);
        changing_inputs(plan, vec![region.subject, region.key])
    })
}

pub(crate) fn needs_control(
    plan: &crate::plan::Plan,
    site: usize,
    node: &exact_plan::NodesRow,
) -> bool {
    let Ok((tag, _)) = plan_element(plan, node) else {
        return false;
    };
    if tag != "select" && !(tag == "input" && node.node_type == NodeType::Control as u8) {
        return false;
    }
    if several(plan, site) {
        return false;
    }
    // A file change needs the real FileList, not the control writer's value snapshot.
    if tag == "input" && super::props::direct(plan, site, PropId::Type) == Some("file") {
        return false;
    }
    if plan.events(node).any(|event| {
        matches!(
            event,
            EventKind::Input | EventKind::Change | EventKind::Press
        )
    }) || bound_value(plan, node)
    {
        return true;
    }
    tag == "select"
        && (changing_control_membership(plan, node.arm)
            || changing_inputs(
                plan,
                crate::bindings::codes(plan, Some(exact_plan::NodesId(site as u32)), node.arm).0,
            ))
}

pub(crate) fn supplies_value(plan: &crate::plan::Plan, node: &NodesRow) -> bool {
    crate::plan::first_prop(plan, node, PropId::Value).is_some()
}

pub(crate) fn bound_value(plan: &crate::plan::Plan, node: &NodesRow) -> bool {
    crate::plan::bindings(plan, node).any(|binding| {
        let property = PropId::from_wire(binding.id);
        binding.kind == exact_plan::BindingKind::Prop
            && matches!(property, Some(PropId::Value | PropId::Checked))
            && !exact_plan::bytecode::is_literal(plan, plan.code(binding.expr))
    })
}

/// Without an input or change reader, a constant value sets only the initial
/// text, even when another field links the writer (LLP 1172.011.000 §1).
pub(crate) fn managed_text(plan: &crate::plan::Plan, node: &exact_plan::NodesRow) -> bool {
    node.node_type == NodeType::TextInput as u8
        && (bound_value(plan, node)
            || reads_control(plan, node)
            || !node.handlers.is_empty() && !supplies_value(plan, node))
        && controlled(plan)
}

/// Whether any turn can run on the page.
pub(crate) fn turns(plan: &crate::plan::Plan) -> bool {
    !plan.handlers.is_empty()
        || !plan.resources.is_empty()
        || !plan.timers.is_empty()
        || !plan.mutations.is_empty()
        || (crate::routes::enabled(plan) && crate::routes::stateful(plan))
}

pub(crate) fn input_attributes(
    plan: &crate::plan::Plan,
    id: exact_plan::NodesId,
    tag: &str,
    role: Option<&str>,
    mut emit: impl FnMut(&str, &str),
) {
    if tag == "iframe" {
        emit("referrerpolicy", "no-referrer");
    } else if tag == "exact-preview" && plan.node(id).node_type == NodeType::WebView as u8 {
        emit(
            "data-exact-preview",
            crate::preview::marker(plan, &plan.node(id)),
        );
    }
    crate::height_drag::attributes(plan, id, |name, target| emit(name, &target.to_string()));
    if let Some(name) = crate::press_haptic::marker(plan, id, tag) {
        emit(name, "");
    }
    let site = id.0 as usize;
    if crate::press_keys::widget(plan, &plan.node(id))
        && (role.is_some() || !super::props::has_prop(plan, site, PropId::AccessibilityRole))
    {
        let applied = role.and_then(crate::press_keys::applied);
        emit(
            "data-exact-press",
            if applied == Some("link") { "link" } else { "" },
        );
        if crate::press_keys::tab_stop(applied)
            && !super::props::has_prop(plan, site, PropId::TabIndex)
        {
            emit("tabindex", "0");
        }
    }
}

/// A text field that writes: a reader receives its edits, or a turn can change
/// the value the app gives it (LLP 1172.011.000 §7). A field with only a
/// press, key, focus or blur handler, or bound on a page where no turn runs, is
/// the platform's alone and selects no writer.
pub(crate) fn written_text(plan: &crate::plan::Plan, node: &exact_plan::NodesRow) -> bool {
    node.node_type == NodeType::TextInput as u8
        && (reads_control(plan, node) || bound_value(plan, node) && turns(plan))
}

/// Whether the page has a control that only the turn runtime can write.
pub(crate) fn discrete_control(plan: &crate::plan::Plan) -> bool {
    has_writer(plan, false)
}

fn has_writer(plan: &crate::plan::Plan, include_text: bool) -> bool {
    plan.view_nodes().any(|(site, node)| {
        (plan.facts.tx_split || crate::regions::included(plan, node.parent, node.arm))
            && (needs_control(plan, site, &node)
                || include_text && written_text(plan, &node)
                || turned_textarea(plan, &node))
    })
}

/// A multiline field whose value, readers or membership can change after the page opens.
fn turned_textarea(plan: &crate::plan::Plan, node: &NodesRow) -> bool {
    textarea(plan, node)
        && (bound_value(plan, node)
            || reads_control(plan, node)
            || !plan.resources.is_empty()
            || changing_control_membership(plan, node.arm))
}

/// Whether the page links the control writer: it has a control that writes.
/// The writer is then the only code that assigns a control's value.
pub(crate) fn controlled(plan: &crate::plan::Plan) -> bool {
    *plan.facts.controlled.get_or_init(|| has_writer(plan, true))
}

pub(crate) fn textarea(plan: &crate::plan::Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::TextInput as u8
        && plan_element(plan, node).is_ok_and(|(tag, _)| tag == "textarea")
}

pub(crate) fn reads_control(plan: &crate::plan::Plan, node: &NodesRow) -> bool {
    node.handlers.iter().any(|id| {
        matches!(plan.handler(id).event, EventKind::Input | EventKind::Change)
            || plan.facts.route_inputs.contains(&(id.0 as usize))
    })
}

pub(crate) fn unread_control(plan: &crate::plan::Plan, site: usize, node: &NodesRow) -> bool {
    !reads_control(plan, node) && needs_control(plan, site, node)
}

pub(crate) fn scoped_ids(plan: &crate::plan::Plan) -> bool {
    plan.view_nodes().any(|(site, n)| {
        plan.repeated(n.arm)
            && (matches!(
                super::props::literal(plan, site, PropId::AlertPart).as_deref(),
                Some("title" | "message")
            ) || crate::grouped::part(plan, site).label == Some(("id", site))
                || super::props::has_prop(plan, site, PropId::Id)
                    && super::props::idref::repeated_id(plan, site).is_some())
    })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct LiveRows {
    pub image: bool,
    pub media: bool,
    pub needs_href: bool,
    pub shortcuts: bool,
    pub motion: bool,
    pub exits: bool,
    pub symbols: bool,
    pub artwork: bool,
    pub file_mask: bool,
    pub kept: bool,
    pub lines: bool,
}

impl LiveRows {
    pub fn image(&mut self, value: &str) -> String {
        self.image = true;
        format!("$image({value})")
    }

    pub fn media(&mut self, value: &str) -> String {
        self.media = true;
        format!("$media({value})")
    }

    pub fn href(&mut self, value: &str) -> String {
        self.needs_href = true;
        format!("$href({value})")
    }

    // A template can import a helper only if every opening session provides it.
    pub fn common(self, other: Self) -> Self {
        Self {
            image: self.has_image() && other.has_image(),
            media: self.media && other.media,
            needs_href: self.needs_href && other.needs_href,
            shortcuts: self.shortcuts && other.shortcuts,
            motion: self.motion && other.motion,
            exits: self.exits && other.exits,
            symbols: self.symbols && other.symbols,
            artwork: self.has_artwork() && other.has_artwork(),
            file_mask: self.file_mask && other.file_mask,
            kept: false,
            lines: self.lines && other.lines,
        }
    }

    /// Add what the rows of another part of the view need.
    pub fn include(&mut self, other: Self) {
        self.image |= other.image;
        self.media |= other.media;
        self.needs_href |= other.needs_href;
        self.shortcuts |= other.shortcuts;
        self.motion |= other.motion;
        self.exits |= other.exits;
        self.symbols |= other.symbols;
        self.artwork |= other.artwork;
        self.file_mask |= other.file_mask;
        self.kept |= other.kept;
        self.lines |= other.lines;
    }

    fn has_image(self) -> bool {
        self.image || self.symbols
    }

    pub fn has_artwork(self) -> bool {
        self.symbols || self.artwork
    }

    pub fn helpers(self, plan: &crate::plan::Plan, shared: Self, defer_art: bool) -> String {
        let mut helpers = String::new();
        if defer_art && self.has_artwork() {
            helpers.push_str(super::props::artwork::METHODS);
        }
        if self.symbols && !shared.symbols {
            helpers.push_str(&super::props::artwork::runtime(plan, defer_art));
        }
        if self.has_image() && !shared.has_image() {
            helpers.push_str(&super::props::image_runtime(plan));
        }
        if self.media && !shared.media {
            helpers.push_str(&super::props::media_runtime(plan));
        }
        if self.needs_href && !shared.needs_href {
            helpers.push_str(&crate::sanitize::href_runtime_js(&[]));
        }
        if self.shortcuts && !shared.shortcuts {
            helpers.push_str(&crate::shortcuts::runtime());
        }
        if self.motion && !shared.motion {
            helpers.push_str(crate::motion::DYNAMIC_STYLE_HELPER_JS);
        }
        if self.lines && !shared.lines {
            helpers.push_str(crate::option_lines::RUNTIME);
        }
        helpers
    }
}

/// Specialise the DOM writer before combining it with authored expressions.
pub(crate) fn specialize(
    plan: &crate::plan::Plan,
    page: &mut super::Page,
    lazy_lists: bool,
    dom: &mut String,
) -> Result<(), String> {
    runtime(plan, dom)?;
    plan.facts.motion.wire_exits(plan, lazy_lists, dom)?;
    page.boot.rows = plan.facts.live_rows.take();
    page.row_helpers = page.boot.rows.helpers(plan, LiveRows::default(), false);
    Ok(())
}

pub(crate) fn insert_helpers(html: &mut String, helpers: &str) -> Result<(), String> {
    if !helpers.is_empty() {
        let anchor = crate::expr::SCRIPT_START;
        if html
            .strip_prefix(anchor)
            .is_none_or(|body| body.starts_with(anchor))
        {
            return Err("Restore one standalone activation wrapper for URL helpers".into());
        }
        html.insert_str(anchor.len(), helpers);
    }
    Ok(())
}

const ART: &str = "else if(row.attrs['data-symbol']){if(node.innerHTML!==row.attrs['data-symbol'])node.innerHTML=row.attrs['data-symbol'];}";
const CREATE_NS: &str = "row.ns?document.createElementNS(row.ns,row.tag):";

// Reserve the branch before focus guards and ranges rewrite child traversal.
pub(crate) fn split_artwork(plan: &crate::plan::Plan) -> &'static str {
    if !plan.facts.tx_split {
        ""
    } else if plan.facts.live_rows.borrow().has_artwork() {
        ART
    } else {
        crate::region_tx::Writer::PAINT
    }
}

/// The branch that paints a symbol in a row that a list draws in an element of another row.
pub(crate) fn reused_artwork(plan: &crate::plan::Plan, rows: LiveRows) -> &'static str {
    if rows.has_artwork() {
        ART
    } else if plan.facts.tx_split {
        crate::region_tx::Writer::REUSE
    } else {
        ""
    }
}

// Contract has already checked these literals, including negative counts and some(false).
pub(crate) fn widget_literal(plan: &crate::plan::Plan, code: exact_plan::Code) -> bool {
    use Opcode::{Bool, Neg, Number, Return, Some, Str};
    exact_plan::bytecode::instructions(plan.code(code))
        .all(|i| i.is_ok_and(|i| matches!(i.op, Bool | Str | Number | Neg | Some | Return)))
}

pub(crate) fn runtime(plan: &crate::plan::Plan, dom: &mut String) -> Result<(), String> {
    let artwork = plan.facts.live_rows.borrow().has_artwork();
    if artwork && !plan.facts.tx_split {
        // A focus guard renames the recursive call to patchRows.
        let mut sites = [
            "else patch(node,row.children);",
            "else patchRows(node,row.children);",
        ]
        .into_iter()
        .flat_map(|anchor| dom.match_indices(anchor));
        let (Some((at, _)), None) = (sites.next(), sites.next()) else {
            return Err(hook_error("symbol contents"));
        };
        dom.insert_str(at, ART);
    }
    let svg = artwork
        || plan.view_nodes().any(|(_, n)| {
            NodeType::from_wire(n.node_type).is_some_and(|kind| {
                matches!(
                    disposition(kind),
                    Disposition::Element(_, SVG) | Disposition::FilterPrimitive
                )
            })
        });
    if svg || plan.facts.tx_split {
        let from = "document.createElement(row.tag)";
        let create = if svg {
            CREATE_NS
        } else {
            crate::region_tx::Writer::MAKE
        };
        hook(dom, from, &format!("{create}{from}"), "SVG live projection")?;
    }
    let removes_attribute = |site, b: exact_plan::BindingsRow| match PropId::from_wire(b.id) {
        Some(PropId::AccessibilityRole) => {
            crate::plan::literal_string(plan, b.expr).is_none()
                && (crate::grouped::part(plan, site).wrapper.is_some()
                    || crate::press_keys::auto_index(plan, site)
                    || super::props::literal(plan, site, PropId::Type).as_deref() == Some("select"))
        }
        Some(PropId::SemanticTag) => crate::grouped::part(plan, site).optional_header.is_some(),
        Some(PropId::NavigationPresentation) => crate::routes::split::has_route_modal(plan),
        Some(id) if id.widget_aria().is_some() => !widget_literal(plan, b.expr),
        Some(id) if super::props::is_presence(plan, site, id) => {
            id == PropId::Inert && crate::routes::joined(plan)
                || !exact_plan::bytecode::instructions(plan.code(b.expr))
                    .all(|i| i.is_ok_and(|i| matches!(i.op, Opcode::Bool | Opcode::Return)))
        }
        Some(_) => plan
            .code(b.expr)
            .ends_with(&[Opcode::None as u8, Opcode::Return as u8]),
        None => false,
    };
    let mut presence = crate::routes::split::bound(plan);
    let mut muted = false;
    for (site, node) in plan.view_nodes() {
        for b in crate::plan::bindings(plan, &node) {
            if b.kind == exact_plan::BindingKind::Prop {
                muted |= b.id == PropId::Muted as u16;
                presence = presence || removes_attribute(site, b);
            }
        }
        if presence && muted {
            break;
        }
    }
    if presence || muted {
        let guard = [
            "if(fresh||node.getAttribute(name)!==String(value))",
            "if((fresh&&!row.control)||node.getAttribute(name)!==String(value))",
        ]
        .into_iter()
        .find(|guard| dom.contains(guard))
        .unwrap_or("if(node.getAttribute(name)!==String(value))");
        let set = "node.setAttribute(name,value);";
        let from = format!("{guard}{set}");
        let write = if muted {
            "{node.setAttribute(name,value);if(name==='muted')node.muted=true;}"
        } else {
            set
        };
        // The data writer consumes null before the ordinary attribute guard.
        let data = crate::bindings::data_attr_step(plan);
        let remove = if !presence {
            ""
        } else if !muted {
            "if(value===null)node.removeAttribute(name);else "
        } else if !data.is_empty() && dom.contains(data) {
            hook(
                dom,
                data,
                "if(value===null){if(node.hasAttribute(name))node.removeAttribute(name);if(name==='muted')node.muted=false;continue;}",
                "media data attribute removal",
            )?;
            ""
        } else {
            "if(value===null){node.removeAttribute(name);if(name==='muted')node.muted=false;}else "
        };
        hook(
            dom,
            &from,
            &format!("{remove}{guard}{write}"),
            "attribute projection",
        )?;
    }
    Ok(())
}

/// Element selection is fixed at build. An authored link still selects an
/// anchor when its destination is live. A text editor may switch
/// between text and password while remaining the same element.
pub(crate) fn plan_element(
    plan: &crate::plan::Plan,
    node: &exact_plan::NodesRow,
) -> Result<(String, &'static str), String> {
    plan_element_in(plan, node, None)
}

pub(crate) fn plan_element_in(
    plan: &crate::plan::Plan,
    node: &exact_plan::NodesRow,
    scope: Option<&crate::expr::Scope>,
) -> Result<(String, &'static str), String> {
    let mut props = PropList::new();
    for b in crate::plan::bindings(plan, node).filter(|b| b.kind == exact_plan::BindingKind::Prop) {
        let id = PropId::from_wire(b.id).ok_or("unknown property")?;
        if id == PropId::Href {
            props.set(id, "".into());
        }
        if id == PropId::Editable {
            props.set(id, exact_kernel_style::PropValue::Bool(true));
        }
        if id == PropId::ImageSource {
            let source = crate::lowering::text(plan, b.expr).ok().flatten();
            if super::props::artwork::dynamic(plan, node) {
                return Ok(("img".into(), HTML));
            }
            let symbol = |source: &str| super::props::artwork::is_symbol(plan, source);
            if let Some(value) = source {
                if symbol(&value) {
                    return Ok(("svg".into(), SVG));
                }
            } else if let Some(scope) = scope {
                let (mut art, mut url) = (false, false);
                let choices = crate::expr::finite(plan, b.expr, scope, &mut |value| {
                    if value.as_str().is_some_and(symbol) {
                        art = true;
                    } else {
                        url = true;
                    }
                    Ok(String::new())
                });
                if art && (choices.is_err() || url) {
                    return Err(
                        "Use separate image nodes for symbol and browser URL sources".into(),
                    );
                }
                if art {
                    return Ok(("svg".into(), SVG));
                }
            }
        }
        if matches!(id, PropId::SemanticTag | PropId::Fe)
            || id == PropId::Type && node.node_type != NodeType::SvgFe as u8
        {
            let value = match crate::lowering::text(plan, b.expr) {
                Ok(Some(value)) => value,
                // Every type a text field may change to is an `input`.
                _ if id == PropId::Type && node.node_type == NodeType::TextInput as u8 => continue,
                other => {
                    other?;
                    return Err(format!("element selection needs constant {}", id.name()));
                }
            };
            props.set(id, value.into());
        }
    }
    let kind = NodeType::from_wire(node.node_type).ok_or("unknown node kind")?;
    if kind == NodeType::Control
        && props.str(PropId::Type) == Some("file")
        && !plan.facts.modules.file_picker
    {
        return Err(FILE_INPUT.into());
    }
    if kind == NodeType::Image
        && crate::plan::first_style(plan, node, exact_kernel_style::StyleId::TintColor).is_some()
    {
        return Err(super::props::RASTER_TINT.into());
    }
    if crate::preview::managed(plan, node) {
        return Ok(("exact-preview".into(), HTML));
    }
    if let Some(custom_tag) = plan.facts.modules.view_tag(plan, node) {
        return Ok((custom_tag.into(), HTML));
    }
    let kind = if plan.facts.drawings.admits(plan, node) || plan.facts.worlds.admits(plan, node) {
        NodeType::View
    } else {
        kind
    };
    if let Some(why) = undrawn(plan, node) {
        return Err(why);
    }
    let (tag, ns) = element(kind, &props)?;
    Ok((tag.into(), if ns == SVG { SVG } else { HTML }))
}

fn hook(text: &mut String, from: &str, to: &str, name: &str) -> Result<(), String> {
    *text = crate::active::events::replace_once(text, from, to).map_err(|_| hook_error(name))?;
    Ok(())
}

fn hook_error(name: &str) -> String {
    format!("{name} needs exactly one hook; restore its runtime anchor")
}
