//! Build an app-specific Linux presenter from the installed SDK (LLP 1231.000 D29).
pub(super) use crate::ops::providers::uniform;
use crate::ops::providers::{quoted, sdk_identity, Sdk, Stage, UNIFORM_FLAGS};
use exact_linux_api as api;
use exact_module_schema::{codegen, local, Target};
use exact_plan::Plan;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Sources {
    camera: bool,
    clipboard: bool,
    /// The app copies HTML or an address, which takes the sanitizer.
    rich: bool,
    /// The app copies a picture, which takes the sanitizer too.
    image: bool,
    /// The app pastes a picture, which takes the sanitizer too.
    paste: bool,
    stage: Stage,
}

impl Sources {
    fn collect(root: &Path, plan: &Plan) -> Result<Self, String> {
        let mut out = Self {
            clipboard: exact_core_link::app_clipboard_writer(plan, &root.join("app.json"))?,
            ..Self::default()
        };
        // Planning works without the SDK. Link binds the installed source.
        let (release, standard) = local::linux_providers(root, plan, &[], |id| match id {
            local::NOTIFICATIONS => Some(exact_pkg_notifications::schema()),
            local::clipboard::PACKAGE_ID => Some(exact_pkg_clipboard::schema()),
            local::local_network::PACKAGE_ID => Some(exact_pkg_local_network::schema()),
            _ => None,
        })?;
        for schema in standard {
            if schema.package_id == local::app_icon::PACKAGE_ID {
                out.stage.app_icon(&schema, "exact_linux::providers")?;
                continue;
            }
            use local::clipboard::{READ_IMAGE, WRITE_HTML, WRITE_IMAGE, WRITE_PNG, WRITE_URL};
            let calls = |name| schema.operations.iter().any(|op| op.name == name);
            out.image |= calls(WRITE_IMAGE) || calls(WRITE_PNG);
            out.paste |= calls(READ_IMAGE);
            out.rich |= calls(WRITE_HTML) || calls(WRITE_URL) || out.image;
            let file = match schema.package_id.as_str() {
                local::NOTIFICATIONS => REMINDERS,
                local::local_network::PACKAGE_ID => NEARBY,
                _ => READER,
            };
            out.stage.files.insert(
                file.into(),
                serde_json::to_vec(&schema).map_err(|e| e.to_string())?,
            );
        }
        if !release.protocol_routes.is_empty() {
            return Err("Linux modules do not support protocol callbacks".into());
        }
        for (id, digest) in &release.implementations {
            if !id.starts_with("local/") {
                continue;
            }
            let schema = local::load(root, id, Target::Linux)?;
            let host = "exact_linux::providers";
            if out.stage.load(&schema, Target::Linux, digest, host)? {
                continue;
            }
            out.camera |= local::linux_access(&schema)? == local::LinuxAccess::Camera;
            let api = codegen::generate_linux(&schema)?;
            out.stage
                .add(root, &schema, Target::Linux, (PACKAGE, api))?;
        }
        if release.implementations.is_empty() && !out.clipboard && !uniform(root)? {
            return Err("no Linux packages selected".into());
        }
        out.stage.files.insert(
            "src/release.json".into(),
            serde_json::to_vec(&release).map_err(|e| e.to_string())?,
        );
        Ok(out)
    }

    fn verified(root: &Path, plan: &Plan, app: &api::App) -> Result<(Self, [u8; 32]), String> {
        let sources = Self::collect(root, plan)?;
        let input = sources.identity();
        if api::providers::input(app) != Some(input) {
            return Err("Linux provider inputs changed during the build".into());
        }
        Ok((sources, input))
    }

    fn bind_standard(&mut self, host: &Path) -> Result<(), String> {
        for (file, id, source) in [
            (
                REMINDERS,
                local::NOTIFICATIONS,
                "src/providers/notifications.rs",
            ),
            (
                READER,
                local::clipboard::PACKAGE_ID,
                "src/desktop/clipboard_read.rs",
            ),
            (
                NEARBY,
                local::local_network::PACKAGE_ID,
                "src/providers/nearby.rs",
            ),
        ] {
            if self.stage.files.contains_key(file) {
                let rich = (self.rich && file == READER).then_some(RICH);
                let image = (self.image && file == READER).then_some(IMAGE);
                let paste = (self.paste && file == READER).then_some(PASTE);
                let sources = [Some(source), rich, image, paste].into_iter().flatten();
                self.bind(id, sources.map(|source| host.join(source)))?;
            }
        }
        Ok(())
    }

