use exact_plan::{asm::Asm, Code, EventKind, Opcode, Stdlib};
use std::{fs, process::Command};

#[test]
fn controls_mounted_after_entry_keep_their_styles_in_both_route_views() {
    let source = r##"routes nav:
  home "/"
  second "/second/:id" render=request
component App:
  state n = 0
  action step:
    n = n + 1
  view:
    column:
      if top(nav).name == "home":
        link "Second" href="/second/item"
      if top(nav).name == "second":
        link "Home" href="/"
        if n > 0:
          button "Tool" appearance="none":
            :hover:
              background-color="#ff0000"
      button `Step ${n}` press=step
"##;
    let (dir, built) = crate::tests::build_app(
        r#"{"app":{"id":"test.store","name":"Store"}}"#,
        source,
        false,
    );
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let regions = &built.result["regions"];
    assert!(regions["continuation"].is_string());
    let template = regions["templates"]["second"].as_str().unwrap();
    for path in ["routes/1.html", template.trim_start_matches('/')] {
        let script = fs::read_to_string(dir.path().join("out").join(path)).unwrap();
        assert!(script.contains("'data-exact-control'"), "{path}");
    }
}

#[test]
fn split_scripts_adopt_the_rows_already_in_a_virtualized_list() {
    let source = r##"routes nav:
  home "/" render=build
  item "/item/:id" render=request
component App:
  state more = false
  action show:
    more = true
  view:
    column:
      button "Show" press=show
      if top(nav).name == "home":
        link "Item" href="/item/a"
        list virtualized=true height=200:
          for name in (more ? ["b"] : []) key=name:
            text name
      if top(nav).name == "item":
        link "Home" href="/"
        list virtualized=true height=200:
          for name in (more ? ["b"] : ["a"]) key=name:
            text name
"##;
    let (dir, built) = crate::tests::build_app(
        r#"{"app":{"id":"test.lists","name":"Lists"}}"#,
        source,
        false,
    );
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let read = |path: &str| fs::read_to_string(dir.path().join("out").join(path)).unwrap();
    let continuation = built.result["regions"]["continuation"].as_str().unwrap();
    for (path, published, adopts) in [
        ("routes/1.html", true, true),
        // This list is empty in the markup, so its first script has nothing to adopt.
        ("index.html", false, false),
        (continuation.trim_start_matches('/'), false, true),
    ] {
        let text = read(path);
        assert_eq!(text.contains("data-window-item="), published, "{path}");
        assert_eq!(text.contains("windowAdopt(state,rows);"), adopts, "{path}");
        let retires = text.contains("regionState.retire=()=>{hidden=true;windowDropTree(r);");
        assert_eq!(retires, path.ends_with(".html"), "{path}");
    }
}

#[test]
fn cold_timers_use_the_full_route_table_for_parameter_positions() {
    let source = r#"routes nav
  home "/" render=build
  early "/early/:zone/:day" render=request
  late "/late/:day/:time/:zone" render=request
component App
  view
    text "Calendar"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = super::Plan::new(&compiled);
    let prelude = super::cold::Prelude::default();
    let late = prelude.timer_route(&plan, 2);
    let early = prelude.timer_route(&plan, 1);
    let local = late.replace("coldParams[0]", "coldParams[2]");
    let run = crate::tests::bun::run(&format!(
        r#"
        function early(location){{{early}return routeTop()[4]}}
        function late(location){{{late}return routeTop()[4]}}
        function local(location){{{local}return routeTop()[4]}}
        const visit={{pathname:'/late/tu/noon/west',search:''}};
        console.log(JSON.stringify([late(visit),early({{pathname:'/early/east/mo',search:''}}),local(visit)]));
    "#
    ));
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let values: Vec<Vec<String>> = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(values[0], ["west", "tu", "noon"]);
    assert_eq!(values[1], ["east", "mo", ""]);
    assert_eq!(values[2], ["", "tu", "west"]);
}

const APP: &str = r#"
routes nav
  home "/" render=build
    item "/items/:id" render=request
    other "/other" render=request
    later "/later" render=request
EXTRA
component App
  state count = 0
  state target = "/later"
  action firstRoute(url: string)
    nav = go(nav, "/other")
  action secondRoute
    nav = go(nav, target)
    count = count + 1
  action increment
    count = count + 1
  view
    main navigationKey=`${top(nav).id}` navigate=firstRoute
      if top(nav).name == "home"
        link href=path("item", "one") testId="open"
          text "Open item"
      if top(nav).name == "item"
        text "Item" testId="item"
      if top(nav).name == "other"
        column
          button press=secondRoute
            text "Secondary action"
          text "Other" testId="other"
          link href="/items/one" testId="next"
            text "Next"
      if top(nav).name == "later"
        text "Later" testId="later"
      button press=increment testId="increment"
        text count.toString() testId="count"
