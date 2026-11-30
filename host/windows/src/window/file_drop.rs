//! OLE drags from other apps over the window: Explorer's files in one drop
//! (LLP 1069.010), plain text, links and virtual files (LLP 1094.001 D3),
//! and the window's own drags out (`drag_out`, LLP 1094.000 D20).
#![allow(unsafe_code)]

mod drag_out;

pub(super) use drag_out::{buttons_down, drag_slop};

use super::{App, DataSource};
use crate::accessibility::Event;
use exact_painted::{
    drag_formats::{parse_file_group_descriptor, safe_virtual_filename},
    Dropped,
};
use exact_runner::KeyModifiers;
use std::{
    cell::{Cell, OnceCell, RefCell},
    ffi::OsString,
    fs::File,
    io::Write,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};
use windows::{
    core::{implement, Ref, Result},
    Win32::{
        Foundation::{E_POINTER, HWND, POINT, POINTL, S_FALSE, S_OK},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::{
                CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC,
                STGMEDIUM, TYMED_HGLOBAL, TYMED_ISTREAM,
            },
            DataExchange::RegisterClipboardFormatW,
            Diagnostics::Debug::ReadProcessMemory,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{
                IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
                ReleaseStgMedium, RevokeDragDrop, CF_HDROP, CF_UNICODETEXT, DROPEFFECT,
                DROPEFFECT_COPY, DROPEFFECT_NONE, DROPEFFECT_SCROLL, MK_ALT,
            },
            SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS},
            Threading::GetCurrentProcess,
        },
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, VK_LWIN, VK_RWIN},
            Shell::{CLSID_DragDropHelper, DragQueryFileW, IDropTargetHelper, HDROP},
        },
    },
};
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::WindowId,
};

/// What OLE tells the window of a drag: where it is, with the modifiers
/// held and whether its source allows a copy, which the presenter keeps for
/// `dragover`'s answer (LLP 1094.000 D18); its leave; its drop.
enum Drag {
    Over(POINTL, MODIFIERKEYS_FLAGS, bool),
    Leave,
    Drop(POINTL, MODIFIERKEYS_FLAGS, Dropped),
}

/// The window's answer to a drag: whether a node there takes it, and
/// whether a scroller under it scrolls (LLP 1094.000 D15).
#[derive(Clone, Copy, Default)]
struct Answer {
    takes: bool,
    scrolls: bool,
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    /// Whether the drag carries files, text or a link.
    carries: Cell<bool>,
    /// Shell drag-image helper created lazily once OLE is initialized.
    helper: OnceCell<Option<IDropTargetHelper>>,
    dispatch: Box<dyn Fn(Drag) -> Answer>,
}

impl Target {
    fn helper(&self) -> Option<&IDropTargetHelper> {
        self.helper
            .get_or_init(|| unsafe {
                CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok()
            })
            .as_ref()
    }

