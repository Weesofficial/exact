//! Private collection geometry; no host/layout types or row instances.
//!
//! Integration: construct with a positive normal-row estimate, then `replace_keys`
//! only on membership/order changes. Capture an anchor before mutating heights or
//! keys, restore it afterwards, and query `window` using the actual scrollport.
//! Materialize the returned segments and use `prefix` for the intervening spacers.
//! Keep at most the current anchor: it shares the old key order without copying it.
//!
//! Before content changes or a row is remounted, call `invalidate_row`; before a
//! width/typography change, call `invalidate_all`. Both retain provisional heights.
//! Feedback must carry the token from when the row was laid out, plus the caller's
//! collection identity. Tokens are local to this index; fetching a fresh token when
//! old feedback arrives defeats stale-report detection. An accepted measurement
//! does not itself advance a generation; the caller orders reports within a layout.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// A row remeasured within this of the height it already has keeps that
/// height: a translated row reads float32 ulps off (58 as 57.99997), and a
/// revision bumped by that would refuse the drop a gap was certified for
/// (LLP 1094 D7; list.js `MEASURE_NOISE`).
pub(crate) const MEASURE_NOISE: f64 = 0.01;
mod gaps;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IndexError {
    InvalidHeight,
    InvalidGeometry,
    DuplicateKey(String),
    UnknownKey(String),
    ExtentOverflow,
    CapacityOverflow,
    GenerationExhausted,
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidHeight => f.write_str("row height must be finite and nonnegative"),
            Self::InvalidGeometry => f.write_str("scroll geometry must be finite and nonnegative"),
            Self::DuplicateKey(key) => write!(f, "duplicate collection key: {key}"),
            Self::UnknownKey(key) => write!(f, "unknown collection key: {key}"),
            Self::ExtentOverflow => f.write_str("collection height exceeds finite geometry"),
            Self::CapacityOverflow => f.write_str("collection index capacity overflow"),
            Self::GenerationExhausted => f.write_str("collection measurement generation exhausted"),
        }
    }
}

impl std::error::Error for IndexError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MeasurementToken {
    epoch: u64,
    generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeightSource {
    /// Initial list estimate; never measured for this key.
    Estimate,
    /// Restored from departed-key recall; unconfirmed in this incarnation,
    /// so it yields the report anchor if changed, yet survives re-eviction.
    Recalled,
    /// Measured in this incarnation (or seeded across plan replacement).
    Measured,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RowHeight {
    height: f64,
    generation: u64,
    measured_epoch: Option<u64>,
    source: HeightSource,
}

/// A short-lived anchor around a mutation, sharing an immutable order snapshot.
/// A deleted key uses its next surviving old neighbor, then its previous neighbor,
/// at the same within-row offset. If no old key survives, restore to the start.
/// The JS target ports this anchor (`host/web-js/list.js` `SizeIndex`
/// `anchor`, `anchorAt`, `restoreAnchor`): a change here is made there too.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Anchor {
    order: Rc<[Rc<str>]>,
    row: Option<usize>,
    fixed: Option<usize>,
    /// How far the port's top was into the row or fixed region; for an
    /// anchor at the port's bottom, how far the port's bottom was past the
    /// row's end.
    within: f64,
    /// Held by the last visible row's end and the port's bottom
    /// ([`SizeIndex::capture_bottom_anchor`]) rather than the first's top.
    pub(super) bottom: bool,
    follows_end: bool,
    /// How far past the end the port was (a rubber band under a finger or a
    /// fling): kept past the end, an end it follows included, so a
    /// correction does not pull the band back.
    beyond: f64,
    /// The offset it was taken at, unclamped: with no row to anchor, the
    /// port is kept there, past the end too (a rubber band on a list shorter
    /// than its port).
    raw: f64,
}

impl Anchor {
    /// Only the mounted neighbors travel to the next plan (LLP 1029.000.002 D5).
    pub(super) fn keep_window(&mut self, mut positions: Vec<usize>) {
        if let Some(row) = self.row {
            let i = positions.binary_search(&row).unwrap_or_else(|i| {
                positions.insert(i, row);
                i
            });
            self.row = Some(i);
        }
        self.order = positions
            .into_iter()
            .map(|i| self.order[i].clone())
            .collect();
    }

