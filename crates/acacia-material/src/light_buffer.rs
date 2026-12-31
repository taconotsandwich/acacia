use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupStore, BufferStore, CachedBindGroupEntry, FrameUploadBatch, GpuBindGroupId, GpuBindGroupLayoutId,
    GpuBufferId, GpuDevice, SamplerCache, TextureStore,
};

use acacia_gpu::UploadSnapshot;

pub const MAX_LIGHTS_3D: usize = 256;
pub const SHADOW_SLOT_DISABLED: f32 = -1.0;

/// `GpuLight3D::params[0]` bit: the light is authored to cast shadows.
pub const LIGHT_FLAG_CASTS_SHADOWS: u32 = 1 << 0;
/// `GpuLight3D::params[0]` bit: the light is authored to cast contact shadows.
pub const LIGHT_FLAG_CONTACT_SHADOWS: u32 = 1 << 1;
/// `GpuLight3D::params[0]` bit: the directional light owns the cloud-shadow volume.
pub const LIGHT_FLAG_CLOUD_SHADOW: u32 = 1 << 2;
/// `GpuLight3D::params[1]` (contact mask bit), `extra[1]` (cookie) and
/// `extra[2]` (IES) when the light has none.
pub const LIGHT_PARAM_NONE: u32 = u32::MAX;
/// `GpuLight3D::extra[0]` bitmask for a light that affects all render layers.
pub const LIGHT_LAYER_MASK_ALL: u32 = u32::MAX;

/// Buffer size: 16-byte header + MAX_LIGHTS_3D lights.
pub(crate) const BUFFER_SIZE: u64 = 16 + (MAX_LIGHTS_3D * std::mem::size_of::<GpuLight3D>()) as u64;

/// GPU-side light data. Must match `GpuLight3D` in `light/types.wgsl` and
/// `AcaciaGpuLight` in `public/render/lighting.wgsl`.
///
/// Each field is a vec4 for GPU alignment:
/// - `position_range`: xyz = world position (centre for area lights),
///   w = range (0 for directional lights; for area lights the distance
///   past which they light no surface with
///   `acacia_light3d::AREA_LIGHT_CUTOFF_LUX`)
/// - `direction_type`: xyz = direction the light travels (the emitting
///   face's normal for area lights), w = type (0 = directional, 1 = point,
///   2 = spot, 3 = rect, 4 = disc)
/// - `color_intensity`: xyz = color (linear), w = intensity (lux for
///   directional, candela for point and spot, nits for area lights)
/// - `spot_angles`: x = cos(inner), y = cos(outer), z = first shadow slot
///   (`SHADOW_SLOT_DISABLED` without one), w = shadow slot count
/// - `shape`: w = source size (angular radius in radians for directional,
///   radius in metres for point, spot and disc, half height in metres for
///   rect); xyz = the light's local +X axis scaled by the half width (rect)
///   or radius (disc), zero otherwise
/// - `params`: x = `LIGHT_FLAG_*` bits, y = contact shadow mask bit
///   (`LIGHT_PARAM_NONE` when none), z = atmosphere role (0 none,
///   1 primary, 2 secondary), w = reserved (0)
/// - `extra`: x = `layer_mask` (`LIGHT_LAYER_MASK_ALL` for all layers),
///   y = cookie slot (`LIGHT_PARAM_NONE` when none), z = IES slot
///   (`LIGHT_PARAM_NONE` when none), w = volumetric intensity (`f32::to_bits`,
///   default `1.0`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuLight3D {
    pub position_range: [f32; 4],
    pub direction_type: [f32; 4],
    pub color_intensity: [f32; 4],
    pub spot_angles: [f32; 4],
    pub shape: [f32; 4],
    pub params: [u32; 4],
    pub extra: [u32; 4],
}

impl GpuLight3D {
    /// Default `extra` lane: all render layers, no cookie or IES slot, and
    /// unit volumetric intensity (`1.0`).
    pub const DEFAULT_EXTRA: [u32; 4] = [
        LIGHT_LAYER_MASK_ALL,
        LIGHT_PARAM_NONE,
        LIGHT_PARAM_NONE,
        1.0_f32.to_bits(),
    ];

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
    pub buffer: GpuBufferId,
    pub bind_group: GpuBindGroupId,
    pub bind_group_layout: GpuBindGroupLayoutId,
    pub count: u32,
    pub(crate) contact_count: u32,
    pub(crate) contact_indices: [[u32; 4]; 8],
    upload_snapshot: UploadSnapshot,
}

impl Resource for LightBuffer3D {}

impl LightBuffer3D {
    #[cfg(test)]
    pub(crate) fn from_test_buffer(buffer: GpuBufferId) -> Self {
        Self {
            buffer,
            bind_group: GpuBindGroupId::PLACEHOLDER,
            bind_group_layout: GpuBindGroupLayoutId::PLACEHOLDER,
            count: 0,
            contact_count: 0,
            contact_indices: [[0; 4]; 8],
            upload_snapshot: UploadSnapshot::default(),
        }
    }

    pub fn new(gpu: &GpuDevice, buffers: &mut BufferStore, bind_groups: &mut BindGroupStore) -> Self {
        let buffer = buffers.create(
            gpu,
            &acacia_rhi::BufferDescriptor::labeled(
                "light_buffer",
                BUFFER_SIZE,
                acacia_rhi::BufferUsages::STORAGE
                    | acacia_rhi::BufferUsages::COPY_DST
                    | acacia_rhi::BufferUsages::COPY_SRC,
            ),
        );
        buffers
            .write(gpu, buffer, 0, &vec![0u8; BUFFER_SIZE as usize])
            .expect("failed to zero-initialize light buffer");

        let bind_group_layout = bind_groups.create_layout(
            gpu,
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::FRAGMENT | acacia_rhi::ShaderStages::COMPUTE,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("light_buffer"),
        );

        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        let bind_group = bind_groups
            .create_group(
                gpu,
                bind_group_layout,
                &[CachedBindGroupEntry::Buffer {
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
            contact_count: 0,
            contact_indices: [[0; 4]; 8],
            upload_snapshot: UploadSnapshot::default(),
        }
    }

    pub(crate) fn assign_contact_bits(&mut self, lights: &mut [GpuLight3D]) {
        self.contact_count = 0;
        self.contact_indices = [[0; 4]; 8];
        for (index, light) in lights.iter_mut().enumerate() {
            light.params[1] = LIGHT_PARAM_NONE;
            if index < MAX_LIGHTS_3D && self.contact_count < 32 && light.params[0] & LIGHT_FLAG_CONTACT_SHADOWS != 0 {
                let bit = self.contact_count as usize;
                light.params[1] = self.contact_count;
                self.contact_indices[bit / 4][bit % 4] = index as u32;
                self.contact_count += 1;
            }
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

const _: () = assert!(std::mem::size_of::<GpuLight3D>() == 112);

#[cfg(test)]
#[path = "tests/light_buffer/mod.rs"]
mod tests;
