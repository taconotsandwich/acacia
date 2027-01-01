//! Coverage for the dirty-flag optimization and incomplete-hierarchy guard
//! branches in `propagate_transforms_3d` / `propagate_children` that the
//! happy-path tests above never reach.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{ComponentTypeId, Entity, Quaternion, Vector3};
use glam::{Quat, Vec3};
use smallvec::SmallVec;

use crate::change_detection::{ChangeRead, ChangeReader};
use crate::hierarchy::{Children, Parent};
use crate::world::World;

use super::{Transform3D, WorldTransform3D};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

fn at(position: Vec3) -> Transform3D {
    Transform3D {
        position: position.to_script(),
        rotation: Quaternion::IDENTITY,
        scale: Vector3::ONE,
    }
}

fn global_transform_changed(world: &World, entity: Entity, read: ChangeRead) -> bool {
    let tid = ComponentTypeId::of::<WorldTransform3D>();
    world
        .component_change_by_id(entity, tid, read)
        .is_some_and(|change| change.added || change.changed)
}

/// Parent moves while the child's `Transform3D` stays clean: the
/// `parent_changed` branch must still recompute the child.
#[test]
fn parent_change_forces_clean_child_update() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();
    let g0 = *world.get_component::<WorldTransform3D>(child).unwrap();
    assert!(approx_eq(g0.position.x, 15.0));

    world.add_component(parent, at(Vec3::new(100.0, 0.0, 0.0)));
    world.propagate_transforms_3d();

    let g1 = world.get_component::<WorldTransform3D>(child).unwrap();
    assert!(approx_eq(g1.position.x, 105.0));
}

#[test]
fn reparent_and_detach_recompute_clean_local_transform() {
    let mut world = setup_world();
    let first = world.spawn();
    world.add_component(first, at(Vec3::new(10.0, 0.0, 0.0)));
    let second = world.spawn();
    world.add_component(second, at(Vec3::new(100.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.set_parent(child, first);
    world.propagate_transforms_3d();
    assert!(approx_eq(
        world.get_component::<WorldTransform3D>(child).unwrap().position.x,
        15.0
    ));

    world.set_parent(child, second);
    world.propagate_transforms_3d();
    assert!(approx_eq(
        world.get_component::<WorldTransform3D>(child).unwrap().position.x,
        105.0
    ));

    world.remove_parent(child);
    world.propagate_transforms_3d();
    assert!(approx_eq(
        world.get_component::<WorldTransform3D>(child).unwrap().position.x,
        5.0
    ));
}

#[test]
fn a_child_whose_parent_is_despawned_is_placed_by_its_own_transform() {
    let mut world = setup_world();
    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.set_parent(child, parent);
    world.propagate_transforms_3d();
    assert!(approx_eq(
        world.get_component::<WorldTransform3D>(child).unwrap().position.x,
        15.0
    ));

    assert!(world.despawn(parent));
    world.propagate_transforms_3d();
    assert!(approx_eq(
        world.get_component::<WorldTransform3D>(child).unwrap().position.x,
        5.0
    ));
}

#[test]
fn unchanged_dirty_root_does_not_rewrite_global_transforms() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    world.propagate_transforms_3d();
    let read = world.change_read(&reader);

    assert!(!global_transform_changed(&world, parent, read));
    assert!(!global_transform_changed(&world, child, read));
    assert!(approx_eq(
        world.get_component::<WorldTransform3D>(child).unwrap().position.x,
        15.0,
    ));
}

/// A clean subtree is pruned without rewriting its global transforms.
#[test]
fn clean_subtree_does_not_rewrite_global_transforms() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.propagate_transforms_3d();

    let read = world.change_read(&reader);
    assert!(!global_transform_changed(&world, parent, read));
    assert!(!global_transform_changed(&world, child, read));
}

/// A despawned child dangling in the parent's `Children` list is skipped
/// without panicking.
#[test]
fn dead_child_in_hierarchy_is_skipped() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();

    assert!(world.despawn(child));
    assert!(!world.is_alive(child));

    world.add_component(parent, at(Vec3::new(20.0, 0.0, 0.0)));
    world.propagate_transforms_3d();

    let pg = world.get_component::<WorldTransform3D>(parent).unwrap();
    assert!(approx_eq(pg.position.x, 20.0));
}

