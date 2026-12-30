//! A development build emits parts of a large view on worker threads. What it publishes must be what
//! one thread publishes, apart from the names and places of the view's helper functions.
use crate::{build_entry::build_dev_with_census, census::Census, Build, DevSession};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

/// Name view helpers (`jcd<def>_<n>`, `jca<arm>_<n>` and `j<n>`) in the order in which they appear.
fn canonical_helpers(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut mapping: HashMap<String, String> = HashMap::new();
    let mut next = 0usize;
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    while i < bytes.len() {
        if bytes[i] == b'j' && (i == 0 || !is_ident(bytes[i - 1])) {
            let mut end = i + 1;
            while end < bytes.len() && is_ident(bytes[end]) {
                end += 1;
            }
            let tok = &html[i..end];
            let rest = &tok[1..];
            let is_helper = !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
                || rest
                    .strip_prefix("cd")
                    .or_else(|| rest.strip_prefix("ca"))
                    .and_then(|s| s.split_once('_'))
                    .is_some_and(|(a, b)| {
                        !a.is_empty()
                            && !b.is_empty()
                            && a.bytes().all(|c| c.is_ascii_digit())
                            && b.bytes().all(|c| c.is_ascii_digit())
                    });
            if is_helper {
                let canon = mapping.entry(tok.to_owned()).or_insert_with(|| {
                    let name = format!("j{next}");
                    next += 1;
                    name
                });
                out.push_str(canon);
                i = end;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
struct Published {
    files: BTreeMap<String, Vec<u8>>,
    threads: std::collections::HashSet<std::thread::ThreadId>,
    sites: usize,
    styles: usize,
}

impl Published {
    fn page(&self) -> &str {
        std::str::from_utf8(&self.files["index.html"]).unwrap()
    }
}

fn read_tree(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_tree(base, &path, out);
        } else {
            let name = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.insert(name, std::fs::read(&path).unwrap());
        }
    }
}

/// One app, built by a session that has four threads and by one that has a single thread.
struct Pair {
    dir: tempfile::TempDir,
    sessions: [DevSession; 2],
}

impl Pair {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let manifest = r#"{"name":"dev-par","id":"com.example.devpar","app":{"id":"com.example.devpar","name":"dev-par"}}"#;
        std::fs::write(dir.path().join("app.json"), manifest).unwrap();
        Self {
            dir,
            sessions: Default::default(),
        }
    }

    fn envelope(&mut self, source: &str, threads: usize) -> (crate::Envelope, Published) {
        std::fs::write(self.dir.path().join("app.contract"), source).unwrap();
        let out = self.dir.path().join(format!("out-{threads}"));
        if out.exists() {
            std::fs::remove_dir_all(&out).unwrap();
        }
        let options = Build {
            app: self.dir.path().to_path_buf(),
            out: out.clone(),
            development: true,
            fragment: None,
        };
        let mut census = Census::default();
        std::rc::Rc::get_mut(&mut census.publication_work)
            .unwrap()
            .available_threads = Some(threads);
        let session = &mut self.sessions[usize::from(threads == 1)];
        let envelope = build_dev_with_census(&options, session, &mut census);
        let mut files = BTreeMap::new();
        if out.exists() {
            read_tree(&out, &out, &mut files);
        }
        let threads = census.publication_work.projection_threads.borrow();
        let published = Published {
            files,
            threads: threads.iter().copied().collect(),
            sites: census.sites.len(),
            styles: census.styles.len(),
        };
        (envelope, published)
    }

    /// Build with workers and without, and compare every published file.
    fn build(&mut self, source: &str) -> Published {
        let [(_, parallel), (_, serial)] = [4, 1].map(|threads| {
            let built = self.envelope(source, threads);
            assert_eq!(built.0.exit_code, 0, "{:?}", built.0);
            built
        });
        assert!(
            !parallel.threads.is_empty()
                && !parallel.threads.contains(&std::thread::current().id()),
            "no worker emitted a part of the view"
        );
        assert!(serial.threads.is_empty());
        assert_eq!(parallel.sites, serial.sites);
        assert_eq!(parallel.styles, serial.styles);
        assert_eq!(
            parallel.files.keys().collect::<Vec<_>>(),
            serial.files.keys().collect::<Vec<_>>()
        );
        for (name, bytes) in &parallel.files {
            let other = &serial.files[name];
            match (std::str::from_utf8(bytes), std::str::from_utf8(other)) {
                (Ok(a), Ok(b)) => assert_eq!(canonical_helpers(a), canonical_helpers(b), "{name}"),
                _ => assert_eq!(bytes, other, "{name}"),
            }
        }
        parallel
    }
}

/// Eight components, each called twice by `App`.
fn app(state: &str, call: &str, component: impl Fn(usize) -> String) -> String {
    let mut source = format!("component App:\n{state}  view:\n    column:\n");
    for i in 0..8 {
        source.push_str(&format!("      Box{i}({call})\n").repeat(2));
    }
    (0..8).for_each(|i| source.push_str(&format!("component Box{i}:\n{}", component(i))));
    source
}

/// Enough text for a component to be worth a worker.
fn lines(i: usize) -> String {
    (0..26)
        .map(|n| format!("      text \"Line {i} {n}\"\n"))
        .collect()
}

fn control_numbers(page: &str) -> BTreeMap<&str, usize> {
    let mut numbers = BTreeMap::new();
    for part in page.split("'data-exact-control':'").skip(1) {
        *numbers.entry(part.split('\'').next().unwrap()).or_default() += 1;
    }
    numbers
}

#[test]
fn parallel_dev_build_preserves_inspector_and_matches_serial_after_state_paint_edit() {
    let source = |first: &str| {
        app(
            "  state q = \"\"\n  action edit(v: string):\n    q = v\n",
            "value=q, edit=edit",
            |i| {
                let pseudo = if i == 0 { first } else { ":hover" };
                format!("  props:\n    value: string\n    edit: action(string)\n  view:\n    column:\n      input type=\"text\" aria-label=\"Field {i}\" value=value input=edit placeholder=\"Hint {i}\":\n        ::placeholder:\n          color=\"#6b7280\"\n      button \"Go {i}\" appearance=\"none\" disabled=(value == \"\") press=edit(\"{i}\"):\n        :disabled:\n          opacity=0.5\n        {pseudo}:\n          background-color=\"#e5e7eb\"\n{}", lines(i))
            },
        )
    };
    let mut pair = Pair::new();
    let first = pair.build(&source(":active"));
    assert!(first.sites > 0 && first.styles > 0);
    for part in ["data-selection", "hostSites=", "hostStyles="] {
        assert!(first.page().contains(part), "{part}");
    }
    // The inputs share one number. So do the seven buttons that have one paint.
    let counts = |page: &Published| {
        let mut counts: Vec<_> = control_numbers(page.page()).into_values().collect();
        counts.sort_unstable();
        counts
    };
    assert_eq!(counts(&first), [1, 7, 8]);
    // After the edit all eight buttons have that paint.
    let edited = pair.build(&source(":hover"));
    assert_eq!(counts(&edited), [8, 8]);
}

#[test]
fn a_worker_lowers_event_fields_as_the_page_does() {
    let source = app("  state q = \"\"\n", "label=q", |i| {
        format!("  props:\n    label: string\n  state open = false\n  action toggle:\n    open = !open\n  action leave(e: FocusEvent):\n    open = e.within\n  view:\n    column focusout=leave:\n      button \"Go {i}\" press=toggle\n      text `${{label}} ${{open}}`\n{}", lines(i))
    });
    let page = Pair::new().build(&source);
    // `within` is the third field of the event. Its value needs the compiler's table of field reads.
    let within = "e.currentTarget.contains(e.relatedTarget)";
    assert_eq!(page.page().matches(within).count(), 8);
}

/// A page of conditional parts, without components.
fn arms(part: impl Fn(usize) -> String) -> String {
    let mut source = String::from("fn long(a: string, b: string, c: string) -> string:\n  a == b ? `same value here ${a}` : (a == c ? `another value ${b} and ${c}` : `nothing at all ${a} ${b} ${c}`)\n\ncomponent App:\n  state q = \"\"\n  state open = false\n  action edit(v: string):\n    q = v\n    open = !open\n  view:\n    column:\n");
    for i in 0..12 {
        source.push_str(&format!("      if open == {}:\n        column:\n          button \"P{i}\" press=edit(\"{i}\")\n{}", i % 2 == 0, part(i)));
        source.push_str(&lines(i).replace("      text", "          text"));
    }
    source
}

#[test]
fn a_worker_calls_the_functions_that_the_page_prints_once() {
    let source = arms(|i| format!("          text long(q, \"z{i}\", \"b\")\n"));
    let page = Pair::new().build(&source);
    assert_eq!(page.page().matches("same value here").count(), 1);
}

#[test]
fn a_small_page_starts_no_worker() {
    let source = app("  state q = \"\"\n", "label=q", |i| {
        format!("  props:\n    label: string\n  view:\n    column:\n      text `{i} ${{label}}`\n      text \"b\"\n")
    });
    let (envelope, page) = Pair::new().envelope(&source, 4);
    assert_eq!(envelope.exit_code, 0, "{envelope:?}");
    assert!(page.threads.is_empty());
}

#[test]
fn a_command_that_only_a_worker_lowers_is_known_to_the_page() {
    let compiled = contract::compile("component App:\n  view:\n    text \"a\"\n").unwrap();
    let page = crate::plan::Plan::new(&compiled);
    let worker = page.view_worker()();
    let lowered = |plan| crate::commands::selected(plan).field_command.get();
    crate::commands::selected(&worker).field_command.set(true);
    let delta = worker.facts.take_view_worker_delta();
    assert!(!lowered(&worker) && !lowered(&page));
    page.facts.merge_view_worker_delta(delta);
    assert!(lowered(&page));
}

#[test]
fn workers_keep_inset_aliases_and_skip_unreachable_destructive_ink() {
    let source = arms(|i| {
        match i {
            0 => "          text \"Read\" padding-left=\"calc(var(--exact-readable-content-inset-left) + 8px)\"\n",
            2 => "          text \"Edge\" padding-left=\"calc(var(--exact-layout-margins-inset-left) + 8px)\"\n",
            4 => "          if false:\n            button \"Remove\" destructive=true press=edit(\"\")\n",
            _ => "",
        }
        .into()
    });
    let page = Pair::new().build(&source);
    for region in ["readable-content", "layout-margins"] {
        assert!(page
            .page()
            .contains(&format!("--exact-{region}-inset-left:")));
    }
    assert!(!page.page().contains("data-destructive"));
}

#[test]
fn a_hidden_mode_boundary_orders_the_host_layer() {
    let source = arms(|i| {
        if i == 0 {
            r#"          column color="ink":
            column -exact-mode=(open ? "density=roomy" : "density=compact"):
              text "Pinned"
"#
            .into()
        } else {
            String::new()
        }
    });
    let mut pair = Pair::new();
    let design = "forma pins\naxes\n  density = compact | roomy\ntheme\n  \
                  ink = #112233 scheme=fixed\n    when density=roomy: #aabbcc\n";
    std::fs::write(pair.dir.path().join("app.forma"), design).unwrap();
    let [serial, parallel] = [1, 4].map(|threads| {
        let (result, page) = pair.envelope(&source, threads);
        assert_eq!(result.exit_code, 0, "{result:?}");
        assert_eq!(page.threads.is_empty(), threads == 1);
        page
    });
    fn head(page: &Published) -> &str {
        page.page().split_once("</head>").unwrap().0
    }
    assert!(head(&serial).contains("data-exact-layers"));
    assert_eq!(head(&serial), head(&parallel));
}

fn check_inline_children(children: &str) {
    let mut source = arms(|_| String::new());
    let parent = format!("      text \"Parent\" markup=\"markdown\":\n{children}");
    source.insert_str(source.find("      if open").unwrap(), &parent);
    source.push_str("component Inline:\n  props:\n    label: string\n  view:\n    text label\n");
    let mut pair = Pair::new();
    let [serial, parallel] = [1, 4].map(|threads| {
        let (result, page) = pair.envelope(&source, threads);
        assert_eq!(result.exit_code, 1, "{threads} threads");
        assert!(page.files.is_empty());
        result.findings
    });
    assert_eq!(serial, parallel);
}

#[test]
fn inline_markdown_skips_child_arms() {
    let mut runs = String::new();
    for i in 0..12 {
        runs.push_str("        if open:\n");
        runs.push_str(&lines(i).replace("      text", "          text"));
    }
    check_inline_children(&runs);
}

#[test]
fn inline_markdown_skips_child_components() {
    check_inline_children("        Inline(label=q)\n        Inline(label=q)\n");
}
