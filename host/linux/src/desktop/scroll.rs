//! The platform owns live offsets. Only a listener or a list window needs a report.
use super::*;
pub(super) use crate::snap::{stops, Stops};
#[cfg(all(test, feature = "context-menus"))]
#[path = "scroll/action_tests.rs"]
mod action_tests;
#[cfg(all(test, feature = "context-menus"))]
#[path = "scroll/fixed_tests.rs"]
mod fixed_tests;
#[cfg(all(test, feature = "context-menus"))]
#[path = "scroll/keyed_tests.rs"]
pub(super) mod keyed_tests;
#[cfg(all(test, feature = "context-menus"))]
mod point_tests;
#[cfg(all(test, feature = "context-menus"))]
#[path = "scroll/strip_tests.rs"]
mod strip_tests;
pub(super) mod surface;
use crate::host::reveal::{Align, Edge, RowAim};
use exact_engine_api::ScrollPosition;
use gtk4::{Adjustment, Overlay, ScrolledWindow, Viewport};

// The ground can be as wide as an overflowing image. Feeding its
// allocation back into layout prevents the next page from shrinking.
// Also sync root scroll-to-focus with GTK's live adjustment bounds so fitting
// pages skip the 200 ms no-op animation while growing pages and shrinking
// windows reveal focus.
pub(super) fn watch_size(
    port: &ScrolledWindow,
    notify: impl Fn(i32, i32) + 'static,
) -> Rc<dyn Fn()> {
    let vp = port.child().and_downcast::<Viewport>();
    vp.iter().for_each(|v| v.set_scroll_to_focus(false));
    // The adjustments own these callbacks, so the callbacks hold them weakly.
    let axes = [port.hadjustment(), port.vadjustment()];
    let weak = [&axes[0], &axes[1]].map(|a| a.downgrade());
    let live = move || Some([weak[0].upgrade()?, weak[1].upgrade()?]);
    let (view, both) = (vp.map(|v| v.downgrade()), live.clone());
    let sync = move |_: &Adjustment| {
        let view = view.as_ref().and_then(|w| w.upgrade());
        let Some((vp, axes)) = view.zip(both()) else {
            return;
        };
        let scroll = axes.iter().any(|a| a.upper() > a.page_size());
        if vp.is_scroll_to_focus() != scroll {
            vp.set_scroll_to_focus(scroll);
            if let Some(w) = scroll.then(|| vp.root()?.focus()).flatten() {
                if w.is_ancestor(&vp) {
                    vp.scroll_to(&w, None);
                }
            }
        }
    };
    let report: Rc<dyn Fn()> = Rc::new(move || {
        let size = live().map(|axes| axes.map(|a| a.page_size() as i32));
        if let Some([w, h]) = size.filter(|size| size.iter().all(|&v| v > 0)) {
            notify(w, h);
        }
    });
    for axis in axes {
        let report = report.clone();
        axis.connect_page_size_notify(move |_| report());
        axis.connect_changed(sync.clone());
    }
    report
}

/// Tell the worker where the window has scrolled its page, now and after each step.
pub(super) fn follow_page(port: &ScrolledWindow, tx: &Sender<Action>) {
    let axes = [port.hadjustment(), port.vadjustment()];
    // The adjustments own these callbacks, so the callbacks hold them weakly.
    let weak = [&axes[0], &axes[1]].map(|a| a.downgrade());
    let tx = tx.clone();
    let report = Rc::new(move || {
        if let [Some(x), Some(y)] = [&weak[0], &weak[1]].map(|a| a.upgrade()) {
            let _ = tx.send(Action::Page([x.value() as f32, y.value() as f32]));
        }
    });
    report();
    for axis in axes {
        let report = report.clone();
        axis.connect_value_changed(move |_| report());
    }
}

#[derive(Clone, Copy)]
pub(super) struct MountedRows {
    /// Where the rows start and end along the scroll.
    pub bounds: (i32, i32),
    pub shift: f64,
}

// Each unmounted prefix or suffix is one spacer. At the real document
// edges keep the list's own padding available for scrolling.
pub(super) fn mounted_rows(
    scene: &exact_scene::Snapshot,
    children: &[u32],
    across: bool,
) -> Option<(i32, i32)> {
    let spacer = |node| {
        let n = scene.item(node)?.node;
        let span = if across {
            (n.x, n.width)
        } else {
            (n.y, n.height)
        };
        (scene.role(node) != Some(exact_scene::Role::Listitem)).then_some(span)
    };
    let start = spacer(*children.first()?).map_or(0, |(at, size)| (at + size).round() as i32);
    let end = spacer(*children.last()?).map_or(i32::MAX, |(at, _)| at.round() as i32);
    (start < end).then_some((start, end))
}

// Publish a new passive list item as soon as its first button has a name and size.
pub(super) struct NewRow(Fixed, crate::Rect);