    pub(super) fn fixed_position(&self) -> Option<usize> {
        self.fixed
    }
    pub(super) fn within(&self) -> f64 {
        self.within
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Window {
    pub(crate) offset: f64,
    /// Endpoint bounds, possibly containing zero-height gaps; realize `segments`.
    pub(crate) visible: Range<usize>,
    pub(crate) overscan: Range<usize>,
    /// Sorted, nonempty, disjoint positive-height runs plus at most two pins.
    /// Interior zero-height rows are excluded unless explicitly pinned.
    pub(crate) segments: Vec<Range<usize>>,
}

#[derive(Debug, Clone)]
pub(crate) struct SizeIndex {
    order: Rc<[Rc<str>]>,
    positions: HashMap<Rc<str>, usize>,
    rows: Vec<RowHeight>,
    tree: SumTree,
    /// Always-mounted lead and trail items, outside the data-key namespace.
    fixed: [f64; 2],
    estimate: f64,
    epoch: u64,
    next_generation: u64,
    /// The list's main-axis padding after its last row (@ref LLP 1010
    /// §6.9): the scroll range runs this far past the rows' end.
    trailing: f64,
    /// And before its first row: the range starts this far before the
    /// rows' start, so a short list's end can be there.
    leading: f64,
    /// A row list's `gap`, which each row's height counts after it: the
    /// rows end that much before their heights' sum (`sizing.rs`).
    gap: f64,
    recalled: super::recalled::RecalledHeights,
    #[cfg(test)]
    rebuilds: usize,
    #[cfg(test)]
    anchor_key_visits: std::cell::Cell<usize>,
}

/// How far short of a fractional end a port at its end may report, in CSS
/// pixels or points: a browser's scroll range is whole pixels, rounded from a
/// fractional extent in Chrome (a 210.72 px extent in a 140 px port scrolls to
/// 71) and floored in WebKit (it stops at 70); native geometry rounds through
/// f32 and device pixels. A port less than this from the end is at it, on
/// every host, whatever the extent; a reader a whole pixel up is not.
pub(crate) const END_SLACK: f64 = 1.0;

impl SizeIndex {
    /// Zero estimates are legal, but cannot bootstrap a visible row by geometry.
    /// Choose a positive estimate for unmeasured content; measured zeroes are fine.
    pub(crate) fn new(estimated_height: f64) -> Result<Self, IndexError> {
        let estimate = valid_height(estimated_height)?;
        Ok(Self {
            order: Rc::from([]),
            positions: HashMap::new(),
            rows: Vec::new(),
            tree: SumTree::new(&[])?,
            fixed: [0.0; 2],
            estimate,
            epoch: 1,
            next_generation: 0,
            trailing: 0.0,
            leading: 0.0,
            gap: 0.0,
            recalled: super::recalled::RecalledHeights::default(),
            #[cfg(test)]
            rebuilds: 0,
            #[cfg(test)]
            anchor_key_visits: std::cell::Cell::new(0),
        })
    }

    /// [`Self::replace_keys_indexed`] of keys checked unique here.
    #[cfg(test)]
    pub(crate) fn replace_keys(&mut self, keys: Vec<Rc<str>>) -> Result<(), IndexError> {
        if self.order.as_ref() == keys.as_slice() {
            return Ok(());
        }
        let mut positions = HashMap::with_capacity(keys.len());
        for (i, key) in keys.iter().enumerate() {
            if positions.insert(key.clone(), i).is_some() {
                return Err(IndexError::DuplicateKey(key.to_string()));
            }
        }
        self.replace_keys_indexed(keys, positions)
    }

    /// Transactional membership rebuild from keys the caller already holds
    /// unique, with each one's position (`positions[keys[i]] == i`).
    /// Surviving keys retain heights and tokens; same-key content changes
    /// must separately call `invalidate_row`/`invalidate_all`. Deleted and
    /// later reinserted keys always receive new measurement generations.
    pub(crate) fn replace_keys_indexed(
        &mut self,
        keys: Vec<Rc<str>>,
        positions: HashMap<Rc<str>, usize>,
    ) -> Result<(), IndexError> {
        debug_assert_eq!(positions.len(), keys.len());
        if self.order.as_ref() == keys.as_slice() {
            return Ok(());
        }
        let mut rows = Vec::with_capacity(keys.len());
        let mut generation = self.next_generation;
        let fresh = self.positions.is_empty();
        let has_recalled = !self.recalled.is_empty();
        let mut survivors = 0usize;
        let mut restored = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            let row = if let Some(&old) = self.positions.get(key).filter(|_| !fresh) {
                survivors += 1;
                self.rows[old]
            } else {
                generation = next_generation(generation)?;
                if let Some(body) = has_recalled.then(|| self.recalled.get(key)).flatten() {
                    restored.push(i);
                    RowHeight {
                        height: body + self.gap,
                        generation,
                        measured_epoch: None,
                        source: HeightSource::Recalled,
                    }
                } else {
                    RowHeight {
                        height: self.estimate,
                        generation,
                        measured_epoch: None,
                        source: HeightSource::Estimate,
                    }
                }
            };
            rows.push(row);
        }
        let tree = SumTree::new(&rows)?;
        for i in restored {
            self.recalled.remove(&keys[i]);
        }
        if survivors < self.rows.len() {
            for (old, key) in self.order.iter().enumerate() {
                if !positions.contains_key(key) {
                    let row = self.rows[old];
                    if row.source != HeightSource::Estimate && row.height > self.gap {
                        self.recalled.put(Rc::clone(key), row.height - self.gap);
                    }
                }
            }
        }
        self.order = Rc::from(keys);
        self.positions = positions;
        self.rows = rows;
        self.tree = tree;
        self.next_generation = generation;
        #[cfg(test)]
        {
            self.rebuilds += 1;
        }
        Ok(())
    }

    /// `replace_keys` of the order that keeps rows `..start` and `end..` and
    /// puts `middle` between them, with the same result. Each middle key
    /// comes with the old position it moves from when the caller knows it
    /// (the key at that position, inside `start..end`); the others are
    /// looked up. It moves the kept rows and renumbers positions in one pass
    /// (O(N) copies, no key comparisons), and compares, looks up and
    /// allocates keys only for the looked-up ones: a live insert costs its
    /// own key.
    pub(crate) fn splice_keys(
        &mut self,
        start: usize,
        end: usize,
        middle: Vec<(Rc<str>, Option<usize>)>,
    ) -> Result<(), IndexError> {
        assert!(start <= end && end <= self.len(), "splice inside the order");
        // Per old middle position, its new position if its key survives.
        let mut moved: Vec<Option<usize>> = vec![None; end - start];
        let mut fresh = std::collections::BTreeSet::new();
        // Middle keys new to the index, which `positions` must gain.
        let mut added = Vec::new();
        let mut restored = Vec::new();
        let has_recalled = !self.recalled.is_empty();
        let mut generation = self.next_generation;
        let mut rows = Vec::with_capacity(self.len() - (end - start) + middle.len());
        rows.extend_from_slice(&self.rows[..start]);
        for (i, (key, from)) in middle.iter().enumerate() {
            let old = match *from {
                Some(old) => {
                    assert!(
                        (start..end).contains(&old)
                            && (Rc::ptr_eq(&self.order[old], key) || self.order[old] == *key),
                        "a moved key is the key at its old position"
                    );
                    Some(old)
                }
                None => {
                    if !fresh.insert(&**key) {
                        return Err(IndexError::DuplicateKey(key.to_string()));
                    }
                    match self.positions.get(&**key) {
                        Some(&old) if (start..end).contains(&old) => Some(old),
                        Some(_) => return Err(IndexError::DuplicateKey(key.to_string())),
                        None => None,
                    }
                }
            };
            rows.push(match old {
                Some(old) => {
                    if moved[old - start].replace(start + i).is_some() {
                        return Err(IndexError::DuplicateKey(key.to_string()));
                    }
                    self.rows[old]
                }
                None => {
                    added.push(i);
                    generation = next_generation(generation)?;
                    if let Some(body) = has_recalled.then(|| self.recalled.get(key)).flatten() {
                        restored.push(i);
                        RowHeight {
                            height: body + self.gap,
                            generation,
                            measured_epoch: None,
                            source: HeightSource::Recalled,
                        }
                    } else {
                        RowHeight {
                            height: self.estimate,
                            generation,
                            measured_epoch: None,
                            source: HeightSource::Estimate,
                        }
                    }
                }
            });
        }
        rows.extend_from_slice(&self.rows[end..]);
        self.tree.replace(&rows, &self.rows)?;
        for i in restored {
            self.recalled.remove(&middle[i].0);
        }
        for (rel, dst) in moved.iter().enumerate() {
            if dst.is_none() {
                let old = start + rel;
                let row = self.rows[old];
                if row.source != HeightSource::Estimate && row.height > self.gap {
                    self.recalled
                        .put(Rc::clone(&self.order[old]), row.height - self.gap);
                }
            }
        }
        let after = start + middle.len();
        self.positions.retain(|_, position| {
            if *position >= end {
                *position = *position - end + after;
            } else if *position >= start {
                match moved[*position - start] {
                    Some(new) => *position = new,
                    None => return false,
                }
            }
            true
        });
        for i in added {
            self.positions.insert(middle[i].0.clone(), start + i);
        }
        let mut order = Vec::with_capacity(rows.len());
        order.extend_from_slice(&self.order[..start]);
        order.extend(middle.into_iter().map(|(key, _)| key));
        order.extend_from_slice(&self.order[end..]);
        self.order = Rc::from(order);
        self.rows = rows;
        self.next_generation = generation;
        Ok(())
    }

    /// Everything a membership change decides, for comparing two paths.
    #[cfg(test)]
    pub(crate) fn fingerprint(&self) -> String {
        format!(
            "{:?} {:?} {:?} {} {} {:?} {:?} {:?}",
            self.order,
            self.positions
                .iter()
                .collect::<std::collections::BTreeMap<_, _>>(),
            self.rows,
            self.next_generation,
            self.epoch,
            self.tree.sums,
            self.tree.measured,
            self.recalled.ordered_entries()
        )
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn key(&self, index: usize) -> Option<&str> {
        self.order.get(index).map(|key| &**key)
    }

    /// The key at `index`, shared.
    pub(crate) fn shared_key(&self, index: usize) -> Option<&Rc<str>> {
        self.order.get(index)
    }

    pub(crate) fn position(&self, key: &str) -> Option<usize> {
        self.positions.get(key).copied()
    }

    pub(crate) fn height(&self, index: usize) -> Option<f64> {
        self.rows.get(index).map(|row| row.height)
    }

    /// Whether the row's height has not been measured in this incarnation
    /// (either the list estimate or a height recalled after leaving the source).
    pub(crate) fn estimated(&self, index: usize) -> bool {
        self.rows
            .get(index)
            .is_some_and(|row| row.source != HeightSource::Measured)
    }

    /// The lead plus the height of rows `[0, end)`, including `end == len()`; O(log N).
    pub(crate) fn prefix(&self, end: usize) -> Option<f64> {
        (end <= self.len()).then(|| self.fixed[0] + self.tree.prefix(end))
    }

    /// Where the rows end: their heights' sum, less the gap the last one
    /// counts after it.
    pub(crate) fn total_height(&self) -> f64 {
        self.fixed[0] + self.data_extent() + self.fixed[1]
    }

    pub(crate) fn data_extent(&self) -> f64 {
        (self.tree.total() - if self.rows.is_empty() { 0.0 } else { self.gap }).max(0.0)
    }

    pub(crate) fn first_in_port(&self, offset: f64, viewport: f64) -> Option<usize> {
        let band = self.band(offset, (offset + viewport).min(self.total_height()));
        (band.start < band.end).then_some(band.start)
    }

    pub(crate) fn fixed_anchor(&self, side: usize, within: f64) -> Anchor {
        Anchor {
            order: Rc::clone(&self.order),
            row: None,
            fixed: Some(side),
            within,
            bottom: false,
            follows_end: false,
            beyond: 0.0,
            raw: 0.0,
        }
    }

    pub(crate) fn fixed_size(&self, side: usize) -> f64 {
        self.fixed[side]
    }

    pub(crate) fn measure_fixed(&mut self, side: usize, size: f64) -> Result<(), IndexError> {
        let size = valid_height(size)?;
        let extent = self.fixed[1 - side] + self.data_extent() + size;
        if !extent.is_finite() || extent > f64::from(f32::MAX) {
            return Err(IndexError::ExtentOverflow);
        }
        self.fixed[side] = size;
        Ok(())
    }

    /// The gap each row's height counts after it.
    pub(crate) fn item_gap(&self) -> f64 {
        self.gap
    }

    /// A new estimate (`estimate`, the gap after a row included) and gap:
    /// the rows at `kept` (sorted positions) keep their sizes and
    /// measurements, moved by the change of gap, but for one of no extent
    /// (not displayed, so no gap around it), which stays at none; every
    /// other row takes the estimate, unmeasured. O(N).
    pub(crate) fn resize(
        &mut self,
        estimate: f64,
        gap: f64,
        kept: &[usize],
    ) -> Result<(), IndexError> {
        let estimate = valid_height(estimate)?;
        let gap = valid_height(gap)?;
        let estimate_changed = (estimate - gap).to_bits() != (self.estimate - self.gap).to_bits();
        let mut rows = self.rows.clone();
        for (i, row) in rows.iter_mut().enumerate() {
            if kept.binary_search(&i).is_ok() {
                if row.height > 0.0 {
                    row.height = (row.height - self.gap + gap).max(gap);
                }
            } else {
                row.height = estimate;
                row.measured_epoch = None;
                row.source = HeightSource::Estimate;
            }
        }
        self.tree = SumTree::new(&rows)?;
        self.rows = rows;
        self.estimate = estimate;
        self.gap = gap;
        if estimate_changed {
            self.recalled.clear();
        }
        Ok(())
    }

    /// Sufficient bound only: caller bounds every candidate leaf and padding by H.
    /// With B >= 1 power-of-two leaves, monotone nonnegative addition bounds
    /// each subtree by its leaf count * H: doubling that bound is exact in f64.
    /// The root is <= B*H, and either padded addition order is <= 4*B*H
    /// (two more exact doublings). Dividing f32::MAX by 4*B is exact too.
    /// Retained/denoised leaves are <= the current root; revived zeros use the
    /// estimate. No approximate accumulation or changed-leaf overlay is needed.
    pub(crate) fn padded_extent_definitely_fits(&self, max_value: f64) -> bool {
        max_value >= 0.0 && max_value <= (f32::MAX as f64) / (4.0 * self.tree.base as f64)
    }

    /// Predict changed leaves with the sum tree's exact addition grouping.
    /// The overlay stays empty/allocation-free until a height actually changes.
    pub(crate) fn preview_heights(&self) -> HeightPreview<'_> {
        HeightPreview {
            tree: &self.tree,
            sums: None,
        }
    }

    /// The rows and the padding after them: past every offset a port takes.
    pub(crate) fn scroll_extent(&self) -> f64 {
        self.total_height() + self.trailing
    }

    /// The padding after the last row, as the list's layout resolved it:
    /// signed, a negative content inset (LLP 1123 D14) ending the range short
    /// of the rows' end.
    pub(crate) fn set_trailing(&mut self, trailing: f64) {
        self.trailing = if trailing.is_finite() { trailing } else { 0.0 };
    }

    pub(crate) fn trailing(&self) -> f64 {
        self.trailing
    }

    /// The padding before the first row, as the list's style resolved it:
    /// signed, a negative content inset (LLP 1123 D14) starting the range past
    /// the first row's start.
    pub(crate) fn set_leading(&mut self, leading: f64) {
        self.leading = if leading.is_finite() { leading } else { 0.0 };
    }

    pub(crate) fn leading(&self) -> f64 {
        self.leading
    }

    /// First row whose bottom is strictly after `offset`; zero-height prefixes
    /// are skipped in O(log N). At/past total height there is no containing row.
    pub(crate) fn row_at(&self, offset: f64) -> Result<Option<usize>, IndexError> {
        valid_geometry(offset)?;
        Ok((offset >= self.fixed[0])
            .then(|| self.tree.find(offset - self.fixed[0], false))
            .flatten())
    }

    pub(crate) fn measurement_token(&self, key: &str) -> Option<MeasurementToken> {
        self.position(key).map(|i| MeasurementToken {
            epoch: self.epoch,
            generation: self.rows[i].generation,
        })
    }

    /// [`SizeIndex::measurement_token`] by position.
    pub(crate) fn measurement_token_at(&self, index: usize) -> Option<MeasurementToken> {
        self.rows.get(index).map(|row| MeasurementToken {
            epoch: self.epoch,
            generation: row.generation,
        })
    }

    pub(crate) fn is_measured(&self, key: &str) -> bool {
        self.position(key)
            .is_some_and(|i| self.rows[i].measured_epoch == Some(self.epoch))
    }

    /// [`SizeIndex::is_measured`] by position (keys are unique), without a
    /// key lookup.
    pub(crate) fn is_measured_at(&self, index: usize) -> bool {
        self.rows
            .get(index)
            .is_some_and(|row| row.measured_epoch == Some(self.epoch))
    }

    /// Current measurements for a nonempty geometric band, in O(log N).
    pub(crate) fn range_measured(&self, range: Range<usize>) -> bool {
        !range.is_empty() && self.tree.min_epoch(range) >= self.epoch
    }

    /// O(1) invalidation for width/typography/global content changes. No row scan
    /// or height reset: existing heights remain estimates until measured again.
    pub(crate) fn invalidate_all(&mut self) -> Result<(), IndexError> {
        self.epoch = next_generation(self.epoch)?;
        Ok(())
    }

    /// O(log N) keyed invalidation for changed content or remounted row roots.
    pub(crate) fn invalidate_row(&mut self, key: &str) -> Result<MeasurementToken, IndexError> {
        let i = self
            .position(key)
            .ok_or_else(|| IndexError::UnknownKey(key.to_owned()))?;
        let generation = next_generation(self.next_generation)?;
        self.next_generation = generation;
        self.rows[i].generation = generation;
        self.rows[i].measured_epoch = None;
        self.tree.set_epoch(i, 0);
        Ok(MeasurementToken {
            epoch: self.epoch,
            generation,
        })
    }

    /// Add `delta` over the rows in `range` whose heights are estimates, in
    /// equal parts, none below zero: a restored position's items above it
    /// (LLP 1070 §4.2) keep the start they had. O(k log N).
    pub(crate) fn spread_estimates(
        &mut self,
        range: Range<usize>,
        delta: f64,
    ) -> Result<(), IndexError> {
        if !delta.is_finite() || delta.abs() < 0.01 {
            return Ok(());
        }
        let range = range.start.min(self.rows.len())..range.end.min(self.rows.len());
        let open: Vec<usize> = range
            .filter(|&i| self.rows[i].measured_epoch != Some(self.epoch))
            .collect();
        if open.is_empty() {
            return Ok(());
        }
        let part = delta / open.len() as f64;
        for i in open {
            let height = (self.rows[i].height + part).max(0.0);
            self.tree.set(i, height)?;
            self.rows[i].height = height;
        }
        Ok(())
    }

    /// Returns false for stale, deleted, or mismatched rows. Errors never mutate
    /// metadata; NaN/infinite/negative heights are rejected even for stale reports.
    /// Whether a remeasure at `size` is noise on row `index`'s measured
    /// height: within [`MEASURE_NOISE`] and on the same side of zero (a
    /// zero-height row is skipped by windows and revived by invalidation).
    pub(crate) fn noise_at(&self, index: usize, size: f64) -> bool {
        self.is_measured_at(index)
            && self
                .height(index)
                .is_some_and(|h| (h == 0.0) == (size == 0.0) && (h - size).abs() <= MEASURE_NOISE)
    }
    /// The height a remeasure at `size` leaves row `index`: its measured
    /// height where the remeasure is noise, else `size`.
    pub(crate) fn denoised(&self, index: usize, size: f64) -> f64 {
        if self.noise_at(index, size) {
            self.height(index).unwrap_or(size)
        } else {
            size
        }
    }
    /// Drop departed-key height recall on cross-size or typography invalidation
    /// (ordinary non-in-place data updates call `invalidate_all` alone and keep it).
    pub(crate) fn clear_recalled(&mut self) {
        self.recalled.clear();
    }

    /// A previous plan's measured size estimates a surviving row until the new
    /// layout measures it. A zero estimate would keep changed content offscreen.
    pub(super) fn seed_height(&mut self, key: &str, size: f64) -> Result<(), IndexError> {
        if let Some(i) = self.position(key).filter(|_| size > 0.0) {
            self.tree.set(i, size)?;
            self.rows[i].height = size;
            self.rows[i].source = HeightSource::Measured;
        }
        Ok(())
    }

    /// Update an unmeasured row's height to its positive provisional laid-out
    /// size without marking it measured or upgrading `source` (LLP 1010 §6.5).
    pub(super) fn set_provisional_height_at(
        &mut self,
        i: usize,
        height: f64,
    ) -> Result<bool, IndexError> {
        let height = valid_height(height)?;
        if height <= 0.0
            || self.rows.get(i).is_none_or(|row| {
                row.measured_epoch == Some(self.epoch)
                    || (row.height - height).abs() <= MEASURE_NOISE
            })
        {
            return Ok(false);
        }
        self.tree.set(i, height)?;
        self.rows[i].height = height;
        Ok(true)
    }

    pub(crate) fn set_measured_height(
        &mut self,
        key: &str,
        token: MeasurementToken,
        height: f64,
    ) -> Result<bool, IndexError> {
        match self.position(key) {
            Some(i) => self.set_measured_height_at(i, token, height),
            None => valid_height(height).map(|_| false),
        }
    }

    /// [`SizeIndex::set_measured_height`] by position (keys are unique).
    pub(crate) fn set_measured_height_at(
        &mut self,
        i: usize,
        token: MeasurementToken,
        height: f64,
    ) -> Result<bool, IndexError> {
        let height = valid_height(height)?;
        if self.measurement_token_at(i) != Some(token) {
            return Ok(false);
        }
        // The same height measured again this epoch: nothing to write.
        if self.rows[i].height.to_bits() == height.to_bits()
            && self.rows[i].measured_epoch == Some(self.epoch)
        {
            return Ok(true);
        }
        self.tree.set(i, height)?;
        self.rows[i].height = height;
        self.rows[i].measured_epoch = Some(self.epoch);
        self.rows[i].source = HeightSource::Measured;
        self.tree.set_epoch(i, self.epoch);
        Ok(true)
    }

    /// Geometry is nonnegative and finite. Clamp overscroll to the logical extent;
    /// a zero-height scrollport has no window (explicit pins can remain mounted).
    /// Missing pin keys are ignored; the array makes the two-pin budget explicit.
    pub(crate) fn window(
        &self,
        offset: f64,
        viewport: f64,
        pins: [Option<&str>; 2],
    ) -> Result<Window, IndexError> {
        self.window_led(offset, viewport, [viewport, viewport], pins)
    }
    /// [`SizeIndex::window`] with its overscan `lead` before and after the
    /// viewport given, rather than one viewport each side.
    pub(crate) fn window_led(
        &self,
        offset: f64,
        viewport: f64,
        lead: [f64; 2],
        pins: [Option<&str>; 2],
    ) -> Result<Window, IndexError> {
        let offset = self.clamp_offset(offset, viewport)?;
        let end = (offset + viewport).min(self.total_height());
        let visible = self.band(offset, end);
        let overscan = self.band(
            (offset - lead[0]).max(0.0),
            (end + lead[1]).min(self.total_height()),
        );
        let mut ranges = self.tree.positive_ranges(&overscan);
        for key in pins.into_iter().flatten() {
            if let Some(i) = self.position(key) {
                ranges.push(i..i + 1);
            }
        }
        ranges.sort_unstable_by_key(|range| range.start);
        let mut segments: Vec<Range<usize>> = Vec::with_capacity(3);
        for range in ranges {
            if let Some(last) = segments.last_mut() {
                if range.start <= last.end {
                    last.end = last.end.max(range.end);
                    continue;
                }
            }
            segments.push(range);
        }
        Ok(Window {
            offset,
            visible,
            overscan,
            segments,
        })
    }

    /// The keys in order, shared: what an update replaces is still readable.
    pub(crate) fn order(&self) -> Rc<[Rc<str>]> {
        Rc::clone(&self.order)
    }

    /// O(log N), no key copy. `follow_end` opts into following only if the clamped
    /// offset is at the end of a nonzero scrollport within host rounding tolerance.
    /// Otherwise preserve the first visible key's top relative to the scrollport
    /// (even if it shrinks), unless the offset is at the start: there, as CSS
    /// scroll anchoring selects no anchor at a zero offset (Chrome's
    /// `ScrollAnchor`), the list stays at its start and rows inserted above
    /// show (mail F8: a mail list's newest message, a row Undo puts back).
    pub(crate) fn capture_anchor(
        &self,
        raw: f64,
        viewport: f64,
        follow_end: bool,
    ) -> Result<Anchor, IndexError> {
        self.capture_anchor_excluding(raw, viewport, follow_end, &[])
    }

    /// A committed reorder anchors a visible row none of its drops moved, and
    /// a report one it does not measure for the first time
    /// (`capture_report_anchor`). If those fill the port, the anchor has no
    /// row and keeps the offset. `within` is signed: a successor below the
    /// port's top must stay below it after the move.
    pub(crate) fn capture_anchor_excluding(
        &self,
        raw: f64,
        viewport: f64,
        follow_end: bool,
        excluded: &[&str],
    ) -> Result<Anchor, IndexError> {
        let offset = self.clamp_offset(raw, viewport)?;
        // The end is judged where the port is, padding before the rows
        // included: a short list's end is in it (LLP 1010 §6.9).
        let max = self.max_offset(viewport);
        let at = raw.min(max).max(-self.leading);
        let follows_end = follow_end && viewport > 0.0 && max - at < END_SLACK;
        // An end it follows wins: a short transcript is at both edges.
        let fixed = if offset > 0.0 && offset < self.fixed[0] {
            Some(0)
        } else if self.fixed[1] > 0.0 && offset >= self.fixed[0] + self.data_extent() {
            Some(1)
        } else {
            None
        };
        let mut row = if fixed.is_some() || (offset <= 0.0 && !follows_end) {
            None
        } else {
            self.tree.find(offset - self.fixed[0], false)
        };
        let mut within = fixed.map_or_else(
            || row.map_or(0.0, |i| (offset - self.prefix(i).unwrap()).max(0.0)),
            |side| {
                offset
                    - if side == 0 {
                        0.0
                    } else {
                        self.fixed[0] + self.data_extent()
                    }
            },
        );
        // A set: a report can list every row the port shows
        let excluded: std::collections::HashSet<&str> = excluded.iter().copied().collect();
        while !follows_end && row.is_some_and(|i| self.key(i).is_some_and(|k| excluded.contains(k)))
        {
            row = self
                .next_shown(row.unwrap())
                .filter(|&i| self.prefix(i).unwrap() < offset + viewport);
            within = row.map_or(offset, |i| offset - self.prefix(i).unwrap());
        }
        Ok(Anchor {
            order: Rc::clone(&self.order),
            row,
            fixed,
            within,
            bottom: false,
            follows_end,
            beyond: (raw - max).max(0.0),
            raw,
        })
    }

    /// The first row after row `i` with a size of its own: the height tree's
    /// lookup from `i`'s end in the tree's own terms, which is that row's
    /// bottom to the bit and passes the hidden rows after it, and past a row
    /// that is only its gap (a zero-width card).
    fn next_shown(&self, mut i: usize) -> Option<usize> {
        loop {
            let next = self.tree.find(
                self.tree
                    .prefix(i.checked_add(1).filter(|&e| e <= self.len())?),
                false,
            )?;
            if self.height(next)? - self.gap > 0.0 {
                return Some(next);
            }
            i = next;
        }
    }

    /// A report's anchor (`capture_anchor`), unless its row is among
    /// `first_measured`, the rows the report measures for the first time:
    /// that row's place was the estimate's, and its first height would move
    /// the rows the reader sees below it, whose place was measured (a page
    /// that landed above a reader at the top, the port's top in its last
    /// row). Then the next row the port shows that the report does not
    /// measure for the first time holds the place, as a committed drop's
    /// anchor skips the rows it moved; with none, the row itself. A row
    /// measured before keeps the place however its height changes, as it does
    /// on an update, so a row that grows at its end does not scroll out from
    /// under its reader.
    pub(crate) fn capture_report_anchor(
        &self,
        raw: f64,
        viewport: f64,
        follow_end: bool,
        first_measured: &[&str],
    ) -> Result<Anchor, IndexError> {
        let anchor = self.capture_anchor(raw, viewport, follow_end)?;
        let estimated =
            (anchor.row.and_then(|i| self.key(i))).is_some_and(|key| first_measured.contains(&key));
        if estimated {
            let past = self.capture_anchor_excluding(raw, viewport, follow_end, first_measured)?;
            if past.row.is_some() {
                return Ok(past);
            }
        }
        Ok(anchor)
    }

    /// @ref LLP 1168.000 D1.2 — the anchor of a list that opens at its end
    /// when an update puts rows before its window: the last row the port
    /// shows, by key, and the distance from that row's end to the port's
    /// bottom. It is taken at a zero offset too, where the first visible row
    /// would anchor nothing, so a page that lands above a reader at the top
    /// of the loaded window leaves them where they were reading; a leading
    /// row or a separator that moves with the page cannot take them along.
    /// A port below the rows (in the padding after them) holds the last row
    /// with a height.
    /// An end it follows wins, as in [`Self::capture_anchor`].
    pub(crate) fn capture_bottom_anchor(
        &self,
        raw: f64,
        viewport: f64,
        follow_end: bool,
    ) -> Result<Anchor, IndexError> {
        let anchor = self.capture_anchor(raw, viewport, follow_end)?;
        if anchor.follows_end {
            return Ok(anchor);
        }
        // The port's bottom where the port is, in the padding before the
        // rows too (`capture_anchor` has refused a bad offset or port).
        let bottom = raw.min(self.max_offset(viewport)).max(-self.leading) + viewport;
        // In the rows' coordinates; a bottom inside fixed content keeps the
        // top anchor, which holds a fixed region by its own identity.
        let data = bottom - self.fixed[0];
        if self.fixed != [0.0; 2] && !(0.0..=self.data_extent()).contains(&data) {
            return Ok(anchor);
        }
        // Below the rows, the last row with a height: a zero-height tail
        // shows nothing to keep.
        let row = (self.tree.find(data, true)).or_else(|| self.tree.find(self.tree.total(), true));
        let within = row.map_or(0.0, |i| data - self.tree.prefix(i + 1));
        Ok(Anchor {
            row,
            fixed: None,
            within,
            bottom: row.is_some(),
            ..anchor
        })
    }

    /// The anchors a committed reorder chooses from: the first visible row's,
    /// then, while that row is one of `dropped`, the next visible row's. An
    /// update anchors the first whose row it did not move by a drop.
    pub(crate) fn capture_drop_anchors(
        &self,
        raw: f64,
        viewport: f64,
        follow_end: bool,
        dropped: &[&str],
    ) -> Result<Vec<Anchor>, IndexError> {
        let mut skipped = Vec::new();
        let mut anchors = Vec::new();
        loop {
            let anchor = self.capture_anchor_excluding(raw, viewport, follow_end, &skipped)?;
            // An anchor that follows the end holds no row to skip.
            let key = Self::anchor_key(&anchor).filter(|_| !anchor.follows_end);
            let key = key.and_then(|k| dropped.iter().copied().find(|d| *d == k));
            anchors.push(anchor);
            match key {
                Some(k) => skipped.push(k),
                None => return Ok(anchors),
            }
        }
    }

    /// The position, in the order it was taken on, of the row an anchor holds.
    pub(crate) fn anchor_row(anchor: &Anchor) -> Option<usize> {
        anchor.row
    }

    /// The key of the row an anchor holds.
    pub(crate) fn anchor_key(anchor: &Anchor) -> Option<&str> {
        anchor.row.map(|i| anchor.order[i].as_ref())
    }

    /// A drop moved a surviving key past an old neighbour. Insertions and
    /// deletions alone do not change its order among surviving rows.
    pub(crate) fn moved_since(&self, anchor: &Anchor, key: &str) -> bool {
        if Rc::ptr_eq(&self.order, &anchor.order) {
            return false;
        }
        let Some(now) = self.position(key) else {
            return false;
        };
        let Some(old) = anchor.order.iter().position(|k| {
            #[cfg(test)]
            self.anchor_key_visits.set(self.anchor_key_visits.get() + 1);
            k.as_ref() == key
        }) else {
            return false;
        };
        anchor.order[..old]
            .iter()
            .rev()
            .find_map(|k| self.position(k))
            .is_some_and(|p| p > now)
            || anchor.order[old + 1..]
                .iter()
                .find_map(|k| self.position(k))
                .is_some_and(|p| p < now)
    }

    /// An anchor at `key`'s item, `within` into it, however that compares
    /// with the item's estimate: a restored position (LLP 1070 §4.2), held
    /// until the item is measured.
    pub(crate) fn anchor_at(&self, key: &str, within: f64) -> Option<Anchor> {
        Some(Anchor {
            order: Rc::clone(&self.order),
            row: Some(self.position(key)?),
            fixed: None,
            within,
            bottom: false,
            follows_end: false,
            beyond: 0.0,
            raw: 0.0,
        })
    }

    /// Whether the anchor follows the end.
    pub(crate) fn follows_end(anchor: &Anchor) -> bool {
        anchor.follows_end
    }

    /// Whether restoration preserves the row's position without clamping.
    /// An offset exactly on either boundary still preserves relative travel.
    pub(crate) fn kept_row(&self, anchor: &Anchor, viewport: f64) -> bool {
        !anchor.follows_end
            && self
                .anchor_position(anchor, viewport)
                .is_some_and(|offset| (-self.leading..=self.max_offset(viewport)).contains(&offset))
    }

    /// O(log N) while the anchor survives. Deletion fallback scans the old order
    /// only after structural edits (which already permit an index rebuild).
    /// Drop/recapture the anchor after applying the correction; retaining many old
    /// anchors would retain their old O(N) key snapshots too.
    fn anchor_position(&self, anchor: &Anchor, viewport: f64) -> Option<f64> {
        if let Some(side) = anchor.fixed {
            return Some(
                anchor.within
                    + if side == 0 {
                        0.0
                    } else {
                        self.fixed[0] + self.data_extent()
                    },
            );
        }
        let row = self.surviving_row(anchor)?;
        Some(if anchor.bottom {
            self.prefix(row + 1)? + anchor.within - viewport
        } else {
            self.prefix(row)? + anchor.within
        })
    }

    pub(super) fn surviving_row(&self, anchor: &Anchor) -> Option<usize> {
        let old = anchor.row?;
        self.position(&anchor.order[old]).or_else(|| {
            anchor.order[old + 1..]
                .iter()
                .chain(anchor.order[..old].iter().rev())
                .find_map(|key| self.position(key))
        })
    }

    /// Ported to the JS target as `host/web-js/list.js` `restoreAnchor`.
    pub(crate) fn restore_anchor(&self, anchor: &Anchor, viewport: f64) -> Result<f64, IndexError> {
        valid_geometry(viewport)?;
        let max = self.max_offset(viewport);
        if anchor.follows_end {
            return Ok(max + anchor.beyond);
        }
        if anchor.row.is_none() && anchor.fixed.is_none() {
            if anchor.beyond > 0.0 {
                return Ok(anchor.raw);
            }
            return self.clamp_offset(anchor.raw, viewport);
        }
        Ok(self
            .anchor_position(anchor, viewport)
            .map_or(0.0, |offset| {
                offset.max(-self.leading).min(max) + anchor.beyond
            }))
    }

    fn band(&self, start: f64, end: f64) -> Range<usize> {
        let start = (start - self.fixed[0]).max(0.0);
        let end = (end - self.fixed[0]).max(0.0).min(self.data_extent());
        let first = self.tree.find(start, false).unwrap_or(self.len());
        if start >= end {
            return first..first;
        }
        let last = self.tree.find(end, true).map_or(self.len(), |i| i + 1);
        first..last
    }

    /// The farthest a port of `viewport` scrolls: lead, data, trail and the
    /// padding after the trail, less the port. Offsets count from the content
    /// origin before the lead. A shorter list ends in the padding before it,
    /// down to `scrollTop` 0 (LLP 1010 §6.9).
    pub(crate) fn max_offset(&self, viewport: f64) -> f64 {
        (self.total_height() + self.trailing - viewport).max(-self.leading)
    }

    /// A port in the leading padding (a negative offset, LLP 1010 §6.9)
    /// clamps to the content origin before the lead.
    fn clamp_offset(&self, offset: f64, viewport: f64) -> Result<f64, IndexError> {
        if !offset.is_finite() {
            return Err(IndexError::InvalidGeometry);
        }
        valid_geometry(viewport)?;
        Ok(offset.min(self.max_offset(viewport)).max(0.0))
    }
}

fn next_generation(generation: u64) -> Result<u64, IndexError> {
    generation
        .checked_add(1)
        .ok_or(IndexError::GenerationExhausted)
}

fn valid_height(value: f64) -> Result<f64, IndexError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value.max(0.0))
    } else {
        Err(IndexError::InvalidHeight)
    }
}

