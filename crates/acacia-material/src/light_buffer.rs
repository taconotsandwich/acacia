use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, FrameUploadBatch, GpuDevice, SamplerCache, TextureStore,
};

use crate::upload_snapshot::UploadSnapshot;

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
    upload_snapshot: UploadSnapshot,
}

impl Resource for LightBuffer3D {}

impl LightBuffer3D {
    #[cfg(test)]
    pub(crate) fn from_test_buffer(buffer: BufferHandle) -> Self {
        Self {
            buffer,
            bind_group: BindGroupHandle::PLACEHOLDER,
            bind_group_layout: BindGroupLayoutHandle::PLACEHOLDER,
            count: 0,
            upload_snapshot: UploadSnapshot::default(),
        }
    }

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
                // COPY_SRC lets tests and debug captures read back the lights
                // the frame uploaded.
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST
                    | acacia_gpu::api::BufferUsages::COPY_SRC,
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
            upload_snapshot: UploadSnapshot::default(),
        }
    }

    /// Uploads light data to the GPU buffer.
    ///
    /// The buffer layout is a 16-byte header (`[count, 0, 0, 0]` as `u32`s for
    /// vec4 alignment) followed by up to `MAX_LIGHTS_3D` tightly packed `GpuLight3D`
    /// structs.
    pub fn upload_lights(
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        lights: &[GpuLight3D],
    ) -> bool {
        let count = lights.len().min(MAX_LIGHTS_3D) as u32;
        self.count = count;

        let header: [u32; 4] = [count, 0, 0, 0];
        let mut data = Vec::with_capacity(16 + count as usize * std::mem::size_of::<GpuLight3D>());
        data.extend_from_slice(bytemuck::bytes_of(&header));
        data.extend_from_slice(bytemuck::cast_slice(&lights[..count as usize]));

        self.upload_snapshot
            .queue_if_changed(uploads, buffers, self.buffer, 0, &data)
            .unwrap_or(false)
    }
}

const _: () = assert!(std::mem::size_of::<GpuLight3D>() == 64);

#[cfg(test)]
#[path = "tests/light_buffer/mod.rs"]
mod tests;
