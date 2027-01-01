//! Script-facing asynchronous GPU readback request.

use std::sync::{Arc, Mutex, MutexGuard};

use acacia_ecs::Resource;
use acacia_rhi::Handle;

#[cfg(feature = "compute")]
use crate::buffer_store::BufferStore;
#[cfg(feature = "compute")]
use crate::compute_buffer::{ComputeBufferHandle, ComputeBufferRegistry};
use crate::device::GpuDevice;
use crate::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
use crate::texture_store::TextureStore;

use super::registry::{ReadbackEntry, ReadbackHandle, ReadbackRegistry, ReadbackStatus, poll_pending_request};
use super::{ReadbackError, TextureCopy};

struct SharedReadback {
    gpu: Option<GpuDevice>,
    entry: ReadbackEntry,
}

/// Handle to an in-flight asynchronous GPU readback request. Dropping it
/// frees the request and its data.
pub struct GpuReadbackRequest {
    shared: Arc<Mutex<SharedReadback>>,
}

impl GpuReadbackRequest {
    fn queued() -> Self {
        Self::new(None, ReadbackEntry::pending())
    }

    fn new(gpu: Option<GpuDevice>, entry: ReadbackEntry) -> Self {
        Self {
            shared: Arc::new(Mutex::new(SharedReadback { gpu, entry })),
        }
    }

    /// Poll the underlying GPU device and worker thread, returning `true` once
    /// the readback has completed with its data available.
    pub fn done(&self) -> bool {
        self.poll_status() == ReadbackStatus::Done
    }

    /// Poll the underlying GPU device and worker thread, returning why the
    /// readback failed, or `None` while it is pending and once it is done.
    pub fn error(&self) -> Option<ReadbackError> {
        match self.poll_status() {
            ReadbackStatus::Failed(error) => Some(error),
            ReadbackStatus::Pending | ReadbackStatus::Done => None,
        }
    }

    /// The tightly packed readback bytes once [`Self::done`] is `true`. Fails
    /// with [`ReadbackError::NotReady`] while the request is pending and with
    /// [`Self::error`] once it has failed.
    pub fn get_data(&self) -> Result<Vec<u8>, ReadbackError> {
        self.polled_shared().entry.bytes().map(<[u8]>::to_vec)
    }

    /// Clear `out`, fill it with the bytes [`Self::get_data`] gives, and
    /// return how many there are. `out` stays as it was when there are none
    /// to give.
    pub fn get_data_into(&self, out: &mut Vec<u8>) -> Result<usize, ReadbackError> {
        let shared = self.polled_shared();
        let data = shared.entry.bytes()?;
        out.clear();
        out.extend_from_slice(data);
        Ok(data.len())
    }

    fn poll_status(&self) -> ReadbackStatus {
        self.polled_shared().entry.status
    }

    /// The request after polling the device (once submitted) and, while it is
    /// pending, its worker.
    fn polled_shared(&self) -> MutexGuard<'_, SharedReadback> {
        let mut shared = self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(gpu) = shared.gpu.as_ref() {
            let _ = gpu.poll();
        }
        if shared.entry.status == ReadbackStatus::Pending {
            poll_pending_request(&mut shared.entry);
        }
        shared
    }
}

enum ReadbackTarget {
    Script(Arc<Mutex<SharedReadback>>),
    Registry(ReadbackHandle),
}

/// A render texture readback waiting for the host to submit its GPU copy.
pub struct PendingTextureReadback {
    pub render_texture: Handle<RuntimeRenderTextureEntry>,
    target: ReadbackTarget,
}

/// Queue of render texture readback requests submitted by `GpuPlugin`.
pub struct TextureReadbackQueue {
    pending: Vec<PendingTextureReadback>,
}

impl Resource for TextureReadbackQueue {}

impl TextureReadbackQueue {
    pub fn new() -> Self {
        Self { pending: Vec::new() }
    }

    /// Queue a readback of `runtime_render_texture` for a Rust script without making
    /// any GPU call.
    ///
    /// The host submits the copy at frame end (`Phase::PostRender` on rendered
    /// frames, or `end_unrendered_frame` on update-only frames), after this
    /// frame's compute dispatches and rendering, so the request reads the
    /// picture of the frame in which it was asked for.
    pub fn enqueue(&mut self, render_texture: Handle<RuntimeRenderTextureEntry>) -> GpuReadbackRequest {
        let request = GpuReadbackRequest::queued();
        self.pending.push(PendingTextureReadback {
            render_texture,
            target: ReadbackTarget::Script(Arc::clone(&request.shared)),
        });
        request
    }

    /// Queue a readback of `runtime_render_texture` that fulfils a pending
    /// [`ReadbackRegistry`] slot at frame end (`Phase::PostRender` on rendered
    /// frames, or `end_unrendered_frame` on update-only frames), matching the
    /// Rust script path.
    pub fn enqueue_registry(&mut self, render_texture: Handle<RuntimeRenderTextureEntry>, handle: ReadbackHandle) {
        self.pending.push(PendingTextureReadback {
            render_texture,
            target: ReadbackTarget::Registry(handle),
        });
    }

