use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::InspectorPanel;
use crate::presentation::preview::AssetPreviewSelection;
use crate::session::EditorSession;
use crate::state::{AssetEntry, EditorState, Node};

#[test]
fn locked_inspector_retains_world_target_when_asset_selection_changes() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("camera", "Camera")]);
    state.set_assets(vec![AssetEntry::new(
        "image",
        "Image",
        "acacia.image.texture",
        "assets/image.png",
    )]);
    state.select_node("camera");
    state.set_inspector_locked(true);
    state.select_asset("image");
    let snapshot = state.snapshot();
    let panel =
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    assert_eq!(panel.target.id, "camera");
    assert_eq!(panel.target.name, "Camera");
    assert_eq!(panel.target.target_type, "node");
    assert!(panel.target.can_rename);
    assert!(panel.target.has_enabled_toggle);
}

#[test]
fn project_settings_and_empty_selection_produce_complete_headers() {
    let mut state = EditorState::default();
    state.select_project_settings();
    let snapshot = state.snapshot();
    let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::default());
    assert_eq!(panel.target.name, "Project Settings");
    assert_eq!(panel.target.target_type, "project-settings");
    assert!(!panel.target.can_rename);
    assert!(!panel.target.has_enabled_toggle);
    let snapshot = EditorState::default().snapshot();
    let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::default());
    assert_eq!(panel.target.target_type, "none");
    assert!(!panel.target.has_selection);
    assert!(!panel.target.enabled);
    assert!(panel.target.id.is_empty());
}

#[test]
fn asset_selection_changes_clear_structure_identity_without_undoing_view_preferences() {
    let mut state = EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("a", "A", "text", "a.txt"),
        AssetEntry::new("b", "B", "text", "b.txt"),
    ]);
    let mut session = EditorSession::from_state(state);
    session.select_asset("a");
    session.presentation_mut().select_structure("a", "child");
    session.presentation_mut().asset_structure.filter = "search".into();
    session.presentation_mut().asset_structure.toggle("parent");
    session.select_asset("b");
    assert!(
        session
            .presentation()
            .structure_selection
            .element_id
            .is_empty()
    );
    assert_eq!(session.presentation().structure_selection.asset_id, "b");
    session.undo();
    let snapshot = session.snapshot();
    assert_eq!(snapshot.selected_asset_id, "a");
    assert!(
        snapshot
            .presentation
            .structure_selection
            .element_id
            .is_empty()
    );
    assert_eq!(snapshot.presentation.asset_structure.filter, "search");
    assert!(
        snapshot
            .presentation
            .asset_structure
            .collapsed
            .contains("parent")
    );
}

#[test]
fn preview_selection_cannot_reuse_another_assets_element() {
    let mut snapshot = EditorState::default().snapshot();
    snapshot.selected_asset_id = "current".into();
    snapshot.presentation.select_structure("old", "child");
    let selection = AssetPreviewSelection::from_snapshot(&snapshot);
    assert!(selection.asset_id.is_empty());
    assert!(selection.element_id.is_empty());
}

#[test]
fn locked_node_asset_ignores_another_assets_structure_selection() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("assets/a.acacia"),
        r#"[node_file]
id = "11111111-1111-4111-8111-111111111111"
name = "A"
format_version = 1
[[node]]
id = "22222222-2222-4222-8222-222222222222"
name = "Root"
dimension = "general"
[[node]]
id = "33333333-3333-4333-8333-333333333333"
name = "Child"
parent = "22222222-2222-4222-8222-222222222222"
dimension = "general"
"#,
    )
    .unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Loaded");
    state.set_assets(vec![AssetEntry::new(
        "a",
        "A",
        "acacia.node.nodeasset",
        "assets/a.acacia",
    )]);
    state.select_asset("a");
    state.set_inspector_locked(true);
    let snapshot = state.snapshot();
    let other_structure = AssetStructurePanel {
        asset_id: "another-asset".into(),
        selected_id: "33333333-3333-4333-8333-333333333333".into(),
        ..AssetStructurePanel::default()
    };
    let panel = InspectorPanel::from_snapshot(&snapshot, &other_structure);
    assert_eq!(panel.target.name, "Root");
    assert_eq!(panel.target.id, "22222222-2222-4222-8222-222222222222");
    let local_node = panel
        .rows
        .iter()
        .find(|row| row.name == "Local Node")
        .unwrap();
    assert_eq!(local_node.value, "Root");
}
