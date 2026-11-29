//! Kept answers (LLP 1027 D4, as ruled 2026-09-03): a store-reading
//! resource's last fresh answer, persisted beside the app's secrets under
//! [`Store::KEPT`] so the next launch's first frame shows it before the
//! data source is ready — a TypeScript module its host loads after first
//! pixel — and the runner asks again at `data_ready`.
//!
//! Kept as the identifying arguments' canonical list followed by the answer's
//! canonical bytes, each decoded as it was encoded; a kept answer whose arguments no longer match, whose
//! bytes no longer decode, or whose value no longer fits the declared shape
//! is simply not used, and the compiled empty-store placeholder stands.

use super::provenance::Cause;
use super::{DataSource, ResourceState, Runner, RunnerError};
use crate::store::Store;
use exact_kernel::CommitReceipt;
use exact_plan::Value;

/// The largest kept answer: its identifying arguments' and its value's
/// canonical bytes together. Reading, decoding and shape-checking one this
/// size at boot takes under a millisecond on an iPhone simulator (LLP 1027
/// D4, 2026-10-16): a library a first screen shows, never a feed.
const KEPT_DATA_BYTES: usize = 256 * 1024;
/// The longest kept entry: the data, with the arguments' list header
pub(super) const MAX_KEPT_BYTES: usize = KEPT_DATA_BYTES + 5;
/// The longest the kept entries are together: what a boot reads and
/// decodes in all, on Apple's main thread (about 2 ms for two entries on a
/// loaded iPhone simulator), what a native host keeps on disk beside the
/// app's own files, and, as base64, about 700 K of the characters a web
/// page's `localStorage` shares with the app's secrets and persisted
/// states (LLP 1027 D4, 2026-10-16).
pub(crate) const KEPT_TOTAL_BYTES: usize = 2 * MAX_KEPT_BYTES;

/// Whether answers are kept, and the resources an answer too big to keep was said of, once each
#[derive(Debug, Default)]
pub(super) struct Keeping {
    pub(super) on: bool,
    pub(super) too_big: Vec<usize>,
    /// The resources said to be kept under an argument of this launch's own, once each
    pub(super) of_launch: Vec<usize>,
    /// The kept answers a settlement refused, set waiting or showed once
    /// their identity matched, by resource, with the line that says so:
    /// journaled when its commit stands, so a refusal is never silent. A
    /// line that one shows carries the identity it was kept for, and is
    /// journaled only if the resource still shows that kept answer then.
    pub(super) refused: Vec<(usize, String, Option<Vec<Value>>)>,
    /// Whether a module source declared `kept` keeps its answers (LLP
    /// 1133.015 D4): always, but in a private session.
    pub(super) modules: bool,
}

/// Whether a reload keeps resource `resource`'s kept entry: the runner it
/// replaces kept answers for a resource of that name and source
/// ([`super::Carried::keepers`]).
pub(super) fn compatible_on_reload(
    plan: &exact_plan::Plan,
    carried: &super::Carried,
    resource: &str,
) -> bool {
    plan.resources.iter().any(|r| {
        plan.str(r.name) == resource
            && (carried.keepers.iter()).any(|(n, s)| n == resource && s == plan.str(r.source))
    })
}

/// Whether the plan keeps resource `i`'s answers whatever it reads: a
/// surface record's, a kept module source's, or a reader's whose source
/// waits for the data module ([`waits_for_module`]).
pub(super) fn keeps_answers(plan: &exact_plan::Plan, i: usize) -> bool {
    let row = &plan.resources[i];
    kept_surface(plan, i)
        || kept_module(plan, i)
        || row.reader && waits_for_module(plan, plan.str(row.source))
}

/// Whether resource `i` reads a module's live source declared `"kept":
/// true` (LLP 1133.015 D4): its implementation loads after first pixel
/// whatever the data source, so its last answer is kept as a TypeScript
/// source's is.
pub(super) fn kept_module(plan: &exact_plan::Plan, i: usize) -> bool {
    let source = plan.resources[i].source;
    plan.resources[i].each.len == 0
        && (plan.modules.iter()).any(|m| {
            m.live
                && !m.send
                && plan.sources[m.source.0 as usize].name == source
                && serde_json::from_str::<serde_json::Value>(plan.str(m.substitute))
                    .is_ok_and(|sub| sub["kept"] == true)
        })
}

/// Whether a store reader of `source` waits for the data module at boot,
/// so that the answer it kept stands in until then (LLP 1027 D4): not a
/// runner fact's, which is this launch's own (LLP 1039 D3, LLP 1030 D7),
/// nor a declared source's, which the launch asks at boot, as it never waits
/// for the module (LLP 1162.001 D4).
pub(super) fn waits_for_module(plan: &exact_plan::Plan, source: &str) -> bool {
    !exact_plan::runner_owned_source(source) && plan.fetch_named(source).is_none()
}

