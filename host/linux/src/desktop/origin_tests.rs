use super::*;
use crate::desktop::wait_tests::wait;
use futures_channel::mpsc::UnboundedReceiver;

#[cfg(all(feature = "clipboard", feature = "clipboard-rich"))]
#[path = "origin_tests/clipboard.rs"]
pub(in crate::desktop) mod clipboard;
#[path = "origin_tests/intersect.rs"]
mod intersect;
#[path = "origin_tests/menus.rs"]
mod menus;
#[path = "origin_tests/motions.rs"]
mod motions;
#[path = "origin_tests/pickers.rs"]
mod pickers;
#[path = "origin_tests/pointers.rs"]
mod pointers;
#[cfg(feature = "script-http")]
#[path = "origin_tests/requests.rs"]
mod requests;
#[path = "origin_tests/scroll.rs"]
mod scroll;
#[path = "origin_tests/sizes.rs"]
mod sizes;

pub(in crate::desktop) type Pages = UnboundedReceiver<Result<Frame, String>>;

#[track_caller]
pub(in crate::desktop) fn page(frames: &mut Pages) -> Frame {
    let next = wait(frames.next()).flatten();
    let frame = next.expect("collection worker did not present a frame");
    frame.unwrap()
}

pub(in crate::desktop) fn target(frame: &Frame, name: &str) -> Option<Target> {
    frame
        .controls
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.target)
}

#[track_caller]
pub(in crate::desktop) fn wait_for(
    input: &Sender<Action>,
    pages: &mut Pages,
    ready: impl Fn(&Frame) -> bool,
) -> Frame {
    loop {
        let frame = page(pages);
        if ready(&frame) {
            return frame;
        }
        input.send(Action::Presented(frame.receipt.id)).unwrap();
    }
}

pub(in crate::desktop) fn device(
    root: &std::path::Path,
    source: &str,
    entry: LaunchUrl,
    check: impl FnOnce(&Sender<Action>, &mut Pages),
) {
    let (input, mut pages, handle) = launch(root, source, entry);
    check(&input, &mut pages);
    input.send(Action::End).unwrap();
    handle.join().unwrap().unwrap();
}

pub(in crate::desktop) fn channels(
    entry: LaunchUrl,
    #[cfg(feature = "commands")] commands: bool,
) -> (worker::Channels, Pages) {
    let (frames, pages) = unbounded();
    let (input, events) = mpsc::channel();
    let channels = worker::Channels {
        opening: None,
        open_web: Box::new(|_| panic!("unexpected web link")),
        scale: 1,
        whole: false,
        drain_on_close: true,
        #[cfg(feature = "event-streams")]
        streams: String::new(),
        settings: None,
        seen: Default::default(),
        turns: None,
        entry,
        #[cfg(feature = "commands")]
        commands,
        #[cfg(feature = "commands")]
        port: None,
        frames,
        input,
        events,
    };
    (channels, pages)
}

pub(in crate::desktop) fn compiled(
    root: &std::path::Path,
    source: &str,
) -> (api::App, exact_plan::collection::CollectionPlan) {
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/notes/fixtures/local");
    let manifest = root.join("app.json");
    if !manifest.exists() {
        std::fs::copy(fixture.join("app.json"), manifest).unwrap();
    }
    let path = root.join("app.contract");
    std::fs::write(&path, source).unwrap();
    let compiled = contract::compile_path_collection_mapped(&path).unwrap();
    let (app, plan) = match std::fs::read_to_string(root.join("app.ts")) {
        #[cfg(feature = "script")]
        Ok(source) => {
            api::origin::describe_script(root, compiled.envelope, false, module(root, &source))
        }
        _ => api::origin::describe(root, compiled.envelope, false),
    }
    .unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let provider = app.provider(&plan);
    #[cfg(feature = "script-http")]
    if provider.app_http() {
        return admitted(api::origin::decode_sending(&bytes).unwrap(), provider).unwrap();
    }
    decode(&bytes, provider).unwrap()
}

/// The bytecode of app.ts, with the `grants` of an app that sends requests.
#[cfg(feature = "script")]
fn module(root: &std::path::Path, source: &str) -> Vec<u8> {
    use exact_js_ibex_compile::{compile_bundle, compile_module, BundleInput};
    let Ok(grants) = std::fs::read_to_string(root.join("grants")) else {
        return compile_module("app.ts", source).unwrap().bytes;
    };
    let exports = source.rfind("export {").unwrap()..source.len();
    let names = [("ask".to_owned(), "ask".to_owned())];
    let input = BundleInput::admit(source, exports.clone(), &names).unwrap();
    let module = compile_bundle("app.bundle.mjs", &input.with_http(), Some(exports)).unwrap();
    module.with_fetch_grants(&[grants]).bytes
}

/// What the program of `app` gives to [`run`].
#[cfg(any(feature = "script", feature = "providers"))]
fn connected(_app: &mut api::App, _plan: &exact_plan::Plan) -> Option<script::Connect> {
    #[cfg(feature = "script-http")]
    if _app.provider(_plan).app_http() {
        return script::connect::<std::sync::Arc<crate::app_files::AppFiles>>(_app);
    }
    #[cfg(feature = "script")]
    return script::connect::<()>(_app);
    #[cfg(not(feature = "script"))]
    None
}

