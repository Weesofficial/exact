//! One child on an invisible desktop, with its own storage and presentation receipts.
use super::{
    receipt::{self, Crop, Frame, Hold, Region},
    *,
};
use exact_session::cli::{
    web_test::{Problem, Unpublished},
    Shot, WindowsStart, WindowsTestHost,
};
use std::{
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Storage::Xps::{PrintWindow, PW_CLIENTONLY},
    System::{StationsAndDesktops::*, Threading::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub(in crate::ops) fn publish(root: &Path, dir: &Path) -> Result<WindowsStart, Unpublished> {
    platform()?;
    let package = compile_for(root, false, true)?;
    let (exe, _) = package.host(root, package.tool(false)?, false, dir, false)?;
    fs::write(dir.join(PACKAGE), package.bytes).map_err(|e| e.to_string())?;
    Ok(Box::new(move || {
        Ok(Box::new(Window::open(&exe).map_err(|e| e.to_string())?))
    }))
}

struct Window {
    desktop: HDESK,
    process: PROCESS_INFORMATION,
    data: tempfile::TempDir,
    buttons: usize,
    /// How many times the driver asked for a still window.
    holds: usize,
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Only this case owns these handles, including on a failed launch.
        unsafe {
            if !self.process.hProcess.is_null() {
                TerminateProcess(self.process.hProcess, 0);
                WaitForSingleObject(self.process.hProcess, 5000);
                CloseHandle(self.process.hThread);
                CloseHandle(self.process.hProcess);
            }
            CloseDesktop(self.desktop);
        }
    }
}

/// The most that a step waits for the window.
const LIMIT: Duration = Duration::from_secs(15);

impl Window {
    fn open(exe: &Path) -> io::Result<Self> {
        let data = tempfile::tempdir()?;
        let mut name: Vec<_> = format!(
            "ExactTest-{}",
            data.path().file_name().unwrap().to_string_lossy()
        )
        .encode_utf16()
        .chain([0])
        .collect();
        let program: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
        let mut vars: Vec<_> = std::env::vars_os().collect();
        for key in ["LOCALAPPDATA", "APPDATA", "EXACT_TEST_DIRECTORY"] {
            vars.retain(|(name, _)| !name.eq_ignore_ascii_case(key));
            vars.push((key.into(), data.path().as_os_str().to_owned()));
        }
        vars.sort_by_key(|(name, _)| name.to_ascii_uppercase());
        let mut environment = Vec::new();
        for (key, value) in vars {
            environment.extend(key.encode_wide());
            environment.push(b'=' as u16);
            environment.extend(value.encode_wide());
            environment.push(0);
        }
        environment.push(0);
        // SAFETY: The desktop name, executable and Unicode environment live through
        // CreateProcessW. The child inherits no handles or input desktop.
        unsafe {
            let access = DESKTOP_CREATEWINDOW
                | DESKTOP_CREATEMENU
                | DESKTOP_READOBJECTS
                | DESKTOP_WRITEOBJECTS;
            let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, access, null());
            if desktop.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut window = Self {
                desktop,
                process: Default::default(),
                data,
                buttons: 0,
                holds: 0,
            };
            let startup = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32,
                lpDesktop: name.as_mut_ptr(),
                ..Default::default()
            };
            if CreateProcessW(
                program.as_ptr(),
                null_mut(),
                null(),
                null(),
                0,
                CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                null(),
                &startup,
                &mut window.process,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(window)
        }
    }

    /// Count both button transitions even when the tap changes no pixels. `read` gives a reason
    /// for what the frame lacks, or none when it has only to wait.
    fn wait<T>(&self, read: impl Fn(&Frame) -> Result<T, Option<String>>) -> Result<T, Problem> {
        let deadline = Instant::now() + LIMIT;
        let path = self.data.path().join("shown");
        let mut mismatch = None;
        loop {
            // SAFETY: This process handle stays open for the case.
            if unsafe { WaitForSingleObject(self.process.hProcess, 0) } != WAIT_TIMEOUT {
                return Err(Problem::Incomplete(
                    "The Windows app exited before presentation.".into(),
                ));
            }
            match fs::read(&path) {
                Ok(bytes) => {
                    let frame: Frame = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    let Some(buttons) = frame.buttons else {
                        return Err(Problem::Failed(
                            "Windows discarded the tap after the layout changed.".into(),
                        ));
                    };
                    if buttons == self.buttons {
                        match read(&frame) {
                            Ok(value) => return Ok(value),
                            Err(None) => (),
                            Err(Some(reason)) => {
                                if receipt::unchanged(&mut mismatch, reason, Instant::now()) {
                                    return Err(Problem::Failed(mismatch.unwrap().0));
                                }
                            }
                        }
                    }
                }
                Err(e) if receipt::retry(&e) => (),
                Err(e) => return Err(Problem::Incomplete(e.to_string())),
            }
            if Instant::now() >= deadline {
                return Err(match mismatch {
                    Some((reason, _)) => Problem::Failed(reason),
                    None => {
                        Problem::Incomplete("Windows did not present the requested frame.".into())
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Run `act` on the case's desktop, with the window of its app.
    fn on_desktop<T: Send + 'static>(
        &self,
        window: usize,
        act: impl FnOnce(HWND) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        // Window handles are local to a desktop. Attach only a new thread and
        // join it before this case can close the desktop or process handle.
        let desktop = self.desktop as usize;
        let process = self.process.hProcess as usize;
        let child = self.process.dwProcessId;
        let run = move || {
            // SAFETY: The desktop and process remain live through the join.
            // Check the window owner before each use on that desktop.
            unsafe {
                if SetThreadDesktop(desktop as HDESK) == 0 {
                    return Err(io::Error::last_os_error().to_string());
                }
                let hwnd = window as HWND;
                let mut pid = 0;
                if hwnd.is_null()
                    || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                    || pid != child
                    || WaitForSingleObject(process as HANDLE, 0) != WAIT_TIMEOUT
                {
                    return Err("The app no longer owns the presented window.".into());
                }
                act(hwnd)
            }
        };
        let ended = std::thread::spawn(run).join();
        ended.map_err(|_| "The thread on the test's desktop stopped.".to_string())?
    }

    fn post(&self, window: usize, message: u32, wparam: usize, at: isize) -> Result<(), String> {
        self.on_desktop(window, move |hwnd| {
            // SAFETY: `on_desktop` has checked the window. The message carries no pointers.
            match unsafe { PostMessageW(hwnd, message, wparam, at) } {
                0 => Err(io::Error::last_os_error().to_string()),
                _ => Ok(()),
            }
        })
    }

    /// Read the crop while the window presents nothing. None if the page changed meanwhile.
    fn still(&self, seen: &Frame, id: &str, rect: [u32; 4]) -> Result<Option<Shot>, Problem> {
        let request = self.holds;
        self.post(seen.window, seen.hold, request, 0)
            .map_err(Problem::Incomplete)?;
        let held = self.wait(|frame| {
            let answered = frame.held == Some(request);
            answered.then(|| frame.clone()).ok_or(None)
        })?;
        // A newer page can still have a field to move or remove.
        if held.version != seen.version {
            return Ok(None);
        }
        let Region::Ready(crop) = receipt::region(&held, id, rect)? else {
            return Ok(None);
        };
        self.on_desktop(held.window, move |hwnd| Ok(picture(hwnd, crop)))
            .unwrap_or_else(|why| Err(unread(&why)))
            .map(Some)
    }
}

fn unread(why: &str) -> Problem {
    Problem::Incomplete(format!("Windows gave no picture of the window: {why}"))
}

/// Copy a part of the client area as the window's own bitmap has it, with its child windows.
fn picture(hwnd: HWND, crop: Crop) -> Result<Shot, Problem> {
    let failed = |what: &str| unread(&format!("{what}: {}", io::Error::last_os_error()));
    // SAFETY: `on_desktop` has checked the window and gives this thread to the copy alone. The
    // bitmap outlives the slice, and each object is freed once.
    unsafe {
        // Without this, Windows scales the picture for a program that does not know the density.
        if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
            return Err(failed("SetThreadDpiAwarenessContext"));
        }
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client) == 0 {
            return Err(failed("GetClientRect"));
        }
        let (width, height) = (client.right, client.bottom);
        if width <= 0 || height <= 0 {
            return Err(unread("The window is minimized."));
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let shot = if dc.is_null() || bitmap.is_null() {
            Err(failed("CreateDIBSection"))
        } else {
            let old = SelectObject(dc, bitmap);
            let printed =
                PrintWindow(hwnd, dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0 && GdiFlush() != 0;
            let shot = if printed {
                let (width, height) = (width as usize, height as usize);
                let rows = std::slice::from_raw_parts(bits.cast::<u32>(), width * height);
                receipt::cut(rows, width, crop).map(|rgb| Shot {
                    width: crop.size.0,
                    rgb,
                })
            } else {
                Err(failed("PrintWindow"))
            };
            SelectObject(dc, old);
            shot
        };
        DeleteObject(bitmap);
        DeleteDC(dc);
        shot
    }
}

impl WindowsTestHost for Window {
    fn tap(&mut self, id: &str) -> Result<(), Problem> {
        let (window, (x, y)) = self.wait(|frame| {
            let point = receipt::point(&frame.targets, id)?;
            Ok((frame.window, point))
        })?;
        for (message, held) in [(WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
            self.post(window, message, held, (x | (y << 16)) as isize)
                .map_err(|why| Problem::Incomplete(format!("Could not tap {id:?}: {why}")))?;
            self.buttons += 1;
            self.wait(|_| Ok(()))?;
        }
        Ok(())
    }

    fn expect_text(&mut self, id: &str, value: &str) -> Result<(), Problem> {
        self.wait(|frame| {
            let actual = &receipt::target(&frame.targets, id)?.text;
            if actual == value {
                Ok(())
            } else {
                Err(Some(format!(
                    "Expected text {id:?} to be {value:?}, got {actual:?}."
                )))
            }
        })
    }

    fn screenshot(&mut self, id: &str, rect: [u32; 4]) -> Result<Shot, Problem> {
        let deadline = Instant::now() + LIMIT;
        loop {
            // A region that has no picture is a verdict. One that is missing can still arrive.
            let seen = self.wait(|frame| match receipt::region(frame, id, rect) {
                Err(Problem::Failed(why)) => Err(Some(why)),
                _ => Ok(frame.clone()),
            })?;
            receipt::region(&seen, id, rect)?;
            self.holds += 1;
            let hold = Hold::new(self.data.path(), self.holds).map_err(|e| e.to_string())?;
            let shot = self.still(&seen, id, rect);
            hold.release().map_err(|e| e.to_string())?;
            if let Some(shot) = shot? {
                return Ok(shot);
            }
            if Instant::now() >= deadline {
                return Err(Problem::Incomplete(
                    "The screenshot region kept changing for 15 seconds. Compare a region that comes to rest.".into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
