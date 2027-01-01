use super::*;
use acacia_app::{SettingsProvider, SortLayer, SortOrder};
use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::Active;
use acacia_ecs::transform3d::Transform3D;
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_node::{NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string};
use acacia_render::engine::RhiRenderGraph;
use acacia_render::settings::AcaciaRenderPipelineAsset;
use glam::Vec2;
use uuid::Uuid;

use crate::components::MaterialId;

#[test]
fn plugin_registers_render_graph() {
    let mut app = App::new();
    app.add_plugin(RenderPlugin3D);
    let graph = app.world.resource::<RhiRenderGraph>();
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 0);
    let _ = app.world.resource::<BillboardQuadGpuMesh>();
}

#[test]
fn render_core_plugin_registers_render_pipeline_settings() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);

    let _ = app.world.resource::<AcaciaRenderPipelineAsset>();
    assert!(app.world.get_resource::<VisibilityBitset3D>().is_none());
    assert!(app.world.get_resource::<SkinnedMeshGpuStore>().is_none());
    assert!(
        app.world
            .component_registry()
            .get(acacia_core::ComponentTypeId::of::<Camera3D>())
            .is_none()
    );
    let registry = app.world.resource::<acacia_app::SettingsRegistry>();
    assert!(registry.get(AcaciaRenderPipelineAsset::KEY).is_some());
}

#[test]
fn mesh_gpu_eviction_reuses_live_id_scratch() {
    let mut app = App::new();
    app.add_resource(MeshGpuEvictionTick {
        frame: 0,
        cadence: 1,
        live_ids_scratch: HashSet::new(),
        live_runtime_scratch: HashSet::new(),
    });
    app.add_resource(MeshGpuStore::new());
    app.add_resource(BufferStore::new());
    app.add_system(Phase::PreRender, evict_unreferenced_meshes);

    for _ in 0..16 {
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            MeshFilter {
                mesh: Handle::<Mesh>::new(AssetId::new()),
                runtime_mesh: None,
                lod_meshes: vec![Handle::<Mesh>::new(AssetId::new()), Handle::<Mesh>::new(AssetId::new())],
            },
        );
    }

    app.update();
    let capacity = app.world.resource::<MeshGpuEvictionTick>().live_ids_scratch.capacity();
    assert!(capacity >= 48);
    assert!(app.world.resource::<MeshGpuEvictionTick>().live_ids_scratch.is_empty());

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
    app.world.add_component(entity, Transform3D::identity());
    app.world.add_component(entity, Camera3D::default());
    app.world
        .add_component(entity, MeshFilter::from_asset_handle(Handle::<Mesh>::new(mesh)));
    app.world.add_component(
        entity,
        MeshRenderer {
            material: MaterialId(material),
            sort_layer: SortLayer::new(2),
            sort_order: SortOrder::new(7),
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            receive_shadows: false,
            global_illumination: crate::GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        },
    );
    app.world.add_component(
        entity,
        BillboardRenderer {
            material: MaterialId(material),
            size: Vec2::new(2.0, 3.0),
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(5),
        },
    );
    app.world.add_component(
        entity,
        DirectionalLight3D::default()
            .with_atmosphere_light(acacia_light3d::AtmosphereLight::Primary)
            .with_color(Color::new(1.0, 0.95, 0.9, 1.0))
            .unwrap()
            .with_intensity(2.0)
            .unwrap()
            .with_casts_shadows(false)
            .with_contact_shadows(true)
            .with_angular_diameter(0.8)
            .unwrap()
            .with_shadow_resolution(512)
            .unwrap(),
    );
    app.world.add_component(
        entity,
        PointLight3D::default()
            .with_color(Color::new(0.2, 0.4, 1.0, 1.0))
            .unwrap()
            .with_intensity(500.0)
            .unwrap()
            .with_range(12.0)
            .unwrap()
            .with_source_radius(0.15)
            .unwrap()
            .with_contact_shadows(true)
            .with_shadow_resolution(256)
            .unwrap(),
    );
    app.world.add_component(
        entity,
        SpotLight3D::default()
            .with_color(Color::new(0.8, 0.9, 1.0, 1.0))
            .unwrap()
            .with_intensity(700.0)
            .unwrap()
            .with_range(20.0)
            .unwrap()
            .with_inner_angle(0.2)
            .unwrap()
            .with_outer_angle(0.6)
            .unwrap()
            .with_casts_shadows(false)
            .with_source_radius(0.25)
            .unwrap()
            .with_shadow_resolution(128)
            .unwrap(),
    );

    app.world.set_component_enabled::<MeshRenderer>(entity, false);
    app.world.set_component_enabled::<PointLight3D>(entity, false);
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "RenderNode", &[entity])
        .expect("render components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(RenderPlugin3D);
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("render components should load");
    let loaded = load.root_entities[0];

    assert!(loaded_app.world.get_component::<Camera3D>(loaded).is_some());
    let loaded_filter = loaded_app
        .world
        .get_component::<MeshFilter>(loaded)
        .expect("mesh filter should load");
    assert_eq!(loaded_filter.mesh.id(), mesh);
    let loaded_renderer = loaded_app
        .world
        .get_component::<MeshRenderer>(loaded)
        .expect("mesh renderer should load");
    assert_eq!(loaded_renderer.material.0, material);
    assert!(
        loaded_app
            .world
            .query_one::<&MeshRenderer, Active, ()>(loaded)
            .is_none()
    );
    assert!(
        loaded_app
            .world
            .query_one::<&PointLight3D, Active, ()>(loaded)
            .is_none()
    );
    assert_eq!(loaded_renderer.sort_layer, SortLayer::new(2));
    assert_eq!(loaded_renderer.sort_order, SortOrder::new(7));
    assert_eq!(loaded_renderer.shadow_casting_mode, acacia_core::ShadowCastingMode::Off);
    assert!(!loaded_renderer.receive_shadows);
    assert!(loaded_app.world.get_component::<BillboardRenderer>(loaded).is_some());
    assert!(loaded_app.world.get_component::<DirectionalLight3D>(loaded).is_some());
    assert!(loaded_app.world.get_component::<PointLight3D>(loaded).is_some());
    assert!(loaded_app.world.get_component::<SpotLight3D>(loaded).is_some());
    let sun = loaded_app.world.get_component::<DirectionalLight3D>(loaded).unwrap();
    assert!(!sun.casts_shadows());
    assert!(sun.contact_shadows());
    assert_eq!(sun.angular_diameter(), 0.8);
    assert_eq!(sun.shadow_resolution(), 512);
    let point = loaded_app.world.get_component::<PointLight3D>(loaded).unwrap();
    assert!(point.contact_shadows());
    assert_eq!(point.source_radius(), 0.15);
    assert_eq!(point.shadow_resolution(), 256);
    let spot = loaded_app.world.get_component::<SpotLight3D>(loaded).unwrap();
    assert!(!spot.casts_shadows());
    assert_eq!(spot.source_radius(), 0.25);
    assert_eq!(spot.shadow_resolution(), 128);
}

