//! The client against peers that misbehave as a remote endpoint might.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};

use acacia_audio::AUDIO_INSPECTION_DOMAIN;
use acacia_inspection::remote::{encode_frame, read_frame, write_frame};
use acacia_inspection::{
    InspectionIdentity, InspectionRecord, InspectionSnapshot, MAX_FRAME_BYTES, MAX_HANDSHAKE_FRAME_BYTES,
    PROTOCOL_VERSION, PlaySessionId, WireMessage,
};
use uuid::Uuid;

use super::*;
use crate::workloads::live_timing::SilentPeer;

#[test]
fn a_stalled_peer_keeps_its_state_and_releases_the_socket() {
    crate::workloads::live_timing::stalled_peer(false);
}

#[test]
fn a_peer_silent_for_too_long_is_left_and_tried_again() {
    let mut peer = SilentPeer::new();
    let mut client = LiveClient::connect(
        endpoint(peer.address()),
        token(),
        LiveOptions {
            give_up_after: Duration::from_millis(150),
            ..quick()
        },
    )
    .unwrap();

    let mut gave_up = false;
    acacia_benchmark_support::wait_until("Only one connection was made", None, || {
        if peer.accepted.len() >= 2 {
            return Some(());
        }

        peer.accept();
        client.update();
        gave_up |= matches!(client.status(), LiveStatus::Waiting { reason: Some(_) });

        None
    });
    assert!(gave_up, "Leaving the peer was reported");
}

/// A peer that never finishes the handshake stalls at `stall_after`, well
/// before it is given up on.
#[test]
fn a_peer_silent_through_the_handshake_stalls_before_it_is_left() {
    let mut peer = SilentPeer::new();
    let mut client = LiveClient::connect(
        endpoint(peer.address()),
        token(),
        LiveOptions {
            give_up_after: Duration::from_secs(1),
            ..quick()
        },
    )
    .unwrap();

    let mut stalled = false;
    acacia_benchmark_support::wait_until("The peer was never left", Some(PATIENCE), || {
        peer.accept();
        client.update();
        match client.status() {
            LiveStatus::Stalled { .. } => stalled = true,
            LiveStatus::Waiting { reason: Some(_) } => return Some(()),
            _ => {}
        }
        None
    });
    assert!(stalled, "The silence was not reported as a stall");
}

enum HandshakePeer {
    Raw(Vec<u8>),
    AfterHello(Vec<u8>),
}

/// Answers either before or after `ServerHello`.
fn scripted_handshake_peer(behavior: HandshakePeer) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let bytes = match behavior {
        HandshakePeer::Raw(b) => (false, b),
        HandshakePeer::AfterHello(b) => (true, b),
    };
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let _ = read_frame(&mut stream, MAX_HANDSHAKE_FRAME_BYTES);
            if !bytes.0 {
                let _ = stream.write_all(&bytes.1);
                let mut eof = [0u8; 1];
                let _ = stream.read(&mut eof);
                continue;
            }
            if write_frame(
                &mut stream,
                &WireMessage::ServerHello {
                    protocol_version: PROTOCOL_VERSION,
                    session: PlaySessionId::fresh(),
                },
            )
            .is_err()
            {
                continue;
            }
            if read_frame(&mut stream, MAX_FRAME_BYTES).is_err() {
                continue;
            }
            let _ = stream.write_all(&bytes.1);
            let mut eof = [0u8; 1];
            let _ = stream.read(&mut eof);
        }
    });
    address
}

fn wire_reply_bytes(msg: &WireMessage) -> Vec<u8> {
    encode_frame(msg).unwrap()
}

#[test]
fn a_peer_making_no_sense_is_dropped_with_the_reason() {
    let garbage_wire_frame = {
        let mut raw = (12u32).to_be_bytes().to_vec();
        raw.extend_from_slice(b"not valid!!!");
        raw
    };
    let bad_audio_payload = wire_reply_bytes(&WireMessage::Reply {
        seq: 1,
        reply: Ok(InspectionSnapshot {
            session: PlaySessionId::fresh(),
            domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
            frame: 1,
            records: vec![InspectionRecord {
                identity: InspectionIdentity {
                    entity: Uuid::nil(),
                    graph_revision: None,
                    execution: Some(1),
                    source_node: None,
                },
                payload: b"not json".to_vec(),
            }],
        }),
    });

    for (behavior, expected) in [
        (HandshakePeer::Raw(garbage_wire_frame), "wire codec error"),
        (HandshakePeer::Raw(u32::MAX.to_be_bytes().to_vec()), "exceeds"),
        (HandshakePeer::AfterHello(bad_audio_payload), "invalid inspection JSON"),
    ] {
        let address = scripted_handshake_peer(behavior);
        let mut client = LiveClient::connect(endpoint(address), token(), quick()).unwrap();
        run_until(
            &mut client,
            || {},
            "the connection ending",
            |client| {
                matches!(
                    client.status(),
                    LiveStatus::Waiting { reason: Some(reason) } if reason.contains(expected)
                )
            },
        );
        assert!(client.observation().is_none());
    }
}

