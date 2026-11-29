//! What a finger and predictive Back do to the stage.
//!
//! **A sheet's drag.** A press on the scrim dismisses the sheet unless its
//! route says `closedby="none"`. A contact on the sheet where nothing under
//! it scrolls up and down (its handle, a header, a form's rows) presses
//! what it is on until it has moved Android's 8-point slop vertically;
//! past that the sheet follows the finger, what it pressed is let go, and
//! on release it settles on the detent its speed carries it to, or leaves
//! the window down, which is the route's Back. Where a scroller is under
//! the finger, a sheet with several detents takes upward drags below its
//! tallest and downward drags at a non-refreshing list's start. At its
//! tallest, Android passes the rest of the same drag to the list. Reversing
//! scrolls the list to its start before lowering the sheet. The reader cancels the
//! contact, and the drag with it, where a module view under the finger
//! asked to keep its touch (`Under::sheet` in `scrollers.rs`).
//!
//! **Predictive Back** (Android 14 and later, `OnBackAnimationCallback`):
//! the shell passes the gesture's start, progress and cancel. A sheet that
//! Back would close shrinks toward 90 % about its foot; a route Back would
//! pop shrinks to 90 % and shifts toward the edge the swipe came from, by a
//! twentieth of the width less 8, with its corners rounding, the route it
//! returns to drawn beneath. A cancel puts it back; the commit is Back
//! itself, whose pop starts from where the preview left the route. Nothing
//! commits before the gesture does. A route whose exit is declared, pushed
//! or full screen, previews that exit instead (`authored.rs`); one zoomed
//! from a source runs its container's return (`zoom.rs`). One whose pop
//! flies names stays in place while the gesture seeks them (LLP 1013.004 D4).
use super::*;
use exact_motion::{gesture, Transition, Value, VelocityTracker};

/// A slop of Android's (`ViewConfiguration`'s touch slop, 8 dp).
const SLOP: f32 = 8.0;
/// A release this fast, points a second, goes on to the next detent.
const FLING: f32 = 500.0;
/// How long a cancelled preview takes to come back.
const RETURN_MS: f64 = 150.0;
/// About how long Compose's default bounds spring (stiffness 400, critically
/// damped) takes to land, ms.
const SEEK_MS: f64 = 450.0;

/// The bounds spring's value `ms` into it.
fn spring_at(ms: f64) -> f32 {
    let w = 20.0 * ms / 1000.0;
    (1.0 - (1.0 + w) * (-w).exp()) as f32
}

#[derive(Debug)]
pub(in crate::presenter) enum Gesture {
    /// A contact on a sheet's scrim.
    Scrim { modal: NodeKey, contact: Contact },
    /// A contact on a target in the sheet's projected top app bar (LLP 1156.008.001 B5).
    Bar {
        index: usize,
        what: super::bars::What,
        cancelled: bool,
        contact: Contact,
    },
    /// A contact on a sheet that moves it once past the slop.
    Drag {
        modal: NodeKey,
        finger: (f32, f32),
        start: f32,
        top: f32,
        sampled_ms: f64,
        velocity: VelocityTracker,
        moving: bool,
        directions: (bool, bool),
        /// Whether a list under the finger shares the drag with the sheet
        /// (`Under::nested_sheet`), which then moves as Android's nested
        /// scrolling moves it: by what lies past the list's slop.
        nested: bool,
        contact: Contact,
    },
}

/// Where a contact the stage holds is and when it was last heard, as a
/// driver reads a contact (`agent/contact.rs`).
#[derive(Debug, Clone, Copy)]
pub(in crate::presenter) struct Contact {
    pub(in crate::presenter) at: (f32, f32),
    pub(in crate::presenter) event_ms: f64,
    pub(in crate::presenter) delivered_ms: f64,
}

impl Gesture {
    fn contact(&mut self) -> &mut Contact {
        match self {
            Gesture::Scrim { contact, .. }
            | Gesture::Bar { contact, .. }
            | Gesture::Drag { contact, .. } => contact,
        }
    }
}

/// What a predictive Back previews.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Sheet(NodeKey),
    /// A pop: the route that leaves, the one beneath it, and the sheet
    /// both are in.
    Page {
        outgoing: NodeKey,
        incoming: NodeKey,
        sheet: Option<NodeKey>,
    },
}

