use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, Phase, Query, Res, ResMut, Resource};
use acacia_gpu::BufferStore;
use acacia_light3d::LightPlugin3D;
use acacia_node::NodeComponentRegistry;
use acacia_render::camera::CameraViewportProviders;
use acacia_render::frame_target::FrameTarget;
use acacia_render::plugin::RenderCorePlugin;
use std::collections::HashSet;

use crate::camera3d::{
    camera3d_viewports_into, is_camera3d_target, Camera3D, CameraOverlayStack, Projection,
};
use crate::camera_serde::register_camera_descriptor;
use crate::components::{BillboardQuadGpuMesh, BillboardRenderer, MeshFilter3D, MeshRenderer3D};
use crate::decal::Decal;
use crate::gpu_mesh::MeshGpuStore;
use crate::instance_buffer::{extract_instance_buffer_system, InstanceBuffer};
use crate::lod::{lod_bridge_system, lod_select_system, LodConfig, LodCrossfade, LodIndex};
use crate::mesh_filter_serde::register_mesh_filter_descriptor;
use crate::mesh_renderer_serde::register_mesh_renderer_descriptor;
use crate::node_descriptors::{
    register_billboard_renderer_descriptor, register_decal_descriptor,
    register_skinned_mesh_renderer_descriptor,
};
use crate::skinned_mesh::{SkinnedMeshGpuStore, SkinnedMeshRenderer3D};
use crate::static_instances::{upload_static_instance_batches_system, StaticInstanceBatches};
use crate::systems::{frustum_cull_system, sync_referenced_mesh_assets};
use crate::visibility::VisibilityBitset3D;

struct MeshGpuEvictionTick {
    frame: u8,
    cadence: u8,
    live_ids_scratch: HashSet<AssetId>,
}

impl Resource for MeshGpuEvictionTick {}

impl Default for MeshGpuEvictionTick {
    fn default() -> Self {
        Self {
            frame: 0,
            cadence: 30,
            live_ids_scratch: HashSet::new(),
        }
    }
}

/// Plugin that installs the 3D render domain on top of the shared render core.
pub struct RenderPlugin3D;

impl Plugin for RenderPlugin3D {
    fn build(&self, app: &mut App) {
        // Idempotency guard. `App::add_plugin` does not deduplicate, so an
        // app assembled from more than one plugin list can add this plugin
        // twice. Resource installs below already guard themselves, but a
        // second `build` would push every PreRender system into its set again
        // and cull, LOD-select, and extract instances twice per frame.
        // `MeshGpuEvictionTick` is private to this plugin, so its presence
        // means the plugin has already run.
        if app.world.get_resource::<MeshGpuEvictionTick>().is_some() {
            return;
        }

        app.add_plugin(RenderCorePlugin);
        acacia_render::render_texture_asset::register_render_texture_assets::<crate::Camera3D>(app);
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
            "UploadStaticInstances",
            upload_static_instance_batches_system,
        );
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

fn install_render3d_domain(app: &mut App) {
    // Lights are their own dimension crate; the 3D render stack installs the
    // lighting domain rather than restating its registrations.
    app.add_plugin(LightPlugin3D);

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
    if app.world.get_resource::<VisibilityBitset3D>().is_none() {
        app.add_resource(VisibilityBitset3D::new());
    }
    if app.world.get_resource::<StaticInstanceBatches>().is_none() {
        app.add_resource(StaticInstanceBatches::new());
    }
    if app.world.get_resource::<LodConfig>().is_none() {
        app.add_resource(LodConfig::default());
    }

    app.world.register_component::<Camera3D>("Camera3D");
    app.world.register_component::<MeshFilter3D>("MeshFilter3D");
    app.world
        .register_component::<MeshRenderer3D>("MeshRenderer3D");
    app.world
        .register_component::<BillboardRenderer>("BillboardRenderer");
    app.world
        .register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    app.world.register_component::<Decal>("Decal");
    app.world.register_component::<LodIndex>("LodIndex");
    app.world.register_component::<LodCrossfade>("LodCrossfade");

    // Zones that reach a 3D camera blend their exposure into its own.
    acacia_zone::register_zone_override::<crate::ExposureOverride>(&mut app.world);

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
    }
}

fn update_camera_aspect_system(
    frame_target: Option<Res<FrameTarget>>,
    mut cameras: Query<&mut Camera3D, IncludeInactive>,
) {
    let Some(frame_target) = frame_target else {
        return;
    };
    if frame_target.width == 0 || frame_target.height == 0 {
        return;
    }
    for (_, camera) in cameras.iter_mut() {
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

fn evict_unreferenced_meshes(
    store: Option<ResMut<MeshGpuStore>>,
    buffers: Option<ResMut<BufferStore>>,
    tick: Option<ResMut<MeshGpuEvictionTick>>,
    meshes: Query<&MeshFilter3D, IncludeInactive>,
    batches: Option<Res<StaticInstanceBatches>>,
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
    for (_, filter) in meshes.iter() {
        tick.live_ids_scratch.insert(filter.mesh.id());
        for lod_mesh in &filter.lod_meshes {
            tick.live_ids_scratch.insert(lod_mesh.id());
        }
    }
    if let Some(batches) = batches {
        tick.live_ids_scratch
            .extend(batches.batches().map(|batch| batch.mesh.id()));
    }
    store.cleanup_stale_ids(&tick.live_ids_scratch, &mut buffers);
    tick.live_ids_scratch.clear();
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
