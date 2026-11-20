use std::{ffi::CString, sync::Arc};

use acacia_rhi::{
    RenderPipelineDescriptor, RenderPipelineHandle, RhiError, RhiResult, ShaderStage, ShaderStages,
    validation::validate_render_pipeline,
};
use ash::vk;

use super::{
    device::{VulkanDevice, lock},
    error::shader_error,
    formats::native_texture_format,
    mappings::{compare_op, sample_count},
    pipeline_mappings::{
        blend_factor, blend_operation, color_writes, cull_mode, front_face, primitive_topology,
        stencil_face, vertex_format, vertex_step_mode,
    },
    pipeline_validation::prepare_shader_stage,
    pipelines::NativeRenderPipeline,
    render_pipeline_validation::{
        validate_render_shader_interfaces, validate_vertex_format_features,
    },
    shader_reflection::NativeShaderEntry,
};

impl VulkanDevice {
    pub(super) fn create_render_pipeline_impl(
        &self,
        descriptor: &RenderPipelineDescriptor,
    ) -> RhiResult<RenderPipelineHandle> {
        validate_render_pipeline(descriptor, &self.adapter().capabilities)?;
        let (vertex_module, vertex, fragment) = {
            let shaders = lock(&self.shaders);
            let vertex_shader = shaders.get(descriptor.vertex.shader)?;
            let vertex = prepare_shader_stage(
                "render pipeline",
                &vertex_shader.entry_points,
                descriptor.vertex.entry_point,
                ShaderStage::Vertex,
                &descriptor.vertex.constants,
            )?;
            let fragment = descriptor
                .fragment
                .as_ref()
                .map(|state| {
                    let shader = shaders.get(state.shader)?;
                    let entry = prepare_shader_stage(
                        "render pipeline",
                        &shader.entry_points,
                        state.entry_point,
                        ShaderStage::Fragment,
                        &state.constants,
                    )?;
                    Ok::<_, RhiError>((shader.clone(), entry))
                })
                .transpose()?;
            (vertex_shader.clone(), vertex, fragment)
        };
        validate_render_shader_interfaces(
            descriptor,
            &vertex,
            fragment.as_ref().map(|(_, entry)| entry),
            self.owner.physical_limits(),
            self.adapter().vendor_id.unwrap_or_default(),
            self.owner.independent_blend(),
            self.owner.depth_bias_clamp(),
        )?;
        validate_vertex_format_features(descriptor, |format| self.owner.format_properties(format))?;

        let mut selected_stages = vec![(&vertex, ShaderStages::VERTEX)];
        if let Some((_, entry)) = &fragment {
            selected_stages.push((entry, ShaderStages::FRAGMENT));
        }
        let fragment_color_attachments = descriptor
            .fragment
            .iter()
            .flat_map(|fragment| &fragment.targets)
            .flatten()
            .count() as u64;
        let layout = self.create_pipeline_layout(
            "render pipeline",
            &descriptor.bind_group_layouts,
            descriptor.immediate_data_size,
            fragment_color_attachments,
            &selected_stages,
        )?;
        let vertex_name = shader_name(&vertex)?;
        let fragment_name = fragment
            .as_ref()
            .map(|(_, entry)| shader_name(entry))
            .transpose()?;
        let mut stages = vec![
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vertex_module.value)
                .name(&vertex_name),
        ];
        if let Some(((module, _), name)) = fragment.as_ref().zip(fragment_name.as_ref()) {
            stages.push(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(module.value)
                    .name(name),
            );
        }
        let (vertex_bindings, vertex_attributes) = vertex_input(descriptor);
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&vertex_bindings)
            .vertex_attribute_descriptions(&vertex_attributes);
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(primitive_topology(descriptor.primitive.topology))
            .primitive_restart_enable(descriptor.primitive.strip_index_format.is_some());
        let rasterization = rasterization_state(descriptor);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let sample_mask = [descriptor.multisample.mask as u32];
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(sample_count(descriptor.multisample.count))
            .sample_mask(&sample_mask)
            .alpha_to_coverage_enable(descriptor.multisample.alpha_to_coverage_enabled);
        let depth_stencil = pipeline_depth_stencil(descriptor);
        let blend_attachments = color_blend_attachments(descriptor, self.owner.independent_blend());
        let color_blend =
            vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
        let dynamic_states = [
            vk::DynamicState::VIEWPORT,
            vk::DynamicState::SCISSOR,
            vk::DynamicState::BLEND_CONSTANTS,
            vk::DynamicState::STENCIL_REFERENCE,
        ];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let color_formats = descriptor
            .fragment
            .as_ref()
            .map_or(Ok(Vec::new()), |fragment| {
                fragment
                    .targets
                    .iter()
                    .map(|target| {
                        target.map_or(Ok(vk::Format::UNDEFINED), |target| {
                            self.pipeline_format(target.format)
                        })
                    })
                    .collect::<RhiResult<Vec<_>>>()
            })?;
        let depth_format = descriptor
            .depth_stencil
            .filter(|state| state.format.has_depth_aspect())
            .map(|state| self.pipeline_format(state.format))
            .transpose()?
            .unwrap_or(vk::Format::UNDEFINED);
        let stencil_format = descriptor
            .depth_stencil
            .filter(|state| state.format.has_stencil_aspect())
            .map(|state| self.pipeline_format(state.format))
            .transpose()?
            .unwrap_or(vk::Format::UNDEFINED);
        let mut rendering = vk::PipelineRenderingCreateInfo::default()
            .view_mask(descriptor.multiview_mask.unwrap_or(0))
            .color_attachment_formats(&color_formats)
            .depth_attachment_format(depth_format)
            .stencil_attachment_format(stencil_format);
        let mut feedback = vk::PipelineCreationFeedback::default();
        let mut feedback_info = vk::PipelineCreationFeedbackCreateInfo::default()
            .pipeline_creation_feedback(&mut feedback);
        let mut create_info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blend)
            .dynamic_state(&dynamic)
            .layout(layout.value)
            .render_pass(vk::RenderPass::null())
            .push_next(&mut rendering);
        if self.owner.pipeline_feedback {
            create_info = create_info.push_next(&mut feedback_info);
        }
        let create_infos = [create_info];
        let mut pipeline_cache = lock(&self.owner.pipeline_cache);
        // SAFETY: all referenced state, modules, formats, and the layout remain live for this call.
        let value = match unsafe {
            self.owner
                .raw()
                .create_graphics_pipelines(pipeline_cache.handle, &create_infos, None)
        } {
            Ok(mut pipelines) => pipelines
                .pop()
                .expect("one graphics create info returns one pipeline"),
            Err((pipelines, error)) => {
                for pipeline in pipelines {
                    // SAFETY: A failed `vkCreateGraphicsPipelines` leaves any partially created
                    // handles owned by the caller. This one belongs to `self.owner`'s device, no
                    // command buffer or cache has seen it, and this is its only destroy;
                    // `vkDestroyPipeline` ignores a null entry.
                    unsafe { self.owner.raw().destroy_pipeline(pipeline, None) };
                }
                return Err(shader_error(
                    "failed to create a Vulkan render pipeline",
                    error,
                ));
            }
        };
        pipeline_cache.checkpoint(self.owner.raw());
        drop(pipeline_cache);
        if self.owner.pipeline_feedback {
            super::pipeline_feedback::record_render(descriptor, &feedback);
        }
        Ok(
            lock(&self.render_pipelines).insert(Arc::new(NativeRenderPipeline {
                value,
                descriptor: Arc::new(descriptor.clone()),
                layout,
                owner: Arc::clone(&self.owner),
            })),
        )
    }

    fn pipeline_format(&self, format: acacia_rhi::TextureFormat) -> RhiResult<vk::Format> {
        native_texture_format(format, |candidate| self.owner.format_properties(candidate))
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: format!("format {format:?} has no Vulkan representation on this device"),
            })
    }
}

