//! The editor's inspection path against a real Play child process: the child
//! runs the project's audio in a process of its own, and the editor inspects
//! and edits it through [`IpcPlayBackend`] and `acacia.audio`.
//!
//! The child is named by `ACACIA_PLAY_CHILD_PATH`, so this runs through
//! `just check --only editor-audio-live-play`, which builds one first.

use std::time::Duration;

use acacia_audio::{
    AUDIO_INSPECTION_DOMAIN, AudioInspection, AudioLiveEdit, decode_audio_command_records,
    decode_audio_inspection_record, encode_scoped_audio_edit,
};
use acacia_editor::play::backend_contract::minimal_world;
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::play::{PlayModeBackend, PlayRunMode, PlaySessionStart};
use acacia_editor_runtime::test_support::write_test_manifest;
use acacia_inspection::InspectionRequest;

const PATIENCE: Duration = Duration::from_secs(30);
const AUTHORED_VOLUME: f32 = 1.0;
const EDITED_VOLUME: f32 = 0.25;

fn inspect_child(play: &mut IpcPlayBackend) -> (u64, AudioInspection) {
    let mut last = None;
    acacia_benchmark_support::wait_until("a child inspection did not arrive", Some(PATIENCE), || {
        let progress = play.poll(None).expect("a running play child answers polls");
        assert_eq!(progress.runtime_error, None, "The game stopped before inspecting");
        let session = play.inspection_session()?;
        let reply = play.inspect(InspectionRequest {
            session,
            domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        });
        if let Ok(snapshot) = reply
            && let Some(record) = snapshot.records.first()
            && let Ok(decoded) = decode_audio_inspection_record(record)
        {
            last = Some(decoded);
            return Some(());
        }
        None
    });
    last.unwrap()
}

#[test]
#[ignore = "needs the compiled play child: just check --only editor-audio-live-play"]
fn a_live_edit_reaches_the_audio_of_a_real_play_child() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-audio"], "");

    // Owned here so that a failure anywhere below unwinds through its drop,
    // which asks the child to leave and kills it if it does not.
    let mut play = IpcPlayBackend::from_env().expect("the compiled play child must spawn");
    play.enter(PlaySessionStart::new(&minimal_world(), project.path()))
        .expect("the play child must enter an audio project");
    play.set_run_mode(PlayRunMode::Running)
        .expect("the play child runs the game on its own loop");

    let (before_runtime, before_snapshot) = inspect_child(&mut play);
    assert_eq!(before_snapshot.master_volume, AUTHORED_VOLUME);

    let session = play.inspection_session().expect("session remains active");
    let query = encode_scoped_audio_edit(before_runtime, &AudioLiveEdit::MasterVolume { volume: EDITED_VOLUME })
        .expect("encode edit");
    let command_reply = play
        .inspection_command(InspectionRequest {
            session,
            domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
            query,
        })
        .expect("child applies edit");
    let (cmd_runtime, _, _) = decode_audio_command_records(&command_reply.records).expect("decode reply");
    assert_eq!(cmd_runtime, before_runtime);

    let mut observed = None;
    acacia_benchmark_support::wait_until("the edited volume was not observed", Some(PATIENCE), || {
        let progress = play.poll(None).expect("a running play child answers polls");
        assert_eq!(progress.runtime_error, None);
        let (runtime, snapshot) = inspect_child(&mut play);
        if (snapshot.master_volume - EDITED_VOLUME).abs() < 1e-6 {
            observed = Some((runtime, snapshot));
            return Some(());
        }
        None
    });
    let (after_runtime, after_snapshot) = observed.unwrap();
    assert_eq!(after_runtime, before_runtime);
    assert_eq!(after_snapshot.master_volume, EDITED_VOLUME);

    // A fresh inspection query sees the same volume, confirming the edit lives in the child.
    let (witness_runtime, witness_snapshot) = inspect_child(&mut play);
    assert_eq!(witness_runtime, before_runtime);
    assert_eq!(witness_snapshot.master_volume, EDITED_VOLUME);

    play.exit().expect("the play child must stop");
    assert_eq!(play.inspection_session(), None);
    let status = play
        .shutdown()
        .expect("play child cleanup must succeed")
        .expect("shutting the backend down must reap the play child");
    assert!(status.success(), "The play child ended with {status}");
}
