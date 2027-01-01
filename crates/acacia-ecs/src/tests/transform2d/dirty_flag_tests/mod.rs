//! Coverage for the dirty-flag optimization and incomplete-hierarchy guard
//! branches in `propagate_transforms_2d` / `propagate_children_2d` that the
//! happy-path tests above never reach.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{ComponentTypeId, Entity, Vector2};
use glam::Vec2;
use smallvec::SmallVec;

use crate::change_detection::{ChangeRead, ChangeReader};
use crate::hierarchy::{Children, Parent};
use crate::world::World;

use super::{Transform2D, WorldTransform2D};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

fn at(position: Vec2) -> Transform2D {
    Transform2D {
        position: position.to_script(),
        rotation: 0.0,
        scale: Vector2::ONE,
    }
}

fn global_transform_changed(world: &World, entity: Entity, read: ChangeRead) -> bool {
    let tid = ComponentTypeId::of::<WorldTransform2D>();
    world
        .component_change_by_id(entity, tid, read)
        .is_some_and(|change| change.added || change.changed)
}

/// Parent moves while the child's `Transform2D` stays clean: the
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
    let g0 = *world.get_component::<WorldTransform2D>(child).unwrap();
    assert!(approx_eq(g0.position.x, 15.0));

    // New frame: only the parent changes; the child stays clean.
    world.add_component(parent, at(Vec2::new(100.0, 0.0)));
    world.propagate_transforms_2d();

    let g1 = world.get_component::<WorldTransform2D>(child).unwrap();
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
        world.get_component::<WorldTransform2D>(child).unwrap().position.x,
        15.0
    ));

    world.set_parent(child, second);
    world.propagate_transforms_2d();
    assert!(approx_eq(
        world.get_component::<WorldTransform2D>(child).unwrap().position.x,
        105.0
    ));

    world.remove_parent(child);
    world.propagate_transforms_2d();
    assert!(approx_eq(
        world.get_component::<WorldTransform2D>(child).unwrap().position.x,
        5.0
    ));
}

#[test]
fn a_child_whose_parent_is_despawned_is_placed_by_its_own_transform() {
    let mut world = setup_world();
    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.set_parent(child, parent);
    world.propagate_transforms_2d();
    assert!(approx_eq(
        world.get_component::<WorldTransform2D>(child).unwrap().position.x,
        15.0
    ));

    assert!(world.despawn(parent));
    world.propagate_transforms_2d();
    assert!(approx_eq(
        world.get_component::<WorldTransform2D>(child).unwrap().position.x,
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
        world.get_component::<WorldTransform2D>(child).unwrap().position.x,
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

    let pg = world.get_component::<WorldTransform2D>(parent).unwrap();
    assert!(approx_eq(pg.position.x, 20.0));
}

/// A child listed in `Children` but missing its `Transform2D` is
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

    assert!(world.get_component::<WorldTransform2D>(parent).is_some());
    assert!(world.get_component::<WorldTransform2D>(child).is_none());
}

/// When a (clean) parent root has no `WorldTransform2D` yet, a dirty child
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

    assert!(world.get_component::<WorldTransform2D>(parent).is_none());
    assert!(world.get_component::<WorldTransform2D>(child).is_none());
}

