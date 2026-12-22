use std::fs;

use acacia_editor::protocol::{SessionReplayLog, SessionReplayOptions};
use acacia_editor_play::PlaySessionState;
use acacia_editor_protocol::{EditorHostRequest, routes::api};

use super::*;
use crate::editor::tests::{copy_dir_all, sample_project_copy, session_driver};

#[test]
fn opened_project_edit_save_play_and_replay_agree_across_threading_modes() {
    let (threaded_temp, threaded_project) = sample_project_copy("sample-core");
    let (direct_temp, direct_project) = sample_project_copy("sample-core");
    let replay_seed = tempfile::tempdir().unwrap();
    copy_dir_all(&threaded_project, replay_seed.path());
    let manifest = component_manifest_for_project(None).unwrap();
    let session = isolated_session(manifest.clone(), threaded_temp.path().join("recent-projects.toml"));
    let thread = SessionThread::spawn(move || session).unwrap();
    let driver = SessionDriver {
        handle: thread.handle(),
        thread,
    };
    let mut direct = isolated_session(manifest, direct_temp.path().join("recent-projects.toml"));
    let mut log = SessionReplayLog::new();
    let host = EditorHost::new();

    let mut compare = |threaded: EditorHostRequest, in_process: EditorHostRequest| {
        let line = acacia_editor_protocol::encode_request(&threaded).unwrap();
        let response = driver.dispatch_line(&line);
        let direct_line = acacia_editor_protocol::encode_request(&in_process).unwrap();
        let direct_response = dispatch_session_line(&host, &mut direct, &direct_line);
        let value: serde_json::Value = serde_json::from_str(&response.json).unwrap();
        assert!(value["error"].is_null(), "{}: {value}", threaded.api);
        assert_eq!(
            comparable_line(&response.json, &temp_token(&threaded_temp)),
            comparable_line(&direct_response.json, &temp_token(&direct_temp)),
            "{}",
            threaded.api
        );
        assert_eq!(response.hints, direct_response.hints, "{}", threaded.api);
        log.push(log.entries.len() as u64, line, response.json);
    };

    let open = |project: &std::path::Path| {
        EditorHostRequest::new(api::LAUNCHER_EDITOR_START).with_argument("path", project.display().to_string().into())
    };
    compare(open(&threaded_project), open(&direct_project));

    let node_id = driver.handle.read().snapshot.nodes[0].id.clone();
    let requests = [
        EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_SET).with_argument("node", node_id.clone().into()),
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_RENAME)
            .with_argument("node", node_id.clone().into())
            .with_argument("name", "ThreadedRoot".into()),
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_GET_NODE).with_argument("node", node_id.into()),
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_UNDO),
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES),
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_REDO),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_SAVE_CURRENT_WORLD),
        EditorHostRequest::new(api::EDITOR_SESSION_SNAPSHOT),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_PAUSE_PLAY_MODE),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_STEP_FRAME).with_argument("frames", 1_u64.into()),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_PLAY_STATE_SNAPSHOT),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE),
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE),
    ];
    for request in requests {
        let expected_play_state = match request.api.as_str() {
            api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE => Some(PlaySessionState::Playing),
            api::EDITOR_SESSION_APPLICATION_PAUSE_PLAY_MODE => Some(PlaySessionState::Paused),
            api::EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE => Some(PlaySessionState::Stopped),
            _ => None,
        };
        compare(request.clone(), request);
        if let Some(expected) = expected_play_state {
            let status = driver.handle.with_session(|session| session.play_status()).unwrap();
            assert_eq!(status.state, expected);
            assert_eq!(status.backend_active, expected != PlaySessionState::Stopped);
            assert_eq!(driver.handle.read().snapshot.play_session_state, expected);
        }
    }
    driver.stop().unwrap();
    drop(direct);

    let threaded_world = fs::read(threaded_project.join("assets/worlds/main.acacia")).unwrap();
    assert_eq!(
        threaded_world,
        fs::read(direct_project.join("assets/worlds/main.acacia")).unwrap()
    );
    assert!(
        String::from_utf8(threaded_world.clone())
            .unwrap()
            .contains("ThreadedRoot")
    );

    fs::remove_dir_all(&threaded_project).unwrap();
    copy_dir_all(replay_seed.path(), &threaded_project);
    let replay = session_driver(None);
    let report = replay.replay(log, SessionReplayOptions::default()).unwrap();
    assert!(report.mismatches.is_empty(), "{report:?}");
    assert_eq!(report.replayed_steps, 16);
    replay.stop().unwrap();
    assert_eq!(
        fs::read(threaded_project.join("assets/worlds/main.acacia")).unwrap(),
        threaded_world
    );
}
