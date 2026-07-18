//! Coverage for the dirty-flag optimization and incomplete-hierarchy guard
//! branches in `propagate_transforms_2d` / `propagate_children_2d` that the
//! happy-path tests above never reach.

use acacia_core::{ComponentTypeId, Entity};
use glam::Vec2;
use smallvec::SmallVec;

use crate::change_detection::{ChangeRead, ChangeReader};
use crate::hierarchy::{Children, Parent};
use crate::world::World;

use super::{GlobalTransform2D, LocalTransform2D};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

fn at(position: Vec2) -> LocalTransform2D {
    LocalTransform2D {
        position,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn global_transform_changed(world: &World, entity: Entity, read: ChangeRead) -> bool {
    let tid = ComponentTypeId::of::<GlobalTransform2D>();
    world
        .component_change_by_id(entity, tid, read)
        .is_some_and(|change| change.added || change.changed)
}

/// Parent moves while the child's `LocalTransform2D` stays clean: the
/// `parent_changed` branch must still recompute the child.
#[test]
fn parent_change_forces_clean_child_update() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();
    let g0 = *world.get_component::<GlobalTransform2D>(child).unwrap();
    assert!(approx_eq(g0.position.x, 15.0));

    // New frame: only the parent changes; the child stays clean.
    world.add_component(parent, at(Vec2::new(100.0, 0.0)));
    world.propagate_transforms_2d();

    let g1 = world.get_component::<GlobalTransform2D>(child).unwrap();
    assert!(approx_eq(g1.position.x, 105.0));
}

#[test]
fn reparent_and_detach_recompute_clean_local_transform() {
    let mut world = setup_world();
    let first = world.spawn();
    world.add_component(first, at(Vec2::new(10.0, 0.0)));
    let second = world.spawn();
    world.add_component(second, at(Vec2::new(100.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.set_parent(child, first);
    world.propagate_transforms_2d();
    assert!(approx_eq(
        world
            .get_component::<GlobalTransform2D>(child)
            .unwrap()
            .position
            .x,
        15.0
    ));

    world.set_parent(child, second);
    world.propagate_transforms_2d();
    assert!(approx_eq(
        world
            .get_component::<GlobalTransform2D>(child)
            .unwrap()
            .position
            .x,
        105.0
    ));

    world.remove_parent(child);
    world.propagate_transforms_2d();
    assert!(approx_eq(
        world
            .get_component::<GlobalTransform2D>(child)
            .unwrap()
            .position
            .x,
        5.0
    ));
}

#[test]
fn unchanged_dirty_root_does_not_rewrite_global_transforms() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    world.propagate_transforms_2d();
    let read = world.change_read(&reader);

    assert!(!global_transform_changed(&world, parent, read));
    assert!(!global_transform_changed(&world, child, read));
    assert!(approx_eq(
        world
            .get_component::<GlobalTransform2D>(child)
            .unwrap()
            .position
            .x,
        15.0,
    ));
}

/// Nothing changed since the last propagation, so a clean subtree is
/// pruned without rewriting its global transforms.
#[test]
fn clean_subtree_does_not_rewrite_global_transforms() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.propagate_transforms_2d();

    let read = world.change_read(&reader);
    assert!(!global_transform_changed(&world, parent, read));
    assert!(!global_transform_changed(&world, child, read));
}

/// A despawned child left dangling in the parent's `Children` list must be
/// skipped without panicking.
#[test]
fn dead_child_in_hierarchy_is_skipped() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    assert!(world.despawn(child));
    assert!(!world.is_alive(child));

    world.add_component(parent, at(Vec2::new(20.0, 0.0)));
    world.propagate_transforms_2d();

    let pg = world.get_component::<GlobalTransform2D>(parent).unwrap();
    assert!(approx_eq(pg.position.x, 20.0));
}

/// A child listed in `Children` but missing its `LocalTransform2D` is
/// skipped; the parent still propagates.
#[test]
fn child_without_local_transform_is_skipped() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    assert!(world.get_component::<GlobalTransform2D>(parent).is_some());
    assert!(world.get_component::<GlobalTransform2D>(child).is_none());
}

/// When a (clean) parent root has no `GlobalTransform2D` yet, a dirty child
/// hits the missing-parent-global guard and is skipped.
#[test]
fn child_skipped_when_parent_global_missing() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    // Advance the propagation reader so the parent is clean (and never
    // gets a global this pass), then change only the child.
    let cursor = world.change_cursor();
    world.transform_2d_changes.advance_to(cursor);
    world.add_component(child, at(Vec2::new(7.0, 0.0)));

    world.propagate_transforms_2d();

    assert!(world.get_component::<GlobalTransform2D>(parent).is_none());
    assert!(world.get_component::<GlobalTransform2D>(child).is_none());
}
