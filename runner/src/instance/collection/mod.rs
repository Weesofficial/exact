//! Bounded keyed row realization, driven by actual nested-scrollport feedback.
//! @ref LLP 1010 §6 / LLP 1041 §8. No historical instance or row-state cache.
mod api;
mod depth;
mod fixed;
mod index;
mod inset;
mod into_view;
mod keep;
mod laid_out;
mod nest;
mod reach;
mod recalled;
mod replacement;
pub(super) use replacement::ListReading;
mod rekey;
mod reorder;
pub(crate) use reorder::Offsets;
mod reorder_group;
#[cfg(test)]
mod reorder_tests;
mod reuse;
mod sections;
pub(crate) mod shown;
mod sizing;
mod snap;
use depth::*;
use shown::in_collection_row;
mod start;
mod state;
#[cfg(test)]
mod tests;
mod text;
mod traversal;
pub(crate) mod views;
mod within;
pub(super) mod work;
use super::*;
pub use crate::list_api::*;
use exact_kernel::PropId;
use exact_plan::EventKind;
use index::{MeasurementToken, SizeIndex};
use sizing::Sizing;
pub(super) use state::{create_state, update_state};
pub(super) use traversal::{collections_json, invalidate_typography};

pub(super) struct DataUpdate<'a> {
    pub frames: &'a [Frame],
    pub follow: bool,
    pub smooth: bool,
    pub align_end: bool,
    pub keep: Option<&'a Value>,
    pub sizing: [Option<&'a Value>; 2],
    pub children: &'a [Child],
}

/// A collection's data update, through [`super::LISTS`] (LLP 1047.000 §9).
fn update_collection(
    c: &mut Collection,
    u: &mut Update<'_>,
    data: DataUpdate<'_>,
) -> Result<(), InstanceError> {
    let DataUpdate {
        frames,
        follow,
        smooth,
        align_end,
        keep,
        sizing,
        children,
    } = data;
    c.fixed_children(u, children)?;
    c.smooth = smooth;
    let align_changed = c.set_align_end(align_end);
    c.follow_end(follow);
    c.resize(u, frames, sizing[0], sizing[1])?;
    let remount = c.keep_mounted(keep);
    c.update_data(u, frames, false, remount)?;
    if align_changed {
        c.emit_children(u)?;
    }
    Ok(())
}

/// Travel the window leads by, past its viewport of overscan.
const LEAD_SECONDS: f64 = 0.25;
/// How far the window reaches past the viewport, before and after it:
/// [`keep_viewports`] each side, and toward the side the list travels, one
/// viewport and a quarter second of that travel more, up to three
/// viewports. A fill that leans keeps [`LEAN_BEHIND`] of a viewport on the
/// side it travels from.
fn lead(viewport: f64, fill: CollectionFill) -> [f64; 2] {
    let velocity = fill.velocity;
    let extra = travel_lead(viewport, velocity);
    let k = f64::from_bits(LEAD_SCALE.load(std::sync::atomic::Ordering::Relaxed));
    let behind = if fill.lean && velocity != 0.0 {
        viewport * LEAN_BEHIND
    } else {
        viewport * keep_viewports(fill)
    };
    if velocity > 0.0 {
        [behind * k, (viewport + extra) * k]
    } else if velocity < 0.0 {
        [(viewport + extra) * k, behind * k]
    } else {
        [behind * k, behind * k]
    }
}

/// How much farther than its overscan the window leads toward the side it
/// travels: a quarter second of travel, up to two viewports.
fn travel_lead(viewport: f64, velocity: f64) -> f64 {
    (velocity.abs() * LEAD_SECONDS).min(viewport * 2.0)
}

#[derive(Debug, Clone)]
struct Mounted {
    position: usize,
    ident: Rc<str>,
    wrapper: ViewId,
    epoch: u64,
    token: MeasurementToken,
    preview_target: Option<f64>,
    /// Hidden while a ghost stands for it (LLP 1094 D6).
    preview_hidden: bool,
    /// Its root says `display: none` in a list with a gap: its wrapper is
    /// no flex item either, so no gap is laid out around it (`sizing.rs`).
    undisplayed: bool,
    /// The position and count the wrapper last published (`aria-posinset`,
    /// `aria-setsize`), for hosts that select and copy across rows.
    published: (usize, usize),
    row: Row,
    /// Mounted out of the port and not shown since ([`shown`]).
    awaiting: bool,
    /// Past the window, kept for the next row it needs ([`reuse`]).
    held: bool,
}

// Both window publication paths share the sort, including under LTO.
#[inline(never)]
fn sort_mounted(rows: &mut [Mounted]) {
    rows.sort_by_key(|row| row.position);
}

