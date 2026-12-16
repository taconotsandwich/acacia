use std::{ops::Range, sync::Arc};

use acacia_rhi::{
    AccessPlan, BufferHandle, BufferReadback, BufferUsages, BufferVisit, MemoryIntent, PollMode, RhiDevice, RhiError,
    RhiFuture, RhiResult, SubmissionId, SubmissionProgress,
};
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder, MTLCommandQueue, MTLDevice,
    MTLResourceOptions, MTLStorageMode,
};

use super::{
    device::MetalDevice,
    resources::{CommittedCommandBuffer, MetalBuffer, NativeBuffer},
};

impl MetalDevice {
    pub(crate) fn poll_wait_command_buffer(&self, target: SubmissionId) -> RhiResult<Option<CommittedCommandBuffer>> {
        self.check_lost()?;
        let submissions = self.submissions.lock();
        if submissions.latest_submitted.is_none_or(|latest| target > latest) {
            return Err(RhiError::InvalidDescriptor {
                object: "submission wait",
                reason: acacia_rhi::DescriptorValidationError::SubmissionNotSubmitted {
                    requested: target,
                    latest: submissions.latest_submitted,
                },
            });
        }
        Ok(submissions
            .inflight
            .iter()
            .find(|submission| submission.id == target)
            .map(|submission| submission.command_buffer.clone()))
    }

    pub(crate) fn poll_impl(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        self.check_lost()?;
        if let PollMode::WaitFor(target) = mode
            && let Some(command_buffer) = self.poll_wait_command_buffer(target)?
        {
            command_buffer.wait_until_completed();
        }
        self.reap_completed()?;
        let submissions = self.submissions.lock();
        Ok(SubmissionProgress {
            latest_submitted: submissions.latest_submitted,
            latest_completed: submissions.latest_completed,
        })
    }

