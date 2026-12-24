//! Work at the loops whose cost can grow with a table: what a turn renders and reconciles,
//! what a publication projects, compares and copies, and what an acknowledgement releases.
//! Development builds count it; a release build keeps no counter and counts nothing.

/// Each field counts one unit of work in the loop it names.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCounters {
    /// Nodes a keyed region's render produced at the region's parent.
    pub rows_rendered: u64,
    /// Rows at a keyed region's parent that reconciliation compared or edited.
    pub rows_reconciled: u64,
    /// Binding bodies evaluated: the demand graph's and every rendered node's fields.
    pub bindings_run: u64,
    /// Keys read or compared to match a collection's rows with a render's, and the keyed
    /// nodes a structural revision's navigation entries inspect.
    pub keys_compared: u64,
    /// Kept occurrences a reply's matching reads after its body is decoded: each its key
    /// loop reaches, whether the key runs or stands, each read again to number a repeated
    /// key, and, where the order changes, each copied into the new one and each survivor
    /// whose item is compared with the reply's. With them, each element of a list the
    /// reply's door reads.
    pub rows_visited: u64,
    /// Mounted survivors whose items window realization compared.
    pub window_item_comparisons: u64,
    /// Mounted windows reached by a turn through their port, owner or cell subscription.
    pub ports_visited: u64,
    /// Entries put in or consumed from the affected windows' document order.
    pub port_schedule_entries: u64,
    /// Window subscriber entries staged for insertion or removal.
    pub port_subscriber_entries: u64,
    /// Cells a window's subscription staging compared between its old and new reads.
    pub port_subscriber_cells: u64,
    /// Window slot and path registry entries staged for insertion or removal.
    pub port_registry_entries: u64,
    /// Scene nodes a publication built from the session's rows.
    pub sites_projected: u64,
    /// Scene nodes projected, outside a publication, to judge a scroll by a change not yet
    /// presented. Each is one of `sites_projected` too.
    pub pending_projected: u64,
    /// Node items, side rows and updated rows the revision builder compared.
    pub entries_compared: u64,
    /// Projection rows and directory pages released when a turn installs its reader and delta.
    pub commit_reclaims: u64,
    /// Node items and side rows an acknowledgement released or visited.
    pub acknowledgement_visits: u64,
    /// Bytes of retained scene copied to build or keep a revision.
    pub bytes_copied: u64,
    /// Retained nodes whose place in the kept projection an edit before them moved.
    pub positions_shifted: u64,
    /// Places in the kept projection a structural revision's installation visits: each
    /// row of a changed parent's run, and each row after a run that changes the length.
    pub positions_visited: u64,
    /// Revisions against an acknowledged one built from the whole projection: a change only
    /// a walk can publish.
    pub whole_projections: u64,
    /// Splice edits a turn composed again, and inserted children compared, to learn
    /// whether it left the child order of a parent whose length it kept as it was.
    pub orders_recomposed: u64,
}

/// The counters a session keeps, written through a shared reference so that a publisher
/// reading the session can count its own loops.
#[derive(Default)]
pub struct TableWork {
    #[cfg(debug_assertions)]
    counts: core::cell::Cell<TableCounters>,
}
impl TableWork {
    #[inline(always)]
    pub fn count(&self, _add: impl FnOnce(&mut TableCounters)) {
        #[cfg(debug_assertions)]
        {
            let mut c = self.counts.get();
            _add(&mut c);
            self.counts.set(c);
        }
    }
    /// The counts so far; zero in a release build.
    pub fn read(&self) -> TableCounters {
        #[cfg(debug_assertions)]
        {
            self.counts.get()
        }
        #[cfg(not(debug_assertions))]
        {
            TableCounters::default()
        }
    }
}