fn launch(
    root: &std::path::Path,
    source: &str,
    entry: LaunchUrl,
) -> (
    Sender<Action>,
    Pages,
    std::thread::JoinHandle<Result<(), String>>,
) {
    #[cfg_attr(not(any(feature = "script", feature = "providers")), allow(unused_mut))]
    let (mut app, envelope) = compiled(root, source);
    #[cfg(any(feature = "script", feature = "providers"))]
    let calls = connected(&mut app, envelope.plan());
    start(
        root,
        app,
        envelope,
        entry,
        #[cfg(any(feature = "script", feature = "providers"))]
        calls,
    )
}

fn start(
    root: &std::path::Path,
    app: api::App,
    envelope: exact_plan::collection::CollectionPlan,
    entry: LaunchUrl,
    #[cfg(any(feature = "script", feature = "providers"))] calls: Option<script::Connect>,
) -> (
    Sender<Action>,
    Pages,
    std::thread::JoinHandle<Result<(), String>>,
) {
    entry.check(envelope.plan()).unwrap();
    #[cfg(feature = "commands")]
    let commands = app.provider(envelope.plan()) != api::Provider::Origin;
    let (channels, pages) = channels(
        entry,
        #[cfg(feature = "commands")]
        commands,
    );
    let input = channels.input.clone();
    let store = root.join("data");
    let drawings = vector::decode(&app).unwrap();
    let moves = matches!(
        app.provider(envelope.plan()),
        api::Provider::MotionWindow(_)
    );
    let handle = std::thread::spawn(move || {
        let font = text::Font {
            row: 20.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: Some(pango::FontDescription::from_string("Sans 12")),
        };
        let run = if moves { run::<true> } else { run::<false> };
        run(
            store,
            app,
            envelope,
            drawings,
            font,
            channels,
            false,
            #[cfg(any(feature = "script", feature = "providers"))]
            calls,
        )
    });
    input.send(Action::Size(540, 480)).unwrap();
    (input, pages, handle)
}

#[test]
fn seeded_device_entry_keeps_input_on_its_visit() {
    let source = r#"routes nav:
  home "/":
    note "/notes/:id"
type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state draft = ""
  action edit(v: string):
    draft = v
  action next:
    nav = go(nav, path("note", "2"))
  action restart:
    draft = "clean"
    nav = reset(nav, path("home"))
  action home:
    nav = go(nav, path("home"))
  view:
    column:
      if top(nav).name == "note":
        input value=draft input=edit submit=home aria-label="Title"
        button "Next" press=next
        button "Done" press=home
        text `Draft: ${draft}`
      else:
        text "All notes"
        input value=draft input=edit aria-label="Search"
        button "Reset" press=restart
        text `Search: ${draft}`
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;
    let entry = LaunchUrl::split(&["--url".into(), "/notes/1".into()])
        .unwrap()
        .0;
    let project = tempfile::tempdir().unwrap();
    device(project.path(), source, entry, |input, pages| {
        let send = |action| input.send(action).unwrap();
        let first = page(pages);
        assert_eq!(first.url, "/notes/1");
        let back = first.back.unwrap();
        let field = target(&first, "Title").unwrap();
        send(Action::Presented(first.receipt.id));
        send(Action::Press(target(&first, "Next").unwrap()));
        let second = wait_for(input, pages, |f| f.url == "/notes/2");
        // Every control has the same name and value. Only the visit changed.
        assert_ne!(second.back, Some(back));
        let current = second.back.unwrap();
        send(Action::Editor(field, 1, true, None));
        send(Action::Edit(field, 1, "old".into()));
        send(Action::Submit(field, 1));
        send(Action::Editor(field, 1, false, None));
        send(Action::Press(target(&first, "Done").unwrap()));
        send(Action::Back(back));
        send(Action::Size(520, 480));
        send(Action::Presented(second.receipt.id));
        let still = wait_for(input, pages, |f| f.size == (520, 480));
        assert_eq!(still.url, "/notes/2");
        assert_eq!(still.back, Some(current));
        assert!(target(&still, "Draft: old").is_none());
        send(Action::Presented(still.receipt.id));
        send(Action::Edit(
            target(&still, "Title").unwrap(),
            2,
            "new".into(),
        ));
        let edited = wait_for(input, pages, |f| target(f, "Draft: new").is_some());
        send(Action::Presented(edited.receipt.id));
        send(Action::Back(current));
        let returned = wait_for(input, pages, |f| f.url == "/notes/1");
        assert_ne!(returned.back, first.back);
        send(Action::Presented(returned.receipt.id));
        send(Action::Back(returned.back.unwrap()));
        let list = wait_for(input, pages, |f| target(f, "All notes").is_some());
        assert_eq!(list.url, "/");
        assert!(list.back.is_none());
        let search = target(&list, "Search").unwrap();
        send(Action::Presented(list.receipt.id));
        send(Action::Press(target(&list, "Reset").unwrap()));
        let fresh = wait_for(input, pages, |f| target(f, "Search: clean").is_some());
        assert!(fresh.back.is_none());
        send(Action::Edit(search, 3, "stale".into()));
        send(Action::Size(530, 480));
        send(Action::Presented(fresh.receipt.id));
        let settled = wait_for(input, pages, |f| f.size == (530, 480));
        assert!(target(&settled, "Search: clean").is_some());
        assert_ne!(search.visit, target(&settled, "Search").unwrap().visit);
    });
}

