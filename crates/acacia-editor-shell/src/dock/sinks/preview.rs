use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use acacia_editor::authoring_source::is_image_path;

use super::PanelSurfaces;

use super::asset_structure::selected_asset;
use super::hierarchy::hierarchy_row_name;
use acacia_editor::presentation::hierarchy::preorder_indices;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::authoring_source::is_ui_document_asset;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::authoring_source::{is_css_stylesheet_asset, read_css_asset_source};
use acacia_editor::authoring_source::{is_node_asset, read_node_asset_nodes};

pub(super) fn set_viewport_context(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_viewport_context_kind(SharedString::from("world"));
    let (label, detail, message, has_preview) = world_viewport_context(snapshot);
    bridge.set_viewport_context_label(SharedString::from(label.as_str()));
    bridge.set_viewport_context_detail(SharedString::from(detail.as_str()));
    bridge.set_viewport_context_message(SharedString::from(message.as_str()));
    bridge.set_viewport_context_has_preview(has_preview);
}

pub(super) fn set_asset_preview_context(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.asset_preview();
    let (label, detail, message, has_preview) = asset_preview_context(surfaces, snapshot);
    panel.set_asset_preview_label(SharedString::from(label.as_str()));
    panel.set_asset_preview_detail(SharedString::from(detail.as_str()));
    panel.set_asset_preview_message(SharedString::from(message.as_str()));
    panel.set_asset_preview_has_preview(has_preview);
    #[cfg(feature = "editor-package-acacia-ui")]
    let ui_document = selected_asset(snapshot).is_some_and(is_ui_document_asset);
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let ui_document = false;
    panel.set_asset_preview_ui_document(ui_document);

    // Plain-text source preview (CSS today): fed straight from the asset file
    // into the read-only monospace text view, never through the GPU frame.
    let source_text = css_source_preview_cfg(snapshot);
    panel.set_asset_preview_source(source_text.is_some());
    panel.set_asset_preview_source_text(SharedString::from(
        source_text.unwrap_or_default().as_str(),
    ));
}

/// Feature-gated wrapper so the non-`acacia-ui` build still compiles the setter
/// with no CSS preview text.
#[cfg(feature = "editor-package-acacia-ui")]
fn css_source_preview_cfg(snapshot: &EditorPanelSnapshot) -> Option<String> {
    selected_asset(snapshot).and_then(|asset| css_source_preview(snapshot, asset))
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn css_source_preview_cfg(_snapshot: &EditorPanelSnapshot) -> Option<String> {
    None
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
    surfaces: &PanelSurfaces,
    snapshot: &EditorPanelSnapshot,
) -> (String, String, String, bool) {
    let panel = surfaces.asset_preview();
    let structure = surfaces.asset_structure();
    let Some(asset) = selected_asset(snapshot) else {
        return (
            "Asset Preview".to_string(),
            "Select a structured asset to preview.".to_string(),
            String::new(),
            false,
        );
    };

    let selected_id = structure.get_asset_structure_selected_id().to_string();
    let selected_name =
        hierarchy_row_name(&structure.get_asset_structure_rows(), selected_id.as_str());
    let status = structure.get_asset_structure_status().to_string();
    let structure_kind = structure.get_asset_structure_kind().to_string();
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
        ui_preview_mode_message(panel.get_asset_preview_ui_mode())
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
    let has_preview = asset_has_preview(asset);
    (
        format!("{kind}: {}", asset.name),
        detail,
        ui_preview_message,
        has_preview,
    )
}

/// Which assets the Asset Preview panel can render. Depends only on the asset,
/// not on bridge/view state, so it is exercised directly by the sink tests.
pub(super) fn asset_has_preview(asset: &AssetEntry) -> bool {
    is_image_path(&asset.path)
        || is_node_asset(asset)
        || is_ui_document_preview_asset_cfg(asset)
        || is_css_stylesheet_preview_asset_cfg(asset)
}

fn node_asset_preview_component_summary(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
    selected_node_id: &str,
) -> String {
    if !is_node_asset(asset) {
        return String::new();
    }
    let Ok(nodes) = read_node_asset_nodes(&snapshot.project_path, asset) else {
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
fn is_css_stylesheet_preview_asset_cfg(asset: &AssetEntry) -> bool {
    is_css_stylesheet_asset(asset)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_css_stylesheet_preview_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

/// Cap the source-text preview so the panel never blocks on a pathologically
/// large stylesheet. No shared project-file read guard exists to reuse, so this
/// local cap keeps the read-only text view bounded; the runtime still parses the
/// full file — only the editor preview is trimmed.
#[cfg(feature = "editor-package-acacia-ui")]
const SOURCE_PREVIEW_BYTE_CAP: usize = 512 * 1024;

/// The plain-text source for a `.css` asset, capped at [`SOURCE_PREVIEW_BYTE_CAP`]
/// with a truncation notice. `None` for any non-CSS asset (images, node assets,
/// UI documents, and kindless assets are left to their existing previews). A read
/// failure is surfaced as the message text so the panel explains itself rather
/// than showing an empty box.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn css_source_preview(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Option<String> {
    if !is_css_stylesheet_asset(asset) {
        return None;
    }
    let text = match read_css_asset_source(&snapshot.project_path, asset) {
        Ok((_source_file, css)) => truncate_source_preview(css),
        Err(message) => message,
    };
    Some(text)
}

#[cfg(feature = "editor-package-acacia-ui")]
fn truncate_source_preview(mut source: String) -> String {
    if source.len() <= SOURCE_PREVIEW_BYTE_CAP {
        return source;
    }
    let mut cut = SOURCE_PREVIEW_BYTE_CAP;
    while cut > 0 && !source.is_char_boundary(cut) {
        cut -= 1;
    }
    source.truncate(cut);
    source.push_str("\n\n… preview truncated at 512 KiB …\n");
    source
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
