//! Particle rendering: CPU instance buffers and GPU indirect draws.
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
//! * [`RenderMode::Billboard`]: a camera-facing quad.
//! * [`RenderMode::StretchedBillboard`]: the quad's up axis follows the
//!   particle's velocity as the camera sees it, and its length is
//!   `size * (length_scale + speed * velocity_scale)` from the effect's
//!   [`StretchConfig`](crate::effect::StretchConfig). Each emitter's stretch
//!   reaches the shader through its own [`VfxDrawUniform`] slot, so one
//!   stretched emitter never stretches another.
//! * [`RenderMode::Trail`]: a ribbon. The simulation records each particle's
//!   positions at fixed intervals of the trail's authored lifetime, and the
//!   prep builds one connected triangle strip per particle whose width follows
//!   the authored width along it and whose alpha fades to the tail. The strip
//!   is world-space, so it draws through the geometry pipeline against a
//!   single identity instance.
//! * [`RenderMode::Mesh`]: mesh instancing. The effect's authored `mesh` is
//!   uploaded once per emitter and drawn once per particle through the same
//!   `vs_geometry` entry point, which applies the particle's size, rotation,
//!   position, and color. An effect that selects `Mesh` without authoring one
//!   warns once and keeps drawing billboards, so authored particles are never
//!   dropped.
//!
//! ## Blending and order
//!
//! Every [`BlendMode`] has its own pipeline pair (billboard and geometry),
//! built up front. One pass draws every CPU emitter in a single ordered loop:
//! by `sorting_order` first, then unsorted emitters, then sorted emitters back
//! to front. Within an emitter, [`SortMode`] orders the particles (by camera
//! distance or by age).
//!
//! GPU emitters join the same loop: `render_gpu` publishes each GPU pool it
//! ran this frame ([`GpuDrawList`]), the instance prep ranks them with the CPU
//! emitters, and the pass draws each with the GPU draw pipeline of its shape
//! and blend (`draw_gpu.wgsl`) from one indirect draw.
//!
//! The CPU-side pieces (instance building, color packing, uv rect, sort
//! order) are unit-tested in [`crate::instance`] and below; the draws are
//! checked on a software adapter.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::buffer::ParticleBuffer;
use crate::compiled::{CompiledEffect, CompiledEffectCache, EvalContext};
use crate::effect::{BlendMode, ModifierDesc, ParticleEffect, RenderConfig, RenderMode, SortMode};
use crate::emitter::{EmitterCore, EmitterState, ParticleSystemComponent, ParticleSystemExt};
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
use crate::events::ParticleDimension;
use crate::geometry::{TrailStyle, VfxGeometryVertex, build_trail_ribbons};
use crate::instance::{self, ParticleInstance3D};
#[cfg(feature = "particles2d")]
use crate::particles2d::{CpuParticleSystem2D, GpuParticleSystem2D};
#[cfg(feature = "particles3d")]
use crate::particles3d::{CpuParticleSystem3D, GpuParticleSystem3D};
use crate::random::{ParticleRandom, channel};
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
use crate::render_gpu::{GpuDrawList, GpuDrawShape, GpuEmitterId, GpuParticleState};
use crate::space::SimVec;
use acacia_app::App;
use acacia_core::{AssetId, AssetRef, ComponentTypeId, Entity, Resource};
#[cfg(feature = "particles3d")]
use acacia_ecs::GlobalTransform3D;
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
use acacia_ecs::IncludeInactive;
use acacia_ecs::Phase;
use acacia_ecs::world::World;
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
    Camera2D, PixelsPerUnit, ScreenSize, active_camera2d_with_transform, build_view_projection,
};
#[cfg(feature = "particles3d")]
use acacia_render3d::{Camera3D, main_camera3d};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};
use bytemuck::{Pod, Zeroable};
#[cfg(feature = "particles2d")]
use glam::Vec2;
use glam::Vec3;

include!("render/targets.rs");
include!("render/resources.rs");
include!("render/draw_order.rs");
include!("render/draw_ring.rs");
include!("render/scratch.rs");
include!("render/textures.rs");
include!("render/view.rs");
include!("render/prepare.rs");
include!("render/output_depth.rs");
include!("render/feature.rs");
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
include!("render/gpu_draw.rs");
#[cfg(test)]
#[path = "tests/render/geometry_tests/mod.rs"]
mod geometry_tests;
#[cfg(test)]
#[path = "tests/render/mod.rs"]
mod tests;
