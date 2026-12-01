//! LLP 1123 D3, D13, D14: under the owner layout, each scroller's terms for the presenter's writer
//! (`ScrollInsetsIOS`), which also carry its reach, each other box's reach (`Presenter.setReach`)
//! and where each owner's root lies by its own placement (`OwnerBlocks.rootOffsets`), sent as they
//! change.

use super::Host;
use crate::batch::Batch;
use exact_kernel::id::IdMap;
use exact_kernel::{ScrollTerms, ViewId};
use exact_runner::DataSource;

/// What the presenter last heard of each scroller's terms, each other box's reach and each owner's
/// root's own placement.
#[derive(Default)]
pub(super) struct ReachSent {
    terms: IdMap<ViewId, ScrollTerms>,
    reach: IdMap<ViewId, [f32; 4]>,
    offsets: IdMap<ViewId, [f32; 4]>,
}

impl<D: DataSource> Host<D> {
    /// Sends each scroller's terms and each other box's reach that changed since the presenter
    /// last heard them, and takes them back from a live box that has them no more. A band or a
    /// keyboard moves them with no box moving, and so can a commit or a report that owes no
    /// layout (`Kernel::scroll_terms`), so every batch that goes out carries what changed; while a
    /// layout is withheld none does, and the settled layout's batch carries them with its frames.
    /// Under the owner layout alone, which alone gives a box a band to reach.
    pub(super) fn emit_reach(&mut self, batch: &mut Batch) {
        let kernel = self.runner.kernel();
        if self.layout_withheld || !kernel.owner_layout() {
            return;
        }
        let sent = &mut self.reach_sent;
        let mut terms = IdMap::default();
        for key in kernel.scrollers() {
            let (Some(node), Some(t)) = (kernel.node_by_key(key), kernel.scroll_terms(key)) else {
                continue;
            };
            if sent.terms.get(&node.id) != Some(&t) {
                batch.scroll_terms(node.id, Some(&t));
            }
            terms.insert(node.id, t);
        }
        for id in sent.terms.keys() {
            if !terms.contains_key(id) && kernel.node(*id).is_some() {
                batch.scroll_terms(*id, None);
            }
        }
        sent.terms = terms;
        let mut reach = IdMap::default();
        for key in kernel.reaching_boxes() {
            let Some(node) = kernel.node_by_key(key) else {
                continue;
            };
            let Some(r) = kernel
                .box_reach(key)
                .filter(|r| r.iter().any(|&x| x != 0.0))
            else {
                continue;
            };
            if sent.reach.get(&node.id) != Some(&r) {
                batch.reach(node.id, Some(r));
            }
            reach.insert(node.id, r);
        }
        for id in sent.reach.keys() {
            if !reach.contains_key(id) && kernel.node(*id).is_some() {
                batch.reach(*id, None);
            }
        }
        sent.reach = reach;
        // Where each owner's root lies by its own placement, which the host measures it by apart from its
        // clearance (D3), taken back from an owner that is no longer one
        let offsets: IdMap<ViewId, [f32; 4]> = kernel.root_offsets().into_iter().collect();
        for (&id, &o) in &offsets {
            if sent.offsets.get(&id) != Some(&o) {
                batch.root_offset(id, Some(o));
            }
        }
        for id in sent.offsets.keys() {
            if !offsets.contains_key(id) && kernel.node(*id).is_some() {
                batch.root_offset(*id, None);
            }
        }
        sent.offsets = offsets;
    }
}

impl Batch {
    /// `{"op":"scrollTerms","id":…,"scrollTerms":{…}}`, a scroller's terms as the agent's `node`
    /// reply carries them (`exact_runner::json::scroll_terms`), or `{"op":"scrollTerms","id":…}`
    /// when it has none.
    pub(crate) fn scroll_terms(&mut self, id: ViewId, terms: Option<&ScrollTerms>) {
        let mut s = format!("{{\"op\":\"scrollTerms\",\"id\":{id}");
        if let Some(t) = terms {
            s.push_str(",\"scrollTerms\":");
            exact_runner::json::scroll_terms(t, &mut s);
        }
        s.push('}');
        self.ops.push(s);
    }

    /// `{"op":"rootOffset","id":…,"offset":[…]}`, how far in from each edge of its block an owner's
    /// root lies by its own placement, top right bottom left (`Kernel::root_offsets`), or
    /// `{"op":"rootOffset","id":…}` once it is no owner's root.
    pub(crate) fn root_offset(&mut self, id: ViewId, offset: Option<[f32; 4]>) {
        let mut s = format!("{{\"op\":\"rootOffset\",\"id\":{id}");
        if let Some(o) = offset {
            s.push_str(",\"offset\":");
            exact_runner::json::edges(o, &mut s);
        }
        s.push('}');
        self.ops.push(s);
    }

    /// `{"op":"reach","id":…,"reach":[…]}`, how far a box that does not scroll reaches past its
    /// border box, top right bottom left, or `{"op":"reach","id":…}` when it reaches nothing.
    pub(crate) fn reach(&mut self, id: ViewId, reach: Option<[f32; 4]>) {
        let mut s = format!("{{\"op\":\"reach\",\"id\":{id}");
        if let Some(r) = reach {
            s.push_str(",\"reach\":");
            exact_runner::json::edges(r, &mut s);
        }
        s.push('}');
        self.ops.push(s);
    }
}
