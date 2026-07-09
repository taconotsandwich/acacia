use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandStatus;

use crate::MainWindow;

use super::command_helpers::run_command;
use super::toast::{push_toast, ToastKind};

/// Whether the current world has unsaved edits. Read straight off the live
/// snapshot so the dirty prompt (File menu actions, quit) reflects the same
/// `is-world-dirty` the toolbar Save button gates on.
pub(super) fn world_is_dirty(host: &Rc<RefCell<EditorHost>>) -> bool {
    host.borrow().service().snapshot().is_world_dirty
}

/// Resolve a discarding world action (New / Open / Close / quit) against the
/// unsaved-changes prompt. Returns `true` when the caller should proceed with
/// the swap, `false` when the user cancelled or the requested save failed.
///
/// When the world is clean the action proceeds with no dialog. When it is dirty
/// a native Yes/No/Cancel dialog asks whether to save first: Yes saves through
/// `run_command` (so the World hint repaints) and proceeds only if the save
/// succeeded, reporting any failure to the console and aborting; No discards and
/// proceeds; Cancel aborts. The dialog is the shell's only modal surface (there
/// is no in-window modal infrastructure), so it blocks the UI thread like the
/// file pickers do.
pub(super) fn confirm_discard_unsaved_world(
    host: &Rc<RefCell<EditorHost>>,
    window: &MainWindow,
) -> bool {
    if !world_is_dirty(host) {
        return true;
    }
    match rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Unsaved Changes")
        .set_description("Save changes to the current world?")
        .set_buttons(rfd::MessageButtons::YesNoCancel)
        .show()
    {
        rfd::MessageDialogResult::Yes => {
            let result = run_command(host, window, |service| service.save_world());
            if result.status == EditorCommandStatus::Failed {
                // `save_world` already routed its error to the console; just abort
                // the swap so the user does not silently lose their edits.
                return false;
            }
            push_toast(window, ToastKind::Info, "World saved");
            true
        }
        rfd::MessageDialogResult::No => true,
        _ => false,
    }
}
