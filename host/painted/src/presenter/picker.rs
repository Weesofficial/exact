//! File selection and export (LLP 1069.002, LLP 1069.010, LLP 1173 D1).
//! Windows hands dialogs to its window thread; Linux's document pickers ask
//! the desktop portal. Linux's file input and export refuse outside the agent.
//! The agent holds all these calls for an explicit answer. File inputs copy
//! into `app:/tmp/picked/`; Windows and agent selections are borrowed, while
//! Android's staged copies belong to the import and are removed afterwards.
//! Notifications have no centre here either: refused, or listed for the
//! agent. On a host with a shell (Android) the platform has every one of
//! these, and the channel to it (`requests.rs`, LLP 1115.001 D5) carries
//! file inputs as cache copies; the remaining refusals name the missing request.
use super::*;
use exact_runner::picker_support as support;
use exact_runner::ControlValue;

pub(crate) mod share;

#[derive(Clone, serde::Deserialize)]
struct PickedSource {
    path: PathBuf,
    name: String,
    #[serde(rename = "type")]
    mime: Option<String>,
    #[serde(default)]
    extension: Option<String>,
    #[serde(default)]
    converted: bool,
    /// Android's MIME for the display name's suffix, separate from the provider's type.
    #[serde(default, rename = "name_type")]
    name_mime: Option<String>,
    /// The Android chooser's MIME mapping for the input's extension tokens.
    #[serde(default)]
    extensions: std::collections::BTreeMap<String, String>,
}

#[derive(serde::Deserialize)]
struct AgentFile {
    name: String,
    bytes: String,
}

pub(super) type Inbox = std::sync::Arc<std::sync::Mutex<Vec<(u32, Result<Copies, String>)>>>;

pub(super) struct Copies(Vec<exact_runner::Picked>);

