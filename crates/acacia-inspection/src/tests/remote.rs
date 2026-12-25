use std::io;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_app::{App, FrameDemand, Time};
use acacia_ecs::World;
use uuid::Uuid;

use crate::remote::server::ServerLimits;
use crate::remote::wire::{FrameReader, encode_frame, read_frame, write_frame};
use crate::{
    ConnectionStatus, InspectToken, InspectionProvider, InspectionProviderError, InspectionRecord, InspectionRegistry,
    InspectionReply, InspectionRequest, InspectionSnapshot, InspectionTransport, InspectionUnavailable,
    MAX_FRAME_BYTES, MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, PlaySessionId, RemoteClientOptions, RemoteEndpoint,
    RemoteInspectConfig, RemoteInspectionClient, RemoteInspectionServer, RemoteWireError, WireMessage, identity,
    parse_inspect_arg,
};

struct RemoteFixtureProvider {
    state: Arc<Mutex<usize>>,
}

impl InspectionProvider for RemoteFixtureProvider {
    fn domain(&self) -> &str {
        "fixture.remote"
    }

    fn capture(&self, _world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let count = *self.state.lock().unwrap();
        let mut payload = query.to_vec();
        payload.extend_from_slice(&count.to_le_bytes());
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload,
        }])
    }

    fn command(&self, _world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let mut count = self.state.lock().unwrap();
        *count += 1;
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload: command.to_vec(),
        }])
    }
}

fn registry_with_fixture() -> (InspectionRegistry, Arc<Mutex<usize>>) {
    let state = Arc::new(Mutex::new(0));
    let mut registry = InspectionRegistry::new();
    registry.register(RemoteFixtureProvider {
        state: Arc::clone(&state),
    });
    (registry, state)
}

fn wait_for_status(client: &RemoteInspectionClient, expected: ConnectionStatus, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if client.status() == expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "timed out waiting for status {:?}; current status is {:?} (error: {:?})",
        expected,
        client.status(),
        client.last_error()
    );
}

#[test]
fn token_hex_constant_time_verify_and_config_env_parsing() {
    let token = InspectToken::generate();
    let hex = token.to_hex();
    assert_eq!(hex.len(), 64);
    let parsed = InspectToken::from_hex(&hex).expect("hex token parses");
    assert_eq!(parsed, token);
    assert!(token.verify(parsed.as_bytes()));
    assert!(!token.verify(&[0u8; 32]));
    assert!(!token.verify(&[0u8; 31]));
    assert!(format!("{token:?}").contains("REDACTED"));
    assert!(!format!("{token:?}").contains(&hex));
    assert!(InspectToken::from_hex("too-short").is_err());

    assert!(RemoteInspectConfig::from_env(None, None).unwrap().is_none());
    assert!(RemoteInspectConfig::from_env(Some(""), None).unwrap().is_none());
    assert!(
        RemoteInspectConfig::from_env(Some("   "), Some(&hex))
            .unwrap()
            .is_none()
    );

    let cfg = RemoteInspectConfig::from_env(Some("1"), Some(&hex))
        .unwrap()
        .expect("config enabled");
    assert_eq!(cfg.listen_addr, "127.0.0.1:0".parse().unwrap());
    assert_eq!(cfg.token, token);

    assert_eq!(parse_inspect_arg(None).unwrap(), "127.0.0.1:0".parse().unwrap());
    assert_eq!(
        parse_inspect_arg(Some(":9123")).unwrap(),
        "127.0.0.1:9123".parse().unwrap()
    );
    assert_eq!(
        RemoteEndpoint::parse("tcp://127.0.0.1:8888").unwrap(),
        RemoteEndpoint::Tcp("127.0.0.1:8888".parse().unwrap())
    );
    assert_eq!(
        RemoteEndpoint::parse("ws://127.0.0.1:8888/__acacia/inspect/client").unwrap(),
        RemoteEndpoint::WebSocket("ws://127.0.0.1:8888/__acacia/inspect/client".to_owned())
    );
}

