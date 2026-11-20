//! The client against the real service, on this thread as a game's frame would
//! run it, and against peers that misbehave as a real one might.

use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioConfig, AudioLiveContext, AudioLiveEdit, AudioLiveErrorCode, AudioLiveOutcome,
    AudioLiveRequest, AudioLiveResponse, AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer,
    AudioState,
};

use super::*;

#[path = "live_peers.rs"]
mod peers;

const TOKEN: &str = "12345678901234567890123456789012";
const OTHER_TOKEN: &str = "abcdefghijklmnopqrstuvwxyz012345";
const PATIENCE: Duration = Duration::from_secs(20);

fn quick() -> LiveOptions {
    LiveOptions {
        inspect_every: Duration::from_millis(30),
        stall_after: Duration::from_millis(100),
        give_up_after: Duration::from_secs(60),
        retry_every: Duration::from_millis(20),
    }
}

fn endpoint(address: SocketAddr, token: &str) -> LiveEndpoint {
    LiveEndpoint {
        address,
        token: token.to_owned(),
    }
}

/// The audio of one game, as far as the service can tell.
struct Audio {
    state: AudioState,
    mixer: AudioMixer,
    _commands: crossbeam_channel::Receiver<acacia_audio::AudioCommand>,
}

impl Audio {
    fn with_queue(capacity: usize) -> Self {
        let config = AudioConfig::default();
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        let state = AudioState::new(tx, &config);
        let mixer = AudioMixer::new(&state, &config).unwrap();
        Self {
            state,
            mixer,
            _commands: rx,
        }
    }

    fn poll(&mut self, service: &mut AudioLiveUpdate) -> usize {
        let mut context = AudioLiveContext {
            audio: &mut self.state,
            mixer: &mut self.mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        service.poll(&mut context).unwrap().clients
    }
}

fn service() -> AudioLiveUpdate {
    AudioLiveUpdate::bind(AudioLiveUpdateOptions {
        token: TOKEN.to_owned(),
        ..AudioLiveUpdateOptions::default()
    })
    .unwrap()
}

/// Run a game's frames until the client shows what is asked for.
fn run_until(
    client: &mut LiveClient,
    mut frame: impl FnMut(),
    what: &str,
    done: impl Fn(&LiveClient) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        frame();
        client.update();
        if done(client) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Never saw {what}: {:?}",
            client.status()
        );
        sleep(Duration::from_millis(1));
    }
}

fn observed_runtime(client: &LiveClient) -> Option<u64> {
    client.observation().map(|observation| observation.runtime)
}

fn volume() -> AudioLiveEdit {
    AudioLiveEdit::MasterVolume { volume: 0.5 }
}

#[test]
fn inspections_arrive_at_a_bounded_rate() {
    let mut audio = Audio::with_queue(16);
    let mut service = service();
    let address = service.status().address;
    let mut client = LiveClient::connect(endpoint(address, TOKEN), quick()).unwrap();

    run_until(
        &mut client,
        || {
            audio.poll(&mut service);
        },
        "a first observation",
        |client| client.observation().is_some(),
    );
    assert!(matches!(client.status(), LiveStatus::Connected { .. }));

    let started = Instant::now();
    let requests = service.status().requests;
    while started.elapsed() < Duration::from_millis(600) {
        audio.poll(&mut service);
        client.update();
        sleep(Duration::from_millis(1));
    }
    let taken = service.status().requests - requests;
    // A game polling far faster than this still sees one every 30 ms.
    assert!((2..=21).contains(&taken), "{taken} inspections in 600 ms");
    let sequence = client.observation().unwrap().sequence;
    assert!(
        sequence >= 3,
        "The observation keeps refreshing: {sequence}"
    );

    // Nothing asks for less than the floor, however it is configured.
    drop(client);
    let mut hasty = LiveClient::connect(
        endpoint(address, TOKEN),
        LiveOptions {
            inspect_every: Duration::ZERO,
            ..quick()
        },
    )
    .unwrap();
    let started = Instant::now();
    let requests = service.status().requests;
    while started.elapsed() < Duration::from_millis(400) {
        audio.poll(&mut service);
        hasty.update();
        sleep(Duration::from_millis(1));
    }
    let taken = service.status().requests - requests;
    let most = (400 / MIN_INSPECT_EVERY.as_millis()) as u64 + 1;
    assert!(taken <= most, "{taken} inspections in 400 ms");
}

