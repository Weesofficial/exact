//! Apple admission of the fixed photo pair. @ref LLP 1041 §8.5 / LLP 1002 D4.
//!
//! Wire v3 is EXACTLY 128 LE bytes: version/op u32 at 0/4;
//! runtime/handle/target/clip/geometry-sequence u64 at 8/16/24/32/40;
//! original Translate/Scale serials u64 at 48/56; six f64 values at 64..104;
//! clock-ms f64 at 112; sample-ms f64 at 120, the input's own time carried
//! onto the clock from where the drag began, which the release velocity
//! reads (LLP 1057.001 §3). All JSON u64s are decimal strings, never JS Numbers.
//! Ops 10 geometry=[bw,bh,pw,ph,0,0], 11 begin=[x,y,s,0,0,0],
//! 12 move=[x,y,s,0,0,0], 13 action=[x,y,s,0,0,0], 14 invalidate=[0;6].
//! Op 13's velocities are the engine's own, measured over every value the
//! pair was given (LLP 1057.001 §3); the reply carries them as `velocity`.
//! Ops 10/11/14 require zero token fields. Every unused value must equal zero
//! (+0/-0 accepted; NaN/nonzero refused). Single-property v1 ends remain ends.
//! Stale identity/sequence/tokens refuse before incoming values/time; malformed
//! live input cannot partly mutate a pair. Accepted geometry synchronizes current
//! authoring/time and cancels the old pair BEFORE feedback, then lowers once.

use super::transform_drag_wire::Input;
use super::{Batch, Host, HostError};
use crate::batch::WrappedBatch;
use exact_kernel::{
    motion::motion_node, InvalidTransformDragBounds, Kernel, NodeKey, TransformDragBinding, ViewId,
};
use exact_motion::{Engine, HoldEnd, Property, TransformHold};
use exact_runner::{DataSource, Event, Timed};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_RUNTIME: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Default)]
struct Geometry {
    sequence: u64,
    dimensions: Option<[f64; 4]>,
    ready: bool,
}
struct Handle {
    key: NodeKey,
    geometry_handler: bool,
    release_handler: bool,
    published: Option<Option<TransformDragBinding>>,
    geometry: Geometry,
}
#[derive(Clone, Copy)]
struct Active {
    binding: TransformDragBinding,
    target_view: ViewId,
    sequence: u64,
    held: TransformHold,
    action_fired: bool,
    ending: bool,
}
pub(super) struct TransformDrags {
    runtime: u64,
    owner: Option<NodeKey>,
    reported_targets: BTreeSet<NodeKey>,
    pub(super) mapping_pending: bool,
    handles: BTreeMap<ViewId, Handle>,
    // Existing Translate serial is the key, not a second pair serial/registry.
    // During independent terminal cleanup one original survivor may remain.
    pairs: BTreeMap<u64, Active>,
}
/// An entry point's refusal in an archive that links no drag: no handle is
/// ever registered there, so no caller has one to send.
pub(crate) const UNLINKED: &str = "this archive links no drag";

impl TransformDrags {
    #[cfg(test)]
    pub(super) fn pair_count(&self) -> usize {
        self.pairs.len()
    }
    pub fn new() -> Result<Self, HostError> {
        let runtime = NEXT_RUNTIME
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| HostError::RuntimeIdExhausted)?;
        Ok(Self {
            runtime,
            owner: None,
            reported_targets: BTreeSet::new(),
            mapping_pending: false,
            handles: BTreeMap::new(),
            pairs: BTreeMap::new(),
        })
    }
    pub fn insert(
        &mut self,
        view: ViewId,
        key: NodeKey,
        geometry_handler: bool,
        release_handler: bool,
    ) {
        self.handles.insert(
            view,
            Handle {
                key,
                geometry_handler,
                release_handler,
                published: None,
                geometry: Geometry::default(),
            },
        );
    }
    pub fn remove(&mut self, view: ViewId) {
        self.handles.remove(&view);
    }
}

