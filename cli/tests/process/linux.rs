use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn seeded_the_presenter_must_verify_a_package_that_an_older_one_refuses() {
    use exact_linux_api::Provider::{Commands, Plain, Sends};
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.counter","name":"Counter"}}"#,
    )
    .unwrap();
    let build = |source: &str| {
        fs::write(root.join("app.contract"), source).unwrap();
        let output = Command::new(&cli)
            .current_dir(root)
            .args(["build", "linux", "--json"])
            .output()
            .unwrap();
        let reply = String::from_utf8(output.stdout).unwrap();
        (output.status.success(), reply)
    };
    let counter = "component App:\n  state n = 0\n  view:\n    text `${n}`\n";
    let draft = r#"component App:
  state formats = ""
  action remember(s: MarkdownSelection):
    formats = s.formats
  view:
    column:
      textarea aria-label="Draft" value="**a**" markup="markdown"
      text formats
"#;
    let search = r#"source found(query: string) -> string:
  url "https://example.com/search"
  method "POST"
  body json
component App:
  mutation kept as shape string
  view:
    text "Search"
"#;
    for (provider, source, before, after) in [
        (Plain, counter, "n = 0", "n = 0 persist"),
        (
            Commands,
            draft,
            r#"="markdown""#,
            r#"="markdown" select=remember"#,
        ),
        (
            Sends,
            search,
            "mutation kept as",
            "resource kept = found(\"cats\") as",
        ),
    ] {
        let presenter = root.join(provider.runner());
        let script = format!(
            r#"#!/bin/sh
case "$1" in
    --protocol) echo '{}' ;;
    --verify) echo 'incompatible package' >&2; exit 1 ;;
    *) exit 2 ;;
esac
"#,
            provider.protocol()
        );
        fs::write(&presenter, script).unwrap();
        fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
        let (built, reply) = build(source);
        assert!(built, "{reply}");
        let (built, reply) = build(&source.replace(before, after));
        assert!(!built, "{reply}");
        assert!(reply.contains("incompatible package"), "{reply}");
    }
}

#[test]
fn seeded_an_optional_part_needs_a_presenter_that_links_it() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    let app = r#"{"app":{"id":"org.example.parts","name":"Parts"}}"#;
    fs::write(root.join("app.json"), app).unwrap();
    let commands = exact_linux_api::Provider::Commands;
    let build = |provider: exact_linux_api::Provider, view: &str, answer: &str| {
        let script = format!("#!/bin/sh\necho '{}{answer}'\n", provider.protocol());
        let presenter = root.join(provider.runner());
        fs::write(&presenter, script).unwrap();
        fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
        let source = format!("component App:\n  view:\n    column:\n      {view}\n");
        let source = match view.contains("countdown") {
            true => source
                .replace(
                    "component",
                    "source due() -> string:\n  url \"https://a.test/\"\ncomponent",
                )
                .replace("  view", "  resource next = due() as shape string\n  view"),
            false => source,
        };
        let source = match view.contains("screen.") {
            true => source
                .replace(
                    "component",
                    "type Screen = { orientationAngle: number }\ncomponent",
                )
                .replace(
                    "  view:",
                    "  resource screen = exactViewport() as shape Screen\n  view:",
                ),
            false => source,
        };
        fs::write(root.join("app.contract"), source).unwrap();
        let output = Command::new(&cli)
            .current_dir(root)
            .args(["build", "linux", "--json"])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let desktop = exact_linux_api::Provider::Plain;
    let file = r#"button "Away" -exact-menu="file""#;
    let status = r#"button "Away" -exact-menu="status""#;
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/clip.mp4"), "clip").unwrap();
    let video = r#"video "assets/clip.mp4" width=320 height=180"#;
    let canvas = r#"canvas surface=meter width=100 height=40"#;
    let page = r#"iframe "https://example.invalid/" sandbox="" height=200"#;
    let reads = exact_linux_api::Provider::Reads;
    let countdown = r#"time datetime=1700000300000 format="countdown""#;
    let turned = r#"text `${screen.orientationAngle}`"#;
    for (provider, view, answer) in [
        (desktop, turned, "+orientation"),
        (reads, countdown, "+clock"),
        (commands, file, ""),
        (commands, file, "+tray+reader"),
        (commands, status, "+tray"),
        (commands, status, "+tray+reader"),
        (desktop, page, "+reader"),
        (desktop, page, "+tray+reader"),
        (desktop, video, "+reader+video"),
    ] {
        let reply = build(provider, view, answer);
        assert!(reply.contains(provider.runner()), "{reply}");
        assert!(!reply.contains("Cargo feature"), "{reply}");
    }
    for (provider, view, answer, feature) in [
        (commands, status, "", "`tray`"),
        (commands, status, "+reader", "`tray`"),
        (reads, countdown, "+tray", "`wall-clock`"),
        (desktop, page, "", "`reader`"),
        (desktop, turned, "+tray", "`orientation`"),
        (desktop, page, "+tray", "`reader`"),
        (desktop, video, "+reader", "`videos`"),
        (desktop, canvas, "+tray+reader", "`surfaces`"),
    ] {
        let rows = if view == canvas {
            r#","surfaces":{"meter":"meter::Meter"}"#
        } else {
            ""
        };
        let app = format!("{}{rows}}}", &app[..app.len() - 1]);
        fs::write(root.join("app.json"), app).unwrap();
        let refused = build(provider, view, answer);
        let repair = format!("Install it again with the {feature} Cargo feature");
        assert!(refused.contains(&repair), "{refused}");
    }
}

