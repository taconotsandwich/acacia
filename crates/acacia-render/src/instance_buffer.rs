use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{GlobalTransform3D, Resource};
use acacia_gpu::{BufferDescriptor, BufferHandle, BufferStore, GpuDevice};
use bytemuck::{Pod, Zeroable};
use glam::Mat4;

use crate::components::{MeshFilter, MeshRenderer};
use crate::lod::{LodCrossfade, LodIndex};
use crate::visibility::{bounding_sphere, VisibilityBitset};

const DEFAULT_CAPACITY: u32 = 4096;

/// GPU instance data for a single renderable entity.
/// This struct is uploaded to a storage buffer and indexed by `instance_index` in shaders.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InstanceData {
    /// Model matrix (column-major).
    pub model_matrix: [[f32; 4]; 4],
    /// Bounding sphere center in world space.
    pub bounds_center: [f32; 3],
    /// Bounding sphere radius.
    pub bounds_radius: f32,
    /// Mesh ID for vertex/index buffer lookup.
    pub mesh_id: u32,
    /// Material ID for bind group lookup.
    pub material_id: u32,
    /// Entity index for debug/picking.
    pub entity_index: u32,
    /// Currently selected LOD level.
    pub lod_level: u32,
    /// Crossfade factor for LOD transitions (0 = fully visible, 1 = fully discarded).
    pub crossfade_factor: f32,
    /// Padding to align to 16 bytes.
    pub _padding: [f32; 3],
}

// Compile-time assertion: InstanceData must be exactly 112 bytes.
const _: () = assert!(
    std::mem::size_of::<InstanceData>() == 112,
    "InstanceData must be exactly 112 bytes"
);

/// ECS resource managing the GPU instance buffer.
///
/// Each frame, visible entities are packed into this buffer.
/// The GPU culling pass reads it to produce indirect draw arguments.
///
/// The CPU-side records are partitioned: every entry with
/// `crossfade_factor == 0.0` is placed first, followed by every entry with
/// `crossfade_factor != 0.0`. The split point is exposed by
/// [`Self::crossfade_count`] so the draw loop can dispatch the LOD_CROSSFADE
/// pipeline variant only over the trailing crossfade slice.
pub struct InstanceBuffer {
    /// CPU-side staging data, partitioned non-crossfade first then crossfade.
    data: Vec<InstanceData>,
    /// Number of trailing records with non-zero `crossfade_factor`.
    crossfade_count: u32,
    /// Maximum number of instances the GPU buffer can hold.
    capacity: u32,
    gpu_buffer: Option<BufferHandle>,
    gpu_capacity_bytes: u64,
    dirty: bool,
}

impl Resource for InstanceBuffer {}

impl InstanceBuffer {
    pub fn new() -> Self {
        Self {
            data: Vec::new(),
            crossfade_count: 0,
            capacity: DEFAULT_CAPACITY,
            gpu_buffer: None,
            gpu_capacity_bytes: 0,
            dirty: false,
        }
    }

    pub fn with_capacity(capacity: u32) -> Self {
        Self {
            data: Vec::with_capacity(capacity as usize),
            crossfade_count: 0,
            capacity,
            gpu_buffer: None,
            gpu_capacity_bytes: 0,
            dirty: false,
        }
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.crossfade_count = 0;
        self.dirty = true;
    }

    /// Append an instance, automatically maintaining the
    /// non-crossfade-then-crossfade partition. Crossfade entries
    /// (`crossfade_factor != 0.0`) are appended to the end; non-crossfade
    /// entries are inserted at the partition boundary so the leading prefix
    /// remains exclusively non-crossfade.
    pub fn push(&mut self, instance: InstanceData) {
        if instance.crossfade_factor != 0.0 {
            self.data.push(instance);
            self.crossfade_count = self.crossfade_count.saturating_add(1);
        } else {
            let boundary = self.non_crossfade_count() as usize;
            self.data.insert(boundary, instance);
        }
        self.dirty = true;
    }

