use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Quaternion, Vector3};
use core::f32::consts::FRAC_PI_2;

use glam::{Quat, Vec3};
use smallvec::SmallVec;

use crate::hierarchy::{Children, Parent};
use crate::world::World;

use super::{Transform3D, WorldTransform3D, combine};

mod helpers;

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

fn vec3_approx_eq(a: Vec3, b: Vec3) -> bool {
    approx_eq(a.x, b.x) && approx_eq(a.y, b.y) && approx_eq(a.z, b.z)
}

#[test]
fn root_identity_propagation() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());

    world.propagate_transforms_3d();

    let global = world
        .get_component::<WorldTransform3D>(entity)
        .expect("WorldTransform3D should be present after propagation");
    assert!(vec3_approx_eq(global.position.to_glam(), Vec3::ZERO));
    assert!(vec3_approx_eq(global.scale.to_glam(), Vec3::ONE));
}

#[test]
fn root_with_offset() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(
        entity,
        Transform3D {
            position: Vector3::new(1.0, 2.0, 3.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );

    world.propagate_transforms_3d();

    let global = world
        .get_component::<WorldTransform3D>(entity)
        .expect("WorldTransform3D should be present");
    assert!(vec3_approx_eq(global.position.to_glam(), Vec3::new(1.0, 2.0, 3.0)));
}

#[test]
fn single_child_translation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform3D {
            position: Vector3::new(10.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform3D {
            position: Vector3::new(5.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();

    let global = world
        .get_component::<WorldTransform3D>(child)
        .expect("Child should have WorldTransform3D");
    assert!(vec3_approx_eq(global.position.to_glam(), Vec3::new(15.0, 0.0, 0.0)));
}

#[test]
fn two_level_hierarchy() {
    let mut world = setup_world();

    let grandparent = world.spawn();
    world.add_component(
        grandparent,
        Transform3D {
            position: Vector3::new(1.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform3D {
            position: Vector3::new(2.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );
    world.add_component(parent, Parent(grandparent));
    world.add_component(grandparent, Children(SmallVec::from_slice(&[parent])));

    let child = world.spawn();
    world.add_component(
        child,
        Transform3D {
            position: Vector3::new(3.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();

    let global = world
        .get_component::<WorldTransform3D>(child)
        .expect("Child should have WorldTransform3D");
    assert!(vec3_approx_eq(global.position.to_glam(), Vec3::new(6.0, 0.0, 0.0)));
}

#[test]
fn rotation_propagation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform3D {
            position: Vector3::ZERO,
            rotation: Quat::from_rotation_y(FRAC_PI_2).to_script(),
            scale: Vector3::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform3D {
            position: Vector3::new(1.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();

    let global = world
        .get_component::<WorldTransform3D>(child)
        .expect("Child should have WorldTransform3D");
    assert!(
        vec3_approx_eq(global.position.to_glam(), Vec3::new(0.0, 0.0, -1.0)),
        "Expected (0, 0, -1), got {:?}",
        global.position
    );
}

#[test]
fn scale_inheritance() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        Transform3D {
            position: Vector3::ZERO,
            rotation: Quaternion::IDENTITY,
            scale: Vector3::new(2.0, 2.0, 2.0),
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        Transform3D {
            position: Vector3::new(1.0, 1.0, 1.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_3d();

    let global = world
        .get_component::<WorldTransform3D>(child)
        .expect("Child should have WorldTransform3D");
    assert!(
        vec3_approx_eq(global.position.to_glam(), Vec3::new(2.0, 2.0, 2.0)),
        "Expected position (2, 2, 2), got {:?}",
        global.position
    );
    assert!(
        vec3_approx_eq(global.scale.to_glam(), Vec3::new(2.0, 2.0, 2.0)),
        "Expected scale (2, 2, 2), got {:?}",
        global.scale
    );
}

#[test]
fn skips_entities_without_local_transform() {
    let mut world = setup_world();

    let entity = world.spawn();
    world.add_component(entity, WorldTransform3D::identity());

    world.propagate_transforms_3d();

    let global = world
        .get_component::<WorldTransform3D>(entity)
        .expect("WorldTransform3D should still be present");
    assert!(vec3_approx_eq(global.position.to_glam(), Vec3::ZERO));
    assert!(vec3_approx_eq(global.scale.to_glam(), Vec3::ONE));
}

#[test]
fn no_parent_treated_as_root() {
    let mut world = setup_world();

    let e1 = world.spawn();
    world.add_component(
        e1,
        Transform3D {
            position: Vector3::new(1.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );

    let e2 = world.spawn();
    world.add_component(
        e2,
        Transform3D {
            position: Vector3::new(0.0, 2.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );

    world.propagate_transforms_3d();

    let g1 = world
        .get_component::<WorldTransform3D>(e1)
        .expect("e1 should have WorldTransform3D");
    let g2 = world
        .get_component::<WorldTransform3D>(e2)
        .expect("e2 should have WorldTransform3D");

    assert!(vec3_approx_eq(g1.position.to_glam(), Vec3::new(1.0, 0.0, 0.0)));
    assert!(vec3_approx_eq(g2.position.to_glam(), Vec3::new(0.0, 2.0, 0.0)));
}

#[test]
fn multiple_independent_roots() {
    let mut world = setup_world();

    let root_a = world.spawn();
    world.add_component(
        root_a,
        Transform3D {
            position: Vector3::new(10.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );

    let child_a = world.spawn();
    world.add_component(
        child_a,
        Transform3D {
            position: Vector3::new(1.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );
    world.add_component(child_a, Parent(root_a));
    world.add_component(root_a, Children(SmallVec::from_slice(&[child_a])));

    let root_b = world.spawn();
    world.add_component(
        root_b,
        Transform3D {
            position: Vector3::new(0.0, 20.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );

    let child_b = world.spawn();
    world.add_component(
        child_b,
        Transform3D {
            position: Vector3::new(0.0, 5.0, 0.0),
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        },
    );
    world.add_component(child_b, Parent(root_b));
    world.add_component(root_b, Children(SmallVec::from_slice(&[child_b])));

    world.propagate_transforms_3d();

    let ga = world
        .get_component::<WorldTransform3D>(child_a)
        .expect("child_a should have WorldTransform3D");
    let gb = world
        .get_component::<WorldTransform3D>(child_b)
        .expect("child_b should have WorldTransform3D");

    assert!(vec3_approx_eq(ga.position.to_glam(), Vec3::new(11.0, 0.0, 0.0)));
    assert!(vec3_approx_eq(gb.position.to_glam(), Vec3::new(0.0, 25.0, 0.0)));
}

#[test]
fn combine_identity_is_noop() {
    let identity_global = WorldTransform3D::identity();
    let identity_local = Transform3D::identity();

    let local_with_offset = Transform3D {
        position: Vector3::new(3.0, 4.0, 5.0),
        rotation: Quaternion::IDENTITY,
        scale: Vector3::ONE,
    };

    let result = combine(&identity_global, &local_with_offset);
    assert!(
        vec3_approx_eq(result.position.to_glam(), local_with_offset.position.to_glam()),
        "combine(identity_global, local) position should match local"
    );
    assert!(
        vec3_approx_eq(result.scale.to_glam(), local_with_offset.scale.to_glam()),
        "combine(identity_global, local) scale should match local"
    );

    let global_with_offset = WorldTransform3D {
        position: Vector3::new(7.0, 8.0, 9.0),
        rotation: Quaternion::IDENTITY,
        scale: Vector3::ONE,
    };

    let result2 = combine(&global_with_offset, &identity_local);
    assert!(
        vec3_approx_eq(result2.position.to_glam(), global_with_offset.position.to_glam()),
        "combine(global, identity_local) position should match global"
    );
    assert!(
        vec3_approx_eq(result2.scale.to_glam(), global_with_offset.scale.to_glam()),
        "combine(global, identity_local) scale should match global"
    );
}

#[test]
fn serde_round_trip_local_transform() {
    let lt = Transform3D {
        position: Vector3::new(1.0, 2.0, 3.0),
        rotation: Quaternion::new(0.0, 0.0, 0.0, 1.0),
        scale: Vector3::new(1.0, 1.0, 1.0),
    };
    let toml_str = toml::to_string(&lt).unwrap();
    let deserialized: Transform3D = toml::from_str(&toml_str).unwrap();
    assert_eq!(lt, deserialized);
}

#[test]
fn serde_round_trip_global_transform() {
    let gt = WorldTransform3D {
        position: Vector3::new(4.0, 5.0, 6.0),
        rotation: Quaternion::new(0.0, 0.707, 0.0, 0.707),
        scale: Vector3::new(2.0, 2.0, 2.0),
    };
    let toml_str = toml::to_string(&gt).unwrap();
    let deserialized: WorldTransform3D = toml::from_str(&toml_str).unwrap();
    assert_eq!(gt, deserialized);
}
