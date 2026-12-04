//! Animations the Canvas host's reader plays (LLP 1076 on Android, after LLP
//! 1055 D7's lowering on Apple): an `opacity`, `translate`, `scale` or
//! `rotate` animation of a box, an `opacity` or `r` animation of a filled
//! circle, and a stroked shape's `stroke-dashoffset` (a draw-in: the reader
//! records that one path again with the dash phase), are not sampled by the
//! engine. The painter records the node once
//! into a layer at its underlying values ([`Presented::lowered`]); the reader
//! samples the keyframes this module encodes ([`Host::layer_tracks`]) every
//! display frame and moves or fades the layer, as a browser's compositor
//! plays them without the main thread. Rows are not recorded again for them.
//!
//! A node is lowered only when every animation on it is, and nothing the
//! layer cannot show depends on the values: a turned SVG element (its
//! transform is its scene's), a stroked circle (its stroke would scale), a
//! filter, mask, clip or blend, a paint server, a `light-dark()` keyframe, a
//! drag timeline. Anything else is sampled as before.

use super::Host;
#[cfg(any(target_os = "android", test))]
use crate::paint::Presented;
use exact_kernel::motion::MotionSync;
use exact_kernel::svg::Paint;
use exact_kernel::{Dimension, NodeKey, NodeType};
#[cfg(any(target_os = "android", test))]
use exact_motion::{Easing, StepPosition};
use exact_motion::{PlayedCurve, PlayedTransition, Property, Value};
use exact_runner::DataSource;

#[cfg(test)]
#[path = "lower_tests.rs"]
mod tests;

/// Set in a layer key ([`spinner_layer`]): Material's indeterminate
/// indicator a `progress` draws, apart from the node's own layer.
const SPINNER: u64 = 1 << 63;

/// The layer key of `key`'s indeterminate indicator (`paint/control.rs`).
pub(crate) fn spinner_layer(key: NodeKey) -> u64 {
    node_u64(key) | SPINNER
}

/// Whether a layer key is an indicator's ([`spinner_layer`]).
#[cfg(any(target_os = "android", test))]
pub(crate) fn is_spinner(layer: u64) -> bool {
    layer & SPINNER != 0
}

/// Set in a layer key ([`ripple_layer`]): a press's ripple the reader plays
/// (LLP 1172.023.002), apart from the node's own layer.
const RIPPLE: u64 = 1 << 62;

/// The layer key of the ripple on `key` (`paint/ripple.rs`).
pub(crate) fn ripple_layer(key: NodeKey) -> u64 {
    node_u64(key) | RIPPLE
}

/// The node whose ripple a layer key is ([`ripple_layer`]).
#[cfg(any(target_os = "android", test))]
pub(crate) fn ripple_node(layer: u64) -> Option<NodeKey> {
    (layer & (RIPPLE | SPINNER) == RIPPLE).then(|| exact_kernel::motion::node_key(layer & !RIPPLE))
}

/// A ripple's tracks (`paint/ripple.rs`): its opacity, offset x and y and
/// scale, `samples` evenly over `duration` seconds from `start` on the
/// engine's clock, linear between and held at both ends.
pub(crate) fn ripple_words(start: f64, duration: f64, samples: &[[f32; 4]]) -> Vec<u32> {
    let mut out = Vec::new();
    let last = samples.len().saturating_sub(1).max(1) as f64;
    for (i, code) in [(0, OPACITY), (1, TX), (2, TY), (3, SCALE), (3, SCALE_Y)] {
        out.push(code);
        f(&mut out, start);
        out.push(0);
        f(&mut out, 0.0);
        f(&mut out, 0.0);
        f(&mut out, duration);
        f(&mut out, 1.0);
        out.extend([0, 3, 0, samples.len() as u32]);
        for (k, sample) in samples.iter().enumerate() {
            f(&mut out, k as f64 / last);
            f(&mut out, f64::from(sample[i]));
            out.push(0);
        }
    }
    out
}

/// Material's indeterminate indicator, as Compose's `CircularProgressIndicator`
/// moves it, in cycles of 1332 ms: the head runs 290° ahead of the tail in
/// the first half, the tail catches up in the second, each along
/// `cubic-bezier(0.4, 0, 0.2, 1)`, and under both the arc turns 286°.
/// Compose steps it on 216° at each cycle's start, which is where the cycle
/// before ended (286° + 290° = 576° is 216° and a whole turn), so the
/// reader's rotation runs on without a jump.
#[cfg(any(target_os = "android", test))]
const SPINNER_CYCLE: f64 = 1.332;
const SPINNER_HEAD: f64 = 290.0;
#[cfg(any(target_os = "android", test))]
const SPINNER_TURN: f64 = 286.0;
/// The dash phase, as a fraction of the circle, of the arc at its longest:
/// what a still frame draws.
pub(crate) const SPINNER_REST: f64 = 1.0 - SPINNER_HEAD / 360.0;

/// The properties a reader plays.
pub(crate) const LOWERED: [Property; 8] = [
    Property::Opacity,
    Property::Translate,
    Property::Scale,
    Property::Rotate,
    Property::R,
    Property::StrokeDashoffset,
    Property::Cx,
    Property::Cy,
];

/// [`Presented::lowered`] bits: the reader plays the node's opacity…
pub const LOWER_OPACITY: u8 = 1;
/// …its `translate`, `rotate` and `scale` (all three, about its origin)…
pub const LOWER_TRANSFORM: u8 = 2;
/// …or a filled circle's radius, as a scale about its centre…
pub const LOWER_R: u8 = 4;
/// …or a stroked shape's dash offset, its one path recorded again…
pub const LOWER_DASH: u8 = 8;
/// …or a circle's centre, as a translation from where it is drawn…
pub const LOWER_MOVE: u8 = 16;
/// …or a text's `color` or a box's `background-color` transition: the
/// layer recorded again by its reader with the colour of each frame (the
/// row is not, and the engine paints nothing while it runs).
pub const LOWER_COLOR: u8 = 32;
/// …or a box's transform while dragged: kept in a retained layer updated by
/// `LAYER_BASE` without re-recording its drawing, while hit-testing keeps the
/// live dragged transform.
pub const LOWER_DRAG_TRANSFORM: u8 = 64;

