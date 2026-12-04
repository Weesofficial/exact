//! Fast paint path for plain leaf `view` boxes with no children, props,
//! effects, layers, or non-translate motion.
use super::*;

#[cfg(test)]
std::thread_local! {
    /// Test-only switch to force the general walk for leaf parity comparisons.
    pub(crate) static DISABLE_FAST_PATH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The views the fast path painted, so a parity test can show it ran.
    pub(crate) static PAINTED: std::cell::RefCell<Vec<ViewId>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Painter {
    /// Paint a plain leaf `view` directly, bypassing `BoxPaint` capture,
    /// `BoxGeometry`, layer/spatial checks, and child/overlay walks. Returns
    /// `false` if any feature requires the general walk.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_leaf_view(
        &mut self,
        walk: &mut Walk<'_, '_>,
        node: &NodeRef<'_>,
        p: &Presented,
        visible: bool,
        pointer_events: exact_kernel::PointerEvents,
        ts: Transform,
        offset: PaintOffset,
        clip_rect: Option<Rect4>,
    ) -> bool {
        #[cfg(test)]
        if DISABLE_FAST_PATH.with(std::cell::Cell::get) {
            return false;
        }
        if node.node_type != NodeType::View
            || node.child_nodes().len() != 0
            || !node.props.is_empty()
            || walk.hit_space.is_some()
            || walk.scrollbar_cover
            || walk.scene.focus == Some(node.id)
            || self.row_recording()
            || self.recording().is_some()
            || self.split.is_some()
            || !self.overlays.is_empty()
            || !self.placements.is_empty()
            || self.stage.has_replays()
            || self.flatten == Some(node.id)
            || self.feedback.0 == Some(node.id)
            || self.feedback.1 == Some(node.id)
            || self.held_press == Some(node.id)
            || crate::hatches::reader::hosted(node.id).is_some()
            || self.ripples.on(node).is_some()
            // A content owner's background fills its block (`owner_canvas`).
            || walk.scene.kernel.owner_block(node.id).is_some()
        {
            return false;
        }
        // `neutral::row` draws a separator when the parent is a list.
        if node
            .parent
            .and_then(|pid| walk.scene.kernel.node(pid))
            .is_some_and(|parent| {
                parent.node_type == NodeType::List || parent.props.get(PropId::ListStyle).is_some()
            })
        {
            return false;
        }
        if p.opacity != 1.0
            || p.scale != (1.0, 1.0)
            || p.rotate != 0.0
            || p.rotate_axis.is_3d()
            || p.press != 1.0
            || p.press_translate != [0.0; 4]
            || p.press_background != 0.0
            || p.press_color != 0.0
            || p.layout != [0.0; 4]
            || p.lowered != 0
            || p.dark.is_some()
            || !p.colors.is_empty()
            || p.looks != [false, false]
            || p.reach != [0.0; 4]
            || p.extension != [0.0; 4]
            || p.scroll.is_some()
        {
            return false;
        }
        let s = node.style;
        // Require an authored background color so sheet contrast palettes and
        // `stage.bare` never take the fast path.
        if !s.written.has(StyleId::BackgroundColor)
            || s.translate_z != 0.0
            || !s.box_shadow.0.is_empty()
            || !s.backdrop_filter.is_none()
            || !s.filter.is_none()
            || s.mask.has(StyleId::ClipPath)
            || s.mask.has(StyleId::MaskImage)
            || s.mask.has(StyleId::BackgroundImage)
            || s.mask.has(StyleId::OutlineWidth)
            || s.mask.has(StyleId::OutlineStyle)
            || !s.transform.0.is_empty()
            || s.perspective > 0.0
            || s.mask.has(StyleId::CornerShape)
            || s.overflow_x != Overflow::Visible
            || s.overflow_y != Overflow::Visible
            || matches!(
                node.layout_position(),
                exact_kernel::PositionType::Fixed | exact_kernel::PositionType::Sticky
            )
            || s.mask.has(StyleId::ViewTransitionNew)
            || s.background_clip != exact_kernel::BackgroundClip::BorderBox
        {
            return false;
        }
        let Some(bg_val) = s.background_color else {
            return false;
        };
        let bg = rgba(bg_val.resolve(self.dark));
        let widths = s.border_widths();
        let has_border = widths != [0.0; 4];
        // Only one solid colour on every side, which `simple_ring` draws as
        // one ring; `inset` and `outset` shade their sides.
        let border_colors = if has_border {
            if [
                s.border_style_top,
                s.border_style_right,
                s.border_style_bottom,
                s.border_style_left,
            ] != [exact_kernel::BorderStyle::Solid; 4]
            {
                return false;
            }
            let Some(c0) = s.border_color_top else {
                return false;
            };
            if s.border_color_right != Some(c0)
                || s.border_color_bottom != Some(c0)
                || s.border_color_left != Some(c0)
            {
                return false;
            }
            Some([rgba(c0.resolve(self.dark)); 4])
        } else {
            None
        };

        let raw_dims = [
            &s.border_radius_top_left,
            &s.border_radius_top_right,
            &s.border_radius_bottom_right,
            &s.border_radius_bottom_left,
        ];
        if !raw_dims.iter().all(|d| {
            matches!(
                d,
                Dimension::Points(_)
                    | Dimension::Percent(_)
                    | Dimension::Auto
                    | Dimension::Calc(..)
            )
        }) {
            return false;
        }

        let rect = self.node_rect(node, offset, p);
        let (x, y, w, h) = rect;
        let box_ts = if p.moves() {
            let origin = s.transform_origin.resolve(w, h);
            ts.pre_concat(p.transform(rect, origin))
        } else {
            ts
        };
        // Viewport edge bleed (`bleed.rs`) only applies when bands are non-zero
        // and the unrotated box touches or passes a viewport edge.
        if self.bands != [0.0; 4]
            && box_ts.sx == 1.0
            && box_ts.sy == 1.0
            && box_ts.kx == 0.0
            && box_ts.ky == 0.0
        {
            let (vw, vh) = self.viewport;
            let (bx, by) = (x + box_ts.tx, y + box_ts.ty);
            if -by > -0.5 || bx + w - vw > -0.5 || by + h - vh > -0.5 || -bx > -0.5 {
                return false;
            }
        }

        let radii = border::reduced(
            border::resolve_radii(raw_dims.map(Dimension::clone), &border::NO_ENV, w, h),
            w,
            h,
        );
        let outer = Shape {
            rect,
            radii,
            corners: None,
        };
        let styles = [exact_kernel::BorderStyle::Solid; 4];
        let ring = match border_colors {
            Some(colors) => match border::simple_ring(&outer, widths, colors, styles) {
                Some(ring) => Some((ring, colors)),
                None => return false,
            },
            None => None,
        };

        // Sample dynamic clip/filter callbacks last in the same order as the
        // general walk, caching any result on `walk` so fallback never invokes
        // the closures twice.
        let sampled_clip = (walk.scene.clips)(node.id);
        if sampled_clip.is_some() {
            walk.sampled_clip = Some((node.id, sampled_clip));
            return false;
        }
        let sampled_filter = (walk.scene.filters)(node.id);
        if sampled_filter.is_some() {
            walk.sampled_clip = Some((node.id, None));
            walk.sampled_filter = Some((node.id, sampled_filter));
            return false;
        }

        if p.moves() {
            self.damage.unsupported = true;
        }
        walk.boxes.push(PaintedBox {
            baseline: None,
            text_origin: None,
            rounded_border: None,
            shape_clips: Vec::new(),
            id: node.id,
            pointer_hit: pointer_events != exact_kernel::PointerEvents::None && visible,
            visible,
            projective: None,
            affine: Some((box_ts, rect)),
            hit: None,
            unpress: None,
            rect: bbox(box_ts, rect),
            clip: clip_rect,
            scroll: None,
            claim: None,
        });
        #[cfg(test)]
        PAINTED.with(|p| p.borrow_mut().push(node.id));
        if !visible || w <= 0.0 || h <= 0.0 {
            return true;
        }
        // As `BoxPaint::paint` draws them: the background, then the border.
        if bg[3] > 0 {
            self.backend.fill(&outer, bg, box_ts);
        }
        match ring {
            Some(((color, ring), _)) if self.backend.supports_ring() => {
                self.backend.fill_ring(color, &ring, box_ts);
            }
            Some((_, colors)) => {
                for part in border::border_fills_styled(&outer, widths, colors, styles) {
                    self.backend.fill_border(&part, box_ts);
                }
            }
            None => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{DISABLE_FAST_PATH, PAINTED};
    use crate::paint::{PaintedBox, Painter, Presented, Scene};
    use crate::presenter::{PainterChoice, Presenter};
    use exact_kernel::ViewId;
    use std::collections::BTreeMap;

    fn box_summary(
        boxes: &[PaintedBox],
    ) -> Vec<(
        ViewId,
        bool,
        bool,
        (f32, f32, f32, f32),
        Option<(tiny_skia::Transform, (f32, f32, f32, f32))>,
    )> {
        boxes
            .iter()
            .map(|b| (b.id, b.visible, b.pointer_hit, b.rect, b.affine))
            .collect()
    }

    #[test]
    fn leaf_fast_path_matches_general_walk_on_raster_and_recorder() {
        let source = r##"
component App
  view
    view width=200 height=200 position="relative"
      view position="absolute" left=10 top=10 width=40.5 height=40.5 background-color="#336699" border-radius="50%" border-width=2 border-style="solid" border-color="#ffffff"
      view position="absolute" left=70 top=10 width=30 height=30 background-color="#ee4444" translate="0px 0px 12px"
      view position="absolute" left=0 top=0 width=20 height=20 background-color="#445566"
      view position="absolute" left=110.5 top=20 width=50 height=30 background-color="#33669980" border-radius=12 border-width=3 border-style="solid" border-color="#ff000080"
      view position="absolute" left=110 top=60.25 width=50 height=30 box-sizing="border-box" background-color="#336699" border-top-left-radius=8 border-bottom-right-radius=20 border-bottom-left-radius=4 border-style="solid" border-top-width=0 border-right-width=0 border-bottom-width=4 border-left-width=2 border-color="#ffffff"
      list position="absolute" left=10 top=70 width=100 height=60
        view width=100 height=24 background-color="#22aa22"
"##;
        let (p, error) = Presenter::boot_with(
            &crate::test_plan(source),
            (),
            (200., 200.),
            2.,
            std::path::PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        let k = p.host().kernel();
        let root_view = k.roots()[0];
        let kids: Vec<ViewId> = k
            .node(root_view)
            .unwrap()
            .child_nodes()
            .map(|n| n.id)
            .collect();
        let (leaf, filtered_leaf) = (kids[0], kids[2]);
        // The bordered leaves: round, translucent, and one with unequal sides.
        let bordered = [kids[0], kids[3], kids[4]];

        for pixel_grid in [false, true] {
            for translate in [(0.0f32, 0.0f32), (17.25, -4.5)] {
                let presented = |id: ViewId| {
                    if id == leaf {
                        Presented {
                            translate,
                            ..Presented::IDENTITY
                        }
                    } else {
                        Presented::IDENTITY
                    }
                };
                let filters = |id: ViewId| {
                    (id == filtered_leaf).then(|| {
                        exact_motion::FilterValue(vec![exact_motion::FilterStep {
                            kind: exact_motion::FilterKind::Brightness,
                            args: [0.5, 0.0, 0.0],
                            light: exact_motion::Value::scalar(0.0),
                            dark: exact_motion::Value::scalar(0.0),
                            current: 0.0,
                        }])
                    })
                };
                let roots = k.roots();
                let scaled = Default::default();
                let scroll = BTreeMap::new();
                let images = BTreeMap::new();
                let controls = BTreeMap::new();
                let chosen = BTreeMap::new();
                let scene = Scene {
                    kernel: k,
                    roots: &roots,
                    hidden: &|_| false,
                    presented: &presented,
                    scaled_presented: &scaled,
                    paths: &|_| None,
                    filters: &filters,
                    clips: &|_| None,
                    scroll: &scroll,
                    page: (0., 0.),
                    images: &images,
                    focus: None,
                    selection: None,
                    caret_upstream: false,
                    pointer: None,
                    controls: &controls,
                    chosen: &chosen,
                    menu: None,
                };

                // Raster parity (CPU pixels + boxes) with viewport bands active.
                let paint_raster = |disable: bool| {
                    DISABLE_FAST_PATH.with(|c| c.set(disable));
                    let mut painter = Painter::new(
                        p.text().clone(),
                        2.0,
                        Box::new(crate::raster::Raster::new()),
                    );
                    painter.bands = [8.0, 0.0, 0.0, 8.0];
                    if pixel_grid {
                        painter.enable_test_pixel_grid();
                    }
                    let frame = painter.paint(&scene, (200.0, 200.0)).unwrap();
                    DISABLE_FAST_PATH.with(|c| c.set(false));
                    (frame.pixmap.data().to_vec(), box_summary(&frame.boxes))
                };
                let fast_painted = || {
                    let painted = PAINTED.with(|p| std::mem::take(&mut *p.borrow_mut()));
                    bordered.iter().all(|id| painted.contains(id))
                };
                PAINTED.with(|p| p.borrow_mut().clear());
                let (fast_pix, fast_boxes) = paint_raster(false);
                assert!(fast_painted(), "the fast path paints every bordered leaf");
                let (gen_pix, gen_boxes) = paint_raster(true);
                assert_eq!(fast_boxes, gen_boxes, "boxes differ (grid={pixel_grid})");
                assert_eq!(fast_pix, gen_pix, "pixels differ (grid={pixel_grid})");

                // Recorder parity (Android op stream + boxes).
                let paint_recorder = |disable: bool| {
                    DISABLE_FAST_PATH.with(|c| c.set(disable));
                    crate::canvas::FINISHED.with(|f| *f.borrow_mut() = None);
                    let mut painter = Painter::new(
                        p.text().clone(),
                        2.0,
                        Box::new(crate::canvas::Recorder::new()),
                    );
                    painter.bands = [8.0, 0.0, 0.0, 8.0];
                    if pixel_grid {
                        painter.enable_test_pixel_grid();
                    }
                    let frame = painter.paint(&scene, (200.0, 200.0)).unwrap();
                    let ops = crate::canvas::FINISHED
                        .with(|f| f.borrow_mut().take())
                        .unwrap_or_default();
                    DISABLE_FAST_PATH.with(|c| c.set(false));
                    (ops, box_summary(&frame.boxes))
                };
                let (fast_ops, fast_rec_boxes) = paint_recorder(false);
                assert!(fast_painted(), "the fast path records every bordered leaf");
                let (gen_ops, gen_rec_boxes) = paint_recorder(true);
                assert_eq!(fast_rec_boxes, gen_rec_boxes);
                assert_eq!(fast_ops, gen_ops, "canvas ops differ (grid={pixel_grid})");
            }
        }
    }

    #[test]
    fn lowered_recolored_bordered_box_keeps_background_as_first_rrect() {
        let source = r##"
component App
  view
    view testId="box" width=80 height=40 background-color="#336699" border-radius=8 border-width=2 border-style="solid" border-color="#ffffff"
"##;
        let (p, error) = Presenter::boot_with(
            &crate::test_plan(source),
            (),
            (100., 100.),
            1.,
            std::path::PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        let k = p.host().kernel();
        let box_id = k.node_by_key(k.find_by_test_id("box")[0]).unwrap().id;
        let presented = |id: ViewId| {
            if id == box_id {
                Presented {
                    lowered: crate::host::lower::LOWER_COLOR,
                    ..Presented::IDENTITY
                }
            } else {
                Presented::IDENTITY
            }
        };
        let roots = k.roots();
        let scaled = Default::default();
        let scroll = BTreeMap::new();
        let images = BTreeMap::new();
        let controls = BTreeMap::new();
        let chosen = BTreeMap::new();
        let scene = Scene {
            kernel: k,
            roots: &roots,
            hidden: &|_| false,
            presented: &presented,
            scaled_presented: &scaled,
            paths: &|_| None,
            filters: &|_| None,
            clips: &|_| None,
            scroll: &scroll,
            page: (0., 0.),
            images: &images,
            focus: None,
            selection: None,
            caret_upstream: false,
            pointer: None,
            controls: &controls,
            chosen: &chosen,
            menu: None,
        };
        crate::canvas::FINISHED.with(|f| *f.borrow_mut() = None);
        let mut painter = Painter::new(
            p.text().clone(),
            1.0,
            Box::new(crate::canvas::Recorder::new()),
        );
        painter.paint(&scene, (100.0, 100.0)).unwrap();
        let ops = crate::canvas::FINISHED
            .with(|f| f.borrow_mut().take())
            .expect("canvas ops");
        // Find the lowered box's LAYER_SET (op 30) body and verify its first RRECT
        // carries the background color (#336699 -> ARGB 0xff336699), not the border.
        let mut i = 0;
        let mut first_rrect_color = None;
        while i < ops.len() {
            let next = crate::canvas::stream::end(&ops, i).expect("valid op");
            if ops[i] == 30 {
                let body = &ops[i + 3 + 17..next];
                let mut j = 0;
                while j < body.len() {
                    if body[j] == crate::canvas::RRECT {
                        first_rrect_color = Some(body[j + 1]);
                        break;
                    }
                    j = crate::canvas::stream::end(body, j).expect("valid body op");
                }
                break;
            }
            i = next;
        }
        assert_eq!(
            first_rrect_color,
            Some(0xff33_6699),
            "Layers.kt recolors the first RRECT in LAYER_SET as the box background"
        );
    }

    #[test]
    fn leaf_borders_clips_and_lowered_parents_paint_as_the_general_walk() {
        use std::cell::{Cell, RefCell};

        // Keep every leaf prop-less (no `testId`) so each one actually enters
        // `paint_leaf_view` past the `!node.props.is_empty()` guard.
        let source = r##"
component App
  view
    view width=160 height=160 position="relative" background-color="#ffffff"
      view position="absolute" left=4.5 top=4 width=32 height=20 box-sizing="border-box" background-color="#0000ff" border-top-width=0 border-right-width=0 border-bottom-width=0 border-left-width=4 border-style="solid" border-color="#ff0000"
      view position="absolute" left=50 top=4 width=40 height=40 box-sizing="border-box" background-color="#ffffff" border-width=4 border-style="inset" border-color="#808080"
      view position="absolute" left=100 top=4 width=40 height=40 background-color="#00aa00"
      view position="absolute" left=8 top=60 width=40 height=40 padding=20 background-clip="content-box"
        view position="absolute" left=0 top=0 width=16 height=16 background-color="#336699" border-width=8 border-style="solid" border-color="#ff0000"
      view position="absolute" left=60 top=60 width=40 height=40 clip-path="polygon(0 0, 40px 0, 0 40px)"
        view position="absolute" left=0 top=0 width=40 height=40 box-sizing="border-box" background-color="#0000ff" border-width=4 border-style="solid" border-color="#ff0000"
"##;
        let (p, error) = Presenter::boot_with(
            &crate::test_plan(source),
            (),
            (160., 160.),
            1.,
            std::path::PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        let k = p.host().kernel();
        let root_view = k.roots()[0];
        let mut kids = k.node(root_view).unwrap().child_nodes();
        let one_side_leaf = kids.next().unwrap();
        let inset_leaf = kids.next().unwrap();
        let clipped_leaf = kids.next().unwrap();
        let recolor_parent = kids.next().unwrap();
        let recolor_child = recolor_parent.child_nodes().next().unwrap();
        let triangle_parent = kids.next().unwrap();
        let triangle_leaf = triangle_parent.child_nodes().next().unwrap();
        assert!(one_side_leaf.props.is_empty());
        assert_eq!(one_side_leaf.style.border_widths(), [0.0, 0.0, 0.0, 4.0]);
        assert!(inset_leaf.props.is_empty());
        assert!(clipped_leaf.props.is_empty());
        assert!(recolor_child.props.is_empty());
        assert!(triangle_leaf.props.is_empty());

        let roots = k.roots();
        let scaled = Default::default();
        let scroll = BTreeMap::new();
        let images = BTreeMap::new();
        let controls = BTreeMap::new();
        let chosen = BTreeMap::new();
        let clip_calls = Cell::new(0usize);
        let one_shot_clip = RefCell::new(exact_kernel::clip::ClipPath::parse(
            "inset(0px 32px 32px 0px)",
        ));
        assert!(one_shot_clip.borrow().is_some());
        let clips = |id: ViewId| {
            if id == clipped_leaf.id {
                clip_calls.set(clip_calls.get() + 1);
                return one_shot_clip
                    .borrow_mut()
                    .take()
                    .map(|c| c.resolved(40.0, 40.0).into_owned());
            }
            None
        };
        let scene = Scene {
            kernel: k,
            roots: &roots,
            hidden: &|_| false,
            presented: &|_| Presented::IDENTITY,
            scaled_presented: &scaled,
            paths: &|_| None,
            filters: &|_| None,
            clips: &clips,
            scroll: &scroll,
            page: (0., 0.),
            images: &images,
            focus: None,
            selection: None,
            caret_upstream: false,
            pointer: None,
            controls: &controls,
            chosen: &chosen,
            menu: None,
        };
        let mut painter = Painter::new(
            p.text().clone(),
            1.0,
            Box::new(crate::raster::Raster::transparent()),
        );
        let frame = painter.paint(&scene, (160.0, 160.0)).unwrap();
        let pixmap = &frame.pixmap;
        let px = |x: u32, y: u32| {
            let c = pixmap.pixel(x, y).unwrap();
            (c.red(), c.green(), c.blue(), c.alpha())
        };

        // 1. One-sided border at x=4.5: unbordered right edge (36, 14) must have no red bleed.
        let right_edge = px(36, 14);
        assert_eq!(
            right_edge.0, right_edge.1,
            "unbordered right edge must blend blue over white without red border bleed: {right_edge:?}"
        );
        assert!(
            right_edge.0 > 100 && right_edge.0 < 155 && right_edge.2 == 255,
            "expected half-covered blue over white at (36, 14), got {right_edge:?}"
        );

        // 2. Prop-less `inset` border leaf keeps dark top-left / light bottom-right shading.
        let inset_top = px(70, 5);
        let inset_bottom = px(70, 42);
        assert!(
            inset_top.0 < 0x60 && inset_bottom.0 > 0xa0 && inset_bottom.0 < 0xf0,
            "inset border must shade top dark ({inset_top:?}) and bottom light grey ({inset_bottom:?})"
        );

        // 3. One-shot clip callback on prop-less leaf is invoked once and still clips output.
        assert_eq!(clip_calls.get(), 1);
        assert_eq!(px(102, 6), (0, 0xaa, 0, 255));
        assert_eq!(
            px(130, 30),
            (255, 255, 255, 255),
            "area outside 8x8 clip must remain white"
        );

        // 4. Diagonal clip-path ancestor over a 4-sided bordered leaf must not
        // bleed border color into the antialiased clip edge (fast path or general walk).
        let tri_diag = px(60 + 19, 60 + 20);
        assert_eq!(
            tri_diag.0, tri_diag.1,
            "diagonal clip edge must blend blue over white without red border bleed: {tri_diag:?}"
        );
        assert!(
            tri_diag.2 > tri_diag.0,
            "expected blue blend at diagonal clip edge: {tri_diag:?}"
        );
        DISABLE_FAST_PATH.with(|c| c.set(true));
        let general_frame = painter.paint(&scene, (160.0, 160.0)).unwrap();
        DISABLE_FAST_PATH.with(|c| c.set(false));
        let gen_tri = general_frame.pixmap.pixel(60 + 19, 60 + 20).unwrap();
        assert_eq!(
            (
                gen_tri.red(),
                gen_tri.green(),
                gen_tri.blue(),
                gen_tri.alpha()
            ),
            tri_diag,
            "general walk and fast path must agree on clipped bordered leaf"
        );

        // 5. Inside a parent LOWER_COLOR layer whose own background has zero area,
        // a prop-less bordered child keeps background-first RRECT order.
        let parent_id = recolor_parent.id;
        let presented = |id: ViewId| {
            if id == parent_id {
                Presented {
                    lowered: crate::host::lower::LOWER_COLOR,
                    ..Presented::IDENTITY
                }
            } else {
                Presented::IDENTITY
            }
        };
        let scene = Scene {
            kernel: k,
            roots: &roots,
            hidden: &|_| false,
            presented: &presented,
            scaled_presented: &scaled,
            paths: &|_| None,
            filters: &|_| None,
            clips: &|_| None,
            scroll: &scroll,
            page: (0., 0.),
            images: &images,
            focus: None,
            selection: None,
            caret_upstream: false,
            pointer: None,
            controls: &controls,
            chosen: &chosen,
            menu: None,
        };
        crate::canvas::FINISHED.with(|f| *f.borrow_mut() = None);
        let mut painter = Painter::new(
            p.text().clone(),
            1.0,
            Box::new(crate::canvas::Recorder::new()),
        );
        painter.paint(&scene, (160.0, 160.0)).unwrap();
        let ops = crate::canvas::FINISHED
            .with(|f| f.borrow_mut().take())
            .expect("canvas ops");
        let mut i = 0;
        let mut first_rrect_color = None;
        while i < ops.len() {
            let next = crate::canvas::stream::end(&ops, i).expect("valid op");
            if ops[i] == 30 {
                let body = &ops[i + 3 + 17..next];
                let mut j = 0;
                while j < body.len() {
                    if body[j] == crate::canvas::RRECT {
                        first_rrect_color = Some(body[j + 1]);
                        break;
                    }
                    j = crate::canvas::stream::end(body, j).expect("valid body op");
                }
                break;
            }
            i = next;
        }
        assert_eq!(
            first_rrect_color,
            Some(0xff33_6699),
            "child inside parent LOWER_COLOR layer must not emit border-first RRECT"
        );
    }

    #[test]
    fn retained_tape_recording_keeps_background_first_rrect_order() {
        use crate::paint::backend::Backend;

        let tape_source = r##"
component App
  view
    view width=40 height=40 box-sizing="border-box" background-color="#336699" border-width=4 border-style="solid" border-color="#ff0000"
"##;
        let (tp, terror) = Presenter::boot_with(
            &crate::test_plan(tape_source),
            (),
            (40., 40.),
            1.,
            std::path::PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(terror.is_none(), "{terror:?}");
        let tk = tp.host().kernel();
        let troots = tk.roots();
        let scaled = Default::default();
        let scroll = BTreeMap::new();
        let images = BTreeMap::new();
        let controls = BTreeMap::new();
        let chosen = BTreeMap::new();
        let tscene = Scene {
            kernel: tk,
            roots: &troots,
            hidden: &|_| false,
            presented: &|_| Presented::IDENTITY,
            scaled_presented: &scaled,
            paths: &|_| None,
            filters: &|_| None,
            clips: &|_| None,
            scroll: &scroll,
            page: (0., 0.),
            images: &images,
            focus: None,
            selection: None,
            caret_upstream: false,
            pointer: None,
            controls: &controls,
            chosen: &chosen,
            menu: None,
        };
        let mut tpainter = Painter::new(
            tp.text().clone(),
            1.0,
            Box::new(crate::raster::Raster::transparent()),
        );
        let tape = tpainter.record_layer(|painter| {
            let _ = painter.paint(&tscene, (40.0, 40.0));
        });
        crate::canvas::FINISHED.with(|f| *f.borrow_mut() = None);
        let mut rec = crate::canvas::Recorder::new();
        let text_engine = tp.text().clone();
        rec.begin(40.0, 40.0, 1.0);
        tape.replay(
            &mut rec,
            &mut text_engine.borrow_mut(),
            super::Transform::identity(),
        );
        let _ = rec.finish();
        let tape_ops = crate::canvas::FINISHED
            .with(|f| f.borrow_mut().take())
            .expect("replayed tape ops");
        let mut ti = 0;
        let mut tape_first_rrect = None;
        while ti < tape_ops.len() {
            if tape_ops[ti] == crate::canvas::RRECT {
                tape_first_rrect = Some(tape_ops[ti + 1]);
                break;
            }
            ti = crate::canvas::stream::end(&tape_ops, ti).expect("valid tape op");
        }
        assert_eq!(
            tape_first_rrect,
            Some(0xff33_6699),
            "retained Tape recording must keep background-first RRECT order for later recolor replay"
        );
    }

    /// Under the owner layout a content owner paints its background across its
    /// whole block (LLP 1123 D3), which only the general walk does.
    #[test]
    fn leaf_content_owner_keeps_its_canvas() {
        let source = r##"
component App
  view
    view width=120 height=120
      view width=60 height=60 background-color="#0000ff" border-radius=20
"##;
        let (mut p, error) = Presenter::boot_with(
            &crate::test_plan(source),
            (),
            (120., 120.),
            1.,
            std::path::PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        let root_view = p.host().kernel().roots()[0];
        let owner = p
            .host()
            .kernel()
            .node(root_view)
            .unwrap()
            .child_nodes()
            .next()
            .unwrap()
            .id;
        let kernel = p.host.runner_mut().kernel_mut();
        kernel.set_owner_layout(true);
        let axis = exact_kernel::BlockAxis::Is(100.0);
        let block = exact_kernel::HostBlock {
            tactic: Default::default(),
            width: axis,
            height: axis,
        };
        kernel.set_host_block(owner, Some(block)).unwrap();
        kernel
            .compute_layout(root_view, exact_kernel::Offer::definite(120.0, 120.0))
            .unwrap();
        let k = p.host().kernel();
        assert!(k.owner_block(owner).is_some());
        let roots = k.roots();
        let scaled = Default::default();
        let scroll = BTreeMap::new();
        let images = BTreeMap::new();
        let controls = BTreeMap::new();
        let chosen = BTreeMap::new();
        let scene = Scene {
            kernel: k,
            roots: &roots,
            hidden: &|_| false,
            presented: &|_| Presented::IDENTITY,
            scaled_presented: &scaled,
            paths: &|_| None,
            filters: &|_| None,
            clips: &|_| None,
            scroll: &scroll,
            page: (0., 0.),
            images: &images,
            focus: None,
            selection: None,
            caret_upstream: false,
            pointer: None,
            controls: &controls,
            chosen: &chosen,
            menu: None,
        };
        let paint = |disable: bool| {
            DISABLE_FAST_PATH.with(|c| c.set(disable));
            let mut painter = Painter::new(
                p.text().clone(),
                1.0,
                Box::new(crate::raster::Raster::new()),
            );
            let frame = painter.paint(&scene, (120.0, 120.0)).unwrap();
            DISABLE_FAST_PATH.with(|c| c.set(false));
            frame.pixmap.data().to_vec()
        };
        let general = paint(true);
        // The block's corner, outside the view's radius, takes its colour.
        let corner = &general[..4];
        assert_eq!(
            corner,
            [0, 0, 255, 255],
            "the canvas fills the block's corner"
        );
        assert!(
            paint(false) == general,
            "the fast path paints as the general walk"
        );
    }

    /// A fractional `overflow: hidden` edge masks with partial coverage, so a
    /// bordered box under it must not show its border colour along that edge.
    #[test]
    fn bordered_leaf_under_a_fractional_clip_shows_no_border_colour_inside() {
        let source = r##"
component App
  view
    view width=60 height=60 background-color="#ffffff"
      view width=20.5 height=60 overflow="hidden"
        view width=40 height=40 box-sizing="border-box" background-color="#0000ff" border-width=4 border-style="solid" border-color="#ff0000"
"##;
        let (p, error) = Presenter::boot_with(
            &crate::test_plan(source),
            (),
            (60., 60.),
            1.,
            std::path::PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        let k = p.host().kernel();
        let roots = k.roots();
        let scaled = Default::default();
        let scroll = BTreeMap::new();
        let images = BTreeMap::new();
        let controls = BTreeMap::new();
        let chosen = BTreeMap::new();
        let scene = Scene {
            kernel: k,
            roots: &roots,
            hidden: &|_| false,
            presented: &|_| Presented::IDENTITY,
            scaled_presented: &scaled,
            paths: &|_| None,
            filters: &|_| None,
            clips: &|_| None,
            scroll: &scroll,
            page: (0., 0.),
            images: &images,
            focus: None,
            selection: None,
            caret_upstream: false,
            pointer: None,
            controls: &controls,
            chosen: &chosen,
            menu: None,
        };
        for disable in [false, true] {
            DISABLE_FAST_PATH.with(|c| c.set(disable));
            let mut painter = Painter::new(
                p.text().clone(),
                1.0,
                Box::new(crate::raster::Raster::new()),
            );
            let frame = painter.paint(&scene, (60.0, 60.0)).unwrap();
            DISABLE_FAST_PATH.with(|c| c.set(false));
            let c = frame.pixmap.pixel(20, 20).unwrap();
            let (r, g, b) = (c.red(), c.green(), c.blue());
            // Half blue over white, as the background alone gives.
            assert!(
                r == g && b == 255 && (120..=135).contains(&r),
                "(20, 20) is ({r}, {g}, {b}) (fast path off: {disable})"
            );
        }
    }
}
