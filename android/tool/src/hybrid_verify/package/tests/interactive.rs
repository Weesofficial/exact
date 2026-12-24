use super::*;
use exact_plan::EventKind;

const COUNTER: &str = include_str!("../../../../../../toolchain/android/counter.contract");

#[test]
fn seeded_source_counter() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"com.exact.counter","name":"Counter"}}"#,
    )
    .unwrap();
    let compile = |source: &str| {
        fs::write(app.join("app.contract"), source).unwrap();
        android::compile(app, None, true)
    };

    let kotlin = crate::workspace().unwrap().join(android::KOTLIN);
    for (signature, amount, counted) in [("", "1", false), ("(e: MouseEvent)", "e.detail", true)] {
        let plan = compile(&format!(
            r#"component Counter:
  state count = 0
  action increment{signature}:
    count = count + {amount}
  view:
    button "Increment" press=increment
"#,
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&kotlin, app).unwrap();
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_press_detail"),
            counted
        );
        assert_eq!(
            sources.contains(&kotlin.join("press/PressDetail.kt")),
            counted
        );
        assert_eq!(
            sources.contains(&kotlin.join("PressDetailStub.kt")),
            !counted
        );
    }
    let mut plan = compile(COUNTER).unwrap();
    let mut session = exact_core_link::boot(
        &plan,
        1,
        Default::default(),
        exact_core_plan::StyleColumn::Material,
    )
    .unwrap();
    let add = session.target("add").unwrap();
    for (i, text) in ["Count: 0", "Count: 1", "Count: 2"].into_iter().enumerate() {
        if i != 0 {
            session.dispatch(add, EventKind::Press, None).unwrap();
        }
        assert_eq!(
            session
                .reader()
                .get(session.target("count").unwrap())
                .unwrap()
                .text,
            text
        );
        assert_eq!(session.target("status").is_some(), i != 0);
        let frame = session.take_revision().unwrap();
        session.acknowledge(frame.epoch).unwrap();
    }
    plan.handlers[0].event = EventKind::Longpress;
    assert!(check_resource_plan(None, &plan).is_err());
    for seed in [
        "component App:\n  view:\n    column:\n      :hover:\n        opacity=0.5\n      text \"Example\"\n".to_owned(),
        COUNTER.replace("count = 0", "count = 0 persist"),
        COUNTER.replace("count + 1", "count + 1\n    blur()"),
        COUNTER.replace("width=220", "width=count"),
        COUNTER.replace("if count > 0:", "for i in [1, 2] key=i:"),
    ] {
        let error = compile(&seed).unwrap_err();
        assert!(error.contains("host-pack"), "{error}\n{seed}");
    }
}

const EDITOR: &str = include_str!("../../../../../../toolchain/android/editor.contract");