    fn bind(&mut self, id: &str, paths: impl Iterator<Item = PathBuf>) -> Result<(), String> {
        let mut bytes = Vec::new();
        for path in paths {
            let source = fs::read(&path);
            bytes.extend(source.map_err(|e| format!("Linux SDK {}: {e}", path.display()))?);
        }
        let file = self
            .stage
            .files
            .get_mut("src/release.json")
            .ok_or("Missing Linux release")?;
        let mut release: local::Release =
            serde_json::from_slice(file).map_err(|e| e.to_string())?;
        let digest = release
            .implementations
            .get_mut(id)
            .ok_or_else(|| format!("Missing Linux provider for {id}"))?;
        *digest = exact_module_schema::digest::sha256_hex(&bytes);
        *file = serde_json::to_vec(&release).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn identity(&self) -> [u8; 32] {
        self.stage.identity(&api::Provider::Providers.protocol())
    }

    fn main(&mut self, data: &[u8]) {
        let mut main = String::new();
        let mut packages = String::new();
        let mut views = String::new();
        let reminders = self.stage.files.contains_key(REMINDERS);
        // The release lists its packages by name, and `@exact/` comes before `local/`.
        self.stage.link_icon(&mut main, &mut packages);
        if self.stage.files.contains_key(READER) {
            packages.push_str(
                "exact_linux::providers::Package::clipboard_reader(include_bytes!(\"clipboard.json\"))?,\n",
            );
        }
        if self.stage.files.contains_key(NEARBY) {
            packages.push_str(
                "exact_linux::providers::Package::nearby_services(include_bytes!(\"nearby.json\"))?,\n",
            );
        }
        if reminders {
            packages.push_str("reminders,");
        }
        for name in &self.stage.packages {
            main.push_str(&format!("mod {name};\n"));
            if self.stage.files.contains_key(&format!("src/{name}/api.rs")) {
                views.push_str(&format!("{name}::api::UI,"));
            }
            packages.push_str(&format!("{name}::package()?,\n"));
        }
        let digest: [u8; 32] = Sha256::digest(data).into();
        let run = format!(
            r#"exact_linux::desktop::run_providers(
        {digest:?},
        include_bytes!("release.json"),
        vec![{packages}],
        &[{views}],
    )"#
        );
        let run = if reminders {
            format!(
                r#"exact_linux::providers::Package::with_reminders(include_bytes!("reminders.json"), |reminders| {run})"#
            )
        } else {
            run
        };
        main.push_str(&format!(
            "fn main() -> Result<(), String> {{\n    {run}\n}}\n"
        ));
        self.stage
            .files
            .insert("src/main.rs".into(), main.into_bytes());
    }
}

const REMINDERS: &str = "src/reminders.json";
const READER: &str = "src/clipboard.json";
const NEARBY: &str = "src/nearby.json";
const RICH: &str = "src/desktop/clipboard_read/rich.rs";
const IMAGE: &str = "src/desktop/clipboard_read/image.rs";
const PASTE: &str = "src/desktop/clipboard_read/paste.rs";

const PACKAGE: &str = r#"
pub mod api;
mod implementation;
use exact_linux::providers::Package;
pub fn package()->Result<Package,String>{
    Package::linked(include_bytes!("schema.json"),||Box::new(api::Provider::default()))
}
"#;

pub(super) fn describe(
    map: &contract::SourceMap,
    plan: &Plan,
    dev: bool,
    release: bool,
    package: Option<&str>,
) -> Result<api::App, api::Refusals> {
    let root = map.compiled_app_root();
    if let Some(name) = package {
        if root.join("rust").exists() {
            return Err("A Linux app with native modules or the clipboard answers its Rust queries while it runs. Use live queries in the folders logic and data in place of rust/answers.json.".into());
        }
        exact_engine_carrier::live::resource_queries(root, name, plan, false)?;
    }
    if root.join("app.ibc").exists() {
        return Err("Use app.ts without app.ibc in a Linux app with native modules.".into());
    }
    let sources = Sources::collect(root, plan)?;
    let script = root.join("app.ts").exists();
    if script {
        let omit = if sources.camera {
            "a module that uses the camera"
        } else if !contract::kept_secret_names(root).is_empty() {
            "kept secrets"
        } else {
            ""
        };
        if !omit.is_empty() {
            return Err(
                format!("To call native modules beside app.ts on Linux, omit {omit}.").into(),
            );
        }
    }
    let linked = api::providers::Linked {
        input: sources.identity(),
        queries: package.map(|name| api::live::Receipt::new(name, None)),
        collection: None,
        module: script
            .then(|| super::compile_script(super::calls::compile, map, plan, &[], release))
            .transpose()?,
    };
    linked.describe(root, plan, dev)
}

pub(super) fn check_settings(plan: &Plan, drawing: bool) -> Result<(), String> {
    if drawing {
        return Err(
            "To use scheduleLocal, cancelLocal or setAppBadge on Linux, omit host.linux.drawing from app.json."
                .into(),
        );
    }
    if api::services::sends(plan) {
        return Err("To use scheduleLocal, cancelLocal or setAppBadge on Linux, remove startActivity, updateActivity and endActivity.".into());
    }
    Ok(())
}

