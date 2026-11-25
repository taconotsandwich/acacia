use std::path::Path;

use acacia_core::AssetId;

use crate::project;
use crate::retarget_authoring::{
    RetargetAuthoringError, RetargetEditorSession, RetargetEditorSnapshot, RetargetMapDocument,
    RetargetMapEdit, RetargetMotionPreview,
};
use acacia_editor::project::EditorProjectError;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewPrompt, PreviewSubject,
    project_error_kind,
};
use acacia_editor::state::{EditorPanelSnapshot, SkeletonPoseView};

const REFRESH: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[cfg(test)]
#[path = "../tests/session/retarget.rs"]
mod tests;

/// The open draft is a preview of its map asset. It outlives what the session
/// does around it, and answers for itself when its source changes.
impl PreviewHooks for RetargetEditorSession {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        if event != PreviewEvent::AssetReplaced {
            return PreviewDisposition::Keep;
        }
        if self.is_dirty() {
            // A skeleton's reimport leaves the saved revision standing. Otherwise keep
            // the draft: apply rejects its old saved revision until an explicit reload.
            let saved =
                std::fs::read(self.source_path()).is_ok_and(|bytes| bytes == self.saved_bytes());
            if !saved {
                session.edit_context().report_warn(
                    "The retarget source changed. The unsaved draft was retained; reload it before applying.",
                    "retarget",
                );
            }
        } else {
            match project::open_retarget_map_source(session.editor_state(), self.asset_id()) {
                Ok((path, document)) => {
                    // A reimport leaves the source alone, and with it the motion preview.
                    if path != self.source_path() || document.source_bytes() != self.saved_bytes() {
                        *self = RetargetEditorSession::new(self.asset_id(), path, document);
                    }
                }
                // Undoing creation removed this clean document. Its draft has no
                // unsaved work to retain; a later redo restores the authored asset.
                Err(_) if !self.source_path().is_file() => return PreviewDisposition::TearDown,
                Err(error) => {
                    report_retarget_error(session, error);
                }
            }
        }
        check_draft(session, self).store(self);
        PreviewDisposition::Keep
    }

    fn unsaved(&self) -> Option<PreviewPrompt> {
        self.is_dirty().then_some(PreviewPrompt {
            title: "Unapplied Retarget Map",
            description: "Apply the retarget draft? No discards it; Cancel keeps editing.",
        })
    }

    fn apply(&mut self, session: &mut EditorSession) -> EditorCommandResult {
        let outcome = session.edit_context().project(|service, state| {
            project::commit_retarget_map_edit(
                service,
                state,
                self.asset_id(),
                self.source_path(),
                self.saved_bytes(),
                self.document(),
            )
        });
        match outcome {
            Ok(operation) => {
                let changed = operation.has_effect();
                if changed {
                    // This preview is out of the registry while its hook runs, so
                    // its own write does not come back to it as a replacement.
                    session.edit_context().record(operation);
                }
                self.mark_applied();
                check_draft(session, self).store(self);
                retarget_success("Applied retarget map.", changed)
            }
            Err(error) => report_retarget_error(session, error),
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.extensions.insert(self.snapshot());
    }

    fn watched_assets(&self) -> Vec<AssetId> {
        self.dependencies()
    }
}

/// What the project says about a draft, read while the draft is only borrowed
/// and stored once it can be changed.
struct DraftCheck {
    validation: Result<(), String>,
    source: Option<SkeletonPoseView>,
    target: Option<SkeletonPoseView>,
    preview: Option<(
        AssetId,
        Result<RetargetMotionPreview, RetargetAuthoringError>,
    )>,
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
            RetargetMapDocument::check_saved_source(
                draft.saved_bytes(),
                &std::fs::read(draft.source_path())?,
            )?;
            project::read_retarget_skeletons(
                Path::new(session.project_path()),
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

    fn create_retarget_map(
        &mut self,
        name: &str,
        source: AssetId,
        target: AssetId,
    ) -> EditorCommandResult;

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
        retarget_draft(self).map(RetargetEditorSession::snapshot)
    }

    fn has_unsaved_retarget(&self) -> bool {
        retarget_draft(self).is_some_and(RetargetEditorSession::is_dirty)
    }

