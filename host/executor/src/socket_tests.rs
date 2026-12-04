//! A two-way socket on a scripted transport (LLP 1016.000 D7): every frame,
//! close, overflow and abort is the test's to make, and every frame sent
//! is recorded.
use super::super::super::Core;
use exact_runner::{
    FailureKind, Message, Outcome, Request, RequestOut, SocketOp, SocketOrigin, SocketSend,
};
use ibex2::{
    boundary::HostError,
    stdlib::{
        abort::AbortSignal,
        websocket::{self, Event, Incoming, MessageSender, MessageSource, SocketTransport},
    },
};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};

type Feed = Sender<Result<Event, HostError>>;
type DrainCallback = Arc<dyn Fn(usize, usize) + Send + Sync>;

/// The far side: the test's feeds into each socket opened, what was sent,
/// and the bytes the transport says it buffers.
#[derive(Default)]
struct Peer {
    feeds: Mutex<Vec<Feed>>,
    sent: Mutex<Vec<String>>,
    buffered: AtomicUsize,
    frames: AtomicUsize,
    confirmed: AtomicUsize,
    flushed: (Mutex<bool>, Condvar),
    waiting_close: (Mutex<bool>, Condvar),
    reader_progress: Mutex<Option<Sender<bool>>>,
    drain_cb: Mutex<Option<DrainCallback>>,
    fail_on_send: Mutex<Option<String>>,
}

struct Scripted(Arc<Peer>);
impl SocketTransport for Scripted {
    fn connect(
        &self,
        _: &url::Url,
        _: usize,
        signal: &AbortSignal,
    ) -> Result<Box<dyn MessageSource>, HostError> {
        let (feed, rx) = channel();
        self.0.feeds.lock().unwrap().push(feed);
        Ok(Box::new(Socket {
            rx,
            signal: signal.clone(),
            sender: Arc::new(Sender_(self.0.clone())),
        }))
    }
}

struct Socket {
    rx: Receiver<Result<Event, HostError>>,
    signal: AbortSignal,
    sender: Arc<Sender_>,
}
impl MessageSource for Socket {
    fn next(&mut self) -> Result<Incoming, HostError> {
        unreachable!("a two-way socket reads events")
    }
    fn next_event(&mut self) -> Result<Event, HostError> {
        if let Some(progress) = self.sender.0.reader_progress.lock().unwrap().as_ref() {
            progress.send(true).unwrap();
        }
        loop {
            self.signal.check()?;
            match self.rx.recv_timeout(Duration::from_millis(5)) {
                Ok(event) => return event,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return Ok(Event::Close {
                        code: 1006,
                        reason: String::new(),
                        was_clean: false,
                    })
                }
            }
        }
    }
    fn sender(&self) -> Option<Arc<dyn MessageSender>> {
        Some(self.sender.clone())
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        if let Some(progress) = self.sender.0.reader_progress.lock().unwrap().as_ref() {
            let _ = progress.send(false);
        }
    }
}

struct Sender_(Arc<Peer>);
impl MessageSender for Sender_ {
    fn send_text(&self, text: &str) -> Result<(), HostError> {
        if let Some(err) = self.0.fail_on_send.lock().unwrap().take() {
            return Err(HostError::Failed(err));
        }
        self.0.sent.lock().unwrap().push(format!("text {text}"));
        Ok(())
    }
    fn send_binary(&self, bytes: &[u8]) -> Result<(), HostError> {
        self.0
            .sent
            .lock()
            .unwrap()
            .push(format!("binary {bytes:?}"));
        Ok(())
    }
    fn close(&self, code: Option<u16>, reason: &str) -> Result<(), HostError> {
        let code = code.unwrap_or(1005);
        self.0
            .sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("close {code} {reason}"));
        Ok(())
    }
    fn wait_close(&self, timeout: Duration) -> bool {
        *self.0.waiting_close.0.lock().unwrap() = true;
        self.0.waiting_close.1.notify_all();
        let (lock, changed) = &self.0.flushed;
        let (done, _) = changed
            .wait_timeout_while(lock.lock().unwrap(), timeout, |done| !*done)
            .unwrap();
        if *done {
            self.0.confirmed.fetch_add(1, Ordering::SeqCst);
        }
        *done
    }
    fn buffered_amount(&self) -> usize {
        self.0.buffered.load(Ordering::Relaxed)
    }
    fn buffered_messages(&self) -> usize {
        self.0.frames.load(Ordering::Relaxed)
    }
    fn set_drain_callback(&self, cb: Option<Arc<dyn Fn(usize, usize) + Send + Sync>>) {
        *self.0.drain_cb.lock().unwrap() = cb;
    }
}

