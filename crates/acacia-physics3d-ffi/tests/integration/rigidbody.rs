use acacia_ecs::world::World;

use acacia_ffi_abi::Out;
use acacia_physics3d_ffi::ffi_types::FfiBVec3;
use acacia_physics3d_ffi::ffi_types::FfiRigidbody3D;
use acacia_physics3d_ffi::rigidbody::{
    acacia_rigidbody3d_add_force, acacia_rigidbody3d_add_force_at_point, acacia_rigidbody3d_add_impulse,
    acacia_rigidbody3d_add_impulse_at_point, acacia_rigidbody3d_add_torque, acacia_rigidbody3d_add_torque_impulse,
    acacia_rigidbody3d_get, acacia_rigidbody3d_get_angular_velocity, acacia_rigidbody3d_get_linear_velocity,
    acacia_rigidbody3d_move_position, acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_set,
    acacia_rigidbody3d_set_angular_velocity, acacia_rigidbody3d_set_linear_velocity,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiBodyType, FfiEntity, FfiQuat, FfiVec3, StatusCode};

use crate::{ZERO, written};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
    world
}

fn spawn_rigidbody(world: &mut World) -> FfiEntity {
    let entity = world.spawn();
    world.add_component(entity, acacia_physics3d::Rigidbody3D::default());
    entity.into()
}

fn live_rigidbody(gravity_scale: f32) -> FfiRigidbody3D {
    FfiRigidbody3D {
        gravity_scale,
        linear_damping: 0.0,
        angular_damping: 0.0,
        mass_override: 0.0,
        freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
        freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
        body_type: FfiBodyType::DYNAMIC,
        ccd_enabled: 0,
        has_mass_override: 0,
    }
}

mod body;
mod deferred;
mod forces;
