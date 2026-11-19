//! The editor's live client joined to a real Play session: the compiled play
//! child runs the project's audio in a process of its own, and the client finds
//! it and edits it the way the session's link does.
//!
//! The child is named by `ACACIA_PLAY_CHILD_PATH`, so this runs through
//! `just verify editor-audio-live-play`, which builds one first. A child that is
//! missing or will not enter fails the test rather than skipping it.

use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_audio::AudioLiveEdit;
use acacia_audio_editor::live::{LiveClient, LiveCommandState, LiveOptions, endpoint_path};
use acacia_editor::play::backend_contract::minimal_world;
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::play::{PlayModeBackend, PlayRunMode};

const PROJECT: &str = "[engine.packages]\nenabled = [\"acacia-audio\"]\n";
const PATIENCE: Duration = Duration::from_secs(30);
const AUTHORED_VOLUME: f32 = 1.0;
const EDITED_VOLUME: f32 = 0.25;

/// Let the game run on its own loop until the client shows what is asked for.
/// A game that stops on the way fails here, with the reason it gave.
fn run_until(
    play: &mut IpcPlayBackend,
    client: &mut LiveClient,
    what: &str,
    done: impl Fn(&LiveClient) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let progress = play.poll(None).expect("a running play child answers polls");
        assert_eq!(
            progress.runtime_error, None,
            "The game stopped before {what}"
        );
        client.update();
        if done(client) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Never saw {what}: {:?}",
            client.status()
        );
        sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "needs the compiled play child: just verify editor-audio-live-play"]
fn a_live_edit_reaches_the_audio_of_a_real_play_child() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), PROJECT).unwrap();

    // Owned here so that a failure anywhere below unwinds through its drop,
    // which asks the child to leave and kills it if it does not.
    let mut play = IpcPlayBackend::from_env().expect("the compiled play child must spawn");
    play.enter(&minimal_world(), project.path())
        .expect("the play child must enter an audio project");
    play.set_run_mode(PlayRunMode::Running)
        .expect("the play child runs the game on its own loop");

    let mut client = LiveClient::follow_project(project.path(), LiveOptions::default()).unwrap();
    run_until(&mut play, &mut client, "a first inspection", |client| {
        client.observation().is_some()
    });
    let before = client.observation().unwrap().clone();
    assert_eq!(before.snapshot.master_volume, AUTHORED_VOLUME);

    let edit = client
        .send(AudioLiveEdit::MasterVolume {
            volume: EDITED_VOLUME,
        })
        .unwrap();
    run_until(&mut play, &mut client, "the edit settling", |client| {
        !matches!(
            client.command(edit),
            Some(LiveCommandState::Pending | LiveCommandState::Accepted { .. })
        )
    });
    let Some(LiveCommandState::Observed { sequence, .. }) = client.command(edit) else {
        panic!("The game did not take the edit: {:?}", client.command(edit));
    };
    let after = client.observation().unwrap();
    assert!(after.sequence >= *sequence);
    assert_eq!(after.runtime, before.runtime);
    assert_eq!(after.snapshot.master_volume, EDITED_VOLUME);

    // A client that sent nothing reads the same volume, so the edit lives in
    // the game and not in the connection that made it.
    let mut witness = LiveClient::follow_project(project.path(), LiveOptions::default()).unwrap();
    run_until(
        &mut play,
        &mut witness,
        "a second client's view",
        |client| client.observation().is_some(),
    );
    let seen = witness.observation().unwrap();
    assert_eq!(seen.runtime, before.runtime);
    assert_eq!(seen.snapshot.master_volume, EDITED_VOLUME);

    play.exit().expect("the play child must stop");
    assert!(
        !endpoint_path(project.path()).exists(),
        "Stop takes the endpoint away"
    );
    let status = play
        .shutdown()
        .expect("play child cleanup must succeed")
        .expect("shutting the backend down must reap the play child");
    assert!(status.success(), "The play child ended with {status}");
}
