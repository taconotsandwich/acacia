use super::{BoneTransform, Skeleton};

mod outputs;
use outputs::BoneOutput;

/// Derived pose layout. Authored/managed bone identities always address `source`;
/// only evaluation uses the parent-closed, compact `skeleton`.
#[derive(Debug, Clone)]
pub struct SkeletonLod {
    source: Skeleton,
    skeleton: Skeleton,
    bones: Vec<u16>,
    indices: Vec<Option<u16>>,
    outputs: Vec<BoneOutput>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum BoneLodError {
    #[error("invalid skeleton for bone LOD: {0}")]
    Skeleton(String),
    #[error("bone LOD requires bone {bone}, but the skeleton contains {count} bones")]
    Bone { bone: u16, count: u16 },
}

impl SkeletonLod {
    pub fn compile(
        source: &Skeleton,
        required: impl IntoIterator<Item = u16>,
    ) -> Result<Self, BoneLodError> {
        let count = source.bone_count as usize;
        if count > i16::MAX as usize + 1
            || [
                source.bone_names.len(),
                source.parent_indices.len(),
                source.rest_pose.len(),
                source.inverse_bind_matrices.len(),
            ]
            .iter()
            .any(|&length| length != count)
        {
            return Err(BoneLodError::Skeleton(
                "bone arrays/count disagree or exceed parent index capacity".into(),
            ));
        }
        for (bone, &parent) in source.parent_indices.iter().enumerate() {
            if parent < -1 || (parent >= 0 && parent as usize >= bone) {
                return Err(BoneLodError::Skeleton(format!(
                    "bone {bone} has invalid parent {parent}"
                )));
            }
        }
        let mut retained = vec![false; count];
        for bone in required {
            if bone as usize >= count {
                return Err(BoneLodError::Bone {
                    bone,
                    count: source.bone_count,
                });
            }
            let mut current = bone as i16;
            while current >= 0 && !retained[current as usize] {
                retained[current as usize] = true;
                current = source.parent_indices[current as usize];
            }
        }
        let bones: Vec<_> = retained
            .iter()
            .enumerate()
            .filter_map(|(bone, &keep)| keep.then_some(bone as u16))
            .collect();
        let mut indices = vec![None; count];
        for (compact, &bone) in bones.iter().enumerate() {
            indices[bone as usize] = Some(compact as u16);
        }
        let skeleton = Skeleton::new(
            bones
                .iter()
                .map(|&bone| source.bone_names[bone as usize].clone())
                .collect(),
            bones
                .iter()
                .map(|&bone| {
                    let parent = source.parent_indices[bone as usize];
                    if parent < 0 {
                        -1
                    } else {
                        indices[parent as usize].unwrap() as i16
                    }
                })
                .collect(),
            bones
                .iter()
                .map(|&bone| source.rest_pose[bone as usize])
                .collect(),
            bones
                .iter()
                .map(|&bone| source.inverse_bind_matrices[bone as usize])
                .collect(),
        );
        Ok(Self {
            outputs: outputs::compile_outputs(source, &indices),
            source: source.clone(),
            skeleton,
            bones,
            indices,
        })
    }

    pub fn source(&self) -> &Skeleton {
        &self.source
    }
    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }
    pub fn bones(&self) -> &[u16] {
        &self.bones
    }
    pub fn index(&self, bone: u16) -> Option<u16> {
        self.indices.get(bone as usize).copied().flatten()
    }

    /// Omitted bones retain their local rest transform and therefore follow the
    /// nearest evaluated ancestor. Full-index consumers never receive stale data.
    pub fn expand(&self, compact: &[BoneTransform], output: &mut Vec<BoneTransform>) {
        assert_eq!(
            compact.len(),
            self.bones.len(),
            "pose does not match bone LOD layout"
        );
        output.clone_from(&self.source.rest_pose);
        for (&bone, &transform) in self.bones.iter().zip(compact) {
            output[bone as usize] = transform;
        }
    }
}
