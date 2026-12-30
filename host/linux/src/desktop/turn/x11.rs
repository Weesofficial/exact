//! The displays of an X server, by its RandR extension.
use super::Output;
use std::os::fd::{AsFd, BorrowedFd};
use x11rb::{
    connection::Connection,
    errors::ReplyError,
    protocol::randr::{ConnectionExt, NotifyMask, Rotation, SetConfig},
    rust_connection::RustConnection,
};

pub(super) struct Server {
    pub(super) connection: RustConnection,
    pub(super) root: u32,
    /// The last complete answer.
    known: Vec<Output>,
}

/// Quarter turns of the picture counterclockwise. A mirrored picture keeps its turn.
fn quarters(rotation: Rotation) -> u32 {
    let turns = [Rotation::ROTATE90, Rotation::ROTATE180, Rotation::ROTATE270];
    let turn = turns.iter().position(|turn| rotation.contains(*turn));
    turn.map_or(0, |i| i as u32 + 1)
}

impl Server {
    pub fn open(name: &str) -> Option<Self> {
        let (connection, screen) = RustConnection::connect(Some(name)).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        // The server sends no event of version 1.2 to a client that did not name a version.
        connection.randr_query_version(1, 3).ok()?.reply().ok()?;
        let changes =
            NotifyMask::SCREEN_CHANGE | NotifyMask::CRTC_CHANGE | NotifyMask::OUTPUT_CHANGE;
        let selected = connection.randr_select_input(root, changes).ok()?;
        selected.check().ok()?;
        Some(Self {
            connection,
            root,
            known: Vec::new(),
        })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.connection.stream().as_fd()
    }

    pub fn outputs(&mut self) -> Option<Vec<Output>> {
        let mut failures = 0;
        loop {
            while self.connection.poll_for_event().ok()?.is_some() {}
            match self.read() {
                Ok(Some(outputs)) => self.known = outputs,
                Err(ReplyError::ConnectionError(_)) => return None,
                // The displays changed between the questions. A later event asks again.
                Ok(None) | Err(ReplyError::X11Error(_)) => {
                    failures += 1;
                    if failures < 3 {
                        continue;
                    }
                }
            }
            // An event that arrived among the replies is no longer on the socket.
            if self.connection.poll_for_event().ok()?.is_none() {
                return Some(self.known.clone());
            }
        }
    }

