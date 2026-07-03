//! `TerrainRenderPlugin` — registers the three terrain render
//! features into the active `RenderPipeline` and installs the lazy
//! `TerrainRenderResources` init system.
//!
//! Mirrors `acacia-tilemap::TilemapRenderPlugin`: lives in the same
//! crate as [`TerrainPlugin`](crate::TerrainPlugin) but is a
//! distinct plugin so headless / server builds that do not
//! initialise the GPU pipeline can opt out by bundling only the data
//! plugin.
//!
//! # Ordering
//!
//! Add this plugin **after** `acacia_render::RenderGraphPlugin`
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
use acacia_render::RenderPipeline;

use crate::debug::{TerrainDebugSettings, TerrainRenderSettings};
use crate::gpu_storage::{
    allocate_terrain_gpu_storage_system, drain_terrain_gpu_release_queue_system,
    TerrainGpuStorage,
};
use crate::layer_upload::upload_terrain_layer_textures_system;
use crate::render::{TerrainDebugLodFeature, TerrainGBufferFeature, TerrainShadowFeature};
use crate::render_resources::register_lazy_init_system;
use crate::upload_system::upload_active_tiles_system;
use crate::view_buffer::{prepare_terrain_grid_meshes_system, prepare_terrain_view_uniform_system};

/// Plugin that installs terrain rendering into the engine. Split
/// from `TerrainPlugin` so headless builds (servers, CI without GPU)
/// can omit the GPU half.
pub struct TerrainRenderPlugin;

impl Plugin for TerrainRenderPlugin {
    fn build(&self, app: &mut App) {
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(TerrainGBufferFeature));
            pipeline.add_feature(Box::new(TerrainShadowFeature));
            pipeline.add_feature(Box::new(TerrainDebugLodFeature));
        } else {
            tracing::warn!(
                "TerrainRenderPlugin: RenderPipeline resource missing; terrain render features \
                 not registered. Add `RenderGraphPlugin` before `TerrainRenderPlugin`."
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
        // data-only `TerrainPlugin` never references the GPU half.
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
        // View uniform write (PreRender, last). Reads the active
        // camera's transform + projection, writes to
        // `TerrainRenderResources.view_buffer`. Must run after the
        // lazy-init system (EarlyUpdate) has built the buffer.
        app.add_exclusive_system(Phase::PreRender, prepare_terrain_view_uniform_system);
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
mod tests {
    use super::*;

    #[test]
    fn plugin_no_op_without_render_pipeline_does_not_panic() {
        let mut app = App::new();
        app.add_plugin(TerrainRenderPlugin);
        // No `RenderPipeline` was inserted — the plugin must not
        // panic, and `TerrainDebugSettings` must still be installed
        // so authoring tools can probe it.
        assert!(app.world.get_resource::<TerrainDebugSettings>().is_some());
    }

    #[test]
    fn plugin_registers_terrain_gpu_storage_component() {
        let mut app = App::new();
        app.add_plugin(TerrainRenderPlugin);
        // `allocate_terrain_gpu_storage_system` calls
        // `World::add_component::<TerrainGpuStorage>`, which panics for
        // unregistered component types; only this plugin can register it
        // because the data-only `TerrainPlugin` omits the GPU half.
        let tid = acacia_core::ComponentTypeId::of::<TerrainGpuStorage>();
        assert!(app.world.component_registry().get(tid).is_some());
    }

    #[test]
    fn plugin_registers_all_three_features_when_pipeline_present() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(TerrainRenderPlugin);
        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
        for expected in [
            "acacia::terrain_gbuffer",
            "acacia::terrain_shadow",
            "acacia::terrain_debug_lod",
        ] {
            assert!(
                ids.contains(&expected),
                "TerrainRenderPlugin failed to register {expected}; got {ids:?}",
            );
        }
        assert_eq!(pipeline.feature_count(), 3);
    }

    #[test]
    fn plugin_preserves_existing_debug_settings() {
        let mut app = App::new();
        app.add_resource(TerrainDebugSettings { lod_overlay: true });
        app.add_resource(RenderPipeline::new());
        app.add_plugin(TerrainRenderPlugin);
        // The existing resource should not be overwritten by the
        // plugin's default-insert path.
        let settings = app.world.get_resource::<TerrainDebugSettings>().unwrap();
        assert!(settings.lod_overlay);
    }

    #[test]
    fn plugin_default_debug_settings_have_lod_overlay_off() {
        // Documented release-safe default: lod_overlay = false so the
        // debug pipeline never executes by accident.
        let mut app = App::new();
        app.add_plugin(TerrainRenderPlugin);
        let settings = app.world.get_resource::<TerrainDebugSettings>().unwrap();
        assert!(!settings.lod_overlay);
    }

    #[test]
    fn plugin_installs_default_render_settings() {
        // Spec §5 / §11 defaults: triplanar off, threshold 0.5,
        // sharpness 4.0, DEBUG_LOD overlay off. `TerrainRenderPlugin`
        // is the install site so the runtime always sees a resource;
        // the draw loop's `unwrap_or_default()` is the belt-and-braces
        // fallback for tests that skip the render plugin.
        let mut app = App::new();
        app.add_plugin(TerrainRenderPlugin);
        let settings = app.world.get_resource::<TerrainRenderSettings>().unwrap();
        assert!(!settings.enable_triplanar);
        assert_eq!(settings.triplanar_threshold, 0.5);
        assert_eq!(settings.triplanar_sharpness, 4.0);
        assert!(!settings.debug_lod_overlay);
    }

    #[test]
    fn plugin_preserves_existing_render_settings() {
        // A downstream embedder may insert custom values *before*
        // adding the plugin; the plugin must not stomp them with
        // defaults. Mirrors the `lod_overlay = true` preservation
        // test for `TerrainDebugSettings`.
        let mut app = App::new();
        app.add_resource(TerrainRenderSettings {
            enable_triplanar: true,
            triplanar_threshold: 0.33,
            triplanar_sharpness: 7.0,
            debug_lod_overlay: true,
        });
        app.add_plugin(TerrainRenderPlugin);
        let settings = app.world.get_resource::<TerrainRenderSettings>().unwrap();
        assert!(settings.enable_triplanar);
        assert_eq!(settings.triplanar_threshold, 0.33);
        assert_eq!(settings.triplanar_sharpness, 7.0);
        assert!(settings.debug_lod_overlay);
    }
}