/// Authenticated peer that calls `answer` on each `WireMessage` after `ServerHello`.
fn answering_peer(answer: impl Fn(&WireMessage, PlaySessionId) -> Option<WireMessage> + Send + 'static) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let Ok(WireMessage::ClientHello { .. }) = read_frame(&mut stream, MAX_HANDSHAKE_FRAME_BYTES) else {
                continue;
            };
            let session = PlaySessionId::fresh();
            if write_frame(
                &mut stream,
                &WireMessage::ServerHello {
                    protocol_version: PROTOCOL_VERSION,
                    session,
                },
            )
            .is_err()
            {
                continue;
            }
            while let Ok(msg) = read_frame(&mut stream, MAX_FRAME_BYTES) {
                if let WireMessage::Ping { seq } = msg {
                    if write_frame(&mut stream, &WireMessage::Pong { seq }).is_err() {
                        break;
                    }
                    continue;
                }
                let Some(reply) = answer(&msg, session) else {
                    break;
                };
                if write_frame(&mut stream, &reply).is_err() {
                    break;
                }
            }
        }
    });
    address
}

#[test]
fn a_connection_that_ends_loses_the_edit_on_the_wire_and_does_not_resend_it() {
    let audio = Audio::with_queue(16);
    let server = service();
    let mut probe = LiveClient::connect(endpoint(server.local_addr()), token(), quick()).unwrap();
    let mut audio_poll = audio;
    run_until(
        &mut probe,
        || {
            audio_poll.poll(&server);
        },
        "a snapshot to serve",
        |client| client.observation().is_some(),
    );
    let payload = probe.observation().unwrap().snapshot.to_json().unwrap();
    drop(probe);

    let edits = Arc::new(AtomicUsize::new(0));
    let seen = edits.clone();
    let peer = answering_peer(move |msg, session| match msg {
        WireMessage::Capture { seq, .. } => Some(WireMessage::Reply {
            seq: *seq,
            reply: Ok(InspectionSnapshot {
                session,
                domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                frame: 1,
                records: vec![InspectionRecord {
                    identity: InspectionIdentity {
                        entity: Uuid::nil(),
                        graph_revision: None,
                        execution: Some(7),
                        source_node: None,
                    },
                    payload: payload.clone(),
                }],
            }),
        }),
        WireMessage::Command { .. } => {
            seen.fetch_add(1, Ordering::SeqCst);
            None
        }
        _ => None,
    });

    let mut client = LiveClient::connect(endpoint(peer), token(), quick()).unwrap();
    run_until(
        &mut client,
        || {},
        "the peer's runtime",
        |client| observed_runtime(client) == Some(7),
    );
    let id = client.send(volume()).unwrap();
    run_until(
        &mut client,
        || {},
        "the loss",
        |client| matches!(client.command(id), Some(LiveCommandState::Lost { .. })),
    );

    let sequence = client.observation().unwrap().sequence;
    run_until(
        &mut client,
        || {},
        "the client back on its feet",
        |client| {
            client.observation().unwrap().sequence > sequence && matches!(client.status(), LiveStatus::Connected { .. })
        },
    );
    assert_eq!(edits.load(Ordering::SeqCst), 1, "The edit was not sent again");
}

#[test]
fn unanswered_edits_are_bounded() {
    let mut audio = Audio::with_queue(16);
    let server = service();
    let mut client = LiveClient::connect(endpoint(server.local_addr()), token(), quick()).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&server);
        },
        "an observation",
        |client| client.observation().is_some(),
    );
    // The game stops polling here, so nothing more is answered.
    let mut sent = 0;
    while client.send(volume()).is_ok() {
        sent += 1;
        assert!(sent <= 1024, "The queue never filled");
    }
    assert!(sent > 0);
    assert!(client.send(volume()).unwrap_err().contains("not answering fast enough"));
}
