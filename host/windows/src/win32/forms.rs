//! The one native editor over the focused field (LLP 1271.002 D1 to D3).
//!
//! The painter draws every field. This thread covers the focused field's text
//! with an editor, and keeps the draft and undo history of the others.
use super::{entry::INSTALL, keys, modifiers, Display, Message, Port};
use crate::{
    field::{Control, Face, FieldHost},
    forms::{Active, Shown},
    labels, Fonts,
};
use display::Rect;
use exact_windows_editor::{
    draft::Draft,
    tsf::{EditTarget, Line, Parked, Typeface},
    Edit, Field, Top,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[derive(Default)]
pub(crate) struct Pending {
    last: Option<Shown>,
    next: Option<(Shown, Option<([u32; 2], bool)>)>,
}

/// Send the editor again. It takes the person's text size when it is placed.
#[cfg(feature = "appearance")]
pub(super) fn renew(targets: &crate::Targets) {
    targets.forms.lock().unwrap().last = None;
}

/// Give the window the editor that the frame just shown needs.
pub(super) fn publish<C: crate::Sources>(
    handle: usize,
    display: &mut Display<C>,
) -> std::result::Result<(), String> {
    let shown = display.forms();
    let mut pending = display.view.targets.forms.lock().unwrap();
    let range = display.host.take_field_range();
    if range.is_none() && pending.last.as_ref() == Some(&shown) {
        return Ok(());
    }
    pending.last = Some(shown.clone());
    // A newer frame may reach the window before it installs the command.
    let range = range.or_else(|| {
        let (old, range) = pending.next.as_ref()?;
        let a = old.active.as_ref()?;
        let b = shown.active.as_ref()?;
        (a.face.field == b.face.field && a.published == b.published).then_some((*range)?)
    });
    let notify = pending.next.replace((shown, range)).is_none();
    drop(pending);
    if notify {
        #[cfg(feature = "authored-tests")]
        {
            display.view.installs += 1;
        }
        unsafe { PostMessageW(Some(HWND(handle as _)), INSTALL, WPARAM(0), LPARAM(0)) }
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A field the person has edited. A password has no parked document.
struct Kept {
    draft: Draft,
    parked: Option<Parked>,
    /// Where a field of several lines was scrolled to when it was left.
    top: Option<Top>,
}

struct Open {
    control: Control,
    active: RefCell<Active>,
    /// The engine's newest answer, until no text service is writing.
    held: Cell<bool>,
    range: Cell<Option<([u32; 2], bool)>>,
    /// The scroll position that the painter was last given.
    top: Cell<Option<Top>>,
    /// Whether the next report brings the caret into view on the page.
    follow: Cell<bool>,
}

#[derive(Default)]
pub(super) struct Editor {
    /// The fonts that the app packs.
    fonts: Option<Arc<Fonts>>,
    open: RefCell<Option<Rc<Open>>>,
    kept: RefCell<HashMap<Field, Kept>>,
    /// The window has the focus only while the editor changes.
    moving: Cell<bool>,
    busy: Cell<bool>,
    /// The last press on the page, in case it gives a field the focus.
    click: Cell<Option<(i32, i32)>>,
    /// The focused field and its selection when the Edit menu opened.
    #[cfg(feature = "tray")]
    target: Cell<Option<(HWND, EditTarget)>>,
}

struct Window<'a> {
    port: &'a Port,
    editor: &'a Editor,
}

/// Whether one control can show both faces.
fn alike(a: &Face, b: &Face) -> bool {
    let shape = |f: &Face| (f.field, f.read_only, f.secure, f.multiline, f.submit);
    shape(a) == shape(b)
}

/// Whether the control also says the same about them. It is made with these.
fn worded(a: &Face, b: &Face) -> bool {
    let words = |f: &Face| (f.keyboard, f.spellcheck, f.placeholder.clone());
    words(a) == words(b) && a.label == b.label
}

fn typeface(line: &Line, active: &Active, fonts: &Option<Arc<Fonts>>) -> Result<Typeface> {
    let style = &active.style;
    let face = labels::Face {
        size: style.size,
        weight: style.weight,
        italic: style.italic,
        family: style.family,
        spacing: style.spacing,
        tabular: style.tabular,
        decoration: 0,
    };
    let list = fonts
        .as_ref()
        .map(|fonts| fonts.list(face.family, face.weight, face.italic, face.size))
        .transpose()?;
    let (height, baseline) =
        labels::line_box(line.factory(), &face, style.line_height, list.as_ref())?;
    Ok(Typeface {
        family: face.family(),
        list,
        size: face.size,
        weight: face.weight.into(),
        italic: face.italic,
        spacing: face.spacing,
        tabular: face.tabular,
        height,
        baseline,
        rtl: style.rtl,
        wrap: style.wrap,
    })
}

impl Editor {
    pub fn new(fonts: Option<Arc<Fonts>>) -> Self {
        Self {
            fonts,
            ..Self::default()
        }
    }

    /// Hold the editor through its own callback, which can end in its removal.
    fn current(&self) -> Option<Rc<Open>> {
        self.open.borrow().clone()
    }

    #[cfg(feature = "semantics")]
    pub fn window(&self) -> Option<super::tree::Editor> {
        let open = self.current()?;
        Some(super::tree::Editor {
            window: open.control.hwnd,
            node: open.control.id.node,
            text: open.control.automation().ok(),
        })
    }

    pub unsafe fn message(
        &self,
        port: &Port,
        hwnd: super::HWND,
        msg: u32,
        w: usize,
        l: isize,
    ) -> Option<Result<isize>> {
        let open = self.current();
        if hwnd == port.hwnd {
            return match msg {
                INSTALL => Some(self.install(port).map(|_| 0)),
                WM_SETFOCUS if !self.moving.get() => {
                    let _ = SetFocus(Some(open?.control.hwnd));
                    Some(Ok(0))
                }
                WM_LBUTTONDOWN => {
                    let at = (l as i16 as i32, (l >> 16) as i16 as i32);
                    if let Some(open) = open.filter(|o| o.active.borrow().takes(at)) {
                        // The field already has the focus. Only its caret moves.
                        open.press(at);
                        return Some(Ok(0));
                    }
                    self.click.set(Some(at));
                    None
                }
                _ => None,
            };
        }
        let open = open.filter(|o| o.control.hwnd.0 == hwnd)?;
        // As over a scroll view, the page takes a turn that this text cannot.
        let up = (w >> 16) as i16 > 0;
        if msg == WM_MOUSEWHEEL && open.control.multiline && !open.control.store().scrolls(up) {
            return Some(Ok(DefWindowProcW(
                open.control.hwnd,
                msg,
                WPARAM(w),
                LPARAM(l),
            )
            .0));
        }
        let window = Window { port, editor: self };
        let outer = !self.busy.replace(true);
        let result = open.control.handle(&window, msg, WPARAM(w), LPARAM(l));
        if outer {
            self.busy.set(false);
        }
        Some(result.and_then(|v| {
            // A menu over the field can outlast it. Settle the field there now.
            if let Some(open) = self.current().filter(|_| outer) {
                self.finish_edit(port, &open)?;
            }
            Ok(v.0)
        }))
    }

    pub unsafe fn key(&self, port: &Port, msg: &super::MSG) -> Result<bool> {
        let Some(open) = self.current().filter(|o| o.control.hwnd.0 == msg.hwnd) else {
            return Ok(false);
        };
        let down = matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN);
        if down {
            self.click.take();
        }
        let window = Window { port, editor: self };
        let control = &open.control;
        let composing = control.store().is_composing();
        let key = MSG {
            hwnd: control.hwnd,
            message: msg.message,
            wParam: WPARAM(msg.wParam),
            lParam: LPARAM(msg.lParam),
            ..Default::default()
        };
        // A text area with nothing to submit leaves Ctrl+Enter to the page.
        let held = modifiers();
        let enter = msg.wParam == usize::from(VK_RETURN.0) && held.control && !held.alt;
        let chord = down && enter && !composing && {
            let face = &open.active.borrow().face;
            face.multiline && !face.submit
        };
        let at = control.store().caret_offset();
        if !chord && control.key(&window, &key)? {
            // An arrow can leave the part of a tall field that the page shows.
            if control.store().caret_offset() != at {
                open.follow.set(true);
            }
            self.finish_edit(port, &open)?;
            return Ok(true);
        }
        if !down || composing {
            return Ok(false);
        }
        let Some(name) = keys::name(msg.message, msg.wParam as u16, held) else {
            return Ok(false);
        };
        // A character arrives as WM_CHAR once the keyboard layout has made it.
        if name.len() == 1 && !held.control && !held.meta {
            return Ok(false);
        }
        control.finish_input(&window)?;
        let repeat = msg.lParam & (1 << 30) != 0;
        #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
        let mut message = port.targets.field_key(control.id, name, held, repeat);
        // A shortcut presses its button, which can save a file or copy text.
        #[cfg(feature = "copy-text")]
        if !repeat {
            message.press = Some(port.targets.copies.lock().unwrap().interval());
        }
        port.post_field(message)?;
        Ok(true)
    }

    /// The Edit menu's commands, and whether the focused field accepts each one now.
    #[cfg(feature = "tray")]
    pub unsafe fn edits(&self, port: &Port) -> Vec<(usize, String, bool)> {
        self.target.take();
        let window = Window { port, editor: self };
        let open = self.current().filter(|open| {
            let ready = open.control.prepare_command(&window);
            ready.unwrap_or(false)
        });
        if let Some(control) = open.as_ref().map(|open| &open.control) {
            let target = control.store().edit_target();
            self.target.set(target.map(|t| (control.hwnd, t)));
        }
        let store = open.as_ref().map(|open| open.control.store());
        let private = open.as_ref().is_some_and(|o| o.control.is_private());
        let store = store.as_ref().map(|s| s.get());
        let items = Control::edit_items(store, private, || window.can_paste());
        // Delete has no key of its own here. The field's menu shows it.
        let items = items.into_iter().filter(|item| item.0 != WM_CLEAR);
        items
            .map(|(id, text, _, on)| (id as usize, text.to_string().unwrap_or_default(), on))
            .collect()
    }

    /// Run a command of the Edit menu, if the field is still as the menu showed it.
    #[cfg(feature = "tray")]
    pub unsafe fn edit(&self, port: &Port, id: u32) -> Result<()> {
        let (Some(open), Some((hwnd, target))) = (self.current(), self.target.take()) else {
            return Ok(());
        };
        let (window, control) = (Window { port, editor: self }, &open.control);
        let same = || control.hwnd == hwnd && control.store().edit_target() == Some(target);
        control.menu_with(&window, LPARAM(-1), |_, _| if same() { id } else { 0 })?;
        self.finish_edit(port, &open)
    }

    /// The window has already stopped handling messages.
    pub unsafe fn destroy(&self) {
        if let Some(open) = self.open.take() {
            SetWindowLongPtrW(open.control.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(open.control.hwnd);
        }
    }

    unsafe fn install(&self, port: &Port) -> Result<()> {
        let next = port.targets.forms.lock().unwrap().next.take();
        let Some((
            Shown {
                mounted,
                mut active,
            },
            range,
        )) = next
        else {
            return Ok(());
        };
        let parent = HWND(port.hwnd);
        let focus = GetFocus();
        let mut current = self.current();
        let ours = focus == parent || current.as_ref().is_some_and(|o| o.control.hwnd == focus);
        let same = match (&current, &mut active) {
            (Some(open), Some(next)) => {
                let shown = open.active.borrow();
                let reworded = !worded(&shown.face, &next.face);
                // Another control would end the composition. The frame that
                // follows it still finds the old words here.
                let composing = open.control.store().is_composing();
                if reworded && composing {
                    let old = shown.face.clone();
                    next.face.keyboard = old.keyboard;
                    next.face.spellcheck = old.spellcheck;
                    next.face.placeholder = old.placeholder;
                    next.face.label = old.label;
                }
                alike(&shown.face, &next.face) && (composing || !reworded)
            }
            _ => false,
        };
        // New words need another editor, and the person keeps their place in it.
        let mut renewed = false;
        if !same {
            if let Some(open) = current.take() {
                renewed = active
                    .as_ref()
                    .is_some_and(|a| a.face.field == open.control.id);
                self.close(port, &open)?;
            }
        }
        self.kept
            .borrow_mut()
            .retain(|field, _| mounted.contains(field));
        let Some(active) = active else {
            return Ok(());
        };
        let opened = current.is_none();
        let open = match current {
            Some(open) => open,
            None => self.open(port, active.clone())?,
        };
        // The page is laid out for the person's text size, so the editor draws at it.
        #[cfg(feature = "appearance")]
        open.control
            .store()
            .set_text_scale(port.targets.look.text_scale())?;
        open.place(&active, same, &self.fonts)?;
        open.control.set_limit(active.face.max_length);
        open.control
            .store()
            .set_writing_suggestions(active.writing_suggestions)?;
        if open.range.get().is_some() && open.active.borrow().published != active.published {
            open.range.take();
        }
        open.held.set(true);
        open.active.replace(active);
        if !self.busy.get() {
            self.settle(port, &open)?;
        }
        if opened && open.active.borrow().face.multiline {
            let store = open.control.store();
            match open.top.get() {
                Some(top) => store.scroll_to(top)?,
                // Typing goes on after a write that also changed the words.
                None if renewed => (),
                // The caret of a text that is new here starts where the reader does.
                None => {
                    store.select_span(0..0)?;
                    store.scroll_to(Top::default())?;
                }
            }
        }
        if ours && GetFocus() != open.control.hwnd {
            let _ = SetFocus(Some(open.control.hwnd));
        }
        let click = self.click.get();
        if let Some(at) = click.filter(|&at| open.active.borrow().takes(at)) {
            self.click.take();
            open.press(at);
        }
        if range.is_some() && !open.control.store().is_composing() {
            open.range.set(range);
        }
        // An app write is painted by now, and no message to the editor has to follow.
        if !self.busy.get() {
            self.report(port, &open)?;
        }
        Ok(())
    }

    unsafe fn open(&self, port: &Port, active: Active) -> Result<Rc<Open>> {
        port.children.register()?;
        let face = Face {
            initial: "".into(),
            ..active.face.clone()
        };
        let control = Control::new(HWND(port.hwnd), &face, 0, Line::interactive)?;
        control.line.keep_hint_color();
        control
            .store()
            .set_typeface(Some(typeface(&control.line, &active, &self.fonts)?))?;
        let hwnd = control.hwnd;
        let open = Rc::new(Open {
            control,
            active: RefCell::new(active),
            held: Cell::default(),
            range: Cell::default(),
            top: Cell::default(),
            follow: Cell::default(),
        });
        let field = face.field;
        let (text, parked, top) = {
            let mut kept = self.kept.borrow_mut();
            let kept = kept.entry(field).or_insert_with(|| Kept {
                draft: Draft::new(field, &open.active.borrow().published),
                parked: None,
                top: None,
            });
            // Text that the app wrote since is shown from its start.
            let written = kept.draft.serial() != open.active.borrow().published.serial;
            let top = kept.top.filter(|_| !written);
            (kept.draft.text(), kept.parked.take(), top)
        };
        if face.secure {
            let end = text.encode_utf16().count();
            open.control.rewrite(&text, end)?;
        } else {
            let parked = match parked {
                Some(parked) => parked,
                None => Parked::new(field, &text).map_err(|_| E_INVALIDARG)?,
            };
            open.control.store().resume(parked);
        }
        open.control.set_limit(face.max_length);
        open.top.set(top);
        self.open.replace(Some(open.clone()));
        SetLastError(WIN32_ERROR(0));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, port as *const Port as isize);
        if GetLastError().is_err() {
            return Err(Error::from_thread());
        }
        Ok(open)
    }

    /// Finish the text service while the editor still receives messages.
    unsafe fn close(&self, port: &Port, open: &Open) -> Result<()> {
        let control = &open.control;
        if GetFocus() == control.hwnd {
            self.moving.set(true);
            let _ = SetFocus(Some(HWND(port.hwnd)));
            self.moving.set(false);
        }
        control.finish_input(&Window { port, editor: self })?;
        self.open.take();
        if !open.active.borrow().face.secure {
            let parked = control.store().park()?;
            if let Some(kept) = self.kept.borrow_mut().get_mut(&control.id) {
                kept.parked = Some(parked);
                kept.top = Some(open.top.get().unwrap_or_default());
            }
        }
        SetWindowLongPtrW(control.hwnd, GWLP_USERDATA, 0);
        DestroyWindow(control.hwnd)
    }

    /// Give the editor the engine's answer. A composition holds it back.
    unsafe fn settle(&self, port: &Port, open: &Open) -> Result<()> {
        // The field can have lost its editor while a menu was open over it.
        let live = self.current().is_some_and(|now| std::ptr::eq(&*now, open));
        if !live || open.control.store().is_composing() {
            open.range.take();
            return Ok(());
        }
        if !open.held.get() {
            return Ok(());
        }
        let window = Window { port, editor: self };
        open.control.finish_input(&window)?;
        if !open.control.writable() {
            return Ok(());
        }
        if !open.held.take() {
            return Ok(());
        }
        let limit = open.active.borrow().face.max_length;
        let written = match self.kept.borrow_mut().get_mut(&open.control.id) {
            Some(kept) => {
                let typed = kept.draft.waits();
                let limit = limit.map_or(usize::MAX, |n| n as usize);
                kept.draft
                    .receive(&open.active.borrow().published, limit)
                    .map(|w| (w, typed))
            }
            None => None,
        };
        if let Some((written, typed)) = written {
            open.control.rewrite(&written.text, written.caret)?;
            // The engine shows a written text from its start.
            open.top.take();
            // The report that followed the edit has the old serial. The page stays
            // where it is when the app writes on its own.
            if typed {
                open.follow.set(true);
            }
            open.control.set_limit(limit);
            if let Some(sent) = written.sent {
                port.post_field(port.targets.draft(sent))?;
            }
            if written.submit {
                window.submit(open.control.id, 0, 0)?;
            }
        }
        Ok(())
    }

    /// Apply the app's answer before reporting the painted caret and scroll position.
    unsafe fn finish_edit(&self, port: &Port, open: &Open) -> Result<()> {
        self.settle(port, open)?;
        self.report(port, open)
    }

    /// Tell the painter where a field of several lines is scrolled to.
    unsafe fn report(&self, port: &Port, open: &Open) -> Result<()> {
        // A menu can pump INSTALL while the editor is busy. Wait for
        // its draft to settle before consuming the matching command.
        if !open.held.get() {
            if let Some((offsets, backward)) = open.range.get() {
                let current = self
                    .kept
                    .borrow()
                    .get(&open.control.id)
                    .is_some_and(|kept| {
                        !kept.draft.waits()
                            && kept.draft.serial() == open.active.borrow().published.serial
                    });
                if !current {
                    open.range.take();
                } else if GetFocus() == open.control.hwnd {
                    open.range.take();
                    open.control.select_range(offsets, backward)?;
                    open.follow.set(true);
                }
            }
        }
        if !open.control.multiline {
            return Ok(());
        }
        let store = open.control.store();
        let Some(top) = store.top()? else {
            return Ok(());
        };
        let caret = if open.follow.replace(false) {
            store.field_caret()?
        } else {
            None
        };
        if caret.is_none() && top == open.top.get().unwrap_or_default() {
            return Ok(());
        }
        let field = open.control.id;
        if let Some(kept) = self.kept.borrow().get(&field) {
            open.top.set(Some(top));
            let serial = kept.draft.serial();
            port.post_field(port.targets.field_scroll(field, serial, top, caret))?;
        }
        Ok(())
    }
}

/// Show only `clip` of the window at `area`, without what the page draws over it.
pub(super) unsafe fn cut(hwnd: HWND, area: Rect, clip: Rect, covers: &[Rect]) -> Result<()> {
    let part = |r: Rect| {
        let (x, y) = (r.x - area.x, r.y - area.y);
        CreateRectRgn(x, y, x + r.w, y + r.h)
    };
    let region = part(clip);
    for &cover in covers {
        let cover = part(cover);
        CombineRgn(Some(region), Some(region), Some(cover), RGN_DIFF);
        let _ = DeleteObject(cover.into());
    }
    // The window owns the region from here.
    if SetWindowRgn(hwnd, Some(region), true) == 0 {
        let _ = DeleteObject(region.into());
        return Err(E_FAIL.into());
    }
    Ok(())
}

impl Active {
    /// Whether a press here belongs to this field.
    fn takes(&self, (x, y): (i32, i32)) -> bool {
        self.outer.contains(x, y) && !self.covers.iter().any(|r| r.contains(x, y))
    }
}

impl Open {
    /// Repeat a press that landed beside the text, so that a drag selects too.
    unsafe fn press(&self, (x, y): (i32, i32)) {
        let area = self.control.area.get();
        let (x, y) = (x - area.left, y - area.top);
        let at = LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize);
        const MK_SHIFT: usize = 4;
        let held = usize::from(GetKeyState(VK_SHIFT.0.into()) < 0) * MK_SHIFT;
        let hwnd = self.control.hwnd;
        SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(held)), Some(at));
        if GetKeyState(VK_LBUTTON.0.into()) >= 0 {
            SendMessageW(hwnd, WM_LBUTTONUP, Some(WPARAM(held)), Some(at));
        }
    }

    unsafe fn place(&self, next: &Active, placed: bool, fonts: &Option<Arc<Fonts>>) -> Result<()> {
        let control = &self.control;
        let hwnd = control.hwnd;
        let now = self.active.borrow();
        let area = next.face.area;
        let colors = next.face.contrast();
        let recolor = control.line.contrast() != colors;
        control.line.set_contrast(colors);
        if now.style != next.style {
            control
                .store()
                .set_typeface(Some(typeface(&control.line, next, fonts)?))?;
        }
        if !placed || (now.face.area, now.clip, &now.covers) != (area, next.clip, &next.covers) {
            cut(hwnd, area, next.clip, &next.covers)?;
        }
        let bounds = RECT {
            left: area.x,
            top: area.y,
            right: area.x + area.w,
            bottom: area.y + area.h,
        };
        if control.area.replace(bounds) != bounds || !placed {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(hwnd, None, area.x, area.y, area.w, area.h, flags)?;
        }
        if recolor {
            control.invalidate(WM_SIZE)?;
        }
        Ok(())
    }
}

