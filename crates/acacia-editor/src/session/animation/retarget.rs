use std::path::Path;

use acacia_core::AssetId;

use crate::project::{self, EditorProjectError};
use crate::retarget_authoring::{
    RetargetAuthoringError, RetargetEditorSession, RetargetEditorSnapshot, RetargetMapDocument,
    RetargetMapEdit, RetargetMotionPreview,
};
use crate::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewPrompt, PreviewSubject,
    project_error_kind,
};
use crate::state::{EditorPanelSnapshot, SkeletonPoseView};

const REFRESH: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[cfg(test)]
#[path = "../../tests/session/retarget.rs"]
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
                session.workspace.state.report_warn(
                    "The retarget source changed. The unsaved draft was retained; reload it before applying.",
                    "retarget",
                );
            }
        } else {
            match project::open_retarget_map_source(&session.workspace.state, self.asset_id()) {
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
                    session.report_retarget_error(error);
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
        let service = match session.project_import_service() {
            Ok(service) => service,
            Err(error) => return session.report_retarget_error(error.into()),
        };
        let outcome = project::commit_retarget_map_edit(
            &service,
            &mut session.workspace.state,
            self.asset_id(),
            self.source_path(),
            self.saved_bytes(),
            self.document(),
        );
        match outcome {
            Ok(operation) => {
                let changed = operation.has_effect();
                if changed {
                    // This preview is out of the registry while its hook runs, so
                    // its own write does not come back to it as a replacement.
                    session.record_asset_operation(operation);
                }
                self.mark_applied();
                check_draft(session, self).store(self);
                session.retarget_success("Applied retarget map.", changed)
            }
            Err(error) => session.report_retarget_error(error),
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.retarget_panel = Some(self.snapshot());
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

impl EditorSession {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    pub fn retarget_snapshot(&self) -> Option<RetargetEditorSnapshot> {
        self.retarget_draft().map(RetargetEditorSession::snapshot)
    }

    pub fn has_unsaved_retarget(&self) -> bool {
        self.retarget_draft()
            .is_some_and(RetargetEditorSession::is_dirty)
    }

    pub fn open_retarget_map(&mut self, asset_id: AssetId) -> EditorCommandResult {
        if self
            .retarget_draft()
            .is_some_and(|draft| draft.asset_id() == asset_id)
        {
            return self.retarget_success("Retarget map is already open.", false);
        }
        if self.has_unsaved_retarget() {
            return self.report_retarget_error(RetargetAuthoringError::UnsavedDraft);
        }
        match project::open_retarget_map_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                if let Some((owner, _)) = self.preview::<RetargetEditorSession>() {
                    self.close_preview(owner);
                }
                self.open_retarget_preview(RetargetEditorSession::new(asset_id, path, document));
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
                // Journaled before the new map opens: a preview of another map
                // is not what this operation touched.
                self.record_asset_operation(operation);
                self.set_asset_browser_folder("animations");
                self.select_asset(&asset_id.to_string());
                self.open_retarget_map(asset_id)
            }
            Err(error) => self.report_retarget_error(error),
        }
    }

    pub fn edit_retarget_map(&mut self, edit: RetargetMapEdit) -> EditorCommandResult {
        let Some(draft) = self.retarget_draft_mut() else {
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
        let Some(draft) = self.retarget_draft_mut() else {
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
            .retarget_draft_mut()
            .is_some_and(RetargetEditorSession::undo);
        self.validate_retarget_draft();
        self.retarget_success("Undid retarget draft edit.", changed)
    }

    pub fn redo_retarget_draft(&mut self) -> EditorCommandResult {
        let changed = self
            .retarget_draft_mut()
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
        let Some(draft) = self.retarget_draft() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        let asset_id = draft.asset_id();
        match project::open_retarget_map_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                *self.retarget_draft_mut().expect("draft exists") =
                    RetargetEditorSession::new(asset_id, path, document);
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
        let Some((owner, _)) = self.preview::<RetargetEditorSession>() else {
            return self.retarget_success("Closed retarget map.", false);
        };
        self.close_preview(owner);
        self.retarget_success("Closed retarget map.", true)
    }

    pub fn apply_retarget_map(&mut self) -> EditorCommandResult {
        let Some((owner, _)) = self.preview::<RetargetEditorSession>() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        self.apply_preview(owner)
    }

    pub fn validate_retarget_map(&mut self) -> EditorCommandResult {
        self.validate_retarget_draft();
        let Some(draft) = self.retarget_draft() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        match draft.snapshot().validation {
            Ok(()) => self.retarget_success("Retarget map is valid.", true),
            Err(error) => self.report_retarget_error(RetargetAuthoringError::Source(error)),
        }
    }

    pub fn set_retarget_preview_clip(&mut self, clip_id: AssetId) -> EditorCommandResult {
        let Some(draft) = self.retarget_draft() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        let preview = read_draft_preview(self, draft, clip_id);
        let draft = self.retarget_draft_mut().expect("draft exists");
        match draft.set_preview(clip_id, preview) {
            Ok(()) => self.retarget_success("Updated retarget motion preview.", true),
            Err(error) => self.report_retarget_error(error),
        }
    }

    /// Back to comparing the two rest poses.
    pub fn clear_retarget_preview(&mut self) -> EditorCommandResult {
        let Some(draft) = self.retarget_draft_mut() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        let changed = draft.clear_preview();
        self.retarget_success("Cleared retarget motion preview.", changed)
    }

    pub fn scrub_retarget_preview(&mut self, time: f32) -> EditorCommandResult {
        let Some(draft) = self.retarget_draft_mut() else {
            return self.report_retarget_error(RetargetAuthoringError::NoOpenMap);
        };
        match draft.scrub_preview(time) {
            Ok(()) => self.retarget_success("Scrubbed retarget motion preview.", true),
            Err(error) => self.report_retarget_error(error),
        }
    }

    fn retarget_draft(&self) -> Option<&RetargetEditorSession> {
        let (_, draft) = self.preview::<RetargetEditorSession>()?;
        Some(draft)
    }

    fn retarget_draft_mut(&mut self) -> Option<&mut RetargetEditorSession> {
        let (_, draft) = self.preview_mut::<RetargetEditorSession>()?;
        Some(draft)
    }

    fn open_retarget_preview(&mut self, draft: RetargetEditorSession) {
        let subject = PreviewSubject::Asset(draft.asset_id());
        self.open_preview("retarget", subject, Box::new(draft));
    }

    fn validate_retarget_draft(&mut self) {
        let Some(draft) = self.retarget_draft() else {
            return;
        };
        let check = check_draft(self, draft);
        check.store(self.retarget_draft_mut().expect("draft exists"));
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
                self.record_import_failure_diagnostic(failure)
            }
            _ => false,
        };
        if !scoped {
            self.workspace.state.report_error(&message, "retarget");
        }
        EditorCommandResult::failed(message, "retarget", kind, REFRESH.to_vec())
    }
}
