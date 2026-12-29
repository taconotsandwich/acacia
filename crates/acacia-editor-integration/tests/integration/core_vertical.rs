use acacia_app::{App, MinimalPlugins, SortLayer, SortOrder, Time};
use acacia_audio::{Audio, AudioListener3D, AudioPlugin, AudioSource3D, AudioSourceSettings};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Transform3D, WorldTransform3D};
use acacia_input::{Input, InputPlugin};
use acacia_light3d::DirectionalLight3D;
use acacia_loader::{AssetLoaderPlugin, AssetServer, Handle};
use acacia_material::{DrawLists, LitPlugin, PbrPlugin, UnlitPlugin};
use acacia_mesh::Mesh;
use acacia_node::{
    NodeComponentRegistry, NodeDimension, NodePlugin, create_node, is_node_entity, load_node_into_world,
    save_world_node, to_toml_string,
};
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_render::{AcaciaRenderer, engine::RhiRenderGraph};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter, MeshRenderer, RenderPlugin3D};
use uuid::Uuid;

fn install_core_plugins(app: &mut App) {
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    app.add_plugin(RenderPlugin3D);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    app.add_plugin(PhysicsPlugin3D);
    app.add_plugin(InputPlugin);
    app.add_plugin(AudioPlugin::without_output());
}

fn spawn_vertical_entity(app: &mut App, mesh_id: AssetId, material_id: AssetId) -> Entity {
    let entity = create_node(&mut app.world, NodeDimension::D3);
    app.world.assign_id(entity);
    app.world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(Handle::<Mesh>::new(mesh_id)),
    );
    app.world.add_component(
        entity,
        MeshRenderer::default()
            .with_material(MaterialId(material_id))
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(2))
            .with_casts_shadows(true)
            .with_global_illumination(acacia_render3d::GlobalIllumination::ProbeVolumes)
            .with_lightmap_scale(1.0),
    );
    app.world.add_component(entity, vertical_collider());
    app.world.add_component(entity, Rigidbody3D::default());
    app.world.add_component(
        entity,
        AudioSource3D {
            settings: AudioSourceSettings {
                sound_id: Some(AssetId::new()),
                volume: 0.75,
                looping: true,
                ..Default::default()
            },
        },
    );
    entity
}

fn vertical_collider() -> Collider3D {
    Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.5 })
}

fn spawn_camera(app: &mut App) -> Entity {
    let camera = create_node(&mut app.world, NodeDimension::D3);
    app.world.assign_id(camera);
    app.world.add_component(camera, Camera3D::default());
    app.world.add_component(camera, DirectionalLight3D::default());
    app.world.add_component(camera, AudioListener3D::default());
    camera
}

#[test]
fn core_plugins_bootstrap_headless_scene_and_run_frame() {
    let mut app = App::new();
    install_core_plugins(&mut app);

    let mesh_id = AssetId::new();
    let material_id = AssetId::new();
    let renderable = spawn_vertical_entity(&mut app, mesh_id, material_id);
    let camera = spawn_camera(&mut app);

    app.run_once();

    assert!(app.world.get_resource::<Time>().is_some());
    assert!(app.world.get_resource::<AssetServer>().is_some());
    assert!(app.world.get_resource::<NodeComponentRegistry>().is_some());
    assert!(app.world.get_resource::<RhiRenderGraph>().is_some());
    assert!(app.world.get_resource::<AcaciaRenderer>().is_some());
    assert!(app.world.get_resource::<DrawLists>().is_some());
    assert!(app.world.get_resource::<PhysicsWorld3D>().is_some());
    assert!(app.world.get_resource::<Input>().is_some());
    assert!(app.world.get_resource::<Audio>().is_some());

    app.world
        .resource::<AcaciaRenderer>()
        .validate()
        .expect("default ARP feature graph should validate");
    assert!(app.world.is_alive(renderable));
    assert!(app.world.is_alive(camera));
    assert!(app.world.get_component::<MeshRenderer>(renderable).is_some());
    assert!(app.world.get_component::<Rigidbody3D>(renderable).is_some());
    assert!(app.world.get_component::<AudioSource3D>(renderable).is_some());
    assert!(app.world.get_component::<Camera3D>(camera).is_some());
    assert!(app.world.resource::<Input>().frame_number() >= 1);
}

#[test]
fn core_node_round_trip_preserves_render_physics_audio_sources() {
    let mut app = App::new();
    install_core_plugins(&mut app);

    let mesh_id = AssetId::new();
    let material_id = AssetId::new();
    let entity = spawn_vertical_entity(&mut app, mesh_id, material_id);
    app.world.add_component(entity, Camera3D::default());
    app.world.add_component(entity, DirectionalLight3D::default());
    app.world.add_component(
        entity,
        AudioListener3D {
            volume: 0.5,
            ..Default::default()
        },
    );

    let node_file =
        save_world_node(&app.world, Uuid::new_v4(), "Core Vertical", &[entity]).expect("core node should save");
    let toml = to_toml_string(&node_file).expect("core node should serialize");

    let mut loaded_app = App::new();
    install_core_plugins(&mut loaded_app);

    let result = load_node_into_world(&mut loaded_app.world, &toml).expect("core node should load");
    assert_eq!(result.root_entities.len(), 1);
    assert_eq!(result.all_entities.len(), 1);

    let loaded = result.root_entities[0];
    assert!(is_node_entity(&loaded_app.world, loaded));
    assert!(loaded_app.world.get_component::<Transform3D>(loaded).is_some());
    assert!(loaded_app.world.get_component::<WorldTransform3D>(loaded).is_some());
    assert!(loaded_app.world.get_component::<Camera3D>(loaded).is_some());
    assert!(loaded_app.world.get_component::<DirectionalLight3D>(loaded).is_some());
    let loaded_filter = loaded_app
        .world
        .get_component::<MeshFilter>(loaded)
        .expect("mesh filter should load");
    assert_eq!(
        acacia_render3d::engine::mesh_filter_handle(&loaded_filter).id(),
        mesh_id
    );
    let loaded_renderer = loaded_app
        .world
        .get_component::<MeshRenderer>(loaded)
        .expect("mesh renderer should load");
    assert_eq!(loaded_renderer.material().0, material_id);
    assert_eq!(loaded_renderer.sort_layer(), SortLayer::new(1));
    assert_eq!(loaded_renderer.sort_order(), SortOrder::new(2));
    assert_eq!(
        loaded_app.world.get_component::<Collider3D>(loaded).as_deref(),
        Some(&vertical_collider())
    );
    assert!(loaded_app.world.get_component::<Rigidbody3D>(loaded).is_some());
    let loaded_audio = loaded_app
        .world
        .get_component::<AudioSource3D>(loaded)
        .expect("audio component should load");
    assert_eq!(loaded_audio.volume, 0.75);
    assert!(loaded_audio.looping);
    assert!(loaded_app.world.get_component::<AudioListener3D>(loaded).is_some());
}

#[test]
fn core_node_registry_contains_initial_authoring_components() {
    let mut app = App::new();
    install_core_plugins(&mut app);

    let registry = app.world.resource::<NodeComponentRegistry>();
    for component_name in [
        "RenderLayers",
        "Camera3D",
        "MeshFilter",
        "MeshRenderer",
        "DirectionalLight3D",
        "PointLight3D",
        "SpotLight3D",
        "Collider3D",
        "Rigidbody3D",
        "CharacterController3D",
        "AudioSource3D",
        "AudioListener3D",
    ] {
        assert!(
            registry.get_by_name(component_name).is_some(),
            "{component_name} should be registered for node authoring"
        );
    }
}
