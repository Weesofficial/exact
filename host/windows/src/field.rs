//! A native text field keeps its own draft, history and text service binding.
pub mod admit;
use crate::{Display, Host, Input, Message, Sources, Targets, Viewport};
use display::{host::TerminalNodeMeta, paint::Control as Painted, Rect};
use exact_scene::{flag, Authored, Kind, Snapshot};
use exact_windows_editor::{Edit, Field};
use std::sync::{atomic::Ordering, Arc};

#[cfg(windows)]
mod control;
#[cfg(all(windows, feature = "field-drop"))]
pub use control::receive::TextReceiver;
#[cfg(windows)]
pub use control::{wheel_lines, Control, FieldHost};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    Text,
    Digits,
    Decimal,
    Email,
    Tel,
    Url,
    Search,
}

impl Keyboard {
    pub fn parse(mode: &str) -> Result<Self, String> {
        match mode.to_ascii_lowercase().as_str() {
            "text" => Ok(Self::Text),
            "numeric" | "number" => Ok(Self::Digits),
            "decimal" => Ok(Self::Decimal),
            "email" => Ok(Self::Email),
            "tel" => Ok(Self::Tel),
            "url" => Ok(Self::Url),
            "search" => Ok(Self::Search),
            _ => Err("use text, numeric, decimal, email, tel, url or search for inputmode".into()),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Face {
    pub field: Field,
    pub area: Rect,
    pub label: String,
    pub placeholder: Option<(String, u32)>,
    /// Dark field and text colours in RGBA order. None uses the normal editor.
    pub colors: Option<(u32, u32)>,
    pub read_only: bool,
    pub spellcheck: bool,
    pub secure: bool,
    pub multiline: bool,
    pub markdown: bool,
    pub submit: bool,
    pub max_length: Option<u32>,
    pub keyboard: Option<Keyboard>,
    pub initial: Arc<str>,
}

impl Face {
    /// Describe one mounted field. Preserve the initial text across later frames.
    pub fn project(
        snap: &exact_scene::Snapshot,
        meta: &TerminalNodeMeta,
        node: u32,
        area: Rect,
        initial: Arc<str>,
        keyboard: Option<Keyboard>,
    ) -> Self {
        let row = snap.item(node).unwrap().node;
        let prefs = meta.preferences.as_deref();
        let color = prefs
            .and_then(|p| p.placeholder_colour)
            .map_or(0x58697aff, |pair| pair[0]);
        let read_only = prefs.is_some_and(|p| p.read_only);
        Self {
            field: Field {
                session: snap.header.session,
                generation: row.generation.into(),
                node,
            },
            initial,
            keyboard,
            area,
            label: snap.name(node).unwrap_or_default(),
            colors: None,
            placeholder: meta
                .placeholder
                .as_ref()
                .filter(|s| !s.is_empty())
                .map(|s| (s.clone(), color)),
            read_only,
            spellcheck: !meta.secure
                && !read_only
                && prefs.is_some_and(|p| p.spellcheck == Some(true)),
            secure: meta.secure,
            markdown: meta.markup_markdown,
            submit: meta.has_submit,
            max_length: prefs.and_then(|p| p.max_length),
            multiline: row.flags & flag::FIELDMULTILINE != 0,
        }
    }
}

pub(crate) enum Event {
    Edit(Edit),
    #[cfg(feature = "forms")]
    Draft(exact_windows_editor::draft::Sent),
    Submit(Field, u64, u64),
    Find(Field, u64, u64, bool),
    Route(Field, Input),
}

impl Event {
    /// Whether this is typing, which can queue in the thousands. A draft holds
    /// the whole text, so a long one counts as an ordinary message.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn small(&self) -> bool {
        match self {
            Self::Edit(edit) => !edit.composing && edit.inserted.len() <= 4,
            #[cfg(feature = "forms")]
            Self::Draft(sent) => sent.text.len() <= 4096,
            _ => false,
        }
    }
}

pub(crate) struct Entry {
    face: Face,
    pub(super) accepted: u64,
    /// The first frame that showed this editor. An earlier editor for the
    /// same field can still have edits in the queue.
    pub(super) since: u64,
}

pub(crate) const LIMIT: usize = 1 + cfg!(feature = "paired-fields") as usize;

pub(crate) fn mount<C: Sources>(host: &mut Host<C>) -> Result<[Option<Entry>; LIMIT], String> {
    let mut entries: [Option<Entry>; LIMIT] = Default::default();
    if C::FIND_KEYS && (C::INPUTS != 1 || C::PICKER_SHORTCUT.is_some()) {
        return Err("FIND_KEYS requires one input without a picker shortcut".into());
    }
    if C::INPUTS > 0 {
        let snap = host.snapshot();
        let mut fields = snap.reading_order().into_iter().filter(|&id| {
            snap.item(id)
                .is_some_and(|i| Kind::of(i.node.kind) == Some(Kind::Field))
        });
        for slot in &mut entries[..C::INPUTS] {
            // A branch can add its input later.
            let Some(node) = fields.next() else { break };
            *slot = Some(Entry::mount(host, node)?);
        }
        if host.focus().is_none() {
            if let Some(entry) = entries.iter().flatten().find(|entry| {
                host.companion().nodes[&entry.node()]
                    .preferences
                    .as_ref()
                    .is_some_and(|p| p.autofocus)
            }) {
                host.set_focus(Some(entry.node()));
            }
        }
    }
    Ok(entries)
}

/// Whether `display` hides this node. A small window can also leave a field
/// without an area, and that field keeps its editor.
pub(crate) fn hidden(snap: &Snapshot, node: u32) -> bool {
    std::iter::successors(Some(node), |&id| snap.parent(id)).any(|id| {
        snap.row::<Authored>(id)
            .is_some_and(|(a, _)| a.state & exact_scene::state::DISPLAYNONE != 0)
    })
}

/// Follow a single input as branches and tabs show and hide it. Paired inputs
/// are permanent. Call this before presenting the frame with these controls.
pub(crate) fn follow<C: Sources>(
    view: &mut Viewport,
    host: &Host<C>,
    controls: &[Painted],
) -> Result<(), String> {
    if C::INPUTS != 1 {
        return Ok(());
    }
    let snap = host.snapshot();
    let mut shown = controls.iter().map(|c| c.node).filter(|&node| {
        snap.item(node).is_some_and(|i| {
            Kind::of(i.node.kind) == Some(Kind::Field) && i.node.flags & flag::EDITABLE != 0
        }) && !hidden(snap, node)
    });
    let node = shown.next();
    if shown.next().is_some() {
        return Err("show one input at a time in this display".into());
    }
    let slot = &mut view.entries[0];
    match (&*slot, node) {
        (Some(entry), Some(node)) if entry.matches(host, node) => (),
        (_, None) => *slot = None,
        (_, Some(node)) => {
            let mut entry = Entry::mount(host, node)?;
            // A changed set of controls gives this frame the next version.
            entry.since = view.targets.version.load(Ordering::Acquire) + 1;
            *slot = Some(entry);
        }
    }
    Ok(())
}

impl Entry {
    fn mount<C: Sources>(host: &Host<C>, node: u32) -> Result<Self, String> {
        let snap = host.snapshot();
        let meta = &host.companion().nodes[&node];
        let mode = meta
            .preferences
            .as_ref()
            .and_then(|p| p.input_mode.as_deref());
        let initial = host.field_text(node);
        let mut face = Face::project(
            snap,
            meta,
            node,
            Rect::default(),
            Arc::from(initial),
            mode.map(Keyboard::parse).transpose()?,
        );
        if C::FIND_KEYS && (face.multiline || face.keyboard != Some(Keyboard::Search)) {
            return Err("FIND_KEYS requires one single-line input with inputmode=search".into());
        }
        if face.multiline {
            face.submit = C::CTRL_ENTER.is_some_and(|(id, _)| meta.id.as_deref() == Some(id));
        }
        let flags = snap.item(node).unwrap().node.flags;
        if flags & (flag::EDITABLE | flag::DISABLED) != flag::EDITABLE
            || face.secure
            || face.read_only
        {
            return Err("use an editable plain text field".into());
        }
        face.max_length = Some(admit::display_limit(&face.label, face.max_length, initial)?);
        Ok(Self {
            face,
            accepted: 0,
            since: 0,
        })
    }

    pub(crate) fn matches<C: Sources>(&self, host: &Host<C>, node: u32) -> bool {
        let field = self.face.field;
        let snap = host.snapshot();
        node == field.node
            && snap.header.session == field.session
            && snap
                .item(node)
                .is_some_and(|i| u64::from(i.node.generation) == field.generation)
    }

    pub(crate) fn node(&self) -> u32 {
        self.face.field.node
    }

    pub(crate) fn focused<C: Sources>(&self, host: &Host<C>) -> bool {
        host.focus() == Some(self.face.field.node)
    }

    pub(crate) fn route<C: Sources>(&self, host: &mut Host<C>, input: Input) -> Result<(), String> {
        match input {
            Input::FieldFocus(focused) if self.focused(host) != focused => {
                host.set_focus(focused.then_some(self.node()));
            }
            #[cfg(any(feature = "paired-fields", feature = "picker-result"))]
            Input::Stroke(key, held, false)
                if (C::INPUTS == 2 || C::PICKER_SHORTCUT.is_some()) && self.focused(host) =>
            {
                host.stroke(key, held, false)?;
            }
            Input::FieldTab(shift) if self.focused(host) => {
                host.stroke(
                    "Tab",
                    crate::Held {
                        shift,
                        ..Default::default()
                    },
                    false,
                )?;
            }
            _ => (),
        }
        Ok(())
    }

    fn deliver<C: Sources>(&mut self, host: &mut Host<C>, event: Event) -> Result<(), String> {
        let field = self.face.field;
        let edit = match event {
            Event::Edit(edit) => edit,
            #[cfg(feature = "forms")]
            Event::Draft(_) => return Ok(()),
            Event::Route(_, input) => return self.route(host, input),
            Event::Find(_, _, revision, shift) => {
                if C::FIND_KEYS && self.focused(host) && revision == self.accepted {
                    let held = crate::Held {
                        shift,
                        ..Default::default()
                    };
                    host.stroke("F3", held, false)?;
                }
                return Ok(());
            }
            Event::Submit(_, _, revision) => {
                if self.face.submit && self.focused(host) && revision == self.accepted {
                    if self.face.multiline {
                        if let Some((_, id)) = C::CTRL_ENTER {
                            press_button(host, id)?;
                        }
                    } else {
                        host.submit(field.node)?;
                    }
                }
                return Ok(());
            }
        };
        if edit.revision != self.accepted + 1 {
            return Err("out of order input edit".into());
        }
        #[cfg(feature = "range-text")]
        host.take_replacement();
        let mut units: Vec<_> = host.field_text(field.node).encode_utf16().collect();
        let range = edit.replaced;
        let limit = self.face.max_length.unwrap() as usize;
        if units.get(range.clone()).is_none()
            || edit.inserted.contains(['\r', '\0'])
            || (!self.face.multiline && edit.inserted.contains('\n'))
            || units.len() - range.len() + edit.inserted.encode_utf16().count() > limit
        {
            return Err("invalid text field edit".into());
        }
        units.splice(range, edit.inserted.encode_utf16());
        let value = String::from_utf16(&units).map_err(|_| "input edit splits a character")?;
        host.enter(field.node, value)?;
        self.accepted = edit.revision;
        Ok(())
    }
}

fn press_button<C: Sources>(host: &mut Host<C>, id: &str) -> Result<(), String> {
    let Some(frame) = host.presented() else {
        return Ok(());
    };
    let mut matches = frame.controls.iter().filter_map(|control| {
        let meta = host.companion().nodes.get(&control.node)?;
        (meta.has_press && meta.id.as_deref() == Some(id)).then_some(control.node)
    });
    if let (Some(node), None) = (matches.next(), matches.next()) {
        host.press(node)?;
    }
    Ok(())
}

impl Targets {
    pub(crate) fn route(&self, field: Field, input: Input) -> Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::Route(field, input));
        message
    }

