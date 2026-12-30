//! Text scale, high contrast and the window's own state (LLP 1271.005 D4).
//!
//! The window's thread writes them. The engine reads them at each turn.
use super::*;
use display::paint::Contrast;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    Arc, Mutex,
};
use windows::{Foundation::TypedEventHandler, UI::ViewManagement::UISettings};

/// The person changed the text size.
pub(super) const RESCALE: u32 = WM_APP + 45;

#[derive(Default)]
pub(crate) struct Look {
    /// The system's text scale in percent. Zero reads as 100.
    text: AtomicU32,
    contrast: Mutex<Option<Contrast>>,
    active: AtomicBool,
    #[cfg(feature = "dialog-blur")]
    pub(crate) blur: crate::backdrop::settings::Blur,
    #[cfg(feature = "resident")]
    pub(super) kept: resident::Kept,
    /// The size of the page while the window fills its monitor.
    #[cfg(feature = "resident")]
    full: Mutex<Option<(u32, u32)>>,
    /// Escape left the full screen and is still down.
    #[cfg(feature = "resident")]
    left: AtomicBool,
    /// How the display is turned, in an app that reads it: `exact_plan::orientation::SCREEN` bits
    /// and [`READS`].
    turn: AtomicU32,
    /// The display that `turn` describes, as the number of its handle.
    monitor: AtomicUsize,
    /// The date, zone or locale may have changed.
    #[cfg(feature = "place")]
    moved: AtomicBool,
}

/// Marks a turn that the app reads. No bit of `exact_plan::orientation::SCREEN` is here.
const READS: u32 = 1;

fn monitor(hwnd: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

/// How this display is turned; none if Windows does not say.
fn turn(shown: HMONITOR) -> Option<u32> {
    let mut monitor = MONITORINFOEXW::default();
    monitor.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let read = unsafe {
        GetMonitorInfoW(shown, (&raw mut monitor).cast()) != 0
            && EnumDisplaySettingsW(monitor.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode)
                != 0
    };
    if !read {
        return None;
    }
    // DMDO_90 is a device turned counterclockwise, so its picture is turned clockwise. The size
    // is that of the turned picture.
    let quarters = unsafe { mode.Anonymous1.Anonymous2.dmDisplayOrientation };
    let wide = mode.dmPelsWidth > mode.dmPelsHeight;
    Some(exact_plan::orientation::display(quarters, wide))
}

/// The primary position of the main display.
fn upright() -> u32 {
    let [width, height] = [SM_CXSCREEN, SM_CYSCREEN].map(|edge| unsafe { GetSystemMetrics(edge) });
    exact_plan::orientation::display(0, width > height)
}

pub(super) struct Watch(UISettings, i64);

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.RemoveTextScaleFactorChanged(self.1);
    }
}

/// `COLORREF` holds blue, green and red from its third byte down.
fn system(index: SYS_COLOR_INDEX) -> u32 {
    let [red, green, blue, _] = unsafe { GetSysColor(index) }.to_le_bytes();
    u32::from_be_bytes([red, green, blue, 255])
}

#[cfg(feature = "dialog-blur")]
pub(super) use effects::EffectWatch;

#[cfg(feature = "dialog-blur")]
mod effects {
    use super::*;
    use windows_sys::Win32::System::{Power::*, SystemServices::GUID_POWER_SAVING_STATUS};

    use crate::backdrop::settings::EFFECTS;

    pub(crate) struct EffectWatch {
        power: HPOWERNOTIFY,
        transparency: Option<(UISettings, i64)>,
    }

    impl EffectWatch {
        pub(crate) fn watch(hwnd: HWND, look: &Look) -> Self {
            let power = unsafe {
                RegisterPowerSettingNotification(
                    hwnd,
                    &GUID_POWER_SAVING_STATUS,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                )
            };
            let window = hwnd as usize;
            let changed = TypedEventHandler::<UISettings, _>::new(move |_, _| {
                unsafe { PostMessageW(window as HWND, EFFECTS, 0, 0) };
                Ok(())
            });
            let settings = theme::settings().ok();
            let cookie = settings
                .as_ref()
                .and_then(|s| s.AdvancedEffectsEnabledChanged(&changed).ok());
            look.blur.update(effects(settings.as_ref()));
            let transparency = settings.zip(cookie);
            Self {
                power,
                transparency,
            }
        }
    }