    /// Number of queued requests waiting to be submitted.
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    /// Whether no requests are waiting to be submitted.
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Take all queued requests in submission order.
    pub fn drain(&mut self) -> Vec<PendingTextureReadback> {
        std::mem::take(&mut self.pending)
    }
}

impl Default for TextureReadbackQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Submit every queued render texture readback against `runtime_render_textures`,
/// allocating a GPU color target first if nothing has drawn to the texture
/// yet. Requests whose handle is gone, multisampled, zero-sized, or in an
/// unsupported format are marked failed without allocating a target.
pub fn execute_texture_readbacks(
    queue: &mut TextureReadbackQueue,
    runtime_render_textures: &mut RuntimeRenderTextureRegistry,
    mut readbacks: Option<&mut ReadbackRegistry>,
    gpu: &GpuDevice,
    textures: &mut TextureStore,
) {
    if let Some(readbacks) = readbacks.as_deref_mut()
        && !readbacks.dropped_handles().is_empty()
    {
        readbacks.drain_dropped();
    }
    for pending in queue.drain() {
        match pending.target {
            ReadbackTarget::Script(request) => {
                if Arc::strong_count(&request) == 1 {
                    continue;
                }
                let started = prepare_and_start_runtime_render_texture_copy(
                    runtime_render_textures,
                    pending.render_texture,
                    gpu,
                    textures,
                );
                let mut shared = request.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                match started {
                    Ok((gpu, entry)) => {
                        shared.gpu = Some(gpu);
                        shared.entry = entry;
                    }
                    Err(error) => {
                        shared.entry.status = ReadbackStatus::Failed(error);
                    }
                }
            }
            ReadbackTarget::Registry(handle) => {
                let Some(readbacks) = readbacks.as_deref_mut() else {
                    continue;
                };
                if readbacks.status(handle) != Some(ReadbackStatus::Pending) {
                    continue;
                }
                match prepare_and_start_runtime_render_texture_copy(
                    runtime_render_textures,
                    pending.render_texture,
                    gpu,
                    textures,
                ) {
                    Ok((gpu, entry)) => {
                        let _ = readbacks.attach_entry(handle, &gpu, entry);
                    }
                    Err(error) => {
                        let _ = readbacks.fail(handle, error);
                    }
                }
            }
        }
    }
}

/// A compute buffer readback waiting for the host to submit its GPU copy.
#[cfg(feature = "compute")]
pub struct PendingBufferReadback {
    pub buffer: ComputeBufferHandle,
    target: ReadbackTarget,
}

/// Queue of compute buffer readback requests submitted by `GpuComputePlugin`.
#[cfg(feature = "compute")]
pub struct BufferReadbackQueue {
    pending: Vec<PendingBufferReadback>,
}

#[cfg(feature = "compute")]
impl Resource for BufferReadbackQueue {}

#[cfg(feature = "compute")]
impl BufferReadbackQueue {
    pub fn new() -> Self {
        Self { pending: Vec::new() }
    }

    /// Queue a readback of `buffer` for a Rust script without making any GPU
    /// call. The host submits the copy at frame end (`Phase::PostRender` on
    /// rendered frames, or `end_unrendered_frame` on update-only frames),
    /// after this frame's compute dispatches and render graph passes.
    pub fn enqueue(&mut self, buffer: ComputeBufferHandle) -> GpuReadbackRequest {
        let request = GpuReadbackRequest::queued();
        self.pending.push(PendingBufferReadback {
            buffer,
            target: ReadbackTarget::Script(Arc::clone(&request.shared)),
        });
        request
    }

    /// Queue a readback of `buffer` that fulfils a pending [`ReadbackRegistry`]
    /// slot at frame end (`Phase::PostRender` on rendered frames, or
    /// `end_unrendered_frame` on update-only frames), matching the Rust script
    /// path.
    pub fn enqueue_registry(&mut self, buffer: ComputeBufferHandle, handle: ReadbackHandle) {
        self.pending.push(PendingBufferReadback {
            buffer,
            target: ReadbackTarget::Registry(handle),
        });
    }

    /// Number of queued requests waiting to be submitted.
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    /// Whether no requests are waiting to be submitted.
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Take all queued requests in submission order.
    pub fn drain(&mut self) -> Vec<PendingBufferReadback> {
        std::mem::take(&mut self.pending)
    }
}

