//! Engine-internal 2D skeletal constraint solvers (1/2-bone IK, Transform,
//! deformable `Spline2D` Path, and caller-stepped spring-pendulum Physics).

use acacia_core::engine::{ToGlam, ToScript};
mod path_physics;

use acacia_core::{NodePose2D, Vector2};
use core::f32::consts::{FRAC_PI_2, PI};

use acacia_core::acacia_math::delta_angle;
use glam::{Affine2, Mat2, Vec2};

pub use path_physics::{FfdLookup2D, PhysicsConstraintState2D, solve_path_constraint_2d, solve_physics_constraint_2d};

use super::asset::{Skeleton2D, UpdateOp2D};
use super::pose::{SkeletonPose2D, compute_bone_world_affine};
use super::skin::{RuntimeSkinData2D, Skin2D};
use super::types::{
    BonePose2D, IKConstraintData2D, PathConstraintData2D, PhysicsConstraintData2D, TransformConstraintData2D,
};

pub(super) const EPSILON: f32 = 1e-6;
pub(super) const DET_EPSILON: f32 = 1e-8;

/// Optional runtime parameter overrides for an [`IKConstraintData2D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IKConstraintOverride2D {
    pub mix: f32,
    pub softness: f32,
    pub bend_direction: i8,
    pub compress: bool,
    pub stretch: bool,
}

impl IKConstraintOverride2D {
    pub fn from_data(data: &IKConstraintData2D) -> Self {
        Self {
            mix: data.mix,
            softness: data.softness,
            bend_direction: data.bend_direction,
            compress: data.compress,
            stretch: data.stretch,
        }
    }
}

/// Optional runtime parameter overrides for a [`TransformConstraintData2D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformConstraintOverride2D {
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
    pub mix_scale_x: f32,
    pub mix_scale_y: f32,
    pub mix_shear_y: f32,
}

impl TransformConstraintOverride2D {
    pub fn from_data(data: &TransformConstraintData2D) -> Self {
        Self {
            mix_rotate: data.mix_rotate,
            mix_x: data.mix_x,
            mix_y: data.mix_y,
            mix_scale_x: data.mix_scale_x,
            mix_scale_y: data.mix_scale_y,
            mix_shear_y: data.mix_shear_y,
        }
    }
}

/// Optional runtime parameter overrides for a [`PathConstraintData2D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathConstraintOverride2D {
    pub position: f32,
    pub spacing: f32,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
}

impl PathConstraintOverride2D {
    pub fn from_data(data: &PathConstraintData2D) -> Self {
        Self {
            position: data.position,
            spacing: data.spacing,
            mix_rotate: data.mix_rotate,
            mix_x: data.mix_x,
            mix_y: data.mix_y,
        }
    }
}

/// Optional runtime parameter overrides for a [`PhysicsConstraintData2D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsConstraintOverride2D {
    pub inertia: f32,
    pub strength: f32,
    pub damping: f32,
    pub mass_inverse: f32,
    pub wind: f32,
    pub gravity: f32,
    pub mix: f32,
}

impl PhysicsConstraintOverride2D {
    pub fn from_data(data: &PhysicsConstraintData2D) -> Self {
        Self {
            inertia: data.inertia,
            strength: data.strength,
            damping: data.damping,
            mass_inverse: data.mass_inverse,
            wind: data.wind,
            gravity: data.gravity,
            mix: data.mix,
        }
    }
}

/// Per-instance runtime overrides, spring-pendulum physics buffers, and
/// reusable scratch vectors matching a [`Skeleton2D`]'s constraint tables.
#[derive(Debug, Clone)]
pub struct SkeletonConstraintState2D {
    pub ik_overrides: Vec<Option<IKConstraintOverride2D>>,
    pub transform_overrides: Vec<Option<TransformConstraintOverride2D>>,
    pub path_overrides: Vec<Option<PathConstraintOverride2D>>,
    pub physics_overrides: Vec<Option<PhysicsConstraintOverride2D>>,
    pub physics_states: Vec<PhysicsConstraintState2D>,
    path_vertices_scratch: Vec<Vec2>,
    bone_lengths_scratch: Vec<f32>,
    path_samples_scratch: Vec<path_physics::PathBoneSample2D>,
    ancestor_chain_scratch: Vec<u16>,
    solved_bone_mask: Vec<bool>,
}

