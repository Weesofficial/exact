use super::*;
use crate::local::rust::{
    desktop, inputs, left_out, lock_folder, named, repairs, selected, staged_manifest, web,
};

const ID: &str = "local/barcode";
const PROVIDER: &str = "apps/shop/modules/barcode/rust";

/// A repository whose app answers `local/barcode` in Rust. The provider uses the `reader`
/// crate of the repository, which finds `words` through its workspace, and replaces `lines`.
fn repository() -> App {
    let repository = App::new();
    for (path, text) in [
        ("app.json", r#"{"packages":["local/barcode"]}"#),
        (
            "modules/barcode/module.contract",
            "module:\n  async decode(text: string) -> string\n",
        ),
        ("modules/barcode/rust/lib.rs", "mod digits;"),
        ("modules/barcode/rust/digits.rs", ""),
        ("modules/barcode/rust/vendor/bars/Cargo.toml", ""),
        ("modules/barcode/rust/vendor/bars/src/lib.rs", ""),
        (
            ".cargo/config.toml",
            "include = [\"../../../settings/ios.toml\"]",
        ),
        ("rust-toolchain.toml", ""),
        ("modules/barcode/rust/Cargo.lock", "version = 4\n"),
        (
            "modules/barcode/rust/Cargo.toml",
            r#"[package]
name = "barcode"
version = "1.0.0"
[[bin]]
name = "try"
path = "try.rs"
[dependencies]
reader = { path = "../../../../../crates/reader" }
[dev-dependencies]
kit = { path = "../../../../../crates/kit" }
[patch.crates-io]
lines = { path = "../../../../../crates/lines" }
[workspace.dependencies]
absent = { path = "../../../../../crates/absent" }
[profile.release]
opt-level = "s"
"#,
        ),
    ] {
        repository.file(&format!("apps/shop/{path}"), text);
    }
    for (path, text) in [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n[workspace.dependencies]\nwords = { path = \"crates/words\" }\nabsent = { path = \"crates/absent\" }\n",
        ),
        (
            "crates/reader/Cargo.toml",
            "[package]\nname = \"reader\"\n[dependencies]\nwords = { workspace = true, optional = true }\nabsent = { workspace = true, optional = true }\n[dev-dependencies]\nsamples = { path = \"../samples\" }\n[target.'cfg(unix)'.dev-dependencies]\nsamples = { path = \"../samples\" }\n",
        ),
        (".cargo/config.toml", ""),
        ("rust-toolchain.toml", ""),
        (
            "settings/ios.toml",
            "include = [{ path = \"size.toml\" }, { path = \"absent.toml\", optional = true }]",
        ),
        ("settings/size.toml", ""),
        (
            "crates/lines/Cargo.toml",
            "[package]\nname = \"lines\"\n[workspace.dependencies]\nsamples = { path = \"../samples\" }\n",
        ),
        ("crates/lines/src/lib.rs", ""),
        ("crates/reader/src/lib.rs", ""),
        ("crates/words/Cargo.toml", "[package]\nname = \"words\"\n"),
        ("crates/words/src/words.txt", ""),
        ("crates/samples/Cargo.toml", "[package]\nname = \"samples\"\n"),
        ("crates/kit/Cargo.toml", "[package]\nname = \"kit\"\n"),
    ] {
        repository.file(path, text);
    }
    repository
}

#[test]
fn rustc_paths_are_relative_to_the_remapped_root() {
    let repo = repository();
    let dir = repo.0.join(PROVIDER);
    let files = inputs(dir.parent().unwrap()).unwrap();
    let provider = crate::local::rust::build::Provider::new(dir, files).unwrap();
    let expected = Path::new("modules/barcode/rust/lib.rs");
    for name in [
        r"\apps\shop\modules\barcode\rust\lib.rs",
        "/apps/shop/modules/barcode/rust/lib.rs",
    ] {
        assert_eq!(provider.source(name).as_deref(), Some(expected));
    }
    let reader = dunce::canonicalize(repo.0.join("crates/reader/src/lib.rs")).unwrap();
    assert_eq!(provider.source("crates/reader/src/lib.rs"), Some(reader));
    assert_eq!(provider.source("entry.rs"), None);
}

fn record(repository: &Path) -> Release {
    let app = repository.join("apps/shop");
    let record = |target| release_for(&app, target, "shop", &[ID]).unwrap();
    let ios = record(Target::Ios);
    for target in [
        Target::Android,
        Target::Linux,
        Target::Macos,
        Target::Windows,
    ] {
        assert_eq!(ios.implementations, record(target).implementations);
    }
    ios
}

#[test]
fn a_host_builds_rust_when_its_own_folder_has_no_provider() {
    let repository = repository();
    let app = repository.0.join("apps/shop");
    let rust = |target| selected(&load(&app, ID, target).unwrap(), target);
    let refusal = |target| load(&app, ID, target).unwrap_err();
    // Only a permission of the module, which does not choose its language.
    repository.file(
        "apps/shop/modules/barcode/android/AndroidManifest.xml",
        "<manifest/>",
    );
    assert!(rust(Target::Ios) && rust(Target::Android));
    assert!(rust(Target::Linux) && rust(Target::Macos) && rust(Target::Windows));
    // The web asks for it by an import, because a page gives it no files and no clock.
    let module = app.join("modules/barcode");
    let error = refusal(Target::Web);
    assert!(
        error.contains(r#"write `export * from "exact:rust"`"#),
        "{error}"
    );
    repository.file("apps/shop/modules/barcode/web/index.ts", "export {}");
    let record = || {
        release_for(&app, Target::Web, "shop", &[ID])
            .unwrap()
            .implementations
    };
    let own = record();
    assert!(!rust(Target::Web) && !web::imported(&module).unwrap());
    repository.file(
        "apps/shop/modules/barcode/web/index.ts",
        "export * from 'exact:rust'",
    );
    assert!(web::imported(&module).unwrap());
    let shared = record();
    assert_ne!(own, shared);
    repository.file("apps/shop/modules/barcode/rust/digits.rs", "// changed");
    assert_ne!(shared, record());
    repository.file("apps/shop/modules/barcode/ios/Barcode.swift", "");
    assert!(!rust(Target::Ios) && rust(Target::Android) && rust(Target::Macos));
    repository.file("apps/shop/modules/barcode/macos/Barcode.swift", "");
    assert!(!rust(Target::Macos));
    repository.file("apps/shop/modules/barcode/android/Barcode.kt", "");
    assert!(!rust(Target::Android) && rust(Target::Linux));
    repository.file("apps/shop/modules/barcode/linux/lib.rs", "");
    assert!(!rust(Target::Linux) && rust(Target::Windows));
    repository.file("apps/shop/modules/barcode/windows/lib.rs", "");
    assert!(!rust(Target::Windows));
    // Without the entry, the folder is the author's own.
    fs::remove_file(app.join("modules/barcode/rust/lib.rs")).unwrap();
    for (target, own) in [
        (Target::Ios, "ios/"),
        (Target::Android, "android/"),
        (Target::Linux, "linux/lib.rs"),
        (Target::Macos, "macos/"),
        (Target::Windows, "windows/lib.rs"),
    ] {
        assert!(!rust(target));
        fs::remove_dir_all(app.join("modules/barcode").join(target.as_str())).unwrap();
        let error = refusal(target);
        let expected = format!("modules/barcode/{own} or modules/barcode/rust/lib.rs");
        assert!(error.contains(&expected), "{error}");
    }
}

#[test]
fn a_release_covers_the_rust_provider_and_the_crates_it_reaches() {
    let repository = repository();
    let first = record(&repository.0);
    for file in [
        "apps/shop/modules/barcode/rust/digits.rs",
        "apps/shop/modules/barcode/rust/Cargo.lock",
        "apps/shop/.cargo/config.toml",
        "apps/shop/rust-toolchain.toml",
        ".cargo/config.toml",
        "rust-toolchain.toml",
        "settings/ios.toml",
        "settings/size.toml",
        "crates/lines/src/lib.rs",
        "crates/reader/src/lib.rs",
        "crates/words/src/words.txt",
        "crates/kit/Cargo.toml",
        "Cargo.toml",
    ] {
        let text = fs::read_to_string(repository.0.join(file)).unwrap();
        repository.file(file, &format!("{text}\n# changed"));
        assert!(first.check(&record(&repository.0)).is_err(), "{file}");
        repository.file(file, &text);
    }
    for file in [
        "apps/shop/modules/barcode/rust/target/words.d",
        "apps/shop/modules/barcode/rust/vendor/bars/src/lib.rs",
        "apps/shop/modules/barcode/web/index.mjs",
        "crates/reader/Cargo.lock",
        "crates/reader/tests/read.rs",
        "crates/samples/src/lib.rs",
    ] {
        repository.file(file, "// unrelated");
        assert_eq!(first, record(&repository.0), "{file}");
    }
    let moved = repository.0.with_extension("moved");
    fs::rename(&repository.0, &moved).unwrap();
    let copy = record(&moved);
    fs::rename(&moved, &repository.0).unwrap();
    assert_eq!(first, copy);

    // Without a crate outside the app, a configuration above the app is the computer's.
    let manifest = repository.0.join(PROVIDER).join("Cargo.toml");
    fs::write(manifest, "[package]\nname = \"barcode\"\n").unwrap();
    let alone = record(&repository.0);
    repository.file(".cargo/config.toml", "# changed");
    assert_eq!(alone, record(&repository.0));
    repository.file("apps/shop/.cargo/config.toml", "# changed");
    assert!(alone.check(&record(&repository.0)).is_err());
}

#[test]
fn a_release_covers_what_a_build_script_can_read() {
    let repository = repository();
    let reader = repository.0.join("crates/reader");
    repository.file("crates/reader/build.rs", "");
    for (file, covered, checked) in [
        ("tests/words.txt", true, true),
        (".words", true, true),
        ("Cargo.lock", true, true),
        ("out/", true, true),
        ("out/.exact/words.txt", false, true),
        ("macros/Cargo.toml", true, true),
        ("target/words.d", false, false),
        (".git/HEAD", false, false),
        (".exact/ios-cache/words.d", false, false),
    ] {
        let before = record(&repository.0);
        if file.ends_with('/') {
            fs::create_dir(reader.join(file)).unwrap();
        } else {
            repository.file(&format!("crates/reader/{file}"), "");
        }
        assert_eq!(before != record(&repository.0), covered, "{file}");
        let named = named(&reader, |path| path.starts_with(reader.join("out"))).unwrap();
        assert_eq!(named.contains(&reader.join(file)), checked, "{file}");
    }
    // The build asks this about a file that a script names before it exists.
    for (file, out) in [
        ("absent/target/flag", false),
        ("target/flag", true),
        (".Exact/flag", true),
        (".ds_store", true),
    ] {
        let path = repository.0.join("crates/words").join(file);
        assert_eq!(left_out(&path), out, "{file}");
    }
    // Each link moves between two equal files, two equal folders or two names of nothing.
    repository.file("crates/words/one/a", "");
    repository.file("crates/words/two/a", "");
    #[cfg(unix)]
    for (from, to) in [
        ("reader/link", ".words"),
        ("reader/link", "Cargo.lock"),
        ("reader/link", "one"),
        ("reader/link", "two"),
        ("words/link", "one"),
        ("words/link", "two"),
    ] {
        let before = record(&repository.0);
        let link = repository.0.join("crates").join(from);
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(to, link).unwrap();
        assert_ne!(before, record(&repository.0), "{from} {to}");
    }
    // Any new file counts in the folders of this crate, but not in those of `words`.
    let inputs = inputs(repository.0.join(PROVIDER).parent().unwrap()).unwrap();
    let folders = inputs.iter().filter(|path| path.is_dir());
    let folders: Vec<_> = folders.filter(|path| !path.is_symlink()).collect();
    let counts = |dir: &Path| {
        let dir = dir.canonicalize().unwrap();
        folders.iter().any(|folder| folder.starts_with(&dir))
    };
    assert!(counts(&reader) && !counts(&repository.0.join("crates/words")));
}

#[test]
fn a_release_covers_each_crate_whose_code_runs_in_the_build() {
    let repository = repository();
    let changes = |file: &str, text: &str| {
        let before = record(&repository.0);
        repository.file(file, text);
        before != record(&repository.0)
    };
    let library = "[dependencies]\nwords.workspace = true\n";
    let script = "[build-dependencies]\nwords.workspace = true\n";
    let macros = "[lib]\nproc-macro = true\n";
    for (reader, words, covered) in [
        (library, "", false),
        (library, macros, true),
        (library, "[lib]\nproc_macro = true\n", true),
        (library, "[lib]\ncrate-type = [\"proc-macro\"]\n", true),
        (script, "", true),
        (&script.replace('-', "_"), "", true),
        (&format!("{library}{macros}"), "", true),
    ] {
        for (name, rest) in [("reader", reader), ("words", words)] {
            let text = format!("[package]\nname = \"{name}\"\n{rest}");
            repository.file(&format!("crates/{name}/Cargo.toml"), &text);
        }
        let case = format!("{reader}{words}");
        assert_eq!(
            changes("crates/words/tests/a.txt", &case),
            covered,
            "{case}"
        );
    }
    // This one replaces a crate that Cargo downloads.
    assert!(changes("crates/lines/tests/a.txt", ""));
}

#[test]
fn a_rust_provider_brings_its_lock_and_every_value_of_its_manifest() {
    let repository = repository();
    let refuses = |file: &str, text: Option<&str>, expected: &str| {
        let path = repository.0.join(PROVIDER).join(file);
        let old = fs::read(&path).ok();
        match text {
            Some(text) => fs::write(&path, text).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        let error = inputs(path.ancestors().nth(2).unwrap()).unwrap_err();
        assert!(error.contains(expected), "{error}");
        match old {
            Some(old) => fs::write(&path, old).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
    };
    refuses("Cargo.lock", None, "cargo generate-lockfile");
    refuses("build.rs", Some(""), "cannot run a build script");
    for (manifest, expected) in [
        ("[workspace]", "needs a [package]"),
        ("[package]\nedition.workspace = true", "cannot inherit"),
        (
            "[package]\n[dependencies]\nwords.workspace = true",
            "cannot inherit",
        ),
        (
            "[package]\nbuild = \"make.rs\"",
            "cannot run a build script",
        ),
    ] {
        refuses("Cargo.toml", Some(manifest), expected);
    }
    for (file, text) in [("build.rs", ""), ("Cargo.toml", "[package]\nbuild = false")] {
        repository.file(&format!("{PROVIDER}/{file}"), text);
    }
    inputs(repository.0.join(PROVIDER).parent().unwrap()).unwrap();
}

#[test]
fn the_build_moves_a_provider_with_its_dependencies_and_profile() {
    let repository = repository();
    let dir = repository.0.join(PROVIDER);
    let staged = || -> toml::Table {
        toml::from_str(&staged_manifest(&dir, "exact_barcode", "cdylib").unwrap()).unwrap()
    };
    let manifest = staged();
    assert_eq!(manifest["package"]["name"].as_str(), Some("barcode"));
    assert_eq!(manifest["lib"]["name"].as_str(), Some("exact_barcode"));
    assert_eq!(manifest["lib"]["path"].as_str(), Some("entry.rs"));
    assert_eq!(manifest["lib"]["crate-type"][0].as_str(), Some("cdylib"));
    assert_eq!(
        manifest["profile"]["release"]["opt-level"].as_str(),
        Some("s")
    );
    assert!(!manifest.contains_key("bin"));
    let reader = Path::new(manifest["dependencies"]["reader"]["path"].as_str().unwrap());
    assert_eq!(
        reader,
        repository.0.join("crates/reader").canonicalize().unwrap()
    );

    fs::remove_file(dir.join("Cargo.toml")).unwrap();
    assert_eq!(staged()["package"]["name"].as_str(), Some("provider"));
}

#[test]
fn a_rust_provider_answers_calls_and_streams() {
    let repository = repository();
    let app = repository.0.join("apps/shop");
    let generate = |declaration: &str, target| {
        let text = format!(
            "type Line = {{ id: string, note: string? }}\n\
             type Codes = {{ lines: Line[], best: Line? }}\n\
             type Image = {{ data: bytes }}\nmodule:\n{declaration}"
        );
        repository.file("apps/shop/modules/barcode/module.contract", &text);
        crate::codegen::generate_rust_provider(&interface(&app, ID).unwrap(), target)
    };
    let api = generate(
        "  async decode(text: string, bold: boolean) -> string\n  read last() -> Codes\n",
        Target::Ios,
    );
    let api = api.unwrap();
    assert!(api.contains("use super::module::{Fields as _Fields, Json, Service};"));
    assert!(api.contains(r#""decode" => &["bold", "text"],"#));
    assert!(api.contains("pub trait Operations"));
    assert!(api.contains("fn decode(") && api.contains("fn last("));
    for result in ["Line", "Codes"] {
        assert_eq!(api.matches(&format!("From<{result}> for Json")).count(), 1);
    }
    for (declaration, expected) in [
        (
            "  present decode(text: string) -> bool\n",
            "Change `present decode`",
        ),
        ("  value ready: boolean\n", "ios refuses `value ready`"),
        (
            "  view barcode-view:\n    prop paused: boolean = false\n",
            "native views",
        ),
        ("  async decode(at: Line) -> string\n", "argument decode.at"),
    ] {
        let error = generate(declaration, Target::Ios).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    for (declaration, field) in [
        (
            "  async decode(image: bytes) -> string\n",
            "pub image: Vec<u8>,",
        ),
        ("  read image() -> Image\n", "pub data: Vec<u8>,"),
        (
            "  read images() -> bytes[]?\n",
            "-> Result<Option<Vec<Vec<u8>>>, String>",
        ),
    ] {
        for target in [
            Target::Ios,
            Target::Macos,
            Target::Android,
            Target::Web,
            Target::Linux,
            Target::Windows,
        ] {
            let api = generate(declaration, target).unwrap();
            assert!(api.contains(field), "{api}");
        }
    }
    for (declaration, expected) in [(
        "  async decode(image: bytes) -> string\n  value ready: boolean\n",
        "refuses `value ready` of local/barcode. Declare",
    )] {
        for target in [Target::Linux, Target::Windows] {
            let _ = generate(declaration, target);
            let schema = load(&app, ID, target).unwrap();
            let error = desktop::Library::select(&schema, target, "digest").err();
            let error = error.unwrap();
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("/lib.rs"), "{error}");
        }
    }
    let error = generate("  async decode(at: Line) -> string\n", Target::Android);
    let expected = "argument decode.at. Use bool, number, string, bytes or Id<T>";
    assert!(error.unwrap_err().contains(expected));

    let codes = "  stream codes(from: string): Codes lossless(3)\n";
    for target in [
        Target::Ios,
        Target::Macos,
        Target::Android,
        Target::Linux,
        Target::Windows,
    ] {
        let api = generate(codes, target).unwrap();
        for part in [
            "fn codes(&mut self, context: &Context, args: CodesArgs, sender: Sender<Codes>) -> Result<(), String>;",
            "Operations::codes(self,context,args,context.sender()?).map(Json::from)",
            r#""codes" => &["from"],"#,
        ] {
            assert!(api.contains(part), "{api}");
        }
    }
    for target in [
        Target::Ios,
        Target::Macos,
        Target::Android,
        Target::Linux,
        Target::Windows,
    ] {
        let api = generate("  stream frames(key: bytes): Image lossless(3)\n", target).unwrap();
        for part in [
            "pub key: Vec<u8>,",
            "args: FramesArgs, sender: Sender<Image>)",
        ] {
            assert!(api.contains(part), "{api}");
        }
    }
    let lists = "  async decode(texts: string[], at: number?) -> string\n";
    let error = generate(codes, Target::Web).unwrap_err();
    assert!(error.contains("web refuses `stream codes`"), "{error}");
    for target in [Target::Linux, Target::Windows, Target::Macos, Target::Web] {
        let api = generate(lists, target).unwrap();
        assert!(api.contains("pub texts: Vec<String>,") && api.contains("pub at: Option<f64>,"));
    }
    for target in [Target::Ios, Target::Android] {
        let error = generate(lists, target).unwrap_err();
        assert!(error.contains("argument decode.texts"), "{error}");
    }

    let sender = "type Sender = { id: string }\nmodule:\n  stream codes: Sender lossless(3)\n";
    let sender = meter_schema(sender);
    for api in [
        crate::codegen::generate_rust_provider(&sender, Target::Android),
        crate::codegen::generate_windows(&sender),
        crate::codegen::generate_linux(&sender),
    ] {
        assert!(api.unwrap_err().contains("Rename the type `Sender`"));
    }

    let asks = |grant| {
        meter_schema(&format!(
            "module:\n  requires {grant}\n  read cell() -> string\n"
        ))
    };
    let provide = |grant| crate::codegen::generate_rust_provider(&asks(grant), Target::Windows);
    assert!(provide("clipboard.write").is_ok() && provide("device.screen-capture").is_ok());
    for api in [
        provide("media.camera"),
        crate::codegen::generate_windows(&asks("media.camera")),
    ] {
        assert!(api
            .unwrap_err()
            .contains("only `clipboard.write` and `device` grants"));
    }
}

#[allow(dead_code)]
#[path = "../../../../rust-runtime/module.rs"]
mod runtime;

#[test]
fn a_thread_that_cannot_start_answers_with_the_system_error() {
    use runtime::{later, Json};
    use std::{io, sync::mpsc};

    struct Reply(mpsc::Sender<Result<Json, String>>);
    impl later::Reply for Reply {
        fn cancelled(&self) -> bool {
            false
        }
        fn give(self: Box<Self>, result: Result<Json, String>) {
            self.0.send(result).unwrap();
        }
    }

    let (sender, answer) = mpsc::channel();
    let error = io::Error::from(io::ErrorKind::WouldBlock);
    let reason = error.to_string();
    later::dispatch(Box::new(Reply(sender)), |_| Err(error));
    assert_eq!(answer.recv().unwrap(), Err(reason));
}

#[test]
fn a_provider_reads_only_the_canonical_text_of_bytes() {
    use runtime::Json;
    let read = |text: &str| Json::String(text.into()).to_bytes();
    let all = Vec::from_iter(0..=u8::MAX);
    for (bytes, text) in [
        (&[][..], ""),
        (&[0], "AA=="),
        (&[251, 255], "+/8="),
        (&[251, 255, 254], "+//+"),
    ] {
        assert_eq!(runtime::base64(bytes), text);
        assert_eq!(read(text).unwrap(), bytes);
    }
    for length in 0..=all.len() {
        let bytes = &all[all.len() - length..];
        assert_eq!(read(&runtime::base64(bytes)).unwrap(), bytes);
        assert_eq!(Json::from(bytes.to_vec()).to_bytes().unwrap(), bytes);
    }
    let others = "A AA AAA AAA== = == ==== A=== AA=A AA==AAAA AB== AAB= -_-_ éé".split(' ');
    for text in others.chain(["AAA ", "AAAA\n"]) {
        assert_eq!(read(text), None, "{text:?}");
    }
    assert_eq!(Json::Number(0.0).to_bytes(), None);
}

#[test]
fn a_crate_that_a_workspace_excludes_has_its_own_lock() {
    let repository = App::new();
    repository.file("Cargo.toml", "[workspace]\nmembers = [\"data\"]\n");
    repository.file("data/Cargo.toml", "[package]\nname = \"data\"\n");
    let root = repository.0.canonicalize().unwrap();
    let folder = || lock_folder(&root.join("data")).unwrap();
    assert_eq!(folder(), root);
    repository.file("Cargo.toml", "[workspace]\nexclude = [\"data\"]\n");
    assert_eq!(folder(), root.join("data"));
}

#[test]
fn a_broken_or_missing_crate_can_be_repaired_with_those_beyond_it() {
    let repository = App::new();
    for (path, text) in [
        ("Cargo.toml", "[workspace"),
        ("meter/Cargo.toml", "[workspace]\n[dependencies]\nscale = { path = \"../scale\" }\nticks = { path = \"../ticks\" }\n[dev-dependencies]\nother = { path = \"../other\" }\n"),
        // Its workspace cannot be read.
        ("scale/Cargo.toml", "[dependencies]\nlines = { workspace = true }\n"),
        ("other/Cargo.toml", ""),
    ] {
        repository.file(path, text);
    }
    let root = repository.0.canonicalize().unwrap();
    let found = repairs(vec![root.join("meter")]);
    let found: Vec<_> = found
        .iter()
        .filter(|path| path.starts_with(&root))
        .collect();
    let ticks = root.join("meter").join("../ticks");
    let expected = [
        root.join("Cargo.toml"),
        root.join("meter"),
        ticks,
        root.join("scale"),
    ];
    assert_eq!(found, expected.iter().collect::<Vec<_>>());
}

/// The part of the Linux host that the bindings of a view name.
const LINUX: &str = r#"#![allow(unused_imports)]
pub mod providers { pub use crate::module::{Context, Fields, Json, Service}; }
pub mod desktop {
    pub mod editor {
        pub struct Action;
        pub struct Editor<T>(pub T);
        impl<T> Editor<T> { pub fn encode(self) -> Action { Action } }
    }
    pub mod views {
        use crate::module::{Fields, Json};
        pub mod gtk { pub struct Widget; }
        pub type Props = std::collections::BTreeMap<String, String>;
        pub type Factory = fn(Events) -> Box<dyn View>;
        #[derive(Clone)]
        pub struct Events;
        impl Events {
            pub fn session(&self) -> &str { "one" }
            pub fn emit(&self, name: &str, value: Option<Json>) {
                assert_eq!((name, value), ("picked", Some(Json::String("d1".into()))));
            }
        }
        pub trait View {
            fn child(&self) -> gtk::Widget;
            fn apply(&mut self, props: &Props) -> Result<(), String>;
            fn dispatch(&mut self, name: &str, fields: &Fields) -> Result<Json, String>;
        }
        pub struct Bindings {
            pub package: &'static str,
            pub views: &'static [(&'static str, Factory)],
            pub present: Option<fn(&str, &str, &Fields) -> Result<super::editor::Action, String>>,
        }
    }
}
"#;

const MOVES: &str = r#"
use super::api::*;
pub struct Provider;
impl Operations for Provider {
    fn r#move(&mut self, _: &Context, args: MoveArgs) -> Result<Moved, String> {
        let rest = vec![args.card.clone(), ExactId_Card(args.card.0.clone() + "0")];
        let mut moved = moved(args.card, args.destination, rest);
        moved.side = match args.side { Side::FaceUp => Side::Down, Side::Down => Side::FaceUp };
        Ok(moved)
    }
}
fn moved(card: ExactId_Card, deck: ExactId_Deck, rest: Vec<ExactId_Card>) -> Moved {
    Moved { card, deck, last: None, rest, side: Side::Down }
}
"#;

const VIEW: &str = r#"
use super::api::card_panel::{Command, Events, Implementation, Props, TopArgs, UndoArgs};
use crate::exact_linux::desktop::views::gtk::Widget;
pub struct CardPanel(Events);
impl Implementation for CardPanel {
    fn new(events: Events) -> Self { Self(events) }
    fn widget(&self) -> Widget { Widget }
    fn update(&mut self, props: Props) { assert_eq!(props.card, ExactId_Card("01".into())); }
    fn command(&mut self, Command::Select { card }: Command) {
        assert_eq!(card, ExactId_Card("02".into()));
        self.0.emit_picked(ExactId_Deck("d1".into()));
    }
    fn undo(&mut self, args: UndoArgs) -> Result<Moved, String> {
        if args.strokes > 1.0 { return Err("one stroke".into()); }
        Ok(moved(ExactId_Card("01".into()), ExactId_Deck("d1".into()), vec![]))
    }
    fn top(&mut self, _: TopArgs) -> Result<Option<ExactId_Card>, String> { Ok(None) }
}
"#;

const CALL: &str = r#"
#![allow(dead_code)]
mod api;
mod exact_linux;
mod implementation;
#[path = "RUNTIME"]
mod module;
use module::{Context, Fields, Json, Service};
fn main() {
    let text = |text: &str| Json::String(text.into());
    let stop = Default::default();
    let context = Context::new("data".as_ref(), &stop);
    let fields = Fields::from([("card".into(), text("01")), ("destination".into(), text("d1")), ("side".into(), text("face-up"))]);
    let moved = implementation::Provider.invoke(&context, "move", &fields).unwrap();
    assert_eq!(moved, Json::Object(Fields::from([
        ("card".into(), text("01")),
        ("deck".into(), text("d1")),
        ("last".into(), Json::Option(None)),
        ("rest".into(), Json::List(vec![text("01"), text("010")])),
        ("side".into(), text("down")),
    ])));
    let mut unknown = fields.clone();
    unknown.insert("side".into(), text("up"));
    assert_eq!(implementation::Provider.invoke(&context, "move", &unknown), Err("invalid module field".into()));
    SHOW
}
"#;

const SHOW: &str = r#"
    let mut view = api::UI.views[0].1(exact_linux::desktop::views::Events);
    view.apply(&[("card".to_string(), "01".to_string())].into()).unwrap();
    let selected = view.dispatch("select", &Fields::from([("card".into(), text("02"))]));
    assert_eq!(selected, Ok(Json::Null));
    let mut undo = |strokes| view.dispatch("undo", &Fields::from([("strokes".into(), Json::Number(strokes))]));
    let Ok(Json::Object(undone)) = undo(1.0) else { panic!("undo answers with a record") };
    assert_eq!((undone.len(), &undone["deck"]), (5, &text("d1")));
    assert_eq!(undo(2.0), Err("one stroke".into()));
    assert_eq!(view.dispatch("top", &Fields::new()), Ok(Json::Option(None)));
"#;

#[test]
fn rust_refuses_swapped_ids_and_carries_ids_and_choices_as_strings() {
    use std::process::Command;

    let source = "enum Side = \"face-up\" | \"down\"
type Moved = { card: Id<Card>, deck: Id<Deck>, last: Id<Card>?, rest: Id<Card>[], side: Side }
module:
  async move(card: Id<Card>, destination: Id<Deck>, side: Side) -> Moved
";
    let panel = "  view card-panel:
    prop card: Id<Card>
    event picked(deck: Id<Deck>)
    command select(card: Id<Card>) once
    command undo(strokes: number) -> Moved once
    command top() -> option<Id<Card>> once
";
    let portable =
        crate::codegen::generate_rust_provider(&meter_schema(source), Target::Android).unwrap();
    let linux = crate::codegen::generate_linux(&meter_schema(&format!("{source}{panel}"))).unwrap();
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rust-runtime/module.rs");
    std::thread::scope(|scope| {
        for (api, view, show) in [(portable, "", ""), (linux, VIEW, SHOW)] {
            let runtime = runtime.to_str().unwrap();
            scope.spawn(move || {
                let app = App::new();
                app.file(
                    "api.rs",
                    &api.replace("exact_linux::", "crate::exact_linux::"),
                );
                app.file("exact_linux.rs", LINUX);
                let call = CALL.replace("RUNTIME", runtime).replace("SHOW", show);
                app.file("main.rs", &call);
                let compile = |provider: &str| {
                    app.file("implementation.rs", &format!("{provider}{view}"));
                    let output = Command::new("rustc")
                        .current_dir(&app.0)
                        .args(["--edition", "2021", "-D", "warnings", "main.rs"])
                        .output()
                        .unwrap();
                    let reason = String::from_utf8_lossy(&output.stderr).into_owned();
                    (output.status.success(), reason)
                };
                let (compiled, reason) = compile(MOVES);
                assert!(compiled, "{reason}");
                let run = Command::new(app.0.join("main")).output().unwrap();
                assert!(
                    run.status.success(),
                    "{}",
                    String::from_utf8_lossy(&run.stderr)
                );
                let swapped = "moved(args.destination, args.card, rest)";
                let (compiled, reason) =
                    compile(&MOVES.replace("moved(args.card, args.destination, rest)", swapped));
                let named = ["ExactId_Card", "ExactId_Deck"].map(|ty| reason.contains(ty));
                assert!(!compiled && named == [true; 2], "{reason}");
            });
        }
    });
}

#[test]
fn rust_compiles_prelude_choices_and_a_provider_without_arguments() {
    let source = "enum Option = \"some\" | \"none\"
enum From = \"here\" | \"there\"
type Fields = { choice: Option, from: From }
module:
  async choose(choice: Option, from: From) -> Option
  async describe(choice: Option) -> Fields
";
    let app = App::new();
    let api =
        crate::codegen::generate_rust_provider(&meter_schema(source), Target::Android).unwrap();
    app.file("api.rs", &api);
    app.file(
        "implementation.rs",
        "use super::api::*;
pub struct Provider;
impl Operations for Provider {
    fn choose(&mut self, _: &Context, args: ChooseArgs) -> Result<Option, String> { Ok(args.choice) }
    fn describe(&mut self, _: &Context, args: DescribeArgs) -> Result<Fields, String> {
        Ok(Fields { choice: args.choice, from: From::Here })
    }
}
",
    );
    let clock = meter_schema("module:\n  read now() -> number\n");
    let api = crate::codegen::generate_rust_provider(&clock, Target::Macos).unwrap();
    app.file("clock/api.rs", &api);
    app.file(
        "clock/mod.rs",
        "use crate::module; mod api; mod implementation;",
    );
    app.file(
        "clock/implementation.rs",
        "use super::api::*;
pub struct Provider;
impl Operations for Provider {
    fn now(&mut self, _: &Context, _: NowArgs) -> Result<f64, String> { Ok(0.) }
}
",
    );
    // Linux answers `present` outside the worker, whose adapter then has no operation.
    let picker = meter_schema("module:\n  present pick() -> bool\n");
    let api = crate::codegen::generate_linux(&picker).unwrap();
    app.file(
        "picker/api.rs",
        &api.replace("exact_linux::", "crate::exact_linux::"),
    );
    app.file("picker/mod.rs", "mod api; mod implementation;");
    app.file(
        "picker/implementation.rs",
        "use super::api::*;
pub struct Presenter;
impl Presentations for Presenter {
    fn pick(_: &str, _: PickArgs) -> Result<Editor<bool>, String> { Ok(Editor(true)) }
}
",
    );
    app.file("exact_linux.rs", LINUX);
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rust-runtime/module.rs");
    app.file(
        "main.rs",
        &format!("#![allow(dead_code)]\nmod api;\nmod implementation;\nmod clock;\nmod picker;\nmod exact_linux;\n#[path = {runtime:?}]\nmod module;\n"),
    );
    let output = std::process::Command::new("rustc")
        .current_dir(&app.0)
        .args(["--edition", "2021", "--crate-type", "lib"])
        .args(["-Dunused-variables", "--emit", "metadata", "main.rs"])
        .output()
        .unwrap();
    let reason = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{reason}");
}
