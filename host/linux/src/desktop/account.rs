//! One GTK session over the shared account door (LLP 1231.000 D23).
use super::*;
#[path = "account_browser.rs"]
mod browser;
#[path = "account_password.rs"]
mod password;
use crate::{
    host::{viewport, WindowFacts},
    reads, Painted,
};
use backend::{Backend, Surface};
use browser::Browser;
#[cfg(feature = "providers")]
#[path = "account_linked.rs"]
mod linked;
#[path = "account_product.rs"]
mod product;
#[cfg(feature = "event-streams")]
#[path = "account_streams.rs"]
mod streams;
use api::account::Transport;
use exact_auth_door::{
    AccountDoor, DoorCapability, DoorConfig, Exchanged, Phase, Proof, RefreshTicket, Refreshing,
    SharedStore, SignInStep, SignInTicket,
};
use exact_auth_oauth::{AuthError, ServiceTransport};
use exact_engine_api::{Engine, Reply, Ticket};
use exact_origin_state::time::{launching_with, Launch, WallPoll};
use exact_secrets::LeasedBackend;
use gtk4::gio::{prelude::CancellableExt, Cancellable};
pub use product::run as run_product;
#[cfg(feature = "providers")]
pub(super) use product::run_linked as run_linked_product;
#[cfg(feature = "script")]
pub use product::run_script as run_script_product;
use std::sync::{mpsc::Receiver, Arc};
use std::time::Duration;

pub(super) use super::opening::Screen;

/// What a partition opens with: the clock, the zone and the person's languages.
fn launch(wall: &WallPoll, window: &Cell<WindowState>) -> Launch {
    language::launch(wall, true, window.get().hours)
}

pub(super) fn wait(
    events: &Receiver<Action>,
    frames: &UnboundedSender<Result<Frame, String>>,
    host: &mut impl Backend,
    now: f64,
) -> Action {
    if let Some(prompt) = host.recovery() {
        let frame = Frame {
            refusal: Some(Box::new(prompt)),
            ..Default::default()
        };
        if frames.unbounded_send(Ok(frame)).is_err() {
            return Action::End;
        }
    }
    let Some(at) = host.deadline() else {
        return events.recv().unwrap_or(Action::End);
    };
    match events.recv_timeout(Duration::from_secs_f64(((at - now) / 1000.).max(0.))) {
        Ok(event) => event,
        Err(mpsc::RecvTimeoutError::Timeout) => Action::Wake,
        Err(_) => Action::End,
    }
}

enum Answer {
    Proof(SignInTicket, Result<Proof, AuthError>),
    Exchange(SignInTicket, Exchanged),
    Refresh(RefreshTicket, Refreshing),
    Profile(DoorCapability, Reply),
}

fn profile(reply: Reply, subject: &str) -> Reply {
    // A 401 belongs to the account door, which can refresh and resend once.
    if let Reply::Response {
        status: 200..=299,
        body,
        ..
    } = &reply
    {
        if !api::account::profile_matches(body, subject) {
            return reads::refused("Profile does not match the signed-in account");
        }
    }
    reply
}

/// What answers the calls of the app.
#[derive(Default)]
struct Answers {
    #[cfg(feature = "script")]
    script: Option<(exact_plan::Plan, Vec<u8>)>,
    /// The packages that the program links. They also run app.ts.
    #[cfg(feature = "providers")]
    services: Option<crate::providers::Services>,
}

impl Answers {
    #[cfg_attr(not(feature = "providers"), allow(unused_variables))]
    fn open(self, input: &Sender<Action>) -> Result<Calls, String> {
        #[cfg(feature = "providers")]
        #[cfg_attr(not(feature = "script"), allow(unused_mut))]
        if let Some(mut services) = self.services {
            #[cfg(feature = "script")]
            if let Some((plan, module)) = self.script {
                services.run_script(&plan, module)?;
            }
            let calls = linked::Linked::new(services, input.clone());
            return Ok(Calls::Linked(Box::new(calls)));
        }
        #[cfg(feature = "script")]
        if let Some((plan, module)) = self.script {
            return Ok(Calls::Script(script::AccountCalls::open(plan, module)?));
        }
        Ok(Calls::None)
    }
}

