//! Integration & P9 opt-in tests for Android hybrid `EXTF` (`Table::Transform`) wire tail and
//! owner-authoritative external `href` handling.

#[cfg(all(exact_native, exact_transforms, exact_hrefs))]
mod transform_href_tests {
    use exact_android::transforms::{decode_transform_tail, TRANSFORM_TAIL_MAGIC};
    use exact_android::window::AndroidApp;
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::{SafeAreaInsets, Viewport};

    fn viewport() -> Viewport {
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        }
    }

    const TRANSFORM_HREF_APP: &str = r##"
component App
  state shifted = false
  state blockLink = false
  action toggleShift
    shifted = !shifted
  action blockDocs
    blockLink = true
  view
    column width="100%" height="100%"
      column width=200 height=80 translate=(shifted ? "40px 10%" : "0px 0px") testId="moved-box"
        text "Moved"
      button press=toggleShift testId="shift-btn"
        text "Shift"
      button press=blockDocs testId="block-btn"
        text "Block"
      link href=(shifted ? "https://example.com/b" : "https://example.com/docs") pointer-events=(blockLink ? "none" : "auto") testId="ext-link"
        text "Docs"
      link href="https://example.com/blocked" pointer-events="none" testId="blocked-link"
        text "Blocked"
"##;

    const FENCED_HREF_APP: &str = r#"
routes nav
  home "/" Home
    secret "/secret" Secret window=reuse
      when signedIn else redirect login
  login "/login" Login
  notfound Login

component App
  state signedIn = true
  action signOut
    signedIn = false
    nav = reset(nav, "/login")
  provide
    signOut = signOut
  view
    main width="100%" height="100%"
      outlet

component Home
  inject
    signOut: action
  view
    column
      text "Home"
      button press=signOut testId="sign-out"
        text "Sign Out"

component Secret
  view
    column
      link href="https://example.com/secret-token" testId="secret-link"
        text "Partner"

component Login
  view
    column
      text "Login"
