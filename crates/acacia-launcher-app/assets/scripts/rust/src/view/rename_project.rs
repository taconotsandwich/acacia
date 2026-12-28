//! The Rename Project modal sheet: new project name, save-data preservation
//! note, and inline validation or rename errors.

use acacia_launcher::project::slug_from_project_name;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let rename = &state.rename;
    view.text("rename-project-name", rename.draft_name.clone());
    let save_note = if rename.save_name.is_empty() {
        String::new()
    } else {
        format!(
            "Save data stays under '{}'. The project folder is not renamed.",
            rename.save_name
        )
    };
    view.text("rename-save-note", save_note);
    let inline_problem = if !rename.error.is_empty() {
        Some(rename.error.clone())
    } else if rename.open && !rename.draft_name.trim().is_empty() && slug_from_project_name(&rename.draft_name).is_err()
    {
        Some("Use lowercase letters and digits with single hyphens, like 'my-game'".into())
    } else {
        None
    };
    view.flag("rename-has-error", inline_problem.is_some());
    view.text("rename-error", inline_problem.clone().unwrap_or_default());
    view.text(
        "rename-name-box",
        if inline_problem.is_some() { "is-invalid" } else { "" },
    );
    view.flag("can-confirm-rename", rename.open);
}
