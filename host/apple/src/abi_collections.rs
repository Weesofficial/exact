//! Collection geometry, logical text and host covers at the native ABI.
use super::*;
use crate::host::Restyle;

impl<D: DataSource> Bridge<D> {
    /// Fixed sibling extents from the laid-out formatting context. The
    /// snapshot supplies the counts; spacers and row wrappers lie between.
    pub fn collection_fixed_size(&self, view: u32, lead: u32, trail: u32, side: u32) -> f64 {
        let measured = (|| {
            let kernel = self.host.as_ref()?.runner().kernel();
            let node = kernel.node(view)?;
            let children = node.children();
            let (lead, trail) = (lead as usize, trail as usize);
            if lead.checked_add(trail)? > children.len() {
                return None;
            }
            kernel
                .collection_fixed_sizes(
                    view,
                    &children[..lead],
                    &children[children.len() - trail..],
                )?
                .get(side as usize)
                .copied()
        })();
        measured.unwrap_or(f64::NAN)
    }

    /// A collection's nearest logical row snap position; NaN when absent
    /// (`Runner::collection_snap`).
    pub fn collection_snap(&self, view: u32, geometry: [f64; 5]) -> f64 {
        self.host
            .as_ref()
            .and_then(|h| h.runner().collection_snap(view, geometry))
            .unwrap_or(f64::NAN)
    }

    /// A collection's first unmounted `always` snap position past a release
    /// toward its rest; NaN when absent (`Runner::collection_snap_stop`).
    pub fn collection_snap_stop(&self, view: u32, travel: [f64; 2], snapport: [f64; 3]) -> f64 {
        self.host
            .as_ref()
            .and_then(|h| h.runner().collection_snap_stop(view, travel, snapport))
            .unwrap_or(f64::NAN)
    }

