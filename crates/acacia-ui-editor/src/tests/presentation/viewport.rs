use acacia_core::AssetId;
use acacia_editor::{presentation::preview::UiDocumentPreviewMode, state::AssetEntry};

use super::ui_document_preview_world;
use crate::presentation::preview::UiDocumentCanvasPreviewSettings;

#[test]
fn preview_world_sets_world_placement_only_for_world2d_mode() {
    let asset = AssetEntry::new(
        AssetId::new().to_string(),
        "hud.html",
        "UIDocument",
        "assets/ui/hud.html",
    );
    let overlay = ui_document_preview_world(
        &asset,
        UiDocumentPreviewMode::Overlay,
        UiDocumentCanvasPreviewSettings::default(),
    )
    .unwrap();
    let overlay_canvas = overlay
        .nodes
        .iter()
        .find_map(|node| node.components.get("UICanvas").and_then(acacia_binary::Value::as_table))
        .unwrap();
    assert_eq!(
        overlay_canvas.get("WorldPlacement"),
        Some(&acacia_binary::Value::String(String::new()))
    );

    let world2d = ui_document_preview_world(
        &asset,
        UiDocumentPreviewMode::World2D,
        UiDocumentCanvasPreviewSettings::default(),
    )
    .unwrap();
    let world2d_canvas = world2d
        .nodes
        .iter()
        .find_map(|node| node.components.get("UICanvas").and_then(acacia_binary::Value::as_table))
        .unwrap();
    let placement = world2d_canvas
        .get("WorldPlacement")
        .and_then(acacia_binary::Value::as_str)
        .unwrap();
    assert!(!placement.is_empty());
}