#[derive(Debug, Clone)]
pub(crate) struct Collection {
    /// The app modes around the list (LLP 1121 D5): what a row it mounts
    /// later, on a report, is in.
    pub(crate) around: super::theme::Around,
    preview: Option<reorder::Preview>,
    pending_drops: Vec<reorder::PendingDrop>,
    /// The gap a grouped session opens here as its target (LLP 1094 D4).
    incoming: Option<reorder_group::Incoming>,
    /// The dragged row's identity while a ghost stands for it (D6).
    hidden: Option<String>,
    /// Emit preview offsets at once: the rows moved with them (D8).
    instant: bool,
    view: ViewId,
    node: NodesId,
    /// Fixed at creation from the list's style (LLP 1070 H1).
    axis: ListAxis,
    region: RegionsId,
    fixed: Option<fixed::Fixed>,
    index: SizeIndex,
    estimated_height: f64,
    /// Its estimate and gap as last read (`sizing.rs`); `estimated_height`
    /// is a row's extent before measurement, the gap after it included.
    sizing: Sizing,
    bootstrap_rows: usize,
    /// The list's literal size along its axis, when it declares one.
    declared_port: Option<f64>,
    items: Items,
    keys: Vec<Value>,
    /// Positions whose key repeats an earlier one, and which repeat.
    dups: BTreeMap<usize, u32>,
    string_keys: bool,
    mounted: Vec<Mounted>,
    any_awaiting: bool,
    slack_spacer: Option<(ViewId, f64)>,
    spacers: Vec<(ViewId, f64)>,
    children: Vec<ViewId>,
    revision: u64,
    /// Earliest revision sharing the current scroll coordinate space. Pure
    /// build-only fills (`create_only`, no measurements, no correction, same
    /// extent) advance `revision` without advancing `offset_revision`, so
    /// quiet mailbox travel emitted before main applies that fill still
    /// updates `g.offset` ahead of an intervening data update.
    offset_revision: u64,
    /// Moves only when the list's keys changed (an item put in, taken out or
    /// moved), never for its window, a measurement or a scroll: a host tells
    /// authored row moves from the list's own by it, with a row's own resize
    /// ([`Tree::collection_data`]).
    data_generation: u64,
    /// The unmounted sections' row kinds, computed only for a native table that asks.
    section_rows: RefCell<Option<Rc<[SectionRun]>>>,
    next_epoch: u64,
    zero_heights: std::collections::BTreeSet<String>,
    geometry: Option<CollectionFeedback>,
    correction: Option<AnchorCorrection>,
    follow_end: bool,
    /// Whether the list's current `scroll-behavior` asks the host to animate
    /// its end-follow corrections (LLP 1070.000 §11).
    smooth: bool,
    /// `align-content: end | flex-end` on a vertical list: realized via safe
    /// underflow slack outside [`SizeIndex`].
    align_end: bool,
    edge_handlers: [bool; 2],
    reorderable: bool,
    edge_armed: [bool; 2],
    /// Each edge's row when it last fired ([`Collection::disarm_edge`]).
    edge_fired: [Option<Rc<str>>; 2],
    /// A page landed before the first row: the start re-arms at the first
    /// report whose window is measured ([`Collection::page_before_start`]).
    start_owed: bool,
    /// `reachstart` fired, and neither a change to the rows nor the start
    /// re-arming has come since: rows put after a leading run at the top
    /// are its page ([`Collection::end_list_anchor`]).
    start_asked: bool,
    /// The last realization left window rows unbuilt or kept rows past it.
    pending: bool,
    /// The outer list whose row holds this one (LLP 1070 N1).
    parent: Option<ViewId>,
    /// Whether this list's rows can hold virtualized lists.
    nested: bool,
    /// Where in a row they can be (`nested` lists only).
    inner: Option<Rc<traversal::InnerSites>>,
    /// The pins inside its rows, as of a [`nest::PinEpoch`] count.
    inner_pins: std::cell::Cell<Option<(u64, [Option<ViewId>; 2])>>,
    /// Where its inner lists were when their rows left (Q1 as ruled).
    kept: nest::Kept,
    /// `scroll-restoration: manual`: the app keeps this list's position.
    manual: bool,
    /// This list started where a kept position said.
    restored: bool,
    /// That position, until a host reports one.
    restored_at: Option<nest::ReadingPosition>,
    /// A `scrollIntoView` under way (LLP 1070.000).
    target: Option<into_view::Target>,
    /// The last report said the reader's scroll is under way and a jump
    /// would not end it ([`CollectionFill::scrolling`]).
    scrolling: bool,
    /// The last report said the host animates a smooth correction
    /// ([`CollectionFill::animating`]).
    animating: bool,
    /// The last report's window was deep ([`CollectionFill::deep`]): what
    /// the runner realizes on its own (a data update, a pin change, new
    /// estimates) keeps the window the host asks for.
    deep: bool,
    /// The actual port, when reports plan a destination instead.
    view_offset: Option<f64>,
    /// A request ended or began while the host animated, which stops the
    /// animation where the port is: until a report says where, nothing
    /// anchors and a request waits.
    port_unknown: bool,
    /// The requests begun here, counted: a host tells a new one from the
    /// one before by it ([`CollectionSnapshot::request`]).
    request: u64,
    /// The latest request here and how it stands, for `state`.
    into_view_status: Option<(Rc<str>, IntoViewStatus)>,
    /// What the platform covers of the port at its start and end, where a row is not aligned.
    covered: [f64; 2],
    /// Where the window starts before the host reports: 0, a restored
    /// position, or the end.
    start_offset: f64,
    /// How far ahead of an edge it fires (`reach-margin`).
    reach: reach::Margin,
    /// The rows it keeps mounted wherever its window is (`keep-mounted`).
    keep: Vec<Rc<str>>,
    /// `scroll-start: end`, until the list has opened there.
    at_end: bool,
    /// `scroll-start: end`, for good: rows put before its window keep its
    /// last visible row (@ref LLP 1168.000 D1.2).
    opens_at_end: bool,
    /// Consecutive reports that said the port was travelling, while it opens.
    end_travel: u8,
    /// The followed end last sent as a correction (`start::at_target`).
    end_sent: f64,
    /// What a retiring row may be rebound to another item under (LLP 1078):
    /// `None` when no row of this list can be.
    reuse: Option<Rc<reuse::Reuse>>,
    /// Plan slot indices owned by this collection's row arm.
    row_slots: Vec<u32>,
    /// It has shown its settled first rows (`live`), recorded by the report, or the commit that measures its rows,
    /// that confirmed them.
    live: bool,
}
fn index_error(e: index::IndexError) -> InstanceError {
    InstanceError::collection(e.to_string())
}
fn invalid(message: &str) -> InstanceError {
    InstanceError::collection(message)
}
// Only valid scalar keys may carry the prior ordered uniqueness proof. Keep
// signed-zero changes on the normal path so the stored Value stays exact.
fn same_key(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (a @ exact_plan::str_value!(), b @ exact_plan::str_value!()) => a.text() == b.text(),
        (Value::Number(a), Value::Number(b)) => a.is_finite() && a.to_bits() == b.to_bits(),
        (Value::Bool(a), Value::Bool(b)) => a == b,
        _ => false,
    }
}
fn advance(n: &mut u64) -> Result<u64, InstanceError> {
    *n = n
        .checked_add(1)
        .ok_or_else(|| invalid("collection generation exhausted"))?;
    Ok(*n)
}
impl Drop for Collection {
    fn drop(&mut self) {
        // A list holding a pin goes: its outer list's cached pins are stale.
        if self
            .geometry
            .as_ref()
            .is_some_and(|g| g.focus_view.is_some() || g.interaction_view.is_some())
        {
            nest::PinEpoch::bump();
        }
    }
}

impl Collection {
    /// A host report becomes the geometry; a change of its pins moves the
    /// pin count ([`nest::PinEpoch`]).
    fn set_geometry(&mut self, g: CollectionFeedback) {
        let pins = |g: Option<&CollectionFeedback>| g.map(|g| (g.focus_view, g.interaction_view));
        if pins(self.geometry.as_ref()) != pins(Some(&g)) {
            nest::PinEpoch::bump();
        }
        self.geometry = Some(g);
    }

    /// @ref LLP 1010 §6.12 — whether the list has shown its settled first
    /// rows, as a report, or the commit that measures them, confirmed them
    /// (`note_settled`). Opening, restoring and a new incarnation are not
    /// live, and what changes rows then moves none. Once live, it stays so.
    pub(crate) fn live(&self) -> bool {
        self.live
    }

    /// After an accepted report, or the commit that measures the rows the last one found
    /// (`measure_laid_out`): it confirmed the list's first rows settled
    /// when the host showed a port at rest (not animating toward a
    /// destination), nothing is pending, no correction is outstanding (the
    /// start at a list's end or a restored place included; a correction a
    /// measurement asked for is outstanding until a report takes it), a list
    /// that opens at its end has opened there, and its rows are there, each
    /// displayed mounted one measured (an undisplayed one takes no room), one
    /// of them with a size in the port: a port of fixed content alone, or of
    /// undisplayed rows, shows no row an edit could move.
    pub(super) fn note_settled(&mut self) {
        let shown = self.geometry.as_ref().is_some_and(|g| g.port_main > 0.0);
        if self.live
            || !shown
            || self.animating
            || self.at_end
            || self.pending
            || self.correction.is_some()
        {
            return;
        }
        if self.rows_measured() && self.shows_a_row() {
            self.live = true;
        }
    }