impl SkeletonConstraintState2D {
    /// Allocation-free empty constraint state placeholder before a [`Skeleton2D`] asset resolves.
    pub fn empty() -> Self {
        Self {
            ik_overrides: Vec::new(),
            transform_overrides: Vec::new(),
            path_overrides: Vec::new(),
            physics_overrides: Vec::new(),
            physics_states: Vec::new(),
            path_vertices_scratch: Vec::new(),
            bone_lengths_scratch: Vec::new(),
            path_samples_scratch: Vec::new(),
            ancestor_chain_scratch: Vec::new(),
            solved_bone_mask: Vec::new(),
        }
    }

    pub fn new(skeleton: &Skeleton2D) -> Self {
        Self {
            ik_overrides: vec![None; skeleton.ik_constraints().len()],
            transform_overrides: vec![None; skeleton.transform_constraints().len()],
            path_overrides: vec![None; skeleton.path_constraints().len()],
            physics_overrides: vec![None; skeleton.physics_constraints().len()],
            physics_states: vec![PhysicsConstraintState2D::default(); skeleton.physics_constraints().len()],
            path_vertices_scratch: Vec::new(),
            bone_lengths_scratch: Vec::new(),
            path_samples_scratch: Vec::new(),
            ancestor_chain_scratch: Vec::new(),
            solved_bone_mask: vec![false; skeleton.bones().len()],
        }
    }

    pub fn reset_overrides(&mut self) {
        self.ik_overrides.fill(None);
        self.transform_overrides.fill(None);
        self.path_overrides.fill(None);
        self.physics_overrides.fill(None);
    }

    pub fn reset_physics(&mut self) {
        for state in &mut self.physics_states {
            state.reset();
        }
    }

    pub fn translate_physics(&mut self, delta: Vec2) {
        for state in &mut self.physics_states {
            state.translate(delta);
        }
    }

    pub fn rotate_physics(&mut self, origin: Vec2, radians: f32) {
        for state in &mut self.physics_states {
            state.rotate(origin, radians);
        }
    }

    pub fn capture_physics_snapshot(&self) -> Vec<PhysicsConstraintState2D> {
        self.physics_states.clone()
    }

    pub fn restore_physics_snapshot(&mut self, snapshot: &[PhysicsConstraintState2D]) -> bool {
        if snapshot.len() != self.physics_states.len() {
            return false;
        }
        self.physics_states.clone_from_slice(snapshot);
        true
    }
}

/// Caller-supplied inputs for one skeleton evaluation step.
pub struct SkeletonConstraintContext2D<'a> {
    pub skin: Option<&'a Skin2D>,
    pub runtime_skin: Option<&'a RuntimeSkinData2D>,
    /// Caller-provided step duration in seconds (0.0 for static/scrubbed evaluation).
    pub delta_seconds: f32,
    /// Optional lookup returning FFD vertex offsets for `(slot_index, attachment_name)`.
    pub ffd_lookup: Option<&'a FfdLookup2D<'a>>,
}

impl Default for SkeletonConstraintContext2D<'_> {
    fn default() -> Self {
        Self {
            skin: None,
            runtime_skin: None,
            delta_seconds: 0.0,
            ffd_lookup: None,
        }
    }
}

