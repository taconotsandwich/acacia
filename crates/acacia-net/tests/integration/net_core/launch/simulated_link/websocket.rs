use std::net::TcpStream;

use super::*;
use crate::net_core::Numbered;
use acacia_net::core::codec::{decode_payload, encode, try_decode_frame};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bytes::Bytes;
use tokio_tungstenite::tungstenite::{self, Message, WebSocket};

/// The next frame the server sent.
fn next_frame(socket: &mut WebSocket<TcpStream>) -> Bytes {
    loop {
        if let Message::Binary(frame) = socket.read().expect("the server sends a frame") {
            return frame;
        }
    }
}

/// The first frame a client sends: its join ticket as a control record.
fn authentication() -> Bytes {
    let ticket_bytes = URL_SAFE_NO_PAD
        .decode(ticket().export_base64_url())
        .expect("an exported ticket is base64url");
    let mut payload = vec![2];
    payload.extend_from_slice(&ticket_bytes);
    let mut frame = vec![0x80, 0];
    frame.extend_from_slice(&0_u64.to_be_bytes());
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    frame.extend(payload);
    frame.into()
}

/// How long a number takes to the server at `endpoint` and back.
fn client_round_trip(endpoint: &NetworkEndpoint) -> Duration {
    let stream = TcpStream::connect((endpoint.host(), endpoint.port())).expect("the listener accepts");
    stream.set_read_timeout(Some(START_TIMEOUT)).unwrap();
    let (mut socket, _) = tungstenite::client::client(endpoint.to_string(), stream).expect("the upgrade succeeds");
    socket.send(Message::Binary(authentication())).unwrap();
    let assignment = next_frame(&mut socket);
    assert_eq!(assignment[0], 0x80, "the server first tells a client its identity");

    let sent = Instant::now();
    let number = encode(ChannelKind::ReliableOrdered, &Numbered { n: 1 }).unwrap();
    socket.send(Message::Binary(number)).unwrap();
    let mut reply = next_frame(&mut socket);
    let took = sent.elapsed();
    let frame = try_decode_frame(&mut reply).unwrap().expect("a whole frame");
    let number: Numbered = decode_payload(&frame.header, &frame.payload).unwrap();
    assert_eq!(number, Numbered { n: 2 });
    took
}

#[test]
fn a_websocket_round_trip_takes_the_latency_of_its_server_twice() {
    let (mut server, reply) = peer(
        NetPlugin::new().same_thread(),
        launch_values(&[("net.sim.latency", LATENCY)]),
    );
    let endpoint = listen(&server, "ws://127.0.0.1:0").remove(0);
    server.update();

    let client = std::thread::spawn(move || client_round_trip(&endpoint));
    while !client.is_finished() {
        server.update();
        if let Some((from, number)) = received(&server) {
            assert_eq!(number, 1);
            reply.send(from, Numbered { n: 2 }).expect("the server replies");
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    let took = client.join().expect("the client had its reply");
    assert!(took >= LEAST, "{took:?}");
}