#[test]
fn seeded_a_package_holds_its_videos_and_names_the_libraries_of_its_presenter() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    let app = r#"{"app":{"id":"org.example.clip","name":"Clip"}}"#;
    fs::write(root.join("app.json"), app).unwrap();
    let file = "assets/moves/clip.mp4";
    fs::create_dir_all(root.join("assets/moves")).unwrap();
    fs::write(root.join(file), "clip").unwrap();
    let desktop = exact_linux_api::Provider::Plain;
    let library = "libgstreamer-plugins-base1.0-0";
    let video = format!("video \"{file}\" width=320 height=180");
    let stream = r#"video "https://example.com/clip.m3u8" width=320 height=180"#;
    for (number, view, part, links, plays) in [
        (0, video.as_str(), "+video", true, true),
        (1, r#"text "Hello""#, "+video", true, false),
        (2, r#"text "Hello""#, "", false, false),
        (3, stream, "+video", true, true),
    ] {
        let held = plays && view != stream;
        let presenter = root.join(desktop.runner());
        let script = format!("#!/bin/sh\necho '{}{part}'\n", desktop.protocol());
        fs::write(&presenter, script).unwrap();
        fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
        let source = format!("component App:\n  view:\n    column:\n      {view}\n");
        fs::write(root.join("app.contract"), source).unwrap();
        let output = Command::new(&cli)
            .current_dir(root)
            .args(["build", "linux", "--release", "--json"])
            .output()
            .unwrap();
        let reply: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{reply}");
        let result = &reply["result"];
        let bundle = std::path::Path::new(result["bundle"].as_str().unwrap());
        let open = root.join(format!("open-{number}"));
        let mut unpack = Command::new("dpkg-deb");
        let package = result["debian_package"].as_str().unwrap();
        let unpack = unpack.arg("--raw-extract").arg(package).arg(&open).status();
        assert!(unpack.unwrap().success());
        for folder in [bundle, &open.join("usr/lib/org.example.clip")] {
            let copy = fs::read_to_string(folder.join(file)).ok();
            assert_eq!(copy.as_deref(), held.then_some("clip"), "{folder:?}");
        }
        let control = fs::read_to_string(open.join("DEBIAN/control")).unwrap();
        let depends = control.lines().find_map(|l| l.strip_prefix("Depends: "));
        let depends = depends.unwrap();
        assert_eq!(depends.matches(library).count(), usize::from(links));
        for codecs in ["gstreamer1.0-plugins-good", "gstreamer1.0-libav"] {
            assert_eq!(depends.contains(codecs), plays, "{depends}");
        }
        for stream_only in ["gstreamer1.0-plugins-bad", "ca-certificates"] {
            assert_eq!(depends.contains(stream_only), view == stream, "{depends}");
        }
        assert_eq!(result["host"]["debian_depends"], depends);
    }
}

#[test]
fn a_presenter_that_lacks_an_event_is_refused() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    let app = r#"{"app":{"id":"org.example.import","name":"Import"}}"#;
    fs::write(root.join("app.json"), app).unwrap();
    let source = r#"component App:
  state problem = ""
  action failed(message: string):
    problem = message
  view:
    column:
      input type="file" error=failed aria-label="Import"
      text problem
"#;
    fs::write(root.join("app.contract"), source).unwrap();
    let commands = exact_linux_api::Provider::Commands;
    let current = commands.protocol();
    let word = current.split('/').nth(1).unwrap();
    let build = |protocol: &str| {
        let presenter = root.join(commands.runner());
        fs::write(&presenter, format!("#!/bin/sh\necho '{protocol}'\n")).unwrap();
        fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
        let output = Command::new(&cli)
            .current_dir(root)
            .args(["build", "linux", "--json"])
            .output()
            .unwrap();
        let reply = String::from_utf8(output.stdout).unwrap();
        (output.status.success(), reply)
    };
    let (built, reply) = build(&current);
    assert!(built, "{reply}");
    // The last presenters without a failed import, without `beforeunload` and without the turn of
    // the display.
    for old in ["gtk4-v17", "gtk4-v20", "gtk4-v21"] {
        let (built, reply) = build(&current.replace(word, old));
        assert!(!built, "{old}: {reply}");
        assert!(
            reply.contains("install the matching Linux toolchain"),
            "{old}: {reply}"
        );
    }
}

