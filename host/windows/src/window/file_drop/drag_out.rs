//! Drags out of the window (LLP 1094.000 D20), through OLE's `DoDragDrop`
//! with a data object of Exact's and a drop source, as a hand-built Win32
//! app drags. The presenter lifts a node when a mouse press on it moves past
//! its slop with the button held (D8, D13); the lift waits as a message to
//! the window, and the window's subclass, which runs from winit's message
//! pump outside its handler, calls `DoDragDrop` there, on the window's
//! thread, while the button is still held. So the App is borrowed by none of
//! it, and its loop's own messages, paints among them and the app's own drop
//! target's, reach winit and the App as at any other time. A touch or a pen
//! does not lift yet: D20's press-and-hold through `DefWindowProc`'s
//! synthesized mouse messages waits for a Windows machine to measure it on.
#![allow(unsafe_code)]

mod copies;
#[cfg(test)]
pub(super) mod data;
#[cfg(not(test))]
mod data;

use super::super::{App, DataSource};
use crate::accessibility::Event;
use exact_painted::presenter::drag_out::{Lift, LiftPicture, Lifter, Offers};
use exact_runner::KeyModifiers;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
use windows::{
    core::{implement, Interface, BOOL, HRESULT},
    Win32::{
        Foundation::{
            COLORREF, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND,
            LPARAM, POINT, SIZE, S_OK, WPARAM,
        },
        Graphics::Gdi::{
            CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        },
        System::{
            Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER},
            Ole::{DoDragDrop, IDropSource, IDropSource_Impl, DROPEFFECT, DROPEFFECT_COPY},
            SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS},
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            Shell::{
                CLSID_DragDropHelper, IDragSourceHelper, IDragSourceHelper2,
                DSH_ALLOWDROPDESCRIPTIONTEXT, SHDRAGIMAGE,
            },
            WindowsAndMessaging::{PostMessageW, RegisterWindowMessageW},
        },
    },
};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
    },
    Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    WindowsAndMessaging::{
        GetPropW, GetSystemMetrics, RemovePropW, SetPropW, SM_CXDRAG, SM_CYDRAG, SM_SWAPBUTTON,
        WM_NCDESTROY,
    },
};

/// What the window's drags offer of D1's values: all of them.
const OFFERS: Offers = Offers {
    text: true,
    url: true,
    files: true,
    html: true,
};

