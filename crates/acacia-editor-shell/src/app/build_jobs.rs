use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::{
    self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError,
};
use acacia_editor::service::{
    EditorCommandErrorKind, EditorCommandStatus, EditorJobId, EditorJobStatus, EditorRefreshHint,
};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::managed_editor::ManagedEditorDeclarations;
use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

use super::console::push_console_error;
use super::managed_declarations::reload_managed_editor_declarations_after_build;
use super::play_runtime::enter_play;
use super::play_session::PlaySessionState;
use super::script_build::apply_script_build_result_with_live_reload;
use super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};
use super::toast::{push_toast, ToastKind};

/// Outcome of a background Build Scripts job, sent from the build thread back to
/// the UI thread over an `mpsc` channel and drained by the viewport timer. All
/// fields are `Send` (the editor types involved carry no `Rc`/raw pointers), so
/// the closure that produces this can run off-thread; the timer applies it via
/// `EditorService::apply_script_build_result` and resolves the job.
pub(super) enum BuildScriptsCompletion {
    Success {
        job_id: EditorJobId,
        outcome: BuildOutcome,
    },
    Failure {
        job_id: EditorJobId,
        error: EditorProjectError,
    },
    /// The build was cancelled (the user clicked Cancel in the Tasks panel and
    /// the live `dotnet` process was killed). The job has *already* been flipped
    /// to `Cancelled` on the UI thread by the cancel handler, so the timer drain
    /// only needs to log + clear the building flag -- it must NOT apply a result
    /// over the already-terminal job. See the drain's race guard.
    Cancelled { job_id: EditorJobId },
}

/// A streamed output line, or the terminal result, of a background platform build
/// (File > Build...). Sent from the build thread and drained by the viewport timer:
/// each `Line` is appended to the Console as it arrives; `Done` resolves the Tasks
/// job. Separate from [`BuildScriptsCompletion`](BuildScriptsCompletion) so the
/// two build paths stay isolated.
pub(super) enum PlatformBuildMessage {
    Line {
        job_id: EditorJobId,
        line: String,
    },
    Done {
        job_id: EditorJobId,
        result: Result<project::PlatformBuildSummary, project::PlatformBuildError>,
    },
}

pub(super) struct ScriptBuildDrain<'a> {
    pub(super) window: &'a MainWindow,
    pub(super) host: &'a Rc<RefCell<EditorHost>>,
    pub(super) play_backend: &'a Rc<RefCell<RuntimePlayBackend>>,
    pub(super) play_state: &'a Rc<RefCell<PlaySessionState>>,
    pub(super) playing: &'a Rc<RefCell<bool>>,
    pub(super) paused: &'a Rc<RefCell<bool>>,
    pub(super) renderer: &'a Rc<RefCell<ViewportRenderer>>,
    pub(super) play_renderer: &'a Rc<RefCell<ViewportRenderer>>,
    pub(super) viewport_frame_requests: &'a Rc<RefCell<u8>>,
    pub(super) game_view_frame_requests: &'a Rc<RefCell<u8>>,
    pub(super) active_build: &'a Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pub(super) pending_play_after_build: &'a Rc<RefCell<Option<EditorJobId>>>,
    pub(super) project_root: &'a Path,
    pub(super) managed_editor: &'a Rc<RefCell<ManagedEditorDeclarations>>,
}

pub(super) struct PlatformBuildDrain<'a> {
    pub(super) window: &'a MainWindow,
    pub(super) host: &'a Rc<RefCell<EditorHost>>,
    pub(super) active_build: &'a Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
}

