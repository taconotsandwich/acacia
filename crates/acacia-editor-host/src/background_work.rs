use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::LogCollectorReceiver;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorRefreshHint, EditorSession,
};
use acacia_editor::state::ConsoleEntry;

use crate::builds::{
    BuildFollowUp, BuildService, BuildUpdate, PlayerBuild, PlayerBuildOrigin, ScriptBuildStart,
};
use crate::editor_events::EditorEvents;
use crate::import_watcher::{
    ImportWatcher, ImportedAssetActionTracker, ImportedAssetChanges, ScriptRefresh,
    build_import_watcher,
};
use crate::logs::LogService;
use crate::model_thumbnails::ModelThumbnails;
use crate::navigation_bakes::NavigationBakes;
use crate::project_window::ProjectWindowCoordinator;
use crate::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};
use crate::thumbnails::ThumbnailCache;
use crate::viewport_contract::ViewportRenderer;

const IMPORT_ACTION_SCAN_INTERVAL: Duration = Duration::from_millis(400);

struct BackgroundWorkState {
    logs: LogService,
    builds: BuildService,
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    lighting: crate::lighting_bakes::LightingBakes,
    navigation: NavigationBakes,
    import_watcher: Option<ImportWatcher>,
    script_refresh: ScriptRefresh,
    imported_asset_actions: ImportedAssetActionTracker,
    last_import_action_scan: Instant,
    model_thumbnails: ModelThumbnails,
    project_windows: Rc<ProjectWindowCoordinator>,
}

pub struct BackgroundWorkCoordinator {
    state: RefCell<Option<BackgroundWorkState>>,
}

#[derive(Default)]
pub struct BackgroundWorkUpdate {
    pub builds: BuildUpdate,
    pub refresh_hints: Vec<EditorRefreshHint>,
    pub is_building: bool,
    /// The assets the import changed or removed since the last tick, for
    /// the editor UI documents and the asset postprocessors.
    pub imported_assets: ImportedAssetChanges,
    auto_script_build_due: bool,
}