/// Track property codes on the wire.
const OPACITY: u32 = 0;
const TX: u32 = 1;
const TY: u32 = 2;
const SCALE: u32 = 3;
const SCALE_Y: u32 = 17;
#[cfg(any(target_os = "android", test))]
const ROTATE: u32 = 4;
#[cfg(any(target_os = "android", test))]
const R: u32 = 5;
#[cfg(any(target_os = "android", test))]
const DASH: u32 = 6;
#[cfg(any(target_os = "android", test))]
const CX: u32 = 7;
#[cfg(any(target_os = "android", test))]
const CY: u32 = 8;
/// A text's colour: four tracks from here, straight red, green, blue and
/// alpha, 0-255.
#[cfg(any(target_os = "android", test))]
const COLOR: u32 = 9;
/// A box's background colour, likewise.
#[cfg(any(target_os = "android", test))]
const BACKGROUND: u32 = 13;
/// Keyframes a colour transition is sent as: its values along the engine's
/// own interpolation (premultiplied, or OKLab), straight 8-bit channels the
/// reader joins linearly.
#[cfg(any(target_os = "android", test))]
const COLOR_STEPS: usize = 8;

impl<D: DataSource> Host<D> {
    /// Lower the reader's properties when the painter is the Canvas host's
    /// (`EXACT_PAINTER=canvas`), unless `EXACT_LOWER=0`. Before the boot
    /// tree's animations start, so none starts sampled.
    pub(super) fn lowering_from_env(&mut self) {
        self.lowering = std::env::var("EXACT_PAINTER").is_ok_and(|p| p == "canvas")
            && !std::env::var("EXACT_LOWER").is_ok_and(|v| v == "0");
        if self.lowering {
            self.engine.set_lowered_properties(&LOWERED);
        }
        // `EXACT_LOWER_COLOR=0`: colour transitions sampled and painted by the
        // engine every frame, to compare.
        self.lower_colors =
            self.lowering && !std::env::var("EXACT_LOWER_COLOR").is_ok_and(|v| v == "0");
    }

    /// Per node a sync set animations on: whether the reader can play them
    /// all, else the engine samples them; what it plays, kept by node.
    pub(super) fn lower_eligibility(&mut self, sync: &MotionSync) {
        if !self.lowering {
            return;
        }
        for node in &sync.removed {
            self.lowered_changed.remove(node);
            self.drag_layers.remove(node);
            self.drag_retiring.remove(node);
            self.drag_springs.remove(node);
            if self.lowered.remove(node).is_some() | self.played.remove(node).is_some() {
                self.lowered_epoch += 1;
            }
        }
        // A sibling can make an unchanged animation part of a rasterized SVG.
        // Return ownership without replacing its play or restarting its phase.
        let reclaim: Vec<_> = self
            .lowered
            .keys()
            .copied()
            .filter(|node| {
                let props: Vec<_> = self
                    .engine
                    .animation_plays(*node)
                    .iter()
                    .flat_map(|p| p.animation.keyframes.properties())
                    .collect();
                self.engine.timeline_bound(*node)
                    || self
                        .runner
                        .kernel()
                        .node_by_key(exact_kernel::motion::node_key(*node))
                        .is_none_or(|n| !playable(self.runner.kernel(), &n, &props))
            })
            .collect();
        for node in reclaim {
            self.engine.set_node_sampled(node, true);
            self.lowered.remove(&node);
            self.lowered_epoch += 1;
            self.lowered_changed.insert(node, self.lowered_epoch);
        }
        for (node, animations) in &sync.animations {
            let key = NodeKey {
                index: *node as u32,
                generation: (*node >> 32) as u32,
            };
            let props = animations.properties();
            let playable = !props.is_empty()
                && !self.spatial_rotation(*node)
                && props.iter().all(|p| LOWERED.contains(p))
                && !animations
                    .0
                    .iter()
                    .any(|a| a.keyframes.0.iter().any(|f| !f.dark.is_empty()))
                && !self.engine.timeline_bound(*node)
                && self.runner.kernel().node_by_key(key).is_some_and(|n| {
                    n.props.str(exact_kernel::PropId::SharedElement).is_none()
                        && playable(self.runner.kernel(), &n, &props)
                });
            self.engine.set_node_sampled(*node, !playable);
            let mask = if playable { mask(&props) } else { 0 };
            let old = if mask == 0 {
                self.lowered.remove(node)
            } else {
                self.lowered.insert(*node, mask)
            };
            // Tracks change with the plays: a new start, a pause.
            if old.is_some() || mask != 0 {
                self.lowered_epoch += 1;
                self.lowered_changed.insert(*node, self.lowered_epoch);
            }
        }
    }

    /// Reclaim lowered animations whose `animation-timeline` was bound by
    /// `place_timelines()` during `layout()` (LLP 1156.008.001 B6).
    pub(crate) fn reclaim_timeline_bound(&mut self) -> bool {
        if !self.lowering || self.lowered.is_empty() {
            return false;
        }
        let reclaim: Vec<_> = self
            .lowered
            .keys()
            .copied()
            .filter(|node| self.engine.timeline_bound(*node))
            .collect();
        if reclaim.is_empty() {
            return false;
        }
        for node in reclaim {
            self.engine.set_node_sampled(node, true);
            self.lowered.remove(&node);
            self.lowered_epoch += 1;
            self.lowered_changed.insert(node, self.lowered_epoch);
        }
        true
    }

    /// The [`Presented::lowered`] bits of a node: what its reader plays.
    pub(crate) fn lowered_mask(&self, key: NodeKey) -> u8 {
        if !self.lowering || (self.lowered.is_empty() && self.played.is_empty()) {
            return 0;
        }
        let node = node_u64(key);
        let played = self
            .played
            .get(&node)
            .map_or(0, |t| mask(&t.iter().map(|(p, _)| *p).collect::<Vec<_>>()));
        self.lowered.get(&node).copied().unwrap_or(0) | played
    }

    /// The [`Presented::lowered`] bits painted into a layer: lowered plays plus
    /// retained drag layers.
    pub(crate) fn layer_mask(&self, key: NodeKey) -> u8 {
        let lowered = self.lowered_mask(key);
        if !self.lowering || (self.drag_layers.is_empty() && self.drag_retiring.is_empty()) {
            return lowered;
        }
        let node = node_u64(key);
        lowered
            | self.drag_layers.get(&node).copied().unwrap_or(0)
            | self.drag_retiring.get(&node).copied().unwrap_or(0)
    }

    /// Ancestor `ViewId`s of every live drag-transform layer (or its returning
    /// spring) so its owning scroller row stays out of the kept-row cache.
    pub(crate) fn drag_row_ancestors(&self) -> Vec<exact_kernel::ViewId> {
        if !self.lowering
            || (self.drag_layers.is_empty()
                && self.drag_retiring.is_empty()
                && self.drag_springs.is_empty())
        {
            return Vec::new();
        }
        let kernel = self.runner.kernel();
        let mut out = Vec::new();
        let nodes = self
            .drag_layers
            .iter()
            .filter(|(_, m)| **m & LOWER_DRAG_TRANSFORM != 0)
            .map(|(&n, _)| n)
            .chain(
                self.drag_retiring
                    .iter()
                    .filter(|(_, m)| **m & LOWER_DRAG_TRANSFORM != 0)
                    .map(|(&n, _)| n),
            )
            .chain(self.drag_springs.iter().copied());
        for node in nodes {
            let mut cur = kernel
                .node_by_key(exact_kernel::motion::node_key(node))
                .map(|n| n.id);
            while let Some(id) = cur {
                out.push(id);
                cur = kernel.node(id).and_then(|n| n.parent);
            }
        }
        out
    }

