//! The app's Vulkan canvases. Each generation owns its thread and its return channel (LLP 1009).
use super::{Host, Input, Sources};
use display::surface_worker as thread;
use display::{frame::Grid, keymap::Value, Picture};
use std::sync::{mpsc, Arc};
use thread::{Inbox, Input as Pass, Key, Output, Point, Said};

type Wake = Arc<dyn Fn() + Send + Sync>;

enum Reply {
    Words(Said),
    Picture(Picture),
}

struct Out {
    name: String,
    send: mpsc::Sender<Reply>,
    wake: Wake,
}

impl Out {
    fn send(&self, said: Reply) {
        if self.send.send(said).is_ok() {
            (self.wake)();
        }
    }
}
impl Output for Out {
    fn name(&self) -> &str {
        &self.name
    }

    fn say(&self, said: Said) {
        self.send(Reply::Words(said));
    }

    fn picture(&self, width: u32, height: u32, rgba: &[u8]) {
        let pixels = rgba
            .chunks_exact(4)
            .map(|p| u32::from_be_bytes([p[0], p[1], p[2], 255]))
            .collect();
        self.send(Reply::Picture(Picture {
            width,
            height,
            pixels,
        }));
    }

    fn describe(&self, _text: String) {
        // The Windows accessibility tree uses the canvas's aria-label.
    }
}

struct Live {
    node: u32,
    generation: u32,
    name: String,
    args: Vec<u8>,
    inbox: Arc<Inbox>,
    replies: mpsc::Receiver<Reply>,
    focused: bool,
    shown: bool,
    captured: bool,
    last: Option<Point>,
    keys: Vec<&'static str>,
    pans: u32,
    pending: bool,
    ended: bool,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.inbox.close();
    }
}

impl Live {
    fn focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !focused {
            for code in self.keys.drain(..) {
                self.inbox.push(Pass::Key(Key::up(code, 0)));
            }
        }
        self.inbox.push(Pass::Focus(focused));
    }

    fn leave(&mut self, cancel: bool) {
        if let Some(mut p) = self.last.take() {
            p.phase = if cancel { 3 } else { 5 };
            self.inbox.push(Pass::Point(p));
        }
        self.captured = false;
    }
}

#[cfg(feature = "outside")]
fn reader((folder, grants): (std::path::PathBuf, String)) -> thread::OpenFile {
    Arc::new(move |name| {
        exact_fs::open_granted_file(&folder, &grants, name).map_err(|error| match error {
            exact_fs::FsError::Denied { .. } => thread::FileError::Denied,
            _ => thread::FileError::Unavailable,
        })
    })
}

pub(super) struct Canvases {
    open_file: Option<thread::OpenFile>,
    library: Option<super::SurfaceLibrary>,
    minimized: bool,
    /// The flags of [`Input::Pointing`].
    pointing: u8,
    live: Vec<Live>,
    #[cfg(feature = "canvas-capture")]
    pub(super) writer: super::canvas_capture::Writer,
    wake: Wake,
}

impl Canvases {
    pub fn new(wake: Wake, calls: &impl Sources) -> Self {
        Self {
            library: calls.surface_library(),
            #[cfg(feature = "outside")]
            open_file: calls
                .preview_files()
                .filter(|(_, grants)| !grants.is_empty())
                .map(reader),
            #[cfg(not(feature = "outside"))]
            open_file: None,
            minimized: false,
            pointing: 0,
            live: Vec::new(),
            #[cfg(feature = "canvas-capture")]
            writer: super::canvas_capture::Writer::new(calls.capture_files(), wake.clone()),
            wake,
        }
    }

    fn mount(
        &self,
        node: u32,
        generation: u32,
        name: String,
        args: Vec<u8>,
        pans: u32,
    ) -> (Live, Out) {
        let mut inbox = Inbox::default();
        inbox.open_file = self.open_file.clone();
        let inbox = Arc::new(inbox);
        inbox.push(Pass::Args(args.clone()));
        let (send, replies) = mpsc::channel();
        let out = Out {
            name: name.clone(),
            send,
            wake: self.wake.clone(),
        };
        let live = Live {
            node,
            generation,
            name,
            args,
            inbox,
            replies,
            pans,
            focused: false,
            shown: false,
            captured: false,
            last: None,
            keys: Vec::new(),
            pending: false,
            ended: false,
        };
        (live, out)
    }

    #[cfg(feature = "canvas-capture")]
    pub(super) fn read(
        &self,
        node: u32,
        generation: u32,
    ) -> Option<mpsc::Receiver<thread::Snapshot>> {
        self.live
            .iter()
            .find(|live| {
                live.shown && !live.ended && (live.node, live.generation) == (node, generation)
            })?
            .inbox
            .snapshot()
    }

