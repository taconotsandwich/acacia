//! The project list.

use acacia_launcher::presentation::empty_projects_message;
use acacia_ui_script::UiCollectionRow;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let controller = &state.controller;
    let selection = controller.selection();
    view.text("project-root", controller.project_root().display().to_string());
    view.text("empty-projects", empty_projects_message(controller.project_root()));
    view.flag("has-projects", !controller.projects().is_empty());
    view.flag("no-projects", controller.projects().is_empty());
    let projects = controller
        .projects()
        .iter()
        .map(|project| {
            UiCollectionRow::new(project.path.to_string_lossy())
                .text("name", &project.name)
                .text("path", project.path.display().to_string())
                .text("status", if project.external { "External" } else { &project.status })
                .text(
                    "class",
                    if selection.is_some_and(|selected| selected.path == project.path) {
                        "selected"
                    } else {
                        ""
                    },
                )
                .text("validity", if project.valid { "" } else { "invalid" })
        })
        .collect();
    view.rows("projects", projects);
}
