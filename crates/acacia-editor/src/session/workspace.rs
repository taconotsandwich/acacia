use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::file_stamp::{FileStamp, read_if_changed};
use crate::state::EditorState;
use crate::{EditorHistoryReplay, EditorTransactionId};
use acacia_import::ProjectImportService;

use super::play::{ProjectPlanNames, project_plan_names};
use super::project;
use crate::project::EditorProjectError;

#[derive(Debug, Default)]
pub(super) struct OperationHistory {
    asset_undo: Vec<project::AssetFilesystemOperation>,
    asset_redo: Vec<project::AssetFilesystemOperation>,
    settings_undo: Vec<project::SettingsFileRewrite>,
    settings_redo: Vec<project::SettingsFileRewrite>,
}

impl OperationHistory {
    pub(super) fn record_asset(&mut self, operation: project::AssetFilesystemOperation) {
        self.asset_undo.push(operation);
        self.asset_redo.clear();
    }

    pub(super) fn record_settings(&mut self, operation: project::SettingsFileRewrite) {
        self.settings_undo.push(operation);
        self.settings_redo.clear();
    }

    /// The import generation the asset operations whose steps `held` names
    /// replay from: the one the newest of them to undo left, else the one the
    /// next of them to redo starts from. An operation whose step the history
    /// dropped never replays again, so it has no say.
    fn asset_replays_from(&self, held: &HashSet<EditorTransactionId>) -> Option<&acacia_asset::Sha256Digest> {
        let held = |operation: &&project::AssetFilesystemOperation| held.contains(&operation.transaction_id);
        self.asset_undo
            .iter()
            .rev()
            .find(held)
            .map(project::AssetFilesystemOperation::after_generation)
            .or_else(|| {
                self.asset_redo
                    .iter()
                    .rev()
                    .find(held)
                    .map(project::AssetFilesystemOperation::before_generation)
            })
    }

    /// Undo the asset and settings operations of `transaction_id`, as a
    /// whole: when the settings rewrite fails, the asset operation it undid
    /// is redone. Empty when no operation of the step is the next to undo.
    pub(super) fn undo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
        import_service: Option<&ProjectImportService>,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(Vec::new());
        };
        let asset = self.replay_asset(transaction_id, import_service, true)?;
        match self.replay_settings(transaction_id, true) {
            Ok(settings) => Ok(asset.into_iter().chain(settings).collect()),
            Err(error) => {
                if asset.is_some() {
                    let _ = self.replay_asset(transaction_id, import_service, false);
                }
                Err(error)
            }
        }
    }

    /// Redo the operations of `transaction_id` as [`Self::undo_if_matches`]
    /// undoes them.
    pub(super) fn redo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
        import_service: Option<&ProjectImportService>,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(Vec::new());
        };
        let asset = self.replay_asset(transaction_id, import_service, false)?;
        match self.replay_settings(transaction_id, false) {
            Ok(settings) => Ok(asset.into_iter().chain(settings).collect()),
            Err(error) => {
                if asset.is_some() {
                    let _ = self.replay_asset(transaction_id, import_service, true);
                }
                Err(error)
            }
        }
    }

    /// Undo, or redo, the asset operation of `transaction_id` when it is the
    /// next one that way, and move it to the other stack.
    fn replay_asset(
        &mut self,
        transaction_id: EditorTransactionId,
        import_service: Option<&ProjectImportService>,
        undo: bool,
    ) -> Result<Option<EditorHistoryReplay>, EditorProjectError> {
        let (from, to) = if undo {
            (&mut self.asset_undo, &mut self.asset_redo)
        } else {
            (&mut self.asset_redo, &mut self.asset_undo)
        };
        let Some(operation) = from
            .last()
            .filter(|operation| operation.transaction_id == transaction_id)
        else {
            return Ok(None);
        };
        let import_service = import_service.ok_or(EditorProjectError::NoOpenProject)?;
        let replay = if undo {
            operation.undo(import_service)?
        } else {
            operation.redo(import_service)?
        };
        to.extend(from.pop());
        Ok(Some(replay))
    }

    /// Undo, or redo, the settings rewrite of `transaction_id` when it is the
    /// next one that way, and move it to the other stack.
    fn replay_settings(
        &mut self,
        transaction_id: EditorTransactionId,
        undo: bool,
    ) -> Result<Option<EditorHistoryReplay>, EditorProjectError> {
        let (from, to) = if undo {
            (&mut self.settings_undo, &mut self.settings_redo)
        } else {
            (&mut self.settings_redo, &mut self.settings_undo)
        };
        let Some(operation) = from
            .last()
            .filter(|operation| operation.transaction_id == transaction_id)
        else {
            return Ok(None);
        };
        let replay = if undo { operation.undo()? } else { operation.redo()? };
        to.extend(from.pop());
        Ok(Some(replay))
    }

    /// Undo, or redo, the operations of `transaction_ids` in that order, as a
    /// whole: when one fails, those already replayed go back the other way,
    /// so the project's files stay as they were and the step can replay
    /// again once the cause is gone.
    fn replay_all(
        &mut self,
        transaction_ids: &[EditorTransactionId],
        import_service: Option<&ProjectImportService>,
        undo: bool,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let mut replays = Vec::new();
        let mut replayed = Vec::new();
        for &id in transaction_ids {
            let outcome = if undo {
                self.undo_if_matches(Some(id), import_service)
            } else {
                self.redo_if_matches(Some(id), import_service)
            };
            match outcome {
                Ok(step) => {
                    if !step.is_empty() {
                        replayed.push(id);
                    }
                    replays.extend(step);
                }
                Err(error) => {
                    for &id in replayed.iter().rev() {
                        let _ = if undo {
                            self.redo_if_matches(Some(id), import_service)
                        } else {
                            self.undo_if_matches(Some(id), import_service)
                        };
                    }
                    return Err(error);
                }
            }
        }
        Ok(replays)
    }
}