impl FieldHost for Window<'_> {
    fn closing(&self) -> bool {
        self.port.closing()
    }

    fn composition_start(&self, field: Field) -> Result<()> {
        let serial = self
            .editor
            .kept
            .borrow()
            .get(&field)
            .ok_or(E_UNEXPECTED)?
            .draft
            .serial();
        self.port
            .post_field(self.port.targets.composition_start(field, serial))
    }

    fn edit(&self, edit: Edit) -> Result<()> {
        let composing = edit.composing;
        let sent = {
            let mut kept = self.editor.kept.borrow_mut();
            let kept = kept.get_mut(&edit.field).ok_or(E_UNEXPECTED)?;
            kept.draft.record(edit)
        };
        if let Some(open) = self.editor.current() {
            open.follow.set(true);
        }
        self.port
            .post_field(self.port.targets.field_input(sent, composing))
    }

    fn submit(&self, field: Field, displayed: u64, _: u64) -> Result<()> {
        let revision = match self.editor.kept.borrow_mut().get_mut(&field) {
            Some(kept) => kept.draft.submit(),
            None => return Ok(()),
        };
        #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
        let mut message: Message = self.port.targets.submit(field, displayed, revision);
        // Enter sends a form as a press on its button does.
        #[cfg(feature = "copy-text")]
        {
            message.press = Some(self.port.targets.copies.lock().unwrap().interval());
        }
        self.port.post_field(message)
    }

    unsafe fn focused(&self, _: HWND) -> Result<()> {
        // The page gave this field the focus before the editor existed.
        Ok(())
    }

    unsafe fn reveal_area(&self, _: RECT, _: Option<bool>) -> Result<()> {
        // The page scrolls to a field that is edited out of view.
        Ok(())
    }

    unsafe fn traverse(&self, _: HWND, shift: bool) -> Result<()> {
        let Some(open) = self.editor.current() else {
            return Ok(());
        };
        let held = crate::Held {
            shift,
            ..Default::default()
        };
        let key = self
            .port
            .targets
            .field_key(open.control.id, "Tab", held, false);
        self.port.post_field(key)
    }

    unsafe fn install(&self) -> Result<()> {
        self.editor.install(self.port)
    }
}