#[derive(Debug, Clone, Copy)]
pub(in crate::presenter) struct Preview {
    target: Target,
    progress: f32,
    /// The edge the swipe started from: 0 the left, 1 the right.
    edge: i32,
    /// Going back to rest, once cancelled.
    release: Option<Glide>,
    /// The container a zoomed route returns into: the preview runs its
    /// return, as Compose seeks a shared transition.
    pub(super) container: Option<zoom::Container>,
    /// The pop flies names: the gesture seeks them and the route keeps
    /// its place, as Compose's NavHost seeks its shared transition.
    flies: bool,
}

impl Preview {
    /// Its progress now, 0 to 1, a cancelled one on its way back.
    pub(super) fn shown(&self, now: f64) -> f32 {
        self.release
            .map_or(self.progress, |g| g.at(now))
            .clamp(0.0, 1.0)
    }

    /// Whether frames are owed: until a cancelled preview is back at rest
    /// and the stage has let it go (`sync_stage`).
    pub(super) fn moving(&self) -> bool {
        self.release.is_some()
    }

    /// A cancelled preview back at rest.
    pub(super) fn returned(&self, now: f64) -> bool {
        self.release.is_some_and(|g| !g.moving(now))
    }

    pub(super) fn ends(&self) -> Option<f64> {
        self.release.and_then(|g| g.ends())
    }

    /// Whether the routes it previews are still where it found them.
    pub(super) fn live(&self, keys: &[NodeKey]) -> bool {
        match self.target {
            Target::Sheet(modal) => keys.contains(&modal),
            Target::Page { outgoing, .. } => keys.last() == Some(&outgoing),
        }
    }

    /// How far a sheet is shrunk.
    pub(super) fn sheet_scale(&self, modal: NodeKey) -> f32 {
        match self.target {
            Target::Sheet(m) if m == modal => 1.0 - 0.1 * self.progress,
            _ => 1.0,
        }
    }

    /// The pair a pop's preview draws.
    pub(super) fn pair(&self) -> Option<(NodeKey, NodeKey)> {
        match self.target {
            Target::Page {
                outgoing, incoming, ..
            } => Some((outgoing, incoming)),
            Target::Sheet(_) => None,
        }
    }

    pub(super) fn page_pair(&self) -> Option<(NodeKey, NodeKey)> {
        match self.target {
            Target::Page { sheet: None, .. } => self.pair(),
            _ => None,
        }
    }

    pub(super) fn inner_pair(&self, modal: NodeKey) -> Option<(NodeKey, NodeKey)> {
        match self.target {
            Target::Page { sheet: Some(s), .. } if s == modal => self.pair(),
            _ => None,
        }
    }

    /// The leaving route's pose at the preview's progress, in a box
    /// `width` by `height`.
    pub(super) fn page_pose(&self, now: f64, width: f32, height: f32) -> Pose {
        self.pose_at(self.shown(now), width, height)
    }

    /// Back to rest from where the gesture left it. A container plays its
    /// entrance back from there, its emphasized path starting gently, as
    /// Compose seeks a cancelled transition back on its own curve; a page
    /// returns briskly.
    fn go_back(&mut self, now: f64, still: bool) {
        let (ms, curve) = match self.container {
            Some(_) => (zoom::ENTER, Curve::Standard),
            None => (RETURN_MS, Curve::Decelerate),
        };
        let ms = if still { 0.0 } else { ms };
        self.release = Some(Glide::new(self.progress, 0.0, now, ms, curve));
        self.progress = 0.0;
    }

    /// The curve a cancelled preview's flights go back on: a container's
    /// own return, so the names stay in the box (LLP 1013.004 D4).
    fn release_curve(&self) -> Transition {
        match (self.container, self.release) {
            (Some(_), Some(g)) => zoom::returning(g.from),
            _ => flights::bounds_spring(),
        }
    }

    fn pose_at(&self, p: f32, width: f32, height: f32) -> Pose {
        if let Some(container) = self.container {
            return container.pose(false, zoom::emphasized(p), None);
        }
        if self.flies {
            return Pose::REST;
        }
        let way = if self.edge == 1 { -1.0 } else { 1.0 };
        Pose {
            dx: way * p * (width / 20.0 - 8.0).max(0.0),
            dy: 0.0,
            scale: 1.0 - 0.1 * p,
            scale_axes: (1.0, 1.0),
            rotate: 0.0,
            origin: (width / 2.0, height / 2.0),
            opacity: 1.0,
            radius: 28.0 * p,
            height: None,
        }
    }