/// Evaluates `pose` through `skeleton`'s precompiled [`UpdateOp2D`] schedule,
/// solving active IK, Transform, deformable `Spline2D` Path, and spring-pendulum
/// Physics constraints in authored order.
pub fn evaluate_pose_with_constraints<'a>(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    state: &mut SkeletonConstraintState2D,
    ctx: &SkeletonConstraintContext2D<'a>,
) {
    pose.evaluate_world_transforms_with(skeleton, |pose, op| match op {
        UpdateOp2D::IK(idx) => {
            let i = usize::from(idx);
            if let Some(data) = skeleton.ik_constraints().get(i) {
                let ov = state
                    .ik_overrides
                    .get(i)
                    .and_then(|o| *o)
                    .unwrap_or_else(|| IKConstraintOverride2D::from_data(data));
                solve_ik_constraint_2d(skeleton, pose, data, ov);
            }
        }
        UpdateOp2D::Transform(idx) => {
            let i = usize::from(idx);
            if let Some(data) = skeleton.transform_constraints().get(i) {
                let ov = state
                    .transform_overrides
                    .get(i)
                    .and_then(|o| *o)
                    .unwrap_or_else(|| TransformConstraintOverride2D::from_data(data));
                solve_transform_constraint_with_scratch(
                    skeleton,
                    pose,
                    data,
                    ov,
                    &mut state.ancestor_chain_scratch,
                    &mut state.solved_bone_mask,
                );
            }
        }
        UpdateOp2D::Path(idx) => {
            let i = usize::from(idx);
            if let Some(data) = skeleton.path_constraints().get(i) {
                let ov = state
                    .path_overrides
                    .get(i)
                    .and_then(|o| *o)
                    .unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
                path_physics::solve_path_constraint_with_scratch(
                    skeleton,
                    pose,
                    data,
                    ov,
                    ctx.skin,
                    ctx.runtime_skin,
                    ctx.ffd_lookup,
                    &mut state.path_vertices_scratch,
                    &mut state.bone_lengths_scratch,
                    &mut state.path_samples_scratch,
                    &mut state.ancestor_chain_scratch,
                    &mut state.solved_bone_mask,
                );
            }
        }
        UpdateOp2D::Physics(idx) => {
            let i = usize::from(idx);
            if let (Some(data), Some(phys_state)) =
                (skeleton.physics_constraints().get(i), state.physics_states.get_mut(i))
            {
                let ov = state
                    .physics_overrides
                    .get(i)
                    .and_then(|o| *o)
                    .unwrap_or_else(|| PhysicsConstraintOverride2D::from_data(data));
                solve_physics_constraint_2d(skeleton, pose, data, ov, phys_state, ctx.delta_seconds);
            }
        }
        UpdateOp2D::BoneRange { .. } | UpdateOp2D::Bone(_) => {}
    });
}

