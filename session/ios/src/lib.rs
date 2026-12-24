//! One development app on an exclusively leased simulator (LLP 1172.025 A2a, A7).
#![forbid(unsafe_code)]
use exact_apple_tool::build::resident::{Publication, Resident};
use exact_diag::{ids, Applicability, Fix};
use exact_session_host::{
    About, Answer, Answered, BuildInput, CapabilityInfo, Diagnostic, Host, JournalDisposition,
    JournalReceipt, Record, Revisions, Ticket,
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::{BufReader, ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
mod carrier;
#[cfg(test)]
mod control_session_tests;
mod design;
mod edit;
mod pool;
mod replay;
#[cfg(test)]
use exact_apple_tool::simulator::Simulator;
pub struct Ios {
    about: About,
    device: Option<pool::Device>,
    product: Publication,
    active: Option<Publication>,
    open_reused: Option<bool>,
    live: bool,
    reinstalled: bool,
    retiring: Option<(String, i32)>,
    journal: Vec<replay::Entry>,
    edits: Vec<replay::CheckpointEdit>,
    draft_key: String,
    carrier: Option<carrier::Carrier>,
    call_cursor: carrier::Exchange,
    kept_publications: Vec<KeptPublication>,
    restored_capabilities: BTreeMap<Ticket, (CapabilityInfo, CapabilityInfo)>,
    compiler_inputs: edit::CompilerInputs,
    source: Option<String>,
    design: Option<String>,
    pid: i32,
    stream: Option<BufReader<UnixStream>>,
    socket: PathBuf,
    lease: PathBuf,
    witness: PathBuf,
    candidate_number: u64,
    at: Revisions,
    seed: String,
    started_seed: String,
    #[cfg(test)]
    presentation: Value,
    #[cfg(test)]
    edit_work: std::collections::BTreeMap<String, u64>,
}

#[derive(Clone)]
struct KeptPublication {
    point: usize,
    wire: Value,
    input: BuildInput,
    applied_revision: u64,
}

/// Resident iOS launches use scoped candidate replay so failed reopens never disturb the
/// live simulator process.
pub struct ResidentIos(Ios);

impl ResidentIos {
    pub fn into_inner(self) -> Ios {
        self.0
    }
}

impl From<Box<ResidentIos>> for exact_session_host::Launched {
    fn from(host: Box<ResidentIos>) -> Self {
        Self::Scoped(Box::new(host.0))
    }
}

fn refused(message: impl ToString) -> Box<Diagnostic> {
    let fix = Fix::command("Check iOS", Applicability::None, ["exact", "help", "open"]);
    Box::new(Diagnostic::new(ids::CLI_INTERNAL, message.to_string()).fix(fix))
}
fn listener_disconnected(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::BrokenPipe
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
            | ErrorKind::UnexpectedEof
    )
}
fn exchange_line(
    stream: &mut Option<BufReader<UnixStream>>,
    wire: &Value,
) -> Result<Vec<u8>, Box<Diagnostic>> {
    let listener = stream
        .as_mut()
        .ok_or_else(|| refused("iOS host is closed; launch a new host"))?;
    let mut line = Vec::new();
    let reply = writeln!(listener.get_mut(), "{wire}")
        .and_then(|()| exact_session_host::read_reply(listener, &mut line));
    if let Err(error) = reply {
        // A reply left unread would answer the next request.
        *stream = None;
        return Err(refused(error));
    }
    if line.last() != Some(&b'\n') {
        *stream = None;
        return Err(refused(
            "the iOS listener closed before completing its reply",
        ));
    }
    Ok(line)
}
fn checked<T, E: ToString>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}
fn socket_path(session: &str) -> PathBuf {
    PathBuf::from(format!(
        "/tmp/ex3-ios-{session}-{}-{}.sock",
        std::process::id(),
        exact_session_host::lease::now_ms()
    ))
}
/// An integration test's simulator, acquired before any publication is prepared.
#[doc(hidden)]
pub struct IsolatedSimulator(pool::Device);

