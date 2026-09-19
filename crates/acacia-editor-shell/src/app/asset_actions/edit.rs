use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::console::{push_console_entry_synced, push_console_info};
use super::super::ActionContext;
use acacia_editor_host::file_selection::selected_asset_paths;

pub(super) fn wire_asset_edit_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let assets = surface.global::<crate::AssetsContract>();

    assets.on_move_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(selection) = acacia_editor_host::file_selection::FileSelection::move_asset(
                &context.session().borrow(),
            ) else {
                return;
            };
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(&selection.directory)
                .set_file_name(&selection.filename)
                .save_file()
            else {
                return;
            };
            run_command(&context, &window, move |session| {
                selection.finish(session, &picked)
            });
        }
    });

    assets.on_delete_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.delete_selected_asset());
        }
    });

    bridge.on_open_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some((relative, absolute)) = selected_asset_paths(&context.session().borrow())
            else {
                return;
            };
            match opener::open(&absolute) {
                Ok(()) => push_console_info(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    format!("Opened {relative} in the default app."),
                    "assets",
                ),
                Err(err) => push_console_entry_synced(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    ConsoleEntry::error(format!("Failed to open {relative}: {err}"), "assets"),
                ),
            }
        }
    });

    assets.on_reveal_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some((relative, absolute)) = selected_asset_paths(&context.session().borrow())
            else {
                return;
            };
            match opener::reveal(&absolute) {
                Ok(()) => push_console_info(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    format!("Revealed {relative} in the file manager."),
                    "assets",
                ),
                Err(err) => push_console_entry_synced(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    ConsoleEntry::error(format!("Failed to reveal {relative}: {err}"), "assets"),
                ),
            }
        }
    });
}
