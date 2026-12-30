use super::*;
use serde_json::json;

const METER: &str = "meter_view::Meter";

fn rows(manifest: serde_json::Value) -> std::result::Result<Rows, String> {
    publication::worlds(&manifest).map_err(|e| e.to_string())
}
fn meter() -> Rows {
    BTreeMap::from([("meter".into(), METER.into())])
}
fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(name).tempdir().unwrap()
}

#[test]
fn app_json_names_each_drawer_once() {
    let both = json!({"surfaces": {"meter": METER}, "worlds": {"garden": "exact-game-greybox"}});
    let both = rows(both).unwrap();
    let is_drawer: Vec<_> = both.values().map(|row| drawer(row).is_some()).collect();
    assert_eq!(is_drawer, [false, true]);
    for (manifest, why) in [
        (
            json!({"surfaces": {"terminal": METER}, "worlds": {"terminal": "exact-game-greybox"}}),
            r#""terminal" is in "surfaces" and in "worlds". Keep one."#,
        ),
        (
            json!({"surfaces": {"meter": "meter-view"}}),
            "surfaces.meter must name a crate and its type, such as meter_view::Meter",
        ),
        (
            json!({"surfaces": {"meter": "meter_view::Meter()"}}),
            "surfaces.meter must name a crate and its type, such as meter_view::Meter",
        ),
        (
            json!({"worlds": {"meter": METER}}),
            "worlds.meter names a Rust type. Move it to surfaces.",
        ),
    ] {
        assert_eq!(rows(manifest).unwrap_err(), why);
    }
    let two_fingers =
        json!({"surfaces": {"meter": METER}, "apple": {"twoFingerWorlds": ["meter"]}});
    assert!(check_worlds(Path::new("."), &two_fingers).is_err());
}

#[test]
fn a_canvas_needs_a_declared_drawer_and_only_a_surface_raises_errors() {
    let refusals = |canvas: &str, rows: &Rows| {
        let source = format!(
            "component App:\n  state why = \"\"\n  action failed(reason: string):\n    why = reason\n  view:\n    column:\n      canvas surface={canvas} width=9 height=9\n      text why\n"
        );
        canvas_refusals(&contract::compile(&source).unwrap(), rows)
    };
    assert_eq!(refusals("meter()", &meter()), [""; 0]);
    assert_eq!(
        refusals("terminal()", &meter()),
        ["surface \"terminal\" has no drawer. Name its Rust type under \"surfaces\" in app.json."]
    );
    assert_eq!(refusals("meter(level=1) error=failed", &meter()), [""; 0]);
    let worlds = BTreeMap::from([("garden".into(), "exact-game-greybox".into())]);
    assert_eq!(refusals("terminal()", &worlds), [""; 0]);
    assert_eq!(refusals("meter(a=color(\"red\"))", &meter()), [""; 0]);
    for name in ["garden", "terminal"] {
        assert_eq!(
            refusals(&format!("{name}() error=failed"), &worlds),
            [format!(
                "surface {name:?} raises no error. Remove error= from its canvas."
            )]
        );
    }
    let garden = "surface \"garden\" is a game, which takes no arguments. Write surface=garden(), and send each value with postMessage(text, \"garden\").";
    assert_eq!(refusals("garden()", &worlds), [""; 0]);
    assert_eq!(refusals("garden(seed=7)", &worlds), [garden]);
    assert_eq!(refusals("garden(a=color(\"red\"))", &worlds), [garden]);
    // The app's Rust data can draw a canvas that no row names, and that one takes arguments.
    assert_eq!(refusals("terminal(size=7)", &worlds), [""; 0]);
    assert_eq!(
        refusals("terminal(a=color(\"red\"))", &worlds),
        [contract::surfaces::takes_no_colour("terminal")]
    );
    let mut both = meter();
    both.extend(worlds);
    assert_eq!(refusals("garden(seed=7)", &both), [garden]);
    assert_eq!(refusals("meter(level=1)", &both), [""; 0]);
}

/// The manifest and the rows of the table that the build writes.
fn table(app: &Path, out: &Path, rows: &Rows) -> (toml::Value, String) {
    let manifest = super::world::table_crate(&root(), app, rows, out).unwrap();
    let doc: toml::Value = toml::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
    let source = fs::read_to_string(manifest.with_file_name("lib.rs")).unwrap();
    (doc, source)
}

