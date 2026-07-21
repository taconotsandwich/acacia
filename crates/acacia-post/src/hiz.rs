//! Hierarchical Z-buffer (HiZ) pyramid builder. Reads a linear depth texture
//! and produces a min-depth mip chain stored in a flat storage buffer. Used by
//! occlusion culling, screen-space reflections, and contact shadows.

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType,
    BufferBindingType, BufferInitDescriptor, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
    TextureSampleType, TextureViewDimension,
};
use acacia_gpu::{GpuDevice, GpuError, ShaderArtifactPackage, ShaderStages};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;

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
fn mip_level_count(width: u32, height: u32, max_levels: u32) -> u32 {
    let max_dim = width.max(height);
    if max_dim == 0 {
        return 0;
    }
    let natural_levels = (max_dim as f32).log2().floor() as u32 + 1;
    natural_levels.min(max_levels)
}

/// Compute the total buffer size (in bytes) for a flattened HiZ pyramid.
/// Each mip level stores `ceil(w / 2^level) * ceil(h / 2^level)` f32 values.
fn pyramid_buffer_size(width: u32, height: u32, levels: u32) -> u64 {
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
    ((width >> level).max(1), (height >> level).max(1))
}

/// Offset (in f32 elements) of a mip level within the flattened pyramid:
/// the summed element count of all preceding mips. Matches the `offset`
/// accumulator in `sample_hiz()`.
fn mip_offset_elements(width: u32, height: u32, level: u32) -> u32 {
    let mut offset = 0u32;
    for i in 0..level {
        let (w, h) = mip_dims(width, height, i);
        offset += w * h;
    }
    offset
}

/// GPU-side uniform matching `HiZParams` in `shaders/post/hiz_build.wgsl`.
/// Padded to 32 bytes for uniform-buffer alignment.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HiZParamsGpu {
    src_offset: u32,
    dst_offset: u32,
    src_dims: [u32; 2],
    dst_dims: [u32; 2],
    _pad: [u32; 2],
}

/// Builds a min-depth hierarchical Z-buffer pyramid from the linear depth
/// texture produced by [`super::DepthCopyFeature`].
///
/// The pyramid is stored in a flat storage buffer with mip levels laid out
/// sequentially: mip 0 at full resolution, mip 1 at half resolution, etc.
/// Each texel stores the minimum depth of the corresponding 2x2 block in the
/// parent level.
pub struct HiZBuildFeature {
    config: HiZConfig,
}

impl HiZBuildFeature {
    /// Create a new HiZ builder with default configuration.
    pub fn new() -> Self {
        Self {
            config: HiZConfig::default(),
        }
    }

    /// Create a new HiZ builder with the given configuration.
    pub fn with_config(config: HiZConfig) -> Self {
        Self { config }
    }
}

impl Default for HiZBuildFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for HiZBuildFeature {
    fn id(&self) -> &'static str {
        "acacia::hiz_build"
    }

    fn name(&self) -> &str {
        "HiZ Pyramid"
    }

    fn description(&self) -> &str {
        "Builds a min-depth hierarchical Z-buffer pyramid from the linear depth texture"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("depth_linear".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("hiz_pyramid".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let max_levels = self.config.max_mip_levels;
        let levels = mip_level_count(vp_width, vp_height, max_levels);
        let buf_size = pyramid_buffer_size(vp_width, vp_height, levels);
        let shader_package = crate::shader_package::fixed(world, "hiz_build");

        graph.add_compute_pass("hiz_build", |b| {
            b.read("depth_linear");
            b.write_buffer("hiz_pyramid", acacia_gpu::BufferUsages::STORAGE, buf_size);
            b.set_compute_execute(move |ctx, res| {
                let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                    tracing::warn!("hiz_build: depth_linear resource not found");
                    return;
                };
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
                    .resource_names
                    .get("hiz_pyramid")
                    .and_then(|&id| res.allocations.buffer_handle(id))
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
                let Ok((layout, mip0_pipeline, down_pipeline)) =
                    build_hiz_pipelines(device, shader_package)
                else {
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
                        src_dims: [src_w, src_h],
                        dst_dims: [dst_w, dst_h],
                        _pad: [0; 2],
                    };
                    let Ok(params_buffer) = device.create_buffer_init(&BufferInitDescriptor {
                        label: Some("hiz_build_params"),
                        contents: bytemuck::bytes_of(&params),
                        usage: acacia_gpu::BufferUsages::UNIFORM,
                    }) else {
                        return;
                    };
                    let Ok(bind_group) =
                        device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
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
                        })
                    else {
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

                tracing::trace!(
                    "hiz_build: dispatched {} mips ({vp_width}x{vp_height})",
                    levels,
                );
            });
        });
    }
}