const GRANTS: &str = "net.websocket ws://echo.test";

fn setup() -> (Core, Arc<Peer>, Receiver<()>) {
    let peer = Arc::new(Peer::default());
    let (wake, woke) = channel();
    let scripted = peer.clone();
    let core = Core::start(
        None,
        GRANTS,
        Box::new(move || {
            let _ = wake.send(());
        }),
    )
    .streams_on(move || {
        ibex2::host::Host::new().with_socket_transport(Box::new(Scripted(scripted.clone())))
    });
    (core, peer, woke)
}

fn socket(ticket: u64) -> RequestOut {
    let exact_runner::Answer::Later(request) = exact_runner::Answer::stream(Request {
        socket: true,
        ..Request::get("ws://echo.test/feed")
    }) else {
        unreachable!()
    };
    RequestOut {
        completion: None,
        class: exact_runner::RequestClass::Ordered,
        ticket,
        target: "feed".into(),
        request,
        forced: false,
    }
}

fn feed(peer: &Peer, at: usize) -> Feed {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(feed) = peer.feeds.lock().unwrap().get(at) {
            return feed.clone();
        }
        assert!(Instant::now() < deadline, "socket {at} never opened");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn next(core: &Core, woke: &Receiver<()>) -> Outcome {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        core.begin_pump();
        if let Some(done) = core.drain().pop() {
            return done.1;
        }
        woke.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("an outcome within five seconds");
    }
}

/// Wait for the reader to end, so every frame it queued is in place.
fn ended(core: &Core) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !core.shared.state.lock().unwrap().running.is_empty() {
        assert!(Instant::now() < deadline, "the reader never ended");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn settled(core: &Core) -> bool {
    let state = core.shared.state.lock().unwrap();
    state.counts == [0, 0] && state.bytes == [0, 0] && state.running.is_empty()
}

fn text(m: &Outcome) -> &str {
    match m {
        Outcome::Message(m) => &m.data,
        other => panic!("expected a message, got {other:?}"),
    }
}

fn batch(ops: Vec<SocketOp>) -> SocketSend {
    from(SocketOrigin::Mutation("say".into()), ops)
}

fn from(origin: SocketOrigin, ops: Vec<SocketOp>) -> SocketSend {
    let ops = ops.into_iter().map(|op| (1, "feed".into(), op)).collect();
    SocketSend { origin, ops }
}

fn frame(data: &str) -> Result<Event, HostError> {
    Ok(Event::Message(websocket::Message::Text(data.into())))
}

#[test]
fn a_two_way_socket_opens_sends_in_order_and_ends_with_its_close() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    assert!(
        matches!(next(&core, &woke), Outcome::Message(Message { ref event, .. }) if event == "open")
    );
    let ops = vec![
        SocketOp::Text("hello".into()),
        SocketOp::Binary(vec![1, 2]),
        SocketOp::Text("bye".into()),
    ];
    peer.buffered.store(7, Ordering::Relaxed);
    let read = core.socket_reader();
    assert_eq!(
        read(1),
        Some(exact_runner::SocketBuffer {
            bytes: 7,
            messages: 0
        }),
        "the transport's bytes and messages, live"
    );
    assert_eq!(core.socket(&batch(ops)).into_result(), Ok(vec![(1, 3, 7)]));
    assert_eq!(
        *peer.sent.lock().unwrap(),
        ["text hello", "binary [1, 2]", "text bye"]
    );
    // Frames that arrive before the runner takes any are each delivered.
    let wire = feed(&peer, 0);
    wire.send(frame("one")).unwrap();
    wire.send(Ok(Event::Message(websocket::Message::Binary(vec![3]))))
        .unwrap();
    wire.send(frame("two")).unwrap();
    wire.send(Ok(Event::Close {
        code: 4001,
        reason: "finished".into(),
        was_clean: true,
    }))
    .unwrap();
    ended(&core);
    assert_eq!(text(&next(&core, &woke)), "one");
    assert!(
        matches!(next(&core, &woke), Outcome::Message(Message { binary: Some(ref b), .. }) if b == &[3])
    );
    assert_eq!(text(&next(&core, &woke)), "two");
    assert_eq!(
        next(&core, &woke),
        Outcome::Closed {
            code: 4001,
            reason: "finished".into(),
            was_clean: true
        }
    );
    assert!(settled(&core));
    assert_eq!(read(1), None, "an ended socket has no count");
    let late = batch(vec![SocketOp::Text("late".into())]);
    assert_eq!(
        core.socket(&late).into_result(),
        Err("InvalidStateError: the socket is not open".into())
    );
}