#[cfg(all(test, feature = "authored-tests"))]
mod tests {
    struct Page;

    impl crate::Calls for Page {
        fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
            ().call(source, args, answer);
        }
    }

    impl crate::Sources for Page {
        const NAMES: &'static [&'static str] = &[];
        const FORMS: bool = true;
    }

    /// The page keeps its version, so the driver could copy an editor that is about to leave.
    #[test]
    fn a_change_of_focus_counts_the_message_that_moves_the_editor() {
        let source = r#"component App:
  state words = ""
  view:
    input value=words width=100 height=30 aria-label="Words"
"#;
        let plan = contract::compile(source).unwrap();
        let mut display = crate::Display::with_calls(plan, Page, (300, 200), 96, || {}).unwrap();
        let mut counts = |input| {
            let message = display.targets().capture(input);
            display.deliver(message, |frame, _| Ok(frame)).unwrap();
            // Without a window, Windows posts the message to this thread.
            super::publish(0, &mut display).unwrap();
            // The window takes what it was told to show.
            display.view.targets.forms.lock().unwrap().next.take();
            let version = &display.view.targets.version;
            let version = version.load(std::sync::atomic::Ordering::Acquire);
            (version, display.view.installs)
        };
        let (version, installs) = counts(crate::Input::Expose);
        let tab = || crate::Input::Stroke("Tab", Default::default(), false);
        assert_eq!(counts(tab()), (version, installs + 1));
        assert_eq!(counts(crate::Input::Tick), (version, installs + 1));
    }
}