    /// Whether the list's rows are there: it has rows (an empty list's are yet
    /// to come), some are mounted, and each displayed mounted row is measured
    /// (an undisplayed one takes no room, and a host reports no size for it).
    /// Whether the rows it holds are there: it holds data or fixed content,
    /// and each displayed mounted row is measured. None mounted passes, as
    /// fixed content taller than the window leaves no data row in it.
    pub(super) fn rows_measured(&self) -> bool {
        (self.index.len() > 0 || self.fixed.is_some())
            && self
                .mounted
                .iter()
                .all(|m| m.undisplayed || self.index.is_measured_at(m.position))
    }

    /// Whether the port shows a row: a displayed, measured mounted one whose
    /// own extent, the gap after it left out, has a size and overlaps the port
    /// the host last reported.
    fn shows_a_row(&self) -> bool {
        let Some(g) = &self.geometry else {
            return false;
        };
        let offset = self.view_offset.unwrap_or(g.offset);
        self.mounted.iter().any(|m| {
            if m.undisplayed || !self.index.is_measured_at(m.position) {
                return false;
            }
            let (Some(start), Some(height)) =
                (self.index.prefix(m.position), self.index.height(m.position))
            else {
                return false;
            };
            let body = (height - self.index.item_gap()).max(0.0);
            body > 0.0 && start < offset + g.port_main && start + body > offset
        })
    }

    pub(super) fn bump_revision(&mut self) -> Result<(), InstanceError> {
        advance(&mut self.revision)?;
        self.offset_revision = self.revision;
        Ok(())
    }

    pub(super) fn follow_end(&mut self, enabled: bool) {
        self.follow_end = enabled;
    }
    fn invalidate_height_estimates(&mut self) -> Result<(), InstanceError> {
        // A confirmed zero cannot remain the estimate of invalidated content:
        // it would hide newly nonempty rows from every geometric window. Track
        // only these compact keys, never instances. Ordinary invalidation is
        // O(1); invalidating Z previously zero rows is O(Z log N), with no key
        // expression evaluation or data/resource access.
        for key in std::mem::take(&mut self.zero_heights) {
            if let Some(token) = self.index.measurement_token(&key) {
                self.index
                    .set_measured_height(&key, token, self.estimated_height)
                    .map_err(index_error)?;
            }
        }
        self.index.invalidate_all().map_err(index_error)
    }
    fn invalidate_measurements(
        &mut self,
        u: &mut Update<'_>,
        frames: &[Frame],
    ) -> Result<(), InstanceError> {
        self.end_preview(u)?;
        let anchor = self.anchor()?;
        self.index.clear_recalled();
        self.invalidate_height_estimates()?;
        self.restore_unless_unknown(anchor, false)?;
        // Invalidated zeroes now have positive estimates. Re-select the window
        // and emit its spacers in this commit, even if no old rows were mounted;
        // otherwise the host has nothing to lay out and cannot measure again.
        self.realize_window(u, frames, false)?;
        self.bump_revision()?;
        Ok(())
    }

