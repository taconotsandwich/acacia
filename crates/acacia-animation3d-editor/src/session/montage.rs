use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::montage_authoring::{
    MontageAuthoringError, MontageDocument, MontageEdit, MontageEditorSession, MontageEditorSnapshot, MontagePlayer,
    MontagePreviewAction,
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
    draft_on_event, draft_project, draft_snapshot, draft_unsaved, edit_draft, has_unsaved_draft, open_draft,
    redo_draft, reload_draft, undo_draft, with_draft_action,
};

impl DraftPreviewSpec for MontageEditorSession {
    type Document = MontageDocument;
    type Snapshot = MontageEditorSnapshot;
    type CheckOutput = Result<MontagePlayer, MontageAuthoringError>;
    type Error = MontageAuthoringError;

    const PREVIEW_KIND: &'static str = "montage";
    const TOPIC: &'static str = "montage";
    const UNSAVED_TITLE: &'static str = "Unapplied Montage";
    const UNSAVED_DESCRIPTION: &'static str = "Apply the montage draft? No discards it; Cancel keeps editing.";
    const UNSAVED_SOURCE_WARN: &'static str =
        "The montage source changed. The unsaved draft was retained; reload it before applying.";
    const ALREADY_OPEN_MESSAGE: &'static str = "Montage is already open.";
    const OPENED_MESSAGE: &'static str = "Opened montage.";
    const UPDATED_MESSAGE: &'static str = "Updated montage draft.";
    const UNDONE_MESSAGE: &'static str = "Undid montage draft edit.";
    const REDONE_MESSAGE: &'static str = "Redid montage draft edit.";
    const RELOADED_MESSAGE: &'static str = "Reloaded montage.";
    const CLOSED_MESSAGE: &'static str = "Closed montage.";
    const APPLIED_MESSAGE: &'static str = "Applied montage.";
    const CHECK_SOURCE_BEFORE_DIRTY_WARN: bool = false;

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
        read_draft_player(session, draft)
    }
    fn store_check(&mut self, check: Self::CheckOutput) {
        self.set_checked(check);
    }
    fn unsaved_error() -> Self::Error {
        MontageAuthoringError::UnsavedDraft
    }
    fn no_open_error() -> Self::Error {
        MontageAuthoringError::NoOpenMontage
    }
    fn error_kind(error: &Self::Error) -> EditorCommandErrorKind {
        match error {
            MontageAuthoringError::Project(error) => base_project_error_kind(error),
            MontageAuthoringError::Io(_) => EditorCommandErrorKind::Io,
            MontageAuthoringError::NoOpenMontage | MontageAuthoringError::UnsavedDraft => EditorCommandErrorKind::State,
            MontageAuthoringError::ExternalSourceChange => EditorCommandErrorKind::Asset,
            _ => EditorCommandErrorKind::Validation,
        }
    }
    fn open_source(state: &EditorState, asset_id: AssetId) -> Result<(PathBuf, Self::Document), Self::Error> {
        project::open_montage_source(state, asset_id)
    }
    fn commit_source(
        service: &ProjectImportService,
        state: &mut EditorState,
        asset_id: AssetId,
        expected_path: &Path,
        saved_bytes: &[u8],
        candidate: &Self::Document,
    ) -> Result<AssetFilesystemOperation, Self::Error> {
        project::commit_montage_edit(service, state, asset_id, expected_path, saved_bytes, candidate)
    }
}

/// The open draft is a preview of its montage asset. Its playback runs on a
/// private animator, so nothing in a world or a running game has to be restored
/// when it ends, and Play can start and stop around it.
impl PreviewHooks for MontageEditorSession {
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
}

fn read_draft_player(
    session: &EditorSession,
    draft: &MontageEditorSession,
) -> Result<MontagePlayer, MontageAuthoringError> {
    let service = session.project_import_service()?;
    MontageDocument::check_saved_source(draft.saved_bytes(), &std::fs::read(draft.source_path())?)?;
    project::read_montage_player(Path::new(session.project_path()), service.target(), draft.document())
}

/// The montage editor: its draft, the draft's preview, and applying it to the source.
pub trait MontageEditing {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    fn montage_snapshot(&self) -> Option<MontageEditorSnapshot>;

    fn has_unsaved_montage(&self) -> bool;

    fn open_montage(&mut self, asset_id: AssetId) -> EditorCommandResult;

    /// A new montage plays all of `clip` once, and opens for editing.
    fn create_montage(&mut self, name: &str, clip: AssetId) -> EditorCommandResult;

    fn edit_montage(&mut self, edit: MontageEdit) -> EditorCommandResult;

    fn undo_montage_draft(&mut self) -> EditorCommandResult;

    fn redo_montage_draft(&mut self) -> EditorCommandResult;

    /// Explicit discard reloads the current source, not a stale saved copy.
    /// An unreadable source leaves the draft intact so edits remain recoverable.
    fn reload_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn close_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn apply_montage(&mut self) -> EditorCommandResult;

    fn scrub_montage_preview(&mut self, time: f32) -> EditorCommandResult;

    fn request_montage_preview(&mut self, action: MontagePreviewAction) -> EditorCommandResult;

    fn restart_montage_preview(&mut self) -> EditorCommandResult;
}

impl MontageEditing for EditorSession {
    fn montage_snapshot(&self) -> Option<MontageEditorSnapshot> {
        draft_snapshot::<MontageEditorSession>(self)
    }

    fn has_unsaved_montage(&self) -> bool {
        has_unsaved_draft::<MontageEditorSession>(self)
    }

    fn open_montage(&mut self, asset_id: AssetId) -> EditorCommandResult {
        open_draft::<MontageEditorSession>(self, asset_id)
    }

    fn create_montage(&mut self, name: &str, clip: AssetId) -> EditorCommandResult {
        create_draft_with::<MontageEditorSession>(self, |service, state| {
            let asset_id = project::create_montage_asset(service, state, name, clip)?;
            Ok((None, asset_id))
        })
    }

    fn edit_montage(&mut self, edit: MontageEdit) -> EditorCommandResult {
        edit_draft::<MontageEditorSession>(self, |draft| draft.document().edited(edit))
    }

    fn undo_montage_draft(&mut self) -> EditorCommandResult {
        undo_draft::<MontageEditorSession>(self)
    }

    fn redo_montage_draft(&mut self) -> EditorCommandResult {
        redo_draft::<MontageEditorSession>(self)
    }

    fn reload_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        reload_draft::<MontageEditorSession>(self, discard_unsaved)
    }

    fn close_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        close_draft::<MontageEditorSession>(self, discard_unsaved)
    }

    fn apply_montage(&mut self) -> EditorCommandResult {
        apply_draft::<MontageEditorSession>(self)
    }

    fn scrub_montage_preview(&mut self, time: f32) -> EditorCommandResult {
        with_draft_action::<MontageEditorSession>(self, "Scrubbed montage preview.", |draft| {
            draft.scrub_preview(time)?;
            Ok(true)
        })
    }

    fn request_montage_preview(&mut self, action: MontagePreviewAction) -> EditorCommandResult {
        with_draft_action::<MontageEditorSession>(self, "Updated montage preview.", |draft| {
            draft.request_preview(action)?;
            Ok(true)
        })
    }

    fn restart_montage_preview(&mut self) -> EditorCommandResult {
        with_draft_action::<MontageEditorSession>(self, "Restarted montage preview.", |draft| {
            draft.restart_preview()?;
            Ok(true)
        })
    }
}
