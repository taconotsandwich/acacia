//! Fullscreen pass pipelines shared by the tonemap and composite features.

use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

/// ECS resource holding fullscreen pass pipelines (tonemap + composite).
pub struct FullscreenPipelineRes {
    pub tonemap_pipeline: acacia_gpu::api::RenderPipeline,
    pub tonemap_pipeline_bgra_srgb: acacia_gpu::api::RenderPipeline,
    pub tonemap_pipeline_rgba_unorm: acacia_gpu::api::RenderPipeline,
    pub tonemap_pipeline_bgra_unorm: acacia_gpu::api::RenderPipeline,
    pub tonemap_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub composite_pipeline: acacia_gpu::api::RenderPipeline,
    pub composite_pipeline_bgra_srgb: acacia_gpu::api::RenderPipeline,
    pub composite_pipeline_rgba_unorm: acacia_gpu::api::RenderPipeline,
    pub composite_pipeline_bgra_unorm: acacia_gpu::api::RenderPipeline,
    pub composite_pipeline_rgba16_float: acacia_gpu::api::RenderPipeline,
    pub composite_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub sampler: acacia_gpu::api::Sampler,
}

impl Resource for FullscreenPipelineRes {}

/// Build [`FullscreenPipelineRes`] from the world's GPU device and baked shader
/// library. Every composition that carries the `acacia-post` package calls this
/// once after the GPU and shader plugins are installed, so the shared post
/// effects reach their pipelines without a 3D render path in the graph.
///
/// A world without a complete GPU context (headless tests) or with the resource
/// already present is left untouched.
pub fn install_fullscreen_pipelines(world: &mut World) {
    #[cfg(feature = "post3d")]
    crate::AtmosphereApplyPipelines::install(world);
    if world.get_resource::<FullscreenPipelineRes>().is_some() {
        return;
    }
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())
    else {
        return;
    };
    let pipelines = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        FullscreenPipelineRes::new(&gpu, &shaders).unwrap_or_else(|error| {
            panic!("post GPU initialization rejected baked shader packages: {error}")
        })
    };
    world.insert_resource(pipelines);
}