    /// Promote boxes whose transform or opacity actually changed during an
    /// active `pan` commit into retained reader layers so subsequent drag frames
    /// update `LAYER_BASE` without re-recording their drawings.
    pub(super) fn promote_drag_layers(&mut self, sync: &MotionSync, pan: bool) {
        if !self.lowering {
            return;
        }
        for node in &sync.removed {
            self.drag_layers.remove(node);
            self.drag_retiring.remove(node);
            self.drag_springs.remove(node);
        }
        for (node, prop) in &sync.retired {
            let bit = drag_bit(*prop);
            if bit != 0 {
                let mut changed = false;
                if let Some(m) = self.drag_layers.get_mut(node) {
                    let prev = *m;
                    *m &= !bit;
                    changed |= *m != prev;
                    if *m == 0 {
                        self.drag_layers.remove(node);
                    }
                }
                if let Some(m) = self.drag_retiring.get_mut(node) {
                    let prev = *m;
                    *m &= !bit;
                    changed |= *m != prev;
                    if *m == 0 {
                        self.drag_retiring.remove(node);
                    }
                }
                if bit == LOWER_DRAG_TRANSFORM && self.drag_springs.remove(node) {
                    changed = true;
                }
                if changed {
                    self.row_dirty.node(exact_kernel::motion::node_key(*node));
                }
            }
        }
        if !pan {
            return;
        }
        for c in &sync.changes {
            let bit = drag_bit(c.property);
            if bit == 0 {
                continue;
            }
            // Already promoted for this property: avoid rescanning its subtree.
            if self.drag_layers.get(&c.node).is_some_and(|m| *m & bit != 0) {
                continue;
            }
            // Newly mounted boxes have no previous slot; only promote boxes
            // whose existing transform or opacity changed during the pan.
            let Some(prev) = self.engine.value(c.node, c.property) else {
                continue;
            };
            if prev == c.value {
                continue;
            }
            if self.drag_layer_eligible(c.node, c.property) {
                let entry = self.drag_layers.entry(c.node).or_insert(0);
                if *entry & bit == 0 {
                    *entry |= bit;
                    self.row_dirty.node(exact_kernel::motion::node_key(c.node));
                }
                if let Some(r) = self.drag_retiring.get_mut(&c.node) {
                    *r &= !bit;
                    if *r == 0 {
                        self.drag_retiring.remove(&c.node);
                    }
                }
                if bit == LOWER_DRAG_TRANSFORM {
                    self.drag_springs.remove(&c.node);
                }
            }
        }
    }

    /// Incrementally re-check retained drag layers against `receipt`:
    /// O(touched * depth) on transform/opacity-only drag moves, plus subtree
    /// backdrop checks whenever layout or reparenting changes tree structure.
    pub(super) fn reconcile_drag_layers(&mut self, receipt: &exact_kernel::CommitReceipt) {
        if self.drag_layers.is_empty() && self.drag_retiring.is_empty() {
            return;
        }
        let mut dirty = Vec::new();
        let mut revoke_ancestors = Vec::new();
        let mut revoke_opacity_parents = Vec::new();
        let check_subtrees = receipt.layout_invalidated || !receipt.reparented.is_empty();
        {
            let kernel = self.runner.kernel();
            for &key in &receipt.created {
                let Some(n) = kernel.node_by_key(key) else {
                    continue;
                };
                if has_own_backdrop(&n) {
                    revoke_ancestors.push(n.id);
                }
                if let Some(pid) = n.parent {
                    if let Some(p) = kernel.node(pid) {
                        revoke_opacity_parents.push(node_u64(p.key));
                    }
                }
            }
            for &key in receipt.touched.iter().chain(&receipt.reparented) {
                if let Some(n) = kernel.node_by_key(key) {
                    if has_own_backdrop(&n) {
                        revoke_ancestors.push(n.id);
                    }
                }
            }
            let tracked: Vec<u64> = self
                .drag_layers
                .keys()
                .chain(self.drag_retiring.keys())
                .copied()
                .collect();
            for node in tracked {
                let key = exact_kernel::motion::node_key(node);
                let active_mask = self.drag_layers.get(&node).copied();
                let retiring_mask = self.drag_retiring.get(&node).copied();
                let eligible = |mask: u8| {
                    let Some(n) = kernel.node_by_key(key) else {
                        return 0;
                    };
                    if check_subtrees && has_backdrop_filter(kernel, &n) {
                        return 0;
                    }
                    let mut keep = 0;
                    if mask & LOWER_DRAG_TRANSFORM != 0
                        && self.drag_layer_eligible_self(node, &n, Property::Translate)
                    {
                        keep |= LOWER_DRAG_TRANSFORM;
                    }
                    if mask & LOWER_OPACITY != 0
                        && self.drag_layer_eligible_self(node, &n, Property::Opacity)
                    {
                        keep |= LOWER_OPACITY;
                    }
                    keep
                };
                let keep_active = active_mask.map(&eligible);
                let keep_retiring = retiring_mask.map(&eligible);
                if let (Some(mask), Some(keep)) = (active_mask, keep_active) {
                    if keep != mask {
                        if keep == 0 {
                            self.drag_layers.remove(&node);
                        } else {
                            self.drag_layers.insert(node, keep);
                        }
                        dirty.push(node);
                    }
                }
                if let (Some(mask), Some(keep)) = (retiring_mask, keep_retiring) {
                    if keep != mask {
                        if keep == 0 {
                            self.drag_retiring.remove(&node);
                        } else {
                            self.drag_retiring.insert(node, keep);
                        }
                        dirty.push(node);
                    }
                }
            }
            for start in revoke_ancestors {
                let mut cur = Some(start);
                while let Some(id) = cur {
                    let Some(n) = kernel.node(id) else {
                        break;
                    };
                    let node = node_u64(n.key);
                    if self.drag_layers.remove(&node).is_some()
                        | self.drag_retiring.remove(&node).is_some()
                    {
                        dirty.push(node);
                    }
                    cur = n.parent;
                }
            }
        }
        for node in revoke_opacity_parents {
            for map in [&mut self.drag_layers, &mut self.drag_retiring] {
                if let Some(m) = map.get_mut(&node) {
                    if *m & LOWER_OPACITY != 0 {
                        *m &= !LOWER_OPACITY;
                        if *m == 0 {
                            map.remove(&node);
                        }
                        dirty.push(node);
                    }
                }
            }
        }
        for node in dirty {
            self.row_dirty.node(exact_kernel::motion::node_key(node));
        }
    }

