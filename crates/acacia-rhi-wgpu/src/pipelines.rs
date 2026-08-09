use std::{num::NonZeroU32, sync::Arc};

use acacia_rhi::{
    validation::{validate_compute_workgroup, validate_pipeline_layouts, validate_render_pipeline},
    BlendFactor, BlendOperation, ComputePipelineDescriptor, ComputePipelineHandle, Face, FrontFace,
    IndexFormat, PrimitiveTopology, RenderPipelineDescriptor, RenderPipelineHandle, RhiError,
    RhiResult, ShaderStage, StencilOperation, VertexFormat, VertexStepMode,
};

use crate::{
    descriptor_map::compare_function,
    device::{
        NativeComputePipeline, NativePipelineLayoutMetadata, NativeRenderPipeline, NativeShader,
        WgpuDevice,
    },
    formats::texture_format,
    pipeline_bindings::validate_shader_bindings,
    pipeline_shader::{prepare_shader_stage, validate_immediate_size, PreparedShaderStage},
};

impl WgpuDevice {
    pub(crate) fn create_render_pipeline_impl(
        &self,
        descriptor: &RenderPipelineDescriptor,
    ) -> RhiResult<RenderPipelineHandle> {
        self.check_lost()?;
        let layouts: RhiResult<Vec<_>> = descriptor
            .bind_group_layouts
            .iter()
            .map(|handle| self.bind_group_layouts.lock().get_cloned(*handle))
            .collect();
        let layouts = layouts?;
        let layout_refs: Vec<_> = layouts.iter().map(|layout| Some(&layout.value)).collect();
        let layout_descriptors: Vec<_> = layouts
            .iter()
            .map(|layout| layout.descriptor.as_ref())
            .collect();
        validate_pipeline_layouts(
            "render pipeline",
            &layout_descriptors,
            &self.info.capabilities,
        )?;
        validate_render_pipeline(descriptor, &self.info.capabilities)?;
        let vertex_shader = self.shaders.lock().get_cloned(descriptor.vertex.shader)?;
        let vertex_stage = prepare_shader_stage(
            "render pipeline",
            &vertex_shader.metadata,
            descriptor.vertex.entry_point,
            ShaderStage::Vertex,
            &descriptor.vertex.constants,
        )?;
        let fragment = descriptor
            .fragment
            .as_ref()
            .map(|fragment| {
                let shader = self.shaders.lock().get_cloned(fragment.shader)?;
                let stage = prepare_shader_stage(
                    "render pipeline",
                    &shader.metadata,
                    fragment.entry_point,
                    ShaderStage::Fragment,
                    &fragment.constants,
                )?;
                let targets = fragment
                    .targets
                    .iter()
                    .map(|target| {
                        target.map(|target| wgpu::ColorTargetState {
                            format: texture_format(target.format),
                            blend: target.blend.map(|blend| wgpu::BlendState {
                                color: wgpu::BlendComponent {
                                    src_factor: blend_factor(blend.color.src_factor),
                                    dst_factor: blend_factor(blend.color.dst_factor),
                                    operation: blend_operation(blend.color.operation),
                                },
                                alpha: wgpu::BlendComponent {
                                    src_factor: blend_factor(blend.alpha.src_factor),
                                    dst_factor: blend_factor(blend.alpha.dst_factor),
                                    operation: blend_operation(blend.alpha.operation),
                                },
                            }),
                            write_mask: color_writes(target.write_mask),
                        })
                    })
                    .collect();
                Ok::<_, RhiError>(PreparedFragment {
                    shader,
                    stage,
                    targets,
                })
            })
            .transpose()?;
        let binding_requirements = match &fragment {
            Some(fragment) => validate_shader_bindings(
                "render pipeline",
                &layout_descriptors,
                &[
                    (&vertex_stage, ShaderStage::Vertex),
                    (&fragment.stage, ShaderStage::Fragment),
                ],
            )?,
            None => validate_shader_bindings(
                "render pipeline",
                &layout_descriptors,
                &[(&vertex_stage, ShaderStage::Vertex)],
            )?,
        };
        let immediate_size = match &fragment {
            Some(fragment) => validate_immediate_size(
                "render pipeline",
                descriptor.immediate_data_size,
                &self.info.capabilities,
                &[
                    (&vertex_shader.metadata, ShaderStage::Vertex),
                    (&fragment.shader.metadata, ShaderStage::Fragment),
                ],
            )?,
            None => validate_immediate_size(
                "render pipeline",
                descriptor.immediate_data_size,
                &self.info.capabilities,
                &[(&vertex_shader.metadata, ShaderStage::Vertex)],
            )?,
        };
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: descriptor.label.as_deref(),
                bind_group_layouts: &layout_refs,
                immediate_size,
            });
        let vertex_attributes: Vec<Vec<_>> = descriptor
            .vertex
            .buffers
            .iter()
            .map(|buffer| {
                buffer
                    .attributes
                    .iter()
                    .map(|attribute| wgpu::VertexAttribute {
                        format: vertex_format(attribute.format),
                        offset: attribute.offset,
                        shader_location: attribute.shader_location,
                    })
                    .collect()
            })
            .collect();
        let vertex_buffers: Vec<_> = descriptor
            .vertex
            .buffers
            .iter()
            .zip(&vertex_attributes)
            .map(|(buffer, attributes)| wgpu::VertexBufferLayout {
                array_stride: buffer.array_stride,
                step_mode: vertex_step_mode(buffer.step_mode),
                attributes,
            })
            .collect();
        let vertex_constants = vertex_stage.constants();
        let fragment_constants = fragment
            .as_ref()
            .map(|prepared| prepared.stage.constants())
            .unwrap_or_default();
        let fragment_state = fragment.as_ref().map(|prepared| wgpu::FragmentState {
            module: &prepared.shader.value,
            entry_point: Some(prepared.stage.entry_point.as_str()),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &fragment_constants,
                zero_initialize_workgroup_memory: true,
            },
            targets: &prepared.targets,
        });
        let value = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: descriptor.label.as_deref(),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &vertex_shader.value,
                    entry_point: Some(vertex_stage.entry_point.as_str()),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &vertex_constants,
                        zero_initialize_workgroup_memory: true,
                    },
                    buffers: &vertex_buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: primitive_topology(descriptor.primitive.topology),
                    strip_index_format: descriptor.primitive.strip_index_format.map(index_format),
                    front_face: front_face(descriptor.primitive.front_face),
                    cull_mode: descriptor.primitive.cull_mode.map(face),
                    unclipped_depth: descriptor.primitive.unclipped_depth,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: descriptor
                    .depth_stencil
                    .map(|depth| wgpu::DepthStencilState {
                        format: texture_format(depth.format),
                        depth_write_enabled: depth.depth_write_enabled,
                        depth_compare: depth.depth_compare.map(compare_function),
                        stencil: wgpu::StencilState {
                            front: stencil_face(depth.stencil.front),
                            back: stencil_face(depth.stencil.back),
                            read_mask: depth.stencil.read_mask,
                            write_mask: depth.stencil.write_mask,
                        },
                        bias: wgpu::DepthBiasState {
                            constant: depth.bias.constant,
                            slope_scale: depth.bias.slope_scale,
                            clamp: depth.bias.clamp,
                        },
                    }),
                multisample: wgpu::MultisampleState {
                    count: descriptor.multisample.count,
                    mask: descriptor.multisample.mask,
                    alpha_to_coverage_enabled: descriptor.multisample.alpha_to_coverage_enabled,
                },
                fragment: fragment_state,
                multiview_mask: descriptor.multiview_mask.and_then(NonZeroU32::new),
                cache: None,
            });
        Ok(self.render_pipelines.lock().insert(NativeRenderPipeline {
            value,
            descriptor: Arc::new(descriptor.clone()),
            layout: NativePipelineLayoutMetadata {
                bind_group_layouts: descriptor.bind_group_layouts.clone(),
                binding_requirements: Arc::from(binding_requirements),
                immediate_size,
            },
        }))
    }

    pub(crate) fn create_compute_pipeline_impl(
        &self,
        descriptor: &ComputePipelineDescriptor,
    ) -> RhiResult<ComputePipelineHandle> {
        self.check_lost()?;
        let layouts: RhiResult<Vec<_>> = descriptor
            .bind_group_layouts
            .iter()
            .map(|handle| self.bind_group_layouts.lock().get_cloned(*handle))
            .collect();
        let layouts = layouts?;
        let layout_refs: Vec<_> = layouts.iter().map(|layout| Some(&layout.value)).collect();
        let layout_descriptors: Vec<_> = layouts
            .iter()
            .map(|layout| layout.descriptor.as_ref())
            .collect();
        validate_pipeline_layouts(
            "compute pipeline",
            &layout_descriptors,
            &self.info.capabilities,
        )?;
        let shader = self.shaders.lock().get_cloned(descriptor.shader)?;
        let stage = prepare_shader_stage(
            "compute pipeline",
            &shader.metadata,
            descriptor.entry_point,
            ShaderStage::Compute,
            &descriptor.constants,
        )?;
        validate_compute_workgroup(
            stage.interface.workgroup_size,
            stage.interface.workgroup_memory_size,
            &self.info.capabilities,
        )?;
        let binding_requirements = validate_shader_bindings(
            "compute pipeline",
            &layout_descriptors,
            &[(&stage, ShaderStage::Compute)],
        )?;
        let immediate_size = validate_immediate_size(
            "compute pipeline",
            descriptor.immediate_data_size,
            &self.info.capabilities,
            &[(&shader.metadata, ShaderStage::Compute)],
        )?;
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: descriptor.label.as_deref(),
                bind_group_layouts: &layout_refs,
                immediate_size,
            });
        let constants = stage.constants();
        let value = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: descriptor.label.as_deref(),
                layout: Some(&layout),
                module: &shader.value,
                entry_point: Some(stage.entry_point.as_str()),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    zero_initialize_workgroup_memory: true,
                },
                cache: None,
            });
        Ok(self.compute_pipelines.lock().insert(NativeComputePipeline {
            value,
            descriptor: Arc::new(descriptor.clone()),
            layout: NativePipelineLayoutMetadata {
                bind_group_layouts: descriptor.bind_group_layouts.clone(),
                binding_requirements: Arc::from(binding_requirements),
                immediate_size,
            },
        }))
    }
}