    /// How far it had gone when Back committed, where it previews `key`'s
    /// pop.
    pub(super) fn progress_for(&self, key: NodeKey) -> Option<f32> {
        match self.target {
            Target::Page { outgoing, .. } if outgoing == key => Some(self.progress),
            _ => None,
        }
    }

    /// Where it left `key`, the route that leaves, when Back committed, in
    /// a box `size` large.
    pub(super) fn pose_for(&self, key: NodeKey, size: (f32, f32)) -> Option<Pose> {
        match self.target {
            Target::Page { outgoing, .. } if outgoing == key => {
                Some(self.pose_at(self.progress, size.0, size.1))
            }
            _ => None,
        }
    }
}

impl<D: DataSource> Presenter<D> {
    /// Whether a predictive Back gesture previews a pop or a sheet's close
    /// now (not yet cancelled or committed).
    pub(in crate::presenter) fn back_previewing(&self) -> bool {
        (self.stage.preview.as_ref()).is_some_and(|p| p.release.is_none())
    }

    /// The top sheet, with its frame now.
    fn grab_sheet(&self) -> Option<(&Sheet, f32)> {
        let sheet = self
            .front_sheets()
            .last()
            .filter(|_| self.stage_presents())?;
        Some((sheet, self.sheet_top_now(sheet)))
    }

    /// Which finger directions move the sheet rather than its nested list:
    /// upward below the tallest detent, downward at a non-refreshing list's start.
    pub(in crate::presenter) fn sheet_drag_directions(&self, chain: &[Scroller]) -> (bool, bool) {
        let Some(sheet) = self.front_sheets().last() else {
            return (false, false);
        };
        let vertical = || chain.iter().filter(|s| s.axes.1);
        if vertical().next().is_none() {
            return (true, true);
        }
        if sheet.heights.len() < 2 || vertical().all(|s| s.max.1 <= 0.) {
            return (false, false);
        }
        let highest = self.viewport.1 - sheet.heights[sheet.heights.len() - 1];
        (
            self.sheet_top_now(sheet) > highest + 0.5,
            vertical().all(|s| {
                s.offset.1 <= 0.
                    && !self
                        .host
                        .runner()
                        .handlers_of(s.id)
                        .contains(&EventKind::Refresh)
            }),
        )
    }

    pub(in crate::presenter) fn nested_sheet_bounds(&self) -> Option<(NodeKey, [f32; 3])> {
        let sheet = self.front_sheets().last()?;
        if sheet.heights.len() < 2 {
            return None;
        }
        let h = self.viewport.1;
        let node = self.host.kernel().node_by_key(sheet.modal)?;
        let lowest = if node.props.str(PropId::Closedby) == Some("none") {
            h - sheet.heights.first()?
        } else {
            h
        };
        Some((
            sheet.modal,
            [self.sheet_top_now(sheet), h - sheet.heights.last()?, lowest],
        ))
    }

    /// A native nested drag moves only the sheet hit on down, even if its route is replaced.
    pub fn reader_sheet_drag(&mut self, modal: NodeKey, top: f32, release: Option<f32>, now: f64) {
        let Some((front, [_, highest, lowest])) = self.nested_sheet_bounds() else {
            return;
        };
        if modal != front || !top.is_finite() {
            return;
        }
        let top = top.clamp(highest, lowest);
        if let Some(velocity) = release {
            self.settle_sheet(modal, top, velocity, now);
        } else if let Some(sheet) = self.stage.sheets.iter_mut().find(|s| s.modal == modal) {
            sheet.top = Glide::still(top);
            sheet.reader_dragging = true;
            self.dirty = true;
        }
    }