    /// Promote a `transformDragFor` target into a retained transform layer for
    /// the duration of its hold.
    pub(super) fn promote_transform_drag_layer(&mut self, target: NodeKey) {
        if !self.lowering {
            return;
        }
        let node = node_u64(target);
        if self.drag_layer_eligible(node, Property::Translate) {
            let entry = self.drag_layers.entry(node).or_insert(0);
            if *entry & LOWER_DRAG_TRANSFORM == 0 {
                *entry |= LOWER_DRAG_TRANSFORM;
                self.row_dirty.node(target);
            }
            if let Some(r) = self.drag_retiring.get_mut(&node) {
                *r &= !LOWER_DRAG_TRANSFORM;
                if *r == 0 {
                    self.drag_retiring.remove(&node);
                }
            }
            self.drag_springs.remove(&node);
        }
    }

    /// Retire a `transformDragFor` target's retained transform layer, handing it
    /// to any waiting release transition so the layer ID survives presentation.
    pub(super) fn retire_transform_drag_layer(&mut self, target: NodeKey) {
        let node = node_u64(target);
        let removed = if let Some(m) = self.drag_layers.get_mut(&node) {
            let had = *m & LOWER_DRAG_TRANSFORM;
            *m &= !LOWER_DRAG_TRANSFORM;
            if *m == 0 {
                self.drag_layers.remove(&node);
            }
            had
        } else {
            0
        };
        if removed == 0 {
            return;
        }
        let handoff = self.waiting_playable_transition_mask(node, removed);
        if handoff != 0 {
            *self.drag_retiring.entry(node).or_insert(0) |= handoff;
        } else {
            if has_active_transform_motion(&self.played, &self.engine, node) {
                self.drag_springs.insert(node);
            }
            self.row_dirty.node(target);
        }
    }

    /// End pan-driven retained layers when a drag finishes or a touch ends.
    pub(crate) fn end_drag_layers(&mut self) -> bool {
        if self
            .pending_pan_releases
            .load(std::sync::atomic::Ordering::Relaxed)
            > 0
        {
            return false;
        }
        let active_transform = self.transform_bindings.active_target().map(node_u64);
        let mut retired = Vec::new();
        self.drag_layers.retain(|&node, &mut mask| {
            if active_transform == Some(node) {
                return true;
            }
            retired.push((node, mask));
            false
        });
        if retired.is_empty() {
            return false;
        }
        let mut changed = false;
        for (node, mask) in retired {
            let handoff = self.waiting_playable_transition_mask(node, mask);
            if handoff != 0 {
                *self.drag_retiring.entry(node).or_insert(0) |= handoff;
            }
            if mask & LOWER_DRAG_TRANSFORM != 0
                && handoff & LOWER_DRAG_TRANSFORM == 0
                && has_active_transform_motion(&self.played, &self.engine, node)
            {
                self.drag_springs.insert(node);
            }
            if handoff != mask {
                self.row_dirty.node(exact_kernel::motion::node_key(node));
                changed = true;
            }
        }
        changed
    }

    fn waiting_playable_transition_mask(&self, node: u64, drag_mask: u8) -> u8 {
        if !self.lowering || drag_mask == 0 || self.spatial_rotation(node) {
            return 0;
        }
        let key = exact_kernel::motion::node_key(node);
        let Some(n) = self.runner.kernel().node_by_key(key) else {
            return 0;
        };
        if n.props.str(exact_kernel::PropId::SharedElement).is_some() {
            return 0;
        }
        let mut waiting = 0;
        let check = |prop: Property| {
            self.engine.transition_ends(node, prop).is_some_and(|t| {
                t.waits
                    && (prop != Property::Rotate || exact_motion::rotation::planar(t.from, t.to))
            }) && playable(self.runner.kernel(), &n, &[prop])
        };
        if drag_mask & LOWER_DRAG_TRANSFORM != 0
            && (check(Property::Translate) || check(Property::Scale) || check(Property::Rotate))
        {
            waiting |= LOWER_DRAG_TRANSFORM;
        }
        if drag_mask & LOWER_OPACITY != 0 && check(Property::Opacity) {
            waiting |= LOWER_OPACITY;
        }
        waiting
    }

    fn drag_layer_eligible_self(
        &self,
        node: u64,
        n: &exact_kernel::NodeRef<'_>,
        property: Property,
    ) -> bool {
        let kernel = self.runner.kernel();
        !self.spatial_rotation(node)
            && !n.node_type.is_svg_element()
            && n.props.str(exact_kernel::PropId::SharedElement).is_none()
            && n.style.mix_blend_mode == exact_kernel::MixBlendMode::Normal
            && !has_own_backdrop(n)
            && (property != Property::Opacity
                || single_flat_paint(
                    kernel,
                    n,
                    self.runner
                        .handlers_of(n.id)
                        .contains(&exact_plan::EventKind::Press),
                ))
            && playable(kernel, n, &[property])
    }

    fn drag_layer_eligible(&self, node: u64, property: Property) -> bool {
        let key = exact_kernel::motion::node_key(node);
        self.runner.kernel().node_by_key(key).is_some_and(|n| {
            self.drag_layer_eligible_self(node, &n, property)
                && !has_backdrop_filter(self.runner.kernel(), &n)
        })
    }

