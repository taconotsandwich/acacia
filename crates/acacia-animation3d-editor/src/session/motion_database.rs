use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::motion_database_authoring::{
    MotionDatabaseAuthoringError, MotionDatabaseCheck, MotionDatabaseClip, MotionDatabaseDocument, MotionDatabaseEdit,
    MotionDatabaseEditorSession, MotionDatabaseEditorSnapshot, MotionSearchSettings,
};
use crate::project;
use acacia_editor::project::AssetFilesystemOperation;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorSession, PreviewDisposition, PreviewEvent, PreviewHooks,
    PreviewPrompt,
};
use acacia_editor::state::{EditorPanelSnapshot, EditorState};

use super::draft::{
    DraftPreviewSpec, apply_draft, base_project_error_kind, close_draft, create_draft_with, draft_apply,
    draft_on_event, draft_project, draft_ref, draft_snapshot, draft_unsaved, edit_draft, has_unsaved_draft, open_draft,
    redo_draft, reload_draft, report_draft_error, undo_draft, with_draft_action,
};

impl DraftPreviewSpec for MotionDatabaseEditorSession {
    type Document = MotionDatabaseDocument;
    type Snapshot = MotionDatabaseEditorSnapshot;
    type CheckOutput = Result<MotionDatabaseCheck, MotionDatabaseAuthoringError>;
    type Error = MotionDatabaseAuthoringError;

    const PREVIEW_KIND: &'static str = "motion-database";
    const TOPIC: &'static str = "motion-database";
    const UNSAVED_TITLE: &'static str = "Unapplied Motion Database";
    const UNSAVED_DESCRIPTION: &'static str = "Apply the motion database draft? No discards it; Cancel keeps editing.";
    const UNSAVED_SOURCE_WARN: &'static str =
        "The motion database source changed. The unsaved draft was retained; reload it before applying.";
    const ALREADY_OPEN_MESSAGE: &'static str = "Motion database is already open.";
    const OPENED_MESSAGE: &'static str = "Opened motion database.";
    const UPDATED_MESSAGE: &'static str = "Updated motion database draft.";
    const UNDONE_MESSAGE: &'static str = "Undid motion database draft edit.";
    const REDONE_MESSAGE: &'static str = "Redid motion database draft edit.";
    const RELOADED_MESSAGE: &'static str = "Reloaded motion database.";
    const CLOSED_MESSAGE: &'static str = "Closed motion database.";
    const APPLIED_MESSAGE: &'static str = "Applied motion database.";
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
        Self::reload(self, path, document)
    }
    fn snapshot(&self) -> Self::Snapshot {
        Self::snapshot(self)
    }
    fn read_check(session: &EditorSession, draft: &Self) -> Self::CheckOutput {
        read_draft_check(session, draft)
    }
    fn store_check(&mut self, check: Self::CheckOutput) {
        self.set_checked(check);
    }
    fn unsaved_error() -> Self::Error {
        MotionDatabaseAuthoringError::UnsavedDraft
    }
    fn no_open_error() -> Self::Error {
        MotionDatabaseAuthoringError::NoOpenDatabase
    }
    fn error_kind(error: &Self::Error) -> EditorCommandErrorKind {
        match error {
            MotionDatabaseAuthoringError::Project(error) => base_project_error_kind(error),
            MotionDatabaseAuthoringError::Io(_) => EditorCommandErrorKind::Io,
            MotionDatabaseAuthoringError::NoOpenDatabase | MotionDatabaseAuthoringError::UnsavedDraft => {
                EditorCommandErrorKind::State
            }
            MotionDatabaseAuthoringError::ExternalSourceChange => EditorCommandErrorKind::Asset,
            _ => EditorCommandErrorKind::Validation,
        }
    }
    fn open_source(state: &EditorState, asset_id: AssetId) -> Result<(PathBuf, Self::Document), Self::Error> {
        project::open_motion_database_source(state, asset_id)
    }
    fn commit_source(
        service: &ProjectImportService,
        state: &mut EditorState,
        asset_id: AssetId,
        expected_path: &Path,
        saved_bytes: &[u8],
        candidate: &Self::Document,
    ) -> Result<AssetFilesystemOperation, Self::Error> {
        project::commit_motion_database_edit(service, state, asset_id, expected_path, saved_bytes, candidate)
    }
}

/// The open draft is a preview of its motion database asset. Its matcher runs on
/// a private database, so nothing in a world or a running game has to be restored
/// when it ends, and Play can start and stop around it.
impl PreviewHooks for MotionDatabaseEditorSession {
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

    /// The draft bakes these, so replacing one changes what it previews.
    fn watched_assets(&self) -> Vec<AssetId> {
        self.document().source().dependencies().collect()
    }
}

fn read_draft_check(
    session: &EditorSession,
    draft: &MotionDatabaseEditorSession,
) -> Result<MotionDatabaseCheck, MotionDatabaseAuthoringError> {
    let service = session.project_import_service()?;
    MotionDatabaseDocument::check_saved_source(draft.saved_bytes(), &std::fs::read(draft.source_path())?)?;
    project::check_motion_database(Path::new(session.project_path()), service.target(), draft.document())
}

