use std::path::Path;

use acacia_api_manifest::DescriptorManifest;
use acacia_import::ProjectImportService;

use crate::{
    project::{self, EditorProjectError},
    recent::{
        LauncherProjectResult, LauncherService, LauncherServiceError, RecentProjectEntry,
        RecentProjectStatus,
    },
    state::SnapshotHandle,
};

#[cfg(test)]
use crate::state::{EditorState, NodeDimension};

#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "session/animation.rs"]
mod animation;
mod asset_browser;
#[path = "session/asset_bytes.rs"]
mod asset_bytes;
mod asset_imports;
#[path = "session/assets.rs"]
mod assets;
pub use asset_browser::AssetCreation;
pub use component_editor_guis::{
    ComponentEditorGui, ComponentEditorSection, DefaultFields, DrawnField,
};
pub use component_editors::{
    ComponentEditorHook, ComponentEditorHooks, ComponentEditorOutcome, ComponentEditorRefusal,
    ComponentEditorTarget, ComponentFieldEdit, ComponentFrameBounds,
};
#[path = "session/build.rs"]
mod build;
#[path = "session/component_editor_guis.rs"]
mod component_editor_guis;
#[path = "session/component_editors.rs"]
mod component_editors;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "session/css_assets.rs"]
mod css_assets;
mod edit_context;
#[path = "session/extensions.rs"]
mod extensions;
#[path = "session/file_facts.rs"]
mod file_facts;
mod game_view;
#[cfg(feature = "editor-package-acacia-graph")]
#[path = "session/graphs.rs"]
mod graphs;
mod hierarchy_view;
#[path = "session/import_diagnostics.rs"]
mod import_diagnostics;
#[path = "session/input_assets.rs"]
mod input_assets;
#[path = "session/jobs.rs"]
mod jobs;
#[path = "session/node_assets.rs"]
mod node_assets;
#[path = "session/nodes.rs"]
mod nodes;
#[path = "session/play/mod.rs"]
mod play;
mod preview_sessions;
#[path = "session/project_context.rs"]
mod project_context;
#[path = "session/query_facts.rs"]
mod query_facts;
mod rename;
#[path = "session/scripts.rs"]
mod scripts;
#[path = "session/selection.rs"]
mod selection;
mod selection_gestures;
#[path = "session/settings.rs"]
mod settings;
#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "session/timeline.rs"]
mod timeline;
mod tree_drag;
#[cfg(feature = "editor-package-acacia-tweening")]
mod tween;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "session/ui_documents.rs"]
mod ui_documents;
mod undo_commands;
#[path = "session/undo_scopes.rs"]
mod undo_scopes;
#[path = "session/workspace.rs"]
mod workspace;
mod world_actions;
#[path = "session/worlds.rs"]
mod worlds;
pub use world_actions::WorldAssetTarget;

