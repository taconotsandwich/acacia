use acacia_editor::state::EditorPanelSnapshot;
use slint::SharedString;

use super::PanelSurfaces;

use acacia_editor::authoring_source::read_node_asset_nodes;
use acacia_editor::presentation::asset_inspector::node_asset_target_asset;
use acacia_editor::presentation::assets::{asset_data_type_label, asset_icon};
use acacia_editor::presentation::hierarchy::preorder_indices;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use acacia_editor::presentation::ui_document::UiElementInspectorTarget;
#[cfg(not(feature = "editor-package-acacia-ui"))]
pub(super) struct UiElementInspectorTarget;

pub(super) fn set_inspector_target(
    surfaces: &PanelSurfaces,
    snapshot: &EditorPanelSnapshot,
    focused_ui_element: Option<&UiElementInspectorTarget>,
) {
    let bridge = surfaces.bridge();
    let inspector = surfaces.inspector();
    #[cfg(feature = "editor-package-acacia-ui")]
    if let Some(target) = focused_ui_element {
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_name(SharedString::from(target.name.as_str()));
        inspector.set_inspector_target_kind(SharedString::from("UI Element"));
        inspector.set_inspector_target_data_type(SharedString::new());
        inspector.set_inspector_target_icon(SharedString::from("ui-document"));
        inspector.set_inspector_target_source(SharedString::from(target.source.as_str()));
        bridge.set_inspector_target_type(SharedString::from("ui-element"));
        bridge.set_inspector_can_rename(false);
        inspector.set_inspector_has_enabled_toggle(false);
        inspector.set_inspector_target_enabled(true);
        return;
    }
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let _ = focused_ui_element;

    // The project-settings target carries an empty target id (the category lives
    // in each row's `field_key`), so it can't be resolved against a node/asset.
    // Drive the header from the target type directly: a fixed "Project Settings"
    // name, no kind/source/rename/enable affordances, and the project-settings
    // type so the inspector widgets route edits to `edit-project-setting`.
    if snapshot.inspector_target_type == "project-settings" {
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_name(SharedString::from("Project Settings"));
        inspector.set_inspector_target_kind(SharedString::new());
        inspector.set_inspector_target_data_type(SharedString::new());
        inspector.set_inspector_target_icon(SharedString::new());
        inspector.set_inspector_target_source(SharedString::from("Project"));
        bridge.set_inspector_target_type(SharedString::from("project-settings"));
        bridge.set_inspector_can_rename(false);
        inspector.set_inspector_has_enabled_toggle(false);
        inspector.set_inspector_target_enabled(true);
        return;
    }

    if let Some(node) = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.inspector_target_id)
    {
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_name(SharedString::from(node.name.as_str()));
        inspector.set_inspector_target_kind(SharedString::new());
        inspector.set_inspector_target_data_type(SharedString::new());
        inspector.set_inspector_target_icon(SharedString::new());
        inspector.set_inspector_target_source(SharedString::from("World Node"));
        bridge.set_inspector_target_type(SharedString::from("node"));
        bridge.set_inspector_can_rename(true);
        inspector.set_inspector_has_enabled_toggle(true);
        inspector.set_inspector_target_enabled(node.active);
        return;
    }

    if let Some(asset) = node_asset_target_asset(snapshot) {
        if let Ok(nodes) = read_node_asset_nodes(&snapshot.project_path, asset) {
            let requested_node_id = surfaces
                .asset_structure()
                .get_asset_structure_selected_id()
                .to_string();
            let selected_id = if nodes.iter().any(|node| node.id == requested_node_id) {
                requested_node_id
            } else {
                preorder_indices(&nodes)
                    .first()
                    .map(|index| nodes[*index].id.clone())
                    .unwrap_or_default()
            };
            if let Some(node) = nodes.iter().find(|node| node.id == selected_id) {
                bridge.set_has_inspector_selection(true);
                bridge.set_inspector_target_id(SharedString::from(node.id.as_str()));
                bridge.set_inspector_target_name(SharedString::from(node.name.as_str()));
                inspector.set_inspector_target_kind(SharedString::from(
                    node.dimension.as_serialized_key(),
                ));
                inspector.set_inspector_target_data_type(SharedString::new());
                inspector.set_inspector_target_icon(SharedString::from("node"));
                inspector.set_inspector_target_source(SharedString::from(format!(
                    "Node Asset: {}",
                    asset.name
                )));
                bridge.set_inspector_target_type(SharedString::from("node-asset"));
                bridge.set_inspector_can_rename(false);
                inspector.set_inspector_has_enabled_toggle(false);
                inspector.set_inspector_target_enabled(node.active);
                return;
            }
        }
    }

    if let Some(asset) = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.inspector_target_id)
    {
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_name(SharedString::from(asset.name.as_str()));
        inspector.set_inspector_target_kind(SharedString::from(asset.kind.as_str()));
        inspector.set_inspector_target_data_type(SharedString::from(asset_data_type_label(asset)));
        inspector.set_inspector_target_icon(SharedString::from(asset_icon(asset)));
        inspector.set_inspector_target_source(SharedString::from("Asset"));
        bridge.set_inspector_target_type(SharedString::from("asset"));
        // The inspector name field renames assets (via rename-asset) as well as
        // nodes now that the asset browser's own rename strip is gone; the asset
        // still exposes no enable toggle.
        bridge.set_inspector_can_rename(true);
        inspector.set_inspector_has_enabled_toggle(false);
        inspector.set_inspector_target_enabled(true);
        return;
    }

    bridge.set_has_inspector_selection(false);
    bridge.set_inspector_target_id(SharedString::new());
    bridge.set_inspector_target_name(SharedString::new());
    inspector.set_inspector_target_kind(SharedString::new());
    inspector.set_inspector_target_data_type(SharedString::new());
    inspector.set_inspector_target_icon(SharedString::new());
    inspector.set_inspector_target_source(SharedString::new());
    bridge.set_inspector_target_type(SharedString::from("none"));
    bridge.set_inspector_can_rename(false);
    inspector.set_inspector_has_enabled_toggle(false);
    inspector.set_inspector_target_enabled(false);
}
