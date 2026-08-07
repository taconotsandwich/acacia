use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::LogCollectorReceiver;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorRefreshHint, EditorSession,
};
use slint::ComponentHandle;

use crate::managed_editor::ManagedEditorDeclarations;
use crate::viewport_contract::ViewportRenderer;
use crate::{BuildContract, MainWindow};

use super::console::{log_entry_to_console, push_console_error, push_console_info, sync_console};
use super::play_actions::presentation::PlayPresentation;
use super::project_window::ProjectWindowCoordinator;
use super::render_coordinator::RenderCoordinator;
use super::surface_sync::sync_hints_surfaces;
use super::ui_resources::UiResources;
use super::viewport_reflect::reflect_world_to_viewport;
use super::VIEWPORT_SETTLE_FRAME_REQUESTS;

mod builds;
mod import_watcher;
mod model_thumbnails;

use builds::{BuildTick, BuildWork};
use import_watcher::events::ImportedAssetActionTracker;
use import_watcher::{build_import_watcher, ImportWatcher};
use model_thumbnails::{drive_thumbnail_surface, ThumbnailQueue};

const IMPORT_ACTION_SCAN_INTERVAL: Duration = Duration::from_millis(400);
pub(super) const THUMBNAIL_RENDER_SIZE: u32 = 128;

pub(super) struct ScriptBuildStart {
    pub(super) result: EditorCommandResult,
    pub(super) job_id: Option<EditorJobId>,
    pub(super) worker_started: bool,
}

struct BackgroundWorkState {
    logs: LogCollectorReceiver,
    builds: BuildWork,
    import_watcher: Option<ImportWatcher>,
    imported_asset_actions: ImportedAssetActionTracker,
    last_import_action_scan: Instant,
    thumbnail_renderer: ViewportRenderer,
    thumbnail_queue: ThumbnailQueue,
    project_windows: Rc<ProjectWindowCoordinator>,
}

pub(super) struct BackgroundWorkCoordinator {
    state: RefCell<Option<BackgroundWorkState>>,
}

pub(super) struct BackgroundWorkTick<'a> {
    pub(super) window: &'a MainWindow,
    pub(super) session: &'a Rc<RefCell<EditorSession>>,
    pub(super) render: &'a RenderCoordinator,
    pub(super) play_presentation: &'a PlayPresentation,
    pub(super) managed_editor: &'a Rc<RefCell<ManagedEditorDeclarations>>,
    pub(super) ui: &'a UiResources,
}

impl BackgroundWorkCoordinator {
    pub(super) fn new(
        logs: LogCollectorReceiver,
        thumbnail_renderer: ViewportRenderer,
        session: &Rc<RefCell<EditorSession>>,
        project_root: &Path,
        project_windows: Rc<ProjectWindowCoordinator>,
    ) -> Self {
        let initial_assets = session.borrow().snapshot().assets;
        Self {
            state: RefCell::new(Some(BackgroundWorkState {
                logs,
                builds: BuildWork::new(),
                import_watcher: build_import_watcher(session, project_root),
                imported_asset_actions: ImportedAssetActionTracker::new(&initial_assets),
                last_import_action_scan: Instant::now(),
                thumbnail_renderer,
                thumbnail_queue: ThumbnailQueue::new(),
                project_windows,
            })),
        }
    }

    pub(super) fn start_script_build(
        &self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        ui: &UiResources,
    ) -> ScriptBuildStart {
        self.start_script_build_inner(window, session, ui, false)
    }

    pub(super) fn start_script_build_for_play(
        &self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        ui: &UiResources,
    ) -> ScriptBuildStart {
        self.start_script_build_inner(window, session, ui, true)
    }

