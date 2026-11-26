//! Particle effects for the acacia engine.
//!
//! A [`ParticleEffect`] asset describes what an emitter spawns, how its
//! particles behave and how they draw. A particle system component plays one
//! effect on a node: [`CpuParticleSystem3D`] or [`GpuParticleSystem3D`] in
//! 3D, [`CpuParticleSystem2D`] or [`GpuParticleSystem2D`] in 2D, the type
//! choosing the backend ([`ParticleBackend`]). [`VfxPlugin`] simulates them
//! and [`VfxRenderPlugin`] draws them.
//!
//! The crate root is the whole supported API, frozen as [`spec`] describes.
//! [`unstable`] holds engine tooling hooks that may change in any release.

#![deny(unsafe_code)]
// Without `particles2d` or `particles3d` there is no emitter component, so
// the simulation and render paths compile with nothing to drive them; that
// build serves effect authoring (schema, validation, loading) only.
#![cfg_attr(
    not(any(feature = "particles2d", feature = "particles3d")),
    allow(
        dead_code,
        unused_imports,
        unused_macros,
        unused_mut,
        unused_variables,
        unreachable_code,
        clippy::diverging_sub_expression,
        clippy::never_loop
    )
)]

#[cfg(test)]
#[path = "tests/authored_ledger/mod.rs"]
mod authored_ledger;
mod budget;
mod buffer;
mod compiled;
mod curve;
mod effect;
mod emitter;
mod events;
mod geometry;
mod gpu;
mod instance;
mod kill;
mod loader;
mod lod;
mod mesh_source;
mod node_descriptors;
mod parameters;
#[cfg(feature = "particles2d")]
mod particles2d;
#[cfg(feature = "particles3d")]
mod particles3d;
mod plugin;
mod random;
mod render;
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
mod render_gpu;
#[cfg(feature = "shader-authoring")]
mod shader_registry;
#[cfg(feature = "particles3d")]
mod shape;
mod simulate;
mod space;
mod sub_emitter;
#[cfg(test)]
#[path = "tests/support/mod.rs"]
mod test_support;
mod validate;
mod value;

pub use budget::{
    CullingConfig, DEFAULT_CPU_BUDGET_BYTES, DEFAULT_GLOBAL_PARTICLE_BUDGET,
    DEFAULT_GPU_BUDGET_BYTES, VfxBudget,
};
pub use curve::{Curve, CurveKey, Gradient, Lerp};
pub use effect::{
    BlendMode, Burst, CURRENT_SCHEMA, ColorModifier, DragModifier, EffectDecodeError,
    EmissionConfig, EmitFrom, EmitterShapeDesc, ForceModifier, GravityModifier, InheritModeDesc,
    InheritVelocityModifier, InitialValues, LifecycleConfig, LimitVelocityModifier, MeshRef,
    ModifierDesc, NoiseModifier, ParticleEffect, RenderConfig, RenderMode, RotationModifier,
    ShapeOptions, SimulationSpace, SizeModifier, SortMode, StretchConfig, SubEmitterDesc,
    SubEmitterEventDesc, TextureSheetModifier, TrailConfig, VelocityModifier, decode_effect,
};
pub use emitter::{
    EmitParams, EmitterState, FinishedAction, Particle, ParticleBackend, SeedMode, StopBehavior,
};
pub use events::{
    CollisionConfig, CollisionMode, EventConfig, ParticleCollisionEvent, ParticleDeathEvent,
    ParticleDimension, ParticleSystemFinishedEvent,
};
pub use lod::LodConfig;
pub use parameters::{
    ParameterDecl, ParameterId, ParameterKind, ParameterOverrides, ParameterValue,
};
#[cfg(feature = "particles2d")]
pub use particles2d::{CpuParticleSystem2D, EmitParams2D, GpuParticleSystem2D, Particle2D};
#[cfg(feature = "particles3d")]
pub use particles3d::{CpuParticleSystem3D, EmitParams3D, GpuParticleSystem3D, Particle3D};
pub use plugin::{PARTICLE_SIMULATE_SET, VfxPlugin, VfxRenderPlugin};
pub use validate::{
    CAPABILITIES, Capability, Diagnostic, EffectReport, Severity, ValidationTarget,
    validate_effect, validate_effect_for,
};
pub use value::{ParticleColor, ParticleValue, RandomMode, ValueType};

#[doc = include_str!("../SPEC.md")]
pub mod spec {}

/// Engine tooling hooks: node-descriptor registration for the authoring
/// registry and the shader sources the offline compiler bakes.
///
/// Nothing here is part of the frozen surfaces [`spec`] lists; game code
/// should not depend on it.
#[doc(hidden)]
pub mod unstable {
    pub use crate::node_descriptors::register_emitter_descriptors;
    #[cfg(feature = "particles2d")]
    pub use crate::particles2d::register_particle_system_2d_descriptors;
    #[cfg(feature = "particles3d")]
    pub use crate::particles3d::register_particle_system_3d_descriptors;

