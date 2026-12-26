//! Per-timeline blending math (`Setup`, `First`, `Replace`, `Add`), `BoneMask`
//! weighting, FFD deform accumulation, and physics-reset crossing evaluation.

use std::collections::BTreeSet;

use acacia_animation_core::{BoneMask, LoopMode};
use acacia_core::Color;
use acacia_core::acacia_math::delta_angle;
use acacia_curve::step_index_by;

use crate::skeleton::{
    CustomSkinData2D, ResolvedAttachment2D, Skeleton2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D,
};

use super::blend_constraints::apply_constraint_timeline;
use super::clip::{
    AnimationClip2D, DeformTimeline2D, PropertyId2D, SequenceTimeline2D, Timeline2D, evaluate_sequence_frame, prop_kind,
};
use super::deform::DeformState2D;
use super::entry::TrackMixBlend;

const EPSILON: f32 = 1e-6;

pub(crate) struct TimelineApplyParams<'a> {
    pub time: f32,
    pub prev_raw_cursor: f32,
    pub raw_cursor: f32,
    pub cursor_moved: bool,
    pub loop_mode: LoopMode,
    pub requested_blend: TrackMixBlend,
    pub full_alpha: f32,
    pub unkeyed_alpha: f32,
    pub incoming_properties: Option<&'a BTreeSet<PropertyId2D>>,
    pub shortest_rotation: bool,
    pub bone_mask: Option<&'a BoneMask>,
    pub allow_attachment: bool,
    pub allow_draw_order: bool,
    pub active_skin: Option<&'a Skin2D>,
    pub custom_skin: Option<&'a CustomSkinData2D>,
}

impl TimelineApplyParams<'_> {
    pub(super) fn alpha_for(&self, prop: PropertyId2D) -> f32 {
        match self.incoming_properties {
            Some(set) if !set.contains(&prop) => self.unkeyed_alpha,
            _ => self.full_alpha,
        }
    }

    fn bone_weight(&self, bone: u16) -> f32 {
        self.bone_mask
            .and_then(|m| m.weights().get(usize::from(bone)).copied())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0)
    }

    fn slot_weight(&self, skeleton: &Skeleton2D, slot: u16) -> f32 {
        let Some(slot_data) = skeleton.slots().get(usize::from(slot)) else {
            return 0.0;
        };
        self.bone_weight(slot_data.bone)
    }
}

pub(super) fn resolve_blend(
    requested: TrackMixBlend,
    touched: &mut BTreeSet<PropertyId2D>,
    prop: PropertyId2D,
) -> TrackMixBlend {
    let was_touched = !touched.insert(prop);
    if requested == TrackMixBlend::First && was_touched {
        TrackMixBlend::Replace
    } else {
        requested
    }
}

fn blend_additive_delta(cur: f32, setup: f32, delta: f32, blend: TrackMixBlend, alpha: f32) -> f32 {
    match blend {
        TrackMixBlend::Setup | TrackMixBlend::First => setup + delta * alpha,
        TrackMixBlend::Replace => cur + (setup + delta - cur) * alpha,
        TrackMixBlend::Add => cur + delta * alpha,
    }
}

fn blend_rotation_delta(
    cur: f32,
    setup: f32,
    delta: f32,
    blend: TrackMixBlend,
    alpha: f32,
    shortest_rotation: bool,
) -> f32 {
    if !shortest_rotation {
        return blend_additive_delta(cur, setup, delta, blend, alpha);
    }
    match blend {
        TrackMixBlend::Setup | TrackMixBlend::First => setup + delta_angle(0.0, delta) * alpha,
        TrackMixBlend::Replace => cur + delta_angle(cur, setup + delta) * alpha,
        TrackMixBlend::Add => cur + delta_angle(0.0, delta) * alpha,
    }
}