#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
pub use animation::{
    AnimationInspection, AnimationInspectionError, AnimationInspectionSource, InspectedAnimator,
    InspectedSprite,
};
pub use edit_context::EditContext;
use extensions::ExtensionDomain;
#[cfg(feature = "editor-package-acacia-graph")]
use graphs::GraphDomain;
#[cfg(feature = "editor-package-acacia-graph")]
pub use graphs::{GraphChoiceRequest, GraphConnectionProposal, GraphSchemaHooks};
use jobs::JobDomain;
pub use jobs::{
    EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobSnapshot,
    EditorJobStatus,
};
use play::PlayDomain;
pub use play::{
    ExportedFrameSlots, FrameSlotExporter, PlayFrame, PlayStatus, SlotTextures,
    overlay_live_transforms,
};
use preview_sessions::PreviewDomain;
pub use preview_sessions::{
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewOwner, PreviewOwnerId, PreviewPrompt,
    PreviewSubject, UnsavedPreview,
};
pub use project_context::ProjectReplacementError;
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
    Io,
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

    pub fn no_op(
        message: impl Into<String>,
        source: impl Into<String>,
        refresh_hints: Vec<EditorRefreshHint>,
    ) -> Self {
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
    workspace: WorkspaceDomain,
    snapshots: SnapshotHandle,
    /// What the recents file stamped as when the session last read it, and
    /// the recents it held, so a snapshot reads no file and the recents are
    /// read again only once the file changed.
    recents_stamp: Option<crate::file_stamp::FileStamp>,
    recent_projects: Vec<RecentProjectEntry>,
    launcher: LauncherService,
    extensions: ExtensionDomain,
    #[cfg(feature = "editor-package-acacia-graph")]
    graph: GraphDomain,
    jobs: JobDomain,
    scripts: ScriptDomain,
    play: PlayDomain,
    previews: PreviewDomain,
    #[cfg(feature = "editor-package-acacia-tweening")]
    tween_preview_bindings: tween::preview::PreviewBindings,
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
        let workspace = WorkspaceDomain::default();
        let snapshots = SnapshotHandle::new(workspace.state.snapshot());
        let mut session = Self {
            workspace,
            presentation: crate::presentation::EditorPresentation::default(),
            viewport_snapping: None,
            log_view: crate::presentation::activity::LogView::default(),
            animation_view: crate::presentation::animation::AnimationView::default(),
            timeline_view: crate::presentation::timeline::TimelineView::default(),
            snapshots,
            recents_stamp: None,
            recent_projects: Vec::new(),
            launcher: LauncherService::new(),
            extensions: ExtensionDomain::default(),
            #[cfg(feature = "editor-package-acacia-graph")]
            graph: GraphDomain::default(),
            jobs: JobDomain::default(),
            scripts: ScriptDomain::default(),
            play: PlayDomain::default(),
            previews: PreviewDomain::default(),
            #[cfg(feature = "editor-package-acacia-tweening")]
            tween_preview_bindings: Default::default(),
            pending_package_refresh_recovery: None,
            package_refresh_recovery_error: None,
            #[cfg(test)]
            package_refresh_commit_marker_fault: false,
            #[cfg(test)]
            package_refresh_commit_marker_sync_fault: false,
            #[cfg(test)]
            package_refresh_retirement_fault: false,
        };
        session.reread_recents();
        session
    }
}

impl EditorSession {
    pub fn presentation(&self) -> &crate::presentation::EditorPresentation {
        &self.presentation
    }

    pub fn presentation_mut(&mut self) -> &mut crate::presentation::EditorPresentation {
        &mut self.presentation
    }

    pub fn with_launcher(mut self, launcher: LauncherService) -> Self {
        self.launcher = launcher;
        self.recents_stamp = None;
        self.reread_recents();
        self
    }

    /// The recent projects as the session last read them.
    pub fn recent_projects(&self) -> Vec<RecentProjectEntry> {
        self.recent_projects.clone()
    }

    pub fn validate_recent_project(&self, path: impl AsRef<Path>) -> RecentProjectStatus {
        self.launcher.validate_project_path(path)
    }

    pub fn open_project_for_new_window(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(|launcher| launcher.open_project(path))
    }

    pub fn create_project_for_new_window(
        &mut self,
        path: impl AsRef<Path>,
        template_id: Option<String>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(|launcher| launcher.create_project(path, template_id))
    }

    pub fn register_existing_project(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(|launcher| launcher.register_existing_project(path))
    }

    pub(crate) fn record_opened_project(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(|launcher| launcher.record_opened_project(path))
    }

    pub(crate) fn record_created_project(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(|launcher| launcher.record_created_project(path))
    }

