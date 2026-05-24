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
//! Per-tile draws iterate the `(Terrain, TerrainGpuTextures)` pairs
//! the upload system materialises. Tiles without GPU textures (still
//! `Loading`, or the tile-upload system has not run yet) are skipped
//! — the empty path is what the spec §15 zero-layer / no-tile
//! failure-mode test exercises.
//!
//! ## Verification boundary
//!
//! Spec §15 lines 1915-1918 calls out that GPU clipmap rendering
//! correctness cannot be deterministically tested in wgpu's software
//! rasterizer. Tests here verify the wiring (pass registration,
//! resource discovery, closure construction) — pixel-exact output is
//! a manual-inspection item.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use glam::Vec2;
use wgpu::TextureFormat;

use crate::clipmap::compute_clipmap_state;
use crate::components::Terrain;
use crate::debug::TerrainDebugSettings;
use crate::gpu_storage::TerrainGpuStorage;
use crate::pipeline::{LayerParams, LayerParamsUniform, RingUniform, TerrainFrameUniform};
use crate::render_resources::TerrainRenderResources;
use crate::view_buffer::{active_camera_frustum, active_camera_world_position};

/// Render-target attachment names used by the terrain features.
/// Centralised here so a rename never drifts between the
/// gbuffer / shadow / debug passes.
pub mod resources {
    /// Albedo color attachment (RGBA8 sRGB).
    pub const ALBEDO: &str = "albedo";
    /// World-space normal attachment (RGBA16F).
    pub const NORMAL: &str = "normal";
    /// Metallic/roughness attachment (RG8).
    pub const METALLIC_ROUGHNESS: &str = "metallic_roughness";
    /// Shared depth target.
    pub const DEPTH: &str = "depth";
    /// Shadow atlas depth target the `TerrainShadowFeature` writes
    /// into. Optional; absent when no light casts shadows.
    pub const SHADOW_ATLAS: &str = "shadow_atlas";
    /// Swapchain LDR output the debug overlay composites onto.
    pub const OUTPUT: &str = "output";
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
    fn name(&self) -> &str {
        "Terrain GBuffer"
    }
    fn description(&self) -> &str {
        "Writes terrain albedo, normal, and metallic/roughness into the deferred GBuffer."
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(resources::ALBEDO.into()),
            PipelineSlot::Color(resources::NORMAL.into()),
            PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into()),
            PipelineSlot::Depth(resources::DEPTH.into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let depth_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .map(|s| s.depth_format)
            .unwrap_or(TextureFormat::Depth32Float);
        // GBuffer color formats are fixed by the spec; see
        // `GBufferTargets::default`.
        let albedo_format = TextureFormat::Rgba8UnormSrgb;
        let normal_format = TextureFormat::Rgba16Float;
        let mr_format = TextureFormat::Rg8Unorm;

        let depth_already_present = graph.has_resource(resources::DEPTH);

        graph.add_pass(TERRAIN_GBUFFER_PASS, |b| {
            b.write_color(resources::ALBEDO, albedo_format);
            b.write_color(resources::NORMAL, normal_format);
            b.write_color(resources::METALLIC_ROUGHNESS, mr_format);
            // Compose with `acacia-material::GBufferFeature`: read
            // the existing depth target if it has already been
            // written, otherwise create it. Either way, terrain
            // draws contribute depth via the pipeline's
            // `depth_write_enabled = true`.
            if depth_already_present {
                b.read_depth(resources::DEPTH);
            } else {
                b.write_depth(resources::DEPTH, depth_format);
            }
            b.set_execute_with_world(|ctx, world, _res| {
                let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                let Some(gpu) = world.get_resource::<GpuDevice>() else {
                    return;
                };
                draw_terrain_passes(
                    ctx.wgpu_pass(),
                    world,
                    resources,
                    gpu,
                    TerrainPassKind::GBuffer,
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
/// same `(Terrain, TerrainGpuStorage)` pairs and use the same
/// frame + ring uniform layouts; only the pipeline differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerrainPassKind {
    GBuffer,
    Shadow,
    Debug,
}

/// Walks every visible `Terrain` and issues `draw_indexed` per ring
/// against the per-terrain GPU textures. Shared between the three
/// render features so the per-tile loop lands in exactly one place.
///
/// Read-only on the world; allocates per-terrain frame + ring
/// uniform buffers and bind groups each frame. The allocations are
/// dropped at the end of the closure (wgpu's reference-counted
/// resource model keeps them alive until the encoded commands are
/// submitted), so the per-frame churn is acceptable.
fn draw_terrain_passes(
    pass: &mut wgpu::RenderPass<'_>,
    world: &World,
    resources: &TerrainRenderResources,
    gpu: &GpuDevice,
    kind: TerrainPassKind,
) {
    // Collect terrain entities up-front so we never iterate
    // archetypes while holding refs into them.
    let terrain_tid = ComponentTypeId::of::<Terrain>();
    let storage_tid = ComponentTypeId::of::<TerrainGpuStorage>();
    let mut terrains: Vec<Entity> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if table.has_component(terrain_tid) && table.has_component(storage_tid) {
            terrains.extend(table.entities().iter().copied());
        }
    }
    if terrains.is_empty() {
        return;
    }

    let device = gpu.device();
    let queue = gpu.queue();
    let ring_aligned = align_dynamic_offset(
        std::mem::size_of::<RingUniform>() as u32,
        device.limits().min_uniform_buffer_offset_alignment,
    );
    let camera_xz = camera_xz(world);
    // Frustum is None when no Base camera exists (headless / test);
    // the draw loop treats `None` as "don't cull" so the existing
    // no-camera tests still pass.
    let frustum = active_camera_frustum(world);

    let pipeline = match kind {
        TerrainPassKind::GBuffer => &resources.gbuffer_pipeline,
        TerrainPassKind::Shadow => &resources.shadow_pipeline,
        TerrainPassKind::Debug => &resources.debug_pipeline,
    };
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &resources.view_bind_group, &[]);

    for terrain_entity in terrains {
        let Some(terrain) = world.get_component::<Terrain>(terrain_entity) else {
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
        let Some(grid_mesh) = resources.grid_meshes.get(&terrain.clipmap_base_resolution) else {
            // No grid mesh cached for this resolution — prepare
            // system should have populated it. Skip rather than
            // crashing.
            tracing::trace!(
                "terrain render: no grid mesh cached for resolution {}; skipping",
                terrain.clipmap_base_resolution,
            );
            continue;
        };

        let state = compute_clipmap_state(
            camera_xz,
            terrain.clipmap_levels,
            terrain.clipmap_base_resolution,
            terrain.tile_world_size / terrain.clipmap_base_resolution as f32,
        );
        if state.rings.is_empty() {
            continue;
        }

        // Build per-frame uniform. The triplanar fields default to
        // the spec-recommended values (off, threshold 0.5, sharpness
        // 4.0) so the GBuffer fragment shader uses the existing
        // planar XZ sample for every fragment — runtime triplanar
        // toggling lands once the editor inspector / debug Resource
        // gains a triplanar tunable (follow-up to spec §5 / §11).
        let frame = TerrainFrameUniform {
            origin: terrain.world_origin_xz.to_array(),
            tile_world_size: terrain.tile_world_size,
            base_resolution: terrain.clipmap_base_resolution as f32,
            height_min: terrain_data.height_range.0,
            height_max: terrain_data.height_range.1,
            num_layers: terrain_data.layers.len().min(16) as u32,
            heightmap_format: match terrain_data.heightmap_format {
                crate::data::HeightmapFormat::R16Unorm => 0,
                crate::data::HeightmapFormat::R32Float => 1,
            },
            grid_size: terrain.grid_size.to_array(),
            hole_mask_words_per_slot: storage.hole_mask_words_per_slot(),
            enable_triplanar: 0,
            triplanar_threshold: 0.5,
            triplanar_sharpness: 4.0,
            // Inline LOD-color overlay: spec §11 `TERRAIN_DEBUG_LOD`.
            // Off by default; the dedicated replacement-mode debug
            // pipeline (gated by `TerrainDebugSettings::lod_overlay`)
            // covers the existing visualisation use-case. The inline
            // variant is a follow-up wiring target once the editor
            // inspector adds a second debug toggle.
            debug_lod_overlay: 0,
            // Spec §5 default: 10% of the ring's edge length is the
            // blend band where the vertex shader morphs this ring's
            // height samples into the next-coarser ring's sample
            // resolution. The outermost ring (flagged in
            // `RingUniform.is_outermost`) skips the blend.
            lod_transition_width: 0.1,
            // `TERRAIN_PRECOMPUTED_NORMALS` (spec §5 / §11). Off by
            // default — the fragment shader runs its existing
            // central-difference gradient. When the upload-side
            // sub-commit (2b) lands and the tile blob carries a
            // `TNRM` chunk, the inspector / runtime can flip this
            // to 1 to use the per-vertex sampled normal instead.
            // In the current shader-only sub-commit (2a) the
            // normal-map binding (group 2 binding 9) is satisfied
            // by the heightmap view as a placeholder, so flipping
            // the flag now would feed the heightmap texel into the
            // normal decode and produce nonsense.
            use_precomputed_normals: 0,
            _frame_pad_2: [0, 0, 0],
        };
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia.terrain.frame_uniform"),
            size: std::mem::size_of::<TerrainFrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&frame_buffer, 0, bytemuck::bytes_of(&frame));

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
                base_resolution: terrain.clipmap_base_resolution,
                is_outermost: if i == last_ring_index { 1 } else { 0 },
                _padding: [0, 0],
            };
            let bytes = bytemuck::bytes_of(&ring_uniform);
            ring_bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
        }
        let ring_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia.terrain.ring_uniform"),
            size: ring_buffer_size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&ring_buffer, 0, &ring_bytes);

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
        let layer_params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia.terrain.layer_params_uniform"),
            size: std::mem::size_of::<LayerParamsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &layer_params_buffer,
            0,
            bytemuck::bytes_of(&layer_params_uniform),
        );

        // group 1: frame uniform (binding 0, fixed) + ring uniform
        // (binding 1, dynamic offset) + layer params uniform
        // (binding 2, fixed; fragment-only).
        let frame_ring_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.terrain.frame_ring_bg"),
            layout: &resources.frame_ring_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &ring_buffer,
                        offset: 0,
                        // Only one ring is visible at a time via the
                        // dynamic offset; size matches one ring.
                        size: std::num::NonZeroU64::new(std::mem::size_of::<RingUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: layer_params_buffer.as_entire_binding(),
                },
            ],
        });

        // group 2: texture arrays (heightmap, splatmap, layer
        // albedo/normal) + samplers. Identical layout for every
        // pass — the shadow pipeline only reads bindings 0+1 but
        // binds the rest for layout compatibility.
        let heightmap_view = textures
            .heightmap
            .create_view(&wgpu::TextureViewDescriptor {
                label: Some("acacia.terrain.heightmap.view"),
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
        let splatmap_view = textures.splatmap.create_view(&wgpu::TextureViewDescriptor {
            label: Some("acacia.terrain.splatmap.view"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let layer_albedo_view = textures
            .layer_albedo
            .create_view(&wgpu::TextureViewDescriptor {
                label: Some("acacia.terrain.layer_albedo.view"),
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
        let layer_normal_view = textures
            .layer_normal
            .create_view(&wgpu::TextureViewDescriptor {
                label: Some("acacia.terrain.layer_normal.view"),
                dimension: Some(wgpu::TextureViewDimension::D2Array),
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
        let texture_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.terrain.texture_bg"),
            layout: &resources.texture_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&heightmap_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&resources.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&splatmap_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&resources.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&layer_albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&layer_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&resources.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: slot_map_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: hole_mask_buf.as_entire_binding(),
                },
                // Binding 9: precomputed normal map (spec §5 / §11
                // `TERRAIN_PRECOMPUTED_NORMALS`). The shader-only
                // sub-commit (2a) binds the heightmap view as a
                // placeholder so the BGL declaration is satisfied
                // without needing a dedicated normal texture yet.
                // `frame.use_precomputed_normals` defaults to 0, so
                // the placeholder is never sampled. Sub-commit 2b
                // replaces the placeholder with a per-terrain normal
                // map texture populated from the tile blob.
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&heightmap_view),
                },
            ],
        });

        pass.set_bind_group(2, &texture_bg, &[]);
        pass.set_index_buffer(grid_mesh.index_buffer.slice(..), grid_mesh.index_format);

        for (ring_idx, ring) in state.rings.iter().enumerate() {
            // Frustum-cull rings whose bounding sphere is entirely
            // outside the view. Bounding sphere centre = ring centre
            // at the height-range midpoint; radius covers half the
            // ring's XZ extent + the height-range half-extent so
            // even tall terrain near a ring corner stays inside.
            if let Some(ref frustum) = frustum {
                let extent = ring.cell_scale * terrain.clipmap_base_resolution as f32;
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
            pass.set_bind_group(1, &frame_ring_bg, &[dyn_offset]);
            pass.draw_indexed(0..grid_mesh.index_count, 0, 0..1);
        }
    }
}

/// Round `size` up to the nearest multiple of `alignment`.
///
/// wgpu requires that the dynamic offset passed to
/// `set_bind_group` be a multiple of the device's
/// `min_uniform_buffer_offset_alignment` (commonly 256 on desktop,
/// 16 on some integrated profiles). Padding each `RingUniform` slot
/// to that alignment lets a single underlying buffer hold every
/// ring's data with `ring_index * ring_aligned` as the offset.
fn align_dynamic_offset(size: u32, alignment: u32) -> u32 {
    if alignment <= 1 {
        return size;
    }
    size.div_ceil(alignment) * alignment
}

fn camera_xz(world: &World) -> Vec2 {
    let pos = active_camera_world_position(world);
    Vec2::new(pos.x, pos.z)
}

/// Terrain contribution to the shared shadow atlas.
#[derive(Debug, Default)]
pub struct TerrainShadowFeature;

impl RenderFeature for TerrainShadowFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_shadow"
    }
    fn name(&self) -> &str {
        "Terrain Shadow"
    }
    fn description(&self) -> &str {
        "Renders terrain depth into the shared shadow atlas per cascade."
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Only contribute when the shadow atlas is in use — without
        // it the pass would have nothing to write into and the
        // graph would fail validation.
        if !graph.has_resource(resources::SHADOW_ATLAS) {
            return;
        }
        let _ = world;
        graph.add_pass(TERRAIN_SHADOW_PASS, |b| {
            // The atlas is already declared by the mesh shadow
            // pass; we attach as an additional writer so terrain
            // depth is accumulated into the same texture.
            b.write_to(resources::SHADOW_ATLAS);
            b.set_execute_with_world(|ctx, world, _res| {
                let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                let Some(gpu) = world.get_resource::<GpuDevice>() else {
                    return;
                };
                draw_terrain_passes(
                    ctx.wgpu_pass(),
                    world,
                    resources,
                    gpu,
                    TerrainPassKind::Shadow,
                );
            });
        });
    }
}

