use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::asset_tree::join_asset_folder;
use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandStatus;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::{
    asset_id_for_path, merge_command_hints, reveal_created_asset, run_command,
};
use super::super::project_paths::{unique_asset_stem, unique_folder_name};

pub(super) fn wire_core_asset_create_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_create_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let snapshot = host.borrow().service().snapshot();
            let parent = snapshot.asset_browser_folder.clone();
            let name = unique_folder_name(&snapshot.assets, &parent, "NewFolder");
            let folder = join_asset_folder(&parent, &name);
            run_command(&host, &window, move |service| {
                let mut result = service.create_asset_folder(&parent, &name);
                if result.status != EditorCommandStatus::Failed {
                    merge_command_hints(&mut result, service.set_asset_browser_folder(&folder));
                }
                result
            });
        }
    });

    bridge.on_create_data_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |type_name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let type_name = type_name.to_string();
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "data", &type_name);
            run_command(&host, &window, move |service| {
                let (result, asset_id) = service.create_data_asset(&type_name, &name);
                reveal_created_asset(service, result, "data", &asset_id.unwrap_or_default())
            });
        }
    });

    bridge.on_create_script({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "scripts", "NewScript");
            let path = format!("assets/scripts/{name}.cs");
            let result = run_command(&host, &window, {
                let path = path.clone();
                move |service| {
                    let result = service.create_script_asset(&name);
                    let asset_id = asset_id_for_path(service, &path);
                    reveal_created_asset(service, result, "scripts", &asset_id)
                }
            });
            // Land with the rename field focused, matching hierarchy's F2 inline
            // rename on newly created nodes -- the selection strip watches this
            // against the just-revealed selected-asset-path and self-clears. Only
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
