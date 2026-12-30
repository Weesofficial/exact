//! Contract calls to native module sources and sends.

const HEAD: &str = "use getCurrentPosition, geolocationStatus, GeolocationPosition, GeolocationStatus from \"@exact/geolocation\"\n";

fn locate(call: &str) -> String {
    format!(
        "component App\n  mutation located as shape GeolocationPosition\n  action locate\n    send located = {call}\n  view\n    button press=locate\n      text \"go\"\n"
    )
}

#[test]
fn fmt_keeps_a_dotted_keyword_tight() {
    let src = format!(
        "{HEAD}{}",
        locate("getCurrentPosition(maximumAge=600000, apple.desiredAccuracy=\"threeKilometers\")")
    );
    let out = contract_syntax::fmt::format(&src).unwrap();
    assert!(
        out.contains("apple.desiredAccuracy=\"threeKilometers\""),
        "{out}"
    );
}

fn bell_app() -> crate::diagnostics::App {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"com.example.reader","name":"Reader"},"packages":{"@fixture/bell":{}}}"#,
    );
    app.write(
        "node_modules/@fixture/bell/package.json",
        include_str!("../bell/package.json"),
    );
    app.write(
        "node_modules/@fixture/bell/exact.json",
        include_str!("../bell/exact.json"),
    );
    for (path, contents) in [
        ("apple/exact.json", include_str!("../bell/apple/exact.json")),
        ("web/exact.json", include_str!("../bell/web/exact.json")),
        ("apple/Bell.swift", include_str!("../bell/apple/Bell.swift")),
        ("web/index.js", include_str!("../bell/web/index.js")),
    ] {
        app.write(&format!("node_modules/@fixture/bell/{path}"), contents);
    }
    app
}

#[test]
fn only_a_used_module_name_consumes_the_fetch_grant() {
    let app = bell_app();
    let path = app.write(
        "app.contract",
        r#"use bellStatus, BellStatus from "@fixture/bell"
component App:
  resource bell = bellStatus() as shape BellStatus else empty()
  resource answer = probe() as shape string else empty()
  view:
    text answer
"#,
    );
    app.write(
        "app.ts",
        r#"export const grants = "net.fetch https://api.example.test";
export function probe() { return typeof fetch; }"#,
    );
    for (name, warnings) in [("bellStatus", 0), ("ring", 1)] {
        let mut interface: serde_json::Value =
            serde_json::from_str(include_str!("../bell/exact.json")).unwrap();
        let row = interface["names"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["source"] == name || row["send"] == name)
            .unwrap();
        row["grants"] = serde_json::json!(["net.fetch"]);
        app.write(
            "node_modules/@fixture/bell/exact.json",
            &interface.to_string(),
        );
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        assert_eq!(
            report
                .diagnostics
                .iter()
                .filter(|d| d.error.id == "grant-stateless-fetch")
                .count(),
            warnings,
            "{name}"
        );
    }
    app.write("http.ts", r#"export { fetch } from "exact:http";"#);
    for module in ["exact:http", "./http", "exact:fetch"] {
        app.write(
            "app.ts",
            &format!(
                r#"export const grants = "net.fetch https://api.example.test";
import {{ fetch }} from "{module}";
export function probe() {{ return typeof fetch; }}"#
            ),
        );
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        assert!(
            !report
                .diagnostics
                .iter()
                .any(|d| d.error.id == "grant-stateless-fetch"),
            "{module}"
        );
    }
    // Only a source that app.ts does not export is the crate's.
    let probe = "export function probe() { return 1; }";
    let sources = r#"["app-sources"]"#;
    for (modules, code, warnings) in [("[]", "", 1), (sources, "", 0), (sources, probe, 1)] {
        app.write(
            "app.ts",
            &format!("export const grants = 'net.fetch https://api.example.test';\n{code}"),
        );
        app.write(
            "app.json",
            &format!(r#"{{"app":{{"id":"org.example.probe","name":"Probe"}},"rust":{{"module":{{"package":"probe"}}}},"modules":{modules}}}"#),
        );
        let report = contract::check_path(&path);
        let found = report.diagnostics.iter();
        let found = found.filter(|d| d.error.id == "grant-stateless-fetch");
        assert_eq!(
            found.count(),
            warnings,
            "{modules} {code}: {:?}",
            report.diagnostics
        );
    }
}

#[test]
fn module_call_repairs_use_the_local_alias() {
    let app = bell_app();
    for (body, id, repair) in [
        (
            "resource last = chime(tag=\"hello\") as shape BellStatus",
            "contract-module-kind",
            "send m = chime(…)",
        ),
        (
            "mutation last as shape BellStatus\n  action go\n    send last = chime(tag=\"hello\")",
            "contract-module-answers",
            "`chime(…)`",
        ),
        (
            "mutation last as shape BellStatus\n  action go\n    send last = checkBell()",
            "contract-module-kind",
            "resource r = checkBell(…)",
        ),
        (
            "action go\n    checkBell()",
            "contract-module-kind",
            "resource r = checkBell(…)",
        ),
    ] {
        let src = format!(
            "use bellStatus as checkBell, ring as chime, BellStatus from \"@fixture/bell\"\ncomponent App\n  {body}\n  view\n    text \"hello\"\n"
        );
        let path = app.write("app.contract", &src);
        let error = contract::compile_path(&path).unwrap_err();
        assert_eq!(error.id, id, "{error:?}");
        assert!(error.message.contains(repair), "{error:?}");
    }
}

#[test]
fn each_native_host_accepts_the_http_import_through_a_relative_module() {
    let app = crate::diagnostics::App::new();
    let path = app.write(
        "app.contract",
        r#"component App:
  mutation saved as shape string
  action persist:
    send saved = save()
  view:
    button "Save" press=persist
"#,
    );
    app.write("api.ts", r#"export { fetch } from "exact:http";"#);
    let mut session = contract::CompileSession::default();
    for spec in ["exact:http", "./api"] {
        app.write(
            "app.ts",
            &format!(
                r#"import {{ fetch }} from "{spec}";
export const grants = "net.fetch https://api.example.test";
export function save() {{ return fetch("https://api.example.test", "POST"); }}"#
            ),
        );
        for host in ["ios", "macos", "android"] {
            let result = session.check_target(&path, Some(host), &mut Default::default());
            assert!(result.is_ok(), "{host}: {:?}", result.err());
        }
    }
}

#[test]
fn only_a_read_can_be_a_one_shot_module_resource() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"sample.cards","name":"Cards"},"packages":["local/item-code","local/cards"]}"#,
    );
    app.write(
        "modules/item-code/module.contract",
        "module:\n  async normalize(value: string) -> string\n",
    );
    app.write(
        "modules/cards/module.contract",
        r#"type SearchPage = { title: string }
module:
  read searchCards(deckID: string, query: string, offset: number) -> SearchPage
  present pickDeck() -> string
"#,
    );
    let compile = |body: &str| {
        let path = app.write(
            "app.contract",
            &format!(
                r#"use normalize from "local/item-code"
use searchCards, SearchPage, pickDeck from "local/cards"
component App:
  state deckID = "birds"
  state query = "red"
  state offset = 0
  {body}
  view:
    text query
"#
            ),
        );
        contract::compile_path(&path)
    };
    let read = "searchCards(deckID=deckID, query=query, offset=offset)";
    let resource = format!("resource page = {read} as shape SearchPage");
    let send =
        "mutation code as shape string\n  action submit:\n    send code = normalize(value=query)";
    let plan = compile(&format!("{resource}\n  {send}")).unwrap();
    let search = plan
        .modules
        .iter()
        .find(|m| plan.str(m.declared) == "searchCards")
        .unwrap();
    assert!(!search.send && !search.live);
    assert_eq!(plan.resources[0].args.len, 1);
    for (body, id, repair) in [
        (
            "resource code = normalize(value=query) as shape string".into(),
            "contract-module-kind",
            "send m = normalize",
        ),
        (
            "resource deck = pickDeck() as shape string".into(),
            "contract-module-kind",
            "send m = pickDeck",
        ),
        (
            format!("mutation page as shape SearchPage\n  action submit:\n    send page = {read}"),
            "contract-module-kind",
            "resource r = searchCards",
        ),
        (
            format!("action submit:\n    {read}"),
            "contract-module-kind",
            "resource r = searchCards",
        ),
        (
            resource.replace("SearchPage", "string"),
            "contract-module-answers",
            "SearchPage",
        ),
        (
            resource.replace(", offset=offset", ""),
            "contract-module-argument",
            "offset",
        ),
        (
            resource.replace(read, "searchCards(deckID, query, offset)"),
            "contract-module-positional",
            "name=value",
        ),
    ] {
        let error = compile(&body).unwrap_err();
        assert_eq!(error.id, id, "{body}: {error:?}");
        assert!(error.message.contains(repair), "{body}: {error:?}");
    }
    app.write(
        "app.ts",
        r#"export {searchCards as search} from "local/cards";"#,
    );
    let error = compile(&resource).unwrap_err();
    assert_eq!(error.id, "contract-module-kind");
    assert!(error.message.contains("searchCards") && error.message.contains("resource"));
}