fn vertex_input(
    descriptor: &RenderPipelineDescriptor,
) -> (
    Vec<vk::VertexInputBindingDescription>,
    Vec<vk::VertexInputAttributeDescription>,
) {
    let bindings = descriptor
        .vertex
        .buffers
        .iter()
        .enumerate()
        .map(|(index, buffer)| vk::VertexInputBindingDescription {
            binding: index as u32,
            stride: buffer.array_stride as u32,
            input_rate: vertex_step_mode(buffer.step_mode),
        })
        .collect();
    let attributes = descriptor
        .vertex
        .buffers
        .iter()
        .enumerate()
        .flat_map(|(index, buffer)| {
            buffer
                .attributes
                .iter()
                .map(move |attribute| vk::VertexInputAttributeDescription {
                    location: attribute.shader_location,
                    binding: index as u32,
                    format: vertex_format(attribute.format),
                    offset: attribute.offset as u32,
                })
        })
        .collect();
    (bindings, attributes)
}

fn rasterization_state(
    descriptor: &RenderPipelineDescriptor,
) -> vk::PipelineRasterizationStateCreateInfo<'static> {
    let depth_bias = descriptor.depth_stencil.map(|depth| depth.bias);
    vk::PipelineRasterizationStateCreateInfo::default()
        .depth_clamp_enable(descriptor.primitive.unclipped_depth)
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(cull_mode(descriptor.primitive.cull_mode))
        .front_face(front_face(descriptor.primitive.front_face))
        .depth_bias_enable(
            depth_bias.is_some_and(|bias| bias.constant != 0 || bias.slope_scale != 0.0),
        )
        .depth_bias_constant_factor(depth_bias.map_or(0.0, |bias| bias.constant as f32))
        .depth_bias_clamp(depth_bias.map_or(0.0, |bias| bias.clamp))
        .depth_bias_slope_factor(depth_bias.map_or(0.0, |bias| bias.slope_scale))
        .line_width(1.0)
}

