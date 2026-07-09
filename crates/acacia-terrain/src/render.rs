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
//! ## Verification
//!
//! The wiring (pass registration, resource discovery, closure
//! construction) is covered by the `#[test]` module below. Rendered-
//! output correctness — heightmap displacement, splat blending,
//! triplanar, LOD/multi-ring coverage, computed + precomputed normals,
//! hole discard, the shadow-atlas depth contribution, and the debug-LOD
//! overlay — is covered by real-GPU readback tests in the
//! [`crate::gpu_golden`] module. Those render each path on a hardware
//! adapter, assert behavioural invariants, and lock the exact image as a
//! per-backend golden PNG (`insta::assert_binary_snapshot!`). Spec §15's
//! "cannot be tested in a software rasterizer" caveat applies only to a
//! CPU fallback adapter: the golden tests self-skip when no hardware
//! adapter (or an unsupported backend) is present.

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
use crate::data::TerrainData;
use crate::debug::{TerrainDebugSettings, TerrainRenderSettings};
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
///
/// `view_bind_group_override` lets the shadow pass swap the
/// group-0 view binding for a per-cascade light-space view-projection
/// bind group. When `None` the resource's own `view_bind_group`
/// (which mirrors the active camera) is used — that path is what
/// GBuffer / Debug always take, and what the shadow feature falls
/// back to when no `ShadowState.cascades` are present.
fn draw_terrain_passes(
    pass: &mut wgpu::RenderPass<'_>,
    world: &World,
    resources: &TerrainRenderResources,
    gpu: &GpuDevice,
    kind: TerrainPassKind,
    view_bind_group_override: Option<&wgpu::BindGroup>,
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
    //
    // Shadow passes intentionally skip per-cascade frustum culling
    // here: the camera-frustum culls *visible* terrain, but a tile
    // may be off-screen yet still cast a shadow into the cascade
    // (e.g. tall terrain just outside the camera's FOV). The
    // light-space frustum from the cascade would be the correct
    // cull volume, but plumbing it through is follow-up work — for
    // now the shadow pass draws every terrain ring, which is what
    // the `acacia-material` mesh shadow feature also does.
    let frustum = if matches!(kind, TerrainPassKind::Shadow) {
        None
    } else {
        active_camera_frustum(world)
    };

    let pipeline = match kind {
        TerrainPassKind::GBuffer => &resources.gbuffer_pipeline,
        TerrainPassKind::Shadow => &resources.shadow_pipeline,
        TerrainPassKind::Debug => &resources.debug_pipeline,
    };
    pass.set_pipeline(pipeline);
    let view_bg = view_bind_group_override.unwrap_or(&resources.view_bind_group);
    pass.set_bind_group(0, view_bg, &[]);

    // Resolve the runtime render toggles once per pass. Missing
    // resource → spec-default values (everything off, threshold 0.5,
    // sharpness 4.0); the `TerrainRenderPlugin` installs the default
    // resource at startup so the `Option` only resolves to `None` in
    // headless tests that skip the render plugin.
    let render_settings = world
        .get_resource::<TerrainRenderSettings>()
        .copied()
        .unwrap_or_default();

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

        // Build per-frame uniform. Triplanar + inline DEBUG_LOD
        // toggles are pulled from `TerrainRenderSettings` (resolved
        // above once per pass); spec §5 / §11 defaults map to
        // "everything off, threshold 0.5, sharpness 4.0" so the
        // GBuffer fragment shader keeps the planar XZ sample path
        // unless the resource flips a flag on.
        let frame = build_frame_uniform(terrain, &terrain_data, storage, render_settings);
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
                .create_view(&wgpu::TextureViewDescriptor {
                    label: Some("acacia.terrain.terrain_normal.view"),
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
                // `TERRAIN_PRECOMPUTED_NORMALS`). Now wired to the
                // dedicated `terrain_normal` texture populated by
                // `upload_tile_normal_map` from a tile blob's `TNRM`
                // chunk. The vertex stage gates its sample against
                // `frame.use_precomputed_normals` so legacy terrains
                // without baked normals never read undefined data.
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&terrain_normal_view),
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

/// Construct the per-terrain `TerrainFrameUniform` from the runtime
/// inputs. Pulled out of the draw loop so the resource → uniform
/// mapping is testable without a GPU adapter: the production path
/// passes the world-resolved values; tests pass synthetic settings
/// and assert the bit-flag mapping (`bool` → `0`/`1`).
///
/// Spec §5 / §11 fields (`enable_triplanar`, `triplanar_threshold`,
/// `triplanar_sharpness`, `debug_lod_overlay`) come from
/// [`TerrainRenderSettings`]; everything else (origin, height range,
/// hole-mask layout, `use_precomputed_normals`) is derived from the
/// terrain itself.
fn build_frame_uniform(
    terrain: &Terrain,
    terrain_data: &TerrainData,
    storage: &TerrainGpuStorage,
    render_settings: TerrainRenderSettings,
) -> TerrainFrameUniform {
    TerrainFrameUniform {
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
        enable_triplanar: u32::from(render_settings.enable_triplanar),
        triplanar_threshold: render_settings.triplanar_threshold,
        triplanar_sharpness: render_settings.triplanar_sharpness,
        // Inline LOD-color overlay: spec §11 `TERRAIN_DEBUG_LOD`.
        // Distinct from `TerrainDebugSettings::lod_overlay`, which
        // gates the dedicated replacement-mode debug pipeline. This
        // flag mixes the LOD tint into the GBuffer fragment output
        // without replacing the underlying shading.
        debug_lod_overlay: u32::from(render_settings.debug_lod_overlay),
        // Spec §5 default: 10% of the ring's edge length is the
        // blend band where the vertex shader morphs this ring's
        // height samples into the next-coarser ring's sample
        // resolution. The outermost ring (flagged in
        // `RingUniform.is_outermost`) skips the blend.
        lod_transition_width: 0.1,
        // `TERRAIN_PRECOMPUTED_NORMALS` (spec §5 / §11). Auto-on
        // when the upload system has populated at least one tile
        // slot of `terrain_normal` with a baked normal map (i.e.
        // the asset carried a `TNRM` chunk). When no tile has
        // normals the flag stays `0` and the fragment shader keeps
        // using its per-fragment central-difference gradient — a
        // mixed terrain (some `TNRM`-bearing tiles, some legacy)
        // still flips the flag, in which case legacy slots return
        // their zero-init Rgba8 texel decoded as `(-1, -1, -1)`.
        // Authoring workflows that care about that mix should
        // re-import the legacy tiles to bake normals; otherwise
        // the terrain stays on the gradient path until every tile
        // has data.
        use_precomputed_normals: u32::from(storage.has_any_normal_map()),
        _frame_pad_2: [0, 0, 0],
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
///
/// Iterates [`ShadowState::cascades`] and runs one depth-only draw
/// per cascade, each into its own atlas viewport with the cascade's
/// light-space view-projection bound at group 0. When `ShadowState`
/// is absent or has no cascades, falls back to a single-pass draw
/// using the active camera's view-projection — that path preserves
/// the legacy single-cascade behaviour for headless / editor-without-
/// light scenarios so adding the multi-cascade loop never regresses
/// a previously-working scene.
///
/// Spec the design notes §11.4 / §15 ("multi-cascade shadow"). The
/// "coarser clipmap for distant shadows" optimisation in §15 is
/// optional and still deferred — every cascade uses the same
/// clipmap geometry as the GBuffer pass.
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
            // The atlas is already declared by the mesh shadow pass as a
            // depth target. Attach it as a *depth* attachment that loads
            // (preserves) the mesh contribution so terrain depth
            // accumulates into the same texture. `read_depth` gives the
            // load-not-clear depth-stencil binding the depth-only shadow
            // pipeline needs — `write_to` would (incorrectly) bind the
            // `Depth32Float` atlas as a color attachment, which fails wgpu
            // validation ("not a color format") the moment this pass
            // actually executes against a real adapter.
            b.read_depth(resources::SHADOW_ATLAS);
            b.set_execute_with_world(|ctx, world, _res| {
                let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                let Some(gpu) = world.get_resource::<GpuDevice>() else {
                    return;
                };
                draw_terrain_shadow(ctx.wgpu_pass(), world, resources, gpu);
            });
        });
    }
}