    pub fn drain<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        mut log: impl std::io::Write,
    ) -> Result<(), String> {
        #[cfg(feature = "canvas-capture")]
        self.writer.drain(host)?;
        for live in &mut self.live {
            let (node, generation) = (live.node, live.generation);
            if host
                .surface_engine()
                .surface_name(node, generation)
                .is_none()
            {
                continue;
            }
            while let Ok(said) = live.replies.try_recv() {
                match said {
                    Reply::Picture(picture) => {
                        host.surface_picture(node, generation, Some(picture));
                        live.pending = true;
                    }
                    Reply::Words(Said::Record(json)) => {
                        let set = host
                            .surface_engine()
                            .set_surface_record(&live.name, Some(&json));
                        thread::report_record(&live.name, set, &mut log);
                    }
                    Reply::Words(Said::Message(message)) => host.surface_engine().surface_event(
                        node,
                        generation,
                        false,
                        &message.text,
                    )?,
                    Reply::Words(Said::Failed(why)) => {
                        live.ended = true;
                        live.inbox.close();
                        live.focus(false);
                        if host.focus() == Some(node) {
                            host.set_focus(None);
                        }
                        if live.captured {
                            host.pointer_cancel()?;
                        }
                        live.leave(true);
                        let _ = writeln!(log, "exact: surface {}: {why}", live.name);
                        host.surface_engine()
                            .surface_event(node, generation, true, &why)?;
                    }
                }
                host.settle()?;
            }
        }
        Ok(())
    }

    pub fn sync<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        pixels: (u32, u32),
    ) -> Result<(), String> {
        let shown = host.surface_engine().shown_surfaces();
        self.live.retain(|live| {
            let keep = shown
                .iter()
                .any(|(node, generation, ..)| (*node, *generation) == (live.node, live.generation));
            if !keep {
                host.surface_picture(live.node, live.generation, None);
            }
            keep
        });
        let grid = Grid::new(host.size(), pixels);
        for (node, generation, name, args) in shown {
            let place = host
                .presented()
                .and_then(|p| p.controls.iter().find(|c| c.node == node))
                .copied();
            let live = if let Some(live) = self.live.iter_mut().find(|l| l.node == node) {
                if args != live.args {
                    live.inbox.push(Pass::Args(args.clone()));
                    live.args = args;
                }
                live
            } else {
                let pans = host
                    .surface_engine()
                    .surface_pans(node, generation)
                    .unwrap_or(0);
                let (live, out) = self.mount(node, generation, name, args, pans);
                let worker = live.inbox.clone();
                if self.live.iter().filter(|l| !l.ended).count() >= 4 {
                    out.say(Said::Failed(format!(
                        "At most 4 app surfaces can be mounted at a time. Remove one before showing {:?}.",
                        live.name
                    )));
                } else if let Some(library) = self.library.clone() {
                    std::thread::Builder::new()
                        .spawn(move || {
                            // SAFETY: The worker holds the verified file open against replacement.
                            unsafe { thread::run(&library.0, || Ok(()), worker, out) }
                        })
                        .map_err(|e| e.to_string())?;
                } else {
                    out.say(Said::Failed(
                        "The program has no verified surface.dll.".into(),
                    ));
                }
                self.live.push(live);
                self.live.last_mut().unwrap()
            };
            if live.ended {
                if host.focus() == Some(node) {
                    host.set_focus(None);
                }
                continue;
            }
            let visible = place.filter(|c| !self.minimized && !c.rect.intersect(c.clip).is_empty());
            if live.shown && visible.is_none() {
                live.leave(live.captured);
                live.focus(false);
            }
            if live.shown != visible.is_some() {
                live.shown = visible.is_some();
                live.inbox.push(Pass::Show(live.shown));
            }
            live.focus(live.shown && host.focus() == Some(node));
            if let Some(place) = visible {
                let rect = grid.rect(place.rect);
                if rect.w > 0 && rect.h > 0 {
                    live.inbox
                        .resize(([rect.w as u32, rect.h as u32], grid.scale().0));
                }
            } else {
                live.inbox.suspend();
            }
            if std::mem::take(&mut live.pending) {
                live.inbox.painted(16_666_667);
            }
        }
        Ok(())
    }

    /// The canvases whose picture in the window can still change without another input.
    #[cfg(feature = "authored-tests")]
    pub fn drawing(&self) -> impl Iterator<Item = u32> + '_ {
        let live = self.live.iter();
        live.filter(|l| l.shown && !l.ended && !l.inbox.resting())
            .map(|l| l.node)
    }

    pub fn post<C: Sources>(&mut self, host: &mut Host<C>) {
        for message in host.surface_engine().take_surface_messages() {
            for live in self.live.iter().filter(|l| l.name == message.target) {
                live.inbox.push(Pass::Message(message.text.clone()));
            }
        }
    }

    /// An ended canvas can still have an authored tabindex. Stop after one circuit
    /// even when all the stops on the page are ended canvases.
    pub fn skip_ended<C: Sources>(&self, host: &mut Host<C>, back: bool) {
        for _ in &self.live {
            if !self
                .live
                .iter()
                .any(|l| l.ended && host.focus() == Some(l.node))
            {
                return;
            }
            host.tab(back);
        }
    }

    fn hit<C: Sources>(host: &Host<C>, x: f32, y: f32) -> Option<u32> {
        host.presented()?
            .controls
            .iter()
            .rev()
            .find(|c| c.covers(x.floor() as i32, y.floor() as i32))
            .map(|c| c.node)
    }

    pub fn takes_wheel<C: Sources>(&self, host: &Host<C>, x: f32, y: f32) -> bool {
        let target = Self::hit(host, x, y);
        self.live
            .iter()
            .any(|l| !l.ended && Some(l.node) == target && l.pans & 2 == 0)
    }

    pub fn input<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        input: Input,
        position: impl Fn(i32, i32) -> (f32, f32),
    ) -> bool {
        let (x, y, phase, held, delta) = match input {
            Input::MouseDown(x, y, h) => (x, y, 0, h, None),
            Input::Down(x, y) => (x, y, 0, Default::default(), None),
            Input::MouseMove(x, y, h, _) => (x, y, 1, h, None),
            Input::Move(x, y) => (x, y, 1, Default::default(), None),
            Input::MouseUp(x, y, h) | Input::Lift(x, y, h) => (x, y, 2, h, None),
            Input::Up(x, y) => (x, y, 2, Default::default(), None),
            Input::Wheel(x, y, d) => (x, y, 255, Default::default(), Some([0., d])),
            Input::Pan(x, y, d) => (x, y, 255, Default::default(), Some([d, 0.])),
            Input::Size(w, h) | Input::Resize((w, h), _) => {
                self.minimized = w == 0 || h == 0;
                return false;
            }
            Input::Leave | Input::Cancel | Input::BlurCanvas => {
                if matches!(input, Input::BlurCanvas) && self.live.iter().any(|l| l.focused) {
                    host.set_focus(None);
                }
                for live in &mut self.live {
                    if matches!(input, Input::BlurCanvas) {
                        live.focus(false);
                    }
                    if live.captured != matches!(input, Input::Leave) {
                        live.leave(live.captured);
                    }
                }
                return false;
            }
            Input::Physical(key) => {
                if let Some(live) = self.live.iter_mut().find(|l| l.focused) {
                    live.keys.retain(|&code| code != key.code);
                    if key.down {
                        live.keys.push(key.code);
                    }
                    live.inbox.push(Pass::Key(key));
                }
                return false;
            }
            Input::Pointing(flags) => {
                self.pointing = flags;
                return false;
            }
            _ => return false,
        };
        let (x, y) = position(x, y);
        let Some(painted) = host.presented() else {
            return false;
        };
        let target = self
            .live
            .iter()
            .find(|l| l.captured && delta.is_none())
            .map(|l| l.node)
            .or_else(|| Self::hit(host, x, y));
        for live in &mut self.live {
            if target != Some(live.node) && phase == 1 && !live.captured {
                live.leave(false);
            }
        }
        let Some(live) = self.live.iter_mut().find(|l| Some(l.node) == target) else {
            return false;
        };
        if live.ended {
            return delta.is_none();
        }
        let Some(area) = painted.controls.iter().find(|c| c.node == live.node) else {
            return false;
        };
        if let Some([dx, dy]) = delta {
            if (dx != 0. && live.pans & 1 != 0) || (dy != 0. && live.pans & 2 != 0) {
                return false;
            }
        }
        // A turn of the wheel has no modifiers of its own.
        let flags = if delta.is_some() {
            self.pointing & 15
        } else {
            flags(held) | self.pointing & !15
        };
        let point = Point {
            kind: delta.is_some() as u8,
            phase: if phase == 1 && !live.captured {
                thread::HOVER
            } else {
                phase
            },
            at: [x - area.rect.x as f32, y - area.rect.y as f32],
            flags,
            delta: delta.unwrap_or_default(),
            ..Default::default()
        };
        if phase == 0 {
            live.focus(true);
            live.captured = true;
        }
        if phase == 2 {
            if !live.captured {
                return false;
            }
            live.captured = false;
        }
        if delta.is_none() {
            live.last = Some(point);
        }
        live.inbox.push(Pass::Point(point));
        // A pointer also goes to the page's handlers. A scroll has just one owner.
        delta.is_some()
    }
}

