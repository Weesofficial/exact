//! The geometry facts' answers and their delivery (LLP 1123 D6): each answered from the layout
//! just committed, and answered again after a later layout changes what it reads, so a branch
//! on one lays out in a later commit. A host that marks the person's acts
//! ([`Runner::mark_inputs`]) gives the session one budget of [`BOUND`] such corrections from its
//! boot, which only an identified independent input renews: the facts then hold their last
//! answers with their comparison owed, and a development build alerts `geometry-feedback` once.
//! Without that mark, a chain of commits from a layout no delivery caused through the layouts
//! of the commits it made stops at [`BOUND`], and the next layout with another cause starts a
//! new chain.
use super::{CommitReceipt, DataError, DataSource, ResourceState, Runner, RunnerError};
use crate::compare::equivalent_all;
use crate::held::Held;
use crate::native_geometry::{self as facts, Fact, Query};
use exact_plan::Value;
use std::collections::{BTreeSet, HashMap};

/// The corrections one chain of commits may make (LLP 1123 D1, D6).
pub const BOUND: u32 = 8;

/// What the runner keeps of the geometry facts.
#[derive(Default)]
pub(super) struct Facts {
    /// The `generation` each geometry resource was last answered at, by its index: what an
    /// answer now is compared at, so a later layout that changed nothing it reads is no change
    /// to it.
    answered: HashMap<usize, u64>,
    /// The kernel's count of layouts when a delivery last read them.
    read_at: u64,
    /// The commits the current chain made.
    chain: u32,
    /// Whether the last delivery committed, so the layout the next one reads is that commit's
    /// and continues the chain. A delivery that commits nothing ends the chain, and so does one
    /// that finds no layout since the last, as after a commit the host did not lay out because
    /// it moved no node.
    committed: bool,
    /// Whether this chain's `geometry-feedback` was said.
    said: bool,
    /// The layouts a page that lays out has reported ([`Runner::refresh_geometry`]), which the
    /// facts count in place of the kernel's there.
    page_layouts: u64,
    /// The host marks the person's acts ([`Runner::mark_inputs`]): the session keeps one budget.
    marked: bool,
    /// The corrections the session's budget has left.
    left: u32,
    /// A comparison is owed at the next refresh, at the same layout count too: the spent budget
    /// held one, or a commit that stood owes a delivery it did not owe when it began.
    owed: bool,
    /// A person's act's own dispatch is being made: its completion renews, not its commit.
    in_act: bool,
    /// What the commit being made applied, under its own cause.
    applied: Option<Applied>,
    /// A delivery's commit is being made, and how it concluded: a refusal its own commit
    /// recovers from returns that recovery's receipt, which is not the delivery's.
    delivering: Option<Delivering>,
    /// A delivery was refused: the next renewal compares again, at the same layout count too.
    refused: bool,
    /// Each geometry row's freshness under the budget, by resource index, as the last commit
    /// that stood left it. A settlement reads it and changes nothing in it but a first read's
    /// entry, so an ask that one pass makes and a later pass of the same commit undoes leaves
    /// no trace.
    fresh: HashMap<usize, Fresh>,
    /// The incarnations given to rows so far.
    incarnations: u64,
    /// The geometry lists (`exactGeometry(...) for ...`) that went non-current: each stays so
    /// until a counted delivery restores it, however its members change, an empty list
    /// included.
    latched_lists: BTreeSet<usize>,
    /// The answers the delivery being made selected, which only its own commit installs.
    installing: Vec<Candidate>,
    /// The rows whose latest ask in the delivery being made took an answer it selected.
    installed: BTreeSet<usize>,
    /// The rows whose latest ask in the delivery being made took a measurement it selected
    /// that is refused: the shape check's or the measurement's own.
    refusing: BTreeSet<usize>,
    /// The rows a settlement of the commit being made asked.
    asked_now: BTreeSet<usize>,
    /// The latched lists the delivery being made restores, each with the members it compared.
    restoring: Vec<(usize, Roster)>,
    /// The layout count of the last counted delivery: the `generation` of what a reader mounted
    /// since reads until a delivery measures it.
    published_at: u64,
    /// The freshness when the commit being made began: what it owed, to compare its own
    /// with, and what a refusal puts back.
    before: Option<Before>,
}

