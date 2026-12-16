use std::{
    collections::HashSet,
    future::poll_fn,
    sync::{Arc, atomic::Ordering},
    task::{Poll, Waker},
};

use parking_lot::Mutex;

use acacia_rhi::{
    BufferReadback, BufferUsages, BufferVisit, DescriptorValidationError, ObjectHandle, PollMode, RhiError, RhiFuture,
    RhiResult, SubmissionId, SubmissionProgress,
};

use crate::device::{DeferredObject, DeferredResource, WgpuDevice};

impl WgpuDevice {
    pub(crate) fn destroy_impl(&self, object: ObjectHandle) -> RhiResult<()> {
        self.check_lost()?;
        let submissions = self.submissions.lock();
        let retire_after = submissions.latest_submitted;
        let mut resources = Vec::new();
        match object {
            ObjectHandle::Buffer(handle) => {
                if self.active_readbacks.lock().contains(&handle.value()) {
                    return Err(RhiError::InvalidDescriptor {
                        object: "buffer",
                        reason: DescriptorValidationError::ReadbackBufferDestroyedWhileReserved,
                    });
                }
                resources.push(DeferredResource::Buffer(self.buffers.lock().remove(handle)?));
            }
            ObjectHandle::Texture(handle) => {
                let texture = self.textures.lock().get_cloned(handle)?;
                if texture.surface_frame.is_some() {
                    return Err(RhiError::Unsupported {
                        operation: "destroying an acquired surface texture directly",
                    });
                }
                resources.extend(
                    self.texture_views
                        .lock()
                        .remove_where(|view| view.texture == handle)
                        .into_iter()
                        .map(DeferredResource::TextureView),
                );
                resources.push(DeferredResource::Texture(self.textures.lock().remove(handle)?));
            }
            ObjectHandle::TextureView(handle) => {
                resources.push(DeferredResource::TextureView(self.texture_views.lock().remove(handle)?))
            }
            ObjectHandle::Sampler(handle) => {
                resources.push(DeferredResource::Sampler(self.samplers.lock().remove(handle)?))
            }
            ObjectHandle::Shader(handle) => {
                resources.push(DeferredResource::Shader(self.shaders.lock().remove(handle)?))
            }
            ObjectHandle::RenderPipeline(handle) => resources.push(DeferredResource::RenderPipeline(
                self.render_pipelines.lock().remove(handle)?,
            )),
            ObjectHandle::ComputePipeline(handle) => resources.push(DeferredResource::ComputePipeline(
                self.compute_pipelines.lock().remove(handle)?,
            )),
            ObjectHandle::BindGroup(handle) => {
                resources.push(DeferredResource::BindGroup(self.bind_groups.lock().remove(handle)?))
            }
            ObjectHandle::BindGroupLayout(handle) => resources.push(DeferredResource::BindGroupLayout(
                self.bind_group_layouts.lock().remove(handle)?,
            )),
            ObjectHandle::QuerySet(handle) => {
                resources.push(DeferredResource::QuerySet(self.query_sets.lock().remove(handle)?));
                self.timestamp_readbacks.lock().remove(&handle.value());
            }
            ObjectHandle::Surface(handle) => {
                if self.surface_frames.lock().any(|frame| frame.surface == handle) {
                    return Err(RhiError::InvalidDescriptor {
                        object: "surface",
                        reason: DescriptorValidationError::SurfaceHasAcquiredFrame,
                    });
                }
                resources.push(DeferredResource::Surface(self.surfaces.lock().remove(handle)?));
            }
        }
        let completed = self.completed_submission.load(Ordering::Acquire);
        if remains_deferred(retire_after, completed) {
            self.deferred
                .lock()
                .extend(resources.into_iter().map(|resource| DeferredObject {
                    retire_after,
                    _resource: resource,
                }));
        }
        Ok(())
    }

