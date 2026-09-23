use std::collections::HashSet;

use glam::{Mat3, Mat4};

use super::chains::{ResolvedChain, rest_length};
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
        let rest = RestCorrections {
            source: SkeletonLookup::new(source, SkeletonSide::Source)?,
            target: SkeletonLookup::new(target, SkeletonSide::Target)?,
            alignment: self.rest_alignment.normalize(),
            translation_scale: self.translation_scale,
        };
        let mut declared_targets = HashSet::new();
        let mut optional_targets = HashSet::new();
        let mut bones = Vec::with_capacity(self.mappings.len());
        for mapping in &self.mappings {
            let target_bone = rest
                .target
                .resolve_optional(&mapping.target, mapping.optional)?;
            let source_bone = rest
                .source
                .resolve_optional(&mapping.source, mapping.optional)?;
            let Some(target_bone) = target_bone else {
                continue;
            };
            declare(&mut declared_targets, target_bone)?;
            let Some(source_bone) = source_bone else {
                optional_targets.insert(target_bone);
                continue;
            };
            bones.push(rest.bone(
                source_bone,
                target_bone,
                mapping.translation,
                mapping.relative_scale,
            ));
        }
        let mut goals = Vec::new();
        for chain in &self.chains {
            // Checked before resolving, so a skipped chain does not hide it.
            if chain
                .goal
                .is_some_and(|goal| !(0.0..=1.0).contains(&goal.weight))
            {
                return Err(RetargetError::InvalidSetting {
                    field: "goal.weight",
                    reason: "must be finite and within [0, 1]",
                });
            }
            match chain.resolve(&rest.source, &rest.target)? {
                ResolvedChain::Skipped => {}
                ResolvedChain::Unmapped(targets) => {
                    for target_bone in targets {
                        declare(&mut declared_targets, target_bone)?;
                        optional_targets.insert(target_bone);
                    }
                }
                ResolvedChain::Mapped { samples, sources } => {
                    if let Some(goal) = chain.goal {
                        let targets = samples.iter().map(|sample| sample.target).collect();
                        goals.push(rest.goal(chain, goal, targets, &sources)?);
                    }
                    for sample in samples {
                        declare(&mut declared_targets, sample.target)?;
                        let mut bone = rest.bone(
                            sample.source,
                            sample.target,
                            chain.translation,
                            chain.relative_scale,
                        );
                        bone.blend = sample.blend.map(|(source, weight)| RetargetBlend {
                            source,
                            weight,
                            rotation_offset: rest.rotation_offset(source, sample.target),
                            translation_basis: rest.translation_basis(source, sample.target),
                        });
                        bones.push(bone);
                    }
                }
            }
        }
        bones.sort_by_key(|bone| bone.target);
        goals.sort_by_key(|goal| goal.chain[0]);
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
                let source_bone = rest.source.resolve(&root.source)?;
                let target_bone = rest.target.resolve(&root.target)?;
                // A blended chain bone has no single source to carry motion.
                if !bones.iter().any(|bone| {
                    bone.source == source_bone && bone.target == target_bone && bone.blend.is_none()
                }) {
                    return Err(RetargetError::InvalidSetting {
                        field: "root_motion",
                        reason: "source and target must be an explicitly mapped pair",
                    });
                }
                Ok(RootMotionTransfer {
                    source: source_bone,
                    target: target_bone,
                    basis: (rest.target.rotations[target_bone as usize].conjugate()
                        * rest.alignment
                        * rest.source.rotations[source_bone as usize])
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
            rest_alignment: rest.alignment,
            bones,
            root_motion,
            goals,
        };
        map.validate()?;
        Ok(map)
    }
}

fn declare(declared: &mut HashSet<u16>, bone: u16) -> Result<(), RetargetError> {
    if declared.insert(bone) {
        Ok(())
    } else {
        Err(RetargetError::DuplicateTarget { bone })
    }
}

/// Rest-pose corrections of one source joint for one target bone. Bone
/// mappings and chain bones share them, so a chain bone on a single source is
/// the same entry as a bone mapping of that pair.
struct RestCorrections {
    source: SkeletonLookup,
    target: SkeletonLookup,
    alignment: Quat,
    translation_scale: f32,
}

impl RestCorrections {
    fn bone(
        &self,
        source: u16,
        target: u16,
        translation: RetargetTranslation,
        relative_scale: bool,
    ) -> RetargetBone {
        RetargetBone {
            source,
            target,
            rotation_offset: self.rotation_offset(source, target),
            translation_basis: self.translation_basis(source, target),
            translation,
            relative_scale,
            blend: None,
        }
    }

    /// Carries the source joint's model-space delta from rest, conjugated by
    /// the alignment, onto the target rest rotation.
    fn rotation_offset(&self, source: u16, target: u16) -> Quat {
        (self.source.rotations[source as usize].conjugate()
            * self.alignment.conjugate()
            * self.target.rotations[target as usize])
            .normalize()
    }

    /// Maps a source local translation delta into the target bone's parent space.
    fn translation_basis(&self, source: u16, target: u16) -> Mat3 {
        Mat3::from_mat4(
            self.target.parent_model(target).inverse()
                * Mat4::from_quat(self.alignment)
                * self.source.parent_model(source),
        ) * self.translation_scale
    }

    /// `mapping`'s goal over its resolved target chain and source chain, both
    /// root first.
    fn goal(
        &self,
        mapping: &RetargetChainMapping,
        goal: RetargetGoal,
        chain: Vec<u16>,
        sources: &[u16],
    ) -> Result<ChainGoal, RetargetError> {
        let invalid = |reason| RetargetError::InvalidGoal {
            root: mapping.target.root.clone(),
            tip: mapping.target.tip.clone(),
            reason,
        };
        if chain.len() < 3 {
            return Err(invalid(
                "a goal needs a target chain of at least three bones",
            ));
        }
        let length = rest_length(&self.target, &chain);
        let scale = match goal.space {
            RetargetGoalSpace::Model => self.translation_scale,
            RetargetGoalSpace::ChainRoot => {
                let ratio = length / rest_length(&self.source, sources);
                if !ratio.is_finite() {
                    return Err(invalid(
                        "a chain-root goal needs a source chain with a rest length",
                    ));
                }
                ratio
            }
        };
        Ok(ChainGoal {
            chain,
            source_root: sources[0],
            source_tip: sources[sources.len() - 1],
            space: goal.space,
            weight: goal.weight,
            scale,
            tolerance: 1e-4 * length,
        })
    }
}
