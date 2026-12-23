use acacia_core::Entity;
use acacia_derive::Component;
#[cfg(any(feature = "physics", test))]
use glam::Quat;
use glam::{Mat4, Vec3};
use std::collections::HashSet;

use crate::skeleton::{BoneTransform, Skeleton, SkeletonError};

mod control;
pub use control::{RagdollControl, RagdollPhase};

/// A body's rigid attachment frame, expressed in its skeleton bone's space.
/// Physics has no scale channel; animated scale is retained during blend-back.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct RagdollBoneBinding {
    pub bone_index: u16,
    pub body: Entity,
    pub body_from_bone: BoneTransform,
    /// Zero leaves this bone animated; one takes the simulated body pose.
    pub physics_weight: f32,
}

/// A cloned ragdoll drives the copies of the bodies the clone copied.
impl acacia_ecs::component::MapEntities for RagdollBoneBinding {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.body = map(self.body);
    }
}

/// Runtime links to independently authored rigid bodies. Joint/collider
/// configuration remains owned by physics, not duplicated in animation.
/// Coupling runs on an enabled, fixed-update Animator3D controller.
#[derive(Debug, Clone, Default, Component, serde::Serialize)]
pub struct RagdollMapping {
    #[entities]
    pub bones: Vec<RagdollBoneBinding>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum RagdollError {
    #[error("ragdoll transition duration must be finite and nonnegative")]
    Duration,
    #[error("ragdoll recovery root {0} must reference a mapped bone with nonzero weight")]
    Root(u16),
    #[error("ragdoll body {0:?} is unavailable, static, or owned by another controller")]
    Body(Entity),
    #[error("ragdoll skeleton: {0}")]
    Skeleton(#[from] SkeletonError),
    #[error("ragdoll pose contains {actual} bones, expected {expected}")]
    PoseLength { actual: usize, expected: u16 },
    #[error("ragdoll bone {0} is outside the skeleton")]
    BoneIndex(u16),
    #[error("ragdoll bone {0} is mapped more than once")]
    DuplicateBone(u16),
    #[error("ragdoll body {0:?} is mapped more than once")]
    DuplicateBody(Entity),
    #[error("ragdoll bone {0} needs a finite physics weight in [0, 1]")]
    Weight(u16),
    #[error("ragdoll bone {0} needs a finite rigid body offset with unit scale")]
    Offset(u16),
    #[error("ragdoll transform {0} is non-finite, singular, or sheared")]
    Transform(String),
}

/// Where a ragdoll controller is between animation and simulation, as a
/// script reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RagdollState {
    pub phase: RagdollPhase,
    /// Zero shows the animated pose; one shows the simulated bodies.
    pub weight: f32,
    pub owns_root_motion: bool,
}

/// Why a request to enter or leave a ragdoll did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RagdollTransitionError {
    #[error("entity has no Animator3D")]
    MissingAnimator,
    #[error("ragdoll requires Animator3D.UpdateMode = Fixed")]
    UpdateMode,
    #[error("configure ragdoll bindings before requesting a transition")]
    Unconfigured,
    #[error("ragdoll transition duration must be finite and nonnegative")]
    Duration,
}

#[derive(Clone, Copy)]
#[cfg(any(feature = "physics", test))]
pub(crate) struct RagdollBodyTarget {
    pub binding: RagdollBoneBinding,
    pub world_from_body: BoneTransform,
}

impl RagdollMapping {
    pub fn validate(&self, skeleton: &Skeleton) -> Result<(), RagdollError> {
        skeleton.validate()?;
        let mut bones = HashSet::new();
        let mut bodies = HashSet::new();
        for binding in &self.bones {
            if binding.bone_index >= skeleton.bone_count {
                return Err(RagdollError::BoneIndex(binding.bone_index));
            }
            if !bones.insert(binding.bone_index) {
                return Err(RagdollError::DuplicateBone(binding.bone_index));
            }
            if !bodies.insert(binding.body) {
                return Err(RagdollError::DuplicateBody(binding.body));
            }
            if !binding.physics_weight.is_finite() || !(0.0..=1.0).contains(&binding.physics_weight) {
                return Err(RagdollError::Weight(binding.bone_index));
            }
            if !valid_transform(binding.body_from_bone) || binding.body_from_bone.scale != Vec3::ONE {
                return Err(RagdollError::Offset(binding.bone_index));
            }
        }
        Ok(())
    }

