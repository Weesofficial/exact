#[test]
fn appending_tab_keys_does_not_double_a_large_document() {
    let size = 256 * 1024;
    let mut html = vec![b'x'; size];
    let script = crate::tab_keys::Script {
        keys: Some(crate::tab_keys::Keys::Tabs),
        menu: false,
        fieldset: false,
    };
    crate::tab_keys::emit(&mut html, None, script);
    html.extend_from_slice(super::DOCUMENT_END.as_bytes());
    assert!(html.capacity() < 2 * size);
}

#[test]
fn web_open_reports_publication_progress_without_measuring_compression() {
    use exact_session_host::stage;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("web");
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let mut design = crate::Design::read_session(
        app.canonicalize().unwrap(),
        std::fs::read_to_string(app.join("app.contract")).unwrap(),
        None,
        String::new(),
        Default::default(),
    );
    stage::write(&dir, "compile").unwrap();
    let result = design.publish(&dir.join("publication"));
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert_eq!(result.result["compression_work"]["bytes"], 0);
    assert_eq!(stage::read(&dir).unwrap().name, "publish");
}

#[test]
fn computed_image_paths_must_reach_published_files() {
    use std::fs;
    let source = r#"component App:
  state name = "red"
  action swap:
    name = name == "red" ? "blue" : "red"
  view:
    column:
      image(`assets/${name}.png`, alt="Computed")
      image("assets/green.png", alt="Literal")
      button "Swap" press=swap
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let entry = request.app.join("app.contract");
    let assets = request.app.join("assets");
    fs::create_dir(&assets).unwrap();
    for color in ["red", "blue", "green"] {
        fs::write(assets.join(format!("{color}.png")), color).unwrap();
    }
    let missing = crate::build_unmeasured(&request);
    assert_eq!(missing.exit_code, 1, "{:?}", missing.findings);
    assert!(!request.out.exists());
    for findings in [missing.findings, crate::check_source(&entry, source)] {
        assert_eq!(findings.len(), 1, "{findings:?}");
        let d = &findings[0];
        assert_eq!(d.id, "web.input-invalid");
        assert!(d.message.contains("/assets/red.png"), "{d:?}");
        let at = d.range.as_ref().unwrap();
        assert!(at.file.ends_with("app.contract"));
        assert_eq!((at.line, at.column), (7, 7));
        assert!(d.fixes[0].title.contains("literal"), "{d:?}");
    }

    let fixed = source.replace(
        "`assets/${name}.png`",
        r#"name == "red" ? "assets/red.png" : "assets/blue.png""#,
    );
    fs::write(&entry, fixed).unwrap();
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let paths = fs::read_dir(request.out.join("assets"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    let file = |stem: &str| paths.iter().find(|f| f.starts_with(stem)).unwrap();
    let html = fs::read_to_string(request.out.join("index.html")).unwrap();
    for color in ["red.", "blue."] {
        assert!(html.contains(file(color)));
    }

    let routed = format!(
        r#"routes nav:
  home "/" render=build
  page "/:area/assets/red.png" render=build pages=["proxy"]
  photo "/:dir/{}" render=request
  redirect "/proxy/:dir/%72ed.png" -> photo
  redirect "/:dir/%72ed.png" -> photo
  redirect "/old/../assets/red.png" -> home
  notfound render=build
component App:
  state name = "r%65d"
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      image(`/assets/${{name}}.png?v=1#top`, alt="Computed")
      image("assets/green.png", alt="Literal")
"#,
        file("green.")
    );
    fs::write(&entry, &routed).unwrap();
    request.out.set_file_name("routed");
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    fs::write(
        request.out.with_extension("json"),
        serde_json::to_vec(&built).unwrap(),
    )
    .unwrap();
    let run = crate::tests::bun::run(&format!(
        r#"import {{staticPublication}} from './serve/static-publication.mjs';
const serve = staticPublication({});
if ((await serve('/assets/red.png?v=1')).redirect !== '/?v=1')
    throw Error('Literal redirect lost priority');
const {{redirect}} = await serve('/assets/r%65d.png?v=1');
if (redirect !== '/assets/{}?v=1' || (await serve(redirect)).found.body.toString() !== 'green')
    throw Error('Image did not reach the published asset');
const path = '/proxy/assets/r%65d.png';
if ((await serve(path)).found.route !== '/proxy/assets/red.png/index.html' ||
    (await serve(path + '?v=1')).redirect !== redirect)
    throw Error('Only the concrete page URL should shadow the redirect');"#,
        serde_json::json!(request.out),
        file("green.")
    ));
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    // A computed path may name the published file directly.
    let direct = routed.replace("r%65d", file("green.").strip_suffix(".png").unwrap());
    assert!(crate::check_source(&entry, &direct).is_empty());
    let proxy = routed.replace("r%65d", "../proxy/assets/r%65d");
    assert!(crate::check_source(&entry, &proxy).is_empty());
    let encoded = proxy.replace("?v=1", "?q=%5C");
    assert!(crate::check_source(&entry, &encoded).is_empty());
    fs::write(assets.join("green.html"), "green").unwrap();
    for broken in [
        proxy.replace("?v=1", ""),
        proxy.replace("?v=1", "?q=%00"),
        proxy.replace("?v=1", r"?q=\\"),
        direct
            .replace(".png?v", ".html?v")
            .replace("green.png", "green.html"),
        routed.replace("%72ed", "blue"),
        routed.replace(file("green."), "missing.png"),
        routed.replace("r%65d", "red"),
        routed.replace("r%65d", "r%2Fd"),
    ] {
        let errors = crate::check_source(&entry, &broken);
        assert!(
            errors.iter().any(|d| d.id == "web.input-invalid"
                && d.message.contains("/assets/")
                && d.range.as_ref().is_some_and(|at| at.line == 15)),
            "{errors:?}"
        );
    }

    let aliases = r#"routes nav:
  home "/" render=build
  photo "/:dir/:file" render=request
  redirect "/:prefix/alias/:dir/:file" -> photo
  notfound render=build
component App:
  state name = "red"
  state document = "1.html"
  state table = "routes"
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      image(`assets/../${name}.png`, alt="Outside")
      image(`assets/alias/routes/${document}`, alt="Document")
      image(`assets/../${table}.json`, alt="Table")
"#;
    let findings = crate::check_source(&entry, aliases);
    for path in ["/red.png", "/assets/alias/routes/1.html", "/routes.json"] {
        assert!(
            findings
                .iter()
                .any(|d| d.id == "web.input-invalid" && d.message.contains(path)),
            "{path}: {findings:?}"
        );
    }
}

#[test]
fn identical_artifacts_share_brotli_measurement() {
    use super::{brotli_bytes, publish};
    let output = tempfile::tempdir().unwrap();
    let out = output.path().join("site");
    let one = b"home and the other route render the same HTML".to_vec();
    let two = b"different route bytes".to_vec();
    let files = [
        ("a.html".into(), one.clone()),
        ("b.html".into(), one.clone()),
        ("c.html".into(), two.clone()),
    ];
    let result = publish(&out, files.clone().into()).unwrap();
    assert_eq!(result.result["compression_work"]["artifacts"], 2);
    assert_eq!(
        result.result["compression_work"]["bytes"],
        one.len() + two.len()
    );
    for ((file, bytes), measured) in files.iter().zip(result.result["files"].as_array().unwrap()) {
        assert_eq!(std::fs::read(out.join(file)).unwrap(), *bytes);
        assert_eq!(measured["brotli"], brotli_bytes(bytes).unwrap());
    }
    assert_eq!(result.artifacts[0].revision, result.artifacts[1].revision);
    assert_ne!(result.artifacts[0].revision, result.artifacts[2].revision);
}

#[test]
fn unmeasured_publication_compresses_nothing() {
    use super::{publish_with_measure, Measure};
    let output = tempfile::tempdir().unwrap();
    let out = output.path().join("site");
    let a = b"<html><body>dev page A</body></html>".to_vec();
    let b = b"<html><body>dev page B</body></html>".to_vec();
    let files = [("a.html".into(), a.clone()), ("b.html".into(), b.clone())];
    let result = publish_with_measure(&out, files.into(), Measure::RawOnly).unwrap();
    assert_eq!(result.result["compression_work"]["artifacts"], 0);
    assert_eq!(result.result["compression_work"]["bytes"], 0);
    for row in result.result["files"].as_array().unwrap() {
        assert!(
            row.get("brotli").is_none(),
            "RawOnly must omit `brotli` instead of fabricating 0: {row}"
        );
        assert!(row["raw"].as_u64().unwrap() > 0);
    }
    assert_eq!(std::fs::read(out.join("a.html")).unwrap(), a);
    assert_eq!(std::fs::read(out.join("b.html")).unwrap(), b);
}

#[test]
fn parallel_measure_matches_sequential() {
    use super::{brotli_bytes, measure_brotli_parallel};
    let payloads: Vec<(String, Vec<u8>)> = (0..12)
        .map(|i| {
            let text = format!(
                "route-{i}: {}",
                "exact3 static web payload ".repeat(100 + i * 73)
            );
            (format!("rev-{i:02}"), text.into_bytes())
        })
        .collect();
    let seq: std::collections::BTreeMap<String, usize> = payloads
        .iter()
        .map(|(rev, bytes)| (rev.clone(), brotli_bytes(bytes).unwrap()))
        .collect();
    let (par, total) = measure_brotli_parallel(
        payloads
            .iter()
            .map(|(rev, bytes)| (rev.clone(), bytes.as_slice()))
            .collect(),
    )
    .unwrap();
    assert_eq!(
        par, seq,
        "parallel Brotli-11 must match sequential byte-for-byte"
    );
    assert_eq!(total, payloads.iter().map(|(_, b)| b.len()).sum::<usize>());
}

#[test]
fn hello_and_notes_build_without_a_runtime_on_path() {
    const CHILD: &str = "EXACT_BROTLI_NO_RUNTIME_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let empty = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "output::tests::hello_and_notes_build_without_a_runtime_on_path",
                "--nocapture",
            ])
            .env("PATH", empty.path())
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    assert_eq!(
        std::process::Command::new("bun")
            .status()
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    for app in ["hello", "notes"] {
        let temp = tempfile::tempdir().unwrap();
        let result = crate::build(&crate::Build {
            app: root.join("apps").join(app),
            out: temp.path().join("site"),
            development: false,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{app}: {:?}", result.findings);
        let files = result.result["files"].as_array().unwrap();
        // Notes publishes three documents, its route table and four shared modules.
        assert_eq!(files.len(), if app == "hello" { 2 } else { 8 });
        for file in files {
            assert!(file["brotli"].as_u64().unwrap() > 0, "{app}: {file}");
        }
    }
}

#[test]
fn an_action_beyond_the_small_script_brings_the_script_with_turns() {
    let scale = "action pick(n: number, by: number):\n    count = n * by";
    let sheet = "if false:\n        column id=\"sheet\" height=width:\n          \
                 column heightDragFor=\"sheet\" heightrelease=pick\n      \
                 button `${count}` press=pick(2, 3)";
    for (column, action, button, turns) in [
        (
            "column width=width",
            "action pick(n: number):\n    count = n",
            "button `${count}` press=pick(2)",
            false,
        ),
        (
            "column width=width",
            scale,
            "button `${count}` press=pick(2, 3)",
            true,
        ),
        // The page leaves out this sheet, so its drag does not bring the script.
        ("column", scale, sheet, true),
        (
            "column width=width",
            "action pick:\n    if count < 2:\n      count = count + 1",
            "button `${count}` press=pick",
            true,
        ),
        // The page leaves out this arm, and the action with it.
        (
            "column width=width",
            scale,
            "if false:\n        button `${count}` press=pick(2, 3)",
            false,
        ),
        // Without a length bound to state, the action still counts.
        (
            "column",
            scale,
            "if false:\n        button `${count}` press=pick(2, 3)",
            true,
        ),
    ] {
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"component App:
  state count = 0
  state width = 100
  {action}
  view:
    {column}:
      text "Count"
      {button}
"#
        ));
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(html.contains("function turn("), turns, "{button}");
    }
}

#[test]
fn a_change_to_a_record_or_an_option_or_an_event_record_alone_brings_the_script_with_turns() {
    for app in [
        r#"type Book = { rating: number }
component App:
  state book = Book(rating=1)
  action rate:
    book = book with { rating: 5 }
  view:
    button `${book.rating}` press=rate
"#,
        r#"component App:
  state x = 0
  action open(event: PointerEvent):
    x = event.offsetX
  view:
    column contextmenu=open:
      text x
"#,
        r#"component App:
  state note: string? = none
  action mark:
    note = some("ready")
  view:
    button "Mark" press=mark
"#,
    ] {
        let (_dir, mut request) = crate::regressions_tests::fixture(app);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("function turn("), "{app}");
    }
}