/// An app with reminders, or with a collection whose window uses the clipboard.
pub(super) fn window(
    map: &contract::SourceMap,
    plan: &Plan,
    dev: bool,
    release: bool,
    collection: Option<Vec<u8>>,
) -> Result<api::App, api::Refusals> {
    let root = map.compiled_app_root();
    let script = root.join("app.ts").exists();
    let services = api::providers::WindowServices::select(
        api::providers::reminders(plan),
        collection.is_some(),
        script,
    );
    let uses = services.uses;
    if root.join("app.ibc").exists()
        || exact_static_web::rust_snapshot::package(root)
            .map_err(|e| e.detail)?
            .is_some()
    {
        return Err(format!("To use {uses} on Linux, omit app.ibc and rust.module.package. Use app.ts for application calls.").into());
    }
    if !contract::kept_secret_names(root).is_empty() {
        return Err(format!("To use {uses} on Linux, omit kept secrets.").into());
    }
    services.check(plan, false)?;
    let linked = api::providers::Linked {
        input: Sources::collect(root, plan)?.identity(),
        collection,
        queries: None,
        module: script
            .then(|| super::compile_script(super::calls::compile, map, plan, &[], release))
            .transpose()?,
    };
    if let Some(envelope) = linked.envelope()? {
        if envelope.plan() != plan {
            return Err("The Linux collection changed during the build.".into());
        }
    }
    linked.describe(root, plan, dev)
}

/// What an account's window links beside the sign-in.
pub(super) fn input(root: &Path, plan: &Plan) -> Result<[u8; 32], String> {
    Ok(Sources::collect(root, plan)?.identity())
}

const MANIFEST: &str = r#"
[workspace]
resolver = "2"

[package]
name = "exact-linux-provider"
version = "0.1.0"
edition = "2021"
publish = false

[dependencies]
exact-linux = { path = HOSTPATH, features = ["providers", "TRANSPORT"] }

[profile.dev]
debug = 0
panic = "unwind"
incremental = false

[profile.release]
opt-level = 2
panic = "unwind"
strip = true
"#;

#[test]
fn seeded_linux_reminder_binds_the_installed_sdk_source() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("app.json"),r#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#).unwrap();
    fs::write(
        root.join("app.contract"),
        r#"use cancelLocal from "@exact/notifications"
component Notes:
  action clear:
    cancelLocal(id="one")
  view:
    button "Dismiss" press=clear
"#,
    )
    .unwrap();
    let (app, plan, _) = super::compile(root, false, None).unwrap();
    let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
    let source = "src/providers/notifications.rs";
    binds_installed_source(&mut sources, root, local::NOTIFICATIONS, source);
}

/// The release holds the digest of the source that the app links, so another SDK changes it.
#[cfg(test)]
fn binds_installed_source(sources: &mut Sources, root: &Path, id: &str, source: &str) {
    let host = root.join("linux-sdk/host/linux");
    let source = host.join(source);
    let missing = sources.bind_standard(&host).unwrap_err();
    assert!(missing.contains(source.to_str().unwrap()), "{missing}");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    for body in ["original", "replacement"] {
        fs::write(&source, body).unwrap();
        sources.bind_standard(&host).unwrap();
        let release: local::Release =
            serde_json::from_slice(&sources.stage.files["src/release.json"]).unwrap();
        let digest = exact_module_schema::digest::sha256_hex(body.as_bytes());
        assert_eq!(release.implementations[id], digest);
    }
}

