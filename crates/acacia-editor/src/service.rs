use std::path::Path;

use acacia_api_desc::DescriptorManifest;

use crate::{
    asset_tree::{join_asset_folder, normalize_folder_arg},
    project::{self, EditorProjectError, LoadedProjectInfo},
    state::{DropPosition, EditorPanelSnapshot, EditorState, EditorStateError, NodeDimension},
};
use std::path::PathBuf;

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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct EditorJobId(u64);

impl EditorJobId {
    pub fn as_u64(self) -> u64 {
        self.0
    }

    pub fn from_u64(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorJobKind {
    OpenProject,
    SaveWorld,
    ImportAssets,
    BuildScripts,
    Custom(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorJobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorJobSnapshot {
    pub id: EditorJobId,
    pub kind: EditorJobKind,
    pub label: String,
    pub status: EditorJobStatus,
    pub progress_percent: u8,
    pub message: String,
    pub error_kind: Option<EditorCommandErrorKind>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorJobOperation {
    NoOp,
    SaveWorld,
    BuildScripts,
    ImportAsset(String),
    ReimportAsset(String),
    ReimportStaleAssets,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorJobRequest {
    pub kind: EditorJobKind,
    pub label: String,
    pub operation: EditorJobOperation,
}

impl EditorJobRequest {
    pub fn new(kind: EditorJobKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            label: label.into(),
            operation: EditorJobOperation::NoOp,
        }
    }

    pub fn with_operation(mut self, operation: EditorJobOperation) -> Self {
        self.operation = operation;
        self
    }
}

#[derive(Debug, Default)]
struct AssetOperationJournal {
    undo_stack: Vec<project::AssetFilesystemOperation>,
    redo_stack: Vec<project::AssetFilesystemOperation>,
}

impl AssetOperationJournal {
    fn push(&mut self, operation: project::AssetFilesystemOperation) {
        self.undo_stack.push(operation);
        self.redo_stack.clear();
    }

    fn undo_if_matches(&mut self, label: Option<&str>) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.undo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.undo()?;
        let operation = self
            .undo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.redo_stack.push(operation);
        Ok(true)
    }

    fn redo_if_matches(&mut self, label: Option<&str>) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.redo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.redo()?;
        let operation = self
            .redo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.undo_stack.push(operation);
        Ok(true)
    }
}

/// Undo/redo journal for project-settings file edits. Parallel to
/// [`AssetOperationJournal] but for `ProjectSettings/<key>.acaciadata` files,
/// which are *not* registry assets and need no reimport: each operation just
/// restores the prior bytes (or deletes a file the edit created). Like the asset
/// journal, an undo/redo only fires when the engine command journal's next label
/// matches the operation that recorded it, so the two journals stay in lockstep.
#[derive(Debug, Default)]
struct SettingsOperationJournal {
    undo_stack: Vec<project::SettingsFileRewrite>,
    redo_stack: Vec<project::SettingsFileRewrite>,
}

impl SettingsOperationJournal {
    fn push(&mut self, operation: project::SettingsFileRewrite) {
        self.undo_stack.push(operation);
        self.redo_stack.clear();
    }

    fn undo_if_matches(&mut self, label: Option<&str>) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.undo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.undo()?;
        let operation = self
            .undo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.redo_stack.push(operation);
        Ok(true)
    }

    fn redo_if_matches(&mut self, label: Option<&str>) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.redo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.redo()?;
        let operation = self
            .redo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.undo_stack.push(operation);
        Ok(true)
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
        snapshot
    }

    pub fn component_manifest(&self) -> Option<&DescriptorManifest> {
        self.state.component_manifest()
    }

    /// Absolute path of the open project, or `""` when none is open.
    pub fn project_path(&self) -> &str {
        self.state.project_path()
    }

    /// Whether a scene document is currently loaded (and therefore playable).
    pub fn has_scene(&self) -> bool {
        self.state.scene_document_path().is_some()
    }

    pub fn world_document_id(&self) -> Option<&str> {
        self.state.scene_document_path()
    }

    pub fn world_document_path(&self) -> Option<&str> {
        self.state.scene_document_path()
    }

    pub fn world_document_name(&self) -> Option<&str> {
        self.state.world_document_name()
    }

    /// Serialize the current authoring scene (including unsaved edits) to a
    /// [`NodeFile`] so a play backend can load the live state, not just what is
    /// on disk.
    pub fn to_node_file(&self) -> Result<acacia_node::NodeFile, crate::state::EditorStateError> {
        self.state.to_node_file()
    }

    /// Append a console entry (e.g. a forwarded play-session log line).
    pub fn push_console_entry(&mut self, entry: crate::state::ConsoleEntry) {
        self.state.push_console_entry(entry);
    }

    pub fn jobs(&self) -> Vec<EditorJobSnapshot> {
        self.jobs.clone()
    }

    pub fn enqueue_job(&mut self, kind: EditorJobKind, label: impl Into<String>) -> EditorJobId {
        self.enqueue_job_request(EditorJobRequest::new(kind, label))
    }

    pub fn enqueue_job_request(&mut self, request: EditorJobRequest) -> EditorJobId {
        let id = EditorJobId(self.next_job_id);
        self.next_job_id += 1;
        let label = request.label;
        self.jobs.push(EditorJobSnapshot {
            id,
            kind: request.kind,
            label: label.clone(),
            status: EditorJobStatus::Queued,
            progress_percent: 0,
            message: format!("Queued {label}."),
            error_kind: None,
        });
        self.job_operations.push((id, request.operation));
        id
    }

    pub fn run_next_job(&mut self) -> EditorCommandResult {
        let Some(id) = self
            .jobs
            .iter()
            .find(|job| job.status == EditorJobStatus::Queued)
            .map(|job| job.id)
        else {
            return EditorCommandResult::no_op(
                "No queued jobs.",
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        };
        self.run_job(id)
    }

    pub fn run_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(status) = self
            .jobs
            .iter()
            .find(|job| job.id == id)
            .map(|job| job.status.clone())
        else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };

        match status {
            EditorJobStatus::Queued => {
                let started = self.start_job(id);
                if started.status != EditorCommandStatus::Succeeded {
                    return started;
                }
            }
            EditorJobStatus::Running => {}
            EditorJobStatus::Succeeded | EditorJobStatus::Failed | EditorJobStatus::Cancelled => {
                return EditorCommandResult::no_op(
                    format!("Job {} is already terminal.", id.as_u64()),
                    "jobs",
                    vec![EditorRefreshHint::Jobs],
                );
            }
        }

        let operation = self.job_operation(id);
        let result = match operation {
            EditorJobOperation::NoOp => {
                self.update_job_progress(id, 100, "Job completed.");
                EditorCommandResult::succeeded(
                    "Job completed.",
                    "jobs",
                    vec![EditorRefreshHint::Jobs],
                )
            }
            EditorJobOperation::SaveWorld => self.save_world(),
            EditorJobOperation::BuildScripts => self.build_scripts(),
            EditorJobOperation::ImportAsset(path) => self.import_asset(&path),
            EditorJobOperation::ReimportAsset(asset_id) => self.reimport_asset(&asset_id),
            EditorJobOperation::ReimportStaleAssets => self.reimport_stale_assets(),
        };

        if self
            .jobs
            .iter()
            .any(|job| job.id == id && job.status == EditorJobStatus::Cancelled)
        {
            return EditorCommandResult::no_op(
                format!("Job {} was cancelled.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        match result.status {
            EditorCommandStatus::Succeeded | EditorCommandStatus::NoOp => {
                let operation_refresh_hints = result.refresh_hints.clone();
                let message = if result.message.is_empty() {
                    "Job completed.".to_string()
                } else {
                    result.message.clone()
                };
                let mut completed = self.complete_job(id, message);
                merge_refresh_hints(&mut completed.refresh_hints, operation_refresh_hints);
                completed
            }
            EditorCommandStatus::Failed => {
                let operation_refresh_hints = result.refresh_hints;
                let mut failed = self.fail_job(
                    id,
                    result
                        .error_kind
                        .clone()
                        .unwrap_or(EditorCommandErrorKind::Unknown),
                    result.message,
                );
                merge_refresh_hints(&mut failed.refresh_hints, operation_refresh_hints);
                failed
            }
        }
    }

    pub fn start_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if job.status != EditorJobStatus::Queued {
            return EditorCommandResult::no_op(
                format!("Job {} is not queued.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.status = EditorJobStatus::Running;
        job.message = format!("Running {}.", job.label);
        EditorCommandResult::succeeded(
            format!("Started job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    pub fn update_job_progress(
        &mut self,
        id: EditorJobId,
        progress_percent: u8,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if job.status != EditorJobStatus::Running {
            return EditorCommandResult::no_op(
                format!("Job {} is not running.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.progress_percent = progress_percent.min(100);
        job.message = message.into();
        EditorCommandResult::succeeded(
            format!("Updated job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    pub fn complete_job(
        &mut self,
        id: EditorJobId,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if !matches!(
            job.status,
            EditorJobStatus::Queued | EditorJobStatus::Running
        ) {
            return EditorCommandResult::no_op(
                format!("Job {} is already terminal.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.status = EditorJobStatus::Succeeded;
        job.progress_percent = 100;
        job.message = message.into();
        job.error_kind = None;
        EditorCommandResult::succeeded(
            format!("Completed job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    pub fn fail_job(
        &mut self,
        id: EditorJobId,
        error_kind: EditorCommandErrorKind,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if !matches!(
            job.status,
            EditorJobStatus::Queued | EditorJobStatus::Running
        ) {
            return EditorCommandResult::no_op(
                format!("Job {} is already terminal.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        let message = message.into();
        job.status = EditorJobStatus::Failed;
        job.message = message.clone();
        job.error_kind = Some(error_kind.clone());
        EditorCommandResult::failed(
            message,
            "jobs",
            error_kind,
            vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
        )
    }

    pub fn cancel_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if !matches!(
            job.status,
            EditorJobStatus::Queued | EditorJobStatus::Running
        ) {
            return EditorCommandResult::no_op(
                format!("Job {} is already terminal.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.status = EditorJobStatus::Cancelled;
        job.message = format!("Cancelled {}.", job.label);
        EditorCommandResult::succeeded(
            format!("Cancelled job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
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

    pub fn refresh_assets(&mut self) -> EditorCommandResult {
        match project::refresh_project_assets(&mut self.state) {
            Ok(()) => EditorCommandResult::succeeded(
                "Asset registry refreshed.",
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Asset refresh failed", "assets", err),
        }
    }

    pub fn register_asset(&mut self, path: &str) -> EditorCommandResult {
        let result = project::register_project_asset(&mut self.state, path);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Registered asset {path}."),
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Asset register failed", "assets", err),
        }
    }

    pub fn register_managed_asset_output(
        &mut self,
        asset_id: &str,
        path: &str,
        type_name: &str,
    ) -> EditorCommandResult {
        let result =
            project::register_managed_project_asset(&mut self.state, asset_id, path, type_name);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Registered managed asset {path}."),
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Managed asset register failed", "assets", err),
        }
    }

    pub fn register_managed_asset_outputs(
        &mut self,
        outputs: &[project::ManagedProjectAssetOutput],
    ) -> EditorCommandResult {
        let result = project::register_managed_project_assets(&mut self.state, outputs);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                "Registered managed asset outputs.",
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Managed asset register failed", "assets", err),
        }
    }

    pub fn import_asset(&mut self, path: &str) -> EditorCommandResult {
        self.import_asset_with_options(path, false, None)
    }

    pub fn import_asset_with_options(
        &mut self,
        path: &str,
        force: bool,
        importer_id: Option<&str>,
    ) -> EditorCommandResult {
        let mut options = project::ProjectImportOptions::new(force);
        if let Some(importer_id) = importer_id {
            options = options.with_importer(importer_id);
        }
        match project::import_project_asset_with_options(&mut self.state, path, options) {
            Ok(outcome) => EditorCommandResult::succeeded(
                format!(
                    "Imported asset {path} with importer {}.",
                    outcome.importer_id
                ),
                "assets",
                vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::Jobs,
                ],
            ),
            Err(err) => self.report_project_error("Asset import failed", "assets", err),
        }
    }

    pub fn reimport_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        match project::reimport_project_asset(&mut self.state, asset_id) {
            Ok(_) => EditorCommandResult::succeeded(
                format!("Reimported asset {asset_id}."),
                "assets",
                vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::Jobs,
                ],
            ),
            Err(err) => self.report_project_error("Asset reimport failed", "assets", err),
        }
    }

    pub fn reimport_stale_assets(&mut self) -> EditorCommandResult {
        match project::reimport_stale_project_assets(&mut self.state) {
            Ok(imported) => {
                let status = if imported.is_empty() {
                    EditorCommandStatus::NoOp
                } else {
                    EditorCommandStatus::Succeeded
                };
                EditorCommandResult {
                    status,
                    message: format!("Reimported {} stale assets.", imported.len()),
                    source: "assets".to_string(),
                    error_kind: None,
                    refresh_hints: vec![
                        EditorRefreshHint::Assets,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::Jobs,
                    ],
                }
            }
            Err(err) => self.report_project_error("Stale asset reimport failed", "assets", err),
        }
    }

    pub fn delete_selected_asset(&mut self) -> EditorCommandResult {
        let asset_id = self.snapshot().selected_asset_id;
        self.delete_asset(&asset_id)
    }

    pub fn rename_asset(&mut self, asset_id: &str, new_name: &str) -> EditorCommandResult {
        match project::rename_project_asset_journaled(&mut self.state, asset_id, new_name) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Renamed asset {asset_id}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Asset {asset_id} already has that name."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Asset rename failed", "assets", err),
        }
    }

    pub fn move_asset(&mut self, asset_id: &str, target_path: &str) -> EditorCommandResult {
        match project::move_project_asset_journaled(&mut self.state, asset_id, target_path) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Moved asset {asset_id}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Asset {asset_id} already at {target_path}."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Asset move failed", "assets", err),
        }
    }

    pub fn delete_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        match project::delete_project_asset_journaled(&mut self.state, asset_id) {
            Ok(operation) => {
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                }
                EditorCommandResult::succeeded(
                    "Deleted selected asset.",
                    "assets",
                    vec![
                        EditorRefreshHint::Assets,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => self.report_project_error("Asset delete failed", "assets", err),
        }
    }

    pub fn set_asset_labels(&mut self, asset_id: &str, labels: Vec<String>) -> EditorCommandResult {
        match project::set_project_asset_labels(&mut self.state, asset_id, labels) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Updated labels for asset {asset_id}."),
                "assets",
                vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.report_project_error("Asset label update failed", "assets", err),
        }
    }

    /// Edit one parameter of an editable asset (currently material `.acaciadata`
    /// sources). `field_key` is the inspector row's `field_key` (the TOML key in
    /// the material file); the "Material" section is implied because every
    /// editable asset field is flat. The edit is journaled for undo/redo and
    /// reimports the asset on apply/undo/redo so a running viewport updates.
    pub fn set_asset_field(
        &mut self,
        asset_id: &str,
        field_key: &str,
        value: &str,
    ) -> EditorCommandResult {
        match project::set_project_asset_field_journaled(
            &mut self.state,
            asset_id,
            field_key,
            value,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited {asset_id}.{field_key}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Asset {asset_id}.{field_key} already has that value."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Asset field edit failed", "assets", err),
        }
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

    pub fn build_scripts(&mut self) -> EditorCommandResult {
        // Synchronous build is not user-cancellable: pass a fresh, never-tripped
        // handle so it runs to completion exactly as before.
        let cancel = project::BuildCancelHandle::new();
        let result = project::prepare_build_scripts_params(self.state.project_path())
            .and_then(|params| project::run_build_scripts_blocking(&params, &cancel));
        self.apply_script_build_result(result)
    }

    /// Apply a (possibly off-thread) script-build result back into editor state,
    /// returning the same command result the synchronous [`Self::build_scripts`]
    /// always produced. On success this mirrors the old in-line build body:
    /// reports the info line, installs the discovered behavior manifest, and marks
    /// scripts saved; on failure it reports the error to the console. Lives on the
    /// service (not a free function) so `state` stays private while the background
    /// job thread hands its [`project::BuildOutcome`] here for application.
    pub fn apply_script_build_result(
        &mut self,
        result: Result<project::BuildOutcome, EditorProjectError>,
    ) -> EditorCommandResult {
        match result {
            Ok(outcome) => {
                self.state.report_info(outcome.info_message, "scripting");
                self.state
                    .set_script_behavior_manifest(outcome.behaviors, None);
                self.state.mark_scripts_saved();
                // The build also (re)wrote data_manifest.json, so reload asset
                // entries to pick up the freshly harvested data-asset schemas into
                // their inspector rows. Best-effort: a refresh failure must not mask
                // the successful build, but it is reported so the user can act.
                let mut hints = vec![EditorRefreshHint::Console];
                if project::refresh_project_assets(&mut self.state).is_ok() {
                    hints.push(EditorRefreshHint::Assets);
                }
                EditorCommandResult::succeeded("C# scripts built.", "scripting", hints)
            }
            Err(err) => self.report_project_error("Script build failed", "scripting", err),
        }
    }

    /// Whether a Build Scripts job is currently queued or running. The shell guards
    /// the Build Scripts action on this so a second request cannot launch a second
    /// concurrent `dotnet build` over the same project.
    pub fn has_active_build_scripts_job(&self) -> bool {
        self.jobs.iter().any(|job| {
            job.kind == EditorJobKind::BuildScripts
                && matches!(
                    job.status,
                    EditorJobStatus::Queued | EditorJobStatus::Running
                )
        })
    }

    /// Drop every terminal job (Succeeded / Failed / Cancelled) from the queue,
    /// keeping only the still-active (Queued / Running) ones. Emits a `Jobs`
    /// refresh hint so the Tasks panel re-syncs from the trimmed snapshot, matching
    /// how the other job methods (`start_job`/`complete_job`/...) signal the shell.
    pub fn clear_finished_jobs(&mut self) -> EditorCommandResult {
        let active: std::collections::HashSet<EditorJobId> = self
            .jobs
            .iter()
            .filter(|job| {
                matches!(
                    job.status,
                    EditorJobStatus::Queued | EditorJobStatus::Running
                )
            })
            .map(|job| job.id)
            .collect();
        self.jobs.retain(|job| active.contains(&job.id));
        self.job_operations.retain(|(id, _)| active.contains(id));
        EditorCommandResult::succeeded(
            "Cleared finished jobs.",
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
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

    /// Create an empty animation-clip asset (the animation window's "New Clip").
    /// Returns the command result plus the new path.
    pub fn create_animation_clip(
        &mut self,
        name: &str,
        duration: f32,
        sample_rate: f32,
    ) -> (EditorCommandResult, Option<String>) {
        match project::create_animation_clip_asset(&mut self.state, name, duration, sample_rate) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created animation clip {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create animation clip failed", "assets", err),
                None,
            ),
        }
    }

    /// Create a UI document asset (the UI builder's "New Document") from a
    /// default template. Returns the command result plus the new path.
    pub fn create_ui_document(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        match project::create_ui_document_asset(&mut self.state, name) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created UI document {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create UI document failed", "assets", err),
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

    pub fn attach_script_to_selected_node(&mut self, script_name: &str) -> EditorCommandResult {
        let result = self.state.attach_script_to_selected_node(script_name);
        self.script_command_result(result, format!("Attached script {script_name}."))
    }

    pub fn attach_script_to_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> EditorCommandResult {
        let result = self.state.attach_script_to_node(node_id, script_name);
        self.script_command_result(result, format!("Attached script {script_name}."))
    }

    pub fn detach_script_from_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> EditorCommandResult {
        let result = self.state.detach_script_from_node(node_id, script_name);
        self.script_command_result(result, format!("Detached script {script_name}."))
    }

    pub fn set_script_enabled_on_node(
        &mut self,
        node_id: &str,
        script_name: &str,
        enabled: bool,
    ) -> EditorCommandResult {
        let result = self
            .state
            .set_script_enabled_on_node(node_id, script_name, enabled);
        self.script_command_result(
            result,
            if enabled {
                format!("Enabled script {script_name}.")
            } else {
                format!("Disabled script {script_name}.")
            },
        )
    }

    /// Script assets (`.cs`) that can still be attached to the given node.
    pub fn attachable_scripts(&self, node_id: &str) -> Vec<String> {
        self.state.attachable_scripts(node_id)
    }

    fn script_command_result(
        &mut self,
        result: Result<(), crate::state::EditorStateError>,
        success_message: String,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                success_message,
                "scripting",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Script command failed: {err}");
                self.state.report_error(&message, "scripting");
                EditorCommandResult::failed(
                    message,
                    "scripting",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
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

    pub fn create_scene_node(&mut self) -> EditorCommandResult {
        self.state.create_scene_node();
        EditorCommandResult::succeeded(
            "Created world node.",
            "world nodes",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn create_scene_node_with_options(
        &mut self,
        name: Option<&str>,
        parent_id: Option<&str>,
        transform: Option<([f32; 3], [f32; 4], [f32; 3])>,
    ) -> (EditorCommandResult, Option<String>) {
        match self
            .state
            .create_scene_node_with_options(name, parent_id, transform)
        {
            Ok(node_id) => (
                EditorCommandResult::succeeded(
                    "Created world node.",
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                ),
                Some(node_id),
            ),
            Err(err) => {
                let message = format!("Create node failed: {err}");
                self.state.report_error(&message, "world nodes");
                (
                    EditorCommandResult::failed(
                        message,
                        "world nodes",
                        EditorCommandErrorKind::State,
                        vec![EditorRefreshHint::Console],
                    ),
                    None,
                )
            }
        }
    }

    /// Create a node pre-fitted with `components` (a "typed node" preset) as one
    /// undoable action, returning the new node id alongside the result. Mirrors
    /// the hint set and selection behavior of [`Self::create_scene_node`]; an
    /// unknown component aborts without mutating the scene.
    pub fn create_scene_node_with_preset(
        &mut self,
        base_name: &str,
        components: &[&str],
        dimension: NodeDimension,
    ) -> (EditorCommandResult, Option<String>) {
        match self
            .state
            .create_scene_node_with_preset(base_name, components, dimension)
        {
            Ok(node_id) => (
                EditorCommandResult::succeeded(
                    "Created world node.",
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                ),
                Some(node_id),
            ),
            Err(err) => {
                let message = format!("Create node failed: {err}");
                self.state.report_error(&message, "world nodes");
                (
                    EditorCommandResult::failed(
                        message,
                        "world nodes",
                        EditorCommandErrorKind::State,
                        vec![EditorRefreshHint::Console],
                    ),
                    None,
                )
            }
        }
    }

    pub fn duplicate_selected_node(&mut self) -> EditorCommandResult {
        self.state.duplicate_selected_node();
        EditorCommandResult::succeeded(
            "Duplicated selected node.",
            "world nodes",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn delete_selected_node(&mut self) -> EditorCommandResult {
        self.state.delete_selected_node();
        EditorCommandResult::succeeded(
            "Deleted selected node.",
            "world nodes",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Delete a set of nodes (and their subtrees) in one undoable command. Used
    /// by the hierarchy panel's multi-selection delete. Reports a no-op when the
    /// request changed nothing (e.g. only-root protection refused it).
    pub fn delete_nodes(&mut self, ids: &[&str]) -> EditorCommandResult {
        let before_nodes = self.snapshot().scene_nodes;
        match self.state.delete_nodes(ids) {
            Ok(()) => {
                if self.snapshot().scene_nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        "No nodes deleted.",
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    "Deleted selected nodes.",
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                let message = format!("Delete failed: {err}");
                self.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    /// Move a node before/inside/after a target in one undoable command. Used by
    /// the hierarchy panel's drag-and-drop reorder. Rejected moves (cycles, or a
    /// move that would create a second root) come back as a `Failed` result whose
    /// hints still refresh the console.
    pub fn move_node(
        &mut self,
        source_id: &str,
        target_id: &str,
        position: DropPosition,
    ) -> EditorCommandResult {
        let before_nodes = self.snapshot().scene_nodes;
        match self.state.move_node(source_id, target_id, position) {
            Ok(()) => {
                if self.snapshot().scene_nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        format!("Node {source_id} already in that position."),
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    format!("Moved node {source_id}."),
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                // Map the structural rejections to gesture-relative wording; the
                // raw EditorStateError Display ("found 2 roots", "cycle involving
                // <uuid>") is opaque from a drag-and-drop.
                let message = match err {
                    crate::state::EditorStateError::InvalidRootCount(_) => {
                        "Move blocked: the world must keep at least one root node.".to_string()
                    }
                    crate::state::EditorStateError::CyclicHierarchy(_) => {
                        "Move blocked: a node cannot be moved into its own descendant.".to_string()
                    }
                    other => format!("Move failed: {other}"),
                };
                self.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn rename_selected_node(&mut self, name: &str) -> EditorCommandResult {
        match self.state.rename_selected_node(name) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Renamed selected node to {name}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Rename failed: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn rename_node(&mut self, node_id: &str, name: &str) -> EditorCommandResult {
        match self.state.rename_node(node_id, name) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Renamed node {node_id} to {name}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Rename failed: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn reparent_node(
        &mut self,
        child_id: &str,
        new_parent_id: Option<&str>,
    ) -> EditorCommandResult {
        let before_nodes = self.snapshot().scene_nodes;
        match self.state.reparent_node(child_id, new_parent_id) {
            Ok(()) => {
                if self.snapshot().scene_nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        format!("Node {child_id} already has that parent."),
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    format!("Reparented node {child_id}."),
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                let message = format!("Reparent failed: {err}");
                self.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn reorder_node(&mut self, node_id: &str, sibling_index: i32) -> EditorCommandResult {
        let before_nodes = self.snapshot().scene_nodes;
        match self.state.reorder_node(node_id, sibling_index) {
            Ok(()) => {
                if self.snapshot().scene_nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        format!("Node {node_id} already has that sibling index."),
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    format!("Reordered node {node_id}."),
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                let message = format!("Reorder failed: {err}");
                self.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn set_node_transform(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_transform(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Transform edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_node_active(&mut self, node_id: &str, active: bool) -> EditorCommandResult {
        match self.state.set_node_active(node_id, active) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Updated node {node_id} active state."),
                "world nodes",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Active state edit blocked: {err}");
                self.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::State,
                    // World refresh rebuilds the World Nodes rows so the row
                    // CheckBox snaps back to the real unchanged active state on
                    // a rejected toggle.
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::Inspector,
                    ],
                )
            }
        }
    }

    pub fn flush_selected_node_inspector(
        &mut self,
        name: &str,
        position: &str,
        rotation: &str,
        scale: &str,
    ) -> EditorCommandResult {
        if self.snapshot().selected_node_id.is_empty() {
            return EditorCommandResult::no_op(
                "No selected node inspector to flush.",
                "inspector",
                vec![],
            );
        }

        let result = self
            .state
            .flush_selected_node_inspector(name, position, rotation, scale);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                "Flushed selected node inspector.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Pending inspector edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_component_manifest(&mut self, manifest: DescriptorManifest) {
        self.state.set_component_manifest(manifest);
    }

    pub fn attach_component_to_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self.state.attach_component_to_node(node_id, component) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Attached {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component attach blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn remove_component_from_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self.state.remove_component_from_node(node_id, component) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Removed {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component remove blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn reset_component_on_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self.state.reset_component_on_node(node_id, component) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Reset {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component reset blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_selected_node_component_field(
        &mut self,
        component: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_selected_node_component_field(component, field, value)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    pub fn set_node_component_field(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_component_field(node_id, component, field, value)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    fn component_field_success(&self, component: &str, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited {component}.{field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn component_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Component edit blocked: {err}");
        self.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    /// Insert / remove / reorder an element of an array field on the selected
    /// node's component.
    pub fn mutate_selected_node_component_array(
        &mut self,
        component: &str,
        path: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .state
            .mutate_selected_node_component_array(component, path, op);
        self.component_array_result(component, path, result)
    }

    /// Insert / remove / reorder an element of an array field on the named node's
    /// component, without changing the selection. The selected variant delegates
    /// here after resolving the active node.
    pub fn mutate_node_component_array(
        &mut self,
        node_id: &str,
        component: &str,
        path: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .state
            .mutate_node_component_array(node_id, component, path, op);
        self.component_array_result(component, path, result)
    }

    fn component_array_result(
        &mut self,
        component: &str,
        path: &str,
        result: Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited {component}.{path} array."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Array edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn revert_instance_property(
        &mut self,
        entity: &str,
        component: &str,
        field: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .revert_instance_property(entity, component, field)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Reverted {component}.{field}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Revert blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn revert_all_instance_overrides(&mut self, entity: &str) -> EditorCommandResult {
        match self.state.revert_all_instance_overrides(entity) {
            Ok(()) => EditorCommandResult::succeeded(
                "Reverted all overrides.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Revert all blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    /// Toggle an inspector section's collapsed state. Pure UI state: returns an
    /// Inspector-only refresh and is never pushed to the undo history.
    pub fn toggle_section_fold(&mut self, fold_key: &str) -> EditorCommandResult {
        self.state.toggle_section_fold(fold_key);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// Collapse or expand all inspector sections of the selected node.
    pub fn set_all_sections_folded(&mut self, collapsed: bool) -> EditorCommandResult {
        self.state.set_all_sections_folded(collapsed);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_locked(&mut self, locked: bool) -> EditorCommandResult {
        self.state.set_inspector_locked(locked);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_debug(&mut self, debug: bool) -> EditorCommandResult {
        self.state.set_inspector_debug(debug);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn instantiate_node_asset(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
    ) -> Result<String, EditorCommandResult> {
        match self
            .state
            .instantiate_node_asset(node_asset_path, parent_id)
        {
            Ok(id) => Ok(id),
            Err(err) => {
                let message = format!("Instantiate node asset blocked: {err}");
                self.state.report_error(&message, "world");
                Err(EditorCommandResult::failed(
                    message,
                    "world",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                ))
            }
        }
    }

    pub fn set_selected_node_script_field(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_selected_node_script_field(script, field, value)
        {
            Ok(()) => self.script_field_success(script, field),
            Err(err) => self.script_field_failure(err),
        }
    }

    pub fn set_node_script_field(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_script_field(node_id, script, field, value)
        {
            Ok(()) => self.script_field_success(script, field),
            Err(err) => self.script_field_failure(err),
        }
    }

    fn script_field_success(&self, script: &str, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited {script}.{field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn script_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Script edit blocked: {err}");
        self.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    pub fn set_selected_node_transform_field(
        &mut self,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self.state.set_selected_node_transform_field(field, value) {
            Ok(()) => self.transform_field_success(field),
            Err(err) => self.transform_field_failure(err),
        }
    }

    pub fn set_node_transform_field(
        &mut self,
        node_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self.state.set_node_transform_field(node_id, field, value) {
            Ok(()) => self.transform_field_success(field),
            Err(err) => self.transform_field_failure(err),
        }
    }

    fn transform_field_success(&self, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited transform {field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn transform_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Transform edit blocked: {err}");
        self.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    pub fn save_world(&mut self) -> EditorCommandResult {
        let result = project::save_project_scene_from_state(&self.state);
        match result {
            Ok(()) => {
                self.state.mark_scene_saved();
                EditorCommandResult::succeeded(
                    "World saved.",
                    "project",
                    vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                )
            }
            Err(err) => self.report_project_error("Save failed", "project", err),
        }
    }

    /// Create a fresh empty world in memory. Not written until saved.
    pub fn new_scene(&mut self, relative_path: Option<String>) -> EditorCommandResult {
        let path = relative_path
            .filter(|path| !path.trim().is_empty())
            .unwrap_or_else(|| "assets/worlds/untitled.acacia".to_string());
        self.state.new_scene(path);
        EditorCommandResult::succeeded(
            "Created a new world.",
            "project",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Open a project-relative world file as the active document.
    pub fn open_scene(&mut self, relative_path: &str) -> EditorCommandResult {
        if self.state.project_path().is_empty() {
            return self.report_project_error(
                "Open world failed",
                "project",
                project::EditorProjectError::NoOpenProject,
            );
        }
        match project::load_project_scene_file(
            std::path::Path::new(self.state.project_path()),
            relative_path,
        ) {
            Ok((path, node_file)) => {
                self.state.load_scene_document(path, node_file);
                EditorCommandResult::succeeded(
                    format!("Opened world {relative_path}."),
                    "project",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => self.report_project_error("Open world failed", "project", err),
        }
    }

    /// Repoint the active world document at `relative_path` and save it there.
    pub fn save_world_as(&mut self, relative_path: &str) -> EditorCommandResult {
        let previous_path = self.state.scene_document_path().map(str::to_string);
        if let Err(err) = self.state.set_scene_document_path(relative_path) {
            let message = format!("Save As failed: {err}");
            self.state.report_error(&message, "project");
            return EditorCommandResult::failed(
                message,
                "project",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Console],
            );
        }
        let result = self.save_world();
        if result.status == EditorCommandStatus::Failed {
            if let Some(path) = previous_path {
                if let Err(err) = self.state.set_scene_document_path(path) {
                    self.state
                        .report_error(format!("Save As rollback failed: {err}"), "project");
                }
            }
        }
        result
    }

    pub fn close_world_document(&mut self) -> EditorCommandResult {
        if self.state.scene_document_path().is_none() {
            let message = "Close failed: no editable world document is loaded.".to_string();
            self.state.report_error(&message, "project");
            return EditorCommandResult::failed(
                message,
                "project",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Console],
            );
        }
        self.state.close_world_document();
        EditorCommandResult::succeeded(
            "Closed world document.",
            "project",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn undo(&mut self) -> EditorCommandResult {
        let next_label = self.state.next_undo_label().map(str::to_string);
        match self.asset_journal.undo_if_matches(next_label.as_deref()) {
            Ok(_) => {}
            Err(err) => return self.report_project_error("Undo failed", "history", err),
        }
        match self.settings_journal.undo_if_matches(next_label.as_deref()) {
            Ok(_) => {
                self.state.undo();
            }
            Err(err) => return self.report_project_error("Undo failed", "history", err),
        }
        EditorCommandResult::succeeded(
            "Undo requested.",
            "history",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn redo(&mut self) -> EditorCommandResult {
        let next_label = self.state.next_redo_label().map(str::to_string);
        match self.asset_journal.redo_if_matches(next_label.as_deref()) {
            Ok(_) => {}
            Err(err) => return self.report_project_error("Redo failed", "history", err),
        }
        match self.settings_journal.redo_if_matches(next_label.as_deref()) {
            Ok(_) => {
                self.state.redo();
            }
            Err(err) => return self.report_project_error("Redo failed", "history", err),
        }
        EditorCommandResult::succeeded(
            "Redo requested.",
            "history",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn job_mut(&mut self, id: EditorJobId) -> Option<&mut EditorJobSnapshot> {
        self.jobs.iter_mut().find(|job| job.id == id)
    }

    fn job_operation(&self, id: EditorJobId) -> EditorJobOperation {
        self.job_operations
            .iter()
            .find(|(job_id, _)| *job_id == id)
            .map(|(_, operation)| operation.clone())
            .unwrap_or(EditorJobOperation::NoOp)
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
        | EditorProjectError::NotEditableMaterial(_)
        | EditorProjectError::NotEditableDataAsset(_)
        | EditorProjectError::NotEditableAsset(_)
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
        | EditorProjectError::UnknownImportField { .. }
        | EditorProjectError::InvalidImportFieldValue { .. }
        | EditorProjectError::InvalidSettingFieldKey(_)
        | EditorProjectError::UnknownSettingsCategory(_)
        | EditorProjectError::UnknownSettingsField { .. }
        | EditorProjectError::InvalidSettingsFieldValue { .. }
        | EditorProjectError::InvalidAssetName(_) => EditorCommandErrorKind::Validation,
        EditorProjectError::EnginePathsUnavailable
        | EditorProjectError::DotnetBuildFailed(_)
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
        | EditorProjectError::NoStartupScene => EditorCommandErrorKind::Project,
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
    use crate::state::SceneNode;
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
        let mut node = SceneNode::new(node_id.clone(), "Audio Core");
        let mut listener = toml::Table::new();
        listener.insert("volume".to_string(), toml::Value::Float(1.0));
        node.components
            .insert("AudioListener".to_string(), toml::Value::Table(listener));

        let mut state = EditorState::default();
        state.set_component_manifest(manifest);
        state.set_scene_nodes(vec![node]);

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
        let node = SceneNode::new(node_id.clone(), "Player");

        let mut state = EditorState::default();
        state.set_scene_nodes(vec![node]);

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
            .find(|field| field.group == "Transform" && field.name == "Position")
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
            .find(|field| field.group == "Transform" && field.name == "Position")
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
            .find(|field| field.group == "Transform" && field.name == "Scale")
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
        let root_id = service.snapshot().scene_nodes[0].id.clone();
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
        assert_eq!(reopened.snapshot().scene_nodes[0].name, "Player");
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

        std::fs::write(&asset_path, "v2").unwrap();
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

        std::fs::write(&asset_path, "v2").unwrap();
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
                dimension: None,
            }],
            info_message: "C# scripts built to /tmp/out.".to_string(),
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
    fn has_active_build_scripts_job_tracks_queued_and_running_only() {
        let mut service = EditorService::new();
        assert!(!service.has_active_build_scripts_job());

        let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
        assert!(service.has_active_build_scripts_job());

        service.start_job(job_id);
        assert!(service.has_active_build_scripts_job());

        service.complete_job(job_id, "Built.");
        assert!(!service.has_active_build_scripts_job());
    }

    #[test]
    fn has_active_build_scripts_job_ignores_other_kinds() {
        let mut service = EditorService::new();
        service.enqueue_job(EditorJobKind::ImportAssets, "Import");
        assert!(!service.has_active_build_scripts_job());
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
        let root_id = service.snapshot().scene_nodes[0].id.clone();

        service.select_node(&root_id);
        let result = service.rename_selected_node("Player");
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        assert!(service.snapshot().is_world_dirty);

        let result = service.save_world();
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(!service.snapshot().is_world_dirty);

        let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
        assert_eq!(reopened.snapshot().scene_nodes[0].name, "Player");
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
        let root_id = service.snapshot().scene_nodes[0].id.clone();
        service.create_scene_node();
        let first_child = service.snapshot().selected_node_id.clone();
        service.select_node(&root_id);
        service.create_scene_node();
        let second_child = service.snapshot().selected_node_id.clone();

        let result = service.reparent_node(&second_child, Some(&first_child));

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
        let child = service
            .snapshot()
            .scene_nodes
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
        let root_id = service.snapshot().scene_nodes[0].id.clone();
        service.select_node(&root_id);
        service.create_scene_node();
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
        service.create_scene_node();
        let child_id = service.snapshot().selected_node_id.clone();

        let result = service.reparent_node(&child_id, Some(&child_id));

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    }

    /// A two-component manifest mirroring the preset path's needs. `create_project`
    /// supplies a scene document + default scene but no component manifest (the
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
            .push(descriptor("acacia.render.MeshFilter3D", "MeshFilter3D"));
        manifest
            .components
            .push(descriptor("acacia.render.MeshRenderer3D", "MeshRenderer3D"));

        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.set_component_manifest(manifest);
        let before = service.snapshot().scene_nodes.len();
        (service, before)
    }

    #[test]
    fn service_creates_typed_preset_node_with_create_hints() {
        let (mut service, before) = preset_service();

        let (result, node_id) = service.create_scene_node_with_preset(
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
        assert_eq!(service.snapshot().scene_nodes.len(), before + 1);
        assert_eq!(service.snapshot().selected_node_id, node_id);
        let node = service
            .snapshot()
            .scene_nodes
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
            service.create_scene_node_with_preset("Broken", &["NotAComponent"], NodeDimension::D3);

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
        assert!(node_id.is_none());
        assert_eq!(service.snapshot().scene_nodes.len(), before);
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
}
