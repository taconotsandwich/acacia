use acacia_core::AssetRef;
use acacia_particles2d::{CpuParticleSystem2D, GpuParticleSystem2D, ParticlePlugin2D};
use acacia_particles2d_ffi::*;
use acacia_rendering_ffi::particle_system_testkit as kit;
use kit::ParticleSystemTestSuite;

const SUITE: ParticleSystemTestSuite = ParticleSystemTestSuite {
    cpu_name: "CpuParticleSystem2D",
    gpu_name: "GpuParticleSystem2D",
    preserves_z: false,
    install_plugin: |app| {
        app.add_plugin(ParticlePlugin2D);
    },
    register_transform: |world| {
        world.register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    },
    set_cpu_effect: |world, entity, effect| {
        world
            .get_component_mut::<CpuParticleSystem2D>(entity)
            .expect("system")
            .set_effect(AssetRef::new(effect));
    },
    set_cpu_max_particles: |world, entity, max_particles| {
        world
            .get_component_mut::<CpuParticleSystem2D>(entity)
            .expect("system")
            .set_max_particles(max_particles);
    },
    get: acacia_particle_system2d_get,
    set: acacia_particle_system2d_set,
    get_status: acacia_particle_system2d_get_status,
    play: acacia_particle_system2d_play,
    pause: acacia_particle_system2d_pause,
    stop: acacia_particle_system2d_stop,
    restart: acacia_particle_system2d_restart,
    clear: acacia_particle_system2d_clear,
    simulate: acacia_particle_system2d_simulate,
    emit: acacia_particle_system2d_emit,
    emit_with: acacia_particle_system2d_emit_with,
    set_parameter: acacia_particle_system2d_set_parameter,
    get_parameter: acacia_particle_system2d_get_parameter,
    has_parameter: acacia_particle_system2d_has_parameter,
    reset_parameter: acacia_particle_system2d_reset_parameter,
    clear_parameters: acacia_particle_system2d_clear_parameters,
    get_clock: acacia_particle_system2d_get_clock,
    set_clock: acacia_particle_system2d_set_clock,
    simulate_step: |entity, backend, effect, dt, position| {
        acacia_particle_system2d_simulate_step(entity, backend, effect, dt, position, 0.0)
    },
    get_particles: acacia_particle_system2d_get_particles,
    set_particles: acacia_particle_system2d_set_particles,
};

#[test]
fn the_clock_crosses_by_name() {
    kit::the_clock_crosses_by_name::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn simulate_step_runs_a_loaded_effect() {
    kit::simulate_step_runs_a_loaded_effect::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn authored_fields_round_trip() {
    kit::authored_fields_round_trip::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn playback_walks_the_lifecycle() {
    kit::playback_walks_the_lifecycle::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn emit_queues_particles_and_clear_drops_them() {
    kit::emit_queues_particles_and_clear_drops_them::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn set_keeps_the_runtime_state() {
    kit::set_keeps_the_runtime_state::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn set_rejects_invalid_fields() {
    kit::set_rejects_invalid_fields::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn unknown_backends_are_invalid_arguments() {
    kit::unknown_backends_are_invalid_arguments::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn the_backend_picks_the_component() {
    kit::the_backend_picks_the_component::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn bad_targets_are_reported() {
    kit::bad_targets_are_reported::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn set_never_inserts_a_missing_system() {
    kit::set_never_inserts_a_missing_system::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn deferred_scope_applies_writes_in_place_and_inserts_nothing() {
    kit::deferred_scope_applies_writes_in_place_and_inserts_nothing::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn parameter_overrides_cross_by_name() {
    kit::parameter_overrides_cross_by_name::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn parameter_arguments_are_checked() {
    kit::parameter_arguments_are_checked::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn particles_of_a_2d_system_lie_in_the_plane() {
    kit::cpu_particles_can_be_written_and_read_back::<CpuParticleSystem2D>(&SUITE);
}

#[test]
fn a_write_keeps_the_first_capped_particles() {
    kit::a_write_keeps_the_first_capped_particles::<CpuParticleSystem2D>(&SUITE);
}

#[test]
fn gpu_particles_cannot_be_read_or_written() {
    kit::gpu_particles_cannot_be_read_or_written::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn particle_buffer_errors_name_the_argument() {
    kit::particle_buffer_errors_name_the_argument::<CpuParticleSystem2D, GpuParticleSystem2D>(&SUITE);
}

#[test]
fn simulate_step_rejects_a_non_finite_rotation() {
    let effect = [0u8; 16];
    let origin = acacia_scripting_core::FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
    for rotation in [f32::NAN, f32::INFINITY] {
        let code = acacia_particle_system2d_simulate_step(
            acacia_scripting_core::FfiEntity(0),
            1,
            Some(&effect),
            0.1,
            origin,
            rotation,
        );
        assert_eq!(code, acacia_scripting_core::StatusCode::InvalidArgument);
        assert!(acacia_scripting_core::error_buffer::peek_last_error().contains("rotation"));
    }
}
