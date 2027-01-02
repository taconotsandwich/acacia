//! Deformable `Spline2D` path constraint and caller-stepped spring-pendulum
//! bone physics constraint solvers.

use acacia_core::acacia_math::delta_angle;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_spline::{Spline2D, SplinePoint2D, SplineTangentMode};
use glam::Vec2;
use serde::{Deserialize, Serialize};

use super::{
    DET_EPSILON, EPSILON, PathConstraintOverride2D, PhysicsConstraintOverride2D, affine_x_angle,
    effective_parent_affine, refresh_bone_and_ancestors, world_angle_to_bone_local, world_point_to_bone_parent_local,
};
use crate::skeleton::asset::Skeleton2D;
use crate::skeleton::attachment::{PathAttachment2D, ResolvedAttachment2D, VertexVertices2D};
use crate::skeleton::pose::SkeletonPose2D;
use crate::skeleton::skin::{RuntimeSkinData2D, Skin2D};
use crate::skeleton::types::{
    PathConstraintData2D, PathPositionMode, PathRotateMode, PathSpacingMode, PhysicsConstraintData2D,
};

/// Optional FFD vertex-offset lookup callback for `(slot_index, attachment_name)`.
pub type FfdLookup2D<'a> = dyn Fn(u16, &str) -> Option<&'a [Vec2]> + 'a;

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct SpringChannel {
    offset: f32,
    velocity: f32,
}

impl SpringChannel {
    fn reset(&mut self) {
        self.offset = 0.0;
        self.velocity = 0.0;
    }

    fn step(&mut self, impulse: f32, external_accel: f32, strength: f32, damping: f32, limit: f32, dt: f32) {
        if !self.offset.is_finite() || !self.velocity.is_finite() {
            self.reset();
        }
        let gamma = damping.max(0.0) * 10.0;
        let decay = (-gamma * dt).exp();
        let dt_eff = if gamma > 1e-5 { (1.0 - decay) / gamma } else { dt };
        let impulse_scale = if dt > EPSILON { dt_eff / dt } else { 1.0 };

        let accel = external_accel - strength * self.offset;
        let next_vel = self.velocity * decay + impulse * impulse_scale + accel * dt_eff;
        let next_off = self.offset + 0.5 * (self.velocity + next_vel) * dt;

        if !next_off.is_finite() || !next_vel.is_finite() {
            self.reset();
            return;
        }

        self.offset = next_off;
        self.velocity = next_vel;
        if limit > 0.0 {
            if self.offset > limit {
                self.offset = limit;
                self.velocity = self.velocity.min(0.0);
            } else if self.offset < -limit {
                self.offset = -limit;
                self.velocity = self.velocity.max(0.0);
            }
        }
    }
}

/// Per-instance simulation state for one [`PhysicsConstraintData2D`]. Holds no
/// clock or fixed-step constant; one call with positive `delta_seconds`
/// advances one step of `delta_seconds`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicsConstraintState2D {
    tx: SpringChannel,
    ty: SpringChannel,
    rotate: SpringChannel,
    scale_x: SpringChannel,
    shear_x: SpringChannel,
    prev_world_origin: Option<Vec2>,
    prev_world_angle: Option<f32>,
}

impl PhysicsConstraintState2D {
    pub fn reset(&mut self) {
        self.tx.reset();
        self.ty.reset();
        self.rotate.reset();
        self.scale_x.reset();
        self.shear_x.reset();
        self.prev_world_origin = None;
        self.prev_world_angle = None;
    }

    pub fn translate(&mut self, delta: Vec2) {
        if !delta.is_finite() {
            return;
        }
        if let Some(prev) = &mut self.prev_world_origin {
            *prev -= delta;
        }
    }

