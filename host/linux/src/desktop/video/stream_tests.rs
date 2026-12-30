//! Plays HLS streams from a server on this computer and reads what the player asks it for. Each
//! segment is two seconds of blue at one resolution, and the smaller rendition is listed first.
use super::{
    player::{Player, Said},
    stream::{best, Room},
    tests::{number, part, NUMBERS},
};
use exact_core_engine::VideoFacts;
use exact_plan::EventKind::{self, *};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::{
        mpsc::{channel, Receiver},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const SMALL: &str =
    "#EXT-X-STREAM-INF:CODECS=\"avc1.42c01e,mp4a.40.2\",BANDWIDTH=900000,RESOLUTION=640x360\n360.m3u8\n";
const LARGE: &str = "#EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080\n1080.m3u8\n";
const WHOLE: [f64; 2] = [0., f64::INFINITY];

fn segment(height: u32) -> Vec<u8> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apple/tool/tests/video");
    let file = format!("{folder}/{height}.ts.gz");
    let out = Command::new("gzip").args(["-dc", &file]).output().unwrap();
    assert!(out.status.success());
    out.stdout
}

struct Server {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Serves streams of `segments` segments. Below `/slow`, the large ones come slower than they
    /// play. Below `/late`, the fourth one comes after the others have played. Below
    /// `/second`, a player gets segments only once it has asked for the master twice. Below `/turned`, the
    /// large rendition is listed first. Below `/broken`, the fourth segment and the ones after it are missing.
    /// Below `/long`, the master is over 128 KiB.
    fn open(segments: usize) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let files = Arc::new([segment(360), segment(1080)]);
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let (log, files) = (log.clone(), files.clone());
                std::thread::spawn(move || answer(socket.unwrap(), segments, &log, &*files));
            }
        });
        Self { address, asked }
    }

    /// The heights of the segments that the player has asked for, in order.
    fn heights(&self) -> Vec<u32> {
        let asked = self.asked.lock().unwrap();
        let heights = asked.iter().filter_map(|path| {
            let file = path.rsplit('/').next()?.strip_suffix(".ts")?;
            file.split('-').next()?.parse().ok()
        });
        heights.collect()
    }
}