#[test]
fn an_app_links_only_the_clipboard_calls_that_it_uses() {
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/clipboard/tests");
    let source = |app| fs::read_to_string(fixtures.join(app).join("app.contract")).unwrap();
    let writer = r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one")
  view:
    button "Copy" press=copy
"#;
    for (source, reads, rich, image, paste) in [
        (source("paste"), true, false, false, false),
        (source("paste-picture"), true, false, false, true),
        (source("copy"), true, true, false, false),
        (source("image"), true, true, true, false),
        (writer.to_owned(), false, false, false, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::copy(fixtures.join("paste/app.json"), root.join("app.json")).unwrap();
        fs::write(root.join("app.contract"), source).unwrap();
        fs::create_dir(root.join("assets")).unwrap();
        fs::copy(
            fixtures.join("image/assets/badge.png"),
            root.join("assets/badge.png"),
        )
        .unwrap();
        let (app, plan, _) = super::compile(root, false, None).unwrap();
        let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
        assert_eq!(sources.clipboard, !image && !paste);
        assert_eq!(
            (sources.rich, sources.image, sources.paste),
            (rich, image, paste)
        );
        assert_eq!(app.images.photos.get("assets/badge.png").is_some(), image);
        assert_eq!(sources.stage.files.contains_key(READER), reads);
        sources.main(b"");
        let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
        assert_eq!(main.contains("Package::clipboard_reader"), reads, "{main}");
        if reads {
            let source = "src/desktop/clipboard_read.rs";
            assert!(Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../host/linux")
                .join(source)
                .exists());
            let host = root.join("linux-sdk/host/linux");
            let parts = [(rich, RICH), (image, IMAGE), (paste, PASTE)];
            let parts = parts.map(|(linked, part)| linked.then(|| host.join(part)));
            for part in parts.iter().flatten() {
                fs::create_dir_all(part.parent().unwrap()).unwrap();
                fs::write(part, "").unwrap();
            }
            binds_installed_source(&mut sources, root, local::clipboard::PACKAGE_ID, source);
            for part in parts.iter().flatten() {
                fs::remove_file(part).unwrap();
                let missing = sources.bind_standard(&host).unwrap_err();
                assert!(missing.contains(part.to_str().unwrap()), "{missing}");
                fs::write(part, "").unwrap();
            }
        }
    }
}

#[test]
fn an_app_that_copies_png_bytes_links_the_picture_writer_and_packs_no_picture() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/clipboard/tests/picture");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in ["app.json", "app.contract", "app.ts"] {
        fs::copy(fixture.join(file), root.join(file)).unwrap();
    }
    fs::create_dir(root.join("assets")).unwrap();
    let badge = fixture.join("../image/assets/badge.png");
    fs::copy(badge, root.join("assets/badge.png")).unwrap();
    let (app, plan, _) = super::compile(root, false, None).unwrap();
    super::tests::open(&app, &plan, root).unwrap();
    let (sources, _) = Sources::verified(root, &plan, &app).unwrap();
    assert!(sources.rich && sources.image && !sources.paste);
    assert!(app.images.photos.get("assets/badge.png").is_none());
}

