use super::*;
use exact_module_schema::local::{linux_providers, Release};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::{path::Path, time::Duration, time::Instant};

/// Copies its words and the route that it opened at.
const NOTE: &str = r#"font "Square" = "assets/Square.ttf"
routes nav:
  home "/"
  note "/notes/:id"
component App:
  derive words = "Two teas"
  action copy:
    copyText(`${top(nav).name}: ${words}`)
  view:
    column:
      text words
      text "HOME" font-family="Square, monospace"
      button "Copy" press=copy
"#;

/// The application in `root`, as the build of a program that embeds it packs it.
fn pack(root: &Path, source: &str) -> (Vec<u8>, Release) {
    write(root, source);
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let linked = api::providers::Linked::default();
    describe(root, &plan, linked)
}

fn write(root: &Path, source: &str) {
    let manifest =
        r#"{"app":{"id":"org.example.note","name":"Note"},"grants":["clipboard.write"]}"#;
    let font = include_bytes!("../../../../layout/corpus/data/flow-square.ttf");
    std::fs::create_dir(root.join("assets")).unwrap();
    std::fs::write(root.join("assets/Square.ttf"), font).unwrap();
    std::fs::write(root.join("app.json"), manifest).unwrap();
    std::fs::write(root.join("app.contract"), source).unwrap();
}

fn describe(
    root: &Path,
    plan: &exact_plan::Plan,
    linked: api::providers::Linked,
) -> (Vec<u8>, Release) {
    let (release, _) = linux_providers(root, plan, b"", |_| None).unwrap();
    let app = linked.describe(root, plan, false).unwrap();
    (api::encode(&app, plan).unwrap(), release)
}

fn embedded<'a>(bundle: &'a [u8], release: &'a [u8], folder: &'a Path) -> Embedded<'a> {
    Embedded {
        bundle,
        identity: Sha256::digest(bundle).into(),
        release,
        packages: vec![],
        factories: &[],
        entry: LaunchUrl::default(),
        folder,
        size: Some((700, 420)),
    }
}

#[test]
fn seeded_an_embedded_app_passes_the_checks_of_a_packaged_one() {
    let root = tempfile::tempdir().unwrap();
    let (bundle, release) = pack(root.path(), NOTE);
    let good = serde_json::to_vec(&release).unwrap();
    let refused = |release: &[u8], change: &dyn Fn(&mut Embedded)| {
        let mut app = embedded(&bundle, release, root.path());
        change(&mut app);
        present_providers(app).unwrap_err()
    };
    let same = |_: &mut Embedded| {};
    assert_eq!(
        refused(&good, &|app| app.identity[0] ^= 1),
        "Linux executable and application come from different builds"
    );
    let mut other = release.clone();
    other.surface.artifact_id = "org.example.other".into();
    assert_eq!(
        refused(&serde_json::to_vec(&other).unwrap(), &same),
        "Linux module application identity changed"
    );
    let mut other = release;
    other
        .implementations
        .insert("local/meter".into(), "0".repeat(64));
    assert_eq!(
        refused(&serde_json::to_vec(&other).unwrap(), &same),
        "Linux module registry and release disagree"
    );
    for path in ["/missing", "", "//notes/2", "https://example.org/notes/2"] {
        assert_eq!(
            refused(&good, &|app| app.entry = LaunchUrl::at(path)),
            "Use a path and query declared by this application."
        );
    }
    for size in [(700, 0), (5000, 5000)] {
        assert_eq!(
            refused(&good, &|app| app.size = Some(size)),
            "Use a window size of at least 1 by 1 and at most 16 megapixels."
        );
    }
}

#[cfg(not(feature = "sends"))]
#[test]
fn seeded_a_refused_app_leaves_the_fonts_of_the_program() {
    let root = tempfile::tempdir().unwrap();
    let sends = r#"font "Square" = "assets/Square.ttf"
source reply() -> string:
  url "http://127.0.0.1:1/reply"
  method "POST"
component App:
  mutation sent as shape string
  action copy:
    copyText("Two teas")
    send sent = reply()
  view:
    button "Copy" press=copy
"#;
    let (bundle, release) = pack(root.path(), sends);
    let release = serde_json::to_vec(&release).unwrap();
    let plain = fonts::width("Square");
    assert_eq!(
        present_providers(embedded(&bundle, &release, root.path())).unwrap_err(),
        "Linux module presenter lacks the required HTTP transport"
    );
    assert_eq!(fonts::width("Square"), plain);
}

