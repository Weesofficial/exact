//! A compiled plan's `svg` subtrees to [`Record`]s, at build.
//!
//! Path data, points, lengths, colours and transforms are parsed here with
//! the kernel's own readers (one implementation, P11). Only bound paths
//! select the path reader for a static device product.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use exact_plan::{ArmsId, BindingKind, NodesId, Opcode, Plan, RegionKind, RegionsRow};
use exact_svg_parse::{
    self as svg, parse_color_value, transform::parse_length, NodeType, ParsedColor, PropId, Seg as KSeg, StyleId,
    SvgPaint as KPaint, TransformList,
};

use crate::{record::*, Catalogue};

mod bound;
pub(crate) mod dashes;
mod gradient;
mod loops;
mod modes;
mod motion;

pub use bound::{binds_outlines, binds_shapes};
use loops::{inside, Tree};

/// One `svg` lowered, with what the trial's checks need beside the record.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Lowered {
    /// The plan node of the `svg`.
    pub site: u32,
    pub test_id: Option<String>,
    /// The layout box the corpus gives it, when constant.
    pub size: Option<(f32, f32)>,
    /// The `testId` of each record node, for the checks only.
    pub node_ids: Vec<Option<String>>,
    pub record: Record,
    /// Static outlines in the clipped node's local coordinates.
    #[serde(skip_serializing_if = "Clips::is_empty")]
    pub clips: Clips,
    /// Gradients in the user space of the shapes they paint.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gradients: Vec<Gradient>,
    #[serde(skip)]
    pub motions: Vec<Motion>,
    /// `pathLength` of each shape whose dashes follow a bound outline or offset. The host measures the outline.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path_lengths: Vec<(u16, f32)>,
    /// The shapes and groups inside loops.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}

/// What the build refuses, by name, with its fix.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Refusal {
    pub site: u32,
    /// Source operand in the compiled plan, never part of a drawing or fixture.
    #[serde(skip)]
    pub binding: Option<exact_plan::BindingsId>,
    pub what: String,
    pub fix: String,
}

/// A binding's value when its code is one constant.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Value<'a> {
    Str(&'a str),
    Num(f64),
    Bool(bool),
    Bound,
}

fn value<'a>(plan: &'a Plan, code: exact_plan::Code) -> Value<'a> {
    let code = plan.read_code_at(code).0;
    let ret = Opcode::Return as u8;
    match &*code {
        [op, rest @ .., r] if *r == ret && *op == Opcode::Number as u8 && rest.len() == 8 => {
            Value::Num(f64::from_le_bytes(rest.try_into().unwrap()))
        }
        [op, b, r] if *r == ret && *op == Opcode::Bool as u8 => Value::Bool(*b != 0),
        [op, a, b, c, d, r] if *r == ret && *op == Opcode::Str as u8 => {
            Value::Str(plan.str(exact_plan::StrId(u32::from_le_bytes([*a, *b, *c, *d]))))
        }
        _ => Value::Bound,
    }
}

/// Every binding of a node, sorted by id (last declaration wins).
#[derive(Default)]
struct Bindings<'a> {
    props: Vec<(u16, Value<'a>)>,
    styles: Vec<(u16, Value<'a>)>,
}

impl<'a> Bindings<'a> {
    fn fill(&mut self, plan: &'a Plan, site: u32) {
        self.props.clear();
        self.styles.clear();
        for row in plan.node(NodesId(site)).bindings.iter() {
            let row = plan.binding(row);
            let dst = if row.kind == BindingKind::Prop { &mut self.props } else { &mut self.styles };
            let v = match value(plan, row.expr) {
                Value::Str(s) if row.kind == BindingKind::Style && modes::published(plan, s) => Value::Bound,
                v => v,
            };
            match dst.binary_search_by_key(&row.id, |&(k, _)| k) {
                Ok(i) => dst[i].1 = v,
                Err(i) => dst.insert(i, (row.id, v)),
            }
        }
    }
}

fn path_attribute(ty: NodeType, prop: PropId) -> bool {
    match ty {
        NodeType::SvgPath => prop == PropId::D,
        NodeType::SvgPolygon | NodeType::SvgPolyline => prop == PropId::Points,
        NodeType::SvgLine => matches!(prop, PropId::X1 | PropId::Y1 | PropId::X2 | PropId::Y2),
        _ => false,
    }
}

fn live_length(ty: NodeType, id: StyleId) -> bool {
    use StyleId::*;
    match ty {
        NodeType::SvgCircle => matches!(id, Cx | Cy),
        NodeType::SvgEllipse => matches!(id, Cx | Cy | Rx | Ry),
        NodeType::SvgRect => matches!(id, X | Y | Rx | Ry | Width | Height),
        _ => false,
    }
}

/// Whether [`shape_wire`] can send an outline without area, which only a host with motion clears.
pub(crate) fn keeps_flat_outlines(plan: &Plan) -> bool {
    (0..plan.nodes.len() as u32).any(|site| has_bound_path(plan, site) && motion::may_move(plan, site))
}

/// A literal outline stays only in the shared catalogue.
pub fn has_bound_path(plan: &Plan, site: u32) -> bool {
    let node = plan.node(NodesId(site));
    let Some(ty) = NodeType::from_wire(node.node_type) else { return false };
    node.bindings.iter().any(|id| {
        let b = plan.binding(id);
        let outline = match b.kind {
            BindingKind::Prop => PropId::from_wire(b.id).is_some_and(|p| path_attribute(ty, p)),
            BindingKind::Style => StyleId::from_bit(b.id.into()).is_some_and(|s| live_length(ty, s)),
        };
        outline && matches!(value(plan, b.expr), Value::Bound)
    })
}

/// Parse exactly one path with the catalogue parser. Invalid or over-budget
/// data clears this outline, leaving its siblings and paint bindings intact.
pub fn path_wire(d: &str) -> Option<Vec<u8>> {
    if d.len() > RUNTIME_MAX_WIRE_BYTES || d.contains(';') {
        return None;
    }
    outline_wire(svg::parse_d_whole(d)?)
}

pub fn points_wire(points: &str, closed: bool) -> Option<Vec<u8>> {
    if points.len() > RUNTIME_MAX_WIRE_BYTES {
        return None;
    }
    let points = svg::parse_points(points);
    if points.len() < 2 {
        return None;
    }
    outline_wire(svg::Path::polyline(&points, closed))
}

pub fn line_coordinate(value: &str) -> f32 {
    length(Value::Str(value)).unwrap_or_default()
}

pub fn line_wire([x1, y1, x2, y2]: [f32; 4]) -> Option<Vec<u8>> {
    outline_wire(svg::Path::polyline(&[(x1, y1), (x2, y2)], false))
}

// A unit viewBox and a single shape filled with currentColor.
const OUTLINE_HEADER: [u8; 27] =
    [1, 5, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0x3f, 0, 0, 0x80, 0x3f, 0xff, 0xff, 0, 0, 1];

fn outline_header(kind: u8, extra: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(OUTLINE_HEADER.len() + extra);
    bytes.extend_from_slice(&OUTLINE_HEADER);
    bytes[24] = kind;
    bytes
}

fn outline_wire(path: svg::Path) -> Option<Vec<u8>> {
    let n = path.0.len();
    if n > RUNTIME_MAX_SEGMENTS {
        return None;
    }
    let mut total = 2 + n;
    for segment in &path.0 {
        if !segment.within(RUNTIME_MAX_COORD) {
            return None;
        }
        total += seg_coord_bytes(seg(segment));
    }
    if total + OUTLINE_HEADER.len() > RUNTIME_MAX_WIRE_BYTES {
        return None;
    }
    let mut o = outline_header(1, total);
    write_segs(&mut o, path.0.iter().map(seg));
    Some(o)
}

/// The inherited paint state while walking down (SVG 2 §13 initial values).
#[derive(Clone)]
struct Inherited {
    shape: Shape,
    /// What `currentColor` reads here.
    current: Paint,
    clip_even_odd: bool,
    masked: bool,
    /// The references that paint the fill and the stroke. The shape holds `Current` in their place.
    gradients: [Option<u16>; 2],
    motion: motion::PaintMotion,
}

impl Inherited {
    fn strokes(&self) -> bool {
        self.shape.width > 0.0 && self.shape.stroke != Paint::None
    }

    fn into_shape(mut self, geometry: Geometry) -> Shape {
        self.shape.geometry = geometry;
        if self.shape.width <= 0.0 {
            self.shape.stroke = Paint::None;
        }
        self.shape
    }
}

impl Default for Inherited {
    fn default() -> Self {
        Inherited {
            shape: Shape::blank(Paint::Color { light: 0x0000_00ff, dark: 0x0000_00ff }, 1.0),
            current: Paint::Current,
            clip_even_odd: false,
            masked: false,
            gradients: [None; 2],
            motion: [None; 2],
        }
    }
}

struct Definition {
    site: u32,
    kind: NodeType,
    shapes: Vec<Outline>,
    gradient: Option<gradient::Source>,
    used: bool,
}

type Definitions<'a> = BTreeMap<&'a str, BTreeMap<Option<ArmsId>, Definition>>;

// Each loop or conditional arm has its own definitions. Stop at the svg even
// when the entire drawing stands inside a loop.
fn scope(plan: &Plan, (arm, mut parent): loops::Place) -> Option<ArmsId> {
    let mut scope = arm;
    while let Some(site) = parent {
        let node = plan.node(site);
        if node.node_type == NodeType::Svg as u8 {
            return None;
        }
        (scope, parent) = (node.arm, node.parent);
    }
    scope
}

fn definition<'d>(plan: &Plan, defs: &'d mut Definitions<'_>, site: u32, id: &str) -> Option<&'d mut Definition> {
    let named = defs.get_mut(id)?;
    let mut place = inside(site);
    loop {
        let arm = scope(plan, place);
        if named.contains_key(&arm) {
            return named.get_mut(&arm);
        }
        let region = plan.region(plan.arm(arm?).region);
        place = (region.arm, region.parent);
    }
}

#[derive(Default)]
struct Scratch<'a> {
    refusals: Vec<Refusal>,
    record: Record,
    definitions: Definitions<'a>,
    references: Vec<(u32, Option<u16>, StyleId, String)>,
    /// Gradient references in reading order, and the nodes each paints.
    paints: Vec<(u32, StyleId, String)>,
    painted: Vec<(u16, u16)>,
    motions: Vec<Motion>,
    path_lengths: Vec<(u16, f32)>,
    parts: Vec<Part>,
    in_loop: bool,
    node_ids: Vec<Option<String>>,
    /// Dedupes rows by (site, what).
    rows: HashMap<(u32, u8), u16>,
    bindings_buf: Bindings<'a>,
    node_limit_refused: bool,
    row_limit_refused: bool,
}

