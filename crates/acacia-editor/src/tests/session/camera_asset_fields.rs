use super::*;
use crate::presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel};
use crate::state::{EditorState, NodeDimension};

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
fn target_row(session: &EditorSession) -> crate::presentation::inspector::InspectorRow {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.field_key == "TargetTexture")
        .unwrap()
}

/// Camera2D comes with the 2D rendering package and Camera3D with the 3D one.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
#[test]
fn camera_target_textures_use_the_asset_picker_and_undoable_asset_writes() {
    use crate::state::AssetEntry;

    for (camera, dimension) in [
        ("Camera2D", NodeDimension::D2),
        ("Camera3D", NodeDimension::D3),
    ] {
        let mut state = EditorState::default();
        let project = tempfile::tempdir().unwrap();
        state.set_project("Camera", project.path().to_str().unwrap(), "Loaded");
        state.set_world_document(
            "assets/main.acacia",
            &acacia_node::NodeHeader {
                id: uuid::Uuid::new_v4(),
                name: "Camera".into(),
                format_version: 1,
                settings: Default::default(),
            },
        );
        state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        let id = acacia_core::AssetId::from_stable_name("camera-target").to_string();
        state.set_assets(vec![
            AssetEntry::new(&id, "Camera Target", "Data", "assets/target.acaciadata")
                .with_data_type_name("RenderTextureAsset"),
        ]);
        let node_id = uuid::Uuid::new_v4().to_string();
        let mut node = Node::new_with_dimension(&node_id, "Camera", dimension);
        node.components.insert(
            camera.into(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                "TargetTexture".into(),
                acacia_binary::Value::Integer(0),
            )])),
        );
        state.set_nodes(vec![node]);
        state.select_node(&node_id);
        let mut session = EditorSession::from_state(state);
        let row = target_row(&session);
        assert_eq!(row.editor_kind, "asset", "{camera} Target Texture");
        assert_eq!(row.asset_type, "RenderTextureAsset");
        assert_eq!(row.value, "None");
        assert_eq!(row.raw_value, "");
        assert!(
            session
                .edit_inspector_field(&row.stamp, InspectorFieldEdit::Value(&id))
                .is_success()
        );
        let picked = target_row(&session);
        assert_eq!(picked.raw_value, id);
        assert!(picked.value.contains("Camera Target"));
        assert_eq!(
            session.snapshot().nodes[0].components[camera]["TargetTexture"].as_str(),
            Some(id.as_str())
        );
        assert!(
            session
                .edit_inspector_field(&picked.stamp, InspectorFieldEdit::Value(""))
                .is_success()
        );
        assert_eq!(target_row(&session).value, "None");
        session.undo();
        assert_eq!(target_row(&session).raw_value, id);
        session.undo();
        assert_eq!(target_row(&session).value, "None");

        let edits = super::play::LiveEdits::default();
        let backend = super::play::LifecycleBackend::recording(&edits);
        let received = std::sync::Arc::clone(&backend.applied_nodes);
        session.install_play_backend(backend).unwrap();
        session.enter_play_mode().unwrap();
        let row = target_row(&session);
        assert!(
            session
                .edit_inspector_field(&row.stamp, InspectorFieldEdit::Value(&id))
                .is_success()
        );
        assert_eq!(
            *edits.lock().unwrap(),
            [(
                "Camera".into(),
                crate::play::LiveNodeEdit::ComponentFields(camera.into())
            )]
        );
        let sent = received.lock().unwrap();
        let sent = sent.last().unwrap();
        assert_eq!(
            sent.components[camera]["TargetTexture"].as_str(),
            Some(id.as_str())
        );
        session.exit_play_mode().unwrap();
    }
}

#[test]
fn every_builtin_asset_field_displays_nil_as_none_with_asset_metadata() {
    let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    let mut checked = 0;
    for descriptor in &manifest.components {
        let assets = descriptor
            .fields
            .iter()
            .filter(|field| {
                field.visibility.editor_visible && matches!(field.ty, FieldType::AssetRef { .. })
            })
            .collect::<Vec<_>>();
        if assets.is_empty() {
            continue;
        }
        let dimension = match descriptor.dimension {
            ComponentDimension::Requires2D => NodeDimension::D2,
            ComponentDimension::Requires3D => NodeDimension::D3,
            ComponentDimension::Any => NodeDimension::General,
        };
        let mut node = Node::new_with_dimension("node", "Node", dimension);
        node.components.insert(
            descriptor.name.clone(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter(assets.iter().map(
                |field| {
                    (
                        field.name.clone(),
                        acacia_binary::Value::String(acacia_core::AssetId::NIL.to_string()),
                    )
                },
            ))),
        );
        let mut state = EditorState::default();
        state.set_component_manifest(manifest.clone());
        state.set_nodes(vec![node]);
        state.select_node("node");
        let snapshot = state.snapshot();
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        for field in assets {
            let row = panel
                .rows
                .iter()
                .find(|row| row.component == descriptor.name && row.field_key == field.name)
                .unwrap();
            assert_eq!(
                row.editor_kind, "asset",
                "{}.{}",
                descriptor.name, field.name
            );
            if field.name != "Renderer"
                || !matches!(descriptor.name.as_str(), "Camera2D" | "Camera3D")
            {
                assert_eq!(row.value, "None", "{}.{}", descriptor.name, field.name);
            }
            assert!(row.raw_value.is_empty());
            checked += 1;
        }
    }
    assert!(checked > 0);
}