    /// A contact down: one on a scrim is the stage's; one on a sheet may
    /// become its drag.
    pub(in crate::presenter) fn stage_down(
        &mut self,
        x: f32,
        y: f32,
        now: f64,
        event: f64,
    ) -> bool {
        let Some((sheet, top)) = self.grab_sheet() else {
            return false;
        };
        let modal = sheet.modal;
        let handle = y < top + sheet.handle;
        let (left, width) = self.sheet_span();
        let contact = Contact {
            at: (x, y),
            event_ms: event,
            delivered_ms: now,
        };
        if y < top || x < left || x >= left + width {
            self.stage.gesture = Some(Gesture::Scrim { modal, contact });
            return true;
        }
        if let Some((index, what, point)) = self.sheet_bar_target_at(x, y) {
            self.sheet_bar_ripple(Some((index, point)), now);
            self.stage.gesture = Some(Gesture::Bar {
                index,
                what,
                cancelled: false,
                contact,
            });
            return true;
        }
        let under = self.scrollers_at(x, y);
        let nested = !handle && under.nested_sheet.is_some();
        let directions = if handle || (under.chain.is_empty() && !under.claims.1) {
            (true, true)
        } else {
            under.sheet_directions
        };
        self.stage.gesture = (directions.0 || directions.1).then(|| {
            let mut velocity = VelocityTracker::new();
            velocity.push(event / 1000., Value::scalar(y.into()));
            Gesture::Drag {
                modal,
                finger: (x, y),
                start: top,
                top,
                sampled_ms: event,
                velocity,
                moving: false,
                directions,
                nested,
                contact,
            }
        });
        false
    }

    /// The contact the stage holds where no other is down (a press on a
    /// scrim, a sheet's drag past the slop): where it is and when it was
    /// last heard.
    pub(in crate::presenter) fn stage_contact(&self) -> Option<Contact> {
        match self.stage.gesture.as_ref()? {
            Gesture::Scrim { contact, .. }
            | Gesture::Bar { contact, .. }
            | Gesture::Drag { contact, .. } => Some(*contact),
        }
    }

    pub(in crate::presenter) fn clear_pending_sheet_drag(&mut self) {
        self.stage
            .gesture
            .take_if(|g| matches!(g, Gesture::Drag { moving: false, .. }));
    }

    /// Whether a contact down may yet drag a sheet.
    pub(in crate::presenter) fn stage_drag_pending(&self) -> bool {
        matches!(self.stage.gesture, Some(Gesture::Drag { .. }))
    }

    /// A driver held the contact still for `ms`.
    pub(in crate::presenter) fn stage_delay_contact(&mut self, ms: f64) {
        if let Some(gesture) = &mut self.stage.gesture {
            gesture.contact().event_ms += ms;
        }
    }

    pub(in crate::presenter) fn stage_move(
        &mut self,
        x: f32,
        y: f32,
        now: f64,
        event: f64,
    ) -> bool {
        if let Some(gesture) = &mut self.stage.gesture {
            if let Gesture::Drag {
                sampled_ms,
                velocity,
                ..
            } = gesture
            {
                velocity.push(event / 1000., Value::scalar(y.into()));
                *sampled_ms = event;
            }
            *gesture.contact() = Contact {
                at: (x, y),
                event_ms: event,
                delivered_ms: now,
            };
        }
        let h = self.viewport.1;
        let Some(highest) =
            (self.front_sheets().last()).map(|s| h - s.heights[s.heights.len() - 1])
        else {
            return false;
        };
        match self.stage.gesture {
            Some(Gesture::Scrim { .. }) => return true,
            Some(Gesture::Bar {
                index, cancelled, ..
            }) => {
                if !cancelled && self.sheet_bar_target_at(x, y).map(|a| a.0) != Some(index) {
                    self.sheet_bar_ripple(None, now);
                    if let Some(Gesture::Bar { cancelled, .. }) = &mut self.stage.gesture {
                        *cancelled = true;
                    }
                }
                return true;
            }
            Some(Gesture::Drag {
                finger,
                moving: false,
                directions,
                ..
            }) => {
                let dx = (x - finger.0).abs();
                let dy = (y - finger.1).abs();
                if dx.max(dy) <= SLOP {
                    return false;
                }
                if dx > dy
                    || !(if y < finger.1 {
                        directions.0
                    } else {
                        directions.1
                    })
                {
                    self.stage.gesture = None;
                    return false;
                }
                // Past the slop the drag is the sheet's: what the contact
                // pressed is let go. Dragged directly, the sheet moves from
                // the event that crossed the slop, as Material's
                // `ViewDragHelper` captures its view there and moves it
                // from that event's position: the crossing moves nothing.
                // A list sharing the drag hands the sheet what lies past
                // its slop, as `RecyclerView` scrolls by the distance less
                // the slop.
                let gesture = self.stage.gesture.take();
                let _ = self.pointer_cancel(now);
                self.stage.gesture = gesture;
                if let Some(Gesture::Drag {
                    moving,
                    finger,
                    nested,
                    ..
                }) = &mut self.stage.gesture
                {
                    *moving = true;
                    finger.1 = match nested {
                        true => finger.1 + SLOP.copysign(y - finger.1),
                        false => y,
                    };
                }
            }
            Some(Gesture::Drag { .. }) => {}
            None => return false,
        }
        if let Some(Gesture::Drag {
            finger, start, top, ..
        }) = &mut self.stage.gesture
        {
            *top = (*start + y - finger.1).clamp(highest, h);
            self.dirty = true;
        }
        true
    }

