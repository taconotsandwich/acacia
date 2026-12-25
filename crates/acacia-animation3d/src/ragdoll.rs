use acacia_core::Entity;
use acacia_derive::Component;
use glam::Mat4;
#[cfg(any(feature = "physics", test))]
use glam::{Quat, Vec3};
use std::collections::HashSet;

use crate::skeleton::{BoneTransform, Skeleton3D, SkeletonError};

mod control;
pub use control::{RagdollControl, RagdollPhase};

/// One authored row of a ragdoll: the skeleton bone a rigid body drives and
/// how much of the simulated pose that bone takes.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct RagdollBoneBinding {
    pub bone_index: u16,
    /// A rigid body in the same prefab, named as a joint names its bodies.
    pub body: Entity,
    /// Zero leaves this bone animated; one takes the simulated body pose.
    pub physics_weight: f32,
}

/// A cloned ragdoll drives the copies of the bodies the clone copied.
impl acacia_ecs::component::MapEntities for RagdollBoneBinding {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.body = map(self.body);
    }
}

/// The authored links from a skeleton's bones to independently authored rigid
/// bodies, and the mapped bone a recovery keeps the character on. Joint and
/// collider configuration stays with physics. Coupling runs on an enabled,
/// fixed-update Animator3D controller; the engine keeps its runtime state in
/// the [`RagdollControl`] it adds beside the mapping.
///
/// Each body's frame in its bone's space is not authored: row by row, the
/// first prepare that finds the body and the controller with a world
/// transform takes where the body sits against the controller, and once
/// every row has one and the skeleton is there, that placement against the
/// skeleton's rest pose gives the frame.
#[derive(Debug, Clone, Default, Component, acacia_node::NodeComponent, serde::Serialize)]
#[node_component(
    key = "acacia.animation.RagdollMapping",
    icon = acacia_node::EditorIcons::LINK,
    category = Animation,
    dimension = Requires3D
)]
pub struct RagdollMapping {
    #[node_component(rename = "RecoveryRootBone")]
    recovery_root_bone: u16,
    #[node_component(rename = "Bones", group = crate::node_descriptors::RagdollBonesTable)]
    #[entities]
    bones: Vec<RagdollBoneBinding>,
    /// Row by row, the body's world transform in the controller's space as
    /// the first prepare that found both found it; empty until a prepare
    /// tries, `None` in a row still waiting.
    #[node_component(skip, default = Vec::new())]
    #[serde(skip)]
    controller_from_body: Vec<Option<Mat4>>,
    /// Row by row, the body frame in its bone's space; empty until the
    /// skeleton is there.
    #[node_component(skip, default = Vec::new())]
    #[serde(skip)]
    body_from_bone: Vec<BoneTransform>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum RagdollError {
    #[error("ragdoll recovery root {0} must reference a mapped bone with nonzero weight")]
    Root(u16),
    #[error("ragdoll body {0:?} is unavailable, static, or owned by another controller")]
    Body(Entity),
    #[error("ragdoll bone {0} names no rigid body")]
    MissingBody(u16),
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
    #[error("entity has no RagdollMapping; author one on the prefab")]
    MissingMapping,
    #[error("ragdoll transition duration must be finite and nonnegative")]
    Duration,
}

#[derive(Clone, Copy)]
#[cfg(any(feature = "physics", test))]
pub(crate) struct RagdollBodyTarget {
    pub binding: RagdollBoneBinding,
    pub body_from_bone: BoneTransform,
    pub world_from_body: BoneTransform,
}

impl RagdollMapping {
    /// The mapped bone whose position a recovery keeps, often the pelvis
    /// rather than skeleton bone zero.
    pub fn recovery_root_bone(&self) -> u16 {
        self.recovery_root_bone
    }

    /// The mapping with `bone` as its recovery root. A mapping is authored on
    /// the prefab; building one in code is for editor tooling and tests.
    #[cfg(any(feature = "authoring", test))]
    pub fn with_recovery_root_bone(mut self, bone: u16) -> Self {
        self.recovery_root_bone = bone;
        self
    }

    pub fn bones(&self) -> &[RagdollBoneBinding] {
        &self.bones
    }

    /// The mapping with `bones` as its rows. A mapping is authored on the
    /// prefab; building one in code is for editor tooling and tests.
    #[cfg(any(feature = "authoring", test))]
    pub fn with_bones(mut self, bones: Vec<RagdollBoneBinding>) -> Self {
        self.bones = bones;
        self.forget_body_frames();
        self
    }

    /// Point bone row `row` at `body`, as node loading resolves it.
    pub(crate) fn set_bone_body(&mut self, row: usize, body: Entity) {
        if let Some(binding) = self.bones.get_mut(row) {
            binding.body = body;
            self.forget_body_frames();
        }
    }

    /// Drop the placements and frames taken for the old rows, so the next
    /// prepare takes them for the new ones.
    fn forget_body_frames(&mut self) {
        self.controller_from_body.clear();
        self.body_from_bone.clear();
    }