    #[cfg(any(feature = "physics", test))]
    pub(crate) fn body_targets_into(
        &self,
        skeleton: &Skeleton,
        pose: &[BoneTransform],
        global: Mat4,
        model: &mut Vec<Mat4>,
        targets: &mut Vec<RagdollBodyTarget>,
    ) -> Result<(), RagdollError> {
        targets.clear();
        self.validate(skeleton)?;
        if pose.len() != skeleton.bone_count as usize {
            return Err(RagdollError::PoseLength {
                actual: pose.len(),
                expected: skeleton.bone_count,
            });
        }
        for (bone, &transform) in pose.iter().enumerate() {
            if !valid_transform(transform) {
                return Err(RagdollError::Transform(format!("bone {bone}")));
            }
        }
        decompose(global, "controller")?;
        crate::skinning::compute_model_space_into(skeleton, pose, model);
        for &binding in &self.bones {
            let world = global * model[binding.bone_index as usize] * binding.body_from_bone.to_mat4();
            let world_from_body = decompose(world, &format!("bone {} body", binding.bone_index))?;
            targets.push(RagdollBodyTarget {
                binding,
                world_from_body,
            });
        }
        Ok(())
    }
}

/// Graph IK/procedural nodes have already run. Simulated mapped bones override
/// that result; unmapped descendants retain their local pose and follow the
/// blended parent. Mapping order cannot change parent-space reconstruction.
#[cfg(any(feature = "physics", test))]
pub(crate) fn blend_physics_pose_into(
    skeleton: &Skeleton,
    animated: &[BoneTransform],
    global: Mat4,
    targets: &[RagdollBodyTarget],
    mut body_pose: impl FnMut(Entity) -> Option<(Vec3, Quat)>,
    output: &mut Vec<BoneTransform>,
    model: &mut Vec<Mat4>,
) -> Result<(), RagdollError> {
    let mut simulated = vec![None; animated.len()];
    for target in targets {
        let binding = target.binding;
        if binding.physics_weight == 0.0 {
            continue;
        }
        let Some((position, rotation)) = body_pose(binding.body) else {
            continue;
        };
        let transform = BoneTransform {
            translation: position,
            rotation,
            scale: target.world_from_body.scale,
        };
        if !valid_transform(transform) {
            return Err(RagdollError::Transform(format!("body {:?}", binding.body)));
        }
        simulated[binding.bone_index as usize] = Some((
            transform.to_mat4() * binding.body_from_bone.to_mat4().inverse(),
            binding.physics_weight,
        ));
    }
    output.clear();
    model.clear();
    for (bone, &animated) in animated.iter().enumerate() {
        let parent = skeleton.parent_indices[bone];
        let parent_world = if parent < 0 { global } else { model[parent as usize] };
        let local = if let Some((world, weight)) = simulated[bone] {
            let local = decompose(parent_world.inverse() * world, &format!("bone {bone} local"))?;
            BoneTransform {
                translation: animated.translation.lerp(local.translation, weight),
                rotation: animated.rotation.slerp(local.rotation, weight).normalize(),
                scale: animated.scale,
            }
        } else {
            animated
        };
        model.push(parent_world * local.to_mat4());
        output.push(local);
    }
    Ok(())
}

fn valid_transform(transform: BoneTransform) -> bool {
    transform.translation.is_finite()
        && transform.scale.is_finite()
        && transform.rotation.is_finite()
        && (transform.rotation.length_squared() - 1.0).abs() < 1e-3
}

/// The rigid transform a body bound to `matrix` follows, or why it has none.
pub fn decompose(matrix: Mat4, context: &str) -> Result<BoneTransform, RagdollError> {
    if !matrix.is_finite() || matrix.determinant().abs() < 1e-8 {
        return Err(RagdollError::Transform(context.into()));
    }
    let transform = BoneTransform::from_mat4(&matrix);
    if !valid_transform(transform) || !transform.to_mat4().abs_diff_eq(matrix, 1e-3) {
        return Err(RagdollError::Transform(context.into()));
    }
    Ok(transform)
}

#[cfg(test)]
#[path = "tests/ragdoll/pose.rs"]
mod tests;