#[test]
fn seeded_device_fields_commit_in_order_and_survive_close() {
    let project = tempfile::tempdir().unwrap();
    let source = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state draft = ""
  state log = ""
  action visit(tag: string, e: FocusEvent):
    log = log + tag + e.target
  action enter:
    log = log + "F"
  action typeDraft(v: string):
    draft = v
  action commit(v: string):
    log = log + "C" + v
  action leave:
    log = log + "B"
  action save:
    write saved = notes.add(Note(title=draft))
  view:
    column focusin=visit("+") focusout=visit("-"):
      if !pending(notes):
        input id="t" value=draft input=typeDraft change=commit focus=enter blur=leave submit=save aria-label="Title"
        text `Events: ${log}`
      list virtualized=true height=240 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;
    device(
        project.path(),
        source,
        LaunchUrl::default(),
        |input, pages| {
            let send = |a| input.send(a).unwrap();
            let first = wait_for(input, pages, |f| target(f, "Title").is_some());
            let t = target(&first, "Title").unwrap();
            send(Action::Presented(first.receipt.id));
            send(Action::Editor(t, 1, true, None));
            send(Action::Edit(t, 1, "A".into()));
            send(Action::Edit(t, 2, "Ash".into()));
            send(Action::Editor(t, 1, false, None));
            send(Action::Editor(t, 1, false, None));
            send(Action::Editor(t, 1, true, None));
            send(Action::Editor(t, 2, true, None));
            send(Action::Editor(t, 1, false, None));
            send(Action::Edit(t, 3, "other".into()));
            send(Action::Edit(t, 4, "Ash".into()));
            send(Action::Editor(t, 2, false, None));
            send(Action::Size(520, 470));
            let log = wait_for(input, pages, |f| f.size == (520, 470));
            assert!(target(&log, "Events: F+tCAshB-tF+tB-t").is_some());
            send(Action::Presented(log.receipt.id));
            send(Action::Editor(t, 3, true, None));
            send(Action::Edit(t, 5, "Oak".into()));
            send(Action::Submit(t, 3));
        },
    );
    device(
        project.path(),
        source,
        LaunchUrl::default(),
        |input, pages| {
            let list = wait_for(input, pages, |f| target(f, "Title").is_some());
            assert_eq!(list.controls.iter().filter(|c| c.name == "Oak").count(), 1);
            assert!(target(&list, "Ash").is_none());
        },
    );
}

#[test]
fn seeded_change_rechecks_the_visit_before_blur() {
    let project = tempfile::tempdir().unwrap();
    let source = r#"routes nav:
  home "/":
    done "/done"
type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state title = ""
  state left = 0
  action edit(v: string):
    title = v
  action commit(v: string):
    nav = push(nav, path("done"))
  action leave:
    left = left + 1
  action clear:
    title = ""
  view:
    column:
      input value=title input=edit change=commit blur=leave submit=clear aria-label="Title"
      text `Blurs: ${left}`
      text top(nav).name
      list virtualized=true height=100 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;
    device(
        project.path(),
        source,
        LaunchUrl::default(),
        |input, pages| {
            let send = |a| input.send(a).unwrap();
            let first = page(pages);
            let field = target(&first, "Title").unwrap();
            send(Action::Presented(first.receipt.id));
            send(Action::Editor(field, 1, true, None));
            send(Action::Edit(field, 1, "clear".into()));
            send(Action::Submit(field, 1));
            send(Action::Editor(field, 1, false, None));
            send(Action::Size(510, 470));
            let cleared = wait_for(input, pages, |f| f.size == (510, 470));
            assert_eq!(cleared.url, "/");
            assert!(target(&cleared, "Blurs: 1").is_some());
            send(Action::Presented(cleared.receipt.id));
            send(Action::Editor(field, 2, true, None));
            send(Action::Edit(field, 2, "leave".into()));
            send(Action::Editor(field, 2, false, None));
            send(Action::Size(520, 470));
            let done = wait_for(input, pages, |f| f.size == (520, 470));
            assert_eq!(done.url, "/done");
            assert_ne!(field.visit, target(&done, "Title").unwrap().visit);
            assert!(target(&done, "Blurs: 1").is_some());
        },
    );
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_commands_recheck_the_winner_and_save_before_close() {
    let project = tempfile::tempdir().unwrap();
    let source = include_str!("../../../../apps/notes/fixtures/local/app.contract")
        .replace(r#"button "Add note" press=add"#, r#"button "First" disabled=(draft != "") press=add -exact-menu="file" aria-keyshortcuts="Meta+S"
        button "Add note" press=add -exact-menu="file" aria-keyshortcuts="Control+S""#);
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let send = |a| input.send(a).unwrap();
            let list = wait_for(input, pages, |f| target(f, "New note").is_some());
            let field = target(&list, "New note").unwrap();
            let first = target(&list, "First").unwrap();
            let save = target(&list, "Add note").unwrap();
            let key = commands::Chord::authored("Control+S").unwrap();
            assert!(list.commands.owns(first, Some(&key)));
            assert!(!list.commands.owns(save, Some(&key)));
            assert!(list.commands.owns(save, None));
            send(Action::Presented(list.receipt.id));
            send(Action::Editor(field, 1, true, None));
            send(Action::Edit(field, 1, "Ma".into()));
            send(Action::Command(first, Some(key.clone())));
            send(Action::Command(first, None));
            send(Action::Size(520, 420));
            let held = wait_for(input, pages, |f| f.size == (520, 420));
            assert!(!held.commands.owns(first, None));
            assert!(held.commands.owns(save, Some(&key)));
            // End arrives while the old spelling is still on screen.
            send(Action::Edit(field, 2, "Maple".into()));
            send(Action::Command(save, Some(key)));
            send(Action::Edit(field, 3, "unsaved".into()));
        },
    );
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let list = wait_for(input, pages, |f| target(f, "New note").is_some());
            let notes: Vec<_> = list
                .controls
                .iter()
                .filter_map(|c| c.meta.test_id.as_deref()?.strip_prefix("open-"))
                .collect();
            assert_eq!(notes, ["Maple"]);
        },
    );
}

