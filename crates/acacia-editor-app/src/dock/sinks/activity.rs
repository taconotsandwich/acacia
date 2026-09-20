use super::{vec_model, PanelSurfaces};
use acacia_editor::presentation::activity::{debugger_rows, task_rows};
use acacia_editor::state::EditorPanelSnapshot;
use slint::SharedString;

pub(super) fn set_log(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let log = surfaces.log();
    let panel = &snapshot.log_panel;
    log.set_log_show_info(panel.options.show_info);
    log.set_log_show_warn(panel.options.show_warn);
    log.set_log_show_error(panel.options.show_error);
    log.set_log_collapse_duplicates(panel.options.collapse_duplicates);
    log.set_selected_log_index(panel.selected.as_ref().map(|row| row.index).unwrap_or(-1));
    log.set_log_rows(vec_model(
        panel
            .rows
            .iter()
            .cloned()
            .map(Into::into)
            .collect::<Vec<crate::LogRow>>(),
    ));
    if let Some(row) = &panel.selected {
        log.set_selected_log_level(row.level.as_str().into());
        log.set_selected_log_summary(row.summary.as_str().into());
        log.set_selected_log_detail(row.detail.as_str().into());
        log.set_selected_log_source(row.source.as_str().into());
        return;
    }
    log.set_selected_log_level(SharedString::new());
    log.set_selected_log_summary(SharedString::new());
    log.set_selected_log_detail(SharedString::new());
    log.set_selected_log_source(SharedString::new());
}

pub(super) fn set_debugger(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let debugger = surfaces.debugger();
    debugger.set_debugger_rows(vec_model(
        debugger_rows(snapshot)
            .into_iter()
            .map(Into::into)
            .collect(),
    ));
}

pub(super) fn set_tasks(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let tasks = surfaces.tasks();
    tasks.set_task_rows(vec_model(
        task_rows(snapshot).into_iter().map(Into::into).collect(),
    ));
}

impl From<acacia_editor::presentation::activity::LogRow> for crate::LogRow {
    fn from(row: acacia_editor::presentation::activity::LogRow) -> Self {
        Self {
            index: row.index,
            level: row.level.into(),
            summary: row.summary.into(),
            detail: row.detail.into(),
            source: row.source.into(),
            selected: row.selected,
        }
    }
}

impl From<acacia_editor::presentation::activity::TaskRow> for crate::TaskRow {
    fn from(row: acacia_editor::presentation::activity::TaskRow) -> Self {
        Self {
            id: row.id.to_string().into(),
            label: row.label.into(),
            status: row.status.into(),
            progress: row.progress,
            message: row.message.into(),
            is_running: row.is_running,
            is_failed: row.is_failed,
        }
    }
}

impl From<acacia_editor::presentation::activity::DebuggerRow> for crate::DebuggerRow {
    fn from(row: acacia_editor::presentation::activity::DebuggerRow) -> Self {
        Self {
            section: row.section.into(),
            label: row.label.into(),
            value: row.value.into(),
            detail: row.detail.into(),
            severity: row.severity.into(),
        }
    }
}