#[test]
fn frame_reader_reassembles_split_chunks_and_enforces_limit() {
    let msg = WireMessage::Ping { seq: 42 };
    let encoded = encode_frame(&msg).expect("encodes frame");
    let mut reader = FrameReader::new();
    for chunk in encoded.chunks(3) {
        reader.push_bytes(chunk);
    }
    assert_eq!(reader.next_frame(MAX_FRAME_BYTES).unwrap(), Some(msg));
    assert_eq!(reader.next_frame(MAX_FRAME_BYTES).unwrap(), None);

    let oversize = [0xff, 0xff, 0xff, 0x7f];
    reader.push_bytes(&oversize);
    assert!(matches!(
        reader.next_frame(MAX_HANDSHAKE_FRAME_BYTES),
        Err(RemoteWireError::FrameTooLarge { .. })
    ));
}

#[test]
fn tcp_and_websocket_roundtrip_paused_capture_and_commands() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let (registry, state) = registry_with_fixture();
    let server = RemoteInspectionServer::bind(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
        session,
        registry,
    )
    .expect("server binds");

    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.world.resource_mut::<Time>().set_paused(true);

    let demand = app.world.resource::<FrameDemand>().clone();
    demand.set_update_mode(acacia_app::FrameUpdateMode::OnDemand);
    demand.take_work();
    server.attach_frame_demand(demand.clone());

    let endpoints = [
        server.endpoint(),
        RemoteEndpoint::WebSocket(format!("ws://{}/", server.local_addr())),
    ];
    for (idx, endpoint) in endpoints.into_iter().enumerate() {
        let client = RemoteInspectionClient::connect(endpoint, token.clone());
        assert_eq!(client.wait_connected(Duration::from_secs(3)), Ok(session));
        assert_eq!(client.status(), ConnectionStatus::Connected);

        let cap_pending = client
            .try_capture(InspectionRequest {
                session,
                domain: "fixture.remote".to_owned(),
                query: b"paused-read".to_vec(),
            })
            .expect("enqueues capture");

        let deadline = Instant::now() + Duration::from_secs(2);
        while server.drain_captures(&app.world, 7 + idx as u64) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(demand.has_update_work());
        let cap_reply = cap_pending
            .recv_timeout(Duration::from_secs(2))
            .expect("paused capture succeeds");
        assert_eq!(cap_reply.session, session);
        assert_eq!(cap_reply.frame, 7 + idx as u64);
        assert!(cap_reply.records[0].payload.starts_with(b"paused-read"));

        let cmd_pending = client
            .try_command(InspectionRequest {
                session,
                domain: "fixture.remote".to_owned(),
                query: b"bump".to_vec(),
            })
            .expect("enqueues command");

        // Command is NOT drained by shared capture-only helper while paused.
        std::thread::sleep(Duration::from_millis(25));
        assert_eq!(server.drain_captures(&app.world, 7), 0);

        let deadline = Instant::now() + Duration::from_secs(2);
        while server.drain(&mut app.world, 8 + idx as u64) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let cmd_reply = cmd_pending
            .recv_timeout(Duration::from_secs(2))
            .expect("command succeeds");
        assert_eq!(cmd_reply.records[0].payload, b"bump");
        assert_eq!(*state.lock().unwrap(), idx + 1);
    }
}

#[test]
fn server_rejects_wrong_version_wrong_token_and_stale_session() {
    let session = PlaySessionId::fresh();
    let server_token = InspectToken::generate();
    let wrong_token = InspectToken::generate();
    let (registry, _) = registry_with_fixture();
    let server = RemoteInspectionServer::bind(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), server_token.clone()),
        session,
        registry,
    )
    .expect("server binds");

    let mut stream = TcpStream::connect(server.local_addr()).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let unsupported = PROTOCOL_VERSION + 1;
    write_frame(
        &mut stream,
        &WireMessage::ClientHello {
            protocol_version: unsupported,
            token: *server_token.as_bytes(),
        },
    )
    .unwrap();
    assert_eq!(
        read_frame(&mut stream, MAX_HANDSHAKE_FRAME_BYTES).unwrap(),
        WireMessage::AuthRejected {
            reason: format!("unsupported protocol version {unsupported}"),
        }
    );

    let bad_client = RemoteInspectionClient::connect(server.endpoint(), wrong_token);
    wait_for_status(&bad_client, ConnectionStatus::Refused, Duration::from_secs(3));
    assert_eq!(bad_client.session(), None);

    let mut good_client = RemoteInspectionClient::connect(server.endpoint(), server_token);
    assert_eq!(good_client.wait_connected(Duration::from_secs(3)), Ok(session));
    let mut world = World::new();
    let server_clone = server.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_pump = Arc::clone(&stop);
    let pump = std::thread::spawn(move || {
        while !stop_pump.load(Ordering::Relaxed) {
            server_clone.drain(&mut world, 1);
            std::thread::sleep(Duration::from_millis(5));
        }
    });

    let stale = good_client.capture(InspectionRequest {
        session: PlaySessionId::fresh(),
        domain: "fixture.remote".to_owned(),
        query: Vec::new(),
    });
    assert_eq!(
        stale,
        Err(InspectionUnavailable::StaleSession {
            requested: match stale {
                Err(InspectionUnavailable::StaleSession { requested, .. }) => requested,
                _ => unreachable!(),
            },
            answered_by: session,
        })
    );
    stop.store(true, Ordering::Relaxed);
    let _ = pump.join();
}