impl BackgroundWorkCoordinator {
    pub fn new(
        logs: LogCollectorReceiver,
        thumbnail_renderer: ViewportRenderer,
        session: &EditorSession,
        project_windows: Rc<ProjectWindowCoordinator>,
    ) -> Self {
        Self {
            state: RefCell::new(Some(BackgroundWorkState {
                logs: LogService::new(logs),
                builds: BuildService::new(),
                #[cfg(feature = "editor-package-acacia-rendering3d")]
                lighting: crate::lighting_bakes::LightingBakes::default(),
                navigation: NavigationBakes::default(),
                import_watcher: build_import_watcher(session),
                script_refresh: ScriptRefresh::new(session),
                imported_asset_actions: ImportedAssetActionTracker::new(session.assets()),
                last_import_action_scan: Instant::now(),
                model_thumbnails: ModelThumbnails::new(thumbnail_renderer),
                project_windows,
            })),
        }
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub fn start_lighting_bake(
        &self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        request: acacia_editor_protocol::routes::LightingBakeAction,
    ) -> Result<EditorJobId, String> {
        self.state
            .borrow_mut()
            .as_mut()
            .ok_or("Background work is shut down.")?
            .lighting
            .start(session, render, request)
    }

    pub fn is_building(&self) -> bool {
        self.state
            .borrow()
            .as_ref()
            .is_some_and(|state| state.builds.is_building())
    }

    pub(crate) fn request_navmesh_bake(
        &self,
        session: &mut EditorSession,
        bake: acacia_editor::host::NavBakeRequest,
    ) -> Option<EditorJobId> {
        let mut owner = self.state.borrow_mut();
        Some(owner.as_mut()?.navigation.request(session, bake))
    }

    #[cfg(test)]
    pub(crate) fn set_navmesh_baker(&self, baker: crate::navigation_bakes::NavmeshBaker) {
        self.state.borrow_mut().as_mut().unwrap().navigation = NavigationBakes::with_baker(baker);
    }

    /// Whether assets can be imported on a worker in this session.
    pub(crate) fn imports_in_background(&self) -> bool {
        self.state
            .borrow()
            .as_ref()
            .is_some_and(|state| state.import_watcher.is_some())
    }

    pub(crate) fn request_asset_import(
        &self,
        session: &mut EditorSession,
        source: String,
        force: bool,
    ) -> Option<EditorJobId> {
        let mut owner = self.state.borrow_mut();
        let watcher = owner.as_mut()?.import_watcher.as_mut()?;
        Some(watcher.request_import(session, source, force))
    }

    pub fn start_script_build(
        &self,
        session: &mut EditorSession,
        defer_play: bool,
    ) -> ScriptBuildStart {
        self.state
            .borrow_mut()
            .as_mut()
            .map_or_else(shut_down, |state| {
                let native_changed = if state.builds.is_building() {
                    false
                } else {
                    state.script_refresh.take_build_inputs(session)
                };
                state
                    .builds
                    .start_scripts(session, defer_play, native_changed)
            })
    }

    pub(crate) fn reuse_play_build(
        &self,
        session: &EditorSession,
        pending: crate::play_builds::PendingPlayBuilds,
    ) -> Option<ScriptBuildStart> {
        self.state
            .borrow_mut()
            .as_mut()?
            .builds
            .reuse_for_play(session, pending)
    }

    pub fn start_native_plugin_build(
        &self,
        session: &mut EditorSession,
        follow_up: BuildFollowUp,
    ) -> ScriptBuildStart {
        self.state
            .borrow_mut()
            .as_mut()
            .map_or_else(shut_down, |state| {
                state.builds.start_native_plugins(session, follow_up)
            })
    }

    /// Start a player build of the project's selected target. Its build
    /// preprocessors run first, and the first one that throws fails the
    /// build before it starts. They run editor code, so no session borrow
    /// may be held.
    pub fn start_player_build(
        &self,
        session: &RefCell<EditorSession>,
        events: &EditorEvents,
        run: bool,
    ) -> ScriptBuildStart {
        self.start_player_build_for(session, events, None, run)
    }

    pub(crate) fn start_player_build_for(
        &self,
        session: &RefCell<EditorSession>,
        events: &EditorEvents,
        requested: Option<PlayerBuild>,
        run: bool,
    ) -> ScriptBuildStart {
        let build = self.player_build(&session.borrow(), requested);
        let mut start = match build {
            Err(refused) => refused,
            Ok(build) => match events.preprocess_build(&build) {
                Err(error) => {
                    session
                        .borrow_mut()
                        .push_console_entry(ConsoleEntry::error(error.clone(), "build"));
                    ScriptBuildStart {
                        result: EditorCommandResult::failed(
                            error,
                            "build",
                            EditorCommandErrorKind::Validation,
                            vec![EditorRefreshHint::Console],
                        ),
                        job_id: None,
                        worker_started: false,
                    }
                }
                Ok(()) => {
                    events.build_started(build.clone());
                    self.state
                        .borrow_mut()
                        .as_mut()
                        .map_or_else(shut_down, |state| {
                            state.builds.start_platform(
                                &mut session.borrow_mut(),
                                build,
                                run,
                                state.import_watcher.as_mut(),
                            )
                        })
                }
            },
        };
        let mut session = session.borrow_mut();
        session.presentation_mut().build.error = if start.result.is_success() {
            String::new()
        } else {
            start.result.message.clone()
        };
        start.result.extend_refresh([EditorRefreshHint::Project]);
        start
    }

    /// The build the Build window selects, if one can start now.
    fn player_build(
        &self,
        session: &EditorSession,
        requested: Option<PlayerBuild>,
    ) -> Result<PlayerBuild, ScriptBuildStart> {
        let state = self.state.borrow();
        let state = state.as_ref().ok_or_else(shut_down)?;
        let origin = requested
            .as_ref()
            .map_or(PlayerBuildOrigin::Pipeline, |build| build.origin);
        if let Some(refused) = state.builds.refuse_platform(session, origin) {
            return Err(refused);
        }
        if let Some(build) = requested {
            if build.origin == PlayerBuildOrigin::Direct {
                return Ok(build);
            }
            let targets = acacia_editor::project_capabilities::enabled_build_targets_for_project(
                Path::new(session.project_path()),
            )
            .map_err(build_validation)?;
            if !targets
                .iter()
                .any(|target| target.token == build.target.token)
            {
                return Err(build_validation(format!(
                    "Build target '{}' is not enabled for this project.",
                    build.target.token
                )));
            }
            return Ok(build);
        }
        let build = &session.presentation().build;
        let target = build
            .target_for_project(Path::new(session.project_path()))
            .map_err(|error| ScriptBuildStart {
                result: EditorCommandResult::failed(
                    error,
                    "build",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Project],
                ),
                job_id: None,
                worker_started: false,
            })?;
        let profile = if build.release { "release" } else { "dev" };
        Ok(PlayerBuild::new(target, profile))
    }