#[test]
fn an_app_with_modules_or_the_clipboard_links_the_commands_that_it_uses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
    let write = |file: &str, text: &str| fs::write(root.join(file), text).unwrap();
    write("modules/meter/linux/lib.rs", "// boundary double");
    let module = "module:\n  async read(name: string) -> string\n";
    write("modules/meter/module.contract", module);
    write(
        "app.json",
        r#"{"app":{"id":"dev.example.reader","name":"Reader"},"packages":["local/meter"],"grants":["clipboard.write"]}"#,
    );
    let build = |head: &str, state: &str, button: &str| {
        let source = format!(
            "{head}component Reader:\n{state}  view:\n    column:\n      button \"Go\" {button}\n"
        );
        write("app.contract", &source);
        let (mut app, plan, _) = super::compile(root, false, None)?;
        super::tests::open(&app, &plan, root).unwrap();
        let (features, lock) = services(&app, &plan, false);
        let Some(api::Payload::Providers(data)) = &mut app.payload else {
            panic!("the app links its providers")
        };
        data.queries = Some(api::live::Receipt::new("reader-logic", None));
        for (grants, needs, prefix) in [
            ("", "", ""),
            ("secret.keep token", r#"", "query-secrets"#, "secrets-"),
            ("fs.read app:/data", r#"", "query-files"#, "files-"),
            (
                "secret.keep token\nfs.write app:/data",
                r#"", "query-secrets", "query-files"#,
                "files-secrets-",
            ),
        ] {
            api::live::pin(&mut app, None, grants.into());
            let beside = (
                format!(r#"{features}", "queries{needs}"#),
                format!("{prefix}queries-{lock}"),
            );
            assert_eq!(services(&app, &plan, false), beside);
            let packages = super::debian_dependencies(&app, &plan, false);
            let keeps = grants.contains("secret.keep");
            assert_eq!(packages.contains("libsecret-1-0"), keeps, "{grants}");
        }
        Ok::<_, String>((features, lock))
    };
    let copy = "  state words = \"\"\n  action go:\n    copyText(words)\n";
    let call =
        "  mutation reading as shape string\n  action go:\n    send reading = read(name=\"a\")\n";
    let meter = "use read from \"local/meter\"\n";
    let page = "type Page = { platform: string }\n";
    let get = "source text() -> string:\n  url \"http://127.0.0.1:1/text\"\n";
    let post = "source text(q: string) -> string:\n  url \"http://127.0.0.1:1/text\"\n  method \"POST\"\n  body json\n";
    for (head, state, transport, lock) in [
        ("", "", "desktop", "Provider.lock"),
        (
            get,
            "  resource read = text() as shape string\n",
            "reads",
            "reads.lock",
        ),
        (
            post,
            "  mutation sent as shape string\n  action post:\n    send sent = text(\"a\")\n",
            "sends",
            "sends.lock",
        ),
    ] {
        for (head, action) in [(head.to_owned(), copy), (format!("{meter}{head}"), call)] {
            let state = format!("{state}{action}");
            let plain = (transport.to_owned(), lock.to_owned());
            assert_eq!(build(&head, &state, "press=go").unwrap(), plain);
            let commands = (
                format!(r#"{transport}", "commands"#),
                format!("commands-{lock}"),
            );
            for button in ["pointerdown=go", "press=go aria-keyshortcuts=\"Control+G\""] {
                assert_eq!(build(&head, &state, button).unwrap(), commands, "{button}");
            }
            let opens = format!("{state}    openURL(\"https://help.example/\")\n");
            let links = (
                format!(r#"{transport}", "commands", "web-links"#),
                format!("commands-{lock}"),
            );
            assert_eq!(build(&head, &opens, "press=go").unwrap(), links);
            for fact in ["exactPage", "exactViewport"] {
                let state = format!("  resource page = {fact}() as shape Page\n{state}");
                let page = page.replace(
                    "platform: string",
                    match fact {
                        "exactPage" => "platform: string",
                        _ => "width: number",
                    },
                );
                let linked = build(&format!("{page}{head}"), &state, "press=go");
                assert_eq!(linked.unwrap(), commands, "{fact}");
            }
        }
    }
    let routes = "routes nav:\n  home \"/\"\n";
    let open = format!("{copy}    openWindow(path(\"home\"))\n");
    let refused = build(routes, &open, "pointerdown=go").unwrap_err();
    assert!(refused.contains("pointer"), "{refused}");
}

#[test]
fn a_window_with_app_ts_or_a_device_collection_links_the_clipboard() {
    use api::providers::WindowServices;
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/clipboard/tests");
    let scripts = exact_js_ts_build::Tools::resolve().is_ok();
    for (name, script, lock) in [
        ("copy", true, None),
        ("notes", false, Some("commands-origin-Provider.lock")),
        ("notes", true, Some("script-origin-Provider.lock")),
    ] {
        if script && !scripts {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |file: &str, text: &str| fs::write(root.join(file), text).unwrap();
        let read = |file| fs::read_to_string(fixtures.join(name).join(file)).unwrap();
        write("app.json", &read("app.json"));
        let mut source = read("app.contract");
        if script {
            write(
                "app.ts",
                r#"import { writeHtml } from "@exact/clipboard";
export const share = (s: string): Promise<string> => writeHtml({ html: `<b>${s}</b>`, text: s });"#,
            );
            source = source.replace(
                "  action address:",
                "  action shared:\n    send copied = share(\"Tea\")\n  action address:",
            );
            source = source.replace(
                "      button \"Copy a link\"",
                "      button \"Share\" press=shared\n      button \"Copy a link\"",
            );
        }
        let build = |source: &str| {
            write("app.contract", source);
            super::compile(root, false, None)
        };
        let (app, plan, _) = build(&source).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::Providers);
        super::tests::open(&app, &plan, root).unwrap();
        let services = WindowServices::for_app(&app, &plan);
        assert_eq!(services.map(|row| row.lock), lock);
        fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
        write("modules/meter/linux/lib.rs", "// boundary double");
        let module = "module:\n  async read(name: string) -> string\n";
        write("modules/meter/module.contract", module);
        let packages = read("app.json").replace("[\"@", "[\"local/meter\", \"@");
        write("app.json", &packages);
        let refused = |omit: &str, declared: &str, first: &str, shown: &str| {
            let source = source
                .replacen("component ", &format!("{declared}component "), 1)
                .replacen("  mutation copied", &format!("{first}  mutation copied"), 1)
                .replacen("      button", &format!("{shown}      button"), 1);
            let reason = build(&source).err().expect(omit);
            let uses = match lock {
                Some(_) => "the clipboard in an app with a collection",
                None => "app.ts beside the clipboard or native modules",
            };
            assert_eq!(reason, format!("To use {uses} on Linux, omit {omit}."));
        };
        let network = "network requests and remote images";
        let source = "source fetch() -> number:\n  url \"https://example.org/count\"\n";
        let resource = "  resource count = fetch() as shape number\n";
        refused(network, source, resource, "");
        let picture = "      image \"https://example.org/a.png\" alt=\"\" width=20 height=20\n";
        refused(network, "", "", picture);
        if lock.is_some() {
            let page = "  resource page = exactPage() as shape Page\n";
            refused("exactPage", "type Page = { hasFocus: bool }\n", page, "");
            let routes = "routes nav:\n  home \"/\"\n";
            let open = "  action another:\n    openWindow(path(\"home\"))\n";
            let button = "      button \"Open\" press=another\n";
            refused("openWindow", routes, open, button);
            let read = "  mutation reading as shape string\n  action measure:\n    send reading = read(name=\"a\")\n";
            let button = "      button \"Read\" press=measure\n";
            let module = "use read from \"local/meter\"\n";
            refused("other native modules and views", module, read, button);
        }
    }
}

#[test]
fn app_ts_beside_the_clipboard_keeps_the_controls_with_commands() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |file: &str, text: &str| fs::write(root.join(file), text).unwrap();
    let manifest =
        r#"{"app":{"id":"dev.example.form","name":"Form"},"grants":["clipboard.write"]}"#;
    write("app.json", manifest);
    write("app.ts", "export const trimmed = (s: string) => s.trim();");
    let page = "  resource page = exactPage() as shape Page\n";
    let clear = "  action clear:\n    removeAllRanges()\n";
    for (facts, control) in [
        (
            "",
            "select bind=words aria-label=\"Tea\":\n        option \"Green\" value=\"green\"",
        ),
        (
            "",
            "input type=\"checkbox\" checked=on change=flip aria-label=\"Milk\"",
        ),
        ("", "button \"Copy\" title=\"Copy the tea\" press=copy"),
        ("", "text words pointerdown=copy"),
        (clear, "button \"Clear\" press=clear"),
        (page, "text (page.hasFocus ? \"In front\" : \"Behind\")"),
    ] {
        let source = format!(
            r#"type Page = {{ hasFocus: bool }}
component Form:
{facts}  state words = "green"
  state on = false
  resource tidy = trimmed(words) as shape string else empty()
  action flip(v: bool):
    on = v
  action copy:
    copyText(tidy)
  view:
    column:
      {control}
      button "Copy the tea" press=copy
"#
        );
        write("app.contract", &source);
        let (app, plan, _) = super::compile(root, false, None).unwrap();
        assert!(api::module_commands(&app, &plan), "{control}");
        super::tests::open(&app, &plan, root).unwrap();
        // The script feature compiles the commands.
        let linked = (
            r#"desktop", "script"#.to_owned(),
            "script-Provider.lock".to_owned(),
        );
        assert_eq!(services(&app, &plan, true), linked);
    }
}

#[test]
fn an_account_links_the_clipboard_beside_its_sign_in() {
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release");
    let scripts = exact_js_ts_build::Tools::resolve().is_ok();
    for (script, features, lock) in [
        (
            false,
            r#"reads", "commands", "account"#,
            "commands-account-Provider.lock",
        ),
        (
            true,
            r#"reads", "commands", "script", "account"#,
            "script-account-Provider.lock",
        ),
    ] {
        if script && !scripts {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |file: &str, text: &str| fs::write(root.join(file), text).unwrap();
        let read = |file| fs::read_to_string(notes.join(file)).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_str(&read("app.json")).unwrap();
        manifest["packages"] = serde_json::json!(["@exact/clipboard"]);
        manifest["grants"] = serde_json::json!(["clipboard.read", "clipboard.write"]);
        write("app.json", &manifest.to_string());
        let mut actions = "  mutation pasted as shape ClipboardText\n  action copy:\n    copyText(draft)\n    send pasted = readText()\n".to_owned();
        if script {
            write("app.ts", "export const trimmed = (s: string) => s.trim();");
            actions.insert_str(
                0,
                "  resource tidy = trimmed(draft) as shape string else empty()\n",
            );
        }
        let source = read("app.contract")
            .replacen("  action add:", &format!("{actions}  action add:"), 1)
            .replacen(
                "button \"Add note\"",
                "button \"Copy\" press=copy\n          button \"Add note\"",
                1,
            );
        let source = format!("use readText, ClipboardText from \"@exact/clipboard\"\n{source}");
        let build = |source: &str| {
            write("app.contract", source);
            super::compile(root, false, None)
        };
        let (app, plan, _) = build(&source).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::Providers);
        super::tests::open(&app, &plan, root).unwrap();
        assert_eq!(
            services(&app, &plan, false),
            (features.to_owned(), lock.to_owned())
        );
        let dependencies = super::debian_dependencies(&app, &plan, false);
        assert!(dependencies.contains("libsecret-1-0"), "{dependencies}");

        let picture = source
            .replace("readText", "readImage")
            .replace("ClipboardText", "ClipboardImage");
        let reason = build(&picture).err().unwrap();
        assert_eq!(
            reason,
            "To use the clipboard in an app with an account on Linux, omit readImage."
        );

        fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
        write("modules/meter/linux/lib.rs", "// boundary double");
        let module = "module:\n  async read(name: string) -> string\n";
        write("modules/meter/module.contract", module);
        manifest["packages"] = serde_json::json!(["@exact/clipboard", "local/meter"]);
        write("app.json", &manifest.to_string());
        let source = source
            .replacen("component ", "use read from \"local/meter\"\ncomponent ", 1)
            .replacen("  action copy:", "  mutation reading as shape string\n  action copy:\n    send reading = read(name=\"a\")", 1);
        let reason = build(&source).err().unwrap();
        assert_eq!(reason, "To use the clipboard in an app with an account on Linux, omit other native modules and views.");
    }
}

#[test]
fn seeded_an_app_draws_beside_its_modules() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest = r#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["@exact/clipboard"],"grants":["clipboard.write"],"surfaces":{"meter":"meter::Meter"}}"#;
    fs::write(root.join("app.json"), manifest).unwrap();
    let entry = root.join("app.contract");
    let source = r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one")
  view:
    column:
      canvas surface=meter width=100 height=40
      button "Copy" press=copy
"#;
    fs::write(&entry, source).unwrap();
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&entry, "linux")
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, map) = compiled else {
        panic!("the app has no collection");
    };
    let app = describe(&map, &plan, false, false, None).unwrap();
    assert!(app.surfaces.unwrap().names.contains("meter"));
}