    /// Hand the reader every transition it can play (opacity, translate,
    /// scale, rotate of a node it can layer): the engine presents their
    /// targets from now on and the reader moves the layer. Before the
    /// presentation, so the painter draws the target. Ended or reclaimed
    /// tracks go.
    pub(super) fn play_transitions(&mut self) {
        if !self.lowering {
            return;
        }
        let now = self.engine.now();
        // Reclaim tracks when a blend, spatial box, press or look needs
        // the engine's sampled presentation (LLP 1121 D8).
        for (node, t) in &self.played {
            let Some(n) = self
                .runner
                .kernel()
                .node_by_key(exact_kernel::motion::node_key(*node))
            else {
                continue;
            };
            for (property, _) in t {
                if !playable(self.runner.kernel(), &n, &[*property]) || self.spatial_rotation(*node)
                {
                    self.engine.reclaim_played(*node, *property);
                }
            }
        }
        let mut ended = Vec::new();
        self.played.retain(|node, t| {
            let before = t.len();
            t.retain(|(property, p)| {
                self.engine.is_played(*node, *property) && p.start + played_seconds(p) > now
            });
            if t.len() != before {
                ended.push(*node);
            }
            !t.is_empty()
        });
        let mut changed = !ended.is_empty();
        let keys: Vec<(u64, Property)> = self
            .engine
            .running_transitions()
            .filter(|(_, p)| {
                matches!(
                    p,
                    Property::Opacity
                        | Property::Translate
                        | Property::Scale
                        | Property::Rotate
                        | Property::Color
                        | Property::BackgroundColor
                ) && (self.lower_colors
                    || !matches!(p, Property::Color | Property::BackgroundColor))
            })
            .collect();
        for (node, property) in keys {
            if self
                .engine
                .transition_ends(node, property)
                .is_some_and(|t| {
                    t.waits
                        || property == Property::Rotate
                            && !exact_motion::rotation::planar(t.from, t.to)
                })
            {
                continue;
            }
            if self.spatial_rotation(node) {
                continue;
            }
            let key = exact_kernel::motion::node_key(node);
            let layered = self.runner.kernel().node_by_key(key).is_some_and(|n| {
                n.props.str(exact_kernel::PropId::SharedElement).is_none()
                    && playable(self.runner.kernel(), &n, &[property])
                    && recolors(&n, property)
            });
            if !layered {
                continue;
            }
            if let Some(t) = self.engine.play_transition(node, property) {
                let list = self.played.entry(node).or_default();
                list.retain(|(p, _)| *p != property);
                list.push((property, t));
                ended.push(node);
                changed = true;
            }
        }
        if changed {
            self.lowered_epoch += 1;
            for node in ended {
                self.lowered_changed.insert(node, self.lowered_epoch);
            }
        }
        if !self.drag_retiring.is_empty() {
            let retiring: Vec<(u64, u8)> =
                self.drag_retiring.iter().map(|(&n, &m)| (n, m)).collect();
            for (node, mask) in retiring {
                let keep = self.waiting_playable_transition_mask(node, mask);
                if keep != mask {
                    let dropped = mask & !keep;
                    if dropped & LOWER_DRAG_TRANSFORM != 0
                        && has_active_transform_motion(&self.played, &self.engine, node)
                    {
                        self.drag_springs.insert(node);
                    }
                    if keep == 0 {
                        self.drag_retiring.remove(&node);
                    } else {
                        self.drag_retiring.insert(node, keep);
                    }
                    self.row_dirty.node(exact_kernel::motion::node_key(node));
                }
            }
        }
        if !self.drag_springs.is_empty() {
            let mut finished = Vec::new();
            let (played, engine) = (&self.played, &self.engine);
            self.drag_springs.retain(|&node| {
                let active = has_active_transform_motion(played, engine, node);
                if !active {
                    finished.push(node);
                }
                active
            });
            for node in finished {
                self.row_dirty.node(exact_kernel::motion::node_key(node));
            }
        }
    }

    // A transition back to Z can still paint a spatial frame. Check both
    // ends so a delay or a zero-angle first frame cannot hand off a fade.
    fn spatial_rotation(&self, node: u64) -> bool {
        let spatial = |v: Value| v.y != 0.0 || v.z != 0.0;
        self.engine
            .value(node, Property::Rotate)
            .is_some_and(spatial)
            || self
                .engine
                .transition_ends(node, Property::Rotate)
                .is_some_and(|t| spatial(t.from) || spatial(t.to))
    }

    /// Sample the reader's curve before a hold takes it. The painter and
    /// engine publish the target while the reader plays these values.
    pub(super) fn played_value(&self, node: u64, property: Property, now: f64) -> Option<Value> {
        if !self.engine.is_played(node, property) {
            return None;
        }
        let (_, t) = self
            .played
            .get(&node)?
            .iter()
            .find(|(p, _)| *p == property)?;
        let duration = played_seconds(t);
        if now >= t.start + duration {
            return Some(t.to);
        }
        let progress = if duration <= 0.0 {
            0.0
        } else {
            ((now - t.start) / duration).clamp(0.0, 1.0)
        };
        Some(match &t.curve {
            PlayedCurve::Easing { easing, .. } => {
                let progress = easing.progress(progress);
                if property == Property::Rotate {
                    exact_motion::rotation::interpolate(t.from, t.to, progress)
                } else {
                    t.from.lerp(t.to, progress)
                }
            }
            PlayedCurve::Frames { values, .. } => {
                let position = progress * values.len().saturating_sub(1) as f64;
                let i = position as usize;
                let from = values.get(i)?;
                let to = values.get(i + 1).unwrap_or(from);
                from.zip(*to, |a, b| a + (b - a) * position.fract())
            }
        })
    }

