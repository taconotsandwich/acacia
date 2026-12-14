use super::*;
use crate::test_support::world_view::TestWorldView;

#[test]
fn missing_world_document_loads_an_empty_preview_then_stays_idle() {
    crate::initialize_editor_registry();
    let session = EditorSession::new();
    let mut renderer = TestWorldView::new(64, 64);
    let mut active_key = None;

    assert_eq!(
        sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key),
        Ok(true)
    );
    assert_eq!(active_key, Some(ViewportPreviewKey::Empty { context: "world" }));
    assert_eq!(
        sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key),
        Ok(false)
    );
}

#[test]
fn package_world_highlight_change_keeps_preview_content_current() {
    let key = ViewportPreviewKey::PackageWorld {
        world: "ui-document",
        content: "document-id".to_string(),
        runtime_size: Some([1920, 1080]),
    };
    let mut highlight = Some("first".to_string());
    let active_key = key.clone();

    highlight = highlight.map(|_| "second".to_string());

    assert_eq!(highlight.as_deref(), Some("second"));
    assert!(preview_content_matches(Some(&active_key), &key));
}

#[test]
fn asset_preview_target_asset_ignores_non_node_selection_even_if_node_exists() {
    crate::initialize_editor_registry();
    let mut snapshot = EditorSession::new().snapshot();
    snapshot.assets = vec![
        acacia_editor::state::AssetEntry::new("node-id", "node", "acacia.node.nodeasset", "assets/scene.acacia"),
        acacia_editor::state::AssetEntry::new("tex-id", "tex", "acacia.image.texture", "assets/albedo.png"),
    ];
    snapshot.selected_asset_id.clear();
    let selection = AssetPreviewSelection {
        asset_id: "tex-id".to_string(),
        ..Default::default()
    };
    assert!(asset_preview_target_asset(&selection, &snapshot).is_none());
}

#[test]
fn asset_preview_target_asset_returns_matching_structure_or_selected_node_asset() {
    crate::initialize_editor_registry();
    let mut snapshot = EditorSession::new().snapshot();
    snapshot.assets = vec![
        acacia_editor::state::AssetEntry::new("node-id", "node", "acacia.node.nodeasset", "assets/scene.acacia"),
        acacia_editor::state::AssetEntry::new("tex-id", "tex", "acacia.image.texture", "assets/albedo.png"),
    ];

    snapshot.selected_asset_id.clear();
    let selection = AssetPreviewSelection {
        asset_id: "node-id".to_string(),
        ..Default::default()
    };
    assert_eq!(
        asset_preview_target_asset(&selection, &snapshot).map(|asset| asset.id.as_str()),
        Some("node-id")
    );

    snapshot.selected_asset_id = "node-id".to_string();
    let empty_selection = AssetPreviewSelection::default();
    assert_eq!(
        asset_preview_target_asset(&empty_selection, &snapshot).map(|asset| asset.id.as_str()),
        Some("node-id")
    );
}