#[test]
fn an_accepted_edit_is_not_an_observed_one() {
    let mut audio = Audio::with_queue(16);
    let mut service = service();
    let mut client = LiveClient::connect(
        endpoint(service.status().address, TOKEN),
        LiveOptions {
            // Long enough that the answer to an edit lands well before the
            // next inspection.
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
            audio.poll(&mut service);
        },
        "an observation",
        |client| client.observation().is_some(),
    );
    let before = client.observation().unwrap().clone();
    assert_eq!(before.snapshot.master_volume, 1.0);

    let id = client.send(volume()).unwrap();
    assert!(matches!(
        client.command(id),
        Some(LiveCommandState::Pending)
    ));
    run_until(
        &mut client,
        || {
            audio.poll(&mut service);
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
            audio.poll(&mut service);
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
    let mut service = service();
    let mut client =
        LiveClient::connect(endpoint(service.status().address, TOKEN), quick()).unwrap();
    run_until(
        &mut client,
        || {
            first.poll(&mut service);
        },
        "the first runtime",
        |client| client.observation().is_some(),
    );
    let runtime = observed_runtime(&client).unwrap();

    // The game's audio restarts behind the same service, and the edit is made
    // from what was last seen.
    let id = client.send(volume()).unwrap();
    run_until(
        &mut client,
        || {
            restarted.poll(&mut service);
        },
        "the refusal",
        |client| !matches!(client.command(id), Some(LiveCommandState::Pending)),
    );
    assert!(
        matches!(
            client.command(id),
            Some(LiveCommandState::Rejected {
                code: AudioLiveErrorCode::StaleRuntime,
                ..
            })
        ),
        "{:?}",
        client.command(id)
    );
    assert_eq!(restarted.state.master_volume(), 1.0);
    assert_eq!(first.state.master_volume(), 1.0);

    run_until(
        &mut client,
        || {
            restarted.poll(&mut service);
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
            restarted.poll(&mut service);
        },
        "the edit going through",
        |client| !matches!(client.command(id), Some(LiveCommandState::Pending)),
    );
    assert_eq!(restarted.state.master_volume(), 0.5);
}

#[test]
fn a_full_queue_is_reported_and_not_retried() {
    let mut audio = Audio::with_queue(1);
    let mut service = service();
    let mut client =
        LiveClient::connect(endpoint(service.status().address, TOKEN), quick()).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&mut service);
        },
        "an observation",
        |client| client.observation().is_some(),
    );

    let taken = client.send(volume()).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&mut service);
        },
        "the queue filling",
        |client| !matches!(client.command(taken), Some(LiveCommandState::Pending)),
    );
    assert!(!matches!(
        client.command(taken),
        Some(LiveCommandState::Rejected { .. })
    ));

    let refused = client
        .send(AudioLiveEdit::MasterVolume { volume: 0.25 })
        .unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&mut service);
        },
        "the queue refusing",
        |client| !matches!(client.command(refused), Some(LiveCommandState::Pending)),
    );
    assert!(
        matches!(
            client.command(refused),
            Some(LiveCommandState::Rejected {
                code: AudioLiveErrorCode::QueueFull,
                ..
            })
        ),
        "{:?}",
        client.command(refused)
    );
    assert_eq!(audio.state.master_volume(), 0.5, "Nothing else was applied");

    // The queue being full is the edit's trouble, not the connection's.
    let sequence = client.observation().unwrap().sequence;
    run_until(
        &mut client,
        || {
            audio.poll(&mut service);
        },
        "inspection carrying on",
        |client| client.observation().unwrap().sequence > sequence,
    );
    assert!(matches!(client.status(), LiveStatus::Connected { .. }));
}