/// Solves a 1-bone or 2-bone analytic 2D IK constraint on `pose`.
pub fn solve_ik_constraint_2d(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    data: &IKConstraintData2D,
    ov: IKConstraintOverride2D,
) {
    let mix = ov.mix.clamp(0.0, 1.0);
    if !mix.is_finite() || mix <= EPSILON {
        return;
    }
    let Some(target_affine) = pose.bone_world_affine(data.target) else {
        return;
    };
    let target_world = target_affine.translation;

    match *data.bones.as_slice() {
        [bone] => solve_one_bone_ik(
            skeleton,
            pose,
            bone,
            target_world,
            mix,
            ov.compress,
            ov.stretch,
            data.uniform,
        ),
        [parent_bone, child_bone] => {
            solve_two_bone_ik(skeleton, pose, parent_bone, child_bone, target_world, data, ov, mix);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_one_bone_ik(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    bone_index: u16,
    target_world: Vec2,
    mix: f32,
    compress: bool,
    stretch: bool,
    uniform: bool,
) {
    if !pose.is_bone_active(bone_index) {
        return;
    }
    let Some(p_eff) = effective_parent_affine(skeleton, pose, bone_index) else {
        return;
    };
    if p_eff.matrix2.determinant().abs() <= DET_EPSILON {
        return;
    }
    let target_peff = p_eff.inverse().transform_point2(target_world);
    let dist = target_peff.length();
    if dist <= EPSILON {
        return;
    }
    let Some(mut local) = pose.bone_local_pose(bone_index) else {
        return;
    };

    let sign_x = if local.trs.scale.x < 0.0 { -1.0 } else { 1.0 };
    let desired_rot = (target_peff * sign_x).to_angle() - local.shear.x;
    local.trs.rotation += delta_angle(local.trs.rotation, desired_rot) * mix;

    let bone_len = skeleton.bones()[usize::from(bone_index)].length;
    let rest_len = bone_len * local.trs.scale.x.abs();
    if rest_len > EPSILON && ((compress && dist < rest_len) || (stretch && dist > rest_len)) {
        let factor = 1.0 + (dist / rest_len - 1.0) * mix;
        local.trs.scale.x *= factor;
        if uniform {
            local.trs.scale.y *= factor;
        }
    }

    pose.set_bone_local_pose(bone_index, local);
    pose.evaluate_single_bone(skeleton, bone_index);
}

#[allow(clippy::too_many_arguments)]
fn solve_two_bone_ik(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    parent_bone: u16,
    child_bone: u16,
    target_world: Vec2,
    data: &IKConstraintData2D,
    ov: IKConstraintOverride2D,
    mix: f32,
) {
    if !pose.is_bone_active(parent_bone) || !pose.is_bone_active(child_bone) {
        return;
    }
    let Some(p_eff) = effective_parent_affine(skeleton, pose, parent_bone) else {
        return;
    };
    let p_det = p_eff.matrix2.determinant();
    if p_det.abs() <= DET_EPSILON {
        return;
    }
    let inv_peff = p_eff.inverse();
    let target_peff = inv_peff.transform_point2(target_world);
    let raw_dist = target_peff.length();
    if raw_dist <= EPSILON {
        return;
    }

    let (Some(orig_parent), Some(orig_child), Some(child_world)) = (
        pose.bone_local_pose(parent_bone),
        pose.bone_local_pose(child_bone),
        pose.bone_world_affine(child_bone),
    ) else {
        return;
    };

    let mut solved_parent = orig_parent;
    let mut solved_child = orig_child;

    let parent_scale_shear = BonePose2D::new(
        NodePose2D::new(Vector2::ZERO, 0.0, solved_parent.trs.scale),
        solved_parent.shear,
    )
    .to_affine();
    let child_offset = parent_scale_shear.transform_point2(solved_child.trs.position.to_glam());
    let mut l1 = child_offset.length();
    let child_bone_len = skeleton.bones()[usize::from(child_bone)].length.max(0.0);
    let tip_world = child_world.transform_point2(Vec2::new(child_bone_len, 0.0));
    let mut l2 = (inv_peff.transform_point2(tip_world) - inv_peff.transform_point2(child_world.translation)).length();

    if l1 <= EPSILON {
        solve_one_bone_ik(
            skeleton,
            pose,
            child_bone,
            target_world,
            mix,
            ov.compress,
            ov.stretch,
            data.uniform,
        );
        return;
    }
    if l2 <= EPSILON {
        solve_one_bone_ik(
            skeleton,
            pose,
            parent_bone,
            target_world,
            mix,
            ov.compress,
            ov.stretch,
            data.uniform,
        );
        return;
    }

    let mut max_reach = l1 + l2;
    let mut min_reach = (l1 - l2).abs();
    let mut eff_dist = raw_dist;

    if ov.stretch && raw_dist > max_reach {
        let ratio = raw_dist / max_reach;
        solved_parent.trs.scale.x *= ratio;
        if data.uniform {
            solved_parent.trs.scale.y *= ratio;
        }
        l1 *= ratio;
        l2 *= ratio;
        max_reach = l1 + l2;
        min_reach = (l1 - l2).abs();
    } else if ov.compress && raw_dist < min_reach && min_reach > EPSILON {
        let ratio = raw_dist / min_reach;
        solved_parent.trs.scale.x *= ratio;
        if data.uniform {
            solved_parent.trs.scale.y *= ratio;
        }
        l1 *= ratio;
        l2 *= ratio;
        max_reach = l1 + l2;
        min_reach = (l1 - l2).abs();
    } else if ov.softness > 0.0 && !ov.stretch {
        let soft = ov.softness.min(max_reach * 0.5);
        let limit = max_reach - soft;
        if raw_dist > limit && soft > EPSILON {
            eff_dist = limit + soft * (1.0 - (-(raw_dist - limit) / soft).exp());
        }
    }

    let d = eff_dist.clamp(min_reach, max_reach).max(EPSILON);
    let mut bend: f32 = if ov.bend_direction < 0 { -1.0 } else { 1.0 };
    if p_det < 0.0 {
        bend = -bend;
    }
    if solved_parent.trs.scale.x * solved_parent.trs.scale.y < 0.0 {
        bend = -bend;
    }

    let cos_elbow = ((d * d - l1 * l1 - l2 * l2) / (2.0 * l1 * l2)).clamp(-1.0, 1.0);
    let deflection = -bend * cos_elbow.acos();
    let shoulder_offset = (l2 * deflection.sin()).atan2(l1 + l2 * deflection.cos());
    let c_angle = child_offset.to_angle();
    solved_parent.trs.rotation = target_peff.to_angle() - shoulder_offset - c_angle;

    pose.set_bone_local_pose(parent_bone, solved_parent);
    pose.evaluate_single_bone(skeleton, parent_bone);

    let clamped_target_world = p_eff.transform_point2(target_peff * (d / raw_dist));
    if let Some(c_eff) = effective_parent_affine(skeleton, pose, child_bone)
        && c_eff.matrix2.determinant().abs() > DET_EPSILON
    {
        let child_target_local = c_eff.inverse().transform_point2(clamped_target_world);
        if child_target_local.length_squared() > EPSILON * EPSILON {
            let sign_x = if solved_child.trs.scale.x < 0.0 { -1.0 } else { 1.0 };
            solved_child.trs.rotation = (child_target_local * sign_x).to_angle() - solved_child.shear.x;
        }
    }

    let blended_parent = BonePose2D::new(
        NodePose2D::new(
            orig_parent.trs.position,
            orig_parent.trs.rotation + delta_angle(orig_parent.trs.rotation, solved_parent.trs.rotation) * mix,
            orig_parent.trs.scale.lerp(solved_parent.trs.scale, mix),
        ),
        orig_parent.shear,
    );
    let blended_child = BonePose2D::new(
        NodePose2D::new(
            orig_child.trs.position,
            orig_child.trs.rotation + delta_angle(orig_child.trs.rotation, solved_child.trs.rotation) * mix,
            orig_child.trs.scale,
        ),
        orig_child.shear,
    );

    pose.set_bone_local_pose(parent_bone, blended_parent);
    pose.set_bone_local_pose(child_bone, blended_child);
    pose.evaluate_single_bone(skeleton, parent_bone);
    pose.evaluate_single_bone(skeleton, child_bone);
}

/// Solves a bone-to-bone [`TransformConstraintData2D`] in local or world space,
/// absolute or relative.
pub fn solve_transform_constraint_2d(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    data: &TransformConstraintData2D,
    ov: TransformConstraintOverride2D,
) {
    let mut chain_scratch = Vec::new();
    let mut solved_bone_mask = Vec::new();
    solve_transform_constraint_with_scratch(skeleton, pose, data, ov, &mut chain_scratch, &mut solved_bone_mask);
}

fn solve_transform_constraint_with_scratch(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    data: &TransformConstraintData2D,
    ov: TransformConstraintOverride2D,
    chain_scratch: &mut Vec<u16>,
    solved_bone_mask: &mut Vec<bool>,
) {
    if data.local {
        let Some(target_local) = pose.bone_local_pose(data.target) else {
            return;
        };
        for &bone in &data.bones {
            if !pose.is_bone_active(bone) {
                continue;
            }
            let Some(mut cur) = pose.bone_local_pose(bone) else {
                continue;
            };
            if data.relative {
                cur.trs.rotation += (target_local.trs.rotation + data.offset.trs.rotation) * ov.mix_rotate;
                cur.trs.position.x += (target_local.trs.position.x + data.offset.trs.position.x) * ov.mix_x;
                cur.trs.position.y += (target_local.trs.position.y + data.offset.trs.position.y) * ov.mix_y;
                cur.trs.scale.x *= 1.0 + (target_local.trs.scale.x - 1.0 + data.offset.trs.scale.x) * ov.mix_scale_x;
                cur.trs.scale.y *= 1.0 + (target_local.trs.scale.y - 1.0 + data.offset.trs.scale.y) * ov.mix_scale_y;
                cur.shear.y += (target_local.shear.y + data.offset.shear.y) * ov.mix_shear_y;
            } else {
                let tr = target_local.trs.rotation + data.offset.trs.rotation;
                cur.trs.rotation += delta_angle(cur.trs.rotation, tr) * ov.mix_rotate;
                let tx = target_local.trs.position.x + data.offset.trs.position.x;
                let ty = target_local.trs.position.y + data.offset.trs.position.y;
                cur.trs.position.x += (tx - cur.trs.position.x) * ov.mix_x;
                cur.trs.position.y += (ty - cur.trs.position.y) * ov.mix_y;
                let sx = target_local.trs.scale.x + data.offset.trs.scale.x;
                let sy = target_local.trs.scale.y + data.offset.trs.scale.y;
                cur.trs.scale.x += (sx - cur.trs.scale.x) * ov.mix_scale_x;
                cur.trs.scale.y += (sy - cur.trs.scale.y) * ov.mix_scale_y;
                let shy = target_local.shear.y + data.offset.shear.y;
                cur.shear.y += delta_angle(cur.shear.y, shy) * ov.mix_shear_y;
            }
            pose.set_bone_local_pose(bone, cur);
            pose.evaluate_single_bone(skeleton, bone);
        }
        return;
    }

    let Some(target_world) = pose.bone_world_affine(data.target) else {
        return;
    };
    let target_pos = target_world.transform_point2(data.offset.trs.position.to_glam());
    let target_rot = affine_x_angle(target_world) + data.offset.trs.rotation;
    let target_scale = Vec2::new(
        target_world.matrix2.x_axis.length(),
        target_world.matrix2.y_axis.length(),
    );
    let target_shear_y = affine_y_shear(target_world) + data.offset.shear.y;

    solved_bone_mask.clear();
    solved_bone_mask.resize(skeleton.bones().len(), false);
    let mut solved_any = false;
    for &bone in &data.bones {
        if !pose.is_bone_active(bone) {
            continue;
        }
        if solved_any {
            refresh_bone_and_ancestors(skeleton, pose, bone, chain_scratch, solved_bone_mask);
        }
        let (Some(mut local), Some(cur_world)) = (pose.bone_local_pose(bone), pose.bone_world_affine(bone)) else {
            continue;
        };

        let new_world_pos = if data.relative {
            Vec2::new(
                cur_world.translation.x + target_pos.x * ov.mix_x,
                cur_world.translation.y + target_pos.y * ov.mix_y,
            )
        } else {
            Vec2::new(
                cur_world.translation.x + (target_pos.x - cur_world.translation.x) * ov.mix_x,
                cur_world.translation.y + (target_pos.y - cur_world.translation.y) * ov.mix_y,
            )
        };
        if (ov.mix_x.abs() > EPSILON || ov.mix_y.abs() > EPSILON)
            && let Some(new_local_pos) = world_point_to_bone_parent_local(skeleton, pose, bone, new_world_pos)
        {
            local.trs.position = new_local_pos.to_script();
        }

        let linear_mix_any = ov.mix_rotate.abs() > EPSILON
            || ov.mix_scale_x.abs() > EPSILON
            || ov.mix_scale_y.abs() > EPSILON
            || ov.mix_shear_y.abs() > EPSILON;
        if linear_mix_any
            && let Some(p_eff) = effective_parent_affine(skeleton, pose, bone)
            && p_eff.matrix2.determinant().abs() > DET_EPSILON
        {
            let cur_rot = affine_x_angle(cur_world);
            let cur_sx = cur_world.matrix2.x_axis.length();
            let cur_sy = cur_world.matrix2.y_axis.length();
            let cur_shy = affine_y_shear(cur_world);
            let cur_reflected = cur_world.matrix2.determinant() < 0.0;

            let des_rot = if ov.mix_rotate.abs() > EPSILON {
                if data.relative {
                    cur_rot + target_rot * ov.mix_rotate
                } else {
                    cur_rot + delta_angle(cur_rot, target_rot) * ov.mix_rotate
                }
            } else {
                cur_rot
            };
            let des_sx = if ov.mix_scale_x.abs() > EPSILON {
                if data.relative {
                    cur_sx * (1.0 + (target_scale.x - 1.0 + data.offset.trs.scale.x) * ov.mix_scale_x)
                } else {
                    cur_sx + (target_scale.x + data.offset.trs.scale.x - cur_sx) * ov.mix_scale_x
                }
            } else {
                cur_sx
            };
            let des_sy = if ov.mix_scale_y.abs() > EPSILON {
                if data.relative {
                    cur_sy * (1.0 + (target_scale.y - 1.0 + data.offset.trs.scale.y) * ov.mix_scale_y)
                } else {
                    cur_sy + (target_scale.y + data.offset.trs.scale.y - cur_sy) * ov.mix_scale_y
                }
            } else {
                cur_sy
            };
            let des_shy = if ov.mix_shear_y.abs() > EPSILON {
                if data.relative {
                    cur_shy + target_shear_y * ov.mix_shear_y
                } else {
                    cur_shy + delta_angle(cur_shy, target_shear_y) * ov.mix_shear_y
                }
            } else {
                cur_shy
            };

            let x_col = Vec2::from_angle(des_rot) * des_sx;
            let y_angle = des_rot + FRAC_PI_2 + des_shy + if cur_reflected { PI } else { 0.0 };
            let y_col = Vec2::from_angle(y_angle) * des_sy;
            let local_mat = p_eff.matrix2.inverse() * Mat2::from_cols(x_col, y_col);

            let sign_x = if local.trs.scale.x < 0.0 { -1.0 } else { 1.0 };
            local.trs.scale.x = sign_x * local_mat.x_axis.length();
            if local_mat.x_axis.length_squared() > DET_EPSILON {
                local.trs.rotation = (local_mat.x_axis * sign_x).to_angle() - local.shear.x;
            }
            let sign_y = if local_mat.determinant() * sign_x < 0.0 {
                -1.0
            } else {
                1.0
            };
            local.trs.scale.y = sign_y * local_mat.y_axis.length();
            if local_mat.y_axis.length_squared() > DET_EPSILON {
                local.shear.y = delta_angle(local.trs.rotation + FRAC_PI_2, (local_mat.y_axis * sign_y).to_angle());
            }
        }

        pose.set_bone_local_pose(bone, local);
        pose.evaluate_single_bone(skeleton, bone);
        if let Some(slot) = solved_bone_mask.get_mut(usize::from(bone)) {
            *slot = true;
        }
        solved_any = true;
    }
}

pub(super) fn refresh_bone_and_ancestors(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    bone_index: u16,
    chain_scratch: &mut Vec<u16>,
    solved_bone_mask: &mut [bool],
) {
    chain_scratch.clear();
    let mut current = Some(bone_index);
    while let Some(b) = current {
        if solved_bone_mask.get(usize::from(b)).copied().unwrap_or(false) {
            break;
        }
        chain_scratch.push(b);
        current = skeleton.bones().get(usize::from(b)).and_then(|d| d.parent);
    }
    for &b in chain_scratch.iter().rev() {
        pose.evaluate_single_bone(skeleton, b);
        if let Some(slot) = solved_bone_mask.get_mut(usize::from(b)) {
            *slot = true;
        }
    }
}

pub(super) fn effective_parent_affine(
    skeleton: &Skeleton2D,
    pose: &SkeletonPose2D,
    bone_index: u16,
) -> Option<Affine2> {
    let bone = skeleton.bones().get(usize::from(bone_index))?;
    let local = pose.bone_local_pose(bone_index)?;
    let inherit = pose.bone_inherit_mode(bone_index)?;
    let parent_affine = bone.parent.and_then(|p| pose.bone_world_affine(p));
    let neutral = BonePose2D::new(NodePose2D::new(local.trs.position, 0.0, Vector2::ONE), Vector2::ZERO);
    Some(compute_bone_world_affine(
        neutral,
        inherit,
        parent_affine,
        pose.flip_x(),
        pose.flip_y(),
    ))
}

pub(super) fn affine_x_angle(affine: Affine2) -> f32 {
    if affine.matrix2.x_axis.length_squared() > DET_EPSILON {
        affine.matrix2.x_axis.to_angle()
    } else {
        0.0
    }
}

pub(super) fn affine_y_shear(affine: Affine2) -> f32 {
    if affine.matrix2.x_axis.length_squared() > DET_EPSILON && affine.matrix2.y_axis.length_squared() > DET_EPSILON {
        let reflected_offset = if affine.matrix2.determinant() < 0.0 { PI } else { 0.0 };
        delta_angle(
            affine.matrix2.x_axis.to_angle() + FRAC_PI_2 + reflected_offset,
            affine.matrix2.y_axis.to_angle(),
        )
    } else {
        0.0
    }
}

pub(super) fn world_point_to_bone_parent_local(
    skeleton: &Skeleton2D,
    pose: &SkeletonPose2D,
    bone_index: u16,
    world_pos: Vec2,
) -> Option<Vec2> {
    let bone = skeleton.bones().get(usize::from(bone_index))?;
    match bone.parent {
        None => {
            let flip = Vec2::new(
                if pose.flip_x() { -1.0 } else { 1.0 },
                if pose.flip_y() { -1.0 } else { 1.0 },
            );
            Some(flip * world_pos)
        }
        Some(parent_idx) => {
            let parent_affine = pose.bone_world_affine(parent_idx)?;
            if parent_affine.matrix2.determinant().abs() <= DET_EPSILON {
                return None;
            }
            Some(parent_affine.inverse().transform_point2(world_pos))
        }
    }
}

pub(super) fn world_angle_to_bone_local(
    skeleton: &Skeleton2D,
    pose: &SkeletonPose2D,
    bone_index: u16,
    local: &BonePose2D,
    desired_world_angle: f32,
) -> Option<f32> {
    let p_eff = effective_parent_affine(skeleton, pose, bone_index)?;
    if p_eff.matrix2.determinant().abs() <= DET_EPSILON {
        return None;
    }
    let dir_local = p_eff.matrix2.inverse() * Vec2::from_angle(desired_world_angle);
    if dir_local.length_squared() <= DET_EPSILON {
        return None;
    }
    let sign_x = if local.trs.scale.x < 0.0 { -1.0 } else { 1.0 };
    Some((dir_local * sign_x).to_angle() - local.shear.x)
}
