use std::cell::RefCell;
use std::rc::Rc;

use acacia_console::{LogEntry, LogLevel};
use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorRefreshHint;
use acacia_editor::state::ConsoleEntry;

use crate::MainWindow;

use super::surface_sync::sync_hints_surfaces;

/// Map an engine log entry to an editor console entry. The log category (the
/// `tracing` target) becomes the console source.
pub(super) fn log_entry_to_console(entry: &LogEntry) -> ConsoleEntry {
    let message = entry.message.to_string();
    let source = entry.category.to_string();
    match entry.level {
        LogLevel::Warning => ConsoleEntry::warn(message, source),
        LogLevel::Error | LogLevel::Assert => ConsoleEntry::error(message, source),
        LogLevel::Verbose | LogLevel::Log => ConsoleEntry::info(message, source),
    }
}

/// Rebuild the console panel from the host's current console entries (a
/// `Console`-only refresh). Used after draining engine logs or pushing command
/// output, both of which append to the same console model.
pub(super) fn sync_console(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let snapshot = host.borrow().service().snapshot();
    sync_hints_surfaces(window, &snapshot, &[EditorRefreshHint::Console]);
}

/// Surface an editor error to the live console panel (and stderr) rather than
/// failing silently. Used by the play / reflect paths where a failure would
/// otherwise leave the viewport frozen with no feedback. The caller must hold no
/// borrow of `host` when calling this.
pub(super) fn push_console_error(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    message: String,
    source: &str,
) {
    eprintln!("acacia-editor-shell: {message}");
    host.borrow_mut()
        .service_mut()
        .push_console_entry(ConsoleEntry::error(message, source));
    sync_console(window, host);
}

/// Push an informational line into the editor console (mirrors
/// [`push_console_error`] for the project-switch handlers, which report
/// "Opened ... in a new editor window" / "Project is already open." as info).
pub(super) fn push_console_info(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    message: String,
    source: &str,
) {
    push_console_entry_synced(window, host, ConsoleEntry::info(message, source));
}

/// Report missing built runtime asset data for a viewport. Info for a project
/// that has never been built (there is nothing to resolve yet); Warn once the
/// registry lists assets, because then already-authored content silently fails
/// to render until the project is rebuilt.
pub(super) fn push_missing_runtime_data_notice(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    message: String,
    source: &str,
) {
    let has_assets = !host.borrow().service().snapshot().assets.is_empty();
    let entry = if has_assets {
        ConsoleEntry::warn(message, source)
    } else {
        ConsoleEntry::info(message, source)
    };
    push_console_entry_synced(window, host, entry);
}

/// Push a pre-built console entry and re-sync the console surface. Lets callers
/// route warnings/errors (e.g. a failed external open) through the same path as
/// `push_console_info` without hardcoding the log level.
pub(super) fn push_console_entry_synced(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    entry: ConsoleEntry,
) {
    host.borrow_mut().service_mut().push_console_entry(entry);
    sync_console(window, host);
}