/// Compiles an app whose local module has one read and one call.
fn typescript_beside_a_read(source: &str, files: &[(&str, &str)]) -> Result<(), String> {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/cards"]}"#,
    );
    app.write(
        "modules/cards/module.contract",
        "module:\n  read lookup(key: string) -> string\n  async save(key: string) -> string\n",
    );
    for (path, text) in files {
        app.write(path, text);
    }
    let entry = app.write(
        "app.contract",
        &format!("component App:\n  resource result = {source}(\"a\") as shape string\n  view:\n    text result\n"),
    );
    match contract::compile_path(&entry) {
        Ok(plan) => {
            assert!(plan
                .modules
                .iter()
                .all(|m| plan.str(m.declared) != "lookup"));
            Ok(())
        }
        Err(error) => {
            assert_eq!(error.id, "contract-module-kind", "{error:?}");
            Err(error.message)
        }
    }
}

const READ_IN_TYPESCRIPT: &str = "Use `lookup` from `local/cards` as a Contract resource. TypeScript can call only `async` operations.";

#[test]
fn a_namespace_import_refuses_only_the_read_it_reaches() {
    let app = |body: &str| {
        let text = format!(
            "import * as cards from \"local/cards\";\nexport async function run(key:string) {{ {body} }}\n"
        );
        typescript_beside_a_read("run", &[("app.ts", &text)])
    };
    app("return cards.save({key});").unwrap();
    for body in [
        "return cards.lookup({key});",
        "return cards[\"lookup\"]({key});",
        "const {lookup} = cards; return lookup({key});",
    ] {
        assert_eq!(app(body).unwrap_err(), READ_IN_TYPESCRIPT, "{body}");
    }
    // A parameter hides the namespace.
    app("const f = (cards:{lookup:string}) => cards.lookup; return f({lookup:key});").unwrap();
}

#[test]
fn an_export_star_refuses_only_the_read_it_reaches() {
    let app = |helper: &str, text: &str| {
        typescript_beside_a_read("run", &[("helper.ts", helper), ("app.ts", text)])
    };
    let star = "export * from \"local/cards\";";
    let call = |name: &str| {
        format!(
            "import {{{name}}} from \"./helper\";\nexport async function run(key:string) {{ return {name}({{key}}); }}"
        )
    };
    app(star, &call("save")).unwrap();
    assert_eq!(app(star, &call("lookup")).unwrap_err(), READ_IN_TYPESCRIPT);
    let namespace = "import * as helper from \"./helper\";\nexport async function run(key:string) { return helper.lookup({key}); }";
    assert_eq!(app(star, namespace).unwrap_err(), READ_IN_TYPESCRIPT);
    // The helper's own export wins over the star.
    let own = format!("{star}\nexport function lookup(row:{{key:string}}) {{ return row.key; }}");
    app(&own, &call("lookup")).unwrap();
    // Contract can also ask `app.ts` for a name that only its star supplies.
    let run = "export async function run(key:string) { return key; }";
    let text = format!("{star}\n{run}");
    app("", &text).unwrap();
    let error = typescript_beside_a_read("lookup", &[("app.ts", &text)]);
    assert_eq!(error.unwrap_err(), READ_IN_TYPESCRIPT);
}

