//! 2D skeletal pose slot buffers and blending/additive math for
//! [`super::AnimationGraph2D`] evaluation.

use std::collections::HashSet;

use acacia_animation_core::{BoneMask, LoopMode};
use acacia_core::acacia_math::delta_angle;
use acacia_core::{Color, NodePose2D};

use crate::skeleton::{
    BonePose2D, IKConstraintOverride2D, PathConstraintOverride2D, PhysicsConstraintOverride2D, RuntimeSkinData2D,
    Skeleton2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D, TransformConstraintOverride2D,
};
use crate::tracks::blend::{TimelineApplyParams, apply_clip_timelines};
use crate::tracks::{AnimationClip2D, DeformState2D, PropertyId2D, TrackMixBlend};

/// One intermediate 2D pose slot in a graph evaluation arena: local bones +
/// slots, FFD vertex offsets, and constraint parameter overrides.
#[derive(Debug, Clone)]
pub struct PoseSlot2D {
    pub pose: SkeletonPose2D,
    pub deform: DeformState2D,
    pub constraints: SkeletonConstraintState2D,
}

impl PoseSlot2D {
    pub fn from_rest_pose(
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
    ) -> Self {
        let mut pose = SkeletonPose2D::new(skeleton);
        pose.refresh_skin_activity(skeleton, skin, runtime_skin);
        Self {
            pose,
            deform: DeformState2D::new(),
            constraints: SkeletonConstraintState2D::new(skeleton),
        }
    }

    pub fn reset_to_rest(
        &mut self,
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
    ) {
        self.pose.reset_to_setup_pose(skeleton);
        self.pose.refresh_skin_activity(skeleton, skin, runtime_skin);
        self.deform.reset();
        self.constraints.reset_overrides();
    }

    pub(crate) fn matches_skeleton_shape(&self, skeleton: &Skeleton2D) -> bool {
        self.pose.bone_count() == skeleton.bones().len()
            && self.pose.slot_count() == skeleton.slots().len()
            && self.constraints.ik_overrides.len() == skeleton.ik_constraints().len()
            && self.constraints.transform_overrides.len() == skeleton.transform_constraints().len()
            && self.constraints.path_overrides.len() == skeleton.path_constraints().len()
            && self.constraints.physics_overrides.len() == skeleton.physics_constraints().len()
    }

    pub(crate) fn copy_from(&mut self, other: &Self) {
        self.pose.copy_from(&other.pose);
        self.deform.copy_from(&other.deform);
        self.constraints
            .ik_overrides
            .clone_from(&other.constraints.ik_overrides);
        self.constraints
            .transform_overrides
            .clone_from(&other.constraints.transform_overrides);
        self.constraints
            .path_overrides
            .clone_from(&other.constraints.path_overrides);
        self.constraints
            .physics_overrides
            .clone_from(&other.constraints.physics_overrides);
    }
}

/// Reusable arena of `u8`-indexed [`PoseSlot2D`] buffers for graph evaluation.
#[derive(Debug, Clone, Default)]
pub struct PoseArena2D {
    pub(crate) slots: Vec<PoseSlot2D>,
    pub(crate) scratch_slots: Vec<PoseSlot2D>,
    pub(crate) scratch_weights: Vec<f32>,
    pub(crate) touched_scratch: HashSet<PropertyId2D>,
}

impl PoseArena2D {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn new(
        count: usize,
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
    ) -> Self {
        let mut arena = Self::default();
        arena.prepare(count, skeleton, skin, runtime_skin);
        arena
    }

    pub(crate) fn clear(&mut self) {
        self.slots.clear();
        self.scratch_slots.clear();
        self.scratch_weights.clear();
        self.touched_scratch.clear();
    }

    pub(crate) fn prepare(
        &mut self,
        count: usize,
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
    ) {
        let needed = count.max(1);
        let shape_matches = self.slots.first().is_some_and(|s| s.matches_skeleton_shape(skeleton));
        if !shape_matches {
            self.slots.clear();
            self.scratch_slots.clear();
        }
        for slot in self.slots.iter_mut().take(needed) {
            slot.reset_to_rest(skeleton, skin, runtime_skin);
        }
        while self.slots.len() < needed {
            self.slots
                .push(PoseSlot2D::from_rest_pose(skeleton, skin, runtime_skin));
        }
    }

