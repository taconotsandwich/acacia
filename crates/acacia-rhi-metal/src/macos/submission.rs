use std::{ops::Range, ptr::NonNull, sync::Arc};

use acacia_rhi::{
    AccessPlan, BufferHandle, BufferReadback, BufferUsages, BufferVisit, MemoryIntent, PollMode,
    RhiDevice, RhiError, RhiFuture, RhiResult, SubmissionId, SubmissionProgress,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder,
    MTLCommandQueue, MTLDevice, MTLResource, MTLResourceOptions, MTLStorageMode,
};

use super::{device::MetalDevice, resources::NativeBuffer};

impl MetalDevice {
    pub(crate) fn poll_wait_command_buffer(
        &self,
        target: SubmissionId,
    ) -> RhiResult<Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>>> {
        self.check_lost()?;
        let submissions = self.submissions.lock();
        if submissions
            .latest_submitted
            .is_none_or(|latest| target > latest)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "submission wait",
                reason: format!(
                    "submission {} was not submitted by this device",
                    target.get()
                ),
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
            command_buffer.waitUntilCompleted();
        }
        self.reap_completed()?;
        let submissions = self.submissions.lock();
        Ok(SubmissionProgress {
            latest_submitted: submissions.latest_submitted,
            latest_completed: submissions.latest_completed,
        })
    }

    pub(crate) fn map_buffer_impl<'a>(
        &'a self,
        request: BufferReadback,
        mut visit: BufferVisit<'a>,
    ) -> RhiFuture<'a, RhiResult<()>> {
        Box::pin(async move { self.map_buffer_sync(request, &mut *visit) })
    }

    fn map_buffer_sync(
        &self,
        request: BufferReadback,
        visit: &mut dyn FnMut(&[u8]),
    ) -> RhiResult<()> {
        self.poll(PollMode::WaitFor(request.after))?;
        let source = self.serialized(|| self.buffers.lock().get(request.buffer).cloned())?;
        if !source
            .descriptor
            .usage
            .intersects(BufferUsages::MAP_READ | BufferUsages::COPY_SRC)
        {
            return Err(RhiError::UsageMismatch {
                reason: "buffer readback requires MAP_READ or COPY_SRC usage".to_string(),
            });
        }
        let size = request
            .range
            .end
            .checked_sub(request.range.start)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: "range is reversed".to_string(),
            })?;
        if request.range.end > source.descriptor.size {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: "range exceeds the buffer".to_string(),
            });
        }
        if size == 0 {
            visit(&[]);
            return Ok(());
        }
        match source.value.storageMode() {
            MTLStorageMode::Shared => {
                let progress = self.poll(PollMode::Poll)?;
                if let Some(wait_for) = progress
                    .latest_submitted
                    .filter(|latest| *latest > request.after)
                {
                    self.poll(PollMode::WaitFor(wait_for))?;
                }
                visit_bytes(&source, request.range.start..request.range.end, visit)?;
                return Ok(());
            }
            MTLStorageMode::Managed => {
                let command_buffer = self.serialized(|| {
                    let command_buffer =
                        self.queue
                            .commandBuffer()
                            .ok_or_else(|| {
                                RhiError::DeviceLost {
                                    reason:
                                        "Metal could not create a managed-buffer synchronization command buffer"
                                            .to_string(),
                                }
                            })?;
                    let encoder =
                        command_buffer
                            .blitCommandEncoder()
                            .ok_or_else(|| RhiError::DeviceLost {
                                reason:
                                    "Metal could not create a managed-buffer synchronization encoder"
                                        .to_string(),
                            })?;
                    encoder.synchronizeResource(ProtocolObject::from_ref(&*source.value));
                    encoder.endEncoding();
                    command_buffer.commit();
                    Ok::<_, RhiError>(command_buffer)
                })?;
                command_buffer.waitUntilCompleted();
                check_command_buffer(&command_buffer)?;
                visit_bytes(&source, request.range.start..request.range.end, visit)?;
                return Ok(());
            }
            _ => {}
        }
        if !source.descriptor.usage.contains(BufferUsages::COPY_SRC) {
            return Err(RhiError::UsageMismatch {
                reason: "private Metal buffers require COPY_SRC for readback".to_string(),
            });
        }
        let value = self
            .native
            .newBufferWithLength_options(size as usize, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: format!("Metal could not allocate {size} readback bytes"),
            })?;
        let destination = NativeBuffer {
            value,
            descriptor: Arc::new(acacia_rhi::BufferDescriptor {
                label: Some("Metal readback staging".to_string()),
                size,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                memory: MemoryIntent::CpuReadback,
            }),
            last_submission: None,
        };
        let command_buffer = self.serialized(|| {
            let command_buffer =
                self.queue
                    .commandBuffer()
                    .ok_or_else(|| RhiError::DeviceLost {
                        reason: "Metal could not create a readback command buffer".to_string(),
                    })?;
            let encoder =
                command_buffer
                    .blitCommandEncoder()
                    .ok_or_else(|| RhiError::DeviceLost {
                        reason: "Metal could not create a readback blit encoder".to_string(),
                    })?;
            // SAFETY: the range lies inside the source, checked above, and the destination was
            // allocated `size` bytes long.
            unsafe {
                encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                    &source.value,
                    request.range.start as usize,
                    &destination.value,
                    0,
                    size as usize,
                );
            }
            encoder.endEncoding();
            command_buffer.commit();
            Ok::<_, RhiError>(command_buffer)
        })?;
        command_buffer.waitUntilCompleted();
        check_command_buffer(&command_buffer)?;
        visit_bytes(&destination, 0..size, visit)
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
                        let mut completed =
                            submissions.inflight.pop_front().expect("front was present");
                        tracing::trace!(target: "acacia_rhi_metal::surface", submission = completed.id.get(),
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
        let completed = completed.map(SubmissionId::get).unwrap_or(0);
        self.deferred.lock().retain(|object| {
            object
                .retire_after
                .is_some_and(|submission| submission.get() > completed)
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
        Ok(submission_completed(
            last,
            self.submissions.lock().latest_completed,
        ))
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
pub(crate) fn submission_completed(
    last: Option<SubmissionId>,
    latest_completed: Option<SubmissionId>,
) -> bool {
    last.is_none_or(|last| latest_completed.is_some_and(|completed| completed >= last))
}

/// The CPU-visible bytes of `range` in `buffer`, or None when the range is reversed, runs past
/// the end of the buffer, or the buffer's storage is out of the CPU's reach.
///
/// Reading or writing through the pointer is the caller's to order against the GPU and other
/// threads.
pub(super) fn buffer_bytes(
    buffer: &ProtocolObject<dyn MTLBuffer>,
    range: Range<usize>,
) -> Option<NonNull<[u8]>> {
    let reachable = matches!(
        buffer.storageMode(),
        MTLStorageMode::Shared | MTLStorageMode::Managed
    );
    if !reachable || range.start > range.end || range.end > buffer.length() {
        return None;
    }
    let start = buffer
        .contents()
        .cast::<u8>()
        .as_ptr()
        .wrapping_add(range.start);
    NonNull::new(std::ptr::slice_from_raw_parts_mut(start, range.len()))
}

/// Shows `visit` the bytes of `range` in `buffer`, which the GPU has finished writing.
fn visit_bytes(
    buffer: &NativeBuffer,
    range: Range<u64>,
    visit: &mut dyn FnMut(&[u8]),
) -> RhiResult<()> {
    let bytes =
        buffer_bytes(&buffer.value, range.start as usize..range.end as usize).ok_or_else(|| {
            RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: "range exceeds the buffer".to_string(),
            }
        })?;
    // SAFETY: the bytes lie inside the buffer, and the caller waited for every submission it
    // was asked to observe. Nothing in this backend writes the range while `visit` borrows it
    // unless the RHI caller submits a write to it from another thread meanwhile; the RHI
    // leaves that ordering to its caller.
    visit(unsafe { bytes.as_ref() });
    Ok(())
}

fn check_command_buffer(
    command_buffer: &objc2::runtime::ProtocolObject<dyn MTLCommandBuffer>,
) -> RhiResult<()> {
    if command_buffer.status() == MTLCommandBufferStatus::Completed {
        Ok(())
    } else {
        Err(RhiError::DeviceLost {
            reason: command_buffer.error().map_or_else(
                || {
                    format!(
                        "Metal command buffer ended with status {:?}",
                        command_buffer.status()
                    )
                },
                |error| error.to_string(),
            ),
        })
    }
}

#[cfg(test)]
#[path = "../tests/macos/submission/mod.rs"]
mod tests;