/// The kept entries in `names` that no resource of `plan` seeds. A cold
/// boot seeds a first frame only from the kept answers of a surface record,
/// a kept module source, and a row the plan marks `reader` whose source
/// waits for the data module ([`waits_for_module`]). Any other entry (a
/// reader made `transient`, a resource removed, a declared source's) is
/// forgotten on disk, not carried forever. A reload's carried readers are
/// checked for compatibility instead.
pub(super) fn obsolete<'n>(
    plan: &exact_plan::Plan,
    names: impl Iterator<Item = &'n String>,
) -> Vec<String> {
    names
        .filter_map(|name| {
            let resource = name.strip_prefix(Store::KEPT)?;
            (!(0..plan.resources.len()).any(|i| {
                keeps_answers(plan, i)
                    && !plan.resources[i].transient
                    && plan.str(plan.resources[i].name) == resource
            }))
            .then(|| name.clone())
        })
        .collect()
}

/// The kept entries in `names` that belong to a `transient` resource of
/// `plan` (LLP 1156.005 D4): forgotten wherever a snapshot is adopted.
pub(super) fn transient<'n>(
    plan: &exact_plan::Plan,
    names: impl Iterator<Item = &'n String>,
) -> Vec<String> {
    names
        .filter(|name| {
            name.strip_prefix(Store::KEPT).is_some_and(|resource| {
                (plan.resources.iter()).any(|r| r.transient && plan.str(r.name) == resource)
            })
        })
        .cloned()
        .collect()
}

/// Every kept entry in `names`: what an app that keeps no answers
/// forgets (LLP 1069.008.000 D7).
pub(super) fn all<'n>(names: impl Iterator<Item = &'n String>) -> Vec<String> {
    names
        .filter(|name| name.starts_with(Store::KEPT))
        .cloned()
        .collect()
}

/// The store name a resource's kept answer lives under.
pub(super) fn kept_name(resource: &str) -> String {
    let mut name = String::from(Store::KEPT);
    name.push_str(resource);
    name
}

pub(super) fn encode(args: &[Value], value: &Value) -> Vec<u8> {
    let mut w = exact_plan::bytes::Writer::default();
    Value::list(args.to_vec()).encode(&mut w);
    value.encode(&mut w);
    w.into_vec()
}

// Count canonical bytes only as far as the budget permits. Iterators
// borrow children: even an enormous list never allocates a traversal-sized stack.
fn fits(args: &[Value], value: &Value) -> bool {
    let mut remaining = KEPT_DATA_BYTES;
    let mut stack = vec![std::slice::from_ref(value).iter(), args.iter()];
    while let Some(items) = stack.last_mut() {
        let Some(item) = items.next() else {
            stack.pop();
            continue;
        };
        let (bytes, children) = match item {
            Value::Number(_) => (9, None),
            Value::Bool(_) => (2, None),
            s @ exact_plan::str_value!() => {
                let Some(bytes) = s.text().len().checked_add(5) else {
                    return false;
                };
                (bytes, None)
            }
            Value::Unit | Value::Option(None) => (1, None),
            Value::Option(Some(v)) => (1, Some(std::slice::from_ref(v.as_ref()))),
            Value::List(v) | Value::Record(v) => (5, Some(&v[..])),
        };
        let Some(left) = remaining.checked_sub(bytes) else {
            return false;
        };
        remaining = left;
        if let Some(children) = children {
            // Every child uses at least one canonical byte.
            if children.len() > remaining {
                return false;
            }
            stack.push(children.iter());
        }
    }
    true
}

pub(super) fn decode(bytes: &[u8]) -> Option<(Vec<Value>, Value)> {
    if bytes.len() > MAX_KEPT_BYTES {
        return None;
    }
    // Each from its own depth, as it was kept: no envelope costs the answer a level
    let mut r = exact_plan::bytes::Reader::new(bytes);
    let Value::List(args) = Value::decode(&mut r).ok()? else {
        return None;
    };
    let value = Value::decode(&mut r).ok()?;
    r.is_empty().then(|| (args.to_vec(), value))
}

impl<D: DataSource> Runner<D> {
    /// Whether resource `i`'s identifying arguments read a resource of a
    /// source declared in Contract, a list's included, which no kept answer
    /// seeds.
    fn identity_reads_declared(&self, i: usize) -> bool {
        self.identity_reads(i, |r| {
            let source = self.plan.str(self.resource_row(r).source);
            self.plan.fetch_named(source).is_some()
        })
    }

    /// Whether resource `i`'s identifying arguments read, directly or
    /// through derives, a resource `hit` names.
    fn identity_reads(&self, i: usize, hit: impl Fn(usize) -> bool) -> bool {
        use crate::instance::Input;
        self.identity_inputs(
            i,
            |_| true,
            |input| match input {
                Input::Resource(r) | Input::PendingResource(r) | Input::FailedResource(r) => hit(r),
                _ => false,
            },
        )
    }

    /// Whether `visit` returned true for an input that resource `i`'s
    /// identifying arguments the `arg` filter passes read, directly or
    /// through derives; it is not called again once it has.
    pub(super) fn identity_inputs(
        &self,
        i: usize,
        arg: impl Fn(usize) -> bool,
        mut visit: impl FnMut(crate::instance::Input) -> bool,
    ) -> bool {
        use crate::instance::Input;
        let deps = self.sites.deps();
        let row = self.resource_row(i).clone();
        let identity = self.identity_len(i);
        let mut work: Vec<_> = (row.args.iter().take(identity).enumerate())
            .filter(|&(k, _)| arg(k))
            .map(|(_, a)| deps.reads_of(&self.plan, self.plan.arg(a).expr))
            .collect();
        let mut derives = vec![false; self.plan.derives.len()];
        while let Some(reads) = work.pop() {
            for input in deps.inputs(&reads) {
                match input {
                    Input::Derive(d) if !derives[d] => {
                        derives[d] = true;
                        work.push(deps.derives[d].clone());
                    }
                    Input::Derive(_) => {}
                    input if visit(input) => return true,
                    _ => {}
                }
            }
        }
        false
    }

