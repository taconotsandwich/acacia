use serde::{Deserialize, Serialize};

use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::skeleton::{BoneTransform, Skeleton3D};

// ---------------------------------------------------------------------------
// PoseBuffer
// ---------------------------------------------------------------------------

/// One complete skeletal pose in local bone space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoseBuffer {
    pub transforms: Vec<BoneTransform>,
}

impl PoseBuffer {
    /// Creates a pose buffer with `bone_count` identity transforms.
    pub fn new(bone_count: u16) -> Self {
        Self {
            transforms: vec![BoneTransform::IDENTITY; bone_count as usize],
        }
    }

    /// Creates a pose buffer by cloning the skeleton's rest pose.
    pub fn from_rest_pose(skeleton: &Skeleton3D) -> Self {
        Self {
            transforms: skeleton.rest_pose.clone(),
        }
    }

    /// Returns the number of bones in this pose buffer.
    pub fn bone_count(&self) -> u16 {
        self.transforms.len() as u16
    }
}

// ---------------------------------------------------------------------------
// BoneMask
// ---------------------------------------------------------------------------

/// Per-bone weight mask controlling blend influence.
/// 0.0 = no influence, 1.0 = full influence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneMask {
    pub(crate) weights: Vec<f32>,
}

impl acacia_core::Resource for BoneMask {}
impl acacia_core::Asset for BoneMask {
    const TYPE_NAME: &'static str = "acacia.animation3d.bonemask";
}

pub struct BoneMaskLoader;

impl AssetLoader for BoneMaskLoader {
    type Asset = BoneMask;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<BoneMask, AssetError> {
        crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl BoneMask {
    /// Creates a bone mask with all weights set to 1.0 (full influence).
    pub fn new(bone_count: u16) -> Self {
        Self {
            weights: vec![1.0; bone_count as usize],
        }
    }

    /// Per-bone weights in bone index order.
    pub fn weights(&self) -> &[f32] {
        &self.weights
    }

    /// Creates a bone mask with all weights set to 0.0 (no influence).
    pub(crate) fn new_empty(bone_count: u16) -> Self {
        Self {
            weights: vec![0.0; bone_count as usize],
        }
    }
}

// ---------------------------------------------------------------------------
// PoseArena
// ---------------------------------------------------------------------------

/// Per-frame pose buffer allocator. Holds a fixed number of pose slots,
/// each sized to `bone_count` BoneTransforms. Reset at the start of each
/// entity's evaluation.
pub struct PoseArena {
    slots: Vec<PoseBuffer>,
    bone_count: u16,
}

impl PoseArena {
    /// Allocates `max_slots` pose buffers, each with `bone_count` identity transforms.
    pub fn new(max_slots: u8, bone_count: u16) -> Self {
        let slots = (0..max_slots).map(|_| PoseBuffer::new(bone_count)).collect();
        Self { slots, bone_count }
    }

    /// Resets all slots to identity transforms with the given `bone_count`.
    /// Updates the arena's `bone_count` field.
    pub fn reset(&mut self, bone_count: u16) {
        self.bone_count = bone_count;
        for slot in &mut self.slots {
            slot.transforms.clear();
            slot.transforms.resize(bone_count as usize, BoneTransform::IDENTITY);
        }
    }

    /// Ensures the arena has at least `max_slots` slots and resets all to
    /// identity with the given `bone_count`. Grows the slot vector if needed
    /// but never shrinks, avoiding reallocation across frames.
    pub fn ensure_capacity_and_reset(&mut self, max_slots: u8, bone_count: u16) {
        let needed = max_slots as usize;
        while self.slots.len() < needed {
            self.slots.push(PoseBuffer::new(bone_count));
        }
        self.reset(bone_count);
    }

    /// Returns a shared reference to the pose buffer at `index`.
    ///
    /// # Panics
    /// Panics if `index` is out of bounds.
    pub fn slot(&self, index: u8) -> &PoseBuffer {
        let i = index as usize;
        assert!(
            i < self.slots.len(),
            "PoseArena slot index {i} out of bounds (max {})",
            self.slots.len()
        );
        &self.slots[i]
    }

    /// Returns a mutable reference to the pose buffer at `index`.
    ///
    /// # Panics
    /// Panics if `index` is out of bounds.
    pub fn slot_mut(&mut self, index: u8) -> &mut PoseBuffer {
        let i = index as usize;
        assert!(
            i < self.slots.len(),
            "PoseArena slot_mut index {i} out of bounds (max {})",
            self.slots.len()
        );
        &mut self.slots[i]
    }

    /// Returns mutable references to two distinct pose buffer slots.
    ///
    /// # Panics
    /// Panics if `a == b` or either index is out of bounds.
    pub fn slot_pair_mut(&mut self, a: u8, b: u8) -> (&mut PoseBuffer, &mut PoseBuffer) {
        assert_ne!(a, b, "slot_pair_mut requires distinct indices");
        let (ai, bi) = (a as usize, b as usize);
        assert!(
            ai < self.slots.len() && bi < self.slots.len(),
            "PoseArena slot_pair_mut index out of bounds"
        );
        if ai < bi {
            let (left, right) = self.slots.split_at_mut(bi);
            (&mut left[ai], &mut right[0])
        } else {
            let (left, right) = self.slots.split_at_mut(ai);
            (&mut right[0], &mut left[bi])
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/pose/mod.rs"]
mod tests;
