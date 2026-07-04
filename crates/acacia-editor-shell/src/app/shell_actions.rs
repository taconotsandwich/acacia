use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandStatus;
use slint::{CloseRequestResponse, ComponentHandle};

use crate::{EditorBridge, MainWindow};

use super::command_helpers::run_command;
use super::model_helpers::string_model;
use super::surface_sync::set_text_input_focused_surfaces;
use super::toast::{push_toast, ToastKind};
use super::world_lifecycle::world_is_dirty;

/// Shared unsaved-changes guard for both the OS close button and File > Exit.
/// A clean world proceeds immediately; a dirty one raises a Yes/No/Cancel
/// prompt: Yes saves (and keeps the window open if the save fails, so a failed
/// save never silently discards edits), No discards, Cancel stays.
fn confirm_quit(host: &Rc<RefCell<EditorHost>>, window: &MainWindow) -> CloseRequestResponse {
    if !world_is_dirty(host) {
        return CloseRequestResponse::HideWindow;
    }
    match rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Unsaved Changes")
        .set_description("Save changes to the current world before quitting?")
        .set_buttons(rfd::MessageButtons::YesNoCancel)
        .show()
    {
        rfd::MessageDialogResult::Yes => {
            let result = run_command(host, window, |service| service.save_world());
            if result.status == EditorCommandStatus::Failed {
                // Save failed (error already on the console); keep the
                // window open so the user does not lose their edits.
                CloseRequestResponse::KeepWindowShown
            } else {
                push_toast(window, ToastKind::Info, "World saved");
                CloseRequestResponse::HideWindow
            }
        }
        rfd::MessageDialogResult::No => CloseRequestResponse::HideWindow,
        _ => CloseRequestResponse::KeepWindowShown,
    }
}

pub(super) fn wire_shell_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<EditorBridge>();

    // Quit-time guard on the main window. This is the editor's only on-close
    // hook -- the floating panels keep their own handler that re-docks instead
    // of closing. Shares `confirm_quit` with File > Exit below.
    window.window().on_close_requested({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return CloseRequestResponse::HideWindow;
            };
            confirm_quit(&host, &window)
        }
    });

    // File > Exit: the menu-driven equivalent of the OS close button. The
    // native close-requested hook only fires from an OS window-manager
    // gesture, so a menu item needs its own path to the same guard; hiding the
    // main window then ends the process (the shell is single-window).
    bridge.on_file_exit({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if confirm_quit(&host, &window) == CloseRequestResponse::HideWindow {
                let _ = window.window().hide();
            }
        }
    });

    // Escape shortcut: drop the active node selection and the hierarchy
    // multi-selection set, mirroring how delete-node clears the set after a
    // successful delete so the cleared selection shows immediately.
    bridge.on_clear_selection({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_world_hierarchy_selected_ids(string_model(Vec::new()));
            run_command(&host, &window, |service| service.clear_selection());
        }
    });

    // Return keyboard focus to the main window's root FocusScope after a text
    // field blurs. Slint's clear-focus() leaves window focus on nothing, so
    // without this the global shortcuts go dead until the next click.
    bridge.on_restore_root_focus({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window.invoke_give_root_focus();
            }
        }
    });

    // Focus THIS window's own root scope. Wired locally (not through the floating
    // forwarders) so each window re-arms its own root: popup search fields call
    // it before show() so Slint captures the root scope as the popup's
    // focus-item-in-parent and every close path restores focus here, clearing
    // text-input-focused and unwedging the window's focus chain.
    bridge.on_focus_window_root({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window.invoke_give_root_focus();
            }
        }
    });

    // A field gained/lost keyboard focus. The native macOS menu bar is
    // per-OS-window, so every window's Edit-menu gate (Undo/Redo/Duplicate/
    // Delete/Rename) must see the same flag: fan it out to the main window and
    // every floating panel window, not just the emitting one. Floating windows
    // forward their `set-text-focus` here, so this is the single fan-out point.
    bridge.on_set_text_focus({
        let weak = window.as_weak();
        move |focused| {
            if let Some(window) = weak.upgrade() {
                set_text_input_focused_surfaces(&window, focused);
            }
        }
    });
}