#[test]
fn a_present_operation_is_called_from_contract_and_not_typescript() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/cards"]}"#,
    );
    app.write(
        "modules/cards/module.contract",
        "module:\n  present choose() -> string\n",
    );
    let source = |import: &str, call: &str| {
        format!("{import}component App:\n  mutation choice as shape string\n  action pick:\n    send choice = {call}()\n  view:\n    button \"Choose\" press=pick\n")
    };
    let direct = source("use choose from \"local/cards\"\n", "choose");
    contract::compile_path(&app.write("app.contract", &direct)).unwrap();
    app.write(
        "app.ts",
        "import {choose} from \"local/cards\";\nexport async function ask() { return await choose(); }\n",
    );
    let entry = app.write("app.contract", &source("", "ask"));
    let error = contract::compile_path(&entry).unwrap_err();
    assert_eq!(error.id, "contract-ts-press", "{error:?}");
}

#[test]
fn a_saved_read_must_still_select_a_read_before_linking() {
    use exact_module_schema::{local, Target};
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/cards"]}"#,
    );
    let entry = app.write(
        "app.contract",
        "use lookup from \"local/cards\"\ncomponent App:\n  resource result = lookup() as shape string\n  view:\n    text result\n",
    );
    let declare = |member| {
        app.write(
            "modules/cards/module.contract",
            &format!("module:\n  {member}\n"),
        );
    };
    declare("read lookup() -> string");
    let plan = contract::compile_path(&entry).unwrap();
    let expect_stale = |why: String| {
        assert!(
            why.contains("local/cards.lookup") && why.contains("Recompile"),
            "{why}"
        );
    };
    for (target, file) in [
        (Target::Linux, "linux/lib.rs"),
        (Target::Android, "android/Cards.kt"),
        (Target::Web, "web/index.mjs"),
    ] {
        app.write(&format!("modules/cards/{file}"), "// provider");
        declare("read lookup() -> string");
        local::inspect(&app.0, &plan, target).unwrap();
        for member in [
            "async lookup() -> string",
            "read other() -> string",
            "stream lookup: string latest-value",
            "value lookup: string",
        ] {
            declare(member);
            let schema = local::interface(&app.0, "local/cards").unwrap();
            expect_stale(local::check_operation_modes(&plan, &schema).unwrap_err());
            expect_stale(local::inspect(&app.0, &plan, target).unwrap_err());
        }
    }
}

#[test]
fn stream_options_are_named_and_checked_before_target_admission() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.deck","name":"Deck"},"packages":["local/meter"]}"#,
    );
    app.write(
        "modules/meter/web/index.mjs",
        "export function observeDeck() {}",
    );
    app.write("modules/meter/apple/Meter.swift", "struct MeterModule {}");
    app.write(
        "modules/meter/module.contract",
        "type DeckPage = { title: string }
module:
  stream observeDeck(deckID: string, search: string, sort: string): DeckPage latest-value",
    );
    let source = r#"use observeDeck, DeckPage from "local/meter"
component App:
  state visible = true
  state deckID = "birds"
  state search = "red"
  state sort = "title"
  resource page = observeDeck(deckID=deckID, search=search, sort=sort) when visible as shape DeckPage else empty()
  view:
    text page.title
"#;
    let path = app.write("app.contract", source);
    let plan = contract::compile_path(&path).unwrap();
    assert!(plan.modules[0].live);
    assert_eq!(plan.resources[0].args.len, 1);
    let wire: serde_json::Value =
        serde_json::from_str(plan.str(plan.modules[0].substitute)).unwrap();
    assert_eq!(wire["schemaWire"]["sort"]["wire"]["kind"], "string");
    assert_eq!(wire["stream"]["kind"], "latest-value");
    app.write(
        "modules/meter/android/Meter.kt",
        "package exact.local.meter\n",
    );
    let mut session = contract::CompileSession::default();
    for host in ["ios", "macos", "android", "web"] {
        let checked = session.check_target(&path, Some(host), &mut Default::default());
        assert!(checked.is_ok(), "{host}: {:?}", checked.err());
    }
    let errors = session
        .check_target(&path, Some("linux"), &mut Default::default())
        .err()
        .unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e.id == "contract-module-target-unsupported"
                && e.message.contains("observeDeck")
                && e.message.contains("modules/meter/linux/lib.rs")),
        "{errors:?}"
    );
    for (args, id, repair) in [
        (
            "deckID=deckID, search=search",
            "contract-module-argument",
            "sort",
        ),
        (
            "deckID, search, sort",
            "contract-module-positional",
            "name=value",
        ),
    ] {
        app.write(
            "app.contract",
            &source.replace("deckID=deckID, search=search, sort=sort", args),
        );
        let error = contract::compile_path(&path).unwrap_err();
        assert_eq!(error.id, id, "{error:?}");
        assert!(error.message.contains(repair), "{error:?}");
    }
    for (key, clause) in [
        (
            "cursor ?? sort",
            "pages cursor: string next row => some(row.title) limit 3",
        ),
        ("id", "for id in [sort] key=id"),
    ] {
        let aggregate = source
            .replace(
                "sort=sort) when visible as shape DeckPage else empty()",
                &format!("sort={key}) {clause} as shape DeckPage"),
            )
            .replace("page.title", "page.length");
        app.write("app.contract", &aggregate);
        let error = contract::compile_path(&path).unwrap_err();
        assert_eq!(error.id, "contract-module-kind", "{error:?}");
        assert!(error.message.contains("observeDeck") && error.message.contains("read"));
    }
}