struct Lowering<'a, const META: bool> {
    plan: &'a Plan,
    tree: &'a Tree<'a>,
    seed: Option<&'a dyn Fn(&str) -> String>,
    catalogue: Catalogue,
    scratch: Scratch<'a>,
}

/// Lower every `svg` in the plan for UIKit. A refused `svg` yields no record.
pub fn lower_plan<'a>(plan: &'a Plan, seed: Option<&'a dyn Fn(&str) -> String>) -> (Vec<Lowered>, Vec<Refusal>) {
    lower_catalogue(plan, seed, Catalogue::Uikit)
}

/// Check the same catalogue as the packager, retaining each refusal’s source operand.
pub fn lower_catalogue<'a>(
    plan: &'a Plan,
    seed: Option<&'a dyn Fn(&str) -> String>,
    catalogue: Catalogue,
) -> (Vec<Lowered>, Vec<Refusal>) {
    lower_catalogue_inner::<true>(plan, seed, catalogue)
}

pub(crate) fn lower_catalogue_inner<'a, const META: bool>(
    plan: &'a Plan,
    seed: Option<&'a dyn Fn(&str) -> String>,
    catalogue: Catalogue,
) -> (Vec<Lowered>, Vec<Refusal>) {
    let (svg_roots, tree) = Tree::of(plan);
    if svg_roots.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let (mut out, mut refusals) = (Vec::with_capacity(svg_roots.len()), Vec::new());
    let mut l = Lowering::<META> { plan, tree: &tree, seed, catalogue, scratch: Scratch::default() };
    for i in svg_roots {
        l.scratch.refusals.clear();
        l.scratch.record = Record::default();
        l.scratch.node_ids.clear();
        l.scratch.motions.clear();
        l.scratch.rows.clear();
        l.scratch.path_lengths.clear();
        l.scratch.parts.clear();
        (l.scratch.node_limit_refused, l.scratch.row_limit_refused) = (false, false);
        let (test_id, size) = l.root(i);
        let gradients = l.resolve_gradients();
        let clips = l.resolve_clips();
        if l.scratch.refusals.is_empty() {
            let (node_ids, record) = (std::mem::take(&mut l.scratch.node_ids), std::mem::take(&mut l.scratch.record));
            let motions = std::mem::take(&mut l.scratch.motions);
            let path_lengths = std::mem::take(&mut l.scratch.path_lengths);
            let parts = std::mem::take(&mut l.scratch.parts);
            out.push(Lowered {
                site: i,
                test_id,
                size,
                node_ids,
                record,
                clips,
                gradients,
                motions,
                path_lengths,
                parts,
            });
        } else {
            refusals.append(&mut l.scratch.refusals);
        }
    }
    (out, refusals)
}

/// Styles a node of the subtree may carry, drawn by this record.
fn is_paint(s: StyleId) -> bool {
    use StyleId::*;
    const P: [StyleId; 13] = [
        Fill,
        Stroke,
        StrokeWidth,
        StrokeLinecap,
        StrokeLinejoin,
        StrokeMiterlimit,
        StrokeDasharray,
        StrokeDashoffset,
        FillOpacity,
        StrokeOpacity,
        FillRule,
        ClipRule,
        TextColor,
    ];
    P.contains(&s)
}
const PROPS: [PropId; 6] = [PropId::D, PropId::Points, PropId::X1, PropId::Y1, PropId::X2, PropId::Y2];
const GEOMETRY: [StyleId; 9] = {
    use StyleId::*;
    [Cx, Cy, R, Rx, Ry, X, Y, Width, Height]
};

impl<'a, const META: bool> Lowering<'a, META> {
    fn refuse(&mut self, site: u32, what: impl Into<String>, fix: impl Into<String>) {
        self.scratch.refusals.push(Refusal { site, binding: None, what: what.into(), fix: fix.into() });
    }

    fn refuse_binding(&mut self, site: u32, kind: BindingKind, id: u16, what: impl Into<String>, fix: &str) {
        // The last declaration wins, just as in bindings(). Resolve only on refusal.
        let bindings = self.plan.node(NodesId(site)).bindings;
        let matching = bindings.iter().filter(|&idx| {
            let row = self.plan.binding(idx);
            row.kind == kind && row.id == id
        });
        let binding = matching.last();
        self.scratch.refusals.push(Refusal { site, binding, what: what.into(), fix: fix.into() });
    }

    fn dynamic_style(&mut self, site: u32, style: StyleId, fix: &str) {
        self.refuse_binding(
            site,
            BindingKind::Style,
            style as u16,
            format!("a dynamic {}", attribute_name(style)),
            fix,
        );
    }