/// The mouse buttons down now, as `pointer_aux` numbers them (1 the primary).
/// [GetAsyncKeyState](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getasynckeystate)
/// reads the physical buttons, so a swapped primary is read as the right one.
pub(in crate::window) fn buttons_down() -> u32 {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let (primary, secondary) = if swapped {
        (VK_RBUTTON, VK_LBUTTON)
    } else {
        (VK_LBUTTON, VK_RBUTTON)
    };
    [
        (primary, 1),
        (secondary, 2),
        (VK_MBUTTON, 4),
        (VK_XBUTTON1, 8),
        (VK_XBUTTON2, 16),
    ]
    .into_iter()
    .filter(|(key, _)| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
    .fold(0, |bits, (_, bit)| bits | bit)
}

/// Windows' system mouse drag threshold (`SM_CXDRAG`/`SM_CYDRAG`) in logical points.
pub(in crate::window) fn drag_slop(scale: f64) -> f64 {
    let dx = unsafe { GetSystemMetrics(SM_CXDRAG) }.max(1) as f64;
    let dy = unsafe { GetSystemMetrics(SM_CYDRAG) }.max(1) as f64;
    dx.max(dy) / scale.max(0.25)
}

thread_local! {
    /// The lift waiting to go, and its window: one at a time, on the
    /// window's thread.
    static PENDING: RefCell<Option<(HWND, Lift)>> = const { RefCell::new(None) };
}

/// The message that starts a waiting lift, registered by name so no other
/// code's `WM_APP` meets it.
fn lift_message() -> u32 {
    unsafe { RegisterWindowMessageW(windows::core::w!("exact.drag-out")) }
}

/// The presenter's lifter for `hwnd`: a lift waits for the window's
/// subclass while the primary button is held and no drag is active, and is
/// declined otherwise.
pub(super) fn lifter(hwnd: HWND, own_lift: Rc<Cell<Option<u32>>>) -> Lifter {
    Lifter {
        offers: OFFERS,
        lift: Box::new(move |lift| {
            if own_lift.get().is_some() || buttons_down() & 1 == 0 {
                return false;
            }
            PENDING.with(|p| *p.borrow_mut() = Some((hwnd, lift)));
            let posted =
                unsafe { PostMessageW(Some(hwnd), lift_message(), WPARAM(0), LPARAM(0)) }.is_ok();
            if !posted {
                PENDING.with(|p| p.borrow_mut().take());
            }
            posted
        }),
    }
}

struct Subclass<D: DataSource> {
    app: Weak<RefCell<App<D>>>,
    own_lift: Rc<Cell<Option<u32>>>,
}

/// Hears the waiting lift on `window`, once per HWND.
pub(super) fn install<D: DataSource + Default + 'static>(
    window: isize,
    app: Weak<RefCell<App<D>>>,
    own_lift: Rc<Cell<Option<u32>>>,
) {
    // Installed once, so the first box is not leaked
    if !unsafe { GetPropW(window as _, INSTALLED) }.is_null() {
        return;
    }
    let data = Box::into_raw(Box::new(Subclass { app, own_lift }));
    // The HWND owns the box until WM_NCDESTROY; all access is on its thread
    if unsafe { SetWindowSubclass(window as _, Some(heard::<D>), SUBCLASS, data as usize) } == 0 {
        unsafe { drop(Box::from_raw(data)) };
        eprintln!("exact-windows: drags out of the window are unavailable");
        return;
    }
    unsafe { SetPropW(window as _, INSTALLED, 1 as _) };
}

/// The subclass's id among the window's subclasses.
const SUBCLASS: usize = 0x0d20;
/// The window property that marks the subclass installed, as the session's
/// end marks its own (`session_end.rs` says why not `GetWindowSubclass`).
const INSTALLED: windows_sys::core::PCWSTR = windows_sys::w!("exact.drag_out");

unsafe extern "system" fn heard<D: DataSource + Default + 'static>(
    window: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    subclass: usize,
    data: usize,
) -> isize {
    let state = data as *mut Subclass<D>;
    if message == lift_message() {
        let waiting = PENDING.with(|p| p.borrow_mut().take());
        if let Some((_, lift)) = waiting.filter(|(hwnd, _)| hwnd.0 == window) {
            let state = unsafe { &*state };
            drag(lift, &state.app, &state.own_lift);
        }
        return 0;
    }
    if message == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(window, Some(heard::<D>), subclass);
            RemovePropW(window, INSTALLED);
            drop(Box::from_raw(state));
        }
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// The keys held, as a drag's events report them.
fn held() -> KeyModifiers {
    let down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
    KeyModifiers {
        shift: down(VK_SHIFT.0),
        ctrl: down(VK_CONTROL.0),
        alt: down(VK_MENU.0),
        meta: down(VK_LWIN.0) || down(VK_RWIN.0),
    }
}

