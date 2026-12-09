use acacia_ecs::Resource;
use bytemuck::{Pod, Zeroable};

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
    /// Render layers the instance draws on (`RenderLayers` bits).
    pub layer_mask: u32,
    /// Padding to align to 16 bytes.
    pub _padding: f32,
    /// Model matrix from the previous rendered frame.
    pub previous_model_matrix: [[f32; 4]; 4],
}

// Compile-time assertion: InstanceData must be exactly 176 bytes.
const _: () = assert!(
    std::mem::size_of::<InstanceData>() == 176,
    "InstanceData must be exactly 176 bytes"
);

/// ECS resource staging the instance records of a GPU-driven batch.
///
/// The GPU-driven batch builders pack their batches' records into this
/// buffer. The GPU culling pass reads it to produce indirect draw arguments.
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
}

impl Default for InstanceBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Map a `MaterialId` (a UUID) to a stable 32-bit identifier for the GPU
/// instance record. The record is consumed by debug/lookup paths that only
/// require a non-zero discriminator; the real material bind groups are still
/// resolved CPU-side.
pub fn hash_material_id(material: &crate::components::MaterialId) -> u32 {
    let uuid = material.0.uuid();
    let bytes = uuid.as_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

#[cfg(test)]
#[path = "tests/instance_buffer/mod.rs"]
mod tests;