    /// What native containers cover of boxes (LLP 1075.003 §3.5), from the
    /// input buffer's first `len` bytes: LE records of (u32 view, u32 kind —
    /// 0 clears, 1 edges, 2 whole, 3 a scroller's platform inset (top and
    /// bottom), 30 the room a native bar keeps (its height first) — and f32
    /// top, right, bottom, left), one layout. And the
    /// containing blocks they give subtrees (LLP 1115.002 D8.2): kind 4
    /// with f32 width, height and, for each, 0 for a size, 1 for a maximum,
    /// 2 for a content-fit limit that an authored size may exceed, 3 for a
    /// position-area's region (`BlockAxis::Region`), 4 to fit the root's
    /// border box to the allocation, or 5 for the axis a host sizes to the
    /// content (`BlockAxis::Content`), or 6 to stretch an automatic root;
    /// then a u32 tactic: four two-bit side indices, top/right/bottom/left
    /// (28 bytes including view and kind). Kind 5 takes a block back.
    /// Kinds 6 and 13 place a block (LLP 1123 D2):
    /// f32 x, y, width, height, then the u32 containing view and f32 content
    /// offsets x and y (36 bytes). Kind 6 is a fixed allocation and ignores
    /// the offsets; kind 13 is a scrollport, including at offset zero.
    /// Kind 7 forgets either placement. Kind 31 reports UIKit's grouped-list
    /// card and cell margins in one layout: f32 the card's left inset, the
    /// cell's left and right margins, and the measured cell width; kind 9
    /// clears them. Kind 30 is a box a native bar replaces in place
    /// (`HostCover::Room`), its first f32 the height the bar keeps.
    /// Kind 12 reports scrollbar gutters in the right and bottom fields.
    /// Kind 14 shows a split's own placeholder (LLP 1116.006 D2,
    /// `Runner::show_split_placeholder`) and kind 15 hides it again; their
    /// four floats are unused. Kind 16 is the border box a person dragged
    /// the box's `resize` grip to (`Runner::resize_box`): f32 width and
    /// height, a NaN keeping that axis, and two unused. Kind 21 is a content
    /// owner's update (LLP 1123 D2): a u32 byte length, then the update as
    /// `exact_kernel::OwnerUpdate::encode` writes it, applied after the
    /// blocks (`Host::set_claims` says when one is refused). Kind 22 is a
    /// target native code registered for the session (D9, "Registration"):
    /// a u32 byte length, then the registration as
    /// `exact_kernel::encode_registration` writes it, refused as an update is.
    /// Kind 23 says how a split shows a block's route against its stack's
    /// top (LLP 1127 D8): its first f32 1 beside it, 2 under a pane over
    /// it, 3 hidden though its stack selects it (a split's detail the router
    /// keeps behind the folded list, LLP 1127 D12), 0 in its stack.
    /// Kind 24 sizes a table header’s column in points.
    /// NaN restores automatic sizing. Kind 27 says whether a given block is
    /// a navigation bar's item (LLP 1141.004 D3): its first f32 1 for one,
    /// 0 for none. Kind 28 reports the widths of navigation beside the route
    /// on its physical left and right (LLP 1123 D9), two nonnegative floats.
    pub fn covers(&mut self, len: usize) -> u32 {
        let bytes = self.input.get(..len).unwrap_or(&[]);
        let out = if let Ok(records) = records(bytes) {
            let (mut covers, mut margins, mut lists, mut restyles) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let (mut locals, mut shown) = (Vec::new(), Vec::new());
            let mut owners = BlockChanges::default();
            for r in records {
                match owners.push(r) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(why) => return self.refuse(why),
                }
                let word = |i: usize| [r[i], r[i + 1], r[i + 2], r[i + 3]];
                let edge = |i: usize| f32::from_le_bytes(word(i));
                let (view, kind) = (u32::from_le_bytes(word(0)), u32::from_le_bytes(word(4)));
                match kind {
                    31 => margins.push((
                        view,
                        Some(exact_kernel::GroupedMargins {
                            card: [edge(8), 0.0],
                            cell: [edge(12), edge(16)],
                            width: Some(edge(20)),
                        }),
                    )),
                    9 => margins.push((view, None)),
                    14 | 15 => restyles.push((view, Restyle::Placeholder(kind == 14))),
                    16 => {
                        let axis = |i: usize| Some(edge(i)).filter(|v| !v.is_nan());
                        restyles.push((view, Restyle::Size([axis(8), axis(12)])));
                    }
                    // A content owner's local insets, or the session root's
                    // (LLP 1123 D9): set, or taken back
                    17 | 19 => locals.push((
                        (kind == 17).then_some(view),
                        Some([edge(8), edge(12), edge(16), edge(20)]),
                    )),
                    18 | 20 => locals.push(((kind == 18).then_some(view), None)),
                    23 => shown.push((
                        view,
                        match edge(8) {
                            1.0 => exact_kernel::BlockShown::Beside,
                            2.0 => exact_kernel::BlockShown::Under,
                            3.0 => exact_kernel::BlockShown::Hidden,
                            _ => exact_kernel::BlockShown::InStack,
                        },
                    )),
                    24 => {
                        let width = edge(8);
                        restyles.push((
                            view,
                            Restyle::TableColumn((!width.is_nan()).then_some(width)),
                        ));
                    }
                    10 => lists.push((view, Some([edge(8), edge(12)]))),
                    11 => lists.push((view, None)),
                    1 => {
                        let edges = [edge(8), edge(12), edge(16), edge(20)];
                        covers.push((view, Some(exact_kernel::HostCover::Edges(edges))));
                    }
                    2 => covers.push((view, Some(exact_kernel::HostCover::Whole))),
                    26 => covers.push((view, Some(exact_kernel::HostCover::Bar))),
                    30 => covers.push((view, Some(exact_kernel::HostCover::Room(edge(8))))),
                    12 => covers.push((
                        view,
                        Some(exact_kernel::HostCover::Gutter([edge(12), edge(16)])),
                    )),
                    25 => covers.push((
                        view,
                        Some(exact_kernel::HostCover::RowSpacing([edge(8), edge(16)])),
                    )),
                    3 => {
                        let inset = exact_kernel::HostCover::Inset([edge(8), edge(16)]);
                        covers.push((view, Some(inset)));
                    }
                    _ => covers.push((view, None)),
                }
            }
            self.host.as_mut().map_or_else(not_booted, |h| {
                h.set_claims(
                    &covers,
                    &owners.blocks,
                    &owners.placements,
                    &margins,
                    &lists,
                    &restyles,
                    &locals,
                    &shown,
                    owners.reports,
                )
            })
        } else {
            self.refusal("covers: truncated record")
        };
        self.emit(out)
    }

    /// What `view`'s subtree would measure in a block (`Kernel::measure_block`,
    /// a pane's fitting proposal or a popover's position-area option): the used
    /// width and height, the border box's width and height, then the margins,
    /// top, right, bottom and left, as the layout resolved them. Eight LE f32s
    /// in the output buffer, and 32; 0 when refused. Each axis is a
    /// length and a policy as `covers`' kind 4 takes them, 3 being a region.
    /// The tactic is the side permutation in kind 4's final word.
    /// No batch: nothing is laid out, published or sent.
    pub fn measure_block(
        &mut self,
        view: u32,
        lengths: [f32; 2],
        policies: [u32; 2],
        tactic: u32,
    ) -> u32 {
        self.output.clear();
        let Some(tactic) = block_tactic(tactic) else {
            return 0;
        };
        let block = exact_kernel::HostBlock {
            tactic,
            width: block_axis(lengths[0], policies[0] as f32),
            height: block_axis(lengths[1], policies[1] as f32),
        };
        let used = self
            .host
            .as_mut()
            .and_then(|h| h.measure_block(view, block));
        self.output = used.map_or_else(Vec::new, |m| {
            let [top, right, bottom, left] = m.margin;
            [
                m.used.0, m.used.1, m.border.0, m.border.1, top, right, bottom, left,
            ]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect()
        });
        self.output.len() as u32
    }

    /// The kernel's layout stamp (`Host::layout_stamp`); 0 before a boot.
    pub fn layout_stamp(&self) -> u64 {
        self.host.as_ref().map_or(0, |h| h.layout_stamp())
    }

    /// Copy one current immutable region request; stale IDs return an error object.
    pub fn region_request(&mut self, id: u64, known_source: u64) -> u32 {
        let answer = self
            .host
            .as_ref()
            .ok_or_else(|| "not booted".into())
            .and_then(|h| h.region_request_json_known(id, known_source));
        let text = answer.unwrap_or_else(|why| format!("{{\"error\":\"{}\"}}", escape(&why)));
        self.output = text.into_bytes();
        self.output.len() as u32
    }
    /// A worker completed the current paragraph's metrics.
    pub fn text_ready(&mut self, index: u32, generation: u32, revision: u64) -> u32 {
        let text = self
            .host
            .as_mut()
            .map(|h| h.text_ready(exact_kernel::NodeKey { index, generation }, revision))
            .unwrap_or_else(not_booted);
        self.emit(text)
    }
    /// Return a current incomplete flow to native layout.
    pub fn region_fallback(&mut self, id: u64) -> u32 {
        let text = self
            .host
            .as_mut()
            .map(|h| h.fallback_region_text(id))
            .unwrap_or_else(not_booted);
        self.emit(text)
    }
    /// Deliver one native retained artifact; even stale/not-booted takes ownership.
    pub fn region_complete(
        &mut self,
        id: u64,
        metrics: crate::measure::CMetrics,
        owner: Rc<dyn std::any::Any>,
    ) -> u32 {
        let text = self
            .host
            .as_mut()
            .map(|h| {
                h.complete_region_text(
                    id,
                    exact_kernel::TextMetrics {
                        width: metrics.width,
                        height: metrics.height,
                        pending: false,
                        first_baseline: (metrics.baseline >= 0. || !metrics.baseline.is_finite())
                            .then_some(metrics.baseline),
                    },
                    owner,
                )
            })
            .unwrap_or_else(not_booted);
        self.emit(text)
    }

    /// Resolve an opaque list key, or return the absent-index sentinel.
    pub fn list_index(&self, view: u32, len: usize) -> u32 {
        let key = String::from_utf8_lossy(&self.input[..len.min(self.input.len())]);
        self.host
            .as_ref()
            .and_then(|h| h.runner().list_index(view, &key))
            .and_then(|i| u32::try_from(i).ok())
            .unwrap_or(u32::MAX)
    }

    /// Logical text for all rows, or two keyed/fixed UTF-16 endpoints.
    #[allow(clippy::too_many_arguments)]
    pub fn list_text(
        &mut self,
        view: u32,
        first_len: usize,
        len: usize,
        first_paragraph: usize,
        first_offset: usize,
        last_paragraph: usize,
        last_offset: usize,
        first_fixed: u32,
        last_fixed: u32,
    ) -> u32 {
        let bytes = &self.input[..len.min(self.input.len())];
        if first_len > bytes.len() {
            return self.emit(String::new());
        }
        let first = String::from_utf8_lossy(&bytes[..first_len]);
        let last = String::from_utf8_lossy(&bytes[first_len..]);
        let range = (first_len != 0 || first_fixed <= 1).then_some((
            exact_runner::ListTextPosition {
                fixed: (first_fixed <= 1).then_some(first_fixed == 1),
                key: &first,
                paragraph: first_paragraph,
                offset: first_offset,
            },
            exact_runner::ListTextPosition {
                fixed: (last_fixed <= 1).then_some(last_fixed == 1),
                key: &last,
                paragraph: last_paragraph,
                offset: last_offset,
            },
        ));
        let text = self
            .host
            .as_ref()
            .and_then(|h| {
                h.runner()
                    .list_text(view, range, exact_runner::ListTextPolicy::MacOS)
                    .ok()
            })
            .unwrap_or_default();
        self.emit(text)
    }

    /// One common LE collection feedback packet in the input buffer. An invalid
    /// length is rejected by decoding an empty packet, never a truncated prefix.
    /// Edge actions can issue requests; publish the batch and submit that work
    /// through the same executor path as an ordinary event.
    pub fn collection_feedback(&mut self, len: usize, now_ms: f64) -> u32 {
        let bytes = self.input.get(..len).unwrap_or(&[]);
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |host| host.collection_feedback(bytes, now_ms));
        self.emit(out)
    }

    /// What UIKit covers of list `view`'s port at its start and end, its
    /// bars over a list drawn under them (`Host::set_list_covered`).
    pub fn list_covered(&mut self, view: u32, start: f64, end: f64) {
        if let Some(host) = self.host.as_mut() {
            host.set_list_covered(view, [start, end]);
        }
    }

    /// `key\nblock\ninline` in the input buffer (LLP 1070.000 §5); the key may hold a newline.
    pub fn into_view(&mut self, view: u32, len: usize) -> u32 {
        let text = String::from_utf8_lossy(self.input.get(..len).unwrap_or(&[])).into_owned();
        let mut parts = text.rsplitn(3, '\n');
        let (inline, block) = (
            parts.next().unwrap_or("nearest"),
            parts.next().unwrap_or("start"),
        );
        let key = parts.next().unwrap_or("");
        let out = self.host.as_mut().map_or_else(not_booted, |host| {
            host.scroll_into_view(view, key, block, inline)
        });
        self.emit(out)
    }
}