#[test]
fn client_rejects_an_unsupported_server_version() {
    let session = PlaySessionId::fresh();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let unsupported = PROTOCOL_VERSION + 1;
    let peer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        assert!(matches!(
            read_frame(&mut stream, MAX_HANDSHAKE_FRAME_BYTES).unwrap(),
            WireMessage::ClientHello { .. }
        ));
        write_frame(
            &mut stream,
            &WireMessage::ServerHello {
                protocol_version: unsupported,
                session,
            },
        )
        .unwrap();
    });

    let client = RemoteInspectionClient::connect(RemoteEndpoint::Tcp(addr), InspectToken::generate());
    assert_eq!(
        client.wait_connected(Duration::from_secs(3)),
        Err(InspectionUnavailable::SessionEnded {
            detail: format!("unsupported protocol version {unsupported}"),
        })
    );
    assert_eq!(client.session(), None);
    peer.join().unwrap();
}

#[test]
fn client_reports_stalled_then_disconnected_from_misbehaving_peer() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let release = Arc::new(AtomicBool::new(false));
    let release_peer = Arc::clone(&release);

    let peer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        assert!(matches!(
            read_frame(&mut stream, MAX_HANDSHAKE_FRAME_BYTES).unwrap(),
            WireMessage::ClientHello { .. }
        ));
        write_frame(
            &mut stream,
            &WireMessage::ServerHello {
                protocol_version: PROTOCOL_VERSION,
                session,
            },
        )
        .unwrap();
        while !release_peer.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(stream);
    });

    let options = RemoteClientOptions::default()
        .with_stall_timeout(Duration::from_millis(80))
        .with_keepalive_interval(Duration::from_millis(20))
        .with_request_timeout(Duration::from_secs(2));
    let client = RemoteInspectionClient::connect_with_options(RemoteEndpoint::Tcp(addr), token, options);
    assert_eq!(client.wait_connected(Duration::from_secs(2)), Ok(session));
    wait_for_status(&client, ConnectionStatus::Stalled, Duration::from_secs(2));

    release.store(true, Ordering::Relaxed);
    let _ = peer.join();
    wait_for_status(&client, ConnectionStatus::Disconnected, Duration::from_secs(2));
}

/// How long a session-change test waits on a socket, a reply or the client
/// before it fails.
const WAIT: Duration = Duration::from_secs(3);

/// Options under which a client sends no ping and reports no stall while a
/// test runs, so the peer reads only the frames the test asks for.
fn quiet_options() -> RemoteClientOptions {
    RemoteClientOptions::default()
        .with_connect_timeout(WAIT)
        .with_request_timeout(WAIT)
        .with_stall_timeout(Duration::from_secs(60))
        .with_keepalive_interval(Duration::from_secs(60))
}

/// The server's end of one client connection, played on the test's thread the
/// way a relay forwards the frames of the player behind it.
struct FakePeer {
    stream: TcpStream,
}

