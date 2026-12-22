#[path = "project_context/snapshots.rs"]
mod snapshots;

use std::path::{Path, PathBuf};

use acacia_api_manifest::DescriptorManifest;
use acacia_import::ProjectImportService;

use super::{EditorProjectError, EditorSession, ExtensionDomain, WorkspaceDomain, project};
use crate::{project::LoadedProjectInfo, state::EditorState};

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
    ComponentManifest(#[from] ComponentManifestRefreshError),
    #[error("project replacement rollback failed after {cause}: {cleanup}")]
    Rollback {
        #[source]
        cause: Box<ProjectReplacementError>,
        cleanup: std::io::Error,
    },
}

/// Failure reloading the open project's enabled packages and asset registry.
#[derive(Debug, thiserror::Error)]
pub enum PackageReloadError {
    #[error("{0}")]
    Project(#[source] Box<EditorProjectError>),
    #[error("{0}")]
    ImportStore(#[source] Box<acacia_asset::AssetRegistryError>),
    #[error("{0}")]
    ComponentManifest(#[source] Box<ComponentManifestRefreshError>),
    #[error("{0}")]
    Commit(#[source] Box<EditorProjectError>),
    #[error("{0}")]
    ImportGeneration(#[source] Box<EditorProjectError>),
}

/// Failure refreshing the open project's component descriptor manifest.
#[derive(Debug, thiserror::Error)]
pub enum ComponentManifestRefreshError {
    #[error("{0}")]
    Resolve(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl From<EditorProjectError> for ProjectReplacementError {
    fn from(error: EditorProjectError) -> Self {
        Self::Project(Box::new(error))
    }
}

pub(crate) struct PreparedProjectReplacement {
    candidate_state: EditorState,
    import_service: ProjectImportService,
    project: LoadedProjectInfo,
    resolved_component_manifest: Option<DescriptorManifest>,
    created_project_dir: Option<PathBuf>,
    claim: project::ProjectClaim,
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

    pub(crate) fn expected_generation_sha256(&self) -> Result<Option<acacia_asset::Sha256Digest>, String> {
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
            claim,
            ..
        } = self;
        drop(import_service);
        drop(claim);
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

    /// A session over the project that
    /// [`open_project_into_state`](project::open_project_into_state) or
    /// [`create_project_into_state`](project::create_project_into_state)
    /// loaded into `state`, importing through `import_service`.
    pub fn from_project(state: EditorState, import_service: ProjectImportService) -> Self {
        let component_manifest = state.component_manifest().cloned();
        Self {
            workspace: WorkspaceDomain::from_project(state, import_service),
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
    pub fn with_settings_categories(mut self, categories: Vec<crate::settings_fields::SettingsCategory>) -> Self {
        self.workspace.state.set_settings_categories(categories);
        self
    }

    /// Replace the injected project-settings schemas in place. See
    /// [`Self::with_settings_categories`] for the builder form and the shape of
    /// the list.
    pub fn set_settings_categories(&mut self, categories: Vec<crate::settings_fields::SettingsCategory>) {
        self.workspace.state.set_settings_categories(categories);
    }

    /// Open the project at `path`. Its import service starts `import_worker`,
    /// or the worker beside the running tool when it is `None`.
    pub fn open_project(
        path: impl AsRef<Path>,
        import_worker: Option<&Path>,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let (project, import_service) = project::open_project_into_state(&mut state, path, import_worker)?;
        let mut session = Self::from_project(state, import_service);
        session.workspace.set_import_worker(import_worker);
        Ok((session, project))
    }

    pub fn create_project(
        path: impl AsRef<Path>,
        template_id: Option<String>,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let (project, import_service) = project::create_project_into_state(&mut state, path, template_id)?;
        Ok((Self::from_project(state, import_service), project))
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

    pub fn replace_project(&mut self, path: impl AsRef<Path>) -> Result<LoadedProjectInfo, ProjectReplacementError> {
        let replacement = self.prepare_project_replacement(path)?;
        Ok(self.commit_project_replacement(replacement))
    }

    pub(crate) fn prepare_project_replacement(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<PreparedProjectReplacement, ProjectReplacementError> {
        self.preflight_project_replacement()?;
        let claim = self.project_lock.claim(path.as_ref())?;
        let mut candidate_state = EditorState::default();
        let (project, import_service) =
            project::open_project_into_state(&mut candidate_state, path, self.workspace.import_worker())?;
        self.finish_project_replacement(candidate_state, import_service, project, None, claim)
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
            let claim = self.project_lock.claim(path)?;
            self.finish_project_replacement(
                candidate_state,
                import_service,
                project,
                created_project_dir.clone(),
                claim,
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
                        cleanup,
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
        claim: project::ProjectClaim,
    ) -> Result<PreparedProjectReplacement, ProjectReplacementError> {
        candidate_state.set_settings_categories(self.workspace.state.settings_categories().to_vec());
        candidate_state.set_settings_pages(self.workspace.state.settings_pages().to_vec());
        candidate_state.set_user_paths(self.workspace.state.user_paths().cloned());
        let candidate_manifest = self.resolved_component_manifest(&project.project_dir)?;
        if let Some(manifest) = &candidate_manifest {
            candidate_state.set_component_manifest(manifest.clone());
        }

        Ok(PreparedProjectReplacement {
            candidate_state,
            import_service,
            project,
            resolved_component_manifest: candidate_manifest,
            created_project_dir,
            claim,
        })
    }

    pub(crate) fn commit_project_replacement(&mut self, replacement: PreparedProjectReplacement) -> LoadedProjectInfo {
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
        self.presentation.inspector.asset_detail = Default::default();
        self.jobs.reset_project();
        self.scripts.reset_project();
        self.domains.clear();
        self.extensions
            .set_manifest_fallback(replacement.resolved_component_manifest);
        self.load_game_view_settings();
        if let Err(error) = self.project_lock.hold(replacement.claim) {
            self.workspace.state.report_error(
                format!("Other programs cannot reach this editor: its record could not be written: {error}"),
                "project",
            );
        }
        replacement.project
    }

    pub fn refresh_component_manifest(&mut self) -> Result<(), ComponentManifestRefreshError> {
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
            return Err("package changes are unavailable while asset imports are queued or running".to_string());
        }
        if self.workspace.state.snapshot().dirty_state.asset_registry {
            return Err("package changes require the asset registry to have no unsaved edits".to_string());
        }
        Ok(())
    }

    pub(crate) fn retain_pending_package_refresh_recovery(&mut self, pending: project::PendingPackageRefreshRecovery) {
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
        let prepared = self
            .prepare_package_refresh_with_write(import_write)
            .map_err(|error| error.to_string())?;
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
    ) -> Result<PreparedPackageRefresh, PackageReloadError> {
        let project_path = PathBuf::from(self.project_path());
        if project_path.as_os_str().is_empty() {
            return Err(PackageReloadError::Project(Box::new(EditorProjectError::NoOpenProject)));
        }
        let import_service = project::project_import_service_for_project(&project_path, self.workspace.import_worker())
            .map_err(|error| PackageReloadError::Project(Box::new(error)))?;
        let asset_registry =
            project::prepare_asset_registry_refresh_with_write(&import_service, &project_path, import_write)
                .map_err(|error| PackageReloadError::Project(Box::new(error)))?;
        let resolved_component_manifest = self
            .resolved_component_manifest(&project_path)
            .map_err(|error| PackageReloadError::ComponentManifest(Box::new(error)))?;
        Ok(PreparedPackageRefresh {
            asset_registry,
            import_service,
            resolved_component_manifest,
        })
    }

    pub(crate) fn reload_package_refresh_state(&mut self) -> Result<(), PackageReloadError> {
        let project_path = PathBuf::from(self.project_path());
        if project_path.as_os_str().is_empty() {
            return Err(PackageReloadError::Project(Box::new(EditorProjectError::NoOpenProject)));
        }
        let import_write = acacia_asset::ProjectImportStore::begin_write(&project_path)
            .map_err(|error| PackageReloadError::ImportStore(Box::new(error)))?;
        let PreparedPackageRefresh {
            asset_registry,
            import_service,
            resolved_component_manifest,
        } = self.prepare_package_refresh_with_write(import_write)?;
        let assets = asset_registry
            .commit(&import_service)
            .map_err(|error| PackageReloadError::Commit(Box::new(error)))?;
        let generation = project::import_generation(&project_path)
            .map_err(|error| PackageReloadError::ImportGeneration(Box::new(error)))?;
        let stranded =
            project::asset_replays_stranded(generation.as_ref(), self.workspace.asset_replays_from().as_ref());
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
        let (assets, generation_sha256, import_lease) =
            refresh.asset_registry.commit_retaining_lease(&refresh.import_service)?;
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
        let stranded =
            project::asset_replays_stranded(generation_sha256.as_ref(), self.workspace.asset_replays_from().as_ref());
        let rows = self.previewed_asset_rows();
        self.workspace.state.set_refreshed_assets(assets, stranded);
        self.workspace.replace_import_service(import_service);
        if let Some(manifest) = resolved_component_manifest {
            self.set_component_manifest(manifest);
        }
        drop(import_lease);
        self.previews_rows_changed(rows);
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

    /// The editor state a package editor reads its asset and selection from,
    /// without building a snapshot. Edits go through [`Self::edit_context`].
    pub fn editor_state(&self) -> &EditorState {
        &self.workspace.state
    }

    /// The Animation panel's selection and playhead.
    pub fn animation_view(&self) -> &crate::presentation::animation::AnimationView {
        &self.animation_view
    }

    /// The Timeline panel's view state, which the timeline package drives.
    pub fn timeline_view(&self) -> &crate::presentation::timeline::TimelineView {
        &self.timeline_view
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
