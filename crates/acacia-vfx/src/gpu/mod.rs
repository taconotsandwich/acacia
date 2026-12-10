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
//! | `particle_sort.wgsl` | `cs_keys`, `cs_write` | the draw-order sort's keys and result |
//! | `particle_collision.wgsl` | `cs_main` | depth-buffer collision |
//! | `draw_gpu.wgsl` | `vs_billboard`, `vs_mesh`, `vs_trail`, `fs_*` | the draws |
//!
//! The draw-order sort itself is the shared keyed sort of
//! `acacia_render::keyed_sort`, run between `cs_keys` and `cs_write`. Every
//! kernel binds at most four storage buffers, the downlevel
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
pub(crate) use frame::{GpuChildStep, GpuFramePlan, GpuInstance, GpuRunner, GpuStepPlan, GpuTracking};
pub(crate) use program::{
    GpuDrawEmitter, GpuParticle, GpuProgram, GpuSortKeys, GpuStep, ProgramOverflow, ProgramRole, SpawnRecord,
    lut_texels, sort_mode, step_frame,
};

#[cfg(test)]
#[path = "../tests/gpu/mod.rs"]
mod tests;
