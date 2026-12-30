use std::sync::Mutex;
use std::sync::mpsc::{self, TryRecvError};

use acacia_ecs::Resource;

use super::{BufferCopy, TextureCopy};
use crate::api::{Buffer, Texture};
use crate::device::GpuDevice;
use crate::dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use crate::slot_map::SlotMap;
use acacia_rhi::Handle;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadbackStatus {
    Pending = 0,
    Done = 1,
    Error = 2,
}

impl ReadbackStatus {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Pending),
            1 => Some(Self::Done),
            2 => Some(Self::Error),
            _ => None,
        }
    }
}

/// Registry-owned backing record for an asynchronous GPU readback slot.
pub struct ReadbackEntry {
    pub status: ReadbackStatus,
    pub data: Option<Vec<u8>>,
    image_size: Option<(u32, u32)>,
    pending: Option<PendingGpuReadback>,
}

struct PendingGpuReadback {
    receiver: Mutex<mpsc::Receiver<Result<Vec<u8>, String>>>,
}

pub type ReadbackHandle = Handle<ReadbackEntry>;

static FINALIZERS: FinalizerRouter<ReadbackEntry> = FinalizerRouter::new();

pub struct ReadbackRegistry {
    requests: SlotMap<ReadbackEntry>,
    dropped: RegisteredDroppedHandles<ReadbackEntry>,
    device: Option<GpuDevice>,
}

impl Resource for ReadbackRegistry {}

impl ReadbackRegistry {
    pub fn new() -> Self {
        let (dropped, first_gen, last_gen) = FINALIZERS.register();
        Self {
            requests: SlotMap::with_generation_range("readback", first_gen, last_gen),
            dropped,
            device: None,
        }
    }

    /// Shared queue of readback handles whose script owners dropped without
    /// calling `release`. The host drains and releases them in `PostRender`,
    /// in `ComputeRelease` and before fulfilling screen captures.
    pub fn dropped_handles(&self) -> DroppedHandles<ReadbackEntry> {
        self.dropped.handles()
    }

    /// Queue `handle` for release on the registry that created it, safe to
    /// call from threads with no bound world (such as the CLR finalizer thread).
    pub fn queue_finalized(handle: ReadbackHandle) -> FinalizeOutcome {
        FINALIZERS.queue_drop(handle)
    }

    /// Release every readback whose script owner dropped since the last drain.
    pub fn drain_dropped(&mut self) -> usize {
        let handles = self.dropped.take();
        let count = handles.len();
        for handle in handles {
            self.release(handle);
        }
        count
    }

    pub fn request_buffer(&mut self, buffer_data: &[u8]) -> ReadbackHandle {
        self.requests.insert(ReadbackEntry {
            status: ReadbackStatus::Done,
            data: Some(buffer_data.to_vec()),
            image_size: None,
            pending: None,
        })
    }

    pub fn request_gpu_buffer(&mut self, gpu: &GpuDevice, source: &Buffer, size: u64) -> ReadbackHandle {
        self.device = Some(gpu.clone());
        self.requests.insert(ReadbackEntry::from_buffer_read(gpu, source, size))
    }

    /// Submit a GPU-to-CPU copy of `width` x `height` pixels at `bytes_per_pixel`
    /// bytes per pixel from the first mip of `texture` (which must have `COPY_SRC`
    /// usage and `sample_count == 1`).
    ///
    /// The copy command is encoded and submitted before returning; mapping and
    /// unpadding into tightly packed top-to-bottom rows run on a worker thread.
    pub fn request_gpu_texture(
        &mut self,
        gpu: &GpuDevice,
        texture: &Texture,
        (width, height): (u32, u32),
        bytes_per_pixel: u32,
        swap_red_blue: bool,
    ) -> ReadbackHandle {
        self.device = Some(gpu.clone());
        let entry = match TextureCopy::submit_with_bpp(gpu, texture, width, height, bytes_per_pixel) {
            Ok(copy) => ReadbackEntry::from_texture_copy(gpu, copy, swap_red_blue),
            Err(_) => {
                let mut failed = ReadbackEntry::pending();
                failed.status = ReadbackStatus::Error;
                failed
            }
        };
        self.requests.insert(entry)
    }