fn blend_scale_factor(cur: f32, setup: f32, factor: f32, blend: TrackMixBlend, alpha: f32) -> f32 {
    let target = setup * factor;
    match blend {
        TrackMixBlend::Setup | TrackMixBlend::First => setup + (target - setup) * alpha,
        TrackMixBlend::Replace => {
            if alpha >= 1.0 - EPSILON {
                return target;
            }
            let same_sign = (cur >= 0.0) == (target >= 0.0) || cur == 0.0 || target == 0.0;
            if same_sign {
                cur + (target - cur) * alpha
            } else {
                let mag = cur.abs() + (target.abs() - cur.abs()) * alpha;
                let sign = if alpha >= 0.5 { target.signum() } else { cur.signum() };
                sign * mag
            }
        }
        TrackMixBlend::Add => cur + (target - setup) * alpha,
    }
}

pub(super) fn blend_absolute_scalar(cur: f32, setup: f32, target: f32, blend: TrackMixBlend, alpha: f32) -> f32 {
    match blend {
        TrackMixBlend::Setup | TrackMixBlend::First => setup + (target - setup) * alpha,
        TrackMixBlend::Replace => cur + (target - cur) * alpha,
        TrackMixBlend::Add => cur + (target - setup) * alpha,
    }
}

/// Applies all active timelines of `clip` onto `pose`, `deform_state`, and `constraint_state`.
pub(crate) fn apply_clip_timelines(
    skeleton: &Skeleton2D,
    clip: &AnimationClip2D,
    pose: &mut SkeletonPose2D,
    deform_state: &mut DeformState2D,
    constraint_state: &mut SkeletonConstraintState2D,
    touched: &mut BTreeSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    for timeline in clip.timelines() {
        apply_single_timeline(
            skeleton,
            clip.duration(),
            timeline,
            pose,
            deform_state,
            constraint_state,
            touched,
            params,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_single_timeline(
    skeleton: &Skeleton2D,
    clip_duration: f32,
    timeline: &Timeline2D,
    pose: &mut SkeletonPose2D,
    deform_state: &mut DeformState2D,
    constraint_state: &mut SkeletonConstraintState2D,
    touched: &mut BTreeSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    match timeline {
        Timeline2D::BoneRotate { .. }
        | Timeline2D::BoneTranslate { .. }
        | Timeline2D::BoneTranslateX { .. }
        | Timeline2D::BoneTranslateY { .. }
        | Timeline2D::BoneScale { .. }
        | Timeline2D::BoneScaleX { .. }
        | Timeline2D::BoneScaleY { .. }
        | Timeline2D::BoneShear { .. }
        | Timeline2D::BoneShearX { .. }
        | Timeline2D::BoneShearY { .. }
        | Timeline2D::BoneInherit { .. } => apply_bone_timeline(skeleton, timeline, pose, touched, params),
        Timeline2D::SlotAttachment { .. }
        | Timeline2D::SlotRgba { .. }
        | Timeline2D::SlotRgb { .. }
        | Timeline2D::SlotAlpha { .. }
        | Timeline2D::SlotRgba2 { .. }
        | Timeline2D::SlotRgb2 { .. } => apply_slot_timeline(skeleton, timeline, pose, touched, params),
        Timeline2D::Deform(deform) => apply_deform_timeline(skeleton, deform, deform_state, touched, params),
        Timeline2D::Sequence(seq) => apply_sequence_timeline(skeleton, seq, pose, touched, params),
        Timeline2D::DrawOrder { curve } => {
            if !params.allow_draw_order {
                return;
            }
            let prop = PropertyId2D::new(prop_kind::DRAW_ORDER, 0, 0);
            let alpha = params.alpha_for(prop);
            if alpha <= 0.0 {
                return;
            }
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        let identity: Vec<u16> = (0..(pose.slot_count() as u16)).collect();
                        pose.set_draw_order(&identity);
                    }
                }
                Some(Some(order)) => {
                    touched.insert(prop);
                    pose.set_draw_order(order);
                }
                Some(None) => {
                    touched.insert(prop);
                    let identity: Vec<u16> = (0..(pose.slot_count() as u16)).collect();
                    pose.set_draw_order(&identity);
                }
            }
        }
        Timeline2D::IkConstraint(_)
        | Timeline2D::TransformConstraint { .. }
        | Timeline2D::PathConstraintPosition { .. }
        | Timeline2D::PathConstraintSpacing { .. }
        | Timeline2D::PathConstraintMix { .. }
        | Timeline2D::PhysicsConstraint { .. }
        | Timeline2D::PhysicsConstraintReset(_) => {
            apply_constraint_timeline(skeleton, clip_duration, timeline, constraint_state, touched, params);
        }
    }
}

