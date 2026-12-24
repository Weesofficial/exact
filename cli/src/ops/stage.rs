//! What the desktop hosts share: a prebuilt program, copied beside an app's data
//! and started as a child (LLP 1271.001 D5).
use super::dev::watch::InputWatch;
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// The program installed beside `exact`, and what it answers to `--protocol`.
pub(super) fn installed(program: &str) -> (PathBuf, Option<String>) {
    let Ok(exe) = std::env::current_exe() else {
        return (program.into(), None);
    };
    let path = exe.with_file_name(program);
    let output = Command::new(&path).arg("--protocol").output();
    let answer = output
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    (path, answer)
}

/// Start `command` and wait for `ready`, which it prints after its first frame.
/// It closes when its standard input ends.
pub(super) fn launch(command: &mut Command, limit: Duration, host: &str) -> Result<Child, String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_line(&mut line);
        let _ = sender.send(line);
        // An in-process reload can report another first frame.
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });
    if receiver
        .recv_timeout(limit)
        .is_ok_and(|s| s.trim() == "ready")
    {
        return Ok(child);
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(format!("{host} desktop did not present its first frame"))
}

/// One build of an app that `develop` can show.
pub(super) trait Product {
    fn launch(&self, root: &Path) -> Result<Child, String>;
    /// Whether two copies can run at once. Otherwise the old one closes first.
    fn overlaps(&self) -> bool;
    /// Whether the window of this build already shows what `next` would.
    fn same(&self, _next: &Self) -> bool {
        false
    }
    /// Why the open window must stay as it is.
    fn held(&self) -> Option<&'static str> {
        None
    }
}

/// How long a window has to save and end after its standard input does. A collection takes
/// up to ten seconds to report what it could not save.
const LIMIT: Duration = Duration::from_secs(30);

