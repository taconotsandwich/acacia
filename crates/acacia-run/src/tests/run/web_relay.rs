use acacia_inspection::remote::{decode_frame, read_frame};

use super::*;

const SIDES: [Side; 2] = [Side::Player, Side::Client];
/// How long a test waits for the relay before it fails.
const WAIT: Duration = Duration::from_secs(10);

fn frame(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

fn relay_with(token: &InspectToken) -> Arc<WebInspectRelay> {
    WebInspectRelay::bind(RunInspectConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        token: token.clone(),
    })
    .unwrap()
}

fn hello(token: &InspectToken) -> WireMessage {
    WireMessage::ClientHello {
        protocol_version: PROTOCOL_VERSION,
        token: *token.as_bytes(),
    }
}

/// How a test client reaches the relay.
#[derive(Clone, Copy, Debug)]
enum Route {
    /// Frames on the relay's own port.
    Tcp,
    /// A WebSocket on the relay's own port.
    PortWebSocket,
    /// A WebSocket that the page server hands to the relay at the client path.
    PageWebSocket,
}

const ROUTES: [Route; 3] = [Route::Tcp, Route::PortWebSocket, Route::PageWebSocket];

/// The two ends of a connection: ours, and theirs for the page server to offer
/// the relay. Neither waits longer than `WAIT`, as the page server's do not.
fn page_connection() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let ours = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (theirs, _) = listener.accept().unwrap();
    for stream in [&ours, &theirs] {
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.set_write_timeout(Some(WAIT)).unwrap();
    }
    (ours, theirs)
}

/// Offers the relay `theirs` the way the page server does at `path`, and says
/// whether it took it.
fn offer_from_page(relay: &Arc<WebInspectRelay>, path: &str, theirs: TcpStream) -> bool {
    Arc::clone(relay)
        .upgrade(path, ReplayStream::new(Vec::new(), theirs))
        .is_ok()
}

/// A WebSocket that the relay takes at the page server's path `path`. The page
/// server offers it from a thread of its own, since the relay may read the
/// request before it answers.
fn page_websocket(relay: &Arc<WebInspectRelay>, path: &str) -> WebSocket<TcpStream> {
    let (ours, theirs) = page_connection();
    let offering = {
        let (relay, path) = (Arc::clone(relay), path.to_owned());
        std::thread::spawn(move || offer_from_page(&relay, &path, theirs))
    };
    let socket = tungstenite::client(format!("ws://localhost{path}"), ours);
    assert!(offering.join().unwrap(), "{path}");
    socket.unwrap().0
}

enum TestClient {
    Tcp(TcpStream),
    WebSocket(Box<WebSocket<TcpStream>>),
}

impl TestClient {
    fn connect(relay: &Arc<WebInspectRelay>, route: Route) -> Self {
        let port = || {
            let stream = TcpStream::connect(relay.local_addr()).unwrap();
            stream.set_read_timeout(Some(WAIT)).unwrap();
            stream
        };
        match route {
            Route::Tcp => Self::Tcp(port()),
            Route::PortWebSocket => {
                let url = format!("ws://{}/", relay.local_addr());
                Self::WebSocket(Box::new(tungstenite::client(url, port()).unwrap().0))
            }
            Route::PageWebSocket => Self::WebSocket(Box::new(page_websocket(relay, "/__acacia/inspect/client"))),
        }
    }

    fn send_frame(&mut self, frame: Vec<u8>) {
        match self {
            Self::Tcp(stream) => stream.write_all(&frame).unwrap(),
            Self::WebSocket(socket) => socket.send(Message::Binary(frame.into())).unwrap(),
        }
    }

    fn send(&mut self, message: &WireMessage) {
        self.send_frame(encode_frame(message).unwrap());
    }

    fn recv(&mut self) -> WireMessage {
        match self {
            Self::Tcp(stream) => read_frame(stream, MAX_FRAME_BYTES).unwrap(),
            Self::WebSocket(socket) => loop {
                if let Message::Binary(bytes) = socket.read().unwrap() {
                    break decode_frame(&bytes, MAX_FRAME_BYTES).unwrap();
                }
            },
        }
    }

