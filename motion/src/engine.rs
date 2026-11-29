//! The engine: per-node presentation state under a seekable clock.
//!
//! @ref LLP 1002 §3 (the frame; who owns the clock); LLP 1003 §3
//!
//! The host owns time. It tells the engine what the kernel committed
//! ([`Engine::observe`], one [`Change`] per animatable row that changed),
//! advances the clock ([`Engine::advance`]), and takes the presentation values
//! to paint ([`Engine::frame`]). The engine holds no thread, no timer, and no
//! reference to the kernel: nodes are numbers the host chose.
//!
//! Because every running transition is a closed-form function of clock time,
//! `advance(t)` is a seek. A test advances to `0.3` and reads; an agent's
//! `clock` operation advances to [`Engine::settle_time`] and reads; nothing
//! ever waits. On the web none of this runs per frame — the browser is the
//! executor — but the same engine under a virtual clock is the oracle a web
//! host's output is compared against.

use crate::property::{Property, Value};
use crate::transition::{Curve, Running, Transition, TransitionError, Transitions};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

mod animate;
mod clock;
mod first_frame;
mod hold;
mod links;
pub use first_frame::HOLD_DEADLINE;
pub use links::EngineLinks;
mod path;
mod played;
mod schedule;
mod slots;
pub use played::{PlayedCurve, PlayedTransition, TransitionEnds};
mod timeline;
pub use animate::AnimationPlay;
pub use hold::{HoldEnd, HoldStart, HoldToken, TransformHold};
pub use timeline::NamedTimeline;

/// One animatable row's new target, as committed by the kernel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Change {
    /// The node, in the host's numbering.
    pub node: u64,
    /// Which property.
    pub property: Property,
    /// The new target (the style value after the commit).
    pub value: Value,
    /// Velocity the value is already moving at — a released gesture's — for
    /// a spring to inherit. Ignored by easings, which CSS gives no velocity.
    pub velocity: Option<Value>,
}

/// One value for the host to paint this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Presentation {
    /// The node, in the host's numbering.
    pub node: u64,
    /// Which property.
    pub property: Property,
    /// The value to paint.
    pub value: Value,
}

/// Why the engine refused an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineError {
    /// `advance` was called with a time before the current one.
    ClockWentBackwards,
    /// A time or value was infinite or NaN.
    NonFinite,
    /// A scalar property carried a nonzero second component.
    InvalidValueShape,
    /// All process-local hold serials have been used; none may be reused.
    HoldSerialExhausted,
    /// A `transition` row was invalid.
    Transition(TransitionError),
    /// An `animation` row was invalid (LLP 1055 D5).
    InvalidAnimation,
}

/// Every observed property of every node has a slot (four per node by
/// receipt sync), and almost all are settled: presented at their target,
/// nothing running, no hold. A settled slot is its target alone; the rest
/// lives in a box made when the presentation leaves the target and dropped
/// when it settles again. One settled at its property's identity is not
/// even that, but a bit ([`slots::Slots`]). Readers see the same values
/// either way.
#[derive(Debug, Clone, PartialEq)]
struct Slot {
    target: Value,
    live: Option<Box<Live>>,
}

#[derive(Debug, Clone, PartialEq)]
struct Live {
    presented: Value,
    running: Option<Running>,
    owner: Option<Owner>,
}

/// Bitwise, so a settled slot hands back exactly the value it was given
/// (`-0` is not `0` here).
fn same(a: Value, b: Value) -> bool {
    [a.x, a.y, a.z, a.w]
        .iter()
        .zip([b.x, b.y, b.z, b.w])
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

impl Slot {
    fn settled(target: Value) -> Slot {
        Slot { target, live: None }
    }
    fn presented(&self) -> Value {
        self.live.as_ref().map_or(self.target, |l| l.presented)
    }
    fn running(&self) -> Option<&Running> {
        self.live.as_ref()?.running.as_ref()
    }
    fn owner(&self) -> Option<Owner> {
        self.live.as_ref()?.owner
    }
    /// The box, made (presenting the target) if the slot was settled.
    fn live(&mut self) -> &mut Live {
        let target = self.target;
        self.live.get_or_insert_with(|| {
            Box::new(Live {
                presented: target,
                running: None,
                owner: None,
            })
        })
    }
    /// A settled slot gives its box back.
    fn settle(&mut self) {
        if self.live.as_ref().is_some_and(|l| {
            l.running.is_none() && l.owner.is_none() && same(l.presented, self.target)
        }) {
            self.live = None;
        }
    }
    fn set_target(&mut self, target: Value) {
        if !same(target, self.target) {
            // The presentation stays where it is.
            self.live();
        }
        self.target = target;
        self.settle();
    }
    fn set_presented(&mut self, presented: Value) {
        if self.live.is_none() && same(presented, self.target) {
            return;
        }
        self.live().presented = presented;
        self.settle();
    }
    fn set_running(&mut self, running: Option<Running>) {
        if self.live.is_none() && running.is_none() {
            return;
        }
        self.live().running = running;
        self.settle();
    }
    fn take_running(&mut self) -> Option<Running> {
        let running = self.live.as_mut()?.running.take();
        self.settle();
        running
    }
    fn set_owner(&mut self, owner: Option<Owner>) {
        if self.live.is_none() && owner.is_none() {
            return;
        }
        self.live().owner = owner;
        self.settle();
    }
}

/// One process-unique identity follows a held property into its own return.
/// Authored replacement curves have no owner; no historical identities remain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Held(u64),
    Returning(u64),
}