/// Run `lift`'s drag: its node hears `dragstart` as `DoDragDrop` begins and
/// `dragend` as it returns, taken when a destination took the copy. A lift
/// whose primary button was let go before its message came ends with no event.
fn drag<D: DataSource + Default + 'static>(
    lift: Lift,
    app: &Weak<RefCell<App<D>>>,
    own_lift: &Cell<Option<u32>>,
) {
    let id = lift.id;
    if own_lift.get().is_some() || buttons_down() & 1 == 0 {
        if let Some(app) = app.upgrade() {
            if let Ok(mut app) = app.try_borrow_mut() {
                if let Some(p) = app.presenter.as_mut() {
                    p.lift_ended(id, false, held());
                    if p.dirty() {
                        if let Some(window) = &app.window {
                            window.request_redraw();
                        }
                    }
                }
            }
        }
        return;
    }
    let journal = data::Journal::default();
    let object: IDataObject = data::DataObject::new(&lift, journal.clone()).into();
    if let Some(picture) = &lift.picture {
        // The shell's drag-image manager keeps the picture in the data object (`SetData`)
        if let Err(e) = image(picture, lift.hotspot, &object) {
            journal.say(format!("drag: its picture was not shown: {e}"));
        }
    }
    let source: IDropSource = Source.into();
    own_lift.set(Some(id));
    let modal = app.upgrade().and_then(|app| {
        let mut app = app.try_borrow_mut().ok()?;
        if let Some(p) = app.presenter.as_mut() {
            p.lift_began(id, held());
            if p.dirty() || p.needs_animation_frame() {
                if let Some(window) = &app.window {
                    window.request_redraw();
                }
                let _ = app.proxy.send_event(Event::ModalWake);
            }
        }
        Some(app.modal.clone())
    });
    let _modal = modal.as_ref().map(|m| m.enter());
    let mut effect = DROPEFFECT::default();
    let result = unsafe { DoDragDrop(&object, &source, DROPEFFECT_COPY, &mut effect) };
    drop(_modal);
    own_lift.set(None);
    let taken = result == DRAGDROP_S_DROP && effect & DROPEFFECT_COPY == DROPEFFECT_COPY;
    let lines = journal.take();
    if let Some(app) = app.upgrade() {
        if let Ok(mut app) = app.try_borrow_mut() {
            let now_down = buttons_down();
            let released = app.buttons & !now_down;
            app.buttons = now_down;
            if let Some(p) = app.presenter.as_mut() {
                if released != 0 {
                    p.buttons_released(released);
                }
                for line in &lines {
                    p.host_mut().log(line.clone());
                }
                p.lift_ended(id, taken, held());
                if p.dirty() || p.needs_animation_frame() {
                    if let Some(window) = &app.window {
                        window.request_redraw();
                    }
                    let _ = app.proxy.send_event(Event::Wake);
                }
            }
        }
    }
}

/// OLE's drop source: the drag drops when the primary button is let go and
/// stops on Esc or a secondary/middle button press, with the system's cursors.
#[implement(IDropSource)]
struct Source;

#[allow(non_snake_case)]
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || keys.0 & (MK_RBUTTON.0 | MK_MBUTTON.0) != 0 {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// The node as drawn, given to the shell's drag-image manager, held where
/// the press was. The picture is premultiplied RGBA rows, which a 32-bit
/// top-down DIB holds as premultiplied BGRA; the manager owns the bitmap
/// once it took it.
pub(super) fn image(
    picture: &LiftPicture,
    hotspot: (f32, f32),
    object: &IDataObject,
) -> windows::core::Result<()> {
    let expected = (picture.width as usize)
        .checked_mul(picture.height as usize)
        .and_then(|n| n.checked_mul(4));
    if picture.width == 0 || picture.height == 0 || expected != Some(picture.rgba.len()) {
        return Ok(());
    }
    let (width, height) = (picture.width as i32, picture.height as i32);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
    let pixels = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), picture.rgba.len()) };
    for (to, from) in pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(picture.rgba.as_chunks::<4>().0)
    {
        *to = [from[2], from[1], from[0], from[3]];
    }
    let helper: IDragSourceHelper =
        unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)? };
    if let Ok(helper2) = helper.cast::<IDragSourceHelper2>() {
        let _ = unsafe { helper2.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32) };
    }
    let shown = SHDRAGIMAGE {
        sizeDragImage: SIZE {
            cx: width,
            cy: height,
        },
        ptOffset: POINT {
            x: ((hotspot.0 * picture.scale).round() as i32).clamp(0, width.saturating_sub(1)),
            y: ((hotspot.1 * picture.scale).round() as i32).clamp(0, height.saturating_sub(1)),
        },
        hbmpDragImage: bitmap,
        // No key colour: the picture's alpha is its shape
        crColorKey: COLORREF(0xffff_ffff),
    };
    let given = unsafe { helper.InitializeFromBitmap(&shown, object) };
    if given.is_err() {
        let _ = unsafe { DeleteObject(bitmap.into()) };
    }
    given
}
