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
    published: Option<BufferHandle>,
    pub(crate) media: crate::vertex_media::VertexMedia,
}

impl Resource for CameraUniformBuffer {}

impl CameraUniformBuffer {
    // Queued bytes are also used to restore the capture scope; this does
    // not claim the packet has reached the GPU yet.
    pub(crate) fn snapshot(&self) -> Option<CameraUniforms> {
        bytemuck::try_pod_read_unaligned(self.upload_snapshot.bytes()?).ok()
    }

    /// Uniforms known to have been submitted to this camera buffer.
    pub fn published_uniforms(&self) -> Option<CameraUniforms> {
        if self.published != Some(self.buffer) {
            return None;
        }
        self.snapshot()
    }

    pub(crate) fn invalidate_snapshot(&mut self) {
        self.published = None;
        self.upload_snapshot.invalidate();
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
            published: None,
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
        let was_published = self.published == Some(self.buffer);
        self.published = None;
        let pending = uploads.pending_write_matches(
            buffers.get(self.buffer).expect("camera uniform buffer"),
            0,
            bytemuck::bytes_of(uniforms),
        );
        if pending == Some(false) || (!was_published && pending != Some(true)) {
            self.upload_snapshot.invalidate();
        }
        let changed = self
            .upload_snapshot
            .queue_if_changed(
                uploads,
                buffers,
                self.buffer,
                0,
                bytemuck::bytes_of(uniforms),
            )
            .expect("failed to queue camera uniforms");
        self.published = (was_published && !changed && pending.is_none()).then_some(self.buffer);
        changed
    }

    /// Submit the existing upload batch and publish only the bytes it
    /// actually wrote. Cancellation and later overlapping writes invalidate it.
    pub fn submit_uploads(
        &mut self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Result<bool, acacia_gpu::GpuError> {
        let was_published = self.published == Some(self.buffer);
        self.published = None;
        let result: Result<bool, acacia_gpu::GpuError> = (|| {
            let buffer = buffers.get(self.buffer)?;
            let pending = self
                .upload_snapshot
                .bytes()
                .and_then(|bytes| uploads.pending_write_matches(buffer, 0, bytes));
            let submitted = uploads.submit(gpu)?;
            let valid = match pending {
                Some(matches) => submitted && matches,
                None => was_published,
            };
            self.published = valid.then_some(self.buffer);
            Ok(submitted)
        })();
        if result.is_err() || self.published.is_none() {
            self.invalidate_snapshot();
        }
        result
    }

    /// Immediate callers publish through the same snapshot owner only
    /// after the actual write is accepted.
    pub fn write_uniforms(
        &mut self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        uniforms: &CameraUniforms,
    ) -> Result<bool, acacia_gpu::GpuError> {
        let bytes = bytemuck::bytes_of(uniforms);
        let buffer = match buffers.get(self.buffer) {
            Ok(buffer) => buffer,
            Err(error) => {
                self.invalidate_snapshot();
                return Err(error);
            }
        };
        if self.published == Some(self.buffer) && self.upload_snapshot.bytes() == Some(bytes) {
            return Ok(false);
        }
        self.published = None;
        let result = gpu.write_buffer(buffer, 0, bytes);
        if result.is_ok() {
            self.upload_snapshot.update(bytes);
            self.published = Some(self.buffer);
        } else {
            self.invalidate_snapshot();
        }
        result.map(|_| true)
    }
}

// Compile-time size assertion (must match WGSL std140 layout: 448 bytes)
const _: () = assert!(std::mem::size_of::<CameraUniforms>() == 448);
const _: () = assert!(std::mem::size_of::<CameraUniforms>().is_multiple_of(16));

#[cfg(test)]
#[path = "tests/camera_uniforms/mod.rs"]
mod tests;