    /// Bumped whenever a lowered node's plays may have changed: the reader's
    /// tracks are encoded again only then.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn lowered_epoch(&self) -> u64 {
        self.lowered_epoch
    }

    /// Whether `key`'s plays changed after `epoch` ([`Host::lowered_epoch`]):
    /// its tracks are encoded again only then, not every layer's at each
    /// change of any (rows mounting in a fling start their own).
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn lowered_changed_after(&self, key: NodeKey, epoch: u64) -> bool {
        self.lowered_changed
            .get(&node_u64(key))
            .is_some_and(|at| *at > epoch)
    }

    /// A lowered node's tracks for its reader, as words: per animation and
    /// property (a translation is two, x and y), `[property, start, hold?,
    /// hold, delay, duration, iterations, direction, fill, easing…, frames,
    /// (offset, value, easing…)…]` with every number an `f32`'s bits, the
    /// keyframes with CSS's implicit ones from the underlying `base`. Easing:
    /// `0` none (the animation's), `1` cubic + 4, `2` steps + count +
    /// position, `3` linear() + n + n pairs. Empty when nothing is lowered.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn layer_tracks(
        &self,
        key: NodeKey,
        base: &Presented,
        reference: (f32, f32),
    ) -> Vec<u32> {
        let mut out = Vec::new();
        if self.lowered_mask(key) == 0 {
            return out;
        }
        let node = self.runner.kernel().node_by_key(key);
        let r0 = node
            .as_ref()
            .and_then(|n| match n.style.r {
                Dimension::Points(r) => Some(r),
                _ => None,
            })
            .unwrap_or(0.0);
        let point = |d: &Dimension| match d {
            Dimension::Points(v) => *v,
            _ => 0.0,
        };
        let (cx0, cy0) = node
            .as_ref()
            .map_or((0.0, 0.0), |n| (point(&n.style.cx), point(&n.style.cy)));
        // Only for a dash track: the one row, where it is set.
        let dash0 = || {
            node.as_ref().map_or(0.0, |n| {
                n.computed_row(exact_kernel::StyleId::StrokeDashoffset, |s| {
                    s.stroke_dashoffset
                })
            })
        };
        // An animation the engine samples (a look's or a press's opacity over
        // it, `playable`) is in the recording and the layer's base already:
        // never a reader track too, beside a transition a sibling lowered.
        let sampled = self.engine.node_sampled(node_u64(key));
        for play in self
            .engine
            .animation_plays(node_u64(key))
            .iter()
            .filter(|_| !sampled)
        {
            let a = &play.animation;
            for p in a.keyframes.properties() {
                let (underlying, axes): (Value, &[(u32, usize)]) = match p {
                    Property::Opacity => (Value::scalar(base.opacity as f64), &[(OPACITY, 0)]),
                    Property::Translate => (
                        Value::new(base.translate.0 as f64, base.translate.1 as f64),
                        &[(TX, 0), (TY, 1)],
                    ),
                    Property::Scale => (
                        Value::new(base.scale.0 as f64, base.scale.1 as f64),
                        &[(SCALE, 0), (SCALE_Y, 1)],
                    ),
                    Property::Rotate => (
                        self.engine.target(node_u64(key), p).unwrap_or(Value::ZERO),
                        &[(ROTATE, 0)],
                    ),
                    Property::R => (Value::scalar(r0 as f64), &[(R, 0)]),
                    Property::StrokeDashoffset => (Value::scalar(dash0() as f64), &[(DASH, 0)]),
                    Property::Cx => (Value::scalar(cx0 as f64), &[(CX, 0)]),
                    Property::Cy => (Value::scalar(cy0 as f64), &[(CY, 0)]),
                    _ => continue,
                };
                let track = a.keyframes.track(p, underlying, play.dark, &a.easing);
                for &(code, axis) in axes {
                    out.push(code);
                    f(&mut out, play.start);
                    // A play that waits for its present (LLP 1003.001 D9) holds
                    // the local time it began at until the present moves it.
                    let hold = play.hold.or(play.pending.map(|begin| begin - play.start));
                    out.push(hold.is_some() as u32);
                    f(&mut out, hold.unwrap_or(0.0));
                    f(&mut out, a.delay);
                    f(&mut out, a.duration);
                    f(&mut out, a.iterations);
                    out.push(a.direction as u32);
                    out.push(a.fill as u32);
                    easing(&mut out, Some(&a.easing));
                    out.push(track.len() as u32);
                    for (offset, e, v) in &track {
                        f(&mut out, *offset);
                        f(&mut out, track_component(p, *v, axis, reference));
                        easing(&mut out, Some(*e));
                    }
                }
            }
        }
        // Transitions after animations: CSS's cascade puts them above.
        for (p, t) in self.played.get(&node_u64(key)).into_iter().flatten() {
            let axes: &[(u32, usize)] = match p {
                Property::Opacity => &[(OPACITY, 0)],
                Property::Translate => &[(TX, 0), (TY, 1)],
                Property::Scale => &[(SCALE, 0), (SCALE_Y, 1)],
                Property::Rotate => &[(ROTATE, 0)],
                Property::Color | Property::BackgroundColor => {
                    let code = if *p == Property::Color {
                        COLOR
                    } else {
                        BACKGROUND
                    };
                    color_tracks(&mut out, code, t);
                    continue;
                }
                _ => continue,
            };
            for &(code, a) in axes {
                out.push(code);
                f(&mut out, t.start);
                out.push(0);
                f(&mut out, 0.0);
                f(&mut out, 0.0);
                f(&mut out, played_seconds(t));
                f(&mut out, 1.0);
                out.push(0);
                // Backwards: during its delay it shows where it starts.
                out.push(2);
                match &t.curve {
                    PlayedCurve::Easing { easing: e, .. } => {
                        easing(&mut out, Some(e));
                        out.push(2);
                        for (offset, v) in [(0.0, &t.from), (1.0, &t.to)] {
                            f(&mut out, offset);
                            f(&mut out, track_component(*p, *v, a, reference));
                            out.push(0);
                        }
                    }
                    PlayedCurve::Frames { values, .. } => {
                        easing(&mut out, Some(&Easing::Linear));
                        out.push(values.len() as u32);
                        let last = values.len().saturating_sub(1).max(1) as f64;
                        for (i, v) in values.iter().enumerate() {
                            f(&mut out, i as f64 / last);
                            f(&mut out, track_component(*p, *v, a, reference));
                            out.push(0);
                        }
                    }
                }
            }
        }
        out
    }
}

/// One scalar for the layer player. CSS interpolates each length and percentage
/// against the same reference box throughout a sample.
#[cfg(any(target_os = "android", test))]
fn track_component(property: Property, value: Value, axis: usize, reference: (f32, f32)) -> f64 {
    match property {
        Property::Translate if axis == 0 => value.x + value.z * f64::from(reference.0) / 100.,
        Property::Translate => value.y + value.w * f64::from(reference.1) / 100.,
        Property::Rotate => exact_motion::rotation::presented(value).x,
        Property::Scale if axis == 1 => value.y,
        _ => value.x,
    }
}

impl<D: DataSource> Host<D> {
    /// The tracks of an indicator's layer ([`spinner_layer`]) for its
    /// reader ([`spinner_words`]): held still at its longest arc while the
    /// device removes animations (Android's "Remove animations", which
    /// reaches the page as `prefers-reduced-motion`), as Compose's indicator
    /// stands still at a zero animator duration scale. None when the reader
    /// plays no layers (the agent's held clock, `EXACT_LOWER=0`), which then
    /// shows the arc still as drawn. The words change only with the setting,
    /// so a host sends them again exactly when it changes.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn spinner_tracks(&self) -> Vec<u32> {
        if !self.lowering {
            return Vec::new();
        }
        spinner_words(self.runner.viewport().preferences.reduced_motion)
    }
}

/// An indicator's tracks, as [`Host::layer_tracks`] writes a node's: from
/// the reader clock's zero, so every indicator turns in step and the words
/// are the same at every paint; or, `still`, each held where the drawing
/// already is (no turn, the longest arc).
///
/// The arc is the visible stretch of a dash (`paint/control.rs`): a phase
/// of `1 - sweep / 360` circles. The layer's rotation is where the tail is:
/// the turns so far plus the tail's own run. In a cycle's first half that
/// is the turn alone, linear; in the second it adds the tail's eased run,
/// and a linear and an eased curve over the same span sum to one cubic
/// Bézier whose output control points are theirs, weighted. Five cycles
/// turn 5 × 576° = 2880°, eight whole turns, so the rotation track repeats
/// every five.
#[cfg(any(target_os = "android", test))]
fn spinner_words(still: bool) -> Vec<u32> {
    let mut out = Vec::new();
    let ease = Easing::CubicBezier {
        x1: 0.4,
        y1: 0.0,
        x2: 0.2,
        y2: 1.0,
    };
    let header = |out: &mut Vec<u32>, code: u32, cycles: f64, rest: f64| {
        out.extend([code, 0, u32::from(still)]);
        f(out, if still { rest } else { 0.0 });
        f(out, 0.0);
        f(out, SPINNER_CYCLE * cycles);
        f(out, f64::INFINITY);
        out.extend([0, 3, 0]);
    };
    let shortest = SPINNER_REST;
    header(&mut out, DASH, 1.0, SPINNER_CYCLE / 2.0);
    out.push(3);
    for (offset, value) in [(0.0, 1.0), (0.5, shortest), (1.0, 1.0)] {
        f(&mut out, offset);
        f(&mut out, value);
        easing(&mut out, Some(&ease));
    }
    let half = SPINNER_TURN / 2.0;
    let second = half + SPINNER_HEAD;
    let catch = Easing::CubicBezier {
        x1: 0.4,
        y1: 0.4 * half / second,
        x2: 0.2,
        y2: (0.2 * half + SPINNER_HEAD) / second,
    };
    header(&mut out, ROTATE, 5.0, 0.0);
    out.push(11);
    for cycle in 0..5 {
        let at = cycle as f64 * (SPINNER_TURN + SPINNER_HEAD);
        let offset = cycle as f64 / 5.0;
        f(&mut out, offset);
        f(&mut out, at);
        easing(&mut out, Some(&Easing::Linear));
        f(&mut out, offset + 0.1);
        f(&mut out, at + half);
        easing(&mut out, Some(&catch));
    }
    f(&mut out, 1.0);
    f(&mut out, 5.0 * (SPINNER_TURN + SPINNER_HEAD));
    out.push(0);
    out
}

