use super::*;

#[test]
fn node_asset_drops_instantiate_its_own_path() {
    let assets = vec![AssetEntry::new(
        "node-1",
        "hero",
        "acacia.node.nodeasset",
        "world/hero.acacia",
    )];
    assert_eq!(
        classify_world_asset_drop(&assets, "node-1"),
        WorldAssetDrop::InstantiateNode("world/hero.acacia".to_string()),
    );
}

#[test]
fn model_with_node_sibling_instantiates_the_fragment_path() {
    // Post-A3 both FBX and glTF emit a `#node.acacia` sibling by default, so
    // this is the common drag-to-instantiate path: the model drop resolves to
    // its node file (read from the import cache by the resolver).
    let assets = vec![
        AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx"),
        AssetEntry::new(
            "node-1",
            "hero",
            "acacia.node.nodeasset",
            "assets/hero.fbx#node.acacia",
        ),
    ];
    assert_eq!(
        classify_world_asset_drop(&assets, "model-1"),
        WorldAssetDrop::InstantiateNode("assets/hero.fbx#node.acacia".to_string()),
    );
}

#[test]
fn model_without_node_sibling_falls_back_to_a_mesh_node() {
    let assets = vec![AssetEntry::new(
        "model-1",
        "hero",
        "acacia.asset.model",
        "assets/hero.fbx",
    )];
    assert_eq!(
        classify_world_asset_drop(&assets, "model-1"),
        WorldAssetDrop::MeshNode {
            asset_id: "model-1".to_string(),
            base_name: "hero".to_string(),
        },
    );
}

#[test]
fn mesh_and_model_kinds_dispatch_identically() {
    // Locked decision 6: the unified classifier says "acacia.asset.model", but a stale
    // build-layer entry may say "acacia.mesh.mesh"; both must dispatch the same way.
    let with_sibling = |kind: &str| {
        vec![
            AssetEntry::new("m", "hero", kind, "assets/hero.fbx"),
            AssetEntry::new(
                "n",
                "hero",
                "acacia.node.nodeasset",
                "assets/hero.fbx#node.acacia",
            ),
        ]
    };
    assert_eq!(
        classify_world_asset_drop(&with_sibling("acacia.asset.model"), "m"),
        classify_world_asset_drop(&with_sibling("acacia.mesh.mesh"), "m"),
    );

    let bare = |kind: &str| vec![AssetEntry::new("m", "hero", kind, "assets/hero.fbx")];
    assert_eq!(
        classify_world_asset_drop(&bare("acacia.asset.model"), "m"),
        classify_world_asset_drop(&bare("acacia.mesh.mesh"), "m"),
    );
}

#[test]
fn unknown_kind_is_unsupported() {
    let assets = vec![AssetEntry::new(
        "tex-1",
        "albedo",
        "acacia.image.texture",
        "assets/albedo.png",
    )];
    assert_eq!(
        classify_world_asset_drop(&assets, "tex-1"),
        WorldAssetDrop::Unsupported,
    );
}

#[test]
fn missing_asset_is_unsupported() {
    let assets: Vec<AssetEntry> = Vec::new();
    assert_eq!(
        classify_world_asset_drop(&assets, "ghost"),
        WorldAssetDrop::Unsupported,
    );
}

#[test]
fn rejected_drop_keeps_document_and_selection() {
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![crate::state::Node::new("root", "Root")]);
    state.set_assets(vec![AssetEntry::new(
        "script",
        "Behavior",
        "acacia.asset.script",
        "scripts/Behavior.cs",
    )]);
    state.select_node("root");
    let mut session = EditorSession::from_state(state);
    let before = session.snapshot();
    for asset in ["missing", "script"] {
        let result = session.drop_asset_into_world(
            asset,
            WorldAssetTarget::Hierarchy {
                parent: Some("root"),
            },
        );
        assert!(!result.is_success());
        assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
        assert_eq!(session.snapshot().nodes, before.nodes);
        assert_eq!(session.snapshot().selected_node_id, before.selected_node_id);
    }
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Build Scripts"))
    );
}