    /// A contact up: a press on the scrim dismisses; a drag settles on the
    /// detent its speed carries it to, or out of the window.
    pub(in crate::presenter) fn stage_up(&mut self, x: f32, y: f32, now: f64, event: f64) -> bool {
        if let Some(Gesture::Drag {
            moving: true,
            sampled_ms,
            velocity,
            contact,
            ..
        }) = &mut self.stage.gesture
        {
            let moved = (x, y) != contact.at;
            let elapsed = (event - *sampled_ms) / 1000.;
            if gesture::lift_samples(moved, elapsed) {
                if elapsed > gesture::LIFT_STILL {
                    velocity.reset();
                }
                self.stage_move(x, y, now, event);
            }
        }
        let Some(gesture) = self.stage.gesture.take() else {
            return false;
        };
        match gesture {
            Gesture::Bar {
                index,
                what,
                cancelled,
                ..
            } => {
                self.sheet_bar_ripple(None, now);
                if !cancelled && self.sheet_bar_target_at(x, y).map(|a| a.0) == Some(index) {
                    self.bar_choose(what, now);
                }
                true
            }
            Gesture::Scrim { modal, .. } => {
                let closes = (self.host.kernel().node_by_key(modal))
                    .is_some_and(|n| n.props.str(PropId::Closedby) != Some("none"));
                let outside = self.grab_sheet().is_some_and(|(_, top)| {
                    let (left, width) = self.sheet_span();
                    y < top || x < left || x >= left + width
                });
                if closes && outside {
                    self.dismiss_sheet(modal, now);
                }
                true
            }
            Gesture::Drag { moving: false, .. } => false,
            Gesture::Drag {
                modal,
                top,
                velocity,
                sampled_ms,
                ..
            } => {
                self.settle_sheet(
                    modal,
                    top,
                    velocity.estimate(sampled_ms / 1000.).x as f32,
                    now,
                );
                true
            }
        }
    }

    /// A down lets go of any contact before it, but keeps the drag
    /// `stage_down` began for this one.
    pub(in crate::presenter) fn cancel_before_down(&mut self, now: f64) -> Result<(), String> {
        let gesture = self.stage.gesture.take();
        let result = self.pointer_cancel(now);
        self.stage.gesture = gesture;
        result
    }

    pub(in crate::presenter) fn stage_cancel(&mut self, now: f64) {
        // A drag still inside the slop is dropped like a scrim press: left,
        // a later move without a contact would start it.
        match self.stage.gesture.take() {
            Some(Gesture::Bar { .. }) => self.sheet_bar_ripple(None, now),
            Some(Gesture::Drag {
                modal,
                top,
                moving: true,
                ..
            }) => self.settle_sheet(modal, top, 0.0, now),
            _ => {}
        }
    }

    /// A sheet let go at `top` moving at `velocity`: it rests on a detent,
    /// or, past its lowest toward the window's edge, goes Back.
    fn settle_sheet(&mut self, modal: NodeKey, top: f32, velocity: f32, now: f64) {
        let h = self.viewport.1;
        let still = self.motion_off();
        let closes = (self.host.kernel().node_by_key(modal))
            .is_some_and(|n| n.props.str(PropId::Closedby) != Some("none"));
        let Some(sheet) = self.stage.sheets.iter_mut().find(|s| s.modal == modal) else {
            return;
        };
        sheet.reader_dragging = false;
        let mut rests: Vec<f32> = sheet.heights.iter().map(|d| h - d).collect();
        if closes {
            rests.push(h);
        }
        rests.sort_by(f32::total_cmp);
        let nearest = || {
            (rests.iter().copied())
                .min_by(|a, b| (a - top).abs().total_cmp(&(b - top).abs()))
                .unwrap_or(h)
        };
        let target = if velocity > FLING {
            rests
                .iter()
                .copied()
                .find(|r| *r > top + 1.0)
                .unwrap_or_else(nearest)
        } else if velocity < -FLING {
            (rests.iter().rev().copied())
                .find(|r| *r < top - 1.0)
                .unwrap_or(rests[0])
        } else {
            nearest()
        };
        if closes && target >= h - 0.5 {
            sheet.top = Glide::still(top);
            self.dismiss_sheet(modal, now);
            return;
        }
        let ms = if still { 0.0 } else { SETTLE_MS };
        sheet.top = Glide::new(top, target, now, ms, Curve::Decelerate);
        if let Some(i) = sheet
            .heights
            .iter()
            .position(|d| (h - d - target).abs() < 0.5)
        {
            sheet.at = i;
        }
        self.dirty = true;
    }

