use super::*;

#[test]
fn placed_buttons_select_menu_commands_independently_of_shortcuts() {
    let app = |attr: &str| {
        contract::compile(&format!(
            "component App:\n  state count = 0\n  action share:\n    count = count + 1\n  view:\n    button \"Share\" {attr} press=share\n"
        )).unwrap()
    };
    let plain = app("");
    let keys = app(r#"aria-keyshortcuts="Meta+Shift+S""#);
    let study = app(r#"-exact-menu="menu(Study)""#);
    let links = |plan: &exact_plan::Plan, navigation, reloadable| {
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(plan, navigation, false, false, false, reloadable);
        let mut source = String::new();
        hooks.emit(&mut source);
        let commands = source.contains("override var keyCommands");
        assert_eq!(
            source.contains("UIMenuSystem.main.setNeedsRebuild()"),
            commands
        );
        (commands, source.contains("ExactSceneMenuCommand"))
    };
    assert!(!crate::selection::native_hints(&keys));
    assert!(!crate::selection::window_keys(&keys));
    let native = crate::selection::native_hints(&study);
    let (header, _) = crate::build::scene_headers(false, false, native, native, false, false);
    assert!(header.contains("ExactSceneMenuCommand"));
    for placement in ["none", "dock", "none dock", "status"] {
        let ignored = app(&format!(r#"-exact-menu="{placement}""#));
        assert_eq!(links(&ignored, false, false), (false, false));
        let keys = app(&format!(
            r#"-exact-menu="{placement}" aria-keyshortcuts="Meta+Shift+S""#
        ));
        assert_eq!(links(&keys, false, false), (true, false));
    }
    let named = app(r#"-exact-menu="menu(dock) separator""#);
    assert_eq!(links(&named, false, false), (true, true));
    for navigation in [false, true] {
        assert_eq!(links(&plain, navigation, false), (false, false));
        assert_eq!(links(&keys, navigation, false), (true, false));
        assert_eq!(links(&study, navigation, false), (true, true));
        assert_eq!(links(&plain, navigation, true), (true, true));
    }
}

#[test]
fn select_chrome_extras_links_readouts_only_for_status_or_reloadable_chrome_plans() {
    use super::super::SwiftHooks;

    let plain_src = r#"
routes nav:
  home "/"
component App:
  view:
    main width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` navigationBar="auto":
            header:
              h1 "Home"
            text "Body"
"#;
    let status_src = plain_src.replace(
        "              h1 \"Home\"",
        "              h1 \"Home\"\n              text \"Live\" role=\"status\"",
    );
    let dynamic_no_literal_src = r#"
routes nav:
  home "/"
component App:
  state kind = "none"
  view:
    main width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` navigationBar="auto":
            header:
              h1 "Home"
              text "Live" role=kind
            text "Body"
"#;
    let plain = contract::compile(plain_src).unwrap();
    let status = contract::compile(&status_src).unwrap();
    let dynamic = contract::compile(dynamic_no_literal_src).unwrap();
    let app_nav =
        contract::compile_path(&crate::root().join("apps/apple-navigation/app.contract")).unwrap();

    let count = |chrome: bool, plan: &exact_plan::Plan, reloadable: bool| -> (bool, usize) {
        let mut hooks = SwiftHooks::default();
        let mut sources = Vec::new();
        hooks.select_chrome_extras(chrome, plan, reloadable, &mut sources);
        let n = sources
            .iter()
            .filter(|p| p.ends_with("ChromeReadout.swift"))
            .count();
        (hooks.chrome_readouts, n)
    };

    assert_eq!(count(true, &plain, false), (false, 0));
    assert_eq!(count(true, &status, false), (true, 1));
    assert_eq!(count(true, &dynamic, false), (true, 1));
    assert_eq!(count(true, &app_nav, false), (true, 1));
    assert_eq!(count(true, &plain, true), (true, 1));
    assert_eq!(count(false, &status, false), (false, 0));
}

#[test]
fn bar_prominence_links_only_for_header_actions_that_can_request_it() {
    let src = r#"
routes nav:
  home "/"
component App:
  state active = false
  state label = "hello"
  action toggle:
    active = !active
    label = label + "x"
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="auto":
          header:
            h1 "Edit"
            button press=toggle buttonStyle="plain":
              text "Done"
          button press=toggle buttonStyle="bordered-prominent":
            text "Continue"
"#;
    let linked = |style: &str, reloadable| {
        let plan = contract::compile(&src.replace(r#""plain""#, style)).unwrap();
        let mut hooks = super::super::SwiftHooks {
            button: true,
            button_face: true,
            ..Default::default()
        };
        hooks.select_chrome_extras(true, &plan, reloadable, &mut Vec::new());
        let mut links = String::new();
        hooks.emit(&mut links);
        links.contains("ButtonFaceOverride.borderedProminent")
    };
    for (style, expected) in [
        (r#""plain""#, false),
        (r#""bordered-prominent""#, true),
        (r#"(active ? "plain" : "bordered-prominent")"#, true),
        (r#"(active ? "plain" : "filled")"#, false),
        (
            r#"(label.trim() == "" ? "plain" : "bordered-prominent")"#,
            true,
        ),
        (r#"(label.trim() == "" ? "plain" : "filled")"#, false),
        (
            r#"(label.trim() == "bordered-prominent" ? "plain" : "filled")"#,
            false,
        ),
    ] {
        assert_eq!(linked(style, false), expected, "{style}");
    }
    assert!(linked(r#""plain""#, true));
}

#[test]
fn bar_prominence_follows_match_results_including_an_open_arm() {
    for (some, expected) in [
        (r#""filled""#, false),
        (r#""bordered-prominent""#, true),
        ("label.trim()", true),
    ] {
        // Compile the match as text because buttonStyle only admits literal choices.
        let plan = contract::compile(&format!(
            r#"component App:
  state label = "hello"
  view:
    text (match parseNumber(label) {{ case some(n) => {some}, case none => "plain" }})
"#
        ))
        .unwrap();
        let text = plan
            .bindings
            .iter()
            .find(|b| b.is_prop(exact_schema::PropId::Text))
            .unwrap();
        assert_eq!(
            selection::may_return_word(&plan, &text, "bordered-prominent"),
            expected,
            "{some}"
        );
    }
}

#[test]
fn fold_env_hooks_are_absent_by_default_and_emitted_when_selected_1245() {
    use super::super::SwiftHooks;

    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(
        !plain.contains("FoldHost"),
        "P9: default Links.swift must not mention FoldHost"
    );
    for hook in [
        "sendViewportSample",
        "prepareFoldHost",
        "closeFoldHost",
        "applyFoldLayout",
        "captureFoldPaint",
        "settleFoldDisplay",
        "foldInstantFrame",
        "foldFrameView",
        "cancelFoldAnimations",
        "cancelFoldViewAnimations",
        "cancelFoldPaintTree",
        "syncFoldGestureDrag",
        "cancelFoldGestureHeight",
        "clearFoldGestureDrag",
        "syncFoldHeightDrag",
    ] {
        assert!(!plain.contains(hook), "non-fold Links.swift leaked {hook}");
    }

    let mut wired = String::new();
    SwiftHooks {
        viewport: true,
        fold_env: true,
        gestures: true,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert!(
        wired.contains("func prepareFoldHost(_ view: SessionView) { FoldHost.ensure(on: view) }")
    );
    assert!(wired.contains("insets: insets, changed: changed)"));
    assert!(wired.contains("func sendViewportSample(_ view: SessionView"));
    assert!(wired.contains("func engineSplitColumnFrames(_ view: SessionView"));
    assert!(wired.contains("func settleFoldDisplay(_ view: SessionView)"));
    assert!(wired.contains("func applyFoldLayout(_ view: SessionView"));
    assert!(wired.contains("func foldInstantFrame(_ view: SessionView"));
    assert!(wired.contains("func foldFrameView(_ view: SessionView"));
    assert!(wired.contains("func cancelFoldAnimations(_ host: SessionView"));
    assert!(wired.contains("func cancelFoldViewAnimations(_ host: SessionView"));
    assert!(wired.contains("func cancelFoldPaintTree(_ host: SessionView"));
    assert!(wired.contains("func syncFoldGestureDrag(_ session: GestureSessionHost"));
    assert!(wired.contains("func cancelFoldGestureHeight(_ session: GestureSessionHost"));
    assert!(wired.contains("func clearFoldGestureDrag(_ session: GestureSessionHost"));
    assert!(wired.contains("func syncFoldHeightDrag(_ recognizer: ExactHeightDrag"));
    assert!(wired.contains("func captureFoldPaint(_ view: SessionView, enabled: Bool)"));
    assert!(
        wired.contains("func closeFoldHost(_ view: SessionView) { FoldHost.detach(from: view) }")
    );

    assert!(!wired.contains("heightPolicy:"));

    let mut styled = String::new();
    SwiftHooks {
        viewport: true,
        fold_env: true,
        appearance: true,
        transform: true,
        ..SwiftHooks::default()
    }
    .emit(&mut styled);
    assert!(styled.contains("func captureFoldPaint(_ view: SessionView, enabled: Bool)"));
    assert!(styled.contains("view.layers[id]"));
    assert!(styled.contains("heightPolicy:"));
    assert!(styled.contains("($0.transitions & 16) == 0 && ($0.transitions & 8) != 0"));
}

#[test]
fn delivery_checks_synchronous_sessions_in_single_and_shared_windows() {
    use super::super::{DeliveryHooks, SwiftHooks};

    let checks = |hooks: SwiftHooks| {
        let mut links = String::new();
        hooks.emit(&mut links);
        links.contains("func deliverySessionRefusal(")
    };
    let view = || SwiftHooks {
        delivery: DeliveryHooks::View,
        ..SwiftHooks::default()
    };
    assert!(checks(view()));
    assert!(checks(SwiftHooks {
        window_host: true,
        in_app_abi: true,
        ..view()
    }));
    assert!(!checks(SwiftHooks::default()));
    assert!(!checks(SwiftHooks {
        delivery: DeliveryHooks::Origin,
        ..SwiftHooks::default()
    }));
    assert!(!checks(SwiftHooks {
        worker_engine: true,
        ..view()
    }));
    assert!(!checks(SwiftHooks {
        canvas: true,
        ..view()
    }));
    assert!(!checks(SwiftHooks {
        resident: true,
        ..view()
    }));
}

#[cfg(target_os = "macos")]
#[test]
fn routed_haptic_update_selects_one_release_for_every_window() {
    use super::super::{DeliveryHooks, SwiftHooks};
    use std::process::Command;

    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Launch.swift");
    let header = temp.path().join("App.h");
    let bin = temp.path().join("Launch");
    // Each release is represented by its cue byte. The app handle exposes the selected byte.
    std::fs::write(
        &header,
        r#"#include <stdint.h>
#include <stddef.h>
static inline void *exact_app_create(const uint8_t *bytes, size_t count) {
    return count == 1 ? (void *)(uintptr_t)*bytes : NULL;
}
static inline void exact_app_destroy(void *app) {}
"#,
    )
    .unwrap();
    let fixture = include_str!("../../tests/haptics/Routed.swift");
    let checks = include_str!("../../../delivery/swift/Checks.swift");
    for ibex_carrier in [false, true] {
        let mut links = String::new();
        SwiftHooks {
            window_host: true,
            in_app_abi: true,
            delivery: DeliveryHooks::View,
            ibex_carrier,
            ..Default::default()
        }
        .emit(&mut links);
        let mut hooks = String::new();
        emit_app_hooks(&mut hooks, true, ibex_carrier);
        assert!(links.contains(&hooks));
        assert!(!links.contains("DeliveryHost.transfer(from: screen"));
        let prepare = links
            .lines()
            .find(|line| line.contains("func prepareIbexCarrier("))
            .unwrap();
        let screen = format!("extension ScreenController {{\n{prepare}\n}}");
        std::fs::write(&source, format!("{fixture}\n{checks}\n{hooks}\n{screen}")).unwrap();
        let mut build = Command::new("xcrun");
        build.args(["swiftc", "-parse-as-library", "-warnings-as-errors"]);
        build.arg("-import-objc-header").arg(&header);
        if ibex_carrier {
            build.args(["-D", "CARRIER"]);
        }
        let output = build.arg(&source).arg("-o").arg(&bin).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&bin).status().unwrap().success());
    }
}

#[test]
fn reusable_sheet_hosts_read_the_loaded_routes_in_declaration_and_height_order() {
    let plan = contract::compile(include_str!("../../../development/app.contract")).unwrap();
    for (resident, dynamic, navigation, canvas) in [
        (true, false, true, false),
        (false, true, true, false),
        (false, false, true, false),
        (false, true, false, false),
        (true, false, true, true),
    ] {
        let mut hooks = super::super::SwiftHooks {
            resident,
            canvas,
            scroll: true,
            viewport: true,
            ..Default::default()
        };
        hooks
            .owner
            .select_geometry(&plan, resident, dynamic, canvas);
        hooks.configure_window_hosts(&plan, navigation, false, false, true, dynamic);
        let mut output = String::new();
        hooks.emit(&mut output);
        for needle in [
            "exact_session_route_stops(",
            "exact_session_inset_readers(session)",
            "insets.controller",
            "insets.routed",
            "insets.regions",
            "insets.padding",
            "insets.dynamic_padding",
            "loadedRoutes(self)?.detents(",
            "exact_session_sheet_preferences(",
            "func configureRouteSheet(",
            "func updateFormSheetHeights(",
            "sheet.prefersEdgeAttachedInCompactHeight",
            "sheet.prefersScrollingExpandsWhenScrolledToEdge",
            "sheet.widthFollowsPreferredContentSizeWhenEdgeAttached",
            "sheet.largestUndimmedDetentIdentifier =",
            "func reportSheetInteraction(",
            "exact_session_set_sheet_interaction(",
            "requestedSheetStop(_ view: SessionView",
            "routeInitialDetent(_ view: SessionView",
            "applyRouteGrabber(view, root, sheet, initial: true)",
            "fittedRouteDetent(",
        ] {
            assert_eq!(
                output.contains(needle),
                navigation && !canvas && (resident || dynamic),
                "{needle}"
            );
        }
    }
}

#[test]
fn loaded_sheet_stops_preserve_the_declared_index_after_sorting() {
    use std::ffi::{c_char, c_void, CStr};
    type Stops = Vec<(u32, usize, String, f64)>;
    extern "C" fn add(
        context: *mut c_void,
        route: u32,
        index: usize,
        unit: *const c_char,
        height: f64,
    ) {
        // The callback borrows the vector for this call and the unit is a static C string.
        let stops = unsafe { &mut *context.cast::<Stops>() };
        let name = unsafe { CStr::from_ptr(unit) }
            .to_string_lossy()
            .into_owned();
        stops.push((route, index, name, height));
    }
    let plan = contract::compile(
        r#"
routes nav:
  home "/":
    form "/form" modal sizing="form" width=640 detents="large,50%" undimmed="50%" edgeAttached=true scrollExpands=false widthFollowsPreferredContentSize=true:
      child "/form/child" modal sizing="page" detents="medium large" scrollExpands=true widthFollowsPreferredContentSize=false
    panel "/panel" modal detents="300 180" undimmed="300"
    fit "/fit" modal detents="fit-content"
    plain "/plain" modal
component App:
  view:
    text "Home"
"#,
    )
    .unwrap();
    #[derive(Default)]
    struct Preferences {
        sizes: Vec<(u32, bool, f64)>,
        options: Vec<(u32, bool, Option<bool>, Option<bool>, usize)>,
    }
    extern "C" fn size(raw: *mut c_void, route: u32, form: bool, width: f64) {
        let rows = unsafe { &mut *raw.cast::<Preferences>() };
        rows.sizes.push((route, form, width));
    }
    extern "C" fn options(
        raw: *mut c_void,
        route: u32,
        edge: bool,
        expands: *const bool,
        follows: *const bool,
        limit: usize,
    ) {
        // All pointers are borrowed only for this synchronous callback.
        unsafe {
            (*raw.cast::<Preferences>()).options.push((
                route,
                edge,
                expands.as_ref().copied(),
                follows.as_ref().copied(),
                limit,
            ));
        }
    }
    let mut rows = Preferences::default();
    exact_apple_session::sheet_preferences(
        &plan,
        std::ptr::from_mut(&mut rows).cast(),
        size,
        options,
    );
    assert_eq!(rows.sizes, [(2, true, 640.), (3, false, 0.)]);
    assert_eq!(
        rows.options,
        [
            (2, true, Some(false), Some(true), 2),
            (3, false, Some(true), Some(false), 0),
            (4, false, None, None, 1),
        ]
    );
    let mut stops = Stops::new();
    exact_apple_session::route_stops(&plan, std::ptr::from_mut(&mut stops).cast(), add);
    assert_eq!(
        stops,
        [
            (2, 1, "pct".into(), 0.5),
            (2, 0, "large".into(), 0.),
            (3, 0, "medium".into(), 0.),
            (3, 1, "large".into(), 0.),
            (4, 1, "pt".into(), 180.),
            (4, 0, "pt".into(), 300.),
            (5, 0, "fit".into(), 0.),
        ]
    );
}

#[test]
fn declared_route_detents_emit_links_swift_table_and_omit_when_unused() {
    let src = r#"
routes nav
  home "/" Home
    sheet "/sheet" modal Sheet detents="medium,large"
    custom "/custom" modal Custom detents="240 60% fit-content large"
    huge "/huge" modal Huge detents="1e70"
component App
  view
    column
      outlet
component Home
  view
    text "Home"
component Sheet
  view
    text "Sheet"
component Custom
  view
    text "Custom"
component Huge
  view
    text "Huge"
"#;
    let plan = contract::compile(src).unwrap();
    assert!(owner_policy(&plan).enabled);
    let fixed = contract::compile(&src.replace("fit-content ", "")).unwrap();
    assert!(!owner_policy(&fixed).enabled);
    let specs = route_detent_specs(&plan);
    assert_eq!(specs.len(), 3);
    assert_eq!(specs[0], (2, vec!["medium".into(), "large".into()]));
    assert_eq!(specs[1].0, 3);
    assert_eq!(specs[1].1, ["240", "60%", "fit-content", "large"]);
    assert_eq!(specs[2], (4, vec!["1e70".into()]));
    let session_hooks = |route_detents| {
        let hooks = super::super::SwiftHooks {
            window_host: true,
            route_detents,
            ..Default::default()
        };
        let mut out = String::new();
        emit_session_hooks(&mut out, &hooks);
        out
    };
    let out = session_hooks(specs);
    assert!(
        out.contains("case 2: return [.medium(), .large()]"),
        "{out}"
    );
    assert!(
        out.contains("exact.route.3.pt.0")
            && out.contains("CGFloat(2.4e2)")
            && out.contains("exact.route.3.pct.1")
            && out.contains("exact.route.3.fit.2")
            && out.contains("fittedRouteDetent(self, visit, ")
            && out.contains(".large()")
            && out.contains("CGFloat(1e70)"),
        "{out}"
    );
    // Zero-cost inline stub when no route declares valid detents (P9).
    for empty_specs in [vec![], vec![(9, vec!["bogus".into()])]] {
        let plain = session_hooks(empty_specs);
        assert!(
            plain.contains("@inline(__always) func declaredRouteDetents"),
            "{plain}"
        );
    }

    // Provably comparable detent lists sort into ascending UIKit order while preserving the first
    // declared detent via routeInitialDetent; incomparable cross-kind pairs keep relative order
    // while still placing large last (P9/P18).
    let descending = vec![
        (1, vec!["large".into(), "medium".into()]),
        (2, vec!["80%".into(), "40%".into()]),
        (3, vec!["500".into(), "240".into()]),
        (4, vec!["large".into(), "fit-content".into()]),
        (5, vec!["large".into(), "medium".into(), "240".into()]),
        (6, vec!["240".into(), "large".into(), "medium".into()]),
        (7, vec!["medium".into(), "large".into()]),
        (8, vec!["medium".into(), "600".into()]),
        (9, vec!["20%".into(), "500".into()]),
        (10, vec!["240".into(), "fit-content".into()]),
    ];
    let sorted_out = session_hooks(descending.clone());
    assert!(
        sorted_out.contains("case 1: return [.medium(), .large()]"),
        "{sorted_out}"
    );
    let pct_line = sorted_out
        .lines()
        .find(|l| l.contains("case 2:"))
        .expect("route 2 detents");
    assert!(
        pct_line.find("exact.route.2.pct.1").unwrap()
            < pct_line.find("exact.route.2.pct.0").unwrap(),
        "{pct_line}"
    );
    let pt_line = sorted_out
        .lines()
        .find(|l| l.contains("case 3:"))
        .expect("route 3 detents");
    assert!(
        pt_line.find("exact.route.3.pt.1").unwrap() < pt_line.find("exact.route.3.pt.0").unwrap(),
        "{pt_line}"
    );
    let fit_line = sorted_out
        .lines()
        .find(|l| l.contains("case 4:"))
        .expect("route 4 detents");
    assert!(
        fit_line.find("exact.route.4.fit.1").unwrap() < fit_line.find(".large()").unwrap(),
        "{fit_line}"
    );
    let tri_line = sorted_out
        .lines()
        .find(|l| l.contains("case 5:"))
        .expect("route 5 detents");
    assert!(
        tri_line.find(".medium()").unwrap() < tri_line.find("exact.route.5.pt.2").unwrap()
            && tri_line.find("exact.route.5.pt.2").unwrap() < tri_line.find(".large()").unwrap(),
        "{tri_line}"
    );
    let med_pt = sorted_out
        .lines()
        .find(|l| l.contains("case 8:"))
        .expect("route 8 detents");
    assert!(
        med_pt.find(".medium()").unwrap() < med_pt.find("exact.route.8.pt.1").unwrap(),
        "incomparable medium,600 must keep authored order: {med_pt}"
    );
    let pct_pt = sorted_out
        .lines()
        .find(|l| l.contains("case 9:"))
        .expect("route 9 detents");
    assert!(
        pct_pt.find("exact.route.9.pct.0").unwrap() < pct_pt.find("exact.route.9.pt.1").unwrap(),
        "incomparable 20%,500 must keep authored order: {pct_pt}"
    );
    let pt_fit = sorted_out
        .lines()
        .find(|l| l.contains("case 10:"))
        .expect("route 10 detents");
    assert!(
        pt_fit.find("exact.route.10.pt.0").unwrap() < pt_fit.find("exact.route.10.fit.1").unwrap(),
        "incomparable 240,fit-content must keep authored order: {pt_fit}"
    );

    let mut init_out = String::new();
    emit_initial_detent_hook(&mut init_out, true, &descending);
    assert!(
        init_out.contains("case 1: return .large")
            && init_out.contains("case 2: return .init(\"exact.route.2.pct.0\")")
            && init_out.contains("case 3: return .init(\"exact.route.3.pt.0\")")
            && init_out.contains("case 4: return .large")
            && init_out.contains("case 5: return .large"),
        "{init_out}"
    );
    // Routes whose first declared detent stayed at index 0 omit initial selection overrides.
    for untouched in ["case 6:", "case 7:", "case 8:", "case 9:", "case 10:"] {
        assert!(!init_out.contains(untouched), "{untouched} in {init_out}");
    }

    // P9: when all routes are already ascending, emit_initial_detent_hook emits nothing.
    let mut ascending_only = String::new();
    emit_initial_detent_hook(
        &mut ascending_only,
        true,
        &[(7, vec!["medium".into(), "large".into()])],
    );
    assert!(ascending_only.is_empty(), "{ascending_only}");

    // End-to-end SwiftHooks::configure_window_hosts + emit wires both sorted detents and
    // routeInitialDetent (including `100%,240` preserving its custom percentage identifier).
    let desc_src = r#"
routes nav
  home "/" Home
    full "/full" modal Full detents="large,medium"
    pct "/pct" modal Pct detents="100%,240"
component App
  view
    column
      outlet
component Home
  view
    text "Home"
component Full
  view
    text "Full"
component Pct
  view
    text "Pct"
"#;
    let desc_plan = contract::compile(desc_src).unwrap();
    let navigation = false;
    let mut no_nav = super::super::SwiftHooks::default();
    no_nav.configure_window_hosts(&desc_plan, navigation, false, false, false, false);
    let mut omitted = String::new();
    no_nav.emit(&mut omitted);
    assert!(
        !omitted.contains("exact.route.3.pt.1") && !omitted.contains("func routeInitialDetent("),
        "builds without navigation must omit detent hooks:\n{omitted}"
    );
    let navigation = true;
    let mut hooks = super::super::SwiftHooks::default();
    hooks.configure_window_hosts(&desc_plan, navigation, false, false, false, false);
    let mut emitted = String::new();
    hooks.emit(&mut emitted);
    assert!(
        emitted.contains("case 2: return [.medium(), .large()]")
            && emitted.contains("case 2: return .large")
            && emitted
                .contains("case 3: return [.custom(identifier: .init(\"exact.route.3.pt.1\"))")
            && emitted.contains("case 3: return .init(\"exact.route.3.pct.0\")"),
        "full SwiftHooks emit must wire both sorted detents and routeInitialDetent:\n{emitted}"
    );
}

#[test]
fn split_routes_select_fold_geometry_and_link_only_the_selected_window_hosts() {
    let split_plan = contract::compile(
        "routes nav\n  inbox \"/\" split Inbox width=240 minWidth=600 empty=Empty\n    item \"/item/:id: uint\" Item\n  notfound NotFound\ncomponent App\n  view\n    main\n      outlet\ncomponent Inbox\n  view\n    text \"Inbox\"\ncomponent Empty\n  view\n    text \"Empty\"\ncomponent Item\n  props\n    id: number\n  view\n    text `${id}`\ncomponent NotFound\n  props\n    url: string\n  view\n    text url\n",
    )
    .unwrap();
    assert!(crate::selection::fold_env(&split_plan));
    for (navigation, development) in [(false, true), (true, false), (true, true)] {
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(&split_plan, navigation, false, false, development, false);
        let mut sources = Vec::new();
        hooks.attach_window_sources(&mut sources);
        let linked = |name: &str| sources.iter().any(|path| path.ends_with(name));
        assert_eq!(linked("SplitHost.swift"), navigation);
        assert_eq!(linked("WindowSplitChecks.swift"), navigation && development);
        let mut swift = String::new();
        hooks.emit(&mut swift);
        assert_eq!(swift.contains("ensureSplitHost()"), navigation);
        assert_eq!(swift.matches("func syncSplitColumns(").count(), 1);
    }
}

#[test]
fn notes_acceptance_links_one_pattern_reader_for_fixture_revisions() {
    let root = crate::root();
    let reader = root.join("apple/border/BorderPatterns.swift");
    for (notes, selected, expected) in [(false, false, 0), (true, false, 1), (true, true, 1)] {
        let mut sources = Vec::new();
        if selected {
            sources.push(reader.clone());
        }
        super::super::SwiftHooks {
            notes_acceptance: notes,
            ..Default::default()
        }
        .attach_window_sources(&mut sources);
        assert_eq!(sources.iter().filter(|p| **p == reader).count(), expected);
    }
}

#[test]
fn development_templates_link_the_native_effects_a_stamped_plan_can_use() {
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let selectable =
        contract::compile("component App:\n  view:\n    text \"Entry\" user-select=\"text\"\n")
            .unwrap();
    let grouped = contract::compile(
        "component App:\n  view:\n    column user-select=\"text\":\n      text \"One\"\n      text \"Two\"\n",
    )
    .unwrap();
    let painted = contract::compile(r#"component App:
  view:
    column border-top-style="dashed" rotate="45deg" background-image="linear-gradient(to top, #000000 0%, #ffffff 100%)" box-shadow="0px 2px 3px #000000":
      text "Entry"
"#).unwrap();
    let files = [
        "SelectableParagraph.swift",
        "ParagraphLinks.swift",
        "TextSelection.swift",
        "TextSelectionLayout.swift",
        "NativeGradient.swift",
        "UIKitGradient.swift",
        "BorderPatterns.swift",
        "BoxShadowHost.swift",
        "TransformHost.swift",
        "TransitionTiming.swift",
        "AccentPaint.swift",
    ];
    let readers = |plan: &exact_plan::Plan, canvas, resident, dynamic_core| {
        let mut sources = Vec::new();
        let mut hooks = super::super::SwiftHooks {
            uses_transform: crate::selection::uses_box_transforms(plan),
            ..Default::default()
        };
        attach_effect_hosts(
            &mut hooks,
            plan,
            canvas,
            resident || dynamic_core,
            &mut sources,
        );
        files
            .into_iter()
            .filter(|file| sources.iter().any(|p| p.ends_with(file)))
            .collect::<Vec<_>>()
    };
    for (edge, expected) in [
        (r#"border-style="solid""#, false),
        (r#"border-left-style="inset""#, false),
        (r#"border-top-style="dashed""#, true),
        (r#"border-right-style="dotted""#, true),
        (r#"border-bottom-style=(on ? "dashed" : "none")"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    view {edge}\n"
        ))
        .unwrap();
        assert_eq!(
            readers(&plan, false, false, false).contains(&"BorderPatterns.swift"),
            expected,
            "{edge}"
        );
    }
    assert!(readers(&plain, false, false, false).is_empty());
    let linked = contract::compile(
        r#"component App:
  state on = true
  view:
    text "Read" markup="markdown" user-select="text" data-markdown-links=(on ? "true" : "false")
"#,
    )
    .unwrap();
    assert_eq!(readers(&selectable, false, false, false), files[..1]);
    assert_eq!(readers(&linked, false, false, false), files[..2]);
    assert_eq!(readers(&grouped, false, false, false), files[2..4]);
    assert!(readers(&grouped, true, false, false).is_empty());
    assert_eq!(readers(&painted, false, false, false), files[4..10]);
    // A role drawn in the accent links the reader. The same pair as a literal links nothing.
    for (colour, expected) in [
        (r##"background-color="AccentColor""##, true),
        (r##"border="2px solid AccentColor""##, true),
        (
            r##"background-color=(on ? "AccentColor" : "#ffffff")"##,
            true,
        ),
        (
            r##"background-color="light-dark(#0088ff, #0091ff)""##,
            false,
        ),
        (r##"border="2px solid #0088ff""##, false),
        (r##"background-color="Canvas""##, false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    column:\n      dialog id=\"sheet\":\n        text \"Details\"\n      view {colour}\n"
        ))
        .unwrap();
        assert_eq!(
            readers(&plan, false, false, false).contains(&"AccentPaint.swift"),
            expected,
            "{colour}"
        );
        assert!(!readers(&plan, true, false, false).contains(&"AccentPaint.swift"));
        let plain = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    view {colour}\n"
        ))
        .unwrap();
        assert!(!readers(&plain, false, false, false).contains(&"AccentPaint.swift"));
        assert!(!crate::selection::native_hints(&plain), "{colour}");
        if expected {
            assert!(crate::selection::native_hints(&plan), "{colour}");
        }
    }
    assert_eq!(readers(&plain, false, true, false), files);
    assert_eq!(readers(&plain, false, false, true), files);
    let inset = contract::compile(
        "component App:\n  view:\n    list listStyle=\"inset-grouped\":\n      section:\n        text \"Entry\"\n",
    )
    .unwrap();
    assert!(!readers(&inset, false, false, false).contains(&"BorderPatterns.swift"));
    let mixed = contract::compile(
        r##"component App:
  view:
    column:
      canvas surface=world() width=100 height=40
      view width=100 height=1 border-top="1px dashed #112233"
"##,
    )
    .unwrap();
    assert!(crate::selection::style_refusals_for_product(&mixed, false, true).is_empty());
    assert_eq!(
        readers(&mixed, true, false, false),
        ["BorderPatterns.swift"]
    );
    assert_eq!(readers(&plain, true, true, false), ["BorderPatterns.swift"]);
    assert_eq!(readers(&plain, true, false, true), ["BorderPatterns.swift"]);
    assert!(readers(&plain, true, false, false).is_empty());
    assert!(readers(&selectable, true, false, false).is_empty());
}

#[test]
fn a_clear_navigation_bar_tracks_the_scroll_even_without_inset_reads() {
    let source = include_str!("../../tests/navigation/window_padding.contract").replace(
        r#"padding-top="max(140px, env(safe-area-inset-top))" padding-bottom="max(90px, env(safe-area-inset-bottom))""#,
        "padding=0",
    );
    let named = r#" navigationScroll="places""#;
    for (text, expected) in [
        (source.clone(), true),
        (source.replace("transparent", "auto"), false),
        (source.replace("transparent", "none"), false),
        (source.replace(named, ""), false),
        // The scroll and the clear bar must belong to the same route.
        (
            source
                .replace("auto", "transparent")
                .replacen("transparent", "auto", 1),
            false,
        ),
        (
            source.replace(
                r#"navigationBar="transparent""#,
                r#"navigationBar=(e.name == "home" ? "transparent" : "auto")"#,
            ),
            true,
        ),
    ] {
        let plan = contract::compile(&text).unwrap();
        let fixed = owner_policy(&plan);
        let loaded = exact_apple_session::inset_readers::inset_readers(&plan);
        assert!(!fixed.insets.padding && !loaded.padding && !loaded.regions && !fixed.chain);
        assert_eq!(fixed.enabled, expected, "{text}");
        assert_eq!(fixed.insets.scroll_credit, expected, "{text}");
        assert_eq!(loaded.controller, expected, "{text}");
        assert_eq!(loaded.scroll_credit, expected, "{text}");
    }
}

#[test]
fn signed_margins_and_clear_bars_preserve_clearance_for_scroll_consumers() {
    let source = r#"routes nav:
  home "/"
component App:
  state cards = [1, 2]
  view:
    main navigationBack="back" viewport-fit="cover":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="transparent" navigationScroll="places":
          header:
            h1 "Places"
          list id="places" virtualized=true estimated-item-height=40 height=200 padding=0:
            for card in cards key=card:
              box reorderFor="places" height=40
"#;
    for (mode, property, needed) in [
        ("transparent", "padding=0", true),
        ("auto", "padding=0", false),
        ("auto", r#"-exact-scroll-content-inset="-14px""#, true),
        (
            "auto",
            r#"-exact-scroll-vertical-indicator-insets="-14px""#,
            false,
        ),
    ] {
        let source = source
            .replace("transparent", mode)
            .replace("padding=0", property);
        let plan = contract::compile(&source).unwrap();
        let owner = owner_policy(&plan);
        assert!(!owner.insets.padding);
        for (gestures, snap, reveal) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            let mut out = String::new();
            super::super::SwiftHooks {
                owner: OwnerPolicy {
                    element_scroll: reveal,
                    ..owner
                },
                gestures,
                snap,
                scroll: true,
                viewport: true,
                ..Default::default()
            }
            .emit(&mut out);
            assert_eq!(out.contains("scrollInsets.applied["), needed, "{property}");
        }
    }
}

#[test]
fn uikit_list_reveal_selects_the_window_and_acknowledged_scroll_together() {
    let source = r#"component App
  state count = 0
  action load
    count = 200
    scrollIntoView("feed", 199, block="end")
  view
    column
      button "Load" press=load
      list id="feed" listStyle="none" virtualized=true estimated-item-height=36 width=320 height=180
        for i in range(count) key=i
          text `Item ${i}` height=36
"#;
    let plain = source.replace("    scrollIntoView(\"feed\", 199, block=\"end\")\n", "");
    for (src, window, reveal) in [
        (source, true, true),
        (plain.as_str(), true, false),
        (
            include_str!("../../../../apps/hello/app.contract"),
            false,
            false,
        ),
    ] {
        let plan = contract::compile(src).unwrap();
        let product = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        let mask: u32 = product
            .split_once("property_mask: ")
            .unwrap()
            .1
            .split(',')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(mask & exact_core_plan::WINDOWS != 0, window);
        assert_eq!(mask & exact_core_plan::HOST_COMMANDS != 0, reveal);
        let mut sources = Vec::new();
        let mut header = String::new();
        let mut registry = String::new();
        let inputs = crate::build::CapturedInputs::for_plan(&plan, false, window, false, false);
        crate::build::sharing::emit(
            inputs,
            crate::build::sharing::Commands {
                reveal: owner_policy(&plan).element_scroll,
                ..Default::default()
            },
            &mut sources,
            &mut header,
            &mut registry,
        );
        for name in ["FieldCommands.swift", "Reveal.swift"] {
            assert_eq!(sources.iter().any(|path| path.ends_with(name)), reveal);
        }
        for entry in ["take_host_commands", "acknowledge_host_commands"] {
            assert_eq!(
                registry.contains(&format!("exact_clock_shown_{entry}")),
                reveal
            );
        }
    }
}

#[test]
fn a_strip_shares_the_padding_reader_selection() {
    use super::super::SwiftHooks;

    let source = include_str!("../../tests/navigation/window_padding.contract");
    let owner = owner_policy(&contract::compile(source).unwrap());
    for (scroll, viewport, padding) in [
        (true, true, true),
        (true, true, false),
        (false, true, true),
        (true, false, true),
    ] {
        let mut out = String::new();
        SwiftHooks {
            owner: OwnerPolicy {
                insets: selection::inset_readers::InsetReaders {
                    padding,
                    ..owner.insets
                },
                ..owner
            },
            scroll,
            viewport,
            ..Default::default()
        }
        .emit(&mut out);
        for name in ["stripBacking", "stripClipWidth"] {
            assert_eq!(out.contains(name), scroll && viewport && padding, "{name}");
        }
    }
}

#[test]
fn editor_padding_queries_its_own_edge_without_a_page_scroll() {
    use super::super::SwiftHooks;

    for (padding, reads) in [
        ("12px", false),
        ("calc(12px + var(--exact-safe-area-inset-bottom))", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    textarea aria-label="Note" padding-bottom="{padding}"
"#
        ))
        .unwrap();
        let mut links = String::new();
        SwiftHooks {
            owner: owner_policy(&plan),
            field: true,
            textarea: true,
            padded_fields: true,
            native_hints: true,
            window_host: true,
            ..Default::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func creditTextPadding("), reads);
        assert_eq!(links.contains("exact_session_scroll_clearance("), reads);
        assert!(!links.contains("func stripBacking("));
    }
}

#[test]
fn document_region_padding_selects_scroll_clearance_without_owner_regions() {
    use super::super::SwiftHooks;

    let plan = contract::compile(
        r#"component App
  view
    scroll width="100%" height="100%" padding-left="env(-exact-layout-margins-inset-left)" padding-right="env(-exact-layout-margins-inset-right)"
      column height=900
"#,
    )
    .unwrap();
    assert!(crate::selection::fold_env(&plan));
    let mut links = String::new();
    SwiftHooks {
        owner: owner_policy(&plan),
        viewport: true,
        fold_env: true,
        window_host: true,
        scroll: true,
        ..Default::default()
    }
    .emit(&mut links);
    assert!(links.contains("func usesScrollPadding("));
    assert!(links.contains("exact_session_scroll_clearance("));
    assert!(links.contains("func usesDocumentRegions("));
    assert!(!links.contains("func usesOwnerRegions("));
    assert!(!links.contains("exact_session_next_view_geometry("));
}

#[test]
fn document_regions_follow_readers_even_without_a_mounted_controller() {
    for (padding, expected) in [
        ("var(--exact-safe-area-inset-top)", false),
        ("env(safe-area-inset-top)", false),
        ("var(--exact-layout-margins-inset-top)", true),
        ("max(12px, env(-exact-readable-content-inset-top))", true),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    main padding-top=\"{padding}\"\n      text \"Body\"\n"
        ))
        .unwrap();
        let mut links = String::new();
        super::super::SwiftHooks {
            owner: owner_policy(&plan),
            viewport: true,
            fold_env: true,
            ..Default::default()
        }
        .emit(&mut links);
        assert_eq!(
            links.contains("func usesDocumentRegions("),
            expected,
            "{padding}"
        );
        assert!(!links.contains("func usesOwnerRegions("));
    }
}

#[test]
fn routed_sheet_sizing_selects_only_the_declared_presentations() {
    let source = r#"
routes nav:
  home "/":
    edit "/edit" modal sizing="form" detents="large"
    detail "/detail" modal sizing="page"
    other "/other" modal
component App:
  view:
    main:
      text "Home"
"#;
    let render = |source: &str, navigation| {
        let plan = contract::compile(source).unwrap();
        let decoded = exact_plan::Plan::decode(&plan.encode()).unwrap();
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(&decoded, navigation, false, false, false, false);
        let mut emitted = String::new();
        hooks.emit(&mut emitted);
        emitted
    };
    let emitted = render(source, true);
    assert!(emitted.contains("case 2: nav.modalPresentationStyle = .formSheet"));
    assert!(emitted.contains("case 3: nav.modalPresentationStyle = .pageSheet"));
    assert!(!emitted.contains("nav.preferredContentSize"));
    assert!(!emitted.contains("func updateFormSheetHeights("));
    let sized = render(
        &source.replace(r#"sizing="form""#, r#"sizing="form" width=640.5"#),
        true,
    );
    assert!(sized.contains("func updateFormSheetHeights("));
    assert!(sized
        .contains("nav.preferredContentSize = CGSize(width: 640.5, height: view.bounds.height)"));
    assert!(emitted.contains("case 2: return [.large()]"));
    assert!(!render(source, false).contains("func configureRouteSheet("));
    let automatic = source
        .replace(r#" sizing="form""#, "")
        .replace(r#" sizing="page""#, "");
    assert!(!render(&automatic, true).contains("func configureRouteSheet("));
    for invalid in [
        source.replace("form", "large"),
        source.replace("modal sizing", "fullscreen sizing"),
        source.replace("modal sizing", "sizing"),
        source.replace(r#""form""#, "true"),
    ] {
        assert_eq!(contract::compile(&invalid).unwrap_err().id, "route-sizing");
    }
}

#[test]
fn routed_sheet_interaction_uses_the_declared_identifier_after_sorting() {
    let source = r#"
routes nav:
  home "/":
    edit "/edit" modal detents="large 300" undimmed="300" edgeAttached=true
    other "/other" modal detents="medium,large" edgeAttached=true
component App:
  view:
    main:
      text "Home"
"#;
    let render = |source: &str, navigation| {
        let plan = contract::compile(source).unwrap();
        let decoded = exact_plan::Plan::decode(&plan.encode()).unwrap();
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(&decoded, navigation, false, false, false, false);
        let mut emitted = String::new();
        hooks.emit(&mut emitted);
        emitted
    };
    let emitted = render(source, true);
    assert!(
        emitted.contains(r#"sheet.largestUndimmedDetentIdentifier = .init("exact.route.2.pt.1")"#)
    );
    assert_eq!(
        emitted
            .matches("sheet.prefersEdgeAttachedInCompactHeight = true")
            .count(),
        2
    );
    assert_eq!(
        emitted
            .matches("sheet.largestUndimmedDetentIdentifier =")
            .count(),
        1
    );
    assert!(emitted.contains("case 2: return .large"));
    assert!(!render(source, false).contains("func routeSheetOptions("));
    let plain = source
        .replace(r#" undimmed="300""#, "")
        .replace(" edgeAttached=true", "");
    assert!(!render(&plain, true).contains("func routeSheetOptions("));
    assert!(!emitted.contains("prefersScrollingExpandsWhenScrolledToEdge"));
    assert!(!emitted.contains("widthFollowsPreferredContentSizeWhenEdgeAttached"));

    let scroll = plain.replace("modal detents", "modal scrollExpands=false detents");
    let first = render(&scroll, true);
    assert_eq!(
        first
            .matches("sheet.prefersScrollingExpandsWhenScrolledToEdge = false")
            .count(),
        2
    );
    assert!(!first.contains("func reportSheetInteraction("));
    assert!(!first.contains("widthFollowsPreferredContentSizeWhenEdgeAttached"));
    assert!(!render(&scroll, false).contains("func routeSheetOptions("));

    let attached = source.replace(
        "edgeAttached=true",
        "edgeAttached=true widthFollowsPreferredContentSize=true scrollExpands=true",
    );
    let enabled = render(&attached, true);
    assert_eq!(
        enabled
            .matches("sheet.widthFollowsPreferredContentSizeWhenEdgeAttached = true")
            .count(),
        2
    );
    assert_eq!(
        enabled
            .matches("sheet.prefersScrollingExpandsWhenScrolledToEdge = true")
            .count(),
        2
    );
    let disabled = render(
        &attached.replace("ContentSize=true", "ContentSize=false"),
        true,
    );
    assert!(disabled.contains("sheet.widthFollowsPreferredContentSizeWhenEdgeAttached = false"));
    for invalid in [
        scroll.replace("scrollExpands=false", r#"scrollExpands="false""#),
        attached.replace(
            "widthFollowsPreferredContentSize=true",
            "widthFollowsPreferredContentSize=1",
        ),
        scroll
            .replace(
                "modal scrollExpands=false",
                "fullscreen scrollExpands=false",
            )
            .replace(r#" detents="large 300""#, "")
            .replace(r#" detents="medium,large""#, ""),
        source.replace("large 300", "large"),
        source.replace("large 300", "300,300"),
        source.replace(r#"undimmed="300""#, "undimmed=300"),
        source.replace("edgeAttached=true", r#"edgeAttached="true""#),
        source.replace(r#"modal detents="large 300""#, "fullscreen"),
    ] {
        assert_eq!(
            contract::compile(&invalid).unwrap_err().id,
            "route-sheet-options"
        );
    }
}

#[test]
fn routed_sheet_selection_tracks_declaration_order_only_for_selected_products() {
    let source = r#"
routes nav:
  home "/":
    detail "/detail" modal detents="large,300"
component App:
  state stop = "300"
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationSelectedDetent=stop:
          text "Content"
"#;
    let render = |source: &str, navigation| {
        let plan = contract::compile(source).unwrap();
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(&plan, navigation, false, false, false, false);
        let mut emitted = String::new();
        hooks.emit(&mut emitted);
        emitted
    };
    let output = render(source, true);
    assert!(!output.contains("applyRouteGrabber"));
    let only_grabber = source.replace(
        "navigationSelectedDetent=stop",
        r#"navigationGrabber="visible""#,
    );
    let grabber = render(&only_grabber, true);
    assert!(grabber.contains("applyRouteGrabber(view, root, sheet, initial: true)"));
    assert!(grabber.contains("if change.grabber"));
    let both = render(
        &only_grabber.replace(
            "navigationGrabber=",
            "navigationSelectedDetent=stop navigationGrabber=",
        ),
        true,
    );
    assert!(both.contains("if change.stop, let id = requestedSheetStop("));
    assert!(!grabber.contains("sheet.selectedDetentIdentifier ="));
    assert!(!render(&only_grabber, false).contains("applyRouteGrabber"));
    let dialog = source
        .replace(" navigationSelectedDetent=stop", "")
        .replace(
            r#"text "Content""#,
            r#"dialog id="menu" navigationGrabber="hidden":
            text "Menu""#,
        );
    assert!(!render(&dialog, true).contains("applyRouteGrabber"));
    assert!(output.contains("func requestedSheetStop("));
    assert!(output.contains("old.detent_request != row.detent_request"));
    assert_eq!(
        contract::compile(
            &source.replace("navigationSelectedDetent=stop", "navigationDetentRequest=1")
        )
        .unwrap_err()
        .id,
        "lower-attr-value"
    );
    assert!(output.contains(r#"case 2: ids = [.large, .init("exact.route.2.pt.1")]"#));
    assert!(output.contains("sheet.animateChanges"));
    assert!(!render(source, false).contains("func requestedSheetStop("));
    assert!(
        !render(&source.replace(" navigationSelectedDetent=stop", ""), true)
            .contains("func requestedSheetStop(")
    );
    assert_eq!(
        contract::compile(&source.replace("column navigationKey=`${e.id}`", "column"))
            .unwrap_err()
            .id,
        "lower-attr-value"
    );
}

#[test]
fn loaded_insets_follow_style_bindings_without_a_native_chain() {
    let source = include_str!("../../tests/navigation/window_padding.contract")
        .replace(r#" navigationScroll="places""#, "")
        .replace(
            r#"padding-bottom="max(90px, env(safe-area-inset-bottom))""#,
            "",
        )
        .replace("Back to map", "var(--exact-safe-area-inset-top)");
    for (value, local, regions, padding) in [
        ("12px", false, false, false),
        ("env(safe-area-inset-top)", false, false, true),
        ("var(--exact-safe-area-inset-top, 100px)", true, false, true),
        ("var(--exact-layout-margins-inset-top)", true, true, true),
    ] {
        let plan =
            contract::compile(&source.replace("max(140px, env(safe-area-inset-top))", value))
                .unwrap();
        let readers = exact_apple_session::inset_readers::inset_readers(&plan);
        let fixed = owner_policy(&plan);
        assert!(!fixed.chain && readers.routed && fixed.insets.routed);
        assert_eq!(
            (readers.controller, readers.regions, readers.padding),
            (local, regions, padding),
            "{value}"
        );
        assert_eq!(
            (fixed.enabled, fixed.insets.regions, fixed.insets.padding),
            (local, regions, padding),
            "{value}"
        );
        assert_eq!(readers.scroll_credit, padding);
        assert!(!readers.dynamic_padding);
    }
    let plan = contract::compile(
        r#"component App
  state paid = false
  action toggle
    paid = !paid
  view
    scroll height=120 padding-top=(paid ? "var(--exact-safe-area-inset-top)" : "50px")
      button press=toggle
        text "Toggle"
"#,
    )
    .unwrap();
    let readers = exact_apple_session::inset_readers::inset_readers(&plan);
    assert!(readers.controller && readers.dynamic_padding && !readers.routed);
}

#[test]
fn a_routed_account_does_not_export_navigation_or_read_an_ordinary_session() {
    use super::super::SwiftHooks;

    for account_view in [true, false] {
        let hooks = SwiftHooks {
            window_host: true,
            account_view,
            ..Default::default()
        };
        let mut sources = Vec::new();
        hooks.attach_window_sources(&mut sources);
        let mut code = String::new();
        emit_session_hooks(&mut code, &hooks);
        assert!(sources
            .iter()
            .any(|file| file.ends_with("Navigation.swift")));
        assert_eq!(
            sources
                .iter()
                .any(|file| file.ends_with("WindowHost.swift")),
            !account_view
        );
        assert_eq!(code.contains("ensureWindowHost()"), !account_view);
    }
}
