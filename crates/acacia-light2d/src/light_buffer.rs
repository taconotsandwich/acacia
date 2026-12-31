use acacia_ecs::Resource;
use acacia_gpu::api::{BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
};
use bytemuck::Zeroable;

pub const MAX_LIGHTS_2D: usize = 256;

/// Bytes ahead of the lights: the light count, padded to a vec4.
const HEADER_SIZE: usize = 16;

/// GPU-side 2D light data. Must match `GpuLight2D` in `shaders/light2d/types.wgsl`.
///
/// Each field is a `[f32; 4]` (vec4) for GPU alignment:
/// - `position_range`: xy = world position (point/spot), z = 0, w = radius (0 for ambient/directional)
/// - `direction_type`: xy = unit direction (travel dir for directional, facing `+X` for spot),
///   z = 0, w = type (0 = ambient, 1 = directional, 2 = point, 3 = spot)
/// - `color_intensity`: xyz = color (linear RGB), w = intensity
/// - `spot_angles`: `[falloff, shadow_slot_index, falloff_bands, dither]` for point/spot lights,
///   zero for ambient/directional
/// - `shadow_cone`: `[shadow_strength, shadow_softness, cos(inner_angle), cos(outer_angle)]` for
///   spot lights, `[shadow_strength, shadow_softness, 0, 0]` for point lights, zero for
///   ambient/directional
/// - `target_layers_lo`: bitmask of targeted sort layers `0..=127` (`[u32::MAX; 4]` when empty)
/// - `target_layers_hi`: bitmask of targeted sort layers `128..=255` (`[u32::MAX; 4]` when empty)
/// - `cookie_axis`: xy = the light's `+X` (`WorldTransform2D::right()`) over the side of its
///   radius square (`2 * radius`), zw = 0
/// - `cookie_uv_rect`: `[u_min, v_min, u_size, v_size]` of the cookie in the 2D cookie atlas
///
/// Both cookie fields are zero while the light draws no cookie: it has none, its texture is not
/// loaded yet, or the atlas has no room for it.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuLight2D {
    pub position_range: [f32; 4],
    pub direction_type: [f32; 4],
    pub color_intensity: [f32; 4],
    pub spot_angles: [f32; 4],
    pub shadow_cone: [f32; 4],
    pub target_layers_lo: [u32; 4],
    pub target_layers_hi: [u32; 4],
    pub cookie_axis: [f32; 4],
    pub cookie_uv_rect: [f32; 4],
}

pub const LIGHT_2D_TYPE_AMBIENT: f32 = 0.0;
pub const LIGHT_2D_TYPE_DIRECTIONAL: f32 = 1.0;
pub const LIGHT_2D_TYPE_POINT: f32 = 2.0;
pub const LIGHT_2D_TYPE_SPOT: f32 = 3.0;

/// ECS resource streaming the 2D light array to the GPU, with the bind group
/// the light pass reads it through and the buffer other passes bind it from.
///
/// Bind group layout is group 1, binding 0, FRAGMENT-visible storage buffer,
/// mirroring `LightBuffer3D` at `crates/acacia-material/src/light_buffer.rs:44-107`.
pub struct LightBuffer2D {
    lights: StreamedBuffer,
    layout: BindGroupLayout,
    /// The bind group made for each copy of `lights`, by copy index, with the
    /// generation of the copy it binds.
    bind_groups: Vec<Option<(u64, BindGroup)>>,
    /// The copy this frame's lights went to, and its bind group.
    current: Option<(Buffer, BindGroup)>,
    pub count: u32,
}

impl Resource for LightBuffer2D {}

impl LightBuffer2D {
    pub fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("light2d_buffer"),
        )?;
        Ok(Self {
            lights: StreamedBuffer::new("light2d_buffer", BufferUsages::STORAGE),
            layout,
            bind_groups: Vec::new(),
            current: None,
            count: 0,
        })
    }

    /// The layout of [`LightBuffer2D::bind_group`].
    pub fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// The bind group of the lights the last upload streamed, unless it
    /// failed.
    pub fn bind_group(&self) -> Option<&BindGroup> {
        self.current.as_ref().map(|(_, bind_group)| bind_group)
    }

    /// The buffer of the lights the last upload streamed, unless it failed,
    /// for a pass that binds them through a layout of its own.
    pub fn buffer(&self) -> Option<&Buffer> {
        self.current.as_ref().map(|(buffer, _)| buffer)
    }

    /// Streams 2D light data to the GPU, writing nothing when the copy this
    /// frame uses already holds it.
    ///
    /// The data is a 16-byte header (`[count, 0, 0, 0]` as `u32`s for vec4
    /// alignment) followed by up to `MAX_LIGHTS_2D` tightly packed
    /// `GpuLight2D` structs, and a zeroed one when there are none, since the
    /// binding holds at least one light.
    pub fn upload(&mut self, gpu: &GpuDevice, lights: &[GpuLight2D]) -> Result<(), GpuError> {
        let lights = &lights[..lights.len().min(MAX_LIGHTS_2D)];
        self.count = lights.len() as u32;

        let light_size = std::mem::size_of::<GpuLight2D>();
        let mut bytes = Vec::with_capacity(HEADER_SIZE + lights.len().max(1) * light_size);
        bytes.extend_from_slice(bytemuck::bytes_of(&[self.count, 0, 0, 0]));
        if lights.is_empty() {
            bytes.extend_from_slice(bytemuck::bytes_of(&GpuLight2D::zeroed()));
        } else {
            bytes.extend_from_slice(bytemuck::cast_slice(lights));
        }

        self.current = None;
        let (buffer, index, generation) = self.lights.upload_indexed(gpu, &bytes)?;
        if self.bind_groups.len() <= index {
            self.bind_groups.resize(index + 1, None);
        }
        let bind_group = match &self.bind_groups[index] {
            Some((bound, bind_group)) if *bound == generation => bind_group.clone(),
            _ => {
                let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
                    label: Some("light2d_buffer"),
                    layout: &self.layout,
                    lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                })?;
                self.bind_groups[index] = Some((generation, bind_group.clone()));
                bind_group
            }
        };
        self.current = Some((buffer, bind_group));
        Ok(())
    }
}

const _: () = assert!(std::mem::size_of::<GpuLight2D>() == 144);

#[cfg(test)]
#[path = "tests/light_buffer/mod.rs"]
mod tests;