    /// Whether the relay closed the connection with nothing more on it.
    fn ends(&mut self) -> bool {
        let reset = |error: &io::Error| error.kind() == io::ErrorKind::ConnectionReset;
        match self {
            Self::Tcp(stream) => {
                let mut rest = Vec::new();
                let ended = stream.read_to_end(&mut rest).as_ref().map_or_else(reset, |_| true);
                ended && rest.is_empty()
            }
            Self::WebSocket(socket) => loop {
                match socket.read() {
                    Ok(Message::Close(_)) => {}
                    Ok(_) => break false,
                    Err(tungstenite::Error::Io(error)) => break reset(&error),
                    Err(_) => break true,
                }
            },
        }
    }
}

fn is_rejection(message: &WireMessage) -> bool {
    matches!(message, WireMessage::AuthRejected { .. })
}

#[test]
fn the_relay_binds_only_to_a_loopback_address() {
    for refused in ["0.0.0.0:0", "[::]:0", "192.0.2.1:0", "[2001:db8::1]:0"] {
        let listen_addr: SocketAddr = refused.parse().unwrap();
        let bound = WebInspectRelay::bind(RunInspectConfig {
            listen_addr,
            token: InspectToken::generate(),
        });
        assert!(
            matches!(bound, Err(RunError::WebRelayNotLoopback { addr }) if addr == listen_addr),
            "{refused}"
        );
    }

    for taken in ["127.0.0.1:0", "[::1]:0"] {
        assert!(
            WebInspectRelay::check_listen_addr(taken.parse().unwrap()).is_ok(),
            "{taken}"
        );
    }
    let relay = relay_with(&InspectToken::generate());
    assert!(relay.local_addr().ip().is_loopback());
    TcpStream::connect(relay.local_addr()).unwrap();
    relay.shutdown();
}

#[test]
fn a_client_whose_first_frame_is_no_valid_hello_is_refused_and_never_attached() {
    let token = InspectToken::generate();
    let relay = relay_with(&token);
    let player = Attachment::new(&relay.hub, Side::Player);
    let wrong_version = WireMessage::ClientHello {
        protocol_version: PROTOCOL_VERSION + 1,
        token: *token.as_bytes(),
    };
    let oversized_len = MAX_HANDSHAKE_FRAME_BYTES + 1;
    let mut oversized = u32::try_from(oversized_len).unwrap().to_be_bytes().to_vec();
    oversized.resize(4 + oversized_len, 0);
    let first_frames = [
        ("no hello", encode_frame(&WireMessage::Ping { seq: 1 }).unwrap()),
        (
            "a wrong token",
            encode_frame(&hello(&InspectToken::generate())).unwrap(),
        ),
        ("a wrong version", encode_frame(&wrong_version).unwrap()),
        ("an oversized frame", oversized),
    ];

    for route in ROUTES {
        for (case, first) in &first_frames {
            let mut client = TestClient::connect(&relay, route);
            client.send_frame(first.clone());
            assert!(is_rejection(&client.recv()), "{route:?}, {case}");
            assert!(client.ends(), "{route:?}, {case}");
            assert!(lock(&relay.hub).client.is_none(), "{route:?}, {case}");
            assert_eq!(player.frames.try_recv(), Err(TryRecvError::Empty), "{route:?}, {case}");
        }
    }
    relay.shutdown();
}

#[test]
fn a_client_that_stalls_in_its_hello_is_refused_when_the_handshake_times_out() {
    let relay = relay_with(&InspectToken::generate());
    let mut client = TestClient::connect(&relay, Route::Tcp);
    let started = Instant::now();
    client.send_frame(16u32.to_be_bytes().to_vec());

    assert!(is_rejection(&client.recv()));
    let waited = started.elapsed();
    assert!(client.ends());
    relay.shutdown();
    assert!(waited >= HANDSHAKE_TIMEOUT, "refused after {waited:?}");
}

