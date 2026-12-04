//! Numeric host seam for an opt-in viewport collection. Coordinates are logical
//! CSS pixels/points, relative to the list's content origin (excluding padding).
use exact_kernel::ViewId;
use exact_plan::bytes::{Reader, Writer};

/// Candidates from one accepted geometry report. The second edge may run only
/// after a pure no-op first action. State changes defer it until settlement.
pub struct CollectionEdges {
    /// The edge reached first.
    pub first: exact_plan::EventKind,
    /// Whether `reachend` follows when the first edge's action changes nothing.
    pub end_after_noop: bool,
}

/// A mounted item's measured main-axis extent: a data wrapper's border
/// box, or a fixed item's occupied flow extent, using its published epoch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowMeasurement {
    /// Data wrapper view or fixed measurement identity, never a data key.
    pub view: ViewId,
    /// Epoch copied from the snapshot used for this layout.
    pub epoch: u64,
    /// Finite nonnegative measured extent along the main axis.
    pub size: f64,
}
/// Facts from the actual nested scrollport. Never use the window's size instead.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionFeedback {
    /// List view; view IDs are never reused during a runner lifetime.
    pub view: ViewId,
    /// Snapshot revision these facts describe.
    pub revision: u64,
    /// Monotonically increasing host scroll/layout sequence.
    pub scroll_sequence: u64,
    /// Actual offset from the content origin after authored padding, before
    /// any fixed lead, clamped past rubber-banding: `scrollTop` less that padding for
    /// a vertical list. Negative while the port is in that padding, down to
    /// it (`scrollTop` 0, LLP 1010 §6.9).
    pub offset: f64,
    /// Actual inner scrollport size on the main axis.
    pub port_main: f64,
    /// Actual inner scrollport size on the cross axis.
    pub port_cross: f64,
    /// The rows' available cross size, after content padding and any
    /// scrollbar reservation: a vertical list's row width.
    pub cross: f64,
    /// The main-axis padding before the first row and after the last, as
    /// the host laid it out: the room `offset` counts past and the scroll
    /// range runs into (LLP 1010 §6.9). Signed: a scroller's content inset
    /// (LLP 1123 D14) lies in it, and a negative one takes room away, so a
    /// negative leading padding keeps the port past the first row's start.
    pub padding: [f64; 2],
    /// Mounted data wrappers and both fixed items, when present.
    pub measurements: Vec<RowMeasurement>,
    /// Focused authored descendant; pins at most its containing row.
    pub focus_view: Option<ViewId>,
    /// Active interaction descendant; pins at most one additional row.
    pub interaction_view: Option<ViewId>,
}
/// What one report may build beyond the rows it owes (LLP 1050.000 §6).
/// The host owns time: it turns its slice into `limit` from measured cost.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CollectionFill {
    /// The scrollport's velocity, logical px/s, positive toward the end.
    /// Leads the window in the direction of travel.
    pub velocity: f64,
    /// Rows this report may create beyond the owed set (visible and pinned
    /// rows), and a bound on the rows it retires. `None` is unlimited.
    pub limit: Option<u32>,
    /// An ancestor list is being dragged, flung or wheeled (LLP 1070 F2).
    /// Carried on the wire from version 3; nesting reads it.
    pub ancestor_moving: bool,
    /// Build only (LLP 1072 §5): a report the host commits off its main
    /// thread creates rows and destroys none. Rows the window no longer
    /// wants stay mounted and no edge action runs; the report is `pending`,
    /// and the host's next report, made where it applies, settles both.
    /// Refused with a new port, width or pin: those reports are immediate.
    pub create_only: bool,
    /// Retire only (LLP 1072 §5): the report builds what it owes and no
    /// optional row, retires within `limit` as a slice does, and runs edge
    /// actions. The immediate report after a build-only one.
    pub no_build: bool,
    /// With a velocity, the window keeps half a viewport behind its
    /// travel instead of a whole one. For a host that leads its window far
    /// and waits for its passes (the rows behind then pile up to two and a
    /// half viewports before a pass retires them), and whose travel turns
    /// only through a report without a velocity, which builds the side it
    /// turned to. Carried on the wire as flag bit 3.
    pub lean: bool,
    /// The window keeps two viewports behind its travel and on each side at
    /// rest, not one, and holds rows for a rebind a viewport past that. For a
    /// host whose rows are costly to build and cheap to keep (a desktop's):
    /// a trackpad's turn then builds at most one viewport of rows. Carried
    /// on the wire as flag bit 9.
    pub deep: bool,
    /// A glimpse: travel that crosses a viewport or more each frame (a
    /// scroll indicator dragged, a long animated scroll) shows rows none
    /// before it showed every frame, more than a frame can build. The
    /// report builds at most `limit` of the rows that show, those nearest
    /// the middle of the viewport, and no row past them; the rest of what
    /// shows stays unbuilt and the report `pending` until one without it.
    /// Carried on the wire as flag bit 4.
    pub glimpse: bool,
    /// The reader's scroll is under way and a jump would not end it: a
    /// drag's, a wheel's or a key's motion, the momentum after, or a live
    /// scroll, on a host whose platform carries momentum on through a
    /// programmatic scroll (browsers, AppKit). A `scrollIntoView` made
    /// meanwhile waits for it to end (LLP 1070.000 §2.6). A host whose jump
    /// ends the momentum (UIKit, Android's reader) never sets it. Flag bit 5.
    pub scrolling: bool,
    /// The reader began a gesture on the port (a touch, a press, or a wheel
    /// where the host tells a new one from momentum) since the host learnt
    /// of the list's `scrollIntoView`, or moved the port after its
    /// admission: it cancels the request (§2.5). Flag bit 6.
    pub gesture: bool,
    /// The host is animating a smooth correction: the offset it reports is
    /// where the animation is headed (LLP 1070.000 §11), so a request is not
    /// done until it has landed. Flag bit 7.
    pub animating: bool,
    /// Actual port offset for first-reveal animations when `offset` plans
    /// the window at a smooth scroll's destination (LLP 1055 D13).
    /// `None` uses the report's offset and subsequent anchor corrections.
    pub view_offset: Option<f64>,
    /// The report is part of a person's act (LLP 1123 D6): the edges it reaches are the act's
    /// dispatches and carry its lineage. Not carried on the wire, so a report decoded from
    /// bytes carries none.
    pub act: bool,
    /// Continue realizing newly visible rows exposed after post-layout
    /// `measure_laid_out_rows` shrank estimated heights in the same host turn.
    /// Not carried on the wire.
    pub continue_visible: bool,
}
/// A mounted row; unmounted keys and records never cross the host seam.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionRow {
    /// Noninteractive wrapper, measured as one flow root.
    pub view: ViewId,
    /// Authored root within the wrapper.
    pub root: ViewId,
    /// Zero-based logical item position.
    pub index: usize,
    /// Logical start on the main axis, including estimated sizes before
    /// this item.
    pub start: f64,
    /// Current measured size or provisional estimate.
    pub size: f64,
    /// Copy verbatim into feedback; changes on remount, width/content changes.
    pub epoch: u64,
    /// Whether the estimate has been confirmed in this epoch.
    pub measured: bool,
}
/// An always-mounted item around the data rows. Its identity is for
/// measurement and anchoring only; its authored roots remain list children.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionFixed {
    /// Measurement identity, outside the kernel view tree.
    pub view: ViewId,
    /// Authored root views, in sibling order, without a wrapper.
    pub roots: Vec<ViewId>,
    /// Excluded from accessibility until the window reaches the last data row.
    pub hidden: bool,
    /// Indexed extent along the main axis.
    pub size: f64,
}
/// Apply only if the host has not advanced beyond `scroll_sequence`, unless
/// it is relative (`from`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnchorCorrection {
    /// Scroll sequence whose anchor was preserved.
    pub scroll_sequence: u64,
    /// Corrected content-relative offset on the main axis: negative in the
    /// padding before the first row (an authored `scrollIntoView` down to
    /// `scrollTop` 0, LLP 1010 §6.9; a short list's end), and past the end
    /// while a finger or a fling holds the list there.
    pub offset: f64,
    /// An anchor's correction: the offset the anchor was taken at, so
    /// `offset - from` is how far the content before it moved. A host may
    /// add that to the offset it has now, whatever it sampled since, in the
    /// frame that lays the moved rows out (a fling keeps its velocity).
    /// None: an authored position (a restore, `scrollIntoView`), absolute.
    pub from: Option<f64>,
    /// Animate to `offset` with the platform's scroll animation (a smooth
    /// `scrollIntoView`, or a `scroll-behavior: smooth` list following its
    /// end), rather than set it (LLP 1070.000 §6.2). Absolute only.
    pub smooth: bool,
    /// Anchor this correction to the host's live scroll end rather than a
    /// fixed coordinate, for an end-following list not past its end.
    pub to_end: bool,
}
/// The axis a collection scrolls on, fixed when it is created from its
/// list's style (LLP 1070 H1): `display: block` is vertical, `display:
/// flex` (a `row`) horizontal. JSON names it as CSS's `scroll-snap-type`
/// and `overscroll-behavior-x` do: `y` or `x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListAxis {
    /// Rows stack top to bottom; the main axis is `y`.
    #[default]
    Vertical,
    /// Items run left to right; the main axis is `x`.
    Horizontal,
}
impl ListAxis {
    /// `y` or `x`, as CSS names an axis.
    pub fn name(self) -> &'static str {
        match self {
            ListAxis::Vertical => "y",
            ListAxis::Horizontal => "x",
        }
    }
}
/// Measured coverage and edge bands for quiet host travel (LLP 1171 D21).
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionWindow {
    /// Contiguous measured coverage containing the last reported port.
    pub built: [f64; 2],
    /// End of the earliest unpinned row and start of the latest.
    pub retire: [f64; 2],
    /// A port crossing these bounds overlaps a row awaiting first reveal.
    pub reveal: [f64; 2],
    /// End of the first item and start of the last, including item gaps.
    pub edges: [f64; 2],
    /// Resolved reach margins, before the velocity lead.
    pub margin: [f64; 2],
    /// Handler bits 0/1 and armed bits 2/3, start then end.
    pub mask: u8,
    /// Seconds of travel added to the edge band.
    pub lead_seconds: f64,
    /// Maximum additional edge lead, in points.
    pub max_lead: f64,
}

