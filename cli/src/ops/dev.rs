//! `exact dev`: local web development server with live reload and interactive
//! platform shortcuts, including human iOS Simulator targets (LLP 1199).

#[cfg(test)]
mod interactive_tests;
mod ios;
mod server;
mod terminal;
pub(super) mod watch;

use exact_apple_tool::{
    build::resident::{InteractiveHost, Publication, Resident},
    interactive::{self, HumanSimulator, Selection},
};
use exact_diag::{ids, Diagnostic};
use exact_op::{Outcome, Request, Verdict};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use server::DevServer;
use terminal::TerminalGuard;
use watch::{InputWatch, SourceTarget};

const DEV_SESSION: &str = "dev-interactive";
const DEFAULT_IOS_URL: &str = "exact3:///";

pub fn run(request: &Request) -> Outcome {
    let app = request.cwd.clone();
    if !app.join("app.contract").is_file() {
        return Outcome::refused(vec![Diagnostic::new(
            ids::DEV_NO_APP,
            "no `app.contract` in the current directory",
        )
        .lost("The development launcher did not start.")
        .expected("a directory containing `app.contract`")
        .fix(super::help::step("dev", "See `exact dev` usage"))]);
    }

    let host = request.host;
    if host == Some("linux") {
        return super::linux::dev(request);
    }
    if host == Some("windows") {
        return super::windows::dev(request);
    }
    let pick = request.flag("pick");
    let once = request.flag("once");
    let port = request.integer("port").map(|p| p as u16);
    let lan = request.flag("lan");
    let sim_arg = request.string("sim");
    let can_tty = !request.flag("no-interactive")
        && !once
        && !request.flag("json")
        && terminal::interactive_tty();

    if pick && (!can_tty || matches!(host, Some("web" | "macos"))) {
        let reason = match host {
            Some("web") => "`--pick` selects an iOS Simulator and cannot be combined with host `web`",
            Some("macos") => {
                "`--pick` selects an iOS Simulator and cannot be combined with host `macos`"
            }
            _ => "`--pick` requires an interactive terminal (cannot be used with `--once`, `--json`, `--no-interactive`, or non-TTY stdio)",
        };
        return Outcome::refused(vec![refused(reason, Some("--sim <udid|name>"))]);
    }

    if once {
        return run_once(&app, host, sim_arg);
    }

    let start_web = |inputs: &mut InputWatch| -> Result<DevServer, String> {
        let mut server = DevServer::bind(app.clone(), port, lan)?;
        let first = server.rebuild();
        eprintln!("exact dev: serving {}", server.url());
        if lan {
            eprintln!("exact dev: replace 127.0.0.1 with this computer's LAN IPv4 address");
        }
        report_build(inputs, first);
        Ok(server)
    };

    // A save during startup must still be visible to the first poll.
    let mut inputs = InputWatch::new(&app);
    if host == Some("macos") {
        inputs.watch_typescript();
    }
    let mut last_poll = Instant::now();
    let mut interval = poll_interval(host == Some("macos"), Duration::ZERO);

    // `exact dev macos` runs strictly native without starting `DevServer` or invoking
    // `exact-static-web` unless the user explicitly presses `w` (`LLP 1258.002` D1).
    let mut server: Option<DevServer> = if host == Some("macos") {
        None
    } else {
        match start_web(&mut inputs) {
            Ok(server) => Some(server),
            Err(err) => return Outcome::refused(vec![refused(err, None)]),
        }
    };

    let mut term = if can_tty {
        match TerminalGuard::enter() {
            Ok(guard) if guard.is_raw() => Some(guard),
            Ok(_) => None,
            Err(err) => {
                eprintln!("exact dev: interactive keys unavailable ({err})");
                None
            }
        }
    } else {
        None
    };
    let interactive = term.is_some();

    let mut ios = IosRunner::new(app.clone());
    let mut macos = MacosRunner::new(app.clone());
    if let (Some("web"), Some(s)) = (host, server.as_ref()) {
        open_browser(&s.url());
    }
    let launch = match host {
        Some("ios") => ios.launch(sim_arg, pick, &mut term),
        Some("macos") => macos.launch(&mut inputs).map_err(Into::into),
        _ => Ok(()),
    };
    if let Err(err) = launch {
        return Outcome::refused(vec![launch_refusal(&app, err)]);
    }

    if interactive {
        print_keybar();
    }

    let mut stdin = io::stdin();
    let mut byte = [0u8; 1];

    loop {
        let mut manual = false;
        if interactive {
            match stdin.read(&mut byte) {
                Ok(0) => {
                    // Timeout from `stty min 0 time 1`; not EOF.
                }
                Ok(_) => match byte[0] {
                    b'q' | 0x03 => break,
                    b'w' => {
                        if server.is_none() {
                            match start_web(&mut inputs) {
                                Ok(s) => server = Some(s),
                                Err(err) => eprintln!("exact dev (web): {err}"),
                            }
                        }
                        if let Some(s) = server.as_ref() {
                            let url = s.url();
                            eprintln!("exact dev: opening {url}");
                            open_browser(&url);
                        }
                    }
                    b'r' => manual = true,
                    b'm' => {
                        inputs.watch_typescript();
                        if let Err(err) = macos.launch(&mut inputs) {
                            eprintln!("exact dev (macOS): {err}");
                        }
                    }
                    key @ (b'i' | b'I') => {
                        if let Err(err) = ios.launch(sim_arg, key == b'I', &mut term) {
                            report_ios_error(&app, err);
                        }
                    }
                    b'l' => {
                        if let Err(err) = ios.toggle_logs() {
                            eprintln!("exact dev (logs): {err}");
                        }
                    }
                    b'?' => print_keybar(),
                    _ => {}
                },
                Err(err) if err.kind() == io::ErrorKind::Interrupted => break,
                Err(_) => break,
            }
        } else {
            thread::sleep(interval.min(Duration::from_millis(200)));
        }

        if manual || last_poll.elapsed() >= interval {
            last_poll = Instant::now();
            let mut scan = last_poll;
            inputs.rebuild(manual, |inputs| {
                eprintln!("exact dev: rebuilding...");
                if let Some(s) = server.as_mut() {
                    report_build(inputs, s.rebuild());
                }
                if let Err(err) = ios.reload() {
                    report_ios_error(&app, err);
                }
                if let Err(err) = macos.reload(inputs) {
                    eprintln!("exact dev (macOS): {err}");
                }
                scan = Instant::now();
            });
            interval = poll_interval(macos.active, scan.elapsed());
        }
    }

    ios.stop_logs();
    macos.stop();
    drop(term);
    let url = server.as_ref().map(DevServer::url);
    let rebuilds = server
        .as_ref()
        .map_or(macos.generation, DevServer::rebuilds);
    drop(server);
    let url_note = url.as_ref().map(|u| format!(" ({u})")).unwrap_or_default();
    let text = format!("exact dev: stopped after {rebuilds} build(s){url_note}\n");
    dev_result(
        host,
        url,
        rebuilds,
        ios.active_sim.as_ref(),
        interactive,
        text,
    )
}

