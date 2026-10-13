use acacia_ecs::World;

use acacia_physics3d::ffi::physics_debug::{
    acacia_physics_debug_set_enabled, acacia_physics_debug_set_flags,
};
use acacia_physics3d::{PhysicsDebugConfig3D, PhysicsDebugFlags3D};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;

#[test]
fn set_enabled_no_world_returns_error() {
    clear_world_ptr();
    let status = acacia_physics_debug_set_enabled(1);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_flags_no_world_returns_error() {
    clear_world_ptr();
    let status = acacia_physics_debug_set_flags(0xFF);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_enabled_with_resource() {
    let mut world = World::new();
    world.insert_resource(PhysicsDebugConfig3D::default());
    set_world_ptr(&mut world as *mut World);

    assert!(!world.resource::<PhysicsDebugConfig3D>().enabled);

    let status = acacia_physics_debug_set_enabled(1);
    assert_eq!(status, StatusCode::Ok);
    assert!(world.resource::<PhysicsDebugConfig3D>().enabled);

    let status = acacia_physics_debug_set_enabled(0);
    assert_eq!(status, StatusCode::Ok);
    assert!(!world.resource::<PhysicsDebugConfig3D>().enabled);

    clear_world_ptr();
}

#[test]
fn set_flags_with_resource() {
    let mut world = World::new();
    world.insert_resource(PhysicsDebugConfig3D::default());
    set_world_ptr(&mut world as *mut World);

    let flags_bits =
        (PhysicsDebugFlags3D::COLLIDER_SHAPES | PhysicsDebugFlags3D::CONTACT_POINTS).bits();
    let status = acacia_physics_debug_set_flags(flags_bits);
    assert_eq!(status, StatusCode::Ok);

    let config = world.resource::<PhysicsDebugConfig3D>();
    assert!(config.flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
    assert!(config.flags.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
    assert!(!config.flags.contains(PhysicsDebugFlags3D::JOINT_ANCHORS));

    clear_world_ptr();
}

#[test]
fn set_enabled_without_resource_returns_error() {
    let mut world = World::new();
    set_world_ptr(&mut world as *mut World);

    let status = acacia_physics_debug_set_enabled(1);
    assert_eq!(status, StatusCode::InternalError);

    clear_world_ptr();
}