/// A played transition's length, seconds.
fn played_seconds(t: &PlayedTransition) -> f64 {
    match &t.curve {
        PlayedCurve::Easing { duration, .. } | PlayedCurve::Frames { duration, .. } => *duration,
    }
}

/// The [`Presented::lowered`] bits for these animated properties.
fn mask(props: &[Property]) -> u8 {
    props.iter().fold(0, |m, p| {
        m | match p {
            Property::Opacity => LOWER_OPACITY,
            Property::Translate | Property::Scale | Property::Rotate => LOWER_TRANSFORM,
            Property::R => LOWER_R,
            Property::StrokeDashoffset => LOWER_DASH,
            Property::Cx | Property::Cy => LOWER_MOVE,
            Property::Color | Property::BackgroundColor => LOWER_COLOR,
            _ => 0,
        }
    })
}

fn drag_bit(property: Property) -> u8 {
    match property {
        Property::Opacity => LOWER_OPACITY,
        Property::Translate | Property::Scale | Property::Rotate => LOWER_DRAG_TRANSFORM,
        _ => 0,
    }
}

fn has_own_backdrop(n: &exact_kernel::NodeRef<'_>) -> bool {
    !n.style.backdrop_filter.is_none()
        || n.props
            .str(exact_kernel::PropId::BackgroundMaterial)
            .is_some()
}

/// Whether `n` or any descendant reads its backdrop (`backdrop-filter` or a
/// material): promoting an ancestor into an isolated layer hides everything
/// behind the ancestor from that backdrop.
fn has_backdrop_filter(kernel: &exact_kernel::Kernel, n: &exact_kernel::NodeRef<'_>) -> bool {
    let mut stack = vec![n.id];
    while let Some(id) = stack.pop() {
        let Some(cur) = kernel.node(id) else {
            continue;
        };
        if has_own_backdrop(&cur) {
            return true;
        }
        stack.extend(cur.children());
    }
    false
}

/// Whether `n` draws at most one flat fill with no overlapping children,
/// decorations, or state looks (e.g. `:hover` inset shadows), so
/// `RenderNode.alpha` matches group opacity compositing.
fn single_flat_paint(
    kernel: &exact_kernel::Kernel,
    n: &exact_kernel::NodeRef<'_>,
    pressable: bool,
) -> bool {
    n.node_type == NodeType::View
        && !pressable
        && n.children().is_empty()
        && n.looks().is_empty()
        && n.style.background_image == Default::default()
        && n.style.border_widths().iter().all(|w| *w <= 0.0)
        && n.style.box_shadow.0.is_empty()
        && n.style.filter.is_none()
        && n.props.get(exact_kernel::PropId::TabIndex).is_none()
        && n.props.str(exact_kernel::PropId::Action).is_none()
        && n.props.str(exact_kernel::PropId::Href).is_none()
        && kernel.grouped_separator(n.id).is_none()
        && !kernel.row_separator(n.id)
        && kernel.grouped_card_section(n.id).is_none()
}

/// Whether a reader can show `property`'s transition on `n` by recording its
/// layer again in each frame's colour: a text without inline runs (every
/// glyph run is its one colour), or a box's own background (a flat colour).
/// Any other property: yes.
fn recolors(n: &exact_kernel::NodeRef<'_>, property: Property) -> bool {
    match property {
        Property::Color => n.node_type == NodeType::Text && n.children().is_empty(),
        Property::BackgroundColor => {
            !n.node_type.is_svg_element()
                && n.node_type != NodeType::Text
                && n.style.background_image == Default::default()
        }
        _ => true,
    }
}

/// A colour transition as four tracks from `code` (red, green, blue, alpha;
/// straight, 0-255): [`COLOR_STEPS`] linear pieces along its curve.
#[cfg(any(target_os = "android", test))]
fn color_tracks(out: &mut Vec<u32>, code: u32, t: &PlayedTransition) {
    let values: Vec<[u8; 4]> = match &t.curve {
        PlayedCurve::Easing { .. } => (0..=COLOR_STEPS)
            .map(|i| {
                let k = i as f64 / COLOR_STEPS as f64;
                t.from.zip(t.to, |a, b| a + (b - a) * k).to_rgba8()
            })
            .collect(),
        PlayedCurve::Frames { values, .. } => values.iter().map(|v| v.to_rgba8()).collect(),
    };
    let last = values.len().saturating_sub(1).max(1) as f64;
    for channel in 0..4 {
        out.push(code + channel as u32);
        f(out, t.start);
        out.push(0);
        f(out, 0.0);
        f(out, 0.0);
        f(out, played_seconds(t));
        f(out, 1.0);
        out.push(0);
        out.push(2);
        match &t.curve {
            PlayedCurve::Easing { easing: e, .. } => easing(out, Some(e)),
            PlayedCurve::Frames { .. } => easing(out, Some(&Easing::Linear)),
        }
        out.push(values.len() as u32);
        for (i, v) in values.iter().enumerate() {
            f(out, i as f64 / last);
            f(out, v[channel] as f64);
            // Linear between the samples: the curve is the whole track's.
            easing(out, Some(&Easing::Linear));
        }
    }
}

fn node_u64(key: NodeKey) -> u64 {
    (key.generation as u64) << 32 | key.index as u64
}

fn f(out: &mut Vec<u32>, v: f64) {
    out.push((v as f32).to_bits());
}

