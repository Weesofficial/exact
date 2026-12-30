//! The app files that a request from app.ts can send, or write its reply to (LLP 1185.002 D4).
use crate::{
    app_http::Sender,
    worker::{Owner, Requests},
};
use exact_js_ibex::IbexAppCarrier;
use exact_service_http::download::{self, StagedFile};
use exact_service_http::upload::{whole, AppFile, FilePart};
use std::{
    collections::HashMap,
    fs::File,
    io::{Error, Read, Result as IoResult},
    ops::Range,
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
};

/// The window tells this what its app can name. The worker opens it.
#[derive(Default)]
pub struct AppFiles {
    folder: Mutex<Option<Result<PathBuf, String>>>,
    picked: Mutex<HashMap<String, (Weak<File>, Range<u64>)>>,
}

impl Requests for Arc<AppFiles> {
    const HTTP: bool = true;

    fn connect(self, app: IbexAppCarrier, owner: &Weak<Owner>) -> Result<IbexAppCarrier, String> {
        let (owner, files) = (owner.clone(), self);
        app.with_http_transport(Arc::new(Sender { owner, files }))
    }

    fn keep(&self, folder: Result<PathBuf, String>) {
        *self.folder.lock().unwrap() = Some(folder);
    }

    fn pick(&self, name: &str, copy: &Arc<File>, bytes: Range<u64>) {
        let mut picked = self.picked.lock().unwrap();
        // Only this table holds weak references. Sweep once per copy, even for a whole folder.
        if Arc::weak_count(copy) == 0 {
            picked.retain(|_, (file, _)| file.strong_count() != 0);
        }
        picked.insert(name.into(), (Arc::downgrade(copy), bytes));
    }

    fn revoke(&self) {
        self.picked.lock().unwrap().clear();
    }
}

impl AppFiles {
    pub(crate) fn open(&self, name: &str) -> Result<AppFile, String> {
        if let Some((copy, bytes)) = self.picked.lock().unwrap().get(name) {
            let copy = copy.upgrade().ok_or("the window no longer has this file")?;
            let copy = copy.try_clone().map_err(|e| e.to_string())?;
            return Ok((copy, bytes.clone()));
        }
        if !name.starts_with("app:/data/") {
            return Err(
                "send a file below app:/data/ or one that a person picked in this window".into(),
            );
        }
        whole(exact_fs::open_data_file(&self.folder()?, name).map_err(|e| e.to_string())?)
    }

    fn folder(&self) -> Result<PathBuf, String> {
        let folder = self.folder.lock().unwrap().clone();
        folder.ok_or("the app has no folder")?
    }

    pub(crate) fn stage(&self, name: &str) -> Result<Box<dyn StagedFile>, String> {
        download::stage(&self.folder()?, name)
    }
}

/// Reads a part of an open file and counts what the connection has taken.
pub(crate) struct Sending<'a> {
    pub part: &'a FilePart,
    sent: u64,
}

impl<'a> From<&'a FilePart> for Sending<'a> {
    fn from(part: &'a FilePart) -> Self {
        Self { part, sent: 0 }
    }
}

impl Read for Sending<'_> {
    fn read(&mut self, into: &mut [u8]) -> IoResult<usize> {
        #[cfg(unix)]
        use std::os::unix::fs::FileExt;
        #[cfg(windows)]
        use std::os::windows::fs::FileExt;
        #[cfg(unix)]
        let read = File::read_at;
        #[cfg(windows)]
        let read = File::seek_read;

        let left = self.part.len - self.sent;
        let most = usize::try_from(left).map_or(into.len(), |left| left.min(into.len()));
        let from = self.part.start + self.sent;
        let got = read(&self.part.file, &mut into[..most], from)?;
        if got == 0 && most > 0 {
            return Err(Error::other("the app file ended before its part was sent"));
        }
        self.sent += got as u64;
        self.part.progress.record(self.sent);
        Ok(got)
    }
}

#[test]
fn registering_a_file_forgets_dead_picks_but_keeps_live_ones() {
    let files = Arc::new(AppFiles::default());
    let copy = || Arc::new(File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap());
    files.pick("gone", &copy(), 0..1);
    let kept = copy();
    files.pick("first", &kept, 0..1);
    files.pick("second", &kept, 1..2);
    assert_eq!(files.picked.lock().unwrap().len(), 2);
    assert_eq!(files.open("first").unwrap().1, 0..1);
    assert_eq!(files.open("second").unwrap().1, 1..2);
}