/// Create the shared bind group layout and the two compute pipelines (mip-0
/// seed from the depth texture, and 2x2 min downsample) for the HiZ build.
fn build_hiz_pipelines(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline, ComputePipeline), GpuError> {
    let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("hiz_build_bgl"),
        entries: &[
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
        ],
    })?;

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
        entry_point: Some("cs_down"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;

    Ok((layout, mip0_pipeline, down_pipeline))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;
    use acacia_render::feature::PipelineSlot;

    #[test]
    fn hiz_requires_depth_linear() {
        let feature = HiZBuildFeature::new();
        let requires = feature.requires();
        assert_eq!(requires.len(), 1);
        assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
    }

    #[test]
    fn hiz_produces_pyramid_buffer() {
        let feature = HiZBuildFeature::new();
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Buffer("hiz_pyramid".into())));
    }

    #[test]
    fn hiz_id_and_name() {
        let feature = HiZBuildFeature::new();
        assert_eq!(feature.id(), "acacia::hiz_build");
        assert_eq!(feature.name(), "HiZ Pyramid");
        assert!(!feature.description().is_empty());
    }

    #[test]
    fn hiz_default_config() {
        let config = HiZConfig::default();
        assert_eq!(config.max_mip_levels, 10);
    }

    #[test]
    fn mip_level_count_1920x1080() {
        // log2(1920) ~= 10.9, so 11 natural levels, clamped to 10
        assert_eq!(mip_level_count(1920, 1080, 10), 10);
        assert_eq!(mip_level_count(1920, 1080, 20), 11);
    }

    #[test]
    fn mip_level_count_small() {
        assert_eq!(mip_level_count(1, 1, 10), 1);
        assert_eq!(mip_level_count(2, 2, 10), 2);
        assert_eq!(mip_level_count(4, 4, 10), 3);
    }

    #[test]
    fn mip_level_count_zero() {
        assert_eq!(mip_level_count(0, 0, 10), 0);
    }

    #[test]
    fn pyramid_buffer_size_basic() {
        // 4x4 with 3 levels: 4*4 + 2*2 + 1*1 = 21 texels * 4 bytes = 84
        assert_eq!(pyramid_buffer_size(4, 4, 3), 84);
    }

    #[test]
    fn pyramid_buffer_size_single_level() {
        assert_eq!(pyramid_buffer_size(8, 8, 1), 8 * 8 * 4);
    }

    #[test]
    fn hiz_builds_compute_pass() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Provide depth_linear that hiz_build reads
        graph.add_compute_pass("depth_copy", |b| {
            b.write_color("depth_linear", acacia_gpu::TextureFormat::R32Float);
        });

        HiZBuildFeature::new().build(&mut graph, &world);

        assert_eq!(graph.pass_count(), 2);
    }

    #[test]
    fn hiz_appears_in_compiled_graph() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Provide emissive -> depth_copy -> depth_linear -> hiz_build
        graph.add_pass("gbuffer", |b| {
            b.write_color("emissive", acacia_gpu::TextureFormat::Rgba16Float);
        });

        super::super::DepthCopyFeature.build(&mut graph, &world);
        HiZBuildFeature::new().build(&mut graph, &world);

        // Consumer that reads hiz_pyramid to keep it alive
        graph.add_pass("occlusion_cull", |b| {
            b.read_buffer("hiz_pyramid");
            b.write_color("cull_result", acacia_gpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("cull_result");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(names.contains(&"depth_copy"));
        assert!(names.contains(&"hiz_build"));
        // Verify ordering: depth_copy before hiz_build
        let dc_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
        let hiz_pos = names.iter().position(|&n| n == "hiz_build").unwrap();
        assert!(dc_pos < hiz_pos);
    }

    #[test]
    fn full_depth_pipeline_pass_order() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("gbuffer", |b| {
            b.write_color("emissive", acacia_gpu::TextureFormat::Rgba16Float);
        });

        super::super::DepthCopyFeature.build(&mut graph, &world);
        HiZBuildFeature::new().build(&mut graph, &world);

        // Terminal consumer
        graph.add_pass("consumer", |b| {
            b.read_buffer("hiz_pyramid");
            b.read("depth_linear");
            b.write_color("out", acacia_gpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names,
            vec!["gbuffer", "depth_copy", "hiz_build", "consumer", "blit"]
        );
    }
}