    impl Drop for EffectWatch {
        fn drop(&mut self) {
            if self.power != 0 {
                unsafe { UnregisterPowerSettingNotification(self.power) };
            }
            if let Some((settings, cookie)) = &self.transparency {
                let _ = settings.RemoveAdvancedEffectsEnabledChanged(*cookie);
            }
        }
    }
}

#[cfg(feature = "dialog-blur")]
fn effects(settings: Option<&UISettings>) -> crate::backdrop::Effects {
    use windows_sys::Win32::{Graphics::Dwm::DwmIsCompositionEnabled, System::Power::*};
    let mut composition = 0;
    let mut power = SYSTEM_POWER_STATUS::default();
    crate::backdrop::Effects {
        composition: unsafe { DwmIsCompositionEnabled(&mut composition) >= 0 && composition != 0 },
        saving_power: unsafe {
            GetSystemPowerStatus(&mut power) == 0 || power.SystemStatusFlag != 0
        },
        transparency: settings
            .and_then(|s| s.AdvancedEffectsEnabled().ok())
            .unwrap_or(false),
    }
}

#[cfg(feature = "dialog-blur")]
pub(crate) fn read_effects() -> crate::backdrop::Effects {
    effects(theme::settings().ok().as_ref())
}

fn contrast() -> Option<Contrast> {
    high_contrast().then(|| Contrast {
        window: system(COLOR_WINDOW),
        text: system(COLOR_WINDOWTEXT),
        link: system(COLOR_HOTLIGHT),
        disabled: system(COLOR_GRAYTEXT),
        button: system(COLOR_BTNFACE),
        button_text: system(COLOR_BTNTEXT),
        highlight: system(COLOR_HIGHLIGHT),
        highlight_text: system(COLOR_HIGHLIGHTTEXT),
    })
}

impl Look {
    /// The window's DPI multiplied by the text scale, so that the page is laid
    /// out for larger text and everything on it stays in proportion.
    pub(super) fn dpi(&self, hwnd: HWND) -> u32 {
        unsafe { GetDpiForWindow(hwnd) * self.percent() / 100 }
    }

    /// The person works in this window.
    #[cfg(feature = "hints")]
    pub(super) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    #[cfg(feature = "resident")]
    pub(super) fn fill(&self, size: Option<(u32, u32)>) {
        *self.full.lock().unwrap() = size;
    }

    /// Whether a page of `size` pixels fills the monitor. The size and the state come from
    /// another thread, one after the other.
    #[cfg(feature = "resident")]
    pub(super) fn fills(&self, size: (u32, u32)) -> bool {
        *self.full.lock().unwrap() == Some(size)
    }

    /// Whether this press of Escape leaves the full screen, or repeats the one that did.
    #[cfg(feature = "resident")]
    pub(super) fn leaves(&self, repeat: bool) -> bool {
        if !repeat {
            let full = self.full.lock().unwrap().is_some();
            self.left.store(full, Ordering::Release);
        }
        self.left.load(Ordering::Acquire)
    }

    fn percent(&self) -> u32 {
        match self.text.load(Ordering::Acquire) {
            0 => 100,
            percent => percent,
        }
    }

    /// The person's text scale, from 1 to 2.25.
    #[cfg(feature = "forms")]
    pub(super) fn text_scale(&self) -> f32 {
        self.percent() as f32 / 100.
    }

    fn read_text(&self, settings: &UISettings) {
        // Windows offers 100% to 225%.
        let scale = settings.TextScaleFactor().unwrap_or(1.).clamp(1., 2.25);
        let percent = (scale * 100.).round() as u32;
        self.text.store(percent, Ordering::Release);
    }

