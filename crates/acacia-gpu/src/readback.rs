use std::sync::mpsc::{self, TryRecvError};
use std::sync::Mutex;

use acacia_ecs::Resource;

use crate::api::{
    Buffer, BufferDescriptor, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo,
    Texture,
};
use crate::device::GpuDevice;
use crate::handle::Handle;
use crate::slot_map::SlotMap;
use crate::{
    BufferUsages, Extent3d, Origin3d, TexelCopyBufferLayout, TextureAspect,
    COPY_BYTES_PER_ROW_ALIGNMENT,
};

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
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("acacia-gpu-readback".to_string())
            .spawn(move || {
                let result = pollster::block_on(gpu.read_buffer(&source, 0..size, None))
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            })
            .expect("spawn Acacia readback worker");
        self.requests.insert(ReadbackRequest {
            status: ReadbackStatus::Pending,
            data: None,
            pending: Some(PendingGpuReadback {
                receiver: Mutex::new(receiver),
            }),
        })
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
            .then(|| request.data.as_deref())
            .flatten()
    }

    pub fn release(&mut self, handle: ReadbackHandle) -> bool {
        self.requests.remove(handle).is_ok()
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

pub fn read_texture_rgba8(gpu: &GpuDevice, texture: &Texture, width: u32, height: u32) -> Vec<u8> {
    const BYTES_PER_PIXEL: u32 = 4;
    let row_bytes = width * BYTES_PER_PIXEL;
    let padded_row_bytes =
        row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("read texture rgba8"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
        .expect("create texture readback buffer");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("read texture rgba8"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row_bytes),
                rows_per_image: Some(height),
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu
        .submit(encoder.finish())
        .expect("submit texture readback");
    let bytes = pollster::block_on(gpu.read_buffer(
        &staging,
        0..u64::from(padded_row_bytes) * u64::from(height),
        Some(submission),
    ))
    .expect("read texture staging buffer");
    let mut result = Vec::with_capacity((row_bytes * height) as usize);
    for row in 0..height as usize {
        let start = row * padded_row_bytes as usize;
        result.extend_from_slice(&bytes[start..start + row_bytes as usize]);
    }
    result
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
        let mut registry = ReadbackRegistry::new();
        let data = [1, 2, 3, 4];
        let handle = registry.request_buffer(&data);
        assert_eq!(registry.poll(handle, None), Some(ReadbackStatus::Done));
        assert_eq!(registry.get_data(handle), Some(data.as_slice()));
    }

    #[test]
    fn release_invalidates_request() {
        let mut registry = ReadbackRegistry::new();
        let handle = registry.request_buffer(&[1]);
        assert!(registry.release(handle));
        assert_eq!(registry.poll(handle, None), None);
    }
}