impl FakePeer {
    /// Accepts the client's connection and answers its hello with `session`.
    fn accept(listener: &TcpListener, session: PlaySessionId) -> Self {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + WAIT;
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(err) => panic!("the client did not connect: {err}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut peer = Self { stream };
        assert!(matches!(peer.read(), WireMessage::ClientHello { .. }));
        peer.send_hello(PROTOCOL_VERSION, session);
        peer
    }

    fn read(&mut self) -> WireMessage {
        read_frame(&mut self.stream, MAX_FRAME_BYTES).expect("the client sends a frame in time")
    }

    fn send(&mut self, msg: &WireMessage) {
        write_frame(&mut self.stream, msg).unwrap();
    }

    fn send_hello(&mut self, protocol_version: u16, session: PlaySessionId) {
        self.send(&WireMessage::ServerHello {
            protocol_version,
            session,
        });
    }

    /// The next capture the client sends, with its sequence number.
    fn next_capture(&mut self) -> (u64, InspectionRequest) {
        match self.read() {
            WireMessage::Capture { seq, request } => (seq, request),
            other => panic!("expected a capture, got {other:?}"),
        }
    }
}

fn connect_quiet(listener: &TcpListener, options: RemoteClientOptions) -> RemoteInspectionClient {
    RemoteInspectionClient::connect_with_options(
        RemoteEndpoint::Tcp(listener.local_addr().unwrap()),
        InspectToken::generate(),
        options,
    )
}

fn fixture_capture(session: PlaySessionId) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: "fixture.remote".to_owned(),
        query: b"after-reload".to_vec(),
    }
}

/// The snapshot `session` answers `request` with.
fn snapshot_of(session: PlaySessionId, request: InspectionRequest) -> InspectionReply {
    Ok(InspectionSnapshot {
        session,
        domain: request.domain,
        frame: 1,
        records: vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload: request.query,
        }],
    })
}

