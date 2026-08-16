use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, SamplerCache, TextureStore,
};

pub const MAX_LIGHTS_2D: usize = 256;

/// Buffer size: 16-byte header + MAX_LIGHTS_2D * 64 bytes per light.
const BUFFER_SIZE: u64 = 16 + (MAX_LIGHTS_2D as u64) * 64;

/// GPU-side 2D light data. Must match `GpuLight2D` in `shaders/light2d/types.wgsl`.
///
/// Each field is a `[f32; 4]` (vec4) for GPU alignment:
/// - `position_range`: xy = world position (point), z = 0, w = radius (0 for ambient/directional)
/// - `direction_type`: xyz = normalized direction (directional), w = type (0 = ambient, 1 = directional, 2 = point)
/// - `color_intensity`: xyz = color (linear RGB), w = intensity
/// - `spot_angles`: slot for shadow metadata / falloff; zero-filled in Phase 2
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuLight2D {
    pub position_range: [f32; 4],
    pub direction_type: [f32; 4],
    pub color_intensity: [f32; 4],
    pub spot_angles: [f32; 4],
}

pub const LIGHT_2D_TYPE_AMBIENT: f32 = 0.0;
pub const LIGHT_2D_TYPE_DIRECTIONAL: f32 = 1.0;
pub const LIGHT_2D_TYPE_POINT: f32 = 2.0;

/// ECS resource holding the GPU storage buffer and bind group for the 2D light array.
///
/// Bind group layout is group 1, binding 0, FRAGMENT-visible storage buffer,
/// mirroring `LightBuffer3D` at `crates/acacia-material/src/light_buffer.rs:44-107`.
#[derive(Debug)]
pub struct LightBuffer2D {
    pub buffer: BufferHandle,
    pub bind_group: BindGroupHandle,
    pub bind_group_layout: BindGroupLayoutHandle,
    pub count: u32,
}

impl Resource for LightBuffer2D {}

impl LightBuffer2D {
    pub fn new(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) -> Self {
        let buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "light2d_buffer",
                size: BUFFER_SIZE,
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );

        let bind_group_layout = bind_groups.create_layout(
            gpu,
            &acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("light2d_buffer"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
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
            .expect("failed to create light2d buffer bind group");

        Self {
            buffer,
            bind_group,
            bind_group_layout,
            count: 0,
        }
    }

    /// Uploads 2D light data to the GPU buffer.
    ///
    /// The buffer layout is a 16-byte header (`[count, 0, 0, 0]` as `u32`s for
    /// vec4 alignment) followed by up to `MAX_LIGHTS_2D` tightly packed `GpuLight2D`
    /// structs.
    pub fn upload(&mut self, gpu: &GpuDevice, buffers: &BufferStore, lights: &[GpuLight2D]) {
        let count = lights.len().min(MAX_LIGHTS_2D) as u32;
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

const _: () = assert!(std::mem::size_of::<GpuLight2D>() == 64);

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn gpu_light2d_size() {
        assert_eq!(std::mem::size_of::<GpuLight2D>(), 64);
    }

    #[test]
    fn gpu_light2d_alignment() {
        assert_eq!(std::mem::align_of::<GpuLight2D>(), 4);
    }

    #[test]
    fn gpu_light2d_zeroed_is_valid() {
        let light = GpuLight2D::zeroed();
        assert_eq!(light.position_range, [0.0; 4]);
        assert_eq!(light.direction_type, [0.0; 4]);
        assert_eq!(light.color_intensity, [0.0; 4]);
        assert_eq!(light.spot_angles, [0.0; 4]);
    }

    #[test]
    fn buffer_size_fits_max_lights() {
        assert_eq!(BUFFER_SIZE, 16 + 256 * 64);
    }

    #[test]
    fn type_constants_match_wgsl() {
        assert_eq!(LIGHT_2D_TYPE_AMBIENT, 0.0);
        assert_eq!(LIGHT_2D_TYPE_DIRECTIONAL, 1.0);
        assert_eq!(LIGHT_2D_TYPE_POINT, 2.0);
    }
}
