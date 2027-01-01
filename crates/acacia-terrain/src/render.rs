//! Render features for terrain.
//!
//! Each feature owns one render-graph pass:
//!
//! - [`AcaciaTerrainGBufferFeature`]: writes terrain into the deferred
//!   GBuffer (albedo / normal / metallic-roughness) and the shared
//!   depth target. Composes with `acacia-material::AcaciaGBufferFeature`
//!   by reading the existing `"depth"` resource if present so terrain
//!   and meshes share one depth buffer.
//! - [`AcaciaTerrainShadowFeature`]: depth-only pass writing into the
//!   shared shadow atlas. Optional — when the shadow pipeline is
//!   not in use, the feature short-circuits.
//! - [`AcaciaTerrainDebugLodFeature`]: replacement-mode debug overlay
//!   that draws each ring in a distinct colour band. Gated by the
//!   [`TerrainDebugSettings::lod_overlay`] resource so a release
//!   build never executes the debug pipeline by accident.
//!
//! Each feature's `build()` is invoked once per frame by the render
//! pipeline orchestrator (`acacia_render::pipeline::AcaciaRenderer`).
//! `set_execute_with_world` stores the per-frame draw closure that
//! the graph runs after every pass's resource layout is finalised.
//!
//! ## Tile draws
//!
//! Per-tile draws iterate the `(Terrain3D, TerrainGpuTextures)` pairs
//! the upload system materialises. Tiles without GPU textures (still
//! `Loading`, or the tile-upload system has not run yet) are skipped
//! — the empty path is what the zero-layer / no-tile
//! failure-mode test exercises.
//!
//! ## Verification
//!
//! The wiring (pass registration, resource discovery, closure
//! construction) is covered by the `#[test]` module below.

use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_core::{Entity, Frustum};
use acacia_ecs::{Active, With, World};
use acacia_gpu::{GpuDevice, StreamedBuffers};
use acacia_render::FRAME_TARGET_GRAPH_OUTPUT;
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath, RenderingPaths};
use acacia_render::target_settings::RenderTargetSettings;
use acacia_rhi::TextureFormat;
use glam::{Mat4, Vec2};

use crate::clipmap::compute_clipmap_state;
use crate::components::Terrain3D;
use crate::data::TerrainData;
use crate::debug::{TerrainDebugSettings, TerrainRenderSettings};
use crate::gpu_storage::TerrainGpuStorage;
use crate::grid_mesh::rendered_base_resolution;
use crate::pipeline::{GBufferTargets, LayerParams, LayerParamsUniform, RingUniform, TerrainFrameUniform};
use crate::render_resources::{TerrainRenderResources, TerrainUniformStreams};
use crate::view_buffer::active_camera_world_position;
use acacia_render3d::active_camera_frustum;

/// Render-target attachment names used by the terrain features.
/// Centralised here so a rename never drifts between the
/// gbuffer / shadow / debug passes.
pub mod resources {
    /// Albedo color attachment (RGBA8).
    pub const ALBEDO: &str = "albedo";
    /// World-space normal attachment (RGBA16F).
    pub const NORMAL: &str = "normal";
    /// Metallic/roughness attachment (RG8).
    pub const METALLIC_ROUGHNESS: &str = "metallic_roughness";
    /// Emissive attachment (RGBA16F).
    pub const EMISSIVE: &str = "emissive";
    /// Shading model attachment (RGBA8 unsigned).
    pub const MODEL: &str = "model";
    /// Shared depth target.
    pub const DEPTH: &str = "depth";
    /// Shadow atlas depth target the `AcaciaTerrainShadowFeature` writes
    /// into. Optional; absent when no light casts shadows.
    pub const SHADOW_ATLAS: &str = "shadow_atlas";
}

/// Pass name -> debug labels and metrics use this string verbatim.
pub const TERRAIN_GBUFFER_PASS: &str = "terrain_gbuffer";
/// Pass name for the shadow depth contribution.
pub const TERRAIN_SHADOW_PASS: &str = "terrain_shadow";
/// Pass name for the LOD-color debug overlay.
pub const TERRAIN_DEBUG_LOD_PASS: &str = "terrain_debug_lod";

/// Terrain contribution to the deferred GBuffer.
#[derive(Debug, Default)]
pub struct AcaciaTerrainGBufferFeature;