#[test]
fn a_table_of_surfaces_links_no_game_session() {
    let out = scratch("surface-table");
    let app = Path::new("../../apps/surface-meter");
    let (doc, source) = table(app, out.path(), &meter());
    let world = &doc["dependencies"]["exact-apple-world"];
    for entry in [world, &doc["dependencies"]["meter-view"]] {
        assert!(Path::new(entry["path"].as_str().unwrap()).is_absolute());
    }
    assert_eq!(world["default-features"], false.into());
    assert_eq!(world["features"], vec!["surface"].into());
    let release = |doc: &toml::Value| doc["profile"]["release"].get("lto").cloned();
    assert_eq!(release(&doc), Some("fat".into()));
    let row = "    ;\n    \"meter\" => meter_view::Meter => include_bytes!(\"surface-0.shaders\") => include!(\"surface-fonts.rs\"),\n";
    assert!(source.contains(row), "{source}");

    let mut both = meter();
    both.insert("garden".into(), "exact-game-greybox".into());
    let (doc, source) = table(app, out.path(), &both);
    let world = &doc["dependencies"]["exact-apple-world"];
    assert!(
        world.get("default-features").is_none(),
        "a world uses its session"
    );
    assert_eq!(release(&doc), None);
    assert!(source.contains("surface-1.shaders"), "{source}");
}

#[test]
fn a_turn_passes_arguments_before_the_messages_that_it_posts() {
    let hooks = |surfaces| {
        let mut out = String::new();
        super::world::emit_swift_hooks(&mut out, true, "", &[], surfaces);
        out
    };
    let with = hooks(true);
    let (_, surface) = with
        .split_once("if let view = world as? SurfaceView {")
        .unwrap();
    let attach = surface.find("view.attach(to: self, id)").unwrap();
    assert!(surface[..attach].contains("view.isOpaque = false"));
    let turned = with.find("as? SurfaceView)?.turned()").unwrap();
    assert!(turned < with.find("exact_session_take_surface_message").unwrap());
    assert!(!hooks(false).contains("SurfaceView"));
}

