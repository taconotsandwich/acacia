use acacia_core::Aabb3D;
use acacia_core::engine::ToGlam;
use acacia_ecs::Resource;
use acacia_ecs::WorldTransform3D;
use glam::Vec3;

/// One bit per entity index. Set by frustum culling, read by draw passes.
pub struct VisibilityBitset3D {
    bits: Vec<u64>,
}

impl Resource for VisibilityBitset3D {}

impl VisibilityBitset3D {
    pub fn new() -> Self {
        Self { bits: Vec::new() }
    }

    /// Resize to fit at least `count` entity indices.
    pub fn resize(&mut self, count: usize) {
        let words = count.div_ceil(64);
        if self.bits.len() < words {
            self.bits.resize(words, 0);
        }
    }

    /// Mark an entity as visible or not.
    pub fn set(&mut self, index: u32, visible: bool) {
        let word = index as usize / 64;
        let bit = index as usize % 64;
        if word >= self.bits.len() {
            self.bits.resize(word + 1, 0);
        }
        if visible {
            self.bits[word] |= 1u64 << bit;
        } else {
            self.bits[word] &= !(1u64 << bit);
        }
    }

    /// Test whether an entity is visible.
    pub fn test(&self, index: u32) -> bool {
        let word = index as usize / 64;
        let bit = index as usize % 64;
        if word >= self.bits.len() {
            return false;
        }
        self.bits[word] & (1u64 << bit) != 0
    }

    /// Clear all bits to invisible.
    pub fn clear(&mut self) {
        self.bits.fill(0);
    }

    /// Raw 64-bit visibility words, one bit per entity index.
    pub fn as_raw_words(&self) -> &[u64] {
        &self.bits
    }
}

impl Default for VisibilityBitset3D {
    fn default() -> Self {
        Self::new()
    }
}

/// Compute a world-space bounding sphere from an AABB and a WorldTransform3D.
pub fn bounding_sphere(bounds: &Aabb3D, transform: &WorldTransform3D) -> (Vec3, f32) {
    let center = transform.position().to_glam()
        + transform.rotation().to_glam() * (bounds.center().to_glam() * transform.scale().to_glam());
    let max_scale = transform
        .scale()
        .x
        .abs()
        .max(transform.scale().y.abs())
        .max(transform.scale().z.abs());
    let radius = bounds.half_extents().length() * max_scale;
    (center, radius)
}

/// Shared bounds for CPU visibility, camera draws, LOD selection and instance
/// extraction. Non-finite deformation is explicitly uncullable, never replaced
/// by the undeformed bounds of a different pose.
pub fn render_bounding_sphere(
    bounds: &Aabb3D,
    transform: &WorldTransform3D,
    skinned: Option<&crate::SkinnedMeshRenderer>,
) -> (Vec3, f32) {
    match skinned {
        None => bounding_sphere(bounds, transform),
        Some(skinned) => skinned
            .local_bounds(bounds)
            .map(|bounds| bounding_sphere(&bounds, transform))
            .unwrap_or((transform.position().to_glam(), f32::INFINITY)),
    }
}

#[cfg(test)]
#[path = "tests/visibility/mod.rs"]
mod tests;