impl AcaciaRenderFeature for AcaciaTerrainGBufferFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_gbuffer"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        500
    }
    // Terrain draws into the G-buffer, which only the deferred path writes.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }
    fn name(&self) -> &str {
        "Terrain GBuffer"
    }
    fn description(&self) -> &str {
        "Writes terrain albedo, normal, metallic/roughness, and emissive into the deferred \
         GBuffer."
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let depth_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .map(|s| s.depth_format)
                .unwrap_or(TextureFormat::Depth32Float);
            // The color formats the GBuffer pipeline is built for.
            let targets = GBufferTargets::default();

            graph.add_pass(TERRAIN_GBUFFER_PASS, |b| {
                b.write_color(resources::ALBEDO, targets.albedo_format);
                b.write_color(resources::NORMAL, targets.normal_format);
                b.write_color(resources::METALLIC_ROUGHNESS, targets.metallic_roughness_format);
                b.write_color(resources::EMISSIVE, targets.emissive_format);
                b.write_color(resources::MODEL, targets.model_format);
                // Over what `acacia-material::AcaciaGBufferFeature` drew when it ran
                // first, each target loading it, so the passes that read the
                // G-buffer and its depth see both.
                b.write_depth(resources::DEPTH, depth_format);
                b.set_packed_color(
                    resources::ALBEDO,
                    resources::DEPTH,
                    acacia_render::resource::PackedColorKind::Albedo,
                );
                b.set_packed_color(
                    resources::NORMAL,
                    resources::DEPTH,
                    acacia_render::resource::PackedColorKind::Normal,
                );
                b.set_packed_color(
                    resources::METALLIC_ROUGHNESS,
                    resources::DEPTH,
                    acacia_render::resource::PackedColorKind::MetallicRoughness,
                );
                b.set_execute_with_world(|ctx, world, res| {
                    let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                        return;
                    };
                    draw_terrain_passes(ctx, world, &resources, res.gpu, TerrainPassKind::GBuffer, None, None);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaTerrainGBufferFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(resources::ALBEDO.into()),
            PipelineSlot::Color(resources::NORMAL.into()),
            PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into()),
            PipelineSlot::Color(resources::EMISSIVE.into()),
            PipelineSlot::Color(resources::MODEL.into()),
            PipelineSlot::Depth(resources::DEPTH.into()),
        ]
    }
}

// ---------------------------------------------------------------------------
// Shared draw loop
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(crate) enum TerrainUniformUse {
    Output,
    FrameShadow(usize),
}

impl TerrainUniformUse {
    fn output_streams(self, world: &World) -> Option<Arc<TerrainUniformStreams>> {
        if !matches!(self, Self::Output)
            || world
                .get_resource::<acacia_render::camera::CurrentRenderCameraOutput>()
                .is_none()
        {
            return None;
        }
        let history = world.get_resource::<acacia_render::view_history::CurrentViewHistory>()?;
        Some(history.state().get_or_default())
    }

    fn index(self, terrain: usize, terrain_count: usize) -> Option<usize> {
        if terrain >= terrain_count {
            return None;
        }
        let block = match self {
            Self::Output => 0,
            Self::FrameShadow(view) => view.checked_add(1)?,
        };
        block.checked_mul(terrain_count)?.checked_add(terrain)
    }
}

/// Distinguishes which terrain pipeline the shared draw helper
/// binds. The GBuffer / Shadow / Debug features all iterate the
/// same `(Terrain3D, TerrainGpuStorage)` pairs and use the same
/// frame + ring uniform layouts; only the pipeline differs.
#[derive(Clone, Copy)]
pub(crate) enum TerrainPassKind<'a> {
    Forward(&'a acacia_gpu::api::RenderPipeline),
    GBuffer,
    Shadow {
        center: Vec2,
        uniform_use: TerrainUniformUse,
        bias: acacia_rhi::DepthBiasState,
    },
    /// The LOD overlay, drawn into an output of this format.
    Debug(TextureFormat),
}

fn frustum_for_pass(world: &World, kind: TerrainPassKind<'_>, shadow_view_proj: Option<Mat4>) -> Option<Frustum> {
    match kind {
        TerrainPassKind::Shadow { .. } => shadow_view_proj.map(|matrix| Frustum::from_view_proj(matrix.to_script())),
        TerrainPassKind::Forward(_) | TerrainPassKind::GBuffer | TerrainPassKind::Debug(_) => {
            active_camera_frustum(world)
        }
    }
}

/// Puts `bytes` in the copy of use `index` of `streams`, written by the pass
/// `context` records when the copy does not hold them yet.
fn stream_uniform(
    context: &mut acacia_render::RenderPassContext<'_>,
    gpu: &GpuDevice,
    streams: &StreamedBuffers,
    index: usize,
    bytes: &[u8],
) -> Result<acacia_gpu::api::Buffer, acacia_gpu::GpuError> {
    streams.get(index).write(gpu, bytes, |buffer, bytes| {
        context.write_buffer(buffer, 0, bytes);
    })
}
mod draw;
pub(crate) use draw::draw_terrain_passes;

/// Terrains the passes draw: an enabled `Terrain3D` with GPU storage on an
/// entity active in the hierarchy.
fn terrain_draw_entities(world: &World) -> Vec<Entity> {
    let mut terrains = Vec::new();
    world.query_each::<Entity, Active, (With<Terrain3D>, With<TerrainGpuStorage>)>(|entity| {
        terrains.push(entity);
    });
    terrains
}

mod features;
mod uniforms;

pub use features::{AcaciaTerrainDebugLodFeature, AcaciaTerrainShadowFeature};
use uniforms::{align_dynamic_offset, build_frame_uniform, camera_xz, terrain_layer_mask};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/render/mod.rs"]
mod tests;
