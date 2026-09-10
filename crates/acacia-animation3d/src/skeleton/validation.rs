use super::Skeleton;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkeletonError {
    #[error("bone arrays/count disagree or exceed parent index capacity")]
    BoneArrays,
    #[error("bone {bone} has invalid parent {parent}")]
    Parent { bone: usize, parent: i16 },
}

impl Skeleton {
    /// Validate the shared hierarchy contract before sampling, LOD or physics
    /// traverses parent indices. Roots use exactly -1; parents precede children.
    pub fn validate(&self) -> Result<(), SkeletonError> {
        let count = self.bone_count as usize;
        if count > i16::MAX as usize + 1
            || [
                self.bone_names.len(),
                self.parent_indices.len(),
                self.rest_pose.len(),
                self.inverse_bind_matrices.len(),
            ]
            .iter()
            .any(|&length| length != count)
        {
            return Err(SkeletonError::BoneArrays);
        }
        for (bone, &parent) in self.parent_indices.iter().enumerate() {
            if parent < -1 || (parent >= 0 && parent as usize >= bone) {
                return Err(SkeletonError::Parent { bone, parent });
            }
        }
        Ok(())
    }
}
