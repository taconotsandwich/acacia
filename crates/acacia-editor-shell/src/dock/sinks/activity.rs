use super::{vec_model, PanelSurfaces};
use acacia_editor::presentation::activity::{
    debugger_rows, log_row, task_rows, visible_log_entries, LogOptions,
};
use acacia_editor::presentation::activity::{log_level_label, log_summary, selected_log_index};
use acacia_editor::state::EditorPanelSnapshot;
use slint::SharedString;

pub(super) fn set_log(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let log = surfaces.log();
    let options = LogOptions {
        show_info: log.get_log_show_info(),
        show_warn: log.get_log_show_warn(),
        show_error: log.get_log_show_error(),
        collapse_duplicates: log.get_log_collapse_duplicates(),
    };
    let visible = visible_log_entries(snapshot, options);
    let requested = log.get_selected_log_index();
    let selected_index = selected_log_index(&visible, requested);
    log.set_selected_log_index(selected_index);

    let rows = visible
        .iter()
        .map(|(index, entry)| log_row(*index, entry, *index as i32 == selected_index).into())
        .collect::<Vec<crate::LogRow>>();
    log.set_log_rows(vec_model(rows));

    if selected_index >= 0 {
        if let Some((_, entry)) = visible
            .iter()
            .find(|(index, _)| *index as i32 == selected_index)
        {
            log.set_selected_log_level(SharedString::from(log_level_label(&entry.level)));
            log.set_selected_log_summary(SharedString::from(log_summary(&entry.message)));
            log.set_selected_log_detail(SharedString::from(entry.message.as_str()));
            log.set_selected_log_source(SharedString::from(entry.source.as_str()));
            return;
        }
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
            id: row.id,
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
