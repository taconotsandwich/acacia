//! GPU shadow-map generation for 2D point-light occluders.
//!
//! Declares a `shadow2d` compute pass that consumes the [`ShadowPreparedFrame`]
//! produced by `prepare_shadow_frame` and writes a 1D-per-light shadow map to
//! a `R32Float` storage texture (`SHADOW_ANGLE_SAMPLES` × `SHADOW_LIGHT_SLOTS`).
//!
//! The compute shader at `shaders/light2d/shadow2d.wgsl` reads three storage
//! buffers (edges, per-light edge ranges, per-light positions+radii) and
//! writes one nearest-occluder distance per (angle, light) cell.
//!
//! The texture is declared as a graph resource (`shadow_map_2d`) via
//! `write_color_fixed`. The graph's allocator assigns `STORAGE_BINDING |
//! TEXTURE_BINDING` usage automatically when a compute pass writes it (see
//! `crates/acacia-render/src/allocator.rs:249-285`).

use acacia_ecs::{Resource, World};
use acacia_gpu::{BufferDescriptor, BufferHandle, BufferStore, GpuDevice};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;

use crate::frame_prep::SHADOW_LIGHT_SOFT_CAP;
use crate::shadow::{ShadowLightRange, ShadowLightSlot, ShadowPreparedFrame};

/// Angular resolution of the 1D shadow map per light. One row of the shadow
/// texture is 256 R32Float samples covering `[0, 2π)`.
pub const SHADOW_ANGLE_SAMPLES: u32 = 256;

/// Number of shadow-map rows (one per shadow-casting light). Mirrors
/// [`SHADOW_LIGHT_SOFT_CAP`].
pub const SHADOW_LIGHT_SLOTS: u32 = SHADOW_LIGHT_SOFT_CAP as u32;

/// Hard upper bound on total caster edges uploaded to the GPU per frame across
/// all shadow-casting lights. Sized for a workload of ~16 lights with ~64
/// edges per light's relevant region — generous for a 2D scene.
pub const MAX_SHADOW_EDGES_2D: usize = 1024;

/// Render-graph resource name for the shadow texture written by `shadow2d`
/// and read by `light2d`.
pub const SHADOW_MAP_2D_NAME: &str = "shadow_map_2d";

/// Storage buffers and pipeline handles for the `shadow2d` compute pass.
///
/// The actual texture is owned by the render graph and allocated through
/// `ResourceAllocations`; this resource only holds the upload buffers and
/// the cached pipeline.
pub struct ShadowMap2D {
    /// Storage buffer for the flat edge list. Sized for
    /// [`MAX_SHADOW_EDGES_2D`] entries.
    pub edges_buffer: BufferHandle,
    /// Storage buffer for per-light `(start, count, _, _)` ranges. Sized for
    /// [`SHADOW_LIGHT_SLOTS`] entries (16).
    pub light_ranges_buffer: BufferHandle,
    /// Storage buffer for per-light position+radius rows. Sized for
    /// [`SHADOW_LIGHT_SLOTS`] entries (16).
    pub light_positions_buffer: BufferHandle,
}

impl Resource for ShadowMap2D {}

impl ShadowMap2D {
    /// Allocate the three storage upload buffers. Idempotent because each
    /// caller passes a fresh `BufferStore` slot.
    pub fn new(gpu: &GpuDevice, buffers: &mut BufferStore) -> Self {
        // 16 bytes per edge.
        let edges_size = (MAX_SHADOW_EDGES_2D as u64) * 16;
        // 16 bytes per range entry (vec4<u32>).
        let ranges_size = (SHADOW_LIGHT_SLOTS as u64) * 16;
        // 16 bytes per light position+radius (vec4<f32>).
        let positions_size = (SHADOW_LIGHT_SLOTS as u64) * 16;

        let edges_buffer = buffers.create(
            gpu,
            &BufferDescriptor {
                label: "shadow2d_edges",
                size: edges_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            },
        );
        let light_ranges_buffer = buffers.create(
            gpu,
            &BufferDescriptor {
                label: "shadow2d_light_ranges",
                size: ranges_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            },
        );
        let light_positions_buffer = buffers.create(
            gpu,
            &BufferDescriptor {
                label: "shadow2d_light_positions",
                size: positions_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            },
        );

        Self {
            edges_buffer,
            light_ranges_buffer,
            light_positions_buffer,
        }
    }
}

/// The shadow-map generation feature. Adds a compute pass that writes
/// [`SHADOW_MAP_2D_NAME`] from [`ShadowPreparedFrame`] data.
#[derive(Default)]
pub struct Shadow2DRenderFeature;

