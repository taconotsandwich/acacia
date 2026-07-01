use std::path::Path;

use crate::{
    asset_tree::{join_asset_folder, normalize_folder_arg},
    project::{self, EditorProjectError, LoadedProjectInfo},
    state::{EditorPanelSnapshot, EditorState},
};
use acacia_api_desc::DescriptorManifest;
use std::path::PathBuf;

#[cfg(test)]
use crate::state::NodeDimension;

#[cfg(feature = "editor-package-acacia-animation")]
#[path = "service/animation.rs"]
mod animation;
#[path = "service/assets.rs"]
mod assets;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "service/css_assets.rs"]
mod css_assets;
#[path = "service/jobs.rs"]
mod jobs;
#[path = "service/journals.rs"]
mod journals;
#[path = "service/node_assets.rs"]
mod node_assets;
#[path = "service/nodes.rs"]
mod nodes;
#[path = "service/scripts.rs"]
mod scripts;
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
        }
    }

    pub fn is_success(&self) -> bool {
        self.status == EditorCommandStatus::Succeeded
    }
}

#[derive(Debug)]
pub struct EditorService {
    state: EditorState,
    jobs: Vec<EditorJobSnapshot>,
    job_operations: Vec<(EditorJobId, EditorJobOperation)>,
    asset_journal: AssetOperationJournal,
    settings_journal: SettingsOperationJournal,
    next_job_id: u64,
    script_reload_state: ScriptReloadState,
    script_change_policy: ScriptChangePolicy,
    script_reload_lock_count: u32,
}

impl Default for EditorService {
    fn default() -> Self {
        Self {
            state: EditorState::default(),
            jobs: Vec::new(),
            job_operations: Vec::new(),
            asset_journal: AssetOperationJournal::default(),
            settings_journal: SettingsOperationJournal::default(),
            next_job_id: 1,
            script_reload_state: ScriptReloadState::Idle,
            script_change_policy: ScriptChangePolicy::ReloadAndContinue,
            script_reload_lock_count: 0,
        }
    }
}