#[test]
fn a_page_adopts_the_rows_of_a_fixed_list() {
    let rows = "for row in [1, 2] key=row:\n        input aria-label=`Note ${row}`";
    let feed = "source read(kind: string) -> number[]:\n  url \"https://rows.example/{kind}\"\n\n";
    let read = "\n  resource feed = read(\"a\") as shape number[] else empty()";
    let late = format!("{rows}\n      if picked > 0:\n        text `${{feed.length}}`");
    let image =
        format!("{rows}\n      image \"https://rows.example/a.png\" alt=\"\" load=pick(1, 1)");
    let failed = image.replace("load=pick(1, 1)", "error=fail");
    let outside =
        "for row in [1, 2] key=row:\n        text `${row}`\n      input aria-label=\"Note\"";
    let never = "if false:\n        for row in [1, 2] key=row:\n          text `${row}`";
    for (name, source, state, part, adopts) in [
        ("rows", "", "", rows, true),
        ("restored state", "", " persist", rows, false),
        ("a resource", feed, read, late.as_str(), false),
        ("a load", "", "", image.as_str(), true),
        ("an error", "", "", failed.as_str(), true),
        ("a field outside the rows", "", "", outside, true),
        ("rows that are never drawn", "", "", never, false),
        ("no rows", "", "", "input aria-label=\"Note\"", false),
    ] {
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"{source}component App:
  state picked = 0{state}
  action pick(row: number, by: number):
    picked = row * by
  action fail(message: string):
    picked = 0
  view:
    column:
      button "Pick" press=pick(2, 3) -exact-press-haptic="selection"
      {part}
      text `${{picked}}`
"#
        ));
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("adopt(r,view());"), "{name}");
        let waits = "if(r._log?.length)adopt(r,view());";
        assert_eq!(!html.contains(waits), adopts, "{name}");
        // The haptic's script stands among the elements that adoption counts.
        let leaves = html.contains("document.currentScript.remove();</script>");
        assert_eq!(leaves, adopts, "{name}");
        if name == "rows" {
            let built = crate::build_embed(&request, &Default::default());
            assert_eq!(built.exit_code, 0, "{:?}", built.findings);
            let module = std::fs::read_to_string(request.out.join("index.js")).unwrap();
            assert!(module.contains(waits), "an embed");
        }
    }
}