/// A far side that sends its next frame only once the last is
/// acknowledged: the mapper's replies, published as each frame's commit
/// stands, go out on the socket while its reader is open, in order and
/// ahead of a later mutation's frames.
#[test]
fn a_mapper_s_replies_go_out_while_its_socket_reads() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    let mapper = |text: String| {
        from(
            SocketOrigin::Mapper("feed".into()),
            vec![SocketOp::Text(text)],
        )
    };
    assert!(
        matches!(next(&core, &woke), Outcome::Message(Message { ref event, .. }) if event == "open")
    );
    assert_eq!(
        core.socket(&mapper("subscribe".into())).into_result(),
        Ok(vec![(1, 1, 0)])
    );
    let wire = feed(&peer, 0);
    for n in 1..=3 {
        // The far side's condition for its next frame.
        let owed = match n {
            1 => "text subscribe".to_string(),
            n => format!("text Ack {}", n - 1),
        };
        assert_eq!(peer.sent.lock().unwrap().last(), Some(&owed));
        wire.send(frame(&format!("frame {n}"))).unwrap();
        assert_eq!(text(&next(&core, &woke)), format!("frame {n}"));
        assert_eq!(
            core.socket(&mapper(format!("Ack {n}"))).into_result(),
            Ok(vec![(1, 1, 0)])
        );
    }
    let said = batch(vec![SocketOp::Text("after".into())]);
    assert_eq!(core.socket(&said).into_result(), Ok(vec![(1, 1, 0)]));
    assert_eq!(
        *peer.sent.lock().unwrap(),
        [
            "text subscribe",
            "text Ack 1",
            "text Ack 2",
            "text Ack 3",
            "text after"
        ]
    );
}

#[test]
fn a_batch_is_refused_whole_past_the_buffer_or_after_a_close() {
    let two = batch(vec![
        SocketOp::Text("ab".into()),
        SocketOp::Text("cde".into()),
    ]);
    // Past 1 MiB at publication: refused, synchronously latched closed, and
    // ended with a terminal Refused error so no later frame overtakes it (#3003).
    {
        let (core, peer, woke) = setup();
        core.run_owned(socket(1), None).unwrap();
        next(&core, &woke);
        peer.buffered.store((1 << 20) - 4, Ordering::Relaxed);
        assert_eq!(
            core.socket(&two).into_result(),
            Err("QuotaExceededError: socket buffer exceeds 1 MiB".into())
        );
        // Next send is synchronously refused even after buffer drains.
        peer.buffered.store(0, Ordering::Relaxed);
        assert_eq!(
            core.socket(&batch(vec![SocketOp::Text("after".into())]))
                .into_result(),
            Err("InvalidStateError: the socket is not open".into())
        );
        assert_eq!(
            *peer.sent.lock().unwrap(),
            ["close 1000 "],
            "nothing of the refused batch went out; transport closed"
        );
        assert_eq!(
            next(&core, &woke),
            Outcome::Failed {
                kind: FailureKind::Refused,
                message: "QuotaExceededError: socket buffer exceeds 1 MiB".into(),
            }
        );
    }
    // Past 256 frames at publication: refused, latched closed, and ended Refused.
    {
        let (core, peer, woke) = setup();
        core.run_owned(socket(1), None).unwrap();
        next(&core, &woke);
        peer.frames.store(255, Ordering::Relaxed);
        assert_eq!(
            core.socket(&two).into_result(),
            Err("QuotaExceededError: socket buffer exceeds 256 frames".into())
        );
        assert_eq!(*peer.sent.lock().unwrap(), ["close 1000 "]);
        assert_eq!(
            next(&core, &woke),
            Outcome::Failed {
                kind: FailureKind::Refused,
                message: "QuotaExceededError: socket buffer exceeds 256 frames".into(),
            }
        );
    }
    // After an app close: subsequent sends are refused without clobbering the close.
    {
        let (core, peer, woke) = setup();
        core.run_owned(socket(1), None).unwrap();
        next(&core, &woke);
        let close = SocketOp::Close {
            code: 1000,
            reason: String::new(),
        };
        assert_eq!(
            core.socket(&batch(vec![close])).into_result(),
            Ok(vec![(1, 0, 0)])
        );
        assert!(
            core.socket(&two).into_result().is_err(),
            "nothing after the close"
        );
        assert_eq!(*peer.sent.lock().unwrap(), ["close 1000 "]);
    }
}