#[cfg(not(feature = "origin"))]
#[test]
fn seeded_a_program_without_collections_refuses_an_app_that_has_one() {
    let root = tempfile::tempdir().unwrap();
    let notes = r#"font "Square" = "assets/Square.ttf"
type Note = { id: string, title: string }
collection notes: Note key id origin
component App:
  action copy:
    copyText("Two teas")
  view:
    column:
      button "Copy" press=copy
      list virtualized=true height=96 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;
    write(root.path(), notes);
    let file = root.path().join("app.contract");
    let linked = api::providers::Linked {
        collection: Some(
            contract::compile_path_collection_mapped(&file)
                .unwrap()
                .envelope,
        ),
        ..Default::default()
    };
    let plan = linked.envelope().unwrap().unwrap().into_plan();
    let (bundle, release) = describe(root.path(), &plan, linked);
    let release = serde_json::to_vec(&release).unwrap();
    let plain = fonts::width("Square");
    assert_eq!(
        present_providers(embedded(&bundle, &release, root.path())).unwrap_err(),
        "Linux module presenter lacks the app's collection. Link it with the `origin` feature."
    );
    assert_eq!(fonts::width("Square"), plain);
}

/// Runs the test `name` in a process of its own, unless this is that process. Fonts and GTK's
/// thread belong to a process.
fn alone(name: &str, prepare: impl FnOnce(&mut std::process::Command)) -> bool {
    if std::env::var_os("EXACT_TEST_EMBEDDED").is_some() {
        return true;
    }
    let data = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .arg(format!("desktop::start::tests::seeded_{name}"))
        .args(["--exact", "--include-ignored", "--nocapture"])
        .env("EXACT_TEST_EMBEDDED", "1")
        .env("XDG_DATA_HOME", data.path());
    prepare(&mut child);
    let status = child.status().unwrap();
    assert!(status.success(), "{status}");
    false
}

#[test]
fn seeded_an_app_without_a_display_leaves_the_fonts_of_the_program() {
    let name = "an_app_without_a_display_leaves_the_fonts_of_the_program";
    if !alone(name, |child| {
        child.env("GDK_BACKEND", "x11").env_remove("DISPLAY");
    }) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (bundle, release) = pack(root.path(), NOTE);
    let release = serde_json::to_vec(&release).unwrap();
    let plain = fonts::width("Square");
    assert_eq!(
        present_providers(embedded(&bundle, &release, root.path())).unwrap_err(),
        "Failed to initialize GTK"
    );
    assert_eq!(fonts::width("Square"), plain);
}

async fn until<T>(what: &str, find: impl Fn() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = find() {
            return found;
        }
        if Instant::now() > end {
            // The window would keep this program running after a panic in GTK's loop.
            eprintln!("no {what}");
            std::process::exit(1);
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
}

fn label(root: &gtk4::Widget, text: &str) -> Option<gtk4::Label> {
    if let Some(label) = root.downcast_ref::<gtk4::Label>() {
        return (label.text() == text && label.is_mapped()).then(|| label.clone());
    }
    let mut children = std::iter::successors(root.first_child(), WidgetExt::next_sibling);
    children.find_map(|child| label(&child, text))
}

/// The window that shows `text`.
async fn shown(text: &str) -> Window {
    let window = until(text, || {
        let mut windows = Window::list_toplevels().into_iter();
        windows.find(|w| label(w, text).is_some())
    });
    window.await.downcast().unwrap()
}

fn button(window: &Window, text: &str) -> gtk4::Button {
    let label = label(window.upcast_ref(), text).unwrap();
    let button = label.ancestor(gtk4::Button::static_type()).unwrap();
    button.downcast().unwrap()
}

async fn focus(window: &Window) {
    let title = window.title().unwrap();
    let search = ["search", "--sync", "--onlyvisible", "--name"];
    let mut focus = std::process::Command::new("xdotool")
        .args(search)
        .args([&*title, "windowfocus"])
        .spawn()
        .unwrap();
    until("focus", || window.is_active().then_some(())).await;
    focus.wait().unwrap();
}

/// The address of a service that answers one request in this process.
fn service() -> String {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let lines = BufReader::new(stream.try_clone().unwrap()).lines();
        lines
            .take_while(|line| !line.as_ref().unwrap().is_empty())
            .count();
        let head = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 10";
        write!(stream, "{head}\r\n\r\n\"Two teas\"").unwrap();
    });
    address
}

