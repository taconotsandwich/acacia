use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::thread::JoinHandle;

use acacia_editor::project::{self, BuildCancelHandle};
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorJobId, EditorJobKind,
    EditorJobStatus, EditorRefreshHint, EditorSession, ScriptReloadState,
};
use acacia_editor::state::ConsoleEntry;
use slint::{ComponentHandle, SharedString};

use crate::managed_editor::ManagedEditorDeclarations;
use crate::thumbnails::ThumbnailCache;
use crate::{EditorBridge, MainWindow};

use super::super::console::{push_console_error, push_console_info};
use super::super::floating_windows::FloatingWindows;
use super::super::managed_declarations::reload_managed_editor_declarations_after_build;
use super::super::play_actions::presentation::PlayPresentation;
use super::super::project_capabilities::build_target_for_project;
use super::super::script_build::apply_script_build_result_with_live_reload;
use super::super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};
use super::super::toast::{ToastKind, ToastQueue};
use super::ScriptBuildStart;

mod workers;
use workers::{
    spawn_build_scripts_thread, spawn_platform_build_thread, BuildScriptsCompletion,
    PlatformBuildMessage,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BuildKind {
    Scripts,
    Platform,
}

struct ActiveBuild {
    job_id: EditorJobId,
    kind: BuildKind,
    cancel: BuildCancelHandle,
    worker: Option<JoinHandle<()>>,
}

pub(super) struct BuildWork {
    script_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    script_rx: std::sync::mpsc::Receiver<BuildScriptsCompletion>,
    platform_tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    platform_rx: std::sync::mpsc::Receiver<PlatformBuildMessage>,
    active: Option<ActiveBuild>,
    deferred_play: Option<EditorJobId>,
}

pub(super) struct BuildTick<'a> {
    pub(super) window: &'a MainWindow,
    pub(super) session: &'a Rc<RefCell<EditorSession>>,
    pub(super) play_presentation: &'a PlayPresentation,
    pub(super) managed_editor: &'a Rc<RefCell<ManagedEditorDeclarations>>,
    pub(super) floating_windows: &'a FloatingWindows,
    pub(super) thumbnails: &'a ThumbnailCache,
    pub(super) toasts: &'a ToastQueue,
}

impl BuildWork {
    pub(super) fn new() -> Self {
        let (script_tx, script_rx) = std::sync::mpsc::channel();
        let (platform_tx, platform_rx) = std::sync::mpsc::channel();
        Self {
            script_tx,
            script_rx,
            platform_tx,
            platform_rx,
            active: None,
            deferred_play: None,
        }
    }

    pub(super) fn start_script_build(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        defer_play: bool,
    ) -> ScriptBuildStart {
        if self.active.is_some() {
            return ScriptBuildStart {
                result: EditorCommandResult::failed(
                    "A build is already running.",
                    "build",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Jobs],
                ),
                job_id: None,
                worker_started: false,
            };
        }

        let (job_id, params) = {
            let mut session = session.borrow_mut();
            let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
            session.start_job(job_id);
            session.set_script_reload_state(ScriptReloadState::Building);
            let params = project::prepare_build_scripts_params(session.project_path());
            (job_id, params)
        };

