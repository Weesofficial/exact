//! Which rows a list mounts: its window around the viewport, and the lead that a scroll or an opening adds.
use super::*;
use crate::lists::{index::Window, JUMP_THRESHOLD};

impl List {
    pub(in crate::state::list) fn row_window(
        &self,
        index: &SizeIndex,
        height: f64,
    ) -> Result<Window, IndexError> {
        let window = |lead| index.window_led(self.offset, height, lead, [None, None]);
        let count = |w: &Window| w.segments.iter().map(Range::len).sum::<usize>();
        // A keyed replacement can move the anchor before the next clip report.
        let head = self.offset.max(0.);
        let tail = (index.total_height() - self.offset - height).max(0.);
        let shifted = |[above, below]: [f64; 2]| {
            let shift = (above - head).max(0.) - (below - tail).max(0.);
            [above - shift, below + shift]
        };
        let compact = [height * 0.25, height * 0.35];
        let lead = if self.jump_buffer.is_some() {
            compact
        } else {
            self.lead_mult.map(|multiple| height * multiple)
        };
        if self.retain_rows {
            let held = if cfg!(exact_host_appkit) {
                // AppKit trades only the clipped bottom padding.
                let clipped =
                    (self.offset + height + lead[1] - index.total_height()).min(index.trailing());
                [lead[0] + clipped, lead[1]]
            } else {
                // A tall row can keep several viewports of small steps quiet.
                // Keep the mounted overlap with the next ordinary refill.
                let mut rows = self.mounted_row_indices();
                let Some(first) = rows.next() else {
                    return window(lead);
                };
                let last = rows.next_back().unwrap_or(first);
                let above = self.offset - index.prefix(first).unwrap();
                let below = index.prefix(last + 1).unwrap() - self.offset - height;
                if above < 0. || below < 0. {
                    return window(lead);
                }
                let [up, down] = shifted([height; 2]);
                [above.min(up).max(lead[0]), below.min(down).max(lead[1])]
            };
            if held[0] > lead[0] || held[1] > lead[1] {
                // Check whole positive rows so rounding or a measured gap
                // cannot turn retention into an extra mount.
                let candidate = window(held)?;
                let mounted = self
                    .mounted_row_indices()
                    .filter(|i| cfg!(exact_host_appkit) || candidate.overscan.contains(i));
                if candidate.segments.iter().cloned().flatten().eq(mounted) {
                    return Ok(candidate);
                }
            }
        }
        let Some(jump) = self.jump_buffer else {
            if let Some((side, reach)) = self.opening_extension(index, height) {
                let limit = count(&window(lead)?) + APPKIT_OPENING_ROWS;
                let mut extended = lead;
                extended[side] = reach;
                let wider = window(extended)?;
                let rows = count(&wider);
                if rows > limit {
                    let skip = if side == 0 { rows - limit } else { 0 };
                    return Ok(Self::trim_window(wider, skip, limit));
                }
                return Ok(wider);
            }
            return window(lead);
        };
        if matches!(jump, JumpBuffer::Fixed) {
            return window(compact);
        }
        // Try a jump threshold on each side when both extensions can fit a row.
        let side = height * JUMP_THRESHOLD;
        if side - compact[1] >= self.options.estimate {
            // A reveal can reuse the opening slots even in the middle of the list.
            let reach = if matches!(jump, JumpBuffer::Reveal) || head == 0. || tail == 0. {
                height * (1. + APPKIT_OPENING_RESERVE) / 2.
            } else {
                side
            };
            let wider = window(shifted([reach; 2]))?;
            let slots = self.jump_slots();
            let needed = count(&wider);
            if matches!(jump, JumpBuffer::ShiftAtEdges { retain: true })
                && (head == 0. || tail == 0.)
                && needed > 0
                && needed < slots
            {
                // A jump can overlap rows already mounted on the return side.
                // Keep the adjacent ones within the ordinary three viewports.
                let full = window(shifted([height; 2]))?;
                let rows = full.segments.iter().cloned().flatten();
                let old = self.mounted_row_indices();
                let spare = slots - needed;
                let extra = if head == 0. {
                    let edge = wider.overscan.end;
                    rows.skip(needed)
                        .zip(old.skip_while(|&i| i < edge))
                        .take(spare)
                        .take_while(|(a, b)| a == b)
                        .count()
                } else {
                    let edge = wider.overscan.start;
                    rows.rev()
                        .skip(needed)
                        .zip(old.rev().skip_while(|&i| i >= edge))
                        .take(spare)
                        .take_while(|(a, b)| a == b)
                        .count()
                };
                if extra > 0 {
                    let take = needed + extra;
                    let skip = if head == 0. { 0 } else { count(&full) - take };
                    return Ok(Self::trim_window(full, skip, take));
                }
            }
            if needed <= slots {
                return Ok(wider);
            }
            // Crossing a partial row can put a jump one slot over budget.
            // Trim the outer rows evenly without cutting into the compact band.
            let base = window(shifted(compact))?;
            let required = count(&base);
            if required == 0
                || required >= slots
                || base.overscan.start < wider.overscan.start
                || base.overscan.end > wider.overscan.end
            {
                return Ok(base);
            }
            // Count only positive rows. A measured gap spends no slots.
            let above = wider
                .segments
                .iter()
                .map(|r| r.end.min(base.overscan.start).saturating_sub(r.start))
                .sum::<usize>();
            let spare = slots - required;
            let skip = ((needed - slots) / 2).clamp(above.saturating_sub(spare), above);
            return Ok(Self::trim_window(wider, skip, slots));
        }
        window(shifted(compact))
    }