    pub fn field_focus(&self, field: Field, focused: bool) -> Message {
        self.route(field, Input::FieldFocus(focused))
    }

    pub fn field_tab(&self, field: Field, shift: bool) -> Message {
        self.route(field, Input::FieldTab(shift))
    }

    /// Forward shortcuts only after the focused editor and text service decline.
    #[cfg(any(feature = "paired-fields", feature = "picker-result"))]
    pub fn field_shortcut(
        &self,
        field: Field,
        key: &'static str,
        held: crate::Held,
        repeat: bool,
    ) -> Option<Message> {
        #[cfg(feature = "picker-result")]
        if self.picker.is_some() {
            let input = Input::Stroke(key, held, repeat);
            let cancel = key == "Escape" && !repeat && held == crate::Held::default();
            return (cancel || self.command(input).is_some()).then(|| self.route(field, input));
        }
        if repeat || held.alt || held.meta {
            return None;
        }
        match (key, held.control, held.shift) {
            ("f", true, false) | ("F3", false, _) | ("Escape", false, false) => {
                Some(self.route(field, Input::Stroke(key, held, false)))
            }
            _ => None,
        }
    }

    /// Capture an edit on its owning window. The live field supplies the frame it saw.
    pub fn edit(&self, edit: Edit) -> Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::Edit(edit));
        message
    }

    /// Repeat a search after flushing edits through this draft revision.
    pub fn find_again(&self, field: Field, displayed: u64, revision: u64, back: bool) -> Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::Find(field, displayed, revision, back));
        message
    }

    /// Capture Enter after flushing edits through this draft revision.
    pub fn submit(&self, field: Field, displayed: u64, revision: u64) -> Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::Submit(field, displayed, revision));
        message
    }
}

