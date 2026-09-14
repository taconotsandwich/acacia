use acacia_editor_host::document_workflow::DocumentIntent;
use slint::{CloseRequestResponse, ComponentHandle};

use crate::{EditorBridge, MainWindow};

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::surface_sync::set_text_input_focused_surfaces;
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
    let bridge = surface.global::<EditorBridge>();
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

    // Return keyboard focus to the main window's root FocusScope after a text
    // field blurs. Slint's clear-focus() leaves window focus on nothing, so
    // without this the global shortcuts go dead until the next click.
    actions.on_restore_root_focus({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window.invoke_give_root_focus();
            }
        }
    });

    // Focus THIS window's own root scope, so each window re-arms its own root:
    // popup search fields call it before show() so Slint captures the root scope
    // as the popup's focus-item-in-parent and every close path restores focus
    // here, clearing text-input-focused and unwedging the window's focus chain.
    actions.on_focus_window_root({
        let handle = surface.handle();
        move || handle.give_root_focus()
    });

    // A field gained/lost keyboard focus. The native macOS menu bar is
    // per-OS-window, so every window's Edit-menu gate (Undo/Redo/Duplicate/
    // Delete/Rename) must see the same flag: fan it out to the main window and
    // every floating panel window, not just the emitting one. Floating windows
    // forward their `set-text-focus` here, so this is the single fan-out point.
    bridge.on_set_text_focus({
        let context = context.clone();
        let weak = window.as_weak();
        move |focused| {
            if let Some(window) = weak.upgrade() {
                set_text_input_focused_surfaces(&window, context.ui().floating_windows(), focused);
            }
        }
    });
}