    /// Bring the rows up to date when the subject, the keys' other inputs or
    /// anything a mounted row reads changed; `fresh` on creation, `remount`
    /// when the rows it keeps mounted changed.
    pub(super) fn update_data(
        &mut self,
        u: &mut Update<'_>,
        frames: &[Frame],
        fresh: bool,
        remount: bool,
    ) -> Result<(), InstanceError> {
        let deps = &u.sites.data.deps;
        let index = self.region.0 as usize;
        let keys_stale = fresh || u.stale_outside(&deps.keys[index], 1);
        let data_changed = keys_stale || u.stale(&deps.subjects[index]);
        let body_changed = u.stale_outside(&deps.bodies[index], 1);
        if !data_changed && !body_changed && !remount {
            u.work.regions_skipped += 1;
            return Ok(());
        }
        // What an input actually changed, not the full evaluation's "all of
        // it", decides the protocol: ending a reorder preview, re-measuring
        // rows and the revision are the same in both modes.
        let rows_changed =
            u.changed_outside(&deps.keys[index], 1) || u.changed_outside(&deps.bodies[index], 1);
        let changed = fresh || rows_changed || u.changed_outside(&deps.subjects[index], 0);
        // A grouped session's offsets move with its rows, at once (LLP 1094
        // D8): the layout moved by what they gave.
        let instant = changed
            && (self.incoming.is_some() || self.preview.as_ref().is_some_and(|p| p.grouped));
        if changed {
            self.end_preview(u)?;
            self.unsettle_incoming();
            self.section_rows.get_mut().take();
        }
        self.instant = instant;
        let anchor = if changed { self.anchor()? } else { None };
        let bottom = if changed { self.bottom_anchor()? } else { None };
        let drop_anchor = if changed {
            self.drop_anchor(u.env.now_ms)?
        } else {
            None
        };
        // Items that changed in place: the same keys in the same order, and
        // no input of the rows' bodies or keys changed (a live tick's prices).
        let mut in_place: Option<Vec<usize>> = None;
        // A key put in, taken out or moved, or a row whose value is not
        // equal: what ends a `reachstart` asked. An answer's other fields, a
        // row body's or a key's inputs, and equal rows do not.
        let mut rows_answered = false;
        let (order, last, count) = (self.index.order(), self.last_key(), self.index.len());
        if data_changed {
            let descriptor = u.env.plan.region(self.region);
            let Value::List(items) = u
                .eval_named(descriptor.subject, frames, || "each subject".into())
                .map_err(|e| {
                    e.at_view(
                        self.view,
                        u.env
                            .plan
                            .region(self.region)
                            .parent
                            .expect("collection parent"),
                    )
                })?
            else {
                return Err(InstanceError::SubjectKind {
                    region: self.region,
                });
            };
            let compare_previous = !fresh && items.len() == self.items.len();
            // A different length with the same key inputs: keep the keys of
            // the items that are the same objects, key the rest.
            let shared = !fresh
                && !keys_stale
                && !compare_previous
                && self.rekey_shared(u, frames, descriptor.key, &items)?;
            let mut rekeyed = true;
            if !shared {
                rekeyed = self.rekey_full(
                    u,
                    frames,
                    descriptor.key,
                    &items,
                    compare_previous,
                    keys_stale,
                )?;
            }
            // `keys_stale` only says the keys were evaluated again (always,
            // in full evaluation); `rekeyed` says whether one changed. Asking
            // it here made the revision differ between modes when a re-ask
            // answered the same rows (exact-live, a build-time answer asked
            // again at data_ready, 2026-10-04).
            // A key put in, taken out or moved: the rows that move are the
            // data's (`data_generation`).
            if fresh || shared || rekeyed {
                self.data_generation += 1;
            }
            if compare_previous && !rekeyed && !rows_changed {
                in_place = Some(
                    (0..items.len())
                        .filter(|&p| !crate::compare::same(&items[p], &self.items[p]))
                        .collect(),
                );
            }
            // Asked only while a `reachstart` is unanswered: a pass over the
            // keys' identities and the rows, told apart as the JS target's
            // `eq` tells them (signed zero apart, NaN itself).
            rows_answered = self.start_asked
                && reach::rows_answered(&order, &self.index.order(), &self.items, &items);
            self.items = items;
            self.forget_departed();
        }
        let previous = in_place.as_ref().map(|_| self.snapshot());
        if changed {
            match &in_place {
                // Only the changed rows' heights become estimates: the rows
                // that show and did not change keep their measurements, so
                // the host measures again only what changed.
                Some(positions) => self.invalidate_rows(positions)?,
                // O(1): old heights remain estimates; stale measurements cannot confirm them.
                None => self.invalidate_height_estimates()?,
            }
            if self.index.len() == 0 {
                self.edge_armed = [true; 2];
                self.start_owed = false;
            }
            // @ref LLP 1010 (2026-09-29 ruling, provisional) — rows that
            // arrived are a new end: the old last row is still here with rows
            // after it, or the list grew and kept it (a page inserted before
            // a trailing row that stays last, a feed's "loading" tail), so the
            // edge re-arms and a reader still there when a page lands is
            // offered the next one. An empty page, a replaced last row or a
            // window that slid past it re-arm nothing.
            let kept = last.as_deref().and_then(|key| self.index.position(key));
            if kept.is_some_and(|p| p + 1 < self.index.len() || self.index.len() > count) {
                self.edge_armed[1] = true;
            }
            if self.edge_handlers[0] && self.page_before_start(&order) {
                self.start_owed = true;
            }
            let anchor = self.end_list_anchor(&order, anchor, bottom);
            // An answer that changes the rows ends what `reachstart` asked:
            // a page, a replacement or any other change to them. An empty
            // or identical answer changes none, nor does one that changes
            // only its other fields, and the start re-arming ends it then
            // ([`Collection::geometric_edges`]).
            if rows_answered {
                self.start_asked = false;
            }
            let anchor = self.committed_anchor(anchor, drop_anchor);
            self.cancel_if_row_left();
            self.restore_unless_unknown(anchor, true)?;
        }
        if fresh {
            if let Some(seed) = u
                .list_seeds
                .and_then(|seeds| seeds.get(u.env.plan.region(self.region).parent?, frames))
            {
                self.seed_reading(seed)?;
            }
        }
        self.start_at_end();
        // A changed set that mounts a row: the host measures it.
        let mounts = remount
            && !changed
            && (self.kept_rows().iter()).any(|p| !self.mounted.iter().any(|m| m.position == *p));
        let realized = self.realize_window(u, frames, true);
        self.instant = false;
        realized?;
        if mounts {
            self.bump_revision()?;
        }
        if changed {
            let unchanged = previous.is_some_and(|mut before| {
                let now = self.snapshot();
                before.scroll_sequence = now.scroll_sequence;
                before == now
            });
            if !unchanged {
                self.bump_revision()?;
            }
        }
        Ok(())
    }
    /// Keyed invalidation of the rows at `positions` (O(k log N)); a confirmed zero among them
    /// goes back to the estimate, as in [`Self::invalidate_height_estimates`].
    fn invalidate_rows(&mut self, positions: &[usize]) -> Result<(), InstanceError> {
        for &p in positions {
            let key = self.index.shared_key(p).unwrap().clone();
            if self.zero_heights.remove(&*key) {
                if let Some(token) = self.index.measurement_token(&key) {
                    self.index
                        .set_measured_height(&key, token, self.estimated_height)
                        .map_err(index_error)?;
                }
            }
            self.index.invalidate_row(&key).map_err(index_error)?;
        }
        Ok(())
    }
    fn anchor(&self) -> Result<Option<index::Anchor>, InstanceError> {
        self.geometry
            .as_ref()
            .map(|g| {
                self.index
                    .capture_anchor(
                        self.anchor_offset(g.offset, g.port_main),
                        g.port_main,
                        self.follows(),
                    )
                    .map_err(index_error)
            })
            .transpose()
    }
    /// An update restores the anchor, unless the host's animation left the
    /// port's position unknown: then nothing anchors, and no correction
    /// planned before stands (LLP 1070.000 §2.5).
    fn restore_unless_unknown(
        &mut self,
        anchor: Option<index::Anchor>,
        allow_smooth: bool,
    ) -> Result<(), InstanceError> {
        if self.port_unknown {
            self.correction = None;
            return Ok(());
        }
        self.restore(anchor, allow_smooth)
    }
    fn restore(
        &mut self,
        anchor: Option<index::Anchor>,
        allow_smooth: bool,
    ) -> Result<(), InstanceError> {
        if let (Some(anchor), Some(g)) = (anchor, &mut self.geometry) {
            let corrected = self
                .index
                .restore_anchor(&anchor, g.port_main)
                .map_err(index_error)?;
            if !start::at_target(&anchor, corrected, g.offset, self.end_sent) {
                if index::SizeIndex::follows_end(&anchor) {
                    self.end_sent = corrected;
                }
                // Relative only where the anchor's row stayed put (an end
                // followed or clamped is absolute: the host's own clamp has
                // moved it). One not yet acknowledged by a report is still
                // the host's to apply: this one moves on from where it began.
                let from = match self.correction {
                    _ if !self.index.kept_row(&anchor, g.port_main) => None,
                    Some(c) if c.scroll_sequence == g.scroll_sequence => c.from,
                    Some(_) => None,
                    None => Some(g.offset),
                };
                // A followed end that moved in an authored update, once the
                // list has opened, is the reader's own content arriving (a
                // message sent): smooth if the list says so. Measurement and
                // layout corrections stay instant.
                let smooth = allow_smooth
                    && self.smooth
                    && index::SizeIndex::follows_end(&anchor)
                    && !self.at_end
                    && from.is_none();
                let to_end = index::SizeIndex::follows_end(&anchor)
                    && from.is_none()
                    && anchor.beyond() == 0.0;
                self.correction = Some(AnchorCorrection {
                    scroll_sequence: g.scroll_sequence,
                    offset: corrected,
                    from,
                    smooth,
                    to_end,
                });
                g.offset = corrected;
                if self.restored_at.is_some() {
                    // Where a restored list now expects the host to be.
                    self.start_offset = corrected;
                }
            }
        }
        Ok(())
    }
    fn pin(&self, view: Option<ViewId>) -> Option<String> {
        let view = view?;
        if let Some(p) = self
            .preview
            .as_ref()
            .filter(|p| p.pin_owned && p.handle == view)
        {
            if self.index.position(&p.source).is_some() {
                return Some(p.source.clone());
            }
        }
        self.mounted
            .iter()
            .find(|row| row.wrapper == view || super::find::contains(&row.row.roots, view))
            .and_then(|row| super::ident(&row.row.key, row.row.dup))
    }
    /// The last supplied row's key, if any.
    fn last_key(&self) -> Option<String> {
        self.index
            .len()
            .checked_sub(1)
            .and_then(|i| self.index.key(i))
            .map(str::to_owned)
    }
    /// Realize the whole window on the runner's own account (a data update,
    /// new estimates, a pin released, a restored position), in the window
    /// the last report asked for ([`Self::own_fill`]).
    fn realize_window(
        &mut self,
        u: &mut Update<'_>,
        frames: &[Frame],
        update: bool,
    ) -> Result<(), InstanceError> {
        let fill = self.own_fill();
        self.realize_window_with_row(u, frames, update, fill, None, Leaving::Own)
    }

