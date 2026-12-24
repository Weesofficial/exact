//! The captured corpus observations and typed refusals (LLP 1177 §3).
//! Kept separate from CLI integration tests so the gate can run them alone.

#[path = "support/core_runner.rs"]
pub(crate) mod exact_runner;

#[path = "it/corpus.rs"]
mod corpus;

#[path = "it/rejects.rs"]
mod rejects;

#[path = "read_after_write.rs"]
mod read_after_write;

#[path = "control_names.rs"]
mod control_names;

#[path = "behavior/conditional_attribute_selection.rs"]
mod conditional_attribute_selection;

#[path = "../../tests/account.rs"]
mod account;

#[path = "behavior/action_bodies.rs"]
mod action_bodies;

#[path = "behavior/duo_lab.rs"]
mod duo_lab;

#[path = "behavior/route_detents.rs"]
mod route_detents;

#[test]
fn an_empty_path_segment_points_to_the_link_and_names_its_guard() {
    let reader = r#"routes nav:
  home "/"
  read "/read/:chapter" ?from: string = ""
component App:
  state next = ""
  action answer:
    next = "2"
  view:
    column:
      if top(nav).name == "read":
        link "Next" href=path("read", next)
        button "Answer" press=answer
"#;
    let check = |source: &str| {
        let (plan, warnings) = contract::compile_warned(source);
        plan.unwrap();
        warnings
    };
    let warnings = check(reader);
    let [warning] = warnings.as_slice() else {
        panic!("expected one path warning, got {warnings:?}");
    };
    assert!(warning.is_warning());
    assert_eq!(warning.id, "lower-empty-path-parameter");
    assert_eq!((warning.span.line, warning.span.col), (11, 39));
    assert!(warning.message.contains("`read`"));
    assert!(warning.message.contains(r#"`if next != "":`"#));

    let unconditional = reader.replace("      if top(nav).name == \"read\":\n", "");
    assert_eq!(check(&unconditional).len(), 1);
    for source in [
        reader.replace("link ", "if next != \"\":\n          link "),
        reader.replace("state next = \"\"", "state next = \"2\""),
        reader.replace("state next = \"\"", "state next: string = \"2\""),
        reader.replace("next)", "\"1\", from=next)"),
        format!("fn path(route: string, value: string) -> string = \"/\"\n{reader}"),
    ] {
        assert!(check(&source).is_empty(), "{source}");
    }

    let blocks = "        view align-items=\"center\":\n          text \"Block\"\n"
        .repeat(contract_lower::MAX_WARNINGS);
    let crowded = check(&format!("{reader}{blocks}"));
    assert_eq!(crowded.len(), contract_lower::MAX_WARNINGS);
    assert_eq!(crowded[0].id, warning.id);
    assert!(crowded[1..].iter().all(|w| w.id == "lower-flex-on-block"));
}

#[test]
fn empty_path_segments_survive_annotations_view_bindings_and_url_suffixes() {
    let (plan, warnings) = contract::compile_warned(
        r##"routes nav:
  home "/"
  item "/item/:id"
component App:
  state typed: string = ""
  state id = ""
  view:
    column:
      link "Typed" href=path("item", typed)
      link "Fragment" href=(path("item", id) + "#top")
      link "Query" href=(path("item", id) + "?from=1")
      with style(color="#6E6A63"):
        link "Styled" href=path("item", id)
      let label = "Next"
      link label href=path("item", id)
      if id != "":
        link label href=(path("item", id) + "#top")
"##,
    );
    plan.unwrap();
    assert!(warnings
        .iter()
        .all(|w| w.id == "lower-empty-path-parameter"));
    let lines: Vec<_> = warnings.iter().map(|w| w.span.line).collect();
    assert_eq!(lines, [9, 10, 11, 13, 15]);
}

#[test]
fn watch_buttons_can_disable_reset_at_zero() {
    let source = include_str!("../../../host/trials/watchos/Counter.contract");
    let counter = contract_syntax::parse(source).unwrap();
    contract::watch::check(&counter).unwrap();
}

#[test]
fn only_the_phone_calls_the_workouts_typescript_source() {
    let app = std::path::Path::new("../../host/trials/watchos/workout");
    let phone = contract::compile_path(&app.join("app.contract")).unwrap();
    assert_eq!(exact_core_plan::app_sources(&phone), ["totalReps"]);

    let (manifest, entries) =
        contract::snapshot::compile_entries_for_build(app, "watch", None).unwrap();
    let entries = entries.unwrap();
    let watch = &entries["watch"].plan;
    assert_eq!(watch.app_id, phone.app_id);
    assert!(!exact_core_plan::has_app_sources(watch));

    let mut entry = manifest.watch().unwrap().unwrap();
    entry.source = "app.contract".into();
    entry.component = "App".into();
    let errors = contract::compile_watch(app, &entry).unwrap_err();
    assert_eq!(errors[0].id, "contract-typescript-unsupported");
    assert!(errors[0].message.contains("totalReps"));
}

#[test]
fn conditional_description_uses_the_runner_region_links() {
    use exact_engine_api::{Engine, Viewport};
    let plan = contract::compile(
        r#"component App:
  state shown = true
  view:
    view font-size=16:
      view height=8
      if shown:
        dl:
          dt:
            text "Day"
          dd:
            text "24 h"
      view height=8
"#,
    )
    .unwrap();
    let viewport = Viewport {
        width: 200.,
        height: 100.,
        font: 16.,
    };
    let mut engine = exact_runner::from_plan_viewport(plan, 1, viewport).unwrap();
    engine.open("/").unwrap();
    let scene = engine.take_revision().unwrap().unwrap();
    let list = scene.nodes.iter().find(|n| n.children_count == 2).unwrap();
    let detail = scene.children[list.children_offset as usize + 1];
    let row = scene.nodes.iter().find(|n| n.node == detail).unwrap();
    assert_eq!((list.y, row.x, row.width), (24., 40., 160.));
}

#[path = "it/app_json.rs"]
mod app_json;

#[test]
fn notification_targets_admit_only_bound_operations() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    let mut admitted = Vec::new();
    for (imports, action) in [
        (
            "scheduleLocal",
            r#"  action notify:
    scheduleLocal(id="note", title="Review note", body="Chapter 3", requestPermission=true)"#,
        ),
        (
            "PushSubscription, subscribePush",
            "  mutation registered as shape PushSubscription
  action notify:
    send registered = subscribePush()",
        ),
        (
            "unsubscribePush",
            "  action notify:
    unsubscribePush()",
        ),
    ] {
        let source = format!(
            r#"use {imports} from "@exact/notifications"
component App:
{action}
  view:
    button "Notify" press=notify
"#
        );
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        for target in ["web", "windows", "macos", "linux"] {
            match contract::check_plan_target(&plan, target, Some(&map), path) {
                Ok(()) => admitted.push((target, imports)),
                Err(errors) => {
                    assert_eq!(errors.len(), 1, "{errors:?}");
                    let error = &errors[0];
                    assert_eq!(error.id, "contract-module-target-unsupported");
                    assert!(error.message.contains(target), "{error}");
                    if target == "linux" {
                        assert!(
                            error.message.contains("Linux supports scheduleLocal only"),
                            "{error}"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(
        admitted,
        [
            ("web", "scheduleLocal"),
            ("macos", "scheduleLocal"),
            ("linux", "scheduleLocal"),
            ("web", "PushSubscription, subscribePush"),
            ("web", "unsubscribePush"),
        ]
    );
}

#[test]
fn the_scene_runner_needs_a_presenter_for_computed_outlines() {
    let plan = contract::compile(
        r#"component App:
  state quiet = true
  action toggle:
    quiet = !quiet
  view:
    column:
      input aria-label="Title" testId="title" outline-style=(quiet ? "none" : none)
      button "Toggle" press=toggle testId="toggle"
"#,
    )
    .unwrap();
    let viewport = exact_engine_api::Viewport {
        width: 200.,
        height: 100.,
        font: 16.,
    };
    let error = exact_runner::from_plan_viewport(plan, 1, viewport)
        .err()
        .unwrap();
    assert!(error.contains("value.style.outline_style"), "{error}");
}

#[test]
fn apple_shares_refuse_literal_paths_at_the_file_entry() {
    let path = std::path::Path::new("app.contract");
    let source = r##"component App:
  state file = "app:/data/notes.txt"
  action send:
    share(text="Notes", files=["app:/data/notes.txt"])
    share(files=["#card", file, "app:/cache/export.txt"])
    share(files=[`app:/data/notes.txt`])
  view:
    button "Share" id="card" press=send
"##;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for host in ["ios", "macos"] {
        let errors = session
            .check_target(path, Some(host), &mut Default::default())
            .err()
            .expect("a share with a literal file path cannot run");
        let build = contract::check_plan_target(&plan, host, Some(&map), path).unwrap_err();
        assert_eq!(errors, build);
        assert_eq!(errors.len(), 3);
        for (error, line) in errors.iter().zip(4..=6) {
            assert_eq!(error.span.line, line);
            let text = source.lines().nth(line as usize - 1).unwrap();
            let start = error.span.col as usize - 1;
            let entry = &text[start..error.span.end_col as usize - 1];
            assert!(
                entry.starts_with("\"app:/") || entry.starts_with("`app:/"),
                "{entry}"
            );
            for word in [
                host,
                "cannot share files yet",
                "canShareFiles",
                "text",
                "picture",
            ] {
                assert!(error.message.contains(word), "{error}");
            }
        }
    }
    let fixed = source
        .replace(r#", files=["app:/data/notes.txt"]"#, "")
        .replace(r#", "app:/cache/export.txt""#, "")
        .replace("`app:/data/notes.txt`", "`${file}`");
    session.set_contract_overlay(path, fixed);
    for host in ["ios", "macos"] {
        session
            .check_target(path, Some(host), &mut Default::default())
            .unwrap();
    }
}

#[test]
fn backdrop_requires_a_dialog_and_a_host_that_paints_it() {
    let path = std::path::Path::new("app.contract");
    let source = r#"style Editor:
  ::backdrop:
    background-color="light-dark(#00000066, #00000099)"
component App:
  view:
    dialog class=Editor:
      input aria-label="Draft"
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if host == "web" {
            built.unwrap();
            checked.unwrap();
            continue;
        }
        let errors = built.unwrap_err();
        assert_eq!(errors[0].span.line, 3, "{host}: {errors:?}");
        assert!(errors[0].message.contains("::backdrop"), "{errors:?}");
        let checked = checked
            .err()
            .expect("native check must refuse the same declaration");
        assert_eq!(checked[0].span, errors[0].span);
        assert_eq!(checked[0].message, errors[0].message);
    }
    for bad in [
        source.replace("dialog", "view"),
        source.replace("background-color", "opacity"),
        source.replace("light-dark(#00000066, #00000099)", "missing.token"),
    ] {
        let error = contract::compile(&bad).unwrap_err();
        assert_eq!(error.span.line, 3, "{error}");
    }
    let slider = r##"component App:
  view:
    input type="range" aria-label="Gain":
      ::slider-track:
        background-color="#00000066"
"##;
    contract::compile(slider).unwrap();
    let error = contract::compile(&slider.replace("#00000066", "light-dark(#00000066, #00000099)"))
        .unwrap_err();
    assert_eq!(error.span.line, 5, "{error}");
}

#[test]
fn native_preflight_sees_the_arm_that_the_plan_omits() {
    let path = std::path::Path::new("app.contract");
    let source = r#"component App
  view
    column
      Panel(shown=false)
component Panel(shown: bool)
  view
    if shown:
      input type="range" aria-label="Volume"
    else:
      text "Quiet"
"#;
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    let contract::PortCompiled::Ordinary(plan, map) = session
        .check_target(path, Some("android"), &mut Default::default())
        .unwrap()
    else {
        panic!("expected an ordinary plan");
    };
    let has_input = |plan: &exact_plan::Plan, map: &contract::SourceMap| {
        (0..plan.nodes.len()).any(|i| map.node(i).is_some_and(|(_, (span, _))| span.line == 8))
    };
    assert!(has_input(&plan, &map));
    let (published, sites) = session.compile_path_mapped(path).unwrap();
    assert!(!has_input(&published, &sites));

    let dialog = source.replace(
        r#"input type="range" aria-label="Volume""#,
        "dialog:\n        ::backdrop:\n          background-color=\"red\"\n        text \"Edit\"",
    );
    session.set_contract_overlay(path, dialog);
    let errors = session
        .check_target(path, Some("ios"), &mut Default::default())
        .err()
        .expect("UIKit cannot paint a dialog backdrop");
    assert_eq!(errors[0].span.line, 10);
    assert!(errors[0].message.contains("::backdrop"));
}

#[test]
fn labelled_controls_follow_their_row_titles() {
    use exact_engine_api::{Engine, Event, Verdict, Viewport};
    use exact_scene::{Acknowledgement, Snapshot};

    let source = include_str!("../../../semantics/corpus/views/labelled-controls.contract");
    let plan = contract::compile(source).unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut engine = exact_runner::from_plan_viewport(plan, 1, viewport).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let first = engine.take_revision().unwrap().unwrap();
    scene.apply(&first).unwrap();
    let tree = engine.style_snapshot().unwrap();
    let node = |id: &str| tree.find_by_test_id(id).unwrap();
    let check = |scene: &Snapshot, switch: &str, field: &str| {
        for (id, expected) in [
            ("switch", switch),
            ("menu", "Units"),
            ("edit", "Notifications"),
            ("field", field),
            ("slider", "Volume"),
        ] {
            assert_eq!(scene.name(node(id)).as_deref(), Some(expected), "{id}");
        }
    };
    check(&scene, "Reminders", "Name Profile");

    let h = first.header;
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let edit = Event::Press { node: node("edit") };
    assert_eq!(engine.post(edit), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let update = engine.take_revision().unwrap().unwrap();
    scene.apply(&update).unwrap();
    check(&scene, "Daily reminders", "Name");
}

#[test]
fn textarea_keyboard_dismissal_requires_ios() {
    let path = std::path::Path::new("app.contract");
    let source = r#"component App:
  state definition = "Acorn"
  view:
    textarea bind=definition keyboardDismissMode="interactive" aria-label="Definition"
"#;
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        let result = session.check_target(path, Some(host), &mut Default::default());
        if host == "ios" {
            result.unwrap();
        } else {
            let errors = result.err().expect(host);
            let error = &errors[0];
            assert_eq!(error.span.line, 4);
            for word in [host, "textarea", "keyboardDismissMode", "Omit", "blur()"] {
                assert!(error.message.contains(word), "{error}");
            }
        }
    }
}

#[test]
fn keyed_child_reads_follow_the_key_until_removal() {
    use exact_core_engine::CoreEngine;
    use exact_engine_api::{Answered, Engine, Question, Reply, Verdict, Viewport};

    let source = r#"source load() -> string:
  url "https://example.invalid/item"

component App:
  state ids = [1, 2]
  action swap:
    ids = [2, 1]
  action pop:
    ids = [2]
  action reopen:
    ids = [1, 2]
  view:
    column:
      for id in ids key=id:
        Item(id=id)
      button "Swap" press=swap testId="swap"
      button "Pop" press=pop testId="pop"
      button "Reopen" press=reopen testId="reopen"

component Item(id: number):
  resource name = load() as shape string
  view:
    text name testId=`item-${id}`
"#;
    let plan = contract::compile(source).unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut engine = exact_runner::from_plan_viewport(plan, 1, viewport).unwrap();
    let text = |engine: &mut CoreEngine, id: &str| {
        let q = Question::Find { test_id: id.into() };
        let Answered::Node(Some(node)) = engine.sync(q).unwrap() else {
            panic!("missing {id}")
        };
        let Answered::Texts(words) = engine.sync(Question::Text { node }).unwrap() else {
            panic!("missing text for {id}")
        };
        words.join("")
    };
    let press = |engine: &mut CoreEngine, id| {
        engine
            .dispatch_test_id_event(id, exact_plan::EventKind::Press, None)
            .unwrap()
    };
    let reply = |value| Reply::Response {
        status: 200,
        headers: vec![],
        body: format!(r#""{value}""#).into_bytes(),
    };
    engine.open("/").unwrap();
    let work = engine.take_work();
    let [one, two] = work.as_slice() else {
        panic!("{work:?}")
    };
    assert_eq!(one.url, two.url);
    press(&mut engine, "swap");
    assert!(engine.take_work().is_empty());
    assert_eq!(
        engine.deliver(&two.capability, reply("two")),
        Verdict::Accepted
    );
    assert_eq!(text(&mut engine, "item-2"), "two");
    assert_eq!(text(&mut engine, "item-1"), "");
    press(&mut engine, "pop");
    assert_eq!(engine.take_cancelled(), [one.capability.ticket()]);
    press(&mut engine, "reopen");
    let fresh = engine.take_work();
    let [new] = fresh.as_slice() else {
        panic!("{fresh:?}")
    };
    assert_eq!(
        engine.deliver(&one.capability, reply("late")),
        Verdict::Cancelled
    );
    assert_eq!(text(&mut engine, "item-1"), "");
    assert_eq!(
        engine.deliver(&new.capability, reply("new")),
        Verdict::Accepted
    );
    assert_eq!(text(&mut engine, "item-1"), "new");
    assert_eq!(text(&mut engine, "item-2"), "two");
    press(&mut engine, "pop");
    press(&mut engine, "reopen");
    assert_eq!(engine.take_work().len(), 1);
    assert_eq!(text(&mut engine, "item-1"), "");
}