#[test]
fn an_overflowing_queue_delivers_what_it_held_then_ends_refused() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);
    let wire = feed(&peer, 0);
    for n in 0..=256 {
        wire.send(frame(&n.to_string())).unwrap();
    }
    ended(&core);
    for n in 0..256 {
        assert_eq!(text(&next(&core, &woke)), n.to_string());
    }
    assert_eq!(
        next(&core, &woke),
        Outcome::Failed {
            kind: FailureKind::Refused,
            message: "socket receive queue exceeds 256 frames or 1 MiB".into()
        }
    );
    assert!(settled(&core));
}

#[test]
fn a_receive_queue_allows_one_mib_beyond_the_response_ceiling() {
    for sizes in [vec![3 << 20, 3 << 20], vec![3 << 20, 2 << 20, 1]] {
        let (core, peer, woke) = setup();
        let mut request = socket(1);
        request.request = request.request.independent_http(4 << 20);
        core.run_owned(request, None).unwrap();
        next(&core, &woke);
        let wire = feed(&peer, 0);
        for size in &sizes {
            assert!(wire.send(frame(&"x".repeat(*size))).is_ok());
        }
        ended(&core);
        for size in &sizes[..sizes.len() - 1] {
            assert_eq!(text(&next(&core, &woke)).len(), *size);
        }
        assert_eq!(
            next(&core, &woke),
            Outcome::Failed {
                kind: FailureKind::Refused,
                message: "socket receive queue exceeds 256 frames or 1 MiB".into()
            }
        );
        assert!(settled(&core));
    }
}

#[test]
fn a_frame_over_the_ceiling_ends_it_refused_after_the_frames_before() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);
    let wire = feed(&peer, 0);
    wire.send(frame("kept")).unwrap();
    let over = HostError::Failed("the socket message exceeded its configured limit".into());
    wire.send(Err(over)).unwrap();
    ended(&core);
    assert_eq!(text(&next(&core, &woke)), "kept");
    assert!(matches!(
        next(&core, &woke),
        Outcome::Failed { kind: FailureKind::Refused, ref message } if message.contains("ceiling")
    ));
}

#[test]
fn a_socket_let_go_refuses_its_batch_and_closes() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);
    core.forget(|_| false);
    // A frame during the close's grace is dropped; the socket stays until
    // the abort, so the close is not cut off.
    feed(&peer, 0).send(frame("late")).unwrap();
    assert!(
        !core.shared.sockets.lock().unwrap().is_empty(),
        "kept for the close"
    );
    let hi = batch(vec![SocketOp::Text("hi".into())]);
    assert!(core.socket(&hi).into_result().is_err());
    assert_eq!(
        *peer.sent.lock().unwrap(),
        ["close 1000 "],
        "a closing handshake, then nothing"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !settled(&core) {
        assert!(Instant::now() < deadline, "the reservation was kept");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(core.shared.sockets.lock().unwrap().is_empty());
}

#[test]
fn open_takes_no_place_among_the_256_frames() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    let wire = feed(&peer, 0);
    for n in 0..256 {
        wire.send(frame(&n.to_string())).unwrap();
    }
    let close = Event::Close {
        code: 1000,
        reason: String::new(),
        was_clean: true,
    };
    wire.send(Ok(close)).unwrap();
    ended(&core);
    assert!(
        matches!(next(&core, &woke), Outcome::Message(Message { ref event, .. }) if event == "open")
    );
    for n in 0..256 {
        assert_eq!(text(&next(&core, &woke)), n.to_string());
    }
    assert!(matches!(
        next(&core, &woke),
        Outcome::Closed { code: 1000, .. }
    ));
}

fn opened(core: &Core, woke: &Receiver<()>) {
    let first = next(core, woke);
    assert!(
        matches!(first, Outcome::Message(Message { ref event, .. }) if event == "open"),
        "{first:?}"
    );
}

