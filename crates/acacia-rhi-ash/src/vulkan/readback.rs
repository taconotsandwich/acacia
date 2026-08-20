use std::{ops::Range, ptr, sync::Arc};

use acacia_rhi::{
    BufferReadback, BufferUsages, PollMode, RhiError, RhiFuture, RhiResult, SubmissionId,
};
use ash::vk;

use super::{
    device::{lock, VulkanDevice},
    error::backend_error,
    resources::NativeBuffer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReadbackSpan {
    offset: usize,
    length: usize,
}

impl VulkanDevice {
    pub(super) fn read_buffer_impl(
        &self,
        request: BufferReadback,
    ) -> RhiFuture<'_, RhiResult<Vec<u8>>> {
        let prepared = self.serialized(|| self.prepare_readback(&request));
        // The blocking fence wait and map stay in one poll so neither api_gate nor a table lock can
        // survive an await suspension and admit conflicting Vulkan access.
        Box::pin(async move {
            let (buffer, span, after) = prepared?;
            self.serialized(|| self.finish_readback(&buffer, span, after))
        })
    }

    fn prepare_readback(
        &self,
        request: &BufferReadback,
    ) -> RhiResult<(Arc<NativeBuffer>, ReadbackSpan, SubmissionId)> {
        let buffer = Arc::clone(lock(&self.buffers).get(request.buffer)?);
        let span = readback_span(&request.range, buffer.descriptor.size)?;
        if !buffer.descriptor.usage.contains(BufferUsages::MAP_READ) {
            return Err(RhiError::UsageMismatch {
                reason: "readback buffer lacks MAP_READ usage".to_string(),
            });
        }

        let progress = self.poll_impl(PollMode::Poll)?;
        validate_submitted_after(request.after, progress.latest_submitted)?;
        Ok((buffer, span, request.after))
    }

    fn finish_readback(
        &self,
        buffer: &NativeBuffer,
        span: ReadbackSpan,
        after: SubmissionId,
    ) -> RhiResult<Vec<u8>> {
        self.poll_impl(PollMode::WaitFor(after))?;
        let progress = self.poll_impl(PollMode::Poll)?;
        // MAP_READ already requires host-visible Vulkan memory. The requested fence establishes
        // the contract, while waiting any later queued fence prevents its write from overlapping
        // the direct host mapping.
        if let Some(wait_for) = progress.latest_submitted.filter(|latest| *latest > after) {
            self.poll_impl(PollMode::WaitFor(wait_for))?;
        }
        map_buffer_bytes(self, buffer, span)
    }
}

fn readback_span(range: &Range<u64>, buffer_size: u64) -> RhiResult<ReadbackSpan> {
    if range.start >= range.end || range.end > buffer_size {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer readback",
            reason: "range must be nonempty and contained in the buffer".to_string(),
        });
    }
    let offset = usize::try_from(range.start).map_err(|_| RhiError::ResourceExhausted {
        reason: "readback range exceeds the host address range".to_string(),
    })?;
    let end = usize::try_from(range.end).map_err(|_| RhiError::ResourceExhausted {
        reason: "readback range exceeds the host address range".to_string(),
    })?;
    let length = end - offset;
    Ok(ReadbackSpan { offset, length })
}

fn validate_submitted_after(
    after: SubmissionId,
    latest_submitted: Option<SubmissionId>,
) -> RhiResult<()> {
    if latest_submitted.is_none_or(|latest| after > latest) {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer readback",
            reason: "the requested submission has not been submitted".to_string(),
        });
    }
    Ok(())
}

fn map_buffer_bytes(
    device: &VulkanDevice,
    buffer: &NativeBuffer,
    span: ReadbackSpan,
) -> RhiResult<Vec<u8>> {
    // SAFETY: MAP_READ forced a host-visible dedicated allocation at buffer creation, api_gate
    // excludes another map or resource destruction, and the waited queue cannot still access it.
    let mapped = unsafe {
        device.owner.raw().map_memory(
            buffer.memory,
            0,
            vk::WHOLE_SIZE,
            vk::MemoryMapFlags::empty(),
        )
    }
    .map_err(|error| backend_error("failed to map Vulkan readback memory", error))?;
    let mapped_range = vk::MappedMemoryRange::default()
        .memory(buffer.memory)
        .offset(0)
        .size(vk::WHOLE_SIZE);
    // SAFETY: buffer.memory is currently mapped, host visible, and the whole-allocation range
    // starts at an atom-aligned offset and covers the bytes the host will read.
    let invalidate = unsafe {
        device
            .owner
            .raw()
            .invalidate_mapped_memory_ranges(&[mapped_range])
    };
    if let Err(error) = invalidate {
        // SAFETY: this function successfully mapped buffer.memory exactly once above.
        unsafe { device.owner.raw().unmap_memory(buffer.memory) };
        return Err(backend_error(
            "failed to invalidate Vulkan readback memory",
            error,
        ));
    }

    let mut bytes = vec![0_u8; span.length];
    // SAFETY: descriptor validation and readback_span keep the source inside the mapped dedicated
    // allocation, while bytes owns a disjoint initialized destination of exactly span.length.
    unsafe {
        ptr::copy_nonoverlapping(
            mapped.cast::<u8>().add(span.offset),
            bytes.as_mut_ptr(),
            span.length,
        );
    }
    // SAFETY: this function successfully mapped buffer.memory exactly once above and has finished
    // every access through mapped.
    unsafe { device.owner.raw().unmap_memory(buffer.memory) };
    Ok(bytes)
}

#[cfg(test)]
#[path = "../tests/vulkan/readback/mod.rs"]
mod tests;
