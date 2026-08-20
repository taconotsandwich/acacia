use std::sync::Arc;

use acacia_rhi::{
    validation::validate_query_set_descriptor, QuerySetDescriptor, QuerySetHandle, QueryType,
    RhiResult, TransferCommand,
};
use ash::vk;

use super::{
    device::{lock, DeviceOwner, VulkanDevice},
    error::resource_error,
    submission_lifetime::RecordingResources,
};

pub(super) struct NativeQuerySet {
    pub value: vk::QueryPool,
    pub descriptor: Arc<QuerySetDescriptor>,
    owner: Arc<DeviceOwner>,
}

impl Drop for NativeQuerySet {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the pool, and recorded submissions retain it until
        // every command that references it has completed.
        unsafe { self.owner.raw().destroy_query_pool(self.value, None) };
    }
}

impl VulkanDevice {
    pub(super) fn create_query_set_impl(
        &self,
        descriptor: &QuerySetDescriptor,
    ) -> RhiResult<QuerySetHandle> {
        validate_query_set_descriptor(descriptor, &self.adapter().capabilities)?;
        let create_info = vk::QueryPoolCreateInfo::default()
            .query_type(native_query_type(descriptor.ty))
            .query_count(descriptor.count);
        // SAFETY: shared validation proved a nonzero count and advertised support for the query
        // type, while create_info retains no pointers after this call.
        let value = unsafe { self.owner.raw().create_query_pool(&create_info, None) }
            .map_err(|error| resource_error("failed to create Vulkan query pool", error))?;
        let native = NativeQuerySet {
            value,
            descriptor: Arc::new(descriptor.clone()),
            owner: Arc::clone(&self.owner),
        };
        Ok(lock(&self.query_sets).insert(Arc::new(native)))
    }
}

pub(super) fn reset_written_queries<'a>(
    device: &VulkanDevice,
    command_buffer: vk::CommandBuffer,
    commands: impl IntoIterator<Item = &'a TransferCommand>,
    resources: &mut RecordingResources,
) -> RhiResult<()> {
    for (handle, index) in written_query_slots(commands) {
        let query_set = resources.retain_query_set(device, handle)?;
        // Only the slots this submission writes are reset, once before any packet command. A
        // whole-pool reset would discard results an earlier submission wrote that a later
        // `ResolveQuerySet` still has to read, and a resolve waiting on a reset-but-never-written
        // slot never completes.
        // SAFETY: query_set is retained through execution, shared validation proved the index lies
        // inside the pool, and the reset is recorded outside every render pass.
        unsafe {
            device
                .owner
                .raw()
                .cmd_reset_query_pool(command_buffer, query_set.value, index, 1);
        }
    }
    Ok(())
}

// A resolve reads slots an earlier submission may have written, so only writes name a slot here.
fn written_query_slots<'a>(
    commands: impl IntoIterator<Item = &'a TransferCommand>,
) -> Vec<(QuerySetHandle, u32)> {
    let mut written = Vec::new();
    for command in commands {
        let TransferCommand::WriteTimestamp {
            query_set,
            query_index,
        } = command
        else {
            continue;
        };
        if !written.contains(&(*query_set, *query_index)) {
            written.push((*query_set, *query_index));
        }
    }
    written
}

pub(super) const fn native_query_type(ty: QueryType) -> vk::QueryType {
    match ty {
        QueryType::Occlusion => vk::QueryType::OCCLUSION,
        QueryType::Timestamp => vk::QueryType::TIMESTAMP,
    }
}

// WAIT keeps result availability in queue order with the packet that requested the resolve.
pub(super) fn query_result_flags() -> vk::QueryResultFlags {
    vk::QueryResultFlags::WAIT | vk::QueryResultFlags::TYPE_64
}

#[cfg(test)]
#[path = "../tests/vulkan/queries/mod.rs"]
mod tests;
