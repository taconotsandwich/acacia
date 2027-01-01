use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::state::EditorState;
use crate::{EditorHistoryReplay, EditorTransactionId};
use acacia_fs::file_stamp::{FileStamp, read_if_changed};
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
    /// Transaction ids of pure-rewrite operations recorded inside currently
    /// open operation scopes that may absorb subsequent pure rewrites before
    /// a barrier. Cleared when the outermost scope closes.
    coalesceable_rewrites: HashSet<EditorTransactionId>,
}

enum ScopedAssetRecordOutcome {
    Recorded,
    CoalescedInto(EditorTransactionId),
    Elided(EditorTransactionId),
}

impl OperationHistory {
    pub(super) fn record_asset(&mut self, operation: project::AssetFilesystemOperation) {
        self.asset_undo.push(operation);
        self.asset_redo.clear();
    }

    /// Record `operation` while an operation scope is open, coalescing pure
    /// rewrites into `prev_tx` when `prev_tx` is the immediately preceding
    /// coalesceable rewrite run in the same scope without an intervening
    /// barrier.
    fn record_asset_in_scope(
        &mut self,
        operation: project::AssetFilesystemOperation,
        prev_tx: Option<EditorTransactionId>,
    ) -> ScopedAssetRecordOutcome {
        self.asset_redo.clear();
        if operation.is_pure_rewrite() {
            if let Some(prev_tx) = prev_tx
                && self.coalesceable_rewrites.contains(&prev_tx)
                && self
                    .asset_undo
                    .last()
                    .is_some_and(|last| last.transaction_id == prev_tx && last.can_coalesce_rewrite(&operation))
            {
                let last = self.asset_undo.last_mut().expect("checked above");
                last.coalesce_rewrite(operation);
                if !last.has_effect() {
                    self.asset_undo.pop();
                    self.coalesceable_rewrites.remove(&prev_tx);
                    return ScopedAssetRecordOutcome::Elided(prev_tx);
                }
                return ScopedAssetRecordOutcome::CoalescedInto(prev_tx);
            }
            self.coalesceable_rewrites.insert(operation.transaction_id);
        }
        self.asset_undo.push(operation);
        ScopedAssetRecordOutcome::Recorded
    }

    /// Coalesce two adjacent open-scope pure-rewrite runs across a closing
    /// inner scope seam. Returns `None` if they cannot coalesce, `Some(true)`
    /// if merged with remaining effect, or `Some(false)` if merged into a
    /// no-op and removed.
    fn coalesce_adjacent_scope_runs(
        &mut self,
        prev_tx: EditorTransactionId,
        next_tx: EditorTransactionId,
    ) -> Option<bool> {
        if !self.coalesceable_rewrites.contains(&prev_tx) || !self.coalesceable_rewrites.contains(&next_tx) {
            return None;
        }
        let prev_idx = self
            .asset_undo
            .iter()
            .position(|operation| operation.transaction_id == prev_tx)?;
        let next_idx = prev_idx + 1;
        if !self
            .asset_undo
            .get(next_idx)
            .is_some_and(|next| next.transaction_id == next_tx)
        {
            return None;
        }
        if !self.asset_undo[prev_idx].can_coalesce_rewrite(&self.asset_undo[next_idx]) {
            return None;
        }
        let next_operation = self.asset_undo.remove(next_idx);
        self.coalesceable_rewrites.remove(&next_tx);
        self.asset_undo[prev_idx].coalesce_rewrite(next_operation);
        if !self.asset_undo[prev_idx].has_effect() {
            self.asset_undo.remove(prev_idx);
            self.coalesceable_rewrites.remove(&prev_tx);
            return Some(false);
        }
        Some(true)
    }

    fn finish_outermost_scope(&mut self) {
        self.coalesceable_rewrites.clear();
    }

    /// Undo and discard the operations of an aborted scope without leaving
    /// them on the redo stacks.
    fn abort_all(
        &mut self,
        transaction_ids: &[EditorTransactionId],
        import_service: Option<&ProjectImportService>,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let asset_redo_before = self.asset_redo.len();
        let settings_redo_before = self.settings_redo.len();
        let replays = self.replay_all(transaction_ids, import_service, true)?;
        for operation in self.asset_redo.drain(asset_redo_before..) {
            self.coalesceable_rewrites.remove(&operation.transaction_id);
        }
        self.settings_redo.truncate(settings_redo_before);
        Ok(replays)
    }

    pub(super) fn record_settings(&mut self, operation: project::SettingsFileRewrite) {
        self.settings_undo.push(operation);
        self.settings_redo.clear();
    }

    /// The bytes the asset operation of `transaction_id` keeps.
    fn asset_bytes(&self, transaction_id: EditorTransactionId) -> usize {
        self.asset_undo
            .iter()
            .rev()
            .find(|operation| operation.transaction_id == transaction_id)
            .map_or(0, project::AssetFilesystemOperation::retained_bytes)
    }

    /// Let go of the operations whose undo steps `held` no longer names.
    /// Nothing can replay them.
    fn keep_only(&mut self, held: &HashSet<EditorTransactionId>) {
        for operations in [&mut self.asset_undo, &mut self.asset_redo] {
            operations.retain(|operation| held.contains(&operation.transaction_id));
        }
        for rewrites in [&mut self.settings_undo, &mut self.settings_redo] {
            rewrites.retain(|rewrite| held.contains(&rewrite.transaction_id));
        }
    }

    #[cfg(test)]
    pub(super) fn asset_undo_op_count(&self) -> usize {
        self.asset_undo.len()
    }

    #[cfg(test)]
    pub(super) fn asset_redo_op_count(&self) -> usize {
        self.asset_redo.len()
    }

