//! The writer owns the directory. Only the worker drives the collection engine.
use super::*;
use crate::{
    host::{
        reveal::{self, Align},
        viewport, Aimed, WindowFacts,
    },
    navigation::Navigation,
    paint::View,
    Painted,
};
use backend::{Backend, Surface};
use exact_collection_door::{CollectionReply, CollectionWork, Collections};
#[cfg(feature = "context-menus")]
use exact_core_engine::terminal_menus::Binding;
use exact_core_engine::TerminalCompanion;
use exact_engine_api::{
    Acknowledgement, Engine, Event, FieldAction, ScrollMotion, ShownIdentity, ShownInputs, Verdict,
};
use exact_engine_origin::{Collecting, CollectionCapability, CollectionLinks, Origin};
use exact_origin_start::{CloseProgress, Collection, ProductLinks, Progress, Started};
use exact_origin_state::{
    time::{launching_with, WallPoll},
    Draws,
};
use exact_partition_writer::ProjectedOrigin;
use exact_plan::Value;
use exact_scene::Snapshot;
use exact_store_file_host::{collection_partition, NativeDirectory};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

#[cfg(feature = "commands")]
pub(super) mod links;
pub(super) mod startup;

impl Options {
    pub(super) fn collection(
        _id: &str,
        _commands: bool,
        _plan: &exact_plan::Plan,
        dev: bool,
    ) -> Self {
        Self {
            dev,
            collection: Some(opening::Collection::Device),
            drain_on_close: true,
            #[cfg(feature = "commands")]
            commands: _commands.then(|| commands::Policy::read(_plan)),
            #[cfg(feature = "commands")]
            slider: exact_core_plan::needs_slider(_plan),
            #[cfg(feature = "tray")]
            tray: tray::Spec::read(_id, _plan),
            ..Default::default()
        }
    }
}

/// `MOTION` is for a collection whose boxes move.
pub fn run_product<const MOTION: bool>(commands: bool) -> Result<(), String> {
    let provider = match MOTION {
        true => api::MotionWindow::Origin.presenter(true),
        false => api::Provider::origin(commands && cfg!(feature = "commands")),
    };
    run_presenter::<MOTION>(
        provider,
        commands,
        |bytes| decode(bytes, provider),
        #[cfg(any(feature = "script", feature = "providers"))]
        |_| None,
    )
}

#[cfg(feature = "script")]
pub fn run_script_product<S: crate::worker::Requests + Default>() -> Result<(), String> {
    let provider = match S::HTTP {
        true => api::Provider::OriginScriptHttp,
        false => api::Provider::OriginScript,
    };
    let read = |bytes: &[u8]| match S::HTTP {
        true => admitted(api::origin::decode_sending(bytes)?, provider),
        false => decode(bytes, provider),
    };
    run_presenter::<false>(provider, true, read, script::connect::<S>)
}

fn run_presenter<const MOTION: bool>(
    provider: api::Provider,
    commands: bool,
    read: impl Fn(&[u8]) -> Result<Opened, String> + Sync,
    #[cfg(any(feature = "script", feature = "providers"))] connect: impl FnOnce(
        &mut api::App,
    ) -> Option<
        script::Connect,
    >,
) -> Result<(), String> {
    let Some((bundle, dev, entry)) = package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    #[cfg_attr(not(any(feature = "script", feature = "providers")), allow(unused_mut))]
    let (mut app, plan) = bundle.decode(read)?;
    // `package_for` leaves a package with a client to this check.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        return entry::check_surfaces(&app);
    }
    entry.admit(plan.plan())?;
    if dev && !app.dev {
        return Err("wrong Linux host or launch mode".into());
    }
    let Some(entry) = entry.first(plan.plan(), dev)? else {
        return Ok(());
    };
    let catalogue = vector::decode(&app)?;
    let mut options = Options::collection(&app.id, commands, plan.plan(), dev);
    #[cfg(feature = "wayland-desktop")]
    if !commands && provider == api::Provider::Origin && direct::forced() {
        options.prepare_direct(plan.plan(), &app.id);
    }
    options.entry = entry;
    options.hint_delays = app.hint_delays;
    if MOTION {
        options.play(plan.plan());
    }
    #[cfg(feature = "surfaces")]
    {
        options.surfaces = surface::App::new(&app);
    }
    #[cfg(any(feature = "script", feature = "providers"))]
    let calls = connect(&mut app);
    window(app.name.clone(), options, move |font, channels| {
        run::<MOTION>(
            data_dir(&app)?,
            app,
            plan,
            catalogue,
            font,
            channels,
            dev,
            #[cfg(any(feature = "script", feature = "providers"))]
            calls,
        )
    })
}

type Opened = (api::App, exact_plan::collection::CollectionPlan);

pub(super) fn decode(bytes: &[u8], provider: api::Provider) -> Result<Opened, String> {
    let opened = match provider {
        #[cfg(feature = "script")]
        api::Provider::OriginScript => api::origin::decode_script(bytes)?,
        api::Provider::MotionWindow(_) => api::origin::decode_moving(bytes)?,
        _ => api::origin::decode(bytes)?,
    };
    admitted(opened, provider)
}

fn admitted((app, plan): Opened, provider: api::Provider) -> Result<Opened, String> {
    if app.provider(plan.plan()) != provider {
        return Err("wrong Linux collection presenter".into());
    }
    Ok((app, plan))
}