impl<D: DataSource> Host<D> {
    /// A created view's transform-drag handlers (`transformgeometry`,
    /// `transformrelease`).
    pub(crate) fn register_transform_drag(
        &mut self,
        view: ViewId,
        key: NodeKey,
        geometry: bool,
        release: bool,
    ) {
        self.transform_drags.insert(view, key, geometry, release);
    }

    /// Before an event the host delivers itself, mid-gesture (a drag's
    /// release, its handle's new geometry): the runner's clock moves to the
    /// input's time `now_ms`, as [`Host::dispatch_at`] moves it, firing the
    /// timers due by then at their own times. Idle, with no frame or timer to
    /// move it, the runner's clock can be seconds old, and the event's action
    /// would read that `performanceNow()` and arm its `after`s from it. Their commits,
    /// in order, and a refusal, which stops the clock at the refusing timer
    /// (the runner's rule): the event then runs there, as through
    /// `dispatch_at`.
    pub(super) fn advance_for_input(&mut self, now_ms: f64) -> (Vec<Timed>, Option<String>) {
        let a = self.runner.advance_timed(now_ms);
        (a.receipts, a.error.map(|e| format!("{e:?}")))
    }

    /// After input preflight, adopt overdue commits before its sample seeks
    /// motion. Keep their presenter operations for the input's final batch.
    pub(super) fn commit_input_timers(&mut self, now_ms: f64) -> (Batch, Option<String>, bool) {
        self.now_ms = now_ms;
        let (receipts, error) = self.advance_for_input(now_ms);
        if receipts.is_empty() {
            (Batch::new(), error, false)
        } else {
            let (batch, error) = self.commit_tree(&receipts, error, Batch::new());
            (batch, error, true)
        }
    }

    /// The event after [`Host::advance_for_input`], its commit last, unless
    /// the timers just fired ended its gesture (`still` false: they changed
    /// or removed the binding the input was validated against). The commits,
    /// the first refusal, and whether the event committed.
    pub(super) fn deliver_after(
        &mut self,
        view: ViewId,
        event: Event,
        mut receipts: Vec<Timed>,
        mut error: Option<String>,
        still: bool,
    ) -> (Vec<Timed>, Option<String>, bool) {
        if !still {
            error.get_or_insert_with(|| "the gesture's binding changed before its event".into());
            return (receipts, error, false);
        }
        let committed = match self.runner.dispatch(view, event) {
            Ok(receipt) => {
                receipts.push(Timed {
                    at_ms: self.runner.now_ms(),
                    receipt,
                });
                true
            }
            Err(e) => {
                error.get_or_insert(format!("{e:?}"));
                false
            }
        };
        (receipts, error, committed)
    }

    /// Consume the fixed v2 photo packet. Geometry does not prove a worker result
    /// or change Kernel layout: it is a bound native observation. Refused stale
    /// inputs never seek their incoming clock. A stale reply may include a batch
    /// retiring old surviving overlays at the existing Engine clock.
    pub fn transform_motion(&mut self, bytes: &[u8]) -> WrappedBatch {
        match self.turn.drag {
            Some(drag) => (drag.transform_motion)(self, bytes),
            None => WrappedBatch::new("\"accepted\":false", self.hold_refusal(UNLINKED)),
        }
    }

    /// [`Host::transform_motion`], where drags are linked.
    pub(crate) fn transform_motion_linked(&mut self, bytes: &[u8]) -> WrappedBatch {
        self.transform_input(bytes).unwrap_or_else(|error| {
            WrappedBatch::new("\"accepted\":false", self.hold_refusal(error))
        })
    }

