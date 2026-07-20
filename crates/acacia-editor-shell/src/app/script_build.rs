use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::play::{ScriptReloadMode, ScriptReloadResult};
use acacia_editor::project::BuildOutcome;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    EditorSession, ScriptChangePolicy, ScriptReloadState,
};
use acacia_editor::state::ConsoleEntry;

use crate::thumbnails::ThumbnailCache;
use crate::MainWindow;

use super::floating_windows::FloatingWindows;
use super::play_actions::presentation::PlayPresentation;
use super::surface_sync::sync_hints_surfaces;

pub(super) fn apply_script_build_result_with_live_reload(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    play_presentation: &PlayPresentation,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache,
    outcome: BuildOutcome,
) -> EditorCommandResult {
    let build_result = session.borrow_mut().apply_script_build_result(Ok(outcome));
    if build_result.status == EditorCommandStatus::Failed {
        return build_result;
    }

    let play_status = session.borrow().play_status();
    if !play_status.backend_active || !play_status.scripts_loaded {
        session
            .borrow_mut()
            .set_script_reload_state(ScriptReloadState::Idle);
        return build_result;
    }

    let (locked, policy) = {
        let session = session.borrow();
        (
            session.script_reload_locked(),
            session.script_change_policy(),
        )
    };

    if locked {
        {
            let mut session = session.borrow_mut();
            session.set_script_reload_state(ScriptReloadState::ReloadPending);
            session.push_console_entry(ConsoleEntry::warn(
                "Script reload is locked; reload remains pending.",
                "script reload pending",
            ));
        }
        sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
        return merge_script_reload_message(
            build_result,
            "Script reload pending because reload is locked.",
        );
    }

    match policy {
        ScriptChangePolicy::ReloadAndContinue => {
            match reload_visible_play_scripts(window, session, floating_windows, thumbnails) {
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
            }
        }
        ScriptChangePolicy::ReloadAfterPlay => {
            {
                let mut session = session.borrow_mut();
                session.set_script_reload_state(ScriptReloadState::ReloadPending);
                session.push_console_entry(ConsoleEntry::info(
                    "Script reload deferred until play mode exits.",
                    "script reload pending",
                ));
            }
            sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
            merge_script_reload_message(
                build_result,
                "Script reload pending until play mode exits.",
            )
        }
        ScriptChangePolicy::StopPlayAndReload => {
            match play_presentation.exit(window, floating_windows) {
                Ok(_) => {
                    {
                        let mut session = session.borrow_mut();
                        session.set_script_reload_state(ScriptReloadState::Idle);
                        session.push_console_entry(ConsoleEntry::info(
                            "Stopped play mode; rebuilt scripts will load on the next play session.",
                            "script reload after stop",
                        ));
                    }
                    sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
                    merge_script_reload_message(
                        build_result,
                        "Stopped play mode; rebuilt scripts will load on next play.",
                    )
                }
                Err(err) => {
                    {
                        let mut session = session.borrow_mut();
                        session.set_script_reload_state(ScriptReloadState::ReloadFailed);
                        session.push_console_entry(ConsoleEntry::error(
                            format!("StopPlayAndReload failed: {err}"),
                            "script reload failed",
                        ));
                    }
                    sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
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

pub(super) fn reload_visible_play_scripts(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache,
) -> Result<ScriptReloadResult, String> {
    if session.borrow().script_reload_locked() {
        session
            .borrow_mut()
            .set_script_reload_state(ScriptReloadState::ReloadPending);
        sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
        return Err("script reload is locked".to_string());
    }
    let play_status = session.borrow().play_status();
    if !play_status.backend_active {
        session
            .borrow_mut()
            .set_script_reload_state(ScriptReloadState::Idle);
        sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
        return Err("no play session is active".to_string());
    }
    if !play_status.scripts_loaded {
        session
            .borrow_mut()
            .set_script_reload_state(ScriptReloadState::Idle);
        sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
        return Err("the active play session has no loaded managed scripts".to_string());
    }

    {
        let mut session = session.borrow_mut();
        session.set_script_reload_state(ScriptReloadState::Reloading);
        session.push_console_entry(ConsoleEntry::info(
            "Before script reload.",
            "before script reload",
        ));
    }
    sync_script_reload_surfaces(window, session, floating_windows, thumbnails);

    let outcome = session.borrow_mut().reload_active_play_scripts();
    match outcome {
        Ok(result) => {
            {
                let mut session = session.borrow_mut();
                session.set_script_reload_state(ScriptReloadState::Idle);
                session.push_console_entry(ConsoleEntry::info(
                    result.message.clone(),
                    "after script reload",
                ));
            }
            sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
            Ok(result)
        }
        Err(err) => {
            let message = err.to_string();
            {
                let mut session = session.borrow_mut();
                session.set_script_reload_state(ScriptReloadState::ReloadFailed);
                session.push_console_entry(ConsoleEntry::error(
                    message.clone(),
                    "script reload failed",
                ));
            }
            sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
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

pub(super) fn script_reload_mode_label(mode: ScriptReloadMode) -> &'static str {
    match mode {
        ScriptReloadMode::Patch => "Patch",
        ScriptReloadMode::Full => "Full",
    }
}

fn sync_script_reload_surfaces(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache,
) {
    let snapshot = session.borrow().snapshot();
    sync_hints_surfaces(
        window,
        &snapshot,
        &[
            EditorRefreshHint::Console,
            EditorRefreshHint::Project,
            EditorRefreshHint::Inspector,
        ],
        floating_windows,
        thumbnails,
    );
}
