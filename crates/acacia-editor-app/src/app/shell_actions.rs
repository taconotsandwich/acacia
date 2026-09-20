use acacia_editor_host::document_workflow::DocumentIntent;
use slint::{CloseRequestResponse, ComponentHandle};

use crate::MainWindow;

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::world_lifecycle::run_document_transition;
use super::ActionContext;

fn prepare_quit(context: &ActionContext, window: &MainWindow) -> CloseRequestResponse {
    let response = if run_document_transition(context, window, DocumentIntent::Quit) {
        CloseRequestResponse::HideWindow
    } else {
        CloseRequestResponse::KeepWindowShown
    };
    if response == CloseRequestResponse::HideWindow {
        context.ui().floating_windows().hide_all_windows();
    }
    response
}

/// Quit-time guard on the main window. This is the editor's only on-close hook
/// and belongs to the one main window rather than to the per-window action
/// registry: the floating panels keep their own close handler that re-docks
/// instead of closing. Shares the document workflow with File > Exit.
pub(super) fn wire_main_window_close_guard(window: &MainWindow, context: &ActionContext) {
    window.window().on_close_requested({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return CloseRequestResponse::HideWindow;
            };
            prepare_quit(&context, &window)
        }
    });
}

pub(super) fn wire_shell_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    input::wire_input(surface, context);
    let actions = surface.global::<crate::EditorActions>();

    // File > Exit: the menu-driven equivalent of the OS close button. The
    // native close-requested hook only fires from an OS window-manager
    // gesture, so a menu item needs its own path to the same guard; hiding the
    // main window and its owned floating panels then ends the process.
    actions.on_file_exit({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if prepare_quit(&context, &window) == CloseRequestResponse::HideWindow {
                let _ = window.window().hide();
            }
        }
    });

    // Escape shortcut: drop the active node selection. `clear_selection` empties
    // the session-authoritative multi-selection set as well, so the cleared
    // hierarchy highlight shows on the next snapshot without any bridge mirror.
    actions.on_clear_selection({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.clear_selection());
        }
    });
}

mod input;
pub(super) use input::sync_input;
