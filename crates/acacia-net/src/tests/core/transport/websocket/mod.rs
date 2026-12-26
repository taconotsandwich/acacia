use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use futures::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

use super::*;
use crate::core::auth::{AuthResult, RejectReason};
use crate::core::codec::encode_assign_client_id;
use crate::core::join_ticket::MIN_JOIN_TICKET_BYTES;

struct Verifier(AtomicUsize);
impl AuthHandler for Verifier {
    fn authorize(&self, _addr: SocketAddr, token: &[u8]) -> AuthResult {
        self.0.fetch_add(1, Ordering::Relaxed);
        if token == vec![7; MIN_JOIN_TICKET_BYTES] {
            AuthResult::Accept(ClientData::default())
        } else {
            AuthResult::Reject(RejectReason::new("test credential rejected"))
        }
    }
}

fn listener_config() -> WebSocketServerConfig {
    WebSocketServerConfig::new("/game", WebSocketServerSecurity::local_development())
        .unwrap()
        .with_allowed_origins(vec!["https://game.example".into()])
        .unwrap()
}

fn listener() -> (WebSocketTransport, Arc<Verifier>, Runtime) {
    let verifier = Arc::new(Verifier(AtomicUsize::new(0)));
    let server =
        WebSocketTransport::listen("127.0.0.1:0".parse().unwrap(), listener_config(), verifier.clone()).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    (server, verifier, runtime)
}

fn listener_with_byte_budget(inbound_byte_budget: usize) -> (WebSocketTransport, Arc<Verifier>, Runtime) {
    let verifier = Arc::new(Verifier(AtomicUsize::new(0)));
    let server = WebSocketTransport::listen_with_byte_budget(
        "127.0.0.1:0".parse().unwrap(),
        listener_config(),
        verifier.clone(),
        inbound_byte_budget,
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    (server, verifier, runtime)
}

async fn connect(
    address: SocketAddr,
    origin: &str,
) -> Result<WebSocketStream<TcpStream>, tokio_tungstenite::tungstenite::Error> {
    let stream = TcpStream::connect(address).await.unwrap();
    let mut request = format!("ws://{address}/game").into_client_request().unwrap();
    request.headers_mut().insert("Origin", origin.parse().unwrap());
    tokio_tungstenite::client_async(request, stream)
        .await
        .map(|(socket, _)| socket)
}

fn frame(flags: u8, type_id: u64, payload: &[u8]) -> Bytes {
    let mut bytes = vec![flags, 0];
    bytes.extend_from_slice(&type_id.to_be_bytes());
    bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    bytes.extend_from_slice(payload);
    bytes.into()
}

fn authentication(value: u8) -> Bytes {
    let mut ticket = vec![2];
    ticket.extend(vec![value; MIN_JOIN_TICKET_BYTES]);
    frame(0x80, 0, &ticket)
}

fn events(server: &mut WebSocketTransport) -> Vec<TransportEvent<u64>> {
    let mut events = Vec::new();
    server.poll(&mut TransportContext::new(&mut events, Duration::from_secs(2)));
    events
}

fn authenticated(server: &mut WebSocketTransport, runtime: &Runtime) -> (WebSocketStream<TcpStream>, u64) {
    let mut socket = runtime
        .block_on(connect(server.local_addr(), "https://game.example"))
        .unwrap();
    runtime
        .block_on(socket.send(Message::Binary(authentication(7))))
        .unwrap();
    let events = events(server);
    let [TransportEvent::Connected { conn, .. }] = events.as_slice() else {
        panic!("unexpected events {events:?}");
    };
    (socket, *conn)
}

#[test]
fn principal_survives_connected_and_disconnected_in_one_poll_batch() {
    let (mut server, _, runtime) = listener();
    runtime.block_on(async {
        let mut socket = connect(server.local_addr(), "https://game.example").await.unwrap();
        socket.send(Message::Binary(authentication(7))).await.unwrap();
        socket.close(None).await.unwrap();
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while server.inbound.len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    let batch = events(&mut server);
    let [
        TransportEvent::Connected { conn, .. },
        TransportEvent::Disconnected { .. },
    ] = batch.as_slice()
    else {
        panic!("unexpected events {batch:?}");
    };
    assert!(server.take_client_data(*conn).is_some());
    let mut next = Vec::new();
    server.poll(&mut TransportContext::new(&mut next, Duration::ZERO));
    assert!(server.peers.is_empty());
}

#[test]
fn full_server_rejects_before_redeeming_ticket_and_recovers_after_disconnect() {
    let (mut server, verifier, runtime) = listener();
    let peers: Vec<_> = (0..MAX_PEERS).map(|_| authenticated(&mut server, &runtime)).collect();
    let mut rejected = runtime
        .block_on(connect(server.local_addr(), "https://game.example"))
        .unwrap();
    runtime.block_on(async {
        rejected.send(Message::Binary(authentication(7))).await.unwrap();
        let close = tokio::time::timeout(Duration::from_secs(2), rejected.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(matches!(close, Message::Close(Some(frame))
            if frame.code == tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::Again));
    });
    assert_eq!(verifier.0.load(Ordering::Relaxed), MAX_PEERS);
    server.disconnect(peers[0].1);
    assert!(
        events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Disconnected { conn, .. } if *conn == peers[0].1))
    );
    let (_socket, _connection) = authenticated(&mut server, &runtime);
    assert_eq!(verifier.0.load(Ordering::Relaxed), MAX_PEERS + 1);
}

#[test]
fn authenticated_websocket_uses_native_frames_and_publishes_principal_first() {
    let (mut server, verifier, runtime) = listener();
    let (mut socket, conn) = authenticated(&mut server, &runtime);
    assert_eq!(verifier.0.load(Ordering::Relaxed), 1);
    assert!(server.take_client_data(conn).is_some());
    assert!(server.take_client_data(conn).is_none());
    let assignment = encode_assign_client_id(0x0102_0304_0506_0708);
    assert_eq!(
        assignment.as_ref(),
        &[128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 1, 1, 2, 3, 4, 5, 6, 7, 8]
    );
    server
        .send(conn, ChannelKind::ReliableOrdered, assignment.clone())
        .unwrap();
    let received = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    });
    assert_eq!(received.into_data(), assignment);
    let message = frame(0, 0x0102_0304_0506_0708, b"abc");
    runtime.block_on(socket.send(Message::Binary(message.clone()))).unwrap();
    let events = events(&mut server);
    let [TransportEvent::Received { bytes, channel, .. }] = events.as_slice() else {
        panic!("unexpected events {events:?}");
    };
    assert_eq!(*channel, ChannelKind::ReliableOrdered);
    assert_eq!(*bytes, message);
    assert!(server.send(conn, ChannelKind::Unreliable, message).is_err());
    server.disconnect(conn);
    let closed = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
    });
    assert!(matches!(closed, Some(Ok(Message::Close(_)))));
}

