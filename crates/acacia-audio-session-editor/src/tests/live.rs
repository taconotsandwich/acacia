//! Tests for [`LiveClient`] against [`RemoteInspectionServer`] and misbehaving peers.

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    AudioLiveEdit, AudioMixer, AudioMixerSettings, engine::AudioMixerInternal as _, engine::AudioState,
};
use acacia_inspection::remote::{read_frame, write_frame};
use acacia_inspection::{
    InspectToken, MAX_HANDSHAKE_FRAME_BYTES, PlaySessionId, RemoteEndpoint, RemoteInspectConfig,
    RemoteInspectionServer, WireMessage,
};

use super::*;

#[path = "live_link.rs"]
mod link;
#[path = "live_peers.rs"]
mod peers;
#[path = "live_transport.rs"]
mod transport;

const TOKEN_HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER_TOKEN_HEX: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const PATIENCE: Duration = Duration::from_secs(20);

fn token() -> InspectToken {
    InspectToken::from_hex(TOKEN_HEX).unwrap()
}

fn other_token() -> InspectToken {
    InspectToken::from_hex(OTHER_TOKEN_HEX).unwrap()
}

fn quick() -> LiveOptions {
    LiveOptions {
        inspect_every: Duration::from_millis(30),
        stall_after: Duration::from_millis(100),
        give_up_after: Duration::from_secs(60),
        retry_every: Duration::from_millis(20),
    }
}

fn endpoint(address: SocketAddr) -> RemoteEndpoint {
    RemoteEndpoint::Tcp(address)
}

/// The audio world of one game, as far as `"acacia.audio"` can observe and edit it.
struct Audio {
    app: App,
    frame: u64,
    _commands: crossbeam_channel::Receiver<acacia_audio::AudioCommand>,
}

impl Audio {
    fn with_queue(capacity: usize) -> Self {
        let config = AudioMixerSettings::default();
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        let state = AudioState::new(tx, &config);
        let mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
        let mut app = App::new();
        app.world.insert_resource(state.into_audio());
        app.world.insert_resource(mixer);
        Self {
            app,
            frame: 0,
            _commands: rx,
        }
    }

    fn master_volume(&self) -> f32 {
        AudioState::of(&self.app.world.resource::<acacia_audio::Audio>()).master_volume()
    }

    /// What `"acacia.audio"` captures of this audio now.
    fn record(&self) -> acacia_inspection::InspectionRecord {
        let (runtime, snapshot) = acacia_audio::capture_audio_inspection(&self.app.world).unwrap();
        acacia_inspection::InspectionRecord {
            identity: acacia_inspection::InspectionIdentity {
                entity: uuid::Uuid::nil(),
                graph_revision: None,
                execution: Some(runtime),
                source_node: None,
            },
            payload: snapshot.to_json().unwrap(),
        }
    }

    fn poll(&mut self, server: &RemoteInspectionServer) -> usize {
        self.frame += 1;
        server.drain(&mut self.app.world, self.frame)
    }
}

fn server_on(addr: SocketAddr, tok: InspectToken) -> RemoteInspectionServer {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_audio::AudioPlugin::without_output());
    RemoteInspectionServer::bind_from_world(RemoteInspectConfig::new(addr, tok), PlaySessionId::fresh(), &app.world)
        .unwrap()
}

fn service() -> RemoteInspectionServer {
    server_on("127.0.0.1:0".parse().unwrap(), token())
}

/// Run a game's frames until the client shows what is asked for.
fn run_until(client: &mut LiveClient, mut frame: impl FnMut(), what: &str, done: impl Fn(&LiveClient) -> bool) {
    acacia_benchmark_support::wait_until(what, Some(PATIENCE), || {
        frame();
        client.update();
        if done(client) {
            return Some(());
        }

        None
    })
}

fn observed_runtime(client: &LiveClient) -> Option<u64> {
    client.observation().map(|observation| observation.runtime)
}

fn volume() -> AudioLiveEdit {
    AudioLiveEdit::MasterVolume { volume: 0.5 }
}

#[test]
fn inspections_keep_arriving_with_configured_and_zero_intervals() {
    crate::workloads::live_timing::inspection_pacing(false);
}

