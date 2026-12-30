//! One worker owns the pinned session and both sides of an in-window handoff.
use super::*;
use crate::{host::Request, Host};
use exact_delivery::{host::STABILITY_MS, Error, Generation};
use exact_engine_api::{Engine, Verdict};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(all(
    feature = "signed-network",
    feature = "vulkan-canvas",
    exact_canvas_draw
))]
pub(in crate::desktop) mod drawing;

const CONTRACT: &str = "evolution.json";

pub(super) fn embedded(
    target: &str,
    directory: &Path,
    mut assets: BTreeMap<String, Blob>,
) -> Result<BTreeMap<String, Blob>, String> {
    if package::live_target(target) {
        let receipt = package::blob(EVOLUTION);
        let file = fs::File::open(directory.join(CONTRACT)).map_err(detail)?;
        exact_delivery::verify_blob(file.take(receipt.bytes + 1), receipt).map_err(detail)?;
        assets.insert(CONTRACT.into(), receipt);
    }
    Ok(assets)
}

pub(super) fn verify(session: &HostSession) -> Result<(), String> {
    if session.open_asset(CONTRACT).map_err(detail)? != EVOLUTION {
        return Err("Restore the live GTK evolution contract.".into());
    }
    Ok(())
}

pub(super) fn stage(
    cfg: &HostConfig,
    manifest: &BundleManifest,
    store: &mut Delivery,
    id: ReleaseId,
) -> Result<(), Failure> {
    let expected = cfg.embedded_assets[CONTRACT];
    if manifest.assets.get(CONTRACT) != Some(&expected) {
        let detail = "Sign the unchanged live GTK evolution contract with the release.";
        return Err(Failure::new(Incompatible, id.sequence, detail));
    }
    let refused = Failure::of(id.sequence);
    let contract = fs::File::open(cfg.embedded_dir.join(CONTRACT))
        .map_err(|e| Failure::new(Storage, id.sequence, e))?;
    // The damaged file is the installed one, not the release's.
    exact_delivery::verify_blob(contract.take(expected.bytes + 1), expected)
        .map_err(|e| Failure::new(Storage, id.sequence, e))?;
    store
        .stage_blob(id, expected.sha256, EVOLUTION)
        .map_err(refused)
}