    pub fn rotate(&mut self, origin: Vec2, radians: f32) {
        if !origin.is_finite() || !radians.is_finite() {
            return;
        }
        let (sin_a, cos_a) = (-radians).sin_cos();
        if let Some(prev) = &mut self.prev_world_origin {
            let rel = *prev - origin;
            *prev = origin + Vec2::new(rel.x * cos_a - rel.y * sin_a, rel.x * sin_a + rel.y * cos_a);
        }
        if let Some(prev_angle) = &mut self.prev_world_angle {
            *prev_angle -= radians;
        }
    }

    pub fn translation_offset(&self) -> Vec2 {
        Vec2::new(self.tx.offset, self.ty.offset)
    }

    pub fn rotation_offset(&self) -> f32 {
        self.rotate.offset
    }

    pub fn scale_x_offset(&self) -> f32 {
        self.scale_x.offset
    }

    pub fn shear_x_offset(&self) -> f32 {
        self.shear_x.offset
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PathBoneSample2D {
    bone: u16,
    bone_len: f32,
    pt: Vec2,
    next_pt: Vec2,
    tangent_angle: f32,
}

/// Solves a deformable [`PathConstraintData2D`] by constructing an
/// [`acacia_spline::Spline2D`] from the target slot's deformed [`PathAttachment2D`]
/// knots and sampling arc-length or parametric positions and tangents.
#[allow(clippy::too_many_arguments)]
pub fn solve_path_constraint_2d<'a>(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    data: &PathConstraintData2D,
    ov: PathConstraintOverride2D,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    ffd_lookup: Option<&'a FfdLookup2D<'a>>,
    scratch_vertices: &mut Vec<Vec2>,
) {
    let mut bone_lengths = Vec::new();
    let mut path_samples = Vec::new();
    let mut chain_scratch = Vec::new();
    let mut solved_bone_mask = Vec::new();
    solve_path_constraint_with_scratch(
        skeleton,
        pose,
        data,
        ov,
        skin,
        runtime_skin,
        ffd_lookup,
        scratch_vertices,
        &mut bone_lengths,
        &mut path_samples,
        &mut chain_scratch,
        &mut solved_bone_mask,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn solve_path_constraint_with_scratch<'a>(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    data: &PathConstraintData2D,
    ov: PathConstraintOverride2D,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    ffd_lookup: Option<&'a FfdLookup2D<'a>>,
    scratch_vertices: &mut Vec<Vec2>,
    bone_lengths_scratch: &mut Vec<f32>,
    path_samples_scratch: &mut Vec<PathBoneSample2D>,
    chain_scratch: &mut Vec<u16>,
    solved_bone_mask: &mut Vec<bool>,
) {
    if ov.mix_x.abs() <= EPSILON && ov.mix_y.abs() <= EPSILON && ov.mix_rotate.abs() <= EPSILON {
        return;
    }
    let Some(slot_data) = skeleton.slots().get(usize::from(data.target_slot)) else {
        return;
    };
    let Some(att_name) = pose.slot(data.target_slot).and_then(|s| s.attachment.as_deref()) else {
        return;
    };
    let ffd = ffd_lookup.and_then(|f| f(data.target_slot, att_name));
    let Some(ResolvedAttachment2D::Path(path_att)) =
        pose.resolve_slot_attachment(skeleton, data.target_slot, skin, runtime_skin)
    else {
        return;
    };

    match &path_att.vertices {
        VertexVertices2D::Local(_) => pose.ensure_bone_chain_evaluated(skeleton, slot_data.bone, chain_scratch),
        VertexVertices2D::Weighted { influences, .. } => {
            for v in 0..influences.vertex_count() {
                if let Some(slice) = influences.vertex(v) {
                    for inf in slice {
                        pose.ensure_bone_chain_evaluated(skeleton, inf.joint, chain_scratch);
                    }
                }
            }
        }
    }
    if !pose.deform_vertices(slot_data.bone, &path_att.vertices, ffd, scratch_vertices) {
        return;
    }
    let Some(spline) = build_spline_from_path_vertices(path_att, scratch_vertices) else {
        return;
    };

    let total_length = spline.length();
    if total_length <= EPSILON {
        return;
    }

    let start_distance = match data.position_mode {
        PathPositionMode::Fixed => ov.position,
        PathPositionMode::Percent => ov.position * total_length,
    };

    bone_lengths_scratch.clear();
    bone_lengths_scratch.reserve(data.bones.len());
    for &b in &data.bones {
        let base = skeleton.bones()[usize::from(b)].length.max(0.0);
        let sx = pose.bone_local_pose(b).map_or(1.0, |p| p.trs.scale.x.abs());
        bone_lengths_scratch.push(base * sx);
    }

    let proportional_scale = if data.spacing_mode == PathSpacingMode::Proportional {
        let sum: f32 = bone_lengths_scratch.iter().sum();
        if sum > EPSILON { total_length / sum } else { 1.0 }
    } else {
        1.0
    };

    let sample_at_dist = |dist: f32| -> (Vec2, f32) {
        if path_att.constant_speed {
            (
                spline.position_at_distance(dist).to_glam(),
                spline.rotation_at_distance(dist),
            )
        } else {
            let frac = dist / total_length;
            (spline.position_at(frac).to_glam(), spline.rotation_at(frac))
        }
    };

    path_samples_scratch.clear();
    path_samples_scratch.reserve(data.bones.len());
    let mut cursor_dist = start_distance;
    for (idx, &bone) in data.bones.iter().enumerate() {
        let bone_len = bone_lengths_scratch[idx];
        let step = match data.spacing_mode {
            PathSpacingMode::Length => bone_len + ov.spacing,
            PathSpacingMode::Fixed => ov.spacing,
            PathSpacingMode::Percent => ov.spacing * total_length,
            PathSpacingMode::Proportional => bone_len * proportional_scale * ov.spacing.max(1.0),
        };
        if pose.is_bone_active(bone) {
            let (pt, tangent_angle) = sample_at_dist(cursor_dist);
            let next_dist = cursor_dist + step.max(EPSILON);
            let (next_pt, _) = sample_at_dist(next_dist);
            path_samples_scratch.push(PathBoneSample2D {
                bone,
                bone_len,
                pt,
                next_pt,
                tangent_angle,
            });
        }
        cursor_dist += step;
    }

    path_samples_scratch.sort_unstable_by_key(|s| s.bone);

    solved_bone_mask.clear();
    solved_bone_mask.resize(skeleton.bones().len(), false);
    let mut solved_any = false;
    for &sample in path_samples_scratch.iter() {
        let bone = sample.bone;
        if solved_any {
            refresh_bone_and_ancestors(skeleton, pose, bone, chain_scratch, solved_bone_mask);
        }
        let (Some(mut local), Some(cur_world)) = (pose.bone_local_pose(bone), pose.bone_world_affine(bone)) else {
            continue;
        };

        let target_world_pos = Vec2::new(
            cur_world.translation.x + (sample.pt.x - cur_world.translation.x) * ov.mix_x,
            cur_world.translation.y + (sample.pt.y - cur_world.translation.y) * ov.mix_y,
        );
        if (ov.mix_x.abs() > EPSILON || ov.mix_y.abs() > EPSILON)
            && let Some(local_pos) = world_point_to_bone_parent_local(skeleton, pose, bone, target_world_pos)
        {
            local.trs.position = local_pos.to_script();
        }

        let chord = sample.next_pt - sample.pt;
        let raw_angle = match data.rotate_mode {
            PathRotateMode::Tangent => sample.tangent_angle,
            PathRotateMode::Chain | PathRotateMode::ChainScale => {
                if chord.length_squared() > DET_EPSILON {
                    chord.to_angle()
                } else {
                    sample.tangent_angle
                }
            }
        } + data.offset_rotation;

        if ov.mix_rotate.abs() > EPSILON {
            let cur_rot = affine_x_angle(cur_world);
            let desired_rot = cur_rot + delta_angle(cur_rot, raw_angle) * ov.mix_rotate;
            if let Some(new_local_rot) = world_angle_to_bone_local(skeleton, pose, bone, &local, desired_rot) {
                local.trs.rotation = new_local_rot;
            }
        }

        if data.rotate_mode == PathRotateMode::ChainScale && sample.bone_len > EPSILON {
            let chord_len = chord.length();
            if chord_len > EPSILON {
                let parent_sx = effective_parent_affine(skeleton, pose, bone)
                    .map_or(1.0, |p| p.matrix2.x_axis.length().max(EPSILON));
                let desired_local_sx =
                    chord_len / (skeleton.bones()[usize::from(bone)].length.max(EPSILON) * parent_sx);
                let cur_sx = local.trs.scale.x.abs().max(EPSILON);
                let factor = 1.0 + (desired_local_sx / cur_sx - 1.0) * ov.mix_rotate.clamp(0.0, 1.0);
                local.trs.scale.x *= factor;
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

fn build_spline_from_path_vertices(path_att: &PathAttachment2D, vertices: &[Vec2]) -> Option<Spline2D> {
    if vertices.len() < 6 || !vertices.len().is_multiple_of(3) {
        return None;
    }
    let knot_count = vertices.len() / 3;
    let mut points = Vec::with_capacity(knot_count);
    for k in 0..knot_count {
        let in_handle = vertices[k * 3];
        let pos = vertices[k * 3 + 1];
        let out_handle = vertices[k * 3 + 2];
        points.push(
            SplinePoint2D::new(pos.to_script())
                .with_in_tangent((in_handle - pos).to_script())
                .with_out_tangent((out_handle - pos).to_script())
                .with_mode(SplineTangentMode::Broken),
        );
    }
    Spline2D::default()
        .with_points(points)
        .ok()
        .map(|s| s.with_closed(path_att.closed))
}

/// Solves one step of a spring-pendulum [`PhysicsConstraintData2D`] over the
/// caller's `delta_seconds` (holding no internal clock or fixed-step constant).
pub fn solve_physics_constraint_2d(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    data: &PhysicsConstraintData2D,
    ov: PhysicsConstraintOverride2D,
    state: &mut PhysicsConstraintState2D,
    delta_seconds: f32,
) {
    let bone = data.bone;
    if !pose.is_bone_active(bone) {
        return;
    }
    let (Some(orig_local), Some(cur_world)) = (pose.bone_local_pose(bone), pose.bone_world_affine(bone)) else {
        return;
    };
    let mut local = orig_local;

    let world_origin = cur_world.translation;
    let world_angle = affine_x_angle(cur_world);

    if delta_seconds.is_finite() && delta_seconds > 0.0 {
        let prev_origin = state.prev_world_origin.unwrap_or(world_origin);
        let prev_angle = state.prev_world_angle.unwrap_or(world_angle);
        state.prev_world_origin = Some(world_origin);
        state.prev_world_angle = Some(world_angle);

        let dt = delta_seconds;
        let world_delta = world_origin - prev_origin;
        let angle_delta = delta_angle(prev_angle, world_angle);
        let mass_inv = ov.mass_inverse.max(0.0);
        let (sin_a, cos_a) = world_angle.sin_cos();

        let wind_x = if data.wind_global && !data.tx_global {
            ov.wind * cos_a
        } else {
            ov.wind
        };
        let grav_y = if data.gravity_global && !data.ty_global {
            ov.gravity * cos_a
        } else {
            ov.gravity
        };
        let pendulum_torque = (if data.wind_global { -ov.wind * sin_a } else { ov.wind }
            + if data.gravity_global {
                ov.gravity * cos_a
            } else {
                ov.gravity
            })
            * mass_inv;

        if data.x > EPSILON {
            let dx = if data.tx_global {
                world_delta.x
            } else {
                world_delta.x * cos_a + world_delta.y * sin_a
            };
            state.tx.step(
                -dx * ov.inertia,
                wind_x * mass_inv,
                ov.strength,
                ov.damping,
                data.limit,
                dt,
            );
        }
        if data.y > EPSILON {
            let dy = if data.ty_global {
                world_delta.y
            } else {
                -world_delta.x * sin_a + world_delta.y * cos_a
            };
            state.ty.step(
                -dy * ov.inertia,
                grav_y * mass_inv,
                ov.strength,
                ov.damping,
                data.limit,
                dt,
            );
        }
        if data.rotate > EPSILON {
            let lateral = (-world_delta.x * sin_a + world_delta.y * cos_a) * 0.02;
            state.rotate.step(
                -(angle_delta + lateral) * ov.inertia,
                pendulum_torque * 0.05,
                ov.strength,
                ov.damping,
                data.limit,
                dt,
            );
        }
        if data.scale_x > EPSILON {
            let axial = (world_delta.x * cos_a + world_delta.y * sin_a) * 0.02;
            state
                .scale_x
                .step(-axial * ov.inertia, 0.0, ov.strength, ov.damping, data.limit, dt);
        }
        if data.shear_x > EPSILON {
            state.shear_x.step(
                -angle_delta * ov.inertia,
                pendulum_torque * 0.02,
                ov.strength,
                ov.damping,
                data.limit,
                dt,
            );
        }
    } else {
        state.prev_world_origin.get_or_insert(world_origin);
        state.prev_world_angle.get_or_insert(world_angle);
    }

    let raw_mix = if data.mix_global { data.mix } else { ov.mix };
    let mix = raw_mix.clamp(0.0, 1.0);
    if mix <= EPSILON {
        return;
    }

    if data.x > EPSILON || data.y > EPSILON {
        let offset = Vec2::new(state.tx.offset * data.x * mix, state.ty.offset * data.y * mix);
        if data.tx_global || data.ty_global {
            let desired_world = Vec2::new(
                world_origin.x + if data.tx_global { offset.x } else { 0.0 },
                world_origin.y + if data.ty_global { offset.y } else { 0.0 },
            );
            if let Some(new_pos) = world_point_to_bone_parent_local(skeleton, pose, bone, desired_world) {
                local.trs.position = new_pos.to_script();
            }
            if !data.tx_global {
                local.trs.position.x += offset.x;
            }
            if !data.ty_global {
                local.trs.position.y += offset.y;
            }
        } else {
            local.trs.position += offset.to_script();
        }
    }

    if data.rotate > EPSILON {
        let rot_off = state.rotate.offset * data.rotate * mix;
        if data.rotate_global {
            if let Some(new_rot) = world_angle_to_bone_local(skeleton, pose, bone, &local, world_angle + rot_off) {
                local.trs.rotation = new_rot;
            }
        } else {
            local.trs.rotation += rot_off;
        }
    }

    let p_eff = effective_parent_affine(skeleton, pose, bone);
    if data.scale_x > EPSILON {
        let parent_sx = if data.scale_x_global {
            p_eff.map_or(1.0, |p| p.matrix2.x_axis.length().max(0.01))
        } else {
            1.0
        };
        let stretch = (state.scale_x.offset * data.scale_x * mix) / parent_sx;
        local.trs.scale.x *= (1.0 + stretch).max(0.01);
    }
    if data.shear_x > EPSILON {
        let reflect_sign = if data.shear_x_global && p_eff.is_some_and(|p| p.matrix2.determinant() < 0.0) {
            -1.0
        } else {
            1.0
        };
        local.shear.x += state.shear_x.offset * data.shear_x * mix * reflect_sign;
    }

    pose.set_bone_local_pose(bone, local);
    pose.evaluate_single_bone(skeleton, bone);
}
