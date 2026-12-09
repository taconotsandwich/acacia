use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, Resource};
use bytemuck::{Pod, Zeroable};
use glam::Mat4;

use crate::components::{MeshFilter3D, MeshRenderer3D};
use crate::lod::{LodCrossfade, LodIndex};
use crate::visibility::VisibilityBitset3D;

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
    /// Signed dither factor for LOD transitions: 0 is fully visible, `f` in
    /// `(0, 1]` discards that share of the outgoing level's pixels (all of
    /// them at 1), and `-f` keeps exactly those pixels for the incoming level.
    pub crossfade_factor: f32,
    /// Published baked-indirect metadata row, zero for ordinary indirect light.
    pub gi_index: u32,
    /// Padding to align to 16 bytes.
    pub _padding: [f32; 2],
    /// Model matrix from the previous rendered frame.
    pub previous_model_matrix: [[f32; 4]; 4],
}

// Compile-time assertion: InstanceData must be exactly 176 bytes.
const _: () = assert!(
    std::mem::size_of::<InstanceData>() == 176,
    "InstanceData must be exactly 176 bytes"
);

/// ECS resource staging instance records for render preparation.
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
    /// Maximum number of instances this staging buffer accepts.
    capacity: u32,
}

impl Resource for InstanceBuffer {}

impl InstanceBuffer {
    pub fn new() -> Self {
        Self {
            data: Vec::new(),
            crossfade_count: 0,
            capacity: DEFAULT_CAPACITY,
        }
    }

    pub fn with_capacity(capacity: u32) -> Self {
        Self {
            data: Vec::with_capacity(capacity as usize),
            crossfade_count: 0,
            capacity,
        }
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.crossfade_count = 0;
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

    /// Fill previous matrices from the renderables' shared frame history.
    pub fn set_previous_models(&mut self, previous: &std::collections::HashMap<u32, [[f32; 4]; 4]>) {
        for instance in &mut self.data {
            instance.previous_model_matrix = previous
                .get(&instance.entity_index)
                .copied()
                .unwrap_or(instance.model_matrix);
        }
    }

    /// Assign published baked-lighting rows to this camera's packed records.
    pub fn set_gi_indices(&mut self, indices: &std::collections::HashMap<u32, u32>) {
        for instance in &mut self.data {
            instance.gi_index = indices.get(&instance.entity_index).copied().unwrap_or(0);
        }
    }

    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// Number of trailing records whose `crossfade_factor != 0.0`.
    pub fn crossfade_count(&self) -> u32 {
        self.crossfade_count
    }

    /// Number of leading records whose `crossfade_factor == 0.0`.
    pub fn non_crossfade_count(&self) -> u32 {
        (self.data.len() as u32).saturating_sub(self.crossfade_count)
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
/// - they fail the [`VisibilityBitset3D`] frustum-cull test,
/// - they have no [`MeshFilter3D`] component (enforced by the query),
/// - their mesh handle is not yet loaded (no usable bounding sphere).
#[allow(clippy::type_complexity)]
pub fn extract_instance_buffer_system(
    renderables: Query<
        '_,
        (
            Entity,
            &GlobalTransform3D,
            &MeshFilter3D,
            Option<&MeshRenderer3D>,
            Option<&LodIndex>,
            Option<&LodCrossfade>,
            Option<&crate::SkinnedMeshRenderer3D>,
        ),
        Active,
    >,
    visibility: Res<VisibilityBitset3D>,
    mut buffer: ResMut<InstanceBuffer>,
) {
    buffer.clear();

    for (entity, transform, mesh_filter, renderer, lod, crossfade, skinned) in renderables.iter() {
        if !visibility.test(entity.index()) {
            continue;
        }

        let Some(mesh) = mesh_filter.mesh.get() else {
            continue;
        };

        let (center, radius) = crate::render_bounding_sphere(&mesh.bounds, transform, skinned);
        let model_matrix =
            Mat4::from_scale_rotation_translation(transform.scale, transform.rotation, transform.position);
        let material_id = renderer.map(|r| hash_material_id(&r.material)).unwrap_or(0);

        buffer.push(InstanceData {
            model_matrix: model_matrix.to_cols_array_2d(),
            previous_model_matrix: model_matrix.to_cols_array_2d(),
            bounds_center: center.to_array(),
            bounds_radius: radius,
            mesh_id: entity.index(),
            material_id,
            entity_index: entity.index(),
            lod_level: u32::from(lod.copied().unwrap_or_default().0),
            crossfade_factor: crossfade.copied().unwrap_or_default().0,
            gi_index: 0,
            _padding: [0.0; 2],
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
#[path = "tests/instance_buffer/mod.rs"]
mod tests;
