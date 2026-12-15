//! Compile-time lock on the supported API: every root item is named here, and
//! the emitter controls are pinned to their exact signatures. A change that
//! breaks this file breaks scripts; it needs a deliberate API decision, not a
//! test fix.

use acacia_core::AssetRef;
use acacia_loader::Handle;
use acacia_particles3d::{
    CpuParticleSystem3D, GpuParticleSystem3D, Particle3D, ParticleCollisionEvent3D, ParticleDeathEvent3D,
    ParticleEmitParams3D, ParticleSystemFinishedEvent3D,
};
use acacia_value::Value;
use acacia_vfx::{
    ParameterOverrides, Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction,
    ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
};

/// Pin the controls every particle system shares. `$vec` is its vector type,
/// `$rot` its rotation type and `$backend` the backend it runs on.
macro_rules! lock_emitter {
    ($name:ty, $vec:ty, $rot:ty, $backend:path) => {{
        // Construction.
        let _: fn(AssetRef<ParticleEffect>, u64, u32, bool) -> $name = <$name>::from_authored;
        let _: fn(Handle<ParticleEffect>) -> $name = <$name>::new;
        let _: fn(AssetRef<ParticleEffect>) -> $name = <$name>::from_ref;

        // Playback.
        let _: fn(&mut $name) = <$name>::play;
        let _: fn(&mut $name) = <$name>::pause;
        let _: fn(&mut $name) = <$name>::stop;
        let _: fn(&mut $name, ParticleStopBehavior) = <$name>::stop_with;
        let _: fn(&mut $name, bool) = <$name>::restart;
        let _: fn(&mut $name) = <$name>::clear;
        let _: fn(&mut $name, f32, bool) = <$name>::simulate;
        let _: fn(&mut $name, &ParticleEffect, f32, $vec, $rot) = <$name>::simulate_step;

        // Emission.
        let _: fn(&mut $name, u32) = <$name>::emit;
        let _: fn(&mut $name, u32, ParticleEmitParams<$vec>) = <$name>::emit_with;
        let _: fn(&$name) -> u32 = <$name>::pending_emit;

        // State.
        let _: fn(&$name) -> ParticleSystemState = <$name>::state;
        let _: fn(&$name) -> bool = <$name>::is_playing;
        let _: fn(&$name) -> bool = <$name>::is_paused;
        let _: fn(&$name) -> bool = <$name>::is_stopped;
        let _: fn(&$name) -> bool = <$name>::is_emitting;
        let _: fn(&$name) -> bool = <$name>::is_alive;
        let _: fn(&$name) -> u32 = <$name>::particle_count;
        let _: fn(&$name) -> u32 = <$name>::sub_emitter_particle_count;
        let _: fn(&$name) -> f32 = <$name>::playback_time;
        const _: () = assert!(matches!(<$name>::BACKEND, $backend));

        // Parameters.
        let _: fn(&mut $name, &str, Value) = <$name>::set_parameter;
        let _: fn(&$name, &str) -> Option<Value> = <$name>::parameter;
        let _: fn(&$name, &str) -> bool = <$name>::has_parameter;
        let _: fn(&mut $name, &str) -> bool = <$name>::reset_parameter;

        // Authored fields.
        let emitter = <$name>::default();
        let _: (
            &AssetRef<ParticleEffect>,
            &u64,
            &ParticleSeedMode,
            &u32,
            &bool,
            &f32,
            &i32,
            &ParticleFinishedAction,
            &ParameterOverrides,
        ) = (
            &emitter.effect,
            &emitter.seed,
            &emitter.seed_mode,
            &emitter.max_particles,
            &emitter.auto_play,
            &emitter.simulation_speed,
            &emitter.sorting_order,
            &emitter.finished_action,
            &emitter.parameters,
        );
    }};
}

