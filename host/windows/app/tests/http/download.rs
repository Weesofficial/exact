//! The body of a reply, written to an app file (LLP 1185.002 D4).
use super::upload::Window;
use super::*;
use exact_linux::worker::Requests;
use exact_service_http::download::Download;
use exact_service_http::CarrierError;
use std::{path::PathBuf, thread};

const MIB: usize = 1 << 20;

/// Ask for `path` while `server` answers. The answer is the status and the bytes written.
fn save(
    window: &Window,
    path: &str,
    server: impl FnOnce(&mut TcpStream),
) -> Result<(u16, Option<u64>), CarrierError> {
    let (carrier, origin) = window.carrier();
    let to = Some(Download::new(path)?);
    thread::scope(|scope| {
        let asked = scope.spawn(move || {
            let (url, body) = (format!("{origin}/clip"), Vec::new().into());
            let answer = carrier.fetch_to("app", &url, "GET", vec![], body, MIB, to)?;
            Ok((answer.0.status, answer.1.map(|file| file.bytes)))
        });
        server(window.receive().socket.get_mut());
        asked.join().unwrap()
    })
}

fn head(socket: &mut TcpStream, status: &str, length: usize) {
    write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n"
    )
    .unwrap();
}

/// Every file below the app's folder.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(files(&path)),
            false => found.push(path),
        }
    }
    found
}

#[test]
fn seeded_a_reply_replaces_the_file_once_it_is_whole() {
    let window = Window::new();
    let folder = window.folder.path();
    let clip = folder.join("clips/new/one");
    let bytes: Vec<u8> = (0..12 * MIB).map(|i| (i * 31 / 7) as u8).collect();
    let name = "app:/data/clips/new/one";
    let saved = save(&window, name, |socket| {
        head(socket, "200 OK", bytes.len());
        socket.write_all(&bytes[..MIB]).unwrap();
        assert!(!clip.exists(), "the file is there before its last byte");
        socket.write_all(&bytes[MIB..]).unwrap();
    });
    assert_eq!(saved, Ok((200, Some(bytes.len() as u64))));
    assert!(std::fs::read(&clip).unwrap() == bytes, "the body changed");

    let missing = save(&window, name, |socket| {
        head(socket, "404 Not Found", 4);
        socket.write_all(b"none").unwrap();
    });
    assert_eq!(missing, Ok((404, None)));
    // The server closes the connection before the length it gave.
    let cut = save(&window, name, |socket| {
        head(socket, "200 OK", bytes.len());
        socket.write_all(&bytes[..MIB]).unwrap();
        socket.shutdown(std::net::Shutdown::Both).unwrap();
    });
    assert!(matches!(cut, Err(CarrierError::Transport(_))), "{cut:?}");
    assert!(
        std::fs::read(&clip).unwrap() == bytes,
        "the old file is gone"
    );
    assert_eq!(files(folder), [clip]);
}

#[test]
fn seeded_a_file_outside_the_apps_folder_makes_no_request() {
    let window = Window::new();
    let (carrier, origin) = window.carrier();
    for path in ["app:/tmp/clip", "app:/data/", "app:/data/a%2Fb"] {
        let to = Some(Download::new(path).unwrap());
        let refused = carrier.fetch_to("app", &origin, "GET", vec![], Vec::new().into(), MIB, to);
        let Err(CarrierError::Transport(why)) = refused else {
            panic!("{path} was accepted")
        };
        assert!(why.starts_with(&format!("exactBodyTo: {path}: ")), "{why}");
        assert!(why.contains("below app:/data/"), "{why}");
    }
    assert!(files(window.folder.path()).is_empty());
}

const SAVES: &str = r#"import { fetch } from "exact:http";
function ask(kind) {
    const file = fetch("ORIGIN/" + kind, { exactBodyTo: "app:/data/clips/" + kind }).exactBodyTo;
    return "saved " + file.bytes + " bytes to " + file.path;
}
export { ask };"#;

