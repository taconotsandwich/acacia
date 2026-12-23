use acacia_editor::play::ScriptReloadResult;
use acacia_editor::project::BuildOutcome;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession,
    ScriptChangePolicy, ScriptReloadState, SessionPlayError,
};
use acacia_editor::state::ConsoleEntry;
use std::cell::RefCell;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ScriptReloadError {
    #[error("script reload is locked")]
    Locked,

    #[error("no play session is active")]
    NoActivePlaySession,

    #[error("the scripts are still being built")]
    Building,

    #[error("the active play session has no loaded managed scripts")]
    NoLoadedManagedScripts,

    #[error(transparent)]
    Session(#[from] SessionPlayError),
}

/// Take over the client's half of a script build, and reload the scripts of the
/// games of Play as the script change policy says. With `server_due` they wait
/// for the build that makes a running server's scripts too.
pub fn apply_script_build(
    session: &RefCell<EditorSession>,
    outcome: BuildOutcome,
    native_changed: bool,
    server_due: bool,
    stop_play: impl FnOnce() -> Result<EditorCommandResult, crate::play_runtime::ExitPlayError>,
) -> EditorCommandResult {
    let mut state = session.borrow_mut();
    let mut build_result = state.apply_script_build_result(Ok(outcome));
    if build_result.status == EditorCommandStatus::Failed {
        return build_result;
    }
    if native_changed {
        let project = state.project_path().to_owned();
        build_result.extend_refresh(refresh_native_scripts(&mut state, Path::new(&project)));
        build_result.message = "Scripts built.".into();
    }

    let play_status = state.play_status();
    if !play_status.backend_active || (!play_status.scripts_loaded && !native_changed) {
        state.set_script_reload_state(ScriptReloadState::Idle);
        return build_result;
    }

    if server_due {
        state.set_script_reload_state(ScriptReloadState::ReloadPending);
        return merge_script_reload_message(
            build_result,
            "The games reload once the server's scripts are built too.",
        );
    }

    if native_changed && state.script_change_policy() == ScriptChangePolicy::ReloadAndContinue {
        state.set_script_reload_state(ScriptReloadState::ReloadPending);
        let message = "Rust scripts cannot reload while Play is running; rebuilt scripts will apply when Play stops.";
        state.push_console_entry(ConsoleEntry::info(message, "script reload pending"));
        return merge_script_reload_message(build_result, message);
    }

    if state.script_reload_locked() {
        state.set_script_reload_state(ScriptReloadState::ReloadPending);
        state.push_console_entry(ConsoleEntry::warn(
            "Script reload is locked; reload remains pending.",
            "script reload pending",
        ));
        return merge_script_reload_message(build_result, "Script reload pending because reload is locked.");
    }

    match state.script_change_policy() {
        ScriptChangePolicy::ReloadAndContinue => match reload_play_scripts(&mut state) {
            Ok(reload) => merge_script_reload_message(build_result, &reload.message),
            Err(message) => EditorCommandResult::failed(
                format!("C# scripts built, but script reload failed: {message}"),
                "scripting",
                EditorCommandErrorKind::State,
                vec![
                    EditorRefreshHint::Console,
                    EditorRefreshHint::Project,
                    EditorRefreshHint::Jobs,
                ],
            ),
        },
        ScriptChangePolicy::ReloadAfterPlay => {
            state.set_script_reload_state(ScriptReloadState::ReloadPending);
            state.push_console_entry(ConsoleEntry::info(
                "Script reload deferred until play mode exits.",
                "script reload pending",
            ));
            merge_script_reload_message(build_result, "Script reload pending until play mode exits.")
        }
        ScriptChangePolicy::StopPlayAndReload => {
            drop(state);
            let stopped = stop_play();
            let mut state = session.borrow_mut();
            match stopped {
                Ok(_) => {
                    state.set_script_reload_state(ScriptReloadState::Idle);
                    state.push_console_entry(ConsoleEntry::info(
                        "Stopped play mode; rebuilt scripts will load on the next play session.",
                        "script reload after stop",
                    ));
                    merge_script_reload_message(
                        build_result,
                        "Stopped play mode; rebuilt scripts will load on next play.",
                    )
                }
                Err(err) => {
                    state.set_script_reload_state(ScriptReloadState::ReloadFailed);
                    state.push_console_entry(ConsoleEntry::error(
                        format!("StopPlayAndReload failed: {err}"),
                        "script reload failed",
                    ));
                    EditorCommandResult::failed(
                        format!("C# scripts built, but stopping play failed: {err}"),
                        "scripting",
                        EditorCommandErrorKind::State,
                        vec![
                            EditorRefreshHint::Console,
                            EditorRefreshHint::Project,
                            EditorRefreshHint::Jobs,
                        ],
                    )
                }
            }
        }
    }
}

pub fn reload_play_scripts(session: &mut EditorSession) -> Result<ScriptReloadResult, ScriptReloadError> {
    if session.script_reload_locked() {
        session.set_script_reload_state(ScriptReloadState::ReloadPending);
        return Err(ScriptReloadError::Locked);
    }
    let play_status = session.play_status();
    if !play_status.backend_active {
        session.set_script_reload_state(ScriptReloadState::Idle);
        return Err(ScriptReloadError::NoActivePlaySession);
    }
    // A build can have made the scripts of one role and not yet the other's.
    if session.script_reload_state() == ScriptReloadState::Building {
        return Err(ScriptReloadError::Building);
    }
    if !play_status.scripts_loaded {
        session.set_script_reload_state(ScriptReloadState::Idle);
        return Err(ScriptReloadError::NoLoadedManagedScripts);
    }

    session.set_script_reload_state(ScriptReloadState::Reloading);
    session.push_console_entry(ConsoleEntry::info("Before script reload.", "before script reload"));

    let outcome = session.reload_active_play_scripts();
    match outcome {
        Ok(result) => {
            session.set_script_reload_state(ScriptReloadState::Idle);
            session.push_console_entry(ConsoleEntry::info(result.message.clone(), "after script reload"));
            Ok(result)
        }
        Err(err) => {
            session.set_script_reload_state(ScriptReloadState::ReloadFailed);
            session.push_console_entry(ConsoleEntry::error(err.to_string(), "script reload failed"));
            Err(ScriptReloadError::Session(err))
        }
    }
}

fn merge_script_reload_message(mut result: EditorCommandResult, reload_message: &str) -> EditorCommandResult {
    result.message = format!("{} {reload_message}", result.message);
    for hint in [
        EditorRefreshHint::Console,
        EditorRefreshHint::Project,
        EditorRefreshHint::Inspector,
    ] {
        if !result.refresh_hints.contains(&hint) {
            result.refresh_hints.push(hint);
        }
    }
    result
}

pub fn refresh_native_scripts(session: &mut EditorSession, project_dir: &Path) -> Vec<EditorRefreshHint> {
    if let Err(error) = acacia_editor_manifest::refresh_native_script_manifest(project_dir) {
        session.push_console_entry(ConsoleEntry::warn(
            format!("Rust script manifest refresh failed: {error}"),
            "scripting",
        ));
        return vec![EditorRefreshHint::Console];
    }
    session.reload_native_script_behaviors().refresh_hints
}
