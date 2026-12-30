//! An app file, or a part of it, as a request body (LLP 1185.002 D4).
use super::*;
use exact_grants::{policy::AppGrantPolicy, AppFilePart, GrantSet};
use exact_linux::{
    app_files::AppFiles,
    app_http::Sender,
    worker::{Owner, Requests},
};
use exact_service_authority::CapSecSession;
use exact_service_http::upload::{Progress, RequestBody, Upload};
use exact_service_http::{CarrierError, ExactHttpCarrier};
use std::{
    fs::File,
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const MIB: usize = 1 << 20;
const GIVE_UP: Duration = Duration::from_secs(20);

/// The sender of a window with one call, the file `app:/data/clip` and a server.
pub(super) struct Window {
    pub(super) folder: tempfile::TempDir,
    clip: PathBuf,
    owner: Arc<Owner>,
    files: Arc<AppFiles>,
    listener: TcpListener,
}

/// A request whose body the server has not read.
pub(super) struct Begun {
    head: String,
    pub(super) socket: BufReader<TcpStream>,
}

impl Begun {
    fn body(&mut self, len: usize) -> Vec<u8> {
        let mut body = vec![0; len];
        self.socket.read_exact(&mut body).unwrap();
        body
    }

    fn answer(mut self, reply: &str) {
        let socket = self.socket.get_mut();
        write!(socket, "HTTP/1.1 {reply}\r\nContent-Length: 0\r\n\r\n").unwrap();
    }

    /// The bytes that still arrive before the connection ends.
    fn rest(mut self) -> usize {
        let mut rest = Vec::new();
        let _ = self.socket.read_to_end(&mut rest);
        rest.len()
    }
}

fn part(path: &str, start: usize, end: Option<usize>) -> AppFilePart {
    AppFilePart {
        path: path.into(),
        start: start as u64,
        end: end.map(|end| end as u64),
    }
}

fn clip(start: usize, end: Option<usize>) -> AppFilePart {
    part("app:/data/clip", start, end)
}

impl Window {
    pub(super) fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let owner = Arc::new(Owner::default());
        owner.issue(0, ());
        let files = Arc::new(AppFiles::default());
        files.keep(Ok(folder.path().into()));
        Self {
            clip: folder.path().join("clip"),
            folder,
            owner,
            files,
            listener: TcpListener::bind("127.0.0.1:0").unwrap(),
        }
    }

    pub(super) fn receive(&self) -> Begun {
        let (socket, _) = self.listener.accept().unwrap();
        socket.set_read_timeout(Some(GIVE_UP)).unwrap();
        let mut socket = BufReader::new(socket);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert!(socket.read_line(&mut head).unwrap() > 0, "{head}");
        }
        Begun {
            head: head.to_ascii_lowercase(),
            socket,
        }
    }

    /// The carrier of the window, and its server's origin.
    pub(super) fn carrier(&self) -> (ExactHttpCarrier, String) {
        let origin = format!("http://{}", self.listener.local_addr().unwrap());
        let grants = format!(
            "net.fetch {origin}\nfs.read app:/data\nfs.read app:/tmp\nfs.write app:/data\nfs.write app:/tmp"
        );
        let policy = AppGrantPolicy {
            app: GrantSet::parse(&grants).unwrap(),
            ..AppGrantPolicy::empty()
        };
        let session = CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()));
        let sender = Sender {
            owner: Arc::downgrade(&self.owner),
            files: self.files.clone(),
        };
        (ExactHttpCarrier::new(session, Arc::new(sender)), origin)
    }

    /// Send a part through the carrier while `server` answers.
    fn put<T>(
        &self,
        part: AppFilePart,
        server: impl FnOnce(&Progress) -> T,
    ) -> (Result<u16, CarrierError>, T) {
        let (carrier, origin) = self.carrier();
        let named = Upload::new(part).unwrap();
        let progress = named.progress.clone();
        thread::scope(|scope| {
            let sent = scope.spawn(move || {
                let body = RequestBody::File(named);
                let url = format!("{origin}/part");
                let reply = carrier.fetch("app", &url, "PUT", vec![], body, MIB)?;
                Ok(reply.status)
            });
            let served = server(&progress);
            (sent.join().unwrap(), served)
        })
    }

    #[track_caller]
    fn refuses(&self, part: AppFilePart, why: &str) -> String {
        let Err(CarrierError::Transport(refused)) = self.put(part, |_| ()).0 else {
            panic!("{why}");
        };
        assert!(refused.contains(why), "{refused}");
        self.listener.set_nonblocking(true).unwrap();
        assert!(self.listener.accept().is_err(), "a refused part connected");
        self.listener.set_nonblocking(false).unwrap();
        refused
    }
}

