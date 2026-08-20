//! LDR anti-aliasing feature.
//!
//! The native slice implements a fullscreen FXAA-style filter. It reads the
//! canonical `ldr` slot and produces `anti_aliased_ldr` for downstream
//! compositing.

use acacia_ecs::World;
use acacia_gpu::api::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferInitDescriptor, ColorTargetState, FragmentState, PipelineCompilationOptions,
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

/// Anti-aliasing operating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AntiAliasingMode {
    None,
    Fxaa,
}

/// Runtime settings for [`AntiAliasingFeature`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AntiAliasingConfig {
    pub mode: AntiAliasingMode,
    pub quality: u32,
    pub sharpness: f32,
}

impl Default for AntiAliasingConfig {
    fn default() -> Self {
        Self {
            mode: AntiAliasingMode::Fxaa,
            quality: 3,
            sharpness: 0.25,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AntiAliasingParamsGpu {
    texel_size: [f32; 2],
    quality: f32,
    sharpness: f32,
}

#[derive(Clone, Copy)]
struct AntiAliasingSettings {
    quality: u32,
    sharpness: f32,
}

impl AntiAliasingSettings {
    fn from_config(config: AntiAliasingConfig) -> Self {
        Self {
            quality: config.quality.clamp(1, 5),
            sharpness: config.sharpness.clamp(0.0, 1.0),
        }
    }
}

/// Fullscreen anti-aliasing render feature that produces `anti_aliased_ldr`.
pub struct AntiAliasingFeature {
    config: AntiAliasingConfig,
}

impl AntiAliasingFeature {
    pub fn new() -> Self {
        Self {
            config: AntiAliasingConfig::default(),
        }
    }

    pub fn with_config(config: AntiAliasingConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> AntiAliasingConfig {
        self.config
    }
}

impl Default for AntiAliasingFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for AntiAliasingFeature {
    fn id(&self) -> &'static str {
        "acacia::anti_aliasing"
    }

    fn name(&self) -> &str {
        "Anti-Aliasing"
    }

    fn description(&self) -> &str {
        "Applies fullscreen FXAA to the LDR target before compositing"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("anti_aliased_ldr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !self.is_active() {
            return;
        }

        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .ldr_format;
        let settings = AntiAliasingSettings::from_config(self.config);
        let viewport_width = graph.viewport_width().max(1);
        let viewport_height = graph.viewport_height().max(1);
        let shader_package = crate::shader_package::fixed(world, "anti_aliasing");

        graph.add_pass("anti_aliasing", |b| {
            b.read("ldr");
            b.write_color("anti_aliased_ldr", ldr_format);
            b.set_execute(move |ctx, res| {
                let Some(&ldr_id) = res.resource_names.get("ldr") else {
                    tracing::warn!("anti_aliasing: ldr resource not found");
                    return;
                };
                let Some(ldr_handle) = res.allocations.texture_handle(ldr_id) else {
                    tracing::warn!("anti_aliasing: ldr texture handle missing");
                    return;
                };
                let Ok(ldr_view) = res.textures.view(ldr_handle) else {
                    tracing::warn!("anti_aliasing: ldr texture view failed");
                    return;
                };

                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("anti_aliasing: baked shader package missing");
                    return;
                };
                let Ok(sampler) = linear_sampler(res.gpu, "anti_aliasing_sampler") else {
                    return;
                };
                let params = AntiAliasingParamsGpu {
                    texel_size: [1.0 / viewport_width as f32, 1.0 / viewport_height as f32],
                    quality: settings.quality as f32,
                    sharpness: settings.sharpness,
                };
                let Ok(params_buffer) = uniform_buffer(res.gpu, "anti_aliasing_params", &params)
                else {
                    return;
                };
                let Ok(bind_group_layout) = texture_params_layout(res.gpu, "anti_aliasing_bgl")
                else {
                    return;
                };
                let Ok(bind_group) = texture_params_bind_group(
                    res.gpu,
                    "anti_aliasing_bg",
                    &bind_group_layout,
                    ldr_view,
                    &sampler,
                    &params_buffer,
                ) else {
                    return;
                };
                let Ok(pipeline) = render_pipeline(
                    res.gpu,
                    "anti_aliasing_pipeline",
                    &bind_group_layout,
                    ldr_format,
                    "fs_fxaa",
                    shader_package,
                ) else {
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.mode != AntiAliasingMode::None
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
        label: Some("anti_aliasing_shader"),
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
#[path = "tests/anti_aliasing/mod.rs"]
mod tests;
