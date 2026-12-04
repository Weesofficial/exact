//! Host measurements enter layout without changing authored rows.

use super::Kernel;
use crate::arena::NodeArena;
use crate::error::{KernelError, LayoutError};
use crate::generated::PropId;
use crate::id::ViewId;
use crate::NodeType;
use taffy::prelude::length;

impl Kernel {
    pub(crate) fn replace_bar_symbols(&mut self, mut wanted: Vec<(u32, f32)>) {
        wanted.sort_by_key(|(slot, _)| *slot);
        if wanted == self.arena.bar_symbols {
            return;
        }
        let old = std::mem::replace(&mut self.arena.bar_symbols, wanted);
        let mut changed: Vec<_> = old
            .iter()
            .chain(&self.arena.bar_symbols)
            .filter(|(slot, _)| {
                old.iter().find(|(s, _)| s == slot).map(|(_, n)| n)
                    != self
                        .arena
                        .bar_symbols
                        .iter()
                        .find(|(s, _)| s == slot)
                        .map(|(_, n)| n)
            })
            .map(|(slot, _)| *slot)
            .collect();
        changed.sort_unstable();
        changed.dedup();
        for slot in changed {
            if self.arena.is_live(slot) {
                self.intrinsic_changed(slot);
            }
        }
    }

