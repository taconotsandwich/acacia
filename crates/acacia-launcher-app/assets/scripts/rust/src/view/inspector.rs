//! The details pane: the selected project and the external project field.

use acacia_launcher::presentation::project_details;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let controller = &state.controller;
    let selection = controller.selection();
    let create = controller.wizard().open;
    view.text("external-path", state.external_path.clone());
    view.text(
        "detail-title",
        if create {
            "New Project".into()
        } else {
            selection
                .map(|project| project.name.clone())
                .unwrap_or("No project selected".into())
        },
    );
    view.text(
        "detail-path",
        if create {
            controller.project_root().display().to_string()
        } else {
            selection
                .map(|project| project.path.display().to_string())
                .unwrap_or("Select a project from the list.".into())
        },
    );
    view.text(
        "detail-status",
        if create {
            "Choose engine packages before creating.".into()
        } else {
            selection
                .map(|project| project.status.clone())
                .unwrap_or("Select a project, create one, or add an existing project.".into())
        },
    );
    view.text(
        "detail-tone",
        if create || selection.is_some_and(|project| project.valid) {
            ""
        } else {
            "warn"
        },
    );
    view.text(
        "detail-body",
        selection.map(project_details).unwrap_or_else(|| {
            format!(
                "No project selected.\nProject root: {}\nCreate a new project or add an \
                 existing project below.",
                controller.project_root().display()
            )
        }),
    );
    view.flag("browse-mode", !create);
    view.flag("has-selection", selection.is_some());
    view.flag("show-selection-actions", !create && selection.is_some());
    view.flag("can-open", selection.is_some_and(|project| project.valid));
    view.flag("can-browse", !state.folder_open);
}
