use glam::{Mat4, Vec3};

use crate::pose::PoseBuffer;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::BoneTransform;

use super::validation::unit_rotation;
use super::*;

mod goals;

/// A validated pairing. Hold this for repeated samples against the same assets.
pub struct RetargetBinding<'a> {
    map: &'a RetargetMap,
    source: &'a Skeleton,
    target: &'a Skeleton,
}

#[derive(Default)]
pub struct RetargetScratch {
    source_rotations: Vec<Quat>,
    target_rotations: Vec<Quat>,
    target_pose: Vec<BoneTransform>,
    source_models: Vec<Mat4>,
    target_models: Vec<Mat4>,
    /// A goal chain's local transforms before its solve.
    chain: Vec<BoneTransform>,
}

impl RetargetMap {
    pub fn bind<'a>(
        &'a self,
        source: &'a Skeleton,
        target: &'a Skeleton,
    ) -> Result<RetargetBinding<'a>, RetargetError> {
        self.validate_skeletons(source, target)?;
        Ok(self.bind_validated(source, target))
    }

    /// Binds skeletons that already passed [`Self::validate_skeletons`] with
    /// this map. Samplers cache that result per asset identity instead of
    /// hashing both skeletons on every sample.
    pub(crate) fn bind_validated<'a>(
        &'a self,
        source: &'a Skeleton,
        target: &'a Skeleton,
    ) -> RetargetBinding<'a> {
        RetargetBinding {
            map: self,
            source,
            target,
        }
    }

    /// Change basis before blending or accumulating deltas, preserving composition.
    pub fn transfer_root_motion(
        &self,
        delta: RootMotionDelta,
    ) -> Result<RootMotionDelta, RetargetError> {
        let Some(root) = &self.root_motion else {
            return Ok(RootMotionDelta::default());
        };
        if !delta.translation.is_finite() || !unit_rotation(delta.rotation) {
            return Err(RetargetError::InvalidPose {
                side: SkeletonSide::Source,
                bone: None,
                reason: "invalid root-motion delta",
            });
        }
        let result = RootMotionDelta {
            translation: root.basis * delta.translation * root.scale,
            rotation: (root.basis * delta.rotation * root.basis.conjugate()).normalize(),
        };
        if !result.translation.is_finite() {
            return Err(RetargetError::InvalidPose {
                side: SkeletonSide::Target,
                bone: None,
                reason: "root-motion translation overflow",
            });
        }
        Ok(result)
    }
}

impl RetargetBinding<'_> {
    /// Retarget an absolute local-space pose. A failure leaves `output` unchanged.
    pub fn apply(
        &self,
        source_pose: &PoseBuffer,
        output: &mut PoseBuffer,
        scratch: &mut RetargetScratch,
    ) -> Result<(), RetargetError> {
        if source_pose.transforms.len() != self.source.bone_count as usize {
            return Err(RetargetError::InvalidPose {
                side: SkeletonSide::Source,
                bone: None,
                reason: "pose length does not match the source skeleton",
            });
        }
        scratch.source_rotations.clear();
        for (bone, pose) in source_pose.transforms.iter().enumerate() {
            validate_pose(pose, SkeletonSide::Source, bone)?;
            let parent = self.source.parent_indices[bone];
            let rotation = parent_rotation(&scratch.source_rotations, parent) * pose.rotation;
            scratch.source_rotations.push(rotation.normalize());
        }

        scratch.target_pose.clone_from(&self.target.rest_pose);
        scratch.target_rotations.clear();
        let mut mappings = self.map.bones.iter().peekable();
        for bone in 0..self.target.bone_count as usize {
            let parent = self.target.parent_indices[bone];
            let parent_rotation = parent_rotation(&scratch.target_rotations, parent);
            let output = &mut scratch.target_pose[bone];
            if let Some(mapping) = mappings
                .peek()
                .filter(|mapping| mapping.target as usize == bone)
            {
                let rotations = &scratch.source_rotations;
                let first = self.sample_source(
                    source_pose,
                    rotations,
                    mapping.source,
                    mapping.rotation_offset,
                    mapping.translation_basis,
                );
                let sample = match &mapping.blend {
                    None => first,
                    Some(blend) => first.blend(
                        self.sample_source(
                            source_pose,
                            rotations,
                            blend.source,
                            blend.rotation_offset,
                            blend.translation_basis,
                        ),
                        blend.weight,
                    ),
                };
                output.rotation = (parent_rotation.conjugate() * sample.rotation).normalize();
                if mapping.translation == RetargetTranslation::ScaledDelta {
                    output.translation += sample.translation;
                }
                if mapping.relative_scale {
                    output.scale *= sample.scale;
                }
                mappings.next();
            }
            validate_pose(output, SkeletonSide::Target, bone)?;
            scratch
                .target_rotations
                .push((parent_rotation * output.rotation).normalize());
        }
        self.solve_goals(source_pose, scratch)?;
        output.transforms.clone_from(&scratch.target_pose);
        Ok(())
    }

    fn sample_source(
        &self,
        source_pose: &PoseBuffer,
        source_rotations: &[Quat],
        bone: u16,
        rotation_offset: Quat,
        translation_basis: Mat3,
    ) -> SourceSample {
        let bone = bone as usize;
        let pose = source_pose.transforms[bone];
        let rest = self.source.rest_pose[bone];
        SourceSample {
            rotation: self.map.rest_alignment * source_rotations[bone] * rotation_offset,
            translation: translation_basis * (pose.translation - rest.translation),
            scale: pose.scale / rest.scale,
        }
    }
}

/// What one source joint asks of a target bone: the desired model rotation,
/// the translation delta in the target parent space and the scale ratio.
struct SourceSample {
    rotation: Quat,
    translation: Vec3,
    scale: Vec3,
}

impl SourceSample {
    /// Slerping the desired rotations equals slerping the source model-space
    /// deltas: both sides differ only by the same outer rotations.
    fn blend(self, other: Self, weight: f32) -> Self {
        Self {
            rotation: self.rotation.slerp(other.rotation, weight),
            translation: self.translation.lerp(other.translation, weight),
            scale: self.scale.lerp(other.scale, weight),
        }
    }
}

fn parent_rotation(rotations: &[Quat], parent: i16) -> Quat {
    if parent < 0 {
        Quat::IDENTITY
    } else {
        rotations[parent as usize]
    }
}

fn validate_pose(
    pose: &BoneTransform,
    side: SkeletonSide,
    bone: usize,
) -> Result<(), RetargetError> {
    if !pose.translation.is_finite() || !pose.scale.is_finite() || !unit_rotation(pose.rotation) {
        return Err(RetargetError::InvalidPose {
            side,
            bone: Some(bone as u16),
            reason: "pose needs finite translation/scale and a unit rotation",
        });
    }
    Ok(())
}