/// Drain completed Build Scripts jobs on the UI thread.
///
/// The worker only reports a terminal message. Applying the result, live-reload
/// policy, job resolution, and deferred play entry all need UI state, so keeping
/// this logic beside the build worker protocol avoids duplicating job semantics
/// in the main viewport timer.
pub(super) fn drain_script_build_completions(
    rx: &std::sync::mpsc::Receiver<BuildScriptsCompletion>,
    ctx: ScriptBuildDrain<'_>,
) {
    let ScriptBuildDrain {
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
        active_build,
        pending_play_after_build,
        project_root,
        managed_editor,
    } = ctx;

    let mut drained_build = false;
    while let Ok(completion) = rx.try_recv() {
        drained_build = true;
        let completion_job_id = match &completion {
            BuildScriptsCompletion::Success { job_id, .. }
            | BuildScriptsCompletion::Failure { job_id, .. }
            | BuildScriptsCompletion::Cancelled { job_id } => *job_id,
        };
        let already_cancelled = host
            .borrow()
            .service()
            .jobs()
            .iter()
            .any(|job| job.id == completion_job_id && job.status == EditorJobStatus::Cancelled);
        let mut enter_play_after_build = false;
        match completion {
            // The user cancelled, or a result raced in after the cancel already
            // flipped the job: leave the job terminal, apply nothing.
            BuildScriptsCompletion::Cancelled { .. } => {}
            _ if already_cancelled => {}
            BuildScriptsCompletion::Success { job_id, outcome } => {
                // Captured before `outcome` moves into the call below: reloading
                // managed declarations (E23) needs the freshly built assembly
                // path, but only once the build has actually succeeded.
                let script_assembly_path = outcome.script_assembly_path.clone();
                // Also captured before the move: `apply_script_build_result`
                // folds this into a console warning, but the console is buried
                // (see `push_toast`'s doc comment / dogfood finding X1) -- raise
                // it as a toast too so a header-only script inspector is
                // explained the moment the build lands.
                let descriptor_warning = outcome.descriptor_warning.clone();
                let result = apply_script_build_result_with_live_reload(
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
                    project_root,
                    outcome,
                );
                let succeeded = result.status != EditorCommandStatus::Failed;
                {
                    let mut host = host.borrow_mut();
                    if !succeeded {
                        let kind = result.error_kind.unwrap_or(EditorCommandErrorKind::State);
                        host.service_mut().fail_job(job_id, kind, result.message);
                    } else {
                        host.service_mut().complete_job(job_id, result.message);
                        enter_play_after_build = pending_play_after_build
                            .borrow()
                            .is_some_and(|pending| pending == job_id);
                    }
                }
                if succeeded {
                    reload_managed_editor_declarations_after_build(
                        window,
                        host,
                        managed_editor,
                        &script_assembly_path,
                    );
                    if let Some(warning) = descriptor_warning {
                        push_toast(window, ToastKind::Warn, warning);
                    }
                }
            }
            BuildScriptsCompletion::Failure { job_id, error } => {
                let kind = host
                    .borrow_mut()
                    .service_mut()
                    .apply_script_build_result(Err(error))
                    .error_kind
                    .unwrap_or(EditorCommandErrorKind::ExternalTool);
                host.borrow_mut()
                    .service_mut()
                    .fail_job(job_id, kind, "Script build failed.");
            }
        }

        // This build settled: drop its cancel handle so a later cancel click
        // finds no live build.
        if active_build
            .borrow()
            .as_ref()
            .is_some_and(|(id, _)| *id == completion_job_id)
        {
            *active_build.borrow_mut() = None;
        }
        if pending_play_after_build
            .borrow()
            .is_some_and(|pending| pending == completion_job_id)
        {
            *pending_play_after_build.borrow_mut() = None;
            if enter_play_after_build {
                if let Err(err) = enter_play(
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
                    project_root,
                ) {
                    push_console_error(window, host, err, "play");
                }
            }
        }
    }
    if drained_build {
        set_is_building_surfaces(window, false);
        let snapshot = host.borrow().service().snapshot();
        sync_hints_surfaces(
            window,
            &snapshot,
            &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
        );
    }
}