    /// What the first frame shows from the bake until its source is ready
    /// (LLP 1048.003 D6; feed F24: say so in the journal), and each store
    /// reader whose build-time answer a store holding secrets passed over
    /// for its placeholder (LLP 1027 D4, 2026-10-10).
    pub(super) fn journal_build_time(&mut self) {
        let secrets = self.store.opened_with_secrets();
        for i in 0..self.resources.len() {
            let Some(state) = self.resources[i]
                .state
                .as_ref()
                .filter(|_| self.resources[i].stale)
            else {
                continue;
            };
            let name = self.plan.str(self.resource_row(i).name);
            let line = if state.value.is_compiled() {
                super::lines::build_time(name)
            } else if state.placeholder
                && secrets
                && self.resources[i].store_reader
                && self.resource_row(i).initial.len > 0
            {
                super::lines::secrets_unseen(name)
            } else {
                continue;
            };
            self.log(line);
        }
    }

    /// Journal each kept answer the first frame shows. The line names the
    /// declaration, never its identifying values (LLP 1027.005 D3).
    pub(super) fn journal_kept_seeds(&mut self) {
        self.journal_refused();
        for i in 0..self.resources.len() {
            if self.resources[i]
                .state
                .as_ref()
                .is_some_and(|state| state.kept_seed)
            {
                let line = super::lines::kept_shown(self.plan.str(self.resource_row(i).name));
                self.log(line);
            }
        }
    }

    /// Journal the kept answers refused by a settlement that stood: at
    /// boot, and at a later commit before readiness (an identity changed).
    pub(super) fn journal_refused(&mut self) {
        for (i, line, shown) in std::mem::take(&mut self.keeping.refused) {
            let stands =
                |s: &ResourceState| Some(&s.args) == shown.as_ref() && self.holds_kept(i, s);
            if shown.is_none() || self.resources[i].state.as_ref().is_some_and(stands) {
                self.log(line);
            }
        }
    }

    /// The kept answer that may seed resource `i`'s first frame: its
    /// identifying arguments and value, when they still decode, count as
    /// many arguments as the call identifies and fit its shape; otherwise
    /// the refusal is noted for the journal.
    pub(super) fn kept_seed(&mut self, i: usize) -> Option<(Vec<Value>, Value)> {
        let row = self.resource_row(i).clone();
        // @ref LLP 1156.005 D4 — boot forgot any entry kept before it was.
        if row.transient {
            return None;
        }
        let name = self.plan.str(row.name);
        let entry = self.store.kept(&kept_name(name))?;
        let identity = self.identity_len(i);
        let seed = decode(entry).and_then(|(mut args, value)| {
            if kept_surface(&self.plan, i) {
                let surface = crate::surface_record::surface_name(&self.plan, &row)?;
                if args.pop() != Some(crate::surface_record::keep_signature(&self.plan, row.ty)?)
                    || args.as_slice() != [Value::str(surface)]
                {
                    return None;
                }
            }
            (args.len() == identity && self.check_shape(i, &value).is_ok()).then_some((args, value))
        });
        if seed.is_none() {
            let line = super::lines::kept_refused(name, "it no longer decodes or fits");
            self.keeping.refused.push((i, line, None));
            if row.keep {
                self.store.forget_kept(&kept_name(name));
            }
        }
        seed
    }

    /// Before the data module is ready, each row the bake marked `reader`
    /// whose source waits for it ([`waits_for_module`]) is asked again at
    /// `data_ready`, and shows the answer kept from the last launch where it
    /// still fits. A row a page's answer seeded (`seeded`) is left to the
    /// page, whose checkpoint says whether it is asked again
    /// ([`Runner::seed_checkpoint`]). A launch that begins with a presence
    /// secret locked or pending shows none (LLP 1133.010 D5): a kept answer
    /// is the account's content, and the person has not passed the check yet.
    pub(super) fn seed_kept(&mut self, seeded: &[bool]) {
        let locked = self.store.opened_locked();
        if locked {
            self.log("kept answers not shown: the launch begins with a presence secret locked (LLP 1133.010 D5)");
        }
        for (i, &taken) in seeded.iter().enumerate() {
            let row = self.resource_row(i);
            if taken || !row.reader || !waits_for_module(&self.plan, self.plan.str(row.source)) {
                continue;
            }
            self.resources[i].stale = true;
            if self.resources[i].state.is_some() || locked {
                continue;
            }
            if let Some((args, value)) = self.kept_seed(i) {
                self.resources[i].state = Some(ResourceState {
                    inspection_generation: 0,
                    args,
                    value: crate::held::Held::new(value),
                    store_revision: self.store.revision(),
                    placeholder: false,
                    kept_seed: true,
                    from_page: false,
                    answered_for: None,
                    asleep: false,
                    slept: false,
                    origin: 0,
                });
            }
        }
    }

