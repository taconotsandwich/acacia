use std::sync::Arc;

use acacia_rhi::{
    PollMode, QuerySetDescriptor, QuerySetHandle, QueryType, RhiResult, SubmissionProgress,
    TimestampReadback, TimestampResults, TransferCommand,
    validation::validate_query_set_descriptor,
};
use ash::vk;

use super::{
    device::{DeviceOwner, VulkanDevice, lock},
    error::{backend_error, resource_error},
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

    pub(super) fn read_timestamps_impl(
        &self,
        request: &TimestampReadback,
    ) -> RhiResult<Option<TimestampResults>> {
        let query_set = lock(&self.query_sets).get_cloned(request.query_set)?;
        let progress = self.poll_impl(PollMode::Poll)?;
        request.validate(&query_set.descriptor, progress.latest_submitted)?;
        read_completed_timestamps(
            request,
            progress,
            self.timestamp_valid_bits(),
            |values, flags| {
                // SAFETY: api_gate excludes query destruction and concurrent recording. The live
                // timestamp pool and validated range match the u64 output span. The preceding
                // submission completed; TYPE_64 alone never waits for unavailable query results.
                unsafe {
                    self.owner.raw().get_query_pool_results(
                        query_set.value,
                        request.range.start,
                        values,
                        flags,
                    )
                }
            },
        )
    }
}

fn read_completed_timestamps(
    request: &TimestampReadback,
    progress: SubmissionProgress,
    valid_bits: u32,
    read: impl FnOnce(&mut [u64], vk::QueryResultFlags) -> Result<(), vk::Result>,
) -> RhiResult<Option<TimestampResults>> {
    if progress
        .latest_completed
        .is_none_or(|completed| completed < request.after)
    {
        return Ok(None);
    }
    let mut values = vec![0; (request.range.end - request.range.start) as usize];
    match read(&mut values, vk::QueryResultFlags::TYPE_64) {
        Ok(()) => Ok(Some(TimestampResults {
            values,
            valid_bits: Some(valid_bits),
        })),
        Err(vk::Result::NOT_READY) => Ok(None),
        Err(error) => Err(backend_error("failed to read Vulkan timestamps", error)),
    }
}

pub(super) fn reset_written_queries<'a>(
    device: &VulkanDevice,
    command_buffer: vk::CommandBuffer,
    commands: impl IntoIterator<Item = &'a TransferCommand<'a>>,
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
    commands: impl IntoIterator<Item = &'a TransferCommand<'a>>,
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