#[test]
fn write_image_answers_unit_on_windows() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.copy","name":"Copy"},"packages":["@exact/clipboard"],"grants":["clipboard.write"]}"#,
    );
    let source = r#"use writeImage from "@exact/clipboard"
component App:
  mutation copied as shape unit
  action copy:
    send copied = writeImage(source="assets/sample.png")
  view:
    button "Copy" press=copy
"#;
    let path = app.write("app.contract", source);
    contract::compile_path_ported_for_target(&path, "windows").unwrap();
    app.write("app.contract", &source.replace("shape unit", "shape bool"));
    let errors = contract::compile_path_ported_for_target(&path, "windows")
        .err()
        .expect("writeImage must reject a bool mutation");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].id, "contract-module-answers");
    assert!(errors[0].message.contains("as shape unit"));
}

#[test]
fn a_recording_start_can_report_failure_to_a_unit_mutation() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.movie","name":"Movie"},"packages":["@exact/media"],
            "grants":["media.microphone","media.camera"],
            "permissions":{"android.permission.RECORD_AUDIO":"Sound","android.permission.CAMERA":"Video"},
            "apple":{"permissions":{"NSMicrophoneUsageDescription":"Sound","NSCameraUsageDescription":"Video"}}}"#,
    );
    let source = r#"use startAudioRecording as voice, startVideoRecording as movie from "@exact/media"
component App:
  mutation started as shape unit
  action record:
    send started = voice()
  action film:
    send started = movie()
  view:
    column:
      button "Voice" press=record
      button "Movie" press=film
      text (failure(started)?.code ?? "")
"#;
    let path = app.write("app.contract", source);
    contract::compile_path_ported_for_target(&path, "ios").unwrap();
    contract::compile_path_ported_for_target(&path, "android").unwrap();
    app.write("app.contract", &source.replace("shape unit", "shape bool"));
    let errors = contract::compile_path_ported_for_target(&path, "ios")
        .err()
        .unwrap();
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().all(|e| e.id == "contract-module-answers"));
}

#[test]
fn a_package_stream_answers_no_page_or_list_member() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.level","name":"Level"},"packages":["@exact/media"],"grants":["media.microphone"],"apple":{"permissions":{"NSMicrophoneUsageDescription":"Show the input level."}},"permissions":{"android.permission.RECORD_AUDIO":"Show the input level."}}"#,
    );
    let source = r#"use audioLevel from "@exact/media"
component App:
  resource level = audioLevel() CLAUSE as shape number
  view:
    text `${level}`
"#;
    for host in ["ios", "macos", "android"] {
        for (clause, refused) in [
            ("", false),
            ("for id in [1, 2] key=id", true),
            ("pages cursor: number next row => none limit 3", true),
        ] {
            let mut app_source = source.replace("CLAUSE", clause);
            if refused {
                app_source = app_source.replace("${level}", "${level.length}");
            }
            let path = app.write("app.contract", &app_source);
            let checked = contract::CompileSession::default().check_target(
                &path,
                Some(host),
                &mut Default::default(),
            );
            let errors = checked.err().unwrap_or_default();
            assert_eq!(!errors.is_empty(), refused, "{host} {clause}: {errors:?}");
            assert!(
                errors
                    .iter()
                    .all(|e| e.id == "contract-module-kind" && e.message.contains("audioLevel")),
                "{host} {clause}: {errors:?}"
            );
        }
    }
}

