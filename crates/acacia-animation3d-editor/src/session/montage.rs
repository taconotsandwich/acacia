use std::path::Path;

use acacia_core::AssetId;

use crate::montage_authoring::{
    MontageAuthoringError, MontageDocument, MontageEdit, MontageEditorSession,
    MontageEditorSnapshot, MontagePlayer, MontagePreviewAction,
};
use crate::project;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewPrompt, PreviewSubject,
    project_error_kind,
};
use acacia_editor::state::EditorPanelSnapshot;

const REFRESH: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

/// The open draft is a preview of its montage asset. Its playback runs on a
/// private animator, so nothing in a world or a running game has to be restored
/// when it ends, and Play can start and stop around it.
impl PreviewHooks for MontageEditorSession {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        if event != PreviewEvent::AssetReplaced {
            return PreviewDisposition::Keep;
        }
        if self.is_dirty() {
            // Keep the draft. Apply will reject its old saved revision until an explicit reload.
            session.edit_context().report_warn(
                "The montage source changed. The unsaved draft was retained; reload it before applying.",
                "montage",
            );
        } else {
            match project::open_montage_source(session.editor_state(), self.asset_id()) {
                Ok((path, document)) => {
                    if path != self.source_path() || document.source_bytes() != self.saved_bytes() {
                        self.reload(path, document);
                    }
                }
                // Undoing creation removed this clean document. Its draft has no
                // unsaved work to retain; a later redo restores the authored asset.
                Err(_) if !self.source_path().is_file() => return PreviewDisposition::TearDown,
                Err(error) => {
                    report_montage_error(session, error);
                }
            }
        }
        // A replaced clip can change what the draft plays even when its source did not.
        self.set_checked(read_draft_player(session, self));
        PreviewDisposition::Keep
    }

    fn unsaved(&self) -> Option<PreviewPrompt> {
        self.is_dirty().then_some(PreviewPrompt {
            title: "Unapplied Montage",
            description: "Apply the montage draft? No discards it; Cancel keeps editing.",
        })
    }

    fn apply(&mut self, session: &mut EditorSession) -> EditorCommandResult {
        let outcome = session.edit_context().project(|service, state| {
            project::commit_montage_edit(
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
                self.set_checked(read_draft_player(session, self));
                montage_success("Applied montage.", changed)
            }
            Err(error) => report_montage_error(session, error),
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.extensions.insert(self.snapshot());
    }
}

fn read_draft_player(
    session: &EditorSession,
    draft: &MontageEditorSession,
) -> Result<MontagePlayer, MontageAuthoringError> {
    let service = session.project_import_service()?;
    MontageDocument::check_saved_source(draft.saved_bytes(), &std::fs::read(draft.source_path())?)?;
    project::read_montage_player(
        Path::new(session.project_path()),
        service.target(),
        draft.document(),
    )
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
        montage_draft(self).map(MontageEditorSession::snapshot)
    }

    fn has_unsaved_montage(&self) -> bool {
        montage_draft(self).is_some_and(MontageEditorSession::is_dirty)
    }

    fn open_montage(&mut self, asset_id: AssetId) -> EditorCommandResult {
        if montage_draft(self).is_some_and(|draft| draft.asset_id() == asset_id) {
            return montage_success("Montage is already open.", false);
        }
        if self.has_unsaved_montage() {
            return report_montage_error(self, MontageAuthoringError::UnsavedDraft);
        }
        match project::open_montage_source(self.editor_state(), asset_id) {
            Ok((path, document)) => {
                if let Some((owner, _)) = self.preview::<MontageEditorSession>() {
                    self.close_preview(owner);
                }
                let draft = MontageEditorSession::new(asset_id, path, document);
                let subject = PreviewSubject::Asset(asset_id);
                self.open_preview("montage", subject, Box::new(draft));
                check_montage_draft(self);
                montage_success("Opened montage.", true)
            }
            Err(error) => report_montage_error(self, error),
        }
    }

    fn create_montage(&mut self, name: &str, clip: AssetId) -> EditorCommandResult {
        if self.has_unsaved_montage() {
            return report_montage_error(self, MontageAuthoringError::UnsavedDraft);
        }
        let outcome = self
            .edit_context()
            .project(|service, state| project::create_montage_asset(service, state, name, clip));
        match outcome {
            Ok(asset_id) => {
                self.set_asset_browser_folder("animations");
                self.select_asset(&asset_id.to_string());
                self.open_montage(asset_id)
            }
            Err(error) => report_montage_error(self, error),
        }
    }

    fn edit_montage(&mut self, edit: MontageEdit) -> EditorCommandResult {
        let Some(draft) = montage_draft_mut(self) else {
            return report_montage_error(self, MontageAuthoringError::NoOpenMontage);
        };
        match draft.document().edited(edit) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                check_montage_draft(self);
                montage_success("Updated montage draft.", changed)
            }
            Err(error) => report_montage_error(self, error),
        }
    }

    fn undo_montage_draft(&mut self) -> EditorCommandResult {
        let changed = montage_draft_mut(self).is_some_and(MontageEditorSession::undo);
        check_montage_draft(self);
        montage_success("Undid montage draft edit.", changed)
    }

    fn redo_montage_draft(&mut self) -> EditorCommandResult {
        let changed = montage_draft_mut(self).is_some_and(MontageEditorSession::redo);
        check_montage_draft(self);
        montage_success("Redid montage draft edit.", changed)
    }

    fn reload_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_montage() && !discard_unsaved {
            return report_montage_error(self, MontageAuthoringError::UnsavedDraft);
        }
        let Some(draft) = montage_draft(self) else {
            return report_montage_error(self, MontageAuthoringError::NoOpenMontage);
        };
        let asset_id = draft.asset_id();
        match project::open_montage_source(self.editor_state(), asset_id) {
            Ok((path, document)) => {
                montage_draft_mut(self)
                    .expect("draft exists")
                    .reload(path, document);
                check_montage_draft(self);
                montage_success("Reloaded montage.", true)
            }
            Err(error) => report_montage_error(self, error),
        }
    }

    fn close_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_montage() && !discard_unsaved {
            return report_montage_error(self, MontageAuthoringError::UnsavedDraft);
        }
        let Some((owner, _)) = self.preview::<MontageEditorSession>() else {
            return montage_success("Closed montage.", false);
        };
        self.close_preview(owner);
        montage_success("Closed montage.", true)
    }

    fn apply_montage(&mut self) -> EditorCommandResult {
        let Some((owner, _)) = self.preview::<MontageEditorSession>() else {
            return report_montage_error(self, MontageAuthoringError::NoOpenMontage);
        };
        self.apply_preview(owner)
    }

    fn scrub_montage_preview(&mut self, time: f32) -> EditorCommandResult {
        let Some(draft) = montage_draft_mut(self) else {
            return report_montage_error(self, MontageAuthoringError::NoOpenMontage);
        };
        match draft.scrub_preview(time) {
            Ok(()) => montage_success("Scrubbed montage preview.", true),
            Err(error) => report_montage_error(self, error),
        }
    }

    fn request_montage_preview(&mut self, action: MontagePreviewAction) -> EditorCommandResult {
        let Some(draft) = montage_draft_mut(self) else {
            return report_montage_error(self, MontageAuthoringError::NoOpenMontage);
        };
        match draft.request_preview(action) {
            Ok(()) => montage_success("Updated montage preview.", true),
            Err(error) => report_montage_error(self, error),
        }
    }

    fn restart_montage_preview(&mut self) -> EditorCommandResult {
        let Some(draft) = montage_draft_mut(self) else {
            return report_montage_error(self, MontageAuthoringError::NoOpenMontage);
        };
        match draft.restart_preview() {
            Ok(()) => montage_success("Restarted montage preview.", true),
            Err(error) => report_montage_error(self, error),
        }
    }
}