    fn root(&mut self, site: u32) -> (Option<String>, Option<(f32, f32)>) {
        let mut b = std::mem::take(&mut self.scratch.bindings_buf);
        b.fill(self.plan, site);
        let (mut test_id, mut hidden) = (None, false);
        for &(id, v) in &b.props {
            match PropId::from_wire(id) {
                Some(PropId::ViewBox) => match v {
                    Value::Str(s) => {
                        let vb = view_box(s);
                        match svg::view_box_transform(vb, None, 1.0, 1.0).and(vb) {
                            Some(vb) => self.scratch.record.view_box = Some([vb.x, vb.y, vb.width, vb.height]),
                            None => self.refuse(
                                site,
                                format!("viewBox {s:?} has no area or does not parse"),
                                "Write four numbers with a positive width and height",
                            ),
                        }
                    }
                    _ => self.refuse(site, "a viewBox bound to state", "Write the viewBox as a literal and compute the points in its units, as in d=`M${x - panX} ${y}`"),
                },
                Some(PropId::PreserveAspectRatio) => match v {
                    Value::Str(s) => match aspect(s) {
                        Some((align, slice)) => (self.scratch.record.align, self.scratch.record.slice) = (align, slice),
                        None => self.refuse(
                            site,
                            format!("preserveAspectRatio {s:?}"),
                            "Write none, or xMin|xMid|xMax with YMin|YMid|YMax, then meet or slice",
                        ),
                    },
                    _ => self.refuse(site, "a preserveAspectRatio bound to state", "Write it as a literal"),
                },
                Some(PropId::AccessibilityLabel) => match v {
                    Value::Str(s) if s.len() > u16::MAX as usize && !s.trim().is_empty() => self.refuse(
                        site,
                        format!("accessible label is {} bytes (limit {})", s.len(), u16::MAX),
                        "Shorten the svg aria-label to at most 65,535 UTF-8 bytes",
                    ),
                    Value::Str(s) => self.scratch.record.label = (!s.trim().is_empty()).then(|| s.to_owned()),
                    // Each host reads the current name from the scene's Label row.
                    Value::Bound => {}
                    _ => self.refuse(site, "an accessible name on an svg that is not text", "Write the label as text"),
                },
                Some(PropId::AccessibilityElementsHidden) => {
                    hidden = matches!(v, Value::Bool(true) | Value::Str("true"));
                }
                Some(PropId::TestId) => {
                    if let (true, Value::Str(s)) = (META, v) {
                        test_id = Some(s.into());
                    }
                }
                Some(p) => self.refuse(
                    site,
                    format!("the {p:?} property on an svg"),
                    "Remove it; the vector catalogue reads viewBox, preserveAspectRatio, aria-label and aria-hidden",
                ),
                None => self.refuse(site, format!("property id {id}"), "Rebuild with this toolchain"),
            }
        }
        if hidden {
            self.scratch.record.label = None;
        }
        let mut size = (None, None);
        for &(id, v) in &b.styles {
            match (StyleId::from_bit(id as u32), v) {
                (Some(StyleId::Width), v) => size.0 = length(v),
                (Some(StyleId::Height), v) => size.1 = length(v),
                (Some(StyleId::OverflowX | StyleId::OverflowY), v) if !matches!(v, Value::Str("hidden" | "clip")) => {
                    self.refuse(
                        site,
                        "an svg whose overflow is not hidden",
                        "Remove overflow: the record clips to its box",
                    );
                }
                (Some(s @ (StyleId::ClipPath | StyleId::SvgMask)), _) => self.bad_clip(site, s, "on the SVG root"),
                (Some(_), _) => {}
                (None, _) => self.refuse(site, format!("style id {id}"), "Rebuild with this toolchain"),
            }
        }
        self.refuse_regions(site, inside(site), true);
        let mut inherited = self.paint(site, &b, &Inherited::default());
        let list = self.transitions(site, NodeType::Svg, false);
        inherited.motion = Self::paint_motion(&b, &list, [None; 2]);
        self.scratch.bindings_buf = b;
        let kids = self.tree.nodes(site).len().min(u16::MAX as usize);
        self.scratch.record.nodes.reserve(kids);
        if META {
            self.scratch.node_ids.reserve(kids);
        }
        self.draw(site, inside(site), None, &inherited);
        (test_id, size.0.zip(size.1))
    }

    fn bad_clip(&mut self, site: u32, style: StyleId, reason: &str) {
        let name = if style == StyleId::SvgMask { "mask" } else { "clip-path" };
        self.refuse_binding(
            site,
            BindingKind::Style,
            style as u16,
            format!("{name} {reason}"),
            "Use one literal url(#id) per group or shape and define it in the same svg. Nest groups for multiple effects.",
        );
    }

    fn resolve_clips(&mut self) -> Clips {
        let mut clips = Clips::new();
        let mut budget = usize::from(u16::MAX);
        let mut definitions = std::mem::take(&mut self.scratch.definitions);
        for (site, target, style, id) in std::mem::take(&mut self.scratch.references) {
            let kind = if style == StyleId::SvgMask { NodeType::SvgMask } else { NodeType::SvgClipPath };
            let Some(def) = definition(self.plan, &mut definitions, site, &id).filter(|d| d.kind == kind) else {
                self.bad_clip(site, style, &format!("with missing {} {id:?}", kind.svg_tag().unwrap()));
                continue;
            };
            def.used = true;
            let Some(index) = target else { continue };
            for shape in &def.shapes {
                let cost = match &shape.geometry {
                    Geometry::Path(s) => s.len().max(1),
                    _ => 1,
                };
                let Some(left) = budget.checked_sub(cost) else {
                    self.bad_clip(site, style, "expansion exceeds 65,535 outlines or path segments");
                    return clips;
                };
                budget = left;
            }
            clips.insert(index, def.shapes.clone());
        }
        for (id, def) in definitions.into_iter().flat_map(|(id, defs)| defs.into_values().map(move |d| (id, d))) {
            if !def.used {
                self.refuse_binding(
                    def.site,
                    BindingKind::Prop,
                    PropId::Id as u16,
                    format!("unused <{}> {id:?}", def.kind.svg_tag().unwrap()),
                    "Remove the unused definition",
                );
            }
        }
        clips
    }

