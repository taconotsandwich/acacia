use super::*;

/// ECS resource holding fullscreen pass pipelines (tonemap + composite).
pub struct FullscreenPipelineRes {
    pub tonemap_pipeline: wgpu::RenderPipeline,
    pub tonemap_pipeline_bgra_srgb: wgpu::RenderPipeline,
    pub tonemap_pipeline_rgba_unorm: wgpu::RenderPipeline,
    pub tonemap_pipeline_bgra_unorm: wgpu::RenderPipeline,
    pub tonemap_bg_layout: wgpu::BindGroupLayout,
    pub composite_pipeline: wgpu::RenderPipeline,
    pub composite_pipeline_bgra_srgb: wgpu::RenderPipeline,
    pub composite_pipeline_rgba_unorm: wgpu::RenderPipeline,
    pub composite_pipeline_bgra_unorm: wgpu::RenderPipeline,
    pub composite_pipeline_rgba16_float: wgpu::RenderPipeline,
    pub composite_bg_layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
}

impl Resource for FullscreenPipelineRes {}

impl FullscreenPipelineRes {
    pub fn new(gpu: &GpuDevice) -> Self {
        let sampler = gpu.device().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fullscreen_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let tonemap_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("tonemap"),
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
                });

        let tonemap_shader = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("tonemap_shader"),
                source: wgpu::ShaderSource::Wgsl(TONEMAP_SHADER_SRC.into()),
            });

        let tonemap_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("tonemap_pipeline"),
                    bind_group_layouts: &[Some(&tonemap_bg_layout)],
                    immediate_size: 0,
                });

        let tonemap_pipeline = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let tonemap_pipeline_bgra_srgb = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        );
        let tonemap_pipeline_rgba_unorm = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let tonemap_pipeline_bgra_unorm = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Bgra8Unorm,
        );

        let composite_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("composite"),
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
                    ],
                });

        let composite_shader = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("composite_shader"),
                source: wgpu::ShaderSource::Wgsl(
                    crate::shader_registry::POST_COMPOSITE.root_source.into(),
                ),
            });

        let composite_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("composite_pipeline"),
                    bind_group_layouts: &[Some(&composite_bg_layout)],
                    immediate_size: 0,
                });

        let composite_pipeline = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let composite_pipeline_bgra_srgb = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        );
        let composite_pipeline_rgba_unorm = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let composite_pipeline_bgra_unorm = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Bgra8Unorm,
        );
        let composite_pipeline_rgba16_float = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Rgba16Float,
        );

        Self {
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
        }
    }

    fn create_tonemap_pipeline(
        gpu: &GpuDevice,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        gpu.device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("tonemap_pipeline"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
    }

    fn create_composite_pipeline(
        gpu: &GpuDevice,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        gpu.device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("composite_pipeline"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
    }

    pub fn composite_pipeline_for(
        &self,
        format: wgpu::TextureFormat,
    ) -> Option<&wgpu::RenderPipeline> {
        match format {
            wgpu::TextureFormat::Rgba8UnormSrgb => Some(&self.composite_pipeline),
            wgpu::TextureFormat::Bgra8UnormSrgb => Some(&self.composite_pipeline_bgra_srgb),
            wgpu::TextureFormat::Rgba8Unorm => Some(&self.composite_pipeline_rgba_unorm),
            wgpu::TextureFormat::Bgra8Unorm => Some(&self.composite_pipeline_bgra_unorm),
            wgpu::TextureFormat::Rgba16Float => Some(&self.composite_pipeline_rgba16_float),
            _ => None,
        }
    }

    pub fn tonemap_pipeline_for(
        &self,
        format: wgpu::TextureFormat,
    ) -> Option<&wgpu::RenderPipeline> {
        match format {
            wgpu::TextureFormat::Rgba8UnormSrgb => Some(&self.tonemap_pipeline),
            wgpu::TextureFormat::Bgra8UnormSrgb => Some(&self.tonemap_pipeline_bgra_srgb),
            wgpu::TextureFormat::Rgba8Unorm => Some(&self.tonemap_pipeline_rgba_unorm),
            wgpu::TextureFormat::Bgra8Unorm => Some(&self.tonemap_pipeline_bgra_unorm),
            _ => None,
        }
    }
}

/// Tonemap fullscreen shader, generated in Rust rather than mirrored from a
/// `.wgsl` asset. Registered as [`crate::shader_registry::FULLSCREEN_TONEMAP`].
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
            "    exposure: f32,\n",
            "    contrast: f32,\n",
            "    _padding: vec2<f32>,\n",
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
            "    let hdr = textureSample(hdr_texture, hdr_sampler, in.uv).rgb * params.exposure;\n",
            "    let contrasted = max((hdr - vec3<f32>(0.5)) * params.contrast + vec3<f32>(0.5), vec3<f32>(0.0));\n",
            "    let mapped = aces_filmic(contrasted);\n",
            // The LDR target is an `*Srgb` format, so the hardware applies the
            // linear->sRGB encode on store. Emitting sRGB here too gamma-encodes
            // twice, washing every dark color toward white. Output linear.
            "    return vec4<f32>(mapped, 1.0);\n",
            "}\n",
);
