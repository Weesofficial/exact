//! The Windows side of a packaged app.
use crate::{check, request, Asked, Request, Standard, PACKAGE};
use exact_plan::Plan;
use exact_windows::{alert, Shell, Sources, Window};
use exact_windows_api::{App, Runner};
use std::{
    io::{Read, Write},
    path::PathBuf,
};

/// Everything this program keeps for an app is under one folder.
fn folder(app: &App) -> Result<std::path::PathBuf, String> {
    let data = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    let data = std::path::PathBuf::from(data);
    if !data.is_absolute() {
        return Err("LOCALAPPDATA is not a full path".into());
    }
    let space = if app.dev { "dev" } else { "apps" };
    Ok(data.join("Exact").join(space).join(&app.id))
}

/// Take the app's folder. When a window of the app is already open, bring it
/// forward instead. A window that is closing frees the folder soon.
#[cfg(feature = "standard")]
fn claim(app: &App, page: &mut Standard) -> Result<bool, String> {
    let path = folder(app)?.join("state");
    let owner = path.join("window");
    for _ in 0..200 {
        if let Some(folder) = crate::saved::Folder::open(path.clone())? {
            std::fs::write(owner, std::process::id().to_string()).map_err(|e| e.to_string())?;
            page.keep(folder, |text| alert("Exact", text))?;
            return Ok(true);
        }
        let process = std::fs::read_to_string(&owner).ok();
        if process.is_some_and(|id| id.parse().is_ok_and(exact_windows::raise)) {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("Another copy of this app is still finishing. Try again in a moment.".into())
}

fn load(runner: Runner, named: Option<PathBuf>) -> Result<(App, Plan, Standard), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = named.unwrap_or_else(|| program.with_file_name(PACKAGE));
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    check(&bytes, runner)
}

fn report(window: Window) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "ready").and_then(|()| out.flush());
    std::thread::spawn(move || {
        // The parent writes nothing. Closing the pipe or exiting ends this read.
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        window.close();
    });
}

fn open<C: Sources>(plan: Plan, app: App, calls: C, dev: bool) -> Result<(), String> {
    let place = folder(&app).ok().map(|dir| dir.join("window"));
    let shell = Shell {
        place,
        title: app.name,
        size: (app.window.width, app.window.height),
        minimum: (app.window.min_width, app.window.min_height),
        opened: dev.then(|| Box::new(report) as _),
    };
    exact_windows::run_app(plan, &app.start, calls, shell)
}

fn run(runner: Runner, (request, package): Asked) -> Result<(), String> {
    if request == Request::Protocol {
        // The CLI does not put a debug build in a release.
        let debug = if cfg!(debug_assertions) { " debug" } else { "" };
        println!("{}{debug}", exact_windows_api::protocol(runner));
        return Ok(());
    }
    let (app, plan, _page) = load(runner, package)?;
    let dev = request == Request::Dev;
    match (request, runner) {
        (Request::Verify, _) => Ok(()),
        (_, Runner::Plain) => open(plan, app, (), dev),
        #[cfg(feature = "standard")]
        (_, Runner::Standard | Runner::Script) => {
            let mut page = _page;
            page.place = Some(if plan.locale.is_some() {
                exact_windows::system_place::<true>
            } else {
                exact_windows::system_place::<false>
            });
            if exact_windows_api::keeps(&app, &plan) && !claim(&app, &mut page)? {
                return Ok(());
            }
            open(plan, app, page, dev)
        }
        #[cfg(not(feature = "standard"))]
        (_, Runner::Standard | Runner::Script) => Err("this is the plain program".into()),
    }
}

pub fn main(runner: Runner) {
    let request = request(std::env::args_os().skip(1));
    let person = request == Ok((Request::Open, None));
    if let Err(error) = request.and_then(|asked| run(runner, asked)) {
        eprintln!("{error}");
        if person {
            alert("This app could not start", &error);
        }
        std::process::exit(1);
    }
}