#[test]
fn an_accepted_edit_is_not_an_observed_one() {
    let mut audio = Audio::with_queue(16);
    let server = service();
    let mut client = LiveClient::connect(
        endpoint(server.local_addr()),
        token(),
        LiveOptions {
            // Long enough that the answer to an edit lands well before the next inspection.
            inspect_every: Duration::from_millis(500),
            ..quick()
        },
    )
    .unwrap();

    assert!(
        client.send(volume()).is_err(),
        "An edit needs a runtime to name, which only an inspection gives"
    );
    run_until(
        &mut client,
        || {
            audio.poll(&server);
        },
        "an observation",
        |client| client.observation().is_some(),
    );
    let before = client.observation().unwrap().clone();
    assert_eq!(before.snapshot.master_volume, 1.0);

    let id = client.send(volume()).unwrap();
    assert!(matches!(client.command(id), Some(LiveCommandState::Pending)));
    run_until(
        &mut client,
        || {
            audio.poll(&server);
        },
        "the acceptance",
        |client| !matches!(client.command(id), Some(LiveCommandState::Pending)),
    );
    assert!(
        matches!(client.command(id), Some(LiveCommandState::Accepted { .. })),
        "{:?}",
        client.command(id)
    );
    let still = client.observation().unwrap();
    assert_eq!(
        still.sequence, before.sequence,
        "Accepted says nothing of what is observed"
    );
    assert_eq!(still.snapshot.master_volume, 1.0);

    run_until(
        &mut client,
        || {
            audio.poll(&server);
        },
        "a later observation",
        |client| matches!(client.command(id), Some(LiveCommandState::Observed { .. })),
    );
    let Some(LiveCommandState::Observed { sequence, .. }) = client.command(id) else {
        unreachable!()
    };
    assert!(*sequence > before.sequence);
    let after = client.observation().unwrap();
    assert!(after.sequence >= *sequence);
    assert_eq!(after.snapshot.master_volume, 0.5);
}

#[test]
fn an_edit_made_from_a_runtime_that_has_gone_is_refused() {
    let mut first = Audio::with_queue(16);
    let mut restarted = Audio::with_queue(16);
    let server = service();
    let mut client = LiveClient::connect(endpoint(server.local_addr()), token(), quick()).unwrap();
    run_until(
        &mut client,
        || {
            first.poll(&server);
        },
        "the first runtime",
        |client| client.observation().is_some(),
    );
    let runtime = observed_runtime(&client).unwrap();

    // The game's audio restarts behind the same server, and the edit targets the gone runtime.
    let id = client.send(volume()).unwrap();
    run_until(
        &mut client,
        || {
            restarted.poll(&server);
        },
        "the refusal",
        |client| !matches!(client.command(id), Some(LiveCommandState::Pending)),
    );
    assert!(
        matches!(
            client.command(id),
            Some(LiveCommandState::Rejected {
                stale_runtime: true,
                ..
            })
        ),
        "{:?}",
        client.command(id)
    );
    assert_eq!(restarted.master_volume(), 1.0);
    assert_eq!(first.master_volume(), 1.0);

    run_until(
        &mut client,
        || {
            restarted.poll(&server);
        },
        "the new runtime",
        |client| observed_runtime(client).is_some_and(|seen| seen != runtime),
    );
    let new = observed_runtime(&client).unwrap();
    assert_eq!(client.status(), &LiveStatus::Connected { runtime: new });

    let id = client.send(volume()).unwrap();
    run_until(
        &mut client,
        || {
            restarted.poll(&server);
        },
        "the edit going through",
        |client| !matches!(client.command(id), Some(LiveCommandState::Pending)),
    );
    assert_eq!(restarted.master_volume(), 0.5);
}

#[test]
fn a_full_queue_is_reported_and_not_retried() {
    let mut audio = Audio::with_queue(1);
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

    let taken = client.send(volume()).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&server);
        },
        "the queue filling",
        |client| !matches!(client.command(taken), Some(LiveCommandState::Pending)),
    );
    assert!(!matches!(
        client.command(taken),
        Some(LiveCommandState::Rejected { .. })
    ));

    let refused = client.send(AudioLiveEdit::MasterVolume { volume: 0.25 }).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&server);
        },
        "the queue refusing",
        |client| !matches!(client.command(refused), Some(LiveCommandState::Pending)),
    );
    assert!(
        matches!(
            client.command(refused),
            Some(LiveCommandState::Rejected {
                stale_runtime: false,
                message,
            }) if message.to_lowercase().contains("queue")
        ),
        "{:?}",
        client.command(refused)
    );
    assert_eq!(audio.master_volume(), 0.5, "Nothing else was applied");

    // The queue being full is the edit's trouble, not the connection's.
    let sequence = client.observation().unwrap().sequence;
    run_until(
        &mut client,
        || {
            audio.poll(&server);
        },
        "inspection carrying on",
        |client| client.observation().unwrap().sequence > sequence,
    );
    assert!(matches!(client.status(), LiveStatus::Connected { .. }));
}