fn valid_geometry(value: f64) -> Result<(), IndexError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(IndexError::InvalidGeometry)
    }
}

/// A sum tree avoids subtractive Fenwick updates leaving negative residue after
/// many measurements. Only O(log N) ancestors are recomputed from their children.
#[derive(Debug, Clone)]
struct SumTree {
    sums: Vec<f64>,
    measured: Vec<u64>,
    base: usize,
    len: usize,
    zeros: usize,
    #[cfg(test)]
    visits: std::cell::Cell<usize>,
}

pub(crate) struct HeightPreview<'a> {
    tree: &'a SumTree,
    sums: Option<HashMap<usize, f64>>,
}

impl HeightPreview<'_> {
    pub(crate) fn set_height(&mut self, position: usize, height: f64) {
        let mut node = self.tree.base + position;
        let old = self
            .sums
            .as_ref()
            .and_then(|s| s.get(&node))
            .copied()
            .unwrap_or(self.tree.sums[node]);
        if height == old {
            return;
        }
        let sums = self.sums.get_or_insert_with(HashMap::new);
        sums.insert(node, height);
        while node > 1 {
            node /= 2;
            let left = sums
                .get(&(node * 2))
                .copied()
                .unwrap_or(self.tree.sums[node * 2]);
            let right = sums
                .get(&(node * 2 + 1))
                .copied()
                .unwrap_or(self.tree.sums[node * 2 + 1]);
            sums.insert(node, left + right);
        }
    }

    pub(crate) fn total_height(&self) -> f64 {
        self.sums
            .as_ref()
            .and_then(|s| s.get(&1))
            .copied()
            .unwrap_or(self.tree.total())
    }
}

