//! When a scrolled list's collection turn runs: now, or after the frame that shows the new
//! offset; and the person's act's mark on the lists it moved (LLP 1123 D6).
use super::*;

impl<D: DataSource> Presenter<D> {
    /// A pass of reports ended, or the person's act did: a list the act moved is no longer its.
    /// A pass a row limit slices leaves the rest of a list's reports to a later one, which
    /// reaches its edges bare.
    pub(in crate::presenter) fn collections_end_act(&mut self) {
        for cursor in self.collection.cursors.values_mut() {
            cursor.act = None;
        }
    }

    /// A wheel moved `view`: its collection turn now, or after the frame
    /// when turns are deferred.
    pub(in crate::presenter) fn collection_scrolled_or_deferred(
        &mut self,
        view: ViewId,
        before: (f32, f32),
    ) {
        let moved = self.scroll_of(view) != before;
        match &mut self.deferred_collections {
            Some(views) => {
                if let Some((_, changed)) = views.iter_mut().find(|(id, _)| *id == view) {
                    *changed |= moved;
                } else {
                    views.push((view, moved));
                }
            }
            None => self.collection_scroll_turn(view, false, moved),
        }
    }

    /// Run a scrolled list's collection turn (feedback, rows mounted and
    /// unmounted, the commit's layout) after the frame that shows the new
    /// offset rather than before it: the frame paints the rows already
    /// mounted — the list's overscan covers the travel — and the turn runs
    /// in the time left before the next one (RecyclerView's prefetch after
    /// the frame). The host calls [`Presenter::run_deferred_collections`]
    /// once its frame is submitted.
    pub fn set_deferred_collections(&mut self, on: bool) {
        if !on {
            self.run_deferred_collections();
        }
        self.deferred_collections = on.then(Vec::new);
    }

    /// The collection turns deferred since the last call; whether any ran.
    pub fn run_deferred_collections(&mut self) -> bool {
        let views = match &mut self.deferred_collections {
            Some(views) if !views.is_empty() => std::mem::take(views),
            _ => return false,
        };
        for (id, moved) in views {
            self.collection_scroll_turn(id, false, moved);
        }
        true
    }
}