fn answer(socket: TcpStream, segments: usize, log: &Mutex<Vec<String>>, files: &[Vec<u8>; 2]) {
    let mut lines = BufReader::new(&socket).lines().map_while(Result::ok);
    let Some(path) = lines
        .next()
        .and_then(|line| Some(line.split(' ').nth(1)?.to_owned()))
    else {
        return;
    };
    let headers: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
    let from = headers.iter().find_map(|line| {
        let line = line.to_ascii_lowercase();
        let (from, _) = line.strip_prefix("range: bytes=")?.split_once('-')?;
        from.parse::<usize>().ok()
    });
    let masters = {
        let mut log = log.lock().unwrap();
        log.push(path.clone());
        log.iter().filter(|p| p.ends_with("master.m3u8")).count()
    };
    let file = path.rsplit('/').next().unwrap();
    let height = file.split(['-', '.']).next().unwrap();
    let (kind, body) = if file == "master.m3u8" {
        let order = match path.starts_with("/turned/") {
            true => [LARGE, SMALL],
            false => [SMALL, LARGE],
        };
        let comment = match path.starts_with("/long/") {
            true => format!("# {}\n", "-".repeat(128 << 10)),
            false => String::new(),
        };
        let master = format!("#EXTM3U\n{}{comment}", order.concat());
        ("application/vnd.apple.mpegurl", master.into_bytes())
    } else if file.ends_with(".m3u8") {
        let mut list = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:2\n");
        for n in 0..segments {
            list += &format!("#EXT-X-DISCONTINUITY\n#EXTINF:2,\n{height}-{n}.ts\n");
        }
        list += "#EXT-X-ENDLIST\n";
        ("application/vnd.apple.mpegurl", list.into_bytes())
    } else if file.ends_with(".ts")
        && (masters > 1 || !path.starts_with("/second/"))
        && !(path.starts_with("/broken/")
            && ["-0.ts", "-1.ts", "-2.ts"]
                .iter()
                .all(|n| !file.ends_with(n)))
    {
        let file = &files[usize::from(height == "1080")];
        ("video/mp2t", file.clone())
    } else if file == "numbers.mp4" {
        ("video/mp4", std::fs::read(NUMBERS).unwrap())
    } else {
        if path.starts_with("/broken/") {
            // The player asks four times, and has to play before it gives up.
            std::thread::sleep(Duration::from_secs(1));
        }
        let _ = write!(
            &socket,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    };
    let status = match from {
        Some(from) => format!(
            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
            body.len() - 1,
            body.len()
        ),
        None => "200 OK".into(),
    };
    let body = &body[from.unwrap_or(0)..];
    let _ = write!(
        &socket,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if path.starts_with("/late/") && path.ends_with("-3.ts") {
        std::thread::sleep(Duration::from_secs(8));
    }
    // A segment that comes at once can fail in GStreamer (`RETRIES` in the player).
    let wait = Duration::from_millis(match path.starts_with("/slow/1080-") {
        true => 250,
        false => 10,
    });
    for piece in body.chunks(body.len().div_ceil(16)) {
        std::thread::sleep(wait);
        if (&socket).write_all(piece).is_err() {
            return;
        }
    }
}

struct Stream {
    player: Player,
    said: Receiver<Said>,
    events: Vec<(EventKind, Option<f64>)>,
    /// The sizes of the pictures, without repeats.
    sizes: Vec<(i32, i32)>,
    /// The numbers of the pictures, if the file is `numbers.mp4`.
    numbers: Vec<i32>,
}

impl Stream {
    fn open(uri: String, room: Option<(u32, u32)>, facts: VideoFacts) -> Self {
        let (tx, said) = channel();
        let room = room.map(|size| Room { size, cover: false });
        let player = Player::open(uri, room, facts, move |said| drop(tx.send(said)));
        Self {
            player,
            said,
            events: Vec::new(),
            sizes: Vec::new(),
            numbers: Vec::new(),
        }
    }

    fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !ready(self) {
            let left = Duration::from_secs(30).saturating_sub(start.elapsed());
            match self.said.recv_timeout(left) {
                Ok(Said::Event(kind, time)) => self.events.push((kind, time)),
                Ok(Said::Picture(picture)) => {
                    self.numbers.push(number(&picture));
                    if self.sizes.last() != Some(&picture.size) {
                        self.sizes.push(picture.size);
                    }
                }
                Err(_) => panic!("no {what}: {:?} {:?}", self.sizes, self.events),
            }
        }
    }

    fn heard(&self, kind: EventKind) -> usize {
        self.events.iter().filter(|event| event.0 == kind).count()
    }

    fn story(&self) -> Vec<EventKind> {
        let events = self.events.iter().map(|event| event.0);
        events
            .filter(|kind| !matches!(kind, Timeupdate | Durationchange))
            .collect()
    }
}

#[test]
fn seeded_a_stream_starts_at_the_sharpest_rendition_that_fits() {
    let full = Some((1920, 1080));
    std::thread::scope(|all| {
        for (list, room, height) in [
            ("plain", None, 360),
            ("plain", full, 1080),
            ("turned", None, 1080),
            ("turned", Some((1919, 1080)), 360),
            // The smallest one, if none fits.
            ("turned", Some((200, 100)), 360),
            // A box without a size makes no choice.
            ("turned", Some((0, 0)), 1080),
            // A master over the limit keeps the ordinary start.
            ("long", full, 360),
        ] {
            all.spawn(move || {
                let server = Server::open(2);
                let master = format!("{}/{list}/master.m3u8", server.address);
                let mut stream = Stream::open(master, room, part(WHOLE[0], WHOLE[1]));
                stream.until("end", |s| s.heard(Ended) > 0);
                // One request for each segment, so nothing loaded the first one again.
                let heights = server.heights();
                assert_eq!((heights[0], heights.len()), (height, 2), "{list} {room:?}");
                assert_eq!(stream.sizes[0].1, height as i32);
                assert_eq!(stream.story(), [Play, Playing, Pause, Ended]);
                assert!(stream.events.contains(&(Durationchange, Some(4.))));
                let asked = server.asked.lock().unwrap();
                let masters = asked.iter().filter(|path| path.ends_with("master.m3u8"));
                assert_eq!(masters.count(), 1, "{asked:?}");
            });
        }
    });
}

#[test]
fn seeded_a_stream_that_starts_sharp_still_goes_down_on_a_slow_connection() {
    let server = Server::open(3);
    let master = format!("{}/slow/master.m3u8", server.address);
    let mut stream = Stream::open(master, Some((1920, 1080)), part(WHOLE[0], WHOLE[1]));
    stream.until("end", |s| s.heard(Ended) > 0);
    // It can go up again when a small segment comes fast.
    assert_eq!(server.heights()[..2], [1080, 360]);
    assert_eq!(stream.sizes[..2], [(1920, 1080), (640, 360)]);
    assert_eq!(stream.story().last(), Some(&Ended));
    let last = stream.events.iter().rfind(|event| event.0 == Timeupdate);
    assert_eq!(last, Some(&(Timeupdate, Some(6.))));
}

/// The demuxer fails here for want of a segment. In a stream of one segment it can fail by itself.
#[test]
fn seeded_a_stream_that_fails_before_it_plays_is_opened_again() {
    let server = Server::open(1);
    let master = format!("{}/second/master.m3u8", server.address);
    let mut stream = Stream::open(master, Some((1920, 1080)), part(WHOLE[0], WHOLE[1]));
    stream.until("end", |s| s.heard(Ended) > 0);
    assert_eq!(stream.story(), [Play, Playing, Pause, Ended]);
    assert_eq!(stream.sizes, [(1920, 1080)]);
}

#[test]
fn seeded_a_stream_waits_for_its_data_and_goes_on() {
    // The player starts once it has about three seconds.
    let server = Server::open(4);
    let master = format!("{}/late/master.m3u8", server.address);
    let mut stream = Stream::open(master, None, part(WHOLE[0], WHOLE[1]));
    stream.until("end", |s| s.heard(Ended) > 0);
    assert_eq!(stream.story(), [Play, Playing, Playing, Pause, Ended]);
    let last = stream.events.iter().rfind(|event| event.0 == Timeupdate);
    assert_eq!(last, Some(&(Timeupdate, Some(8.))));
}

#[test]
fn seeded_a_stream_repeats_a_part_and_goes_to_the_next() {
    let server = Server::open(2);
    let master = format!("{}/plain/master.m3u8", server.address);
    let mut facts = part(0.5, 1.);
    facts.repeats = true;
    let mut stream = Stream::open(master, None, facts);
    let rounds = |s: &Stream| {
        let times = s.events.iter().filter(|event| event.0 == Timeupdate);
        let times: Vec<_> = times.map(|event| event.1.unwrap()).collect();
        assert!(
            times.iter().all(|time| (0.5..=1.).contains(time)),
            "{times:?}"
        );
        times.windows(2).filter(|pair| pair[1] < pair[0]).count()
    };
    stream.until("third round", |s| rounds(s) > 1);
    assert_eq!(stream.heard(Ended), 0);
    // Each round loads its part again.
    assert!(stream.heard(Playing) > 1, "{:?}", stream.events);
    stream.player.follow(part(3., 3.5));
    stream.until("end", |s| s.heard(Ended) > 1);
    let last = stream.events.iter().rfind(|event| event.0 == Timeupdate);
    assert_eq!(last, Some(&(Timeupdate, Some(3.5))));
}

#[test]
fn seeded_a_stream_that_the_server_lacks_fails_once() {
    let server = Server::open(1);
    let missing = format!("{}/plain/none", server.address);
    let mut stream = Stream::open(missing, None, part(WHOLE[0], WHOLE[1]));
    stream.until("error", |s| s.heard(Error) > 0);
    assert_eq!(stream.story(), [Error]);
}

#[test]
fn seeded_a_stream_that_fails_while_it_plays_stops_and_says_so_once() {
    let server = Server::open(6);
    let master = format!("{}/broken/master.m3u8", server.address);
    let mut stream = Stream::open(master, None, part(WHOLE[0], WHOLE[1]));
    stream.until("error", |s| s.heard(Error) > 0);
    // Whatever else the failed pipeline has reported is heard by now.
    std::thread::sleep(Duration::from_secs(2));
    while let Ok(said) = stream.said.try_recv() {
        if let Said::Event(kind, time) = said {
            stream.events.push((kind, time));
        }
    }
    assert_eq!(stream.story(), [Play, Playing, Error]);
}

#[test]
fn seeded_a_file_from_the_web_shows_only_what_the_app_asks_for_while_it_opens() {
    let server = Server::open(1);
    let file = format!("{}/numbers.mp4", server.address);
    for moves in [false, true] {
        let mut stream = Stream::open(file.clone(), None, part(WHOLE[0], WHOLE[1]));
        let first = match moves {
            true => {
                stream.player.seek(3.);
                3
            }
            false => {
                stream.player.follow(part(1., 2.));
                1
            }
        };
        stream.until("end", |s| s.heard(Ended) > 0);
        assert_eq!(stream.story(), [Play, Playing, Pause, Ended]);
        assert_eq!(stream.numbers[0], first * 30, "{:?}", stream.numbers);
        let mut times = stream.events.iter().filter(|event| event.0 == Timeupdate);
        let end = f64::from(first) + 1.;
        assert!(times.all(|event| (f64::from(first)..=end).contains(&event.1.unwrap())));
    }
}

#[test]
fn seeded_a_picture_that_covers_its_box_needs_one_side_that_fits() {
    let master = format!("#EXTM3U\n{SMALL}{LARGE}").replace('\n', "\r\n");
    let choice = |size, cover| best(&master, Room { size, cover });
    assert_eq!(choice((1080, 1080), false), Some(900_000));
    assert_eq!(choice((1080, 1080), true), Some(6_000_000));
    assert_eq!(choice((1079, 1079), true), Some(900_000));
    assert_eq!(
        best(
            "#EXTM3U\n#EXTINF:2,\n1.ts\n",
            Room {
                size: (9, 9),
                cover: false
            }
        ),
        None
    );
}