impl IsolatedSimulator {
    pub fn create(
        root: &Path,
        session: &str,
        app: &Path,
        identifier: &str,
    ) -> Result<Self, String> {
        let holder = exact_session_host::lease::Holder::current(session, app)?;
        pool::Device::lease_isolated(root, holder, identifier, |_| Ok(())).map(Self)
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn launch(self, session: &str, app: &Path, root: &Path) -> Result<Ios, String> {
        Ios::launch_with_device(
            session,
            app,
            root,
            exact_session::CarrierStarts::default(),
            || socket_path(session),
            |_, _, _| Ok(self.0),
        )
    }
}

impl Ios {
    pub fn launch_at(app: &Path, dir: &Path) -> Result<ResidentIos, String> {
        let parent = dir
            .parent()
            .ok_or("the iOS copy needs a session directory")?;
        let id = parent
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("the session needs a name")?;
        Self::launch(id, app, dir).map(ResidentIos)
    }
    /// Launch the app. Output and the lease live under `root/session`.
    pub fn launch(session: &str, app: &Path, root: &Path) -> Result<Self, String> {
        Self::launch_on(
            session,
            app,
            root,
            false,
            exact_session::CarrierStarts::default(),
            || socket_path(session),
        )
    }
    /// Admitted plans with app sources select the calling engine and the session carrier.
    fn launch_on(
        session: &str,
        app: &Path,
        root: &Path,
        disposable_device: bool,
        starts_seen: exact_session::CarrierStarts,
        endpoint: impl FnOnce() -> PathBuf,
    ) -> Result<Self, String> {
        Self::launch_with_device(
            session,
            app,
            root,
            starts_seen,
            endpoint,
            |holder, identifier, stage| {
                pool::Device::lease(holder, identifier, disposable_device, stage)
            },
        )
    }
    fn launch_with_device(
        session: &str,
        app: &Path,
        root: &Path,
        starts_seen: exact_session::CarrierStarts,
        endpoint: impl FnOnce() -> PathBuf,
        lease_device: impl FnOnce(
            exact_session_host::lease::Holder,
            &str,
            &mut dyn FnMut(&str) -> Result<(), String>,
        ) -> Result<pool::Device, String>,
    ) -> Result<Self, String> {
        exact_session_host::stage::advance(root, "bundle assembly")?;
        let worker = checked(Resident::preflight(session, app))?;
        let compiler_inputs = edit::CompilerInputs::read(app)?;
        let carrier = worker.map(|program| {
            let starts = Box::new(move || std::process::Command::new(&program));
            carrier::Carrier::new(starts, starts_seen)
        });
        let out = root.join(session);
        let lease = out.join("lease.json");
        let holder = exact_session_host::lease::Holder::current(session, app)?;
        let mut draft_key = [0; 32];
        checked(
            fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut draft_key)),
        )?;
        let draft_key = draft_key.iter().map(|byte| format!("{byte:02x}")).collect();
        let product = checked(Resident::launch_with(session, &out, app, false, |name| {
            exact_session_host::stage::advance(root, name).map_err(Into::into)
        }))?;
        compiler_inputs.check(&out.join("source"))?;
        let setup = (|| {
            exact_session_host::stage::advance(root, "simulator lease")?;
            let mut device = lease_device(holder, &product.identifier, &mut |name| {
                exact_session_host::stage::advance(root, name)
            })?;
            exact_apple_tool::simulator::record_lease(&lease, session, Some(&device.id))?;
            let socket = endpoint();
            if socket.exists() {
                let path = socket.display();
                return Err(format!("socket {path} already exists; inspect its lease"));
            }
            exact_session_host::stage::advance(root, "install")?;
            checked(device.install(&product))?;
            Ok((device, socket, exact_session_host::revision(app)?))
        })();
        let (device, socket, design) = setup.inspect_err(|_| {
            let _ = fs::remove_file(&lease);
        })?;
        let mut host = Self {
            about: About {
                design,
                host: "ios".into(),
                platform: Some("ios".into()),
                refuses: vec!["select".into()],
            },
            device: Some(device),
            product,
            active: None,
            open_reused: None,
            live: false,
            reinstalled: false,
            retiring: None,
            journal: vec![],
            edits: vec![],
            draft_key,
            carrier,
            call_cursor: Default::default(),
            kept_publications: vec![],
            restored_capabilities: BTreeMap::new(),
            compiler_inputs,
            source: None,
            design: None,
            pid: 0,
            stream: None,
            socket,
            lease: lease.clone(),
            witness: lease.with_file_name("witness"),
            candidate_number: 0,
            at: Revisions::default(),
            seed: String::new(),
            started_seed: String::new(),
            #[cfg(test)]
            presentation: Value::Null,
            #[cfg(test)]
            edit_work: Default::default(),
        };
        exact_session_host::stage::advance(root, "launch")?;
        host.start()?;
        Ok(host)
    }
    fn start(&mut self) -> Result<(), String> {
        self.start_with(&self.seed.clone())
    }
    fn arguments<'a>(
        seed: &'a str,
        witness: &'a Path,
        socket: &'a Path,
        draft_key: &'a str,
    ) -> Result<[&'a str; 8], String> {
        Ok([
            "--host-seed",
            seed,
            "--host-witness",
            witness.to_str().ok_or("witness path is not UTF-8")?,
            "--host-socket",
            socket.to_str().ok_or("socket is not UTF-8")?,
            "--host-draft-key",
            draft_key,
        ])
    }
    #[cfg(test)]
    fn count_edit_work(&mut self, kind: &str, count: u64) {
        if self.seed.starts_with("count-style-replay") {
            *self.edit_work.entry(kind.into()).or_default() += count;
        }
    }
    fn start_with(&mut self, seed: &str) -> Result<(), String> {
        self.seed = seed.into();
        #[cfg(test)]
        self.count_edit_work("starts", 1);
        let product = self.active.as_ref().unwrap_or(&self.product);
        let base = Self::arguments(seed, &self.witness, &self.socket, &self.draft_key)?;
        #[cfg(test)]
        let counted = [base.as_slice(), &["--navigation-walk", "count"]].concat();
        #[cfg(test)]
        let applier = [base.as_slice(), &["--applier-seed", seed]].concat();
        let arguments = &base[..];
        #[cfg(test)]
        let arguments = if seed.starts_with("count-style-replay") {
            &counted[..]
        } else if matches!(
            seed,
            "measure-caltrain-home-hidden-bar" | "measure-caltrain-home-automatic-insets"
        ) {
            &applier[..]
        } else {
            arguments
        };
        self.pid = checked(
            self.device
                .as_mut()
                .ok_or("device closed")?
                .start(product, arguments),
        )?;
        let until = Instant::now() + Duration::from_secs(30);
        let stream = loop {
            match UnixStream::connect(&self.socket) {
                Ok(s) => break s,
                Err(e) if Instant::now() >= until => {
                    return Err(format!("listener did not connect: {e}; inspect the log"))
                }
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        checked(stream.set_read_timeout(Some(Duration::from_secs(15))))?;
        checked(stream.set_write_timeout(Some(Duration::from_secs(15))))?;
        self.stream = Some(BufReader::new(stream));
        self.call_cursor = Default::default();
        self.started_seed = seed.into();
        Ok(())
    }
    fn exchange(&mut self, record: &Record) -> Result<Answered, Box<Diagnostic>> {
        self.exchange_wire(&serde_json::to_value(record).map_err(refused)?)
    }
    fn exchange_wire(&mut self, wire: &Value) -> Result<Answered, Box<Diagnostic>> {
        self.exchange_wire_captured(wire).map(|(answer, _)| answer)
    }
    fn exchange_wire_captured(
        &mut self,
        wire: &Value,
    ) -> Result<(Answered, Option<bool>), Box<Diagnostic>> {
        #[cfg(test)]
        if self.seed.starts_with("count-style-replay") {
            self.count_edit_work("records", 1);
            self.count_edit_work("requests-bytes", wire.to_string().len() as u64 + 1);
        }
        let line = exchange_line(&mut self.stream, wire)?;
        #[cfg(test)]
        self.count_edit_work("replies-bytes", line.len() as u64);
        let reply: Value = serde_json::from_slice(&line).map_err(refused)?;
        let captured = reply["secureType"].as_bool();
        Ok((self.answer_wire(wire, reply)?, captured))
    }
    fn answer_wire(&mut self, wire: &Value, value: Value) -> Result<Answered, Box<Diagnostic>> {
        #[cfg(test)]
        {
            self.presentation = if self.seed.starts_with("measure-caltrain-home") {
                value["canvasWork"].clone()
            } else {
                value["platformNodes"].clone()
            };
            if let Some(work) = value["editWork"].as_object() {
                for (kind, count) in work {
                    let count = count.as_u64().unwrap();
                    if kind == "open-publication-attempts" {
                        *self.edit_work.entry(kind.clone()).or_default() += count;
                    } else {
                        self.count_edit_work(kind, count);
                    }
                }
            }
        }
        if let Some(error) = value["frameRefusal"]
            .as_str()
            .or_else(|| value["inputRefusal"].as_str())
        {
            let id = if value["missingInput"] == true {
                ids::SESSION_NO_TARGET
            } else {
                ids::SESSION_REFUSED
            };
            return Err(Box::new(Diagnostic::new(id, error)));
        }
        if let Some(error) = value["error"].as_str() {
            if wire.get("texts").is_some() {
                return Err(Box::new(Diagnostic::new(ids::SESSION_REFUSED, error).fix(
                    Fix::command(
                        "Show visible content",
                        Applicability::None,
                        ["exact", "show", "ios"],
                    ),
                )));
            }
            return Err(refused(error));
        }
        self.at = serde_json::from_value(value["at"].clone()).map_err(refused)?;
        let answer: Result<Answered, String> =
            serde_json::from_value(value["result"].clone()).map_err(refused)?;
        let answer = answer.map_err(refused)?;
        if matches!(&answer, Answered::Texts(texts) if serde_json::to_value(texts).ok().as_ref() != Some(&value["platformTexts"]))
        {
            return Err(refused("platform-tree: texts bypassed the platform tree"));
        }
        if matches!(&answer, Answered::Style(style) if serde_json::to_value(style).ok().as_ref() != Some(&value["platformStyle"]))
        {
            return Err(refused("platform-colour: Style bypassed the UIKit object"));
        }
        Ok(answer)
    }
    fn verify_previous(&mut self, identifier: &str, pid: i32, at: Revisions) -> Result<(), String> {
        let wire = serde_json::to_value(Record::Revisions).map_err(|e| e.to_string())?;
        let stream = self
            .stream
            .as_mut()
            .ok_or("the previous listener is closed")?;
        writeln!(stream.get_mut(), "{wire}").map_err(|e| e.to_string())?;
        let mut line = Vec::new();
        stream
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|e| e.to_string())?;
        let probe = exact_session_host::read_reply(stream, &mut line);
        stream
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(15)))
            .map_err(|e| e.to_string())?;
        let foregrounded = match probe {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                // UIKit can suspend an app while the simulator presents the candidate.
                let arguments = Self::arguments(
                    &self.started_seed,
                    &self.witness,
                    &self.socket,
                    &self.draft_key,
                )?;
                self.device
                    .as_mut()
                    .ok_or("device closed")?
                    .foreground(identifier, pid, &arguments)?;
                // Read the reply already requested on this stream.
                exact_session_host::read_reply(stream, &mut line).map_err(|e| e.to_string())?;
                true
            }
            result => {
                result.map_err(|e| e.to_string())?;
                false
            }
        };
        let value: Value = serde_json::from_slice(&line).map_err(|e| e.to_string())?;
        let background = value["background"]
            .as_bool()
            .ok_or("the previous listener did not report its application state")?;
        let answer = self.answer_wire(&wire, value);
        if matches!(answer, Ok(Answered::Revisions)) && background && !foregrounded {
            // A background listener can answer briefly before UIKit suspends it.
            let arguments = Self::arguments(
                &self.started_seed,
                &self.witness,
                &self.socket,
                &self.draft_key,
            )?;
            self.device
                .as_mut()
                .ok_or("device closed")?
                .foreground(identifier, pid, &arguments)?;
        }
        match answer {
            Ok(Answered::Revisions) if self.at == at => Ok(()),
            Ok(answer) => Err(format!(
                "listener reached {:?} and {answer:?}, expected {at:?}",
                self.at
            )),
            Err(error) => Err(error.message),
        }
    }
    fn stop(&mut self) -> Result<(), String> {
        if self.pid != 0 {
            self.device
                .as_mut()
                .ok_or("device closed")?
                .stop(self.pid)?;
        }
        if let Some(carrier) = self.carrier.as_mut() {
            carrier.retire();
        }
        self.pid = 0;
        self.stream = None;
        self.at = Revisions::default();
        Ok(())
    }
    #[cfg(test)]
    fn restart(&mut self, edited: Option<Publication>) -> Result<Answered, String> {
        self.stop()?;
        self.reinstall(edited)
    }
    fn reinstall(&mut self, edited: Option<Publication>) -> Result<Answered, String> {
        self.finish_retirement()?;
        let device = self.device.as_mut().ok_or("device closed")?;
        match fs::remove_file(&self.socket) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        let active = self.active.as_ref().unwrap_or(&self.product);
        device.ensure_uninstalled(&active.identifier, 0)?;
        checked(device.install(edited.as_ref().unwrap_or(&self.product)))?;
        let previous = std::mem::replace(&mut self.active, edited);
        let launch_witness = self.lease.with_file_name("witness");
        if self.witness != launch_witness {
            remove_witness(&std::mem::replace(&mut self.witness, launch_witness));
        }
        let previous_open = self.open_reused.take();
        if let Err(error) = self.start() {
            self.open_reused = previous_open;
            self.active = previous;
            return Err(error);
        }
        self.reinstalled = true;
        Ok(Answered::Relaunched)
    }
    fn close(&mut self) -> Result<Answered, String> {
        self.stream = None;
        if let Some(carrier) = self.carrier.as_mut() {
            carrier.retire();
        }
        let mut device = self.device.take().ok_or("device already closed")?;
        let deleted = checked(device.delete());
        if deleted.is_err() && !device.is_closed() {
            self.device = Some(device);
            return Err(deleted.unwrap_err());
        }
        let lease_removed = match fs::remove_file(&self.lease) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
        let _ = fs::remove_file(&self.socket);
        deleted?;
        lease_removed?;
        Ok(Answered::Closed)
    }
    pub fn device_id(&self) -> Option<&str> {
        self.device.as_ref().map(|d| d.id.as_str())
    }

    fn publication(&self) -> &Publication {
        self.active.as_ref().unwrap_or(&self.product)
    }

    fn why_build(&self) -> Result<Answered, Box<Diagnostic>> {
        let refusal = |message: &str| {
            Box::new(
                Diagnostic::new(ids::SESSION_WHY_UNANSWERED, message).fix(Fix::command(
                    "Read how to reopen the host",
                    Applicability::None,
                    ["exact", "help", "reopen"],
                )),
            )
        };
        if self.stream.is_none() {
            return Err(refusal(
                "The iOS publication is unavailable; reopen the host",
            ));
        }
        let mut record = self.publication().build().clone();
        if let Some(name) = self
            .lease
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .filter(|name| name.starts_with("ios#"))
        {
            record.target = format!("{name}/publication");
        }
        if let Some(publication) = &mut record.publication {
            publication.open_reused = self.open_reused;
            publication.reinstalled = self.reinstalled;
            if let Some(kept) = self.kept_publications.last() {
                publication.plan_replaced_in_place = Some(kept.input.clone());
                publication.live_plan_revision = Some(kept.applied_revision);
            }
        }
        Ok(Answered::Build(record))
    }
}
fn remove_witness(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(path.with_extension("images.json"));
}
impl Host for Ios {
    fn about(&self) -> &About {
        &self.about
    }
    fn send(&mut self, record: Record) -> Answer {
        self.send_journaled(record).answer
    }