impl Drop for Copies {
    fn drop(&mut self) {
        for file in &self.0 {
            if let Some(path) = crate::picker::resolve(&file.path) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

struct Import {
    sources: Vec<PickedSource>,
    targets: Result<Vec<(String, String)>, String>,
    remove_sources: bool,
}

impl Import {
    fn run(&self) -> Result<Copies, String> {
        let targets = self.targets.as_ref().map_err(Clone::clone)?;
        let mut files = Copies(Vec::new());
        for (source, (path, mime)) in self.sources.iter().zip(targets) {
            let mut file = crate::picker::copy_in(&source.path, path, mime)?;
            file.name = source.name.clone();
            files.0.push(file);
        }
        Ok(files)
    }
}

impl Drop for Import {
    fn drop(&mut self) {
        if !self.remove_sources {
            return;
        }
        for source in &self.sources {
            let _ = std::fs::remove_file(&source.path);
            if let Some(dir) = source.path.parent().filter(|dir| {
                dir.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("exact-picked-"))
            }) {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
}

impl<D: DataSource> Presenter<D> {
    /// `showPicker(id)`, from an action or a press on a visible file input.
    pub(crate) fn show_picker(&mut self, id: &str) {
        if self.has_shell() && !self.agent {
            if let Some(picker) = self.host.runner().picker(id) {
                self.request_files(picker);
            } else {
                self.host
                    .log(format!("picker: refused: no file input with id {id:?}"));
            }
            return;
        }
        if self.agent || crate::picker::agent() {
            let request = format!(
                "{{\"op\":\"showPicker\",\"id\":{}}}",
                serde_json::Value::from(id)
            );
            let _ = self.host.answer_hold(&request);
            self.dirty = true;
            return;
        }
        if self.requests.file_dialogs {
            if let Some(input) = self.host.runner().picker(id) {
                let picker = exact_runner::file_pickers::Picker {
                    kind: exact_runner::file_pickers::Kind::Open,
                    id: id.into(),
                    multiple: input.multiple,
                    suggested_name: String::new(),
                    start_in: None,
                };
                self.queue_file_dialog(
                    file_dialog::FileDialog {
                        command: "picker",
                        picker,
                        types: Vec::new(),
                    },
                    input.view,
                    file_dialog::Route::Import,
                );
            } else {
                self.host
                    .log(format!("picker: refused: no file input with id {id:?}"));
            }
            return;
        }
        self.host.log("picker: refused: unavailable");
        self.not_carried("showPicker", "unavailable");
        if let Some(view) = self.host.runner().picker(id).map(|p| p.view) {
            self.deliver_picker(view, Event::Cancel);
        }
    }

    /// The agent's answer to a held picker, after the runner consumed it:
    /// `request` is the driver's line (its value never journalled), `reply`
    /// the runner's.
    pub(crate) fn answer_picker(&mut self, request: &str, reply: &str) {
        let r: serde_json::Value = serde_json::from_str(reply).unwrap_or_default();
        if r["capability"] != "pick" {
            return;
        }
        let Some(view) = r["node"].as_u64().map(|n| n as ViewId) else {
            return;
        };
        if r["answered"] == "cancel" {
            self.deliver_picker(view, Event::Cancel);
            return;
        }
        let q: serde_json::Value = serde_json::from_str(request).unwrap_or_default();
        let value = q["text"].as_str().unwrap_or("");
        let paths = support::answer_paths(value)
            .into_iter()
            .map(|path| {
                let windows = path.starts_with(r"\\")
                    || matches!(path.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic());
                let separators: &[_] = if windows { &['/', '\\'] } else { &['/'] };
                let name = path
                    .rsplit(separators)
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let path = PathBuf::from(path);
                PickedSource {
                    path,
                    name,
                    mime: None,
                    extension: None,
                    converted: false,
                    name_mime: None,
                    extensions: Default::default(),
                }
            })
            .collect::<Vec<_>>();
        let host = if self.has_shell() { "Android" } else { "Linux" };
        let result = match q.get("files") {
            Some(files) => serde_json::from_value::<Vec<AgentFile>>(files.clone())
                .map_err(|e| format!("invalid picker files: {e}"))
                .and_then(|files| self.copy_agent_files(view, &paths, host, &files)),
            None => self.copy_picked(view, &paths, host),
        };
        self.finish_files(view, result);
    }

    fn copy_agent_files(
        &mut self,
        view: ViewId,
        sources: &[PickedSource],
        host: &str,
        files: &[AgentFile],
    ) -> Result<Copies, String> {
        use base64::Engine;
        if files.len() != sources.len()
            || files
                .iter()
                .zip(sources)
                .any(|(file, source)| file.name != source.name)
        {
            return Err("picker files do not match the answered paths".into());
        }
        let targets = self.picked_targets(view, sources, host)?;
        let mut copies = Copies(Vec::new());
        for (file, (path, mime)) in files.iter().zip(targets) {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&file.bytes)
                .map_err(|e| format!("invalid picker bytes: {e}"))?;
            copies.0.push(crate::picker::copy_in_with(
                std::path::Path::new(&file.name),
                &path,
                &mime,
                |_, to| std::fs::write(to, &bytes).map(|()| bytes.len() as u64),
            )?);
        }
        Ok(copies)
    }

    /// Import work owns the staging paths, even if the input goes away before it completes.
    pub(super) fn files_chosen(
        &mut self,
        request: u32,
        view: Option<ViewId>,
        answer: Option<&str>,
    ) {
        self.import_files(request, view, answer, true, "Android");
    }

    fn import_files(
        &mut self,
        request: u32,
        view: Option<ViewId>,
        answer: Option<&str>,
        remove_sources: bool,
        host: &str,
    ) {
        let view = view.filter(|view| self.is_file_input(*view));
        let sources = match answer {
            None => Ok(Vec::new()),
            Some(text) => serde_json::from_str::<Option<Vec<PickedSource>>>(text)
                .map(Option::unwrap_or_default)
                .map_err(|_| text.to_owned()),
        };
        let mut sources = match sources {
            Ok(sources) if !sources.is_empty() => sources,
            result => {
                if let Some(view) = view {
                    self.finish_files(view, result.map(|_| Copies(Vec::new())));
                }
                return;
            }
        };
        for (index, source) in sources.iter_mut().enumerate() {
            let leaf = source
                .name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .replace('\0', "");
            source.name = if leaf.trim().is_empty() || matches!(leaf.as_str(), "." | "..") {
                format!("file-{index}")
            } else {
                leaf
            };
        }
        let targets = view.map_or_else(
            || Ok(Vec::new()),
            |view| self.picked_targets(view, &sources, host),
        );
        let job = Import {
            sources,
            targets,
            remove_sources,
        };
        self.requests
            .waiting
            .insert(request, super::requests::Waiting::Files(view));
        self.requests.importing.insert(request);
        let (inbox, wake) = (self.requests.files.clone(), self.executor.waker());
        let started = std::thread::Builder::new()
            .name("exact-file-import".into())
            .spawn(move || {
                let result = job.run();
                drop(job);
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((request, result));
                wake();
            });
        if let Err(error) = started {
            self.requests.waiting.remove(&request);
            self.requests.importing.remove(&request);
            if let Some(view) = view {
                self.finish_files(view, Err(error.to_string()));
            }
        }
    }

    pub(super) fn borrowed_files_chosen(
        &mut self,
        request: u32,
        view: ViewId,
        paths: Vec<PathBuf>,
    ) {
        let sources: Vec<_> = paths
            .iter()
            .filter_map(|path| {
                let Some(path) = path.to_str() else {
                    self.host.log("picker: refused: a chosen path is not Unicode");
                    return None;
                };
                Some(serde_json::json!({
                    "path": path, "name": std::path::Path::new(path).file_name().unwrap_or_default().to_str().unwrap(),
                }))
            })
            .collect();
        self.import_files(
            request,
            Some(view),
            Some(&serde_json::to_string(&sources).unwrap()),
            false,
            "Windows",
        );
    }

    pub(super) fn finish_file_imports(&mut self) {
        let done = std::mem::take(
            &mut *self
                .requests
                .files
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for (request, result) in done {
            self.requests.importing.remove(&request);
            if let Some(super::requests::Waiting::Files(Some(view))) =
                self.requests.waiting.remove(&request)
            {
                self.finish_files(view, result);
            }
        }
    }

    fn is_file_input(&self, view: ViewId) -> bool {
        self.host.kernel().node(view).is_some_and(|node| {
            node.node_type == exact_kernel::NodeType::Control
                && node.props.str(PropId::Type) == Some("file")
        })
    }

    fn finish_files(&mut self, view: ViewId, result: Result<Copies, String>) {
        if !self.is_file_input(view) {
            return;
        }
        let event = match result {
            Ok(mut files) if !files.0.is_empty() => {
                let event = Event::Change(ControlValue::Files(files.0.clone()));
                let event = event.acted(self.host.in_act());
                let now = self.host.now();
                let advanced = self.host.runner_mut().dispatch_at_with_receipt(
                    view,
                    event,
                    now,
                    move |committed| {
                        if matches!(committed, exact_runner::InputCommit::Committed { .. }) {
                            files.0.clear();
                        }
                    },
                );
                if let Some(error) = self.host.advanced(advanced).0 {
                    eprintln!("exact: {error}");
                }
                self.dirty = true;
                if let Some(error) = self.after_commit() {
                    eprintln!("exact: {error}");
                }
                return;
            }
            Ok(_) => {
                self.host.log("picker: cancelled");
                Event::Cancel
            }
            Err(reason) => {
                self.host.log(format!("picker: refused: {reason}"));
                Event::Cancel
            }
        };
        self.deliver_picker(view, event);
    }

    fn copy_picked(
        &mut self,
        view: ViewId,
        sources: &[PickedSource],
        host: &str,
    ) -> Result<Copies, String> {
        let targets = self.picked_targets(view, sources, host);
        let job = Import {
            sources: sources.to_vec(),
            targets,
            remove_sources: false,
        };
        job.run()
    }

    /// Mint app paths and validate metadata before starting a native import.
    fn picked_targets(
        &mut self,
        view: ViewId,
        sources: &[PickedSource],
        host: &str,
    ) -> Result<Vec<(String, String)>, String> {
        if !self.is_file_input(view) {
            return Err("the file input is gone".into());
        }
        let accept: Vec<String> = self
            .host
            .kernel()
            .node(view)
            .and_then(|n| n.props.str(PropId::Accept).map(str::to_owned))
            .unwrap_or_default()
            .split(',')
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        sources
            .iter()
            .map(|source| {
                let name = &source.name;
                let mime = source
                    .mime
                    .as_deref()
                    .filter(|mime| !mime.is_empty())
                    .unwrap_or_else(|| support::mime_for(name));
                let resolved: Vec<String> = accept
                    .iter()
                    .map(|token| {
                        source
                            .extensions
                            .get(token)
                            .filter(|_| token.starts_with('.'))
                            .unwrap_or(token)
                            .clone()
                    })
                    .collect();
                let delivered = support::delivered_type(mime, &resolved);
                // Conversion keeps the provider's HEIC name; validate the JPEG copy's suffix.
                let checked_name = if source.converted {
                    source
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(name)
                } else {
                    name
                };
                let suffix_mime = if source.converted {
                    support::mime_for(checked_name)
                } else {
                    source
                        .name_mime
                        .as_deref()
                        .unwrap_or_else(|| support::mime_for(name))
                };
                let mime_fallback = !checked_name.contains('.') || suffix_mime == delivered;
                if !support::accepts(&accept, checked_name, delivered)
                    && !(mime_fallback && support::accepts(&resolved, checked_name, delivered))
                {
                    return Err(format!(
                        "{name} ({mime}) is not among accept=\"{}\"",
                        accept.join(",")
                    ));
                }
                if delivered != mime {
                    return Err(format!("{mime} to JPEG is unavailable on {host}"));
                }
                let extension = source
                    .extension
                    .as_deref()
                    .filter(|e| {
                        !e.is_empty()
                            && e.len() <= 8
                            && e.bytes().all(|b| b.is_ascii_alphanumeric())
                    })
                    .map_or_else(|| support::extension_for(name, mime), str::to_owned);
                let path_name = format!("picked.{extension}");
                Ok((
                    self.host.runner_mut().picked_path(&path_name),
                    mime.to_owned(),
                ))
            })
            .collect()
    }

    /// `saveFile`: the runner's rule, then a dialog where the window provides one.
    pub(crate) fn save_file(&mut self, args: &[exact_plan::Value]) {
        use exact_runner::save_file::{arm, Arm, SaveFile};
        let request = SaveFile::from_args(args);
        let agent = self.agent || crate::picker::agent();
        match arm(
            self.host.runner_mut(),
            request,
            agent,
            self.requests.file_dialogs,
        ) {
            Arm::Refused(reason, view) => {
                self.not_carried("saveFile", &reason);
                if let Some(view) = view {
                    self.deliver_picker(view, Event::Cancel);
                }
            }
            Arm::Present(save, view) => {
                let picker = exact_runner::file_pickers::Picker {
                    kind: exact_runner::file_pickers::Kind::Save,
                    id: save.id.clone(),
                    multiple: false,
                    suggested_name: save.suggested_name.clone(),
                    start_in: save.start_in.clone(),
                };
                self.queue_file_dialog(
                    file_dialog::FileDialog {
                        command: "saveFile",
                        picker,
                        types: Vec::new(),
                    },
                    view,
                    file_dialog::Route::Export(save),
                );
            }
            Arm::Held(_) => {}
        }
        self.dirty = true;
    }

    /// The agent's answer to a held export: copy the `app:/` file (or write
    /// the `text=`) to the driver's path and fire `change` with its name,
    /// or `cancel`.
    pub(crate) fn answer_save(&mut self, request: &str, reply: &str) {
        let r: serde_json::Value = serde_json::from_str(reply).unwrap_or_default();
        if r["capability"] != "export" {
            return;
        }
        let Some(view) = r["node"].as_u64().map(|n| n as ViewId) else {
            return;
        };
        if r["answered"] == "cancel" {
            self.host.log("saveFile: cancelled");
            self.deliver_picker(view, Event::Cancel);
            return;
        }
        let q: serde_json::Value = serde_json::from_str(request).unwrap_or_default();
        let to = std::path::PathBuf::from(q["text"].as_str().unwrap_or("").trim());
        self.save_chosen(
            view,
            &to,
            r["request"]["from"].as_str().unwrap_or(""),
            r["request"]["text"].as_str(),
        );
    }

    pub(super) fn save_chosen(
        &mut self,
        view: ViewId,
        to: &std::path::Path,
        from: &str,
        text: Option<&str>,
    ) {
        let copied = file_dialog::Export::open(from, text).and_then(|source| source.write(to));
        self.finish_save(view, to, copied);
    }

    pub(super) fn finish_save(
        &mut self,
        view: ViewId,
        to: &std::path::Path,
        copied: Result<(), String>,
    ) {
        match copied {
            Ok(_) => {
                self.host.log("saveFile: saved");
                let name = exact_runner::save_file::chosen_name(&to.to_string_lossy()).to_owned();
                self.deliver_picker(view, Event::Change(ControlValue::Text(name)));
            }
            Err(e) => {
                self.host.log(format!("saveFile: refused: {e}"));
                self.deliver_picker(view, Event::Cancel);
            }
        }
    }

    /// `showOpenFilePicker`, `showDirectoryPicker`, `showSaveFilePicker`
    /// (LLP 1069.010 D2): the runner's rule, then the window's dialog or
    /// the desktop portal's chooser on Linux.
    pub(crate) fn document_picker(&mut self, name: &str, args: &[exact_plan::Value]) {
        use exact_runner::file_pickers::{arm, Arm, Kind, Picker};
        let Some(kind) = Kind::of(name) else {
            return;
        };
        let request = Picker::from_args(kind, args);
        let agent = self.agent || crate::picker::agent();
        let portal = cfg!(target_os = "linux") && !self.has_shell();
        match arm(
            self.host.runner_mut(),
            kind,
            request,
            agent,
            portal || self.requests.file_dialogs,
        ) {
            Arm::Refused(reason, view) => {
                self.not_carried(name, &reason);
                if let Some(view) = view {
                    self.deliver_picker(view, Event::Cancel);
                }
            }
            Arm::Present(picker, view) if self.requests.file_dialogs => {
                let types = match kind {
                    Kind::Directory => Ok(Vec::new()),
                    _ => file_dialog::declared_types(&self.compat),
                };
                match types {
                    Ok(types) => self.queue_file_dialog(
                        file_dialog::FileDialog {
                            command: kind.command(),
                            picker,
                            types,
                        },
                        view,
                        file_dialog::Route::Document(kind),
                    ),
                    Err(reason) => {
                        self.host.log(format!("{name}: refused: {reason}"));
                        self.deliver_picker(view, Event::Cancel);
                    }
                }
            }
            #[cfg(unix)]
            Arm::Present(request, view) => {
                let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
                let folder = self.start_folder(name, request.start_in.as_deref());
                self.ask_portal(request, view, folder, address, crate::portal::TIMEOUT);
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// Where the chooser opens for `startIn` (LLP 1173 D2): a `doc:` handle's
    /// folder, or a well-known folder where `user-dirs.dirs` puts it. One
    /// that does not resolve is refused into the journal, and the chooser
    /// opens where the portal would.
    #[cfg(unix)]
    pub(crate) fn start_folder(
        &mut self,
        command: &str,
        start: Option<&str>,
    ) -> Option<std::path::PathBuf> {
        let start = start?;
        let (folder, why) = if start.starts_with(exact_data::documents::PREFIX) {
            let folder = exact_data::documents::folder(start, 0);
            (folder, "is not a document this session holds")
        } else {
            (
                exact_data::known_folders::linux(start),
                "is not a folder here",
            )
        };
        if folder.is_none() {
            self.host
                .log(format!("{command}: startIn: refused: {start} {why}"));
        }
        folder
    }

    /// Ask the portal on the session bus at `address` on a thread of its
    /// own, opening at `folder`; its outcome reaches the element at the
    /// next pump.
    #[cfg(unix)]
    pub(crate) fn ask_portal(
        &mut self,
        request: exact_runner::file_pickers::Picker,
        view: ViewId,
        folder: Option<std::path::PathBuf>,
        address: Option<String>,
        timeout: std::time::Duration,
    ) {
        let (inbox, wake) = (self.portal.clone(), self.executor.waker());
        let filters = if request.kind == exact_runner::file_pickers::Kind::Directory {
            Ok(Vec::new())
        } else {
            crate::portal::filters(&self.compat)
        };
        let kind = request.kind;
        let ask = {
            let mut asks = inbox.lock().unwrap_or_else(|e| e.into_inner());
            asks.next += 1;
            let ask = asks.next;
            asks.wanted.push((ask, view));
            ask
        };
        let asked = std::thread::Builder::new()
            .name("exact-portal".into())
            .spawn(move || {
                let outcome = match filters {
                    Ok(filters) => crate::portal::choose(
                        &request,
                        &filters,
                        folder.as_deref(),
                        address.as_deref(),
                        timeout,
                    ),
                    Err(reason) => crate::portal::Outcome::Refused(reason),
                };
                (inbox.lock().unwrap_or_else(|e| e.into_inner()))
                    .answered
                    .push((ask, kind, outcome));
                wake();
            });
        if let Err(e) = asked {
            let mut asks = self.portal.lock().unwrap_or_else(|e| e.into_inner());
            asks.wanted.retain(|(a, _)| *a != ask);
            drop(asks);
            self.host.log(format!("{}: refused: {e}", kind.command()));
            self.deliver_picker(view, Event::Cancel);
        }
    }

    /// The outcomes the portal has answered since the last turn, each to the
    /// element it was asked for while that element stands.
    pub(super) fn finish_portal_picks(&mut self) {
        let done: Vec<_> = {
            let mut asks = self.portal.lock().unwrap_or_else(|e| e.into_inner());
            let answered = std::mem::take(&mut asks.answered);
            (answered.into_iter())
                .filter_map(|(ask, kind, outcome)| {
                    let at = asks.wanted.iter().position(|(a, _)| *a == ask)?;
                    Some((asks.wanted.remove(at).1, kind, outcome))
                })
                .collect()
        };
        for (view, kind, outcome) in done {
            let name = kind.command();
            match outcome {
                crate::portal::Outcome::Chosen(paths) => {
                    self.documents_chosen(view, name, paths.iter().map(|p| p.as_path()))
                }
                crate::portal::Outcome::Cancelled => {
                    self.host.log(format!("{name}: cancelled"));
                    self.deliver_picker(view, Event::Cancel);
                }
                crate::portal::Outcome::Refused(reason) => {
                    self.host.log(format!("{name}: refused: {reason}"));
                    self.deliver_picker(view, Event::Cancel);
                }
            }
        }
    }

    /// The agent's answer to a held picker: each path minted as a handle
    /// the person chose (D1), one per line in `change`, or `cancel`.
    pub(crate) fn answer_document(&mut self, request: &str, reply: &str) {
        let r: serde_json::Value = serde_json::from_str(reply).unwrap_or_default();
        let name = match r["capability"].as_str() {
            Some("open-file") => "showOpenFilePicker",
            Some("open-directory") => "showDirectoryPicker",
            Some("save-file") => "showSaveFilePicker",
            _ => return,
        };
        let Some(view) = r["node"].as_u64().map(|n| n as ViewId) else {
            return;
        };
        if r["answered"] == "cancel" {
            self.host.log(format!("{name}: cancelled"));
            self.deliver_picker(view, Event::Cancel);
            return;
        }
        let q: serde_json::Value = serde_json::from_str(request).unwrap_or_default();
        let paths = exact_runner::file_pickers::answer_paths(q["text"].as_str().unwrap_or(""));
        self.documents_chosen(view, name, paths.into_iter().map(std::path::Path::new));
    }

    /// What the person chose for the picker `name` at `view`: each path
    /// minted as a handle (D1), one per line in `change`, or `cancel` when
    /// none mints.
    pub(super) fn documents_chosen<'p>(
        &mut self,
        view: ViewId,
        name: &str,
        paths: impl Iterator<Item = &'p std::path::Path>,
    ) {
        let docs: Vec<String> = paths
            .filter_map(|p| {
                if p.file_name().is_some_and(|file| file.to_str().is_none()) {
                    self.host
                        .log(format!("{name}: refused: a chosen filename is not Unicode"));
                    return None;
                }
                // Kept across launches where the app keeps documents (LLP 1069.010.000 D3).
                crate::kept::chosen(0, p).or_else(|| exact_data::documents::mint(p, 0))
            })
            .collect();
        if docs.is_empty() {
            self.host.log(format!("{name}: refused: nothing to open"));
            self.deliver_picker(view, Event::Cancel);
            return;
        }
        self.host.log(format!("{name}: chosen"));
        let value = ControlValue::Text(docs.join("\n"));
        self.deliver_picker(view, Event::Change(value));
    }

    /// `requestPermission(id, path, mode)` (LLP 1069.010.000 D7): the
    /// runner's rule, then `granted` at `id` for a document that resolves
    /// (the host owns no permission a person could withhold), else `denied`.
    pub(crate) fn request_permission(&mut self, args: &[exact_plan::Value]) {
        let arg = |i: usize| {
            args.get(i)
                .and_then(exact_plan::Value::as_str)
                .unwrap_or("")
        };
        let request = serde_json::json!({
            "command": "requestPermission", "id": arg(0), "path": arg(1), "mode": arg(2),
        });
        let ruling =
            exact_runner::file_pickers::request(self.host.runner_mut(), &request.to_string());
        let ruling: serde_json::Value = serde_json::from_str(&ruling).unwrap_or_default();
        self.dirty = true;
        let Some(view) = ruling["view"].as_u64() else {
            return;
        };
        let granted = exact_data::documents::resolve(arg(1), 0).is_ok();
        let answer = if granted { "granted" } else { "denied" };
        self.deliver_picker(
            view as ViewId,
            Event::Change(ControlValue::Text(answer.into())),
        );
    }

    /// Deliver a file opened by the desktop through the app's declared
    /// `open-file` change handler (LLP 1069.010 D1).
    pub fn open_document(&mut self, path: String) -> Result<(), String> {
        let runner = self.host.runner();
        let mut fields = runner
            .kernel()
            .find_by_test_id("open-file")
            .into_iter()
            .filter_map(|key| runner.kernel().node_by_key(key))
            .filter(|node| {
                runner
                    .handlers_of(node.id)
                    .contains(&exact_plan::EventKind::Change)
            });
        let view = match (fields.next(), fields.next()) {
            (Some(node), None) => node.id,
            (None, _) => return Err("open-file: no field with a change handler".into()),
            _ => return Err("open-file: more than one field has a change handler".into()),
        };
        let event = Event::Change(ControlValue::Text(path));
        let error = self.host.dispatch_at(view, event, self.host.now());
        self.dirty = true;
        let update = self.after_commit();
        error.or(update).map_or(Ok(()), Err)
    }

    pub(super) fn deliver_picker(&mut self, view: ViewId, event: Event) {
        if self.host.kernel().node(view).is_none() {
            return;
        }
        let now = self.host.now();
        let error = self.host.dispatch_at(view, event, now);
        if let Some(e) = &error {
            eprintln!("exact: {e}");
        }
        self.dirty = true;
        if let Some(e) = self.after_commit() {
            eprintln!("exact: {e}");
        }
    }
}

#[cfg(test)]
#[test]
fn a_document_open_targets_only_a_live_change_handler_and_respects_the_read_grant() {
    struct Reader(&'static str);
    impl DataSource for Reader {
        fn query(
            &mut self,
            source: &str,
            args: &[exact_plan::Value],
        ) -> Result<exact_plan::Value, exact_runner::DataError> {
            ().query(source, args)
        }
        fn grants(&self) -> &'static str {
            self.0
        }
    }
    let plan = crate::test_plan(
        r#"component App
  state value = ""
  action open(path: string)
    value = path
  view
    column
      head title=value
      text "A label" testId="open-file"
      if value == ""
        input testId="open-file" change=open
"#,
    );
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    for grants in ["", "fs.read doc:/"] {
        let (mut p, _) = Presenter::boot_with_fixture_fonts(
            &plan,
            Reader(grants),
            (200., 100.),
            1.,
            Default::default(),
            PainterChoice::Cpu,
        )
        .unwrap();
        p.open_document(file.to_str().unwrap().into()).unwrap();
        let value = p.host.runner().head().title.unwrap();
        if grants.is_empty() {
            assert_eq!(value, file.to_str().unwrap());
        } else {
            assert!(
                value.starts_with("doc:/") && value.ends_with("/Cargo.toml"),
                "{value}"
            );
            assert!(exact_data::documents::resolve(&value, 0).is_ok());
        }
        assert!(
            p.open_document(file.to_str().unwrap().into()).is_err(),
            "the handler unmounted"
        );
    }
}

#[cfg(test)]
#[test]
fn an_old_worker_cannot_overwrite_a_pick_after_runner_replacement() {
    let plan = crate::test_plan(
        "component App\n  view\n    input type=\"file\" id=\"attach\" accept=\"image/*\"\n",
    );
    let (mut p, _) = Presenter::boot_with(
        &plan,
        (),
        (400., 800.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    let mut place = p.host.runner().place().clone();
    place.seed = 377999.;
    assert!(p.set_place(&place).is_none());
    let dir = std::env::temp_dir().join(format!("exact-overlap-worker-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        PickedSource {
            path,
            name: name.into(),
            mime: Some("image/jpeg".into()),
            extension: None,
            converted: false,
            name_mime: None,
            extensions: Default::default(),
        }
    };
    let sources = vec![source("old.jpg", b"old")];
    let view = p.host.runner().picker("attach").unwrap().view;
    let job = Import {
        targets: p.picked_targets(view, &sources, "Android"),
        sources,
        remove_sources: true,
    };
    let (release, held) = std::sync::mpsc::channel();
    let old = std::thread::spawn(move || {
        held.recv().unwrap();
        job.run()
    });
    assert!(p.reload(&plan, ()).unwrap() == crate::presenter::ReloadResult::Applied(None));
    let sources = vec![source("new.jpg", b"new")];
    let view = p.host.runner().picker("attach").unwrap().view;
    let job = Import {
        targets: p.picked_targets(view, &sources, "Android"),
        sources,
        remove_sources: true,
    };
    let new = job.run().unwrap();
    let new_path = crate::picker::resolve(&new.0[0].path).unwrap();
    release.send(()).unwrap();
    let stale = old.join().unwrap().unwrap();
    assert_ne!(stale.0[0].path, new.0[0].path);
    drop(stale);
    assert_eq!(std::fs::read(new_path).unwrap(), b"new");
    drop(new);
    drop(job);
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(test)]
mod delivery_tests {
    use super::*;
    use exact_kernel::{MonospaceMeasurer, TextMeasureRequest, TextMeasurer, TextMetrics};

    #[test]
    fn borrowed_file_imports_leave_originals_on_success_refusal_and_stale_answers() {
        for mode in ["success", "refused", "stale"] {
            let (mut p, view, source, path) = fixture(mode);
            let (wake, woken) = std::sync::mpsc::channel();
            p.executor = crate::executor::Executor::start_notifying("", move || {
                let _ = wake.send(());
            });
            p.borrowed_files_chosen(1, view, vec![path.clone()]);
            if mode == "stale" {
                p.picks_replaced();
            }
            woken
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("file import did not wake the presenter");
            p.finish_file_imports();
            assert!(p.requests.importing.is_empty(), "{mode}");
            assert_eq!(std::fs::read(&path).unwrap(), b"picked bytes", "{mode}");
            let published = p.host.runner().slot("path").unwrap().as_str().unwrap();
            if mode == "success" {
                let imported = crate::picker::resolve(published).unwrap();
                assert_ne!(imported, path);
                assert_eq!(std::fs::read(&imported).unwrap(), b"picked bytes");
                std::fs::remove_file(imported).unwrap();
            } else {
                assert!(published.is_empty(), "{mode}");
            }
            drop(source);
        }
    }

    #[test]
    fn agent_files_cross_without_access_to_the_drivers_paths() {
        use base64::Engine;
        let plan = crate::test_plan(
            r#"component App
  state files: Picked[] = []
  state cancels = 0
  action picked(value: Picked[])
    files = value
  action cancelled
    cancels = cancels + 1
  view
    column
      input type="file" id="attach" multiple=true display="none" change=picked cancel=cancelled
      input type="file" id="photo" accept="image/*" display="none" change=picked cancel=cancelled
"#,
        );
        let (mut p, _) = Presenter::boot_with(
            &plan,
            (),
            (400., 800.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        p.serve_requests();
        p.agent = true;
        let mut place = p.host.runner().place().clone();
        place.seed = 546546.;
        assert!(p.set_place(&place).is_none());
        let png = include_bytes!("../../../../scripts/fixtures/picker/photo.png");
        p.show_picker("attach");
        let state: serde_json::Value =
            serde_json::from_str(&crate::agent::handle(&mut p, r#"{"op":"state"}"#)).unwrap();
        let ticket = &state["pending"][0]["ticket"];
        assert!(ticket.is_number(), "{state}");
        let mut request = serde_json::json!({"op": "type", "ticket": ticket,
        "text": "/absent-on-device/notes with spaces.txt\nC:\\absent-on-device\\photo.png\n",
        "files": [
            {"name": "notes with spaces.txt", "bytes": "bm90ZXMK"},
            {"name": "photo.png", "bytes": base64::engine::general_purpose::STANDARD.encode(png)},
        ]});
        let reply = crate::agent::handle(&mut p, &request.to_string());
        assert!(!reply.contains("error"), "{reply}");
        let state: serde_json::Value =
            serde_json::from_str(&crate::agent::handle(&mut p, r#"{"op":"state"}"#)).unwrap();
        let files = state["slots"]["files"].as_array().unwrap();
        assert_eq!(files.len(), 2, "{reply}");
        assert_eq!(files[1]["width"], 160.);
        assert_eq!(files[1]["height"], 106.);
        let copied_dir = crate::picker::resolve(files[0]["path"].as_str().unwrap())
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        for (file, name, bytes, mime) in [
            (
                &files[0],
                "notes with spaces.txt",
                b"notes\n".as_slice(),
                "text/plain",
            ),
            (&files[1], "photo.png", png.as_slice(), "image/png"),
        ] {
            let path = file["path"].as_str().unwrap();
            assert!(path.starts_with("app:/tmp/picked/"));
            assert_eq!(file["name"], name);
            assert_eq!(file["type"], mime);
            assert_eq!(file["size"], bytes.len());
            let path = crate::picker::resolve(path).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            std::fs::remove_file(path).unwrap();
        }
        let entries = || {
            std::fs::read_dir(&copied_dir)
                .unwrap()
                .filter(|entry| {
                    entry
                        .as_ref()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with("546546-")
                })
                .count()
        };
        let before = entries();
        for failure in ["bytes", "name", "count"] {
            p.show_picker("attach");
            let state: serde_json::Value =
                serde_json::from_str(&crate::agent::handle(&mut p, r#"{"op":"state"}"#)).unwrap();
            let mut bad = request.clone();
            bad["ticket"] = state["pending"][0]["ticket"].clone();
            match failure {
                "bytes" => bad["files"][1]["bytes"] = "!".into(),
                "name" => bad["files"][1]["name"] = "other.png".into(),
                _ => {
                    bad["files"].as_array_mut().unwrap().pop();
                }
            }
            crate::agent::handle(&mut p, &bad.to_string());
            assert_eq!(entries(), before, "{failure} left a partial import");
        }
        let state: serde_json::Value =
            serde_json::from_str(&crate::agent::handle(&mut p, r#"{"op":"state"}"#)).unwrap();
        assert_eq!(
            state["slots"]["files"],
            serde_json::Value::Array(files.clone())
        );
        assert_eq!(state["slots"]["cancels"], 3);
        request["files"] = serde_json::json!([request["files"][1]]);
        for (path, name) in [
            (r"C:\absent-on-device\photo.png", "photo.png"),
            ("C:/absent-on-device/photo.png", "photo.png"),
            (r"\\server\share\photo.png", "photo.png"),
            (r"/absent-on-device/photo\2026.png", r"photo\2026.png"),
        ] {
            p.show_picker("photo");
            let state: serde_json::Value =
                serde_json::from_str(&crate::agent::handle(&mut p, r#"{"op":"state"}"#)).unwrap();
            request["ticket"] = state["pending"][0]["ticket"].clone();
            request["text"] = format!("{path}\n").into();
            request["files"][0]["name"] = name.into();
            crate::agent::handle(&mut p, &request.to_string());
            let state: serde_json::Value =
                serde_json::from_str(&crate::agent::handle(&mut p, r#"{"op":"state"}"#)).unwrap();
            assert_eq!(state["slots"]["files"][0]["name"], name, "{path}");
            let path = crate::picker::resolve(state["slots"]["files"][0]["path"].as_str().unwrap())
                .unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), png);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    #[cfg(unix)]
    fn agent_local_picker_keeps_backslashes_in_posix_names() {
        let (mut p, view, source, path) = fixture("local");
        let name = format!(
            "{}-foo\\bar.txt",
            path.file_name().unwrap().to_str().unwrap()
        );
        let local = path.with_file_name(&name);
        std::fs::write(&local, b"local bytes").unwrap();
        p.answer_picker(
            &serde_json::json!({"text": local}).to_string(),
            &serde_json::json!({"capability": "pick", "node": view, "answered": "files"})
                .to_string(),
        );
        let state: serde_json::Value =
            serde_json::from_str(&crate::agent::handle(&mut p, r#"{"op":"state"}"#)).unwrap();
        let imported = crate::picker::resolve(state["slots"]["path"].as_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(&imported).unwrap(), b"local bytes");
        assert_eq!(state["slots"]["name"], name);
        std::fs::remove_file(imported).unwrap();
        std::fs::remove_file(local).unwrap();
        drop(source);
    }

    struct BadMetrics;
    impl TextMeasurer for BadMetrics {
        fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
            let mut metrics = MonospaceMeasurer::default().measure(request);
            if request.runs.iter().any(|run| run.text.starts_with("app:/")) {
                metrics.width = f32::NAN;
            }
            metrics
        }
    }

    fn fixture(mode: &str) -> (Presenter<()>, ViewId, Copies, PathBuf) {
        let task = match mode {
            "timer" | "agent" => "  task tick mount\n    every(frame, broken)\n",
            "deferred" => "  task sync key=number\n    change(changed)\n",
            _ => "",
        };
        let plan = crate::test_plan(&format!(
            r#"component App
  state path = ""
  state name = ""
  state number = 0
  state ready = false
  action broken
    number = 1 / 0
  action changed
    ready = true
{task}  action picked(files: Picked[])
    path = files.map(f => f.path).join("")
    name = files.map(f => f.name).join("")
    number = {}
  view
    column
      input type="file" id="attach" change=picked
      text path testId="path"
"#,
            if mode == "refused" { "1 / 0" } else { "1" }
        ));
        let (mut p, _) = Presenter::boot_with(
            &plan,
            (),
            (400., 800.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        if mode == "layout" {
            p.host = Host::boot(&plan, (), Box::new(BadMetrics), 400., 800.)
                .unwrap()
                .0;
        }
        static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(3778000);
        let mut place = p.host.runner().place().clone();
        place.seed = SEED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64;
        assert!(p.set_place(&place).is_none());
        if matches!(mode, "timer" | "agent") {
            p.host.runner_mut().present_frames(true);
            assert!(p.host.advance(20.).is_none());
            p.host.runner_mut().present_frames(false);
        }
        let view = p.host.runner().picker("attach").unwrap().view;
        let path = p.host.runner_mut().picked_path("photo.png");
        let file = crate::picker::resolve(&path).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"picked bytes").unwrap();
        let picked = exact_runner::Picked {
            path,
            name: "photo.png".into(),
            mime: "image/png".into(),
            size: 12.,
            width: None,
            height: None,
            duration: None,
        };
        (p, view, Copies(vec![picked]), file)
    }

    #[test]
    fn file_copies_survive_a_timer_refusal_after_change_commits() {
        let (mut p, view, files, path) = fixture("timer");
        let published = files.0[0].path.clone();
        p.finish_files(view, Ok(files));
        assert!(p
            .host
            .runner()
            .journal()
            .any(|line| line.contains("NonFiniteValue")));
        assert_eq!(
            p.host.runner().slot("path"),
            Some(&exact_plan::Value::str(&published))
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"picked bytes");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn file_copies_survive_layout_failure_after_change_commits() {
        let (mut p, view, files, path) = fixture("layout");
        let published = files.0[0].path.clone();
        p.finish_files(view, Ok(files));
        assert_eq!(
            p.host.runner().slot("path"),
            Some(&exact_plan::Value::str(&published))
        );
        assert!(p.host.advance(0.).unwrap().contains("InvalidTextMetrics"));
        assert_eq!(std::fs::read(&path).unwrap(), b"picked bytes");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn file_copies_are_removed_when_change_itself_is_refused() {
        let (mut p, view, files, path) = fixture("refused");
        p.finish_files(view, Ok(files));
        assert!(p
            .host
            .runner()
            .journal()
            .any(|line| line.contains("NonFiniteValue")));
        assert_eq!(
            p.host.runner().slot("path"),
            Some(&exact_plan::Value::str(""))
        );
        assert!(!path.exists());
    }

    #[test]
    fn agent_file_copies_survive_a_timer_refusal_after_change_commits() {
        let (mut p, view, source, path) = fixture("agent");
        p.answer_picker(
            &serde_json::json!({"text": path}).to_string(),
            &serde_json::json!({"capability": "pick", "node": view, "answered": "files"})
                .to_string(),
        );
        let published = p.host.runner().slot("path").unwrap().as_str().unwrap();
        let imported = crate::picker::resolve(published).unwrap();
        assert_ne!(path, imported);
        assert_eq!(std::fs::read(&imported).unwrap(), b"picked bytes");
        std::fs::remove_file(imported).unwrap();
        drop(source);
        assert!(!path.exists());
    }

    #[test]
    fn deferred_file_copies_live_until_their_event_commits_or_is_dropped() {
        for ending in ["commit", "gone", "drop"] {
            let (mut p, view, files, path) = fixture("deferred");
            let published = files.0[0].path.clone();
            p.finish_files(view, Ok(files));
            assert_eq!(
                p.host.runner().slot("path"),
                Some(&exact_plan::Value::str(""))
            );
            assert!(path.exists(), "the deferred event still owns its files");
            if ending == "gone" {
                p.host
                    .apply_test_ops(&[exact_kernel::Op::DestroyView { id: view }]);
            }
            if ending != "drop" {
                let error = p.host.advance(0.);
                assert_eq!(error.is_some(), ending == "gone");
                if ending == "commit" {
                    assert_eq!(
                        p.host.runner().slot("path"),
                        Some(&exact_plan::Value::str(&published))
                    );
                }
            }
            drop(p);
            assert_eq!(path.exists(), ending == "commit");
            if ending == "commit" {
                std::fs::remove_file(path).unwrap();
            }
        }
    }
}