/// The bytes sent once the count has stood still for 200 ms.
fn settled(progress: &Progress) -> usize {
    let end = Instant::now() + GIVE_UP;
    let mut last = (0, Instant::now());
    loop {
        let sent = progress.read().map_or(0, |(sent, _)| sent as usize);
        if sent != last.0 {
            last = (sent, Instant::now());
        } else if sent > 0 && last.1.elapsed() > Duration::from_millis(200) {
            return sent;
        }
        assert!(Instant::now() < end, "nothing went out");
        thread::sleep(Duration::from_millis(5));
    }
}

/// The memory that only this process has.
#[cfg(target_os = "linux")]
fn footprint() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find_map(|l| l.strip_prefix("RssAnon:"));
    let kib = line.unwrap().trim().trim_end_matches(" kB");
    kib.parse::<usize>().unwrap() << 10
}

#[cfg(windows)]
fn footprint() -> usize {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut now = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&now) as u32;
    let read = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut now).cast(), size) };
    read.unwrap();
    now.PrivateUsage
}

#[cfg(not(any(target_os = "linux", windows)))]
fn footprint() -> usize {
    0
}

#[test]
fn seeded_a_part_arrives_byte_for_byte_on_every_try() {
    let window = Window::new();
    let bytes: Vec<u8> = (0..12 * MIB).map(|i| (i * 31 / 7) as u8).collect();
    std::fs::write(&window.clip, &bytes).unwrap();
    let (start, end) = (3 * MIB + 5, 8 * MIB + 5);
    for (replies, status) in [
        (vec!["307 Moved\r\nLocation: /moved", "503 Busy"], 503),
        (vec!["200 OK"], 200),
    ] {
        let (sent, ()) = window.put(clip(start, Some(end)), |progress| {
            for reply in replies {
                let mut begun = window.receive();
                let head = &begun.head;
                assert!(head.contains("\r\ncontent-length: 5242880\r\n"), "{head}");
                assert!(!head.contains("transfer-encoding"), "{head}");
                assert!(!head.contains("content-type"), "{head}");
                let body = begun.body(end - start);
                assert!(body == bytes[start..end], "the part arrived changed");
                assert_eq!(progress.read(), Some((5 << 20, 5 << 20)));
                begun.answer(reply);
            }
        });
        assert_eq!(sent.unwrap(), status);
    }
}

#[test]
fn seeded_a_part_ends_with_its_file_and_none_goes_past_it() {
    let window = Window::new();
    std::fs::write(&window.clip, b"0123456789").unwrap();
    let (sent, ()) = window.put(clip(7, None), |_| {
        let mut begun = window.receive();
        assert_eq!(begun.body(3), b"789");
        begun.answer("201 Created");
    });
    assert_eq!(sent.unwrap(), 201);
    // Nothing to send is an empty body, not a missing one.
    let (sent, ()) = window.put(clip(10, None), |_| {
        let begun = window.receive();
        assert!(begun.head.contains("\r\ncontent-length: 0\r\n"));
        begun.answer("204 No Content");
    });
    assert_eq!(sent.unwrap(), 204);
    window.refuses(clip(7, Some(11)), "10 bytes");
    window.refuses(clip(11, None), "10 bytes");
    window.refuses(part("app:/data/none", 0, None), "app:/data/none: ");
    window.refuses(part("app:/data", 0, None), "below app:/data/");
    let offered = window.refuses(part("app:/tmp/clip", 0, None), "below app:/data/");
    assert!(offered.contains("picked"), "{offered}");
    window.files.keep(Err("HOME is not set".into()));
    window.refuses(clip(0, None), "HOME is not set");
}