fn apply_bone_timeline(
    skeleton: &Skeleton2D,
    timeline: &Timeline2D,
    pose: &mut SkeletonPose2D,
    touched: &mut BTreeSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    use prop_kind::*;
    match timeline {
        Timeline2D::BoneRotate { bone, curve } => {
            let Some(bone_data) = skeleton.bones().get(usize::from(*bone)) else {
                return;
            };
            let Some(mut cur) = pose.bone_local_pose(*bone) else {
                return;
            };
            let prop = PropertyId2D::new(BONE_ROTATE, *bone, 0);
            let alpha = params.alpha_for(prop) * params.bone_weight(*bone);
            if alpha <= 0.0 {
                return;
            }
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        cur.trs.rotation = bone_data.setup.trs.rotation;
                        pose.set_bone_local_pose(*bone, cur);
                    }
                }
                Some([dr]) => {
                    let blend = resolve_blend(params.requested_blend, touched, prop);
                    cur.trs.rotation = blend_rotation_delta(
                        cur.trs.rotation,
                        bone_data.setup.trs.rotation,
                        dr,
                        blend,
                        alpha,
                        params.shortest_rotation,
                    );
                    pose.set_bone_local_pose(*bone, cur);
                }
            }
        }
        Timeline2D::BoneTranslate { bone, curve } => {
            let Some(bone_data) = skeleton.bones().get(usize::from(*bone)) else {
                return;
            };
            let Some(mut cur) = pose.bone_local_pose(*bone) else {
                return;
            };
            let w = params.bone_weight(*bone);
            let prop_x = PropertyId2D::new(BONE_TRANSLATE_X, *bone, 0);
            let prop_y = PropertyId2D::new(BONE_TRANSLATE_Y, *bone, 0);
            let ax = params.alpha_for(prop_x) * w;
            let ay = params.alpha_for(prop_y) * w;
            if ax <= 0.0 && ay <= 0.0 {
                return;
            }
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        if ax > 0.0 {
                            cur.trs.position.x = bone_data.setup.trs.position.x;
                        }
                        if ay > 0.0 {
                            cur.trs.position.y = bone_data.setup.trs.position.y;
                        }
                        pose.set_bone_local_pose(*bone, cur);
                    }
                }
                Some([dx, dy]) => {
                    if ax > 0.0 {
                        let bx = resolve_blend(params.requested_blend, touched, prop_x);
                        cur.trs.position.x =
                            blend_additive_delta(cur.trs.position.x, bone_data.setup.trs.position.x, dx, bx, ax);
                    }
                    if ay > 0.0 {
                        let by = resolve_blend(params.requested_blend, touched, prop_y);
                        cur.trs.position.y =
                            blend_additive_delta(cur.trs.position.y, bone_data.setup.trs.position.y, dy, by, ay);
                    }
                    pose.set_bone_local_pose(*bone, cur);
                }
            }
        }
        Timeline2D::BoneTranslateX { bone, curve } => {
            apply_single_bone_axis(
                skeleton,
                pose,
                touched,
                params,
                *bone,
                BONE_TRANSLATE_X,
                curve,
                |cur, setup, d, b, a| {
                    cur.trs.position.x = blend_additive_delta(cur.trs.position.x, setup.trs.position.x, d, b, a);
                },
                |cur, setup| cur.trs.position.x = setup.trs.position.x,
            );
        }
        Timeline2D::BoneTranslateY { bone, curve } => {
            apply_single_bone_axis(
                skeleton,
                pose,
                touched,
                params,
                *bone,
                BONE_TRANSLATE_Y,
                curve,
                |cur, setup, d, b, a| {
                    cur.trs.position.y = blend_additive_delta(cur.trs.position.y, setup.trs.position.y, d, b, a);
                },
                |cur, setup| cur.trs.position.y = setup.trs.position.y,
            );
        }
        Timeline2D::BoneScale { bone, curve } => {
            let Some(bone_data) = skeleton.bones().get(usize::from(*bone)) else {
                return;
            };
            let Some(mut cur) = pose.bone_local_pose(*bone) else {
                return;
            };
            let w = params.bone_weight(*bone);
            let prop_x = PropertyId2D::new(BONE_SCALE_X, *bone, 0);
            let prop_y = PropertyId2D::new(BONE_SCALE_Y, *bone, 0);
            let ax = params.alpha_for(prop_x) * w;
            let ay = params.alpha_for(prop_y) * w;
            if ax <= 0.0 && ay <= 0.0 {
                return;
            }
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        if ax > 0.0 {
                            cur.trs.scale.x = bone_data.setup.trs.scale.x;
                        }
                        if ay > 0.0 {
                            cur.trs.scale.y = bone_data.setup.trs.scale.y;
                        }
                        pose.set_bone_local_pose(*bone, cur);
                    }
                }
                Some([fx, fy]) => {
                    if ax > 0.0 {
                        let bx = resolve_blend(params.requested_blend, touched, prop_x);
                        cur.trs.scale.x = blend_scale_factor(cur.trs.scale.x, bone_data.setup.trs.scale.x, fx, bx, ax);
                    }
                    if ay > 0.0 {
                        let by = resolve_blend(params.requested_blend, touched, prop_y);
                        cur.trs.scale.y = blend_scale_factor(cur.trs.scale.y, bone_data.setup.trs.scale.y, fy, by, ay);
                    }
                    pose.set_bone_local_pose(*bone, cur);
                }
            }
        }
        Timeline2D::BoneScaleX { bone, curve } => {
            apply_single_bone_axis(
                skeleton,
                pose,
                touched,
                params,
                *bone,
                BONE_SCALE_X,
                curve,
                |cur, setup, f, b, a| {
                    cur.trs.scale.x = blend_scale_factor(cur.trs.scale.x, setup.trs.scale.x, f, b, a);
                },
                |cur, setup| cur.trs.scale.x = setup.trs.scale.x,
            );
        }
        Timeline2D::BoneScaleY { bone, curve } => {
            apply_single_bone_axis(
                skeleton,
                pose,
                touched,
                params,
                *bone,
                BONE_SCALE_Y,
                curve,
                |cur, setup, f, b, a| {
                    cur.trs.scale.y = blend_scale_factor(cur.trs.scale.y, setup.trs.scale.y, f, b, a);
                },
                |cur, setup| cur.trs.scale.y = setup.trs.scale.y,
            );
        }
        Timeline2D::BoneShear { bone, curve } => {
            let Some(bone_data) = skeleton.bones().get(usize::from(*bone)) else {
                return;
            };
            let Some(mut cur) = pose.bone_local_pose(*bone) else {
                return;
            };
            let w = params.bone_weight(*bone);
            let prop_x = PropertyId2D::new(BONE_SHEAR_X, *bone, 0);
            let prop_y = PropertyId2D::new(BONE_SHEAR_Y, *bone, 0);
            let ax = params.alpha_for(prop_x) * w;
            let ay = params.alpha_for(prop_y) * w;
            if ax <= 0.0 && ay <= 0.0 {
                return;
            }
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        if ax > 0.0 {
                            cur.shear.x = bone_data.setup.shear.x;
                        }
                        if ay > 0.0 {
                            cur.shear.y = bone_data.setup.shear.y;
                        }
                        pose.set_bone_local_pose(*bone, cur);
                    }
                }
                Some([sx, sy]) => {
                    if ax > 0.0 {
                        let bx = resolve_blend(params.requested_blend, touched, prop_x);
                        cur.shear.x = blend_additive_delta(cur.shear.x, bone_data.setup.shear.x, sx, bx, ax);
                    }
                    if ay > 0.0 {
                        let by = resolve_blend(params.requested_blend, touched, prop_y);
                        cur.shear.y = blend_additive_delta(cur.shear.y, bone_data.setup.shear.y, sy, by, ay);
                    }
                    pose.set_bone_local_pose(*bone, cur);
                }
            }
        }
        Timeline2D::BoneShearX { bone, curve } => {
            apply_single_bone_axis(
                skeleton,
                pose,
                touched,
                params,
                *bone,
                BONE_SHEAR_X,
                curve,
                |cur, setup, s, b, a| {
                    cur.shear.x = blend_additive_delta(cur.shear.x, setup.shear.x, s, b, a);
                },
                |cur, setup| cur.shear.x = setup.shear.x,
            );
        }
        Timeline2D::BoneShearY { bone, curve } => {
            apply_single_bone_axis(
                skeleton,
                pose,
                touched,
                params,
                *bone,
                BONE_SHEAR_Y,
                curve,
                |cur, setup, s, b, a| {
                    cur.shear.y = blend_additive_delta(cur.shear.y, setup.shear.y, s, b, a);
                },
                |cur, setup| cur.shear.y = setup.shear.y,
            );
        }
        Timeline2D::BoneInherit { bone, curve } => {
            let Some(bone_data) = skeleton.bones().get(usize::from(*bone)) else {
                return;
            };
            let prop = PropertyId2D::new(BONE_INHERIT, *bone, 0);
            let alpha = params.alpha_for(prop) * params.bone_weight(*bone);
            if alpha <= 0.0 {
                return;
            }
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        pose.set_bone_inherit_mode(*bone, bone_data.inherit);
                    }
                }
                Some(&mode) => {
                    touched.insert(prop);
                    pose.set_bone_inherit_mode(*bone, mode);
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_single_bone_axis(
    skeleton: &Skeleton2D,
    pose: &mut SkeletonPose2D,
    touched: &mut BTreeSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
    bone: u16,
    kind: u8,
    curve: &super::curve::Curve2D<1>,
    apply_fn: impl FnOnce(&mut crate::skeleton::BonePose2D, &crate::skeleton::BonePose2D, f32, TrackMixBlend, f32),
    reset_fn: impl FnOnce(&mut crate::skeleton::BonePose2D, &crate::skeleton::BonePose2D),
) {
    let Some(bone_data) = skeleton.bones().get(usize::from(bone)) else {
        return;
    };
    let Some(mut cur) = pose.bone_local_pose(bone) else {
        return;
    };
    let prop = PropertyId2D::new(kind, bone, 0);
    let alpha = params.alpha_for(prop) * params.bone_weight(bone);
    if alpha <= 0.0 {
        return;
    }
    match curve.sample_if_active(params.time) {
        None => {
            if params.requested_blend == TrackMixBlend::Setup {
                reset_fn(&mut cur, &bone_data.setup);
                pose.set_bone_local_pose(bone, cur);
            }
        }
        Some([val]) => {
            let blend = resolve_blend(params.requested_blend, touched, prop);
            apply_fn(&mut cur, &bone_data.setup, val, blend, alpha);
            pose.set_bone_local_pose(bone, cur);
        }
    }
}

fn blend_color_channel(cur: f32, setup: f32, target: f32, blend: TrackMixBlend, alpha: f32) -> f32 {
    blend_absolute_scalar(cur, setup, target, blend, alpha).clamp(0.0, 1.0)
}

fn apply_slot_timeline(
    skeleton: &Skeleton2D,
    timeline: &Timeline2D,
    pose: &mut SkeletonPose2D,
    touched: &mut BTreeSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    use prop_kind::*;
    match timeline {
        Timeline2D::SlotAttachment { slot, curve } => {
            if !params.allow_attachment {
                return;
            }
            let Some(slot_setup) = skeleton.slots().get(usize::from(*slot)) else {
                return;
            };
            let prop = PropertyId2D::new(SLOT_ATTACHMENT, *slot, 0);
            let alpha = params.alpha_for(prop) * params.slot_weight(skeleton, *slot);
            if alpha <= 0.0 {
                return;
            }
            let Some(slot_state) = pose.slot_mut(*slot) else {
                return;
            };
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        slot_state.attachment.clone_from(&slot_setup.attachment);
                    }
                }
                Some(att) => {
                    touched.insert(prop);
                    slot_state.attachment.clone_from(att);
                }
            }
        }
        Timeline2D::SlotRgba { slot, curve } => {
            let Some(slot_setup) = skeleton.slots().get(usize::from(*slot)) else {
                return;
            };
            let w = params.slot_weight(skeleton, *slot);
            let prop_rgb = PropertyId2D::new(SLOT_RGB, *slot, 0);
            let prop_a = PropertyId2D::new(SLOT_ALPHA, *slot, 0);
            let a_rgb = params.alpha_for(prop_rgb) * w;
            let a_alpha = params.alpha_for(prop_a) * w;
            if a_rgb <= 0.0 && a_alpha <= 0.0 {
                return;
            }
            let Some(slot_state) = pose.slot_mut(*slot) else {
                return;
            };
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        slot_state.color = slot_setup.color;
                    }
                }
                Some([r, g, b, a]) => {
                    if a_rgb > 0.0 {
                        let b_rgb = resolve_blend(params.requested_blend, touched, prop_rgb);
                        slot_state.color.r =
                            blend_color_channel(slot_state.color.r, slot_setup.color.r, r, b_rgb, a_rgb);
                        slot_state.color.g =
                            blend_color_channel(slot_state.color.g, slot_setup.color.g, g, b_rgb, a_rgb);
                        slot_state.color.b =
                            blend_color_channel(slot_state.color.b, slot_setup.color.b, b, b_rgb, a_rgb);
                    }
                    if a_alpha > 0.0 {
                        let b_a = resolve_blend(params.requested_blend, touched, prop_a);
                        slot_state.color.a =
                            blend_color_channel(slot_state.color.a, slot_setup.color.a, a, b_a, a_alpha);
                    }
                }
            }
        }
        Timeline2D::SlotRgb { slot, curve } => {
            let Some(slot_setup) = skeleton.slots().get(usize::from(*slot)) else {
                return;
            };
            let prop_rgb = PropertyId2D::new(SLOT_RGB, *slot, 0);
            let alpha = params.alpha_for(prop_rgb) * params.slot_weight(skeleton, *slot);
            if alpha <= 0.0 {
                return;
            }
            let Some(slot_state) = pose.slot_mut(*slot) else {
                return;
            };
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        slot_state.color.r = slot_setup.color.r;
                        slot_state.color.g = slot_setup.color.g;
                        slot_state.color.b = slot_setup.color.b;
                    }
                }
                Some([r, g, b]) => {
                    let blend = resolve_blend(params.requested_blend, touched, prop_rgb);
                    slot_state.color.r = blend_color_channel(slot_state.color.r, slot_setup.color.r, r, blend, alpha);
                    slot_state.color.g = blend_color_channel(slot_state.color.g, slot_setup.color.g, g, blend, alpha);
                    slot_state.color.b = blend_color_channel(slot_state.color.b, slot_setup.color.b, b, blend, alpha);
                }
            }
        }
        Timeline2D::SlotAlpha { slot, curve } => {
            let Some(slot_setup) = skeleton.slots().get(usize::from(*slot)) else {
                return;
            };
            let prop_a = PropertyId2D::new(SLOT_ALPHA, *slot, 0);
            let alpha = params.alpha_for(prop_a) * params.slot_weight(skeleton, *slot);
            if alpha <= 0.0 {
                return;
            }
            let Some(slot_state) = pose.slot_mut(*slot) else {
                return;
            };
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        slot_state.color.a = slot_setup.color.a;
                    }
                }
                Some([a]) => {
                    let blend = resolve_blend(params.requested_blend, touched, prop_a);
                    slot_state.color.a = blend_color_channel(slot_state.color.a, slot_setup.color.a, a, blend, alpha);
                }
            }
        }
        Timeline2D::SlotRgba2 { slot, curve } => {
            let Some(slot_setup) = skeleton.slots().get(usize::from(*slot)) else {
                return;
            };
            let w = params.slot_weight(skeleton, *slot);
            let prop_rgb = PropertyId2D::new(SLOT_RGB, *slot, 0);
            let prop_a = PropertyId2D::new(SLOT_ALPHA, *slot, 0);
            let prop_dark = PropertyId2D::new(SLOT_DARK_RGB, *slot, 0);
            let a_rgb = params.alpha_for(prop_rgb) * w;
            let a_alpha = params.alpha_for(prop_a) * w;
            let a_dark = params.alpha_for(prop_dark) * w;
            if a_rgb <= 0.0 && a_alpha <= 0.0 && a_dark <= 0.0 {
                return;
            }
            let Some(slot_state) = pose.slot_mut(*slot) else {
                return;
            };
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        slot_state.color = slot_setup.color;
                        slot_state.dark_color = slot_setup.dark_color;
                    }
                }
                Some([r, g, b, a, dr, dg, db]) => {
                    if a_rgb > 0.0 {
                        let b_rgb = resolve_blend(params.requested_blend, touched, prop_rgb);
                        slot_state.color.r =
                            blend_color_channel(slot_state.color.r, slot_setup.color.r, r, b_rgb, a_rgb);
                        slot_state.color.g =
                            blend_color_channel(slot_state.color.g, slot_setup.color.g, g, b_rgb, a_rgb);
                        slot_state.color.b =
                            blend_color_channel(slot_state.color.b, slot_setup.color.b, b, b_rgb, a_rgb);
                    }
                    if a_alpha > 0.0 {
                        let b_a = resolve_blend(params.requested_blend, touched, prop_a);
                        slot_state.color.a =
                            blend_color_channel(slot_state.color.a, slot_setup.color.a, a, b_a, a_alpha);
                    }
                    if a_dark > 0.0 {
                        let b_d = resolve_blend(params.requested_blend, touched, prop_dark);
                        let setup_dark = slot_setup.dark_color.unwrap_or(Color::BLACK);
                        let cur_dark = slot_state.dark_color.unwrap_or(setup_dark);
                        slot_state.dark_color = Some(Color::new(
                            blend_color_channel(cur_dark.r, setup_dark.r, dr, b_d, a_dark),
                            blend_color_channel(cur_dark.g, setup_dark.g, dg, b_d, a_dark),
                            blend_color_channel(cur_dark.b, setup_dark.b, db, b_d, a_dark),
                            1.0,
                        ));
                    }
                }
            }
        }
        Timeline2D::SlotRgb2 { slot, curve } => {
            let Some(slot_setup) = skeleton.slots().get(usize::from(*slot)) else {
                return;
            };
            let w = params.slot_weight(skeleton, *slot);
            let prop_rgb = PropertyId2D::new(SLOT_RGB, *slot, 0);
            let prop_dark = PropertyId2D::new(SLOT_DARK_RGB, *slot, 0);
            let a_rgb = params.alpha_for(prop_rgb) * w;
            let a_dark = params.alpha_for(prop_dark) * w;
            if a_rgb <= 0.0 && a_dark <= 0.0 {
                return;
            }
            let Some(slot_state) = pose.slot_mut(*slot) else {
                return;
            };
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        slot_state.color.r = slot_setup.color.r;
                        slot_state.color.g = slot_setup.color.g;
                        slot_state.color.b = slot_setup.color.b;
                        slot_state.dark_color = slot_setup.dark_color;
                    }
                }
                Some([r, g, b, dr, dg, db]) => {
                    if a_rgb > 0.0 {
                        let b_rgb = resolve_blend(params.requested_blend, touched, prop_rgb);
                        slot_state.color.r =
                            blend_color_channel(slot_state.color.r, slot_setup.color.r, r, b_rgb, a_rgb);
                        slot_state.color.g =
                            blend_color_channel(slot_state.color.g, slot_setup.color.g, g, b_rgb, a_rgb);
                        slot_state.color.b =
                            blend_color_channel(slot_state.color.b, slot_setup.color.b, b, b_rgb, a_rgb);
                    }
                    if a_dark > 0.0 {
                        let b_d = resolve_blend(params.requested_blend, touched, prop_dark);
                        let setup_dark = slot_setup.dark_color.unwrap_or(Color::BLACK);
                        let cur_dark = slot_state.dark_color.unwrap_or(setup_dark);
                        slot_state.dark_color = Some(Color::new(
                            blend_color_channel(cur_dark.r, setup_dark.r, dr, b_d, a_dark),
                            blend_color_channel(cur_dark.g, setup_dark.g, dg, b_d, a_dark),
                            blend_color_channel(cur_dark.b, setup_dark.b, db, b_d, a_dark),
                            1.0,
                        ));
                    }
                }
            }
        }
        _ => {}
    }
}

