use super::*;
use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_render::AcaciaRenderer;
use glam::Vec3;

#[test]
fn plugin_rebuilds_dirty_line_ribbon_on_update() {
    let mut app = App::new();
    app.add_plugin(LinePlugin);

    let entity = app.world.spawn();
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    app.world.add_component(entity, line);

    app.update();

    let line = app.world.get_component::<LineRenderer>(entity).unwrap();
    assert!(!line.state.dirty);
    assert_eq!(line.state.ribbon.vertex_count(), 6);
}

#[test]
fn plugin_collects_line_draw_after_rebuild() {
    let mut app = App::new();
    app.add_plugin(LinePlugin);

    let entity = app.world.spawn();
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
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
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    app.world.add_component(entity, line);

    app.update();
    assert_eq!(app.world.resource::<LineDrawLists>().transparent.len(), 1);

    let mut line = app.world.get_component_mut::<LineRenderer>(entity).unwrap();
    line.set_point_count(0);

    app.update();

    assert!(app.world.resource::<LineDrawLists>().transparent.is_empty());
}

#[test]
fn plugin_registers_render_feature_during_pre_render() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(LinePlugin);

    app.update();

    let pipeline = app.world.resource::<AcaciaRenderer>();
    assert!(pipeline.has_feature(crate::LINE_RENDER_FEATURE_ID));
    assert!(app.world.get_resource::<LineRenderTarget>().is_some());
}

#[test]
fn plugin_builds_and_collects_trail_ribbon() {
    let mut app = App::new();
    app.add_plugin(LinePlugin);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = app.world.spawn();
    app.world.add_component(entity, TrailRenderer::default());
    app.world.add_component(entity, WorldTransform3D::default());

    app.update();
    let mut global = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
    *global = acacia_ecs::engine::world_transform_3d(Vec3::X, global.rotation().to_glam(), global.scale().to_glam());
    app.update();

    let trail = app.world.get_component::<TrailRenderer>(entity).unwrap();
    assert_eq!(trail.state.ribbon.vertex_count(), 60);
    let lists = app.world.resource::<LineDrawLists>();
    assert_eq!(lists.transparent.len(), 1);
    assert_eq!(lists.transparent[0].entity, entity);
    assert_eq!(lists.transparent[0].source, crate::LineSource::Trail);
}

/// Where the ribbon of the line on `entity` starts.
fn ribbon_start(app: &App, entity: Entity) -> Vec3 {
    let line = app.world.get_component::<LineRenderer>(entity).unwrap();
    Vec3::from(line.state.ribbon.points()[0].position)
}

#[test]
fn a_line_in_local_space_follows_its_transform_after_a_still_frame() {
    let mut app = App::new();
    app.add_plugin(LinePlugin);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = app.world.spawn();
    let line = LineRenderer::default()
        .with_positions(vec![Vector3::ZERO, Vector3::UNIT_X])
        .unwrap()
        .with_use_world_space(false);
    app.world.add_component(entity, line);
    app.world.add_component(entity, WorldTransform3D::default());
    app.update();
    app.update();
    assert_eq!(ribbon_start(&app, entity), Vec3::ZERO);

    let mut global = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
    *global = acacia_ecs::engine::world_transform_3d(Vec3::Y, global.rotation().to_glam(), global.scale().to_glam());
    app.update();

    assert_eq!(ribbon_start(&app, entity), Vec3::Y);
}

#[test]
fn a_still_line_is_not_marked_changed() {
    let mut app = App::new();
    app.add_plugin(LinePlugin);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        LineRenderer::default()
            .with_positions(vec![Vector3::ZERO, Vector3::UNIT_X])
            .unwrap(),
    );
    app.update();

    let settled = app.world.change_cursor();
    app.update();

    let read = app.world.change_read(&acacia_ecs::ChangeReader::from_cursor(settled));
    let change = app
        .world
        .component_change_by_id(entity, acacia_core::ComponentTypeId::of::<LineRenderer>(), read)
        .unwrap();
    assert!(!change.changed);
}