#[test]
fn a_websocket_client_sends_messages_past_the_hello_limit_only_once_admitted() {
    let token = InspectToken::generate();
    let relay = relay_with(&token);
    let player = Attachment::new(&relay.hub, Side::Player);
    let too_long = u64::try_from(FRAME_LENGTH_BYTES + MAX_HANDSHAKE_FRAME_BYTES + 1).unwrap();
    let mut header = vec![0x82, 0x80 | 127];
    header.extend_from_slice(&too_long.to_be_bytes());
    header.extend_from_slice(&[0; 4]);
    let long = WireMessage::AuthRejected {
        reason: "x".repeat(2 * MAX_HANDSHAKE_FRAME_BYTES),
    };

    for route in [Route::PortWebSocket, Route::PageWebSocket] {
        let mut refused = TestClient::connect(&relay, route);
        let TestClient::WebSocket(socket) = &mut refused else {
            panic!("{route:?} gives a WebSocket");
        };
        socket.get_mut().write_all(&header).unwrap();
        let reply = refused.recv();
        assert!(is_rejection(&reply), "{route:?}");
        assert_ne!(
            reply,
            WireMessage::AuthRejected {
                reason: HELLO_TIMED_OUT.to_owned()
            },
            "{route:?} refuses the message from its header"
        );
        assert!(refused.ends(), "{route:?}");

        let mut admitted = TestClient::connect(&relay, route);
        admitted.send(&hello(&token));
        assert_eq!(
            player.frames.recv_timeout(WAIT),
            Ok(encode_frame(&hello(&token)).unwrap()),
            "{route:?}"
        );
        admitted.send(&long);
        assert_eq!(
            player.frames.recv_timeout(WAIT),
            Ok(encode_frame(&long).unwrap()),
            "{route:?}"
        );
    }
    relay.shutdown();
}

#[test]
fn a_connection_past_the_handshakes_in_progress_is_closed_unread() {
    let token = InspectToken::generate();
    let relay = relay_with(&token);
    let player = Attachment::new(&relay.hub, Side::Player);
    let mut stalled: Vec<_> = (0..MAX_HANDSHAKES)
        .map(|_| {
            let mut client = TestClient::connect(&relay, Route::Tcp);
            client.send_frame(16u32.to_be_bytes().to_vec());
            client
        })
        .collect();

    let mut tcp = TestClient::connect(&relay, Route::Tcp);
    tcp.send(&hello(&token));
    assert!(tcp.ends());
    let (mut ours, theirs) = page_connection();
    assert!(offer_from_page(&relay, "/__acacia/inspect/client", theirs));
    assert_eq!(ours.read(&mut [0; 1]).unwrap(), 0);
    assert!(lock(&relay.hub).client.is_none());
    assert_eq!(player.frames.try_recv(), Err(TryRecvError::Empty));

    for client in &mut stalled {
        assert!(is_rejection(&client.recv()));
    }
    assert_eq!(lock(&relay.hub).handshakes, 0, "a refused client gives back its slot");
    let mut admitted = TestClient::connect(&relay, Route::Tcp);
    admitted.send(&hello(&token));
    assert_eq!(
        player.frames.recv_timeout(WAIT),
        Ok(encode_frame(&hello(&token)).unwrap())
    );
    assert_eq!(lock(&relay.hub).handshakes, 0, "an admitted client gives back its slot");
    relay.shutdown();
}

#[test]
fn a_handshake_slot_is_given_back_when_dropped() {
    let hub = Arc::default();
    let mut slots: Vec<_> = (0..MAX_HANDSHAKES)
        .map(|_| HandshakeSlot::take(&hub).unwrap())
        .collect();
    assert!(HandshakeSlot::take(&hub).is_none());
    drop(slots.pop());
    assert!(HandshakeSlot::take(&hub).is_some());
    assert_eq!(lock(&hub).handshakes, MAX_HANDSHAKES - 1);
}

#[test]
fn the_accept_loop_serves_connections_after_a_failed_accept() {
    let token = InspectToken::generate();
    let relay = relay_with(&token);
    let player = Attachment::new(&relay.hub, Side::Player);
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut failed = false;
    let accept = move || {
        if !std::mem::replace(&mut failed, true) {
            return Err(io::Error::other("no descriptor left"));
        }
        listener.accept().map(|(stream, _)| stream)
    };
    let accepting = {
        let relay = Arc::clone(&relay);
        std::thread::spawn(move || accept_client_loop(relay, accept))
    };

    let mut client = TcpStream::connect(addr).unwrap();
    client.set_read_timeout(Some(WAIT)).unwrap();
    client.write_all(&encode_frame(&hello(&token)).unwrap()).unwrap();
    assert_eq!(
        player.frames.recv_timeout(WAIT),
        Ok(encode_frame(&hello(&token)).unwrap())
    );
    relay.shutdown();
    accepting.join().unwrap();
}

