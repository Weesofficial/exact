use super::*;

#[test]
fn stock_materials_link_for_loaded_plans_not_per_app_hello() {
    let app = root().join("apps/hello");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    for (action, resident, linked) in [
        (BuildAction::LinkOwn(Own::Core), false, false),
        (BuildAction::LinkOwn(Own::DynamicCore), false, true),
        (BuildAction::ModuleHost(&app), false, false),
        (BuildAction::LinkOwn(Own::Core), true, true),
    ] {
        let own = Selected::of(&action);
        let mut sources = vec![];
        let hooks = swift_link::select_opt_in_hosts(
            &plan,
            &app,
            false,
            resident,
            own.is_dynamic_core(),
            &mut sources,
            &own,
        )
        .unwrap();
        assert_eq!(hooks.material, linked);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("glass/GlassHost.swift")),
            linked
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn recipe(
    directory: &str,
    target: &str,
    development: bool,
    catalogue: &str,
    piece: &str,
    images: bool,
    tier2: bool,
    links: Option<&str>,
) -> Vec<String> {
    recipe_with_options(
        directory,
        target,
        development,
        catalogue,
        piece,
        images,
        false,
        tier2,
        false,
        false,
        false,
        links,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn recipe_with_options(
    directory: &str,
    target: &str,
    development: bool,
    catalogue: &str,
    piece: &str,
    images: bool,
    worlds: bool,
    tier2: bool,
    gestures: bool,
    ibex_carrier: bool,
    tier2_stress_lab: bool,
    links: Option<&str>,
) -> Vec<String> {
    let mut selected = Selected::of(&BuildAction::LinkOwn(if tier2 {
        Own::Tier2
    } else {
        Own::Core
    }));
    selected.config.images = images;
    selected.config.worlds = worlds;
    selected.config.gestures = gestures;
    selected.config.ibex_carrier = ibex_carrier;
    selected.stress_lab = tier2_stress_lab;
    let plan = selected.ios_plan(development, (catalogue, target, piece), false);
    core_archive_recipe(directory, &plan, links).unwrap()
}

#[test]
fn described_controls_select_the_hint_publisher() {
    for (element, enabled) in [
        (r#"button "Share" title="Send""#, false),
        (r#"button "Share" aria-description="Send""#, true),
        (
            r#"input aria-label="Name" aria-description="Full name""#,
            true,
        ),
        (
            r#"text "Guide" href="/guide" aria-description="Opens guide""#,
            true,
        ),
        (
            r#"image "symbol:star" alt="Star" aria-description="Favorite""#,
            true,
        ),
        (
            r#"column role="img" aria-label="Chart" aria-description="Trend""#,
            true,
        ),
        (
            r#"column role="link" aria-label="Details" aria-description="Opens guide""#,
            true,
        ),
        (
            r#"input type="checkbox" switch aria-label="Daily reminder" aria-description="Uses the default time""#,
            true,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {element}\n")).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(&plan, &serde_json::json!({}), true)
            .unwrap();
        for catalogue in ["rust", "rust-native", "rust-admission"] {
            let archive = own.ios_plan(false, (catalogue, "aarch64-apple-ios", "inputs"), true);
            let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_advisory")),
                enabled,
                "{element} in {catalogue}"
            );
        }
    }
}

#[test]
fn uikit_release_links_stacking_only_when_the_plan_needs_paint_order() {
    for (sibling, stacking) in [("", false), ("      box height=80\n", true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column position="relative":
{sibling}      column height=40:
        text "Badge" position="absolute" top=0 left=0
"#
        ))
        .unwrap();
        let selected = registered_product(&plan, Own::Core, false, false);
        for target in ["aarch64-apple-ios", "aarch64-apple-ios-sim"] {
            let archive = selected.ios_plan(false, ("rust", target, "session"), false);
            let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|arg| arg.contains(NO_STD)),
                !stacking,
                "{target}"
            );
        }
    }
}

#[test]
fn slider_text_links_only_for_described_sliders_or_reload() {
    let dir = tempfile::tempdir().unwrap();
    for description in ["", r#"aria-valuetext="Half""#] {
        let app = contract::compile(&format!(
            r#"component App:
  view:
    column:
      input type="range" value=50 aria-label="Volume" {description}
      box aria-valuetext="Other"
"#
        ))
        .unwrap();
        for reload in [false, true] {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            let hooks = swift_link::select_opt_in_hosts(
                &app,
                dir.path(),
                false,
                reload,
                false,
                &mut Vec::new(),
                &own,
            )
            .unwrap();
            let expected = reload || !description.is_empty();
            let mut swift = String::new();
            hooks.emit(&mut swift);
            assert!(swift.contains(&format!("linksSliderText() -> Bool {{ {expected} }}")));
            own.config.slider_text = hooks.slider_text;
            let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
            let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|a| a.contains("exact_slider_text")),
                expected
            );
        }
    }
}

