//! CPU-side particle storage and effects for the acacia engine.

pub mod budget;
pub mod buffer;
pub mod curve;
pub mod effect;
pub mod emitter;
pub mod events;
pub mod kill;
pub mod lod;
pub mod modifier;
pub mod plugin;
pub mod rng;
pub mod shape;
pub mod simulate;
pub mod spawn;

pub use budget::{
    should_simulate_while_culled, CullingConfig, VfxBudget, DEFAULT_CPU_BUDGET_BYTES,
    DEFAULT_GLOBAL_PARTICLE_BUDGET,
};
pub use buffer::{ParticleBuffer, ParticleVec};
pub use curve::{Curve, CurveKey, Gradient, Lerp};
pub use effect::{
    Burst, EmitterShapeDesc, InheritModeDesc, ModifierDesc, ParticleEffect, RenderMode, SortMode,
    SubEmitterEventDesc,
};
pub use emitter::{EmitterState, ParticleBackend, ParticleEmitter, ParticleEmitter2D};
pub use events::{
    CollisionProvider, EventConfig, NoCollisions, ParticleCollisionEvent, ParticleDeathEvent,
};
pub use kill::{kill_distant, kill_expired, kill_expired_with_events};
pub use lod::{lod_spawn_scale, LodConfig};
pub use modifier::{InheritMode, Modifier, ModifierContext, SubEmitterEvent};
pub use plugin::{VfxPlugin, PARTICLE_SIMULATE_SET};
pub use rng::Rng;
pub use shape::{EmitterShape2D, EmitterShape3D, MeshSampleData};
pub use simulate::{
    particle_simulate_2d, particle_simulate_3d, simulate_emitter, vfx_budget_begin_frame,
};
