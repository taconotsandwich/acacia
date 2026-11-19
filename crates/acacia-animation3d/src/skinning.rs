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

/// Per-vertex bone influences for one skinned mesh, plus that mesh's bind pose
/// relative to the skeleton's.
///
/// A source file may bind each mesh at a different pose while the skeleton holds
/// a single inverse-bind palette. `bind_correction` holds one matrix per bone,
/// `skeleton_inverse_bind[j].inverse() * mesh_inverse_bind[j]`, right-multiplied
/// onto the shared skinning matrix to recover this mesh's own bind pose. Empty
/// when the mesh binds exactly like the skeleton, which is every single-skin
/// model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skin {
    pub skeleton_id: AssetId,
    pub influences: Vec<SkinInfluence>,
    pub bind_correction: Vec<Mat4>,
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
    icon = acacia_node::EditorIcons::IDENTIFICATION,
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
    let mut model_space = Vec::new();
    let mut output = Vec::new();
    compute_skinning_matrices_into(skeleton, local_transforms, &mut model_space, &mut output);
    output
}

/// Compute skinning matrices into retained vectors.
///
/// `model_space` is temporary hierarchy scratch and `output` receives the
/// final skinning palette. Both vectors retain their allocations across calls.
pub fn compute_skinning_matrices_into(
    skeleton: &Skeleton,
    local_transforms: &[BoneTransform],
    model_space: &mut Vec<Mat4>,
    output: &mut Vec<Mat4>,
) {
    compute_model_space_into(skeleton, local_transforms, model_space);

    output.clear();
    output.extend(
        model_space
            .iter()
            .zip(skeleton.inverse_bind_matrices.iter())
            .map(|(model, inverse_bind)| *model * *inverse_bind),
    );
}

pub(crate) fn compute_model_space_into(
    skeleton: &Skeleton,
    local_transforms: &[BoneTransform],
    model_space: &mut Vec<Mat4>,
) {
    let bone_count = skeleton.bone_count as usize;
    model_space.clear();
    model_space.resize(bone_count, Mat4::IDENTITY);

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
    let mut current = bone_index as usize;
    loop {
        chain.push(current);
        let parent = skeleton.parent_indices[current];
        if parent < 0 {
            break;
        }
        current = parent as usize;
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
#[path = "tests/skinning/mod.rs"]
mod tests;
