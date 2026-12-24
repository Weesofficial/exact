use exact_macos::{
    admit_plan,
    build::{compile_app_plan, emit_links, select_for_plan},
    MacosAppConfig,
};
use std::path::Path;

#[test]
fn seeded_reorder_links_require_a_grip_and_a_drop_handler() {
    let config = MacosAppConfig::defaults_for("tasks");
    let grip = r#"reorderFor="tasks""#;
    let drop = "reorderdrop=moveTask";
    for (handle, listener, enabled) in [
        (grip, drop, true),
        (grip, "", false),
        (r#"cursor="grab""#, drop, false),
        ("", "", false),
        (grip, r#"reorderGroup="board" reorderdrop=moveTask"#, false),
        (
            grip,
            r#"reorderGroup=(tasks.length > 1 ? "board" : "") reorderdrop=moveTask"#,
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state tasks = ["a", "b"]
  action moveTask(item: string, before: string?):
    tasks = [item]
  view:
    list id="tasks" virtualized=true {listener} height=80 estimated-item-height=40:
      for item in tasks key=item:
        row height=40:
          box {handle} touch-action="none" width=20 height=20
          text item
"#
        ))
        .unwrap();
        for release in [false, true] {
            let selected = select_for_plan(&plan, &config, release);
            let (header, swift) = emit_links(&selected);
            assert_eq!(selected.archive_plan.gestures, enabled);
            assert_eq!(
                swift.contains("typealias AppPointerInput = GestureSessionHost"),
                enabled
            );
            assert_eq!(
                header.contains("exact_gesture_reorder_step_pointer"),
                enabled
            );
            assert_eq!(
                swift.contains("exact_gesture_reorder_step_pointer"),
                enabled
            );
            if enabled {
                assert!(selected.scroll && selected.pointer && selected.native_hints);
                assert!(selected.captured.is_some_and(|c| c.shown));
            }
        }
    }
}

#[test]
fn single_archive_links_paint_order_and_its_matching_session_constructor() {
    let config = MacosAppConfig::defaults_for("badge");
    for (style, stacking) in [
        ("", false),
        (r#" position="absolute" top=0 left=0"#, true),
        (" opacity=0.5", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column position="relative":
      box height=80
      column height=40:
        text "Badge"{style}
"#
        ))
        .unwrap();
        let (selected, args) =
            exact_macos::build::preview_recipe_args(&plan, &config, true).unwrap();
        let (_, swift) = emit_links(&selected);
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_core_no_std")),
            !stacking,
            "{style}"
        );
        assert_eq!(
            swift.contains("exact_session_create_styled("),
            stacking,
            "{style}"
        );
    }
}