struct PreparedFragment {
    shader: NativeShader,
    stage: PreparedShaderStage,
    targets: Vec<Option<wgpu::ColorTargetState>>,
}

fn primitive_topology(value: PrimitiveTopology) -> wgpu::PrimitiveTopology {
    match value {
        PrimitiveTopology::PointList => wgpu::PrimitiveTopology::PointList,
        PrimitiveTopology::LineList => wgpu::PrimitiveTopology::LineList,
        PrimitiveTopology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
        PrimitiveTopology::TriangleList => wgpu::PrimitiveTopology::TriangleList,
        PrimitiveTopology::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
    }
}
fn front_face(value: FrontFace) -> wgpu::FrontFace {
    match value {
        FrontFace::Ccw => wgpu::FrontFace::Ccw,
        FrontFace::Cw => wgpu::FrontFace::Cw,
    }
}
fn face(value: Face) -> wgpu::Face {
    match value {
        Face::Front => wgpu::Face::Front,
        Face::Back => wgpu::Face::Back,
    }
}
pub(crate) fn index_format(value: IndexFormat) -> wgpu::IndexFormat {
    match value {
        IndexFormat::Uint16 => wgpu::IndexFormat::Uint16,
        IndexFormat::Uint32 => wgpu::IndexFormat::Uint32,
    }
}
fn vertex_step_mode(value: VertexStepMode) -> wgpu::VertexStepMode {
    match value {
        VertexStepMode::Vertex => wgpu::VertexStepMode::Vertex,
        VertexStepMode::Instance => wgpu::VertexStepMode::Instance,
    }
}
pub(crate) fn vertex_format(value: VertexFormat) -> wgpu::VertexFormat {
    match value {
        VertexFormat::Uint8x2 => wgpu::VertexFormat::Uint8x2,
        VertexFormat::Uint8x4 => wgpu::VertexFormat::Uint8x4,
        VertexFormat::Sint8x2 => wgpu::VertexFormat::Sint8x2,
        VertexFormat::Sint8x4 => wgpu::VertexFormat::Sint8x4,
        VertexFormat::Unorm8x2 => wgpu::VertexFormat::Unorm8x2,
        VertexFormat::Unorm8x4 => wgpu::VertexFormat::Unorm8x4,
        VertexFormat::Snorm8x2 => wgpu::VertexFormat::Snorm8x2,
        VertexFormat::Snorm8x4 => wgpu::VertexFormat::Snorm8x4,
        VertexFormat::Uint16x2 => wgpu::VertexFormat::Uint16x2,
        VertexFormat::Uint16x4 => wgpu::VertexFormat::Uint16x4,
        VertexFormat::Sint16x2 => wgpu::VertexFormat::Sint16x2,
        VertexFormat::Sint16x4 => wgpu::VertexFormat::Sint16x4,
        VertexFormat::Unorm16x2 => wgpu::VertexFormat::Unorm16x2,
        VertexFormat::Unorm16x4 => wgpu::VertexFormat::Unorm16x4,
        VertexFormat::Snorm16x2 => wgpu::VertexFormat::Snorm16x2,
        VertexFormat::Snorm16x4 => wgpu::VertexFormat::Snorm16x4,
        VertexFormat::Float16x2 => wgpu::VertexFormat::Float16x2,
        VertexFormat::Float16x4 => wgpu::VertexFormat::Float16x4,
        VertexFormat::Float32 => wgpu::VertexFormat::Float32,
        VertexFormat::Float32x2 => wgpu::VertexFormat::Float32x2,
        VertexFormat::Float32x3 => wgpu::VertexFormat::Float32x3,
        VertexFormat::Float32x4 => wgpu::VertexFormat::Float32x4,
        VertexFormat::Uint32 => wgpu::VertexFormat::Uint32,
        VertexFormat::Uint32x2 => wgpu::VertexFormat::Uint32x2,
        VertexFormat::Uint32x3 => wgpu::VertexFormat::Uint32x3,
        VertexFormat::Uint32x4 => wgpu::VertexFormat::Uint32x4,
        VertexFormat::Sint32 => wgpu::VertexFormat::Sint32,
        VertexFormat::Sint32x2 => wgpu::VertexFormat::Sint32x2,
        VertexFormat::Sint32x3 => wgpu::VertexFormat::Sint32x3,
        VertexFormat::Sint32x4 => wgpu::VertexFormat::Sint32x4,
    }
}
fn blend_factor(value: BlendFactor) -> wgpu::BlendFactor {
    match value {
        BlendFactor::Zero => wgpu::BlendFactor::Zero,
        BlendFactor::One => wgpu::BlendFactor::One,
        BlendFactor::Src => wgpu::BlendFactor::Src,
        BlendFactor::OneMinusSrc => wgpu::BlendFactor::OneMinusSrc,
        BlendFactor::SrcAlpha => wgpu::BlendFactor::SrcAlpha,
        BlendFactor::OneMinusSrcAlpha => wgpu::BlendFactor::OneMinusSrcAlpha,
        BlendFactor::Dst => wgpu::BlendFactor::Dst,
        BlendFactor::OneMinusDst => wgpu::BlendFactor::OneMinusDst,
        BlendFactor::DstAlpha => wgpu::BlendFactor::DstAlpha,
        BlendFactor::OneMinusDstAlpha => wgpu::BlendFactor::OneMinusDstAlpha,
        BlendFactor::SrcAlphaSaturated => wgpu::BlendFactor::SrcAlphaSaturated,
        BlendFactor::Constant => wgpu::BlendFactor::Constant,
        BlendFactor::OneMinusConstant => wgpu::BlendFactor::OneMinusConstant,
        BlendFactor::Src1 => wgpu::BlendFactor::Src1,
        BlendFactor::OneMinusSrc1 => wgpu::BlendFactor::OneMinusSrc1,
        BlendFactor::Src1Alpha => wgpu::BlendFactor::Src1Alpha,
        BlendFactor::OneMinusSrc1Alpha => wgpu::BlendFactor::OneMinusSrc1Alpha,
    }
}
fn blend_operation(value: BlendOperation) -> wgpu::BlendOperation {
    match value {
        BlendOperation::Add => wgpu::BlendOperation::Add,
        BlendOperation::Subtract => wgpu::BlendOperation::Subtract,
        BlendOperation::ReverseSubtract => wgpu::BlendOperation::ReverseSubtract,
        BlendOperation::Min => wgpu::BlendOperation::Min,
        BlendOperation::Max => wgpu::BlendOperation::Max,
    }
}
fn color_writes(value: acacia_rhi::ColorWrites) -> wgpu::ColorWrites {
    let mut result = wgpu::ColorWrites::empty();
    if value.contains(acacia_rhi::ColorWrites::RED) {
        result |= wgpu::ColorWrites::RED;
    }
    if value.contains(acacia_rhi::ColorWrites::GREEN) {
        result |= wgpu::ColorWrites::GREEN;
    }
    if value.contains(acacia_rhi::ColorWrites::BLUE) {
        result |= wgpu::ColorWrites::BLUE;
    }
    if value.contains(acacia_rhi::ColorWrites::ALPHA) {
        result |= wgpu::ColorWrites::ALPHA;
    }
    result
}
fn stencil_face(value: acacia_rhi::StencilFaceState) -> wgpu::StencilFaceState {
    wgpu::StencilFaceState {
        compare: compare_function(value.compare),
        fail_op: stencil_operation(value.fail_op),
        depth_fail_op: stencil_operation(value.depth_fail_op),
        pass_op: stencil_operation(value.pass_op),
    }
}
fn stencil_operation(value: StencilOperation) -> wgpu::StencilOperation {
    match value {
        StencilOperation::Keep => wgpu::StencilOperation::Keep,
        StencilOperation::Zero => wgpu::StencilOperation::Zero,
        StencilOperation::Replace => wgpu::StencilOperation::Replace,
        StencilOperation::Invert => wgpu::StencilOperation::Invert,
        StencilOperation::IncrementClamp => wgpu::StencilOperation::IncrementClamp,
        StencilOperation::DecrementClamp => wgpu::StencilOperation::DecrementClamp,
        StencilOperation::IncrementWrap => wgpu::StencilOperation::IncrementWrap,
        StencilOperation::DecrementWrap => wgpu::StencilOperation::DecrementWrap,
    }
}
