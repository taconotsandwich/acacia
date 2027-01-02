use acacia_core::Vector2;
use acacia_core::engine::{ToGlam, ToScript};
use core::f32::consts::FRAC_PI_2;

use glam::Vec2;
use smallvec::SmallVec;

use crate::hierarchy::{Children, Parent};
use crate::world::World;

use super::{Transform2D, WorldTransform2D, combine_2d, decompose_affine_2d};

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

fn vec2_approx_eq(a: Vec2, b: Vec2) -> bool {
    approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
}

#[test]
fn root_identity_propagation() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, Transform2D::identity());

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(entity)
        .expect("WorldTransform2D should be present after propagation");
    assert!(vec2_approx_eq(global.position.to_glam(), Vec2::ZERO));
    assert!(vec2_approx_eq(global.scale.to_glam(), Vec2::ONE));
}

#[test]
fn root_with_offset() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(
        entity,
        Transform2D {
            position: Vector2::new(1.0, 2.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(entity)
        .expect("WorldTransform2D should be present");
    assert!(vec2_approx_eq(global.position.to_glam(), Vec2::new(1.0, 2.0)));
}

#[test]
fn single_child_translation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D {
            position: Vector2::new(10.0, 0.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vector2::new(5.0, 0.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    assert!(vec2_approx_eq(global.position.to_glam(), Vec2::new(15.0, 0.0)));
}

#[test]
fn three_level_propagation() {
    let mut world = setup_world();

    let grandparent = world.spawn();
    world.add_component(
        grandparent,
        Transform2D {
            position: Vector2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D {
            position: Vector2::new(2.0, 0.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );
    world.add_component(parent, Parent(grandparent));
    world.add_component(grandparent, Children(SmallVec::from_slice(&[parent])));

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vector2::new(3.0, 0.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    assert!(vec2_approx_eq(global.position.to_glam(), Vec2::new(6.0, 0.0)));
}

#[test]
fn rotation_propagation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D {
            position: Vector2::ZERO,
            rotation: FRAC_PI_2, // 90 degrees
            scale: Vector2::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vector2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    // 90deg rotates +X to +Y under +Y up convention.
    assert!(
        vec2_approx_eq(global.position.to_glam(), Vec2::new(0.0, 1.0)),
        "Expected (0, 1), got {:?}",
        global.position
    );
}

#[test]
fn scale_inheritance() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D {
            position: Vector2::ZERO,
            rotation: 0.0,
            scale: Vector2::new(2.0, 2.0),
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vector2::new(1.0, 1.0),
            rotation: 0.0,
            scale: Vector2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    assert!(
        vec2_approx_eq(global.position.to_glam(), Vec2::new(2.0, 2.0)),
        "Expected position (2, 2), got {:?}",
        global.position
    );
    assert!(
        vec2_approx_eq(global.scale.to_glam(), Vec2::new(2.0, 2.0)),
        "Expected scale (2, 2), got {:?}",
        global.scale
    );
}

#[test]
fn combine_identity_is_noop() {
    let identity_global = WorldTransform2D::identity();
    let identity_local = Transform2D::identity();

    let local_with_offset = Transform2D {
        position: Vector2::new(3.0, 4.0),
        rotation: 0.0,
        scale: Vector2::ONE,
    };

    let result = combine_2d(&identity_global, &local_with_offset);
    assert!(vec2_approx_eq(
        result.position.to_glam(),
        local_with_offset.position.to_glam()
    ));
    assert!(vec2_approx_eq(
        result.scale.to_glam(),
        local_with_offset.scale.to_glam()
    ));

    let global_with_offset = WorldTransform2D {
        position: Vector2::new(7.0, 8.0),
        rotation: 0.0,
        scale: Vector2::ONE,
    };

    let result2 = combine_2d(&global_with_offset, &identity_local);
    assert!(vec2_approx_eq(
        result2.position.to_glam(),
        global_with_offset.position.to_glam()
    ));
    assert!(vec2_approx_eq(
        result2.scale.to_glam(),
        global_with_offset.scale.to_glam()
    ));
}

#[test]
fn the_matrix_scales_then_rotates_then_moves() {
    let local = Transform2D {
        position: Vector2::new(10.0, 20.0),
        rotation: FRAC_PI_2,
        scale: Vector2::new(2.0, 3.0),
    };
    for matrix in [local.to_matrix(), local.to_world().to_matrix()] {
        let moved = Vector2::new(1.0, 1.0).transform(matrix);
        assert!(moved.distance(Vector2::new(7.0, 22.0)) < 1e-5, "{moved:?}");
        assert_eq!((matrix.m31, matrix.m32), (10.0, 20.0));
    }
}

#[test]
fn serde_round_trip_local_transform_2d() {
    let lt = Transform2D {
        position: Vector2::new(1.0, 2.0),
        rotation: 0.5,
        scale: Vector2::new(1.0, 1.0),
    };
    let toml_str = toml::to_string(&lt).unwrap();
    let deserialized: Transform2D = toml::from_str(&toml_str).unwrap();
    assert_eq!(lt, deserialized);
}

#[test]
fn serde_round_trip_global_transform_2d() {
    let gt = WorldTransform2D {
        position: Vector2::new(4.0, 5.0),
        rotation: 1.5,
        scale: Vector2::new(2.0, 2.0),
    };
    let toml_str = toml::to_string(&gt).unwrap();
    let deserialized: WorldTransform2D = toml::from_str(&toml_str).unwrap();
    assert_eq!(gt, deserialized);
}

fn transform_approx_eq(a: WorldTransform2D, b: WorldTransform2D) -> bool {
    vec2_approx_eq(a.position.to_glam(), b.position.to_glam())
        && approx_eq(a.rotation, b.rotation)
        && vec2_approx_eq(a.scale.to_glam(), b.scale.to_glam())
}

/// Propagate a child rotated 0.5 under a parent rotated 0.3 with
/// `parent_scale`, and check the child draws the composed affine and reads
/// back with `rotation` and `scale`.
fn assert_child_under_parent_scale(parent_scale: Vec2, rotation: f32, scale: Vec2) {
    let mut world = setup_world();
    let parent_local = Transform2D {
        position: Vector2::new(1.0, 2.0),
        rotation: 0.3,
        scale: parent_scale.to_script(),
    };
    let child_local = Transform2D {
        position: Vector2::new(2.0, 1.0),
        rotation: 0.5,
        scale: Vector2::ONE,
    };
    let parent = world.spawn();
    world.add_component(parent, parent_local);
    let child = world.spawn();
    world.add_component(child, child_local);
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = *world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    let composed = parent_local.affine() * child_local.affine();
    assert!(
        global.affine().abs_diff_eq(composed, 1e-5),
        "{global:?} does not draw the composed affine"
    );
    let expected = WorldTransform2D {
        position: composed.translation.to_script(),
        rotation,
        scale: scale.to_script(),
    };
    assert!(
        transform_approx_eq(global, expected),
        "expected {expected:?}, got {global:?}"
    );
}

#[test]
fn a_parent_flipped_on_x_flips_its_child() {
    // The mirror turns the child's rotation of 0.5 into -0.5.
    assert_child_under_parent_scale(Vec2::new(-1.0, 1.0), -0.2, Vec2::new(-1.0, 1.0));
}

#[test]
fn a_parent_flipped_on_y_keeps_the_flip_on_its_childs_y_axis() {
    assert_child_under_parent_scale(Vec2::new(1.0, -1.0), -0.2, Vec2::new(1.0, -1.0));
}

#[test]
fn composing_keeps_each_flip_on_the_axis_that_carries_it() {
    let cases = [
        // A flip on both axes stays two flips, not a half turn.
        (Vec2::new(-1.0, -1.0), Vec2::ONE, 0.8, Vec2::new(-1.0, -1.0)),
        // A flipped child under an unflipped parent.
        (Vec2::ONE, Vec2::new(1.0, -1.0), 0.8, Vec2::new(1.0, -1.0)),
        (Vec2::ONE, Vec2::new(-2.0, 1.0), 0.8, Vec2::new(-2.0, 1.0)),
        // Two flips on y cancel.
        (Vec2::new(1.0, -1.0), Vec2::new(1.0, -1.0), -0.2, Vec2::ONE),
    ];
    for (parent_scale, child_scale, rotation, scale) in cases {
        let parent = WorldTransform2D {
            position: Vector2::ZERO,
            rotation: 0.3,
            scale: parent_scale.to_script(),
        };
        let child = Transform2D {
            position: Vector2::ZERO,
            rotation: 0.5,
            scale: child_scale.to_script(),
        };
        let global = combine_2d(&parent, &child);
        assert!(
            global.affine().abs_diff_eq(parent.affine() * child.affine(), 1e-5),
            "{global:?} does not draw {parent:?} composed with {child:?}"
        );
        let expected = WorldTransform2D {
            position: Vector2::ZERO,
            rotation,
            scale: scale.to_script(),
        };
        assert!(
            transform_approx_eq(global, expected),
            "{parent:?} composed with {child:?}: expected {expected:?}, got {global:?}"
        );
    }
}

#[test]
fn decomposing_a_flipped_transform_round_trips() {
    for scale in [
        Vec2::new(-1.0, 1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(-1.0, -1.0),
        Vec2::new(-2.0, 0.5),
        Vec2::new(0.5, -2.0),
    ] {
        let global = WorldTransform2D {
            position: Vector2::new(1.0, 2.0),
            rotation: 0.3,
            scale: scale.to_script(),
        };
        let round_trip = global.combined_with_local(&Transform2D::identity());
        assert!(
            transform_approx_eq(round_trip, global),
            "expected {global:?}, got {round_trip:?}"
        );
        let (scale, rotation, position) = decompose_affine_2d(global.affine(), global.scale.y < 0.0);
        let decomposed = WorldTransform2D {
            position: position.to_script(),
            rotation,
            scale: scale.to_script(),
        };
        assert!(
            transform_approx_eq(decomposed, global),
            "expected {global:?}, got {decomposed:?}"
        );
    }
}

#[test]
fn set_world_pose_lands_the_child_on_the_pose() {
    let parent = WorldTransform2D::from_parts(Vector2::new(3.0, -1.0), 0.4, Vector2::splat(2.0));
    let pose = WorldTransform2D::from_parts(Vector2::new(-2.0, 4.0), 1.1, Vector2::new(6.0, 1.5));
    let mut child = Transform2D::identity();
    child.set_world_pose(&parent, &pose);
    let world = combine_2d(&parent, &child);
    assert!(vec2_approx_eq(world.position.to_glam(), pose.position.to_glam()));
    assert!(approx_eq(world.rotation, pose.rotation));
    assert!(vec2_approx_eq(world.scale.to_glam(), pose.scale.to_glam()));
}

#[test]
fn set_world_pose_keeps_a_y_flip_on_y() {
    let parent = WorldTransform2D::from_parts(Vector2::ZERO, 0.0, Vector2::new(2.0, -2.0));
    let pose = WorldTransform2D::from_parts(Vector2::new(1.0, 1.0), 0.3, Vector2::new(1.0, 2.0));
    let mut child = Transform2D::identity();
    child.set_world_pose(&parent, &pose);
    assert!(child.local_scale().y < 0.0, "the parent's y flip is undone on y");
    let world = combine_2d(&parent, &child);
    assert!(vec2_approx_eq(world.position.to_glam(), pose.position.to_glam()));
    assert!(approx_eq(world.rotation, pose.rotation));
    assert!(vec2_approx_eq(world.scale.to_glam(), pose.scale.to_glam()));
}

#[test]
fn set_world_pose_under_a_singular_parent_leaves_the_local_pose() {
    let parent = WorldTransform2D::from_parts(Vector2::ZERO, 0.0, Vector2::new(0.0, 1.0));
    let pose = WorldTransform2D::from_parts(Vector2::new(5.0, 5.0), 0.0, Vector2::ONE);
    let local = Transform2D::identity().with_local_position(Vector2::new(1.0, 2.0));
    let mut child = local;
    child.set_world_pose(&parent, &pose);
    assert_eq!(child, local);
}

fn rotated_scaled_parent() -> WorldTransform2D {
    WorldTransform2D::from_parts(Vector2::new(1.0, 2.0), FRAC_PI_2, Vector2::splat(2.0))
}

#[test]
fn world_axes_follow_the_2d_world_rotation() {
    let pose = rotated_scaled_parent();
    assert!(vec2_approx_eq(pose.right().to_glam(), Vec2::Y));
    assert!(vec2_approx_eq(pose.up().to_glam(), Vec2::NEG_X));
}

#[test]
fn points_round_trip_through_2d_scale_rotation_and_translation() {
    let pose = rotated_scaled_parent();
    let local = Vec2::new(0.5, -1.0);
    let world = pose.transform_point(local.to_script());
    assert!(vec2_approx_eq(world.to_glam(), Vec2::new(1.0 + 2.0, 2.0 + 1.0)));
    assert!(vec2_approx_eq(pose.inverse_transform_point(world).to_glam(), local));
}

#[test]
fn a_2d_axis_scaled_to_zero_maps_back_to_zero() {
    let pose = WorldTransform2D::from_parts(Vector2::ZERO, 0.0, Vector2::new(0.0, 2.0));
    assert!(vec2_approx_eq(
        pose.inverse_transform_point(Vector2::new(5.0, 4.0)).to_glam(),
        Vec2::new(0.0, 2.0)
    ));
}

#[test]
fn directions_ignore_2d_position_and_scale() {
    let pose = rotated_scaled_parent();
    assert!(vec2_approx_eq(
        pose.transform_direction(Vector2::UNIT_X).to_glam(),
        Vec2::Y
    ));
    assert!(vec2_approx_eq(
        pose.inverse_transform_direction(Vector2::UNIT_Y).to_glam(),
        Vec2::X
    ));
}

#[test]
fn move_and_rotate_helpers_operate_in_local_and_world_space() {
    let parent = rotated_scaled_parent();
    let mut child = Transform2D::identity()
        .with_local_position(Vector2::new(1.0, -1.0))
        .with_local_rotation(0.25);

    child.move_local(Vector2::new(0.5, 1.5));
    assert!(vec2_approx_eq(child.local_position().to_glam(), Vec2::new(1.5, 0.5)));

    let before_pos = combine_2d(&parent, &child).position();
    child.move_world(&parent, Vector2::new(3.0, -2.0));
    assert!(vec2_approx_eq(
        combine_2d(&parent, &child).position().to_glam(),
        before_pos.to_glam() + Vec2::new(3.0, -2.0)
    ));

    child.rotate_local(0.5);
    assert!(approx_eq(child.local_rotation(), 0.75));

    let before_rot = combine_2d(&parent, &child).rotation();
    child.rotate_world(&parent, 0.4);
    assert!(approx_eq(combine_2d(&parent, &child).rotation(), before_rot + 0.4));
}

#[test]
fn look_at_points_local_plus_x_at_target_and_ignores_coincident_target() {
    let parent = WorldTransform2D::from_parts(Vector2::new(1.0, 0.0), 0.5, Vector2::ONE);
    let mut child = Transform2D::identity().with_local_position(Vector2::new(0.0, 1.0));
    let target = Vec2::new(4.0, 5.0);
    child.look_at(&parent, target.to_script());
    let world = combine_2d(&parent, &child);
    assert!(vec2_approx_eq(
        world.right().to_glam(),
        (target - world.position().to_glam()).normalize()
    ));

    let start = 1.25;
    let mut coincident = Transform2D::identity()
        .with_local_position(Vector2::new(2.0, 3.0))
        .with_local_rotation(start);
    coincident.look_at(&WorldTransform2D::identity(), Vector2::new(2.0, 3.0 + 5e-5));
    assert_eq!(coincident.local_rotation(), start);
}

#[test]
fn set_world_position_rotation_and_scale_helpers() {
    let parent = rotated_scaled_parent();
    let mut child = Transform2D::identity();
    child.set_world_position(&parent, Vector2::new(5.0, 6.0));
    child.set_world_rotation(&parent, 2.0);
    child.set_world_scale(&parent, Vector2::new(4.0, 6.0));
    let world = combine_2d(&parent, &child);
    assert!(vec2_approx_eq(world.position().to_glam(), Vec2::new(5.0, 6.0)));
    assert!(approx_eq(world.rotation(), 2.0));
    assert!(vec2_approx_eq(child.local_scale().to_glam(), Vec2::new(2.0, 3.0)));

    let zero_x_parent = WorldTransform2D::from_parts(Vector2::ZERO, 0.0, Vector2::new(0.0, 2.0));
    child.set_world_scale(&zero_x_parent, Vector2::new(3.0, 4.0));
    assert!(vec2_approx_eq(child.local_scale().to_glam(), Vec2::new(0.0, 2.0)));
}

#[test]
fn teleport_transform_2d_updates_descendants_resets_motion_and_runs_hooks() {
    use crate::{TransformMotionResets, TransformTeleportError};

    #[derive(Default)]
    struct Recorded(alloc::vec::Vec<(crate::Entity, WorldTransform2D)>);
    impl crate::Resource for Recorded {}

    let mut world = setup_world();
    world.insert_resource(Recorded::default());
    crate::engine::TransformTeleportHooks::<WorldTransform2D>::register::<Recorded>(&mut world, |world, poses| {
        world.resource_mut::<Recorded>().0.extend_from_slice(poses);
    });

    let parent = world.spawn();
    world.add_component(parent, Transform2D::identity());
    let child = world.spawn();
    world.add_component(
        child,
        Transform2D::identity().with_local_position(Vector2::new(2.0, 0.0)),
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    let dest = Transform2D::identity()
        .with_local_position(Vector2::new(10.0, 20.0))
        .with_local_rotation(FRAC_PI_2);
    world.teleport_transform_2d(parent, dest).unwrap();

    let child_world = *world.get_component::<WorldTransform2D>(child).unwrap();
    assert!(vec2_approx_eq(child_world.position().to_glam(), Vec2::new(10.0, 22.0)));
    assert_eq!(world.resource::<Recorded>().0.len(), 2);

    world.begin_transform_motion_frame();
    assert!(approx_eq(
        world.resource::<TransformMotionResets>().get(parent).unwrap().w_axis.x,
        10.0
    ));
    assert!(approx_eq(
        world.resource::<TransformMotionResets>().get(child).unwrap().w_axis.y,
        22.0
    ));
    assert_eq!(
        world.teleport_transform_2d(parent, Transform2D::identity()),
        Err(TransformTeleportError::RenderSnapshotInUse)
    );
    world.end_transform_motion_frame();

    world.despawn(child);
    assert_eq!(
        world.teleport_transform_2d(child, Transform2D::identity()),
        Err(TransformTeleportError::EntityDead)
    );
}
