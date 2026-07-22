use acacia_app::app::App;
use acacia_app::plugin::Plugin;
#[cfg(feature = "render3d")]
use acacia_core::AssetId;
#[cfg(any(feature = "immediate", feature = "render3d"))]
use acacia_ecs::Phase;
#[cfg(feature = "render3d")]
use acacia_ecs::{Query, Res, ResMut, Resource};
#[cfg(feature = "render3d")]
use acacia_gpu::BufferStore;
#[cfg(feature = "render3d")]
use acacia_node::NodeComponentRegistry;
#[cfg(feature = "render3d")]
use std::collections::HashSet;

use crate::camera::CameraViewportProviders;
#[cfg(feature = "render3d")]
use crate::camera3d::{
    camera3d_viewports_into, is_camera3d_target, Camera3D, CameraOverlayStack, Projection,
};
#[cfg(feature = "render3d")]
use crate::camera_serde::register_camera_descriptor;
#[cfg(feature = "render3d")]
use crate::camera_source::camera3d_sources_into;
use crate::camera_source::CameraSourceProviders;
#[cfg(feature = "render3d")]
use crate::components::{BillboardQuadGpuMesh, BillboardRenderer, MeshFilter, MeshRenderer};
#[cfg(feature = "render3d")]
use crate::decal::Decal;
#[cfg(feature = "render3d")]
use crate::frame_target::FrameTarget;
#[cfg(feature = "render3d")]
use crate::gpu_mesh::MeshGpuStore;
use crate::graph::RenderGraph;
#[cfg(feature = "immediate")]
use crate::immediate::{
    clear_immediate_draw_queue, prepare_immediate_draw_gpu, ImmediateDrawQueue,
};
#[cfg(feature = "render3d")]
use crate::instance_buffer::{extract_instance_buffer_system, InstanceBuffer};
#[cfg(feature = "render3d")]
use crate::light::{DirectionalLight, PointLight, ShadowCaster, SpotLight};
#[cfg(feature = "render3d")]
use crate::lod::{lod_bridge_system, lod_select_system, LodConfig, LodCrossfade, LodIndex};
#[cfg(feature = "render3d")]
use crate::mesh_filter_serde::register_mesh_filter_descriptor;
#[cfg(feature = "render3d")]
use crate::mesh_renderer_serde::register_mesh_renderer_descriptor;
#[cfg(feature = "render3d")]
use crate::node_descriptors::{
    register_billboard_renderer_descriptor, register_decal_descriptor,
    register_directional_light_descriptor, register_point_light_descriptor,
    register_skinned_mesh_renderer_descriptor, register_spot_light_descriptor,
};
use crate::settings::RenderPipelineSettings;
#[cfg(feature = "render3d")]
use crate::skinned_mesh::{SkinnedMeshGpuStore, SkinnedMeshRenderer};
#[cfg(feature = "render3d")]
use crate::systems::frustum_cull_system;
#[cfg(feature = "render3d")]
use crate::systems::sync_referenced_mesh_assets;
use crate::target_settings::RenderTargetSettings;
#[cfg(feature = "render3d")]
use crate::visibility::VisibilityBitset;

/// Plugin that inserts a `RenderGraph` resource and registers render
/// components with the World and serialization registry.
pub struct RenderCorePlugin;

#[cfg(feature = "render3d")]
struct MeshGpuEvictionTick {
    frame: u8,
    cadence: u8,
    live_ids_scratch: HashSet<AssetId>,
}

#[cfg(feature = "render3d")]
impl Resource for MeshGpuEvictionTick {}

#[cfg(feature = "render3d")]
impl Default for MeshGpuEvictionTick {
    fn default() -> Self {
        Self {
            frame: 0,
            cadence: 30,
            live_ids_scratch: HashSet::new(),
        }
    }
}

impl Plugin for RenderCorePlugin {
    fn build(&self, app: &mut App) {
        app.register_settings::<RenderPipelineSettings>();
        app.add_resource(RenderGraph::new(0, 0));
        #[cfg(feature = "immediate")]
        {
            app.add_resource(ImmediateDrawQueue::new());
            prepare_immediate_draw_gpu(&mut app.world);
            app.schedule
                .add_exclusive_system(Phase::EarlyUpdate, prepare_immediate_draw_gpu);
            app.schedule.add_system_to_set(
                Phase::PostRender,
                "ClearImmediateDrawQueue",
                clear_immediate_draw_queue,
            );
        }
        if app
            .world
            .get_resource::<CameraViewportProviders>()
            .is_none()
        {
            app.add_resource(CameraViewportProviders::new());
        }
        if app.world.get_resource::<CameraSourceProviders>().is_none() {
            app.add_resource(CameraSourceProviders::new());
        }
        if app.world.get_resource::<RenderTargetSettings>().is_none() {
            app.add_resource(RenderTargetSettings::default());
        }
    }
}

/// Plugin that installs the 3D render domain on top of the shared render core.
#[cfg(feature = "render3d")]
pub struct Render3DPlugin;

