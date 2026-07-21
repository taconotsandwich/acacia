use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;

pub struct UiPipelineRes {
    pub target_format: wgpu::TextureFormat,
    pub depth_format: wgpu::TextureFormat,
    pub view_matrix_stride: u32,
    pub rect_pipeline: wgpu::RenderPipeline,
    pub text_pipeline: wgpu::RenderPipeline,
    pub shadow_pipeline: wgpu::RenderPipeline,
    pub image_pipeline: wgpu::RenderPipeline,
    pub rect_depth_pipeline: wgpu::RenderPipeline,
    pub text_depth_pipeline: wgpu::RenderPipeline,
    pub shadow_depth_pipeline: wgpu::RenderPipeline,
    pub image_depth_pipeline: wgpu::RenderPipeline,
    pub rect_depth_always_pipeline: wgpu::RenderPipeline,
    pub text_depth_always_pipeline: wgpu::RenderPipeline,
    pub shadow_depth_always_pipeline: wgpu::RenderPipeline,
    pub image_depth_always_pipeline: wgpu::RenderPipeline,
    pub view_bg_layout: wgpu::BindGroupLayout,
    pub text_bg_layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
}

impl Resource for UiPipelineRes {}

fn align_to(value: u64, alignment: u64) -> u64 {
    if alignment <= 1 {
        value
    } else {
        value.div_ceil(alignment) * alignment
    }
}

fn depth_state(
    format: wgpu::TextureFormat,
    depth_compare: wgpu::CompareFunction,
) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format,
        depth_write_enabled: Some(false),
        depth_compare: Some(depth_compare),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

fn create_ui_pipeline(
    device: &wgpu::Device,
    label: &'static str,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    target_format: wgpu::TextureFormat,
    depth_state: Option<wgpu::DepthStencilState>,
) -> wgpu::RenderPipeline {
    let fragment_constants = target_color_constants(target_format);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &fragment_constants,
                ..Default::default()
            },
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: depth_state,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn target_color_constants(color_format: wgpu::TextureFormat) -> [(&'static str, f64); 1] {
    [(
        "TARGET_NEEDS_SRGB_ENCODE",
        if color_format.is_srgb() { 0.0 } else { 1.0 },
    )]
}

impl UiPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        target_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let view_matrix_stride = align_to(
            64,
            u64::from(gpu.limits().min_uniform_buffer_offset_alignment),
        ) as u32;

        let view_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("ui_view_bg"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: true,
                                min_binding_size: wgpu::BufferSize::new(64),
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });

        let text_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("ui_text_bg"),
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

        let rect_shader_src = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_rect.wgsl"));
        let text_shader_src = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_text.wgsl"));
        let shadow_shader_src =
            include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_shadow.wgsl"));
        let image_shader_src = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_image.wgsl"));

        let rect_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("ui_rect_shader"),
                source: wgpu::ShaderSource::Wgsl(rect_shader_src.into()),
            });
        let text_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("ui_text_shader"),
                source: wgpu::ShaderSource::Wgsl(text_shader_src.into()),
            });
        let shadow_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("ui_shadow_shader"),
                source: wgpu::ShaderSource::Wgsl(shadow_shader_src.into()),
            });
        let image_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("ui_image_shader"),
                source: wgpu::ShaderSource::Wgsl(image_shader_src.into()),
            });

        let rect_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("ui_rect_pipeline"),
                    bind_group_layouts: &[Some(&view_bg_layout)],
                    immediate_size: 0,
                });
        let shadow_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("ui_shadow_pipeline"),
                    bind_group_layouts: &[Some(&view_bg_layout)],
                    immediate_size: 0,
                });
        let text_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("ui_text_pipeline"),
                    bind_group_layouts: &[Some(&view_bg_layout), Some(&text_bg_layout)],
                    immediate_size: 0,
                });

        let rect_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_rect",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            None,
        );
        let rect_depth_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_rect_depth",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::LessEqual)),
        );
        let rect_depth_always_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_rect_depth_always",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::Always)),
        );
        let text_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_text",
            &text_pipeline_layout,
            &text_module,
            target_format,
            None,
        );
        let text_depth_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_text_depth",
            &text_pipeline_layout,
            &text_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::LessEqual)),
        );
        let text_depth_always_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_text_depth_always",
            &text_pipeline_layout,
            &text_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::Always)),
        );
        let shadow_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_shadow",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            None,
        );
        let shadow_depth_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_shadow_depth",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::LessEqual)),
        );
        let shadow_depth_always_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_shadow_depth_always",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::Always)),
        );

        let image_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("ui_image_pipeline"),
                    bind_group_layouts: &[Some(&view_bg_layout), Some(&text_bg_layout)],
                    immediate_size: 0,
                });

        let image_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_image",
            &image_pipeline_layout,
            &image_module,
            target_format,
            None,
        );
        let image_depth_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_image_depth",
            &image_pipeline_layout,
            &image_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::LessEqual)),
        );
        let image_depth_always_pipeline = create_ui_pipeline(
            gpu.device(),
            "ui_image_depth_always",
            &image_pipeline_layout,
            &image_module,
            target_format,
            Some(depth_state(depth_format, wgpu::CompareFunction::Always)),
        );

        let sampler = gpu.device().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui_atlas_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            target_format,
            depth_format,
            view_matrix_stride,
            rect_pipeline,
            text_pipeline,
            shadow_pipeline,
            image_pipeline,
            rect_depth_pipeline,
            text_depth_pipeline,
            shadow_depth_pipeline,
            image_depth_pipeline,
            rect_depth_always_pipeline,
            text_depth_always_pipeline,
            shadow_depth_always_pipeline,
            image_depth_always_pipeline,
            view_bg_layout,
            text_bg_layout,
            sampler,
        }
    }
}
