use acacia_app::Plugin;
use acacia_ecs::Phase;

use crate::draw::{line_renderer_collect_draws, LineDrawLists};
use crate::gpu::{prepare_line_gpu_resources, LineRenderTarget};
use crate::line_renderer::{line_renderer_rebuild_meshes, LineRendererData};
use crate::render_feature::ensure_line_render_feature;
use crate::trail_renderer::{
    trail_renderer_clear_deactivated, trail_renderer_rebuild_meshes, trail_renderer_update,
    TrailRendererData,
};

/// Plugin that registers line and trail components, mesh preparation, and the
/// transparent ribbon render feature.
pub struct LinePlugin;

impl Plugin for LinePlugin {
    fn build(&self, app: &mut acacia_app::App) {
        app.world
            .register_enableable_component::<LineRendererData>("LineRenderer3D");
        app.world
            .register_enableable_component::<TrailRendererData>("TrailRenderer3D");
        app.add_resource(LineDrawLists::new());
        if app.world.get_resource::<LineRenderTarget>().is_none() {
            app.add_resource(LineRenderTarget::default());
        }
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "LineRendererRebuildMeshes",
            line_renderer_rebuild_meshes,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "TrailRendererClearDeactivated",
            trail_renderer_clear_deactivated,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "TrailRendererUpdate",
            trail_renderer_update,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "TrailRendererRebuildMeshes",
            trail_renderer_rebuild_meshes,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "LineRendererCollectDraws",
            line_renderer_collect_draws,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "LineRendererRebuildMeshes",
            "LineRendererCollectDraws",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "TrailRendererClearDeactivated",
            "TrailRendererUpdate",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "TrailRendererUpdate",
            "TrailRendererRebuildMeshes",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "TrailRendererRebuildMeshes",
            "LineRendererCollectDraws",
        );
        app.add_exclusive_system(Phase::PreRender, ensure_line_render_feature);
        app.add_exclusive_system(Phase::PreRender, prepare_line_gpu_resources);
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
