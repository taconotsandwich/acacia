use super::*;
use crate::viewport_preview_key::{ViewportPreviewKey, viewport_source_stamp};

pub(super) fn asset_preview_world(
    selection: &AssetPreviewSelection,
    snapshot: &EditorPanelSnapshot,
) -> Result<ViewportPreviewWorld, String> {
    let Some(asset) = asset_preview_target_asset(selection, snapshot) else {
        return Ok(empty_viewport_preview_world("asset"));
    };
    node_asset_preview_world(asset, snapshot, &selection.element_id)
}

fn node_asset_preview_world(
    asset: &AssetEntry,
    snapshot: &EditorPanelSnapshot,
    selected_node_id: &str,
) -> Result<ViewportPreviewWorld, String> {
    let source =
        node_asset_source_path(&asset.path).ok_or_else(|| format!("Asset {} is not a Node asset source.", asset.id))?;
    let (source_file, world) = acacia_editor::authoring_source::read_node_asset(&snapshot.project_path, asset)
        .map_err(|error| error.to_string())?;
    let selected_node_id = selected_node_id.to_string();
    Ok(ViewportPreviewWorld {
        key: ViewportPreviewKey::NodeAsset {
            asset_id: asset.id.clone(),
            source_path: source,
            selected_node_id: selected_node_id.clone(),
            source_stamp: viewport_source_stamp(&source_file)?,
        },
        world,
        selection: Vec::from_iter((!selected_node_id.is_empty()).then_some(selected_node_id)),
    })
}