    fn over(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<DROPEFFECT> {
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let answer = if self.carries.get() {
            (self.dispatch)(Drag::Over(
                *pt,
                keys,
                *effect & DROPEFFECT_COPY != DROPEFFECT_NONE,
            ))
        } else {
            Answer::default()
        };
        // OLE's mark for a target that scrolls under the drag, beside its effect
        let scroll = if answer.scrolls {
            DROPEFFECT_SCROLL
        } else {
            DROPEFFECT_NONE
        };
        *effect = if answer.takes {
            *effect & DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        } | scroll;
        Ok(*effect)
    }
}

/// The shell's URL format (`CFSTR_INETURLW`), which a browser's link drag
/// offers: registered by name, as every app that reads it does.
fn url_format() -> u16 {
    unsafe { RegisterClipboardFormatW(windows::core::w!("UniformResourceLocatorW")) as u16 }
}

fn url_ansi_format() -> u16 {
    unsafe { RegisterClipboardFormatW(windows::core::w!("UniformResourceLocator")) as u16 }
}

fn file_descriptor_w_format() -> u16 {
    unsafe { RegisterClipboardFormatW(windows::core::w!("FileGroupDescriptorW")) as u16 }
}

fn file_contents_format() -> u16 {
    unsafe { RegisterClipboardFormatW(windows::core::w!("FileContents")) as u16 }
}

fn ignore_file_contents_format() -> u16 {
    unsafe { RegisterClipboardFormatW(windows::core::w!("chromium/x-ignore-file-contents")) as u16 }
}

/// Maximum bytes copied per virtual file dropped through `FileContents`.
const MAX_VIRTUAL_FILE_BYTES: u64 = 256 * 1024 * 1024;

fn format(format: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

/// Copy global memory bytes into a fresh `Vec<u8>` via `ReadProcessMemory`.
fn hglobal_bytes(data: &IDataObject, kind: u16) -> Option<Vec<u8>> {
    let medium = Medium(unsafe { data.GetData(&format(kind)) }.ok()?);
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return None;
    }
    let global = unsafe { medium.0.u.hGlobal };
    let total = unsafe { GlobalSize(global) };
    if total == 0 || total as u64 > MAX_VIRTUAL_FILE_BYTES {
        return None;
    }
    let start = unsafe { GlobalLock(global) }.cast::<u8>();
    if start.is_null() {
        return None;
    }
    let mut out = Vec::new();
    let ok = out.try_reserve_exact(total).is_ok() && {
        let mut chunk = [0u8; 4096];
        let mut done = 0usize;
        loop {
            let want = (total - done).min(chunk.len());
            if want == 0 {
                break true;
            }
            let mut read = 0usize;
            let copied = unsafe {
                ReadProcessMemory(
                    GetCurrentProcess(),
                    start.add(done).cast(),
                    chunk.as_mut_ptr().cast(),
                    want,
                    Some(&mut read),
                )
            }
            .is_ok();
            if !copied || read == 0 {
                break false;
            }
            out.extend_from_slice(&chunk[..read]);
            done += read;
        }
    };
    let _ = unsafe { GlobalUnlock(global) };
    ok.then_some(out)
}

/// Read an ANSI/UTF-8 NUL-terminated global string (fallback for `UniformResourceLocator`).
fn ansi(data: &IDataObject, kind: u16) -> Option<String> {
    let bytes = hglobal_bytes(data, kind)?;
    let end = bytes.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
}

/// A fresh folder for a virtual drop's files, sweeping drop folders older than a day.
fn dropped_folder() -> std::io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = std::env::temp_dir().join("exact-dropped");
    if let Ok(old) = std::fs::read_dir(&base) {
        let stale = SystemTime::now() - Duration::from_secs(24 * 60 * 60);
        for entry in old.flatten() {
            let modified = entry.metadata().and_then(|m| m.modified());
            if modified.is_ok_and(|m| m < stale) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    let at = base.join(format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&at)?;
    Ok(at)
}

/// Receive virtual files offered via `FileGroupDescriptorW` + `FileContents`
/// (such as web images dragged from Edge/Chrome, ZIP entries from Explorer, or
/// an Exact drag before `CF_HDROP` finishes copying) into a per-drop temp folder.
fn virtual_paths(data: &IDataObject, has_url: bool) -> Vec<PathBuf> {
    if unsafe { data.QueryGetData(&format(ignore_file_contents_format())) }.is_ok() {
        return Vec::new();
    }
    let Some(raw) = hglobal_bytes(data, file_descriptor_w_format()) else {
        return Vec::new();
    };
    let entries = parse_file_group_descriptor(&raw);
    if entries.is_empty() {
        return Vec::new();
    }
    let Ok(root) = dropped_folder() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let contents_cf = file_contents_format();
    for (i, entry) in entries.iter().enumerate() {
        if entry.is_directory {
            continue;
        }
        // Skip browser `.url` shortcuts when a link URL is already carried.
        if has_url
            && entry
                .name
                .rsplit('.')
                .next()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("url"))
        {
            continue;
        }
        let req = FORMATETC {
            cfFormat: contents_cf,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: i as i32,
            tymed: (TYMED_ISTREAM.0 | TYMED_HGLOBAL.0) as u32,
            ..Default::default()
        };
        let Ok(medium) = unsafe { data.GetData(&req) }.map(Medium) else {
            continue;
        };
        let slot = root.join(i.to_string());
        if std::fs::create_dir_all(&slot).is_err() {
            continue;
        }
        let dest = slot.join(safe_virtual_filename(&entry.name));
        let Ok(mut file) = File::create_new(&dest) else {
            continue;
        };
        let ok = if medium.0.tymed == TYMED_ISTREAM.0 as u32 {
            let stream = unsafe { (*medium.0.u.pstm).as_ref() };
            stream.is_some_and(|s| {
                let mut buf = [0u8; 64 * 1024];
                let mut total = 0u64;
                loop {
                    let mut read = 0u32;
                    let hr = unsafe {
                        s.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut read))
                    };
                    if hr != S_OK && hr != S_FALSE {
                        return false;
                    }
                    if read == 0 {
                        return true;
                    }
                    total = total.saturating_add(u64::from(read));
                    if total > MAX_VIRTUAL_FILE_BYTES
                        || file.write_all(&buf[..read as usize]).is_err()
                    {
                        return false;
                    }
                    if hr == S_FALSE && (read as usize) < buf.len() {
                        return true;
                    }
                }
            })
        } else if medium.0.tymed == TYMED_HGLOBAL.0 as u32 {
            let global = unsafe { medium.0.u.hGlobal };
            let total = unsafe { GlobalSize(global) };
            let declared = entry.size.map_or(total, |s| (s as usize).min(total));
            if declared as u64 <= MAX_VIRTUAL_FILE_BYTES {
                let ptr = unsafe { GlobalLock(global) }.cast::<u8>();
                let written = if ptr.is_null() {
                    false
                } else {
                    let slice = unsafe { std::slice::from_raw_parts(ptr, declared) };
                    file.write_all(slice).is_ok()
                };
                if !ptr.is_null() {
                    let _ = unsafe { GlobalUnlock(global) };
                }
                written
            } else {
                false
            }
        } else {
            false
        };
        drop(file);
        if ok {
            out.push(dest);
        } else {
            let _ = std::fs::remove_file(&dest);
        }
    }
    out
}

