//! Runtime resource rows; the compiled plan contains declarations only.
use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct AskAgain {
    pub(super) context: bool,
    pub(super) refresh: bool,
    /// An announcement or a package's report asked for it: the ask has no
    /// lineage (LLP 1123 D6).
    pub(super) untraced: bool,
}

#[derive(Clone, Default)]
pub(crate) struct ResourceRow {
    pub(super) state: Option<ResourceState>,
    pub(super) value: Option<crate::held::Held>,
    /// Failed arguments suppress another ask until they change or refresh.
    pub(super) failed_args: Option<Vec<Value>>,
    pub(super) failed_why: Option<crate::failure::Failure>,
    /// Hold this reply through settlement and the render that updates its owner's props.
    pub(super) landing_read: bool,
    pub(super) pending: bool,
    pub(super) current: bool,
    pub(super) overlay: Option<writes::OverlayCache>,
    /// Store dependence determines what the bake may keep.
    pub(super) store_reader: bool,
    /// Once randomness was drawn, even by a refused call, bake cannot keep an answer.
    pub(super) entropy_reader: bool,
    /// Once the ambient clock was read, bake/carry cannot freeze the answer and
    /// `set_time` re-asks it (LLP 1195.000 D2.2).
    pub(super) clock_reader: bool,
    /// Its own ask read what the store holds (a secret, a file, a
    /// database), not only randomness.
    pub(super) contents_reader: bool,
    /// `contents_reader` is known: it was asked in this run, or a reload
    /// carried, or a rendered page says, what its last ask read.
    pub(super) reads_known: bool,
    /// Topics watched by this answer; an announcement asks this row again.
    pub(super) watching: Vec<String>,
    /// A stand-in waiting for its source to become ready.
    pub(super) stale: bool,
    /// No answer yet because the source is not ready: the resource reads pending.
    pub(super) awaiting: bool,
    /// Its kept entry, waiting for its identifying arguments (LLP 1027.005 D3).
    pub(super) waiting: Option<super::kept_wait::Waiting>,
    /// Its kept seed was admitted this launch: departing its identity
    /// consumes it (LLP 1027.005 D3).
    pub(super) kept_admitted: bool,
    pub(super) member: Option<each::Member>,
    /// An instance's request for a resource a child declares (`owned.rs`).
    pub(super) owned: Option<super::owned::OwnedRow>,
    /// While a boot from a rendered page settles, a list's answers for the
    /// elements it makes (LLP 1048.000 D6). Boxed: every commit copies each
    /// row, and only a list's row during a boot holds them.
    pub(super) page_answers: Option<Box<each::PageAnswers>>,
    pub(super) inspection: crate::perf::ResourceWork,
    /// HTTP inputs recorded only by a document renderer, for selective test revalidation.
    pub(super) render_urls: Vec<String>,
}

impl<D: DataSource> Runner<D> {
    /// The plan row declaring a resource, shared by its runtime members and instances.
    pub(super) fn resource_site(&self, i: usize) -> usize {
        match self.owned_row(i) {
            Some(owned) => owned.site,
            None => self.member(i).map_or(i, |member| member.family),
        }
    }

    /// Runtime rows include list members; declaration walks use the plan.
    pub(super) fn resource_row(&self, i: usize) -> &exact_plan::ResourcesRow {
        if let Some(member) = &self.resources[i].member {
            &member.row
        } else if let Some(owned) = &self.resources[i].owned {
            &self.plan.resources[owned.site]
        } else {
            &self.plan.resources[i]
        }
    }

    pub(super) fn resource_rows(&self) -> impl Iterator<Item = &exact_plan::ResourcesRow> {
        (0..self.resources.len()).map(|i| self.resource_row(i))
    }

    /// How many of resource `i`'s arguments identify its answer: the call's
    /// own, before its `with` context (LLP 1027.005 D1, D6).
    pub(super) fn identity_len(&self, i: usize) -> usize {
        let row = self.resource_row(i);
        row.args.len as usize - usize::from(row.context)
    }

    /// Whether a change to the store asks resource `i` again: its own ask
    /// read what the store holds, not only randomness, since a draw asks
    /// nothing again (LLP 1069.005 D2). A reader the plan marked, whose reads
    /// are not yet known, counts as one that read. A resource whose
    /// arguments read such a reader is asked when they change, as any
    /// resource is: a store change gives it nothing new to read.
    pub(super) fn asks_on_store_change(&self, i: usize) -> bool {
        let row = &self.resources[i];
        row.store_reader && (row.contents_reader || !row.reads_known)
    }

    /// Push both elapsed `clock_ms` and launch `epoch_at_zero` onto the store
    /// before calling into a data source (LLP 1195.000 D2.1).
    pub(super) fn sync_store_clock(&mut self) {
        self.store.set_clock_ms(self.now_ms);
        self.store.set_epoch_at_zero(self.time.epoch_at_zero);
    }

    /// Effective `(clock, entropy)` taint for resource `i`, combining its own
    /// runtime flags with its owning module's sticky ambient taint (LLP 1195.000 D2.5).
    pub(super) fn resource_ambient_taint(&self, i: usize) -> (bool, bool) {
        let row = &self.resources[i];
        let source = self.plan.str(self.resource_row(i).source);
        let (mod_clock, mod_entropy) = self.data.ambient_taint(source);
        (
            row.clock_reader || mod_clock,
            row.entropy_reader || mod_entropy,
        )
    }

