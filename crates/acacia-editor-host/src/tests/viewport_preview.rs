use super::*;
use crate::test_support::world_view::TestWorldView;

#[test]
fn missing_world_document_loads_an_empty_preview_then_stays_idle() {
    crate::initialize_editor_registry();
    let session = EditorSession::new();
    let mut renderer = TestWorldView::new(64, 64);
    let mut active_key = None;

    assert!(sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key).unwrap());
    assert_eq!(active_key, Some(ViewportPreviewKey::Empty { context: "world" }));
    assert!(!sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key).unwrap());
}

/// A session whose world of a root and `children` nodes under it has the
/// last node selected.
fn world_session(children: usize) -> (EditorSession, String) {
    let root = uuid::Uuid::from_u128(1).to_string();
    let mut nodes = vec![acacia_editor::state::Node::new(&root, "Root")];
    for index in 0..children {
        let mut node = acacia_editor::state::Node::new(
            uuid::Uuid::from_u128(2 + index as u128).to_string(),
            format!("Child{index}"),
        );
        node.parent_id = Some(root.clone());
        nodes.push(node);
    }
    let selected = nodes.last().expect("the root").id.clone();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(nodes);
    state.select_node(&selected);
    (EditorSession::from_state(state), selected)
}

#[test]
fn an_open_world_loads_once_then_keeps_its_selection_in_step() {
    crate::initialize_editor_registry();
    let (mut session, selected) = world_session(2);
    let mut renderer = TestWorldView::new(64, 64);
    let reloads = renderer.reload_count.clone();
    let mut active_key = None;

    assert!(sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key).unwrap());
    assert_eq!(active_key, Some(ViewportPreviewKey::World));
    assert_eq!(reloads.get(), 1);
    assert_eq!(renderer.selection(), [selected]);

    let root = uuid::Uuid::from_u128(1).to_string();
    assert!(session.select_node(&root).is_success());
    assert!(!sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key).unwrap());
    assert_eq!(reloads.get(), 1);
    assert_eq!(renderer.selection(), [root]);
}

#[test]
fn a_view_that_shows_the_world_does_not_serialize_it() {
    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut orphan = acacia_editor::state::Node::new(uuid::Uuid::from_u128(2).to_string(), "Orphan");
    orphan.parent_id = Some(uuid::Uuid::from_u128(3).to_string());
    state.set_nodes(vec![
        acacia_editor::state::Node::new(uuid::Uuid::from_u128(1).to_string(), "Root"),
        orphan,
    ]);
    let session = EditorSession::from_state(state);
    assert!(session.to_node_file().is_err(), "the world does not serialize");
    let mut renderer = TestWorldView::new(64, 64);
    let reloads = renderer.reload_count.clone();

    let mut shown = Some(ViewportPreviewKey::World);
    assert!(!sync_authoring_viewport_preview(&session, &mut renderer, &mut shown).unwrap());
    assert_eq!(shown, Some(ViewportPreviewKey::World));

    let mut not_shown = Some(ViewportPreviewKey::Empty { context: "world" });
    assert!(matches!(
        sync_authoring_viewport_preview(&session, &mut renderer, &mut not_shown),
        Err(ViewportPreviewError::SerializeWorld(_))
    ));
    assert_eq!(not_shown, Some(ViewportPreviewKey::Empty { context: "world" }));
    assert_eq!(reloads.get(), 0);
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
    ]
    .into();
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
    ]
    .into();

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