/// A child listed in `Children` but missing its `Transform3D` is
/// skipped; the parent still propagates.
#[test]
fn child_without_local_transform_is_skipped() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();

    assert!(world.get_component::<WorldTransform3D>(parent).is_some());
    assert!(world.get_component::<WorldTransform3D>(child).is_none());
}

/// When a (clean) parent root has no `WorldTransform3D` yet, a dirty child
/// hits the missing-parent-global guard and is skipped.
#[test]
fn child_skipped_when_parent_global_missing() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    let cursor = world.change_cursor();
    world.transform_3d_changes.advance_to(cursor);
    world.add_component(child, at(Vec3::new(7.0, 0.0, 0.0)));

    world.propagate_transforms_3d();

    assert!(world.get_component::<WorldTransform3D>(parent).is_none());
    assert!(world.get_component::<WorldTransform3D>(child).is_none());
}

/// A parent without a `Transform3D` (a general node) leaves its child a
/// transform root: the child's subtree propagates from the child's own local,
/// and moving it under a 3D parent and back recomputes it each time.
#[test]
fn child_of_a_transformless_parent_is_a_root() {
    let mut world = setup_world();
    let general = world.spawn();
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(3.0, 4.0, 5.0)));
    let grandchild = world.spawn();
    world.add_component(grandchild, at(Vec3::new(1.0, 0.0, 0.0)));
    world.set_parent(child, general);
    world.set_parent(grandchild, child);
    let parent_3d = world.spawn();
    world.add_component(parent_3d, at(Vec3::new(10.0, 0.0, 0.0)));
    let assert_at = |world: &World, entity: Entity, expected: Vec3| {
        let global = world
            .get_component::<WorldTransform3D>(entity)
            .expect("propagated global transform");
        assert!(
            global.position.to_glam().abs_diff_eq(expected, 1e-5),
            "{:?} != {expected:?}",
            global.position
        );
    };

    world.propagate_transforms_3d();
    assert!(world.get_component::<WorldTransform3D>(general).is_none());
    assert_at(&world, child, Vec3::new(3.0, 4.0, 5.0));
    assert_at(&world, grandchild, Vec3::new(4.0, 4.0, 5.0));

    world.set_parent(child, parent_3d);
    world.propagate_transforms_3d();
    assert_at(&world, child, Vec3::new(13.0, 4.0, 5.0));
    assert_at(&world, grandchild, Vec3::new(14.0, 4.0, 5.0));

    world.set_parent(child, general);
    world.propagate_transforms_3d();
    assert_at(&world, child, Vec3::new(3.0, 4.0, 5.0));
    assert_at(&world, grandchild, Vec3::new(4.0, 4.0, 5.0));
}

/// A child moved alone under a parent that did not change composes under
/// the parent's current world transform.
#[test]
fn child_moved_alone_composes_under_its_unchanged_parent() {
    let mut world = setup_world();
    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(1.0, 0.0, 0.0)));
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));
    world.propagate_transforms_3d();

    world.add_component(child, at(Vec3::new(2.0, 0.0, 0.0)));
    world.propagate_transforms_3d();

    let child_global = world.get_component::<WorldTransform3D>(child).unwrap();
    assert!(approx_eq(child_global.position.x, 12.0));
    let parent_global = world.get_component::<WorldTransform3D>(parent).unwrap();
    assert!(approx_eq(parent_global.position.x, 10.0));
}

