//! HDR bloom feature.
//!
//! The feature builds a bounded three-pass bloom chain:
//!
//! 1. `bloom_prefilter` extracts bright HDR energy into a half-resolution target.
//! 2. `bloom_blur` spreads the extracted highlights.
//! 3. `bloom_combine` adds the blurred bloom into a full-resolution
//!    `bloomed_hdr` target.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::{RenderGraph, RenderTargetSettings};
use wgpu::util::DeviceExt;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};

const BLOOM_SHADER: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/bloom.wgsl"));
const MAX_BLUR_RADIUS: u32 = 8;

/// Runtime settings for [`BloomFeature`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BloomConfig {
    pub enabled: bool,
    pub threshold: f32,
    pub intensity: f32,
    pub scatter: f32,
    pub max_iterations: u32,
}

impl Default for BloomConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 1.0,
            intensity: 0.8,
            scatter: 0.7,
            max_iterations: 4,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BloomPrefilterParamsGpu {
    threshold: f32,
    knee: f32,
    _padding: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BloomBlurParamsGpu {
    texel_size: [f32; 2],
    radius: f32,
    _padding: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BloomCombineParamsGpu {
    intensity: f32,
    scatter: f32,
    _padding: [f32; 2],
}

#[derive(Clone, Copy)]
struct BloomSettings {
    threshold: f32,
    intensity: f32,
    scatter: f32,
    blur_radius: u32,
}

impl BloomSettings {
    fn from_config(config: BloomConfig) -> Self {
        Self {
            threshold: config.threshold.max(0.0),
            intensity: config.intensity.max(0.0),
            scatter: config.scatter.clamp(0.0, 1.0),
            blur_radius: config.max_iterations.clamp(1, MAX_BLUR_RADIUS),
        }
    }
}

/// HDR bloom render feature that produces `bloomed_hdr`.
pub struct BloomFeature {
    config: BloomConfig,
    /// Build-once cache for the three bloom pipelines (prefilter/blur/combine),
    /// shared by all three per-frame execute closures. Keyed on the `f16`/`f32`
    /// shader variant and the HDR target format.
    pipelines: Arc<PostPipelineCell<BloomPipelines>>,
}

impl BloomFeature {
    pub fn new() -> Self {
        Self {
            config: BloomConfig::default(),
            pipelines: PostPipelineCell::new(),
        }
    }

    pub fn with_config(config: BloomConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
        }
    }

    pub fn config(&self) -> BloomConfig {
        self.config
    }
}

impl Default for BloomFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for BloomFeature {
    fn id(&self) -> &'static str {
        "acacia::bloom"
    }

    fn name(&self) -> &str {
        "Bloom"
    }

    fn description(&self) -> &str {
        "Extracts bright HDR highlights, blurs them, and produces a bloomed HDR target"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("bloomed_hdr".into()),
            PipelineSlot::Color("bloom_result".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !self.is_active() {
            return;
        }

        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .hdr_format;
        let settings = BloomSettings::from_config(self.config);
        let half_width = graph.viewport_width().div_ceil(2).max(1);
        let half_height = graph.viewport_height().div_ceil(2).max(1);

        let prefilter_cell = Arc::clone(&self.pipelines);
        graph.add_pass("bloom_prefilter", move |b| {
            b.read("hdr");
            b.write_color_scaled("bloom_prefilter", hdr_format, 0.5);
            b.set_execute(move |ctx, res| {
                let Some(&hdr_id) = res.resource_names.get("hdr") else {
                    tracing::warn!("bloom_prefilter: hdr resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("bloom_prefilter: hdr texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("bloom_prefilter: hdr texture view failed");
                    return;
                };

                let device = res.gpu.device();
                let pipelines = bloom_pipelines(&prefilter_cell, res, hdr_format);
                let sampler = linear_sampler(device, "bloom_prefilter_sampler");
                let params = BloomPrefilterParamsGpu {
                    threshold: settings.threshold,
                    knee: settings.threshold * 0.5,
                    _padding: [0.0; 2],
                };
                let params_buffer = uniform_buffer(device, "bloom_prefilter_params", &params);
                let bind_group = texture_params_bind_group(
                    device,
                    "bloom_prefilter_bg",
                    &pipelines.texture_params_layout,
                    hdr_view,
                    &sampler,
                    &params_buffer,
                );

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.prefilter_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });

        let blur_cell = Arc::clone(&self.pipelines);
        graph.add_pass("bloom_blur", move |b| {
            b.read("bloom_prefilter");
            b.write_color_scaled("bloom_result", hdr_format, 0.5);
            b.set_execute(move |ctx, res| {
                let Some(&prefilter_id) = res.resource_names.get("bloom_prefilter") else {
                    tracing::warn!("bloom_blur: bloom_prefilter resource not found");
                    return;
                };
                let Some(prefilter_handle) = res.allocations.texture_handle(prefilter_id) else {
                    tracing::warn!("bloom_blur: bloom_prefilter texture handle missing");
                    return;
                };
                let Ok(prefilter_view) = res.textures.view(prefilter_handle) else {
                    tracing::warn!("bloom_blur: bloom_prefilter texture view failed");
                    return;
                };

                let device = res.gpu.device();
                let pipelines = bloom_pipelines(&blur_cell, res, hdr_format);
                let sampler = linear_sampler(device, "bloom_blur_sampler");
                let params = BloomBlurParamsGpu {
                    texel_size: [1.0 / half_width as f32, 1.0 / half_height as f32],
                    radius: settings.blur_radius as f32,
                    _padding: 0.0,
                };
                let params_buffer = uniform_buffer(device, "bloom_blur_params", &params);
                let bind_group = texture_params_bind_group(
                    device,
                    "bloom_blur_bg",
                    &pipelines.texture_params_layout,
                    prefilter_view,
                    &sampler,
                    &params_buffer,
                );

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.blur_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });

        let combine_cell = Arc::clone(&self.pipelines);
        graph.add_pass("bloom_combine", move |b| {
            b.read("hdr");
            b.read("bloom_result");
            b.write_color("bloomed_hdr", hdr_format);
            b.set_execute(move |ctx, res| {
                let Some(&hdr_id) = res.resource_names.get("hdr") else {
                    tracing::warn!("bloom_combine: hdr resource not found");
                    return;
                };
                let Some(&bloom_id) = res.resource_names.get("bloom_result") else {
                    tracing::warn!("bloom_combine: bloom_result resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("bloom_combine: hdr texture handle missing");
                    return;
                };
                let Some(bloom_handle) = res.allocations.texture_handle(bloom_id) else {
                    tracing::warn!("bloom_combine: bloom_result texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("bloom_combine: hdr texture view failed");
                    return;
                };
                let Ok(bloom_view) = res.textures.view(bloom_handle) else {
                    tracing::warn!("bloom_combine: bloom_result texture view failed");
                    return;
                };

                let device = res.gpu.device();
                let pipelines = bloom_pipelines(&combine_cell, res, hdr_format);
                let sampler = linear_sampler(device, "bloom_combine_sampler");
                let params = BloomCombineParamsGpu {
                    intensity: settings.intensity,
                    scatter: settings.scatter,
                    _padding: [0.0; 2],
                };
                let params_buffer = uniform_buffer(device, "bloom_combine_params", &params);
                let bind_group = combine_bind_group(
                    device,
                    "bloom_combine_bg",
                    &pipelines.combine_layout,
                    hdr_view,
                    bloom_view,
                    &sampler,
                    &params_buffer,
                );

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.combine_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

/// Fetch the build-once bloom pipelines for `res`'s device, building them on the
/// first call. Keyed on the device's `f16` support and the HDR target format, so
/// the cached pipelines are always identical to what an inline build would
/// produce for the current device and target.
fn bloom_pipelines(
    cell: &PostPipelineCell<BloomPipelines>,
    res: &acacia_render::RenderResources,
    hdr_format: wgpu::TextureFormat,
) -> Arc<BloomPipelines> {
    let supports_f16 = res.gpu.supports_f16();
    cell.get_or_build(
        PostPipelineKey {
            supports_f16,
            target_format: hdr_format,
        },
        || BloomPipelines::build(res.gpu.device(), supports_f16, hdr_format),
    )
}

fn linear_sampler(device: &wgpu::Device, label: &'static str) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    })
}

fn uniform_buffer<T: bytemuck::Pod>(
    device: &wgpu::Device,
    label: &'static str,
    value: &T,
) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::bytes_of(value),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

fn texture_params_layout(
    device: &wgpu::Device,
    label: &'static str,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn combine_layout(device: &wgpu::Device, label: &'static str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn texture_params_bind_group<'a>(
    device: &wgpu::Device,
    label: &'static str,
    layout: &'a wgpu::BindGroupLayout,
    texture_view: &'a wgpu::TextureView,
    sampler: &'a wgpu::Sampler,
    params_buffer: &'a wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

fn combine_bind_group<'a>(
    device: &wgpu::Device,
    label: &'static str,
    layout: &'a wgpu::BindGroupLayout,
    hdr_view: &'a wgpu::TextureView,
    bloom_view: &'a wgpu::TextureView,
    sampler: &'a wgpu::Sampler,
    params_buffer: &'a wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(hdr_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(bloom_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

/// Build-once GPU pipelines for the three bloom passes.
///
/// All three passes share a single bloom shader module (its `f16`/`f32` variant
/// selected from the device) and differ only by fragment entry point and bind
/// group layout. The prefilter and blur passes use the two-texture
/// `texture_params` layout; combine uses the `combine` layout. The pipelines and
/// layouts are created on the first frame and reused thereafter; only the
/// per-frame sampler, uniform buffer, and bind groups are rebuilt each frame.
struct BloomPipelines {
    texture_params_layout: wgpu::BindGroupLayout,
    combine_layout: wgpu::BindGroupLayout,
    prefilter_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    combine_pipeline: wgpu::RenderPipeline,
}

impl BloomPipelines {
    fn build(device: &wgpu::Device, supports_f16: bool, hdr_format: wgpu::TextureFormat) -> Self {
        let shader_source = crate::precision::with_precision_prelude(BLOOM_SHADER, supports_f16);
        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom_shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });

        let texture_params_layout =
            texture_params_layout(device, "bloom_prefilter_bgl", wgpu::ShaderStages::FRAGMENT);
        let combine_layout = combine_layout(device, "bloom_combine_bgl");

        let prefilter_pipeline = render_pipeline(
            device,
            &shader_module,
            "bloom_prefilter_pipeline",
            &texture_params_layout,
            hdr_format,
            "fs_prefilter",
        );
        let blur_pipeline = render_pipeline(
            device,
            &shader_module,
            "bloom_blur_pipeline",
            &texture_params_layout,
            hdr_format,
            "fs_blur",
        );
        let combine_pipeline = render_pipeline(
            device,
            &shader_module,
            "bloom_combine_pipeline",
            &combine_layout,
            hdr_format,
            "fs_combine",
        );

        Self {
            texture_params_layout,
            combine_layout,
            prefilter_pipeline,
            blur_pipeline,
            combine_pipeline,
        }
    }
}

fn render_pipeline(
    device: &wgpu::Device,
    shader_module: &wgpu::ShaderModule,
    label: &'static str,
    bind_group_layout: &wgpu::BindGroupLayout,
    target_format: wgpu::TextureFormat,
    fragment_entry: &'static str,
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[bind_group_layout],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader_module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader_module,
            entry_point: Some(fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;

    #[test]
    fn bloom_requires_hdr_and_produces_hdr_and_result() {
        let feature = BloomFeature::new();
        assert_eq!(feature.requires(), vec![PipelineSlot::Color("hdr".into())]);
        assert!(feature
            .produces()
            .contains(&PipelineSlot::Color("bloomed_hdr".into())));
        assert!(feature
            .produces()
            .contains(&PipelineSlot::Color("bloom_result".into())));
    }

    #[test]
    fn bloom_id_name_and_config_are_stable() {
        let feature = BloomFeature::new();
        assert_eq!(feature.id(), "acacia::bloom");
        assert_eq!(feature.name(), "Bloom");
        assert!(!feature.description().is_empty());
        assert!(feature.config().enabled);
        assert_eq!(feature.config().max_iterations, 4);
    }

    #[test]
    fn bloom_settings_are_bounded() {
        let settings = BloomSettings::from_config(BloomConfig {
            threshold: -1.0,
            intensity: -2.0,
            scatter: 2.0,
            max_iterations: 64,
            ..Default::default()
        });
        assert_eq!(settings.threshold, 0.0);
        assert_eq!(settings.intensity, 0.0);
        assert_eq!(settings.scatter, 1.0);
        assert_eq!(settings.blur_radius, MAX_BLUR_RADIUS);
    }

    #[test]
    fn disabled_bloom_is_inactive() {
        let feature = BloomFeature::with_config(BloomConfig {
            enabled: false,
            ..Default::default()
        });
        assert!(!feature.is_active());
    }

    #[test]
    fn bloom_builds_expected_pass_names() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("lighting", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        BloomFeature::new().build(&mut graph, &world);

        let names = acacia_render::debug::pass_names(&graph);
        assert!(names.contains(&"bloom_prefilter"));
        assert!(names.contains(&"bloom_blur"));
        assert!(names.contains(&"bloom_combine"));
        assert!(!names.contains(&"bloom_resolve"));
    }

    #[test]
    fn bloom_passes_survive_when_hdr_is_consumed() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("lighting", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        BloomFeature::new().build(&mut graph, &world);
        graph.add_pass("tonemap", |b| {
            b.read("bloomed_hdr");
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("composite", |b| {
            b.read("ldr");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        let prefilter = names
            .iter()
            .position(|&name| name == "bloom_prefilter")
            .unwrap();
        let blur = names.iter().position(|&name| name == "bloom_blur").unwrap();
        let combine = names
            .iter()
            .position(|&name| name == "bloom_combine")
            .unwrap();
        let tonemap = names.iter().position(|&name| name == "tonemap").unwrap();

        assert!(prefilter < blur);
        assert!(blur < combine);
        assert!(combine < tonemap);
    }

    #[test]
    fn bloom_gpu_param_layouts_are_uniform_aligned() {
        assert_eq!(std::mem::size_of::<BloomPrefilterParamsGpu>(), 16);
        assert_eq!(std::mem::size_of::<BloomBlurParamsGpu>(), 16);
        assert_eq!(std::mem::size_of::<BloomCombineParamsGpu>(), 16);
    }
}