fn flags(held: crate::Held) -> u8 {
    held.shift as u8 | (held.control as u8) << 1 | (held.alt as u8) << 2 | (held.meta as u8) << 3
}

/// The flags of [`Input::Pointing`]. Windows
/// [signs](https://learn.microsoft.com/windows/win32/tablet/system-events-and-mouse-messages) the
/// mouse messages that it makes from a pen or a finger in their extra information.
#[cfg(any(windows, test))]
pub(super) fn pointing(extra: u32, held: crate::Held) -> u8 {
    let kind = match (extra & 0xffff_ff00 == 0xff51_5700, extra & 0x80 != 0) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => 2,
    };
    flags(held) | kind << 4
}

/// The press of a key. `typed` is what Windows made of it, and `layout` answers what the key types
/// without Control and Alt.
#[cfg(any(windows, test))]
pub(super) fn press(
    (code, name): (&'static str, &'static str),
    typed: Option<Value>,
    mut held: crate::Held,
    layout: impl FnOnce() -> Option<Value>,
) -> Input {
    let key = if display::keymap::is_name(name) {
        Value::Name(name)
    } else {
        // AltGr arrives as Control and Alt. It has done its work once it chose a character.
        if typed.is_some() && held.control && held.alt {
            (held.control, held.alt) = (false, false);
        }
        let unlocked = || Value::Name(display::keymap::unlocked(code).unwrap_or(""));
        typed.or_else(layout).unwrap_or_else(unlocked)
    };
    Input::Physical(Key {
        code,
        key,
        flags: flags(held),
        down: true,
    })
}

