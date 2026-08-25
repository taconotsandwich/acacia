use core::f32::consts::FRAC_PI_2;

use glam::Vec2;
use smallvec::SmallVec;

use crate::hierarchy::{Children, Parent};
use crate::world::World;

use super::{combine_2d, GlobalTransform2D, LocalTransform2D};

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

fn vec2_approx_eq(a: Vec2, b: Vec2) -> bool {
    approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
}

#[test]
fn root_identity_propagation() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, LocalTransform2D::identity());

    world.propagate_transforms_2d();

    let global = world
        .get_component::<GlobalTransform2D>(entity)
        .expect("GlobalTransform2D should be present after propagation");
    assert!(vec2_approx_eq(global.position, Vec2::ZERO));
    assert!(vec2_approx_eq(global.scale, Vec2::ONE));
}

#[test]
fn root_with_offset() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(
        entity,
        LocalTransform2D {
            position: Vec2::new(1.0, 2.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    world.propagate_transforms_2d();

    let global = world
        .get_component::<GlobalTransform2D>(entity)
        .expect("GlobalTransform2D should be present");
    assert!(vec2_approx_eq(global.position, Vec2::new(1.0, 2.0)));
}

#[test]
fn single_child_translation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        LocalTransform2D {
            position: Vec2::new(10.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        LocalTransform2D {
            position: Vec2::new(5.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<GlobalTransform2D>(child)
        .expect("Child should have GlobalTransform2D");
    assert!(vec2_approx_eq(global.position, Vec2::new(15.0, 0.0)));
}

#[test]
fn three_level_propagation() {
    let mut world = setup_world();

    let grandparent = world.spawn();
    world.add_component(
        grandparent,
        LocalTransform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let parent = world.spawn();
    world.add_component(
        parent,
        LocalTransform2D {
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
        LocalTransform2D {
            position: Vec2::new(3.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<GlobalTransform2D>(child)
        .expect("Child should have GlobalTransform2D");
    assert!(vec2_approx_eq(global.position, Vec2::new(6.0, 0.0)));
}

#[test]
fn rotation_propagation() {
    let mut world = setup_world();

    let parent = world.spawn();
    world.add_component(
        parent,
        LocalTransform2D {
            position: Vec2::ZERO,
            rotation: FRAC_PI_2, // 90 degrees
            scale: Vec2::ONE,
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        LocalTransform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<GlobalTransform2D>(child)
        .expect("Child should have GlobalTransform2D");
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
        LocalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::new(2.0, 2.0),
        },
    );

    let child = world.spawn();
    world.add_component(
        child,
        LocalTransform2D {
            position: Vec2::new(1.0, 1.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let global = world
        .get_component::<GlobalTransform2D>(child)
        .expect("Child should have GlobalTransform2D");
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
    let identity_global = GlobalTransform2D::identity();
    let identity_local = LocalTransform2D::identity();

    let local_with_offset = LocalTransform2D {
        position: Vec2::new(3.0, 4.0),
        rotation: 0.0,
        scale: Vec2::ONE,
    };

    let result = combine_2d(&identity_global, &local_with_offset);
    assert!(vec2_approx_eq(result.position, local_with_offset.position));
    assert!(vec2_approx_eq(result.scale, local_with_offset.scale));

    let global_with_offset = GlobalTransform2D {
        position: Vec2::new(7.0, 8.0),
        rotation: 0.0,
        scale: Vec2::ONE,
    };

    let result2 = combine_2d(&global_with_offset, &identity_local);
    assert!(vec2_approx_eq(
        result2.position,
        global_with_offset.position
    ));
    assert!(vec2_approx_eq(result2.scale, global_with_offset.scale));
}

#[test]
fn serde_round_trip_local_transform_2d() {
    let lt = LocalTransform2D {
        position: Vec2::new(1.0, 2.0),
        rotation: 0.5,
        scale: Vec2::new(1.0, 1.0),
    };
    let toml_str = toml::to_string(&lt).unwrap();
    let deserialized: LocalTransform2D = toml::from_str(&toml_str).unwrap();
    assert_eq!(lt, deserialized);
}

#[test]
fn serde_round_trip_global_transform_2d() {
    let gt = GlobalTransform2D {
        position: Vec2::new(4.0, 5.0),
        rotation: 1.5,
        scale: Vec2::new(2.0, 2.0),
    };
    let toml_str = toml::to_string(&gt).unwrap();
    let deserialized: GlobalTransform2D = toml::from_str(&toml_str).unwrap();
    assert_eq!(gt, deserialized);
}