#[test]
fn an_admitted_client_takes_the_place_of_the_last_and_a_refused_one_takes_none() {
    let token = InspectToken::generate();
    let relay = relay_with(&token);
    let player = Attachment::new(&relay.hub, Side::Player);
    let pong = |seq| encode_frame(&WireMessage::Pong { seq }).unwrap();

    for route in ROUTES {
        let mut older = TestClient::connect(&relay, route);
        older.send(&hello(&token));
        assert_eq!(
            player.frames.recv_timeout(WAIT),
            Ok(encode_frame(&hello(&token)).unwrap()),
            "{route:?}"
        );
        player.forward(pong(1));
        assert_eq!(older.recv(), WireMessage::Pong { seq: 1 }, "{route:?}");

        let mut newer = TestClient::connect(&relay, route);
        newer.send(&hello(&token));
        assert_eq!(
            player.frames.recv_timeout(WAIT),
            Ok(encode_frame(&hello(&token)).unwrap()),
            "{route:?}"
        );
        assert!(older.ends(), "{route:?}");

        let mut refused = TestClient::connect(&relay, route);
        refused.send(&hello(&InspectToken::generate()));
        assert!(is_rejection(&refused.recv()), "{route:?}");
        assert!(refused.ends(), "{route:?}");

        player.forward(pong(2));
        assert_eq!(newer.recv(), WireMessage::Pong { seq: 2 }, "{route:?}");
        newer.send(&WireMessage::Ping { seq: 3 });
        let ping = encode_frame(&WireMessage::Ping { seq: 3 }).unwrap();
        assert_eq!(player.frames.recv_timeout(WAIT), Ok(ping), "{route:?}");
    }
    relay.shutdown();
}

#[test]
fn only_the_path_with_the_relay_secret_takes_the_player_and_the_newest_wins() {
    let relay = relay_with(&InspectToken::generate());
    let path = relay.player_path();
    let secret = relay.player_secret.to_hex();
    for refused in [
        PLAYER_PATH.to_owned(),
        format!("{PLAYER_PATH}/"),
        format!("{PLAYER_PATH}{secret}"),
        format!("{PLAYER_PATH}/{}", InspectToken::generate().to_hex()),
        format!("{PLAYER_PATH}/{}", &secret[1..]),
        format!("{path}/"),
    ] {
        let (_ours, theirs) = page_connection();
        assert!(!offer_from_page(&relay, &refused, theirs), "{refused}");
    }
    assert!(lock(&relay.hub).player.is_none());

    let client = Attachment::new(&relay.hub, Side::Client);
    let frame_of = |message| encode_frame(&message).unwrap();
    let mut older = TestClient::WebSocket(Box::new(page_websocket(&relay, &path)));
    older.send(&WireMessage::Pong { seq: 1 });
    assert_eq!(
        client.frames.recv_timeout(WAIT),
        Ok(frame_of(WireMessage::Pong { seq: 1 }))
    );

    let mut newer = TestClient::WebSocket(Box::new(page_websocket(&relay, &path)));
    newer.send(&WireMessage::Pong { seq: 2 });
    assert_eq!(
        client.frames.recv_timeout(WAIT),
        Ok(frame_of(WireMessage::Pong { seq: 2 }))
    );
    assert!(older.ends());
    client.forward(frame_of(WireMessage::Ping { seq: 3 }));
    assert_eq!(newer.recv(), WireMessage::Ping { seq: 3 });
    relay.shutdown();
}

#[test]
fn a_reloaded_player_gets_the_hello_of_the_admitted_client_before_its_frames() {
    let token = InspectToken::generate();
    let relay = relay_with(&token);
    let path = relay.player_path();
    let mut older = TestClient::WebSocket(Box::new(page_websocket(&relay, &path)));
    let mut client = TestClient::connect(&relay, Route::Tcp);
    client.send(&hello(&token));
    assert_eq!(older.recv(), hello(&token));
    client.send(&WireMessage::Ping { seq: 1 });
    assert_eq!(older.recv(), WireMessage::Ping { seq: 1 });

    let mut newer = TestClient::WebSocket(Box::new(page_websocket(&relay, &path)));
    assert_eq!(newer.recv(), hello(&token));
    assert!(older.ends());
    client.send(&WireMessage::Ping { seq: 2 });
    assert_eq!(newer.recv(), WireMessage::Ping { seq: 2 });
    newer.send(&WireMessage::Pong { seq: 2 });
    assert_eq!(client.recv(), WireMessage::Pong { seq: 2 });
    relay.shutdown();
}

