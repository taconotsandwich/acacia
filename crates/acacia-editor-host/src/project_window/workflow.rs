use std::path::Path;

use super::{ProjectWindowCoordinator, ProjectWindowError};
use acacia_editor::{project_paths::project_path_matches_current, session::EditorSession, state::ConsoleEntry};
use acacia_project::manifest::ProjectDirectoryStatus;

#[derive(Default)]
pub struct ProjectUpdate {
    pub notice: Option<ProjectNotice>,
    pub inline_error: Option<String>,
    pub close_form: bool,
    pub refresh_recents: bool,
}

pub struct ProjectNotice {
    pub title: &'static str,
    pub message: String,
}

impl ProjectWindowCoordinator {
    pub fn confirm_draft(&self, session: &mut EditorSession) -> ProjectUpdate {
        let draft = self.draft.borrow().clone();
        if !draft.open {
            return ProjectUpdate::default();
        }
        let update = self.create_from_form(session, &draft.name, &draft.location, &draft.template);
        let mut draft = self.draft.borrow_mut();
        if update.close_form {
            draft.cancel();
        } else if let Some(error) = &update.inline_error {
            draft.error = error.clone();
        }
        update
    }

    pub fn open_from_picker(&self, session: &mut EditorSession, path: &Path) -> ProjectUpdate {
        self.open_from_ui(session, path, false)
    }

    pub fn open_recent(&self, session: &mut EditorSession, path: &Path, current: Option<&Path>) -> ProjectUpdate {
        if session.validate_recent_project(path) != ProjectDirectoryStatus::Valid {
            if let Err(error) = session.prune_recent_projects() {
                session.push_console_entry(ConsoleEntry::error(
                    format!("Pruning recents failed: {error}"),
                    "project",
                ));
            }
            return ProjectUpdate {
                notice: Some(ProjectNotice {
                    title: "Open Recent Project",
                    message: format!(
                        "This project is no longer available:\n{}\n\nIt has been removed from Recent Projects.",
                        path.display()
                    ),
                }),
                refresh_recents: true,
                ..Default::default()
            };
        }
        if current.is_some_and(|current| project_path_matches_current(path, current)) {
            session.push_console_entry(ConsoleEntry::info("Project is already open.", "project"));
            return ProjectUpdate::default();
        }
        self.open_from_ui(session, path, true)
    }

    fn open_from_ui(&self, session: &mut EditorSession, path: &Path, recent: bool) -> ProjectUpdate {
        let mut update = ProjectUpdate {
            refresh_recents: true,
            ..Default::default()
        };
        let entry = match self.open(session, path) {
            Ok(result) => {
                let name = result
                    .project
                    .map(|entry| entry.name)
                    .unwrap_or_else(|| path.display().to_string());
                ConsoleEntry::info(format!("Opened {name} in a new editor window."), "project")
            }
            Err(ProjectWindowError::EditorLock(error)) => {
                update.notice = Some(ProjectNotice {
                    title: if recent { "Open Recent Project" } else { "Open Project" },
                    message: format!("Could not open {}\n\n{error}", path.display()),
                });
                update.refresh_recents = false;
                return update;
            }
            Err(ProjectWindowError::Project(error)) if !recent => {
                update.notice = Some(ProjectNotice {
                    title: "Open Project",
                    message: format!("Not an Acacia project: {}\n\n{error}", path.display()),
                });
                update.refresh_recents = false;
                return update;
            }
            Err(ProjectWindowError::Project(error)) => {
                ConsoleEntry::error(format!("Could not open recent project: {error}"), "project")
            }
            Err(ProjectWindowError::Spawn { source, .. }) => {
                ConsoleEntry::error(format!("Failed to open a new editor window: {source}"), "project")
            }
        };
        session.push_console_entry(entry);
        update
    }

    pub fn create_from_form(
        &self,
        session: &mut EditorSession,
        name: &str,
        location: &str,
        template: &str,
    ) -> ProjectUpdate {
        let validated = if template.is_empty() {
            Err("Choose a project template.".to_string())
        } else {
            crate::new_project::validate_new_project(name, location).map_err(|error| error.to_string())
        };
        let validated = match validated {
            Ok(validated) => validated,
            Err(error) => {
                return ProjectUpdate {
                    inline_error: Some(error),
                    ..Default::default()
                };
            }
        };
        let not_opened = |error: &dyn std::error::Error| {
            ConsoleEntry::error(
                format!("Failed to open the new project in a new editor window: {error}"),
                "project",
            )
        };
        let entry = match self.create(session, &validated.project_dir, Some(template.to_owned())) {
            Ok(result) => {
                let name = result.project.map(|entry| entry.name).unwrap_or(validated.name);
                ConsoleEntry::info(
                    format!("Created {name} and opened it in a new editor window."),
                    "project",
                )
            }
            Err(ProjectWindowError::Project(error)) => {
                return ProjectUpdate {
                    inline_error: Some(format!("Could not create the project:\n{error}")),
                    ..Default::default()
                };
            }
            Err(ProjectWindowError::EditorLock(error)) => not_opened(&error),
            Err(ProjectWindowError::Spawn { source, .. }) => not_opened(&source),
        };
        session.push_console_entry(entry);
        // Creation succeeded even when launching its window failed. Retrying
        // creation would collide with the project we just wrote.
        ProjectUpdate {
            close_form: true,
            refresh_recents: true,
            ..Default::default()
        }
    }
}