const LIMIT: Duration = Duration::from_secs(10);
struct Local(Collecting);
impl Collection for Local {
    type Capability = CollectionCapability;
    fn opening(&mut self) -> Option<CollectionWork<CollectionCapability>> {
        self.0.opening()
    }
    fn take_collection_work(&mut self) -> Vec<CollectionWork<CollectionCapability>> {
        self.0.take_collection_work()
    }
    fn deliver_collection(
        &mut self,
        capability: &CollectionCapability,
        reply: CollectionReply,
    ) -> Verdict {
        self.0.deliver_collection(capability, reply)
    }
    fn close_served(&mut self) {
        self.0.close_served()
    }
    fn unsaved(&self) -> usize {
        self.0.unsaved()
    }
    fn unconfirmed(&self) -> usize {
        self.0.unconfirmed()
    }
    fn rollbacks_owed(&self) -> usize {
        self.0.rollbacks_owed()
    }
    fn unstored_replies(&self) -> usize {
        self.0.unstored_replies()
    }
    fn unshown_refusals(&self) -> usize {
        self.0.unshown_refusals()
    }
}

pub(super) fn open_collecting(
    selection: exact_engine_origin::SelectedCollection,
    font: &text::Font,
    size: (u32, u32),
    links: exact_core_plan::Links,
    launch: exact_origin_start::Launched,
    #[cfg(test)] inspect: impl FnOnce(&text::Measurer),
) -> Result<Collecting, String> {
    let measure = font.for_plan(selection.plan().plan());
    #[cfg(test)]
    inspect(&measure);
    let mut engine = Collecting::from_styled_selection(
        selection,
        1,
        Box::new(measure),
        viewport(size),
        links,
        Origin {
            app_id: launch.app_id,
            epoch: launch.epoch,
            draws: Draws::Live(Box::new(draw)),
        },
    )?;
    engine.engine_mut().deliver_list_seeks();
    Ok(engine)
}

pub(super) fn draw() -> [u8; 16] {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("system randomness for a new collection key");
    bytes
}

pub(super) fn clock(engine: &mut Collecting, start: Instant) -> Result<bool, String> {
    let elapsed = move || start.elapsed().as_secs_f64() * 1000.;
    if engine.live_clock(Box::new(elapsed)) != Verdict::Accepted {
        return Err("collection clock refused".into());
    }
    let plan = engine.engine().plan();
    Ok(exact_origin_state::time::reads_wall_clock(plan) || api::origin::has_datetime(plan))
}

/// No controls are mounted yet. The desktop can report preferences before the first size.
pub(super) fn first_size(
    events: &Receiver<Action>,
    seen: &mut appearance::Seen,
) -> Result<Option<(u32, u32)>, String> {
    loop {
        match events.recv() {
            Ok(Action::Size(w, h)) => return worker::dimensions(w, h).map(Some),
            Ok(Action::End) | Err(_) => return Ok(None),
            Ok(action) => seen.hear(&action),
        }
    }
}

pub(super) fn run<const MOTION: bool>(
    directory: std::path::PathBuf,
    app: api::App,
    envelope: exact_plan::collection::CollectionPlan,
    catalogue: vector::Catalogue,
    font: text::Font,
    mut channels: worker::Channels,
    dev: bool,
    #[cfg(any(feature = "script", feature = "providers"))] calls: Option<script::Connect>,
) -> Result<(), String> {
    let Some(size) = first_size(&channels.events, &mut channels.seen)? else {
        return Ok(());
    };
    channels.follow_turns(envelope.plan());
    let symbol = font.row;
    let path = directory.join("Origin");
    let mut startup = startup::Startup::new(&channels, size);
    let Some(mut session) = startup.connect(&app, envelope, path, font, dev)? else {
        return Ok(());
    };
    #[cfg(any(feature = "script", feature = "providers"))]
    let calls = calls
        .map(|open| open(session.engine.0.engine().plan(), channels.input.clone()))
        .transpose()?;
    let wall = WallPoll::start(wall::read)?;
    let zero = wall.origin;
    let timed = startup.open(&mut session.engine.0, &wall)?;
    let size = startup.size;
    channels.seen = startup.seen;
    let mut host = Device {
        wall: timed.then_some(wall),
        #[cfg(any(feature = "script", feature = "providers"))]
        calls,
        session,
        input: channels.input.clone(),
        size,
        view: Display {
            media: (!catalogue.is_empty() || !app.images.empty()).then(Box::default),
            ..Default::default()
        },
    };
    host.settle()?;
    worker::drive::<MOTION, _>(
        host,
        Default::default(),
        catalogue,
        app.images,
        symbol,
        zero,
        channels,
        #[cfg(feature = "signed-live")]
        None,
    )
}

struct Edit {
    target: Target,
    initial: Option<String>,
    changed: Option<String>,
}

/// What to show once the action of the same input has run.
#[cfg(feature = "context-menus")]
struct Asked {
    /// The menu to open or close.
    menu: Option<Binding>,
    /// The node that has the action, and the first turn that can run it.
    action: Option<(u32, u64)>,
    /// The text under the pointer, if no menu is named for it. It hears whether it can open a
    /// menu of its own.
    text: Option<(u32, futures_channel::oneshot::Sender<bool>)>,
}