/// One axis of a host block from its wire length and policy: 0 a size, 1 a
/// maximum, 2 a content-fit limit, 3 a position-area's region, 4 a pane's
/// border box, 5 size to content, 6 stretch an automatic root.
fn block_axis(length: f32, policy: f32) -> exact_kernel::BlockAxis {
    match policy {
        0.0 => exact_kernel::BlockAxis::Is(length),
        2.0 => exact_kernel::BlockAxis::Fit(length),
        3.0 => exact_kernel::BlockAxis::Region(length),
        4.0 => exact_kernel::BlockAxis::Fill(length),
        5.0 => exact_kernel::BlockAxis::Content(length),
        6.0 => exact_kernel::BlockAxis::Stretch(length),
        _ => exact_kernel::BlockAxis::AtMost(length),
    }
}

/// Four two-bit physical side indices, least significant first.
fn block_tactic(bits: u32) -> Option<exact_kernel::position_try::BlockTactic> {
    if bits > 255 {
        return None;
    }
    exact_kernel::position_try::BlockTactic::from_sides(std::array::from_fn(|i| {
        ((bits >> (2 * i)) & 3) as u8
    }))
}

/// Shared record boundaries for covers and a viewport's owner changes.
pub(super) fn records(bytes: &[u8]) -> Result<Vec<&[u8]>, &'static str> {
    let mut records = Vec::new();
    let mut rest = bytes;
    while rest.len() >= 8 {
        let size = match u32::from_le_bytes(rest[4..8].try_into().unwrap()) {
            4 => 28,
            6 | 13 => 36,
            // An owner update's, a registration's or the session's update's length follows its kind
            21 | 22 | 29 => match rest.get(8..12) {
                Some(len) => 12 + u32::from_le_bytes(len.try_into().unwrap()) as usize,
                None => return Err("covers: truncated record"),
            },
            _ => 24,
        };
        let Some((record, after)) = rest.split_at_checked(size) else {
            return Err("covers: truncated record");
        };
        records.push(record);
        rest = after;
    }
    if rest.is_empty() {
        Ok(records)
    } else {
        Err("covers: truncated record")
    }
}

