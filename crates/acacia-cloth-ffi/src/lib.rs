//! FFI exports for the `Cloth` component acacia-cloth owns.
//!
//! Scripts read and tune the solver -- stiffness, damping, friction, gravity,
//! collision distances and substep count. The colliders a cloth collides with are
//! authored on the component as references to `Collider3D` entities, not set
//! from here. Every entry point validates its arguments before it touches the
//! world, so a rejected call leaves
//! [`Cloth`](acacia_cloth::Cloth) exactly as it was, and all of them
//! write through immediately: the cloth solver reads the component on the
//! fixed-update tick, never mid-dispatch.
//!
//! The descriptors these are generated from live beside them in
//! `api/cloth.toml`, registered with acacia-bindgen through `API_SOURCE_DIRS`.
//! The table below is this crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/main.rs` asserts it names every export this crate
//! declares.

mod common;

mod config;
pub use config::{
    acacia_cloth_set_bend_stiffness, acacia_cloth_set_damping, acacia_cloth_set_external_acceleration,
    acacia_cloth_set_friction, acacia_cloth_set_gravity, acacia_cloth_set_self_collision_distance,
    acacia_cloth_set_solver_frequency, acacia_cloth_set_stretch_stiffness, acacia_cloth_set_use_gravity,
    acacia_cloth_set_world_collision_distance,
};

mod get;
pub use get::{
    acacia_cloth_get_bend_stiffness, acacia_cloth_get_damping, acacia_cloth_get_external_acceleration,
    acacia_cloth_get_friction, acacia_cloth_get_gravity, acacia_cloth_get_self_collision_distance,
    acacia_cloth_get_solver_frequency, acacia_cloth_get_stretch_stiffness, acacia_cloth_get_use_gravity,
    acacia_cloth_get_world_collision_distance,
};

mod component_probe;

acacia_scripting_core::domain_ffi_exports! {
    domain: "cloth",
    exports: [
        acacia_cloth_get_bend_stiffness,
        acacia_cloth_get_damping,
        acacia_cloth_get_external_acceleration,
        acacia_cloth_get_friction,
        acacia_cloth_get_gravity,
        acacia_cloth_get_self_collision_distance,
        acacia_cloth_get_solver_frequency,
        acacia_cloth_get_stretch_stiffness,
        acacia_cloth_get_use_gravity,
        acacia_cloth_get_world_collision_distance,
        acacia_cloth_set_bend_stiffness,
        acacia_cloth_set_damping,
        acacia_cloth_set_external_acceleration,
        acacia_cloth_set_friction,
        acacia_cloth_set_gravity,
        acacia_cloth_set_self_collision_distance,
        acacia_cloth_set_solver_frequency,
        acacia_cloth_set_stretch_stiffness,
        acacia_cloth_set_use_gravity,
        acacia_cloth_set_world_collision_distance,
    ],
}

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;
