//! Source eligibility for the centered-fill Translate/Scale photo trial
//! and 1-axis confined transform drags (LLP 1057.001 §4, expo/exact#2534).
use crate::{
    BoxSizing, Dimension, Display, Kernel, NodeKey, NodeType, Overflow, PropId, StyleProps,
};
pub use exact_motion::{TransformClamp, TransformDragAxis, TransformDragBounds};

/// The authored drag bounds invert or cannot resolve at the target's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTransformDragBounds;

/// One coherent, generation-checked authored transform binding.
///
/// This proves source eligibility only. Hosts separately validate current
/// centered-fill geometry, coordinate mapping, presentation and both hold tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransformDragBinding {
    /// The authored input surface.
    pub handle: NodeKey,
    /// Its unique strict ancestor named by `transformDragFor`.
    pub target: NodeKey,
    /// The target's immediate clipping parent, never an inferred view ID.
    pub clip: NodeKey,
    /// Permitted drag axes (`Both`, `X`, or `Y`), authored on `target`.
    pub axis: TransformDragAxis,
    /// Optional `<min> <max>` CSS `<length-percentage>` bounds along `axis`,
    /// authored on `target` (requires `axis != Both`).
    pub bounds: Option<TransformDragBounds>,
}

impl TransformDragBinding {
    /// Whether this binding shares the same `(handle, target, clip)` node keys
    /// as `other` (used when comparing wire packets that carry node keys alone).
    pub fn same_nodes(self, other: Self) -> bool {
        self.handle == other.handle && self.target == other.target && self.clip == other.clip
    }

    /// Resolve a [`TransformClamp`] against the target's border-box dimensions
    /// `[width, height]` at hold begin. Returns `Ok(None)` if `axis == Both`.
    /// Returns [`InvalidTransformDragBounds`] if the bounds invert or fail to resolve.
    pub fn resolve_clamp(
        self,
        width: f64,
        height: f64,
    ) -> Result<Option<TransformClamp>, InvalidTransformDragBounds> {
        if !self.axis.is_confined() {
            return Ok(None);
        }
        let extent = match self.axis {
            TransformDragAxis::X => width,
            TransformDragAxis::Y => height,
            TransformDragAxis::Both => return Ok(None),
        };
        let range = match self.bounds {
            Some(bounds) => Some(bounds.resolve(extent).ok_or(InvalidTransformDragBounds)?),
            None => None,
        };
        Ok(Some(TransformClamp {
            axis: self.axis,
            range,
        }))
    }
}

impl Kernel {
    /// Resolve a fixed centered-fill photo binding in O(depth), without a registry.
    ///
    /// The full path must be attached, displayed, enabled and non-inert. Every
    /// matching ancestor counts toward ambiguity, including ineligible ones.
    /// Target authoring is a full-size border-box View with positive uniform
    /// scale, pixel translation and no rotation. Its direct View parent clips
    /// both axes. Both boxes have zero effective border/padding; the target also
    /// has zero margins and no authored positional displacement. All other path
    /// nodes have identity transforms. No `testId`/`nativeId` lookup participates.
    ///
    /// Host geometry must still prove coincident centers and fill after layout,
    /// and reject active/held ancestor presentation transforms. A source proof
    /// alone does not admit a physical hold or publish measurement feedback.
    pub fn transform_drag_binding(&self, handle: NodeKey) -> Option<TransformDragBinding> {
        let node = self.node_by_key(handle)?;
        let name = node.props.str(PropId::TransformDragFor)?;
        if name.is_empty() {
            return None;
        }
        let arena = self.arena();
        let mut slot = handle.index;
        let mut target = None;
        loop {
            let props = arena.props(slot);
            let s = arena.style(slot);
            if s.display == Display::None
                || props.bool(PropId::Inert) == Some(true)
                || props.bool(PropId::Disabled) == Some(true)
            {
                return None;
            }
            let matching = slot != handle.index && props.str(PropId::Id) == Some(name);
            if matching {
                if target.is_some() {
                    return None;
                }
                target = Some(arena.key(slot));
            }
            if s.rotate != 0.0
                // Pixel translation only: a percentage moves with the box.
                || s.translate_percent.x != 0.0
                || s.translate_percent.y != 0.0
                || !s.translate.x.is_finite()
                || !s.translate.y.is_finite()
                || !s.scale.x.is_finite()
                || !s.scale.y.is_finite()
                || s.scale.x <= 0.0
                || s.scale.x != s.scale.y
                || (!matching
                    && (s.scale.x != 1.0 || s.translate.x != 0.0 || s.translate.y != 0.0))
            {
                return None;
            }
            if arena.is_root(slot) {
                break;
            }
            slot = arena.parent(slot)?;
        }
        let target = target?;
        let clip = arena.key(arena.parent(target.index)?);
        let target_style = arena.effective_style(target.index);
        let clip_style = arena.effective_style(clip.index);
        let (s, p) = (&*target_style, &*clip_style);
        if arena.node_type(target.index) != NodeType::View
            || arena.is_inline_run(target.index)
            || arena.node_type(clip.index) != NodeType::View
            || arena.is_inline_run(clip.index)
            || s.width != Dimension::Percent(100.0)
            || s.height != Dimension::Percent(100.0)
            || s.box_sizing != BoxSizing::BorderBox
            || !s.transform_origin.centred()
            || !zero_insets(s)
            || !zero_insets(p)
            || ![
                s.margin_top.clone(),
                s.margin_right.clone(),
                s.margin_bottom.clone(),
                s.margin_left.clone(),
            ]
            .into_iter()
            .all(zero)
            || ![
                s.top.clone(),
                s.right.clone(),
                s.bottom.clone(),
                s.left.clone(),
            ]
            .into_iter()
            .all(|v| v == Dimension::Auto || zero(v))
            || p.overflow_x != Overflow::Hidden
            || p.overflow_y != Overflow::Hidden
        {
            return None;
        }
        let target_props = arena.props(target.index);
        let axis = match target_props.str(PropId::TransformDragAxis) {
            None => TransformDragAxis::Both,
            Some(s) => TransformDragAxis::parse(s)?,
        };
        let bounds = match target_props.str(PropId::TransformDragBounds) {
            None => None,
            Some(s) => {
                if !axis.is_confined() {
                    return None;
                }
                Some(TransformDragBounds::parse(s)?)
            }
        };
        Some(TransformDragBinding {
            handle,
            target,
            clip,
            axis,
            bounds,
        })
    }
}

fn zero(v: Dimension) -> bool {
    matches!(v, Dimension::Points(0.0) | Dimension::Percent(0.0))
}

fn zero_insets(s: &StyleProps) -> bool {
    // A negative padding lays out as zero.
    let none = |v: Dimension| {
        zero(v.clone()) || matches!(v, Dimension::Points(p) | Dimension::Percent(p) if p < 0.0)
    };
    [
        s.padding_top.clone(),
        s.padding_right.clone(),
        s.padding_bottom.clone(),
        s.padding_left.clone(),
    ]
    .into_iter()
    .all(none)
        && s.border_widths().into_iter().all(|v| v == 0.0)
}
