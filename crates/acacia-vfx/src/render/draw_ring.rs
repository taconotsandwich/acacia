use acacia_gpu::{GpuDevice, GpuError};

use super::targets::VfxDrawUniform;

// ---------------------------------------------------------------------------
// Per-emitter draw uniforms
// ---------------------------------------------------------------------------

/// Bytes between consecutive slots of a dynamic-offset uniform ring: `size`
/// rounded up to the device's dynamic-offset `alignment`.
pub(crate) fn draw_slot_stride(size: u32, alignment: u32) -> u32 {
    if alignment <= 1 {
        size
    } else {
        size.div_ceil(alignment) * alignment
    }
}

/// This frame's [`VfxDrawUniform`]s, one slot per drawn emitter, bound at
/// `@group(2)` with each emitter's dynamic offset.
///
/// Each idle copy retains its bind group and uploaded contents.
pub(super) struct DrawUniformRing {
    buffer: acacia_gpu::StreamedBuffer,
    pub(super) bind_group: Option<acacia_gpu::api::BindGroup>,
    stride: u32,
    staging: Vec<u8>,
}

impl DrawUniformRing {
    pub(super) fn new(gpu: &GpuDevice) -> Self {
        let size = std::mem::size_of::<VfxDrawUniform>() as u32;
        Self {
            buffer: acacia_gpu::StreamedBuffer::new(
                "acacia.particles.draw_uniforms",
                acacia_rhi::BufferUsages::UNIFORM,
            ),
            bind_group: None,
            stride: draw_slot_stride(size, gpu.min_uniform_buffer_offset_alignment()),
            staging: Vec::new(),
        }
    }

    pub(super) fn offset(&self, slot: u32) -> u32 {
        slot * self.stride
    }

    pub(super) fn write(
        &mut self,
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::BindGroupLayout,
        uniforms: &[VfxDrawUniform],
    ) -> Result<(), GpuError> {
        self.bind_group = None;
        if uniforms.is_empty() {
            return Ok(());
        }
        let stride = self.stride as usize;
        self.staging.clear();
        self.staging.resize(uniforms.len() * stride, 0);
        for (slot, uniform) in self.staging.chunks_exact_mut(stride).zip(uniforms) {
            let bytes = bytemuck::bytes_of(uniform);
            slot[..bytes.len()].copy_from_slice(bytes);
        }
        self.bind_group = Some(self.buffer.upload_bound(gpu, &self.staging, |buffer| {
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("acacia.particles.draw_bg"),
                layout,
                entries: &[acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
                        buffer,
                        offset: 0,
                        size: {
                            let size = std::mem::size_of::<VfxDrawUniform>() as u64;
                            (size > 0).then_some(size)
                        },
                    }),
                }],
            })
        })?);
        Ok(())
    }
}