    pub(crate) fn wait_player_build(
        &self,
        session: &RefCell<EditorSession>,
        job_id: EditorJobId,
    ) -> Result<crate::builds::PlayerBuildReport, String> {
        let mut owner = self.state.borrow_mut();
        let state = owner.as_mut().ok_or("The build service has shut down")?;
        state
            .builds
            .wait_platform(session, job_id, state.import_watcher.as_mut())
    }

    #[cfg(test)]
    pub(crate) fn set_platform_builder(
        &self,
        builder: std::sync::Arc<dyn crate::builds::PlatformBuilder>,
    ) {
        self.state
            .borrow_mut()
            .as_mut()
            .unwrap()
            .builds
            .set_platform_builder(builder);
    }

    pub fn cancel_job(
        &self,
        session: &mut EditorSession,
        job_id: EditorJobId,
    ) -> Vec<EditorRefreshHint> {
        let mut owner = self.state.borrow_mut();
        let Some(state) = owner.as_mut() else {
            return Vec::new();
        };
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        if state.lighting.cancel(session, job_id, None) {
            return vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console];
        }
        if state.builds.cancel_job(session, job_id) {
            return vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console];
        }
        if state.navigation.cancel(session, job_id) {
            return vec![EditorRefreshHint::Jobs];
        }
        if state
            .import_watcher
            .as_mut()
            .is_some_and(|watcher| watcher.cancel_requested_import(session, job_id))
        {
            return vec![EditorRefreshHint::Jobs];
        }
        let (message, source) = if state
            .import_watcher
            .as_mut()
            .is_some_and(|watcher| watcher.request_cancel(job_id))
        {
            (
                "Import cancellation requested; waiting for the import service's terminal result."
                    .to_string(),
                "assets",
            )
        } else {
            (
                format!(
                    "Job {} has no cancellable background worker.",
                    job_id.as_u64()
                ),
                "jobs",
            )
        };
        session.push_console_entry(ConsoleEntry::info(message, source));
        vec![EditorRefreshHint::Console]
    }

    pub fn tick<I: Clone>(
        &self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        thumbnails: &ThumbnailCache<I>,
        now: Instant,
    ) -> BackgroundWorkUpdate {
        let mut owner = self.state.borrow_mut();
        let Some(state) = owner.as_mut() else {
            return BackgroundWorkUpdate::default();
        };
        let mut update = BackgroundWorkUpdate::default();
        if state.logs.drain_into(session, 256) > 0 {
            update.refresh_hints.push(EditorRefreshHint::Console);
        }
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        extend_hints(
            &mut update.refresh_hints,
            &state.lighting.tick(session, render),
        );
        if state.navigation.tick(session) {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Jobs]);
        }
        update.builds = state.builds.poll(session);
        update.is_building = state.builds.is_building();
        state.script_refresh.observe(session, now);
        update.auto_script_build_due = state.script_refresh.ready(now);
        let imports = state
            .import_watcher
            .as_mut()
            .map(|watcher| watcher.tick(session))
            .unwrap_or_default();
        extend_hints(&mut update.refresh_hints, &imports.refresh_hints);
        // The package editors a project runs follow the packages it enables,
        // so the extensions load again for the new set.
        if imports.packages_changed {
            update
                .builds
                .extension_reload
                .get_or_insert(crate::builds::EditorExtensionReload { assembly: None });
        }
        let mut asset_changes = imports.changes;
        let scan_due = now.saturating_duration_since(state.last_import_action_scan)
            >= IMPORT_ACTION_SCAN_INTERVAL;
        if !asset_changes.is_empty() || scan_due {
            asset_changes.extend(state.imported_asset_actions.update(session.assets()));
            state.last_import_action_scan = now;
        }
        // Another window rewriting the recents reports itself nowhere, so
        // their file is checked as often as the assets: a metadata read, and
        // a read of the file only once that moved.
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        if scan_due {
            let profile = match session.presentation().lighting_profile.as_deref() {
                None => Ok(acacia_light3d::LightingBakeProfile::default()),
                Some(path) => {
                    std::fs::read_to_string(std::path::Path::new(session.project_path()).join(path))
                        .map_err(|error| error.to_string())
                        .and_then(|source| acacia_lightbake::parse_lighting_bake_profile(&source))
                }
            };
            let status = match profile {
                Ok(profile) => {
                    render
                        .update_lighting_guides(profile, session.presentation().show_texel_density);
                    render.lighting_status(&profile, &session.inspector_target_id())
                }
                Err(error) => {
                    render.update_lighting_guides(
                        acacia_light3d::LightingBakeProfile::default(),
                        false,
                    );
                    format!("Bake profile: {error}")
                }
            };
            if session.presentation().lighting_status != status {
                session.presentation_mut().lighting_status = status;
                extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Inspector]);
            }
        }
        if scan_due && session.reread_recent_projects() {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Project]);
        }
        // Another editor rewriting the player settings is checked the same way.
        if scan_due && session.reread_player_settings() {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Project]);
        }
        if !asset_changes.is_empty() {
            let changed = asset_changes.changed_ids();
            let removed = asset_changes.removed_ids();
            let visible = render.refresh_imported_assets(&changed, &removed);
            let thumbnail = state
                .model_thumbnails
                .refresh_imported_assets(&changed, &removed);
            if let Err(error) = visible.and(thumbnail) {
                session.push_console_entry(ConsoleEntry::error(error, "assets"));
                extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Console]);
            }
            // A running game holds the imports it entered with until it is
            // told the editor published others.
            if let Err(error) = session.refresh_play_imports() {
                session.push_console_entry(ConsoleEntry::error(error, "play"));
                extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Console]);
            }
            thumbnails.clear_renders();
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Assets]);
            render.reset_asset_preview_and_request_all(VIEWPORT_SETTLE_FRAME_REQUESTS);
            if let Err(error) = render.reflect_authoring(session) {
                session.push_console_entry(ConsoleEntry::error(error, "editor"));
                extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Console]);
            }
        }
        let thumbnail_update = state.model_thumbnails.poll(session);
        if let Some(live) = thumbnail_update.live_keys {
            thumbnails.retain_renders(&live);
        }
        if let Some(frame) = thumbnail_update.completed
            && let Some(image) = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
        {
            thumbnails.insert_render(&frame.asset_id, &frame.import_action_sha256, image);
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Assets]);
        }
        state.project_windows.reap_finished();
        update.imported_assets = asset_changes;
        update
    }

    pub fn shutdown(&self) -> Vec<crate::builds::PlayerBuildReport> {
        let Some(mut state) = self.state.borrow_mut().take() else {
            return Vec::new();
        };
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        state.lighting.shutdown();
        state.builds.shutdown();
        if let Some(watcher) = state.import_watcher.as_mut() {
            watcher.shutdown();
        }
        state.project_windows.reap_finished();
        state.builds.take_player_builds()
    }

    /// Finish callback-capable script outcomes after the background tick has
    /// released its borrows, and before editor extensions are reloaded.
    pub fn complete_script_builds(
        &self,
        update: &mut BackgroundWorkUpdate,
        session: &RefCell<EditorSession>,
        play: &crate::play_presentation::PlayPresentation,
    ) {
        update
            .builds
            .complete_script_builds(session, || play.exit());
        let mut owner = self.state.borrow_mut();
        if let Some(state) = owner.as_mut() {
            if std::mem::take(&mut update.builds.native_scripts_failed) {
                state.script_refresh.native_build_failed();
            }
            state
                .builds
                .continue_pending_builds(&mut session.borrow_mut(), &mut update.builds);
            update.is_building = state.builds.is_building();
        } else {
            update.is_building = false;
        }
        let start_auto = update.auto_script_build_due && !update.is_building && owner.is_some();
        drop(owner);
        if start_auto && session.borrow().script_auto_refresh_enabled() {
            let defer_play = update.builds.enter_play;
            let start = self.start_script_build(&mut session.borrow_mut(), defer_play);
            extend_hints(&mut update.refresh_hints, &start.result.refresh_hints);
            if start.worker_started {
                update.builds.enter_play = false;
            }
            update.is_building = self.is_building();
        }
    }
}

fn shut_down() -> ScriptBuildStart {
    ScriptBuildStart {
        result: EditorCommandResult::failed(
            "Background work is shut down.",
            "build",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Jobs],
        ),
        job_id: None,
        worker_started: false,
    }
}

fn extend_hints(target: &mut Vec<EditorRefreshHint>, hints: &[EditorRefreshHint]) {
    for hint in hints {
        if !target.contains(hint) {
            target.push(hint.clone());
        }
    }
}

#[cfg(test)]
#[path = "tests/background_work.rs"]
mod tests;

fn build_validation(message: String) -> ScriptBuildStart {
    ScriptBuildStart {
        result: EditorCommandResult::failed(
            message,
            "build",
            EditorCommandErrorKind::Validation,
            vec![EditorRefreshHint::Project],
        ),
        job_id: None,
        worker_started: false,
    }
}
