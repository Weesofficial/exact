use exact_apple_tool::{
    build::resident::Resident,
    interactive::{self, HumanSimulator},
    root,
    simulator::{self, Simulator},
};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

const APP: &str = r#"type Word = {
  word: string,
}
type Saved = {
  saved: string,
}
api desk:
  url "ORIGIN"
  source ask() -> Word:
    get "/word"
  source save(word: string) -> Saved:
    post "/save"
    body json
component App:
  resource answer = desk.ask() as shape Word
  resource loud = shout(answer.word) when answer.word != "" as shape string
  mutation saved as shape Saved
  task record when loud != "":
    after(1, keep)
  action keep:
    send saved = desk.save(loud)
  view:
    text loud
"#;

/// The write carries the read's answer after `app.ts` changes it, so its body shows that
/// the host sent a request, delivered the answer and ran the code without a session's client.
#[test]
#[ignore = "launches the interactive iOS host on a simulator against a local server"]
fn prebuilt_interactive_host_sends_requests_and_runs_app_code() {
    let dir = root().join(format!("target/interactive-http-{}", std::process::id()));
    let app = dir.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    for (name, text) in [
        ("app.contract", APP.replace("ORIGIN", &origin)),
        (
            "app.ts",
            "export const shout = (word: string): string => word.toUpperCase();\n".into(),
        ),
        (
            "app.json",
            r#"{"app":{"id":"org.example.interactive","name":"Interactive"}}"#.into(),
        ),
    ] {
        std::fs::write(app.join(name), text).unwrap();
    }
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                stream.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                head += &line;
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let answer = if head.starts_with("GET /word ") {
                r#"{"word":"tea"}"#
            } else {
                r#"{"saved":"yes"}"#
            };
            write!(
                stream.get_mut(),
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
            let request = head.lines().next().unwrap().to_string();
            if sent
                .send((request, String::from_utf8(body).unwrap()))
                .is_err()
            {
                return;
            }
        }
    });

    Resident::preflight_interactive("dev-interactive", &app).unwrap();
    let publication = Resident::launch_live("dev-interactive", &dir.join("out"), &app).unwrap();
    let mut device = Simulator::named(&format!("interactive-http-{}", std::process::id())).unwrap();
    let pin = simulator::pin();
    let sim = HumanSimulator {
        udid: device.id.clone(),
        name: "Interactive fixture".into(),
        runtime: pin.runtime.into(),
        state: "Booted".into(),
        device_type: pin.device_type.into(),
    };
    interactive::launch_interactive(&sim, &publication, "exact3:///")
        .unwrap()
        .expect("interactive launch returned a PID");
    let limit = Duration::from_secs(20);
    let requests = [received.recv_timeout(limit), received.recv_timeout(limit)];
    simulator::simctl(&["terminate", &sim.udid, &publication.identifier]).unwrap();
    device.delete().unwrap();
    drop(publication);
    std::fs::remove_dir_all(&dir).unwrap();
    let [read, write] = requests.map(|request| request.expect("the app sent no request"));
    assert_eq!(read.0, "GET /word HTTP/1.1");
    assert_eq!(write.0, "POST /save HTTP/1.1");
    let body: serde_json::Value = serde_json::from_str(&write.1).unwrap();
    assert_eq!(body, serde_json::json!({"word": "TEA"}));
}
