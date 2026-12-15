use acacia_core::AssetRef;
use acacia_loader::Handle;
use acacia_particles2d::{
    CpuParticleSystem2D, GpuParticleSystem2D, Particle2D, ParticleCollisionEvent2D, ParticleDeathEvent2D,
    ParticleEmitParams2D, ParticleSystemFinishedEvent2D,
};
use acacia_value::Value;
use acacia_vfx::{
    Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameters,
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
            &ParticleParameters,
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
        let _: fn(&$name) -> &[ParticleDeathEvent2D] = <$name>::death_events;
        let _: fn(&$name) -> &[ParticleCollisionEvent2D] = <$name>::collision_events;
        let _: fn(&$name, &mut Vec<Particle<$vec>>) = <$name>::get_particles;
        let _: fn(&mut $name, &[Particle<$vec>]) -> u32 = <$name>::set_particles;
        let _: fn(&mut $name, Vec<Particle<$vec>>) -> u32 = <$name>::set_particles_from;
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
fn the_2d_emitter_api_is_locked() {
    lock_emitter!(CpuParticleSystem2D, glam::Vec2, f32, ParticleBackend::Cpu);
    lock_cpu_emitter!(CpuParticleSystem2D, glam::Vec2);
    lock_emitter!(GpuParticleSystem2D, glam::Vec2, f32, ParticleBackend::Gpu);
    lock_records!(glam::Vec2);
    let _: ParticleEmitParams2D = ParticleEmitParams::<glam::Vec2>::new();
    let _: Particle2D = Particle::<glam::Vec2>::new(glam::Vec2::ZERO, glam::Vec2::ZERO, 1.0);
}

#[test]
fn events_name_their_emitter_in_two_dimensions() {
    let emitter = acacia_core::Entity::new(7, 1);
    let death = ParticleDeathEvent2D::new(emitter, glam::Vec2::new(1.0, 2.0), glam::Vec2::NEG_Y, 2.5);
    assert_eq!(death.position, glam::Vec2::new(1.0, 2.0));
    assert_eq!(death.lifetime, 2.5);
    assert_eq!(death.emitter, emitter);
    let hit = ParticleCollisionEvent2D::new(emitter, glam::Vec2::ZERO, glam::Vec2::Y, Some(emitter));
    assert_eq!(hit.collided_node, Some(emitter));
    assert_eq!(
        ParticleCollisionEvent2D::new(emitter, glam::Vec2::ZERO, glam::Vec2::Y, None).collided_node,
        None
    );
    assert_eq!(ParticleSystemFinishedEvent2D::new(emitter).emitter, emitter);
}

#[test]
fn emit_queues_pending_and_accumulates() {
    let mut emitter = CpuParticleSystem2D::new(Handle::new(acacia_core::AssetId::new()));
    emitter.max_particles = 5;
    // emit no longer spawns directly; it accumulates a pending count that
    // the simulate step drains (and caps at max_particles).
    emitter.emit(10);
    assert_eq!(emitter.particle_count(), 0);
    assert_eq!(emitter.pending_emit(), 10);
    // Repeated calls in one frame add up.
    emitter.emit(3);
    assert_eq!(emitter.pending_emit(), 13);
}

#[test]
fn emitter_2d_constructs_and_plays() {
    let id = acacia_core::AssetId::new();
    let emitter = CpuParticleSystem2D::new(Handle::new(id));
    assert_eq!(emitter.effect.id(), id);
    assert!(emitter.is_playing());
}