#[test]
fn a_leaving_connection_detaches_only_itself() {
    for side in SIDES {
        let hub = Arc::default();
        let older = Attachment::new(&hub, side);
        let newer = Attachment::new(&hub, side);
        drop(older);
        lock(&hub).forward(side, frame("after"));
        assert_eq!(newer.frames.try_recv(), Ok(frame("after")), "{side:?}");

        drop(newer);
        assert!(lock(&hub).peer(side).is_none(), "{side:?}");
    }
}

#[test]
fn a_newer_connection_replaces_the_older_one_and_gets_the_frames() {
    for side in SIDES {
        let hub = Arc::default();
        let older = Attachment::new(&hub, side);
        lock(&hub).forward(side, frame("before"));
        let newer = Attachment::new(&hub, side);
        lock(&hub).forward(side, frame("after"));

        assert_eq!(older.frames.try_recv(), Ok(frame("before")), "{side:?}");
        assert_eq!(older.frames.try_recv(), Err(TryRecvError::Disconnected), "{side:?}");
        assert_eq!(newer.frames.try_recv(), Ok(frame("after")), "{side:?}");
        assert_eq!(newer.frames.try_recv(), Err(TryRecvError::Empty), "{side:?}");
    }
}

#[test]
fn a_connection_that_leaves_one_side_leaves_the_other_attached() {
    let hub = Arc::default();
    let player = Attachment::new(&hub, Side::Player);
    let client = Attachment::new(&hub, Side::Client);
    client.forward(frame("request"));
    player.forward(frame("reply"));
    assert_eq!(player.frames.try_recv(), Ok(frame("request")));
    assert_eq!(client.frames.try_recv(), Ok(frame("reply")));

    drop(client);
    lock(&hub).forward(Side::Player, frame("more"));
    assert_eq!(player.frames.try_recv(), Ok(frame("more")));
}

#[test]
fn every_player_gets_the_hello_of_the_admitted_client_before_its_frames() {
    let hub = Arc::default();
    let received = |player: &Attachment| player.frames.try_iter().collect::<Vec<_>>();
    let older = Attachment::new(&hub, Side::Player);
    let client = Attachment::admit(&hub, frame("hello"));
    client.forward(frame("request"));
    assert_eq!(received(&older), [frame("hello"), frame("request")]);

    let newer = Attachment::new(&hub, Side::Player);
    client.forward(frame("next"));
    assert_eq!(received(&newer), [frame("hello"), frame("next")]);
    drop(newer);
    client.forward(frame("waits"));
    assert_eq!(
        received(&Attachment::new(&hub, Side::Player)),
        [frame("hello"), frame("waits")]
    );

    let later = Attachment::admit(&hub, frame("later hello"));
    drop(client);
    assert_eq!(received(&Attachment::new(&hub, Side::Player)), [frame("later hello")]);
    drop(later);
    assert!(received(&Attachment::new(&hub, Side::Player)).is_empty());
}

#[test]
fn frames_wait_for_the_next_player_up_to_a_limit_and_never_for_a_client() {
    let hub = Arc::default();
    drop(Attachment::new(&hub, Side::Player));
    for index in 0..=MAX_PENDING_FRAMES {
        lock(&hub).forward(Side::Player, frame(&index.to_string()));
    }
    let player = Attachment::new(&hub, Side::Player);
    let waited: Vec<_> = player.frames.try_iter().collect();
    let expected: Vec<_> = (0..MAX_PENDING_FRAMES).map(|index| frame(&index.to_string())).collect();
    assert_eq!(waited, expected);

    lock(&hub).forward(Side::Client, frame("lost"));
    let client = Attachment::new(&hub, Side::Client);
    assert_eq!(client.frames.try_recv(), Err(TryRecvError::Empty));
}