fn wait_for_session(client: &RemoteInspectionClient, expected: PlaySessionId) {
    let deadline = Instant::now() + WAIT;
    while client.session() != Some(expected) {
        assert!(
            Instant::now() < deadline,
            "the client names session {:?}, not {expected}",
            client.session()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn client_adopts_the_session_of_a_later_server_hello() {
    let first = PlaySessionId::fresh();
    let second = PlaySessionId::fresh();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = connect_quiet(&listener, quiet_options());
    let mut peer = FakePeer::accept(&listener, first);
    assert_eq!(client.wait_connected(WAIT), Ok(first));

    peer.send_hello(PROTOCOL_VERSION, second);
    wait_for_session(&client, second);
    assert_eq!(client.status(), ConnectionStatus::Connected);
    assert_eq!(client.last_error(), None);

    let session = client.session().expect("the client names a session");
    let pending = client.try_capture(fixture_capture(session)).expect("enqueues capture");
    let (seq, request) = peer.next_capture();
    assert_eq!(request.session, second);
    peer.send(&WireMessage::Reply {
        seq,
        reply: snapshot_of(second, request),
    });
    let snapshot = pending.recv_timeout(WAIT).expect("the new session answers");
    assert_eq!(snapshot.session, second);
    assert_eq!(snapshot.records[0].payload, b"after-reload");
}

#[test]
fn a_request_in_flight_when_the_session_changes_ends_with_an_error() {
    let first = PlaySessionId::fresh();
    let second = PlaySessionId::fresh();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = connect_quiet(&listener, quiet_options());
    let mut peer = FakePeer::accept(&listener, first);
    assert_eq!(client.wait_connected(WAIT), Ok(first));
    let pending = client.try_capture(fixture_capture(first)).expect("enqueues capture");
    let (seq, request) = peer.next_capture();

    peer.send_hello(PROTOCOL_VERSION, second);
    assert_eq!(
        pending.recv_timeout(WAIT),
        Err(InspectionUnavailable::SessionEnded {
            detail: format!("play session {first} was replaced by play session {second}"),
        })
    );
    assert_eq!(client.session(), Some(second));

    // A late answer from the old session finds no request waiting for it, and
    // the connection goes on serving the new one.
    peer.send(&WireMessage::Reply {
        seq,
        reply: snapshot_of(first, request),
    });
    let next = client.try_capture(fixture_capture(second)).expect("enqueues capture");
    let (next_seq, next_request) = peer.next_capture();
    assert_ne!(next_seq, seq);
    peer.send(&WireMessage::Reply {
        seq: next_seq,
        reply: snapshot_of(second, next_request),
    });
    assert_eq!(
        next.recv_timeout(WAIT).expect("the new session answers").session,
        second
    );
}

#[test]
fn a_request_left_waiting_past_the_stall_timeout_keeps_the_pings_going() {
    let session = PlaySessionId::fresh();
    let stall = Duration::from_millis(60);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let options = quiet_options()
        .with_stall_timeout(stall)
        .with_keepalive_interval(Duration::from_millis(15));
    let client = connect_quiet(&listener, options);
    let mut peer = FakePeer::accept(&listener, session);
    assert_eq!(client.wait_connected(WAIT), Ok(session));
    let pending = client.try_capture(fixture_capture(session)).expect("enqueues capture");
    let (seq, request) = loop {
        match peer.read() {
            WireMessage::Ping { seq } => peer.send(&WireMessage::Pong { seq }),
            WireMessage::Capture { seq, request } => break (seq, request),
            other => panic!("expected a ping or the capture, got {other:?}"),
        }
    };
    let captured_at = Instant::now();

    // A dead link fails only once something is written, so the client goes on
    // pinging while the request waits.
    let mut late_pings = 0;
    while late_pings < 3 {
        match peer.read() {
            WireMessage::Ping { seq } => {
                if captured_at.elapsed() > stall * 2 {
                    late_pings += 1;
                }
                peer.send(&WireMessage::Pong { seq });
            }
            other => panic!("expected a ping, got {other:?}"),
        }
    }
    wait_for_status(&client, ConnectionStatus::Stalled, WAIT);

    peer.send(&WireMessage::Reply {
        seq,
        reply: snapshot_of(session, request),
    });
    assert_eq!(
        pending
            .recv_timeout(WAIT)
            .expect("the waiting request is answered")
            .session,
        session
    );
}

#[test]
fn a_repeated_server_hello_for_the_same_session_keeps_requests_in_flight() {
    let session = PlaySessionId::fresh();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = connect_quiet(&listener, quiet_options());
    let mut peer = FakePeer::accept(&listener, session);
    assert_eq!(client.wait_connected(WAIT), Ok(session));
    let pending = client.try_capture(fixture_capture(session)).expect("enqueues capture");
    let (seq, request) = peer.next_capture();

    peer.send_hello(PROTOCOL_VERSION, session);
    peer.send(&WireMessage::Reply {
        seq,
        reply: snapshot_of(session, request),
    });
    assert_eq!(
        pending.recv_timeout(WAIT).expect("the session answers").session,
        session
    );
    assert_eq!(client.session(), Some(session));
    assert_eq!(client.status(), ConnectionStatus::Connected);
}

#[test]
fn client_refuses_a_later_server_hello_with_an_unsupported_version() {
    let session = PlaySessionId::fresh();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let reconnect = Duration::from_millis(20);
    let client = connect_quiet(&listener, quiet_options().with_reconnect(reconnect));
    let mut peer = FakePeer::accept(&listener, session);
    assert_eq!(client.wait_connected(WAIT), Ok(session));
    let pending = client.try_capture(fixture_capture(session)).expect("enqueues capture");
    peer.next_capture();

    let unsupported = PROTOCOL_VERSION + 1;
    peer.send_hello(unsupported, PlaySessionId::fresh());
    let reason = format!("unsupported protocol version {unsupported}");
    let refused = InspectionUnavailable::SessionEnded { detail: reason.clone() };
    assert_eq!(pending.recv_timeout(WAIT), Err(refused.clone()));
    wait_for_status(&client, ConnectionStatus::Refused, WAIT);
    assert!(client.is_auth_refused());
    assert_eq!(client.session(), None);
    assert_eq!(client.last_error(), Some(reason));
    assert_eq!(client.try_capture(fixture_capture(session)).err(), Some(refused));

    // Refused like a first hello of that version: the client does not dial
    // again, though it reconnects after a lost connection.
    std::thread::sleep(reconnect * 5);
    assert!(matches!(
        listener.accept(),
        Err(err) if err.kind() == io::ErrorKind::WouldBlock
    ));
}

#[test]
fn the_server_serves_connections_after_a_failed_accept() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let (registry, _) = registry_with_fixture();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let local_addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut failed = false;
    let server = RemoteInspectionServer::serving(
        RemoteInspectConfig::new(local_addr, token.clone()),
        session,
        registry,
        local_addr,
        move || {
            if !std::mem::replace(&mut failed, true) {
                return Err(io::Error::other("no descriptor left"));
            }
            listener.accept().map(|(stream, _)| stream)
        },
    );

    let client = RemoteInspectionClient::connect(server.endpoint(), token);
    assert_eq!(client.wait_connected(Duration::from_secs(3)), Ok(session));
    server.shutdown();
}

struct SessionWakeObserver {
    client: Mutex<Option<Arc<Mutex<Option<RemoteInspectionClient>>>>>,
    events: std::sync::mpsc::Sender<Option<Option<PlaySessionId>>>,
    count: std::sync::atomic::AtomicUsize,
}

impl std::task::Wake for SessionWakeObserver {
    fn wake(self: Arc<Self>) {
        self.count.fetch_add(1, Ordering::SeqCst);
        // Querying `client.session()` inside `wake` proves the client released
        // its session mutex before invoking the waker.
        let observed = self.client.lock().unwrap().as_ref().and_then(|holder| {
            holder
                .try_lock()
                .ok()
                .and_then(|guard| guard.as_ref().map(|c| c.session()))
        });
        let _ = self.events.send(observed);
    }
}

#[test]
fn waker_fires_after_unlocking_on_open_replacement_and_drop() {
    let first = PlaySessionId::fresh();
    let second = PlaySessionId::fresh();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let observer = Arc::new(SessionWakeObserver {
        client: Mutex::new(None),
        events: tx,
        count: std::sync::atomic::AtomicUsize::new(0),
    });

    let client = connect_quiet(&listener, quiet_options());
    client.set_waker(std::task::Waker::from(Arc::clone(&observer)));
    let holder = Arc::new(Mutex::new(Some(client)));
    *observer.client.lock().unwrap() = Some(Arc::clone(&holder));

    // Handshake not completed yet: attaching a waker before open does not wake.
    assert_eq!(observer.count.load(Ordering::SeqCst), 0);

    let mut peer = FakePeer::accept(&listener, first);
    assert_eq!(rx.recv_timeout(WAIT), Ok(Some(Some(first))));
    assert_eq!(observer.count.load(Ordering::SeqCst), 1);

    // Repeating the same session in a later ServerHello does not wake.
    peer.send_hello(PROTOCOL_VERSION, first);
    assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
    assert_eq!(observer.count.load(Ordering::SeqCst), 1);

    // Replacing the session wakes once with the new session already readable.
    peer.send_hello(PROTOCOL_VERSION, second);
    assert_eq!(rx.recv_timeout(WAIT), Ok(Some(Some(second))));
    assert_eq!(observer.count.load(Ordering::SeqCst), 2);

    // Dropping a connected client clears its session and wakes once.
    let client = holder.lock().unwrap().take().expect("client held");
    drop(client);
    assert!(rx.recv_timeout(WAIT).is_ok());
    assert_eq!(observer.count.load(Ordering::SeqCst), 3);
    assert!(rx.try_recv().is_err());
}

#[test]
fn waker_set_on_already_connected_client_wakes_immediately_and_again_on_disconnect() {
    let session = PlaySessionId::fresh();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = connect_quiet(&listener, quiet_options());
    let peer = FakePeer::accept(&listener, session);
    assert_eq!(client.wait_connected(WAIT), Ok(session));

    let (tx, rx) = std::sync::mpsc::channel();
    let observer = Arc::new(SessionWakeObserver {
        client: Mutex::new(None),
        events: tx,
        count: std::sync::atomic::AtomicUsize::new(0),
    });
    client.set_waker(std::task::Waker::from(Arc::clone(&observer)));
    assert_eq!(rx.recv_timeout(WAIT), Ok(None));
    assert_eq!(observer.count.load(Ordering::SeqCst), 1);

    // Peer closing the connection clears the session and wakes once; dropping
    // the already-disconnected client afterwards does not wake a second time.
    drop(peer);
    assert!(rx.recv_timeout(WAIT).is_ok());
    assert_eq!(client.session(), None);
    assert_eq!(observer.count.load(Ordering::SeqCst), 2);

    drop(client);
    assert_eq!(observer.count.load(Ordering::SeqCst), 2);
}

fn tcp_closed_within(stream: &mut TcpStream, timeout: Duration) -> bool {
    use std::io::Read;
    stream.set_read_timeout(Some(timeout)).unwrap();
    let mut byte = [0u8; 1];
    match stream.read(&mut byte) {
        Ok(0) => true,
        Ok(_) => false,
        Err(err) => matches!(
            err.kind(),
            io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof
        ),
    }
}

fn assert_client_captures(client: &RemoteInspectionClient, server: &RemoteInspectionServer, query: &[u8], frame: u64) {
    let session = server.session();
    let pending = client
        .try_capture(InspectionRequest {
            session,
            domain: "fixture.remote".to_owned(),
            query: query.to_vec(),
        })
        .expect("enqueues capture");
    let world = World::new();
    let deadline = Instant::now() + WAIT;
    while server.drain_captures(&world, frame) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let snapshot = pending.recv_timeout(WAIT).expect("capture reply arrives");
    assert_eq!(snapshot.session, session);
    assert_eq!(snapshot.frame, frame);
    assert!(snapshot.records[0].payload.starts_with(query));
}

#[test]
fn unauthenticated_connection_flood_caps_workers_and_admits_valid_client() {
    use std::io::Write;

    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let (registry, _) = registry_with_fixture();
    let limits = ServerLimits {
        max_handshakes: 4,
        max_connections: 4,
        handshake_timeout: Duration::from_secs(2),
        idle_timeout: Duration::from_secs(5),
    };
    let server = RemoteInspectionServer::bind_with_limits(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
        session,
        registry,
        limits,
    )
    .expect("server binds");

    let steady_client = RemoteInspectionClient::connect(server.endpoint(), token.clone());
    assert_eq!(steady_client.wait_connected(WAIT), Ok(session));
    assert_eq!(server.active_sessions(), 1);

    let stalled: Vec<TcpStream> = (0..limits.max_handshakes)
        .map(|_| {
            let mut stream = TcpStream::connect(server.local_addr()).unwrap();
            stream.write_all(&16u32.to_be_bytes()).unwrap();
            stream
        })
        .collect();
    let deadline = Instant::now() + WAIT;
    while server.pending_handshakes() < limits.max_handshakes && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.pending_handshakes(), limits.max_handshakes);

    let mut excess: Vec<TcpStream> = (0..16)
        .map(|_| TcpStream::connect(server.local_addr()).unwrap())
        .collect();
    let first_closed = tcp_closed_within(&mut excess[0], Duration::from_millis(200));
    let peak = server.peak_workers();
    assert!(
        peak <= limits.max_handshakes + 1,
        "unauthenticated flood spawned {peak} workers (cap {})",
        limits.max_handshakes + 1
    );
    assert!(
        first_closed,
        "excess unauthenticated connection was not closed promptly"
    );
    for stream in &mut excess[1..] {
        assert!(
            tcp_closed_within(stream, Duration::from_millis(200)),
            "excess unauthenticated connection was not closed promptly"
        );
    }

    // Already-admitted client continues querying while handshake slots are full.
    assert_client_captures(&steady_client, &server, b"during-flood", 11);

    // Once unauthenticated squatters close, handshake admission reopens for new clients.
    drop(stalled);
    let deadline = Instant::now() + WAIT;
    while server.pending_handshakes() != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.pending_handshakes(), 0);

    let fresh_client = RemoteInspectionClient::connect(server.endpoint(), token);
    assert_eq!(fresh_client.wait_connected(WAIT), Ok(session));
    assert_client_captures(&fresh_client, &server, b"after-flood", 12);
    server.shutdown();
}

