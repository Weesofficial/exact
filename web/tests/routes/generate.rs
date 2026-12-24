use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Case {
    pub name: String,
    pub subject: String,
    pub entry: String,
    pub steps: Vec<Value>,
    pub observe: Vec<String>,
}
pub fn case(name: &str, subject: &str, entry: &str, steps: Value, observe: &[&str]) -> Case {
    Case {
        name: name.into(),
        subject: subject.into(),
        entry: entry.into(),
        steps: serde_json::from_value(steps).unwrap(),
        observe: observe.iter().map(|s| (*s).into()).collect(),
    }
}
pub const FIXTURE: &str = "apps/web-fixture/routes";
pub const NOTES: &str = "apps/notes";
pub const GATES: &str = "apps/web-fixture/routes/gates";
/// The fixture with a declared resource placeholder: the placeholder dimension of the routed item.
pub const PLACEHOLDER: &str = "apps/web-fixture/routes+placeholder";
pub fn write_app(app: &Path, manifest: &str, source: &str) {
    std::fs::create_dir_all(app).unwrap();
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(app.join("app.contract"), source).unwrap();
}
pub fn variant(app: &Path, original: &str, source: &str) {
    let manifest = std::fs::read_to_string(root().join(original).join("app.json")).unwrap();
    write_app(app, &manifest, source);
}
/// The app a label names: a checked-in subject, or the fixture written with its placeholder dimension.
pub fn app(label: &str, dir: &Path) -> String {
    if label != PLACEHOLDER {
        return label.into();
    }
    let source = std::fs::read_to_string(root().join(FIXTURE).join("app.contract")).unwrap();
    let declared = source.replace("else empty()", "else empty(title=\"Loading\")");
    assert_ne!(
        source, declared,
        "the fixture's item resource moved: update the placeholder dimension"
    );
    let app = dir.join("placeholder");
    variant(&app, FIXTURE, &declared);
    app.to_str().unwrap().into()
}
/// A route table with one literal route per punctuation character the compiler admits in a
/// segment, and each route's URL as written. The location table refuses every such table but
/// one with `-`, while the runner opens each URL, so the runner is these rows' reference.
pub fn punctuation(dir: &Path) -> (String, Vec<String>) {
    let shell = |routes: &str| {
        format!("routes nav\n  home \"/\"\n{routes}    item \"/items/:id\"\ncomponent P\n  view\n    column\n      text top(nav).url\n")
    };
    let admitted: Vec<char> = (b'!'..=b'~')
        .map(char::from)
        .filter(|c| c.is_ascii_punctuation() && !"\"\\/?#%".contains(*c))
        .filter(|c| contract::compile(&shell(&format!("    lit \"/a{c}b\"\n"))).is_ok())
        .collect();
    let routes: String = admitted
        .iter()
        .enumerate()
        .map(|(i, c)| format!("    l{i} \"/a{c}b\"\n"))
        .collect();
    let app = dir.join("punctuation");
    let manifest = r#"{"name":"P","app":{"id":"dev.exact.punctuation","name":"P"}}"#;
    write_app(&app, manifest, &shell(&routes));
    let urls = admitted.iter().map(|c| format!("/a{c}b")).collect();
    (app.to_str().unwrap().into(), urls)
}
/// Named shapes that once failed, each on the list until its fix retires it.
pub fn shapes(label: &str, subject: &str) -> Vec<Case> {
    let entry = |name: &str, url: &str, steps| case(name, subject, url, steps, &[]);
    let open = |url: &str| json!({"op":"open","url":url});
    let back = json!({"op":"back"});
    let first = open("/?q=first");
    let reply = reply(1);
    match label {
        FIXTURE => vec![
            entry(
                "reload-root-history",
                A,
                json!([push(B),{"op":"reload"},back]),
            ),
            entry(
                "forward-after-replaced-root",
                "/",
                json!([push(A),reply,back,first,{"op":"forward"}]),
            ),
            entry(
                "back-to-recreated-root",
                A,
                json!([open("/"), open(A), first, back]),
            ),
            entry("fragment-entry", "/items/a#end", json!([])),
            entry("abort-on-back", A, json!([back])),
        ],
        NOTES => vec![entry("notes-notfound-entry", "/unknown", json!([reply]))],
        PLACEHOLDER => vec![entry("placeholder-before-reply", A, json!([reply]))],
        _ => vec![],
    }
}
// Read string tokens, not lines: a row may span lines or share a line with another.
// Raw Contract programs are inventoried separately, never treated as URL literals.
pub fn literals(source: &str) -> Vec<(usize, String)> {
    fn tokens(stream: proc_macro2::TokenStream, out: &mut Vec<(usize, String)>) {
        for t in stream {
            match t {
                proc_macro2::TokenTree::Group(g) => tokens(g.stream(), out),
                proc_macro2::TokenTree::Literal(l) => {
                    if let Ok(s) = syn::parse_str::<syn::LitStr>(&l.to_string()) {
                        out.push((l.span().start().line, s.value()));
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = vec![];
    tokens(source.parse().expect("parse engine table tokens"), &mut out);
    out
}
fn domain(marker: &str) -> Vec<String> {
    let source =
        std::fs::read_to_string(root().join("engine/core-route/tests/url_tables.rs")).unwrap();
    let tail = source
        .split_once(marker)
        .expect("engine URL domain moved: update reader")
        .1;
    literals(&format!("[{}]", tail.split_once(']').unwrap().0))
        .into_iter()
        .map(|(_, v)| v)
        .collect()
}
fn prefixes() -> Vec<String> {
    let mut out = BTreeSet::new();
    out.insert("/missing/".to_owned());
    for subject in [FIXTURE, NOTES] {
        let plan = contract::compile_path(&root().join(subject).join("app.contract")).unwrap();
        for route in &plan.routes {
            let prefix = plan.str(route.pattern).split(':').next().unwrap();
            out.insert(prefix.to_owned());
            out.insert(format!("{prefix}/"));
        }
    }
    out.into_iter().collect()
}
fn template_urls(text: &str) -> Vec<String> {
    if text.contains('\n') {
        return vec![];
    }
    let mut rows = vec![text.to_owned()];
    for (key, values) in [
        ("prefix", prefixes()),
        ("capture", domain("for capture in [")),
        ("suffix", domain("let mut suffixes: Vec<String> = [")),
        ("name", vec!["q".into(), "sort".into()]),
        ("a", vec!["q".into()]),
        ("b", vec!["sort".into()]),
        (
            "path",
            vec![
                "/".into(),
                "/about".into(),
                "/items/a".into(),
                "/notes/1".into(),
            ],
        ),
    ] {
        let token = format!("{{{key}}}");
        if !text.contains(&token) {
            continue;
        }
        rows = rows
            .into_iter()
            .flat_map(|r| {
                values
                    .iter()
                    .map(|v| r.replace(&token, v))
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    rows.into_iter()
        .filter(|r| !r.contains('{') && (r.starts_with('/') || r.starts_with('?')))
        .flat_map(|r| {
            if r.starts_with('?') {
                vec![format!("/{r}"), format!("/items/a{r}")]
            } else {
                vec![r]
            }
        })
        .collect()
}
pub fn url_rows() -> Vec<Value> {
    let sources = [
        "engine/core-route/tests/queries.rs",
        "engine/core-route/tests/urls.rs",
        "engine/core-route/tests/url_tables.rs",
        "location/src/root_tests.rs",
        "location/src/codec.rs",
        "location/src/trial/cases.rs",
    ];
    let mut out = vec![];
    for file in sources {
        for (line, text) in literals(&std::fs::read_to_string(root().join(file)).unwrap()) {
            let urls: Vec<String> = if text.contains('{') {
                template_urls(&text)
            } else if text.starts_with('/') && !text.contains(['{', '\n']) {
                vec![text
                    .replace("/products", "/items/a")
                    .replace("%63ategory", "%71")
                    .replace("category", "q")]
            } else if !text.contains(['{', '\n'])
                && (text.starts_with('?')
                    || !text.contains(' ') && !text.contains(':') && !text.contains('('))
            {
                ["/", "/about", "/items/a"]
                    .iter()
                    .map(|p| {
                        format!(
                            "{p}{}{}",
                            if text.starts_with('?') { "" } else { "?" },
                            text.replace("category", "q").replace("%63ategory", "%71")
                        )
                    })
                    .collect()
            } else {
                vec![]
            };
            let reason = if urls.is_empty() {
                "program, diagnostic or non-URL template token; capture/suffix domains are also expanded separately"
            } else {
                ""
            };
            out.push(
                json!({"source":file,"line":line,"token":text,"urls":urls,"inapplicable":reason}),
            );
        }
    }
    out
}
pub fn entries() -> Vec<String> {
    let mut out: BTreeSet<String> = url_rows()
        .iter()
        .flat_map(|r| {
            r["urls"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
        })
        .collect();
    // The URL table's domains are read from that table, including future captures.
    let captures = domain("for capture in [");
    let suffixes = domain("let mut suffixes: Vec<String> = [");
    for prefix in prefixes() {
        for capture in &captures {
            for suffix in &suffixes {
                out.insert(format!("{prefix}{capture}{suffix}"));
            }
        }
    }
    for path in ["/", "/about", "/items/a", "/notes/1"] {
        for query in [
            "q=first",
            "q=a+b",
            "q=%2B",
            "q=%c3%a9+",
            "q=%63",
            "q=%26%3D",
            "q",
            "%71=first",
            "q=%ZZ",
            "unread=%ZZ",
            "unread",
            "unread=1&unread=2",
            "_campaign=1",
            "%5Fcampaign=1",
            "q=first&_campaign=1",
            "q=first&",
            "&q=first",
            "%ZZ=1",
            "id=other",
            "q=1&q=2",
            "q=1&%71=2",
            "q=first&unread=1",
        ] {
            out.insert(format!("{path}?{query}"));
        }
    }
    out.extend(["/items/%2e", "/items/..", "/items/.", "/items/a#end"].map(str::to_owned));
    out.into_iter().collect()
}
// These signatures are the router's own operation surface. There is no closed
// operation enum in that crate; the inventory test refuses an unclassified function.
pub fn alphabet() -> Vec<Value> {
    type Verb = fn(
        &exact_route::Table,
        exact_route::Router,
        &str,
    ) -> (exact_route::Router, Option<exact_route::Refusal>);
    let verbs: [(&str, Verb); 4] = [
        ("push", exact_route::push),
        ("replace", exact_route::replace),
        ("go", exact_route::go),
        ("open", exact_route::open),
    ];
    let mut out = vec![json!({"op":"back"}), json!({"op":"forward"})];
    for (op, _) in verbs {
        for url in ["/", "/?q=first", "/about", "/items/a", "/items/b"] {
            out.push(json!({"op":op,"url":url}));
        }
    }
    out.push(json!({"op":"open","url":"/items/a?q=%ZZ"}));
    // The browser's Back menu can pass over an entry.
    out.push(json!({"op":"back","by":2}));
    out
}
const A: &str = "/items/a";
const B: &str = "/items/b";
pub fn push(url: &str) -> Value {
    json!({"op":"push","url":url})
}
fn reply(ticket: u64) -> Value {
    json!({"op":"reply","ticket":ticket})
}
fn return_a(first: u64, second: u64) -> Value {
    json!([push(B),{"op":"go","url":A},reply(first),reply(second)])
}
pub fn witnesses() -> Vec<Case> {
    let item = |name, steps, fields: &[&str]| case(name, FIXTURE, A, steps, fields);
    let root = |name, steps, fields: &[&str]| case(name, FIXTURE, "/", steps, fields);
    let back = json!({"op":"back"});
    let about = push("/about");
    let up = json!({"op":"increment"});
    let tail = json!([push(A),push(B),back,{"op":"replace","url":"/about"},{"op":"forward"}]);
    let refused = json!([up,{"op":"open","url":"/items/a?q=%ZZ"},reply(1)]);
    let refresh = json!([push("/"),{"op":"refresh"},{"op":"go","url":A}]);
    let save = json!({"op":"save"});
    let newest = json!([save,reply(2),save,save,reply(3),{"op":"land"}]);
    let draft = json!([reply(1),{"op":"edit","value":"Draft one"},push("/notes/2"),back]);
    vec![
        root("repeated-push", json!([push(A), push("/")]), &["visits"]),
        root("replace-tail", tail, &["visits", "url"]),
        item("counter-back", json!([up, about, back]), &["count"]),
        case("plus", FIXTURE, "/?q=a+b", json!([]), &["url"]),
        case("reserved", FIXTURE, "/?_campaign=1", json!([]), &["entry"]),
        item("return-A-old-first", return_a(1, 3), &["deliveries"]),
        item("refused-live", refused, &["url", "count", "deliveries"]),
        case(
            "gate-delivery",
            GATES,
            A,
            json!([reply(1)]),
            &["requests", "cancelled"],
        ),
        item("closed-refresh", refresh, &["requests"]),
        case("newest-save", NOTES, "/notes/2", newest, &["requests"]),
        case("notes-draft", NOTES, "/notes/1", draft, &["value"]),
        root("overlay", json!([about]), &["visible", "title"]),
    ]
}
pub fn programs() -> Vec<Case> {
    let mut out = witnesses();
    out.extend(notes_cases());
    let go = json!({"op":"go","url":A});
    let save = json!({"op":"save"});
    let land = json!({"op":"land"});
    let item = |name, steps| case(name, FIXTURE, A, steps, &[]);
    let note = |name, steps| case(name, NOTES, "/notes/2", steps, &[]);
    out.extend([
        item("return-A-new-first", return_a(3, 1)),
        item(
            "nearest-copy",
            json!([push(B), push(A), push("/about"), go]),
        ),
        item(
            "mutation-left",
            json!([save, push("/"), reply(2), land, go]),
        ),
        case(
            "gate-cancel",
            GATES,
            A,
            json!([{"op":"cancelPrerequisite"}]),
            &[],
        ),
        note(
            "save-list-overlap",
            json!([reply(2), save, reply(3), land, reply(1)]),
        ),
        note(
            "save-new-first",
            json!([reply(2), save, save, reply(4), land, reply(3)]),
        ),
    ]);
    out
}
pub(super) const fn operations_classified(mut source: &[u8]) -> bool {
    let mut top_level = true;
    while let [first, rest @ ..] = source {
        if let [b'p', b'u', b'b', b' ', b'f', b'n', b' ', name @ ..] = source {
            let mut end = 0;
            while end < name.len() && !matches!(name[end], b'(' | b'<') {
                end += 1;
            }
            let known = match name.split_at(end).0 {
                b"root" | b"stack" | b"top" | b"depth" | b"params" | b"open" | b"push"
                | b"replace" | b"replace_entity" | b"reset" | b"back" | b"dismiss"
                | b"dismiss_group" | b"select" | b"go" | b"validate_restored" => true,
                // Constructors and table inspection methods add no top-level operations.
                b"launch" | b"launch_rooted" | b"counts" | b"new" | b"observed" | b"matches"
                | b"matches_canonical" | b"matches_pattern" => !top_level,
                b"matches_pattern_index" | b"index_named" => !top_level,
                // The trace returns to an earlier visit with this method.
                b"traverse_back" => !top_level,
                _ => false,
            };
            if !known || end == name.len() {
                return false;
            }
        }
        top_level = *first == b'\n';
        source = rest;
    }
    true
}
const _: () = assert!(
    operations_classified(include_bytes!("../../../route/src/router.rs")),
    "classify the new router operation in the route product"
);
#[test]
fn seeded_operation_inventory_refuses_an_unused_verb() {
    assert!(operations_classified(b"pub fn push(table: Table) {}"));
    assert!(!operations_classified(b"pub fn teleport(table: Table) {}"));
    assert!(operations_classified(b"    pub fn new() {}"));
    assert!(!operations_classified(b"pub fn new() {}"));
    assert!(!operations_classified(b"pub fn matches_pattern_index() {}"));
    assert!(!operations_classified(b"pub fn pus() {}"));
    assert!(!operations_classified(b"pub fn push_more() {}"));
    assert!(!operations_classified(
        b"pub fn push() {} pub fn teleport<T>() {}"
    ));
}

pub fn notes_cases() -> Vec<Case> {
    let table: toml::Value =
        toml::from_str(&std::fs::read_to_string(root().join(NOTES).join("slice.toml")).unwrap())
            .unwrap();
    let rows = table["step"].as_array().unwrap();
    fn drive(rows: &[toml::Value], indices: impl IntoIterator<Item = usize>) -> Vec<Value> {
        let mut labels = std::collections::BTreeMap::new();
        let mut ticket = 0;
        let mut out = vec![];
        for i in indices {
            let row = &rows[i];
            let entries = |key: &str| {
                row.get(key)
                    .and_then(toml::Value::as_array)
                    .into_iter()
                    .flatten()
            };
            if let Some(url) = row.get("open").and_then(|v| v.as_str()) {
                if !out.is_empty() {
                    out.push(json!({"op":"open","url":url}));
                }
            }
            for event in entries("events") {
                out.push(if let Some(id) = event.get("press") {
                    json!({"op":"press","id":id.as_str().unwrap()})
                } else if let Some(text) = event.get("text") {
                    json!({"op":"edit","value":text[1].as_str().unwrap()})
                } else {
                    json!({"op":"back"})
                });
            }
            if let Some(reply) = row.get("reply") {
                let t = labels[reply["to"].as_str().unwrap()];
                out.push(if let Some(file)=reply.get("body"){json!({"op":"reply","ticket":t,"body":serde_json::from_str::<Value>(&std::fs::read_to_string(root().join(NOTES).join(file.as_str().unwrap())).unwrap()).unwrap()})}else{json!({"op":"reply","ticket":t,"status":0})});
            }
            for work in entries("work") {
                ticket += 1;
                labels.insert(work["label"].as_str().unwrap().to_owned(), ticket);
            }
        }
        out
    }
    let apple =
        std::fs::read_to_string(root().join("apple/tool/tests/simulator/notes.rs")).unwrap();
    let selected = apple
        .split_once("const STEPS: &[usize] = &[")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0
        .split(',')
        .filter_map(|s| s.trim().parse::<usize>().ok());
    let mut eleven = drive(rows, selected);
    eleven.push(json!({"op":"quiet"}));
    let notes = |name, steps| case(name, NOTES, "/", steps, &[]);
    let second = json!({"op":"press","id":"row-2"});
    let back = json!({"op":"back"});
    let saved = json!([reply(1),second,reply(2),{"op":"edit","value":"Saved draft"},
        {"op":"save"},back,reply(3),reply(4),{"op":"press","id":"row-1"}]);
    vec![
        notes("notes-eleven", json!(eleven)),
        notes("notes-slice", json!(drive(rows, 0..18))),
        notes("notes-save-left", saved),
        notes(
            "notes-back-request",
            json!([reply(1), second, back, reply(2)]),
        ),
    ]
}