    /// What an ask of resource `i` read, from the store's counts before it:
    /// any read makes it the device's, one beyond its draws of randomness a
    /// reader of what the store holds, and an ambient clock read sets
    /// `clock_reader` without making it a store-contents reader (LLP 1195.000 D2.2).
    /// Returns whether this ask read what the store holds.
    pub(super) fn note_reads(&mut self, i: usize, before: (usize, usize, usize)) -> bool {
        let (reads_before, draws_before, clocks_before) = before;
        let reads = self.store.reads() - reads_before;
        let draws = self.store.entropy_draws() - draws_before;
        let clocks = self.store.clock_reads() - clocks_before;
        let first_clock = clocks > 0 && !self.resources[i].clock_reader;
        let row = &mut self.resources[i];
        row.store_reader |= reads > 0;
        row.entropy_reader |= draws > 0;
        row.clock_reader |= clocks > 0;
        row.contents_reader |= reads > draws;
        row.reads_known = true;
        if first_clock {
            let source = self.plan.str(self.resource_row(i).source);
            if !exact_plan::runner_owned_source(source) {
                let name = self.plan.str(self.resource_row(i).name).to_string();
                let warning = format!(
                    "warning [ambient-clock] resource `{name}` read the ambient clock; its answer is excluded from bake and will not auto-refresh on elapsed time (use exactTime or every(...) for reactive time)"
                );
                self.log(warning.clone());
                if !self.bake_warnings.contains(&warning) {
                    self.bake_warnings.push(warning);
                }
            }
        }
        reads > draws
    }

    /// What resource `i`'s answer from a rendered page read, which the render
    /// knew: what the store holds when the page lists it in `readers` (LLP
    /// 1048.000 D6), else nothing a store change asks it again for.
    pub(super) fn seed_reads(&mut self, i: usize, contents: bool) {
        let row = &mut self.resources[i];
        row.store_reader |= contents;
        row.contents_reader = contents;
        row.reads_known = true;
    }

    /// The names the store holds a value for — never the values (LLP 1018
    /// D5: a token is not the agent's to see).
    /// A presence name is listed with its occupancy, `token: locked,
    /// user-presence`, `pending`, `plain` or `absent` (LLP 1133.010 §7).
    pub fn store_names(&self) -> Vec<String> {
        let presence = self.presence_list();
        let mut names: Vec<String> = (self.store.names().into_iter())
            .filter(|n| !n.starts_with(Store::PRESENCE) && !presence.iter().any(|(p, _)| p == n))
            .map(str::to_string)
            .collect();
        names.extend(
            presence
                .into_iter()
                .map(|(name, said)| format!("{name}: {said}")),
        );
        names.sort();
        names
    }

    /// The store, for a test that reads what an action kept.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Whether resource `name` observed device state (secrets, filesystem,
    /// or SQLite). Bake marks its compiled value as a placeholder, refreshed
    /// when the data source becomes ready (LLP 1018 D4 / LLP 1027 D4).
    pub fn resource_reads_store(&self, name: &str) -> bool {
        self.resource_rows()
            .position(|r| self.plan.str(r.name) == name)
            .is_some_and(|i| self.resources[i].store_reader)
    }

    /// Whether resource `name` drew randomness directly or via module-sticky
    /// `Math.random()` taint (LLP 1069.005 D2, LLP 1195.000 D2.5).
    pub fn resource_draws_entropy(&self, name: &str) -> bool {
        self.resource_rows()
            .position(|r| self.plan.str(r.name) == name)
            .is_some_and(|i| self.resource_ambient_taint(i).1)
    }

    /// Whether resource `name` read the ambient clock directly or via
    /// module-sticky clock taint (LLP 1195.000 D2.2, D2.5).
    pub fn resource_reads_clock(&self, name: &str) -> bool {
        self.resource_rows()
            .position(|r| self.plan.str(r.name) == name)
            .is_some_and(|i| self.resource_ambient_taint(i).0)
    }
}

impl<D: DataSource> Runner<D> {
    /// Release each compiled resource value that nothing outside the
    /// runner holds any more (`crate::held`): a live answer replaced it on
    /// screen, or a source adopted it and answers its edits another way.
    /// The plan's bytes stay; a later read decodes them again. After an
    /// update, when what the tree shows is what it last saw.
    pub(super) fn release_compiled(&mut self) {
        for i in 0..self.resources.len() {
            let row = &mut self.resources[i];
            let (Some(state), Some(read)) = (row.state.as_mut(), row.value.as_mut()) else {
                continue;
            };
            let Some(released) = state.value.released() else {
                continue;
            };
            // Every copy must go, or the value stays: the settled state and
            // what expressions read share one cell (settle_pass).
            if !crate::held::Held::same(read, &state.value) {
                continue;
            }
            state.value = released.clone();
            *read = released.clone();
            if let Some(tree) = self.tree.as_mut() {
                tree.release_resource(i, &released);
            }
        }
    }
}
