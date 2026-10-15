//! Particle effects for the acacia engine.
//!
//! A [`ParticleEffect`] asset describes what an emitter spawns, how its
//! particles behave and how they draw. A [`ParticleSystem3D`] or
//! [`ParticleSystem2D`] component plays one effect on a node, on the CPU or
//! the GPU ([`ParticleBackend`]); [`VfxPlugin`] simulates them and
//! [`VfxRenderPlugin`] draws them.
//!
//! The crate root is the whole supported API. [`unstable`] holds engine
//! tooling hooks that may change in any release.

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
#[cfg(feature = "particles3d")]
mod gpu;
mod instance;
mod kill;
mod loader;
mod lod;
mod node_descriptors;
mod parameters;
mod plugin;
mod random;
mod render;
#[cfg(feature = "particles3d")]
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
    CullingConfig, VfxBudget, DEFAULT_CPU_BUDGET_BYTES, DEFAULT_GLOBAL_PARTICLE_BUDGET,
};
pub use curve::{Curve, CurveKey, Gradient, Lerp};
pub use effect::{
    decode_effect, BlendMode, Burst, ColorModifier, DecodedEffect, DragModifier, EffectDecodeError,
    EmissionConfig, EmitFrom, EmitterShapeDesc, ForceModifier, GravityModifier, InheritModeDesc,
    InheritVelocityModifier, InitialValues, LifecycleConfig, LimitVelocityModifier, MeshRef,
    ModifierDesc, NoiseModifier, ParticleEffect, RenderConfig, RenderMode, RotationModifier,
    ShapeOptions, SimulationSpace, SizeModifier, SortMode, StretchConfig, SubEmitterDesc,
    SubEmitterEventDesc, TextureSheetModifier, TrailConfig, VelocityModifier, CURRENT_SCHEMA,
};
pub use emitter::{
    EmitParams, EmitterState, FinishedAction, Particle, ParticleAccessError, ParticleBackend,
    SeedMode, StopBehavior,
};
#[cfg(feature = "particles2d")]
pub use emitter::{EmitParams2D, Particle2D, ParticleSystem2D};
#[cfg(feature = "particles3d")]
pub use emitter::{EmitParams3D, Particle3D, ParticleSystem3D};
pub use events::{
    CollisionConfig, CollisionMode, EventConfig, ParticleCollisionEvent, ParticleDeathEvent,
    ParticleDimension, ParticleSystemFinishedEvent,
};
pub use lod::LodConfig;
pub use parameters::{
    ParameterDecl, ParameterId, ParameterKind, ParameterOverrides, ParameterValue,
};
pub use plugin::{VfxPlugin, VfxRenderPlugin, PARTICLE_SIMULATE_SET};
pub use validate::{validate_effect, Diagnostic, EffectReport, Severity};
pub use value::{ParticleColor, ParticleValue, RandomMode, ValueType};

/// Engine tooling hooks: node-descriptor registration for the authoring
/// registry, the GPU shader variant key and the shader sources the offline
/// compiler bakes.
///
/// Nothing here is covered by the crate's stability promise; game code
/// should not depend on it.
#[doc(hidden)]
pub mod unstable {
    pub use crate::node_descriptors::register_emitter_descriptors;
    #[cfg(feature = "particles2d")]
    pub use crate::node_descriptors::register_particle_emitter_2d_descriptor;
    #[cfg(feature = "particles3d")]
    pub use crate::node_descriptors::register_particle_emitter_descriptor;

    #[cfg(feature = "particles3d")]
    pub use crate::gpu::ParticleVariantKey;

    #[cfg(feature = "shader-authoring")]
    pub use crate::shader_registry::*;

    use crate::{ParticleCollisionEvent, ParticleDeathEvent};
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
}