fn dev_result(
    host: Option<&str>,
    url: Option<String>,
    rebuilds: u64,
    simulator: Option<&HumanSimulator>,
    interactive: bool,
    text: String,
) -> Outcome {
    let result = json!({
        "url": url,
        "host": host,
        "rebuilds": rebuilds,
        "simulator": simulator.map(simulator_json),
        "interactive": interactive,
    });
    Outcome::new(result, text)
}

// Keep the normal cadence on large trees. InputWatch finishes each
// rebuild with a clean scan, so compiler time never sets the interval.
fn poll_interval(mac: bool, scan: Duration) -> Duration {
    if mac && scan <= Duration::from_millis(1) {
        Duration::from_millis(100)
    } else {
        Duration::from_millis(300)
    }
}

// The gate fingerprints even ignored files below declared app inputs.
pub(crate) fn dev_cache(app: &Path, host: &str) -> PathBuf {
    for apps in app.ancestors().filter(|path| path.ends_with("apps")) {
        let root = apps.parent().unwrap();
        if root.join("loop/tables/units.toml").is_file()
            && root.join("cli/tables/operations.toml").is_file()
        {
            let relative = app.strip_prefix(root).unwrap();
            return root.join("target").join(host).join(relative).join("host");
        }
    }
    app.join(".exact").join(host)
}

