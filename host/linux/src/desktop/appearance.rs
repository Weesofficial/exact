//! Desktop input stays live while the app has a pinned preference.
use super::{language::Hours, worker::Action, Sender};
use crate::{host::WindowFacts, paint::Palette};
use exact_plan::pointers::{FINGER, MOUSE};
use gtk4::{gdk, gio, glib, prelude::*, Settings, Window};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct System {
    pub dark: bool,
    pub accent: Option<u32>,
    /// The person turned the desktop's animations off.
    pub reduced: bool,
    /// The bits of `exact_plan::pointers`; none when the desktop names no device.
    pub pointers: u32,
    pub hours: Option<Hours>,
}

/// What the window tells its app beside its size.
#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    pub system: System,
    /// The window fills its display.
    pub full: bool,
    /// The display is turned this way, as `exact_plan::orientation::SCREEN` bits.
    pub turn: u32,
    /// How far the window has scrolled its page to the right and down.
    pub page: [f32; 2],
}

impl Seen {
    pub fn hear(&mut self, action: &Action) {
        match *action {
            Action::Appearance(system) => self.system = system,
            Action::Screen(full) => self.full = full,
            Action::Turned(turn) => self.turn = turn,
            Action::Page(at) => self.page = at,
            _ => {}
        }
    }

    pub fn facts(self) -> WindowFacts {
        WindowFacts {
            full: self.full,
            dark: self.system.dark,
            reduced: self.system.reduced,
            pointers: self.system.pointers,
            screen: self.turn,
            page: self.page,
        }
    }
}

pub(super) fn resolve(preference: u8, system: System) -> Palette {
    let dark = match preference {
        1 => false,
        2 => true,
        _ => system.dark,
    };
    Palette {
        dark,
        styled: dark || preference == 1,
        system_accent: system.accent,
        ..Default::default()
    }
}

fn desktop() -> Option<gio::Settings> {
    let schema =
        gio::SettingsSchemaSource::default()?.lookup("org.gnome.desktop.interface", true)?;
    schema
        .has_key("color-scheme")
        .then(|| gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None))
}

/// The clock that the person chose. The desktop's default is not a choice: the locale has its own.
pub(super) fn hours(desktop: &gio::Settings) -> Option<Hours> {
    let key = "clock-format";
    desktop.settings_schema().filter(|s| s.has_key(key))?;
    match desktop.user_value(key)?.str()? {
        "12h" => Some(Hours::Twelve),
        "24h" => Some(Hours::TwentyFour),
        _ => None,
    }
}

fn dark(gtk: &Settings, desktop: Option<&gio::Settings>) -> bool {
    if let Some(settings) = desktop {
        match settings.string("color-scheme").as_str() {
            "prefer-dark" => return true,
            "prefer-light" => return false,
            _ => {}
        }
    }
    gtk.is_gtk_application_prefer_dark_theme()
        || gtk.gtk_theme_name().is_some_and(|name| {
            let theme = name.to_ascii_lowercase();
            theme.ends_with("-dark") || theme.ends_with(":dark")
        })
}

/// What each device adds to the pointers at hand. X always has a pointer of its own for tests,
/// which is no device.
fn pointers(devices: impl IntoIterator<Item = (gdk::InputSource, bool)>) -> u32 {
    use gdk::InputSource as Source;
    let bits = devices.into_iter().map(|device| match device {
        (Source::Touchscreen, _) => FINGER,
        (Source::Mouse | Source::Touchpad | Source::Trackpoint, false) => MOUSE,
        _ => 0,
    });
    bits.fold(0, |all, bit| all | bit)
}

fn at_hand(window: &Window) -> u32 {
    let seat = gtk4::prelude::WidgetExt::display(window).default_seat();
    let devices = seat.map(|seat| seat.devices(gdk::SeatCapabilities::ALL_POINTING));
    pointers(devices.into_iter().flatten().map(|device| {
        let test = device.name().contains("XTEST");
        (device.source(), test)
    }))
}

pub(super) struct Watch {
    gtk: Settings,
    seat: Option<(gdk::Seat, [glib::SignalHandlerId; 2])>,
    signals: Option<[glib::SignalHandlerId; 3]>,
    desktop: Option<(gio::Settings, glib::SignalHandlerId)>,
}