fn with_controls(declarations: &str, controls: &str) -> String {
    include_str!("../../../../apps/notes/fixtures/local/app.contract")
        .replace("  action add:", &format!("{declarations}\n  action add:"))
        .replace(r#"button "Add note" press=add testId="add""#, controls)
}

fn saved_by_controls(
    declarations: &str,
    controls: &str,
    edit: impl FnOnce(&Frame, &Sender<Action>),
) -> Vec<String> {
    let project = tempfile::tempdir().unwrap();
    let source = with_controls(declarations, controls);
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let list = wait_for(input, pages, |f| target(f, "New note").is_some());
            input.send(Action::Presented(list.receipt.id)).unwrap();
            edit(&list, input);
        },
    );
    let mut saved = vec![];
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let list = wait_for(input, pages, |f| target(f, "New note").is_some());
            saved = list
                .controls
                .iter()
                .filter_map(|c| c.meta.test_id.as_deref()?.strip_prefix("open-"))
                .map(str::to_owned)
                .collect();
        },
    );
    saved.sort();
    saved
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_toggle_keeps_only_accepted_writes() {
    use exact_core_engine::forms::ControlEdit::Toggle;
    // Eight more writes exceed the public turn's limit only if input already wrote.
    let extra = "    write notes.add(Note(title=\"Overflow\", updatedAt=1))\n".repeat(8);
    let saved = saved_by_controls(
        &format!(
            r#"  state locked = false
  action lock(v: bool):
    locked = v
  action skip(v: bool):
    write notes.add(Note(title="Disabled", updatedAt=1))
  action accept(v: bool):
    write notes.add(Note(title="Input", updatedAt=1))
  action overflow(v: bool):
{extra}"#
        ),
        r#"input type="checkbox" checked=locked input=lock change=skip disabled=locked aria-label="Lock"
        input type="checkbox" switch input=accept change=overflow aria-label="Confirm""#,
        |list, input| {
            for label in ["Lock", "Confirm"] {
                input
                    .send(Action::Control(target(list, label).unwrap(), Toggle))
                    .unwrap();
            }
        },
    );
    assert_eq!(saved, ["Input"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_dialogs_keep_accepted_writes_and_reject_retired_presses() {
    let project = tempfile::tempdir().unwrap();
    let source = include_str!("../../../../apps/notes/fixtures/local/app.contract")
        .replace(
            "  action add:",
            r#"  state guard = true
  state attempts = 0
  action blocked:
    attempts = attempts + 1
    preventDefault()
  action check:
    if guard:
      guard = false
      preventDefault()
    else:
      write notes.add(Note(title="Cancel", updatedAt=2))
  action confirmed(e: MouseEvent):
    write notes.add(Note(title=`Press${e.detail}`, updatedAt=1))
  action finished:
    write notes.add(Note(title="Close", updatedAt=3))
  action add:"#,
        )
        .replace(
            r#"button "Add note" press=add testId="add""#,
            r#"button "Ask" commandfor="ask" command="show-modal"
        dialog id="ask" width=340 height=300 aria-label="Save?" cancel=check close=finished:
          text `Attempts ${attempts}`
          button "Blocked" press=blocked commandfor="ask" command="close"
          button "Save" press=confirmed commandfor="ask" command="request-close"
          button "Keep" commandfor="ask" command="close""#,
        );
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let send = |a| input.send(a).unwrap();
            let show = |pages: &mut Pages| {
                let frame = wait_for(input, pages, |f| {
                    target(f, "Ask").is_some() && f.dialog.is_none()
                });
                send(Action::Presented(frame.receipt.id));
                send(Action::Press(target(&frame, "Ask").unwrap()));
                let dialog = wait_for(input, pages, |f| f.dialog.is_some());
                send(Action::Presented(dialog.receipt.id));
                dialog
            };
            let first = show(pages);
            let old = target(&first, "Save").unwrap();
            send(Action::Press(target(&first, "Blocked").unwrap()));
            let blocked = wait_for(input, pages, |f| target(f, "Attempts 1").is_some());
            assert_eq!(blocked.back, first.back);
            send(Action::Presented(blocked.receipt.id));
            send(Action::Back(first.back.unwrap()));
            send(Action::Size(530, 470));
            let guarded = wait_for(input, pages, |f| f.size == (530, 470));
            assert!(guarded.dialog.is_some());
            send(Action::Presented(guarded.receipt.id));
            send(Action::Press(target(&guarded, "Keep").unwrap()));
            let second = show(pages);
            assert_ne!(second.back, first.back);
            send(Action::Press(old));
            send(Action::Back(first.back.unwrap()));
            send(Action::Size(510, 460));
            let current = wait_for(input, pages, |f| f.size == (510, 460));
            assert_eq!(current.back, second.back);
            send(Action::Presented(current.receipt.id));
            send(Action::Click(
                target(&current, "Save").unwrap(),
                crate::Held::default().release([10., 12.], Some([2., 4.]), 2),
            ));
            let done = wait_for(input, pages, |f| f.dialog.is_none());
            assert!(target(&done, "Ask").is_some());
        },
    );
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let page = wait_for(input, pages, |f| target(f, "Ask").is_some());
            let mut titles: Vec<_> = page
                .controls
                .iter()
                .filter_map(|c| c.meta.test_id.as_deref()?.strip_prefix("open-"))
                .collect();
            titles.sort_unstable();
            assert_eq!(titles, ["Cancel", "Close", "Close", "Press2"]);
        },
    );
}