fn run_id() -> String {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{}-{now_ms}", std::process::id())
}

fn run_once(app: &Path, host: Option<&str>, sim_arg: Option<&str>) -> Outcome {
    if host == Some("ios") {
        let mut runner = IosRunner::new(app.to_owned());
        let host = match runner.preflight(io::stderr()) {
            Ok(host) => host,
            Err(error) => return Outcome::refused(vec![launch_refusal(app, error)]),
        };
        let choice = resolve_simulator(app, sim_arg, false, &mut None)
            .and_then(|sim| sim.ok_or_else(|| "no iOS Simulator selected".into()));
        let (sim, remember) = match choice {
            Ok(choice) => choice,
            Err(err) => return Outcome::refused(vec![refused(err, Some("--sim <udid|name>"))]),
        };
        return stamp_ios_once(app, &sim, remember, |out| match host {
            InteractiveHost::Resident => Resident::launch_live(DEV_SESSION, out, app).map(drop),
            InteractiveHost::Modules => runner.modules.build(app, out).map(drop),
        });
    }
    if host == Some("macos") {
        let cache = dev_cache(app, "dev-macos");
        if let Err(err) = exact_macos::build::build_or_stamp_dev_host(app, &cache) {
            return Outcome::refused(vec![refused(err, None)]);
        }
        let text = "exact dev --once: macOS dev host build passed\n";
        return dev_result(host, None, 1, None, false, text.into());
    }

    let out_dir = dev_cache(app, "dev-web").join(format!("once-{}", run_id()));
    let envelope = exact_static_web::build_unmeasured(&exact_static_web::Build {
        app: app.to_path_buf(),
        out: out_dir.clone(),
        development: true,
        fragment: None,
    });
    let _ = fs::remove_dir_all(&out_dir);
    if envelope.verdict != Verdict::Pass {
        let details: Vec<String> = envelope.findings.iter().map(exact_diag::render).collect();
        let message = if details.is_empty() {
            envelope.text
        } else {
            details.join("\n")
        };
        return Outcome::refused(vec![refused(message, None)]);
    }

    let text = "exact dev --once: web build passed\n";
    dev_result(host, None, 1, None, false, text.into())
}

fn stamp_ios_once(
    app: &Path,
    sim: &HumanSimulator,
    remember: bool,
    stamp: impl FnOnce(&Path) -> exact_apple_tool::Result<()>,
) -> Outcome {
    let build = tempfile::tempdir()
        .map_err(Into::into)
        .and_then(|out| stamp(out.path()));
    if let Err(error) = build {
        return Outcome::refused(vec![launch_refusal(app, error)]);
    }
    if remember {
        let _ = interactive::write_remembered(app, &sim.udid);
    }
    let target = simulator_label(sim);
    let text = format!("exact dev --once: iOS build passed for {target}\n");
    dev_result(Some("ios"), None, 1, Some(sim), false, text)
}

// A cancelled picker returns None. Only an explicit choice should be remembered.
fn resolve_simulator(
    app: &Path,
    sim_arg: Option<&str>,
    force_pick: bool,
    term: &mut Option<TerminalGuard>,
) -> Result<Option<(HumanSimulator, bool)>, String> {
    let candidates = interactive::list_available().map_err(|e| e.to_string())?;
    let installed = installed_for_app(app, &candidates);
    let remembered = interactive::read_remembered(app);
    let remembered = remembered.as_deref();
    let choices = if force_pick {
        interactive::sort_candidates(&candidates, remembered)
    } else {
        let env = std::env::var("EXACT_SIM").ok();
        let query = sim_arg.or_else(|| env.as_deref().filter(|s| !s.trim().is_empty()));
        match interactive::select_simulator(&candidates, query, &installed, remembered) {
            Selection::Chosen { device, .. } => {
                return Ok(Some((device, query.is_some())));
            }
            Selection::Ambiguous(list) if term.is_some() => list,
            Selection::Ambiguous(list) => return Err(format_ambiguous(&list)),
            Selection::NotFound(msg) => return Err(msg),
        }
    };
    let chosen = pick_simulator_interactive(&choices, remembered, term)?;
    Ok(chosen.map(|sim| (sim, true)))
}