    fn trim_window(mut wider: Window, mut skip: usize, mut take: usize) -> Window {
        wider.segments.retain_mut(|r| {
            let cut = skip.min(r.len());
            skip -= cut;
            r.start += cut;
            r.end = r.start + take.min(r.len());
            take -= r.len();
            r.start < r.end
        });
        wider.overscan = wider.segments[0].start..wider.segments.last().unwrap().end;
        wider
    }

    // A deferred placement can leave two bands separated by a spacer.
    // Only one band can lend its slots. A zero-height row leaves no
    // spacer, so its neighbors still count even when their indices skip.
    fn jump_slots(&self) -> usize {
        let mut bands = self
            .mounted
            .split(|m| matches!(m.child, Child::Space(..)))
            .filter(|rows| !rows.is_empty());
        match (bands.next(), bands.next()) {
            (Some(rows), None) => rows.len(),
            _ => 0,
        }
    }

    // A gap between indices cannot extend the loaded scroll buffer.
    pub(super) fn contiguous_rows(&self) -> Option<(usize, usize)> {
        let mut rows = self.mounted_row_indices();
        let first = rows.next()?;
        let last = rows.next_back().unwrap_or(first);
        rows.eq(first + 1..last).then_some((first, last))
    }

    pub(super) fn mounted_row_indices(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.mounted.iter().filter_map(|m| match m.child {
            Child::Row(i) => Some(i),
            Child::Space(..) => None,
        })
    }

    // A wider opening is not evidence of a fling. Only extend the normal
    // window by the unspent distance from the original edge.
    pub(super) fn opening_extension(&self, index: &SizeIndex, height: f64) -> Option<(usize, f64)> {
        let side = usize::from(self.opening_reserve?);
        let travelled = if side == 1 {
            self.offset
        } else {
            index.total_height() - height - self.offset
        };
        let reach = (2. * height).min(APPKIT_OPENING_TRAVEL) - travelled.max(0.);
        (reach > height * self.lead_mult[side]).then_some((side, reach))
    }

    // Row coordinates can run into either padding band at a resting clip edge.
    pub(super) fn opening_side(&self, index: &SizeIndex, height: f64) -> Option<usize> {
        if self.offset <= 0. {
            return Some(1);
        }
        (self.offset + height >= index.total_height()).then_some(0)
    }

