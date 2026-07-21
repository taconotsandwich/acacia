use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, SamplerCache, TextureStore,
};

/// Per-frame camera uniforms, uploaded to a GPU buffer in PreRender.
///
/// The WGSL struct layout uses `vec3<f32>` which has alignment 16 in uniform
/// buffers (std140 rules). This means `_padding` (a `vec3<f32>` in WGSL)
/// starts at offset 288 (next 16-byte boundary after `far` at 276), producing
/// a total struct size of 304 bytes. The Rust layout must match.
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct CameraUniforms {
    pub view: [[f32; 4]; 4],
    pub proj: [[f32; 4]; 4],
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_position: [f32; 3],
    pub near: f32,
    pub far: f32,
    pub _pad_before_vec3: [f32; 3],
    pub _padding: [f32; 4],
}

/// ECS resource holding the GPU buffer for camera uniforms.
pub struct CameraUniformBuffer {
    pub buffer: BufferHandle,
    pub bind_group: BindGroupHandle,
    pub layout: BindGroupLayoutHandle,
}

impl Resource for CameraUniformBuffer {}

impl CameraUniformBuffer {
    pub fn new(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) -> Self {
        let buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "camera_uniforms",
                size: std::mem::size_of::<CameraUniforms>() as u64,
                usage: acacia_gpu::api::BufferUsages::UNIFORM
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );

        let layout = bind_groups.create_layout(
            gpu,
            &acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("camera_uniforms"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX
                        | acacia_gpu::api::ShaderStages::FRAGMENT
                        | acacia_gpu::api::ShaderStages::COMPUTE,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Uniform,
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
                layout,
                &[BindGroupEntry::Buffer {
                    binding: 0,
                    handle: buffer,
                }],
                buffers,
                &textures,
                &samplers,
            )
            .expect("failed to create camera uniform bind group");

        Self {
            buffer,
            bind_group,
            layout,
        }
    }

    pub fn upload(&self, gpu: &GpuDevice, buffers: &BufferStore, uniforms: &CameraUniforms) {
        buffers
            .write(gpu, self.buffer, 0, bytemuck::bytes_of(uniforms))
            .expect("failed to upload camera uniforms");
    }
}

// Compile-time size assertion (must match WGSL std140 layout: 304 bytes)
const _: () = assert!(std::mem::size_of::<CameraUniforms>() == 304);
const _: () = assert!(std::mem::size_of::<CameraUniforms>().is_multiple_of(16));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_uniforms_size() {
        assert_eq!(std::mem::size_of::<CameraUniforms>(), 304);
    }

    #[test]
    fn camera_uniforms_alignment() {
        assert_eq!(std::mem::size_of::<CameraUniforms>() % 16, 0);
    }

    #[test]
    fn camera_uniforms_zeroed_is_valid() {
        use bytemuck::Zeroable;
        let uniforms = CameraUniforms::zeroed();
        assert_eq!(uniforms.near, 0.0);
        assert_eq!(uniforms.far, 0.0);
    }
}
