use acacia_gpu::api::Buffer;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::BufferDescriptor;
use acacia_rhi::BufferUsages;

use super::ProbeVolumeAtlas;

/// The single GPU representation of the compact atlas.
pub struct ProbeVolumeAtlasGpu {
    buffer: Buffer,
}

impl ProbeVolumeAtlasGpu {
    pub fn new(gpu: &GpuDevice, atlas: &ProbeVolumeAtlas) -> Result<Self, GpuError> {
        let size = checked_size(
            atlas,
            gpu.limits().max_storage_buffer_binding_size,
            gpu.limits().max_buffer_size,
        )?;
        let owner = Self {
            buffer: gpu.create_buffer(&BufferDescriptor::labeled(
                "probe_volume_atlas",
                size,
                BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            ))?,
        };
        owner.write(gpu, atlas)
    }

    /// Consumes the published owner. Any validation/write error retires it.
    pub fn upload(self, gpu: &GpuDevice, atlas: &ProbeVolumeAtlas) -> Result<Self, GpuError> {
        let size = checked_size(
            atlas,
            gpu.limits().max_storage_buffer_binding_size,
            gpu.limits().max_buffer_size,
        )?;
        if self.buffer.size() != size {
            return Self::new(gpu, atlas);
        }
        self.write(gpu, atlas)
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    fn write(self, gpu: &GpuDevice, atlas: &ProbeVolumeAtlas) -> Result<Self, GpuError> {
        // One write, without assuming that backend error handling is transactional.
        gpu.write_buffer(&self.buffer, 0, &atlas.gpu_bytes())?;
        Ok(self)
    }
}

pub(super) fn checked_size(
    atlas: &ProbeVolumeAtlas,
    max_binding_size: u64,
    max_buffer_size: u64,
) -> Result<u64, GpuError> {
    let size = atlas.buffer_size();
    if size > max_binding_size || size > max_buffer_size {
        return Err(GpuError::Command(format!(
            "probe volume atlas needs {size} bytes; storage binding limit {max_binding_size}, buffer limit {max_buffer_size}"
        )));
    }
    Ok(size)
}
