//! The notices the launcher shows: across the top of the project list, and
//! at the top of the inspector for the selected project.

use acacia_launcher::presentation::notices::{self, Notice};
use acacia_ui_mount::dom::UICollectionRow;

use super::View;
use super::projects::display_path;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let shown = global(state);
    view.flag("has-notices", !shown.is_empty());
    view.rows("notices", rows(shown));
    let project = for_selection(state);
    view.flag("has-project-notices", !project.is_empty());
    view.rows("project-notices", rows(project));
}

/// The notices across the top of the project list, keyed as their rows are:
/// a missing projects folder first, for as long as it is missing, then the
/// ones told, oldest first.
pub(crate) fn global(state: &LauncherState) -> Vec<(String, Notice)> {
    let root = state.controller.project_root();
    // Before the first project the folder is made when it is first needed.
    let root_gone = !root.is_dir() && !state.controller.projects().is_empty();
    root_gone
        .then(|| ("root".to_owned(), notices::root_missing(&display_path(root))))
        .into_iter()
        .chain(
            state
                .notices
                .iter()
                .map(|(told, notice)| (format!("notice:{told}"), notice.clone())),
        )
        .collect()
}

/// The notice on the selected project, keyed as its row is.
pub(crate) fn for_selection(state: &LauncherState) -> Vec<(String, Notice)> {
    let Some(selection) = state.controller.selection() else {
        return Vec::new();
    };
    state
        .project_notice(&selection.path)
        .map(|notice| ("project".to_owned(), notice.clone()))
        .into_iter()
        .collect()
}

fn rows(notices: Vec<(String, Notice)>) -> Vec<UICollectionRow> {
    notices
        .into_iter()
        .map(|(key, notice)| {
            let action = notice.action.as_ref().map_or("", |action| action.label());
            UICollectionRow::new(key)
                .text("tone", format!("banner-{}", notice.tone.name()))
                .text("text", notice.text)
                .text("action", action)
                .flag("has-action", !action.is_empty())
                .flag("dismissable", notice.dismissable)
                .flag(
                    "is-warn",
                    matches!(notice.tone, acacia_launcher::presentation::notices::NoticeTone::Warn),
                )
                .flag(
                    "is-error",
                    matches!(notice.tone, acacia_launcher::presentation::notices::NoticeTone::Error),
                )
        })
        .collect()
}