#[test]
fn file_picker_links_cancellation_only_for_file_listeners_or_reload() {
    let dir = tempfile::tempdir().unwrap();
    for listener in ["", "cancel=reset"] {
        let app = contract::compile(&format!(
            r#"component App:
  state count = 0
  action reset:
    count = 0
  view:
    column:
      input type="file" aria-label="Upload" {listener}
      dialog id="draft" aria-label="Draft" cancel=reset:
        text "Draft"
"#
        ))
        .unwrap();
        for reload in [false, true] {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            let hooks = swift_link::select_opt_in_hosts(
                &app,
                dir.path(),
                false,
                reload,
                false,
                &mut Vec::new(),
                &own,
            )
            .unwrap();
            let expected = reload || !listener.is_empty();
            assert!(hooks.file_picker);
            assert_eq!(hooks.file_cancel, expected);
            own.config.file_picker = hooks.file_picker;
            own.config.file_cancel = hooks.file_cancel;
            let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
            let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|a| a.contains("exact_file_cancel")),
                expected
            );
        }
    }
}

#[test]
fn a_line_gap_links_only_for_an_app_with_its_own_fonts_or_reload() {
    let dir = tempfile::tempdir().unwrap();
    for (style, named) in [
        (r#"font-style="italic""#, false),
        (r#"font-family="ui-serif""#, false),
        (r#"font-family="Georgia, serif""#, true),
    ] {
        let source = format!("component App:\n  view:\n    text \"Title\" {style}\n");
        let app = contract::compile(&source).unwrap();
        for reload in [false, true] {
            let mut sources = Vec::new();
            let mut hooks = swift_link::select_opt_in_hosts(
                &app,
                dir.path(),
                false,
                reload,
                false,
                &mut sources,
                &Selected::of(&BuildAction::Link),
            )
            .unwrap();
            let links = |name: &str| sources.iter().any(|s| s.ends_with(name));
            assert!(links("fonts/FontsHost.swift"));
            assert_eq!(links("fonts/NormalLine.swift"), reload || named, "{style}");
            (hooks.worker_engine, hooks.typography) = (true, true);
            let mut swift = String::new();
            hooks.emit(&mut swift);
            let worker = swift.contains("func workerNormalLine");
            assert_eq!(worker, reload || named, "{style}");
        }
    }
}

#[test]
fn only_computed_after_selects_the_delay_reader() {
    for simulator in [false, true] {
        assert!(archive_recipes(simulator)
            .iter()
            .all(|args| args.iter().any(|s| s.contains("exact_literal_timers"))));
    }
    for (delay, computed) in [("250", false), ("ms", true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state ms = 250
  action stop:
    ms = 0
  task retry when ms > 0:
    after({delay}, stop)
  view:
    text "Retry"
"#
        ))
        .unwrap();
        let mut selected = Selected::of(&BuildAction::Link);
        selected
            .select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(selected.is_core(), computed);
        let product = selected.ios_plan(false, ("rust", "aarch64-apple-ios", "inputs"), false);
        let args = core_archive_recipe("out", &product, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|s| s.contains("exact_literal_timers")),
            !computed
        );
    }
}

#[test]
fn only_a_fixed_literal_uses_the_text_session() {
    use exact_plan::input::TEXT_ROOT_TABLES;
    use exact_plan::{table_id, Plan, PlanError};
    let literal = contract::compile("component App:\n  view:\n    text \"Other text\"\n").unwrap();
    assert!(Plan::decode_admitted::<TEXT_ROOT_TABLES>(&literal.encode()).is_ok());
    let mut extra = literal.clone();
    extra.add_hatch("badge", Plan::hatch_platform_bit("web"));
    assert!(matches!(
        Plan::decode_admitted::<TEXT_ROOT_TABLES>(&extra.encode()),
        Err(PlanError::UnadmittedTable {
            id: table_id::HATCHES,
            ..
        })
    ));
    let boxes = contract::compile("component App:\n  view:\n    box:\n      text \"Other text\"\n")
        .unwrap();
    for (plan, development, updates, expected) in [
        (&literal, false, false, "session"),
        (&extra, false, false, "transport"),
        (&literal, true, false, "transport"),
        (&literal, false, true, "transport"),
        (&boxes, false, false, "transport"),
    ] {
        let mut selected = Selected::for_build(&BuildAction::Link, development);
        selected.config.delivery_check = updates;
        let piece = selected.base_session(plan);
        let (_, registry) = register(
            &mut selected,
            plan,
            false,
            false,
            false,
            ("header", "registry"),
        );
        let archive = selected
            .archive(
                Path::new("/out"),
                Options {
                    development,
                    ..Options::release(false)
                },
                Path::new("/catalogue"),
                ("rust", "aarch64-apple-ios", piece),
                false,
            )
            .unwrap();
        assert!(archive.ends_with(format!("libexact_apple_{expected}.a")));
        assert_eq!(registry.contains(OPENS), expected == "session");
        assert_eq!(registry.contains("fixedTextRoot"), expected == "session");
        assert_eq!(
            registry.contains("FixedTextPublication"),
            expected == "session"
        );
    }
}

#[test]
fn the_slot_parent_decides_whether_a_link_needs_inline_controls() {
    let calls = "      Panel():\n        text \"Other\" href=\"/\"\n".repeat(64);
    let source = format!(
        r#"component App:
  view:
    column:
      button "Save" -exact-control-size="small"
{calls}component Panel:
  slot
  view:
    column:
      children
"#
    );
    let mut plan = contract::compile(&source).unwrap();
    assert_eq!(plan.component_uses.len(), 64);
    assert_eq!(plan.component_use_frames.len(), 64);
    let titles = button_metrics::content(&plan).titles;
    assert_eq!(titles, [((1, 2), ["Save".to_owned()].into())].into());
    let inline = |plan: &exact_plan::Plan| {
        swift_link::text_sources(&mut Vec::new(), false, false, plan, false).0
    };
    assert!(!inline(&plan));
    // Contract only permits explicit runs in a paragraph. A decoded plan can use a slot.
    let parent = plan.component_slots[0].parent.unwrap();
    plan.nodes.to_mut()[parent.0 as usize].node_type = exact_schema::NodeType::Text as u8;
    assert!(inline(&exact_plan::Plan::decode(&plan.encode()).unwrap()));
}

#[test]
fn shipping_apple_release_archives_merge_functions_without_outlining() {
    let own = Selected::of(&BuildAction::LinkOwn(Own::Core));
    for (target, development, debug_info, merge) in [
        ("aarch64-apple-darwin", false, true, true),
        ("aarch64-apple-darwin", false, false, true),
        ("x86_64-apple-darwin", false, true, true),
        ("aarch64-apple-darwin", true, false, false),
        ("aarch64-apple-ios", false, false, true),
        ("aarch64-apple-ios", true, false, false),
        ("aarch64-apple-ios-sim", false, false, false),
    ] {
        let mut plan = own.ios_plan(development, ("rust-native", target, "inputs"), true);
        plan.appkit_host = target.ends_with("-darwin");
        plan.debug_info = debug_info;
        let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
        for (flag, expected) in [
            ("-Cpasses=mergefunc", merge),
            ("-Cllvm-args=-mergefunc-use-aliases", merge),
            ("-Cllvm-args=-tail-merge-size=2", false),
            ("-Cllvm-args=-enable-machine-outliner=always", false),
            ("-Cllvm-args=-machine-outliner-reruns=2", false),
        ] {
            let count = args
                .iter()
                .filter(|arg| arg.starts_with("build.rustflags="))
                .map(|arg| arg.matches(&format!("'{flag}'")).count())
                .sum::<usize>();
            assert_eq!(count, usize::from(expected), "{flag} in {args:?}");
        }
    }
}

#[test]
fn position_blocks_require_a_keyed_translation_and_a_release_uikit_reader() {
    let compile = |body: &str| {
        contract::compile(&format!(
            "component App:\n  state t = 0\n  view:\n    column:\n{body}\n"
        ))
        .unwrap()
    };
    let moving = compile("      for i in range(3) key=i:\n        box translate=`${t + i}px`");
    let outside = compile(
        "      box translate=`${t}px`\n      for i in range(3) key=i:\n        box width=i",
    );
    let fixed = compile("      for i in range(3) key=i:\n        box translate=\"2px\"");
    let mut enabled = Vec::new();
    for (name, plan) in [
        ("keyed", &moving),
        ("images", &moving),
        ("gestures", &moving),
        ("canvas", &moving),
        ("development", &moving),
        ("shared", &moving),
        ("mac", &moving),
        ("outside", &outside),
        ("fixed", &fixed),
    ] {
        let dev = matches!(name, "development" | "shared");
        let mut own = Selected::for_build(&BuildAction::LinkOwn(Own::Core), dev);
        own.configure_plan_providers(
            plan,
            &serde_json::json!({}),
            (name == "canvas", false, false),
        )
        .unwrap();
        own.config.gestures = name == "gestures";
        own.config.appkit_host = name == "mac";
        register(
            &mut own,
            plan,
            name == "images",
            true,
            name == "canvas",
            ("", ""),
        );
        let target = if name == "mac" {
            "aarch64-apple-darwin"
        } else {
            "aarch64-apple-ios"
        };
        let archive = own.ios_plan(dev, ("rust-native", target, "session"), true);
        let args =
            core_archive_recipe("out", &archive, (name != "shared").then_some("links.rs")).unwrap();
        if args.iter().any(|arg| arg.contains("exact_positions")) {
            enabled.push(name);
        }
    }
    assert_eq!(enabled, ["keyed", "images", "gestures"]);
}

#[test]
fn ios_dynamic_archives_select_gestures_only_for_device_stamps() {
    for (action, expected) in [
        (
            BuildAction::ModuleHost(Path::new("kit")),
            "exact-apple-session/app-modules,clipboard-writer",
        ),
        (
            BuildAction::LinkOwn(Own::DynamicCore),
            "exact-apple-session/gestures",
        ),
    ] {
        let args = ios_dynamic_recipe(
            "out",
            "aarch64-apple-ios",
            ("rust-vectors-admission-images", "inputs"),
            &Selected::of(&action),
        );
        let features: Vec<_> = args
            .windows(2)
            .filter(|pair| pair[0] == "--features")
            .map(|pair| pair[1].as_str())
            .collect();
        assert_eq!(features, [expected]);
    }
}

#[test]
fn dynamic_archives_reorder_sections_on_ios_only() {
    for (target, cfgs, expected) in [
        ("aarch64-apple-ios", &[][..], true),
        ("aarch64-apple-darwin", &["exact_host_appkit"][..], false),
    ] {
        let args = dynamic_recipe("out", target, "rust-vectors", "inputs", true, cfgs);
        let linked = args.iter().any(|a| a.contains("exact_section_reorder"));
        assert_eq!(linked, expected, "{target}");
    }
}

#[test]
fn core_image_shims_wire_real_image_sizes_entry_for_plain_and_captured_sessions() {
    let plan = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    for own in [Own::Core, Own::Tier2, Own::DynamicCore] {
        let mut selected = Selected::of(&BuildAction::LinkOwn(own));
        let (header, registry) = register(&mut selected, &plan, true, false, false, ("", ""));
        assert!(registry.contains("exact_images_snapshot_source"));
        assert!(
            selected.config.images,
            "missing image entries for {}",
            own.suffix(false)
        );
        assert!(
            !registry.contains("func exact_images_sizes("),
            "CORE_IMAGE_SHIMS must not stub exact_images_sizes as a no-op closure"
        );

        let captured = Some(captured_inputs::CapturedInputs {
            clock: true,
            shown: true,
        });
        for (inputs, worker, prefix) in [
            (None, false, "exact_session"),
            (captured, false, "exact_clock_shown"),
            (captured, true, "exact_worker"),
        ] {
            let (mut h, mut r) = (header.clone(), registry.clone());
            selected.emit_image_sizes(inputs, worker, &mut h, &mut r);
            assert!(h.contains(&format!("bool {prefix}_image_sizes(")));
            assert!(r.contains(&format!("let exact_images_sizes = {prefix}_image_sizes\n")));
        }

        if own == Own::DynamicCore {
            let catalogue = swift_hooks::scene_catalogue(false, false, true, true, true);
            let args = dynamic_recipe(
                "out",
                "aarch64-apple-ios",
                &catalogue,
                "inputs",
                selected.config.images,
                &[],
            );
            assert!(args.iter().any(|arg| arg.contains("exact_canvas_images")));
            assert!(!args.iter().any(|arg| arg.contains("exact_vectors")));
        }
        let (mut no_img_h, mut no_img_r) = (String::new(), String::new());
        register(&mut selected, &plan, false, false, false, ("", ""));
        selected.emit_image_sizes(captured, false, &mut no_img_h, &mut no_img_r);
        assert!(no_img_h.is_empty() && no_img_r.is_empty());
    }
}

#[test]
fn launch_requests_with_routed_false_omits_route_resolution() {
    let plain = contract::compile(
        "type Item = { id: string }\nsource load() -> Item[]:\n  url \"http://127.0.0.1:1/plain\"\ncomponent App:\n  resource items = load() as shape Item[] else empty()\n  view:\n    text \"Plain\"\n",
    )
    .unwrap()
    .encode();
    let shop = root().join("apps/shop/app.contract");
    let routed = contract::compile_path(&shop).unwrap().encode();
    assert_eq!(
        exact_loader::launch::requests_with::<false>(&plain, "exact3:///").len(),
        1
    );
    assert_eq!(
        exact_loader::launch::requests_with::<true>(&plain, "exact3:///").len(),
        1
    );
    assert!(
        exact_loader::launch::requests_with::<false>(&routed, "exact3:///").is_empty(),
        "ROUTED=false must not resolve routed plans"
    );
    assert_eq!(
        exact_loader::launch::requests_with::<true>(&routed, "exact3:///").len(),
        1
    );
}

#[test]
fn only_a_fixed_release_without_markdown_omits_the_parser() {
    let omits = |change: &dyn Fn(&mut CoreArchivePlan)| {
        let selected = Selected::of(&BuildAction::LinkOwn(Own::Core));
        let mut plan = selected.ios_plan(
            false,
            ("rust-native", "aarch64-apple-ios", "session"),
            false,
        );
        change(&mut plan);
        core_archive_recipe("rust-core", &plan, Some("links.rs"))
            .unwrap()
            .iter()
            .any(|arg| arg.contains("exact_no_markdown"))
    };
    assert!(omits(&|_| {}));
    assert!(!omits(&|plan| plan.markdown_runs = true));
    assert!(!omits(&|plan| plan.delivery_check = true));
    assert!(!omits(&|plan| plan.development = true));
    assert!(!omits(&|plan| plan.appkit_host = true));
}

#[test]
fn grouped_reorder_links_focus_and_row_lookup_only_for_a_bound_list() {
    use crate::build::swift_hooks::{owner_policy, SwiftHooks};
    let source = include_str!("../../../../contract/tests/fixtures/section-reorder.contract");
    for (binding, expected) in [("", false), ("reorderdrop=drop", true)] {
        let plan = contract::compile(&source.replace("reorderdrop=drop", binding)).unwrap();
        let args = native_archive_args(&plan, true);
        assert_eq!(
            args.iter().any(|a| a.contains("exact_section_reorder")),
            expected
        );
        let mut links = String::new();
        SwiftHooks {
            appearance: true,
            gestures: true,
            owner: owner_policy(&plan),
            ..Default::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func hasReorderGrips("), expected);
    }
}

#[test]
fn field_defaults_select_a_per_app_reader_outside_the_shared_catalogue() {
    for simulator in [false, true] {
        assert!(archive_recipes(simulator).iter().all(|args| args
            .iter()
            .any(|s| s.contains("exact_no_field_defaults") && s.contains("exact_no_functions"))));
    }
    let plan = contract::compile_path(&crate::root().join("apps/notes/app.contract")).unwrap();
    for development in [false, true] {
        let mut selected = Selected::for_build(&BuildAction::Link, development);
        selected
            .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let (dedicated, archive) = selected.select_session_archive(Some(&plan), false, false, None);
        assert!(!dedicated, "Notes exercises the general session");
        assert!(archive.unwrap().field_defaults);
    }
}

#[test]
fn live_options_link_only_for_changing_menus_or_reload() {
    let dir = tempfile::tempdir().unwrap();
    for (body, live) in [
        ("option \"Calm\"", false),
        ("for m in [\"Calm\"] key=m:\n        option m", true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    select aria-label=\"Mood\":\n      {body}\n"
        ))
        .unwrap();
        let args = native_archive_args(&plan, true);
        assert_eq!(args.iter().any(|a| a.contains("exact_live_options")), live);
        for (resident, dynamic) in [(false, false), (true, false), (false, true)] {
            let hooks = swift_link::select_opt_in_hosts(
                &plan,
                dir.path(),
                false,
                resident,
                dynamic,
                &mut Vec::new(),
                &Selected::default(),
            )
            .unwrap();
            let mut swift = String::new();
            hooks.emit(&mut swift);
            let expected = live || resident || dynamic;
            assert!(swift.contains(&format!("linksLiveOptions() -> Bool {{ {expected} }}")));
        }
    }
}
