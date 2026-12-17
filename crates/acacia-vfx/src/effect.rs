//! The [`ParticleEffect`] asset: what an emitter spawns, how its particles
//! behave, and how they draw — independent of dimension and backend.
//!
//! Documented in full on [`ParticleEffect`].

use acacia_core::{Asset, AssetRef, Resource};
use serde::{Deserialize, Serialize};

use crate::budget::CullingConfig;
use crate::events::{CollisionConfig, EventConfig};
use crate::lod::LodConfig;
use crate::parameters::ParameterDecl;

mod emission;
mod initial;
mod lifecycle;
mod modifiers;
mod render;
mod schema;
mod shape;

pub use emission::{Burst, EmissionConfig};
pub use initial::InitialValues;
pub use lifecycle::{LifecycleConfig, SimulationSpace};
pub use modifiers::{
    ColorModifier, DragModifier, ForceModifier, GravityModifier, InheritModeDesc, InheritVelocityModifier,
    LimitVelocityModifier, ModifierDesc, NoiseModifier, RotationModifier, SizeModifier, TextureSheetModifier,
    VelocityModifier,
};
pub use render::{BlendMode, RenderConfig, RenderMode, SortMode, StretchConfig, TrailConfig};
pub use schema::{CURRENT_SCHEMA, EffectDecodeError, decode_effect};
pub use shape::{EmitFrom, EmitterShapeDesc, MeshRef, ShapeOptions};

/// The parent-particle event that releases a sub-emitter's particles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SubEmitterEventDesc {
    /// A parent particle was born.
    Birth,
    /// A parent particle died.
    Death,
    /// A parent particle touched the world.
    Collision,
}

fn default_sub_emitter_count() -> u32 {
    1
}

/// One child effect an effect's particles release, and what releases it.
///
/// Released particles spawn at the parent particle (oriented along its
/// velocity, or the contact normal for a collision) using the child effect's
/// shape and initial values, and live by the child's modifiers. Chains stop
/// after one level: a child's own sub-emitters are not released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SubEmitterDesc {
    /// The parent-particle event that releases this child.
    pub event: SubEmitterEventDesc,
    /// The child effect. A nil or unloaded child releases nothing.
    pub effect: AssetRef<ParticleEffect>,
    /// Child particles released per event.
    #[serde(default = "default_sub_emitter_count")]
    pub count: u32,
}

impl SubEmitterDesc {
    /// Release `count` particles of `effect` on every `event`.
    pub fn new(event: SubEmitterEventDesc, effect: AssetRef<ParticleEffect>, count: u32) -> Self {
        Self { event, effect, count }
    }
}

impl Default for SubEmitterDesc {
    fn default() -> Self {
        Self::new(SubEmitterEventDesc::Death, AssetRef::nil(), 1)
    }
}

/// The particle effect asset: what an emitter spawns, how its particles
/// behave, and how they draw, independent of dimension and backend.
///
/// An effect is authored as a `.acaciadata` document with
/// `type = "acacia.vfx.particleeffect"` and a schema field equal to `CURRENT_SCHEMA`, in sections:
///
/// | Section | Holds |
/// |---|---|
/// | `[[parameters]]` | named knobs instances can override ([parameters](ParameterDecl)) |
/// | `[lifecycle]` | duration, looping, start delay, prewarm, simulation space, cap |
/// | `[emission]` | rate over time, rate over distance, bursts |
/// | `[shape]`, `[shape_options]` | where particles spawn and which way they head |
/// | `[initial]` | lifetime, speed, size, rotation, spin and color at spawn |
/// | `[[modifiers]]` | what happens to particles while they live, in order |
/// | `[render]` | geometry, blending, sorting, texture, mesh, stretch, trail |
/// | `[collision]`, `[events]` | world contacts and the events particles publish |
/// | `[lod]`, `[culling]` | distance level of detail and off-screen behavior |
/// | `[[sub_emitters]]` | child effects released on particle birth, death or contact |
///
/// Any value that can vary is a [`ParticleValue`](crate::ParticleValue)
/// or [`ParticleColor`](crate::ParticleColor).
///
/// ## Asset references
///
/// The texture, the render mesh, a `MeshSurface` shape's mesh and each
/// sub-emitter's child effect are stored as asset ids; the loader registers
/// each as a load dependency. Meshes are named through [`MeshRef`] so the
/// schema reads the same in 2D-only builds.
///
/// Reading goes through [`decode_effect`]; writing produces the current
/// schema.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(try_from = "acacia_binary::Value")]
#[non_exhaustive]
pub struct ParticleEffect {
    /// Named parameters instances can override.
    #[doc(hidden)]
    pub parameters: Vec<ParameterDecl>,
    /// Duration, looping, start delay, prewarm, simulation space and cap.
    #[doc(hidden)]
    pub lifecycle: LifecycleConfig,
    /// Rates and bursts.
    #[doc(hidden)]
    pub emission: EmissionConfig,
    /// Where particles spawn.
    #[doc(hidden)]
    pub shape: EmitterShapeDesc,
    /// Adjustments to the shape's placement and directions.
    #[doc(hidden)]
    pub shape_options: ShapeOptions,
    /// Start values.
    #[doc(hidden)]
    pub initial: InitialValues,
    /// What happens to particles while they live, in order.
    #[doc(hidden)]
    pub modifiers: Vec<ModifierDesc>,
    /// How particles draw.
    #[doc(hidden)]
    pub render: RenderConfig,
    /// World contacts.
    #[doc(hidden)]
    pub collision: CollisionConfig,
    /// Particle events published to the engine.
    #[doc(hidden)]
    pub events: EventConfig,
    /// Distance level of detail; `None` always runs at full rate.
    #[doc(hidden)]
    pub lod: Option<LodConfig>,
    /// Off-screen behavior.
    #[doc(hidden)]
    pub culling: CullingConfig,
    /// Child effects released by particle events.
    #[doc(hidden)]
    pub sub_emitters: Vec<SubEmitterDesc>,
}

impl ParticleEffect {
    /// Check the effect for authoring errors (see [`validate_effect`](crate::validate_effect)).
    #[doc(hidden)]
    pub fn validate(&self) -> crate::validate::EffectReport {
        crate::validate::validate_effect(self)
    }
}

impl Resource for ParticleEffect {}
impl Asset for ParticleEffect {
    const TYPE_NAME: &'static str = "acacia.vfx.particleeffect";
}

#[cfg(test)]
#[path = "tests/effect/mod.rs"]
mod tests;
