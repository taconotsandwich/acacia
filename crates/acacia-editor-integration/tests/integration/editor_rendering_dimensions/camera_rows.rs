use acacia_editor::state::{EditorState, Node};
use acacia_node::{NodeHeader, NodeSettings};
use uuid::Uuid;

fn attach_world_document(state: &mut EditorState) {
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: acacia_node::NODE_FILE_FORMAT,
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
        ("Camera2D", "acacia.render.renderer2d"),
        ("Camera3D", "acacia.render.renderer3d"),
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
        assert_eq!(renderer.asset_type.as_deref(), Some(asset_type), "{camera}.Renderer");
    }
}

/// Camera2D's optional PixelSnapMode and UpscaleFilter start unset ("Not set",
/// omitted key), keep explicit overrides including "None" / "Nearest", and can
/// return to "Not set" (removing the stored key again).
#[test]
fn camera2d_pixel_perfect_overrides_show_not_set_and_return_to_omitted() {
    use acacia_editor::presentation::asset_structure::AssetStructurePanel;
    use acacia_editor::presentation::inspector::InspectorPanel;
    use acacia_editor::session::{EditorSession, InspectorFieldEdit};

    let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(manifest);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new_with_dimension(
        &node_id,
        "MainCamera",
        acacia_node::NodeDimension::D2,
    )]);
    state.select_node(&node_id);
    state.attach_component_to_node(&node_id, "Camera2D").unwrap();

    let mut session = EditorSession::from_state(state);
    let row = |session: &EditorSession, field_key: &str| {
        let snapshot = session.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        panel
            .rows
            .into_iter()
            .find(|row| row.component == "Camera2D" && row.field_key == field_key)
            .unwrap_or_else(|| panic!("missing Camera2D.{field_key}"))
    };
    let stored = |session: &EditorSession| {
        session.snapshot().nodes[0].components["Camera2D"]
            .as_table()
            .unwrap()
            .clone()
    };

    for (field_key, variants, explicit) in [
        ("PixelSnapMode", vec!["Not set", "None", "Transform", "Vertex"], "None"),
        (
            "UpscaleFilter",
            vec!["Not set", "Nearest", "SharpBilinear", "Linear"],
            "SharpBilinear",
        ),
    ] {
        let initial = row(&session, field_key);
        assert_eq!(initial.value, "Not set");
        assert_eq!(initial.selected_index, 0);
        assert_eq!(initial.variants, variants);
        assert!(!stored(&session).contains_key(field_key));

        assert!(
            session
                .edit_inspector_field(&initial.stamp, InspectorFieldEdit::Value(explicit))
                .is_success()
        );
        let overridden = row(&session, field_key);
        assert_eq!(overridden.value, explicit);
        assert_eq!(
            stored(&session).get(field_key),
            Some(&acacia_binary::Value::String(explicit.to_string()))
        );

        assert!(
            session
                .edit_inspector_field(&overridden.stamp, InspectorFieldEdit::Value(""))
                .is_success()
        );
        let cleared = row(&session, field_key);
        assert_eq!(cleared.value, "Not set");
        assert_eq!(cleared.selected_index, 0);
        assert!(!stored(&session).contains_key(field_key));
    }
}