/// Current O(mounted rows) host metadata, separate from the ordinary kernel ops.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionSnapshot {
    /// List view and collection identity for this runner lifetime.
    pub view: ViewId,
    /// The main axis: what `offset`, `start`, `size` and the extent measure.
    pub axis: ListAxis,
    /// The outer list whose mounted row holds this one (LLP 1070 G3).
    pub parent: Option<ViewId>,
    /// It started where a kept position said (LLP 1070 §4.2).
    pub restored: bool,
    /// It has shown its settled first rows: a change to it may move them (LLP 1010 §6.12).
    pub live: bool,
    /// Still opening at its end (`scroll-start="end"`, LLP 1010 §6.5): the host
    /// keeps the port at its laid-out end until the opening settles.
    pub at_end: bool,
    /// A `scrollIntoView` is under way (LLP 1070.000): its corrections are
    /// authored moves, which a host applies whatever it has sampled since,
    /// until the reader's own input takes the port over.
    pub seeking: bool,
    /// A `scrollIntoView` waits for the reader's scroll to end, or for a
    /// report of where the port is (LLP 1070.000 §2.6): it moves nothing
    /// yet, and the port's motion is the reader's travel. A host reports a
    /// gesture begun since it learnt of it.
    pub waiting: bool,
    /// The requests begun on this list, counted: the latest one's number.
    /// The JSON writes it as `request` while that request is under way
    /// (`seeking` or `waiting`), and a host reports a gesture begun since it
    /// learnt of this one, not of the one before. It writes it as
    /// `lastRequest` once there has been one, under way or ended: a host
    /// tells from it whether a handler asked for a row since an input (the
    /// selected tab's scroll to the top gives way to one its press made,
    /// LLP 1070.000 §2.6).
    pub request: u64,
    /// Monotonic revision; old feedback cannot mutate a newer snapshot.
    pub revision: u64,
    /// Last accepted host sequence.
    pub scroll_sequence: u64,
    /// Logical item count, including unmounted rows.
    pub count: usize,
    /// Measured plus estimated full content extent on the main axis.
    pub total_extent: f64,
    /// Only live wrappers, in logical order, including at most two pinned
    /// rows and, where rows are rebound, the few held past the window for
    /// the rows it needs next (LLP 1078).
    pub rows: Vec<CollectionRow>,
    /// Lead then trail, or empty for a list without fixed content.
    pub fixed: Vec<CollectionFixed>,
    /// Optional anchor correction; consume at most once per revision.
    pub correction: Option<AnchorCorrection>,
    /// A limited report left window rows unbuilt or rows past the window
    /// mounted: the host owes another report, even with unchanged facts.
    pub pending: bool,
    /// None while geometry or an unmeasured row prevents quiet travel.
    pub window: Option<CollectionWindow>,
}
/// Malformed or nonfinite host feedback. Stale valid feedback is ignored instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackError;

