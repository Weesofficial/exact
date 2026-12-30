use super::*;
use crate::Host;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(10);

/// The path a request asks for, and its connection.
fn receive(server: &TcpListener) -> (String, TcpStream) {
    let (path, _, stream) = receive_client(server);
    (path, stream)
}

/// As [`receive`], with the client that the request names.
fn receive_client(server: &TcpListener) -> (String, Option<String>, TcpStream) {
    let (path, headers, stream) = receive_headers(server);
    let mut named = headers
        .into_iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case(exact_linux_api::LOOPBACK_CLIENT_HEADER));
    let client = named.next().map(|(_, value)| value);
    assert_eq!(named.next(), None);
    (path, client, stream)
}

type Headers = Vec<(String, String)>;

fn receive_headers(server: &TcpListener) -> (String, Headers, TcpStream) {
    let (stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
    let path = lines.next().unwrap().split(' ').nth(1).unwrap().to_owned();
    let headers = lines
        .take_while(|line| !line.is_empty())
        .map(|line| {
            let (name, value) = line.split_once(": ").unwrap();
            (name.to_lowercase(), value.to_owned())
        })
        .collect();
    (path, headers, stream)
}

/// The carrier here gives up sooner than either server answer, and only a declared
/// `timeout` makes it wait (LLP 1162.002 D6).
#[test]
fn a_transfer_waits_for_its_sources_timeout() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let at = server.local_addr().unwrap();
    let plan = contract::compile(&format!(
        r#"type Word = {{ word: string }}

source plain() -> Word:
  url "http://{at}/plain"

source patient() -> Word:
  url "http://{at}/patient"
  timeout 60000

component App:
  resource first = plain() as shape Word else empty()
  resource second = patient() as shape Word else empty()
  view:
    column:
      text (failed(first) ? "failed" : first.word) testId="plain"
      text (failed(second) ? "failed" : second.word) testId="patient"
"#
    ))
    .unwrap();
    let hasty: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_millis(300)))
        .build()
        .into();
    let reads = Reads::workers(&hasty, 2, 2, response).unwrap();
    let mut host: Host<(), Reads> = Host::boot(plan, "/", (), reads, (256, 144)).unwrap();
    let (wake, woken) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    let mut held = [receive(&server), receive(&server)];
    let deadline = Instant::now() + WAIT;
    let until = |host: &mut Host<(), Reads>, name: &str, shown: &str| loop {
        host.settle().unwrap();
        host.frame().unwrap();
        if host.text(name).as_deref() == Some(shown) {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        (woken.recv_timeout(left)).unwrap_or_else(|_| panic!("{name}: {:?}", host.text(name)));
    };
    until(&mut host, "plain", "failed");
    let (_, patient) = held
        .iter_mut()
        .find(|(path, _)| path == "/patient")
        .unwrap();
    patient
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\n\r\n{\"word\":\"yes\"}")
        .unwrap();
    until(&mut host, "patient", "yes");
}

#[cfg(feature = "web-writes")]
#[derive(Default)]
struct Memory(Option<Vec<u8>>);

#[cfg(feature = "web-writes")]
impl crate::record::Record for Memory {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.clone())
    }

    fn write(&mut self, value: Vec<u8>) -> Result<(), String> {
        self.0 = Some(value);
        Ok(())
    }
}

