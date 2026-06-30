use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::play::{PlayModeBackend, ScriptReloadMode, ScriptReloadResult};
use acacia_editor::project::{self, BuildCancelHandle, BuildOutcome};
use acacia_editor::service::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorJobId, EditorJobKind,
    EditorRefreshHint, ScriptChangePolicy, ScriptReloadState,
};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_runtime::RuntimePlayBackend;

#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;
use crate::MainWindow;

use super::build_jobs::{spawn_build_scripts_thread, BuildScriptsCompletion};
use super::play_runtime::exit_play;
use super::play_session::PlaySessionState;
use super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};

pub(super) fn start_build_scripts_job(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    build_tx: &std::sync::mpsc::Sender<BuildScriptsCompletion>,
) -> (EditorCommandResult, Option<EditorJobId>) {
    if active_build.borrow().is_some() {
        return (
            EditorCommandResult::failed(
                "A build is already running.",
                "build",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Jobs],
            ),
            None,
        );
    }

    let (job_id, params) = {
        let mut host = host.borrow_mut();
        let service = host.service_mut();
        let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
        service.start_job(job_id);
        service.set_script_reload_state(ScriptReloadState::Building);
        let params = project::prepare_build_scripts_params(service.project_path());
        (job_id, params)
    };

    match params {
        Ok(params) => {
            set_is_building_surfaces(window, true);
            let cancel = BuildCancelHandle::new();
            *active_build.borrow_mut() = Some((job_id, cancel.clone()));
            let snapshot = host.borrow().service().snapshot();
            sync_hints_surfaces(window, &snapshot, &[EditorRefreshHint::Jobs]);
            spawn_build_scripts_thread(build_tx.clone(), job_id, params, cancel);
            (
                EditorCommandResult::succeeded(
                    "Build Scripts started.",
                    "scripting",
                    vec![EditorRefreshHint::Jobs],
                ),
                Some(job_id),
            )
        }
        Err(error) => {
            let kind = host
                .borrow_mut()
                .service_mut()
                .apply_script_build_result(Err(error))
                .error_kind
                .unwrap_or(EditorCommandErrorKind::ExternalTool);
            host.borrow_mut()
                .service_mut()
                .fail_job(job_id, kind.clone(), "Script build failed.");
            let snapshot = host.borrow().service().snapshot();
            sync_hints_surfaces(
                window,
                &snapshot,
                &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
            (
                EditorCommandResult::failed(
                    "Script build failed to start.",
                    "scripting",
                    kind,
                    vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
                ),
                Some(job_id),
            )
        }
    }
}