fn candidate_bytes(generation: &Generation, subject: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    generation
        .open_asset(ASSET)
        .map_err(detail)?
        .take(BUNDLE_JSON_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(detail)?;
    if bytes.len() > BUNDLE_JSON_LIMIT {
        return Err(format!("{subject} exceeds the package limit."));
    }
    Ok(bytes)
}

impl Installation {
    fn candidate(&self, id: ReleaseId, generation: &Generation) -> Result<Content, String> {
        let bytes = candidate_bytes(generation, "Live GTK update")?;
        self.mounted(&bytes, ActiveRelease::Staged(id))
    }
}

struct Retired<A, H> {
    host: H,
    app: A,
    facts: DeliveryFacts,
    release: ActiveRelease,
    _pin: Generation,
}

struct Owner<A = api::App, H = Host> {
    install: Installation,
    session: HostSession,
    app: A,
    facts: DeliveryFacts,
    retired: Option<Retired<A, H>>,
    offer: Option<ReleaseId>,
    check_pending: bool,
    first: Option<(u64, Instant)>,
    stable: bool,
    fonts: fonts::Live,
    /// Where to ask how the display is turned, until a release reads it.
    turns: Option<turn::Door>,
}

fn set_facts(host: &mut Host, facts: &DeliveryFacts) -> Result<(), String> {
    if host.engine.set_delivery(facts.clone()) != Verdict::Accepted {
        return Err("The session refused its Linux delivery facts.".into());
    }
    host.settle()
}

fn prepare(
    host: &Host,
    plan: exact_plan::Plan,
    facts: &DeliveryFacts,
    turns: &mut Option<turn::Door>,
) -> Result<Host, String> {
    let reads = exact_core_plan::plan_reads_orientation(&plan);
    let id = host
        .engine
        .session()
        .checked_add(1)
        .ok_or("Session ID exhausted")?;
    // Pass no development defaults. Values equal to an initializer also belong
    // to the user when installing a signed replacement.
    let (mut engine, _, report) =
        host.engine
            .reload_terminal_plan(plan, id, &[], Default::default())?;
    if report.route_reset
        || host.url() != engine.url()
        || !report.reset_slots.is_empty()
        || engine.open_modals() != host.engine.open_modals()
    {
        return Err("Keep the current route and state compatible for a live update.".into());
    }
    // The first frame of the update already shows the turn.
    if let Some(door) = turns.take_if(|_| reads) {
        crate::host::turn(&mut engine, door.follow());
    }
    let mut next = Host::mounted(engine, ((), ()), host.size());
    set_facts(&mut next, facts)?;
    if next.delivery.is_some()
        || next.unanswered() != 0
        || !next.engine.drain_terminal_live_tickets().is_empty()
    {
        return Err("A live update cannot run commands or start work while preparing.".into());
    }
    Ok(next)
}

impl Owner {
    fn start(
        install: Installation,
        mut session: HostSession,
        content: Content,
        size: (u32, u32),
        seen: &appearance::Seen,
        platform: Box<dyn exact_scene::text::StyledPlatform>,
    ) -> Result<(Self, Host), String> {
        let Content {
            app, plan, facts, ..
        } = content;
        let hours = seen.system.hours;
        let host = Host::start_measured(
            plan,
            (1, install.entry.url(), |engine| {
                engine.set_delivery(facts.clone());
                if hours.is_some() {
                    language::follow(engine, hours);
                }
                // The first page can depend on what the window reports.
                let now = engine.viewport_sample().preferences;
                if let Some(next) = seen.facts().news(now) {
                    engine.resize_preferences(next);
                }
            }),
            (),
            (),
            size,
            api::delivery::live_links(),
            platform,
        )
        .and_then(|mut host| {
            host.settle()?;
            Ok(host)
        });
        let host = health::started(host, &mut session)?;
        Ok((Self::new(install, session, app, facts), host))
    }
}

impl<A, H> Owner<A, H> {
    fn new(install: Installation, session: HostSession, app: A, facts: DeliveryFacts) -> Self {
        Self {
            fonts: fonts::Live::new(&install.config.embedded_dir, None),
            turns: None,
            install,
            session,
            app,
            facts,
            retired: None,
            offer: None,
            check_pending: false,
            first: None,
            stable: false,
        }
    }

    fn previous(&mut self, at: Instant, kind: &str) -> Result<Option<Retired<A, H>>, String> {
        let Some(retired) = self.retired.take() else {
            return Ok(None);
        };
        let ms = self
            .first
            .map_or(0, |(_, start)| at.duration_since(start).as_millis() as u64);
        if ms >= STABILITY_MS {
            return Ok(None);
        }
        let selection = self
            .session
            .report_unhealthy("presentation", ms)
            .map_err(detail)?;
        if selection != retired.release {
            return Err(format!(
                "Reopen the {kind} to load the selected recovery release."
            ));
        }
        Ok(Some(retired))
    }

    fn painted(&mut self, receipt: u64, at: Instant) -> Result<(), String> {
        if let Some((id, _)) = &mut self.first {
            // A drawing reload changes the receipt but keeps its signed boot.
            *id = receipt;
        } else {
            self.session.mark_first_pixel(0).map_err(detail)?;
            self.first = Some((receipt, at));
        }
        Ok(())
    }

    fn healthy(&mut self, receipt: u64, at: Instant) -> Result<(), String> {
        let Some((id, start)) = self.first else {
            return Ok(());
        };
        if self.stable
            || id != receipt
            || at.duration_since(start) < Duration::from_millis(STABILITY_MS)
        {
            return Ok(());
        }
        self.session
            .mark_healthy(at.duration_since(start).as_millis() as u64)
            .map_err(detail)?;
        self.retired = None;
        self.stable = true;
        Ok(())
    }
}

impl Owner {
    fn show_offer(&mut self, host: &mut Host, offer: Option<ReleaseId>) -> Result<(), String> {
        self.offer = offer;
        if self.facts.staged == offer.is_some() {
            return Ok(());
        }
        self.facts.staged = offer.is_some();
        set_facts(host, &self.facts)
    }

    fn probe(&mut self, host: &Host) -> Result<Option<ReleaseId>, String> {
        let Some((id, generation)) = self.session.live_offer().map_err(detail)? else {
            return Ok(None);
        };
        let candidate = self.install.candidate(id, &generation)?;
        let compatible = api::delivery::compatible(
            (&self.app, host.engine.plan()),
            (&candidate.app, &candidate.plan),
        );
        Ok(compatible.then_some(id))
    }

    fn check(&mut self, host: &mut Host) -> Result<(), String> {
        // A second check cannot silently retarget a visible activation button.
        if self.offer.is_some() {
            return Ok(());
        }
        self.check_pending = !self.stable;
        if self.stable {
            let id = match self.probe(host) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("Cannot offer this Linux release. {e}");
                    None
                }
            };
            self.show_offer(host, id)?;
        }
        Ok(())
    }
}