    fn send_journaled(&mut self, record: Record) -> JournalReceipt {
        let mut disposition = JournalDisposition::Keep;
        let result = if self.device.is_none() {
            Err(refused("iOS host is closed; launch a new host"))
        } else {
            match record {
                Record::Clock { .. }
                | Record::Relaunch
                | Record::SetStyle { .. }
                | Record::SetToken { .. }
                    if self.live =>
                {
                    Err(refused(
                        "Close the live iOS host and reopen without --live.",
                    ))
                }
                Record::Build => self.why_build(),
                Record::Relaunch => self.relaunch().map_err(refused),
                Record::ReplayDrafts => {
                    Err(refused("replay drafts are private to candidate validation"))
                }
                Record::SetToken { .. } => self.edit_token(record),
                Record::SetStyle { .. } => self.edit_style(record, None, |_, answer, _| Ok(answer)),
                Record::Close => self.close().map_err(refused),
                _ => self.record_with_calls(record, &mut disposition),
            }
        };
        if result.is_err() && disposition != JournalDisposition::SecureType {
            disposition = JournalDisposition::Omit;
        }
        JournalReceipt {
            answer: Answer {
                at: self.at,
                result,
            },
            disposition,
        }
    }
}
impl Drop for Ios {
    fn drop(&mut self) {
        if self.device.is_some() {
            let _ = self.close();
        }
    }
}

