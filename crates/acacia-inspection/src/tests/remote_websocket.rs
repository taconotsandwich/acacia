use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acacia_ecs::World;
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};
use uuid::Uuid;

use crate::remote::server::ServerLimits;
use crate::remote::wire::{decode_frame, encode_frame};
use crate::remote::{SingleReadStream, poll_websocket_message};
use crate::{
    InspectToken, InspectionProvider, InspectionProviderError, InspectionRecord, InspectionRegistry, InspectionRequest,
    MAX_FRAME_BYTES, PROTOCOL_VERSION, PlaySessionId, RemoteEndpoint, RemoteInspectConfig, RemoteInspectionClient,
    RemoteInspectionServer, WireMessage, identity,
};

const WAIT: Duration = Duration::from_secs(3);

struct EchoProvider;

impl InspectionProvider for EchoProvider {
    fn domain(&self) -> &str {
        "fixture.ws"
    }

    fn capture(&self, _world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload: query.to_vec(),
        }])
    }
}

fn registry_with_echo() -> InspectionRegistry {
    let mut registry = InspectionRegistry::new();
    registry.register(EchoProvider);
    registry
}

fn masked_frame(first_byte: u8, payload: &[u8]) -> Vec<u8> {
    let mask = [0x9au8, 0xbc, 0xde, 0xf0];
    let mut out = Vec::with_capacity(14 + payload.len());
    out.push(first_byte);
    let len = payload.len();
    if len <= 125 {
        out.push(0x80 | (len as u8));
    } else if len <= u16::MAX as usize {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    for (idx, &byte) in payload.iter().enumerate() {
        out.push(byte ^ mask[idx & 3]);
    }
    out
}

fn tcp_closed_within(stream: &mut TcpStream, timeout: Duration) -> bool {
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

#[test]
fn websocket_peer_dripping_client_hello_times_out_and_frees_handshake_slot() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let limits = ServerLimits {
        max_handshakes: 1,
        max_connections: 2,
        handshake_timeout: Duration::from_millis(80),
        idle_timeout: Duration::from_secs(5),
    };
    let server = RemoteInspectionServer::bind_with_limits(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
        session,
        registry_with_echo(),
        limits,
    )
    .expect("server binds");

    let tcp = TcpStream::connect(server.local_addr()).unwrap();
    tcp.set_nodelay(true).unwrap();
    tcp.set_read_timeout(Some(WAIT)).unwrap();
    tcp.set_write_timeout(Some(WAIT)).unwrap();
    let url = format!("ws://{}/", server.local_addr());
    let (ws, _) = tungstenite::client(url, tcp).expect("websocket upgrade succeeds");
    let mut raw = ws.into_inner();
    raw.set_nodelay(true).unwrap();

    let hello = encode_frame(&WireMessage::ClientHello {
        protocol_version: PROTOCOL_VERSION,
        token: *token.as_bytes(),
    })
    .unwrap();
    let frame = masked_frame(0x82, &hello);

    // Drip 1 byte every 5 ms (faster than the 15 ms socket read timeout) so the
    // full 44-byte ClientHello frame spans ~220 ms > 80 ms handshake_timeout.
    let stop_drip = Arc::new(AtomicBool::new(false));
    let mut writer = raw.try_clone().unwrap();
    let stop_flag = Arc::clone(&stop_drip);
    let dripper = std::thread::spawn(move || {
        for byte in frame {
            if stop_flag.load(Ordering::Relaxed) || writer.write_all(&[byte]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });

    let closed = tcp_closed_within(&mut raw, Duration::from_millis(400));
    stop_drip.store(true, Ordering::Relaxed);
    let _ = dripper.join();

    assert!(
        closed,
        "dripping websocket peer was not dropped after handshake timeout (active sessions: {}, pending handshakes: {})",
        server.active_sessions(),
        server.pending_handshakes()
    );
    assert_eq!(
        server.active_sessions(),
        0,
        "dripping websocket peer must not be admitted after handshake timeout"
    );

    let deadline = Instant::now() + WAIT;
    while server.pending_handshakes() != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.pending_handshakes(), 0);

    let endpoint = RemoteEndpoint::WebSocket(format!("ws://{}/", server.local_addr()));
    let client = RemoteInspectionClient::connect(endpoint, token);
    assert_eq!(client.wait_connected(WAIT), Ok(session));
    let pending = client
        .try_capture(InspectionRequest {
            session,
            domain: "fixture.ws".to_owned(),
            query: b"after-drip".to_vec(),
        })
        .expect("enqueues capture");
    let world = World::new();
    let deadline = Instant::now() + WAIT;
    while server.drain_captures(&world, 1) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let snapshot = pending.recv_timeout(WAIT).expect("capture succeeds");
    assert_eq!(snapshot.records[0].payload, b"after-drip");
    server.shutdown();
}

#[test]
fn large_websocket_frame_sent_in_small_pieces_arrives_whole() {
    let session = PlaySessionId::fresh();
    let token = InspectToken::generate();
    let server = RemoteInspectionServer::bind(
        RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
        session,
        registry_with_echo(),
    )
    .expect("server binds");

    let tcp = TcpStream::connect(server.local_addr()).unwrap();
    tcp.set_nodelay(true).unwrap();
    tcp.set_read_timeout(Some(WAIT)).unwrap();
    tcp.set_write_timeout(Some(WAIT)).unwrap();
    let url = format!("ws://{}/", server.local_addr());
    let (mut ws, _) = tungstenite::client(url, tcp).expect("websocket upgrade succeeds");
    let hello = encode_frame(&WireMessage::ClientHello {
        protocol_version: PROTOCOL_VERSION,
        token: *token.as_bytes(),
    })
    .unwrap();
    ws.send(Message::Binary(hello.into())).unwrap();
    let reply_bytes = match ws.read().unwrap() {
        Message::Binary(bytes) => bytes,
        other => panic!("expected ServerHello binary frame, got {other:?}"),
    };
    assert_eq!(
        decode_frame(&reply_bytes, MAX_FRAME_BYTES).unwrap(),
        WireMessage::ServerHello {
            protocol_version: PROTOCOL_VERSION,
            session,
        }
    );

    let mut raw = ws.into_inner();
    raw.set_nodelay(true).unwrap();
    let query: Vec<u8> = (0..(200 * 1024)).map(|i| ((i * 31 + 7) % 251) as u8).collect();
    let capture = WireMessage::Capture {
        seq: 77,
        request: InspectionRequest {
            session,
            domain: "fixture.ws".to_owned(),
            query: query.clone(),
        },
    };
    let wire_frame = masked_frame(0x82, &encode_frame(&capture).unwrap());

    // Split both the 14-byte masked 64-bit WebSocket header and the 200 KiB
    // payload across many small writes so the server reassembles across polls.
    for slice in [&wire_frame[..3], &wire_frame[3..8], &wire_frame[8..14]] {
        raw.write_all(slice).unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    for chunk in wire_frame[14..].chunks(2048) {
        raw.write_all(chunk).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }

    let world = World::new();
    let deadline = Instant::now() + WAIT;
    while server.drain_captures(&world, 99) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }

    let mut ws = WebSocket::from_raw_socket(raw, Role::Client, None);
    let reply_bytes = match ws.read().unwrap() {
        Message::Binary(bytes) => bytes,
        other => panic!("expected Reply binary frame, got {other:?}"),
    };
    match decode_frame(&reply_bytes, MAX_FRAME_BYTES).unwrap() {
        WireMessage::Reply {
            seq: 77,
            reply: Ok(snapshot),
        } => {
            assert_eq!(snapshot.session, session);
            assert_eq!(snapshot.frame, 99);
            assert_eq!(snapshot.records[0].payload, query);
        }
        other => panic!("expected Reply(Ok), got {other:?}"),
    }
    server.shutdown();
}

struct ChunkedStream {
    input: Vec<u8>,
    pos: usize,
    chunk_size: usize,
    read_calls: usize,
    written: Vec<u8>,
}

impl ChunkedStream {
    fn new(input: Vec<u8>, chunk_size: usize) -> Self {
        Self {
            input,
            pos: 0,
            chunk_size,
            read_calls: 0,
            written: Vec::new(),
        }
    }
}

impl Read for ChunkedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_calls += 1;
        if self.pos >= self.input.len() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "end of chunked test data"));
        }
        let available = self.input.len() - self.pos;
        let n = available.min(self.chunk_size).min(buf.len());
        buf[..n].copy_from_slice(&self.input[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl Write for ChunkedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn single_read_stream_caps_reads_per_poll_and_reassembles_fragmented_and_large_frames() {
    let mut wire = Vec::new();
    // 1. Control Ping frame (FIN=1, opcode=0x9).
    wire.extend_from_slice(&masked_frame(0x89, b"hb"));
    // 2. Fragmented binary message carrying WireMessage::Ping { seq: 123 }.
    let ping_msg = WireMessage::Ping { seq: 123 };
    let ping_bytes = encode_frame(&ping_msg).unwrap();
    let split_a = ping_bytes.len() / 3;
    let split_b = (ping_bytes.len() * 2) / 3;
    wire.extend_from_slice(&masked_frame(0x02, &ping_bytes[..split_a]));
    wire.extend_from_slice(&masked_frame(0x00, &ping_bytes[split_a..split_b]));
    wire.extend_from_slice(&masked_frame(0x80, &ping_bytes[split_b..]));
    // 3. Large 160 KiB binary message (> 128 KiB tungstenite default read buffer).
    let large_query: Vec<u8> = (0..(160 * 1024)).map(|i| ((i * 17 + 3) % 251) as u8).collect();
    let large_msg = WireMessage::Capture {
        seq: 5,
        request: InspectionRequest {
            session: PlaySessionId::fresh(),
            domain: "fixture.ws".to_owned(),
            query: large_query,
        },
    };
    wire.extend_from_slice(&masked_frame(0x82, &encode_frame(&large_msg).unwrap()));

    // Before arming, reads are unrestricted (used by WebSocket upgrade handshake).
    let mut unguarded = SingleReadStream::new(ChunkedStream::new(vec![1, 2, 3, 4], 2));
    let mut buf = [0u8; 4];
    assert_eq!(unguarded.read(&mut buf).unwrap(), 2);
    assert_eq!(unguarded.read(&mut buf).unwrap(), 2);
    unguarded.disarm();
    assert_eq!(unguarded.read(&mut buf).unwrap_err().kind(), io::ErrorKind::WouldBlock);

    let stream = SingleReadStream::new(ChunkedStream::new(wire, 1024));
    let mut socket = WebSocket::from_raw_socket(stream, Role::Server, None);
    let mut received = Vec::new();
    let mut polls = 0usize;
    while received.len() < 2 {
        let before = socket.get_ref().get_ref().read_calls;
        if let Some(msg) = poll_websocket_message(&mut socket, MAX_FRAME_BYTES).expect("poll succeeds") {
            received.push(msg);
        }
        let after = socket.get_ref().get_ref().read_calls;
        assert!(
            after - before <= 1,
            "poll_websocket_message performed {} underlying reads (expected at most 1)",
            after - before
        );
        polls += 1;
        assert!(polls < 1000, "failed to reassemble frames within 1000 polls");
    }

    assert_eq!(received, vec![ping_msg, large_msg]);
    assert!(
        polls > 100,
        "expected large frame to span > 100 single-read polls, got {polls}"
    );
    let written = &socket.get_ref().get_ref().written;
    assert!(
        written.ends_with(b"hb"),
        "expected Pong response for Ping frame to be written through adapter"
    );
}
