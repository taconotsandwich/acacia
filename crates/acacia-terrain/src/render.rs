//! Render features for terrain.
//!
//! Spec the design notes §5 ("Render Passes") and §11 (shader entry
//! points). Each feature owns one render-graph pass:
//!
//! - [`TerrainGBufferFeature`]: writes terrain into the deferred
//!   GBuffer (albedo / normal / metallic-roughness) and the shared
//!   depth target. Composes with `acacia-material::GBufferFeature`
//!   by reading the existing `"depth"` resource if present so terrain
//!   and meshes share one depth buffer.
//! - [`TerrainShadowFeature`]: depth-only pass writing into the
//!   shared shadow atlas. Optional — when the shadow pipeline is
//!   not in use, the feature short-circuits.
//! - [`TerrainDebugLodFeature`]: replacement-mode debug overlay
//!   that draws each ring in a distinct colour band. Gated by the
//!   [`TerrainDebugSettings::lod_overlay`] resource so a release
//!   build never executes the debug pipeline by accident.
//!
//! Each feature's `build()` is invoked once per frame by the render
//! pipeline orchestrator (`acacia_render::pipeline::RenderPipeline`).
//! `set_execute_with_world` stores the per-frame draw closure that
//! the graph runs after every pass's resource layout is finalised.
//!
//! ## Tile draws
//!
//! Per-tile draws iterate the `(Terrain3D, TerrainGpuTextures)` pairs
//! the upload system materialises. Tiles without GPU textures (still
//! `Loading`, or the tile-upload system has not run yet) are skipped
//! — the empty path is what the spec §15 zero-layer / no-tile
//! failure-mode test exercises.
//!
//! ## Verification
//!
//! The wiring (pass registration, resource discovery, closure
//! construction) is covered by the `#[test]` module below.

use acacia_core::Entity;
use acacia_ecs::{Active, With, World};
use acacia_gpu::api::TextureFormat;
use acacia_gpu::{GpuDevice, StreamedBuffers};
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::FRAME_TARGET_GRAPH_OUTPUT;
use acacia_render3d::Frustum;
use glam::{Mat4, Vec2};

use crate::clipmap::compute_clipmap_state;
use crate::components::Terrain3D;
use crate::data::TerrainData;
use crate::debug::{TerrainDebugSettings, TerrainRenderSettings};
use crate::gpu_storage::TerrainGpuStorage;
use crate::grid_mesh::rendered_base_resolution;
use crate::pipeline::{
    GBufferTargets, LayerParams, LayerParamsUniform, RingUniform, TerrainFrameUniform,
};
use crate::render_resources::TerrainRenderResources;
use crate::view_buffer::{active_camera_frustum, active_camera_world_position};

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
    /// Emissive attachment (RGBA16F), holding the fragment's depth in its
    /// alpha for the deferred lighting to place it with.
    pub const EMISSIVE: &str = "emissive";
    /// Shared depth target.
    pub const DEPTH: &str = "depth";
    /// Shadow atlas depth target the `TerrainShadowFeature` writes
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
pub struct TerrainGBufferFeature;

impl RenderFeature for TerrainGBufferFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_gbuffer"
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
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(resources::ALBEDO.into()),
            PipelineSlot::Color(resources::NORMAL.into()),
            PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into()),
            PipelineSlot::Color(resources::EMISSIVE.into()),
            PipelineSlot::Depth(resources::DEPTH.into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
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
            b.write_color(
                resources::METALLIC_ROUGHNESS,
                targets.metallic_roughness_format,
            );
            b.write_color(resources::EMISSIVE, targets.emissive_format);
            // Over what `acacia-material::GBufferFeature` drew when it ran
            // first, each target loading it, so the passes that read the
            // G-buffer and its depth see both.
            b.write_depth(resources::DEPTH, depth_format);
            b.set_execute_with_world(|ctx, world, res| {
                let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                draw_terrain_passes(
                    ctx,
                    world,
                    &resources,
                    res.gpu,
                    TerrainPassKind::GBuffer,
                    None,
                    None,
                );
            });
        });
    }
}

// ---------------------------------------------------------------------------
// Shared draw loop
// ---------------------------------------------------------------------------

/// Distinguishes which terrain pipeline the shared draw helper
/// binds. The GBuffer / Shadow / Debug features all iterate the
/// same `(Terrain3D, TerrainGpuStorage)` pairs and use the same
/// frame + ring uniform layouts; only the pipeline differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerrainPassKind {
    GBuffer,
    Shadow,
    /// The LOD overlay, drawn into an output of this format.
    Debug(TextureFormat),
}