/// A grandparent and a grandchild move in the same frame while the parent
/// between them does not, and the two moves cancel out for the grandchild.
/// The parent's world transform is not final until the grandparent's change
/// reaches it, so the grandchild is composed once, under the parent's new
/// transform, and ends where it was: it must not be rewritten.
#[test]
fn grandchild_moved_with_its_grandparent_is_composed_once() {
    let mut world = setup_world();
    let grandparent = world.spawn();
    world.add_component(grandparent, at(Vec3::new(10.0, 0.0, 0.0)));
    let parent = world.spawn();
    world.add_component(parent, at(Vec3::new(1.0, 0.0, 0.0)));
    world.add_component(parent, Parent(grandparent));
    world.add_component(grandparent, Children(SmallVec::from_slice(&[parent])));
    let grandchild = world.spawn();
    world.add_component(grandchild, at(Vec3::new(0.5, 0.0, 0.0)));
    world.add_component(grandchild, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[grandchild])));
    world.propagate_transforms_3d();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.add_component(grandparent, at(Vec3::new(100.0, 0.0, 0.0)));
    world.add_component(grandchild, at(Vec3::new(-89.5, 0.0, 0.0)));
    world.propagate_transforms_3d();

    let parent_global = world.get_component::<WorldTransform3D>(parent).unwrap();
    assert!(approx_eq(parent_global.position.x, 101.0));
    let grandchild_global = world.get_component::<WorldTransform3D>(grandchild).unwrap();
    assert!(approx_eq(grandchild_global.position.x, 11.5));
    let read = world.change_read(&reader);
    assert!(!global_transform_changed(&world, grandchild, read));
}

/// Enough bodies under one root that, with the worker pool, the table pass
/// computes and writes them across it: moved bodies compose under the root
/// and the rest are left unmarked, as with a few bodies.
#[test]
fn many_bodies_under_a_root_propagate_like_a_few() {
    let mut world = setup_world();
    let root = world.spawn();
    world.add_component(root, at(Vec3::new(10.0, 0.0, 0.0)));
    let bodies: Vec<_> = (0..10_000)
        .map(|index| {
            let body = world.spawn();
            world.add_component(body, at(Vec3::new(index as f32, 0.0, 0.0)));
            world.set_parent(body, root);
            body
        })
        .collect();
    world.propagate_transforms_3d();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    for body in bodies.iter().step_by(3) {
        world.get_component_mut::<Transform3D>(*body).unwrap().position.y = 1.0;
    }
    world.propagate_transforms_3d();

    let read = world.change_read(&reader);
    for (index, body) in bodies.iter().enumerate() {
        let moved = index % 3 == 0;
        let global = world.get_component::<WorldTransform3D>(*body).unwrap();
        assert!(approx_eq(global.position.x, 10.0 + index as f32));
        assert!(approx_eq(global.position.y, if moved { 1.0 } else { 0.0 }));
        assert_eq!(global_transform_changed(&world, *body, read), moved);
    }
}

#[derive(Clone, Copy, crate::Component)]
struct LaneA;

#[derive(Clone, Copy, crate::Component)]
struct LaneB;