struct IosRunner {
    app: PathBuf,
    run_root: PathBuf,
    generation: u64,
    current: Option<Publication>,
    modules: ios::Modules,
    current_dir: Option<PathBuf>,
    active_sim: Option<HumanSimulator>,
    warned_split: bool,
    launched_pid: Option<u32>,
    log_child: Option<Child>,
    logs_enabled: bool,
}

impl IosRunner {
    fn new(app: PathBuf) -> Self {
        let run_root = dev_cache(&app, "dev-ios").join(format!("run-{}", run_id()));
        Self {
            app,
            run_root,
            generation: 0,
            current: None,
            modules: ios::Modules::default(),
            current_dir: None,
            active_sim: None,
            warned_split: false,
            launched_pid: None,
            log_child: None,
            logs_enabled: false,
        }
    }

    fn preflight(&mut self, mut warnings: impl Write) -> exact_apple_tool::Result<InteractiveHost> {
        let preview = Resident::preflight_interactive(DEV_SESSION, &self.app)?;
        if preview.omits_split && !self.warned_split {
            let source =
                exact_diag::render_argv(&[self.app.join("app.contract").display().to_string()]);
            writeln!(
                warnings,
                "exact dev (iOS) warning: The prebuilt host lacks the split presenter. \
                 Even a wide iPad will show one column.\n\
                 To preview the split, run this command from the root of an Exact checkout.\n\
                 cargo run --locked -p exact-apple-tool -- build simulator --app {source} core"
            )?;
        }
        self.warned_split = preview.omits_split;
        Ok(preview.host)
    }

    fn launch(
        &mut self,
        sim_arg: Option<&str>,
        force_pick: bool,
        term: &mut Option<TerminalGuard>,
    ) -> exact_apple_tool::Result<()> {
        let host = self.preflight(io::stderr())?;
        let Some((chosen, remember)) = resolve_simulator(&self.app, sim_arg, force_pick, term)?
        else {
            eprintln!("exact dev: simulator selection cancelled");
            return Ok(());
        };
        if remember {
            let _ = interactive::write_remembered(&self.app, &chosen.udid);
        }
        self.active_sim = Some(chosen);
        self.stamp_and_launch(host)
    }

    fn reload(&mut self) -> exact_apple_tool::Result<()> {
        if self.active_sim.is_none() {
            return Ok(());
        }
        let host = self.preflight(io::stderr())?;
        self.stamp_and_launch(host)
    }

    fn stamp_and_launch(&mut self, host: InteractiveHost) -> exact_apple_tool::Result<()> {
        let Some(sim) = self.active_sim.clone() else {
            return Err("no iOS Simulator selected".into());
        };
        prune_stale_runs(self.run_root.parent().unwrap());
        fs::create_dir_all(&self.run_root)
            .map_err(|e| format!("create {}: {e}", self.run_root.display()))?;
        self.generation += 1;
        let gen_dir = self.run_root.join(format!("gen-{}", self.generation));
        eprintln!(
            "exact dev (iOS): building and launching on {} ({})...",
            sim.name,
            sim.os_label()
        );
        let (publication, pid) = match host {
            InteractiveHost::Resident => {
                let publication = Resident::launch_live(DEV_SESSION, &gen_dir, &self.app)?;
                interactive::boot_and_raise(&sim)?;
                let pid = interactive::launch_interactive(&sim, &publication, DEFAULT_IOS_URL)?;
                (Some(publication), pid)
            }
            InteractiveHost::Modules => {
                let product = self.modules.build(&self.app, &gen_dir)?;
                interactive::boot_and_raise(&sim)?;
                let pid = interactive::launch_bundle(
                    &sim,
                    &product.bundle,
                    &product.identifier,
                    DEFAULT_IOS_URL,
                )?;
                (None, pid)
            }
        };

        // Swap the live publication only after stamp, install, and launch succeed so the
        // previous generation stays locked until replaced and no directory deadlock occurs.
        let previous_dir = self.current_dir.replace(gen_dir);
        self.current = publication;
        if let Some(old) = previous_dir {
            let _ = fs::remove_dir_all(old);
        }
        self.launched_pid = pid;
        if self.logs_enabled {
            self.restart_logs()?;
        }
        eprintln!(
            "exact dev (iOS): running on {} ({}){}",
            sim.name,
            sim.os_label(),
            pid.map_or_else(String::new, |p| format!(" [pid {p}]"))
        );
        Ok(())
    }

