//! Compile-time lock on the supported API: every root item is named here, and
//! the emitter controls are pinned to their exact signatures. A change that
//! breaks this file breaks scripts; it needs a deliberate API decision, not a
//! test fix.

#![allow(unused_imports)]

use acacia_core::AssetRef;
use acacia_loader::Handle;
use acacia_vfx::{
    BlendMode, Burst, CAPABILITIES, CURRENT_SCHEMA, Capability, CollisionConfig, CollisionMode,
    ColorModifier, CullingConfig, Curve, CurveKey, DEFAULT_CPU_BUDGET_BYTES,
    DEFAULT_GLOBAL_PARTICLE_BUDGET, DEFAULT_GPU_BUDGET_BYTES, DecodedEffect, Diagnostic,
    DragModifier, EffectDecodeError, EffectReport, EmissionConfig, EmitFrom, EmitParams,
    EmitterShapeDesc, EmitterState, EventConfig, FinishedAction, ForceModifier, Gradient,
    GravityModifier, InheritModeDesc, InheritVelocityModifier, InitialValues, Lerp,
    LifecycleConfig, LimitVelocityModifier, LodConfig, MeshRef, ModifierDesc, NoiseModifier,
    PARTICLE_SIMULATE_SET, ParameterDecl, ParameterId, ParameterKind, ParameterOverrides,
    ParameterValue, Particle, ParticleBackend, ParticleCollisionEvent, ParticleColor,
    ParticleDeathEvent, ParticleDimension, ParticleEffect, ParticleSystemFinishedEvent,
    ParticleValue, RandomMode, RenderConfig, RenderMode, RotationModifier, SeedMode, Severity,
    ShapeOptions, SimulationSpace, SizeModifier, SortMode, StopBehavior, StretchConfig,
    SubEmitterDesc, SubEmitterEventDesc, TextureSheetModifier, TrailConfig, ValidationTarget,
    ValueType, VelocityModifier, VfxBudget, VfxPlugin, VfxRenderPlugin, decode_effect,
    validate_effect, validate_effect_for,
};
#[cfg(feature = "particles2d")]
use acacia_vfx::{CpuParticleSystem2D, EmitParams2D, GpuParticleSystem2D, Particle2D};
#[cfg(feature = "particles3d")]
use acacia_vfx::{CpuParticleSystem3D, EmitParams3D, GpuParticleSystem3D, Particle3D};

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
        let _: fn(&mut $name, StopBehavior) = <$name>::stop_with;
        let _: fn(&mut $name, bool) = <$name>::restart;
        let _: fn(&mut $name) = <$name>::clear;
        let _: fn(&mut $name, f32, bool) = <$name>::simulate;
        let _: fn(&mut $name, &ParticleEffect, f32, $vec, $rot) = <$name>::simulate_step;

        // Emission.
        let _: fn(&mut $name, u32) = <$name>::emit;
        let _: fn(&mut $name, u32, EmitParams<$vec>) = <$name>::emit_with;
        let _: fn(&$name) -> u32 = <$name>::pending_emit;

        // State.
        let _: fn(&$name) -> EmitterState = <$name>::state;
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
        let _: fn(&mut $name, &str, ParameterValue) = <$name>::set_parameter;
        let _: fn(&$name, &str) -> Option<ParameterValue> = <$name>::parameter;
        let _: fn(&$name, &str) -> bool = <$name>::has_parameter;
        let _: fn(&mut $name, &str) -> bool = <$name>::reset_parameter;

        // Authored fields.
        let emitter = <$name>::default();
        let _: (
            &AssetRef<ParticleEffect>,
            &u64,
            &SeedMode,
            &u32,
            &bool,
            &f32,
            &i32,
            &FinishedAction,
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
        let _: fn(&$name) -> &[ParticleDeathEvent] = <$name>::death_events;
        let _: fn(&$name) -> &[ParticleCollisionEvent] = <$name>::collision_events;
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
        let _: fn() -> EmitParams<$vec> = EmitParams::<$vec>::new;
        let _: fn(EmitParams<$vec>, $vec) -> EmitParams<$vec> = EmitParams::<$vec>::with_position;
        let _: fn(EmitParams<$vec>, $vec) -> EmitParams<$vec> = EmitParams::<$vec>::with_velocity;
        let _: fn(EmitParams<$vec>, f32) -> EmitParams<$vec> = EmitParams::<$vec>::with_lifetime;
        let _: fn(EmitParams<$vec>, f32) -> EmitParams<$vec> = EmitParams::<$vec>::with_size;
        let _: fn(EmitParams<$vec>, f32) -> EmitParams<$vec> = EmitParams::<$vec>::with_rotation;
        let _: fn(EmitParams<$vec>, f32) -> EmitParams<$vec> =
            EmitParams::<$vec>::with_angular_velocity;
        let _: fn(EmitParams<$vec>, glam::Vec4) -> EmitParams<$vec> =
            EmitParams::<$vec>::with_color;
        let _: fn(EmitParams<$vec>) -> EmitParams<$vec> = EmitParams::<$vec>::with_shape_offset;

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
#[cfg(feature = "particles3d")]
fn the_3d_emitter_api_is_locked() {
    lock_emitter!(
        CpuParticleSystem3D,
        glam::Vec3,
        glam::Quat,
        ParticleBackend::Cpu
    );
    lock_cpu_emitter!(CpuParticleSystem3D, glam::Vec3);
    lock_emitter!(
        GpuParticleSystem3D,
        glam::Vec3,
        glam::Quat,
        ParticleBackend::Gpu
    );
    lock_records!(glam::Vec3);
    let _: EmitParams3D = EmitParams::<glam::Vec3>::new();
    let _: Particle3D = Particle::<glam::Vec3>::new(glam::Vec3::ZERO, glam::Vec3::ZERO, 1.0);
}

#[test]
#[cfg(feature = "particles2d")]
fn the_2d_emitter_api_is_locked() {
    lock_emitter!(CpuParticleSystem2D, glam::Vec2, f32, ParticleBackend::Cpu);
    lock_cpu_emitter!(CpuParticleSystem2D, glam::Vec2);
    lock_emitter!(GpuParticleSystem2D, glam::Vec2, f32, ParticleBackend::Gpu);
    lock_records!(glam::Vec2);
    let _: EmitParams2D = EmitParams::<glam::Vec2>::new();
    let _: Particle2D = Particle::<glam::Vec2>::new(glam::Vec2::ZERO, glam::Vec2::ZERO, 1.0);
}

#[test]
fn the_lifecycle_enums_keep_their_defaults() {
    assert_eq!(StopBehavior::default(), StopBehavior::StopEmitting);
    assert_eq!(SeedMode::default(), SeedMode::Fixed);
    assert_eq!(FinishedAction::default(), FinishedAction::None);
    assert_eq!(ParticleBackend::default(), ParticleBackend::Cpu);
}

#[test]
fn events_name_their_emitter_and_dimension() {
    fn fields(event: &ParticleSystemFinishedEvent) -> (acacia_core::Entity, ParticleDimension) {
        (event.emitter, event.dimension)
    }
    fn death(event: &ParticleDeathEvent) -> (acacia_core::Entity, ParticleDimension) {
        (event.emitter, event.dimension)
    }
    fn collision(event: &ParticleCollisionEvent) -> (acacia_core::Entity, ParticleDimension) {
        (event.emitter, event.dimension)
    }
    let _ = (fields, death, collision);
}

#[test]
fn parameters_are_addressed_by_name_or_id() {
    let _: fn(&str) -> ParameterId = ParameterId::from_name;
    let _: fn(&ParameterDecl) -> ParameterId = ParameterDecl::id;
    let _: fn(&mut ParameterOverrides, &str, ParameterValue) = ParameterOverrides::set;
    let _: fn(&ParameterOverrides, ParameterId) -> Option<ParameterValue> = ParameterOverrides::get;
    let _: fn(&mut ParameterOverrides, ParameterId) -> bool = ParameterOverrides::remove;
    let _: fn(&ParameterValue) -> ParameterKind = ParameterValue::kind;
    assert_eq!(
        ParameterId::from_name("scale"),
        ParameterDecl::new("scale", ParameterValue::Float(1.0)).id()
    );
}

#[test]
fn effects_decode_and_validate_through_the_root() {
    let _: fn(&ParticleEffect) -> EffectReport = validate_effect;
    let report = validate_effect(&ParticleEffect::default());
    let _: &[Diagnostic] = report.diagnostics();
    let _: bool = report.has_errors();
    assert_eq!(CURRENT_SCHEMA, 2);
}

#[test]
fn effects_validate_against_a_backend_through_the_root() {
    let _: fn(&ParticleEffect, ValidationTarget) -> EffectReport = validate_effect_for;
    let _: fn(ParticleBackend, ParticleDimension) -> ValidationTarget = ValidationTarget::new;
    let _: &[Capability] = CAPABILITIES;
    for dimension in [ParticleDimension::D2, ParticleDimension::D3] {
        for backend in [ParticleBackend::Cpu, ParticleBackend::Gpu] {
            let target = ValidationTarget::new(backend, dimension);
            assert_eq!((target.backend, target.dimension), (backend, dimension));
        }
    }
}