impl NewRow {
    pub fn put(
        parent: &Fixed,
        widget: &Widget,
        row: &Control,
        next: Option<&Control>,
        old: &HashMap<Target, Native>,
    ) -> Option<Self> {
        if row.passive
            && row.role == exact_scene::Role::Listitem
            && next.is_some_and(|child| {
                child.parent == Some(row.target)
                    && child.kind == Kind::Pressable
                    && child.role == exact_scene::Role::Button
                    && !child.group
                    && child.handle.is_none()
                    && child.sticky.is_none()
                    && !child.meta.has_gesture
                    && child.meta.popover.is_none()
                    && !old.contains_key(&row.target)
                    && !old.contains_key(&child.target)
            })
        {
            return Some(Self(parent.clone(), row.rect));
        }
        parent.put(widget, 0., 0.);
        None
    }

    pub fn show(self, row: &Fixed, button: &Widget, rect: crate::Rect) {
        // The fixed layout already starts a new child at the origin.
        if rect.x == 0 && rect.y == 0 {
            button.set_parent(row);
        } else {
            row.put(button, rect.x.into(), rect.y.into());
        }
        self.0.put(row, self.1.x.into(), self.1.y.into());
    }
}

#[derive(Default)]
struct Rows {
    bounds: Cell<Option<MountedRows>>,
    local: Cell<bool>,
    joins_press: Cell<bool>,
    history: RefCell<Option<History>>,
    /// The axis that the engine hears of, which is the one that a list window scrolls along.
    across: Cell<bool>,
    /// How far the control layer is moved along that axis.
    shift: Cell<i32>,
    pins: RefCell<Vec<Pin>>,
}

struct History {
    height: f64,
    band: Option<(f64, f64)>,
    previous: Option<ScrollPosition>,
    last: Option<ScrollPosition>,
    origin: f64,
    reported: bool,
}

impl History {
    fn observe(&mut self, axis: &Adjustment) {
        let page = axis.page_size();
        let y = axis.value();
        if page <= 0. || self.band.is_some_and(|(lo, hi)| lo <= y && y < hi) {
            return;
        }
        let last = self.last.map_or(self.origin, |s| s.offset);
        self.reported = false;
        self.previous = self.last.replace(ScrollPosition {
            offset: y,
            maximum: (axis.upper() - page).max(0.),
        });
        self.band =
            exact_core_plan::lists::fixed_row_interval(last, y, page, axis.upper(), self.height);
    }
}

impl Rows {
    fn sync(&self, axis: &Adjustment, target: Target, tx: &Sender<Action>) {
        if let Some(h) = self.history.borrow_mut().as_mut() {
            // Replaying the previous crossing can retire the controls a
            // client is enumerating, even if the last offset is unchanged.
            if let Some(last) = h.last.filter(|_| !h.reported) {
                h.reported = true;
                let event = match h.previous {
                    Some(prev) => Action::Window(target, [prev, last]),
                    None => Action::Scroll(target, last),
                };
                let _ = tx.send(event);
            }
        } else {
            report(axis, target, tx);
        }
    }
    // GTK keeps the full input and scrollbar position. Move the entire
    // control layer together until the worker delivers the missing rows.
    fn place(&self, axis: &Adjustment, document: &Overlay) {
        let shift = self
            .bounds
            .get()
            .filter(|_| !self.local.get())
            .map_or(0, |rows| {
                let (start, end) = rows.bounds;
                let at = axis.value() as i32;
                let last = (end - axis.page_size() as i32).max(start);
                at - at.clamp(start, last)
            });
        if self.shift.replace(shift) != shift {
            document.queue_allocate();
        }
    }

    /// The offset on display along the width (`across`) or the height.
    fn visible(&self, axis: &Adjustment, across: bool) -> f64 {
        let shift = if self.across.get() == across {
            self.shift.get()
        } else {
            0
        };
        axis.value() - f64::from(shift)
    }
}

pub(super) struct Scroll {
    rows: Rc<Rows>,
    pub window: ScrolledWindow,
    pub content: Fixed,
    document: Overlay,
    snap: Rc<RefCell<[Stops; 2]>>,
    quiet: Rc<Cell<Option<(f64, f64)>>>,
}

fn report(axis: &Adjustment, target: Target, tx: &Sender<Action>) {
    let offset = axis.value();
    let maximum = (axis.upper() - axis.page_size()).max(0.);
    let position = ScrollPosition {
        offset: offset.clamp(0., maximum),
        maximum,
    };
    let _ = tx.send(Action::Scroll(target, position));
}

