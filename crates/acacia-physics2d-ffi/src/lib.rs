//! FFI exports for the 2D physics components and queries acacia-physics2d
//! owns.
//!
//! Scripts drive rigidbodies, colliders, joints, character controllers, layers,
//! gravity and scene queries through these entry points. Every setter that
//! mutates the world defers during script dispatch through
//! [`script_commands::push_world_command`](acacia_scripting_core::script_commands::push_world_command),
//! with rigidbody writes read back through the scripting-core overlay so a
//! script observes its own pending writes.
//!
//! The descriptors these are generated from live beside them in `api/`,
//! registered with acacia-bindgen through `API_SOURCE_DIRS`. The table below is
//! the crate's side of the [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/main.rs` asserts it names every export this crate
//! declares. All six descriptor domains share one table because the contract
//! allows a crate exactly one.

pub mod character;
pub mod colliders;
mod component_probe;
pub mod extended_colliders;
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
use colliders::{
    acacia_box_collider2d_get, acacia_box_collider2d_set, acacia_circle_collider_get, acacia_circle_collider_set,
    acacia_collider_props2d_get, acacia_collider_props2d_set, acacia_collider2d_get_type,
};
use extended_colliders::{
    acacia_capsule_collider2d_get, acacia_capsule_collider2d_set, acacia_edge_collider_get_point_count,
    acacia_edge_collider_get_points, acacia_edge_collider_set_points, acacia_polygon_collider_get_vertex_count,
    acacia_polygon_collider_get_vertices, acacia_polygon_collider_set,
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
use test_fixtures::acacia_physics2d_test_world_register_components;

acacia_scripting_core::domain_ffi_exports! {
    domain: "physics2d",
    exports: [
        acacia_box_collider2d_get,
        acacia_box_collider2d_set,
        acacia_capsule_collider2d_get,
        acacia_capsule_collider2d_set,
        acacia_character_controller2d_get_ground_normal,
        acacia_character_controller2d_get_is_grounded,
        acacia_character_controller2d_get_velocity,
        acacia_character_controller2d_move_by,
        acacia_character_controller2d_set_skin_width,
        acacia_character_controller2d_set_slope_limit,
        acacia_character_controller2d_set_step_height,
        acacia_circle_collider_get,
        acacia_circle_collider_set,
        acacia_collider_props2d_get,
        acacia_collider_props2d_set,
        acacia_collider2d_get_type,
        acacia_edge_collider_get_point_count,
        acacia_edge_collider_get_points,
        acacia_edge_collider_set_points,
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
        acacia_physics2d_test_world_register_components,
        acacia_polygon_collider_get_vertex_count,
        acacia_polygon_collider_get_vertices,
        acacia_polygon_collider_set,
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
    use glam::Vec2;

    include!("ffi_types_physics2d.rs");
}

#[cfg(test)]
#[path = "tests/ffi_types.rs"]
mod ffi_type_tests;