/// IDataObject gives the caller one medium to release, including when its format is unexpected.
struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

fn paths(data: &IDataObject) -> Result<Vec<PathBuf>> {
    let medium = Medium(unsafe { data.GetData(&format(CF_HDROP.0))? });
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return Ok(Vec::new());
    }
    let hdrop = HDROP(unsafe { medium.0.u.hGlobal.0 });
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
    let mut paths = Vec::new();
    for i in 0..count {
        let size = unsafe { DragQueryFileW(hdrop, i, None) } as usize;
        let mut wide = vec![0u16; size + 1];
        let copied = unsafe { DragQueryFileW(hdrop, i, Some(&mut wide)) } as usize;
        if copied > 0 && copied == size {
            paths.push(PathBuf::from(OsString::from_wide(&wide[..copied])));
        }
    }
    Ok(paths)
}

/// The text a format's global memory holds as UTF-16, up to the NUL that
/// ends it; none when the drag does not offer the format, the text has no end
/// within the memory, or it cannot be held. The system copies the locked
/// bytes into a buffer of ours (`ReadProcessMemory`), a chunk at a time until
/// the NUL, and only the units it reports transferred are decoded.
fn wide(data: &IDataObject, kind: u16) -> Option<String> {
    let medium = Medium(unsafe { data.GetData(&format(kind)) }.ok()?);
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return None;
    }
    let global = unsafe { medium.0.u.hGlobal };
    let units = unsafe { GlobalSize(global) } / 2;
    let start = unsafe { GlobalLock(global) }.cast::<u16>();
    if start.is_null() {
        return None;
    }
    let (mut text, mut chunk, mut done) = (Vec::new(), [0u16; 1024], 0);
    let ended = loop {
        let want = (units - done).min(chunk.len());
        let mut read = 0;
        let copied = want > 0
            && unsafe {
                ReadProcessMemory(
                    GetCurrentProcess(),
                    start.add(done).cast::<std::ffi::c_void>(),
                    chunk.as_mut_ptr().cast::<std::ffi::c_void>(),
                    want * 2,
                    Some(&mut read),
                )
            }
            .is_ok();
        let got = &chunk[..if copied { read / 2 } else { 0 }];
        let end = got.iter().position(|&unit| unit == 0);
        let kept = &got[..end.unwrap_or(got.len())];
        if got.is_empty() || text.try_reserve(kept.len()).is_err() {
            break false;
        }
        text.extend_from_slice(kept);
        if end.is_some() {
            break true;
        }
        done += got.len();
    };
    let _ = unsafe { GlobalUnlock(global) };
    // Decoded into room reserved first, a UTF-16 unit being at most three UTF-8 bytes, so a long text that cannot be
    // held is none rather than an abort
    let mut out = String::new();
    if !ended || out.try_reserve(text.len().checked_mul(3)?).is_err() {
        return None;
    }
    out.extend(char::decode_utf16(text).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
    Some(out)
}

