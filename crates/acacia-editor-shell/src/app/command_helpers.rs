use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::ConsoleEntry;

use crate::MainWindow;

use super::action_context::ActionContext;
use super::{apply_refresh, push_console_entry_synced};

/// The single read-after-write path for every editor action. Borrows the session
/// mutably, runs the command, captures its refresh hints,
/// then reads a fresh snapshot -- all while holding the borrow. The borrow is
/// dropped before `sync_hints` so the panel sync (and any re-entrant UI work it
/// triggers) never observes the `RefCell` as already-borrowed.
pub(super) fn run_command(
    actions: &ActionContext,
    window: &MainWindow,
    f: impl FnOnce(&mut EditorSession) -> EditorCommandResult,
) -> EditorCommandResult {
    let result = {
        let mut session = actions.session().borrow_mut();
        f(&mut session)
    };
    // Borrow released above; `apply_refresh` re-borrows to snapshot + repaint.
    apply_refresh(window, actions, &result.refresh_hints);
    result
}

pub(super) fn apply_live_node_edit(
    window: &MainWindow,
    actions: &ActionContext,
    node_id: &str,
    result: &EditorCommandResult,
) {
    if !result.is_success() {
        return;
    }
    let live_result = actions.session().borrow_mut().apply_live_node_edit(node_id);
    if let Err(err) = live_result {
        push_console_entry_synced(
            window,
            actions.session(),
            actions.ui().floating_windows(),
            ConsoleEntry::warn(err, "play"),
        );
    }
}