    pub(super) fn appkit_scroll_lead(
        &mut self,
        index: &SizeIndex,
        old: &List,
        step: f64,
        reports: bool,
    ) {
        let (h, _, _) = self.port.expect("measured scroll port");
        let total = index.total_height();
        if self.offset >= total || self.offset + h <= 0. {
            return;
        }
        // Match window_led's row bounds even when the clip enters the padding.
        // Room and loaded distances are in points, leads in viewports.
        let start = self.offset.max(0.);
        let end = (start + h).min(total);
        let room = [start, total - end];
        let Some((first, last)) = old.contiguous_rows() else {
            return;
        };
        let loaded = |side: usize| match side {
            0 => start - index.prefix(first).unwrap(),
            _ => index.prefix(last + 1).unwrap() - end,
        };
        let ahead = usize::from(step > 0.);
        let back = 1 - ahead;
        let lead = &mut self.lead_mult;
        let previous = old.lead_mult[ahead];
        let distance = step.abs() / h;
        let remaining = room[ahead] / h;
        let dense = self.options.estimate <= h * APPKIT_OPENING_RESERVE;
        let burst = (3. * distance).min(3.2);
        // Two accelerating movements can travel farther than twice the
        // reported step. Allow three steps within the ordinary fast lead.
        if dense {
            lead[ahead] = lead[ahead].max(burst.min(1.5));
        }
        let fast = step.abs() > h;
        let shortfall = 2. * step.abs() - h * lead[ahead];
        let grow = fast || (dense && shortfall >= self.options.estimate);
        if (grow && old.lead_mult.iter().any(|&v| v >= 1.5)) || (dense && previous > 1.5) {
            // Spread growth across two refills away from the edges. Leave
            // the last viewport to the normal refill to record the approach.
            let mut target = if grow { burst } else { previous.min(burst) };
            let two = 2. * distance;
            if dense
                && old.lead_mult[back] <= 1.
                && previous < two.max((1.5 + target) / 2.)
                && remaining >= 1. + target
            {
                target = target.min(two.max((previous + target) / 2.));
            }
            lead[ahead] = lead[ahead].max(target.min(remaining - 1.));
            if fast && !(dense && reports) {
                let clipped = (target - lead[ahead].min(remaining)).max(0.);
                lead[back] = (loaded(back) / h).clamp(1., 1. + clipped);
                return;
            }
        }
        if dense && reports {
            // A scroll handler sees even small movements. Carry the far row
            // through a turn and grow gradually. Three movements can follow
            // a report at three quarters of final speed before a reply.
            let target = (4. * distance).clamp(2., 3.2);
            // Two more steps can arrive before the first refill catches up.
            let reserve = (previous + distance.min(0.25))
                .max(2. * distance.min(1.))
                .min(target);
            lead[ahead] = lead[ahead].max(previous - distance).max(reserve);
            let behind = loaded(back) / h;
            // A report already in flight can land after a reversal. Keep
            // two steps of mounted rows for the return within the same budget.
            if !fast {
                lead[ahead] = lead[ahead].min(4.2 - behind.min(2. * distance));
            }
            // Spend clipped space on mounted rows. An edit can move the
            // anchor before another report, so also bound the saved pair.
            let limit = 4.2 - lead[ahead].min(remaining);
            lead[back] = behind.max(1.).min(limit);
            // A partial front row already extends the buffer. Count its
            // overhang when a refill is needed, so the rear row can leave
            // in the same update. Keep at least two viewports for a turn.
            if lead[ahead] == 2.
                && remaining >= 2.
                && behind > 2.
                && distance <= 0.5
                && loaded(ahead) < 2. * h
            {
                let edge = if ahead == 0 {
                    start - 2. * h
                } else {
                    end + 2. * h
                };
                if let Ok(Some(row)) = index.row_at(edge) {
                    let left = index.prefix(row).unwrap();
                    let extra = if ahead == 0 {
                        edge - left
                    } else if left < edge {
                        index.prefix(row + 1).unwrap() - edge
                    } else {
                        0.
                    };
                    lead[back] = lead[back].min(limit - (extra / h).min(0.125));
                }
            }
            lead[ahead] = lead[ahead].min(4.2 - lead[back]);
            self.retain_rows =
                index.trailing() > 0. && lead[1] <= 1. && start + h * (1. + lead[1]) > total;
            return;
        }
        // Spend the clipped part of the buffer on rows already mounted
        // across the clip. A slowing approach can still reach the edge.
        let edge = |i: usize| lead[i] * h > room[i];
        if edge(0) || edge(1) {
            let side = usize::from(edge(1));
            let other = 1 - side;
            if lead[other] * h < room[other] {
                let travel = if dense && previous >= 1.5 && side == ahead {
                    3. * step.abs()
                } else {
                    0.
                };
                let clipped = (travel.max(lead[side] * h) - room[side]).min(h);
                let extra = loaded(other) - lead[other] * h;
                lead[other] += extra.clamp(0., clipped) / h;
            }
            return;
        }
        // AppKit can turn around inside the quiet interval. A small report
        // away from a mounted edge can hide an entire clip movement.
        let incoming = old.lead_mult[back].min(1.5);
        let at_edge = [first == 0, last + 1 == index.len()];
        if incoming <= lead[ahead] || !at_edge[back] || first == last {
            return;
        }
        let span = index.prefix(last + 1).unwrap() - index.prefix(first).unwrap();
        lead[ahead] = lead[ahead].max(incoming.min(span / h - 2.));
        if room[back] - step.abs() > h {
            if dense {
                let far = (span - room[back] - h) / h;
                lead[ahead] = lead[ahead].max(far.min(3.2));
            }
        } else if room[back] <= h * incoming && room[back] + h * (1. + incoming) <= span {
            // A second turn still fits inside the measured span.
            lead[back] = incoming;
        }
    }

    pub(super) fn feedback(
        &mut self,
        height: f64,
        before: (f64, f64),
        bands: [Range<usize>; 2],
        handles_start: bool,
        handles_end: bool,
    ) -> Result<WindowFeedback, CoreFault> {
        let index = self.index.borrow();
        let measured = index.bands_measured(bands);
        // Preparation can rearm a consumed edge even when it cannot fire one.
        let mut edge = None;
        if handles_start || handles_end || !self.start_armed || !self.edge_armed {
            let margin = self.options.margin.resolve(height);
            let rows = index
                .window_band(self.offset, height, margin)
                .map_err(|_| CoreFault::InvalidPlan)?;
            let start = rows.contains(&0);
            let end = !rows.is_empty() && rows.end == index.len();
            self.start_armed |= measured && !start;
            self.edge_armed |= measured && !end;
            if handles_start && start && self.start_armed {
                self.start_armed = false;
                edge = Some(EventKind::Reachstart);
            } else if handles_end && end && self.edge_armed {
                self.edge_armed = false;
                edge = Some(EventKind::Reachend);
            }
        }
        // Trading top padding for bottom padding can keep the total
        // height unchanged while moving every row.
        let extent = (index.leading(), index.scroll_extent());
        Ok(WindowFeedback {
            offset: (self.offset + index.leading()).max(0.0),
            maximum: index.max_offset(height) + index.leading(),
            measured: measured && extent == before,
            edge,
        })
    }
}