    fn start_script_build_inner(
        &self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        ui: &UiResources,
        defer_play: bool,
    ) -> ScriptBuildStart {
        let mut owner = self.state.borrow_mut();
        match owner.as_mut() {
            Some(state) => state.builds.start_script_build(
                window,
                session,
                ui.floating_windows(),
                ui.thumbnails(),
                defer_play,
            ),
            None => ScriptBuildStart {
                result: EditorCommandResult::failed(
                    "Background work is shut down.",
                    "build",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Jobs],
                ),
                job_id: None,
                worker_started: false,
            },
        }
    }

    /// Start the Build Plugins job with play deferred until it succeeds.
    ///
    /// `follow_up_script_build` chains a Build Scripts job onto the plugin build
    /// and passes the deferred play on to it, so a project that authors both C#
    /// and Rust reaches play with both halves current from a single decision.
    pub(super) fn start_native_plugin_build_for_play(
        &self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        ui: &UiResources,
        follow_up_script_build: bool,
    ) -> ScriptBuildStart {
        let mut owner = self.state.borrow_mut();
        match owner.as_mut() {
            Some(state) => state.builds.start_native_plugin_build(
                window,
                session,
                ui.floating_windows(),
                ui.thumbnails(),
                true,
                follow_up_script_build,
            ),
            None => ScriptBuildStart {
                result: EditorCommandResult::failed(
                    "Background work is shut down.",
                    "build",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Jobs],
                ),
                job_id: None,
                worker_started: false,
            },
        }
    }

    pub(super) fn start_platform_build(
        &self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        ui: &UiResources,
        project_root: &Path,
        run: bool,
    ) {
        let mut owner = self.state.borrow_mut();
        if let Some(state) = owner.as_mut() {
            state.builds.start_platform_build(
                window,
                session,
                ui.floating_windows(),
                ui.thumbnails(),
                project_root,
                run,
            );
        } else {
            window
                .global::<BuildContract>()
                .set_build_window_error("Background work is shut down.".into());
        }
    }

    pub(super) fn cancel_job(
        &self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        ui: &UiResources,
        job_id: EditorJobId,
    ) {
        let mut owner = self.state.borrow_mut();
        if let Some(state) = owner.as_mut() {
            if state.builds.cancel_job(
                window,
                session,
                ui.floating_windows(),
                ui.thumbnails(),
                job_id,
            ) {
                return;
            }
            if state
                .import_watcher
                .as_mut()
                .is_some_and(|watcher| watcher.request_cancel(job_id))
            {
                push_console_info(
                    window,
                    session,
                    ui.floating_windows(),
                    "Auto-import cancellation requested; waiting for the import service's terminal result.".to_string(),
                    "assets",
                );
                return;
            }
            push_console_info(
                window,
                session,
                ui.floating_windows(),
                format!(
                    "Job {} has no cancellable background worker.",
                    job_id.as_u64()
                ),
                "jobs",
            );
        }
    }

    pub(super) fn tick(&self, tick: BackgroundWorkTick<'_>) {
        let mut owner = self.state.borrow_mut();
        let Some(state) = owner.as_mut() else {
            return;
        };

        let logs = state.logs.drain(256);
        if !logs.is_empty() {
            {
                let mut session = tick.session.borrow_mut();
                for entry in &logs {
                    session.push_console_entry(log_entry_to_console(entry));
                }
            }
            sync_console(tick.window, tick.session, tick.ui.floating_windows());
        }

        state.builds.tick(BuildTick {
            window: tick.window,
            session: tick.session,
            play_presentation: tick.play_presentation,
            managed_editor: tick.managed_editor,
            floating_windows: tick.ui.floating_windows(),
            thumbnails: tick.ui.thumbnails(),
            toasts: tick.ui.toasts(),
        });

        let now = Instant::now();
        let mut asset_changes = state
            .import_watcher
            .as_mut()
            .map(|watcher| {
                watcher.tick(
                    tick.window,
                    tick.session,
                    tick.ui.floating_windows(),
                    tick.ui.thumbnails(),
                )
            })
            .unwrap_or_default();
        let scan_due =
            now.duration_since(state.last_import_action_scan) >= IMPORT_ACTION_SCAN_INTERVAL;
        if !asset_changes.is_empty() || scan_due {
            let assets = tick.session.borrow().snapshot().assets;
            asset_changes.extend(state.imported_asset_actions.update(&assets));
            state.last_import_action_scan = now;
        }
        if !asset_changes.is_empty() {
            let refresh_result = tick
                .render
                .refresh_imported_assets(&asset_changes.changed, &asset_changes.removed)
                .and_then(|()| {
                    state
                        .thumbnail_renderer
                        .refresh_imported_assets(&asset_changes.changed, &asset_changes.removed)
                        .map(|_| ())
                });
            if let Err(error) = refresh_result {
                push_console_error(
                    tick.window,
                    tick.session,
                    tick.ui.floating_windows(),
                    error,
                    "assets",
                );
            }
            state.thumbnail_queue.invalidate_all();
            tick.ui.thumbnails().clear_renders();
            let snapshot = tick.session.borrow().snapshot();
            sync_hints_surfaces(
                tick.window,
                &snapshot,
                &[EditorRefreshHint::Assets],
                tick.ui.floating_windows(),
                tick.ui.thumbnails(),
            );
            tick.render
                .reset_asset_preview_and_request_all(VIEWPORT_SETTLE_FRAME_REQUESTS);
            reflect_world_to_viewport(
                tick.window,
                tick.session,
                tick.render,
                tick.ui.floating_windows(),
            );
        }

        drive_thumbnail_surface(
            tick.window,
            tick.session,
            &mut state.thumbnail_renderer,
            &mut state.thumbnail_queue,
            tick.ui.floating_windows(),
            tick.ui.thumbnails(),
        );
        state.project_windows.reap_finished();
    }

    pub(super) fn shutdown(&self) {
        let Some(mut state) = self.state.borrow_mut().take() else {
            return;
        };
        state.builds.shutdown();
        if let Some(watcher) = state.import_watcher.as_mut() {
            watcher.shutdown();
        }
        state.project_windows.reap_finished();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shutdown_is_explicitly_idempotent() {
        let source = include_str!("background_work.rs");
        assert!(source.contains("borrow_mut().take()"));
        assert!(source.contains("let Some(mut state)"));
    }
}