impl FullscreenPipelineRes {
    pub fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("fullscreen_sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Linear,
            min_filter: acacia_gpu::api::FilterMode::Linear,
            ..Default::default()
        })?;

        let tonemap_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("tonemap"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })?;

        let tonemap_package = crate::shader_package::library_fixed(shaders, "fullscreen_tonemap")?;
        let tonemap_shader =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("tonemap_shader"),
                package: &tonemap_package,
            })?;

        let tonemap_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("tonemap_pipeline"),
                bind_group_layouts: &[Some(&tonemap_bg_layout)],
                immediate_size: 0,
            })?;

        let tonemap_pipeline = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        )?;
        let tonemap_pipeline_bgra_srgb = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            acacia_gpu::api::TextureFormat::Bgra8UnormSrgb,
        )?;
        let tonemap_pipeline_rgba_unorm = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            acacia_gpu::api::TextureFormat::Rgba8Unorm,
        )?;
        let tonemap_pipeline_bgra_unorm = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            acacia_gpu::api::TextureFormat::Bgra8Unorm,
        )?;

        let composite_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("composite"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                ],
            })?;

        let composite_package = crate::shader_package::library_fixed(shaders, "post_composite")?;
        let composite_shader =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("composite_shader"),
                package: &composite_package,
            })?;

        let encoded_package = shaders.package(&acacia_shader::VariantKey::new(
            "post_composite",
            ["TARGET_NEEDS_SRGB_ENCODE".to_string()].into(),
        ))?;
        let encoded_shader =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("composite_encoded_shader"),
                package: encoded_package,
            })?;

        let composite_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("composite_pipeline"),
                bind_group_layouts: &[Some(&composite_bg_layout)],
                immediate_size: 0,
            })?;

        let composite_pipeline = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        )?;
        let composite_pipeline_bgra_srgb = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            acacia_gpu::api::TextureFormat::Bgra8UnormSrgb,
        )?;
        let composite_pipeline_rgba_unorm = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &encoded_shader,
            acacia_gpu::api::TextureFormat::Rgba8Unorm,
        )?;
        let composite_pipeline_bgra_unorm = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &encoded_shader,
            acacia_gpu::api::TextureFormat::Bgra8Unorm,
        )?;
        let composite_pipeline_rgba16_float = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            acacia_gpu::api::TextureFormat::Rgba16Float,
        )?;

        Ok(Self {
            tonemap_pipeline,
            tonemap_pipeline_bgra_srgb,
            tonemap_pipeline_rgba_unorm,
            tonemap_pipeline_bgra_unorm,
            tonemap_bg_layout,
            composite_pipeline,
            composite_pipeline_bgra_srgb,
            composite_pipeline_rgba_unorm,
            composite_pipeline_bgra_unorm,
            composite_pipeline_rgba16_float,
            composite_bg_layout,
            sampler,
        })
    }

    fn create_tonemap_pipeline(
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::PipelineLayout,
        shader: &acacia_gpu::api::ShaderModule,
        format: acacia_gpu::api::TextureFormat,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some("tonemap_pipeline"),
            layout: Some(layout),
            vertex: acacia_gpu::api::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(acacia_gpu::api::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                targets: &[Some(acacia_gpu::api::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: acacia_gpu::api::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: acacia_gpu::api::PrimitiveState {
                topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: acacia_gpu::api::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    fn create_composite_pipeline(
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::PipelineLayout,
        shader: &acacia_gpu::api::ShaderModule,
        format: acacia_gpu::api::TextureFormat,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some("composite_pipeline"),
            layout: Some(layout),
            vertex: acacia_gpu::api::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(acacia_gpu::api::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                targets: &[Some(acacia_gpu::api::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: acacia_gpu::api::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: acacia_gpu::api::PrimitiveState {
                topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: acacia_gpu::api::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    pub fn composite_pipeline_for(
        &self,
        format: acacia_gpu::api::TextureFormat,
    ) -> Option<&acacia_gpu::api::RenderPipeline> {
        match format {
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb => Some(&self.composite_pipeline),
            acacia_gpu::api::TextureFormat::Bgra8UnormSrgb => {
                Some(&self.composite_pipeline_bgra_srgb)
            }
            acacia_gpu::api::TextureFormat::Rgba8Unorm => Some(&self.composite_pipeline_rgba_unorm),
            acacia_gpu::api::TextureFormat::Bgra8Unorm => Some(&self.composite_pipeline_bgra_unorm),
            acacia_gpu::api::TextureFormat::Rgba16Float => {
                Some(&self.composite_pipeline_rgba16_float)
            }
            _ => None,
        }
    }

    pub fn tonemap_pipeline_for(
        &self,
        format: acacia_gpu::api::TextureFormat,
    ) -> Option<&acacia_gpu::api::RenderPipeline> {
        match format {
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb => Some(&self.tonemap_pipeline),
            acacia_gpu::api::TextureFormat::Bgra8UnormSrgb => {
                Some(&self.tonemap_pipeline_bgra_srgb)
            }
            acacia_gpu::api::TextureFormat::Rgba8Unorm => Some(&self.tonemap_pipeline_rgba_unorm),
            acacia_gpu::api::TextureFormat::Bgra8Unorm => Some(&self.tonemap_pipeline_bgra_unorm),
            _ => None,
        }
    }
}

/// Tonemap fullscreen shader, generated in Rust rather than mirrored from a
/// `.wgsl` asset. Registered as [`crate::shader_registry::FULLSCREEN_TONEMAP`].
#[cfg(feature = "shader-authoring")]
pub(crate) const TONEMAP_SHADER_SRC: &str = concat!(
            "struct FullscreenOutput {\n",
            "    @builtin(position) position: vec4<f32>,\n",
            "    @location(0) uv: vec2<f32>,\n",
            "};\n\n",
            "@vertex\n",
            "fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FullscreenOutput {\n",
            "    var out: FullscreenOutput;\n",
            "    let x = f32(i32(vertex_index & 1u) * 4 - 1);\n",
            "    let y = f32(i32(vertex_index & 2u) * 2 - 1);\n",
            "    out.position = vec4<f32>(x, y, 0.0, 1.0);\n",
            "    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);\n",
            "    return out;\n",
            "}\n\n",
            "@group(0) @binding(0) var hdr_texture: texture_2d<f32>;\n",
            "@group(0) @binding(1) var hdr_sampler: sampler;\n\n",
            "struct TonemapParams {\n",
            "    contrast: f32,\n",
            "    _padding0: f32,\n",
            "    _padding1: vec2<f32>,\n",
            "};\n\n",
            "@group(0) @binding(2) var<uniform> params: TonemapParams;\n\n",
            "fn saturate3(v: vec3<f32>) -> vec3<f32> {\n",
            "    return clamp(v, vec3<f32>(0.0), vec3<f32>(1.0));\n",
            "}\n\n",
            "fn aces_filmic(x: vec3<f32>) -> vec3<f32> {\n",
            "    let a = 2.51;\n",
            "    let b = 0.03;\n",
            "    let c = 2.43;\n",
            "    let d = 0.59;\n",
            "    let e = 0.14;\n",
            "    return saturate3((x * (a * x + b)) / (x * (c * x + d) + e));\n",
            "}\n\n",
            "fn linear_to_srgb(color: vec3<f32>) -> vec3<f32> {\n",
            "    return pow(color, vec3<f32>(1.0 / 2.2));\n",
            "}\n\n",
            "@fragment\n",
            "fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {\n",
            // `hdr` holds light the camera has already exposed.
            "    let hdr = textureSample(hdr_texture, hdr_sampler, in.uv).rgb;\n",
            "    let contrasted = max((hdr - vec3<f32>(0.5)) * params.contrast + vec3<f32>(0.5), vec3<f32>(0.0));\n",
            "    let mapped = aces_filmic(contrasted);\n",
            // The LDR target is an `*Srgb` format, so the hardware applies the
            // linear->sRGB encode on store. Emitting sRGB here too gamma-encodes
            // twice, washing every dark color toward white. Output linear.
            "    return vec4<f32>(mapped, 1.0);\n",
            "}\n",
);
