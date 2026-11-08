use acacia_ecs::World;

use acacia_physics3d::ffi::physics_debug::{
    acacia_physics_debug_set_enabled, acacia_physics_debug_set_flags,
};
use acacia_physics3d::{PhysicsDebugConfig3D, PhysicsDebugFlags3D};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn set_enabled_no_world_returns_error() {
    let status = acacia_physics_debug_set_enabled(1);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_flags_no_world_returns_error() {
    let status = acacia_physics_debug_set_flags(0xFF);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_enabled_with_resource() {
    let mut world = World::new();
    world.insert_resource(PhysicsDebugConfig3D::default());
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| assert!(!world.resource::<PhysicsDebugConfig3D>().enabled));

        let status = acacia_physics_debug_set_enabled(1);
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(world.resource::<PhysicsDebugConfig3D>().enabled));

        let status = acacia_physics_debug_set_enabled(0);
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.resource::<PhysicsDebugConfig3D>().enabled));
    })
    .expect("no world is bound");
}

#[test]
fn set_flags_with_resource() {
    let mut world = World::new();
    world.insert_resource(PhysicsDebugConfig3D::default());
    enter_world(&mut world, |scope| {
        let flags_bits =
            (PhysicsDebugFlags3D::COLLIDER_SHAPES | PhysicsDebugFlags3D::CONTACT_POINTS).bits();
        let status = acacia_physics_debug_set_flags(flags_bits);
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let config = world.resource::<PhysicsDebugConfig3D>();
            assert!(config.flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
            assert!(config.flags.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
            assert!(!config.flags.contains(PhysicsDebugFlags3D::JOINT_ANCHORS));
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_enabled_without_resource_returns_error() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        let status = acacia_physics_debug_set_enabled(1);
        assert_eq!(status, StatusCode::InternalError);
    })
    .expect("no world is bound");
}
