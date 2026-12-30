//! Tells an element with an `intersect` action when it enters or leaves its viewport.
use super::{Action, Backend, Surface, Target};
use exact_core_engine::{CoreEngine, ImageNodeRow, Intersection, Observer};
use std::collections::{HashMap, HashSet};

fn key(observer: &Observer) -> (u32, u32) {
    (observer.node, observer.generation)
}

/// Where an element is in its viewport. `page` is how far the window has scrolled its page.
fn find(surface: &Surface<'_>, observer: &Observer, page: [f32; 2]) -> Option<Intersection> {
    let scene = surface.view.snapshot;
    let covered = |id| surface.nav.covered(scene, id);
    let companion = surface.view.companion;
    let sticky = |id| companion.nodes.get(&id).is_some_and(|meta| meta.sticky);
    // A dialog stands over the page and does not scroll with it.
    let dialog = |id| {
        let meta = companion.nodes.get(&id);
        meta.is_some_and(|m| m.semantic_tag.as_deref() == Some("dialog"))
    };
    let mut around = std::iter::successors(Some(observer.node), |&id| scene.parent(id));
    let [x, y] = if around.any(dialog) { [0.; 2] } else { page };
    let (width, height) = surface.view.size;
    let window = [x, y, width as f32, height as f32];
    (surface.engine).intersection(scene, observer, window, covered, sticky)
}

/// Whether the picture of `row` can change what the window shows soon: its box can get its size
/// from the picture, or is within two windows of what each viewport around it shows. The engine
/// may not know what one of the `moved` viewports shows, so everything in it counts as near.
pub(in crate::desktop) fn near(
    surface: &Surface<'_>,
    row: &ImageNodeRow,
    page: [f32; 2],
    moved: &HashSet<(u32, u32)>,
) -> bool {
    let item = surface.view.snapshot.item(row.node).map(|item| item.node);
    let Some(item) = item.filter(|item| item.width > 0. && item.height > 0.) else {
        return true;
    };
    let (width, height) = surface.view.size;
    let past = [2. * width as f32, 2. * height as f32];
    let mut at = (item.node, item.generation);
    loop {
        let Some(found) = find(surface, &Observer::near(at.0, at.1, past), page) else {
            return true;
        };
        match found.root {
            Some(root) if found.inside || moved.contains(&root) => at = root,
            root => return root.is_none() && found.inside,
        }
    }
}

/// What each shown element was last told.
#[derive(Default)]
pub(in crate::desktop) struct Watch {
    /// Whether the app has such an action, read once.
    hears: Option<bool>,
    scene: Option<(u64, u64)>,
    observers: Vec<Observer>,
    told: HashMap<(u32, u32), Intersection>,
}

impl Watch {
    pub fn hears(&mut self, engine: &CoreEngine) -> bool {
        *self
            .hears
            .get_or_insert_with(|| engine.hears_intersections())
    }

    /// A handler can move or remove the next observer. If it changes the scene,
    /// measure the remaining elements when their new frame is on screen. `page` is how far the
    /// window has scrolled its page.
    pub fn report(
        &mut self,
        host: &mut impl Backend,
        active: u64,
        page: [f32; 2],
    ) -> Result<(), String> {
        let surface = host.surface();
        if !self.hears(surface.engine) {
            return Ok(());
        }
        let scene = surface.view.snapshot;
        let shown = Some((scene.header.session, scene.header.revision));
        if self.scene != shown {
            self.scene = shown;
            self.observers = surface.engine.intersection_observers(scene);
            let mounted: HashSet<_> = self.observers.iter().map(key).collect();
            self.told.retain(|told, _| mounted.contains(told));
        }
        for observer in &self.observers {
            let Some(now) = find(&host.surface(), observer, page) else {
                continue;
            };
            let same = |was: &Intersection| (was.root, was.inside) == (now.root, now.inside);
            if !self.told.get(&key(observer)).is_some_and(same) {
                let target = Target {
                    visit: active,
                    node: observer.node,
                    generation: observer.generation,
                };
                host.input(Action::Intersect(target, now))?;
                self.told.insert(key(observer), now);
                if host.stale() {
                    break;
                }
            }
        }
        Ok(())
    }
}