/// A parent without a `Transform2D` (a general node) leaves its child a
/// transform root: the child's subtree propagates from the child's own local,
/// and moving it under a 2D parent and back recomputes it each time.
#[test]
fn child_of_a_transformless_parent_is_a_root() {
    let mut world = setup_world();
    let general = world.spawn();
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(3.0, 4.0)));
    let grandchild = world.spawn();
    world.add_component(grandchild, at(Vec2::new(1.0, 0.0)));
    world.set_parent(child, general);
    world.set_parent(grandchild, child);
    let parent_2d = world.spawn();
    world.add_component(parent_2d, at(Vec2::new(10.0, 0.0)));
    let assert_at = |world: &World, entity: Entity, expected: Vec2| {
        let global = world
            .get_component::<WorldTransform2D>(entity)
            .expect("propagated global transform");
        assert!(
            global.position.to_glam().abs_diff_eq(expected, 1e-5),
            "{:?} != {expected:?}",
            global.position
        );
    };

    world.propagate_transforms_2d();
    assert!(world.get_component::<WorldTransform2D>(general).is_none());
    assert_at(&world, child, Vec2::new(3.0, 4.0));
    assert_at(&world, grandchild, Vec2::new(4.0, 4.0));

    world.set_parent(child, parent_2d);
    world.propagate_transforms_2d();
    assert_at(&world, child, Vec2::new(13.0, 4.0));
    assert_at(&world, grandchild, Vec2::new(14.0, 4.0));

    world.set_parent(child, general);
    world.propagate_transforms_2d();
    assert_at(&world, child, Vec2::new(3.0, 4.0));
    assert_at(&world, grandchild, Vec2::new(4.0, 4.0));
}

/// A child whose `Parent` names one node while another node's `Children`
/// holds it goes under the node that lists it whenever that node is walked,
/// even when the child itself waits for the walk too.
#[test]
fn a_children_list_places_a_child_whose_parent_disagrees() {
    let mut world = setup_world();
    let root = world.spawn();
    world.add_component(root, at(Vec2::new(10.0, 0.0)));
    let owner = world.spawn();
    world.add_component(owner, at(Vec2::new(1.0, 0.0)));
    world.set_parent(owner, root);
    let other_root = world.spawn();
    world.add_component(other_root, at(Vec2::new(1000.0, 0.0)));
    let named = world.spawn();
    world.add_component(named, at(Vec2::new(100.0, 0.0)));
    world.set_parent(named, other_root);
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.add_component(child, Parent(named));
    world.add_component(owner, Children(SmallVec::from_slice(&[child])));
    let x = |world: &World, entity| world.get_component::<WorldTransform2D>(entity).unwrap().position.x;

    world.propagate_transforms_2d();
    assert!(approx_eq(x(&world, child), 16.0));

    // The root is touched but stays put, so the owner and the child both wait
    // for the walk, the owner first; the node the child's `Parent` names moves
    // elsewhere.
    world.add_component(root, at(Vec2::new(10.0, 0.0)));
    world.add_component(owner, at(Vec2::new(2.0, 0.0)));
    world.add_component(named, at(Vec2::new(200.0, 0.0)));
    world.add_component(child, at(Vec2::new(6.0, 0.0)));
    world.propagate_transforms_2d();
    assert!(approx_eq(x(&world, named), 1200.0));
    assert!(approx_eq(x(&world, child), 18.0));
}

/// A node counts as changed from the write or reparent that moves it until the
/// propagation that stores its world transform. Its children do not: their own
/// local transforms and parents stayed as they were.
#[test]
fn a_moved_node_is_changed_until_propagation_stores_its_world_transform() {
    let mut world = setup_world();
    let parent = world.spawn();
    world.add_component(parent, at(Vec2::new(10.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec2::new(5.0, 0.0)));
    world.set_parent(child, parent);
    let changed = |world: &World| [parent, child].map(|node| crate::engine::transform_2d_changed(world, node));
    assert_eq!(changed(&world), [true, true]);
    world.propagate_transforms_2d();
    assert_eq!(changed(&world), [false, false]);

    world.get_component_mut::<Transform2D>(parent).unwrap().position = Vector2::new(20.0, 0.0);
    assert_eq!(changed(&world), [true, false]);
    world.propagate_transforms_2d();
    assert_eq!(changed(&world), [false, false]);

    world.remove_parent(child);
    assert_eq!(changed(&world), [false, true]);
    world.propagate_transforms_2d();
    world.set_parent(child, parent);
    assert_eq!(changed(&world), [false, true]);
    world.propagate_transforms_2d();
    assert_eq!(changed(&world), [false, false]);
}
