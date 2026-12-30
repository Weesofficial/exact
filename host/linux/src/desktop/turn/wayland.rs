//! The displays of a Wayland compositor, by its `wl_output` globals.
use super::Output;
use std::os::fd::{AsFd, BorrowedFd};
use wayland_client::{
    protocol::{
        wl_output::{self, Mode, WlOutput},
        wl_registry::{self, WlRegistry},
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};

pub(super) struct Server {
    queue: EventQueue<Outputs>,
    outputs: Outputs,
}

#[derive(Default)]
struct Outputs(Vec<Entry>);

struct Entry {
    global: u32,
    proxy: WlOutput,
    /// What the compositor has said since the last `done`, which makes it valid at once.
    next: State,
    shown: Option<Output>,
}

#[derive(Clone, Default)]
struct State {
    name: String,
    transform: u32,
    /// The size before the turn.
    size: (i32, i32),
}

impl State {
    fn output(&self) -> Output {
        let (width, height) = self.size;
        // The transforms from 4 on are the same turns of a mirrored picture.
        let size = match self.transform % 2 {
            0 => (width, height),
            _ => (height, width),
        };
        Output::new(self.name.clone(), self.transform, size)
    }
}

impl Server {
    pub fn open() -> Option<Self> {
        Self::ask(Connection::connect_to_env().ok()?)
    }

    fn ask(connection: Connection) -> Option<Self> {
        let mut queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut outputs = Outputs::default();
        // The first round names the displays and the second describes them.
        queue.roundtrip(&mut outputs).ok()?;
        queue.roundtrip(&mut outputs).ok()?;
        Some(Self { queue, outputs })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.queue.as_fd()
    }

    pub fn outputs(&mut self) -> Option<Vec<Output>> {
        self.queue.dispatch_pending(&mut self.outputs).ok()?;
        if let Some(events) = self.queue.prepare_read() {
            match events.read() {
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                read => {
                    read.ok()?;
                }
            }
        }
        self.queue.dispatch_pending(&mut self.outputs).ok()?;
        self.queue.flush().ok()?;
        let shown = self.outputs.0.iter().filter_map(|o| o.shown.clone());
        Some(shown.collect())
    }
}

impl Dispatch<WlRegistry, ()> for Outputs {
    fn event(
        outputs: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name: global,
                interface,
                version,
            } if interface == "wl_output" => outputs.0.push(Entry {
                global,
                // Version 4 names the connector.
                proxy: registry.bind(global, version.min(4), queue, ()),
                next: State::default(),
                shown: None,
            }),
            wl_registry::Event::GlobalRemove { name } => {
                outputs.0.retain(|output| {
                    let stays = output.global != name;
                    if !stays && output.proxy.version() >= 3 {
                        output.proxy.release();
                    }
                    stays
                });
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for Outputs {
    fn event(
        outputs: &mut Self,
        proxy: &WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = outputs.0.iter_mut().find(|o| o.proxy == *proxy) else {
            return;
        };
        match event {
            wl_output::Event::Geometry { transform, .. } => {
                output.next.transform = transform.into();
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(Mode::Current) => output.next.size = (width, height),
            wl_output::Event::Name { name } => output.next.name = name,
            wl_output::Event::Done => output.shown = Some(output.next.output()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_plan::orientation::{screen_angle, screen_type};
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
        sync::mpsc::{self, Sender},
        time::Duration,
    };
    use wl_output::Transform::*;

    #[test]
    fn each_transform_has_its_position() {
        let read = |transform: wl_output::Transform, size| {
            let output = State {
                transform: transform.into(),
                size,
                ..State::default()
            };
            let screen = output.output().screen;
            (screen_type(screen), screen_angle(screen))
        };
        let turns = [
            [Normal, Flipped],
            [_90, Flipped90],
            [_180, Flipped180],
            [_270, Flipped270],
        ];
        let wide = [
            ("landscape-primary", 0),
            ("portrait-secondary", 270),
            ("landscape-secondary", 180),
            ("portrait-primary", 90),
        ];
        let tall = [
            ("portrait-primary", 0),
            ("landscape-secondary", 270),
            ("portrait-secondary", 180),
            ("landscape-primary", 90),
        ];
        for (i, turn) in turns.into_iter().enumerate() {
            for transform in turn {
                assert_eq!(read(transform, (1920, 1080)), wide[i], "{transform:?}");
                assert_eq!(read(transform, (1080, 1920)), tall[i], "{transform:?}");
            }
        }
    }

    /// Send one event of a compositor.
    fn event(mut to: &UnixStream, object: u32, opcode: u32, words: &[u32]) {
        let size = 8 + 4 * words.len() as u32;
        let words = [&[object, size << 16 | opcode], words].concat();
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        to.write_all(&bytes).unwrap();
    }

    /// Describe an output of 1920 by 1080 pixels.
    fn describe(to: &UnixStream, output: u32, transform: wl_output::Transform) {
        // Two empty strings name the maker and the model.
        let geometry = [0, 0, 0, 0, 0, 1, 0, 1, 0, transform.into()];
        event(to, output, 0, &geometry);
        event(to, output, 1, &[Mode::Current.bits(), 1920, 1080, 60_000]);
        event(to, output, 2, &[]);
    }

    /// Answer as a compositor with two outputs of version 3, which have no names. `heard` gets the
    /// objects that the client makes and releases.
    fn compositor(mut client: UnixStream, heard: Sender<(&'static str, u32)>) {
        let mut registry = 0;
        let mut header = [0; 8];
        while client.read_exact(&mut header).is_ok() {
            let word = |bytes: &[u8]| u32::from_ne_bytes(bytes.try_into().unwrap());
            let (object, size) = (word(&header[..4]), word(&header[4..]));
            let mut body = vec![0; (size >> 16) as usize - 8];
            client.read_exact(&mut body).unwrap();
            // The last argument of each request that makes an object is its id.
            let made = body.chunks(4).next_back().map_or(0, word);
            match (object, size & 0xffff) {
                (1, 0) => event(&client, made, 0, &[0]),
                (1, 1) => {
                    registry = made;
                    heard.send(("registry", made)).unwrap();
                    let name = *b"wl_output\0\0\0";
                    let name = [0, 4, 8].map(|at| word(&name[at..at + 4]));
                    for global in [1, 2] {
                        let [a, b, c] = name;
                        event(&client, registry, 0, &[global, 10, a, b, c, 3]);
                    }
                }
                (to, 0) if to == registry => {
                    heard.send(("output", made)).unwrap();
                    describe(&client, made, Normal);
                }
                (output, 0) => heard.send(("released", output)).unwrap(),
                request => panic!("{request:?}"),
            }
        }
    }

    #[test]
    fn outputs_turn_and_leave_while_the_app_runs() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let client = theirs.try_clone().unwrap();
        let (send, heard) = mpsc::channel();
        let thread = std::thread::spawn(move || compositor(client, send));
        let next = || heard.recv_timeout(Duration::from_secs(10)).unwrap();

        let mut server = Server::ask(Connection::from_socket(ours).unwrap()).unwrap();
        let (registry, first, second) = (next(), next(), next());
        assert_eq!(
            [registry.0, first.0, second.0],
            ["registry", "output", "output"]
        );
        let mut read = || {
            let outputs = server.outputs().unwrap();
            let read = |o: &Output| (screen_type(o.screen), screen_angle(o.screen));
            outputs.iter().map(read).collect::<Vec<_>>()
        };
        let still = ("landscape-primary", 0);
        assert_eq!(read(), [still, still]);
        describe(&theirs, second.1, _90);
        assert_eq!(read(), [still, ("portrait-secondary", 270)]);
        event(&theirs, registry.1, 1, &[1]);
        assert_eq!(read(), [("portrait-secondary", 270)]);
        assert_eq!(next(), ("released", first.1));
        drop(server);
        thread.join().unwrap();
    }
}
