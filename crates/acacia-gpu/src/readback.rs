use acacia_ecs::Resource;
use std::sync::mpsc::{self, TryRecvError};
use std::sync::Mutex;

use crate::device::GpuDevice;
use crate::handle::Handle;
use crate::slot_map::SlotMap;

/// Status of a GPU readback request.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadbackStatus {
    Pending = 0,
    Done = 1,
    Error = 2,
}

impl ReadbackStatus {
    /// Try to convert a u8 discriminant to a status variant.
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Pending),
            1 => Some(Self::Done),
            2 => Some(Self::Error),
            _ => None,
        }
    }
}

/// A readback request entry.
pub struct ReadbackRequest {
    pub status: ReadbackStatus,
    pub data: Option<Vec<u8>>,
    pending: Option<PendingGpuReadback>,
}

struct PendingGpuReadback {
    staging: wgpu::Buffer,
    requested_size: usize,
    receiver: Mutex<mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
}

pub type ReadbackHandle = Handle<ReadbackRequest>;

/// Registry for GPU readback requests.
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

    /// Request an immediate CPU-side readback result.
    pub fn request_buffer(&mut self, buffer_data: &[u8]) -> ReadbackHandle {
        let request = ReadbackRequest {
            status: ReadbackStatus::Done,
            data: Some(buffer_data.to_vec()),
            pending: None,
        };
        self.requests.insert(request)
    }

    /// Request an asynchronous GPU readback from a buffer.
    pub fn request_gpu_buffer(
        &mut self,
        gpu: &GpuDevice,
        source: &wgpu::Buffer,
        size: u64,
    ) -> ReadbackHandle {
        let copy_size = align_copy_size(size);
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("async_gpu_readback"),
            size: copy_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("async_gpu_readback"),
            });
        encoder.copy_buffer_to_buffer(source, 0, &staging, 0, copy_size);
        gpu.submit(encoder.finish());

        let slice = staging.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        self.requests.insert(ReadbackRequest {
            status: ReadbackStatus::Pending,
            data: None,
            pending: Some(PendingGpuReadback {
                staging,
                requested_size: size as usize,
                receiver: Mutex::new(receiver),
            }),
        })
    }

    /// Poll the status of a readback request.
    pub fn poll(
        &mut self,
        handle: ReadbackHandle,
        gpu: Option<&GpuDevice>,
    ) -> Option<ReadbackStatus> {
        if let Some(gpu) = gpu {
            gpu.device()
                .poll(wgpu::PollType::Poll)
                .expect("device poll");
        }
        let req = self.requests.get_mut(handle).ok()?;
        if req.status == ReadbackStatus::Pending {
            poll_pending_request(req);
        }
        Some(req.status)
    }

    /// Get the readback data. Only valid when status is `Done`.
    pub fn get_data(&self, handle: ReadbackHandle) -> Option<&[u8]> {
        let req = self.requests.get(handle).ok()?;
        if req.status != ReadbackStatus::Done {
            return None;
        }
        req.data.as_deref()
    }

    /// Release a readback request, freeing its data. Returns true if it existed.
    pub fn release(&mut self, handle: ReadbackHandle) -> bool {
        self.requests.remove(handle).is_ok()
    }
}

fn poll_pending_request(req: &mut ReadbackRequest) {
    let Some(pending) = req.pending.as_ref() else {
        return;
    };
    let status = match pending.receiver.lock().unwrap().try_recv() {
        Ok(Ok(())) => ReadbackStatus::Done,
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => ReadbackStatus::Error,
        Err(TryRecvError::Empty) => ReadbackStatus::Pending,
    };

    match status {
        ReadbackStatus::Done => {
            let slice = pending.staging.slice(..);
            {
                let mapped = slice.get_mapped_range();
                req.data = Some(mapped[..pending.requested_size].to_vec());
            }
            pending.staging.unmap();
            req.pending = None;
            req.status = ReadbackStatus::Done;
        }
        ReadbackStatus::Error => {
            req.pending = None;
            req.status = ReadbackStatus::Error;
        }
        ReadbackStatus::Pending => {}
    }
}

fn align_copy_size(size: u64) -> u64 {
    (size + 3) & !3
}

