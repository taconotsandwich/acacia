use acacia_app::Plugin;
use acacia_ecs::Phase;

use crate::draw::{line_renderer_collect_draws, LineDrawLists};
use crate::line_renderer::{line_renderer_rebuild_meshes, LineRendererData};
use crate::trail_renderer::{trail_renderer_update, TrailRendererData};

/// Plugin that registers the LineRenderer3D and TrailRenderer3D components.
/// GPU drawing is registered by the rendering integration layer; this plugin
/// owns component registration, CPU mesh rebuilds, and frame-local draw command
/// collection.
pub struct LinePlugin;

impl Plugin for LinePlugin {
    fn build(&self, app: &mut acacia_app::App) {
        app.world
            .register_component::<LineRendererData>("LineRenderer3D");
        app.world
            .register_component::<TrailRendererData>("TrailRenderer3D");
        app.add_resource(LineDrawLists::new());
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
            "LineRendererCollectDraws",
            line_renderer_collect_draws,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "LineRendererRebuildMeshes",
            "LineRendererCollectDraws",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_app::App;
    use acacia_ecs::GlobalTransform3D;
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
            .register_component::<acacia_render::Camera3D>("Camera3D");
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");

        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            acacia_render::Camera3D {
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
}
