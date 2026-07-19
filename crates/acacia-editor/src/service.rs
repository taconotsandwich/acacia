use std::sync::{Arc, Mutex};

use crate::{
    project::{self, EditorProjectError},
    state::EditorState,
};

#[cfg(test)]
use crate::state::NodeDimension;
#[cfg(test)]
use acacia_api_manifest::DescriptorManifest;

#[cfg(feature = "editor-package-acacia-animation")]
#[path = "service/animation.rs"]
mod animation;
#[path = "service/assets.rs"]
mod assets;
#[path = "service/build.rs"]
mod build;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "service/css_assets.rs"]
mod css_assets;
#[cfg(feature = "editor-package-acacia-graph")]
#[path = "service/graphs.rs"]
mod graphs;
#[path = "service/jobs.rs"]
mod jobs;
#[path = "service/journals.rs"]
mod journals;
#[path = "service/node_assets.rs"]
mod node_assets;
#[path = "service/nodes.rs"]
mod nodes;
#[path = "service/project_context.rs"]
mod project_context;
#[path = "service/scripts.rs"]
mod scripts;
#[path = "service/selection.rs"]
mod selection;
#[path = "service/settings.rs"]
mod settings;
#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "service/timeline.rs"]
mod timeline;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "service/ui_documents.rs"]
mod ui_documents;
#[path = "service/worlds.rs"]
mod worlds;

pub use jobs::{
    EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobSnapshot,
    EditorJobStatus,
};
use journals::{AssetOperationJournal, SettingsOperationJournal};
pub use scripts::{ScriptChangePolicy, ScriptReloadState};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorCommandStatus {
    Succeeded,
    Failed,
    NoOp,
}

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
    pub history_replay: Option<crate::EditorHistoryReplay>,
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
        self.history_replay = replay;
        self
    }
}

#[derive(Debug)]
pub struct EditorService {
    state: EditorState,
    #[cfg(feature = "editor-package-acacia-graph")]
    graph_session: Option<crate::graph_authoring::GraphEditorSession>,
    /// The editor-internal Graph clipboard: the last copied/cut selection, held
    /// as a domain-agnostic fragment ready to be pasted back through a
    /// `PasteFragment` command. Service-owned only; the OS clipboard sync is
    /// deliberately deferred, so this is the single source of truth for
    /// [`has_graph_clipboard`](Self::has_graph_clipboard) and paste.
    #[cfg(feature = "editor-package-acacia-graph")]
    graph_clipboard: Option<acacia_graph::GraphFragment>,
    jobs: Vec<EditorJobSnapshot>,
    job_operations: Vec<(EditorJobId, EditorJobOperation)>,
    asset_journal: AssetOperationJournal,
    settings_journal: SettingsOperationJournal,
    next_job_id: u64,
    script_reload_state: ScriptReloadState,
    script_change_policy: ScriptChangePolicy,
    script_reload_lock_count: u32,
    /// Serializes the registry read-modify-write cycle of asset imports. The
    /// manual import commands ([`import_asset_with_options`](Self::import_asset_with_options),
    /// [`reimport_asset`](Self::reimport_asset),
    /// [`reimport_stale_assets`](Self::reimport_stale_assets)) run on the UI
    /// thread; the editor shell's background auto-import worker runs the same
    /// `assets.registry` cycle off-thread. Both take this lock, closing a latent
    /// last-writer-wins race on the registry/manifest files. The shell obtains
    /// the shared handle via [`import_lock`](Self::import_lock).
    import_lock: Arc<Mutex<()>>,
}

impl Default for EditorService {
    fn default() -> Self {
        Self {
            state: EditorState::default(),
            #[cfg(feature = "editor-package-acacia-graph")]
            graph_session: None,
            #[cfg(feature = "editor-package-acacia-graph")]
            graph_clipboard: None,
            jobs: Vec::new(),
            job_operations: Vec::new(),
            asset_journal: AssetOperationJournal::default(),
            settings_journal: SettingsOperationJournal::default(),
            next_job_id: 1,
            script_reload_state: ScriptReloadState::Idle,
            script_change_policy: ScriptChangePolicy::ReloadAndContinue,
            script_reload_lock_count: 0,
            import_lock: Arc::new(Mutex::new(())),
        }
    }
}

impl EditorService {
    pub fn activate_tool(&mut self, id: &str) -> EditorCommandResult {
        self.state.activate_tool(id);
        EditorCommandResult::succeeded(
            format!("Activated tool {id}."),
            "toolbar",
            vec![EditorRefreshHint::Console, EditorRefreshHint::History],
        )
    }

    pub fn clear_console(&mut self) -> EditorCommandResult {
        self.state.clear_console();
        EditorCommandResult::succeeded(
            "Console cleared.",
            "console",
            vec![EditorRefreshHint::Console],
        )
    }

    /// The shared handle to the asset-import serialization lock. The editor
    /// shell hands a clone to its background auto-import worker so the worker's
    /// off-thread registry cycle serializes against this service's UI-thread
    /// manual imports. See the [`import_lock`](Self::import_lock) field.
    pub fn import_lock(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.import_lock)
    }

    fn report_project_error(
        &mut self,
        prefix: &str,
        source: &'static str,
        err: EditorProjectError,
    ) -> EditorCommandResult {
        let kind = project_error_kind(&err);
        let message = format!("{prefix}: {err}");
        self.state.report_error(&message, source);
        EditorCommandResult::failed(message, source, kind, vec![EditorRefreshHint::Console])
    }
}

fn project_error_kind(err: &EditorProjectError) -> EditorCommandErrorKind {
    match err {
        EditorProjectError::State(_) => EditorCommandErrorKind::State,
        EditorProjectError::AssetRegistry(_)
        | EditorProjectError::AssetNotFound(_)
        | EditorProjectError::EmptyAssetPath
        | EditorProjectError::InvalidAssetPath(_)
        | EditorProjectError::AssetPathExists(_)
        | EditorProjectError::NotEditableUiDocument(_)
        | EditorProjectError::NotEditableCssStylesheet(_)
        | EditorProjectError::NotEditableNodeAsset(_)
        | EditorProjectError::NotEditableMaterial(_)
        | EditorProjectError::NotEditableAnimationClip(_)
        | EditorProjectError::NotEditableDataAsset(_)
        | EditorProjectError::NotEditableAsset(_)
        | EditorProjectError::TimelineTrackNotFound { .. }
        | EditorProjectError::TimelineClipNotFound { .. }
        | EditorProjectError::AssetEncodeFailed(_) => EditorCommandErrorKind::Asset,
        EditorProjectError::InvalidPath(_)
        | EditorProjectError::EmptyPath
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
        | EditorProjectError::UnknownImportField { .. }
        | EditorProjectError::InvalidImportFieldValue { .. }
        | EditorProjectError::UnknownTimelineField(_)
        | EditorProjectError::InvalidTimelineFieldValue { .. }
        | EditorProjectError::InvalidTimelineEdit(_)
        | EditorProjectError::InvalidAnimationClipEdit(_)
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
        | EditorProjectError::DotnetBuildFailed(_)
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
        | EditorProjectError::PlayerBuildFailed(_)
        | EditorProjectError::PlayerBuildUnavailable(_) => EditorCommandErrorKind::ExternalTool,
        EditorProjectError::Io(_) => EditorCommandErrorKind::Io,
        EditorProjectError::Manifest(_)
        | EditorProjectError::Project(_)
        | EditorProjectError::Node(_)
        | EditorProjectError::NoOpenProject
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
#[path = "service/tests.rs"]
mod tests;