    pub fn try_push(&mut self, instance: InstanceData) -> bool {
        if self.data.len() >= self.capacity as usize {
            return false;
        }
        self.push(instance);
        true
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.data)
    }

    pub fn data(&self) -> &[InstanceData] {
        &self.data
    }

    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn gpu_buffer(&self) -> Option<BufferHandle> {
        self.gpu_buffer
    }

    /// Number of trailing records whose `crossfade_factor != 0.0`.
    pub fn crossfade_count(&self) -> u32 {
        self.crossfade_count
    }

    /// Number of leading records whose `crossfade_factor == 0.0`.
    pub fn non_crossfade_count(&self) -> u32 {
        (self.data.len() as u32).saturating_sub(self.crossfade_count)
    }

    pub fn upload(&mut self, gpu: &GpuDevice, buffers: &mut BufferStore) -> Option<BufferHandle> {
        if self.data.is_empty() {
            return None;
        }

        let required_bytes = self.as_bytes().len() as u64;
        if self.gpu_buffer.is_none() || self.gpu_capacity_bytes < required_bytes {
            if let Some(old) = self.gpu_buffer.take() {
                let _ = buffers.destroy(old);
            }
            self.gpu_buffer = Some(buffers.create(
                gpu,
                &BufferDescriptor {
                    label: "instance_data",
                    size: required_bytes.max(1),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                },
            ));
            self.gpu_capacity_bytes = required_bytes.max(1);
            self.dirty = true;
        }

        let handle = self.gpu_buffer?;
        if self.dirty {
            let bytes = self.as_bytes().to_vec();
            if buffers.write(gpu, handle, 0, &bytes).is_err() {
                return None;
            }
            self.dirty = false;
        }
        Some(handle)
    }

    /// Rewrite the `material_id` of any instance whose `entity_index` is present
    /// in `slots`, replacing it with the GPU-driven bindless material slot.
    ///
    /// The generic packing path stores a content-hash discriminator in
    /// `material_id` (see `instance_data_for_command` / `hash_material_id`), but
    /// the GPU-driven *bindless* unlit fragment indexes the dense
    /// `material_params` / bindless-texture arrays by this field. Those two
    /// meanings only need to agree for draws routed through the GPU-driven path,
    /// so the camera collect calls this after rebuilding the buffer to reconcile
    /// the eligible entities (everything else keeps its hash and stays on the
    /// legacy pipeline). A no-op when `slots` is empty.
    pub fn remap_material_ids(&mut self, slots: &std::collections::HashMap<u32, u32>) {
        if slots.is_empty() {
            return;
        }
        for instance in &mut self.data {
            if let Some(&slot) = slots.get(&instance.entity_index) {
                instance.material_id = slot;
            }
        }
        self.dirty = true;
    }
}

impl Default for InstanceBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Per-frame extract pass that walks visible renderable entities and packs
/// their `InstanceData` into the [`InstanceBuffer`] resource.
///
/// Runs in `PreRender` after `lod_select_system` so the freshly written
/// `LodIndex` and `LodCrossfade` components are observable. The CPU-side
/// buffer is cleared at the top of the frame; GPU upload is performed by a
/// later pass when the buffer is bound to the PBR/Lit/Stylized pipelines.
///
/// Entities are skipped when:
/// - they fail the [`VisibilityBitset`] frustum-cull test,
/// - they have no [`MeshFilter`] component (enforced by the query),
/// - their mesh handle is not yet loaded (no usable bounding sphere).
#[allow(clippy::type_complexity)]
pub fn extract_instance_buffer_system(
    renderables: Query<
        '_,
        (
            Entity,
            &GlobalTransform3D,
            &MeshFilter,
            Option<&MeshRenderer>,
            Option<&LodIndex>,
            Option<&LodCrossfade>,
        ),
    >,
    visibility: Res<VisibilityBitset>,
    mut buffer: ResMut<InstanceBuffer>,
) {
    buffer.clear();

    for (entity, transform, mesh_filter, renderer, lod, crossfade) in renderables.iter() {
        if !visibility.test(entity.index()) {
            continue;
        }

        let Some(mesh) = mesh_filter.mesh.get() else {
            continue;
        };

        let (center, radius) = bounding_sphere(&mesh.bounds, transform);
        let model_matrix = Mat4::from_scale_rotation_translation(
            transform.scale,
            transform.rotation,
            transform.position,
        );
        let material_id = renderer.map(|r| hash_material_id(&r.material)).unwrap_or(0);

        buffer.push(InstanceData {
            model_matrix: model_matrix.to_cols_array_2d(),
            bounds_center: center.to_array(),
            bounds_radius: radius,
            mesh_id: entity.index(),
            material_id,
            entity_index: entity.index(),
            lod_level: u32::from(lod.copied().unwrap_or_default().0),
            crossfade_factor: crossfade.copied().unwrap_or_default().0,
            _padding: [0.0; 3],
        });
    }
}

