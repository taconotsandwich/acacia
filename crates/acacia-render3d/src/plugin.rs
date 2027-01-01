use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, Phase, Query, Res, ResMut, Resource};
use acacia_gpu::{BufferStore, RuntimeRenderTextureRegistry};
use acacia_light3d::LightPlugin3D;
use acacia_node::NodeComponentRegistry;
use acacia_render::camera::CameraViewportProviders;
use acacia_render::frame_target::FrameTarget;
use acacia_render::plugin::RenderCorePlugin;
use acacia_render::render_texture_asset::{
    AssetTargets, CameraTargetTexture, PREPARE_CAMERA_TARGETS_SET, resolve_camera_target_from,
};
use acacia_render::{CameraRenderers, CameraSourceKind};
use std::collections::HashSet;

use crate::camera_serde::register_camera_descriptor;
use crate::camera3d::{Camera3D, CameraOverlayStack, ProjectionType, camera_3d_viewports_into, is_camera_3d_target};
use crate::components::{BillboardQuadGpuMesh, BillboardRenderer, MeshFilter, MeshRenderer};
use crate::decal::Decal;
use crate::gpu_mesh::MeshGpuStore;
use crate::instance_buffer::InstanceBuffer;
use crate::instance_table::{install_instance_table, sync_instance_table};
use crate::instanced_mesh::{
    InstancedMeshRenderer, install_instanced_mesh_sync, register_instanced_mesh_renderer_descriptor,
    sync_instanced_mesh_renderers_system,
};
use crate::lod::{LodConfig, LodCrossfade, LodIndex, lod_bridge_system, lod_select_system};
use crate::mesh_filter_serde::register_mesh_filter_descriptor;
use crate::mesh_pool::MeshPool;
use crate::mesh_renderer_serde::register_mesh_renderer_descriptor;
use crate::node_descriptors::{
    register_billboard_renderer_descriptor, register_decal_descriptor, register_skinned_mesh_renderer_descriptor,
};
use crate::runtime_mesh::{RuntimeMeshHandle, RuntimeMeshRegistry};
use crate::skinned_mesh::{SkinnedMeshGpuStore, SkinnedMeshRenderer};
use crate::static_instances::{StaticInstanceBatches, upload_static_instance_batches_system};
use crate::systems::{cull_3d_entities, frustum_cull_system, sync_referenced_mesh_assets};
use crate::visibility::VisibilityBitset3D;

struct MeshGpuEvictionTick {
    frame: u8,
    cadence: u8,
    live_ids_scratch: HashSet<AssetId>,
    live_runtime_scratch: HashSet<RuntimeMeshHandle>,
}

impl Resource for MeshGpuEvictionTick {}

