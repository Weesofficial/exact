use super::SwiftHooks;

#[test]
fn a_text_seed_links_the_gesture_readers_each_host_can_use_later() {
    use crate::build::{
        core_product::{Own, Selected},
        prebuilt::Recipe,
        swift_link, BuildAction, ResidentKind,
    };
    let app = crate::root().join("apple/development");
    let plan = contract::compile(include_str!("../../../development/app.contract")).unwrap();
    let pack = Recipe::LIVE;
    let core = Recipe::new(ResidentKind::Core);
    let calls = Recipe::new(ResidentKind::Calls);
    let canvas = Recipe::new(ResidentKind::Canvas);
    let canvas_calls = Recipe::new(ResidentKind::CanvasCalls);
    for (action, resident, pan, bridge) in [
        (BuildAction::LinkOwn(Own::DynamicCore), None, true, true),
        (BuildAction::Compile, Some(&pack), true, true),
        (BuildAction::Compile, Some(&core), true, false),
        (BuildAction::Compile, Some(&calls), true, false),
        (BuildAction::Compile, Some(&canvas), false, false),
        (BuildAction::Compile, Some(&canvas_calls), false, false),
        (
            BuildAction::ModuleHost(std::path::Path::new("kit")),
            None,
            false,
            false,
        ),
        (BuildAction::LinkOwn(Own::Core), None, false, false),
    ] {
        let own = Selected::of(&action);
        let mut sources = Vec::new();
        let mut hooks = swift_link::select_opt_in_hosts(
            &plan,
            &app,
            resident.is_some_and(|r| r.kind.draws()),
            resident.is_some(),
            own.is_dynamic_core(),
            &mut sources,
            &own,
        )
        .unwrap();
        hooks.appearance = true;
        let canvas = resident.is_some_and(|r| r.kind.draws());
        hooks.owner = crate::build::swift_hooks::owner_policy(&plan);
        hooks
            .owner
            .select_geometry(&plan, resident.is_some(), own.is_dynamic_core(), canvas);
        hooks.select_gestures(&plan, &own, resident);
        hooks.attach_optional_bridges(
            &app,
            false,
            &plan,
            resident.is_some() || own.is_dynamic_core(),
            &mut String::new(),
            &mut sources,
        );
        for (reader, expected) in [
            ("LayoutPan.swift", pan),
            ("AxisLayoutPan.swift", pan),
            ("PanSelection.swift", pan),
            ("GestureBridge.swift", bridge),
            ("AppleReorder.swift", bridge),
        ] {
            assert_eq!(
                sources.iter().any(|path| path.ends_with(reader)),
                expected,
                "{reader}"
            );
        }
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(links.contains("return LayoutPan"), pan);
        assert_eq!(links.contains("ExactGestureBridge.sync("), bridge);
        assert_eq!(links.contains("func hasReorderGrips("), bridge);
        assert_eq!(links.contains("func dispatchGestureCommit("), bridge);
        assert_eq!(hooks.gesture_commits, bridge);
    }
}

#[test]
fn new_paint_inherits_a_transform_only_in_products_with_both_layers() {
    for (transform, gestures, motion) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        for appearance in [false, true] {
            let mut links = String::new();
            SwiftHooks {
                appearance,
                transform,
                gestures,
                motion,
                ..SwiftHooks::default()
            }
            .emit(&mut links);
            assert_eq!(
                links.contains("func presentsTransforms("),
                appearance && (transform || gestures || motion)
            );
        }
    }
}

