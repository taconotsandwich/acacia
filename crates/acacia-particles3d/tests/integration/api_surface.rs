//! Compile-time lock on the supported API: every root item is named here, and
//! the emitter controls are pinned to their exact signatures. A change that
//! breaks this file breaks scripts; it needs a deliberate API decision, not a
//! test fix.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetRef, ClockId};
use acacia_loader::Handle;
use acacia_particles3d::{
    CpuParticleSystem3D, GpuParticleSystem3D, Particle3D, ParticleCollisionEvent3D, ParticleDeathEvent3D,
    ParticleEmitParams3D, ParticleSystem3D, ParticleSystemFinishedEvent3D,
};
use acacia_vfx::{
    Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameters,
    ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
};

/// Pin the controls every particle system shares. `$vec` is its vector type,
/// `$rot` its rotation type and `$backend` the backend it runs on.
macro_rules! lock_emitter {
    ($name:ty, $vec:ty, $rot:ty, $spin:ty, $backend:path) => {{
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
        let _: fn(&mut $name, u32, ParticleEmitParams<$vec, $rot, $spin>) = <$name>::emit_with;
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
        let _: fn(&$name) -> ParticleParameters<'_> = <$name>::parameters;
        let _: fn(&mut $name) -> ParticleParametersMut<'_> = <$name>::parameters_mut;

        // Authored field accessors.
        let emitter = <$name>::default();
        let _: (
            AssetRef<ParticleEffect>,
            u64,
            ParticleSeedMode,
            u32,
            bool,
            f32,
            SortLayer,
            SortOrder,
            ParticleFinishedAction,
        ) = (
            emitter.effect(),
            emitter.seed(),
            emitter.seed_mode(),
            emitter.max_particles(),
            emitter.auto_play(),
            emitter.simulation_speed(),
            emitter.sort_layer(),
            emitter.sort_order(),
            emitter.finished_action(),
        );
    }};
}

