//! One session's boots from the input buffer: prepare, then commit.

use super::*;
use exact_runner::DataSource;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TreeBase {
    Empty,
    Live,
}

pub(super) struct PreparedHost<D: DataSource> {
    pub(super) host: crate::host::Host<D>,
    pub(super) batch: String,
    pub(super) bindings: Option<ibex2::host::Bindings>,
    pub(super) presence: Option<(exact_runner::presence::Backend, Option<String>)>,
    pub(super) hooks: Hooks,
    pub(super) module: bool,
    pub(super) let_go: bool,
    pub(super) carried_from: Option<exact_runner::Carried>,
    pub(super) geometry: crate::host::LaunchGeometry,
}

impl<D: DataSource> Bridge<D> {
    pub(super) fn install_presence(
        &self,
        host: &mut crate::host::Host<D>,
        bindings: Option<&ibex2::host::Bindings>,
        presence: Option<(exact_runner::presence::Backend, Option<String>)>,
    ) {
        let presence = presence.or_else(|| {
            self.links.io.and_then(|io| {
                let grants = host.grants();
                let app_id = host.runner().data_ref().app_id();
                (io.presence)(bindings, &grants, app_id)
            })
        });
        if let Some((backend, keystore)) = presence {
            host.runner_mut().install_presence(backend, keystore);
        }
    }

    pub(super) fn replace_host(&mut self, host: crate::host::Host<D>, batch: String) -> String {
        self.clear_view_bindings();
        let batch = crate::host::Host::ending(self.host.replace(host), batch);
        self.rebind();
        batch
    }

    pub(super) fn commit_candidate_boot(&mut self, candidate: &mut PreparedHost<D>) {
        if let Some(old) = self.host.as_mut() {
            if candidate
                .carried_from
                .as_ref()
                .is_some_and(|c| !c.fresh_state)
            {
                candidate.host.carry_pending_store_writes(old);
            }
        }
        candidate.host.commit_boot();
    }

    pub(super) fn replace_host_plan(
        &mut self,
        mut host: crate::host::Host<D>,
        batch: String,
        carried_from: Option<&exact_runner::Carried>,
    ) -> String {
        if self.host.is_some() && carried_from.is_none_or(|c| c.fresh_state) {
            self.cold_share = None;
            self.launch_facts.shared.clear();
            self.launch_facts.share_id_tokens.clear();
            self.launch_facts.share_ids.clear();
            self.launch_facts.claims = None;
        } else if let Some((claimed, _)) = &self.cold_share {
            // If a carried reload replaced the route table incompatibly and dropped
            // the visit holding a pending acknowledged share, release `cold_share`
            // so `reconcile` frees the inbox lock for redelivery.
            if let Some(id_token) = claimed.share_id_token.as_deref() {
                if !exact_runner::share_ack::has_visit(host.runner(), id_token) {
                    for (tok, _) in &claimed.tokens {
                        host.runner_mut().clear_shared(tok);
                    }
                    exact_runner::share_ack::clear_token(host.runner_mut(), id_token);
                    self.cold_share = None;
                    self.launch_facts.shared.clear();
                    self.launch_facts.share_id_tokens.clear();
                    self.launch_facts.share_ids.clear();
                    self.launch_facts.claims = None;
                }
            }
        }
        self.replace_host(host, batch)
    }

    /// Prepare with candidate delivery facts, without publishing them globally.
    pub fn prepare_plan_with_delivery(
        &mut self,
        len: usize,
        data: D,
        hooks: Hooks,
        width: f32,
        height: f32,
        delivery: Option<exact_runner::Delivery>,
    ) -> u32 {
        self.prepare_plan_carried(
            len,
            data,
            hooks,
            width,
            height,
            delivery,
            None,
            None,
            TreeBase::Live,
        )
    }

    /// A boot returns a complete first frame, including when its runner carries state.
    pub fn boot_plan(&mut self, len: usize, data: D, hooks: Hooks, width: f32, height: f32) -> u32 {
        let len = self.prepare_plan_carried(
            len,
            data,
            hooks,
            width,
            height,
            None,
            None,
            None,
            TreeBase::Empty,
        );
        if self.prepared.is_some() {
            self.commit_plan()
        } else {
            len
        }
    }
    /// Gallery refresh uses a fresh data seam and an empty, disposable store.
    /// Host activation would reset the running app's picked-file roots.
    /// The previewed configuration's JSON is the input buffer's first
    /// `configuration` bytes, none when zero.
    pub fn refresh_entry(&mut self, mut data: D, now: f64, configuration: usize) -> u32 {
        use exact_runner::{Answer, Store};
        if !now.is_finite() {
            return self.refuse("entry refresh date must be finite");
        }
        if configuration > self.input.len() {
            return self.refuse("entry input truncated");
        }
        let Some(host) = &self.host else {
            return self.emit(super::not_booted());
        };
        let plan = host.runner().plan().clone();
        let Some(source) = plan.snapshot_refresh else {
            return self.refuse("not a snapshot entry");
        };
        let signature = plan.source(source);
        let chosen = (configuration > 0).then(|| &self.input[..configuration]);
        let args = match exact_runner::entry::refresh_args(&plan, now, chosen) {
            Ok(args) => args,
            Err(reason) => return self.refuse(&reason),
        };
        data.bind(&plan);
        let mut store = Store::new_linked(data.grants(), [], self.links.runner.grants);
        let answer = exact_runner::time::launching_with(self.launch_facts.clone(), || {
            data.activate()?;
            data.answer(&mut store, plan.str(signature.name), &args)
        });
        let result = match answer {
            Ok(Answer::Now(value)) if value.conforms(&plan, signature.ty) => {
                let mut json = String::new();
                exact_runner::json::typed_json(&plan, signature.ty, &value, &mut json);
                serde_json::json!({"entryRefresh":"timeline", "timeline":serde_json::from_str::<serde_json::Value>(&json).unwrap()})
            }
            Ok(Answer::Now(_)) => {
                return self.refuse("entry refresh does not conform to its timeline type")
            }
            Ok(Answer::Later(request)) => {
                if let Some(token) = request.continuation {
                    data.discard(token);
                }
                serde_json::json!({"entryRefresh":"pending"})
            }
            Err(error) => {
                serde_json::json!({"entryRefresh":"unavailable", "reason":error.to_string()})
            }
        };
        self.emit(result.to_string())
    }
}