#[test]
fn authenticated_connection_cap_closes_excess_until_a_slot_frees() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let (registry, _) = registry_with_fixture();
    let limits = ServerLimits {
        max_handshakes: 4,
        max_connections: 2,
        handshake_timeout: Duration::from_secs(2),
        idle_timeout: Duration::from_secs(5),
    };
    let server = RemoteInspectionServer::bind_with_limits(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
        session,
        registry,
        limits,
    )
    .expect("server binds");

    let client_a = RemoteInspectionClient::connect(server.endpoint(), token.clone());
    let client_b = RemoteInspectionClient::connect(server.endpoint(), token.clone());
    assert_eq!(client_a.wait_connected(WAIT), Ok(session));
    assert_eq!(client_b.wait_connected(WAIT), Ok(session));
    assert_eq!(server.active_sessions(), 2);

    let excess_opts = RemoteClientOptions::default().with_connect_timeout(Duration::from_millis(400));
    let client_c = RemoteInspectionClient::connect_with_options(server.endpoint(), token.clone(), excess_opts);
    let excess_result = client_c.wait_connected(Duration::from_millis(600));
    assert!(
        server.active_sessions() <= limits.max_connections,
        "active authenticated sessions {} exceeded cap {}",
        server.active_sessions(),
        limits.max_connections
    );
    assert!(excess_result.is_err(), "excess authenticated client should not connect");
    assert!(
        !client_c.is_auth_refused(),
        "capacity limit must close socket without permanent auth refusal"
    );

    drop(client_a);
    let deadline = Instant::now() + WAIT;
    while server.active_sessions() >= limits.max_connections && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let client_d = RemoteInspectionClient::connect(server.endpoint(), token);
    assert_eq!(client_d.wait_connected(WAIT), Ok(session));
    assert_client_captures(&client_d, &server, b"after-slot-freed", 21);
    server.shutdown();
}