    #[cfg(test)]
    pub(super) fn asset_undo_retained_byte_copies(&self) -> usize {
        self.asset_undo
            .iter()
            .map(project::AssetFilesystemOperation::retained_byte_copies)
            .sum()
    }

    #[cfg(test)]
    pub(super) fn asset_undo_retained_bytes(&self) -> usize {
        self.asset_undo
            .iter()
            .map(project::AssetFilesystemOperation::retained_bytes)
            .sum()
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
        let incoming_tx = operation.transaction_id;
        let Some(scope_start) = self.state.innermost_operation_scope_start() else {
            self.history.record_asset(operation);
            self.count_asset_bytes(incoming_tx);
            return;
        };
        let prev_tx = self.state.last_scope_assets_tx_before(scope_start, incoming_tx);
        match self.history.record_asset_in_scope(operation, prev_tx) {
            ScopedAssetRecordOutcome::Recorded => self.count_asset_bytes(incoming_tx),
            ScopedAssetRecordOutcome::CoalescedInto(kept_tx) => {
                self.state.merge_scope_asset_command(kept_tx, incoming_tx);
                self.count_asset_bytes(kept_tx);
            }
            ScopedAssetRecordOutcome::Elided(kept_tx) => {
                self.state.merge_scope_asset_command(kept_tx, incoming_tx);
                self.state.drop_scope_asset_command(kept_tx);
            }
        }
    }

    /// Count what the journal keeps for `transaction_id` against the limit of
    /// the undo history, and let go of what the steps dropped by it kept.
    fn count_asset_bytes(&mut self, transaction_id: EditorTransactionId) {
        let bytes = self.history.asset_bytes(transaction_id);
        self.count_journal_bytes(transaction_id, bytes);
    }

    fn count_journal_bytes(&mut self, transaction_id: EditorTransactionId, bytes: usize) {
        self.state.count_journal_bytes(transaction_id, bytes);
        let mut held = self.state.history_transaction_ids();
        held.insert(transaction_id);
        self.history.keep_only(&held);
    }

    pub(super) fn end_operation_scope(&mut self, id: u64) -> Result<(), crate::state::OperationScopeError> {
        let seam = self.state.parent_and_innermost_scope_starts(id);
        self.state.end_operation_scope(id)?;
        if let Some((parent_start, inner_start)) = seam {
            self.fold_scope_seam(parent_start, inner_start);
        } else if self.state.operation_scope_depth() == 0 {
            self.history.finish_outermost_scope();
        }
        Ok(())
    }

    pub(super) fn end_operation_scopes_past(&mut self, depth: usize) -> Option<String> {
        if self.state.operation_scope_depth() <= depth {
            return None;
        }
        let label = self.state.operation_scope_label_at(depth)?.to_string();
        while self.state.operation_scope_depth() > depth {
            let id = self
                .state
                .innermost_operation_scope_id()
                .expect("scope depth is greater than target");
            self.end_operation_scope(id)
                .expect("the innermost open scope always ends");
        }
        Some(label)
    }

    /// Fold any leaked nested scopes opened inside `scope_id` into `scope_id`
    /// so aborting it reverts every pure-rewrite run in one write per file.
    pub(super) fn fold_inner_scopes_into(&mut self, scope_id: u64) {
        if !self.state.has_open_operation_scope(scope_id) {
            return;
        }
        while let Some(inner_id) = self.state.innermost_operation_scope_id() {
            if inner_id == scope_id {
                break;
            }
            self.end_operation_scope(inner_id)
                .expect("the innermost open scope always ends");
        }
    }

    pub(super) fn finish_outermost_scope(&mut self) {
        self.history.finish_outermost_scope();
    }

    fn fold_scope_seam(&mut self, parent_start: usize, inner_start: usize) {
        let Some(prev_tx) = self.state.last_scope_assets_tx_in(parent_start, inner_start) else {
            return;
        };
        let Some(next_tx) = self.state.first_scope_assets_tx_from(inner_start) else {
            return;
        };
        match self.history.coalesce_adjacent_scope_runs(prev_tx, next_tx) {
            None => {}
            Some(true) => {
                self.state.merge_scope_asset_command(prev_tx, next_tx);
                self.count_asset_bytes(prev_tx);
            }
            Some(false) => {
                self.state.merge_scope_asset_command(prev_tx, next_tx);
                self.state.drop_scope_asset_command(prev_tx);
            }
        }
    }

    pub(super) fn record_settings_operation(&mut self, operation: project::SettingsFileRewrite) {
        let (transaction_id, bytes) = (operation.transaction_id, operation.retained_bytes());
        self.history.record_settings(operation);
        self.count_journal_bytes(transaction_id, bytes);
        self.reread_player_settings();
    }

    pub(super) fn clear_operation_history(&mut self) {
        self.history = OperationHistory::default();
    }

    #[cfg(test)]
    pub(super) fn asset_undo_op_count(&self) -> usize {
        self.history.asset_undo_op_count()
    }

    #[cfg(test)]
    pub(super) fn asset_redo_op_count(&self) -> usize {
        self.history.asset_redo_op_count()
    }

    #[cfg(test)]
    pub(super) fn asset_undo_retained_byte_copies(&self) -> usize {
        self.history.asset_undo_retained_byte_copies()
    }

    #[cfg(test)]
    pub(super) fn asset_undo_retained_bytes(&self) -> usize {
        self.history.asset_undo_retained_bytes()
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

    /// Undo and discard the filesystem operations of an aborted scope, all of
    /// them or none.
    pub(super) fn abort_operation(
        &mut self,
        transaction_ids: &[EditorTransactionId],
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let replays = self.history.abort_all(transaction_ids, self.import_service.as_ref());
        self.reread_player_settings();
        replays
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