"#;

#[test]
#[ignore = "runs both publications in Chromium"]
fn typed_navigate_handlers_publish_the_selected_route() {
    let temporary = tempfile::tempdir().unwrap();
    let app = temporary.path().canonicalize().unwrap();
    let entry = app.join("app.contract");
    fs::write(
        app.join("app.json"),
        include_str!("../tests/route-loading/app.json"),
    )
    .unwrap();
    for count in [4, 32] {
        let extra = (4..count)
            .map(|i| format!("    unused{i} \"/unused/{i}\" render=request\n"))
            .collect::<String>();
        for development in [true, false] {
            for shape in ["destination", "filter", "destination-seed", "filter-seed"] {
                let seeded = shape.ends_with("-seed");
                if seeded && (count != 4 || development) {
                    continue;
                }
                let source = APP.replace("EXTRA", &extra);
                let source = if shape == "destination-seed" {
                    source.replace("nav = go(nav, target)", "nav = go(nav, \"/items/one\")")
                } else {
                    source
                };
                fs::write(&entry, source).unwrap();
                let mut checked =
                    contract::compile_path_mapped_with_omissions(&entry, development).unwrap();
                let plan = &mut checked.0;
                // Navigation roots and callback expressions are restricted in source.
                // Exercise the corresponding handler and action records at the plan boundary.
                let second = plan
                    .handlers
                    .iter()
                    .position(|h| {
                        let action = plan.action(h.action);
                        plan.str(action.name) == "secondRoute"
                    })
                    .unwrap();
                let owner = plan
                    .nodes
                    .iter()
                    .position(|n| n.handlers.iter().any(|h| h.0 as usize == second))
                    .unwrap();
                let nodes = plan.nodes.to_mut();
                let parent = nodes[owner].parent.unwrap().0 as usize;
                assert_eq!(nodes[parent].handlers.len, 0);
                nodes[parent].handlers = std::mem::take(&mut nodes[owner].handlers);
                plan.handlers[second].event = EventKind::Navigate;
                if shape.starts_with("filter") {
                    let id = plan
                        .handlers
                        .iter()
                        .find(|h| plan.str(plan.action(h.action).name) == "firstRoute")
                        .unwrap()
                        .action;
                    let target = plan
                        .slots
                        .iter()
                        .position(|s| plan.str(s.name) == "target")
                        .unwrap();
                    let mut asm = Asm::new();
                    let end = asm.label();
                    if seeded {
                        asm.load_param(0);
                    } else {
                        asm.load_slot(exact_plan::SlotsId(target as u32));
                    }
                    asm.list(1)
                        .each_item(Opcode::Filter, end)
                        .load_slot(plan.router.unwrap())
                        .load_local(0)
                        .call(Stdlib::Go)
                        .store_slot(plan.router.unwrap())
                        .bool(true)
                        .place(end)
                        .simple(Opcode::Pop);
                    let bytes = asm.finish();
                    plan.actions[id.0 as usize].body = Code {
                        offset: plan.code.len() as u32,
                        len: bytes.len() as u32,
                    };
                    plan.code.to_mut().extend(bytes);
                }
                let out = app.join(format!("{shape}-{count}-{development}"));
                let site = crate::prepare_for(
                    &crate::Build {
                        app: app.clone(),
                        out: out.clone(),
                        development,
                        fragment: None,
                    },
                    &mut crate::census::Census::default(),
                    None,
                    crate::ColdEntries::CompareDeferred,
                    crate::drawing::Transport::Worker,
                    Some(&checked),
                    None,
                    &mut std::path::Path::canonicalize,
                )
                .unwrap_or_else(|findings| panic!("{shape}: {findings:?}"));
                if !development {
                    assert!(
                        site.regions.is_some(),
                        "{shape} must exercise deferred transfer"
                    );
                }
                for (name, bytes) in site.files {
                    let path = out.join(name);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, bytes).unwrap();
                }
                fs::write(
                    out.join("regions.json"),
                    site.regions.unwrap_or_default().to_string(),
                )
                .unwrap();
            }
        }
    }
    let output = Command::new("bun")
        .args(["tests/route-handler-shapes.mjs", app.to_str().unwrap()])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    print!("{}", String::from_utf8_lossy(&output.stdout));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