#[test]
fn a_gesture_releases_the_box_presenter_only_when_linked() {
    for transform in [false, true] {
        let mut links = String::new();
        SwiftHooks {
            gestures: true,
            transform,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        let face = links.split_once("func gestureFace(").unwrap().1;
        let (before, _) = face.split_once("ExactGestureBridge.sync(").unwrap();
        assert_eq!(
            before.contains("TransformHost.attached(to: self)?.release(id)"),
            transform
        );
    }
}

#[test]
fn outer_shadows_follow_opacity_with_or_without_motion() {
    for (motion, box_shadow) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut links = String::new();
        SwiftHooks {
            motion,
            box_shadow,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func outerShadowLayers("), box_shadow);
    }
}

#[test]
fn gesture_samples_and_motion_channels_link_only_together() {
    for (gestures, motion) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut links = String::new();
        SwiftHooks {
            gestures,
            motion,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func gestureMotionPose("), motion);
        assert_eq!(links.contains("func gestureMotionTarget("), motion);
        assert_eq!(links.contains("func gestureMotionVisual("), gestures);
        assert_eq!(
            links.contains("GestureSessionHost.sample("),
            gestures && motion
        );
        assert_eq!(links.contains(".gestureVisual("), gestures && motion);
    }
}

#[test]
fn box_shadow_transform_hook_is_emitted_only_when_selected() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(!plain.contains("syncBoxShadowTransformHook"));
    assert!(!plain.contains("BoxShadow"));

    let mut wired = String::new();
    SwiftHooks {
        box_shadow: true,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert!(wired.contains(
        "@MainActor @inline(__always) func syncBoxShadowTransformHook(_ view: SessionView, _ id: UInt32, _ transform: CATransform3D) { view.syncBoxShadowTransform(id, transform) }"
    ));
    assert!(!wired.contains("syncGestureShadow"));
    for box_shadow in [false, true] {
        let mut links = String::new();
        SwiftHooks {
            gestures: true,
            box_shadow,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        let (_, sample) = links.split_once("func syncGestureShadow(").unwrap();
        assert_eq!(
            sample.contains("sessionView?.syncBoxShadowTransform(id, transform)"),
            box_shadow
        );
    }
}

#[test]
fn only_gesture_products_with_commit_handlers_dispatch_to_native_input() {
    for gestures in [false, true] {
        for gesture_commits in [false, true] {
            let mut links = String::new();
            SwiftHooks {
                gestures,
                gesture_commits,
                ..Default::default()
            }
            .emit(&mut links);
            let dispatch = gestures && gesture_commits;
            assert_eq!(links.contains("var gestureCommit:"), gestures);
            assert_eq!(links.contains("func dispatchGestureCommit("), dispatch);
            assert_eq!(
                links.matches("self?.dispatchGestureCommit(").count(),
                usize::from(dispatch)
            );
        }
    }
}

#[test]
fn only_reorder_and_reloadable_gestures_link_the_grip_host() {
    for (view, gesture, reorder) in [
        ("view", false, false),
        (r#"view gesture="long-press""#, true, false),
        (r#"view heightDragFor="sheet""#, true, false),
        (r#"view reorderFor="cards""#, true, true),
        (
            r#"list id="cards" virtualized=true height=200 reorderdrop=moved:
      for card in cards key=card:
        text card"#,
            true,
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state cards = ["a", "b"]
  state last = ""
  action moved(item: string, before: string?):
    last = item
  view:
    {view}
"#
        ))
        .unwrap();
        for reloadable in [false, true] {
            let mut hooks = SwiftHooks {
                gestures: super::super::needs_gesture_bridge(&plan),
                ..Default::default()
            };
            let mut sources = Vec::new();
            hooks.attach_optional_bridges(
                &crate::root(),
                false,
                &plan,
                reloadable,
                &mut String::new(),
                &mut sources,
            );
            let linked = |file: &str| sources.iter().any(|path| path.ends_with(file));
            assert_eq!(linked("GestureBridge.swift"), gesture);
            let grips = gesture && (reloadable || reorder);
            assert_eq!(linked("GestureEvents.swift"), gesture);
            assert_eq!(linked("AppleReorder.swift"), grips);
            assert_eq!(linked("ReorderGesture.swift"), grips);
            assert_eq!(linked("NoReorder.swift"), gesture && !grips);
        }
    }
}

#[test]
fn reorder_looks_up_the_owning_modal_only_with_navigation() {
    for (window_host, root) in [(false, "self"), (true, "modals.reorderView(layer) ?? self")] {
        let mut links = String::new();
        SwiftHooks {
            gestures: true,
            window_host,
            ..Default::default()
        }
        .emit(&mut links);
        assert!(links.contains(&format!(
            "func reorderView(_ layer: CALayer?) -> UIView {{ {root} }}"
        )));
    }
}

#[test]
fn grouped_paint_changes_only_the_selected_reorder_and_sheet_hooks() {
    for (opacity, grouped) in [
        ("", false),
        ("-exact-press-opacity=0.5", false),
        ("opacity=0.5", true),
        ("opacity=(busy ? 0.6 : 1)", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App
  state busy = false
  action toggle
    busy = !busy
  view
    button press=toggle background-color="blue" {opacity}
      text "Add to cart"
"#
        ))
        .unwrap();
        let hooks = SwiftHooks {
            appearance: true,
            gestures: true,
            window_host: true,
            modal_sheets: true,
            route_detents: vec![(1, vec!["fit-content".into()])],
            group_opacity: crate::selection::group_opacity(&plan),
            ..Default::default()
        };
        let mut links = String::new();
        hooks.emit(&mut links);
        let paint = if grouped {
            "independentPaint(id)"
        } else {
            "layers[id]"
        };
        assert!(
            links.contains(&format!(
                "func reorderPaintLayer(_ id: UInt32) -> CALayer? {{ {paint} }}"
            )),
            "{opacity}"
        );
        assert!(
            links.contains(&format!(
                "applyFitSheetGround(content, frame, host.{paint} ?? host.views[id]?.layer"
            )),
            "{opacity}"
        );
    }
}

#[test]
fn keyframe_shadows_link_only_for_motion_with_outer_shadows() {
    use crate::build::{core_product::Selected, swift_link::select_opt_in_hosts, BuildAction};
    let outer = r#"box-shadow="0 4px 12px #000000""#;
    let inset = r#"box-shadow="inset 0 4px 12px #000000""#;
    let conditional = r#"box-shadow=(on ? "none" : "0 4px 12px #000000")"#;
    let sunken = "class=(on ? Sunken : Flat)";
    let raised = "class=(on ? Raised : Flat)";
    let motion = r#"animation="away 1s linear infinite""#;
    let optional = "class=(on ? Still : Flat)";
    let exit = r#"-exact-exit-animation="away 1s linear""#;
    for (shadow, animation, reloadable, expected) in [
        ("", motion, false, false),
        (outer, "", false, false),
        (inset, motion, false, false),
        (outer, motion, false, true),
        (conditional, motion, false, true),
        (sunken, motion, false, false),
        (raised, motion, false, true),
        (outer, exit, false, false),
        (outer, optional, false, false),
        (
            "box-shadow=\"0 4px 12px #000000\":\n      column width=8 height=8",
            motion,
            false,
            false,
        ),
        ("", "", true, true),
    ] {
        let plan = contract::compile(&format!(
            r#"keyframes away:
  0%, 100% translate="140px 0"
style Sunken:
  box-shadow="inset 0 4px 12px #000000"
style Raised:
  box-shadow="0 4px 12px #000000"
style Still:
  animation="none"
style Flat:
  opacity=1
component App:
  state on = false
  view:
    column width=80 height=80 {shadow} {animation}
"#
        ))
        .unwrap();
        let mut sources = Vec::new();
        select_opt_in_hosts(
            &plan,
            &crate::root().join("apps/hello"),
            false,
            false,
            reloadable,
            &mut sources,
            &Selected::of(&BuildAction::Link),
        )
        .unwrap();
        assert_eq!(
            sources.iter().any(|s| s.ends_with("ShadowKeyframes.swift")),
            expected,
            "{shadow} {animation} reloadable={reloadable}"
        );
    }
}

#[test]
fn only_position_readers_project_the_lift() {
    use crate::build::{
        core_product::{Own, Selected},
        BuildAction,
    };
    let own = Selected::of(&BuildAction::LinkOwn(Own::Core));
    let check = |plan: &exact_plan::Plan, reads: bool| {
        let mut hooks = SwiftHooks::default();
        hooks.select_gestures(plan, &own, None);
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(links.contains("touch.location(in: target)"), reads);
        assert!(links.contains("func tapPositions("));
    };
    let photos = include_str!("../../../../contract/tests/fixtures/tap-positions.contract");
    check(&contract::compile(photos).unwrap(), true);
    for (handler, reads) in [("zoom(1)", false), ("zoom", true)] {
        let action = if reads { "e: TapEvent" } else { "n: number" };
        let value = if reads { "e.offsetX" } else { "n" };
        let plan = contract::compile(&format!(
            r#"component App:
  state x = 0
  action zoom({action}):
    x = {value}
  view:
    box gesture="tap(taps=2)" dblclick={handler}
"#
        ))
        .unwrap();
        check(&plan, reads);
    }
}