impl<C: Sources> Display<C> {
    pub(crate) fn deliver_field(&mut self, event: Event, shown: u64) -> Result<(), String> {
        let (field, displayed) = match &event {
            Event::Edit(edit) => (edit.field, edit.displayed),
            Event::Submit(field, displayed, _) | Event::Find(field, displayed, _, _) => {
                (*field, *displayed)
            }
            Event::Route(field, _) => (*field, shown),
            #[cfg(feature = "forms")]
            Event::Draft(sent) => (sent.field, shown),
        };
        if displayed > 0 && displayed <= shown {
            if let Some(entry) = self.view.entries.iter_mut().flatten().find(|e| {
                e.face.field == field && displayed >= e.since && e.matches(&self.host, field.node)
            }) {
                entry.deliver(&mut self.host, event)?;
            }
        }
        Ok(())
    }

    fn plain_edit(&self, message: &Message) -> Option<(Field, u64, u64)> {
        let Event::Edit(edit) = message.field.as_ref()? else {
            return None;
        };
        (!edit.composing
            && self
                .view
                .entries
                .iter()
                .flatten()
                .any(|e| edit.field == e.face.field)
            && edit.displayed != 0
            && edit.displayed <= message.version
            && self.view.accept(message).is_some())
        .then_some((edit.field, edit.displayed, edit.revision))
    }

