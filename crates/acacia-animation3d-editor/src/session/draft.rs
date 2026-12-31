//! Shared preview-lifecycle and command controllers for animation3d draft
//! editors (montage, motion database, retarget map).

use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::authoring_draft::DraftDocument;
use acacia_editor::project::{AssetFilesystemOperation, EditorProjectError};
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, PreviewDisposition, PreviewEvent,
    PreviewHooks, PreviewPrompt, PreviewSubject, project_error_kind,
};
use acacia_editor::state::{EditorPanelSnapshot, EditorState};

pub(crate) const DRAFT_REFRESH: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

pub(crate) fn draft_success(topic: &'static str, message: &str, changed: bool) -> EditorCommandResult {
    if changed {
        EditorCommandResult::succeeded(message, topic, DRAFT_REFRESH.to_vec())
    } else {
        EditorCommandResult::no_op(message, topic, DRAFT_REFRESH.to_vec())
    }
}

pub(crate) fn base_project_error_kind(error: &EditorProjectError) -> EditorCommandErrorKind {
    project_error_kind(error)
}

pub(crate) trait DraftPreviewSpec: PreviewHooks + Sized + 'static {
    type Document: DraftDocument;
    type Snapshot: acacia_editor::state::SnapshotExtension;
    type CheckOutput;
    type Error: std::fmt::Display + From<EditorProjectError>;

    const PREVIEW_KIND: &'static str;
    const TOPIC: &'static str;
    const UNSAVED_TITLE: &'static str;
    const UNSAVED_DESCRIPTION: &'static str;
    const UNSAVED_SOURCE_WARN: &'static str;
    const ALREADY_OPEN_MESSAGE: &'static str;
    const OPENED_MESSAGE: &'static str;
    const UPDATED_MESSAGE: &'static str;
    const UNDONE_MESSAGE: &'static str;
    const REDONE_MESSAGE: &'static str;
    const RELOADED_MESSAGE: &'static str;
    const CLOSED_MESSAGE: &'static str;
    const APPLIED_MESSAGE: &'static str;
    const CHECK_SOURCE_BEFORE_DIRTY_WARN: bool;

    fn new_session(asset_id: AssetId, path: PathBuf, document: Self::Document) -> Self;
    fn asset_id(&self) -> AssetId;
    fn source_path(&self) -> &Path;
    fn saved_bytes(&self) -> &[u8];
    fn document(&self) -> &Self::Document;
    fn is_dirty(&self) -> bool;
    fn replace_draft(&mut self, document: Self::Document) -> bool;
    fn undo_draft(&mut self) -> bool;
    fn redo_draft(&mut self) -> bool;
    fn mark_applied(&mut self);
    fn reload_draft(&mut self, path: PathBuf, document: Self::Document);
    fn snapshot(&self) -> Self::Snapshot;
    fn read_check(session: &EditorSession, draft: &Self) -> Self::CheckOutput;
    fn store_check(&mut self, check: Self::CheckOutput);

    fn unsaved_error() -> Self::Error;
    fn no_open_error() -> Self::Error;
    fn error_kind(error: &Self::Error) -> EditorCommandErrorKind;

    fn open_source(state: &EditorState, asset_id: AssetId) -> Result<(PathBuf, Self::Document), Self::Error>;
    fn commit_source(
        service: &ProjectImportService,
        state: &mut EditorState,
        asset_id: AssetId,
        expected_path: &Path,
        saved_bytes: &[u8],
        candidate: &Self::Document,
    ) -> Result<AssetFilesystemOperation, Self::Error>;
}

pub(crate) fn report_draft_error<S: DraftPreviewSpec>(
    session: &mut EditorSession,
    error: S::Error,
) -> EditorCommandResult {
    let kind = S::error_kind(&error);
    let message = error.to_string();
    session.edit_context().report_error(&message, S::TOPIC);
    EditorCommandResult::failed(message, S::TOPIC, kind, DRAFT_REFRESH.to_vec())
}

pub(crate) fn draft_ref<S: DraftPreviewSpec>(session: &EditorSession) -> Option<&S> {
    let (_, draft) = session.preview::<S>()?;
    Some(draft)
}

pub(crate) fn draft_mut<S: DraftPreviewSpec>(session: &mut EditorSession) -> Option<&mut S> {
    let (_, draft) = session.preview_mut::<S>()?;
    Some(draft)
}

pub(crate) fn check_draft<S: DraftPreviewSpec>(session: &mut EditorSession) {
    let Some(draft) = draft_ref::<S>(session) else {
        return;
    };
    let check = S::read_check(session, draft);
    draft_mut::<S>(session).expect("draft exists").store_check(check);
}