    pub(crate) fn poll_impl(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        self.check_lost()?;
        let submissions = self.submissions.lock();
        let completed_before = self.completed_submission.load(Ordering::Acquire);
        let native_mode = match mode {
            PollMode::Poll => Some(wgpu::PollType::Poll),
            PollMode::WaitFor(requested) if requested.value() <= completed_before => None,
            PollMode::WaitFor(requested) => {
                let latest = submissions.latest_submitted.map(SubmissionId::value).unwrap_or(0);
                if requested.value() > latest {
                    return Err(RhiError::InvalidDescriptor {
                        object: "submission wait",
                        reason: DescriptorValidationError::SubmissionNotSubmitted {
                            requested,
                            latest: submissions.latest_submitted,
                        },
                    });
                }
                #[cfg(target_arch = "wasm32")]
                return Err(RhiError::Unsupported {
                    operation: "synchronous submission waits on WebGPU",
                });
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let native = submissions
                        .native_indices
                        .iter()
                        .find(|(id, _)| *id == requested)
                        .map(|(_, index)| index.clone())
                        .ok_or_else(|| RhiError::Backend {
                            backend: acacia_rhi::BackendId::WGPU,
                            code: "submission_index_missing".into(),
                            message: format!(
                                "native index for submission {} was retired too early",
                                requested.value()
                            ),
                        })?;
                    Some(wgpu::PollType::Wait {
                        submission_index: Some(native),
                        timeout: None,
                    })
                }
            }
        };
        if let Some(native_mode) = native_mode {
            let status = self.device.poll(native_mode).map_err(poll_error)?;
            if let PollMode::WaitFor(requested) = mode {
                self.completed_submission
                    .fetch_max(requested.value(), Ordering::Release);
            } else if status.is_queue_empty()
                && let Some(latest) = submissions.latest_submitted
            {
                self.completed_submission.fetch_max(latest.value(), Ordering::Release);
            }
        }
        drop(submissions);
        if matches!(mode, PollMode::WaitFor(_)) {
            self.checkpoint_pipeline_cache(true);
        }
        Ok(self.retire_completed())
    }

    // Called with the API gate held. This only drains observed completions;
    // it never polls or waits for additional native work.
    fn retire_completed(&self) -> SubmissionProgress {
        let completed = self.completed_submission.load(Ordering::Acquire);
        let mut submissions = self.submissions.lock();
        while submissions
            .native_indices
            .front()
            .is_some_and(|(id, _)| id.value() <= completed)
        {
            submissions.native_indices.pop_front();
        }
        let latest_submitted = submissions.latest_submitted;
        drop(submissions);
        self.deferred
            .lock()
            .retain(|object| remains_deferred(object.retire_after, completed));
        SubmissionProgress {
            latest_submitted,
            latest_completed: SubmissionId::new(completed),
        }
    }

    pub(crate) fn map_buffer_impl<'a>(
        &'a self,
        request: BufferReadback,
        mut visit: BufferVisit<'a>,
    ) -> RhiFuture<'a, RhiResult<()>> {
        let prepared = self.prepare_readback(&request);
        Box::pin(async move {
            let (buffer, native_submission, mut lease) = prepared?;
            let slice = buffer.value.slice(request.range.clone());
            let completion = Arc::new(Mutex::new(MapCompletion {
                result: None,
                waker: None,
            }));
            let callback_completion = Arc::clone(&completion);
            self.serialized(|| {
                slice.map_async(wgpu::MapMode::Read, move |result| {
                    let mut completion = callback_completion.lock();
                    completion.result = Some(result);
                    if let Some(waker) = completion.waker.take() {
                        waker.wake();
                    }
                });
                lease.mapping_started = true;
                #[cfg(not(target_arch = "wasm32"))]
                self.device
                    .poll(wgpu::PollType::Wait {
                        submission_index: native_submission,
                        timeout: None,
                    })
                    .map_err(poll_error)?;
                // WebGPU resolves the mapping on the browser's event loop, so nothing waits
                // on the native submission there.
                #[cfg(target_arch = "wasm32")]
                let _ = native_submission;
                Ok::<(), RhiError>(())
            })?;
            poll_fn(|context| {
                let mut completion = completion.lock();
                if let Some(result) = completion.result.take() {
                    Poll::Ready(result)
                } else {
                    completion.waker = Some(context.waker().clone());
                    Poll::Pending
                }
            })
            .await
            .map_err(|error| RhiError::Backend {
                backend: acacia_rhi::BackendId::WGPU,
                code: "buffer_map".into(),
                message: error.to_string(),
            })?;
            let mapped = slice.get_mapped_range().map_err(|error| RhiError::Backend {
                backend: acacia_rhi::BackendId::WGPU,
                code: "buffer_map".into(),
                message: error.to_string(),
            })?;
            visit(&mapped);
            drop(mapped);
            lease.finish();
            Ok(())
        })
    }

    fn prepare_readback(
        &self,
        request: &BufferReadback,
    ) -> RhiResult<(
        crate::device::NativeBuffer,
        Option<wgpu::SubmissionIndex>,
        ReadbackLease<'_>,
    )> {
        self.check_lost()?;
        if request.range.start >= request.range.end || request.range.end.checked_sub(request.range.start).is_none() {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: DescriptorValidationError::BufferReadbackRangeEmptyOrReversed {
                    start: request.range.start,
                    end: request.range.end,
                },
            });
        }
        if !request.range.start.is_multiple_of(wgpu::MAP_ALIGNMENT)
            || !request.range.end.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: DescriptorValidationError::BufferReadbackRangeMisaligned {
                    start: request.range.start,
                    end: request.range.end,
                    start_alignment: wgpu::MAP_ALIGNMENT,
                    end_alignment: wgpu::COPY_BUFFER_ALIGNMENT,
                },
            });
        }
        let buffer = self.buffers.lock().get_cloned(request.buffer)?;
        if request.range.end > buffer.descriptor.size {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: DescriptorValidationError::BufferReadbackRangeExceedsBuffer {
                    end: request.range.end,
                    buffer_size: buffer.descriptor.size,
                },
            });
        }
        if !buffer.descriptor.usage.contains(BufferUsages::MAP_READ) {
            return Err(RhiError::UsageMismatch {
                reason: acacia_rhi::UsageMismatchError::ReadbackBufferMissingUsage {
                    required: BufferUsages::MAP_READ,
                    actual: buffer.descriptor.usage,
                },
            });
        }
        let completed = self.completed_submission.load(Ordering::Acquire);
        let submissions = self.submissions.lock();
        let latest = submissions.latest_submitted.map(SubmissionId::value).unwrap_or(0);
        if request.after.value() > latest {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: DescriptorValidationError::SubmissionNotSubmitted {
                    requested: request.after,
                    latest: submissions.latest_submitted,
                },
            });
        }
        let wait_for = submissions.latest_submitted;
        let native = if wait_for.is_none_or(|submitted| submitted.value() <= completed) {
            None
        } else {
            let wait_for = wait_for.ok_or_else(|| RhiError::Backend {
                backend: acacia_rhi::BackendId::WGPU,
                code: "submission_index_missing".into(),
                message: "latest submission disappeared during readback preparation".into(),
            })?;
            Some(
                submissions
                    .native_indices
                    .iter()
                    .find(|(id, _)| *id == wait_for)
                    .map(|(_, index)| index.clone())
                    .ok_or_else(|| RhiError::Backend {
                        backend: acacia_rhi::BackendId::WGPU,
                        code: "submission_index_missing".into(),
                        message: "latest native submission index is unavailable for readback".into(),
                    })?,
            )
        };
        if !reserve_readback_handle(&self.active_readbacks, request.buffer.value()) {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer readback",
                reason: DescriptorValidationError::BufferAlreadyHasActiveReadback,
            });
        }
        let lease = ReadbackLease {
            owner: self,
            handle: request.buffer.value(),
            buffer: buffer.value.clone(),
            mapping_started: false,
            reserved: true,
        };
        Ok((buffer, native, lease))
    }
}