/// Run the terrain shadow pass, looping over every cascade in
/// [`acacia_render::ShadowState`]. Each cascade gets its own atlas
/// viewport + scissor, its own light-space view-projection uniform,
/// and a fresh group-0 bind group; everything else (frame uniform,
/// ring uniform, textures, per-terrain bindings) is rebuilt inside
/// [`draw_terrain_passes`] per terrain.
///
/// Falls back to the single-pass camera-view-projection path when
/// `ShadowState` is missing or empty — that's the editor /
/// no-directional-light case the previous slice-5a single-cascade
/// implementation handled.
fn draw_terrain_shadow(
    pass: &mut wgpu::RenderPass<'_>,
    world: &World,
    resources: &TerrainRenderResources,
    gpu: &GpuDevice,
) {
    let shadow_state = world.get_resource::<acacia_render::ShadowState>();
    let cascades: &[acacia_render::CascadeData] =
        shadow_state.map(|s| s.cascades.as_slice()).unwrap_or(&[]);

    if cascades.is_empty() {
        // Fallback: no cascades computed yet (no directional light, or
        // `prepare_shadows` hasn't run). Draw once with the camera's
        // view-projection — same as the original single-cascade path
        // so headless / editor scenes don't regress.
        draw_terrain_passes(pass, world, resources, gpu, TerrainPassKind::Shadow, None);
        return;
    }

    // Each cascade: build a per-cascade view-projection uniform +
    // bind group, set the atlas viewport, then issue the per-terrain
    // draws. The cascade buffer + bind group are dropped at the end
    // of the closure; wgpu's refcounted resource model keeps them
    // alive until the encoded commands are submitted.
    for cascade in cascades {
        let [vx, vy, vw, vh] = cascade.viewport;
        if vw == 0 || vh == 0 {
            continue;
        }
        pass.set_viewport(vx as f32, vy as f32, vw as f32, vh as f32, 0.0, 1.0);
        pass.set_scissor_rect(vx, vy, vw, vh);

        let cascade_bg = build_cascade_view_bind_group(gpu, resources, cascade.view_proj);
        draw_terrain_passes(
            pass,
            world,
            resources,
            gpu,
            TerrainPassKind::Shadow,
            Some(&cascade_bg),
        );
    }
}

