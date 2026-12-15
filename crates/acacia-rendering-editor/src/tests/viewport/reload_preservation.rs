use super::*;
use acacia_asset::ImportTarget;
use acacia_editor_host::viewport_startup::configure_viewport_project_assets;
use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewExtension};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D};
use uuid::Uuid;

struct TargetNodePicker {
    target: Uuid,
}

impl WorldViewExtension for TargetNodePicker {
    fn pick_ray(&self, context: &WorldViewContext<'_>, _origin: Vec3, _direction: Vec3) -> Option<(f32, Entity)> {
        context.world.lookup_by_id(self.target).map(|entity| (1.0, entity))
    }
}

fn plain_node(id: u128, name: &str, parent: Option<u128>) -> NodeData {
    NodeData {
        id: Uuid::from_u128(id),
        name: name.into(),
        order: 0,
        parent: parent.map(Uuid::from_u128),
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D::default()),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn world_with_nodes(id: u128, nodes: Vec<NodeData>) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(id),
            name: "test".into(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    }
}

#[test]
fn failed_reload_keeps_world_entities_and_picking_unchanged() {
    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer, None, 0);
    let target_id = Uuid::from_u128(0x2002);
    renderer
        .extensions
        .push(Box::new(TargetNodePicker { target: target_id }));

    let initial = world_with_nodes(
        0x2000,
        vec![
            plain_node(0x2001, "Root", None),
            plain_node(0x2002, "Target", Some(0x2001)),
        ],
    );
    renderer.reload_world(&initial).unwrap();
    let expected_count = renderer.world_entity_count();
    assert_eq!(expected_count, 2);
    assert_eq!(
        renderer.pick_node_at(32.0, 32.0).as_deref(),
        Some(target_id.to_string().as_str())
    );

    // 1. Unset project root when the replacement world contains a node instance.
    let mut instanced_node = plain_node(0x3002, "Instanced", Some(0x3001));
    instanced_node.instance = Some("assets/models/cube.fbx#node.acacia".into());
    let instanced = world_with_nodes(0x3000, vec![plain_node(0x3001, "Root", None), instanced_node]);
    let error = renderer.reload_world(&instanced).unwrap_err();
    assert!(matches!(error, ViewportError::MissingProjectRoot), "{error}");
    assert_eq!(renderer.world_entity_count(), expected_count);
    assert_eq!(
        renderer.pick_node_at(32.0, 32.0).as_deref(),
        Some(target_id.to_string().as_str())
    );

    // 2. Failed instance expansion when the project root is set but the target
    //    fragment does not exist in the import store.
    let project = tempfile::tempdir().unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&ImportTarget::editor());
    write.commit().unwrap();
    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .set_project_import_store(project.path().to_path_buf(), ImportTarget::editor())
        .unwrap();
    let error = renderer.reload_world(&instanced).unwrap_err();
    assert!(
        matches!(
            &error,
            ViewportError::Canonicalize(source)
                if matches!(
                    source.as_ref(),
                    acacia_editor_host::world_view::WorldViewError::NodeInstanceExpansion(_)
                )
        ),
        "{error}"
    );
    assert_eq!(renderer.world_entity_count(), expected_count);
    assert_eq!(
        renderer.pick_node_at(32.0, 32.0).as_deref(),
        Some(target_id.to_string().as_str())
    );

    // 3. Structurally invalid replacement worlds (empty, cyclic, non-finite).
    let empty = world_with_nodes(0x4000, Vec::new());
    assert!(renderer.reload_world(&empty).is_err());
    assert_eq!(renderer.world_entity_count(), expected_count);
    assert_eq!(
        renderer.pick_node_at(32.0, 32.0).as_deref(),
        Some(target_id.to_string().as_str())
    );

    let cyclic = world_with_nodes(
        0x4100,
        vec![
            plain_node(0x4101, "A", Some(0x4102)),
            plain_node(0x4102, "B", Some(0x4101)),
        ],
    );
    assert!(renderer.reload_world(&cyclic).is_err());
    assert_eq!(renderer.world_entity_count(), expected_count);
    assert_eq!(
        renderer.pick_node_at(32.0, 32.0).as_deref(),
        Some(target_id.to_string().as_str())
    );

    let mut bad_transform = plain_node(0x4201, "BadTransform", None);
    bad_transform.transform_3d = Some(TransformData3D {
        position: [f32::NAN, 0.0, 0.0],
        ..TransformData3D::default()
    });
    let invalid_transform = world_with_nodes(0x4200, vec![bad_transform]);
    assert!(renderer.reload_world(&invalid_transform).is_err());
    assert_eq!(renderer.world_entity_count(), expected_count);
    assert_eq!(
        renderer.pick_node_at(32.0, 32.0).as_deref(),
        Some(target_id.to_string().as_str())
    );

    // 4. Unreadable import store on reload keeps the loaded world and pick map.
    let replacement = world_with_nodes(0x5000, vec![plain_node(0x5001, "Replacement", None)]);
    let head_path = project.path().join("caches/imports/assets.registry");
    let saved_head = std::fs::read(&head_path).unwrap();
    std::fs::write(&head_path, b"not-a-valid-generation-sha256").unwrap();
    let error = renderer.reload_world(&replacement).unwrap_err();
    assert!(matches!(error, ViewportError::OpenImportStore(_)), "{error}");
    assert_eq!(renderer.world_entity_count(), expected_count);
    assert_eq!(
        renderer.pick_node_at(32.0, 32.0).as_deref(),
        Some(target_id.to_string().as_str())
    );

    // Restoring the import store lets a subsequent valid reload replace the world.
    std::fs::write(&head_path, saved_head).unwrap();
    renderer.reload_world(&replacement).unwrap();
    assert_eq!(renderer.world_entity_count(), 1);
    assert_eq!(renderer.pick_node_at(32.0, 32.0), None);
}

#[test]
fn configure_viewport_project_assets_sets_project_root_even_when_import_store_is_unreadable() {
    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("caches/imports")).unwrap();
    std::fs::write(project.path().join("caches/imports/assets.registry"), b"corrupt-head").unwrap();

    let error = configure_viewport_project_assets(&mut renderer, project.path())
        .expect_err("corrupt import store must still return a mount error");
    assert!(
        matches!(
            error,
            acacia_editor_host::viewport_startup::ViewportStartupError::MountProjectImports(_)
        ),
        "{error}"
    );

    // The project root was still set, so reloading an instanced world fails on
    // the corrupt store rather than reporting a missing project root.
    let mut instanced_node = plain_node(0x6002, "Instanced", Some(0x6001));
    instanced_node.instance = Some("assets/models/cube.fbx#node.acacia".into());
    let instanced = world_with_nodes(0x6000, vec![plain_node(0x6001, "Root", None), instanced_node]);
    let reload_error = renderer.reload_world(&instanced).unwrap_err();
    assert!(
        !matches!(reload_error, ViewportError::MissingProjectRoot),
        "project root must be set even when import store mount failed: {reload_error}"
    );
}
