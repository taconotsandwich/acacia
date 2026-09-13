use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandStatus, EditorJobId, EditorRefreshHint, EditorSession,
};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_host::builds::{BuildEvent, BuildService, ScriptBuildStart};
use slint::{ComponentHandle, SharedString};

use super::super::console::push_console_error;
use super::super::floating_windows::FloatingWindows;
use super::super::managed_declarations::reload_editor_declarations_after_build;
use super::super::play_actions::presentation::PlayPresentation;
use super::super::project_capabilities::build_target_for_project;
use super::super::script_build::apply_script_build_result_with_live_reload;
use super::super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};
use super::super::toast::{ToastKind, ToastQueue};
use crate::managed_editor::ManagedEditorDeclarations;
use crate::thumbnails::ThumbnailCache;
use crate::{BuildContract, MainWindow};

pub(super) struct BuildWork {
    service: BuildService,
    deferred_play: Option<EditorJobId>,
    follow_up_script_build: Option<EditorJobId>,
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
        Self {
            service: BuildService::new(),
            deferred_play: None,
            follow_up_script_build: None,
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
        let start = self.service.start_scripts(&mut session.borrow_mut());
        if start.worker_started {
            self.deferred_play = start.job_id.filter(|_| defer_play);
        }
        set_is_building_surfaces(window, floating_windows, self.service.is_building());
        sync_hints(
            window,
            session,
            floating_windows,
            thumbnails,
            &start.result.refresh_hints,
        );
        start
    }

    pub(super) fn start_native_plugin_build(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        defer_play: bool,
        follow_up_script_build: bool,
    ) -> ScriptBuildStart {
        let start = self.service.start_native_plugins(&mut session.borrow_mut());
        if start.worker_started {
            self.deferred_play = start.job_id.filter(|_| defer_play);
            self.follow_up_script_build = start.job_id.filter(|_| follow_up_script_build);
        }
        set_is_building_surfaces(window, floating_windows, self.service.is_building());
        sync_hints(
            window,
            session,
            floating_windows,
            thumbnails,
            &start.result.refresh_hints,
        );
        start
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
        let build = window.global::<BuildContract>();
        let target = match build_target_for_project(project_root, build.get_build_target_index()) {
            Ok(target) => target,
            Err(error) => {
                build.set_build_window_error(error.into());
                return;
            }
        };
        let profile = if build.get_build_release_mode() {
            "release"
        } else {
            "dev"
        };
        let start = self
            .service
            .start_platform(&mut session.borrow_mut(), target, profile, run);
        build.set_build_window_error(if start.result.is_success() {
            SharedString::new()
        } else {
            start.result.message.clone().into()
        });
        set_is_building_surfaces(window, floating_windows, self.service.is_building());
        sync_hints(
            window,
            session,
            floating_windows,
            thumbnails,
            &start.result.refresh_hints,
        );
    }

    pub(super) fn cancel_job(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
        job_id: EditorJobId,
    ) -> bool {
        if !self.service.cancel_job(&mut session.borrow_mut(), job_id) {
            return false;
        }
        self.take_follow_up(job_id);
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
        let update = self.service.poll(&mut tick.session.borrow_mut());
        for event in update.events {
            let (defer_play, chain_scripts) = self.take_follow_up(event.job_id());
            let succeeded = match event {
                BuildEvent::ScriptsBuilt { job_id, outcome } => {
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
                        false
                    } else {
                        tick.session
                            .borrow_mut()
                            .complete_job(job_id, result.message);
                        reload_editor_declarations_after_build(
                            tick.window,
                            tick.session,
                            tick.managed_editor,
                            tick.floating_windows,
                            Some(&assembly),
                        );
                        if let Some(warning) = warning {
                            tick.toasts.push(tick.window, ToastKind::Warn, warning);
                        }
                        true
                    }
                }
                BuildEvent::NativePluginsBuilt { .. } => {
                    reload_editor_declarations_after_build(
                        tick.window,
                        tick.session,
                        tick.managed_editor,
                        tick.floating_windows,
                        None,
                    );
                    let project_dir = tick.session.borrow().project_path().to_owned();
                    let hints = refresh_native_scripts(tick.session, Path::new(&project_dir));
                    sync_hints(
                        tick.window,
                        tick.session,
                        tick.floating_windows,
                        tick.thumbnails,
                        &hints,
                    );
                    true
                }
                BuildEvent::Finished { .. } => false,
            };
            if succeeded && chain_scripts {
                let start = self.start_script_build(
                    tick.window,
                    tick.session,
                    tick.floating_windows,
                    tick.thumbnails,
                    defer_play,
                );
                if !start.worker_started {
                    push_console_error(
                        tick.window,
                        tick.session,
                        tick.floating_windows,
                        format!(
                            "Plugins are built, but the follow-up script build did not start: {}",
                            start.result.message
                        ),
                        "build",
                    );
                }
            } else if succeeded && defer_play {
                if let Err(error) = tick
                    .play_presentation
                    .enter(tick.window, tick.floating_windows)
                {
                    push_console_error(
                        tick.window,
                        tick.session,
                        tick.floating_windows,
                        error.to_string(),
                        "play",
                    );
                }
            }
        }
        set_is_building_surfaces(
            tick.window,
            tick.floating_windows,
            self.service.is_building(),
        );
        sync_hints(
            tick.window,
            tick.session,
            tick.floating_windows,
            tick.thumbnails,
            &update.refresh_hints,
        );
    }

    fn take_follow_up(&mut self, job_id: EditorJobId) -> (bool, bool) {
        let play = self.deferred_play == Some(job_id);
        let scripts = self.follow_up_script_build == Some(job_id);
        if play {
            self.deferred_play = None;
        }
        if scripts {
            self.follow_up_script_build = None;
        }
        (play, scripts)
    }

    pub(super) fn shutdown(&mut self) {
        self.service.shutdown();
        self.deferred_play = None;
        self.follow_up_script_build = None;
    }
}

fn refresh_native_scripts(
    session: &Rc<RefCell<EditorSession>>,
    project_dir: &Path,
) -> Vec<EditorRefreshHint> {
    if let Err(error) = acacia_editor_manifest::refresh_native_script_manifest(project_dir) {
        session.borrow_mut().push_console_entry(ConsoleEntry::warn(
            format!("Rust script manifest refresh failed: {error}"),
            "scripting",
        ));
        return vec![EditorRefreshHint::Console];
    }
    session
        .borrow_mut()
        .reload_native_script_behaviors()
        .refresh_hints
}

fn sync_hints(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache,
    hints: &[EditorRefreshHint],
) {
    if !hints.is_empty() {
        sync_hints_surfaces(
            window,
            &session.borrow().snapshot(),
            hints,
            floating_windows,
            thumbnails,
        );
    }
}

#[cfg(test)]
#[path = "../../tests/app/background_work/builds/mod.rs"]
mod tests;
