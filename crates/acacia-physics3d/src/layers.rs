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
#[path = "tests/layers/mod.rs"]
mod tests;
