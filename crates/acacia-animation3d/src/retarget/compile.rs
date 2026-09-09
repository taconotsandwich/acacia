use std::collections::HashSet;

use glam::{Mat3, Mat4};

use super::validation::{SkeletonLookup, skeleton_signature, unit_rotation};
use super::*;

impl RetargetMapDescriptor {
    pub fn compile(
        &self,
        source: &Skeleton,
        target: &Skeleton,
    ) -> Result<RetargetMap, RetargetError> {
        if self.source_skeleton == AssetId::NIL || self.target_skeleton == AssetId::NIL {
            return Err(RetargetError::InvalidSetting {
                field: "skeletons",
                reason: "source and target asset references must be non-empty",
            });
        }
        if !unit_rotation(self.rest_alignment) {
            return Err(RetargetError::InvalidSetting {
                field: "rest_alignment",
                reason: "must be a finite unit quaternion",
            });
        }
        if !self.translation_scale.is_finite() || self.translation_scale <= 0.0 {
            return Err(RetargetError::InvalidSetting {
                field: "translation_scale",
                reason: "must be finite and positive",
            });
        }
        let source_lookup = SkeletonLookup::new(source, SkeletonSide::Source)?;
        let target_lookup = SkeletonLookup::new(target, SkeletonSide::Target)?;
        let alignment = self.rest_alignment.normalize();
        let alignment_matrix = Mat4::from_quat(alignment);
        let mut declared_targets = HashSet::new();
        let mut optional_targets = HashSet::new();
        let mut bones = Vec::with_capacity(self.mappings.len());
        for mapping in &self.mappings {
            let target_bone = resolve_optional(&target_lookup, &mapping.target, mapping.optional)?;
            let source_bone = resolve_optional(&source_lookup, &mapping.source, mapping.optional)?;
            let Some(target_bone) = target_bone else {
                continue;
            };
            if !declared_targets.insert(target_bone) {
                return Err(RetargetError::DuplicateTarget { bone: target_bone });
            }
            let Some(source_bone) = source_bone else {
                optional_targets.insert(target_bone);
                continue;
            };
            let source_parent = parent_model(source, &source_lookup, source_bone);
            let target_parent = parent_model(target, &target_lookup, target_bone);
            bones.push(RetargetBone {
                source: source_bone,
                target: target_bone,
                rotation_offset: (source_lookup.rotations[source_bone as usize].conjugate()
                    * alignment.conjugate()
                    * target_lookup.rotations[target_bone as usize])
                    .normalize(),
                translation_basis: Mat3::from_mat4(
                    target_parent.inverse() * alignment_matrix * source_parent,
                ) * self.translation_scale,
                translation: mapping.translation,
                relative_scale: mapping.relative_scale,
            });
        }
        bones.sort_by_key(|bone| bone.target);
        if self.unmapped_bones == UnmappedBonePolicy::Reject {
            let mapped: HashSet<_> = bones.iter().map(|bone| bone.target).collect();
            for bone in 0..target.bone_count {
                if !mapped.contains(&bone) && !optional_targets.contains(&bone) {
                    return Err(RetargetError::UnmappedTarget { bone });
                }
            }
        }
        let root_motion = self
            .root_motion
            .as_ref()
            .map(|root| {
                let source_bone = source_lookup.resolve(&root.source)?;
                let target_bone = target_lookup.resolve(&root.target)?;
                if !bones
                    .iter()
                    .any(|bone| bone.source == source_bone && bone.target == target_bone)
                {
                    return Err(RetargetError::InvalidSetting {
                        field: "root_motion",
                        reason: "source and target must be an explicitly mapped pair",
                    });
                }
                Ok(RootMotionTransfer {
                    source: source_bone,
                    target: target_bone,
                    basis: (target_lookup.rotations[target_bone as usize].conjugate()
                        * alignment
                        * source_lookup.rotations[source_bone as usize])
                        .normalize(),
                    scale: self.translation_scale,
                })
            })
            .transpose()?;
        let map = RetargetMap {
            format_version: FORMAT_VERSION,
            source_skeleton: self.source_skeleton,
            target_skeleton: self.target_skeleton,
            source_signature: skeleton_signature(source),
            target_signature: skeleton_signature(target),
            source_bone_count: source.bone_count,
            target_bone_count: target.bone_count,
            rest_alignment: alignment,
            bones,
            root_motion,
        };
        map.validate()?;
        Ok(map)
    }
}

fn resolve_optional(
    lookup: &SkeletonLookup,
    path: &BonePath,
    optional: bool,
) -> Result<Option<u16>, RetargetError> {
    match lookup.resolve(path) {
        Ok(bone) => Ok(Some(bone)),
        Err(RetargetError::MissingBone { .. }) if optional => Ok(None),
        Err(error) => Err(error),
    }
}

fn parent_model(skeleton: &Skeleton, lookup: &SkeletonLookup, bone: u16) -> Mat4 {
    let parent = skeleton.parent_indices[bone as usize];
    if parent < 0 {
        Mat4::IDENTITY
    } else {
        lookup.models[parent as usize]
    }
}