    /// Realize the window: every row it owes (visible and pinned), then, on
    /// a limited report, at most `fill.limit` more, nearest the viewport on
    /// the side of travel first, retiring at most `max(2·limit, 4)` rows past
    /// the window (none for a limit of zero, nor at rest in a deep window),
    /// farthest first, more when the rows kept past the window would
    /// outnumber the window's own, and every row more than
    /// [`far_viewports`] from what shows (@ref LLP 1050.000 §6). An
    /// unlimited report and a data update realize the whole window. What a
    /// limit leaves undone is `pending`. A requested row is owed even when
    /// its measured height or port is zero.
    fn realize_window_with_row(
        &mut self,
        u: &mut Update<'_>,
        frames: &[Frame],
        update: bool,
        fill: CollectionFill,
        required: Option<usize>,
        leaving_rows: Leaving,
    ) -> Result<(), InstanceError> {
        self.fixed_window()?;
        let limit = fill.limit.filter(|_| !update);
        let glimpse = fill.glimpse && limit.is_some();
        let mut owed: Vec<std::ops::Range<usize>> = Vec::new();
        let mut port = None;
        // A glimpse's middle of the viewport and what shows, for its rows.
        let mut glimpsed = None;
        let mut ranges = if let Some(g) = &self.geometry {
            let pins = self.pins();
            let focus = self.pin(pins[0]);
            let interaction = self
                .preview
                .as_ref()
                .filter(|p| p.pin_owned)
                .map(|p| p.source.clone())
                .or_else(|| self.pin(pins[1]));
            let window = self
                .index
                .window_led(
                    g.offset,
                    g.port_main,
                    lead(g.port_main, fill),
                    [focus.as_deref(), interaction.as_deref()],
                )
                .map_err(index_error)?;
            if glimpse {
                glimpsed = Some((window.offset + g.port_main / 2.0, window.visible.clone()));
            } else {
                owed.push(window.visible.clone());
            }
            for key in [&focus, &interaction].into_iter().flatten() {
                if let Some(i) = self.index.position(key) {
                    owed.push(i..i + 1);
                }
            }
            port = Some((window.offset, window.offset + g.port_main));
            window.segments
        } else {
            let first = self.bootstrap_first()?;
            std::iter::once(first..self.index.len().min(first + self.bootstrap_rows)).collect()
        };
        // The rows it keeps mounted are owed wherever the window is.
        let keeping = self.kept_rows();
        for position in required.into_iter().chain(keeping.iter().copied()) {
            owed.push(position..position + 1);
            if !ranges.iter().any(|range| range.contains(&position)) {
                ranges.push(position..position + 1);
                ranges.sort_unstable_by_key(|range| range.start);
            }
        }
        let mut old: BTreeMap<Rc<str>, Mounted> = std::mem::take(&mut self.mounted)
            .into_iter()
            .map(|row| (Rc::clone(&row.ident), row))
            .collect();
        // The rows a glimpse leaves are optional, and none is admitted.
        if let (Some((middle, visible)), Some(limit)) = (glimpsed, limit) {
            owed.extend(self.glimpsed(visible, middle, limit, &old));
        }
        let limited = limit.zip(port);
        let is_owed = |p: usize| owed.iter().any(|r| r.contains(&p));
        let toward_start = fill.velocity < 0.0;
        let mut pending = false;
        // Window rows a slice leaves for the next: retiring rows wait for them.
        let mut more = 0;
        let mut admitted = std::collections::BTreeSet::new();
        // A retire-only report builds what it owes and nothing optional.
        let building = if fill.no_build {
            port.map(|p| (0, p))
        } else {
            limited
        };
        if let Some((limit, (top, end))) = building {
            let mut optional = Vec::new();
            for p in ranges.iter().cloned().flatten() {
                if !is_owed(p) && !old.contains_key(self.index.key(p).unwrap()) {
                    let (before, distance) = self.distance(p, top, end);
                    optional.push((before != toward_start, distance, p));
                }
            }
            optional.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
            let limit = if glimpse { 0 } else { limit };
            pending = optional.len() > limit as usize;
            if !fill.no_build {
                more = optional.len().saturating_sub(limit as usize);
            }
            admitted.extend(optional.into_iter().take(limit as usize).map(|(_, _, p)| p));
        }
        // With reuse, the rows nothing mounts are built once the retiring
        // rows are known, so one can be rebound to each (LLP 1078).
        let reusing = self.reusing(u);
        let mut needed: Vec<(usize, Rc<str>)> = Vec::new();
        for position in ranges.into_iter().flatten() {
            let text = Rc::clone(self.index.shared_key(position).unwrap());
            let mounted = match old.remove(text.as_ref()) {
                Some(mut mounted) => {
                    mounted.held = false;
                    let body = &u.sites.data.deps.bodies[self.region.0 as usize];
                    let dirty = self.reposition(&mut mounted, position, body.reads_position());
                    if update {
                        update_row(u, &mut mounted.row, frames, dirty, body)?;
                    } else {
                        u.work.rows_reused += 1;
                    }
                    mounted
                }
                None => {
                    if building.is_some() && !is_owed(position) && !admitted.contains(&position) {
                        continue;
                    }
                    if reusing {
                        needed.push((position, text));
                        continue;
                    }
                    self.build_row(u, position, &text, frames)?
                }
            };
            self.settle_mounted(u, mounted, &text)?;
        }
        // A build-only report retires nothing (LLP 1072 §5): rows past the
        // window stay, and the report is pending until an immediate one.
        if fill.create_only && !update {
            self.build_needed(
                u,
                needed,
                Vec::new(),
                Vec::new(),
                None,
                0,
                far_viewports(fill),
                frames,
            )?;
            let mut kept = false;
            for (text, mut mounted) in old {
                match self.index.position(&text) {
                    Some(position) => {
                        kept = true;
                        self.reposition(&mut mounted, position, true);
                        self.settle_mounted(u, mounted, &text)?;
                    }
                    // An item that left the data went with the update that
                    // removed it; a build-only report never sees one.
                    None => {
                        debug_assert!(false, "a build-only report met a row whose item left");
                        self.retire_row(u, &mounted);
                        views::item_left(u, mounted.wrapper);
                        u.ops.push(Op::DestroyView {
                            id: mounted.wrapper,
                        });
                    }
                }
            }
            sort_mounted(&mut self.mounted);
            self.pending = pending || kept;
            self.emit_children(u)?;
            self.emit_preview(u)?;
            return Ok(());
        }
        // Rows past the window: all retire, unless a limited report bounds
        // it or the runner's own realization keeps a deep window at rest.
        let bounded = limited.or_else(|| {
            port.filter(|_| leaving_rows == Leaving::Own && keeps_at_rest(fill))
                .map(|port| (0, port))
        });
        let mut leaving: Vec<(f64, Rc<str>, Mounted)> = Vec::new();
        let mut retiring: Vec<Mounted> = Vec::new();
        let mut kept: Vec<(f64, Rc<str>, Mounted)> = Vec::new();
        for (text, mut mounted) in old {
            match (bounded, self.index.position(&text)) {
                (Some((_, (top, end))), Some(p)) => {
                    leaving.push((self.distance(p, top, end).1, text, mounted))
                }
                (_, None) => {
                    self.retire_row(u, &mounted);
                    views::item_left(u, mounted.wrapper);
                    u.ops.push(Op::DestroyView {
                        id: mounted.wrapper,
                    })
                }
                (_, Some(_)) => {
                    self.keep_positions(&mut mounted, &text);
                    retiring.push(mounted);
                }
            }
        }
        if let Some((limit, (top, end))) = bounded {
            // A rescue (no limit past what shows) only builds; slices retire,
            // but a row past [`far_viewports`] always goes: travel faster
            // than slices retire must not keep every row it passed. A deep
            // window's slices retire none nearer: what a scroll's lead built
            // ahead (up to three viewports) stays at rest, where a slice
            // retired it, and the next scroll's lead built it again in its
            // first frames (five rows of a grid, about 300 ms, at each start
            // on a Mac). A moving list's retire-only reports retire as any
            // window's do: only rest keeps what travel built.
            let cap = if leaving_rows == Leaving::Retire {
                usize::MAX
            } else if leaving_rows == Leaving::Keep || limit == 0 || keeps_at_rest(fill) {
                0
            } else {
                (2 * limit as usize).max(4)
            };
            // Rows kept past the window never outnumber the window's own.
            // Travel that outruns the fill makes every report a rescue, and
            // a rescue retires nothing: without this bound each one added a
            // viewport of rows (a thousand on an iPad at 48,000 pt/s, each
            // with its canvas's Metal layer and surface) until the list
            // stopped, and every report and frame walked them all.
            // Kept rows (`keep-mounted`) are not the window's.
            let window = (self.mounted.iter())
                .filter(|m| !keeping.contains(&m.position))
                .count();
            let cap = cap.max(leaving.len().saturating_sub(window + needed.len()));
            leaving.sort_by(|a, b| b.0.total_cmp(&a.0));
            let far = leaving.partition_point(|row| row.0 > far_viewports(fill) * (end - top));
            kept = leaving.split_off(far.max(cap).min(leaving.len()));
            for (_, text, mut gone) in leaving {
                self.keep_positions(&mut gone, &text);
                retiring.push(gone);
            }
        }
        // Rows still needed after the retiring ones may take the kept rows
        // past the window, farthest first.
        let hold = port.filter(|_| reusing && !update);
        let kept = self.build_needed(
            u,
            needed,
            retiring,
            kept,
            hold,
            more,
            far_viewports(fill),
            frames,
        )?;
        // What a deep window keeps at rest is its own, not a slice owed:
        // counted pending, a `scrollIntoView` that landed never completed.
        pending |= !kept.is_empty() && !keeps_at_rest(fill);
        let body = &u.sites.data.deps.bodies[self.region.0 as usize];
        for (_, text, mut mounted) in kept {
            let position = self.index.position(&text).unwrap();
            let dirty = self.reposition(&mut mounted, position, body.reads_position());
            if update {
                update_row(u, &mut mounted.row, frames, dirty, body)?;
            }
            self.settle_mounted(u, mounted, &text)?;
        }
        sort_mounted(&mut self.mounted);
        self.pending = pending;
        self.emit_children(u)?;
        self.emit_preview(u)?;
        Ok(())
    }
    /// Move a mounted row to `position`; which fields of its item changed
    /// ([`crate::compare::changed_fields`]), every one when its position
    /// changed and its body reads its position (`reads_position`: a row that
    /// moved reads its new one, LLP 1062 D8). A row that reads none keeps
    /// its bindings as an unmoved one would (a prepend moves every kept
    /// row). An equivalent item keeps its object for nested memos.
    fn reposition(&self, mounted: &mut Mounted, position: usize, reads_position: bool) -> u64 {
        mounted.position = position;
        let next = &self.items[position];
        let dirty = if mounted
            .row
            .frame
            .item
            .as_ref()
            .is_some_and(|old| crate::compare::same(old, next))
        {
            0
        } else {
            let item = Some(next.clone());
            let dirty = crate::compare::changed_fields(&mounted.row.frame.item, &item);
            if dirty != 0 {
                mounted.row.frame.item = item;
            }
            dirty
        };
        let moved = mounted.row.frame.index != Some(position);
        mounted.row.frame.index = Some(position);
        if moved && reads_position {
            !0
        } else {
            dirty
        }
    }
    /// Publish a row's position and measurement epoch, and mount it.
    fn settle_mounted(
        &mut self,
        u: &mut Update<'_>,
        mut mounted: Mounted,
        text: &str,
    ) -> Result<(), InstanceError> {
        views::validate_row(u.env.plan, u.sites, &mounted.row.roots)?;
        let position = mounted.position;
        let count = self.index.len();
        if mounted.published != (position, count) {
            views::publish_position(u, mounted.wrapper, position, count);
            mounted.published = (position, count);
        }
        debug_assert_eq!(self.index.key(position), Some(text));
        let token = self.index.measurement_token_at(position).unwrap();
        if token != mounted.token {
            mounted.token = token;
            mounted.epoch = advance(&mut self.next_epoch)?;
        }
        self.mounted.push(mounted);
        Ok(())
    }
    /// Whether row `p` lies before the port, and its distance from it.
    fn distance(&self, p: usize, top: f64, end: f64) -> (bool, f64) {
        let start = self.index.prefix(p).unwrap();
        let finish = start + self.index.height(p).unwrap();
        if finish <= top {
            (true, top - finish)
        } else {
            (false, (start - end).max(0.0))
        }
    }
    /// Build the row for `position` (key `text`) and its wrapper.
    fn build_row(
        &mut self,
        u: &mut Update<'_>,
        position: usize,
        text: &Rc<str>,
        frames: &[Frame],
    ) -> Result<Mounted, InstanceError> {
        let token = self.index.invalidate_row(text).map_err(index_error)?;
        let mut row = self.create_row(u, position, frames)?;
        self.adopt_nested(u, &mut row, text, frames)?;
        let wrapper =
            views::row_wrapper(u, self.axis, roots_of(&row.roots), text, self.reorderable)?;
        let mut mounted = Mounted {
            position,
            ident: Rc::clone(text),
            wrapper,
            epoch: advance(&mut self.next_epoch)?,
            token,
            preview_target: None,
            preview_hidden: false,
            undisplayed: false,
            published: (usize::MAX, usize::MAX),
            row,
            awaiting: false,
            held: false,
        };
        u.work.rows_built += 1;
        self.count_row(u, |w| w.row_constructed += 1);
        self.mounted_shown(u, &mut mounted);
        Ok(mounted)
    }
    fn create_row(
        &self,
        u: &mut Update<'_>,
        position: usize,
        frames: &[Frame],
    ) -> Result<Row, InstanceError> {
        let plan = u.env.plan;
        let slots: RowSlots = crate::vm::Owned::shared();
        let frame = Frame {
            item: Some(self.items[position].clone()),
            index: Some(position),
            bound: None,
            region: Some(self.region.0),
            row: Some(slots.clone()),
        };
        let mut inner = frames.to_vec();
        inner.push(frame.clone());
        for &i in &self.row_slots {
            let s = &plan.slots[i as usize];
            let value = u
                .eval_named(s.init, &inner, || {
                    crate::RunnerError::state_initializer(plan.str(s.name))
                })
                .map_err(|e| {
                    e.at_view(
                        self.view,
                        u.env
                            .plan
                            .region(self.region)
                            .parent
                            .expect("collection parent"),
                    )
                })?;
            if !value.conforms(plan, s.ty) {
                return Err(InstanceError::slot_type(
                    plan,
                    &value,
                    s.ty,
                    plan.str(s.name),
                ));
            }
            slots.borrow_mut().slots.insert(i, value);
        }
        let around = std::mem::replace(&mut u.theme, self.around.clone());
        let roots = realize(u, None, plan.region(self.region).arms.iter().next(), &inner);
        u.theme = around;
        let roots = roots?;
        let dup = self.dups.get(&position).copied().unwrap_or(0);
        if dup > 0 {
            let ident = self.index.key(position).unwrap_or_default();
            u.notes
                .push(super::repeated(self.region, &self.keys[position], ident));
        }
        Ok(Row {
            dup,
            key: self.keys[position].clone(),
            frame,
            roots,
            slots: Some(slots),
        })
    }
    /// The fill for a realization the runner makes on its own: none of a
    /// report's limits, in the window the last report asked for.
    fn own_fill(&self) -> CollectionFill {
        CollectionFill {
            deep: self.deep,
            ..CollectionFill::default()
        }
    }

