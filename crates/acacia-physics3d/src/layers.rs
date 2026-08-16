use acacia_ecs::{Component, Resource};
use serde::{Deserialize, Serialize};

/// Collision matrix: determines which layer pairs can collide.
/// Stored as a 32x32 bitmask matrix (symmetric).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionMatrix3D {
    /// For each layer i, `masks[i]` is a bitmask of layers that layer i can collide with.
    masks: [u32; 32],
}

impl CollisionMatrix3D {
    /// Create a new collision matrix where all layers collide with all layers.
    pub fn all() -> Self {
        Self {
            masks: [u32::MAX; 32],
        }
    }

    /// Create a new collision matrix where no layers collide.
    pub fn none() -> Self {
        Self { masks: [0; 32] }
    }

    /// Build a matrix from raw per-layer bitmask rows. Used to apply the
    /// authored `CollisionMatrices` bridge resource published by project
    /// settings.
    pub fn from_masks(masks: [u32; 32]) -> Self {
        Self { masks }
    }

    /// Borrow the raw per-layer bitmask rows.
    pub fn masks(&self) -> &[u32; 32] {
        &self.masks
    }

    /// Enable collision between two layers (symmetric).
    pub fn enable(&mut self, layer_a: u32, layer_b: u32) {
        assert!(layer_a < 32 && layer_b < 32, "layer must be 0..=31");
        self.masks[layer_a as usize] |= 1 << layer_b;
        self.masks[layer_b as usize] |= 1 << layer_a;
    }

    /// Disable collision between two layers (symmetric).
    pub fn disable(&mut self, layer_a: u32, layer_b: u32) {
        assert!(layer_a < 32 && layer_b < 32, "layer must be 0..=31");
        self.masks[layer_a as usize] &= !(1 << layer_b);
        self.masks[layer_b as usize] &= !(1 << layer_a);
    }

    /// Check if two layers can collide.
    pub fn can_collide(&self, layer_a: u32, layer_b: u32) -> bool {
        assert!(layer_a < 32 && layer_b < 32, "layer must be 0..=31");
        self.masks[layer_a as usize] & (1 << layer_b) != 0
    }

    /// Set the full collision mask for a single layer.
    /// Used when loading layer settings from project settings files.
    pub fn set_mask(&mut self, layer: u32, mask: u32) {
        assert!(layer < 32, "layer must be 0..=31");
        self.masks[layer as usize] = mask;
    }

    /// Get the collision mask for a single layer.
    pub fn get_mask(&self, layer: u32) -> u32 {
        assert!(layer < 32, "layer must be 0..=31");
        self.masks[layer as usize]
    }

    /// Compute the filter mask for a given entity layer bitmask.
    /// Returns a bitmask of all layers that the entity's layers can collide with.
    pub fn compute_filter_mask(&self, entity_layers: u32) -> u32 {
        let mut filter = 0u32;
        for bit in 0..32u32 {
            if entity_layers & (1 << bit) != 0 {
                filter |= self.masks[bit as usize];
            }
        }
        filter
    }
}

impl Default for CollisionMatrix3D {
    fn default() -> Self {
        Self::all()
    }
}

impl Resource for CollisionMatrix3D {}

/// Layer membership bitmask for an entity.
///
/// Each bit represents membership in one of 32 collision layers.
/// Used together with `CollisionMatrix3D` to determine which entities can collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Layers3D {
    /// Bitmask of layer memberships. Bit `i` = member of layer `i`.
    pub bits: u32,
}

impl Component for Layers3D {
    fn name() -> &'static str {
        "Layers3D"
    }
}

impl Layers3D {
    /// Create a `Layers3D` value from a raw bitmask.
    pub fn from_bits(bits: u32) -> Self {
        Self { bits }
    }

    /// Create a `Layers3D` value with a single layer set.
    pub fn single(layer: u32) -> Self {
        assert!(layer < 32, "layer index must be 0..=31");
        Self { bits: 1 << layer }
    }

    /// Returns `true` if the entity is a member of `layer`.
    pub fn contains(&self, layer: u32) -> bool {
        assert!(layer < 32, "layer index must be 0..=31");
        self.bits & (1 << layer) != 0
    }
}

impl Default for Layers3D {
    fn default() -> Self {
        Self { bits: 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_matrix_everything_collides() {
        let matrix = CollisionMatrix3D::all();
        for a in 0..32 {
            for b in 0..32 {
                assert!(matrix.can_collide(a, b));
            }
        }
    }

    #[test]
    fn none_matrix_nothing_collides() {
        let matrix = CollisionMatrix3D::none();
        for a in 0..32 {
            for b in 0..32 {
                assert!(!matrix.can_collide(a, b));
            }
        }
    }

    #[test]
    fn enable_is_symmetric() {
        let mut matrix = CollisionMatrix3D::none();
        matrix.enable(0, 5);
        assert!(matrix.can_collide(0, 5));
        assert!(matrix.can_collide(5, 0));
    }

    #[test]
    fn disable_is_symmetric() {
        let mut matrix = CollisionMatrix3D::all();
        matrix.disable(1, 3);
        assert!(!matrix.can_collide(1, 3));
        assert!(!matrix.can_collide(3, 1));
    }

    #[test]
    fn compute_filter_mask() {
        let mut matrix = CollisionMatrix3D::none();
        matrix.enable(0, 1);
        matrix.enable(0, 2);
        matrix.enable(1, 3);

        let filter = matrix.compute_filter_mask(1 << 0);
        assert_eq!(filter & (1 << 1), 1 << 1);
        assert_eq!(filter & (1 << 2), 1 << 2);
        assert_eq!(filter & (1 << 3), 0);
    }

    #[test]
    fn compute_filter_mask_multi_layer() {
        let mut matrix = CollisionMatrix3D::none();
        matrix.enable(0, 5);
        matrix.enable(1, 6);

        let entity_layers = (1 << 0) | (1 << 1);
        let filter = matrix.compute_filter_mask(entity_layers);
        assert!(filter & (1 << 5) != 0);
        assert!(filter & (1 << 6) != 0);
    }

    #[test]
    fn collision_matrix_serde_round_trip() {
        let mut matrix = CollisionMatrix3D::none();
        matrix.enable(0, 1);
        matrix.enable(2, 3);
        let json = serde_json::to_string(&matrix).unwrap();
        let deserialized: CollisionMatrix3D = serde_json::from_str(&json).unwrap();
        assert_eq!(matrix, deserialized);
    }

    #[test]
    fn default_matrix_is_all() {
        let matrix = CollisionMatrix3D::default();
        assert!(matrix.can_collide(0, 31));
    }

    #[test]
    fn set_mask_updates_single_layer() {
        let mut matrix = CollisionMatrix3D::all();
        matrix.set_mask(5, 0b1010);
        assert_eq!(matrix.get_mask(5), 0b1010);
        // Other layers unchanged
        assert_eq!(matrix.get_mask(0), u32::MAX);
        assert_eq!(matrix.get_mask(4), u32::MAX);
    }

    #[test]
    fn get_mask_default_is_all_ones() {
        let matrix = CollisionMatrix3D::all();
        for i in 0..32 {
            assert_eq!(matrix.get_mask(i), u32::MAX);
        }
    }

    #[test]
    fn set_mask_to_zero_disables_all_collisions() {
        let mut matrix = CollisionMatrix3D::all();
        matrix.set_mask(0, 0);
        assert!(!matrix.can_collide(0, 1));
        // But 1->0 still collides (asymmetric set_mask)
        assert!(matrix.can_collide(1, 0));
    }
}
