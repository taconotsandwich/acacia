use acacia_app::Plugin;
use acacia_ecs::Phase;

use crate::draw::{line_renderer_collect_draws, LineDrawLists};
use crate::gpu::{prepare_line_gpu_resources, LineRenderTarget};
use crate::line_renderer::{line_renderer_rebuild_meshes, LineRendererData};
use crate::render_feature::ensure_line_render_feature;
use crate::trail_renderer::{
    trail_renderer_rebuild_meshes, trail_renderer_update, TrailRendererData,
};

/// Plugin that registers line and trail components, mesh preparation, and the
/// transparent ribbon render feature.
pub struct LinePlugin;

impl Plugin for LinePlugin {
    fn build(&self, app: &mut acacia_app::App) {
        app.world
            .register_component::<LineRendererData>("LineRenderer3D");
        app.world
            .register_component::<TrailRendererData>("TrailRenderer3D");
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
mod tests {
    use super::*;
    use acacia_app::App;
    use acacia_ecs::GlobalTransform3D;
    use acacia_render::RenderPipeline;
    use glam::Vec3;

    #[test]
    fn plugin_rebuilds_dirty_line_mesh_on_update() {
        let mut app = App::new();
        app.add_plugin(LinePlugin);

        let entity = app.world.spawn();
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        app.world.add_component(entity, line);

        app.update();

        let line = app.world.get_component::<LineRendererData>(entity).unwrap();
        assert!(!line.dirty);
        assert_eq!(line.mesh.vertices.len(), 4);
        assert_eq!(line.mesh.indices.len(), 6);
    }

    #[test]
    fn plugin_rebuild_uses_active_camera_position() {
        let mut app = App::new();
        app.add_plugin(LinePlugin);
        app.world
            .register_component::<acacia_render3d::Camera3D>("Camera3D");
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");

        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            acacia_render3d::Camera3D {
                priority: 10,
                ..Default::default()
            },
        );
        app.world.add_component(
            camera,
            GlobalTransform3D {
                position: Vec3::new(0.0, 5.0, 0.0),
                ..Default::default()
            },
        );

        let entity = app.world.spawn();
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        app.world.add_component(entity, line);

        app.update();

        let line = app.world.get_component::<LineRendererData>(entity).unwrap();
        let first = Vec3::from(line.mesh.vertices[0].position);
        assert!(
            first.z.abs() > 0.0,
            "expected camera-facing mesh normal from active camera, got {first:?}"
        );
    }

    #[test]
    fn plugin_collects_line_draw_after_rebuild() {
        let mut app = App::new();
        app.add_plugin(LinePlugin);

        let entity = app.world.spawn();
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        app.world.add_component(entity, line);

        app.update();

        let lists = app.world.resource::<LineDrawLists>();
        assert_eq!(lists.transparent.len(), 1);
        assert_eq!(lists.transparent[0].entity, entity);
        assert_eq!(lists.transparent[0].vertex_count(), 4);
        assert_eq!(lists.transparent[0].index_count(), 6);
    }

    #[test]
    fn plugin_clears_stale_line_draws_when_mesh_becomes_empty() {
        let mut app = App::new();
        app.add_plugin(LinePlugin);

        let entity = app.world.spawn();
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        app.world.add_component(entity, line);

        app.update();
        assert_eq!(app.world.resource::<LineDrawLists>().transparent.len(), 1);

        let line = app
            .world
            .get_component_mut::<LineRendererData>(entity)
            .unwrap();
        line.set_point_count(0);

        app.update();

        assert!(app.world.resource::<LineDrawLists>().transparent.is_empty());
    }

    #[test]
    fn plugin_registers_render_feature_during_pre_render() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(LinePlugin);

        app.update();

        let pipeline = app.world.resource::<RenderPipeline>();
        assert!(pipeline.has_feature(crate::LINE_RENDER_FEATURE_ID));
        assert!(app.world.get_resource::<LineRenderTarget>().is_some());
    }

    #[test]
    fn plugin_builds_and_collects_trail_ribbon() {
        let mut app = App::new();
        app.add_plugin(LinePlugin);
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        let entity = app.world.spawn();
        app.world
            .add_component(entity, TrailRendererData::default());
        app.world
            .add_component(entity, GlobalTransform3D::default());

        app.update();
        app.world
            .get_component_mut::<GlobalTransform3D>(entity)
            .unwrap()
            .position = Vec3::X;
        app.update();

        let trail = app
            .world
            .get_component::<TrailRendererData>(entity)
            .unwrap();
        assert_eq!(trail.mesh.vertices.len(), 22);
        assert_eq!(trail.mesh.indices.len(), 60);
        let lists = app.world.resource::<LineDrawLists>();
        assert_eq!(lists.transparent.len(), 1);
        assert_eq!(lists.transparent[0].entity, entity);
    }
}