        match params {
            Ok(params) => {
                let cancel = BuildCancelHandle::new();
                let worker = spawn_build_scripts_thread(
                    self.script_tx.clone(),
                    job_id,
                    params,
                    cancel.clone(),
                );
                self.active = Some(ActiveBuild {
                    job_id,
                    kind: BuildKind::Scripts,
                    cancel,
                    worker: Some(worker),
                });
                self.deferred_play = defer_play.then_some(job_id);
                set_is_building_surfaces(window, floating_windows, true);
                sync_jobs(window, session, floating_windows, thumbnails);
                ScriptBuildStart {
                    result: EditorCommandResult::succeeded(
                        "Build Scripts started.",
                        "scripting",
                        vec![EditorRefreshHint::Jobs],
                    ),
                    job_id: Some(job_id),
                    worker_started: true,
                }
            }
            Err(error) => {
                let kind = session
                    .borrow_mut()
                    .apply_script_build_result(Err(error))
                    .error_kind
                    .unwrap_or(EditorCommandErrorKind::ExternalTool);
                {
                    let mut session = session.borrow_mut();
                    session.fail_job(job_id, kind.clone(), "Script build failed.");
                }
                sync_hints(
                    window,
                    session,
                    floating_windows,
                    thumbnails,
                    &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
                );
                ScriptBuildStart {
                    result: EditorCommandResult::failed(
                        "Script build failed to start.",
                        "scripting",
                        kind,
                        vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
                    ),
                    job_id: Some(job_id),
                    worker_started: false,
                }
            }
        }
    }

    pub(super) fn start_platform_build(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        project_root: &Path,
        run: bool,
    ) {
        let bridge = window.global::<EditorBridge>();
        if !bridge.get_can_open_build_window() {
            bridge.set_build_window_error("acacia-platform-build is not enabled.".into());
            return;
        }
        if self.active.is_some() {
            bridge.set_build_window_error("A build is already running.".into());
            return;
        }

        let target = match build_target_for_project(project_root, bridge.get_build_target_index()) {
            Ok(target) => *target,
            Err(error) => {
                bridge.set_build_window_error(SharedString::from(error));
                return;
            }
        };
        let profile = if bridge.get_build_release_mode() {
            "release"
        } else {
            "dev"
        };
        let run = run && target.run_supported;
        let (job_id, params) = {
            let mut session = session.borrow_mut();
            let label = format!(
                "{} {} ({profile})",
                if run { "Run" } else { "Build" },
                target.label
            );
            let job_id =
                session.enqueue_job(EditorJobKind::Custom("PlatformBuild".to_string()), label);
            session.start_job(job_id);
            let params = project::prepare_platform_build_params(
                session.project_path(),
                target.token,
                profile,
                run,
            );
            (job_id, params)
        };

        match params {
            Ok(params) => {
                session.borrow_mut().push_console_entry(ConsoleEntry::info(
                    format!("Using acacia CLI: {}", params.acacia_bin.display()),
                    "build",
                ));
                let cancel = BuildCancelHandle::new();
                let worker = spawn_platform_build_thread(
                    self.platform_tx.clone(),
                    job_id,
                    params,
                    cancel.clone(),
                );
                self.active = Some(ActiveBuild {
                    job_id,
                    kind: BuildKind::Platform,
                    cancel,
                    worker: Some(worker),
                });
                set_is_building_surfaces(window, floating_windows, true);
                bridge.set_build_window_error(SharedString::new());
                sync_hints(
                    window,
                    session,
                    floating_windows,
                    thumbnails,
                    &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
                );
            }
            Err(error) => {
                session.borrow_mut().fail_job(
                    job_id,
                    EditorCommandErrorKind::ExternalTool,
                    "Build failed to start.",
                );
                bridge.set_build_window_error(error.to_string().into());
                sync_jobs(window, session, floating_windows, thumbnails);
            }
        }
    }

    pub(super) fn cancel_job(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        job_id: EditorJobId,
    ) -> bool {
        let Some(active_kind) = self.request_cancel(job_id) else {
            return false;
        };
        if self.deferred_play == Some(job_id) {
            self.deferred_play = None;
        }
        {
            let mut session = session.borrow_mut();
            session.cancel_job(job_id);
            if active_kind == BuildKind::Scripts {
                session.set_script_reload_state(ScriptReloadState::Idle);
            }
        }
        push_console_info(
            window,
            session,
            floating_windows,
            "Build cancellation requested.".to_string(),
            "build",
        );
        sync_hints(
            window,
            session,
            floating_windows,
            thumbnails,
            &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
        );
        true
    }

    pub(super) fn tick(&mut self, tick: BuildTick<'_>) {
        self.drain_script_completions(&tick);
        self.drain_platform_messages(&tick);
    }

    pub(super) fn shutdown(&mut self) {
        if let Some(mut active) = self.active.take() {
            active.cancel.cancel();
            if let Some(worker) = active.worker.take() {
                let _ = worker.join();
            }
        }
        self.deferred_play = None;
    }

    fn drain_script_completions(&mut self, tick: &BuildTick<'_>) {
        while let Ok(completion) = self.script_rx.try_recv() {
            let job_id = match &completion {
                BuildScriptsCompletion::Success { job_id, .. }
                | BuildScriptsCompletion::Failure { job_id, .. }
                | BuildScriptsCompletion::Cancelled { job_id } => *job_id,
            };
            if !self.owns(job_id, BuildKind::Scripts) {
                continue;
            }
            let cancelled = job_status(tick.session, job_id) == Some(EditorJobStatus::Cancelled);
            let mut enter_play = false;
            match completion {
                BuildScriptsCompletion::Cancelled { .. } => {
                    if !cancelled {
                        let mut session = tick.session.borrow_mut();
                        session.cancel_job(job_id);
                        session.set_script_reload_state(ScriptReloadState::Idle);
                    }
                }
                _ if cancelled => {}
                BuildScriptsCompletion::Success { outcome, .. } => {
                    let assembly = outcome.script_assembly_path.clone();
                    let warning = outcome.descriptor_warning.clone();
                    let result = apply_script_build_result_with_live_reload(
                        tick.window,
                        tick.session,
                        tick.play_presentation,
                        tick.floating_windows,
                        tick.thumbnails,
                        outcome,
                    );
                    if result.status == EditorCommandStatus::Failed {
                        tick.session.borrow_mut().fail_job(
                            job_id,
                            result.error_kind.unwrap_or(EditorCommandErrorKind::State),
                            result.message,
                        );
                    } else {
                        tick.session
                            .borrow_mut()
                            .complete_job(job_id, result.message);
                        enter_play = self.deferred_play == Some(job_id);
                        reload_managed_editor_declarations_after_build(
                            tick.window,
                            tick.session,
                            tick.managed_editor,
                            tick.floating_windows,
                            &assembly,
                        );
                        if let Some(warning) = warning {
                            tick.toasts.push(tick.window, ToastKind::Warn, warning);
                        }
                    }
                }
                BuildScriptsCompletion::Failure { error, .. } => {
                    let kind = tick
                        .session
                        .borrow_mut()
                        .apply_script_build_result(Err(*error))
                        .error_kind
                        .unwrap_or(EditorCommandErrorKind::ExternalTool);
                    tick.session
                        .borrow_mut()
                        .fail_job(job_id, kind, "Script build failed.");
                }
            }
            self.finish(job_id);
            set_is_building_surfaces(tick.window, tick.floating_windows, false);
            sync_hints(
                tick.window,
                tick.session,
                tick.floating_windows,
                tick.thumbnails,
                &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
            if enter_play {
                if let Err(error) = tick
                    .play_presentation
                    .enter(tick.window, tick.floating_windows)
                {
                    push_console_error(
                        tick.window,
                        tick.session,
                        tick.floating_windows,
                        error,
                        "play",
                    );
                }
            }
        }
    }

    fn drain_platform_messages(&mut self, tick: &BuildTick<'_>) {
        const MAX_BUILD_LINES_PER_TICK: usize = 512;
        let mut console_changed = false;
        let mut jobs_changed = false;
        let mut line_count = 0;
        while line_count < MAX_BUILD_LINES_PER_TICK {
            let message = match self.platform_rx.try_recv() {
                Ok(message) => message,
                Err(_) => break,
            };
            match message {
                PlatformBuildMessage::Line { job_id, line } => {
                    line_count += 1;
                    if self.owns(job_id, BuildKind::Platform)
                        && job_status(tick.session, job_id) == Some(EditorJobStatus::Running)
                    {
                        tick.session
                            .borrow_mut()
                            .push_console_entry(ConsoleEntry::info(line, "build"));
                        console_changed = true;
                    }
                }
                PlatformBuildMessage::Done { job_id, result } => {
                    if !self.owns(job_id, BuildKind::Platform) {
                        continue;
                    }
                    if job_status(tick.session, job_id) != Some(EditorJobStatus::Cancelled) {
                        let mut session = tick.session.borrow_mut();
                        match result {
                            Ok(summary) => {
                                session.push_console_entry(ConsoleEntry::info(
                                    format!("Build succeeded: {}.", summary.label),
                                    "build",
                                ));
                                session.complete_job(job_id, "Build complete.");
                            }
                            Err(project::PlatformBuildError::Cancelled) => {
                                session.cancel_job(job_id);
                            }
                            Err(error) => {
                                session.push_console_entry(ConsoleEntry::error(
                                    error.to_string(),
                                    "build",
                                ));
                                session.fail_job(
                                    job_id,
                                    EditorCommandErrorKind::ExternalTool,
                                    "Build failed.",
                                );
                            }
                        }
                        console_changed = true;
                    }
                    self.finish(job_id);
                    set_is_building_surfaces(tick.window, tick.floating_windows, false);
                    jobs_changed = true;
                }
            }
        }
        if console_changed || jobs_changed {
            let mut hints = Vec::new();
            if jobs_changed {
                hints.push(EditorRefreshHint::Jobs);
            }
            if console_changed {
                hints.push(EditorRefreshHint::Console);
            }
            sync_hints(
                tick.window,
                tick.session,
                tick.floating_windows,
                tick.thumbnails,
                &hints,
            );
        }
    }

    fn owns(&self, job_id: EditorJobId, kind: BuildKind) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.job_id == job_id && active.kind == kind)
    }

    fn request_cancel(&mut self, job_id: EditorJobId) -> Option<BuildKind> {
        self.active
            .as_ref()
            .filter(|active| active.job_id == job_id)
            .map(|active| {
                active.cancel.cancel();
                active.kind
            })
    }

    fn finish(&mut self, job_id: EditorJobId) {
        if self.deferred_play == Some(job_id) {
            self.deferred_play = None;
        }
        let Some(mut active) = self.active.take() else {
            return;
        };
        if active.job_id != job_id {
            self.active = Some(active);
            return;
        }
        if let Some(worker) = active.worker.take() {
            let _ = worker.join();
        }
    }
}