trait Handoff<B> {
    #[cfg(feature = "signed-network")]
    fn tell(&self, host: &mut B) -> Result<(), String>;
    fn request(host: &mut B) -> Option<Request>;
    fn ready(host: &mut B) -> Result<bool, String>;
    fn observed(host: &B) -> bool;
    fn check(&mut self, host: &mut B) -> Result<(), String>;
    fn adopt(&mut self, host: &mut B) -> Result<bool, String>;
    fn recover(&mut self, host: &mut B, at: Instant) -> Result<bool, String>;
}

impl Handoff<Host> for Owner {
    #[cfg(feature = "signed-network")]
    fn tell(&self, host: &mut Host) -> Result<(), String> {
        set_facts(host, &self.facts)
    }

    fn request(host: &mut Host) -> Option<Request> {
        host.delivery.take()
    }

    fn ready(_: &mut Host) -> Result<bool, String> {
        Ok(true)
    }

    fn observed(_: &Host) -> bool {
        true
    }

    fn check(&mut self, host: &mut Host) -> Result<(), String> {
        Owner::check(self, host)
    }

    fn adopt(&mut self, host: &mut Host) -> Result<bool, String> {
        let Some(id) = self.offer.take() else {
            return Ok(false);
        };
        if !host.ready_for_update() || !self.stable {
            self.show_offer(host, None)?;
            return Ok(false);
        }
        let release = self.session.active_release();
        let refused = refused::facts(&self.session);
        let mut prepared = None;
        let retired = self
            .session
            .adopt_live_pinned(id, host, |generation, current| {
                let mut content = self
                    .install
                    .candidate(id, generation)
                    .map_err(|_| Error::Schema("Invalid live GTK package"))?;
                content.facts.refused = refused;
                if !api::delivery::compatible(
                    (&self.app, current.engine.plan()),
                    (&content.app, &content.plan),
                ) {
                    return Err(Error::Schema("Changed live GTK state contract"));
                }
                // The new view measures its text as it is prepared.
                self.fonts
                    .show(&content.plan)
                    .map_err(|_| Error::Schema("Cannot load the fonts of the GTK release"))?;
                let next = prepare(current, content.plan, &content.facts, &mut self.turns)
                    .map_err(|_| Error::Schema("Cannot prepare the replacement GTK view"))?;
                prepared = Some((content.app, content.facts));
                Ok(next)
            });
        let (retired, pin) = match retired {
            Ok(v) => v,
            Err(Error::StaleRelease | Error::Schema(_)) => {
                self.fonts.show(host.engine.plan())?;
                self.show_offer(host, None)?;
                return Ok(false);
            }
            Err(e) => return Err(detail(e)),
        };
        let (app, facts) = prepared.ok_or("Missing prepared live GTK content")?;
        self.retired = Some(Retired {
            host: retired,
            release,
            _pin: pin,
            app: std::mem::replace(&mut self.app, app),
            facts: std::mem::replace(&mut self.facts, facts),
        });
        self.first = None;
        self.stable = false;
        self.check_pending = false;
        Ok(true)
    }

