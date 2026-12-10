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
//! * [`VfxBillboardFeature`] — a [`RenderFeature`] that adds the
//!   `vfx_billboard` pass (writing the configured color target and reading depth)
//!   and replays every drawn emitter pool from `GpuParticleState` via one
//!   indirect draw each.
//!
//! ## Render modes and order
//!
//! Both CPU-simulated and GPU-simulated emitters publish into [`GpuDrawList`]
//! in `PreRender`, stage per-camera [`GpuStaged`] entries, sort emitters by
//! `sorting_order` then unsorted/back-to-front camera distance, and draw through
//! `draw_gpu.wgsl` (`vs_billboard`, `vs_mesh`, `vs_trail`).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::effect::{BlendMode, ParticleEffect, RenderConfig, RenderMode, SortMode};
use crate::emitter::{ParticleBackend, ParticleSystemComponent, ParticleSystemExt};
use crate::events::ParticleDimension;
use crate::geometry::VfxGeometryVertex;
use crate::render_gpu::{GpuDrawList, GpuDrawShape, GpuEmitterId, GpuParticleState};
use crate::space::SimVec;
use acacia_app::App;
use acacia_core::{AssetId, AssetRef, ComponentTypeId, Entity, Resource};
use acacia_ecs::Phase;
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_loader::AssetServer;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

include!("render/targets.rs");
include!("render/resources.rs");
include!("render/registry.rs");
include!("render/draw_order.rs");
include!("render/draw_ring.rs");
include!("render/scratch.rs");
include!("render/textures.rs");
include!("render/view.rs");
include!("render/prepare.rs");
include!("render/output_depth.rs");
include!("render/feature.rs");
include!("render/gpu_draw.rs");
#[cfg(test)]
#[path = "tests/render/mod.rs"]
mod tests;