enum Calls {
    None,
    #[cfg(feature = "script")]
    Script(script::AccountCalls<DoorCapability>),
    #[cfg(feature = "providers")]
    Linked(Box<linked::Linked>),
}

/// Runs the person's step off the worker. The cancellable ends when the attempt does.
type Authorize = Arc<dyn Fn(&SignInStep, &Cancellable) -> Result<Proof, AuthError> + Send + Sync>;

/// The door can open a new engine on any change of login.
#[derive(Clone, Copy)]
struct WindowState {
    size: (u32, u32),
    facts: WindowFacts,
    hours: Option<language::Hours>,
}

struct Session<'a, B: LeasedBackend + 'static> {
    calls: Calls,
    door: AccountDoor<'a, B>,
    born: Option<(u64, Arc<()>)>,
    view: origin::Display,
    window: Rc<Cell<WindowState>>,
    wall: WallPoll,
    timed: bool,
    answers: Receiver<Answer>,
    send: Sender<Answer>,
    input: Sender<Action>,
    authorize: Authorize,
    asking: Option<(SignInTicket, Cancellable)>,
    transport: Arc<ServiceTransport>,
    issuer: String,
    agent: ureq::Agent,
    dev: bool,
    prompt: u64,
    retry_generation: Option<u64>,
    #[cfg(feature = "event-streams")]
    streams: Option<Box<streams::Streams>>,
}

impl<B: LeasedBackend + 'static> Session<'_, B> {
    fn task(&self, run: impl FnOnce() -> Answer + Send + 'static) {
        let (send, input) = (self.send.clone(), self.input.clone());
        std::thread::spawn(move || {
            if send.send(run()).is_ok() {
                let _ = input.send(Action::Wake);
            }
        });
    }

    fn dispatch_calls(
        &mut self,
        #[allow(unused_mut)] mut work: Vec<exact_engine_api::Call<DoorCapability>>,
        #[cfg_attr(not(feature = "providers"), allow(unused_variables))] cancelled: Vec<Ticket>,
        #[cfg_attr(not(feature = "providers"), allow(unused_variables))] withheld: bool,
    ) -> Result<(), String> {
        #[cfg(any(feature = "script", feature = "providers"))]
        {
            let generation = self.door.generation();
            // Dispatching a credentialed request can retire the same batch.
            work.retain(|call| call.capability.generation() == generation);
        }
        match &mut self.calls {
            #[cfg(feature = "script")]
            Calls::Script(calls) => calls.dispatch(self.door.generation(), work, &self.input),
            #[cfg(feature = "providers")]
            Calls::Linked(calls) => calls.dispatch(&mut self.door, work, cancelled, withheld),
            Calls::None if !work.is_empty() => return Err("Unsupported account source".into()),
            Calls::None => {}
        }
        Ok(())
    }

    fn pump(&mut self) -> Result<(), String> {
        if let Some(engine) = self.door.engine() {
            while engine.run() != exact_engine_api::Verdict::Idle {}
        }
        for answer in self.answers.try_iter() {
            match answer {
                Answer::Proof(ticket, proof) => self.door.proved(&ticket, proof),
                Answer::Exchange(ticket, reply) => self.door.exchanged(&ticket, reply),
                Answer::Refresh(ticket, reply) => self.door.refreshed(&ticket, reply),
                Answer::Profile(cap, reply) => self.door.deliver(&cap, reply),
            };
        }
        match &mut self.calls {
            #[cfg(feature = "script")]
            Calls::Script(calls) => calls.drain(|capability, reply| {
                self.door.deliver(&capability, reply);
            }),
            #[cfg(feature = "providers")]
            Calls::Linked(calls) => calls.receive(&mut self.door),
            Calls::None => {}
        }
        #[cfg(feature = "event-streams")]
        if let Some(streams) = &mut self.streams {
            streams.hear(&mut self.door);
        }
        self.release()
    }