    fn open_retarget_map(&mut self, asset_id: AssetId) -> EditorCommandResult {
        if retarget_draft(self).is_some_and(|draft| draft.asset_id() == asset_id) {
            return retarget_success("Retarget map is already open.", false);
        }
        if self.has_unsaved_retarget() {
            return report_retarget_error(self, RetargetAuthoringError::UnsavedDraft);
        }
        match project::open_retarget_map_source(self.editor_state(), asset_id) {
            Ok((path, document)) => {
                if let Some((owner, _)) = self.preview::<RetargetEditorSession>() {
                    self.close_preview(owner);
                }
                open_retarget_preview(self, RetargetEditorSession::new(asset_id, path, document));
                validate_retarget_draft(self);
                retarget_success("Opened retarget map.", true)
            }
            Err(error) => report_retarget_error(self, error),
        }
    }

    fn create_retarget_map(
        &mut self,
        name: &str,
        source: AssetId,
        target: AssetId,
    ) -> EditorCommandResult {
        if self.has_unsaved_retarget() {
            return report_retarget_error(self, RetargetAuthoringError::UnsavedDraft);
        }
        let outcome = self.edit_context().project(|service, state| {
            project::create_retarget_map(service, state, name, source, target)
        });
        match outcome {
            Ok((operation, asset_id)) => {
                // Journaled before the new map opens: a preview of another map
                // is not what this operation touched.
                self.edit_context().record(operation);
                self.set_asset_browser_folder("animations");
                self.select_asset(&asset_id.to_string());
                self.open_retarget_map(asset_id)
            }
            Err(error) => report_retarget_error(self, error),
        }
    }

    fn edit_retarget_map(&mut self, edit: RetargetMapEdit) -> EditorCommandResult {
        let Some(draft) = retarget_draft_mut(self) else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        match draft.document().edited(edit) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                validate_retarget_draft(self);
                retarget_success("Updated retarget draft.", changed)
            }
            Err(error) => report_retarget_error(self, error),
        }
    }

    fn retarget_match_exact_paths(&mut self) -> EditorCommandResult {
        validate_retarget_draft(self);
        let Some(draft) = retarget_draft_mut(self) else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        let snapshot = draft.snapshot();
        let (Some(source), Some(target)) = (snapshot.source_skeleton, snapshot.target_skeleton)
        else {
            return report_retarget_error(
                self,
                RetargetAuthoringError::Source(
                    "both imported skeletons must be available before matching paths".into(),
                ),
            );
        };
        match draft.document().match_exact_paths(&source, &target) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                validate_retarget_draft(self);
                retarget_success("Matched unambiguous full bone paths.", changed)
            }
            Err(error) => report_retarget_error(self, error),
        }
    }

    fn undo_retarget_draft(&mut self) -> EditorCommandResult {
        let changed = retarget_draft_mut(self).is_some_and(RetargetEditorSession::undo);
        validate_retarget_draft(self);
        retarget_success("Undid retarget draft edit.", changed)
    }

    fn redo_retarget_draft(&mut self) -> EditorCommandResult {
        let changed = retarget_draft_mut(self).is_some_and(RetargetEditorSession::redo);
        validate_retarget_draft(self);
        retarget_success("Redid retarget draft edit.", changed)
    }

    fn reload_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_retarget() && !discard_unsaved {
            return report_retarget_error(self, RetargetAuthoringError::UnsavedDraft);
        }
        let Some(draft) = retarget_draft(self) else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        let asset_id = draft.asset_id();
        match project::open_retarget_map_source(self.editor_state(), asset_id) {
            Ok((path, document)) => {
                *retarget_draft_mut(self).expect("draft exists") =
                    RetargetEditorSession::new(asset_id, path, document);
                validate_retarget_draft(self);
                retarget_success("Reloaded retarget map.", true)
            }
            Err(error) => report_retarget_error(self, error),
        }
    }

    fn close_retarget_map(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_retarget() && !discard_unsaved {
            return report_retarget_error(self, RetargetAuthoringError::UnsavedDraft);
        }
        let Some((owner, _)) = self.preview::<RetargetEditorSession>() else {
            return retarget_success("Closed retarget map.", false);
        };
        self.close_preview(owner);
        retarget_success("Closed retarget map.", true)
    }

    fn apply_retarget_map(&mut self) -> EditorCommandResult {
        let Some((owner, _)) = self.preview::<RetargetEditorSession>() else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        self.apply_preview(owner)
    }

    fn validate_retarget_map(&mut self) -> EditorCommandResult {
        validate_retarget_draft(self);
        let Some(draft) = retarget_draft(self) else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        match draft.snapshot().validation {
            Ok(()) => retarget_success("Retarget map is valid.", true),
            Err(error) => report_retarget_error(self, RetargetAuthoringError::Source(error)),
        }
    }

    fn set_retarget_preview_clip(&mut self, clip_id: AssetId) -> EditorCommandResult {
        let Some(draft) = retarget_draft(self) else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        let preview = read_draft_preview(self, draft, clip_id);
        let draft = retarget_draft_mut(self).expect("draft exists");
        match draft.set_preview(clip_id, preview) {
            Ok(()) => retarget_success("Updated retarget motion preview.", true),
            Err(error) => report_retarget_error(self, error),
        }
    }

    fn clear_retarget_preview(&mut self) -> EditorCommandResult {
        let Some(draft) = retarget_draft_mut(self) else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        let changed = draft.clear_preview();
        retarget_success("Cleared retarget motion preview.", changed)
    }

    fn scrub_retarget_preview(&mut self, time: f32) -> EditorCommandResult {
        let Some(draft) = retarget_draft_mut(self) else {
            return report_retarget_error(self, RetargetAuthoringError::NoOpenMap);
        };
        match draft.scrub_preview(time) {
            Ok(()) => retarget_success("Scrubbed retarget motion preview.", true),
            Err(error) => report_retarget_error(self, error),
        }
    }
}

