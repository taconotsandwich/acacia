use acacia_ecs::{System, World};
use glam::Vec3;

use super::*;

fn rebuild_line(
    points: &[Vec3],
    transform: Option<&GlobalTransform3D>,
    camera: Vec3,
) -> LineRendererData {
    let mut line = LineRendererData::default();
    line.set_positions(points);
    line.rebuild_mesh(transform, camera);
    line
}

#[test]
fn collect_draws_skips_empty_meshes() {
    let mut world = World::new();
    world.register_enableable_component::<LineRendererData>("LineRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    world.add_component(entity, LineRendererData::default());

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    assert!(world.resource::<LineDrawLists>().is_empty());
}

#[test]
fn collect_draws_copies_cached_mesh() {
    let mut world = World::new();
    world.register_enableable_component::<LineRendererData>("LineRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    let line = rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::Z);
    let generation = line.mesh.generation;
    world.add_component(entity, line);

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    let lists = world.resource::<LineDrawLists>();
    assert_eq!(lists.transparent.len(), 1);
    assert_eq!(lists.transparent[0].entity, entity);
    assert_eq!(lists.transparent[0].vertex_count(), 4);
    assert_eq!(lists.transparent[0].index_count(), 6);
    assert_eq!(lists.transparent[0].mesh_generation, generation);
    assert_eq!(
        lists.transparent[0].material,
        LineMaterialBinding::DefaultUnlitTransparent
    );
    assert_eq!(lists.transparent[0].sort_key.entity_index(), entity.index());
}

#[test]
fn collect_draws_skips_disabled_lines() {
    let mut world = World::new();
    world.register_enableable_component::<LineRendererData>("LineRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    let line = rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::ZERO);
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
    world.register_enableable_component::<LineRendererData>("LineRenderer3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_enableable_component::<acacia_render3d::Camera3D>("Camera3D");
    world.insert_resource(LineDrawLists::new());

    let camera = world.spawn();
    world.add_component(camera, acacia_render3d::Camera3D::default());
    world.add_component(camera, GlobalTransform3D::default());

    let near = world.spawn();
    world.add_component(near, rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::ZERO));
    world.add_component(
        near,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 1.0),
            ..Default::default()
        },
    );

    let far = world.spawn();
    world.add_component(far, rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::ZERO));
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
}

#[test]
fn collect_draws_includes_trail_meshes() {
    let mut world = World::new();
    world.register_enableable_component::<LineRendererData>("LineRenderer3D");
    world.register_enableable_component::<TrailRendererData>("TrailRenderer3D");
    world.insert_resource(LineDrawLists::new());
    let entity = world.spawn();
    let mut trail = TrailRendererData::default();
    trail.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.ring_buffer.record(Vec3::X, 1.0, 0.0);
    trail.rebuild_mesh(Vec3::Z * 5.0, Vec3::Z);
    world.add_component(entity, trail);

    let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
    system.initialize(&mut world);
    system.run(&mut world);

    let lists = world.resource::<LineDrawLists>();
    assert_eq!(lists.transparent.len(), 1);
    assert_eq!(lists.transparent[0].entity, entity);
    assert_eq!(lists.transparent[0].vertex_count(), 4);
    assert_eq!(lists.transparent[0].index_count(), 6);
}