/// Pin the handle over either backend: built from either component, it
/// names its backend and carries the controls both backends share.
macro_rules! lock_handle {
    ($handle:ident, $cpu:ty, $gpu:ty, $vec:ty, $rot:ty, $spin:ty) => {{
        let _: fn(&'static mut $cpu) -> $handle<'static> = $handle::Cpu;
        let _: fn(&'static mut $gpu) -> $handle<'static> = $handle::Gpu;
        let _: fn(&'static mut $cpu) -> $handle<'static> = <$handle<'static> as From<&'static mut $cpu>>::from;
        let _: fn(&'static mut $gpu) -> $handle<'static> = <$handle<'static> as From<&'static mut $gpu>>::from;
        let _: fn(&$handle<'static>) -> ParticleBackend = $handle::backend;

        // Settings.
        let _: fn(&$handle<'static>) -> AssetRef<ParticleEffect> = $handle::effect;
        let _: fn(&mut $handle<'static>, AssetRef<ParticleEffect>) = $handle::set_effect;
        let _: fn(&$handle<'static>) -> u64 = $handle::seed;
        let _: fn(&mut $handle<'static>, u64) = $handle::set_seed;
        let _: fn(&$handle<'static>) -> ParticleSeedMode = $handle::seed_mode;
        let _: fn(&mut $handle<'static>, ParticleSeedMode) = $handle::set_seed_mode;
        let _: fn(&$handle<'static>) -> u32 = $handle::max_particles;
        let _: fn(&mut $handle<'static>, u32) = $handle::set_max_particles;
        let _: fn(&$handle<'static>) -> bool = $handle::auto_play;
        let _: fn(&mut $handle<'static>, bool) = $handle::set_auto_play;
        let _: fn(&$handle<'static>) -> f32 = $handle::simulation_speed;
        let _: fn(&mut $handle<'static>, f32) = $handle::set_simulation_speed;
        let _: fn(&$handle<'static>) -> SortLayer = $handle::sort_layer;
        let _: fn(&mut $handle<'static>, SortLayer) = $handle::set_sort_layer;
        let _: fn(&$handle<'static>) -> SortOrder = $handle::sort_order;
        let _: fn(&mut $handle<'static>, SortOrder) = $handle::set_sort_order;
        let _: fn(&$handle<'static>) -> ClockId = $handle::clock;
        let _: fn(&mut $handle<'static>, ClockId) = $handle::set_clock;
        let _: fn(&$handle<'static>) -> ParticleFinishedAction = $handle::finished_action;
        let _: fn(&mut $handle<'static>, ParticleFinishedAction) = $handle::set_finished_action;

        // Playback and emission.
        let _: fn(&mut $handle<'static>) = $handle::play;
        let _: fn(&mut $handle<'static>) = $handle::pause;
        let _: fn(&mut $handle<'static>) = $handle::stop;
        let _: fn(&mut $handle<'static>, ParticleStopBehavior) = $handle::stop_with;
        let _: fn(&mut $handle<'static>, bool) = $handle::restart;
        let _: fn(&mut $handle<'static>) = $handle::clear;
        let _: fn(&mut $handle<'static>, f32, bool) = $handle::simulate;
        let _: fn(&mut $handle<'static>, &ParticleEffect, f32, $vec, $rot) = $handle::simulate_step;
        let _: fn(&mut $handle<'static>, u32) = $handle::emit;
        let _: fn(&mut $handle<'static>, u32, ParticleEmitParams<$vec, $rot, $spin>) = $handle::emit_with;
        let _: fn(&$handle<'static>) -> u32 = $handle::pending_emit;

        // State and parameters.
        let _: fn(&$handle<'static>) -> ParticleSystemState = $handle::state;
        let _: fn(&$handle<'static>) -> bool = $handle::is_playing;
        let _: fn(&$handle<'static>) -> bool = $handle::is_paused;
        let _: fn(&$handle<'static>) -> bool = $handle::is_stopped;
        let _: fn(&$handle<'static>) -> bool = $handle::is_emitting;
        let _: fn(&$handle<'static>) -> bool = $handle::is_alive;
        let _: fn(&$handle<'static>) -> u32 = $handle::particle_count;
        let _: fn(&$handle<'static>) -> u32 = $handle::sub_emitter_particle_count;
        let _: fn(&$handle<'static>) -> f32 = $handle::playback_time;
        let _: fn(&'static $handle<'static>) -> ParticleParameters<'static> = $handle::parameters;
        let _: fn(&'static mut $handle<'static>) -> ParticleParametersMut<'static> = $handle::parameters_mut;
    }};
}

/// Pin what only a CPU particle system has: particle access.
macro_rules! lock_cpu_emitter {
    ($name:ty, $vec:ty, $rot:ty, $spin:ty) => {{
        let _: fn(&$name, &mut Vec<Particle<$vec, $rot, $spin>>) -> usize = <$name>::particles_into;
        let _: fn(&mut $name, &[Particle<$vec, $rot, $spin>]) -> u32 = <$name>::set_particles;
        let _: fn(&mut $name, Vec<Particle<$vec, $rot, $spin>>) -> u32 = <$name>::set_particles_from;
        let _ = |system: &$name| -> usize { system.particles().len() };
    }};
}

/// Pin the emit-parameter builder and the particle record for one vector
/// type.
macro_rules! lock_records {
    ($vec:ty, $rot:ty, $spin:ty) => {{
        let _: fn() -> ParticleEmitParams<$vec, $rot, $spin> = ParticleEmitParams::<$vec, $rot, $spin>::new;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, $vec) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_position;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, $vec) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_velocity;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, f32) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_lifetime;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, f32) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_size;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, $rot) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_rotation;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, $spin) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_angular_velocity;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, glam::Vec4) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_color;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>, glam::Vec4) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_custom_data;
        let _: fn(ParticleEmitParams<$vec, $rot, $spin>) -> ParticleEmitParams<$vec, $rot, $spin> =
            ParticleEmitParams::<$vec, $rot, $spin>::with_shape_offset;

        let _: fn($vec, $vec, f32) -> Particle<$vec, $rot, $spin> = Particle::<$vec, $rot, $spin>::new;
        let particle = Particle::<$vec, $rot, $spin>::new(<$vec>::ZERO, <$vec>::ZERO, 1.0);
        let _: ($vec, $vec, f32, f32, glam::Vec4, f32, $rot, $spin, glam::Vec4) = (
            particle.position,
            particle.velocity,
            particle.age,
            particle.lifetime,
            particle.color,
            particle.size,
            particle.rotation,
            particle.angular_velocity,
            particle.custom_data,
        );
    }};
}

#[test]
fn the_3d_emitter_api_is_locked() {
    lock_emitter!(
        CpuParticleSystem3D,
        glam::Vec3,
        glam::Quat,
        glam::Vec3,
        ParticleBackend::Cpu
    );
    lock_cpu_emitter!(CpuParticleSystem3D, glam::Vec3, glam::Quat, glam::Vec3);
    lock_emitter!(
        GpuParticleSystem3D,
        glam::Vec3,
        glam::Quat,
        glam::Vec3,
        ParticleBackend::Gpu
    );
    lock_handle!(
        ParticleSystem3D,
        CpuParticleSystem3D,
        GpuParticleSystem3D,
        glam::Vec3,
        glam::Quat,
        glam::Vec3
    );
    lock_records!(glam::Vec3, glam::Quat, glam::Vec3);
    let _: ParticleEmitParams3D = ParticleEmitParams::<glam::Vec3, glam::Quat, glam::Vec3>::new();
    let _: Particle3D = Particle::<glam::Vec3, glam::Quat, glam::Vec3>::new(glam::Vec3::ZERO, glam::Vec3::ZERO, 1.0);
}

#[test]
fn events_keep_their_3d_vectors_and_emitter() {
    let _: fn(acacia_core::Entity, glam::Vec3, glam::Vec3, f32) -> ParticleDeathEvent3D = ParticleDeathEvent3D::new;
    let _: fn(acacia_core::Entity, glam::Vec3, glam::Vec3, Option<acacia_core::Entity>) -> ParticleCollisionEvent3D =
        ParticleCollisionEvent3D::new;
    let _: fn(acacia_core::Entity) -> ParticleSystemFinishedEvent3D = ParticleSystemFinishedEvent3D::new;
}