    /// Calls `visit` once with `request.range` of the buffer, after submission `request.after`.
    /// For a buffer the host can reach, `visit` runs under api_gate, so it must not call back
    /// into this device.
    pub(crate) fn map_buffer_impl<'a>(
        &'a self,
        request: BufferReadback,
        mut visit: BufferVisit<'a>,
    ) -> RhiFuture<'a, RhiResult<()>> {
        Box::pin(async move { self.map_buffer_sync(request, &mut *visit) })
    }

    fn map_buffer_sync(&self, request: BufferReadback, visit: &mut dyn FnMut(&[u8])) -> RhiResult<()> {
        self.poll(PollMode::WaitFor(request.after))?;
        let source = self.serialized(|| self.buffers.lock().get(request.buffer).cloned())?;
        if !source
            .descriptor
            .usage
            .intersects(BufferUsages::MAP_READ | BufferUsages::COPY_SRC)
        {
            return Err(RhiError::UsageMismatch {
                reason: acacia_rhi::UsageMismatchError::ReadbackBufferMissingUsage {
                    required: BufferUsages::MAP_READ | BufferUsages::COPY_SRC,
                    actual: source.descriptor.usage,
                },
            });
        }
        let size = request
            .range
            .end
            .checked_sub(request.range.start)
            .ok_or(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: acacia_rhi::DescriptorValidationError::BufferReadbackRangeEmptyOrReversed {
                    start: request.range.start,
                    end: request.range.end,
                },
            })?;
        if request.range.end > source.descriptor.size {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: acacia_rhi::DescriptorValidationError::BufferReadbackRangeExceedsBuffer {
                    end: request.range.end,
                    buffer_size: source.descriptor.size,
                },
            });
        }
        if size == 0 {
            visit(&[]);
            return Ok(());
        }
        if matches!(
            source.value.storage_mode(),
            MTLStorageMode::Shared | MTLStorageMode::Managed
        ) {
            return self.visit_host_buffer(&source, request.buffer, request.range, visit);
        }
        if !source.descriptor.usage.contains(BufferUsages::COPY_SRC) {
            return Err(RhiError::UsageMismatch {
                reason: acacia_rhi::UsageMismatchError::PrivateReadbackBufferMissingCopySrc {
                    actual: source.descriptor.usage,
                },
            });
        }
        let value = self
            .native
            .newBufferWithLength_options(size as usize, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: format!("Metal could not allocate {size} readback bytes"),
            })?;
        let destination = NativeBuffer {
            value: MetalBuffer::new(value, None),
            descriptor: Arc::new(acacia_rhi::BufferDescriptor {
                label: Some("Metal readback staging".to_string()),
                size,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                memory: MemoryIntent::CpuReadback,
            }),
            last_submission: None,
        };
        let command_buffer = self.serialized(|| {
            let command_buffer = self.queue.commandBuffer().ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal could not create a readback command buffer".to_string(),
            })?;
            let encoder = command_buffer
                .blitCommandEncoder()
                .ok_or_else(|| RhiError::DeviceLost {
                    reason: "Metal could not create a readback blit encoder".to_string(),
                })?;
            // SAFETY: the range lies inside the source, checked above, and the destination was
            // allocated `size` bytes long.
            unsafe {
                encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                    source.value.argument(),
                    request.range.start as usize,
                    destination.value.argument(),
                    0,
                    size as usize,
                );
            }
            encoder.endEncoding();
            Ok::<_, RhiError>(CommittedCommandBuffer::commit(command_buffer))
        })?;
        command_buffer.wait_until_completed();
        check_command_buffer(&command_buffer)?;
        visit_bytes(&destination, 0..size, visit)
    }

    /// Shows `visit` `range` of `source`, a buffer the host can reach, once every submission that
    /// used it has completed; the caller has waited for the submission the readback names. It
    /// checks under api_gate and visits there too, so no submission or direct write can use the
    /// buffer between the check and the end of the visit. A submission that used the buffer
    /// meanwhile is waited for in turn, holding no lock. Managed storage is synchronized the same
    /// way first, and again if a submission used the buffer during that wait.
    fn visit_host_buffer(
        &self,
        source: &NativeBuffer,
        handle: BufferHandle,
        range: Range<u64>,
        visit: &mut dyn FnMut(&[u8]),
    ) -> RhiResult<()> {
        let managed = source.value.storage_mode() == MTLStorageMode::Managed;
        // The latest use of the buffer that the last synchronization of managed storage covered.
        let mut synchronized = None;
        loop {
            let step = self.serialized(|| {
                let progress = self.poll_impl(PollMode::Poll)?;
                // A buffer destroyed meanwhile gains no later use, so the latest submission
                // bounds its uses.
                let last = self
                    .buffers
                    .lock()
                    .get(handle)
                    .map_or(progress.latest_submitted, |buffer| buffer.last_submission);
                match last {
                    Some(pending) if !submission_completed(Some(pending), progress.latest_completed) => {
                        Ok(HostReadback::Wait(pending))
                    }
                    _ if managed && synchronized != Some(last) => self
                        .synchronize_managed(&source.value)
                        .map(|command_buffer| HostReadback::Synchronize(command_buffer, last)),
                    _ => visit_bytes(source, range.clone(), &mut *visit).map(|()| HostReadback::Visited),
                }
            })?;
            match step {
                HostReadback::Wait(pending) => {
                    self.poll(PollMode::WaitFor(pending))?;
                }
                HostReadback::Synchronize(command_buffer, last) => {
                    command_buffer.wait_until_completed();
                    check_command_buffer(&command_buffer)?;
                    synchronized = Some(last);
                }
                HostReadback::Visited => return Ok(()),
            }
        }
    }

    /// Commits a blit that brings the GPU's writes to `buffer` into its managed storage.
    fn synchronize_managed(&self, buffer: &MetalBuffer) -> RhiResult<CommittedCommandBuffer> {
        let command_buffer = self.queue.commandBuffer().ok_or_else(|| RhiError::DeviceLost {
            reason: "Metal could not create a managed-buffer synchronization command buffer".to_string(),
        })?;
        let encoder = command_buffer
            .blitCommandEncoder()
            .ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal could not create a managed-buffer synchronization encoder".to_string(),
            })?;
        encoder.synchronizeResource(ProtocolObject::from_ref(buffer.argument()));
        encoder.endEncoding();
        Ok(CommittedCommandBuffer::commit(command_buffer))
    }

    pub(crate) fn check_lost(&self) -> RhiResult<()> {
        if let Some(reason) = self.lost.lock().clone() {
            Err(RhiError::DeviceLost { reason })
        } else {
            Ok(())
        }
    }

    pub(crate) fn reap_completed(&self) -> RhiResult<()> {
        let mut failure = None;
        let (completed, recycled_staging) = {
            let mut submissions = self.submissions.lock();
            let mut recycled_staging = Vec::new();
            while let Some(front) = submissions.inflight.front() {
                match front.command_buffer.status() {
                    MTLCommandBufferStatus::Completed => {
                        let mut completed = submissions.inflight.pop_front().expect("front was present");
                        tracing::trace!(target: "acacia_rhi_metal::surface", submission = completed.id.value(),
                            "retire completed submission");
                        submissions.latest_completed = Some(completed.id);
                        recycled_staging.append(&mut completed.staging);
                    }
                    MTLCommandBufferStatus::Error => {
                        failure = Some(front.command_buffer.error().map_or_else(
                            || "Metal command buffer failed without NSError".to_string(),
                            |error| error.to_string(),
                        ));
                        break;
                    }
                    _ => break,
                }
            }
            (submissions.latest_completed, recycled_staging)
        };
        self.recycle_staging_buffers(recycled_staging);
        if let Some(reason) = failure {
            *self.lost.lock() = Some(reason.clone());
            return Err(RhiError::DeviceLost { reason });
        }
        let completed = completed.map(SubmissionId::value).unwrap_or(0);
        self.deferred.lock().retain(|object| {
            object
                .retire_after
                .is_some_and(|submission| submission.value() > completed)
        });
        Ok(())
    }
}

