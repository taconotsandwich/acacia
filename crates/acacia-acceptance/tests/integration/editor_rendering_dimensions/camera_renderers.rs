use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    },
    session::{EditorSession, InspectorFieldEdit},
    state::{AssetEntry, EditorState, Node, NodeDimension},
};

fn renderer_row(session: &EditorSession) -> InspectorRow {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.field_key == "Renderer")
        .unwrap()
}

#[test]
fn camera_renderer_defaults_are_displayed_without_writing_the_reference() {
    crate::initialize_editor_registry();
    for (camera, dimension, family) in [
        ("Camera2D", NodeDimension::D2, "2D"),
        ("Camera3D", NodeDimension::D3, "3D"),
    ] {
        let project = tempfile::tempdir().unwrap();
        let settings = project.path().join("settings/project");
        std::fs::create_dir_all(&settings).unwrap();
        let project_id = acacia_core::AssetId::from_stable_name("project-renderer").to_string();
        let camera_id = acacia_core::AssetId::from_stable_name("camera-renderer").to_string();
        let mut state = EditorState::default();
        state.set_project("Renderer", project.path().to_str().unwrap(), "Loaded");
        state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        state.set_assets(vec![
            AssetEntry::new(
                &project_id,
                "Project Renderer",
                "Data",
                "assets/project.acaciadata",
            )
            .with_data_type_name(format!("AcaciaRendererAsset{family}")),
            AssetEntry::new(
                &camera_id,
                "Camera Renderer",
                "Data",
                "assets/camera.acaciadata",
            )
            .with_data_type_name(format!("AcaciaRendererAsset{family}")),
        ]);
        let mut node = Node::new_with_dimension("camera", "Camera", dimension);
        node.components.insert(
            camera.into(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        state.set_nodes(vec![node]);
        state.select_node("camera");
        let mut session = EditorSession::from_state(state);
        let before = session.snapshot();
        let built_in = renderer_row(&session);
        assert_eq!(built_in.value, format!("Default (built-in {family})"));
        assert_eq!(built_in.raw_value, "");
        assert_eq!(built_in.editor_kind, "asset");
        assert_eq!(session.snapshot().undo_label, before.undo_label);
        assert_eq!(session.snapshot().nodes, before.nodes);

        std::fs::write(settings.join("render_pipeline.acaciadata"), format!(
            "type = \"AcaciaRenderPipelineAsset\"\ndefault_camera2d_renderer = \"{project_id}\"\ndefault_camera3d_renderer = \"{project_id}\"\n"
        )).unwrap();
        let default = renderer_row(&session);
        assert_eq!(default.value, "Default (project: Project Renderer)");
        assert_eq!(default.raw_value, "");
        assert!(
            session
                .edit_inspector_field(&default.stamp, InspectorFieldEdit::Value(&camera_id))
                .is_success()
        );
        let picked = renderer_row(&session);
        assert!(picked.value.contains("Camera Renderer"));
        assert_eq!(picked.raw_value, camera_id);
        assert!(
            session
                .edit_inspector_field(&picked.stamp, InspectorFieldEdit::Value(""))
                .is_success()
        );
        assert_eq!(
            renderer_row(&session).value,
            "Default (project: Project Renderer)"
        );
        session.undo();
        assert_eq!(renderer_row(&session).raw_value, camera_id);
        session.undo();
        assert_eq!(renderer_row(&session).raw_value, "");
        let stored = &session.snapshot().nodes[0].components[camera];
        assert!(stored.get("Renderer").is_none());
    }
}