/// Fixed-size identity of a running spring's complete curve. Web hosts compare
/// this before lowering frames, so a seek or unrelated input does not regenerate
/// an unchanged curve. Contains no sampled frames or derived settle duration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringDescriptor {
    /// Clock time the spring starts moving, including its declared delay.
    pub start: f64,
    /// Presentation at release.
    pub from: Value,
    /// Authored target for this curve.
    pub target: Value,
    /// Release velocity in property units per second.
    pub velocity: Value,
    /// Parameters captured when this curve began.
    pub config: crate::spring::SpringConfig,
}

/// A spring in flight, restated for a host that lowers it instead of
/// sampling it per frame — the web, where the browser plays the frames
/// through `Element.animate` with linear easing (LLP 1002 D2).
#[derive(Debug, Clone, PartialEq)]
pub struct SpringFrames {
    /// The node.
    pub node: u64,
    /// The property.
    pub property: Property,
    /// Clock time the spring starts moving (its change time plus delay).
    pub start: f64,
    /// Seconds from `start` to rest.
    pub duration: f64,
    /// Values on the 240 Hz grid, evenly spaced from `start` to `start +
    /// duration`; the first is the release value, the last the target.
    pub values: Vec<Value>,
}

// Engine keys are host-allocated integers, never text. Frame order belongs
// to `dirty`, not the target lookup table.
#[derive(Debug, Default)]
struct SlotHasher(u64);
impl Hasher for SlotHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64(u64::from(*byte));
        }
    }
    fn write_u8(&mut self, value: u8) {
        self.write_u64(u64::from(value));
    }
    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

