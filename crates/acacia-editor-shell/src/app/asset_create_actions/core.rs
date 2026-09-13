use acacia_editor::asset_tree::join_asset_folder;
use acacia_editor::session::EditorCommandStatus;
use slint::{ComponentHandle, SharedString};

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::{
    asset_id_for_path, merge_command_hints, reveal_created_asset, run_command,
};
use super::super::ActionContext;
use acacia_editor::project_paths::{unique_asset_stem, unique_folder_name};

pub(super) fn wire_core_asset_create_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    bridge.on_create_folder({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let snapshot = context.session().borrow().snapshot();
            let parent = snapshot.asset_browser_folder.clone();
            let name = unique_folder_name(&snapshot.assets, &parent, "NewFolder");
            let folder = join_asset_folder(&parent, &name);
            run_command(&context, &window, move |session| {
                let mut result = session.create_asset_folder(&parent, &name);
                if result.status != EditorCommandStatus::Failed {
                    merge_command_hints(&mut result, session.set_asset_browser_folder(&folder));
                }
                result
            });
        }
    });

    bridge.on_create_data_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move |type_name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let type_name = type_name.to_string();
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "data", &type_name);
            run_command(&context, &window, move |session| {
                let (result, asset_id) = session.create_data_asset(&type_name, &name);
                reveal_created_asset(session, result, "data", &asset_id.unwrap_or_default())
            });
        }
    });

    bridge.on_create_script({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "scripts", "NewScript");
            let path = format!("assets/scripts/csharp/{name}.cs");
            let result = run_command(&context, &window, {
                let path = path.clone();
                move |session| {
                    let result = session.create_script_asset(&name);
                    let asset_id = asset_id_for_path(session, &path);
                    reveal_created_asset(session, result, "scripts", &asset_id)
                }
            });
            // Land with the rename field focused, matching hierarchy's F2 inline
            // rename on newly created nodes -- the inspector name field watches
            // this against the just-revealed selected-asset-path and self-clears.
            // Only
            // on success: a failed create must not leave the flag lingering to
            // steal focus into the rename editor on a later unrelated selection
            // that happens to match this path.
            if result.status != EditorCommandStatus::Failed {
                window
                    .global::<EditorBridge>()
                    .set_pending_asset_rename_path(SharedString::from(path));
            }
        }
    });
}