#[cfg(feature = "commands")]
#[test]
fn seeded_a_close_call_clears_the_item_of_a_collection_dialog() {
    let project = tempfile::tempdir().unwrap();
    let source = include_str!("../../../../apps/notes/fixtures/local/app.contract")
        .replace(
            "  action add:",
            r#"  state pending: string? = none
  derive target = match pending { case some(id) => id, case none => "none" }
  action ask:
    pending = some("A12")
  action leave:
    close("remove")
  action finish:
    write notes.add(Note(title=`Closed ${target}`, updatedAt=1))
  action add:"#,
        )
        .replace(
            r#"button "Add note" press=add testId="add""#,
            r#"button "Ask" press=ask
        text `Item ${target}`
        dialog id="remove" bind=pending close=finish width=340 height=300 aria-label="Remove?":
          button "Leave" press=leave"#,
        );
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let send = |a| input.send(a).unwrap();
            // The item is `none` again after each close, so the next press opens the dialog.
            for _ in 0..2 {
                let list = wait_for(input, pages, |f| {
                    f.dialog.is_none() && target(f, "Ask").is_some()
                });
                send(Action::Presented(list.receipt.id));
                send(Action::Press(target(&list, "Ask").unwrap()));
                let dialog = wait_for(input, pages, |f| f.dialog.is_some());
                send(Action::Presented(dialog.receipt.id));
                send(Action::Press(target(&dialog, "Leave").unwrap()));
            }
            wait_for(input, pages, |f| {
                let closed = |c: &&Control| c.name == "Closed A12";
                f.dialog.is_none() && f.controls.iter().filter(closed).count() == 2
            });
        },
    );
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_dialogs_reopen_in_place_and_keep_a_write_if_close_refuses() {
    let project = tempfile::tempdir().unwrap();
    let extra = "      write notes.add(Note(title=\"Overflow\", updatedAt=1))\n".repeat(8);
    let source = include_str!("../../../../apps/notes/fixtures/local/app.contract")
        .replace("  action add:", &format!(r#"  action reopen:
    close("ask")
    showModal("ask")
  state kept = false
  action keep:
    kept = true
    write notes.add(Note(title="Kept", updatedAt=1))
  action overflow:
    if kept:
{extra}  action add:"#))
        .replace(r#"button "Add note" press=add testId="add""#, r#"button "Ask" commandfor="ask" command="show-modal" -exact-menu="file" aria-keyshortcuts="Control+S"
        dialog id="ask" role="alertdialog" aria-label="Save?" cancel=reopen close=overflow:
          button "Confirm" press=keep commandfor="ask" command="close""#);
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let send = |a| input.send(a).unwrap();
            let list = wait_for(input, pages, |f| target(f, "Ask").is_some());
            let ask = target(&list, "Ask").unwrap();
            let key = commands::Chord::authored("Control+S").unwrap();
            assert!(list.commands.owns(ask, Some(&key)));
            send(Action::Presented(list.receipt.id));
            send(Action::Command(ask, Some(key)));
            let first = wait_for(input, pages, |f| f.dialog.is_some());
            assert!(!first.commands.owns(ask, None));
            send(Action::Presented(first.receipt.id));
            send(Action::Back(first.back.unwrap()));
            let reopened = page(pages);
            assert!(reopened.dialog.is_some());
            assert_ne!(reopened.back, first.back);
            send(Action::Presented(reopened.receipt.id));
            send(Action::Press(target(&first, "Confirm").unwrap()));
            send(Action::Size(510, 460));
            let current = wait_for(input, pages, |f| f.size == (510, 460));
            assert_eq!(current.back, reopened.back);
            send(Action::Presented(current.receipt.id));
            send(Action::Press(target(&current, "Confirm").unwrap()));
            let done = wait_for(input, pages, |f| f.dialog.is_none());
            assert!(done.commands.owns(ask, None));
        },
    );
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let list = wait_for(input, pages, |f| target(f, "Ask").is_some());
            assert!(target(&list, "Kept").is_some());
            assert!(target(&list, "Overflow").is_none());
        },
    );
}

#[cfg(feature = "commands")]
pub(in crate::desktop) fn click(
    frame: &Frame,
    name: &str,
) -> (Action, futures_channel::oneshot::Receiver<links::Grant>) {
    let control = frame.controls.iter().find(|c| c.name == name).unwrap();
    let release = crate::Held::default().release([10., 12.], Some([2., 4.]), 2);
    let link = control.link.as_ref().unwrap();
    link.request(control.target, Some(release))
}

