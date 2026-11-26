use std::path::Path;

use acacia_core::AssetId;

use crate::motion_database_authoring::{
    MotionDatabaseAuthoringError, MotionDatabaseCheck, MotionDatabaseClip, MotionDatabaseDocument,
    MotionDatabaseEdit, MotionDatabaseEditorSession, MotionDatabaseEditorSnapshot,
    MotionSearchSettings,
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
                session.edit_context().report_warn(
                    "The motion database source changed. The unsaved draft was retained; reload it before applying.",
                    "motion-database",
                );
            }
        } else {
            match project::open_motion_database_source(session.editor_state(), self.asset_id()) {
                Ok((path, document)) => {
                    if path != self.source_path() || document.source_bytes() != self.saved_bytes() {
                        self.reload(path, document);
                    }
                }
                // Deleting removed this clean document. Its draft has no unsaved
                // work to retain; a later undo restores the authored asset.
                Err(_) if !self.source_path().is_file() => return PreviewDisposition::TearDown,
                Err(error) => {
                    report_motion_database_error(session, error);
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
        let outcome = session.edit_context().project(|service, state| {
            project::commit_motion_database_edit(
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
                self.set_checked(read_draft_check(session, self));
                motion_database_success("Applied motion database.", changed)
            }
            Err(error) => report_motion_database_error(session, error),
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.extensions.insert(self.snapshot());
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

/// The motion database editor: its draft, the draft's preview, and applying it to the source.
pub trait MotionDatabaseEditing {
    /// A read-only, in-memory projection; rendering it does not reopen the import store.
    fn motion_database_snapshot(&self) -> Option<MotionDatabaseEditorSnapshot>;

    fn has_unsaved_motion_database(&self) -> bool;

    fn open_motion_database(&mut self, asset_id: AssetId) -> EditorCommandResult;

    /// A new database searches `clip` on its own skeleton, and opens for editing.
    fn create_motion_database(&mut self, name: &str, clip: AssetId) -> EditorCommandResult;

    fn edit_motion_database(&mut self, edit: MotionDatabaseEdit) -> EditorCommandResult;

    /// Point a clip row at a map, or back at none. The map says which skeleton it
    /// converts from, so the source names that one.
    fn set_motion_database_clip_map(
        &mut self,
        index: usize,
        map: Option<AssetId>,
    ) -> EditorCommandResult;

    fn undo_motion_database_draft(&mut self) -> EditorCommandResult;

    fn redo_motion_database_draft(&mut self) -> EditorCommandResult;

    /// Explicit discard reloads the current source, not a stale saved copy.
    /// An unreadable source leaves the draft intact so edits remain recoverable.
    fn reload_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn close_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult;

    fn apply_motion_database(&mut self) -> EditorCommandResult;

    fn scrub_motion_database_preview(&mut self, time: f32) -> EditorCommandResult;

    fn set_motion_database_settings(
        &mut self,
        settings: MotionSearchSettings,
    ) -> EditorCommandResult;
}

impl MotionDatabaseEditing for EditorSession {
    fn motion_database_snapshot(&self) -> Option<MotionDatabaseEditorSnapshot> {
        motion_database_draft(self).map(MotionDatabaseEditorSession::snapshot)
    }

    fn has_unsaved_motion_database(&self) -> bool {
        motion_database_draft(self).is_some_and(MotionDatabaseEditorSession::is_dirty)
    }

    fn open_motion_database(&mut self, asset_id: AssetId) -> EditorCommandResult {
        if motion_database_draft(self).is_some_and(|draft| draft.asset_id() == asset_id) {
            return motion_database_success("Motion database is already open.", false);
        }
        if self.has_unsaved_motion_database() {
            return report_motion_database_error(self, MotionDatabaseAuthoringError::UnsavedDraft);
        }
        match project::open_motion_database_source(self.editor_state(), asset_id) {
            Ok((path, document)) => {
                if let Some((owner, _)) = self.preview::<MotionDatabaseEditorSession>() {
                    self.close_preview(owner);
                }
                let draft = MotionDatabaseEditorSession::new(asset_id, path, document);
                let subject = PreviewSubject::Asset(asset_id);
                self.open_preview("motion-database", subject, Box::new(draft));
                check_motion_database_draft(self);
                motion_database_success("Opened motion database.", true)
            }
            Err(error) => report_motion_database_error(self, error),
        }
    }

    fn create_motion_database(&mut self, name: &str, clip: AssetId) -> EditorCommandResult {
        if self.has_unsaved_motion_database() {
            return report_motion_database_error(self, MotionDatabaseAuthoringError::UnsavedDraft);
        }
        let outcome = self.edit_context().project(|service, state| {
            project::create_motion_database_asset(service, state, name, clip)
        });
        match outcome {
            Ok(asset_id) => {
                self.set_asset_browser_folder("animations");
                self.select_asset(&asset_id.to_string());
                self.open_motion_database(asset_id)
            }
            Err(error) => report_motion_database_error(self, error),
        }
    }

    fn edit_motion_database(&mut self, edit: MotionDatabaseEdit) -> EditorCommandResult {
        let Some(draft) = motion_database_draft_mut(self) else {
            return report_motion_database_error(
                self,
                MotionDatabaseAuthoringError::NoOpenDatabase,
            );
        };
        match draft.document().edited(edit) {
            Ok(document) => {
                let changed = draft.replace_draft(document);
                check_motion_database_draft(self);
                motion_database_success("Updated motion database draft.", changed)
            }
            Err(error) => report_motion_database_error(self, error),
        }
    }

    fn set_motion_database_clip_map(
        &mut self,
        index: usize,
        map: Option<AssetId>,
    ) -> EditorCommandResult {
        let Some(draft) = motion_database_draft(self) else {
            return report_motion_database_error(
                self,
                MotionDatabaseAuthoringError::NoOpenDatabase,
            );
        };
        let Some(entry) = draft.document().source().clips.get(index).copied() else {
            return report_motion_database_error(
                self,
                MotionDatabaseAuthoringError::ClipIndex(index),
            );
        };
        let retarget = match map {
            Some(map) => match read_motion_database_retarget(self, map) {
                Ok(retarget) => Some(retarget),
                Err(error) => return report_motion_database_error(self, error),
            },
            None => None,
        };
        self.edit_motion_database(MotionDatabaseEdit::SetClip {
            index,
            clip: MotionDatabaseClip { retarget, ..entry },
        })
    }

    fn undo_motion_database_draft(&mut self) -> EditorCommandResult {
        let changed =
            motion_database_draft_mut(self).is_some_and(MotionDatabaseEditorSession::undo);
        check_motion_database_draft(self);
        motion_database_success("Undid motion database draft edit.", changed)
    }

    fn redo_motion_database_draft(&mut self) -> EditorCommandResult {
        let changed =
            motion_database_draft_mut(self).is_some_and(MotionDatabaseEditorSession::redo);
        check_motion_database_draft(self);
        motion_database_success("Redid motion database draft edit.", changed)
    }

    fn reload_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_motion_database() && !discard_unsaved {
            return report_motion_database_error(self, MotionDatabaseAuthoringError::UnsavedDraft);
        }
        let Some(draft) = motion_database_draft(self) else {
            return report_motion_database_error(
                self,
                MotionDatabaseAuthoringError::NoOpenDatabase,
            );
        };
        let asset_id = draft.asset_id();
        match project::open_motion_database_source(self.editor_state(), asset_id) {
            Ok((path, document)) => {
                motion_database_draft_mut(self)
                    .expect("draft exists")
                    .reload(path, document);
                check_motion_database_draft(self);
                motion_database_success("Reloaded motion database.", true)
            }
            Err(error) => report_motion_database_error(self, error),
        }
    }

    fn close_motion_database(&mut self, discard_unsaved: bool) -> EditorCommandResult {
        if self.has_unsaved_motion_database() && !discard_unsaved {
            return report_motion_database_error(self, MotionDatabaseAuthoringError::UnsavedDraft);
        }
        let Some((owner, _)) = self.preview::<MotionDatabaseEditorSession>() else {
            return motion_database_success("Closed motion database.", false);
        };
        self.close_preview(owner);
        motion_database_success("Closed motion database.", true)
    }

    fn apply_motion_database(&mut self) -> EditorCommandResult {
        let Some((owner, _)) = self.preview::<MotionDatabaseEditorSession>() else {
            return report_motion_database_error(
                self,
                MotionDatabaseAuthoringError::NoOpenDatabase,
            );
        };
        self.apply_preview(owner)
    }

    fn scrub_motion_database_preview(&mut self, time: f32) -> EditorCommandResult {
        let Some(draft) = motion_database_draft_mut(self) else {
            return report_motion_database_error(
                self,
                MotionDatabaseAuthoringError::NoOpenDatabase,
            );
        };
        match draft.scrub_preview(time) {
            Ok(()) => motion_database_success("Scrubbed motion database preview.", true),
            Err(error) => report_motion_database_error(self, error),
        }
    }

    fn set_motion_database_settings(
        &mut self,
        settings: MotionSearchSettings,
    ) -> EditorCommandResult {
        let Some(draft) = motion_database_draft_mut(self) else {
            return report_motion_database_error(
                self,
                MotionDatabaseAuthoringError::NoOpenDatabase,
            );
        };
        match draft.set_settings(settings) {
            Ok(changed) => motion_database_success("Updated motion search.", changed),
            Err(error) => report_motion_database_error(self, error),
        }
    }
}

fn read_motion_database_retarget(
    session: &EditorSession,
    map: AssetId,
) -> Result<crate::motion_database_authoring::MotionDatabaseRetarget, MotionDatabaseAuthoringError>
{
    let service = session.project_import_service()?;
    project::read_motion_database_retarget(Path::new(session.project_path()), service.target(), map)
}

fn motion_database_draft(session: &EditorSession) -> Option<&MotionDatabaseEditorSession> {
    let (_, draft) = session.preview::<MotionDatabaseEditorSession>()?;
    Some(draft)
}

fn motion_database_draft_mut(
    session: &mut EditorSession,
) -> Option<&mut MotionDatabaseEditorSession> {
    let (_, draft) = session.preview_mut::<MotionDatabaseEditorSession>()?;
    Some(draft)
}

fn check_motion_database_draft(session: &mut EditorSession) {
    let Some(draft) = motion_database_draft(session) else {
        return;
    };
    let check = read_draft_check(session, draft);
    motion_database_draft_mut(session)
        .expect("draft exists")
        .set_checked(check);
}

fn motion_database_success(message: &str, changed: bool) -> EditorCommandResult {
    if changed {
        EditorCommandResult::succeeded(message, "motion-database", REFRESH.to_vec())
    } else {
        EditorCommandResult::no_op(message, "motion-database", REFRESH.to_vec())
    }
}

fn report_motion_database_error(
    session: &mut EditorSession,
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
    session
        .edit_context()
        .report_error(&message, "motion-database");
    EditorCommandResult::failed(message, "motion-database", kind, REFRESH.to_vec())
}
