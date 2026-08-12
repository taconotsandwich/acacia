use std::{ffi::CString, sync::Arc};

use acacia_rhi::{
    validation::{validate_compute_workgroup, validate_pipeline_layouts, ShaderBindingRequirement},
    BindGroupLayoutHandle, ComputePipelineDescriptor, ComputePipelineHandle,
    RenderPipelineDescriptor, RhiError, RhiResult, ShaderStage, ShaderStages,
};
use ash::vk;

use super::{
    bindings::shader_stages,
    device::{lock, DeviceOwner, VulkanDevice},
    error::{resource_error, shader_error},
    pipeline_validation::{
        prepare_shader_stage, validate_immediate_size, validate_shader_bindings,
        validate_vulkan_descriptor_limits,
    },
    shader_reflection::NativeShaderEntry,
};

pub(super) struct NativePipelineLayout {
    pub value: vk::PipelineLayout,
    pub binding_requirements: Arc<[ShaderBindingRequirement]>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeComputePipeline {
    pub _value: vk::Pipeline,
    pub descriptor: Arc<ComputePipelineDescriptor>,
    pub layout: NativePipelineLayout,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeRenderPipeline {
    pub _value: vk::Pipeline,
    pub descriptor: Arc<RenderPipelineDescriptor>,
    pub layout: NativePipelineLayout,
    pub _render_pass: NativeRenderPass,
    pub(super) owner: Arc<DeviceOwner>,
}

pub(super) struct NativeRenderPass {
    pub(super) value: vk::RenderPass,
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
        unsafe { self.owner.raw().destroy_pipeline(self._value, None) };
    }
}

impl Drop for NativeRenderPipeline {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the pipeline and retains its logical device.
        unsafe { self.owner.raw().destroy_pipeline(self._value, None) };
    }
}

impl Drop for NativeRenderPass {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the compatible render pass and retains its device.
        unsafe { self.owner.raw().destroy_render_pass(self.value, None) };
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
            (shader.value, entry)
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
            .module(module)
            .name(&entry_name);
        let create_infos = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(layout.value)];
        // SAFETY: the shader module, pipeline layout, and name remain valid for this call.
        let value = match unsafe {
            self.owner.raw().create_compute_pipelines(
                vk::PipelineCache::null(),
                &create_infos,
                None,
            )
        } {
            Ok(mut pipelines) => pipelines
                .pop()
                .expect("one compute create info returns one pipeline"),
            Err((pipelines, error)) => {
                // SAFETY: Vulkan transfers ownership of partial pipeline handles to the caller.
                for pipeline in pipelines {
                    unsafe { self.owner.raw().destroy_pipeline(pipeline, None) };
                }
                return Err(shader_error(
                    "failed to create a Vulkan compute pipeline",
                    error,
                ));
            }
        };
        Ok(lock(&self.compute_pipelines).insert(NativeComputePipeline {
            _value: value,
            descriptor: Arc::new(descriptor.clone()),
            layout,
            owner: Arc::clone(&self.owner),
        }))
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
        let push_constant_ranges = (!immediate_stages.is_empty())
            .then(|| vk::PushConstantRange {
                stage_flags: shader_stages(immediate_stages),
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
            binding_requirements: Arc::from(binding_requirements),
            owner: Arc::clone(&self.owner),
        })
    }
}

#[cfg(test)]
#[path = "pipelines_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "render_pipelines_tests.rs"]
mod render_tests;
