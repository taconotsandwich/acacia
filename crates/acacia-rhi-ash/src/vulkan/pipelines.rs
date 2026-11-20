use std::{ffi::CString, sync::Arc};

use acacia_rhi::{
    BindGroupLayoutHandle, ComputePipelineDescriptor, ComputePipelineHandle,
    RenderPipelineDescriptor, RhiError, RhiResult, ShaderStage, ShaderStages,
    validation::{ShaderBindingRequirement, validate_compute_workgroup, validate_pipeline_layouts},
};
use ash::vk;

use super::{
    bindings::shader_stages,
    device::{DeviceOwner, VulkanDevice, lock},
    error::{resource_error, shader_error},
    pipeline_validation::{
        prepare_shader_stage, validate_immediate_size, validate_shader_bindings,
        validate_vulkan_descriptor_limits,
    },
    shader_reflection::NativeShaderEntry,
};

pub(super) struct NativePipelineLayout {
    pub value: vk::PipelineLayout,
    pub immediate_stages: vk::ShaderStageFlags,
    pub binding_requirements: Arc<[ShaderBindingRequirement]>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeComputePipeline {
    pub value: vk::Pipeline,
    pub descriptor: Arc<ComputePipelineDescriptor>,
    pub layout: NativePipelineLayout,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeRenderPipeline {
    pub value: vk::Pipeline,
    pub descriptor: Arc<RenderPipelineDescriptor>,
    pub layout: NativePipelineLayout,
    pub(super) owner: Arc<DeviceOwner>,
}

impl Drop for NativePipelineLayout {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the layout and retains its logical device.
        unsafe { self.owner.raw().destroy_pipeline_layout(self.value, None) };
    }
}

impl Drop for NativeComputePipeline {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the pipeline and retains its logical device.
        unsafe { self.owner.raw().destroy_pipeline(self.value, None) };
    }
}

impl Drop for NativeRenderPipeline {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the pipeline and retains its logical device.
        unsafe { self.owner.raw().destroy_pipeline(self.value, None) };
    }
}

impl VulkanDevice {
    pub(super) fn create_compute_pipeline_impl(
        &self,
        descriptor: &ComputePipelineDescriptor,
    ) -> RhiResult<ComputePipelineHandle> {
        let (module, entry) = {
            let shaders = lock(&self.shaders);
            let shader = shaders.get(descriptor.shader)?;
            let entry = prepare_shader_stage(
                "compute pipeline",
                &shader.entry_points,
                descriptor.entry_point,
                ShaderStage::Compute,
                &descriptor.constants,
            )?;
            (shader.clone(), entry)
        };
        let workgroup_size = entry
            .abi
            .extension
            .workgroup_size
            .expect("validated Vulkan compute ABI");
        validate_compute_workgroup(
            workgroup_size,
            entry.abi.extension.workgroup_memory_size,
            &self.adapter().capabilities,
        )?;
        let layout = self.create_pipeline_layout(
            "compute pipeline",
            &descriptor.bind_group_layouts,
            descriptor.immediate_data_size,
            0,
            &[(&entry, ShaderStages::COMPUTE)],
        )?;
        let entry_name = CString::new(entry.abi.emitted_symbol.as_str()).map_err(|_| {
            RhiError::ShaderRejected {
                reason: "Vulkan entry point contains a NUL byte".to_string(),
            }
        })?;
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module.value)
            .name(&entry_name);
        let mut feedback = vk::PipelineCreationFeedback::default();
        let mut feedback_info = vk::PipelineCreationFeedbackCreateInfo::default()
            .pipeline_creation_feedback(&mut feedback);
        let mut create_info = vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(layout.value);
        if self.owner.pipeline_feedback {
            create_info = create_info.push_next(&mut feedback_info);
        }
        let create_infos = [create_info];
        let mut pipeline_cache = lock(&self.owner.pipeline_cache);
        // SAFETY: the shader module, pipeline layout, and name remain valid for this call.
        let value = match unsafe {
            self.owner
                .raw()
                .create_compute_pipelines(pipeline_cache.handle, &create_infos, None)
        } {
            Ok(mut pipelines) => pipelines
                .pop()
                .expect("one compute create info returns one pipeline"),
            Err((pipelines, error)) => {
                for pipeline in pipelines {
                    // SAFETY: On failure `vkCreateComputePipelines` hands every returned handle to
                    // the caller; each was created on `self.owner`'s device, was never stored or
                    // recorded into a command buffer, and is released only here. Null entries are
                    // a no-op for `vkDestroyPipeline`.
                    unsafe { self.owner.raw().destroy_pipeline(pipeline, None) };
                }
                return Err(shader_error(
                    "failed to create a Vulkan compute pipeline",
                    error,
                ));
            }
        };
        pipeline_cache.checkpoint(self.owner.raw());
        drop(pipeline_cache);
        if self.owner.pipeline_feedback {
            super::pipeline_feedback::record_compute(descriptor, &feedback);
        }
        Ok(
            lock(&self.compute_pipelines).insert(Arc::new(NativeComputePipeline {
                value,
                descriptor: Arc::new(descriptor.clone()),
                layout,
                owner: Arc::clone(&self.owner),
            })),
        )
    }

    pub(super) fn create_pipeline_layout(
        &self,
        object: &'static str,
        handles: &[BindGroupLayoutHandle],
        immediate_data_size: u32,
        fragment_color_attachments: u64,
        stages: &[(&NativeShaderEntry, ShaderStages)],
    ) -> RhiResult<NativePipelineLayout> {
        let layouts = lock(&self.bind_group_layouts);
        let native_layouts = handles
            .iter()
            .map(|handle| layouts.get(*handle).map(|layout| layout.value))
            .collect::<RhiResult<Vec<_>>>()?;
        let descriptors = handles
            .iter()
            .map(|handle| {
                layouts
                    .get(*handle)
                    .map(|layout| Arc::clone(&layout.descriptor))
            })
            .collect::<RhiResult<Vec<_>>>()?;
        let descriptor_refs = descriptors.iter().map(Arc::as_ref).collect::<Vec<_>>();
        validate_pipeline_layouts(object, &descriptor_refs, &self.adapter().capabilities)?;
        validate_vulkan_descriptor_limits(
            &descriptor_refs,
            self.owner.physical_limits(),
            fragment_color_attachments,
        )?;
        let binding_requirements = validate_shader_bindings(object, &descriptor_refs, stages)?;
        let immediate_stages = validate_immediate_size(
            object,
            immediate_data_size,
            &self.adapter().capabilities,
            stages,
        )?;
        let immediate_stages = shader_stages(immediate_stages);
        let push_constant_ranges = (!immediate_stages.is_empty())
            .then_some(vk::PushConstantRange {
                stage_flags: immediate_stages,
                offset: 0,
                size: immediate_data_size,
            })
            .into_iter()
            .collect::<Vec<_>>();
        let create_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&native_layouts)
            .push_constant_ranges(&push_constant_ranges);
        // SAFETY: all descriptor layouts belong to this device and arrays outlive this call.
        let value = unsafe { self.owner.raw().create_pipeline_layout(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan pipeline layout", error))?;
        Ok(NativePipelineLayout {
            value,
            immediate_stages,
            binding_requirements: Arc::from(binding_requirements),
            owner: Arc::clone(&self.owner),
        })
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/pipelines/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/vulkan/pipelines/render_tests/mod.rs"]
mod render_tests;