    /// Send what the shown engine asks for.
    fn release(&mut self) -> Result<(), String> {
        let outbound = self.door.take_outbound();
        let withheld = self.door.contended();
        let attempt = self.door.attempt();
        if let Some((_, ended)) = self.asking.take_if(|(asked, _)| Some(&*asked) != attempt) {
            ended.cancel();
        }
        if self
            .retry_generation
            .is_some_and(|g| g != self.door.generation())
        {
            self.retry_generation = None;
        }
        if let Some(why) = self.door.refused_start() {
            if self.dev || why.retry() == exact_origin_start::Retry::Never {
                return Err(why.message());
            }
            // The outside engine may still say signed in. Its controls must never
            // represent a partition that failed to open.
            self.born = None;
            self.view = origin::Display::default();
            return self.dispatch_calls(Vec::new(), Vec::new(), withheld);
        }
        // The engine tells once which calls ended, and stops their streams as it does.
        let engine = self.door.engine();
        let cancelled = engine.map_or_else(Vec::new, |engine| engine.take_cancelled());
        #[cfg(feature = "event-streams")]
        if let Some(streams) = &mut self.streams {
            streams.run(&mut self.door, &self.input);
        }
        for step in outbound.sign_in {
            let ticket = step.ticket().clone();
            if let SignInStep::Exchange { .. } = step.step() {
                let transport = self.transport.clone();
                self.task(move || {
                    Answer::Exchange(ticket, step.exchange_with(&*transport).unwrap())
                });
                continue;
            }
            let authorize = self.authorize.clone();
            let cancel = Cancellable::new();
            self.asking = Some((ticket.clone(), cancel.clone()));
            self.task(move || Answer::Proof(ticket, authorize(step.step(), &cancel)));
        }
        for work in outbound.refresh {
            let transport = self.transport.clone();
            self.task(move || {
                Answer::Refresh(work.ticket().clone(), work.refresh_with(&*transport))
            });
        }
        let mut again = false;
        for work in outbound.requests {
            if work.method() != "GET"
                || !api::account::at_issuer(&self.issuer, work.url())
                || !work.body().is_empty()
            {
                return Err("Unsupported account request".into());
            }
            let subject = self.door.snapshot().subject.clone();
            let agent = self.agent.clone();
            let sent = self.door.dispatch(&work, |out| {
                let mut request = agent.get(out.url);
                for (k, v) in out.headers {
                    request = request.header(k, v);
                }
                request
            });
            match sent {
                Err(exact_engine_api::Verdict::Delayed) => {}
                Err(_) => again = true,
                Ok(request) => self.task(move || {
                    let result = request
                        .call()
                        .and_then(reads::response)
                        .unwrap_or_else(reads::failure);
                    Answer::Profile(work.capability().clone(), profile(result, &subject))
                }),
            }
        }
        // Dispatch can start a refresh or deliver a refusal synchronously.
        // A busy store already has its own retry deadline.
        if again {
            let _ = self.input.send(Action::Wake);
        }
        self.dispatch_calls(outbound.calls, cancelled, withheld)?;
        if self.door.failure().is_some() {
            return Err("Cannot open the account view".into());
        }
        let generation = self.door.generation();
        if self.born.as_ref().is_some_and(|(g, _)| *g != generation)
            || self.door.engine_ref().is_none()
        {
            self.born = None;
            self.view = origin::Display::default();
        }
        // Mount only once the first read can accompany the account. Later writes
        // leave the current editor mounted while their replies are outstanding.
        if self.born.is_none() && self.door.phase() == Phase::Inside && !self.door.read_landed() {
            return Ok(());
        }
        if let Some(engine) = self.door.engine() {
            if self.born.is_none() {
                self.born = Some((generation, Arc::new(())));
                self.timed = origin::clock(engine, self.wall.origin)?;
                let window = self.window.get();
                engine.resize(viewport(window.size));
                window.facts.tell(engine);
                language::follow_collection(engine, window.hours);
            }
            self.view.update(engine)?;
        }
        Ok(())
    }
}