#[test]
fn frames_wait_for_the_next_player_up_to_a_limit_of_bytes() {
    let hub = Arc::default();
    let lengths = |player: &Attachment| player.frames.try_iter().map(|frame| frame.len()).collect::<Vec<_>>();
    lock(&hub).forward(Side::Player, vec![0; MAX_PENDING_BYTES - 1]);
    lock(&hub).forward(Side::Player, frame("no"));
    lock(&hub).forward(Side::Player, frame("y"));
    let player = Attachment::new(&hub, Side::Player);
    assert_eq!(lengths(&player), [MAX_PENDING_BYTES - 1, 1]);

    drop(player);
    lock(&hub).forward(Side::Player, vec![0; MAX_PENDING_BYTES]);
    let player = Attachment::new(&hub, Side::Player);
    assert_eq!(lengths(&player), [MAX_PENDING_BYTES]);
}

#[test]
fn a_websocket_client_dripping_its_hello_times_out_and_frees_its_slot() {
    let token = InspectToken::generate();
    let relay = relay_with(&token);
    let player = Attachment::new(&relay.hub, Side::Player);

    let connect_started = Instant::now();
    let tcp = TcpStream::connect(relay.local_addr()).unwrap();
    tcp.set_nodelay(true).unwrap();
    tcp.set_read_timeout(Some(WAIT)).unwrap();
    tcp.set_write_timeout(Some(WAIT)).unwrap();
    let url = format!("ws://{}/", relay.local_addr());
    let (ws, _) = tungstenite::client(url, tcp).expect("websocket upgrade succeeds");
    let raw = ws.into_inner();
    raw.set_nodelay(true).unwrap();
    let reply_budget = HANDSHAKE_TIMEOUT + Duration::from_millis(900);
    raw.set_read_timeout(Some(reply_budget)).unwrap();

    // Masked binary WebSocket frame carrying a 1024-byte payload (within
    // MAX_HANDSHAKE_FRAME_BYTES) dripped 1 byte every 5 ms (~5.1 s total >
    // 3 s HANDSHAKE_TIMEOUT, faster than 15 ms POLL_TICK).
    let payload_len: usize = 1024;
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    let mut frame = Vec::with_capacity(8 + payload_len);
    frame.push(0x82);
    frame.push(0x80 | 126);
    frame.extend_from_slice(&(payload_len as u16).to_be_bytes());
    frame.extend_from_slice(&mask);
    let mut payload = vec![0u8; payload_len];
    payload[..4].copy_from_slice(&(payload_len as u32 - 4).to_be_bytes());
    for (idx, byte) in payload.into_iter().enumerate() {
        frame.push(byte ^ mask[idx & 3]);
    }

    let stop_drip = Arc::new(AtomicBool::new(false));
    let mut writer = raw.try_clone().unwrap();
    let stop_flag = Arc::clone(&stop_drip);
    let upgrade_started = Instant::now();
    let dripper = std::thread::spawn(move || {
        for byte in frame {
            if stop_flag.load(Ordering::Relaxed) || writer.write_all(&[byte]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });

    let mut ws = WebSocket::from_raw_socket(raw, tungstenite::protocol::Role::Client, None);
    let reply = ws.read();
    let total_elapsed = connect_started.elapsed();
    let waited = upgrade_started.elapsed();
    stop_drip.store(true, Ordering::Relaxed);
    let _ = dripper.join();

    let message = match reply {
        Ok(Message::Binary(bytes)) => decode_frame(&bytes, MAX_FRAME_BYTES).expect("decodes rejection"),
        other => panic!(
            "dripping websocket peer was not refused within {reply_budget:?} \
             (waited {waited:?}, handshakes: {}, read: {other:?})",
            lock(&relay.hub).handshakes
        ),
    };
    assert_eq!(
        message,
        WireMessage::AuthRejected {
            reason: HELLO_TIMED_OUT.to_owned(),
        }
    );
    assert!(
        total_elapsed >= HANDSHAKE_TIMEOUT,
        "refused too early after {total_elapsed:?}"
    );
    assert!(
        waited < reply_budget,
        "dripping websocket peer held handshake past timeout: {waited:?}"
    );

    let deadline = Instant::now() + WAIT;
    while lock(&relay.hub).handshakes != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(lock(&relay.hub).handshakes, 0);

    let mut admitted = TestClient::connect(&relay, Route::PortWebSocket);
    admitted.send(&hello(&token));
    assert_eq!(
        player.frames.recv_timeout(WAIT),
        Ok(encode_frame(&hello(&token)).unwrap())
    );
    relay.shutdown();
}
