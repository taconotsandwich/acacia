//! CPU particle billboard rendering.
//!
//! This module mirrors `acacia-render2d`'s instanced renderer
//! (`render_feature.rs` + `render_resources.rs` + `view_uniform.rs` +
//! `pipeline.rs`) as closely as possible — correctness-by-imitation. The
//! proven shape is:
//!
//! * Cached GPU resources ([`VfxRenderResources`]) — pipeline, bind-group
//!   layouts, the shared unit quad VBO/IBO, a default 1x1 white texture, and a
//!   per-emitter instance-buffer cache — built once per device and reused
//!   every frame (`queue.write_buffer`).
//! * A texture bridge ([`VfxParticleTextures`]) that uploads each effect's
//!   authored `texture` image and caches the group-1 bind group the emitter's
//!   draw selects, exactly as `acacia-render2d` bridges sprite atlases.
//! * A per-frame view uniform ([`VfxViewBuffer`]) holding the active 3D
//!   camera's view-projection plus its world-space `right`/`up` basis (for the
//!   billboard expansion in the shader).
//! * A per-frame prep system that, for every CPU emitter that is playing/paused
//!   with live particles, builds a sorted [`ParticleInstance3D`] list and
//!   uploads it into that emitter's cached GPU buffer.
//! * [`VfxBillboardFeature`] — a [`RenderFeature`] that adds the
//!   `vfx_billboard` pass (alpha-blended, writes a configurable color target —
//!   the swapchain graph output by default, or the `"hdr"` chain via
//!   `with_target` — reads depth) and issues one instanced `draw_indexed` per
//!   emitter.
//!
//! These lazy-init / prep systems are registered by `VfxRenderPlugin`
//! (`plugin.rs`), exactly like `RenderPlugin2D` registers the 2D
//! equivalents. The systems are silent no-ops without a `GpuDevice`, so the
//! plugin is safe to bundle into headless / server builds.
//!
//! ## Render modes
//!
//! * [`RenderMode::Billboard`] — fully implemented (camera-facing quad).
//! * [`RenderMode::StretchedBillboard`] — implemented via a cheap uniform
//!   stretch along the camera-up axis (the shader's `params.x`). Full
//!   per-particle velocity stretch needs a velocity vertex attribute and is a
//!   documented follow-up; until then a stretched emitter still renders
//!   (stretched billboards), it just uses a uniform factor.
//! * [`RenderMode::Trail`] — implemented as a ribbon: the simulation records
//!   each particle's last [`TRAIL_SAMPLES`](crate::TRAIL_SAMPLES) positions and
//!   the prep builds one connected triangle strip per particle, tapering to
//!   nothing at the tail. The strip is world-space, so it draws through a
//!   second pipeline entry point (`vs_geometry`) against a single identity
//!   instance.
//! * [`RenderMode::Mesh`] — implemented as mesh instancing: the effect's
//!   authored `mesh` is uploaded once per emitter and drawn once per particle
//!   through the same `vs_geometry` entry point, which applies the particle's
//!   size, rotation, position, and color. An effect that selects `Mesh` without
//!   authoring one warns once and keeps drawing billboards, so authored
//!   particles are never dropped.
//!
//! ## Soft particles
//!
//! `ParticleEffect::soft_distance` (depth fade) is a documented TODO: it needs
//! the scene depth texture plumbed in as a bound resource. The pass already
//! `read_depth`s for correct depth *testing*; the soft-fade sampling is left
//! out so this commit does not block on depth-texture binding.
//!
//! GPU rendering in this module is **compile-verified only** — it cannot be
//! visually validated in CI (no GPU). The CPU-side pieces (instance building,
//! color packing, uv rect, sort order) are unit-tested in
//! [`crate::instance`] and below.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::effect::{ModifierDesc, ParticleEffect, RenderMode, SortMode};
#[cfg(feature = "particles2d")]
use crate::emitter::ParticleSystem2D;
#[cfg(feature = "particles3d")]
use crate::emitter::ParticleSystem3D;
use crate::emitter::{EmitterCore, EmitterState, ParticleBackend};
use crate::geometry::VfxGeometryVertex;
use crate::instance::{self, ParticleInstance3D};
use crate::space::SimVec;
use acacia_app::App;
use acacia_core::{AssetId, AssetRef, ComponentTypeId, Entity, Resource};
use acacia_ecs::world::World;
#[cfg(feature = "particles3d")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::Phase;
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
use acacia_ecs::{Active, IncludeInactive};
use acacia_gpu::{GpuDevice, GpuError, TextureHandle, TextureStore};
use acacia_image::{ImageFormat, Texture};
use acacia_loader::AssetServer;
#[cfg(feature = "particles3d")]
use acacia_mesh::Mesh;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
#[cfg(feature = "particles2d")]
use acacia_render2d::{
    active_camera2d_with_transform, build_view_projection, Camera2D, PixelsPerUnit, ScreenSize,
};
#[cfg(feature = "particles3d")]
use acacia_render3d::{main_camera3d, Camera3D};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};
use bytemuck::{Pod, Zeroable};
#[cfg(feature = "particles2d")]
use glam::Vec2;
use glam::Vec3;

include!("render/targets.rs");
include!("render/resources.rs");
include!("render/scratch.rs");
include!("render/textures.rs");
include!("render/view.rs");
include!("render/prepare.rs");
include!("render/feature.rs");
#[cfg(test)]
#[path = "tests/render/geometry_tests/mod.rs"]
mod geometry_tests;
#[cfg(test)]
#[path = "tests/render/mod.rs"]
mod tests;
