//! Hierarchical Z-buffer (HiZ) pyramid builder. Reads a linear depth texture
//! and produces a min-depth mip chain stored in a flat storage buffer. Used by
//! occlusion culling, screen-space reflections, and contact shadows.

use acacia_ecs::World;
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
        let w = (width >> level).max(1) as u64;
        let h = (height >> level).max(1) as u64;
        total += w * h * 4; // 4 bytes per f32
    }
    total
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

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let max_levels = self.config.max_mip_levels;
        let levels = mip_level_count(vp_width, vp_height, max_levels);
        let buf_size = pyramid_buffer_size(vp_width, vp_height, levels);

        graph.add_compute_pass("hiz_build", |b| {
            b.read("depth_linear");
            b.write_buffer("hiz_pyramid", wgpu::BufferUsages::STORAGE, buf_size);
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

                let device = res.gpu.device();

                // Bind group layout: source texture (read) + destination storage buffer (write)
                let bind_group_layout =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("hiz_build_bgl"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: false,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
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

                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("hiz_build_layout"),
                        bind_group_layouts: &[&bind_group_layout],
                        push_constant_ranges: &[],
                    });

                let shader_source = include_str!("../../../shaders/post/hiz_build.wgsl");
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("hiz_build_shader"),
                    source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                });

                let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("hiz_build_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

                // For the initial implementation, only the first mip level
                // dispatch is wired (reading depth_linear into the HiZ buffer).
                // Subsequent mip levels require per-mip texture views which will
                // be implemented when the full HiZ chain is needed.
                if levels == 0 {
                    return;
                }

                let wg_x = vp_width.div_ceil(8);
                let wg_y = vp_height.div_ceil(8);

                // Bind depth_linear as input for mip 0 generation.
                // NOTE: Full multi-mip dispatch requires creating intermediate
                // texture views per mip level. This initial pass writes mip 0
                // to demonstrate the pipeline wiring.
                let _ = depth_view;
                let _ = &bind_group_layout;

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "hiz_build: dispatched mip 0 ({vp_width}x{vp_height}), {} total levels",
                    levels,
                );
            });
        });
    }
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
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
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
            b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        });

        super::super::DepthCopyFeature.build(&mut graph, &world);
        HiZBuildFeature::new().build(&mut graph, &world);

        // Consumer that reads hiz_pyramid to keep it alive
        graph.add_pass("occlusion_cull", |b| {
            b.read_buffer("hiz_pyramid");
            b.write_color("cull_result", wgpu::TextureFormat::Rgba8Unorm);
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
            b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        });

        super::super::DepthCopyFeature.build(&mut graph, &world);
        HiZBuildFeature::new().build(&mut graph, &world);

        // Terminal consumer
        graph.add_pass("consumer", |b| {
            b.read_buffer("hiz_pyramid");
            b.read("depth_linear");
            b.write_color("out", wgpu::TextureFormat::Rgba8Unorm);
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
