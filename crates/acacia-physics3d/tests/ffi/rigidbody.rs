use acacia_ecs::world::World;

use acacia_physics3d::ffi::rigidbody::{
    acacia_rigidbody3d_add_force, acacia_rigidbody3d_add_force_at_point,
    acacia_rigidbody3d_add_impulse, acacia_rigidbody3d_add_impulse_at_point,
    acacia_rigidbody3d_add_torque, acacia_rigidbody3d_add_torque_impulse, acacia_rigidbody3d_get,
    acacia_rigidbody3d_get_angular_velocity, acacia_rigidbody3d_get_velocity,
    acacia_rigidbody3d_move_position, acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_set,
    acacia_rigidbody3d_set_angular_velocity, acacia_rigidbody3d_set_velocity,
};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{
    FfiBVec3, FfiBodyType3D, FfiEntity, FfiQuat, FfiRigidbody3D, FfiVec3, StatusCode,
};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_enableable_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
    world
}

#[path = "rigidbody/body.rs"]
mod body;
#[path = "rigidbody/deferred.rs"]
mod deferred;
#[path = "rigidbody/forces.rs"]
mod forces;