    /// The displays that are on; none if they changed since the server listed them.
    fn read(&self) -> Result<Option<Vec<Output>>, ReplyError> {
        let server = &self.connection;
        let all = server.randr_get_screen_resources_current(self.root)?;
        let all = all.reply()?;
        let mut outputs = Vec::new();
        for id in all.crtcs {
            let lit = server.randr_get_crtc_info(id, all.config_timestamp)?;
            let lit = lit.reply()?;
            if lit.status != SetConfig::SUCCESS {
                return Ok(None);
            }
            if lit.mode == 0 || lit.width == 0 || lit.height == 0 {
                continue;
            }
            let size = (lit.width.into(), lit.height.into());
            for output in lit.outputs {
                let info = server.randr_get_output_info(output, all.config_timestamp)?;
                let info = info.reply()?;
                if info.status != SetConfig::SUCCESS {
                    return Ok(None);
                }
                let name = String::from_utf8_lossy(&info.name).into_owned();
                outputs.push(Output {
                    area: [lit.x.into(), lit.y.into(), size.0, size.1],
                    ..Output::new(name, quarters(lit.rotation), size)
                });
            }
        }
        Ok(Some(outputs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_plan::orientation;
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
        sync::mpsc,
    };
    use x11rb::{
        protocol::{
            randr::{
                GetCrtcInfoReply, GetOutputInfoReply, GetScreenResourcesCurrentReply,
                GET_CRTC_INFO_REQUEST, GET_OUTPUT_INFO_REQUEST,
                GET_SCREEN_RESOURCES_CURRENT_REQUEST,
            },
            xproto::{QueryExtensionReply, Setup, QUERY_EXTENSION_REQUEST},
        },
        rust_connection::DefaultStream,
        x11_utils::Serialize,
    };

    const RANDR: u8 = 140;

    /// What a server says of its second display.
    #[derive(Clone, Copy)]
    enum Second {
        On,
        Off,
        /// The display went away after the server listed it.
        Gone,
        /// The answer belongs to an older arrangement of the displays.
        Late,
    }

    /// Answer as a server with two displays side by side. The second is turned by 180 degrees.
    /// Each question about it takes the next of `answers`.
    fn serve(mut client: UnixStream, answers: mpsc::Receiver<Second>) {
        let mut header = [0; 4];
        let mut sequence = 0u16;
        while client.read_exact(&mut header).is_ok() {
            sequence += 1;
            let words = u16::from_ne_bytes([header[2], header[3]]);
            let mut body = vec![0; usize::from(words) * 4 - 4];
            client.read_exact(&mut body).unwrap();
            let display = || u32::from_ne_bytes(body[..4].try_into().unwrap());
            let answer = match (header[0], header[1]) {
                (QUERY_EXTENSION_REQUEST, _) => QueryExtensionReply {
                    sequence,
                    present: true,
                    major_opcode: RANDR,
                    first_event: 90,
                    first_error: 150,
                    ..Default::default()
                }
                .serialize()
                .to_vec(),
                (RANDR, GET_SCREEN_RESOURCES_CURRENT_REQUEST) => GetScreenResourcesCurrentReply {
                    sequence,
                    crtcs: vec![1, 2],
                    ..Default::default()
                }
                .serialize(),
                (RANDR, GET_CRTC_INFO_REQUEST) => {
                    let id = display();
                    let state = match id {
                        1 => Second::On,
                        _ => answers.recv().unwrap(),
                    };
                    let (width, height) = match state {
                        Second::Off => (0, 0),
                        _ => (1920, 1080),
                    };
                    let reply = GetCrtcInfoReply {
                        sequence,
                        status: match state {
                            Second::Late => SetConfig::INVALID_CONFIG_TIME,
                            _ => SetConfig::SUCCESS,
                        },
                        x: if id == 1 { 0 } else { 1920 },
                        width,
                        height,
                        mode: width.into(),
                        rotation: [Rotation::ROTATE0, Rotation::ROTATE180][id as usize - 1],
                        outputs: vec![id],
                        ..Default::default()
                    };
                    match state {
                        Second::Gone => {
                            let mut error = [0; 32];
                            error[1] = 151;
                            error[2..4].copy_from_slice(&sequence.to_ne_bytes());
                            error.to_vec()
                        }
                        _ => reply.serialize(),
                    }
                }
                (RANDR, GET_OUTPUT_INFO_REQUEST) => GetOutputInfoReply {
                    sequence,
                    name: format!("DP-{}", display()).into_bytes(),
                    ..Default::default()
                }
                .serialize(),
                request => panic!("{request:?}"),
            };
            // A reply has at least 32 bytes and says how many words follow those.
            let mut answer = answer;
            answer.resize(answer.len().max(32).next_multiple_of(4), 0);
            if answer[0] == 1 {
                let more = (answer.len() as u32 - 32) / 4;
                answer[4..8].copy_from_slice(&more.to_ne_bytes());
            }
            client.write_all(&answer).unwrap();
        }
    }

    #[test]
    fn a_question_that_fails_keeps_the_last_answer() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let hang_up = theirs.try_clone().unwrap();
        let (next, answers) = mpsc::channel();
        let thread = std::thread::spawn(move || serve(theirs, answers));
        let setup = Setup {
            resource_id_mask: 0xffff,
            maximum_request_length: u16::MAX,
            ..Default::default()
        };
        let (stream, _) = DefaultStream::from_unix_stream(ours).unwrap();
        let mut server = Server {
            connection: RustConnection::for_connected_stream(stream, setup).unwrap(),
            root: 1,
            known: Vec::new(),
        };
        let mut read = |answers: &[Second]| {
            answers.iter().for_each(|a| next.send(*a).unwrap());
            server.outputs()
        };
        let output = |name: &str, quarters, x| Output {
            name: name.into(),
            screen: orientation::display(quarters, true),
            area: [x, 0, 1920, 1080],
        };
        let one = vec![output("DP-1", 0, 0)];
        let both = vec![output("DP-1", 0, 0), output("DP-2", 2, 1920)];
        assert_eq!(read(&[Second::On]), Some(both.clone()));
        assert_eq!(read(&[Second::Off]), Some(one));
        // The second question succeeds.
        assert_eq!(read(&[Second::Late, Second::On]), Some(both.clone()));
        for lost in [Second::Late, Second::Gone] {
            assert_eq!(read(&[lost; 3]), Some(both.clone()));
        }
        hang_up.shutdown(std::net::Shutdown::Both).unwrap();
        assert_eq!(read(&[]), None);
        thread.join().unwrap();
    }

    #[test]
    fn each_rotation_has_its_turn() {
        let turned = [
            Rotation::ROTATE0,
            Rotation::ROTATE90,
            Rotation::ROTATE180,
            Rotation::ROTATE270,
        ];
        assert_eq!(turned.map(quarters), [0, 1, 2, 3]);
        let mirrored = turned.map(|turn| quarters(turn | Rotation::REFLECT_X));
        assert_eq!(mirrored, [0, 1, 2, 3]);
    }
}