#[test]
fn secrets_check_the_entry_grants_and_account_reservations_at_each_call() {
    let app = crate::diagnostics::App::new();
    let path = app.write(
        "app.contract",
        r#"source profile() -> string:
  url "https://api.example.test/me"
  header "Authorization" "Bearer {secret:session}"
component App:
  resource answer = probe() as shape string else empty()
  view:
    text answer
"#,
    );
    app.write(
        "app.json",
        include_str!("../../../tests/fixtures/account/app.json"),
    );
    app.write(
        "app.ts",
        r#"export const grants = `secret.keep totp.entries
secret.keep session
secret.hold temporary
secret.keep auth.access_token`;
export { probe } from "./keys";"#,
    );
    let mut session = contract::CompileSession::default();
    for op in ["read", "write", "remove"] {
        for (name, reason) in [
            ("session", "secret-name-header"),
            ("auth.access_token", "auth.secret"),
            ("temporary", "secret.hold"),
            ("other", "secret.keep"),
        ] {
            let extra = if op == "write" { ", '[]'" } else { "" };
            let keys = app
                .write(
                    "keys.ts",
                    &format!(
                        r#"import {{ {op} as useKey }} from "exact:secrets";
export async function probe() {{
  await useKey("{name}"{extra});
  return "ok";
}}"#
                    ),
                )
                .canonicalize()
                .unwrap();
            let errors = session
                .check_target(&path, None, &mut Default::default())
                .err()
                .expect(name);
            let e = &errors[0];
            assert_eq!(e.file.as_deref(), Some(keys.as_path()), "{e:?}");
            assert_eq!(e.span.line, 3, "{e:?}");
            assert!(e.id == reason || e.message.contains(reason), "{e:?}");
        }
    }
}

/// The file of an error and the text for its range, before and after a host is chosen.
#[test]
fn an_error_in_a_typescript_module_keeps_its_file_and_text() {
    let app = crate::diagnostics::App::new();
    let source = "component App:\n  resource answer = probe() as shape string else empty()\n  view:\n    text answer\n";
    let path = app.write("app.contract", source);
    let keys = |name: &str| {
        let text = format!("\n\n\nimport {{ read }} from \"exact:secrets\";\nexport const probe = () => read(\"{name}\");");
        let file = app.write("keys.ts", &text).canonicalize().unwrap();
        (file, text)
    };
    app.write(
        "app.ts",
        "export const grants = 'secret.keep totp.entries';\nexport { probe } from './keys';",
    );
    let (file, text) = keys("totp.entry");
    let report = contract::check_path_source(&path, source);
    let e = &report.diagnostics[0].error;
    let shown = e.file.as_deref().unwrap();
    assert_eq!(shown.canonicalize().unwrap(), file, "{e:?}");
    assert_eq!((e.id.as_ref(), e.span.line), ("secret-name-missing", 5));
    assert_eq!(report.files[shown.to_str().unwrap()], text);

    let (file, text) = keys("totp.entries");
    let mut files = Default::default();
    let mut session = contract::CompileSession::default();
    let refused = session.check_target(&path, Some("web"), &mut files);
    let e = &refused.err().unwrap()[0];
    assert_eq!((e.file.as_deref(), e.span.line), (Some(&*file), 4), "{e:?}");
    let name = file.to_str().unwrap();
    assert_eq!(files[name], text);

    // An unsaved text of the report stays, and a refused Contract file is not read.
    files.insert(name.into(), "unsaved".into());
    assert!(session
        .check_target(&path, Some("web"), &mut files)
        .is_err());
    assert_eq!(files[name], "unsaved");
    #[cfg(unix)]
    {
        let outside = crate::diagnostics::App::new();
        let outside = outside.write("other.contract", source);
        let link = path.with_file_name("link.contract");
        std::os::unix::fs::symlink(outside, &link).unwrap();
        files.clear();
        assert!(session
            .check_target(&link, Some("web"), &mut files)
            .is_err());
        assert!(files.is_empty(), "{files:?}");
    }
}

#[test]
fn secrets_are_refused_at_the_import_on_each_shipping_host_but_apple_and_android() {
    let app = crate::diagnostics::App::new();
    let path = app.write("app.contract", "component App:\n  resource answer = probe() as shape string else empty()\n  view:\n    text answer\n");
    app.write(
        "app.ts",
        "export const grants = 'secret.keep totp.entries';\nexport { probe } from './keys';",
    );
    let keys = app
        .write(
            "keys.ts",
            r#"function local(read: Function) { read("other"); }
import * as keys from "exact:secrets";
export async function probe() { return await keys.read("totp.entries") ?? ""; }"#,
        )
        .canonicalize()
        .unwrap();
    let mut session = contract::CompileSession::default();
    assert!(session
        .check_target(&path, None, &mut Default::default())
        .is_ok());
    for host in ["ios", "macos", "android"] {
        assert!(session
            .check_target(&path, Some(host), &mut Default::default())
            .is_ok());
    }
    for &host in contract::MODULE_TARGETS
        .iter()
        .filter(|&&host| !matches!(host, "ios" | "macos" | "android"))
    {
        let errors = session
            .check_target(&path, Some(host), &mut Default::default())
            .err()
            .expect(host);
        let e = &errors[0];
        assert_eq!(e.file.as_deref(), Some(keys.as_path()), "{e:?}");
        assert_eq!(e.span.line, 2, "{e:?}");
        assert!(
            e.message.contains(host)
                && e.message.contains("exact:secrets")
                && e.message.contains("Remove"),
            "{e:?}"
        );
        assert_eq!(e.message.contains("HttpOnly"), host == "web", "{e:?}");
    }
}

#[test]
fn macos_refuses_a_presence_policy_until_the_keychain_applies_one() {
    refuses_presence_policy("macos", "user-presence");
}

#[test]
fn ios_applies_a_presence_policy_but_refuses_a_choice_or_another_device() {
    for policy in [
        "user-presence",
        "biometry-any",
        "biometry-current-set apple.accessible=whenPasscodeSetThisDeviceOnly",
        "device-credential",
    ] {
        let app = crate::diagnostics::App::new();
        let path = app.write("app.contract", "component App:\n  resource answer = probe() as shape string else empty()\n  view:\n    text answer\n");
        app.write(
            "app.ts",
            &format!("import {{ read }} from \"exact:secrets\";\nexport const grants = 'secret.keep totp.entries {policy}';\nexport async function probe() {{ return await read(\"totp.entries\") ?? \"\"; }}"),
        );
        let mut session = contract::CompileSession::default();
        session
            .check_target(&path, Some("ios"), &mut Default::default())
            .unwrap_or_else(|errors| panic!("iOS refused {policy} with {errors:?}"));
    }
    refuses_presence_policy("ios", "user-presence optional");
    refuses_presence_policy("ios", "biometry-any apple.orWatch");
    refuses_presence_policy("ios", "user-presence apple.orCompanion");
}

#[test]
fn android_refuses_a_presence_policy_until_the_keystore_applies_one() {
    refuses_presence_policy("android", "user-presence");
}

/// `host` refuses `secret.keep totp.entries <policy>` and names the policy's first word that
/// its store does not apply.
fn refuses_presence_policy(host: &str, policy: &str) {
    let named = if host == "ios" {
        policy.split_whitespace().nth(1).unwrap()
    } else {
        policy.split_whitespace().next().unwrap()
    };
    let grant = format!("secret.keep totp.entries {policy}");
    let app = crate::diagnostics::App::new();
    let path = app.write("app.contract", "component App:\n  resource answer = probe() as shape string else empty()\n  view:\n    text answer\n");
    let source = |grants: &str| {
        format!(
            "import {{ read }} from \"exact:secrets\";\nexport const grants = '{grants}';\nexport async function probe() {{ return await read(\"totp.entries\") ?? \"\"; }}"
        )
    };
    app.write("app.ts", &source(&grant));
    let mut session = contract::CompileSession::default();
    let errors = session
        .check_target(&path, Some(host), &mut Default::default())
        .err()
        .expect("a policy the target cannot apply");
    let e = &errors[0];
    assert!(
        e.message.contains(named) && e.message.contains("totp.entries"),
        "{e:?}"
    );
    app.write("app.ts", &source("secret.keep totp.entries"));
    let mut session = contract::CompileSession::default();
    assert!(session
        .check_target(&path, Some(host), &mut Default::default())
        .is_ok());
    // A `.mjs` name stands for the `.mts` file that it is emitted from.
    app.write(
        "vault.mts",
        "import { read } from \"exact:secrets\";\nexport const kept = () => read(\"totp.entries\");",
    );
    app.write(
        "app.ts",
        &format!("import {{ kept }} from \"./vault.mjs\";\nexport const grants = '{grant}';\nexport async function probe() {{ return await kept() ?? \"\"; }}"),
    );
    let mut session = contract::CompileSession::default();
    let errors = session.check_target(&path, Some(host), &mut Default::default());
    let errors = errors.err().expect("a presence policy beside a .mts file");
    assert!(errors[0].message.contains(named), "{errors:?}");
}

const SECRET_CONTRACT: &str = r#"source profile() -> string:
  url "https://api.example.test/me"
  header "Authorization" "Bearer {secret:session}"
component App:
  resource answer = probe() as shape string else empty()
  view:
    text answer
"#;

const SECRET_GRANTS: &str =
    "export const grants = `secret.keep totp.entries\nsecret.keep session`;\n";

fn secret_error(app: &crate::diagnostics::App, path: &std::path::Path) -> contract::CompileError {
    let mut session = contract::CompileSession::default();
    let errors = session
        .check_target(path, None, &mut Default::default())
        .err()
        .unwrap_or_else(|| panic!("{} was admitted", app.0.display()));
    errors.into_iter().next().unwrap()
}

#[test]
fn secrets_check_names_in_another_entry_and_refuse_the_import_there() {
    let app = crate::diagnostics::App::new();
    let path = app.write("app.contract", SECRET_CONTRACT);
    app.write(
        "app.mts",
        &format!("{SECRET_GRANTS}export {{ probe }} from \"./keys\";"),
    );
    for (name, id) in [
        ("totp.entries", "contract-module-entry-unsupported"),
        ("other", "secret-name-missing"),
    ] {
        app.write(
            "keys.ts",
            &format!(
                "import {{ read }} from \"exact:secrets\";\nexport async function probe() {{ return await read(\"{name}\") ?? \"\"; }}"
            ),
        );
        let e = contract::compile_path(&path).expect_err(name);
        assert_eq!(e.id, id, "{name}: {e:?}");
    }
}

#[test]
fn secrets_check_calls_through_local_re_exports_and_destructuring() {
    let app = crate::diagnostics::App::new();
    let path = app.write("app.contract", SECRET_CONTRACT);
    app.write(
        "app.json",
        include_str!("../../../tests/fixtures/account/app.json"),
    );
    app.write(
        "app.ts",
        &format!("{SECRET_GRANTS}export {{ probe }} from \"./probe\";"),
    );
    for (keys, call, id) in [
        (
            "export { read as get } from \"exact:secrets\";",
            "import { get } from \"./keys\";\nexport async function probe() {\n  return await get(\"session\") ?? \"\";\n}",
            "secret-name-header",
        ),
        (
            "export * as store from \"exact:secrets\";",
            "import { store } from \"./keys\";\nexport async function probe() {\n  return await store?.read(\"other\") ?? \"\";\n}",
            "secret-name-missing",
        ),
        (
            "import * as k from \"exact:secrets\";\nexport { k };",
            "import * as keys from \"./keys\";\nconst { k: { read } } = keys;\nexport async function probe() { return await read(\"other\") ?? \"\"; }",
            "secret-name-missing",
        ),
    ] {
        app.write("keys.ts", keys);
        let probe = app.write("probe.ts", call);
        let e = secret_error(&app, &path);
        assert_eq!(e.id, id, "{keys}: {e:?}");
        let file = e.file.as_deref().map(|f| std::fs::canonicalize(f).unwrap());
        assert_eq!(file, Some(std::fs::canonicalize(&probe).unwrap()), "{e:?}");
        let line = call.lines().position(|l| l.contains("(\"")).unwrap() as u32 + 1;
        assert_eq!(e.span.line, line, "{e:?}");
    }
    app.write("keys.ts", "export { read as get } from \"exact:secrets\";");
    app.write(
        "probe.ts",
        "import { get } from \"./keys\";\nexport async function probe() { return await get(\"totp.entries\") ?? \"\"; }",
    );
    let mut session = contract::CompileSession::default();
    let checked = session.check_target(&path, None, &mut Default::default());
    assert!(checked.is_ok(), "{:?}", checked.err());
}

#[test]
fn secrets_mark_only_the_first_line_of_a_template_name() {
    let app = crate::diagnostics::App::new();
    let path = app.write("app.contract", SECRET_CONTRACT);
    app.write(
        "app.ts",
        &format!("{SECRET_GRANTS}export {{ probe }} from \"./keys\";"),
    );
    app.write(
        "keys.ts",
        "import { read } from \"exact:secrets\";\nexport async function probe() {\n  return await read(`other\nname`) ?? \"\";\n}",
    );
    let e = secret_error(&app, &path);
    assert_eq!(e.id, "secret-name-missing", "{e:?}");
    assert_eq!(
        (e.span.line, e.span.col, e.span.end_col),
        (3, 21, 27),
        "{e:?}"
    );
}

/// The first refusal's id, file and line.
fn secret_site(path: &std::path::Path, host: Option<&str>) -> Option<(String, String, u32)> {
    let mut session = contract::CompileSession::default();
    let checked = session.check_target(path, host, &mut Default::default());
    let e = checked.err()?.into_iter().next().unwrap();
    let file = e.file.as_deref().and_then(|f| f.file_name());
    let file = file.unwrap_or_else(|| panic!("{e:?}")).to_string_lossy();
    Some((e.id.to_string(), file.into_owned(), e.span.line))
}

/// Each case names the refusal, the file and the line, or nothing for an admitted app.
#[test]
fn secrets_follow_what_each_local_module_exports() {
    let probe = |import: &str, call: &str| {
        format!("{import}\nexport async function probe() {{\n  return await {call} ?? \"\";\n}}")
    };
    let read = probe("import { read } from \"./keys\";", "read(\"other\")");
    let cycle = "export * from \"exact:secrets\";\nexport * as b from \"./other\";";
    let import = "contract-module-target-unsupported";
    for (keys, probe, host, refused) in [
        // A wrapper hides the function that `export *` would forward.
        (
            "export * from \"exact:secrets\";\nexport async function read(name: string) { return name; }",
            read.clone(),
            None,
            None,
        ),
        // Two modules that export each other's objects.
        (
            cycle,
            probe("import { b } from \"./keys\";", "b.a.b.a.read(\"other\")"),
            None,
            Some(("secret-name-missing", "probe.ts", 3)),
        ),
        (
            cycle,
            probe("import { b } from \"./keys\";", "b.a.b.a.read(\"totp.entries\")"),
            None,
            None,
        ),
        // A name is checked before the host refuses the import, wherever the call is.
        (
            "export { read } from \"exact:secrets\";",
            read.clone(),
            Some("ios"),
            Some(("secret-name-missing", "probe.ts", 3)),
        ),
        (
            "export const none = 0;",
            probe("", "(await import(\"exact:secrets\")).read(\"totp.entries\")"),
            Some("web"),
            Some((import, "probe.ts", 3)),
        ),
    ] {
        let app = crate::diagnostics::App::new();
        let path = app.write("app.contract", SECRET_CONTRACT);
        app.write(
            "app.ts",
            &format!("{SECRET_GRANTS}export {{ probe }} from \"./probe\";"),
        );
        app.write("keys.ts", keys);
        app.write("other.ts", "export * as a from \"./keys\";");
        app.write("probe.ts", &probe);
        let refused = refused.map(|(id, file, line)| (id.to_owned(), file.to_owned(), line));
        assert_eq!(secret_site(&path, host), refused, "{keys}\n{probe}");
    }
}

#[test]
fn a_missing_secret_grant_is_reported_at_the_import() {
    let app = crate::diagnostics::App::new();
    let path = app.write("app.contract", SECRET_CONTRACT);
    app.write(
        "app.ts",
        "import { read } from \"./keys\";\nexport async function probe() { return await read(name) ?? \"\"; }",
    );
    app.write("keys.ts", "\nexport { read } from \"exact:secrets\";");
    let refused = ("contract-ts-grants".into(), "keys.ts".into(), 2);
    assert_eq!(secret_site(&path, None), Some(refused));

    // A wrong name in the file that calls comes first.
    app.write(
        "app.ts",
        "import { read } from \"./keys\";\nexport async function probe() { return await read(\"other\") ?? \"\"; }",
    );
    let refused = ("secret-name-missing".into(), "app.ts".into(), 2);
    assert_eq!(secret_site(&path, None), Some(refused));
}

/// Only a module's operation takes named arguments, so a call with one names what is missing.
#[test]
fn an_operation_that_no_use_names_is_reported_with_the_line_to_change() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"com.example.meter","name":"Meter"},"packages":["local/meter"]}"#,
    );
    app.write(
        "modules/meter/module.contract",
        "module:\n  async readMeter() -> number\n  async keepFile(name: string) -> bool\n",
    );
    let view = "component App:\n  mutation read as shape number\n  mutation kept as shape bool\n  action keep:\n    send kept = keepFile(name=\"a\")\n  view:\n    button \"Keep\" press=keep\n";
    let refused = |head: &str| {
        let path = app.write("app.contract", &format!("{head}{view}"));
        contract::compile_path(&path).unwrap_err()
    };
    let other = refused("use readMeter from \"local/meter\"\n");
    assert_eq!(other.id, "contract-use-missing", "{other}");
    assert!(
        other
            .message
            .contains("change line 1 to `use readMeter, keepFile from \"local/meter\"`"),
        "{other}"
    );
    let none = refused("");
    assert_eq!(none.id, "type-named-argument", "{none}");
    for part in [
        "`keepFile` is not a name of this file",
        "`use keepFile from \"local/name\"`",
    ] {
        assert!(none.message.contains(part), "missing {part:?}: {none}");
    }
}

