//! Hierarchical Z-buffer (HiZ) pyramid builder. Reads a linear depth texture
//! and produces a conservative max-depth mip chain stored in a flat storage
//! buffer for main-view occlusion culling.

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupLayout, BindingResource, ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions,
    PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffers, api::ShaderArtifactPackage};
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath, RenderingPaths};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, TextureSampleType,
    TextureViewDimension,
};
use acacia_rhi::{BufferUsages, ShaderStages};

use crate::uniforms::HiZParamsGpu;

/// Configuration for the HiZ pyramid builder.
#[derive(Debug, Clone)]
pub struct HiZConfig {
    /// Maximum number of mip levels to generate. Clamped to the actual number
    /// of levels supported by the viewport dimensions.
    pub max_mip_levels: u32,
}

impl Default for HiZConfig {
    fn default() -> Self {
        Self { max_mip_levels: 10 }
    }
}

/// Compute the number of mip levels for a given viewport size, clamped by the
/// configured maximum.
pub(crate) fn mip_level_count(width: u32, height: u32, max_levels: u32) -> u32 {
    let max_dim = width.max(height);
    if max_dim == 0 {
        return 0;
    }
    let natural_levels = (max_dim as f32).log2().floor() as u32 + 1;
    natural_levels.min(max_levels)
}

/// Compute the total buffer size (in bytes) for a flattened HiZ pyramid.
/// Each mip level stores `ceil(w / 2^level) * ceil(h / 2^level)` f32 values.
pub(crate) fn pyramid_buffer_size(width: u32, height: u32, levels: u32) -> u64 {
    let mut total: u64 = 0;
    for level in 0..levels {
        let (w, h) = mip_dims(width, height, level);
        total += w as u64 * h as u64 * 4; // 4 bytes per f32
    }
    total
}

/// Dimensions of a single mip level. Mirrors `max(base >> level, 1u)` in
/// `sample_hiz()` (shaders/cull/gpu_cull.wgsl) so the layout the build writes
/// matches the layout the cull pass reads.
fn mip_dims(width: u32, height: u32, level: u32) -> (u32, u32) {
    acacia_render::hiz_mip_dims(width, height, level)
}

/// Offset (in f32 elements) of a mip level within the flattened pyramid:
/// the summed element count of all preceding mips. Matches the `offset`
/// accumulator in `sample_hiz()`.
pub(crate) fn mip_offset_elements(width: u32, height: u32, level: u32) -> u32 {
    let mut offset = 0u32;
    for i in 0..level {
        let (w, h) = mip_dims(width, height, i);
        offset += w * h;
    }
    offset
}

/// Entry point used for occlusion HiZ downsampling (`max` reduction with
/// odd-dimension border folding so standard [0, 1] depth stays conservative).
pub(crate) fn hiz_down_entry_point() -> &'static str {
    "cs_down_max"
}

/// Builds a max-depth hierarchical Z-buffer pyramid from the linear depth
/// texture produced by [`super::AcaciaDepthCopyFeature`].
///
/// The pyramid is stored in a flat storage buffer with mip levels laid out
/// sequentially: mip 0 at full resolution, mip 1 at half resolution, etc.
/// Each texel stores the maximum depth of the parent texels it covers.
pub struct AcaciaHiZBuildFeature {
    config: HiZConfig,
    params: StreamedBuffers,
}

impl AcaciaHiZBuildFeature {
    /// Create a new HiZ builder with default configuration.
    pub fn new() -> Self {
        Self::with_config(HiZConfig::default())
    }

    /// Create a new HiZ builder with the given configuration.
    pub fn with_config(config: HiZConfig) -> Self {
        Self {
            config,
            params: StreamedBuffers::new("hiz_build_params", BufferUsages::UNIFORM),
        }
    }
}

