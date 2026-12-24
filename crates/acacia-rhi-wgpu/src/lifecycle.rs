use std::{
    collections::HashSet,
    future::poll_fn,
    sync::{Arc, atomic::Ordering},
    task::{Poll, Waker},
};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    sync::{atomic::AtomicU64, mpsc},
    thread::{self, JoinHandle},
};

use parking_lot::Mutex;

use acacia_rhi::{
    BufferReadback, BufferUsages, BufferVisit, DescriptorValidationError, ObjectHandle, PollMode, RhiError, RhiFuture,
    RhiResult, SubmissionId, SubmissionProgress,
};

use crate::device::{DeferredObject, DeferredResource, WgpuDevice};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct MapPoller {
    worker: Mutex<Option<MapPollerWorker>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct MapPollerWorker {
    jobs: Option<mpsc::Sender<MapWaitJob>>,
    thread: Option<JoinHandle<()>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct MapWaitJob {
    device: wgpu::Device,
    completed_submission: Arc<AtomicU64>,
    required_after: u64,
    target: Option<(u64, wgpu::SubmissionIndex)>,
    fallback: Option<(u64, wgpu::SubmissionIndex)>,
    completion: Arc<Mutex<MapCompletion>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl MapPoller {
    pub(crate) const fn new() -> Self {
        Self {
            worker: Mutex::new(None),
        }
    }

    fn enqueue(&self, job: MapWaitJob) -> RhiResult<()> {
        let mut guard = self.worker.lock();
        if guard.is_none() {
            let (sender, receiver) = mpsc::channel::<MapWaitJob>();
            let thread = thread::Builder::new()
                .name("wgpu-map-poller".to_string())
                .spawn(move || {
                    for job in receiver {
                        run_map_wait_job(job);
                    }
                })
                .map_err(|error| RhiError::Backend {
                    backend: acacia_rhi::BackendId::WGPU,
                    code: "map_poller_spawn".into(),
                    message: error.to_string(),
                })?;
            *guard = Some(MapPollerWorker {
                jobs: Some(sender),
                thread: Some(thread),
            });
        }
        let sent = guard
            .as_ref()
            .and_then(|worker| worker.jobs.as_ref())
            .is_some_and(|sender| sender.send(job).is_ok());
        if !sent {
            return Err(RhiError::Backend {
                backend: acacia_rhi::BackendId::WGPU,
                code: "map_poller_closed".into(),
                message: "wgpu buffer map poller stopped unexpectedly".into(),
            });
        }
        Ok(())
    }

    fn shutdown(&mut self) {
        if let Some(mut worker) = self.worker.get_mut().take() {
            drop(worker.jobs.take());
            if let Some(thread) = worker.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_map_wait_job(job: MapWaitJob) {
    let outcome = (|| -> Result<(), wgpu::PollError> {
        if let Some((id, native)) = job.target
            && !job.completion.lock().aborted()
            && job.completed_submission.load(Ordering::Acquire) < id
        {
            job.device.poll(wgpu::PollType::Wait {
                submission_index: Some(native),
                timeout: None,
            })?;
            job.completed_submission.fetch_max(id, Ordering::Release);
        }
        if job.completion.lock().map_result.is_none()
            && let Some((id, native)) = job.fallback
        {
            if job.completed_submission.load(Ordering::Acquire) < id {
                job.device.poll(wgpu::PollType::Wait {
                    submission_index: Some(native),
                    timeout: None,
                })?;
                job.completed_submission.fetch_max(id, Ordering::Release);
            } else {
                job.device.poll(wgpu::PollType::Poll)?;
            }
        }
        if job.completion.lock().map_result.is_none() {
            job.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })?;
        }
        Ok(())
    })();

    let waker = {
        let mut state = job.completion.lock();
        match outcome {
            Ok(()) => {
                if job.completed_submission.load(Ordering::Acquire) >= job.required_after {
                    state.after_complete = true;
                }
                if state.after_complete && state.map_result.is_some() {
                    state.waker.take()
                } else {
                    None
                }
            }
            Err(error) => {
                if state.poll_error.is_none() {
                    state.poll_error = Some(poll_error(error));
                }
                state.waker.take()
            }
        }
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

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

    // Assumes `api_gate` is already held by the caller.
    pub(crate) fn poll_nonblocking_locked(&self) -> RhiResult<SubmissionProgress> {
        self.check_lost()?;
        let submissions = self.submissions.lock();
        let latest = submissions.latest_submitted;
        let status = self.device.poll(wgpu::PollType::Poll).map_err(poll_error)?;
        if status.is_queue_empty()
            && let Some(latest) = latest
        {
            self.completed_submission.fetch_max(latest.value(), Ordering::Release);
        }
        drop(submissions);
        Ok(self.retire_completed())
    }

    pub(crate) fn poll_impl(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        match mode {
            PollMode::Poll => self.serialized(|| self.poll_nonblocking_locked()),
            PollMode::WaitFor(requested) => {
                let wait_target: Option<wgpu::SubmissionIndex> = self.serialized(|| {
                    self.check_lost()?;
                    let submissions = self.submissions.lock();
                    let completed_before = self.completed_submission.load(Ordering::Acquire);
                    if requested.value() <= completed_before {
                        drop(submissions);
                        return Ok(None);
                    }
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
                        Ok(Some(native))
                    }
                })?;
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(native) = wait_target {
                    self.device
                        .poll(wgpu::PollType::Wait {
                            submission_index: Some(native),
                            timeout: None,
                        })
                        .map_err(poll_error)?;
                    self.completed_submission
                        .fetch_max(requested.value(), Ordering::Release);
                }
                #[cfg(target_arch = "wasm32")]
                let _ = wait_target;
                self.checkpoint_pipeline_cache(true);
                Ok(self.serialized(|| self.retire_completed()))
            }
        }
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
            let mut prepared = prepared?;
            let required_after = request.after.value();
            let slice = prepared.buffer.value.slice(request.range.clone());
            let completion = Arc::new(Mutex::new(MapCompletion {
                map_result: None,
                #[cfg(not(target_arch = "wasm32"))]
                poll_error: None,
                after_complete: self.completed_submission.load(Ordering::Acquire) >= required_after,
                waker: None,
            }));
            let mut started = false;
            #[cfg(not(target_arch = "wasm32"))]
            let mut target = prepared.target.take();
            #[cfg(not(target_arch = "wasm32"))]
            let mut fallback = prepared.fallback.take();

            poll_fn(|context| {
                if !started {
                    completion.lock().waker = Some(context.waker().clone());
                    let callback_completion = Arc::clone(&completion);
                    let callback_completed = Arc::clone(&self.completed_submission);
                    self.serialized(|| {
                        slice.map_async(wgpu::MapMode::Read, move |result| {
                            let mapped = result.map_err(|error| RhiError::Backend {
                                backend: acacia_rhi::BackendId::WGPU,
                                code: "buffer_map".into(),
                                message: error.to_string(),
                            });
                            let is_err = mapped.is_err();
                            let after_done = callback_completed.load(Ordering::Acquire) >= required_after;
                            let waker = {
                                let mut state = callback_completion.lock();
                                if after_done {
                                    state.after_complete = true;
                                }
                                state.map_result = Some(mapped);
                                if is_err || state.after_complete {
                                    state.waker.take()
                                } else {
                                    None
                                }
                            };
                            if let Some(waker) = waker {
                                waker.wake();
                            }
                        });
                        #[cfg(target_arch = "wasm32")]
                        if self.completed_submission.load(Ordering::Acquire) < required_after {
                            let work_done_completion = Arc::clone(&completion);
                            let work_done_counter = Arc::clone(&self.completed_submission);
                            self.queue.on_submitted_work_done(move || {
                                work_done_counter.fetch_max(required_after, Ordering::Release);
                                let waker = {
                                    let mut state = work_done_completion.lock();
                                    state.after_complete = true;
                                    if state.map_result.is_some() {
                                        state.waker.take()
                                    } else {
                                        None
                                    }
                                };
                                if let Some(waker) = waker {
                                    waker.wake();
                                }
                            });
                        }
                        prepared.lease.mapping_started = true;
                    });
                    started = true;

                    self.device.poll(wgpu::PollType::Poll).map_err(poll_error)?;

                    let completed_now = self.completed_submission.load(Ordering::Acquire);
                    let ready = {
                        let mut state = completion.lock();
                        if let Some(result) = state.take_outcome(completed_now, required_after) {
                            Some(result)
                        } else {
                            state.waker = Some(context.waker().clone());
                            None
                        }
                    };
                    if let Some(result) = ready {
                        return Poll::Ready(result);
                    }

                    #[cfg(not(target_arch = "wasm32"))]
                    self.map_poller.enqueue(MapWaitJob {
                        device: self.device.clone(),
                        completed_submission: Arc::clone(&self.completed_submission),
                        required_after,
                        target: target.take(),
                        fallback: fallback.take(),
                        completion: Arc::clone(&completion),
                    })?;

                    return Poll::Pending;
                }

                if completion.lock().map_result.is_none()
                    || self.completed_submission.load(Ordering::Acquire) < required_after
                {
                    let _ = self.device.poll(wgpu::PollType::Poll);
                }
                let completed_now = self.completed_submission.load(Ordering::Acquire);
                let mut state = completion.lock();
                if let Some(result) = state.take_outcome(completed_now, required_after) {
                    Poll::Ready(result)
                } else {
                    state.waker = Some(context.waker().clone());
                    Poll::Pending
                }
            })
            .await?;

            let mapped = slice.get_mapped_range().map_err(|error| RhiError::Backend {
                backend: acacia_rhi::BackendId::WGPU,
                code: "buffer_map".into(),
                message: error.to_string(),
            })?;
            visit(&mapped);
            drop(mapped);
            prepared.lease.finish();
            Ok(())
        })
    }

    fn prepare_readback(&self, request: &BufferReadback) -> RhiResult<PreparedReadback<'_>> {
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
        let submissions = self.submissions.lock();
        #[cfg(not(target_arch = "wasm32"))]
        let completed = self.completed_submission.load(Ordering::Acquire);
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
        #[cfg(not(target_arch = "wasm32"))]
        let target = if request.after.value() <= completed {
            None
        } else {
            Some((
                request.after.value(),
                submissions
                    .native_indices
                    .iter()
                    .find(|(id, _)| *id == request.after)
                    .map(|(_, index)| index.clone())
                    .ok_or_else(|| RhiError::Backend {
                        backend: acacia_rhi::BackendId::WGPU,
                        code: "submission_index_missing".into(),
                        message: format!(
                            "native index for submission {} is unavailable for readback",
                            request.after.value()
                        ),
                    })?,
            ))
        };
        #[cfg(not(target_arch = "wasm32"))]
        let fallback = match submissions.latest_submitted {
            Some(latest_id) if latest_id > request.after && latest_id.value() > completed => Some((
                latest_id.value(),
                submissions
                    .native_indices
                    .iter()
                    .find(|(id, _)| *id == latest_id)
                    .map(|(_, index)| index.clone())
                    .ok_or_else(|| RhiError::Backend {
                        backend: acacia_rhi::BackendId::WGPU,
                        code: "submission_index_missing".into(),
                        message: "latest native submission index is unavailable for readback".into(),
                    })?,
            )),
            _ => None,
        };
        drop(submissions);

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
        Ok(PreparedReadback {
            buffer,
            #[cfg(not(target_arch = "wasm32"))]
            target,
            #[cfg(not(target_arch = "wasm32"))]
            fallback,
            lease,
        })
    }
}

struct PreparedReadback<'a> {
    buffer: crate::device::NativeBuffer,
    #[cfg(not(target_arch = "wasm32"))]
    target: Option<(u64, wgpu::SubmissionIndex)>,
    #[cfg(not(target_arch = "wasm32"))]
    fallback: Option<(u64, wgpu::SubmissionIndex)>,
    lease: ReadbackLease<'a>,
}

impl Drop for crate::device::WgpuDeviceData {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.map_poller.shutdown();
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

pub(crate) struct MapCompletion {
    pub(crate) map_result: Option<RhiResult<()>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) poll_error: Option<RhiError>,
    pub(crate) after_complete: bool,
    pub(crate) waker: Option<Waker>,
}

impl MapCompletion {
    pub(crate) fn take_outcome(&mut self, completed_submission: u64, required_after: u64) -> Option<RhiResult<()>> {
        if completed_submission >= required_after {
            self.after_complete = true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(error) = self.poll_error.take() {
            return Some(Err(error));
        }
        match &self.map_result {
            Some(Err(_)) => self.map_result.take(),
            Some(Ok(())) if self.after_complete => self.map_result.take(),
            _ => None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn aborted(&self) -> bool {
        self.poll_error.is_some() || matches!(self.map_result, Some(Err(_)))
    }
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