impl SumTree {
    fn capacity(len: usize) -> Result<usize, IndexError> {
        len.max(1)
            .checked_next_power_of_two()
            .and_then(|base| base.checked_mul(2))
            .filter(|&capacity| capacity <= isize::MAX as usize / std::mem::size_of::<f64>())
            .ok_or(IndexError::CapacityOverflow)
    }

    fn new(rows: &[RowHeight]) -> Result<Self, IndexError> {
        let capacity = Self::capacity(rows.len())?;
        let mut tree = Self {
            sums: vec![0.0; capacity],
            measured: vec![u64::MAX; capacity],
            base: capacity / 2,
            len: 0,
            zeros: 0,
            #[cfg(test)]
            visits: std::cell::Cell::new(0),
        };
        tree.fill(rows);
        if !tree.total().is_finite() {
            return Err(IndexError::ExtentOverflow);
        }
        Ok(tree)
    }

    /// `previous` is the current row snapshot, retained until the splice commits.
    fn replace(&mut self, rows: &[RowHeight], previous: &[RowHeight]) -> Result<(), IndexError> {
        let capacity = Self::capacity(rows.len())?;
        if capacity != self.sums.len() {
            *self = Self::new(rows)?;
            return Ok(());
        }
        self.fill(rows);
        if !self.total().is_finite() {
            self.fill(previous);
            return Err(IndexError::ExtentOverflow);
        }
        Ok(())
    }