impl MetalDevice {
    pub(crate) fn buffer_idle_impl(&self, buffer: BufferHandle) -> RhiResult<bool> {
        let last = self.buffers.lock().get(buffer)?.last_submission;
        if !submission_completed(last, self.submissions.lock().latest_completed) {
            self.reap_completed()?;
        }
        Ok(submission_completed(last, self.submissions.lock().latest_completed))
    }

    /// Records that submission `id` uses every buffer in `plan`.
    pub(crate) fn mark_buffers_used(&self, plan: &AccessPlan, id: SubmissionId) {
        let mut buffers = self.buffers.lock();
        for access in &plan.buffers {
            // The plan resolved every handle, and api_gate keeps them alive until submit returns.
            if let Ok(buffer) = buffers.get_mut(access.buffer) {
                buffer.last_submission = Some(id);
            }
        }
    }
}

/// Whether `last`, the latest submission to use a resource, has completed.
pub(crate) fn submission_completed(last: Option<SubmissionId>, latest_completed: Option<SubmissionId>) -> bool {
    last.is_none_or(|last| latest_completed.is_some_and(|completed| completed >= last))
}

/// What a host readback does after one check under api_gate.
enum HostReadback {
    /// Wait, holding no lock, for this submission, the latest to use the buffer.
    Wait(SubmissionId),
    /// Wait for this synchronization of managed storage, which covers the buffer's uses through
    /// the submission given.
    Synchronize(CommittedCommandBuffer, Option<SubmissionId>),
    Visited,
}

/// Shows `visit` the bytes of `range` in `buffer`, which the GPU has finished writing.
fn visit_bytes(buffer: &NativeBuffer, range: Range<u64>, visit: &mut dyn FnMut(&[u8])) -> RhiResult<()> {
    let bytes = buffer
        .value
        .bytes(range.start as usize..range.end as usize)
        .ok_or(RhiError::InvalidDescriptor {
            object: "buffer readback",
            reason: acacia_rhi::DescriptorValidationError::BufferReadbackRangeExceedsBuffer {
                end: range.end,
                buffer_size: buffer.descriptor.size,
            },
        })?;
    // SAFETY: the bytes lie inside the buffer, and nothing writes them while `visit` borrows
    // them. Either the caller holds api_gate and saw every submission that used the buffer
    // complete, so no submission or direct write can reach it until the visit returns, or the
    // buffer is a readback copy that only the caller holds and whose copy has completed.
    visit(unsafe { bytes.as_ref() });
    Ok(())
}

fn check_command_buffer(command_buffer: &CommittedCommandBuffer) -> RhiResult<()> {
    if command_buffer.status() == MTLCommandBufferStatus::Completed {
        Ok(())
    } else {
        Err(RhiError::DeviceLost {
            reason: command_buffer.error().map_or_else(
                || format!("Metal command buffer ended with status {:?}", command_buffer.status()),
                |error| error.to_string(),
            ),
        })
    }
}

#[cfg(test)]
#[path = "../tests/macos/submission/mod.rs"]
mod tests;
