#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use exact_fs::{run_with_context, DocumentLease, FsContext, FsOp, FsResult};
use exact_grants::GrantSet;
use exact_plan::{Plan, Value};
use exact_windows::{Answer, Calls, PicturePreview, Sources};
use std::{
    collections::HashMap,
    fs::File,
    path::Path,
    sync::{mpsc, Arc},
};

#[cfg(test)]
#[path = "../tests/files/folder.rs"]
mod files_tests;

const PAGE: usize = 128;
const TEXT_BYTES: usize = 12 * 1024;

fn plan() -> Result<Plan, String> {
    Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/files.plan")))
        .map_err(|e| format!("Cannot load Files: {e:?}"))
}

struct Folder {
    root: Arc<File>,
    name: String,
    grants: GrantSet,
    ids: HashMap<String, String>,
    files: HashMap<String, String>,
}

struct Entry {
    id: String,
    name: String,
    folder: bool,
    file: bool,
    size: u64,
    modified_ms: u64,
    line: usize,
    excerpt: String,
}

struct Page {
    location: String,
    up: String,
    term: String,
    page: usize,
    total: usize,
    more: bool,
    skipped: usize,
    entries: Vec<Entry>,
}

impl Page {
    fn value(self) -> Value {
        let rows = self
            .entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                Value::record(vec![
                    entry.id.into(),
                    entry.name.into(),
                    Value::Bool(entry.folder),
                    Value::Bool(entry.file),
                    Value::Number(entry.size as f64),
                    Value::Number(entry.modified_ms as f64),
                    Value::Number(index as f64),
                    Value::Number(entry.line as f64),
                    entry.excerpt.into(),
                ])
            })
            .collect();
        Value::record(vec![
            self.location.into(),
            self.up.into(),
            self.term.into(),
            Value::Number(self.page as f64),
            Value::Number(self.total as f64),
            Value::Bool(self.more),
            Value::Number(self.skipped as f64),
            Value::list(rows),
        ])
    }
}

impl Folder {
    fn open(path: &Path) -> Result<Self, String> {
        #[cfg(windows)]
        let root = exact_fs::documents::open_local_directory(path)
            .map_err(|e| format!("Choose a local folder without links or junctions. {e}"))?;
        #[cfg(not(windows))]
        let root = File::open(path).map_err(|e| e.to_string())?;
        Self::from_root(path, root)
    }

    fn from_root(path: &Path, root: File) -> Result<Self, String> {
        if !root.metadata().map_err(|e| e.to_string())?.is_dir() {
            return Err("Choose a folder.".into());
        }
        Ok(Self {
            root: Arc::new(root),
            name: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            grants: GrantSet::parse("fs.read doc:/1").map_err(|e| e.to_string())?,
            ids: HashMap::new(),
            files: HashMap::new(),
        })
    }

    fn query(&self, op: FsOp, relative: &str, limit: Option<usize>) -> Result<FsResult, String> {
        let lease = DocumentLease::directory(self.root.clone(), relative.to_owned(), Arc::new(()))
            .map_err(|e| e.to_string())?;
        let provider = move |_: &str, _| Ok(lease.clone());
        let mut context = FsContext::new(&self.grants);
        context.documents = Some(&provider);
        if let Some(limit) = limit {
            // The filesystem charges for the encoded byte result and its envelope.
            context.limits.bytes = limit.div_ceil(3) * 4 + 13;
        }
        run_with_context(&context, op, "doc:/1", None, None).map_err(|e| e.to_string())
    }

    fn names(
        &self,
        id: &str,
        term: &str,
        contents: bool,
        descending: bool,
    ) -> Result<(&str, Vec<String>), String> {
        let relative = if id.is_empty() {
            ""
        } else {
            self.ids
                .get(id)
                .ok_or("Choose a folder from the current page.")?
                .as_str()
        };
        let FsResult::Names(mut names) = self.query(FsOp::ReadDir, relative, None)? else {
            return Err("Expected directory names.".into());
        };
        if contents {
            if term.trim().is_empty() {
                return Err("Enter text to find.".into());
            }
            names.retain(|name| {
                let lower = name.to_ascii_lowercase();
                lower.ends_with(".md") || lower.ends_with(".txt")
            });
        } else if !term.is_empty() {
            let needle = term.to_lowercase();
            names.retain(|name| name.to_lowercase().contains(&needle));
        }
        #[cfg(windows)]
        exact_windows::sort_file_names(&mut names);
        #[cfg(not(windows))]
        names.sort_by_cached_key(|s| s.to_lowercase());
        if descending {
            names.reverse();
        }
        Ok((relative, names))
    }