#[test]
fn rejected_origin_and_ticket_never_publish_a_peer() {
    let (mut server, verifier, runtime) = listener();
    assert!(
        runtime
            .block_on(connect(server.local_addr(), "https://other.example"))
            .is_err()
    );
    assert_eq!(verifier.0.load(Ordering::Relaxed), 0);
    let mut socket = runtime
        .block_on(connect(server.local_addr(), "https://game.example"))
        .unwrap();
    runtime
        .block_on(socket.send(Message::Binary(authentication(9))))
        .unwrap();
    let closed = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
    });
    assert!(!matches!(closed, Some(Ok(Message::Binary(_)))));
    let mut queued = Vec::new();
    server.poll(&mut TransportContext::new(&mut queued, Duration::ZERO));
    assert!(queued.is_empty());
    assert_eq!(verifier.0.load(Ordering::Relaxed), 1);
}

#[test]
fn malformed_application_frame_disconnects_without_delivering_payload() {
    let (mut server, _, runtime) = listener();
    let (mut socket, _) = authenticated(&mut server, &runtime);
    let mut bytes = frame(0, 1, b"bad").to_vec();
    bytes[1] = ChannelKind::Unreliable.as_u8();
    runtime.block_on(socket.send(Message::Binary(bytes.into()))).unwrap();
    let queued = events(&mut server);
    assert!(matches!(queued.as_slice(), [TransportEvent::Disconnected { .. }]));
}

/// Sends `messages` from one peer to a server that is not polled, until they
/// take all the room there is for messages the engine has not taken.
fn flood(server: &mut WebSocketTransport, runtime: &Runtime, messages: &[Bytes]) -> (WebSocketStream<TcpStream>, u64) {
    let (mut socket, conn) = authenticated(server, runtime);
    runtime.block_on(async {
        for message in messages {
            socket.feed(Message::Binary(message.clone())).await.unwrap();
        }
        socket.flush().await.unwrap();
    });
    let queued = messages.len().min(INBOUND_QUEUE_CAPACITY);
    let deadline = Instant::now() + Duration::from_secs(20);
    while server.inbound.len() < queued {
        assert!(Instant::now() < deadline, "{} messages queued", server.inbound.len());
        std::thread::sleep(Duration::from_millis(1));
    }
    (socket, conn)
}

fn assert_open(runtime: &Runtime, socket: &mut WebSocketStream<TcpStream>) {
    let closed = runtime.block_on(async { tokio::time::timeout(Duration::from_millis(200), socket.next()).await });
    assert!(closed.is_err(), "the server closed the connection: {closed:?}");
}

/// Polls until `count` messages arrived, from peers that all stay connected.
fn receive(server: &mut WebSocketTransport, count: usize) -> Vec<(u64, Bytes)> {
    let mut received = Vec::new();
    while received.len() < count {
        let events = events(server);
        assert!(!events.is_empty(), "{} of {count} messages arrived", received.len());
        received.extend(events.into_iter().map(|event| match event {
            TransportEvent::Received { conn, bytes, .. } => (conn, bytes),
            event => panic!("unexpected event {event:?}"),
        }));
    }
    received
}

