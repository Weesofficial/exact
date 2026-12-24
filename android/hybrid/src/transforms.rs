//! P9 opt-in `EXTF` (`Table::Transform`) delta wire tail (`--cfg exact_transforms`) and
//! owner-authoritative external `href` press dispatch (`--cfg exact_hrefs`) for `android/hybrid`.
//!
//! `EXTF` writes 0 bytes when no non-zero transforms exist or changed (`P9`). External `href`
//! destinations are queried directly from the live `CoreEngine` session on press with zero wire
//! tail or host shadow map (`P9`, `P12`).

#[cfg(exact_transforms)]
use exact_scene::{Revision, Snapshot, Table, Transform};
#[cfg(exact_transforms)]
use std::collections::{BTreeMap, BTreeSet};

/// 4-byte magic (`"EXTF"`) identifying the trailing `Table::Transform` table in a delta frame.
pub const TRANSFORM_TAIL_MAGIC: u32 = 0x4558_5446;

/// Decoded `EXTF` transform tail (translation columns followed by signed planar degrees).
#[derive(Clone, Debug, PartialEq)]
pub struct TransformTail {
    pub whole: bool,
    pub removals: Vec<u32>,
    pub upserts: Vec<(u32, [f32; 6])>,
}

/// Encode incremental or whole `Table::Transform` rows into `buf`.
#[cfg(exact_transforms)]
pub(crate) fn encode_transform_tail(
    buf: &mut Vec<u8>,
    whole: bool,
    rev: Option<&Revision>,
    snapshot: &Snapshot,
    node_entries: &[(u32, u8)],
    live_transforms: &mut BTreeSet<u32>,
) {
    let mut upserts: BTreeMap<u32, [f32; 6]> = BTreeMap::new();
    let mut removals: BTreeSet<u32> = BTreeSet::new();
    let values = |tr: &Transform| {
        let angle = if tr.axis_z < 0. { -tr.angle } else { tr.angle };
        [tr.tx, tr.ty, tr.tx_pct, tr.ty_pct, tr.tz, angle % 360.]
    };

    if whole {
        live_transforms.clear();
    } else if let Some(rev) = rev {
        for changed in &rev.transforms {
            let id = changed.node;
            if let Some((tr, _)) = snapshot.row::<Transform>(id) {
                let row = values(tr);
                if row == [0.; 6] {
                    live_transforms.remove(&id);
                } else {
                    live_transforms.insert(id);
                }
                upserts.insert(id, row);
            }
        }
        for r in &rev.removals {
            if r.table == Table::Transform as u32 || r.table == Table::Node as u32 {
                let id = r.key as u32;
                if live_transforms.contains(&id) && snapshot.row::<Transform>(id).is_none() {
                    live_transforms.remove(&id);
                    removals.insert(id);
                }
            }
        }
    }

    // Whole frames start with no live transforms. A delta also sends explicit
    // zero rows above to reset transforms that are no longer active.
    for &(id, mask) in node_entries {
        if !whole
            && (upserts.contains_key(&id)
                || (mask != crate::delta::MASK_ALL && live_transforms.contains(&id)))
        {
            continue;
        }
        if let Some((tr, _)) = snapshot.row::<Transform>(id) {
            let row = values(tr);
            if row != [0.; 6] {
                live_transforms.insert(id);
                upserts.insert(id, row);
            }
        }
    }
    if upserts.is_empty() && removals.is_empty() {
        return;
    }

    buf.extend_from_slice(&TRANSFORM_TAIL_MAGIC.to_le_bytes());
    // A translation-only frame keeps its five-column wire layout.
    let angles = upserts.values().any(|row| row[5] != 0.);
    buf.push(u8::from(whole) | (u8::from(angles) << 1));
    buf.extend_from_slice(&(removals.len() as u32).to_le_bytes());
    for id in removals {
        buf.extend_from_slice(&id.to_le_bytes());
    }
    buf.extend_from_slice(&(upserts.len() as u32).to_le_bytes());
    for (id, row) in upserts {
        buf.extend_from_slice(&id.to_le_bytes());
        for value in &row[..if angles { 6 } else { 5 }] {
            buf.extend_from_slice(&value.to_le_bytes());
        }
    }
}

/// Decode an `EXTF` tail starting at its 4-byte magic. Returns `None` on mismatch or truncation.
pub fn decode_transform_tail(bytes: &[u8]) -> Option<TransformTail> {
    let mut reader = crate::wire::tagged(bytes, TRANSFORM_TAIL_MAGIC)?;
    let flags = reader.u8().ok().filter(|&flags| flags <= 3)?;
    let columns = if flags & 2 == 0 { 5 } else { 6 };
    let removals = crate::wire::rows(&mut reader, 4, usize::MAX, |row| row.u32().ok())?;
    let upserts = crate::wire::rows(&mut reader, 4 * (columns + 1), usize::MAX, |row| {
        let id = row.u32().ok()?;
        let mut values = [0.; 6];
        for value in &mut values[..columns] {
            *value = f32::from_bits(row.u32().ok()?);
            if !value.is_finite() {
                return None;
            }
        }
        Some((id, values))
    })?;
    Some(TransformTail {
        whole: flags & 1 != 0,
        removals,
        upserts,
    })
}

#[cfg(all(exact_native, exact_hrefs))]
impl crate::Session {
    /// Atomically sync auth-fence, validate target eligibility against the live `CoreEngine`
    /// session (never stale pre-fence or pre-mutation snapshots), and either return the
    /// authoritative external `href` URL (without posting `Event::Press`) or run normal
    /// [`Self::press`]. Compiled only under `--cfg exact_hrefs` (`P9`, `P12`).
    pub fn press_or_external_href(
        &mut self,
        revision: u64,
        node: u32,
        generation: u32,
        now_ms: u64,
    ) -> Option<String> {
        self.press_or_href(
            exact_scene::Target::new(revision, node, generation),
            now_ms,
            String::new(),
        )
    }

    pub(crate) fn press_or_href(
        &mut self,
        target: exact_scene::Target,
        now_ms: u64,
        mouse: String,
    ) -> Option<String> {
        let exact_scene::Target {
            revision,
            node,
            generation,
        } = target;
        if self.sync_auth_fence_at(now_ms)
            || self.engine.seen_auth_epoch() != self.snapshot_auth_epoch
        {
            return None;
        }
        #[cfg(exact_dialogs)]
        if self.dialogs.blocks_background_node(&self.snapshot, node) {
            return None;
        }
        match self.engine.live_external_href(target) {
            exact_core_engine::ExternalHrefOutcome::External(dest) => Some(dest),
            exact_core_engine::ExternalHrefOutcome::Blocked => None,
            exact_core_engine::ExternalHrefOutcome::NotExternal => {
                if cfg!(exact_press_detail) && !mouse.is_empty() {
                    self.native_event(
                        revision,
                        node,
                        generation,
                        exact_scene::NativeEvent::Activate as u32,
                        mouse,
                        now_ms,
                    );
                } else {
                    self.press(revision, node, generation, now_ms);
                }
                None
            }
        }
    }
}
