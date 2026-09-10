use super::{BoneTransform, Skeleton, SkeletonLod};
use glam::Mat4;

#[derive(Debug, Clone)]
pub(super) struct BoneOutput {
    ancestor: Option<u16>,
    rest_from_ancestor: Mat4,
    skin_from_ancestor: Mat4,
}

pub(super) fn compile_outputs(source: &Skeleton, indices: &[Option<u16>]) -> Vec<BoneOutput> {
    let mut outputs: Vec<BoneOutput> = Vec::with_capacity(indices.len());
    for (bone, &index) in indices.iter().enumerate() {
        let parent = source.parent_indices[bone];
        let (ancestor, rest_from_ancestor) = if index.is_some() {
            (index, Mat4::IDENTITY)
        } else if parent >= 0 {
            let parent = &outputs[parent as usize];
            (
                parent.ancestor,
                parent.rest_from_ancestor * source.rest_pose[bone].to_mat4(),
            )
        } else {
            (None, source.rest_pose[bone].to_mat4())
        };
        outputs.push(BoneOutput {
            ancestor,
            rest_from_ancestor,
            skin_from_ancestor: rest_from_ancestor * source.inverse_bind_matrices[bone],
        });
    }
    outputs
}

impl SkeletonLod {
    /// Evaluate only retained hierarchy matrices, then expand the palette using
    /// precompiled rest-local chains. GPU joint indices and mesh bind corrections
    /// still address the original skeleton, including completely omitted roots.
    pub fn skinning_matrices_into(
        &self,
        compact: &[BoneTransform],
        model_space: &mut Vec<Mat4>,
        output: &mut Vec<Mat4>,
    ) {
        assert_eq!(
            compact.len(),
            self.bones.len(),
            "pose does not match bone LOD layout"
        );
        crate::skinning::compute_model_space_into(&self.skeleton, compact, model_space);
        output.clear();
        output.extend(self.outputs.iter().map(|bone| {
            bone.ancestor
                .map_or(Mat4::IDENTITY, |index| model_space[index as usize])
                * bone.skin_from_ancestor
        }));
    }
}