#[test]
fn seeded_a_game_needs_no_part_for_app_surfaces() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    let game = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/chronobounce");
    for file in ["app.contract", "app.json"] {
        fs::copy(format!("{game}/{file}"), root.join(file)).unwrap();
    }
    let world = exact_linux_api::World::ChronoBounce;
    let protocol = exact_linux_api::Provider::World(world).protocol();
    let presenter = root.join(world.runner());
    fs::write(&presenter, format!("#!/bin/sh\necho '{protocol}'\n")).unwrap();
    fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
    let files = presenter.with_extension("files");
    fs::create_dir(&files).unwrap();
    for name in world.files() {
        fs::write(files.join(name), "").unwrap();
    }
    let output = Command::new(&cli)
        .current_dir(root)
        .args(["build", "linux", "--json"])
        .output()
        .unwrap();
    let reply = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{reply}");
}

#[test]
fn a_build_names_the_pictures_that_it_leaves_out_of_a_drag() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.album","name":"Album"}}"#,
    )
    .unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/damaged.png"), "Tea").unwrap();
    let build = |files: &str| {
        let source = format!(
            r#"component App:
  state name = "a.png"
  view:
    link href="/" draggable=true dataTransfer=DataTransfer(files=[{files}], names=["Trip"]):
      text "Trip"
"#
        );
        fs::write(root.join("app.contract"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(root)
            .args(["build", "linux", "--plan", "--json"])
            .output()
            .unwrap();
        let reply = String::from_utf8(output.stdout).unwrap();
        assert!(
            reply.contains("`assets/damaged.png`: it is damaged"),
            "{reply}"
        );
        output.status.success()
    };
    assert!(build("`assets/${name}`"));
    assert!(!build("\"assets/damaged.png\""));
}