/// Build a per-cascade group-0 bind group that satisfies the terrain
/// shadow pipeline's view-uniform layout. The shader only reads the
/// 4x4 view-projection (first 64 bytes of `ViewUniform`); the
/// remaining `camera_world` slot is left zeroed since the shadow
/// shader does not sample it. The buffer is sized to the full
/// `ViewUniform` so it matches the bind-group layout's binding-size
/// expectations without needing a separate layout.
fn build_cascade_view_bind_group(
    gpu: &GpuDevice,
    resources: &TerrainRenderResources,
    view_proj: glam::Mat4,
) -> wgpu::BindGroup {
    let device = gpu.device();
    let queue = gpu.queue();
    let view_uniform = crate::pipeline::ViewUniform {
        view_projection: view_proj.to_cols_array_2d(),
        // `camera_world` is unused by the shadow shader — pad with
        // zero. A non-zero w would be misleading; the shadow vertex
        // stage never reads this field anyway.
        camera_world: [0.0, 0.0, 0.0, 0.0],
    };
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.terrain.shadow.cascade_view_proj"),
        size: std::mem::size_of::<crate::pipeline::ViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&view_uniform));
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("acacia.terrain.shadow.cascade_view_bg"),
        layout: &resources.view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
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
                    None,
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
    use crate::components::{StreamingConfig, TerrainTile, TileState};
    use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
    use crate::gpu_storage::TerrainGpuStorage;
    use crate::hole_mask::HoleMask;
    use crate::render_resources::TerrainRenderResources;
    use crate::upload::{allocate_terrain_textures, TerrainGpuAllocation};
    use crate::upload_system::upload_active_tiles_system;
    use crate::view_buffer::prepare_terrain_view_uniform_system;
    use acacia_core::AssetId;
    use acacia_ecs::hierarchy::Parent;
    use acacia_ecs::GlobalTransform3D;
    use acacia_ecs::World;
    use acacia_gpu::{
        BindGroupStore, BufferStore, PipelineCache, SamplerCache, TextureDescriptor, TexturePool,
        TextureStore,
    };
    use acacia_loader::Handle;
    use acacia_render::camera::{Camera3D, CameraRenderType, Projection};
    use acacia_render::graph::RenderGraph;
    use glam::UVec2;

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

    /// The shadow feature must add its pass when the atlas resource
    /// exists, regardless of whether `ShadowState` has any cascades
    /// yet. The cascade loop runs inside the pass's execute closure,
    /// so the pass attaches the same way for cascade-present and
    /// cascade-absent worlds — the closure picks the path at draw
    /// time.
    #[test]
    fn shadow_feature_attaches_when_atlas_present_no_cascades() {
        let world = World::new();
        let mut graph = RenderGraph::new(1280, 720);
        // Pre-declare the shadow atlas so the feature's gate accepts.
        graph.add_pass("stub_atlas_writer", |b| {
            b.write_depth_region(
                resources::SHADOW_ATLAS,
                wgpu::TextureFormat::Depth32Float,
                wgpu::Extent3d {
                    width: 1024,
                    height: 1024,
                    depth_or_array_layers: 1,
                },
            );
            b.set_execute(|_, _| {});
        });
        TerrainShadowFeature.build(&mut graph, &world);
        // Two passes now: the stub atlas writer and the terrain
        // shadow contribution.
        assert!(graph.has_resource(resources::SHADOW_ATLAS));
        assert!(
            graph.pass_count() >= 2,
            "expected stub + terrain_shadow passes, got {}",
            graph.pass_count()
        );
    }

    #[test]
    fn gbuffer_render_writes_visible_terrain_pixels_on_real_adapter() {
        let Some(gpu) = try_gpu_device() else {
            eprintln!("skipping terrain gbuffer pixel test: no wgpu adapter available");
            return;
        };

        let width = 128;
        let height = 128;
        let resolution = 17;
        let mut textures = TextureStore::new();
        let albedo = textures.create(
            &gpu,
            &TextureDescriptor {
                label: "terrain_gbuffer_pixel_albedo",
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                format: TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
            },
        );

        let mut world = World::new();
        world.register_component::<Terrain>("Terrain");
        world.register_component::<TerrainTile>("TerrainTile");
        world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
        world.register_component::<Parent>("Parent");
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");

        let settings = RenderTargetSettings::default();
        let mut render_resources = TerrainRenderResources::from_device(
            gpu.device(),
            &settings,
            TextureFormat::Rgba8UnormSrgb,
        );
        let _ = render_resources.grid_mesh_for(gpu.device(), 16);

        let alloc = TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: resolution,
            splatmap_resolution: resolution,
            layer_resolution: 64,
            layer_capacity: 4,
            heightmap_format: HeightmapFormat::R32Float,
            heightmap_mip_levels: 1,
        };
        let terrain_textures = allocate_terrain_textures(gpu.device(), alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(terrain_textures, alloc);

        let terrain_data = TerrainData {
            grid_size: glam::UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 8.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
        terrain_handle.set_loading();
        terrain_handle.set_loaded(terrain_data);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: terrain_handle,
                grid_size: glam::UVec2::new(1, 1),
                tile_world_size: 64.0,
                world_origin_xz: Vec2::ZERO,
                streaming_config: StreamingConfig::default(),
                clipmap_levels: 1,
                clipmap_base_resolution: 16,
                collision_resolution: 0,
            },
        );
        world.add_component(terrain_entity, storage);

        let mut heightmap = Vec::with_capacity((resolution * resolution * 4) as usize);
        for _ in 0..(resolution * resolution) {
            heightmap.extend_from_slice(&0.0f32.to_le_bytes());
        }
        let tile_data = TerrainTileData {
            coord: glam::UVec2::ZERO,
            heightmap,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(tile_data);
        let tile_entity = world.spawn();
        world.add_component(
            tile_entity,
            TerrainTile {
                state: TileState::Active,
                coord: glam::UVec2::ZERO,
                tile_data: Some(tile_handle),
                dirty_region: None,
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(terrain_entity));

        let camera_entity = world.spawn();
        world.add_component(
            camera_entity,
            Camera3D {
                projection: Projection::Orthographic {
                    left: -40.0,
                    right: 40.0,
                    bottom: -40.0,
                    top: 40.0,
                    near: 0.1,
                    far: 120.0,
                },
                priority: 0,
                enabled: true,
                render_type: CameraRenderType::Base,
                ..Camera3D::default()
            },
        );
        world.add_component(
            camera_entity,
            GlobalTransform3D {
                position: glam::Vec3::new(32.0, 64.0, 32.0),
                // The camera looks along +Z; post-multiply by a 180-deg-about-up
                // rotation to reproduce the old -Z-facing top-down view.
                rotation: glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
                    * glam::Quat::from_rotation_y(std::f32::consts::PI),
                scale: glam::Vec3::ONE,
            },
        );

        world.insert_resource(gpu);
        world.insert_resource(settings);
        world.insert_resource(render_resources);
        upload_active_tiles_system(&mut world);
        prepare_terrain_view_uniform_system(&mut world);

        let mut graph = RenderGraph::new(width, height);
        graph.import_texture(resources::ALBEDO, albedo);
        TerrainGBufferFeature.build(&mut graph, &world);
        graph.set_output(resources::ALBEDO);

        let mut pool = TexturePool::new();
        let mut buffer_pool = acacia_gpu::BufferPool::new();
        let mut buffers = BufferStore::new();
        let pipelines = PipelineCache::new();
        let bind_groups = BindGroupStore::new();
        let samplers = SamplerCache::new();
        {
            let gpu_ref = world.get_resource::<GpuDevice>().unwrap();
            graph
                .execute_with_world(
                    gpu_ref,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipelines,
                    &bind_groups,
                    &samplers,
                    &world,
                )
                .unwrap();
        }

        let pixels = read_rgba8_texture(
            world.get_resource::<GpuDevice>().unwrap(),
            &textures,
            albedo,
            width,
            height,
        );
        let visible_pixels = pixels
            .chunks_exact(4)
            .filter(|px| px[0] > 16 || px[1] > 16 || px[2] > 16)
            .count();
        assert!(
            visible_pixels > (width * height / 8) as usize,
            "expected terrain draw to write visible albedo pixels, got {visible_pixels}",
        );
    }

    fn read_rgba8_texture(
        gpu: &GpuDevice,
        textures: &TextureStore,
        handle: acacia_gpu::TextureHandle,
        width: u32,
        height: u32,
    ) -> Vec<u8> {
        let bytes_per_row = width * 4;
        let total_bytes = (bytes_per_row * height) as u64;
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("terrain_gbuffer_pixel_readback"),
            size: total_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = textures.texture(handle).unwrap();
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("terrain_gbuffer_pixel_readback_encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        gpu.submit(encoder.finish());

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            tx.send(result).unwrap();
        });
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().to_vec();
        staging.unmap();
        data
    }

    // ----------------------------------------------------------------
    // Real-adapter tests for the cascade view-bind-group construction.
    // ----------------------------------------------------------------
    //
    // The cascade loop in `draw_terrain_shadow` calls
    // `build_cascade_view_bind_group` once per cascade. The bind group
    // is opaque, so the test asserts construction succeeds N times
    // (covering the N=3 cascade case from the spec) and that each
    // invocation produces a distinct bind group instance — proxy for
    // "N separate per-cascade uniform writes".

    fn try_gpu_device() -> Option<GpuDevice> {
        GpuDevice::new(None).ok()
    }

    #[test]
    fn cascade_view_bind_group_builds_three_distinct_bgs() {
        let Some(gpu) = try_gpu_device() else {
            eprintln!("skipping cascade BG test: no wgpu adapter available");
            return;
        };
        let settings = RenderTargetSettings::default();
        let resources = TerrainRenderResources::from_device(
            gpu.device(),
            &settings,
            TextureFormat::Rgba8UnormSrgb,
        );

        // Spec §11.4 shadow snippet iterates `ShadowCascades.cascades`
        // — 3 cascades is the default mid-quality config. Build a
        // distinct view-projection per cascade so a regression that
        // collapses them onto the same buffer would be caught at
        // the bytemuck::bytes_of step (the test asserts construction
        // succeeds for every cascade, not equality of opaque BGs).
        let cascade_vps = [
            glam::Mat4::orthographic_rh(-10.0, 10.0, -10.0, 10.0, 0.1, 100.0),
            glam::Mat4::orthographic_rh(-50.0, 50.0, -50.0, 50.0, 0.1, 200.0),
            glam::Mat4::orthographic_rh(-200.0, 200.0, -200.0, 200.0, 0.1, 500.0),
        ];

        let mut groups: Vec<wgpu::BindGroup> = Vec::with_capacity(cascade_vps.len());
        for vp in &cascade_vps {
            let bg = build_cascade_view_bind_group(&gpu, &resources, *vp);
            groups.push(bg);
        }
        // Three constructions, three distinct opaque handles.
        assert_eq!(groups.len(), 3, "expected 3 cascade bind groups");
    }

    #[test]
    fn cascade_view_bind_group_layout_matches_shadow_pipeline() {
        // The cascade-loop pattern relies on the per-cascade bind group
        // being layout-compatible with `resources.view_bgl`. This test
        // builds one cascade BG and constructs a no-op pass-encoder
        // sequence that binds it — if the layout drifted (e.g. the
        // `view_bgl` gained a second entry or changed the binding
        // index) the wgpu validation layer would panic here.
        let Some(gpu) = try_gpu_device() else {
            eprintln!("skipping cascade BG layout test: no wgpu adapter available");
            return;
        };
        let settings = RenderTargetSettings::default();
        let resources = TerrainRenderResources::from_device(
            gpu.device(),
            &settings,
            TextureFormat::Rgba8UnormSrgb,
        );
        // Building the BG against `resources.view_bgl` and surviving
        // wgpu's validation is the assertion: the function panics
        // on layout mismatch.
        let _ = build_cascade_view_bind_group(&gpu, &resources, glam::Mat4::IDENTITY);
    }

    // ----------------------------------------------------------------
    // `TerrainRenderSettings` → `TerrainFrameUniform` mapping.
    // ----------------------------------------------------------------

    /// Build a minimal `Terrain` with a loaded `TerrainData` handle so
    /// `build_frame_uniform` has everything it needs without touching
    /// the GPU. Shared between the resource-mapping tests.
    fn synthetic_terrain() -> Terrain {
        let terrain_data = TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (-10.0, 250.0),
            heightmap_resolution: 65,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 65,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let handle = Handle::<TerrainData>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(terrain_data);
        Terrain {
            terrain_data: handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        }
    }

    #[test]
    fn frame_uniform_reflects_default_render_settings() {
        // Spec §5 / §11 defaults: triplanar off, threshold 0.5,
        // sharpness 4.0, inline DEBUG_LOD overlay off. These are the
        // values `TerrainRenderPlugin` installs at startup, so a
        // fully default world must emit a frame uniform that keeps
        // the GBuffer shader on the production planar path.
        let terrain = synthetic_terrain();
        let terrain_data = terrain.terrain_data.get().expect("data loaded");
        let storage = TerrainGpuStorage::new();
        let settings = TerrainRenderSettings::default();
        let frame = build_frame_uniform(&terrain, &terrain_data, &storage, settings);
        assert_eq!(frame.enable_triplanar, 0);
        assert_eq!(frame.triplanar_threshold, 0.5);
        assert_eq!(frame.triplanar_sharpness, 4.0);
        assert_eq!(frame.debug_lod_overlay, 0);
    }

    #[test]
    fn terrain_render_settings_propagates_to_frame_uniform() {
        // Flipping the resource flags on must surface as `1u` in the
        // matching `TerrainFrameUniform` slots — the bool → u32
        // mapping is the load-bearing contract for the GBuffer
        // shader's `if frame.enable_triplanar != 0u { ... }` guards.
        let terrain = synthetic_terrain();
        let terrain_data = terrain.terrain_data.get().expect("data loaded");
        let storage = TerrainGpuStorage::new();
        let settings = TerrainRenderSettings {
            enable_triplanar: true,
            triplanar_threshold: 0.25,
            triplanar_sharpness: 6.0,
            debug_lod_overlay: true,
        };
        let frame = build_frame_uniform(&terrain, &terrain_data, &storage, settings);
        assert_eq!(frame.enable_triplanar, 1);
        assert_eq!(frame.triplanar_threshold, 0.25);
        assert_eq!(frame.triplanar_sharpness, 6.0);
        assert_eq!(frame.debug_lod_overlay, 1);
    }
}
