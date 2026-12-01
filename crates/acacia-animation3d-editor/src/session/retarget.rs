use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::project;
use crate::retarget_authoring::{
    RetargetAuthoringError, RetargetEditorSession, RetargetEditorSnapshot, RetargetMapDocument, RetargetMapEdit,
    RetargetMotionPreview,
};
use acacia_editor::project::AssetFilesystemOperation;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorSession, PreviewDisposition, PreviewEvent, PreviewHooks,
    PreviewPrompt,
};
use acacia_editor::state::{EditorPanelSnapshot, EditorState, SkeletonPoseView};

use super::draft::{
    DraftPreviewSpec, apply_draft, base_project_error_kind, check_draft as check_session_draft, close_draft,
    create_draft_with, draft_apply, draft_on_event, draft_project, draft_ref, draft_snapshot, draft_success,
    draft_unsaved, edit_draft, edit_draft_with_message, has_unsaved_draft, open_draft, redo_draft, reload_draft,
    report_draft_error, undo_draft, with_draft_action,
};

#[cfg(test)]
#[path = "../tests/session/retarget.rs"]
mod tests;

impl DraftPreviewSpec for RetargetEditorSession {
    type Document = RetargetMapDocument;
    type Snapshot = RetargetEditorSnapshot;
    type CheckOutput = DraftCheck;
    type Error = RetargetAuthoringError;

    const PREVIEW_KIND: &'static str = "retarget";
    const TOPIC: &'static str = "retarget";
    const UNSAVED_TITLE: &'static str = "Unapplied Retarget Map";
    const UNSAVED_DESCRIPTION: &'static str = "Apply the retarget draft? No discards it; Cancel keeps editing.";
    const UNSAVED_SOURCE_WARN: &'static str =
        "The retarget source changed. The unsaved draft was retained; reload it before applying.";
    const ALREADY_OPEN_MESSAGE: &'static str = "Retarget map is already open.";
    const OPENED_MESSAGE: &'static str = "Opened retarget map.";
    const UPDATED_MESSAGE: &'static str = "Updated retarget draft.";
    const UNDONE_MESSAGE: &'static str = "Undid retarget draft edit.";
    const REDONE_MESSAGE: &'static str = "Redid retarget draft edit.";
    const RELOADED_MESSAGE: &'static str = "Reloaded retarget map.";
    const CLOSED_MESSAGE: &'static str = "Closed retarget map.";
    const APPLIED_MESSAGE: &'static str = "Applied retarget map.";
    const CHECK_SOURCE_BEFORE_DIRTY_WARN: bool = true;

    fn new_session(asset_id: AssetId, path: PathBuf, document: Self::Document) -> Self {
        Self::new(asset_id, path, document)
    }
    fn asset_id(&self) -> AssetId {
        Self::asset_id(self)
    }
    fn source_path(&self) -> &Path {
        Self::source_path(self)
    }
    fn saved_bytes(&self) -> &[u8] {
        Self::saved_bytes(self)
    }
    fn document(&self) -> &Self::Document {
        Self::document(self)
    }
    fn is_dirty(&self) -> bool {
        Self::is_dirty(self)
    }
    fn replace_draft(&mut self, document: Self::Document) -> bool {
        Self::replace_draft(self, document)
    }
    fn undo_draft(&mut self) -> bool {
        Self::undo(self)
    }
    fn redo_draft(&mut self) -> bool {
        Self::redo(self)
    }
    fn mark_applied(&mut self) {
        Self::mark_applied(self)
    }
    fn reload_draft(&mut self, path: PathBuf, document: Self::Document) {
        *self = Self::new(self.asset_id(), path, document);
    }
    fn snapshot(&self) -> Self::Snapshot {
        Self::snapshot(self)
    }
    fn read_check(session: &EditorSession, draft: &Self) -> Self::CheckOutput {
        check_draft(session, draft)
    }
    fn store_check(&mut self, check: Self::CheckOutput) {
        check.store(self);
    }
    fn unsaved_error() -> Self::Error {
        RetargetAuthoringError::UnsavedDraft
    }
    fn no_open_error() -> Self::Error {
        RetargetAuthoringError::NoOpenMap
    }
    fn error_kind(error: &Self::Error) -> EditorCommandErrorKind {
        match error {
            RetargetAuthoringError::Project(error) => base_project_error_kind(error),
            RetargetAuthoringError::Io(_) => EditorCommandErrorKind::Io,
            RetargetAuthoringError::NoOpenMap | RetargetAuthoringError::UnsavedDraft => EditorCommandErrorKind::State,
            RetargetAuthoringError::ExternalSourceChange => EditorCommandErrorKind::Asset,
            _ => EditorCommandErrorKind::Validation,
        }
    }
    fn open_source(state: &EditorState, asset_id: AssetId) -> Result<(PathBuf, Self::Document), Self::Error> {
        project::open_retarget_map_source(state, asset_id)
    }
    fn commit_source(
        service: &ProjectImportService,
        state: &mut EditorState,
        asset_id: AssetId,
        expected_path: &Path,
        saved_bytes: &[u8],
        candidate: &Self::Document,
    ) -> Result<AssetFilesystemOperation, Self::Error> {
        project::commit_retarget_map_edit(service, state, asset_id, expected_path, saved_bytes, candidate)
    }
}