fn job_status(
    session: &Rc<RefCell<EditorSession>>,
    job_id: EditorJobId,
) -> Option<EditorJobStatus> {
    session
        .borrow()
        .jobs()
        .iter()
        .find(|job| job.id == job_id)
        .map(|job| job.status.clone())
}

fn sync_jobs(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache,
) {
    sync_hints(
        window,
        session,
        floating_windows,
        thumbnails,
        &[EditorRefreshHint::Jobs],
    );
}

fn sync_hints(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache,
    hints: &[EditorRefreshHint],
) {
    let snapshot = session.borrow().snapshot();
    sync_hints_surfaces(window, &snapshot, hints, floating_windows, thumbnails);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishing_only_releases_the_matching_build() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let (_platform_tx, platform_rx) = std::sync::mpsc::channel();
        let first = EditorJobId::from_u64(7);
        let other = EditorJobId::from_u64(8);
        let mut work = BuildWork {
            script_tx: tx,
            script_rx: std::sync::mpsc::channel().1,
            platform_tx: std::sync::mpsc::channel().0,
            platform_rx,
            active: Some(ActiveBuild {
                job_id: first,
                kind: BuildKind::Scripts,
                cancel: BuildCancelHandle::new(),
                worker: None,
            }),
            deferred_play: Some(first),
        };

        work.finish(other);
        assert!(work.owns(first, BuildKind::Scripts));
        assert_eq!(work.deferred_play, Some(first));

        work.finish(first);
        assert!(work.active.is_none());
        assert!(work.deferred_play.is_none());
    }

    #[test]
    fn cancellation_retains_the_lease_until_the_worker_settles() {
        let job_id = EditorJobId::from_u64(9);
        let mut work = BuildWork::new();
        work.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::Platform,
            cancel: BuildCancelHandle::new(),
            worker: None,
        });

        assert_eq!(work.request_cancel(job_id), Some(BuildKind::Platform));
        assert!(work.owns(job_id, BuildKind::Platform));

        work.finish(job_id);
        assert!(work.active.is_none());
    }

    #[test]
    fn shutdown_cancels_and_joins_the_active_worker() {
        let job_id = EditorJobId::from_u64(10);
        let mut work = BuildWork::new();
        let cancel = BuildCancelHandle::new();
        let worker_cancel = cancel.clone();
        let (settled_tx, settled_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            while !worker_cancel.is_cancelled() {
                std::thread::yield_now();
            }
            settled_tx.send(()).expect("report settled worker");
        });
        work.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::Platform,
            cancel,
            worker: Some(worker),
        });

        work.shutdown();

        settled_rx
            .try_recv()
            .expect("shutdown must wait for the cancelled worker");
        assert!(work.active.is_none());
    }
}
