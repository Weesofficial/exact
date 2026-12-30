use super::*;

#[path = "associated_domains_tests.rs"]
mod associated_domains_tests;

type Select = fn(&Path, &CollectionPlan) -> std::result::Result<Option<Account>, String>;

/// The admitted collection of the app at `dir`, when its plan declares one.
fn collection(dir: &Path) -> Option<CollectionPlan> {
    let compiled = contract::compile_path_ported_for_target(&dir.join("app.contract"), "ios");
    match compiled.ok()? {
        contract::PortCompiled::Collection(compiled) => Some(compiled.plan),
        contract::PortCompiled::Ordinary(..) => None,
    }
}

/// The account fixture, with its manifest unless `signed` is false.
fn account_app(signed: bool) -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    let fixture = root().join("contract/tests/fixtures/account");
    fs::copy(
        fixture.join("app.contract"),
        app.path().join("app.contract"),
    )
    .unwrap();
    let manifest = fs::read_to_string(fixture.join("app.json")).unwrap();
    let manifest = match signed {
        true => manifest,
        false => {
            let auth = manifest.find(",\n  \"auth\"").unwrap();
            format!("{}\n}}\n", &manifest[..auth])
        }
    };
    fs::write(app.path().join("app.json"), manifest).unwrap();
    app
}

/// What of the account unit an app built from `dir` carries through `select`: its header, its
/// Swift host and its `Links.swift` hooks. Empty for an app that is no account product.
fn account_code(dir: &Path, select: Select) -> std::result::Result<Vec<String>, String> {
    let Some(plan) = collection(dir) else {
        return Ok(Vec::new());
    };
    let (mut header, mut swift, mut sources) = (String::new(), String::new(), Vec::new());
    let account = select(dir, &plan)?;
    super::super::origin_product::startup(
        &mut header,
        &mut swift,
        &mut sources,
        Options::release(false),
        false,
        None,
        account.as_ref().map(|a| (a.record.as_str(), false)),
    );
    let names = |text: &str| {
        ["AccountOrigin", "exact_account"]
            .iter()
            .any(|n| text.contains(n))
    };
    let mut found: Vec<String> = sources
        .iter()
        .filter(|path| path.starts_with(root().join("apple/account-origin")))
        .map(|path| path.display().to_string())
        .collect();
    found.extend(names(&header).then(|| "Links.h".to_owned()));
    found.extend(names(&swift).then(|| "Links.swift".to_owned()));
    Ok(found)
}

#[test]
fn hello_notes_and_notebook_carry_no_account_code() {
    for app in ["hello", "notes", "notes/fixtures/local"] {
        let found = account_code(&root().join("apps").join(app), select).unwrap();
        assert!(found.is_empty(), "{app} carries {found:?}");
    }
    let mut args = vec!["swiftc".to_owned()];
    link(&mut args, false, None, true).unwrap();
    assert_eq!(args, ["swiftc"]);
}

#[test]
fn an_account_app_that_signs_in_selects_the_account_unit_with_its_record() {
    let app = account_app(true);
    let found = account_code(app.path(), select).unwrap();
    assert_eq!(found.len(), 4, "{found:?}");
    let plan = collection(app.path()).unwrap();
    let record = select(app.path(), &plan).unwrap().unwrap().record;
    let lines: Vec<_> = record.lines().collect();
    assert_eq!(
        lines,
        [
            "http://127.0.0.1:8787",
            "http://127.0.0.1:8787/oauth/authorize",
            "http://127.0.0.1:8787/oauth/token",
            "notebook-ios",
            "com.exact.notebook:/oauth",
            "auth.access_token",
            "openid profile",
            "auth.access_token",
        ]
    );
    // The account product's scene and view entries replace the origin start's, and its
    // door's link selection replaces the origin registry.
    let envelope = contract::compile_path_collection_mapped(&app.path().join("app.contract"))
        .unwrap()
        .envelope;
    let ((mut header, mut swift), _) = crate::selection::swift_origin_registry(&envelope).unwrap();
    assert!(swift.contains(REGISTRY) && swift.contains("exact_origin_links_"));
    swift += "let exact_session_identifiers = exact_origin_view_identifiers\n";
    swift += "let kept = 1\n";
    let mut sources = Vec::new();
    super::super::origin_product::startup(
        &mut header,
        &mut swift,
        &mut sources,
        Options::release(true),
        false,
        None,
        Some((&record, false)),
    );
    assert!(header.contains("void *exact_account_origin_begin("));
    assert!(
        !swift.contains(REGISTRY) && !swift.contains("exact_origin_links_"),
        "{swift}"
    );
    assert!(swift.starts_with("import UIKit\n") && swift.contains("\nlet kept = 1\n"));
    assert!(swift.contains("let exact_session_open = exact_account_view_open\n"));
    for entry in [
        "take_renewed",
        "scroll_quiet",
        "scroll_interactive",
        "scrolled",
    ] {
        let bound = format!("let exact_session_{entry} = exact_account_view_{entry}\n");
        assert!(swift.contains(&bound), "{entry}");
    }
    assert!(swift.contains("let exact_session_identifiers = exact_account_view_identifiers\n"));
    assert!(!swift.contains("exact_origin_view_"), "{swift}");
    assert!(swift.contains("AccountOriginStartup.self"));
    assert!(swift.contains(&format!("{record:?}")) && !swift.contains(EXAMPLE));
    assert!(HOOKS.matches(EXAMPLE).count() == 1);
    let origin_start = root().join("apple/swift/OriginStartup.swift");
    assert!(!sources.contains(&origin_start), "{sources:?}");
}

/// Whether an account collection whose app's manifest does not sign in is refused, with the
/// remedy, by `select`.
fn refuses_unsigned(select: Select) -> bool {
    let plan = collection(account_app(true).path()).unwrap();
    let unsigned = account_app(false);
    match select(unsigned.path(), &plan) {
        Err(why) => why.contains("app.json has no `auth` block") && why.contains("`notes`"),
        Ok(_) => false,
    }
}

