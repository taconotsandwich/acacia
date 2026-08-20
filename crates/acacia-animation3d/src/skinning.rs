// Batch 3: Skinning data computation

use acacia_core::{Asset, AssetId, Resource};
use acacia_derive::Component;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::{Mat4, Quat};
use serde::{Deserialize, Serialize};

use crate::skeleton::{BoneTransform, Skeleton};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SkinInfluence {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

impl Default for SkinInfluence {
    fn default() -> Self {
        Self {
            joints: [0; 4],
            weights: [0.0; 4],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skin {
    pub skeleton_id: AssetId,
    pub influences: Vec<SkinInfluence>,
}

impl Resource for Skin {}
impl Asset for Skin {
    const TYPE_NAME: &'static str = "acacia.animation3d.skin";
}

pub struct SkinLoader;

impl AssetLoader for SkinLoader {
    type Asset = Skin;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Skin, AssetError> {
        crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[derive(Debug, Clone, Component, Serialize, Deserialize, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkinningData",
    category = Animation,
    classification = hidden_serializable,
    dimension = Requires3D
)]
pub struct SkinningData {
    #[node_component(
        rename = "BoneCount",
        group = crate::node_descriptors::SkinningBoneCountKey
    )]
    pub matrices: Vec<Mat4>,
}

/// Compute skinning matrices from local-space bone transforms.
///
/// Walk hierarchy parent-before-child (bones are ordered this way by invariant),
/// compute model-space transforms, then multiply by inverse bind matrices.
///
/// Returns one Mat4 per bone: `model_space[i] * skeleton.inverse_bind_matrices[i]`
pub fn compute_skinning_matrices(
    skeleton: &Skeleton,
    local_transforms: &[BoneTransform],
) -> Vec<Mat4> {
    let bone_count = skeleton.bone_count as usize;
    let mut model_space = vec![Mat4::IDENTITY; bone_count];

    // Indexing required: each bone reads model_space[parent] where parent < i.
    #[allow(clippy::needless_range_loop)]
    for i in 0..bone_count {
        let local_mat = local_transforms[i].to_mat4();
        let parent = skeleton.parent_indices[i];
        if parent < 0 {
            model_space[i] = local_mat;
        } else {
            model_space[i] = model_space[parent as usize] * local_mat;
        }
    }

    model_space
        .iter()
        .zip(skeleton.inverse_bind_matrices.iter())
        .map(|(ms, ibm)| *ms * *ibm)
        .collect()
}

/// Compute model-space transform for a single bone (for socket attachments).
/// Walks up the parent chain from the given bone to root.
pub fn compute_model_space_bone(
    skeleton: &Skeleton,
    local_transforms: &[BoneTransform],
    bone_index: u16,
) -> Mat4 {
    // Collect the chain from bone to root.
    let mut chain = Vec::new();
    let mut current = bone_index as i16;
    while current >= 0 {
        chain.push(current as usize);
        current = skeleton.parent_indices[current as usize];
    }

    // Multiply root-to-bone (reverse order).
    let mut result = Mat4::IDENTITY;
    for &idx in chain.iter().rev() {
        result *= local_transforms[idx].to_mat4();
    }
    result
}

/// Dual quaternion skinning path.
/// Returns (real, dual) quaternion pairs for each bone.
///
/// A dual quaternion (real, dual) from a rotation Q and translation T:
/// - real = Q
/// - dual = 0.5 * Quat(tx, ty, tz, 0) * Q
pub fn compute_skinning_dual_quats(
    skeleton: &Skeleton,
    local_transforms: &[BoneTransform],
) -> Vec<(Quat, Quat)> {
    let skinning_matrices = compute_skinning_matrices(skeleton, local_transforms);

    skinning_matrices
        .iter()
        .map(|m| {
            let (_, rotation, translation) = m.to_scale_rotation_translation();
            let real = rotation;
            let t = Quat::from_xyzw(translation.x, translation.y, translation.z, 0.0);
            let dual = (t * real) * 0.5;
            (real, dual)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn approx_eq_mat4(a: &Mat4, b: &Mat4) -> bool {
        let a_cols = a.to_cols_array();
        let b_cols = b.to_cols_array();
        a_cols
            .iter()
            .zip(b_cols.iter())
            .all(|(x, y)| (x - y).abs() < 1e-5)
    }

    fn make_identity_skeleton(bone_count: usize, parent_indices: Vec<i16>) -> Skeleton {
        Skeleton::new(
            (0..bone_count).map(|i| format!("Bone{i}")).collect(),
            parent_indices,
            vec![BoneTransform::IDENTITY; bone_count],
            vec![Mat4::IDENTITY; bone_count],
        )
    }

    #[test]
    fn test_skinning_identity() {
        // Rest pose with identity inverse_bind should produce identity matrices.
        let skel = make_identity_skeleton(3, vec![-1, 0, 1]);
        let locals = vec![BoneTransform::IDENTITY; 3];
        let result = compute_skinning_matrices(&skel, &locals);

        assert_eq!(result.len(), 3);
        for (i, m) in result.iter().enumerate() {
            assert!(
                approx_eq_mat4(m, &Mat4::IDENTITY),
                "bone {i} should be identity, got {m:?}"
            );
        }
    }

    #[test]
    fn test_skinning_with_parent() {
        // 2-bone chain: root translated by (1,0,0), child translated by (0,2,0).
        // Model-space of child = root * child = translate(1,2,0).
        // With identity inverse_bind, skinning matrix = model-space.
        let skel = make_identity_skeleton(2, vec![-1, 0]);

        let locals = vec![
            BoneTransform {
                translation: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            BoneTransform {
                translation: Vec3::new(0.0, 2.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        ];

        let result = compute_skinning_matrices(&skel, &locals);
        assert_eq!(result.len(), 2);

        // Root: translate(1,0,0)
        let expected_root = Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0));
        assert!(
            approx_eq_mat4(&result[0], &expected_root),
            "root mismatch: {:?}",
            result[0]
        );

        // Child: translate(1,0,0) * translate(0,2,0) = translate(1,2,0)
        let expected_child = Mat4::from_translation(Vec3::new(1.0, 2.0, 0.0));
        assert!(
            approx_eq_mat4(&result[1], &expected_child),
            "child mismatch: {:?}",
            result[1]
        );
    }

    #[test]
    fn test_model_space_single_bone() {
        // compute_model_space_bone should match the model-space portion of the
        // full skinning computation (before inverse bind multiply).
        let skel = make_identity_skeleton(3, vec![-1, 0, 1]);

        let locals = vec![
            BoneTransform {
                translation: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            BoneTransform {
                translation: Vec3::new(0.0, 2.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            BoneTransform {
                translation: Vec3::new(0.0, 0.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        ];

        let model_bone2 = compute_model_space_bone(&skel, &locals, 2);
        // Expected: translate(1,0,0) * translate(0,2,0) * translate(0,0,3) = translate(1,2,3)
        let expected = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
        assert!(
            approx_eq_mat4(&model_bone2, &expected),
            "model space bone 2 mismatch: {model_bone2:?}"
        );

        // Also verify it matches the full computation (identity inverse_bind).
        let full = compute_skinning_matrices(&skel, &locals);
        assert!(
            approx_eq_mat4(&model_bone2, &full[2]),
            "single bone should match full computation"
        );
    }

    #[test]
    fn test_dual_quat_identity() {
        // Rest pose with identity inverse_bind should produce (IDENTITY, zero dual) pairs.
        let skel = make_identity_skeleton(2, vec![-1, 0]);
        let locals = vec![BoneTransform::IDENTITY; 2];
        let result = compute_skinning_dual_quats(&skel, &locals);

        assert_eq!(result.len(), 2);
        for (i, (real, dual)) in result.iter().enumerate() {
            let real_diff = (*real - Quat::IDENTITY).length_squared();
            assert!(
                real_diff < 1e-5 || (*real + Quat::IDENTITY).length_squared() < 1e-5,
                "bone {i} real should be identity, got {real:?}"
            );
            // Dual should be (0,0,0,0) for zero translation.
            let dual_len = dual.length_squared();
            assert!(
                dual_len < 1e-5,
                "bone {i} dual should be near zero, got {dual:?}"
            );
        }
    }
}