    fn node(
        &mut self,
        site: u32,
        parent: Option<u16>,
        inherited: &Inherited,
        clip: Option<(NodeType, svg::Affine, &mut Vec<Outline>)>,
    ) {
        let plan = self.plan;
        let ty = NodeType::from_wire(plan.node(NodesId(site)).node_type);
        let Some(ty) = ty.filter(|t| t.is_svg_element()) else {
            return self.refuse(
                site,
                format!("{ty:?} inside an svg"),
                "Only g, path, circle, ellipse, rect, line, polyline and polygon draw inside an svg",
            );
        };
        use NodeType::{SvgCircle, SvgEllipse, SvgGroup, SvgLine, SvgPath, SvgPolygon, SvgPolyline, SvgRect};
        use NodeType::{SvgClipPath, SvgDefs, SvgMask};
        let container = matches!(ty, SvgDefs | SvgClipPath | SvgMask);
        let definition = container || clip.is_some();
        let supported =
            matches!(ty, SvgGroup | SvgPath | SvgPolyline | SvgPolygon | SvgCircle | SvgLine | SvgRect | SvgEllipse);
        let gradient = matches!(ty, NodeType::SvgLinearGradient | NodeType::SvgRadialGradient);
        if gradient && clip.is_none() && self.catalogue == Catalogue::Uikit {
            let rows = self.scratch.record.rows.len();
            self.gradient(site, ty, inherited);
            self.check_definition_rows(site, rows);
            return;
        }
        if clip.is_some() && (!supported || ty == SvgGroup) {
            return self.refuse(site, "a definition containing more than plain shapes", "Use literal shape geometry");
        }
        if !supported && !container {
            let tag = ty.svg_tag().unwrap_or("?");
            return self.refuse(
                site,
                format!("<{tag}> is not drawn by the vector catalogue"),
                format!("Remove <{tag}>, or draw the icon as an image (refused: {})", REFUSED.join(", ")),
            );
        }
        self.refuse_regions(site, inside(site), ty == SvgGroup);
        let mut b = std::mem::take(&mut self.scratch.bindings_buf);
        b.fill(plan, site);
        let mut reference = None;
        let mut name = None;
        // Scalar updates target a retained shape. Inherited group metrics still
        // require literals because one group can feed many descendants.
        let metrics = !definition && ty != SvgGroup;
        let mut take_metric = |s: StyleId| {
            metrics
                && b.styles
                    .iter()
                    .position(|&(k, v)| k == s as u16 && v == Value::Bound)
                    .map(|i| b.styles.remove(i))
                    .is_some()
        };
        let dash_list = take_metric(StyleId::StrokeDasharray);
        let radius = ty == NodeType::SvgCircle && take_metric(StyleId::R);
        let width = take_metric(StyleId::StrokeWidth);
        let alpha = take_metric(StyleId::StrokeOpacity);
        let dash_offset = take_metric(StyleId::StrokeDashoffset);
        let (mut test_id, mut live_path, mut text) = (None, false, [None; 6]);
        let mut path_length = None;
        for &(id, v) in &b.props {
            match PropId::from_wire(id) {
                Some(PropId::TestId) => {
                    if let (true, Value::Str(s)) = (META, v) {
                        test_id = Some(s.into());
                    }
                }
                Some(PropId::Id) if matches!(ty, SvgMask | SvgClipPath) => {
                    if let Value::Str(id) = v {
                        name = Some(id);
                    }
                }
                Some(PropId::ClipPathUnits) if ty == SvgClipPath && v == Value::Str("userSpaceOnUse") => {}
                Some(PropId::MaskContentUnits) if ty == SvgMask && v == Value::Str("userSpaceOnUse") => {}
                Some(PropId::MaskUnits) if ty == SvgMask && v == Value::Str("objectBoundingBox") => {}
                Some(p @ (PropId::ClipPathUnits | PropId::MaskContentUnits | PropId::MaskUnits)) => self
                    .refuse_binding(
                        site,
                        BindingKind::Prop,
                        id,
                        format!("{p:?}={v:?}"),
                        "Omit the units and use literal geometry in user space",
                    ),
                Some(p) if !container && PROPS.contains(&p) => match v {
                    Value::Bound if metrics && path_attribute(ty, p) => live_path = true,
                    Value::Bound => self.refuse_binding(
                        site,
                        BindingKind::Prop,
                        id,
                        format!("a dynamic {}", attribute_name(p)),
                        "Use literal geometry. You can bind fill, stroke or color to state.",
                    ),
                    Value::Num(_) | Value::Str(_) => text[PROPS.iter().position(|&k| k == p).unwrap()] = Some(v),
                    Value::Bool(_) => self.refuse(site, format!("a boolean {}", attribute_name(p)), "Write a number"),
                },
                Some(PropId::PathLength) if metrics => match length(v) {
                    Some(n) if n > 0.0 => path_length = Some(n),
                    _ => self.refuse_binding(
                        site,
                        BindingKind::Prop,
                        id,
                        if v == Value::Bound { "a dynamic pathLength".into() } else { format!("pathLength {v:?}") },
                        "Write a literal number above 0",
                    ),
                },
                Some(PropId::PathLength) => self.refuse(
                    site,
                    format!("pathLength on <{}>", ty.svg_tag().unwrap_or("?")),
                    "Write stroke-dasharray and stroke-dashoffset as literals in user units",
                ),
                Some(p) => {
                    self.refuse(site, format!("the {p:?} property on <{}>", ty.svg_tag().unwrap_or("?")), "Remove it")
                }
                None => self.refuse(site, format!("property id {id}"), "Rebuild with this toolchain"),
            }
        }
        let mut lengths = [None; 9];
        let (mut opacity, mut transform) = (1.0f32, None);
        for &(id, v) in &b.styles {
            let Some(s) = StyleId::from_bit(id as u32) else {
                self.refuse(site, format!("style id {id}"), "Rebuild with this toolchain");
                continue;
            };
            if matches!(s, StyleId::ClipPath | StyleId::SvgMask) {
                if definition {
                    self.bad_clip(site, s, "nested inside a definition");
                } else if reference.replace((s, v)).is_some() {
                    self.bad_clip(site, s, "combined with clip-path on the same node");
                }
                continue;
            }
            if s == StyleId::Transition {
                continue;
            }
            if definition && v == Value::Bound {
                self.dynamic_style(site, s, "Write a literal inside the definition");
                continue;
            }
            if is_paint(s) {
                continue;
            }
            match (s, v) {
                (StyleId::Opacity, Value::Num(n)) if !container => opacity = (n as f32).clamp(0.0, 1.0),
                (StyleId::Transform, Value::Str(t)) if !container || ty == SvgClipPath => {
                    match TransformList::parse(t).map(|l| l.matrix()).filter(|m| m.iter().all(|v| v.is_finite())) {
                        Some(m) => transform = (m != svg::transform::IDENTITY).then_some(m),
                        None => self.refuse(
                            site,
                            format!("transform {t:?}"),
                            "Write translate, scale, rotate, skewX, skewY or matrix",
                        ),
                    }
                }
                (g, v) if !container && GEOMETRY.contains(&g) => match v {
                    Value::Bound if metrics && live_length(ty, g) => live_path = true,
                    Value::Bound => self.dynamic_style(site, g, "Write the shape's geometry as a literal"),
                    v => match length(v) {
                        Some(n) => lengths[GEOMETRY.iter().position(|&k| k == g).unwrap()] = Some(n),
                        None => self.refuse(
                            site,
                            format!("{} {v:?}", attribute_name(g)),
                            "Write a number of user units (px); percentages are not built",
                        ),
                    },
                },
                (StyleId::Opacity | StyleId::Transform, Value::Bound) => {
                    self.dynamic_style(site, s, "Write it as a literal")
                }
                (StyleId::Visibility, _) => self.refuse(
                    site,
                    format!("visibility on <{}>", ty.svg_tag().unwrap_or("?")),
                    if container || ty == SvgGroup {
                        "Set the `fill` and the `stroke` of each shape in it to `none` while it is hidden"
                    } else {
                        "Set its `fill` and its `stroke` to `none` while it is hidden"
                    },
                ),
                (s, v) => self.refuse(
                    site,
                    format!("{} {v:?} on <{}>", attribute_name(s), ty.svg_tag().unwrap_or("?")),
                    format!("Remove it: the vector catalogue does not include it (refused: {})", REFUSED.join(", ")),
                ),
            }
        }
        if self.catalogue != Catalogue::Uikit && (container || reference.is_some()) {
            return self.refuse(
                site,
                format!("<{}> with SVG definitions, clip-path or mask, available only on UIKit", ty.svg_tag().unwrap()),
                "Remove the local reference and its definition or use an image",
            );
        }
        if radius {
            // A unit circle preserves its centre even if the first radius is zero.
            lengths[GEOMETRY.iter().position(|&k| k == StyleId::R).unwrap()] = Some(1.0);
        }
        let rows = self.scratch.record.rows.len();
        let mut paint = self.paint(site, &b, inherited);
        if definition {
            self.check_definition_rows(site, rows);
        }
        let list = self.transitions(site, ty, definition);
        paint.motion = Self::paint_motion(&b, &list, inherited.motion);
        let outline_motion = self.outline_motion(site, ty, &b, radius, &list);
        let dash_motion =
            if dash_offset { motion::timing(&list, exact_motion::Property::StrokeDashoffset) } else { None };
        self.scratch.bindings_buf = b;
        if container {
            let tree = self.tree;
            let kids = tree.nodes(site);
            if ty == SvgDefs && kids.len() == 0 {
                return self.refuse(site, "an empty <defs>", "Remove the empty container");
            }
            let mut shapes = Vec::new();
            for child in kids {
                if ty != SvgDefs {
                    self.node(child, None, &paint, Some((ty, transform.unwrap_or(svg::IDENTITY), &mut shapes)));
                    continue;
                }
                let child_type = NodeType::from_wire(plan.node(NodesId(child)).node_type);
                if matches!(
                    child_type,
                    Some(SvgClipPath | SvgMask | NodeType::SvgLinearGradient | NodeType::SvgRadialGradient)
                ) {
                    self.node(child, None, &paint, None);
                } else {
                    let tag = child_type.and_then(NodeType::svg_tag).unwrap_or("unknown");
                    self.refuse(
                        child,
                        format!("<{tag}> inside <defs>"),
                        "Keep only referenced clipPath, mask and gradient definitions inside defs",
                    );
                }
            }
            if ty != SvgDefs {
                self.define(site, ty, name, shapes, None);
            }
            return;
        }
        if width {
            paint.shape.width = 1.;
        }
        if alpha {
            paint.shape.stroke_opacity = 1.;
        }
        if dash_list {
            paint.shape.dashes.clear();
        }
        let geometry = if live_path {
            Some(Geometry::Path(Vec::new()))
        } else if ty == NodeType::SvgGroup {
            None
        } else {
            self.geometry(site, ty, &text, &lengths)
        };
        // The host measures an outline whose dashes move.
        let live = live_path || radius || dash_offset || dash_list;
        let measured = path_length.filter(|_| live);
        if let (false, Some(units), Some(outline)) = (live, path_length, &geometry) {
            dashes::to_user_units(&mut paint.shape, outline, units, 0.0);
        }
        if let Some((kind, matrix, outlines)) = clip {
            if let Some(geometry) = geometry {
                let transform = svg::mul(matrix, transform.unwrap_or(svg::IDENTITY));
                if !transform.iter().all(|v| v.is_finite()) {
                    return self.refuse(site, "overflowing clip transform", "Reduce the transform");
                }
                let even_odd = if kind == SvgMask {
                    let s = &paint.shape;
                    if s.fill != (Paint::Color { light: u32::MAX, dark: u32::MAX })
                        || paint.strokes()
                        || s.fill_opacity != 1.0
                        || opacity != 1.0
                    {
                        return self.refuse(
                            site,
                            "a mask with paint other than opaque white fills",
                            "Use solid white shapes without strokes or supply an image",
                        );
                    }
                    s.even_odd
                } else {
                    paint.clip_even_odd
                };
                outlines.push(Outline { geometry, transform, even_odd });
            }
            return;
        }
        let visible = ty == SvgGroup || geometry.is_some();
        let clipped = reference.is_some();
        if let Some((style, v)) = reference {
            match v {
                Value::Str(text) if let Some(KPaint::Url(id)) = KPaint::parse(text) => {
                    let target = u16::try_from(self.scratch.record.nodes.len()).ok().filter(|_| visible);
                    self.scratch.references.push((site, target, style, id));
                    paint.masked |= style == StyleId::SvgMask;
                }
                _ => self.bad_clip(site, style, "with a non-local or dynamic reference"),
            }
        }
        if !visible {
            // A shape with no area renders nothing (SVG 2 §10), as in a browser.
            if self.scratch.in_loop {
                // No element of the scene supplies its paint while the list is empty.
                self.scratch.record.rows.truncate(rows);
            }
            return;
        }
        // The default mask region encloses the fill, but a wide stroke can extend beyond it.
        if paint.masked && geometry.is_some() && paint.strokes() {
            return self.refuse(site, "a stroke inside a masked drawing", "Use clip-path for a stroked target");
        }
        if let Some(geom) = geometry.as_ref().filter(|_| paint.strokes()) {
            let dashes = &paint.shape.dashes;
            let budget = match measured {
                Some(units) if !dashes.is_empty() => check_dash_count(units, dashes),
                _ => check_dash_budget(geom, dashes),
            };
            if let Err(msg) = budget {
                self.refuse(site, msg, "Use a larger dash period or fewer dashes (at most 1,000 computed dashes)");
                return;
            }
        }
        let [fill, stroke] = match geometry {
            Some(_) => [
                paint.gradients[0].filter(|_| paint.shape.fill != Paint::None),
                paint.gradients[1].filter(|_| paint.strokes()),
            ],
            None => [None; 2],
        };
        let gradient = fill.is_some() || stroke.is_some();
        if gradient && (live_path || radius) || stroke.is_some() && (width || alpha || dash_offset || dash_list) {
            return self.refuse(
                site,
                "a gradient on bound geometry or a bound stroke",
                "Use literal geometry, or a colour in place of the gradient",
            );
        }
        let dashed = paint.strokes() && (dash_list || !paint.shape.dashes.is_empty());
        if outline_motion.is_some() && dashed && measured.is_some() {
            let what = format!("bound geometry on <{}> that moves with pathLength", ty.svg_tag().unwrap_or("?"));
            return self.refuse_transition(
                site,
                what,
                "Write the dashes in user units without pathLength, or remove the transition",
            );
        }
        // A host masks a gradient with its outline, so its layer can carry no other paint or clip.
        // An Apple host cuts dashes that nothing moves into the outline, which leaves none to fill.
        let cut = self.catalogue.cuts_dashes() && dashed && !live && geometry.is_some() && ty != NodeType::SvgLine;
        let filled = paint.shape.fill != Paint::None;
        let split = gradient && clipped || (gradient || cut) && filled && paint.strokes();
        let Some(index) = self.next_node(site, if split { 2 } else { 0 }) else { return };
        let stroked = index + if split { 1 + u16::from(filled) } else { 0 };
        self.scratch.path_lengths.extend(measured.filter(|_| dashed).map(|units| (stroked, units)));
        // The host sets a list and an offset before the outline, so one that moves is measured again with them.
        for (on, what) in [
            (dash_list && dashed, Dynamic::Dashes(stroked)),
            (dash_offset && dashed, Dynamic::DashOffset(stroked)),
            (live_path, Dynamic::Path(index)),
            (radius && !live_path, Dynamic::Radius(index)),
            (width, Dynamic::StrokeWidth(stroked)),
            (alpha, Dynamic::StrokeOpacity(stroked)),
        ] {
            if on {
                self.row(site, what);
            }
        }
        self.moves(index, Moving::Outline, outline_motion);
        self.moves(stroked, Moving::DashOffset, dash_motion.filter(|_| dashed));
        if META {
            self.scratch.node_ids.push(test_id);
        }
        if let Some(g) = geometry {
            let moves = paint.motion;
            let shape = paint.into_shape(g);
            if split {
                self.scratch.record.nodes.push(Node { parent, transform, opacity, shape: None });
                let filled = Shape { stroke: Paint::None, ..shape.clone() };
                let outlined = Shape { fill: Paint::None, ..shape };
                let parts = [
                    (filled.fill != Paint::None, filled, fill),
                    (outlined.stroke != Paint::None || width || alpha || dash_offset || dash_list, outlined, stroke),
                ];
                for (_, shape, reference) in parts.into_iter().filter(|p| p.0) {
                    self.shape_node(
                        Node { parent: Some(index), transform: None, opacity: 1.0, shape: Some(shape) },
                        reference,
                        moves,
                    );
                    if META {
                        self.scratch.node_ids.push(None);
                    }
                }
            } else {
                self.shape_node(Node { parent, transform, opacity, shape: Some(shape) }, fill.or(stroke), moves);
            }
            self.part(site, index);
        } else {
            self.scratch.record.nodes.push(Node { parent, transform, opacity, shape: None });
            self.part(site, index);
            self.draw(site, inside(site), Some(index), &paint);
        }
    }