#[allow(deprecated)]
fn read(window: &Window, desktop: Option<&gio::Settings>) -> System {
    let context = window.style_context();
    let accent = context
        .lookup_color("accent_bg_color")
        .or_else(|| context.lookup_color("theme_selected_bg_color"))
        .map(|c| {
            u32::from_be_bytes(
                [c.red(), c.green(), c.blue(), c.alpha()].map(|v| (v * 255.).round() as u8),
            )
        });
    System {
        dark: dark(&window.settings(), desktop),
        accent,
        reduced: !window.settings().is_gtk_enable_animations(),
        pointers: at_hand(window),
        hours: desktop.and_then(hours),
    }
}

pub(super) fn current(window: &Window) -> System {
    read(window, desktop().as_ref())
}

impl Watch {
    pub fn start(window: &Window, send: &Sender<Action>, initial: System) -> Self {
        let gtk = window.settings();
        let desktop = desktop();
        let changed = {
            let tx = send.clone();
            let weak = window.downgrade();
            move |os: Option<&gio::Settings>| {
                if let Some(window) = weak.upgrade() {
                    let _ = tx.send(Action::Appearance(read(&window, os)));
                }
            }
        };
        let update = {
            let changed = changed.clone();
            let os = desktop.clone();
            move |_: &Settings| changed(os.as_ref())
        };
        let seat = gtk4::prelude::WidgetExt::display(window)
            .default_seat()
            .map(|seat| {
                let changed = changed.clone();
                let os = desktop.clone();
                // A seat may still list a device while it says that it left.
                let later = move |_: &gdk::Seat, _: &gdk::Device| {
                    let (changed, os) = (changed.clone(), os.clone());
                    glib::idle_add_local_once(move || changed(os.as_ref()));
                };
                let added = seat.connect_device_added(later.clone());
                let removed = seat.connect_device_removed(later);
                (seat, [added, removed])
            });
        let theme = gtk.connect_gtk_theme_name_notify(update.clone());
        let moves = gtk.connect_gtk_enable_animations_notify(update.clone());
        let prefer = gtk.connect_gtk_application_prefer_dark_theme_notify(update);
        let desktop = desktop.map(|os| {
            let id = os.connect_changed(None, move |os, key| {
                if matches!(key, "color-scheme" | "clock-format") {
                    changed(Some(os));
                }
            });
            (os, id)
        });
        let now = read(window, desktop.as_ref().map(|(os, _)| os));
        if now != initial {
            let _ = send.send(Action::Appearance(now));
        }
        Self {
            gtk,
            seat,
            signals: Some([theme, moves, prefer]),
            desktop,
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(signals) = self.signals.take() {
            for id in signals {
                self.gtk.disconnect(id);
            }
        }
        if let Some((seat, signals)) = self.seat.take() {
            for id in signals {
                seat.disconnect(id);
            }
        }
        if let Some((os, id)) = self.desktop.take() {
            os.disconnect(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdk::InputSource as Source;

    #[test]
    fn each_device_adds_its_pointer() {
        let (touch, mouse) = ((Source::Touchscreen, false), (Source::Mouse, false));
        assert_eq!(pointers([touch]), FINGER);
        assert_eq!(pointers([mouse]), MOUSE);
        assert_eq!(pointers([(Source::Touchpad, false)]), MOUSE);
        assert_eq!(pointers([touch, mouse]), FINGER | MOUSE);
        assert_eq!(pointers([touch, (Source::Mouse, true)]), FINGER);
        assert_eq!(pointers([(Source::Keyboard, false)]), 0);
    }

    #[cfg(all(feature = "canvas-trial", feature = "origin"))]
    #[gtk4::test]
    #[ignore = "requires a GTK display"]
    fn the_window_hears_a_chosen_clock() {
        let name = "appearance::tests::the_window_hears_a_chosen_clock";
        super::super::language::tests::at_a_desk(name, || {
            let window = Window::new();
            let interface = desktop().unwrap();
            assert_eq!(current(&window).hours, None);
            let (input, heard) = std::sync::mpsc::channel();
            let _watch = Watch::start(&window, &input, current(&window));
            for (clock, hours) in [("24h", Hours::TwentyFour), ("12h", Hours::Twelve)] {
                interface.set_string("clock-format", clock).unwrap();
                while glib::MainContext::default().iteration(false) {}
                let last = heard.try_iter().last();
                assert!(matches!(last, Some(Action::Appearance(s)) if s.hours == Some(hours)));
                assert_eq!(current(&window).hours, Some(hours));
            }
        });
    }
}