    /// The first frame's kept answers: a store reader's while the data
    /// source is not ready, and a kept module source's always.
    pub(super) fn seed_at_boot(&mut self, seeded: &[bool], ready: bool, private: bool) {
        if !ready {
            self.seed_kept(seeded);
        }
        self.seed_kept_modules(private);
        if !private && !self.store.opened_locked() {
            for i in 0..self.plan.resources.len() {
                if !kept_surface(&self.plan, i) || self.resources[i].state.is_some() {
                    continue;
                }
                if let Some((args, value)) = self.kept_seed(i) {
                    self.resources[i].state = Some(ResourceState {
                        inspection_generation: 0,
                        args,
                        value: crate::held::Held::new(value),
                        store_revision: self.store.revision(),
                        placeholder: false,
                        kept_seed: true,
                        from_page: false,
                        answered_for: None,
                        asleep: false,
                        slept: false,
                        origin: 0,
                    });
                }
            }
        }
    }

    /// Each resource reading a kept module source (LLP 1133.015 D4) shows
    /// the answer kept from the last launch where it still fits, and is
    /// asked again ([`Runner::ask_at_launch`]). The seed is provisional, as
    /// any kept answer is. A private session keeps none.
    pub(super) fn seed_kept_modules(&mut self, private: bool) {
        self.keeping.modules = !private;
        if private || self.store.opened_locked() {
            return;
        }
        for i in 0..self.plan.resources.len() {
            if !kept_module(&self.plan, i) || self.resources[i].state.is_some() {
                continue;
            }
            let Some((args, value)) = self.kept_seed(i) else {
                continue;
            };
            self.resources[i].state = Some(ResourceState {
                inspection_generation: 0,
                args,
                value: crate::held::Held::new(value),
                store_revision: self.store.revision(),
                placeholder: false,
                kept_seed: true,
                from_page: false,
                answered_for: None,
                asleep: false,
                slept: false,
                origin: 0,
            });
            self.ask_at_launch(i);
        }
    }

    /// Keep a store-reading resource's fresh answer for the next boot's
    /// first frame (LLP 1027 D4), when this source may not be ready then.
    pub(super) fn keep_answer(&mut self, i: usize, args: &[Value], value: &Value) {
        // An element of a resource over a list is the launch's to ask, and
        // so is an instance's request (LLP 1035.005.004 D8).
        if self.member(i).is_some() || self.owned_row(i).is_some() {
            return;
        }
        self.answered_waiting(i, args, false);
        let surface = self.keeping.modules
            && kept_surface(&self.plan, i)
            && crate::surface_record::surface_name(&self.plan, self.resource_row(i))
                .is_some_and(|name| self.surface_records.contains_key(name));
        let module = surface || self.keeping.modules && kept_module(&self.plan, i);
        if !module && (!self.keeping.on || !self.resources[i].store_reader)
            || self.resource_row(i).transient
        {
            return;
        }
        // @ref LLP 1039 D3 / LLP 1030 D7 — a runner fact's answer is never
        // kept, but a surface record's (`kept_surface`).
        // @ref LLP 1162.001 D4 — nor is a declared source's, nor one whose
        // identifying arguments read a declared resource, a kept module
        // source's included: a launch with no rendered page starts the
        // declared resource on its placeholder, so such a kept answer would
        // not fit (LLP 1027.005 D3), and an older one is forgotten.
        if !surface && !waits_for_module(&self.plan, self.plan.str(self.resource_row(i).source)) {
            return;
        }
        if !surface && self.identity_reads_declared(i) {
            self.answered_waiting(i, args, true);
            self.store
                .forget_kept(&kept_name(self.plan.str(self.resource_row(i).name)));
            return;
        }
        // @ref LLP 1027.005 D6 — context reaches the source but does not
        // enter the kept entry or its budget.
        let row = self.resource_row(i).clone();
        let args = &args[..self.identity_len(i)];
        // The record the module published, without the host's own members
        // (`presented`, LLP 1009 D9): those are this launch's.
        let published;
        let value = if surface {
            let record = crate::surface_record::surface_name(&self.plan, &row)
                .and_then(|name| self.surface_records.get(name));
            let Some(Ok(v)) = record
                .map(|text| crate::surface_record::decode_published(&self.plan, row.ty, text))
            else {
                return;
            };
            published = v;
            &published
        } else {
            value
        };
        let surface_args;
        let args = if surface {
            let Some(signature) = crate::surface_record::keep_signature(&self.plan, row.ty) else {
                return;
            };
            surface_args = [args.to_vec(), vec![signature]].concat();
            surface_args.as_slice()
        } else {
            args
        };
        let name = kept_name(self.plan.str(row.name));
        if !fits(args, value) {
            // An older answer kept for it would show stale at the next launch: forget it (with the commit), and
            // say so once
            self.answered_waiting(i, args, true);
            self.store.forget_kept(&name);
            if !self.keeping.too_big.contains(&i) {
                self.keeping.too_big.push(i);
                let line = format!(
                    "too big to keep: resource `{}` answered with more than {KEPT_DATA_BYTES} bytes ({kib} KiB) counting its identifying arguments, so the next launch cannot show this answer before the resource answers again. To show it at launch, keep the answer and its identifying arguments under {kib} KiB: move what the first screen does not need into another resource, and pass large inputs that do not identify the answer (a token, a time) after `with`, which are not counted; an input that identifies it stays in the call, or becomes a smaller key (LLP 1027 D4)",
                    self.plan.str(row.name),
                    kib = KEPT_DATA_BYTES / 1024,
                );
                self.log(line);
            }
            return;
        }
        self.say_of_launch(i, args);
        self.answered_waiting(i, args, true);
        let entry = encode(args, value);
        self.make_room(&name, entry.len());
        self.store.keep(&name, entry);
    }