impl Default for AcaciaHiZBuildFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaHiZBuildFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::hiz_build"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        200
    }

    // It builds on the depth copy, which only the deferred path has.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "HiZ Pyramid"
    }

    fn description(&self) -> &str {
        "Builds a max-depth hierarchical Z-buffer pyramid from the linear depth texture"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !graph.has_resource("depth_linear") || graph.has_resource("hiz_pyramid") {
                return;
            }
            let vp_width = graph.viewport_width();
            let vp_height = graph.viewport_height();
            let max_levels = self.config.max_mip_levels;
            let levels = mip_level_count(vp_width, vp_height, max_levels);
            let buf_size = pyramid_buffer_size(vp_width, vp_height, levels);
            let shader_package = crate::shader_package::fixed(world, "hiz_build");
            let params_streams = self.params.clone();

            graph.add_compute_pass("hiz_build", |b| {
                let depth_id = b.read("depth_linear");
                let pyramid_id =
                    b.write_buffer("hiz_pyramid", BufferUsages::STORAGE | BufferUsages::COPY_SRC, buf_size);
                b.set_compute_execute(move |ctx, res| {
                    let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                        tracing::warn!("hiz_build: depth_linear texture handle missing");
                        return;
                    };
                    let Ok(depth_view) = res.textures.view(depth_handle) else {
                        tracing::warn!("hiz_build: depth_linear texture view failed");
                        return;
                    };

                    if levels == 0 {
                        return;
                    }

                    let Some(pyramid_buffer) = res
                        .allocations
                        .buffer_handle(pyramid_id)
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("hiz_build: hiz_pyramid buffer not found");
                        return;
                    };

                    let device = res.gpu;
                    let Some(shader_package) = shader_package.as_ref() else {
                        tracing::warn!("hiz_build: baked shader package missing");
                        return;
                    };
                    let Ok((layout, mip0_pipeline, down_pipeline)) = build_hiz_pipelines(device, shader_package) else {
                        return;
                    };

                    // One bind group per mip keeps each dispatch pinned to its own
                    // params uniform; wgpu retains them for the pass duration.
                    let mut bind_groups = Vec::with_capacity(levels as usize);
                    for level in 0..levels {
                        let (dst_w, dst_h) = mip_dims(vp_width, vp_height, level);
                        let (src_w, src_h) = if level == 0 {
                            (dst_w, dst_h)
                        } else {
                            mip_dims(vp_width, vp_height, level - 1)
                        };
                        let params = HiZParamsGpu {
                            src_offset: if level == 0 {
                                0
                            } else {
                                mip_offset_elements(vp_width, vp_height, level - 1)
                            },
                            dst_offset: mip_offset_elements(vp_width, vp_height, level),
                            src_dims: [src_w, src_h].into(),
                            dst_dims: [dst_w, dst_h].into(),
                        };
                        let streamed = params_streams.get(level as usize);
                        let Ok(params_buffer) = streamed.write(device, &params.encode(), |buffer, bytes| {
                            ctx.write_buffer(buffer, 0, bytes);
                        }) else {
                            return;
                        };
                        let Ok(bind_group) = device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("hiz_build_bg"),
                            layout: &layout,
                            entries: &[
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: params_buffer.as_entire_binding(),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 1,
                                    resource: pyramid_buffer.as_entire_binding(),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 2,
                                    resource: BindingResource::TextureView(depth_view),
                                },
                            ],
                        }) else {
                            return;
                        };
                        bind_groups.push((bind_group, dst_w.div_ceil(8), dst_h.div_ceil(8)));
                    }

                    let pass = ctx.pass();
                    for (level, (bind_group, wg_x, wg_y)) in bind_groups.iter().enumerate() {
                        if level == 0 {
                            pass.set_pipeline(&mip0_pipeline);
                        } else if level == 1 {
                            pass.set_pipeline(&down_pipeline);
                        }
                        pass.set_bind_group(0, bind_group, &[]);
                        pass.dispatch_workgroups(*wg_x, *wg_y, 1);
                    }

                    tracing::trace!("hiz_build: dispatched {} mips ({vp_width}x{vp_height})", levels,);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaHiZBuildFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("depth_linear".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("hiz_pyramid".into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let Some(shader_package) = crate::shader_package::fixed(world, "hiz_build") else {
            return Ok(());
        };
        build_hiz_pipelines(&gpu, &shader_package)?;
        Ok(())
    }
}

/// Create the shared bind group layout and the two compute pipelines (mip-0
/// seed from the depth texture, and max-depth downsample) for the HiZ build.
fn build_hiz_pipelines(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline, ComputePipeline), GpuError> {
    let layout = gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ])
        .with_label("hiz_build_bgl"),
    )?;

    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("hiz_build_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    })?;

    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("hiz_build_shader"),
        package: shader_package,
    })?;

    let mip0_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("hiz_build_mip0"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_mip0"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;

    let down_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("hiz_build_down"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some(hiz_down_entry_point()),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;

    Ok((layout, mip0_pipeline, down_pipeline))
}

#[cfg(test)]
#[path = "tests/hiz/mod.rs"]
mod tests;