#[test]
fn an_account_partition_without_a_sign_in_is_refused_at_build() {
    assert!(refuses_unsigned(select));
    // Through the build's own admission, which the compiler's manifest check answers first.
    let app = account_app(false);
    let refused = origin::compile_for_build(
        None,
        &app.path().join("app.contract"),
        origin::Target::Standalone(app.path(), false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .err()
    .expect("the build refuses an account partition without a sign-in");
    let refused = format!("{refused:?}");
    assert!(refused.contains("app-auth-required"), "{refused}");
}

#[test]
fn seeded_missing_auth_manifest_for_account_origin_is_refused() {
    // The seed: a selection that takes any account envelope for a signed-in one.
    fn ignoring(_: &Path, plan: &CollectionPlan) -> std::result::Result<Option<Account>, String> {
        Ok(plan.account_partition().map(|_| Account {
            callback: "com.example.app:/oauth".into(),
            record: "unsigned".into(),
            windows: false,
        }))
    }
    assert!(!refuses_unsigned(ignoring), "the check passed the seed");
}

#[test]
fn a_malformed_app_json_reports_its_own_error() {
    let app = account_app(true);
    let plan = collection(app.path()).unwrap();
    fs::write(app.path().join("app.json"), "{ \"name\": 7,").unwrap();
    let refused = select(app.path(), &plan).unwrap_err();
    assert!(refused.contains("app.json does not read"), "{refused}");
    assert!(!refused.contains("has no `auth` block"), "{refused}");
}

/// The fields before a record's grants (`exact_apple_account_origin::RECORD`).
const FIELDS: usize = 7;

/// The grants a record carries after its fields.
fn grants(record: &str) -> Vec<&str> {
    record.lines().skip(FIELDS).collect()
}

#[test]
fn every_secret_the_app_keeps_is_granted_once() {
    let manifest = contract::Manifest::read(account_app(true).path()).unwrap();
    let auth = manifest.auth().unwrap().unwrap();
    // The data module's grant literal is what the compiler admits a header secret by.
    let data = tempfile::tempdir().unwrap();
    let literal =
        "export const grants = 'secret.keep notes.key\\nsecret.keep auth.access_token';\n";
    fs::write(data.path().join("app.ts"), literal).unwrap();
    let kept = contract::kept_secret_names(data.path());
    assert_eq!(kept, ["notes.key", "auth.access_token"]);
    let record = record(&auth, &kept).unwrap();
    assert_eq!(grants(&record), ["auth.access_token", "notes.key"]);
    // The seed: a record that grants only the `auth` block's secret.
    let only = record.lines().take(FIELDS + 1).collect::<Vec<_>>();
    assert!(!grants(&only.join("\n")).contains(&"notes.key"));
}

/// The scenes of an account app share its origin, and an app with one window links nothing for it.
#[test]
fn an_ios_account_app_that_can_open_another_window_shares_its_origin() {
    for (line, several, panel) in [
        ("nav = push(nav, path(\"note\", \"other\"))", false, false),
        ("openWindow(path(\"note\", \"other\"))", true, false),
        ("showModal(\"panel\")", false, true),
    ] {
        let app = tempfile::tempdir().unwrap();
        let notes = root().join("apps/notes/release");
        fs::copy(notes.join("app.json"), app.path().join("app.json")).unwrap();
        let mut source = fs::read_to_string(notes.join("app.contract")).unwrap();
        let button = "        button \"Sign out\" press=signOut";
        for (at, more) in [
            (
                "  action signOut:\n",
                format!("  action other:\n    {line}\n"),
            ),
            (button, "        button \"Other\" press=other\n".into()),
        ] {
            assert_eq!(source.matches(at).count(), 1);
            source = source.replace(at, &(more + at));
        }
        if panel {
            let dialog = "        dialog id=\"panel\" popover=\"manual\" aria-label=\"Review\":\n          text \"Review\"\n";
            source = source.replace(button, &(dialog.to_owned() + button));
        }
        let path = app.path().join("app.contract");
        fs::write(&path, source).unwrap();
        let target = origin::Target::Standalone(app.path(), false);
        let compiled = origin::compile_for_build(None, &path, target, false, |errors| {
            contract::format_compile_errors(&errors).into()
        });
        let origin = compiled.unwrap().1.unwrap();
        let archive = origin_product::account_archive(
            "rust",
            origin.archive,
            &origin,
            &swift_hooks::SwiftHooks::default(),
        );
        let target = catalogue::target(true);
        let (_, dev) =
            delivery::archive_command(target, "account-origin", Some(archive), true).unwrap();
        let tokens = delivery::AccountArchive {
            search_tokens: true,
            ..archive
        };
        let (_, tokens) =
            delivery::archive_command(target, "account-origin", Some(tokens), false).unwrap();
        let (_, archive) =
            delivery::archive_command(target, "account-origin", Some(archive), false).unwrap();
        for (args, selected) in [(&archive, false), (&tokens, true)] {
            let dir = args.iter().position(|arg| arg == "--target-dir").unwrap() + 1;
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_search_tokens")),
                selected
            );
            assert_eq!(args[dir].contains("-tokens"), selected, "{}", args[dir]);
        }
        for (args, development) in [(&dev, true), (&archive, false)] {
            let dir = args.iter().position(|arg| arg == "--target-dir").unwrap() + 1;
            assert_eq!(args[dir].contains("-development"), development);
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_layout_pan")),
                development
            );
        }
        let (mut header, mut swift, mut sources) = Default::default();
        startup(
            &mut header,
            &mut swift,
            &mut sources,
            origin.account.as_deref().unwrap(),
            origin.account_windows,
        );
        let compiles = |name: &str| sources.iter().any(|p: &PathBuf| p.ends_with(name));
        let found = [
            archive.iter().any(|arg| arg == "windows"),
            header.contains("exact_account_origin_open_window"),
            swift.contains("-> AnyClass { AccountScene.self }"),
            !swift.contains("-> AnyClass { AccountOriginStartup.self }"),
            !swift.contains("exact_account_origin_mount("),
            compiles("AccountWindows.swift") && compiles("AccountScenes.swift"),
        ];
        assert_eq!(found, [several; 6], "{line}");
        for flag in ["exact_popovers", "-modal-panels"] {
            assert_eq!(
                archive.iter().any(|arg| arg.contains(flag)),
                panel,
                "{line} {flag}"
            );
        }
        assert!(compiles("AccountOriginStartup.swift"));
    }
}