/// The window keeps all the files that a person picked in one copy.
#[test]
fn seeded_a_picked_file_is_its_own_bytes_for_as_long_as_the_window_has_it() {
    let mut window = Window::new();
    let page = r#"component App:
  state path = ""
  mutation answer as shape string
  action choose(files: Picked[]):
    path = match files.at(1) { case some(f) => f.path, case none => "" }
  action go:
    send answer = ask(path)
  view:
    column:
      input type="file" multiple change=choose testId="files" aria-label="Files"
      button "Send" press=go
      text path testId="path"
"#;
    let mut test = open_with(page, FILES, |app| {
        window.files = app.script.as_ref().unwrap().files.clone();
    });
    let mut copies = exact_windows::files::Files::default();
    test.press("files");
    let host = &mut test.page.display.host;
    let first = window.folder.path().join("first");
    std::fs::write(&first, b"one").unwrap();
    std::fs::write(&window.clip, b"two").unwrap();
    let (sent, ready) = mpsc::channel();
    let third = window.folder.path().join("third");
    std::fs::write(&third, b"three").unwrap();
    copies.take(host).unwrap().unwrap().show(
        |_, _, _| Ok(vec![first, window.clip.clone(), third]),
        move || sent.send(()).unwrap(),
    );
    ready.recv_timeout(GIVE_UP).unwrap();
    std::fs::write(&window.clip, b"changed").unwrap();
    assert!(!copies.finish(host).unwrap());
    let path = host.text("path").unwrap();
    let name = path.as_str();
    assert!(name.starts_with("app:/tmp/picked/"));
    for (start, end, sent) in [(0, None, &b"two"[..]), (1, Some(3), b"wo")] {
        let (reply, ()) = window.put(part(name, start, end), |_| {
            let mut begun = window.receive();
            assert!(begun
                .head
                .contains(&format!("content-length: {}\r\n", sent.len())));
            assert_eq!(begun.body(sent.len()), sent);
            begun.answer("200 OK");
        });
        assert_eq!(reply.unwrap(), 200);
    }
    window.refuses(part(name, 0, Some(4)), "3 bytes");
    drop(copies);
    window.refuses(part(name, 0, None), "no longer has this file");
    drop(test);
    window.refuses(part(name, 0, None), "below app:/data/");
}

/// The server reads nothing until the sender has stopped, then all of it.
#[test]
fn seeded_a_large_file_stays_out_of_memory() {
    const SIZE: usize = 128 * MIB;
    const ALONE: &str = "EXACT_UPLOAD_ALONE";
    // The other tests would count in this process.
    if std::env::var_os(ALONE).is_none() {
        let name = "upload::seeded_a_large_file_stays_out_of_memory";
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", name, "--nocapture"]).env(ALONE, "1");
        let child = child.output().unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && said.contains("1 passed"),
            "{child:?}"
        );
        eprint!("{}", String::from_utf8_lossy(&child.stderr));
        return;
    }
    let window = Window::new();
    let file = File::create(&window.clip).unwrap();
    file.set_len(SIZE as u64).unwrap();
    // The server's own buffer, written so that the system has given it memory.
    let mut chunk = vec![1; MIB];
    let before = footprint();
    let (sent, (held, peak)) = window.put(clip(0, None), |progress| {
        let mut begun = window.receive();
        let held = settled(progress);
        let mut peak = footprint();
        for _ in 0..SIZE / MIB {
            begun.socket.read_exact(&mut chunk).unwrap();
            peak = peak.max(footprint());
        }
        assert_eq!(settled(progress), SIZE);
        begun.answer("200 OK");
        (held, peak)
    });
    assert_eq!(sent.unwrap(), 200);
    assert!(held < 16 * MIB, "sent {held} bytes nobody read");
    let grown = peak.saturating_sub(before);
    eprintln!("a 128 MiB upload took {} KiB of memory", grown / 1024);
    assert!(grown < 4 * MIB, "{grown} bytes for the upload");
}