#[test]
fn the_remedy_for_a_resource_of_one_platform_works() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.taps","name":"Taps"},"packages":["local/alerts"]}"#,
    );
    app.write(
        "modules/alerts/macos/Alerts.swift",
        "struct AlertsModule {}",
    );
    app.write(
        "modules/alerts/module.contract",
        "module:\n  read waiting() -> string\n",
    );
    let head = "use waiting from \"local/alerts\"\ntype Page = { platform: string }\ncomponent App:\n  resource page = exactPage() as shape Page\n";
    let gated = "  resource next = waiting() when page.platform == \"macos\" as shape string else empty()\n  view:\n    text next\n";
    let child = "  view:\n    column:\n      if page.platform == \"macos\":\n        Next()\ncomponent Next:\n  resource next = waiting() as shape string else empty()\n  view:\n    text next\n";
    let check = |body: &str, host| {
        let path = app.write("app.contract", &format!("{head}{body}"));
        let mut session = contract::CompileSession::default();
        session
            .check_target(&path, Some(host), &mut Default::default())
            .err()
    };
    assert!(check(gated, "macos").is_none());
    let refused = check(gated, "ios").unwrap();
    assert!(
        refused[0]
            .message
            .contains("Declare a resource in such a component"),
        "{refused:?}"
    );
    for host in ["macos", "ios"] {
        assert!(check(child, host).is_none(), "{host}");
    }
}

