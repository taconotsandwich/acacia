use acacia::app::{App, MinimalPlugins, Time};
use acacia::audio::{AudioListener3D, AudioPlugin, AudioSource3D, AudioSourceSettings, AudioState};
use acacia::core::AssetId;
use acacia::ecs::{GlobalTransform3D, LocalTransform3D};
use acacia::input::{InputPlugin, InputResource};
use acacia::lighting3d::DirectionalLight3D;
use acacia::loader::{AssetLoaderPlugin, AssetServer, Handle};
use acacia::material::{DrawLists, LitPlugin, PbrPlugin, UnlitPlugin};
use acacia::mathematics::Uuid;
use acacia::mesh::Mesh;
use acacia::node::{NodeComponentRegistry, NodeDimension, NodePlugin, create_node, is_node_entity};
use acacia::physics3d::{
    Collider3D, ColliderProps3D, PhysicsPlugin3D, PhysicsWorld3D, Rigidbody3D,
};
use acacia::rendering::{RenderGraph, RenderPipeline};
use acacia::rendering3d::{Camera3D, MaterialId, MeshFilter3D, MeshRenderer3D, RenderPlugin3D};
// Authoring-only round-trip helpers: the facade surface has no `authoring`
// feature, so the save/load symbols come from the dev-dep built with it.
use acacia_node::{load_node_into_world, save_world_node, to_toml_string};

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

fn spawn_vertical_entity(
    app: &mut App,
    mesh_id: AssetId,
    material_id: AssetId,
) -> acacia::core::Entity {
    let entity = create_node(&mut app.world, NodeDimension::D3);
    app.world.assign_id(entity);
    app.world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::<Mesh>::new(mesh_id),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        MeshRenderer3D {
            material: MaterialId(material_id),
            sort_layer: 1,
            sort_order: 2,
            casts_shadows: true,
            global_illumination: acacia_render3d::GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        },
    );
    app.world.add_component(entity, Collider3D::sphere(0.5));
    app.world.add_component(entity, ColliderProps3D::default());
    app.world.add_component(entity, Rigidbody3D::default());
    app.world.add_component(
        entity,
        AudioSource3D {
            settings: AudioSourceSettings {
                sound_id: Some(AssetId::new()),
                volume: 0.75,
                loop_enabled: true,
                ..Default::default()
            },
        },
    );
    entity
}

fn spawn_camera(app: &mut App) -> acacia::core::Entity {
    let camera = create_node(&mut app.world, NodeDimension::D3);
    app.world.assign_id(camera);
    app.world.add_component(camera, Camera3D::default());
    app.world
        .add_component(camera, DirectionalLight3D::default());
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
    assert!(app.world.get_resource::<RenderGraph>().is_some());
    assert!(app.world.get_resource::<RenderPipeline>().is_some());
    assert!(app.world.get_resource::<DrawLists>().is_some());
    assert!(app.world.get_resource::<PhysicsWorld3D>().is_some());
    assert!(app.world.get_resource::<InputResource>().is_some());
    assert!(app.world.get_resource::<AudioState>().is_some());

    app.world
        .resource::<RenderPipeline>()
        .validate()
        .expect("default ARP feature graph should validate");
    assert!(app.world.is_alive(renderable));
    assert!(app.world.is_alive(camera));
    assert!(
        app.world
            .get_component::<MeshRenderer3D>(renderable)
            .is_some()
    );
    assert!(app.world.get_component::<Rigidbody3D>(renderable).is_some());
    assert!(
        app.world
            .get_component::<AudioSource3D>(renderable)
            .is_some()
    );
    assert!(app.world.get_component::<Camera3D>(camera).is_some());
    assert!(app.world.resource::<InputResource>().frame >= 1);
}

#[test]
fn core_node_round_trip_preserves_render_physics_audio_sources() {
    let mut app = App::new();
    install_core_plugins(&mut app);

    let mesh_id = AssetId::new();
    let material_id = AssetId::new();
    let entity = spawn_vertical_entity(&mut app, mesh_id, material_id);
    app.world.add_component(entity, Camera3D::default());
    app.world
        .add_component(entity, DirectionalLight3D::default());
    app.world.add_component(
        entity,
        AudioListener3D {
            volume: 0.5,
            ..Default::default()
        },
    );

    let node_file = save_world_node(&app.world, Uuid::new_v4(), "Core Vertical", &[entity])
        .expect("core node should save");
    let toml = to_toml_string(&node_file).expect("core node should serialize");

    let mut loaded_app = App::new();
    install_core_plugins(&mut loaded_app);

    let result = load_node_into_world(&mut loaded_app.world, &toml).expect("core node should load");
    assert_eq!(result.root_entities.len(), 1);
    assert_eq!(result.all_entities.len(), 1);

    let loaded = result.root_entities[0];
    assert!(is_node_entity(&loaded_app.world, loaded));
    assert!(
        loaded_app
            .world
            .get_component::<LocalTransform3D>(loaded)
            .is_some()
    );
    assert!(
        loaded_app
            .world
            .get_component::<GlobalTransform3D>(loaded)
            .is_some()
    );
    assert!(loaded_app.world.get_component::<Camera3D>(loaded).is_some());
    assert!(
        loaded_app
            .world
            .get_component::<DirectionalLight3D>(loaded)
            .is_some()
    );
    let loaded_filter = loaded_app
        .world
        .get_component::<MeshFilter3D>(loaded)
        .expect("mesh filter should load");
    assert_eq!(loaded_filter.mesh.id(), mesh_id);
    let loaded_renderer = loaded_app
        .world
        .get_component::<MeshRenderer3D>(loaded)
        .expect("mesh renderer should load");
    assert_eq!(loaded_renderer.material.0, material_id);
    assert_eq!(loaded_renderer.sort_layer, 1);
    assert_eq!(loaded_renderer.sort_order, 2);
    assert!(
        loaded_app
            .world
            .get_component::<Collider3D>(loaded)
            .is_some()
    );
    assert!(
        loaded_app
            .world
            .get_component::<ColliderProps3D>(loaded)
            .is_some()
    );
    assert!(
        loaded_app
            .world
            .get_component::<Rigidbody3D>(loaded)
            .is_some()
    );
    let loaded_audio = loaded_app
        .world
        .get_component::<AudioSource3D>(loaded)
        .expect("audio component should load");
    assert_eq!(loaded_audio.volume, 0.75);
    assert!(loaded_audio.loop_enabled);
    assert!(
        loaded_app
            .world
            .get_component::<AudioListener3D>(loaded)
            .is_some()
    );
}

#[test]
fn core_node_registry_contains_initial_authoring_components() {
    let mut app = App::new();
    install_core_plugins(&mut app);

    let registry = app.world.resource::<NodeComponentRegistry>();
    for component_name in [
        "RenderLayers",
        "Camera3D",
        "MeshFilter3D",
        "MeshRenderer3D",
        "DirectionalLight3D",
        "PointLight3D",
        "SpotLight3D",
        "Collider3D",
        "ColliderProps3D",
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