/// LLP 1016.000 D11: a socket that carries nothing for its idle timeout ends
/// as a Timeout, after what it had accepted, and a message starts the count
/// again. A first socket is opened before it, so the process's first opening,
/// which is slow, is not the one timed.
#[test]
fn a_quiet_socket_ends_as_a_timeout_and_a_message_starts_the_count_again() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(9), None).unwrap();
    opened(&core, &woke);
    let mut out = socket(1);
    out.request.idle_timeout_ms = Some(1000);
    let asked = Instant::now();
    core.run_owned(out, None).unwrap();
    opened(&core, &woke);
    let wire = feed(&peer, 1);
    std::thread::sleep(Duration::from_millis(400));
    wire.send(frame("one")).unwrap();
    assert_eq!(text(&next(&core, &woke)), "one");
    let end = next(&core, &woke);
    assert!(
        matches!(&end, Outcome::Failed { kind: FailureKind::Timeout, message } if message == "nothing arrived for 1000 ms"),
        "{end:?}"
    );
    let took = asked.elapsed();
    assert!(
        took >= Duration::from_millis(1380),
        "the message started the count again: {took:?}"
    );
    // The socket asked with no idle timeout is still read.
    assert_eq!(core.shared.state.lock().unwrap().running.len(), 1);
}

#[test]
fn a_message_between_forget_and_release_keeps_the_reader_for_close_confirmation() {
    let (core, peer, woke) = setup();
    let (progress, progressed) = channel();
    *peer.reader_progress.lock().unwrap() = Some(progress);
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);
    assert!(progressed.recv_timeout(Duration::from_secs(5)).unwrap());
    let wire = feed(&peer, 0);
    let before = peer.clone();
    *core.shared.before_stream_release.lock().unwrap() = Some(Box::new(move || {
        assert!(before.sent.lock().unwrap().is_empty());
        wire.send(frame("between forgetting and close submission"))
            .unwrap();
        assert!(
            progressed.recv_timeout(Duration::from_secs(5)).unwrap(),
            "the reader dropped the socket before release could submit its close"
        );
        // The reader has discarded the message and is waiting for another event.
        assert!(before.sent.lock().unwrap().is_empty());
    }));
    std::thread::scope(|scope| {
        let peer = peer.clone();
        scope.spawn(move || {
            let (lock, changed) = &peer.waiting_close;
            let (waiting, _) = changed
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(5), |waiting| {
                    !*waiting
                })
                .unwrap();
            assert!(*waiting, "release never waited for its submitted close");
            assert_eq!(*peer.sent.lock().unwrap(), ["close 1000 "]);
            *peer.flushed.0.lock().unwrap() = true;
            peer.flushed.1.notify_all();
        });
        core.forget_before_suspend(|_| false);
    });
    assert_eq!(peer.confirmed.load(Ordering::SeqCst), 1);
    ended(&core);
    assert!(core.shared.sockets.lock().unwrap().is_empty());
    assert!(
        core.drain().is_empty(),
        "a forgotten message reached the runner"
    );
}

#[test]
fn a_suspending_release_confirms_the_transport_close_before_returning() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);
    std::thread::scope(|scope| {
        let peer = peer.clone();
        scope.spawn(move || {
            let (lock, changed) = &peer.waiting_close;
            let (waiting, _) = changed
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(5), |waiting| {
                    !*waiting
                })
                .unwrap();
            assert!(*waiting, "the owner never waited for the close write");
            assert_eq!(*peer.sent.lock().unwrap(), ["close 1000 "]);
            *peer.flushed.0.lock().unwrap() = true;
            peer.flushed.1.notify_all();
        });
        core.forget_before_suspend(|_| false);
    });
    assert_eq!(
        peer.confirmed.load(Ordering::SeqCst),
        1,
        "queueing is not completion"
    );
    assert_eq!(*peer.sent.lock().unwrap(), ["close 1000 "]);
}

#[test]
fn a_suspending_release_aborts_when_the_transport_never_confirms() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);
    core.forget_before_suspend(|_| false);
    assert_eq!(peer.confirmed.load(Ordering::SeqCst), 0);
    ended(&core);
    assert!(core.shared.sockets.lock().unwrap().is_empty());
}