/// The open draft is a preview of its map asset. It outlives what the session
/// does around it, and answers for itself when its source changes.
impl PreviewHooks for RetargetEditorSession {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        draft_on_event(self, event, session)
    }

    fn unsaved(&self) -> Option<PreviewPrompt> {
        draft_unsaved(self)
    }

    fn apply(&mut self, session: &mut EditorSession) -> EditorCommandResult {
        draft_apply(self, session)
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        draft_project(self, snapshot)
    }

    fn watched_assets(&self) -> Vec<AssetId> {
        self.dependencies()
    }
}

/// What the project says about a draft, read while the draft is only borrowed
/// and stored once it can be changed.
pub(crate) struct DraftCheck {
    validation: Result<(), String>,
    source: Option<SkeletonPoseView>,
    target: Option<SkeletonPoseView>,
    preview: Option<(AssetId, Result<RetargetMotionPreview, RetargetAuthoringError>)>,
}

impl DraftCheck {
    fn store(self, draft: &mut RetargetEditorSession) {
        draft.set_validation(self.validation, self.source, self.target);
        if let Some((clip_id, preview)) = self.preview {
            let _ = draft.set_preview(clip_id, preview);
        }
    }
}

fn check_draft(session: &EditorSession, draft: &RetargetEditorSession) -> DraftCheck {
    let result = session
        .project_import_service()
        .map_err(RetargetAuthoringError::from)
        .and_then(|service| {
            RetargetMapDocument::check_saved_source(draft.saved_bytes(), &std::fs::read(draft.source_path())?)?;
            project::read_retarget_skeletons(Path::new(session.project_path()), service.target(), draft.document())
        });
    let (validation, source, target) = match result {
        Ok((source, target)) => match (project::inspect_skeleton(&source), project::inspect_skeleton(&target)) {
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
    let preview = draft
        .preview_clip()
        .map(|clip_id| (clip_id, read_draft_preview(session, draft, clip_id)));
    DraftCheck {
        validation,
        source,
        target,
        preview,
    }
}

fn read_draft_preview(
    session: &EditorSession,
    draft: &RetargetEditorSession,
    clip_id: AssetId,
) -> Result<RetargetMotionPreview, RetargetAuthoringError> {
    session
        .project_import_service()
        .map_err(RetargetAuthoringError::from)
        .and_then(|service| {
            project::read_retarget_preview(
                Path::new(session.project_path()),
                service.target(),
                draft.document(),
                clip_id,
            )
        })
}

/// The retarget map editor: its draft, the draft's preview, and applying it to the source.
pub trait RetargetEditing {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    fn retarget_snapshot(&self) -> Option<RetargetEditorSnapshot>;

    fn has_unsaved_retarget(&self) -> bool;

    fn open_retarget_map(&mut self, asset_id: AssetId) -> EditorCommandResult;

    fn create_retarget_map(&mut self, name: &str, source: AssetId, target: AssetId) -> EditorCommandResult;

    fn edit_retarget_map(&mut self, edit: RetargetMapEdit) -> EditorCommandResult;

    fn retarget_match_exact_paths(&mut self) -> EditorCommandResult;

    fn undo_retarget_draft(&mut self) -> EditorCommandResult;

    fn redo_retarget_draft(&mut self) -> EditorCommandResult;

    /// Explicit discard reloads the current source, not a stale saved copy.
    /// An unreadable source leaves the draft intact so edits remain recoverable.
    fn reload_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn close_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn apply_retarget_map(&mut self) -> EditorCommandResult;

    fn validate_retarget_map(&mut self) -> EditorCommandResult;

    fn set_retarget_preview_clip(&mut self, clip_id: AssetId) -> EditorCommandResult;

    /// Back to comparing the two rest poses.
    fn clear_retarget_preview(&mut self) -> EditorCommandResult;

    fn scrub_retarget_preview(&mut self, time: f32) -> EditorCommandResult;
}

impl RetargetEditing for EditorSession {
    fn retarget_snapshot(&self) -> Option<RetargetEditorSnapshot> {
        draft_snapshot::<RetargetEditorSession>(self)
    }

    fn has_unsaved_retarget(&self) -> bool {
        has_unsaved_draft::<RetargetEditorSession>(self)
    }

    fn open_retarget_map(&mut self, asset_id: AssetId) -> EditorCommandResult {
        open_draft::<RetargetEditorSession>(self, asset_id)
    }

    fn create_retarget_map(&mut self, name: &str, source: AssetId, target: AssetId) -> EditorCommandResult {
        create_draft_with::<RetargetEditorSession>(self, |service, state| {
            let (operation, asset_id) = project::create_retarget_map(service, state, name, source, target)?;
            Ok((Some(operation), asset_id))
        })
    }

    fn edit_retarget_map(&mut self, edit: RetargetMapEdit) -> EditorCommandResult {
        edit_draft::<RetargetEditorSession>(self, |draft| draft.document().edited(edit))
    }

    fn retarget_match_exact_paths(&mut self) -> EditorCommandResult {
        check_session_draft::<RetargetEditorSession>(self);
        let Some(draft) = draft_ref::<RetargetEditorSession>(self) else {
            return report_draft_error::<RetargetEditorSession>(self, RetargetAuthoringError::NoOpenMap);
        };
        let snapshot = draft.snapshot();
        let (Some(source), Some(target)) = (snapshot.source_skeleton, snapshot.target_skeleton) else {
            return report_draft_error::<RetargetEditorSession>(
                self,
                RetargetAuthoringError::Source(
                    "both imported skeletons must be available before matching paths".into(),
                ),
            );
        };
        edit_draft_with_message::<RetargetEditorSession>(
            self,
            |draft| draft.document().match_exact_paths(&source, &target),
            "Matched unambiguous full bone paths.",
        )
    }

    fn undo_retarget_draft(&mut self) -> EditorCommandResult {
        undo_draft::<RetargetEditorSession>(self)
    }

    fn redo_retarget_draft(&mut self) -> EditorCommandResult {
        redo_draft::<RetargetEditorSession>(self)
    }

    fn reload_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        reload_draft::<RetargetEditorSession>(self, discard_unsaved)
    }

    fn close_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        close_draft::<RetargetEditorSession>(self, discard_unsaved)
    }

    fn apply_retarget_map(&mut self) -> EditorCommandResult {
        apply_draft::<RetargetEditorSession>(self)
    }

    fn validate_retarget_map(&mut self) -> EditorCommandResult {
        check_session_draft::<RetargetEditorSession>(self);
        let Some(draft) = draft_ref::<RetargetEditorSession>(self) else {
            return report_draft_error::<RetargetEditorSession>(self, RetargetAuthoringError::NoOpenMap);
        };
        match draft.snapshot().validation {
            Ok(()) => draft_success("retarget", "Retarget map validated.", false),
            Err(error) => report_draft_error::<RetargetEditorSession>(self, RetargetAuthoringError::Source(error)),
        }
    }

    fn set_retarget_preview_clip(&mut self, clip_id: AssetId) -> EditorCommandResult {
        let Some(draft) = draft_ref::<RetargetEditorSession>(self) else {
            return report_draft_error::<RetargetEditorSession>(self, RetargetAuthoringError::NoOpenMap);
        };
        let preview = read_draft_preview(self, draft, clip_id);
        with_draft_action::<RetargetEditorSession>(self, "Updated retarget preview.", |draft| {
            draft.set_preview(clip_id, preview)?;
            Ok(true)
        })
    }

    fn clear_retarget_preview(&mut self) -> EditorCommandResult {
        with_draft_action::<RetargetEditorSession>(self, "Cleared retarget preview.", |draft| Ok(draft.clear_preview()))
    }

    fn scrub_retarget_preview(&mut self, time: f32) -> EditorCommandResult {
        with_draft_action::<RetargetEditorSession>(self, "Scrubbed retarget preview.", |draft| {
            draft.scrub_preview(time)?;
            Ok(true)
        })
    }
}

#[cfg(test)]
fn open_retarget_preview(session: &mut EditorSession, draft: RetargetEditorSession) {
    let subject = acacia_editor::session::PreviewSubject::Asset(draft.asset_id());
    session.open_preview("retarget", subject, Box::new(draft));
}