/// A read, a JSON read and a write leave by three paths of the carrier (LLP 1231.000 D7).
/// This window has not passed admission, so the carrier meets each header as written.
#[cfg(feature = "web-writes")]
fn requests(origin: &str, name: &str, value: &str) -> Host<(), crate::sends::Sends> {
    let plan = contract::compile(&format!(
        r#"source read() -> number:
  url "{origin}/read"
  header "{name}" "{value}"

source ask(query: string) -> number:
  url "{origin}/ask"
  method "POST"
  header "{name}" "{value}"
  body json

source write() -> number:
  url "{origin}/write"
  method "PATCH"
  header "{name}" "{value}"

component App:
  resource count = read() as shape number
  resource asked = ask("query {{ count }}") as shape number
  mutation written as shape number
  action save:
    send written = write()
  view:
    column:
      text (match failure(count) {{ case some(f) => f.code, case none => "" }}) testId="read"
      text (match failure(asked) {{ case some(f) => f.code, case none => "" }}) testId="ask"
      text (match failure(written) {{ case some(f) => f.code, case none => "" }}) testId="write"
      button "Save" press=save testId="save"
"#
    ))
    .unwrap();
    let service = crate::sends::Service::over(Box::new(Memory::default()), &plan).unwrap();
    let carrier = service
        .window(1, |_| (), Default::default(), || ())
        .unwrap();
    let mut host = Host::boot(plan, "/", (), carrier, (256, 144)).unwrap();
    host.frame().unwrap();
    host
}

#[cfg(feature = "web-writes")]
#[test]
fn each_request_to_a_loopback_service_names_its_client() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let mut host = requests(&origin, "X-Exact-Loopback-Client", "mail-reader");
    let named = || {
        let (path, client, mut stream) = receive_client(&server);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n1")
            .unwrap();
        assert_eq!(client.as_deref(), Some("mail-reader"), "{path}");
        path
    };
    let mut loaded = [named(), named()];
    loaded.sort();
    assert_eq!(loaded, ["/ask", "/read"]);
    host.press(host.find("save").unwrap()).unwrap();
    assert_eq!(named(), "/write");
}

/// The server answers with a redirect to another one, which must not get the token.
#[cfg(feature = "web-writes")]
#[test]
fn a_read_sends_the_headers_of_its_source_to_that_server_alone() {
    let [server, other] = [(); 2].map(|()| TcpListener::bind(("127.0.0.1", 0)).unwrap());
    let [at, away] = [&server, &other].map(|s| s.local_addr().unwrap());
    let plan = contract::compile(&format!(
        r#"source letters(token: string) -> number:
  url "http://{at}/letters"
  header "Authorization" "Bearer {{token}}"
  header "X-Key" "k"
  header "Content-Type" "text/plain"

component App:
  resource count = letters("t") as shape number
  view:
    text (failed(count) ? "failed" : "") testId="read"
"#
    ))
    .unwrap();
    let service = crate::sends::Service::over(Box::new(Memory::default()), &plan).unwrap();
    let sends = service
        .window(1, |_| (), Default::default(), || ())
        .unwrap();
    let carriers: [Box<dyn Http>; 2] = [Box::new(sends), Box::new(Reads::open().unwrap())];
    let count = carriers.len();
    let (received, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..count {
            received.send(receive_headers(&server)).unwrap();
        }
    });
    for carrier in carriers {
        let mut host = Host::boot(plan.clone(), "/", (), Some(carrier), (256, 144)).unwrap();
        let (wake, woken) = mpsc::channel();
        host.wake_with(Box::new(move || {
            let _ = wake.send(());
        }));
        host.frame().unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        assert_ne!(host.text("read").as_deref(), Some("failed"), "refused");
        let (path, headers, mut stream) = requests.recv_timeout(WAIT).unwrap();
        assert_eq!(path, "/letters");
        for (name, value) in [
            ("authorization", "Bearer t"),
            ("x-key", "k"),
            ("content-type", "text/plain"),
            ("accept", "application/json"),
        ] {
            let sent: Vec<_> = headers.iter().filter(|(n, _)| n == name).collect();
            assert_eq!(sent, [&(name.to_owned(), value.to_owned())]);
        }
        let reply = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://{away}/letters\r\nContent-Length: 0\r\n\r\n"
        );
        stream.write_all(reply.as_bytes()).unwrap();
        while host.text("read").as_deref() != Some("failed") {
            woken.recv_timeout(WAIT).unwrap();
            host.settle().unwrap();
            host.frame().unwrap();
        }
    }
    other.set_nonblocking(true).unwrap();
    let error = other.accept().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
}