const DOOR: &str = r#"enum Mode = "read-only" | "write"
type Opened = { mode: Mode, name: string }
module:
  async open(mode: Mode) -> Opened
  read current(name: string) -> Mode
  stream modes: Mode latest-value
"#;

const DOOR_APP: &str = r#"use open, current, modes, Opened, Mode from "local/door"
component App:
  state wanted: Mode = "write"
  mutation opened as shape Opened
  resource mode = current(name="notes") as shape Mode
  resource live = modes() as shape Mode
  action start:
    send opened = open(mode=wanted)
  action look:
    send opened = open(mode="read-only")
  view:
    column:
      match mode:
        case Ok(v):
          text (match v { case "read-only" => "Reading", case "write" => "Writing" })
        case _:
          text "Wait"
      match live:
        case Ok(v):
          text (match v { case "read-only" => "Reading", case "write" => "Writing" })
        case _:
          text "Wait"
      match opened:
        case Ok(v):
          text (match v.mode { case "read-only" => "Read", case "write" => "Write" })
        case _:
          text "Closed"
      button "Open" press=start
      button "Look" press=look
"#;

#[test]
fn a_module_call_takes_and_answers_named_choices() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"sample.door","name":"Door"},"packages":["local/door"]}"#,
    );
    app.write("modules/door/module.contract", DOOR);
    let compile = |source: &str| contract::compile_path(&app.write("app.contract", source));
    let plan = compile(DOOR_APP).unwrap();
    assert_eq!(plan.modules.len(), 3);
    for (from, to, line) in [
        (r#"open(mode="read-only")"#, r#"open(mode="append")"#, 10),
        (
            r#"match v { case "read-only" => "Reading", case "write" => "Writing" })
        case _:
          text "Wait"
      match live"#,
            r#"match v { case "append" => "Reading", case "write" => "Writing" })
        case _:
          text "Wait"
      match live"#,
            15,
        ),
        (
            r#"match v.mode { case "read-only""#,
            r#"match v.mode { case "append""#,
            25,
        ),
    ] {
        assert_eq!(DOOR_APP.matches(from).count(), 1, "{from}");
        let error = compile(&DOOR_APP.replace(from, to)).unwrap_err();
        assert!(error.message.contains("append"), "{to}: {error:?}");
        assert_eq!(error.span.line, line, "{to}: {error:?}");
    }
}

