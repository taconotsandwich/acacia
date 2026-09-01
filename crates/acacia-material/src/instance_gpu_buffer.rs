//! GPU-side storage buffer that mirrors `acacia_render3d::InstanceBuffer`.
//!
//! The CPU-side [`acacia_render3d::InstanceBuffer`] resource is populated each
//! frame by `extract_instance_buffer_system`. This module owns the matching
//! GPU buffer + bind group used by the PBR/Lit/Stylized/Unlit pipelines.
//!
//! The buffer is allocated once during pipeline init with a default capacity,
//! and grown (recreated + rebinding) when the CPU buffer outgrows it. The
//! per-frame upload happens in `prepare_instance_buffer`, which runs after
//! `extract_instance_buffer_system` in `PreRender`.
//!
//! The shader binds this buffer at `@group(4) @binding(0)` as
//! `var<storage, read> instances: array<InstanceData>;` in
//! `shaders/common/vertex.wgsl`. The buffer is always present; if the CPU
//! buffer is empty, the storage buffer simply contains a single zeroed
//! `InstanceData` so the WGSL `instances[instance_index]` access stays valid.

use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferDescriptor,
    BufferHandle, BufferStore, FrameUploadBatch, GpuDevice, GpuError, SamplerCache, TextureStore,
};
use acacia_render3d::{InstanceBuffer, InstanceData};

use crate::upload_snapshot::UploadSnapshot;

/// Default starting capacity (in instances) for the GPU instance buffer.
/// Mirrors `acacia_render3d::InstanceBuffer`'s `DEFAULT_CAPACITY` so a fresh
/// pipeline holds the same number of entries on both sides.
pub const DEFAULT_INSTANCE_CAPACITY: u32 = 4096;

/// Byte size of a single `InstanceData` record in the storage buffer.
pub const INSTANCE_DATA_SIZE: u64 = 112;

fn buffer_size_for(capacity: u32) -> u64 {
    // Always allocate at least one element so `array<InstanceData>` always has
    // a valid first entry. Empty storage buffers are awkward to bind and the
    // shader unconditionally indexes `instances[instance_index]`.
    (capacity.max(1) as u64) * INSTANCE_DATA_SIZE
}

/// ECS resource owning the GPU instance storage buffer and its bind group.
pub struct InstanceGpuBuffer {
    pub buffer: BufferHandle,
    pub bind_group: BindGroupHandle,
    pub bind_group_layout: BindGroupLayoutHandle,
    /// Number of `InstanceData` records the GPU buffer can hold.
    pub capacity: u32,
    /// Number of `InstanceData` records uploaded last frame.
    pub len: u32,
    upload_snapshot: UploadSnapshot,
}

impl Resource for InstanceGpuBuffer {}

impl InstanceGpuBuffer {
    pub fn new(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) -> Self {
        Self::with_capacity(gpu, buffers, bind_groups, DEFAULT_INSTANCE_CAPACITY)
    }