    /// Forget other kept answers, the longest first, until `len` more bytes
    /// under `name` keep the entries within [`KEPT_TOTAL_BYTES`]: a kept
    /// answer is a cache, which its resource fills again when it answers.
    fn make_room(&mut self, name: &str, len: usize) {
        let mut others: Vec<(String, usize)> = self
            .store
            .kept_lengths()
            .into_iter()
            .filter(|(other, _)| other != name)
            .collect();
        let mut total = len + others.iter().map(|(_, n)| n).sum::<usize>();
        others.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
        for (other, n) in others {
            if total <= KEPT_TOTAL_BYTES {
                break;
            }
            total -= n;
            self.store.forget_kept(&other);
            let other = &other[Store::KEPT.len()..];
            let kept = &name[Store::KEPT.len()..];
            let line = format!(
                "kept answers are at most {} KiB together: forgot `{other}`'s kept answer to keep `{kept}`'s, so the next launch shows `{other}`'s placeholder until it answers (LLP 1027 D4)",
                KEPT_TOTAL_BYTES / 1024,
            );
            self.log(line);
        }
    }

    /// Say once that resource `i` is kept under an identifying argument of
    /// this launch's own, so the next launch never matches it (LLP
    /// 1027.005): one that reads an `exactTime()` resource and is its
    /// `epochAtZero` or `seed` as they are. The compiler names one written
    /// so; this finds one it could not follow. A time made from the clock
    /// (a record's creation, saved) may identify the answer: not said.
    fn say_of_launch(&mut self, i: usize, args: &[Value]) {
        if self.keeping.of_launch.contains(&i) {
            return;
        }
        let epoch = self.time.epoch_at_zero;
        let seed = self.place().seed;
        let Some((k, what)) = args.iter().enumerate().find_map(|(k, arg)| {
            let &Value::Number(v) = arg else { return None };
            let what = if epoch > 0.0 && v == epoch {
                "`epochAtZero`"
            } else if seed > 0.0 && v == seed {
                "`seed`"
            } else {
                return None;
            };
            self.reads_clock(i, k).then_some((k, what))
        }) else {
            return;
        };
        self.keeping.of_launch.push(i);
        let row = self.resource_row(i).clone();
        let line = format!(
            "`{name}`'s kept answer is never shown at launch: its identifying argument {n} is this launch's {what}, which changes every launch. Pass it after `with` (`resource {name} = {source}(…) with …`), which still reaches the source but is not counted (LLP 1027.005)",
            name = self.plan.str(row.name),
            source = self.plan.str(row.source),
            n = k + 1,
        );
        self.log(line);
    }

    /// Whether resource `i`'s argument `k` reads, directly or through
    /// derives, an `exactTime()` resource.
    fn reads_clock(&self, i: usize, k: usize) -> bool {
        use crate::instance::Input;
        let deps = self.sites.deps();
        let Some(arg) = self.resource_row(i).args.iter().nth(k) else {
            return false;
        };
        let mut work = vec![deps.reads_of(&self.plan, self.plan.arg(arg).expr)];
        let mut derives = vec![false; self.plan.derives.len()];
        while let Some(reads) = work.pop() {
            for input in deps.inputs(&reads) {
                match input {
                    Input::Resource(r) | Input::PendingResource(r) | Input::FailedResource(r)
                        if self.plan.str(self.resource_row(r).source) == crate::time::SOURCE =>
                    {
                        return true;
                    }
                    Input::Derive(d) if !derives[d] => {
                        derives[d] = true;
                        work.push(deps.derives[d].clone());
                    }
                    _ => {}
                }
            }
        }
        false
    }

    /// A peer committed to the app's store (LLP 1126.001 WP12). The host
    /// supplies a fresh snapshot; only store readers and persisted slots
    /// are refreshed. Ordinary window state and pure resources stay local.
    pub fn store_changed(
        &mut self,
        snapshot: Vec<(String, Vec<u8>)>,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let was_poisoned = self.poisoned;
        let checkpoint = self.checkpoint();
        let result = self.restore_store(snapshot).and_then(|change| {
            if !change.any {
                return Ok(None);
            }
            if change.read {
                let readers = self.store_readers();
                self.owe(&readers);
                self.refresh_next.extend(readers);
            }
            if self.poisoned {
                return Err(RunnerError::Poisoned);
            }
            self.settle(false)
                .and_then(|_| self.gate_step())
                .and_then(|_| self.update())
                .map(Some)
        });
        self.conclude(checkpoint, &result, was_poisoned);
        self.arm_next(result.is_ok());
        match result {
            Ok(receipt) => {
                if let Some(receipt) = &receipt {
                    self.log_outcome("store changed", &Ok(receipt.clone()), was_poisoned);
                }
                Ok(receipt)
            }
            Err(error) => {
                let refused = Err(error);
                self.log_outcome("store changed", &refused, was_poisoned);
                refused.map(Some)
            }
        }
    }

