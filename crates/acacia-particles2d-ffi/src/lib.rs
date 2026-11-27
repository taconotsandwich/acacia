//! The 2D particle systems' managed C ABI.
//!
//! The `acacia_particle_system2d_*` exports drive a `CpuParticleSystem2D` or
//! `GpuParticleSystem2D`, named by a backend byte, and the
//! `acacia_particle_*2d_events_read` readers copy out the frame's death,
//! collision and finished events that 2D systems emitted. The descriptor is
//! `api/particle_system2d.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`; the shared value types stay in the core catalog's
//! `particle_system.toml`.

mod component_probe;

mod particle_events;
pub use particle_events::{
    acacia_particle_collision2d_events_read, acacia_particle_death2d_events_read,
    acacia_particle_finished2d_events_read,
};

mod particle_system;
pub use particle_system::{
    acacia_particle_system2d_clear, acacia_particle_system2d_emit,
    acacia_particle_system2d_emit_with, acacia_particle_system2d_get,
    acacia_particle_system2d_get_parameter, acacia_particle_system2d_get_particles,
    acacia_particle_system2d_get_status, acacia_particle_system2d_has_parameter,
    acacia_particle_system2d_pause, acacia_particle_system2d_play,
    acacia_particle_system2d_reset_parameter, acacia_particle_system2d_restart,
    acacia_particle_system2d_set, acacia_particle_system2d_set_parameter,
    acacia_particle_system2d_set_particles, acacia_particle_system2d_simulate,
    acacia_particle_system2d_stop,
};

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "particles2d",
    exports: [
        acacia_particle_collision2d_events_read,
        acacia_particle_death2d_events_read,
        acacia_particle_finished2d_events_read,
        acacia_particle_system2d_clear,
        acacia_particle_system2d_emit,
        acacia_particle_system2d_emit_with,
        acacia_particle_system2d_get,
        acacia_particle_system2d_get_parameter,
        acacia_particle_system2d_get_particles,
        acacia_particle_system2d_get_status,
        acacia_particle_system2d_has_parameter,
        acacia_particle_system2d_pause,
        acacia_particle_system2d_play,
        acacia_particle_system2d_reset_parameter,
        acacia_particle_system2d_restart,
        acacia_particle_system2d_set,
        acacia_particle_system2d_set_parameter,
        acacia_particle_system2d_set_particles,
        acacia_particle_system2d_simulate,
        acacia_particle_system2d_stop,
    ],
}

#[cfg(test)]
mod tests;
