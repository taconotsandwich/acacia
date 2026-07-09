use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::thumbnails::is_image_path;
use crate::EditorBridge;

use super::asset_structure::{is_node_asset, read_node_asset_nodes, selected_asset};
use super::hierarchy::{hierarchy_row_name, preorder_indices};
#[cfg(feature = "editor-package-acacia-ui")]
use super::ui_document::is_ui_document_asset;

pub(super) fn set_viewport_context(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_viewport_context_kind(SharedString::from("world"));
    let (label, detail, message, has_preview) = world_viewport_context(snapshot);
    bridge.set_viewport_context_label(SharedString::from(label.as_str()));
    bridge.set_viewport_context_detail(SharedString::from(detail.as_str()));
    bridge.set_viewport_context_message(SharedString::from(message.as_str()));
    bridge.set_viewport_context_has_preview(has_preview);
}

pub(super) fn set_asset_preview_context(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    let (label, detail, message, has_preview) = asset_preview_context(bridge, snapshot);
    bridge.set_asset_preview_label(SharedString::from(label.as_str()));
    bridge.set_asset_preview_detail(SharedString::from(detail.as_str()));
    bridge.set_asset_preview_message(SharedString::from(message.as_str()));
    bridge.set_asset_preview_has_preview(has_preview);
    #[cfg(feature = "editor-package-acacia-ui")]
    let ui_document = selected_asset(snapshot).is_some_and(is_ui_document_asset);
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let ui_document = false;
    bridge.set_asset_preview_ui_document(ui_document);
}

pub(super) fn world_viewport_context(
    snapshot: &EditorPanelSnapshot,
) -> (String, String, String, bool) {
    let detail = if snapshot.selected_node_ids.len() > 1 {
        format!("{} selected nodes", snapshot.selected_node_ids.len())
    } else if !snapshot.selected_node_name.is_empty() {
        format!("Selected node: {}", snapshot.selected_node_name)
    } else {
        // NOT `snapshot.viewport_status` -- that is a one-shot per-command
        // message ("Deleted node: X", "World saved.", ...) that a mutating
        // command leaves behind after clearing the selection. Falling back to
        // it here made this caption disagree with the "No selection" the
        // inspector's own status text shows the same instant (finding N4).
        // Transient action feedback belongs on the toast overlay (X1), not
        // recycled as a stale selection caption.
        "No selection".to_string()
    };
    ("World".to_string(), detail, String::new(), true)
}

fn asset_preview_context(
    bridge: &EditorBridge,
    snapshot: &EditorPanelSnapshot,
) -> (String, String, String, bool) {
    let Some(asset) = selected_asset(snapshot) else {
        return (
            "Asset Preview".to_string(),
            "Select a structured asset to preview.".to_string(),
            String::new(),
            false,
        );
    };

    let selected_id = bridge.get_asset_structure_selected_id().to_string();
    let selected_name =
        hierarchy_row_name(&bridge.get_asset_structure_rows(), selected_id.as_str());
    let status = bridge.get_asset_structure_status().to_string();
    let structure_kind = bridge.get_asset_structure_kind().to_string();
    let kind = if structure_kind.is_empty() {
        asset.kind.clone()
    } else {
        structure_kind
    };
    let image_preview = is_image_path(&asset.path);
    let component_summary =
        node_asset_preview_component_summary(snapshot, asset, selected_id.as_str());
    #[cfg(feature = "editor-package-acacia-ui")]
    let ui_preview_message = if is_ui_document_asset(asset) {
        ui_preview_mode_message(bridge.get_asset_preview_ui_mode())
    } else {
        String::new()
    };
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let ui_preview_message = String::new();
    let detail = if image_preview {
        format!("Image {}", asset.path)
    } else if let Some(name) = selected_name {
        if component_summary.is_empty() {
            format!("Selected structure row: {name}")
        } else {
            format!("Selected structure row: {name} | {component_summary}")
        }
    } else if !status.is_empty() {
        status
    } else {
        format!("Authoring {}", asset.path)
    };
    let has_preview =
        image_preview || is_node_asset(asset) || is_ui_document_preview_asset_cfg(asset);
    (
        format!("{kind}: {}", asset.name),
        detail,
        ui_preview_message,
        has_preview,
    )
}

fn node_asset_preview_component_summary(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
    selected_node_id: &str,
) -> String {
    if !is_node_asset(asset) {
        return String::new();
    }
    let Ok(nodes) = read_node_asset_nodes(snapshot, asset) else {
        return String::new();
    };
    let selected_id = if nodes.iter().any(|node| node.id == selected_node_id) {
        selected_node_id.to_string()
    } else {
        preorder_indices(&nodes)
            .first()
            .map(|index| nodes[*index].id.clone())
            .unwrap_or_default()
    };
    let Some(node) = nodes.iter().find(|node| node.id == selected_id) else {
        return String::new();
    };
    let component_count = node.components.len();
    let script_count = node.scripts.len();
    match (component_count, script_count) {
        (0, 0) => "No components or scripts".to_string(),
        (_, 0) => format!("{component_count} components"),
        (0, _) => format!("{script_count} scripts"),
        _ => format!("{component_count} components, {script_count} scripts"),
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn is_ui_document_preview_asset_cfg(asset: &AssetEntry) -> bool {
    is_ui_document_asset(asset)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_ui_document_preview_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_preview_mode_message(mode: i32) -> String {
    match mode {
        1 => "Screen-space overlay preview using the asset preview surface.".to_string(),
        2 => "Screen-space camera preview using a synthetic Camera2D target.".to_string(),
        3 => "World-space preview using a synthetic 2D placement node.".to_string(),
        _ => "Preview using the matching authored UICanvas target when available.".to_string(),
    }
}
