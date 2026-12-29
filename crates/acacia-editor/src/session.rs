use std::path::Path;

use acacia_api_manifest::DescriptorManifest;
use acacia_import::ProjectImportService;

use crate::{
    launcher::{LauncherHandle, RecentProjectEntry, SessionLauncher},
    project::{self, EditorProjectError, ProjectLock},
    state::SnapshotHandle,
};

#[cfg(test)]
use crate::state::{EditorState, NodeDimension};

mod asset_browser;
#[path = "session/asset_bytes.rs"]
mod asset_bytes;
mod asset_imports;
mod asset_records;
#[path = "session/assets.rs"]
mod assets;
pub use crate::state::AbortableOperationScope;
pub use asset_browser::AssetCreation;
pub use asset_editing::HeldAssetImports;
pub use component_editor_guis::{ComponentEditorGui, ComponentEditorSection, DefaultFields, DrawnField};
pub use component_editors::{
    ComponentEditorHook, ComponentEditorHookError, ComponentEditorHooks, ComponentEditorOutcome,
    ComponentEditorRefusal, ComponentEditorTarget, ComponentFieldEdit, ComponentFieldEditValue,
};
pub use custom_operations::{CustomOperation, CustomOperationCommands, CustomOperationError};
#[path = "session/asset_editing.rs"]
mod asset_editing;
#[path = "session/build.rs"]
mod build;
#[path = "session/component_editor_guis.rs"]
mod component_editor_guis;
#[path = "session/component_editors.rs"]
mod component_editors;
#[path = "session/custom_operations.rs"]
mod custom_operations;
mod domains;
pub mod edit_context;
#[path = "session/extensions.rs"]
mod extensions;
#[path = "session/file_facts.rs"]
mod file_facts;
#[cfg(any(test, feature = "test-support"))]
pub mod fixture;
mod game_view;
mod hierarchy_view;
#[path = "session/import_diagnostics.rs"]
mod import_diagnostics;
#[path = "session/input_assets.rs"]
mod input_assets;
#[path = "session/jobs.rs"]
mod jobs;
mod lifecycle;
#[path = "session/node_assets.rs"]
mod node_assets;
#[path = "session/nodes.rs"]
mod nodes;
#[path = "session/play/mod.rs"]
mod play;
mod preview_sessions;
#[path = "session/profiler.rs"]
mod profiler;
#[path = "session/project_context.rs"]
mod project_context;
#[path = "session/query_facts.rs"]
mod query_facts;
#[path = "session/remote_inspection.rs"]
pub mod remote_inspection;
mod rename;
#[path = "session/scripts.rs"]
mod scripts;
#[path = "session/selection.rs"]
mod selection;
mod selection_gestures;
#[path = "session/settings.rs"]
mod settings;
mod tree_drag;
mod undo_commands;
#[path = "session/undo_scopes.rs"]
mod undo_scopes;
#[path = "session/workspace.rs"]
mod workspace;
mod world_actions;
#[path = "session/worlds.rs"]
mod worlds;
pub use world_actions::WorldAssetTarget;

pub use domains::SessionDomain;
use domains::SessionDomains;
pub use edit_context::EditContext;
use extensions::ExtensionDomain;
use jobs::JobDomain;
pub use jobs::{EditorJobId, EditorJobKind, EditorJobSnapshot, EditorJobStatus, RunJobSnapshot};
use play::PlayDomain;
pub use play::{CLIENT_PLAN, PlayPlanCount, PlayPlanOption, PlayPlanSource, PlayPlans};
pub use play::{FrameSlotExportError, PlayInstanceError, PlayKeyError, SessionPlanError, SessionPlayError};
pub use play::{FrameSlotExporter, PlayFrame, PlayKeyCheck, PlayStatus, overlay_live_transforms};
pub use play::{PlayAwaitedValue, PlayInstanceStatus};
use preview_sessions::PreviewDomain;
pub use preview_sessions::{
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewOwner, PreviewOwnerId, PreviewPrompt, PreviewSubject,
    UnsavedPreview,
};
pub use profiler::ProfilerInspectionError;
pub use project_context::ProjectReplacementError;
pub use project_context::{ComponentManifestRefreshError, PackageReloadError};
pub use remote_inspection::RemoteInspectionError;
pub use remote_inspection::{RemoteInspectionConnector, RemoteInspectionSession, RemoteInspectionStatus};
use scripts::ScriptDomain;
pub use scripts::{ScriptChangePolicy, ScriptReloadState};
use workspace::WorkspaceDomain;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorCommandStatus {
    Succeeded,
    Failed,
    NoOp,
}

