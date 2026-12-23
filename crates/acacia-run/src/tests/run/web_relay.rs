use acacia_inspection::remote::read_frame;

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