#[derive(Default)]
pub(super) struct Display {
    identity: Option<ShownIdentity>,
    #[cfg(feature = "commands")]
    modal_serial: u64,
    #[cfg(feature = "commands")]
    launches: links::Launches,
    pub(super) aim: Vec<(u32, Aimed)>,
    focus_serial: u64,
    editor: Option<Edit>,
    scene: Snapshot,
    media: Option<Box<crate::host::Media>>,
    companion: TerminalCompanion,
    nav: Navigation,
    menus: exact_core_engine::terminal_menus::Menus,
    #[cfg(feature = "context-menus")]
    asked: Option<Asked>,
    /// `None` when the plan places no status item.
    #[cfg(feature = "tray")]
    placed: Option<crate::host::status::Placed>,
    #[cfg(feature = "tray")]
    pub(super) asks: std::collections::VecDeque<tray::Ask>,
    pub(super) fill: Option<bool>,
    pub(super) closes: bool,
    #[cfg(feature = "commands")]
    pub(super) unselect: bool,
    /// The texts of `postMessage` from the turns up to the scene's revision.
    #[cfg(feature = "surfaces")]
    messages: Vec<exact_core_engine::SurfaceMessage>,
    presented: Option<Painted>,
    typed: HashMap<u32, String>,
    scroll: HashMap<u32, f32>,
    pictures: HashMap<String, crate::Picture>,
    revision: Option<u64>,
    pub(super) dirty: bool,
    pub(super) held: bool,
}

struct Device {
    wall: Option<WallPoll>,
    #[cfg(any(feature = "script", feature = "providers"))]
    calls: Option<script::CollectionCalls<exact_engine_origin::Capability>>,
    session: Started<Local>,
    input: Sender<Action>,
    size: (u32, u32),
    view: Display,
}

impl Backend for Device {
    fn surface(&self) -> Surface<'_> {
        self.view.surface(&self.session.engine.0, self.size)
    }

    fn provider(&self) -> &impl Http {
        &()
    }
    fn aim(&mut self) -> Vec<(u32, Aimed)> {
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
    #[cfg(feature = "surfaces")]
    fn take_surface_messages(&mut self) -> Vec<exact_core_engine::SurfaceMessage> {
        std::mem::take(&mut self.view.messages)
    }
    fn take_screen(&mut self) -> Option<bool> {
        self.view.fill.take()
    }
    fn take_motions(&mut self) -> Vec<(u32, u32)> {
        self.session.engine.0.take_awaited_motions()
    }
    fn follow_window(&mut self, facts: WindowFacts) -> Result<(), String> {
        if facts.tell(&mut self.session.engine.0) {
            self.settle()?;
        }
        Ok(())
    }

    fn follow_hours(&mut self, hours: Option<language::Hours>) -> Result<(), String> {
        if language::follow_collection(&mut self.session.engine.0, hours) {
            self.settle()?;
        }
        Ok(())
    }

    fn show_layers(&mut self, layers: Vec<exact_core_engine::ShownLayer>) {
        self.session.engine.0.engine_mut().show_layers(layers);
    }

    fn stale(&self) -> bool {
        self.view.dirty
    }
    fn hold(&mut self) {
        self.view.held = true;
        self.view.dirty = false
    }
    fn present(
        &mut self,
        painted: Painted,
        _sizes: &[exact_image_api::ImageSize],
    ) -> Result<(), String> {
        self.view.present(&mut self.session.engine.0, painted);
        self.settle()
    }
    fn settle(&mut self) -> Result<(), String> {
        #[cfg(any(feature = "script", feature = "providers"))]
        if let Some(calls) = &mut self.calls {
            let engine = &mut self.session.engine.0;
            calls.receive(|capability, arrived| match arrived {
                script::Arrived::Reply(reply) => engine.deliver(capability, reply),
                #[cfg(feature = "providers")]
                script::Arrived::Value(sequence, value) => {
                    let verdict = engine.publish_module_value(capability, sequence, value);
                    while engine.run() != Verdict::Idle {}
                    verdict
                }
            });
        }
        turn(&mut self.session);
        #[cfg(any(feature = "script", feature = "providers"))]
        self.dispatch(false);
        self.view.update(&mut self.session.engine.0)
    }

    fn take_change(&mut self, target: Target, serial: u64) -> Option<String> {
        self.view.take_change(target, serial)
    }

    #[cfg(feature = "commands")]
    fn pick_files(&mut self, target: Target, wire: Option<&str>) -> Result<bool, String> {
        let accepted = self
            .view
            .pick_files(&mut self.session.engine.0, target, wire)?;
        self.settle()?;
        Ok(accepted)
    }

    fn input(&mut self, action: Action) -> Result<(), String> {
        #[cfg(feature = "providers")]
        let press = action.presses();
        self.view
            .input(&mut self.session.engine.0, &mut self.size, action)?;
        #[cfg(feature = "providers")]
        if press {
            // The replies that `settle` delivers can release calls that are not of this press.
            while self.session.engine.0.run() != Verdict::Idle {}
            self.dispatch(true);
        }
        self.settle()
    }

    fn deadline(&mut self) -> Option<f64> {
        let due = self.session.engine.0.timer_deadline().map(|(at, _)| at);
        self.wall.as_ref().map_or(due, |wall| wall.deadline(due))
    }
    fn wake(&mut self, now: f64) -> Result<(), String> {
        wall::run_timers(self.wall.as_mut(), now, &mut self.session.engine.0)?;
        self.settle()
    }
    fn finish(
        self,
        events: &Receiver<Action>,
        #[cfg(feature = "commands")] _: &super::windows::Ticket,
    ) -> Result<(), String> {
        #[cfg(any(feature = "script", feature = "providers"))]
        drop(self.calls);
        let notify = self.input;
        let closing = self.session.begin_close(move || {
            let _ = notify.send(Action::Wake);
        });
        drain(closing, events)
    }
}