    pub(crate) fn ensure_scratch_slots(
        &mut self,
        count: usize,
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
    ) {
        let shape_matches = self
            .scratch_slots
            .first()
            .is_some_and(|s| s.matches_skeleton_shape(skeleton));
        if !shape_matches {
            self.scratch_slots.clear();
        }
        while self.scratch_slots.len() < count {
            self.scratch_slots
                .push(PoseSlot2D::from_rest_pose(skeleton, skin, runtime_skin));
        }
    }

    pub fn slot(&self, idx: u8) -> &PoseSlot2D {
        &self.slots[usize::from(idx)]
    }

    pub fn slot_mut(&mut self, idx: u8) -> &mut PoseSlot2D {
        &mut self.slots[usize::from(idx)]
    }

    pub(crate) fn slot_and_touched_mut(&mut self, idx: u8) -> (&mut PoseSlot2D, &mut HashSet<PropertyId2D>) {
        (&mut self.slots[usize::from(idx)], &mut self.touched_scratch)
    }

    pub fn copy_slot(&mut self, src: u8, dst: u8) {
        let s = usize::from(src);
        let d = usize::from(dst);
        if s == d {
            return;
        }
        if s < d {
            let (left, right) = self.slots.split_at_mut(d);
            right[0].copy_from(&left[s]);
        } else {
            let (left, right) = self.slots.split_at_mut(s);
            left[d].copy_from(&right[0]);
        }
    }
}

/// Wraps a raw clip cursor according to `loop_mode` into `[0, duration]`.
pub fn wrap_clip_time_2d(raw: f32, duration: f32, loop_mode: LoopMode) -> f32 {
    if !raw.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return 0.0;
    }
    match loop_mode {
        LoopMode::Once => raw.clamp(0.0, duration),
        LoopMode::Loop => raw.rem_euclid(duration),
        LoopMode::PingPong => {
            let cycle = 2.0 * duration;
            let pos = raw.rem_euclid(cycle);
            if pos <= duration { pos } else { cycle - pos }
        }
    }
}