#[test]
fn a_refused_token_is_not_offered_again() {
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = connections.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = read_frame(&mut stream, MAX_HANDSHAKE_FRAME_BYTES);
            let _ = write_frame(
                &mut stream,
                &WireMessage::AuthRejected {
                    reason: "invalid bearer token".to_owned(),
                },
            );
        }
    });

    let mut client = LiveClient::connect(endpoint(address), other_token(), quick()).unwrap();
    run_until(
        &mut client,
        || {},
        "the refusal",
        |client| matches!(client.status(), LiveStatus::Refused { .. }),
    );
    assert!(client.observation().is_none());
    for _ in 0..200 {
        client.update();
        sleep(Duration::from_millis(1));
    }
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    assert!(matches!(client.status(), LiveStatus::Refused { .. }));

    // And against the real server, wrong token ends in Refused cleanly too.
    let real = service();
    let mut rejected = LiveClient::connect(endpoint(real.local_addr()), other_token(), quick()).unwrap();
    run_until(
        &mut rejected,
        || {},
        "real server refusal",
        |client| matches!(client.status(), LiveStatus::Refused { .. }),
    );
}

#[test]
fn a_remote_client_survives_disconnect_and_loses_offline_edits() {
    let mut audio = Audio::with_queue(16);
    let first = service();
    let address = first.local_addr();
    let mut client = LiveClient::connect(endpoint(address), token(), quick()).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&first);
        },
        "the first service",
        |client| client.observation().is_some(),
    );
    let first_runtime = observed_runtime(&client).unwrap();

    // Stopping drops the socket; offline edits fail as Lost rather than replaying.
    drop(first);
    run_until(
        &mut client,
        || {},
        "the connection ending with the service",
        |client| matches!(client.status(), LiveStatus::Waiting { .. }),
    );
    let lost = client.send(volume()).unwrap();
    run_until(
        &mut client,
        || {},
        "an edit with nowhere to go",
        |client| matches!(client.command(lost), Some(LiveCommandState::Lost { .. })),
    );
    assert!(TcpStream::connect(address).is_err());

    // Starting a new game instance on the same endpoint and token brings the client back live.
    let mut audio2 = Audio::with_queue(16);
    let second = server_on(address, token());
    run_until(
        &mut client,
        || {
            audio2.poll(&second);
        },
        "the second Play",
        |client| observed_runtime(client).is_some_and(|runtime| runtime != first_runtime),
    );
    assert!(matches!(client.status(), LiveStatus::Connected { .. }));
    assert_eq!(audio2.master_volume(), 1.0, "Offline edit was not replayed");

    drop(client);
    // Draining after drop completes immediately with no lingering request.
    assert_eq!(audio2.poll(&second), 0);
}

#[test]
fn edits_and_inspections_both_progress_when_inspections_exceed_the_interval() {
    let mut audio = Audio::with_queue(16);
    let server = service();
    let mut client = LiveClient::connect(endpoint(server.local_addr()), token(), quick()).unwrap();
    let poll_delay = quick().inspect_every + Duration::from_millis(20);
    run_until(
        &mut client,
        || {
            sleep(poll_delay);
            audio.poll(&server);
        },
        "a slow first observation",
        |client| client.observation().is_some(),
    );
    let first_sequence = client.observation().unwrap().sequence;
    let id = client.send(volume()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        sleep(poll_delay);
        audio.poll(&server);
        client.update();
        if matches!(client.command(id), Some(LiveCommandState::Observed { .. })) {
            break;
        }
    }
    assert!(
        matches!(client.command(id), Some(LiveCommandState::Observed { .. })),
        "A slow inspection starved the edit: {:?}",
        client.command(id)
    );
    assert!(client.observation().unwrap().sequence > first_sequence);
    assert_eq!(audio.master_volume(), 0.5);
}
