use std::collections::BTreeSet;

use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use crate::instance::UiCompositeUniform;

pub struct UiPipelineRes {
    pub target_format: acacia_gpu::api::TextureFormat,
    pub depth_format: acacia_gpu::api::TextureFormat,
    pub view_matrix_stride: u32,
    pub rect_pipeline: acacia_gpu::api::RenderPipeline,
    pub text_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_pipeline: acacia_gpu::api::RenderPipeline,
    pub image_pipeline: acacia_gpu::api::RenderPipeline,
    /// The authored-gradient pipeline. It shares the image pipeline's two
    /// layouts -- a view plus a sampled texture -- because a gradient is also
    /// a quad sampling a texture; only the instance it reads and the way it
    /// finds a texel differ, and both live in the shader.
    pub gradient_pipeline: acacia_gpu::api::RenderPipeline,
    pub rect_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub text_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub image_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub gradient_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub rect_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub text_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub image_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub gradient_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    /// Puts an isolated layer's surface back where the layer sat. The one
    /// pipeline that reads a graph resource rather than a UI buffer.
    pub composite_pipeline: acacia_gpu::api::RenderPipeline,
    /// Writes transparent black over a layer surface before the layer draws
    /// into it, which is the clear a graph attachment does not give it.
    pub layer_clear_pipeline: acacia_gpu::api::RenderPipeline,
    /// One half of the separable blur a filtered layer is put through before
    /// it is composited, over the same group the composite uses.
    pub blur_pipeline: acacia_gpu::api::RenderPipeline,
    pub view_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub text_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// The uniform, the surface and its sampler, in one group: a composite
    /// binds a texture the render graph owns, so its group is built per draw
    /// and there is nothing to gain from splitting it.
    pub composite_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// The spacing between two composites in the uniform buffer, which is the
    /// device's uniform offset alignment rather than the struct's own size.
    pub composite_stride: u32,
    pub sampler: acacia_gpu::api::Sampler,
    /// The nearest-texel sampler `image-rendering: pixelated` binds. It shares
    /// `text_bg_layout` with the linear one -- a filtering sampler binding
    /// accepts a nearest sampler -- so choosing between them costs a bind
    /// group, never a pipeline or a layout.
    pub sampler_pixelated: acacia_gpu::api::Sampler,
}

impl Resource for UiPipelineRes {}

/// The size of one [`UiCompositeUniform`], which the composite bind group
/// layout states as its minimum binding size.
const COMPOSITE_UNIFORM_SIZE: u64 = std::mem::size_of::<UiCompositeUniform>() as u64;

fn align_to(value: u64, alignment: u64) -> u64 {
    if alignment <= 1 {
        value
    } else {
        value.div_ceil(alignment) * alignment
    }
}

fn depth_state(
    format: acacia_gpu::api::TextureFormat,
    depth_compare: acacia_gpu::api::CompareFunction,
) -> acacia_gpu::api::DepthStencilState {
    acacia_gpu::api::DepthStencilState {
        format,
        depth_write_enabled: Some(false),
        depth_compare: Some(depth_compare),
        stencil: acacia_gpu::api::StencilState::default(),
        bias: acacia_gpu::api::DepthBiasState::default(),
    }
}

