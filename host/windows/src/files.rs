//! One file dialog at a time. Only the engine thread commits a selection (LLP 1069.002).
use super::{tree::Id, Host, Sources};
use display::host::choosing::{FileInput, Picker};
use std::{
    fs::File,
    io::{self, Read},
    ops::Range,
    path::PathBuf,
    sync::{Arc, Mutex},
};

mod filter;

const MAX_BYTES: u64 = 512 << 20;
const MAX_FILES: usize = 10_000;

#[derive(Default)]
pub struct Files {
    pending: Slot,
    copies: Vec<Arc<File>>,
    count: usize,
    bytes: u64,
}

type Slot = Arc<Mutex<Option<Pending>>>;

struct Pending {
    id: Id,
    authored_id: Option<String>,
    picker: Picker,
    answer: Option<io::Result<Option<Batch>>>,
}

#[derive(Debug)]
pub struct Busy;

pub struct Dialog {
    title: String,
    input: FileInput,
    remaining: (usize, u64),
    pending: Option<Slot>,
}

// A rejected post or a window that lost focus drops the dialog without showing it.
impl Drop for Dialog {
    fn drop(&mut self) {
        if let Some(pending) = self.pending.take() {
            *pending.lock().unwrap() = None;
        }
    }
}

struct Batch {
    copy: Arc<File>,
    entries: Vec<(String, Range<u64>)>,
    bytes: u64,
    wire: String,
    title: String,
}

impl Files {
    pub fn take<C: Sources>(&mut self, host: &mut Host<C>) -> Option<Result<Dialog, Busy>> {
        let (node, picker, input) = host.take_file()?;
        if input.folder {
            return None;
        }
        let id = Id::of(host, node)?;
        let mut pending = self.pending.lock().unwrap();
        if pending.is_some() {
            return Some(Err(Busy));
        }
        *pending = Some(Pending {
            id,
            authored_id: host.companion().node(node).and_then(|m| m.id.clone()),
            picker,
            answer: None,
        });
        drop(pending);
        let title = host
            .snapshot()
            .name(node)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Choose file".into());
        Some(Ok(Dialog {
            title,
            input,
            remaining: ((MAX_FILES - self.count).min(64), MAX_BYTES - self.bytes),
            pending: Some(self.pending.clone()),
        }))
    }

    /// True asks the window to report a failed import that had no listener.
    pub fn finish<C: Sources>(&mut self, host: &mut Host<C>) -> Result<bool, String> {
        let mut pending = self.pending.lock().unwrap();
        let Some(answer) = pending.as_mut().and_then(|job| job.answer.take()) else {
            return Ok(false);
        };
        let Pending {
            id,
            authored_id,
            picker,
            ..
        } = pending.take().unwrap();
        drop(pending);
        let node = id.node;
        let live = |host: &Host<C>| {
            Id::of(host, node) == Some(id)
                && host.companion().node(node).and_then(|m| m.id.as_ref()) == authored_id.as_ref()
                && host.file_picker(node).as_ref() == Some(&picker)
        };
        if !live(host) {
            return Ok(false);
        }
        match answer {
            Err(_) => return Ok(!host.pick_files(node, Some(""))?),
            Ok(None) => {
                host.pick_files(node, None)?;
            }
            Ok(Some(batch)) => {
                // A change handler can send the bytes in this very turn.
                #[cfg(feature = "script-http")]
                for (path, span) in &batch.entries {
                    host.register_file(path, &batch.copy, span.clone());
                }
                if host.pick_files(node, Some(&batch.wire))? {
                    self.count += batch.entries.len();
                    self.bytes += batch.bytes;
                    self.copies.push(batch.copy);
                    if live(host) {
                        host.show_draft(node, &batch.title);
                    }
                }
            }
        }
        Ok(false)
    }
}

impl Dialog {
    /// Present on the window thread. Copy on a worker, including for a network drive.
    pub fn show(
        mut self,
        choose: impl FnOnce(&str, &[(&str, &str)], bool) -> io::Result<Vec<PathBuf>>,
        wake: impl FnOnce() + Send + Clone + 'static,
    ) {
        let pattern = filter::pattern(&self.input.accept);
        let any = ("All files", "*.*");
        let filters = [("Matching files", pattern.as_str()), any];
        let start = usize::from(pattern.is_empty());
        let selected = choose(&self.title, &filters[start..], self.input.multiple);
        let pending = self.pending.take().unwrap();
        let done = move |result| {
            pending.lock().unwrap().as_mut().unwrap().answer = Some(result);
            wake();
        };
        match selected {
            Ok(paths) if paths.is_empty() => done(Ok(None)),
            Ok(paths)
                if paths.len() <= self.remaining.0 && (self.input.multiple || paths.len() == 1) =>
            {
                let deliver = done.clone();
                if let Err(error) = std::thread::Builder::new().spawn(move || {
                    deliver(copy(paths, self.remaining.1).map(Some));
                }) {
                    done(Err(error));
                }
            }
            _ => done(Err(io::ErrorKind::InvalidInput.into())),
        }
    }
}

/// One unnamed file per selection. The page can name each slice only by its opaque path.
fn copy(paths: Vec<PathBuf>, limit: u64) -> io::Result<Batch> {
    if paths.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut copy = tempfile::tempfile()?;
    let key = getrandom::u64().map_err(|_| io::ErrorKind::Other)?;
    let mut fields = Vec::new();
    let mut entries = Vec::new();
    let mut offset = 0;
    for path in paths {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(io::ErrorKind::InvalidInput)?;
        let file = super::open_selection(&path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > limit - offset {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let size = io::copy(&mut file.take(limit - offset + 1), &mut copy)?;
        if size > limit - offset {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let id = format!("app:/tmp/picked/{key:016x}/{}", entries.len());
        fields.extend([
            id.clone(),
            name.to_owned(),
            filter::mime(name),
            size.to_string(),
        ]);
        entries.push((id, offset..offset + size));
        offset += size;
    }
    let title = if entries.len() == 1 {
        fields[1].clone()
    } else {
        format!("{} files selected", entries.len())
    };
    Ok(Batch {
        copy: Arc::new(copy),
        entries,
        bytes: offset,
        wire: fields.join("\0"),
        title,
    })
}

#[test]
fn each_file_counts_towards_the_remaining_window_budget() {
    assert!(copy(Vec::new(), 6).is_err());
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("part");
    std::fs::write(&file, b"abc").unwrap();
    let files = vec![file.clone(), file];
    assert!(copy(files.clone(), 5).is_err());
    let batch = copy(files, 6).unwrap();
    assert_eq!(batch.entries[1].1, 3..6);
}

#[test]
fn the_file_button_shows_its_selection_without_a_text_editor() {
    use crate::{Display, Input};
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"file\" aria-label=\"Open\" testId=\"pick\"\n",
    )
    .unwrap();
    let mut display = Display::with_calls(plan, (), (320, 200), 96, || {}).unwrap();
    display
        .dispatch(Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    let node = display.host.find("pick").unwrap();
    display.host.press(node).unwrap();
    let mut files = Files::default();
    let dialog = files.take(&mut display.host).unwrap().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    dialog.show(
        |_, _, _| {
            Ok(vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
            ])
        },
        move || tx.send(()).unwrap(),
    );
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert!(!files.finish(&mut display.host).unwrap());
    assert_eq!(display.host.field_text(node), "Cargo.toml");
}