    /// `turns` is whether the app reads how the display is turned.
    pub(super) fn watch(self: &Arc<Self>, hwnd: HWND, turns: bool) -> Option<Watch> {
        if turns {
            let shown = monitor(hwnd);
            let now = turn(shown);
            if now.is_some() {
                self.monitor.store(shown as usize, Ordering::Release);
            }
            let now = now.unwrap_or_else(upright) | READS;
            self.turn.store(now, Ordering::Release);
        }
        *self.contrast.lock().unwrap() = contrast();
        self.active
            .store(unsafe { GetForegroundWindow() } == hwnd, Ordering::Release);
        let settings = theme::settings().ok()?;
        self.read_text(&settings);
        let (look, window) = (Arc::downgrade(self), hwnd as usize);
        let changed = TypedEventHandler::<UISettings, _>::new(move |source, _| {
            if let (Some(settings), Some(look)) = (source.as_ref(), look.upgrade()) {
                look.read_text(settings);
                unsafe { PostMessageW(window as HWND, RESCALE, 0, 0) };
            }
            Ok(())
        });
        let cookie = settings.TextScaleFactorChanged(&changed).ok()?;
        Some(Watch(settings, cookie))
    }

    /// How the display is turned, if the app reads it.
    pub(crate) fn turn(&self) -> Option<u32> {
        let turn = self.turn.load(Ordering::Acquire);
        (turn != 0).then_some(turn & !READS)
    }

    /// True when the engine has something new to read.
    pub(super) fn message(&self, hwnd: HWND, message: u32, wparam: WPARAM) -> bool {
        match message {
            // A window can move to a display that is turned another way.
            WM_DISPLAYCHANGE | WM_MOVE if self.turn().is_some() => {
                let shown = monitor(hwnd);
                // A drag sends many moves on one display.
                if message == WM_MOVE && self.monitor.load(Ordering::Acquire) == shown as usize {
                    return false;
                }
                // Without an answer the last one stays, and the next move asks again.
                let Some(now) = turn(shown) else {
                    return false;
                };
                self.monitor.store(shown as usize, Ordering::Release);
                self.turn.swap(now | READS, Ordering::AcqRel) != now | READS
            }
            WM_ACTIVATE => {
                let active = wparam as u32 & 0xffff != WA_INACTIVE;
                self.active.swap(active, Ordering::AcqRel) != active
            }
            #[cfg(feature = "place")]
            WM_TIMECHANGE => !self.moved.swap(true, Ordering::AcqRel),
            WM_SYSCOLORCHANGE | WM_SETTINGCHANGE | WM_THEMECHANGED => {
                let now = contrast();
                let changed = std::mem::replace(&mut *self.contrast.lock().unwrap(), now) != now;
                // A new zone or locale arrives as a setting.
                #[cfg(feature = "place")]
                let changed = changed
                    | (message == WM_SETTINGCHANGE && !self.moved.swap(true, Ordering::AcqRel));
                changed
            }
            _ => false,
        }
    }

    pub(super) fn apply<C: crate::Sources>(
        &self,
        display: &mut Display<C>,
        minimized: bool,
    ) -> Result<(), String> {
        display.host.set_contrast(*self.contrast.lock().unwrap());
        if let Some(turn) = self.turn() {
            display.host.follow_turn(turn)?;
        }
        #[cfg(feature = "place")]
        {
            let told = self.moved.swap(false, Ordering::AcqRel);
            display.host.follow_place(told)?;
            let active = self.active.load(Ordering::Acquire);
            #[cfg(feature = "resident")]
            let (kept, restores) = self.kept.now();
            #[cfg(feature = "resident")]
            if kept || !minimized {
                return display.host.follow_kept(active, kept, restores);
            }
            display.host.follow_window(active, minimized)?;
        }
        #[cfg(not(feature = "place"))]
        let _ = minimized;
        Ok(())
    }
}