#[cfg(feature = "render3d")]
impl Plugin for Render3DPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugin(RenderCorePlugin);
        install_render3d_domain(app);
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "SyncMeshAssets",
            sync_referenced_mesh_assets,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, "FrustumCull", frustum_cull_system);
        app.schedule
            .add_system_to_set(Phase::PreRender, "LodBridge", lod_bridge_system);
        app.schedule
            .add_system_to_set(Phase::PreRender, "LodSelect", lod_select_system);
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "UpdateCameraAspect",
            update_camera_aspect_system,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, "EvictMeshGpu", evict_unreferenced_meshes);
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "ExtractInstanceBuffer",
            extract_instance_buffer_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "FrustumCull");
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncMeshAssets", "FrustumCull");
        app.schedule
            .configure_set_order(Phase::PreRender, "UpdateCameraAspect", "FrustumCull");
        app.schedule
            .configure_set_order(Phase::PreRender, "FrustumCull", "LodSelect");
        // The bridge must wire `lod_meshes` from the loaded base mesh before
        // LOD selection reads them. It also depends on SyncMeshAssets having
        // resolved the base handle to the loaded server handle.
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncMeshAssets", "LodBridge");
        app.schedule
            .configure_set_order(Phase::PreRender, "LodBridge", "LodSelect");
        app.schedule
            .configure_set_order(Phase::PreRender, "LodSelect", "ExtractInstanceBuffer");
    }
}

#[cfg(feature = "render3d")]
fn install_render3d_domain(app: &mut App) {
    if app.world.get_resource::<CameraOverlayStack>().is_none() {
        app.add_resource(CameraOverlayStack::default());
    }
    if app.world.get_resource::<SkinnedMeshGpuStore>().is_none() {
        app.add_resource(SkinnedMeshGpuStore::new());
    }
    if app.world.get_resource::<BillboardQuadGpuMesh>().is_none() {
        app.add_resource(BillboardQuadGpuMesh::new());
    }
    if app.world.get_resource::<MeshGpuEvictionTick>().is_none() {
        app.add_resource(MeshGpuEvictionTick::default());
    }
    if app.world.get_resource::<InstanceBuffer>().is_none() {
        app.add_resource(InstanceBuffer::new());
    }
    if app.world.get_resource::<VisibilityBitset>().is_none() {
        app.add_resource(VisibilityBitset::new());
    }
    if app.world.get_resource::<LodConfig>().is_none() {
        app.add_resource(LodConfig::default());
    }

    app.world.register_component::<Camera3D>("Camera3D");
    app.world
        .register_component::<DirectionalLight>("DirectionalLight3D");
    app.world.register_component::<PointLight>("PointLight3D");
    app.world.register_component::<SpotLight>("SpotLight3D");
    app.world.register_component::<ShadowCaster>("ShadowCaster");
    app.world.register_component::<MeshFilter>("MeshFilter3D");
    app.world
        .register_component::<MeshRenderer>("MeshRenderer3D");
    app.world
        .register_component::<BillboardRenderer>("BillboardRenderer3D");
    app.world
        .register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer3D");
    app.world.register_component::<Decal>("Decal3D");
    app.world.register_component::<LodIndex>("LodIndex");
    app.world.register_component::<LodCrossfade>("LodCrossfade");

    app.world
        .resource_mut::<CameraSourceProviders>()
        .register(camera3d_sources_into);
    let viewport_providers = app.world.resource_mut::<CameraViewportProviders>();
    viewport_providers.register_viewport_provider(camera3d_viewports_into);
    viewport_providers.register_target_validator(is_camera3d_target);

    if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
        register_camera_descriptor(registry);
        register_mesh_filter_descriptor(registry);
        register_mesh_renderer_descriptor(registry);
        register_billboard_renderer_descriptor(registry);
        register_skinned_mesh_renderer_descriptor(registry);
        register_decal_descriptor(registry);
        register_directional_light_descriptor(registry);
        register_point_light_descriptor(registry);
        register_spot_light_descriptor(registry);
    }
}

#[cfg(feature = "render3d")]
fn update_camera_aspect_system(
    frame_target: Option<Res<FrameTarget>>,
    mut cameras: Query<&mut Camera3D>,
) {
    let Some(frame_target) = frame_target else {
        return;
    };
    if frame_target.width == 0 || frame_target.height == 0 {
        return;
    }
    for camera in cameras.iter_mut() {
        if camera.target_texture != 0 {
            continue;
        }
        let aspect_ratio = camera
            .viewport
            .aspect(frame_target.width, frame_target.height);
        if let Projection::Perspective { aspect, .. } = &mut camera.projection {
            if (*aspect - aspect_ratio).abs() > f32::EPSILON {
                *aspect = aspect_ratio;
            }
        }
    }
}

