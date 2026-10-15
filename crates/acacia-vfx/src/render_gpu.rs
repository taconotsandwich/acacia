//! The GPU particle executor: the device half of the GPU backend.
//!
//! A GPU emitter's lifecycle runs on the CPU like a CPU emitter's: the
//! simulate system drives its timeline and records each step in a
//! [`GpuFramePlan`] (see [`crate::gpu`]). Once a frame, in `PreRender`,
//! [`prepare_gpu_particles_system`] replays every emitter's plan on the
//! device with one command encoder and one submission:
//!
//! 1. Reconcile the device slots with the world: admit new emitters under the
//!    memory budget ([`decide_admission`]), release the slots of emitters that
//!    stopped, despawned or left the GPU backend, and clear the pools of
//!    emitters cleared since their last frame.
//! 2. Upload the changed programs, curve textures, spawn records and draw
//!    states, and this frame's step and sort uniforms (one dynamic-offset
//!    ring).
//! 3. Encode, per emitter: every planned step's spawn, simulate and compact
//!    dispatches, then each sub-emitter's release, simulate and compact, then
//!    the draw-order sort. Every few frames, copy each pool's live count out
//!    for the alive readback ([`AliveReadback`]).
//! 4. Publish the frame's draws ([`GpuDrawList`]); the particle render pass
//!    draws them in its single ordered loop, each with one indirect draw whose
//!    instance count the compact kernel wrote.
//!
//! Depth-buffer collision runs later in the frame, inside the render graph,
//! once the scene depth exists ([`add_depth_collision_pass`]).
//!
//! Everything here is a silent no-op without a `GpuDevice` or without the
//! baked kernels, so the module is safe in headless builds. The decisions it
//! takes without a device (budget admission, pool layouts, encodings, frame
//! plans) are unit-tested in [`crate::gpu`]; the kernels are tested against
//! the CPU backend on a software adapter.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{AssetId, ComponentTypeId, Entity, Resource};
use acacia_ecs::world::World;
use acacia_ecs::{GlobalTransform3D, IncludeInactive, Phase};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_loader::AssetServer;
use acacia_render::graph::RenderGraph;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};

use crate::buffer::MAX_PARTICLE_CAPACITY;
use crate::compiled::{CompiledEffect, CompiledEffectCache, LUT_WIDTH};
use crate::effect::{RenderMode, SubEmitterEventDesc};
use crate::emitter::{EmitterState, ParticleBackend, ParticleSystem3D};
use crate::events::CollisionMode;
use crate::geometry::VfxGeometryVertex;
use crate::gpu::program::{
    EVENT_BASE, EVENT_CAPACITY, EVENT_KINDS, EVENT_WORDS, STEP_CAPTURE, STEP_TRAIL_TIMED,
};
use crate::gpu::{
    decide_admission, lut_texels, sort_mode, step_frame, AdmissionDecision, AliveSample,
    BudgetState, BufferPool, GpuDrawEmitter, GpuFramePlan, GpuProgram, GpuSortStep, GpuStep,
    ParticlePool, PoolLayout, ProgramRole, SpawnRecord, StorageCost,
};
use crate::render::{
    draw_slot_stride, emitter_on_camera_layers, gpu_emitter_bind_group_layout,
    resolve_mesh_geometry, try_resolve_effect_ref, vfx_camera_mask_3d,
};
use crate::shape::{MeshSampleDataCache, MeshTriangleGpu};

include!("render_gpu/pipelines.rs");
include!("render_gpu/slot.rs");
include!("render_gpu/state.rs");
include!("render_gpu/readback.rs");
include!("render_gpu/compute.rs");
include!("render_gpu/schedule.rs");
include!("render_gpu/encode.rs");
include!("render_gpu/collision.rs");
include!("render_gpu/inspect.rs");

/// Register the GPU executor in `PreRender`. Called by the render module's
/// registration, between the view uniform and the instance prep.
pub(crate) fn register_vfx_gpu_systems(app: &mut App) {
    app.add_exclusive_system(Phase::PreRender, prepare_gpu_particles_system);
}
#[cfg(test)]
#[path = "tests/render_gpu/mod.rs"]
mod tests;