#[test]
fn idle_authenticated_peer_is_dropped_while_pinging_editor_client_survives_long_pause() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let (registry, _) = registry_with_fixture();
    let limits = ServerLimits {
        max_handshakes: 4,
        max_connections: 4,
        handshake_timeout: Duration::from_secs(2),
        idle_timeout: Duration::from_millis(200),
    };
    let server = RemoteInspectionServer::bind_with_limits(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
        session,
        registry,
        limits,
    )
    .expect("server binds");

    let editor_opts = RemoteClientOptions::default()
        .with_keepalive_interval(Duration::from_millis(40))
        .with_stall_timeout(Duration::from_millis(160));
    let editor_client = RemoteInspectionClient::connect_with_options(server.endpoint(), token.clone(), editor_opts);
    assert_eq!(editor_client.wait_connected(WAIT), Ok(session));

    let mut silent_peer = TcpStream::connect(server.local_addr()).unwrap();
    silent_peer.set_read_timeout(Some(WAIT)).unwrap();
    write_frame(
        &mut silent_peer,
        &WireMessage::ClientHello {
            protocol_version: PROTOCOL_VERSION,
            token: *token.as_bytes(),
        },
    )
    .unwrap();
    assert_eq!(
        read_frame(&mut silent_peer, MAX_HANDSHAKE_FRAME_BYTES).unwrap(),
        WireMessage::ServerHello {
            protocol_version: PROTOCOL_VERSION,
            session,
        }
    );
    assert_eq!(server.active_sessions(), 2);

    // Simulate a long pause (> 3x idle_timeout) with no world drain calls.
    std::thread::sleep(Duration::from_millis(650));

    assert!(
        tcp_closed_within(&mut silent_peer, Duration::from_millis(250)),
        "silent authenticated client remained connected past idle timeout (active sessions: {})",
        server.active_sessions()
    );
    let deadline = Instant::now() + WAIT;
    while server.active_sessions() != 1 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.active_sessions(), 1);

    assert_eq!(editor_client.status(), ConnectionStatus::Connected);
    assert_eq!(editor_client.session(), Some(session));
    assert_client_captures(&editor_client, &server, b"after-long-pause", 42);
    server.shutdown();
}

#[test]
fn stalled_unauthenticated_peers_time_out_and_release_handshake_slots() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let (registry, _) = registry_with_fixture();
    let limits = ServerLimits {
        max_handshakes: 2,
        max_connections: 2,
        handshake_timeout: Duration::from_millis(160),
        idle_timeout: Duration::from_secs(5),
    };
    let server = RemoteInspectionServer::bind_with_limits(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
        session,
        registry,
        limits,
    )
    .expect("server binds");

    let mut squatters: Vec<TcpStream> = (0..limits.max_handshakes)
        .map(|_| TcpStream::connect(server.local_addr()).unwrap())
        .collect();
    for stream in &mut squatters {
        assert!(
            tcp_closed_within(stream, Duration::from_millis(600)),
            "stalled handshake was not closed within handshake timeout"
        );
    }
    let deadline = Instant::now() + WAIT;
    while server.pending_handshakes() != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.pending_handshakes(), 0);

    let client = RemoteInspectionClient::connect(server.endpoint(), token);
    assert_eq!(client.wait_connected(WAIT), Ok(session));
    assert_client_captures(&client, &server, b"after-handshake-timeout", 51);
    server.shutdown();
}