    fn read(
        &mut self,
        id: &str,
        page: usize,
        term: &str,
        contents: bool,
        descending: bool,
        reveal: &str,
    ) -> Result<Page, String> {
        let (relative, names) = self.names(id, term, contents, descending)?;
        let needle = contents.then(|| term.to_lowercase());
        let page = if reveal.is_empty() {
            page
        } else {
            names
                .iter()
                .position(|name| name == reveal)
                .map_or(page, |i| i / PAGE)
        };
        let total = names.len();
        let page = page.min(total.saturating_sub(1) / PAGE);
        let start = page * PAGE;
        let mut ids = HashMap::new();
        let mut files = HashMap::new();
        let prefix = getrandom::u64().map_err(|e| e.to_string())?;
        let up = if let Some((parent, _)) = relative.rsplit_once('/') {
            let up = format!("{prefix}-up");
            ids.insert(up.clone(), parent.to_string());
            up
        } else {
            String::new()
        };
        let mut location = self.name.clone();
        if !relative.is_empty() {
            ids.insert(id.to_owned(), relative.to_string());
            location.push_str("  /  ");
            location.push_str(&relative.replace('/', "  /  "));
        }
        let mut entries = Vec::new();
        let mut skipped = 0;
        for name in names.into_iter().skip(start).take(PAGE) {
            let child = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            let (folder, file, size, modified_ms) = match self.query(FsOp::Stat, &child, None) {
                Ok(FsResult::Stat(s)) => (s.is_directory, s.is_file, s.size, s.modified_ms),
                _ => (false, false, 0, 0),
            };
            let (line, excerpt) = if let Some(needle) = &needle {
                if !file || size > TEXT_BYTES as u64 {
                    skipped += 1;
                    continue;
                }
                let Ok(text) = self.read_text(&child) else {
                    skipped += 1;
                    continue;
                };
                let Some(hit) = first_hit(&text, needle) else {
                    continue;
                };
                hit
            } else {
                (0, String::new())
            };
            let key = format!("{prefix}-{}", entries.len());
            if folder {
                ids.insert(key.clone(), child);
            } else if file {
                files.insert(key.clone(), child);
            }
            entries.push(Entry {
                id: key,
                name,
                folder,
                file,
                size,
                modified_ms,
                line,
                excerpt,
            });
        }
        self.ids = ids;
        self.files = files;
        Ok(Page {
            location,
            up,
            term: term.to_owned(),
            page,
            total,
            more: start + PAGE < total,
            skipped,
            entries,
        })
    }

    fn bytes(&self, id: &str, limit: usize) -> Result<Vec<u8>, String> {
        let child = self.files.get(id).ok_or("Select a file on this page.")?;
        self.read_bytes(child, limit)
    }

    fn read_bytes(&self, child: &str, limit: usize) -> Result<Vec<u8>, String> {
        let FsResult::Bytes(bytes) = self.query(FsOp::ReadFile, child, Some(limit))? else {
            return Err("Expected a file.".into());
        };
        if bytes.len() > limit {
            return Err("File exceeds the preview limit.".into());
        }
        Ok(bytes)
    }

    fn text(&self, id: &str) -> Result<String, String> {
        let child = self.files.get(id).ok_or("Select a file on this page.")?;
        self.read_text(child)
    }

    fn read_text(&self, child: &str) -> Result<String, String> {
        let text = String::from_utf8(self.read_bytes(child, TEXT_BYTES)?)
            .map_err(|_| "Expected UTF-8 text.")?;
        if text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
        {
            return Err("Expected a small text file.".into());
        }
        Ok(text
            .strip_prefix('\u{feff}')
            .map(str::to_owned)
            .unwrap_or(text))
    }