#[test]
fn seeded_source_negative_rows() {
    let dir = tempfile::tempdir().unwrap();
    write_contract(dir.path(), &EDITOR.replace(r#"["One", "Two"]"#, "[-1, 2]"));
    android::compile(dir.path(), None, true).unwrap();
}

#[test]
fn seeded_source_nested_keys() {
    let dir = tempfile::tempdir().unwrap();
    let nested = EDITOR.replace("\r\n", "\n").replace(
        "for row in rows key=row:\n        ",
        "for outer in rows key=outer:\n        for row in rows key=row:\n          ",
    );
    assert!(nested.contains("for outer in rows key=outer:"));
    write_contract(dir.path(), &nested);
    android::compile(dir.path(), None, true).unwrap();
    write_contract(dir.path(), &nested.replace("key=row", "key=outer"));
    assert!(android::compile(dir.path(), None, true)
        .unwrap_err()
        .contains("host-pack"));
}

#[test]
fn seeded_source_editor() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    write_contract(app, EDITOR);
    let plan = android::compile(app, None, true).unwrap();
    assert!(!exact_core_plan::lists::places(&plan));
    assert!(!exact_core_plan::needs_date_picker(&plan));
    assert!(!exact_core_link::plan_uses_field_commands(&plan));
    assert!(!exact_core_link::plan_uses_growing_textarea(&plan));
    assert!(!exact_core_link::plan_uses_element_scroll(&plan));
    let mut session = exact_core_link::boot(
        &plan,
        1,
        Default::default(),
        exact_core_plan::StyleColumn::Material,
    )
    .unwrap();
    let field = session.target("name").unwrap();
    for value in ["Ada", "Bea", ""] {
        session
            .dispatch(field, EventKind::Input, Some(exact_plan::Value::str(value)))
            .unwrap();
        assert_eq!(session.target("status").is_some(), !value.is_empty());
        let reader = session.reader();
        let texts: Vec<_> = (0..)
            .map_while(|i| reader.node_at(i))
            .map(|node| node.text.try_string().unwrap())
            .filter(|text| text.contains(": "))
            .collect();
        assert_eq!(texts, [format!("One: {value}"), format!("Two: {value}")]);
    }
    for seed in [
        EDITOR.replace("input value", "input type=\"password\" value"),
        EDITOR.replace("value=draft", "value=\"fixed\""),
        EDITOR.replace("key=row", "key=draft"),
        EDITOR.replace("key=row", "key=`${row}:${draft}`"),
        EDITOR.replace("input=edit", "change=edit"),
    ] {
        write_contract(app, &seed);
        let error = android::compile(app, None, true).unwrap_err();
        assert!(error.contains("host-pack"), "{error}\n{seed}");
    }
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_editor_from_checkout() {
    let dir = tempfile::tempdir().unwrap();
    write_contract(dir.path(), EDITOR);
    export_apk(&package_source(dir.path()), "EXACT_ANDROID_EDITOR_APK");
}

#[test]
fn seeded_conditional_inline_background() {
    for branch in ["", "        text \"old\"\n      else:\n"] {
        let source = format!(
            "component App:\n  state count = 0\n  view:\n    text:\n      text \"Total \"\n      if count > 0:\n{branch}        text \"new\" background-color=\"#ffff00\"\n"
        );
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"com.exact.counter","name":"Counter"}}"#,
        )
        .unwrap();
        fs::write(app.join("app.contract"), source).unwrap();
        let error = android::compile(app, None, true).unwrap_err();
        assert!(error.contains("inline text run"), "{error}");
    }
}

#[test]
fn seeded_installed_plain_hosts_require_matching_recipes() {
    let dir = tempfile::tempdir().unwrap();
    let core = dir.path();
    let app = core.join("app");
    let hello = core.join("examples/hello");
    let image = app.join("assets/sample.png");
    fs::create_dir_all(app.join("assets")).unwrap();
    fs::write(&image, b"image").unwrap();
    fs::create_dir_all(&hello).unwrap();
    let store = |name: &str, plan: Plan| {
        let path = core.join("android").join(name);
        fs::create_dir_all(&path).unwrap();
        let zip = crate::hybrid_fixture::build_zip(&[(HYBRID_PLAN, &plan.encode(), 0)], false);
        fs::write(path.join("unsigned.apk"), zip).unwrap();
    };
    store("", hello_plan(&hello, r#"text "Hello world""#));
    write_app(&app, CARD);
    let source = app.join("app.contract");
    let check = || android::check_installed(core, Some(&app));
    let hosts = core.join("android");
    let prepare = || android::prepare(&app, Some(&hosts), false, false);
    let card = include_str!("../../../../../../toolchain/android/card.contract");
    for (name, body, changed) in [
        (
            "counter",
            COUNTER,
            COUNTER.replace("count + 1", "count + 2"),
        ),
        ("editor", EDITOR, EDITOR.replace("draft !=", "draft ==")),
        ("card", card, card.replace("padding=8", "padding=9")),
    ] {
        fs::write(&source, body).unwrap();
        assert!(check().is_err());
        store(name, android::compile(&app, None, true).unwrap());
        check().unwrap();
        assert!(prepare().err().unwrap().contains("DEX"));
        let dex = hosts.join(name).join("dex");
        fs::create_dir(&dex).unwrap();
        fs::write(dex.join("classes.dex"), b"dex").unwrap();
        assert!(prepare().is_ok());
        assert!(android::prepare(&app, Some(&hosts), true, true).is_err());
        fs::write(&source, changed).unwrap();
        assert!(check().unwrap_err().contains("Restage"));
        assert!(prepare().err().unwrap().contains("Restage"));
    }
    fs::write(&source, EDITOR.replace("Editing", "Typing")).unwrap();
    check().unwrap();
    assert!(prepare().is_ok());
    fs::write(&source, EDITOR.replace("One", "Other")).unwrap();
    assert!(check().unwrap_err().contains("Restage"));
    assert!(prepare().err().unwrap().contains("Restage"));
    write_app(&app, CARD);
    check().unwrap();
    fs::remove_file(image).unwrap();
    assert!(check().unwrap_err().contains("sample.png"));
}
