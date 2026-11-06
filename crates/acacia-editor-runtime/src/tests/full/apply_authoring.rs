use super::*;
use acacia_editor_play::LiveNodeEdit;

#[test]
fn apply_node_updates_live_transform_and_active_state() {
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();

    let mut edit = world.nodes[0].clone();
    let transform = edit.transform_3d.as_mut().unwrap();
    transform.position = [1.0, 2.0, 3.0];
    edit.components.insert(
        "acacia.core.Disabled".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    backend.apply_node(&edit, &LiveNodeEdit::Transform).unwrap();
    backend.apply_node(&edit, &LiveNodeEdit::Active).unwrap();

    {
        let session = backend.session.as_ref().unwrap();
        let entity = session.app.world.lookup_by_id(node_id).unwrap();
        let live_transform = session
            .app
            .world
            .get_component::<LocalTransform3D>(entity)
            .unwrap();
        assert_eq!(live_transform.position.to_array(), [1.0, 2.0, 3.0]);
        assert!(!session.app.world.is_active_in_hierarchy(entity));
    }

    edit.components.remove("acacia.core.Disabled");
    backend.apply_node(&edit, &LiveNodeEdit::Active).unwrap();

    let session = backend.session.as_ref().unwrap();
    let entity = session.app.world.lookup_by_id(node_id).unwrap();
    assert!(session.app.world.is_active_in_hierarchy(entity));
}

/// Play owns the pose of a body it moves. Editing an unrelated component
/// during play must leave that pose alone and still reach the game.
#[test]
fn apply_node_keeps_the_runtime_pose_when_another_component_is_edited() {
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    backend.step(30).unwrap();
    let fallen = body_y(&backend.snapshot().unwrap());
    assert!(fallen < 4.0, "the body falls during play, y = {fallen}");

    let edit = live_collider_edit(&backend, &world.nodes[0], |collider| {
        assert!(
            collider
                .insert("radius".to_string(), acacia_binary::Value::Float(0.75))
                .is_some()
        );
    });
    backend
        .apply_node(
            &edit,
            &LiveNodeEdit::ComponentFields("Collider3D".to_string()),
        )
        .unwrap();

    assert_eq!(body_y(&backend.snapshot().unwrap()), fallen);
    let session = backend.session.as_ref().unwrap();
    let entity = session.app.world.lookup_by_id(node_id).unwrap();
    assert_eq!(
        session
            .app
            .world
            .get_component::<Collider3D>(entity)
            .as_deref(),
        Some(&Collider3D::sphere(0.75))
    );
}

/// A section toggle during play reaches the game as that component's enable
/// bit alone: its fields and the body's pose keep the state play gave them.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit live apply writes"
)]
fn apply_node_sets_only_the_enable_bit_of_the_named_component() {
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    backend.step(30).unwrap();
    let fallen = body_y(&backend.snapshot().unwrap());
    let live_collider = |backend: &RuntimePlayBackend| {
        let world = &backend.session.as_ref().unwrap().app.world;
        let entity = world.lookup_by_id(node_id).unwrap();
        (
            world
                .get_component::<Collider3D>(entity)
                .as_deref()
                .cloned(),
            world.is_component_enabled::<Collider3D>(entity),
        )
    };
    let (collider, enabled) = live_collider(&backend);
    assert!(enabled);

    let edit = live_collider_edit(&backend, &world.nodes[0], |collider| {
        collider.insert("radius".to_string(), acacia_binary::Value::Float(0.75));
        acacia_node::set_component_table_enabled(collider, false);
    });
    backend
        .apply_node(
            &edit,
            &LiveNodeEdit::ComponentEnabled("Collider3D".to_string()),
        )
        .unwrap();

    assert_eq!(live_collider(&backend), (collider, false));
    assert_eq!(body_y(&backend.snapshot().unwrap()), fallen);
}

/// A component the editor removes during play leaves the live node, named by
/// the key the editor stores it under or the one the game does.
#[test]
fn apply_node_removes_the_named_component_from_the_live_node() {
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let entered = || {
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, project.path()).unwrap();
        backend
    };
    let stored = {
        let backend = entered();
        let world = &backend.session.as_ref().unwrap().app.world;
        let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
        let collider = registry.get_by_name("Collider3D").unwrap();
        acacia_node::file::component_storage_key(collider.component_descriptor.id)
    };
    for key in ["Collider3D".to_string(), stored] {
        let mut backend = entered();
        let mut edit = live_collider_edit(&backend, &world.nodes[0], |_| {});
        edit.components.remove("Collider3D");

        backend
            .apply_node(&edit, &LiveNodeEdit::ComponentRemoved(key.clone()))
            .unwrap();

        let world = &backend.session.as_ref().unwrap().app.world;
        let entity = world.lookup_by_id(node_id).unwrap();
        assert!(
            world.get_component::<Collider3D>(entity).is_none(),
            "removed by {key}"
        );
    }
}