    /// The place of the next node of the record, when `more` others fit after it.
    fn next_node(&mut self, site: u32, more: u16) -> Option<u16> {
        let next = u16::try_from(self.scratch.record.nodes.len()).ok().filter(|&i| i < u16::MAX - more);
        if next.is_none() && !std::mem::replace(&mut self.scratch.node_limit_refused, true) {
            self.refuse(
                site,
                format!("svg has more than {} nodes", u16::MAX),
                "Simplify the svg to at most 65,535 groups and shapes",
            );
        }
        next
    }

    fn shape_node(&mut self, node: Node, gradient: Option<u16>, moves: motion::PaintMotion) {
        let index = self.scratch.record.nodes.len() as u16;
        self.scratch.painted.extend(gradient.map(|g| (index, g)));
        if let Some(shape) = &node.shape {
            self.moves_paint(index, shape, moves);
        }
        self.scratch.record.nodes.push(node);
    }

    fn define(
        &mut self,
        site: u32,
        kind: NodeType,
        name: Option<&'a str>,
        shapes: Vec<Outline>,
        gradient: Option<gradient::Source>,
    ) {
        let problem = match name {
            Some(id) if !id.is_empty() => {
                let definition = Definition { site, kind, shapes, gradient, used: false };
                let named = self.scratch.definitions.entry(id).or_default();
                if named.insert(scope(self.plan, inside(site)), definition).is_none() {
                    return;
                }
                format!("duplicate id {id:?}")
            }
            _ => format!("<{}> without a literal id", kind.svg_tag().unwrap()),
        };
        let fix = "Give each definition a unique literal id";
        self.refuse_binding(site, BindingKind::Prop, PropId::Id as u16, problem, fix);
    }

