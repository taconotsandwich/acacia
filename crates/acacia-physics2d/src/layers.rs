//! `Layers2D` component and `CollisionMatrix2D` resource. Layer-based
//! collision filtering. Direct port of
//! [`crates/acacia-physics/src/layers.rs`](crates/acacia-physics/src/layers.rs)
//! — duplicated rather than shared per plan deviation §2 (slice A's
//! `BodyType2D` precedent). Layer NAMES are shared with 3D via the TOML
//! `[layers]` section (deferred wiring); the runtime types stay
//! per-dimension.

use acacia_ecs::{Component, Resource};
use serde::{Deserialize, Serialize};

/// Bitmask of layer memberships for an entity. Bit `i` set ⇒ entity is on
/// layer `i`. 32 layers total (`u32`). Default = bit 0 only (the "Default"
/// layer), matching the 3D crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Component)]
pub struct Layers2D {
    pub bits: u32,
}

impl Default for Layers2D {
    fn default() -> Self {
        Self { bits: 1 }
    }
}

impl Layers2D {
    pub const fn from_bits(bits: u32) -> Self {
        Self { bits }
    }

    pub const fn single(layer: u8) -> Self {
        Self {
            bits: 1u32 << (layer as u32),
        }
    }

    pub const fn contains(self, layer: u8) -> bool {
        (self.bits & (1u32 << (layer as u32))) != 0
    }
}

/// 32×32 symmetric matrix encoding which layer pairs can collide. Default =
/// all-vs-all. Spec section 6b lines 394-400 documents a TOML-driven
/// authoring surface (`[physics2d.collision_matrix]`); slice B1 uses the
/// runtime resource directly. Independent of 3D's `CollisionMatrix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollisionMatrix2D {
    pub masks: [u32; 32],
}

impl Default for CollisionMatrix2D {
    fn default() -> Self {
        Self {
            masks: [u32::MAX; 32],
        }
    }
}

impl CollisionMatrix2D {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn none() -> Self {
        Self { masks: [0; 32] }
    }

    /// Build a matrix from raw per-layer bitmask rows. Used to apply the
    /// authored `CollisionMatrices` bridge resource published by project
    /// settings.
    pub fn from_masks(masks: [u32; 32]) -> Self {
        Self { masks }
    }

    pub fn enable(&mut self, a: u8, b: u8) {
        self.masks[a as usize] |= 1u32 << b;
        self.masks[b as usize] |= 1u32 << a;
    }

    pub fn disable(&mut self, a: u8, b: u8) {
        self.masks[a as usize] &= !(1u32 << b);
        self.masks[b as usize] &= !(1u32 << a);
    }

    pub fn can_collide(&self, a: u8, b: u8) -> bool {
        (self.masks[a as usize] & (1u32 << b)) != 0
    }

    /// For an entity with bitmask `layers`, return the OR of every matrix
    /// row at indices set in `layers`. Used to compute rapier
    /// `InteractionGroups.filter` for that entity's collider.
    pub fn compute_filter_mask(&self, layers: u32) -> u32 {
        let mut filter = 0u32;
        for i in 0..32 {
            if layers & (1u32 << i) != 0 {
                filter |= self.masks[i];
            }
        }
        filter
    }
}

impl Resource for CollisionMatrix2D {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_default_is_layer_zero() {
        assert_eq!(Layers2D::default().bits, 1);
    }

    #[test]
    fn layers_single_constructor() {
        let l = Layers2D::single(3);
        assert!(l.contains(3));
        assert!(!l.contains(2));
        assert!(!l.contains(0));
    }

    #[test]
    fn matrix_default_allows_all() {
        let m = CollisionMatrix2D::default();
        assert!(m.can_collide(0, 0));
        assert!(m.can_collide(5, 31));
        assert!(m.can_collide(0, 31));
    }

    #[test]
    fn matrix_disable_blocks_pair() {
        let mut m = CollisionMatrix2D::default();
        m.disable(1, 2);
        assert!(!m.can_collide(1, 2));
        assert!(!m.can_collide(2, 1));
        assert!(m.can_collide(1, 1)); // not affected
        assert!(m.can_collide(2, 2));
    }

    #[test]
    fn matrix_enable_after_disable() {
        let mut m = CollisionMatrix2D::none();
        m.enable(1, 2);
        assert!(m.can_collide(1, 2));
        assert!(m.can_collide(2, 1));
        assert!(!m.can_collide(1, 3));
    }

    #[test]
    fn matrix_compute_filter_mask() {
        let mut m = CollisionMatrix2D::none();
        m.enable(1, 2); // masks[1] |= 4, masks[2] |= 2
                        // entity on layer 1: filter mask = masks[1] = 0b100 (layer 2)
        assert_eq!(m.compute_filter_mask(0b010), 0b100);
        // entity on layer 2: filter mask = masks[2] = 0b010 (layer 1)
        assert_eq!(m.compute_filter_mask(0b100), 0b010);
        // entity on layers 1+2: filter mask = masks[1] | masks[2]
        assert_eq!(m.compute_filter_mask(0b110), 0b110);
    }

    #[test]
    fn layers_serde_round_trip() {
        let l = Layers2D::from_bits(42);
        let s = serde_json::to_string(&l).unwrap();
        let back: Layers2D = serde_json::from_str(&s).unwrap();
        assert_eq!(back, l);
    }
}