#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod resident_tests;
#[cfg(test)]
#[path = "../tests/support/seeds.rs"]
mod tests;
#[cfg(test)]
mod typed_tests;

#[cfg(test)]
mod exchange_tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn a_late_reply_does_not_answer_the_next_request() {
        let socket = std::env::temp_dir().join(format!("ex3-ios-late-{}.sock", std::process::id()));
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let mut peer = BufReader::new(listener.accept().unwrap().0);
            let mut line = vec![];
            while exact_session_host::read_reply(&mut peer, &mut line).unwrap_or(0) != 0 {
                let request: Value = serde_json::from_slice(&line).unwrap();
                if request["n"] == 1 {
                    std::thread::sleep(Duration::from_millis(300));
                }
                if writeln!(peer.get_mut(), "{{\"n\":{}}}", request["n"]).is_err() {
                    break;
                }
                line.clear();
            }
        });
        let client = UnixStream::connect(&socket).unwrap();
        client
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut stream = Some(BufReader::new(client));

        let first = exchange_line(&mut stream, &serde_json::json!({"n": 1}));
        assert!(first.is_err(), "the first request did not time out");
        std::thread::sleep(Duration::from_millis(400));
        let second = exchange_line(&mut stream, &serde_json::json!({"n": 2}))
            .map(|line| String::from_utf8(line).unwrap());
        match second {
            Ok(reply) => panic!("the second request read {reply:?}"),
            Err(error) => assert!(error.message.contains("host is closed"), "{error:?}"),
        }
        drop(stream);
        server.join().unwrap();
        fs::remove_file(socket).unwrap();
    }
}
