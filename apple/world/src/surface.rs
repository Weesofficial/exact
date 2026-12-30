//! Rows of the world table that an app's `Surface` draws (LLP 1009).
use crate::{AppleDeviceEvent, Sides, WorldSession};
use exact_game_host::{Made, Refusal};
use exact_game_mount::Posted;
pub use exact_game_os_text::Face;
use exact_game_surface::HostEvent;
pub use exact_gpu_surface::Surface;
use exact_gpu_surface::{Glyphs, Input, Key, Modifiers, Phase, Pointer, Rows};

/// The places of the queue that moves leave free, for the presses and keys that must end.
const KEPT: usize = 16;

/// The row geometry and UTF-16 offsets that Apple accessibility APIs use.
#[repr(C)]
pub struct WorldRows {
    top: f32,
    height: f32,
    selected: isize,
    selected_len: isize,
}
impl From<&Rows> for WorldRows {
    fn from(rows: &Rows) -> Self {
        let units = |text: &str| text.encode_utf16().count() as isize;
        let (selected, selected_len) = rows.selected.as_ref().map_or((-1, 0), |range| {
            let (before, inside) = (&rows.text[..range.start], &rows.text[range.clone()]);
            (units(before), units(inside))
        });
        Self {
            top: rows.top,
            height: rows.height,
            selected,
            selected_len,
        }
    }
}

impl HostEvent for AppleDeviceEvent {
    fn input(&self) -> Option<Input<'_>> {
        match self {
            Self::Surface(pointer) => Some(Input::Pointer(*pointer)),
            Self::Action { name, down } => Some(Input::Key(Key::new(name, *down))),
            _ => None,
        }
    }
}

/// What a row's [`WorldMake`](crate::WorldMake) runs for the surface that `app.json` calls
/// `name`. It keeps nothing.
pub fn make<S: Surface + 'static>(
    name: &'static str,
    sides: Sides,
) -> Result<Made<AppleDeviceEvent>, Refusal> {
    let fonts = sides.fonts;
    let glyphs = move || glyphs(fonts);
    exact_game_surface::make::<S, _>(name, sides.shaders, sides.draw, sides.link, glyphs)
}
#[cfg(target_vendor = "apple")]
fn glyphs(fonts: &'static [Face]) -> Box<dyn Glyphs> {
    Box::new(exact_game_os_text::SystemGlyphs::new(fonts))
}
/// A test on another system has no Core Text.
#[cfg(not(target_vendor = "apple"))]
fn glyphs(_fonts: &'static [Face]) -> Box<dyn Glyphs> {
    Box::new(exact_gpu_surface::Boxes)
}

impl WorldSession {
    /// Reads the texture after applying the arguments already posted to this surface.
    #[cfg(feature = "capture")]
    pub fn capture(&self, receive: exact_gpu_surface::Capture) {
        self.link.capture(receive);
        self.draw.request_draw();
    }

    /// Passes the arguments that the `canvas` has now, as [`exact_gpu_surface::Args::read`]
    /// takes them. The surface hears them once, before its next draw, if one differs.
    pub fn set_args(&self, args: &[u8]) {
        if self.link.set_args(args) {
            self.draw.request_draw();
        }
    }
    /// Passes a finger or the mouse. Answers whether the surface will hear it: a move gives way
    /// when little room is left, and a hover always finds room.
    pub fn point(&self, pointer: Pointer, timestamp_s: f64) -> bool {
        if matches!(pointer.phase, Phase::Hover | Phase::Leave) {
            self.gesture(Input::Pointer(pointer));
            return true;
        }
        let at = self.clocks.event_time(timestamp_s);
        let event = AppleDeviceEvent::Surface(pointer);
        let mut handle = self.handle();
        let room = pointer.phase != Phase::Move || handle.room() > KEPT;
        room && handle.input(Posted::Device { at, event }).is_ok()
    }
    #[cfg(feature = "editor")]
    pub(crate) fn edit(&self, edit: exact_gpu_surface::Edit) -> bool {
        let accepted = self.link.edit(edit);
        if accepted {
            self.draw.request_draw();
        }
        accepted
    }

    /// Queue a layout key beside the gestures, reserving room for its release.
    pub(crate) fn surface_key(
        &self,
        code: &str,
        down: bool,
        mut modifiers: Modifiers,
        text: &str,
        plain: &str,
    ) -> bool {
        // Apple encodes function keys as private-use characters.
        let special = |s: &str| {
            s.chars()
                .any(|c| c.is_control() || ('\u{f700}'..='\u{f747}').contains(&c))
        };
        let key = match code {
            "ShiftLeft" | "ShiftRight" => "Shift",
            "AltLeft" | "AltRight" => "Alt",
            "ControlLeft" | "ControlRight" => "Control",
            "MetaLeft" | "MetaRight" => "Meta",
            "NumpadEnter" => "Enter",
            "NumLock" => "Clear",
            "Enter" | "Escape" | "Backspace" | "Tab" | "Delete" | "CapsLock" | "Home" | "End"
            | "PageUp" | "PageDown" | "Insert" | "ContextMenu" => code,
            _ if code.starts_with("Arrow")
                || code.starts_with('F') && code[1..].parse::<u8>().is_ok() =>
            {
                code
            }
            // Control can turn a letter into a control byte. Command can change layouts.
            _ if modifiers.control || modifiers.meta => {
                if plain.is_empty() || special(plain) {
                    "Unidentified"
                } else {
                    plain
                }
            }
            _ if special(text) => "Unidentified",
            _ if text.is_empty() => "Dead",
            _ => {
                if modifiers.alt && !plain.is_empty() && text != plain {
                    modifiers.alt = false;
                }
                text
            }
        };
        let accepted = self.link.key(Key {
            key,
            modifiers,
            ..Key::new(code, down)
        });
        if accepted {
            self.draw.request_draw();
        }
        accepted
    }

    /// Adds a hover, a wheel or a pinch step to those that the next frame takes.
    pub fn gesture(&self, step: Input<'_>) {
        self.link.step(step);
        self.draw.request_draw();
    }
    /// The text that the surface described last, if it is a new one.
    pub fn take_description(&self) -> Option<Rows> {
        self.link.take_rows()
    }
    /// Wakes a resting canvas when a reader starts or stops.
    pub fn read(&self, active: bool) {
        if self.link.read(active) {
            self.draw.request_draw();
        }
    }
    /// The oldest message that the surface sent and no call has taken.
    pub fn take_message(&self) -> Option<String> {
        self.link.take_message()
    }
}