/// What the drag drops: Explorer's or virtual files, the plain text, and the
/// link unless it names a file (LLP 1094.001 D1, D3).
fn dropped(data: &IDataObject) -> Dropped {
    let url = wide(data, url_format())
        .or_else(|| ansi(data, url_ansi_format()))
        .filter(|url| {
            !url.get(..5)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
        });
    let mut files = paths(data).unwrap_or_default();
    if files.is_empty() {
        files = virtual_paths(data, url.is_some());
    }
    Dropped {
        paths: files,
        text: wide(data, CF_UNICODETEXT.0).unwrap_or_default(),
        url: url.unwrap_or_default(),
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.carries.set(data.as_ref().is_some_and(|data| {
            let direct = [
                CF_HDROP.0,
                CF_UNICODETEXT.0,
                url_format(),
                url_ansi_format(),
            ]
            .into_iter()
            .any(|kind| unsafe { data.QueryGetData(&format(kind)).is_ok() });
            direct
                || unsafe {
                    data.QueryGetData(&format(file_descriptor_w_format()))
                        .is_ok()
                        && data
                            .QueryGetData(&format(ignore_file_contents_format()))
                            .is_err()
                }
        }));
        let chosen = self.over(keys, pt, effect)?;
        if let (Some(helper), Some(data)) = (self.helper(), data.as_ref()) {
            let point = POINT { x: pt.x, y: pt.y };
            let _ = unsafe { helper.DragEnter(self.hwnd, data, &point, chosen) };
        }
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let chosen = self.over(keys, pt, effect)?;
        if let Some(helper) = self.helper() {
            let point = POINT { x: pt.x, y: pt.y };
            let _ = unsafe { helper.DragOver(&point, chosen) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.carries.set(false);
        if let Some(helper) = self.helper() {
            let _ = unsafe { helper.DragLeave() };
        }
        (self.dispatch)(Drag::Leave);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let allowed = *effect & DROPEFFECT_COPY;
        *effect = DROPEFFECT_NONE;
        let offered = self.carries.replace(false);
        let mut accepted = false;
        if offered && allowed != DROPEFFECT_NONE {
            if let Some(dropped) = data
                .as_ref()
                .map(dropped)
                .filter(|dropped| *dropped != Dropped::default())
            {
                if (self.dispatch)(Drag::Drop(*pt, keys, dropped)).takes {
                    *effect = allowed;
                    accepted = true;
                }
            }
        }
        if let (Some(helper), Some(data)) = (self.helper(), data.as_ref()) {
            let point = POINT { x: pt.x, y: pt.y };
            let _ = unsafe { helper.Drop(data, &point, *effect) };
        }
        if !accepted {
            (self.dispatch)(Drag::Leave);
        }
        Ok(())
    }
}

struct Registration(HWND);
impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.0);
            OleUninitialize();
        }
    }
}

/// Winit and OLE both call the same STA. During a nested modal callback the window is busy.
pub(super) struct Window<D: DataSource> {
    app: Rc<RefCell<App<D>>>,
    registration: Option<Registration>,
    /// A drag ended while the presenter was busy, so its leave waits for the next turn.
    owed: Rc<Cell<bool>>,
    /// Wakes the event loop for that turn.
    wake: EventLoopProxy<Event>,
    /// The lift id currently running inside `DoDragDrop`, so same-window drops
    /// preserve D16's `dragstart` -> `drop` -> `dragend` order.
    own_lift: Rc<Cell<Option<u32>>>,
}

impl<D: DataSource> Drop for Window<D> {
    fn drop(&mut self) {
        if let Ok(mut app) = self.app.try_borrow_mut() {
            if let Some(p) = app.presenter.as_mut() {
                p.set_lifter(None);
            }
        }
    }
}

impl<D: DataSource + Default + 'static> Window<D> {
    pub(super) fn new(app: Rc<RefCell<App<D>>>) -> Self {
        let wake = app.borrow().proxy.clone();
        Self {
            app,
            registration: None,
            owed: Rc::default(),
            wake,
            own_lift: Rc::default(),
        }
    }

    fn target(&self, hwnd: HWND) -> IDropTarget {
        let (app, owed, wake, own_lift) = (
            Rc::downgrade(&self.app),
            self.owed.clone(),
            self.wake.clone(),
            self.own_lift.clone(),
        );
        Target {
            hwnd,
            carries: Cell::new(false),
            helper: OnceCell::new(),
            dispatch: Box::new(move |drag| dispatch(&app, hwnd, drag, &owed, &wake, &own_lift)),
        }
        .into()
    }
}

