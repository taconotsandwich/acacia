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
//! 2D and 3D emitters share every kernel. A 2D emitter's slot (keyed by
//! [`GpuEmitterId`]) runs its program with `PROGRAM_PLANAR`: the kernels
//! sample the planar shapes, curl noise in the plane and keep `z` at zero,
//! and its transform is the 2D node's, turned about `+Z`. It sorts against
//! the 2D camera, draws with the 2D view, and never collides with the depth
//! buffer.
//!
//! Everything here is a silent no-op without a `GpuDevice` or without the
//! baked kernels, so the module is safe in headless builds. The decisions it
//! takes without a device (budget admission, pool layouts, encodings, frame
//! plans) are unit-tested in [`crate::gpu`]; the kernels are tested against
//! the CPU backend on a software adapter.

use acacia_app::App;
use acacia_ecs::Phase;

use self::compute::prepare_gpu_particles_system;

pub(super) mod collision;
pub(super) mod compute;
pub(super) mod encode;
pub(super) mod inspect;
pub(super) mod output_sort;
mod pipelines;
// The web has no blocking buffer map, so it reads no alive counts back.
#[path = "render_gpu/cpu.rs"]
pub(crate) mod cpu;
#[cfg(not(target_arch = "wasm32"))]
pub(super) mod readback;
pub(super) mod registry;
mod resize;
mod schedule;
pub(super) mod slot;
pub(super) mod state;
mod upload;

/// Register the GPU executor in `PreRender`. Called by the render module's
/// registration, between the view uniform and the instance prep.
pub(crate) fn register_vfx_gpu_systems(app: &mut App) {
    app.add_exclusive_system(Phase::PreRender, prepare_gpu_particles_system);
}
#[cfg(test)]
#[path = "tests/render_gpu/mod.rs"]
pub(crate) mod tests;
