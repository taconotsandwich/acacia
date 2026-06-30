use acacia_editor::recent::LauncherService;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{EditorBridge, MainWindow, RecentProjectRow};

use super::FLOATING_WINDOWS;

/// Refresh the File menu's Recent Projects rows from the launcher's persisted
/// list (most-recent first). Pushed into the main window's bridge and every
/// floating panel's bridge so a re-tabbed/floated File menu reads the same list.
pub(super) fn refresh_recent_project_rows(window: &MainWindow, launcher: &LauncherService) {
    let rows = recent_project_rows(launcher);
    window
        .global::<EditorBridge>()
        .set_recent_project_rows(rows.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_recent_project_rows(rows.clone());
        }
    });
}

/// Build the Slint `RecentProjectRow` model from the launcher's recent entries.
fn recent_project_rows(launcher: &LauncherService) -> ModelRc<RecentProjectRow> {
    let rows = launcher
        .recent_projects()
        .into_iter()
        .map(|entry| RecentProjectRow {
            name: SharedString::from(entry.name),
            path: SharedString::from(entry.path),
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(rows))
}