impl Default for MeshGpuEvictionTick {
    fn default() -> Self {
        Self {
            frame: 0,
            cadence: 30,
            live_ids_scratch: HashSet::new(),
            live_runtime_scratch: HashSet::new(),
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
        // and cull, LOD-select, and sync instances twice per frame.
        // `MeshGpuEvictionTick` is private to this plugin, so its presence
        // means the plugin has already run.
        if app.world.get_resource::<MeshGpuEvictionTick>().is_some() {
            return;
        }

        app.add_plugin(RenderCorePlugin);
        acacia_render::render_texture_asset::register_render_texture_assets::<crate::Camera3D>(app);
        install_render3d_domain(app);
        app.schedule
            .add_system_to_set(Phase::PreRender, "SyncMeshAssets", sync_referenced_mesh_assets);
        app.schedule
            .add_system_to_set(Phase::PreRender, "FrustumCull", frustum_cull_system);
        app.schedule
            .add_system_to_set(Phase::PreRender, "LodBridge", lod_bridge_system);
        app.schedule
            .add_system_to_set(Phase::PreRender, "LodSelect", lod_select_system);
        app.schedule
            .add_system_to_set(Phase::PreRender, "UpdateCameraAspect", update_camera_aspect_system);
        app.schedule
            .add_system_to_set(Phase::PreRender, "EvictMeshGpu", evict_unreferenced_meshes);
        app.schedule
            .add_exclusive_system_to_set(Phase::PreRender, "SyncInstanceTable", sync_instance_table);
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "SyncInstancedMeshes",
            sync_instanced_mesh_renderers_system,
        );
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "UploadStaticInstances",
            upload_static_instance_batches_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, PREPARE_CAMERA_TARGETS_SET, "UpdateCameraAspect");
        app.schedule
            .configure_set_order(Phase::PreRender, PREPARE_CAMERA_TARGETS_SET, "FrustumCull");
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "FrustumCull");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareZones", "FrustumCull");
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
        // Records carry the selected LOD, and static batches write into the
        // slots the sync leaves free.
        app.schedule
            .configure_set_order(Phase::PreRender, "LodSelect", "SyncInstanceTable");
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncMeshAssets", "SyncInstancedMeshes");
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "SyncInstancedMeshes");
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncInstanceTable", "SyncInstancedMeshes");
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncInstancedMeshes", "UploadStaticInstances");
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncInstanceTable", "UploadStaticInstances");
        // Writes held for a material are judged once the stores hold it, and
        // the draw lists see the sets the bind leaves.
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "BindMaterialOverrides",
            crate::engine::bind_material_overrides,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncMaterialAssets", "BindMaterialOverrides");
        app.schedule
            .configure_set_order(Phase::PreRender, "BindMaterialOverrides", "CollectDrawLists");
        app.schedule.add_system_to_set(
            Phase::PostRender,
            "RuntimeMeshRelease",
            destroy_dropped_runtime_meshes_system,
        );

        #[cfg(feature = "navigation-3d")]
        {
            crate::navigation::register_components(&mut app.world);
            app.schedule.add_exclusive_system_to_set(
                Phase::PreRender,
                crate::navigation::GENERATE_RENDER3D_NAVIGATION_SET,
                crate::navigation::mesh_filter_navigation_sources_system,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                "SyncMeshAssets",
                crate::navigation::GENERATE_RENDER3D_NAVIGATION_SET,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                crate::navigation::GENERATE_RENDER3D_NAVIGATION_SET,
                acacia_navigation3d::engine::CHECK_EMPTY_NAV_SURFACES_3D_SET,
            );
        }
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
    if app.world.get_resource::<MeshPool>().is_none() {
        app.add_resource(MeshPool::new());
    }
    if app.world.get_resource::<RuntimeMeshRegistry>().is_none() {
        app.add_resource(RuntimeMeshRegistry::new());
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
    install_instance_table(&mut app.world);
    if app.world.get_resource::<LodConfig>().is_none() {
        app.add_resource(LodConfig::default());
    }

    app.world.register_component::<Camera3D>("Camera3D");
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    app.world
        .register_component::<InstancedMeshRenderer>("InstancedMeshRenderer");
    install_instanced_mesh_sync(&mut app.world);
    app.world.register_component::<BillboardRenderer>("BillboardRenderer");
    app.world
        .register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    app.world.register_component::<Decal>("Decal");
    crate::engine::install_material_overrides(&mut app.world);
    app.world.register_component::<LodIndex>("LodIndex");
    app.world.register_component::<LodCrossfade>("LodCrossfade");

    // Zones that reach a 3D camera blend their exposure into its own.
    crate::zone_overrides::ZoneOverrides::register(&mut app.world);

    let mut viewport_providers = app.world.resource_mut::<CameraViewportProviders>();
    viewport_providers.register_viewport_provider(camera_3d_viewports_into);
    viewport_providers.register_target_validator(is_camera_3d_target);
    viewport_providers.register_window_main_camera_provider(
        CameraSourceKind::Camera3D,
        crate::camera_selection3d::window_main_camera_3d,
    );

    if app.world.get_resource::<CameraRenderers>().is_none() {
        app.add_resource(CameraRenderers::default());
    }
    app.world
        .resource_mut::<CameraRenderers>()
        .register_kind_culler(CameraSourceKind::Camera3D, cull_3d_entities);

    if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
        register_camera_descriptor(&mut registry);
        register_mesh_filter_descriptor(&mut registry);
        register_mesh_renderer_descriptor(&mut registry);
        register_instanced_mesh_renderer_descriptor(&mut registry);
        register_billboard_renderer_descriptor(&mut registry);
        register_skinned_mesh_renderer_descriptor(&mut registry);
        register_decal_descriptor(&mut registry);
    }
}