    /// Host intrinsic size (`None` to forget it). Replaced elements keep
    /// their natural ratio; a projected tablist or radio group (a segmented
    /// control, LLP 1116.004 D5.2) uses the height as its automatic
    /// minimum (LLP 1059); a form control takes it as its size, with no ratio
    /// (LLP 1069.001 D3), as does a native module (LLP 1024 D4). A column header
    /// takes its native header cell’s dimensions as its automatic minimum.
    /// Returns whether the next layout owes the report anything: not for a
    /// size the view has already, nor for a symbol the kernel measures itself.
    pub fn set_intrinsic_size(
        &mut self,
        view: ViewId,
        size: Option<(f32, f32)>,
    ) -> Result<bool, KernelError> {
        let slot = self
            .arena
            .slot_of(view)
            .ok_or(LayoutError::UnknownView(view))?;
        if crate::segmented::native_group(&self.arena, slot) {
            return self.report_segments(slot, size);
        }
        if self.arena.intrinsic(slot) == size {
            // The same size again, perhaps now as another kind: withdrawn from
            // the kind it was reported as, and reported as the kind it is now.
            if let Some(size) = size {
                let now = crate::control::mark_key(&self.arena, slot);
                if self.arena.mark_reports.get(&slot).copied() != now {
                    self.mark_withdrawn(slot);
                    self.note_mark_report(slot, Some(size));
                    if now.is_some() {
                        self.mark_reported(slot, size);
                    }
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let tablist = matches!(
            self.arena
                .props(slot)
                .get(PropId::AccessibilityRole)
                .and_then(|v| v.as_str()),
            Some("tablist" | "radiogroup")
        );
        let clearing_projection = size.is_none() && self.arena.intrinsic(slot).is_some();
        let control = matches!(
            self.arena.node_type(slot),
            crate::NodeType::Control | crate::NodeType::NativeView
        );
        if !self.arena.node_type(slot).is_replaced()
            && !control
            && !tablist
            && !clearing_projection
            && !crate::style::table::column_header(&self.arena, slot)
        {
            return Err(LayoutError::NotAnImage(view).into());
        }
        if let Some((w, h)) = size {
            if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
                return Err(LayoutError::InvalidIntrinsicSize(view).into());
            }
        }
        if self.measures_symbol(slot) {
            return Ok(false);
        }
        if size.is_none() {
            self.mark_withdrawn(slot);
        }
        self.note_mark_report(slot, size);
        if size.is_some_and(|size| self.mark_reported(slot, size)) {
            self.arena.set_intrinsic(slot, size);
            return Ok(false);
        }
        self.arena.set_intrinsic(slot, size);
        self.intrinsic_changed(slot);
        Ok(true)
    }

    /// A host reported `size` for `slot`. A mark with no size of its own yet
    /// that already shows its kind's last report keeps its layout. Otherwise
    /// the report is its kind's, and every mark still showing the kind's
    /// last one is laid out again with it. Whether `slot`'s layout stands.
    pub(crate) fn mark_reported(&mut self, slot: u32, size: (f32, f32)) -> bool {
        let Some(key) = crate::control::mark_key(&self.arena, slot) else {
            return false;
        };
        let shown = crate::control::shared_size(&self.arena, slot);
        if self.arena.intrinsic(slot).is_none() && shown == Some(size) {
            return true;
        }
        if shown == Some(size) {
            return false;
        }
        self.arena.mark_sizes.retain(|(k, _)| *k != key);
        self.arena.mark_sizes.push((key, size));
        let reading: Vec<u32> = (self.arena.iter_live())
            .filter(|&s| {
                s != slot
                    && self.arena.intrinsic(s).is_none()
                    && crate::control::mark_key(&self.arena, s) == Some(key)
            })
            .collect();
        for s in reading {
            self.intrinsic_changed(s);
        }
        false
    }

    /// The key a mark's report is made under, kept while it stands; none for
    /// a withdrawn report or one of a node that is no mark.
    fn note_mark_report(&mut self, slot: u32, size: Option<(f32, f32)>) {
        // (the key only for a report: a host's repeated withdrawals resolve no font size)
        match size.and_then(|_| crate::control::mark_key(&self.arena, slot)) {
            Some(key) => self.arena.mark_reports.insert(slot, key),
            None => self.arena.mark_reports.remove(&slot),
        };
    }

    /// A host withdrew `slot`'s report. When that report is the size its kind's
    /// marks share and no other mark of the kind still reports it, the host
    /// sizes them no more (Linux's Material and neutral looks leave a checkbox
    /// to the kernel, after a report it took back): the shared size goes with
    /// it, and the marks still reading it are laid out again at the kind's own.
    fn mark_withdrawn(&mut self, slot: u32) {
        // Judged by the key its report was made under (a switch that became a
        // checkbox withdraws a switch's report), not by what the node is now.
        let Some(&key) = self.arena.mark_reports.get(&slot) else {
            return;
        };
        let own = self.arena.intrinsic(slot);
        let shared = (self.arena.mark_sizes.iter())
            .find(|(k, _)| *k == key)
            .map(|&(_, size)| size);
        if own.is_none() || shared != own {
            return;
        }
        // Another mark's report under that key, of that size, still holds it
        // for the marks with none (two equal reports).
        let held = (self.arena.mark_reports.iter())
            .any(|(&s, &k)| s != slot && k == key && self.arena.intrinsic(s) == own);
        if held {
            return;
        }
        self.arena.mark_sizes.retain(|(k, _)| *k != key);
        let reading: Vec<u32> = (self.arena.iter_live())
            .filter(|&s| {
                s != slot
                    && self.arena.intrinsic(s).is_none()
                    && crate::control::mark_key(&self.arena, s) == Some(key)
            })
            .collect();
        for s in reading {
            self.intrinsic_changed(s);
        }
    }

    /// `slot`'s natural size changed: lay it out again.
    pub(crate) fn intrinsic_changed(&mut self, slot: u32) {
        // A native face's image has no layout node; its button owns measurement.
        let button = self
            .arena
            .parent(slot)
            .filter(|&p| self.arena.is_native_button(p))
            .and_then(|p| self.arena.taffy(p));
        if let (Some(button), Some(layout)) = (button, self.layout.as_deref_mut()) {
            layout.mark_dirty(button);
        }
        if let Some(r) = &mut self.region {
            r.intrinsic(slot);
        }
        if let (Some(node), Some(layout)) = (self.arena.taffy(slot), self.layout.as_deref_mut()) {
            layout.restyle(&self.arena, slot, node);
            layout.mark_dirty(node);
        }
        self.inline_image_resized(slot);
    }

    /// An image in a paragraph's text took a new natural size, or a size
    /// the environment resolves: its box is the paragraph's measurement
    /// (LLP 1011.002).
    pub(super) fn inline_image_resized(&mut self, slot: u32) {
        if !self.arena.is_inline_image(slot) {
            return;
        }
        let owner = self.arena.measure_owner(slot);
        self.inline_image_paragraphs.push(self.arena.key(owner));
        self.remeasure_paragraph(owner);
    }

    /// The paragraph `slot` is in measures differently: a new metric
    /// revision, so no answer held for the old one stands.
    pub(super) fn remeasure_paragraph(&mut self, slot: u32) {
        let owner = self.arena.measure_owner(slot);
        self.arena.revise_text(owner, true);
        self.arena
            .flags_mut(owner)
            .insert(crate::NodeFlags::TEXT_DIRTY);
        if let (Some(node), Some(layout)) = (self.arena.taffy(owner), self.layout.as_deref_mut()) {
            layout.mark_dirty(node);
        }
    }

    /// Paragraphs whose inline-image reservations changed since the last call
    /// (lazy symbol measurement, viewport-relative sizes/margins, or intrinsic
    /// updates). A host re-emits them after layout even when frames stay stable.
    pub fn take_inline_image_paragraphs(&mut self) -> Vec<ViewId> {
        let mut out = Vec::new();
        for key in std::mem::take(&mut self.inline_image_paragraphs) {
            let Some(slot) = self.arena.resolve(key) else {
                continue;
            };
            let id = self.arena.local_id(slot);
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// Whether a symbol's natural size is the one the kernel measured: for
    /// its role and font, under the traits its measurer measures under now.
    /// A host's report for it is not its size.
    pub(super) fn measures_symbol(&self, slot: u32) -> bool {
        self.arena.measured_symbols.contains(slot)
            && self.symbol_revision == Some(self.measurer.measure_revision())
    }

    /// Decide each group whose inputs changed (`NodeArena::apple_group`), before the layout that places it, and
    /// ask the measurer about each segmented control the decision describes: on iOS and tvOS one height at its
    /// control size whatever its segments, which its host measured for the session's traits; on the Mac its
    /// segments, which AppKit's control is as wide as. A new measuring revision measures every group again. A
    /// group the decision does not describe is the size its host reports: a tab bar, as it takes the bottom
    /// safe area where it sits there, and on the Mac a segment whose words or picture only the drawn control
    /// has.
    pub(crate) fn measure_segments(&mut self) {
        use crate::style::metrics::{self, Column};
        if !matches!(metrics::column(), Column::Ios | Column::Mac) {
            return;
        }
        let revision = self.measurer.measure_revision();
        if self.segments_revision != Some(revision) {
            self.segments_revision = Some(revision);
            let groups = self.arena.segment_groups.clone();
            for slot in groups.iter() {
                self.arena.segments_dirty.insert(slot);
            }
        }
        if self.arena.segments_dirty.is_empty() {
            return;
        }
        let dirty: Vec<u32> = self.arena.segments_dirty.iter().collect();
        self.arena.segments_dirty.clear();
        for slot in dirty {
            if !self.arena.is_live(slot) {
                continue;
            }
            let group = crate::segmented::native_group(&self.arena, slot)
                .then(|| self.arena.apple_group(slot))
                .flatten();
            let before = self.arena.segment_size(slot);
            let request = group.as_ref().and_then(|g| g.request.clone());
            if self.arena.apple_groups.get(&slot) != group.as_ref() {
                self.arena.apple_changed.insert(slot);
                // A report is of the kind of control its host drew
                if self.arena.apple_groups.get(&slot).map(|g| g.kind)
                    != group.as_ref().map(|g| g.kind)
                {
                    self.arena.segment_reports.remove(&slot);
                }
                match group {
                    Some(group) => drop(self.arena.apple_groups.insert(slot, group)),
                    None => drop(self.arena.apple_groups.remove(&slot)),
                }
            }
            match request {
                Some(request) => {
                    let known = self.arena.segment_measures.get(&slot);
                    if !known.is_some_and(|k| k.revision == revision && k.request == request) {
                        let size = (self.measurer.segmented_size(&request)).filter(|(w, h)| {
                            w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0
                        });
                        let measure = crate::segmented::SegmentMeasure {
                            request,
                            revision,
                            size,
                        };
                        self.arena.segment_measures.insert(slot, measure);
                    }
                }
                None => drop(self.arena.segment_measures.remove(&slot)),
            }
            if self.arena.segment_size(slot) != before {
                self.intrinsic_changed(slot);
            }
        }
    }

    /// The groups whose decision changed since this was last asked
    /// (`measure_segments`), each with what its Apple host draws for it, or
    /// `None` for its members as authored. The host reads it with each
    /// batch, and draws exactly that.
    pub fn take_apple_groups(&mut self) -> Vec<(ViewId, Option<crate::segmented::AppleDraw>)> {
        if self.arena.apple_changed.is_empty() {
            return Vec::new();
        }
        let changed: Vec<u32> = self.arena.apple_changed.iter().collect();
        self.arena.apple_changed.clear();
        let arena = &self.arena;
        let mut said: Vec<_> = (changed.into_iter())
            .filter(|&slot| arena.is_live(slot))
            .map(|slot| {
                let draw = (arena.apple_groups.get(&slot)).map(|g| crate::segmented::AppleDraw {
                    kind: g.kind,
                    members: g.members.iter().map(|&m| arena.local_id(m)).collect(),
                    reports: g.request.is_none(),
                });
                (arena.local_id(slot), draw)
            })
            .collect();
        said.sort_unstable_by_key(|(id, _)| *id);
        said
    }

    /// A host's report of the segmented control it draws for `slot`, a
    /// tablist or radio group (`None`: it draws none): the least the group's
    /// content box can be, which may be none (`segmented::apply_size`). It
    /// stands from then on. Whether the next layout owes it anything:
    /// nothing for the size the group has already, the kernel's measurement
    /// included, nor for a group under a box its host replaced, which takes
    /// no space.
    fn report_segments(
        &mut self,
        slot: u32,
        size: Option<(f32, f32)>,
    ) -> Result<bool, KernelError> {
        if let Some((w, h)) = size {
            if !(w.is_finite() && h.is_finite() && w >= 0.0 && h >= 0.0) {
                return Err(LayoutError::InvalidIntrinsicSize(self.arena.local_id(slot)).into());
            }
        }
        // A host reports only the size layout cannot know: a tab bar's, a segment's only the drawn control has, and
        // a control a hatch's look sizes. It stands while the kernel draws the group as that kind of control.
        let decided = self.arena.apple_groups.contains_key(&slot);
        let before = self.arena.segment_size(slot);
        match size {
            Some(size) if decided => drop(self.arena.segment_reports.insert(slot, size)),
            _ => drop(self.arena.segment_reports.remove(&slot)),
        }
        if self.arena.segment_size(slot) == before {
            return Ok(false);
        }
        self.intrinsic_changed(slot);
        Ok(!super::block::replaced_over(&self.arena, slot))
    }

    /// Mark `views` as handling a press, as their plan sites do, which never
    /// change: an Apple host draws only those as a segmented control's
    /// segments (`NodeArena::apple_group`). A view it does not hold is
    /// passed over.
    pub fn set_presses(&mut self, views: &[ViewId]) {
        for &view in views {
            if let Some(slot) = self.arena.slot_of(view) {
                self.arena.presses.insert(slot);
                // Its group, whose members are the buttons that handle a press, is decided again
                if let Some(group) = self.arena.parent(slot) {
                    self.arena.segments_dirty.insert(group);
                }
            }
        }
    }

    /// Whether the next layout would size a symbol first (`measure_symbols`
    /// with `laid_out_only`): a new measurer or traits, or one owed outside
    /// a box a host replaced.
    pub(crate) fn symbols_pending(&self) -> bool {
        Some(self.measurer.measure_revision()) != self.symbol_revision
            || (self.arena.symbols_owed.iter())
                .any(|slot| !super::block::replaced_over(&self.arena, slot))
    }

    /// Measure the symbols owed a measurement. A template uses its viewBox at
    /// the computed font size. A system symbol's natural size
    /// depends only on its role, its font and the traits its host measures
    /// under, so the kernel asks the host's measurer for it before laying out
    /// rather than wait for a view to report it: the first layout has its box
    /// and its ratio. A host's report does not replace a measured size while
    /// those inputs stand. A symbol the measurer cannot size has the size its
    /// host reports. With `laid_out_only`, a symbol in a box covered whole
    /// (`display: none`: a closed popover or dialog, LLP 1021 §5) stays owed
    /// until a layout places it, so one a UIKit menu shows is never measured.
    pub(crate) fn measure_symbols(&mut self, laid_out_only: bool) {
        // Ask about every symbol again, one the measurer declined too, under a new measurer or new traits (a content size, a scale)
        let revision = Some(self.measurer.measure_revision());
        if revision != self.symbol_revision {
            self.symbol_revision = revision;
            self.arena.measured_symbols.clear();
            let symbols: Vec<u32> = (self.arena.iter_live())
                .filter(|&slot| crate::replaced::symbol_role(&self.arena, slot).is_some())
                .collect();
            for slot in symbols {
                self.arena.symbols_owed.insert(slot);
            }
        }
        if self.arena.symbols_owed.is_empty() {
            return;
        }
        let owed: Vec<u32> = self.arena.symbols_owed.iter().collect();
        for slot in owed {
            if laid_out_only && super::block::replaced_over(&self.arena, slot) {
                continue;
            }
            self.arena.symbols_owed.remove(slot);
            let measured = crate::replaced::template_size(&self.arena, slot)
                .or_else(|| {
                    crate::replaced::symbol_role(&self.arena, slot).and_then(|role| {
                        let font = self.arena.computed_style(slot, crate::StyleMask::TEXT);
                        self.measurer.symbol_size(&crate::SymbolRequest {
                            role,
                            font_size: font.font_size,
                            font_weight: font.font_weight,
                        })
                    })
                })
                .filter(|(w, h)| w.is_finite() && h.is_finite() && *w >= 0.0 && *h >= 0.0);
            let Some(size) = measured else {
                // The host's report stands, and the style already has its ratio; a region relays the change
                if let Some(r) = &mut self.region {
                    r.intrinsic(slot);
                }
                continue;
            };
            self.arena.measured_symbols.insert(slot);
            if self.arena.intrinsic(slot) == Some(size) {
                continue;
            }
            self.arena.set_intrinsic(slot, Some(size));
            if let Some(r) = &mut self.region {
                r.intrinsic(slot);
            }
            if let (Some(node), Some(layout)) = (self.arena.taffy(slot), self.layout.as_deref_mut())
            {
                layout.restyle(&self.arena, slot, node);
                layout.mark_dirty(node);
            }
            self.inline_image_resized(slot);
        }
    }
}

/// A projected tablist's or radio group's box. A native tab bar fills the
/// tablist's box, a segmented control its content box. Its measured height
/// supplies the automatic minimum, so even a short authored row reserves the
/// control. Its width is the narrowest the control can be, the automatic
/// minimum width in place of the hidden tabs' own (LLP 1116.004 D2): UIKit's
/// fits its segments to any box, so a grouped row's tablist shrinks to the
/// row; AppKit's keeps its natural width. An explicit CSS min-height or
/// min-width still owns that constraint; no natural ratio or preferred width
/// is inferred from this container measurement. A radio group is never a
/// tab bar but always the segmented control (LLP 1116.004 D5.2), whose height
/// is its own: its automatic height is the measured one, so the hidden
/// radios, whose text follows Dynamic Type where the control's does not, no
/// longer make it taller (LLP 1116.019 D1).
pub(crate) fn apply_projection(arena: &NodeArena, slot: u32, s: &mut taffy::style::Style) {
    if arena.node_type(slot).is_replaced()
        || matches!(
            arena.node_type(slot),
            NodeType::Control | NodeType::NativeView
        )
    {
        return;
    }
    // A group an Apple host draws as its segmented control has its size last (`segmented::apply_size`)
    if crate::segmented::native_group(arena, slot) {
        return;
    }
    let Some((width, height)) = arena.intrinsic(slot) else {
        return;
    };
    if s.min_size.height.is_auto() {
        s.min_size.height = length(height);
    }
    let radios = arena
        .props(slot)
        .get(PropId::AccessibilityRole)
        .and_then(|v| v.as_str())
        == Some("radiogroup");
    if radios && s.size.height.is_auto() {
        s.size.height = length(height);
    }
    if s.min_size.width.is_auto() {
        s.min_size.width = length(width);
    }
}

#[cfg(test)]
mod image_intrinsic_tests {
    use super::super::owner::tests::{children, create, style as set_style};
    use crate::id::Offer;
    use crate::{Kernel, NodeType, Op, StyleId};

    #[test]
    fn clipped_flex_image_recomputes_its_automatic_minimum_after_decode() {
        use StyleId::*;
        let mut ops = create([1, 2]);
        ops.extend([
            Op::CreateView {
                id: 3,
                node_type: NodeType::Image,
            },
            set_style(1, &[(Display, "flex"), (Width, "100")]),
            set_style(2, &[(Width, "70"), (FlexShrink, "0")]),
            set_style(
                3,
                &[
                    (Width, "80"),
                    (Height, "40"),
                    (OverflowX, "clip"),
                    (OverflowY, "clip"),
                ],
            ),
            children(1, &[2, 3]),
            Op::AttachRoot { id: 1 },
        ]);
        assert_image_width_after_decode(&ops, 3, 100.0, "clipped image");
    }

    #[test]
    fn percent_image_resizes_its_centered_auto_width_column_after_decode() {
        use StyleId::*;
        let mut ops = create([1, 2]);
        ops.extend([
            Op::CreateView {
                id: 3,
                node_type: NodeType::Image,
            },
            set_style(
                1,
                &[
                    (Display, "flex"),
                    (FlexDirection, "column"),
                    (AlignItems, "center"),
                    (Width, "320"),
                ],
            ),
            set_style(2, &[(Display, "flex"), (FlexDirection, "column")]),
            set_style(3, &[(Width, "100%"), (Height, "40"), (FlexShrink, "0")]),
            children(1, &[2]),
            children(2, &[3]),
            Op::AttachRoot { id: 1 },
        ]);
        assert_image_width_after_decode(&ops, 2, 320.0, "centered column");
    }

    #[test]
    fn image_decode_restores_its_minimum_in_a_column_stretched_by_a_scrolling_row() {
        use StyleId::*;
        let mut ops = create([1, 2]);
        ops.extend([
            Op::CreateView {
                id: 3,
                node_type: NodeType::Image,
            },
            set_style(1, &[(Display, "flex"), (Height, "50"), (OverflowY, "auto")]),
            set_style(2, &[(Display, "flex"), (FlexDirection, "column")]),
            set_style(3, &[(Width, "80"), (Height, "80")]),
            children(1, &[2]),
            children(2, &[3]),
            Op::AttachRoot { id: 1 },
        ]);
        let mut kernel = Kernel::with_monospace();
        kernel.apply(0, 1, &ops).unwrap();
        let offer = Offer::definite(100.0, 100.0);
        kernel.compute_layout(1, offer).unwrap();
        assert_eq!(kernel.node(2).unwrap().frame.height, 50.0);
        assert_eq!(kernel.node(3).unwrap().frame.height, 50.0);

        let changed = kernel.set_intrinsic_size(3, Some((80.0, 80.0))).unwrap();
        if changed {
            kernel.compute_layout(1, offer).unwrap();
        }
        assert_eq!(kernel.node(3).unwrap().frame.height, 80.0);
    }

    #[test]
    fn image_decode_survives_a_parent_only_change() {
        use StyleId::*;
        let mut ops = create([1, 2]);
        ops.extend([
            Op::CreateView {
                id: 3,
                node_type: NodeType::Image,
            },
            set_style(1, &[(Display, "block")]),
            set_style(2, &[(Display, "flex"), (FlexDirection, "column")]),
            set_style(3, &[(Width, "80"), (Height, "40")]),
            children(1, &[2]),
            children(2, &[3]),
            Op::AttachRoot { id: 1 },
        ]);
        let mut kernel = Kernel::with_monospace();
        kernel.apply(0, 1, &ops).unwrap();
        let offer = Offer::definite(100.0, 100.0);
        kernel.compute_layout(1, offer).unwrap();
        assert_eq!(kernel.node(3).unwrap().frame.width, 80.0);

        let natural = Some((80.0, 80.0));
        if kernel.set_intrinsic_size(3, natural).unwrap() {
            kernel.compute_layout(1, offer).unwrap();
        }
        let parent_change = [set_style(2, &[(FlexDirection, "row"), (Width, "30")])];
        kernel.apply(1, 2, &parent_change).unwrap();
        kernel.compute_layout(1, offer).unwrap();

        let mut fresh = Kernel::with_monospace();
        fresh.apply(0, 1, &ops).unwrap();
        fresh.apply(1, 2, &parent_change).unwrap();
        fresh.set_intrinsic_size(3, natural).unwrap();
        fresh.compute_layout(1, offer).unwrap();
        assert_eq!(fresh.node(3).unwrap().frame.width, 40.0);
        assert_eq!(kernel.node(3).unwrap().frame, fresh.node(3).unwrap().frame);
    }

    #[test]
    fn percent_image_decode_widens_an_auto_table_cell() {
        use StyleId::*;
        let mut ops = create([1, 2, 3, 4]);
        ops.extend(
            [(2, "table"), (3, "tr"), (4, "td")].map(|(id, tag)| Op::SetProp {
                id,
                prop: crate::PropId::SemanticTag,
                value: tag.into(),
            }),
        );
        ops.extend([
            Op::CreateView {
                id: 5,
                node_type: NodeType::Image,
            },
            set_style(4, &[(Width, "30"), (PaddingLeft, "0"), (PaddingRight, "0")]),
            set_style(5, &[(Width, "100%"), (Height, "40")]),
            children(1, &[2]),
            children(2, &[3]),
            children(3, &[4]),
            children(4, &[5]),
            Op::AttachRoot { id: 1 },
        ]);
        let mut kernel = Kernel::with_monospace();
        kernel.apply(0, 1, &ops).unwrap();
        let offer = Offer::definite(320.0, 100.0);
        kernel.compute_layout(1, offer).unwrap();
        assert_eq!(kernel.node(4).unwrap().frame.width, 30.0);

        let changed = kernel.set_intrinsic_size(5, Some((80.0, 40.0))).unwrap();
        if changed {
            kernel.compute_layout(1, offer).unwrap();
        }
        assert_eq!(kernel.node(4).unwrap().frame.width, 80.0);
        assert_eq!(kernel.node(5).unwrap().frame.width, 80.0);
    }

    fn assert_image_width_after_decode(ops: &[Op], measured: u32, width: f32, name: &str) {
        let mut kernel = Kernel::with_monospace();
        kernel.apply(0, 1, ops).unwrap();
        let offer = Offer::definite(width, 100.0);
        kernel.compute_layout(1, offer).unwrap();
        let before = kernel.node(measured).unwrap().frame.width;
        let changed = kernel.set_intrinsic_size(3, Some((80.0, 40.0))).unwrap();
        if changed {
            kernel.compute_layout(1, offer).unwrap();
        }
        assert_eq!(
            kernel.node(measured).unwrap().frame.width,
            80.0,
            "{name} started at {before}pt and decode requested layout: {changed}"
        );
    }

    #[test]
    fn fixed_image_uses_its_decoded_ratio_when_height_becomes_auto() {
        use StyleId::*;
        let mut ops = create([1]);
        ops.extend([
            Op::CreateView {
                id: 2,
                node_type: NodeType::Image,
            },
            set_style(1, &[(Display, "flex"), (AlignItems, "start")]),
            set_style(
                2,
                &[
                    (Width, "40"),
                    (Height, "40"),
                    (MinWidth, "0"),
                    (MinHeight, "0"),
                ],
            ),
            children(1, &[2]),
            Op::AttachRoot { id: 1 },
        ]);
        let mut kernel = Kernel::with_monospace();
        kernel.apply(0, 1, &ops).unwrap();
        let offer = Offer::definite(100.0, 100.0);
        kernel.compute_layout(1, offer).unwrap();
        assert!(kernel.set_intrinsic_size(2, Some((120.0, 60.0))).unwrap());
        kernel.compute_layout(1, offer).unwrap();
        assert_eq!(kernel.node(2).unwrap().frame.height, 40.0);

        kernel
            .apply(
                1,
                2,
                &[Op::ClearStyle {
                    id: 2,
                    mask: crate::StyleMask::of(Height),
                    written: false,
                }],
            )
            .unwrap();
        kernel.compute_layout(1, offer).unwrap();
        assert_eq!(kernel.node(2).unwrap().frame.height, 20.0);
    }
}
