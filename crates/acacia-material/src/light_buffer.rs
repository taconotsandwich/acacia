use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, SamplerCache, TextureStore,
};

pub const MAX_LIGHTS_3D: usize = 256;
pub const SHADOW_SLOT_DISABLED: f32 = -1.0;

/// Buffer size: 16-byte header + MAX_LIGHTS_3D * 64 bytes per light.
const BUFFER_SIZE: u64 = 16 + (MAX_LIGHTS_3D as u64) * 64;

/// GPU-side light data. Must match `GpuLight3D` in `light/types.wgsl`.
///
/// Each field is a `[f32; 4]` (vec4) for GPU alignment:
/// - `position_range`: xyz = world position, w = range (0 for directional)
/// - `direction_type`: xyz = direction, w = type (0 = directional, 1 = point, 2 = spot)
/// - `color_intensity`: xyz = color (linear), w = intensity
/// - `spot_angles`: x = cos(inner), y = cos(outer), zw = unused
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuLight3D {
    pub position_range: [f32; 4],
    pub direction_type: [f32; 4],
    pub color_intensity: [f32; 4],
    pub spot_angles: [f32; 4],
}

impl GpuLight3D {
    pub fn with_shadow_slot(mut self, slot_start: u32, slot_count: u32) -> Self {
        self.spot_angles[2] = slot_start as f32;
        self.spot_angles[3] = slot_count as f32;
        self
    }

    pub fn without_shadow(mut self) -> Self {
        self.spot_angles[2] = SHADOW_SLOT_DISABLED;
        self.spot_angles[3] = 0.0;
        self
    }
}

/// ECS resource holding the GPU storage buffer and bind group for the light array.
pub struct LightBuffer3D {
    pub buffer: BufferHandle,
    pub bind_group: BindGroupHandle,
    pub bind_group_layout: BindGroupLayoutHandle,
    pub count: u32,
}

impl Resource for LightBuffer3D {}

impl LightBuffer3D {
    pub fn new(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) -> Self {
        let buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "light_buffer",
                size: BUFFER_SIZE,
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );

        let bind_group_layout = bind_groups.create_layout(
            gpu,
            &acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("light_buffer"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::FRAGMENT
                        | acacia_gpu::api::ShaderStages::COMPUTE,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            },
        );

        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        let bind_group = bind_groups
            .create_group(
                gpu,
                bind_group_layout,
                &[BindGroupEntry::Buffer {
                    binding: 0,
                    handle: buffer,
                }],
                buffers,
                &textures,
                &samplers,
            )
            .expect("failed to create light buffer bind group");

        Self {
            buffer,
            bind_group,
            bind_group_layout,
            count: 0,
        }
    }

    /// Uploads light data to the GPU buffer.
    ///
    /// The buffer layout is a 16-byte header (`[count, 0, 0, 0]` as `u32`s for
    /// vec4 alignment) followed by up to `MAX_LIGHTS_3D` tightly packed `GpuLight3D`
    /// structs.
    pub fn upload_lights(&mut self, gpu: &GpuDevice, buffers: &BufferStore, lights: &[GpuLight3D]) {
        let count = lights.len().min(MAX_LIGHTS_3D) as u32;
        self.count = count;

        let header: [u32; 4] = [count, 0, 0, 0];
        let header_bytes = bytemuck::bytes_of(&header);

        if buffers.write(gpu, self.buffer, 0, header_bytes).is_err() {
            return;
        }

        if count > 0 {
            let light_bytes = bytemuck::cast_slice(&lights[..count as usize]);
            let _ = buffers.write(gpu, self.buffer, 16, light_bytes);
        }
    }
}

const _: () = assert!(std::mem::size_of::<GpuLight3D>() == 64);

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn gpu_light_size() {
        assert_eq!(std::mem::size_of::<GpuLight3D>(), 64);
    }

    #[test]
    fn gpu_light_alignment() {
        assert_eq!(std::mem::align_of::<GpuLight3D>(), 4);
    }

    #[test]
    fn gpu_light_zeroed_is_valid() {
        let light = GpuLight3D::zeroed();
        assert_eq!(light.position_range, [0.0; 4]);
        assert_eq!(light.direction_type, [0.0; 4]);
        assert_eq!(light.color_intensity, [0.0; 4]);
        assert_eq!(light.spot_angles, [0.0; 4]);
    }

    #[test]
    fn gpu_light_shadow_metadata_uses_spot_angle_tail() {
        let light = GpuLight3D::zeroed().with_shadow_slot(7, 6);
        assert_eq!(light.spot_angles[2], 7.0);
        assert_eq!(light.spot_angles[3], 6.0);

        let light = light.without_shadow();
        assert_eq!(light.spot_angles[2], SHADOW_SLOT_DISABLED);
        assert_eq!(light.spot_angles[3], 0.0);
    }

    #[test]
    fn buffer_size_fits_max_lights() {
        assert_eq!(BUFFER_SIZE, 16 + 256 * 64);
    }
}