impl CollectionFeedback {
    /// [`CollectionFeedback::encode_with`] an unlimited, motionless fill.
    pub fn encode(&self) -> Result<Vec<u8>, FeedbackError> {
        self.encode_with(CollectionFill::default())
    }
    /// Portable LE wire version 4 (LLP 1070 H1): u32 version, u32 view, u64
    /// revision, u64 sequence, f64 offset/port_main/port_cross/cross, f64
    /// padding start/end (LLP 1010 §6.9), u32
    /// focus and interaction (zero means none), f64 velocity, u32 limit
    /// (`u32::MAX` means none), u32 flags (bit 0: an ancestor list is
    /// moving; bit 1: build only; bit 2: retire only; bit 3: lean; bit 4: a glimpse; bit 5: the reader is scrolling;
    /// bit 6: a gesture since the request; bit 7: a smooth correction animates; bit 8: a view offset follows the rows),
    /// u32 count, then count × (u32 wrapper, u64 epoch, f64 size), then
    /// the optional f64 actual view offset.
    /// Main and cross are the list's axes. No keys, strings, or JSON parsing.
    pub fn encode_with(&self, fill: CollectionFill) -> Result<Vec<u8>, FeedbackError> {
        self.validate_with_fill(fill)?;
        if fill.limit == Some(u32::MAX) {
            return Err(FeedbackError);
        }
        let mut w = Writer::default();
        w.u32(4);
        w.u32(self.view);
        w.u64(self.revision);
        w.u64(self.scroll_sequence);
        for n in [self.offset, self.port_main, self.port_cross, self.cross] {
            w.f64(n);
        }
        w.f64(self.padding[0]);
        w.f64(self.padding[1]);
        w.u32(self.focus_view.unwrap_or(0));
        w.u32(self.interaction_view.unwrap_or(0));
        w.f64(fill.velocity);
        w.u32(fill.limit.unwrap_or(u32::MAX));
        if (fill.create_only && fill.no_build)
            || (fill.glimpse && (fill.create_only || fill.limit.is_none()))
        {
            return Err(FeedbackError);
        }
        w.u32(
            u32::from(fill.ancestor_moving)
                | u32::from(fill.create_only) << 1
                | u32::from(fill.no_build) << 2
                | u32::from(fill.lean) << 3
                | u32::from(fill.deep) << 9
                | u32::from(fill.glimpse) << 4
                | u32::from(fill.scrolling) << 5
                | u32::from(fill.gesture) << 6
                | u32::from(fill.animating) << 7
                | u32::from(fill.view_offset.is_some()) << 8,
        );
        w.u32(
            self.measurements
                .len()
                .try_into()
                .map_err(|_| FeedbackError)?,
        );
        for row in &self.measurements {
            w.u32(row.view);
            w.u64(row.epoch);
            w.f64(row.size);
        }
        if let Some(offset) = fill.view_offset {
            w.f64(offset);
        }
        Ok(w.into_vec())
    }
    /// The facts of [`CollectionFeedback::decode_with_fill`].
    pub fn decode(bytes: &[u8]) -> Result<Self, FeedbackError> {
        Self::decode_with_fill(bytes).map(|(facts, _)| facts)
    }
    /// Decode once in the common runner layer. Reject trailing/truncated bytes,
    /// duplicate wrappers, zero identities, and invalid numbers before mutation.
    pub fn decode_with_fill(bytes: &[u8]) -> Result<(Self, CollectionFill), FeedbackError> {
        let (facts, fill) = Self::decode_packet(bytes)?;
        facts.validate_with_fill(fill)?;
        Ok((facts, fill))
    }

