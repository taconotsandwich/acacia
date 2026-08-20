//! HDR color grading feature.
//!
//! The feature applies exposure, contrast, saturation, temperature, and tint to
//! a new HDR target consumed by downstream tonemapping.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferInitDescriptor, ColorTargetState, FilterMode, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderModuleDescriptor, TextureSampleType, TextureView,
    TextureViewDimension, VertexState,
};
use acacia_gpu::{
    BufferUsages, ColorWrites, GpuDevice, GpuError, MipmapFilterMode, MultisampleState,
    PrimitiveState, PrimitiveTopology, ShaderArtifactPackage, ShaderStages, TextureFormat,
};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::{RenderGraph, RenderTargetSettings};

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};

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
    layout: BindGroupLayout,
    pipeline: RenderPipeline,
}

impl ColorGradingPipeline {
    fn build(
        gpu: &GpuDevice,
        shader_package: &ShaderArtifactPackage,
        hdr_format: TextureFormat,
    ) -> Result<Self, GpuError> {
        let layout = texture_params_layout(gpu, "color_grading_bgl")?;
        let pipeline = render_pipeline(
            gpu,
            "color_grading_pipeline",
            &layout,
            hdr_format,
            "fs_grade",
            shader_package,
        )?;
        Ok(Self { layout, pipeline })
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
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;
        let settings = ColorGradingSettings::from_config(self.config);
        let shader_package = crate::shader_package::fixed(world, "color_grading");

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

                let device = res.gpu;
                // Build (once) or fetch the cached color-grading pipeline. The
                // HDR target format is the only pipeline determinant.
                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("color_grading: baked shader package missing");
                    return;
                };
                let Ok(pipeline) = cell.get_or_try_build(
                    PostPipelineKey {
                        supports_f16: res.gpu.supports_f16(),
                        target_format: hdr_format,
                    },
                    || ColorGradingPipeline::build(device, shader_package, hdr_format),
                ) else {
                    return;
                };
                let Ok(sampler) = linear_sampler(device, "color_grading_sampler") else {
                    return;
                };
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
                let Ok(params_buffer) = uniform_buffer(device, "color_grading_params", &params)
                else {
                    return;
                };
                let Ok(bind_group) = texture_params_bind_group(
                    device,
                    "color_grading_bg",
                    &pipeline.layout,
                    hdr_view,
                    &sampler,
                    &params_buffer,
                ) else {
                    return;
                };

                let pass = ctx.pass();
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

fn linear_sampler(gpu: &GpuDevice, label: &'static str) -> Result<Sampler, GpuError> {
    gpu.create_sampler(&SamplerDescriptor {
        label: Some(label),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Linear,
        ..Default::default()
    })
}

fn uniform_buffer<T: bytemuck::Pod>(
    gpu: &GpuDevice,
    label: &'static str,
    value: &T,
) -> Result<Buffer, GpuError> {
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::bytes_of(value),
        usage: BufferUsages::UNIFORM,
    })
}

fn texture_params_layout(
    gpu: &GpuDevice,
    label: &'static str,
) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn texture_params_bind_group<'a>(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &'a BindGroupLayout,
    texture_view: &'a TextureView,
    sampler: &'a Sampler,
    params_buffer: &'a Buffer,
) -> Result<BindGroup, GpuError> {
    gpu.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(texture_view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(sampler),
            },
            BindGroupEntry {
                binding: 2,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

fn render_pipeline(
    gpu: &GpuDevice,
    label: &'static str,
    bind_group_layout: &BindGroupLayout,
    target_format: TextureFormat,
    fragment_entry: &'static str,
    shader_package: &ShaderArtifactPackage,
) -> Result<RenderPipeline, GpuError> {
    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("color_grading_shader"),
        package: shader_package,
    })?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    })?;
    let targets = [Some(ColorTargetState {
        format: target_format,
        blend: None,
        write_mask: ColorWrites::ALL,
    })];

    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: VertexState {
            module: &shader_module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: &shader_module,
            entry_point: Some(fragment_entry),
            targets: &targets,
            compilation_options: PipelineCompilationOptions::default(),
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
            b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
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
            b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
        });
        ColorGradingFeature::new().build(&mut graph, &world);
        graph.add_pass("tonemap", |b| {
            b.read("color_graded_hdr");
            b.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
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
