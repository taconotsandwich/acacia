use acacia_editor::session::EditorSession;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{EditorBridge, MainWindow, RecentProjectRow};

use super::floating_windows::FloatingWindows;

/// Refresh the File menu's Recent Projects rows from the launcher's persisted
/// list (most-recent first). Pushed into the main window's bridge and every
/// floating panel's bridge so a re-tabbed/floated File menu reads the same list.
pub(super) fn refresh_recent_project_rows(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    session: &EditorSession,
) {
    let rows = recent_project_rows(session);
    window
        .global::<EditorBridge>()
        .set_recent_project_rows(rows.clone());
    floating_windows.for_each(|floating| {
        floating
            .global::<EditorBridge>()
            .set_recent_project_rows(rows.clone());
    });
}

/// Build the Slint `RecentProjectRow` model from the launcher's recent entries.
pub(super) fn recent_project_rows(session: &EditorSession) -> ModelRc<RecentProjectRow> {
    let rows = session
        .recent_projects()
        .into_iter()
        .map(|entry| RecentProjectRow {
            name: SharedString::from(entry.name),
            path: SharedString::from(entry.path),
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(rows))
}