    pub fn with_capacity(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        capacity: u32,
    ) -> Self {
        let bind_group_layout = Self::create_bind_group_layout(gpu, bind_groups);
        let buffer = buffers.create(
            gpu,
            &BufferDescriptor {
                label: "instance_buffer",
                size: buffer_size_for(capacity),
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );
        let bind_group =
            Self::create_bind_group(gpu, bind_groups, buffers, bind_group_layout, buffer);

        Self {
            buffer,
            bind_group,
            bind_group_layout,
            capacity,
            len: 0,
            upload_snapshot: UploadSnapshot::default(),
        }
    }

    /// Build the shared bind-group layout for `@group(4) @binding(0)`. This is
    /// referenced by every PBR/Lit/Stylized/Unlit pipeline so the WGSL
    /// `instances` declaration stays uniform across shader variants.
    pub fn create_bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("instance_buffer"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            },
        )
    }

    /// Build the GPU-driven group-4 layout for the homogeneous instanced draw
    /// path. Binding 0 is the instance storage buffer (as in the default
    /// layout); binding 1 is the compacted `visible_indices` buffer the GPU
    /// culling pass writes. Both are read-only storage visible to the vertex
    /// stage, matching the `GPU_DRIVEN_INSTANCING` variant of
    /// `shaders/common/vertex.wgsl`. The single-binding [`create_bind_group_layout`]
    /// is left untouched so the default pipeline's layout is unchanged.
    pub fn create_gpu_driven_bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("instance_buffer_gpu_driven"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            },
        )
    }

    fn create_bind_group(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
        buffers: &mut BufferStore,
        layout: BindGroupLayoutHandle,
        buffer: BufferHandle,
    ) -> BindGroupHandle {
        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        bind_groups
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
            .expect("failed to create instance buffer bind group")
    }

    /// Upload the CPU-side `InstanceBuffer` contents to the GPU buffer. Grows
    /// the GPU buffer (and rebinds the bind group) when the CPU buffer
    /// outgrows the current capacity.
    pub fn upload(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
        bind_groups: &mut BindGroupStore,
        cpu_buffer: &InstanceBuffer,
    ) -> Result<bool, GpuError> {
        let needed = cpu_buffer.len() as u32;
        self.len = needed;

        if needed > self.capacity {
            // Grow geometrically: double until we fit. Recreate the GPU buffer
            // and rebuild the bind group pointing at it.
            let mut new_capacity = self.capacity.max(1);
            while new_capacity < needed {
                new_capacity = new_capacity.saturating_mul(2);
            }
            let _ = buffers.destroy(self.buffer);
            let _ = bind_groups.destroy_group(self.bind_group);
            self.buffer = buffers.create(
                gpu,
                &BufferDescriptor {
                    label: "instance_buffer",
                    size: buffer_size_for(new_capacity),
                    usage: acacia_gpu::api::BufferUsages::STORAGE
                        | acacia_gpu::api::BufferUsages::COPY_DST,
                },
            );
            self.bind_group = Self::create_bind_group(
                gpu,
                bind_groups,
                buffers,
                self.bind_group_layout,
                self.buffer,
            );
            self.capacity = new_capacity;
            self.upload_snapshot = UploadSnapshot::default();
        }

        let zero;
        let data = if needed == 0 {
            // Keep the buffer allocated but zero out the first record so the
            // shader's `instances[0]` access reads sane values.
            zero = InstanceData {
                model_matrix: [[0.0; 4]; 4],
                bounds_center: [0.0; 3],
                bounds_radius: 0.0,
                mesh_id: 0,
                material_id: 0,
                entity_index: 0,
                lod_level: 0,
                crossfade_factor: 0.0,
                _padding: [0.0; 3],
            };
            bytemuck::bytes_of(&zero)
        } else {
            cpu_buffer.as_bytes()
        };

        self.upload_snapshot
            .queue_if_changed(uploads, buffers, self.buffer, 0, data)
    }
}

/// PreRender system that mirrors the CPU `InstanceBuffer` into the GPU
/// `InstanceGpuBuffer`. Runs after `ExtractInstanceBuffer` so freshly
/// extracted data lands on the GPU before any render pass binds it.
pub fn prepare_instance_buffer(
    gpu: Option<Res<GpuDevice>>,
    mut buffers: Option<ResMut<BufferStore>>,
    mut uploads: Option<ResMut<FrameUploadBatch>>,
    mut bind_groups: Option<ResMut<BindGroupStore>>,
    cpu_buffer: Option<Res<InstanceBuffer>>,
    mut gpu_buffer: Option<ResMut<InstanceGpuBuffer>>,
) {
    let (
        Some(gpu),
        Some(buffers),
        Some(uploads),
        Some(bind_groups),
        Some(cpu_buffer),
        Some(gpu_buffer),
    ) = (
        gpu.as_deref(),
        buffers.as_deref_mut(),
        uploads.as_deref_mut(),
        bind_groups.as_deref_mut(),
        cpu_buffer.as_deref(),
        gpu_buffer.as_deref_mut(),
    )
    else {
        return;
    };

    gpu_buffer
        .upload(gpu, buffers, uploads, bind_groups, cpu_buffer)
        .expect("failed to queue instance buffer upload");
}

#[cfg(test)]
#[path = "tests/instance_gpu_buffer/mod.rs"]
mod tests;