#[test]
fn an_account_app_with_delivery_names_the_account_scene() {
    let account = swift_hooks::account_delivery_hooks();
    assert_eq!(
        account.matches("(_ startup: NSObject").count(),
        4,
        "{account}"
    );
    assert!(!account.contains("(_ startup: OriginStartup"), "{account}");
    // A view is lent the scene's host and hands it back without closing it; only the scene's
    // own close closes it.
    let hook = |name: &str| {
        account
            .lines()
            .find(|l| l.contains(name))
            .unwrap()
            .to_owned()
    };
    assert!(
        !hook("func lendOriginDelivery").contains("transfer"),
        "{account}"
    );
    assert!(
        !hook("func keepOriginDelivery").contains("detach"),
        "{account}"
    );
    assert!(
        hook("func closeOriginDelivery").contains("detach"),
        "{account}"
    );
    let source = include_str!("../../../account-origin/swift/AccountOriginStartup.swift");
    for needle in [
        "originDeliveryPlan($0)",
        "keepOriginDelivery(self.deliveryOwner, from: $0)",
        "lendOriginDelivery(self.deliveryOwner, to: $0)",
        "closeOriginDelivery(deliveryOwner)",
    ] {
        assert!(
            source.contains(needle),
            "AccountOriginStartup.swift names {needle}"
        );
    }
}

#[test]
fn account_collection_names_unavailable_movie_calls() {
    use exact_module_schema::local::media::{PACKAGE_ID, VIDEO_CALLS};
    let app = account_app(true);
    let source = app.path().join("app.contract");
    let manifest = app.path().join("app.json");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    doc["packages"] = serde_json::json!([PACKAGE_ID]);
    doc["grants"] = serde_json::json!(["media.camera", "media.microphone"]);
    doc["apple"] = serde_json::json!({"permissions":{
        "NSCameraUsageDescription":"Video","NSMicrophoneUsageDescription":"Sound"
    }});
    fs::write(manifest, doc.to_string()).unwrap();
    let text = fs::read_to_string(&source).unwrap().replace(
        "  action signIn:",
        "  mutation take as shape RecordingOutput
  action signIn:
    startVideoRecording()
    setVideoRecordingMuted(muted=true)
    send take = stopVideoRecording()",
    );
    fs::write(
        &source,
        format!(
            "use {}, RecordingOutput from \"{PACKAGE_ID}\"\n{text}",
            VIDEO_CALLS.join(", ")
        ),
    )
    .unwrap();
    let errors = contract::compile_path_ported_for_target(&source, "ios")
        .err()
        .unwrap();
    assert_eq!(errors.len(), VIDEO_CALLS.len(), "{errors:?}");
    for call in VIDEO_CALLS {
        let words =
            format!("Use {call} from {PACKAGE_ID} on ios in a standalone app without collections.");
        assert!(
            errors.iter().any(|error| error.message.contains(&words)),
            "{errors:?}"
        );
    }
}

#[test]
fn account_sources_require_the_selected_account_archive() {
    let app = account_app(true);
    let source = app.path().join("app.contract");
    let compile = || {
        origin::compile_for_build(
            None,
            &source,
            origin::Target::Standalone(app.path(), false),
            false,
            |errors| contract::format_compile_errors(&errors).into(),
        )
    };
    let (mapped, origin) = compile().unwrap();
    let missing = origin::admit_mapped(&mapped, None, false, Failure::Check)
        .unwrap_err()
        .to_string();
    for name in ["exactAccount", "exactSignIn", "exactSignOut"] {
        assert!(missing.contains(name), "{missing}");
    }
    origin::admit_mapped(&mapped, origin.as_ref(), false, Failure::Check).unwrap();
    let origin = origin.unwrap();
    origin.check_view(false, true).unwrap();
    assert!(origin.check_view(false, false).is_err());

    // The account archive cannot return a URL result.
    let text = fs::read_to_string(&source)
        .unwrap()
        .replace("column:", "column id=\"status\":")
        .replace(
            "  action signIn:",
            "  action signIn:\n    openURL(\"https://example.com/\", \"status\")",
        );
    fs::write(&source, text).unwrap();
    let (mapped, origin) = compile().unwrap();
    let error = origin::admit_mapped(&mapped, origin.as_ref(), false, Failure::Check)
        .unwrap_err()
        .to_string();
    assert!(error.contains("command.openURL.reply"), "{error}");
    let compiled = contract::compile_path_collection_mapped(&source).unwrap();
    let check = origin::admit_ios_collection(&source, compiled)
        .err()
        .unwrap();
    assert!(
        check.to_string().contains("command.openURL.reply"),
        "{check}"
    );
}

#[test]
fn a_pkce_manifest_alone_explains_the_account_partition_requirement() {
    let app = account_app(true);
    let source = app.path().join("app.contract");
    fs::write(
        &source,
        "component App:\n  resource account = exactAccount()\n  view:\n    text account.state\n",
    )
    .unwrap();
    let error = build_app_from(Options::release(true), "account", &source).unwrap_err();
    let reason = error.to_string();
    assert!(
        reason.contains("exactAccount") && reason.contains("partition account keep-sealed"),
        "{reason}"
    );
}

