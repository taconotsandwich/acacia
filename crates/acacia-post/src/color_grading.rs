//! HDR color grading feature.
//!
//! The feature applies exposure, contrast, saturation, temperature, and tint to
//! a new HDR target consumed by downstream tonemapping.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    ColorTargetState, FilterMode, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderModuleDescriptor, TextureSampleType, TextureView,
    TextureViewDimension, VertexState,
};
use acacia_gpu::{
    BufferUsages, ColorWrites, GpuDevice, GpuError, MipmapFilterMode, MultisampleState,
    PrimitiveState, PrimitiveTopology, ShaderArtifactPackage, ShaderStages, StreamedBuffer,
    TextureFormat,
};
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath};
use acacia_render::{RenderGraph, RenderTargetSettings};

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::uniforms::ColorGradingParamsGpu;
use crate::zone::{ColorGradingOverride, in_view};

/// Color grading operating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorGradingMode {
    Off,
    Simple,
}

/// Runtime settings for [`ColorGradingFeature`]. The zones that reach a
/// camera blend their [`ColorGradingOverride`] into them for its view.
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
    params: StreamedBuffer,
}

impl ColorGradingFeature {
    pub fn new() -> Self {
        Self::with_config(ColorGradingConfig::default())
    }

    pub fn with_config(config: ColorGradingConfig) -> Self {
        Self {
            config,
            pipeline: PostPipelineCell::new(),
            params: StreamedBuffer::new("color_grading_params", BufferUsages::UNIFORM),
        }
    }

    pub fn config(&self) -> ColorGradingConfig {
        self.config
    }

    /// The settings of the view being built: this feature's, with the
    /// grading of the view's zones blended in.
    pub(crate) fn view_config(&self, world: &World) -> ColorGradingConfig {
        in_view(world, ColorGradingOverride::inherit(&self.config)).applied_to(self.config)
    }
}

impl Default for ColorGradingFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for ColorGradingFeature {
    fn in_capture(&self) -> bool {
        false
    }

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

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), String> {
        if !self.is_active()
            || !self.draws_in_output(world)
            || self.view_config(world).mode == ColorGradingMode::Off
        {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;
        let shader_package = crate::shader_package::fixed(world, "color_grading")
            .ok_or_else(|| "baked color-grading shader package is missing".to_string())?;
        color_grading_pipeline(&self.pipeline, &gpu, hdr_format, &shader_package)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !self.is_active() {
            return;
        }
        let config = self.view_config(world);
        if config.mode == ColorGradingMode::Off {
            return;
        }

        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;
        let settings = ColorGradingSettings::from_config(config);
        let shader_package = crate::shader_package::fixed(world, "color_grading");

        let cell = Arc::clone(&self.pipeline);
        let params_stream = self.params.clone();
        graph.add_pass("color_grading", move |b| {
            let input = b.read_scene_color();
            b.write_color_matching("color_graded_hdr", hdr_format, &input);
            b.publish_scene_color("color_graded_hdr");
            b.set_execute(move |ctx, res| {
                let Some(&hdr_id) = res.resource_names.get(input.as_str()) else {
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
                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("color_grading: baked shader package missing");
                    return;
                };
                let Ok(pipeline) =
                    color_grading_pipeline(&cell, device, hdr_format, shader_package)
                else {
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
                let Ok(params_buffer) =
                    params_stream.write(device, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    })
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

fn color_grading_pipeline(
    cell: &PostPipelineCell<ColorGradingPipeline>,
    gpu: &GpuDevice,
    hdr_format: TextureFormat,
    shader_package: &ShaderArtifactPackage,
) -> Result<Arc<ColorGradingPipeline>, GpuError> {
    cell.get_or_try_build(
        PostPipelineKey {
            device: gpu.id(),
            supports_f16: gpu.supports_f16(),
            target_format: hdr_format,
            sample_count: 1,
        },
        || ColorGradingPipeline::build(gpu, shader_package, hdr_format),
    )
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
#[path = "tests/color_grading/mod.rs"]
mod tests;