fn update_camera_aspect_system(
    frame_target: Option<Res<FrameTarget>>,
    asset_targets: Option<Res<AssetTargets>>,
    runtime_render_textures: Option<Res<RuntimeRenderTextureRegistry>>,
    mut cameras: Query<&mut Camera3D, IncludeInactive>,
) {
    let Some(frame_target) = frame_target else {
        return;
    };
    if frame_target.width == 0 || frame_target.height == 0 {
        return;
    }
    for (_, mut camera) in cameras.iter_mut() {
        if resolve_camera_target_from(
            camera.target_texture,
            asset_targets.as_deref(),
            runtime_render_textures.as_deref(),
        ) != CameraTargetTexture::Frame
        {
            continue;
        }
        let aspect_ratio =
            acacia_render::engine::viewport_aspect(camera.viewport, frame_target.width, frame_target.height);
        if let ProjectionType::Perspective { aspect } = camera.projection_type
            && (aspect - aspect_ratio).abs() > f32::EPSILON
        {
            camera.projection_type = ProjectionType::Perspective { aspect: aspect_ratio };
        }
    }
}

pub(crate) fn destroy_dropped_runtime_meshes_system(
    runtime_meshes: Option<ResMut<RuntimeMeshRegistry>>,
    mesh_gpu_store: Option<ResMut<MeshGpuStore>>,
    buffers: Option<ResMut<BufferStore>>,
) {
    let Some(mut runtime_meshes) = runtime_meshes else {
        return;
    };
    let dropped = runtime_meshes.dropped_handles().take();
    if dropped.is_empty() {
        return;
    }
    let mut mesh_gpu_store = mesh_gpu_store;
    let mut buffers = buffers;
    for handle in dropped {
        runtime_meshes.destroy(handle);
        if let (Some(store), Some(buffers)) = (mesh_gpu_store.as_deref_mut(), buffers.as_deref_mut()) {
            store.remove_runtime(handle, buffers);
        }
    }
}

fn evict_unreferenced_meshes(
    store: Option<ResMut<MeshGpuStore>>,
    buffers: Option<ResMut<BufferStore>>,
    runtime_meshes: Option<Res<RuntimeMeshRegistry>>,
    tick: Option<ResMut<MeshGpuEvictionTick>>,
    meshes: Query<&MeshFilter, IncludeInactive>,
    instanced_meshes: Query<&InstancedMeshRenderer, IncludeInactive>,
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
    tick.live_runtime_scratch.clear();
    for (_, filter) in meshes.iter() {
        if let Some(handle) = filter.runtime_mesh {
            if runtime_meshes
                .as_deref()
                .is_none_or(|registry| registry.get(handle).is_some())
            {
                tick.live_runtime_scratch.insert(handle);
            }
            continue;
        }
        tick.live_ids_scratch.insert(filter.mesh.id());
        for lod_mesh in &filter.lod_meshes {
            tick.live_ids_scratch.insert(lod_mesh.id());
        }
    }
    for (_, renderer) in instanced_meshes.iter() {
        if let Some(handle) = renderer.runtime_mesh {
            if runtime_meshes
                .as_deref()
                .is_none_or(|registry| registry.get(handle).is_some())
            {
                tick.live_runtime_scratch.insert(handle);
            }
            continue;
        }
        tick.live_ids_scratch.insert(renderer.mesh.id());
    }
    if let Some(batches) = batches {
        for batch in batches.batches() {
            if let Some(handle) = batch.runtime_mesh {
                if runtime_meshes
                    .as_deref()
                    .is_none_or(|registry| registry.get(handle).is_some())
                {
                    tick.live_runtime_scratch.insert(handle);
                }
            } else {
                tick.live_ids_scratch.insert(batch.mesh.id());
            }
        }
    }
    store.cleanup_stale_ids(&tick.live_ids_scratch, &mut buffers);
    store.cleanup_stale_runtime(&tick.live_runtime_scratch, &mut buffers);
    tick.live_ids_scratch.clear();
    tick.live_runtime_scratch.clear();
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
