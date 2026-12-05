//! Inline geometry retained with the paragraph's accepted picture.
use super::*;
use std::ops::Range;

pub(crate) mod selection;

type RunReachKey = ([u32; 4], exact_kernel::BoxDecorationBreak);

#[derive(Clone, Copy, PartialEq)]
struct BoxBits {
    owner: exact_kernel::NodeKey,
    fit_scale: u32,
    size: [u32; 2],
    content: [u32; 4],
    line_offset: u32,
    item_box: Option<[u32; 4]>,
    has_columns: bool,
}

impl BoxBits {
    fn of(kernel: &Kernel, owner: &NodeRef<'_>) -> Self {
        let c = exact_kernel::svg::scene::content_box(kernel, owner);
        Self {
            owner: owner.key,
            fit_scale: owner.fit_scale().to_bits(),
            size: [owner.frame.width, owner.frame.height].map(f32::to_bits),
            content: [c.0, c.1, c.2, c.3].map(f32::to_bits),
            line_offset: kernel.text_line_offset(owner).to_bits(),
            item_box: kernel
                .text_item_box(owner)
                .map(|b| [b.x, b.y, b.width, b.height].map(f32::to_bits)),
            has_columns: kernel.columns(owner.key).is_some(),
        }
    }
}

fn frag_bits(g: &exact_kernel::fragment::Fragment) -> ([u32; 6], (u32, u32)) {
    (
        [g.x, g.y, g.width, g.height, g.dx, g.dy].map(f32::to_bits),
        g.lines,
    )
}

fn run_reach_key(node: &NodeRef<'_>) -> RunReachKey {
    let sides = node.inline_background_reach();
    let (above, below) = node.inline_background_block_reach();
    (
        [sides.start, sides.end, above, below].map(f32::to_bits),
        node.style.rare.box_decoration_break,
    )
}

struct InlineRun {
    key: exact_kernel::NodeKey,
    runs: Range<usize>,
    metrics: (f32, f32),
    reach: crate::text::BoxReach,
    reach_key: RunReachKey,
}

pub(super) struct Captured {
    layout: BoxBits,
    stamp: Option<exact_kernel::text::ParagraphStamp>,
    fragments: Vec<([u32; 6], (u32, u32))>,
    flow_shapes: Vec<exact_kernel::FlowShape>,
    paragraph: Rc<Paragraph>,
    runs: HashMap<ViewId, InlineRun>,
    selection: Option<selection::Source>,
}

impl Captured {
    pub(super) fn new(
        kernel: &Kernel,
        owner: &NodeRef<'_>,
        paragraph: &Rc<Paragraph>,
        palette: &[RunPaint],
    ) -> Option<Rc<Self>> {
        let mut runs = HashMap::<ViewId, InlineRun>::new();
        // The palette already maps canonical runs to their source nodes.
        // Ancestors keep their own font, even when every leaf is larger.
        for (i, paint) in palette.iter().enumerate() {
            let mut at = paint.source;
            while at != owner.id {
                let Some(node) = kernel.node(at) else { break };
                let (cr, jr) = node.inline_clone_reach_at(paint.source);
                let entry = runs.entry(at).or_insert_with(|| {
                    let style = node.computed_style(StyleMask::INHERITED);
                    let style =
                        exact_kernel::TextStyle::from_style(&style).scaled(owner.fit_scale());
                    let (above, below) = node.inline_background_block_reach();
                    InlineRun {
                        key: node.key,
                        runs: i..i + 1,
                        metrics: paragraph.inline_metrics(style),
                        reach: crate::text::BoxReach {
                            sides: node.inline_background_reach(),
                            above,
                            below,
                            clone_reaches: Vec::new(),
                        },
                        reach_key: run_reach_key(&node),
                    }
                });
                entry.runs.end = i + 1;
                if !cr.is_empty() || !jr.is_empty() {
                    entry.reach.clone_reaches.push((i, cr, jr));
                }
                let Some(parent) = node.parent else { break };
                at = parent;
            }
        }
        let selection =
            selection::Source::capture(kernel, owner, paragraph, palette, runs.keys().copied());
        let keep = !runs.is_empty() || selection.is_some();
        keep.then(|| {
            Rc::new(Self {
                layout: BoxBits::of(kernel, owner),
                stamp: owner.paragraph_stamp(),
                fragments: kernel
                    .fragments(owner.key)
                    .unwrap_or(&[])
                    .iter()
                    .map(frag_bits)
                    .collect(),
                flow_shapes: owner.flow_shapes().to_vec(),
                paragraph: paragraph.clone(),
                runs,
                selection,
            })
        })
    }

    pub(super) fn place(
        self: &Rc<Self>,
        box_origin: (f32, f32),
        local_origin: (f32, f32),
        fragments: &[exact_kernel::fragment::Fragment],
        transform: Transform,
    ) -> Rc<PaintedInline> {
        let placements = if fragments.is_empty() {
            vec![(0..usize::MAX, local_origin)]
        } else {
            fragments
                .iter()
                .map(|g| {
                    (
                        g.lines.0 as usize..g.lines.1 as usize,
                        (local_origin.0 + g.dx, local_origin.1 + g.dy),
                    )
                })
                .collect()
        };
        Rc::new(PaintedInline {
            captured: self.clone(),
            box_origin,
            placements: placements.into(),
            transform,
        })
    }
}

type LinePlacement = (Range<usize>, (f32, f32));

