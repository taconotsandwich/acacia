//! HDR color grading feature.
//!
//! The feature applies exposure, contrast, saturation, temperature, and tint to
//! a new HDR target consumed by downstream tonemapping.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::{RenderGraph, RenderTargetSettings};
use wgpu::util::DeviceExt;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};

const COLOR_GRADING_SHADER: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/color_grading.wgsl"));

/// Color grading operating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorGradingMode {
    Off,
    Simple,
}

/// Runtime settings for [`ColorGradingFeature`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorGradingConfig {
    pub mode: ColorGradingMode,
    pub post_exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
}

impl Default for ColorGradingConfig {
    fn default() -> Self {
        Self {
            mode: ColorGradingMode::Simple,
            post_exposure: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ColorGradingParamsGpu {
    post_exposure: f32,
    contrast: f32,
    saturation: f32,
    temperature: f32,
    tint: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

#[derive(Clone, Copy)]
struct ColorGradingSettings {
    post_exposure: f32,
    contrast: f32,
    saturation: f32,
    temperature: f32,
    tint: f32,
}

impl ColorGradingSettings {
    fn from_config(config: ColorGradingConfig) -> Self {
        Self {
            post_exposure: config.post_exposure.clamp(-10.0, 10.0),
            contrast: config.contrast.clamp(0.0, 4.0),
            saturation: config.saturation.clamp(0.0, 4.0),
            temperature: config.temperature.clamp(-1.0, 1.0),
            tint: config.tint.clamp(-1.0, 1.0),
        }
    }
}

/// Build-once GPU pipeline for the color-grading pass.
///
/// The pipeline (with its shader module and bind group layout) is created on the
/// first frame and reused thereafter; only the per-frame sampler, uniform
/// buffer, and bind group are rebuilt each frame. The shader has no `f16`
/// variant, so the bundle is keyed solely on the HDR target format.
struct ColorGradingPipeline {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl ColorGradingPipeline {
    fn build(device: &wgpu::Device, hdr_format: wgpu::TextureFormat) -> Self {
        let layout = texture_params_layout(device, "color_grading_bgl");
        let pipeline = render_pipeline(
            device,
            "color_grading_pipeline",
            &layout,
            hdr_format,
            "fs_grade",
        );
        Self { layout, pipeline }
    }
}

/// HDR color grading render feature that produces `color_graded_hdr`.
pub struct ColorGradingFeature {
    config: ColorGradingConfig,
    /// Build-once cache for the color-grading pipeline. Keyed on the HDR target
    /// format (the shader has no `f16` variant).
    pipeline: Arc<PostPipelineCell<ColorGradingPipeline>>,
}

impl ColorGradingFeature {
    pub fn new() -> Self {
        Self {
            config: ColorGradingConfig::default(),
            pipeline: PostPipelineCell::new(),
        }
    }

    pub fn with_config(config: ColorGradingConfig) -> Self {
        Self {
            config,
            pipeline: PostPipelineCell::new(),
        }
    }

    pub fn config(&self) -> ColorGradingConfig {
        self.config
    }
}

impl Default for ColorGradingFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for ColorGradingFeature {
    fn id(&self) -> &'static str {
        "acacia::color_grading"
    }

    fn name(&self) -> &str {
        "Color Grading"
    }

    fn description(&self) -> &str {
        "Applies HDR exposure and color grading controls before tonemapping"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("color_graded_hdr".into())]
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
        let settings = ColorGradingSettings::from_config(self.config);

        let cell = Arc::clone(&self.pipeline);
        graph.add_pass("color_grading", move |b| {
            let input = if b.has_resource("bloomed_hdr") {
                "bloomed_hdr"
            } else {
                "hdr"
            };
            b.read(input);
            b.write_color("color_graded_hdr", hdr_format);
            b.set_execute(move |ctx, res| {
                let Some(&hdr_id) = res.resource_names.get(input) else {
                    tracing::warn!("color_grading: input resource {input} not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("color_grading: input texture {input} handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("color_grading: input texture {input} view failed");
                    return;
                };

                let device = res.gpu.device();
                // Build (once) or fetch the cached color-grading pipeline. The
                // HDR target format is the only pipeline determinant.
                let pipeline = cell.get_or_build(
                    PostPipelineKey {
                        supports_f16: res.gpu.supports_f16(),
                        target_format: hdr_format,
                    },
                    || ColorGradingPipeline::build(device, hdr_format),
                );
                let sampler = linear_sampler(device, "color_grading_sampler");
                let params = ColorGradingParamsGpu {
                    post_exposure: settings.post_exposure,
                    contrast: settings.contrast,
                    saturation: settings.saturation,
                    temperature: settings.temperature,
                    tint: settings.tint,
                    _pad0: 0.0,
                    _pad1: 0.0,
                    _pad2: 0.0,
                };
                let params_buffer = uniform_buffer(device, "color_grading_params", &params);
                let bind_group = texture_params_bind_group(
                    device,
                    "color_grading_bg",
                    &pipeline.layout,
                    hdr_view,
                    &sampler,
                    &params_buffer,
                );

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.mode != ColorGradingMode::Off
    }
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

fn texture_params_layout(device: &wgpu::Device, label: &'static str) -> wgpu::BindGroupLayout {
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
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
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
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

fn render_pipeline(
    device: &wgpu::Device,
    label: &'static str,
    bind_group_layout: &wgpu::BindGroupLayout,
    target_format: wgpu::TextureFormat,
    fragment_entry: &'static str,
) -> wgpu::RenderPipeline {
    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("color_grading_shader"),
        source: wgpu::ShaderSource::Wgsl(COLOR_GRADING_SHADER.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader_module,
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
            module: &shader_module,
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
    fn color_grading_requires_and_produces_hdr() {
        let feature = ColorGradingFeature::new();
        assert_eq!(feature.requires(), vec![PipelineSlot::Color("hdr".into())]);
        assert_eq!(
            feature.produces(),
            vec![PipelineSlot::Color("color_graded_hdr".into())]
        );
    }

    #[test]
    fn color_grading_id_name_and_config_are_stable() {
        let feature = ColorGradingFeature::new();
        assert_eq!(feature.id(), "acacia::color_grading");
        assert_eq!(feature.name(), "Color Grading");
        assert!(!feature.description().is_empty());
        assert_eq!(feature.config().mode, ColorGradingMode::Simple);
    }

    #[test]
    fn off_color_grading_is_inactive() {
        let feature = ColorGradingFeature::with_config(ColorGradingConfig {
            mode: ColorGradingMode::Off,
            ..Default::default()
        });
        assert!(!feature.is_active());
    }

    #[test]
    fn color_grading_settings_are_bounded() {
        let settings = ColorGradingSettings::from_config(ColorGradingConfig {
            post_exposure: 20.0,
            contrast: 8.0,
            saturation: -1.0,
            temperature: -2.0,
            tint: 2.0,
            ..Default::default()
        });
        assert_eq!(settings.post_exposure, 10.0);
        assert_eq!(settings.contrast, 4.0);
        assert_eq!(settings.saturation, 0.0);
        assert_eq!(settings.temperature, -1.0);
        assert_eq!(settings.tint, 1.0);
    }

    #[test]
    fn color_grading_builds_expected_pass_names() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("lighting", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        ColorGradingFeature::new().build(&mut graph, &world);

        let names = acacia_render::debug::pass_names(&graph);
        assert!(names.contains(&"color_grading"));
        assert!(!names.contains(&"color_grading_resolve"));
    }

    #[test]
    fn color_grading_passes_survive_when_hdr_is_consumed() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("lighting", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        ColorGradingFeature::new().build(&mut graph, &world);
        graph.add_pass("tonemap", |b| {
            b.read("color_graded_hdr");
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
        let grade = names
            .iter()
            .position(|&name| name == "color_grading")
            .unwrap();
        let tonemap = names.iter().position(|&name| name == "tonemap").unwrap();

        assert!(grade < tonemap);
    }

    #[test]
    fn color_grading_gpu_param_layout_is_uniform_aligned() {
        assert_eq!(std::mem::size_of::<ColorGradingParamsGpu>(), 32);
    }
}
