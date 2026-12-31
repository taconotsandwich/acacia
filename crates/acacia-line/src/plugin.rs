use acacia_app::Plugin;
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;
use acacia_render::RenderOutputPreparers;

use crate::draw::{LineDrawLists, line_renderer_collect_draws};
use crate::gpu::{LineRenderTarget, prepare_line_gpu_resources, prepare_line_output_view};
use crate::line_renderer::{LineRenderer, line_renderer_rebuild_meshes};
use crate::node_descriptors::{register_line_renderer_descriptor, register_trail_renderer_descriptor};
use crate::render_feature::{LINE_RENDER_FEATURE_ID, ensure_line_render_feature};
use crate::trail_renderer::{
    TrailRenderer, trail_renderer_clear_deactivated, trail_renderer_rebuild_meshes, trail_renderer_update,
};

/// Plugin that registers line and trail components, their node descriptors
/// when the world has a [`NodeComponentRegistry`], ribbon preparation, and
/// the transparent ribbon render feature.
pub struct LinePlugin;

impl Plugin for LinePlugin {
    fn build(&self, app: &mut acacia_app::App) {
        app.world.register_component::<LineRenderer>("LineRenderer");
        app.world.register_component::<TrailRenderer>("TrailRenderer");
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_line_renderer_descriptor(&mut registry);
            register_trail_renderer_descriptor(&mut registry);
        }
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
        app.schedule
            .add_system_to_set(Phase::PreRender, "TrailRendererUpdate", trail_renderer_update);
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
        app.schedule
            .configure_set_order(Phase::PreRender, "TrailRendererClearDeactivated", "TrailRendererUpdate");
        app.schedule
            .configure_set_order(Phase::PreRender, "TrailRendererUpdate", "TrailRendererRebuildMeshes");
        app.schedule.configure_set_order(
            Phase::PreRender,
            "TrailRendererRebuildMeshes",
            "LineRendererCollectDraws",
        );
        app.add_exclusive_system(Phase::PreRender, ensure_line_render_feature);
        app.add_exclusive_system(Phase::PreRender, prepare_line_gpu_resources);
        let mut preparers = app.world.remove_resource::<RenderOutputPreparers>().unwrap_or_default();
        preparers.register(&[LINE_RENDER_FEATURE_ID], prepare_line_output_view);
        app.world.insert_resource(preparers);
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
