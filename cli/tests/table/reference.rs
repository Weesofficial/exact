//! The reference page, `cli/REFERENCE.md`, rendered from the operation
//! table. A test holds the committed page equal to this.

#[path = "../../../diag/tests/support/citations.rs"]
mod citations;
use citations::has_llp_citation;

use super::support::generated;
use exact_cli::table::{OPERATIONS, SECTIONS};
use exact_diag::catalog::reference_anchor;

#[test]
fn every_verb_is_in_one_section() {
    let mut anchors = std::collections::BTreeSet::from(
        [
            "exact",
            "Build for the web",
            "Agent preflight",
            "Terminal apps",
            "The Contract compiler",
            "Verbs by section",
        ]
        .map(reference_anchor),
    );
    for (title, verbs) in SECTIONS {
        assert!(
            !title.trim().is_empty(),
            "a `[[section]]` of cli/tables/operations.toml has an empty title"
        );
        let anchor = reference_anchor(title);
        assert!(
            !anchor.is_empty() && anchors.insert(anchor),
            "section `{title}` of cli/tables/operations.toml needs a unique heading anchor"
        );
        assert!(
            !verbs.is_empty(),
            "section `{title}` of cli/tables/operations.toml names no verb"
        );
    }
    let listed: Vec<&str> = SECTIONS
        .iter()
        .flat_map(|(_, verbs)| verbs.iter().copied())
        .collect();
    for op in OPERATIONS {
        assert!(
            anchors.insert(reference_anchor(op.verb)),
            "verb `{}` shares an anchor with another heading in cli/REFERENCE.md",
            op.verb
        );
        let sections = listed.iter().filter(|verb| **verb == op.verb).count();
        assert_eq!(
            sections, 1,
            "`{}` is in {sections} `[[section]]`s of cli/tables/operations.toml; list it in exactly one",
            op.verb
        );
    }
    assert_eq!(
        listed.len(),
        OPERATIONS.len(),
        "a `[[section]]` of cli/tables/operations.toml lists a verb that is no operation"
    );
}

#[test]
fn the_reference_page_is_current() {
    every_verb_is_in_one_section();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("REFERENCE.md");
    generated(&path, &page(), "cargo test -p exact-cli --test table");
}

#[test]
fn non_governs_help_omits_llp_citations() {
    let violations: Vec<&str> = OPERATIONS
        .iter()
        .filter(|op| op.verb != "governs")
        .filter(|op| {
            has_llp_citation(&exact_cli::help::verb(op))
                || has_llp_citation(op.output)
                || op.refused.is_some_and(has_llp_citation)
        })
        .map(|op| op.verb)
        .collect();
    assert!(
        violations.is_empty(),
        "cli/tables/operations.toml help and output outside governs must not cite internal LLPs: {violations:?}"
    );
}

fn page() -> String {
    let mut out = String::from(
        "# exact: command reference\n\n\
         Generated from `cli/tables/operations.toml`; do not edit. `exact help <verb>` prints a verb's \
         entry and `exact ops <verb> --json` its input and output schemas. Refusals are explained in \
         [the diagnostic reference](../diag/REFERENCE.md).\n\n### exact\n\n```text\n",
    );
    out.push_str(&exact_cli::help::top());
    out.push_str(&format!(
        "```\n\nThe parser's refusals, for every verb: {}.\n",
        ids(&exact_cli::help::parser_refusals())
    ));
    out.push_str(
        "\n### Build for the web\n\nRun `exact --static-web build APP --out DIRECTORY` to publish a site. \
         Add `--dev` for a development build, `--embed` for an ES module that another page mounts, or \
         `--fragment ID` for HTML to insert in an existing page. See the [website guide](../web/AUTHORING.md) \
         and [all build flags](../web/REFERENCE.md#build-flags).\n\n",
    );
    out.push_str(TERMINAL_AND_COMPILER);
    out.push_str("\n### Verbs by section\n\n");
    for (title, verbs) in SECTIONS {
        let links: Vec<_> = verbs
            .iter()
            .map(|v| format!("[`{v}`](#{})", reference_anchor(v)))
            .collect();
        let anchor = reference_anchor(title);
        out.push_str(&format!("- [{title}](#{anchor}): {}\n", links.join(", ")));
    }
    for (title, verbs) in SECTIONS {
        out.push_str(&format!("\n## {title}\n"));
        for verb in *verbs {
            let op = exact_cli::operation(verb)
                .expect("a test checks that every section's verbs are operations");
            let output: serde_json::Value =
                serde_json::from_str(op.output).expect("the build checks it is JSON");
            out.push_str(&format!(
                "\n### `{}`\n\n```text\n{}```\n\nIts result, when it passes:\n\n```json\n{}\n```\n",
                op.verb,
                exact_cli::help::verb(op),
                serde_json::to_string_pretty(&output).expect("JSON"),
            ));
        }
    }
    out
}