pub(super) fn apply_script_build_result_with_live_reload(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    project_root: &Path,
    outcome: BuildOutcome,
) -> EditorCommandResult {
    let build_result = host
        .borrow_mut()
        .service_mut()
        .apply_script_build_result(Ok(outcome));
    if build_result.status == EditorCommandStatus::Failed {
        return build_result;
    }

    if !play_backend.borrow().is_active() || !play_backend.borrow().scripts_loaded() {
        host.borrow_mut()
            .service_mut()
            .set_script_reload_state(ScriptReloadState::Idle);
        return build_result;
    }

    let (locked, policy) = {
        let host = host.borrow();
        let service = host.service();
        (
            service.script_reload_locked(),
            service.script_change_policy(),
        )
    };

    if locked {
        {
            let mut host = host.borrow_mut();
            let service = host.service_mut();
            service.set_script_reload_state(ScriptReloadState::ReloadPending);
            service.push_console_entry(ConsoleEntry::warn(
                "Script reload is locked; reload remains pending.",
                "script reload pending",
            ));
        }
        sync_script_reload_surfaces_for_host(window, host);
        return merge_script_reload_message(
            build_result,
            "Script reload pending because reload is locked.",
        );
    }

    match policy {
        ScriptChangePolicy::ReloadAndContinue => {
            match reload_visible_play_scripts(window, host, play_backend, project_root) {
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
                let mut host = host.borrow_mut();
                let service = host.service_mut();
                service.set_script_reload_state(ScriptReloadState::ReloadPending);
                service.push_console_entry(ConsoleEntry::info(
                    "Script reload deferred until play mode exits.",
                    "script reload pending",
                ));
            }
            sync_script_reload_surfaces_for_host(window, host);
            merge_script_reload_message(
                build_result,
                "Script reload pending until play mode exits.",
            )
        }
        ScriptChangePolicy::StopPlayAndReload => {
            match exit_play(
                window,
                host,
                play_backend,
                play_state,
                playing,
                paused,
                renderer,
                play_renderer,
                viewport_frame_requests,
                game_view_frame_requests,
            ) {
                Ok(()) => {
                    {
                        let mut host = host.borrow_mut();
                        let service = host.service_mut();
                        service.set_script_reload_state(ScriptReloadState::Idle);
                        service.push_console_entry(ConsoleEntry::info(
                            "Stopped play mode; rebuilt scripts will load on the next play session.",
                            "script reload after stop",
                        ));
                    }
                    sync_script_reload_surfaces_for_host(window, host);
                    merge_script_reload_message(
                        build_result,
                        "Stopped play mode; rebuilt scripts will load on next play.",
                    )
                }
                Err(err) => {
                    {
                        let mut host = host.borrow_mut();
                        let service = host.service_mut();
                        service.set_script_reload_state(ScriptReloadState::ReloadFailed);
                        service.push_console_entry(ConsoleEntry::error(
                            format!("StopPlayAndReload failed: {err}"),
                            "script reload failed",
                        ));
                    }
                    sync_script_reload_surfaces_for_host(window, host);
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
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    project_root: &Path,
) -> Result<ScriptReloadResult, String> {
    if host.borrow().service().script_reload_locked() {
        host.borrow_mut()
            .service_mut()
            .set_script_reload_state(ScriptReloadState::ReloadPending);
        sync_script_reload_surfaces_for_host(window, host);
        return Err("script reload is locked".to_string());
    }
    if !play_backend.borrow().is_active() {
        host.borrow_mut()
            .service_mut()
            .set_script_reload_state(ScriptReloadState::Idle);
        sync_script_reload_surfaces_for_host(window, host);
        return Err("no play session is active".to_string());
    }
    if !play_backend.borrow().scripts_loaded() {
        host.borrow_mut()
            .service_mut()
            .set_script_reload_state(ScriptReloadState::Idle);
        sync_script_reload_surfaces_for_host(window, host);
        return Err("the active play session has no loaded managed scripts".to_string());
    }

    {
        let mut host = host.borrow_mut();
        let service = host.service_mut();
        service.set_script_reload_state(ScriptReloadState::Reloading);
        service.push_console_entry(ConsoleEntry::info(
            "Before script reload.",
            "before script reload",
        ));
    }
    sync_script_reload_surfaces_for_host(window, host);

    let outcome = play_backend.borrow_mut().reload_scripts(project_root);
    match outcome {
        Ok(result) => {
            {
                let mut host = host.borrow_mut();
                let service = host.service_mut();
                service.set_script_reload_state(ScriptReloadState::Idle);
                service.push_console_entry(ConsoleEntry::info(
                    result.message.clone(),
                    "after script reload",
                ));
            }
            sync_script_reload_surfaces_for_host(window, host);
            Ok(result)
        }
        Err(err) => {
            let message = err.to_string();
            {
                let mut host = host.borrow_mut();
                let service = host.service_mut();
                service.set_script_reload_state(ScriptReloadState::ReloadFailed);
                service.push_console_entry(ConsoleEntry::error(
                    message.clone(),
                    "script reload failed",
                ));
            }
            sync_script_reload_surfaces_for_host(window, host);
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

fn sync_script_reload_surfaces_for_host(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let snapshot = host.borrow().service().snapshot();
    sync_hints_surfaces(
        window,
        &snapshot,
        &[
            EditorRefreshHint::Console,
            EditorRefreshHint::Project,
            EditorRefreshHint::Inspector,
        ],
    );
}