#[cfg(feature = "commands")]
pub(in crate::desktop) fn approval(input: &Sender<Action>, frame: &Frame) -> links::Grant {
    let (help, reply) = click(frame, "Help");
    input.send(help).unwrap();
    match wait(reply) {
        Some(Ok(grant)) => grant,
        _ => panic!("No browser approval for the displayed link"),
    }
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_links_recheck_the_destination_after_an_edit() {
    let source = r#"routes nav:
  home "/":
    note "/notes/:id"
type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state draft = "1"
  action edit(v: string):
    draft = v
  action mark(e: MouseEvent):
    write notes.add(Note(title=`${draft} at ${e.clientX} ${e.offsetX} ${e.detail}`))
  view:
    column:
      if top(nav).name == "note":
        text `Detail ${top(nav).params.id}`
      else:
        if !pending(notes):
          text "Ready"
        input value=draft input=edit aria-label="Number"
        link href=path("note", draft) aria-label="Read note":
          text "Read note"
        link href="https://example.com/help" aria-label="Help":
          text "Help"
        link href=draft aria-label="Preview":
          text "Preview"
        link href="/notes/3" press=mark aria-label="Mark note":
          text "Mark note"
        list virtualized=true height=200 estimated-item-height=48:
          for n in notes:
            row height=48:
              text `Saved ${n.title}`
"#;
    let project = tempfile::tempdir().unwrap();
    device(
        project.path(),
        source,
        LaunchUrl::default(),
        |input, pages| {
            let send = |a| input.send(a).unwrap();
            // Opening the list changes the revision and retires the link's handler.
            let list = wait_for(input, pages, |f| target(f, "Ready").is_some());
            send(Action::Presented(list.receipt.id));
            let row = list
                .controls
                .iter()
                .find(|c| c.name == "Read note")
                .unwrap();
            assert!(row.enabled);
            let old = row.target;
            send(Action::Edit(
                target(&list, "Number").unwrap(),
                1,
                "2".into(),
            ));
            send(click(&list, "Read note").0);
            send(click(&list, "Mark note").0);
            send(Action::Size(517, 480));
            let edited = wait_for(input, pages, |f| f.size == (517, 480));
            assert_eq!(edited.url, "/");
            assert_eq!(target(&edited, "Read note"), Some(old));
            assert!(target(&edited, "Saved 2 at 10 2 2").is_none());
            send(Action::Presented(edited.receipt.id));
            send(click(&edited, "Mark note").0);
            let marked = wait_for(input, pages, |f| target(f, "Saved 2 at 10 2 2").is_some());
            assert_eq!(marked.url, "/");
            send(Action::Presented(marked.receipt.id));
            send(click(&marked, "Read note").0);
            let detail = wait_for(input, pages, |f| target(f, "Detail 2").is_some());
            assert_eq!(detail.url, "/notes/2");
            send(Action::Presented(detail.receipt.id));
            send(Action::Back(detail.back.unwrap()));
            let list = wait_for(input, pages, |f| target(f, "Read note").is_some());
            assert_eq!(list.url, "/");
            send(Action::Presented(list.receipt.id));
            send(Action::Edit(
                target(&list, "Number").unwrap(),
                2,
                "https://example.com/help?note=private".into(),
            ));
            send(Action::Size(518, 480));
            let edited = wait_for(input, pages, |f| f.size == (518, 480));
            send(Action::Presented(edited.receipt.id));
            assert!(
                !edited
                    .controls
                    .iter()
                    .find(|c| c.name == "Preview")
                    .unwrap()
                    .enabled
            );
            let (unknown, mut denied) = click(&edited, "Preview");
            send(unknown);
            let mut opened = None;
            approval(input, &edited).submit(|url| opened = Some(url.to_owned()));
            assert!(denied.try_recv().is_err());
            assert_eq!(opened.as_deref(), Some("https://example.com/help"));
        },
    );
}

const ROUTED_NOTES: &str = r#"routes nav:
  home "/":
    note "/notes/:id"
type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  view:
    column:
      if top(nav).name == "note":
        text `Note ${top(nav).params.id}`
      else:
        text "All notes"
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          text n.title
"#;

#[cfg(feature = "notifications")]
#[test]
fn seeded_stale_reminder_keeps_the_collection_open() {
    let root = tempfile::tempdir().unwrap();
    device(
        root.path(),
        ROUTED_NOTES,
        LaunchUrl::default(),
        |input, pages| {
            let list = page(pages);
            input.send(Action::Presented(list.receipt.id)).unwrap();
            input.send(Action::Reminder("/removed/42".into())).unwrap();
            input.send(Action::Reminder("/notes/42".into())).unwrap();
            let note = wait_for(input, pages, |f| f.url == "/notes/42");
            assert!(target(&note, "Note 42").is_some());
        },
    );
}

#[test]
fn seeded_device_recovery_preserves_the_route_and_rejects_duplicate_retry() {
    let root = tempfile::tempdir().unwrap();
    let source = ROUTED_NOTES;
    let (owner, mut first, handle) = launch(root.path(), source, LaunchUrl::default());
    let list = page(&mut first);
    assert!(target(&list, "All notes").is_some());
    owner.send(Action::Presented(list.receipt.id)).unwrap();
    let route = "/notes/7";
    let entry = LaunchUrl::split(&["--url".into(), route.into()]).unwrap().0;
    let (input, mut pages, other) = launch(root.path(), source, entry);
    let denied = page(&mut pages);
    assert!(denied.controls.is_empty());
    assert_eq!(denied.receipt.id, 0);
    let prompt = denied.refusal.unwrap();
    assert!(prompt.message.contains("store is busy"));
    let send = |a| input.send(a).unwrap();
    send(Action::Size(512, 440));
    send(Action::Retry(prompt.id));
    send(Action::Retry(prompt.id));
    let again = page(&mut pages).refusal.unwrap();
    assert_ne!(again.id, prompt.id);
    owner.send(Action::End).unwrap();
    handle.join().unwrap().unwrap();
    send(Action::Retry(prompt.id));
    send(Action::Size(525, 445));
    send(Action::Retry(again.id));
    let opened = page(&mut pages);
    assert_eq!(opened.size, (525, 445));
    assert_eq!(opened.url, route);
    assert!(target(&opened, "Note 7").is_some());
    send(Action::Presented(opened.receipt.id));
    send(Action::Retry(again.id));
    send(Action::Back(opened.back.unwrap()));
    let list = wait_for(&input, &mut pages, |f| target(f, "All notes").is_some());
    assert_eq!(list.url, "/");
    send(Action::End);
    other.join().unwrap().unwrap();
}

#[cfg(feature = "commands")]
#[test]
fn seeded_text_commands_reach_an_unchanged_device_frame() {
    let project = tempfile::tempdir().unwrap();
    let source = include_str!("../../../../apps/notes/fixtures/local/app.contract")
        .replace(
            "  action add:",
            "  action choose:\n    selectText(\"note\")\n  action add:",
        )
        .replace("input value=draft", "input id=\"note\" value=draft")
        .replace(
            r#"button "Add note" press=add"#,
            r#"button "Choose" press=choose"#,
        );
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let first = wait_for(input, pages, |f| target(f, "Choose").is_some());
            let button = target(&first, "Choose").unwrap();
            let field = target(&first, "New note").unwrap();
            input.send(Action::Presented(first.receipt.id)).unwrap();
            input.send(Action::Press(button)).unwrap();
            let command = page(pages);
            assert_eq!(
                command.aim,
                [(
                    field.node,
                    crate::host::Aimed::Edit(exact_core_engine::EditorCommand::Select)
                )]
            );
            input.send(Action::Presented(command.receipt.id)).unwrap();
            input.send(Action::Size(522, 462)).unwrap();
            let resized = wait_for(input, pages, |f| f.size == (522, 462));
            assert!(resized.aim.is_empty());
        },
    );
}

