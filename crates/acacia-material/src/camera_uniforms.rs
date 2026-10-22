use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, FrameUploadBatch, GpuDevice, SamplerCache, TextureStore,
};

use crate::upload_snapshot::UploadSnapshot;

/// Per-frame camera uniforms, uploaded to a GPU buffer in PreRender.
///
/// The WGSL struct layout aligns the tail `_padding: vec3<f32>` to 16 bytes,
/// so it starts at offset 288. `pre_exposure` occupies the final lane at
/// offset 300, keeping the total struct size at 304 bytes. The Rust layout
/// must match.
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
    pub _padding: [f32; 3],
    /// The exposure this camera applies to scene-referred light before it is
    /// written to `hdr`, so `hdr` holds cd/m² × `pre_exposure` and the tone
    /// map reads it as it is. Display-referred colours are written as
    /// authored.
    pub pre_exposure: f32,
}

/// ECS resource holding the GPU buffer for camera uniforms.
pub struct CameraUniformBuffer {
    pub buffer: BufferHandle,
    pub bind_group: BindGroupHandle,
    pub layout: BindGroupLayoutHandle,
    upload_snapshot: UploadSnapshot,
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
            upload_snapshot: UploadSnapshot::default(),
        }
    }

    pub fn queue_upload(
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        uniforms: &CameraUniforms,
    ) -> bool {
        self.upload_snapshot
            .queue_if_changed(
                uploads,
                buffers,
                self.buffer,
                0,
                bytemuck::bytes_of(uniforms),
            )
            .expect("failed to queue camera uniforms")
    }
}

// Compile-time size assertion (must match WGSL std140 layout: 304 bytes)
const _: () = assert!(std::mem::size_of::<CameraUniforms>() == 304);
const _: () = assert!(std::mem::size_of::<CameraUniforms>().is_multiple_of(16));

#[cfg(test)]
#[path = "tests/camera_uniforms/mod.rs"]
mod tests;
