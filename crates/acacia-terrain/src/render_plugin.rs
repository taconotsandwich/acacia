//! `TerrainRenderPlugin3D` — registers the three terrain render
//! features into the active `RenderPipeline` and installs the lazy
//! `TerrainRenderResources` init system.
//!
//! Mirrors `acacia-tilemap::TilemapRenderPlugin`: lives in the same
//! crate as [`TerrainPlugin3D`](crate::TerrainPlugin3D) but is a
//! distinct plugin so headless / server builds that do not
//! initialise the GPU pipeline can opt out by bundling only the data
//! plugin.
//!
//! # Ordering
//!
//! Add this plugin **after** `acacia_material::UnlitPlugin`
//! (which creates the `RenderPipeline` resource) and `acacia_gpu::GpuPlugin`
//! (which creates `GpuDevice`). If either resource is missing the
//! plugin logs a warning and proceeds without crashing — the
//! lazy-init system will still run but produce no work.
//!
//! `TerrainDebugSettings` is inserted as a `Resource` defaulted to
//! `lod_overlay = false` so the debug feature never executes unless
//! the editor explicitly toggles it on.
//!
//! `TerrainRenderSettings` is inserted alongside, defaulted to
//! production-safe values (triplanar off, DEBUG_LOD overlay off,
//! spec thresholds). Scripts / the editor toggle the shader variants
//! by overwriting this resource at runtime.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_render::config::insert_feature_in_canonical_order;
use acacia_render::{RenderOutputPreparers, RenderPipeline};

use crate::debug::{TerrainDebugSettings, TerrainRenderSettings};
use crate::gpu_storage::{
    allocate_terrain_gpu_storage_system, drain_terrain_gpu_release_queue_system, TerrainGpuStorage,
};
use crate::layer_upload::upload_terrain_layer_textures_system;
use crate::render::{TerrainDebugLodFeature, TerrainGBufferFeature, TerrainShadowFeature};
use crate::render_resources::register_lazy_init_system;
use crate::upload_system::upload_active_tiles_system;
use crate::view_buffer::{prepare_terrain_grid_meshes_system, prepare_terrain_view_uniform_system};

/// Plugin that installs terrain rendering into the engine. Split
/// from `TerrainPlugin3D` so headless builds (servers, CI without GPU)
/// can omit the GPU half.
pub struct TerrainRenderPlugin3D;

impl Plugin for TerrainRenderPlugin3D {
    fn build(&self, app: &mut App) {
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            insert_feature_in_canonical_order(
                pipeline,
                Box::new(crate::forward::TerrainForwardFeature),
            );
            // Among the passes that write the G-buffer, before the ones that
            // read it.
            insert_feature_in_canonical_order(pipeline, Box::new(TerrainGBufferFeature));
            insert_feature_in_canonical_order(pipeline, Box::new(TerrainShadowFeature));
            pipeline.add_feature(Box::new(TerrainDebugLodFeature));
        } else {
            tracing::warn!(
                "TerrainRenderPlugin3D: RenderPipeline resource missing; terrain render features \
                 not registered. Add `UnlitPlugin` before `TerrainRenderPlugin3D`."
            );
        }
        if app.world.get_resource::<TerrainDebugSettings>().is_none() {
            app.add_resource(TerrainDebugSettings::default());
        }
        // `TerrainRenderSettings` carries the runtime knobs for the
        // triplanar + inline DEBUG_LOD shader variants (spec §5 / §11).
        // Defaulted to production-safe values (everything off,
        // spec-default thresholds). Scripts / the editor overwrite
        // this resource at runtime to flip the shader paths on.
        if app.world.get_resource::<TerrainRenderSettings>().is_none() {
            app.add_resource(TerrainRenderSettings::default());
        }
        // `allocate_terrain_gpu_storage_system` attaches this to every
        // terrain entity; registration must happen here because the
        // data-only `TerrainPlugin3D` never references the GPU half.
        app.world
            .register_component::<TerrainGpuStorage>("TerrainGpuStorage");
        // Lazy GPU pipeline init (EarlyUpdate). Safe no-ops without
        // `GpuDevice` / `RenderTargetSettings`.
        register_lazy_init_system(app);
        // Drain the deferred GPU-slot release queue (see
        // `TerrainGpuReleaseQueue` docs) before allocation runs, so a
        // tile evicted this frame frees its slot before any new tile
        // tries to claim one.
        app.add_exclusive_system(Phase::PreRender, drain_terrain_gpu_release_queue_system);
        // Per-terrain texture-array allocation (PreRender, after
        // streaming has loaded the asset and before per-tile
        // uploads run).
        app.add_exclusive_system(Phase::PreRender, allocate_terrain_gpu_storage_system);
        // Tile heightmap/splatmap upload (PreRender, after the
        // allocation system has built the per-terrain storage).
        // Scheduler runs exclusive systems in registration order
        // within a phase so allocation completes first.
        app.add_exclusive_system(Phase::PreRender, upload_active_tiles_system);
        // Layer texture upload (PreRender, after allocation). One
        // upload per (layer, channel) on first frame; cached
        // thereafter via the per-slot UUID bookkeeping on
        // `TerrainGpuStorage`.
        app.add_exclusive_system(Phase::PreRender, upload_terrain_layer_textures_system);
        let mut preparers = app
            .world
            .remove_resource::<RenderOutputPreparers>()
            .unwrap_or_default();
        preparers.register(
            &[
                "acacia::terrain_forward",
                "acacia::terrain_gbuffer",
                "acacia::terrain_debug_lod",
            ],
            prepare_terrain_view_uniform_system,
        );
        app.world.insert_resource(preparers);
        // Grid-mesh cache population (PreRender). Ensures the
        // shared index buffer for every spawned terrain's base
        // resolution is allocated *before* the render-graph
        // execute closures fire (which can only borrow the world
        // immutably and therefore cannot grow the cache).
        app.add_exclusive_system(Phase::PreRender, prepare_terrain_grid_meshes_system);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/render_plugin/mod.rs"]
mod tests;