    // Definitions have no part template to supply a row when an arm mounts.
    fn check_definition_rows(&mut self, site: u32, before: usize) {
        if self.scratch.in_loop && self.scratch.record.rows.len() > before {
            self.refuse(
                site,
                "a paint that needs a live value inside a repeated or conditional SVG definition",
                "Use a literal colour, or set color on a group around the gradient and its shapes and use stop-color=\"currentColor\"",
            );
        }
    }

    fn row(&mut self, site: u32, what: Dynamic) -> Paint {
        if let Some(&i) = self.scratch.rows.get(&(site, what.tag())) {
            return Paint::Row(i);
        }
        let Some(next) = u16::try_from(self.scratch.record.rows.len()).ok().filter(|&i| i < u16::MAX) else {
            if !self.scratch.row_limit_refused {
                self.scratch.row_limit_refused = true;
                self.refuse(
                    site,
                    format!("svg has more than {} dynamic paint rows", u16::MAX),
                    "Reduce state-bound fill, stroke or color bindings to at most 65,535",
                );
            }
            return Paint::None;
        };
        self.scratch.rows.insert((site, what.tag()), next);
        self.scratch.record.rows.push(Row { site, what });
        Paint::Row(next)
    }

    fn color(&mut self, site: u32, what: Dynamic, v: Value, current: Paint) -> Option<Paint> {
        let s = match v {
            Value::Bound => return Some(self.row(site, what)),
            Value::Str(s) => s,
            v => {
                self.refuse(site, format!("{what:?} {v:?}"), "Write a colour");
                return None;
            }
        };
        let plan = self.plan;
        if let Some(value) = modes::refused(plan, s) {
            self.refuse(
                site,
                format!("the theme token {s:?} as SVG paint because a mode gives it {value:?}"),
                format!("Set {s} to a hex, rgb(), named or light-dark() colour in every mode"),
            );
            return None;
        }
        let paint = KPaint::parse(s).filter(|p| what != Dynamic::Color || *p != KPaint::None);
        let token = paint
            .is_none()
            .then(|| plan.theme.iter().find(|t| plan.str(t.name) == s).map(|t| plan.str(t.value)))
            .flatten();
        let paint = paint.or_else(|| token.and_then(parse_color_value).map(KPaint::Color));
        let role = svg::color_role(token.unwrap_or(s));
        // A design that gives the role a colour of its own replaces the system's.
        let own = |role| plan.theme.iter().any(|t| svg::color_role(plan.str(t.role)) == Some(role));
        // The engine gives a role that follows `accent-color` its pair, in the row of a bound paint.
        let follows = |role: usize| {
            let accent = match self.catalogue {
                Catalogue::Uikit => svg::ACCENT_ROLES[role][0],
                Catalogue::Appkit => svg::ACCENT_ROLES[role][1],
                _ => false,
            };
            accent && (!own(role) || svg::COLOR_ROLES[role] == "AccentColor")
        };
        let accent = StyleId::AccentColor as u16;
        let scoped = || plan.bindings.iter().any(|b| b.kind == BindingKind::Style && b.id == accent);
        let system = role.filter(|&r| match self.catalogue {
            Catalogue::Uikit => svg::UIKIT_COLORS[r],
            Catalogue::Appkit => !own(r),
            _ => false,
        });
        if role.is_some_and(|role| follows(role) && (system.is_none() || scoped())) {
            return Some(self.row(site, what));
        }
        if let Some(role) = system.filter(|&role| !own(role)) {
            return Some(Paint::System(role as u8 + 1));
        }
        match (paint, token) {
            (Some(KPaint::None), _) => return Some(Paint::None),
            (Some(KPaint::CurrentColor), _) => return Some(current),
            (Some(KPaint::Color(ParsedColor::Fixed(c))), _) => return Some(Paint::Color { light: c, dark: c }),
            (Some(KPaint::Color(ParsedColor::LightDark(a, b))), _) => return Some(Paint::Color { light: a, dark: b }),
            (Some(KPaint::Url(..)), _) => self.refuse(
                site,
                format!("the paint {s:?}: gradients and patterns"),
                "Use a colour, currentColor or none",
            ),
            (_, Some(value)) if role.is_some() => self.refuse(
                site,
                format!("the theme token {s:?} as SVG paint because its value is the system role {value:?}"),
                format!("Set {s} to an explicit pair such as light-dark(#FFFFFF, #1C1C1E)"),
            ),
            (Some(KPaint::Color(c)), _) => self.refuse(
                site,
                format!("the colour {s:?} ({c:?}): roles, platform colours and wide-gamut colours"),
                "Use a hex, rgb(), named or light-dark() colour, or a theme token",
            ),
            (None, _) => {
                self.refuse(site, format!("the paint {s:?}"), "Use a colour, currentColor, none or a theme token")
            }
        }
        None
    }

