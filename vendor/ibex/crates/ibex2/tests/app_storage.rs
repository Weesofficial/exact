//! A Rust app uses the same mounted paths and SQLite provider with no engine.
struct Project(std::path::PathBuf);
impl Project {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "ibex2-{name}-{}",
            ibex2::stdlib::crypto::random_uuid().unwrap()
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

use ibex2::{
    grant::GrantSet,
    host::Host,
    stdlib::{app_fs::AppDirectories, sqlite::Value},
};
use std::sync::Arc;

fn directories(project: &Project) -> AppDirectories {
    for name in ["data", "cache", "tmp"] {
        std::fs::create_dir_all(project.0.join(name)).unwrap();
    }
    AppDirectories::new(
        project.0.join("data"),
        project.0.join("cache"),
        project.0.join("tmp"),
    )
    .unwrap()
}
fn host(project: &Project) -> Host {
    Host::new()
        .with_app_directories(directories(project))
        .with_sqlite_provider(Arc::new(ibex2_sqlite::SqliteProvider))
}
#[test]
fn app_mounts_and_sqlite_persist_under_separate_grants_without_an_engine() {
    let first = Project::new("rust-storage-a");
    let second = Project::new("rust-storage-b");
    let grants = || {
        GrantSet::parse("fs.read app:/data/settings\nfs.write app:/data/settings\nsqlite.open app:/data/app.db\n").unwrap()
    };
    let a = host(&first).endow(grants());
    let b = host(&second).endow(grants());
    a.fs.atomic_write_file("app:/data/settings", b"first app")
        .unwrap();
    b.fs.atomic_write_file("app:/data/settings", b"second app")
        .unwrap();
    assert_eq!(a.fs.read_file("app:/data/settings").unwrap(), b"first app");
    assert_eq!(b.fs.read_file("app:/data/settings").unwrap(), b"second app");
    assert!(a.fs.read_file("app:/data/app.db").is_err());
    assert!(a.sqlite.open("app:/cache/app.db").is_err());
    let db = a.sqlite.open("app:/data/app.db").unwrap();
    db.execute("CREATE TABLE notes (body TEXT)", &[]).unwrap();
    let insert = db.prepare("INSERT INTO notes VALUES (?)").unwrap();
    insert
        .execute(&[Value::Text("saved by Rust".into())])
        .unwrap();
    insert.close();
    db.close().unwrap();
    drop(a);
    let reopened = host(&first)
        .endow(grants())
        .sqlite
        .open("app:/data/app.db")
        .unwrap();
    assert_eq!(
        reopened.query("SELECT body FROM notes", &[]).unwrap().rows,
        vec![vec![Value::Text("saved by Rust".into())]]
    );
    reopened.close().unwrap();
}
#[test]
fn configuration_and_provider_are_explicit_and_denials_create_nothing() {
    let project = Project::new("rust-storage-denial");
    let dirs = directories(&project);
    let no_mount = Host::new().endow(GrantSet::parse("fs.write app:/data\n").unwrap());
    assert!(no_mount.fs.write_file("app:/data/file", b"no").is_err());
    let no_provider = Host::new()
        .with_app_directories(dirs.clone())
        .endow(GrantSet::parse("sqlite.open app:/data\n").unwrap());
    assert!(no_provider
        .sqlite
        .open("app:/data/missing.db")
        .err()
        .unwrap()
        .to_string()
        .contains("Unlinked(\"sqlite\")"));
    let denied = Host::new()
        .with_app_directories(dirs)
        .with_sqlite_provider(Arc::new(ibex2_sqlite::SqliteProvider))
        .endow(GrantSet::none());
    assert!(denied
        .sqlite
        .open("app:/data/missing.db")
        .err()
        .unwrap()
        .to_string()
        .contains("denied"));
    assert!(!project.0.join("data/missing.db").exists());
}

#[cfg(unix)]
#[test]
fn symlink_roots_are_refused_by_writable_and_snapshot_storage() {
    let project = Project::new("symlink-root");
    let dirs = directories(&project);
    std::fs::write(project.0.join("cache/secret"), b"outside").unwrap();
    std::fs::rename(project.0.join("data"), project.0.join("pinned-data")).unwrap();
    std::os::unix::fs::symlink(project.0.join("cache"), project.0.join("data")).unwrap();
    for snapshot in [false, true] {
        for root in ["data", "data/", "data/."] {
            let roots = [root, "cache", "tmp"].map(|name| project.0.join(name));
            let opened = if snapshot {
                AppDirectories::snapshot(&roots[0], &roots[1], &roots[2])
            } else {
                AppDirectories::new(&roots[0], &roots[1], &roots[2])
            };
            assert!(opened.is_err(), "symlink root opened: {opened:?}");
        }
    }
    let pinned = Host::new()
        .with_app_directories(dirs)
        .endow(GrantSet::parse("fs.read app:/data\nfs.write app:/data").unwrap());
    assert!(pinned.fs.read_file("app:/data/secret").is_err());
    pinned.fs.write_file("app:/data/new", b"pinned").unwrap();
    assert_eq!(
        std::fs::read(project.0.join("pinned-data/new")).unwrap(),
        b"pinned"
    );
    assert!(!project.0.join("cache/new").exists());
}

#[cfg(unix)]
#[test]
fn missing_snapshot_roots_and_files_report_enoent_without_creating_directories() {
    let project = Project::new("snapshot-missing");
    let errno = format!("(os error {})", libc::ENOENT);
    for existing in [false, true] {
        if existing {
            directories(&project);
        }
        let dirs = AppDirectories::snapshot(
            project.0.join("data"),
            project.0.join("cache"),
            project.0.join("tmp"),
        )
        .unwrap();
        let host = Host::new().with_app_directories(dirs).endow(
            GrantSet::parse("fs.read app:/data\nfs.read app:/cache\nfs.read app:/tmp").unwrap(),
        );
        for name in ["data", "cache", "tmp"] {
            let error = host
                .fs
                .read_file(&format!("app:/{name}/missing"))
                .unwrap_err()
                .to_string();
            assert!(error.ends_with(&errno), "{error}");
            assert_eq!(project.0.join(name).exists(), existing);
            assert!(!project.0.join(name).join("missing").exists());
        }
    }
}

/// A Rust app compresses a document the person chose into an app file through
/// the host's image job, with the documents the embedder provides, and cannot
/// write the document itself (Exact's LLP 1069.002 A1.13).
#[cfg(unix)]
#[test]
fn a_rust_app_compresses_a_chosen_document_into_an_app_file() {
    use ibex2::boundary::HostError;
    use ibex2::stdlib::documents::{DocumentAccess, DocumentLease};
    use ibex2::stdlib::fs_image::{
        CodecLimits, CompressedImage, ImageCodec, ImageFile, ImageRequest, WorkControl, WorkLimits,
    };
    struct Echo;
    impl ImageCodec for Echo {
        fn limits(&self) -> CodecLimits {
            CodecLimits {
                max_pixels: 1024,
                max_scratch_bytes: 1024,
            }
        }
        fn encode(
            &self,
            source: &[u8],
            _: ImageRequest,
            _: &WorkControl,
        ) -> Result<CompressedImage, HostError> {
            Ok(CompressedImage {
                bytes: source.to_vec(),
                width: 2,
                height: 1,
                ..Default::default()
            })
        }
    }
    let project = Project::new("image-document");
    std::fs::create_dir(project.0.join("chosen")).unwrap();
    std::fs::write(project.0.join("chosen/photo"), b"photo").unwrap();
    let chosen = Arc::new(std::fs::File::open(project.0.join("chosen")).unwrap());
    let host = Host::new()
        .with_app_directories(directories(&project))
        .with_documents(Arc::new(move |_: &str, access: DocumentAccess| {
            // Every handle leases the one chosen file, whose name is `photo`
            assert_eq!(access, DocumentAccess::Read);
            DocumentLease::selected_file(chosen.clone(), "photo".into(), Arc::new(()))
        }))
        .with_image_codec(Arc::new(Echo), WorkLimits::default())
        .unwrap();
    let bindings = host.endow(
        GrantSet::parse("fs.read app:/\nfs.read doc:/1\nfs.write app:/\nfs.write doc:/1").unwrap(),
    );
    let request = ImageRequest {
        max_dimension: 16,
        max_bytes: Some(32),
        ..Default::default()
    };
    let job = bindings
        .fs
        .prepare_image("doc:/1/photo", "app:/data/photo", request.clone())
        .unwrap();
    assert_eq!(
        job.execute(),
        Ok(ImageFile {
            width: 2,
            height: 1,
            size: 5,
            ..Default::default()
        })
    );
    assert_eq!(
        std::fs::read(project.0.join("data/photo")).unwrap(),
        b"photo"
    );
    // A handle whose name is not the chosen file's reads nothing
    let other = bindings
        .fs
        .prepare_image("doc:/1/other", "app:/data/other", request.clone())
        .unwrap();
    assert_eq!(
        other.execute(),
        Err(HostError::Failed("document EACCES: doc:/1/other".into()))
    );
    assert!(!project.0.join("data/other").exists());
    // With every grant, the document is still never the destination
    assert_eq!(
        bindings
            .fs
            .prepare_image("app:/data/photo", "doc:/1/photo", request.clone())
            .err(),
        Some(HostError::Failed(
            "compressImage: needs an app:/ destination and an app:/ or doc: source".into()
        ))
    );
    assert_eq!(
        std::fs::read(project.0.join("chosen/photo")).unwrap(),
        b"photo"
    );
}
