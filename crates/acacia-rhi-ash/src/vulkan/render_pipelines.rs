use std::{ffi::CString, sync::Arc};

use acacia_rhi::{
    validation::validate_render_pipeline, RenderPipelineDescriptor, RenderPipelineHandle, RhiError,
    RhiResult, ShaderStage, ShaderStages,
};
use ash::vk;

use super::{
    device::{lock, VulkanDevice},
    error::{resource_error, shader_error},
    formats::native_texture_format,
    mappings::{compare_op, sample_count},
    pipeline_mappings::{
        blend_factor, blend_operation, color_writes, cull_mode, front_face, primitive_topology,
        stencil_face, vertex_format, vertex_step_mode,
    },
    pipeline_validation::prepare_shader_stage,
    pipelines::{NativeRenderPass, NativeRenderPipeline},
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
                    Ok::<_, RhiError>((shader.value, entry))
                })
                .transpose()?;
            (vertex_shader.value, vertex, fragment)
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
        let render_pass = self.create_compatible_render_pass(descriptor)?;

        let vertex_name = shader_name(&vertex)?;
        let fragment_name = fragment
            .as_ref()
            .map(|(_, entry)| shader_name(entry))
            .transpose()?;
        let mut stages = vec![vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vertex_module)
            .name(&vertex_name)];
        if let Some(((module, _), name)) = fragment.as_ref().zip(fragment_name.as_ref()) {
            stages.push(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(*module)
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
        let create_infos = [vk::GraphicsPipelineCreateInfo::default()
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
            .render_pass(render_pass.value)
            .subpass(0)];
        // SAFETY: all referenced state, modules, the layout, and render pass remain live for this call.
        let value = match unsafe {
            self.owner.raw().create_graphics_pipelines(
                vk::PipelineCache::null(),
                &create_infos,
                None,
            )
        } {
            Ok(mut pipelines) => pipelines
                .pop()
                .expect("one graphics create info returns one pipeline"),
            Err((pipelines, error)) => {
                // SAFETY: Vulkan transfers ownership of partial pipeline handles to the caller.
                for pipeline in pipelines {
                    unsafe { self.owner.raw().destroy_pipeline(pipeline, None) };
                }
                return Err(shader_error(
                    "failed to create a Vulkan render pipeline",
                    error,
                ));
            }
        };
        Ok(lock(&self.render_pipelines).insert(NativeRenderPipeline {
            _value: value,
            descriptor: Arc::new(descriptor.clone()),
            layout,
            _render_pass: render_pass,
            owner: Arc::clone(&self.owner),
        }))
    }

    fn create_compatible_render_pass(
        &self,
        descriptor: &RenderPipelineDescriptor,
    ) -> RhiResult<NativeRenderPass> {
        let mut attachments = Vec::new();
        let mut color_references = Vec::new();
        for target in descriptor
            .fragment
            .iter()
            .flat_map(|fragment| &fragment.targets)
        {
            let Some(target) = target else {
                color_references.push(vk::AttachmentReference {
                    attachment: vk::ATTACHMENT_UNUSED,
                    layout: vk::ImageLayout::UNDEFINED,
                });
                continue;
            };
            color_references.push(vk::AttachmentReference {
                attachment: attachments.len() as u32,
                layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            });
            attachments.push(attachment(
                self.pipeline_format(target.format)?,
                descriptor.multisample.count,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            ));
        }
        let depth_reference = descriptor
            .depth_stencil
            .map(|depth| {
                let reference = vk::AttachmentReference {
                    attachment: attachments.len() as u32,
                    layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                };
                attachments.push(attachment(
                    self.pipeline_format(depth.format)?,
                    descriptor.multisample.count,
                    vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                ));
                Ok::<_, RhiError>(reference)
            })
            .transpose()?;
        let mut subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color_references);
        if let Some(reference) = depth_reference.as_ref() {
            subpass = subpass.depth_stencil_attachment(reference);
        }
        let subpasses = [subpass];
        let mut create_info = vk::RenderPassCreateInfo::default()
            .attachments(&attachments)
            .subpasses(&subpasses);
        let masks = descriptor.multiview_mask.map(|mask| [mask]);
        let mut multiview = masks.as_ref().map(|masks| {
            vk::RenderPassMultiviewCreateInfo::default()
                .view_masks(masks)
                .correlation_masks(masks)
        });
        if let Some(multiview) = multiview.as_mut() {
            create_info = create_info.push_next(multiview);
        }
        // SAFETY: every borrowed render-pass array outlives this synchronous call.
        let value = unsafe { self.owner.raw().create_render_pass(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan render pass", error))?;
        Ok(NativeRenderPass {
            value,
            owner: Arc::clone(&self.owner),
        })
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
    let depth_test = depth.depth_write_enabled.unwrap_or(false)
        || depth
            .depth_compare
            .is_some_and(|compare| compare != acacia_rhi::CompareFunction::Always);
    let stencil_test = (depth.stencil.front != acacia_rhi::StencilFaceState::default()
        || depth.stencil.back != acacia_rhi::StencilFaceState::default())
        && (depth.stencil.read_mask != 0 || depth.stencil.write_mask != 0);
    vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(depth_test)
        .depth_write_enable(depth.depth_write_enabled.unwrap_or(false))
        .depth_compare_op(
            depth
                .depth_compare
                .map_or(vk::CompareOp::ALWAYS, compare_op),
        )
        .stencil_test_enable(stencil_test)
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

fn attachment(
    format: vk::Format,
    samples: u32,
    layout: vk::ImageLayout,
) -> vk::AttachmentDescription {
    vk::AttachmentDescription::default()
        .format(format)
        .samples(sample_count(samples))
        .load_op(vk::AttachmentLoadOp::DONT_CARE)
        .store_op(vk::AttachmentStoreOp::DONT_CARE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(layout)
        .final_layout(layout)
}

fn shader_name(entry: &NativeShaderEntry) -> RhiResult<CString> {
    CString::new(entry.abi.emitted_symbol.as_str()).map_err(|_| RhiError::ShaderRejected {
        reason: "Vulkan entry point contains a NUL byte".to_string(),
    })
}