    pub fn prune_recent_projects(&mut self) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(LauncherService::prune_unavailable_recent_projects)
    }

    pub fn clear_recent_projects(&mut self) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(LauncherService::clear_recent_projects)
    }

    pub fn remove_recent_project(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<LauncherProjectResult, LauncherServiceError> {
        self.write_recents(|launcher| launcher.remove_recent_project(path))
    }

    pub fn set_component_manifest(&mut self, manifest: DescriptorManifest) {
        self.workspace
            .state
            .set_component_manifest(manifest.clone());
        self.extensions.set_manifest_fallback(Some(manifest));
    }

    pub fn set_component_manifest_resolver(
        &mut self,
        resolver: fn(&Path) -> Result<DescriptorManifest, String>,
    ) {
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
    ) -> Result<Option<DescriptorManifest>, String> {
        self.extensions.resolve_component_manifest(path)
    }

    pub fn activate_tool(&mut self, id: &str) -> EditorCommandResult {
        let hints = vec![EditorRefreshHint::Console, EditorRefreshHint::History];
        match self.workspace.state.activate_tool(id) {
            Ok(()) => {
                EditorCommandResult::succeeded(format!("Activated tool {id}."), "toolbar", hints)
            }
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
        self.log_view.clear_selection();
        EditorCommandResult::succeeded(
            "Console cleared.",
            "console",
            vec![EditorRefreshHint::Console],
        )
    }

    /// The one project-scoped import service shared by manual editor actions,
    /// host routes, and the shell's background import worker.
    pub fn package_refresh_recovery_pending(&self) -> bool {
        self.pending_package_refresh_recovery.is_some()
            || self.package_refresh_recovery_error.is_some()
    }

    pub fn project_import_service(&self) -> Result<ProjectImportService, EditorProjectError> {
        if let Some(pending) = self.pending_package_refresh_recovery.as_ref() {
            return Err(EditorProjectError::PackageRefreshRecovery(
                pending.message(),
            ));
        }
        if let Some(error) = self.package_refresh_recovery_error.as_ref() {
            return Err(EditorProjectError::PackageRefreshRecovery(error.clone()));
        }
        self.workspace
            .import_service()
            .ok_or(EditorProjectError::NoOpenProject)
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

fn project_error_kind(err: &EditorProjectError) -> EditorCommandErrorKind {
    match err {
        EditorProjectError::State(_) => EditorCommandErrorKind::State,
        EditorProjectError::AssetRegistry(_)
        | EditorProjectError::Import(_)
        | EditorProjectError::AssetNotFound(_)
        | EditorProjectError::EmptyAssetPath
        | EditorProjectError::InvalidAssetPath(_)
        | EditorProjectError::SourceInScriptCrate(_)
        | EditorProjectError::AssetPathExists(_)
        | EditorProjectError::NotEditableUiDocument(_)
        | EditorProjectError::NotEditableCssStylesheet(_)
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
        | EditorProjectError::UiDocument(_)
        | EditorProjectError::InvalidUiStylesheetHref { .. }
        | EditorProjectError::UiStylesheetNotFound { .. }
        | EditorProjectError::EnginePackageDisabled(_)
        | EditorProjectError::EntryProject(_)
        | EditorProjectError::InvalidAssetName(_) => EditorCommandErrorKind::Validation,
        EditorProjectError::EnginePathsUnavailable
        | EditorProjectError::BundledEngineMissing(_)
        | EditorProjectError::DotnetBuildFailed(_)
        | EditorProjectError::RustEditorBuildFailed(_)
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
        | EditorProjectError::ManagedImporters(_)
        | EditorProjectError::PlayerBuildFailed(_)
        | EditorProjectError::PlayerBuildUnavailable(_) => EditorCommandErrorKind::ExternalTool,
        EditorProjectError::Io(_) => EditorCommandErrorKind::Io,
        EditorProjectError::Manifest(_)
        | EditorProjectError::Project(_)
        | EditorProjectError::Node(_)
        | EditorProjectError::PackageRefreshRecovery(_)
        | EditorProjectError::NoOpenProject
        | EditorProjectError::UserSettingsUnavailable(_)
        | EditorProjectError::NoStartupWorld => EditorCommandErrorKind::Project,
    }
}

fn merge_refresh_hints(target: &mut Vec<EditorRefreshHint>, source: Vec<EditorRefreshHint>) {
    for hint in source {
        if !target.contains(&hint) {
            target.push(hint);
        }
    }
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
