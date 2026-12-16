//! `TerrainRenderPlugin3D` — registers the three terrain render
//! features into the active `AcaciaRenderPipeline` and installs the lazy
//! `TerrainRenderResources` init system.
//!
//! Mirrors `acacia-tilemap::TilemapRenderPlugin2D`: lives in the same
//! crate as [`TerrainPlugin3D`](crate::TerrainPlugin3D) but is a
//! distinct plugin so headless / server builds that do not
//! initialise the GPU pipeline can opt out by bundling only the data
//! plugin.
//!
//! # Ordering
//!
//! Add this plugin **after** `acacia_material::UnlitPlugin`
//! (which creates the `AcaciaRenderPipeline` resource) and `acacia_gpu::GpuPlugin`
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
//! default thresholds). Scripts / the editor toggle the shader variants
//! by overwriting this resource at runtime.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_render::config::insert_feature_in_canonical_order;
use acacia_render::{AcaciaRenderPipeline, RenderOutputPreparers};

use crate::debug::{TerrainDebugSettings, TerrainRenderSettings};
use crate::gpu_storage::{
    TerrainGpuStorage, allocate_terrain_gpu_storage_system, drain_terrain_gpu_release_queue_system,
};
use crate::layer_upload::upload_terrain_layer_textures_system;
use crate::render::{AcaciaTerrainDebugLodFeature, AcaciaTerrainGBufferFeature, AcaciaTerrainShadowFeature};
use crate::render_resources::register_lazy_init_system;
use crate::upload_system::upload_active_tiles_system;
use crate::view_buffer::{prepare_terrain_grid_meshes_system, prepare_terrain_view_uniform_system};

/// Plugin that installs terrain rendering into the engine. Split
/// from `TerrainPlugin3D` so headless builds (servers, CI without GPU)
/// can omit the GPU half.
pub struct TerrainRenderPlugin3D;

impl Plugin for TerrainRenderPlugin3D {
    fn build(&self, app: &mut App) {
        if let Some(pipeline) = app.world.get_resource_mut::<AcaciaRenderPipeline>() {
            insert_feature_in_canonical_order(pipeline, Box::new(crate::forward::AcaciaTerrainForwardFeature));
            // Among the passes that write the G-buffer, before the ones that
            // read it.
            insert_feature_in_canonical_order(pipeline, Box::new(AcaciaTerrainGBufferFeature));
            insert_feature_in_canonical_order(pipeline, Box::new(AcaciaTerrainShadowFeature));
            pipeline.add_feature(Box::new(AcaciaTerrainDebugLodFeature));
        } else {
            tracing::warn!(
                "TerrainRenderPlugin3D: AcaciaRenderPipeline resource missing; terrain render features \
                 not registered. Add `UnlitPlugin` before `TerrainRenderPlugin3D`."
            );
        }
        if app.world.get_resource::<TerrainDebugSettings>().is_none() {
            app.add_resource(TerrainDebugSettings::default());
        }
        // `TerrainRenderSettings` carries the runtime knobs for the
        // triplanar + inline DEBUG_LOD shader variants.
        // Defaulted to production-safe values (everything off,
        // default thresholds). Scripts / the editor overwrite
        // this resource at runtime to flip the shader paths on.
        if app.world.get_resource::<TerrainRenderSettings>().is_none() {
            app.add_resource(TerrainRenderSettings::default());
        }
        // `allocate_terrain_gpu_storage_system` attaches this to every
        // terrain entity; registration must happen here because the
        // data-only `TerrainPlugin3D` never references the GPU half.
        app.world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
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
        let mut preparers = app.world.remove_resource::<RenderOutputPreparers>().unwrap_or_default();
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