/// [`Facts::before`].
struct Before {
    owed: BTreeSet<Owed>,
    fresh: HashMap<usize, Fresh>,
    latched_lists: BTreeSet<usize>,
}

/// [`Facts::delivering`].
enum Delivering {
    /// Its commit is being made, and whether it served an answer it selected.
    Running {
        served: bool,
    },
    /// Its commit stood, and whether an answer it selected reached logic: served, or a list
    /// restored.
    Stood(bool),
    Refused,
}

/// A geometry row's freshness under the budget (LLP 1123 D6).
#[derive(Clone)]
struct Fresh {
    incarnation: u64,
    /// The answer it last published, with the arguments it was measured for; `None` for a
    /// reader mounted after the budget began, until its first counted delivery.
    published: Option<Published>,
    /// The arguments it asked when the last commit stood.
    asked: Vec<Value>,
    /// Advanced when a commit stands with the row asking other arguments than before: each
    /// such ask owes a delivery anew.
    revision: u64,
    /// Non-current until a counted delivery publishes for it, an unchanged answer included:
    /// set when a commit stands with the row asleep or asking other arguments than its
    /// answer's.
    latched: bool,
    /// The refusal the last standing delivery served the row, with the arguments it was
    /// measured for, until the row takes an answer or is asked again without one: the same
    /// measurement refused again for those arguments brings logic nothing new, so no delivery
    /// selects it.
    refused: Option<Refusal>,
}

/// [`Fresh::refused`]: the arguments, and the refused measurement.
#[derive(Clone, PartialEq)]
struct Refusal {
    args: Vec<Value>,
    value: Result<Value, DataError>,
    /// The layout it was measured at, which a measurement compared with it is numbered by.
    at: u64,
}

/// [`Fresh::published`].
#[derive(Clone)]
struct Published {
    args: Vec<Value>,
    value: Held,
}

/// A list's members, each once, with its incarnation where it has one: what a delivery that
/// restores the list compared.
type Roster = Vec<(usize, Option<u64>)>;

/// An answer a delivery selected, for the row's incarnation and the arguments it asked then.
struct Candidate {
    row: usize,
    incarnation: u64,
    args: Vec<Value>,
    value: Result<Value, DataError>,
}

/// A counted delivery owed: an awake row's ask, or a list's members.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Owed {
    Row(usize, u64, u64),
    List(usize, Roster),
}

/// What a commit applied, read under its own cause when it applied it: whether it invalidated
/// layout, whether that cause traces to an identified independent input or the boot, and
/// whether it was a person's act's own dispatch.
#[derive(Clone, Copy)]
struct Applied {
    moved: bool,
    independent: bool,
    in_act: bool,
}

/// Whether `state` is an answer now: not a placeholder, and neither idle nor kept across
/// idleness (LLP 1161.001 D1).
fn answers(state: &ResourceState) -> bool {
    !state.placeholder && !state.asleep && !state.slept
}

impl Fresh {
    /// Whether its shown answer was measured for `args`.
    fn publishes(&self, args: &[Value]) -> bool {
        (self.published.as_ref()).is_some_and(|p| equivalent_all(&p.args, args))
    }
}

impl Facts {
    /// Which answer the delivery being made selected for row `i`'s incarnation and `args`.
    fn candidate(&self, i: usize, args: &[Value]) -> Option<usize> {
        let incarnation = self.fresh.get(&i)?.incarnation;
        (self.installing.iter()).position(|c| {
            (c.row, c.incarnation) == (i, incarnation) && equivalent_all(&c.args, args)
        })
    }

    /// Whether row `i` shows the answer the delivery being made installed for `args`.
    fn installs(&self, i: usize, args: &[Value]) -> bool {
        self.installed.contains(&i) && self.candidate(i, args).is_some()
    }

    /// `members` as a roster: each once, with its incarnation.
    fn roster(&self, members: &[usize]) -> Roster {
        let mut roster: Roster = (members.iter())
            .map(|&m| (m, self.fresh.get(&m).map(|f| f.incarnation)))
            .collect();
        roster.sort_unstable();
        roster.dedup();
        roster
    }