/// The motion database editor: its draft, the draft's preview, and applying it to the source.
pub trait MotionDatabaseEditing {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    fn motion_database_snapshot(&self) -> Option<MotionDatabaseEditorSnapshot>;

    fn has_unsaved_motion_database(&self) -> bool;

    fn open_motion_database(&mut self, asset_id: AssetId) -> EditorCommandResult;

    /// A new database searches one imported clip, and opens for editing.
    fn create_motion_database(&mut self, name: &str, clip: AssetId) -> EditorCommandResult;

    fn edit_motion_database(&mut self, edit: MotionDatabaseEdit) -> EditorCommandResult;

    /// Bind or clear a clip's retarget map, resolving the map's source skeleton
    /// against the project when one is bound.
    fn set_motion_database_clip_map(&mut self, index: usize, map: Option<AssetId>) -> EditorCommandResult;

    fn undo_motion_database_draft(&mut self) -> EditorCommandResult;

    fn redo_motion_database_draft(&mut self) -> EditorCommandResult;

    /// Explicit discard reloads the current source, not a stale saved copy.
    /// An unreadable source leaves the draft intact so edits remain recoverable.
    fn reload_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn close_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn apply_motion_database(&mut self) -> EditorCommandResult;

    fn scrub_motion_database_preview(&mut self, time: f32) -> EditorCommandResult;

    fn set_motion_database_settings(&mut self, settings: MotionSearchSettings) -> EditorCommandResult;
}

impl MotionDatabaseEditing for EditorSession {
    fn motion_database_snapshot(&self) -> Option<MotionDatabaseEditorSnapshot> {
        draft_snapshot::<MotionDatabaseEditorSession>(self)
    }

    fn has_unsaved_motion_database(&self) -> bool {
        has_unsaved_draft::<MotionDatabaseEditorSession>(self)
    }

    fn open_motion_database(&mut self, asset_id: AssetId) -> EditorCommandResult {
        open_draft::<MotionDatabaseEditorSession>(self, asset_id)
    }

    fn create_motion_database(&mut self, name: &str, clip: AssetId) -> EditorCommandResult {
        create_draft_with::<MotionDatabaseEditorSession>(self, |service, state| {
            let asset_id = project::create_motion_database_asset(service, state, name, clip)?;
            Ok((None, asset_id))
        })
    }

    fn edit_motion_database(&mut self, edit: MotionDatabaseEdit) -> EditorCommandResult {
        edit_draft::<MotionDatabaseEditorSession>(self, |draft| draft.document().edited(edit))
    }

    fn set_motion_database_clip_map(&mut self, index: usize, map: Option<AssetId>) -> EditorCommandResult {
        let Some(draft) = draft_ref::<MotionDatabaseEditorSession>(self) else {
            return report_draft_error::<MotionDatabaseEditorSession>(
                self,
                MotionDatabaseAuthoringError::NoOpenDatabase,
            );
        };
        let Some(entry) = draft.document().source().clips.get(index).copied() else {
            return report_draft_error::<MotionDatabaseEditorSession>(
                self,
                MotionDatabaseAuthoringError::ClipIndex(index),
            );
        };
        let retarget = match map {
            Some(map) => match read_motion_database_retarget(self, map) {
                Ok(retarget) => Some(retarget),
                Err(error) => return report_draft_error::<MotionDatabaseEditorSession>(self, error),
            },
            None => None,
        };
        self.edit_motion_database(MotionDatabaseEdit::SetClip {
            index,
            clip: MotionDatabaseClip { retarget, ..entry },
        })
    }

    fn undo_motion_database_draft(&mut self) -> EditorCommandResult {
        undo_draft::<MotionDatabaseEditorSession>(self)
    }

    fn redo_motion_database_draft(&mut self) -> EditorCommandResult {
        redo_draft::<MotionDatabaseEditorSession>(self)
    }

    fn reload_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        reload_draft::<MotionDatabaseEditorSession>(self, discard_unsaved)
    }

    fn close_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        close_draft::<MotionDatabaseEditorSession>(self, discard_unsaved)
    }

    fn apply_motion_database(&mut self) -> EditorCommandResult {
        apply_draft::<MotionDatabaseEditorSession>(self)
    }

    fn scrub_motion_database_preview(&mut self, time: f32) -> EditorCommandResult {
        with_draft_action::<MotionDatabaseEditorSession>(self, "Scrubbed motion database preview.", |draft| {
            draft.scrub_preview(time)?;
            Ok(true)
        })
    }

    fn set_motion_database_settings(&mut self, settings: MotionSearchSettings) -> EditorCommandResult {
        with_draft_action::<MotionDatabaseEditorSession>(self, "Updated motion search.", |draft| {
            draft.set_settings(settings)
        })
    }
}

fn read_motion_database_retarget(
    session: &EditorSession,
    map: AssetId,
) -> Result<crate::motion_database_authoring::MotionDatabaseRetarget, MotionDatabaseAuthoringError> {
    let service = session.project_import_service()?;
    project::read_motion_database_retarget(Path::new(session.project_path()), service.target(), map)
}
