#[cfg(test)]
const _: &str = include_str!("../ratchets/browser_commands.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/routed_link_input.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/navigate_input.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/navigate_attachment.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/routed_href.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/routed_link_ink.toml");
#[cfg(test)]
const _: &str = include_str!("../ratchets/fragment_href.toml");
use super::*;
use std::process::Command;

#[test]
fn seeded_static_pages_share_the_live_url_reader() {
    let source = r#"routes nav:
  home "/" render=build
  item "/item/:id" render=build pages=range(16).map(n => `p${n}`)
component App:
  view:
    column:
"#;
    let row = r#"      text top(nav).url padding=12 font-size=15 border-radius=8 opacity=(top(nav).fragment == "dim" ? 0.5 : 1)
"#;
    let (_temp, mut request) = regressions_tests::fixture(&format!("{source}{}", row.repeat(4)));
    request.development = false;
    let site = prepare(&request).unwrap();
    let sessions: Vec<_> = site
        .files
        .iter()
        .filter(|(path, _)| path.starts_with("assets/session."))
        .collect();
    assert_eq!(sessions.len(), 1);
    let (path, script) = sessions[0];
    let script = std::str::from_utf8(script).unwrap();
    assert!(script.contains("\"p15\"") && script.contains("padding:12px"));
    for n in 0..16 {
        let file = format!("item/p{n}/index.html");
        let html = std::str::from_utf8(&site.files[&file]).unwrap();
        assert_eq!(html.matches(&format!(">/item/p{n}<")).count(), 4);
        assert_eq!(html.matches("padding:12px").count(), 4, "{html}");
        assert!(!html.contains("class="), "{html}");
        assert!(html.contains(&format!(r#"src="/{path}""#)));
        assert!(!html.contains("\"p15\""));
    }
}

#[test]
fn seeded_client_shell_names_the_script_after_css_expansion() {
    let source = r##"routes nav:
  home "/"
    item "/items/:id"
component App:
  state items = ["A", "B", "C", "D"]
  action add:
    items = items.concat(["E"])
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      for it in items key=it:
        column backgroundMaterial=(items.length > 4 ? "glass" : "none"):
          text it padding=12 color="#1c1917" font-size=15
      button "Add" press=add
"##;
    let (_temp, mut request) = regressions_tests::fixture(source);
    request.development = false;
    std::fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    let site = prepare(&request).unwrap();
    let (path, script) = site
        .files
        .iter()
        .find(|(name, _)| name.starts_with("assets/session."))
        .unwrap();
    let digest = format!("{:x}", Sha256::digest(script));
    assert_eq!(path, &format!("assets/session.{}.js", &digest[..12]));
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(html.contains(&format!(r#"src="/{path}""#)));
    assert!(html.contains("[data-exact-material=glass]"));
}

#[test]
fn request_routes_preserve_the_full_session_from_entry() {
    let scalar = include_str!("../tests/routes/history-commits-scalar.contract");
    let item = "    item \"/items/:id\"\n";
    assert_eq!(scalar.matches(item).count(), 1);
    let button_only = scalar.replace(item, "    item \"/items/:id\" render=request\n");
    let linked = include_str!("../tests/routes/cold-detail-router.contract");
    let depth = linked.replace("stack(nav).length", "depth(nav)");
    for source in [&*button_only, linked, &depth] {
        let (_temp, mut request) = super::regressions_tests::fixture(source);
        request.development = false;
        let default = build(&request);
        request.out = request.out.with_file_name("full");
        let full = build_with_cold_entries(&request, ColdEntries::Full);
        assert_eq!(full.exit_code, 0, "{:?}", full.findings);
        assert_eq!(default.exit_code, 0, "{:?}", default.findings);
        assert!(default.result["regions"].is_null());
        let hashes = |publication: Envelope| {
            publication
                .artifacts
                .into_iter()
                .map(|file| file.revision)
                .collect::<Vec<_>>()
        };
        assert_eq!(hashes(default), hashes(full));
    }
}

#[test]
fn request_routes_without_history_operations_keep_the_deferred_entry() {
    let source = include_str!("../tests/routes/cold-visit.contract");
    let (_temp, mut request) = super::regressions_tests::fixture(source);
    request.development = false;
    let publication = build(&request);
    assert_eq!(publication.exit_code, 0, "{:?}", publication.findings);
    assert!(publication.result["regions"]["continuation"].is_string());
}

#[test]
fn routed_publication_selects_path_binding_and_focus_landing() {
    let app = r#"component App
  state count = 0
  action next
    count = count + 1
  view
    column
      button press=next
        text `${count}`
"#;
    for development in [false, true] {
        for (routes, path_bound, inherits) in [
            ("", false, false),
            ("    item \"/items/:id\"\n", true, false),
            (
                "    item \"/items/:id\"\n      detail \"/items/:id/detail\"\n",
                true,
                true,
            ),
        ] {
            let source = format!("routes nav\n  home \"/\"\n{routes}{app}");
            let (_temp, mut request) = super::regressions_tests::fixture(&source);
            request.development = development;
            let result = build(&request);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
            for (helper, selected) in [
                ("function routeParams(", path_bound),
                ("const urlEncode=", path_bound),
                ("function routeAncestor(", inherits),
                ("function routeArrive(", true),
                ("replace cannot change the root route", development),
            ] {
                assert_eq!(html.contains(helper), selected, "{routes:?} {helper}");
            }
        }
    }
}
#[test]
#[ignore = "Chrome process startup is qualified hourly"]
fn route_shell_builds_one_document_per_pattern() {
    let source="routes nav\n  home \"/\" render=build\n    item \"/items/:id\"\n  entry \"/entries/:id\"\n  notfound render=build\ncomponent App\n  view\n    column\n      text top(nav).url role=\"heading\" aria-level=3 testId=\"url\"\n      text searchParam(top(nav), \"q\") testId=\"query\"\n      text `${depth(nav)}` testId=\"depth\"\n      text fragment(top(nav)) testId=\"fragment\"\n      if fragment(top(nav)) == \"heading\"\n        text \"Fragment heading\" role=\"heading\" aria-level=4 testId=\"conditional-heading\"\n      if top(nav).name == \"notfound\"\n        text \"Missing\" testId=\"missing\"\n";
    let (_temp, mut request) = super::regressions_tests::fixture(source);
    request.development = false;
    let manifest = request.app.join("app.json");
    let original = std::fs::read(&manifest).unwrap();
    let mut exact_host: serde_json::Value = serde_json::from_slice(&original).unwrap();
    exact_host["web_host"] = json!("exact-path");
    std::fs::write(&manifest, serde_json::to_vec(&exact_host).unwrap()).unwrap();
    let refused = build(&request);
    assert_eq!(refused.exit_code, 1);
    assert!(refused.findings[0]
        .message
        .contains("Route /items/:id needs a pattern-capable host"));
    assert!(!request.out.exists());
    std::fs::write(&manifest, &original).unwrap();
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    println!("URL shell bytes: {}", result.result["files"]);
    assert!(request.out.join("routes/1.html").exists());
    let table = std::fs::read_to_string(request.out.join("routes.json")).unwrap();
    assert!(table.contains("/items/:id"));
    let compare = |site: &std::path::Path| {
        Command::new("bun")
            .args(["test", "web/tests/routes/browser.test.mjs"])
            .args(["--test-name-pattern", "routes shell"])
            .env("EXACT_ROUTES_SHELL", site)
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
            .output()
            .unwrap()
    };
    let control = compare(&request.out);
    let diagnostic = |result: &std::process::Output| {
        format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        )
    };
    assert!(control.status.success(), "{}", diagnostic(&control));
    println!("{}", diagnostic(&control));
    for (seed, from, to) in [
        (
            "form-query",
            "urlDecode(v)",
            "urlDecode(v.replaceAll('+','%20'))",
        ),
        (
            "stale-fragment",
            "nav[5]=location.hash.slice(1);patch(r,view());",
            "patch(r,view());",
        ),
        ("heading-element", "tag:'h4'", "tag:'div'"),
        ("depth", "String(visitCount)", "String(1)"),
    ] {
        let mutant = request.out.with_file_name(seed);
        let mut prepared = prepare(&request).unwrap();
        let mut changed = false;
        for (name, bytes) in &mut prepared.files {
            if name.ends_with(".html") {
                let original = String::from_utf8(bytes.clone()).unwrap();
                let seeded = original.replace(from, to);
                changed |= seeded != original;
                *bytes = seeded.into_bytes();
            }
        }
        assert!(changed);
        output::publish(&mutant, prepared.files).unwrap();
        let result = compare(&mutant);
        assert!(
            !result.status.success(),
            "{seed} must fail the same Chrome comparison"
        );
        assert!(
            diagnostic(&result).contains("AssertionError"),
            "{}",
            diagnostic(&result)
        );
        println!("emitted URL seed refused by Chrome: {seed}");
    }
}

#[test]
fn parallel_route_projection_is_byte_identical_to_sequential() {
    let mut items = String::new();
    for i in 1..=24 {
        items.push_str(&format!(
            "    Item(slug=\"item-{i}\", title=\"Item {i}\", body=\"Parallel route projection parity check item {i}.\"),\n"
        ));
    }
    let source = format!(
        r##"type Item = {{ slug: string, title: string, body: string }}
fn allItems() -> Item[] = [
{items}]
routes nav
  home "/" render=build
  item "/items/:slug" render=build pages=allItems().map(i => i.slug)
  notfound render=build
component App
  state q = ""
  state tab = "a"
  derive items = allItems()
  derive cur = top(nav)
  derive active = cur.name == "item" ? first(items.filter(i => i.slug == cur.params.slug)) : none
  action follow(u: string)
    nav = go(nav, u)
  action editQ(v: string)
    q = v
  action pick(t: string)
    tab = t
  view
    column navigationKey=`${{cur.id}}` navigate=follow padding=16 background-color="#ffffff"
      header padding=12 background-color="#f8fafc"
        link href=path("home")
          text "Home"
        input type="text" value=q input=editQ aria-label="Search" padding=8
      if cur.name == "home"
        column gap=8 padding=12
          h1 "Catalog"
          for it in items key=it.slug
            link href=path("item", it.slug) padding=8
              text it.title
      elif cur.name == "item":
        match active
          case some(it)
            column gap=8 padding=12 background-color="#f5f5f4" border-radius=8
              head title=it.title description=it.body
              h1 it.title
              text it.body
              row role="tablist" gap=8
                button role="tab" press=pick("a") padding=8
                  text "A"
                button role="tab" press=pick("b") padding=8
                  text "B"
              text (tab == "a" ? it.title : it.body)
          case none
            text "Missing"
      else
        text "404"
"##
    );
    let (_temp, mut request) = super::regressions_tests::fixture(&source);
    request.development = false;

    let build = |threads| {
        let mut census = census::Census::default();
        std::rc::Rc::get_mut(&mut census.publication_work)
            .unwrap()
            .available_threads = Some(threads);
        let publication = prepare_recorded(&request, &mut census).unwrap();
        assert!(census.route_cases.len() >= 25);
        assert_eq!(census.publication_work.native_route_invariants.get(), 1);
        assert_eq!(
            census.publication_work.projection_threads.borrow().len(),
            if threads == 1 { 0 } else { threads }
        );
        publication
    };
    let par = build(4);
    let seq = build(1);
    assert_eq!(
        par.files, seq.files,
        "parallel and sequential files must be byte-identical"
    );
    assert_eq!(par.statuses, seq.statuses);
    assert_eq!(par.closure, seq.closure);
    assert_eq!(par.static_route_reasons, seq.static_route_reasons);
    assert_eq!(par.long_list_hints, seq.long_list_hints);
}

#[cfg(debug_assertions)]
fn project_on_four_threads(view: &str) -> (Prepared, std::sync::Arc<census::RouterWork>) {
    use std::fmt::Write as _;
    let mut source = String::from("routes nav\n  home \"/\" render=build\n");
    for n in 1..16 {
        writeln!(source, "  r{n} \"/r{n}\" render=build").unwrap();
    }
    source.push_str(view);
    let (_temp, mut request) = super::regressions_tests::fixture(&source);
    request.development = false;
    let mut census = census::Census::default();
    let work = std::sync::Arc::new(census::RouterWork::default());
    let counters = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
    counters.available_threads = Some(4);
    counters.routing = Some(work.clone());
    let prepared = prepare_recorded(&request, &mut census).unwrap();
    assert!(prepared.files.len() >= 16, "{:?}", prepared.files.keys());
    let threads = census.publication_work.projection_threads.borrow().len();
    assert_eq!(threads, 4);
    (prepared, work)
}

#[test]
#[cfg(debug_assertions)]
fn route_projection_threads_share_one_index_and_routing_table() {
    let (_, work) = project_on_four_threads(
        r#"component App
  view
    column
      text top(nav).name
      link href=path("home")
        text "Home"
"#,
    );
    let (metadata, table_checks, launches) = work.counts();
    assert_eq!(launches, 16);
    let indexes = work.indexes.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!((indexes, metadata, table_checks), (1, 1, 1));
}

#[test]
#[cfg(debug_assertions)]
fn route_projection_threads_share_constant_guards() {
    let (prepared, work) = project_on_four_threads(
        r#"component App
  view
    column
      if top(nav).name == "home"
        if true
          row role="tablist"
            button "A" role="tab"
            button "B" role="tab"
      link href=path("home")
        text "Home"
"#,
    );
    assert_eq!(
        work.guard_scans.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    let helpers: Vec<_> = prepared
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".html"))
        .filter(|(_, bytes)| std::str::from_utf8(bytes).unwrap().contains("ArrowRight"))
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(helpers, ["index.html"]);
}

/// A document of a shared publication carries its own route's rules, so the last route's
/// template brings the material that the other documents lack.
#[test]
fn seeded_shared_route_template_brings_its_material() {
    let mut source = String::from("routes nav:\n  home \"/\" render=request\n");
    for n in 1..=9 {
        source += &format!("  s{n} \"/s{n}/:id\" render=request\n");
    }
    source += r#"component App:
  derive page = top(nav).name
  state on = false
  action toggle:
    on = !on
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=`${top(nav).id}` navigate=follow:
      if page == "s9":
        button "Toggle" press=toggle backgroundMaterial=(on ? "glass" : "none")
"#;
    for n in 1..=8 {
        source += &format!("      if page == \"s{n}\":\n        link \"Last\" href=\"/s9/x\"\n");
    }
    let (_temp, mut request) = regressions_tests::fixture(&source);
    request.development = false;
    let site = crate::prepare_recorded(&request, &mut crate::census::Census::default()).unwrap();
    let has = |file: &str| {
        let text = std::str::from_utf8(&site.files[file]).unwrap();
        text.contains(":where([data-exact-material=glass])")
    };
    assert!(!has("routes/2.html") && has("routes/9.html"));
    assert!(site
        .files
        .keys()
        .any(|file| file.starts_with("regions/") && has(file)));
}

/// Every name in the table keeps its own filter and tints, and a state that nothing writes
/// leaves only the branch it selects.
#[test]
fn seeded_materials_publish_their_table_rows() {
    let publish_on = |element: &str, material: &str| {
        let source = format!(
            "component App:\n  state fixed = false\n  state on = false\n  action flip:\n    on = !on\n  view:\n    column:\n      {element} backgroundMaterial={material}:\n        text \"A\"\n"
        );
        let (_temp, mut request) = regressions_tests::fixture(&source);
        request.development = false;
        let site =
            crate::prepare_recorded(&request, &mut crate::census::Census::default()).unwrap();
        String::from_utf8(site.files["index.html"].clone()).unwrap()
    };
    let publish = |material: &str| publish_on("column", material);
    let glass = publish("\"glass\"");
    assert!(glass.contains("light-dark(#ffffffb3,#262629b3)"));
    let tinted = |name: &&&str| **name != "progressive-blur";
    for name in exact_kernel_style::generated::MATERIALS
        .iter()
        .filter(tinted)
    {
        let row = exact_kernel_style::generated::material(name).unwrap();
        let html = publish(&format!("\"{name}\""));
        assert!(html.contains(&format!(
            "[data-exact-material={name}]{{--exact-tint:light-dark("
        )));
        assert!(html.contains(&format!("blur({}px) saturate({}%)", row.blur, row.saturate)));
        assert!(html.contains(&format!(r#"data-exact-material="{name}""#)));
        assert!(!html.contains("<script"));
        // Reduced transparency and forced colors leave the opaque page color.
        assert!(html.contains(&format!(
            "@media (prefers-reduced-transparency:reduce),(forced-colors:active){{:where([data-exact-material={name}]){{background-color:Canvas}}[data-exact-material={name}]{{--exact-tint:Canvas!important;backdrop-filter:none!important}}}}"
        )));
    }
    for unpainted in ["\"none\"", "(fixed ? \"glass\" : \"none\")"] {
        let html = publish(unpainted);
        assert!(!html.contains("material") && !html.contains("<script"));
        // A button that cannot paint keeps the plain reset.
        assert!(!publish_on("button press=flip", unpainted).contains("--exact-tint"));
    }
    assert_eq!(publish("(fixed ? \"none\" : \"glass\")"), glass);
}

/// The blur of a `progressive-blur` box fades out in a layer under the box's content, at the
/// authored radius or the table's.
#[test]
fn seeded_progressive_blur_fades_in_its_own_layer() {
    let publish = |view: &str| {
        let source = format!(
            "component App:\n  state on = false\n  state many = 0\n  action flip:\n    on = !on\n    many = many + 1\n  view:\n    column:\n      button \"Flip\" press=flip\n      {view}\n"
        );
        let (_temp, mut request) = regressions_tests::fixture(&source);
        request.development = false;
        crate::prepare_recorded(&request, &mut crate::census::Census::default())
            .map(|site| String::from_utf8(site.files["index.html"].clone()).unwrap())
    };
    let blur = r#"backgroundMaterial="progressive-blur""#;
    let html = publish(&format!("row {blur}")).unwrap();
    let marked = "[data-exact-material=progressive-blur]";
    assert!(html.contains(&format!(":where({marked}){{position:relative;isolation:isolate;--exact-blur:16px}}{marked}{{backdrop-filter:none!important}}")));
    assert!(html.contains(
        "backdrop-filter:blur(var(--exact-blur));mask-image:linear-gradient(#000,#0000 calc(100% - .5px))"
    ));
    assert!(html.contains(&format!("{marked}::after{{display:none}}")));
    assert!(!html.contains("data-exact-blur"));
    for (radius, shown) in [("24", "24"), ("0", "0"), ("-4", "0"), ("250", "100")] {
        let html = publish(&format!("row {blur} progressiveBlurRadius={radius}")).unwrap();
        assert!(
            html.contains(&format!(r#"data-exact-blur="{shown}""#)),
            "{radius}"
        );
        assert!(html.contains(&format!(
            r#"[data-exact-blur="{shown}"]{{--exact-blur:{shown}px}}"#
        )));
    }
    let html = publish(&format!("row {blur} progressiveBlurRadius=(on ? 24 : 0)")).unwrap();
    for shown in ["24", "0"] {
        assert!(html.contains(&format!(
            r#"[data-exact-blur="{shown}"]{{--exact-blur:{shown}px}}"#
        )));
    }
    // Neither a radius without end nor an element without a layer can be published.
    assert!(publish(&format!("row {blur} progressiveBlurRadius=many")).is_err());
    for (element, name) in [
        ("input value=\"A\" aria-label=\"A\"", "input"),
        ("scroll height=80", "scroll"),
        ("scroll height=80 scroll-restoration=\"manual\"", "scroll"),
        ("column height=80 overflow-y=\"auto\"", "scroll"),
    ] {
        let refused = format!("{:?}", publish(&format!("{element} {blur}")).unwrap_err());
        let expected = format!("a {name} cannot show progressive-blur; put it on a box around it");
        assert!(refused.contains(&expected), "{refused}");
    }
    publish(&format!("column overflow=\"hidden\" {blur}")).unwrap();
}