#[test]
fn a_refused_token_is_not_offered_again() {
    let mut audio = Audio::with_queue(16);
    let mut service = service();
    let mut client =
        LiveClient::connect(endpoint(service.status().address, OTHER_TOKEN), quick()).unwrap();
    run_until(
        &mut client,
        || {
            audio.poll(&mut service);
        },
        "the refusal",
        |client| matches!(client.status(), LiveStatus::Refused { .. }),
    );
    assert!(client.observation().is_none());
    let requests = service.status().requests;
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(200) {
        audio.poll(&mut service);
        client.update();
        sleep(Duration::from_millis(1));
    }
    assert_eq!(service.status().requests, requests);
    assert!(matches!(client.status(), LiveStatus::Refused { .. }));
}

fn publish(project: &Path, address: SocketAddr, token: &str) {
    let path = endpoint_path(project);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({ "address": address, "token": token })).unwrap(),
    )
    .unwrap();
}

#[test]
fn the_endpoint_format_is_the_one_play_writes() {
    let project = tempfile::tempdir().unwrap();
    assert_eq!(read_endpoint(project.path()).unwrap(), None);
    let path = project.path().join("caches").join("audio_live.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, br#"{"address":"127.0.0.1:4000","token":"secret"}"#).unwrap();
    assert_eq!(path, endpoint_path(project.path()));
    assert_eq!(
        read_endpoint(project.path()).unwrap(),
        Some(endpoint("127.0.0.1:4000".parse().unwrap(), "secret"))
    );
    assert!(
        !format!(
            "{:?}",
            endpoint("127.0.0.1:4000".parse().unwrap(), "secret")
        )
        .contains("secret")
    );
    std::fs::write(&path, b"not json").unwrap();
    assert!(
        read_endpoint(project.path())
            .unwrap_err()
            .contains("audio_live.json")
    );
}

#[test]
fn a_followed_project_survives_play_restarting() {
    let project = tempfile::tempdir().unwrap();
    let mut client = LiveClient::follow_project(project.path(), quick()).unwrap();
    run_until(
        &mut client,
        || {},
        "the client finding nothing",
        |client| client.status() == &LiveStatus::Waiting { reason: None },
    );
    let lost = client.send(volume());
    assert!(lost.is_err(), "Nothing has been inspected");

    // Play.
    let mut audio = Audio::with_queue(16);
    let mut first = service();
    publish(project.path(), first.status().address, TOKEN);
    run_until(
        &mut client,
        || {
            audio.poll(&mut first);
        },
        "the first Play",
        |client| client.observation().is_some(),
    );
    let first_runtime = observed_runtime(&client).unwrap();
    let first_clients = audio.poll(&mut first);
    assert_eq!(first_clients, 1);

    // Stop. What is on the wire is lost rather than sent to the next game.
    std::fs::remove_file(endpoint_path(project.path())).unwrap();
    let address = first.status().address;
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

    // Play again, on a new port with a new token.
    let mut audio = Audio::with_queue(16);
    let mut options = AudioLiveUpdateOptions {
        token: OTHER_TOKEN.to_owned(),
        ..AudioLiveUpdateOptions::default()
    };
    options.max_clients = 1;
    let mut second = AudioLiveUpdate::bind(options).unwrap();
    publish(project.path(), second.status().address, OTHER_TOKEN);
    run_until(
        &mut client,
        || {
            audio.poll(&mut second);
        },
        "the second Play",
        |client| observed_runtime(client).is_some_and(|runtime| runtime != first_runtime),
    );

    // Dropping the client closes the service's end too.
    drop(client);
    let deadline = Instant::now() + PATIENCE;
    while audio.poll(&mut second) != 0 {
        assert!(Instant::now() < deadline, "The connection stayed open");
        sleep(Duration::from_millis(1));
    }
}

#[test]
fn edits_and_inspections_both_progress_when_inspections_exceed_the_interval() {
    let mut audio = Audio::with_queue(16);
    let mut service = service();
    let mut client =
        LiveClient::connect(endpoint(service.status().address, TOKEN), quick()).unwrap();
    let poll_delay = quick().inspect_every + Duration::from_millis(20);
    run_until(
        &mut client,
        || {
            sleep(poll_delay);
            audio.poll(&mut service);
        },
        "a slow first observation",
        |client| client.observation().is_some(),
    );
    let first_sequence = client.observation().unwrap().sequence;
    let id = client.send(volume()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        sleep(poll_delay);
        audio.poll(&mut service);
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
    assert_eq!(audio.state.master_volume(), 0.5);
}