mod inspector;
pub use inspector::{InspectorFieldEdit, InspectorNodeAction, ScriptFieldWrite};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorCommandErrorKind {
    Project,
    State,
    Asset,
    Validation,
    ExternalTool,
    IO,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorRefreshHint {
    World,
    Assets,
    Inspector,
    Console,
    History,
    Project,
    Jobs,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorCommandResult {
    pub status: EditorCommandStatus,
    pub message: String,
    pub source: String,
    pub error_kind: Option<EditorCommandErrorKind>,
    pub refresh_hints: Vec<EditorRefreshHint>,
    pub history_replay: Option<Box<crate::EditorHistoryReplay>>,
}

impl EditorCommandResult {
    pub fn succeeded(
        message: impl Into<String>,
        source: impl Into<String>,
        refresh_hints: Vec<EditorRefreshHint>,
    ) -> Self {
        Self {
            status: EditorCommandStatus::Succeeded,
            message: message.into(),
            source: source.into(),
            error_kind: None,
            refresh_hints,
            history_replay: None,
        }
    }

    pub fn failed(
        message: impl Into<String>,
        source: impl Into<String>,
        error_kind: EditorCommandErrorKind,
        refresh_hints: Vec<EditorRefreshHint>,
    ) -> Self {
        Self {
            status: EditorCommandStatus::Failed,
            message: message.into(),
            source: source.into(),
            error_kind: Some(error_kind),
            refresh_hints,
            history_replay: None,
        }
    }

    pub fn no_op(message: impl Into<String>, source: impl Into<String>, refresh_hints: Vec<EditorRefreshHint>) -> Self {
        Self {
            status: EditorCommandStatus::NoOp,
            message: message.into(),
            source: source.into(),
            error_kind: None,
            refresh_hints,
            history_replay: None,
        }
    }

    pub fn is_success(&self) -> bool {
        self.status == EditorCommandStatus::Succeeded
    }

    pub fn with_history_replay(mut self, replay: Option<crate::EditorHistoryReplay>) -> Self {
        self.history_replay = replay.map(Box::new);
        self
    }
}

#[derive(Debug)]
pub struct EditorSession {
    presentation: crate::presentation::EditorPresentation,
    /// Enabled and move/rotate/scale steps; None uses the editor defaults.
    pub(crate) viewport_snapping: Option<(bool, [f32; 3])>,
    log_view: crate::presentation::activity::LogView,
    animation_view: crate::presentation::animation::AnimationView,
    timeline_view: crate::presentation::timeline::TimelineView,
    role_view: crate::presentation::role_view::RoleView,
    workspace: WorkspaceDomain,
    snapshots: SnapshotHandle,
    /// What the launcher's recents file stamped as when the session last read it, and
    /// the recents it held, so a snapshot reads no file and the recents are
    /// read again only once the file changed.
    recents_stamp: Option<crate::file_stamp::FileStamp>,
    recent_projects: Vec<RecentProjectEntry>,
    launcher: LauncherHandle,
    /// The editor lock of the open project, which follows the session as it
    /// opens another.
    project_lock: ProjectLock,
    extensions: ExtensionDomain,
    jobs: JobDomain,
    scripts: ScriptDomain,
    play: PlayDomain,
    profiler_play_active: bool,
    headless_profiler_config: acacia_profiler::ProfilerConfig,
    remote_inspection: RemoteInspectionSession,
    /// The active inspection session as snapshots show it.
    shown_inspection_session: std::cell::Cell<Option<acacia_inspection::PlaySessionId>>,
    previews: PreviewDomain,
    asset_editing: asset_editing::AssetEditing,
    /// The packages' own state.
    domains: SessionDomains,
    pending_package_refresh_recovery: Option<project::PendingPackageRefreshRecovery>,
    package_refresh_recovery_error: Option<String>,
    #[cfg(test)]
    package_refresh_commit_marker_fault: bool,
    #[cfg(test)]
    package_refresh_commit_marker_sync_fault: bool,
    #[cfg(test)]
    package_refresh_retirement_fault: bool,
}

impl Default for EditorSession {
    fn default() -> Self {
        #[cfg(test)]
        crate::initialize_editor_registry();
        let workspace = WorkspaceDomain::default();
        let snapshots = SnapshotHandle::new(workspace.state.snapshot());
        Self {
            workspace,
            presentation: crate::presentation::EditorPresentation::default(),
            viewport_snapping: None,
            log_view: crate::presentation::activity::LogView::default(),
            animation_view: crate::presentation::animation::AnimationView::default(),
            timeline_view: crate::presentation::timeline::TimelineView::default(),
            role_view: crate::presentation::role_view::RoleView::default(),
            snapshots,
            recents_stamp: None,
            recent_projects: Vec::new(),
            launcher: LauncherHandle::default(),
            project_lock: ProjectLock::default(),
            extensions: ExtensionDomain::default(),
            jobs: JobDomain::default(),
            scripts: ScriptDomain::default(),
            play: PlayDomain::default(),
            profiler_play_active: false,
            headless_profiler_config: acacia_profiler::ProfilerConfig::default(),
            remote_inspection: RemoteInspectionSession::default(),
            shown_inspection_session: Default::default(),
            previews: PreviewDomain::default(),
            asset_editing: asset_editing::AssetEditing::default(),
            domains: SessionDomains::default(),
            pending_package_refresh_recovery: None,
            package_refresh_recovery_error: None,
            #[cfg(test)]
            package_refresh_commit_marker_fault: false,
            #[cfg(test)]
            package_refresh_commit_marker_sync_fault: false,
            #[cfg(test)]
            package_refresh_retirement_fault: false,
        }
    }
}

/// Failure returned by [`EditorSession::rename_open_project`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenameOpenProjectError {
    #[error("{0}")]
    InvalidName(String),
    #[error("{0}")]
    State(String),
}

impl EditorSession {
    /// The world viewport's current snap settings, defaulting to [`SnapSettings::default`].
    pub fn viewport_snapping(&self) -> acacia_editor_protocol::viewport::SnapSettings {
        self.viewport_snapping.map_or_else(
            acacia_editor_protocol::viewport::SnapSettings::default,
            |(enabled, [move_step, rotate_degrees, scale_step])| acacia_editor_protocol::viewport::SnapSettings {
                enabled,
                move_step,
                rotate_degrees,
                scale_step,
            },
        )
    }

    /// Display name (manifest stem) of the currently open project.
    pub fn project_name(&self) -> &str {
        self.workspace.state.project_name()
    }

    /// Save-data key (`[project].save_name`, or the manifest stem when absent)
    /// currently in effect for the open project.
    pub fn project_save_name(&self) -> String {
        let project_root = std::path::Path::new(self.project_path());
        if !project_root.as_os_str().is_empty()
            && let Ok(manifest) = acacia_project::manifest::ProjectManifest::load(project_root)
        {
            return manifest.project.effective_save_name().to_owned();
        }
        self.workspace.state.project_name().to_owned()
    }

    /// Rename the open project's `<name>.acaprj` manifest without renaming its
    /// folder, recovering any interrupted package refresh first and publishing
    /// the updated snapshot.
    pub fn rename_open_project(
        &mut self,
        new_name: &str,
    ) -> Result<acacia_project::manifest::ProjectRenameResult, RenameOpenProjectError> {
        let project_root = std::path::PathBuf::from(self.project_path());
        if project_root.as_os_str().is_empty() {
            return Err(RenameOpenProjectError::State("No project is open.".into()));
        }
        if let Err(error) = self.recover_package_refresh_route_state(&project_root) {
            self.record_package_refresh_recovery_error(error.clone());
            return Err(RenameOpenProjectError::State(format!(
                "Failed to recover interrupted package refresh: {error}"
            )));
        }
        let result = match acacia_project::manifest::rename_project(&project_root, new_name) {
            Ok(result) => result,
            Err(acacia_project::manifest::ManifestError::InvalidProjectName(err)) => {
                return Err(RenameOpenProjectError::InvalidName(err.to_string()));
            }
            Err(err) => {
                return Err(RenameOpenProjectError::State(format!(
                    "Failed to rename project: {err}"
                )));
            }
        };
        self.apply_project_rename(&result);
        Ok(result)
    }

    pub(crate) fn apply_project_rename(&mut self, result: &acacia_project::manifest::ProjectRenameResult) {
        self.workspace.state.set_project_name(result.new_name.clone());
        self.workspace.state.report_info(
            format!(
                "Renamed project '{}' to '{}' (save data uses '{}').",
                result.old_name, result.new_name, result.save_name
            ),
            "editor",
        );
        self.publish_snapshot();
    }

    pub fn presentation(&self) -> &crate::presentation::EditorPresentation {
        &self.presentation
    }

    pub fn presentation_mut(&mut self) -> &mut crate::presentation::EditorPresentation {
        &mut self.presentation
    }

    /// Enable or disable `1 / PPU` pixel snapping for 2D World View drags,
    /// publishing a fresh snapshot only when the setting changes.
    pub fn set_pixel_snap_2d(&mut self, enabled: bool) {
        if self.presentation.pixel_snap_2d != enabled {
            self.presentation.pixel_snap_2d = enabled;
            self.publish_snapshot();
        }
    }

    /// Show the recent projects of `launcher`'s list, and take projects off
    /// it.
    pub fn with_launcher(mut self, launcher: impl SessionLauncher + 'static) -> Self {
        self.launcher = LauncherHandle::new(launcher);
        self.recents_stamp = None;
        self.reread_recents();
        self
    }

    /// Have the session take the editor lock of each project it opens from
    /// here on through `lock`.
    pub fn set_project_lock(&mut self, lock: ProjectLock) {
        self.project_lock = lock;
    }

    pub fn project_lock(&self) -> &ProjectLock {
        &self.project_lock
    }

    /// The recent projects as the session last read them.
    pub fn recent_projects(&self) -> Vec<RecentProjectEntry> {
        self.recent_projects.clone()
    }

    pub(crate) fn launcher(&self) -> &LauncherHandle {
        &self.launcher
    }

    pub fn set_component_manifest(&mut self, manifest: DescriptorManifest) {
        self.workspace.state.set_component_manifest(manifest.clone());
        self.extensions.set_manifest_fallback(Some(manifest));
    }

    pub fn set_component_manifest_resolver<F>(&mut self, resolver: F)
    where
        F: Fn(&Path) -> Result<DescriptorManifest, Box<dyn std::error::Error + Send + Sync>> + Send + Sync + 'static,
    {
        self.extensions.set_component_manifest_resolver(resolver);
    }

    #[cfg(test)]
    pub(crate) fn inject_package_refresh_commit_marker_fault(&mut self) {
        self.package_refresh_commit_marker_fault = true;
    }

    #[cfg(test)]
    pub(crate) fn take_package_refresh_commit_marker_fault(&mut self) -> bool {
        std::mem::take(&mut self.package_refresh_commit_marker_fault)
    }

    #[cfg(test)]
    pub(crate) fn inject_package_refresh_commit_marker_sync_fault(&mut self) {
        self.package_refresh_commit_marker_sync_fault = true;
    }

    #[cfg(test)]
    pub(crate) fn take_package_refresh_commit_marker_sync_fault(&mut self) -> bool {
        std::mem::take(&mut self.package_refresh_commit_marker_sync_fault)
    }

    #[cfg(test)]
    pub(crate) fn inject_package_refresh_retirement_fault(&mut self) {
        self.package_refresh_retirement_fault = true;
    }

    #[cfg(test)]
    pub(crate) fn take_package_refresh_retirement_fault(&mut self) -> bool {
        std::mem::take(&mut self.package_refresh_retirement_fault)
    }

    pub(crate) fn resolved_component_manifest(
        &self,
        path: &Path,
    ) -> Result<Option<DescriptorManifest>, ComponentManifestRefreshError> {
        self.extensions.resolve_component_manifest(path)
    }

    pub fn activate_tool(&mut self, id: &str) -> EditorCommandResult {
        let hints = vec![EditorRefreshHint::Console, EditorRefreshHint::History];
        match self.workspace.state.activate_tool(id) {
            Ok(()) => EditorCommandResult::succeeded(format!("Activated tool {id}."), "toolbar", hints),
            Err(message) => EditorCommandResult::failed(
                format!("{message}."),
                "toolbar",
                EditorCommandErrorKind::Validation,
                hints,
            ),
        }
    }

    pub fn active_tool(&self) -> &crate::state::ToolId {
        self.workspace.state.active_tool()
    }

    /// See [`EditorState::deactivate_declared_tool`].
    pub fn deactivate_declared_tool(&mut self) -> bool {
        self.workspace.state.deactivate_declared_tool()
    }

    /// See [`EditorState::settle_declared_tool`].
    pub fn settle_declared_tool(&mut self) -> bool {
        self.workspace.state.settle_declared_tool()
    }

    /// Replace the tools editor plugins declare; see
    /// [`EditorState::replace_declared_tools`].
    pub fn replace_declared_tools(&mut self, declared: Vec<crate::state::ToolEntry>) {
        self.workspace.state.replace_declared_tools(declared);
    }

    pub fn log_view(&self) -> &crate::presentation::activity::LogView {
        &self.log_view
    }

    pub fn log_view_mut(&mut self) -> &mut crate::presentation::activity::LogView {
        &mut self.log_view
    }

    pub fn clear_console(&mut self) -> EditorCommandResult {
        self.workspace.state.clear_console();
        self.log_view.console_cleared();
        EditorCommandResult::succeeded("Console cleared.", "console", vec![EditorRefreshHint::Console])
    }

    /// The one project-scoped import service shared by manual editor actions,
    /// host routes, and the shell's background import worker.
    pub fn package_refresh_recovery_pending(&self) -> bool {
        self.pending_package_refresh_recovery.is_some() || self.package_refresh_recovery_error.is_some()
    }

    pub fn project_import_service(&self) -> Result<ProjectImportService, EditorProjectError> {
        if let Some(pending) = self.pending_package_refresh_recovery.as_ref() {
            return Err(EditorProjectError::PackageRefreshRecovery(pending.message()));
        }
        if let Some(error) = self.package_refresh_recovery_error.as_ref() {
            return Err(EditorProjectError::PackageRefreshRecovery(error.clone()));
        }
        self.workspace.import_service().ok_or(EditorProjectError::NoOpenProject)
    }

    fn report_project_error(
        &mut self,
        prefix: &str,
        source: &'static str,
        err: EditorProjectError,
    ) -> EditorCommandResult {
        let kind = project_error_kind(&err);
        let message = format!("{prefix}: {err}");
        let scoped_import_failure = match &err {
            EditorProjectError::Import(failure) => self.record_import_failure_diagnostic(failure),
            _ => false,
        };
        if !scoped_import_failure {
            self.workspace.state.report_error(&message, source);
        }
        let refresh_hints = if scoped_import_failure {
            vec![EditorRefreshHint::Inspector, EditorRefreshHint::Console]
        } else {
            vec![EditorRefreshHint::Console]
        };
        EditorCommandResult::failed(message, source, kind, refresh_hints)
    }
}

/// The command error kind a failed project operation reports.
pub fn project_error_kind(err: &EditorProjectError) -> EditorCommandErrorKind {
    match err {
        EditorProjectError::State(_) | EditorProjectError::EditorLock(_) => EditorCommandErrorKind::State,
        EditorProjectError::AssetRegistry(_)
        | EditorProjectError::Import(_)
        | EditorProjectError::AssetNotFound(_)
        | EditorProjectError::EmptyAssetPath
        | EditorProjectError::InvalidAssetPath(_)
        | EditorProjectError::SourceInScriptCrate(_)
        | EditorProjectError::AssetPathExists(_)
        | EditorProjectError::NotEditableInputAsset(_)
        | EditorProjectError::NotEditableNodeAsset(_)
        | EditorProjectError::NotEditableMaterial(_)
        | EditorProjectError::NotEditableAnimationClip(_)
        | EditorProjectError::NotEditableDataAsset(_)
        | EditorProjectError::PackageEditorDataType { .. }
        | EditorProjectError::NotEditableAsset(_)
        | EditorProjectError::ExternalAssetChange(_)
        | EditorProjectError::InvalidAssetSource { .. }
        | EditorProjectError::TimelineTrackNotFound { .. }
        | EditorProjectError::TimelineClipNotFound { .. }
        | EditorProjectError::AssetEncodeFailed(_) => EditorCommandErrorKind::Asset,
        EditorProjectError::InvalidPath(_)
        | EditorProjectError::EmptyPath
        | EditorProjectError::TileDataNeedsSavedWorld
        | EditorProjectError::InvalidProjectRelativePath(_)
        | EditorProjectError::InvalidScriptName(_)
        | EditorProjectError::ScriptExists(_)
        | EditorProjectError::UnsupportedPrimitive(_)
        | EditorProjectError::UnknownMaterialField { .. }
        | EditorProjectError::InvalidMaterialFieldValue { .. }
        | EditorProjectError::UnknownDataField { .. }
        | EditorProjectError::UnknownDataType(_)
        | EditorProjectError::InvalidDataFieldValue { .. }
        | EditorProjectError::InvalidDataAssetTypeHeader(_)
        | EditorProjectError::UnknownNodeAssetField { .. }
        | EditorProjectError::InvalidNodeAssetFieldValue { .. }
        | EditorProjectError::UnknownImporterSetting { .. }
        | EditorProjectError::InvalidImporterSettingValue { .. }
        | EditorProjectError::UnknownTimelineField(_)
        | EditorProjectError::InvalidTimelineFieldValue { .. }
        | EditorProjectError::InvalidTimelineEdit(_)
        | EditorProjectError::InvalidTweenEdit(_)
        | EditorProjectError::InvalidAnimationClipEdit(_)
        | EditorProjectError::InvalidInputRename(_)
        | EditorProjectError::InvalidSettingFieldKey(_)
        | EditorProjectError::UnknownSettingsCategory(_)
        | EditorProjectError::UnknownSettingsField { .. }
        | EditorProjectError::InvalidSettingsFieldValue { .. }
        | EditorProjectError::EnginePackageDisabled(_)
        | EditorProjectError::EntryProject(_)
        | EditorProjectError::AssetEditNotApplied(_)
        | EditorProjectError::InvalidAssetName(_) => EditorCommandErrorKind::Validation,
        EditorProjectError::EnginePathsUnavailable
        | EditorProjectError::BundledEngineMissing(_)
        | EditorProjectError::EngineDirMissingEngine(_)
        | EditorProjectError::Paths(_)
        | EditorProjectError::DotnetBuildFailed(_)
        | EditorProjectError::RustScriptBuildFailed(_)
        | EditorProjectError::SourceGeneratorBuildFailed(_)
        | EditorProjectError::EngineBuildFailed(_)
        | EditorProjectError::WeaverBuildFailed(_)
        | EditorProjectError::BuildCancelled
        | EditorProjectError::ScriptMetadataFailed(_)
        | EditorProjectError::WeaverUnavailable(_)
        | EditorProjectError::PackageScriptsInvalid(_)
        | EditorProjectError::BehaviorManifestUnavailable(_)
        | EditorProjectError::BehaviorManifestInvalid(_)
        | EditorProjectError::DotnetUnavailable(_)
        | EditorProjectError::ManagedImporters(_) => EditorCommandErrorKind::ExternalTool,
        EditorProjectError::ServerBuildFailed(error) => project_error_kind(error),
        EditorProjectError::IO(_) => EditorCommandErrorKind::IO,
        EditorProjectError::Manifest(_)
        | EditorProjectError::Project(_)
        | EditorProjectError::Ignore(_)
        | EditorProjectError::Node(_)
        | EditorProjectError::PackageRefreshRecovery(_)
        | EditorProjectError::NoOpenProject
        | EditorProjectError::UserSettingsUnavailable(_)
        | EditorProjectError::NoStartupWorld => EditorCommandErrorKind::Project,
    }
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