#[test]
fn seeded_an_app_draws_beside_its_collection() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest =
        r#"{"app":{"id":"org.example.meter","name":"Meter"},"surfaces":{"meter":"meter::Meter"}}"#;
    fs::write(root.join("app.json"), manifest).unwrap();
    let source = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  view:
    column:
      canvas surface=meter width=100 height=40
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.id height=48
"#;
    fs::write(root.join("app.contract"), source).unwrap();
    let (app, _, extras) = super::compile(root, false, None).unwrap();
    assert!(app.surfaces.unwrap().names.contains("meter"));
    assert!(extras.surfaces.is_some(), "the build writes no library");
}

#[test]
fn an_app_links_the_search_for_nearby_services() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/local-network/tests");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in ["app.json", "app.contract"] {
        fs::copy(fixture.join("speakers").join(file), root.join(file)).unwrap();
    }
    let (app, plan, _) = super::compile(root, false, None).unwrap();
    let recommended = super::recommends(&app.images, &plan);
    assert_eq!(recommended, "Recommends: avahi-daemon\n");
    let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
    sources.main(b"");
    let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
    assert!(main.contains("Package::nearby_services(include_bytes!(\"nearby.json\"))"));
    assert!(sources.stage.files.contains_key(NEARBY));
    let source = "src/providers/nearby.rs";
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/linux");
    assert!(sdk.join(source).exists());
    let id = local::local_network::PACKAGE_ID;
    binds_installed_source(&mut sources, root, id, source);
}

