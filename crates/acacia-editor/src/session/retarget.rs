use acacia_core::AssetId;

use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::project;
use crate::retarget_authoring::{
    RetargetAuthoringError, RetargetEditorSession, RetargetEditorSnapshot, RetargetMapEdit,
};

const REFRESH: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[cfg(test)]
#[path = "../tests/session/retarget.rs"]
mod tests;

#[cfg(test)]
impl EditorSession {
    fn install_retarget_draft(&mut self, draft: RetargetEditorSession) {
        self.workspace.retarget = Some(draft);
    }
}

impl EditorSession {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    pub fn retarget_snapshot(&self) -> Option<RetargetEditorSnapshot> {
        self.workspace
            .retarget
            .as_ref()
            .map(RetargetEditorSession::snapshot)
    }

    pub fn has_unsaved_retarget(&self) -> bool {
        self.workspace
            .retarget
            .as_ref()
            .is_some_and(RetargetEditorSession::is_dirty)
    }

    pub fn open_retarget_map(&mut self, asset_id: AssetId) -> EditorCommandResult {
        if self
            .workspace
            .retarget
            .as_ref()
            .is_some_and(|draft| draft.asset_id() == asset_id)
        {
            return self.retarget_success("Retarget map is already open.", false);
        }
        if self.has_unsaved_retarget() {
            return self.report_retarget_error(RetargetAuthoringError::UnsavedDraft);
        }
        match project::open_retarget_map_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                self.workspace.retarget =
                    Some(RetargetEditorSession::new(asset_id, path, document));
                self.validate_retarget_draft();
                self.retarget_success("Opened retarget map.", true)
            }
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn create_retarget_map(
        &mut self,
        name: &str,
        source: AssetId,
        target: AssetId,
    ) -> EditorCommandResult {
        if self.has_unsaved_retarget() {
            return self.report_retarget_error(RetargetAuthoringError::UnsavedDraft);
        }
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => return self.report_retarget_error(error.into()),
        };
        match project::create_retarget_map(
            &service,
            &mut self.workspace.state,
            name,
            source,
            target,
        ) {
            Ok((operation, asset_id)) => {
                self.record_asset_operation(operation);
                self.set_asset_browser_folder("animations");
                self.select_asset(&asset_id.to_string());
                self.open_retarget_map(asset_id)
            }
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn edit_retarget_map(&mut self, edit: RetargetMapEdit) -> EditorCommandResult {
        let Some(draft) = self.workspace.retarget.as_mut() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        match draft.document().edited(edit) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                self.validate_retarget_draft();
                self.retarget_success("Updated retarget draft.", changed)
            }
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn retarget_match_exact_paths(&mut self) -> EditorCommandResult {
        self.validate_retarget_draft();
        let Some(draft) = self.workspace.retarget.as_mut() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        let snapshot = draft.snapshot();
        let (Some(source), Some(target)) = (snapshot.source_skeleton, snapshot.target_skeleton)
        else {
            return self.report_retarget_error(RetargetAuthoringError::Source(
                "both imported skeletons must be available before matching paths".into(),
            ));
        };
        match draft.document().match_exact_paths(&source, &target) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                self.validate_retarget_draft();
                self.retarget_success("Matched unambiguous full bone paths.", changed)
            }
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn undo_retarget_draft(&mut self) -> EditorCommandResult {
        let changed = self
            .workspace
            .retarget
            .as_mut()
            .is_some_and(RetargetEditorSession::undo);
        self.validate_retarget_draft();
        self.retarget_success("Undid retarget draft edit.", changed)
    }

    pub fn redo_retarget_draft(&mut self) -> EditorCommandResult {
        let changed = self
            .workspace
            .retarget
            .as_mut()
            .is_some_and(RetargetEditorSession::redo);
        self.validate_retarget_draft();
        self.retarget_success("Redid retarget draft edit.", changed)
    }

    /// Explicit discard reloads the current source, not a stale saved copy.
    /// An unreadable source leaves the draft intact so edits remain recoverable.
    pub fn reload_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_retarget() && !discard_unsaved {
            return self.report_retarget_error(RetargetAuthoringError::UnsavedDraft);
        }
        let Some(draft) = self.workspace.retarget.as_ref() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        let asset_id = draft.asset_id();
        match project::open_retarget_map_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                self.workspace.retarget =
                    Some(RetargetEditorSession::new(asset_id, path, document));
                self.validate_retarget_draft();
                self.retarget_success("Reloaded retarget map.", true)
            }
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn close_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_retarget() && !discard_unsaved {
            return self.report_retarget_error(RetargetAuthoringError::UnsavedDraft);
        }
        let changed = self.workspace.retarget.take().is_some();
        self.retarget_success("Closed retarget map.", changed)
    }

    pub fn apply_retarget_map(&mut self) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => return self.report_retarget_error(error.into()),
        };
        let Some(draft) = self.workspace.retarget.as_ref() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        let outcome = project::commit_retarget_map_edit(
            &service,
            &mut self.workspace.state,
            draft.asset_id(),
            draft.source_path(),
            draft.saved_bytes(),
            draft.document(),
        );
        match outcome {
            Ok(operation) => {
                let changed = operation.has_effect();
                if changed {
                    self.record_asset_operation(operation);
                }
                self.workspace
                    .retarget
                    .as_mut()
                    .expect("open draft was retained")
                    .mark_applied();
                self.validate_retarget_draft();
                self.retarget_success("Applied retarget map.", changed)
            }
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn validate_retarget_map(&mut self) -> EditorCommandResult {
        self.validate_retarget_draft();
        let Some(draft) = self.workspace.retarget.as_ref() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        match draft.snapshot().validation {
            Ok(()) => self.retarget_success("Retarget map is valid.", true),
            Err(error) => self.report_retarget_error(RetargetAuthoringError::Source(error)),
        }
    }

    pub fn set_retarget_preview_clip(&mut self, clip_id: AssetId) -> EditorCommandResult {
        if self.workspace.retarget.is_none() {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        }
        match self.load_retarget_preview(clip_id) {
            Ok(()) => self.retarget_success("Updated retarget motion preview.", true),
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn scrub_retarget_preview(&mut self, time: f32) -> EditorCommandResult {
        let Some(draft) = self.workspace.retarget.as_mut() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        match draft.scrub_preview(time) {
            Ok(()) => self.retarget_success("Scrubbed retarget motion preview.", true),
            Err(error) => self.report_retarget_error(error),
        }
    }

    fn load_retarget_preview(&mut self, clip_id: AssetId) -> Result<(), RetargetAuthoringError> {
        let Some(draft) = self.workspace.retarget.as_ref() else {
            return Err(RetargetAuthoringError::NoOpenMap);
        };
        let result = self
            .project_import_service()
            .map_err(RetargetAuthoringError::from)
            .and_then(|service| {
                project::read_retarget_preview(
                    std::path::Path::new(self.project_path()),
                    service.target(),
                    draft.document(),
                    clip_id,
                )
            });
        self.workspace
            .retarget
            .as_mut()
            .expect("draft exists")
            .set_preview(clip_id, result)
    }

    pub(super) fn reload_retarget_after_history_replay(
        &mut self,
        replay: Option<&crate::EditorHistoryReplay>,
    ) {
        let Some(replay) = replay else {
            return;
        };
        let Some(draft) = self.workspace.retarget.as_ref() else {
            return;
        };
        if !replay.affected_asset_ids.contains(&draft.asset_id())
            && !replay
                .affected_paths
                .iter()
                .any(|path| path == draft.source_path())
        {
            return;
        }
        if draft.is_dirty() {
            // Keep the draft. Apply will reject its old saved revision until an explicit reload.
            self.workspace.state.report_warn(
                "History changed the retarget source. The unsaved draft was retained; reload it before applying.", "retarget",
            );
            self.validate_retarget_draft();
        } else if !draft.source_path().is_file() {
            // Undoing creation removed this clean document. Its draft has no
            // unsaved work to retain; a later redo restores the authored asset.
            self.workspace.retarget = None;
        } else {
            self.reload_retarget_map(false);
        }
    }

    fn validate_retarget_draft(&mut self) {
        let Some(draft) = self.workspace.retarget.as_ref() else {
            return;
        };
        let result = self
            .project_import_service()
            .map_err(RetargetAuthoringError::from)
            .and_then(|service| {
                crate::retarget_authoring::RetargetMapDocument::check_saved_source(
                    draft.saved_bytes(),
                    &std::fs::read(draft.source_path())?,
                )?;
                project::read_retarget_skeletons(
                    std::path::Path::new(self.project_path()),
                    service.target(),
                    draft.document(),
                )
            });
        let (validation, source, target) = match result {
            Ok((source, target)) => match (
                project::inspect_skeleton(&source),
                project::inspect_skeleton(&target),
            ) {
                (Ok(source_view), Ok(target_view)) => (
                    draft
                        .document()
                        .validate(&source, &target)
                        .map(|_| ())
                        .map_err(|error| error.to_string()),
                    Some(source_view),
                    Some(target_view),
                ),
                (Err(error), _) | (_, Err(error)) => (Err(error), None, None),
            },
            Err(error) => (Err(error.to_string()), None, None),
        };
        self.workspace
            .retarget
            .as_mut()
            .expect("draft exists")
            .set_validation(validation, source, target);
        if let Some(clip_id) = self
            .workspace
            .retarget
            .as_ref()
            .and_then(RetargetEditorSession::preview_clip)
        {
            let _ = self.load_retarget_preview(clip_id);
        }
    }

    fn retarget_success(&self, message: &str, changed: bool) -> EditorCommandResult {
        if changed {
            EditorCommandResult::succeeded(message, "retarget", REFRESH.to_vec())
        } else {
            EditorCommandResult::no_op(message, "retarget", REFRESH.to_vec())
        }
    }

    fn report_retarget_error(&mut self, error: RetargetAuthoringError) -> EditorCommandResult {
        let kind = match &error {
            RetargetAuthoringError::Project(error) => super::project_error_kind(error),
            RetargetAuthoringError::Io(_) => EditorCommandErrorKind::Io,
            RetargetAuthoringError::NoOpenMap | RetargetAuthoringError::UnsavedDraft => {
                EditorCommandErrorKind::State
            }
            RetargetAuthoringError::ExternalSourceChange => EditorCommandErrorKind::Asset,
            _ => EditorCommandErrorKind::Validation,
        };
        let message = error.to_string();
        self.workspace.state.report_error(&message, "retarget");
        EditorCommandResult::failed(message, "retarget", kind, REFRESH.to_vec())
    }
}