    fn toggle_logs(&mut self) -> Result<(), String> {
        if self.logs_enabled {
            self.logs_enabled = false;
            self.stop_logs();
            eprintln!("exact dev: iOS logs off");
            Ok(())
        } else {
            if self.active_sim.is_none() {
                return Err("launch iOS first with `i` before streaming logs".into());
            }
            self.logs_enabled = true;
            self.restart_logs()?;
            eprintln!("exact dev: iOS logs on");
            Ok(())
        }
    }

    fn restart_logs(&mut self) -> Result<(), String> {
        self.stop_logs();
        let Some(ref sim) = self.active_sim else {
            return Ok(());
        };
        let child = interactive::spawn_log_stream(&sim.udid, self.launched_pid)
            .map_err(|e| e.to_string())?;
        self.log_child = Some(child);
        Ok(())
    }

    fn stop_logs(&mut self) {
        if let Some(mut child) = self.log_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for IosRunner {
    fn drop(&mut self) {
        self.stop_logs();
    }
}

struct MacosRunner {
    app: PathBuf,
    cache_dir: PathBuf,
    generation: u64,
    current_bundle: Option<PathBuf>,
    child: Option<Child>,
    active: bool,
}

impl MacosRunner {
    fn new(app: PathBuf) -> Self {
        let cache_dir = dev_cache(&app, "dev-macos");
        Self {
            app,
            cache_dir,
            generation: 0,
            current_bundle: None,
            child: None,
            active: false,
        }
    }

    fn launch(&mut self, inputs: &mut InputWatch) -> Result<(), String> {
        self.active = true;
        self.reload(inputs)
    }

    /// Non-destructive staged reload (`LLP 1258.002` D2, `P13`): stamp, sign, and launch the
    /// next generation bundle BEFORE terminating the running app or deleting the prior bundle.
    fn reload(&mut self, inputs: &mut InputWatch) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        eprintln!("exact dev (macOS): stamping and launching native AppKit host...");
        let next_gen = self.generation + 1;
        let mut paths = Vec::new();
        let product = exact_macos::build::build_dev_generation_observing(
            &self.app,
            &self.cache_dir,
            Some(next_gen),
            Some(&mut paths),
        );
        inputs.observe(SourceTarget::Macos, paths, product.is_ok());
        let product = product?;
        let child = match Command::new(&product.executable)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                Self::prune_generation_bundle(&self.cache_dir, &product.bundle);
                return Err(format!("launch {}: {e}", product.executable.display()));
            }
        };
        let pid = child.id();
        // New generation is live: now stop the old process and clean up its generation directory.
        let prev_child = self.child.replace(child);
        let prev_bundle = self.current_bundle.replace(product.bundle.clone());
        self.generation = next_gen;
        if let Some(mut old) = prev_child {
            let _ = old.kill();
            let _ = old.wait();
        }
        if let Some(old_bundle) = prev_bundle {
            if old_bundle != product.bundle {
                Self::prune_generation_bundle(&self.cache_dir, &old_bundle);
            }
        }
        eprintln!(
            "exact dev (macOS): running {} [pid {pid}]",
            product.bundle.display()
        );
        Ok(())
    }

    fn prune_generation_bundle(cache_dir: &Path, bundle: &Path) {
        if let Some(parent) = bundle.parent() {
            if parent != cache_dir
                && parent.parent() == Some(cache_dir)
                && parent
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with("app-gen-"))
            {
                let _ = fs::remove_dir_all(parent);
                return;
            }
        }
        if bundle.parent() == Some(cache_dir)
            && bundle
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("ExactDevHost.app.gen-"))
        {
            let _ = fs::remove_dir_all(bundle);
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for MacosRunner {
    fn drop(&mut self) {
        self.stop();
    }
}

fn report_ios_error(app: &Path, error: exact_apple_tool::Failure) {
    if matches!(error, exact_apple_tool::Failure::ResidentSwift { .. }) {
        eprint!("{}", exact_diag::render(&launch_refusal(app, error)));
    } else {
        eprintln!("exact dev (iOS): {error}");
    }
}

fn launch_refusal(app: &Path, error: exact_apple_tool::Failure) -> Diagnostic {
    use exact_diag::{Applicability, Fix};
    let exact_apple_tool::Failure::ResidentSwift {
        provider,
        bundle,
        identifier,
    } = error
    else {
        return refused(error.to_string(), None);
    };
    let build = crate::operation("build").expect("build operation");
    let option = |name| {
        let arg = build
            .args
            .iter()
            .find(|arg| arg.name == name)
            .expect("build argument");
        format!("--{}", arg.name)
    };
    let simulator = exact_apple_stamp::SdkTarget::Simulator.as_str();
    let profile = exact_toolchain_api::DistributionProfile::Direct.as_str();
    let build_argv = [
        "exact",
        build.verb,
        "ios",
        &option("sdk"),
        simulator,
        &option("profile"),
        profile,
    ];
    let inspect: Vec<_> = build_argv
        .into_iter()
        .chain(["--plan", "--json"])
        .map(String::from)
        .collect();
    // An app can select the same provider and lose its link by adding an image.
    let plan = crate::parse::parse(&crate::grammar(), &inspect[1..], app)
        .ok()
        .filter(|(_, request)| request.flag("plan"))
        .map(|(op, request)| (op.handler)(&request).result)
        .unwrap_or(Value::Null);
    let can_link = plan["module_link"] == true || plan["state"] == "prepared";
    let mut guidance =
        String::from("The prebuilt iOS development host cannot load this Swift provider.");
    let diagnostic = |message| {
        Diagnostic::new(ids::DEV_REFUSED, message)
            .actual(provider)
            .lost("The development launcher did not complete.")
    };
    if !can_link {
        guidance.push_str(" The standalone build cannot link this app for the simulator.");
        if let Some(reasons) = plan["native_reasons"].as_array() {
            for reason in reasons {
                if reason["kind"]
                    .as_str()
                    .is_some_and(|kind| kind.ends_with("_unsupported"))
                {
                    if let Some(detail) = reason["detail"].as_str() {
                        guidance.push(' ');
                        guidance.push_str(detail);
                    }
                }
            }
        }
        return diagnostic(guidance).fix(Fix::command(
            "Check the standalone simulator build",
            Applicability::None,
            inspect,
        ));
    }
    let output = format!(".exact/build/ios/{simulator}/{bundle}");
    guidance.push_str(
        " With Xcode and one booted simulator, run these commands in order from the app directory.",
    );
    if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none() {
        guidance.push_str(&format!(
            " For a source checkout, add `{} <simulator-pack-directory>` to the build command.",
            option("host-pack")
        ));
    }
    let command =
        |title, argv: &[&str]| Fix::command(title, Applicability::None, argv.iter().copied());
    diagnostic(guidance)
        .fix(command("Build the standalone app", &build_argv))
        .fix(command(
            "Install the app",
            &["xcrun", "simctl", "install", "booted", &output],
        ))
        .fix(command(
            "Launch the app",
            &["xcrun", "simctl", "launch", "booted", &identifier],
        ))
}

fn installed_for_app(app: &Path, candidates: &[HumanSimulator]) -> BTreeSet<String> {
    let booted: Vec<_> = candidates
        .iter()
        .filter(|d| d.is_booted())
        .cloned()
        .collect();
    if booted.len() < 2 {
        return BTreeSet::new();
    }
    stamped_bundle_id(app)
        .map(|id| interactive::installed_on(&booted, &id))
        .unwrap_or_default()
}

fn stamped_bundle_id(app: &Path) -> Option<String> {
    let value: Value = serde_json::from_slice(&fs::read(app.join("app.json")).ok()?).ok()?;
    let id = value
        .pointer("/app/id")
        .or_else(|| value.get("id"))?
        .as_str()?;
    Some(format!("org.exact.skeleton.{id}.development.{DEV_SESSION}"))
}

fn pick_simulator_interactive(
    candidates: &[HumanSimulator],
    remembered: Option<&str>,
    term: &mut Option<TerminalGuard>,
) -> Result<Option<HumanSimulator>, String> {
    if candidates.is_empty() {
        return Err(
            "no available iOS 16+ simulator was found; install an iOS simulator runtime in Xcode"
                .into(),
        );
    }
    let prompt_fn = || -> Result<Option<HumanSimulator>, String> {
        let mut err = io::stderr();
        let _ = writeln!(err, "\nSelect an iOS Simulator:");
        for (i, sim) in candidates.iter().enumerate() {
            let suffix = match (sim.is_booted(), remembered == Some(sim.udid.as_str())) {
                (true, true) => " [booted, last]",
                (true, false) => " [booted]",
                (false, true) => " [last]",
                (false, false) => "",
            };
            let number = i + 1;
            let _ = writeln!(err, "  {number}) {} ({}){suffix}", sim.name, sim.os_label());
        }
        let count = candidates.len();
        let _ = write!(err, "Enter 1-{count} (default 1, q to cancel): ");
        let _ = err.flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("q") {
            return Ok(None);
        }
        if trimmed.is_empty() {
            return Ok(Some(candidates[0].clone()));
        }
        let idx: usize = trimmed
            .parse()
            .map_err(|_| format!("invalid selection `{trimmed}`"))?;
        if idx == 0 || idx > candidates.len() {
            return Err(format!(
                "selection {idx} is out of range 1..={}",
                candidates.len()
            ));
        }
        Ok(Some(candidates[idx - 1].clone()))
    };
    match term {
        Some(guard) => guard.suspend(prompt_fn),
        None => prompt_fn(),
    }
}

fn simulator_label(sim: &HumanSimulator) -> String {
    format!("{} ({}, {})", sim.name, sim.os_label(), sim.udid)
}

fn format_ambiguous(list: &[HumanSimulator]) -> String {
    let choices: Vec<_> = list.iter().map(simulator_label).collect();
    format!(
        "Multiple iOS Simulators match. Pass `--sim <udid|name>` or use `--pick` on a TTY.\n  - {}",
        choices.join("\n  - ")
    )
}

fn prune_stale_runs(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let pid = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix("run-"))
            .and_then(|rest| rest.split('-').next())
            .and_then(|pid| pid.parse().ok());
        if pid.is_some_and(|pid| pid != std::process::id() && !pid_alive(pid)) {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(unix))]
    {
        let listed = Command::new("tasklist")
            .args(["/NH", "/FO", "CSV", "/FI", &format!("PID eq {pid}")])
            .output();
        // Keep the folder when nobody can say.
        listed.map_or(true, |o| {
            String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\""))
        })
    }
}