    fn picture(&self, id: &str, preview: &PicturePreview) -> Result<Value, String> {
        preview.record(&self.bytes(id, 8 << 20)?)
    }

    fn worker(mut self) -> Result<DirectoryCalls, String> {
        let (send, recv) = mpsc::sync_channel::<(Request, Answer)>(2);
        let calls = DirectoryCalls(send, PicturePreview::local_files());
        let preview = calls.1.clone();
        std::thread::Builder::new()
            .name("Directory".into())
            .spawn(move || {
                for (request, answer) in recv {
                    let result = match request {
                        Request::Overview(key, term, descending) => self
                            .names(&key, &term, false, descending)
                            .and_then(|(_, names)| name_list(names)),
                        Request::Folder(key, page, term, contents, descending, reveal) => self
                            .read(&key, page, &term, contents, descending, &reveal)
                            .map(Page::value),
                        Request::Text(key) => self.text(&key).map(Value::from),
                        Request::Picture(key) => self.picture(&key, &preview),
                        Request::Thumbnails(keys) => {
                            preview.thumbnails(answer.key(), &keys, |id| self.bytes(id, 8 << 20))
                        }
                    };
                    answer.give(result);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(calls)
    }
}

fn name_list(names: Vec<String>) -> Result<Value, String> {
    if names.len() > 8192 || names.iter().map(|s| s.len() + 4).sum::<usize>() > 1 << 20 {
        return Err("Use the page controls to browse this folder.".into());
    }
    Ok(Value::list(names.into_iter().map(Value::from).collect()))
}

fn first_hit(text: &str, needle: &str) -> Option<(usize, String)> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for (index, line) in text.lines().enumerate() {
        let lower = line.to_lowercase();
        let Some(at) = lower.find(needle) else {
            continue;
        };
        if line.chars().nth(160).is_none() {
            return Some((index + 1, line.to_owned()));
        }
        // Lowercasing can expand a character. Count the original characters
        // before the hit so the excerpt preserves the spelling in the file.
        let mut before = lower[..at].chars().count();
        let offset = line
            .chars()
            .take_while(|c| {
                let length = c.to_lowercase().len();
                if before < length {
                    return false;
                }
                before -= length;
                true
            })
            .count()
            .saturating_sub(16);
        let mut chars = line.chars().skip(offset);
        let mut excerpt = String::new();
        if offset > 0 {
            excerpt.push('…');
        }
        excerpt.extend(chars.by_ref().take(160));
        if chars.next().is_some() {
            excerpt.push('…');
        }
        return Some((index + 1, excerpt));
    }
    None
}

enum Request {
    Folder(String, usize, String, bool, bool, String),
    Overview(String, String, bool),
    Text(String),
    Picture(String),
    Thumbnails(Vec<String>),
}

struct DirectoryCalls(mpsc::SyncSender<(Request, Answer)>, PicturePreview);

impl Sources for DirectoryCalls {
    const FULL_SCREEN: bool = true;
    const DRAG_TEXT: bool = true;
    const COMMAND_BUTTONS: bool = true;
    const SCROLL_BUTTONS: bool = true;
    const ROOT_ARROWS: bool = true;
    const BUTTON_KEYS: bool = true;
    #[cfg(windows)]
    const OPEN_FOLDER: Option<fn(&Path) -> Result<(), String>> = Some(open_window);
    const SINGLE_INPUT: bool = true;
    const NAMES: &'static [&'static str] = &[
        "folder",
        "folderNames",
        "fileText",
        "filePicture",
        "thumbnails",
    ];
    const MANIFEST: Option<&'static str> = Some(include_str!("../../../apps/files/app.json"));

    fn preview(&self) -> Option<&PicturePreview> {
        Some(&self.1)
    }
}

impl Drop for DirectoryCalls {
    fn drop(&mut self) {
        self.1.cancel_thumbnails(None);
    }
}

impl Calls for DirectoryCalls {
    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        self.1.cancel_thumbnails(Some(key));
    }