#[test]
fn macos_field_submit_links_on_every_archive_piece() {
    let config = MacosAppConfig::defaults_for("composer");
    let scroll = "\n      scroll height=40:\n        text \"Log\"";
    let hinted_scroll = format!(r#" title="Send"{scroll}"#);
    // Without a handler, only the inputs piece keeps the site, as before,
    // so a plan update can add one there.
    for (handler, extra, piece, post, install) in [
        (" submit=send", "", "shown", true, true),
        (" submit=send", r#" title="Send""#, "shown", true, true),
        (" submit=send", scroll, "inputs", true, true),
        ("", "", "shown", false, false),
        ("", r#" title="Send""#, "shown", true, false),
        ("", scroll, "inputs", false, false),
        ("", &hinted_scroll, "inputs", true, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state draft = ""
  state count = 0
  action send:
    count = count + 1
  view:
    column:
      input bind=draft{handler} aria-label="Draft"{extra}
      text `Count ${{count}}`
"#
        ))
        .unwrap();
        for release in [false, true] {
            let case = format!("{handler:?} {extra:?} release={release}");
            let selected = select_for_plan(&plan, &config, release);
            assert_eq!(selected.archive_plan.piece, piece, "{case}");
            let (header, links) = emit_links(&selected);
            assert_eq!(
                header.contains("install_field_submit(void *)"),
                install,
                "{case}"
            );
            assert_eq!(
                links.contains("install_field_submit(session)"),
                install,
                "{case}"
            );
            assert_eq!(
                links.contains("@inline(__always) func postAppFieldSubmit("),
                !post,
                "{case}"
            );
        }
    }
}

#[test]
fn seeded_popup_measurement_is_linked_only_for_a_select() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/select");
    let (plan, _) = compile_app_plan(&app).unwrap();
    admit_plan(&plan, &app, false).unwrap();
    let plain = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let slider = contract::compile(
        "component App:\n  view:\n    input type=\"range\" aria-label=\"Level\"\n",
    )
    .unwrap();
    let config = MacosAppConfig::load(&app).unwrap();
    for release in [false, true] {
        for (plan, controls, popup) in [
            (&plan, true, true),
            (&plain, false, false),
            (&slider, true, false),
        ] {
            let selected = select_for_plan(plan, &config, release);
            let (_, links) = emit_links(&selected);
            assert_eq!(links.contains("SceneSelectView("), controls);
            for path in [None, Some("links.rs")] {
                let args = exact_apple_tool::build::core_archive_recipe(
                    "target",
                    &selected.archive_plan,
                    path,
                )
                .unwrap();
                assert_eq!(
                    args.iter().any(|a| a.contains("exact_select_control")),
                    popup
                );
            }
        }
    }
}

#[test]
fn pickup_choices_keep_distinct_values_and_follow_the_hours() {
    use exact_core_engine::{CoreEngine, HostInputs};
    use exact_engine_api::{
        Acknowledgement, Engine, Event, Metrics, StyledPlatform, Verdict, Viewport,
    };
    use exact_scene::{flag, Snapshot, Text};

    struct Measure;
    impl StyledPlatform for Measure {
        fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
            let chars: usize = r.runs.iter().map(|run| run.text.chars().count()).sum();
            Metrics::new(chars as f32 * 8., 16., 12.)
        }
    }
    let plan = contract::compile(include_str!("select/app.contract")).unwrap();
    let host = HostInputs {
        viewport: Viewport {
            width: 360.,
            height: 400.,
            font: 16.,
        },
        platform: Box::new(Measure),
        column: exact_core_plan::StyleColumn::Web,
    };
    let mut engine = CoreEngine::new(&plan, 1, host).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let present = |engine: &mut CoreEngine, scene: &mut Snapshot| {
        let revision = engine.take_revision().unwrap().unwrap();
        scene.apply(&revision).unwrap();
        let h = revision.header;
        assert_eq!(
            engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
    };
    present(&mut engine, &mut scene);
    let named = |label: &str| {
        scene
            .reading_order()
            .into_iter()
            .find(|&id| scene.name(id).as_deref() == Some(label))
            .unwrap()
    };
    let popup = named("Pickup");
    let hours = named("Hours");
    let park = named("park");
    for option in [named("west"), named("east")] {
        assert_eq!(scene.parent(option), Some(popup));
        assert_eq!(scene.row::<Text>(option).unwrap().1, "Library");
    }
    let disabled = |scene: &Snapshot| scene.item(park).unwrap().node.flags & flag::DISABLED != 0;
    assert!(disabled(&scene));
    assert_eq!(engine.post(Event::Press { node: hours }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine, &mut scene);
    assert!(!disabled(&scene));
    assert_eq!(scene.row::<Text>(park).unwrap().1, "Park open");
}

#[test]
fn spring_link_destination_and_source_are_independently_opt_in() {
    let controls = include_str!("../swift/Controls.swift");
    let spring = include_str!("../swift/SpringLinks.swift");
    assert!(controls.contains("wasPressed && acceptsPointerPress(at: event.locationInWindow)"));
    assert!(spring.contains("acceptsPointerPress(at: point)"));
    let config = MacosAppConfig::defaults_for("apple-navigation");
    let drag = r#"draggable=true dataTransfer=DataTransfer(text="Landmark")"#;
    for (attr, dwell, lift) in [
        ("".to_string(), false, false),
        ("springload=true".to_string(), true, false),
        (drag.to_string(), false, true),
        (format!("springload=true {drag}"), true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    link href=\"/items\" {attr}:\n      text \"Items\"\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("NSSpringLoadingDestination"), dwell);
        assert_eq!(links.contains("NSDraggingSource"), lift);
        assert_eq!(links.contains("struct LinkOffer"), lift);
        assert!(!links.contains("as? LinkSource"));
    }
}

#[test]
fn local_drop_loads_without_a_field() {
    let config = MacosAppConfig::defaults_for("apple-navigation");
    let plan = contract::compile(r#"
component App:
  state value = ""
  action accept(e: DragEvent):
    value = e.items.map((it) => it.data).join(",")
  view:
    column:
      link href="/items" draggable=true dataTransfer=DataTransfer(text="Peak", type="x-exact/item", data="42"):
        text "Peak"
      view dropAccept="x-exact/item" drop=accept:
        text value
"#).unwrap();
    let selected = select_for_plan(&plan, &config, true);
    assert!(!selected.field);
    let (_, links) = emit_links(&selected);
    assert!(links.contains("as? LinkSource"));
    assert!(links.contains("registerForDraggedTypes"));
}

#[test]
fn only_an_inspector_plan_links_the_native_split() {
    let config = MacosAppConfig::defaults_for("Window");
    let source = include_str!("mail/inspector.contract");
    let plain = source.replace(" navigationInspector=true", "");
    let static_panel = source
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("list ") {
                "            column:".to_owned()
            } else {
                line.replace(r#" navigationScroll="info-list""#, "")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    for (source, inspector, scroll) in [
        (source, true, true),
        (plain.as_str(), false, true),
        (static_panel.as_str(), true, false),
    ] {
        let plan = contract::compile(source).unwrap();
        let mut selected = select_for_plan(&plan, &config, false);
        for worker in [false, true] {
            selected.worker_engine = worker;
            let (_, links) = emit_links(&selected);
            assert!(links.contains("final class MacRouteSheet"));
            assert_eq!(links.contains("NSSplitViewController"), inspector);
            assert_eq!(selected.scroll, scroll);
            assert_eq!(links.contains("func saveMacInspectorReader("), inspector);
            assert_eq!(
                links.contains("scroll.inspectorReader.beforeResize("),
                inspector && scroll
            );
            assert_eq!(
                links.contains("exact_worker_attach_inspector"),
                inspector && worker
            );
            assert_eq!(
                links.contains("exact_worker_inspector_column"),
                inspector && worker
            );
            assert_eq!(
                links.contains("exact_worker_update_column"),
                inspector && worker
            );
        }
    }
}

#[test]
fn sheet_drag_registration_requires_a_destination_and_a_sheet() {
    let config = MacosAppConfig::defaults_for("Inbox");
    let plain = include_str!("mail/fullscreen.contract").replace(" fullscreen", " modal");
    let fields = include_str!("mail/navigation.contract");
    let both = include_str!("mail/spring.contract");
    let cards = both
        .lines()
        .filter(|line| {
            !line.trim_start().starts_with("input ") && !line.trim_start().starts_with("textarea ")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let pushes = both.replace(" modal\n", "\n");
    for (source, sheet, destination) in [
        (plain.as_str(), true, false),
        (fields, true, true),
        (&cards, true, true),
        (both, true, true),
        (&pushes, false, true),
    ] {
        let plan = contract::compile(source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.field || selected.local_drops, destination);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("final class AppRoutePane"), sheet);
        assert_eq!(
            links.contains("reportSheet"),
            sheet && selected.native_chain
        );
        assert_eq!(
            links.contains("host.registeredDraggedTypes"),
            sheet && destination
        );
    }
}

#[test]
fn transform_and_hover_reads_follow_the_selected_scene() {
    let config = MacosAppConfig::defaults_for("hello");
    let common = [
        include_str!("../swift/Applier.swift"),
        include_str!("../swift/Placement.swift"),
        include_str!("../swift/ViewRecycling.swift"),
        include_str!("../swift/Input.swift"),
    ];
    for (attrs, transform, hover) in [
        ("", false, false),
        ("scale=0.5", true, false),
        ("hover=point", false, true),
        ("scale=0.5 hover=point", true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state over = false\n  action point(inside: bool):\n    over = inside\n  view:\n    view width=40 height=40 {attrs}\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.native_hints, transform || hover, "{attrs}");
        let (_, links) = emit_links(&selected);
        let reads = |name: &str| links.contains(name) || common.iter().any(|s| s.contains(name));
        assert_eq!(
            (reads("transforms"), reads("SceneNativeEvent")),
            (transform, hover),
            "{attrs}"
        );
    }
}

#[test]
fn mac_scale_pivot_uses_the_native_transform_and_only_links_when_needed() {
    let config = MacosAppConfig::defaults_for("Cover");
    for (style, expected) in [
        (r#"scale=(small ? 0.5 : 1) transform-origin="0 0""#, true),
        ("scale=1", false),
        (r#"rotate="45deg""#, true),
        (r#"rotate="0deg""#, false),
        (r#"rotate="2turn""#, false),
        (r#"rotate="0 0 -1 90deg""#, true),
        (r#"rotate=(small ? "90deg" : "0deg")"#, true),
        (r#"rotate=(small ? "0.5turn" : "none")"#, true),
        (r#"scale=0.5"#, true),
        (r#"translate="10% 5%""#, true),
        (
            r#"background-color=(small ? "red" : "blue") transition="background-color 350ms ease""#,
            true,
        ),
        ("", false),
    ] {
        let source = format!("component App:\n  state small = true\n  view:\n    view width=180 height=120 {style}\n");
        let plan = contract::compile(&source).unwrap();
        let admission = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
            .admit_appkit(&plan)
            .unwrap();
        assert!(
            admission.missing.is_empty(),
            "{style}: {:?}",
            admission.missing
        );
        for release in [false, true] {
            let selected = select_for_plan(&plan, &config, release);
            let (_, links) = emit_links(&selected);
            assert_eq!(links.contains("ExactSceneTransform"), expected, "{style}");
            if expected {
                assert!(selected.native_hints);
            }
        }
    }
    for rotate in [
        r#""x 45deg""#,
        r#"(small ? "1 0 0 45deg" : "0deg")"#,
        "angle",
    ] {
        let source = format!(
            "component App:\n  state small = true\n  state angle = \"45deg\"\n  view:\n    text \"Tilt\" rotate={rotate}\n"
        );
        let admission = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
            .admit_appkit(&contract::compile(&source).unwrap())
            .unwrap();
        assert!(
            admission.missing.contains_key("value.style.rotate"),
            "{rotate}: {:?}",
            admission.missing
        );
    }
    let chevron = contract::compile(
        "component App:\n  state on = false\n  view:\n    view rotate=(on ? \"90deg\" : \"none\")\n",
    )
    .unwrap();
    let android = |plan| {
        exact_core_link::dynamic(exact_core_plan::StyleColumn::Web)
            .admit_on(
                exact_core_plan::AdmissionHost::AndroidCanvas,
                plan,
                |_, _| {},
            )
            .unwrap()
            .missing
    };
    assert!(android(&chevron).is_empty());
    let free = contract::compile(
        "component App:\n  state angle = \"45deg\"\n  view:\n    view rotate=angle\n",
    )
    .unwrap();
    assert!(android(&free).contains_key("value.style.rotate"));
    let product = exact_core_link::emit_appkit(&chevron, false, false, true, true).unwrap();
    assert!(product.contains(".with_rotation::<true, false>()"));
}

#[test]
fn mac_mounts_select_their_own_transition_gate() {
    let config = MacosAppConfig::defaults_for("Cover");
    let source = r#"component App:
  state still = false
  view:
    view width=200 height=120 scale=0.5 transform-origin="0 0" transition=(still ? "none" : "scale 350ms ease")
"#;
    let plan = contract::compile(source).unwrap();
    let code = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    assert!(code.contains("skip_transition(false)"));
    let layout = source
        .replace(
            "scale=0.5 transform-origin=\"0 0\" transition=",
            "-exact-layout-transition=",
        )
        .replace("scale 350ms ease", "-exact-spring(438.6, 41.9, 1)");
    let spring = contract::compile(&layout).unwrap();
    let code = exact_core_link::emit_appkit(&spring, false, false, true, true).unwrap();
    assert!(code.contains("skip_transition(true)"));
    let selection = select_for_plan(&spring, &config, true);
    assert!(selection.layout_transitions);
    let (_, links) = emit_links(&selection);
    assert!(links.contains("layout_timing"));
    let stepped =
        contract::compile(&layout.replace("-exact-spring(438.6, 41.9, 1)", "1s steps(3)")).unwrap();
    assert!(exact_core_link::emit_appkit(&stepped, false, false, true, true).is_err());
    let base = source.split(" transition=").next().unwrap();
    let immediate = contract::compile(base).unwrap();
    let off = contract::compile(&format!("{base} transition=\"none\"\n")).unwrap();
    let fixed = contract::compile(&format!("{base} -exact-layout-transition=\"none\"\n")).unwrap();
    for (p, enabled) in [
        (&plan, true),
        (&immediate, false),
        (&off, false),
        (&fixed, false),
    ] {
        let selection = select_for_plan(p, &config, true);
        assert!(!selection.layout_transitions);
        let (_, links) = emit_links(&selection);
        assert_eq!(links.contains("scale_timing"), enabled);
    }
    for bad in [
        "height 200ms ease",
        "scale 1s, height 250ms",
        "scale 1s steps(3)",
    ] {
        let plan = contract::compile(&source.replace("scale 350ms ease", bad)).unwrap();
        assert!(
            exact_core_link::emit_appkit(&plan, false, false, true, true).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn mac_layout_transition_selects_among_closed_durations() {
    let config = MacosAppConfig::defaults_for("Panel");
    let source = r#"component App:
  state ms = 0
  state label = "slow"
  view:
    view width=200 height=120 -exact-layout-transition=(ms > 0 ? (ms <= 100 ? "100ms ease-out" : ms <= 200 ? "200ms ease-out" : "400ms ease-out") : "none")
"#;
    let plan = contract::compile(source).unwrap();
    let code = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    assert!(code.contains("skip_transition(true)"));
    for seconds in [0.1f32, 0.2, 0.4] {
        let op = format!("layout_duration({})", seconds.to_bits());
        assert!(code.contains(&op), "{op}");
    }
    let selection = select_for_plan(&plan, &config, true);
    assert!(selection.layout_transitions);
    let (_, links) = emit_links(&selection);
    assert!(links.contains("layout_timing"));
    // Arms that differ in more than duration, or that the build cannot bound, stay refused.
    for bad in [
        "\"400ms linear\"",
        "\"400ms ease-out 20ms\"",
        "\"400ms steps(3)\"",
        "\"opacity 400ms ease-out\"",
        "label",
    ] {
        let source = source.replace("\"400ms ease-out\"", bad);
        let plan = contract::compile(&source).unwrap();
        assert!(
            exact_core_link::emit_appkit(&plan, false, false, true, true).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn sharing_requires_an_appkit_picker_only_when_used() {
    let app = tempfile::tempdir().unwrap();
    let plan = contract::compile(
        r##"component App:
  action sendPicture:
    share(title="Mountain", text="Look", url="https://example.org/", files=["#hero"])
  view:
    column:
      text "Photo" id="hero"
      button press=sendPicture:
        text "Send"
"##,
    )
    .unwrap();
    admit_plan(&plan, app.path(), false).unwrap();
    let plain = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    exact_core_link::emit_uikit(&plan, true, true, true, true).unwrap();
    assert!(exact_core_link::emit_native(&plan, true, true, true, true)
        .unwrap_err()
        .contains("command.share"));
    let config = MacosAppConfig::defaults_for("Share");
    for release in [false, true] {
        for (plan, expected) in [(&plan, true), (&plain, false)] {
            let (_, swift) = emit_links(&select_for_plan(plan, &config, release));
            assert_eq!(swift.contains("NSSharingServicePicker"), expected);
        }
    }
}

#[test]
fn linear_background_uses_native_paint_and_refuses_unrepresented_stops() {
    let config = MacosAppConfig::defaults_for("Cards");
    for (css, accepted, selected) in [
        ("linear-gradient(to top, rgba(0,0,0,0.8) 0%, transparent 50%)", true,true),
        ("linear-gradient(30deg, light-dark(red, blue), white, black)",true,true),
        ("none",true,false),
        ("linear-gradient(red 5px, green)",false,false),
        ("linear-gradient(red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue)",false,false),
        ("radial-gradient(red, green)",false,false),
        ("linear-gradient(red, green), linear-gradient(red, blue)",false,false),
    ] {
        let source = format!("component App:\n  view:\n    view width=120 height=60 background-image=\"{css}\"\n");
        let plan = contract::compile(&source).unwrap();
        let report = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web).admit_appkit(&plan).unwrap();
        assert_eq!(report.missing.is_empty(),accepted,"{css}: {:?}",report.missing);
        if !accepted { continue; }
        for release in [false,true] {
            let features = select_for_plan(&plan,&config,release);
            let (_,links) = emit_links(&features);
            assert_eq!(links.contains("CAGradientLayer"),selected,"{css}");
            if selected { assert!(features.native_hints); }
        }
    }
}

#[test]
fn textarea_selection_links_only_for_an_observed_editor() {
    let config = MacosAppConfig::defaults_for("Draft");
    for handler in ["", "selectionchange=moved", "compositionend=confirmed"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state report = ""
  action moved(e: InputEvent):
    report = e.value
  action confirmed(value: string, e: CompositionEvent):
    report = e.data
  view:
    textarea aria-label="Draft" {handler}
"#
        ))
        .unwrap();
        exact_core_link::admit_ios(&plan, false).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, links) = emit_links(&selected);
        let completion = handler.starts_with("compositionend");
        assert_eq!(links.contains("class MacComposition:"), completion);
        assert_eq!(links.contains("struct MacComposition"), !completion);
        assert_eq!(
            selected.field_selection,
            handler.starts_with("selectionchange")
        );
        if !handler.is_empty() {
            assert!(selected.native_hints && selected.captured.is_some_and(|c| c.shown));
        }
    }
}

#[test]
fn selectable_paragraph_only_links_the_native_reader_when_needed() {
    let config = MacosAppConfig::defaults_for("Reader");
    for (view, on, linked) in [
        (
            r#"text "Read" markup="markdown" user-select="text" data-markdown-links="true""#,
            true,
            true,
        ),
        (
            r#"text "Read" markup="markdown" user-select="text" data-markdown-links="false""#,
            true,
            false,
        ),
        (
            r#"text "Read" markup="markdown" user-select="text" data-topic="map""#,
            true,
            false,
        ),
        (r#"text "Read" user-select="none""#, false, false),
        (r#"text "Read" user-select="text""#, true, false),
        (r#"text "Read" tabindex=0 user-select="none""#, false, false),
        (
            "column user-select=\"none\":\n      button:\n        text \"Go\"",
            false,
            false,
        ),
    ] {
        let source = format!("component App:\n  view:\n    {view}\n");
        let plan = contract::compile(&source).unwrap();
        let report = exact_core_link::DYNAMIC.admit_appkit(&plan).unwrap();
        assert!(report.missing.is_empty(), "{view}: {:?}", report.missing);
        for release in [false, true] {
            let features = select_for_plan(&plan, &config, release);
            let (_, links) = emit_links(&features);
            assert_eq!(
                links.contains("class MacParagraph: NSTextView"),
                on,
                "{view}"
            );
            assert_eq!(links.contains("text.enabledTextCheckingTypes = 0"), on);
            assert_eq!(links.contains("func replaceParagraph("), on, "{view}");
            assert_eq!(links.contains("struct ParagraphLinks:"), on, "{view}");
            assert_eq!(
                links.contains("SceneTable.paragraphlinks"),
                linked,
                "{view}"
            );
            assert_eq!(links.contains("content.textStorage = NSTextStorage("), on);
            if on {
                assert!(features.native_hints);
            }
        }
    }
}

#[test]
fn mac_inline_runs_link_for_text_containers_and_markdown_readers() {
    let config = MacosAppConfig::defaults_for("Inline");
    for (view, expected) in [
        ("column:\n      text \"A\"\n      text \"B\"", false),
        ("text:\n      text \"A\"\n      text \"B\"", true),
        (r#"text "A" href="https://example.test/""#, false),
        (
            "text:\n      text \"A\" href=\"https://example.test/\"\n      text \"B\"",
            true,
        ),
        (r#"text "**Updated**" markup="markdown""#, true),
        (r#"text "Today" markup="none""#, false),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {view}\n")).unwrap();
        for release in [false, true] {
            let features = select_for_plan(&plan, &config, release);
            assert_eq!(features.inline_paragraphs, expected);
            let reader = view.contains("markdown");
            assert_eq!(features.archive_plan.markdown_runs, reader);
            if reader {
                assert!(features.native_hints && features.font_families && !features.no_std);
            }
            let (_, links) = emit_links(&features);
            assert_eq!(
                links.contains(include_str!("../../../apple/scene/MarkdownWire.swift")),
                reader
            );
            assert_eq!(
                links.contains(include_str!("../swift/MarkdownRuns.swift")),
                reader
            );
            assert_eq!(
                links.contains(include_str!("../swift/InlineLinks.swift")),
                expected && view.contains("href="),
                "{view}"
            );
            assert_eq!(
                links.contains(include_str!("../swift/InlineRuns.swift")),
                expected
            );
        }
    }
}

#[test]
fn image_results_link_only_the_events_the_image_reads() {
    let config =
        MacosAppConfig::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/select")).unwrap();
    for handlers in [
        "",
        "load=loaded",
        "error=failed",
        "load=loaded error=failed",
    ] {
        let source = format!(
            r#"component App:
  state status = ""
  action loaded:
    status = "loaded"
  action failed(message: string):
    status = message
  view:
    column:
      image "assets/sample.png" {handlers}
      text status
"#
        );
        let plan = contract::compile(source.trim_end()).unwrap();
        for release in [true, false] {
            let selected = select_for_plan(&plan, &config, release);
            let (_, swift) = emit_links(&selected);
            assert_eq!(swift.contains("class ImageLoadHost"), !handlers.is_empty());
            assert_eq!(
                swift.contains("scene.sideText(id, .imagesource)"),
                !handlers.is_empty()
            );
            assert_eq!(swift.contains("event: .load)"), handlers.contains("load="));
            assert_eq!(
                swift.contains("event: .imageerror)"),
                handlers.contains("error=")
            );
            if !handlers.is_empty() {
                assert!(selected.native_hints && selected.captured.unwrap().shown);
            }
        }
    }
}

#[test]
fn seeded_bound_vector_shapes_select_bound_path_only_when_used() {
    let vectors = include_str!("../swift/Vectors.swift");
    assert!(vectors.contains("guard key != drawing else { return }"));
    let outline = vectors
        .split_once("func setOutline(")
        .unwrap()
        .1
        .split("func setPath(")
        .next()
        .unwrap();
    assert!(outline.contains("bindings[node, default: BoundShape()].path = path"));
    assert!(outline.contains("(shapeLayers[node] as? CAShapeLayer)?.path = path"));
    let path = vectors.split_once("func setPath(").unwrap().1;
    assert!(path
        .split("func setRadius(")
        .next()
        .unwrap()
        .contains("setOutline(node, CGMutablePath())"));
    let cfg = MacosAppConfig::defaults_for("Icons");
    let dir = tempfile::tempdir().unwrap();

    let owned = contract::compile(include_str!("bound_vectors.contract")).unwrap();
    let mapped = exact_plan::input::PlanInput::decode_mapped::<{ exact_plan::table_id::ALL_MASK }>(
        owned.encode().leak(),
    )
    .unwrap();
    let bound_plan = mapped.plan();
    assert_eq!(
        exact_vector::bake_uikit(bound_plan).unwrap(),
        exact_vector::bake_uikit(&owned).unwrap()
    );
    admit_plan(bound_plan, dir.path(), false).unwrap();
    for release in [false, true] {
        let (selected, args) =
            exact_macos::build::preview_recipe_args(bound_plan, &cfg, release).unwrap();
        assert!(selected.vectors);
        assert!(selected.archive_plan.bound_path);
        assert!(
            args.iter().any(|a| a.contains("exact_bound_path")),
            "bound vector path must enable --cfg exact_bound_path: {args:?}"
        );
        let emit = if release {
            exact_core_link::emit_appkit
        } else {
            exact_core_link::emit_appkit_development
        };
        emit(
            bound_plan,
            selected.archive_plan.images,
            selected.archive_plan.tier2,
            selected.native_hints,
            selected.scene_admission,
        )
        .unwrap();
        let (_, links) = emit_links(&selected);
        assert!(links.contains("SceneTable.vectorpaint.rawValue"));
        assert!(links.contains("val.stroke_width"));
        assert!(links.contains("val.stroke_opacity"));
        assert!(links.contains("val.radius"));
    }
    assert!(exact_vector::bake_android(bound_plan).is_err());
    assert!(exact_vector::bake(bound_plan).is_err());

    let static_plan = contract::compile(
        r#"component App:
  view:
    svg width=24 height=24 viewBox="0 0 24 24":
      path d="M0 0 L24 24" stroke-width=2 stroke="currentColor" fill="none"
"#,
    )
    .unwrap();
    let (sel_static, args_static) =
        exact_macos::build::preview_recipe_args(&static_plan, &cfg, true).unwrap();
    assert!(sel_static.vectors);
    let (_, links) = emit_links(&sel_static);
    assert!(!links.contains("SceneTable.vectorpaint.rawValue"));
    assert!(!links.contains("val.radius"));
    assert!(!sel_static.archive_plan.bound_path);
    assert!(
        !args_static.iter().any(|a| a.contains("exact_bound_path")),
        "static svg must not pass exact_bound_path: {args_static:?}"
    );
    assert_eq!(
        exact_vector::bake_uikit(&static_plan).unwrap(),
        exact_vector::bake(&static_plan).unwrap()
    );

    let metric_plan = contract::compile(
        r#"component App:
  state w = 2
  state rad = 5
  view:
    svg width=24 height=24 viewBox="0 0 24 24":
      circle cx=12 cy=12 r=rad stroke-width=w stroke="currentColor" fill="none"
"#,
    )
    .unwrap();
    let (sel_metric, args_metric) =
        exact_macos::build::preview_recipe_args(&metric_plan, &cfg, true).unwrap();
    assert!(sel_metric.vectors);
    let (_, links) = emit_links(&sel_metric);
    assert!(!links.contains("SceneTable.vectorpaint.rawValue"));
    assert!(links.contains("val.radius"));
    assert!(!sel_metric.archive_plan.bound_path);
    assert!(!args_metric.iter().any(|a| a.contains("exact_bound_path")));
    assert!(exact_vector::bake_uikit(&metric_plan).is_ok());
    exact_core_link::emit_appkit(
        &metric_plan,
        sel_metric.archive_plan.images,
        sel_metric.archive_plan.tier2,
        sel_metric.native_hints,
        sel_metric.scene_admission,
    )
    .unwrap();

    let hello = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let sel_hello = select_for_plan(&hello, &cfg, true);
    assert!(!sel_hello.vectors && !sel_hello.archive_plan.bound_path);
    let (_, links_hello) = emit_links(&sel_hello);
    assert!(!links_hello.contains("SceneTable.vectorpaint"));
}

#[test]
fn seeded_appkit_sheet_check_and_build_agree_on_every_branch() {
    let app = tempfile::tempdir().unwrap();
    let config = MacosAppConfig::defaults_for("Sheets");
    let plan = contract::compile(include_str!("mail/fullscreen.contract")).unwrap();
    let check = |plan: &exact_plan::Plan, expected: bool| {
        let report = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
            .admit_appkit(plan)
            .unwrap();
        assert_eq!(report.missing.is_empty(), expected, "{:?}", report.missing);
        let result = admit_plan(plan, app.path(), false);
        assert_eq!(result.is_ok(), expected, "{result:?}");
        for release in [false, true] {
            let selected = select_for_plan(plan, &config, release);
            assert!(selected.dialogs && selected.native_hints);
            let emit = if release {
                exact_core_link::emit_appkit
            } else {
                exact_core_link::emit_appkit_development
            };
            let result = emit(
                plan,
                selected.archive_plan.images,
                selected.archive_plan.tier2,
                selected.native_hints,
                selected.scene_admission,
            );
            assert_eq!(result.is_ok(), expected, "{:?}", result.err());
        }
    };
    check(&plan, true);
    for (valid, invalid) in [("75% large", "101%"), ("visible", "shown")] {
        let mut bad = plan.clone();
        let index = bad.strings.iter().position(|s| s == valid).unwrap();
        bad.strings.set(index, invalid);
        check(&bad, false);
    }
    let hello = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let selected = select_for_plan(&hello, &config, true);
    assert!(!selected.dialogs);
    let (_, swift) = emit_links(&selected);
    assert!(!swift.contains("dialogAttributes("));
    assert!(!swift.contains("MacSheetHeight"));
}

#[test]
fn only_an_app_with_controls_links_the_first_click() {
    let config = MacosAppConfig::defaults_for("Click");
    for (view, linked) in [
        ("text \"Hello\"", false),
        ("column cursor=\"pointer\" width=10 height=10", false),
        ("button \"Go\"", true),
        ("text \"Go\" href=\"\"", false),
        ("text \"Go\" href=\"https://example.test/\"", true),
        ("text \"Go\" role=\"button\" press=go", true),
        ("column role=\"button\" aria-label=\"Go\" press=go", true),
    ] {
        let source = format!(
            "component App:\n  state n = 0\n  action go:\n    n = 1\n  view:\n    {view}\n"
        );
        let plan = contract::compile(&source).unwrap();
        let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(links.contains("acceptsFirstMouse"), linked, "{view}");
    }
}

#[test]
fn wall_clock_follows_the_resource_even_without_a_timer() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/select");
    let config = MacosAppConfig::load(&app).unwrap();
    for source in [
        "component App:\n  resource wall = exactTime()\n  view:\n    text wall.timeZone\n",
        "component App:\n  view:\n    text \"Hello\"\n",
    ] {
        let plan = contract::compile(source).unwrap();
        admit_plan(&plan, &app, false).unwrap();
        for release in [true, false] {
            let mut selected = select_for_plan(&plan, &config, release);
            let enabled = !plan.resources.is_empty();
            let (header, links) = emit_links(&selected);
            assert_eq!(selected.archive_plan.wall_clock, enabled);
            assert_eq!(header.contains("exact_session_refresh_wall_clock"), enabled);
            for event in [
                "didWakeNotification",
                "NSSystemTimeZoneDidChange",
                "NSSystemClockDidChange",
            ] {
                assert_eq!(links.contains(event), enabled);
            }
            assert_eq!(links.contains("observeWallClock(host)"), enabled);
            for path in [None, Some("links.rs")] {
                let recipe = exact_apple_tool::build::core_archive_recipe(
                    "target",
                    &selected.archive_plan,
                    path,
                )
                .unwrap();
                assert_eq!(
                    recipe.iter().any(|a| a.contains("exact_wall_clock")),
                    enabled
                );
            }
            selected.worker_engine = true;
            let (header, _) = emit_links(&selected);
            assert_eq!(header.contains("exact_worker_refresh_wall_clock"), enabled);
            assert!(!header.contains("exact_session_refresh_wall_clock"));
            selected.worker_engine = false;
            selected.origin = true;
            let (header, _) = emit_links(&selected);
            assert_eq!(
                header.contains("exact_origin_view_refresh_wall_clock"),
                enabled
            );
            assert!(!header.contains("exact_session_refresh_wall_clock"));
        }
    }
}

#[test]
fn dialog_owner_does_not_require_a_router_or_programmatic_commands() {
    let config = MacosAppConfig::defaults_for("Review");
    for (role, sheet) in [("", true), ("role=\"alertdialog\"", false)] {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Ask" commandfor="sheet" command="show-modal"
      dialog id="sheet" {role}:
        text "Content"
        button "Done" commandfor="sheet" command="close"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(!selected.router && !selected.dialog_commands);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("let exact_session_update_owner ="), sheet);
        assert_eq!(links.contains("final class AppRoutePane"), sheet);
        assert!(!links.contains("class MacRouteSheet"));
        assert!(!links.contains("func attachRoute("));
    }
}

#[test]
fn only_a_callable_text_export_links_the_panel_and_the_native_press() {
    let config = MacosAppConfig::defaults_for("Exporter");
    let action = r#"  action save:
    saveFile("note", text="Tea", suggestedName="Tea.md")
"#;
    for (declaration, view, selected) in [
        ("", r#"text "saveFile""#, false),
        (action, r#"text "Draft""#, false),
        (action, r#"button "Save" press=save"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n{declaration}  view:\n    {view}\n"
        ))
        .unwrap();
        for release in [false, true] {
            let (links, args) =
                exact_macos::build::preview_recipe_args(&plan, &config, release).unwrap();
            let (_, swift) = emit_links(&links);
            assert_eq!(links.archive_plan.mac_text_export, selected);
            assert_eq!(
                args.iter().any(|s| s.contains("exact_mac_export_check")),
                !declaration.is_empty(),
                "the bundled plan checker must recognize even unbound actions"
            );
            assert_eq!(links.host_commands, selected);
            assert_eq!(
                args.iter().any(|s| s.contains("exact_mac_text_export")),
                selected
            );
            assert_eq!(swift.contains("NSSavePanel()"), selected);
            if selected {
                assert!(links.native_events && links.captured.is_some_and(|c| c.shown));
                assert!(exact_core_link::admit_ios(&plan, false).is_err());
            }
        }
    }
}

#[test]
fn admit_appkit_matches_emit_appkit_and_tracks_svg_rect_dimensions() {
    let gradient = contract::compile(
        r##"component App:
  view:
    view width=80 height=40 background-image="linear-gradient(#ff0000, #0000ff)"
"##,
    )
    .unwrap();
    for native in [false, true] {
        assert_eq!(
            exact_core_link::admit_appkit(&gradient, false, native, false),
            exact_core_link::emit_appkit(&gradient, false, false, native, false).map(drop)
        );
    }
    assert!(exact_core_link::admit_appkit(&gradient, false, false, false).is_err());
    let svg = contract::compile(
        r##"component App:
  state wide = false
  view:
    svg width=100 height=40 viewBox="0 0 100 40":
      rect x=0 y=0 width=(wide ? 80 : 40) height=(wide ? 30 : 20) fill="#336699"
"##,
    )
    .unwrap();
    let emitted = exact_core_link::emit_appkit(&svg, true, false, true, false).unwrap();
    assert!(exact_core_link::admit_appkit(&svg, true, true, false).is_ok());
    let (w, h) = (
        exact_schema::StyleId::Width as u16,
        exact_schema::StyleId::Height as u16,
    );
    assert!(
        emitted.contains(&format!("bound_edges: &[{w}, {h}]"))
            || emitted.contains(&format!("bound_edges: &[{h}, {w}]"))
    );
}

#[test]
fn only_a_localized_plan_samples_the_system_language_and_hour_cycle() {
    let app = tempfile::tempdir().unwrap();
    let strings = app.path().join("strings");
    std::fs::create_dir(&strings).unwrap();
    std::fs::write(strings.join("en.json"), r#"{"title":"Title"}"#).unwrap();
    let source = app.path().join("app.contract");
    std::fs::write(
        &source,
        r#"component App:
  action system:
    setLocale("")
  view:
    button t("title") press=system
"#,
    )
    .unwrap();
    let localized = contract::compile_path(&source).unwrap();
    std::fs::write(strings.join("de.json"), r#"{"title":"Titel"}"#).unwrap();
    let clock_source = "component App:\n  view:\n    text formatTime(46800000, 0, \"short\")\n";
    let formatted = contract::compile_path_source(&source, clock_source).unwrap();
    assert!(formatted.texts.is_empty() && formatted.format.is_some());
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let clock = contract::compile(clock_source).unwrap();
    let config = MacosAppConfig::defaults_for("locale");
    for release in [false, true] {
        for (plan, expected) in [
            (&plain, false),
            (&clock, false),
            (&localized, true),
            (&formatted, true),
        ] {
            let (selected, args) =
                exact_macos::build::preview_recipe_args(plan, &config, release).unwrap();
            let (_, links) = emit_links(&selected);
            for flag in ["exact_localized", "exact_wall_clock"] {
                assert_eq!(
                    args.iter().any(|arg| arg.contains(flag)),
                    expected,
                    "{flag}"
                );
            }
            assert_eq!(links.contains("exact_mac_locale"), expected);
            assert_eq!(
                links.contains("NSLocale.currentLocaleDidChangeNotification"),
                expected
            );
        }
    }
}

#[test]
fn macos_window_subtitle_links_only_for_a_header_with_its_own_text() {
    let config = MacosAppConfig::defaults_for("Study");
    let select = |source: &str| {
        let plan = contract::compile(source).unwrap();
        select_for_plan(&plan, &config, true)
    };
    let linked = |source: &str| emit_links(&select(source)).1.contains("window.subtitle =");
    assert!(linked(include_str!("subtitle/app.contract")));
    let plain = include_str!("subtitle/plain/app.contract");
    assert!(linked(plain));
    let selected = select(plain);
    assert!(!selected.scene_admission && !selected.nav_chrome);

    // The list section and the router's Not Found page have a header too.
    let page = |header: &str| {
        let header = header.replace('\n', "\n          ");
        format!(
            "routes nav:\n  home \"/\"\ncomponent App:\n  state n = 0\n  action go:\n    n = 1\n  view:\n    main navigationKey=\"1\":\n      column navigationKey=\"1\" navigationBar=\"auto\":\n        header:\n          {header}\n        section:\n          header:\n            text \"Results\"\n"
        )
    };
    // The minimal engine leaves this header and its button in the page. The subtitle must not
    // select the engine that hides them.
    let inline = "h1 \"A\"\ntext \"b\"\nbutton \"Add\" press=go";
    let inline = page(inline).replace(" navigationBar=\"auto\"", "");
    assert!(!linked(&inline) && !select(&inline).native_hints);
    for (header, shown) in [
        ("h1 \"A\"\ntext \"b\"", true),
        ("h1 \"A\"\nrow role=\"group\":\n  text \"b\"", true),
        (
            "h1 \"A\"\ntext \"b\" role=(n > 0 ? \"status\" : \"\")",
            true,
        ),
        ("h1 \"A\"\ntext \"b\" role=\" \"", true),
        ("h1 \"A\"\nif n > 0:\n  text \"b\"", true),
        ("if n > 0:\n  h1 \"A\"\nelse:\n  h1 \"B\"\ntext \"c\"", true),
        ("button press=go:\n  h1 \"A\"\n  text \"b\"", true),
        ("h1 \"A\"", false),
        ("h1 \"A\"\ntext \"b\" role=\"status\"", false),
        ("h1 \"A\"\nrow role=\"status\":\n  text \"b\"", false),
        ("h1 \"A\"\nbutton \"b\" press=go", false),
        ("h1 \"A\"\nbutton press=go:\n  row:\n    text \"b\"", false),
        (
            "h1 \"A\"\nbutton press=go:\n  if n > 0:\n    text \"b\"",
            false,
        ),
        ("h1 \"A\"\nrow href=\"/\":\n  text \"b\"", false),
    ] {
        assert_eq!(linked(&page(header)), shown, "{header}");
    }
}