/// LOD-color debug overlay. Toggled by
/// [`crate::debug::TerrainDebugSettings`].
#[derive(Debug, Default)]
pub struct TerrainDebugLodFeature;

impl RenderFeature for TerrainDebugLodFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_debug_lod"
    }
    fn name(&self) -> &str {
        "Terrain Debug LOD"
    }
    fn description(&self) -> &str {
        "Replacement overlay that tints each clipmap ring with a distinct LOD colour."
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some(settings) = world.get_resource::<TerrainDebugSettings>().copied() else {
            return;
        };
        if !settings.lod_overlay {
            return;
        }
        let debug_format = world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|ft| ft.format)
            .unwrap_or_else(|| {
                world
                    .get_resource::<RenderTargetSettings>()
                    .copied()
                    .map(|s| s.ldr_format)
                    .unwrap_or(TextureFormat::Rgba8UnormSrgb)
            });
        graph.add_pass(TERRAIN_DEBUG_LOD_PASS, |b| {
            b.write_color(resources::OUTPUT, debug_format);
            b.set_execute_with_world(|ctx, world, _res| {
                let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                let Some(gpu) = world.get_resource::<GpuDevice>() else {
                    return;
                };
                draw_terrain_passes(
                    ctx.wgpu_pass(),
                    world,
                    resources,
                    gpu,
                    TerrainPassKind::Debug,
                );
            });
        });
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_render::graph::RenderGraph;

    #[test]
    fn gbuffer_feature_advertises_correct_pipeline_slots() {
        let feature = TerrainGBufferFeature;
        let produces = feature.produces();
        // Spec §5 "Render Passes": GBuffer writes all 4 attachments.
        assert!(produces.contains(&PipelineSlot::Color(resources::ALBEDO.into())));
        assert!(produces.contains(&PipelineSlot::Color(resources::NORMAL.into())));
        assert!(produces.contains(&PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into())));
        assert!(produces.contains(&PipelineSlot::Depth(resources::DEPTH.into())));
    }

    #[test]
    fn gbuffer_feature_registers_pass_and_attachments() {
        // World with default RenderTargetSettings so depth_format is
        // resolved without panicking. No `TerrainRenderResources` —
        // the execute closure must short-circuit instead.
        let mut world = World::new();
        world.insert_resource(RenderTargetSettings::default());
        let mut graph = RenderGraph::new(1280, 720);
        TerrainGBufferFeature.build(&mut graph, &world);
        // Pass was registered + its color resources declared.
        assert!(graph.has_resource(resources::ALBEDO));
        assert!(graph.has_resource(resources::NORMAL));
        assert!(graph.has_resource(resources::METALLIC_ROUGHNESS));
        assert!(graph.has_resource(resources::DEPTH));
    }

    #[test]
    fn gbuffer_feature_reads_existing_depth_when_present() {
        let mut world = World::new();
        world.insert_resource(RenderTargetSettings::default());
        let mut graph = RenderGraph::new(1280, 720);
        // Pre-declare depth via a stub pass so the feature must
        // read it instead of writing.
        graph.add_pass("stub_depth_writer", |b| {
            b.write_depth(resources::DEPTH, TextureFormat::Depth32Float);
            b.set_execute(|_, _| {});
        });
        TerrainGBufferFeature.build(&mut graph, &world);
        // The terrain pass should still attach (no panic) and the
        // depth resource is still present.
        assert!(graph.has_resource(resources::DEPTH));
    }

    #[test]
    fn shadow_feature_short_circuits_without_atlas() {
        let world = World::new();
        let mut graph = RenderGraph::new(1280, 720);
        TerrainShadowFeature.build(&mut graph, &world);
        // No atlas in the graph -> no pass added.
        assert!(!graph.has_resource(resources::SHADOW_ATLAS));
    }

    #[test]
    fn debug_lod_feature_short_circuits_when_disabled() {
        let world = World::new();
        let mut graph = RenderGraph::new(1280, 720);
        // No `TerrainDebugSettings` resource at all -> feature
        // short-circuits and does not attach.
        TerrainDebugLodFeature.build(&mut graph, &world);
        assert!(!graph.has_resource(resources::OUTPUT));
    }

    #[test]
    fn debug_lod_feature_short_circuits_when_overlay_off() {
        let mut world = World::new();
        world.insert_resource(TerrainDebugSettings { lod_overlay: false });
        let mut graph = RenderGraph::new(1280, 720);
        TerrainDebugLodFeature.build(&mut graph, &world);
        assert!(!graph.has_resource(resources::OUTPUT));
    }

    #[test]
    fn debug_lod_feature_attaches_when_overlay_on() {
        let mut world = World::new();
        world.insert_resource(TerrainDebugSettings { lod_overlay: true });
        world.insert_resource(RenderTargetSettings::default());
        let mut graph = RenderGraph::new(1280, 720);
        TerrainDebugLodFeature.build(&mut graph, &world);
        assert!(graph.has_resource(resources::OUTPUT));
    }

    #[test]
    fn feature_ids_are_stable_and_distinct() {
        assert_eq!(TerrainGBufferFeature.id(), "acacia::terrain_gbuffer");
        assert_eq!(TerrainShadowFeature.id(), "acacia::terrain_shadow");
        assert_eq!(TerrainDebugLodFeature.id(), "acacia::terrain_debug_lod");
        assert!(TerrainGBufferFeature.is_active());
        assert!(TerrainShadowFeature.is_active());
        assert!(TerrainDebugLodFeature.is_active());
    }

    #[test]
    fn align_dynamic_offset_passes_through_unaligned_zero() {
        // `alignment <= 1` -> short-circuit to size.
        assert_eq!(align_dynamic_offset(13, 0), 13);
        assert_eq!(align_dynamic_offset(13, 1), 13);
    }

    #[test]
    fn align_dynamic_offset_rounds_up_to_multiple() {
        // `sizeof(RingUniform)` is 48 bytes; 256-aligned -> 256.
        assert_eq!(align_dynamic_offset(48, 256), 256);
        // 257 rounds up to 512.
        assert_eq!(align_dynamic_offset(257, 256), 512);
        // Exactly aligned passes through.
        assert_eq!(align_dynamic_offset(512, 256), 512);
        // 16-aligned (integrated GPU) case.
        assert_eq!(align_dynamic_offset(48, 16), 48);
        assert_eq!(align_dynamic_offset(49, 16), 64);
    }

    #[test]
    fn align_dynamic_offset_handles_zero_size() {
        assert_eq!(align_dynamic_offset(0, 256), 0);
        assert_eq!(align_dynamic_offset(0, 16), 0);
    }
}