    /// Called only after preflight and release of the transferred pin categories.
    fn feedback(
        &mut self,
        u: &mut Update<'_>,
        frames: &[Frame],
        mut feedback: CollectionFeedback,
        by_view: &BTreeMap<ViewId, usize>,
        mut fill: CollectionFill,
    ) -> Result<(bool, Option<CollectionEdges>), InstanceError> {
        self.with_gaps(&mut feedback.measurements, by_view);
        let waited = self.request_waits();
        self.animating = fill.animating;
        self.deep = fill.deep;
        self.view_offset = fill.view_offset;
        // A report gives where the port is, unless the host animates.
        self.port_unknown &= fill.animating;
        // @ref LLP 1010 §6.9 — the padding the host laid out, taken in now
        // that the report is accepted. A new padding (a rotation's safe area)
        // is no travel: the anchor is taken on the old range and restored on
        // the new, so a followed end follows it.
        let padding = feedback.padding;
        let padding_changed = padding != self.padding();
        if !padding_changed && self.fixed.is_none() {
            if let Some(edge) = self.travel_within(u, &feedback, by_view, fill)? {
                // No request, or one that waits on: the snapshot stays as it was.
                self.scrolling = fill.scrolling;
                self.reveal_shown(u);
                self.note_settled();
                return Ok((false, edge));
            }
        }
        let changed_width = self
            .geometry
            .as_ref()
            .is_none_or(|g| g.cross != feedback.cross);
        let port_changed = self.geometry.as_ref().is_none_or(|g| {
            (g.port_cross, g.port_main, g.cross)
                != (feedback.port_cross, feedback.port_main, feedback.cross)
        });
        let had_measurements = !feedback.measurements.is_empty();
        let had_target = self.target.is_some();
        // A new port size or width retires every row that left and builds
        // the whole window: only travel is sliced. A list's first report
        // retires nothing, so a slice there builds what shows and leaves its
        // lead pending (a tap's response frame, LLP 1072 §5).
        if self.geometry.is_some() && port_changed {
            fill.limit = None;
        }
        // A new pin retires every row that left too, but keeps the report's
        // limit: a pinned row is already mounted, so it builds nothing, and
        // a finger landing on a moving list or lifting off one would
        // otherwise build the whole led window in one main-thread report
        // (25 rows, 25 ms, at a 6,000 pt/s fling's release).
        let pins_changed = self.geometry.as_ref().is_some_and(|g| {
            (g.focus_view, g.interaction_view) != (feedback.focus_view, feedback.interaction_view)
        });
        // An enclosing list is moving (LLP 1070 F2): build what this list
        // owes and nothing else, first report and resize included.
        if fill.ancestor_moving {
            fill.limit = Some(0);
        }
        if changed_width {
            self.end_preview(u)?;
        }
        if self
            .geometry
            .as_ref()
            .is_some_and(|g| g.interaction_view != feedback.interaction_view)
        {
            self.lose_preview_pin(u)?;
        }
        let previous = self.snapshot();
        let prev_slack = self.slack_spacer.map_or(0.0, |(_, h)| h);
        self.scrolling = fill.scrolling;
        self.follow_into_view(fill);
        // A request that waited lands in the report that ends its wait (§2.6)
        let landing = waited && self.target.is_some() && !self.request_waits();
        if landing {
            self.refuse_if_inner_gone(u, frames)?;
        }
        if !changed_width {
            self.measure_again_across(by_view, &mut feedback.measurements)?;
        }
        // The first port has no previous fixed range to anchor against.
        // Decide end-follow only after its lead and trail have been measured.
        if self.geometry.is_none() {
            for measurement in &feedback.measurements {
                if self.fixed_side(measurement.view).is_some() {
                    self.measure(by_view, *measurement)?;
                }
            }
            feedback
                .measurements
                .retain(|m| self.fixed_side(m.view).is_none());
        }
        let anchor_height = self
            .geometry
            .as_ref()
            .map_or(feedback.port_main, |g| g.port_main);
        self.leave_end_if_moved(fill.velocity);
        let first_measured = if changed_width {
            Vec::new()
        } else {
            self.first_measured(&feedback.measurements, by_view)
        };
        let anchor = Some(
            match self.restoring(feedback.offset, fill.gesture || fill.velocity != 0.0) {
                Some(anchor) => anchor,
                None => {
                    let resized = anchor_height != feedback.port_main && fill.velocity == 0.0;
                    self.report_anchor(
                        feedback.offset,
                        anchor_height,
                        padding,
                        resized,
                        &first_measured,
                    )?
                }
            },
        );
        self.set_padding(padding);
        self.set_geometry(CollectionFeedback {
            measurements: Vec::new(),
            ..feedback.clone()
        });
        self.correction = None;
        if changed_width {
            self.index.clear_recalled();
            self.invalidate_height_estimates()?;
        }
        // Measurements from the previous width are deliberately discarded. A fresh
        // snapshot supplies the new epoch for the next post-layout feedback.
        for measurement in feedback.measurements.drain(..) {
            if !changed_width || self.fixed_side(measurement.view).is_some() {
                self.measure(by_view, measurement)?;
            }
        }
        self.check_preview_height(u)?;
        self.restore(anchor, false)?;
        let done_nested = self.settle_into_view(u, landing);
        // One that landed: its row is built with its window, and a nested
        // request's inner list begins its part.
        let row = if landing { self.target_row() } else { None };
        let leaving = if pins_changed {
            Leaving::Retire
        } else {
            Leaving::Report
        };
        self.realize_window_with_row(u, frames, false, fill, row, leaving)?;
        if let Some((key, inner)) = done_nested {
            // Done where the port stands: its inner part begins in the outer
            // row the port shows, as at rest; refused, nothing has moved.
            let _ = self.begin_inner_part(u, frames, &key, &inner)?;
        } else if row.is_some() {
            self.begin_inner(u, frames)?;
        }
        self.reveal_shown(u);
        self.settle_start();
        self.note_settled();
        let mut now = self.snapshot();
        // Receiving a newer sequence without changing rows/extent/correction is
        // a fact update, not a new frame (avoids post-layout feedback loops).
        now.scroll_sequence = previous.scroll_sequence;
        let slack_changed = (self.slack_spacer.map_or(0.0, |(_, h)| h) - prev_slack).abs() > 0.01;
        let changed = padding_changed || slack_changed || previous != now;
        if changed {
            let same_coordinates = fill.create_only
                && !had_measurements
                && !changed_width
                && !port_changed
                && !padding_changed
                && !had_target
                && self.target.is_none()
                && !waited
                && self.correction.is_none()
                && previous.correction.is_none()
                && previous.total_extent.to_bits() == now.total_extent.to_bits();
            advance(&mut self.revision)?;
            if !same_coordinates {
                self.offset_revision = self.revision;
            }
        }
        Ok((changed, self.edge_event(fill)?))
    }
    /// The rows `measurements` measure for the first time, whose height was
    /// the list's estimate, as `measure` takes them: by a current token. One
    /// measured at the estimate counts too: its place was the estimate's.
    fn first_measured(
        &self,
        measurements: &[RowMeasurement],
        by_view: &BTreeMap<ViewId, usize>,
    ) -> Vec<Rc<str>> {
        (measurements.iter())
            .filter_map(|m| {
                let row = self.mounted.get(*by_view.get(&m.view)?)?;
                let first = self.fixed_side(m.view).is_none()
                    && self.index.estimated(row.position)
                    && self.index.measurement_token_at(row.position) == Some(row.token);
                first.then(|| self.index.shared_key(row.position).cloned())?
            })
            .collect()
    }
    /// A row's extent in the index is its size and the gap after it, but for
    /// a row that is not displayed, around which no gap is laid out.
    fn with_gaps(&self, measurements: &mut [RowMeasurement], by_view: &BTreeMap<ViewId, usize>) {
        for m in measurements {
            m.size += self.gap_after(by_view.get(&m.view).and_then(|&i| self.mounted.get(i)));
        }
    }
    /// @ref LLP 1070 H4, Q3 (a) — a row list anchors only an estimate
    /// replaced by a first measurement, the jump virtualization makes. A card
    /// measured again moves what follows it, as Chrome, which does not anchor
    /// on the inline axis, moves it. So a row list's re-measurements land
    /// here, before the anchor is taken, and only its first ones are left.
    fn measure_again_across(
        &mut self,
        by_view: &BTreeMap<ViewId, usize>,
        measurements: &mut Vec<RowMeasurement>,
    ) -> Result<(), InstanceError> {
        if self.axis != ListAxis::Horizontal {
            return Ok(());
        }
        let (again, first): (Vec<_>, Vec<_>) = measurements.drain(..).partition(|m| {
            let row = &self.mounted[by_view[&m.view]];
            self.index.is_measured_at(row.position)
        });
        for measurement in again {
            self.measure(by_view, measurement)?;
        }
        *measurements = first;
        Ok(())
    }
    /// One mounted row's measured size into the index.
    fn measure(
        &mut self,
        by_view: &BTreeMap<ViewId, usize>,
        measurement: RowMeasurement,
    ) -> Result<(), InstanceError> {
        if let Some(side) = self.fixed_side(measurement.view) {
            return self
                .index
                .measure_fixed(side, measurement.size)
                .map_err(index_error);
        }
        let row = &self.mounted[by_view[&measurement.view]];
        let key = self.index.shared_key(row.position).unwrap().clone();
        let size = self.index.denoised(row.position, measurement.size);
        self.index
            .set_measured_height_at(row.position, row.token, size)
            .map_err(index_error)?;
        if measurement.size == 0.0 {
            self.zero_heights.insert(key.to_string());
        } else if !self.zero_heights.is_empty() {
            self.zero_heights.remove(&*key);
        }
        Ok(())
    }
    fn release_pins(
        &mut self,
        u: &mut Update<'_>,
        frames: &[Frame],
        categories: [bool; 2],
    ) -> Result<bool, InstanceError> {
        if categories[1] {
            self.lose_preview_pin(u)?;
        }
        let Some(g) = &mut self.geometry else {
            return Ok(false);
        };
        let changed = (categories[0] && g.focus_view.is_some())
            || (categories[1] && g.interaction_view.is_some());
        if !changed {
            return Ok(false);
        }
        nest::PinEpoch::bump();
        if categories[0] {
            g.focus_view = None;
        }
        if categories[1] {
            g.interaction_view = None;
        }
        self.realize_window(u, frames, false)?;
        // Invalidate queued reports that still claim the former ownership,
        // even when its old pinned row happens to remain inside the window.
        self.bump_revision()?;
        Ok(true)
    }
}