fn account_build() -> (exact_plan::Plan, contract::SourceMap, origin::Origin) {
    let app = root().join("contract/tests/fixtures/account");
    let ((plan, map), origin) = origin::compile_for_build(
        None,
        &app.join("app.contract"),
        origin::Target::Standalone(&app, false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    (
        plan,
        map,
        origin.expect("the account app is an origin product"),
    )
}

#[test]
fn account_development_sites_match_the_running_collection_plan() {
    let (plan, map, origin) = account_build();
    let bytes = plan.encode();
    let sites = publication::development_sites(&map, &bytes, Some(&origin)).unwrap();
    let running = exact_engine_origin::Collecting::running_plan(&origin.envelope).unwrap();
    contract::SourceMap::read_development_table(&sites, &running.encode()).unwrap();
    assert!(contract::SourceMap::read_development_table(&sites, &bytes).is_err());
}

#[test]
fn account_development_sites_follow_the_mounted_view() {
    let (plan, _, origin) = account_build();
    let inputs =
        CapturedInputs::for_plan(&plan, crate::selection::clock(&plan), true, false, false);
    assert!(inputs.is_some());
    let symbol = swift_link::sites_symbol(Some(&origin), inputs, false);
    let check = |entry: &str, development| {
        let mut symbols = format!("T _{entry}\n");
        let binary: &[u8] = if development {
            symbols += "t +[C ownURL]\nt +[C revisionWork]\nt +[C sceneDidBecomeActive]\n";
            b"--open-own-url"
        } else {
            b""
        };
        publication::verify_executable_markers(
            &crate::selection::SymbolIndex::parse(&symbols).unwrap(),
            binary,
            publication::MarkerExpectations {
                flavor: if development {
                    "development"
                } else {
                    "release"
                },
                platform: "simulator",
                development,
                reference: false,
                resident: false,
                launch_marks: false,
                notes_checks: false,
                observed: false,
                own_observed: false,
                admits_canvas: false,
                sites_symbol: &symbol,
            },
        )
    };
    let account = "exact_account_view_development_sites";
    assert!(HOOKS.contains(&format!(
        "let exact_session_development_sites = {account}\n"
    )));
    assert!(C_HEADER.contains(&format!("bool {account}(")));
    check(account, true).unwrap();
    for (entry, development) in [
        (account, false),
        ("exact_clock_shown_development_sites", true),
    ] {
        let error = check(entry, development).unwrap_err().to_string();
        assert!(error.contains(account), "{error}");
    }
}

#[test]
fn an_account_product_links_its_own_archive_in_place_of_the_sign_in_archive() {
    let (_, _, origin) = account_build();
    assert_eq!(origin.view_prefix(), "exact_account_view_");
    // Its door sends the app's requests, so the request carrier is not linked beside it.
    assert!(!transport(true, Some(&origin)));
    assert!(transport(true, None) && !transport(false, None));
    let mut args = Vec::new();
    link(&mut args, true, Some(&origin), true).unwrap();
    assert_eq!(
        args,
        [
            "-framework",
            "Security",
            "-Xlinker",
            "-u",
            "-Xlinker",
            auth::START
        ]
    );
    // A field of an account product binds the account view's entries, never another origin's.
    let (mut header, mut swift) = (String::new(), String::new());
    captured_inputs::emit_field_entries(
        &mut Vec::new(),
        &mut header,
        &mut swift,
        captured_inputs::FieldEntries {
            origin: Some(origin.view_prefix()),
            canvas: false,
            selected: None,
            companion: false,
            submit: false,
            completion: false,
            commands: true,
            autofocus: true,
            number: false,
            next: false,
            prompt_return: false,
            image_queue_probe: false,
            secure: false,
            shown: true,
        },
    );
    let bound = "let exact_session_field_edit_queued = exact_account_view_field_edit_queued\n";
    assert!(swift.contains(bound), "{swift}");
    assert!(!swift.contains("exact_origin_view_") && !header.contains("exact_origin_view_"));
    let declared = include_str!("../../../account-origin/include/exact_apple_account_origin.h");
    assert!(declared.contains("bool exact_account_view_field_edit_queued(void *view, uint32_t node, uint32_t generation);"));
}

/// The signed account fixture with `edits` applied to its source, once each, and a field the
/// session's own entries carry: a value with one `input` handler.
fn account_app_with(edits: &[(&str, &str)]) -> tempfile::TempDir {
    let app = account_app(true);
    let path = app.path().join("app.contract");
    let field = [
        ("component Notebook:\n", "component Notebook:\n  state draft = \"\"\n"),
        ("  action signIn:\n", "  action typeTitle(v: string):\n    draft = v\n  action signIn:\n"),
        (
            "      button \"Sign in\" press=signIn\n",
            "      input value=draft input=typeTitle aria-label=\"Title\"\n      button \"Sign in\" press=signIn\n",
        ),
    ];
    let source =
        field
            .iter()
            .chain(edits)
            .fold(fs::read_to_string(&path).unwrap(), |source, (from, to)| {
                assert_eq!(source.matches(from).count(), 1, "{from}");
                source.replacen(from, to, 1)
            });
    fs::write(&path, source).unwrap();
    app
}

/// What `select` answers for the fixture with `edits`.
fn selected(edits: &[(&str, &str)]) -> std::result::Result<Option<Account>, String> {
    let app = account_app_with(edits);
    let plan = collection(app.path()).expect("the fixture compiles");
    select(app.path(), &plan)
}

#[test]
fn an_account_app_reads_its_scroll_views_through_its_own_view() {
    let port = ("list virtualized=true", "list id=\"port\" virtualized=true");
    let record = [
        ("type Note = {", "type Insets = { top: number }\ntype ScrollFact = { adjustedContentInset: Insets }\ntype Box = { scroll: ScrollFact? }\ntype Note = {"),
        ("  resource account =", "  resource box = exactGeometry(\"port\") as shape Box\n  resource account ="),
        port,
    ];
    let asks = [
        ("    draft = v\n", "    draft = (match scrollMetrics(\"port\") { case some(m) => `${m.scrollTop}`, case none => v })\n"),
        port,
    ];
    for edits in [&record[..], &asks] {
        let app = account_app_with(edits);
        assert!(super::selected(app.path()).unwrap().is_some());
        let plan = collection(app.path()).unwrap();
        assert!(crate::selection::geometry_scroll(plan.plan()));
    }
}

#[test]
fn an_account_app_using_what_the_account_archive_lacks_is_refused_at_build() {
    // A field with a value and one input handler is the session's own: the app is admitted.
    assert!(selected(&[]).unwrap().is_some());
    let input = "input value=draft input=typeTitle";
    let cases: &[(&[(&str, &str)], &str)] = &[
        (&[(input, "input value=draft input=typeTitle submit=signIn")], "`submit`"),
        (&SVG, "`svg`"),
        (&[("    column:", "    column:\n      dialog id=\"confirm\" aria-label=\"Confirm\":\n        text \"Confirm\"")], "dialogs"),
        (&[("    column:", "    column keydown=typeTitle:")], "keyboard event"),
        (&[("    column:", "    column:\n      view role=\"separator\" tabindex=0 keydown=typeTitle")], "separator"),
        (&[(input, "input value=draft input=typeTitle change=typeTitle")], "both `input` and `change`"),
        (&[(input, "input value=draft change=typeTitle")], "a field other than"),
        (
            &[(
                "      button \"Sign out\" press=signOut\n",
                "      column height=40 gesture=\"tap(taps=2)\" dblclick=signOut testId=\"twice\"\n        text \"Twice\"\n",
            )],
            "gestures",
        ),
        (
            &[
                ("  action signOut:\n", "  action point(hovered: bool):\n    draft = \"\"\n  action signOut:\n"),
                ("button \"Sign out\" press=signOut", "button \"Sign out\" press=signOut hover=point"),
            ],
            "`hover`",
        ),
    ];
    for &(edits, named) in cases {
        let app = account_app_with(edits);
        let source = app.path().join("app.contract");
        let compiled = contract::compile_path_collection_mapped(&source).unwrap();
        if matches!(named, "`svg`" | "dialogs" | "gestures") {
            assert!(select(app.path(), &compiled.plan)
                .unwrap_err()
                .contains(named));
            origin::admit_ios_collection(&source, compiled).unwrap();
            assert!(super::selected(app.path()).unwrap().is_some());
            continue;
        }
        let checked = origin::admit_ios_collection(&source, compiled)
            .err()
            .expect(named);
        let built = origin::compile_for_build(
            None,
            &source,
            origin::Target::Standalone(app.path(), false),
            false,
            |errors| contract::format_compile_errors(&errors).into(),
        )
        .err()
        .expect(named);
        let check = checked.outcome();
        let build = built.outcome();
        let finding = &check.findings[0];
        assert_eq!(finding.message, build.findings[0].message);
        assert_eq!(finding.range, build.findings[0].range);
        let range = finding.range.as_ref().unwrap();
        let text = fs::read_to_string(source).unwrap();
        assert_eq!(&text[range.start..range.end], "collection");
        let refused = &finding.message;
        assert!(
            refused.contains(named) && refused.contains("`notes`") && refused.contains("Remove"),
            "{named}: {refused}"
        );
    }
}

/// A drawing in the account view must keep the partition's own scroll reports.
const SVG: [(&str, &str); 1] = [(
    "      button \"Sign out\" press=signOut\n",
    "      button \"Sign out\" press=signOut\n      svg width=24 height=24 viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" aria-label=\"Plus\"\n        path d=\"M12 5v14M5 12h14\"\n",
)];

/// Whether `lacking` names a submit handler and a vector drawing of an account app, and
/// nothing of an account app whose field is the session's own.
fn lacking_law(lacking: fn(&exact_plan::Plan) -> Vec<&'static str>) -> bool {
    let plan = |edits: &[(&str, &str)]| collection(account_app_with(edits).path()).unwrap();
    let submit = [(
        "input value=draft input=typeTitle",
        "input value=draft input=typeTitle submit=signIn",
    )];
    let named = |edits: &[(&str, &str)], what: &str| {
        lacking(plan(edits).plan()).iter().any(|w| w.contains(what))
    };
    named(&submit, "`submit`") && named(&SVG, "`svg`") && lacking(plan(&[]).plan()).is_empty()
}

#[test]
fn seeded_account_selection_ignoring_the_archive_is_refused() {
    assert!(lacking_law(|plan| unsupported(plan, false)));
    // Keep the vector drawing check independent of the input check.
    fn admitting(_: &exact_plan::Plan) -> Vec<&'static str> {
        Vec::new()
    }
    fn admitting_vectors(plan: &exact_plan::Plan) -> Vec<&'static str> {
        let mut lacking = unsupported(plan, false);
        lacking.retain(|what| !what.contains("`svg`"));
        lacking
    }
    assert!(!lacking_law(admitting), "the check passed the seed");
    assert!(
        !lacking_law(admitting_vectors),
        "the check passed a vector drawing"
    );
}