#[cfg(any(target_os = "android", test))]
fn easing(out: &mut Vec<u32>, e: Option<&Easing>) {
    let cubic = |out: &mut Vec<u32>, c: [f64; 4]| {
        out.push(1);
        for v in c {
            f(out, v);
        }
    };
    match e {
        None => out.push(0),
        Some(Easing::Linear) => cubic(out, [0.0, 0.0, 1.0, 1.0]),
        Some(Easing::Ease) => cubic(out, [0.25, 0.1, 0.25, 1.0]),
        Some(Easing::EaseIn) => cubic(out, [0.42, 0.0, 1.0, 1.0]),
        Some(Easing::EaseOut) => cubic(out, [0.0, 0.0, 0.58, 1.0]),
        Some(Easing::EaseInOut) => cubic(out, [0.42, 0.0, 0.58, 1.0]),
        Some(Easing::CubicBezier { x1, y1, x2, y2 }) => cubic(out, [*x1, *y1, *x2, *y2]),
        Some(Easing::Steps { count, position }) => {
            out.extend([2, *count as u32]);
            out.push(match position {
                StepPosition::JumpStart => 0,
                StepPosition::JumpEnd => 1,
                StepPosition::JumpNone => 2,
                StepPosition::JumpBoth => 3,
            });
        }
        Some(Easing::PiecewiseLinear(stops)) => {
            out.extend([3, stops.len() as u32]);
            for s in stops {
                f(out, s.input);
                f(out, s.output);
            }
        }
    }
}

/// Whether the reader can show these animated properties of `n` as CSS
/// does: a box's transform and opacity; an SVG element's opacity; a filled
/// circle's radius as a scale about its centre.
fn playable(
    kernel: &exact_kernel::Kernel,
    n: &exact_kernel::NodeRef<'_>,
    props: &[Property],
) -> bool {
    // What the host paints over the node's own (a press, a look: LLP 1061 D7,
    // LLP 1121 D8) is composed where the engine samples, so it stays there.
    if props.iter().any(|p| crate::host::press::paints_over(n, *p)) {
        return false;
    }
    if exact_kernel::svg::in_blended_scene(kernel, n) {
        return false;
    }
    if props.contains(&Property::Opacity) && in_header(kernel, n) {
        return false;
    }
    let s = n.style;
    let svg = n.node_type.is_svg_element();
    let served = |p: &Paint| matches!(p, Paint::Url(..));
    let turns = props
        .iter()
        .any(|p| matches!(p, Property::Translate | Property::Scale | Property::Rotate));
    if (!svg || turns) && exact_kernel::motion::rotation_needs_sampling(s)
        || !svg && s.translate_z != 0.0
    {
        return false;
    }
    if svg {
        // The scene keeps an animated element's transform in parts about its
        // origin; a non-scaling stroke would scale, a clip or effect would not
        // move, and a blend reads the backdrop, which a layer does not hold.
        let moves = props
            .iter()
            .any(|p| matches!(p, Property::Cx | Property::Cy));
        if !s.filter.is_none()
            || s.mix_blend_mode != exact_kernel::MixBlendMode::Normal
            || s.rare.svg_mask.url().is_some()
            || s.rare.clip_path.url().is_some()
            || s.rare.clip_path.has_path()
            || served(&s.fill)
            || served(&s.stroke)
            || (turns && s.vector_effect == exact_kernel::VectorEffect::NonScalingStroke)
        {
            return false;
        }
        let point = |d: Dimension| matches!(d, Dimension::Points(_));
        // A circle's centre is a translation of its drawing, when its centre
        // is a length; not with a turn (two pivots).
        if moves
            && (n.node_type != NodeType::SvgCircle
                || turns
                || !point(s.cx.clone())
                || !point(s.cy.clone()))
        {
            return false;
        }
        // A radius scales the whole drawing: a fill alone. A dash offset is one
        // stroked path's phase; the two in one layer would scale the dash.
        if props.contains(&Property::R) {
            return n.node_type == NodeType::SvgCircle
                && !turns
                && matches!(s.stroke, Paint::None)
                && !props.contains(&Property::StrokeDashoffset)
                && matches!(s.r, Dimension::Points(r) if r > 0.0);
        }
        if props.contains(&Property::StrokeDashoffset) {
            return !turns && n.node_type.is_svg_shape() && !matches!(s.stroke, Paint::None);
        }
        return true;
    }
    !props.contains(&Property::R)
}

/// Whether an element is inside a `<header>` (LLP 1075.003 §9.10): a projected
/// top app bar paints its heading and subtitle at their sampled opacity, so
/// transitions and keyframes inside `<header>` stay sampled rather than
/// lowering to a page layer the bar hides.
fn in_header(kernel: &exact_kernel::Kernel, n: &exact_kernel::NodeRef<'_>) -> bool {
    let mut up = n.parent;
    while let Some(a) = up.and_then(|id| kernel.node(id)) {
        if a.props.str(exact_kernel::PropId::SemanticTag) == Some("header") {
            return true;
        }
        up = a.parent;
    }
    false
}

fn has_active_transform_motion(
    played: &std::collections::HashMap<u64, Vec<(Property, exact_motion::PlayedTransition)>>,
    engine: &exact_motion::Engine,
    node: u64,
) -> bool {
    played.get(&node).is_some_and(|t| {
        t.iter()
            .any(|(p, _)| matches!(p, Property::Translate | Property::Scale | Property::Rotate))
    }) || [Property::Translate, Property::Scale, Property::Rotate]
        .into_iter()
        .any(|p| engine.is_active(node, p))
}

#[cfg(test)]
mod timeline_reclaim_tests {
    use crate::{presenter::PainterChoice, Presenter};
    use std::path::PathBuf;

    #[test]
    fn reclaim_timeline_bound_clears_lowered_mask_after_layout_binds_scroll_timeline() {
        const SRC: &str = r#"keyframes fade
  from opacity=0.2
  to opacity=1
component App
  view
    scroll width=200 height=200
      box testId="target" width=100 height=400 animation-name="fade" animation-duration="1s" animation-timeline="scroll()"
"#;
        let (mut p, error) = Presenter::boot_with(
            &crate::test_plan(SRC),
            (),
            (200., 200.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        p.host_mut().lowering = true;
        let key = p.host().kernel().find_by_test_id("target")[0];
        // Even if an animation was optimistically lowered before layout bound its scroll timeline,
        // `reclaim_timeline_bound()` reclaims it so Rust samples the timeline-driven value.
        let node = ((key.generation as u64) << 32) | (key.index as u64);
        assert!(p.host().engine.timeline_bound(node));
        p.host_mut().lowered.insert(node, 1);
        p.host_mut().engine.set_node_sampled(node, false);
        assert!(p.host_mut().reclaim_timeline_bound());
        assert_eq!(p.host().lowered_mask(key), 0);
    }
}