impl Scroll {
    pub fn new(target: Target, tx: Sender<Action>) -> Self {
        // Keep the document's measured size independent of the minimum size of
        // a GTK control and of which rows the engine has mounted.
        let layer = glib::Object::new::<Layer>();
        let rows = layer.imp().rows.clone();
        let content = layer.upcast::<Fixed>();
        let document = Overlay::new();
        document.add_overlay(&content);
        let viewport = Viewport::builder()
            .scroll_to_focus(true)
            .child(&document)
            .build();
        let window = ScrolledWindow::builder().child(&viewport).build();
        let wheels: Rc<[_]> = window
            .observe_controllers()
            .iter::<glib::Object>()
            .flatten()
            .filter_map(|c| c.downcast::<gtk4::EventControllerScroll>().ok())
            .map(|c| c.downgrade())
            .collect();
        let placed = rows.clone();
        document.connect_get_child_position(move |view, _| {
            let shift = placed.shift.get();
            let (x, y) = if placed.across.get() {
                (shift, 0)
            } else {
                (0, shift)
            };
            Some(gdk::Rectangle::new(x, y, view.width(), view.height()))
        });
        for (across, axis) in [(true, window.hadjustment()), (false, window.vadjustment())] {
            let live = rows.clone();
            let layer = document.downgrade();
            let place = move |axis: &Adjustment| {
                if live.across.get() == across && live.bounds.get().is_some() {
                    if let Some(doc) = layer.upgrade() {
                        live.place(axis, &doc);
                    }
                }
                if !across {
                    for pin in live.pins.borrow().iter() {
                        pin.update(live.visible(axis, false));
                    }
                }
            };
            axis.connect_value_changed(place.clone());
            axis.connect_page_size_notify(place);
        }
        let quiet = Rc::new(Cell::new(None));
        let moved = Rc::new(Cell::new(false));
        let snap = Rc::new(RefCell::new([Stops::default(), Stops::default()]));
        for (i, axis) in [window.hadjustment(), window.vadjustment()]
            .into_iter()
            .enumerate()
        {
            let snap = snap.clone();
            let timer = Rc::new(RefCell::new(None::<glib::SourceId>));
            let tx = tx.clone();
            let (quiet, moved) = (quiet.clone(), moved.clone());
            let port = window.downgrade();
            let wheels = wheels.clone();
            let live = rows.clone();
            axis.connect_value_changed(move |axis: &Adjustment| {
                // Only the controller consuming this step has a current event.
                let events = wheels.iter().filter_map(|c| {
                    let event = c.upgrade()?.current_event()?;
                    let step = event.downcast_ref::<gdk::ScrollEvent>()?;
                    Some((step.unit(), step.is_stop()))
                });
                if native::wheel_step(live.shift.get(), events) {
                    if let Some(port) = port.upgrade() {
                        native::draw_input(port.upcast_ref());
                    }
                }
                let offset = axis.value();
                if let Some(source) = timer.take() {
                    source.remove();
                }
                if i == 1 && live.local.get() {
                    if let Some(history) = live.history.borrow_mut().as_mut() {
                        history.observe(axis);
                    }
                }
                if (i == 1 && live.local.get()) || !snap.borrow()[i].is_empty() {
                    // Discrete wheel events have no gesture-end signal. Settle after
                    // motion, including the platform's own deceleration, goes quiet.
                    let weak = axis.downgrade();
                    let held = timer.clone();
                    let stops = snap.clone();
                    let rows = live.clone();
                    let tx = tx.clone();
                    let settle = glib::timeout_add_local_once(
                        std::time::Duration::from_millis(120),
                        move || {
                            held.take();
                            if let Some(axis) = weak.upgrade() {
                                if rows.local.get() && i == 1 {
                                    // Keep native traversal ready at rest without rebuilding
                                    // the engine window on each movement.
                                    rows.sync(&axis, target, &tx);
                                    return;
                                }
                                let value = stops.borrow()[i].destination(
                                    axis.value(),
                                    axis.page_size(),
                                    axis.upper(),
                                );
                                if (value - axis.value()).abs() >= 0.5 {
                                    axis.set_value(value);
                                }
                            }
                        },
                    );
                    timer.replace(Some(settle));
                }
                // The engine holds one offset, along the axis that it names.
                if live.local.get() {
                    return;
                }
                if live.across.get() != (i == 0)
                    || quiet
                        .get()
                        .is_some_and(|(lo, hi)| lo <= offset && offset < hi)
                {
                    if !moved.replace(true) {
                        let _ = tx.send(Action::Scrolled(target));
                    }
                    return;
                }
                // A reversal may enter the old interval before the new window
                // arrives. Report it too so the last row set always follows GTK.
                quiet.set(None);
                report(axis, target, &tx);
            });
        }
        Self {
            window,
            content,
            document,
            rows,
            quiet,
            snap,
        }
    }