/// Close a window and wait until it has ended. Returns nothing when it did not end in
/// time and was stopped.
fn close(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>, String> {
    drop(child.stdin.take());
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(Some(status));
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    child.wait().map_err(|e| e.to_string())?;
    Ok(None)
}

/// The open window, and the build it shows.
struct Shown<P> {
    child: Child,
    product: P,
    builds: u64,
    /// The last reason an edit was not shown.
    refused: Option<String>,
}

/// Show the app and replace it after each saved change that builds.
/// Returns the number of completed builds when the person closes the window.
pub(super) fn develop<P: Product>(
    root: &Path,
    host: &str,
    mut inputs: InputWatch,
    current: P,
    build: impl Fn() -> Result<P, String>,
) -> Result<u64, String> {
    let mut shown = Shown {
        child: current.launch(root)?,
        product: current,
        builds: 1,
        refused: None,
    };
    loop {
        thread::sleep(Duration::from_millis(180));
        let build = |_: &mut Child| build();
        let open = |next: &P, _: &mut Child| next.launch(root);
        let status = shown.follow(host, &mut inputs, build, open, |line| eprintln!("{line}"))?;
        if let Some(status) = status {
            return if status.success() {
                Ok(shown.builds)
            } else {
                Err(format!("{host} host exited {status}"))
            };
        }
    }
}

impl<P: Product> Shown<P> {
    /// Look for a saved change once and show it. Returns the window's status when the
    /// person has closed it. A window closed during a build must not come back.
    fn follow(
        &mut self,
        host: &str,
        inputs: &mut InputWatch,
        mut build: impl FnMut(&mut Child) -> Result<P, String>,
        mut open: impl FnMut(&P, &mut Child) -> Result<Child, String>,
        mut say: impl FnMut(&str),
    ) -> Result<Option<ExitStatus>, String> {
        let closed = |child: &mut Child| child.try_wait().map_err(|e| e.to_string());
        let mut changed = false;
        if let Some(status) = closed(&mut self.child)? {
            return Ok(Some(status));
        }
        inputs.rebuild(false, |_| changed = true);
        if !changed {
            return Ok(None);
        }
        let next = build(&mut self.child);
        if let Some(status) = closed(&mut self.child)? {
            return Ok(Some(status));
        }
        let next = next.and_then(|next| match self.product.held().or(next.held()) {
            Some(why) => Err(why.to_owned()),
            None => Ok(next),
        });
        let next = match next {
            Ok(next) => next,
            Err(why) => {
                self.refuse(why, say);
                return Ok(None);
            }
        };
        if self.product.same(&next) {
            self.builds += 1;
            if self.refused.take().is_some() {
                say(&format!("The {host} window is up to date."));
            }
            return Ok(None);
        }
        let overlaps = next.overlaps();
        let candidate = match overlaps.then(|| open(&next, &mut self.child)).transpose() {
            Ok(opened) => opened,
            Err(why) => {
                self.refuse(why, say);
                return Ok(None);
            }
        };
        // The person can also close the old window while the new one opens.
        let mut ended = closed(&mut self.child)?;
        if ended.is_none() {
            let status = close(&mut self.child, LIMIT)?;
            if status.is_none() {
                say(&format!(
                    "The old {host} window did not end and was stopped. Its last change may be missing."
                ));
            }
            ended = status.filter(|status| !status.success());
        }
        if ended.is_some() {
            if let Some(mut opened) = candidate {
                close(&mut opened, LIMIT)?;
            }
            return Ok(ended);
        }
        match candidate.map_or_else(|| open(&next, &mut self.child), Ok) {
            Ok(replacement) => {
                self.child = replacement;
                self.product = next;
                self.builds += 1;
                self.refused = None;
            }
            Err(why) => {
                self.refuse(why, say);
                self.child = open(&self.product, &mut self.child)?;
            }
        }
        Ok(None)
    }

    /// A terminal's output can itself be a watched file, so say each reason once.
    fn refuse(&mut self, why: String, mut say: impl FnMut(&str)) {
        if self.refused.as_ref() != Some(&why) {
            say(&why);
        }
        self.refused = Some(why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        fs,
        io::{self, Write},
    };

    const CHILD: &str = "EXACT_STAGE_TEST_CHILD";

    /// The test `name`, started again in place of an app's window.
    fn window(name: &str) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("ops::stage::tests::{name}")])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }

    struct Page<'a>(String, &'a Cell<u32>);

    impl Product for Page<'_> {
        fn launch(&self, _: &Path) -> Result<Child, String> {
            self.1.set(self.1.get() + 1);
            Ok(window(
                "seeded_a_window_closed_during_a_build_ends_the_preview",
            ))
        }
        fn overlaps(&self) -> bool {
            true
        }
        fn same(&self, next: &Self) -> bool {
            self.0 == next.0
        }
    }

    #[test]
    fn seeded_a_window_closed_during_a_build_ends_the_preview() {
        if std::env::var_os(CHILD).is_some() {
            io::copy(&mut io::stdin(), &mut io::sink()).unwrap();
            std::process::exit(0);
        }
        let app = tempfile::tempdir().unwrap();
        let entry = app.path().join("app.contract");
        fs::write(&entry, "one").unwrap();
        let mut inputs = InputWatch::new(app.path());
        let opened = Cell::new(0);
        let first = Page("one".into(), &opened);
        let mut shown = Shown {
            child: first.launch(app.path()).unwrap(),
            product: first,
            builds: 1,
            refused: None,
        };
        let mut said = Vec::new();
        let mut save = |text: &str, leave: &str| {
            fs::write(&entry, text).unwrap();
            if shown.child.try_wait().unwrap().is_some() {
                shown.child = shown.product.launch(app.path()).unwrap();
            }
            let person = |now, child: &mut Child| {
                if leave == now {
                    close(child, Duration::MAX).unwrap();
                }
            };
            let build = |child: &mut Child| {
                person("build", child);
                match text.trim() {
                    "broken" => Err("app.contract:1:1".into()),
                    text => Ok(Page(text.into(), &opened)),
                }
            };
            let open = |next: &Page, child: &mut Child| {
                person("open", child);
                next.launch(app.path())
            };
            let say = |line: &str| said.push(line.to_owned());
            let end = shown.follow("Windows", &mut inputs, build, open, say);
            (end.unwrap().is_some(), shown.builds, opened.get())
        };
        assert_eq!(save("broken", ""), (false, 1, 1));
        assert_eq!(save("broken ", ""), (false, 1, 1));
        // An edit that leaves the app as it was leaves the window too.
        assert_eq!(save("one", ""), (false, 2, 1));
        assert_eq!(save("second", ""), (false, 3, 2));
        assert_eq!(save("three", "build"), (true, 3, 2));
        assert_eq!(save("fourth", "open"), (true, 3, 4));
        assert_eq!(
            said,
            ["app.contract:1:1", "The Windows window is up to date."]
        );
    }

    #[test]
    fn seeded_a_window_that_does_not_end_is_stopped() {
        if std::env::var_os(CHILD).is_some() {
            io::stdout().write_all(b"open\n").unwrap();
            io::stdout().flush().unwrap();
            loop {
                thread::park();
            }
        }
        let mut child = window("seeded_a_window_that_does_not_end_is_stopped");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().ends_with("open")));
        assert!(close(&mut child, Duration::from_millis(1))
            .unwrap()
            .is_none());
        assert!(child.try_wait().unwrap().is_some());
    }
}