#[test]
fn seeded_a_file_cut_short_fails_the_request() {
    let window = Window::new();
    std::fs::write(&window.clip, vec![1; 40 * MIB]).unwrap();
    let (sent, arrived) = window.put(clip(0, None), |progress| {
        let begun = window.receive();
        settled(progress);
        let file = File::options().write(true).open(&window.clip).unwrap();
        file.set_len(20 * MIB as u64).unwrap();
        begun.rest()
    });
    let Err(CarrierError::Transport(why)) = sent else {
        panic!("a short body passed for the whole part");
    };
    assert!(why.contains("ended before its part"), "{why}");
    assert!(arrived <= 20 * MIB, "{arrived} bytes");
}

/// The sender's file has a lock that lasts until its last handle is closed.
#[test]
fn seeded_cancelling_closes_the_connection_and_the_file() {
    let window = Window::new();
    std::fs::write(&window.clip, vec![2; 40 * MIB]).unwrap();
    let copy = Arc::new(File::open(&window.clip).unwrap());
    copy.lock_shared().unwrap();
    let name = "app:/tmp/picked/key/0";
    let size = 40 * MIB as u64;
    window.files.pick(name, &copy, 0..size);
    let (sent, rest) = window.put(part(name, 0, None), |_| {
        let mut begun = window.receive();
        begun.body(MIB);
        drop(copy);
        let again = File::open(&window.clip).unwrap();
        assert!(again.try_lock().is_err(), "the sender has the file open");
        window.owner.finish(std::iter::once(0));
        begun.rest()
    });
    assert!(sent.is_err());
    assert!(rest < 39 * MIB, "the upload went on");
    let again = File::open(&window.clip).unwrap();
    assert!(again.try_lock().is_ok(), "the sender kept the file open");
}

const FILES: &str = r#"import { fetch } from "exact:http";
function ask(kind) {
    const exactBodyFrom = kind === "part"
        ? { path: "app:/data/clips/one", start: 2, end: 5 }
        : "app:/data/none";
    try { return kind + " got " + fetch("ORIGIN/" + kind, { method: "PUT", exactBodyFrom }).status; }
    catch (e) { return kind + " failed: " + (e.reason || e.message); }
}
export { ask };"#;

#[test]
fn seeded_a_function_sends_a_part_of_a_file_in_the_apps_folder() {
    let page = PAGE.replace(
        r#"press=go("move") testId="move""#,
        r#"press=go("part") testId="part""#,
    );
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("clips")).unwrap();
    std::fs::write(folder.path().join("clips/one"), b"abcdefg").unwrap();
    let mut test = open_with(&page, FILES, |page| {
        let files = &page.script.as_ref().unwrap().files;
        files.keep(Ok(folder.path().into()));
    });
    test.press("part");
    let asked = test.next();
    assert_eq!(
        (asked.line.as_str(), &asked.body[..]),
        ("put /part http/1.1", &b"cde"[..])
    );
    asked.reply("200 OK", b"");
    test.page.says("part got 200");
    test.press("other");
    test.page
        .says("other failed: exactBodyFrom: app:/data/none: ");
    assert!(test.asked.try_recv().is_err());

    // The program looks for the app's folder itself, and only Windows has one.
    #[cfg(not(windows))]
    {
        let mut test = open_with(&page, FILES, |_| ());
        test.press("other");
        test.page.says("app:/data/none: LOCALAPPDATA is not set");
    }
}
