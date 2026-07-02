use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::{EditorCommandResult, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

use crate::viewport_contract::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::{merge_command_hints, run_command};
use super::super::console::push_console_entry_synced;

pub(super) fn wire_asset_world_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_instantiate_node_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (asset_path, asset_kind, selected_node) = {
                let snapshot = host.borrow().service().snapshot();
                let (path, kind) = snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == snapshot.selected_asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default();
                (path, kind, snapshot.selected_node_id)
            };
            if asset_path.is_empty() || asset_kind != "Node" {
                return;
            }
            let parent = (!selected_node.is_empty()).then_some(selected_node);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset(&asset_path, parent) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    bridge.on_drop_asset_onto_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset_id, target_node_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let target_node_id = target_node_id.to_string();
            let (asset_path, asset_kind) = {
                let snapshot = host.borrow().service().snapshot();
                snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default()
            };
            if asset_path.is_empty() {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            if asset_kind != "Node" {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn(
                        "Only node assets can be dropped into the hierarchy.",
                        "world",
                    ),
                );
                return;
            }
            let parent = (!target_node_id.is_empty()).then_some(target_node_id);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset(&asset_path, parent) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    bridge.on_drop_asset_onto_viewport({
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let weak = window.as_weak();
        move |asset_id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let (asset_path, asset_kind) = {
                let snapshot = host.borrow().service().snapshot();
                snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default()
            };
            if asset_path.is_empty() {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            if asset_kind != "Node" {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn(
                        "Only node assets can be dropped into the viewport.",
                        "world",
                    ),
                );
                return;
            }
            let position = renderer.borrow().drop_position_at(x as f32, y as f32);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset_at(&asset_path, None, position) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });
}
