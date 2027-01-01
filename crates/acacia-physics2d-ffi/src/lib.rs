//! FFI exports for the 2D physics components and queries acacia-physics2d
//! owns.
//!
//! Scripts drive rigidbodies, colliders, joints, character controllers, layers,
//! gravity and scene queries through these entry points. Every setter that
//! mutates the world defers during script dispatch through
//! [`script_commands::push_world_command`](acacia_scripting_core::script_commands::push_world_command),
//! with rigidbody, collider and joint writes read back through the
//! scripting-core overlays so a script observes its own pending writes.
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
pub mod gravity;
pub mod joints;
pub mod overlays;
pub mod queries;
pub mod rigidbody;
pub mod test_fixtures;
pub mod types;

use character::{
    acacia_character_controller2d_get_ground_normal, acacia_character_controller2d_get_is_grounded,
    acacia_character_controller2d_get_velocity, acacia_character_controller2d_move_by,
    acacia_character_controller2d_set_skin_width, acacia_character_controller2d_set_slope_limit,
    acacia_character_controller2d_set_step_height,
};
use collider::{
    acacia_collider2d_get_props, acacia_collider2d_get_shape, acacia_collider2d_get_shape_points,
    acacia_collider2d_set_props, acacia_collider2d_set_shape,
};
use gravity::{acacia_physics2d_get_gravity, acacia_physics2d_set_gravity};
use joints::{acacia_joint2d_get, acacia_joint2d_remove, acacia_joint2d_set};
use queries::{
    acacia_physics2d_boxcast, acacia_physics2d_circlecast, acacia_physics2d_depenetration,
    acacia_physics2d_overlap_box, acacia_physics2d_overlap_circle, acacia_physics2d_point_inside,
    acacia_physics2d_raycast, acacia_physics2d_raycast_all, acacia_physics2d_shapecast,
};
use rigidbody::{
    acacia_rigidbody2d_add_force, acacia_rigidbody2d_add_force_at_point, acacia_rigidbody2d_add_impulse,
    acacia_rigidbody2d_add_impulse_at_point, acacia_rigidbody2d_add_torque, acacia_rigidbody2d_add_torque_impulse,
    acacia_rigidbody2d_get, acacia_rigidbody2d_get_angular_velocity, acacia_rigidbody2d_get_linear_velocity,
    acacia_rigidbody2d_set, acacia_rigidbody2d_set_angular_velocity, acacia_rigidbody2d_set_linear_velocity,
    acacia_rigidbody2d_wake_up,
};
use test_fixtures::{
    acacia_physics2d_test_world_attach_collider, acacia_physics2d_test_world_attach_joint,
    acacia_physics2d_test_world_break_joint, acacia_physics2d_test_world_register_components,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "physics2d",
    exports: [
        acacia_character_controller2d_get_ground_normal,
        acacia_character_controller2d_get_is_grounded,
        acacia_character_controller2d_get_velocity,
        acacia_character_controller2d_move_by,
        acacia_character_controller2d_set_skin_width,
        acacia_character_controller2d_set_slope_limit,
        acacia_character_controller2d_set_step_height,
        acacia_collider2d_get_props,
        acacia_collider2d_get_shape,
        acacia_collider2d_get_shape_points,
        acacia_collider2d_set_props,
        acacia_collider2d_set_shape,
        acacia_joint2d_get,
        acacia_joint2d_remove,
        acacia_joint2d_set,
        acacia_physics2d_boxcast,
        acacia_physics2d_circlecast,
        acacia_physics2d_depenetration,
        acacia_physics2d_get_gravity,
        acacia_physics2d_overlap_box,
        acacia_physics2d_overlap_circle,
        acacia_physics2d_point_inside,
        acacia_physics2d_raycast,
        acacia_physics2d_raycast_all,
        acacia_physics2d_set_gravity,
        acacia_physics2d_shapecast,
        acacia_physics2d_test_world_attach_collider,
        acacia_physics2d_test_world_attach_joint,
        acacia_physics2d_test_world_break_joint,
        acacia_physics2d_test_world_register_components,
        acacia_rigidbody2d_add_force,
        acacia_rigidbody2d_add_force_at_point,
        acacia_rigidbody2d_add_impulse,
        acacia_rigidbody2d_add_impulse_at_point,
        acacia_rigidbody2d_add_torque,
        acacia_rigidbody2d_add_torque_impulse,
        acacia_rigidbody2d_get,
        acacia_rigidbody2d_get_angular_velocity,
        acacia_rigidbody2d_get_linear_velocity,
        acacia_rigidbody2d_set,
        acacia_rigidbody2d_set_angular_velocity,
        acacia_rigidbody2d_set_linear_velocity,
        acacia_rigidbody2d_wake_up,
    ],
}

pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&["acacia.physics2d.physicssettings2d"]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

pub mod ffi_types {
    use acacia_core::Vector2;
    use acacia_scripting_core::FfiBodyType;

    include!("ffi_types_physics2d.rs");
}

#[cfg(test)]
#[path = "tests/ffi_types.rs"]
mod ffi_type_tests;