/// The full-quad pipelines: a composite and the clear that precedes it.
///
/// They differ from the instanced UI pipelines in the two ways that matter
/// here -- they name their own entry points, and they choose their own blend --
/// so they are built from their own descriptor rather than through
/// [`create_ui_pipeline`].
fn create_composite_pipeline(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &acacia_gpu::api::PipelineLayout,
    module: &acacia_gpu::api::ShaderModule,
    (vertex_entry, fragment_entry): (&'static str, &'static str),
    target_format: acacia_gpu::api::TextureFormat,
    blend: Option<acacia_gpu::api::BlendState>,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: acacia_gpu::api::VertexState {
            module,
            entry_point: Some(vertex_entry),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module,
            entry_point: Some(fragment_entry),
            targets: &[Some(acacia_gpu::api::ColorTargetState {
                format: target_format,
                blend,
                write_mask: acacia_gpu::api::ColorWrites::ALL,
            })],
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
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

fn create_ui_pipeline(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &acacia_gpu::api::PipelineLayout,
    module: &acacia_gpu::api::ShaderModule,
    target_format: acacia_gpu::api::TextureFormat,
    depth_state: Option<acacia_gpu::api::DepthStencilState>,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: acacia_gpu::api::VertexState {
            module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module,
            entry_point: Some("fs_main"),
            targets: &[Some(acacia_gpu::api::ColorTargetState {
                format: target_format,
                blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                write_mask: acacia_gpu::api::ColorWrites::ALL,
            })],
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        }),
        primitive: acacia_gpu::api::PrimitiveState {
            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: depth_state,
        multisample: acacia_gpu::api::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl UiPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        target_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
    ) -> Result<Self, ShaderError> {
        let view_matrix_stride = align_to(
            64,
            u64::from(gpu.limits().min_uniform_buffer_offset_alignment),
        ) as u32;

        let view_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("ui_view_bg"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: true,
                            min_binding_size: acacia_gpu::api::BufferSize::new(64),
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX
                            | acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })?;

        let text_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("ui_text_bg"),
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

        let rect_package = fixed_package(shaders, "ui_rect", target_format)?;
        let text_package = fixed_package(shaders, "ui_text", target_format)?;
        let shadow_package = fixed_package(shaders, "ui_shadow", target_format)?;
        let image_package = fixed_package(shaders, "ui_image", target_format)?;
        let gradient_package = fixed_package(shaders, "ui_gradient", target_format)?;
        let rect_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_rect_shader"),
            package: &rect_package,
        })?;
        let text_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_text_shader"),
            package: &text_package,
        })?;
        let shadow_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_shadow_shader"),
            package: &shadow_package,
        })?;
        let image_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_image_shader"),
            package: &image_package,
        })?;
        let gradient_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("ui_gradient_shader"),
                package: &gradient_package,
            })?;

        let rect_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("ui_rect_pipeline"),
                bind_group_layouts: &[Some(&view_bg_layout)],
                immediate_size: 0,
            })?;
        let shadow_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("ui_shadow_pipeline"),
                bind_group_layouts: &[Some(&view_bg_layout)],
                immediate_size: 0,
            })?;
        let text_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("ui_text_pipeline"),
                bind_group_layouts: &[Some(&view_bg_layout), Some(&text_bg_layout)],
                immediate_size: 0,
            })?;

        let rect_pipeline = create_ui_pipeline(
            gpu,
            "ui_rect",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            None,
        )?;
        let rect_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_rect_depth",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::LessEqual,
            )),
        )?;
        let rect_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_rect_depth_always",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::Always,
            )),
        )?;
        let text_pipeline = create_ui_pipeline(
            gpu,
            "ui_text",
            &text_pipeline_layout,
            &text_module,
            target_format,
            None,
        )?;
        let text_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_text_depth",
            &text_pipeline_layout,
            &text_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::LessEqual,
            )),
        )?;
        let text_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_text_depth_always",
            &text_pipeline_layout,
            &text_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::Always,
            )),
        )?;
        let shadow_pipeline = create_ui_pipeline(
            gpu,
            "ui_shadow",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            None,
        )?;
        let shadow_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_shadow_depth",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::LessEqual,
            )),
        )?;
        let shadow_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_shadow_depth_always",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::Always,
            )),
        )?;

        let image_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("ui_image_pipeline"),
                bind_group_layouts: &[Some(&view_bg_layout), Some(&text_bg_layout)],
                immediate_size: 0,
            })?;

        let image_pipeline = create_ui_pipeline(
            gpu,
            "ui_image",
            &image_pipeline_layout,
            &image_module,
            target_format,
            None,
        )?;
        let image_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_image_depth",
            &image_pipeline_layout,
            &image_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::LessEqual,
            )),
        )?;
        let image_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_image_depth_always",
            &image_pipeline_layout,
            &image_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::Always,
            )),
        )?;

        let gradient_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("ui_gradient_pipeline"),
                bind_group_layouts: &[Some(&view_bg_layout), Some(&text_bg_layout)],
                immediate_size: 0,
            })?;

        let gradient_pipeline = create_ui_pipeline(
            gpu,
            "ui_gradient",
            &gradient_pipeline_layout,
            &gradient_module,
            target_format,
            None,
        )?;
        let gradient_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_gradient_depth",
            &gradient_pipeline_layout,
            &gradient_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::LessEqual,
            )),
        )?;
        let gradient_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_gradient_depth_always",
            &gradient_pipeline_layout,
            &gradient_module,
            target_format,
            Some(depth_state(
                depth_format,
                acacia_gpu::api::CompareFunction::Always,
            )),
        )?;
        let composite_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("ui_composite_bg"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX
                            .union(acacia_gpu::api::ShaderStages::FRAGMENT),
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: acacia_gpu::api::BufferSize::new(
                                COMPOSITE_UNIFORM_SIZE,
                            ),
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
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
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 3,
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
                ],
            })?;

        let composite_package = plain_package(shaders, "ui_composite")?;
        let composite_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("ui_composite_shader"),
                package: &composite_package,
            })?;
        let composite_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("ui_composite_pipeline"),
                bind_group_layouts: &[Some(&composite_bg_layout)],
                immediate_size: 0,
            })?;
        let layer_clear_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("ui_layer_clear_pipeline"),
                bind_group_layouts: &[],
                immediate_size: 0,
            })?;
        // A layer's batches blend onto a transparent surface, which leaves
        // colour already multiplied through by its own alpha, so the composite
        // is a premultiplied OVER rather than the straight-alpha blend every
        // other UI pipeline uses.
        let composite_pipeline = create_composite_pipeline(
            gpu,
            "ui_composite",
            &composite_pipeline_layout,
            &composite_module,
            ("vs_main", "fs_main"),
            target_format,
            Some(acacia_gpu::api::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        )?;
        let layer_clear_pipeline = create_composite_pipeline(
            gpu,
            "ui_layer_clear",
            &layer_clear_pipeline_layout,
            &composite_module,
            ("vs_clear", "fs_clear"),
            target_format,
            None,
        )?;
        // A blur step writes every pixel of the surface it is given, so it
        // replaces what is there rather than blending into it.
        let blur_pipeline = create_composite_pipeline(
            gpu,
            "ui_layer_blur",
            &composite_pipeline_layout,
            &composite_module,
            ("vs_blur", "fs_blur"),
            target_format,
            None,
        )?;

        let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("ui_atlas_sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Linear,
            min_filter: acacia_gpu::api::FilterMode::Linear,
            ..Default::default()
        })?;
        let sampler_pixelated = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("ui_pixelated_sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Nearest,
            min_filter: acacia_gpu::api::FilterMode::Nearest,
            ..Default::default()
        })?;

        Ok(Self {
            target_format,
            depth_format,
            view_matrix_stride,
            rect_pipeline,
            text_pipeline,
            shadow_pipeline,
            image_pipeline,
            gradient_pipeline,
            rect_depth_pipeline,
            text_depth_pipeline,
            shadow_depth_pipeline,
            image_depth_pipeline,
            gradient_depth_pipeline,
            rect_depth_always_pipeline,
            text_depth_always_pipeline,
            shadow_depth_always_pipeline,
            image_depth_always_pipeline,
            gradient_depth_always_pipeline,
            composite_pipeline,
            blur_pipeline,
            layer_clear_pipeline,
            view_bg_layout,
            text_bg_layout,
            composite_bg_layout,
            composite_stride: align_to(
                COMPOSITE_UNIFORM_SIZE,
                u64::from(gpu.limits().min_uniform_buffer_offset_alignment),
            ) as u32,
            sampler,
            sampler_pixelated,
        })
    }
}

/// A variant set with one member: nothing about it depends on the target.
fn plain_package(
    shaders: &ShaderLibrary,
    name: &str,
) -> Result<acacia_gpu::ShaderArtifactPackage, ShaderError> {
    shaders
        .package(&VariantKey::new(name, BTreeSet::new()))
        .cloned()
}

fn fixed_package(
    shaders: &ShaderLibrary,
    name: &str,
    target_format: acacia_gpu::api::TextureFormat,
) -> Result<acacia_gpu::ShaderArtifactPackage, ShaderError> {
    let defines = if target_format.is_srgb() {
        BTreeSet::new()
    } else {
        ["TARGET_NEEDS_SRGB_ENCODE".to_string()]
            .into_iter()
            .collect()
    };
    shaders.package(&VariantKey::new(name, defines)).cloned()
}