    /// Decode the packet structure, retaining its view for geometry diagnostics.
    pub(crate) fn decode_packet(bytes: &[u8]) -> Result<(Self, CollectionFill), FeedbackError> {
        let mut r = Reader::new(bytes);
        (|| -> Result<(Self, CollectionFill), exact_plan::PlanError> {
            if r.u32()? != 4 {
                return Err(exact_plan::PlanError::BadCount(0));
            }
            let view = r.u32()?;
            let revision = r.u64()?;
            let scroll_sequence = r.u64()?;
            let offset = r.f64()?;
            let port_main = r.f64()?;
            let port_cross = r.f64()?;
            let cross = r.f64()?;
            let padding = [r.f64()?, r.f64()?];
            let focus = r.u32()?;
            let interaction = r.u32()?;
            let velocity = r.f64()?;
            let limit = r.u32()?;
            let flags = r.u32()?;
            // A glimpse is built where it applies, and bounded.
            if flags > 1023
                || flags & 6 == 6
                || (flags & 16 != 0 && (flags & 2 != 0 || limit == u32::MAX))
            {
                return Err(exact_plan::PlanError::BadCount(flags));
            }
            let mut fill = CollectionFill {
                velocity,
                limit: (limit != u32::MAX).then_some(limit),
                ancestor_moving: flags & 1 != 0,
                create_only: flags & 2 != 0,
                no_build: flags & 4 != 0,
                lean: flags & 8 != 0,
                deep: flags & 512 != 0,
                glimpse: flags & 16 != 0,
                scrolling: flags & 32 != 0,
                gesture: flags & 64 != 0,
                animating: flags & 128 != 0,
                view_offset: None,
                act: false,
                continue_visible: false,
            };
            let count = r.u32()? as usize;
            if count
                .checked_mul(20)
                .and_then(|n| n.checked_add(if flags & 256 != 0 { 8 } else { 0 }))
                != Some(r.remaining())
            {
                return Err(exact_plan::PlanError::BadCount(count as u32));
            }
            let mut measurements = Vec::with_capacity(count);
            for _ in 0..count {
                measurements.push(RowMeasurement {
                    view: r.u32()?,
                    epoch: r.u64()?,
                    size: r.f64()?,
                });
            }
            if flags & 256 != 0 {
                fill.view_offset = Some(r.f64()?);
            }
            let facts = Self {
                view,
                revision,
                scroll_sequence,
                offset,
                port_main,
                port_cross,
                cross,
                padding,
                measurements,
                focus_view: (focus != 0).then_some(focus),
                interaction_view: (interaction != 0).then_some(interaction),
            };
            Ok((facts, fill))
        })()
        .map_err(|_| FeedbackError)
    }

