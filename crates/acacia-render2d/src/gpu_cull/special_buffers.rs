//! Reusable GPU vertex instance buffers for masked sprites and [`crate::SpriteMask`]
//! draws owned by [`super::SpriteGpuCuller`].

use acacia_gpu::api::Buffer;
use acacia_gpu::{GpuDevice, GpuError, UploadSnapshot};
use acacia_rhi::{BufferDescriptor, BufferUsages};
use bytemuck::cast_slice;

use crate::instance::SpriteInstance;

/// Reusable grow-only vertex buffer for steady-state zero-allocation uploads of
/// `SpriteInstance` slices (masked sprites and sprite masks).
#[derive(Default)]
pub(crate) struct InstanceSliceBuffer {
    buffer: Option<Buffer>,
    capacity: usize,
    snapshot: UploadSnapshot,
    scratch: Vec<SpriteInstance>,
}

impl InstanceSliceBuffer {
    pub(crate) fn upload_instances(
        &mut self,
        gpu: &GpuDevice,
        label: &'static str,
        instances: impl ExactSizeIterator<Item = SpriteInstance>,
    ) -> Result<Option<(Buffer, u64)>, GpuError> {
        let needed = instances.len();
        if needed == 0 {
            return Ok(None);
        }
        if needed > self.capacity || self.buffer.is_none() {
            let cap = needed.next_power_of_two().max(16);
            let byte_len = (cap * std::mem::size_of::<SpriteInstance>()) as u64;
            let buffer = gpu.create_buffer(&BufferDescriptor::labeled(
                label,
                byte_len,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            ))?;
            self.buffer = Some(buffer);
            self.capacity = cap;
            self.snapshot.invalidate();
        }
        self.scratch.clear();
        self.scratch.reserve(needed);
        self.scratch.extend(instances);
        let buffer = self.buffer.as_ref().expect("instance slice buffer allocated");
        self.snapshot
            .write_if_changed(gpu, buffer, 0, cast_slice(&self.scratch))?;
        let used_bytes = (needed * std::mem::size_of::<SpriteInstance>()) as u64;
        Ok(Some((buffer.clone(), used_bytes)))
    }
}