    /// Adopt a pre-pixel change without asking; `data_ready_after_store`
    /// performs the activation's one settlement, including queued sends.
    pub fn adopt_store(
        &mut self,
        snapshot: Vec<(String, Vec<u8>)>,
    ) -> Result<crate::StoreChange, RunnerError> {
        let was_poisoned = self.poisoned;
        let checkpoint = self.checkpoint();
        let result = self.restore_store(snapshot);
        self.conclude(checkpoint, &result, was_poisoned);
        result
    }

    /// After a cold boot, the kept entries the host has and left out of the
    /// snapshot (past [`Store::KEPT_TOTAL_BYTES`]): those the boot would
    /// have forgotten had they been read are forgotten, which needs no
    /// value. A name the store holds was read, and the boot judged it.
    pub fn forget_unread_kept(&mut self, names: &[String]) {
        let unread = names.iter().filter(|name| self.store.kept(name).is_none());
        let forgotten = match crate::device::keeps_no_answers(self.data.grants()) {
            true => all(unread),
            false => obsolete(&self.plan, unread),
        };
        for name in &forgotten {
            self.store.forget_unread_kept(name);
        }
    }

    fn restore_store(
        &mut self,
        snapshot: Vec<(String, Vec<u8>)>,
    ) -> Result<crate::StoreChange, RunnerError> {
        // Another writer (an older build of the app) may have kept one again.
        let transient = transient(&self.plan, snapshot.iter().map(|(name, _)| name));
        let change = self.store.refresh_snapshot(snapshot);
        for name in &transient {
            self.store.forget_kept(name);
        }
        if !change.any {
            return Ok(change);
        }
        for i in 0..self.slots.len() {
            if self.plan.slots[i].persist == exact_plan::PersistScope::App {
                let initial = self.eval(self.plan.slots[i].init, &[], &[]).map_err(|e| {
                    e.evaluated(|| {
                        crate::RunnerError::state_initializer(
                            self.plan.str(self.plan.slots[i].name),
                        )
                    })
                })?;
                self.slots[i] = self.restore_persisted(i, initial);
            }
        }
        Ok(change)
    }

    /// The resources a change to the store asks again.
    pub(super) fn store_readers(&self) -> Vec<usize> {
        (0..self.resources.len())
            .filter(|&i| {
                self.asks_on_store_change(i)
                    && !exact_plan::runner_owned_source(self.plan.str(self.resource_row(i).source))
            })
            .collect()
    }

    /// The data source is ready — a host loaded its TypeScript module after
    /// the first pixel (LLP 1027 D4): every deferred resource shown
    /// from a placeholder is asked again, and every send made before now
    /// is sent, in one commit. `None` when nothing was waiting, or when the
    /// source is still not ready. Hosts call it once, so a stand-in's
    /// resource is asked here or not at all: that ask never refuses the
    /// commit, and a refusal fails the resource, which `refresh` asks again,
    /// as after a failed reply.
    pub fn data_ready(&mut self) -> Result<Option<CommitReceipt>, RunnerError> {
        self.data_ready_after_store(crate::StoreChange::default())
    }

    /// Activation after adopting a peer's pre-pixel store revision.
    pub fn data_ready_after_store(
        &mut self,
        change: crate::StoreChange,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let result = self.activate(change);
        self.launch.clear();
        result
    }

    /// The asks it makes are the launch's own (`launch`), but for a resource
    /// a refresh already waits to ask.
    fn activate(
        &mut self,
        change: crate::StoreChange,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        if !self.data.ready() {
            self.log("data_ready: the data source is not ready");
            return Ok(None);
        }
        // A pending presence move runs once the source has loaded (LLP
        // 1133.010 D4), so the store's readers see it from this commit on.
        self.presence_ready();
        let readers = if change.read {
            self.store_readers()
        } else {
            Vec::new()
        };
        let stale: Vec<usize> = (0..self.resources.len())
            .filter(|i| self.resources[*i].stale || readers.contains(i))
            .collect();
        let launch: Vec<usize> = (stale.iter().copied())
            .filter(|i| !self.refresh_next.contains(i))
            .collect();
        // Writes made before the source was ready are overlaid from here
        self.resources
            .iter_mut()
            .map(|row| &mut row.overlay)
            .for_each(|o| *o = None);
        let nothing = self.unsent.is_empty()
            && !change.any
            && stale.is_empty()
            && self.writes.records.is_empty();
        if nothing {
            self.boot_asks_activated();
            return Ok(None);
        }
        // What its answers open (a task, a sequence, a mounted component's
        // task) has the authority of the work that waited, and no lineage
        // (LLP 1133.023 D7a).
        let cause = self.ready_cause(&stale, change.any);
        let waiting = stale.clone();
        self.as_activation(cause, change.any, &waiting, |r| {
            r.activate_with(stale, launch)
        })
    }

