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

use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer};
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_rhi::BufferUsages;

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

/// The storage buffers the `shadow2d` compute pass streams each frame's
/// shadow data through.
///
/// The actual texture is owned by the render graph and allocated through
/// `ResourceAllocations`; this resource only holds the upload streams.
pub struct ShadowMap2D {
    /// The flat edge list, at most [`MAX_SHADOW_EDGES_2D`] entries of 16
    /// bytes.
    edges: StreamedBuffer,
    /// Per-light `(start, count, _, _)` ranges, [`SHADOW_LIGHT_SLOTS`]
    /// entries (16) of 16 bytes.
    light_ranges: StreamedBuffer,
    /// Per-light position+radius rows, [`SHADOW_LIGHT_SLOTS`] entries (16)
    /// of 16 bytes.
    light_positions: StreamedBuffer,
}

impl Resource for ShadowMap2D {}

impl Default for ShadowMap2D {
    fn default() -> Self {
        Self::new()
    }
}

impl ShadowMap2D {
    /// The three storage streams, with no copies until a frame streams them.
    pub fn new() -> Self {
        Self {
            edges: StreamedBuffer::new("shadow2d_edges", BufferUsages::STORAGE),
            light_ranges: StreamedBuffer::new("shadow2d_light_ranges", BufferUsages::STORAGE),
            light_positions: StreamedBuffer::new("shadow2d_light_positions", BufferUsages::STORAGE),
        }
    }
}

/// The shadow-map generation feature. Adds a compute pass that writes
/// [`SHADOW_MAP_2D_NAME`] from [`ShadowPreparedFrame`] data.
#[derive(Default)]
pub struct AcaciaShadowRenderFeature2D;

impl AcaciaRenderFeature for AcaciaShadowRenderFeature2D {
    fn id(&self) -> &'static str {
        "acacia::light2d::shadow"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterPostProcessing)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "2D Shadow Map"
    }

    fn description(&self) -> &str {
        "Generates a 1D-per-light shadow map from ShadowCaster occluder edges"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let shader_package = crate::shader_package::fixed(world, "shadow2d");
            graph.add_compute_pass("shadow2d", move |b| {
                let shadow_id = b.write_color_fixed(
                    SHADOW_MAP_2D_NAME,
                    acacia_rhi::TextureFormat::R32Float,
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

                    // No light casts a shadow, or there are no edges to ray-test
                    // against: leave the shadow texture unchanged. The light pass
                    // reads it only for lights given a shadow slot, and no light
                    // has one this frame.
                    let edge_count = prepared.edges.len().min(MAX_SHADOW_EDGES_2D);
                    if prepared.light_entities.is_empty() || edge_count == 0 {
                        return;
                    }

                    // Unused slots stream as zero ranges and positions, so a
                    // previous frame's data doesn't leak.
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

                    let Ok(ranges_buf) = shadow_map.light_ranges.write(
                        res.gpu,
                        bytemuck::cast_slice(&ranges_padded),
                        |buffer, bytes| ctx.write_buffer(buffer, 0, bytes),
                    ) else {
                        tracing::warn!("shadow2d: light ranges storage buffer creation failed");
                        return;
                    };
                    let Ok(positions_buf) = shadow_map.light_positions.write(
                        res.gpu,
                        bytemuck::cast_slice(&positions_padded),
                        |buffer, bytes| ctx.write_buffer(buffer, 0, bytes),
                    ) else {
                        tracing::warn!("shadow2d: light positions storage buffer creation failed");
                        return;
                    };
                    let Ok(edges_buf) = shadow_map.edges.write(
                        res.gpu,
                        bytemuck::cast_slice(&prepared.edges[..edge_count]),
                        |buffer, bytes| ctx.write_buffer(buffer, 0, bytes),
                    ) else {
                        tracing::warn!("shadow2d: edges storage buffer creation failed");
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

                    let Some(shader_package) = shader_package.as_ref() else {
                        tracing::warn!("shadow2d: baked shader package is not linked");
                        return;
                    };

                    let dispatch = match build_dispatch_resources(
                        res.gpu,
                        shader_package,
                        &positions_buf,
                        &edges_buf,
                        &ranges_buf,
                        shadow_view,
                    ) {
                        Ok(dispatch) => dispatch,
                        Err(GpuError::PipelineNotReady) => return,
                        Err(error) => {
                            tracing::warn!(%error, "shadow2d: failed to build dispatch resources");
                            return;
                        }
                    };

                    // Workgroup (32, 1, 1): 8 dispatches per light × 16 lights.
                    let wg_x = SHADOW_ANGLE_SAMPLES.div_ceil(32);
                    let wg_y = SHADOW_LIGHT_SLOTS;

                    let pass = ctx.pass();
                    pass.set_pipeline(&dispatch.pipeline);
                    pass.set_bind_group(0, &dispatch.bind_group, &[]);
                    pass.dispatch_workgroups(wg_x, wg_y, 1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaShadowRenderFeature2D {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(SHADOW_MAP_2D_NAME.into())]
    }
}

struct ShadowDispatchResources {
    bind_group: acacia_gpu::api::BindGroup,
    pipeline: acacia_gpu::api::ComputePipeline,
}

fn build_dispatch_resources(
    gpu: &GpuDevice,
    shader_package: &acacia_gpu::ShaderArtifactPackage,
    positions: &acacia_gpu::api::Buffer,
    edges: &acacia_gpu::api::Buffer,
    ranges: &acacia_gpu::api::Buffer,
    output: &acacia_gpu::api::TextureView,
) -> Result<ShadowDispatchResources, GpuError> {
    let layout = gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            storage_buffer_layout_entry(0),
            storage_buffer_layout_entry(1),
            storage_buffer_layout_entry(2),
            acacia_rhi::BindGroupLayoutEntry {
                binding: 3,
                visibility: acacia_rhi::ShaderStages::COMPUTE,
                ty: acacia_rhi::BindingType::StorageTexture {
                    access: acacia_rhi::StorageTextureAccess::WriteOnly,
                    format: acacia_rhi::TextureFormat::R32Float,
                    view_dimension: acacia_rhi::TextureViewDimension::D2,
                },
                count: None,
            },
        ])
        .with_label("shadow2d_bgl"),
    )?;
    let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("shadow2d_bg"),
        layout: &layout,
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: positions.as_entire_binding(),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: edges.as_entire_binding(),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 2,
                resource: ranges.as_entire_binding(),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 3,
                resource: acacia_gpu::api::BindingResource::TextureView(output),
            },
        ],
    })?;
    let pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("shadow2d_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    })?;
    let shader = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some("shadow2d_shader"),
        package: shader_package,
    })?;
    let pipeline = gpu.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
        label: Some("shadow2d_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    })?;
    Ok(ShadowDispatchResources { bind_group, pipeline })
}

fn storage_buffer_layout_entry(binding: u32) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::COMPUTE,
        ty: acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

#[cfg(test)]
#[path = "tests/shadow_pass/mod.rs"]
mod tests;