pub(crate) fn draft_on_event<S: DraftPreviewSpec>(
    draft: &mut S,
    event: PreviewEvent,
    session: &mut EditorSession,
) -> PreviewDisposition {
    if event != PreviewEvent::AssetReplaced {
        return PreviewDisposition::Keep;
    }
    if draft.is_dirty() {
        let should_warn = if S::CHECK_SOURCE_BEFORE_DIRTY_WARN {
            std::fs::read(draft.source_path()).ok().as_deref() != Some(draft.saved_bytes())
        } else {
            true
        };
        if should_warn {
            session.edit_context().report_warn(S::UNSAVED_SOURCE_WARN, S::TOPIC);
        }
    } else {
        match S::open_source(session.editor_state(), draft.asset_id()) {
            Ok((path, document)) => {
                if path != draft.source_path() || document.source_bytes() != draft.saved_bytes() {
                    draft.reload_draft(path, document);
                }
            }
            // Deleting/undoing creation removes a clean document with no unsaved work.
            Err(_) if !draft.source_path().is_file() => return PreviewDisposition::TearDown,
            Err(error) => {
                report_draft_error::<S>(session, error);
            }
        }
    }
    let check = S::read_check(session, draft);
    draft.store_check(check);
    PreviewDisposition::Keep
}

pub(crate) fn draft_unsaved<S: DraftPreviewSpec>(draft: &S) -> Option<PreviewPrompt> {
    draft.is_dirty().then_some(PreviewPrompt {
        title: S::UNSAVED_TITLE,
        description: S::UNSAVED_DESCRIPTION,
    })
}

pub(crate) fn draft_apply<S: DraftPreviewSpec>(draft: &mut S, session: &mut EditorSession) -> EditorCommandResult {
    let asset_id = draft.asset_id();
    let expected_path = draft.source_path().to_path_buf();
    let saved_bytes = draft.saved_bytes().to_vec();
    let document = draft.document().clone();
    let outcome = session
        .edit_context()
        .project(|service, state| S::commit_source(service, state, asset_id, &expected_path, &saved_bytes, &document));
    match outcome {
        Ok(operation) => {
            let changed = operation.has_effect();
            if changed {
                // This preview is out of the registry while its hook runs, so
                // its own write does not come back to it as a replacement.
                session.edit_context().record(operation);
            }
            draft.mark_applied();
            let check = S::read_check(session, draft);
            draft.store_check(check);
            draft_success(S::TOPIC, S::APPLIED_MESSAGE, changed)
        }
        Err(error) => report_draft_error::<S>(session, error),
    }
}

pub(crate) fn draft_project<S: DraftPreviewSpec>(draft: &S, snapshot: &mut EditorPanelSnapshot) {
    snapshot.extensions.insert(draft.snapshot());
}

pub(crate) fn draft_snapshot<S: DraftPreviewSpec>(session: &EditorSession) -> Option<S::Snapshot> {
    draft_ref::<S>(session).map(S::snapshot)
}

pub(crate) fn has_unsaved_draft<S: DraftPreviewSpec>(session: &EditorSession) -> bool {
    draft_ref::<S>(session).is_some_and(S::is_dirty)
}

pub(crate) fn open_draft<S: DraftPreviewSpec>(session: &mut EditorSession, asset_id: AssetId) -> EditorCommandResult {
    if draft_ref::<S>(session).is_some_and(|draft| draft.asset_id() == asset_id) {
        return draft_success(S::TOPIC, S::ALREADY_OPEN_MESSAGE, false);
    }
    if has_unsaved_draft::<S>(session) {
        return report_draft_error::<S>(session, S::unsaved_error());
    }
    match S::open_source(session.editor_state(), asset_id) {
        Ok((path, document)) => {
            if let Some((owner, _)) = session.preview::<S>() {
                session.close_preview(owner);
            }
            let draft = S::new_session(asset_id, path, document);
            session.open_preview(S::PREVIEW_KIND, PreviewSubject::Asset(asset_id), Box::new(draft));
            check_draft::<S>(session);
            draft_success(S::TOPIC, S::OPENED_MESSAGE, true)
        }
        Err(error) => report_draft_error::<S>(session, error),
    }
}

/// What a draft's creator answers: the undo step that wrote the new asset,
/// and the asset.
type DraftCreated<E> = Result<(AssetFilesystemOperation, AssetId), E>;