    fn fill(&mut self, rows: &[RowHeight]) {
        let base = self.base;
        if rows.len() < self.len {
            self.sums[base + rows.len()..base + self.len].fill(0.0);
            self.measured[base + rows.len()..base + self.len].fill(u64::MAX);
        }
        self.zeros = 0;
        for (i, row) in rows.iter().enumerate() {
            self.sums[base + i] = row.height;
            self.measured[base + i] = row.measured_epoch.unwrap_or(0);
            self.zeros += usize::from(row.height == 0.0);
        }
        for node in (1..base).rev() {
            self.sums[node] = self.sums[node * 2] + self.sums[node * 2 + 1];
            self.measured[node] = self.measured[node * 2].min(self.measured[node * 2 + 1]);
        }
        self.len = rows.len();
    }

    fn total(&self) -> f64 {
        self.sums[1]
    }

    /// Prune whole zero-height subtrees, including gaps inside the endpoint band.
    /// Work depends on selected rows and tree depth, not on the gap's row count.
    fn positive_ranges(&self, band: &Range<usize>) -> Vec<Range<usize>> {
        let mut ranges = Vec::with_capacity(3);
        if !band.is_empty() {
            if self.zeros == 0 {
                // Keep the usual all-positive window lookup O(log N).
                ranges.push(band.clone());
            } else {
                self.collect_positive(1, 0..self.base, band, &mut ranges);
            }
        }
        ranges
    }