#[cfg(feature = "web-writes")]
#[test]
fn the_carrier_refuses_a_header_that_admission_refuses() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let at = server.local_addr().unwrap();
    for (scheme, name, value, read) in [
        ("http", "X-Exact-Loopback-Client", "two words", "refused"),
        ("https", "X-Exact-Loopback-Client", "mail-reader", "refused"),
        // The server never answers this read.
        ("http", "X-Key", "k", ""),
    ] {
        let mut host = requests(&format!("{scheme}://{at}"), name, value);
        host.press(host.find("save").unwrap()).unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        let shown = ["read", "ask", "write"].map(|id| host.text(id).unwrap_or_default());
        assert_eq!(shown, [read, "refused", "refused"], "{scheme} {name}");
    }
}

/// Typing replaces the question while its request is out. The late answer stays away. The carrier
/// keeps no record of a question, and asks one while a write is out (LLP 1231.000 D16).
#[cfg(feature = "web-writes")]
#[test]
fn a_resource_reads_with_a_json_post_and_drops_a_late_answer() {
    use std::io::Read as _;
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let at = server.local_addr().unwrap();
    let (accepted, connections) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            if accepted.send(stream.unwrap()).is_err() {
                break;
            }
        }
    });
    let plan = contract::compile(&format!(
        r#"source preview(query: string) -> string:
  url "http://{at}/preview"
  method "POST"
  body json
  readonly
source save(text: string) -> string:
  url "http://{at}/save"
  method "POST"
  body json

component App:
  state draft = "first"
  resource shown = preview(draft)
  mutation saved as shape string
  action keep:
    send saved = save("kept")
  action edit:
    draft = "mutation rate"
  view:
    column:
      text (failed(shown) ? "failed" : shown) testId="shown"
      button "Edit" press=edit testId="edit"
      button "Keep" press=keep testId="keep"
"#
    ))
    .unwrap();
    let record = Arc::new(Mutex::new(None));
    struct Shared(Arc<Mutex<Option<Vec<u8>>>>);
    impl crate::record::Record for Shared {
        fn read(&self) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn write(&mut self, value: Vec<u8>) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(value);
            Ok(())
        }
    }
    let service = crate::sends::Service::over(Box::new(Shared(record.clone())), &plan).unwrap();
    let carrier = service
        .window(1, |_| (), Default::default(), || ())
        .unwrap();
    let mut host = Host::boot(plan, "/", (), carrier, (256, 144)).unwrap();
    let (wake, woken) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    let deadline = Instant::now() + WAIT;
    let asked = |path: &str| {
        let stream = connections.recv_timeout(WAIT).expect("no request arrived");
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, format!("POST {path} HTTP/1.1\r\n"));
        let mut length = 0;
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            let (name, value) = line.split_once(": ").unwrap();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        (String::from_utf8(body).unwrap(), stream)
    };
    let give = |mut stream: TcpStream, answer: &str| {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}",
            answer.len()
        )
        .unwrap();
    };
    host.frame().unwrap();
    let (body, first) = asked("/preview");
    assert_eq!(body, r#"{"query":"first"}"#);
    assert!(record.lock().unwrap().is_none());
    host.press(host.find("keep").unwrap()).unwrap();
    host.frame().unwrap();
    let (_, _unanswered) = asked("/save");
    assert!(record.lock().unwrap().is_some());
    host.press(host.find("edit").unwrap()).unwrap();
    host.frame().unwrap();
    let (body, second) = asked("/preview");
    assert_eq!(body, r#"{"query":"mutation rate"}"#);
    // A wake after this point means that the first answer arrived.
    while woken.try_recv().is_ok() {}
    give(first, r#""old""#);
    woken.recv_timeout(WAIT).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert_ne!(host.text("shown").as_deref(), Some("old"));
    give(second, r#""new""#);
    while host.text("shown").as_deref() != Some("new") {
        let left = deadline.saturating_duration_since(Instant::now());
        (woken.recv_timeout(left)).unwrap_or_else(|_| panic!("{:?}", host.text("shown")));
        host.settle().unwrap();
        host.frame().unwrap();
        assert_ne!(host.text("shown").as_deref(), Some("old"));
    }
}
