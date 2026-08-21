//! CPU-side particle storage and effects for the acacia engine.

#[cfg(test)]
#[path = "tests/authored_ledger/mod.rs"]
mod authored_ledger;
pub mod budget;
pub mod buffer;
pub mod curve;
pub mod effect;
pub mod emitter;
pub mod events;
pub mod geometry;
#[cfg(feature = "particles3d")]
pub mod gpu;
pub mod instance;
pub mod kill;
pub mod loader;
pub mod lod;
pub mod modifier;
pub mod node_descriptors;
pub mod plugin;
pub mod render;
#[cfg(feature = "particles3d")]
pub mod render_gpu;
pub mod rng;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod shape;
pub mod simulate;
pub mod spawn;
pub mod sub_emitter;

pub use budget::{
    should_simulate_while_culled, CullingConfig, VfxBudget, DEFAULT_CPU_BUDGET_BYTES,
    DEFAULT_GLOBAL_PARTICLE_BUDGET,
};
pub use buffer::{ParticleBuffer, ParticleVec, TRAIL_SAMPLES};
pub use curve::{Curve, CurveKey, Gradient, Lerp};
pub use effect::{
    Burst, EmitterShapeDesc, InheritModeDesc, ModifierDesc, ParticleEffect, RenderMode, SortMode,
    SubEmitterDesc, SubEmitterEventDesc,
};
#[cfg(feature = "particles2d")]
pub use emitter::ParticleSystem2D;
#[cfg(feature = "particles3d")]
pub use emitter::ParticleSystem3D;
pub use emitter::{EmitterState, GpuSpawnStep, ParticleBackend};
pub use events::{
    CollisionConfig, CollisionProvider, EventConfig, NoCollisions, ParticleCollisionEvent,
    ParticleDeathEvent,
};
#[cfg(feature = "particles3d")]
pub use geometry::build_mesh_geometry;
pub use geometry::{
    build_trail_geometry, VfxGeometryVertex, TRAIL_INDICES_PER_PARTICLE,
    TRAIL_VERTICES_PER_PARTICLE,
};
#[cfg(feature = "particles3d")]
pub use gpu::{
    dispatch_size, AdmissionDecision, BudgetState, BufferPool, GpuParticleState, MeshGpuBuffer,
    OverLifetimeLuts, ParticleGpu, ParticleGpuBuffers, ParticleVariantKey, ShapeKind, SimParams,
    LUT_TAPS, WORKGROUP_SIZE,
};
pub use instance::{
    build_instances, pack_color, uv_rect_for_frame, ParticleInstance3D, DEFAULT_PARTICLE_COLOR,
    DEFAULT_PARTICLE_SIZE, FULL_UV_RECT,
};
pub use kill::{kill_distant, kill_expired, kill_expired_with_events};
pub use loader::ParticleEffectLoader;
pub use lod::{lod_spawn_scale, LodConfig};
pub use modifier::{InheritMode, Modifier, ModifierContext};
pub use node_descriptors::register_emitter_descriptors;
#[cfg(feature = "particles2d")]
pub use node_descriptors::register_particle_emitter_2d_descriptor;
#[cfg(feature = "particles3d")]
pub use node_descriptors::register_particle_emitter_descriptor;
pub use plugin::{VfxPlugin, VfxRenderPlugin, PARTICLE_SIMULATE_SET};
pub use render::{
    VfxBillboardFeature, VfxBillboardTarget, VfxParticleTextures, VfxRenderResources,
    VFX_COLOR_TARGET, VFX_HDR_COLOR_TARGET,
};
#[cfg(feature = "particles3d")]
pub use render_gpu::{VfxGpuBillboardPipeline, VfxGpuPipelines, VfxGpuRenderFeature};
pub use rng::Rng;
#[cfg(feature = "shader-authoring")]
pub use shader_registry::SHADER_VARIANT_SETS;
pub use shape::EmitterShape2D;
#[cfg(feature = "particles3d")]
pub use shape::{
    resolve_mesh_sample_data, EmitterShape3D, MeshSampleData, MeshSampleDataCache, MeshTriangleGpu,
    MESH_TRIANGLE_GPU_STRIDE,
};
#[cfg(feature = "particles2d")]
pub use simulate::particle_simulate_2d;
#[cfg(feature = "particles3d")]
pub use simulate::particle_simulate_3d;
pub use simulate::{simulate_emitter, vfx_budget_begin_frame};
pub use spawn::{burst_spawn_count, rate_spawn_count};
pub use sub_emitter::{
    SubEmitterEvent, SubEmitterState, TriggerPoint, TriggerSources, SUB_EMITTER_CHAIN_LIMIT,
};
