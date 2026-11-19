use std::path::Path;

use acacia_core::AssetId;

use crate::motion_database_authoring::{
    MotionDatabaseAuthoringError, MotionDatabaseCheck, MotionDatabaseClip, MotionDatabaseDocument,
    MotionDatabaseEdit, MotionDatabaseEditorSession, MotionDatabaseEditorSnapshot,
    MotionSearchSettings,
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

/// The open draft is a preview of its database asset. Its bake plays on a
/// private animator, so nothing in a world or a running game has to be restored
/// when it ends, and Play can start and stop around it.
impl PreviewHooks for MotionDatabaseEditorSession {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        if event != PreviewEvent::AssetReplaced {
            return PreviewDisposition::Keep;
        }
        if self.is_dirty() {
            // A replaced clip or skeleton leaves the source as the draft saw it.
            let source = std::fs::read(self.source_path()).ok();
            if source.as_deref() != Some(self.saved_bytes()) {
                // Keep the draft. Apply will reject its old saved revision until an explicit reload.
                session.workspace.state.report_warn(
                    "The motion database source changed. The unsaved draft was retained; reload it before applying.",
                    "motion-database",
                );
            }
        } else {
            match project::open_motion_database_source(&session.workspace.state, self.asset_id()) {
                Ok((path, document)) => {
                    if path != self.source_path() || document.source_bytes() != self.saved_bytes() {
                        self.reload(path, document);
                    }
                }
                // Deleting removed this clean document. Its draft has no unsaved
                // work to retain; a later undo restores the authored asset.
                Err(_) if !self.source_path().is_file() => return PreviewDisposition::TearDown,
                Err(error) => {
                    session.report_motion_database_error(error);
                }
            }
        }
        // A replaced clip can change what the draft bakes even when its source did not.
        self.set_checked(read_draft_check(session, self));
        PreviewDisposition::Keep
    }

    fn unsaved(&self) -> Option<PreviewPrompt> {
        self.is_dirty().then_some(PreviewPrompt {
            title: "Unapplied Motion Database",
            description: "Apply the motion database draft? No discards it; Cancel keeps editing.",
        })
    }

    fn apply(&mut self, session: &mut EditorSession) -> EditorCommandResult {
        let service = match session.project_import_service() {
            Ok(service) => service,
            Err(error) => return session.report_motion_database_error(error.into()),
        };
        let outcome = project::commit_motion_database_edit(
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
                self.set_checked(read_draft_check(session, self));
                session.motion_database_success("Applied motion database.", changed)
            }
            Err(error) => session.report_motion_database_error(error),
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.motion_database_panel = Some(self.snapshot());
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
    MotionDatabaseDocument::check_saved_source(
        draft.saved_bytes(),
        &std::fs::read(draft.source_path())?,
    )?;
    project::check_motion_database(
        Path::new(session.project_path()),
        service.target(),
        draft.document(),
    )
}

impl EditorSession {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    pub fn motion_database_snapshot(&self) -> Option<MotionDatabaseEditorSnapshot> {
        self.motion_database_draft()
            .map(MotionDatabaseEditorSession::snapshot)
    }

    pub fn has_unsaved_motion_database(&self) -> bool {
        self.motion_database_draft()
            .is_some_and(MotionDatabaseEditorSession::is_dirty)
    }

    pub fn open_motion_database(&mut self, asset_id: AssetId) -> EditorCommandResult {
        if self
            .motion_database_draft()
            .is_some_and(|draft| draft.asset_id() == asset_id)
        {
            return self.motion_database_success("Motion database is already open.", false);
        }
        if self.has_unsaved_motion_database() {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::UnsavedDraft);
        }
        match project::open_motion_database_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                if let Some((owner, _)) = self.preview::<MotionDatabaseEditorSession>() {
                    self.close_preview(owner);
                }
                let draft = MotionDatabaseEditorSession::new(asset_id, path, document);
                let subject = PreviewSubject::Asset(asset_id);
                self.open_preview("motion-database", subject, Box::new(draft));
                self.check_motion_database_draft();
                self.motion_database_success("Opened motion database.", true)
            }
            Err(error) => self.report_motion_database_error(error),
        }
    }

    /// A new database searches `clip` on its own skeleton, and opens for editing.
    pub fn create_motion_database(&mut self, name: &str, clip: AssetId) -> EditorCommandResult {
        if self.has_unsaved_motion_database() {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::UnsavedDraft);
        }
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => return self.report_motion_database_error(error.into()),
        };
        match project::create_motion_database_asset(&service, &mut self.workspace.state, name, clip)
        {
            Ok(asset_id) => {
                self.set_asset_browser_folder("animations");
                self.select_asset(&asset_id.to_string());
                self.open_motion_database(asset_id)
            }
            Err(error) => self.report_motion_database_error(error),
        }
    }

    pub fn edit_motion_database(&mut self, edit: MotionDatabaseEdit) -> EditorCommandResult {
        let Some(draft) = self.motion_database_draft_mut() else {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::NoOpenDatabase);
        };
        match draft.document().edited(edit) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                self.check_motion_database_draft();
                self.motion_database_success("Updated motion database draft.", changed)
            }
            Err(error) => self.report_motion_database_error(error),
        }
    }

    /// Point a clip row at a map, or back at none. The map says which skeleton it
    /// converts from, so the source names that one.
    pub fn set_motion_database_clip_map(
        &mut self,
        index: usize,
        map: Option<AssetId>,
    ) -> EditorCommandResult {
        let Some(draft) = self.motion_database_draft() else {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::NoOpenDatabase);
        };
        let Some(entry) = draft.document().source().clips.get(index).copied() else {
            return self
                .report_motion_database_error(MotionDatabaseAuthoringError::ClipIndex(index));
        };
        let retarget = match map {
            Some(map) => match self.read_motion_database_retarget(map) {
                Ok(retarget) => Some(retarget),
                Err(error) => return self.report_motion_database_error(error),
            },
            None => None,
        };
        self.edit_motion_database(MotionDatabaseEdit::SetClip {
            index,
            clip: MotionDatabaseClip { retarget, ..entry },
        })
    }

    pub fn undo_motion_database_draft(&mut self) -> EditorCommandResult {
        let changed = self
            .motion_database_draft_mut()
            .is_some_and(MotionDatabaseEditorSession::undo);
        self.check_motion_database_draft();
        self.motion_database_success("Undid motion database draft edit.", changed)
    }

    pub fn redo_motion_database_draft(&mut self) -> EditorCommandResult {
        let changed = self
            .motion_database_draft_mut()
            .is_some_and(MotionDatabaseEditorSession::redo);
        self.check_motion_database_draft();
        self.motion_database_success("Redid motion database draft edit.", changed)
    }

    /// Explicit discard reloads the current source, not a stale saved copy.
    /// An unreadable source leaves the draft intact so edits remain recoverable.
    pub fn reload_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_motion_database() && !discard_unsaved {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::UnsavedDraft);
        }
        let Some(draft) = self.motion_database_draft() else {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::NoOpenDatabase);
        };
        let asset_id = draft.asset_id();
        match project::open_motion_database_source(&self.workspace.state, asset_id) {
            Ok((path, document)) => {
                self.motion_database_draft_mut()
                    .expect("draft exists")
                    .reload(path, document);
                self.check_motion_database_draft();
                self.motion_database_success("Reloaded motion database.", true)
            }
            Err(error) => self.report_motion_database_error(error),
        }
    }

    pub fn close_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_motion_database() && !discard_unsaved {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::UnsavedDraft);
        }
        let Some((owner, _)) = self.preview::<MotionDatabaseEditorSession>() else {
            return self.motion_database_success("Closed motion database.", false);
        };
        self.close_preview(owner);
        self.motion_database_success("Closed motion database.", true)
    }

    pub fn apply_motion_database(&mut self) -> EditorCommandResult {
        let Some((owner, _)) = self.preview::<MotionDatabaseEditorSession>() else {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::NoOpenDatabase);
        };
        self.apply_preview(owner)
    }

    pub fn scrub_motion_database_preview(&mut self, time: f32) -> EditorCommandResult {
        let Some(draft) = self.motion_database_draft_mut() else {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::NoOpenDatabase);
        };
        match draft.scrub_preview(time) {
            Ok(()) => self.motion_database_success("Scrubbed motion database preview.", true),
            Err(error) => self.report_motion_database_error(error),
        }
    }

    pub fn set_motion_database_settings(
        &mut self,
        settings: MotionSearchSettings,
    ) -> EditorCommandResult {
        let Some(draft) = self.motion_database_draft_mut() else {
            return self.report_motion_database_error(MotionDatabaseAuthoringError::NoOpenDatabase);
        };
        match draft.set_settings(settings) {
            Ok(changed) => self.motion_database_success("Updated motion search.", changed),
            Err(error) => self.report_motion_database_error(error),
        }
    }

    fn read_motion_database_retarget(
        &self,
        map: AssetId,
    ) -> Result<
        crate::motion_database_authoring::MotionDatabaseRetarget,
        MotionDatabaseAuthoringError,
    > {
        let service = self.project_import_service()?;
        project::read_motion_database_retarget(
            Path::new(self.project_path()),
            service.target(),
            map,
        )
    }

    fn motion_database_draft(&self) -> Option<&MotionDatabaseEditorSession> {
        let (_, draft) = self.preview::<MotionDatabaseEditorSession>()?;
        Some(draft)
    }

    fn motion_database_draft_mut(&mut self) -> Option<&mut MotionDatabaseEditorSession> {
        let (_, draft) = self.preview_mut::<MotionDatabaseEditorSession>()?;
        Some(draft)
    }

    fn check_motion_database_draft(&mut self) {
        let Some(draft) = self.motion_database_draft() else {
            return;
        };
        let check = read_draft_check(self, draft);
        self.motion_database_draft_mut()
            .expect("draft exists")
            .set_checked(check);
    }

    fn motion_database_success(&self, message: &str, changed: bool) -> EditorCommandResult {
        if changed {
            EditorCommandResult::succeeded(message, "motion-database", REFRESH.to_vec())
        } else {
            EditorCommandResult::no_op(message, "motion-database", REFRESH.to_vec())
        }
    }

    fn report_motion_database_error(
        &mut self,
        error: MotionDatabaseAuthoringError,
    ) -> EditorCommandResult {
        let kind = match &error {
            MotionDatabaseAuthoringError::Project(error) => project_error_kind(error),
            MotionDatabaseAuthoringError::Io(_) => EditorCommandErrorKind::Io,
            MotionDatabaseAuthoringError::NoOpenDatabase
            | MotionDatabaseAuthoringError::UnsavedDraft => EditorCommandErrorKind::State,
            MotionDatabaseAuthoringError::ExternalSourceChange => EditorCommandErrorKind::Asset,
            _ => EditorCommandErrorKind::Validation,
        };
        let message = error.to_string();
        self.workspace
            .state
            .report_error(&message, "motion-database");
        EditorCommandResult::failed(message, "motion-database", kind, REFRESH.to_vec())
    }
}
