//! Win32 ownership and memory transfer (LLP 1133.006 D5).
//! https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setclipboarddata
#![allow(unsafe_code)]
use super::{image, substituting, Contents, PastedImages};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    Graphics::Gdi::{
        GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS,
    },
    System::{DataExchange::*, Memory::*},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowThreadProcessId,
        MessageBoxW, PostThreadMessageW, TranslateMessage, HWND_MESSAGE, MB_ICONWARNING, MSG,
        WM_QUIT,
    },
};

const UNICODE_TEXT: u32 = 13;
const BITMAP_FORMAT: u32 = 2; // CF_BITMAP, including Windows' synthesis from CF_DIB and CF_DIBV5.
fn png_format() -> u32 {
    // SAFETY: the format name is a NUL-terminated literal.
    unsafe { RegisterClipboardFormatW(windows_sys::w!("PNG")) }
}

fn has_image() -> bool {
    let png = png_format();
    // SAFETY: availability can be queried without opening the board.
    unsafe {
        (png != 0 && IsClipboardFormatAvailable(png) != 0)
            || IsClipboardFormatAvailable(BITMAP_FORMAT) != 0
    }
}

pub(super) fn paste_available(with_files: bool) -> bool {
    // SAFETY: availability can be queried without opening the board.
    unsafe { IsClipboardFormatAvailable(UNICODE_TEXT) != 0 || with_files && has_image() }
}

pub(crate) fn show_paste_warning(hwnd: isize, message: &str) {
    let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the window loop calls this with its live HWND outside the app borrow.
    unsafe {
        MessageBoxW(
            hwnd as HWND,
            message.as_ptr(),
            windows_sys::w!("Paste image"),
            MB_ICONWARNING,
        );
    }
}

enum Picture {
    Png(Vec<u8>),
    Bitmap(u32, u32, Vec<u8>),
}

impl Picture {
    fn png(self) -> Result<Vec<u8>, String> {
        match self {
            Self::Png(bytes) => super::Image::pasted_png(&bytes),
            Self::Bitmap(width, height, pixels) => image::bitmap_png(width, height, pixels),
        }
    }
}
pub(crate) struct Clipboard {
    hwnd: isize,
    owner: Option<std::thread::JoinHandle<()>>,
    pasted: PastedImages,
    warnings: Option<winit::event_loop::EventLoopProxy<crate::accessibility::Event>>,
}
thread_local! {
    static WINDOW: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        WINDOW.with(|w| {
            if w.get() == self.hwnd {
                w.set(0);
            }
        });
        super::PRIVATE.with(|b| *b.borrow_mut() = super::Item::default());
        if let Some(owner) = self.owner.take() {
            // SAFETY: the owner created its message queue before publishing hwnd.
            // It destroys the window itself after the loop receives WM_QUIT.
            unsafe {
                PostThreadMessageW(
                    GetWindowThreadProcessId(self.hwnd as HWND, std::ptr::null_mut()),
                    WM_QUIT,
                    0,
                    0,
                );
            }
            let _ = owner.join();
        }
    }
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: constructed only after this thread opened the clipboard.
        unsafe {
            CloseClipboard();
        }
    }
}
fn error() -> String {
    format!("Windows clipboard: {}", std::io::Error::last_os_error())
}
impl Clipboard {
    pub(crate) fn new(
        hwnd: isize,
        warnings: winit::event_loop::EventLoopProxy<crate::accessibility::Event>,
    ) -> Self {
        WINDOW.with(|w| w.set(hwnd));
        Self {
            hwnd,
            owner: None,
            pasted: PastedImages::default(),
            warnings: Some(warnings),
        }
    }

