use std::sync::Mutex;
use std::sync::mpsc::{self, TryRecvError};

use acacia_ecs::Resource;

use super::{BYTES_PER_PIXEL, TextureCopy};
use crate::api::{Buffer, Texture};
use crate::device::GpuDevice;
use crate::handle::Handle;
use crate::slot_map::SlotMap;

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

pub struct ReadbackRequest {
    pub status: ReadbackStatus,
    pub data: Option<Vec<u8>>,
    image_size: Option<(u32, u32)>,
    pending: Option<PendingGpuReadback>,
}

struct PendingGpuReadback {
    receiver: Mutex<mpsc::Receiver<Result<Vec<u8>, String>>>,
}

pub type ReadbackHandle = Handle<ReadbackRequest>;

pub struct ReadbackRegistry {
    requests: SlotMap<ReadbackRequest>,
}

impl Resource for ReadbackRegistry {}

impl ReadbackRegistry {
    pub fn new() -> Self {
        Self {
            requests: SlotMap::new("readback"),
        }
    }

    pub fn request_buffer(&mut self, buffer_data: &[u8]) -> ReadbackHandle {
        self.requests.insert(ReadbackRequest {
            status: ReadbackStatus::Done,
            data: Some(buffer_data.to_vec()),
            image_size: None,
            pending: None,
        })
    }

    pub fn request_gpu_buffer(
        &mut self,
        gpu: &GpuDevice,
        source: &Buffer,
        size: u64,
    ) -> ReadbackHandle {
        let gpu = gpu.clone();
        let source = source.clone();
        let mut request = ReadbackRequest::pending();
        request.wait_on_worker(move || {
            pollster::block_on(gpu.read_buffer(&source, 0..size, None))
                .map_err(|error| error.to_string())
        });
        self.requests.insert(request)
    }

    /// A request that stays pending, with nothing to read, until a texture is
    /// attached with [`Self::attach_texture`] or it is failed with
    /// [`Self::fail`].
    pub fn request_pending(&mut self) -> ReadbackHandle {
        self.requests.insert(ReadbackRequest::pending())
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
        request.image_size = Some((copy.width(), copy.height()));
        let gpu = gpu.clone();
        request.wait_on_worker(move || {
            let row_bytes = (copy.width() * BYTES_PER_PIXEL) as usize;
            let mut rows = vec![0; row_bytes * copy.height() as usize];
            pollster::block_on(copy.read_into(&gpu, &mut rows, row_bytes, bgra))
                .map(|()| rows)
                .map_err(|error| error.to_string())
        });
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

    pub fn poll(
        &mut self,
        handle: ReadbackHandle,
        gpu: Option<&GpuDevice>,
    ) -> Option<ReadbackStatus> {
        if let Some(gpu) = gpu {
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

impl ReadbackRequest {
    fn pending() -> Self {
        Self {
            status: ReadbackStatus::Pending,
            data: None,
            image_size: None,
            pending: None,
        }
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

fn poll_pending_request(request: &mut ReadbackRequest) {
    let result = {
        let Some(pending) = request.pending.as_ref() else {
            return;
        };
        pending.receiver.lock().unwrap().try_recv()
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