/// A node the editor renames during play takes the name in the game.
#[test]
fn apply_node_renames_the_live_node() {
    let project = physics_project();
    let world = falling_body_world(4.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    let mut edit = world.nodes[0].clone();
    edit.name = "Renamed".into();

    backend.apply_node(&edit, &LiveNodeEdit::Name).unwrap();

    assert_eq!(&*backend.snapshot().unwrap().nodes[0].name, "Renamed");
}

/// `node` with its Collider3D replaced by the live collider after `change`,
/// stored under the component name so a live edit can name it.
fn live_collider_edit(
    backend: &RuntimePlayBackend,
    node: &acacia_node::NodeData,
    change: impl FnOnce(&mut acacia_binary::Table),
) -> acacia_node::NodeData {
    let world = &backend.session.as_ref().unwrap().app.world;
    let entity = world.lookup_by_id(node.id).unwrap();
    let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("Collider3D").unwrap();
    let mut collider = (descriptor.serialize_fn.clone().unwrap())(world, entity)
        .unwrap()
        .unwrap();
    change(collider.as_table_mut().unwrap());
    let mut edit = node.clone();
    let stored = acacia_node::file::component_storage_key(descriptor.component_descriptor.id);
    assert!(edit.components.remove(&stored).is_some());
    edit.components.insert("Collider3D".to_string(), collider);
    edit
}

#[test]
fn apply_node_rejects_short_disabled_component_key() {
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();

    let mut edit = world.nodes[0].clone();
    edit.components.insert(
        "Disabled".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );

    let err = backend
        .apply_node(&edit, &LiveNodeEdit::Active)
        .expect_err("short Disabled component key must be rejected");
    assert!(matches!(err, PlayError::Backend(message) if message.contains("acacia.core.Disabled")));

    let session = backend.session.as_ref().unwrap();
    let entity = session.app.world.lookup_by_id(node_id).unwrap();
    assert!(session.app.world.is_active_in_hierarchy(entity));
}

#[test]
fn authoring_world_drops_unknown_components_with_warnings() {
    use acacia_node::{NodeData, NodeDimension, NodeHeader, NodeSettings, TransformData3D};

    let mut components = acacia_binary::Table::new();
    components.insert(
        "MadeUpComponent".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "AuthoringWorld".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Lonely".into(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };

    let mut backend = RuntimePlayBackend::new();
    let result = backend.enter(&world, Path::new(".")).unwrap();

    assert!(
        result
            .logs
            .iter()
            .any(|log| log.message.contains("MadeUpComponent"))
    );

    // Despite the dropped component, the node still loads and reads back.
    let snapshot = backend.snapshot().unwrap();
    assert_eq!(snapshot.nodes.len(), 1);
}

#[test]
fn enter_errors_after_app_construction_shutdown_once() {
    let world = falling_body_world(4.0);
    let malformed_project = tempfile::tempdir().unwrap();
    std::fs::write(malformed_project.path().join("acacia.toml"), "not = [valid").unwrap();

    OwnedApp::reset_shutdown_count_for_tests();
    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&world, malformed_project.path())
        .expect_err("invalid project config should fail after App construction");
    assert!(
        error
            .to_string()
            .contains("failed to load project manifest")
    );
    assert_eq!(OwnedApp::shutdown_count_for_tests(), 1);
    assert!(!backend.is_active());

    let mut duplicate_world = two_root_world();
    duplicate_world.nodes[1].id = duplicate_world.nodes[0].id;
    let duplicate_project = tempfile::tempdir().unwrap();
    OwnedApp::reset_shutdown_count_for_tests();
    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&duplicate_world, duplicate_project.path())
        .expect_err("duplicate node ids should fail during live-world load");
    let message = error.to_string();
    assert!(message.contains("node instance expansion failed"));
    assert!(message.contains("duplicate UUID"));
    assert_eq!(OwnedApp::shutdown_count_for_tests(), 1);
    assert!(!backend.is_active());
}

#[test]
fn authored_scripts_require_compiled_script_output() {
    let world = authored_script_world();

    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .enter(&world, Path::new("."))
        .expect_err("scripted worlds must not enter play without compiled scripts");

    assert!(
        err.to_string()
            .contains("compiled scripts are not available"),
        "unexpected error: {err}"
    );
    assert!(!backend.is_active());
}

#[test]
fn authored_scripts_reject_incomplete_compiled_metadata() {
    let project = tempfile::tempdir().unwrap();
    let scripts_dir = project.path().join(SCRIPTS_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(scripts_dir.join("Game.runtimeconfig.json"), "{}").unwrap();

    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&authored_script_world(), project.path())
        .expect_err("play must reject a managed payload without strict field metadata");
    assert!(
        error.to_string().contains("compiled script metadata")
            && error.to_string().contains("missing script field map"),
        "unexpected error: {error}"
    );
    assert!(!backend.is_active());
}

#[test]
fn scripts_in_nested_node_assets_require_compiled_output() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets/node-assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    std::fs::write(
        asset_dir.join("scripted.acacia"),
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "ScriptedAsset"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "ScriptedChild"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts."Game.NestedScript"]
"#,
    )
    .unwrap();
    let world: NodeFile = toml::from_str(
        r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "InstanceWorld"
format_version = 1

[[node]]
id = "40000000-0000-0000-0000-000000000001"
name = "Instance"
order = 0
dimension = "3d"
instance = "assets/node-assets/scripted.acacia"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
    )
    .unwrap();

    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&world, project.path())
        .expect_err("nested authored scripts must not be dropped into physics-only play");
    assert!(
        error
            .to_string()
            .contains("compiled scripts are not available"),
        "unexpected error: {error}"
    );
    assert!(!backend.is_active());
}
