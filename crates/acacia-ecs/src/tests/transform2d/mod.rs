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
    assert!(vec2_approx_eq(global.position, Vec2::ZERO));
    assert!(vec2_approx_eq(global.scale, Vec2::ONE));
}

#[test]
fn root_with_offset() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(
        entity,
        Transform2D {
            position: Vec2::new(1.0, 2.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(entity)
        .expect("WorldTransform2D should be present");
    assert!(vec2_approx_eq(global.position, Vec2::new(1.0, 2.0)));
}

#[test]
fn single_child_translation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D {
            position: Vec2::new(10.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vec2::new(5.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    assert!(vec2_approx_eq(global.position, Vec2::new(15.0, 0.0)));
}

#[test]
fn three_level_propagation() {
    let mut world = setup_world();

    let grandparent = world.spawn();
    world.add_component(
        grandparent,
        Transform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D {
            position: Vec2::new(2.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(parent, Parent(grandparent));
    world.add_component(grandparent, Children(SmallVec::from_slice(&[parent])));

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vec2::new(3.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    assert!(vec2_approx_eq(global.position, Vec2::new(6.0, 0.0)));
}

#[test]
fn rotation_propagation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D {
            position: Vec2::ZERO,
            rotation: FRAC_PI_2, // 90 degrees
            scale: Vec2::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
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
        vec2_approx_eq(global.position, Vec2::new(0.0, 1.0)),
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
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::new(2.0, 2.0),
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform2D {
            position: Vec2::new(1.0, 1.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<WorldTransform2D>(child)
        .expect("Child should have WorldTransform2D");
    assert!(
        vec2_approx_eq(global.position, Vec2::new(2.0, 2.0)),
        "Expected position (2, 2), got {:?}",
        global.position
    );
    assert!(
        vec2_approx_eq(global.scale, Vec2::new(2.0, 2.0)),
        "Expected scale (2, 2), got {:?}",
        global.scale
    );
}

#[test]
fn combine_identity_is_noop() {
    let identity_global = WorldTransform2D::identity();
    let identity_local = Transform2D::identity();

    let local_with_offset = Transform2D {
        position: Vec2::new(3.0, 4.0),
        rotation: 0.0,
        scale: Vec2::ONE,
    };

    let result = combine_2d(&identity_global, &local_with_offset);
    assert!(vec2_approx_eq(result.position, local_with_offset.position));
    assert!(vec2_approx_eq(result.scale, local_with_offset.scale));

    let global_with_offset = WorldTransform2D {
        position: Vec2::new(7.0, 8.0),
        rotation: 0.0,
        scale: Vec2::ONE,
    };

    let result2 = combine_2d(&global_with_offset, &identity_local);
    assert!(vec2_approx_eq(result2.position, global_with_offset.position));
    assert!(vec2_approx_eq(result2.scale, global_with_offset.scale));
}

#[test]
fn serde_round_trip_local_transform_2d() {
    let lt = Transform2D {
        position: Vec2::new(1.0, 2.0),
        rotation: 0.5,
        scale: Vec2::new(1.0, 1.0),
    };
    let toml_str = toml::to_string(&lt).unwrap();
    let deserialized: Transform2D = toml::from_str(&toml_str).unwrap();
    assert_eq!(lt, deserialized);
}

#[test]
fn serde_round_trip_global_transform_2d() {
    let gt = WorldTransform2D {
        position: Vec2::new(4.0, 5.0),
        rotation: 1.5,
        scale: Vec2::new(2.0, 2.0),
    };
    let toml_str = toml::to_string(&gt).unwrap();
    let deserialized: WorldTransform2D = toml::from_str(&toml_str).unwrap();
    assert_eq!(gt, deserialized);
}

fn transform_approx_eq(a: WorldTransform2D, b: WorldTransform2D) -> bool {
    vec2_approx_eq(a.position, b.position) && approx_eq(a.rotation, b.rotation) && vec2_approx_eq(a.scale, b.scale)
}

/// Propagate a child rotated 0.5 under a parent rotated 0.3 with
/// `parent_scale`, and check the child draws the composed affine and reads
/// back with `rotation` and `scale`.
fn assert_child_under_parent_scale(parent_scale: Vec2, rotation: f32, scale: Vec2) {
    let mut world = setup_world();
    let parent_local = Transform2D {
        position: Vec2::new(1.0, 2.0),
        rotation: 0.3,
        scale: parent_scale,
    };
    let child_local = Transform2D {
        position: Vec2::new(2.0, 1.0),
        rotation: 0.5,
        scale: Vec2::ONE,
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
        position: composed.translation,
        rotation,
        scale,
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
            position: Vec2::ZERO,
            rotation: 0.3,
            scale: parent_scale,
        };
        let child = Transform2D {
            position: Vec2::ZERO,
            rotation: 0.5,
            scale: child_scale,
        };
        let global = combine_2d(&parent, &child);
        assert!(
            global.affine().abs_diff_eq(parent.affine() * child.affine(), 1e-5),
            "{global:?} does not draw {parent:?} composed with {child:?}"
        );
        let expected = WorldTransform2D {
            position: Vec2::ZERO,
            rotation,
            scale,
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
            position: Vec2::new(1.0, 2.0),
            rotation: 0.3,
            scale,
        };
        let round_trip = global.combined_with_local(&Transform2D::identity());
        assert!(
            transform_approx_eq(round_trip, global),
            "expected {global:?}, got {round_trip:?}"
        );
        let (scale, rotation, position) = decompose_affine_2d(global.affine(), global.scale.y < 0.0);
        let decomposed = WorldTransform2D {
            position,
            rotation,
            scale,
        };
        assert!(
            transform_approx_eq(decomposed, global),
            "expected {global:?}, got {decomposed:?}"
        );
    }
}

#[test]
fn set_world_pose_lands_the_child_on_the_pose() {
    let parent = WorldTransform2D::from_parts(Vec2::new(3.0, -1.0), 0.4, Vec2::splat(2.0));
    let pose = WorldTransform2D::from_parts(Vec2::new(-2.0, 4.0), 1.1, Vec2::new(6.0, 1.5));
    let mut child = Transform2D::identity();
    child.set_world_pose(&parent, &pose);
    let world = combine_2d(&parent, &child);
    assert!(vec2_approx_eq(world.position, pose.position));
    assert!(approx_eq(world.rotation, pose.rotation));
    assert!(vec2_approx_eq(world.scale, pose.scale));
}

#[test]
fn set_world_pose_keeps_a_y_flip_on_y() {
    let parent = WorldTransform2D::from_parts(Vec2::ZERO, 0.0, Vec2::new(2.0, -2.0));
    let pose = WorldTransform2D::from_parts(Vec2::new(1.0, 1.0), 0.3, Vec2::new(1.0, 2.0));
    let mut child = Transform2D::identity();
    child.set_world_pose(&parent, &pose);
    assert!(child.local_scale().y < 0.0, "the parent's y flip is undone on y");
    let world = combine_2d(&parent, &child);
    assert!(vec2_approx_eq(world.position, pose.position));
    assert!(approx_eq(world.rotation, pose.rotation));
    assert!(vec2_approx_eq(world.scale, pose.scale));
}

#[test]
fn set_world_pose_under_a_singular_parent_leaves_the_local_pose() {
    let parent = WorldTransform2D::from_parts(Vec2::ZERO, 0.0, Vec2::new(0.0, 1.0));
    let pose = WorldTransform2D::from_parts(Vec2::new(5.0, 5.0), 0.0, Vec2::ONE);
    let local = Transform2D::identity().with_local_position(Vec2::new(1.0, 2.0));
    let mut child = local;
    child.set_world_pose(&parent, &pose);
    assert_eq!(child, local);
}