fn apply_deform_timeline(
    skeleton: &Skeleton2D,
    deform: &DeformTimeline2D,
    deform_state: &mut DeformState2D,
    touched: &mut BTreeSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    if usize::from(deform.slot) >= skeleton.slots().len() {
        return;
    }
    if let Some(required_skin) = &deform.skin {
        let matches_active = params.active_skin.is_some_and(|s| s.name() == required_skin);
        if !matches_active {
            return;
        }
    }
    let prop = PropertyId2D::new(prop_kind::SLOT_DEFORM, deform.slot, 0);
    let alpha = params.alpha_for(prop) * params.slot_weight(skeleton, deform.slot);
    if alpha <= 0.0 {
        return;
    }
    if params.time < deform.first_time() {
        if params.requested_blend == TrackMixBlend::Setup {
            deform_state.clear_attachment(deform.slot, &deform.attachment);
        }
        return;
    }
    let blend = resolve_blend(params.requested_blend, touched, prop);
    let (buf, scratch) =
        deform_state.buffer_and_scratch_mut(deform.slot, &deform.attachment, usize::from(deform.vertex_count));
    if !deform.sample_into(params.time, scratch) {
        return;
    }
    match blend {
        TrackMixBlend::Setup | TrackMixBlend::First => {
            for (dst, &sampled) in buf.iter_mut().zip(scratch.iter()) {
                *dst = sampled * alpha;
            }
        }
        TrackMixBlend::Replace => {
            for (dst, &sampled) in buf.iter_mut().zip(scratch.iter()) {
                *dst += (sampled - *dst) * alpha;
            }
        }
        TrackMixBlend::Add => {
            for (dst, &sampled) in buf.iter_mut().zip(scratch.iter()) {
                *dst += sampled * alpha;
            }
        }
    }
}