const TERMINAL_AND_COMPILER: &str = "\
### Agent preflight

`exact dev-preflight [workspace_root]` starts `exact-agent-mcp`, the local MCP server that checks Contract, on \
a directory (the current one by default). See \
[Check Contract over MCP](../docs/site/pages/agents.md#check-contract-over-mcp).

### Terminal apps

`exact tui dev terminal.contract app.ts` runs a terminal app with live reload, and \
`exact tui build terminal.contract app.ts -o my-app` writes it as one executable. Follow the \
[terminal guide](../docs/site/pages/platforms/terminal.md) to install `exact-tui-build`, the runner for `exact tui`. \
It lists the flags of [`exact tui dev`](../docs/site/pages/platforms/terminal.md#control-reloads) and \
[`exact tui build`](../docs/site/pages/platforms/terminal.md#package-files-and-types), and the \
[environment variables](../docs/site/pages/platforms/terminal.md#environment-variables).

### The Contract compiler

`contract` compiles and inspects Contract files without a host. From the root of the checkout, run \
`cargo run --locked -p contract -- <verb>`. `contract --help` lists every verb.

| Verb | What it does |
| --- | --- |
| `contract build <file.contract> --json` | Compiles a file and its imports and prints the diagnostics. `[]` means there are none. |
| `contract check <file.contract> [--fix]` | Compiles a file as `build` does and prints `ok` or the diagnostics as text. `--fix` applies the fixes that need no choice. |
| `contract vocab [<name>]` | Prints the [Contract lookup card](../contract/reference/CARD.md), or the entry for one function, tag, style or concept. |
| `contract fmt <file.contract> [--check]` | Formats a file in place. `--check` prints the changes instead and exits with status 1 if there are any. `contract fmt --uses <file.contract>` adds the `use` lines a file is missing. |
| `contract migrate <file.contract>` | Rewrites the Exact 2 spellings in one file in place. See [Migrate from Exact 2](../docs/site/pages/migrate.md#update-contract-files). |
| `contract forma check <app>` | Checks the app's design tokens. See [Forma's commands](../docs/site/pages/forma.md#commands). |
| `contract types <file.contract> [-o app.d.ts]` | Writes the TypeScript types of the file's data shapes. |
| `contract rust <file.contract> [-o shapes.rs] [--sources]` | Writes the Rust structs of the file's data shapes. `--sources` adds a `Sources` trait with a method for each data source of the app, and `dispatch_source`, which calls them. The crate that includes that output depends on `exact-plan`. |
| `contract symbols <file.contract>` | Prints each definition and reference in the file and its imports, with its file, line and column, as JSON. |
| `contract sources <file.contract>` | Lists the files the compiler reads, as JSON. |
| `contract why <file.contract> <name>` | Prints what a state, derive or other name reads, what reads it and which actions write it, as JSON. |
| `contract preflight <app-directory> [--target <host>]` | Checks offline that `app.json` lists each package the app uses, with the grants, configuration and permissions it needs. |
| `contract verify <file.contract>` | Checks the properties in the app’s test file during tests and generated runs. See [State properties](../docs/site/pages/testing.md#state-properties). |
| `contract test <file.test.contract>` | Prints a test file’s tests and steps as JSON for a tool to run. To run them, use [`exact test`](#test). |
| `contract previews <file.contract> [--verify]` | Lists the `preview` blocks in a file and its imports as JSON. `--verify` checks each one. See [Preview a component](../docs/site/pages/testing.md#preview-a-component). |
| `contract gallery <app> -o <directory>` | Shows components the app imports from private packages that ship a Forma design, varying one prop at a time. Writes the gallery app under `node_modules` or `target` in a directory Git ignores. |
| `contract lean <file.contract> [-o <file.lean>]` | Writes the program as a term for the Lean model of Contract in `semantics/`. |
";

fn ids(names: &[&str]) -> String {
    names
        .iter()
        .map(|n| format!("[`{n}`](../diag/REFERENCE.md#{n})"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn migrate_reports_nested_files_and_only_rewrites_the_selected_source() {
    let child = b"shape Note\n  id: string\ncomponent Badge\n  view\n    text \"Badge\"\n";
    let (out, scratch) = super::run(
        "exact migrate --from-exact2",
        &[
            (
                "app.contract",
                b"use Badge from \"./ui/badge.contract\"\ncomponent App:\n  view:\n    Badge()\n",
            ),
            ("ui/badge.contract", child),
        ],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let path = scratch.0.join("ui/badge.contract");
    assert_eq!(std::fs::read(&path).unwrap(), child);
    let rewrite = || {
        exact_cli::run(
            &[
                "migrate".into(),
                "ui/badge.contract".into(),
                "--write".into(),
            ],
            &scratch.0,
        )
    };
    let wrote = rewrite();
    assert_eq!(wrote.exit_code, 0, "{:?}", wrote.findings);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "type Note = {\n  id: string,\n}\ncomponent Badge:\n  view:\n    text \"Badge\"\n"
    );
    assert_eq!(rewrite().exit_code, 0);
    let scan = exact_cli::run(&["migrate".into(), "--from-exact2".into()], &scratch.0);
    assert!(scan.result["checklist"]
        .to_string()
        .contains("ui/badge.contract: unchanged"));
    let invalid = exact_cli::run(&["migrate".into(), "--write".into()], &scratch.0);
    assert_ne!(invalid.exit_code, 0);
}

fn migration_refusals(source: &str) -> Vec<exact_diag::Diagnostic> {
    let (out, scratch) = super::run(
        "exact migrate app.contract --write",
        &[("app.contract", source.as_bytes())],
    );
    assert_eq!(out.exit_code, 1);
    let scan = exact_cli::run(&["migrate".into(), "--from-exact2".into()], &scratch.0);
    let lines = scan.result["checklist"].as_array().unwrap();
    for finding in &out.findings {
        let position = match &finding.range {
            Some(r) => format!("{}:{}", r.line, r.column),
            None => String::new(),
        };
        let expected = format!("app.contract:{position} {}", finding.message);
        assert!(lines.iter().any(|line| line == &expected), "{lines:?}");
    }
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("app.contract")).unwrap(),
        source
    );
    out.findings
}

#[test]
fn migrate_reports_a_finding_with_a_source_range_for_each_refusal() {
    let source = r#"shape Note
  id: string
component App
  view
    text "été" color=(1 + )
component Badge
  view
    text "été" color=(2 + ]
"#;
    let found: Vec<_> = migration_refusals(source)
        .iter()
        .map(|finding| {
            let range = finding.range.as_ref().unwrap();
            assert_eq!(range.file, "app.contract");
            assert!(finding.message.starts_with("[syntax-expected-expression] "));
            (&source[range.start..range.end], range.line, range.column)
        })
        .collect();
    assert_eq!(found, [(")", 5, 27), ("]", 8, 27)]);
}

#[test]
fn migrate_locates_the_end_of_an_unfinished_file() {
    for source in [
        "component App",
        "component App\n",
        "component App:\n  view:\n    column(id=\"été\",",
    ] {
        let errors = migration_refusals(source);
        assert_eq!(errors.len(), 1, "{errors:?}");
        let eof = exact_diag::Range::in_text("app.contract", source, source.len(), source.len());
        assert_eq!(errors[0].range.as_ref(), Some(&eof));
    }
}

#[test]
fn migrate_labels_a_converted_position_without_claiming_a_source_range() {
    let source = "component App\n  view\n    button(\"é\", -exact-press-scale=0.5, padding=4)\n";
    let errors = migration_refusals(source);
    let [error] = errors.as_slice() else {
        panic!("{errors:?}");
    };
    assert!(error.range.is_none());
    assert!(
        error.message.starts_with(
            "[syntax-expected-expression] At line 4, column 7 after the syntax conversion, "
        ),
        "{error:?}"
    );
}

#[test]
fn module_help_lists_every_provider_once() {
    let module = OPERATIONS.iter().find(|op| op.verb == "module").unwrap();
    let (_, listed) = module.description.split_once("`install NAME`\n").unwrap();
    let (listed, _) = listed.split_once("\n`").unwrap();
    let mut listed: Vec<_> = listed
        .lines()
        .flat_map(|line| line.split_once(' ').unwrap().1.split(", "))
        .collect();
    listed.sort_unstable();
    let refusal = exact_module_schema::local::install::files("").unwrap_err();
    let names = refusal
        .strip_prefix("Choose ")
        .unwrap()
        .trim_end_matches('.');
    let names = names.replace(" or ", ", ");
    assert_eq!(listed, names.split(", ").collect::<Vec<_>>());
}

#[test]
fn migration_names_the_music_that_no_host_runs() {
    let music = b"shape Clock\n  bpm: number\ncomponent App\n  resource beat = exactTransport() as shape Clock\n  view\n    text beat.bpm\n";
    let (out, dir) = super::run(
        "exact migrate --from-exact2",
        &[
            ("app.json", br#"{"app":{"id":"org.example.recipe","name":"Recipe"},"packages":["@exact/clipboard"],"grants":["clipboard.write"]}"#),
            ("beat.contract", music),
            ("app.contract", b"shape Title\n  title: string\ncomponent App\n  resource info = playSound() as shape Title\n  view\n    text info.title\n"),
            ("app.ts", b"export function playSound() { return { title: 'Song title' }; }\n"),
            ("midi.contract", b"component App:\n  action connect:\n    requestMIDIAccess()\n  view:\n    button \"Connect\" press=connect\n"),
            ("sequence.contract", b"component App\n  state on = false\n  sequence groove when on\n    play([], bpm=120)\n  view\n    text \"Drums\"\n"),
            ("hit.contract", b"component App:\n  action hit(src: string):\n    playSound(src, at=performanceNow() + 100)\n  view:\n    button \"Kick\" press=hit(\"assets/kick.wav\")\n"),
            ("timed.contract", b"component App\n  action hit\n    playSound(\"assets/kick.wav\", at=performanceNow() + 100)\n  view\n    button \"Kick\" press=hit\n"),
            ("pads.contract", b"sound \"assets/kick.wav\"\nshape Pad\n  src: string\ncomponent App\n  action hit\n    playSound(\"assets/kick.wav\")\n  view\n    button \"Kick\" press=hit\n"),
            ("assets/kick.wav", &kick_wav()),
            ("capture.contract", b"use pcmTap from \"@exact/media-capture\"\ncomponent App\n  view\n    text \"Live\"\n"),
            ("stream.contract", b"use pcmTap from \"@exact/media\"\ncomponent App:\n  view:\n    text \"Live\"\n"),
            ("copy.contract", b"use writeText from \"@exact/clipboard\"\ncomponent App:\n  action copy:\n    writeText(text=\"Hello\")\n  view:\n    button \"Copy\" press=copy\n"),
            ("alias.contract", b"use writeText as playSound from \"@exact/clipboard\"\ncomponent App:\n  action copy:\n    playSound(text=\"Hello\")\n  view:\n    button \"Copy\" press=copy\n"),
            ("local.contract", br#"fn playSound(title: string) -> string = title
component playSound:
  state title = "Start"
  action playSound:
    title = "Pressed"
  view:
    button playSound(title) press=playSound
"#),
            ("text.contract", b"shape Entry\n  value: string\ncomponent App\n  view\n    text \"exactMIDI() and sequence\"\n"),
        ],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let steps = out.result["checklist"].as_array().unwrap();
    for (file, reason) in [
        ("beat", "no host runs `exactTransport()`"),
        ("beat", "standalone iOS, Android and web"),
        (
            "beat",
            "standalone iOS, macOS, Android and web, run `exact module install audio`",
        ),
        ("app", "ready"),
        ("midi", "no host runs `requestMIDIAccess()`"),
        ("sequence", "no host runs `sequence`"),
        ("timed", "unchanged"),
        ("hit", "unchanged"),
        ("hit", "declares no `sound`"),
        ("pads", "ready"),
        ("pads", "refuses its sounds on Linux, Windows"),
        ("capture", "@exact/media-capture"),
        ("stream", "pcmTap"),
        ("copy", "unchanged"),
        ("alias", "unchanged"),
        ("local", "unchanged"),
        ("text", "ready"),
    ] {
        let step = steps
            .iter()
            .filter_map(|s| s.as_str())
            .find(|s| s.starts_with(&format!("{file}.contract:")) && s.contains(reason))
            .unwrap_or_else(|| panic!("{file}: {reason}: {steps:?}"));
        if !matches!(reason, "ready" | "unchanged") {
            assert!(!step.contains("ready"), "{step}");
        }
    }
    assert_eq!(std::fs::read(dir.0.join("beat.contract")).unwrap(), music);
}

fn kick_wav() -> Vec<u8> {
    let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wav.extend(b"\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x04\0\0\0\0\0\0\0");
    wav
}

/// The checklist names the hosts where `exact check` refuses the same app.
#[test]
fn migration_agrees_with_check_about_music() {
    let wav = kick_wav();
    let hosts = [
        ("Web", "web"),
        ("iOS", "ios"),
        ("macOS", "macos"),
        ("Android", "android"),
        ("Linux", "linux"),
        ("Windows", "windows"),
    ];
    for source in [
        "sound \"assets/kick.wav\"\ncomponent App:\n  view:\n    text \"Drums\"\n",
        "sound \"assets/kick.wav\"\ncomponent App:\n  action hit:\n    playSound(\"assets/kick.wav\")\n  view:\n    button \"Kick\" press=hit\n",
        "sound \"assets/kick.wav\"\ntype Hit = {\n  src: string,\n  at: number,\n  gain: number,\n  group: string,\n}\nfn noHits() -> Hit[] = []\ncomponent App:\n  state hits = noHits()\n  action hit:\n    playSounds(hits)\n  view:\n    button \"Hit\" press=hit\n",
        "sound \"assets/kick.wav\"\ncomponent App:\n  action hit:\n    setSounds(gain=0.5)\n  view:\n    button \"Fade\" press=hit\n",
        "component App:\n  action hit:\n    stopSounds()\n  view:\n    button \"Stop\" press=hit\n",
        "component App:\n  action hit(src: string):\n    playSound(src)\n  view:\n    button \"Kick\" press=hit(\"assets/kick.wav\")\n",
        "component App:\n  state on = false\n  sequence groove when on:\n    play([], bpm=120)\n  view:\n    text \"Drums\"\n",
        "type Clock = {\n  bpm: number,\n}\ncomponent App:\n  resource beat = exactTransport() as shape Clock\n  view:\n    text beat.bpm\n",
        "type Ports = {\n  state: string,\n}\ncomponent App:\n  resource midi = exactMIDI() as shape Ports\n  view:\n    text midi.state\n",
        "component App:\n  action connect:\n    requestMIDIAccess()\n  view:\n    button \"Connect\" press=connect\n",
        "component App:\n  action hit:\n    sendMIDI(\"\", [144, 60, 100])\n  view:\n    button \"Hit\" press=hit\n",
    ] {
        let files: [(&str, &[u8]); 3] = [
            ("app.json", br#"{"app":{"id":"org.example.drums","name":"Drums"}}"#),
            ("app.contract", source.as_bytes()),
            ("assets/kick.wav", &wav),
        ];
        let (out, dir) = super::run("exact migrate --from-exact2", &files);
        let steps = out.result["checklist"].as_array().unwrap();
        let text = |prefix: &str| {
            let mut steps = steps.iter().filter_map(|s| s.as_str());
            steps.find_map(|s| s.strip_prefix(prefix)).map(String::from)
        };
        let nowhere = text("app.contract: no host runs ").is_some();
        let sounds = text("app.contract: `exact check` refuses its sounds on ");
        assert_ne!(nowhere, sounds.is_some(), "{source}{steps:?}");
        let undeclared = text("app.contract: it plays a sound but declares no `sound`").is_some();
        for (name, host) in hosts {
            let refused = exact_cli::run(&["check".into(), host.into()], &dir.0).exit_code != 0;
            let named = sounds.as_ref().is_some_and(|s| s.contains(name));
            let named = named || (undeclared && host == "web");
            assert_eq!(refused, nowhere || named, "{host}: {source}{steps:?}");
        }
    }
}
