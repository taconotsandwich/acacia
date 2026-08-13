use std::{collections::BTreeMap, sync::Arc};

use acacia_rhi::{BindGroupHandle, RhiResult};
use ash::vk;

use super::{
    bindings::NativeBindGroup, device::VulkanDevice, submission_lifetime::RecordingResources,
};

struct BoundGroup {
    value: Arc<NativeBindGroup>,
    dynamic_offsets: Vec<u32>,
}

#[derive(Default)]
pub(super) struct PassState {
    groups: BTreeMap<u32, BoundGroup>,
    immediate_data: Vec<u8>,
}

impl PassState {
    pub fn clear(&mut self) {
        self.groups.clear();
        self.immediate_data.clear();
    }

    pub fn prepare_immediate_data(&mut self, size: u32) {
        self.immediate_data
            .resize(self.immediate_data.len().max(size as usize), 0);
    }

    pub fn set_immediate_data(&mut self, offset: u32, data: &[u8]) {
        let start = offset as usize;
        let end = start + data.len();
        self.immediate_data[start..end].copy_from_slice(data);
    }

    pub fn push_immediate_data(
        &self,
        device: &VulkanDevice,
        command_buffer: vk::CommandBuffer,
        layout: vk::PipelineLayout,
        stages: vk::ShaderStageFlags,
        size: u32,
    ) {
        if size == 0 {
            return;
        }
        let data = &self.immediate_data[..size as usize];
        // SAFETY: pipeline creation stored the exact push-constant stages and core validation
        // bounded this aligned range; the pass state owns every byte through this call.
        unsafe {
            device
                .owner
                .raw()
                .cmd_push_constants(command_buffer, layout, stages, 0, data);
        }
    }

    pub fn set_bind_group(
        &mut self,
        device: &VulkanDevice,
        resources: &mut RecordingResources,
        index: u32,
        handle: BindGroupHandle,
        dynamic_offsets: &[u32],
    ) -> RhiResult<()> {
        let value = resources.retain_bind_group(device, handle)?;
        self.groups.insert(
            index,
            BoundGroup {
                value,
                dynamic_offsets: dynamic_offsets.to_vec(),
            },
        );
        Ok(())
    }

    pub fn bind_groups(
        &self,
        device: &VulkanDevice,
        command_buffer: vk::CommandBuffer,
        bind_point: vk::PipelineBindPoint,
        layout: vk::PipelineLayout,
        count: usize,
    ) {
        for index in 0..count {
            let index = u32::try_from(index).expect("validated bind group indices fit u32");
            let group = self
                .groups
                .get(&index)
                .expect("core validation requires every pipeline bind group");
            let descriptor_sets = [group.value.value];
            // SAFETY: core validation matched this group to the pipeline layout at index and
            // validated every dynamic offset; recording resources retain the descriptor pool.
            unsafe {
                device.owner.raw().cmd_bind_descriptor_sets(
                    command_buffer,
                    bind_point,
                    layout,
                    index,
                    &descriptor_sets,
                    &group.dynamic_offsets,
                );
            }
        }
    }
}