    /// Whether a finger moves the stage: a sheet dragged past the slop, or
    /// Back's preview. Each move changes what a paint shows, so the frames
    /// after it paint rather than move the last paint (`Presenter::still`).
    #[cfg(any(target_os = "android", test))]
    pub(in crate::presenter) fn stage_follows_finger(&self) -> bool {
        matches!(self.stage.gesture, Some(Gesture::Drag { moving: true, .. }))
            || self.stage.preview.is_some()
            || self
                .front_sheets()
                .last()
                .is_some_and(|s| s.reader_dragging)
    }

    /// The person dismissed the sheet `modal` opened (a press on its scrim,
    /// a drag out of the window): it closes whole, with what was pushed
    /// inside it, as a sheet swiped down on iOS does. A root that hears
    /// `navigate` is sent to the location beneath the sheet; else Back goes
    /// once for each route the sheet holds, each in Back's order (D6).
    fn dismiss_sheet(&mut self, modal: NodeKey, now: f64) {
        let kernel = self.host.kernel();
        let visit = (kernel.node_by_key(modal))
            .and_then(|n| n.props.str(PropId::NavigationKey)?.parse::<u64>().ok());
        let routes = (self.stage.seen.iter())
            .skip_while(|key| **key != modal)
            .count();
        let root = self.navigation_root();
        let hears = root.is_some_and(|r| {
            (self.host.runner().handlers_of(r)).contains(&exact_plan::EventKind::Navigate)
        });
        let beneath = visit.and_then(|v| self.host.runner().location_beneath(v));
        if let (true, Some(root), Some(location)) = (routes > 1 && hears, root, beneath) {
            // A Back by the root's `navigate` starts no work of the person's (LLP 1123 D6)
            let error = self.not_the_persons(|p| {
                (p.host)
                    .dispatch_at(root, Event::Navigate(location), now)
                    .or(p.after_commit())
            });
            if let Some(error) = error {
                self.host.log(error);
            }
            return;
        }
        for _ in 0..routes.max(1) {
            if !self.stage.seen.contains(&modal) || !self.system_back(now) {
                break;
            }
        }
    }

    /// Whether a contact on the stage claims up-and-down drags at a point
    /// (`scrollers.rs`): `None` where the stage has nothing there; else the
    /// claims, and whether the scrollers under the point are the sheet's
    /// own (a scrim has none).
    pub(in crate::presenter) fn stage_claims(&self, x: f32, y: f32) -> Option<bool> {
        let (_, top) = self.grab_sheet()?;
        let (left, width) = self.sheet_span();
        Some(y >= top && x >= left && x < left + width)
    }

