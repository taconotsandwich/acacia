use std::{
    ops::Range,
    sync::{Arc, atomic::Ordering},
};

use acacia_rhi::{BufferReadback, BufferUsages, BufferVisit, PollMode, RhiError, RhiFuture, RhiResult, SubmissionId};

use super::{
    device::{VulkanDevice, lock},
    resources::NativeBuffer,
    submission::submission_completed,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReadbackSpan {
    offset: usize,
    length: usize,
}

impl VulkanDevice {
    pub(super) fn map_buffer_impl<'a>(
        &'a self,
        request: BufferReadback,
        mut visit: BufferVisit<'a>,
    ) -> RhiFuture<'a, RhiResult<()>> {
        let prepared = self.serialized(|| self.prepare_readback(&request));
        // The blocking fence waits and the visit stay in one poll, so neither api_gate nor a table
        // lock can survive an await suspension and admit conflicting Vulkan access.
        Box::pin(async move {
            let (buffer, span, after) = prepared?;
            self.finish_readback(&buffer, span, after, &mut *visit)
        })
    }

    fn prepare_readback(&self, request: &BufferReadback) -> RhiResult<(Arc<NativeBuffer>, ReadbackSpan, SubmissionId)> {
        let buffer = Arc::clone(lock(&self.buffers).get(request.buffer)?);
        let span = readback_span(&request.range, buffer.descriptor.size)?;
        if !buffer.descriptor.usage.contains(BufferUsages::MAP_READ) {
            return Err(RhiError::UsageMismatch {
                reason: acacia_rhi::UsageMismatchError::ReadbackBufferMissingUsage {
                    required: BufferUsages::MAP_READ,
                    actual: buffer.descriptor.usage,
                },
            });
        }

        let progress = self.poll_impl(PollMode::Poll)?;
        validate_submitted_after(request.after, progress.latest_submitted)?;
        Ok((buffer, span, request.after))
    }

    /// Passes `span` of `buffer` to `visit` once submission `after`, and every submission that
    /// used the buffer, has completed. It waits for the GPU holding no lock, then checks and visits
    /// under api_gate, so no submission or direct write can use the buffer between the check and
    /// the visit. A submission that used the buffer during the wait is waited for in turn.
    fn finish_readback(
        &self,
        buffer: &NativeBuffer,
        span: ReadbackSpan,
        after: SubmissionId,
        visit: &mut dyn FnMut(&[u8]),
    ) -> RhiResult<()> {
        let mut pending = after;
        loop {
            self.wait_for_submission(pending)?;
            let visited = self.serialized(|| {
                let completed = self.poll_impl(PollMode::Poll)?.latest_completed;
                match SubmissionId::new(buffer.last_submission.load(Ordering::Relaxed)) {
                    Some(last) if !submission_completed(Some(last), completed) => Ok(Err(last)),
                    _ => visit_buffer_bytes(buffer, span, &mut *visit).map(Ok),
                }
            })?;
            match visited {
                Ok(()) => return Ok(()),
                Err(last) => pending = last,
            }
        }
    }
}

fn readback_span(range: &Range<u64>, buffer_size: u64) -> RhiResult<ReadbackSpan> {
    if range.start >= range.end {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer readback",
            reason: acacia_rhi::DescriptorValidationError::BufferReadbackRangeEmptyOrReversed {
                start: range.start,
                end: range.end,
            },
        });
    }
    if range.end > buffer_size {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer readback",
            reason: acacia_rhi::DescriptorValidationError::BufferReadbackRangeExceedsBuffer {
                end: range.end,
                buffer_size,
            },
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

fn validate_submitted_after(after: SubmissionId, latest_submitted: Option<SubmissionId>) -> RhiResult<()> {
    if latest_submitted.is_none_or(|latest| after > latest) {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer readback",
            reason: acacia_rhi::DescriptorValidationError::SubmissionNotSubmitted {
                requested: after,
                latest: latest_submitted,
            },
        });
    }
    Ok(())
}

fn visit_buffer_bytes(buffer: &NativeBuffer, span: ReadbackSpan, visit: &mut dyn FnMut(&[u8])) -> RhiResult<()> {
    let allocation = buffer.allocation.as_ref().expect("buffer allocation is bound");
    // SAFETY: MAP_READ required host-visible memory. The caller holds api_gate and saw every
    // submission that used the buffer complete, so no queue access or direct write overlaps.
    // VMA maps this allocation and aligns invalidation without touching neighboring allocations.
    let mapped = unsafe { allocation.map()? };
    visit(mapped.read(span.offset, span.length)?);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/vulkan/readback/mod.rs"]
mod tests;