#[cfg(any(feature = "script", feature = "providers"))]
impl Device {
    /// Send the calls that the engine released. Only those of a `press` can read the clipboard,
    /// and only its texts are written.
    fn dispatch(&mut self, press: bool) {
        use exact_engine_api::Calls;
        let Some(calls) = &mut self.calls else {
            return;
        };
        let engine = &mut self.session.engine.0;
        let mut sent = engine.take_calls();
        let cancelled = engine.take_cancelled();
        // An action can cancel the call that it has just sent.
        sent.retain(|call| !cancelled.contains(&Collecting::info(&call.capability).ticket));
        calls.retire(|capability| cancelled.contains(&Collecting::info(capability).ticket));
        let kind = |capability: &_| Some(Collecting::info(capability).kind);
        #[cfg(feature = "providers")]
        {
            // Only a press copies a text.
            let copied = script::copied(engine);
            let copied = if press { copied } else { Vec::new() };
            calls.send(copied, sent, |_| press, kind);
        }
        #[cfg(not(feature = "providers"))]
        calls.dispatch(sent, |_| press, kind);
    }
}

/// Deliver the store's answers, run the engine, and post the edits and reads that it released.
fn turn(session: &mut Started<Local>) {
    session.pump();
    while session.engine.0.run() != Verdict::Idle {}
    session.post_released();
}

pub(super) fn drain<
    E: Collection,
    D: exact_origin_start::Door<E::Capability> + exact_origin_start::AsyncClose,