impl<D: DataSource> Bridge<D> {
    pub(super) fn boot_fresh(
        &mut self,
        plan: PlanBytes<'_>,
        mut data: D,
        hooks: Hooks,
        width: f32,
        height: f32,
    ) -> Result<String, String> {
        data.set_document_owner(self.document_owner);
        if let Some(compat) = self.compat {
            exact_runner::delivery::refuse_analysis(compat).map_err(str::to_string)?;
        }
        let measurer: Box<dyn TextMeasurer> = match hooks.measure {
            Some(f) => Box::new(
                CallbackMeasurer::of(f, &hooks)
                    .with_field_chrome(self.field_chrome)
                    .with_button_measure(self.button_measure)
                    .with_measure_revision(
                        self.measure_revision
                            .get_or_insert_with(|| Rc::new(std::cell::Cell::new(0)))
                            .clone(),
                    ),
            ),
            None => Box::new(MonospaceMeasurer::default()),
        };
        // The app's bindings, once (LLP 1016 D6; LLP 1018 D6): the secrets it
        // kept are read into a snapshot before the runner boots, so the first
        // frame is a returning user's; the executor thread takes the same
        // bindings for its requests. Build beside any running host: the dev
        // menu may use this fresh-state path to reload the baked plan.
        // A fresh named drive empties leftover secrets before that read.
        // An archive that links no I/O binds nothing (LLP 1047.001).
        crate::watch_sync::startup(data.grants(), data.app_id())?;
        let launch_store = self
            .links
            .io
            .and_then(|io| (io.preloads)())
            .map(|launch| launch.watch_store(&|| false));
        let crate::store::Endowed {
            bindings,
            snapshot,
            unread_kept,
            secrets,
            unbound,
            presence,
        } = match self.links.io {
            Some(io) => (io.endow)(data.grants(), data.app_id(), true),
            None => crate::store::Endowed::none(),
        };
        let mut snapshot = snapshot;
        self.seed_window_state(&mut snapshot);
        let fonts = self.fonts;
        let fonts_ctx = self.fonts_ctx;
        let control_text = self.control_text;
        let native_timers = self.native_timers;
        let wall = self.live_clock;
        let ctx = hooks.ctx;
        let mut launch = self.launch();
        if self.host.is_some() {
            // A fresh reboot of an already-booted host starts without any prior
            // launch's unlanded cold share tokens or claims.
            launch.shared.clear();
            launch.share_id_tokens.clear();
            launch.share_ids.clear();
            launch.claims = None;
        }
        let sequence = self
            .host
            .as_ref()
            .map(|host| host.runner().reboot_sequence());
        match exact_runner::time::launching_with(launch, || {
            Host::boot_stored_after_decode(
                plan,
                data,
                measurer,
                self.launch_layout.clone(),
                self.boot_viewport(width, height),
                sequence.as_ref(),
                snapshot,
                secrets,
                self.compat,
                self.delivery,
                None,
                self.launch.as_deref().unwrap_or("/"),
                self.start_on_frame,
                self.region,
                self.links.clone(),
                fonts.map(|callback| (callback, fonts_ctx)),
                move |runner| {
                    if native_timers {
                        runner.use_native_timers(true);
                        runner.set_live_clock(wall.map(preferences::sampler));
                    }
                    if let Some(callback) = fonts {
                        let stacks = runner.runtime_font_stacks();
                        install_fonts(runner.plan(), &stacks, callback, fonts_ctx);
                    }
                    control_text::prepare(runner, control_text, ctx)
                },
            )
        }) {
            Ok((mut host, batch)) => {
                host.launch_store = launch_store;
                if let Some(why) = unbound {
                    host.log(&format!("{why}; every request is refused"));
                }
                host.runner_mut().forget_unread_kept(&unread_kept);
                self.install_presence(&mut host, bindings.as_ref(), presence);
                host.commit_boot();
                let executor = self.links.io.map(|io| {
                    (io.start)(
                        bindings,
                        &host.grants(),
                        hooks.wake.map(|w| (w, hooks.wake_ctx)),
                    )
                });
                if let Some(executor) = &executor {
                    if let Some(preloads) = &host.preloads {
                        preloads.adopt(&**executor);
                    }
                    if let Some(roots) = host.app_roots() {
                        executor.set_app_roots(roots);
                    }
                    host.listen_io(&**executor, self.document_owner);
                }
                self.presenter_hooks(&mut host, &hooks);
                self.wake = hooks.wake.map(|w| (w, hooks.wake_ctx));
                self.executor = executor;
                self.restore_window.clear();
                if self.host.is_some() {
                    self.cold_share = None;
                    self.launch_facts.shared.clear();
                    self.launch_facts.share_id_tokens.clear();
                    self.launch_facts.share_ids.clear();
                    self.launch_facts.claims = None;
                }
                let batch = self.replace_host(host, batch);
                self.launch_layout.clear_geometry();
                self.parked.clear();
                Ok(batch)
            }
            Err(e) => Err(format!("{e:?}")),
        }
    }
}
