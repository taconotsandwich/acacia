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
/// One buffer and one bind group serve every emitter, so a frame costs one
/// upload however many emitters draw. The buffer only grows; the bind group
/// is rebuilt when it does.
struct DrawUniformRing {
    buffer: acacia_gpu::api::Buffer,
    bind_group: acacia_gpu::api::BindGroup,
    /// Slots the buffer holds.
    capacity: u32,
    /// Bytes between consecutive slots.
    stride: u32,
    /// The bytes uploaded each frame, kept to avoid reallocating.
    staging: Vec<u8>,
}

impl DrawUniformRing {
    /// Slots allocated up front; most scenes never grow past it.
    const INITIAL_CAPACITY: u32 = 64;

    fn new(
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::BindGroupLayout,
        capacity: u32,
    ) -> Result<Self, GpuError> {
        let size = std::mem::size_of::<VfxDrawUniform>() as u32;
        let stride = draw_slot_stride(size, gpu.min_uniform_buffer_offset_alignment());
        let capacity = capacity.max(1);
        let buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
            label: Some("acacia.particles.draw_uniforms"),
            size: u64::from(capacity) * u64::from(stride),
            usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
        })?;
        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.draw_bg"),
            layout,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::Buffer(
                    acacia_gpu::api::BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        // One slot is visible at a time, through the offset.
                        size: acacia_gpu::api::BufferSize::new(u64::from(size)),
                    },
                ),
            }],
        })?;
        Ok(Self {
            buffer,
            bind_group,
            capacity,
            stride,
            staging: Vec::new(),
        })
    }

    /// The dynamic offset of `slot`.
    fn offset(&self, slot: u32) -> u32 {
        slot * self.stride
    }

    /// Upload `uniforms` into slots `0..len`, growing the ring first when they
    /// do not fit.
    fn write(
        &mut self,
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::BindGroupLayout,
        uniforms: &[VfxDrawUniform],
    ) -> Result<(), GpuError> {
        if uniforms.is_empty() {
            return Ok(());
        }
        let needed = uniforms.len() as u32;
        if needed > self.capacity {
            let grown = Self::new(gpu, layout, needed.next_power_of_two())?;
            *self = Self {
                staging: std::mem::take(&mut self.staging),
                ..grown
            };
        }
        let stride = self.stride as usize;
        self.staging.clear();
        self.staging.resize(uniforms.len() * stride, 0);
        for (slot, uniform) in self.staging.chunks_exact_mut(stride).zip(uniforms) {
            let bytes = bytemuck::bytes_of(uniform);
            slot[..bytes.len()].copy_from_slice(bytes);
        }
        gpu.write_buffer(&self.buffer, 0, &self.staging).map(|_| ())
    }
}