#[test]
fn a_game_beside_a_surface_keeps_its_world_view() {
    let rows = [("garden", "exact-game-greybox"), ("meter", METER)];
    let rows = rows.map(|(name, row)| (name.into(), row.into()));
    let selector = drawn_selector(&BTreeMap::from(rows));
    assert!(selector.contains(r#"{ ["meter"].contains(name) }"#));
    let hooks = super::swift_hooks::SwiftHooks {
        worlds: true,
        surfaces: true,
        world_selector: selector,
        ..Default::default()
    };
    let mut out = String::new();
    hooks.emit(&mut out);
    let choice = "drawsSurface(worldSurface(snapshot?.row(id, .site))) ? SurfaceView.self : WorldView.self }";
    assert!(out.contains(choice), "{out}");
    assert!(out.contains("func isSpokenSurface("));
}

#[cfg(unix)]
#[test]
fn a_linked_checkout_keeps_the_path_that_the_surface_crate_uses() {
    let app = scratch("surface-engine");
    let krate = app.path().join("terminal");
    fs::create_dir(&krate).unwrap();
    std::os::unix::fs::symlink(root(), app.path().join("engine")).unwrap();
    let listed = "[dependencies]\nterminal-view = { path = \"terminal\" }\n";
    fs::write(app.path().join("Cargo.toml"), listed).unwrap();
    let own = "[package]\nname = \"terminal-view\"\n[dependencies]\nexact-gpu-surface = { path = \"../engine/gpu/surface\" }\n";
    fs::write(krate.join("Cargo.toml"), own).unwrap();
    let rows = BTreeMap::from([("terminal".into(), "terminal_view::Terminal".into())]);
    let (doc, _) = table(app.path(), app.path(), &rows);
    let dependencies = &doc["dependencies"];
    let path = dependencies["exact-apple-world"]["path"].as_str().unwrap();
    assert!(path.ends_with("engine/apple/world"), "{path}");
    assert_eq!(
        dependencies["terminal-view"]["path"].as_str(),
        krate.to_str()
    );
}

/// Bakes a surface whose crate asks a registry for a package that only the app's patch has,
/// and refuses it for a canvas that passes another argument.
#[test]
#[ignore = "builds the shader baker"]
fn a_bake_uses_the_patches_of_the_app() {
    let scratch = scratch("surface-patch");
    let app = scratch.path().canonicalize().unwrap();
    let write = |file: &str, text: &str| {
        let file = app.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    write("src/lib.rs", "");
    write("Cargo.toml", "[package]\nname = \"terminal\"\n[dependencies]\nterminal-view = { path = \"view\" }\n[patch.crates-io]\nexact-only-patched = { path = \"patched\" }\n");
    write(
        "patched/Cargo.toml",
        "[package]\nname = \"exact-only-patched\"\nversion = \"0.1.0\"\n",
    );
    write("patched/src/lib.rs", "");
    let surface = root().join("gpu/surface");
    write("view/Cargo.toml", &format!("[package]\nname = \"terminal-view\"\nedition = \"2024\"\n[dependencies]\nexact-only-patched = \"0.1\"\nexact-gpu-surface = {{ path = {surface:?} }}\n"));
    write(
        "view/src/lib.rs",
        "use exact_gpu_surface::*;
use exact_only_patched as _;
pub struct Terminal;
impl Surface for Terminal {
    const ARGS: &'static [Arg] = &[Arg::number(\"font\")];
    const PIPELINES: &'static [Pipeline] = &[];
    fn new(_cx: &mut Cx) -> Result<Self, Refusal> { Ok(Self) }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> { Ok(()) }
    fn draw(&mut self, _view: &View, _gpu: &mut Gpu<'_>) -> Result<Next, Refusal> { Ok(Next::Rest) }
}
",
    );
    let rows = BTreeMap::from([("terminal".into(), "terminal_view::Terminal".into())]);
    let dirs = BTreeMap::from([("terminal".into(), app.join("view"))]);
    let manifest = super::world::table_crate(&root(), &app, &rows, &app).unwrap();
    let lock = manifest.with_file_name("Cargo.lock");
    let out = manifest.parent().unwrap();
    let bake = |argument: &str| {
        let call = vec![(argument.into(), "number".into())];
        let given = Given {
            calls: Calls::from([("terminal".into(), [call].into())]),
            ..Given::default()
        };
        bake(&root(), (&rows, &given), &dirs, Some(&lock), "macos", out).map_err(|e| e.to_string())
    };
    assert_eq!(bake("font").unwrap().len(), 1);
    let why = "surface terminal takes font, not fnt.";
    assert_eq!(bake("fnt").unwrap_err(), why);
}

/// Runs Cargo on a crate that uses a name only a device has.
#[test]
#[ignore = "builds the shader baker"]
fn a_crate_that_does_not_build_here_is_refused_by_name() {
    let app = scratch("surface-host");
    let surface = root().join("gpu/surface");
    let own = format!("[package]\nname = \"terminal-view\"\nedition = \"2024\"\n[dependencies]\nexact-gpu-surface = {{ path = {surface:?} }}\n");
    fs::write(app.path().join("Cargo.toml"), own).unwrap();
    fs::create_dir(app.path().join("src")).unwrap();
    fs::write(app.path().join("src/lib.rs"), "use uikit_only::View;\n").unwrap();
    let rows = BTreeMap::from([("terminal".into(), "terminal_view::Terminal".into())]);
    let dirs = BTreeMap::from([("terminal".into(), app.path().to_path_buf())]);
    let manifest = super::world::table_crate(&root(), app.path(), &rows, app.path()).unwrap();
    let lock = manifest.with_file_name("Cargo.lock");
    let out = manifest.parent().unwrap();
    let rows = (&rows, &Given::default());
    let why = bake(&root(), rows, &dirs, Some(&lock), "macos", out).unwrap_err();
    assert_eq!(why.to_string(), "terminal_view must also build on this machine, which bakes its shaders. Move device-only dependencies under [target.…dependencies].");
}

/// The types come from the compiler, for each place that uses a component.
#[test]
fn each_canvas_that_names_a_surface_is_one_call_with_its_types() {
    let app = scratch("surface-calls");
    let source = r#"component App:
  state size = 12
  state name = "thin"
  view:
    column:
      Terminal(font=size)
      Terminal(font=14)
      canvas surface=terminal(font=name, frame=name, on=size > 3) width=9 height=9
      canvas surface=meter() width=9 height=9

component Terminal(font: number):
  view:
    canvas surface=terminal(font=font, frame="thin") width=9 height=9
"#;
    let entry = app.path().join("app.contract");
    fs::write(&entry, source).unwrap();
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&entry, "ios")
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, map) = &compiled else {
        panic!("a plan")
    };
    let call = |args: &[(&str, &str)]| -> Vec<(String, String)> {
        let args = args
            .iter()
            .map(|(name, kind)| (name.to_string(), kind.to_string()));
        args.collect()
    };
    let (font, frame) = (("font", "number"), ("frame", "string"));
    let terminal = [
        call(&[font, frame]),
        call(&[("font", "string"), frame, ("on", "boolean")]),
    ];
    let expected = Calls::from([
        ("meter".into(), [call(&[])].into()),
        ("terminal".into(), terminal.into()),
    ]);
    assert_eq!(map.surface_calls(plan), expected);
}

#[test]
fn an_app_that_hears_only_its_surface_links_the_native_events() {
    let plan = contract::compile(
        r#"component App:
  state said = ""
  action heard(message: string):
    said = message
  view:
    canvas surface=terminal() message=heard width=9 height=9
"#,
    )
    .unwrap();
    let hooks = super::swift_hooks::SwiftHooks {
        surface_events: hears_surfaces(&plan),
        ..Default::default()
    };
    assert!(!crate::selection::native_hints(&plan) && hooks.needs_native_hints(&plan));
    // A canvas without listeners can be the only view in an app with no native events.
    let silent = swift_hooks(
        "WorldView",
        false,
        false,
        false,
        false,
        "true",
        "send(kind)",
    );
    assert!(!silent.contains("SceneNativeEvent") && !silent.contains("send(kind)"));
}

#[test]
fn a_surface_is_given_each_face_that_the_contract_declares() {
    let app = scratch("surface-fonts");
    let assets = app.path().join("assets/fonts");
    fs::create_dir_all(&assets).unwrap();
    for name in ["Mono.ttf", "Mono-Italic.ttf"] {
        let font = root().join("layout/corpus/data/flow-square.ttf");
        fs::copy(font, assets.join(name)).unwrap();
    }
    let source = r#"font "Term":
  100 900 = "assets/fonts/Mono.ttf"
  400 italic = "assets/fonts/Mono-Italic.ttf"

component App:
  view:
    canvas surface=terminal() width=9 height=9
"#;
    let entry = app.path().join("app.contract");
    fs::write(&entry, source).unwrap();
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&entry, "ios")
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, map) = &compiled else {
        panic!("a plan")
    };
    let face = |source: &str, weights: [u16; 2], italic: bool| {
        format!("    exact_apple_world::surface::Face {{ family: \"Term\", source: \"assets/fonts/{source}\", weights: {weights:?}, italic: {italic} }},\n")
    };
    let expected = [
        face("Mono.ttf", [100, 900], false),
        face("Mono-Italic.ttf", [400, 400], true),
    ];
    assert_eq!(given(plan, map).fonts, expected.concat());
}

