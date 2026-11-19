use std::path::Path;

use acacia_core::AssetId;

use crate::montage_authoring::{
    MontageAuthoringError, MontageDocument, MontageEdit, MontageEditorSession,
    MontageEditorSnapshot, MontagePlayer, MontagePreviewAction,
};
use crate::project;
use crate::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewPrompt, PreviewSubject,
    project_error_kind,
};
use crate::state::EditorPanelSnapshot;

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
            session.workspace.state.report_warn(
                "The montage source changed. The unsaved draft was retained; reload it before applying.",
                "montage",
            );
        } else {
            match project::open_montage_source(&session.workspace.state, self.asset_id()) {
                Ok((path, document)) => {
                    if path != self.source_path() || document.source_bytes() != self.saved_bytes() {
                        self.reload(path, document);
                    }
                }
                // Undoing creation removed this clean document. Its draft has no
                // unsaved work to retain; a later redo restores the authored asset.
                Err(_) if !self.source_path().is_file() => return PreviewDisposition::TearDown,
                Err(error) => {
                    session.report_montage_error(error);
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
        let service = match session.project_import_service() {
            Ok(service) => service,
            Err(error) => return session.report_montage_error(error.into()),
        };
        let outcome = project::commit_montage_edit(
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
                self.set_checked(read_draft_player(session, self));
                session.montage_success("Applied montage.", changed)
            }
            Err(error) => session.report_montage_error(error),
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.montage_panel = Some(self.snapshot());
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

impl EditorSession {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    pub fn montage_snapshot(&self) -> Option<MontageEditorSnapshot> {
        self.montage_draft().map(MontageEditorSession::snapshot)
    }

    pub fn has_unsaved_montage(&self) -> bool {
        self.montage_draft()
            .is_some_and(MontageEditorSession::is_dirty)
    }

    pub fn open_montage(&mut self, asset_id: AssetId) -> EditorCommandResult {
        if self
            .montage_draft()
            .is_some_and(|draft| draft.asset_id() == asset_id)
        {
            return self.montage_success("Montage is already open.", false);
        }
        if self.has_unsaved_montage() {
            return self.report_montage_error(MontageAuthoringError::UnsavedDraft);
        }
        match project::open_montage_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                if let Some((owner, _)) = self.preview::<MontageEditorSession>() {
                    self.close_preview(owner);
                }
                let draft = MontageEditorSession::new(asset_id, path, document);
                let subject = PreviewSubject::Asset(asset_id);
                self.open_preview("montage", subject, Box::new(draft));
                self.check_montage_draft();
                self.montage_success("Opened montage.", true)
            }
            Err(error) => self.report_montage_error(error),
        }
    }

    /// A new montage plays all of `clip` once, and opens for editing.
    pub fn create_montage(&mut self, name: &str, clip: AssetId) -> EditorCommandResult {
        if self.has_unsaved_montage() {
            return self.report_montage_error(MontageAuthoringError::UnsavedDraft);
        }
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => return self.report_montage_error(error.into()),
        };
        match project::create_montage_asset(&service, &mut self.workspace.state, name, clip) {
            Ok(asset_id) => {
                self.set_asset_browser_folder("animations");
                self.select_asset(&asset_id.to_string());
                self.open_montage(asset_id)
            }
            Err(error) => self.report_montage_error(error),
        }
    }

    pub fn edit_montage(&mut self, edit: MontageEdit) -> EditorCommandResult {
        let Some(draft) = self.montage_draft_mut() else {
            return self.report_montage_error(MontageAuthoringError::NoOpenMontage);
        };
        match draft.document().edited(edit) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                self.check_montage_draft();
                self.montage_success("Updated montage draft.", changed)
            }
            Err(error) => self.report_montage_error(error),
        }
    }

    pub fn undo_montage_draft(&mut self) -> EditorCommandResult {
        let changed = self
            .montage_draft_mut()
            .is_some_and(MontageEditorSession::undo);
        self.check_montage_draft();
        self.montage_success("Undid montage draft edit.", changed)
    }

    pub fn redo_montage_draft(&mut self) -> EditorCommandResult {
        let changed = self
            .montage_draft_mut()
            .is_some_and(MontageEditorSession::redo);
        self.check_montage_draft();
        self.montage_success("Redid montage draft edit.", changed)
    }

    /// Explicit discard reloads the current source, not a stale saved copy.
    /// An unreadable source leaves the draft intact so edits remain recoverable.
    pub fn reload_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_montage() && !discard_unsaved {
            return self.report_montage_error(MontageAuthoringError::UnsavedDraft);
        }
        let Some(draft) = self.montage_draft() else {
            return self.report_montage_error(MontageAuthoringError::NoOpenMontage);
        };
        let asset_id = draft.asset_id();
        match project::open_montage_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                self.montage_draft_mut()
                    .expect("draft exists")
                    .reload(path, document);
                self.check_montage_draft();
                self.montage_success("Reloaded montage.", true)
            }
            Err(error) => self.report_montage_error(error),
        }
    }

    pub fn close_montage(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_montage() && !discard_unsaved {
            return self.report_montage_error(MontageAuthoringError::UnsavedDraft);
        }
        let Some((owner, _)) = self.preview::<MontageEditorSession>() else {
            return self.montage_success("Closed montage.", false);
        };
        self.close_preview(owner);
        self.montage_success("Closed montage.", true)
    }

    pub fn apply_montage(&mut self) -> EditorCommandResult {
        let Some((owner, _)) = self.preview::<MontageEditorSession>() else {
            return self.report_montage_error(MontageAuthoringError::NoOpenMontage);
        };
        self.apply_preview(owner)
    }

    pub fn scrub_montage_preview(&mut self, time: f32) -> EditorCommandResult {
        let Some(draft) = self.montage_draft_mut() else {
            return self.report_montage_error(MontageAuthoringError::NoOpenMontage);
        };
        match draft.scrub_preview(time) {
            Ok(()) => self.montage_success("Scrubbed montage preview.", true),
            Err(error) => self.report_montage_error(error),
        }
    }

    pub fn request_montage_preview(&mut self, action: MontagePreviewAction) -> EditorCommandResult {
        let Some(draft) = self.montage_draft_mut() else {
            return self.report_montage_error(MontageAuthoringError::NoOpenMontage);
        };
        match draft.request_preview(action) {
            Ok(()) => self.montage_success("Updated montage preview.", true),
            Err(error) => self.report_montage_error(error),
        }
    }

    pub fn restart_montage_preview(&mut self) -> EditorCommandResult {
        let Some(draft) = self.montage_draft_mut() else {
            return self.report_montage_error(MontageAuthoringError::NoOpenMontage);
        };
        match draft.restart_preview() {
            Ok(()) => self.montage_success("Restarted montage preview.", true),
            Err(error) => self.report_montage_error(error),
        }
    }

    fn montage_draft(&self) -> Option<&MontageEditorSession> {
        let (_, draft) = self.preview::<MontageEditorSession>()?;
        Some(draft)
    }

    fn montage_draft_mut(&mut self) -> Option<&mut MontageEditorSession> {
        let (_, draft) = self.preview_mut::<MontageEditorSession>()?;
        Some(draft)
    }

    fn check_montage_draft(&mut self) {
        let Some(draft) = self.montage_draft() else {
            return;
        };
        let player = read_draft_player(self, draft);
        self.montage_draft_mut()
            .expect("draft exists")
            .set_checked(player);
    }

    fn montage_success(&self, message: &str, changed: bool) -> EditorCommandResult {
        if changed {
            EditorCommandResult::succeeded(message, "montage", REFRESH.to_vec())
        } else {
            EditorCommandResult::no_op(message, "montage", REFRESH.to_vec())
        }
    }

    fn report_montage_error(&mut self, error: MontageAuthoringError) -> EditorCommandResult {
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
        self.workspace.state.report_error(&message, "montage");
        EditorCommandResult::failed(message, "montage", kind, REFRESH.to_vec())
    }
}
