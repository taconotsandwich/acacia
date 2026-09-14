use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::console::{push_console_entry_synced, push_console_info};
use super::super::project_paths::selected_asset_paths;
use super::super::ActionContext;
use acacia_editor::presentation::assets::parse_labels;
use acacia_editor::project_paths::project_relative_path;

pub(super) fn wire_asset_edit_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let inspector = surface.global::<crate::InspectorContract>();
    let assets = surface.global::<crate::AssetsContract>();

    inspector.on_rename_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move |new_name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = context.session().borrow().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            let new_name = new_name.to_string();
            run_command(&context, &window, move |session| {
                session.rename_asset(&asset_id, &new_name)
            });
        }
    });

    inspector.on_set_asset_labels({
        let context = context.clone();
        let weak = window.as_weak();
        move |labels| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = context.session().borrow().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            let labels = parse_labels(labels.as_str());
            run_command(&context, &window, move |session| {
                session.set_asset_labels(&asset_id, labels)
            });
        }
    });

    assets.on_move_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = context.project_root();
            let (asset_id, current_name) = {
                let h = context.session().borrow();
                let snap = h.snapshot();
                let name = snap
                    .assets
                    .iter()
                    .find(|a| a.id == snap.selected_asset_id)
                    .map(|a| a.name.clone())
                    .unwrap_or_default();
                (snap.selected_asset_id, name)
            };
            if asset_id.is_empty() {
                return;
            }
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .set_file_name(&current_name)
                .save_file()
            else {
                return;
            };
            let arg = project_relative_path(root.as_path(), &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&context, &window, move |session| {
                session.move_asset(&asset_id, &arg)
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
            let Some((relative, absolute)) =
                selected_asset_paths(context.session(), context.project_root().as_path())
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
            let Some((relative, absolute)) =
                selected_asset_paths(context.session(), context.project_root().as_path())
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
