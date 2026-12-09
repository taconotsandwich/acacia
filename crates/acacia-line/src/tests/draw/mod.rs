use acacia_ecs::{System, World};
use glam::Vec3;

use super::*;

fn rebuild_line(points: &[Vec3], transform: Option<&GlobalTransform3D>) -> LineRendererData {
    let mut line = LineRendererData::default();
    line.set_positions(points);
    line.rebuild_ribbon(transform);
    line
}

#[test]
fn collect_draws_skips_empty_ribbons() {
    let mut world = World::new();
    world.register_component::<LineRendererData>("LineRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    world.add_component(entity, LineRendererData::default());

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    assert!(world.resource::<LineDrawLists>().is_empty());
}

#[test]
fn collect_draws_names_the_built_ribbon() {
    let mut world = World::new();
    world.register_component::<LineRendererData>("LineRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    world.add_component(entity, rebuild_line(&[Vec3::ZERO, Vec3::X], None));

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    let lists = world.resource::<LineDrawLists>();
    assert_eq!(lists.transparent.len(), 1);
    assert_eq!(lists.transparent[0].entity, entity);
    assert_eq!(lists.transparent[0].source, LineSource::Line);
    assert_eq!(
        lists.transparent[0].material,
        LineMaterialBinding::DefaultUnlitTransparent
    );
    assert_eq!(lists.transparent[0].sort_key.entity_index(), entity.index());
}

#[test]
fn collect_draws_skips_disabled_lines() {
    let mut world = World::new();
    world.register_component::<LineRendererData>("LineRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    let line = rebuild_line(&[Vec3::ZERO, Vec3::X], None);
    world.add_component(entity, line);
    world.set_component_enabled::<LineRendererData>(entity, false);

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    assert!(world.resource::<LineDrawLists>().is_empty());
}

#[test]
fn collect_draws_sorts_back_to_front() {
    let mut world = World::new();
    world.register_component::<LineRendererData>("LineRenderer3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<acacia_render3d::Camera3D>("Camera3D");
    world.insert_resource(LineDrawLists::new());

    let camera = world.spawn();
    world.add_component(camera, acacia_render3d::Camera3D::default());
    world.add_component(camera, GlobalTransform3D::default());

    let near = world.spawn();
    world.add_component(near, rebuild_line(&[Vec3::ZERO, Vec3::X], None));
    world.add_component(
        near,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 1.0),
            ..Default::default()
        },
    );

    let far = world.spawn();
    world.add_component(far, rebuild_line(&[Vec3::ZERO, Vec3::X], None));
    world.add_component(
        far,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 5.0),
            ..Default::default()
        },
    );

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    let lists = world.resource::<LineDrawLists>();
    assert_eq!(lists.transparent[0].entity, far);
    assert_eq!(lists.transparent[1].entity, near);

    // Without a transform, sorting falls back to the ribbon's own center.
    let mut world_no_transform = World::new();
    world_no_transform.register_component::<LineRendererData>("LineRenderer3D");
    world_no_transform.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world_no_transform.register_component::<acacia_render3d::Camera3D>("Camera3D");
    world_no_transform.insert_resource(LineDrawLists::new());
    let cam = world_no_transform.spawn();
    world_no_transform.add_component(cam, acacia_render3d::Camera3D::default());
    world_no_transform.add_component(cam, GlobalTransform3D::default());
    let near_world_space = world_no_transform.spawn();
    world_no_transform.add_component(
        near_world_space,
        rebuild_line(&[Vec3::new(0.0, 0.0, 2.0), Vec3::new(2.0, 0.0, 2.0)], None),
    );
    let far_world_space = world_no_transform.spawn();
    world_no_transform.add_component(
        far_world_space,
        rebuild_line(&[Vec3::new(0.0, 0.0, 6.0), Vec3::new(2.0, 0.0, 6.0)], None),
    );
    let mut system2 = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system2.initialize(&mut world_no_transform);
    system2.run(&mut world_no_transform);
    let lists2 = world_no_transform.resource::<LineDrawLists>();
    assert_eq!(lists2.transparent[0].entity, far_world_space);
    assert_eq!(lists2.transparent[1].entity, near_world_space);
}

#[test]
fn collect_draws_includes_trail_ribbons() {
    let mut world = World::new();
    world.register_component::<LineRendererData>("LineRenderer3D");
    world.register_component::<TrailRendererData>("TrailRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    let mut trail = TrailRendererData::default();
    trail.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.ring_buffer.record(Vec3::X, 1.0, 0.0);
    trail.rebuild_ribbon(Vec3::Z);
    world.add_component(entity, trail);

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    let lists = world.resource::<LineDrawLists>();
    assert_eq!(lists.transparent.len(), 1);
    assert_eq!(lists.transparent[0].entity, entity);
    assert_eq!(lists.transparent[0].source, LineSource::Trail);
}
