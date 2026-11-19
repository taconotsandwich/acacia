use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_api_manifest::DescriptorManifest;
use acacia_import::ProjectImportService;

use super::file_facts::FileFacts;
use super::{EditorProjectError, EditorSession, ExtensionDomain, WorkspaceDomain, project};
use crate::{
    project::LoadedProjectInfo,
    state::{EditorPanelSnapshot, EditorState, SnapshotHandle},
};

#[derive(Debug, thiserror::Error)]
pub enum ProjectReplacementError {
    #[error("project replacement is unavailable while play mode is active")]
    ActivePlay,
    #[error("project replacement is unavailable while package refresh recovery is pending")]
    PackageRefreshRecoveryPending,
    #[error("project replacement is unavailable: {title}")]
    UnsavedPreview { title: &'static str },
    #[error(transparent)]
    Project(Box<EditorProjectError>),
    #[error("component manifest resolution failed: {0}")]
    ComponentManifest(String),
    #[error("project replacement rollback failed after {cause}: {cleanup}")]
    Rollback {
        cause: Box<ProjectReplacementError>,
        cleanup: String,
    },
}

impl From<EditorProjectError> for ProjectReplacementError {
    fn from(error: EditorProjectError) -> Self {
        Self::Project(Box::new(error))
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static SNAPSHOT_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(crate) struct PreparedProjectReplacement {
    candidate_state: EditorState,
    import_service: ProjectImportService,
    project: LoadedProjectInfo,
    resolved_component_manifest: Option<DescriptorManifest>,
    created_project_dir: Option<PathBuf>,
}

pub(crate) struct PreparedPackageRefresh {
    asset_registry: project::PreparedAssetRegistryRefresh,
    import_service: ProjectImportService,
    resolved_component_manifest: Option<DescriptorManifest>,
}

pub(crate) struct CommittedPackageRefresh {
    assets: Vec<crate::state::AssetEntry>,
    import_service: ProjectImportService,
    resolved_component_manifest: Option<DescriptorManifest>,
    generation_sha256: Option<acacia_asset::Sha256Digest>,
    import_lease: Option<acacia_asset::ProjectImportCommitLease>,
}

impl PreparedPackageRefresh {
    pub(crate) fn base_generation_sha256(&self) -> Option<&acacia_asset::Sha256Digest> {
        self.asset_registry.base_generation_sha256()
    }

    pub(crate) fn expected_generation_sha256(
        &self,
    ) -> Result<Option<acacia_asset::Sha256Digest>, String> {
        self.asset_registry
            .expected_generation_sha256()
            .map_err(|error| error.to_string())
    }
}

impl CommittedPackageRefresh {
    pub(crate) fn generation_sha256(&self) -> Option<&acacia_asset::Sha256Digest> {
        self.generation_sha256.as_ref()
    }

    pub(crate) fn take_import_lease(&mut self) -> acacia_asset::ProjectImportCommitLease {
        self.import_lease
            .take()
            .expect("committed package refresh retains its import lease")
    }
}

impl PreparedProjectReplacement {
    pub(crate) fn rollback_created_project(self) -> Result<(), std::io::Error> {
        let Self {
            import_service,
            created_project_dir,
            ..
        } = self;
        drop(import_service);
        match created_project_dir {
            Some(path) if path.exists() => std::fs::remove_dir_all(path),
            _ => Ok(()),
        }
    }
}

impl EditorSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_state(state: EditorState) -> Self {
        let component_manifest = state.component_manifest().cloned();
        Self {
            workspace: WorkspaceDomain::from_state(state),
            extensions: ExtensionDomain::from_manifest(component_manifest),
            ..Self::default()
        }
    }

    /// Install the project-settings schemas the inspector renders when the
    /// project-settings target is active, one per registered settings provider.
    /// editor-core stays decoupled from the provider crates: the *shell* builds
    /// this list from the linked authoring providers (each
    /// [`SettingsCategory`](crate::settings_fields::SettingsCategory) carries the
    /// file stem `key`, the display `label`, and the provider's
    /// [`SettingsSchema`](acacia_app::SettingsSchema)) and supplies it here at
    /// construction. The list is empty by default, so an editor-core test or a
    /// shell that registers no providers simply renders no settings sections.
    ///
    /// Builder form for the common construct-then-configure path; see
    /// [`Self::set_settings_categories`] for the in-place setter.
    pub fn with_settings_categories(
        mut self,
        categories: Vec<crate::settings_fields::SettingsCategory>,
    ) -> Self {
        self.workspace.state.set_settings_categories(categories);
        self
    }

    /// Replace the injected project-settings schemas in place. See
    /// [`Self::with_settings_categories`] for the builder form and the shape of
    /// the list.
    pub fn set_settings_categories(
        &mut self,
        categories: Vec<crate::settings_fields::SettingsCategory>,
    ) {
        self.workspace.state.set_settings_categories(categories);
    }

    pub fn open_project(
        path: impl AsRef<Path>,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let (project, import_service) = project::open_project_into_state(&mut state, path)?;
        let component_manifest = state.component_manifest().cloned();
        let session = Self {
            workspace: WorkspaceDomain::from_project(state, import_service),
            extensions: ExtensionDomain::from_manifest(component_manifest),
            ..Self::default()
        };
        Ok((session, project))
    }

    pub fn create_project(
        path: impl AsRef<Path>,
        template_id: Option<String>,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let (project, import_service) =
            project::create_project_into_state(&mut state, path, template_id)?;
        let component_manifest = state.component_manifest().cloned();
        let session = Self {
            workspace: WorkspaceDomain::from_project(state, import_service),
            extensions: ExtensionDomain::from_manifest(component_manifest),
            ..Self::default()
        };
        Ok((session, project))
    }

    /// Atomically replace the current project while retaining session-scoped
    /// dependencies and preferences. Candidate loading and manifest resolution
    /// complete before any current state is mutated.
    pub fn preflight_project_replacement(&self) -> Result<(), ProjectReplacementError> {
        if self.play_session_state().is_active() || self.play_backend_active() {
            return Err(ProjectReplacementError::ActivePlay);
        }
        if self.package_refresh_recovery_pending() {
            return Err(ProjectReplacementError::PackageRefreshRecoveryPending);
        }
        if let Some(unsaved) = self.unsaved_preview() {
            return Err(ProjectReplacementError::UnsavedPreview {
                title: unsaved.prompt.title,
            });
        }
        Ok(())
    }

    pub fn replace_project(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<LoadedProjectInfo, ProjectReplacementError> {
        let replacement = self.prepare_project_replacement(path)?;
        Ok(self.commit_project_replacement(replacement))
    }

    pub(crate) fn prepare_project_replacement(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<PreparedProjectReplacement, ProjectReplacementError> {
        self.preflight_project_replacement()?;
        let mut candidate_state = EditorState::default();
        let (project, import_service) =
            project::open_project_into_state(&mut candidate_state, path)?;
        self.finish_project_replacement(candidate_state, import_service, project, None)
    }

    pub(crate) fn prepare_created_project_replacement(
        &self,
        path: impl AsRef<Path>,
        template_id: Option<String>,
    ) -> Result<PreparedProjectReplacement, ProjectReplacementError> {
        self.preflight_project_replacement()?;
        let path = path.as_ref();
        let created_project_dir = (!path.exists()).then(|| path.to_path_buf());
        let prepared = (|| {
            let mut candidate_state = EditorState::default();
            let (project, import_service) =
                project::create_project_into_state(&mut candidate_state, path, template_id)?;
            self.finish_project_replacement(
                candidate_state,
                import_service,
                project,
                created_project_dir.clone(),
            )
        })();

        match prepared {
            Ok(prepared) => Ok(prepared),
            Err(cause) => {
                if let Some(project_dir) = created_project_dir
                    && project_dir.exists()
                    && let Err(cleanup) = std::fs::remove_dir_all(&project_dir)
                {
                    return Err(ProjectReplacementError::Rollback {
                        cause: Box::new(cause),
                        cleanup: cleanup.to_string(),
                    });
                }
                Err(cause)
            }
        }
    }

    fn finish_project_replacement(
        &self,
        mut candidate_state: EditorState,
        import_service: ProjectImportService,
        project: LoadedProjectInfo,
        created_project_dir: Option<PathBuf>,
    ) -> Result<PreparedProjectReplacement, ProjectReplacementError> {
        candidate_state
            .set_settings_categories(self.workspace.state.settings_categories().to_vec());
        candidate_state.set_settings_pages(self.workspace.state.settings_pages().to_vec());
        candidate_state.set_user_paths(self.workspace.state.user_paths().cloned());
        let candidate_manifest = self
            .resolved_component_manifest(&project.project_dir)
            .map_err(ProjectReplacementError::ComponentManifest)?;
        if let Some(manifest) = &candidate_manifest {
            candidate_state.set_component_manifest(manifest.clone());
        }

        Ok(PreparedProjectReplacement {
            candidate_state,
            import_service,
            project,
            resolved_component_manifest: candidate_manifest,
            created_project_dir,
        })
    }

    pub(crate) fn commit_project_replacement(
        &mut self,
        replacement: PreparedProjectReplacement,
    ) -> LoadedProjectInfo {
        self.previews_project_switched();
        self.workspace
            .replace_project(replacement.candidate_state, replacement.import_service);
        self.log_view.clear_selection();
        self.animation_view.clear();
        self.timeline_view.clear();
        self.presentation.reparent_marked_node.clear();
        self.presentation.lighting_profile = None;
        self.presentation.lighting_status.clear();
        self.presentation.show_texel_density = false;
        self.presentation.structure_selection = Default::default();
        self.presentation.inspector.ui_document = Default::default();
        self.jobs.reset_project();
        self.scripts.reset_project();
        self.extensions
            .set_manifest_fallback(replacement.resolved_component_manifest);
        self.load_game_view_settings();
        replacement.project
    }

    pub fn refresh_component_manifest(&mut self) -> Result<(), String> {
        let project_path = self.project_path().to_string();
        let manifest = self.resolved_component_manifest(Path::new(&project_path))?;
        if let Some(manifest) = manifest {
            self.set_component_manifest(manifest);
        }
        Ok(())
    }

    pub(crate) fn preflight_package_refresh(&self) -> Result<(), String> {
        if self.package_refresh_recovery_pending() {
            return Err(self.package_refresh_recovery_message());
        }
        if self.play_session_state().is_active() || self.play_backend_active() {
            return Err("package changes are unavailable while play mode is active".to_string());
        }
        if self.jobs().iter().any(|job| {
            job.kind == super::EditorJobKind::ImportAssets
                && matches!(
                    job.status,
                    super::EditorJobStatus::Queued | super::EditorJobStatus::Running
                )
        }) {
            return Err(
                "package changes are unavailable while asset imports are queued or running"
                    .to_string(),
            );
        }
        if self.workspace.state.snapshot().dirty_state.asset_registry {
            return Err(
                "package changes require the asset registry to have no unsaved edits".to_string(),
            );
        }
        Ok(())
    }

    pub(crate) fn retain_pending_package_refresh_recovery(
        &mut self,
        pending: project::PendingPackageRefreshRecovery,
    ) {
        debug_assert!(self.pending_package_refresh_recovery.is_none());
        self.pending_package_refresh_recovery = Some(pending);
    }

    pub(crate) fn record_package_refresh_recovery_error(&mut self, error: String) {
        self.package_refresh_recovery_error = Some(error);
    }

    pub(crate) fn clear_package_refresh_recovery_error(&mut self) {
        self.package_refresh_recovery_error = None;
    }

    pub(crate) fn package_refresh_recovery_message(&self) -> String {
        if let Some(pending) = self.pending_package_refresh_recovery.as_ref() {
            pending.message()
        } else {
            self.package_refresh_recovery_error
                .clone()
                .unwrap_or_else(|| "package refresh recovery is pending".to_string())
        }
    }

    pub(crate) fn retry_pending_package_refresh_recovery(&mut self) -> Result<(), String> {
        let Some(pending) = self.pending_package_refresh_recovery.take() else {
            return Ok(());
        };
        match pending.retry() {
            Ok(()) => Ok(()),
            Err(pending) => {
                let message = pending.message();
                self.pending_package_refresh_recovery = Some(pending);
                Err(message)
            }
        }
    }

    pub(crate) fn prepare_package_refresh(
        &self,
        transaction: &project::PackageManifestRefresh,
    ) -> Result<PreparedPackageRefresh, String> {
        let import_write = transaction.begin_import_write()?;
        let prepared = self.prepare_package_refresh_with_write(import_write)?;
        // The package set the user has just chosen may not strand an asset, so
        // the candidate registry is judged strictly here even though opening a
        // project does not. Those are different questions: a project that
        // arrives carrying an asset no enabled package can import must still
        // open, because refusing leaves the user nothing to fix it with, but
        // turning a working asset into an unimportable one is a decision, and
        // the refresh is refused so the manifest and the import store roll back
        // together rather than the store silently outliving the packages it
        // named.
        prepared
            .import_service
            .catalog_snapshot()
            .map_err(|error| error.to_string())?
            .validate_registry(prepared.asset_registry.registry())
            .map_err(|error| error.to_string())?;
        Ok(prepared)
    }

    fn prepare_package_refresh_with_write(
        &self,
        import_write: acacia_asset::ProjectImportWrite,
    ) -> Result<PreparedPackageRefresh, String> {
        let project_path = PathBuf::from(self.project_path());
        if project_path.as_os_str().is_empty() {
            return Err(EditorProjectError::NoOpenProject.to_string());
        }
        let import_service = project::project_import_service_for_project(&project_path)
            .map_err(|err| err.to_string())?;
        let asset_registry = project::prepare_asset_registry_refresh_with_write(
            &import_service,
            &project_path,
            import_write,
        )
        .map_err(|err| err.to_string())?;
        let resolved_component_manifest = self.resolved_component_manifest(&project_path)?;
        Ok(PreparedPackageRefresh {
            asset_registry,
            import_service,
            resolved_component_manifest,
        })
    }

    pub(crate) fn reload_package_refresh_state(&mut self) -> Result<(), String> {
        let project_path = PathBuf::from(self.project_path());
        if project_path.as_os_str().is_empty() {
            return Err(EditorProjectError::NoOpenProject.to_string());
        }
        let import_write = acacia_asset::ProjectImportStore::begin_write(&project_path)
            .map_err(|error| error.to_string())?;
        let PreparedPackageRefresh {
            asset_registry,
            import_service,
            resolved_component_manifest,
        } = self.prepare_package_refresh_with_write(import_write)?;
        let assets = asset_registry
            .commit(&import_service)
            .map_err(|error| error.to_string())?;
        let generation =
            project::import_generation(&project_path).map_err(|error| error.to_string())?;
        let stranded = project::asset_replays_stranded(
            generation.as_ref(),
            self.workspace.asset_replays_from().as_ref(),
        );
        let rows = self.previewed_asset_rows();
        self.workspace.state.set_refreshed_assets(assets, stranded);
        self.workspace.replace_import_service(import_service);
        if let Some(manifest) = resolved_component_manifest {
            self.set_component_manifest(manifest);
        }
        self.previews_rows_changed(rows);
        Ok(())
    }

    pub(crate) fn persist_package_refresh(
        &self,
        refresh: PreparedPackageRefresh,
    ) -> Result<CommittedPackageRefresh, project::AssetRegistryRefreshFailure> {
        let (assets, generation_sha256, import_lease) = refresh
            .asset_registry
            .commit_retaining_lease(&refresh.import_service)?;
        Ok(CommittedPackageRefresh {
            assets,
            import_service: refresh.import_service,
            resolved_component_manifest: refresh.resolved_component_manifest,
            generation_sha256,
            import_lease: Some(import_lease),
        })
    }

    pub(crate) fn install_package_refresh(&mut self, refresh: CommittedPackageRefresh) {
        let CommittedPackageRefresh {
            assets,
            import_service,
            resolved_component_manifest,
            generation_sha256,
            import_lease,
        } = refresh;
        let stranded = project::asset_replays_stranded(
            generation_sha256.as_ref(),
            self.workspace.asset_replays_from().as_ref(),
        );
        let rows = self.previewed_asset_rows();
        self.workspace.state.set_refreshed_assets(assets, stranded);
        self.workspace.replace_import_service(import_service);
        if let Some(manifest) = resolved_component_manifest {
            self.set_component_manifest(manifest);
        }
        drop(import_lease);
        self.previews_rows_changed(rows);
    }

    /// The current panel snapshot, as an owned value.
    ///
    /// Building one publishes nothing: readers of [`Self::snapshot_handle`]
    /// see what the session publishes once a change is complete, through
    /// [`Self::publish_snapshot`], not every value someone built to read a
    /// field.
    pub fn snapshot(&self) -> EditorPanelSnapshot {
        self.build_snapshot(FileFacts::read(self))
    }

    /// A cheap, `Send + Sync` handle onto the latest published snapshot. Clone
    /// it to read the snapshot and its version from another thread.
    ///
    /// Handing out the handle publishes first. The handle is seeded at
    /// construction with the panel state alone, so without this a reader that
    /// only ever reads the handle would answer from a snapshot missing every
    /// session-owned field until the session happened to publish.
    pub fn snapshot_handle(&self) -> SnapshotHandle {
        self.publish_snapshot();
        self.snapshots.clone()
    }

    /// Build the current panel snapshot, publish it through the shared handle,
    /// and return the published value. The version rises on every call.
    pub fn publish_snapshot(&self) -> Arc<EditorPanelSnapshot> {
        let snapshot = self.build_snapshot(FileFacts::read(self));
        self.snapshots.publish(snapshot)
    }

    /// How many panel snapshots sessions have built on this thread, for tests
    /// that check a path builds none.
    #[cfg(any(test, feature = "test-support"))]
    pub fn snapshot_builds() -> u64 {
        SNAPSHOT_BUILDS.with(std::cell::Cell::get)
    }

    pub(super) fn build_snapshot(&self, files: FileFacts) -> EditorPanelSnapshot {
        #[cfg(any(test, feature = "test-support"))]
        SNAPSHOT_BUILDS.with(|builds| builds.set(builds.get() + 1));
        let mut snapshot = self.workspace.state.snapshot();
        snapshot.presentation = self.presentation.clone();
        let search = self.presentation.inspector.settings_search.trim();
        if snapshot.inspector_target_type == "project-settings" && !search.is_empty() {
            let state = &self.workspace.state;
            snapshot
                .inspector_sections
                .retain(|section| state.settings_section_matches(section, search));
            snapshot.inspector_fields = snapshot
                .inspector_sections
                .iter()
                .flat_map(|section| section.fields.iter().cloned())
                .collect();
        }
        // The state snapshot defaults `jobs` empty; the session owns the queue, so
        // override it here. The shell's Jobs refresh hint reads this to feed the
        // Tasks panel without poking the private job list directly.
        snapshot.jobs = self.jobs();
        snapshot.component_editor_guis = self.component_editor_guis().to_vec();
        snapshot.script_reload_state = self.script_reload_state();
        snapshot.script_change_policy = self.script_change_policy();
        // Query routes are answered from the published snapshot alone, so every
        // session-owned fact a query reads has to travel with it.
        snapshot.play_session_state = self.play_session_state();
        snapshot.play_cursor = self.play_cursor();
        snapshot.play_text_input = self.play_text_input();
        snapshot.play_input_state = self.play_input_snapshot();
        snapshot.play_input_error = self.play_input_error().map(str::to_owned);
        snapshot.play_input_trace_paused = self.play_input_trace_paused();
        snapshot.script_reload_locked = self.script_reload_locked();
        snapshot.console_collapse_enabled = self.console_collapse_enabled();
        snapshot.package_refresh_recovery_pending = self.package_refresh_recovery_pending();
        snapshot.package_refresh_recovery_message = if snapshot.package_refresh_recovery_pending {
            self.package_refresh_recovery_message()
        } else {
            String::new()
        };
        self.fill_query_facts(&mut snapshot);
        // What it shows from files the session does not own comes as read,
        // so a build from facts it already has touches no disk.
        files.fill(&mut snapshot);
        // Before the views: a preview can supply the panel one of them reads.
        self.project_previews(&mut snapshot);
        snapshot.log_panel = self.log_view.project(&snapshot);
        snapshot.animation_selection = self.animation_view.project(&snapshot);
        snapshot.timeline_selection = self.timeline_view.project(&snapshot);
        snapshot
    }

    pub fn component_manifest(&self) -> Option<&DescriptorManifest> {
        self.workspace.state.component_manifest()
    }

    /// Absolute path of the open project, or `""` when none is open.
    pub fn project_path(&self) -> &str {
        self.workspace.state.project_path()
    }

    /// The project's assets as the Assets panel lists them, read without
    /// building a snapshot.
    pub fn assets(&self) -> &[crate::state::AssetEntry] {
        self.workspace.state.assets()
    }

    /// Whether a world document is currently loaded (and therefore playable).
    pub fn has_world(&self) -> bool {
        self.workspace.state.world_document_path().is_some()
    }

    pub fn world_document_id(&self) -> Option<&str> {
        self.workspace.state.world_document_path()
    }

    pub fn world_document_path(&self) -> Option<&str> {
        self.workspace.state.world_document_path()
    }

    pub fn world_document_uuid(&self) -> Option<uuid::Uuid> {
        self.workspace.state.world_document_id()
    }

    pub fn has_unsaved_world_changes(&self) -> bool {
        self.workspace.state.has_unsaved_world_changes()
    }

    pub fn world_document_name(&self) -> Option<&str> {
        self.workspace.state.world_document_name()
    }

    /// Resolve the nearest frameable node for a Frame-Selected request on `id`.
    /// Delegates to [`EditorState::frameable_node_id`]: a dimensional node frames
    /// itself; a general node resolves to its nearest dimensional ancestor, or
    /// `None` when there is none (the viewport then no-ops with a status).
    pub fn frameable_node_id(&self, id: &str) -> Option<String> {
        self.workspace.state.frameable_node_id(id)
    }

    /// Serialize the current authoring world (including unsaved edits) to a
    /// [`acacia_node::NodeFile`] so a play backend can load the live state, not just what is
    /// on disk.
    pub fn to_node_file(&self) -> Result<acacia_node::NodeFile, crate::state::EditorStateError> {
        self.workspace.state.to_node_file()
    }

    /// Append a console entry (e.g. a forwarded play-session log line).
    pub fn push_console_entry(&mut self, entry: crate::state::ConsoleEntry) {
        self.workspace.state.push_console_entry(entry);
    }
}
