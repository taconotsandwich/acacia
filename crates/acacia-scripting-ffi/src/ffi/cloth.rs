mod common;

mod colliders;
pub use colliders::{acacia_cloth_add_capsule_collider, acacia_cloth_add_sphere_collider};

mod config;
pub use config::{
    acacia_cloth_set_bend_stiffness, acacia_cloth_set_coefficients, acacia_cloth_set_damping,
    acacia_cloth_set_external_acceleration, acacia_cloth_set_friction,
    acacia_cloth_set_self_collision_distance, acacia_cloth_set_solver_frequency,
    acacia_cloth_set_stretch_stiffness, acacia_cloth_set_use_gravity,
    acacia_cloth_set_world_collision_distance,
};

#[cfg(test)]
mod tests;
