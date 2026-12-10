use super::*;
use acacia_app::App;
use acacia_ecs::GlobalTransform3D;
use acacia_render::RenderPipeline;
use glam::Vec3;

#[test]
fn plugin_rebuilds_dirty_line_ribbon_on_update() {
    let mut app = App::new();
    app.add_plugin(LinePlugin);

    let entity = app.world.spawn();
    let mut line = LineRendererData::default();
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    app.world.add_component(entity, line);

    app.update();

    let line = app.world.get_component::<LineRendererData>(entity).unwrap();
    assert!(!line.dirty);
    assert_eq!(line.ribbon.vertex_count(), 6);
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
    assert_eq!(lists.transparent[0].source, crate::LineSource::Line);
}

#[test]
fn plugin_clears_stale_line_draws_when_ribbon_becomes_empty() {
    let mut app = App::new();
    app.add_plugin(LinePlugin);

    let entity = app.world.spawn();
    let mut line = LineRendererData::default();
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    app.world.add_component(entity, line);

    app.update();
    assert_eq!(app.world.resource::<LineDrawLists>().transparent.len(), 1);

    let line = app.world.get_component_mut::<LineRendererData>(entity).unwrap();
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
    app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let entity = app.world.spawn();
    app.world.add_component(entity, TrailRendererData::default());
    app.world.add_component(entity, GlobalTransform3D::default());

    app.update();
    app.world
        .get_component_mut::<GlobalTransform3D>(entity)
        .unwrap()
        .position = Vec3::X;
    app.update();

    let trail = app.world.get_component::<TrailRendererData>(entity).unwrap();
    assert_eq!(trail.ribbon.vertex_count(), 60);
    let lists = app.world.resource::<LineDrawLists>();
    assert_eq!(lists.transparent.len(), 1);
    assert_eq!(lists.transparent[0].entity, entity);
    assert_eq!(lists.transparent[0].source, crate::LineSource::Trail);
}
