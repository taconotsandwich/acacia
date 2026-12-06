//! Integration tests for `"acacia.audio"` Play inspection and command capture.

use std::path::Path;

use acacia_audio::{
    AUDIO_INSPECTION_DOMAIN, AudioCommandCaptureLog, AudioLiveEdit, AudioLiveEditResult, AudioState,
    decode_audio_command_records, decode_audio_inspection_record, encode_scoped_audio_edit,
    is_stale_audio_runtime_error,
};
use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId};
use acacia_node::NodeFile;

use super::{WORLD, audio_project, output_turn, play, write_manifest};

const CAPTURES_DIR: &str = "audio_captures";

fn capture(
    backend: &mut RuntimePlayBackend,
    session: PlaySessionId,
) -> Result<(u64, acacia_audio::AudioInspection), InspectionUnavailable> {
    let reply = backend.capture(InspectionRequest {
        session,
        domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
        query: Vec::new(),
    })?;
    Ok(decode_audio_inspection_record(&reply.records[0]).expect("decode snapshot"))
}

fn command(
    backend: &mut RuntimePlayBackend,
    session: PlaySessionId,
    runtime: u64,
    edit: &AudioLiveEdit,
) -> Result<(u64, acacia_audio::AudioInspection, AudioLiveEditResult), InspectionUnavailable> {
    let query = encode_scoped_audio_edit(runtime, edit).expect("encode edit");
    let reply = backend.command(InspectionRequest {
        session,
        domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
        query,
    })?;
    Ok(decode_audio_command_records(&reply.records).expect("decode command records"))
}

fn capture_edit(operation: &str) -> AudioLiveEdit {
    serde_json::from_value(serde_json::json!({
        "operation": "mix",
        "edit": { "operation": operation }
    }))
    .unwrap()
}

fn captures_in(project: &Path) -> Vec<std::path::PathBuf> {
    let directory = project.join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR).join(CAPTURES_DIR);
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    paths
}

#[test]
fn play_serves_the_game_audio_and_stop_closes_it() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());
    let session = backend.inspection_session().expect("play session active");

    let (runtime, before) = capture(&mut backend, session).expect("initial capture");
    assert_eq!(before.master_volume, 1.0);

    let (after_runtime, after_snapshot, result) = command(
        &mut backend,
        session,
        runtime,
        &AudioLiveEdit::MasterVolume { volume: 0.25 },
    )
    .expect("master volume edit");
    assert_eq!(after_runtime, runtime);
    assert!(matches!(result, AudioLiveEditResult::Accepted));
    assert_eq!(after_snapshot.master_volume, 0.25);

    let (_, seen) = capture(&mut backend, session).expect("post-edit capture");
    assert_eq!(seen.master_volume, 0.25);
    assert_eq!(
        backend
            .session_world()
            .unwrap()
            .resource::<AudioState>()
            .master_volume(),
        0.25
    );

    backend.exit().unwrap();
    assert_eq!(backend.inspection_session(), None);
    assert!(matches!(
        capture(&mut backend, session),
        Err(InspectionUnavailable::NoSession | InspectionUnavailable::SessionEnded { .. })
    ));
}

#[test]
fn each_play_is_a_new_session_and_refuses_stale_session_or_runtime() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());
    let first_session = backend.inspection_session().unwrap();
    let (first_runtime, _) = capture(&mut backend, first_session).unwrap();
    backend.exit().unwrap();

    let world: NodeFile = toml::from_str(WORLD).unwrap();
    backend.enter(&world, project.path()).unwrap();
    let second_session = backend.inspection_session().unwrap();
    assert_ne!(second_session, first_session);
    let (second_runtime, _) = capture(&mut backend, second_session).unwrap();
    assert_ne!(second_runtime, first_runtime);

    let stale_session = command(
        &mut backend,
        first_session,
        second_runtime,
        &AudioLiveEdit::MasterVolume { volume: 0.25 },
    );
    assert!(matches!(stale_session, Err(InspectionUnavailable::StaleSession { .. })));

    let stale_runtime = command(
        &mut backend,
        second_session,
        first_runtime,
        &AudioLiveEdit::MasterVolume { volume: 0.25 },
    );
    assert!(matches!(
        &stale_runtime,
        Err(InspectionUnavailable::ProviderFailed { detail, .. }) if is_stale_audio_runtime_error(detail)
    ));
    assert_eq!(
        backend
            .session_world()
            .unwrap()
            .resource::<AudioState>()
            .master_volume(),
        1.0
    );

    backend.exit().unwrap();
}

#[test]
fn a_project_without_the_audio_package_serves_no_audio_domain() {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), "");
    crate::initialize_editor_registry();
    let mut backend = RuntimePlayBackend::new(&[]);
    let world: NodeFile = toml::from_str(WORLD).unwrap();
    backend.enter(&world, project.path()).unwrap();
    let session = backend.inspection_session().unwrap();
    let reply = backend.capture(InspectionRequest {
        session,
        domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
        query: Vec::new(),
    });
    assert_eq!(
        reply,
        Err(InspectionUnavailable::UnknownDomain {
            domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
        })
    );
    backend.exit().unwrap();
}

#[test]
fn play_keeps_a_log_of_each_capture_and_closes_a_running_one_on_stop() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());
    let session = backend.inspection_session().unwrap();
    let (runtime, _) = capture(&mut backend, session).unwrap();

    let stopped_before_start = command(&mut backend, session, runtime, &capture_edit("stop_capture"));
    assert!(matches!(
        &stopped_before_start,
        Err(InspectionUnavailable::ProviderFailed { detail, .. }) if detail.contains("no capture is running")
    ));

    let (_, _, started) = command(&mut backend, session, runtime, &capture_edit("start_capture")).unwrap();
    assert!(matches!(started, AudioLiveEditResult::Accepted), "{started:?}");
    let again = command(&mut backend, session, runtime, &capture_edit("start_capture"));
    assert!(matches!(
        &again,
        Err(InspectionUnavailable::ProviderFailed { detail, .. }) if detail.contains("already running")
    ));

    command(
        &mut backend,
        session,
        runtime,
        &AudioLiveEdit::MasterVolume { volume: 0.25 },
    )
    .unwrap();
    let (_, _, stopped) = command(&mut backend, session, runtime, &capture_edit("stop_capture")).unwrap();
    assert!(matches!(stopped, AudioLiveEditResult::Accepted), "{stopped:?}");

    command(&mut backend, session, runtime, &capture_edit("start_capture")).unwrap();
    command(
        &mut backend,
        session,
        runtime,
        &AudioLiveEdit::MasterVolume { volume: 0.5 },
    )
    .unwrap();
    backend.exit().unwrap();

    let mut logs = Vec::new();
    acacia_benchmark_support::wait_until("Play's capture logs were not written", None, || {
        logs = captures_in(project.path());
        (logs.len() == 2).then_some(())
    });
    let first: AudioCommandCaptureLog = serde_json::from_slice(&std::fs::read(&logs[0]).unwrap()).unwrap();
    let second: AudioCommandCaptureLog = serde_json::from_slice(&std::fs::read(&logs[1]).unwrap()).unwrap();
    assert!(!first.commands.is_empty(), "First capture held its edit");
    assert!(!second.commands.is_empty(), "Closing capture held its edit");
    assert!(!first.status.recording);
    assert!(!second.status.recording);
    assert!(first.status.accepted_commands >= 1);
    assert!(second.status.accepted_commands >= 1);
}
