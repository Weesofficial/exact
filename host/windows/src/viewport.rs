use super::*;

impl Viewport {
    pub(super) fn accept_for<C: Sources>(&self, message: &Message) -> Option<Input> {
        let input = self.accept(message)?;
        // The player samples a batch against one frame. A queued key outside
        // that batch must not act on a new track or a new focus.
        #[cfg(all(feature = "paired-arrows", feature = "shell"))]
        if C::ROOT_HORIZONTAL
            && matches!(input, Input::Stroke(..))
            && message.version != self.targets.version.load(Ordering::Acquire)
        {
            return None;
        }
        Some(input)
    }

    pub(super) fn accept(&self, message: &Message) -> Option<Input> {
        if !Arc::ptr_eq(&message.window.version, &self.targets.version) {
            return None;
        }
        #[cfg(all(windows, feature = "player"))]
        if let Some(ticket) = &message.navigation {
            ticket.upgrade()?;
        }
        #[cfg(any(feature = "slider", feature = "button-access", not(feature = "shell")))]
        let current = self.targets.version.load(Ordering::Acquire);
        // A press stays good while every control is where the person saw it.
        #[cfg(feature = "shell")]
        let stale = message.version < self.placed_since;
        #[cfg(not(feature = "shell"))]
        let stale = message.version != current;
        #[cfg(feature = "button-access")]
        if message.button.is_some() && message.version != current {
            return None;
        }
        Some(match message.input {
            #[cfg(feature = "slider")]
            Input::Drag(_) if message.version != current => Input::Cancel,
            Input::Wheel(..) if message.version >= self.wheel_since => message.input,
            #[cfg(feature = "shell")]
            Input::Pan(..) if message.version < self.wheel_since => Input::Tick,
            // A key goes to the focus, wherever that is now.
            #[cfg(feature = "shell")]
            Input::Stroke(..) if message.version != 0 => message.input,
            #[cfg(feature = "tray")]
            Input::Typed(..) if message.version != 0 => message.input,
            #[cfg(feature = "tray")]
            Input::Typed(..) => Input::Cancel,
            // A drag moves the page under itself, and its element still hears the end.
            #[cfg(feature = "pointers")]
            Input::MouseUp(x, y, held) if message.version == 0 || stale => Input::Lift(x, y, held),
            #[cfg(feature = "pointers")]
            Input::MouseDown(..) if message.version == 0 || stale => Input::Cancel,
            // An element can hold the pointer, and neither message ends that.
            #[cfg(feature = "pointers")]
            Input::Wheel(..) | Input::Context(..) if message.version == 0 || stale => Input::Tick,
            Input::Down(..)
            | Input::Up(..)
            | Input::MouseUp(..)
            | Input::Context(..)
            | Input::Wheel(..)
            | Input::Stroke(..)
                if message.version == 0 || stale =>
            {
                Input::Cancel
            }
            input => input,
        })
    }

    pub(super) fn publish(&mut self, changed: bool, moved: bool, same_port: bool) {
        if changed || self.shown != self.pixels {
            let version = self.targets.version.fetch_add(1, Ordering::Release) + 1;
            #[cfg(feature = "shell")]
            if moved || self.shown != self.pixels {
                self.placed_since = version;
            }
            #[cfg(not(feature = "shell"))]
            let _ = moved;
            if !same_port || self.shown != self.pixels {
                self.wheel_since = version;
            }
        }
        self.shown = self.pixels;
    }
}

impl Targets {
    pub fn capture(&self, input: Input) -> Message {
        Message {
            #[cfg(all(windows, feature = "text-drag"))]
            lift: None,
            #[cfg(feature = "button-access")]
            button: None,
            #[cfg(feature = "semantics")]
            element: None,
            input,
            #[cfg(all(windows, feature = "slider"))]
            drag: None,
            #[cfg(all(windows, feature = "shell"))]
            moved: None,
            #[cfg(all(windows, feature = "post-attention"))]
            minimized_at: if matches!(input, Input::Size(0, 0)) {
                self.attention
                    .as_ref()
                    .map_or(0, |s| s.lock().unwrap().epoch())
            } else {
                0
            },
            #[cfg(all(windows, feature = "player"))]
            navigation: None,
            #[cfg(feature = "fields")]
            field: None,
            #[cfg(feature = "web")]
            heard: None,
            #[cfg(all(windows, feature = "copy-text"))]
            press: None,
            #[cfg(all(windows, feature = "text-export"))]
            save: None,
            #[cfg(all(windows, feature = "shortcut-menu"))]
            choice: None,
            #[cfg(all(windows, feature = "tray"))]
            status: None,
            #[cfg(all(windows, feature = "authored-tests"))]
            hold: None,
            window: self.clone(),
            version: self.version.load(Ordering::Acquire),
        }
    }
}

#[cfg(feature = "web")]
impl Targets {
    /// What the window learned of the document of an `iframe`.
    pub fn heard(&self, heard: crate::frames::Heard) -> Message {
        let mut message = self.capture(Input::Tick);
        message.heard = Some(heard);
        message
    }

    /// A page of the web did something. The first report that waits needs this message. The
    /// engine's thread reads them all with each message, so a full queue loses none. `press` is
    /// the focus interval in which the person pressed the link of the report.
    pub fn told(
        &self,
        document: u64,
        press: Option<u64>,
        told: display::host::pages::Told,
    ) -> Option<Message> {
        let first = self.reports.add(document, press, told);
        first.then(|| self.capture(Input::Tick))
    }

    /// The press of the report whose action runs now. The message that brought the report can be
    /// any other one, so its own press says nothing of the link.
    pub fn told_press(&self) -> Option<u64> {
        self.reports.press()
    }
}

#[cfg(feature = "text-drag")]
pub(super) fn admit_drag<C: Sources>(plan: &Plan, writer: bool) -> Result<(), String> {
    use exact_core_plan::{native_tables::transfer_property, vocab::PropId};
    use exact_plan::{BindingKind, EventKind::*};

    if !C::DRAG_TEXT || !writer {
        return Err(
            "Windows drag and drop needs DRAG_TEXT, copyText and a clipboard.write grant".into(),
        );
    }
    for prop in plan.bindings.iter().filter(|b| b.kind == BindingKind::Prop) {
        if let Some(key) = PropId::from_wire(prop.id).filter(|&p| transfer_property(p)) {
            if !matches!(key, PropId::Draggable | PropId::TransferText) {
                return Err(
                    "Windows accepts only draggable links with DataTransfer(text=...)".into(),
                );
            }
        }
    }
    if plan.handlers.iter().any(|h| {
        matches!(
            h.event,
            Dragstart | Dragend | Dragenter | Dragover | Dragleave | Drop
        )
    }) {
        return Err("Windows does not support drag and drop handlers".into());
    }
    for node in plan.nodes.iter() {
        let count = |p: PropId| {
            node.bindings
                .iter()
                .map(|id| plan.binding(id))
                .filter(|b| b.kind == BindingKind::Prop && b.id == p as u16)
                .count()
        };
        match (count(PropId::Draggable), count(PropId::TransferText)) {
            (0, 0) => (),
            (1, 1) if node.node_type == NodeType::Pressable as u8 && count(PropId::Href) == 1 => (),
            _ => {
                return Err("Put draggable and DataTransfer(text=...) together on one link".into())
            }
        }
    }
    Ok(())
}