/// Samples `clip` at `(prev_raw_cursor, raw_cursor)` onto a clean rest-pose `out`.
#[allow(clippy::too_many_arguments)]
pub fn sample_clip_2d(
    skeleton: &Skeleton2D,
    clip: &AnimationClip2D,
    prev_raw_cursor: f32,
    raw_cursor: f32,
    loop_mode: LoopMode,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    out: &mut PoseSlot2D,
) {
    let mut touched = HashSet::new();
    sample_clip_2d_with_scratch(
        skeleton,
        clip,
        prev_raw_cursor,
        raw_cursor,
        loop_mode,
        skin,
        runtime_skin,
        &mut touched,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sample_clip_2d_with_scratch(
    skeleton: &Skeleton2D,
    clip: &AnimationClip2D,
    prev_raw_cursor: f32,
    raw_cursor: f32,
    loop_mode: LoopMode,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    touched: &mut HashSet<PropertyId2D>,
    out: &mut PoseSlot2D,
) {
    out.reset_to_rest(skeleton, skin, runtime_skin);
    touched.clear();
    let time = wrap_clip_time_2d(raw_cursor, clip.duration(), loop_mode);
    let params = TimelineApplyParams {
        time,
        prev_raw_cursor,
        raw_cursor,
        cursor_moved: (raw_cursor - prev_raw_cursor).abs() > 1e-6,
        loop_mode,
        requested_blend: TrackMixBlend::Setup,
        full_alpha: 1.0,
        unkeyed_alpha: 1.0,
        incoming_properties: None,
        shortest_rotation: true,
        bone_mask: None,
        allow_attachment: true,
        allow_draw_order: true,
        active_skin: skin,
        runtime_skin,
    };
    apply_clip_timelines(
        skeleton,
        clip,
        &mut out.pose,
        &mut out.deform,
        &mut out.constraints,
        touched,
        &params,
    );
}

fn mask_bone_weight(mask: Option<&BoneMask>, bone: u16) -> f32 {
    mask.and_then(|m| m.weights().get(usize::from(bone)).copied())
        .unwrap_or(1.0)
        .clamp(0.0, 1.0)
}

fn mask_slot_weight(skeleton: &Skeleton2D, mask: Option<&BoneMask>, slot: u16) -> f32 {
    let Some(slot_data) = skeleton.slots().get(usize::from(slot)) else {
        return 0.0;
    };
    mask_bone_weight(mask, slot_data.bone)
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    acacia_core::engine::color(
        (a.r() + (b.r() - a.r()) * t).clamp(0.0, 1.0),
        (a.g() + (b.g() - a.g()) * t).clamp(0.0, 1.0),
        (a.b() + (b.b() - a.b()) * t).clamp(0.0, 1.0),
        (a.a() + (b.a() - a.a()) * t).clamp(0.0, 1.0),
    )
}

/// Blends `a` toward `b` by `alpha`, filtered per-bone/slot by `mask`, into `out`.
pub fn blend_pose_slots(
    skeleton: &Skeleton2D,
    a: &PoseSlot2D,
    b: &PoseSlot2D,
    alpha: f32,
    mask: Option<&BoneMask>,
    out: &mut PoseSlot2D,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    let bone_count = skeleton.bones().len().min(a.pose.bone_count()).min(b.pose.bone_count());
    for i in 0..bone_count {
        let bone = i as u16;
        let w = alpha * mask_bone_weight(mask, bone);
        let pa = a.pose.bone_local_pose(bone).unwrap_or_default();
        let pb = b.pose.bone_local_pose(bone).unwrap_or_default();
        let blended = if w <= 0.0 {
            pa
        } else if w >= 1.0 {
            pb
        } else {
            let dr = delta_angle(pa.trs.rotation, pb.trs.rotation);
            BonePose2D::new(
                NodePose2D::new(
                    pa.trs.position.lerp(pb.trs.position, w),
                    pa.trs.rotation + dr * w,
                    pa.trs.scale.lerp(pb.trs.scale, w),
                ),
                pa.shear.lerp(pb.shear, w),
            )
        };
        out.pose.set_bone_local_pose(bone, blended);
        let inherit = if w >= 0.5 {
            b.pose.bone_inherit_mode(bone)
        } else {
            a.pose.bone_inherit_mode(bone)
        };
        if let Some(mode) = inherit {
            out.pose.set_bone_inherit_mode(bone, mode);
        }
    }

    let slot_count = skeleton.slots().len().min(a.pose.slot_count()).min(b.pose.slot_count());
    for i in 0..slot_count {
        let slot_idx = i as u16;
        let w = alpha * mask_slot_weight(skeleton, mask, slot_idx);
        let sa = &a.pose.slots()[i];
        let sb = &b.pose.slots()[i];
        let Some(dst) = out.pose.slot_mut(slot_idx) else {
            continue;
        };
        dst.color = lerp_color(sa.color, sb.color, w);
        dst.dark_color = match (sa.dark_color, sb.dark_color) {
            (Some(da), Some(db)) => Some(lerp_color(da, db, w)),
            (Some(da), None) if w < 0.5 => Some(da),
            (None, Some(db)) if w >= 0.5 => Some(db),
            _ => None,
        };
        if w >= 0.5 {
            dst.attachment.clone_from(&sb.attachment);
            dst.sequence_index = sb.sequence_index;
        } else {
            dst.attachment.clone_from(&sa.attachment);
            dst.sequence_index = sa.sequence_index;
        }
    }
    if alpha >= 0.5 && mask.is_none() {
        out.pose.set_draw_order(b.pose.draw_order());
    } else {
        out.pose.set_draw_order(a.pose.draw_order());
    }

    // Blend FFD deform buffers across all active (slot, attachment) pairs.
    out.deform.reset();
    a.deform.for_each_active(|slot, att, offsets_a| {
        let w = alpha * mask_slot_weight(skeleton, mask, slot);
        let offsets_b = b.deform.offsets(slot, att);
        let (buf, _) = out.deform.buffer_and_scratch_mut(slot, att, offsets_a.len());
        for (i, dst) in buf.iter_mut().enumerate() {
            let va = offsets_a[i];
            let vb = offsets_b.and_then(|s| s.get(i).copied()).unwrap_or_default();
            *dst = va.lerp(vb, w);
        }
    });
    b.deform.for_each_active(|slot, att, offsets_b| {
        if a.deform.offsets(slot, att).is_some() {
            return;
        }
        let w = alpha * mask_slot_weight(skeleton, mask, slot);
        if w <= 0.0 {
            return;
        }
        let (buf, _) = out.deform.buffer_and_scratch_mut(slot, att, offsets_b.len());
        for (i, dst) in buf.iter_mut().enumerate() {
            *dst = offsets_b[i] * w;
        }
    });

    blend_constraint_overrides(skeleton, &a.constraints, &b.constraints, alpha, &mut out.constraints);
}

fn blend_constraint_overrides(
    skeleton: &Skeleton2D,
    a: &SkeletonConstraintState2D,
    b: &SkeletonConstraintState2D,
    alpha: f32,
    out: &mut SkeletonConstraintState2D,
) {
    out.reset_overrides();
    for (i, data) in skeleton.ik_constraints().iter().enumerate() {
        match (
            a.ik_overrides.get(i).copied().flatten(),
            b.ik_overrides.get(i).copied().flatten(),
        ) {
            (None, None) => {}
            (oa, ob) => {
                let va = oa.unwrap_or_else(|| IKConstraintOverride2D::from_data(data));
                let vb = ob.unwrap_or_else(|| IKConstraintOverride2D::from_data(data));
                out.ik_overrides[i] = Some(IKConstraintOverride2D {
                    mix: va.mix + (vb.mix - va.mix) * alpha,
                    softness: va.softness + (vb.softness - va.softness) * alpha,
                    bend_direction: if alpha >= 0.5 {
                        vb.bend_direction
                    } else {
                        va.bend_direction
                    },
                    compress: if alpha >= 0.5 { vb.compress } else { va.compress },
                    stretch: if alpha >= 0.5 { vb.stretch } else { va.stretch },
                });
            }
        }
    }
    for (i, data) in skeleton.transform_constraints().iter().enumerate() {
        match (
            a.transform_overrides.get(i).copied().flatten(),
            b.transform_overrides.get(i).copied().flatten(),
        ) {
            (None, None) => {}
            (oa, ob) => {
                let va = oa.unwrap_or_else(|| TransformConstraintOverride2D::from_data(data));
                let vb = ob.unwrap_or_else(|| TransformConstraintOverride2D::from_data(data));
                out.transform_overrides[i] = Some(TransformConstraintOverride2D {
                    mix_rotate: va.mix_rotate + (vb.mix_rotate - va.mix_rotate) * alpha,
                    mix_x: va.mix_x + (vb.mix_x - va.mix_x) * alpha,
                    mix_y: va.mix_y + (vb.mix_y - va.mix_y) * alpha,
                    mix_scale_x: va.mix_scale_x + (vb.mix_scale_x - va.mix_scale_x) * alpha,
                    mix_scale_y: va.mix_scale_y + (vb.mix_scale_y - va.mix_scale_y) * alpha,
                    mix_shear_y: va.mix_shear_y + (vb.mix_shear_y - va.mix_shear_y) * alpha,
                });
            }
        }
    }
    for (i, data) in skeleton.path_constraints().iter().enumerate() {
        match (
            a.path_overrides.get(i).copied().flatten(),
            b.path_overrides.get(i).copied().flatten(),
        ) {
            (None, None) => {}
            (oa, ob) => {
                let va = oa.unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
                let vb = ob.unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
                out.path_overrides[i] = Some(PathConstraintOverride2D {
                    position: va.position + (vb.position - va.position) * alpha,
                    spacing: va.spacing + (vb.spacing - va.spacing) * alpha,
                    mix_rotate: va.mix_rotate + (vb.mix_rotate - va.mix_rotate) * alpha,
                    mix_x: va.mix_x + (vb.mix_x - va.mix_x) * alpha,
                    mix_y: va.mix_y + (vb.mix_y - va.mix_y) * alpha,
                });
            }
        }
    }
    for (i, data) in skeleton.physics_constraints().iter().enumerate() {
        match (
            a.physics_overrides.get(i).copied().flatten(),
            b.physics_overrides.get(i).copied().flatten(),
        ) {
            (None, None) => {}
            (oa, ob) => {
                let va = oa.unwrap_or_else(|| PhysicsConstraintOverride2D::from_data(data));
                let vb = ob.unwrap_or_else(|| PhysicsConstraintOverride2D::from_data(data));
                let mass_inverse = if (va.mass_inverse - vb.mass_inverse).abs() <= f32::EPSILON {
                    va.mass_inverse
                } else {
                    let mass_a = if va.mass_inverse > 1e-6 {
                        1.0 / va.mass_inverse
                    } else {
                        0.0
                    };
                    let mass_b = if vb.mass_inverse > 1e-6 {
                        1.0 / vb.mass_inverse
                    } else {
                        0.0
                    };
                    let blended_mass = mass_a + (mass_b - mass_a) * alpha;
                    if blended_mass > 1e-6 { 1.0 / blended_mass } else { 0.0 }
                };
                out.physics_overrides[i] = Some(PhysicsConstraintOverride2D {
                    inertia: va.inertia + (vb.inertia - va.inertia) * alpha,
                    strength: va.strength + (vb.strength - va.strength) * alpha,
                    damping: va.damping + (vb.damping - va.damping) * alpha,
                    mass_inverse,
                    wind: va.wind + (vb.wind - va.wind) * alpha,
                    gravity: va.gravity + (vb.gravity - va.gravity) * alpha,
                    mix: va.mix + (vb.mix - va.mix) * alpha,
                });
            }
        }
    }
}

/// Applies `additive` as an additive delta over `skeleton`'s setup pose onto `base`,
/// scaled by `alpha` and optional `mask`.
pub fn additive_pose_slots(
    skeleton: &Skeleton2D,
    base: &PoseSlot2D,
    additive: &PoseSlot2D,
    alpha: f32,
    mask: Option<&BoneMask>,
    out: &mut PoseSlot2D,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    out.copy_from(base);
    if alpha <= 0.0 {
        return;
    }

    let bone_count = skeleton
        .bones()
        .len()
        .min(base.pose.bone_count())
        .min(additive.pose.bone_count());
    for i in 0..bone_count {
        let bone = i as u16;
        let w = alpha * mask_bone_weight(mask, bone);
        if w <= 0.0 {
            continue;
        }
        let setup = skeleton.bones()[i].setup;
        let pb = base.pose.bone_local_pose(bone).unwrap_or_default();
        let pa = additive.pose.bone_local_pose(bone).unwrap_or_default();
        let d_pos = pa.trs.position - setup.trs.position;
        let d_rot = delta_angle(setup.trs.rotation, pa.trs.rotation);
        let d_scale = pa.trs.scale - setup.trs.scale;
        let d_shear = pa.shear - setup.shear;
        let combined = BonePose2D::new(
            NodePose2D::new(
                pb.trs.position + d_pos * w,
                pb.trs.rotation + d_rot * w,
                pb.trs.scale + d_scale * w,
            ),
            pb.shear + d_shear * w,
        );
        out.pose.set_bone_local_pose(bone, combined);
    }

    // Add FFD offsets scaled by alpha * slot_weight.
    additive.deform.for_each_active(|slot, att, offsets_add| {
        let w = alpha * mask_slot_weight(skeleton, mask, slot);
        if w <= 0.0 {
            return;
        }
        let (buf, _) = out.deform.buffer_and_scratch_mut(slot, att, offsets_add.len());
        for (i, dst) in buf.iter_mut().enumerate() {
            *dst += offsets_add[i] * w;
        }
    });
}

/// Blends weighted 2D pose slots sequentially into `out`.
pub fn weighted_blend_slots(skeleton: &Skeleton2D, poses: &[(PoseSlot2D, f32)], out: &mut PoseSlot2D) {
    let total_weight: f32 = poses
        .iter()
        .map(|(_, w)| if w.is_finite() && *w > 0.0 { *w } else { 0.0 })
        .sum();
    if total_weight <= 0.0 || !total_weight.is_finite() {
        return;
    }
    let Some((first, first_w)) = poses.first() else {
        return;
    };
    out.copy_from(first);
    let mut accumulated = (*first_w).max(0.0) / total_weight;
    let mut current = first.clone();
    for (pose, weight) in poses.iter().skip(1) {
        let normalized = (*weight).max(0.0) / total_weight;
        if normalized <= 0.0 {
            continue;
        }
        let combined = (accumulated + normalized).max(f32::EPSILON);
        let alpha = (normalized / combined).clamp(0.0, 1.0);
        current.copy_from(out);
        blend_pose_slots(skeleton, &current, pose, alpha, None, out);
        accumulated += normalized;
    }
}

pub(crate) fn weighted_blend_scratch_slots(
    skeleton: &Skeleton2D,
    poses: &[PoseSlot2D],
    weights: &[f32],
    temp: &mut PoseSlot2D,
    out: &mut PoseSlot2D,
) {
    let count = poses.len().min(weights.len());
    let total_weight: f32 = weights[..count]
        .iter()
        .map(|w| if w.is_finite() && *w > 0.0 { *w } else { 0.0 })
        .sum();
    if count == 0 || total_weight <= 0.0 || !total_weight.is_finite() {
        return;
    }
    out.copy_from(&poses[0]);
    let mut accumulated = weights[0].max(0.0) / total_weight;
    for i in 1..count {
        let normalized = weights[i].max(0.0) / total_weight;
        if normalized <= 0.0 {
            continue;
        }
        let combined = (accumulated + normalized).max(f32::EPSILON);
        let alpha = (normalized / combined).clamp(0.0, 1.0);
        temp.copy_from(out);
        blend_pose_slots(skeleton, temp, &poses[i], alpha, None, out);
        accumulated += normalized;
    }
}
