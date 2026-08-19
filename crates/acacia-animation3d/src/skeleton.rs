use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use acacia_loader::{AssetError, AssetLoader, LoadContext};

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

// SAFETY: BoneTransform is #[repr(C)] and composed entirely of f32 fields.
// All bit patterns are valid at the memory level, which is what bytemuck requires.
//
// WARNING: A zeroed BoneTransform has Quat(0,0,0,0) which is NOT a valid unit
// quaternion. Do NOT use `bytemuck::zeroed::<BoneTransform>()` to create poses —
// use `BoneTransform::IDENTITY` instead. The Pod impl exists for GPU buffer
// casting (`cast_slice`) and compression, not for initialization.
unsafe impl bytemuck::Zeroable for BoneTransform {}
unsafe impl bytemuck::Pod for BoneTransform {}

// ---------------------------------------------------------------------------
// BoneLodLevel
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneLodLevel {
    /// Bone indices required at this LOD level.
    pub required_bones: Vec<u16>,
    /// Compacted bone indices (maps LOD-local index to full skeleton index).
    pub compact_index: Vec<u16>,
    /// Parent indices in the compacted space (-1 for root).
    pub compact_parents: Vec<i16>,
}

// ---------------------------------------------------------------------------
// Skeleton
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skeleton {
    pub bone_names: Vec<String>,
    /// Parent index per bone. -1 indicates a root bone.
    pub parent_indices: Vec<i16>,
    pub rest_pose: Vec<BoneTransform>,
    pub inverse_bind_matrices: Vec<Mat4>,
    pub bone_count: u16,
    pub bone_lods: Vec<BoneLodLevel>,
}

impl acacia_core::Resource for Skeleton {}
impl acacia_core::Asset for Skeleton {
    const TYPE_NAME: &'static str = "acacia.animation3d.skeleton";
}

pub struct SkeletonLoader;

impl AssetLoader for SkeletonLoader {
    type Asset = Skeleton;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Skeleton, AssetError> {
        crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl Skeleton {
    /// Create a new skeleton from the fundamental arrays.
    ///
    /// `bone_count` is derived from the length of `bone_names`.
    /// `bone_lods` is initialised empty.
    pub fn new(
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
    pub fn bone_index(&self, name: &str) -> Option<u16> {
        self.bone_names
            .iter()
            .position(|n| n == name)
            .map(|i| i as u16)
    }

    /// Returns `true` if every non-root bone has a parent index strictly less
    /// than its own index, ensuring a valid topological ordering.
    pub fn validate_parent_ordering(&self) -> bool {
        for (i, &parent) in self.parent_indices.iter().enumerate() {
            if parent >= 0 && parent as usize >= i {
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
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_4;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn bone_transform_approx_eq(a: &BoneTransform, b: &BoneTransform) -> bool {
        approx_eq(a.translation.x, b.translation.x)
            && approx_eq(a.translation.y, b.translation.y)
            && approx_eq(a.translation.z, b.translation.z)
            && approx_eq(a.scale.x, b.scale.x)
            && approx_eq(a.scale.y, b.scale.y)
            && approx_eq(a.scale.z, b.scale.z)
            // Quaternion sign ambiguity: q and -q represent the same rotation.
            && (approx_eq(a.rotation.x, b.rotation.x)
                && approx_eq(a.rotation.y, b.rotation.y)
                && approx_eq(a.rotation.z, b.rotation.z)
                && approx_eq(a.rotation.w, b.rotation.w)
                || approx_eq(a.rotation.x, -b.rotation.x)
                    && approx_eq(a.rotation.y, -b.rotation.y)
                    && approx_eq(a.rotation.z, -b.rotation.z)
                    && approx_eq(a.rotation.w, -b.rotation.w))
    }

    #[test]
    fn test_bone_transform_identity() {
        let bt = BoneTransform::IDENTITY;
        let mat = bt.to_mat4();
        let roundtrip = BoneTransform::from_mat4(&mat);
        assert!(bone_transform_approx_eq(&bt, &roundtrip));
    }

    #[test]
    fn test_bone_transform_trs_roundtrip() {
        let bt = BoneTransform {
            translation: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(FRAC_PI_4),
            scale: Vec3::new(2.0, 0.5, 1.5),
        };
        let mat = bt.to_mat4();
        let roundtrip = BoneTransform::from_mat4(&mat);
        assert!(
            bone_transform_approx_eq(&bt, &roundtrip),
            "expected {bt:?}, got {roundtrip:?}"
        );
    }

    fn make_test_skeleton() -> Skeleton {
        Skeleton::new(
            vec![
                "Root".into(),
                "Spine".into(),
                "Head".into(),
                "LeftArm".into(),
            ],
            vec![-1, 0, 1, 1],
            vec![BoneTransform::IDENTITY; 4],
            vec![Mat4::IDENTITY; 4],
        )
    }

    #[test]
    fn test_skeleton_bone_index_lookup() {
        let skel = make_test_skeleton();
        assert_eq!(skel.bone_index("Root"), Some(0));
        assert_eq!(skel.bone_index("Spine"), Some(1));
        assert_eq!(skel.bone_index("Head"), Some(2));
        assert_eq!(skel.bone_index("LeftArm"), Some(3));
        assert_eq!(skel.bone_index("Missing"), None);
    }

    #[test]
    fn test_skeleton_validate_parent_ordering() {
        let valid = make_test_skeleton();
        assert!(valid.validate_parent_ordering());

        // Create an invalid skeleton where bone 1's parent is bone 2 (forward reference).
        let invalid = Skeleton::new(
            vec!["A".into(), "B".into(), "C".into()],
            vec![-1, 2, 0],
            vec![BoneTransform::IDENTITY; 3],
            vec![Mat4::IDENTITY; 3],
        );
        assert!(!invalid.validate_parent_ordering());
    }

    #[test]
    fn test_bone_count_matches_arrays() {
        let skel = make_test_skeleton();
        assert_eq!(skel.bone_count as usize, skel.bone_names.len());
        assert_eq!(skel.bone_count as usize, skel.parent_indices.len());
        assert_eq!(skel.bone_count as usize, skel.rest_pose.len());
        assert_eq!(skel.bone_count as usize, skel.inverse_bind_matrices.len());
    }
}