/// Synchronously read back an RGBA8 texture into a tightly packed CPU buffer.
///
/// Copies `texture` (mip 0, origin 0, 2D) into a staging buffer with
/// 256-byte-aligned rows as required by `copy_texture_to_buffer`, maps the
/// staging buffer, and strips the per-row padding into a `Vec<u8>` of exactly
/// `width * height * 4` bytes (row-major, 4 bytes per pixel).
///
/// This blocks the calling thread until the copy completes
/// (`Maintain::Wait`). The texture must have been created with
/// `TextureUsages::COPY_SRC`. Format is assumed to be a 4-byte-per-texel RGBA8
/// variant.
pub fn read_texture_rgba8(
    gpu: &GpuDevice,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Vec<u8> {
    const BYTES_PER_PIXEL: u32 = 4;
    const ALIGN: u32 = 256;

    let unpadded_bytes_per_row = width * BYTES_PER_PIXEL;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(ALIGN) * ALIGN;

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("read_texture_rgba8"),
        size: (padded_bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("read_texture_rgba8"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (sender, receiver) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");
    receiver
        .recv()
        .expect("readback channel disconnected")
        .expect("texture readback map failed");

    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
    for row in 0..height as usize {
        let start = row * padded_bytes_per_row as usize;
        let end = start + unpadded_bytes_per_row as usize;
        out.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    staging.unmap();

    out
}

impl Default for ReadbackRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_request_buffer_immediately_done() {
        let mut reg = ReadbackRegistry::new();
        let data = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let h = reg.request_buffer(&data);
        assert_eq!(reg.poll(h, None), Some(ReadbackStatus::Done));
        assert_eq!(reg.get_data(h).unwrap(), &data[..]);
    }

    #[test]
    fn release_frees_request() {
        let mut reg = ReadbackRegistry::new();
        let h = reg.request_buffer(&[1, 2, 3, 4]);
        assert!(reg.release(h));
        assert_eq!(reg.poll(h, None), None);
        assert!(reg.get_data(h).is_none());
    }

    #[test]
    fn double_release_returns_false() {
        let mut reg = ReadbackRegistry::new();
        let h = reg.request_buffer(&[1, 2]);
        assert!(reg.release(h));
        assert!(!reg.release(h));
    }

    #[test]
    fn stale_handle_after_reuse() {
        let mut reg = ReadbackRegistry::new();
        let h1 = reg.request_buffer(&[1, 2, 3, 4]);
        reg.release(h1);
        let h2 = reg.request_buffer(&[5, 6, 7, 8]);
        assert_eq!(reg.poll(h1, None), None);
        assert_eq!(reg.get_data(h2).unwrap(), &[5, 6, 7, 8]);
    }

    #[test]
    fn multiple_concurrent_requests() {
        let mut reg = ReadbackRegistry::new();
        let h1 = reg.request_buffer(&[1, 2]);
        let h2 = reg.request_buffer(&[3, 4]);
        let h3 = reg.request_buffer(&[5, 6]);
        assert_eq!(reg.get_data(h1).unwrap(), &[1, 2]);
        assert_eq!(reg.get_data(h2).unwrap(), &[3, 4]);
        assert_eq!(reg.get_data(h3).unwrap(), &[5, 6]);
        reg.release(h2);
        assert_eq!(reg.get_data(h1).unwrap(), &[1, 2]);
        assert!(reg.get_data(h2).is_none());
        assert_eq!(reg.get_data(h3).unwrap(), &[5, 6]);
    }

    #[test]
    fn status_from_u8() {
        assert_eq!(ReadbackStatus::from_u8(0), Some(ReadbackStatus::Pending));
        assert_eq!(ReadbackStatus::from_u8(1), Some(ReadbackStatus::Done));
        assert_eq!(ReadbackStatus::from_u8(2), Some(ReadbackStatus::Error));
        assert_eq!(ReadbackStatus::from_u8(3), None);
    }

    #[test]
    fn empty_buffer_readback() {
        let mut reg = ReadbackRegistry::new();
        let h = reg.request_buffer(&[]);
        assert_eq!(reg.poll(h, None), Some(ReadbackStatus::Done));
        assert_eq!(reg.get_data(h).unwrap(), &[] as &[u8]);
    }

    #[test]
    fn gpu_buffer_readback_eventually_done() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut buffers = crate::BufferStore::new();
        let source = buffers.create_init(
            gpu,
            "readback_source",
            &[1, 2, 3, 4],
            wgpu::BufferUsages::COPY_SRC,
        );
        let mut reg = ReadbackRegistry::new();
        let handle = reg.request_gpu_buffer(gpu, buffers.get(source).unwrap(), 4);

        assert_eq!(
            poll_until_done(&mut reg, handle, gpu),
            Some(ReadbackStatus::Done)
        );
        assert_eq!(reg.get_data(handle), Some(&[1, 2, 3, 4][..]));
    }

    #[test]
    fn gpu_buffer_readback_truncates_padded_copy() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut buffers = crate::BufferStore::new();
        let source = buffers.create_init(
            gpu,
            "readback_source",
            &[1, 2, 3, 0],
            wgpu::BufferUsages::COPY_SRC,
        );
        let mut reg = ReadbackRegistry::new();
        let handle = reg.request_gpu_buffer(gpu, buffers.get(source).unwrap(), 3);

        assert_eq!(
            poll_until_done(&mut reg, handle, gpu),
            Some(ReadbackStatus::Done)
        );
        assert_eq!(reg.get_data(handle), Some(&[1, 2, 3][..]));
    }

    fn poll_until_done(
        reg: &mut ReadbackRegistry,
        handle: ReadbackHandle,
        gpu: &GpuDevice,
    ) -> Option<ReadbackStatus> {
        for _ in 0..64 {
            gpu.device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            std::thread::yield_now();
            match reg.poll(handle, Some(gpu)) {
                Some(ReadbackStatus::Pending) => continue,
                status => return status,
            }
        }
        reg.poll(handle, Some(gpu))
    }
}