    /// Predictive Back (`OnBackAnimationCallback`): `phase` 0 the gesture
    /// started, 1 it moved, 2 it was cancelled; `progress` 0 to 1 as the
    /// system eases it; `edge` 0 from the left, 1 from the right. Whether
    /// the stage previews it: a sheet Back would close, or a route Back
    /// would pop. The commit is [`Presenter::system_back`].
    pub fn back_progress(&mut self, phase: i32, progress: f32, edge: i32, now_ms: f64) -> bool {
        let progress = progress.clamp(0.0, 1.0);
        match phase {
            0 => {
                let target = self.preview_target().filter(|_| self.back_previewable());
                let container = match target {
                    Some(Target::Page {
                        outgoing,
                        incoming,
                        sheet: None,
                    }) => (self.host.kernel().node_by_key(incoming))
                        .and_then(|n| self.return_container(outgoing, n.id)),
                    _ => None,
                };
                let flies = self.host.flights.enabled
                    && matches!(target, Some(Target::Page { outgoing, .. })
                    if self.stage.pops.1 == Some(outgoing)
                        && (self.stage.pops.2.iter()).any(|(from, _)| {
                            (self.host.flights.recorded)
                                .contains(&exact_kernel::motion::motion_node(*from))
                        }));
                self.stage.preview = target.map(|target| Preview {
                    target,
                    progress,
                    edge,
                    release: None,
                    container,
                    flies,
                });
            }
            1 => {
                if let Some(p) = &mut self.stage.preview {
                    p.progress = progress;
                    p.release = None;
                }
            }
            _ => {
                let still = self.motion_off();
                if let Some(p) = &mut self.stage.preview {
                    p.go_back(now_ms, still);
                }
            }
        }
        self.dirty = true;
        if self
            .stage
            .preview
            .as_ref()
            .is_some_and(|p| p.release.is_some_and(|g| !g.moving(now_ms)))
        {
            self.stage.preview = None;
        }
        // The names the pop would fly follow the gesture (LLP 1013.004 D4).
        let seeks = (self.stage.preview.as_ref())
            .filter(|p| p.release.is_none())
            .and_then(Preview::pair);
        match seeks {
            Some((outgoing, _)) if self.stage.pops.1 == Some(outgoing) => {
                let pairs = self.stage.pops.2.clone();
                let progress = match self.stage.preview.and_then(|p| p.container) {
                    Some(_) => zoom::emphasized(progress),
                    None => spring_at(self.play_ms(progress, 0.0)),
                };
                self.host.seek_flights(&pairs, progress);
            }
            _ => {
                let curve = (self.stage.preview.as_ref())
                    .map_or_else(flights::bounds_spring, Preview::release_curve);
                self.host.release_flights(&curve, false)
            }
        }
        self.stage.preview.is_some()
    }

    /// Back went while a preview showed: where it did not take the route
    /// away (a handler kept it), the preview goes back to rest.
    pub(in crate::presenter) fn stage_back_done(&mut self, now: f64) {
        let still = self.motion_off();
        if let Some(p) = self.stage.preview.as_mut().filter(|p| p.release.is_none()) {
            p.go_back(now, still);
            self.dirty = true;
            let curve = p.release_curve();
            self.host.release_flights(&curve, false);
        }
    }

    /// Where predictive Back's `progress` seeks a pop, ms into it: by play
    /// time, as Compose seeks a transition (`SeekableTransitionState`), which
    /// lasts as long as its longest part, an exit `exit_ms` long or the
    /// bounds spring of the names it flies.
    pub(super) fn play_ms(&self, progress: f32, exit_ms: f64) -> f64 {
        let flies = self.host.flights.enabled && !self.stage.pops.2.is_empty();
        f64::from(progress) * if flies { exit_ms.max(SEEK_MS) } else { exit_ms }
    }

    /// What Back would close or pop now, where the stage can preview it:
    /// the top route, a sheet or one pushed, when Back goes to the route
    /// (`back_previewable`); nothing while routes cross.
    fn preview_target(&self) -> Option<Target> {
        if !self.stage_presents() || self.motion_off() || self.stage.shift.is_some() {
            return None;
        }
        let kernel = self.host.kernel();
        let stack = self.host.shown_stack()?;
        let keys: Vec<NodeKey> = (stack.iter())
            .filter_map(|id| kernel.node(*id).map(|n| n.key))
            .collect();
        let kinds: Vec<Presented> = (stack.iter())
            .map(|id| {
                kernel
                    .node(*id)
                    .map_or(Presented::Pushed, |n| Presented::of(&n))
            })
            .collect();
        let top = keys.len().checked_sub(1)?;
        match kinds[top] {
            Presented::Sheet => Some(Target::Sheet(keys[top])),
            Presented::Pushed if top > 0 => {
                let sheet = sheet_of(&kinds, top);
                Some(Target::Page {
                    outgoing: keys[top],
                    incoming: keys[top - 1],
                    sheet: sheet.map(|i| keys[i]),
                })
            }
            // A full-screen route over a page, with an exit or a zoom.
            Presented::Over | Presented::Full
                if top > 0
                    && sheet_of(&kinds, top - 1).is_none()
                    && ((self.stage.top.as_ref())
                        .is_some_and(|t| t.key == keys[top] && t.exit.is_some())
                        || self.stage.zooms.iter().any(|z| z.route == keys[top])) =>
            {
                Some(Target::Page {
                    outgoing: keys[top],
                    incoming: keys[top - 1],
                    sheet: None,
                })
            }
            _ => None,
        }
    }
}
