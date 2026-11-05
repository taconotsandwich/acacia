//! The client against peers that misbehave as a real game might.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use super::*;

/// Accepts every connection and never says a word.
struct SilentPeer {
    listener: TcpListener,
    accepted: Vec<TcpStream>,
}

impl SilentPeer {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self {
            listener,
            accepted: Vec::new(),
        }
    }

    fn address(&self) -> SocketAddr {
        self.listener.local_addr().unwrap()
    }

    fn accept(&mut self) {
        if let Ok((stream, _)) = self.listener.accept() {
            // On macOS a socket inherits its listener's non-blocking mode, on
            // Linux it does not, and only a blocking one has a read timeout.
            stream.set_nonblocking(false).unwrap();
            self.accepted.push(stream);
        }
    }
}

#[test]
fn a_stalled_peer_costs_the_caller_nothing() {
    let mut peer = SilentPeer::new();
    let mut client = LiveClient::connect(endpoint(peer.address(), TOKEN), quick()).unwrap();

    // What a frame calls, against a peer that will never answer. Each call has
    // to come back in far less than the peer's silence, and over the whole run
    // the slowest stays under a frame even on a machine that is building.
    let mut slowest = Duration::ZERO;
    let started = Instant::now();
    let mut frames = 0;
    while started.elapsed() < Duration::from_millis(400) {
        peer.accept();
        let call = Instant::now();
        client.update();
        let _ = client.status();
        let _ = client.observation();
        let _ = client.send(volume());
        slowest = slowest.max(call.elapsed());
        frames += 1;
        sleep(Duration::from_millis(2));
    }
    assert!(
        slowest < Duration::from_millis(50),
        "A frame took {slowest:?}"
    );
    assert!(frames > 20, "Only {frames} frames ran");
    assert_eq!(peer.accepted.len(), 1);
    assert!(
        matches!(client.status(), LiveStatus::Stalled { .. }),
        "{:?}",
        client.status()
    );
    assert!(client.observation().is_none());

    // Letting go of the client does not wait for the peer either, and the
    // socket closes soon after.
    let drop_started = Instant::now();
    drop(client);
    assert!(drop_started.elapsed() < Duration::from_millis(50));
    let stream = &mut peer.accepted[0];
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    assert!(!bytes.is_empty(), "The request did reach the peer");
}

#[test]
fn a_peer_silent_for_too_long_is_left_and_tried_again() {
    let mut peer = SilentPeer::new();
    let mut client = LiveClient::connect(
        endpoint(peer.address(), TOKEN),
        LiveOptions {
            give_up_after: Duration::from_millis(150),
            ..quick()
        },
    )
    .unwrap();
    let deadline = Instant::now() + PATIENCE;
    let mut gave_up = false;
    while peer.accepted.len() < 2 {
        peer.accept();
        client.update();
        gave_up |= matches!(client.status(), LiveStatus::Waiting { reason: Some(_) });
        assert!(Instant::now() < deadline, "Only one connection was made");
        sleep(Duration::from_millis(1));
    }
    assert!(gave_up, "Leaving the peer was reported");
}

/// Answers each request with what `answer` makes of it, and closes when told
/// nothing should follow.
fn answering_peer(
    answer: impl Fn(&AudioLiveRequest) -> Option<Vec<u8>> + Send + 'static,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            loop {
                let mut header = [0; 4];
                if stream.read_exact(&mut header).is_err() {
                    break;
                }
                let mut body = vec![0; u32::from_le_bytes(header) as usize];
                if stream.read_exact(&mut body).is_err() {
                    break;
                }
                let request: AudioLiveRequest = serde_json::from_slice(&body).unwrap();
                let Some(reply) = answer(&request) else { break };
                if stream.write_all(&reply).is_err() {
                    break;
                }
            }
        }
    });
    address
}

fn frame(bytes: &[u8]) -> Vec<u8> {
    let mut framed = (bytes.len() as u32).to_le_bytes().to_vec();
    framed.extend_from_slice(bytes);
    framed
}

#[test]
fn a_peer_making_no_sense_is_dropped_with_the_reason() {
    for (answer, expected) in [
        (frame(b"not json"), "nonsense"),
        (u32::MAX.to_le_bytes().to_vec(), "bytes"),
        (
            frame(
                &serde_json::to_vec(&AudioLiveResponse {
                    id: u64::MAX,
                    runtime: 1,
                    outcome: AudioLiveOutcome::Error {
                        code: AudioLiveErrorCode::InvalidRequest,
                        message: String::new(),
                    },
                })
                .unwrap(),
            ),
            "answered request",
        ),
    ] {
        let address = answering_peer(move |_| Some(answer.clone()));
        let mut client = LiveClient::connect(endpoint(address, TOKEN), quick()).unwrap();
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

#[test]
fn a_connection_that_ends_loses_the_edit_on_the_wire_and_does_not_resend_it() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let mut audio = Audio::with_queue(16);
    let snapshot_source = service();
    let address = snapshot_source.status().address;
    let mut source = snapshot_source;
    let mut probe = LiveClient::connect(endpoint(address, TOKEN), quick()).unwrap();
    run_until(
        &mut probe,
        || {
            audio.poll(&mut source);
        },
        "a snapshot to serve",
        |client| client.observation().is_some(),
    );
    let snapshot = probe.observation().unwrap().snapshot.clone();
    drop(probe);

    let edits = Arc::new(AtomicUsize::new(0));
    let seen = edits.clone();
    let peer = answering_peer(move |request| match request.command {
        acacia_audio::AudioLiveCommand::Inspect => Some(frame(
            &serde_json::to_vec(&AudioLiveResponse {
                id: request.id,
                runtime: 7,
                outcome: AudioLiveOutcome::Snapshot {
                    snapshot: snapshot.clone(),
                },
            })
            .unwrap(),
        )),
        acacia_audio::AudioLiveCommand::Edit { .. } => {
            seen.fetch_add(1, Ordering::SeqCst);
            None
        }
    });
    let mut client = LiveClient::connect(endpoint(peer, TOKEN), quick()).unwrap();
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
            client.observation().unwrap().sequence > sequence
                && matches!(client.status(), LiveStatus::Connected { .. })
        },
    );
    assert_eq!(
        edits.load(Ordering::SeqCst),
        1,
        "The edit was not sent again"
    );
}

#[test]
fn unanswered_edits_are_bounded() {
    let mut audio = Audio::with_queue(16);
    let mut source = service();
    let mut client =
        LiveClient::connect(endpoint(source.status().address, TOKEN), quick()).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&mut source);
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
    assert!(
        client
            .send(volume())
            .unwrap_err()
            .contains("not answering fast enough")
    );
}
