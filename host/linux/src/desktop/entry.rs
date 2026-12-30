use super::{api, Action, Cell, Rc, Sender};
use gtk4::prelude::*;
use std::ffi::OsString;

/// Immutable launch input. The running engine owns the current URL.
#[derive(Clone, Default)]
pub struct LaunchUrl {
    path: Option<String>,
    /// What later launches ask, until the first window takes it.
    #[cfg(feature = "tray")]
    launches: std::sync::Arc<std::sync::Mutex<Option<super::tray::Launches>>>,
}

impl LaunchUrl {
    #[cfg(feature = "notifications")]
    pub(crate) fn reminder(path: &str) -> Self {
        Self::at(path)
    }

    /// Open at the URL of `other`.
    #[cfg(feature = "notifications")]
    pub(super) fn turn(&mut self, other: Self) {
        self.path = other.path;
    }

    /// Open at a path and query of the app, which are checked when the app opens.
    pub fn at(path: &str) -> Self {
        Self {
            path: Some(path.to_owned()),
            ..Self::default()
        }
    }

    pub fn split(args: &[OsString]) -> Result<(Self, &[OsString]), String> {
        if !args.iter().any(|arg| arg == "--url") {
            return Ok((Self::default(), args));
        }
        let usage = "Use --url /path?query by itself with a local application path.";
        let [flag, raw] = args else {
            return Err(usage.into());
        };
        let path = raw.to_str().ok_or(usage)?;
        if flag != "--url" || !api::origin::local_path(path) {
            return Err(usage.into());
        }
        Ok((Self::at(path), &[]))
    }

    #[cfg(any(
        feature = "signed-updates",
        feature = "notifications",
        feature = "tray"
    ))]
    pub fn explicit(&self) -> bool {
        self.path.is_some()
    }

    /// Nothing when an app with a status item runs already, and its window shows. Ask before the
    /// app opens a store or asks for a folder, because the running copy holds them.
    pub(super) fn first(
        self,
        _plan: &exact_plan::Plan,
        _dev: bool,
    ) -> Result<Option<Self>, String> {
        #[cfg(feature = "tray")]
        if !_dev && api::status_item(_plan) {
            let Some(launches) = super::tray::Launches::first(self.explicit())? else {
                return Ok(None);
            };
            *self.launches.lock().unwrap() = launches;
        }
        Ok(Some(self))
    }

    #[cfg(feature = "tray")]
    pub(super) fn launches(&self) -> Option<super::tray::Launches> {
        self.launches.lock().unwrap().take()
    }

    pub fn url(&self) -> &str {
        self.path.as_deref().unwrap_or("/")
    }

    /// Check the URL against the plan that the process opens, and load the plan's fonts. All text
    /// of the process sees them, so a plan that may not open only gets a `check`.
    pub fn admit(&self, plan: &exact_plan::Plan) -> Result<(), String> {
        self.check(plan)?;
        super::fonts::load(plan)
    }

    pub fn check(&self, plan: &exact_plan::Plan) -> Result<(), String> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };
        if plan.router.is_none() {
            return if path == "/" {
                Ok(())
            } else {
                Err("Use / for an application without routes.".into())
            };
        }
        let (routes, _) = (exact_core_plan::ROUTES.launch)(plan, path)?;
        // The launch table records some refusals alongside a fallback root.
        if routes.launch_refusal().is_some() || routes.canonical_url(path).is_err() {
            return Err("Use a path and query declared by this application.".into());
        }
        Ok(())
    }
}

pub(super) struct Package<B = Vec<u8>>(B);

impl<B: AsRef<[u8]>> Package<B> {
    pub(super) fn decode<T>(
        self,
        read: impl FnOnce(&[u8]) -> Result<T, String>,
    ) -> Result<T, String> {
        read(self.0.as_ref())
    }
}

impl Package {
    // Keep one decoder for verification and launch, including threaded preparation.
    #[inline(never)]
    fn read<const MOTION: bool>(
        bytes: &[u8],
        provider: api::Provider,
        dev: bool,
        entry: &LaunchUrl,
    ) -> Result<(api::App, exact_plan::Plan), String> {
        const DATA: bool = cfg!(any(feature = "reads", feature = "local"));
        let (app, plan) = api::open_window::<MOTION, DATA>(bytes)?;
        if provider != app.provider(&plan) || (dev && !app.dev) {
            return Err("wrong Linux host or launch mode".into());
        }
        entry.check(&plan)?;
        Ok((app, plan))
    }

