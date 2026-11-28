use acacia_editor::state::{EditorState, Node};
use acacia_node::{NodeHeader, NodeSettings};
use uuid::Uuid;

fn attach_world_document(state: &mut EditorState) {
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/main.acacia", &header);
}

/// A camera's Renderer row is an asset reference typed by the camera's family,
/// so the picker lists only the renderer assets that camera can draw with.
#[test]
fn camera_renderer_rows_pick_their_family_renderer() {
    let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    for (camera, asset_type) in [
        ("Camera2D", "AcaciaRendererAsset2D"),
        ("Camera3D", "AcaciaRendererAsset3D"),
    ] {
        let mut state = EditorState::default();
        attach_world_document(&mut state);
        state.set_component_manifest(manifest.clone());
        let node_id = Uuid::new_v4().to_string();
        let mut node = Node::new(&node_id, camera);
        node.components.insert(
            camera.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        state.set_nodes(vec![node]);
        state.select_node(&node_id);

        let fields = state.snapshot().inspector_fields;
        let renderer = fields
            .iter()
            .find(|field| field.component == camera && field.field_key == "Renderer")
            .unwrap_or_else(|| panic!("{camera} has no Renderer row"));
        assert_eq!(renderer.editor_kind, "asset", "{camera}.Renderer");
        assert_eq!(
            renderer.asset_type.as_deref(),
            Some(asset_type),
            "{camera}.Renderer"
        );
    }
}