/// A moved root whose children take turns across tables, one with a child
/// of its own and one given its parent this frame, before it has a world
/// transform: each is composed under the root's new world transform, the
/// grandchild under its parent's, and all are marked changed.
#[test]
fn moved_root_composes_children_across_tables() {
    let mut world = setup_world();
    world.register_component::<LaneA>("LaneA");
    world.register_component::<LaneB>("LaneB");
    let root = world.spawn();
    world.add_component(
        root,
        Transform3D {
            position: Vector3::new(10.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(0.5).to_script(),
            scale: Vector3::splat(2.0),
        },
    );
    let mut children: Vec<_> = (0..9)
        .map(|index| {
            let child = world.spawn();
            world.add_component(
                child,
                Transform3D {
                    position: Vector3::new(index as f32, 1.0, 0.0),
                    rotation: Quat::from_rotation_x(0.1 * index as f32).to_script(),
                    scale: Vector3::ONE,
                },
            );
            match index % 3 {
                1 => world.add_component(child, LaneA),
                2 => world.add_component(child, LaneB),
                _ => {}
            }
            world.set_parent(child, root);
            child
        })
        .collect();
    let grandchild = world.spawn();
    world.add_component(grandchild, at(Vec3::new(0.0, 0.0, 1.0)));
    world.set_parent(grandchild, children[4]);
    world.propagate_transforms_3d();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.get_component_mut::<Transform3D>(root).unwrap().position.x = 20.0;
    let late = world.spawn();
    world.add_component(late, at(Vec3::new(0.0, 3.0, 0.0)));
    world.set_parent(late, root);
    children.push(late);
    world.propagate_transforms_3d();

    let global = |entity: Entity| *world.get_component::<WorldTransform3D>(entity).unwrap();
    let local = |entity: Entity| *world.get_component::<Transform3D>(entity).unwrap();
    let read = world.change_read(&reader);
    let root_global = global(root);
    assert_eq!(root_global.position, Vector3::new(20.0, 0.0, 0.0));
    for child in &children {
        assert_eq!(global(*child), root_global.combined_with_local(&local(*child)));
        assert!(global_transform_changed(&world, *child, read));
    }
    assert_eq!(
        global(grandchild),
        global(children[4]).combined_with_local(&local(grandchild))
    );
    assert!(global_transform_changed(&world, grandchild, read));
}

/// Children lists that loop back to a moved root end the walk, with the
/// root's child composed under the root's world transform.
#[test]
fn children_loop_ends_the_walk() {
    let mut world = setup_world();
    let root = world.spawn();
    world.add_component(root, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(1.0, 0.0, 0.0)));
    world.add_component(child, Parent(root));
    world.add_component(root, Children(SmallVec::from_slice(&[child])));
    world.add_component(child, Children(SmallVec::from_slice(&[root])));

    world.propagate_transforms_3d();

    let child_global = world.get_component::<WorldTransform3D>(child).unwrap();
    assert!(approx_eq(child_global.position.x, 11.0));
}

/// A child whose `Parent` names one node while another node's `Children`
/// holds it goes under the node that lists it whenever that node is walked,
/// even when the child itself waits for the walk too.
#[test]
fn a_children_list_places_a_child_whose_parent_disagrees() {
    let mut world = setup_world();
    let root = world.spawn();
    world.add_component(root, at(Vec3::new(10.0, 0.0, 0.0)));
    let owner = world.spawn();
    world.add_component(owner, at(Vec3::new(1.0, 0.0, 0.0)));
    world.set_parent(owner, root);
    let other_root = world.spawn();
    world.add_component(other_root, at(Vec3::new(1000.0, 0.0, 0.0)));
    let named = world.spawn();
    world.add_component(named, at(Vec3::new(100.0, 0.0, 0.0)));
    world.set_parent(named, other_root);
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.add_component(child, Parent(named));
    world.add_component(owner, Children(SmallVec::from_slice(&[child])));
    let x = |world: &World, entity| world.get_component::<WorldTransform3D>(entity).unwrap().position.x;

    world.propagate_transforms_3d();
    assert!(approx_eq(x(&world, child), 16.0));

    // The root is touched but stays put, so the owner and the child both wait
    // for the walk, the owner first; the node the child's `Parent` names moves
    // elsewhere.
    world.add_component(root, at(Vec3::new(10.0, 0.0, 0.0)));
    world.add_component(owner, at(Vec3::new(2.0, 0.0, 0.0)));
    world.add_component(named, at(Vec3::new(200.0, 0.0, 0.0)));
    world.add_component(child, at(Vec3::new(6.0, 0.0, 0.0)));
    world.propagate_transforms_3d();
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
    world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
    let child = world.spawn();
    world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
    world.set_parent(child, parent);
    let changed = |world: &World| [parent, child].map(|node| crate::engine::transform_3d_changed(world, node));
    assert_eq!(changed(&world), [true, true]);
    world.propagate_transforms_3d();
    assert_eq!(changed(&world), [false, false]);

    world.get_component_mut::<Transform3D>(parent).unwrap().position = Vector3::new(20.0, 0.0, 0.0);
    assert_eq!(changed(&world), [true, false]);
    world.propagate_transforms_3d();
    assert_eq!(changed(&world), [false, false]);

    world.remove_parent(child);
    assert_eq!(changed(&world), [false, true]);
    world.propagate_transforms_3d();
    world.set_parent(child, parent);
    assert_eq!(changed(&world), [false, true]);
    world.propagate_transforms_3d();
    assert_eq!(changed(&world), [false, false]);
}