/// Map a `MaterialId` (a UUID) to a stable 32-bit identifier for the GPU
/// instance record. The buffer is consumed by debug/lookup paths that only
/// require a non-zero discriminator; the real material bind groups are still
/// resolved CPU-side.
fn hash_material_id(material: &crate::components::MaterialId) -> u32 {
    let uuid = material.0.uuid();
    let bytes = uuid.as_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_data_size() {
        assert_eq!(std::mem::size_of::<InstanceData>(), 112);
    }

    #[test]
    fn instance_data_is_pod() {
        // If this compiles, InstanceData satisfies Pod + Zeroable.
        let _zero: InstanceData = bytemuck::Zeroable::zeroed();
        let bytes: &[u8] = bytemuck::bytes_of(&_zero);
        assert_eq!(bytes.len(), 112);
    }

    #[test]
    fn push_clear_len() {
        let mut buf = InstanceBuffer::new();
        assert!(buf.is_empty());
        assert_eq!(buf.len(), 0);
        assert_eq!(buf.crossfade_count(), 0);
        assert_eq!(buf.non_crossfade_count(), 0);

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.len(), 1);
        assert!(!buf.is_empty());
        assert_eq!(buf.crossfade_count(), 0);
        assert_eq!(buf.non_crossfade_count(), 1);

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.len(), 2);
        assert_eq!(buf.crossfade_count(), 0);
        assert_eq!(buf.non_crossfade_count(), 2);

        buf.clear();
        assert_eq!(buf.len(), 0);
        assert!(buf.is_empty());
        assert_eq!(buf.crossfade_count(), 0);
    }

    fn make_instance(entity_index: u32, crossfade: f32) -> InstanceData {
        let mut zero: InstanceData = bytemuck::Zeroable::zeroed();
        zero.entity_index = entity_index;
        zero.crossfade_factor = crossfade;
        zero
    }

    #[test]
    fn push_partitions_non_crossfade_before_crossfade() {
        // Interleaved insertion order — partition invariant must hold regardless.
        let mut buf = InstanceBuffer::new();
        buf.push(make_instance(10, 0.5));
        buf.push(make_instance(20, 0.0));
        buf.push(make_instance(30, 0.25));
        buf.push(make_instance(40, 0.0));

        assert_eq!(buf.len(), 4);
        assert_eq!(buf.non_crossfade_count(), 2);
        assert_eq!(buf.crossfade_count(), 2);

        let records: &[InstanceData] = bytemuck::cast_slice(buf.as_bytes());
        // Leading prefix: all non-crossfade.
        assert_eq!(records[0].crossfade_factor, 0.0);
        assert_eq!(records[1].crossfade_factor, 0.0);
        // Trailing suffix: all crossfade.
        assert_ne!(records[2].crossfade_factor, 0.0);
        assert_ne!(records[3].crossfade_factor, 0.0);
    }

    #[test]
    fn push_all_crossfade_yields_all_in_crossfade_partition() {
        let mut buf = InstanceBuffer::new();
        buf.push(make_instance(1, 0.5));
        buf.push(make_instance(2, 0.75));
        assert_eq!(buf.crossfade_count(), 2);
        assert_eq!(buf.non_crossfade_count(), 0);
    }

    #[test]
    fn push_all_non_crossfade_yields_all_in_non_crossfade_partition() {
        let mut buf = InstanceBuffer::new();
        buf.push(make_instance(1, 0.0));
        buf.push(make_instance(2, 0.0));
        assert_eq!(buf.crossfade_count(), 0);
        assert_eq!(buf.non_crossfade_count(), 2);
    }

    #[test]
    fn as_bytes_returns_correct_count() {
        let mut buf = InstanceBuffer::new();
        assert!(buf.as_bytes().is_empty());

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.as_bytes().len(), 112);

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.as_bytes().len(), 224);
    }

    #[test]
    fn with_capacity_sets_capacity() {
        let buf = InstanceBuffer::with_capacity(8192);
        assert_eq!(buf.capacity(), 8192);
        assert!(buf.is_empty());
    }

    #[test]
    fn try_push_respects_capacity() {
        let mut buf = InstanceBuffer::with_capacity(1);
        assert!(buf.try_push(bytemuck::Zeroable::zeroed()));
        assert!(!buf.try_push(bytemuck::Zeroable::zeroed()));
        assert_eq!(buf.len(), 1);
    }

    #[test]
    fn data_exposes_staged_instances() {
        let mut buf = InstanceBuffer::new();
        let instance = InstanceData {
            entity_index: 42,
            ..bytemuck::Zeroable::zeroed()
        };
        buf.push(instance);

        assert_eq!(buf.data()[0].entity_index, 42);
    }
}
