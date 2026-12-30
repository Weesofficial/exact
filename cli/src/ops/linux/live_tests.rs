use super::*;

const WORKSPACE: &str = "[workspace]\nmembers = [\"app/data\"]\n[workspace.dependencies]\nexact-data-seam = { path = \"sdk/data/seam\" }\ncurve = \"1\"\n";

/// An app in a workspace, whose SDK is absent.
fn app(dir: &Path) {
    let file = |path: &str, text: &str| file(dir, path, text);
    file("Cargo.toml", WORKSPACE);
    file(
        "app/logic/Cargo.toml",
        "[package]\nname = \"app-logic\"\n[lib]\ncrate-type = [\"cdylib\"]\n[dependencies]\napp-data = { path = \"../data\" }\nexact-logic-abi = { path = \"../../sdk/logic/abi\" }\n",
    );
    file(
        "app/logic/src/lib.rs",
        "exact_logic_abi::export!(app_data::Feeds, app_data::Feeds);",
    );
    file("app/data/src/lib.rs", "");
    file(
        "app/app.contract",
        "component App:\n  resource total = twice(1) as shape number\n  view:\n    text total.toString()\n",
    );
    file(
        "app/app.json",
        r#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"app-logic"}}}"#,
    );
    file("app/data/Cargo.toml", PLAIN);
}

const PLAIN: &str = "[package]\nname = \"app-data\"\n[dependencies]\nexact-data-seam = { path = \"../../sdk/data/seam\" }\n";

fn file(dir: &Path, path: &str, text: &str) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn seeded_only_a_data_crate_with_inputs_of_its_own_brings_a_lock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("app");
    app(dir.path());
    let file = |path: &str, text: &str| file(dir.path(), path, text);
    let read = || {
        let input = selection(&root, "app-logic")?;
        Ok::<_, String>((input.supply, lock(&input)?))
    };
    // The lock that `cargo test` leaves decides nothing here.
    file("Cargo.lock", "version = 4\n");
    assert_eq!(read().unwrap(), (Supply::Sdk, None));
    let sha256 = exact_delivery::encode_hex(Sha256::digest("version = 4\n").into());
    let own = (Supply::SdkAndApp, Some(sha256));

    let shared = "exact-data-seam.workspace = true\n";
    let inherited = PLAIN.replace(
        "exact-data-seam = { path = \"../../sdk/data/seam\" }\n",
        shared,
    );
    for text in [
        inherited.clone(),
        format!("{inherited}curve.workspace = true\n"),
        format!("{PLAIN}[dev-dependencies]\ncurve = \"1\"\n"),
        PLAIN.replace("[dependencies]", "edition.workspace = true\n[dependencies]"),
        format!("{PLAIN}[lints]\nworkspace = true\n"),
        format!("{PLAIN}[patch.crates-io]\ncurve = {{ path = \"curve\" }}\n"),
    ] {
        file("app/data/Cargo.toml", &text);
        assert_eq!(read().unwrap(), own, "{text}");
    }
    file("app/data/Cargo.toml", PLAIN);
    for extra in ["app/data/build.rs", ".cargo/config.toml"] {
        file(extra, "");
        assert_eq!(read().unwrap(), own, "{extra}");
        fs::remove_file(dir.path().join(extra)).unwrap();
    }
    let patch = "[patch.crates-io]\ncurve = { path = \"curve\" }\n";
    file("Cargo.toml", &format!("{WORKSPACE}{patch}"));
    assert_eq!(read().unwrap(), own, "{patch}");
    file("Cargo.toml", WORKSPACE);
    let named = "[package.metadata.exact]\ndata-source = \"Feeds\"\n";
    file("app/data/Cargo.toml", &format!("{PLAIN}{named}"));
    assert_eq!(read().unwrap(), (Supply::Sdk, None));

    // The build of a drawing writes the manifest of a plain data crate.
    let export = fs::read_to_string(root.join("logic/src/lib.rs")).unwrap();
    for (drawing, edition, supply) in [
        (false, "2024", Supply::Sdk),
        (true, "2021", Supply::Sdk),
        (true, "2024", Supply::SdkAndApp),
    ] {
        let draws = "exact_logic_abi::export_draw!(app_data::Feeds);";
        let draws = if drawing { draws } else { "" };
        file("app/logic/src/lib.rs", &format!("{export}{draws}"));
        let edition = format!("edition = \"{edition}\"\n[dependencies]");
        file(
            "app/data/Cargo.toml",
            &PLAIN.replace("[dependencies]", &edition),
        );
        assert_eq!(read().unwrap().0, supply, "{drawing} {edition}");
    }

    for (text, reason) in [
        (PLAIN.replace("../../sdk/", "../../other/"), "one Rust SDK"),
        (PLAIN.replace("exact-data-seam", "seam"), "exact-data-seam"),
        (
            format!("{PLAIN}[package.metadata.exact]\ndata-source = \"Other\"\n"),
            "data-source",
        ),
    ] {
        file("app/data/Cargo.toml", &text);
        let refused = read().unwrap_err();
        assert!(refused.contains(reason), "{refused}");
    }
}