    fn call(&mut self, name: &str, args: &[Value], answer: Answer) {
        let key = args.first().and_then(Value::as_str);
        let request = match (name, key, args) {
            ("folderNames", Some(key), [_, term, Value::Bool(descending), Value::Number(_)]) => {
                let Some(term) = term.as_str().filter(|s| s.encode_utf16().count() <= 128) else {
                    return answer.give(Err("Expected a folder search term.".into()));
                };
                Request::Overview(key.to_owned(), term.to_owned(), *descending)
            }
            (
                "folder",
                Some(key),
                [_, Value::Number(page), term, Value::Bool(contents), Value::Bool(descending), Value::Number(_), reveal],
            ) if *page >= 0. && page.fract() == 0. => {
                let Some(term) = term.as_str().filter(|s| s.encode_utf16().count() <= 128) else {
                    return answer.give(Err("Expected a folder search term.".into()));
                };
                let Some(reveal) = reveal.as_str().filter(|s| s.len() <= 1024) else {
                    return answer.give(Err("Expected a name from the folder.".into()));
                };
                Request::Folder(
                    key.to_owned(),
                    *page as usize,
                    term.to_owned(),
                    *contents,
                    *descending,
                    reveal.to_owned(),
                )
            }
            ("fileText", Some(key), [_]) => Request::Text(key.to_owned()),
            ("filePicture", Some(key), [_]) => Request::Picture(key.to_owned()),
            ("thumbnails", _, [Value::List(ids)]) if (1..=4).contains(&ids.len()) => {
                let Some(keys) = ids
                    .iter()
                    .map(|id| id.as_str().map(str::to_owned))
                    .collect()
                else {
                    return answer.give(Err("Expected picture keys.".into()));
                };
                self.1.begin_thumbnails(answer.key());
                Request::Thumbnails(keys)
            }
            _ => return answer.give(Err("Invalid file or folder request.".into())),
        };
        use mpsc::TrySendError::{Disconnected, Full};
        match self.0.try_send((request, answer)) {
            Ok(()) => (),
            Err(Full((_, answer)) | Disconnected((_, answer))) => {
                answer.give(Err("The folder is busy. Try again.".into()));
            }
        }
    }
}

#[cfg(not(windows))]
fn main() -> Result<(), String> {
    Err("Run Files on Windows.".into())
}

#[cfg(windows)]
fn open_window(path: &Path) -> Result<(), String> {
    let root = exact_fs::documents::open_local_directory(path)
        .map_err(|_| "Choose a local folder without links or junctions.".to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe)
        .args(["--folder-handle", "-"])
        .stdin(root)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
fn inherited() -> Result<Folder, String> {
    use std::os::windows::io::{AsHandle, AsRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{GetFinalPathNameByHandleW, FILE_NAME_OPENED},
    };
    let handle = std::io::stdin()
        .as_handle()
        .try_clone_to_owned()
        .map_err(|e| e.to_string())?;
    let root = File::from(handle);
    // The path only supplies the caption. Read through the selected handle.
    let mut path = vec![0; 32768];
    let size = unsafe {
        GetFinalPathNameByHandleW(HANDLE(root.as_raw_handle()), &mut path, FILE_NAME_OPENED)
    } as usize;
    if size == 0 || size >= path.len() {
        return Err("Cannot read the selected folder name.".into());
    }
    Folder::from_root(Path::new(&String::from_utf16_lossy(&path[..size])), root)
}

#[cfg(windows)]
fn launch() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let root = match args.next() {
        Some(path) if args.len() == 0 => path.into(),
        Some(flag)
            if flag == "--folder-handle" && args.len() == 1 && args.next().unwrap() == "-" =>
        {
            return exact_windows::run_with_calls(plan()?, inherited()?.worker()?);
        }
        Some(_) => return Err("Choose one folder at a time.".into()),
        None => match exact_windows::choose("Choose a folder to browse", None)
            .map_err(|e| e.to_string())?
            .pop()
        {
            Some(path) => path,
            None => return Ok(()),
        },
    };
    exact_windows::run_with_calls(plan()?, Folder::open(&root)?.worker()?)
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    exact_windows::run_desktop("Files", launch)
}