std::thread_local! {
    static STILL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While it lives, a change any engine on this thread observes jumps to its
/// value: no transition starts, and one running on the property stops there
/// (a scrub's frame, which follows the tool's gesture, LLP 1121 D13): the
/// whole commit's, its layout and heights observed after its rows
/// included. An animation plays on.
#[must_use]
pub struct Still(bool);

/// See [`Still`].
pub fn still() -> Still {
    Still(STILL.with(|s| s.replace(true)))
}

impl Drop for Still {
    fn drop(&mut self) {
        STILL.with(|s| s.set(self.0));
    }
}

/// The motion state of every node the host has told it about.
#[derive(Debug)]
pub struct Engine {
    // The input clock: inputs, holds, releases and timer receipts move it.
    now: f64,
    // The latest presented frame's instant (LLP 1003.001 D5); every sample is
    // at the later of the two, `sample_time`.
    shown: f64,
    // Curves an author's commit begins wait for the first presented frame
    // (LLP 1003.001): a host whose display drives the clock turns this on.
    start_on_frame: bool,
    // Nothing will present a frame (the page is hidden or frozen, no surface):
    // curves start at their commit and nothing is held (LLP 1003.001 D9).
    unpresentable: bool,
    // The `carried` of the latest present applied: an earlier one is stale.
    carried: f64,
    // Keys whose running curve may be pending, for the frame that starts them.
    pending: BTreeSet<(u64, Property)>,
    // Nodes no presented frame shows yet though they are committed (a batch
    // the host prepares off screen): what is pending on them waits on.
    unshown: BTreeSet<u64>,
    // Missing means `all 0s`; an empty list is explicit `none`.
    transitions: BTreeMap<u64, Transitions>,
    slots: slots::Slots,
    // Observed targets provide CSS's before-change style, but only live curves
    // need a clock. Holds and settled slots never enter this index.
    running: BTreeSet<(u64, Property)>,
    // Transitions a host plays itself (`play_transition`): kept for a
    // reversal's arithmetic, never sampled, dropped once ended.
    played: BTreeSet<(u64, Property)>,
    dirty: HashSet<(u64, Property), BuildHasherDefault<SlotHasher>>,
    // CSS animations per node (LLP 1055 D5), and the nodes a sampling host
    // must still advance: some animation running and not yet ended.
    animations: BTreeMap<u64, Vec<AnimationPlay>>,
    animating: BTreeSet<u64>,
    // Nodes whose unbound plays started since the last frame; drained in
    // `frame()` after `seek_timelines()` so steady-state frames do O(1) work.
    newly_clocked: Vec<u64>,
    // Indexed by property; past the wire's for `Property::Layout` and `d`,
    // which no animation names and nothing lowers.
    lowered: [bool; Property::SLOTS],
    // Nodes whose animations are sampled whatever `lowered` says: a host
    // decides per node what its compositor plays faithfully (LLP 1055.000
    // D15: eligibility is per effect, not per property name).
    forced: BTreeSet<u64>,
    // Held presentations, by hold serial, for a release velocity where the
    // platform measures none (LLP 1057.001 §3). Only live holds keep one.
    held: BTreeMap<u64, crate::velocity::VelocityTracker>,
    // Each node's `-exact-layout-transition` declaration (LLP 1063): the only thing
    // that moves `Property::Layout`, so `transition: all` never covers layout.
    layout: BTreeMap<u64, Transition>,
    // The appearance a keyframe's `light-dark()` colour takes (LLP 1062 D9),
    // and the nodes whose own appearance differs from it.
    dark: bool,
    node_dark: BTreeMap<u64, bool>,
    // Drag, scroll and view timelines (LLP 1057.003): drag sources,
    // scrollers' offsets and bound consumers.
    timelines: timeline::Timelines,
    // Clock timelines (LLP 1055.002): each node's, and each one's origin.
    clocks: clock::Clocks,
    // Each path's `d`, and the two ends of its transition (LLP 1055.000
    // D15); the progress is the node's `Property::D` slot.
    paths: BTreeMap<u64, path::Track<crate::path::PathValue>>,
    // Each `filter` a transition covers, and its transition's ends (LLP
    // 1003.002 D6); the progress is the node's `Property::Filter` slot.
    filters: BTreeMap<u64, path::Track<crate::filter::FilterValue>>,
    // Each box's `path()` clip, and its transition's ends (LLP 1003.003 D5);
    // the progress is the node's `Property::ClipPath` slot.
    clips: BTreeMap<u64, path::Track<crate::clip::ClipValue>>,
    // While true, running transitions present their targets without moving the
    // clock or retiring curves, for a picture or check at rest (LLP 1116.003 D8).
    picture_hold: bool,
    // What plays: every animation, or nothing but settled values (LLP
    // 1047.001 D3), chosen once when the engine is made.
    links: &'static links::EngineLinks,
}

impl Engine {
    /// An engine at time zero with no nodes.
    pub fn new() -> Engine {
        Engine::default()
    }

    /// The clock.
    pub fn now(&self) -> f64 {
        self.now
    }

    /// Whether running transitions are currently held at their settled targets
    /// for a picture or check at rest (LLP 1116.003 D8).
    pub fn picture_held(&self) -> bool {
        self.picture_hold
    }

    /// Hold every running non-height transition at its settled target without
    /// advancing the clock or retiring curves, for a picture or check at rest
    /// (LLP 1116.003 D8). Releasing restores the clock's presentation.
    /// Returns whether any live presentation changed.
    pub fn set_picture_hold(&mut self, held: bool) -> bool {
        if self.picture_hold == held {
            return false;
        }
        self.picture_hold = held;
        let mut changed = false;
        for &key in self.running.iter().chain(self.played.iter()) {
            if key.1 != Property::Height {
                self.dirty.insert(key);
                changed = true;
            }
        }
        changed
    }

    /// Return the tables' spare room: they grow to the most nodes ever
    /// observed at once (a list mid-fling), and settle smaller. Only a table
    /// holding more than twice what it needs shrinks, so a steady one never
    /// churns.
    pub fn trim(&mut self) {
        self.slots.trim();
        if self.dirty.capacity() > 2 * self.dirty.len().max(256) {
            self.dirty.shrink_to_fit();
        }
    }

    /// Whether the current declaration drives this property as a physical spring.
    pub fn has_spring_transition(&self, node: u64, property: Property) -> bool {
        let row = if property == Property::Layout {
            self.layout.get(&node)
        } else {
            self.transitions
                .get(&node)
                .and_then(|t| t.matching(property))
        };
        row.is_some_and(|t| {
            matches!(
                t.governing(property).timing,
                crate::TimingFunction::Spring(_)
            )
        })
    }

    /// Set a node's `transition` row. An existing transition keeps its timing
    /// while the row still covers its property; observation cancels it otherwise.
    pub fn set_transitions(
        &mut self,
        node: u64,
        transitions: Transitions,
    ) -> Result<(), EngineError> {
        (self.links.set_transitions)(self, node, transitions)
    }

    pub(super) fn set_transitions_full(
        &mut self,
        node: u64,
        transitions: Transitions,
    ) -> Result<(), EngineError> {
        transitions.validate().map_err(EngineError::Transition)?;
        if transitions.0.as_slice() == [Transition::INITIAL] {
            self.transitions.remove(&node);
        } else {
            self.transitions.insert(node, transitions);
        }
        Ok(())
    }

    /// Set a node's `-exact-layout-transition` row (LLP 1063): the last declaration
    /// that covers every property governs [`Property::Layout`] changes
    /// observed from now on. One that names a property governs nothing, as
    /// `transition: opacity 1s` does not move a box.
    pub fn set_layout_transition(
        &mut self,
        node: u64,
        transitions: &Transitions,
    ) -> Result<(), EngineError> {
        (self.links.set_layout_transition)(self, node, transitions)
    }

    pub(super) fn set_layout_transition_full(
        &mut self,
        node: u64,
        transitions: &Transitions,
    ) -> Result<(), EngineError> {
        transitions.validate().map_err(EngineError::Transition)?;
        match transitions.matching(Property::Layout) {
            Some(declaration) => self.layout.insert(node, declaration.clone()),
            None => self.layout.remove(&node),
        };
        Ok(())
    }

    /// Keep `slot` for `key`, noting that the node holds the property.
    fn keep(&mut self, key: (u64, Property), slot: Slot) {
        self.slots.insert(key, slot);
    }

    /// Whether the engine holds nothing of `node`'s but settled values: no
    /// transition, layout transition, animation, appearance, timeline, clock
    /// or path, no curve running, pending or played, no hold. (Whether a
    /// host samples the node's animations itself, [`Engine::set_node_sampled`],
    /// is not counted: it has none, and the host says so again for every
    /// node it restates.) Forgetting
    /// such a node and observing its values again leaves what observing
    /// them alone does (and presents only those that changed): what a
    /// producer that renews a node (a list row rebound, LLP 1078) may count
    /// on when the node's new rows are as bare.
    pub fn at_rest(&self, node: u64) -> bool {
        let none = |keys: &BTreeSet<(u64, Property)>| {
            keys.range((node, Property::Translate)..)
                .next()
                .is_none_or(|key| key.0 != node)
        };
        let mut held = self.slots.held(node);
        let mut settled = true;
        while held != 0 && settled {
            let property = Property::from_slot(held.trailing_zeros());
            held &= held - 1;
            settled = self
                .slots
                .get(&(node, property))
                .is_none_or(|slot| slot.live.is_none());
        }
        settled
            && self.transitions.get(&node).is_none_or(|t| t.0.is_empty())
            && !self.layout.contains_key(&node)
            && !self.node_dark.contains_key(&node)
            && !self.animations.contains_key(&node)
            && !self.animating.contains(&node)
            && !self.paths.contains_key(&node)
            && !self.filters.contains_key(&node)
            && !self.clips.contains_key(&node)
            && !self.timelines.names(node)
            && !self.clocks.names(node)
            && none(&self.running)
            && none(&self.pending)
            && none(&self.played)
    }

    /// Forget a node entirely.
    pub fn remove(&mut self, node: u64) {
        self.transitions.remove(&node);
        self.layout.remove(&node);
        self.node_dark.remove(&node);
        self.animations.remove(&node);
        self.animating.remove(&node);
        self.forced.remove(&node);
        self.forget_timelines(node);
        self.forget_clock(node);
        self.paths.remove(&node);
        self.filters.remove(&node);
        self.clips.remove(&node);
        // A forgotten node's lists present no row ([`Engine::frame`])
        for p in Property::TRANSITION_ONLY {
            self.dirty.remove(&(node, p));
        }
        // Removing a list must not scan every other node once per row, nor
        // probe every table once per property: a list row's retirement
        // removes a node per box. Its running, pending and played curves are
        // one range of each ordered index; its pending frame entries
        // (`dirty`) present nothing once its slots and animations are gone
        // (`frame` finds neither), so the next frame's drain takes them.
        for keys in [&mut self.running, &mut self.pending, &mut self.played] {
            let of_node: Vec<(u64, Property)> = keys
                .range((node, Property::Translate)..)
                .take_while(|key| key.0 == node)
                .copied()
                .collect();
            for key in of_node {
                keys.remove(&key);
            }
        }
        self.slots.remove_node(node);
    }

    /// Forget only this property's target, curve, hold and pending frame.
    /// Returns whether it existed. Other properties and the node's transition
    /// declaration survive; readoption takes a new value without transitioning.
    /// No clock change occurs, and old hold tokens immediately become stale.
    pub fn remove_property(&mut self, node: u64, property: Property) -> bool {
        if property == Property::D {
            self.paths.remove(&node);
        }
        if property == Property::Filter {
            self.filters.remove(&node);
        }
        if property == Property::ClipPath {
            self.clips.remove(&node);
        }
        self.dirty.remove(&(node, property));
        self.running.remove(&(node, property));
        self.pending.remove(&(node, property));
        self.played.remove(&(node, property));
        self.slots.remove(&(node, property)).is_some()
    }

    /// Whether this property is held or has a running curve, including delay.
    /// Equality with its target does not imply rest: a spring may carry velocity
    /// at zero displacement. Holds are active here but remain clock-quiescent.
    pub fn is_active(&self, node: u64, property: Property) -> bool {
        self.slots.get(&(node, property)).is_some_and(|slot| {
            matches!(slot.owner(), Some(Owner::Held(_))) || slot.running().is_some()
        })
    }

    /// A committed change to one animatable row. This is CSS Transitions §3:
    /// a property the engine has never seen takes its value with no
    /// transition (there is no before-change style); otherwise a matching
    /// `transition` declaration starts one from the current value, or
    /// interrupts and possibly reverses the one running.
    pub fn observe(&mut self, change: Change) -> Result<(), EngineError> {
        (self.links.observe)(self, change)
    }

    pub(super) fn observe_full(&mut self, change: Change) -> Result<(), EngineError> {
        let observed = self.observe_slot(change);
        self.slots.compact(&(change.node, change.property));
        observed
    }

    fn observe_slot(&mut self, change: Change) -> Result<(), EngineError> {
        validate_value(change.property, change.value)?;
        if let Some(velocity) = change.velocity {
            validate_value(change.property, velocity)?;
        }
        let key = (change.node, change.property);
        let now = self.sample_time();
        let pend = self.holds().then_some(now);
        // Layout moves only under `-exact-layout-transition`; a spring on a
        // property no spring drives as physics is its curve from rest (LLP
        // 1062 D3).
        let matching = if change.property == Property::Layout {
            self.layout.get(&change.node)
        } else {
            self.transitions
                .get(&change.node)
                .and_then(|t| t.matching(change.property))
        };
        let covered = matching.is_some()
            || change.property != Property::Layout && !self.transitions.contains_key(&change.node);
        let declaration = matching
            .filter(|t| t.starts() && !STILL.with(std::cell::Cell::get))
            .map(|t| t.governing(change.property));

        // An unchanged settled slot (most of a touched node's) changes
        // nothing; asking for it mutably would make an entry of a bit.
        let released = change.velocity.is_some_and(|v| v != Value::ZERO)
            && declaration
                .as_ref()
                .is_some_and(|t| matches!(t.timing, crate::TimingFunction::Spring(_)));
        let unchanged =
            |slot: &Slot| !released && slot.live.is_none() && slot.target == change.value;
        if self.slots.get(&key).is_some_and(unchanged) {
            self.played.remove(&key);
            return Ok(());
        }
        let Some(slot) = self.slots.get_mut(&key) else {
            self.keep(key, Slot::settled(change.value));
            self.dirty.insert(key);
            return Ok(());
        };

        let after = change.value;
        // A played transition comes back to be sampled (or played again):
        // a retarget measures from its curve, as for a running one.
        let played = self.played.remove(&key);
        if matches!(slot.owner(), Some(Owner::Held(_))) {
            slot.set_target(after);
            return Ok(());
        }
        match slot.take_running() {
            None => {
                if after == slot.target && !released {
                    return Ok(());
                }
                slot.set_owner(None);
                let before = slot.presented();
                slot.set_target(after);
                match declaration {
                    Some(declaration) => {
                        let velocity = change.velocity.unwrap_or(Value::ZERO);
                        let mut running = Running::start(
                            &declaration,
                            change.property,
                            (before, after),
                            velocity,
                            now,
                            before,
                            1.0,
                        );
                        running.pending = pend;
                        let presented = running.sample(now).value;
                        slot.set_running(Some(running));
                        slot.set_presented(presented);
                    }
                    None => slot.set_presented(after),
                }
            }
            Some(running) => {
                // Coverage survives a zero duration; timing changes do not
                // rewrite a running curve (CSS Transitions §3).
                // Compared as changes state it (the slot's target): a curve
                // between colour spaces ends in Oklab
                if after == slot.target && covered {
                    slot.set_running(Some(running));
                    if played {
                        self.played.insert(key);
                    }
                    return Ok(());
                }
                slot.set_owner(None);
                let current = running.sample(now);
                slot.set_target(after);
                let inherited = change.velocity.unwrap_or_else(|| {
                    if change.property == Property::Rotate {
                        Value::scalar(crate::rotation::retarget_velocity(
                            running.from,
                            running.to,
                            current.value,
                            after,
                            current.velocity.x,
                        ))
                    } else {
                        current.velocity
                    }
                });
                let Some(declaration) = declaration.filter(|t| {
                    current.value != after
                        || inherited != Value::ZERO
                            && matches!(t.timing, crate::TimingFunction::Spring(_))
                }) else {
                    slot.set_presented(after);
                    self.running.remove(&key);
                    self.pending.remove(&key);
                    self.dirty.insert(key);
                    return Ok(());
                };
                let (adjusted, factor) = running.reversal(&declaration, current.value, after, now);
                let mut next = Running::start(
                    &declaration,
                    change.property,
                    (current.value, after),
                    inherited,
                    now,
                    adjusted,
                    factor,
                );
                next.pending = pend;
                let presented = next.sample(now).value;
                slot.set_running(Some(next));
                slot.set_presented(presented);
            }
        }
        if slot.running().is_some() {
            self.running.insert(key);
            if pend.is_some() {
                self.pending.insert(key);
            }
        }
        self.dirty.insert(key);
        Ok(())
    }

    /// A change no author made — a list's rows moved because rows above them
    /// were built or measured — taken with no transition: an idle property's
    /// target and presentation both become the value, so nothing moves on
    /// screen and nothing is left to present. A property that is running or
    /// held is observed as an ordinary change.
    pub fn observe_settled(&mut self, change: Change) -> Result<(), EngineError> {
        validate_value(change.property, change.value)?;
        let key = (change.node, change.property);
        let idle = |slot: &Slot| slot.running().is_none() && slot.owner().is_none();
        if !self.slots.get(&key).is_some_and(idle) {
            return self.observe(change);
        }
        let slot = self.slots.get_mut(&key).expect("an observed property");
        slot.set_target(change.value);
        slot.set_presented(change.value);
        self.slots.compact(&key);
        self.played.remove(&key);
        Ok(())
    }

    /// Move the clock to `now` and sample every running transition there.
    /// Seeking is the only operation: the result depends on `now`, never on
    /// how many calls it took to get there.
    pub fn advance(&mut self, now: f64) -> Result<(), EngineError> {
        (self.links.advance)(self, now)
    }

    pub(super) fn advance_full(&mut self, now: f64) -> Result<(), EngineError> {
        self.validate_time(now)?;
        self.now = now;
        let now = self.sample_time();
        self.running.retain(|key| {
            let slot = self.slots.get_mut(key).expect("running slot");
            let sample = slot.running().expect("indexed curve").sample(now);
            // Done presents the target in its own encoding: the curve may
            // have run in Oklab (LLP 1100 D2).
            slot.set_presented(if sample.done {
                slot.target
            } else {
                sample.value
            });
            if sample.done {
                slot.set_running(None);
                slot.set_owner(None);
                self.pending.remove(key);
            }
            self.dirty.insert(*key);
            !sample.done
        });
        self.retire_played(now);
        self.advance_animations();
        Ok(())
    }

    fn validate_time(&self, now: f64) -> Result<(), EngineError> {
        if !now.is_finite() {
            return Err(EngineError::NonFinite);
        }
        if now < self.now {
            return Err(EngineError::ClockWentBackwards);
        }
        Ok(())
    }

    /// The values that changed since the last frame, in node order. Taking
    /// them clears the set; a host paints exactly these.
    pub fn frame(&mut self) -> Vec<Presentation> {
        // A timeline's consumers are held where its source now is, so this
        // frame carries both (LLP 1057.003 D2).
        self.seek_timelines();
        self.mark_clocked_animations();
        let mut dirty: Vec<_> = std::mem::take(&mut self.dirty).into_iter().collect();
        dirty.sort_unstable();
        dirty
            .into_iter()
            .filter_map(|key| {
                let slot = self.slots.get(&key);
                // A sampling host paints an animation over the property's own
                // value; a running transition is above animations in the CSS
                // cascade, so it wins while it runs (LLP 1055 D5).
                let transitioning = slot.is_some_and(|s| s.running().is_some());
                let underlying = slot.map(|s| {
                    if self.picture_hold && transitioning && key.1 != Property::Height {
                        s.target
                    } else {
                        s.presented()
                    }
                });
                let animated = (!self.lowered_for(key.0, key.1) && !transitioning)
                    .then(|| {
                        let base = underlying.or_else(|| base(key.1))?;
                        self.animated(key.0, key.1, base)
                    })
                    .flatten();
                // A list's slot gone presents its row, the end of its
                // progress: the host draws what the row says
                let row = (slot.is_none() && Property::TRANSITION_ONLY.contains(&key.1))
                    .then(|| Value::scalar(1.0));
                animated.or(underlying).or(row).map(|value| Presentation {
                    node: key.0,
                    property: key.1,
                    value: presentation(key.1, value),
                })
            })
            .collect()
    }

    /// The running spring's identity, without allocating, sampling, or computing
    /// its settle time. After one slot lookup this only copies fixed-size fields.
    /// `None` for held, settled, unknown properties and easings. A host may lower
    /// frames only when this descriptor differs from its last playback.
    pub fn spring_descriptor(&self, node: u64, property: Property) -> Option<SpringDescriptor> {
        (self.links.spring_descriptor)(self, node, property)
    }

    pub(super) fn spring_descriptor_full(
        &self,
        node: u64,
        property: Property,
    ) -> Option<SpringDescriptor> {
        let running = self.slots.get(&(node, property))?.running()?;
        let Curve::Spring {
            config, velocity, ..
        } = &running.curve
        else {
            return None;
        };
        Some(SpringDescriptor {
            start: running.start_at(self.sample_time()),
            from: running.from,
            target: running.to,
            velocity: *velocity,
            config: *config,
        })
    }

    /// The spring running on one property, lowered to frames; `None` when
    /// nothing runs there or what runs is an easing.
    pub fn spring_frames(&self, node: u64, property: Property) -> Option<SpringFrames> {
        (self.links.spring_frames)(self, node, property)
    }

    pub(super) fn spring_frames_full(&self, node: u64, property: Property) -> Option<SpringFrames> {
        let running = self.slots.get(&(node, property))?.running()?;
        let (duration, values) = running.spring_frames()?;
        Some(SpringFrames {
            node,
            property,
            start: running.start_at(self.sample_time()),
            duration,
            values,
        })
    }

    /// The current presentation value of one property, without the temporary
    /// picture-hold override so timeline seeking and height layout always read
    /// the clock's true sample.
    pub fn value(&self, node: u64, property: Property) -> Option<Value> {
        self.slots
            .get(&(node, property))
            .map(|s| presentation(property, s.presented()))
    }

    /// What a sampling host paints for one property now: a sampled
    /// animation over the property's own value, unless a transition runs
    /// (it wins) or the animation is lowered (the compositor plays it); else
    /// the slot's value. `frame` reports the same values as they change.
    pub fn sampled_value(&self, node: u64, property: Property) -> Option<Value> {
        let slot = self.slots.get(&(node, property));
        let transitioning = slot.is_some_and(|s| s.running().is_some());
        let underlying = slot.map(|s| {
            if self.picture_hold && transitioning && property != Property::Height {
                s.target
            } else {
                s.presented()
            }
        });
        if transitioning || self.lowered_for(node, property) {
            return underlying.map(|v| presentation(property, v));
        }
        let base = underlying.or_else(|| base(property))?;
        self.animated(node, property, base)
            .or(underlying)
            .map(|v| presentation(property, v))
    }

    /// The current target of one property.
    pub fn target(&self, node: u64, property: Property) -> Option<Value> {
        self.slots.get(&(node, property)).map(|s| s.target)
    }

    /// Whether nothing is running.
    pub fn quiescent(&self) -> bool {
        self.running.is_empty() && self.animating.is_empty() && !self.clock_pending()
    }

    /// Whether anything moving changes where or how big something is —
    /// `translate`, `scale`, `rotate`, `height`, layout, SVG geometry —
    /// which a panel's full rate keeps from juddering (LLP 1061 D4). A fade
    /// or a colour change reads the same at 60 Hz, so a slow breathing
    /// opacity need not hold a 120 Hz display at 120 Hz.
    pub fn spatial(&self) -> bool {
        let spatial =
            |p: Property| !p.is_color() && !matches!(p, Property::Opacity | Property::BoxShadow);
        self.running.iter().any(|&(_, p)| spatial(p))
            || self
                .animating
                .iter()
                .flat_map(|node| &self.animations[node])
                .filter(|p| {
                    p.hold.is_none() && p.local(self.sample_time()) <= p.animation.end_time()
                })
                .any(|p| p.animation.keyframes.properties().into_iter().any(spatial))
    }

    /// The clock time at which the last running or played transition or
    /// finite animation ends, or `None` when none is. An agent advances here
    /// instead of waiting; an infinite animation never settles (LLP 1055 D10).
    pub fn settle_time(&self) -> Option<f64> {
        let now = self.sample_time();
        let end = |key: &(u64, Property)| self.slots.get(key)?.running().map(|c| c.end_at(now));
        self.running
            .iter()
            .map(|key| end(key).expect("indexed curve"))
            .chain(self.played.iter().filter_map(end))
            .chain(self.animations_settle_time())
            .fold(None, |acc, t| Some(acc.map_or(t, |a: f64| a.max(t))))
    }
}

/// What an animation samples over when the property has no value of its
/// own: its numeric initial value, or for a colour with none (paint `none`)
/// transparent, so keyframes that give both ends still play.
fn base(property: Property) -> Option<Value> {
    property
        .identity()
        .or_else(|| property.is_color().then_some(Value::ZERO))
}

fn validate_value(property: Property, value: Value) -> Result<(), EngineError> {
    if !value.is_finite() {
        return Err(EngineError::NonFinite);
    }
    if !value.fits(property) {
        return Err(EngineError::InvalidValueShape);
    }
    Ok(())
}

fn presentation(property: Property, value: Value) -> Value {
    if property == Property::Rotate {
        crate::rotation::presented(value)
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Easing, TimingFunction, Transition, TransitionProperty};

    #[test]
    fn the_clock_index_contains_curves_only_and_retires_them() {
        let mut engine = Engine::new();
        let change = |node, value| Change {
            node,
            property: Property::Opacity,
            value: Value::scalar(value),
            velocity: None,
        };
        for node in 0..4096 {
            engine.observe(change(node, 1.0)).unwrap();
        }
        engine.frame();
        // advance and settle_time iterate this index, never the idle slots.
        assert!(engine.running.is_empty());
        engine.advance(1.0).unwrap();
        assert!(engine.frame().is_empty());
        assert_eq!(engine.slots.len(), 4096);
        assert_eq!(engine.settle_time(), None);
        // A settled slot is its target alone, and one settled at its
        // identity is a bit.
        assert!(engine.slots.entries().all(|slot| slot.live.is_none()));
        assert_eq!(engine.slots.entry_count(), 0);
        // Observing the same values again leaves them bits.
        for node in 0..4096 {
            engine.observe(change(node, 1.0)).unwrap();
        }
        assert_eq!(engine.slots.entry_count(), 0);
        assert_eq!(std::mem::size_of::<Slot>(), 48);

        engine
            .set_transitions(
                7,
                Transitions(vec![Transition::new(
                    TransitionProperty::All,
                    1.0,
                    TimingFunction::Easing(Easing::Linear),
                )]),
            )
            .unwrap();
        engine.observe(change(7, 0.0)).unwrap();
        assert_eq!(engine.running.len(), 1);
        engine.advance(1.5).unwrap();
        assert_eq!(engine.value(7, Property::Opacity), Some(Value::scalar(0.5)));
        let held = engine
            .begin_hold(7, Property::Opacity, 1.5, None)
            .unwrap()
            .unwrap();
        assert!(engine.running.is_empty());
        engine.end_hold(held.token, 1.5, HoldEnd::Cancel).unwrap();
        assert_eq!(engine.running.len(), 1);
        engine.advance(engine.settle_time().unwrap()).unwrap();
        assert!(engine.running.is_empty());
        assert!(engine.slots[&(7, Property::Opacity)].live.is_none());
        engine.observe(change(7, 1.0)).unwrap();
        assert_eq!(engine.running.len(), 1);
        engine.remove_property(7, Property::Opacity);
        assert!(engine.running.is_empty());
    }

    #[test]
    fn picture_hold_presents_transition_targets_without_moving_the_clock() {
        let mut engine = Engine::new();
        let light = Value::four(28.0, 28.0, 30.0, 255.0);
        let dark = Value::four(242.0, 242.0, 247.0, 255.0);
        engine
            .set_transitions(
                1,
                Transitions(vec![Transition::new(
                    TransitionProperty::Property(Property::Color),
                    0.2,
                    TimingFunction::Easing(Easing::Linear),
                )]),
            )
            .unwrap();
        engine
            .observe(Change {
                node: 1,
                property: Property::Color,
                value: light,
                velocity: None,
            })
            .unwrap();
        engine.frame();
        engine
            .observe(Change {
                node: 1,
                property: Property::Color,
                value: dark,
                velocity: None,
            })
            .unwrap();
        engine.frame();
        assert_eq!(engine.value(1, Property::Color), Some(light));
        assert_eq!(engine.sampled_value(1, Property::Color), Some(light));

        assert!(engine.set_picture_hold(true));
        assert_eq!(engine.now(), 0.0);
        // `value()` stays on the real clock sample for timeline and height bookkeeping,
        // while rendering (`sampled_value()` and `frame()`) presents the target.
        assert_eq!(engine.value(1, Property::Color), Some(light));
        assert_eq!(engine.sampled_value(1, Property::Color), Some(dark));
        assert_eq!(
            engine.frame(),
            vec![Presentation {
                node: 1,
                property: Property::Color,
                value: dark,
            }]
        );

        assert!(engine.set_picture_hold(false));
        assert_eq!(engine.now(), 0.0);
        assert_eq!(engine.value(1, Property::Color), Some(light));
        assert_eq!(
            engine.frame(),
            vec![Presentation {
                node: 1,
                property: Property::Color,
                value: light,
            }]
        );
        // Restoring the original target cancels cleanly with no reverse curve.
        engine
            .observe(Change {
                node: 1,
                property: Property::Color,
                value: light,
                velocity: None,
            })
            .unwrap();
        assert!(engine.quiescent());
    }

    #[test]
    fn picture_hold_suppresses_played_transitions_and_keeps_height_out() {
        let mut engine = Engine::new();
        let trans = Transitions(vec![Transition {
            property: TransitionProperty::All,
            duration: 0.4,
            timing: TimingFunction::Easing(Easing::Linear),
            delay: 0.0,
        }]);
        engine.set_transitions(1, trans.clone()).unwrap();
        engine
            .observe(Change {
                node: 1,
                property: Property::Opacity,
                value: Value::scalar(1.0),
                velocity: None,
            })
            .unwrap();
        engine
            .observe(Change {
                node: 1,
                property: Property::Height,
                value: Value::scalar(40.0),
                velocity: None,
            })
            .unwrap();
        engine.frame();
        engine
            .observe(Change {
                node: 1,
                property: Property::Opacity,
                value: Value::scalar(0.2),
                velocity: None,
            })
            .unwrap();
        engine
            .observe(Change {
                node: 1,
                property: Property::Height,
                value: Value::scalar(120.0),
                velocity: None,
            })
            .unwrap();
        assert!(engine.play_transition(1, Property::Opacity).is_some());
        assert!(engine.is_played(1, Property::Opacity));
        engine.frame();

        assert!(engine.set_picture_hold(true));
        assert!(!engine.is_played(1, Property::Opacity));
        assert_eq!(engine.value(1, Property::Height), Some(Value::scalar(40.0)));
        assert_eq!(
            engine.sampled_value(1, Property::Height),
            Some(Value::scalar(40.0))
        );
        let held_frame = engine.frame();
        assert!(held_frame.iter().all(|p| p.property != Property::Height));
        assert!(held_frame
            .iter()
            .any(|p| p.property == Property::Opacity && p.value == Value::scalar(0.2)));

        assert!(engine.set_picture_hold(false));
        assert!(engine.is_played(1, Property::Opacity));
        assert_eq!(engine.value(1, Property::Height), Some(Value::scalar(40.0)));
    }
}
