//! The particle domain's managed C ABI.

mod particle_events;
pub use particle_events::{
    acacia_particle_collision_events_read, acacia_particle_death_events_read,
    acacia_particle_finished_events_read,
};

mod particle_system;
pub use particle_system::{
    acacia_particle_system_clear, acacia_particle_system_emit, acacia_particle_system_emit_with,
    acacia_particle_system_get, acacia_particle_system_get_parameter,
    acacia_particle_system_get_particles, acacia_particle_system_get_status,
    acacia_particle_system_has_parameter, acacia_particle_system_pause,
    acacia_particle_system_play, acacia_particle_system_reset_parameter,
    acacia_particle_system_restart, acacia_particle_system_set,
    acacia_particle_system_set_parameter, acacia_particle_system_set_particles,
    acacia_particle_system_simulate, acacia_particle_system_stop,
};

pub fn register() {
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-vfx",
    exports: [
        acacia_particle_collision_events_read,
        acacia_particle_death_events_read,
        acacia_particle_finished_events_read,
        acacia_particle_system_clear,
        acacia_particle_system_emit,
        acacia_particle_system_emit_with,
        acacia_particle_system_get,
        acacia_particle_system_get_parameter,
        acacia_particle_system_get_particles,
        acacia_particle_system_get_status,
        acacia_particle_system_has_parameter,
        acacia_particle_system_pause,
        acacia_particle_system_play,
        acacia_particle_system_reset_parameter,
        acacia_particle_system_restart,
        acacia_particle_system_set,
        acacia_particle_system_set_parameter,
        acacia_particle_system_set_particles,
        acacia_particle_system_simulate,
        acacia_particle_system_stop,
    ],
}
