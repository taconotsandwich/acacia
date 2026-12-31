use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use acacia_console::LogCollectorReceiver;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorRefreshHint, EditorSession,
};
use acacia_editor::state::ConsoleEntry;

use crate::builds::{
    BuildFollowUp, BuildRoles, BuildService, BuildUpdate, PlayerBuild, PlayerBuildOrigin, ScriptBuildStart,
};
use crate::editor_events::EditorEvents;
use crate::import_watcher::{
    ImportWatcher, ImportedAssetActionTracker, ImportedAssetChanges, ScriptRefresh, build_import_watcher,
};
use crate::lighting_bakes::LightingBakeJobs;
use crate::logs::LogService;
use crate::model_thumbnails::ModelThumbnails;
use crate::navigation_bakes::NavigationBakes;
use crate::project_files::{DirtyProjectFiles, ProjectFilesWatcher};
use crate::project_window::ProjectWindowCoordinator;
use crate::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};
use crate::thumbnails::ThumbnailCache;
use crate::world_view::WorldView;

/// The earlier of two times work is due at, where `None` is never.
pub(crate) fn sooner(first: Option<Instant>, second: Option<Instant>) -> Option<Instant> {
    match (first, second) {
        (Some(first), Some(second)) => Some(first.min(second)),
        (first, second) => first.or(second),
    }
}

#[derive(PartialEq, Eq)]
struct LightingScanInputs {
    project_path: String,
    lighting_profile: Option<String>,
    show_texel_density: bool,
    inspector_target_id: String,
    world_revision: u64,
    assets_revision: u64,
}

impl LightingScanInputs {
    fn of(session: &EditorSession) -> Self {
        Self {
            project_path: session.project_path().to_owned(),
            lighting_profile: session.presentation().lighting_profile.clone(),
            show_texel_density: session.presentation().show_texel_density,
            inspector_target_id: session.inspector_target_id(),
            world_revision: session.world_revision(),
            assets_revision: session.assets_revision(),
        }
    }
}

struct BackgroundWorkState {
    logs: LogService,
    builds: BuildService,
    lighting: Option<Box<dyn LightingBakeJobs>>,
    navigation: NavigationBakes,
    import_watcher: Option<ImportWatcher>,
    project_files: ProjectFilesWatcher,
    pending_dirty_files: DirtyProjectFiles,
    script_refresh: ScriptRefresh,
    imported_asset_actions: ImportedAssetActionTracker,
    /// The revision of the asset list `imported_asset_actions` last compared.
    tracked_assets_revision: u64,
    tracked_project_path: String,
    lighting_inputs: Option<LightingScanInputs>,
    model_thumbnails: ModelThumbnails,
    project_windows: Rc<ProjectWindowCoordinator>,
}