fn apply_sequence_timeline(
    skeleton: &Skeleton2D,
    seq: &SequenceTimeline2D,
    pose: &mut SkeletonPose2D,
    touched: &mut BTreeSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    let prop = PropertyId2D::new(prop_kind::SLOT_SEQUENCE, seq.slot, 0);
    let alpha = params.alpha_for(prop) * params.slot_weight(skeleton, seq.slot);
    if alpha <= 0.0 {
        return;
    }
    if params.time < seq.curve.first_time() {
        if params.requested_blend == TrackMixBlend::Setup
            && let Some(slot_state) = pose.slot_mut(seq.slot)
        {
            slot_state.sequence_index = None;
        }
        return;
    }

    let active_matches = pose
        .slot(seq.slot)
        .and_then(|s| s.attachment.as_deref())
        .is_some_and(|name| seq.attachment.is_empty() || name == seq.attachment);
    if !active_matches {
        return;
    }

    let frame_count = match pose.resolve_slot_attachment(skeleton, seq.slot, params.active_skin, params.custom_skin) {
        Some(ResolvedAttachment2D::Region { sequence_frames, .. })
        | Some(ResolvedAttachment2D::Mesh { sequence_frames, .. }) => sequence_frames.len(),
        _ => 0,
    };
    let idx = step_index_by(seq.curve.times(), params.time);
    let key_time = seq.curve.times()[idx];
    let key_val = seq.curve.values()[idx];
    let delay = if key_val.delay > 0.0 {
        key_val.delay
    } else {
        seq.default_delay
    };
    let resolved = evaluate_sequence_frame(key_val.mode, key_val.index, delay, key_time, params.time, frame_count);
    if let Some(slot_state) = pose.slot_mut(seq.slot) {
        touched.insert(prop);
        slot_state.sequence_index = resolved;
    }
}
