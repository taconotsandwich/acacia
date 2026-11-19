use glam::{Mat4, Quat, Vec3};

use crate::ik::{solve_fabrik, solve_two_bone_ik};
use crate::pose::PoseBuffer;
use crate::skeleton::BoneTransform;

use super::{RetargetBinding, RetargetScratch, validate_pose};
use crate::retarget::{ChainGoal, RetargetError, RetargetGoalSpace, SkeletonSide};

/// `solve_two_bone_ik` keeps its reach 1e-5 inside each segment limit, so
/// shorter segments or goal distances stay unsolved.
const MIN_LENGTH: f32 = 1e-4;
/// The sine below which an offset counts as lying along an axis.
const MIN_SINE: f32 = 1e-3;
const FABRIK_ITERATIONS: u8 = 16;

impl RetargetBinding<'_> {
    /// Solves the goals in order on the retargeted pose, so a parent chain's
    /// goal moves its child chains before they solve. A goal of weight 0 is
    /// skipped entirely.
    pub(super) fn solve_goals(
        &self,
        source_pose: &PoseBuffer,
        scratch: &mut RetargetScratch,
    ) -> Result<(), RetargetError> {
        let goals = || self.map.goals.iter().filter(|goal| goal.weight > 0.0);
        let Some(last_source) = goals()
            .map(|goal| goal.source_root.max(goal.source_tip))
            .max()
        else {
            return Ok(());
        };
        model_pass(
            &self.source.parent_indices,
            &source_pose.transforms[..=last_source as usize],
            &mut scratch.source_models,
        );
        // The solvers take a `PoseBuffer`; lend them the scratch pose.
        let mut pose = PoseBuffer {
            transforms: std::mem::take(&mut scratch.target_pose),
        };
        let result = goals().try_for_each(|goal| self.solve_goal(goal, &mut pose, scratch));
        scratch.target_pose = pose.transforms;
        result
    }

    fn solve_goal(
        &self,
        goal: &ChainGoal,
        pose: &mut PoseBuffer,
        scratch: &mut RetargetScratch,
    ) -> Result<(), RetargetError> {
        let tip = goal.chain[goal.chain.len() - 1];
        model_pass(
            &self.target.parent_indices,
            &pose.transforms[..=tip as usize],
            &mut scratch.target_models,
        );
        let source = |bone| position(&scratch.source_models, bone);
        let (origin, offset) = match goal.space {
            RetargetGoalSpace::Model => (Vec3::ZERO, source(goal.source_tip)),
            RetargetGoalSpace::ChainRoot => (
                position(&scratch.target_models, goal.chain[0]),
                source(goal.source_tip) - source(goal.source_root),
            ),
        };
        let target = origin + self.map.rest_alignment * offset * goal.scale;
        if !target.is_finite() {
            return Err(RetargetError::InvalidPose {
                side: SkeletonSide::Target,
                bone: Some(tip),
                reason: "chain goal position is not finite",
            });
        }
        scratch.chain.clear();
        scratch.chain.extend(
            goal.chain
                .iter()
                .map(|&bone| pose.transforms[bone as usize]),
        );
        match goal.chain[..] {
            [root, mid, tip] => {
                let Some(pole) = self.pole(&scratch.target_models, root, mid, tip, target) else {
                    return Ok(());
                };
                solve_two_bone_ik(self.target, pose, root, mid, tip, target, pole, goal.weight);
            }
            _ => solve_fabrik(
                self.target,
                pose,
                &goal.chain,
                target,
                None,
                FABRIK_ITERATIONS,
                goal.tolerance,
                goal.weight,
            ),
        }
        // Keep only the solved rotations: `solve_two_bone_ik` rebuilds its
        // bones from unscaled model matrices.
        for (&bone, before) in goal.chain.iter().zip(&scratch.chain) {
            let solved = &mut pose.transforms[bone as usize];
            solved.translation = before.translation;
            solved.scale = before.scale;
        }
        let parents = &self.target.parent_indices;
        let parent = model_rotation(parents, &pose.transforms, parents[tip as usize]);
        pose.transforms[tip as usize].rotation =
            (parent.conjugate() * scratch.target_rotations[tip as usize]).normalize();
        for &bone in &goal.chain {
            validate_pose(
                &pose.transforms[bone as usize],
                SkeletonSide::Target,
                bone as usize,
            )?;
        }
        Ok(())
    }

    /// The pole of a three-bone chain: its root plus the direction its mid
    /// joint bends off the root-to-tip axis or, when the chain is straight,
    /// the rest pose's bend carried into the root's current frame. Unlike the
    /// mid joint's position, the bend only runs along the goal direction when
    /// the goal lies across the chain. `None` leaves the chain unsolved:
    /// nothing bends, a segment or the goal distance is too short for the
    /// solver, or the bend runs along the goal direction.
    fn pole(&self, models: &[Mat4], root: u16, mid: u16, tip: u16, goal: Vec3) -> Option<Vec3> {
        let [root_position, mid_position, tip_position] =
            [root, mid, tip].map(|bone| position(models, bone));
        let solvable = |to: Vec3, from: Vec3| {
            let length = to.distance(from);
            length.is_finite() && length >= MIN_LENGTH
        };
        if !solvable(mid_position, root_position)
            || !solvable(tip_position, mid_position)
            || !solvable(goal, root_position)
        {
            return None;
        }
        let bend =
            off_axis(mid_position - root_position, tip_position - root_position).or_else(|| {
                let rest = &self.target.rest_pose;
                let rest_mid = rest[mid as usize];
                let rest_tip = rest_mid
                    .to_mat4()
                    .transform_point3(rest[tip as usize].translation);
                let bend = off_axis(rest_mid.translation, rest_tip)?;
                Some(models[root as usize].transform_vector3(bend))
            })?;
        off_axis(bend, goal - root_position)?;
        Some(root_position + bend)
    }
}

fn position(models: &[Mat4], bone: u16) -> Vec3 {
    models[bone as usize].w_axis.truncate()
}

/// Model matrices of `pose`, parents first, composed as the IK solvers do.
fn model_pass(parents: &[i16], pose: &[BoneTransform], models: &mut Vec<Mat4>) {
    models.clear();
    for (transform, &parent) in pose.iter().zip(parents) {
        let local = transform.to_mat4();
        let model = if parent < 0 {
            local
        } else {
            models[parent as usize] * local
        };
        models.push(model);
    }
}

/// The model rotation of `bone` from its ancestors' local rotations.
fn model_rotation(parents: &[i16], pose: &[BoneTransform], mut bone: i16) -> Quat {
    let mut rotation = Quat::IDENTITY;
    while bone >= 0 {
        rotation = pose[bone as usize].rotation * rotation;
        bone = parents[bone as usize];
    }
    rotation.normalize()
}

/// The unit direction of `offset` off `axis`; `None` when it lies within
/// `MIN_SINE` of the axis or either is degenerate.
fn off_axis(offset: Vec3, axis: Vec3) -> Option<Vec3> {
    let axis = axis.try_normalize()?;
    let perpendicular = offset - axis * offset.dot(axis);
    if perpendicular.length() <= MIN_SINE * offset.length() {
        return None;
    }
    perpendicular.try_normalize()
}