    fn recover(&mut self, host: &mut Host, at: Instant) -> Result<bool, String> {
        let Some(retired) = self.previous(at, "app")? else {
            return Ok(false);
        };
        self.facts = retired.facts;
        self.facts.staged = false;
        self.facts.refused = refused::facts(&self.session);
        self.app = retired.app;
        self.offer = None;
        self.check_pending = false;
        self.fonts.show(retired.host.engine.plan())?;
        let plan = retired.host.engine.plan().clone();
        *host = prepare(host, plan, &self.facts, &mut self.turns)?;
        self.first = None;
        self.stable = false;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "../../../tests/desktop/live_owner.rs"]
mod tests;

mod window;
pub(in crate::desktop) use window::Display;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(in crate::desktop) enum Step {
    #[default]
    None,
    Start,
    Freeze,
    Replace,
    Resume,
}

pub(in crate::desktop) enum Event {
    #[cfg(feature = "signed-network")]
    Download(online::Completion),
    Idle,
    Painted(Step, u64, Instant),
    Stable(u64, Instant),
    Failed(u64),
}

pub(in crate::desktop) type Control<'a, B> = dyn FnMut(&mut B, Event) -> Result<Step, String> + 'a;

#[derive(Default)]
struct Boundary {
    #[cfg(feature = "signed-network")]
    checks: online::Checks,
    #[cfg(feature = "signed-network")]
    notify: Option<Sender<Action>>,
    /// A check ended, so the last refusal can differ from the one the window shows.
    #[cfg(feature = "signed-network")]
    checked: bool,
    started: bool,
    waiting: bool,
    frozen: bool,
    replace: bool,
}

impl Boundary {
    #[cfg(feature = "signed-network")]
    fn discover<A, H>(&mut self, owner: &Owner<A, H>) {
        if let Some(tx) = self.notify.clone() {
            self.checks
                .start(&owner.install, owner.session.active_release(), move |v| {
                    let _ = tx.send(Action::Live(Event::Download(v)));
                });
        }
    }