impl<B: LeasedBackend + 'static> Backend for Session<'_, B> {
    fn recovery(&mut self) -> Option<origin::startup::Prompt> {
        let why = self.door.refused_start()?;
        if self.retry_generation.is_some() {
            return None;
        }
        self.prompt += 1;
        self.retry_generation = Some(self.door.generation());
        let message = match why.why {
            exact_origin_start::Why::Silent => {
                "Storage is taking too long. Wait for it to finish, then retry.".into()
            }
            exact_origin_start::Why::Store(exact_partition_writer::Refused::Store(
                exact_store_api::Refusal::Busy,
            )) => "The account is still open. Close any other window using it, then retry.".into(),
            _ => why.message(),
        };
        Some(origin::startup::Prompt {
            id: self.prompt,
            message,
        })
    }

    fn screen(&self) -> Screen {
        match &self.born {
            Some((_, live)) => Screen::Active(Arc::downgrade(live)),
            None => Screen::Waiting,
        }
    }

    fn surface(&self) -> Surface<'_> {
        self.view.surface(
            self.door.engine_ref().expect("active account view"),
            self.window.get().size,
        )
    }

    fn provider(&self) -> &impl Http {
        &()
    }

    fn aim(&mut self) -> Vec<(u32, crate::host::Aimed)> {
        std::mem::take(&mut self.view.aim)
    }

    #[cfg(feature = "tray")]
    fn statuses(&self) -> &[crate::host::status::Status] {
        self.view.statuses()
    }

    #[cfg(feature = "tray")]
    fn take_ask(&mut self) -> Option<tray::Ask> {
        self.view.asks.pop_front()
    }

    fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.view.closes)
    }

    #[cfg(feature = "commands")]
    fn take_unselect(&mut self) -> bool {
        std::mem::take(&mut self.view.unselect)
    }

    fn take_screen(&mut self) -> Option<bool> {
        self.view.fill.take()
    }

    fn take_motions(&mut self) -> Vec<(u32, u32)> {
        let engine = self.door.engine();
        engine.map_or_else(Vec::new, |engine| engine.take_awaited_motions())
    }

    fn follow_window(&mut self, facts: WindowFacts) -> Result<(), String> {
        self.window.set(WindowState {
            facts,
            ..self.window.get()
        });
        let shown = self.door.engine().filter(|_| self.born.is_some());
        if shown.is_some_and(|engine| facts.tell(engine)) {
            self.settle()?;
        }
        Ok(())
    }

    fn follow_hours(&mut self, hours: Option<language::Hours>) -> Result<(), String> {
        self.window.set(WindowState {
            hours,
            ..self.window.get()
        });
        let shown = self.door.engine().filter(|_| self.born.is_some());
        if shown.is_some_and(|engine| language::follow_collection(engine, hours)) {
            self.settle()?;
        }
        Ok(())
    }

    fn show_layers(&mut self, layers: Vec<exact_core_engine::ShownLayer>) {
        if let Some(engine) = self.door.engine().filter(|_| self.born.is_some()) {
            engine.engine_mut().show_layers(layers);
        }
    }

    fn stale(&self) -> bool {
        self.view.dirty
    }

    fn hold(&mut self) {
        self.view.held = true;
        self.view.dirty = false;
    }

    fn present(
        &mut self,
        painted: Painted,
        _: &[exact_image_api::ImageSize],
    ) -> Result<(), String> {
        if let Some(engine) = self.door.engine() {
            self.view.present(engine, painted);
        }
        self.settle()
    }

    fn settle(&mut self) -> Result<(), String> {
        // Before the window shows an engine, `timed` is not known.
        if self.timed || self.born.is_none() {
            let now = self.wall.origin.elapsed().as_secs_f64() * 1000.;
            wall::refresh_collection(&mut self.wall, now, self.door.engine())?;
        }
        launching_with(launch(&self.wall, &self.window), || self.pump())
    }

    fn take_change(&mut self, target: Target, serial: u64) -> Option<String> {
        self.view.take_change(target, serial)
    }

    #[cfg(feature = "commands")]
    fn pick_files(&mut self, target: Target, wire: Option<&str>) -> Result<bool, String> {
        let screen = self.screen();
        let Some(engine) = self.door.engine() else {
            return Ok(false);
        };
        let accepted = launching_with(launch(&self.wall, &self.window), || {
            self.view.pick_files(engine, target, wire)
        })?;
        self.settle()?;
        Ok(accepted && !screen.expired())
    }

    fn input(&mut self, action: Action) -> Result<(), String> {
        if let Action::Retry(id) = action {
            if id == self.prompt {
                if let Some(generation) = self.retry_generation.take() {
                    // The door may open the page outside before it returns.
                    launching_with(launch(&self.wall, &self.window), || {
                        self.door.retry_start(generation)
                    });
                    return self.settle();
                }
            }
            return Ok(());
        }
        let mut window = self.window.get();
        #[cfg(feature = "providers")]
        let press = matches!(self.calls, Calls::Linked(_)) && action.presses();
        #[cfg(feature = "providers")]
        let next = |engine: &exact_engine_origin::Collecting| engine.engine().next_ticket();
        #[cfg(feature = "providers")]
        let from = self.door.engine_ref().map_or(0, next);
        if let Some(engine) = self.door.engine() {
            self.view.input(engine, &mut window.size, action)?;
        } else if let Action::Size(w, h) = action {
            window.size = worker::dimensions(w, h)?;
        }
        self.window.set(window);
        #[cfg(feature = "providers")]
        if press {
            // The replies that `settle` delivers can make calls that are not of this press.
            if let Some(engine) = self.door.engine() {
                while engine.run() != exact_engine_api::Verdict::Idle {}
                let made = from..next(engine);
                if let Calls::Linked(calls) = &mut self.calls {
                    calls.press(&mut self.door, made);
                }
            }
            launching_with(launch(&self.wall, &self.window), || self.release())?;
        }
        self.settle()
    }

    fn deadline(&mut self) -> Option<f64> {
        let door = self
            .door
            .deadline()
            .map(|at| at.saturating_duration_since(self.wall.origin).as_secs_f64() * 1000.);
        // An engine has its live clock once the window shows it.
        let Some(engine) = self.door.engine_ref().filter(|_| self.born.is_some()) else {
            return door;
        };
        let timer = engine.timer_deadline().map(|(at, _)| at);
        let due = door.into_iter().chain(timer).reduce(f64::min);
        if self.timed {
            self.wall.deadline(due)
        } else {
            due
        }
    }

    fn wake(&mut self, now: f64) -> Result<(), String> {
        if let Some(engine) = self.door.engine().filter(|_| self.born.is_some()) {
            wall::run_timers(self.timed.then_some(&mut self.wall), now, engine)?;
        }
        self.settle()
    }

    fn finish(
        self,
        events: &Receiver<Action>,
        #[cfg(feature = "commands")] _: &super::windows::Ticket,
    ) -> Result<(), String> {
        drop(self.calls);
        #[cfg(feature = "event-streams")]
        drop(self.streams);
        if let Some(closing) = self.door.begin_close() {
            origin::drain(closing, events)?;
        }
        Ok(())
    }
}

