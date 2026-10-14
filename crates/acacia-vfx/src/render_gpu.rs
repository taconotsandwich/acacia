//! GPU particle orchestration + indirect rendering (spec §10, Phase 2).
//!
//! This is the GPU analogue of `render.rs`: instead of building a CPU instance
//! buffer, it drives the persistent GPU buffers in
//! [`GpuParticleState`](crate::gpu::GpuParticleState) through the
//! spawn -> simulate -> compact compute pipeline each frame, then draws with
//! `draw_indexed_indirect` from the GPU-written args buffer.
//!
//! ## COMPILE-VERIFIED ONLY
//!
//! There is no GPU in CI, so the compute dispatches and the indirect draw here
//! cannot be runtime-verified — only that they compile and mirror the engine's
//! compute path (`acacia_render3d::gpu_cull`). Every system/feature in this module
//! is a silent no-op without a `GpuDevice` / `VfxGpuPipelines`, exactly like the
//! CPU render feature, so the module is safe to register in headless builds. The
//! CPU-testable seams (variant keys, dispatch math, buffer pool, budget, spawn
//! counts, the WGSL parse) are covered by unit tests in `gpu` / `spawn` /
//! `emitter`.
//!
//! ## Structure (mirrors gpu_cull.rs)
//!
//! 1. `prepare_gpu_particles_system` (PreRender, exclusive): for each
//!    `backend == Gpu` emitter, ensure buffers (admit under budget, possibly
//!    reducing capacity or falling back to CPU), compute the CPU-side spawn
//!    count (reusing the shared accumulator/burst logic via
//!    [`ParticleSystem3D::gpu_spawn_step`](crate::emitter::ParticleSystem3D::gpu_spawn_step)),
//!    upload `SimParams`, and record the spawn->simulate->compact dispatches.
//! 2. [`VfxGpuRenderFeature`]: a render feature whose pass issues one
//!    `draw_indexed_indirect` per GPU emitter from its `indirect_args` buffer,
//!    pulling each instance's particle straight out of the compute-written
//!    storage buffers via the vertex-pull [`VfxGpuBillboardPipeline`].

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::compiled::{
    CompiledColor, CompiledEffect, CompiledEffectCache, CompiledOp, CompiledValue, Op,
};
use crate::effect::{BlendMode, RenderMode, SortMode};
use crate::emitter::{EmitterState, ParticleBackend, ParticleSystem3D};
use crate::events::CollisionMode;
use crate::gpu::variant::WORKGROUP_SIZE;
use crate::gpu::{
    dispatch_size, GpuFrame, GpuParticleState, OverLifetimeLuts, ParticleVariantKey, SimParams,
};
use crate::render::{
    billboard_color_format, quad_vertex_buffer_layout, resolve_effect_texture,
    texture_bind_group_layout, VfxBillboardTarget, VfxRenderResources, VfxViewBuffer,
    UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES, VFX_COLOR_TARGET, VFX_DEPTH_TARGET,
};
use crate::shape::MeshSampleData;
use crate::simulate::{emitter_lod_inputs_3d, CameraView3D};
use crate::space::EmitterTransform;
use acacia_app::App;
use acacia_core::{AssetId, ComponentTypeId, Entity, Resource};
use acacia_ecs::world::World;
use acacia_ecs::{Active, GlobalTransform3D, Phase};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_loader::AssetServer;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render3d::Camera3D;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};
use glam::{Quat, Vec3};

include!("render_gpu/pipelines.rs");
include!("render_gpu/compute.rs");
include!("render_gpu/routing.rs");
include!("render_gpu/billboard.rs");
include!("render_gpu/feature.rs");
#[cfg(test)]
#[path = "tests/render_gpu/mod.rs"]
mod tests;
