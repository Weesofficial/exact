/// One event for a surface. Later versions add kinds, so a `match` needs a `_` arm.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Input<'a> {
    Pointer(Pointer),
    Wheel(Wheel),
    Pinch(Pinch),
    Key(Key<'a>),
    /// An input method edits at the drawer's cursor.
    Edit(&'a Edit),
    /// Whether the surface's window takes input now. Before a loss, a held pointer is cancelled
    /// and every held key is released.
    Focus(bool),
    /// Whether the host shows this surface. A surface starts visible. Before hiding it,
    /// the host ends held keys, contacts and gestures.
    Visibility(bool),
    /// The text of a `postMessage` to this surface.
    Message(&'a str),
}

/// The surface owns the document. Only the draft belongs to the input method.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Replace the draft. The marked range in it is half-open, in UTF-16 units.
    Compose { text: String, marked: [u32; 2] },
    /// Discard the draft and insert this text once. Empty cancels, and Enter commits "\n".
    Commit(String),
    /// Remove text on each side of the cursor or draft, in UTF-16 units unless
    /// `code_points` asks for Unicode scalar values.
    Delete {
        before: u32,
        after: u32,
        code_points: bool,
    },
}

/// The device behind a contact. Contact zero can belong to any of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    /// The host did not identify the device.
    Unknown,
    /// Also a trackpad.
    Mouse,
    Touch,
    Pen,
}

/// A finger, a pen or the mouse. Two fingers that pinch cancel their contacts, and
/// [`Input::Pinch`] follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub kind: PointerKind,
    pub phase: Phase,
    /// Points from the canvas's top left corner.
    pub at: [f32; 2],
    /// Tells contacts apart that are down together: 0 for the first.
    pub contact: u8,
    /// The [`MouseEvent.button`](https://www.w3.org/TR/uievents/#dom-mouseevent-button) of a
    /// press: 0 for the main one and for a finger, 1 for the middle, 2 for the right.
    pub button: u8,
    pub modifiers: Modifiers,
}
impl Pointer {
    /// The first finger, or the mouse with its main button, and no modifier.
    pub fn new(phase: Phase, at: [f32; 2]) -> Self {
        Self {
            phase,
            at,
            kind: PointerKind::Unknown,
            contact: 0,
            button: 0,
            modifiers: Modifiers::default(),
        }
    }
}

/// `Down` comes first and `Up` or `Cancel` last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
    /// The mouse or a pen moves over the canvas with no button down. Only a [`Pointer`] has it.
    Hover,
    /// The pointer that hovered has left the canvas.
    Leave,
}

/// The modifier keys that are down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    /// Option on a Mac.
    pub alt: bool,
    /// Command on a Mac.
    pub meta: bool,
}

/// A turn of the mouse's wheel, or a scroll with a trackpad. Turns that come before a frame
/// arrive as one, with their sum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wheel {
    /// Points from the canvas's top left corner.
    pub at: [f32; 2],
    /// Points to scroll by. Positive numbers go right and down in the content.
    pub delta: [f32; 2],
    /// Whether the device measures in points, as a trackpad does. A wheel with steps does not.
    pub precise: bool,
    /// None from a wheel with steps, which has no start and no end.
    pub phase: Option<Phase>,
    /// Those of the steps that arrive as one. Steps with others arrive apart.
    pub modifiers: Modifiers,
    /// Whether the fingers are off the trackpad and the scroll runs out by itself. It has a
    /// `Down` and an `Up` of its own.
    pub momentum: bool,
}

/// Two fingers that move apart or together. Steps that come before a frame arrive as one, with
/// their product.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pinch {
    /// Halfway between the fingers, in points from the canvas's top left corner.
    pub at: [f32; 2],
    /// What to multiply the size by since the step before.
    pub scale: f32,
    pub phase: Phase,
}

/// A physical key. A held key repeats its press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key<'a> {
    /// The [`KeyboardEvent.code`](https://www.w3.org/TR/uievents-code/) name, such as `KeyA`.
    pub code: &'a str,
    /// The [`KeyboardEvent.key`](https://www.w3.org/TR/uievents-key/) value of the press: the text
    /// that the keyboard's layout gives it, such as `é`, or a name, such as `Enter`. A dead key is
    /// `Dead`, and the next press has the whole character. A release has the value of its press.
    pub key: &'a str,
    pub down: bool,
    /// Whether the key was down already.
    pub repeat: bool,
    /// `alt` is false when it chose the character, as AltGr does.
    pub modifiers: Modifiers,
}
impl<'a> Key<'a> {
    /// A key whose layout and modifiers are not known.
    pub fn new(code: &'a str, down: bool) -> Self {
        Self {
            code,
            key: "",
            down,
            repeat: false,
            modifiers: Modifiers::default(),
        }
    }
    /// The character that this press types. A release, a shortcut and a named key type none.
    pub fn text(&self) -> Option<&'a str> {
        let Modifiers {
            control, alt, meta, ..
        } = self.modifiers;
        let typed = self.down && !(control || alt || meta) && self.key.chars().count() == 1;
        typed.then_some(self.key)
    }
}