impl RenderFeature for Shadow2DRenderFeature {
    fn id(&self) -> &'static str {
        "acacia::light2d::shadow"
    }

    fn name(&self) -> &str {
        "2D Shadow Map"
    }

    fn description(&self) -> &str {
        "Generates a 1D-per-light shadow map from ShadowCaster2D occluder edges"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(SHADOW_MAP_2D_NAME.into())]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        graph.add_compute_pass("shadow2d", |b| {
            b.write_color_fixed(
                SHADOW_MAP_2D_NAME,
                wgpu::TextureFormat::R32Float,
                SHADOW_ANGLE_SAMPLES,
                SHADOW_LIGHT_SLOTS,
            );

            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(prepared) = world.get_resource::<ShadowPreparedFrame>() else {
                    tracing::trace!("shadow2d: ShadowPreparedFrame missing; skipping pass");
                    return;
                };

                let Some(shadow_map) = world.get_resource::<ShadowMap2D>() else {
                    tracing::trace!("shadow2d: ShadowMap2D resource missing; skipping pass");
                    return;
                };

                // Always upload per-light range + position buffers, even when
                // counts are zero, so a previous frame's data doesn't leak.
                let mut ranges_padded: [ShadowLightRange; SHADOW_LIGHT_SOFT_CAP] =
                    [ShadowLightRange::default(); SHADOW_LIGHT_SOFT_CAP];
                let mut positions_padded: [ShadowLightSlot; SHADOW_LIGHT_SOFT_CAP] =
                    [ShadowLightSlot::default(); SHADOW_LIGHT_SOFT_CAP];
                for (i, r) in prepared.light_ranges.iter().enumerate() {
                    if i >= SHADOW_LIGHT_SOFT_CAP {
                        break;
                    }
                    ranges_padded[i] = *r;
                }
                for (i, p) in prepared.light_slots.iter().enumerate() {
                    if i >= SHADOW_LIGHT_SOFT_CAP {
                        break;
                    }
                    positions_padded[i] = *p;
                }

                let _ = res.buffers.write(
                    res.gpu,
                    shadow_map.light_ranges_buffer,
                    0,
                    bytemuck::cast_slice(&ranges_padded),
                );
                let _ = res.buffers.write(
                    res.gpu,
                    shadow_map.light_positions_buffer,
                    0,
                    bytemuck::cast_slice(&positions_padded),
                );

                let edge_count = prepared.edges.len().min(MAX_SHADOW_EDGES_2D);
                if edge_count > 0 {
                    let _ = res.buffers.write(
                        res.gpu,
                        shadow_map.edges_buffer,
                        0,
                        bytemuck::cast_slice(&prepared.edges[..edge_count]),
                    );
                }

                // No edges to ray-test against — leave the shadow texture
                // unchanged. The fragment shader treats a `0.0` value as
                // "no shadow" (any distance > 0 is unobstructed), which
                // happens naturally when the texture's pool slot was zeroed
                // or last contained zero rows. Either way the no-shadow
                // result is correct for the no-occluder case.
                if prepared.light_entities.is_empty() {
                    return;
                }

                let Some(&shadow_id) = res.resource_names.get(SHADOW_MAP_2D_NAME) else {
                    tracing::warn!("shadow2d: {SHADOW_MAP_2D_NAME} resource missing from graph");
                    return;
                };
                let Some(shadow_handle) = res.allocations.texture_handle(shadow_id) else {
                    tracing::warn!("shadow2d: {SHADOW_MAP_2D_NAME} texture handle missing");
                    return;
                };
                let Ok(shadow_view) = res.textures.view(shadow_handle) else {
                    tracing::warn!("shadow2d: {SHADOW_MAP_2D_NAME} texture view failed");
                    return;
                };

                let Ok(edges_buf) = res.buffers.get(shadow_map.edges_buffer) else {
                    tracing::warn!("shadow2d: edges storage buffer missing");
                    return;
                };
                let Ok(ranges_buf) = res.buffers.get(shadow_map.light_ranges_buffer) else {
                    tracing::warn!("shadow2d: light ranges storage buffer missing");
                    return;
                };
                let Ok(positions_buf) = res.buffers.get(shadow_map.light_positions_buffer) else {
                    tracing::warn!("shadow2d: light positions storage buffer missing");
                    return;
                };

                let device = res.gpu.device();

                let bind_group_layout =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("shadow2d_bgl"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 3,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::StorageTexture {
                                    access: wgpu::StorageTextureAccess::WriteOnly,
                                    format: wgpu::TextureFormat::R32Float,
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                },
                                count: None,
                            },
                        ],
                    });

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("shadow2d_bg"),
                    layout: &bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: positions_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: edges_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: ranges_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(shadow_view),
                        },
                    ],
                });

                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("shadow2d_layout"),
                        bind_group_layouts: &[Some(&bind_group_layout)],
                        immediate_size: 0,
                    });

                let shader_source =
                    include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/shadow2d.wgsl"));
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("shadow2d_shader"),
                    source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                });

                let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("shadow2d_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

                // Workgroup (32, 1, 1): 8 dispatches per light × 16 lights.
                let wg_x = SHADOW_ANGLE_SAMPLES.div_ceil(32);
                let wg_y = SHADOW_LIGHT_SLOTS;

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::feature::RenderFeature;

    #[test]
    fn feature_id_is_stable() {
        let f = Shadow2DRenderFeature;
        assert_eq!(f.id(), "acacia::light2d::shadow");
    }

    #[test]
    fn feature_produces_shadow_map_2d() {
        let f = Shadow2DRenderFeature;
        let produces = f.produces();
        assert_eq!(
            produces,
            vec![PipelineSlot::Color(SHADOW_MAP_2D_NAME.into())]
        );
    }

    #[test]
    fn build_adds_shadow2d_compute_pass() {
        use acacia_ecs::world::World;
        use acacia_render::graph::RenderGraph;

        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        Shadow2DRenderFeature.build(&mut graph, &world);

        assert!(graph.has_resource(SHADOW_MAP_2D_NAME));
        assert_eq!(graph.pass_count(), 1);
    }

    #[test]
    fn shadow_angle_samples_is_256() {
        assert_eq!(SHADOW_ANGLE_SAMPLES, 256);
    }

    #[test]
    fn shadow_light_slots_matches_soft_cap() {
        assert_eq!(SHADOW_LIGHT_SLOTS as usize, SHADOW_LIGHT_SOFT_CAP);
    }
}