impl Drop for crate::device::WgpuDeviceData {
    fn drop(&mut self) {
        // Cancel mappings before the native device fields are released. wgpu retains resources
        // used by submitted commands until their GPU work completes, even after cancellation.
        self.checkpoint_pipeline_cache(true);
        self.timestamp_readbacks.get_mut().clear();
    }
}

struct ReadbackLease<'a> {
    owner: &'a WgpuDevice,
    handle: u64,
    buffer: wgpu::Buffer,
    mapping_started: bool,
    reserved: bool,
}

impl ReadbackLease<'_> {
    fn finish(mut self) {
        self.release();
    }

    fn release(&mut self) {
        if !self.mapping_started && !self.reserved {
            return;
        }
        self.owner.serialized(|| {
            if self.mapping_started {
                self.buffer.unmap();
                self.mapping_started = false;
            }
            if self.reserved {
                self.owner.active_readbacks.lock().remove(&self.handle);
                self.reserved = false;
            }
            self.owner.retire_completed();
        });
    }
}

impl Drop for ReadbackLease<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

fn reserve_readback_handle(active: &Mutex<HashSet<u64>>, handle: u64) -> bool {
    active.lock().insert(handle)
}

struct MapCompletion {
    result: Option<Result<(), wgpu::BufferAsyncError>>,
    waker: Option<Waker>,
}

fn poll_error(error: wgpu::PollError) -> RhiError {
    RhiError::Backend {
        backend: acacia_rhi::BackendId::WGPU,
        code: "device_poll".into(),
        message: error.to_string(),
    }
}

pub(crate) fn remains_deferred(retire_after: Option<SubmissionId>, completed: u64) -> bool {
    retire_after.is_some_and(|id| id.value() > completed)
}

#[cfg(test)]
#[path = "tests/lifecycle/mod.rs"]
mod tests;