fn account_entitlements(identifier: &str) -> exact_apple_stamp::plist::Entitlements {
    exact_apple_stamp::plist::Entitlements::new(
        &Default::default(),
        identifier,
        exact_apple_stamp::SdkTarget::Simulator,
        true,
        false,
        true,
    )
}

/// An account product's Simulator link puts the Keychain's entitlements, naming the app's own
/// identifier, in the two sections the Simulator reads, from files beside the bundle.
#[test]
fn an_account_products_simulator_link_carries_its_keychain_entitlements() {
    if !Path::new("/usr/bin/derq").exists() {
        return eprintln!("skipped: no derq on this host");
    }
    let out = tempfile::tempdir().unwrap();
    let mut args = Vec::new();
    entitle(
        &mut args,
        &out.path().join("Hello.app"),
        &account_entitlements("org.example.notes"),
    )
    .unwrap();
    let xml = out.path().join("Keychain.entitlements");
    let plist = fs::read_to_string(&xml).unwrap();
    for key in ["application-identifier", "keychain-access-groups"] {
        assert!(plist.contains(&format!("<key>{key}</key>")), "{plist}");
    }
    assert_eq!(
        plist.matches("<string>org.example.notes</string>").count(),
        2
    );
    let der = out.path().join("Keychain.entitlements.der");
    let encoded = fs::read(&der).unwrap();
    assert!(encoded.windows(17).any(|w| w == b"org.example.notes"));
    let sections: Vec<_> = args
        .chunks(8)
        .map(|c| (c[1].as_str(), c[3].as_str(), c[5].as_str(), c[7].clone()))
        .collect();
    assert_eq!(
        sections,
        [
            (
                "-sectcreate",
                "__TEXT",
                "__entitlements",
                xml.display().to_string()
            ),
            (
                "-sectcreate",
                "__TEXT",
                "__ents_der",
                der.display().to_string()
            ),
        ]
    );
}

/// An identifier that would escape the entitlements' XML, or name no group, is refused before
/// anything is written.
#[test]
fn an_identifier_that_is_not_a_bundle_identifier_is_refused_before_the_entitlements() {
    let out = tempfile::tempdir().unwrap();
    for identifier in [
        "org.exact.<bad>&",
        "org.exact.\"q\"",
        "org.exact.it's",
        "org exact",
        "",
    ] {
        let mut args = Vec::new();
        let why = entitle(
            &mut args,
            &out.path().join("Hello.app"),
            &account_entitlements(identifier),
        )
        .unwrap_err();
        assert!(why.to_string().contains("is not letters, digits"), "{why}");
        assert!(args.is_empty(), "{identifier:?}");
        assert!(
            !out.path().join("Keychain.entitlements").exists(),
            "{identifier:?}"
        );
    }
}