impl Registration {
    fn new(hwnd: HWND, target: &IDropTarget) -> Result<Self> {
        unsafe {
            OleInitialize(None)?;
            if let Err(e) = RegisterDragDrop(hwnd, target) {
                OleUninitialize();
                return Err(e);
            }
        }
        Ok(Registration(hwnd))
    }
}

fn dispatch<D: DataSource>(
    app: &Weak<RefCell<App<D>>>,
    hwnd: HWND,
    drag: Drag,
    owed: &Cell<bool>,
    wake: &EventLoopProxy<Event>,
    own_lift: &Cell<Option<u32>>,
) -> Answer {
    let Some(app) = app.upgrade() else {
        return Answer::default();
    };
    let Ok(mut app) = app.try_borrow_mut() else {
        // A presenter busy in a nested modal loop takes no event: a drag that ends now owes its leave, paid at the
        // event loop's next turn, which this wakes
        if matches!(drag, Drag::Leave | Drag::Drop(..)) && !owed.replace(true) {
            let _ = wake.send_event(Event::Wake);
        }
        return Answer::default();
    };
    let scale = app.scale as f32;
    let Some(p) = app.presenter.as_mut() else {
        return Answer::default();
    };
    if owed.replace(false) {
        p.drag_left();
    }
    let result = match drag {
        Drag::Leave => {
            p.drag_left();
            Answer::default()
        }
        Drag::Over(pt, keys, _) | Drag::Drop(pt, keys, _) => {
            let mut pt = POINT { x: pt.x, y: pt.y };
            if !unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                return Answer::default();
            }
            let at = (pt.x as f32 / scale, pt.y as f32 / scale);
            let held = KeyModifiers {
                shift: keys.contains(MK_SHIFT),
                ctrl: keys.contains(MK_CONTROL),
                alt: keys.0 & MK_ALT != 0,
                meta: unsafe {
                    GetKeyState(VK_LWIN.0.into()) < 0 || GetKeyState(VK_RWIN.0.into()) < 0
                },
            };
            match drag {
                Drag::Drop(_, _, dropped) => {
                    let takes = p
                        .drop_released_lift(at, held, own_lift.get())
                        .and_then(|id| p.drop_landed(id, &dropped))
                        .is_some();
                    Answer {
                        takes,
                        scrolls: false,
                    }
                }
                _ => {
                    // Whether a drag carries files decides only an Android field's answer
                    if let Drag::Over(_, _, copy) = drag {
                        p.drag_offer(false, copy);
                    }
                    Answer {
                        takes: p.drag_over(at, held).is_some(),
                        scrolls: p.drag_scrolls(),
                    }
                }
            }
        }
    };
    // A drag held near a scroller's edge asks for frames, though nothing changed yet (LLP 1094.000 D15)
    if p.dirty() || p.needs_animation_frame() {
        if let Some(window) = &app.window {
            window.request_redraw();
        }
        if app.modal.active() {
            let _ = wake.send_event(Event::ModalWake);
        }
    }
    result
}