/// The release of a key. `graph` answers whether AltGr chooses a character of the key.
#[cfg(any(windows, test))]
pub(super) fn release(
    (code, name): (&'static str, &'static str),
    mut held: crate::Held,
    graph: impl FnOnce() -> bool,
) -> Input {
    if held.control && held.alt && !display::keymap::is_name(name) && graph() {
        (held.control, held.alt) = (false, false);
    }
    Input::Physical(Key::up(code, flags(held)))
}

/// The `code` of the key, and its `key` on a US keyboard. Set 1 scan codes agree with the shared
/// key table for the main block. The extended prefix distinguishes the navigation cluster from the
/// number pad.
#[cfg(any(windows, test))]
pub(super) fn physical(lparam: isize) -> Option<(&'static str, &'static str)> {
    let scan = ((lparam >> 16) & 255) as u32;
    let code = if lparam & (1 << 24) == 0 {
        match scan {
            0x73 => 89,
            0x7d => 124,
            89.. => return None,
            _ => scan,
        }
    } else {
        match scan {
            28 => 96,
            29 => 97,
            53 => 98,
            56 => 100,
            71 => 102,
            72 => 103,
            73 => 104,
            75 => 105,
            77 => 106,
            79 => 107,
            80 => 108,
            81 => 109,
            82 => 110,
            83 => 111,
            91 => 125,
            92 => 126,
            93 => 127,
            _ => return None,
        }
    };
    display::keymap::key(code, false)
}