    /// [`Self::activate`]'s commit, once something waited.
    fn activate_with(
        &mut self,
        stale: Vec<usize>,
        launch: Vec<usize>,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        if self.unsent.is_empty() {
            self.owe(&stale);
            self.launch = launch;
            return (self.reasking(|r| r.commit_again(stale, "data_ready"))).map(Some);
        }
        let what = format!(
            "data_ready ({} asked again, {} sent)",
            stale.len(),
            self.unsent.len()
        );
        let was_poisoned = self.poisoned;
        let checkpoint = self.checkpoint();
        self.launch = launch;
        self.refresh_next.extend(&stale);
        self.owe(&stale);
        let result = if self.poisoned {
            Err(RunnerError::Poisoned)
        } else {
            let (by, later) = self.send_unsent();
            // The gate step joins this settlement as every commit's (LLP
            // 1092 D8; b6 review A2): a gate the sent answers open arms its
            // task, and a key that is no key refuses this commit. Each
            // resource asks under its waiting ask's origin, and each send
            // under its own (LLP 1133.002 D12).
            match self
                .router_change()
                .and_then(|_| self.reasking(|r| r.settle(false)))
                .and_then(|_| self.gate_step())
            {
                Ok(()) => {
                    for (cause, (target, source, args, request)) in by.into_iter().zip(later) {
                        self.as_cause(cause, |r| r.enqueue(target, source, args, request, false));
                    }
                    self.update()
                }
                Err(e) => {
                    self.discard_later(&later);
                    Err(e)
                }
            }
        };
        self.conclude(checkpoint, &result, was_poisoned);
        let dropped = result.is_err() && !self.poisoned;
        // Refused, the sends it asked are not asked again (a host makes one
        // `data_ready`): they are dropped, said in the journal, and their
        // writes end.
        if dropped {
            for (target, ..) in std::mem::take(&mut self.unsent) {
                let name = self.target_name(target);
                self.log(super::lines::unsent_refused(
                    &name,
                    "data_ready was refused",
                ));
                self.end_write(target, None);
            }
            self.sync_pending_flags();
        }
        self.arm_then(result.is_ok());
        self.arm_next(result.is_ok());
        self.log_outcome(&what, &result, was_poisoned);
        // The refusal is in the journal; the commit that ends them, and asks
        // what `data_ready` owed, is the host's to apply, as after a failed
        // reply.
        if dropped {
            self.owe(&stale);
            let what = "the sends a refused data_ready dropped";
            return (self.reasking(|r| r.commit_again(stale, what))).map(Some);
        }
        result.map(Some)
    }

    /// Each waiting send asks its source now, as the action would have,
    /// under the origin and invocation of the commit that made it: an
    /// answer lands in the mutation's slot (its `then` armed, what it
    /// refreshes asked again); a request is returned with them, to go out
    /// under them once the commit stands. The action that made it committed
    /// long ago, so a source's refusal ends that one send, said in the
    /// journal, as a refused reply does — never this commit.
    #[allow(clippy::type_complexity)]
    fn send_unsent(&mut self) -> (Vec<Cause>, Vec<super::Later>) {
        let (mut by, mut later) = (Vec::new(), Vec::new());
        for (target, source, args, cause) in std::mem::take(&mut self.unsent) {
            let sent = later.len();
            self.as_cause(cause, |r| r.send_one(target, source, args, &mut later));
            by.extend(std::iter::repeat_n(cause, later.len() - sent));
        }
        self.sync_pending_flags();
        // Pending until the request goes out with the commit, or is let go.
        for m in later.iter().filter_map(|l| l.0.mutation()) {
            self.pending_mut[m] = true;
        }
        (by, later)
    }

    /// The cause a send made now keeps (`unsent`).
    pub(super) fn sent_by(&self) -> Cause {
        self.cause()
    }

    /// One of [`Self::send_unsent`]'s sends, under its commit's origin. It
    /// is asked as a send made now is (`ask_send`: its owner, its sockets,
    /// its failure), except that a refusal ends this one send, said in the
    /// journal, never the commit.
    fn send_one(
        &mut self,
        target: super::Target,
        source: String,
        args: Vec<Value>,
        later: &mut Vec<super::Later>,
    ) {
        let m = target
            .mutation()
            .expect("a send's target names its mutation");
        // Read before a refusal ends it.
        let write = self.asked_write(target);
        let superseded = self.concluded_after(target);
        let why = match self.ask_send(target, &source, &args, None) {
            Ok(super::queue::Asked::Now(slot, value)) => {
                if self.newest_wins(m) {
                    self.forget_ticket(target);
                }
                // As a reply lands (`reply.rs`): in the instance that sent
                // it, and only as the latest send to conclude.
                if !superseded {
                    self.failed_mut[m] = None;
                    self.land_send(m, slot, value);
                }
                self.landed.push((m, self.cause()));
                for r in self.declared_refreshes(m) {
                    self.force_refresh(r);
                    self.note_reasked(r);
                }
                return;
            }
            Ok(super::queue::Asked::Later(request)) => {
                later.push((target, source, args, request));
                return;
            }
            // `ask_send` set its failure, said why and ended its write.
            Ok(super::queue::Asked::Failed) => None,
            Err(e) => Some(format!("{e:?}")),
        };
        if let Some(why) = why {
            self.log(super::lines::unsent_refused(self.mutation_name(m), &why));
            self.end_write(target, None);
        }
        // The resources it showed in drop it in this commit, and a refusal
        // of the commit does not bring it back.
        self.refused_unsent.push((target, write));
    }
}

