use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, FrameUploadBatch, GpuDevice, SamplerCache, TextureStore,
};

use crate::upload_snapshot::UploadSnapshot;

/// The uniforms of a camera view, uploaded for each output a camera draws,
/// before its graph is built.
///
/// The WGSL struct layout aligns `_padding: vec3<f32>` to 16 bytes, so it
/// starts at offset 288, and `frame_index` sits in the gap after `far`.
/// `pre_exposure` occupies the last lane at offset 300; the unjittered and
/// previous view-projections and the jitters follow from offset 304, for a
/// total struct size of 448 bytes. The Rust layout must match.
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct CameraUniforms {
    pub view: [[f32; 4]; 4],
    /// The camera's projection, offset by the view's jitter.
    pub proj: [[f32; 4]; 4],
    /// The view-projection the view draws with, jittered.
    pub view_proj: [[f32; 4]; 4],
    /// The inverse of `view_proj`, which positions rebuilt from the depth
    /// the view drew are read through.
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_position: [f32; 3],
    pub near: f32,
    pub far: f32,
    /// How many frames in a row the view has rendered: 0 on the first frame
    /// of its history.
    pub frame_index: u32,
    pub _pad_before_vec3: [f32; 2],
    pub _padding: [f32; 3],
    /// The exposure this camera applies to scene-referred light before it is
    /// written to `hdr`, so `hdr` holds cd/m² × `pre_exposure` and the tone
    /// map reads it as it is. Display-referred colours are written as
    /// authored.
    pub pre_exposure: f32,
    /// The view-projection without the jitter.
    pub unjittered_view_proj: [[f32; 4]; 4],
    /// The unjittered view-projection of the view's previous frame, or
    /// `unjittered_view_proj` on the first frame of its history.
    pub prev_view_proj: [[f32; 4]; 4],
    /// How far `proj` is offset this frame, in clip space.
    pub jitter: [f32; 2],
    /// The jitter of the view's previous frame.
    pub prev_jitter: [f32; 2],
}

/// ECS resource holding the GPU buffer for camera uniforms.
pub struct CameraUniformBuffer {
    pub buffer: BufferHandle,
    pub bind_group: BindGroupHandle,
    pub layout: BindGroupLayoutHandle,
    upload_snapshot: UploadSnapshot,
    pub(crate) media: crate::vertex_media::VertexMedia,
}

impl Resource for CameraUniformBuffer {}

impl CameraUniformBuffer {
    pub(crate) fn snapshot(&self) -> Option<CameraUniforms> {
        bytemuck::try_pod_read_unaligned(self.upload_snapshot.bytes()?).ok()
    }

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
            media: crate::vertex_media::VertexMedia::new(gpu, bind_groups)
                .expect("vertex media bindings"),
        }
    }

    /// Camera group for transparent draws outside a media-producing render graph.
    pub fn transparent_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        groups: &BindGroupStore,
    ) -> Result<acacia_gpu::api::BindGroup, acacia_gpu::GpuError> {
        self.media
            .bind_identity(gpu, buffers.get(self.buffer)?, groups)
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

// Compile-time size assertion (must match WGSL std140 layout: 448 bytes)
const _: () = assert!(std::mem::size_of::<CameraUniforms>() == 448);
const _: () = assert!(std::mem::size_of::<CameraUniforms>().is_multiple_of(16));

#[cfg(test)]
#[path = "tests/camera_uniforms/mod.rs"]
mod tests;