    pub(crate) fn validate_with_fill(&self, fill: CollectionFill) -> Result<(), FeedbackError> {
        self.validate()?;
        if !fill.velocity.is_finite()
            || fill
                .view_offset
                .is_some_and(|n| !n.is_finite() || n.abs() > f32::MAX as f64)
        {
            return Err(FeedbackError);
        }
        Ok(())
    }
    pub(crate) fn validate(&self) -> Result<(), FeedbackError> {
        let valid = |n: f64| n.is_finite() && n >= 0.0 && n <= f32::MAX as f64;
        if self.view == 0
            || self.focus_view == Some(0)
            || self.interaction_view == Some(0)
            || ![self.offset, self.padding[0], self.padding[1]]
                .into_iter()
                .all(|n| n.is_finite() && n.abs() <= f32::MAX as f64)
            || ![self.port_main, self.port_cross, self.cross]
                .into_iter()
                .all(valid)
        {
            return Err(FeedbackError);
        }
        let mut seen = std::collections::BTreeSet::new();
        for row in &self.measurements {
            if row.view == 0 || !valid(row.size) || !seen.insert(row.view) {
                return Err(FeedbackError);
            }
        }
        Ok(())
    }
}

/// Array for existing host batch envelopes. Contains no keys or application text.
/// Revisions, scroll sequences, and row epochs are decimal strings to preserve
/// all u64 values in JavaScript; view IDs, counts, and indices remain numbers.
pub fn snapshots_json(snapshots: &[CollectionSnapshot]) -> String {
    use std::fmt::Write;
    let mut out = String::from("[");
    for (i, c) in snapshots.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, "{{\"view\":{},\"axis\":\"{}\",", c.view, c.axis.name()).unwrap();
        if let Some(parent) = c.parent {
            write!(out, "\"parent\":{parent},").unwrap();
        }
        if c.restored {
            out.push_str("\"restored\":true,");
        }
        if c.live {
            out.push_str("\"live\":true,");
        }
        if c.at_end {
            out.push_str("\"atEnd\":true,");
        }
        if c.seeking {
            out.push_str("\"seeking\":true,");
        }
        if c.waiting {
            out.push_str("\"waiting\":true,");
        }
        if c.seeking || c.waiting {
            write!(out, "\"request\":{},", c.request).unwrap();
        }
        if c.request > 0 {
            write!(out, "\"lastRequest\":{},", c.request).unwrap();
        }
        if let Some(w) = &c.window {
            write!(out, "\"window\":{{\"built\":[{},{}],\"retire\":[{},{}],\"reveal\":[{},{}],\"edges\":[{},{}],\"margin\":[{},{}],\"mask\":{},\"leadSeconds\":{},\"maxLead\":{}}},",
                exact_num::Shortest(w.built[0]), exact_num::Shortest(w.built[1]),
                exact_num::Shortest(w.retire[0]), exact_num::Shortest(w.retire[1]),
                exact_num::Shortest(w.reveal[0]), exact_num::Shortest(w.reveal[1]),
                exact_num::Shortest(w.edges[0]), exact_num::Shortest(w.edges[1]),
                exact_num::Shortest(w.margin[0]), exact_num::Shortest(w.margin[1]),
                w.mask, exact_num::Shortest(w.lead_seconds), exact_num::Shortest(w.max_lead)).unwrap();
        }
        if !c.fixed.is_empty() {
            out.push_str("\"fixed\":[");
            for (i, fixed) in c.fixed.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write!(
                    out,
                    "{{\"view\":{},\"roots\":{:?},\"size\":{},\"epoch\":\"1\",\"hidden\":{}}}",
                    fixed.view,
                    fixed.roots,
                    exact_num::Shortest(fixed.size),
                    fixed.hidden
                )
                .unwrap();
            }
            out.push_str("],");
        }
        write!(out, "\"revision\":\"{}\",\"scrollSequence\":\"{}\",\"count\":{},\"totalExtent\":{},\"rows\":[", c.revision, c.scroll_sequence, c.count, exact_num::Shortest(c.total_extent)).unwrap();
        for (i, row) in c.rows.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write!(out, "{{\"view\":{},\"root\":{},\"index\":{},\"start\":{},\"size\":{},\"epoch\":\"{}\",\"measured\":{}}}", row.view, row.root, row.index, exact_num::Shortest(row.start), exact_num::Shortest(row.size), row.epoch, row.measured).unwrap();
        }
        write!(out, "],\"pending\":{},\"correction\":", c.pending).unwrap();
        if let Some(correction) = c.correction {
            write!(
                out,
                "{{\"scrollSequence\":\"{}\",\"offset\":{}",
                correction.scroll_sequence,
                exact_num::Shortest(correction.offset)
            )
            .unwrap();
            if let Some(from) = correction.from {
                write!(out, ",\"from\":{}", exact_num::Shortest(from)).unwrap();
            }
            if correction.smooth {
                out.push_str(",\"smooth\":true");
            }
            if correction.to_end {
                out.push_str(",\"toEnd\":true");
            }
            out.push('}');
        } else {
            out.push_str("null");
        }
        out.push('}');
    }
    out.push(']');
    out
}

impl CollectionSnapshot {
    /// This snapshot as the common camelCase host JSON object.
    pub fn json(&self) -> String {
        let array = snapshots_json(std::slice::from_ref(self));
        array[1..array.len() - 1].to_owned()
    }
    /// Append this snapshot to an existing host batch envelope.
    pub fn write_json(&self, out: &mut String) {
        out.push_str(&self.json());
    }
}
