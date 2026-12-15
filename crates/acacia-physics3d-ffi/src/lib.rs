//! FFI exports for the 3D physics components and queries acacia-physics3d
//! owns.
//!
//! Scripts drive rigidbodies, colliders, joints, character controllers, scene
//! queries and the debug-draw configuration through these entry points. Every
//! setter that mutates the world defers during script dispatch through
//! [`script_commands::push_world_command`](acacia_scripting_core::script_commands::push_world_command),
//! with rigidbody and joint writes read back through the scripting-core
//! overlays so a script observes its own pending writes within one callback.
//!
//! The descriptors these are generated from live beside them in `api/`,
//! registered with acacia-bindgen through `API_SOURCE_DIRS`. The table below is
//! the crate's side of the [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/main.rs` asserts it names every export this crate
//! declares. All six descriptor domains share one table because the contract
//! allows a crate exactly one.

pub mod character;
pub mod collider;
mod component_probe;
pub mod conversions;
pub mod joints;
pub mod overlays;
pub mod physics_debug;
pub mod physics_query;
pub mod rigidbody;

use character::{
    acacia_character_controller3d_get_ground_normal, acacia_character_controller3d_get_is_grounded,
    acacia_character_controller3d_get_velocity, acacia_character_controller3d_move_by,
    acacia_character_controller3d_set_skin_width, acacia_character_controller3d_set_slope_limit,
    acacia_character_controller3d_set_step_height,
};
use collider::{
    acacia_box_collider3d_get, acacia_box_collider3d_set, acacia_capsule_collider3d_get, acacia_capsule_collider3d_set,
    acacia_collider_props3d_get, acacia_collider_props3d_set, acacia_collider3d_get_type, acacia_cone_collider_get,
    acacia_cone_collider_set, acacia_cylinder_collider_get, acacia_cylinder_collider_set,
    acacia_heightfield_collider_set, acacia_mesh_collider_set, acacia_sphere_collider_get, acacia_sphere_collider_set,
};
use joints::{acacia_joint3d_get, acacia_joint3d_remove, acacia_joint3d_set};
use physics_debug::{acacia_physics_debug_set_enabled, acacia_physics_debug_set_flags};
use physics_query::{
    acacia_physics3d_boxcast, acacia_physics3d_capsulecast, acacia_physics3d_depenetration,
    acacia_physics3d_get_gravity, acacia_physics3d_overlap_box, acacia_physics3d_overlap_capsule,
    acacia_physics3d_overlap_sphere, acacia_physics3d_point_inside, acacia_physics3d_raycast,
    acacia_physics3d_raycast_all, acacia_physics3d_set_gravity, acacia_physics3d_shapecast,
    acacia_physics3d_spherecast,
};
use rigidbody::{
    acacia_rigidbody3d_add_force, acacia_rigidbody3d_add_force_at_point, acacia_rigidbody3d_add_impulse,
    acacia_rigidbody3d_add_impulse_at_point, acacia_rigidbody3d_add_torque, acacia_rigidbody3d_add_torque_impulse,
    acacia_rigidbody3d_get, acacia_rigidbody3d_get_angular_velocity, acacia_rigidbody3d_get_center_of_mass,
    acacia_rigidbody3d_get_linear_velocity, acacia_rigidbody3d_get_mass, acacia_rigidbody3d_is_sleeping,
    acacia_rigidbody3d_move_position, acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_set,
    acacia_rigidbody3d_set_angular_velocity, acacia_rigidbody3d_set_linear_velocity, acacia_rigidbody3d_sleep,
    acacia_rigidbody3d_wake_up,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "physics3d",
    exports: [
        acacia_box_collider3d_get,
        acacia_box_collider3d_set,
        acacia_capsule_collider3d_get,
        acacia_capsule_collider3d_set,
        acacia_character_controller3d_get_ground_normal,
        acacia_character_controller3d_get_is_grounded,
        acacia_character_controller3d_get_velocity,
        acacia_character_controller3d_move_by,
        acacia_character_controller3d_set_skin_width,
        acacia_character_controller3d_set_slope_limit,
        acacia_character_controller3d_set_step_height,
        acacia_collider3d_get_type,
        acacia_collider_props3d_get,
        acacia_collider_props3d_set,
        acacia_cone_collider_get,
        acacia_cone_collider_set,
        acacia_cylinder_collider_get,
        acacia_cylinder_collider_set,
        acacia_heightfield_collider_set,
        acacia_joint3d_get,
        acacia_joint3d_remove,
        acacia_joint3d_set,
        acacia_physics3d_boxcast,
        acacia_physics3d_capsulecast,
        acacia_physics3d_depenetration,
        acacia_physics_debug_set_enabled,
        acacia_physics_debug_set_flags,
        acacia_physics3d_get_gravity,
        acacia_physics3d_overlap_box,
        acacia_physics3d_overlap_capsule,
        acacia_physics3d_overlap_sphere,
        acacia_physics3d_point_inside,
        acacia_physics3d_raycast,
        acacia_physics3d_raycast_all,
        acacia_physics3d_set_gravity,
        acacia_physics3d_shapecast,
        acacia_physics3d_spherecast,
        acacia_rigidbody3d_add_force,
        acacia_rigidbody3d_add_force_at_point,
        acacia_rigidbody3d_add_impulse,
        acacia_rigidbody3d_add_impulse_at_point,
        acacia_rigidbody3d_add_torque,
        acacia_rigidbody3d_add_torque_impulse,
        acacia_rigidbody3d_get,
        acacia_rigidbody3d_get_angular_velocity,
        acacia_rigidbody3d_get_center_of_mass,
        acacia_rigidbody3d_get_linear_velocity,
        acacia_rigidbody3d_get_mass,
        acacia_rigidbody3d_is_sleeping,
        acacia_rigidbody3d_move_position,
        acacia_rigidbody3d_move_rotation,
        acacia_rigidbody3d_set,
        acacia_rigidbody3d_set_angular_velocity,
        acacia_rigidbody3d_set_linear_velocity,
        acacia_rigidbody3d_sleep,
        acacia_rigidbody3d_wake_up,
        acacia_sphere_collider_get,
        acacia_sphere_collider_set,
        acacia_mesh_collider_set,
    ],
}

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

pub mod ffi_types {
    use acacia_scripting_core::FfiBodyType;
    use glam::Vec3;

    include!("ffi_types_physics3d.rs");
}

#[cfg(test)]
#[path = "tests/ffi_types.rs"]
mod ffi_type_tests;

#[cfg(feature = "test-support")]
pub mod test_support {
    pub use acacia_physics3d::Rigidbody3D;
}