/// Create the asset `name` with `create_fn`, select it and open its draft, as
/// one undo step named as the Create menu names one: undo takes the file and
/// the selection back, and the draft of a file that is gone closes.
pub(crate) fn create_draft_with<S: DraftPreviewSpec>(
    session: &mut EditorSession,
    name: &str,
    create_fn: impl FnOnce(&ProjectImportService, &mut EditorState) -> DraftCreated<S::Error>,
) -> EditorCommandResult {
    if has_unsaved_draft::<S>(session) {
        return report_draft_error::<S>(session, S::unsaved_error());
    }
    session.in_operation_scope(&format!("Create {}", name.trim()), |session| {
        match session.edit_context().project(create_fn) {
            Ok((operation, asset_id)) => {
                session.edit_context().record(operation);
                session.set_asset_browser_folder("animations");
                session.select_asset(&asset_id.to_string());
                open_draft::<S>(session, asset_id)
            }
            Err(error) => report_draft_error::<S>(session, error),
        }
    })
}

pub(crate) fn edit_draft_with_message<S: DraftPreviewSpec>(
    session: &mut EditorSession,
    build_next: impl FnOnce(&S) -> Result<S::Document, S::Error>,
    success_message: &str,
) -> EditorCommandResult {
    let Some(draft) = draft_ref::<S>(session) else {
        return report_draft_error::<S>(session, S::no_open_error());
    };
    match build_next(draft) {
        Ok(document) => {
            let changed = draft_mut::<S>(session).expect("draft exists").replace_draft(document);
            check_draft::<S>(session);
            draft_success(S::TOPIC, success_message, changed)
        }
        Err(error) => report_draft_error::<S>(session, error),
    }
}

pub(crate) fn edit_draft<S: DraftPreviewSpec>(
    session: &mut EditorSession,
    build_next: impl FnOnce(&S) -> Result<S::Document, S::Error>,
) -> EditorCommandResult {
    edit_draft_with_message(session, build_next, S::UPDATED_MESSAGE)
}

pub(crate) fn undo_draft<S: DraftPreviewSpec>(session: &mut EditorSession) -> EditorCommandResult {
    let changed = draft_mut::<S>(session).is_some_and(S::undo_draft);
    check_draft::<S>(session);
    draft_success(S::TOPIC, S::UNDONE_MESSAGE, changed)
}

pub(crate) fn redo_draft<S: DraftPreviewSpec>(session: &mut EditorSession) -> EditorCommandResult {
    let changed = draft_mut::<S>(session).is_some_and(S::redo_draft);
    check_draft::<S>(session);
    draft_success(S::TOPIC, S::REDONE_MESSAGE, changed)
}

pub(crate) fn reload_draft<S: DraftPreviewSpec>(
    session: &mut EditorSession,
    discard_unsaved: bool,
) -> EditorCommandResult {
    if has_unsaved_draft::<S>(session) && !discard_unsaved {
        return report_draft_error::<S>(session, S::unsaved_error());
    }
    let Some(draft) = draft_ref::<S>(session) else {
        return report_draft_error::<S>(session, S::no_open_error());
    };
    let asset_id = draft.asset_id();
    match S::open_source(session.editor_state(), asset_id) {
        Ok((path, document)) => {
            draft_mut::<S>(session)
                .expect("draft exists")
                .reload_draft(path, document);
            check_draft::<S>(session);
            draft_success(S::TOPIC, S::RELOADED_MESSAGE, true)
        }
        Err(error) => report_draft_error::<S>(session, error),
    }
}

pub(crate) fn close_draft<S: DraftPreviewSpec>(
    session: &mut EditorSession,
    discard_unsaved: bool,
) -> EditorCommandResult {
    if has_unsaved_draft::<S>(session) && !discard_unsaved {
        return report_draft_error::<S>(session, S::unsaved_error());
    }
    let Some((owner, _)) = session.preview::<S>() else {
        return draft_success(S::TOPIC, S::CLOSED_MESSAGE, false);
    };
    session.close_preview(owner);
    draft_success(S::TOPIC, S::CLOSED_MESSAGE, true)
}

pub(crate) fn apply_draft<S: DraftPreviewSpec>(session: &mut EditorSession) -> EditorCommandResult {
    let Some((owner, _)) = session.preview::<S>() else {
        return report_draft_error::<S>(session, S::no_open_error());
    };
    session.apply_preview(owner)
}

pub(crate) fn with_draft_action<S: DraftPreviewSpec>(
    session: &mut EditorSession,
    success_message: &str,
    action: impl FnOnce(&mut S) -> Result<bool, S::Error>,
) -> EditorCommandResult {
    let Some(draft) = draft_mut::<S>(session) else {
        return report_draft_error::<S>(session, S::no_open_error());
    };
    match action(draft) {
        Ok(changed) => draft_success(S::TOPIC, success_message, changed),
        Err(error) => report_draft_error::<S>(session, error),
    }
}