#[test]
fn development_documents_share_the_inspector_and_activation() {
    let mut source = String::from(
        "routes nav:\n  home \"/\" render=build\n  about \"/about\" render=build\n  notfound render=build\n\
         component App:\n  view:\n    column:\n      text top(nav).url\n",
    );
    let (_temp, small) = crate::regressions_tests::fixture(&source);
    let inline = crate::prepare(&small).unwrap();
    for file in ["index.html", "about/index.html", "404.html"] {
        let html = std::str::from_utf8(&inline.files[file]).unwrap();
        assert!(html.contains("r.sessionHost="));
        assert!(!html.contains(r#"src="/regions/"#));
    }

    source.push_str(&"      text \"Row\"\n".repeat(1024));
    let (_temp, request) = crate::regressions_tests::fixture(&source);
    let mut census = crate::census::Census::default();
    let site = crate::prepare_recorded(&request, &mut census).unwrap();
    let copies = |bytes: &[u8]| {
        std::str::from_utf8(bytes)
            .unwrap()
            .matches(r#""origins":"#)
            .count()
    };
    let rows = census.sites.len();
    assert_eq!(rows, 1026);
    assert_eq!(site.files.values().map(|b| copies(b)).sum::<usize>(), rows);
    let (path, script) = site.files.iter().find(|(_, b)| copies(b) == rows).unwrap();
    assert_eq!(
        path,
        &format!("regions/{}.js", crate::chunk_api::digest(script))
    );
    let documents = ["index.html", "about/index.html", "404.html"];
    let retained: usize = documents.iter().map(|file| site.files[*file].len()).sum();
    assert!(retained < 256 * 1024, "{retained} bytes of HTML");
    let mut scripts = site.files.iter().filter(|(_, bytes)| {
        std::str::from_utf8(bytes)
            .unwrap()
            .contains("let hostSites=")
    });
    let (activation, body) = scripts.next().unwrap();
    assert!(scripts.next().is_none());
    assert_eq!(
        activation,
        &format!("regions/{}.js", crate::chunk_api::digest(body))
    );
    for file in documents {
        let html = std::str::from_utf8(&site.files[file]).unwrap();
        let (_, after) = html.split_once(&format!(r#"src="/{path}""#)).unwrap();
        let sri = crate::regions::sri_of(activation);
        let (_, recovery) = after
            .split_once(&format!(r#"src="/{activation}" integrity="{sri}""#))
            .unwrap();
        assert!(recovery.contains("<script data-exact-retry src="));
    }
}

#[test]
fn constant_launch_shares_its_activation_and_keeps_the_request_marker() {
    let (_temp, request) = crate::regressions_tests::fixture(include_str!(
        "../../apps/web-fixture/turn-shop/app.contract"
    ));
    let entries: Vec<_> = (1..=8).map(|id| format!("/products/{id}")).collect();
    let manifest = serde_json::json!({
        "app": {"id": "dev.exact.shop", "name": "Shop"},
        "web_entries": entries,
    });
    std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
    let site = crate::prepare(&request).unwrap();
    let routes: Vec<serde_json::Value> =
        serde_json::from_slice(&site.files["routes.json"]).unwrap();
    let mut scripts = std::collections::BTreeSet::new();
    for entry in entries {
        let row = routes.iter().find(|row| row["url"] == entry).unwrap();
        let html = std::str::from_utf8(&site.files[row["document"].as_str().unwrap()]).unwrap();
        let (_, tag) = html
            .split_once("<script data-exact-route-requests")
            .unwrap();
        let path = tag
            .strip_prefix(" src=\"/")
            .expect("shared launch")
            .split_once('"')
            .unwrap()
            .0;
        scripts.insert(path);
    }
    assert_eq!(scripts.len(), 1);
    let body = std::str::from_utf8(&site.files[*scripts.first().unwrap()]).unwrap();
    assert!(body.contains("r.sessionHost="));
    assert!(body.contains("exactLaunchScript=document.currentScript"));
}

#[test]
fn markdown_publication_selects_marker_styles_once_per_document() {
    let publish = |text: &str| {
        crate::expr_tests::build(&format!(
            "component App:\n  view:\n    text {text:?} markup=\"markdown\""
        ))
        .unwrap()
    };
    assert!(!publish("## Title").contains("::marker"));
    let ordinary = publish("- one\n- two\n\n1. three\n2. four");
    assert_eq!(ordinary.matches("::marker").count(), 1);
    assert!(!ordinary.contains("<li style="));
    assert!(!ordinary.contains("<li value="));
    assert!(!ordinary.contains("<script"));
    let quoted = publish("> - one\n> - two");
    assert!(quoted.contains("list-style-position:inside"));
    assert!(!quoted.contains("color-mix("));
}

/// Without the page's own link or accent colour, a link is a pair that meets WCAG AA as text. A fill
/// keeps the browser's accent, which its ink, `AccentColorText`, belongs to.
#[test]
fn a_link_without_a_colour_is_readable_and_a_fill_keeps_the_browsers_accent() {
    let page = crate::expr_tests::build(
        r##"component App:
  view:
    column accent-color="#224466":
      link href="https://example.org":
        text "Link"
      text "Fill" background-color="AccentColor" color="AccentColorText"
"##,
    )
    .unwrap();
    for css in [
        "accent-color:#224466ff;",
        "color:var(--exact-linktext, var(--exact-accent, light-dark(#0b66d6ff, #68a5feff)));",
        "background-color:var(--exact-accent, AccentColor);color:var(--exact-accent-text, AccentColorText);",
    ] {
        assert!(page.contains(css), "{css} in {page}");
    }
}

#[test]
fn the_body_takes_the_opaque_background_of_the_root() {
    let publish = |root: &str| {
        crate::expr_tests::build(&format!(
            r##"keyframes appear:
  from opacity=0
  to opacity=1

style Faint:
  :hover:
    opacity=0.5

style Pressed:
  :active:
    background-color="#00000000"

component App:
  state on = false
  action flip:
    on = !on
  view:
    {root}
"##
        ))
        .unwrap()
    };
    let choice = |other: &str| format!("background-color=(on ? \"{other}\" : \"#f0b429\")");
    let fixed = r##"background-color="#102a43""##;
    let check = |root: &str, body: &str, follows: bool| {
        let page = publish(&format!(
            "column {root}:\n      button \"Flip\" press=flip\n      text (on ? \"On\" : \"Off\")"
        ));
        let sheet = page.split_once("</style>").unwrap().0;
        assert_eq!(
            sheet.matches("body{").count(),
            1 + usize::from(!body.is_empty()),
            "{root}"
        );
        assert!(sheet.contains(&format!("body{{{body}")), "{root}: {sheet}");
        assert_eq!(page.contains("new MutationObserver("), follows, "{root}");
    };
    check(fixed, "background-color:#102a43ff", false);
    check(
        &format!(r#"width="100%" margin=0 position="relative" top=0 resize="vertical" {fixed}"#),
        "background-color:#102a43ff",
        false,
    );
    check(
        r#"color-scheme="dark" background-color="light-dark(#fff, #000)""#,
        "color-scheme:dark;background-color:light-dark(#ffffffff, #000000ff)",
        false,
    );
    // A root that clears its color or scheme also clears the variable, so neither is a fallback.
    let chosen = "--exact-ground:#f0b429ff;background-color:var(--exact-ground)}";
    for other in ["#102a43", "#00000000", "unset", ""] {
        check(&choice(other), chosen, true);
    }
    check(
        &format!(r#"color-scheme=(on ? "light" : "dark") {fixed}"#),
        "--exact-scheme:dark;color-scheme:var(--exact-scheme);background-color:#102a43ff}",
        true,
    );
    // The body would show through these, or show where they end.
    check(&choice("#102a4380"), "", false);
    check(&choice("color(--rec709 1 0 0 / 0.5)"), "", false);
    let platform =
        r#""-exact-platform-color(ios systemBackgroundColor, web rgb(0 0 0 / 50%), #fff)""#;
    check(&format!("background-color={platform}"), "", false);
    check(
        &format!(r##"background-color=(on ? {platform} : "#f0b429")"##),
        "",
        false,
    );
    let fading = format!(
        r#"transition="background-color 1s" {}"#,
        choice("#00000000")
    );
    check(&fading, "", false);
    check(r##"background-color="#102a4380""##, "", false);
    check(r#"background-color="transparent""#, "", false);
    check(r#"background-color="light-dark(#fff, #0008)""#, "", false);
    check("padding=8", "", false);
    for panel in [
        r#"popover="manual""#,
        r#"position="absolute" inset=16"#,
        r#"position="absolute""#,
        r#"position="relative" left=8"#,
        r#"aspect-ratio="2 / 1""#,
        r#"position="relative" inset-inline-start=8"#,
        r#"background-clip="content-box" padding=8"#,
        r#"width="50%""#,
        r#"width=(on ? "50%" : "100%")"#,
        r#"display="none""#,
        r#"display="unset""#,
        r#"display=(on ? "unset" : "flex")"#,
        r#"overflow="auto" resize="horizontal""#,
        r#"overflow="auto" resize="both""#,
        r#"overflow="auto" resize="inline""#,
        "margin=8",
        r#"margin="1em" font-size=(on ? 16 : 0)"#,
        "border-radius=8",
        "opacity=0.5",
        r#"filter="opacity(0.5)""#,
        r#"animation="appear 1s""#,
        "class=Faint",
        "class=Pressed",
    ] {
        check(&format!("{panel} {fixed}"), "", false);
    }
    // The browser gives a picture a size of its own, a list a margin above and below, and a
    // margin in `em` a width that the publisher computes as zero.
    for page in [
        format!("svg viewBox=\"0 0 4 4\" {fixed}:\n      path d=\"M0 0h4v4z\""),
        format!("ul {fixed}:\n      li:\n        text \"Page\""),
        format!("ol {fixed}:\n      li:\n        text \"Page\""),
        format!("column font-size=\"4vw\" margin=\"1em\" {fixed}:\n      text \"Page\""),
    ] {
        assert_eq!(publish(&page).matches("body{").count(), 1, "{page}");
    }
}

#[test]
fn a_media_query_can_change_the_root_background_or_coverage() {
    for (props, follows) in [
        (
            r##"background-color=(device.pointer == "coarse" ? "#102a43" : "#f0b429")"##,
            false,
        ),
        (
            r##"width=(device.pointer == "coarse" ? "50%" : "100%") background-color="#f0b429""##,
            false,
        ),
        (
            r##"padding=(device.pointer == "coarse" ? 20 : 8) background-color="#f0b429""##,
            true,
        ),
    ] {
        let page = crate::expr_tests::build(&format!(
            r#"type Device = {{ pointer: string }}
component App:
  resource device = exactViewport() as shape Device
  view:
    column {props}:
      text "Page"
"#
        ))
        .unwrap();
        assert!(page.contains("@media (pointer: coarse)"));
        assert_eq!(page.contains("body{background-color:"), follows, "{props}");
    }
}

/// The page can hold both branches of a pointer condition and hide the boxes of one. A component or
/// a fill at the top of a branch has no box to hide and would show in both.
#[test]
fn a_pointer_condition_draws_a_component_in_its_own_branch_only() {
    for (branch, held, drawn) in [
        ("text \"Tap\"", true, 2),
        ("column:\n          Dot()", true, 3),
        ("column:\n          if true:\n            Dot()", true, 3),
        ("Dot()", false, 2),
    ] {
        let page = crate::expr_tests::build(&format!(
            r#"type Device = {{ pointer: string }}
component App:
  resource device = exactViewport() as shape Device
  view:
    column:
      Dot()
      Dot()
      if device.pointer == "coarse":
        {branch}
      else:
        text "Click"
component Dot:
  view:
    text "dot"
"#
        ))
        .unwrap();
        assert_eq!(page.contains("@media (pointer: coarse)"), held, "{branch}");
        assert_eq!(page.matches(">dot<").count(), drawn, "{branch}");
    }
    let page = crate::expr_tests::build(
        r#"type Device = { pointer: string }
component App:
  view:
    column:
      Touch():
        text "first"
      Touch():
        text "second"
component Touch:
  slot
  resource device = exactViewport() as shape Device
  view:
    column:
      if device.pointer == "coarse":
        children
      else:
        text "Click"
"#,
    )
    .unwrap();
    assert!(!page.contains(">first<") && !page.contains(">second<"));
}

#[test]
fn server_driven_documents_do_not_copy_the_hoisted_background() {
    let html = crate::expr_tests::build(
        r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column background-color=(on ? "#102a43" : "#f0b429"):
      button "Flip" press=flip
      remote-surface:
        text "Waiting"
"##,
    )
    .unwrap();
    assert!(html.contains("x3s-0"));
    assert!(!html.contains("body{background-color:"));
    assert!(!html.contains("new MutationObserver("));
}

#[test]
fn only_a_markdown_move_command_selects_the_block_editor() {
    use base64::Engine;
    let publish = |action: &str, markup: &str| {
        crate::expr_tests::build(&format!(
            r#"component App:
  state body = "moveBlockUp"
  action apply:
    {action}
  view:
    column:
      textarea {markup} aria-label="Draft" id="draft" bind=body
      button "Format" press=apply
"#
        ))
    };
    let markup = r#"markup="markdown""#;
    let ordinary = publish(r#"format("draft", "quote")"#, markup).unwrap();
    let down = r#"format("draft", "moveBlockDown")"#;
    let moves = publish(down, markup).unwrap();
    let both = publish(
        &format!("{down}\n    setRangeText(\"draft\", \"x\")"),
        markup,
    )
    .unwrap();
    assert!(both.contains("move_block") && both.contains("fieldCommand"));
    for result in [
        publish(r#"format("draft", "moveBlockUp", "extra")"#, markup),
        publish(r#"format("draft", "moveBlockUp")"#, ""),
    ] {
        assert!(result.is_err_and(
            |error| error.contains(r#"Use format(id, "moveBlockUp") with a Markdown textarea"#)
        ));
    }
    let editor = base64::engine::general_purpose::STANDARD
        .encode(include_bytes!(concat!(env!("OUT_DIR"), "/editor.wasm")));
    assert!(ordinary.contains(&editor));
    assert!(!ordinary.contains("move_block"));
    assert!(ordinary.contains("fieldCommand"));
    assert!(!moves.contains(&editor));
    assert!(moves.contains("move_block"));
    assert!(!moves.contains("fieldCommand"));
}

#[test]
fn a_document_records_early_media_events_and_an_embed_does_not() {
    let image = r#"image "https://example.com/a.svg" alt="" load=hear"#;
    let video = r#"video src="https://example.com/a.mp4""#;
    let choice = r#"(heard > 0 ? "https://example.com/b.svg" : "https://example.com/a.svg")"#;
    let moved = choice.replace("heard", "at");
    let row = |list: &str| {
        let card = |url| format!("Photo(card=Card(image={url}), loaded=hear)");
        format!(
            r#"if heard > 0:
        text "Loaded"
      for url in {list} key=url:
        {}
      {}"#,
            card("url"),
            card(r#""https://example.com/b.svg""#)
        )
    };
    let still = "Still(start=`https://example.com/${heard}.svg`, loaded=hear)";
    let plays = format!("{video} paused=true play=hear");
    let moves = format!("{video} currentTime=at timeupdate=move");
    let beside = |first: &str, second: &str| format!("{first}\n      {second}");
    let automatic = format!("{video} autoplay=true paused=true");
    let replaced = format!("video src={choice} paused=true");
    // With the types it records, whether an element gets commands and whether its source changes.
    for (element, types, commands, sources) in [
        (image, r#""load""#, false, false),
        (r#"image same alt="" load=hear"#, r#""load""#, false, false),
        (
            &format!(r#"image {choice} alt="" load=hear"#),
            r#""load""#,
            false,
            true,
        ),
        (
            &format!("{video} paused=true canplay=hear"),
            r#""canplay", "pause", "play""#,
            true,
            false,
        ),
        (&format!("{video} play=hear"), r#""play""#, false, false),
        (&plays, r#""pause", "play""#, true, false),
        (
            &format!("{video} error=fail timeupdate=move durationchange=move"),
            r#""durationchange", "error", "timeupdate""#,
            false,
            false,
        ),
        (
            &format!("{video} autoplay=true paused=true play=hear"),
            r#""pause", "play""#,
            true,
            false,
        ),
        (
            &format!("{video} autoplay=true paused=(heard > 0) play=hear"),
            r#""pause", "play""#,
            true,
            false,
        ),
        (
            &format!("{video} autoplay=true paused=false play=hear"),
            r#""pause", "play""#,
            true,
            false,
        ),
        (
            &format!("{video} autoplay=false paused=true play=hear"),
            r#""pause", "play""#,
            true,
            false,
        ),
        (
            &format!("{video} autoplay=(heard == 0) paused=true play=hear"),
            r#""pause", "play""#,
            true,
            false,
        ),
        (
            &format!("{video} autoplay=(heard > 0) paused=true play=hear"),
            r#""pause", "play""#,
            true,
            false,
        ),
        (&moves, r#""seeking", "timeupdate""#, true, false),
        // An action can also control a player beside the element that reported the event.
        (
            &beside(&plays, &automatic),
            r#""pause", "play""#,
            true,
            false,
        ),
        (&beside(&plays, &replaced), r#""pause", "play""#, true, true),
        (
            &beside(&moves, &format!("video src={moved} currentTime=at")),
            r#""seeking", "timeupdate""#,
            true,
            true,
        ),
        (
            &beside(image, &automatic),
            r#""load", "pause", "play""#,
            true,
            false,
        ),
        (
            &beside(image, &replaced),
            r#""load", "pause", "play""#,
            true,
            true,
        ),
        // A row keeps its source when its list does, also behind a component's prop.
        (
            &row(r#"["https://example.com/a.svg"]"#),
            r#""load""#,
            false,
            false,
        ),
        (&row(&format!("[{choice}]")), r#""load""#, false, true),
        // A component keeps the source that it starts with.
        (
            &format!("if heard > 0:\n        {still}\n      {still}"),
            r#""load""#,
            false,
            false,
        ),
        // The document has only the image.
        (
            &format!(
                "{image}\n      if heard > 0:\n        {video} currentTime=at timeupdate=move"
            ),
            r#""load""#,
            false,
            false,
        ),
    ] {
        let (_dir, request) = crate::regressions_tests::fixture(&format!(
            r#"type Card = {{ image: string }}
component App:
  state heard = 0
  state at = 0
  state same = "https://example.com/a.svg"
  action fail(message: string):
    heard = heard + 1
  action hear:
    heard = heard + 1
  action move(currentTime: number):
    at = currentTime
  view:
    column:
      {element}
      text `${{heard}} ${{at}} ${{same}}`
component Photo(card: Card, loaded: action()):
  view:
    column:
      image card.image alt="" load=loaded
component Still(start: string, loaded: action()):
  state source = start
  view:
    image source alt="" load=loaded
"#
        ));
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(
            html.contains("r._media=[];") && html.contains("if(r._media&&!r._media.due)"),
            "{element}"
        );
        assert!(
            html.contains(&format!("for(const type of [{types}])")),
            "{element}"
        );
        assert_eq!(html.contains("_early"), commands, "{element}");
        assert_eq!(html.contains("_load"), commands || sources, "{element}");
        assert_eq!(
            html.contains("new MutationObserver(renew)"),
            sources,
            "{element}"
        );
        assert_eq!(html.contains("r._sources=null;"), sources, "{element}");
        let starts = ["autoplay=true", "heard == 0"].map(|start| element.contains(start));
        let starts = commands && starts.contains(&true) && !element.contains("paused=false");
        for part in ["userActivation", "stopImmediatePropagation"] {
            assert_eq!(html.contains(part), starts, "{element}: {part}");
        }
        let built = crate::build_embed(&request, &Default::default());
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        let js = std::fs::read_to_string(request.out.join("index.js")).unwrap();
        for recorder in ["r._media", "e._media", "_early", "_load"] {
            assert!(!js.contains(recorder), "{element}: {recorder}");
        }
    }
    // Their modules send the `load` of a native view and of a frame, and the `error` of a canvas.
    let (_dir, request) = crate::regressions_tests::fixture(
        r#"type Hud = { count: number }
component App:
  resource hud = exactSurface("world") as shape Hud
  state heard = 0
  action hear:
    heard = heard + 1
  action fail(message: string):
    heard = heard + 1
  view:
    column:
      map-view load=hear
      iframe src="https://example.com/a" sandbox="" title="A" load=hear
      canvas surface=world() width=20 height=20 error=fail
      text `${heard} ${hud.count}`
"#,
    );
    let module = "export const abi = 1, roster = {'map-view': {}}, create = (tag, el) => ({el});";
    for (file, text) in [
        (
            "app.json",
            r#"{"name": "Map", "app": {"id": "test.map", "name": "Map"}, "modules": ["map-view"], "web_previews": {"origin": "https://example.com"}, "web_worlds": {"world": {"dir": "preview"}}}"#,
        ),
        ("modules/web/index.js", module),
        ("preview/bridge.json", r#"{"files": ["embed.mjs"]}"#),
        ("preview/embed.mjs", "export const mount = () => ({});"),
    ] {
        let path = request.app.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    for sender in ["_modEvents", "gameOpen", "/exact-preview.mjs"] {
        assert!(html.contains(sender), "{sender}");
    }
    assert!(!html.contains("r._media"));
}

#[test]
fn a_match_that_joins_string_cases_publishes() {
    let html = crate::expr_tests::build(
        r#"component App:
  state kind: enum<"new", "top", "old"> = "top"
  action next:
    kind = "old"
  view:
    column:
      button "Next" press=next
      text(match kind { case "new" | "top" => "First", case "old" => "Last" })
      match kind:
        "new" | "top":
          text "Shown"
        "old":
          text "Hidden"
"#,
    )
    .unwrap();
    assert!(html.contains(">First</") && html.contains(">Shown</"));
}

#[test]
fn each_string_of_a_match_case_takes_one_test() {
    for (case, tests) in [
        (r#""new""#, 1),
        (r#""new" | "top""#, 2),
        (r#""new" | "top" | "old""#, 3),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state kind = "top"
  action next:
    kind = "old"
  view:
    column:
      button "Next" press=next
      text(match kind {{ case {case} => "First", case _ => "Last" }})
"#
        ))
        .unwrap();
        let plan = crate::plan::Plan::new(&plan);
        let code = plan.bindings.iter().map(|row| row.expr).collect();
        let jumps = crate::active::walk(&plan, code)
            .iter()
            .filter(|step| step.op == exact_plan::Opcode::JumpIfFalse)
            .count();
        assert_eq!(jumps, tests, "{case}");
    }
}

#[test]
fn only_a_design_with_an_accent_writes_one() {
    let (_temp, mut request) = crate::regressions_tests::fixture(
        "component App\n  state on = true\n  action flip\n    on = !on\n  view\n    column accent-color=\"#224466\" color-scheme=\"dark\"\n      button press=flip\n        text on ? \"On\" : \"Off\" background-color=\"AccentColor\"\n",
    );
    let page = |request: &crate::Build| {
        let site = crate::prepare(request).unwrap();
        String::from_utf8(site.files["index.html"].clone()).unwrap()
    };
    assert!(!page(&request).contains("--exact-accent:"));
    std::fs::write(
        request.app.join("app.forma"),
        "forma plain\ntheme\n  AccentColor = light-dark(#654321, #cba987)\n",
    )
    .unwrap();
    let html = page(&request);
    for rule in [
        ":root{--exact-accent:light-dark(#654321ff, #cba987ff);--exact-linktext:var(--exact-accent);",
        "html,body{accent-color:var(--exact-accent)}",
        "html{color-scheme:light dark}",
        "accent-color:#224466ff;--exact-accent:#224466ff;",
    ] {
        assert!(html.contains(rule), "{rule}\n{html}");
    }
    assert!(
        !html.contains("accent-color:var(--exact-accent,auto);"),
        "{html}"
    );
    // A live fragment keeps its sheet, which no development edit can replace.
    request.fragment = Some("host".into());
    let html = page(&request);
    for part in [
        "<style data-exact-mode-sheet>",
        ":scope{accent-color:var(--exact-accent)}",
        "if(n!==modeSheet)",
    ] {
        assert!(html.contains(part), "{part}\n{html}");
    }
    let fragment = crate::tokens::Design::read_fragment(&request.app, "host").unwrap();
    let refusal = fragment.prepare_token_edit("AccentColor", "#006400");
    assert!(refusal.err().unwrap().contains("a fragment's accent"));
    let design = crate::tokens::Design::read(&request.app).unwrap();
    let edit = design.prepare_token_edit("AccentColor", "#006400").unwrap();
    let sheet = edit.table["edit_css"].as_str().unwrap();
    assert!(sheet.contains(":root{--exact-accent:#006400ff;"), "{sheet}");
}

pub(crate) const COMPARED: &str = r#"component App:
  state picked = 1
  state same = [picked] == [1]
  state seen = false
  action run:
    picked = 5
    seen = true
  view:
    column:
      button "Run" press=run testId="run"
      text same.toString() testId="same"
      text picked.toString() testId="picked"
      if seen:
        text "Seen" testId="seen"
"#;

#[test]
fn a_comparison_at_the_start_of_a_page_finds_its_helper() {
    let later = COMPARED
        .replace("same = [picked] == [1]", "same = true")
        .replace(
            "picked = 5\n    seen = true",
            "seen = [picked] == [1]\n    picked = 5",
        );
    let guarded = r#"routes nav:
  home "/"
  private "/private":
    when [draft] == [saved] else redirect home
  notfound render=build
component App:
  state draft = 1
  state saved = 1
  action edit:
    draft = 2
  view:
    column:
      for tab in nav.tabs key=tab.name:
        for entry in tab.stack key=entry.id:
          column navigationKey=`${entry.id}`:
            button "Edit" press=edit
"#;
    for (app, first, early) in [
        (COMPARED, "let s0=", true),
        (&later, "let s0=", false),
        (guarded, "routeGuardEnforce();", true),
    ] {
        for development in [false, true] {
            let (_dir, mut request) = crate::regressions_tests::fixture(app);
            request.development = development;
            let site = crate::prepare(&request).unwrap();
            let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
            assert_eq!(html.matches("const equal=").count(), 1);
            let helper = html.find("const equal=").unwrap();
            assert_eq!(helper < html.find(first).unwrap(), early, "{app}");
        }
    }
}
