use super::*;
use acacia_app::SettingsProvider;
use acacia_core::AssetId;
use acacia_ecs::Active;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_node::{
    NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string,
};
use acacia_render::graph::RenderGraph;
use acacia_render::settings::RenderPipelineSettings;
use glam::{Vec2, Vec3};
use uuid::Uuid;

use crate::components::MaterialId;

#[test]
fn plugin_registers_render_graph() {
    let mut app = App::new();
    app.add_plugin(RenderPlugin3D);
    let graph = app.world.resource::<RenderGraph>();
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 0);
    let _ = app.world.resource::<BillboardQuadGpuMesh>();
}

#[test]
fn render_core_plugin_registers_render_pipeline_settings() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);

    let _ = app.world.resource::<RenderPipelineSettings>();
    assert!(app.world.get_resource::<VisibilityBitset3D>().is_none());
    assert!(app.world.get_resource::<SkinnedMeshGpuStore>().is_none());
    assert!(
        app.world
            .component_registry()
            .get(acacia_core::ComponentTypeId::of::<Camera3D>())
            .is_none()
    );
    let registry = app.world.resource::<acacia_app::SettingsRegistry>();
    assert!(registry.get(RenderPipelineSettings::KEY).is_some());
}

#[test]
fn mesh_gpu_eviction_reuses_live_id_scratch() {
    let mut app = App::new();
    app.add_resource(MeshGpuEvictionTick {
        frame: 0,
        cadence: 1,
        live_ids_scratch: HashSet::new(),
    });
    app.add_resource(MeshGpuStore::new());
    app.add_resource(BufferStore::new());
    app.add_system(Phase::PreRender, evict_unreferenced_meshes);

    for _ in 0..16 {
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            MeshFilter3D {
                mesh: Handle::<Mesh>::new(AssetId::new()),
                lod_meshes: vec![
                    Handle::<Mesh>::new(AssetId::new()),
                    Handle::<Mesh>::new(AssetId::new()),
                ],
            },
        );
    }

    app.update();
    let capacity = app
        .world
        .resource::<MeshGpuEvictionTick>()
        .live_ids_scratch
        .capacity();
    assert!(capacity >= 48);
    assert!(
        app.world
            .resource::<MeshGpuEvictionTick>()
            .live_ids_scratch
            .is_empty()
    );

    app.update();
    let tick = app.world.resource::<MeshGpuEvictionTick>();
    assert_eq!(tick.live_ids_scratch.capacity(), capacity);
    assert!(tick.live_ids_scratch.is_empty());
}

#[test]
fn plugin_node_components_save_and_load_with_stable_fields() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(RenderPlugin3D);

    let mesh = AssetId::new();
    let material = AssetId::new();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world
        .add_component(entity, LocalTransform3D::identity());
    app.world.add_component(entity, Camera3D::default());
    app.world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::<Mesh>::new(mesh),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        MeshRenderer3D {
            material: MaterialId(material),
            sort_layer: 2,
            sort_order: 7,
            casts_shadows: false,
            global_illumination: crate::GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        },
    );
    app.world.add_component(
        entity,
        BillboardRenderer {
            material: MaterialId(material),
            size: Vec2::new(2.0, 3.0),
            sort_layer: 1,
            sort_order: 5,
        },
    );
    app.world.add_component(
        entity,
        DirectionalLight3D {
            atmosphere_light: acacia_light3d::AtmosphereLight::Primary,
            color: Vec3::new(1.0, 0.95, 0.9),
            intensity: 2.0,
            casts_shadows: false,
            contact_shadows: true,
            angular_diameter: 0.8,
            shadow_resolution: 512,
        },
    );
    app.world.add_component(
        entity,
        PointLight3D {
            color: Vec3::new(0.2, 0.4, 1.0),
            intensity: 500.0,
            range: 12.0,
            source_radius: 0.15,
            contact_shadows: true,
            shadow_resolution: 256,
            ..Default::default()
        },
    );
    app.world.add_component(
        entity,
        SpotLight3D {
            color: Vec3::new(0.8, 0.9, 1.0),
            intensity: 700.0,
            range: 20.0,
            inner_angle: 0.2,
            outer_angle: 0.6,
            casts_shadows: false,
            source_radius: 0.25,
            shadow_resolution: 128,
            ..Default::default()
        },
    );

    app.world
        .set_component_enabled::<MeshRenderer3D>(entity, false);
    app.world
        .set_component_enabled::<PointLight3D>(entity, false);
    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "RenderNode",
        &[entity],
    )
    .expect("render components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(RenderPlugin3D);
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
        .expect("render components should load");
    let loaded = load.root_entities[0];

    assert!(loaded_app.world.get_component::<Camera3D>(loaded).is_some());
    let loaded_filter = loaded_app
        .world
        .get_component::<MeshFilter3D>(loaded)
        .expect("mesh filter should load");
    assert_eq!(loaded_filter.mesh.id(), mesh);
    let loaded_renderer = loaded_app
        .world
        .get_component::<MeshRenderer3D>(loaded)
        .expect("mesh renderer should load");
    assert_eq!(loaded_renderer.material.0, material);
    assert!(
        loaded_app
            .world
            .query_one::<&MeshRenderer3D, Active, ()>(loaded)
            .is_none()
    );
    assert!(
        loaded_app
            .world
            .query_one::<&PointLight3D, Active, ()>(loaded)
            .is_none()
    );
    assert_eq!(loaded_renderer.sort_layer, 2);
    assert_eq!(loaded_renderer.sort_order, 7);
    assert!(!loaded_renderer.casts_shadows);
    assert!(
        loaded_app
            .world
            .get_component::<BillboardRenderer>(loaded)
            .is_some()
    );
    assert!(
        loaded_app
            .world
            .get_component::<DirectionalLight3D>(loaded)
            .is_some()
    );
    assert!(
        loaded_app
            .world
            .get_component::<PointLight3D>(loaded)
            .is_some()
    );
    assert!(
        loaded_app
            .world
            .get_component::<SpotLight3D>(loaded)
            .is_some()
    );
    let sun = loaded_app
        .world
        .get_component::<DirectionalLight3D>(loaded)
        .unwrap();
    assert!(!sun.casts_shadows);
    assert!(sun.contact_shadows);
    assert_eq!(sun.angular_diameter, 0.8);
    assert_eq!(sun.shadow_resolution, 512);
    let point = loaded_app
        .world
        .get_component::<PointLight3D>(loaded)
        .unwrap();
    assert!(point.contact_shadows);
    assert_eq!(point.source_radius, 0.15);
    assert_eq!(point.shadow_resolution, 256);
    let spot = loaded_app
        .world
        .get_component::<SpotLight3D>(loaded)
        .unwrap();
    assert!(!spot.casts_shadows);
    assert_eq!(spot.source_radius, 0.25);
    assert_eq!(spot.shadow_resolution, 128);
}