    /// A request that stays pending, with nothing to read, until a texture is
    /// attached with [`Self::attach_texture`] or it is failed with
    /// [`Self::fail`].
    pub fn request_pending(&mut self) -> ReadbackHandle {
        self.requests.insert(ReadbackEntry::pending())
    }

    /// Fulfil the pending request `handle` with `width` x `height` pixels
    /// from the origin of the first mip of `texture`, a texture of four bytes
    /// per pixel with COPY_SRC usage. The request's data becomes tight
    /// top-to-bottom RGBA8 rows; `bgra` names a BGRA8 texture, whose red and
    /// blue are swapped to get there.
    ///
    /// The copy is encoded and submitted before this returns, so the caller
    /// may present `texture` right after. Only the wait for the copy, which
    /// strips the rows' padding, runs on a worker thread. A copy that cannot
    /// be submitted fails the request. False, doing nothing, when `handle` is
    /// not a pending request with nothing attached.
    pub fn attach_texture(
        &mut self,
        handle: ReadbackHandle,
        gpu: &GpuDevice,
        texture: &Texture,
        (width, height): (u32, u32),
        bgra: bool,
    ) -> bool {
        self.device = Some(gpu.clone());
        let Ok(request) = self.requests.get_mut(handle) else {
            return false;
        };
        if request.status != ReadbackStatus::Pending || request.pending.is_some() {
            return false;
        }
        let copy = match TextureCopy::submit(gpu, texture, width, height) {
            Ok(copy) => copy,
            Err(_) => {
                request.status = ReadbackStatus::Error;
                return true;
            }
        };
        request.attach_copy_worker(gpu, copy, bgra);
        true
    }

    /// Attach a submitted readback entry to the pending slot `handle`.
    /// Returns `false` when `handle` is gone or no longer pending.
    pub(crate) fn attach_entry(&mut self, handle: ReadbackHandle, gpu: &GpuDevice, entry: ReadbackEntry) -> bool {
        self.device = Some(gpu.clone());
        let Ok(request) = self.requests.get_mut(handle) else {
            return false;
        };
        if request.status != ReadbackStatus::Pending || request.pending.is_some() {
            return false;
        }
        *request = entry;
        true
    }

    /// Complete the pending request `handle` immediately with RGBA8 image
    /// `data` of `size`. False when there is no such request or it is no
    /// longer pending.
    pub fn complete_image(&mut self, handle: ReadbackHandle, size: (u32, u32), data: Vec<u8>) -> bool {
        let Ok(request) = self.requests.get_mut(handle) else {
            return false;
        };
        if request.status != ReadbackStatus::Pending {
            return false;
        }
        request.pending = None;
        request.image_size = Some(size);
        request.data = Some(data);
        request.status = ReadbackStatus::Done;
        true
    }

    /// Fail the pending request `handle`. False when there is no such
    /// request or it is no longer pending.
    pub fn fail(&mut self, handle: ReadbackHandle) -> bool {
        let Ok(request) = self.requests.get_mut(handle) else {
            return false;
        };
        if request.status != ReadbackStatus::Pending {
            return false;
        }
        request.pending = None;
        request.status = ReadbackStatus::Error;
        true
    }

    /// The status `handle` had when it was last polled, without polling it.
    pub fn status(&self, handle: ReadbackHandle) -> Option<ReadbackStatus> {
        self.requests.get(handle).ok().map(|request| request.status)
    }

    /// The width and height of the image a request reads, once a texture
    /// is attached to it.
    pub fn image_size(&self, handle: ReadbackHandle) -> Option<(u32, u32)> {
        self.requests.get(handle).ok()?.image_size
    }