fn present(
    config: DoorConfig,
    open: impl FnOnce() -> Result<SharedStore<exact_secrets::LinuxStore>, String> + Send + 'static,
    browser: Browser,
    name: String,
    options: Options,
    answers: Answers,
    turns: bool,
) -> Result<(), String> {
    let Browser {
        route,
        window: target,
    } = browser;
    let (send, notices) = unbounded();
    let dialogs = browser::listen(target.clone(), notices);
    let title = name.clone();
    let authorize: Authorize = Arc::new(move |step, cancel| match step {
        SignInStep::Authorize { url } => route.authorize(url, &send).map(Proof::Callback),
        _ => route.ask(&title, &send, cancel),
    });
    let dev = options.dev;
    let result = window(
        name,
        Options {
            collection: Some(opening::Collection::Account(target)),
            ..options
        },
        move |font, mut channels| {
            let Some((store, size)) = open_at_size(&channels.events, &mut channels.seen, open)?
            else {
                return Ok(());
            };
            if let Some(door) = channels.turns.take().filter(|_| turns) {
                channels.seen.turn = door.follow();
            }
            let input = channels.input.clone();
            let _changes = store
                .backend()
                .watch(move || {
                    let _ = input.send(Action::Wake);
                })
                .map_err(|e| e.to_string())?;
            run(
                config, &store, authorize, font, channels, size, dev, answers,
            )
        },
    );
    dialogs.abort();
    result
}