impl<D: DataSource + Default + 'static> ApplicationHandler<Event> for Window<D> {
    fn new_events(&mut self, events: &ActiveEventLoop, cause: StartCause) {
        let mut app = self.app.borrow_mut();
        app.new_events(events, cause);
        if self.owed.replace(false) {
            if let Some(p) = app.presenter.as_mut() {
                p.drag_left();
                if p.dirty() {
                    if let Some(window) = &app.window {
                        window.request_redraw();
                    }
                }
            }
        }
    }
    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.app.borrow_mut().resumed(events);
        let app = self.app.borrow();
        let Some(window) = &app.window else { return };
        let Some(RawWindowHandle::Win32(raw)) = window.window_handle().ok().map(|h| h.as_raw())
        else {
            return;
        };
        let hwnd = HWND(raw.hwnd.get() as _);
        let scale = app.scale;
        super::session_end::install(hwnd.0, Rc::downgrade(&self.app), app.proxy.clone());
        drag_out::install(
            hwnd.0 as isize,
            Rc::downgrade(&self.app),
            self.own_lift.clone(),
        );
        drop(app);
        // The presenter, booted as the window resumed, lifts into the window's drags
        if let Some(p) = self.app.borrow_mut().presenter.as_mut() {
            p.set_drag_slop(drag_out::drag_slop(scale));
            p.set_lifter(Some(drag_out::lifter(hwnd, self.own_lift.clone())));
        }
        if self.registration.as_ref().is_some_and(|r| r.0 == hwnd) {
            return;
        }
        self.registration.take();
        match Registration::new(hwnd, &self.target(hwnd)) {
            Ok(r) => self.registration = Some(r),
            Err(e) => eprintln!("exact-windows: file drops unavailable: {e}"),
        }
    }
    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        // Before the App is borrowed: an ended App hears nothing.
        if matches!(event, Event::Exit) {
            return events.exit();
        }
        if let Event::PasteWarning(message) = &event {
            let app = self.app.borrow();
            if app.ended {
                return;
            }
            let raw = app
                .window
                .as_ref()
                .and_then(|window| window.window_handle().ok());
            let Some(RawWindowHandle::Win32(raw)) = raw.map(|handle| handle.as_raw()) else {
                return;
            };
            let modal = app.modal.clone();
            drop(app);
            let _entered = modal.enter();
            crate::clipboard::show_paste_warning(raw.hwnd.get(), message);
            return;
        }
        self.app.borrow_mut().user_event(events, event);
    }
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.app.borrow_mut().window_event(events, id, event);
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.app.borrow_mut().about_to_wait(events);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::window::tests::windowless_app;
    use windows::{
        core::HSTRING,
        Win32::{
            Graphics::Gdi::ClientToScreen,
            System::Com::CoTaskMemFree,
            UI::Shell::{
                BHID_DataObject, Common::ITEMIDLIST, SHCreateShellItemArrayFromIDLists,
                SHParseDisplayName,
            },
        },
    };
    use winit::{event_loop::EventLoopProxy, platform::windows::WindowAttributesExtWindows};

    struct Item(*mut ITEMIDLIST);
    impl Drop for Item {
        fn drop(&mut self) {
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }

    fn shell_selection() -> Result<IDataObject> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .to_owned();
        let mut items = Vec::new();
        for path in [root.join("README.md"), root.join("AGENTS.md")] {
            let mut pidl = std::ptr::null_mut();
            unsafe {
                SHParseDisplayName(&HSTRING::from(path.as_os_str()), None, &mut pidl, 0, None)?
            };
            items.push(Item(pidl));
        }
        let ids: Vec<_> = items.iter().map(|i| i.0.cast_const()).collect();
        let array = unsafe { SHCreateShellItemArrayFromIDLists(&ids)? };
        unsafe { array.BindToHandler(None, &BHID_DataObject) }
    }

    pub(in crate::window) fn shell_selection_over_an_editor(
        events: &ActiveEventLoop,
        proxy: EventLoopProxy<Event>,
    ) -> Result<()> {
        let plan = contract::compile(
            r#"component App
  state calls = 0
  state names = ""
  action received(e: DragEvent)
    calls = calls + 1
    names = e.files.join("|")
  view
    column drop=received width=140 height=70
      textarea testId="editor" value="Original text" width=100 height=40
"#,
        )
        .unwrap()
        .encode();
        let mut app = windowless_app(proxy, &plan);
        let window = Rc::new(
            events
                .create_window(
                    winit::window::Window::default_attributes()
                        .with_title("Explorer drop regression")
                        .with_visible(false)
                        .with_drag_and_drop(false),
                )
                .unwrap(),
        );
        let RawWindowHandle::Win32(raw) = window.window_handle().unwrap().as_raw() else {
            unreachable!()
        };
        let hwnd = HWND(raw.hwnd.get() as _);
        app.scale = window.scale_factor();
        app.window = Some(window);
        let p = app.presenter.as_mut().unwrap();
        p.frame();
        let kernel = p.host().kernel();
        let editor = kernel
            .node_by_key(kernel.find_by_test_id("editor")[0])
            .unwrap()
            .id;
        let (x, y, w, h) = p.rect_of(editor).unwrap();
        let at = (x + w / 2., y + h / 2.);
        assert_eq!(p.hit(at.0, at.1), Some(editor));
        let mut pt = POINT {
            x: (at.0 * app.scale as f32).round() as i32,
            y: (at.1 * app.scale as f32).round() as i32,
        };
        assert!(unsafe { ClientToScreen(hwnd, &mut pt) }.as_bool());
        let point = POINTL { x: pt.x, y: pt.y };
        let app = Rc::new(RefCell::new(app));
        let carrier = Window::new(app.clone());
        let target = carrier.target(hwnd);
        let _registered = Registration::new(hwnd, &target)?;
        let data = shell_selection()?;
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(&data, MK_CONTROL, point, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_COPY);
            target.DragOver(MK_CONTROL, point, &mut effect)?;
            target.Drop(&data, MK_CONTROL, point, &mut effect)?;
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        let mut app = app.borrow_mut();
        let p = app.presenter.as_mut().unwrap();
        let runner = p.host().runner();
        assert_eq!(runner.slot("calls").unwrap().as_number(), Some(1.));
        let docs: Vec<_> = runner
            .slot("names")
            .unwrap()
            .as_str()
            .unwrap()
            .split('|')
            .collect();
        assert_eq!(docs.len(), 2);
        for (doc, name) in docs.iter().zip(["/README.md", "/AGENTS.md"]) {
            assert!(doc.starts_with("doc:/") && doc.ends_with(name), "{doc}");
        }
        p.reader_access(1., true);
        let source = p.access_told().iter().find(|n| n.view == editor).unwrap();
        assert_eq!(p.access_editor(source).unwrap().0, "Original text");
        Ok(())
    }

    pub(in crate::window) fn drag_out_and_in_round_trip(
        events: &ActiveEventLoop,
        proxy: EventLoopProxy<Event>,
    ) -> Result<()> {
        use exact_painted::{
            image::Assets,
            presenter::drag_out::{DragFile, Lift},
        };
        use windows::Win32::System::{
            Com::{STGMEDIUM, STGMEDIUM_0},
            Memory::{GlobalAlloc, GMEM_MOVEABLE},
        };

        let plan = contract::compile(
            r#"component App
  state over = false
  state drops = 0
  state lastText = ""
  state lastUrl = ""
  state lastFiles = ""
  action entered(e: DragEvent)
    over = true
  action left(e: DragEvent)
    over = false
  action received(e: DragEvent)
    over = false
    drops = drops + 1
    lastText = e.text
    lastUrl = e.url
    lastFiles = e.files.join("|")
  view
    column dragenter=entered dragleave=left drop=received width=180 height=90
      textarea testId="editor" value="Keep me" width=120 height=50
"#,
        )
        .unwrap()
        .encode();
        let mut app = windowless_app(proxy, &plan);
        let window = Rc::new(
            events
                .create_window(
                    winit::window::Window::default_attributes()
                        .with_title("Drag round-trip test")
                        .with_visible(false)
                        .with_drag_and_drop(false),
                )
                .unwrap(),
        );
        let RawWindowHandle::Win32(raw) = window.window_handle().unwrap().as_raw() else {
            unreachable!()
        };
        let hwnd = HWND(raw.hwnd.get() as _);
        app.scale = window.scale_factor();
        app.window = Some(window);
        let p = app.presenter.as_mut().unwrap();
        p.frame();
        let kernel = p.host().kernel();
        let editor = kernel
            .node_by_key(kernel.find_by_test_id("editor")[0])
            .unwrap()
            .id;
        let (x, y, w, h) = p.rect_of(editor).unwrap();
        let at = (x + w / 2., y + h / 2.);
        let mut pt = POINT {
            x: (at.0 * app.scale as f32).round() as i32,
            y: (at.1 * app.scale as f32).round() as i32,
        };
        assert!(unsafe { ClientToScreen(hwnd, &mut pt) }.as_bool());
        let point = POINTL { x: pt.x, y: pt.y };
        let app = Rc::new(RefCell::new(app));
        let carrier = Window::new(app.clone());
        let target = carrier.target(hwnd);
        let _registered = Registration::new(hwnd, &target)?;

        let temp = std::env::temp_dir().join(format!("exact-drag-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(temp.join("assets")).unwrap();
        std::fs::write(temp.join("assets/photo.txt"), b"hello photo").unwrap();

        let make_data = |text: &str, url: &str, files: Vec<DragFile>| -> IDataObject {
            let lift = Lift {
                id: 1,
                text: text.into(),
                url: url.into(),
                html: String::new(),
                pictures: Vec::new(),
                files,
                assets: Assets::embedded(temp.clone()),
                app: None,
                picture: None,
                hotspot: (0., 0.),
            };
            drag_out::data::DataObject::new(&lift, drag_out::data::Journal::default()).into()
        };

        // 1. Text-only over the textarea goes to the enclosing drop node.
        let text_obj = make_data("Hello Windows", "", Vec::new());
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(&text_obj, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_COPY);
            target.Drop(&text_obj, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        {
            let app = app.borrow();
            let runner = app.presenter.as_ref().unwrap().host().runner();
            assert_eq!(runner.slot("drops").unwrap().as_number(), Some(1.));
            assert_eq!(
                runner.slot("lastText").unwrap().as_str(),
                Some("Hello Windows")
            );
            assert_eq!(runner.slot("lastUrl").unwrap().as_str(), Some(""));
            assert_eq!(runner.slot("lastFiles").unwrap().as_str(), Some(""));
        }

        // 2. Link-only drop delivers url without synthesizing text.
        let url_obj = make_data("", "https://example.com/fuji", Vec::new());
        effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(&url_obj, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
            target.Drop(&url_obj, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        {
            let app = app.borrow();
            let runner = app.presenter.as_ref().unwrap().host().runner();
            assert_eq!(runner.slot("drops").unwrap().as_number(), Some(2.));
            assert_eq!(runner.slot("lastText").unwrap().as_str(), Some(""));
            assert_eq!(
                runner.slot("lastUrl").unwrap().as_str(),
                Some("https://example.com/fuji")
            );
            assert_eq!(runner.slot("lastFiles").unwrap().as_str(), Some(""));
        }

        // 3. Combined text + url + renamed shipped file round-trips through Target.
        let combo_obj = make_data(
            "Mount Fuji",
            "https://example.com/fuji",
            vec![DragFile {
                entry: "assets/photo.txt".into(),
                name: "Mount Fuji.txt".into(),
            }],
        );
        effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(&combo_obj, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
            target.Drop(&combo_obj, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        {
            let app = app.borrow();
            let runner = app.presenter.as_ref().unwrap().host().runner();
            assert_eq!(runner.slot("drops").unwrap().as_number(), Some(3.));
            assert_eq!(
                runner.slot("lastText").unwrap().as_str(),
                Some("Mount Fuji")
            );
            assert_eq!(
                runner.slot("lastUrl").unwrap().as_str(),
                Some("https://example.com/fuji")
            );
            let files = runner.slot("lastFiles").unwrap().as_str().unwrap();
            assert!(
                files.starts_with("doc:/") && files.ends_with("/Mount Fuji.txt"),
                "{files}"
            );
        }

        // 4. Chromium `chromium/x-ignore-file-contents` skips virtual `.url` shortcuts.
        let link_with_ignore = make_data(
            "",
            "https://example.com/link",
            vec![DragFile {
                entry: "assets/photo.txt".into(),
                name: "Link.url".into(),
            }],
        );
        let marker_mem = unsafe { GlobalAlloc(GMEM_MOVEABLE, 1)? };
        let marker_med = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 {
                hGlobal: marker_mem,
            },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        unsafe {
            link_with_ignore.SetData(&format(ignore_file_contents_format()), &marker_med, true)?;
        }
        assert!(virtual_paths(&link_with_ignore, true).is_empty());

        // 5. Cancelled drag enters overlay and clears it on DragLeave without dropping.
        effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(&text_obj, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_COPY);
        }
        assert_eq!(
            app.borrow()
                .presenter
                .as_ref()
                .unwrap()
                .host()
                .runner()
                .slot("over")
                .unwrap()
                .as_bool(),
            Some(true)
        );
        unsafe { target.DragLeave()? };
        {
            let mut app = app.borrow_mut();
            let p = app.presenter.as_mut().unwrap();
            assert_eq!(
                p.host().runner().slot("over").unwrap().as_bool(),
                Some(false)
            );
            assert_eq!(
                p.host().runner().slot("drops").unwrap().as_number(),
                Some(3.)
            );
            p.reader_access(1., true);
            let source = p.access_told().iter().find(|n| n.view == editor).unwrap();
            assert_eq!(p.access_editor(source).unwrap().0, "Keep me");
        }
        let _ = std::fs::remove_dir_all(&temp);
        Ok(())
    }
}
