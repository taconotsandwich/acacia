use super::{log_row, selected_log_index, visible_log_entries, LogOptions, LogRow};
use crate::state::EditorPanelSnapshot;
use std::cell::Cell;

impl Default for LogOptions {
    fn default() -> Self {
        Self {
            show_info: true,
            show_warn: true,
            show_error: true,
            collapse_duplicates: false,
        }
    }
}

#[derive(Debug)]
pub struct LogView {
    options: LogOptions,
    selected: Cell<i32>,
}

impl Default for LogView {
    fn default() -> Self {
        Self {
            options: LogOptions::default(),
            selected: Cell::new(-1),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogPanel {
    pub options: LogOptions,
    pub rows: Vec<LogRow>,
    pub selected: Option<LogRow>,
}

impl Default for LogPanel {
    fn default() -> Self {
        Self {
            options: LogOptions::default(),
            rows: Vec::new(),
            selected: None,
        }
    }
}

impl LogView {
    pub fn select(&self, index: i32) {
        self.selected.set(index);
    }
    pub fn set_options(&mut self, options: LogOptions) {
        self.options = options;
    }
    pub fn clear_selection(&self) {
        self.selected.set(-1);
    }

    /// Publishing resolves a missing/filtered selection to the last visible row.
    /// Remember that row so subsequent publications retain it as entries arrive.
    /// The published panel contains owned data and can be read from other threads.
    pub fn project(&self, snapshot: &EditorPanelSnapshot) -> LogPanel {
        let visible = visible_log_entries(snapshot, self.options);
        let selected = selected_log_index(&visible, self.selected.get());
        self.selected.set(selected);
        let rows = visible
            .iter()
            .map(|(index, entry)| log_row(*index, entry, *index as i32 == selected))
            .collect::<Vec<_>>();
        LogPanel {
            options: self.options,
            selected: rows.iter().find(|row| row.selected).cloned(),
            rows,
        }
    }
}