#[test]
fn a_record_keeps_a_name_with_a_space_whole() {
    let record = "/out/lib.so: /app/src/lib.rs /my\\ app/bar.wgsl\n";
    let files: Vec<_> = super::sources(record).collect();
    assert_eq!(
        files,
        ["/app/src/lib.rs", "/my app/bar.wgsl"].map(Into::<PathBuf>::into)
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "boots an iOS Simulator and runs the generated surface hooks"]
fn surface_tint_and_appearance() {
    let dir = scratch("surface-colour");
    let sim = crate::simulator::Simulator::fresh_named("d2a-surface-colour-rest").unwrap();
    let source = include_str!("../../tests/SurfaceColour.swift")
        .replace("// Palette", &surface_palette(false, true, true));
    let main = dir.path().join("main.swift");
    let probe = dir.path().join("probe");
    for (hook, expected) in [(TRAITS, 0xabcdef_ffu32), ("", 0x123456_ff)] {
        fs::write(&main, source.replace("// Appearance", hook)).unwrap();
        assert!(std::process::Command::new("xcrun")
            .args([
                "--sdk",
                "iphonesimulator",
                "swiftc",
                "-target",
                "arm64-apple-ios17.0-simulator"
            ])
            .arg(&main)
            .arg("-o")
            .arg(&probe)
            .status()
            .unwrap()
            .success());
        let output = sim.run_probe(&probe).unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            expected.to_string()
        );
    }
}

#[test]
fn only_a_surface_that_can_take_text_links_the_editor() {
    for (attributes, expected) in [
        ("", false),
        ("inputmode=\"text\"", false),
        ("surface=meter()", false),
        ("surface=meter() inputmode=\"none\"", false),
        ("surface=meter() inputmode=\"text\"", true),
        (
            "surface=meter() inputmode=(typing ? \"text\" : \"none\")",
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state typing = false\n  view:\n    canvas {attributes} width=40 height=30\n"
        )).unwrap();
        assert_eq!(surface_editor(&plan), expected, "{attributes}");
    }
}
