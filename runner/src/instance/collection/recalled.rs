//! Bounded height recall for keys that leave a virtualized list's `for` source
//! (LLP 1010 §6.5): stores only positive measured body heights (`height - gap`)
//! so windowed slices (`rows.slice(start, start + size)`) that slide back place
//! returning keys at their last measured height without caching row instances.
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// At most this many departed keys' body heights per list, least recently
/// evicted first (matching `nest::KEPT_POSITIONS`).
pub(crate) const RECALLED_HEIGHTS: usize = 4096;

#[derive(Debug, Default, Clone)]
pub(crate) struct RecalledHeights {
    entries: HashMap<Rc<str>, (f64, u64)>,
    order: BTreeMap<u64, Rc<str>>,
    stamp: u64,
}

impl RecalledHeights {
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn get(&self, key: &str) -> Option<f64> {
        self.entries.get(key).map(|&(body, _)| body)
    }

    pub(crate) fn remove(&mut self, key: &str) {
        if let Some((_, stamp)) = self.entries.remove(key) {
            self.order.remove(&stamp);
        }
    }

    pub(crate) fn put(&mut self, key: Rc<str>, body: f64) {
        if !body.is_finite() || body <= 0.0 {
            return;
        }
        if let Some((_, old_stamp)) = self.entries.remove(&key) {
            self.order.remove(&old_stamp);
        }
        self.stamp += 1;
        self.order.insert(self.stamp, Rc::clone(&key));
        self.entries.insert(key, (body, self.stamp));
        while self.entries.len() > RECALLED_HEIGHTS {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    /// Deterministically ordered `(key, body)` pairs (oldest to newest), for
    /// comparing splice and full-rebuild paths in tests.
    #[cfg(test)]
    pub(crate) fn ordered_entries(&self) -> Vec<(&str, f64)> {
        self.order
            .values()
            .filter_map(|k| self.entries.get(k).map(|&(body, _)| (&**k, body)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::index::SizeIndex;
    use super::*;

    fn keys(range: std::ops::Range<usize>) -> Vec<Rc<str>> {
        range.map(|i| Rc::from(format!("k{i}"))).collect()
    }

    #[test]
    fn recalled_lru_bounds_capacity_and_evicts_oldest() {
        let mut cache = RecalledHeights::default();
        for i in 0..RECALLED_HEIGHTS {
            cache.put(Rc::from(format!("k{i}")), 40.0 + i as f64);
        }
        assert_eq!(cache.len(), RECALLED_HEIGHTS);
        // Refresh k0 so k1 becomes the oldest entry.
        cache.put(Rc::from("k0"), 99.0);
        cache.put(Rc::from("overflow"), 120.0);
        assert_eq!(cache.len(), RECALLED_HEIGHTS);
        assert_eq!(cache.get("k0"), Some(99.0));
        assert_eq!(cache.get("k1"), None);
        assert_eq!(cache.get("overflow"), Some(120.0));
        // Nonpositive/nonfinite heights are never admitted.
        cache.put(Rc::from("zero"), 0.0);
        cache.put(Rc::from("neg"), -5.0);
        cache.put(Rc::from("nan"), f64::NAN);
        assert_eq!(cache.get("zero"), None);
        assert_eq!(cache.get("neg"), None);
        assert_eq!(cache.get("nan"), None);
    }

    #[test]
    fn sliding_window_recalls_measured_heights_through_invalidate_all_and_re_eviction() {
        let mut index = SizeIndex::new(32.0).unwrap();
        index.replace_keys(keys(0..10)).unwrap();
        for (i, h) in [(0, 80.0), (1, 140.0), (2, 0.0), (3, 64.0)] {
            let k = format!("k{i}");
            let t = index.measurement_token(&k).unwrap();
            assert!(index.set_measured_height(&k, t, h).unwrap());
        }
        // Unmeasured k4 stays at the list estimate (32.0).
        // Simulate update_data: slide window off 0..5, then invalidate_all().
        index.replace_keys(keys(5..15)).unwrap();
        index.invalidate_all().unwrap();
        // Slide back to 0..10: measured positive keys return at their last height;
        // zero-height k2 and never-measured k4 start at the estimate.
        index.replace_keys(keys(0..10)).unwrap();
        assert_eq!(index.height(0), Some(80.0));
        assert_eq!(index.height(1), Some(140.0));
        assert_eq!(index.height(2), Some(32.0));
        assert_eq!(index.height(3), Some(64.0));
        assert_eq!(index.height(4), Some(32.0));
        for i in 0..4 {
            assert!(!index.is_measured_at(i));
            assert!(index.estimated(i));
        }
        // Re-evict unmounted recalled rows (without re-measuring), then return again:
        // recalled rows survive re-eviction; unmeasured k4 still falls back to estimate.
        index.replace_keys(keys(5..15)).unwrap();
        index.replace_keys(keys(0..10)).unwrap();
        assert_eq!(index.height(0), Some(80.0));
        assert_eq!(index.height(1), Some(140.0));
        assert_eq!(index.height(3), Some(64.0));
        assert_eq!(index.height(4), Some(32.0));
    }

    #[test]
    fn recalled_heights_survive_empty_list_and_gap_resize_but_clear_on_estimate_or_width() {
        let mut index = SizeIndex::new(32.0).unwrap();
        index.resize(40.0, 8.0, &[]).unwrap();
        index.replace_keys(keys(0..3)).unwrap();
        let t0 = index.measurement_token("k0").unwrap();
        let t1 = index.measurement_token("k1").unwrap();
        assert!(index.set_measured_height("k0", t0, 108.0).unwrap()); // body 100 + gap 8
        assert!(index.set_measured_height("k1", t1, 8.0).unwrap()); // gap-only (body 0)
                                                                    // Clear to empty list, then change gap only (8 -> 12, same estimate 32):
        index.replace_keys(Vec::new()).unwrap();
        index.resize(44.0, 12.0, &[]).unwrap();
        index.replace_keys(keys(0..3)).unwrap();
        assert_eq!(index.height(0), Some(112.0)); // body 100 + new gap 12
        assert_eq!(index.height(1), Some(44.0)); // gap-only row was never cached
                                                 // Authored estimate change clears recalled heights.
        index.replace_keys(Vec::new()).unwrap();
        index.resize(62.0, 12.0, &[]).unwrap();
        index.replace_keys(keys(0..1)).unwrap();
        assert_eq!(index.height(0), Some(62.0));
        // Width/typography clear_recalled drops recalled entries.
        let t0 = index.measurement_token("k0").unwrap();
        assert!(index.set_measured_height("k0", t0, 150.0).unwrap());
        index.replace_keys(Vec::new()).unwrap();
        index.clear_recalled();
        index.replace_keys(keys(0..1)).unwrap();
        assert_eq!(index.height(0), Some(62.0));
    }

    #[test]
    fn splice_keys_matches_replace_keys_across_eviction_and_return() {
        let mut a = SizeIndex::new(32.0).unwrap();
        let mut b = SizeIndex::new(32.0).unwrap();
        a.replace_keys(keys(0..6)).unwrap();
        b.replace_keys(keys(0..6)).unwrap();
        for (i, h) in [(1, 90.0), (2, 150.0), (4, 70.0)] {
            let k = format!("k{i}");
            let ta = a.measurement_token(&k).unwrap();
            let tb = b.measurement_token(&k).unwrap();
            assert!(a.set_measured_height(&k, ta, h).unwrap());
            assert!(b.set_measured_height(&k, tb, h).unwrap());
        }
        // Evict k1..k3 via splice vs replace_keys
        a.splice_keys(1, 3, vec![(Rc::from("k9"), None)]).unwrap();
        b.replace_keys(vec![
            Rc::from("k0"),
            Rc::from("k9"),
            Rc::from("k3"),
            Rc::from("k4"),
            Rc::from("k5"),
        ])
        .unwrap();
        assert_eq!(a.fingerprint(), b.fingerprint());
        // Return k2 and k1 via splice vs replace_keys
        a.splice_keys(1, 2, vec![(Rc::from("k2"), None), (Rc::from("k1"), None)])
            .unwrap();
        b.replace_keys(vec![
            Rc::from("k0"),
            Rc::from("k2"),
            Rc::from("k1"),
            Rc::from("k3"),
            Rc::from("k4"),
            Rc::from("k5"),
        ])
        .unwrap();
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_eq!(a.height(1), Some(150.0));
        assert_eq!(a.height(2), Some(90.0));
    }

    #[test]
    fn returning_edited_row_at_port_top_yields_anchor_to_settled_row() {
        let mut index = SizeIndex::new(32.0).unwrap();
        index.replace_keys(keys(0..5)).unwrap();
        for i in 0..5 {
            let k = format!("k{i}");
            let t = index.measurement_token(&k).unwrap();
            assert!(index.set_measured_height(&k, t, 60.0).unwrap());
        }
        // k0 leaves and returns recalled at 60.0, estimated == true.
        index.replace_keys(keys(1..5)).unwrap();
        index.replace_keys(keys(0..5)).unwrap();
        assert_eq!(index.height(0), Some(60.0));
        assert!(index.estimated(0));
        // Port top sits 20 pt into k0; k0 grew to 140 pt while away.
        // Because k0 is still estimated, capture_report_anchor anchors k1 (not k0)
        // so k1 stays in place when k0 measures at 140.
        let anchor = index
            .capture_report_anchor(20.0, 200.0, false, &["k0"])
            .unwrap();
        let t0 = index.measurement_token("k0").unwrap();
        assert!(index.set_measured_height("k0", t0, 140.0).unwrap());
        let restored = index.restore_anchor(&anchor, 200.0).unwrap();
        assert!((restored - 100.0).abs() < 0.01, "got {restored}");
    }
}
