use acacia_editor::play::ScriptReloadResult;
use acacia_editor::project::BuildOutcome;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    EditorSession, ScriptChangePolicy, ScriptReloadState,
};
use acacia_editor::state::ConsoleEntry;
use std::path::Path;

pub fn apply_script_build(
    session: &mut EditorSession,
    outcome: BuildOutcome,
    stop_play: impl FnOnce(&mut EditorSession) -> Result<EditorCommandResult, String>,
) -> EditorCommandResult {
    let build_result = session.apply_script_build_result(Ok(outcome));
    if build_result.status == EditorCommandStatus::Failed {
        return build_result;
    }

    let play_status = session.play_status();
    if !play_status.backend_active || !play_status.scripts_loaded {
        session.set_script_reload_state(ScriptReloadState::Idle);
        return build_result;
    }

    if session.script_reload_locked() {
        session.set_script_reload_state(ScriptReloadState::ReloadPending);
        session.push_console_entry(ConsoleEntry::warn(
            "Script reload is locked; reload remains pending.",
            "script reload pending",
        ));
        return merge_script_reload_message(
            build_result,
            "Script reload pending because reload is locked.",
        );
    }

    match session.script_change_policy() {
        ScriptChangePolicy::ReloadAndContinue => match reload_play_scripts(session) {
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
            session.set_script_reload_state(ScriptReloadState::ReloadPending);
            session.push_console_entry(ConsoleEntry::info(
                "Script reload deferred until play mode exits.",
                "script reload pending",
            ));
            merge_script_reload_message(
                build_result,
                "Script reload pending until play mode exits.",
            )
        }
        ScriptChangePolicy::StopPlayAndReload => match stop_play(session) {
            Ok(_) => {
                session.set_script_reload_state(ScriptReloadState::Idle);
                session.push_console_entry(ConsoleEntry::info(
                    "Stopped play mode; rebuilt scripts will load on the next play session.",
                    "script reload after stop",
                ));
                merge_script_reload_message(
                    build_result,
                    "Stopped play mode; rebuilt scripts will load on next play.",
                )
            }
            Err(err) => {
                session.set_script_reload_state(ScriptReloadState::ReloadFailed);
                session.push_console_entry(ConsoleEntry::error(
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
        },
    }
}

pub fn reload_play_scripts(session: &mut EditorSession) -> Result<ScriptReloadResult, String> {
    if session.script_reload_locked() {
        session.set_script_reload_state(ScriptReloadState::ReloadPending);
        return Err("script reload is locked".to_string());
    }
    let play_status = session.play_status();
    if !play_status.backend_active {
        session.set_script_reload_state(ScriptReloadState::Idle);
        return Err("no play session is active".to_string());
    }
    if !play_status.scripts_loaded {
        session.set_script_reload_state(ScriptReloadState::Idle);
        return Err("the active play session has no loaded managed scripts".to_string());
    }

    session.set_script_reload_state(ScriptReloadState::Reloading);
    session.push_console_entry(ConsoleEntry::info(
        "Before script reload.",
        "before script reload",
    ));

    let outcome = session.reload_active_play_scripts();
    match outcome {
        Ok(result) => {
            session.set_script_reload_state(ScriptReloadState::Idle);
            session.push_console_entry(ConsoleEntry::info(
                result.message.clone(),
                "after script reload",
            ));
            Ok(result)
        }
        Err(err) => {
            let message = err.to_string();
            session.set_script_reload_state(ScriptReloadState::ReloadFailed);
            session
                .push_console_entry(ConsoleEntry::error(message.clone(), "script reload failed"));
            Err(message)
        }
    }
}

fn merge_script_reload_message(
    mut result: EditorCommandResult,
    reload_message: &str,
) -> EditorCommandResult {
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

pub fn refresh_native_scripts(
    session: &mut EditorSession,
    project_dir: &Path,
) -> Vec<EditorRefreshHint> {
    if let Err(error) = acacia_editor_manifest::refresh_native_script_manifest(project_dir) {
        session.push_console_entry(ConsoleEntry::warn(
            format!("Rust script manifest refresh failed: {error}"),
            "scripting",
        ));
        return vec![EditorRefreshHint::Console];
    }
    session.reload_native_script_behaviors().refresh_hints
}