#[cfg(feature = "script")]
#[test]
fn seeded_notebook_script_recovers_and_closing_still_saves_the_note() {
    let root = tempfile::tempdir().unwrap();
    let source = include_str!("../../../../apps/notes/fixtures/local/app.contract")
        .replace("  resource wall", "  resource summary = heading(draft) as shape string else empty()\n  resource wall")
        .replace("    column gap=8:", "    column gap=8:\n      text summary\n      if failed(summary):\n        text \"Preview failed\"");
    std::fs::write(
        root.path().join("app.ts"),
        r#"
        export function heading(s: string): string {
            if (s === "fail") throw new Error("No preview");
            return "Title " + (s || "empty");
        }"#,
    )
    .unwrap();
    device(
        root.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let first = wait_for(input, pages, |f| {
                target(f, "New note").is_some() && target(f, "Title empty").is_some()
            });
            let field = target(&first, "New note").unwrap();
            let send = |action| input.send(action).unwrap();
            send(Action::Presented(first.receipt.id));
            send(Action::Editor(field, 1, true, None));
            send(Action::Edit(field, 1, "fail".into()));
            let failed = wait_for(input, pages, |f| target(f, "Preview failed").is_some());
            send(Action::Presented(failed.receipt.id));
            send(Action::Edit(field, 2, "Elm".into()));
            send(Action::Edit(field, 3, "Oak".into()));
            let ready = wait_for(input, pages, |f| target(f, "Title Oak").is_some());
            assert!(target(&ready, "Preview failed").is_none());
            send(Action::Presented(ready.receipt.id));
            send(Action::Edit(field, 4, "Pine".into()));
            send(Action::Press(target(&ready, "Add note").unwrap()));
        },
    );
    device(
        root.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            wait_for(input, pages, |f| {
                f.controls
                    .iter()
                    .any(|c| c.meta.test_id.as_deref() == Some("open-Pine"))
            });
        },
    );
}

#[test]
fn seeded_collection_click_without_field_actions() {
    let project = tempfile::tempdir().unwrap();
    let source = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state n = 0
  action add(e: MouseEvent):
    n = e.detail
  view:
    column:
      button "Add" press=add
      text `Count ${n}`
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
"#;
    device(
        project.path(),
        source,
        LaunchUrl::default(),
        |input, pages| {
            let f = page(pages);
            input.send(Action::Presented(f.receipt.id)).unwrap();
            input
                .send(Action::Click(
                    target(&f, "Add").unwrap(),
                    crate::Held::default().release([10., 12.], Some([2., 4.]), 2),
                ))
                .unwrap();
            wait_for(input, pages, |f| target(f, "Count 2").is_some());
        },
    );
}

/// Sends an action and shows the frame that answers it.
#[cfg(feature = "context-menus")]
#[track_caller]
fn after(
    input: &Sender<Action>,
    pages: &mut Pages,
    action: Action,
    ready: impl Fn(&Frame) -> bool,
) -> Frame {
    input.send(action).unwrap();
    let frame = wait_for(input, pages, ready);
    input.send(Action::Presented(frame.receipt.id)).unwrap();
    frame
}