    fn turn<A, H, B>(
        &mut self,
        owner: &mut Owner<A, H>,
        host: &mut B,
        event: Event,
    ) -> Result<Step, String>
    where
        Owner<A, H>: Handoff<B>,
    {
        match event {
            #[cfg(feature = "signed-network")]
            Event::Download(response) => {
                if self.checks.receive(response) {
                    owner.check_pending = true;
                    self.checked = true;
                }
            }
            Event::Painted(step, id, at) => {
                match step {
                    Step::Start | Step::Replace => {
                        if Owner::<A, H>::observed(host) {
                            owner.painted(id, at)?;
                        } else {
                            self.started = false;
                        }
                    }
                    Step::Freeze => self.frozen = true,
                    Step::Resume | Step::None => {}
                }
                #[cfg(feature = "signed-network")]
                if step == Step::Start && owner.install.online {
                    owner.check_pending = true;
                    self.discover(owner);
                }
                self.waiting = false;
            }
            Event::Stable(id, at) => owner.healthy(id, at)?,
            Event::Failed(_) => {
                if !owner.recover(host, Instant::now())? {
                    return Err("Reopen the app to recover the last verified GTK release.".into());
                }
                self.waiting = false;
                self.frozen = false;
                self.replace = true;
            }
            Event::Idle if !self.waiting => {
                let frozen = std::mem::take(&mut self.frozen);
                if frozen {
                    self.replace = owner.adopt(host)?;
                }
                let request = Owner::<A, H>::request(host);
                let step = if self.replace {
                    if !Owner::<A, H>::ready(host)? {
                        return Ok(Step::None);
                    }
                    self.replace = false;
                    Step::Replace
                } else if frozen {
                    Step::Resume
                } else if !self.started && Owner::<A, H>::observed(host) {
                    self.started = true;
                    Step::Start
                } else if request == Some(Request::Activate) && owner.offer.is_some() {
                    Step::Freeze
                } else {
                    if request == Some(Request::Check) || (owner.check_pending && owner.stable) {
                        #[cfg(feature = "signed-network")]
                        {
                            self.checked |= self.checks.publish(owner.stable);
                        }
                        owner.check(host)?;
                        #[cfg(feature = "signed-network")]
                        if owner.offer.is_some() {
                            self.checks = online::Checks::default();
                        } else if request == Some(Request::Check) {
                            self.discover(owner);
                        }
                    }
                    #[cfg(feature = "signed-network")]
                    if std::mem::take(&mut self.checked) {
                        let refused = refused::facts(&owner.session);
                        if owner.facts.refused != refused {
                            owner.facts.refused = refused;
                            owner.tell(host)?;
                        }
                    }
                    Step::None
                };
                #[cfg(feature = "signed-network")]
                if step == Step::Replace {
                    self.checks = online::Checks::default();
                }
                self.waiting = step != Step::None;
                return Ok(step);
            }
            _ => {}
        }
        Ok(Step::None)
    }
}

impl Installation {
    pub(super) fn run_live(self) -> Result<(), String> {
        let name = self.name.clone();
        let requested = self.entry.explicit().then(|| self.launch()).transpose()?;
        let cancelled = Arc::new(AtomicBool::new(false));
        super::super::window(
            name,
            Options {
                live: Some(cancelled.clone()),
                hint_delays: self.hint_delays,
                ..Default::default()
            },
            move |font, mut channels| {
                let size = match channels.events.recv() {
                    Ok(Action::Size(w, h)) => worker::dimensions(w, h)?,
                    _ => {
                        if let Some(mut session) = requested {
                            session.mark_clean_exit().map_err(detail)?;
                        }
                        return Ok(());
                    }
                };
                let mut session = match requested {
                    Some(session) => session,
                    None => self.launch()?,
                };
                // The window opens before the release is known, so its fonts follow here. An update
                // brings no font files, so they are the installed ones.
                let window = Some(channels.frames.clone());
                let mut fonts = fonts::Live::new(&self.config.embedded_dir, window);
                let content = self.load(&session).and_then(|content| {
                    fonts.show(&content.plan)?;
                    Ok(content)
                });
                let mut content = health::started(content, &mut session)?;
                let routed = content.plan.router.is_some();
                let catalogue = std::mem::take(&mut content.catalogue);
                let images = content.app.images.clone();
                let measure = font
                    .prepare(&content.plan)
                    .unwrap_or_else(|| font.measurer());
                channels.follow_turns(&content.plan);
                let turns = channels.turns.take();
                let (mut owner, host) = Owner::start(
                    self,
                    session,
                    content,
                    size,
                    &channels.seen,
                    Box::new(measure),
                )?;
                owner.fonts = fonts;
                owner.turns = turns;
                let mut boundary = Boundary {
                    #[cfg(feature = "signed-network")]
                    notify: owner.install.online.then(|| channels.input.clone()),
                    ..Default::default()
                };
                let result = worker::drive::<false, _>(
                    host,
                    worker::Interactions {
                        routed,
                        ..Default::default()
                    },
                    catalogue,
                    images,
                    font.row,
                    Instant::now(),
                    channels,
                    Some(&mut |host, event| boundary.turn(&mut owner, host, event)),
                );
                if cancelled.load(Ordering::Acquire) {
                    owner.session.abandon();
                    return Err("The live GTK update stopped responding.".into());
                }
                let ms = owner
                    .first
                    .map_or(0, |(_, at)| at.elapsed().as_millis() as u64);
                let presenting = owner.first.is_some() || owner.retired.is_some();
                health::finish(&mut owner.session, result.is_ok(), ms, presenting)?;
                result
            },
        )
    }
}