#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_a_program_opens_an_embedded_app_at_a_route_beside_its_service() {
    // The child has an argument of its own, which the app must not read.
    let name = "a_program_opens_an_embedded_app_at_a_route_beside_its_service";
    if !alone(name, |_| ()) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let mut source = NOTE.to_owned();
    if cfg!(feature = "reads") {
        let read = format!(
            r#"source note() -> string:
  url "http://{}/note"
component App:
  resource words = note() as shape string"#,
            service()
        );
        source = source.replace("component App:\n  derive words = \"Two teas\"", &read);
        assert_ne!(source, NOTE);
    }
    let (bundle, release) = pack(root.path(), &source);
    let release = serde_json::to_vec(&release).unwrap();
    gtk4::init().unwrap();
    let plain = fonts::width("Square");
    let seen = Rc::new(Cell::new(None));
    let found = seen.clone();
    glib::MainContext::default().spawn_local(async move {
        let window = shown("Two teas").await;
        let button = button(&window, "Copy");
        // The window's own size leaves out the border that GTK draws without a compositor.
        let surface = window.surface().unwrap();
        let size = (surface.width(), surface.height());
        let loaded = fonts::width("Square") != plain;
        focus(&window).await;
        button.emit_clicked();
        let clipboard = window.clipboard();
        until("copy", || clipboard.is_local().then_some(())).await;
        let text = clipboard.read_text_future().await.unwrap();
        found.set(Some((size, loaded, text.map(String::from))));
        window.close();
    });
    let mut app = embedded(&bundle, &release, root.path());
    app.entry = LaunchUrl::at("/notes/2");
    present_providers(app).unwrap();
    let copied = Some("note: Two teas".to_owned());
    assert_eq!(seen.take(), Some(((700, 420), true, copied)));
}

/// The application in `root`, whose words a worker beside it answers.
#[cfg(feature = "queries")]
fn pack_live(root: &Path, grants: &str) -> (Vec<u8>, Vec<u8>) {
    let source = NOTE
        .replace(
            "derive words = \"Two teas\"",
            "resource words = note() as shape string",
        )
        .replace(
            "  view:",
            "    openURL(\"https://help.example/tea\")\n  view:",
        );
    write(root, &source);
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let worker = root.join(api::live::FILE);
    crate::providers::tests::query_worker(&worker, "Two teas");
    let linked = api::providers::Linked {
        queries: Some(api::live::Receipt::new("note-logic", None)),
        ..Default::default()
    };
    let (release, _) = linux_providers(root, &plan, b"", |_| None).unwrap();
    let mut app = linked.describe(root, &plan, false).unwrap();
    assert!(api::encode(&app, &plan).is_err());
    api::live::pin(&mut app, None, grants.into());
    api::live::seal(&mut app, &plan, &worker).unwrap();
    let release = serde_json::to_vec(&release).unwrap();
    (api::encode(&app, &plan).unwrap(), release)
}

#[cfg(feature = "queries")]
#[test]
fn an_app_beside_the_clipboard_refuses_the_query_worker_of_another_build() {
    let root = tempfile::tempdir().unwrap();
    let (bundle, release) = pack_live(root.path(), "");
    let worker = root.path().join(api::live::FILE);
    let mut other = std::fs::read(&worker).unwrap();
    other.push(b'\n');
    std::fs::write(&worker, other).unwrap();
    let app = embedded(&bundle, &release, root.path());
    assert_eq!(
        present_providers(app).unwrap_err(),
        "Linux query worker and plan do not match"
    );
}

#[cfg(all(
    feature = "queries",
    not(any(feature = "query-secrets", feature = "query-files"))
))]
#[test]
fn a_program_without_a_store_refuses_the_app_whose_queries_need_one() {
    for (grants, repair) in [
        ("secret.keep token", api::live::SECRETS_REPAIR),
        ("fs.read app:/data", api::live::FILES_REPAIR),
    ] {
        let root = tempfile::tempdir().unwrap();
        let (bundle, release) = pack_live(root.path(), grants);
        let app = embedded(&bundle, &release, root.path());
        assert_eq!(present_providers(app).unwrap_err(), repair);
    }
}