    pub fn pin(&self, widget: &Widget, rect: crate::Rect, sticky: Sticky) {
        let pin = Pin {
            widget: widget.downgrade(),
            rect,
            sticky,
        };
        pin.update(self.rows.visible(&self.window.vadjustment(), false));
        self.rows.pins.borrow_mut().push(pin);
    }

    pub fn apply(&self, port: &worker::Port) {
        self.rows.pins.borrow_mut().clear();
        let policy = if port.hide_bars {
            gtk4::PolicyType::External
        } else {
            gtk4::PolicyType::Automatic
        };
        self.window.set_policy(policy, policy);
        // GtkViewport keeps the distance from the right end in a right-to-left direction.
        if let Some(view) = self.window.child().and_downcast::<Viewport>() {
            let direction = if port.leftward {
                gtk4::TextDirection::Rtl
            } else {
                gtk4::TextDirection::Ltr
            };
            if view.direction() != direction {
                // The other end becomes the start. Stay as far from it.
                let x = self.window.hadjustment();
                x.set_value(x.upper() - x.page_size() - x.value());
                view.set_direction(direction);
            }
        }
        self.rows.across.set(port.across);
        let (axis, extent) = if port.across {
            (self.window.hadjustment(), port.extent.0)
        } else {
            (self.window.vadjustment(), port.extent.1)
        };
        self.rows.local.set(false);
        self.rows.joins_press.set(port.joins_press);
        let next = port.rows.as_deref().copied();
        let old = self.rows.bounds.replace(next);
        if let Some(start) = crate::host::scroll::corrected_top(
            old.map(|rows| rows.shift),
            next.map(|rows| rows.shift),
            axis.value(),
        ) {
            let upper = f64::from(extent).max(axis.page_size());
            axis.configure(
                start,
                axis.lower(),
                upper,
                axis.step_increment(),
                axis.page_increment(),
                axis.page_size(),
            );
        }
        self.rows.place(&axis, &self.document);
        let at = axis.value();
        self.quiet
            .set(port.quiet.filter(|&(lo, hi)| lo <= at && at < hi));
        self.snap.replace(port.snap.clone());
        self.document.set_size_request(port.extent.0, port.extent.1);
    }
}

/// The `position="fixed"` boxes of a window. They stay in place while its page scrolls.
#[derive(Default)]
pub(super) struct Pins {
    widgets: std::cell::RefCell<Vec<glib::WeakRef<Widget>>>,
    /// How far the page has scrolled, in the whole pixels that its viewport moves it by.
    at: Cell<(i32, i32)>,
}

impl Pins {
    pub fn watch(body: &ScrolledWindow) -> Rc<Self> {
        let pins = Rc::<Self>::default();
        let axes = [body.hadjustment(), body.vadjustment()];
        for axis in &axes {
            let (pins, axes) = (pins.clone(), axes.clone());
            axis.connect_value_changed(move |_| {
                let [x, y] = axes.each_ref().map(|axis| axis.value() as i32);
                pins.follow((x, y));
            });
        }
        pins
    }

    fn follow(&self, at: (i32, i32)) {
        let was = self.at.replace(at);
        let by = graphene::Point::new((at.0 - was.0) as f32, (at.1 - was.1) as f32);
        for widget in self.widgets.borrow().iter().filter_map(|w| w.upgrade()) {
            if let Some(parent) = widget.parent().and_downcast::<Fixed>() {
                let own = parent.child_transform(&widget).unwrap_or_default();
                let moved = gsk::Transform::new().translate(&by).transform(Some(&own));
                parent.set_child_transform(&widget, Some(&moved));
            }
        }
    }

    pub fn clear(&self) {
        self.widgets.borrow_mut().clear();
    }

    pub fn shift(&self, rect: &mut crate::Rect) {
        rect.x += self.at.get().0;
        rect.y += self.at.get().1;
    }

    pub fn add(&self, widget: &Widget) {
        self.widgets.borrow_mut().push(widget.downgrade());
    }
}

pub(super) fn place(container: &Fixed, widget: &Widget, rect: crate::Rect) {
    // A gesture or sticky header can have moved the child since its last layout.
    let at = (rect.x as f32, rect.y as f32);
    use gsk::TransformCategory::{_2dTranslate, Identity};
    let transform = container.child_transform(widget);
    let placed = transform.map_or(at == (0., 0.), |t| {
        matches!(t.category(), _2dTranslate | Identity) && t.to_translate() == at
    });
    if !placed {
        container.move_(widget, f64::from(rect.x), f64::from(rect.y));
    }
}

pub(super) struct Sticky {
    pub owner: Target,
    pub top: f32,
    pub travel: f32,
}

struct Pin {
    widget: glib::WeakRef<Widget>,
    rect: crate::Rect,
    sticky: Sticky,
}