/// A public surface reader is the sole host fact allowed a kept launch answer.
pub(super) fn kept_surface(plan: &exact_plan::Plan, i: usize) -> bool {
    let row = &plan.resources[i];
    row.keep
        && !row.transient
        && plan.str(row.source) == crate::surface_record::SOURCE
        && crate::surface_record::surface_name(plan, row)
            .is_some_and(|name| plan.surfaces.iter().any(|s| plan.str(s.name) == name))
}

impl<D: DataSource> Runner<D> {
    pub(super) fn surface_seed_waiting(&self, i: usize) -> bool {
        kept_surface(&self.plan, i)
            && crate::surface_record::surface_name(&self.plan, self.resource_row(i))
                .is_some_and(|name| !self.surface_records.contains_key(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_answer_round_trips_and_a_damaged_one_is_not_used() {
        let args = vec![Value::str("mv"), Value::Number(3.0)];
        let value = Value::record(vec![Value::Bool(true), Value::str("ada")]);
        let bytes = encode(&args, &value);
        let (a, v) = decode(&bytes).unwrap();
        assert_eq!(a, args);
        assert_eq!(v.to_bytes(), value.to_bytes());
        assert!(decode(b"").is_none());
        assert!(decode(&bytes[..bytes.len() - 1]).is_none());
        // An entry kept as hex text, or bytes that are not an arguments list then one answer, is not used
        assert!(decode(b"0500000000|00").is_none());
        let mut trailing = bytes.clone();
        trailing.push(0);
        for not_an_entry in [
            Value::list(args.clone()).to_bytes(),
            [Value::str("mv").to_bytes(), value.to_bytes()].concat(),
            trailing,
        ] {
            assert!(decode(&not_an_entry).is_none());
        }
        // The deepest answer a value may be still decodes: keeping it costs no level
        let mut deep = Value::Number(1.0);
        for _ in 0..64 {
            deep = Value::record(vec![deep]);
        }
        assert!(decode(&encode(&args, &deep)).is_some());
        assert_eq!(kept_name("remembered"), "exact.kept.remembered");
    }

    #[test]
    fn activation_refuses_a_waiting_non_finite_send_without_asking_its_source() {
        use crate::{DataError, Target};
        use exact_kernel::{Kernel, NodeType};
        use exact_plan::{builder::PlanBuilder, TypeKind};

        struct Calls(usize);
        impl DataSource for Calls {
            fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
                self.0 += 1;
                Ok(Value::str("answer"))
            }
        }
        let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        let string = b.primitive(TypeKind::String);
        let optional = b.option(string);
        let none = b.constant(&Value::NONE);
        for name in ["invalid", "valid"] {
            let slot = b.slot(name, optional, none);
            b.mutation(name, slot, string);
        }
        b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
        let mut r = Runner::boot(
            b.finish().unwrap(),
            Calls(0),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        // Exercise activation's boundary independently of the action's check.
        for (m, n) in [f64::INFINITY, 1.0].into_iter().enumerate() {
            r.unsent.push((
                Target::Mutation(m),
                "save".into(),
                vec![Value::Number(n)],
                r.sent_by(),
            ));
        }
        r.data_ready().unwrap();
        assert_eq!(r.data.0, 1);
        assert_eq!(r.mutation_requests(), 1);
        assert_eq!(r.slot("invalid"), Some(&Value::NONE));
        assert_eq!(r.slot("valid"), Some(&Value::some(Value::str("answer"))));
        assert!(!r.has_pending());
        assert!(r.pending_mut.iter().all(|pending| !pending));
        assert!(r.journal().any(|line| line.contains("invalid")
            && line.contains("argument 1 contains a non-finite number")));
    }

    #[test]
    fn size_refusal_matches_the_wire_budget_including_arguments_and_unicode() {
        let values = [
            Value::Unit,
            Value::NONE,
            Value::some(Value::Number(-0.0)),
            Value::Bool(true),
            Value::str("é💬"),
            Value::list(vec![Value::Bool(false), Value::Unit]),
            Value::record(vec![Value::str("field"), Value::Number(2.0)]),
        ];
        for value in &values {
            for args in [&[][..], &values[..]] {
                assert_eq!(
                    fits(args, value),
                    encode(args, value).len() <= MAX_KEPT_BYTES
                );
            }
        }
        // The data budget's edge: with no arguments, a string of the budget less its 5-byte header fits, one more does not.
        let edge = KEPT_DATA_BYTES - 5;
        for size in [edge - 1, edge, edge + 1, 2 * KEPT_DATA_BYTES] {
            let value = Value::str(&"x".repeat(size));
            for args in [&[][..], &values[..]] {
                assert_eq!(
                    fits(args, &value),
                    encode(args, &value).len() <= MAX_KEPT_BYTES
                );
            }
        }
        assert!(!fits(
            &[],
            &Value::list(vec![Value::Unit; KEPT_DATA_BYTES + 1])
        ));
    }
}
