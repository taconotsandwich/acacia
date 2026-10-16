use std::path::Path;

use acacia_editor::project_capabilities::render_authoring_capabilities_for_project;
use acacia_editor::project_paths::project_relative_path;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    EditorSession, PreviewOwnerId, UnsavedPreview,
};
use acacia_editor::state::{ConsoleEntry, NodeDimension};

use crate::notifications::EditorNotification;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentIntent {
    New(NodeDimension),
    Open,
    Close,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveDecision {
    Save,
    Discard,
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocumentRequest {
    #[default]
    None,
    SaveChanges(DocumentIntent),
    ApplyPreview(UnsavedPreview),
    #[cfg(feature = "editor-package-acacia-animation3d")]
    ApplyRetarget(DocumentIntent),
    ChooseWorld,
    Quit,
}

#[derive(Default)]
pub struct DocumentUpdate {
    pub request: DocumentRequest,
    pub commands: Vec<EditorCommandResult>,
    pub notifications: Vec<EditorNotification>,
}

#[derive(Default)]
pub struct DocumentWorkflow {
    pending: Option<DocumentIntent>,
    pending_preview: Option<PreviewOwnerId>,
    choosing_world: bool,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pending_retarget: bool,
}

impl DocumentWorkflow {
    pub fn begin(&mut self, session: &mut EditorSession, intent: DocumentIntent) -> DocumentUpdate {
        // A second window cannot replace an unanswered prompt or file selection.
        if self.pending.is_some() || self.choosing_world {
            return DocumentUpdate::default();
        }
        if let Some(unsaved) = session.unsaved_preview() {
            self.pending = Some(intent);
            self.pending_preview = Some(unsaved.owner);
            return DocumentUpdate {
                request: DocumentRequest::ApplyPreview(unsaved),
                ..Default::default()
            };
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if session.has_unsaved_retarget() {
            self.pending = Some(intent);
            self.pending_retarget = true;
            return DocumentUpdate {
                request: DocumentRequest::ApplyRetarget(intent),
                ..Default::default()
            };
        }
        if session.snapshot().is_world_dirty {
            self.pending = Some(intent);
            DocumentUpdate {
                request: DocumentRequest::SaveChanges(intent),
                ..Default::default()
            }
        } else {
            self.proceed(session, intent)
        }
    }

    pub fn decide(
        &mut self,
        session: &mut EditorSession,
        decision: SaveDecision,
    ) -> DocumentUpdate {
        let Some(intent) = self.pending.take() else {
            return DocumentUpdate::default();
        };
        if let Some(owner) = self.pending_preview.take() {
            let result = match decision {
                SaveDecision::Cancel => return DocumentUpdate::default(),
                SaveDecision::Save => session.apply_preview(owner),
                SaveDecision::Discard => session.close_preview(owner),
            };
            // The answer settled this preview only: another, or the world
            // itself, may still need one before the intent can go ahead.
            let mut update = if result.status == EditorCommandStatus::Failed {
                DocumentUpdate::default()
            } else {
                self.begin(session, intent)
            };
            update.commands.insert(0, result);
            return update;
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if std::mem::take(&mut self.pending_retarget) {
            let result = match decision {
                SaveDecision::Cancel => return DocumentUpdate::default(),
                SaveDecision::Save => session.apply_retarget_map(),
                SaveDecision::Discard => session.close_retarget_map(true),
            };
            let mut update = if result.status == EditorCommandStatus::Failed {
                DocumentUpdate::default()
            } else {
                self.begin(session, intent)
            };
            update.commands.insert(0, result);
            return update;
        }
        match decision {
            SaveDecision::Cancel => DocumentUpdate::default(),
            SaveDecision::Discard => self.proceed(session, intent),
            SaveDecision::Save => {
                let result = session.save_world();
                let notification = EditorNotification::world_saved(&result);
                let mut update = if result.status == EditorCommandStatus::Failed {
                    DocumentUpdate::default()
                } else {
                    self.proceed(session, intent)
                };
                update.commands.insert(0, result);
                update.notifications.push(notification);
                update
            }
        }
    }

    pub fn choose_world(
        &mut self,
        session: &mut EditorSession,
        picked: Option<&Path>,
    ) -> DocumentUpdate {
        if !std::mem::take(&mut self.choosing_world) {
            return DocumentUpdate::default();
        }
        let Some(path) = picked else {
            return DocumentUpdate::default();
        };
        let result = match world_open_argument(Path::new(session.project_path()), path) {
            Ok(relative) => session.open_world(&relative),
            Err(message) => rejected(session, message),
        };
        DocumentUpdate {
            commands: vec![result],
            ..Default::default()
        }
    }

    fn proceed(&mut self, session: &mut EditorSession, intent: DocumentIntent) -> DocumentUpdate {
        let mut update = DocumentUpdate::default();
        match intent {
            DocumentIntent::Quit => update.request = DocumentRequest::Quit,
            DocumentIntent::Open => {
                self.choosing_world = true;
                update.request = DocumentRequest::ChooseWorld;
            }
            DocumentIntent::Close => update.commands.push(session.close_world_document()),
            DocumentIntent::New(dimension) => {
                let (_, d2, d3) =
                    render_authoring_capabilities_for_project(Path::new(session.project_path()))
                        .unwrap_or((false, false, false));
                let allowed = match dimension {
                    NodeDimension::General => true,
                    NodeDimension::D2 => d2,
                    NodeDimension::D3 => d3,
                };
                let result = if allowed {
                    session.new_world_with_root(None, dimension)
                } else {
                    rejected(
                        session,
                        format!(
                            "New World failed: project packages do not enable {} worlds.",
                            acacia_editor::state::dimension_label(dimension)
                        ),
                    )
                };
                update.commands.push(result);
            }
        }
        update
    }
}

pub fn world_open_argument(project_root: &Path, picked: &Path) -> Result<String, String> {
    project_relative_path(project_root, picked).ok_or_else(|| {
        format!(
            "Open world failed: {} is outside the project.",
            picked.display()
        )
    })
}

fn rejected(session: &mut EditorSession, message: String) -> EditorCommandResult {
    session.push_console_entry(ConsoleEntry::error(message.clone(), "project"));
    EditorCommandResult::failed(
        message,
        "project",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Console],
    )
}

#[cfg(test)]
#[path = "tests/document_workflow.rs"]
mod tests;