/// One peer takes all the room with `messages`, and another then sends one.
fn assert_all_arrive_on(mut server: WebSocketTransport, runtime: Runtime, messages: &[Bytes]) {
    let (mut other, other_conn) = authenticated(&mut server, &runtime);
    let (mut socket, conn) = flood(&mut server, &runtime, messages);

    let message = frame(0, 2, b"other");
    runtime.block_on(other.send(Message::Binary(message.clone()))).unwrap();
    assert_open(&runtime, &mut other);
    assert_open(&runtime, &mut socket);

    let received = receive(&mut server, messages.len() + 1);
    let from = |peer| {
        received
            .iter()
            .filter(move |(conn, _)| *conn == peer)
            .map(|(_, bytes)| bytes)
    };
    assert!(from(conn).eq(messages));
    assert!(from(other_conn).eq([&message]));
}

#[test]
fn a_peer_that_fills_the_queue_closes_no_connection() {
    let (server, _, runtime) = listener();
    assert_all_arrive_on(server, runtime, &vec![frame(0, 1, b""); INBOUND_QUEUE_CAPACITY + 1]);
}

#[test]
fn a_peer_that_fills_the_byte_budget_closes_no_connection() {
    const TEST_FRAME_BYTES: usize = 8 * 1024;
    const TEST_BYTE_BUDGET: usize = 4 * TEST_FRAME_BYTES;

    let (server, _, runtime) = listener_with_byte_budget(TEST_BYTE_BUDGET);
    let payload = vec![0; TEST_FRAME_BYTES - frame(0, 1, b"").len()];
    assert_all_arrive_on(
        server,
        runtime,
        &vec![frame(0, 1, &payload); TEST_BYTE_BUDGET / TEST_FRAME_BYTES],
    );
}

#[test]
fn a_peer_joins_while_another_takes_all_the_room() {
    let (mut server, _, runtime) = listener();
    let messages = vec![frame(0, 1, b""); INBOUND_QUEUE_CAPACITY];
    let (_socket, _) = flood(&mut server, &runtime, &messages);

    let mut joining = runtime
        .block_on(connect(server.local_addr(), "https://game.example"))
        .unwrap();
    runtime
        .block_on(joining.send(Message::Binary(authentication(7))))
        .unwrap();
    assert_open(&runtime, &mut joining);

    let mut arrived = Vec::new();
    while arrived.len() <= messages.len() {
        let events = events(&mut server);
        assert!(!events.is_empty(), "{} events arrived", arrived.len());
        arrived.extend(events);
    }
    assert!(matches!(arrived.last(), Some(TransportEvent::Connected { .. })));
}

#[test]
fn a_peer_whose_message_waits_for_room_can_be_disconnected() {
    let (mut server, _, runtime) = listener();
    let messages = vec![frame(0, 1, b""); INBOUND_QUEUE_CAPACITY + 1];
    let (mut socket, conn) = flood(&mut server, &runtime, &messages);
    assert_open(&runtime, &mut socket);

    server.disconnect(conn);
    let closed = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
    });
    assert!(matches!(closed, Some(Ok(Message::Close(_)))), "{closed:?}");
}

#[test]
fn shutdown_releases_listener_inside_another_tokio_runtime() {
    let (server, _, runtime) = listener();
    let address = server.local_addr();
    let started = Instant::now();
    runtime.block_on(async {
        drop(server);
    });
    assert!(started.elapsed() < Duration::from_secs(1));
    let listener = std::net::TcpListener::bind(address).unwrap();
    drop(listener);
}

#[cfg(feature = "quic")]
#[test]
fn tls_websocket_accepts_a_verified_client() {
    use super::super::quic::QuicLocalDevelopmentIdentity;
    use rustls::pki_types::{CertificateDer, ServerName};
    let identity = QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let security = WebSocketServerSecurity::tls(
        vec![identity.certificate_der().to_vec()],
        identity.private_key_der().to_vec(),
    )
    .unwrap();
    let config = WebSocketServerConfig::new("/game", security).unwrap();
    let mut server = WebSocketTransport::listen(
        "127.0.0.1:0".parse().unwrap(),
        config,
        Arc::new(Verifier(AtomicUsize::new(0))),
    )
    .unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from(identity.certificate_der().to_vec()))
        .unwrap();
    let tls = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut socket = runtime.block_on(async {
        let tcp = TcpStream::connect(server.local_addr()).await.unwrap();
        let stream = tokio_rustls::TlsConnector::from(Arc::new(tls))
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await
            .unwrap();
        let (mut socket, _) =
            tokio_tungstenite::client_async(format!("wss://localhost:{}/game", server.local_addr().port()), stream)
                .await
                .unwrap();
        socket.send(Message::Binary(authentication(7))).await.unwrap();
        socket
    });
    assert!(matches!(
        events(&mut server).as_slice(),
        [TransportEvent::Connected { .. }]
    ));
    runtime.block_on(socket.close(None)).unwrap();
}