fn open_browser(url: &str) {
    let command = match std::env::consts::OS {
        "macos" => "open",
        "linux" => "xdg-open",
        "windows" => "explorer.exe",
        _ => return,
    };
    let _ = Command::new(command)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn report_build(inputs: &mut InputWatch, outcome: server::BuildOutcome) {
    inputs.observe(SourceTarget::Web, outcome.source_paths, outcome.passed);
    if outcome.passed {
        eprintln!("exact dev (web): built ({})", outcome.revision);
        for warning in &outcome.warnings {
            eprintln!("{warning}");
        }
    } else {
        eprintln!(
            "exact dev (web): build failed ({})\n{}",
            outcome.revision, outcome.summary
        );
    }
}

fn print_keybar() {
    eprintln!("keys: w web · i iOS · I pick sim · m macOS · r reload · l logs · ? keys · q quit");
}

fn simulator_json(sim: &HumanSimulator) -> Value {
    json!({
        "udid": sim.udid,
        "name": sim.name,
        "runtime": sim.runtime,
    })
}

fn refused(message: impl Into<String>, hint: Option<&str>) -> Diagnostic {
    let mut diag = Diagnostic::new(ids::DEV_REFUSED, message.into())
        .lost("The development launcher did not complete.");
    if let Some(flag) = hint {
        diag = diag.expected(flag);
    }
    diag.fix(super::help::step("dev", "See `exact dev` options"))
}

#[cfg(test)]
#[path = "dev_tests.rs"]
mod dev_tests;