    fn paint(&mut self, site: u32, b: &Bindings, inherited: &Inherited) -> Inherited {
        let mut p = inherited.clone();
        let get = |s: StyleId| b.styles.binary_search_by_key(&(s as u16), |&(k, _)| k).ok().map(|i| b.styles[i].1);
        if let Some(c) = get(StyleId::TextColor).and_then(|v| self.color(site, Dynamic::Color, v, inherited.current)) {
            p.current = c;
        }
        // currentColor resolves where it is specified, to that node's color.
        let paints = [(StyleId::Fill, Dynamic::Fill), (StyleId::Stroke, Dynamic::Stroke)];
        for (i, (style, what)) in paints.into_iter().enumerate() {
            let Some(v) = get(style) else { continue };
            let reference = self.gradient_reference(site, style, v);
            let paint = if reference.is_some() { Some(Paint::Current) } else { self.color(site, what, v, p.current) };
            if let Some(paint) = paint {
                *(if i == 0 { &mut p.shape.fill } else { &mut p.shape.stroke }) = paint;
                p.gradients[i] = reference;
            }
        }
        let number = |s: StyleId, slot: &mut f32, min: f32, this: &mut Self| match get(s) {
            None => {}
            Some(Value::Bound) if s != StyleId::StrokeMiterlimit => {
                this.dynamic_style(site, s, "Write a literal number here, or bind it on each shape")
            }
            Some(Value::Bound) => this.dynamic_style(site, s, "Write a literal number"),
            Some(v) => match length(v) {
                Some(n) if n >= min => *slot = n,
                _ => this.refuse(
                    site,
                    format!("{} {v:?}", attribute_name(s)),
                    format!("Write a literal number at least {min}"),
                ),
            },
        };
        number(StyleId::StrokeWidth, &mut p.shape.width, 0.0, self);
        number(StyleId::StrokeMiterlimit, &mut p.shape.miter, 1.0, self);
        number(StyleId::StrokeDashoffset, &mut p.shape.dash_offset, f32::MIN, self);
        let unit = |s: StyleId, slot: &mut f32, this: &mut Self| match get(s) {
            None => {}
            Some(Value::Bound) => this.dynamic_style(site, s, "Write a literal number from 0 to 1"),
            Some(Value::Num(n)) => *slot = (n as f32).clamp(0.0, 1.0),
            Some(v) => this.refuse(site, format!("{} {v:?}", attribute_name(s)), "Write a literal number from 0 to 1"),
        };
        unit(StyleId::FillOpacity, &mut p.shape.fill_opacity, self);
        unit(StyleId::StrokeOpacity, &mut p.shape.stroke_opacity, self);
        for (style, rule) in [(StyleId::FillRule, &mut p.shape.even_odd), (StyleId::ClipRule, &mut p.clip_even_odd)] {
            match get(style) {
                None => {}
                Some(Value::Str("nonzero")) => *rule = false,
                Some(Value::Str("evenodd")) => *rule = true,
                Some(Value::Bound) => self.dynamic_style(site, style, "Write nonzero or evenodd"),
                Some(v) => self.refuse(site, format!("{} {v:?}", attribute_name(style)), "Write nonzero or evenodd"),
            }
        }
        match get(StyleId::StrokeLinecap) {
            None => {}
            Some(Value::Str("butt")) => p.shape.cap = Cap::Butt,
            Some(Value::Str("round")) => p.shape.cap = Cap::Round,
            Some(Value::Str("square")) => p.shape.cap = Cap::Square,
            Some(v) => self.refuse(site, format!("stroke-linecap {v:?}"), "Write butt, round or square"),
        }
        match get(StyleId::StrokeLinejoin) {
            None => {}
            Some(Value::Str("miter")) => p.shape.join = Join::Miter,
            Some(Value::Str("round")) => p.shape.join = Join::Round,
            Some(Value::Str("bevel")) => p.shape.join = Join::Bevel,
            Some(v) => self.refuse(
                site,
                format!("stroke-linejoin {v:?} (miter-clip and arcs are not built)"),
                "Write miter, round or bevel",
            ),
        }
        match get(StyleId::StrokeDasharray) {
            None => {}
            Some(Value::Str(s)) => match dashes(s) {
                Some(d) => p.shape.dashes = d,
                None => self.refuse(site, format!("stroke-dasharray {s:?}"), "Write none or non-negative numbers"),
            },
            Some(Value::Num(n)) if n > 0.0 => p.shape.dashes = vec![n as f32, n as f32],
            Some(Value::Bound) => self.dynamic_style(
                site,
                StyleId::StrokeDasharray,
                "Write a literal list here, or bind it on each shape",
            ),
            Some(v) => self.refuse(site, format!("stroke-dasharray {v:?}"), "Write it as a literal"),
        }
        p
    }

    fn geometry(
        &mut self,
        site: u32,
        ty: NodeType,
        text: &[Option<Value<'_>>; 6],
        lengths: &[Option<f32>; 9],
    ) -> Option<Geometry> {
        let len = |s: StyleId| lengths[GEOMETRY.iter().position(|&k| k == s).unwrap()];
        let prop = |p: PropId| text[PROPS.iter().position(|&k| k == p).unwrap()];
        let text_str = |p: PropId| match prop(p)? {
            Value::Str(s) => Some(Cow::Borrowed(s)),
            Value::Num(n) => Some(Cow::Owned(n.to_string())),
            _ => None,
        };
        // A line property rounds through its decimal spelling. A direct cast
        // can pick the other neighbour at an f32 midpoint.
        let at = |p| match prop(p) {
            Some(Value::Num(n)) if n.is_finite() && f64::from(n as f32) == n => n as f32,
            _ => text_str(p).and_then(|t| length(Value::Str(&t))).unwrap_or(0.0),
        };
        match ty {
            NodeType::SvgPath => {
                let d = text_str(PropId::D)?;
                let d: Cow<'_, str> = match self.seed {
                    Some(seed) => Cow::Owned(seed(&d)),
                    None => d,
                };
                match svg::parse_d_whole(&d) {
                    Some(path) if path.0.len() > u16::MAX as usize => {
                        self.refuse(
                            site,
                            format!("path has {} segments (limit {})", path.0.len(), u16::MAX),
                            "Simplify or split the path to at most 65,535 segments",
                        );
                        None
                    }
                    Some(path) => Some(Geometry::Path(path.0.iter().map(seg).collect())),
                    None if d.trim().is_empty() || d.trim() == "none" => None,
                    None => {
                        let good = svg::parse_d(&d).0.len();
                        self.refuse(
                            site,
                            format!("path data {d:?} has an error after its first {good} segments"),
                            "Correct the path data (SVG 2 §9.3 grammar)",
                        );
                        None
                    }
                }
            }
            NodeType::SvgPolyline | NodeType::SvgPolygon => {
                let pts = svg::parse_points(&text_str(PropId::Points)?);
                let closed = ty == NodeType::SvgPolygon;
                if pts.len() < 2 {
                    return None;
                }
                let seg_count = pts.len() + usize::from(closed);
                if seg_count > u16::MAX as usize {
                    let tag = ty.svg_tag().unwrap_or("polyline");
                    self.refuse(
                        site,
                        format!("{tag} has {seg_count} segments (limit {})", u16::MAX),
                        "Simplify or split the shape to at most 65,535 segments",
                    );
                    return None;
                }
                let mut segs = Vec::with_capacity(seg_count);
                segs.push(Seg::Move(pts[0].0, pts[0].1));
                segs.extend(pts[1..].iter().map(|&(x, y)| Seg::Line(x, y)));
                if closed {
                    segs.push(Seg::Close);
                }
                Some(Geometry::Path(segs))
            }
            NodeType::SvgLine => Some(Geometry::Path(vec![
                Seg::Move(at(PropId::X1), at(PropId::Y1)),
                Seg::Line(at(PropId::X2), at(PropId::Y2)),
            ])),
            _ => basic_shape(ty, len, false),
        }
    }
}