fn retarget_draft(session: &EditorSession) -> Option<&RetargetEditorSession> {
    let (_, draft) = session.preview::<RetargetEditorSession>()?;
    Some(draft)
}

fn retarget_draft_mut(session: &mut EditorSession) -> Option<&mut RetargetEditorSession> {
    let (_, draft) = session.preview_mut::<RetargetEditorSession>()?;
    Some(draft)
}

fn open_retarget_preview(session: &mut EditorSession, draft: RetargetEditorSession) {
    let subject = PreviewSubject::Asset(draft.asset_id());
    session.open_preview("retarget", subject, Box::new(draft));
}

fn validate_retarget_draft(session: &mut EditorSession) {
    let Some(draft) = retarget_draft(session) else {
        return;
    };
    let check = check_draft(session, draft);
    check.store(retarget_draft_mut(session).expect("draft exists"));
}

fn retarget_success(message: &str, changed: bool) -> EditorCommandResult {
    if changed {
        EditorCommandResult::succeeded(message, "retarget", REFRESH.to_vec())
    } else {
        EditorCommandResult::no_op(message, "retarget", REFRESH.to_vec())
    }
}

fn report_retarget_error(
    session: &mut EditorSession,
    error: RetargetAuthoringError,
) -> EditorCommandResult {
    let kind = match &error {
        RetargetAuthoringError::Project(error) => project_error_kind(error),
        RetargetAuthoringError::Io(_) => EditorCommandErrorKind::Io,
        RetargetAuthoringError::NoOpenMap | RetargetAuthoringError::UnsavedDraft => {
            EditorCommandErrorKind::State
        }
        RetargetAuthoringError::ExternalSourceChange => EditorCommandErrorKind::Asset,
        _ => EditorCommandErrorKind::Validation,
    };
    let message = error.to_string();
    // An apply that stops in its import belongs to what stopped it, as a
    // reimport's failure does, and the panel names it from there.
    let scoped = match &error {
        RetargetAuthoringError::Project(EditorProjectError::Import(failure)) => {
            session.edit_context().record_import_failure(failure)
        }
        _ => false,
    };
    if !scoped {
        session.edit_context().report_error(&message, "retarget");
    }
    EditorCommandResult::failed(message, "retarget", kind, REFRESH.to_vec())
}
