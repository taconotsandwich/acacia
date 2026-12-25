use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use acacia_loader::{AssetError, AssetLoader, LoadContext};

mod lod;
pub use lod::{BoneLodError, SkeletonLod};
mod validation;
pub use validation::SkeletonError;

// ---------------------------------------------------------------------------
// BoneTransform
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoneTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl BoneTransform {
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// Compose translation, rotation, and scale into an affine matrix.
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    /// Decompose a matrix into translation, rotation, and scale.
    pub fn from_mat4(m: &Mat4) -> Self {
        let (scale, rotation, translation) = m.to_scale_rotation_translation();
        Self {
            translation,
            rotation,
            scale,
        }
    }
}

// ---------------------------------------------------------------------------
// BoneIndex
// ---------------------------------------------------------------------------

/// A bone of a skeleton, by its position in the skeleton's bone list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoneIndex {
    pub value: u16,
}

// ---------------------------------------------------------------------------
// BoneLodLevel
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneLodLevel {
    /// Bone indices required at this LOD level. Ancestors are retained automatically.
    pub required_bones: Vec<u16>,
}

// ---------------------------------------------------------------------------
// Skeleton
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skeleton3D {
    pub(crate) bone_names: Vec<String>,
    /// Parent index per bone. -1 indicates a root bone.
    pub(crate) parent_indices: Vec<i16>,
    pub(crate) rest_pose: Vec<BoneTransform>,
    pub(crate) inverse_bind_matrices: Vec<Mat4>,
    pub(crate) bone_count: u16,
    /// Reduced levels, selected by Animator3D levels 1..=len. Level 0 is full detail.
    pub(crate) bone_lods: Vec<BoneLodLevel>,
}

impl acacia_core::Resource for Skeleton3D {}
impl acacia_core::Asset for Skeleton3D {
    const TYPE_NAME: &'static str = "acacia.animation3d.skeleton";
}

pub struct Skeleton3DLoader;

impl AssetLoader for Skeleton3DLoader {
    type Asset = Skeleton3D;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Skeleton3D, AssetError> {
        let skeleton: Skeleton3D =
            crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        skeleton
            .validate()
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        Ok(skeleton)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl Skeleton3D {
    /// Create a new skeleton from the fundamental arrays.
    ///
    /// `bone_count` is derived from the length of `bone_names`.
    /// `bone_lods` is initialised empty.
    pub(crate) fn new(
        bone_names: Vec<String>,
        parent_indices: Vec<i16>,
        rest_pose: Vec<BoneTransform>,
        inverse_bind_matrices: Vec<Mat4>,
    ) -> Self {
        let bone_count = bone_names.len() as u16;
        Self {
            bone_names,
            parent_indices,
            rest_pose,
            inverse_bind_matrices,
            bone_count,
            bone_lods: Vec::new(),
        }
    }

    /// Look up a bone index by name (linear search).
    pub(crate) fn bone_index(&self, name: &str) -> Option<u16> {
        self.bone_names.iter().position(|n| n == name).map(|i| i as u16)
    }

    /// Returns `true` if every non-root bone has a parent index strictly less
    /// than its own index, ensuring a valid topological ordering.
    pub(crate) fn validate_parent_ordering(&self) -> bool {
        for (i, &parent) in self.parent_indices.iter().enumerate() {
            if parent < -1 || (parent >= 0 && parent as usize >= i) {
                return false;
            }
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/skeleton/mod.rs"]
mod tests;