#[test]
fn a_view_and_an_importing_module_keep_the_choices_they_name() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"sample.door","name":"Door"},"packages":["local/door","local/gate"]}"#,
    );
    app.write(
        "modules/door/module.contract",
        r#"enum Mode = "read-only" | "write"
module:
  view door-view:
    prop mode: Mode = "write"
    prop modes: Mode[]
    event changed(mode: Mode)
    command select(mode: Mode) -> Mode once
"#,
    );
    app.write(
        "modules/gate/module.contract",
        r#"use Mode from "local/door"
module:
  view gate-view:
    prop mode: Mode = "write"
    event changed(mode: Mode)
"#,
    );
    // The app's own `Mode` is another type than the one the view names.
    for head in [
        "use door-view from \"local/door\"\nuse gate-view from \"local/gate\"\nenum Mode = \"a\" | \"b\"",
        "use door-view from \"local/door\"\nuse gate-view from \"local/gate\"\ntype Mode = { a: string }",
        "use door-view, Mode from \"local/door\"\nuse gate-view, Mode from \"local/gate\"",
    ] {
        let source = format!(
            r#"{head}
component App:
  state mode: enum<"read-only", "write"> = "write"
  mutation selected as shape enum<"read-only", "write">
  action set(m: enum<"read-only", "write">):
    mode = m
  action select:
    send selected = door-view.select(target="door", mode="write")
  view:
    column:
      door-view id="door" mode=mode modes=[mode] changed=set
      button "Select" press=select
      match selected:
        case Ok(v):
          text (match v {{ case "read-only" => "Reading", case "write" => "Writing" }})
        case _:
          text "Wait"
      gate-view mode="read-only" changed=set
"#
        );
        let compile = |source: &str| contract::compile_path(&app.write("app.contract", source));
        compile(&source).unwrap_or_else(|error| panic!("{head}: {error:?}"));
        for (from, to, reason) in [
            (
                r#"mode="read-only""#,
                r#"mode="append""#,
                "enum<read-only|write>",
            ),
            (
                r#"mode="write")"#,
                r#"mode="append")"#,
                "one of `read-only`, `write`",
            ),
            (r#"case "read-only""#, r#"case "append""#, "not a member"),
        ] {
            assert_eq!(source.matches(from).count(), 1, "{from}");
            let error = compile(&source.replace(from, to)).unwrap_err();
            assert!(error.message.contains(reason), "{head}: {to}: {error:?}");
        }
    }
}

#[test]
fn only_a_call_that_app_ts_can_make_is_sent_there_for_its_bytes() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"sample.lens","name":"Lens"},"packages":["local/lens"]}"#,
    );
    app.write("modules/lens/rust/lib.rs", "");
    app.write(
        "modules/lens/module.contract",
        "type Frame = { pixels: bytes, width: number }
module:
  async shrink(photo: bytes) -> string
  read photo(id: string) -> Frame
  stream frames: Frame latest-value
  value last: Frame
",
    );
    for (name, uses) in [
        ("shrink", None),
        ("last", Some("cannot read it")),
        ("photo", Some("cannot read it")),
        ("frames", Some("read it in `app.ts` with `for await`")),
    ] {
        let source =
            format!("use {name} from \"local/lens\"\ncomponent App:\n  view:\n    text \"Lens\"\n");
        let error = contract::compile_path(&app.write("app.contract", &source)).unwrap_err();
        assert_eq!(error.id, "contract-module-bytes", "{error:?}");
        let named = format!("`{name}` of `local/lens` carries bytes");
        assert!(error.message.contains(&named), "{error}");
        let calls = error.message.contains("call it in `app.ts`");
        assert_eq!(calls, uses.is_none(), "{error}");
        if let Some(uses) = uses {
            for part in [uses, "the path of a file"] {
                assert!(error.message.contains(part), "{error}");
            }
        }
    }
}