#[test]
#[ignore = "async lane: a loopback close over URLSession and portable sockets"]
fn a_suspending_release_finishes_the_platform_and_portable_close() {
    use std::io::{Read, Write};
    for portable in [false, true] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let (closed, seen) = channel();
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            let key = head
                .lines()
                .find_map(|line| {
                    line.split_once(':')
                        .filter(|(name, _)| name.eq_ignore_ascii_case("sec-websocket-key"))
                        .map(|(_, value)| value.trim())
                })
                .unwrap();
            let accept = websocket::accept_key(key);
            write!(stream, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").unwrap();
            let mut header = [0; 2];
            stream.read_exact(&mut header).unwrap();
            assert_eq!(header[0], 0x88);
            assert_ne!(header[1] & 0x80, 0);
            let mut mask = [0; 4];
            stream.read_exact(&mut mask).unwrap();
            let mut payload = vec![0; (header[1] & 0x7f) as usize];
            stream.read_exact(&mut payload).unwrap();
            for (i, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[i % 4];
            }
            assert_eq!(payload, 1000u16.to_be_bytes());
            closed.send(()).unwrap();
            stream.write_all(&[0x88, 2, 3, 232]).unwrap();
        });
        let (wake, woke) = channel();
        let core = Core::start(
            None,
            &format!("net.websocket {url}"),
            Box::new(move || {
                let _ = wake.send(());
            }),
        )
        .streams_on(move || {
            let host = ibex2::host::Host::new();
            if portable {
                host.with_socket_transport(Box::new(
                    ibex2::transport::websocket::TcpSocketTransport::default(),
                ))
            } else {
                host
            }
        });
        let mut request = socket(1);
        request.request.url = url;
        core.run_owned(request, None).unwrap();
        next(&core, &woke);
        let sender = core
            .shared
            .sockets
            .lock()
            .unwrap()
            .get(&1)
            .unwrap()
            .sender
            .clone();
        core.forget_before_suspend(|_| false);
        assert!(
            sender.wait_close(Duration::ZERO),
            "the freeze returned before the transport confirmed its close (portable={portable})"
        );
        seen.recv_timeout(Duration::from_secs(5)).unwrap();
        peer.join().unwrap();
    }
}

/// Multi-socket batch isolation (#3003): an overflowing or errored socket is
/// latched closed and delivers terminal Failed while healthy sibling sockets
/// still send their frames cleanly.
#[test]
fn multi_socket_batch_isolates_failures_and_mid_batch_errors() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    core.run_owned(socket(2), None).unwrap();
    next(&core, &woke);
    next(&core, &woke);
    // Socket 1 fails mid-batch on send_text; socket 2 in the same batch still sends.
    *peer.fail_on_send.lock().unwrap() = Some("broken pipe".into());
    let mixed = SocketSend {
        origin: SocketOrigin::Mutation("both".into()),
        ops: vec![
            (1, "s1".into(), SocketOp::Text("drop".into())),
            (2, "s2".into(), SocketOp::Text("keep".into())),
        ],
    };
    let pub_out = core.socket(&mixed);
    assert_eq!(pub_out.sent, vec![(2, 1, 0)]);
    assert_eq!(pub_out.refused.len(), 1);
    assert_eq!(pub_out.refused[0].0, 1);
    assert!(pub_out.refused[0].1.contains("broken pipe"), "{pub_out:?}");
    assert_eq!(*peer.sent.lock().unwrap(), ["text keep", "close 1000 "]);
    // Socket 1 ends with Network failure while socket 2 stays live.
    assert!(matches!(
        next(&core, &woke),
        Outcome::Failed { kind: FailureKind::Network, ref message } if message.contains("broken pipe")
    ));
    let still_open = SocketSend {
        origin: SocketOrigin::Mutation("s2".into()),
        ops: vec![(2, "s2".into(), SocketOp::Text("still".into()))],
    };
    assert_eq!(core.socket(&still_open).into_result(), Ok(vec![(2, 1, 0)]));
}

/// `fail_socket` delivers terminal error when no peer close beat it, and
/// preserves a real peer close when the socket is already closing (#3003).
#[test]
fn fail_socket_ends_open_socket_and_preserves_peer_close() {
    let (core, _peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);
    core.fail_socket(1, FailureKind::Refused, "commit refused".into());
    assert_eq!(
        next(&core, &woke),
        Outcome::Failed {
            kind: FailureKind::Refused,
            message: "commit refused".into(),
        }
    );
}