"#;

    fn extract_extf(delta: &[u8]) -> Option<exact_android::transforms::TransformTail> {
        let magic = TRANSFORM_TAIL_MAGIC.to_le_bytes();
        let pos = delta.windows(4).rposition(|w| w == magic)?;
        decode_transform_tail(&delta[pos..])
    }

    fn find_button(session: &Session, label: &str) -> (u32, u32) {
        for id in session.snapshot().all_reading_order() {
            if let Some(item) = session.snapshot().item(id) {
                for &child in &item.children {
                    if let Some((_, t)) = session.snapshot().row::<exact_scene::Text>(child) {
                        if t == label {
                            return (id, item.node.generation);
                        }
                    }
                }
            }
        }
        panic!("button `{label}` not found");
    }

    #[cfg(exact_android_canvas)]
    #[test]
    fn the_canvas_receives_the_signed_planar_angle_only_when_visible() {
        let plan = contract::compile("component App:\n  view:\n    column:\n      text \"Turn\" rotate=\"0 0 -1 45deg\"\n      text \"Still\" rotate=\"2turn\"\n").unwrap();
        assert!(exact_core_link::plan_uses_android_transforms(&plan));
        let mut session = Session::boot(
            &plan.encode(),
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let tail = extract_extf(session.take_delta().unwrap()).unwrap();
        assert!(tail.whole);
        assert_eq!(tail.upserts.len(), 1);
        assert_eq!(tail.upserts[0].1, [0., 0., 0., 0., 0., -45.]);
        let still =
            contract::compile("component App:\n  view:\n    text \"Still\" rotate=\"2turn\"\n")
                .unwrap();
        assert!(!exact_core_link::plan_uses_android_transforms(&still));
    }

    #[cfg(exact_android_canvas)]
    #[test]
    fn seeded_canvas_rotation_returns_the_same_leaf_to_zero() {
        let plan = contract::compile(
            r#"component App:
  state open = false
  state distance = 0
  action toggle:
    distance = open ? 0 : -2.5
    open = !open
  view:
    button press=toggle:
      text "Turn" rotate=(open ? "180deg" : "0deg")
      text "Photo" rotate=(distance * 5) translate=`${distance * 40}px 0px`
      text "Shift" translate="8px 0px" rotate=(open ? "0 0 -1 45deg" : "none")
"#,
        )
        .unwrap();
        let mut session = Session::boot(
            &plan.encode(),
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let delta =
            |s: &mut Session| extract_extf(&s.take_and_acknowledge_delta().unwrap()).unwrap();
        let initial = delta(&mut session);
        let (button, generation) = find_button(&session, "Turn");
        let children = &session.snapshot().item(button).unwrap().children;
        let (turn, photo, shift) = (children[0], children[1], children[2]);
        let shifted = |angle| (shift, [8., 0., 0., 0., 0., angle]);
        assert_eq!(initial.upserts, [shifted(0.)]);
        let mut toggle = |time| {
            let revision = session.snapshot().header.revision;
            assert!(session.press(revision, button, generation, time));
            let tail = delta(&mut session);
            assert!(!tail.whole);
            tail
        };
        let open = toggle(16);
        assert_eq!(
            open.upserts,
            [
                (turn, [0., 0., 0., 0., 0., 180.]),
                (photo, [-100., 0., 0., 0., 0., -12.5]),
                shifted(-45.)
            ]
        );
        let closed = toggle(32);
        assert_eq!(closed.removals, [turn, photo]);
        assert_eq!(closed.upserts, [shifted(0.)]);
    }

    #[test]
    fn translate_emits_extf_and_external_href_resolves_live_owner_state_without_exhr_mirror() {
        let plan = contract::compile(TRANSFORM_HREF_APP).expect("compile transform/href contract");
        assert!(exact_core_link::plan_uses_standalone_translate(&plan));
        assert!(exact_core_link::plan_uses_hrefs(&plan));
        assert!(exact_core_link::plan_uses_link_role(&plan));
        let encoded = plan.encode();

        let mut session = Session::boot(
            &encoded,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        // Take initial delta WITHOUT acknowledging yet so FlightState is InFlight.
        let d1 = session.take_delta().expect("initial whole delta").to_vec();
        // External hrefs emit zero wire tail bytes (no EXHR host mirror, P9/P12).
        assert!(
            !d1.windows(4).any(|w| w == 0x4558_4852u32.to_le_bytes()),
            "href plans must emit 0 EXHR tail bytes (owner queries live engine on press, P9/P12)"
        );

        let (ext_id, ext_gen) = find_button(&session, "Docs");
        let (blocked_id, blocked_gen) = find_button(&session, "Blocked");
        let (btn_id, btn_gen) = find_button(&session, "Shift");
        let (block_btn_id, block_btn_gen) = find_button(&session, "Block");
        let rev1 = session.snapshot().header.revision;

        assert_eq!(
            session
                .press_or_external_href(rev1, ext_id, ext_gen, 8)
                .as_deref(),
            Some("https://example.com/docs"),
            "interactive external link must return authoritative owner destination"
        );
        assert_eq!(
            session.press_or_external_href(rev1, blocked_id, blocked_gen, 9),
            None,
            "pointer-events=none external link must fail owner validation"
        );

        // Mutate the href on the owner BEFORE rev1 is acknowledged (InFlight publication!).
        // `press_or_external_href` must resolve the live destination (/b), never stale /docs.
        assert!(session.press(rev1, btn_id, btn_gen, 16));
        assert!(
            session.flight_state().is_in_flight(),
            "rev1 must remain in flight during outstanding mutation test"
        );
        assert_eq!(
            session
                .press_or_external_href(rev1, ext_id, ext_gen, 17)
                .as_deref(),
            Some("https://example.com/b"),
            "in-flight mutation must resolve live owner URL (/b), never stale snapshot (/docs)"
        );

        assert!(session.acknowledge_in_flight());
        let d2 = session.take_and_acknowledge_delta().expect("shifted delta");
        let tf_tail = extract_extf(&d2).expect("incremental EXTF transform tail");
        assert!(!tf_tail.whole);
        assert_eq!(tf_tail.upserts.len(), 1);
        let (_, vals) = tf_tail.upserts[0];
        assert!(
            (vals[0] - 40.0).abs() < 0.01,
            "expected tx=40, got {vals:?}"
        );
        assert!(
            (vals[3] - 10.0).abs() < 0.01,
            "expected ty_pct=10, got {vals:?}"
        );
        assert_eq!(vals[4], 0.0, "expected tz=0, got {vals:?}");

        // Toggling back to 0px 0px emits zero-transform reset.
        let rev2 = session.snapshot().header.revision;
        assert!(session.press(rev2, btn_id, btn_gen, 32));
        let d3 = session.take_delta().expect("reset delta").to_vec();
        let tf_reset = extract_extf(&d3).expect("incremental EXTF reset tail");
        assert!(
            tf_reset
                .upserts
                .iter()
                .any(|&(_, v)| v.iter().all(|&x| x == 0.0))
                || !tf_reset.removals.is_empty(),
            "expected zero or removal on reset, got: {tf_reset:?}"
        );

        // Mutate pointer-events="none" on an unrouted plan while d3 is still InFlight:
        // live owner state must immediately block press_or_external_href.
        let rev3 = session.snapshot().header.revision;
        assert!(session.press(rev3, block_btn_id, block_btn_gen, 40));
        assert!(session.flight_state().is_in_flight());
        assert_eq!(
            session.press_or_external_href(rev3, ext_id, ext_gen, 41),
            None,
            "in-flight pointer-events=none transition must block external href immediately"
        );
        assert!(session.acknowledge_in_flight());

        // Truncated and NaN EXTF payloads fail closed.
        assert!(decode_transform_tail(&TRANSFORM_TAIL_MAGIC.to_le_bytes()).is_none());
        let mut nan_extf = Vec::new();
        nan_extf.extend_from_slice(&TRANSFORM_TAIL_MAGIC.to_le_bytes());
        nan_extf.push(0);
        nan_extf.extend_from_slice(&0u32.to_le_bytes());
        nan_extf.extend_from_slice(&1u32.to_le_bytes());
        nan_extf.extend_from_slice(&1u32.to_le_bytes());
        for v in [f32::NAN, 0.0, 0.0, 0.0, 0.0] {
            nan_extf.extend_from_slice(&v.to_le_bytes());
        }
        assert!(decode_transform_tail(&nan_extf).is_none());
    }

    #[test]
    fn sibling_auth_fence_while_in_flight_refuses_stale_external_href_even_after_sync() {
        let plan = contract::compile(FENCED_HREF_APP).expect("compile fenced href app");
        let app = AndroidApp::from_bytes(&plan.encode()).expect("create AndroidApp");

        let mut primary = Session::new_in_app(
            &app,
            1,
            true,
            false,
            "/",
            None,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            || {},
        )
        .expect("boot primary");
        let _ = primary.take_and_acknowledge_delta().expect("primary d1");

        let mut secondary = Session::new_in_app(
            &app,
            2,
            false,
            true,
            "/secret",
            None,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
            || {},
        )
        .expect("boot secondary");
        // Keep secondary's /secret delta InFlight!
        let _ = secondary.take_delta().expect("secondary d1");
        assert!(secondary.flight_state().is_in_flight());
        let (secret_id, secret_gen) = find_button(&secondary, "Partner");
        let secret_rev = secondary.snapshot().header.revision;

        // Primary signs out, bumping ExactApp.auth_epoch from 0 -> 1.
        let (sign_out_id, sign_out_gen) = find_button(&primary, "Sign Out");
        let primary_rev = primary.snapshot().header.revision;
        assert!(primary.press(primary_rev, sign_out_id, sign_out_gen, 10));
        assert_eq!(app.auth_epoch(), 1);

        // Secondary's auth-fence waker runs `sync_auth_fence()` while the /secret delta is
        // still InFlight, so `take_delta()` is withheld and `secondary.snapshot` stays stale.
        assert!(secondary.sync_auth_fence());
        assert!(secondary.take_delta().is_none());

        // Tapping the pre-fence link from the stale revision MUST be refused even though
        // `sync_auth_fence()` already consumed the epoch bump!
        assert_eq!(
            secondary.press_or_external_href(secret_rev, secret_id, secret_gen, 20),
            None,
            "pre-fence external href must be refused after sibling auth-fence while InFlight"
        );
    }
}

#[test]
fn a_link_role_alone_needs_no_external_launcher() {
    let plan = contract::compile(
        r#"component App
  state active = true
  derive enabled = active
  derive ready = enabled
  derive address = ready ? "/home" : ""
  view
    link href=address role=(active ? "button" : "link")
      text "Details"
"#,
    )
    .unwrap();
    assert!(!exact_core_link::plan_uses_hrefs(&plan));
}

#[test]
fn plain_plan_emits_zero_transform_or_href_bytes_and_kotlin_contracts_hold() {
    let plan = contract::compile("component App\n  view\n    text \"hello\"\n")
        .expect("compile plain contract");
    assert!(!exact_core_link::plan_uses_standalone_translate(&plan));
    assert!(!exact_core_link::plan_uses_hrefs(&plan));
    assert!(!exact_core_link::plan_uses_link_role(&plan));

    // Internal-only route hrefs and gesture-owned detents translate do NOT trigger EXTF/href gating.
    let internal_href_plan = contract::compile(
        "routes nav\n  home \"/\" Home\n  detail \"/detail\" Detail\n  notfound Home\ncomponent App\n  view\n    main\n      outlet\ncomponent Home\n  view\n    link href=\"/detail\"\n      text \"Detail\"\ncomponent Detail\n  view\n    text \"Detail\"\n",
    )
    .expect("compile internal href contract");
    assert!(!exact_core_link::plan_uses_hrefs(&internal_href_plan));
    assert!(exact_core_link::plan_uses_link_role(&internal_href_plan));
    for (role, expected) in [
        (r#""link""#, true),
        (r#""button""#, false),
        (r#"(active ? "button" : "link")"#, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state active = true
  view:
    text "Details" role={role}
"#
        ))
        .unwrap();
        assert_eq!(
            exact_core_link::plan_uses_link_role(&plan),
            expected,
            "{role}"
        );
    }

    let gesture_translate_plan = contract::compile(
        "component App\n  state y = 0\n  action snap(t, v)\n    y = t\n  view\n    column width=200 height=80 gesture=\"detents(translate, -100, 0)\" detentrelease=snap translate=`0px ${y}px`\n      text \"Sheet\"\n",
    )
    .expect("compile gesture translate contract");
    assert!(!exact_core_link::plan_uses_standalone_translate(
        &gesture_translate_plan
    ));

    // A data-* value equal to "exact-gesture" paired with another data-* key (or even alongside
    // a real gesture) must NOT fool plan_uses_standalone_translate into dropping EXTF linking.
    let decoy_dataset_plan = contract::compile(
        "component App\n  view\n    column width=200 height=80 translate=\"20px 0px\" data-id=\"exact-gesture\" data-x=\"move\"\n      text \"Decoy\"\n",
    )
    .expect("compile decoy dataset contract");
    assert!(
        exact_core_link::plan_uses_standalone_translate(&decoy_dataset_plan),
        "data-id=\"exact-gesture\" is a value, not the exact-gesture key"
    );
    let collision_dataset_plan = contract::compile(
        "component App\n  state y = 0\n  action snap(t, v)\n    y = t\n  view\n    column width=200 height=80 data-a=\"exact-gesture\" gesture=\"detents(translate, -100, 0)\" detentrelease=snap translate=`0px ${y}px`\n      text \"Collision\"\n",
    )
    .expect("compile collision dataset contract");
    assert!(
        exact_core_link::plan_uses_standalone_translate(&collision_dataset_plan),
        "multi-entry dataset alongside gesture must stay conservative and link EXTF"
    );

    let encoded = plan.encode();
    let mut session = exact_android::Session::boot(
        &encoded,
        1,
        exact_engine_api::Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        exact_engine_api::SafeAreaInsets::default(),
        exact_android::FixedMeasure,
    )
    .unwrap();
    let delta = session.take_and_acknowledge_delta().expect("initial delta");
    assert!(
        !delta.windows(4).any(|w| w == 0x4558_5446u32.to_le_bytes()),
        "non-transform plan must emit 0 EXTF bytes (P9)"
    );
    assert!(
        !delta.windows(4).any(|w| w == 0x4558_4852u32.to_le_bytes()),
        "non-href plan must emit 0 EXHR bytes (P9)"
    );

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let tf_stub = std::fs::read_to_string(
        root.join("app/src/main/java/exact/android/ExactTransformsStub.kt"),
    )
    .unwrap();
    let tf_real = std::fs::read_to_string(
        root.join("app/src/main/java/exact/android/transforms/ExactTransforms.kt"),
    )
    .unwrap();
    let stub = std::fs::read_to_string(
        root.join("app/src/main/java/exact/android/ExactExternalLinkStub.kt"),
    )
    .unwrap();
    let real = std::fs::read_to_string(
        root.join("app/src/main/java/exact/android/links/ExactExternalLink.kt"),
    )
    .unwrap();
    let scene_kt =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/Scene.kt")).unwrap();
    let node_kt =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/SceneMetadata.kt"))
            .unwrap();
    let hit_kt =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/CanvasHitTest.kt"))
            .unwrap();
    let canvas_kt =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/ExactCanvasView.kt"))
            .unwrap();
    let a11y_kt = std::fs::read_to_string(
        root.join("app/src/main/java/exact/android/CanvasAccessibility.kt"),
    )
    .unwrap();
    let video_kt = std::fs::read_to_string(
        root.join("app/src/main/java/exact/android/video/ExactVideoHost.kt"),
    )
    .unwrap();
    let activity_kt =
        std::fs::read_to_string(root.join("app/src/main/java/exact/android/ExactActivity.kt"))
            .unwrap();
    let build_sh = std::fs::read_to_string(root.join("build.sh")).unwrap();

    assert!(!tf_stub.contains("HashMap") && !tf_stub.contains("0x45585446"));
    assert!(!stub.contains("ACTION_VIEW") && !stub.contains("HashMap"));
    assert!(
        !real.contains("HashMap") && !real.contains("0x45584852"),
        "ExactExternalLink must keep zero host shadow map of Table::Href rows (P12)"
    );
    assert!(
        [&scene_kt, &node_kt]
            .iter()
            .all(|kt| !kt.contains("transformTx") && !kt.contains("hrefDestination")),
        "SceneNode must carry zero per-node transform/href fields (P9)"
    );
    assert!(real.contains("CATEGORY_BROWSABLE"));
    assert!(real.contains("uri.normalizeScheme()"));
    assert!(real.contains("Native.appAuthEpoch"));
    assert!(real.contains("uri.isOpaque || uri.host.isNullOrBlank()"));
    assert!(real.contains("uri.schemeSpecificPart.isNullOrBlank()"));
    assert!(real.contains("sanitizeSchemeForLog"));
    assert!(
        !real.contains("$url") && !real.contains("$rawScheme"),
        "ExactExternalLink must log sanitized ASCII scheme only, never raw URLs"
    );
    assert!(real.contains("HrefNative.pressOrExternalHref"));
    assert!(
        !stub.contains("HrefNative"),
        "ExactExternalLinkStub must not reference HrefNative (P9)"
    );
    assert!(
        activity_kt.contains("externalLink.dispatchPress(this, appHandle, h, rev, node, gen, nowMs())")
            && activity_kt.contains("externalLink.dispatchPress(this, appHandle, h, rev, node, gen, nowMs(), payload)"),
        "ExactActivity must dispatch presses atomically through externalLink.dispatchPress on owner"
    );
    assert!(hit_kt.contains("if (node.inert || !inside || node.isPointerNone) return false"));
    assert!(a11y_kt
        .contains("if (node.inert || !inOwnBounds || node.isPointerNone) return HOST_VIEW_ID"));
    assert!(a11y_kt.contains(
        "info.isClickable = node.isPressable && !node.isDisabled && !node.isPointerNone"
    ));
    assert!(
        a11y_kt.contains("exposed(virtualViewId)?.takeIf { !it.isDisabled && !it.isPointerNone }")
    );
    assert!(build_sh.contains("Java_exact_android_HrefNative_*;"));
    assert!(build_sh.contains("proguard-hrefs.pro"));
    assert!(canvas_kt.contains("scene.transforms.dx(child) + (cgt?.tx ?: 0f)"));
    assert!(hit_kt.contains("val offX = root.shownX + colX + scene.transforms.dx(root)"));
    assert!(video_kt.contains("+ scene.transforms.dx(child)"));
    assert!(build_sh.contains("--has-transforms"));
    assert!(build_sh.contains("--has-hrefs"));
    assert!(build_sh.contains("transforms/ExactTransforms.kt"));
    assert!(build_sh.contains("ExactExternalLinkStub.kt"));
    assert!(build_sh.contains("links/ExactExternalLink.kt"));

    for (name, src) in [
        ("Scene.kt", &scene_kt),
        ("ExactCanvasView.kt", &canvas_kt),
        ("ExactActivity.kt", &activity_kt),
    ] {
        assert!(
            src.lines().count() <= 1500,
            "{name} exceeds 1500 lines ({})",
            src.lines().count()
        );
    }
}

#[cfg(all(exact_native, any(exact_transforms, exact_hrefs)))]
mod wire;

#[cfg(all(exact_native, exact_hrefs))]
#[test]
fn guarded_links_keep_their_role_and_destination_on_the_mounted_node() {
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::Viewport;
    use exact_scene::Role::{Button, Link};

    const URL: &str = "https://example.com/details";
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    for (guard, yes, no, [on, off], roles) in [
        ("active", "button", "", [URL, ""], [Button, Button]),
        ("ready", "", "button", [URL, ""], [Link, Button]),
        ("enabled", "button", "link", [URL, ""], [Button, Link]),
        ("other", "button", "", [URL, ""], [Link, Button]),
        ("negated", "", "button", ["", URL], [Button, Link]),
        ("ready", "button", "", [URL, URL], [Button, Link]),
    ] {
        let plan = contract::compile(&format!(
            r#"component App
  state active = true
  state separate = false
  derive enabled = active
  derive ready = enabled
  derive other = separate
  derive negated = !active
  derive address = ready ? "{on}" : "{off}"
  derive displayRole = {guard} ? "{yes}" : "{no}"
  action toggle
    active = !active
  view
    column
      button press=toggle testId="toggle"
        text "Toggle"
      link href=address role=displayRole testId="target"
        text "Details"
"#
        ))
        .unwrap();
        assert!(exact_core_link::plan_uses_hrefs(&plan));
        let mut host = Session::boot(
            &plan.encode(),
            1,
            viewport,
            Default::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut view = wire::Mirror::default();
        let mut mounted = None;
        for (time, role, url) in [(0, roles[0], on), (16, roles[1], off), (32, roles[0], on)] {
            if time != 0 {
                let id = view.by_test_id("toggle").unwrap();
                assert!(host.press(view.revision, id, view.nodes[&id].generation, time));
            }
            let change = view.apply(&host.take_and_acknowledge_delta().unwrap());
            assert_eq!(change.whole, time == 0);
            let id = view.by_test_id("target").unwrap();
            let node = &view.nodes[&id];
            let identity = (id, node.generation);
            assert_eq!(*mounted.get_or_insert(identity), identity);
            assert_eq!(host.snapshot().role(id), Some(role), "{guard} at {time}");
            assert_eq!(node.role, role as u8, "{guard} at {time}");
            let destination = (!url.is_empty()).then_some(url);
            let href = host.snapshot().row::<exact_scene::Href>(id);
            assert_eq!(href.map(|(_, value)| value.as_str()), destination);
            if destination.is_some() {
                assert_ne!(node.flags & wire::PRESSABLE, 0);
            }
            assert_eq!(
                host.press_or_external_href(view.revision, id, node.generation, time + 1)
                    .as_deref(),
                destination
            );
        }
    }
}

#[cfg(all(exact_native, exact_transforms, exact_hrefs, exact_dialogs))]
#[test]
fn combined_extf_exdg_frame_decodes_sequentially_to_exact_end() {
    const COMBINED: &str = r#"
component App:
  view:
    main:
      column(translate="12px 8px"):
        link(href="https://example.com/docs"):
          text("Docs")
      dialog(id="info"):
        text("Info")
"#;
    let plan = contract::compile(COMBINED)
        .expect("compile combined")
        .encode();
    let mut session = exact_android::Session::boot(
        &plan,
        1,
        exact_engine_api::Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        exact_engine_api::SafeAreaInsets::default(),
        exact_android::FixedMeasure,
    )
    .expect("boot combined");
    let delta = session.take_and_acknowledge_delta().expect("initial delta");
    assert!(delta.windows(4).any(|w| w == 0x4558_5446u32.to_le_bytes()));
    assert!(!delta.windows(4).any(|w| w == 0x4558_4852u32.to_le_bytes()));
    assert!(delta.windows(4).any(|w| w == 0x4558_4447u32.to_le_bytes()));
    let mut mirror = wire::Mirror::default();
    mirror.apply(&delta);

    // Closed commanded dialog must reject external link presses inside it even when open_stack is empty.
    const CLOSED_DIALOG_LINK: &str = r#"
component App
  view
    main
      button commandfor="sheet" command="show-modal"
        text "Open"
      dialog id="sheet"
        link href="https://example.com/inside-closed"
          text "Secret"
"#;
    let plan2 = contract::compile(CLOSED_DIALOG_LINK)
        .expect("compile closed dialog link")
        .encode();
    let mut s2 = exact_android::Session::boot(
        &plan2,
        2,
        exact_engine_api::Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        exact_engine_api::SafeAreaInsets::default(),
        exact_android::FixedMeasure,
    )
    .expect("boot closed dialog link");
    let _ = s2.take_and_acknowledge_delta().expect("initial delta");
    let link_id = s2
        .snapshot()
        .all_reading_order()
        .into_iter()
        .find(|&id| {
            s2.snapshot()
                .row::<exact_scene::Href>(id)
                .is_some_and(|(_, d)| d == "https://example.com/inside-closed")
        })
        .expect("link inside closed dialog");
    let link_gen = s2.snapshot().item(link_id).unwrap().node.generation;
    let rev = s2.snapshot().header.revision;
    assert_eq!(
        s2.press_or_external_href(rev, link_id, link_gen, 10),
        None,
        "external link inside closed commanded dialog must be refused"
    );
}

#[cfg(all(exact_native, exact_transforms, not(exact_hrefs)))]
#[test]
fn transforms_only_build_still_encodes_pointer_none_without_hrefs_cfg() {
    let plan = contract::compile(
        "component App\n  view\n    column width=200 height=80 translate=\"12px 0px\"\n      button pointer-events=\"none\" testId=\"blocked\"\n        text \"Blocked\"\n",
    )
    .expect("compile transforms-only pointer-none contract")
    .encode();
    let mut session = exact_android::Session::boot(
        &plan,
        1,
        exact_engine_api::Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        exact_engine_api::SafeAreaInsets::default(),
        exact_android::FixedMeasure,
    )
    .expect("boot");
    let delta = session.take_and_acknowledge_delta().expect("initial delta");
    let mut mirror = wire::Mirror::default();
    mirror.apply(&delta);
    let blocked_id = session
        .snapshot()
        .all_reading_order()
        .into_iter()
        .find(|&id| {
            session
                .snapshot()
                .row::<exact_scene::Effect>(id)
                .is_some_and(|(ef, _)| ef.interactive == 0)
        })
        .expect("pointer-events=none node");
    assert!(
        mirror.nodes[&blocked_id].pointer_none,
        "wire textFlags bit 5 must encode pointer-events=none even when exact_hrefs is off"
    );
}

#[test]
fn role_fallbacks_select_the_first_recognized_word() {
    for (role, link) in [
        ("button link", false),
        ("future LINK", true),
        ("link button", true),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    text \"Details\" role=\"{role}\"\n"
        ))
        .unwrap();
        assert_eq!(exact_core_link::plan_uses_link_role(&plan), link, "{role}");
    }
}