pub(super) fn camera(root: &Path, plan: &Plan, app: &api::App) -> Result<bool, String> {
    let (sources, _) = Sources::verified(root, plan, app)?;
    Ok(sources.camera)
}

/// The features of the presenter's services, and the lockfile that fits them.
fn services(app: &api::App, plan: &Plan, script: bool) -> (String, String) {
    use api::providers::Transport;
    let (extra, lock) = match api::providers::transport(app, plan) {
        Transport::Offline => ("desktop", "Provider.lock"),
        Transport::Reads => ("reads", "reads.lock"),
        Transport::Sends => ("sends", "sends.lock"),
    };
    let mut features = extra.to_owned();
    let mut lock = lock.to_owned();
    if let Some(row) = api::providers::WindowServices::for_app(app, plan) {
        for name in row.features {
            features.push_str(&format!(r#"", "{name}"#));
        }
        return (features, row.lock.to_owned());
    }
    if script {
        // app.ts takes no HTTP source beside a package, so its lockfile needs no transport.
        features.push_str(r#"", "script"#);
        if api::opens_browser(plan) {
            features.push_str(r#"", "web-links"#);
        }
        return (features, "script-Provider.lock".into());
    }
    if api::module_commands(app, plan) {
        features.push_str(r#"", "commands"#);
        lock = format!("commands-{lock}");
        if api::opens_browser(plan) {
            features.push_str(r#"", "web-links"#);
        }
    }
    if api::live::receipt(app).is_some() {
        features.push_str(r#"", "queries"#);
        lock = format!("queries-{lock}");
        for (name, keeps) in [
            ("secrets", api::live::keeps_secrets(app)),
            ("files", api::live::keeps_files(app)),
        ] {
            if keeps {
                features.push_str(&format!(r#"", "query-{name}"#));
                lock = format!("{name}-{lock}");
            }
        }
    }
    (features, lock)
}

pub(super) fn link(
    root: &Path,
    app: &api::App,
    plan: &Plan,
    release: bool,
    output: &Path,
) -> Result<(), String> {
    let (mut sources, input) = Sources::verified(root, plan, app)?;
    if !sources.stage.libraries.is_empty() {
        let cache = root.join("target/exact-linux/modules/rust");
        for library in &sources.stage.libraries {
            library.build(root, &cache, exact_toolchain_api::TARGET, output)?;
        }
        // Cargo read the app's own files.
        Sources::verified(root, plan, app)?;
    }
    let sdk = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("linux-sdk");
    let io = |e: std::io::Error| format!("Linux module SDK {}: {e}", sdk.display());
    let host = sdk.join("host/linux");
    sources.bind_standard(&host)?;
    let (collection, script) = match &app.payload {
        Some(api::Payload::Providers(data)) => (data.collection.is_some(), data.module.is_some()),
        // `services` reads whether an account has app.ts.
        _ => (true, false),
    };
    let (mut features, mut lock) = services(app, plan, script);
    if sources.stage.files.contains_key(READER) {
        features.push_str(r#"", "clipboard-read"#);
    }
    if sources.rich {
        features.push_str(r#"", "clipboard-rich"#);
    }
    if sources.image {
        features.push_str(r#"", "clipboard-image"#);
    }
    if sources.paste {
        features.push_str(r#"", "clipboard-paste"#);
    }
    if sources.stage.files.contains_key(NEARBY) {
        features.push_str(r#"", "nearby"#);
    }
    let menus = collection && api::menus(plan);
    if api::context_menus(plan) || menus {
        features.push_str(r#"", "context-menus"#);
    }
    if api::status_item(plan) {
        features.push_str(r#"", "tray"#);
    }
    if app.surfaces.is_some() {
        features.push_str(r#"", "surfaces"#);
    }
    if !app.streams.is_empty() {
        features.push_str(r#"", "event-streams"#);
    }
    let turns = exact_core_plan::plan_reads_orientation(plan);
    // The sanitizer is in the package that the writer of `copyText` links, so one lockfile fits both.
    for (name, feature, package) in [
        ("camera", sources.camera, sources.camera),
        (
            "clipboard",
            sources.clipboard,
            sources.clipboard || sources.rich || sources.paste,
        ),
        // It links a client of the X server.
        ("orientation", turns, turns),
    ] {
        if feature {
            features.push_str(&format!(r#"", "{name}"#));
        }
        if package {
            lock = format!("{name}-{lock}");
        }
    }
    let uniform = uniform(root)?;
    if uniform {
        features.push_str(r#"", "uniform"#);
        lock = format!("uniform-{lock}");
    }
    let manifest = MANIFEST
        .replace("TRANSPORT", &features)
        .replace("HOSTPATH", &quoted(&host)?);
    let lock = fs::read(sdk.join(&lock)).map_err(|e| format!("Linux SDK {lock}: {e}"))?;
    let toolchain = fs::read(sdk.join("rust-toolchain.toml")).map_err(io)?;
    let version = sdk_identity(&sdk).map_err(io)?;
    let mut hash = Sha256::new();
    for part in [
        &input[..],
        &lock,
        &toolchain,
        &version,
        features.as_bytes(),
        MANIFEST.as_bytes(),
        &[release as u8, !plan.views.is_empty() as u8],
    ] {
        hash.update(Sha256::digest(part));
    }
    let mut bound = app.clone();
    api::providers::bind(&mut bound, hash.finalize().into());
    let data = api::encode(&bound, plan)?;
    sources.main(&data);
    let shaders = sdk.join("uniform/checks/tests/vulkan.sha256");
    let shaders = uniform.then(|| fs::read_to_string(shaders)).transpose();
    let shaders = shaders.map_err(io)?;
    let sdk = Sdk {
        host: "Linux",
        root: &sdk,
        lock: &lock,
        manifest: &manifest,
        builds: &root.join("target/exact-linux/modules/v1"),
        key: version,
    };
    let built = ("exact-linux-provider", &*output.join("app"));
    sdk.build(
        &sources.stage,
        "cargo".as_ref(),
        release,
        built,
        |cargo, _, _| {
            cargo.arg("--locked");
            if let Some(digest) = shaders {
                cargo.env("RUSTFLAGS", format!("{UNIFORM_FLAGS} --cfg exact_native"));
                cargo.env("EXACT_VULKAN_MANIFEST_SHA256", digest.trim());
            } else if !plan.views.is_empty() {
                cargo.env("RUSTFLAGS", "--cfg exact_native");
            }
            Ok(())
        },
    )?;
    fs::write(output.join("app.exact"), data).map_err(|e| format!("app.exact: {e}"))
}

#[test]
fn app_icon_uses_the_desktop_provider() {
    let root = contract::root::sdk_root().join("modules/packages/app-icon/tests/settings");
    let (app, plan, _) = super::compile(&root, false, None).unwrap();
    let (mut sources, _) = Sources::verified(&root, &plan, &app).unwrap();
    sources.main(b"");
    let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
    assert!(main.contains("fixed_icon::package("));
}