impl Pin {
    fn inset(
        &self,
        field: &Widget,
        layer: &Layer,
        span: std::ops::Range<f32>,
        y: f32,
    ) -> Option<f32> {
        let header = self.widget.upgrade()?;
        if !header.is_mapped()
            || header.opacity() == 0.
            || *field == header
            || field.is_ancestor(&header)
        {
            return None;
        }
        let bounds = header.compute_bounds(layer)?;
        let h = bounds.height();
        // The heading can cover any part of the control or insertion point.
        let start = self.sticky.top + h;
        (span.end > bounds.x()
            && span.start < bounds.x() + bounds.width()
            && y >= start
            && y < start + self.sticky.travel)
            .then_some(h)
    }

    fn update(&self, scroll: f64) {
        let Some(widget) = self.widget.upgrade() else {
            return;
        };
        if let Some(parent) = widget.parent().and_downcast::<Fixed>() {
            let shift =
                (scroll - f64::from(self.sticky.top)).clamp(0., f64::from(self.sticky.travel));
            parent.move_(&widget, self.rect.x.into(), f64::from(self.rect.y) + shift);
        }
    }
}

// The control layer ties a native descendant to the live pins of its
// own scroll port, including after reparenting.
glib::wrapper! {
    struct Layer(ObjectSubclass<LayerData>)
        @extends Fixed, Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
struct LayerData {
    surface: std::cell::OnceCell<Box<surface::Surface>>,
    rows: Rc<Rows>,
}

#[glib::object_subclass]
impl ObjectSubclass for LayerData {
    const NAME: &'static str = "ExactDesktopScrollLayer";
    type Type = Layer;
    type Interfaces = (gtk4::Accessible,);
    type ParentType = Fixed;
}
impl ObjectImpl for LayerData {}
impl FixedImpl for LayerData {}
impl AccessibleImpl for LayerData {
    fn first_accessible_child(&self) -> Option<gtk4::Accessible> {
        self.obj().accessible_rows();
        self.parent_first_accessible_child()
    }
}
impl WidgetImpl for LayerData {
    fn focus(&self, direction: gtk4::DirectionType) -> bool {
        self.obj().defer_focus(direction) || self.parent_focus(direction)
    }
    fn snapshot(&self, snapshot: &gtk4::Snapshot) {
        if !self
            .surface
            .get()
            .is_some_and(|s| s.paint(&self.obj(), snapshot))
        {
            self.parent_snapshot(snapshot);
        }
    }
}

fn layers(field: &Widget) -> impl Iterator<Item = Layer> {
    let mut next = field.parent();
    std::iter::from_fn(move || {
        let layer = next
            .take()?
            .ancestor(Layer::static_type())?
            .downcast::<Layer>()
            .ok()?;
        next = layer.parent();
        Some(layer)
    })
}

// Otherwise GTK can reveal the first offscreen row on its next frame.
pub(super) fn retire_press(button: &Widget, parent: &Fixed) {
    let port = parent
        .downcast_ref::<Layer>()
        .filter(|l| !button.has_visible_focus() && l.imp().rows.bounds.get().is_some())
        .and_then(|l| l.ancestor(ScrolledWindow::static_type()));
    if let Some((root, port)) = button.root().zip(port) {
        root.set_focus(Some(&port));
    }
}

pub(super) fn watch_caret(field: &Widget, applying: Rc<Cell<bool>>) -> impl Fn(bool) {
    let weak = field.downgrade();
    let pending = Rc::new(Cell::new(false));
    let anchor = Rc::new(RefCell::new(None::<Candidate>));
    let composing = anchor.clone();
    let request = move || {
        let Some(field) = weak.upgrade() else { return };
        // A focus notification can precede the window's change of logical
        // focus. Check the settled owner again before moving any port.
        if pending.get()
            || applying.get()
            || !(field.is_focus() || field.has_focus())
            || field.ancestor(Layer::static_type()).is_none()
        {
            return;
        }
        pending.set(true);
        let pending = pending.clone();
        let weak = weak.clone();
        let composing = composing.clone();
        // GTK can move the insertion mark several times while replacing a
        // selection. Read its final position after the input signal returns.
        glib::idle_add_local_once(move || {
            pending.set(false);
            if let Some(field) = weak.upgrade().filter(|w| w.is_focus() && w.is_mapped()) {
                let context = composing
                    .borrow()
                    .as_ref()
                    .and_then(|c| c.context.upgrade());
                reveal_caret(&field, context.as_ref());
            }
        });
    };
    let active = anchor.clone();
    let focus = request.clone();
    field.connect_has_focus_notify(move |w| {
        if w.has_focus() {
            focus();
        } else {
            active.take();
        }
    });
    let changed = request.clone();
    if let Some(text) = field.downcast_ref::<gtk4::Text>() {
        text.connect_cursor_position_notify(move |_| changed());
    } else if let Some(view) = field.downcast_ref::<gtk4::TextView>() {
        view.buffer()
            .connect_cursor_position_notify(move |_| changed());
    }
    let field = field.downgrade();
    move |marked| {
        if marked {
            request();
            if anchor.borrow().is_none() {
                anchor.replace(field.upgrade().and_then(|w| Candidate::follow(&w)));
            }
        } else {
            anchor.take();
        }
    }
}

struct Candidate {
    context: glib::WeakRef<gtk4::IMContext>,
    clock: gdk::FrameClock,
    handler: Option<glib::SignalHandlerId>,
}

impl Drop for Candidate {
    fn drop(&mut self) {
        if let Some(id) = self.handler.take() {
            self.clock.disconnect(id);
        }
    }
}

pub(super) fn input_context(field: &Widget) -> Option<gtk4::IMContext> {
    field
        .observe_controllers()
        .iter::<glib::Object>()
        .flatten()
        .filter_map(|c| c.downcast::<gtk4::EventControllerKey>().ok())
        .find_map(|k| k.im_context())
}

impl Candidate {
    fn follow(field: &Widget) -> Option<Self> {
        if !field.has_focus() {
            return None;
        }
        let clock = field.frame_clock()?;
        let context = input_context(field)?.downgrade();
        let weak = field.downgrade();
        let input = context.clone();
        let last = Cell::new(None);
        // GTK owns changes within the editor. A scroll or layout can move
        // the whole editor without changing its local insertion rectangle.
        let handler = clock.connect_after_paint(move |_| {
            let Some(field) = weak.upgrade().filter(|w| w.has_focus() && w.is_mapped()) else {
                return;
            };
            let Some(origin) = field
                .root()
                .and_downcast::<Window>()
                .and_then(|root| field.compute_point(&root, &graphene::Point::new(0., 0.)))
                .map(|p| (p.x(), p.y()))
            else {
                return;
            };
            if last.replace(Some(origin)) == Some(origin) {
                return;
            }
            let Some(context) = input.upgrade() else {
                return;
            };
            let (x, y, height) = if let Some(view) = field.downcast_ref::<gtk4::TextView>() {
                insertion_line(view)
            } else if let Some(text) = field.downcast_ref::<gtk4::Text>() {
                let (_, _, preedit) = context.preedit_string();
                let position = text.position() + preedit;
                let (cursor, _) = text.compute_cursor_extents(position as usize);
                (
                    (cursor.x() as i32).clamp(0, field.width()),
                    0,
                    field.height(),
                )
            } else {
                return;
            };
            // Some input methods compare local rectangles before translating
            // to the surface. Report the caret pixel and then GTK's insertion
            // edge at the same point so even a cached edge gets translated.
            context.set_cursor_location(&gdk::Rectangle::new(x, y, 1, height));
            context.set_cursor_location(&gdk::Rectangle::new(x, y, 0, height));
        });
        Some(Self {
            context,
            clock,
            handler: Some(handler),
        })
    }
}

fn insertion_line(view: &gtk4::TextView) -> (i32, i32, i32) {
    // Passing no iterator includes the preedit cursor.
    let (rect, _) = view.cursor_locations(None);
    let (x, y) = view.buffer_to_window_coords(gtk4::TextWindowType::Widget, rect.x(), rect.y());
    (x, y, rect.height())
}

fn reveal_caret(field: &Widget, context: Option<&gtk4::IMContext>) {
    let mut marked = None;
    let area = if let Some(text) = field.downcast_ref::<gtk4::Text>() {
        let start = text.position() as usize;
        let at = |pos| text.compute_cursor_extents(pos).0;
        let cursor = if let Some(context) = context {
            // An input method can leave the cursor at the start of the word.
            let (word, _, offset) = context.preedit_string();
            let a = at(start).x();
            let b = at(start + word.chars().count()).x();
            marked = Some((a.min(b), a.max(b)));
            at(start + offset as usize)
        } else {
            at(start)
        };
        let x = cursor.x();
        let frame = text
            .parent()
            .and_downcast::<Entry>()
            .and_then(|entry| entry.compute_bounds(field))
            .unwrap_or(cursor);
        graphene::Rect::new(x, frame.y(), 1., frame.height())
    } else if let Some(view) = field.downcast_ref::<gtk4::TextView>() {
        // Keep the same clearance under the heading as at the start of the view.
        let (x, y, height) = insertion_line(view);
        let margin = view.top_margin().min(y).max(0);
        graphene::Rect::new(x as f32, (y - margin) as f32, 1., (height + margin) as f32)
    } else {
        return;
    };
    reveal_area(field, area, marked);
}

pub(super) fn reveal_keyboard_focus(window: &Window) {
    let Some(widget) = gtk4::prelude::GtkWindowExt::focus(window) else {
        return;
    };
    // Let GTK handle ordinary viewports. Wait for focus to settle so a
    // second move cannot pull a previous control back into view.
    if !layers(&widget).any(|layer| !layer.imp().rows.pins.borrow().is_empty()) {
        return;
    }
    let weak = widget.downgrade();
    glib::idle_add_local_once(move || {
        let Some(widget) = weak
            .upgrade()
            .filter(|w| w.has_visible_focus() && w.is_mapped())
        else {
            return;
        };
        if let Some(bounds) = widget.compute_bounds(&widget) {
            reveal_area(&widget, bounds, None);
        }
    });
}

fn reveal_area(field: &Widget, area: graphene::Rect, marked: Option<(f32, f32)>) {
    let at = area.top_left();
    let height = area.height();
    let mut child = field.clone();
    let mut cursor = at;
    for layer in layers(field) {
        let rows = &layer.imp().rows;
        let Some(point) = child.compute_point(&layer, &cursor) else {
            return;
        };
        let (x, y) = (point.x(), point.y());
        let inset = rows
            .pins
            .borrow()
            .iter()
            .filter_map(|pin| pin.inset(field, &layer, x..x + area.width(), y))
            .fold(0., f32::max);
        let Some(port) = layer
            .ancestor(Viewport::static_type())
            .and_downcast::<Viewport>()
        else {
            return;
        };
        let (Some(horizontal), Some(vertical)) = (port.hadjustment(), port.vadjustment()) else {
            return;
        };
        fit(&port, &vertical, y - inset, y + height);
        let left = x - at.x();
        let width = field.width() as f32;
        if f64::from(width) <= horizontal.page_size() {
            fit(&port, &horizontal, left, left + width);
        } else {
            // Leave room on both sides of the caret at fractional scales.
            let page = horizontal.page_size() as f32;
            let (a, b) = marked
                .map(|(a, b)| (left + a.min(at.x()), left + b.max(at.x())))
                .filter(|(a, b)| b - a + 1. <= page)
                .unwrap_or((x, x));
            let pad = ((page - (b - a) - 1.) / 2.).clamp(0., 8.);
            fit(&port, &horizontal, a - pad, b + 1. + pad);
        }

        // An adjustment can change before GTK allocates the new frame.
        // Carry the displayed point through each enclosing viewport,
        // including the shift that holds mounted rows during a refill.
        cursor = graphene::Point::new(
            x - rows.visible(&horizontal, true).trunc() as f32,
            y - rows.visible(&vertical, false).trunc() as f32,
        );
        child = port.upcast();
    }
}

fn fit(port: &Viewport, axis: &Adjustment, start: f32, end: f32) {
    let scroll = axis.value();
    let next = scroll
        .min(f64::from(start).floor())
        .max(f64::from(end).ceil() - axis.page_size());
    if next != scroll {
        stop_kinetic(port);
    }
    // GTK can be animating a wide field towards its far edge.
    // Setting even the current value cancels that pending move.
    axis.set_value(next);
}

/// The adjustment data that holds the tick callback of its last glide.
const GLIDE: &str = "exact-glide";

/// End a fling or a glide of a port.
fn stop_kinetic(port: &Viewport) {
    for axis in port.hadjustment().into_iter().chain(port.vadjustment()) {
        // SAFETY: only `glide` sets this key, with this type.
        if let Some(glide) = unsafe { axis.steal_data::<gtk4::TickCallbackId>(GLIDE) } {
            glide.remove();
        }
    }
    if let Some(window) = port
        .parent()
        .and_downcast::<ScrolledWindow>()
        .filter(|w| w.is_kinetic_scrolling())
    {
        // Cancel overshoot. Its next tick would restore the old end of the document.
        window.set_kinetic_scrolling(false);
        window.set_kinetic_scrolling(true);
    }
}

/// Move a port by signed distances. The adjustments stop at both ends.
pub(super) fn scroll_by(port: &ScrolledWindow, delta: [f32; 2]) {
    if let Some(view) = port.child().and_downcast::<Viewport>() {
        stop_kinetic(&view);
    }
    for (axis, by) in [port.hadjustment(), port.vadjustment()].iter().zip(delta) {
        axis.set_value(axis.value() + f64::from(by));
    }
}

/// Move a list as little as shows a row, then the scrollers around the list. The live offset can
/// differ from the last one that the engine heard.
pub(super) fn scroll_within(port: &ScrolledWindow, aim: RowAim) {
    let Some(view) = port.child().and_downcast::<Viewport>() else {
        return;
    };
    stop_kinetic(&view);
    let axis = if aim.across {
        port.hadjustment()
    } else {
        port.vadjustment()
    };
    let [least, greatest] = aim.within.map(f64::from_bits);
    axis.set_value(axis.value().clamp(least, greatest));
    let shown = |edge| (f64::from_bits(edge) - axis.value()).clamp(0., axis.page_size()) as f32;
    let [start, end] = aim.row.map(shown);
    let (width, height) = (view.width() as f32, view.height() as f32);
    let row = if aim.across {
        graphene::Rect::new(start, 0., end - start, height)
    } else {
        graphene::Rect::new(0., start, width, end - start)
    };
    align_area(view.upcast(), row, aim.around);
}

/// Scroll each viewport around a widget to where `how` puts the widget.
pub(super) fn align(widget: &Widget, how: Align) {
    if let Some(area) = widget.compute_bounds(widget) {
        align_area(widget.clone(), area, how);
    }
}

fn align_area(mut child: Widget, mut area: graphene::Rect, how: Align) {
    let mut next = child.parent();
    while let Some(parent) = next {
        next = parent.parent();
        let Ok(port) = parent.downcast::<Viewport>() else {
            continue;
        };
        let axes = port.hadjustment().zip(port.vadjustment());
        let place = |doc| child.compute_point(&doc, &area.top_left());
        let Some(((across, down), at)) = axes.zip(port.child().and_then(place)) else {
            return;
        };
        stop_kinetic(&port);
        // Scroll one axis, and return the part of the area that then shows in the port.
        let rest = |axis: &Adjustment, start: f32, length: f32, edge: Edge| {
            let (start, length) = (f64::from(start), f64::from(length));
            let page = axis.page_size();
            let most = (axis.upper() - page).max(0.);
            let to = edge.rest([start, start + length - page], axis.value());
            let to = to.clamp(0., most);
            if how.smooth {
                glide(&port, axis, to);
            } else {
                axis.set_value(to);
            }
            [start - to, start - to + length].map(|edge| edge.clamp(0., page) as f32)
        };
        let [top, bottom] = rest(&down, at.y(), area.height(), how.block);
        let inline = how.across(port.direction() == gtk4::TextDirection::Rtl);
        let [left, right] = rest(&across, at.x(), area.width(), inline);
        area = graphene::Rect::new(left, top, right - left, bottom - top);
        child = port.upcast();
    }
}

/// Move an axis over a quarter of a second. Any other move of the axis ends this one.
fn glide(port: &Viewport, axis: &Adjustment, to: f64) {
    const LENGTH: f64 = 250_000.;
    let from = axis.value();
    if from == to || !port.is_mapped() || !port.settings().is_gtk_enable_animations() {
        return axis.set_value(to);
    }
    let moved = axis.clone();
    let (last, start) = (Cell::new(from), Cell::new(None));
    let glide = port.add_tick_callback(move |_, clock| {
        let axis = &moved;
        if axis.value() != last.get() {
            return glib::ControlFlow::Break;
        }
        let now = clock.frame_time();
        let begun = start.get().unwrap_or(now);
        start.set(Some(begun));
        let part = ((now - begun) as f64 / LENGTH).min(1.);
        axis.set_value(from + (to - from) * (1. - (1. - part).powi(3)));
        last.set(axis.value());
        if part < 1. {
            glib::ControlFlow::Continue
        } else {
            glib::ControlFlow::Break
        }
    });
    // SAFETY: `stop_kinetic` reads this key with the same type.
    unsafe { axis.set_data(GLIDE, glide) };
}

pub(super) fn reveal(widget: &Widget, focus: bool) {
    // Asking an already focused entry for focus selects its entire value.
    if focus
        && !widget
            .downcast_ref::<gtk4::Entry>()
            .and_then(|entry| entry.delegate())
            .is_some_and(|text| text.is_focus())
    {
        // A text area's scroll container can take focus from its editor.
        if let Some(view) = native::editor(widget) {
            view.grab_focus();
        } else {
            widget.grab_focus();
        }
    }
    let mut child = widget.clone();
    let mut next = child.parent();
    while let Some(parent) = next {
        next = parent.parent();
        let Ok(port) = parent.downcast::<Viewport>() else {
            continue;
        };
        stop_kinetic(&port);
        if let Some(rect) = port.child().and_then(|doc| child.compute_bounds(&doc)) {
            for (axis, start, len) in [
                (port.hadjustment(), rect.x(), rect.width()),
                (port.vadjustment(), rect.y(), rect.height()),
            ] {
                if let Some(axis) = axis {
                    let start = f64::from(start);
                    let end = start + f64::from(len);
                    let page = axis.page_size();
                    if !focus && f64::from(len) >= page {
                        axis.set_value(start);
                    } else if focus
                        && f64::from(len) < page
                        && (start < axis.value() || end > axis.value() + page)
                    {
                        // Leave context on both sides of a distant editor, including
                        // any submit action that follows the last field.
                        axis.set_value((start + end - page) / 2.);
                    } else {
                        axis.clamp_page(start, end);
                    }
                }
            }
        }
        child = port.upcast();
    }
}
