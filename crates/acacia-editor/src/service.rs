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

#[path = "service/assets.rs"]
mod assets;
#[path = "service/jobs.rs"]
mod jobs;
#[path = "service/journals.rs"]
mod journals;
#[path = "service/nodes.rs"]
mod nodes;
#[path = "service/scripts.rs"]
mod scripts;
#[path = "service/timeline.rs"]
mod timeline;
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
        snapshot.timeline_panel = project::selected_timeline_view(&self.state);
        snapshot.animation_panel = project::selected_animation_view(&self.state);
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
mod tests {
    use super::*;
    use crate::state::Node;
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
        DescriptorKey, FieldDescriptor, FieldType,
    };

    fn audio_listener_service() -> (EditorService, String) {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
            "AudioListener",
            "Audio Listener",
            ComponentCategory::Audio,
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        descriptor
            .fields
            .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor);

        let node_id = uuid::Uuid::new_v4().to_string();
        let mut node = Node::new(node_id.clone(), "Audio Core");
        let mut listener = toml::Table::new();
        listener.insert("volume".to_string(), toml::Value::Float(1.0));
        node.components
            .insert("AudioListener".to_string(), toml::Value::Table(listener));

        let mut state = EditorState::default();
        state.set_component_manifest(manifest);
        state.set_nodes(vec![node]);

        let mut service = EditorService::from_state(state);
        service.select_node(&node_id);
        (service, node_id)
    }

    #[test]
    fn service_edits_component_field_and_reports_inspector_refresh() {
        let (mut service, _) = audio_listener_service();

        let result = service.set_selected_node_component_field("AudioListener", "volume", "0.5");

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        let volume = service
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.group == "Audio Listener" && field.name == "Volume")
            .unwrap()
            .value;
        assert_eq!(volume, "0.5");
    }

    #[test]
    fn service_reports_failed_component_edit() {
        let (mut service, _) = audio_listener_service();

        let result = service.set_selected_node_component_field("AudioListener", "volume", "abc");

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        assert!(service
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.starts_with("Component edit blocked:")));
    }

    fn transform_service() -> (EditorService, String) {
        let node_id = uuid::Uuid::new_v4().to_string();
        let node = Node::new(node_id.clone(), "Player");

        let mut state = EditorState::default();
        state.set_nodes(vec![node]);

        let mut service = EditorService::from_state(state);
        service.select_node(&node_id);
        (service, node_id)
    }

    #[test]
    fn service_edits_transform_field_and_supports_undo() {
        let (mut service, _) = transform_service();

        let result = service.set_selected_node_transform_field("position", "1, 2, 3");

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
        let position = service
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.group == "Transform3D" && field.name == "Position")
            .unwrap()
            .value;
        assert_eq!(position, "1.000, 2.000, 3.000");

        // The edit is undoable: rewinding restores the original transform.
        assert!(service.snapshot().can_undo);
        service.undo();
        let restored = service
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.group == "Transform3D" && field.name == "Position")
            .unwrap()
            .value;
        assert_eq!(restored, "0.000, 0.000, 0.000");
    }

    #[test]
    fn service_reports_failed_transform_edit() {
        let (mut service, _) = transform_service();

        let result = service.set_selected_node_transform_field("scale", "1, nope, 3");

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        // The invalid edit must not mutate the node.
        let scale = service
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.group == "Transform3D" && field.name == "Scale")
            .unwrap()
            .value;
        assert_eq!(scale, "1.000, 1.000, 1.000");
        assert!(service
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.starts_with("Transform edit blocked:")));
    }

    #[test]
    fn service_clear_selection_drops_active_node_and_refreshes() {
        let (mut service, node_id) = transform_service();
        assert_eq!(service.snapshot().selected_node_id, node_id);

        let result = service.clear_selection();

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(service.snapshot().selected_node_id.is_empty());
        // The Escape shortcut routes through this, so it must repaint the world,
        // assets, and inspector surfaces that show the (now empty) selection.
        assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
    }

    #[test]
    fn service_runs_queued_noop_jobs() {
        let mut service = EditorService::new();
        let job_id = service.enqueue_job_request(EditorJobRequest::new(
            EditorJobKind::Custom("noop".to_string()),
            "No-op",
        ));

        let result = service.run_next_job();

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert_eq!(service.jobs()[0].id, job_id);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
        assert_eq!(service.jobs()[0].progress_percent, 100);
    }

    #[test]
    fn service_run_job_executes_save_world_operation() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let root_id = service.snapshot().nodes[0].id.clone();
        service.select_node(&root_id);
        service.rename_selected_node("Player");
        let job_id = service.enqueue_job_request(
            EditorJobRequest::new(EditorJobKind::SaveWorld, "Save world")
                .with_operation(EditorJobOperation::SaveWorld),
        );

        let result = service.run_job(job_id);

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Jobs));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
        assert!(!service.snapshot().is_world_dirty);

        let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
        assert_eq!(reopened.snapshot().nodes[0].name, "Player");
    }

    #[test]
    fn service_run_job_reports_operation_failures() {
        let mut service = EditorService::new();
        let job_id = service.enqueue_job_request(
            EditorJobRequest::new(EditorJobKind::SaveWorld, "Save world")
                .with_operation(EditorJobOperation::SaveWorld),
        );

        let result = service.run_job(job_id);

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Failed);
        assert_eq!(
            service.jobs()[0].error_kind,
            Some(EditorCommandErrorKind::Project)
        );
    }

    #[test]
    fn service_run_job_respects_cancelled_jobs() {
        let mut service = EditorService::new();
        let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
        service.start_job(job_id);
        service.cancel_job(job_id);

        let result = service.run_job(job_id);

        assert_eq!(result.status, EditorCommandStatus::NoOp);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Cancelled);
    }

    #[test]
    fn service_imports_and_reimports_assets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/data.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "v1").unwrap();

        let imported = service.import_asset("assets/custom/data.txt");

        assert_eq!(imported.status, EditorCommandStatus::Succeeded);
        let asset = service
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == "assets/custom/data.txt")
            .unwrap();
        assert_eq!(asset.kind, "TextAsset");
        assert_eq!(
            asset.lifecycle_state,
            crate::state::AssetLifecycleState::Imported
        );
        assert!(project_dir
            .join(".acacia-cache/imports")
            .join("desktop")
            .join(format!("{}.bin", asset.id))
            .exists());

        std::fs::write(&asset_path, "changed").unwrap();
        service.refresh_assets();
        let stale = service
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == "assets/custom/data.txt")
            .unwrap();
        assert_eq!(
            stale.lifecycle_state,
            crate::state::AssetLifecycleState::ImportStale
        );

        let reimported = service.reimport_asset(&stale.id);
        assert_eq!(reimported.status, EditorCommandStatus::Succeeded);
        let refreshed = service
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == "assets/custom/data.txt")
            .unwrap();
        assert_eq!(
            refreshed.lifecycle_state,
            crate::state::AssetLifecycleState::Imported
        );
    }

    #[test]
    fn service_creates_asset_folder_on_disk() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();

        let result = service.create_asset_folder("textures", "ui");

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert_eq!(result.message, "Created asset folder textures/ui.");
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
        assert!(project_dir.join("assets/textures/ui").is_dir());
    }

    #[test]
    fn service_create_asset_folder_into_root_creates_named_folder() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();

        let result = service.create_asset_folder("", "headless");

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert_eq!(result.message, "Created asset folder headless.");
        assert!(project_dir.join("assets/headless").is_dir());
    }

    #[test]
    fn service_create_asset_folder_rejects_empty_name() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();

        let result = service.create_asset_folder("", "");

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
        assert_eq!(result.message, "Asset folder path cannot be empty.");
    }

    #[test]
    fn service_create_asset_folder_rejects_traversal_segments() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();

        let result = service.create_asset_folder("textures", "..");

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
        assert!(result.message.starts_with("Invalid asset folder path"));
    }

    #[test]
    fn service_create_asset_folder_requires_open_project() {
        let mut service = EditorService::new();

        let result = service.create_asset_folder("", "headless");

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Project));
        assert_eq!(result.message, "No project is open.");
    }

    #[test]
    fn service_runs_import_asset_jobs() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/job.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "job").unwrap();
        let job_id = service.enqueue_job_request(
            EditorJobRequest::new(EditorJobKind::ImportAssets, "Import job asset").with_operation(
                EditorJobOperation::ImportAsset("assets/custom/job.txt".to_string()),
            ),
        );

        let result = service.run_job(job_id);

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
        assert!(service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/job.txt"
                && asset.lifecycle_state == crate::state::AssetLifecycleState::Imported));
    }

    #[test]
    fn service_reimports_stale_assets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/stale.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "v1").unwrap();
        service.import_asset("assets/custom/stale.txt");

        std::fs::write(&asset_path, "changed").unwrap();
        service.refresh_assets();
        let result = service.reimport_stale_assets();

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/stale.txt"
                && asset.lifecycle_state == crate::state::AssetLifecycleState::Imported));
    }

    #[test]
    fn service_undo_redo_restores_renamed_asset_files() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/player.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "player").unwrap();
        service.register_asset("assets/custom/player.txt");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.txt")
            .unwrap()
            .id
            .clone();

        let renamed = service.rename_asset(&asset_id, "hero.txt");
        assert_eq!(renamed.status, EditorCommandStatus::Succeeded);
        assert!(!project_dir.join("assets/custom/player.txt").exists());
        assert_eq!(
            std::fs::read_to_string(project_dir.join("assets/custom/hero.txt")).unwrap(),
            "player"
        );

        let undone = service.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded);
        assert!(project_dir.join("assets/custom/player.txt").exists());
        assert!(!project_dir.join("assets/custom/hero.txt").exists());
        assert!(service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.txt"));

        let redone = service.redo();
        assert_eq!(redone.status, EditorCommandStatus::Succeeded);
        assert!(project_dir.join("assets/custom/hero.txt").exists());
        assert!(!project_dir.join("assets/custom/player.txt").exists());
    }

    #[test]
    fn service_undo_redo_timeline_track_and_clip_edits() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let (created, path) = service.create_timeline("Shot", 8.0);
        assert_eq!(created.status, EditorCommandStatus::Succeeded);
        let path = path.unwrap();
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone();
        let source = project_dir.join(&path);

        // Count tracks and clips straight from the source file, so the assertions
        // exercise the journaled filesystem undo without depending on the asset
        // selection (re-selecting would push its own undo command).
        let counts = |src: &std::path::Path| -> (usize, usize) {
            let table = std::fs::read_to_string(src)
                .unwrap()
                .parse::<toml::Table>()
                .unwrap();
            let tracks = table.get("tracks").and_then(toml::Value::as_array);
            let track_count = tracks.map_or(0, Vec::len);
            let clip_count = tracks.map_or(0, |tracks| {
                tracks
                    .iter()
                    .filter_map(toml::Value::as_table)
                    .map(|track| {
                        track
                            .get("clips")
                            .and_then(toml::Value::as_array)
                            .map_or(0, Vec::len)
                    })
                    .sum()
            });
            (track_count, clip_count)
        };

        let added_track = service.timeline_add_track(&asset_id, "Hero", "TransformPosition");
        assert_eq!(added_track.status, EditorCommandStatus::Succeeded);
        assert!(added_track
            .refresh_hints
            .contains(&EditorRefreshHint::History));
        assert_eq!(counts(&source), (1, 0));
        let track_id = {
            let table = std::fs::read_to_string(&source)
                .unwrap()
                .parse::<toml::Table>()
                .unwrap();
            table["tracks"].as_array().unwrap()[0].as_table().unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        };

        let added_clip = service.timeline_add_clip(&asset_id, &track_id, 1.0, 2.0);
        assert_eq!(added_clip.status, EditorCommandStatus::Succeeded);
        assert_eq!(counts(&source), (1, 1));

        // Undo unwinds the clip, then the track, through the asset journal in
        // lockstep with the engine command history.
        assert_eq!(service.undo().status, EditorCommandStatus::Succeeded);
        assert_eq!(counts(&source), (1, 0));
        assert_eq!(service.undo().status, EditorCommandStatus::Succeeded);
        assert_eq!(counts(&source), (0, 0));

        // Redo re-applies the track, then the clip.
        assert_eq!(service.redo().status, EditorCommandStatus::Succeeded);
        assert_eq!(counts(&source), (1, 0));
        assert_eq!(service.redo().status, EditorCommandStatus::Succeeded);
        assert_eq!(counts(&source), (1, 1));
    }

    #[test]
    fn service_noop_asset_move_does_not_block_previous_undo() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/player.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "player").unwrap();
        service.register_asset("assets/custom/player.txt");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.txt")
            .unwrap()
            .id
            .clone();

        let renamed = service.rename_asset(&asset_id, "hero.txt");
        assert_eq!(renamed.status, EditorCommandStatus::Succeeded);
        let moved = service.move_asset(&asset_id, "assets/custom/hero.txt");
        assert_eq!(moved.status, EditorCommandStatus::NoOp);

        let undone = service.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded);
        assert!(project_dir.join("assets/custom/player.txt").exists());
        assert!(!project_dir.join("assets/custom/hero.txt").exists());
        assert!(service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.txt"));
    }

    #[test]
    fn service_undo_redo_restores_deleted_asset_files() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/delete-me.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "delete-me").unwrap();
        service.register_asset("assets/custom/delete-me.txt");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/delete-me.txt")
            .unwrap()
            .id
            .clone();

        let deleted = service.delete_asset(&asset_id);
        assert_eq!(deleted.status, EditorCommandStatus::Succeeded);
        assert!(!asset_path.exists());
        assert!(!service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/delete-me.txt"));

        let undone = service.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded);
        assert_eq!(std::fs::read_to_string(&asset_path).unwrap(), "delete-me");
        assert!(service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/delete-me.txt"));

        let redone = service.redo();
        assert_eq!(redone.status, EditorCommandStatus::Succeeded);
        assert!(!asset_path.exists());
    }

    #[test]
    fn service_asset_undo_conflicts_leave_state_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/conflict.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "original").unwrap();
        service.register_asset("assets/custom/conflict.txt");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/conflict.txt")
            .unwrap()
            .id
            .clone();

        service.delete_asset(&asset_id);
        std::fs::write(&asset_path, "conflict").unwrap();
        let undone = service.undo();

        assert_eq!(undone.status, EditorCommandStatus::Failed);
        assert_eq!(std::fs::read_to_string(&asset_path).unwrap(), "conflict");
        assert!(!service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/conflict.txt"));
    }

    #[test]
    fn service_jobs_track_queue_progress_and_completion() {
        let mut service = EditorService::new();

        let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
        assert_eq!(job_id.as_u64(), 1);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Queued);

        let started = service.start_job(job_id);
        assert_eq!(started.status, EditorCommandStatus::Succeeded);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Running);

        let progressed = service.update_job_progress(job_id, 42, "Compiling scripts.");
        assert_eq!(progressed.status, EditorCommandStatus::Succeeded);
        assert_eq!(service.jobs()[0].progress_percent, 42);
        assert_eq!(service.jobs()[0].message, "Compiling scripts.");

        let completed = service.complete_job(job_id, "Scripts built.");
        assert_eq!(completed.status, EditorCommandStatus::Succeeded);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
        assert_eq!(service.jobs()[0].progress_percent, 100);
        assert_eq!(service.jobs()[0].message, "Scripts built.");
    }

    #[test]
    fn service_jobs_report_missing_and_terminal_transitions() {
        let mut service = EditorService::new();
        let missing = service.start_job(EditorJobId(404));
        assert_eq!(missing.status, EditorCommandStatus::Failed);
        assert_eq!(missing.error_kind, Some(EditorCommandErrorKind::Validation));

        let job_id = service.enqueue_job(EditorJobKind::ImportAssets, "Import assets");
        let cancelled = service.cancel_job(job_id);
        assert_eq!(cancelled.status, EditorCommandStatus::Succeeded);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Cancelled);

        let restart = service.start_job(job_id);
        assert_eq!(restart.status, EditorCommandStatus::NoOp);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Cancelled);
    }

    #[test]
    fn service_jobs_capture_failures() {
        let mut service = EditorService::new();
        let job_id = service.enqueue_job(EditorJobKind::Custom("scan".to_string()), "Scan assets");

        let failed = service.fail_job(
            job_id,
            EditorCommandErrorKind::ExternalTool,
            "Scanner failed.",
        );

        assert_eq!(failed.status, EditorCommandStatus::Failed);
        assert_eq!(service.jobs()[0].status, EditorJobStatus::Failed);
        assert_eq!(
            service.jobs()[0].error_kind,
            Some(EditorCommandErrorKind::ExternalTool)
        );
        assert_eq!(service.jobs()[0].message, "Scanner failed.");
    }

    #[test]
    fn prepare_build_scripts_params_uses_open_project_dir() {
        let params = project::prepare_build_scripts_params("/tmp/example-project")
            .expect("a non-empty path should prepare params");
        assert_eq!(
            params.project_dir,
            std::path::PathBuf::from("/tmp/example-project")
        );
    }

    #[test]
    fn prepare_build_scripts_params_rejects_no_open_project() {
        let err = project::prepare_build_scripts_params("")
            .expect_err("an empty path means no open project");
        assert!(matches!(err, EditorProjectError::NoOpenProject));
    }

    #[test]
    fn apply_script_build_result_success_marks_scripts_saved_and_reports_info() {
        let mut state = EditorState::default();
        state.mark_scripts_dirty();
        assert!(state.snapshot().are_scripts_dirty);
        let mut service = EditorService::from_state(state);

        let outcome = project::BuildOutcome {
            output_dir: std::path::PathBuf::from("/tmp/out"),
            behaviors: vec![crate::state::ScriptBehaviorEntry {
                full_name: "Game.Player".to_string(),
                simple_name: "Player".to_string(),
                type_id: 7,
                callback_mask: 0,
                dimension: crate::state::ScriptDimension::General,
                fields: Vec::new(),
            }],
            info_message: "C# scripts built to /tmp/out.".to_string(),
            descriptor_warning: None,
        };
        let result = service.apply_script_build_result(Ok(outcome));

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        let snapshot = service.snapshot();
        assert!(!snapshot.are_scripts_dirty);
        assert!(snapshot
            .console_entries
            .iter()
            .any(|entry| entry.source == "scripting"
                && entry.message == "C# scripts built to /tmp/out."));
        assert_eq!(snapshot.script_behaviors.len(), 1);
        assert_eq!(snapshot.script_behaviors[0].simple_name, "Player");
    }

    #[test]
    fn apply_script_build_result_surfaces_descriptor_warning() {
        // A successful build that produced behaviours but no usable field
        // descriptors must still warn the user (not silently show field-less
        // scripts), alongside the success info line.
        let mut service = EditorService::new();
        let outcome = project::BuildOutcome {
            output_dir: std::path::PathBuf::from("/tmp/out"),
            behaviors: Vec::new(),
            info_message: "C# scripts built to /tmp/out.".to_string(),
            descriptor_warning: Some(
                "script field descriptors (descriptor_manifest.json) were not found; run \
                 Build Scripts."
                    .to_string(),
            ),
        };
        let result = service.apply_script_build_result(Ok(outcome));

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let snapshot = service.snapshot();
        assert!(snapshot.console_entries.iter().any(|entry| {
            entry.source == "scripting"
                && entry.level == crate::state::ConsoleLevel::Warn
                && entry.message.contains("descriptor_manifest.json")
        }));
    }

    #[test]
    fn apply_script_build_result_failure_reports_error() {
        let mut service = EditorService::new();
        let result = service.apply_script_build_result(Err(EditorProjectError::DotnetBuildFailed(
            "boom".to_string(),
        )));

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(
            result.error_kind,
            Some(EditorCommandErrorKind::ExternalTool)
        );
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        assert!(service.snapshot().console_entries.iter().any(|entry| {
            entry.source == "scripting" && entry.message.starts_with("Script build failed:")
        }));
    }

    #[test]
    fn clear_finished_jobs_retains_active_and_drops_terminal() {
        let mut service = EditorService::new();
        let queued = service.enqueue_job(EditorJobKind::BuildScripts, "Queued build");
        let running = service.enqueue_job(EditorJobKind::SaveWorld, "Running save");
        service.start_job(running);
        let done = service.enqueue_job(EditorJobKind::ImportAssets, "Done import");
        service.start_job(done);
        service.complete_job(done, "Imported.");
        let failed = service.enqueue_job(EditorJobKind::Custom("scan".to_string()), "Failed scan");
        service.start_job(failed);
        service.fail_job(failed, EditorCommandErrorKind::ExternalTool, "Boom.");

        assert_eq!(service.jobs().len(), 4);
        let result = service.clear_finished_jobs();
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Jobs));

        let remaining: Vec<EditorJobId> = service.jobs().iter().map(|job| job.id).collect();
        assert_eq!(remaining, vec![queued, running]);
        // The parallel job-operation list is trimmed in lockstep with the queue.
        let snapshot = service.snapshot();
        assert_eq!(snapshot.jobs.len(), 2);
    }

    #[test]
    fn snapshot_includes_live_jobs() {
        let mut service = EditorService::new();
        assert!(service.snapshot().jobs.is_empty());
        let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
        let snapshot = service.snapshot();
        assert_eq!(snapshot.jobs.len(), 1);
        assert_eq!(snapshot.jobs[0].id, job_id);
        assert_eq!(snapshot.jobs[0].kind, EditorJobKind::BuildScripts);
        assert_eq!(snapshot.jobs[0].status, EditorJobStatus::Queued);
    }

    #[test]
    fn service_create_edit_save_and_reopen_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let root_id = service.snapshot().nodes[0].id.clone();

        service.select_node(&root_id);
        let result = service.rename_selected_node("Player");
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        assert!(service.snapshot().is_world_dirty);

        let result = service.save_world();
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(!service.snapshot().is_world_dirty);

        let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
        assert_eq!(reopened.snapshot().nodes[0].name, "Player");
    }

    #[test]
    fn service_reports_failed_asset_registration() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();

        let result = service.register_asset("../outside.asset");

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Asset));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        assert!(service.snapshot().console_entries.iter().any(|entry| {
            entry.source == "assets" && entry.message.starts_with("Asset register failed:")
        }));
    }

    #[test]
    fn service_reports_noop_for_empty_inspector_flush() {
        let mut service = EditorService::new();

        let result = service.flush_selected_node_inspector("", "", "", "");

        assert_eq!(result.status, EditorCommandStatus::NoOp);
        assert!(!result.is_success());
    }

    #[test]
    fn service_reparents_node_and_reports_refresh_hints() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let root_id = service.snapshot().nodes[0].id.clone();
        service.create_node();
        let first_child = service.snapshot().selected_node_id.clone();
        service.select_node(&root_id);
        service.create_node();
        let second_child = service.snapshot().selected_node_id.clone();

        let result = service.reparent_node(&second_child, Some(&first_child));

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        let child = service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == second_child)
            .unwrap();
        assert_eq!(child.parent_id.as_deref(), Some(first_child.as_str()));
    }

    #[test]
    fn service_reparent_to_current_parent_is_noop() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let root_id = service.snapshot().nodes[0].id.clone();
        service.select_node(&root_id);
        service.create_node();
        let child_id = service.snapshot().selected_node_id.clone();

        let result = service.reparent_node(&child_id, Some(&root_id));

        assert_eq!(result.status, EditorCommandStatus::NoOp);
        assert!(!result.is_success());
    }

    #[test]
    fn service_reparent_under_self_reports_validation_failure() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.create_node();
        let child_id = service.snapshot().selected_node_id.clone();

        let result = service.reparent_node(&child_id, Some(&child_id));

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    }

    /// A two-component manifest mirroring the preset path's needs. `create_project`
    /// supplies a world document + default world but no component manifest (the
    /// shell/CLI inject the built-in manifest at startup), so preset tests must
    /// register the descriptors they reference here.
    fn preset_service() -> (EditorService, usize) {
        fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
            ComponentDescriptor::new(
                DescriptorKey::new(key).unwrap(),
                name,
                name,
                ComponentCategory::Custom("test".to_string()),
                ComponentClassification::authoring(),
                ComponentDimension::Any,
            )
        }
        let mut manifest = DescriptorManifest::new();
        manifest
            .components
            .push(descriptor("acacia.render3d.MeshFilter3D", "MeshFilter3D"));
        manifest.components.push(descriptor(
            "acacia.render3d.MeshRenderer3D",
            "MeshRenderer3D",
        ));

        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.set_component_manifest(manifest);
        let before = service.snapshot().nodes.len();
        (service, before)
    }

    #[test]
    fn service_creates_typed_preset_node_with_create_hints() {
        let (mut service, before) = preset_service();

        let (result, node_id) = service.create_node_with_preset(
            "Mesh",
            &["MeshFilter3D", "MeshRenderer3D"],
            NodeDimension::D3,
        );

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        // Same hint set as bare create.
        assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::History));

        let node_id = node_id.expect("preset create returns the new node id");
        assert_eq!(service.snapshot().nodes.len(), before + 1);
        assert_eq!(service.snapshot().selected_node_id, node_id);
        let node = service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .unwrap();
        assert!(node.components.contains_key("MeshFilter3D"));
        assert!(node.components.contains_key("MeshRenderer3D"));
    }

    #[test]
    fn service_typed_preset_with_unknown_component_fails_without_mutating() {
        let (mut service, before) = preset_service();

        let (result, node_id) =
            service.create_node_with_preset("Broken", &["NotAComponent"], NodeDimension::D3);

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
        assert!(node_id.is_none());
        assert_eq!(service.snapshot().nodes.len(), before);
    }

    // -- Project-settings service surface ---------------------------------

    fn player_settings_categories() -> Vec<crate::settings_fields::SettingsCategory> {
        use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
        vec![crate::settings_fields::SettingsCategory::new(
            "player",
            "Player",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Window".to_string(),
                    fields: vec![SettingsFieldDef {
                        key: "default_width".to_string(),
                        label: "Default Width".to_string(),
                        field_type: SettingsFieldType::Int,
                        tooltip: None,
                        range: None,
                        variants: None,
                    }],
                }],
            },
        )]
    }

    #[test]
    fn with_settings_categories_injects_inspector_sections() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut service = service.with_settings_categories(player_settings_categories());

        service.select_project_settings();
        let snapshot = service.snapshot();
        assert_eq!(snapshot.inspector_target_type, "project-settings");
        assert_eq!(snapshot.inspector_sections.len(), 1);
        assert_eq!(snapshot.inspector_sections[0].title, "Player");
    }

    #[test]
    fn service_set_project_setting_writes_and_undo_restores() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.set_settings_categories(player_settings_categories());
        // A fresh project already scaffolds ProjectSettings/player.acaciadata, so
        // this edit rewrites an existing file; undo restores its prior bytes.
        let path = project_dir
            .join("ProjectSettings")
            .join("player.acaciadata");
        let before = std::fs::read(&path).unwrap();

        let result = service.set_project_setting("player/default_width", "2560");
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let after_edit = std::fs::read(&path).unwrap();
        assert!(String::from_utf8_lossy(&after_edit).contains("default_width = 2560"));
        assert_ne!(after_edit, before);

        let undone = service.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded);
        assert_eq!(std::fs::read(&path).unwrap(), before);

        // Redo re-applies the edit.
        let redone = service.redo();
        assert_eq!(redone.status, EditorCommandStatus::Succeeded);
        assert_eq!(std::fs::read(&path).unwrap(), after_edit);
    }

    #[test]
    fn service_set_project_setting_noop_when_value_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.set_settings_categories(player_settings_categories());

        service.set_project_setting("player/default_width", "1600");
        let again = service.set_project_setting("player/default_width", "1600");
        assert_eq!(again.status, EditorCommandStatus::NoOp);
    }

    #[test]
    fn service_animation_clip2d_timing_edit_rewrites_asset_and_refreshes_surfaces() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let relative_path = "assets/sprites/idle.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"idle\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\n\
             [[frames]]\n\
             sprite = \"sprites/hero.png#sprite/idle0\"\n",
        )
        .unwrap();
        let registered = service.register_asset(relative_path);
        assert_eq!(registered.status, EditorCommandStatus::Succeeded);
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == relative_path)
            .expect("registered animation asset")
            .id
            .clone();
        service.select_asset(&asset_id);

        let result = service.animation_clip2d_set_sample_rate(&asset_id, "12");

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        assert!(std::fs::read_to_string(&source)
            .unwrap()
            .contains("frame_duration = 0.08333333333333333"));
    }

    #[test]
    fn service_animation_clip3d_sample_rate_edit_rewrites_asset_and_refreshes_surfaces() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let relative_path = "assets/animations/move.acaciadata";
        let source = project_dir.join(relative_path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "type = \"AnimationClip3D\"\n\
             schema = \"acacia.animation_clip_3d.v1\"\n\
             duration = 1.0\n\
             sample_rate = 24.0\n\
             loop_mode = \"Loop\"\n",
        )
        .unwrap();
        let registered = service.register_asset(relative_path);
        assert_eq!(registered.status, EditorCommandStatus::Succeeded);
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == relative_path)
            .expect("registered animation asset")
            .id
            .clone();
        service.select_asset(&asset_id);

        let result = service.animation_clip3d_set_sample_rate(&asset_id, "48");

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        assert!(std::fs::read_to_string(&source)
            .unwrap()
            .contains("sample_rate = 48.0"));
    }
}