    #[cfg(feature = "shader-authoring")]
    pub use crate::shader_registry::*;

    /// What a particle system component is built from:
    /// [`define_particle_system!`](crate::define_particle_system) and the
    /// engine-side contract its expansion implements.
    pub mod component_kit {
        pub use crate::buffer::ParticleVec;
        pub use crate::compiled::CompiledEffectCache;
        pub use crate::emitter::system;
        pub use crate::emitter::{AuthoredParticleSystem, EmitterCore, ParticleSystemComponent};
        pub use crate::events::CollisionProvider;
        pub use crate::geometry::VfxGeometryVertex;
        pub use crate::mesh_source::{
            MeshSampleDataCache, MeshTriangleGpu, SurfaceSamples, VfxMeshSource,
        };
        pub use crate::node_descriptors::{
            ParticleSystemDescriptor, register_particle_system_descriptor,
        };
        pub use crate::plugin::PARTICLE_BUDGET_ACCOUNT_SET;
        pub use crate::render::{
            VfxViewCamera, VfxViewDescriptor, VfxViewRegistry, VfxViewUniform, register_vfx_view,
        };
        #[cfg(any(feature = "particles2d", feature = "particles3d"))]
        pub use crate::render_gpu::{prepare_particle_draw_order, register_gpu_particle_system};
        pub use crate::simulate::{
            ParticleOutputs, SimulationInputs, SimulationResources, simulate_particle_system,
            vfx_budget_account,
        };
        pub use crate::space::SimVec;
    }

    /// Run the GPU particle executor once, as `PreRender` does: replay every
    /// GPU emitter's recorded frame plan on the world's device.
    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
    pub fn run_gpu_particles(world: &mut acacia_ecs::world::World) {
        crate::render_gpu::prepare_gpu_particles_system(world);
    }

    /// Turn the GPU particle alive-count readback off (or back on), as it is
    /// on the web: a finishing GPU system then waits out the longest lifetime
    /// its particles can have. For the completion tests.
    #[cfg(all(
        any(feature = "particles2d", feature = "particles3d"),
        not(target_arch = "wasm32")
    ))]
    pub fn set_gpu_particle_readback(world: &mut acacia_ecs::world::World, enabled: bool) {
        if enabled {
            world.remove_resource::<crate::render_gpu::GpuReadbackOff>();
        } else {
            world.insert_resource(crate::render_gpu::GpuReadbackOff);
        }
    }

    /// The live particles of a [`GpuParticleSystem3D`](crate::GpuParticleSystem3D)
    /// after the last executed frame,
    /// in world space and draw order, read back from the device. Blocks on
    /// the device; for the CPU/GPU parity tests.
    #[cfg(all(feature = "particles3d", not(target_arch = "wasm32")))]
    pub fn read_gpu_particles(
        world: &acacia_ecs::world::World,
        entity: Entity,
    ) -> Option<Vec<crate::Particle3D>> {
        crate::render_gpu::read_gpu_particles(world, entity)
    }

    /// [`read_gpu_particles`] for a
    /// [`GpuParticleSystem2D`](crate::GpuParticleSystem2D).
    #[cfg(all(feature = "particles2d", not(target_arch = "wasm32")))]
    pub fn read_gpu_particles_2d(
        world: &acacia_ecs::world::World,
        entity: Entity,
    ) -> Option<Vec<crate::Particle2D>> {
        crate::render_gpu::read_gpu_particles_2d(world, entity)
    }

    use crate::{
        ParticleCollisionEvent, ParticleDeathEvent, ParticleDimension, ParticleSystemFinishedEvent,
    };
    use acacia_core::Entity;
    use glam::Vec3;

    /// A death event as the simulation reports it, for tests that feed the
    /// event readers. It names [`Entity::PLACEHOLDER`] as its 3D emitter.
    pub fn death_event(position: Vec3, velocity: Vec3, lifetime: f32) -> ParticleDeathEvent {
        ParticleDeathEvent::new(position, velocity, lifetime)
    }

    /// A collision event as the simulation reports it, for tests that feed
    /// the event readers. It names [`Entity::PLACEHOLDER`] as its 3D emitter.
    pub fn collision_event(
        position: Vec3,
        normal: Vec3,
        collided: Option<Entity>,
    ) -> ParticleCollisionEvent {
        ParticleCollisionEvent::new(position, normal, collided)
    }

    /// A finished event as the simulation reports it, for tests that feed
    /// the event readers.
    pub fn finished_event(
        emitter: Entity,
        dimension: ParticleDimension,
    ) -> ParticleSystemFinishedEvent {
        ParticleSystemFinishedEvent::new(emitter, dimension)
    }
}