    /// Check the authored rows against `skeleton`: every bone inside it and
    /// mapped once, every body named and mapped once, every weight in [0, 1],
    /// and a recovery root that is a mapped bone with nonzero weight.
    pub fn validate(&self, skeleton: &Skeleton3D) -> Result<(), RagdollError> {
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
            if binding.body == Entity::PLACEHOLDER {
                return Err(RagdollError::MissingBody(binding.bone_index));
            }
            if !bodies.insert(binding.body) {
                return Err(RagdollError::DuplicateBody(binding.body));
            }
            if !binding.physics_weight.is_finite() || !(0.0..=1.0).contains(&binding.physics_weight) {
                return Err(RagdollError::Weight(binding.bone_index));
            }
        }
        if !self
            .bones
            .iter()
            .any(|binding| binding.bone_index == self.recovery_root_bone && binding.physics_weight > 0.0)
        {
            return Err(RagdollError::Root(self.recovery_root_bone));
        }
        Ok(())
    }

    /// Whether every row has its body's placement against the controller.
    #[cfg(any(feature = "physics", test))]
    pub(crate) fn has_body_placements(&self) -> bool {
        self.controller_from_body.len() == self.bones.len() && self.controller_from_body.iter().all(Option::is_some)
    }

    /// Store, against the controller at `global`, the placement of every row
    /// not placed yet whose body `body_world` finds, and keep the rows placed
    /// before. The first row still without a placement is the error.
    #[cfg(any(feature = "physics", test))]
    pub(crate) fn place_bodies(
        &mut self,
        global: Option<Mat4>,
        body_world: impl Fn(Entity) -> Option<Mat4>,
    ) -> Result<(), RagdollError> {
        self.controller_from_body.resize(self.bones.len(), None);
        let global = global.ok_or_else(|| RagdollError::Transform("missing controller transform".into()))?;
        decompose(global, "controller")?;
        let controller_from_world = global.inverse();
        let mut unplaced = None;
        for (binding, placement) in self.bones.iter().zip(&mut self.controller_from_body) {
            if placement.is_some() {
                continue;
            }
            if binding.body == Entity::PLACEHOLDER {
                unplaced.get_or_insert(RagdollError::MissingBody(binding.bone_index));
            } else if let Some(body) = body_world(binding.body) {
                *placement = Some(controller_from_world * body);
            } else {
                unplaced.get_or_insert(RagdollError::Body(binding.body));
            }
        }
        unplaced.map_or(Ok(()), Err)
    }

    /// Row by row, the placements taken so far, for a rollback snapshot.
    pub(crate) fn body_placements(&self) -> &[Option<Mat4>] {
        &self.controller_from_body
    }

    /// Put back the placements a snapshot holds, rows without one included,
    /// and drop the frames, which the next prepare works out from them.
    pub(crate) fn restore_body_placements(&mut self, placements: Vec<Option<Mat4>>) {
        self.controller_from_body = placements;
        self.body_from_bone.clear();
    }

    /// Whether every row has its body frame worked out.
    #[cfg(any(feature = "physics", test))]
    pub(crate) fn has_body_offsets(&self) -> bool {
        self.body_from_bone.len() == self.bones.len()
    }

    /// Row by row, where each stored placement puts its body against its
    /// bone in the skeleton's rest pose. Physics has no scale channel, so a
    /// body must carry its bone's world scale.
    #[cfg(any(feature = "physics", test))]
    pub(crate) fn rest_body_offsets(&self, skeleton: &Skeleton3D) -> Result<Vec<BoneTransform>, RagdollError> {
        self.validate(skeleton)?;
        let mut model = Vec::new();
        crate::skinning::compute_model_space_into(skeleton, &skeleton.rest_pose, &mut model);
        let mut offsets = Vec::with_capacity(self.bones.len());
        for (row, binding) in self.bones.iter().enumerate() {
            let placement = self
                .controller_from_body
                .get(row)
                .copied()
                .flatten()
                .ok_or(RagdollError::Body(binding.body))?;
            let offset = decompose(model[binding.bone_index as usize].inverse() * placement, "body offset")
                .ok()
                .filter(|offset| offset.scale.abs_diff_eq(Vec3::ONE, 1e-3))
                .ok_or(RagdollError::Offset(binding.bone_index))?;
            offsets.push(BoneTransform {
                scale: Vec3::ONE,
                ..offset
            });
        }
        Ok(offsets)
    }

    #[cfg(any(feature = "physics", test))]
    pub(crate) fn set_body_offsets(&mut self, offsets: Vec<BoneTransform>) {
        self.body_from_bone = offsets;
    }

    #[cfg(any(feature = "physics", test))]
    pub(crate) fn body_targets_into(
        &self,
        skeleton: &Skeleton3D,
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
        for (row, &binding) in self.bones.iter().enumerate() {
            let body_from_bone = self
                .body_from_bone
                .get(row)
                .copied()
                .filter(|offset| valid_transform(*offset) && offset.scale == Vec3::ONE)
                .ok_or(RagdollError::Offset(binding.bone_index))?;
            let world = global * model[binding.bone_index as usize] * body_from_bone.to_mat4();
            let world_from_body = decompose(world, &format!("bone {} body", binding.bone_index))?;
            targets.push(RagdollBodyTarget {
                binding,
                body_from_bone,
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
    skeleton: &Skeleton3D,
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
            transform.to_mat4() * target.body_from_bone.to_mat4().inverse(),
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

#[cfg(test)]
#[path = "tests/ragdoll/mapping.rs"]
mod mapping_tests;