/// Cohesive ownership boundary for the currently authored project.
///
/// Project replacement swaps the state, import service, and matching
/// filesystem history as one workspace-domain operation.
#[derive(Debug)]
pub(super) struct WorkspaceDomain {
    pub(super) state: EditorState,
    history: OperationHistory,
    import_service: Option<ProjectImportService>,
    /// The import worker this session's import services start, or `None` for
    /// the one beside the running tool.
    import_worker: Option<PathBuf>,
    /// What the project's player settings file stamped as when the workspace
    /// last read it, and the window size it gave, so it is read again only
    /// once it changed.
    player_settings_stamp: Option<FileStamp>,
    player_window_size: (u32, u32),
    /// The same of the project's `<name>.acaprj` and the names of its plans.
    play_plans_stamp: Option<FileStamp>,
    project_plans: ProjectPlanNames,
}

impl Default for WorkspaceDomain {
    fn default() -> Self {
        Self::from_state(EditorState::default())
    }
}

impl WorkspaceDomain {
    pub(super) fn from_state(state: EditorState) -> Self {
        Self::of(state, None)
    }

    pub(super) fn from_project(state: EditorState, import_service: ProjectImportService) -> Self {
        Self::of(state, Some(import_service))
    }

    fn of(state: EditorState, import_service: Option<ProjectImportService>) -> Self {
        let mut workspace = Self {
            state,
            history: OperationHistory::default(),
            import_service,
            import_worker: None,
            player_settings_stamp: None,
            player_window_size: project::player_window_size(None),
            play_plans_stamp: None,
            project_plans: Ok(Vec::new()),
        };
        workspace.reread_player_settings();
        workspace.reread_play_plans();
        workspace
    }

    pub(super) fn set_import_worker(&mut self, worker: Option<&Path>) {
        self.import_worker = worker.map(Path::to_path_buf);
    }

    pub(super) fn import_worker(&self) -> Option<&Path> {
        self.import_worker.as_deref()
    }

    pub(super) fn replace_project(&mut self, mut state: EditorState, import_service: ProjectImportService) {
        state.adopt_operation_scopes(&self.state);
        self.state = state;
        self.history = OperationHistory::default();
        self.import_service = Some(import_service);
        self.player_settings_stamp = None;
        self.reread_player_settings();
        self.play_plans_stamp = None;
        self.reread_play_plans();
    }

    /// The window size the project's player settings give the built player,
    /// as the workspace last read them.
    pub(super) fn player_window_size(&self) -> (u32, u32) {
        self.player_window_size
    }

