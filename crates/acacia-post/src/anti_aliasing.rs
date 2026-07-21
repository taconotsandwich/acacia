//! LDR anti-aliasing feature.
//!
//! The native slice implements a fullscreen FXAA-style filter. It reads the
//! canonical `ldr` slot and produces `anti_aliased_ldr` for downstream
//! compositing.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::{RenderGraph, RenderTargetSettings};
use wgpu::util::DeviceExt;

const ANTI_ALIASING_SHADER: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/anti_aliasing.wgsl"));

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
            .copied()
            .unwrap_or_default()
            .ldr_format;
        let settings = AntiAliasingSettings::from_config(self.config);
        let viewport_width = graph.viewport_width().max(1);
        let viewport_height = graph.viewport_height().max(1);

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

                let device = res.gpu.device();
                let sampler = linear_sampler(device, "anti_aliasing_sampler");
                let params = AntiAliasingParamsGpu {
                    texel_size: [1.0 / viewport_width as f32, 1.0 / viewport_height as f32],
                    quality: settings.quality as f32,
                    sharpness: settings.sharpness,
                };
                let params_buffer = uniform_buffer(device, "anti_aliasing_params", &params);
                let bind_group_layout = texture_params_layout(device, "anti_aliasing_bgl");
                let bind_group = texture_params_bind_group(
                    device,
                    "anti_aliasing_bg",
                    &bind_group_layout,
                    ldr_view,
                    &sampler,
                    &params_buffer,
                );
                let pipeline = render_pipeline(
                    device,
                    "anti_aliasing_pipeline",
                    &bind_group_layout,
                    ldr_format,
                    "fs_fxaa",
                );

                let pass = ctx.wgpu_pass();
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
        label: Some("anti_aliasing_shader"),
        source: wgpu::ShaderSource::Wgsl(ANTI_ALIASING_SHADER.into()),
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
    fn anti_aliasing_requires_and_produces_ldr() {
        let feature = AntiAliasingFeature::new();
        assert_eq!(feature.requires(), vec![PipelineSlot::Color("ldr".into())]);
        assert_eq!(
            feature.produces(),
            vec![PipelineSlot::Color("anti_aliased_ldr".into())]
        );
    }

    #[test]
    fn anti_aliasing_id_name_and_config_are_stable() {
        let feature = AntiAliasingFeature::new();
        assert_eq!(feature.id(), "acacia::anti_aliasing");
        assert_eq!(feature.name(), "Anti-Aliasing");
        assert!(!feature.description().is_empty());
        assert_eq!(feature.config().mode, AntiAliasingMode::Fxaa);
    }

    #[test]
    fn none_anti_aliasing_is_inactive() {
        let feature = AntiAliasingFeature::with_config(AntiAliasingConfig {
            mode: AntiAliasingMode::None,
            ..Default::default()
        });
        assert!(!feature.is_active());
    }

    #[test]
    fn anti_aliasing_settings_are_bounded() {
        let settings = AntiAliasingSettings::from_config(AntiAliasingConfig {
            quality: 30,
            sharpness: -1.0,
            ..Default::default()
        });
        assert_eq!(settings.quality, 5);
        assert_eq!(settings.sharpness, 0.0);
    }

    #[test]
    fn anti_aliasing_builds_expected_pass_names() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("tonemap", |b| {
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        AntiAliasingFeature::new().build(&mut graph, &world);

        let names = acacia_render::debug::pass_names(&graph);
        assert!(names.contains(&"anti_aliasing"));
        assert!(!names.contains(&"anti_aliasing_resolve"));
    }

    #[test]
    fn anti_aliasing_passes_survive_when_ldr_is_consumed() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("tonemap", |b| {
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        AntiAliasingFeature::new().build(&mut graph, &world);
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("composite", |b| {
            b.read("anti_aliased_ldr");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        let aa = names
            .iter()
            .position(|&name| name == "anti_aliasing")
            .unwrap();
        let composite = names.iter().position(|&name| name == "composite").unwrap();

        assert!(aa < composite);
    }

    #[test]
    fn anti_aliasing_gpu_param_layout_is_uniform_aligned() {
        assert_eq!(std::mem::size_of::<AntiAliasingParamsGpu>(), 16);
    }
}
