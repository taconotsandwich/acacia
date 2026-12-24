use acacia_app::App;
use acacia_core::Color;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::write_test_manifest;
use acacia_node::{NodeComponentRegistry, NodeFile, create_node};
use uuid::Uuid;

/// Author a 3D world the way the editor does: component tables keyed by type
/// name carrying the descriptor's own field table. The tables are produced by
/// the live render3d descriptors so the field names match exactly what the
/// Inspector writes.
fn render3d_authoring_world() -> NodeFile {
    use acacia_node::{NodeData, NodeDimension, NodeHeader, NodeSettings, TransformData3D};

    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    let entity = create_node(&mut app.world, NodeDimension::D3);
    app.world.add_component(entity, acacia_render3d::Camera3D::default());
    app.world.add_component(
        entity,
        acacia_light3d::DirectionalLight3D::default()
            .with_color(Color::new(1.0, 0.9, 0.8, 1.0))
            .unwrap()
            .with_intensity(2.5)
            .unwrap(),
    );

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let mut components = acacia_binary::Table::new();
    for name in ["Camera3D", "DirectionalLight3D"] {
        let descriptor = registry.get_by_name(name).expect("render3d descriptor is registered");
        let serialize = descriptor
            .serialize_fn
            .as_ref()
            .expect("render3d descriptor supports authoring");
        let value = serialize(&app.world, entity)
            .expect("component serializes")
            .expect("component is present");
        components.insert(name.to_string(), value);
    }

    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Render3DWorld".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Lit".into(),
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
    }
}

#[test]
fn enter_round_trips_render3d_components_in_headless_play() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering3d"], "");
    let world = render3d_authoring_world();
    let node_id = world.nodes[0].id;

    let mut backend = RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post"]);
    let result = backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

    assert!(
        !result.logs.iter().any(|log| log.message.contains("Skipped component")),
        "render3d components must survive canonicalization: {:?}",
        result.logs
    );

    let world = backend.play_session().unwrap().world();
    let entity = world.lookup_by_id(node_id).unwrap();
    assert!(
        world.get_component::<acacia_render3d::Camera3D>(entity).is_some(),
        "Camera3D must load into the headless play world"
    );
    let light = world
        .get_component::<acacia_light3d::DirectionalLight3D>(entity)
        .expect("DirectionalLight3D must load into the headless play world");
    assert_eq!(light.intensity(), 2.5);
    drop(light);

    let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
    let camera_key = acacia_node::file::component_storage_key(registry.get_by_name("Camera3D").unwrap().descriptor.id);
    let light_key =
        acacia_node::file::component_storage_key(registry.get_by_name("DirectionalLight3D").unwrap().descriptor.id);
    drop(registry);

    let before_step = backend.snapshot().unwrap();
    backend.step(1).unwrap();
    let snapshot = backend.snapshot().unwrap();
    assert_eq!(
        snapshot, before_step,
        "headless Render3D systems must not mutate the authored snapshot while preserving descriptors"
    );
    let components = &snapshot.nodes[0].components;
    assert!(
        components.get(camera_key.as_str()).is_some(),
        "play snapshots must write Camera3D back"
    );
    assert!(
        components.get(light_key.as_str()).is_some(),
        "play snapshots must write DirectionalLight3D back"
    );
}

/// A project made from the default template plays: its world carries every
/// field its components require.
#[test]
fn a_new_default_template_project_enters_headless_play() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("default-template");
    acacia_project::scaffold::create_project(
        &project,
        "default-template",
        acacia_project::scaffold::ScaffoldOptions {
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
    acacia_editor_runtime::test_support::publish_empty_editor_imports(&project);
    let source = std::fs::read_to_string(project.join("assets/worlds/main.acacia")).unwrap();
    let world = acacia_node::parse_node_file(&source).unwrap();

    RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post"])
        .enter(PlaySessionStart::new(&world, &project))
        .unwrap();
}