fn pipeline_depth_stencil(
    descriptor: &RenderPipelineDescriptor,
) -> vk::PipelineDepthStencilStateCreateInfo<'static> {
    let Some(depth) = descriptor.depth_stencil else {
        return vk::PipelineDepthStencilStateCreateInfo::default();
    };
    vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(depth.is_depth_test_enabled())
        .depth_write_enable(depth.depth_write_enabled.unwrap_or(false))
        .depth_compare_op(
            depth
                .depth_compare
                .map_or(vk::CompareOp::ALWAYS, compare_op),
        )
        .stencil_test_enable(depth.stencil.is_enabled())
        .front(stencil_face(
            depth.stencil.front,
            depth.stencil.read_mask,
            depth.stencil.write_mask,
        ))
        .back(stencil_face(
            depth.stencil.back,
            depth.stencil.read_mask,
            depth.stencil.write_mask,
        ))
}

fn color_blend_attachments(
    descriptor: &RenderPipelineDescriptor,
    independent_blend: bool,
) -> Vec<vk::PipelineColorBlendAttachmentState> {
    let targets = descriptor
        .fragment
        .as_ref()
        .map_or(&[][..], |fragment| fragment.targets.as_slice());
    let common = (!independent_blend)
        .then(|| targets.iter().flatten().next().map(color_blend_attachment))
        .flatten();
    targets
        .iter()
        .map(|target| {
            target
                .as_ref()
                .map(color_blend_attachment)
                .or(common)
                .unwrap_or_default()
        })
        .collect()
}

fn color_blend_attachment(
    target: &acacia_rhi::ColorTargetState,
) -> vk::PipelineColorBlendAttachmentState {
    let mut native = vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(color_writes(target.write_mask));
    if let Some(blend) = target.blend {
        native = native
            .blend_enable(true)
            .src_color_blend_factor(blend_factor(blend.color.src_factor))
            .dst_color_blend_factor(blend_factor(blend.color.dst_factor))
            .color_blend_op(blend_operation(blend.color.operation))
            .src_alpha_blend_factor(blend_factor(blend.alpha.src_factor))
            .dst_alpha_blend_factor(blend_factor(blend.alpha.dst_factor))
            .alpha_blend_op(blend_operation(blend.alpha.operation));
    }
    native
}

fn shader_name(entry: &NativeShaderEntry) -> RhiResult<CString> {
    CString::new(entry.abi.emitted_symbol.as_str()).map_err(|_| RhiError::ShaderRejected {
        reason: "Vulkan entry point contains a NUL byte".to_string(),
    })
}
