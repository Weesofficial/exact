#[cfg(windows)]
#[path = "support/junction.rs"]
mod junction;
#[path = "support/lookup.rs"]
mod lookup;
use exact_toolchain::*;
use flate2::{Compression, GzBuilder};
use lookup::{core_entry, core_name};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
};

struct Tree(tempfile::TempDir);
impl Tree {
    fn new() -> Self {
        // Windows can still be deleting a previous fixture when the next one starts.
        let dir = tempfile::Builder::new().rand_bytes(12).tempdir().unwrap();
        Self(dir)
    }
    fn with_core() -> Self {
        let tree = Self::new();
        lookup::stage(&tree.path().join("input").join(core_entry()));
        tree
    }
    fn path(&self) -> &std::path::Path {
        self.0.path()
    }
    fn pack(&self) -> Pack {
        Pack {
            directory: self.path().join("input"),
            commit: "a".repeat(40),
            target: TARGET.into(),
            origin: self.path().join("origin"),
        }
    }
    fn fetch(&self, hash: &str, origin: String) -> Fetch {
        Fetch {
            hash: hash.into(),
            origin,
            cache: self.path().join("cache"),
            target: TARGET.into(),
        }
    }
}
/// Every launch names its app: here a directory beside the cache, which keeps the record.
fn beside(f: &Fetch) -> PathBuf {
    f.cache.with_extension("app")
}
fn install(f: &Fetch) -> Result<Installed> {
    exact_toolchain::install(f, &beside(f))
}
fn verify(f: &Fetch) -> Result<Installed> {
    exact_toolchain::verify(f, &beside(f))
}
fn digest(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn archive(manifest: &impl serde::Serialize, names: &[(&str, &[u8], u8)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    let mut entries = vec![("manifest.json", serde_json::to_vec(manifest).unwrap(), b'0')];
    entries.extend(names.iter().map(|(p, b, t)| (*p, b.to_vec(), *t)));
    for (name, bytes, kind) in entries {
        let mut header = tar::Header::new_ustar();
        // Raw path bytes retain the unsafe-path mutation the tar writer would reject.
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(tar::EntryType::new(kind));
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append(&header, &bytes[..]).unwrap();
    }
    let raw = tar.into_inner().unwrap();
    let mut gzip = GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), Compression::default());
    gzip.write_all(&raw).unwrap();
    gzip.finish().unwrap()
}
fn manifest() -> Manifest {
    Manifest {
        version: 2,
        component: Component::Core,
        parts: BTreeMap::new(),
        commit: "a".repeat(40),
        target: TARGET.into(),
        files: BTreeMap::from([(
            core_entry().into(),
            File {
                sha256: digest(b"ok"),
                bytes: 2,
                executable: false,
            },
        )]),
    }
}
fn accept_archive(
    listener: &TcpListener,
    expected: &str,
    finished: impl Fn() -> bool,
) -> Option<TcpStream> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(20);
    let prefix = format!("GET /{expected}.tar.gz ");
    listener.set_nonblocking(true).unwrap();
    while !finished() {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .expect("bootstrap never fetched the expected archive");
        let mut socket = match listener.accept() {
            Ok((socket, _)) => socket,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(e) => panic!("archive origin: {e}"),
        };
        socket.set_nonblocking(false).unwrap();
        socket.set_read_timeout(Some(remaining)).unwrap();
        let mut lines = BufReader::new(&socket)
            .lines()
            .map_while(std::io::Result::ok);
        let Some(request) = lines.next() else {
            continue;
        };
        if !lines.any(|line| line.is_empty()) {
            continue;
        }
        if request.starts_with(&prefix) {
            return Some(socket);
        }
        let _ = socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    None
}
fn serve(bytes: Vec<u8>, expected: String) -> (String, std::thread::JoinHandle<()>) {
    serve_all(vec![(bytes, expected)])
}
fn serve_all(replies: Vec<(Vec<u8>, String)>) -> (String, std::thread::JoinHandle<()>) {
    serve_delayed(replies, std::time::Duration::ZERO, || false)
}
fn serve_delayed(
    replies: Vec<(Vec<u8>, String)>,
    delay: std::time::Duration,
    finished: impl Fn() -> bool + Send + 'static,
) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        for (bytes, expected) in replies {
            let Some(mut socket) = accept_archive(&listener, &expected, &finished) else {
                return;
            };
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
            let response = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .and_then(|()| socket.write_all(&bytes));
            if delay.is_zero() {
                response.unwrap();
            }
        }
    });
    (url, thread)
}
fn refused(tree: &Tree, bytes: Vec<u8>, expected: &str) {
    let hash = digest(&bytes);
    let (url, server) = serve(bytes, hash.clone());
    let e = install(&tree.fetch(&hash, url)).unwrap_err();
    server.join().unwrap();
    assert_eq!(e.code, expected, "{e}");
    assert!(!tree.path().join("cache").join(hash).exists());
    assert!(!tree.path().join("escape").exists());
}
#[test]
fn reproducible_pack_and_two_apps_share_one_fetch() {
    let tree = Tree::with_core();
    let first = pack(&tree.pack()).unwrap();
    let second = pack(&tree.pack()).unwrap();
    assert_eq!(first.hash, second.hash);
    let bytes = std::fs::read(
        tree.path()
            .join("origin")
            .join(format!("{}.tar.gz", first.hash)),
    )
    .unwrap();
    assert_eq!(digest(&bytes), first.hash);
    let (url, server) = serve(bytes, first.hash.clone());
    let mut other = TcpStream::connect(url.strip_prefix("http://").unwrap()).unwrap();
    other
        .write_all(b"GET /other HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let status = BufReader::new(other).lines().next().unwrap().unwrap();
    assert_eq!(status, "HTTP/1.1 404 Not Found");
    let first_app = install(&tree.fetch(&first.hash, url.clone())).unwrap();
    server.join().unwrap();
    assert!(first_app.fetched_bytes > 0);
    // The real HTTP origin is stopped: another app with this pin must fetch nothing.
    let second_app = install(&tree.fetch(&first.hash, url)).unwrap();
    assert_eq!(first_app.directory, second_app.directory);
    assert_eq!(second_app.fetched_bytes, 0);
}
#[test]
fn seeded_wrong_hash() {
    let tree = Tree::new();
    let hash = "0".repeat(64);
    let (url, server) = serve(
        archive(&manifest(), &[(core_entry(), b"ok", b'0')]),
        hash.clone(),
    );
    assert_eq!(
        install(&tree.fetch(&hash, url)).unwrap_err().code,
        "toolchain.hash-mismatch"
    );
    server.join().unwrap();
}
#[test]
fn seeded_truncated_archive() {
    let tree = Tree::new();
    let mut bytes = archive(&manifest(), &[(core_entry(), b"ok", b'0')]);
    bytes.truncate(bytes.len() - 5);
    refused(&tree, bytes, "toolchain.archive-truncated");
}
#[test]
fn seeded_manifest_file_mismatch() {
    let tree = Tree::new();
    refused(
        &tree,
        archive(&manifest(), &[(core_entry(), b"NO", b'0')]),
        "toolchain.manifest-mismatch",
    );
}
#[test]
fn seeded_escape_and_links() {
    let tree = Tree::new();
    for (path, kind) in [
        ("../escape", b'0'),
        ("/escape", b'0'),
        ("bin/link", b'2'),
        ("bin/hard", b'1'),
    ] {
        refused(
            &tree,
            archive(&manifest(), &[(path, b"ok", kind)]),
            "toolchain.unsafe-path",
        );
    }
}
#[test]
fn seeded_manifest_fields() {
    let tree = Tree::new();
    let good = manifest();
    // Exhaustive destructuring makes a newly added field demand a mutation here.
    let Manifest {
        version,
        commit,
        target,
        files,
        component,
        parts,
    } = good.clone();
    let File {
        sha256,
        bytes,
        executable,
    } = files[core_entry()].clone();
    assert_eq!(component, Component::Core);
    assert!(parts.is_empty());
    let mut seeds = vec![];
    let mut m = good.clone();
    m.component = Component::Javascript;
    seeds.push(m);
    for name in ["unknown", "core"] {
        let mut m = good.clone();
        m.parts.insert(
            name.into(),
            Part {
                sha256: "a".repeat(64),
                archive_bytes: 1,
            },
        );
        seeds.push(m);
    }
    let mut m = good.clone();
    m.version = version + 1;
    seeds.push(m);
    let mut m = good.clone();
    m.commit = format!("{commit}x");
    seeds.push(m);
    let mut m = good.clone();
    m.target = format!("{target}-other");
    seeds.push(m);
    let mut m = good.clone();
    m.files.clear();
    seeds.push(m);
    let mut m = good.clone();
    m.files.get_mut(core_entry()).unwrap().sha256 = format!("{sha256}0");
    seeds.push(m);
    let mut m = good.clone();
    m.files.get_mut(core_entry()).unwrap().bytes = bytes + 1;
    seeds.push(m);
    let mut m = good.clone();
    m.files.get_mut(core_entry()).unwrap().executable = !executable;
    seeds.push(m);
    for m in seeds {
        refused(
            &tree,
            archive(&m, &[(core_entry(), b"ok", b'0')]),
            "toolchain.manifest-mismatch",
        );
    }
    refused(
        &tree,
        archive(&good, &[(core_entry(), b"ok", b'0'), ("extra", b"x", b'0')]),
        "toolchain.manifest-mismatch",
    );
    refused(
        &tree,
        archive(
            &good,
            &[(core_entry(), b"ok", b'0'), (core_entry(), b"ok", b'0')],
        ),
        "toolchain.manifest-mismatch",
    );
}
#[test]
fn seeded_cache_tamper_is_refused_without_execution() {
    let (_tree, fetch, installed) = installed_core();
    std::fs::write(installed.directory.join(core_entry()), "changed").unwrap();
    assert_eq!(
        install(&fetch).unwrap_err().code,
        "toolchain.manifest-mismatch"
    );
}

#[test]
fn seeded_pin_shape_and_missing_pin() {
    let tree = Tree::new();
    for value in [
        serde_json::json!({}),
        serde_json::json!({"toolchain": 3}),
        serde_json::json!({"toolchain": "sha256:short"}),
        serde_json::json!({"toolchain": format!("sha256:{}", "A".repeat(64))}),
    ] {
        std::fs::write(tree.path().join("app.json"), value.to_string()).unwrap();
        assert_eq!(pin(tree.path()).unwrap_err().code, "toolchain.pin-invalid");
    }
    let hash = "a".repeat(64);
    std::fs::write(
        tree.path().join("app.json"),
        serde_json::json!({"toolchain":format!("sha256:{hash}")}).to_string(),
    )
    .unwrap();
    assert_eq!(pin(tree.path()).unwrap(), hash);
}

#[test]
fn seeded_pack_link_and_missing_executable() {
    let tree = Tree::with_core();
    let input = tree.path().join("input");
    #[cfg(unix)]
    std::os::unix::fs::symlink("bin", input.join("link")).unwrap();
    #[cfg(windows)]
    junction::create(&input, "bin");
    assert_eq!(
        pack(&tree.pack()).unwrap_err().code,
        "toolchain.unsafe-path"
    );
    #[cfg(unix)]
    std::fs::remove_file(input.join("link")).unwrap();
    #[cfg(windows)]
    std::fs::remove_dir(input.join("link")).unwrap();
    std::fs::remove_file(tree.path().join("input").join(core_entry())).unwrap();
    assert_eq!(
        pack(&tree.pack()).unwrap_err().code,
        "toolchain.manifest-mismatch"
    );
}

#[test]
fn archive_contains_exactly_one_exact_executable() {
    let tree = Tree::with_core();
    let good = pack(&tree.pack()).unwrap();
    assert_eq!(
        good.files
            .keys()
            .filter(|p| p.starts_with("bin/exact"))
            .count(),
        1
    );
    for name in ["exact-session", "exact-static-web"] {
        lookup::stage(&tree.path().join("input/bin").join(name));
        assert_eq!(
            pack(&tree.pack()).unwrap_err().code,
            "toolchain.extra-executable"
        );
        std::fs::remove_file(tree.path().join("input/bin").join(name)).unwrap();
    }
}

#[test]
fn seeded_incomplete_install_has_no_completion_marker() {
    let (_tree, fetch, installed) = installed_core();
    let _ = std::fs::remove_file(installed.directory.join(".complete.json"));
    assert_eq!(
        install(&fetch).unwrap_err().code,
        "toolchain.incomplete-cache"
    );
}

fn javascript(tree: &Tree) -> Packed {
    lookup::stage(
        &tree
            .path()
            .join("javascript")
            .join(component_entry(Component::Javascript, TARGET)),
    );
    let mut p = tree.pack();
    p.directory = tree.path().join("javascript");
    pack_component(&p, Component::Javascript, BTreeMap::new()).unwrap()
}
fn core_with_part(p: &Packed) -> Manifest {
    let mut core = manifest();
    core.parts.insert(
        "javascript".into(),
        Part {
            sha256: p.hash.clone(),
            archive_bytes: p.archive_bytes,
        },
    );
    core.parts.insert(
        "browser".into(),
        Part {
            sha256: "b".repeat(64),
            archive_bytes: 1,
        },
    );
    core
}

#[test]
fn motion_is_portable_and_only_a_gesture_build_selects_it() {
    let tree = Tree::new();
    let mut request = tree.pack();
    request.directory = tree.path().join("web-motion");
    std::fs::create_dir(&request.directory).unwrap();
    let module = b"\0asm\x01\0\0\0";
    std::fs::write(request.directory.join("motion.wasm"), module).unwrap();
    assert!(pack_component(&request, Component::WebMotion, BTreeMap::new()).is_err());
    request.target = "any".into();
    let part = pack_component(&request, Component::WebMotion, BTreeMap::new()).unwrap();
    let mut core = manifest();
    core.parts.insert(
        "web-motion".into(),
        Part {
            sha256: part.hash.clone(),
            archive_bytes: part.archive_bytes,
        },
    );
    let fetch = tree.fetch(&part.hash, String::new());
    assert!(part_directories(&fetch, &core).is_empty());
    for usage in [Use::Hostless, Use::WebBuild, Use::Browser] {
        assert!(!parts_for(usage).contains(&"web-motion"));
    }
    assert_eq!(parts_for(Use::WebMotion), &["web-motion"]);
    for host in Target::ALL {
        Component::WebMotion
            .accepts_host_target("any", host.tag())
            .unwrap();
    }
}

#[test]
fn seeded_typescript_requires_both_commands_and_their_host() {
    let component = Component::from_part_name("typescript").expect("a TypeScript part");
    let tree = Tree::new();
    let request = tree.pack();
    let pack = || pack_component(&request, component, BTreeMap::new());
    let checker = request.directory.join(component_entry(component, TARGET));
    let bundler = request
        .directory
        .join("bin/esbuild")
        .with_extension(std::env::consts::EXE_EXTENSION);
    lookup::stage(&checker);
    for lib in ["lib.dom.d.ts", "lib.es2020.d.ts"] {
        std::fs::write(checker.with_file_name(lib), "library").unwrap();
    }
    assert_eq!(pack().unwrap_err().code, "toolchain.manifest-mismatch");
    lookup::stage(&bundler);
    let part = pack().unwrap();
    let dom = checker.with_file_name("lib.dom.d.ts");
    std::fs::remove_file(&dom).unwrap();
    assert_eq!(pack().unwrap_err().code, "toolchain.manifest-mismatch");
    std::fs::write(dom, "library").unwrap();
    std::fs::remove_file(checker).unwrap();
    assert_eq!(pack().unwrap_err().code, "toolchain.manifest-mismatch");
    assert!(component.validate_pack_target("any").is_err());
    for host in Target::ALL {
        assert_eq!(
            component.accepts_host_target(TARGET, host.tag()).is_ok(),
            host.tag() == TARGET
        );
    }
    let mut core = manifest();
    core.parts.insert(
        "typescript".into(),
        Part {
            sha256: part.hash.clone(),
            archive_bytes: part.archive_bytes,
        },
    );
    let fetch = tree.fetch(&part.hash, String::new());
    assert!(part_directories(&fetch, &core).is_empty());
    assert_eq!(parts_for(Use::WebTypescript), &["typescript"]);
    for usage in [Use::Hostless, Use::WebBuild, Use::Browser] {
        assert!(!parts_for(usage).contains(&"typescript"));
    }
}

#[test]
fn rust_publication_selects_both_pins_and_keeps_the_evaluator_off_path() {
    assert_eq!(parts_for(Use::WebBake), &["managed-rust", "web-bake"]);
    for usage in [Use::Hostless, Use::WebBuild, Use::WebMotion, Use::Browser] {
        assert!(parts_for(usage)
            .iter()
            .all(|part| !matches!(*part, "web-bake" | "managed-rust")));
    }
    let mut core = manifest();
    let hash = "e".repeat(64);
    core.parts.insert(
        "web-bake".into(),
        Part {
            sha256: hash.clone(),
            archive_bytes: 100,
        },
    );
    let tree = Tree::new();
    let fetch = tree.fetch(&hash, String::new());
    assert!(part_directories(&fetch, &core).is_empty());
    assert!(Component::WebBake.validate_pack_target("any").is_err());
    for host in Target::ALL {
        Component::WebBake
            .accepts_host_target(host.tag(), host.tag())
            .unwrap();
    }
    assert_eq!(
        component_entry(Component::WebBake, Target::WindowsX64.tag()),
        "libexec/exact-web-bake.exe"
    );
}

fn two_parts(tree: &Tree) -> (Manifest, [Packed; 2]) {
    let javascript = javascript(tree);
    let helper = tree.path().join("browser/session/web");
    std::fs::create_dir_all(&helper).unwrap();
    std::fs::write(helper.join("helper.mjs"), "browser driver").unwrap();
    let mut p = tree.pack();
    p.directory = tree.path().join("browser");
    let browser = pack_component(&p, Component::Browser, BTreeMap::new()).unwrap();
    let mut core = core_with_part(&javascript);
    core.parts.insert(
        "browser".into(),
        Part {
            sha256: browser.hash.clone(),
            archive_bytes: browser.archive_bytes,
        },
    );
    (core, [javascript, browser])
}

fn replies(tree: &Tree, parts: &[Packed]) -> Vec<(Vec<u8>, String)> {
    parts
        .iter()
        .map(|p| {
            (
                std::fs::read(tree.pack().origin.join(format!("{}.tar.gz", p.hash))).unwrap(),
                p.hash.clone(),
            )
        })
        .collect()
}

#[test]
fn native_builders_fetch_only_the_selected_pin_once() {
    for (usage, component, name) in [
        (
            Use::AndroidBuild,
            Component::AndroidBuilder,
            "android-builder",
        ),
        (Use::MacosBuild, Component::MacosHost, "macos-host"),
    ] {
        assert_eq!(parts_for(usage), &[name]);
        if component.validate_pack_target(TARGET).is_err() {
            continue;
        }
        let tree = Tree::new();
        let pack = tree.pack();
        let entry = pack.directory.join(component_entry(component, TARGET));
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(entry, "fixture").unwrap();
        let part = pack_component(&pack, component, BTreeMap::new()).unwrap();
        let mut core = manifest();
        let (url, server) = serve_all(replies(&tree, std::slice::from_ref(&part)));
        let fetch = tree.fetch(&"a".repeat(64), url);
        let install =
            |core: &Manifest, usage| install_parts(&fetch, core, usage, &[name], &beside(&fetch));
        assert_eq!(
            install(&core, usage).unwrap_err().code,
            "toolchain.unpinned-part"
        );
        core.parts.insert(
            name.into(),
            Part {
                sha256: part.hash,
                archive_bytes: part.archive_bytes,
            },
        );
        if component == Component::AndroidBuilder {
            for target in Target::ALL {
                let host = Fetch {
                    target: target.tag().into(),
                    ..fetch.clone()
                };
                let on_path = part_directories(&host, &core).contains_key(name);
                assert_eq!(on_path, !Target::windows(target.tag()));
            }
        }
        assert_eq!(
            install(&core, Use::Hostless).unwrap_err().code,
            "toolchain.unused-part"
        );
        assert!(!fetch.cache.exists());
        assert_eq!(
            install(&core, usage).unwrap()[name].fetched_bytes,
            part.archive_bytes
        );
        server.join().unwrap();
        assert_eq!(install(&core, usage).unwrap()[name].fetched_bytes, 0);
    }
}

#[test]
fn only_a_used_part_is_fetched_from_the_real_origin() {
    let tree = Tree::new();
    let (core, parts) = two_parts(&tree);
    let (url, server) = serve_all(replies(&tree, &parts));
    let fetch = tree.fetch(&"a".repeat(64), url);
    for usage in [Use::Hostless, Use::WebBuild] {
        assert!(install_parts(&fetch, &core, usage, &[], &beside(&fetch))
            .unwrap()
            .is_empty());
        assert!(!fetch.cache.exists());
    }
    let installed = install_parts(
        &fetch,
        &core,
        Use::Browser,
        parts_for(Use::Browser),
        &beside(&fetch),
    )
    .unwrap();
    server.join().unwrap();
    assert_eq!(installed.len(), 2);
    assert!(installed["javascript"]
        .directory
        .join(component_entry(Component::Javascript, TARGET))
        .is_file());
    assert!(installed["browser"]
        .directory
        .join("session/web/helper.mjs")
        .is_file());
    assert_eq!(
        installed["javascript"].fetched_bytes,
        parts[0].archive_bytes
    );
    assert_eq!(installed["browser"].fetched_bytes, parts[1].archive_bytes);
    assert!(install_parts(
        &fetch,
        &core,
        Use::Browser,
        parts_for(Use::Browser),
        &beside(&fetch)
    )
    .unwrap()
    .values()
    .all(|p| p.fetched_bytes == 0));
}

#[cfg(debug_assertions)]
#[test]
fn seeded_optional_parts_share_the_origin_deadline() {
    const CHILD: &str = "EXACT_PART_DEADLINE_TEST_CHILD";
    // Each reply fits alone, but the pair takes longer than one deadline. The other
    // 1.6 s are for the first install, which is slow on a machine under parallel load.
    const BUDGET_MS: u64 = 4_000;
    if std::env::var_os(CHILD).is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "seeded_optional_parts_share_the_origin_deadline",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("EXACT_TOOLCHAIN_FETCH_TIMEOUT_MS", BUDGET_MS.to_string())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    let tree = Tree::new();
    let (core, parts) = two_parts(&tree);
    // The first install can exhaust the shared deadline before a second request is sent.
    let (done, finished) = std::sync::mpsc::channel();
    let (url, server) = serve_delayed(
        replies(&tree, &parts),
        std::time::Duration::from_millis(BUDGET_MS * 3 / 5),
        move || finished.try_recv().is_ok(),
    );
    let fetch = tree.fetch(&"a".repeat(64), url);
    let result = install_parts(
        &fetch,
        &core,
        Use::Browser,
        parts_for(Use::Browser),
        &beside(&fetch),
    );
    let _ = done.send(());
    server.join().unwrap();
    assert!(
        matches!(result, Err(ref e) if e.code == "toolchain.origin-timeout"),
        "optional parts started fresh deadlines: {result:?}"
    );
    assert!(fetch.cache.join(&parts[0].hash).is_dir());
    assert!(!fetch.cache.join(&parts[1].hash).exists());
}
#[test]
fn seeded_unused_and_unpinned_parts_are_refused_before_fetch() {
    let tree = Tree::new();
    let p = javascript(&tree);
    let fetch = tree.fetch(&"a".repeat(64), "origin must never be contacted".into());
    let mut core = core_with_part(&p);
    assert_eq!(
        install_parts(
            &fetch,
            &core,
            Use::Hostless,
            &["javascript"],
            &beside(&fetch)
        )
        .unwrap_err()
        .code,
        "toolchain.unused-part"
    );
    assert_eq!(
        install_parts(
            &fetch,
            &core,
            Use::WebBuild,
            &["javascript"],
            &beside(&fetch)
        )
        .unwrap_err()
        .code,
        "toolchain.unused-part"
    );
    core.parts.clear();
    assert_eq!(
        install_parts(
            &fetch,
            &core,
            Use::Browser,
            parts_for(Use::Browser),
            &beside(&fetch)
        )
        .unwrap_err()
        .code,
        "toolchain.unpinned-part"
    );
    assert!(!fetch.cache.exists());
}
#[test]
fn seeded_part_fields_refuse_wrong_hash_and_size() {
    let tree = Tree::new();
    let p = javascript(&tree);
    let Part {
        sha256,
        archive_bytes,
    } = core_with_part(&p).parts["javascript"].clone();
    for (hash, size, expected) in [
        ("0".repeat(64), archive_bytes, "toolchain.hash-mismatch"),
        (sha256, archive_bytes + 1, "toolchain.part-mismatch"),
    ] {
        let bytes = std::fs::read(tree.pack().origin.join(format!("{}.tar.gz", p.hash))).unwrap();
        let (url, server) = serve(bytes, hash.clone());
        let mut core = core_with_part(&p);
        core.parts.insert(
            "javascript".into(),
            Part {
                sha256: hash,
                archive_bytes: size,
            },
        );
        let f = tree.fetch(&"a".repeat(64), url);
        assert_eq!(
            install_parts(
                &f,
                &core,
                Use::Browser,
                parts_for(Use::Browser),
                &beside(&f)
            )
            .unwrap_err()
            .code,
            expected
        );
        server.join().unwrap();
    }
}

#[test]
fn seeded_same_size_edit_is_refused_by_full_verification() {
    let (_tree, fetch, installed) = installed_core();
    let file = installed.directory.join(core_entry());
    let old = std::fs::metadata(&file).unwrap().modified().unwrap();
    let n = std::fs::metadata(&file).unwrap().len() as usize;
    std::fs::write(&file, vec![b'x'; n]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(old))
        .unwrap();
    assert_eq!(
        verify(&fetch).unwrap_err().code,
        "toolchain.manifest-mismatch"
    );
}

#[test]
fn seeded_unlisted_session_executable_is_refused() {
    let (_tree, fetch, installed) = installed_core();
    let alias = installed.directory.join("bin/exact-session");
    assert!(!alias.exists());
    verify(&fetch).unwrap();
    std::fs::write(alias, b"second executable").unwrap();
    assert_eq!(
        install(&fetch).unwrap_err().code,
        "toolchain.manifest-mismatch"
    );
}

#[test]
fn warm_install_is_taken_on_its_app_record_and_on_no_other() {
    let tree = Tree::with_core();
    let p = pack(&tree.pack()).unwrap();
    let origin = tree.pack().origin;
    let fetch = tree.fetch(&p.hash, origin.to_str().unwrap().into());
    install(&fetch).unwrap();
    std::fs::rename(&origin, origin.with_extension("away")).unwrap();
    // The app that kept the record asks nothing of the origin; another app has no record.
    assert_eq!(install(&fetch).unwrap().fetched_bytes, 0);
    let refused = exact_toolchain::install(&fetch, &tree.path().join("another")).unwrap_err();
    assert_eq!(refused.code, "toolchain.origin-unchecked");
}

#[test]
fn seeded_cache_under_its_origin_is_refused_whatever_entry_it_holds() {
    let tree = Tree::with_core();
    let p = pack(&tree.pack()).unwrap();
    let origin = tree.pack().origin;
    let fetch = tree.fetch(&p.hash, origin.to_str().unwrap().into());
    install(&fetch).unwrap();
    // The origin's writer holds a complete entry in a cache under the origin.
    let cache = origin.join("cache");
    std::fs::rename(&fetch.cache, &cache).unwrap();
    let under = Fetch { cache, ..fetch };
    assert_eq!(
        install(&under).unwrap_err().code,
        "toolchain.directory-overlap"
    );
}

#[test]
fn only_explicit_verification_needs_the_retained_archive() {
    let (_tree, fetch, _) = installed_core();
    verify(&fetch).unwrap();
    let archive = fetch.cache.join(format!("{}.tar.gz", fetch.hash));
    std::fs::remove_file(&archive).unwrap();
    assert_eq!(install(&fetch).unwrap().fetched_bytes, 0);
    std::fs::write(archive, b"changed archive").unwrap();
    assert_eq!(install(&fetch).unwrap().fetched_bytes, 0);
    assert_eq!(verify(&fetch).unwrap_err().code, "toolchain.hash-mismatch");
}

#[test]
#[cfg_attr(unix, ignore = "the unit toolchain-pack runs it")]
fn packs_keep_complete_records_and_shared_parts() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pack_test.py");
    assert!(
        std::process::Command::new(if cfg!(windows) { "python" } else { "python3" })
            .arg(script)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn seeded_missing_or_unknown_manifest_fields_are_refused() {
    let tree = Tree::new();
    let mut base = serde_json::to_value(manifest()).unwrap();
    base["parts"] = serde_json::json!({"javascript":{"sha256":"a".repeat(64),"archive_bytes":1}});
    let core_file = format!("/files/{}", core_entry().replace('/', "~1"));
    for pointer in ["", &core_file, "/parts/javascript"] {
        let keys: Vec<String> = base
            .pointer(pointer)
            .unwrap()
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        for key in keys {
            let mut seed = base.clone();
            seed.pointer_mut(pointer)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(&key);
            refused(
                &tree,
                archive(&seed, &[(core_entry(), b"ok", b'0')]),
                "toolchain.manifest-mismatch",
            );
        }
        let mut seed = base.clone();
        seed.pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("unknown".into(), serde_json::json!(true));
        refused(
            &tree,
            archive(&seed, &[(core_entry(), b"ok", b'0')]),
            "toolchain.manifest-mismatch",
        );
    }
}

#[test]
#[cfg(unix)]
fn seeded_non_utf8_bootstrap_input_has_a_named_refusal() {
    use std::os::unix::ffi::OsStringExt;
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_exact-bootstrap"))
        .arg(std::ffi::OsString::from_vec(vec![255]))
        .args(["origin", "cache", "--", "version"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("UTF-8"));
}

/// An origin for two installs of one pin. It answers the second request first and holds the
/// first until `release`, so the first installer has passed its "already installed?" check and
/// finds the pin installed by someone else when it publishes.
struct Held {
    url: String,
    first_arrived: std::sync::mpsc::Receiver<()>,
    release: std::sync::mpsc::Sender<()>,
    server: std::thread::JoinHandle<()>,
}
fn held(bytes: Vec<u8>, expected: String) -> Held {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (arrived, first_arrived) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let request = || accept_archive(&listener, &expected, || false).unwrap();
        let reply = |mut socket: std::net::TcpStream| {
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            socket.write_all(&bytes).unwrap();
        };
        let first = request();
        arrived.send(()).unwrap();
        reply(request());
        released.recv().unwrap();
        reply(first);
    });
    Held {
        url,
        first_arrived,
        release,
        server,
    }
}
fn packed_runnable() -> (Tree, Packed, Vec<u8>) {
    let tree = Tree::with_core();
    let p = pack(&tree.pack()).unwrap();
    let bytes = std::fs::read(tree.pack().origin.join(format!("{}.tar.gz", p.hash))).unwrap();
    (tree, p, bytes)
}

fn installed_core() -> (Tree, Fetch, Installed) {
    let (tree, p, bytes) = packed_runnable();
    let (url, server) = serve(bytes, p.hash.clone());
    let fetch = tree.fetch(&p.hash, url);
    let installed = install(&fetch).unwrap();
    server.join().unwrap();
    (tree, fetch, installed)
}

/// Two installers of one pin both succeed with one complete directory and leave no stage.
fn assert_one_installed(fetch: &Fetch, a: &Installed, b: &Installed) {
    assert_eq!(a.directory, b.directory);
    assert_eq!(install(fetch).unwrap().fetched_bytes, 0);
    let mut entries: Vec<String> = std::fs::read_dir(&fetch.cache)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with('.'))
        .collect();
    entries.sort();
    assert!(entries.is_empty(), "stages left behind: {entries:?}");
}
#[test]
fn two_threads_install_one_pin_at_once() {
    let (tree, p, bytes) = packed_runnable();
    let origin = held(bytes, p.hash.clone());
    let fetch = tree.fetch(&p.hash, origin.url.clone());
    let first = {
        let fetch = fetch.clone();
        std::thread::spawn(move || install(&fetch))
    };
    origin.first_arrived.recv().unwrap();
    let second = install(&fetch).unwrap();
    origin.release.send(()).unwrap();
    let first = first.join().unwrap().unwrap();
    origin.server.join().unwrap();
    assert!(first.fetched_bytes > 0 && second.fetched_bytes > 0);
    assert_one_installed(&fetch, &first, &second);
}
#[test]
fn two_processes_install_one_pin_at_once() {
    let (tree, p, bytes) = packed_runnable();
    let origin = held(bytes, p.hash.clone());
    let app = tree.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(
        app.join("app.json"),
        format!("{{\"toolchain\":\"sha256:{}\"}}", p.hash),
    )
    .unwrap();
    let fetch = tree.fetch(&p.hash, origin.url.clone());
    let bootstrap = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_exact-bootstrap"))
            .arg(&app)
            .arg(&origin.url)
            .arg(&fetch.cache)
            .args(["--", core_name()])
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let first = bootstrap();
    origin.first_arrived.recv().unwrap();
    let second = bootstrap().wait_with_output().unwrap();
    origin.release.send(()).unwrap();
    let first = first.wait_with_output().unwrap();
    origin.server.join().unwrap();
    for out in [&first, &second] {
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        assert!(stderr.contains("fetched_bytes=") && !stderr.contains("fetched_bytes=0"));
    }
    let directory = fetch.cache.join(&p.hash);
    let installed = Installed {
        directory,
        fetched_bytes: 0,
    };
    assert_one_installed(&fetch, &installed, &installed);
}
#[test]
fn install_sweeps_old_stages_and_leaves_live_attempts_alone() {
    let (tree, p, bytes) = packed_runnable();
    let (url, server) = serve(bytes, p.hash.clone());
    let fetch = tree.fetch(&p.hash, url);
    std::fs::create_dir_all(&fetch.cache).unwrap();
    // A second installer in this process must skip its first choice of name.
    let live: Vec<_> = [
        format!(".{}-{}", p.hash, std::process::id()),
        format!(".{}.{}.0.stage", p.hash, std::process::id()),
    ]
    .iter()
    .map(|name| fetch.cache.join(name))
    .collect();
    for stage in &live {
        std::fs::create_dir(stage).unwrap();
    }
    let stale = fetch.cache.join(format!(".{}.1.0.stage", "b".repeat(64)));
    let young = fetch.cache.join(format!(".{}.1.0.stage", "c".repeat(64)));
    for stage in [&stale, &young] {
        std::fs::create_dir_all(stage.join("bin")).unwrap();
        std::fs::write(stage.join(core_entry()), b"half written").unwrap();
    }
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
    std::fs::set_times(&stale, std::fs::FileTimes::new().set_modified(old)).unwrap();
    let installed = install(&fetch).unwrap();
    server.join().unwrap();
    assert!(installed.fetched_bytes > 0);
    for stage in &live {
        assert!(stage.is_dir(), "{} was removed", stage.display());
    }
    assert!(!stale.exists(), "a stale stage survived the next install");
    assert!(young.join(core_entry()).is_file());
}
#[test]
fn concurrent_fixture_names_stay_distinct_across_batches() {
    let mut names = std::collections::BTreeSet::new();
    for _ in 0..2 {
        let start = std::sync::Arc::new(std::sync::Barrier::new(16));
        let trees: Vec<Tree> = (0..16)
            .map(|_| {
                let start = start.clone();
                std::thread::spawn(move || {
                    start.wait();
                    Tree::new()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        for tree in &trees {
            assert!(
                names.insert(tree.path().to_owned()),
                "a fixture reused a tree name"
            );
        }
    }
}
