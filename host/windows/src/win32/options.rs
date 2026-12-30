//! The system menu of a select and the Open dialog of a file input (LLP 1271.002 D5).
use super::*;
use crate::options::Request;
use crate::tree::{Action, Id};
use display::host::choosing::{Choices, MenuRow};
use std::sync::atomic::Ordering;

pub(super) const SHOW: u32 = WM_APP + 44;

pub(super) const FAILED: u32 = WM_APP + 55;

pub(crate) struct FileDialog {
    dialog: Box<crate::files::Dialog>,
    sender: Option<std::sync::Weak<Sender<Message>>>,
}

pub(crate) type Pending = crate::options::Pending<FileDialog, Menu>;

pub(crate) struct Menu {
    list: Choices,
    /// The select's box in client pixels.
    under: display::Rect,
    /// The menu lines up with the right edge of the select, and its rows start there.
    rtl: bool,
}

pub(super) fn queue<C: crate::Sources>(
    handle: usize,
    display: &mut Display<C>,
    files: Option<&mut crate::files::Files>,
    sender: &Option<std::sync::Weak<Sender<Message>>>,
) {
    let targets = &display.view.targets;
    if let Some(dialog) = files.and_then(|f| f.take(&mut display.host)) {
        let Ok(dialog) = dialog else {
            unsafe { PostMessageW(handle as HWND, FAILED, 1, 0) };
            return;
        };
        return post(
            handle,
            targets,
            Request::Files(FileDialog {
                dialog: Box::new(dialog),
                sender: sender.clone(),
            }),
        );
    }
    let Some(node) = display.host.take_opened() else {
        return;
    };
    let host = &display.host;
    let shown = host.presented().into_iter().flat_map(|p| &p.controls);
    let place = shown.filter(|c| c.node == node).next_back();
    let (Some(place), Some(list), Some(id)) = (place, host.choices(node), Id::of(host, node))
    else {
        return;
    };
    let grid = display::frame::Grid::new(host.size(), display.view.shown);
    let under = grid.rect(place.rect.intersect(place.clip));
    if under.is_empty() {
        return;
    }
    let request = Menu {
        list,
        under,
        rtl: host.reads_leftward(node),
    };
    let version = targets.version.load(Ordering::Acquire);
    post(handle, targets, Request::Select(version, id, request));
}

fn post(handle: usize, targets: &Targets, request: Request<FileDialog, Menu>) {
    let mut pending = targets.options.lock().unwrap();
    if pending.post(request) && unsafe { PostMessageW(handle as HWND, SHOW, 0, 0) } == 0 {
        *pending = Pending::Idle;
    }
}

/// The menu with a command for each option, counted from 1, and a mark on the chosen one. A heading
/// has no command, and Windows sends nothing for a grayed row.
fn build(list: &Choices) -> Option<menu::Popup> {
    let menu = menu::Popup::new()?;
    for (at, row) in (0..).zip(list.rows()) {
        match row {
            MenuRow::Heading(label) => menu.add(0, label, MF_GRAYED)?,
            MenuRow::GroupEnd => menu.add(0, "", MF_SEPARATOR)?,
            MenuRow::Option(index, option) => {
                let text = match option.lines() {
                    // The text after a tab stands in a column of its own.
                    (title, Some(line)) => format!("{title}\t{line}"),
                    (title, None) => title.to_owned(),
                };
                let flags = if option.enabled { 0 } else { MF_GRAYED };
                menu.add(index + 1, &text, flags)?;
                if list.selected == Some(index) {
                    // The range is this row alone: a heading between the options has no command.
                    unsafe { CheckMenuRadioItem(menu.0, at, at, at, MF_BYPOSITION) };
                }
            }
        }
    }
    Some(menu)
}

pub(super) unsafe fn show(hwnd: HWND, targets: &Targets) -> Option<Message> {
    let version = targets.version.load(Ordering::Acquire);
    let request = targets.options.lock().unwrap().begin(version)?;
    let result = present(hwnd, targets, request);
    *targets.options.lock().unwrap() = Pending::Idle;
    result
}

