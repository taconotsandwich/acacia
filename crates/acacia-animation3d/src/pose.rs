use serde::{Deserialize, Serialize};

use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::skeleton::{BoneTransform, Skeleton};

// ---------------------------------------------------------------------------
// PoseBuffer
// ---------------------------------------------------------------------------

/// One complete skeletal pose in local bone space.
#[derive(Debug, Clone)]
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
    pub fn from_rest_pose(skeleton: &Skeleton) -> Self {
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
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneMask {
    pub weights: Vec<f32>,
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

    /// Creates a bone mask with all weights set to 0.0 (no influence).
    pub fn new_empty(bone_count: u16) -> Self {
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
        let slots = (0..max_slots)
            .map(|_| PoseBuffer::new(bone_count))
            .collect();
        Self { slots, bone_count }
    }

    /// Resets all slots to identity transforms with the given `bone_count`.
    /// Updates the arena's `bone_count` field.
    pub fn reset(&mut self, bone_count: u16) {
        self.bone_count = bone_count;
        for slot in &mut self.slots {
            slot.transforms.clear();
            slot.transforms
                .resize(bone_count as usize, BoneTransform::IDENTITY);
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
mod tests {
    use super::*;
    use glam::{Mat4, Quat, Vec3};

    fn make_test_skeleton() -> Skeleton {
        let rest_pose = vec![
            BoneTransform {
                translation: Vec3::new(0.0, 1.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            BoneTransform {
                translation: Vec3::new(0.0, 0.5, 0.0),
                rotation: Quat::from_rotation_z(0.1),
                scale: Vec3::ONE,
            },
            BoneTransform {
                translation: Vec3::new(0.0, 0.3, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(0.9),
            },
        ];
        Skeleton::new(
            vec!["Root".into(), "Spine".into(), "Head".into()],
            vec![-1, 0, 1],
            rest_pose,
            vec![Mat4::IDENTITY; 3],
        )
    }

    #[test]
    fn test_pose_buffer_new() {
        let buf = PoseBuffer::new(5);
        assert_eq!(buf.transforms.len(), 5);
        assert_eq!(buf.bone_count(), 5);
        for t in &buf.transforms {
            assert_eq!(t.translation, Vec3::ZERO);
            assert_eq!(t.rotation, Quat::IDENTITY);
            assert_eq!(t.scale, Vec3::ONE);
        }
    }

    #[test]
    fn test_pose_buffer_from_rest_pose() {
        let skel = make_test_skeleton();
        let buf = PoseBuffer::from_rest_pose(&skel);
        assert_eq!(buf.bone_count(), 3);
        assert_eq!(buf.transforms, skel.rest_pose);
    }

    #[test]
    fn test_bone_mask_defaults() {
        let full = BoneMask::new(4);
        assert_eq!(full.weights.len(), 4);
        assert!(full.weights.iter().all(|&w| w == 1.0));

        let empty = BoneMask::new_empty(4);
        assert_eq!(empty.weights.len(), 4);
        assert!(empty.weights.iter().all(|&w| w == 0.0));
    }

    #[test]
    fn test_pose_arena_slot_access() {
        let mut arena = PoseArena::new(3, 4);
        assert_eq!(arena.slot(0).bone_count(), 4);
        assert_eq!(arena.slot(1).bone_count(), 4);
        assert_eq!(arena.slot(2).bone_count(), 4);

        // Write to slot 1 and verify it doesn't affect slot 0.
        arena.slot_mut(1).transforms[0].translation = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(arena.slot(0).transforms[0].translation, Vec3::ZERO);
        assert_eq!(
            arena.slot(1).transforms[0].translation,
            Vec3::new(1.0, 2.0, 3.0)
        );
    }

    #[test]
    fn test_pose_arena_reset() {
        let mut arena = PoseArena::new(2, 4);

        // Modify a slot to verify reset clears it.
        arena.slot_mut(0).transforms[0].translation = Vec3::new(99.0, 0.0, 0.0);

        // Reset with a different bone count.
        arena.reset(6);
        assert_eq!(arena.bone_count, 6);
        assert_eq!(arena.slot(0).bone_count(), 6);
        assert_eq!(arena.slot(1).bone_count(), 6);

        // All transforms should be identity after reset.
        for slot_idx in 0..2u8 {
            for t in &arena.slot(slot_idx).transforms {
                assert_eq!(t.translation, Vec3::ZERO);
                assert_eq!(t.rotation, Quat::IDENTITY);
                assert_eq!(t.scale, Vec3::ONE);
            }
        }
    }
}
