use std::os::unix::fs::PermissionsExt;

use super::*;
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::state::ConsoleLevel;

#[test]
fn startup_failure_keeps_the_editor_session_alive_in_edit_with_one_error() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("acacia.toml"),
        "[project]\nname = \"startup-failure\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let child = temp.path().join("failing-play-child");
    std::fs::write(
        &child,
        r#"#!/bin/sh
id=0
while IFS= read -r request; do
    id=$((id + 1))
    case "$request" in
        *'"Enter":'*) exit 42 ;;
        *'"IsActive"'*|*'"ScriptsLoaded"'*) response='{"Flag":false}' ;;
        *) response='{"Ack":{"Ok":null}}' ;;
    esac
    printf '{"id":%s,"response":%s}\n' "$id" "$response"
done
"#,
    )
    .unwrap();
    std::fs::set_permissions(&child, std::fs::Permissions::from_mode(0o700)).unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let project = temp.path().to_path_buf();
    let (thread, _logs) = live_session_of(move || {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("startup-failure", project.to_string_lossy(), "ready");
        state.new_world("assets/worlds/main.acacia");
        EditorSession::from_state(state).with_launcher(LauncherService::with_recents_path(recents))
    });
    let handle = thread.handle();
    handle
        .with_session(move |session| {
            session.install_play_backend(IpcPlayBackend::spawn(&child).unwrap())
        })
        .unwrap()
        .unwrap();
    let failed = handle.dispatch(EditorHostRequest::new(
        api::EDITOR_APPLICATION_ENTER_PLAY_MODE,
    ));
    let error = failed
        .error
        .expect("the startup failure must reach the caller");
    assert!(error.message.contains("status 42"), "{error:?}");
    assert!(failed.refresh_hints.iter().any(|hint| hint == "Console"));
    let _wakes = watched(&handle);
    assert!(settles(&handle));
    assert!(
        handle
            .dispatch(EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD))
            .is_success()
    );
    let status = handle.dispatch(EditorHostRequest::new(
        api::EDITOR_APPLICATION_PLAY_MODE_STATE,
    ));
    assert_eq!(
        status.value.as_ref().and_then(EditorHostValue::as_str),
        Some("Edit")
    );
    let snapshot = handle.read();
    let errors: Vec<_> = snapshot
        .snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Error && entry.message.contains("status 42"))
        .collect();
    assert_eq!(errors.len(), 1, "report the failed startup once");
    thread.stop().unwrap();
}