fn frustum_for_pass(
    world: &World,
    kind: TerrainPassKind,
    shadow_view_proj: Option<Mat4>,
) -> Option<Frustum> {
    match kind {
        TerrainPassKind::Shadow => shadow_view_proj.map(Frustum::from_view_proj),
        TerrainPassKind::GBuffer | TerrainPassKind::Debug(_) => active_camera_frustum(world),
    }
}

/// Walks every visible `Terrain3D` and issues `draw_indexed` per ring
/// against the per-terrain GPU textures. Shared between the three
/// render features so the per-tile loop lands in exactly one place.
///
/// Read-only on the world. The frame, ring and layer uniforms of each
/// terrain stream through the copies [`TerrainRenderResources`] keeps for
/// it, so a still terrain writes them once; the bind groups are made each
/// frame.
///
/// `view_bind_group_override` lets the shadow pass swap the
/// group-0 view binding for a per-cascade light-space view-projection
/// bind group. When `None` the resource's own `view_bind_group`
/// (which mirrors the active camera) is used — that path is what
/// GBuffer / Debug always take. `shadow_view_proj` supplies the
/// light-space culling frustum for a shadow cascade.
fn draw_terrain_passes(
    context: &mut acacia_render::RenderPassContext<'_>,
    world: &World,
    resources: &TerrainRenderResources,
    gpu: &GpuDevice,
    kind: TerrainPassKind,
    view_bind_group_override: Option<&acacia_gpu::api::BindGroup>,
    shadow_view_proj: Option<Mat4>,
) {
    // Collect terrain entities up-front so we never iterate
    // archetypes while holding refs into them.
    let terrains = terrain_draw_entities(world);
    if terrains.is_empty() {
        return;
    }

    let ring_aligned = align_dynamic_offset(
        std::mem::size_of::<RingUniform>() as u32,
        gpu.limits().min_uniform_buffer_offset_alignment,
    );
    let camera_xz = camera_xz(world);
    // Shadow passes cull against the cascade's light-space frustum;
    // camera-space passes cull against the active Base camera. A
    // missing frustum disables culling for headless and test paths.
    let frustum = frustum_for_pass(world, kind, shadow_view_proj);

    let pipeline = match kind {
        TerrainPassKind::GBuffer => resources.gbuffer_pipeline.clone(),
        TerrainPassKind::Shadow => resources.shadow_pipeline.clone(),
        TerrainPassKind::Debug(color_format) => {
            let Some(pipeline) = resources.debug_pipeline_for(gpu, color_format) else {
                return;
            };
            pipeline
        }
    };
    context.pass().set_pipeline(&pipeline);
    let view_bg = view_bind_group_override.unwrap_or(&resources.view_bind_group);
    context.pass().set_bind_group(0, view_bg, &[]);

    // Resolve the runtime render toggles once per pass. Missing
    // resource → spec-default values (everything off, threshold 0.5,
    // sharpness 4.0); the `TerrainRenderPlugin` installs the default
    // resource at startup so the `Option` only resolves to `None` in
    // headless tests that skip the render plugin.
    let render_settings = world
        .get_resource::<TerrainRenderSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();

    for (index, terrain_entity) in terrains.into_iter().enumerate() {
        let Some(terrain) = world.get_component::<Terrain3D>(terrain_entity) else {
            continue;
        };
        let Some(storage) = world.get_component::<TerrainGpuStorage>(terrain_entity) else {
            continue;
        };
        let Some(textures) = storage.textures() else {
            continue;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            continue;
        };
        // The grid mesh is cached at the rendered resolution, which the
        // rings and the shader lay their vertices out on.
        let base_resolution = rendered_base_resolution(terrain.clipmap_base_resolution);
        let Some(grid_mesh) = resources.grid_meshes.get(&base_resolution) else {
            // No grid mesh cached for this resolution — prepare
            // system should have populated it. Skip rather than
            // crashing.
            tracing::trace!(
                "terrain render: no grid mesh cached for resolution {}; skipping",
                base_resolution,
            );
            continue;
        };

        let state = compute_clipmap_state(
            camera_xz,
            terrain.clipmap_levels,
            base_resolution,
            terrain.tile_world_size / base_resolution as f32,
        );
        if state.rings.is_empty() {
            continue;
        }

        // Build per-frame uniform. Triplanar + inline DEBUG_LOD
        // toggles are pulled from `TerrainRenderSettings` (resolved
        // above once per pass); spec §5 / §11 defaults map to
        // "everything off, threshold 0.5, sharpness 4.0" so the
        // GBuffer fragment shader keeps the planar XZ sample path
        // unless the resource flips a flag on.
        let frame = build_frame_uniform(&terrain, &terrain_data, &storage, render_settings);
        let frame_bytes = bytemuck::bytes_of(&frame);
        let frame_buffer =
            match stream_uniform(context, gpu, &resources.frame_uniforms, index, frame_bytes) {
                Ok(buffer) => buffer,
                Err(error) => {
                    tracing::warn!(%error, "failed to allocate terrain frame uniform");
                    continue;
                }
            };

        // Build per-ring uniforms, packed with dynamic-offset
        // alignment so a single bind group + dynamic offset can
        // select any ring.
        let ring_count = state.rings.len() as u32;
        let ring_buffer_size = (ring_count * ring_aligned) as u64;
        let mut ring_bytes = vec![0u8; ring_buffer_size as usize];
        // `last_index` flags the outermost (coarsest) ring so the
        // vertex shader's LOD transition blend can short-circuit:
        // there is no next-coarser ring at that level to mix toward.
        // Spec §5 "LOD Transition Blending".
        let last_ring_index = state.rings.len().saturating_sub(1);
        for (i, ring) in state.rings.iter().enumerate() {
            let offset = i * ring_aligned as usize;
            let ring_uniform = RingUniform {
                world_offset: ring.world_offset.to_array(),
                cell_scale: ring.cell_scale,
                lod_level: ring.lod_level,
                heightmap_uv_offset: ring.heightmap_uv_offset.to_array(),
                heightmap_uv_scale: ring.heightmap_uv_scale.to_array(),
                base_resolution,
                is_outermost: if i == last_ring_index { 1 } else { 0 },
                _padding: [0, 0],
            };
            let bytes = bytemuck::bytes_of(&ring_uniform);
            ring_bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
        }
        let ring_buffer =
            match stream_uniform(context, gpu, &resources.ring_uniforms, index, &ring_bytes) {
                Ok(buffer) => buffer,
                Err(error) => {
                    tracing::warn!(%error, "failed to allocate terrain ring uniform");
                    continue;
                }
            };

        // Per-terrain layer params uniform: feeds the fragment-shader
        // height-weighted blend (`height_blend` in `terrain_fragment.wgsl`).
        // Entries past `terrain_data.layers.len()` are left at their
        // `Default` (height_scale = 0.5, etc.); the shader iterates
        // only `frame.num_layers` slots so the extras are unread.
        let mut layer_params_uniform = LayerParamsUniform::default();
        for (i, layer) in terrain_data.layers.iter().take(16).enumerate() {
            layer_params_uniform.params[i] = LayerParams {
                tiling: layer.tiling.to_array(),
                roughness: layer.roughness,
                height_scale: layer.height_scale,
            };
        }
        let layer_bytes = bytemuck::bytes_of(&layer_params_uniform);
        let layer_params_buffer =
            match stream_uniform(context, gpu, &resources.layer_params, index, layer_bytes) {
                Ok(buffer) => buffer,
                Err(error) => {
                    tracing::warn!(%error, "failed to allocate terrain layer parameters");
                    continue;
                }
            };

        // group 1: frame uniform (binding 0, fixed) + ring uniform
        // (binding 1, dynamic offset) + layer params uniform
        // (binding 2, fixed; fragment-only).
        let frame_ring_bg = match gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.terrain.frame_ring_bg"),
            layout: &resources.frame_ring_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: frame_buffer.as_entire_binding(),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Buffer(
                        acacia_gpu::api::BufferBinding {
                            buffer: &ring_buffer,
                            offset: 0,
                            // Only one ring is visible at a time via the
                            // dynamic offset; size matches one ring.
                            size: acacia_gpu::api::BufferSize::new(
                                std::mem::size_of::<RingUniform>() as u64,
                            ),
                        },
                    ),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: layer_params_buffer.as_entire_binding(),
                },
            ],
        }) {
            Ok(bind_group) => bind_group,
            Err(error) => {
                tracing::warn!(%error, "failed to create terrain frame bind group");
                continue;
            }
        };

        // group 2: texture arrays (heightmap, splatmap, layer
        // albedo/normal) + samplers. Identical layout for every
        // pass — the shadow pipeline only reads bindings 0+1 but
        // binds the rest for layout compatibility.
        let heightmap_view =
            textures
                .heightmap
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.heightmap.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        let splatmap_view =
            textures
                .splatmap
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.splatmap.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        let layer_albedo_view =
            textures
                .layer_albedo
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.layer_albedo.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        let layer_normal_view =
            textures
                .layer_normal
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.layer_normal.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        // Per-tile precomputed world-space normal map (spec §5 / §11
        // `TERRAIN_PRECOMPUTED_NORMALS`). Same per-tile array-layer
        // layout as the heightmap so the vertex stage's
        // `tile_slot_map` lookup doubles as the normal-map slot
        // index. Unloaded slots carry zero-init bytes — the runtime
        // gates this binding's sample against
        // `frame.use_precomputed_normals` (set elsewhere in this
        // function based on whether any slot has uploaded data), so
        // sampling the zero-init memory never happens.
        let terrain_normal_view =
            textures
                .terrain_normal
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.terrain_normal.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        // The slot map buffer must exist (rebuilt by the upload
        // system after slot writes). If it's missing, skip this
        // terrain — the BGL binding 7 has no fallback.
        let Some(slot_map_buf) = storage.slot_map_buffer() else {
            tracing::trace!(
                "terrain render: slot map buffer not ready for terrain {terrain_entity:?}; \
                 skipping",
            );
            continue;
        };
        // The hole-mask buffer is allocated alongside the slot map
        // by the upload system. The BGL binding 8 declaration is a
        // hard requirement (read_only storage with no fallback);
        // skip the terrain when it has not been built yet — the
        // following frame will catch the next ensure call.
        let Some(hole_mask_buf) = storage.hole_mask_buffer() else {
            tracing::trace!(
                "terrain render: hole mask buffer not ready for terrain {terrain_entity:?}; \
                 skipping",
            );
            continue;
        };
        let texture_bg = match gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.terrain.texture_bg"),
            layout: &resources.texture_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(&heightmap_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&resources.linear_sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: acacia_gpu::api::BindingResource::TextureView(&splatmap_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 3,
                    resource: acacia_gpu::api::BindingResource::Sampler(&resources.linear_sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 4,
                    resource: acacia_gpu::api::BindingResource::TextureView(&layer_albedo_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 5,
                    resource: acacia_gpu::api::BindingResource::TextureView(&layer_normal_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 6,
                    resource: acacia_gpu::api::BindingResource::Sampler(&resources.linear_sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 7,
                    resource: slot_map_buf.as_entire_binding(),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 8,
                    resource: hole_mask_buf.as_entire_binding(),
                },
                // Binding 9: precomputed normal map (spec §5 / §11
                // `TERRAIN_PRECOMPUTED_NORMALS`). Now wired to the
                // dedicated `terrain_normal` texture populated by
                // `upload_tile_normal_map` from the tile's normal-map
                // payload. The vertex stage gates its sample against
                // `frame.use_precomputed_normals` until the first
                // baked tile upload completes.
                acacia_gpu::api::BindGroupEntry {
                    binding: 9,
                    resource: acacia_gpu::api::BindingResource::TextureView(&terrain_normal_view),
                },
            ],
        }) {
            Ok(bind_group) => bind_group,
            Err(error) => {
                tracing::warn!(%error, "failed to create terrain texture bind group");
                continue;
            }
        };

        context.pass().set_bind_group(2, &texture_bg, &[]);
        context
            .pass()
            .set_index_buffer(grid_mesh.index_buffer.slice(..), grid_mesh.index_format);

        for (ring_idx, ring) in state.rings.iter().enumerate() {
            // Frustum-cull rings whose bounding sphere is entirely
            // outside the view. Bounding sphere centre = ring centre
            // at the height-range midpoint; radius covers half the
            // ring's XZ extent + the height-range half-extent so
            // even tall terrain near a ring corner stays inside.
            if let Some(ref frustum) = frustum {
                let extent = ring.cell_scale * base_resolution as f32;
                let centre_x = terrain.world_origin_xz.x + ring.world_offset.x + extent * 0.5;
                let centre_z = terrain.world_origin_xz.y + ring.world_offset.y + extent * 0.5;
                let half_height = (terrain_data.height_range.1 - terrain_data.height_range.0) * 0.5;
                let centre_y = (terrain_data.height_range.0 + terrain_data.height_range.1) * 0.5;
                // Radius = sqrt(2) * half_extent_xz + half_height
                // covers a corner-of-XZ-square + top-of-height case.
                let half_extent_xz = extent * 0.5;
                let radius = (half_extent_xz * std::f32::consts::SQRT_2) + half_height;
                let centre = glam::Vec3::new(centre_x, centre_y, centre_z);
                if !frustum.contains_sphere(centre, radius) {
                    continue;
                }
            }
            let dyn_offset = (ring_idx as u32) * ring_aligned;
            context
                .pass()
                .set_bind_group(1, &frame_ring_bg, &[dyn_offset]);
            context
                .pass()
                .draw_indexed(0..grid_mesh.index_count, 0, 0..1);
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

pub use features::{TerrainDebugLodFeature, TerrainShadowFeature};
use uniforms::{align_dynamic_offset, build_frame_uniform, camera_xz};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/render/mod.rs"]
mod tests;