    /// Whether the delivery being made restores list `i` over `roster`.
    fn restores(&self, i: usize, roster: &Roster) -> bool {
        self.restoring.iter().any(|(l, r)| *l == i && r == roster)
    }

    /// The delivery being made served an answer it selected, or a list's restored freshness.
    fn serve(&mut self) {
        if let Some(Delivering::Running { served }) = &mut self.delivering {
            *served = true;
        }
    }

    /// The delivery being made has ended: nothing installs any more.
    fn end_installing(&mut self) {
        self.installing.clear();
        self.installed.clear();
        self.refusing.clear();
        self.restoring.clear();
    }
}

impl<D: DataSource> Runner<D> {
    /// The host marks the person's acts where only a person can begin them (`Event::Act`, and
    /// `Event::ActEnd` at each act's end; LLP 1123 D6): the session keeps one budget of
    /// [`BOUND`] corrections, full from now, which only an identified independent input renews.
    pub fn mark_inputs(&mut self, on: bool) {
        let was = std::mem::replace(&mut self.geometry.marked, on);
        self.geometry.left = BOUND;
        // Seed the freshness only as the budget begins: once it runs, an answer shown may be
        // measured for other arguments than its row asks
        if on == was {
            return;
        }
        let g = &mut self.geometry;
        (g.owed, g.refused) = (false, false);
        g.fresh.clear();
        g.latched_lists.clear();
        if !on {
            return;
        }
        self.geometry.published_at = self.facts_layouts();
        // Publish each geometry answer shown now for the arguments it answers, a baked stand-in's
        // included; a list asks nothing itself, and its freshness is its members'
        for i in 0..self.resources.len() {
            let source = self.plan.str(self.resource_row(i).source);
            let state = self.resources[i].state.as_ref();
            let Some(state) = state.filter(|_| facts::is_geometry(source) && !self.is_family(i))
            else {
                continue;
            };
            let g = &mut self.geometry;
            g.incarnations += 1;
            let published = (!state.placeholder).then(|| Published {
                args: state.answered_args().to_vec(),
                value: state.value.clone(),
            });
            let mut fresh = Fresh {
                incarnation: g.incarnations,
                published,
                asked: state.args.clone(),
                revision: 0,
                latched: false,
                refused: None,
            };
            fresh.latched = !answers(state) || !fresh.publishes(&state.args);
            g.fresh.insert(i, fresh);
        }
        // A list that is not current now stays so until a delivery restores it
        for i in self.geometry_lists() {
            if !self.members_current(i) {
                self.geometry.latched_lists.insert(i);
            }
        }
        self.geometry.owed = !self.owed_deliveries().is_empty();
    }

    /// An identified independent input: a person's act ended, or a named action ran. The
    /// budget is full again, and a comparison a refusal left is owed. Only a delivery reads the
    /// budget, after the input's own layout, so the renewal covers that layout.
    pub(super) fn renew_geometry(&mut self) {
        let g = &mut self.geometry;
        if g.marked {
            (g.left, g.said) = (BOUND, false);
            g.owed |= std::mem::take(&mut g.refused);
        }
    }