#[test]
fn seeded_a_function_saves_a_reply_in_the_apps_folder() {
    let folder = tempfile::tempdir().unwrap();
    let mut test = open_with(PAGE, SAVES, |page| {
        let files = &page.script.as_ref().unwrap().files;
        files.keep(Ok(folder.path().into()));
    });
    test.press("move");
    test.next().reply("200 OK", b"abcdefg");
    test.page.says("saved 7 bytes to app:/data/clips/move");
    assert_eq!(
        std::fs::read(folder.path().join("clips/move")).unwrap(),
        b"abcdefg"
    );
}

#[test]
fn seeded_a_downloaded_picture_survives_a_token_change() {
    let page = r#"component App:
  state token = "first"
  state loaded = false
  mutation photo as shape string
  action show:
    send photo = ask(token)
  action renew:
    token = "second"
  action ready:
    loaded = true
  view:
    column align-items="start":
      button "Show" press=show testId="show"
      button "Renew" press=renew testId="renew"
      image (match photo { case some(path) => path, case none => "" }) alt="Cover" testId="cover" width=16 height=16 load=ready
      text (loaded ? token : "waiting")
"#;
    let source = r#"import { fetch } from "exact:http";
function ask(token) {
    const reply = fetch("ORIGIN/thumbs/1", {
        headers: { Authorization: "Bearer " + token },
        exactBodyTo: "app:/data/photos/7/1.png"
    });
    return reply.exactBodyTo.path;
}
export { ask };"#;
    let folder = tempfile::tempdir().unwrap();
    let mut test = open_with(page, source, |page| {
        page.script_files(Ok(folder.path().into()));
    });
    test.press("show");
    let asked = test.next();
    assert_eq!(asked.line, "get /thumbs/1 http/1.1");
    assert!(asked.fields.contains(&"authorization: bearer first".into()));
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[18, 52, 86])
            .unwrap();
    }
    asked.reply("200 OK", &bytes);
    test.page.says("first");
    test.press("renew");
    test.page.says("second");
    let [x, y, ..] = bounds(&test.page.display, "cover");
    assert_eq!(pixel(&test.page.display, x + 8, y + 8), 0x123456);
    assert!(test.asked.try_recv().is_err());
}

#[test]
fn seeded_a_literal_download_path_needs_a_writer() {
    let page = r#"component App:
  mutation photo as shape string
  action show:
    send photo = ask("first")
  view:
    column:
      button "Show" press=show
      image "app:/data/photos/7/1.png" alt="Cover"
"#;
    use exact_windows_api::{encode, keeps, Art, Runner};
    let root = tempfile::tempdir().unwrap();
    let plan = contract::compile(page).unwrap();
    let pictures = Art::collect(root.path(), &plan).unwrap();
    let mut app = App {
        script: true,
        ..describe(root.path(), false).unwrap()
    };
    let source = SAVES
        .replace("ORIGIN", "https://photos.example.com")
        .replace("clips/", "photos/");
    let mut grants = vec!["net.fetch https://photos.example.com".into()];
    app.module = granted(&source, &grants);
    assert!(!keeps(&app, &plan));
    grants.push("fs.write app:/data/photos".into());
    app.module = granted(&source, &grants);
    assert!(encode(&app, &plan, &pictures)
        .unwrap_err()
        .contains("Set app.id"));
    app.id = "org.example.photos".into();
    assert!(keeps(&app, &plan));
    let bytes = encode(&app, &plan, &pictures).unwrap();
    let (_, _, checked) = exact_windows_app::check(&bytes, Runner::Script).unwrap();
    let expected = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("Exact/apps").join(&app.id));
    assert_eq!(checked.artwork.as_ref().unwrap().folder, expected);
    let plain = r#"component App:
  view:
    image "app:/data/photos/7/1.png" alt="Cover"
"#;
    let art = |source: &str| Art::collect(root.path(), &contract::compile(source).unwrap());
    assert!(art(plain).is_err());
    assert!(art(&page.replace("app:/data/", "app:/tmp/")).is_err());
}