    fn transform_input(&mut self, bytes: &[u8]) -> Result<WrappedBatch, &'static str> {
        let mut input = Input::decode(bytes)?;
        if input.runtime != self.transform_drags.runtime {
            return Ok(self.transform_refused());
        }
        let Some(handle) = self.runner.kernel().node_by_key(input.binding.handle) else {
            return Ok(self.transform_refused());
        };
        let view = handle.id;
        let Some(record) = self.transform_drags.handles.get(&view) else {
            return Ok(self.transform_refused());
        };
        let live_binding = self
            .transform_drag_binding(view)
            .filter(|b| b.same_nodes(input.binding));
        let Some(live_binding) = live_binding.filter(|_| record.key == input.binding.handle) else {
            return Ok(self.transform_stale());
        };
        let geometry = record.geometry;
        if input.sequence == 0 || input.sequence < geometry.sequence {
            return Ok(self.transform_refused());
        }
        if [11, 12, 13].contains(&input.op)
            && (input.sequence != geometry.sequence || !geometry.ready || !record.release_handler)
        {
            return Ok(self.transform_refused());
        }
        let active = if input.op == 12 || input.op == 13 {
            let Some(active) = self.transform_drags.pairs.get(&input.tokens[0]).copied() else {
                return Ok(self.transform_refused());
            };
            if !active.binding.same_nodes(input.binding)
                || active.sequence != input.sequence
                || active.held.scale().token.serial() != input.tokens[1]
                || active.action_fired
                || active.ending
            {
                return Ok(self.transform_refused());
            }
            if !self.transform_active_valid(active) {
                return Ok(self.transform_stale());
            }
            Some(active)
        } else {
            None
        };
        input.validate(self.engine.now())?;
        if input.op == 10 || input.op == 14 {
            return self.transform_geometry(view, &input, geometry);
        }
        if input.op == 11 {
            let Some(dims) = geometry.dimensions else {
                return Ok(self.transform_refused());
            };
            let clamp = match live_binding.resolve_clamp(dims[0], dims[1]) {
                Ok(clamp) => clamp,
                Err(InvalidTransformDragBounds) => return Ok(self.transform_refused()),
            };
            let held = self
                .engine
                .begin_transform_hold_confined(
                    motion_node(live_binding.target),
                    input.now_ms / 1000.0,
                    Some(input.samples()),
                    clamp,
                )
                .map_err(|_| "transform begin refused")?;
            let Some(held) = held else {
                return Ok(self.transform_refused());
            };
            let target_view = self
                .runner
                .kernel()
                .node_by_key(live_binding.target)
                .expect("binding target")
                .id;
            for start in [held.translate(), held.scale()] {
                self.holds.insert(start.token.serial(), start.token);
            }
            self.transform_drags.pairs.insert(
                held.translate().token.serial(),
                Active {
                    binding: live_binding,
                    target_view,
                    sequence: input.sequence,
                    held,
                    action_fired: false,
                    ending: false,
                },
            );
            self.now_ms = input.now_ms;
            let mut batch = Batch::new();
            self.reconcile_transform_drags(&mut batch);
            self.present(&mut batch, false);
            let fields = format!(
                "\"accepted\":true,\"runtime\":\"{}\",\"geometrySequence\":\"{}\",\"translateToken\":\"{}\",\"scaleToken\":\"{}\",\"value\":[{},{},{}]",
                input.runtime, input.sequence, held.translate().token.serial(),
                held.scale().token.serial(), held.translate().value.x,
                held.translate().value.y, held.scale().value.x
            );
            return Ok(WrappedBatch::new(fields, self.finish(batch, None)));
        }
        let active = active.expect("paired operation");
        let (batch, early_error, _) = if input.op == 13 {
            self.commit_input_timers(input.now_ms)
        } else {
            (Batch::new(), None, false)
        };
        let still = self.transform_active_valid(active);
        if still
            && !self
                .engine
                .update_transform_hold_at(
                    active.held,
                    input.now_ms / 1000.0,
                    input.at_ms / 1000.0,
                    input.samples(),
                )
                .map_err(|_| "transform move refused")?
        {
            return Ok(self.transform_stale());
        }
        if input.op == 12 {
            self.now_ms = input.now_ms;
            let mut batch = Batch::new();
            self.present(&mut batch, false);
            return Ok(accepted(self.finish(batch, None)));
        }
        if let Some(pair) = self.transform_drags.pairs.get_mut(&input.tokens[0]) {
            pair.action_fired = true;
        }
        self.now_ms = input.now_ms;
        // The release position and velocity are the engine's clamped values
        // over every sample the pair received (LLP 1057.001 §3–§4).
        let target_node = motion_node(active.binding.target);
        if let (Some(t), Some(s)) = (
            self.engine.value(target_node, Property::Translate),
            self.engine.value(target_node, Property::Scale),
        ) {
            input.values[0] = t.x;
            input.values[1] = t.y;
            input.values[2] = s.x;
        }
        let at_s = input.at_ms / 1000.0;
        let [translate, scale] = [active.held.translate(), active.held.scale()].map(|s| {
            self.engine
                .hold_velocity(s.token, at_s)
                .unwrap_or(exact_motion::Value::ZERO)
        });
        let measured = [translate.x, translate.y, scale.x];
        input.values[3..].copy_from_slice(&if measured.iter().all(|v| v.is_finite()) {
            measured
        } else {
            [0.0; 3]
        });
        // Timers may have retired the pair. Otherwise the action executes
        // while both original holds still own presentation.
        let (receipts, error, committed) =
            self.deliver_after(view, input.event(), Vec::new(), early_error, still);
        let batch = self.commit_into(&receipts, error, batch);
        let fields = format!(
            "\"accepted\":true,\"dispatched\":true,\"committed\":{committed},\"velocity\":[{},{},{}]",
            input.values[3], input.values[4], input.values[5]
        );
        Ok(WrappedBatch::new(fields, batch))
    }

    fn transform_geometry(
        &mut self,
        view: ViewId,
        input: &Input,
        previous: Geometry,
    ) -> Result<WrappedBatch, &'static str> {
        let dimensions = [
            input.values[0],
            input.values[1],
            input.values[2],
            input.values[3],
        ];
        if input.sequence == previous.sequence {
            if input.op == 10
                && previous.dimensions == Some(dimensions)
                && previous.ready == dimensions.into_iter().all(|v| v > 0.0)
                || input.op == 14 && !previous.ready
            {
                return Ok(accepted(self.finish(Batch::new(), None)));
            }
            return Err("geometry sequence cannot change its facts");
        }
        let changed = input.op == 10 && previous.dimensions != Some(dimensions);
        let dispatch = changed && self.transform_drags.handles[&view].geometry_handler;
        let (mut batch, early_error, had_timers) = self.commit_input_timers(input.now_ms);
        // A timer can replace the binding; its geometry needs a fresh observation.
        if self
            .transform_drag_binding(view)
            .is_none_or(|b| !b.same_nodes(input.binding))
        {
            let (receipts, error, committed) =
                self.deliver_after(view, input.event(), Vec::new(), early_error, false);
            return Ok(admitted(
                self.commit_into(&receipts, error, batch),
                committed,
            ));
        }
        if let Some(handle) = self.transform_drags.handles.get_mut(&view) {
            handle.geometry.sequence = input.sequence;
            handle.geometry.ready = input.op == 10 && dimensions.into_iter().all(|v| v > 0.0);
            if input.op == 10 {
                handle.geometry.dimensions = Some(dimensions);
            }
        }
        // Adopt current authoring while the pair is held, then cancel before
        // geometry feedback. Its action can retarget at this same clock.
        self.engine
            .advance(input.now_ms / 1000.0)
            .map_err(|_| "transform clock refused")?;
        // Latest authored pair targets/declarations arrive while still held.
        if let Some(node) = self.runner.kernel().node_by_key(input.binding.target) {
            let mut sync = exact_kernel::motion::MotionSync::default();
            sync.transitions.push((
                motion_node(node.key),
                exact_kernel::motion::transitions(node.style),
            ));
            for (property, value) in exact_kernel::motion::targets(node.style) {
                if matches!(property, Property::Translate | Property::Scale) {
                    sync.changes.push(exact_motion::Change {
                        node: motion_node(node.key),
                        property,
                        value,
                        velocity: None,
                    });
                }
            }
            if sync.apply(&mut self.engine).is_err() {
                if !had_timers && early_error.is_none() {
                    return Err("transform authoring refused");
                }
                let error = early_error.unwrap_or_else(|| "transform authoring refused".into());
                return Ok(accepted(self.commit_into(&[], Some(error), batch)));
            }
        }
        let active: Vec<_> = self
            .transform_drags
            .pairs
            .iter()
            .filter_map(|(&serial, a)| (a.binding.target == input.binding.target).then_some(serial))
            .collect();
        for serial in active {
            self.retire_transform_pair(serial, &mut batch);
        }
        if dispatch {
            let (receipts, error, committed) =
                self.deliver_after(view, input.event(), Vec::new(), early_error, true);
            Ok(admitted(
                self.commit_into(&receipts, error, batch),
                committed,
            ))
        } else if had_timers || early_error.is_some() {
            Ok(admitted(self.commit_into(&[], early_error, batch), true))
        } else {
            self.present(&mut batch, false);
            Ok(accepted(self.finish(batch, None)))
        }
    }

    fn transform_drag_binding(&self, view: ViewId) -> Option<TransformDragBinding> {
        let handle = self.transform_drags.handles.get(&view)?;
        if !handle.release_handler {
            return None;
        }
        self.runner
            .kernel()
            .transform_drag_binding(handle.key)
            .filter(|b| {
                (handle.geometry_handler || b.axis.is_confined())
                    && Some(b.target) == self.transform_drags.owner
                    && supported_mapping(self.runner.kernel(), &self.engine, *b)
            })
    }

    fn reconcile_transform_owner(&mut self) {
        let kernel = self.runner.kernel();
        self.transform_drags
            .handles
            .retain(|_, h| kernel.node_by_key(h.key).is_some());
        let mut first = None;
        let mut current_valid = false;
        let mut valid = BTreeMap::new();
        for h in self.transform_drags.handles.values() {
            if !h.release_handler {
                continue;
            }
            if let Some(b) = kernel
                .transform_drag_binding(h.key)
                .filter(|b| h.geometry_handler || b.axis.is_confined())
            {
                valid.insert(
                    b.target,
                    kernel.node_by_key(b.target).expect("valid target").id,
                );
                first.get_or_insert(b.target);
                current_valid |= self.transform_drags.owner == Some(b.target);
            }
        }
        // Keep one eligible owner across sibling handle removal; never steal a
        // live owner for a second target.
        if !current_valid {
            self.transform_drags.owner = first;
        }
        // Forget a report when the target loses its last valid binding.
        self.transform_drags
            .reported_targets
            .retain(|target| valid.contains_key(target));
        if let Some(owner) = self.transform_drags.owner {
            let owner_view = valid[&owner];
            for (target, view) in valid {
                if target != owner && self.transform_drags.reported_targets.insert(target) {
                    self.log(&format!(
                        "transformDragFor: target view #{view} passed over for owner view #{owner_view}; one owner (first valid, never stolen; LLP 1071)"
                    ));
                }
            }
        }
    }

    fn transform_active_valid(&self, a: Active) -> bool {
        let Some(node) = self.runner.kernel().node_by_key(a.binding.handle) else {
            return false;
        };
        let Some(handle) = self.transform_drags.handles.get(&node.id) else {
            return false;
        };
        let live = [a.held.translate(), a.held.scale()].map(|s| self.engine.has_hold(s.token));
        handle.geometry.ready
            && handle.geometry.sequence == a.sequence
            && self.transform_drag_binding(node.id) == Some(a.binding)
            && if a.ending {
                live.into_iter().any(|v| v)
            } else {
                live.into_iter().all(|v| v)
            }
    }

    pub(crate) fn reconcile_transform_drags(&mut self, batch: &mut Batch) {
        self.reconcile_transform_owner();
        let invalid: Vec<_> = self
            .transform_drags
            .pairs
            .iter()
            .filter_map(|(&serial, &a)| (!self.transform_active_valid(a)).then_some(serial))
            .collect();
        for serial in invalid {
            self.retire_transform_pair(serial, batch);
        }
    }

    fn retire_transform_pair(&mut self, serial: u64, batch: &mut Batch) {
        let a = self
            .transform_drags
            .pairs
            .remove(&serial)
            .expect("collected pair");
        for start in [a.held.translate(), a.held.scale()] {
            // Independent original-token cleanup: a replacement is never
            // ended, and stale packet time cannot be used for cancellation.
            let _ = self
                .engine
                .end_hold(start.token, self.engine.now(), HoldEnd::Cancel);
            self.holds.remove(&start.token.serial());
            batch.retire_transform_token(a.target_view, self.transform_drags.runtime, start.token);
        }
    }

    pub(crate) fn transform_member_ended(&mut self, serial: u64) {
        let pair = self.transform_drags.pairs.iter().find_map(|(&key, a)| {
            [a.held.translate(), a.held.scale()]
                .iter()
                .any(|s| s.token.serial() == serial)
                .then_some(key)
        });
        if let Some(key) = pair {
            let a = self.transform_drags.pairs.get_mut(&key).expect("found");
            a.ending = true;
            if [a.held.translate(), a.held.scale()]
                .into_iter()
                .all(|s| !self.engine.has_hold(s.token))
            {
                self.transform_drags.pairs.remove(&key);
            }
        }
    }

    fn transform_refused(&self) -> WrappedBatch {
        WrappedBatch::new("\"accepted\":false", self.refused(None))
    }

    fn transform_stale(&mut self) -> WrappedBatch {
        let mut batch = Batch::new();
        self.reconcile_transform_drags(&mut batch);
        self.present(&mut batch, false);
        WrappedBatch::new("\"accepted\":false", self.finish(batch, None))
    }

    pub(crate) fn emit_transform_drags(&mut self, batch: &mut Batch) {
        self.reconcile_transform_owner();
        let kernel = self.runner.kernel();
        let owner = self.transform_drags.owner;
        let mut pending = false;
        for (&view, handle) in &mut self.transform_drags.handles {
            let authored = kernel.transform_drag_binding(handle.key).filter(|b| {
                handle.release_handler
                    && (handle.geometry_handler || b.axis.is_confined())
                    && Some(b.target) == owner
            });
            let binding = authored.filter(|b| supported_mapping(kernel, &self.engine, *b));
            pending |= authored.is_some() && binding.is_none();
            if handle.published == Some(binding) {
                continue;
            }
            handle.geometry.ready = false;
            handle.geometry.dimensions = None;
            handle.published = Some(binding);
            let targets = binding.and_then(|b| {
                Some([
                    (b.target, kernel.node_by_key(b.target)?.id),
                    (b.clip, kernel.node_by_key(b.clip)?.id),
                ])
            });
            let axis = binding.map_or("both", |b| b.axis.as_str());
            batch.transform_drag(
                view,
                self.transform_drags.runtime,
                handle.key,
                targets,
                axis,
            );
        }
        self.transform_drags.mapping_pending = pending;
    }
}
fn accepted(batch: String) -> WrappedBatch {
    WrappedBatch::new("\"accepted\":true", batch)
}

/// A geometry reply that says whether its event committed: a timer's
/// refusal in the batch is not the observation's.
fn admitted(batch: String, committed: bool) -> WrappedBatch {
    WrappedBatch::new(
        format!("\"accepted\":true,\"committed\":{committed}"),
        batch,
    )
}

// Actual native samples are certified again by Swift. This preflight rejects
// ancestor motion even at an identity crossing, before trusting a packet clock.
fn supported_mapping(kernel: &Kernel, engine: &Engine, binding: TransformDragBinding) -> bool {
    let Some(mut node) = kernel.node_by_key(binding.handle) else {
        return false;
    };
    loop {
        for property in [Property::Translate, Property::Scale, Property::Rotate] {
            if node.key == binding.target && property != Property::Rotate {
                continue;
            }
            let key = motion_node(node.key);
            if engine.is_active(key, property)
                || engine
                    .value(key, property)
                    .is_some_and(|v| Some(v) != property.identity())
            {
                return false;
            }
        }
        let Some(parent) = node.parent else {
            return true;
        };
        let Some(next) = kernel.node(parent) else {
            return false;
        };
        node = next;
    }
}