    /// Read the player settings again if their file changed since the
    /// workspace last read it: another editor can rewrite it, and an edit or
    /// its undo here does.
    pub(super) fn reread_player_settings(&mut self) {
        let file = project::player_settings_file(std::path::Path::new(self.state.project_path()));
        if let Some(size) = file.and_then(|file| {
            read_if_changed(&file, &mut self.player_settings_stamp, |file| {
                project::player_window_size(Some(file))
            })
        }) {
            self.player_window_size = size;
        }
    }

    /// The names of the project's plans, as the workspace last read them.
    pub(super) fn project_plans(&self) -> &ProjectPlanNames {
        &self.project_plans
    }

    /// Read the names of the project's plans again if its `<name>.acaprj` changed
    /// since the workspace last read it. The editor and the user both write it.
    pub(super) fn reread_play_plans(&mut self) {
        let project_root = PathBuf::from(self.state.project_path());
        let Ok(manifest_path) = acacia_project::manifest::find_project_manifest(&project_root) else {
            return;
        };
        if let Ok(name) = acacia_project::manifest::manifest_name_from_path(&manifest_path)
            && name != self.state.project_name()
        {
            self.state.set_project_name(name);
        }
        if let Some(plans) = read_if_changed(&manifest_path, &mut self.play_plans_stamp, |_| {
            project_plan_names(&project_root)
        }) {
            self.project_plans = plans;
        }
    }

    pub(super) fn import_service(&self) -> Option<ProjectImportService> {
        self.import_service.clone()
    }

    pub(super) fn replace_import_service(&mut self, import_service: ProjectImportService) {
        self.import_service = Some(import_service);
    }

    pub(super) fn record_asset_operation(&mut self, operation: project::AssetFilesystemOperation) {
        self.history.record_asset(operation);
    }

    pub(super) fn record_settings_operation(&mut self, operation: project::SettingsFileRewrite) {
        self.history.record_settings(operation);
        self.reread_player_settings();
    }

    pub(super) fn clear_operation_history(&mut self) {
        self.history = OperationHistory::default();
    }

    /// The import generation the asset file operations the undo history still
    /// holds replay from. An asset refresh that finds the project on another
    /// generation has stranded them.
    pub(super) fn asset_replays_from(&self) -> Option<acacia_asset::Sha256Digest> {
        self.history
            .asset_replays_from(&self.state.history_transaction_ids())
            .cloned()
    }

    pub(super) fn preserve_independent_imports(&mut self) -> Result<(), EditorProjectError> {
        let Some(before) = self.asset_replays_from() else {
            return Ok(());
        };
        let Some(service) = self.import_service.as_ref() else {
            return Ok(());
        };
        let held = self.state.history_transaction_ids();
        let operations: Vec<_> = self
            .history
            .asset_undo
            .iter_mut()
            .chain(&mut self.history.asset_redo)
            .filter(|operation| held.contains(&operation.transaction_id))
            .collect();
        let generations = operations
            .iter()
            .flat_map(|operation| {
                [
                    operation.before_generation_sha256.clone(),
                    operation.after_generation_sha256.clone(),
                ]
            })
            .collect();
        let project_dir = std::path::Path::new(self.state.project_path());
        let protected_sources = operations
            .iter()
            .flat_map(|operation| operation.touched().1)
            .filter_map(|path| path.strip_prefix(project_dir).ok().map(std::path::Path::to_path_buf))
            .filter_map(|path| acacia_asset::AssetKey::project(path.to_string_lossy().replace('\\', "/")).ok())
            .collect();
        if let Some(rebased) =
            project::preserve_independent_imports(service, &mut self.state, &before, &generations, &protected_sources)?
        {
            for operation in operations {
                operation.before_generation_sha256 = rebased[&operation.before_generation_sha256].clone();
                operation.after_generation_sha256 = rebased[&operation.after_generation_sha256].clone();
            }
        }
        Ok(())
    }

    /// Undo the filesystem operations of `transaction_ids`, in that order,
    /// all of them or none.
    pub(super) fn undo_operation(
        &mut self,
        transaction_ids: &[EditorTransactionId],
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let replays = self
            .history
            .replay_all(transaction_ids, self.import_service.as_ref(), true);
        self.reread_player_settings();
        replays
    }

    /// Redo the filesystem operations of `transaction_ids`, in that order,
    /// all of them or none.
    pub(super) fn redo_operation(
        &mut self,
        transaction_ids: &[EditorTransactionId],
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let replays = self
            .history
            .replay_all(transaction_ids, self.import_service.as_ref(), false);
        self.reread_player_settings();
        replays
    }
}