    pub(super) fn open<const MOTION: bool>(
        self,
        provider: api::Provider,
        dev: bool,
        entry: &LaunchUrl,
    ) -> Result<(api::App, exact_plan::Plan), String> {
        let read = |bytes: &[u8]| Self::read::<MOTION>(bytes, provider, dev, entry);
        let init = || {
            gtk4::init().map_err(|e| e.to_string())?;
            // The first widget would otherwise wait for GTK to load the theme.
            let _ = gtk4::Settings::default();
            Ok(())
        };
        #[cfg(feature = "wayland-desktop")]
        let direct = super::direct::try_root::<MOTION>(entry, dev);
        #[cfg(not(feature = "wayland-desktop"))]
        let direct = false;
        // Only the fallback needs a GTK display. Decide after validation.
        let (app, plan) = match direct {
            true => self.decode(read),
            false => self.prepare(read, init),
        }?;
        // `read` can run beside `init`, and both use Fontconfig.
        super::fonts::load(&plan)?;
        Ok((app, plan))
    }

    // Only the caller touches GTK. Leave small packages on the ordinary
    // path where the first window initializes the display.
    fn prepare<T: Send>(
        self,
        read: impl Fn(&[u8]) -> Result<T, String> + Sync,
        init: impl FnOnce() -> Result<(), String>,
    ) -> Result<T, String> {
        // Compressed galleries can be small on disk. PNG signatures only
        // guide scheduling. A stray match cannot bypass package validation.
        let mut images = self.0.windows(8).filter(|w| *w == b"\x89PNG\r\n\x1a\n");
        let size = self.0.len();
        if size < 128 * 1024 || (size < 1024 * 1024 && images.nth(1).is_none()) {
            return self.decode(read);
        }
        std::thread::scope(|scope| {
            let builder = std::thread::Builder::new().stack_size(8 * 1024 * 1024);
            let Ok(check) = builder.spawn_scoped(scope, || read(&self.0)) else {
                return read(&self.0);
            };
            let display = init();
            let app = check.join().unwrap()?;
            display.map(|()| app)
        })
    }
}

pub(super) fn print_protocol(provider: api::Provider) {
    println!("{}", protocol(provider));
}

/// The protocol of `provider`, with the optional parts that this build links.
fn protocol(provider: api::Provider) -> String {
    let tray = cfg!(feature = "tray").then_some(api::TRAY);
    let reader = cfg!(feature = "reader").then_some(api::READER);
    let links = cfg!(feature = "web-links").then_some(api::LINKS);
    let turns = cfg!(feature = "orientation").then_some(api::ORIENTATION);
    let surface = cfg!(feature = "surfaces").then_some(api::surfaces::PART);
    let video = cfg!(feature = "videos").then_some(api::videos::PART);
    let streams = cfg!(feature = "event-streams").then_some(api::STREAMS);
    let sockets = cfg!(feature = "socket-streams").then_some(api::SOCKETS);
    let clock = cfg!(feature = "wall-clock").then_some(api::CLOCK);
    let context = cfg!(feature = "context-menus").then_some(api::CONTEXT);
    #[cfg(feature = "query-secrets")]
    let secrets = Some(api::live::SECRETS);
    #[cfg(not(feature = "query-secrets"))]
    let secrets = None::<&str>;
    #[cfg(feature = "query-files")]
    let files = Some(api::live::FILES);
    #[cfg(not(feature = "query-files"))]
    let files = None::<&str>;
    let parts = tray.into_iter().chain(reader).chain(surface).chain(context);
    let linked: String = parts
        .chain(links)
        .chain(turns)
        .chain(video)
        .chain(streams)
        .chain(sockets)
        .chain(clock)
        .chain(secrets)
        .chain(files)
        .collect();
    format!("{}{linked}", provider.protocol())
}

/// Checks the library beside the program for `--verify`.
pub(super) fn check_surfaces(app: &api::App) -> Result<(), String> {
    let Some(surfaces) = &app.surfaces else {
        return Ok(());
    };
    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    surfaces.check(&app.with_file_name(api::surfaces::FILE))
}