#[test]
fn seeded_a_worker_names_the_lock_it_was_built_from() {
    let dir = tempfile::tempdir().unwrap();
    let receipt = |place: &str| {
        let root = dir.path().join(place);
        app(&root);
        file(&root, "app/data/build.rs", "");
        file(&root, "Cargo.lock", "version = 4\n");
        let root = root.join("app");
        let (app, _, _) = super::super::compile(&root, false, None).unwrap();
        (root, app)
    };
    let ((root, app), (_, copy)) = (receipt("one"), receipt("two/deeper"));
    let lock = |app| api::live::receipt(app).unwrap().app_lock.clone();
    assert!(lock(&app).is_some());
    assert_eq!(lock(&app), lock(&copy));

    check_lock(&root, &app).unwrap();
    file(&root, "../Cargo.lock", "version = 4\n# newer\n");
    let refused = check_lock(&root, &app).unwrap_err();
    assert!(refused.contains("Cargo.lock changed"), "{refused}");
    // A lock beside the crate comes before the one of a workspace that does not have it.
    file(&root, "../Cargo.toml", "[workspace]\nmembers = []\n");
    file(&root, "../Cargo.lock", "");
    file(&root, "data/Cargo.lock", "version = 4\n");
    let manifest = format!("{PLAIN}[workspace]\n");
    file(&root, "data/Cargo.toml", &manifest);
    check_lock(&root, &app).unwrap();
}

#[test]
fn seeded_an_edit_outside_the_app_that_decides_its_worker_builds_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = |path: &str, text: &str| file(dir.path(), path, text);
    app(dir.path());
    file("Cargo.toml", "[workspace]\nexclude = [\"sdk\"]\n");
    file("sdk/Cargo.toml", "[workspace]\n");
    file("sdk/Cargo.lock", "version = 4\n");
    let package = |name: &str| format!("[package]\nname = \"{name}\"\n");
    for (folder, name) in [
        ("sdk/engine/carrier", "exact-engine-carrier"),
        ("sdk/data/seam", "exact-data-seam"),
        ("clock", "clock"),
    ] {
        file(&format!("{folder}/Cargo.toml"), &package(name));
        file(&format!("{folder}/src/lib.rs"), "");
    }
    let root = dir.path().join("app");
    let mut watch = super::super::watch(&root);
    let builds = |watch: &mut InputWatch| {
        let mut builds = 0;
        watch.rebuild(false, |_| builds += 1);
        builds
    };
    // The SDK alone builds this crate.
    file("clock/src/lib.rs", "// one\n");
    assert_eq!(builds(&mut watch), 0);
    let clock = "clock = { path = \"../../clock\" }\n";
    file("app/data/Cargo.toml", &format!("{PLAIN}{clock}"));
    assert_eq!(builds(&mut watch), 1);
    for (path, text, expected) in [
        ("clock/src/lib.rs", "mod hour;\n", 1),
        ("clock/src/hour.rs", "", 1),
        ("clock/target/clock.d", "", 0),
        ("notes.txt", "", 0),
        ("clock/Cargo.toml", "[package", 1),
        ("clock/Cargo.toml", "[package]\nname = \"clock\"\n", 1),
        ("Cargo.lock", "version = 4\n", 1),
        ("depth.txt", "10\n", 0),
    ] {
        file(path, text);
        assert_eq!(builds(&mut watch), expected, "{path}");
    }
    // Cargo tells after a build which other files a build script read.
    let depth = BTreeSet::from([dir.path().join("depth.txt")]);
    watch.built(depth.clone());
    assert_eq!(builds(&mut watch), 1, "saved during the build");
    watch.built(depth);
    assert_eq!(builds(&mut watch), 0);
    file("depth.txt", "125\n");
    assert_eq!(builds(&mut watch), 1);
    file("app/data/Cargo.toml", PLAIN);
    watch.built(BTreeSet::new());
    assert_eq!(builds(&mut watch), 1);
    file("clock/src/lib.rs", "");
    assert_eq!(builds(&mut watch), 0);
}

#[cfg(unix)]
#[test]
fn seeded_a_drawing_names_the_sdk_as_its_data_crate_does() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path().canonicalize().unwrap();
    app(&top);
    // This configuration keeps the data crate in its place.
    file(&top, "app/.cargo/config.toml", "");
    fs::create_dir(top.join("real")).unwrap();
    std::os::unix::fs::symlink("real", top.join("sdk")).unwrap();
    let selected = selection(&top.join("app"), "app-logic").unwrap();
    let (out, real) = (top.join("out"), top.join("real"));
    super::super::drawing::workspace(&out, &real, &selected, &Default::default(), "", false)
        .unwrap();
    for manifest in ["Cargo.toml", "projector/Cargo.toml"] {
        let text = fs::read_to_string(out.join(manifest)).unwrap();
        let named = text.contains(top.join("sdk/host/linux").to_str().unwrap());
        assert!(named && !text.contains(real.to_str().unwrap()), "{text}");
    }
}

#[test]
fn a_worker_whose_source_keeps_a_secret_needs_a_presenter_that_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let grants = |text: &str| {
        let source = format!("fn grants(&self) -> &str {{\n    {text}\n}}\n");
        file(&root, "data/src/lib.rs", &source);
        let mut product = api::live::describe(&root, &plan, false, "app-logic").unwrap();
        pin(&root, &mut product).map(|()| product)
    };
    let keeps = grants("\"net.fetch https://example.com\\nsecret.keep token\"").unwrap();
    assert_eq!(api::live::grants(&keeps), "secret.keep token");
    let needs = super::super::parts(&keeps, &plan);
    assert!(needs.contains(&(api::live::SECRETS, api::live::SECRETS_REPAIR)));
    let plain = grants("\"\"").unwrap();
    assert!(super::super::parts(&plain, &plan).is_empty());
    assert!(refuse_grants(&root).is_ok());
    assert!(grants("GRANTS").unwrap_err().contains("one string"));
    grants("\"secret.keep token\"").unwrap();
    let refused = refuse_grants(&root).unwrap_err();
    assert!(refused.contains("secret.keep token"), "{refused}");
    assert!(!refused.contains("module") && !refused.contains("clipboard"));
}
