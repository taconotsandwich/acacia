use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use super::*;
use acacia_editor_play::LiveNodeEdit;

#[test]
fn apply_node_updates_live_transform_and_active_state() {
    let project = no_package_project();
    let world = node_world_at(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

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
        let live_transform = session.app.world.get_component::<Transform3D>(entity).unwrap();
        assert_eq!(live_transform.local_position().to_array(), [1.0, 2.0, 3.0]);
        assert!(!session.app.world.is_active_in_hierarchy(entity));
    }

    edit.components.remove("acacia.core.Disabled");
    backend.apply_node(&edit, &LiveNodeEdit::Active).unwrap();

    let session = backend.session.as_ref().unwrap();
    let entity = session.app.world.lookup_by_id(node_id).unwrap();
    assert!(session.app.world.is_active_in_hierarchy(entity));
}

/// A node the editor renames during play takes the name in the game.
#[test]
fn apply_node_renames_the_live_node() {
    let project = no_package_project();
    let world = node_world_at(4.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    let mut edit = world.nodes[0].clone();
    edit.name = "Renamed".into();

    backend.apply_node(&edit, &LiveNodeEdit::Name).unwrap();

    assert_eq!(&*backend.snapshot().unwrap().nodes[0].name, "Renamed");
}

#[test]
fn apply_node_rejects_short_disabled_component_key() {
    let project = no_package_project();
    let world = node_world_at(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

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
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Lonely".into(),
            order: 0,
            parent: None,
            dimension: Some(acacia_node::engine::node_dimension_as_serialized_key(NodeDimension::D3).into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };

    let project = no_package_project();
    let mut backend = RuntimePlayBackend::new(&[]);
    let result = backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

    assert!(result.logs.iter().any(|log| log.message.contains("MadeUpComponent")));

    // Despite the dropped component, the node still loads and reads back.
    let snapshot = backend.snapshot().unwrap();
    assert_eq!(snapshot.nodes.len(), 1);
}

#[test]
fn enter_errors_after_app_construction_shutdown_once() {
    let world = node_world_at(4.0);
    let malformed_project = tempfile::tempdir().unwrap();
    std::fs::write(malformed_project.path().join("acacia.toml"), "not = [valid").unwrap();

    OwnedApp::reset_shutdown_count_for_tests();
    let mut backend = RuntimePlayBackend::new(&[]);
    let error = backend
        .enter(PlaySessionStart::new(&world, malformed_project.path()))
        .expect_err("invalid project config should fail after App construction");
    assert!(error.to_string().contains("failed to load project manifest"));
    assert_eq!(OwnedApp::shutdown_count_for_tests(), 1);
    assert!(!backend.is_active());

    let mut duplicate_world = two_root_world();
    duplicate_world.nodes[1].id = duplicate_world.nodes[0].id;
    let duplicate_project = no_package_project();
    OwnedApp::reset_shutdown_count_for_tests();
    let mut backend = RuntimePlayBackend::new(&[]);
    let error = backend
        .enter(PlaySessionStart::new(&duplicate_world, duplicate_project.path()))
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

    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .enter(PlaySessionStart::new(&world, Path::new(".")))
        .expect_err("scripted worlds must not enter play without compiled scripts");

    assert!(
        err.to_string().contains("compiled scripts are not available"),
        "unexpected error: {err}"
    );
    assert!(!backend.is_active());
}

#[test]
fn authored_scripts_reject_incomplete_compiled_metadata() {
    let project = tempfile::tempdir().unwrap();
    let scripts_dir = acacia_paths::editor_scripts_native_dir(project.path());
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(scripts_dir.join("Game.runtimeconfig.json"), "{}").unwrap();

    let mut backend = RuntimePlayBackend::new(&[]);
    let error = backend
        .enter(PlaySessionStart::new(&authored_script_world(), project.path()))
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
        format!(
            r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "ScriptedAsset"
format_version = {NODE_FORMAT}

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
"#
        ),
    )
    .unwrap();
    let world: NodeFile = toml::from_str(&format!(
        r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "InstanceWorld"
format_version = {NODE_FORMAT}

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
"#
    ))
    .unwrap();

    let mut backend = RuntimePlayBackend::new(&[]);
    let error = backend
        .enter(PlaySessionStart::new(&world, project.path()))
        .expect_err("nested authored scripts must not be dropped into physics-only play");
    assert!(
        error.to_string().contains("compiled scripts are not available"),
        "unexpected error: {error}"
    );
    assert!(!backend.is_active());
}