fn montage_draft(session: &EditorSession) -> Option<&MontageEditorSession> {
    let (_, draft) = session.preview::<MontageEditorSession>()?;
    Some(draft)
}

fn montage_draft_mut(session: &mut EditorSession) -> Option<&mut MontageEditorSession> {
    let (_, draft) = session.preview_mut::<MontageEditorSession>()?;
    Some(draft)
}

fn check_montage_draft(session: &mut EditorSession) {
    let Some(draft) = montage_draft(session) else {
        return;
    };
    let player = read_draft_player(session, draft);
    montage_draft_mut(session)
        .expect("draft exists")
        .set_checked(player);
}

fn montage_success(message: &str, changed: bool) -> EditorCommandResult {
    if changed {
        EditorCommandResult::succeeded(message, "montage", REFRESH.to_vec())
    } else {
        EditorCommandResult::no_op(message, "montage", REFRESH.to_vec())
    }
}

fn report_montage_error(
    session: &mut EditorSession,
    error: MontageAuthoringError,
) -> EditorCommandResult {
    let kind = match &error {
        MontageAuthoringError::Project(error) => project_error_kind(error),
        MontageAuthoringError::Io(_) => EditorCommandErrorKind::Io,
        MontageAuthoringError::NoOpenMontage | MontageAuthoringError::UnsavedDraft => {
            EditorCommandErrorKind::State
        }
        MontageAuthoringError::ExternalSourceChange => EditorCommandErrorKind::Asset,
        _ => EditorCommandErrorKind::Validation,
    };
    let message = error.to_string();
    session.edit_context().report_error(&message, "montage");
    EditorCommandResult::failed(message, "montage", kind, REFRESH.to_vec())
}