// Opening the provider can outlast a resize, a settings change or a request to close.
fn open_at_size<T>(
    events: &Receiver<Action>,
    seen: &mut appearance::Seen,
    open: impl FnOnce() -> Result<T, String>,
) -> Result<Option<(T, (u32, u32))>, String> {
    let Some(mut size) = origin::first_size(events, seen)? else {
        return Ok(None);
    };
    let store = open()?;
    loop {
        match events.try_recv() {
            Ok(Action::Size(w, h)) => size = worker::dimensions(w, h)?,
            Ok(Action::End) | Err(mpsc::TryRecvError::Disconnected) => return Ok(None),
            Err(mpsc::TryRecvError::Empty) => return Ok(Some((store, size))),
            Ok(action) => seen.hear(&action),
        }
    }
}

fn opener(
    font: text::Font,
    window: Rc<Cell<WindowState>>,
    #[cfg(feature = "event-streams")] rows: String,
) -> exact_auth_door::Opener {
    Rc::new(move |selection, launch| {
        let links = api::account::links(selection.plan().plan());
        let window = window.get();
        let mut engine = origin::open_collecting(
            selection,
            &font,
            window.size,
            links,
            launch,
            #[cfg(test)]
            |_| {},
        )?;
        #[cfg(feature = "event-streams")]
        engine.declare_event_streams(&rows);
        window.facts.tell(&mut engine);
        Ok(engine)
    })
}

/// Open the door and the first page, which the window does not show yet.
fn start<'a, B: LeasedBackend + 'static>(
    config: DoorConfig,
    store: &'a SharedStore<B>,
    authorize: Authorize,
    font: text::Font,
    channels: &mut worker::Channels,
    size: (u32, u32),
    dev: bool,
    answers: Answers,
) -> Result<Session<'a, B>, String> {
    Transport::for_issuer(&config.auth.issuer)?;
    let calls = answers.open(&channels.input)?;
    let transport = Arc::new(ServiceTransport::new(&config.auth));
    let issuer = config.auth.issuer.clone();
    let wall = WallPoll::start(wall::read)?;
    #[cfg(feature = "event-streams")]
    let streams = streams::Streams::new(std::mem::take(&mut channels.streams));
    #[cfg(feature = "event-streams")]
    let rows = streams
        .as_ref()
        .map_or_else(String::new, |s| s.rows.clone());
    let window = Rc::new(Cell::new(WindowState {
        size,
        facts: channels.seen.facts(),
        hours: channels.seen.system.hours,
    }));
    let opener = opener(
        font,
        window.clone(),
        #[cfg(feature = "event-streams")]
        rows,
    );
    let tx = channels.input.clone();
    let wake = Arc::new(move || {
        let _ = tx.send(Action::Wake);
    });
    let door = launching_with(launch(&wall, &window), || {
        AccountDoor::open(config, store, opener, wake)
    })?;
    let (send, answers) = mpsc::channel();
    let mut session = Session {
        calls,
        door,
        born: None,
        view: Default::default(),
        window,
        wall,
        timed: false,
        answers,
        send,
        input: channels.input.clone(),
        authorize,
        asking: None,
        transport,
        issuer,
        agent: reads::agent(),
        dev,
        prompt: 0,
        retry_generation: None,
        #[cfg(feature = "event-streams")]
        streams,
    };
    session.settle()?;
    Ok(session)
}

fn run<B: LeasedBackend + 'static>(
    config: DoorConfig,
    store: &SharedStore<B>,
    authorize: Authorize,
    font: text::Font,
    mut channels: worker::Channels,
    size: (u32, u32),
    dev: bool,
    answers: Answers,
) -> Result<(), String> {
    let row = font.row;
    let session = start(
        config,
        store,
        authorize,
        font,
        &mut channels,
        size,
        dev,
        answers,
    )?;
    let zero = session.wall.origin;
    worker::drive::<false, _>(
        session,
        Default::default(),
        Default::default(),
        api::Images::default(),
        row,
        zero,
        channels,
        #[cfg(feature = "signed-live")]
        None,
    )
}

#[cfg(test)]
#[path = "../../trials/gtk/account_fixture.rs"]
mod fixture;
#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
