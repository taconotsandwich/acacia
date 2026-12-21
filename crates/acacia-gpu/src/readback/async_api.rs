//! Script-facing asynchronous GPU readback API.

use std::sync::Mutex;

use crate::device::GpuDevice;
use crate::render_texture::RenderTexture;

use super::TextureCopy;
use super::registry::{ReadbackEntry, ReadbackStatus, poll_pending_request};

/// Non-blocking GPU-to-CPU data readback entry point.
pub struct AsyncGpuReadback;

impl AsyncGpuReadback {
    /// Request an asynchronous GPU-to-CPU readback of `source`'s color texture.
    ///
    /// Returns `None` when `source` has no GPU backing texture, has zero
    /// dimensions, uses MSAA (`sample_count != 1`), or cannot submit the copy.
    pub fn request_texture(source: &RenderTexture) -> Option<GpuReadbackRequest> {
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
        let entry = ReadbackEntry::from_texture_copy(gpu, copy, false);
        Some(GpuReadbackRequest {
            gpu: Some(gpu.clone()),
            entry: Mutex::new(Some(entry)),
        })
    }
}

/// Handle to an in-flight asynchronous GPU readback request.
pub struct GpuReadbackRequest {
    gpu: Option<GpuDevice>,
    entry: Mutex<Option<ReadbackEntry>>,
}

impl GpuReadbackRequest {
    /// Poll the underlying GPU device and worker thread, returning `true` once
    /// the readback has completed with pixel data available.
    pub fn done(&self) -> bool {
        self.poll_status() == Some(ReadbackStatus::Done)
    }

    /// Poll the underlying GPU device and worker thread, returning `true` when
    /// the readback failed.
    pub fn has_error(&self) -> bool {
        self.poll_status() == Some(ReadbackStatus::Error)
    }

    /// Return the tightly packed readback bytes once [`Self::done`] is `true`,
    /// or `None` while pending, failed, or released.
    pub fn get_data(&self) -> Option<Vec<u8>> {
        if let Some(gpu) = &self.gpu {
            let _ = gpu.poll();
        }
        let mut guard = self.entry.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = guard.as_mut()?;
        if entry.status == ReadbackStatus::Pending {
            poll_pending_request(entry);
        }
        if entry.status == ReadbackStatus::Done {
            entry.data.clone()
        } else {
            None
        }
    }

    /// Release the readback request and free any buffered readback data.
    pub fn release(&mut self) {
        let mut guard = self.entry.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = None;
        drop(guard);
        self.gpu = None;
    }

    fn poll_status(&self) -> Option<ReadbackStatus> {
        if let Some(gpu) = &self.gpu {
            let _ = gpu.poll();
        }
        let mut guard = self.entry.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = guard.as_mut()?;
        if entry.status == ReadbackStatus::Pending {
            poll_pending_request(entry);
        }
        Some(entry.status)
    }
}