    pub fn poll(&mut self, handle: ReadbackHandle, gpu: Option<&GpuDevice>) -> Option<ReadbackStatus> {
        if let Some(gpu) = gpu.or(self.device.as_ref()) {
            let _ = gpu.poll();
        }
        let request = self.requests.get_mut(handle).ok()?;
        if request.status == ReadbackStatus::Pending {
            poll_pending_request(request);
        }
        Some(request.status)
    }

    pub fn get_data(&self, handle: ReadbackHandle) -> Option<&[u8]> {
        let request = self.requests.get(handle).ok()?;
        (request.status == ReadbackStatus::Done)
            .then_some(request.data.as_deref())
            .flatten()
    }

    pub fn release(&mut self, handle: ReadbackHandle) -> bool {
        self.requests.remove(handle).is_ok()
    }
}

impl ReadbackEntry {
    pub(crate) fn pending() -> Self {
        Self {
            status: ReadbackStatus::Pending,
            data: None,
            image_size: None,
            pending: None,
        }
    }

    /// A request for the first `size` bytes of `source`. The GPU copy is
    /// encoded and submitted before returning so later writes or buffer
    /// destruction cannot race with it; only the map wait runs on a worker
    /// thread.
    pub(crate) fn from_buffer_read(gpu: &GpuDevice, source: &Buffer, size: u64) -> Self {
        let mut entry = Self::pending();
        match BufferCopy::submit(gpu, source, size) {
            Ok(copy) => {
                let gpu = gpu.clone();
                entry.wait_on_worker(move || pollster::block_on(copy.read(&gpu)).map_err(|error| error.to_string()));
            }
            Err(_) => entry.status = ReadbackStatus::Error,
        }
        entry
    }

    pub(crate) fn from_texture_copy(gpu: &GpuDevice, copy: TextureCopy, swap_red_blue: bool) -> Self {
        let mut entry = Self::pending();
        entry.attach_copy_worker(gpu, copy, swap_red_blue);
        entry
    }

    fn attach_copy_worker(&mut self, gpu: &GpuDevice, copy: TextureCopy, swap_red_blue: bool) {
        self.image_size = Some((copy.width(), copy.height()));
        let gpu = gpu.clone();
        self.wait_on_worker(move || {
            let row_bytes = (copy.width() as usize)
                .checked_mul(copy.bytes_per_pixel() as usize)
                .ok_or_else(|| "readback row byte count overflowed".to_owned())?;
            let total_bytes = row_bytes
                .checked_mul(copy.height() as usize)
                .ok_or_else(|| "readback byte count overflowed".to_owned())?;
            let mut rows = vec![0; total_bytes];
            pollster::block_on(copy.read_into(&gpu, &mut rows, row_bytes, swap_red_blue))
                .map(|()| rows)
                .map_err(|error| error.to_string())
        });
    }

    /// Run `read` on a worker thread, which the request polls for its data.
    /// A worker that cannot start, as on targets without threads, fails the
    /// request.
    fn wait_on_worker(&mut self, read: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("acacia-gpu-readback".to_string())
            .spawn(move || {
                let _ = sender.send(read());
            });
        match worker {
            Ok(_) => {
                self.pending = Some(PendingGpuReadback {
                    receiver: Mutex::new(receiver),
                });
            }
            Err(_) => self.status = ReadbackStatus::Error,
        }
    }
}

pub(crate) fn poll_pending_request(request: &mut ReadbackEntry) {
    let result = {
        let Some(pending) = request.pending.as_ref() else {
            return;
        };
        pending
            .receiver
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .try_recv()
    };
    match result {
        Ok(Ok(data)) => {
            request.data = Some(data);
            request.pending = None;
            request.status = ReadbackStatus::Done;
        }
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            request.pending = None;
            request.status = ReadbackStatus::Error;
        }
        Err(TryRecvError::Empty) => {}
    }
}

impl Default for ReadbackRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../tests/readback/registry/mod.rs"]
mod tests;