/// The aspect of `camera`, which has a perspective projection.
fn aspect(app: &App, camera: Entity) -> f32 {
    let camera = app.world.get_component::<Camera3D>(camera).unwrap();
    let ProjectionType::Perspective { aspect } = camera.projection_type else {
        panic!("a perspective camera");
    };
    aspect
}

/// Draw to a target of `width` by `height` from the next frame on.
fn draw_to(app: &mut App, width: u32, height: u32) {
    app.world.insert_resource(FrameTarget::imported(
        acacia_render::frame_target::FrameTargetKind::Swapchain,
        acacia_gpu::GpuTextureId::PLACEHOLDER,
        width,
        height,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));
}

fn aspect_app() -> App {
    let mut app = App::new();
    app.world.register_component::<Camera3D>("Camera3D");
    app.add_system(Phase::PreRender, update_camera_aspect_system);
    app
}

#[test]
fn a_perspective_camera_takes_the_aspect_of_the_target_it_draws_to() {
    let mut app = aspect_app();
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera3D::default());

    draw_to(&mut app, 200, 100);
    app.update();
    assert_eq!(aspect(&app, camera), 2.0);

    draw_to(&mut app, 100, 400);
    app.update();
    assert_eq!(aspect(&app, camera), 0.25);
}

#[test]
fn an_orthographic_camera_and_one_with_its_own_target_keep_their_projection() {
    let mut app = aspect_app();
    let sides = ProjectionType::Orthographic {
        left: -1.0,
        right: 1.0,
        bottom: -1.0,
        top: 1.0,
    };
    let orthographic = app.world.spawn();
    app.world
        .add_component(orthographic, Camera3D::default().with_projection_type(sides));
    let textured = app.world.spawn();
    app.world.add_component(
        textured,
        Camera3D {
            projection_type: ProjectionType::Perspective { aspect: 1.5 },
            target_texture: acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(7),
            ),
            ..Default::default()
        },
    );
    let pending_asset = app.world.spawn();
    app.world.add_component(
        pending_asset,
        Camera3D {
            projection_type: ProjectionType::Perspective { aspect: 1.25 },
            target_texture: acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RenderTexture(AssetId::new()),
            ),
            ..Default::default()
        },
    );

    draw_to(&mut app, 200, 100);
    app.update();

    let camera = app.world.get_component::<Camera3D>(orthographic).unwrap();
    assert_eq!(camera.projection_type, sides);
    assert_eq!(aspect(&app, textured), 1.5);
    assert_eq!(aspect(&app, pending_asset), 1.25);
}

#[test]
fn a_camera_whose_aspect_is_right_already_is_not_marked_changed() {
    let mut app = aspect_app();
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera3D::default());
    draw_to(&mut app, 200, 100);
    app.update();

    let settled = app.world.change_cursor();
    app.update();

    let read = app.world.change_read(&acacia_ecs::ChangeReader::from_cursor(settled));
    let change = app
        .world
        .component_change_by_id(camera, acacia_core::ComponentTypeId::of::<Camera3D>(), read)
        .unwrap();
    assert!(!change.changed);
}