#[cfg(feature = "context-menus")]
const CHANGING_MENUS: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state name = "Options"
  state first = true
  state pressed = "none"
  action rename:
    name = name == "Options" ? "Choices" : "Options"
  action turn:
    first = !first
  action ask:
    pressed = "asked"
  action refuse:
    pressed = "refused"
    preventDefault()
  action keep:
    pressed = "keep"
  action remove:
    pressed = "remove"
  action cover:
    showModal("cover")
  action add:
    write notes.add(Note(title="New"))
  view:
    column:
      button "Notes" -exact-menu="status" popovertarget="item"
      column id="item" popover="auto" role="menu" position="absolute":
        if first:
          button "Keep" press=keep
        else:
          button "Remove" press=remove
        button "Again" press=keep
      button name popovertarget="tools" press=rename
      column contextPopover="tools":
        if first:
          text "Note" contextmenu=ask
        else:
          text "Other"
      text "Free words" contextmenu=ask
      text "Kept words" contextmenu=refuse
      text "Late words" contextmenu=ask contextPopover="late"
      if pressed == "late":
        column id="late" popover="auto" role="menu" position="absolute":
          button "Late" role="menuitem"
      text "Cover words" contextmenu=cover
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Close" popovertarget="tools" popovertargetaction="hide"
      button "Turn" press=turn
      button "Cover" press=cover
      button "Add" press=add
      text `Pressed ${pressed}`
      text (pending(notes) ? "Reading" : "Read")
      dialog id="cover":
        text "Cover"
      list virtualized=true height=96 estimated-item-height=48:
        for note in notes:
          text note.title height=48
"#;

/// A collection without the worker, which would hold input while a frame is on its way.
#[cfg(feature = "context-menus")]
struct Shown {
    view: Display,
    session: Started<Local>,
    size: (u32, u32),
}

#[cfg(feature = "context-menus")]
impl Shown {
    fn open(root: &std::path::Path, channels: &worker::Channels) -> Self {
        let (app, envelope) = compiled(root, CHANGING_MENUS);
        let font = text::Font {
            row: 20.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: Some(pango::FontDescription::from_string("Sans 12")),
        };
        let size = (540, 480);
        let session = startup::Startup::new(channels, size)
            .connect(&app, envelope, root.join("data/Origin"), font, false)
            .unwrap()
            .unwrap();
        let mut shown = Self {
            view: Display::default(),
            session,
            size,
        };
        let engine = &mut shown.session.engine.0;
        engine.open(channels.entry.url()).unwrap();
        engine.resize(viewport(size));
        shown.settle();
        shown
    }

    fn settle(&mut self) {
        turn(&mut self.session);
        let engine = &mut self.session.engine.0;
        self.view.update(engine).unwrap();
        if let Some(revision) = self.view.revision.take() {
            engine.acknowledge(Acknowledgement {
                session: self.view.scene.header.session,
                generation: self.view.scene.header.generation,
                revision,
            });
        }
    }

    fn input(&mut self, action: Action) {
        let engine = &mut self.session.engine.0;
        self.view.input(engine, &mut self.size, action).unwrap();
        self.settle();
    }

    fn find(&self, name: &str) -> Option<Target> {
        let (scene, nodes) = (&self.view.scene, &self.view.companion.nodes);
        let node = nodes
            .keys()
            .copied()
            .find(|n| scene.name(*n).as_deref() == Some(name))?;
        let generation = scene.item(node)?.node.generation;
        Some(Target {
            visit: 0,
            node,
            generation,
        })
    }

    fn press(&mut self, name: &str) {
        self.input(Action::Press(self.find(name).unwrap()));
    }

    /// Run `actions` while the last frame is still on its way to the screen.
    fn behind(&mut self, actions: impl IntoIterator<Item = Action>) {
        self.view.held = true;
        for action in actions {
            self.input(action);
        }
        self.view.held = false;
        self.settle();
    }
}

#[cfg(feature = "context-menus")]
#[test]
fn seeded_a_press_posts_its_edit_in_the_same_turn() {
    let root = tempfile::tempdir().unwrap();
    let (channels, _pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        true,
    );
    let mut shown = Shown::open(root.path(), &channels);
    let limit = Instant::now() + LIMIT;
    while shown.find("Reading").is_some() {
        assert!(Instant::now() < limit, "the first read has no answer");
        std::thread::sleep(Duration::from_millis(10));
        shown.settle();
    }
    shown.press("Add");
    assert!(shown.find("New").is_some());
    assert!(shown.session.engine.0.take_collection_work().is_empty());
}

#[cfg(all(feature = "context-menus", feature = "tray"))]
#[test]
fn seeded_a_status_row_presses_only_the_button_that_it_showed() {
    let root = tempfile::tempdir().unwrap();
    let (channels, _pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        true,
    );
    let mut shown = Shown::open(root.path(), &channels);
    let status = |t: Target| Action::Status(0, t.node, t.generation);
    let keep = shown.find("Keep").unwrap();
    let turn = Action::Press(shown.find("Turn").unwrap());
    shown.behind([turn, status(keep)]);
    assert_ne!(shown.find("Remove"), Some(keep));
    assert!(shown.find("Pressed none").is_some());

    // A dialog in the page does not reach the menu of the panel.
    #[cfg(feature = "commands")]
    {
        shown.press("Cover");
        assert_eq!(shown.view.companion.open_modals, ["cover"]);
    }
    shown.input(status(shown.find("Again").unwrap()));
    assert!(shown.find("Pressed keep").is_some());
}
