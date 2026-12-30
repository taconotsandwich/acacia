use acacia_ecs::Resource;
use bytemuck::{Pod, Zeroable};

const DEFAULT_CAPACITY: u32 = 4096;

/// Flag bit in [`InstanceData::flags`] marking a camera-facing billboard quad
/// whose `model_matrix` stores world center in column 3 and `(scale_x, scale_y)`
/// in `(m[0].x, m[1].y)` for vertex-shader orientation.
pub const INSTANCE_FLAG_BILLBOARD: u32 = 1;

/// Flag bit in [`InstanceData::flags`] opting this instance out of receiving
/// direct shadow maps and screen-space contact shadows. Cloud shadows, baked
/// lightmaps, probes, and ambient light are unaffected.
pub const INSTANCE_FLAG_NO_RECEIVE_SHADOWS: u32 = 2;

/// Bitmask covering the instance behavior flags in the low byte of
/// [`InstanceData::flags`].
pub const INSTANCE_FLAGS_MASK: u32 = 0xFF;

/// Bit shift of the 24-bit `ObjectUniformTable` 16-byte block offset stored in
/// the upper bits of [`InstanceData::flags`].
pub const INSTANCE_OVERRIDE_SLOT_SHIFT: u32 = 8;

/// Largest 16-byte block offset that fits in [`InstanceData::flags`]; slot 0
/// means the draw reads its shared material uniform buffer directly.
pub const INSTANCE_MAX_OVERRIDE_SLOT: u32 = 0x00FF_FFFF;

/// Pack behavior flags (low 8 bits) and a 24-bit override table slot into
/// [`InstanceData::flags`].
pub const fn pack_instance_flags(low_flags: u32, override_slot: u32) -> u32 {
    (low_flags & INSTANCE_FLAGS_MASK) | ((override_slot & INSTANCE_MAX_OVERRIDE_SLOT) << INSTANCE_OVERRIDE_SLOT_SHIFT)
}

/// Extract the low-byte instance behavior flags from [`InstanceData::flags`].
pub const fn instance_low_flags(flags: u32) -> u32 {
    flags & INSTANCE_FLAGS_MASK
}

/// Extract the 24-bit override table slot from [`InstanceData::flags`].
pub const fn instance_override_slot(flags: u32) -> u32 {
    flags >> INSTANCE_OVERRIDE_SLOT_SHIFT
}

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
    /// Context-dependent 32-bit batch or receiver identifier:
    /// - `0` in resident [`InstanceTable`](crate::InstanceTable) records (direct
    ///   table draws derive the 1-based receiver slot from `instance_index + 1`).
    /// - 0-based batch index when staged in [`InstanceBuffer`] for
    ///   [`AcaciaGpuCullFeature`](crate::AcaciaGpuCullFeature) with
    ///   [`MultiBatchCull`](crate::MultiBatchCull).
    /// - 1-based [`InstanceTable`](crate::InstanceTable) receiver slot
    ///   (`table_slot + 1`) in compacted records written by
    ///   `shaders/cull/opaque_compact.wgsl`, read by `shaders/common/vertex.wgsl`
    ///   so deferred lighting can resolve the entity's table row.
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
    /// Instance behavior flags ([`INSTANCE_FLAG_BILLBOARD`],
    /// [`INSTANCE_FLAG_NO_RECEIVE_SHADOWS`]) in the low byte and a 24-bit
    /// `ObjectUniformTable` override slot in bits 8..31.
    pub flags: u32,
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
    let uuid = material.0.value();
    let bytes = uuid.as_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// Sanitize an authored billboard quad size so non-finite values fall back to
/// `1.0` and neither axis collapses below `0.001`.
pub fn sanitize_billboard_size(size: glam::Vec2) -> glam::Vec2 {
    glam::Vec2::new(
        if size.x.is_finite() { size.x.abs() } else { 1.0 },
        if size.y.is_finite() { size.y.abs() } else { 1.0 },
    )
    .max(glam::Vec2::splat(0.001))
}

/// World-space billboard quad extents from authored `size` and entity `scale`.
pub fn billboard_extents(size: glam::Vec2, transform_scale: glam::Vec3) -> glam::Vec2 {
    let size = sanitize_billboard_size(size);
    let sx = if transform_scale.x.is_finite() {
        transform_scale.x.abs().max(0.001)
    } else {
        1.0
    };
    let sy = if transform_scale.y.is_finite() {
        transform_scale.y.abs().max(0.001)
    } else {
        1.0
    };
    glam::Vec2::new(size.x * sx, size.y * sy)
}

/// World-space bounding-sphere radius enclosing a billboard at any view angle.
pub fn billboard_bounding_radius(size: glam::Vec2, transform_scale: glam::Vec3) -> f32 {
    let size = sanitize_billboard_size(size);
    let scale_len = transform_scale.length();
    let scale_factor = if scale_len.is_finite() { scale_len.max(1.0) } else { 1.0 };
    size.x.max(size.y) * scale_factor * 0.5
}

/// Base matrix stored in `InstanceTable` for a billboard: world center in
/// column 3 and `(scale_x, scale_y)` in `(m[0].x, m[1].y)` for the vertex
/// shader to orient against each view.
pub fn billboard_instance_matrix(center: glam::Vec3, extents: glam::Vec2) -> glam::Mat4 {
    glam::Mat4::from_cols(
        glam::Vec4::new(extents.x, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, extents.y, 0.0, 0.0),
        glam::Vec4::Z,
        center.extend(1.0),
    )
}

#[cfg(test)]
#[path = "tests/instance_buffer/mod.rs"]
mod tests;