impl EditorService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_state(state: EditorState) -> Self {
        Self {
            state,
            ..Self::default()
        }
    }

    /// Install the project-settings schemas the inspector renders when the
    /// project-settings target is active, one per registered settings provider.
    /// editor-core stays decoupled from the provider crates: the *shell* builds
    /// this list from the engine's `SettingsRegistry` (each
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
        self.state.set_settings_categories(categories);
        self
    }

    /// Replace the injected project-settings schemas in place. See
    /// [`Self::with_settings_categories`] for the builder form and the shape of
    /// the list.
    pub fn set_settings_categories(
        &mut self,
        categories: Vec<crate::settings_fields::SettingsCategory>,
    ) {
        self.state.set_settings_categories(categories);
    }

    pub fn open_project(
        path: impl AsRef<Path>,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let project = project::open_project_into_state(&mut state, path)?;
        Ok((Self::from_state(state), project))
    }

    pub fn create_project(
        path: impl AsRef<Path>,
        template: project::ProjectTemplate,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let project = project::create_project_into_state(&mut state, path, template)?;
        Ok((Self::from_state(state), project))
    }

    pub fn snapshot(&self) -> EditorPanelSnapshot {
        let mut snapshot = self.state.snapshot();
        // The state snapshot defaults `jobs` empty; the service owns the queue, so
        // override it here. The shell's Jobs refresh hint reads this to feed the
        // Tasks panel without poking the private job list directly.
        snapshot.jobs = self.jobs.clone();
        snapshot.script_reload_state = self.script_reload_state;
        snapshot.script_change_policy = self.script_change_policy;
        // The Timeline and Animation panels bind against different selected
        // `.acaciadata` types. Parse them here (the service can reach project
        // source files) so the panel sinks read strict context data straight off
        // the snapshot.
        #[cfg(feature = "editor-package-acacia-timeline")]
        {
            snapshot.timeline_panel = project::selected_timeline_view(&self.state);
        }
        #[cfg(feature = "editor-package-acacia-animation")]
        {
            snapshot.animation_panel = project::selected_animation_view(&self.state);
        }
        snapshot
    }

    pub fn component_manifest(&self) -> Option<&DescriptorManifest> {
        self.state.component_manifest()
    }

    /// Absolute path of the open project, or `""` when none is open.
    pub fn project_path(&self) -> &str {
        self.state.project_path()
    }

    /// Whether a world document is currently loaded (and therefore playable).
    pub fn has_world(&self) -> bool {
        self.state.world_document_path().is_some()
    }

    pub fn world_document_id(&self) -> Option<&str> {
        self.state.world_document_path()
    }

    pub fn world_document_path(&self) -> Option<&str> {
        self.state.world_document_path()
    }

    pub fn world_document_name(&self) -> Option<&str> {
        self.state.world_document_name()
    }

    /// Resolve the nearest frameable node for a Frame-Selected request on `id`.
    /// Delegates to [`EditorState::frameable_node_id`]: a dimensional node frames
    /// itself; a general node resolves to its nearest dimensional ancestor, or
    /// `None` when there is none (the viewport then no-ops with a status).
    pub fn frameable_node_id(&self, id: &str) -> Option<String> {
        self.state.frameable_node_id(id)
    }

    /// Serialize the current authoring world (including unsaved edits) to a
    /// [`NodeFile`] so a play backend can load the live state, not just what is
    /// on disk.
    pub fn to_node_file(&self) -> Result<acacia_node::NodeFile, crate::state::EditorStateError> {
        self.state.to_node_file()
    }

    /// Append a console entry (e.g. a forwarded play-session log line).
    pub fn push_console_entry(&mut self, entry: crate::state::ConsoleEntry) {
        self.state.push_console_entry(entry);
    }

    pub fn select_node(&mut self, id: &str) -> EditorCommandResult {
        self.state.select_node(id);
        EditorCommandResult::succeeded(
            "Node selection updated.",
            "editor",
            vec![
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Select multiple nodes at once (the first becomes the active node).
    pub fn select_nodes(&mut self, ids: &[String]) -> EditorCommandResult {
        self.state.select_nodes(ids);
        EditorCommandResult::succeeded(
            "Node selection updated.",
            "editor",
            vec![
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn select_asset(&mut self, id: &str) -> EditorCommandResult {
        self.state.select_asset(id);
        EditorCommandResult::succeeded(
            "Asset selection updated.",
            "editor",
            vec![
                EditorRefreshHint::Assets,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Switch the Inspector to the project-settings target so it renders the
    /// schema-driven settings sections instead of a node or asset. The shell
    /// invokes this from a "Project Settings" entry; selecting a node or asset
    /// afterwards restores the normal inspector.
    pub fn select_project_settings(&mut self) -> EditorCommandResult {
        self.state.select_project_settings();
        EditorCommandResult::succeeded(
            "Project settings selected.",
            "editor",
            vec![
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn set_asset_browser_folder(&mut self, folder: &str) -> EditorCommandResult {
        self.state.set_asset_browser_folder(folder);
        EditorCommandResult::succeeded(
            "Asset browser folder updated.",
            "editor",
            vec![EditorRefreshHint::Assets],
        )
    }

    pub fn clear_selection(&mut self) -> EditorCommandResult {
        self.state.clear_selection();
        EditorCommandResult::succeeded(
            "Selection cleared.",
            "editor",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Assets,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Edit one project-settings field, identified by the qualified `field_key`
    /// (`<category>/<field>`, optionally suffixed `[i]` for an indexed CSV slot)
    /// the inspector row reports. The value is validated and clamped against the
    /// category's schema, the `ProjectSettings/<category>.acaciadata` TOML is
    /// rewritten in place (preserving unrelated keys), and the edit is journaled
    /// so undo restores the prior bytes (or deletes a file the edit created).
    pub fn set_project_setting(&mut self, field_key: &str, value: &str) -> EditorCommandResult {
        match project::set_project_setting_journaled(&mut self.state, field_key, value) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.settings_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited setting {field_key}."),
                        "settings",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Setting {field_key} already has that value."),
                        "settings",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Setting edit failed", "settings", err),
        }
    }

    pub fn open_selected_asset(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if let Some(asset) = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.selected_asset_id)
        {
            self.state
                .report_info(format!("Selected asset path: {}", asset.path), "assets");
            return EditorCommandResult::succeeded(
                format!("Selected asset path: {}", asset.path),
                "assets",
                vec![EditorRefreshHint::Console],
            );
        }
        EditorCommandResult::no_op(
            "No asset selected.",
            "assets",
            vec![EditorRefreshHint::Console],
        )
    }

    pub fn create_script_asset(&mut self, script_name: &str) -> EditorCommandResult {
        let result = project::create_project_script_asset(&mut self.state, script_name);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Created C# script {script_name}."),
                "scripting",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Script create failed", "scripting", err),
        }
    }

    pub fn create_primitive_mesh(
        &mut self,
        shape: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<String>) {
        match project::create_primitive_mesh_asset(&mut self.state, shape, name) {
            Ok((path, id)) => (
                EditorCommandResult::succeeded(
                    format!("Created {shape} mesh asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(id.to_string()),
            ),
            Err(err) => (
                self.report_project_error("Primitive create failed", "assets", err),
                None,
            ),
        }
    }

    pub fn create_material(
        &mut self,
        name: &str,
        base_color: [f32; 4],
    ) -> (EditorCommandResult, Option<String>) {
        match project::create_material_asset(&mut self.state, name, base_color) {
            Ok((path, id)) => (
                EditorCommandResult::succeeded(
                    format!("Created material asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(id.to_string()),
            ),
            Err(err) => (
                self.report_project_error("Material create failed", "assets", err),
                None,
            ),
        }
    }

    /// Create a data asset of the harvested type `type_name` at `assets/data/<name>`
    /// and return the new asset's id. Mirrors [`Self::create_material`]: the project
    /// layer validates the type against the built schema and rolls the file back on
    /// import failure.
    pub fn create_data_asset(
        &mut self,
        type_name: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<String>) {
        match project::create_data_asset(&mut self.state, type_name, name) {
            Ok((path, id)) => (
                EditorCommandResult::succeeded(
                    format!("Created data asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(id.to_string()),
            ),
            Err(err) => (
                self.report_project_error("Data asset create failed", "assets", err),
                None,
            ),
        }
    }

    /// Build a runnable player (game) for the open project via the `acacia build`
    /// pipeline. Returns the command result plus the build output summary line
    /// (carrying the output directory) for callers that want it as a value.
    pub fn build_player(
        &mut self,
        options: project::PlayerBuildOptions,
    ) -> (EditorCommandResult, Option<String>) {
        match project::build_project_player(&self.state, &options) {
            Ok(summary) => (
                EditorCommandResult::succeeded(
                    format!("Player built. {summary}"),
                    "build",
                    vec![EditorRefreshHint::Console],
                ),
                Some(summary),
            ),
            Err(err) => (
                self.report_project_error("Player build failed", "build", err),
                None,
            ),
        }
    }

    /// Save the subtree rooted at `node_id` as a reusable node asset `.acacia`
    /// under `assets/node-assets/`. Returns the command result plus the new
    /// asset's project-relative path.
    pub fn create_node_asset(
        &mut self,
        node_id: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let node_asset = match self.state.subtree_node_file(node_id, name) {
            Ok(node_asset) => node_asset,
            Err(err) => {
                let message = format!("Create node asset failed: {err}");
                self.state.report_error(&message, "assets");
                return (
                    EditorCommandResult::failed(
                        message,
                        "assets",
                        EditorCommandErrorKind::Validation,
                        vec![EditorRefreshHint::Console],
                    ),
                    None,
                );
            }
        };
        match project::write_node_asset(&mut self.state, name, &node_asset) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created node asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create node asset failed", "assets", err),
                None,
            ),
        }
    }

    /// Create an asset folder named `name` under the project-relative `parent`
    /// folder, creating intermediate folders as needed. The resolved folder is
    /// the normalized join of `parent` and `name` (no `assets/` prefix). Returns
    /// the command result; the folder path is carried in the message.
    pub fn create_asset_folder(&mut self, parent: &str, name: &str) -> EditorCommandResult {
        let folder = normalize_folder_arg(&join_asset_folder(parent, name));
        let folder_path = match self.resolve_asset_folder_path(&folder) {
            Ok(path) => path,
            Err(result) => return result,
        };
        match std::fs::create_dir_all(&folder_path) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Created asset folder {folder}."),
                "assets",
                vec![EditorRefreshHint::Assets],
            ),
            Err(err) => EditorCommandResult::failed(
                format!("Create asset folder failed: {err}"),
                "assets",
                EditorCommandErrorKind::Io,
                Vec::new(),
            ),
        }
    }

    /// Resolve a normalized project-relative asset `folder` (no `assets/`
    /// prefix) to an absolute filesystem path under the open project's `assets/`
    /// directory. Rejects empty folders, missing projects, and `.`/`..`
    /// segments, mirroring the headless `EditorAssets.CreateFolder` route.
    fn resolve_asset_folder_path(&self, folder: &str) -> Result<PathBuf, EditorCommandResult> {
        if folder.is_empty() {
            return Err(EditorCommandResult::failed(
                "Asset folder path cannot be empty.",
                "assets",
                EditorCommandErrorKind::Validation,
                Vec::new(),
            ));
        }
        let project_path = self.state.project_path();
        if project_path.is_empty() {
            return Err(EditorCommandResult::failed(
                "No project is open.",
                "assets",
                EditorCommandErrorKind::Project,
                Vec::new(),
            ));
        }
        if folder
            .split('/')
            .any(|part| !part.is_empty() && (part == "." || part == ".."))
        {
            return Err(EditorCommandResult::failed(
                format!("Invalid asset folder path '{folder}'."),
                "assets",
                EditorCommandErrorKind::Validation,
                Vec::new(),
            ));
        }
        Ok(PathBuf::from(project_path).join("assets").join(folder))
    }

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
        | EditorProjectError::InvalidAssetName(_) => EditorCommandErrorKind::Validation,
        EditorProjectError::EnginePathsUnavailable
        | EditorProjectError::DotnetBuildFailed(_)
        | EditorProjectError::SourceGeneratorBuildFailed(_)
        | EditorProjectError::EngineBuildFailed(_)
        | EditorProjectError::BuildCancelled
        | EditorProjectError::FieldScannerFailed(_)
        | EditorProjectError::FieldScannerUnavailable(_)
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
