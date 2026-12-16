use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey};

use super::*;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::state::EditorState;

fn camera_renderer_snapshot(
    descriptor_key: &str,
    component_name: &str,
    asset_id: &str,
    asset_name: &str,
    data_type_name: &str,
) -> crate::state::EditorPanelSnapshot {
    let state = EditorState::default();
    let mut snapshot = state.snapshot();
    snapshot.inspector_target_type = "node".to_string();
    snapshot.inspector_target_id = "node-1".to_string();
    snapshot
        .component_descriptors
        .push(acacia_api_desc::component_descriptor!(
            DescriptorKey::new(descriptor_key).unwrap(),
            component_name,
            component_name,
            ComponentCategory::Rendering,
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        ));
    let mut asset = AssetEntry::new(asset_id, asset_name, "data", "assets/renderer.acaciadata");
    asset.data_type_name = Some(data_type_name.to_string());
    snapshot.assets.push(asset);
    snapshot
        .camera_renderer_defaults
        .insert(component_name.to_string(), asset_id.to_string());

    let mut field = InspectorField::new(component_name, "Renderer", "");
    field.editable = true;
    field.field_key = "Renderer".to_string();
    field.component = component_name.to_string();
    field.editor_kind = "asset".to_string();
    snapshot.inspector_sections.push(InspectorSection {
        title: component_name.to_string(),
        component: component_name.to_string(),
        fold_key: component_name.to_string(),
        kind: SectionKind::Component,
        fields: vec![field],
        is_modified: false,
        is_removable: true,
        enabled: true,
        enableable: true,
        collapsed: false,
        collapsed_foldouts: Vec::new(),
        icon: None,
        help_url: None,
    });
    snapshot
}

#[test]
fn camera_renderer_row_matches_renderer_2d_and_3d_asset_names() {
    let snapshot_2d = camera_renderer_snapshot(
        "acacia.render2d.Camera2D",
        "Camera2D",
        "11111111-1111-4111-8111-111111111111",
        "Main2D",
        "Acacia.Engine.AcaciaRenderer2DAsset",
    );
    let panel_2d = InspectorPanel::from_snapshot(&snapshot_2d, &AssetStructurePanel::default());
    let row_2d = panel_2d
        .rows
        .iter()
        .find(|row| row.field_key == "Renderer")
        .expect("Camera2D Renderer row");
    assert_eq!(row_2d.value.as_str(), "Default (project: Main2D)");

    let snapshot_3d = camera_renderer_snapshot(
        "acacia.render3d.Camera3D",
        "Camera3D",
        "22222222-2222-4222-8222-222222222222",
        "Main3D",
        "AcaciaRenderer3DAsset",
    );
    let panel_3d = InspectorPanel::from_snapshot(&snapshot_3d, &AssetStructurePanel::default());
    let row_3d = panel_3d
        .rows
        .iter()
        .find(|row| row.field_key == "Renderer")
        .expect("Camera3D Renderer row");
    assert_eq!(row_3d.value.as_str(), "Default (project: Main3D)");
}

#[test]
fn camera_renderer_row_rejects_misspelled_renderer_asset_type_names() {
    let snapshot_2d = camera_renderer_snapshot(
        "acacia.render2d.Camera2D",
        "Camera2D",
        "11111111-1111-4111-8111-111111111111",
        "Wrong2D",
        "AcaciaRendererAsset2D",
    );
    let panel_2d = InspectorPanel::from_snapshot(&snapshot_2d, &AssetStructurePanel::default());
    let row_2d = panel_2d
        .rows
        .iter()
        .find(|row| row.field_key == "Renderer")
        .expect("Camera2D Renderer row");
    assert_eq!(row_2d.value.as_str(), "Default (built-in 2D)");

    let snapshot_3d = camera_renderer_snapshot(
        "acacia.render3d.Camera3D",
        "Camera3D",
        "22222222-2222-4222-8222-222222222222",
        "Wrong3D",
        "AcaciaRendererAsset3D",
    );
    let panel_3d = InspectorPanel::from_snapshot(&snapshot_3d, &AssetStructurePanel::default());
    let row_3d = panel_3d
        .rows
        .iter()
        .find(|row| row.field_key == "Renderer")
        .expect("Camera3D Renderer row");
    assert_eq!(row_3d.value.as_str(), "Default (built-in 3D)");
}
