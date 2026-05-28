//! CPU-side particle storage and effects for the acacia engine.

pub mod buffer;
pub mod curve;
pub mod effect;
pub mod emitter;
pub mod modifier;
pub mod plugin;
pub mod rng;
pub mod shape;

pub use buffer::{ParticleBuffer, ParticleVec};
pub use curve::{Curve, CurveKey, Gradient, Lerp};
pub use effect::{
    Burst, EmitterShapeDesc, InheritModeDesc, ModifierDesc, ParticleEffect, RenderMode, SortMode,
    SubEmitterEventDesc,
};
pub use emitter::{EmitterState, ParticleBackend, ParticleEmitter, ParticleEmitter2D};
pub use modifier::{InheritMode, Modifier, ModifierContext, SubEmitterEvent};
pub use rng::Rng;
pub use shape::{EmitterShape2D, EmitterShape3D, MeshSampleData};