    pub(crate) fn headless() -> Result<Self, String> {
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let owner = std::thread::Builder::new()
            .name("exact-clipboard".into())
            .spawn(move || {
                // An idle agent blocks on stdin. Its clipboard owner must still
                // answer WM_DESTROYCLIPBOARD when another application copies.
                // SAFETY: STATIC is a system class; this thread owns the
                // message-only window, pumps its messages and destroys it.
                unsafe {
                    let hwnd = CreateWindowExW(
                        0,
                        windows_sys::w!("STATIC"),
                        windows_sys::w!("Exact clipboard"),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    );
                    if hwnd.is_null() {
                        let _ = send.send(Err(error()));
                        return;
                    }
                    if send.send(Ok(hwnd as isize)).is_ok() {
                        let mut message = MSG::default();
                        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                            TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                    DestroyWindow(hwnd);
                }
            })
            .map_err(|e| format!("Windows clipboard: {e}"))?;
        match receive.recv().map_err(|e| e.to_string())? {
            Ok(hwnd) => {
                WINDOW.with(|w| w.set(hwnd));
                Ok(Self {
                    hwnd,
                    owner: Some(owner),
                    pasted: PastedImages::default(),
                    warnings: None,
                })
            }
            Err(error) => {
                let _ = owner.join();
                Err(error)
            }
        }
    }

    fn open(&self) -> Result<Open, String> {
        // SAFETY: the carrier keeps this window alive longer than its presenter.
        if unsafe { OpenClipboard(self.hwnd as HWND) } == 0 {
            return Err(error());
        }
        Ok(Open)
    }
}

impl Open {
    fn text(&self) -> Result<Option<String>, String> {
        // SAFETY: the clipboard remains open; GlobalSize bounds the UTF-16
        // slice. Unlock before closing, and never free the clipboard's memory.
        unsafe {
            if IsClipboardFormatAvailable(UNICODE_TEXT) == 0 {
                return Ok(None);
            }
            let memory = GetClipboardData(UNICODE_TEXT);
            if memory.is_null() {
                return Err(error());
            }
            let bytes = GlobalSize(memory);
            if bytes < 2 {
                return Ok(Some(String::new()));
            }
            let pointer = GlobalLock(memory).cast::<u16>();
            if pointer.is_null() {
                return Err(error());
            }
            let units = std::slice::from_raw_parts(pointer, bytes / 2);
            let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            GlobalUnlock(memory);
            Ok(Some(text))
        }
    }
    /// The clipboard's PNG, else its bitmap; with `bitmap_only`, its bitmap.
    fn image(&self, bitmap_only: bool) -> Result<Option<Picture>, String> {
        let png = png_format();
        // SAFETY: `self` keeps the clipboard open. Neither HGLOBAL nor the
        // clipboard's bitmap belongs to the caller.
        unsafe {
            if !bitmap_only && png != 0 && IsClipboardFormatAvailable(png) != 0 {
                let memory = GetClipboardData(png);
                if !memory.is_null() {
                    let len = GlobalSize(memory);
                    if (1..=image::MOST_FILE).contains(&len) {
                        let data = GlobalLock(memory).cast::<u8>();
                        if !data.is_null() {
                            let bytes = std::slice::from_raw_parts(data, len).to_vec();
                            GlobalUnlock(memory);
                            return Ok(Some(Picture::Png(bytes)));
                        }
                    }
                }
            }
            if IsClipboardFormatAvailable(BITMAP_FORMAT) == 0 {
                return if !bitmap_only && png != 0 && IsClipboardFormatAvailable(png) != 0 {
                    Err("The pasted PNG could not be read or exceeds 64 MiB.".into())
                } else {
                    Ok(None)
                };
            }
            let handle = GetClipboardData(BITMAP_FORMAT);
            if handle.is_null() {
                return Err(error());
            }
            let mut bitmap = BITMAP::default();
            let size = size_of::<BITMAP>() as i32;
            if GetObjectW(handle, size, (&mut bitmap as *mut BITMAP).cast()) != size {
                return Err(error());
            }
            let width =
                u32::try_from(bitmap.bmWidth).map_err(|_| "Invalid pasted bitmap width.")?;
            let height =
                u32::try_from(bitmap.bmHeight).map_err(|_| "Invalid pasted bitmap height.")?;
            let mut pixels = vec![0; image::pixel_bytes(width, height)?];
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: bitmap.bmWidth,
                    biHeight: -bitmap.bmHeight,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return Err(error());
            }
            let lines = GetDIBits(
                screen,
                handle,
                0,
                height,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            ReleaseDC(std::ptr::null_mut(), screen);
            if lines != bitmap.bmHeight {
                return Err(error());
            }
            Ok(Some(Picture::Bitmap(width, height, pixels)))
        }
    }
}

impl exact_painted::presenter::clipboard::Clipboard for Clipboard {
    fn read_text(&mut self) -> Result<Option<String>, String> {
        if substituting() {
            Ok(super::PRIVATE.with(|b| b.borrow().text.clone()))
        } else {
            self.open()?.text()
        }
    }

