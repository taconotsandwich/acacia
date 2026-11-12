//! GPU particle backend: the device-independent half.
//!
//! A GPU emitter runs the same lifecycle as a CPU one. The simulate system
//! drives it through the shared timeline and records each step's spawns in a
//! [`GpuFramePlan`] instead of running them ([`frame`]); the executor in
//! `render_gpu` replays the plan on the device with one set of kernels that
//! interpret the effect's [`GpuProgram`] ([`program`]). This module holds
//! everything that needs no device: the encodings, the frame plans, the
//! storage sizes and the memory budget. All of it is unit-tested.
//!
//! The WGSL kernels live in `shaders/vfx/`:
//!
//! | file | entry points | runs |
//! |---|---|---|
//! | `particle_spawn.wgsl` | `cs_main`, `cs_commit` | a step's spawn batches |
//! | `particle_sim.wgsl` | `cs_main` | a step's ops, integration, trail, kill |
//! | `particle_compact.wgsl` | `cs_reset`, `cs_main`, `cs_clear` | the alive and free lists |
//! | `particle_events.wgsl` | `cs_release`, `cs_commit` | sub-emitter releases |
//! | `particle_sort.wgsl` | `cs_keys`, `cs_step`, `cs_write` | the draw-order sort |
//! | `particle_collision.wgsl` | `cs_main` | depth-buffer collision |
//! | `draw_gpu.wgsl` | `vs_billboard`, `vs_mesh`, `vs_trail`, `fs_*` | the draws |
//!
//! Every kernel binds at most four storage buffers, the downlevel
//! `maxStorageBuffersPerShaderStage`.

mod admissions;
pub(crate) mod budget;
pub(crate) mod buffers;
pub(crate) mod frame;
pub(crate) mod program;

pub(crate) use budget::{AdmissionDecision, BudgetState, StorageCost, decide_admission};
pub(crate) use buffers::{BufferPool, ParticlePool, PoolLayout};
// Only the alive-count readback, which the web lacks, records samples.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use frame::AliveSample;
pub(crate) use frame::{
    GpuChildStep, GpuFramePlan, GpuInstance, GpuRunner, GpuStepPlan, GpuTracking,
};
pub(crate) use program::{
    GpuDrawEmitter, GpuProgram, GpuSortStep, GpuStep, ProgramOverflow, ProgramRole, SpawnRecord,
    lut_texels, sort_mode, step_frame,
};

// ---------------------------------------------------------------------------
// Shader sources (embedded for the build-time shader registry)
// ---------------------------------------------------------------------------

macro_rules! vfx_shader_source {
    ($(#[$meta:meta])* $name:ident, $file:literal) => {
        $(#[$meta])*
        #[cfg(feature = "shader-authoring")]
        pub const $name: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/", $file));
    };
}

vfx_shader_source!(
    /// Shared definitions: the particle layout, program encoding, RNG and
    /// math every kernel imports.
    PARTICLE_COMMON_SRC,
    "particle_common.wgsl"
);
vfx_shader_source!(
    /// Value evaluation over a program's encoded values and curve texture.
    PARTICLE_VALUES_SRC,
    "particle_values.wgsl"
);
vfx_shader_source!(
    /// Emitter shape sampling.
    PARTICLE_SHAPE_SRC,
    "particle_shape.wgsl"
);
vfx_shader_source!(
    /// Spawn kernel (`cs_main`, `cs_commit`).
    PARTICLE_SPAWN_SRC,
    "particle_spawn.wgsl"
);
vfx_shader_source!(
    /// Simulation kernel (`cs_main`).
    PARTICLE_SIM_SRC,
    "particle_sim.wgsl"
);
vfx_shader_source!(
    /// Compaction kernels (`cs_reset`, `cs_main`, `cs_clear`).
    PARTICLE_COMPACT_SRC,
    "particle_compact.wgsl"
);
vfx_shader_source!(
    /// Sub-emitter release kernels (`cs_release`, `cs_commit`).
    PARTICLE_EVENTS_SRC,
    "particle_events.wgsl"
);
vfx_shader_source!(
    /// Draw-order sort kernels (`cs_keys`, `cs_step`, `cs_write`).
    PARTICLE_SORT_SRC,
    "particle_sort.wgsl"
);
vfx_shader_source!(
    /// Depth-buffer collision kernel (`cs_main`).
    PARTICLE_COLLISION_SRC,
    "particle_collision.wgsl"
);
vfx_shader_source!(
    /// GPU particle draws (`vs_billboard`, `vs_mesh`, `vs_trail`, `fs_*`).
    DRAW_GPU_SRC,
    "draw_gpu.wgsl"
);

/// Canonical import paths of the shared sources, as the kernels `#import`
/// them relative to `vfx/`.
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_COMMON_PATH: &str = "vfx/particle_common.wgsl";
/// See [`PARTICLE_COMMON_PATH`].
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_VALUES_PATH: &str = "vfx/particle_values.wgsl";
/// See [`PARTICLE_COMMON_PATH`].
#[cfg(feature = "shader-authoring")]
pub const PARTICLE_SHAPE_PATH: &str = "vfx/particle_shape.wgsl";

#[cfg(test)]
#[path = "../tests/gpu/mod.rs"]
mod tests;