#[test]
fn account_origin_refuses_client_id_newline_injection_and_bundled_ibc() {
    // 1. Newline / CR / NUL in auth.clientId is refused by Manifest::auth() and account_origin::record().
    for bad_client_id in [
        "legit\ncom.hijack.example:/cb",
        "legit\rcom.hijack.example:/cb",
        "legit\0id",
    ] {
        let app = account_app(true);
        let manifest_path = app.path().join("app.json");
        let mut json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        json["auth"]["clientId"] = serde_json::Value::String(bad_client_id.into());
        fs::write(&manifest_path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
        let read_res = contract::Manifest::read(app.path());
        assert!(
            read_res.is_err() || read_res.unwrap().auth().is_err(),
            "Manifest::read / Manifest::auth must refuse control character in clientId: {bad_client_id:?}"
        );

        let direct = contract::AuthManifest {
            password: false,
            issuer: "https://id.example".into(),
            authorization_endpoint: "https://id.example/authorize".into(),
            token_endpoint: "https://id.example/token".into(),
            user_info_endpoint: None,
            apple_client: None,
            client_id: bad_client_id.into(),
            scopes: vec!["openid".into()],
            callback: "com.exact.notebook:/oauth".into(),
            secret: "auth.access_token".into(),
            token_request: None,
        };
        assert!(
            record(&direct, &[]).is_err(),
            "account_origin::record must refuse control character in clientId: {bad_client_id:?}"
        );
    }

    // A loose sidecar cannot select the account carrier.
    let app = account_app(true);
    fs::write(app.path().join("app.ibc"), b"stub").unwrap();
    let err = super::selected(app.path()).unwrap_err();
    assert!(
        err.contains("app.ibc"),
        "expected app.ibc refusal, got: {err}"
    );
}

#[test]
fn a_second_resource_is_bound_to_a_distinct_origin_in_the_record() {
    let app = account_app(true);
    let path = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["auth"]["userInfoEndpoint"] = "https://id.example/me".into();
    manifest["auth"]["resource"] = "https://api.example/notes".into();
    manifest["auth"]["apple"] = serde_json::json!({"additionalClients":[{"clientId":"catalog","resource":"https://API.example:443/catalog"}]});
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(
        matches!(contract::Manifest::read(app.path()), Err(reason) if reason.contains("distinct origins"))
    );
    manifest["auth"]["apple"]["additionalClients"][0]["resource"] =
        "https://catalog.example/items".into();
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let plan = collection(app.path()).unwrap();
    let selected = select(app.path(), &plan).unwrap().unwrap();
    assert!(selected.record.ends_with("userinfo https://id.example/me\nclient https://catalog.example/items catalog\nauth.access_token"));
}

#[test]
fn provider_record_keeps_the_resource_and_separates_user_info_from_grants() {
    let app = account_app(true);
    let path = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["auth"]["userInfoEndpoint"] = "https://id.example/me".into();
    manifest["auth"]["resource"] = "https://api.example/notes".into();
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let plan = collection(app.path()).unwrap();
    let selected = select(app.path(), &plan).unwrap().unwrap();
    assert!(selected
        .record
        .contains("authorize?resource=https%3A%2F%2Fapi.example%2Fnotes\n"));
    assert!(selected
        .record
        .ends_with("openid profile\nuserinfo https://id.example/me\nauth.access_token"));
}

#[test]
fn account_product_accepts_bundled_typescript_and_images_together() {
    let app = account_app_with(&[
        ("component Notebook:", "type Page = { platform: string }\ncomponent Notebook:\n  resource page = exactPage() as shape Page"),
        ("  resource account =", "  resource greeting = welcome() as shape Profile else empty(subject=\"\")\n  resource account ="),
        ("      button \"Sign in\"", "      if page.platform == \"ios\":\n        text greeting.subject\n      image \"symbol:sf/star.fill\" width=40 height=40 aria-label=\"Star\"\n      button \"Sign in\""),
    ]);
    fs::write(
        app.path().join("app.ts"),
        "export function welcome() { return {subject: 'Ready'} }",
    )
    .unwrap();
    assert!(super::selected(app.path()).unwrap().is_some());
    let (_, origin) = origin::compile_for_build(
        None,
        &app.path().join("app.contract"),
        origin::Target::Standalone(app.path(), false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    let account = origin.as_ref().unwrap();
    assert!(account.account_sources);
    for json in [None, Some(Vec::new())] {
        let hooks = swift_hooks::SwiftHooks {
            delivery: delivery::hooks(&json, &origin, None),
            ..Default::default()
        };
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(links.contains("exact_ibex_update_loads("), json.is_some());
        let archive = origin_product::account_archive("rust", account.archive, account, &hooks);
        let (_, args) = delivery::archive_command(
            catalogue::target(false),
            "account-origin",
            Some(archive),
            false,
        )
        .unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_update_script")),
            json.is_some()
        );
    }
    edit_manifest(
        app.path(),
        "dataActor",
        serde_json::json!({"scope":"session-reset","sources":["welcome"]}),
    );
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let build = |options| {
        admit(
            app.path(),
            &manifest,
            BuildAction::LinkPath {
                core: true,
                out: None,
            },
            options,
        )
        .map(|(own, admitted)| {
            assert!(!own.is_core());
            admitted.origin.unwrap()
        })
        .map_err(|error| error.to_string())
    };
    assert!(build(Options::release(true))
        .err()
        .unwrap()
        .contains("dataActor"));
    let origin = build(Options::development(true)).unwrap();
    let account = &origin;
    let archive =
        origin_product::account_archive("rust", account.archive, account, &Default::default());
    let (_, args) = delivery::archive_command(
        catalogue::target(false),
        "account-origin",
        Some(archive),
        true,
    )
    .unwrap();
    assert!(args.iter().any(|arg| arg == "account-actor"));
    assert!(args.contains(&"env.EXACT_DATA_ACTOR.value=\"welcome\"".into()));
    fs::write(
        app.path().join("app.ts"),
        r#"export const grants = "net.websocket wss://chat.example.com"
export function welcome() {
  const socket = new WebSocket("wss://chat.example.com/live")
  return {subject: socket.url}
}"#,
    )
    .unwrap();
    let error = build(Options::development(true)).err().unwrap();
    assert!(
        error.contains("WebSocket") && error.contains("declared HTTP"),
        "{error}"
    );
    fs::write(
        app.path().join("app.ts"),
        r#"import { fetch } from "exact:http"
export const grants = "net.fetch https://chat.example.com"
export async function welcome() {
  const response = await fetch("https://chat.example.com/profile", {})
  return {subject: String(response.status)}
}"#,
    )
    .unwrap();
    build(Options::development(true)).unwrap();
    let script = app.path().join("app.ts");
    let http = fs::read_to_string(&script).unwrap();
    let keeps = r#"import { read } from "exact:secrets"
export const grants = "secret.keep session.refresh"
export async function welcome() {
  return {subject: (await read("session.refresh")) ?? ""}
}"#;
    fs::write(&script, keeps).unwrap();
    let why = build(Options::development(true)).err().unwrap();
    assert!(
        why.contains("exact:secrets") && why.contains("keeps the login"),
        "{why}"
    );
    fs::write(&script, http.replace("exact:http", "exact:fetch")).unwrap();
    let why = build(Options::development(true)).err().unwrap();
    assert!(
        why.contains("exact:fetch") && why.contains("exact:http"),
        "{why}"
    );
    fs::remove_file(script).unwrap();
    assert!(super::selected(app.path()).unwrap_err().contains("welcome"));
}

#[test]
fn an_account_collection_keeps_only_granted_secrets_from_app_ts() {
    let app = account_app_with(&[
        ("  resource account =", "  resource greeting = welcome() as shape Profile else empty(subject=\"\")\n  resource account ="),
        ("      button \"Sign in\"", "      text greeting.subject\n      button \"Sign in\""),
    ]);
    let source = r#"import {read} from "exact:secrets";
export const grants = "secret.keep totp.entries";
export async function welcome() { return {subject: await read("totp.entries") === null ? "" : "kept"} }"#;
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let resolve = |text: &str| {
        fs::write(app.path().join("app.ts"), text).unwrap();
        let action = BuildAction::LinkPath {
            core: true,
            out: None,
        };
        admit(app.path(), &manifest, action, Options::release(true))
            .map(|(_, app)| app.origin.unwrap().account_secrets)
            .map_err(|why| why.to_string())
    };
    assert!(resolve(source).unwrap());
    // The bundler resolves .cjs to .cts even when the Contract import walk misses it.
    fs::write(
        app.path().join("vault.cts"),
        r#"export { read } from "exact:secrets";"#,
    )
    .unwrap();
    let indirect = source.replace("exact:secrets", "./vault.cjs");
    assert!(resolve(&indirect).unwrap());
    for entry in [source, &indirect] {
        let protected = resolve(&entry.replace(
            "secret.keep totp.entries",
            "secret.keep totp.entries biometry-current-set",
        ))
        .unwrap_err();
        for word in [
            "iOS",
            "collection",
            "biometry-current-set",
            "totp.entries",
            "secret.keep",
        ] {
            assert!(protected.contains(word), "{protected}");
        }
    }
    let denied =
        resolve(&source.replace("secret.keep totp.entries", "secret.keep other")).unwrap_err();
    assert!(denied.contains("totp.entries"), "{denied}");
    let reserved = resolve(&source.replace("totp.entries", "auth.access_token")).unwrap_err();
    assert!(reserved.contains("reserved"), "{reserved}");
}

/// A sign-in app that keeps files of the account from `app.ts`.
fn files_app(edits: &[(&str, &str)]) -> tempfile::TempDir {
    let mut all = vec![
        ("  resource account =", "  resource greeting = welcome() as shape Profile else empty(subject=\"\")\n  resource account ="),
        ("      button \"Sign in\"", "      text greeting.subject\n      button \"Sign in\""),
    ];
    all.extend(edits);
    let app = account_app_with(&all);
    let dir = app.path();
    for (file, content) in exact_module_schema::local::install::files("storage").unwrap() {
        let path = dir.join("modules/storage").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fs::write(
        dir.join("app.ts"),
        r#"import {listFiles} from "local/storage";
export async function welcome() { return {subject: (await listFiles({cache:false})).join(",")} }"#,
    )
    .unwrap();
    edit_manifest(dir, "packages", serde_json::json!(["local/storage"]));
    edit_manifest(dir, "grants", serde_json::json!(["storage.files"]));
    app
}

fn edit_manifest(dir: &Path, key: &str, value: serde_json::Value) {
    let path = dir.join("app.json");
    let mut m: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    m[key] = value;
    fs::write(&path, m.to_string()).unwrap();
}

#[test]
fn account_actor_refuses_local_storage() {
    let app = files_app(&[]);
    edit_manifest(
        app.path(),
        "dataActor",
        serde_json::json!({"scope":"session-reset","sources":["welcome"]}),
    );
    let error = super::selected(app.path()).unwrap_err();
    assert!(error.contains("local/storage"), "{error}");
}

#[test]
fn account_actor_refuses_several_windows() {
    let app = account_app_with(&[
        ("  resource account =", "  resource greeting = welcome() as shape Profile else empty(subject=\"\")\n  resource account ="),
        ("      button \"Sign in\"", "      text greeting.subject\n      button \"Sign in\""),
        ("type Note = {", "routes nav:\n  notes \"/\":\n    note \"/notes/:id\"\n\ntype Note = {"),
        ("  action signOut:", "  action signOut:\n    openWindow(path(\"note\", \"other\"))"),
    ]);
    fs::write(
        app.path().join("app.ts"),
        "export function welcome() { return {subject: 'Ready'} }",
    )
    .unwrap();
    edit_manifest(
        app.path(),
        "dataActor",
        serde_json::json!({"scope":"session-reset","sources":["welcome"]}),
    );
    let error = super::selected(app.path()).unwrap_err();
    assert!(error.contains("single window"), "{error}");
}

#[test]
fn account_files_require_the_storage_grant_and_standard_shape() {
    let app = files_app(&[]);
    let dir = app.path();
    assert!(super::selected(dir).unwrap().is_some());
    edit_manifest(dir, "grants", serde_json::json!([]));
    assert!(super::selected(dir).unwrap_err().contains("storage.files"));
    edit_manifest(dir, "grants", serde_json::json!(["storage.files"]));
    let schema = dir.join("modules/storage/module.contract");
    let standard = fs::read_to_string(&schema).unwrap();
    fs::write(&schema, standard.replace("removeFile", "erase")).unwrap();
    assert!(super::selected(dir).is_err());
}

/// The host keeps the files itself, so the build links no provider for them.
#[test]
fn seeded_an_app_with_account_files_keeps_its_record() {
    let app = files_app(&[]);
    let dir = app.path();
    let manifest = contract::Manifest::read(dir).unwrap();
    let action = BuildAction::LinkPath {
        core: true,
        out: None,
    };
    let (own, admitted) = admit(dir, &manifest, action, Options::development(true)).unwrap();
    assert!(own.account_files && !own.packages.selected());
    let plan = &admitted.compiled.unwrap().0 .0;
    let target = exact_module_schema::Target::Ios;
    let inspected = native_views::local::inspect(dir, plan, target).unwrap();
    assert!(inspected.implementations.contains_key("local/storage"));
    let receipt = own.packages.receipt.as_deref().expect("a record");
    let record: exact_module_schema::local::Release = serde_json::from_slice(receipt).unwrap();
    assert_eq!(record, inspected);
}

#[test]
fn ios_account_confirmation_and_chart_keep_the_partition() {
    let confirm = (
        "  action signOut:",
        "  action confirm:\n    showModal(\"confirm\")\n  action signOut:",
    );
    let modal = ("    column:", "    column:\n      dialog id=\"confirm\" role=\"alertdialog\" aria-label=\"Sign out?\":\n        button \"Continue\" press=signOut commandfor=\"confirm\" command=\"close\"\n      button \"Confirm\" press=confirm");
    let app = account_app_with(&[SVG[0], confirm, modal]);
    assert!(super::selected(app.path()).unwrap().is_some());
    let entry = app.path().join("app.contract");
    let compiled = contract::compile_path_collection_mapped(&entry).unwrap();
    super::super::origin::admit_ios_collection(&entry, compiled).unwrap();
}

#[test]
fn account_sharing_and_copy_use_the_current_mount() {
    let app = account_app_with(&[
        (
            "  action signOut:",
            r#"  action copy:
    copyText("Note")
  action sendNote:
    share(text="Note")
  action signOut:"#,
        ),
        (
            "    column:",
            r#"    column:
      button "Copy" press=copy
      button "Share" press=sendNote"#,
        ),
    ]);
    let path = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["packages"] = serde_json::json!([exact_pkg_clipboard::schema().package_id]);
    manifest["grants"] = serde_json::json!(["clipboard.write"]);
    fs::write(path, manifest.to_string()).unwrap();
    let collection =
        contract::compile_path_collection_mapped(&app.path().join("app.contract")).unwrap();
    let plan = collection.plan.plan();
    assert!(super::super::clipboard::select(plan, &manifest, false).unwrap());
    manifest["grants"] = serde_json::json!([]);
    assert!(super::super::clipboard::select(plan, &manifest, false).is_err());
    let mut commands = super::super::sharing::select(plan, false, true, false).unwrap();
    commands.origin = Some("exact_account_view_");
    let mut swift = String::new();
    super::super::sharing::emit(None, commands, &mut vec![], &mut String::new(), &mut swift);
    assert!(swift.contains("= exact_account_view_acknowledge_host_commands"));
    assert!(swift.contains("= exact_account_view_take_host_commands"));
}

#[test]
fn account_composition_selects_only_available_entries() {
    for (from, to, name) in [
        (
            "typeTitle(v: string)",
            "typeTitle(v: string, e: InputEvent)",
            "InputEvent",
        ),
        (
            "input=typeTitle",
            "compositionend=typeTitle",
            "compositionend",
        ),
        (
            "input=typeTitle",
            "input=typeTitle compositionstart=typeTitle",
            "compositionstart",
        ),
    ] {
        let app = account_app_with(&[(from, to)]);
        let error = super::selected(app.path()).unwrap_err();
        assert!(error.contains(name), "{error}");
    }
}

fn admit(
    dir: &Path,
    manifest: &contract::Manifest,
    action: BuildAction<'_>,
    options: Options,
) -> crate::Result<(core_product::Selected, admission::Admitted)> {
    admit_origin(dir, manifest, action, options, false)
}

/// Qualification requires a collection even when the app has no account.
pub(in crate::build) fn admit_origin(
    dir: &Path,
    manifest: &contract::Manifest,
    mut action: BuildAction<'_>,
    options: Options,
    qualify_origin: bool,
) -> crate::Result<(core_product::Selected, admission::Admitted)> {
    let mut own = core_product::Selected::of(&action);
    if !qualify_origin {
        assert!(own.is_core());
    }
    own.select_watch(&action, manifest).unwrap();
    let admitted = admission::admit(
        &mut own,
        &mut action,
        admission::Request {
            source: &dir.join("app.contract"),
            app_dir: dir,
            manifest,
            options,
            platform: catalogue::names(options.simulator).0,
            compile_only: false,
            qualify_origin,
            shared_host: false,
            resident: None,
            selected_canvas: None,
            given: &mut Default::default(),
            app_worlds: &mut BTreeMap::new(),
        },
    )?;
    Ok((own, admitted))
}

#[test]
fn a_build_by_path_admits_the_account_product_in_place_of_the_core() {
    let app = account_app(true);
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let admit = |manifest: &contract::Manifest, action: BuildAction<'_>, options: Options| {
        admit(app.path(), manifest, action, options)
            .map(|(own, admitted)| (own.is_core(), admitted.origin.unwrap().account.is_some()))
    };
    let path = || BuildAction::LinkPath {
        core: true,
        out: None,
    };
    for options in [Options::development(true), Options::release(false)] {
        assert_eq!(admit(&manifest, path(), options).unwrap(), (false, true));
    }
    // Only the core links the sender of a watch app's state.
    let mut synced = manifest.clone();
    synced.json["watch"] = serde_json::json!({
        "source": "watch.contract", "component": "Wrist", "sync": {"state": ["draft"]}
    });
    let refused = admit(&synced, path(), Options::development(true)).unwrap_err();
    assert!(refused.to_string().contains("remove watch.sync"));
    // The watch trial's phone app keeps the core, which has no collection.
    let trial = BuildAction::LinkSimulatorApp;
    let companion = admit(&manifest, trial, Options::release(true)).unwrap_err();
    assert!(companion.to_string().contains("does not yet carry"));

    let resident = resident::Resident::preflight("account", app.path()).unwrap_err();
    let resident = resident.to_string();
    let command = "`exact build ios --sdk simulator`";
    assert!(resident.contains(command), "{resident}");
}

#[test]
fn account_origin_keeps_the_authored_profile_photo() -> Result<()> {
    let app = account_app_with(&[
        (
            "component Notebook:",
            "routes nav:\n  tab home \"/\"\n  tab profile \"/profile\"\ncomponent Notebook:",
        ),
        (
            "  view:\n    column:",
            r#"  action pick(tab: string):
    nav = select(nav, tab)
  view:
    column:
      main:
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}`:
            text "Notes"
      row role="tablist":
        button role="tab" press=pick("home"):
          image "symbol:house" width=22 height=22
          text "Home"
        button role="tab" press=pick("profile"):
          image "https://example.org/me.png" width=22 height=22
          text "Profile""#,
        ),
    ]);
    let dir = app.path();
    let ((plan, _), origin) = origin::compile_for_build(
        None,
        &dir.join("app.contract"),
        origin::Target::Standalone(dir, false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )?;
    assert!(origin.as_ref().unwrap().account.is_some());
    assert!(exact_core_link::native_tabs(&plan, true).remote_icons);
    let mut own = core_product::Selected::of(&BuildAction::Link);
    own.configure_plan_providers(
        &plan,
        &serde_json::Value::Null,
        (false, false, origin.is_some()),
    )?;
    let hosts =
        swift_link::select_opt_in_hosts(&plan, dir, false, false, false, &mut Vec::new(), &own)?;
    assert!(!hosts.remote_tab_icons && !hosts.native_tab_bar);
    Ok(())
}

#[path = "account_archive_tests.rs"]
mod account_archive;