/// Drain streamed platform-build output and terminal results on the UI thread.
pub(super) fn drain_platform_build_messages(
    rx: &std::sync::mpsc::Receiver<PlatformBuildMessage>,
    ctx: PlatformBuildDrain<'_>,
) {
    let PlatformBuildDrain {
        window,
        host,
        active_build,
    } = ctx;

    // Keep a noisy build from monopolizing a UI frame. Leftover lines drain on
    // the next timer tick. Only lines count toward the budget; a queued Done
    // resolves one tick later when the line budget is full.
    const MAX_BUILD_LINES_PER_TICK: usize = 512;

    let mut platform_console = false;
    let mut platform_jobs = false;
    let mut platform_lines_drained = 0usize;
    while platform_lines_drained < MAX_BUILD_LINES_PER_TICK {
        let message = match rx.try_recv() {
            Ok(message) => message,
            Err(_) => break,
        };
        match message {
            PlatformBuildMessage::Line { job_id, line } => {
                platform_lines_drained += 1;
                // Drop stragglers from a build that is no longer active so they
                // cannot interleave under a different job, or after cancellation.
                let owns = active_build
                    .borrow()
                    .as_ref()
                    .is_some_and(|(id, _)| *id == job_id);
                if owns {
                    host.borrow_mut()
                        .service_mut()
                        .push_console_entry(ConsoleEntry::info(line, "build"));
                    platform_console = true;
                }
            }
            PlatformBuildMessage::Done { job_id, result } => {
                let still_active = active_build
                    .borrow()
                    .as_ref()
                    .is_some_and(|(id, _)| *id == job_id);
                if still_active {
                    {
                        let mut host = host.borrow_mut();
                        let service = host.service_mut();
                        match result {
                            // Defensive: a Cancelled result means the handle was
                            // tripped, which also clears the slot, so this arm is
                            // normally unreachable while still_active.
                            Err(project::PlatformBuildError::Cancelled) => {}
                            Ok(summary) => {
                                service.push_console_entry(ConsoleEntry::info(
                                    format!("Build succeeded: {}.", summary.label),
                                    "build",
                                ));
                                service.complete_job(job_id, "Build complete.");
                            }
                            Err(error) => {
                                service.push_console_entry(ConsoleEntry::error(
                                    error.to_string(),
                                    "build",
                                ));
                                service.fail_job(
                                    job_id,
                                    EditorCommandErrorKind::ExternalTool,
                                    "Build failed.",
                                );
                            }
                        }
                    }
                    *active_build.borrow_mut() = None;
                    platform_console = true;
                }
                // Always re-enable the build surfaces and re-sync Jobs. This is
                // idempotent if the cancel handler already did it.
                set_is_building_surfaces(window, false);
                platform_jobs = true;
            }
        }
    }
    if platform_console || platform_jobs {
        let mut hints = Vec::new();
        if platform_jobs {
            hints.push(EditorRefreshHint::Jobs);
        }
        if platform_console {
            hints.push(EditorRefreshHint::Console);
        }
        let snapshot = host.borrow().service().snapshot();
        sync_hints_surfaces(window, &snapshot, &hints);
    }
}

/// Run the blocking script build on a detached thread and report the result back
/// over `tx`. The blocking call is wrapped in `catch_unwind` so a panicking build
/// (e.g. a `dotnet` integration that aborts) still produces a `Failure` completion
/// rather than leaving the job stuck `Running` forever. The send is best-effort:
/// if the receiver (the viewport timer) is gone the editor is shutting down.
pub(super) fn spawn_build_scripts_thread(
    tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    job_id: EditorJobId,
    params: BuildScriptsParams,
    cancel: BuildCancelHandle,
) {
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind({
            let cancel = cancel.clone();
            move || project::run_build_scripts_blocking(&params, &cancel)
        });
        let completion = match result {
            Ok(Ok(outcome)) => BuildScriptsCompletion::Success { job_id, outcome },
            // A cancelled build is distinct from a real failure: the worker
            // returns `BuildCancelled` when the handle was tripped. Map it to the
            // Cancelled completion so the drain leaves the (already-Cancelled) job
            // alone instead of failing it.
            Ok(Err(EditorProjectError::BuildCancelled)) => {
                BuildScriptsCompletion::Cancelled { job_id }
            }
            Ok(Err(error)) => BuildScriptsCompletion::Failure { job_id, error },
            Err(_) => BuildScriptsCompletion::Failure {
                job_id,
                error: EditorProjectError::DotnetBuildFailed(
                    "the script build thread panicked".to_string(),
                ),
            },
        };
        let _ = tx.send(completion);
    });
}

/// Run a platform build (`acacia build` / `acacia run`) on a detached thread,
/// streaming each output line back over `tx` and reporting the terminal result.
/// Mirrors [`spawn_build_scripts_thread`]; the blocking call is wrapped in
/// `catch_unwind` so a panicking build still resolves the job rather than leaving
/// it stuck `Running`.
pub(super) fn spawn_platform_build_thread(
    tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    job_id: EditorJobId,
    params: project::PlatformBuildParams,
    cancel: BuildCancelHandle,
) {
    std::thread::spawn(move || {
        let line_tx = tx.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            project::run_platform_build_blocking(&params, &cancel, |line| {
                let _ = line_tx.send(PlatformBuildMessage::Line { job_id, line });
            })
        }));
        let result = match result {
            Ok(result) => result,
            Err(_) => Err(project::PlatformBuildError::Failed { code: None }),
        };
        let _ = tx.send(PlatformBuildMessage::Done { job_id, result });
    });
}