#[cfg(feature = "compute")]
impl Default for BufferReadbackQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Submit every queued compute buffer readback against `compute_buffers`,
/// uploading dirty CPU data first when no dispatch already did. Requests whose
/// handle is gone are marked failed without submitting a copy.
#[cfg(feature = "compute")]
pub fn execute_buffer_readbacks(
    queue: &mut BufferReadbackQueue,
    compute_buffers: &mut ComputeBufferRegistry,
    mut readbacks: Option<&mut ReadbackRegistry>,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) {
    if let Some(readbacks) = readbacks.as_deref_mut()
        && !readbacks.dropped_handles().is_empty()
    {
        readbacks.drain_dropped();
    }
    for pending in queue.drain() {
        match pending.target {
            ReadbackTarget::Script(request) => {
                if Arc::strong_count(&request) == 1 {
                    continue;
                }
                let started = prepare_and_start_buffer_copy(compute_buffers, pending.buffer, gpu, buffers);
                let mut shared = request.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                match started {
                    Ok((gpu, entry)) => {
                        shared.gpu = Some(gpu);
                        shared.entry = entry;
                    }
                    Err(error) => {
                        shared.entry.status = ReadbackStatus::Failed(error);
                    }
                }
            }
            ReadbackTarget::Registry(handle) => {
                let Some(readbacks) = readbacks.as_deref_mut() else {
                    continue;
                };
                if readbacks.status(handle) != Some(ReadbackStatus::Pending) {
                    continue;
                }
                match prepare_and_start_buffer_copy(compute_buffers, pending.buffer, gpu, buffers) {
                    Ok((gpu, entry)) => {
                        let _ = readbacks.attach_entry(handle, &gpu, entry);
                    }
                    Err(error) => {
                        let _ = readbacks.fail(handle, error);
                    }
                }
            }
        }
    }
}

#[cfg(feature = "compute")]
fn prepare_and_start_buffer_copy(
    compute_buffers: &mut ComputeBufferRegistry,
    handle: ComputeBufferHandle,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> Result<(GpuDevice, ReadbackEntry), ReadbackError> {
    let size = compute_buffers
        .get(handle)
        .ok_or(ReadbackError::SourceDestroyed)?
        .data
        .len() as u64;
    let gpu_buffer = compute_buffers
        .ensure_gpu_buffer(handle, gpu, buffers)
        .ok_or(ReadbackError::GpuFailure)?;
    let source = buffers.get(gpu_buffer).map_err(|_| ReadbackError::GpuFailure)?;
    Ok((gpu.clone(), ReadbackEntry::from_buffer_read(gpu, source, size)))
}

/// Checks that the color texture of `source` can be read back, and returns the
/// bytes its tightly packed rows hold. The host checks this when it submits
/// the copy, and a caller that wants to know at once before it queues one.
pub fn check_texture_readback(source: &RuntimeRenderTextureEntry) -> Result<usize, ReadbackError> {
    if source.state.sample_count != 1 {
        return Err(ReadbackError::MultisampledTexture);
    }
    if !source.format.supports_render_texture() {
        return Err(ReadbackError::UnsupportedFormat);
    }
    (source.width as usize)
        .checked_mul(source.height as usize)
        .and_then(|pixels| pixels.checked_mul(source.format.bytes_per_pixel()))
        .filter(|&bytes| bytes > 0 && i32::try_from(bytes).is_ok())
        .ok_or(ReadbackError::UnsupportedSize)
}

fn prepare_and_start_runtime_render_texture_copy(
    runtime_render_textures: &mut RuntimeRenderTextureRegistry,
    handle: Handle<RuntimeRenderTextureEntry>,
    gpu: &GpuDevice,
    textures: &mut TextureStore,
) -> Result<(GpuDevice, ReadbackEntry), ReadbackError> {
    let source = runtime_render_textures
        .get(handle)
        .ok_or(ReadbackError::SourceDestroyed)?;
    check_texture_readback(source)?;
    if source.state.gpu_backing.is_none() {
        runtime_render_textures
            .ensure_gpu_target(handle, gpu, textures)
            .ok_or(ReadbackError::GpuFailure)?;
    }
    let source = runtime_render_textures
        .get(handle)
        .ok_or(ReadbackError::SourceDestroyed)?;
    start_runtime_render_texture_copy(source)
}

fn start_runtime_render_texture_copy(
    source: &RuntimeRenderTextureEntry,
) -> Result<(GpuDevice, ReadbackEntry), ReadbackError> {
    let (gpu, texture) = source.state.gpu_backing.as_ref().ok_or(ReadbackError::GpuFailure)?;
    let bytes_per_pixel =
        u32::try_from(source.format.bytes_per_pixel()).map_err(|_| ReadbackError::UnsupportedFormat)?;
    let copy = TextureCopy::submit_with_bpp(gpu, texture, source.width, source.height, bytes_per_pixel)
        .map_err(|_| ReadbackError::GpuFailure)?;
    Ok((gpu.clone(), ReadbackEntry::from_texture_copy(gpu, copy, false)))
}

#[cfg(test)]
#[path = "../tests/readback/async_api.rs"]
mod tests;