>(
    mut closing: exact_origin_start::Closing<E, D>,
    events: &Receiver<Action>,
) -> Result<(), String> {
    let deadline = Instant::now() + LIMIT;
    loop {
        closing = match closing.pump() {
            CloseProgress::Closing(next) => next,
            CloseProgress::Closed(outcome) => {
                if outcome.unsaved > 0 || outcome.unconfirmed > 0 {
                    return Err(format!("Some edits may be missing ({} unsaved, {} unconfirmed). Reopen the app and check your changes.",outcome.unsaved,outcome.unconfirmed));
                }
                return if outcome.store_close.is_some() {
                    Err("Could not close the collection. Reopen the app to recover it.".into())
                } else {
                    Ok(())
                };
            }
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || events.recv_timeout(remaining).is_err() {
            return Err("Closing timed out. Reopen the app and check your changes.".into());
        }
    }
}

/// Whether the shown input for `node` was accepted in a turn since `from`.
#[cfg(feature = "context-menus")]
fn accepted(engine: &Collecting, node: u32, from: u64) -> bool {
    use exact_engine_api::Cause;
    engine.turns(from).iter().any(|turn| {
        let Cause::Event(Event::Shown { input, .. }) = &turn.cause else {
            return false;
        };
        let (Event::Press { node: at }
        | Event::MousePress { node: at, .. }
        | Event::Field { node: at, .. }) = input.as_ref()
        else {
            return false;
        };
        turn.verdict == Verdict::Accepted && *at == node
    })
}

/// Whether a command scrolls a list to the row with a key.
fn keyed(name: &str, args: &[Value]) -> bool {
    name == "scrollIntoView" && args.len() == 7
}

impl Display {
    #[cfg(feature = "tray")]
    pub(super) fn statuses(&self) -> &[crate::host::status::Status] {
        self.placed.as_ref().map_or(&[], |placed| placed.status())
    }

    pub(super) fn surface<'a>(&'a self, engine: &'a Collecting, size: (u32, u32)) -> Surface<'a> {
        Surface {
            #[cfg(feature = "commands")]
            collection_modal: Some(self.modal_serial),
            sampling: Default::default(),
            view: View {
                snapshot: &self.scene,
                companion: &self.companion,
                menus: Some(&self.menus),
                scroll: &self.scroll,
                #[cfg(feature = "pointing")]
                across: None,
                typed: &self.typed,
                #[cfg(feature = "slider")]
                slider: None,
                #[cfg(feature = "slider")]
                suggestions: None,
                pictures: &self.pictures,
                #[cfg(feature = "artwork")]
                artwork: None,
                #[cfg(feature = "dialogs")]
                actions: None,
                plan: engine.engine().plan(),
                #[cfg(feature = "places")]
                places: false,
                focus: None,
                caret: None,
                size,
            },
            nav: &self.nav,
            media: self.media.as_deref(),
            engine: engine.engine(),
            joins_press: false,
            presented: self.presented.as_ref(),
        }
    }

    pub(super) fn present(&mut self, engine: &mut Collecting, painted: Painted) {
        self.presented = Some(painted);
        self.held = false;
        if let Some(revision) = self.revision.take() {
            let shown = Acknowledgement {
                session: self.scene.header.session,
                generation: self.scene.header.generation,
                revision,
            };
            engine.acknowledge(shown);
            // A command on something that this scene was the first to show.
            #[cfg(feature = "commands")]
            {
                let commands = engine.take_host_commands(Some(shown));
                self.obey(commands);
            }
        }
    }
    /// Read the status items of the applied revision.
    #[cfg(feature = "tray")]
    fn place(&mut self, engine: &exact_core_engine::CoreEngine) {
        use crate::host::status;
        if self.placed.is_none() {
            return;
        }
        let (scene, companion) = (&self.scene, &self.companion);
        let shown = |node| {
            !self.nav.covered(scene, node)
                && !self.nav.inert(scene, companion, node)
                && !self.menus.hidden(scene, companion, node)
        };
        let commands = engine.desktop_commands(scene, shown, |_| None::<()>);
        let page = status::Page {
            snapshot: scene,
            companion,
        };
        let (placed, hidden) = page.place(commands);
        self.nav.hidden.extend(hidden);
        self.placed = Some(placed);
    }

    fn obey(&mut self, commands: Vec<exact_core_engine::HostCommand>) {
        for command in commands {
            use exact_core_engine::HostCommand::*;
            match command {
                #[cfg(feature = "tray")]
                FocusWindow => self.asks.push_back(tray::Ask::Show),
                #[cfg(feature = "tray")]
                HideWindow => self.asks.push_back(tray::Ask::Hide),
                Fullscreen(full) => self.fill = Some(full),
                #[cfg(feature = "commands")]
                ShowPicker { id, .. } => {
                    self.aim.push((id, Aimed::Picker));
                    self.dirty = true;
                }
                _ => {}
            }
        }
    }

    /// Hand the scroll commands of the last turns to the window, which owns the offsets.
    fn scroll(
        &mut self,
        engine: &exact_core_engine::CoreEngine,
        commands: Vec<(String, Vec<Value>)>,
    ) {
        let inert = |node| {
            self.nav.covered(&self.scene, node)
                || self.nav.inert(&self.scene, &self.companion, node)
                || self.menus.hidden(&self.scene, &self.companion, node)
        };
        for (name, args) in commands {
            let aim = if keyed(&name, &args) {
                reveal::row_aim(engine, &args).map(|(list, aim)| (list, Aimed::ScrollWithin(aim)))
            } else if name == "scrollIntoView" {
                let id = args.first().and_then(Value::as_str);
                let node = id.and_then(|id| reveal::named(&self.companion, id, inert));
                node.map(|node| (node, Aimed::Reveal(Align::read(&args[1..]))))
            } else {
                reveal::scroll_by(&args).and_then(|(id, delta)| {
                    let (companion, scene) = (&self.companion, &self.scene);
                    let node = reveal::scroller_in_front(engine, companion, scene, &id, inert)?;
                    Some((node, Aimed::ScrollBy(delta)))
                })
            };
            self.dirty |= aim.is_some();
            self.aim.extend(aim);
        }
    }

    pub(super) fn update(&mut self, engine: &mut Collecting) -> Result<(), String> {
        let commands = engine.take_host_commands(None);
        self.obey(commands);
        self.closes |= engine.take_window_close();
        if !self.held && self.revision.is_none() {
            #[cfg(feature = "commands")]
            if engine.take_terminal_dialog_change() {
                self.launches = links::Launches::default();
                self.modal_serial += 1;
                self.dirty = true;
            }
            let scrolls = engine.take_scroll_commands();
            // Mounted now, a row is in the revision that the scrolls after it read.
            for (_, args) in scrolls.iter().filter(|(name, args)| keyed(name, args)) {
                engine.engine_mut().mount_list_row(args);
            }
            if let Some((delta, companion)) =
                engine.take_revision_with_terminal(Some(&self.companion))?
            {
                if self.scene.header.revision == 0 {
                    let plan = engine.engine().plan();
                    #[cfg(feature = "tray")]
                    {
                        self.placed = crate::host::status::uses(plan).then(Default::default);
                    }
                    if cfg!(any(feature = "context-menus", feature = "tray"))
                        || api::origin::field_actions(plan)
                    {
                        self.identity = Some(engine.shown_identity());
                    }
                }
                #[cfg(feature = "commands")]
                {
                    self.launches = links::Launches::default();
                }
                self.scene.apply(&delta)?;
                if let Some(media) = self.media.as_deref_mut() {
                    media.read(engine.engine())?;
                }
                let core = engine.engine();
                let nav = Navigation::read(&self.scene, &companion, Default::default());
                let previous = std::mem::replace(&mut self.nav, nav);
                if let Some(visit) = core.back_top_visit() {
                    // The app can read top(nav) without mounting a scene entry for that visit.
                    self.nav.visit = visit;
                    self.nav.back = true;
                }
                if self.nav.visit != previous.visit || self.nav.panels != previous.panels {
                    self.editor = None;
                    self.typed.clear();
                    #[cfg(feature = "context-menus")]
                    self.menus.dismiss(0);
                }
                if let Some(edit) = &mut self.editor {
                    let t = edit.target;
                    if self.scene.item(t.node).is_none_or(|i| {
                        i.node.generation != t.generation
                            || i.node.flags & exact_scene::flag::DISABLED != 0
                    }) || companion.authored_inert(&self.scene, t.node)
                        || self.nav.covered(&self.scene, t.node)
                    {
                        self.editor = None;
                    } else if let Some(value) =
                        companion.nodes.get(&t.node).and_then(|m| m.value.as_ref())
                    {
                        if edit
                            .changed
                            .as_ref()
                            .or(edit.initial.as_ref())
                            .is_some_and(|last| last != value)
                        {
                            edit.initial = Some(value.clone());
                            edit.changed = None;
                        }
                    }
                }
                self.companion = companion;
                #[cfg(feature = "tray")]
                self.place(engine.engine());
                self.typed.retain(|node, _| {
                    self.companion
                        .nodes
                        .get(node)
                        .is_some_and(|m| m.value.is_none())
                });
                self.revision = Some(delta.header.revision);
                self.dirty = true;
            } else {
                // A dialog command can change the active scope without changing any nodes.
                let open = engine.engine().open_modals();
                if self.companion.open_modals != open {
                    self.companion.open_modals = open;
                    self.dirty = true;
                }
                self.dirty |= crate::host::Media::follow(&mut self.media, engine.engine())?;
                // A `showPicker` waited for this look at the scene.
                #[cfg(feature = "commands")]
                {
                    let commands = engine.take_host_commands(None);
                    self.obey(commands);
                }
            }
            self.scroll(engine.engine(), scrolls);
            // A frame in flight can hold back the revision that shows a new canvas. Its messages
            // stay in the engine until then.
            #[cfg(feature = "surfaces")]
            self.messages.extend(engine.take_surface_messages());
            let open = self.menus.hint.is_some();
            #[cfg(feature = "context-menus")]
            let open = open || !self.menus.stack.is_empty();
            if open && self.dirty {
                self.menus.refresh(&self.scene, &self.companion, |n| {
                    self.nav.covered(&self.scene, n)
                });
            }
            #[cfg(feature = "context-menus")]
            if let Some(Asked { menu, action, text }) = self.asked.take() {
                let ran = action.is_none_or(|(node, from)| accepted(engine, node, from));
                let shows = ran && !engine.take_prevented();
                if let Some((node, text)) = text {
                    let reached = self.scene.item(node).is_some()
                        && !self.nav.covered(&self.scene, node)
                        && !self.nav.inert(&self.scene, &self.companion, node)
                        && !self.companion.behind_dialog(&self.scene, node);
                    let _ = text.send(shows && reached);
                }
                let next = menu.filter(|_| shows).and_then(|menu| {
                    let covered = |n| self.nav.covered(&self.scene, n);
                    let open = &self.menus.stack;
                    let next = self.companion.rebind(&self.scene, &menu, open, covered);
                    next.filter(|next| next.same_menu(&menu))
                });
                if let Some(menu) = next {
                    if menu.anchor.is_some() {
                        self.menus.dismiss(0);
                    }
                    self.menus.activate(menu);
                    self.dirty = true;
                }
            }
            #[cfg(feature = "commands")]
            for (id, edit) in engine.take_editor_commands() {
                if let Some(node) = crate::host::editor_node(&self.companion, &id) {
                    self.aim.push((node, Aimed::Edit(edit)));
                    self.dirty = true;
                } else {
                    crate::host::unformatted(&edit, crate::host::NO_MARKDOWN);
                }
            }
            #[cfg(feature = "commands")]
            if engine.take_selection_clear() {
                self.unselect = true;
                self.dirty = true;
            }
        }
        Ok(())
    }

    pub(super) fn take_change(&mut self, target: Target, serial: u64) -> Option<String> {
        let edit = self
            .editor
            .as_mut()
            .filter(|e| e.target == target && self.focus_serial == serial)?;
        edit.changed
            .take()
            .filter(|s| Some(s) != edit.initial.as_ref())
    }

    #[cfg(feature = "commands")]
    fn dialog(
        &self,
        engine: &mut Collecting,
        button: Option<(Target, &str)>,
        name: &str,
        release: Option<exact_engine_api::MouseRelease>,
    ) -> Result<(), String> {
        let Some(dialog) = self.companion.dialog(name) else {
            return Ok(());
        };
        let generation = self
            .scene
            .item(dialog)
            .ok_or("Missing dialog")?
            .node
            .generation;
        let (node, stamp) = button
            .map(|(t, _)| (t.node, t.generation))
            .unwrap_or((dialog, generation));
        let input = exact_engine_api::DialogInput {
            release,
            dialog,
            generation,
            name: name.into(),
            command: button.map(|(_, action)| action.into()),
            top: self.companion.open_modals.last().cloned(),
        };
        let target = Target {
            visit: 0,
            node,
            generation: stamp,
        };
        self.shown_field(engine, target, FieldAction::Dialog(Box::new(input)))
    }

    fn field(
        &self,
        engine: &mut Collecting,
        target: Target,
        action: FieldAction,
    ) -> Result<(), String> {
        if !engine.engine().terminal_handles_field(target.node, &action) {
            return Ok(());
        }
        self.shown_field(engine, target, action)
    }

    fn shown_field(
        &self,
        engine: &mut Collecting,
        target: Target,
        action: FieldAction,
    ) -> Result<(), String> {
        self.shown(
            engine,
            target.generation,
            Event::Field {
                node: target.node,
                action,
            },
        )
    }

    fn shown(&self, engine: &mut Collecting, generation: u32, event: Event) -> Result<(), String> {
        let identity = self.identity.ok_or("Missing collection presentation")?;
        match engine.post_shown(identity, self.scene.header.revision, generation, event) {
            Verdict::Queued => Ok(()),
            why => Err(format!("Collection field action refused: {why:?}")),
        }
    }

    #[cfg(feature = "commands")]
    pub(super) fn pick_files(
        &mut self,
        engine: &mut Collecting,
        target: Target,
        wire: Option<&str>,
    ) -> Result<bool, String> {
        if !engine.engine().posted_is_empty() {
            return Ok(false);
        }
        let before = engine.next_turn_index();
        self.shown_field(engine, target, FieldAction::Files(wire.map(str::to_owned)))?;
        // run() can return an unrelated timer refusal. Only this input's
        // recorded disposition permits the worker to publish the copies.
        engine.run();
        let accepted = accepted(engine, target.node, before);
        if accepted
            && self.media.is_none()
            && engine
                .engine()
                .plan()
                .nodes
                .iter()
                .any(|n| n.node_type == exact_schema::NodeType::Image as u8)
        {
            self.media = Some(Box::default());
        }
        Ok(accepted)
    }

    pub(super) fn input(
        &mut self,
        engine: &mut Collecting,
        size: &mut (u32, u32),
        action: Action,
    ) -> Result<(), String> {
        let event = match action {
            Action::Size(w, h) => {
                *size = worker::dimensions(w, h)?;
                engine.resize(viewport(*size));
                self.dirty = true;
                return Ok(());
            }
            Action::Hint(opener) => {
                self.menus.hint = opener.and_then(|t| {
                    self.companion
                        .hint_binding(&self.scene, t.node, |n| self.nav.covered(&self.scene, n))
                        .map(Box::new)
                });
                self.dirty = true;
                return Ok(());
            }
            #[cfg(feature = "tray")]
            Action::Status(_, node, generation) => {
                let mut rows = self.placed.iter().flat_map(|placed| placed.icons());
                if !rows.any(|row| row.takes(node, generation)) {
                    return Ok(());
                }
                return self.shown(engine, generation, Event::Press { node });
            }
            #[cfg(feature = "notifications")]
            Action::Reminder(url) => {
                reminders::open(engine, &url);
                return Ok(());
            }
            #[cfg(feature = "surfaces")]
            Action::Drawn(event) => return event.apply(engine),
            Action::Moved(ended) => {
                engine.post(ended.event());
                return Ok(());
            }
            Action::Back(_) => {
                let core = engine.engine();
                let modal = self.companion.open_modals.last();
                if modal != core.open_modals().last()
                    || self.nav.back.then_some(self.nav.visit) != core.back_top_visit()
                {
                    return Ok(());
                }
                if let Some(id) = modal {
                    #[cfg(feature = "commands")]
                    return self.dialog(engine, None, id, None);
                    #[cfg(not(feature = "commands"))]
                    {
                        engine.close_terminal_modal_silently(id);
                        return Ok(());
                    }
                }
                if !self.nav.back {
                    return Ok(());
                }
                Event::Back
            }
            #[cfg(feature = "commands")]
            Action::Link(t, request) => return self.follow(engine, t, request),
            #[cfg(feature = "commands")]
            Action::Hover(t, bounds, mouse)
                if self
                    .companion
                    .nodes
                    .get(&t.node)
                    .is_some_and(|m| m.has_hover && !m.pointer_ignored) =>
            {
                return self.field(engine, t, FieldAction::Hover(bounds, mouse));
            }
            Action::Intersect(t, seen) => {
                let (inside, ratio) = (seen.inside, seen.ratio);
                return self.field(engine, t, FieldAction::Intersect { inside, ratio });
            }
            Action::Resize(t) => return self.field(engine, t, FieldAction::Resize),
            #[cfg(feature = "context-menus")]
            Action::Dismiss(_, _, depth) => {
                self.menus.dismiss(depth);
                self.dirty = true;
                return Ok(());
            }
            #[cfg(feature = "context-menus")]
            Action::Context(t, anchor, text) => {
                let (action, owner) = self.companion.context_owners(&self.scene, t.node);
                let _ = engine.take_prevented();
                let menu = owner.and_then(|node| {
                    let covered = |n| self.nav.covered(&self.scene, n);
                    self.companion
                        .context_binding(&self.scene, node, anchor, covered)
                });
                self.asked = Some(Asked {
                    menu,
                    action: action.map(|n| (n, engine.next_turn_index())),
                    text: text.filter(|_| owner.is_none()).map(|text| (t.node, text)),
                });
                let Some(node) = action else { return Ok(()) };
                let generation = self.scene.item(node).ok_or("Missing element")?;
                let generation = generation.node.generation;
                let action = FieldAction::ContextMenu;
                return self.shown(engine, generation, Event::Field { node, action });
            }
            #[cfg(feature = "context-menus")]
            Action::Menu(t, ..) | Action::Click(t, _) | Action::Press(t)
                if self
                    .companion
                    .nodes
                    .get(&t.node)
                    .is_some_and(|m| m.popover.is_some()) =>
            {
                let covered = |n| self.nav.covered(&self.scene, n);
                let open = &self.menus.stack;
                let menu = self
                    .companion
                    .menu_binding(&self.scene, t.node, open, covered);
                if menu.is_none() {
                    return Ok(());
                }
                let _ = engine.take_prevented();
                let acts = self.companion.nodes[&t.node].has_press;
                let turn = acts.then(|| (t.node, engine.next_turn_index()));
                self.asked = Some(Asked {
                    menu,
                    action: turn,
                    text: None,
                });
                if !acts {
                    return Ok(());
                }
                let release = match action {
                    Action::Menu(_, _, release) => release,
                    Action::Click(_, release) => Some(release),
                    _ => None,
                };
                let press = Event::Press { node: t.node };
                let event = release.map_or(press, |r| r.press(t.node));
                return self.shown(engine, t.generation, event);
            }
            Action::Click(t, _) | Action::Press(t) => {
                let (event, release) = if let Action::Click(_, sample) = action {
                    (sample.press(t.node), Some(sample))
                } else {
                    (Event::Press { node: t.node }, None)
                };
                #[cfg(feature = "commands")]
                if let Some(meta) = self
                    .companion
                    .nodes
                    .get(&t.node)
                    .filter(|m| m.href.is_some())
                {
                    // A shortcut can run its declared press handler, never the default link action.
                    return if meta.has_press {
                        self.shown(engine, t.generation, event)
                    } else {
                        Ok(())
                    };
                }
                #[cfg(feature = "commands")]
                if let Some((cmd, id)) = self
                    .companion
                    .nodes
                    .get(&t.node)
                    .and_then(|meta| meta.dialog_command.as_ref())
                {
                    return self.dialog(engine, Some((t, cmd)), id, release);
                }
                if release.is_some() && self.identity.is_some() {
                    return self.shown(engine, t.generation, event);
                }
                event
            }
            #[cfg(feature = "commands")]
            Action::Check(t, release) => {
                // Both inputs name the displayed mount. Core checks it again at delivery.
                let toggle = FieldAction::Control(exact_engine_api::ControlEdit::Toggle);
                self.shown_field(engine, t, toggle)?;
                let press = release.map_or(Event::Press { node: t.node }, |r| r.press(t.node));
                return self.shown(engine, t.generation, press);
            }
            #[cfg(feature = "commands")]
            Action::Control(t, edit) => {
                return self.shown_field(engine, t, FieldAction::Control(edit));
            }
            #[cfg(feature = "commands")]
            Action::Contact(t, contact) => {
                return self.shown_field(engine, t, FieldAction::Contact(contact));
            }
            #[cfg(feature = "commands")]
            Action::Select(t, selection) => {
                return self.shown_field(engine, t, FieldAction::Select(selection));
            }
            #[cfg(feature = "commands")]
            Action::Choose(t, _, choice) => {
                return self.shown_field(engine, t, FieldAction::Choose(choice));
            }
            #[cfg(feature = "commands")]
            Action::Pick(t, _, text) => {
                return self.shown(engine, t.generation, Event::Text { node: t.node, text });
            }
            Action::Editor(t, n, true, other)
                if self.identity.is_some() && n > self.focus_serial =>
            {
                self.focus_serial = n;
                let initial = engine.engine().terminal_needs_commit(t.node).then(|| {
                    crate::paint::field_value(&self.scene, &self.companion, &self.typed, t.node)
                        .to_owned()
                });
                self.editor = Some(Edit {
                    target: t,
                    initial,
                    changed: None,
                });
                return self.field(engine, t, FieldAction::Focus(other));
            }
            Action::Change(t, value) => return self.field(engine, t, FieldAction::Change(value)),
            #[cfg(feature = "commands")]
            Action::Formats(t, selection) => {
                return self.field(engine, t, FieldAction::Formats(selection));
            }
            Action::Editor(t, n, false, other)
                if n == self.focus_serial
                    && self.editor.as_ref().is_some_and(|e| e.target == t) =>
            {
                self.editor = None;
                return self.field(engine, t, FieldAction::Blur(other));
            }
            Action::Submit(t, n)
                if n == self.focus_serial
                    && self.editor.as_ref().is_some_and(|e| e.target == t) =>
            {
                return self.field(engine, t, FieldAction::Submit);
            }
            Action::Edit(t, _, text) => {
                if self
                    .companion
                    .nodes
                    .get(&t.node)
                    .and_then(|m| m.preferences.as_deref())
                    .is_some_and(|p| p.read_only)
                {
                    return Ok(());
                }
                if let Some(edit) = self
                    .editor
                    .as_mut()
                    .filter(|e| e.target == t && e.initial.is_some())
                {
                    edit.changed = Some(text.clone());
                }
                self.typed.insert(t.node, text.clone());
                self.dirty = true;
                Event::Text { node: t.node, text }
            }
            Action::Scroll(t, position)
                if self
                    .presented
                    .iter()
                    .flat_map(|p| &p.scrollers)
                    .any(|p| p.node == t.node) =>
            {
                // GTK reports every pixel for an observer, including steps inside the buffer.
                let core = engine.engine();
                if core.posted_is_empty()
                    && core
                        .scroll_quiet_interval(t.node)
                        .is_some_and(|(lo, hi)| (lo..hi).contains(&position.offset))
                    && core.scroll_moves_observers(t.node)
                    && engine.move_quiet_window(t.node, position.offset)
                {
                    return Ok(());
                }
                Event::Scroll {
                    node: t.node,
                    motion: ScrollMotion::Offset(position.offset),
                    position: Some(position),
                }
            }
            _ => return Ok(()),
        };
        engine.post(event);
        Ok(())
    }
}

#[cfg(test)]
#[path = "origin_tests.rs"]
pub(super) mod tests;