    fn read_paste(&mut self, with_files: bool) -> Result<Contents, String> {
        if substituting() {
            return self.pasted.read_private(with_files);
        }
        let open = self.open()?;
        let text = open
            .text()
            .map(|text| text.filter(|text| !text.is_empty() || !has_image()));
        // A full window keeps no more images, so it converts none.
        let full = with_files && self.pasted.full();
        let picture = match (with_files, full) {
            (false, _) => Ok(None),
            (true, true) if has_image() => Err(super::PASTED_LIMIT.to_owned()),
            (true, true) => Ok(None),
            (true, false) => open.image(false),
        };
        drop(open);
        let mut png = picture.and_then(|picture| picture.map(Picture::png).transpose());
        if png.is_err() && with_files && !full {
            // A PNG this host refuses (over its size or pixel limit, or with
            // colour it cannot keep) can come with a bitmap it can read.
            // Decoding happens after the clipboard closes, so open it again.
            if let Ok(Some(bitmap)) = self.open().and_then(|open| open.image(true)) {
                if let Ok(bitmap) = bitmap.png() {
                    png = Ok(Some(bitmap));
                }
            }
        }
        let text = match text {
            Ok(text) => text,
            Err(_) if !matches!(png, Ok(None)) => None,
            Err(error) => return Err(error),
        };
        let paste = self.pasted.offer(
            text,
            png.as_ref()
                .map(|png| png.as_deref())
                .map_err(String::clone),
        );
        if let (Some(warnings), Err(warning)) = (&self.warnings, &paste) {
            let _ = warnings.send_event(crate::accessibility::Event::PasteWarning(warning.clone()));
        }
        paste
    }

    fn write_text(&mut self, text: &str) -> Result<(), String> {
        super::write(
            super::Item {
                text: Some(text.into()),
                image: None,
            },
            substituting(),
        )
    }
}

struct Memory(HGLOBAL);
impl Memory {
    fn copy(bytes: &[u8]) -> Result<Self, String> {
        // SAFETY: copy within the movable allocation while it is locked.
        unsafe {
            let memory = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()));
            if memory.0.is_null() {
                return Err(error());
            }
            let pointer = GlobalLock(memory.0).cast::<u8>();
            if pointer.is_null() {
                return Err(error());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len());
            GlobalUnlock(memory.0);
            Ok(memory)
        }
    }

    fn give(mut self, format: u32) -> Result<(), String> {
        // SAFETY: the clipboard is open and owned by our window. A successful
        // set transfers ownership; Drop frees only blocks Windows did not take.
        if unsafe { SetClipboardData(format, self.0) }.is_null() {
            return Err(error());
        }
        self.0 = std::ptr::null_mut();
        Ok(())
    }
}
impl Drop for Memory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: still ours, unlocked, never successfully handed over.
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}

pub(super) fn write(item: &super::Item) -> Result<(), String> {
    let hwnd = WINDOW.with(|w| w.get()) as HWND;
    // Only the thread holding the adapter has this handle. A headless
    // adapter keeps its owner window alive on a separate message thread.
    if hwnd.is_null() {
        return Err("clipboard writes require the host's clipboard adapter".into());
    }
    // Register and allocate everything before EmptyClipboard: a preparation
    // failure must leave the old clipboard alone. PNG precedes DIBV5, as in
    // Chromium, so consumers that choose the first recognized type keep alpha.
    let mut formats = Vec::new();
    if let Some(image) = &item.image {
        let png = png_format();
        if png == 0 {
            return Err(error());
        }
        formats.push((png, Memory::copy(&image.png)?));
        if let Some(dib) = &image.dib {
            formats.push((17, Memory::copy(dib)?)); // CF_DIBV5
        }
    }
    if let Some(text) = &item.text {
        formats.push((UNICODE_TEXT, Memory::copy(&super::text_bytes(text))?));
    }
    // Do not construct an owning Clipboard adapter here: its Drop uninstalls it.
    // SAFETY: non-null HWND kept alive by this thread's clipboard adapter.
    if unsafe { OpenClipboard(hwnd) } == 0 {
        return Err(error());
    }
    let _open = Open;
    // SAFETY: this thread holds the clipboard open. Emptying makes hwnd its owner.
    if unsafe { EmptyClipboard() } == 0 {
        return Err(error());
    }
    for (format, memory) in formats {
        if let Err(e) = memory.give(format) {
            // No partial item is reported as success. Windows frees previously
            // accepted formats; the iterator drops blocks not yet handed over.
            // SAFETY: the clipboard remains open on this thread.
            unsafe {
                EmptyClipboard();
            }
            return Err(e);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_NULL,
    };

    #[test]
    fn headless_owner_answers_messages_while_the_agent_thread_waits() {
        let clipboard = Clipboard::headless().unwrap();
        let hwnd = clipboard.hwnd;
        let answered = std::thread::spawn(move || {
            // SAFETY: the adapter keeps this window alive until the thread joins.
            unsafe {
                SendMessageTimeoutW(
                    hwnd as HWND,
                    WM_NULL,
                    0,
                    0,
                    SMTO_ABORTIFHUNG,
                    1000,
                    std::ptr::null_mut(),
                ) != 0
            }
        })
        .join()
        .unwrap();
        drop(clipboard);
        assert!(answered, "the idle agent's clipboard owner did not answer");
        // SAFETY: IsWindow accepts an expired handle; the owner has joined.
        assert_eq!(unsafe { IsWindow(hwnd as HWND) }, 0);
    }
}