#[derive(Clone)]
pub(crate) struct PaintedInline {
    captured: Rc<Captured>,
    /// Paragraph border-box origin in scroll coordinates (`b.text_origin`).
    box_origin: (f32, f32),
    /// Line fragment origins relative to the paragraph's border box.
    placements: Rc<[LinePlacement]>,
    transform: Transform,
}

impl std::fmt::Debug for PaintedInline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PaintedInline")
    }
}

impl PaintedInline {
    pub(crate) fn owner(&self) -> exact_kernel::NodeKey {
        self.captured.layout.owner
    }

    pub(crate) fn run_key(&self, view: ViewId) -> Option<exact_kernel::NodeKey> {
        self.captured.runs.get(&view).map(|run| run.key)
    }

    /// Whether `owner`'s text metrics, border-box size, content placement,
    /// multi-column fragments, flow exclusions, and `view`'s inline box reach
    /// match the layout these fragments were captured from.
    pub(crate) fn matches_layout(
        &self,
        kernel: &Kernel,
        owner: &NodeRef<'_>,
        view: ViewId,
    ) -> bool {
        let c = &self.captured;
        let frags = kernel.fragments(owner.key).unwrap_or(&[]);
        c.layout == BoxBits::of(kernel, owner)
            && frags.len() == c.fragments.len()
            && frags
                .iter()
                .zip(&c.fragments)
                .all(|(a, b)| frag_bits(a) == *b)
            && owner.flow_shapes() == c.flow_shapes.as_slice()
            && c.runs
                .get(&view)
                .zip(kernel.node(view))
                .is_some_and(|(run, node)| run.reach_key == run_reach_key(&node))
            && c.stamp
                .as_ref()
                .zip(owner.paragraph_stamp().as_ref())
                .is_some_and(|(a, b)| a.same_metrics(b))
    }

    pub(crate) fn views(&self) -> impl Iterator<Item = ViewId> + '_ {
        self.captured.runs.keys().copied()
    }

    pub(super) fn translated(&self, dx: f32, dy: f32) -> Rc<Self> {
        Rc::new(Self {
            transform: self.transform.post_translate(dx, dy),
            ..self.clone()
        })
    }

    /// The paragraph's scroll coordinates, before its affine or projective mapping.
    pub(crate) fn local_frame(&self, view: ViewId) -> Option<Rect4> {
        let mut first = None;
        let mut bound: Option<Rect4> = None;
        for (r, _) in self.local_fragments(view) {
            first.get_or_insert(r);
            if r.2 <= 0. || r.3 <= 0. {
                continue;
            }
            bound = Some(match bound {
                None => r,
                Some(a) => {
                    let (x, y) = (a.0.min(r.0), a.1.min(r.1));
                    (
                        x,
                        y,
                        (a.0 + a.2).max(r.0 + r.2) - x,
                        (a.1 + a.3).max(r.1 + r.3) - y,
                    )
                }
            });
        }
        bound.or(first)
    }

    pub(crate) fn local_baseline(&self, view: ViewId) -> Option<(f32, f32)> {
        let run = self.captured.runs.get(&view)?;
        let p = &self.captured.paragraph;
        let (line, rect) = p
            .inline_rects(run.runs.clone(), run.metrics, &run.reach)
            .into_iter()
            .find(|(_, rect)| rect.2 > 0.)?;
        let (_, rel) = self
            .placements
            .iter()
            .find(|(lines, _)| lines.contains(&line))?;
        Some((
            self.box_origin.0 + rel.0 + rect.0,
            self.box_origin.1 + rel.1 + p.baselines()[line],
        ))
    }

    /// Each placed line fragment of `view` in the paragraph's border-box coordinates,
    /// kept paragraph-relative without adding `box_origin` so large scroll positions
    /// never lose `f32` precision before mapping in `f64`.
    pub(crate) fn border_box_fragments(&self, view: ViewId) -> Vec<[f64; 4]> {
        let Some(run) = self.captured.runs.get(&view) else {
            return Vec::new();
        };
        let p = &self.captured.paragraph;
        p.inline_rects(run.runs.clone(), run.metrics, &run.reach)
            .into_iter()
            .filter_map(|(line, rect)| {
                let (_, rel) = self
                    .placements
                    .iter()
                    .find(|(lines, _)| lines.contains(&line))?;
                Some([
                    f64::from(rect.0) + f64::from(rel.0),
                    f64::from(rect.1) + f64::from(rel.1),
                    f64::from(rect.2),
                    f64::from(rect.3),
                ])
            })
            .collect()
    }

    /// Each placed line fragment of `view` in the paragraph's scroll coordinates,
    /// paired with its placed line baseline.
    pub(crate) fn local_fragments(&self, view: ViewId) -> Vec<(Rect4, f32)> {
        let Some(run) = self.captured.runs.get(&view) else {
            return Vec::new();
        };
        let p = &self.captured.paragraph;
        let baselines = p.baselines();
        p.inline_rects(run.runs.clone(), run.metrics, &run.reach)
            .into_iter()
            .filter_map(|(line, rect)| {
                let (_, rel) = self
                    .placements
                    .iter()
                    .find(|(lines, _)| lines.contains(&line))?;
                let (left, top) = (self.box_origin.0 + rel.0, self.box_origin.1 + rel.1);
                Some((
                    (rect.0 + left, rect.1 + top, rect.2, rect.3),
                    top + baselines[line],
                ))
            })
            .collect()
    }
}
