//! FFI exports for the `Cloth` component acacia-cloth owns.
//!
//! Scripts tune the solver -- stiffness, damping, friction, gravity, collision
//! distances, substep count and the per-vertex skinning coefficients -- and
//! maintain the list of sphere and capsule colliders the cloth is skinned
//! against. A collider names the entity that carries it and the shape in that
//! entity's local space; the world-space set the solver reads is derived from
//! the pair every tick. Every entry point validates its arguments before it
//! touches the world, so a rejected call leaves
//! [`ClothData`](acacia_cloth::ClothData) exactly as it was, and all of them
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

mod colliders;
pub use colliders::{
    acacia_cloth_add_capsule_collider, acacia_cloth_add_sphere_collider,
    acacia_cloth_clear_colliders, acacia_cloth_remove_collider,
};

mod config;
pub use config::{
    acacia_cloth_set_bend_stiffness, acacia_cloth_set_coefficients, acacia_cloth_set_damping,
    acacia_cloth_set_external_acceleration, acacia_cloth_set_friction,
    acacia_cloth_set_self_collision_distance, acacia_cloth_set_solver_frequency,
    acacia_cloth_set_stretch_stiffness, acacia_cloth_set_use_gravity,
    acacia_cloth_set_world_collision_distance,
};

mod component_probe;

acacia_scripting_core::domain_ffi_exports! {
    domain: "cloth",
    exports: [
        acacia_cloth_add_capsule_collider,
        acacia_cloth_add_sphere_collider,
        acacia_cloth_clear_colliders,
        acacia_cloth_remove_collider,
        acacia_cloth_set_bend_stiffness,
        acacia_cloth_set_coefficients,
        acacia_cloth_set_damping,
        acacia_cloth_set_external_acceleration,
        acacia_cloth_set_friction,
        acacia_cloth_set_self_collision_distance,
        acacia_cloth_set_solver_frequency,
        acacia_cloth_set_stretch_stiffness,
        acacia_cloth_set_use_gravity,
        acacia_cloth_set_world_collision_distance,
    ],
}

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

pub mod ffi_types {
    include!("ffi_types_cloth.rs");
}