    pub(crate) fn sample_edits(
        &mut self,
        mut event: Message,
        pending: &mut Option<Message>,
        mut poll: impl FnMut() -> Option<Message>,
    ) -> Result<Message, String> {
        // Keep each Contract turn. The engine can hold changes behind its
        // first unshown revision until the presenter acknowledges it.
        let Some((field, shown, mut revision)) = self.plain_edit(&event) else {
            return Ok(event);
        };
        for _ in 1..8 {
            if self.host.unanswered() != 0 || self.host.deadline().is_some() {
                break;
            }
            let Some(after) = revision.checked_add(1) else {
                break;
            };
            let Some(next) = poll() else { break };
            if next.version != event.version
                || self.plain_edit(&next) != Some((field, shown, after))
            {
                *pending = Some(next);
                break;
            }
            self.receive(event)?;
            event = next;
            revision = after;
        }
        Ok(event)
    }

    /// Take a request for the first editor only. Paired presenters use take_field_replacement.
    #[cfg(feature = "range-text")]
    pub fn take_replacement(&mut self) -> Option<(u64, Box<display::TextReplacement>)> {
        let (field, revision, edit) = self.take_field_replacement()?;
        (self.view.entries[0].as_ref()?.face.field == field).then_some((revision, edit))
    }

    /// Pair the request with its target and that editor's accepted revision.
    #[cfg(feature = "range-text")]
    pub fn take_field_replacement(
        &mut self,
    ) -> Option<(Field, u64, Box<display::TextReplacement>)> {
        let (node, edit) = self.host.take_replacement()?;
        let entry = self
            .view
            .entries
            .iter()
            .flatten()
            .find(|e| e.matches(&self.host, node))?;
        Some((entry.face.field, entry.accepted, edit))
    }

    pub fn input_face(&self) -> Option<(Face, u64)> {
        self.input_face_at(0)
    }

    /// Read an editor's initial text and current bounds in startup reading order.
    pub fn input_face_at(&self, index: usize) -> Option<(Face, u64)> {
        let mut face = self.view.entries.get(index)?.as_ref()?.face.clone();
        let painted = self.host.presented()?;
        let target = painted
            .controls
            .iter()
            .find(|c| c.node == face.field.node)?;
        face.area = target.rect.intersect(target.clip);
        face.colors = self.host.dark_field_colors(face.field.node);
        Some((face, self.view.targets.version.load(Ordering::Acquire)))
    }
}
