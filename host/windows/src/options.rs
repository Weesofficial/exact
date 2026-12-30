//! The window runs a nested message loop while a menu or file dialog is open.
use crate::tree::Id;

pub(crate) enum Request<F, M> {
    Files(F),
    Select(u64, Id, M),
}

#[derive(Default)]
pub(crate) enum Pending<F, M> {
    #[default]
    Idle,
    Queued(Request<F, M>),
    Files,
    Menu(Id),
}

impl<F, M> Pending<F, M> {
    pub fn post(&mut self, request: Request<F, M>) -> bool {
        // A newer press can replace a queued menu, but cannot displace a file choice.
        if !matches!(self, Self::Idle | Self::Queued(Request::Select(..))) {
            return false;
        }
        *self = Self::Queued(request);
        true
    }

    pub fn begin(&mut self, version: u64) -> Option<Request<F, M>> {
        let request = match std::mem::take(self) {
            Self::Queued(request) => request,
            other => {
                *self = other;
                return None;
            }
        };
        // Only the menu has to line up with a box in the frame.
        *self = match &request {
            Request::Files(_) => Self::Files,
            Request::Select(at, id, _) if *at == version => Self::Menu(*id),
            _ => return None,
        };
        Some(request)
    }

    pub fn hide<C: crate::Sources>(&mut self, host: &mut crate::Host<C>) {
        host.take_opened();
        if matches!(self, Self::Queued(_)) {
            *self = Self::Idle;
        }
    }

    pub fn lists(&self, id: Id) -> bool {
        matches!(self, Self::Menu(open) if *open == id)
    }
}

#[cfg(test)]
const SELECT: Id = Id {
    session: 1,
    node: 2,
    generation: 3,
    opening: 0,
};

#[test]
fn a_repaint_invalidates_only_the_menu_anchor() {
    let mut pending = Pending::default();
    assert!(pending.post(Request::Select(3, SELECT, ())));
    assert!(pending.begin(4).is_none());
    assert!(pending.post(Request::Select(4, SELECT, ())));
    assert!(pending.post(Request::Files(())));
    assert!(!pending.post(Request::Select(5, SELECT, ())));
    assert!(matches!(pending.begin(5), Some(Request::Files(_))));
}

#[test]
fn an_open_dialog_excludes_a_menu_until_it_returns() {
    let mut pending = Pending::default();
    assert!(pending.post(Request::Files(())));
    assert!(pending.begin(4).is_some());
    assert!(!pending.post(Request::Select(4, SELECT, ())));
    assert!(!pending.lists(SELECT));
    pending = Pending::Idle;
    assert!(pending.post(Request::Select(4, SELECT, ())));
    assert!(pending.begin(4).is_some());
    assert!(pending.lists(SELECT));
    assert!(!pending.post(Request::Files(())));
}

#[test]
fn a_dropped_dialog_leaves_the_next_press_free() {
    use crate::{files::Files, Display, Input};
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"file\" aria-label=\"Open\" testId=\"pick\"\n",
    )
    .unwrap();
    let mut display = Display::with_calls(plan, (), (320, 200), 96, || {}).unwrap();
    display
        .dispatch(Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    let host = &mut display.host;
    let node = host.find("pick").unwrap();
    let mut files = Files::default();
    let mut pending = Pending::Idle;
    let mut press = || {
        host.press(node).unwrap();
        Request::Files(files.take(host).unwrap().expect("ready for a new choice"))
    };
    assert!(pending.post(Request::Select(1, SELECT, ())));
    assert!(pending.begin(1).is_some());
    assert!(!pending.post(press()));
    assert!(pending.lists(SELECT));
    pending = Pending::Idle;

    // The window lost focus before showing the dialog.
    assert!(pending.post(press()));
    drop(pending.begin(1).unwrap());
    pending = Pending::Idle;

    // Posting the window message failed.
    assert!(pending.post(press()));
    pending = Pending::Idle;
    assert!(pending.post(press()));

    // Minimize with one request posted and another press still on the host.
    host.press(node).unwrap();
    pending.hide(host);
    assert!(host.take_opened().is_none());
    assert!(pending.begin(1).is_none());
    host.press(node).unwrap();
    assert!(files.take(host).unwrap().is_ok());
}
