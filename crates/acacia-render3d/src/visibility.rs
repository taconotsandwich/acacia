use acacia_ecs::GlobalTransform3D;
use acacia_ecs::Resource;
use acacia_mesh::BoundingBox;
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
        for word in &mut self.bits {
            *word = 0;
        }
    }
}

impl Default for VisibilityBitset3D {
    fn default() -> Self {
        Self::new()
    }
}

/// Compute a world-space bounding sphere from an AABB and a GlobalTransform3D.
pub fn bounding_sphere(bounds: &BoundingBox, transform: &GlobalTransform3D) -> (Vec3, f32) {
    let local_center = Vec3::new(
        (bounds.min[0] + bounds.max[0]) * 0.5,
        (bounds.min[1] + bounds.max[1]) * 0.5,
        (bounds.min[2] + bounds.max[2]) * 0.5,
    );
    let local_half_extents = Vec3::new(
        (bounds.max[0] - bounds.min[0]) * 0.5,
        (bounds.max[1] - bounds.min[1]) * 0.5,
        (bounds.max[2] - bounds.min[2]) * 0.5,
    );
    let center = transform.position + transform.rotation * (local_center * transform.scale);
    let max_scale = transform
        .scale
        .x
        .abs()
        .max(transform.scale.y.abs())
        .max(transform.scale.z.abs());
    let radius = local_half_extents.length() * max_scale;
    (center, radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitset_set_and_test() {
        let mut bs = VisibilityBitset3D::new();
        bs.set(0, true);
        bs.set(63, true);
        bs.set(64, true);
        bs.set(127, true);

        assert!(bs.test(0));
        assert!(bs.test(63));
        assert!(bs.test(64));
        assert!(bs.test(127));
        assert!(!bs.test(1));
        assert!(!bs.test(65));
    }

    #[test]
    fn bitset_clear() {
        let mut bs = VisibilityBitset3D::new();
        bs.set(10, true);
        bs.set(100, true);
        assert!(bs.test(10));
        bs.clear();
        assert!(!bs.test(10));
        assert!(!bs.test(100));
    }

    #[test]
    fn bitset_resize() {
        let mut bs = VisibilityBitset3D::new();
        bs.resize(200);
        assert!(bs.bits.len() >= 4); // 200/64 = 3.125 -> 4 words
        bs.set(199, true);
        assert!(bs.test(199));
    }

    #[test]
    fn bitset_out_of_range_returns_false() {
        let bs = VisibilityBitset3D::new();
        assert!(!bs.test(9999));
    }

    #[test]
    fn bitset_word_boundary_63_64() {
        let mut bs = VisibilityBitset3D::new();
        bs.set(63, true);
        bs.set(64, true);
        assert!(bs.test(63));
        assert!(bs.test(64));
        assert!(!bs.test(62));
        assert!(!bs.test(65));
    }

    #[test]
    fn bounding_sphere_identity_transform() {
        let bounds = BoundingBox {
            min: [-1.0, -1.0, -1.0],
            max: [1.0, 1.0, 1.0],
        };
        let transform = GlobalTransform3D::identity();
        let (center, radius) = bounding_sphere(&bounds, &transform);
        assert!((center - Vec3::ZERO).length() < 1e-5);
        assert!((radius - 3.0f32.sqrt()).abs() < 1e-5);
    }

    #[test]
    fn bounding_sphere_scaled_transform() {
        let bounds = BoundingBox {
            min: [-1.0, -1.0, -1.0],
            max: [1.0, 1.0, 1.0],
        };
        let transform = GlobalTransform3D {
            scale: Vec3::new(2.0, 2.0, 2.0),
            ..GlobalTransform3D::identity()
        };
        let (_, radius) = bounding_sphere(&bounds, &transform);
        assert!((radius - 2.0 * 3.0f32.sqrt()).abs() < 1e-5);
    }

    #[test]
    fn bounding_sphere_translated_transform() {
        let bounds = BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [2.0, 2.0, 2.0],
        };
        let transform = GlobalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            ..GlobalTransform3D::identity()
        };
        let (center, _) = bounding_sphere(&bounds, &transform);
        assert!((center.x - 11.0).abs() < 1e-5);
        assert!((center.y - 1.0).abs() < 1e-5);
        assert!((center.z - 1.0).abs() < 1e-5);
    }
}