    fn collect_positive(
        &self,
        node: usize,
        span: Range<usize>,
        band: &Range<usize>,
        ranges: &mut Vec<Range<usize>>,
    ) {
        #[cfg(test)]
        self.visits.set(self.visits.get() + 1);
        if self.sums[node] == 0.0 || span.end <= band.start || span.start >= band.end {
            return;
        }
        if node >= self.base {
            if let Some(last) = ranges.last_mut() {
                if last.end == span.start {
                    last.end = span.end;
                    return;
                }
            }
            ranges.push(span);
            return;
        }
        let middle = span.start + (span.end - span.start) / 2;
        self.collect_positive(node * 2, span.start..middle, band, ranges);
        self.collect_positive(node * 2 + 1, middle..span.end, band, ranges);
    }

    fn set(&mut self, index: usize, height: f64) -> Result<(), IndexError> {
        // Check the new root before publishing any writes; overflow is atomic.
        let mut node = self.base + index;
        let mut sum = height;
        while node > 1 {
            sum += self.sums[node ^ 1];
            node /= 2;
        }
        if !sum.is_finite() {
            return Err(IndexError::ExtentOverflow);
        }
        let mut node = self.base + index;
        self.zeros = self.zeros - usize::from(self.sums[node] == 0.0) + usize::from(height == 0.0);
        self.sums[node] = height;
        while node > 1 {
            node /= 2;
            self.sums[node] = self.sums[node * 2] + self.sums[node * 2 + 1];
        }
        Ok(())
    }