/// Pin what only a CPU particle system has: its events and particle access.
macro_rules! lock_cpu_emitter {
    ($name:ty, $vec:ty) => {{
        let _: fn(&$name) -> &[ParticleDeathEvent3D] = <$name>::death_events;
        let _: fn(&$name) -> &[ParticleCollisionEvent3D] = <$name>::collision_events;
        let _: fn(&$name, &mut Vec<Particle<$vec>>) = <$name>::read_particles;
        let _: fn(&mut $name, &[Particle<$vec>]) -> u32 = <$name>::write_particles;
        let _: fn(&mut $name, Vec<Particle<$vec>>) -> u32 = <$name>::write_particles_from;
        let _ = |system: &$name| -> usize { system.live_particles().len() };
    }};
}

/// Pin the emit-parameter builder and the particle record for one vector
/// type.
macro_rules! lock_records {
    ($vec:ty) => {{
        let _: fn() -> ParticleEmitParams<$vec> = ParticleEmitParams::<$vec>::new;
        let _: fn(ParticleEmitParams<$vec>, $vec) -> ParticleEmitParams<$vec> =
            ParticleEmitParams::<$vec>::with_position;
        let _: fn(ParticleEmitParams<$vec>, $vec) -> ParticleEmitParams<$vec> =
            ParticleEmitParams::<$vec>::with_velocity;
        let _: fn(ParticleEmitParams<$vec>, f32) -> ParticleEmitParams<$vec> =
            ParticleEmitParams::<$vec>::with_lifetime;
        let _: fn(ParticleEmitParams<$vec>, f32) -> ParticleEmitParams<$vec> = ParticleEmitParams::<$vec>::with_size;
        let _: fn(ParticleEmitParams<$vec>, f32) -> ParticleEmitParams<$vec> =
            ParticleEmitParams::<$vec>::with_rotation;
        let _: fn(ParticleEmitParams<$vec>, f32) -> ParticleEmitParams<$vec> =
            ParticleEmitParams::<$vec>::with_angular_velocity;
        let _: fn(ParticleEmitParams<$vec>, glam::Vec4) -> ParticleEmitParams<$vec> =
            ParticleEmitParams::<$vec>::with_color;
        let _: fn(ParticleEmitParams<$vec>) -> ParticleEmitParams<$vec> = ParticleEmitParams::<$vec>::with_shape_offset;

        let _: fn($vec, $vec, f32) -> Particle<$vec> = Particle::<$vec>::new;
        let particle = Particle::<$vec>::new(<$vec>::ZERO, <$vec>::ZERO, 1.0);
        let _: ($vec, $vec, f32, f32, glam::Vec4, f32, f32, f32) = (
            particle.position,
            particle.velocity,
            particle.age,
            particle.lifetime,
            particle.color,
            particle.size,
            particle.rotation,
            particle.angular_velocity,
        );
    }};
}

#[test]
fn the_3d_emitter_api_is_locked() {
    lock_emitter!(CpuParticleSystem3D, glam::Vec3, glam::Quat, ParticleBackend::Cpu);
    lock_cpu_emitter!(CpuParticleSystem3D, glam::Vec3);
    lock_emitter!(GpuParticleSystem3D, glam::Vec3, glam::Quat, ParticleBackend::Gpu);
    lock_records!(glam::Vec3);
    let _: ParticleEmitParams3D = ParticleEmitParams::<glam::Vec3>::new();
    let _: Particle3D = Particle::<glam::Vec3>::new(glam::Vec3::ZERO, glam::Vec3::ZERO, 1.0);
}

#[test]
fn events_keep_their_3d_vectors_and_emitter() {
    let _: fn(acacia_core::Entity, glam::Vec3, glam::Vec3, f32) -> ParticleDeathEvent3D = ParticleDeathEvent3D::new;
    let _: fn(acacia_core::Entity, glam::Vec3, glam::Vec3, Option<acacia_core::Entity>) -> ParticleCollisionEvent3D =
        ParticleCollisionEvent3D::new;
    let _: fn(acacia_core::Entity) -> ParticleSystemFinishedEvent3D = ParticleSystemFinishedEvent3D::new;
}
