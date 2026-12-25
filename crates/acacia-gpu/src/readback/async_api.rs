//! Script-facing asynchronous GPU readback request.

use std::sync::{Mutex, MutexGuard};

#[cfg(feature = "compute")]
use crate::api::Buffer;
use crate::device::GpuDevice;
use crate::render_texture::RenderTextureEntry;

use super::TextureCopy;
use super::registry::{ReadbackEntry, ReadbackStatus, poll_pending_request};

/// Handle to an in-flight asynchronous GPU readback request. Dropping it
/// frees the request and its data.
pub struct GpuReadbackRequest {
    gpu: GpuDevice,
    entry: Mutex<ReadbackEntry>,
}

impl GpuReadbackRequest {
    /// A readback of the first `size` bytes of `source`, read on a worker
    /// thread.
    #[cfg(feature = "compute")]
    pub(crate) fn of_buffer(gpu: &GpuDevice, source: &Buffer, size: u64) -> Self {
        Self::new(gpu, ReadbackEntry::from_buffer_read(gpu, source, size))
    }

    /// A readback of `source`'s color texture, or `None` when `source` has
    /// no GPU backing texture, has zero dimensions, uses MSAA
    /// (`sample_count != 1`), or cannot submit the copy.
    pub(crate) fn of_render_texture(source: &RenderTextureEntry) -> Option<Self> {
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
        Some(Self::new(gpu, ReadbackEntry::from_texture_copy(gpu, copy, false)))
    }

    fn new(gpu: &GpuDevice, entry: ReadbackEntry) -> Self {
        Self {
            gpu: gpu.clone(),
            entry: Mutex::new(entry),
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
        let entry = self.polled_entry();
        if entry.status == ReadbackStatus::Done {
            entry.data.as_deref().map(read)
        } else {
            None
        }
    }

    fn poll_status(&self) -> ReadbackStatus {
        self.polled_entry().status
    }

    /// The request after polling the device and, while it is pending, its
    /// worker.
    fn polled_entry(&self) -> MutexGuard<'_, ReadbackEntry> {
        let _ = self.gpu.poll();
        let mut entry = self.entry.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if entry.status == ReadbackStatus::Pending {
            poll_pending_request(&mut entry);
        }
        entry
    }
}

#[cfg(test)]
#[path = "../tests/readback/async_api.rs"]
mod tests;