    fn prefix(&self, end: usize) -> f64 {
        if end == self.len {
            return self.total();
        }
        let mut node = 1;
        let mut span = self.base;
        let mut remaining = end;
        let mut before = 0.0;
        let mut after = self.total();
        while node < self.base {
            #[cfg(test)]
            self.visits.set(self.visits.get() + 1);
            span /= 2;
            let middle = self.split(node, before, after);
            node *= 2;
            if remaining >= span {
                before = middle;
                node += 1;
                remaining -= span;
            } else {
                after = middle;
            }
        }
        before
    }

    // Different associations of floating-point sums can disagree by an ulp.
    // Share the same parent-bounded splits between prefix and lookup so prefix
    // positions never decrease, and never assign rounding residue to zero rows.
    fn split(&self, node: usize, before: f64, after: f64) -> f64 {
        let left = self.sums[node * 2];
        if left == 0.0 {
            before
        } else if self.sums[node * 2 + 1] == 0.0 {
            after
        } else {
            (before + left).min(after)
        }
    }

    /// inclusive=true finds the first bottom >= offset (end of a half-open band),
    /// false finds the first bottom > offset (start of that band).
    fn find(&self, offset: f64, inclusive: bool) -> Option<usize> {
        if self.len == 0 || self.total() == 0.0 {
            return None;
        }
        let contains = |bottom: f64| {
            if inclusive {
                bottom >= offset
            } else {
                bottom > offset
            }
        };
        if !contains(self.total()) {
            return None;
        }
        let mut node = 1;
        let mut before = 0.0;
        let mut after = self.total();
        while node < self.base {
            #[cfg(test)]
            self.visits.set(self.visits.get() + 1);
            let bottom = self.split(node, before, after);
            node *= 2;
            if contains(bottom) {
                after = bottom;
            } else {
                before = bottom;
                node += 1;
            }
        }
        let index = node - self.base;
        (index < self.len).then_some(index)
    }
}

#[cfg(test)]
#[path = "index_report_tests.rs"]
mod report_tests;
#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