impl BackgroundWorkState {
    /// When this work next needs a tick that nothing wakes the session for:
    /// at once while a worker is under way or a job waits for a tick to move
    /// it, else at any pending debounce deadline. Logs, file watches and
    /// async launcher completions wake the session themselves, and `None`
    /// means the coordinator is at rest.
    fn due(&self, now: Instant) -> Option<Instant> {
        let waiting = self.builds.has_work() || self.navigation.has_work();
        if waiting {
            return Some(now);
        }
        let imports = self.import_watcher.as_ref().and_then(|watcher| watcher.due(now));
        let files = sooner(self.project_files.due(now), self.script_refresh.due(now));
        sooner(sooner(imports, files), self.model_thumbnails.due(now))
    }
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
        thumbnail_renderer: Option<Box<dyn WorldView>>,
        session: &EditorSession,
        project_windows: Rc<ProjectWindowCoordinator>,
    ) -> Self {
        Self {
            state: RefCell::new(Some(BackgroundWorkState {
                logs: LogService::new(logs),
                builds: BuildService::new(),
                lighting: crate::lighting_bakes::create(),
                navigation: NavigationBakes::default(),
                import_watcher: build_import_watcher(session),
                project_files: ProjectFilesWatcher::new(session),
                pending_dirty_files: DirtyProjectFiles::initial(),
                script_refresh: ScriptRefresh::new(session),
                imported_asset_actions: ImportedAssetActionTracker::new(session.assets()),
                tracked_assets_revision: session.assets_revision(),
                tracked_project_path: session.project_path().to_owned(),
                lighting_inputs: None,
                model_thumbnails: ModelThumbnails::new(thumbnail_renderer),
                project_windows,
            })),
        }
    }

    /// Hand a newly opened thumbnail renderer to the background thumbnail
    /// worker, replacing any GPU-less placeholder.
    pub(crate) fn replace_thumbnail_renderer(&self, renderer: Box<dyn WorldView>) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.model_thumbnails.replace_renderer(renderer);
        }
    }

    /// Finish a 3D model thumbnail synchronously on the thumbnail renderer.
    pub(crate) fn render_model_thumbnail_now(
        &self,
        session: &EditorSession,
        asset_id: &str,
    ) -> Result<Option<crate::model_thumbnails::RenderedThumbnail>, crate::world_view::WorldViewError> {
        let mut owner = self.state.borrow_mut();
        let Some(state) = owner.as_mut() else {
            return Ok(None);
        };
        state.model_thumbnails.render_now(session, asset_id)
    }

    /// Have the thumbnail worker draw the models of `keys` again.
    pub(crate) fn draw_models_again(&self, keys: &std::collections::HashSet<crate::model_assets::ThumbnailKey>) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.model_thumbnails.draw_again(keys);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_model_thumbnail_world(&self, world: crate::model_thumbnails::ThumbnailWorld) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.model_thumbnails.set_world(world);
        }
    }

    pub fn start_lighting_bake(
        &self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        request: acacia_editor_protocol::routes::LightingBakeAction,
    ) -> Result<EditorJobId, crate::lighting_bakes::LightingBakeError> {
        self.state
            .borrow_mut()
            .as_mut()
            .ok_or(crate::lighting_bakes::LightingBakeError::BackgroundShutDown)?
            .lighting
            .as_mut()
            .ok_or(crate::lighting_bakes::LightingBakeError::PackageDisabled)?
            .start(session, render, request)
    }

    pub fn is_building(&self) -> bool {
        self.state
            .borrow()
            .as_ref()
            .is_some_and(|state| state.builds.is_building())
    }

    pub(crate) fn request_nav_mesh_bake(
        &self,
        session: &mut EditorSession,
        bake: acacia_editor::host::NavBakeRequest,
    ) -> Option<EditorJobId> {
        let mut owner = self.state.borrow_mut();
        Some(owner.as_mut()?.navigation.request(session, bake))
    }

    #[cfg(test)]
    pub(crate) fn set_nav_mesh_baker(&self, baker: crate::navigation_bakes::NavMeshBaker) {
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
        sources: Vec<String>,
        force: bool,
    ) -> Option<EditorJobId> {
        let mut owner = self.state.borrow_mut();
        let watcher = owner.as_mut()?.import_watcher.as_mut()?;
        Some(watcher.request_import(session, sources, force))
    }

    /// Ask the import watcher to import again from source the published
    /// output `failed` names. `None` when this session imports nothing in
    /// the background or the object was asked for before.
    pub(crate) fn request_failed_load_retry(
        &self,
        session: &mut EditorSession,
        failed: acacia_asset::FailedLoad,
    ) -> Option<EditorJobId> {
        let mut owner = self.state.borrow_mut();
        let watcher = owner.as_mut()?.import_watcher.as_mut()?;
        watcher.request_failed_load_retry(session, failed)
    }

    /// Build the C# scripts of `roles` in one job, the client's first. Only a
    /// client's build takes over the edits the editor watched, so a server's
    /// leaves the automatic build they are due.
    pub fn start_script_build(
        &self,
        session: &mut EditorSession,
        roles: BuildRoles,
        defer_play: bool,
    ) -> ScriptBuildStart {
        self.state.borrow_mut().as_mut().map_or_else(shut_down, |state| {
            let native_changed =
                roles.client && !state.builds.is_building() && state.script_refresh.take_build_inputs(session);
            state.builds.start_scripts(session, roles, defer_play, native_changed)
        })
    }

    pub(crate) fn reuse_play_build(
        &self,
        session: &EditorSession,
        pending: crate::play_builds::PendingPlayBuilds,
        decided: bool,
    ) -> Option<ScriptBuildStart> {
        self.state
            .borrow_mut()
            .as_mut()?
            .builds
            .reuse_for_play(session, pending, decided)
    }

    pub fn start_native_plugin_build(
        &self,
        session: &mut EditorSession,
        roles: BuildRoles,
        follow_up: BuildFollowUp,
    ) -> ScriptBuildStart {
        self.state.borrow_mut().as_mut().map_or_else(shut_down, |state| {
            state.builds.start_native_plugins(session, roles, follow_up)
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
                    let message = error.to_string();
                    session
                        .borrow_mut()
                        .push_console_entry(ConsoleEntry::error(message.clone(), "build"));
                    ScriptBuildStart {
                        result: EditorCommandResult::failed(
                            message,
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
                    self.state.borrow_mut().as_mut().map_or_else(shut_down, |state| {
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
            let targets = acacia_editor::project_capabilities::enabled_build_targets_for_project(Path::new(
                session.project_path(),
            ))
            .map_err(|error| build_validation(error.to_string()))?;
            if !targets.iter().any(|target| target.token == build.target.token) {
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
                    error.to_string(),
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
        state.builds.wait_player(session, job_id, state.import_watcher.as_mut())
    }

    /// Start `spec`, a Project route whose work no editor links, in a process
    /// of its own under the build lease.
    pub(crate) fn start_route(
        &self,
        session: &mut EditorSession,
        spec: &'static acacia_editor_protocol::routes::RouteSpec,
        arguments: serde_json::Value,
    ) -> ScriptBuildStart {
        self.state.borrow_mut().as_mut().map_or_else(shut_down, |state| {
            state
                .builds
                .start_route(session, spec, arguments, state.import_watcher.as_mut())
        })
    }

    /// Hold the session thread until the route `job_id` runs is over.
    pub(crate) fn wait_route(&self, session: &RefCell<EditorSession>, job_id: EditorJobId) -> Result<(), String> {
        let mut owner = self.state.borrow_mut();
        let state = owner.as_mut().ok_or("The build service has shut down")?;
        state.builds.wait_route(session, job_id, state.import_watcher.as_mut())
    }

    /// Name `run` to the worker process that does `job_id`, if one does.
    pub(crate) fn hand_over_run(&self, job_id: EditorJobId, run: &str) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.builds.hand_over_run(job_id, run);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_route_runner(&self, runner: std::sync::Arc<dyn crate::builds::RouteRunner>) {
        self.state
            .borrow_mut()
            .as_mut()
            .unwrap()
            .builds
            .set_route_runner(runner);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_script_builder(&self, builder: std::sync::Arc<dyn crate::builds::ScriptBuilder>) {
        self.state
            .borrow_mut()
            .as_mut()
            .unwrap()
            .builds
            .set_script_builder(builder);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn join_script_worker(&self) {
        self.state.borrow_mut().as_mut().unwrap().builds.join_script_worker();
    }

    pub fn cancel_job(&self, session: &mut EditorSession, job_id: EditorJobId) -> Vec<EditorRefreshHint> {
        let mut owner = self.state.borrow_mut();
        let Some(state) = owner.as_mut() else {
            return Vec::new();
        };
        if state
            .lighting
            .as_mut()
            .is_some_and(|lighting| lighting.cancel(session, job_id))
        {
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
                "Import cancellation requested; waiting for the import service's terminal result.".to_string(),
                "assets",
            )
        } else {
            (
                format!("Job {} has no cancellable background worker.", job_id.value()),
                "jobs",
            )
        };
        session.push_console_entry(ConsoleEntry::info(message, source));
        vec![EditorRefreshHint::Console]
    }

    #[cfg(test)]
    pub(crate) fn set_project_file_watcher(
        &self,
        session: &EditorSession,
        watcher: Option<Box<dyn crate::project_files::FileWatcher>>,
    ) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.script_refresh = ScriptRefresh::new(session);
            state.project_files.set_watcher(watcher, session);
        }
    }

    #[cfg(test)]
    pub(crate) fn note_paths_for_test(&self, session: &EditorSession, paths: &[std::path::PathBuf]) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            let classified = state
                .project_files
                .classify_for_test(session, &state.script_refresh, paths);
            state.pending_dirty_files.merge(classified);
            if state.pending_dirty_files.manifest
                && let Some(watcher) = state.import_watcher.as_mut()
            {
                watcher.note_manifest_changed();
            }
            if state.pending_dirty_files.ignore
                && let Some(watcher) = state.import_watcher.as_mut()
            {
                watcher.note_ignore_changed();
            }
            if state.pending_dirty_files.scripts || state.pending_dirty_files.manifest {
                state.script_refresh.mark_dirty();
            }
        }
    }

    /// Wake `waker` for what reaches this work from other threads with
    /// nothing under way to wait for: a log entry, and settled filesystem
    /// changes under the project, script roots or recent projects.
    pub(crate) fn set_waker(&self, waker: std::task::Waker) {
        let mut owner = self.state.borrow_mut();
        let Some(state) = owner.as_mut() else {
            return;
        };
        state.logs.set_waker(waker.clone());
        state.project_files.set_waker(waker.clone());
        state.project_windows.set_waker(waker.clone());
        if let Some(watcher) = state.import_watcher.as_mut() {
            watcher.set_waker(waker);
        }
    }

    pub(crate) fn drain_logs(&self, session: &mut EditorSession) -> usize {
        let mut owner = self.state.borrow_mut();
        let Some(state) = owner.as_mut() else {
            return 0;
        };
        state.logs.drain_into(session, 256)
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
        let mut lighting_ticked = false;
        if let Some(lighting) = state.lighting.as_mut() {
            let hints = lighting.tick(session, render);
            lighting_ticked = !hints.is_empty();
            extend_hints(&mut update.refresh_hints, &hints);
        }
        if state.navigation.tick(session) {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Jobs]);
        }
        update.builds = state.builds.poll(session);
        update.is_building = state.builds.is_building();
        let mut dirty = std::mem::take(&mut state.pending_dirty_files);
        if state.tracked_project_path != session.project_path() {
            state.tracked_project_path = session.project_path().to_owned();
            dirty.mark_all();
            state.model_thumbnails.mark_dirty();
        }
        let watched = state.project_files.drain(session, &state.script_refresh, now);
        dirty.merge(watched);
        if dirty.manifest
            && let Some(watcher) = state.import_watcher.as_mut()
        {
            watcher.note_manifest_changed();
        }
        if dirty.ignore
            && let Some(watcher) = state.import_watcher.as_mut()
        {
            watcher.note_ignore_changed();
        }
        // An imported output the editor, its views or the running game
        // failed to load is imported again from source, once per object;
        // whatever showed it takes the new import as it takes any.
        let mut failed_loads = session.take_failed_loads();
        failed_loads.extend(render.take_failed_loads());
        failed_loads.extend(state.model_thumbnails.take_failed_loads());
        if let Some(watcher) = state.import_watcher.as_mut() {
            for failed in failed_loads {
                watcher.request_failed_load_retry(session, failed);
            }
        }
        let imports = state
            .import_watcher
            .as_mut()
            .map(|watcher| watcher.tick(session, now))
            .unwrap_or_default();
        if !imports.observed_paths.is_empty() || imports.rescan {
            let from_assets = state.project_files.absorb_asset_updates(
                session,
                &state.script_refresh,
                &imports.observed_paths,
                imports.rescan,
            );
            dirty.merge(from_assets);
        }
        if dirty.scripts || dirty.manifest {
            state.script_refresh.mark_dirty();
        }
        state.script_refresh.observe(session, now);
        update.auto_script_build_due = state.script_refresh.ready(now);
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
        // The list is compared with the one last seen only when its revision
        // moved, so a tick that changed no asset pays nothing for it.
        let assets_revision = session.assets_revision();
        if assets_revision != state.tracked_assets_revision {
            asset_changes.extend(state.imported_asset_actions.update(session.assets()));
            state.tracked_assets_revision = assets_revision;
            state.model_thumbnails.mark_dirty();
        }
        let (launcher_recents, launcher_console) = session.take_launcher_updates();
        if launcher_recents {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Project]);
        }
        if launcher_console {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Console]);
        }
        if dirty.recents && session.reread_recent_projects() {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Project]);
        }
        if dirty.player_settings && session.reread_player_settings() {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Project]);
        }
        if dirty.manifest && session.reread_play_plans() {
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Project]);
        }
        let current_lighting = LightingScanInputs::of(session);
        let scan_lighting = dirty.lighting_profile
            || lighting_ticked
            || render.frames_asked_since_drive()
            || state.lighting_inputs.as_ref() != Some(&current_lighting);
        if scan_lighting {
            state.lighting_inputs = Some(current_lighting);
            if let Some(lighting) = state.lighting.as_mut() {
                extend_hints(&mut update.refresh_hints, &lighting.scan_profile(session, render));
            }
        }
        if !asset_changes.is_empty() {
            let changed = asset_changes.changed_ids();
            let removed = asset_changes.removed_ids();
            let visible = render.refresh_imported_assets(&changed, &removed);
            let thumbnail = state
                .model_thumbnails
                .refresh_imported_assets(&changed, &removed)
                .map_err(crate::render_coordinator::RenderCoordinatorError::from);
            if let Err(error) = visible.and(thumbnail) {
                session.push_console_entry(ConsoleEntry::error(error.to_string(), "assets"));
                extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Console]);
            }
            // A running game holds the imports it entered with until it is
            // told the editor published others.
            if let Err(error) = session.refresh_play_imports() {
                session.push_console_entry(ConsoleEntry::error(error.to_string(), "play"));
                extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Console]);
            }
            thumbnails.clear_renders();
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Assets]);
            render.reset_asset_preview_and_request_all(VIEWPORT_SETTLE_FRAME_REQUESTS);
            if let Err(error) = render.reflect_authoring(session) {
                session.push_console_entry(ConsoleEntry::error(error.to_string(), "editor"));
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
        for failure in state.project_windows.take_start_failures() {
            session.push_console_entry(ConsoleEntry::error(failure, "project"));
            extend_hints(&mut update.refresh_hints, &[EditorRefreshHint::Console]);
        }
        update.imported_assets = asset_changes;
        update
    }

    /// When this work next needs a tick that nothing wakes the session for,
    /// asked once a tick and what completes it are through. `None` once the
    /// coordinator shut down.
    pub(crate) fn due(&self, now: Instant) -> Option<Instant> {
        self.state.borrow().as_ref().and_then(|state| state.due(now))
    }

    pub fn shutdown(&self) -> Vec<crate::builds::PlayerBuildReport> {
        let Some(mut state) = self.state.borrow_mut().take() else {
            return Vec::new();
        };
        if let Some(lighting) = state.lighting.as_mut() {
            lighting.shutdown();
        }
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
        update.builds.complete_script_builds(session, || play.exit());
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
        let build_due = std::mem::take(&mut update.builds.server_scripts_due)
            || update.auto_script_build_due && session.borrow().script_auto_refresh_enabled();
        let start_auto = build_due && !update.is_building && owner.is_some();
        drop(owner);
        if start_auto {
            let defer_play = update.builds.enter_play;
            let roles = BuildRoles::in_use(&session.borrow());
            let start = self.start_script_build(&mut session.borrow_mut(), roles, defer_play);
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
