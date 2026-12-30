//! Which elements with an `intersect` action are inside their viewport, for a host that keeps no
//! geometry of its own. The host asks again after each frame and each scroll, and reports an
//! element when its answer changes.
use super::*;
use crate::root_margin::RootMargin;
use exact_scene::{ClipRect, Snapshot};

/// A shown element with an `intersect` action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observer {
    pub node: u32,
    pub generation: u32,
    margin: RootMargin,
}

impl Observer {
    /// Asks whether an element is at most `across` pixels beside its viewport and `down` pixels
    /// above or below it.
    pub fn near(node: u32, generation: u32, [across, down]: [f32; 2]) -> Self {
        let margin = RootMargin {
            sides: [down, across, down, across],
            percent: 0,
        };
        Self {
            node,
            generation,
            margin,
        }
    }
}

/// Where an element is in its viewport: the nearest box around it that scrolls or hides its
/// overflow, or else the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Intersection {
    /// The node and generation of the viewport, or none for the window.
    pub root: Option<(u32, u32)>,
    /// An element that only touches the edge is inside.
    pub inside: bool,
    /// The part of the element that shows.
    pub ratio: f64,
}

/// An `IntersectionObserverEntry`.
pub(crate) fn entry(inside: bool, ratio: f64) -> Value {
    Value::record([Value::Bool(inside), Value::Number(ratio)].into())
}

#[derive(Clone, Copy)]
struct Edges {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Edges {
    fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        let [x, y, width, height] = [x, y, width, height].map(f64::from);
        Self {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
    }

    fn moved(self, x: f64, y: f64) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    /// The part inside `other`, which has no area where the two only touch.
    fn within(self, other: Self) -> Option<Self> {
        let both = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (both.left <= both.right && both.top <= both.bottom).then_some(both)
    }

    fn area(self) -> f64 {
        (self.right - self.left) * (self.bottom - self.top)
    }

    /// The viewport with its margin. A negative margin can leave nothing of it.
    fn reaching(self, margin: RootMargin) -> Option<Self> {
        let width = self.right - self.left;
        let side = |i: usize| {
            let unit = [1., width / 100.][usize::from(margin.percent & 1 << i != 0)];
            f64::from(margin.sides[i]) * unit
        };
        let port = Self {
            left: self.left - side(3),
            top: self.top - side(0),
            right: self.right + side(1),
            bottom: self.bottom + side(2),
        };
        (port.left <= port.right && port.top <= port.bottom).then_some(port)
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Whether the app has an `intersect` action. A host without one asks nothing else here.
    pub fn hears_intersections(&self) -> bool {
        let handlers = &self.plan.handlers;
        handlers.iter().any(|h| h.event == EventKind::Intersect)
    }

    /// The elements of `scene` with an `intersect` action, in document order.
    pub fn intersection_observers(&self, scene: &Snapshot) -> Vec<Observer> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let reader = session.reader();
        self.mounted_slots(&reader)
            .filter(|&slot| session.handler(slot, EventKind::Intersect).is_some())
            .filter_map(|slot| {
                let node = reader.number(slot)?;
                let (_, site) = self.view.sites.site(session.core(), slot)?;
                let declaration = self.plan.node(exact_plan::NodesId(site.declaration));
                Some(Observer {
                    node,
                    generation: scene.item(node)?.node.generation,
                    margin: RootMargin::read(&self.plan, &declaration),
                })
            })
            .collect()
    }

    /// Whether a scroll of `node` moves an element with an `intersect` action.
    pub fn scroll_moves_observers(&self, node: u32) -> bool {
        if !self.hears_intersections() {
            return false;
        }
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        let reader = session.reader();
        let mut slots = self.mounted_slots(&reader);
        slots.any(|slot| {
            session.handler(slot, EventKind::Intersect).is_some()
                && reader.ancestor(slot, |at| at == id).is_some()
        })
    }

    /// How far a sticky element is below its place in the content. It stays at the top of its
    /// scroller while the box around it has room.
    fn pinned(&self, scene: &Snapshot, node: u32) -> Option<f64> {
        let own = &scene.item(node)?.node;
        let mut at = scene.parent(node)?;
        let room = f64::from(scene.item(at)?.node.height - own.y - own.height).max(0.);
        let mut top = f64::from(own.y);
        while scene.item(at)?.node.flags & exact_scene::flag::SCROLLS == 0 {
            top += f64::from(scene.item(at)?.node.y);
            at = scene.parent(at)?;
        }
        let (session, slot) = self.mounted_node(at)?;
        let [_, down] = Self::travel(session, &self.view.numbers, slot);
        Some((down - top).clamp(0., room))
    }

    /// Where `observer` is at the current scroll offsets. `window` is the left, top, width and
    /// height of the part of the page that the window shows. `covered` tells whether another page
    /// hides an element, and `sticky` whether the host pins it to the top of its scroller. The
    /// answer is none for an element that left `scene`.
    pub fn intersection(
        &self,
        scene: &Snapshot,
        observer: &Observer,
        [left, top, width, height]: [f32; 4],
        covered: impl Fn(u32) -> bool,
        sticky: impl Fn(u32) -> bool,
    ) -> Option<Intersection> {
        let item = &scene.item(observer.node)?.node;
        if item.generation != observer.generation {
            return None;
        }
        let whole = Edges::new(0., 0., item.width, item.height);
        let mut shown = Some(whole);
        let mut port = Edges::new(left, top, width, height);
        let mut root = None;
        let mut at = item;
        loop {
            let pinned = sticky(at.node).then(|| self.pinned(scene, at.node));
            let (x, y) = (
                at.x.into(),
                f64::from(at.y) + pinned.flatten().unwrap_or(0.),
            );
            shown = shown.map(|edges| edges.moved(x, y));
            let Some(parent) = scene.parent(at.node) else {
                break;
            };
            at = &scene.item(parent)?.node;
            let clip = scene.row::<ClipRect>(parent).map(|(r, _)| r);
            let (session, slot) = self.mounted_node(parent)?;
            let hides = |style: &exact_core::style_ir::ComputedStyle| {
                style.overflow.iter().any(|v| matches!(v, 1..=3))
            };
            let inner = clip.map(|r| Edges::new(r.x, r.y, r.width, r.height));
            if at.flags & exact_scene::flag::SCROLLS == 0
                && !session
                    .core()
                    .computed_style(slot)
                    .as_deref()
                    .is_some_and(hides)
            {
                if let Some(inner) = inner {
                    shown = shown.and_then(|edges| edges.within(inner));
                }
                continue;
            }
            let [across, down] = Self::travel(session, &self.view.numbers, slot);
            shown = shown.map(|edges| edges.moved(-across, -down));
            port = inner.unwrap_or(Edges::new(0., 0., at.width, at.height));
            root = Some((parent, at.generation));
            break;
        }
        let mut around = core::iter::successors(Some(observer.node), |&id| scene.parent(id));
        if covered(observer.node) || around.any(|id| scene.display_none(id)) {
            shown = None;
        }
        let shown = shown.and_then(|edges| edges.within(port.reaching(observer.margin)?));
        let ratio = shown.map_or(0., |edges| match whole.area() {
            area if area > 0. => (edges.area() / area).min(1.),
            _ => 1.,
        });
        Some(Intersection {
            root,
            inside: shown.is_some(),
            ratio,
        })
    }
}