unsafe fn present(
    hwnd: HWND,
    targets: &Targets,
    request: Request<FileDialog, Menu>,
) -> Option<Message> {
    // A reader can open a picker while a field still holds the focus.
    let focus = GetFocus();
    if focus != hwnd && IsChild(hwnd, focus) == 0 {
        return None;
    }
    let (id, request) = match request {
        Request::Files(FileDialog { dialog, sender }) => {
            if IsIconic(hwnd) == 0 && GetForegroundWindow() == hwnd {
                let window = targets.clone();
                dialog.show(
                    |title, filters, multiple| {
                        crate::choose::select(title, filters, multiple, |picker| {
                            picker.Show(Some(windows::Win32::Foundation::HWND(hwnd)))
                        })
                        .map_err(std::io::Error::other)
                    },
                    move || engine::tick(&window, &sender),
                );
            }
            return None;
        }
        Request::Select(_, id, menu) => (id, menu),
    };
    let under = request.under;
    let mut corner = POINT {
        x: under.x,
        y: under.y + under.h,
    };
    if ClientToScreen(hwnd, &mut corner) == 0 {
        return None;
    }
    let menu = build(&request.list)?;
    // Keep the menu off the select when it has to open upward.
    let keep = TPMPARAMS {
        cbSize: size_of::<TPMPARAMS>() as u32,
        rcExclude: RECT {
            left: corner.x,
            top: corner.y - under.h,
            right: corner.x + under.w,
            bottom: corner.y,
        },
    };
    // Not seen on a screen: this expects the default alignment to put the right edge of a mirrored
    // menu at `x`. Microsoft's page does not say how the flags act together.
    let (x, layout) = match request.rtl {
        true => (keep.rcExclude.right, TPM_LAYOUTRTL),
        false => (keep.rcExclude.left, 0),
    };
    let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_VERTICAL | layout;
    let command = TrackPopupMenuEx(menu.0, flags, x, corner.y, hwnd, &keep);
    let choice = request
        .list
        .options
        .get(usize::try_from(command).ok()?.checked_sub(1)?)?;
    // The engine compares the option with the page as it is now.
    Some(targets.act(id, Action::Choose(choice.clone())))
}

#[cfg(test)]
#[test]
fn a_heading_has_no_command_and_an_explanation_stands_in_a_column() {
    use display::host::choosing::{Choice, OptionGroup};
    let option = |title: &str| Choice {
        node: 0,
        generation: 0,
        title: title.into(),
        value: title.into(),
        enabled: true,
    };
    let list = Choices {
        options: ["Basic", "Listening\t\nAudio & text", "None"]
            .map(option)
            .into(),
        selected: Some(1),
        groups: vec![OptionGroup {
            label: "Suggested".into(),
            options: 1..2,
        }],
    };
    let menu = build(&list).unwrap();
    let row = |at| unsafe {
        let mut text = [0u16; 64];
        let len = GetMenuStringW(menu.0, at, text.as_mut_ptr(), 64, MF_BYPOSITION);
        let state = GetMenuState(menu.0, at, MF_BYPOSITION);
        let text = String::from_utf16(&text[..len as usize]).unwrap();
        (
            GetMenuItemID(menu.0, at as i32),
            text,
            state & MF_GRAYED != 0,
        )
    };
    let checked = |at| unsafe { GetMenuState(menu.0, at, MF_BYPOSITION) } & MF_CHECKED != 0;
    assert_eq!(
        [0, 1, 2, 3, 4].map(checked),
        [false, false, true, false, false]
    );
    assert_eq!(unsafe { GetMenuItemCount(menu.0) }, 5);
    assert_eq!(row(0), (1, "Basic".into(), false));
    assert_eq!(row(1), (0, "Suggested".into(), true));
    assert_eq!(row(2), (2, "Listening\tAudio && text".into(), false));
    assert_ne!(
        unsafe { GetMenuState(menu.0, 3, MF_BYPOSITION) } & MF_SEPARATOR,
        0
    );
    assert_eq!(row(4), (3, "None".into(), false));
}