#[cfg(feature = "render3d")]
fn evict_unreferenced_meshes(
    store: Option<ResMut<MeshGpuStore>>,
    buffers: Option<ResMut<BufferStore>>,
    tick: Option<ResMut<MeshGpuEvictionTick>>,
    meshes: Query<&MeshFilter>,
) {
    let Some(mut tick) = tick else {
        return;
    };
    tick.frame = tick.frame.wrapping_add(1);
    if tick.frame % tick.cadence.max(1) != 0 {
        return;
    }

    let (Some(mut store), Some(mut buffers)) = (store, buffers) else {
        return;
    };
    tick.live_ids_scratch.clear();
    for filter in meshes.iter() {
        tick.live_ids_scratch.insert(filter.mesh.id());
        for lod_mesh in &filter.lod_meshes {
            tick.live_ids_scratch.insert(lod_mesh.id());
        }
    }
    store.cleanup_stale_ids(&tick.live_ids_scratch, &mut buffers);
    tick.live_ids_scratch.clear();
}

#[cfg(all(test, feature = "render3d"))]
mod tests {
    use super::*;
    use acacia_app::SettingsProvider;
    use acacia_core::AssetId;
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;
    use acacia_node::{
        load_node, save_node, to_toml_string, NodeComponentRegistry, NodeDimension, NodePlugin,
    };
    use glam::{Vec2, Vec3};
    use uuid::Uuid;

    use crate::components::MaterialId;

    #[test]
    fn plugin_registers_render_graph() {
        let mut app = App::new();
        app.add_plugin(Render3DPlugin);
        let graph = app.world.resource::<RenderGraph>();
        assert_eq!(graph.pass_count(), 0);
        assert_eq!(graph.resource_count(), 0);
        app.world.resource::<BillboardQuadGpuMesh>();
    }

    #[test]
    fn render_core_plugin_registers_render_pipeline_settings() {
        let mut app = App::new();
        app.add_plugin(RenderCorePlugin);

        app.world.resource::<RenderPipelineSettings>();
        app.world.resource::<CameraSourceProviders>();
        assert!(app.world.get_resource::<VisibilityBitset>().is_none());
        assert!(app.world.get_resource::<SkinnedMeshGpuStore>().is_none());
        assert!(app
            .world
            .component_registry()
            .get(acacia_core::ComponentTypeId::of::<Camera3D>())
            .is_none());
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
                MeshFilter {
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
        assert!(app
            .world
            .resource::<MeshGpuEvictionTick>()
            .live_ids_scratch
            .is_empty());

        app.update();
        let tick = app.world.resource::<MeshGpuEvictionTick>();
        assert_eq!(tick.live_ids_scratch.capacity(), capacity);
        assert!(tick.live_ids_scratch.is_empty());
    }

    #[test]
    fn plugin_node_components_save_and_load_with_stable_fields() {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(Render3DPlugin);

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
            MeshFilter {
                mesh: Handle::<Mesh>::new(mesh),
                lod_meshes: Vec::new(),
            },
        );
        app.world.add_component(
            entity,
            MeshRenderer {
                material: MaterialId(material),
                enabled: false,
                sort_layer: 2,
                sort_order: 7,
                casts_shadows: false,
            },
        );
        app.world.add_component(
            entity,
            BillboardRenderer {
                material: MaterialId(material),
                enabled: true,
                size: Vec2::new(2.0, 3.0),
                sort_layer: 1,
                sort_order: 5,
            },
        );
        app.world.add_component(
            entity,
            DirectionalLight {
                color: Vec3::new(1.0, 0.95, 0.9),
                intensity: 2.0,
                enabled: true,
            },
        );
        app.world.add_component(
            entity,
            PointLight {
                color: Vec3::new(0.2, 0.4, 1.0),
                intensity: 500.0,
                range: 12.0,
                enabled: false,
            },
        );
        app.world.add_component(
            entity,
            SpotLight {
                color: Vec3::new(0.8, 0.9, 1.0),
                intensity: 700.0,
                range: 20.0,
                inner_angle: 0.2,
                outer_angle: 0.6,
                enabled: true,
            },
        );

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
        loaded_app.add_plugin(Render3DPlugin);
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
            .get_component::<MeshFilter>(loaded)
            .expect("mesh filter should load");
        assert_eq!(loaded_filter.mesh.id(), mesh);
        let loaded_renderer = loaded_app
            .world
            .get_component::<MeshRenderer>(loaded)
            .expect("mesh renderer should load");
        assert_eq!(loaded_renderer.material.0, material);
        assert!(!loaded_renderer.enabled);
        assert_eq!(loaded_renderer.sort_layer, 2);
        assert_eq!(loaded_renderer.sort_order, 7);
        assert!(!loaded_renderer.casts_shadows);
        assert!(loaded_app
            .world
            .get_component::<BillboardRenderer>(loaded)
            .is_some());
        assert!(loaded_app
            .world
            .get_component::<DirectionalLight>(loaded)
            .is_some());
        assert!(loaded_app
            .world
            .get_component::<PointLight>(loaded)
            .is_some());
        assert!(loaded_app
            .world
            .get_component::<SpotLight>(loaded)
            .is_some());
    }
}
