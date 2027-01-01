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

use super::TextureCopy;
use super::registry::{ReadbackEntry, ReadbackHandle, ReadbackRegistry, ReadbackStatus, poll_pending_request};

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

    /// Poll the underlying GPU device and worker thread, returning `true` when
    /// the readback failed.
    pub fn has_error(&self) -> bool {
        self.poll_status() == ReadbackStatus::Error
    }

    /// The tightly packed readback bytes once [`Self::done`] is `true`, or
    /// `None` while the request is pending or failed.
    pub fn get_data(&self) -> Option<impl Iterator<Item = u8>> {
        self.with_data(<[u8]>::to_vec).map(Vec::into_iter)
    }

    /// Clear `out` and fill it with the readback bytes once [`Self::done`] is
    /// `true`. Returns whether there were bytes; `out` stays empty while the
    /// request is pending or failed.
    pub fn get_data_into(&self, out: &mut Vec<u8>) -> bool {
        out.clear();
        self.with_data(|data| out.extend_from_slice(data)).is_some()
    }

    /// Poll the request and run `read` on its bytes once it is done.
    fn with_data<R>(&self, read: impl FnOnce(&[u8]) -> R) -> Option<R> {
        let shared = self.polled_shared();
        if shared.entry.status == ReadbackStatus::Done {
            shared.entry.data.as_deref().map(read)
        } else {
            None
        }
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
                    Some((gpu, entry)) => {
                        shared.gpu = Some(gpu);
                        shared.entry = entry;
                    }
                    None => {
                        shared.entry.status = ReadbackStatus::Error;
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
                    Some((gpu, entry)) => {
                        let _ = readbacks.attach_entry(handle, &gpu, entry);
                    }
                    None => {
                        let _ = readbacks.fail(handle);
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
                    Some((gpu, entry)) => {
                        shared.gpu = Some(gpu);
                        shared.entry = entry;
                    }
                    None => {
                        shared.entry.status = ReadbackStatus::Error;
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
                    Some((gpu, entry)) => {
                        let _ = readbacks.attach_entry(handle, &gpu, entry);
                    }
                    None => {
                        let _ = readbacks.fail(handle);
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
) -> Option<(GpuDevice, ReadbackEntry)> {
    let gpu_buffer = compute_buffers.ensure_gpu_buffer(handle, gpu, buffers)?;
    let size = compute_buffers.get(handle)?.data.len() as u64;
    let source = buffers.get(gpu_buffer).ok()?;
    Some((gpu.clone(), ReadbackEntry::from_buffer_read(gpu, source, size)))
}

fn prepare_and_start_runtime_render_texture_copy(
    runtime_render_textures: &mut RuntimeRenderTextureRegistry,
    handle: Handle<RuntimeRenderTextureEntry>,
    gpu: &GpuDevice,
    textures: &mut TextureStore,
) -> Option<(GpuDevice, ReadbackEntry)> {
    let source = runtime_render_textures.get(handle)?;
    if source.width == 0
        || source.height == 0
        || source.state.sample_count != 1
        || !source.format.supports_render_texture()
    {
        return None;
    }
    if source.state.gpu_backing.is_none() {
        runtime_render_textures.ensure_gpu_target(handle, gpu, textures)?;
    }
    start_runtime_render_texture_copy(runtime_render_textures.get(handle)?)
}

fn start_runtime_render_texture_copy(source: &RuntimeRenderTextureEntry) -> Option<(GpuDevice, ReadbackEntry)> {
    if source.width == 0
        || source.height == 0
        || source.state.sample_count != 1
        || !source.format.supports_render_texture()
    {
        return None;
    }
    let (gpu, texture) = source.state.gpu_backing.as_ref()?;
    let bytes_per_pixel = u32::try_from(source.format.bytes_per_pixel()).ok()?;
    let copy = TextureCopy::submit_with_bpp(gpu, texture, source.width, source.height, bytes_per_pixel).ok()?;
    Some((gpu.clone(), ReadbackEntry::from_texture_copy(gpu, copy, false)))
}

#[cfg(test)]
#[path = "../tests/readback/async_api.rs"]
mod tests;