#[cfg(all(test, feature = "outside"))]
#[path = "surface_files.rs"]
mod surface_files;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Display, Held};

    fn key_down(code: &'static str) -> Input {
        press(
            (code, "a"),
            Some(Value::Character('a')),
            Held::default(),
            || None,
        )
    }
    fn key_up(code: &'static str) -> Input {
        release((code, "a"), Held::default(), || false)
    }

    /// The cases of `aKeyHasItsLayoutTextAndModifiers` on Android.
    #[test]
    fn a_key_has_its_layout_text_and_modifiers() {
        const E: (&str, &str) = ("KeyE", "e");
        let none = Held::default();
        let [mut shift, mut control, mut alt, mut graph] = [none; 4];
        (shift.shift, control.control, alt.alt) = (true, true, true);
        (graph.control, graph.alt) = (true, true);
        let typed = |character| Some(Value::Character(character));
        let (enter, seven) = (("Enter", "Enter"), ("Numpad7", "7"));
        let yen = physical(0x7d << 16).unwrap();
        for (place, made, held, layout, key, flags) in [
            (E, typed('e'), none, None, Value::Character('e'), 0),
            (E, typed('E'), shift, None, Value::Character('E'), 1),
            (E, typed('é'), none, None, Value::Character('é'), 0),
            (E, Some(Value::DEAD), none, None, Value::DEAD, 0),
            // A chord types nothing, and keeps the letter of the layout.
            (E, None, control, typed('e'), Value::Character('e'), 2),
            (E, None, alt, typed('e'), Value::Character('e'), 4),
            (E, None, graph, typed('e'), Value::Character('e'), 6),
            // AltGr chose the character.
            (E, typed('€'), graph, None, Value::Character('€'), 0),
            (enter, None, control, None, Value::Name("Enter"), 2),
            (seven, None, none, None, Value::Name("Home"), 0),
            (seven, None, control, typed('7'), Value::Character('7'), 2),
            // The yen sign printed on this key is one character, though not one byte.
            (yen, typed('|'), shift, None, Value::Character('|'), 1),
        ] {
            let Input::Physical(heard) = press(place, made, held, || layout) else {
                panic!("a press is a physical key");
            };
            let code = place.0;
            let down = true;
            let expected = Key {
                code,
                key,
                flags,
                down,
            };
            assert_eq!(heard, expected);
        }
    }

    #[test]
    fn a_release_has_the_modifiers_of_its_press() {
        let mut graph = Held::default();
        (graph.control, graph.alt) = (true, true);
        for (place, types, flags) in [
            (("KeyE", "e"), true, 0),
            // A layout without AltGr has a chord here.
            (("KeyE", "e"), false, 6),
            (("Enter", "Enter"), true, 6),
        ] {
            let Input::Physical(heard) = release(place, graph, || types) else {
                panic!("a release is a physical key");
            };
            assert_eq!(heard, Key::up(place.0, flags));
        }
    }

    #[test]
    fn a_point_has_its_device_and_a_wheel_its_modifiers() {
        let (mut page, _) = mount(
            r#"component App:
  view:
    canvas surface=term() width=60 height=20
"#,
        );
        let mut control = Held::default();
        control.control = true;
        let none = Held::default();
        // A mouse, a finger and a pen, as Windows signs their messages.
        for (extra, kind) in [(0, 0), (0xff51_5781, 1), (0xff51_5702, 2)] {
            page.view.surfaces.live[0].inbox.inputs();
            send(&mut page, Input::Pointing(pointing(extra, control)));
            send(&mut page, Input::MouseDown(5, 5, control));
            send(&mut page, Input::Cancel);
            send(&mut page, Input::Wheel(5, 5, 48.));
            send(&mut page, Input::Pointing(pointing(extra, none)));
            send(&mut page, Input::Pan(5, 5, 48.));
            let inputs = page.view.surfaces.live[0].inbox.inputs();
            let heard = inputs.iter().filter_map(|pass| match pass {
                Pass::Point(p) => Some((p.kind, p.phase, p.flags)),
                _ => None,
            });
            let point = kind << 4 | 2;
            assert_eq!(
                heard.collect::<Vec<_>>(),
                [(0, 0, point), (0, 3, point), (1, 255, 2), (1, 255, 0)]
            );
        }
    }

    fn mount(source: &str) -> (Display, Vec<Out>) {
        let plan = contract::compile(source).unwrap();
        let mut page = Display::boot(plan, (100, 100), 96).unwrap();
        let mut outputs = Vec::new();
        for (node, generation, name, args) in page
            .host
            .surface_engine()
            .shown_surfaces()
            .into_iter()
            .take(4)
        {
            let pans = page
                .host
                .surface_engine()
                .surface_pans(node, generation)
                .unwrap_or(0);
            let (live, out) = page.view.surfaces.mount(node, generation, name, args, pans);
            page.view.surfaces.live.push(live);
            outputs.push(out);
        }
        send(&mut page, Input::Expose);
        (page, outputs)
    }

    fn send(page: &mut Display, input: Input) {
        page.dispatch(input, |frame, _| Ok(frame)).unwrap();
    }

    #[cfg(feature = "canvas-capture")]
    #[test]
    fn reads_belong_to_one_visible_mount() {
        let (mut page, _) = mount(
            "component App:\n  view:\n    canvas surface=meter() width=60 height=20 aria-label=\"Level\"\n",
        );
        let live = &page.view.surfaces.live[0];
        let (node, generation) = (live.node, live.generation);
        assert!(page.read_canvas(node, generation.wrapping_add(1)).is_none());
        assert!(page.read_canvas(node, generation).is_some());
        send(&mut page, Input::Size(0, 0));
        assert!(page.read_canvas(node, generation).is_none());
    }

    #[cfg(feature = "canvas-capture")]
    #[test]
    fn closing_window_disconnects_pending_read() {
        let (page,_)=mount("component App:\n  view:\n    canvas surface=meter() width=60 height=20 aria-label=\"Level\"\n");
        let live = &page.view.surfaces.live[0];
        let read = page.view.surfaces.read(live.node, live.generation).unwrap();
        drop(page);
        assert!(matches!(
            read.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[cfg(feature = "canvas-capture")]
    #[test]
    fn clip_cannot_extend_to_a_rounded_control_edge() {
        let (mut page, outputs) = mount(
            r#"component App:
  state result = "waiting"
  action save(text: string):
    captureScreenshot("meter", text, clip=DOMRect(x=40, y=0, width=20, height=10))
  action saved(e: FrameCapture):
    result = e.error == "" ? "saved" : e.error
  view:
    column:
      canvas id="meter" surface=meter() message=save capture=saved width=59.75 height=20 aria-label="Level"
      text result id="result"
"#,
        );
        let live = &page.view.surfaces.live[0];
        outputs[0].say(Said::Message(
            live.inbox.message("app:/tmp/edge.png".into()),
        ));
        let dir = tempfile::tempdir().unwrap();
        let finish = page
            .view
            .surfaces
            .writer
            .intercept(dir.path().canonicalize().unwrap());
        send(&mut page, Input::Tick);
        finish(false);
        send(&mut page, Input::Tick);
        assert_eq!(page.host.text("result").unwrap(), "IndexSizeError");
    }

    #[cfg(feature = "canvas-capture")]
    #[test]
    fn capture_after_an_edit_returns_only_to_its_mount() {
        let (mut page, outputs) = mount(
            r#"component App:
  state level = 0.4
  state result = "waiting"
  action save(text: string):
    level = 0.75
    captureScreenshot("meter", text, clip=DOMRect(x=16, y=3, width=20, height=10))
  action saved(e: FrameCapture):
    result = e.error == "" && e.width == 40 && e.height == 20 ? e.path : e.error
  view:
    column:
      canvas id="meter" surface=meter(level=level) message=save capture=saved width=60 height=20 aria-label="Level"
      text result id="result"
"#,
        );
        let live = &page.view.surfaces.live[0];
        let (node, generation) = (live.node, live.generation);
        let message = live.inbox.message("app:/tmp/meter.png".into());
        outputs[0].say(Said::Message(message));
        let dir = tempfile::tempdir().unwrap();
        let finish = page
            .view
            .surfaces
            .writer
            .intercept(dir.path().canonicalize().unwrap());
        send(&mut page, Input::Tick);
        let inputs = page.view.surfaces.live[0].inbox.inputs();
        assert!(
            matches!(inputs.as_slice(), [Pass::Args(before), Pass::Show(true), Pass::Args(after)] if before != after)
        );
        page.host
            .surface_engine()
            .surface_capture(node, generation.wrapping_add(1), "stale", [1, 1], "", "")
            .unwrap();
        page.host.settle().unwrap();
        send(&mut page, Input::Tick);
        assert_eq!(page.host.text("result").unwrap(), "waiting");
        finish(true);
        let file = std::fs::File::open(dir.path().join("tmp/meter.png")).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; 40 * 20 * 4];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (40, 20));
        for (i, pixel) in pixels.chunks_exact(4).enumerate() {
            assert_eq!(
                pixel,
                [
                    if i % 40 < 28 { 10 } else { 20 },
                    if i / 40 < 14 { 30 } else { 40 },
                    0,
                    255
                ]
            );
        }
        send(&mut page, Input::Tick);
        assert_eq!(page.host.text("result").unwrap(), "app:/tmp/meter.png");
        let denied = page.view.surfaces.live[0]
            .inbox
            .message("app:/data/meter.png".into());
        outputs[0].say(Said::Message(denied));
        send(&mut page, Input::Tick);
        finish(false);
        send(&mut page, Input::Tick);
        assert_eq!(page.host.text("result").unwrap(), "NotAllowedError");
    }

    #[test]
    fn sampled_wheel_goes_to_the_surface_or_scrolls_the_page() {
        let (mut page, _) = mount(
            r#"component App:
  view:
    scroll height=80:
      canvas surface=first() aria-label="First" touch-action="pan-x" width=60 height=20
      canvas surface=second() aria-label="Second" touch-action="pan-y" width=60 height=20
      box height=200
"#,
        );
        for live in &page.view.surfaces.live {
            live.inbox.inputs();
        }
        for (y, offset) in [(5, 0.), (25, 12.)] {
            let turn = page.targets().capture(Input::Wheel(5, y, 12.));
            let event = page.sample(turn, &mut None, || None).unwrap();
            page.composed(event, None, |frame, batch, _| Ok((frame, batch)))
                .unwrap();
            assert_eq!(page.host.presented().unwrap().scrollers[0].offset, offset);
        }
        let lives = &page.view.surfaces.live;
        assert!(
            matches!(lives[0].inbox.inputs().as_slice(), [Pass::Point(p)] if p.kind == 1 && p.delta == [0., 12.])
        );
        assert!(lives[1].inbox.inputs().is_empty());
    }

    #[test]
    fn records_update_the_page_and_a_refusal_keeps_the_last_value() {
        let (mut page, outputs) = mount(
            r#"type Seen = { level: number }
component App:
  resource seen = exactSurface("meter") as shape Seen
  view:
    column:
      canvas surface=meter() width=60 height=20
      text `Level ${seen.level}` testId="seen"
"#,
        );
        outputs[0].say(Said::Record(r#"{"level":42}"#.into()));
        send(&mut page, Input::Tick);
        assert_eq!(page.host.text("seen").as_deref(), Some("Level 42"));
        outputs[0].say(Said::Record(r#"{"level":"wrong"}"#.into()));
        let mut log = Vec::new();
        page.view.surfaces.drain(&mut page.host, &mut log).unwrap();
        assert_eq!(page.host.text("seen").as_deref(), Some("Level 42"));
        assert_eq!(
            String::from_utf8(log).unwrap().trim(),
            "exact: surface meter: The record does not have the shape that exactSurface reads."
        );
    }

    #[test]
    fn control_tab_leaves_the_terminal_in_either_direction() {
        let (mut page, _) = mount(
            r#"component App:
  view:
    column:
      button "Before" height=20 testId="before"
      canvas surface=term() width=60 height=20
      button "After" height=20 testId="after"
"#,
        );
        let node = page.view.surfaces.live[0].node;
        for (shift, target) in [(false, "after"), (true, "before")] {
            send(&mut page, Input::Down(5, 25));
            send(&mut page, Input::Up(5, 25));
            let mut held = crate::Held {
                shift,
                ..Default::default()
            };
            send(&mut page, key_down("Tab"));
            send(&mut page, Input::Stroke("Tab", held, false));
            assert_eq!(page.host.focus(), Some(node));
            held.control = true;
            send(&mut page, Input::Stroke("Tab", held, false));
            assert_eq!(page.host.focus(), Some(page.host.find(target).unwrap()));
            let live = &page.view.surfaces.live[0];
            assert!(!live.focused);
            assert!(matches!(
                live.inbox.inputs().as_slice(),
                [
                    ..,
                    Pass::Key(Key {
                        code: "Tab",
                        down: true,
                        ..
                    }),
                    Pass::Key(Key {
                        code: "Tab",
                        down: false,
                        ..
                    }),
                    Pass::Focus(false)
                ]
            ));
        }
    }

    #[test]
    fn a_failed_canvas_releases_the_press_and_cannot_take_focus_again() {
        let (mut page, outputs) = mount(
            r#"component App:
  view:
    column:
      canvas surface=term() width=60 height=20 tabindex=0
      button "Next" testId="next"
"#,
        );
        send(&mut page, Input::Down(5, 5));
        let node = page.view.surfaces.live[0].node;
        assert_eq!(page.host.focus(), Some(node));
        send(&mut page, key_down("KeyA"));
        outputs[0].say(Said::Failed("device lost".into()));
        for input in [
            Input::Tick,
            Input::Down(5, 5),
            Input::Stroke("Tab", Default::default(), false),
            key_down("KeyB"),
        ] {
            send(&mut page, input);
            let live = &page.view.surfaces.live[0];
            assert_ne!(page.host.focus(), Some(node));
            assert!(!live.focused && !live.captured && live.keys.is_empty() && live.last.is_none());
            assert!(live.inbox.inputs().is_empty());
        }
        assert_eq!(page.host.focus(), Some(page.host.find("next").unwrap()));
    }

    #[test]
    fn the_drawer_and_page_hear_the_same_press_and_key() {
        let (mut page, _) = mount(
            r#"component App:
  state log = ""
  action hear(key: string):
    log = `${log}${key}`
  action down(e: PointerEvent):
    log = `${log}d`
  action moved(e: PointerEvent):
    log = `${log}m`
  action up(e: PointerEvent):
    log = `${log}u`
  view:
    column:
      canvas surface=term() width=60 height=20 aria-label="Surface" keydown=hear pointerdown=down pointermove=moved pointerup=up
      text log testId="log"
"#,
        );
        let held = crate::Held::default();
        for input in [
            Input::MouseDown(5, 5, held),
            Input::MouseMove(6, 6, held, crate::Button::Down),
            Input::MouseUp(6, 6, held),
            key_down("KeyA"),
            #[cfg(feature = "tray")]
            Input::Typed('a', held, false),
            #[cfg(not(feature = "tray"))]
            Input::Stroke("a", held, false),
            key_up("KeyA"),
        ] {
            send(&mut page, input);
        }
        let inputs = page.view.surfaces.live[0].inbox.inputs();
        let [.., Pass::Point(down), Pass::Point(moved), Pass::Point(up), Pass::Key(Key { down: true, .. }), Pass::Key(Key { down: false, .. })] =
            inputs.as_slice()
        else {
            panic!("expected the drawer's pointer and key events, got {inputs:?}");
        };
        assert_eq!((down.phase, moved.phase, up.phase), (0, 1, 2));
        assert_eq!(page.host.text("log").as_deref(), Some("dmua"));
    }

    #[test]
    fn a_fifth_canvas_reports_the_limit_without_opening_a_device() {
        let row =
            "      canvas surface=meter() error=failed width=10 height=10 aria-label=\"Meter\"\n";
        let source = format!(
            r#"component App:
  state reason = ""
  action failed(why: string):
    reason = why
  view:
    column:
{}      text reason testId="reason"
"#,
            row.repeat(5)
        );
        let (mut page, _) = mount(&source);
        send(&mut page, Input::Tick);
        assert!(page.host.text("reason").unwrap().contains("At most 4"));
        assert!(page.view.surfaces.live[4].ended);
        send(&mut page, Input::Down(5, 45));
        assert_eq!(page.host.focus(), None);
        assert!(!page.view.surfaces.live[4].captured);
    }

    #[test]
    fn two_canvases_keep_their_pixels_and_input_apart() {
        let (mut page, outputs) = mount(
            r#"component App:
  state level = 1
  action heard(text: string):
    level = 3
    postMessage(text, "second")
  view:
    column:
      canvas surface=first(level=level) message=heard width=32 height=20 aria-label="First"
      canvas surface=second(level=2) width=32 height=20 aria-label="Second"
"#,
        );
        assert_eq!(outputs.len(), 2);
        let draw = |frame, _| Ok(frame);
        outputs[0].picture(1, 1, &[5, 10, 15, 255]);
        outputs[1].picture(1, 1, &[10, 20, 30, 255]);
        page.dispatch(Input::Tick, draw).unwrap();
        let frame = &page.host.presented().unwrap().frame;
        assert_eq!(frame.pixel(5, 5), Some(0xff050a0f));
        assert_eq!(frame.pixel(5, 25), Some(0xff0a141e));
        outputs[1].picture(1, 1, &[40, 50, 60, 255]);
        let tick = page.targets().capture(Input::Tick);
        page.composed(tick, None, |frame, batch, _| Ok((frame, batch)))
            .unwrap();
        let frame = &page.host.presented().unwrap().frame;
        assert_eq!(frame.pixel(5, 5), Some(0xff050a0f));
        assert_eq!(frame.pixel(5, 25), Some(0xff28323c));
        let (code, _) = physical(30 << 16).unwrap();
        assert_eq!(code, "KeyA");
        assert_eq!(physical(0x14b << 16), Some(("ArrowLeft", "ArrowLeft")));
        // The European key beside Shift, two Japanese ones, and F13.
        let codes = [86, 0x73, 0x7d, 0x64].map(|scan| physical(scan << 16).map(|key| key.0));
        let names = [Some("IntlBackslash"), Some("IntlRo"), Some("IntlYen"), None];
        assert_eq!(codes, names);
        for input in [
            Input::Down(5, 25),
            Input::Up(5, 25),
            Input::Wheel(5, 25, 48.),
            key_down(code),
            key_up(code),
        ] {
            page.dispatch(input, draw).unwrap();
        }
        let message = page.view.surfaces.live[0].inbox.message("again".into());
        outputs[0].say(Said::Message(message));
        page.dispatch(Input::Tick, draw).unwrap();
        let lives = &page.view.surfaces.live;
        let first = lives[0].inbox.inputs();
        let second = lives[1].inbox.inputs();
        let [Pass::Args(before), Pass::Show(true), Pass::Args(after)] = first.as_slice() else {
            panic!("the first surface should receive its new arguments, got {first:?}");
        };
        assert_ne!(before, after);
        let [Pass::Args(_), Pass::Show(true), Pass::Focus(true), Pass::Point(down), Pass::Point(up), Pass::Point(wheel), Pass::Key(Key { down: true, .. }), Pass::Key(Key { down: false, .. }), Pass::Message(message)] =
            second.as_slice()
        else {
            panic!("input and the reply should reach the second surface in order, got {second:?}");
        };
        assert_eq!((down.phase, down.at, up.phase), (0, [5., 5.], 2));
        assert_eq!(wheel.delta, [0., 48.]);
        assert_eq!(message, "again");
        page.dispatch(Input::Size(0, 0), draw).unwrap();
        page.dispatch(Input::Size(100, 100), draw).unwrap();
        assert!(matches!(
            page.view.surfaces.live[0].inbox.inputs().as_slice(),
            [Pass::Show(false), Pass::Show(true)]
        ));
        outputs[1].say(Said::Failed("device lost".into()));
        page.dispatch(Input::Tick, draw).unwrap();
        page.dispatch(key_down(code), draw).unwrap();
        assert!(page.view.surfaces.live[1].inbox.inputs().is_empty());
    }
}