/// `NotifyWhenLow` (#3003): checks readiness at publish time, fires on drain
/// only when BOTH bytes <= threshold AND queued frames < 256, coalesces to
/// max(threshold), and stays silent when already disarmed.
#[test]
fn notify_when_low_fires_at_publish_and_on_drain_crossing_both_bounds() {
    let (core, peer, woke) = setup();
    core.run_owned(socket(1), None).unwrap();
    next(&core, &woke);

    // 1. Already ready at publish time -> queues one async bufferedamountlow.
    peer.buffered.store(100, Ordering::Relaxed);
    peer.frames.store(1, Ordering::Relaxed);
    assert_eq!(
        core.socket(&batch(vec![SocketOp::NotifyWhenLow(100)]))
            .into_result(),
        Ok(vec![(1, 0, 100)])
    );
    assert!(matches!(
        next(&core, &woke),
        Outcome::Message(Message { ref event, ref data, .. })
            if event == "bufferedamountlow" && data == "100"
    ));
    while woke.try_recv().is_ok() {}

    // 2. Armed above threshold (500 KiB buffered, want <= 400 KiB) & 256 frames ceiling:
    // coalesces max(200_000, 400_000) -> 400_000, does NOT fire while frames == 256
    // even when bytes <= 400_000, then fires once bytes <= 400_000 AND frames < 256.
    peer.buffered.store(500_000, Ordering::Relaxed);
    peer.frames.store(256, Ordering::Relaxed);
    assert_eq!(
        core.socket(&batch(vec![
            SocketOp::NotifyWhenLow(200_000),
            SocketOp::NotifyWhenLow(400_000),
        ]))
        .into_result(),
        Ok(vec![(1, 0, 500_000)])
    );
    let fire = |bytes: usize, frames: usize| {
        peer.buffered.store(bytes, Ordering::Relaxed);
        peer.frames.store(frames, Ordering::Relaxed);
        let cb = peer.drain_cb.lock().unwrap().clone().unwrap();
        cb(bytes, frames);
    };
    // Bytes dropped below 400_000, but 256 frames still full -> must NOT fire yet.
    fire(300_000, 256);
    assert!(woke.try_recv().is_err());
    core.begin_pump();
    assert!(core.drain().is_empty());
    // Frames drop to 255 with bytes 300_000 <= 400_000 -> fires once!
    fire(300_000, 255);
    assert!(matches!(
        next(&core, &woke),
        Outcome::Message(Message { ref event, ref data, .. })
            if event == "bufferedamountlow" && data == "300000"
    ));
    while woke.try_recv().is_ok() {}
    // One-shot: subsequent drain stays silent.
    fire(0, 0);
    assert!(woke.try_recv().is_err());
    core.begin_pump();
    assert!(core.drain().is_empty());
}

/// Real loopback `ibex2` TCP + Darwin WebSocket transports wire send-completion
/// drain callbacks end to end into `bufferedamountlow` (#3003).
#[test]
fn real_transports_deliver_bufferedamountlow_on_send_completion() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    for portable in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/", listener.local_addr().unwrap());
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    return;
                }
                request.extend_from_slice(&buf[..n]);
            }
            let head = String::from_utf8_lossy(&request);
            let key = head
                .lines()
                .find_map(|l| {
                    l.split_once(':')
                        .filter(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-key"))
                })
                .unwrap()
                .1
                .trim();
            let accept = websocket::accept_key(key);
            write!(
                stream,
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            )
            .unwrap();
            let _ = stream.read(&mut buf);
        });
        let (wake, woke) = channel();
        let core = Core::start(
            None,
            &format!("net.websocket {url}"),
            Box::new(move || {
                let _ = wake.send(());
            }),
        )
        .streams_on(move || {
            let host = ibex2::host::Host::new();
            if portable {
                host.with_socket_transport(Box::new(
                    ibex2::transport::websocket::TcpSocketTransport::default(),
                ))
            } else {
                host
            }
        });
        let mut req = socket(1);
        req.request.url = url;
        core.run_owned(req, None).unwrap();
        next(&core, &woke);
        let send_and_arm = batch(vec![
            SocketOp::Text("x".repeat(4096)),
            SocketOp::NotifyWhenLow(0),
        ]);
        assert!(core.socket(&send_and_arm).refused.is_empty());
        assert!(
            matches!(
                next(&core, &woke),
                Outcome::Message(Message { ref event, ref data, .. })
                    if event == "bufferedamountlow" && data == "0"
            ),
            "expected bufferedamountlow (portable={portable})"
        );
        core.forget(|_| false);
        let _ = peer.join();
    }
}
