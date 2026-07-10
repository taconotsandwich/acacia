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

/// Marker prefix carried in an asset drag's plain-text payload. Slint 1.17
/// made drag payloads opaque `data-transfer` values built and read host-side;
/// this prefix replaces the pre-1.17 `application/x-acacia-asset` mime-type
/// check with the same single constant marker.
const ASSET_DRAG_MARKER: &str = "application/x-acacia-asset:";

/// Build the `data-transfer` payload for an Assets-panel drag: the marker
/// prefix plus the asset id, carried as plain text.
pub(in crate::app) fn asset_drag_payload(asset_id: &str) -> slint::DataTransfer {
    slint::DataTransfer::from(slint::SharedString::from(format!(
        "{ASSET_DRAG_MARKER}{asset_id}"
    )))
}

/// Extract the asset id from a hovering or dropped `data-transfer`, or ""
/// when the transfer is not an acacia asset drag (e.g. a dock-tab panel drag
/// or a payload from outside the editor).
pub(in crate::app) fn asset_drag_id(data: &slint::DataTransfer) -> slint::SharedString {
    data.plain_text()
        .ok()
        .and_then(|text| {
            text.strip_prefix(ASSET_DRAG_MARKER)
                .map(slint::SharedString::from)
        })
        .unwrap_or_default()
}

pub(super) fn wire_asset_world_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_asset_drag_payload(|asset_id| asset_drag_payload(asset_id.as_str()));
    bridge.on_asset_drag_id(|data| asset_drag_id(&data));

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
            if asset_kind == "Script" {
                if target_node_id.is_empty() {
                    push_console_entry_synced(
                        &window,
                        &host,
                        ConsoleEntry::warn("Drop a script onto a node to attach it.", "world"),
                    );
                    return;
                }
                // Scripts have no compiled identity of their own until Build
                // Scripts runs; resolve the dropped asset's class name (its file
                // stem, matching the create-script naming convention) to the
                // compiled behavior's fully-qualified name the same way Add
                // Component's attach path expects.
                let full_name = {
                    let snapshot = host.borrow().service().snapshot();
                    let stem = std::path::Path::new(&asset_path)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or_default();
                    snapshot
                        .script_behaviors
                        .iter()
                        .find(|behavior| behavior.simple_name == stem)
                        .map(|behavior| behavior.full_name.clone())
                };
                let Some(full_name) = full_name else {
                    push_console_entry_synced(
                        &window,
                        &host,
                        ConsoleEntry::warn(
                            "Script is not compiled yet; run Build Scripts to attach it.",
                            "world",
                        ),
                    );
                    return;
                };
                run_command(&host, &window, move |service| {
                    service.attach_script_to_node(&target_node_id, &full_name)
                });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_drag_payload_round_trips_through_slint_data_transfer() {
        let payload = asset_drag_payload("asset-123");

        assert_eq!(asset_drag_id(&payload).as_str(), "asset-123");
    }

    #[test]
    fn asset_drag_id_rejects_unmarked_plain_text() {
        let payload = slint::DataTransfer::from(slint::SharedString::from("asset-123"));

        assert!(asset_drag_id(&payload).is_empty());
    }
}
