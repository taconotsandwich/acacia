//! Particle rendering: the shared GPU draw pass for CPU-simulated and
//! GPU-simulated emitters.
//!
//! * Cached GPU resources ([`VfxRenderResources`]) — bind-group layouts, the
//!   shared unit quad VBO/IBO, a default 1x1 white texture, uploaded particle
//!   texture bind groups, the dynamic-offset [`VfxDrawUniform`] ring and the
//!   [`GpuDrawPipelines`] built from `draw_gpu.wgsl`.
//! * A texture bridge ([`VfxParticleTextures`]) that uploads each effect's
//!   authored `texture` image and caches its group-1 bind group.
//! * A per-frame view uniform ([`VfxViewBuffer`]) holding the active camera's
//!   view-projection plus its world-space `right`/`up` basis.
//! * [`AcaciaVfxBillboardFeature`] — a [`AcaciaRenderFeature`] that adds the
//!   `vfx_billboard` pass (writing the configured color target and reading depth)
//!   and replays every drawn emitter pool from `GpuParticleState` via one
//!   indirect draw each.
//!
//! ## Render modes and order
//!
//! Both CPU-simulated and GPU-simulated emitters publish into [`GpuDrawList`]
//! in `PreRender`, stage per-camera [`GpuStaged`] entries, sort emitters by
//! sort layer, then sort order, then unsorted/back-to-front camera distance, and draw through
//! `draw_gpu.wgsl` (`vs_billboard`, `vs_mesh`, `vs_trail`).

mod draw_order;
pub(super) mod draw_ring;
pub(super) mod feature;
pub(super) mod gpu_draw;
mod output_depth;
mod prepare;
pub(super) mod registry;
pub(super) mod resources;
mod scratch;
pub(super) mod targets;
#[cfg(test)]
#[path = "tests/render/mod.rs"]
mod tests;
mod textures;
pub(super) mod view;
