//! A window without a frame, above every other window and over all displays (LLP 1271.005 D9).
use super::super::error;
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::{
        Dwm::{DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND},
        Gdi::{CreateRectRgn, DeleteObject},
    },
    UI::WindowsAndMessaging::*,
};

/// The smallest rectangle around all displays, in physical pixels.
fn displays() -> [i32; 4] {
    [
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ]
    .map(|edge| unsafe { GetSystemMetrics(edge) })
}

/// Change the hidden window of a new app into an overlay.
pub(super) unsafe fn open(hwnd: HWND) -> Result<(), String> {
    // That painter clears its surface to an opaque white.
    if cfg!(feature = "warp") {
        return Err("Build this program without `warp` to open an overlay.".into());
    }
    SetWindowLongW(hwnd, GWL_STYLE, (WS_POPUP | WS_CLIPCHILDREN) as i32);
    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    SetWindowLongW(hwnd, GWL_EXSTYLE, (style | WS_EX_TOOLWINDOW) as i32);
    // Windows then reads the alpha of each pixel. The region is empty, so nothing is blurred.
    let region = CreateRectRgn(0, 0, -1, -1);
    let clear = DWM_BLURBEHIND {
        dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
        fEnable: 1,
        hRgnBlur: region,
        ..Default::default()
    };
    let result = DwmEnableBlurBehindWindow(hwnd, &clear);
    DeleteObject(region);
    if result < 0 {
        return Err(format!("DwmEnableBlurBehindWindow failed ({result:#x})"));
    }
    cover(hwnd)
}

/// Lie over all displays, and above a window that was made topmost since.
pub(in super::super) unsafe fn cover(hwnd: HWND) -> Result<(), String> {
    let [x, y, w, h] = displays();
    let flags = SWP_NOACTIVATE | SWP_FRAMECHANGED;
    match SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, flags) {
        0 => Err(error("SetWindowPos")),
        _ => Ok(()),
    }
}

pub(super) unsafe fn handle(hwnd: HWND, message: u32, w: usize, l: isize) -> Option<isize> {
    match message {
        // Windows moves a hidden window onto one display when it shows it, and asks for
        // another size when the scale changes.
        WM_WINDOWPOSCHANGING => {
            // SAFETY: Windows lends this structure for the duration of the message.
            let place = &mut *(l as *mut WINDOWPOS);
            [place.x, place.y, place.cx, place.cy] = displays();
            place.flags &= !(SWP_NOMOVE | SWP_NOSIZE);
        }
        WM_DISPLAYCHANGE => {
            // Every later message about the window's place tries again.
            let _ = cover(hwnd);
            // The app also hears how its display is turned.
            return None;
        }
        // GDI writes no alpha, so a field would be as clear as the page behind it. As a
        // layer with an alpha of its own it is opaque.
        WM_PARENTNOTIFY if w as u16 as u32 == WM_CREATE => {
            let field = l as HWND;
            let style = GetWindowLongW(field, GWL_EXSTYLE) as u32;
            SetWindowLongW(field, GWL_EXSTYLE, (style | WS_EX_LAYERED) as i32);
            SetLayeredWindowAttributes(field, 0, 255, LWA_ALPHA);
        }
        _ => return None,
    }
    Some(0)
}