    /// Run `f`, a person's act's own dispatch, whose commit does not renew the budget: the
    /// act's completion does, after the act's work has landed.
    pub(super) fn in_act<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let was = std::mem::replace(&mut self.geometry.in_act, true);
        let out = f(self);
        self.geometry.in_act = was;
        out
    }

    /// Whether the budget is on and spent: a delivery publishes nothing until an identified
    /// independent input renews it.
    pub fn geometry_spent(&self) -> bool {
        self.geometry.marked && self.geometry.left == 0
    }

    /// Whether the work running carries an identified independent input's lineage (a person's
    /// act's own dispatch, or work traced to one or to the boot), which a command it issues
    /// carries to the host.
    pub(super) fn issued_with_lineage(&self) -> bool {
        self.cause().independent()
    }

    /// A commit begins: nothing applied outside it counts as its own, and the freshness now is
    /// what its own is compared with and what a refusal restores.
    pub(super) fn begin_geometry(&mut self) {
        self.geometry.applied = None;
        self.geometry.asked_now.clear();
        self.geometry.before = self.geometry.marked.then(|| Before {
            owed: self.owed_deliveries(),
            fresh: self.geometry.fresh.clone(),
            latched_lists: self.geometry.latched_lists.clone(),
        });
    }

    /// A commit's kernel receipt, before the commit stands, read under that commit's own
    /// cause: a cause the runner puts back before the commit concludes (a reply's, a stream
    /// message's) is not the one its renewal reads.
    pub(super) fn note_receipt(&mut self, receipt: &CommitReceipt) {
        let independent = self.cause().independent();
        let in_act = self.geometry.in_act;
        let applied = self.geometry.applied.get_or_insert(Applied {
            moved: false,
            independent,
            in_act,
        });
        applied.moved |= receipt.layout_invalidated;
    }

    /// The commit being made stood, or not. A refused one puts back the freshness it changed.
    /// One that stood leaves the freshness its rows now show ([`Self::conclude_freshness`]),
    /// and a delivery it owes that was not owed when it began is compared at the next refresh.
    /// Traced to an identified independent input or the boot (a reply, a timer), it renews the
    /// budget when its own commit invalidated layout or owes such a delivery; the act's own
    /// dispatch does not. A delivery's own commit records how it concluded.
    pub(super) fn conclude_geometry(&mut self, stood: bool) {
        let applied = self.geometry.applied.take();
        let before = self.geometry.before.take();
        let served = match self.geometry.delivering {
            Some(Delivering::Running { served }) => Some(served),
            _ => None,
        };
        if !stood {
            let g = &mut self.geometry;
            if served.is_some() {
                g.delivering = Some(Delivering::Refused);
                g.end_installing();
            }
            if let Some(b) = before {
                (g.fresh, g.latched_lists) = (b.fresh, b.latched_lists);
            }
            return;
        }
        let Some(before) = before else {
            return;
        };
        let published = self.conclude_freshness();
        if let Some(served) = served {
            self.geometry.delivering = Some(Delivering::Stood(served || published > 0));
        }
        let owes_anew = !self.owed_deliveries().is_subset(&before.owed);
        self.geometry.owed |= owes_anew;
        let Some(a) = applied.filter(|a| a.independent && !a.in_act) else {
            return;
        };
        if a.moved || owes_anew {
            self.renew_geometry();
        }
    }

    /// The freshness a commit that stood leaves, read from what its rows ask and show. A row
    /// the delivery's own commit installed is published for the arguments its candidate was
    /// measured for; any other row that sleeps or asks other arguments than its answer's goes
    /// non-current until a delivery publishes for it, and a member that left is forgotten. A
    /// latched list is restored when the delivery compared the members it lists now and each is
    /// current; a list with a member that is not latches. Ends the delivery's installing, so a
    /// commit that recovers from its refusal serves held answers. Returns what it published.
    fn conclude_freshness(&mut self) -> u32 {
        let restoring = std::mem::take(&mut self.geometry.restoring);
        let mut published = 0;
        let rows: Vec<usize> = self.geometry.fresh.keys().copied().collect();
        for i in rows {
            let Some(state) = self.resources[i].state.as_ref() else {
                self.geometry.fresh.remove(&i);
                continue;
            };
            let g = &mut self.geometry;
            let installed = g.installs(i, &state.args);
            let refusal = (g.refusing.contains(&i))
                .then(|| g.candidate(i, &state.args))
                .flatten()
                .map(|c| Refusal {
                    args: state.args.clone(),
                    value: g.installing[c].value.clone(),
                    at: g.read_at,
                });
            let asked = g.asked_now.contains(&i);
            let f = g.fresh.get_mut(&i).expect("listed");
            // The refusal it served stands until it takes an answer or is asked again without one
            if refusal.is_some() || asked || installed {
                f.refused = refusal;
            }
            // What it shows of the delivery is its publication, kept across idleness too
            if installed {
                let value = state.value.clone();
                f.published = Some(Published {
                    args: state.args.clone(),
                    value,
                });
                g.answered.insert(i, g.read_at);
            }
            if installed && answers(state) {
                f.latched = false;
                published += 1;
            } else if !answers(state) || !f.publishes(&state.args) {
                f.latched = true;
            }
            if !equivalent_all(&f.asked, &state.args) {
                f.asked = state.args.clone();
                f.revision += 1;
            }
        }
        // (the lists read their members' freshness as it stands now)
        self.geometry.end_installing();
        self.geometry.asked_now.clear();
        for i in self.geometry_lists() {
            let roster = self.geometry.roster(&self.listed(i));
            let all = self.members_current(i);
            let g = &mut self.geometry;
            if !all {
                g.latched_lists.insert(i);
            } else if restoring.iter().any(|(l, r)| *l == i && *r == roster) {
                published += u32::from(g.latched_lists.remove(&i));
            }
        }
        published
    }

    /// The counted deliveries owed in the committed state: an idle row owes none until it wakes.
    fn owed_deliveries(&self) -> BTreeSet<Owed> {
        let g = &self.geometry;
        let awake = |i: usize| self.resources[i].state.as_ref().is_some_and(|s| !s.asleep);
        let rows = (g.fresh.iter())
            .filter(|&(&i, f)| f.latched && awake(i))
            .map(|(&i, f)| Owed::Row(i, f.incarnation, f.revision));
        let lists = (g.latched_lists.iter()).map(|&i| Owed::List(i, g.roster(&self.listed(i))));
        rows.chain(lists).collect()
    }

    /// The members list `i` lists now.
    fn listed(&self, i: usize) -> Vec<usize> {
        (0..self.resources.len())
            .filter(|&m| self.member(m).is_some_and(|x| x.family == i && !x.gone))
            .collect()
    }

    /// The lists of geometry facts.
    fn geometry_lists(&self) -> Vec<usize> {
        let source = |i| self.plan.str(self.resource_row(i).source);
        (0..self.resources.len())
            .filter(|&i| self.is_family(i) && facts::is_geometry(source(i)))
            .collect()
    }

    /// Whether every member list `i` lists is current.
    fn members_current(&self, i: usize) -> bool {
        self.listed(i).iter().all(|&m| {
            let state = self.resources[m].state.as_ref();
            state.is_some_and(|s| self.is_current(m, Some(s), &s.args))
        })
    }

    /// Whether geometry row `i`, showing `state`, answers `now` under the budget: an answer
    /// published for these arguments with no retarget, sleep or wake since, or the answer the
    /// delivery being made installs for them. `None` where the budget is off or `i` is not a
    /// geometry row it has asked.
    pub(super) fn geometry_current(
        &self,
        i: usize,
        state: Option<&ResourceState>,
        now: &[Value],
    ) -> Option<bool> {
        let g = &self.geometry;
        let f = g.fresh.get(&i).filter(|_| g.marked)?;
        let installing = g.installs(i, now);
        Some(state.is_some_and(answers) && (installing || !f.latched && f.publishes(now)))
    }

    /// A geometry list's `current`, `all` its members' own over `roster`: under the budget a
    /// list that went non-current stays so until a counted delivery restores it, which happens
    /// in that delivery's own commit when it compared these members.
    pub(super) fn list_current(&self, i: usize, roster: &[usize], all: bool) -> bool {
        let g = &self.geometry;
        if !all || !g.marked || !g.latched_lists.contains(&i) {
            return all;
        }
        g.restores(i, &g.roster(roster))
    }

    /// [`Self::list_current`] as a settlement reads it, exposing it to logic: a latched list read
    /// current there is the delivery's restoration reaching logic, which it is charged for.
    pub(super) fn settle_list_current(&mut self, i: usize, roster: &[usize], all: bool) -> bool {
        let current = self.list_current(i, roster, all);
        if current && self.geometry.latched_lists.contains(&i) {
            self.geometry.serve();
        }
        current
    }

    /// Geometry row `i` is gone: a new row at its index starts fresh. (A list is declared at the
    /// root only, so its row is never recycled.)
    pub(super) fn forget_geometry_row(&mut self, i: usize) {
        self.geometry.fresh.remove(&i);
        self.geometry.installed.remove(&i);
    }

    /// Whether the runner answers `source` however ready the data source is: a source it owns,
    /// or under the budget a geometry fact, whose every answer after the boot reaches logic
    /// through the counted delivery and never from the bake.
    pub(super) fn answers_unready(&self, source: &str) -> bool {
        exact_plan::runner_owned_source(source)
            || self.geometry.marked && facts::is_geometry(source)
    }

    /// The answer row `i` shows as `state`, with the arguments it answers, which a checkpoint
    /// or a reload saves: under the budget a geometry row's last publication, and nothing for a
    /// reader no delivery has measured.
    pub(super) fn saved_answer(
        &self,
        i: usize,
        state: &ResourceState,
    ) -> Option<(Vec<Value>, Value)> {
        let answer = |args: &[Value], value: &Held| (args.to_vec(), value.get(&self.plan).clone());
        match self.geometry.fresh.get(&i).filter(|_| self.geometry.marked) {
            Some(f) => (f.published.as_ref()).map(|p| answer(&p.args, &p.value)),
            None => Some(answer(&state.args, &state.value)),
        }
    }

    /// What geometry resource `i` reads now, as the shape it declares. Its `generation` is the
    /// number of the layout it reads, the kernel's or the page's ([`Runner::count_page_layout`]).
    pub(super) fn geometry_answer(&mut self, i: usize, args: &[Value]) -> Result<Value, DataError> {
        if self.geometry.marked {
            return self.held_geometry(i, args);
        }
        let generation = self.facts_layouts();
        self.geometry.answered.insert(i, generation);
        self.geometry_answer_at(i, args, generation)
    }

    /// [`Self::geometry_answer`] under the budget: every measurement after the boot reaches
    /// logic through the counted delivery. The delivery's own commit installs the answer it
    /// selected for this row's incarnation and these arguments; any other settlement serves the
    /// answer last published, and a reader mounted after the budget began reads unavailable
    /// until a delivery measures it.
    fn held_geometry(&mut self, i: usize, args: &[Value]) -> Result<Value, DataError> {
        let g = &mut self.geometry;
        let f = g.fresh.entry(i).or_insert_with(|| {
            g.incarnations += 1;
            Fresh {
                incarnation: g.incarnations,
                published: None,
                asked: args.to_vec(),
                revision: 0,
                latched: true,
                refused: None,
            }
        });
        let published = (f.published.as_ref()).map(|p| p.value.get(&self.plan).clone());
        g.asked_now.insert(i);
        let selected = g.candidate(i, args).map(|c| g.installing[c].value.clone());
        // An answer the settlement's shape check refuses never shows, so it installs nothing;
        // it reaches logic all the same as the resource's failure, as a refused measurement can,
        // so serving either is charged
        let shows = |r: &Self, value: &Value| r.check_shape(i, value).is_ok();
        match selected {
            Some(Ok(value)) => {
                let shown = shows(self, &value);
                let g = &mut self.geometry;
                g.serve();
                if shown {
                    g.installed.insert(i);
                    g.refusing.remove(&i);
                } else {
                    g.installed.remove(&i);
                    g.refusing.insert(i);
                }
                return Ok(value);
            }
            Some(Err(e)) => {
                let g = &mut self.geometry;
                g.serve();
                g.installed.remove(&i);
                g.refusing.insert(i);
                return Err(e);
            }
            None => {
                self.geometry.installed.remove(&i);
                self.geometry.refusing.remove(&i);
            }
        }
        if let Some(value) = published {
            return Ok(value);
        }
        let row = self.resource_row(i);
        let source = self.plan.str(row.source);
        let unmeasured = facts::unmeasured(source, self.geometry.published_at);
        facts::project(&self.plan, row.ty, &unmeasured, source)
    }

    fn geometry_answer_at(
        &self,
        i: usize,
        args: &[Value],
        generation: u64,
    ) -> Result<Value, DataError> {
        let row = self.resource_row(i);
        let source = self.plan.str(row.source);
        let fact: Fact = match (facts::query(source, args)?, self.page_box()) {
            (Query::Geometry { id, space, .. }, Some(read)) => {
                facts::page_geometry(&self.kernel, &id, &space, generation, read)
            }
            (
                Query::Geometry {
                    id,
                    space,
                    inactive,
                },
                None,
            ) => facts::geometry(&self.kernel, &id, &space, inactive, generation),
            (Query::Chain { id }, _) => facts::chain(&self.kernel, &id, generation),
            (Query::Unsettled, _) => facts::unsettled(&self.kernel, generation),
        };
        facts::project(&self.plan, row.ty, &fact, source)
    }

    /// After a layout: answer again, in one commit, every geometry resource whose answer the
    /// layout changed, for [`Runner::refresh_geometry`]. `None` when no layout came since the
    /// last delivery, when nothing changed, or when the chain reached [`BOUND`]. A band or
    /// margins reported since the last layout reach the facts with the frames the next layout
    /// makes, never with the last one's. An idle resource is asked nothing, as a refresh asks it
    /// nothing; one whose answer is refused is asked again, so its commit says why.
    pub(super) fn deliver_geometry(&mut self) -> Result<Option<CommitReceipt>, RunnerError> {
        if self.geometry.marked {
            return self.deliver_budgeted();
        }
        let layouts = self.facts_layouts();
        if layouts == self.geometry.read_at {
            self.geometry.committed = false;
            return Ok(None);
        }
        self.geometry.read_at = layouts;
        // Start a chain at a layout no delivery's commit made: an external change, or the first
        if !std::mem::take(&mut self.geometry.committed) {
            self.geometry.chain = 0;
            self.geometry.said = false;
        }
        let changed = self.changed_geometry(layouts);
        if changed.is_empty() {
            return Ok(None);
        }
        if self.geometry.chain >= BOUND {
            if self.live.admitted && !std::mem::replace(&mut self.geometry.said, true) {
                self.alert(self.geometry_feedback(&changed));
            }
            return Ok(None);
        }
        self.geometry.chain += 1;
        let result = self.recommit(changed, "geometry");
        self.geometry.committed = matches!(result, Ok(Some(_)));
        result
    }

    /// [`Self::deliver_geometry`] under the session's one budget: a comparison is made at a new
    /// layout or where one is owed; at a spent budget it is held, owed, and alerted once.
    fn deliver_budgeted(&mut self) -> Result<Option<CommitReceipt>, RunnerError> {
        let layouts = self.facts_layouts();
        let g = &mut self.geometry;
        if layouts == g.read_at && !g.owed {
            return Ok(None);
        }
        g.read_at = layouts;
        // This comparison supersedes any refused before it.
        g.refused = false;
        let (candidates, lists) = self.candidates(layouts);
        let g = &mut self.geometry;
        if candidates.is_empty() && lists.is_empty() {
            g.owed = false;
            return Ok(None);
        }
        let rows = candidates.iter().map(|c| c.row);
        let which: Vec<usize> = rows.chain(lists.iter().map(|l| l.0)).collect();
        if g.left == 0 {
            g.owed = true;
            if self.live.admitted && !std::mem::replace(&mut self.geometry.said, true) {
                self.alert(self.geometry_feedback(&which));
            }
            return Ok(None);
        }
        // Only the delivery's own commit publishes, and only what it installs. A refused one is
        // said by its refusal and compared again at the next layout or renewal. One that stands
        // is charged when an answer it selected reached logic, whatever its commit then did with
        // the row: a candidate asleep before its ask charges nothing, one asked anew after it
        // was served does.
        g.owed = false;
        (g.installing, g.restoring) = (candidates, lists);
        g.delivering = Some(Delivering::Running { served: false });
        let result = self.recommit(which, "geometry");
        let g = &mut self.geometry;
        g.end_installing();
        match g.delivering.take() {
            Some(Delivering::Stood(false)) => {}
            Some(Delivering::Stood(true)) => {
                g.left -= 1;
                g.published_at = layouts;
            }
            _ => g.refused = true,
        }
        result
    }

    /// The deliveries owed at `layouts`: each awake geometry row whose answer for what it asks
    /// differs from the one it shows, or that a retarget, a sleep or a first read latched, an
    /// unchanged answer included, each measured now; and each latched list whose members are
    /// all current again or selected, none included, with those members. A refused measurement
    /// is selected too, so its commit says why.
    fn candidates(&self, layouts: u64) -> (Vec<Candidate>, Vec<(usize, Roster)>) {
        let rows = (self.geometry.fresh.iter()).filter_map(|(&i, f)| {
            let state = self.resources[i].state.as_ref().filter(|s| !s.asleep)?;
            let at = self.geometry.answered.get(&i).copied().unwrap_or(layouts);
            let changed = f.latched
                || f.refused.is_some()
                || (self.geometry_answer_at(i, &state.args, at))
                    .map_or(true, |now| &now != state.value.get(&self.plan));
            let value = self.geometry_answer_at(i, &state.args, layouts);
            let again = (f.refused.as_ref()).is_some_and(|r| {
                equivalent_all(&r.args, &state.args)
                    && r.value == self.geometry_answer_at(i, &state.args, r.at)
            });
            (changed && !again).then(|| Candidate {
                row: i,
                incarnation: f.incarnation,
                args: state.args.clone(),
                value,
            })
        });
        let mut rows: Vec<Candidate> = rows.collect();
        rows.sort_by_key(|c| c.row);
        let lists = (self.geometry.latched_lists.iter().copied()).filter_map(|i| {
            let listed = self.listed(i);
            let all = listed.iter().all(|&m| {
                let state = self.resources[m].state.as_ref();
                rows.iter().any(|c| c.row == m)
                    || state.is_some_and(|s| self.is_current(m, Some(s), &s.args))
            });
            all.then(|| (i, self.geometry.roster(&listed)))
        });
        let lists = lists.collect();
        (rows, lists)
    }

    /// The geometry resources whose answer `layouts` changed.
    fn changed_geometry(&self, layouts: u64) -> Vec<usize> {
        (0..self.resources.len())
            .filter(|&i| facts::is_geometry(self.plan.str(self.resource_row(i).source)))
            .filter(|&i| {
                let Some(state) = self.resources[i].state.as_ref() else {
                    return false;
                };
                if state.asleep || state.placeholder {
                    return false;
                }
                let at = self.geometry.answered.get(&i).copied();
                let now = self.geometry_answer_at(i, &state.args, at.unwrap_or(layouts));
                now.map_or(true, |now| &now != state.value.get(&self.plan))
            })
            .collect()
    }

    /// Count a layout of a page that lays out and whose kernel does not (the web's wasm target),
    /// which calls [`Runner::refresh_geometry`] after each: the facts number their answers by
    /// these, as by the kernel's layouts elsewhere.
    pub(super) fn count_page_layout(&mut self) {
        if self.page_box().is_some() {
            self.geometry.page_layouts += 1;
        }
    }

    /// The layouts the facts read: the page's where it lays out, else the kernel's.
    fn facts_layouts(&self) -> u64 {
        match self.page_box() {
            Some(_) => self.geometry.page_layouts,
            None => self.kernel.layouts(),
        }
    }

    fn page_box(&self) -> Option<crate::geometry::PageBoxRead> {
        self.links.geometry.and_then(|g| g.page_box)
    }

    /// `geometry-feedback`: what moved after each answer, and what to do about it.
    fn geometry_feedback(&self, changed: &[usize]) -> String {
        let names: Vec<String> = changed
            .iter()
            .map(|&i| format!("`{}`", self.plan.str(self.resource_row(i).name)))
            .collect();
        let names = names.join(", ");
        match self.geometry.marked {
            true => format!(
                "geometry-feedback: the session's {BOUND} geometry corrections are spent, so {names} hold their last answers until the next identified independent input. A branch on a geometry fact that moves the box it reads spends them (LLP 1123 D6)"
            ),
            false => format!(
                "geometry-feedback: {names} changed after each of {BOUND} commits that answered them again, so what they read moves with their answers; they hold their last answers until a layout with another cause. Keep a branch on a geometry fact from moving the box it reads (LLP 1123 D6)"
            ),
        }
    }
}
