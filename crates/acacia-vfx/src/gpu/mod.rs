//! GPU compute backend for particle simulation (spec §10, "GPU Phase").
//!
//! This module is the Phase-2 analogue of the CPU path: instead of running
//! modifiers in Rust and uploading an instance buffer each frame, it keeps each
//! GPU-backed emitter's particles in persistent storage buffers and runs three
//! compute passes per frame — **spawn -> simulate -> compact** — then draws via
//! `draw_indexed_indirect` from a GPU-written args buffer (so the CPU never
//! reads back the alive count).
//!
//! ## What is verified
//!
//! The **compaction property** (the `instance_count` written by the compact pass
//! equals the number of live particles, with `alive_indices` referencing them)
//! is verified on a real device by `tests/gpu_compute.rs`, which also covers the
//! 4-storage-buffer-limit fix (the pipeline would fail to create otherwise). The
//! indirect draw and the full per-frame orchestration still cannot be runtime-
//! verified in headless CI; everything here mirrors the engine's existing compute
//! path (`acacia_render::gpu_cull`) and is split so the CPU-testable parts are
//! isolated:
//!
//! - [`buffers`]: buffer sizing math, the warm/cool [`BufferPool`] reuse, and
//!   the packed [`ParticleGpu`] stride — unit-tested.
//! - [`budget`]: the graceful-degradation decision order — unit-tested.
//! - [`variant`]: [`ParticleVariantKey`] -> `MOD_*` defines and
//!   [`dispatch_size`] — unit-tested.
//! - The WGSL kernels — validated by a **naga parse test** (no device).
//! - The orchestration system + indirect render feature below — **compile-
//!   verified only** (marked inline); they are no-ops without a `GpuDevice`.
//!
//! Submodules are re-exported flatly so callers use `gpu::ParticleGpuBuffers`,
//! `gpu::dispatch_size`, etc.

pub mod budget;
pub mod buffers;
pub mod variant;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, GpuError};
use bytemuck::{Pod, Zeroable};

pub use budget::{
    decide_admission, emitter_byte_size, max_particles_for_budget, AdmissionDecision, BudgetState,
};
pub use buffers::{
    BufferPool, ParticleGpu, ParticleGpuBuffers, PoolKey, INDIRECT_ARGS_SIZE, PARTICLE_ALIVE,
    PARTICLE_STRIDE,
};
pub use variant::{dispatch_size, ParticleVariantKey, WORKGROUP_SIZE};

// ---------------------------------------------------------------------------
// Shader sources (embedded so the pipeline builds without filesystem access)
// ---------------------------------------------------------------------------

/// Shared compute definitions (`#import`ed by the three kernels).
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_COMMON_SRC: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/vfx/particle_common.wgsl"
));
/// Spawn kernel source (`cs_main`).
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_SPAWN_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/particle_spawn.wgsl"));
/// Simulation uber-shader source (`cs_main`, gated `MOD_*` blocks).
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_SIM_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/particle_sim.wgsl"));
/// Compaction kernel source (`cs_reset` + `cs_main`).
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_COMPACT_SRC: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/vfx/particle_compact.wgsl"
));

/// Canonical import path the kernels use for the shared file, registered with
/// the preprocessor's source provider.
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_COMMON_PATH: &str = "vfx/particle_common.wgsl";

include!("params.rs");
include!("state.rs");
include!("tests.rs");
