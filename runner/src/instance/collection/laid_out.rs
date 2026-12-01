//! @ref LLP 1010 §6.5 — rows measured in the commit that lays them out: where
//! the kernel lays a list's rows out, the runner reads their sizes after the
//! host's layout and before the list's snapshot is written, so no batch shows
//! a mounted row at a size the runner does not count.
use super::*;
use exact_kernel::{Frame, Kernel};

impl Tree {
    /// Each mounted list's rows that the last layout settled, measured
    /// ([`Collection::measure_laid_out`]); whether any snapshot changed.
    pub(crate) fn measure_laid_out(&mut self, kernel: &Kernel) -> Result<bool, InstanceError> {
        if !self.has_collections {
            return Ok(false);
        }
        let mut changed = false;
        let mut stack: Vec<_> = self.children.iter_mut().collect();
        while let Some(child) = stack.pop() {
            match child {
                Child::Node(node) => {
                    if let Some(collection) = super::state::list_mut(&mut node.rare) {
                        changed |= collection.measure_laid_out(kernel)?;
                        collection.add_children_mut(&mut stack);
                    }
                    stack.extend(node.children.iter_mut());
                }
                Child::Region(region) => match &mut region.active {
                    Active::Arm { roots, .. } => stack.extend(roots.iter_mut()),
                    Active::Rows { rows } => {
                        for row in rows {
                            stack.extend(row.roots.iter_mut());
                        }
                    }
                },
            }
        }
        Ok(changed)
    }
}

impl Collection {
    /// Each mounted, displayed row whose laid-out size the index does not
    /// hold, taken as a report's measurement is, with the last accepted
    /// geometry standing for the report's: anchored by the rules a report
    /// keeps, or, before any report, opening at the end on the measured
    /// extent. A row counts only where layout settled it (no estimated text,
    /// no size a host has yet to report) at the cross size the host last
    /// reported, or at any before a first report. It builds and retires no
    /// row and fires no edge: the rows' sizes move no spacer, which counts
    /// only rows not mounted, so the layout already shows what it measures.
    /// A lead or trail item is still measured by reports. Whether the
    /// snapshot changed (`live` is the snapshot's too).
    pub(super) fn measure_laid_out(&mut self, kernel: &Kernel) -> Result<bool, InstanceError> {
        // Skip a reorder's preview, a group's incoming gap and a drag's hidden row: they move rows reports measure
        if self.preview.is_some() || self.incoming.is_some() || self.hidden.is_some() {
            return Ok(false);
        }
        let cross = self.geometry.as_ref().map(|g| g.cross);
        let mut measurements = Vec::new();
        let mut provisional = Vec::new();
        for row in &self.mounted {
            if row.undisplayed {
                continue;
            }
            let Some(node) = kernel.node(row.wrapper) else {
                continue;
            };
            let main = |frame: Frame| match self.axis {
                ListAxis::Vertical => (frame.height, frame.width),
                ListAxis::Horizontal => (frame.width, frame.height),
            };
            let gap = self.gap_after(Some(row));
            // Most rows each layout: the size the index holds, read without walking the row
            let size = f64::from(main(node.frame).0);
            if self.index.noise_at(row.position, size + gap) {
                continue;
            }
            let Some((frame, unsettled)) = kernel.laid_out_frame(node.key) else {
                continue;
            };
            let (size, across) = main(frame);
            let size = f64::from(size);
            // Skip a size no report could carry (`CollectionFeedback::validate`), leaving the row to reports
            if !size.is_finite()
                || size < 0.0
                || cross.is_some_and(|c| (f64::from(across) - c).abs() > 0.01)
            {
                continue;
            }
            if !unsettled && !kernel.awaits_host_size(node.key) {
                measurements.push(RowMeasurement {
                    view: row.wrapper,
                    epoch: row.epoch,
                    size,
                });
            } else if size > 0.0 {
                // Keep the index aligned with a positive fallback frame in the
                // same commit without marking the row measured (LLP 1010 §6.5).
                let with_gap = size + gap;
                if !self.index.is_measured_at(row.position)
                    && self
                        .index
                        .height(row.position)
                        .is_none_or(|h| (h - with_gap).abs() > index::MEASURE_NOISE)
                {
                    provisional.push((row.position, with_gap));
                }
            }
        }
        if measurements.is_empty() && provisional.is_empty() {
            return Ok(false);
        }
        let by_view: BTreeMap<ViewId, usize> = (self.mounted.iter().enumerate())
            .map(|(i, r)| (r.wrapper, i))
            .collect();
        let previous = self.snapshot();
        self.with_gaps(&mut measurements, &by_view);
        self.measure_again_across(&by_view, &mut measurements)?;
        let mut first = self.first_measured(&measurements, &by_view);
        for &(pos, _) in &provisional {
            if self.index.estimated(pos) {
                if let Some(key) = self.index.shared_key(pos) {
                    first.push(Rc::clone(key));
                }
            }
        }
        let anchor = match self.geometry.as_ref().map(|g| (g.offset, g.port_main)) {
            // Take no anchor for a request under way, whose next report re-aims on the measured rows (`settle_target`),
            // or for a port whose place the host's animation left unknown, whose next report says where it is
            _ if self.port_unknown || (self.target.is_some() && !self.request_waits()) => None,
            Some((offset, port)) => Some(match self.restoring(offset, false) {
                Some(anchor) => anchor,
                None => self.report_anchor(offset, port, self.padding(), false, &first)?,
            }),
            None => None,
        };
        for measurement in measurements {
            self.measure(&by_view, measurement)?;
        }
        for (pos, with_gap) in provisional {
            self.index
                .set_provisional_height_at(pos, with_gap)
                .map_err(index_error)?;
        }
        self.restore(anchor)?;
        self.start_at_end();
        // The last report's port with the rows now measured: an opening at rest at its end opens, and rows that
        // show settled make the list live, as that report would have, since a host whose port did not move sends
        // no other. Owing a correction, neither: the host's report after it lands does both
        self.settle_start();
        self.note_settled();
        if self.snapshot() == previous {
            return Ok(false);
        }
        self.bump_revision()?;
        Ok(true)
    }
}