#[cfg(all(feature = "queries", feature = "web-links", feature = "commands"))]
#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_a_press_copies_the_answer_of_a_live_query_and_opens_the_browser() {
    // Another process owns GTK. Its browser writes each address to a file.
    let name = "a_press_copies_the_answer_of_a_live_query_and_opens_the_browser";
    let data = tempfile::tempdir().unwrap();
    let applications = data.path().join("applications");
    std::fs::create_dir(&applications).unwrap();
    let browser = data.path().join("browser");
    let (exec, opened) = (browser.display(), "https://help.example/tea\n");
    let script = "#!/bin/sh\nprintf '%s\\n' \"$1\" > \"$0.new\" && mv \"$0.new\" \"$0.opened\"\n";
    std::fs::write(&browser, script).unwrap();
    let entry = format!("[Desktop Entry]\nType=Application\nName=Browser\nExec=/bin/sh {exec} %u\nMimeType=x-scheme-handler/https;\n");
    std::fs::write(applications.join("browser.desktop"), entry).unwrap();
    let choice = "[Default Applications]\nx-scheme-handler/https=browser.desktop\n";
    std::fs::write(applications.join("mimeapps.list"), choice).unwrap();
    if !alone(name, |child| {
        child.env("XDG_DATA_HOME", data.path());
        child.env("XDG_CONFIG_HOME", data.path());
    }) {
        return;
    }
    let data = std::path::PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
    let root = tempfile::tempdir().unwrap();
    let (bundle, release) = pack_live(root.path(), "");
    let seen = Rc::new(Cell::new(None));
    let found = seen.clone();
    gtk4::init().unwrap();
    glib::MainContext::default().spawn_local(async move {
        let window = shown("Two teas").await;
        focus(&window).await;
        button(&window, "Copy").emit_clicked();
        let clipboard = window.clipboard();
        until("copy", || clipboard.is_local().then_some(())).await;
        let text = clipboard.read_text_future().await.unwrap();
        let address = until("address", || {
            std::fs::read_to_string(data.join("browser.opened")).ok()
        });
        found.set(Some((text.map(String::from), address.await)));
        window.close();
    });
    let mut app = embedded(&bundle, &release, root.path());
    app.entry = LaunchUrl::at("/notes/2");
    present_providers(app).unwrap();
    let copied = Some("note: Two teas".to_owned());
    assert_eq!(seen.take(), Some((copied, opened.to_owned())));
}

/// Keeps the texts that actions copy.
#[derive(Default)]
struct Copies(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl crate::Calls for Copies {
    fn write_text(&self, text: &str) {
        self.0.lock().unwrap().push(text.into());
    }
    fn call(&mut self, _: &str, _: &[exact_plan::Value], _: crate::Answer) {}
}

#[test]
fn enter_in_a_field_and_a_choice_copy_as_a_press_does() {
    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("app.contract");
    let choice = r#"
      select id="tea" value=words change=choose aria-label="Tea":
        option "Green" value="green"
        option "Black" value="black""#;
    let source = format!(
        r#"component App:
  state words = "green"
  action choose(value: string):
    words = value
    copyText(value)
  action copy:
    copyText(words)
  view:
    column:
      input id="field" bind=words submit=copy aria-label="Words"{}
"#,
        if cfg!(feature = "commands") {
            choice
        } else {
            ""
        }
    );
    std::fs::write(&entry, source).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let links = api::providers::links(&plan);
    let calls = Copies::default();
    let copied = calls.0.clone();
    let mut host: crate::Host<Copies, ()> =
        crate::Host::boot_product(plan, "/", calls, (), (300, 400), links).unwrap();
    host.frame().unwrap();
    host.submit(host.find("field").unwrap()).unwrap();
    let entered = std::mem::take(&mut *copied.lock().unwrap());
    #[cfg(feature = "commands")]
    {
        use backend::Backend;
        let node = host.find("tea").unwrap();
        let choices = exact_core_engine::forms::Choices::read(&host.snapshot(), node);
        let choice = choices.unwrap().options.remove(1);
        let target = Target {
            visit: 1,
            node,
            generation: host.live_generation(node).unwrap(),
        };
        let chosen = Action::Choose(target, 0, Box::new(choice));
        host.input(chosen).unwrap();
        assert_eq!(*copied.lock().unwrap(), ["black"], "a choice");
    }
    assert_eq!(entered, ["green"], "Enter");
}