#[derive(Default)]
pub(super) struct BlockChanges {
    pub blocks: Vec<(u32, Option<exact_kernel::HostBlock>)>,
    pub placements: Vec<(u32, Option<exact_runner::BlockPlacement>)>,
    /// Content owners' updates, each beside its block, and registered
    /// targets (LLP 1123 D2, D9).
    pub reports: crate::host::OwnerReports,
}

impl BlockChanges {
    /// Whether this record is an owner allocation, placement, update or
    /// registration; an error for a block whose try tactic is no side
    /// permutation or an update or registration that does not decode.
    pub fn push(&mut self, r: &[u8]) -> Result<bool, &'static str> {
        let word = |i: usize| [r[i], r[i + 1], r[i + 2], r[i + 3]];
        let edge = |i: usize| f32::from_le_bytes(word(i));
        let (view, kind) = (u32::from_le_bytes(word(0)), u32::from_le_bytes(word(4)));
        let axis = |length: usize, policy: usize| block_axis(edge(length), edge(policy));
        match kind {
            4 | 5 => {
                let tactic = if kind == 4 {
                    block_tactic(u32::from_le_bytes(word(24))).ok_or("block: invalid try tactic")?
                } else {
                    Default::default()
                };
                let block = exact_kernel::HostBlock {
                    tactic,
                    width: axis(8, 16),
                    height: axis(12, 20),
                };
                self.blocks.push((view, (kind == 4).then_some(block)));
                if kind == 5 {
                    self.placements.push((view, None));
                }
            }
            6 | 13 => {
                let rect = [8, 12, 16, 20].map(|i| f64::from(edge(i)));
                let offset = [f64::from(edge(28)), f64::from(edge(32))];
                if !offset.iter().all(|value| value.is_finite()) {
                    return Ok(true);
                }
                self.placements.push((
                    view,
                    Some((
                        rect,
                        u32::from_le_bytes(word(24)),
                        (kind == 13).then_some(offset),
                    )),
                ));
            }
            7 => self.placements.push((view, None)),
            21 => {
                let update = exact_kernel::OwnerUpdate::decode(&r[12..])?;
                self.reports.updates.push((view, update));
            }
            22 => {
                let registration = exact_kernel::decode_registration(&r[12..])?;
                self.reports.registrations.push(registration);
            }
            29 => {
                let update = exact_kernel::SessionUpdate::decode(&r[12..])?;
                self.reports.sessions.push(update);
            }
            27 => self.reports.bar_items.push((view, edge(8) == 1.0)),
            28 => {
                let sides = [edge(8), edge(12)];
                if !sides.iter().all(|v| v.is_finite() && *v >= 0.0) {
                    return Err("route bar: expected finite nonnegative widths");
                }
                self.reports.side_bars.push((view, sides));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