pub(super) fn package_for<const MOTION: bool>(
    provider: api::Provider,
) -> Result<Option<(Package, bool, LaunchUrl)>, String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (entry, args) = LaunchUrl::split(&args)?;
    if args.len() == 1 && args[0] == "--protocol" {
        print_protocol(provider);
        return Ok(None);
    }
    let dev = args.len() == 1 && args[0] == "--dev";
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("app.exact");
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if args.len() == 1 && args[0] == "--verify" {
        #[cfg(feature = "queries")]
        let queries = || {
            let file = path.with_file_name(api::live::FILE);
            check_surfaces(&api::live::decode(&bytes, &file, provider)?.0)
        };
        match provider {
            #[cfg(feature = "script-http")]
            p if p.app_http() => return Ok(Some((Package(bytes), false, entry))),
            #[cfg(feature = "origin")]
            p if p.base() == api::Provider::Origin => {
                check_surfaces(&super::origin::decode(&bytes, p)?.0)?
            }
            #[cfg(feature = "activities")]
            api::Provider::Activities => api::activity::decode(&bytes).map(drop)?,
            #[cfg(feature = "activity-queries")]
            api::Provider::ActivityQueries => {
                api::activity::decode_queries(&bytes, &path.with_file_name(api::live::FILE))
                    .map(drop)?
            }
            #[cfg(feature = "facts")]
            p if p.is_facts() => api::delivery::decode_for(&bytes, p).map(drop)?,
            #[cfg(feature = "queries")]
            api::Provider::Queries => queries()?,
            #[cfg(feature = "query-clock")]
            api::Provider::TimedQueries => queries()?,
            #[cfg(feature = "script")]
            p if matches!(p.base(), api::Provider::Script | api::Provider::Documents) => {
                let (app, _) = api::script::decode_window::<MOTION>(&bytes, p)?;
                check_surfaces(&app)?
            }
            #[cfg(feature = "providers")]
            api::Provider::Providers => return Ok(Some((Package(bytes), false, entry))),
            _ => {
                let (app, _) = Package::read::<MOTION>(&bytes, provider, false, &entry)?;
                check_surfaces(&app)?
            }
        }
        return Ok(None);
    }
    #[cfg(feature = "notifications")]
    if provider == api::Provider::Providers && args.len() == 1 && args[0] == "--dbus" {
        return Ok(Some((Package(bytes), false, entry)));
    }
    if !args.is_empty() && !dev {
        return Err("unexpected Linux host arguments".into());
    }
    Ok(Some((Package(bytes), dev, entry)))
}

#[cfg(test)]
#[path = "../../tests/desktop/entry.rs"]
mod tests;

pub(super) fn new_window(name: &str) -> gtk4::Window {
    gtk4::Window::builder()
        .title(name)
        .default_width(540)
        .default_height(480)
        .build()
}

// GTK needs the title bar before the window is realized. A later route
// or dialog can need Back even if the first frame does not.
pub(super) fn system_titlebar(plan: &exact_plan::Plan) -> bool {
    plan.router.is_none() && !may_show_dialog(plan)
}

pub(super) fn may_show_dialog(plan: &exact_plan::Plan) -> bool {
    plan.bindings.iter().any(|binding| {
        binding.kind == exact_plan::BindingKind::Prop
            && binding.id == exact_core_plan::vocab::PropId::SemanticTag as u16
            && exact_core_plan::literal_value(plan, &binding)
                .as_ref()
                .and_then(|value| value.as_str())
                .is_none_or(|tag| tag == "dialog")
    })
}

pub(super) fn back_button(
    window: &gtk4::Window,
    system_titlebar: bool,
    input: Sender<Action>,
    visit: Rc<Cell<Option<u64>>>,
) -> Option<gtk4::Button> {
    if system_titlebar {
        return None;
    }
    let header = gtk4::HeaderBar::new();
    let back = gtk4::Button::with_label("Back");
    back.set_visible(false);
    header.pack_start(&back);
    window.set_titlebar(Some(&header));
    back.connect_clicked(move |_| {
        if let Some(v) = visit.get() {
            let _ = input.send(Action::Back(v));
        }
    });
    Some(back)
}

/// GTK gets no parent window. It would use the window again when the program has started, and by
/// then the window can be closed.
pub(super) fn launch(url: &str) {
    let cancel = None::<&gtk4::gio::Cancellable>;
    gtk4::UriLauncher::new(url).launch(None::<&gtk4::Window>, cancel, |result| {
        if let Err(error) = result {
            eprintln!("Could not open link: {error}");
        }
    });
}