/// A shape without area draws nothing (SVG 2 §10). `flat` keeps the outline
/// of one that a transition can open or close.
fn basic_shape(ty: NodeType, len: impl Fn(StyleId) -> Option<f32>, flat: bool) -> Option<Geometry> {
    let sized = |a: f32, b: f32| a > 0.0 && b > 0.0 || flat && a >= 0.0 && b >= 0.0;
    match ty {
        NodeType::SvgCircle | NodeType::SvgEllipse => {
            let (rx, ry) = if ty == NodeType::SvgCircle {
                let r = len(StyleId::R).unwrap_or(0.0);
                (r, r)
            } else {
                let (a, b) = (len(StyleId::Rx), len(StyleId::Ry));
                a.or(b).zip(b.or(a))?
            };
            sized(rx, ry).then(|| Geometry::Ellipse {
                cx: len(StyleId::Cx).unwrap_or(0.0),
                cy: len(StyleId::Cy).unwrap_or(0.0),
                rx,
                ry,
            })
        }
        NodeType::SvgRect => {
            let (w, h) = (len(StyleId::Width).unwrap_or(0.0), len(StyleId::Height).unwrap_or(0.0));
            if !sized(w, h) {
                return None;
            }
            let (a, b) = (len(StyleId::Rx).filter(|v| *v >= 0.0), len(StyleId::Ry).filter(|v| *v >= 0.0));
            let (rx, ry) = a.or(b).zip(b.or(a)).unwrap_or((0.0, 0.0));
            let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
            let (rx, ry) = if rx > 0.0 && ry > 0.0 { (rx, ry) } else { (0.0, 0.0) };
            Some(Geometry::Rect { x: len(StyleId::X).unwrap_or(0.0), y: len(StyleId::Y).unwrap_or(0.0), w, h, rx, ry })
        }
        _ => None,
    }
}

/// Use the catalogue's geometry rules with the current values of bound lengths.
pub fn shape_wire(plan: &Plan, site: u32, read: impl Fn(u16) -> Option<f32>) -> Option<Vec<u8>> {
    let node = plan.node(NodesId(site));
    let ty = NodeType::from_wire(node.node_type)?;
    let mut lengths = [None; GEOMETRY.len()];
    for id in node.bindings.iter() {
        let b = plan.binding(id);
        if b.kind != BindingKind::Style {
            continue;
        }
        let Some(i) = GEOMETRY.iter().position(|&k| k as u16 == b.id) else { continue };
        let n = match value(plan, b.expr) {
            Value::Bound => read(b.id)?,
            v => length(v)?,
        };
        if !n.is_finite() || n.abs() > RUNTIME_MAX_COORD {
            return None;
        }
        lengths[i] = Some(n);
    }
    let len = |s| lengths[GEOMETRY.iter().position(|&k| k == s)?];
    let moves = motion::may_move(plan, site);
    let geometry = basic_shape(ty, len, moves)?;
    // Kind 4 is a rect whose square corners are ones with radius zero, so that they can open.
    let kind = geometry.wire_kind() + (moves && ty == NodeType::SvgRect) as u8;
    let mut bytes = outline_header(kind, 24);
    geometry.write(&mut bytes);
    Some(bytes)
}

/// What of SVG this build refuses by name rather than draw wrong.
pub const REFUSED: &[&str] = &[
    "gradients outside UIKit",
    "focal points and repeated gradients",
    "patterns",
    "use",
    "symbol",
    "text",
    "filters",
    "masks with translucent or coloured paint",
    "markers",
    "nested svg",
    "foreignObject",
    "animations",
    "percentage lengths",
    "paint-order",
    "vector-effect",
    "transform-origin",
    "miter-clip and arcs joins",
    "mix-blend-mode",
    "visibility",
    "dynamic transform or opacity",
];

/// The paths of a one-colour icon. Each path fills independently, including
/// overlapping shapes with an even-odd fill rule. No device parses path text.
pub fn template(bounds: &str, paths: &str, even_odd: bool) -> Result<Record, String> {
    let b = view_box(bounds).ok_or("invalid template viewBox")?;
    let hint = paths.split(';').take(64).count();
    let mut nodes = Vec::with_capacity(hint);
    let mut style = Inherited::default();
    (style.shape.fill, style.shape.even_odd) = (Paint::Current, even_odd);
    for d in paths.split(';') {
        let path = svg::parse_d_whole(d).ok_or("invalid template path")?;
        if path.0.is_empty() || path.0.len() > u16::MAX as usize || nodes.len() == u16::MAX as usize {
            return Err("empty or oversized template path list".into());
        }
        nodes.push(Node {
            parent: None,
            transform: None,
            opacity: 1.0,
            shape: Some(style.clone().into_shape(Geometry::Path(path.0.iter().map(seg).collect()))),
        });
    }
    Ok(Record { view_box: Some([b.x, b.y, b.width, b.height]), nodes, ..Record::default() })
}

fn seg(s: &KSeg) -> Seg {
    match *s {
        KSeg::Move(x, y) => Seg::Move(x, y),
        KSeg::Line(x, y) => Seg::Line(x, y),
        KSeg::Cubic(a, b, c, d, e, f) => Seg::Cubic(a, b, c, d, e, f),
        KSeg::Close => Seg::Close,
    }
}

fn view_box(s: &str) -> Option<svg::ViewBox> {
    let mut it = s.split(|c: char| c == ',' || c.is_ascii_whitespace()).filter(|p| !p.is_empty());
    let mut n = [0.0f32; 4];
    for slot in &mut n {
        *slot = it.next()?.parse::<f32>().ok().filter(|v| v.is_finite())?;
    }
    (it.next().is_none() && n[2] > 0.0 && n[3] > 0.0).then_some(svg::ViewBox {
        x: n[0],
        y: n[1],
        width: n[2],
        height: n[3],
    })
}

fn aspect(s: &str) -> Option<(Align, bool)> {
    let mut w = s.split_whitespace();
    let align = w.next()?;
    let slice = match (w.next(), w.next()) {
        (None | Some("meet"), None) => false,
        (Some("slice"), None) => true,
        _ => return None,
    };
    if align == "none" {
        return Some((Align::None, slice));
    }
    let pos = |t: &str| ["Min", "Mid", "Max"].iter().position(|&k| k == t).map(|i| i as u8);
    Some((Align::Fit(pos(align.strip_prefix('x')?.get(..3)?)?, pos(align.get(4..)?.strip_prefix('Y')?)?), slice))
}

/// An absolute length in SVG user units.
fn length(v: Value) -> Option<f32> {
    let n = match v {
        Value::Num(n) => n as f32,
        Value::Str(s) => svg::absolute_length(s.trim(), true)?,
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// A dash list repeated to an even count (SVG 2 §13.5.4); `none` or all
/// zeros is solid. A length may carry one `px`, in any case, as the check reads it.
pub(crate) fn dashes(s: &str) -> Option<Vec<f32>> {
    if s.trim() == "none" {
        return Some(vec![]);
    }
    let mut d = Vec::new();
    for group in s.split(',') {
        let mut parts = group.split_ascii_whitespace().peekable();
        // A comma stands between two lengths.
        parts.peek()?;
        for part in parts {
            d.push(parse_length(part).filter(|v| *v >= 0.0)?);
        }
    }
    if d.iter().all(|v| *v == 0.0) {
        return Some(Vec::new());
    } else if d.len() % 2 == 1 {
        d.extend_from_within(..);
    }
    (d.len() <= 255).then_some(d)
}

fn attribute_name(s: impl std::fmt::Debug) -> String {
    format!("{s:?}").chars().fold(String::new(), |mut o, c| {
        if c.is_uppercase() && !o.is_empty() {
            o.push('-');
        }
        o.push(c.to_ascii_lowercase());
        o
    })
}
