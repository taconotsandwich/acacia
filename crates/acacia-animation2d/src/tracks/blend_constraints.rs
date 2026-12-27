//! Constraint timeline blending (`IK`, `Transform`, `Path`, `Physics`, and
//! `PhysicsReset` timestamp crossings) for [`super::TrackMixer2D`].

use std::collections::HashSet;

use acacia_animation_core::LoopMode;

use crate::skeleton::{
    IKConstraintOverride2D, PathConstraintOverride2D, PhysicsConstraintOverride2D, Skeleton2D,
    SkeletonConstraintState2D, TransformConstraintOverride2D,
};

use super::blend::{TimelineApplyParams, blend_absolute_scalar, resolve_blend};
use super::clip::{
    IKConstraintTimeline2D, PhysicsChannel2D, PropertyId2D, Timeline2D, any_timestamp_in_closed_open_or_start,
    prop_kind,
};
use super::entry::TrackMixBlend;

pub(super) fn apply_constraint_timeline(
    skeleton: &Skeleton2D,
    clip_duration: f32,
    timeline: &Timeline2D,
    state: &mut SkeletonConstraintState2D,
    touched: &mut HashSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    use prop_kind::*;
    match timeline {
        Timeline2D::IKConstraint(ik) => apply_ik_timeline(skeleton, ik, state, touched, params),
        Timeline2D::TransformConstraint { constraint, curve } => {
            let idx = usize::from(*constraint);
            let (Some(data), Some(slot)) = (
                skeleton.transform_constraints().get(idx),
                state.transform_overrides.get_mut(idx),
            ) else {
                return;
            };
            let prop = PropertyId2D::new(TRANSFORM_CONSTRAINT, *constraint, 0);
            let alpha = params.alpha_for(prop);
            if alpha <= 0.0 {
                return;
            }
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        *slot = Some(TransformConstraintOverride2D::from_data(data));
                    }
                }
                Some([mr, mx, my, msx, msy, mshy]) => {
                    let blend = resolve_blend(params.requested_blend, touched, prop);
                    let cur = slot.unwrap_or_else(|| TransformConstraintOverride2D::from_data(data));
                    *slot = Some(TransformConstraintOverride2D {
                        mix_rotate: blend_absolute_scalar(cur.mix_rotate, data.mix_rotate, mr, blend, alpha),
                        mix_x: blend_absolute_scalar(cur.mix_x, data.mix_x, mx, blend, alpha),
                        mix_y: blend_absolute_scalar(cur.mix_y, data.mix_y, my, blend, alpha),
                        mix_scale_x: blend_absolute_scalar(cur.mix_scale_x, data.mix_scale_x, msx, blend, alpha),
                        mix_scale_y: blend_absolute_scalar(cur.mix_scale_y, data.mix_scale_y, msy, blend, alpha),
                        mix_shear_y: blend_absolute_scalar(cur.mix_shear_y, data.mix_shear_y, mshy, blend, alpha),
                    });
                }
            }
        }
        Timeline2D::PathConstraintPosition { constraint, curve } => {
            let idx = usize::from(*constraint);
            let (Some(data), Some(slot)) = (skeleton.path_constraints().get(idx), state.path_overrides.get_mut(idx))
            else {
                return;
            };
            let prop = PropertyId2D::new(PATH_POSITION, *constraint, 0);
            let alpha = params.alpha_for(prop);
            if alpha <= 0.0 {
                return;
            }
            let mut cur = slot.unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        cur.position = data.position;
                        *slot = Some(cur);
                    }
                }
                Some([pos]) => {
                    let blend = resolve_blend(params.requested_blend, touched, prop);
                    cur.position = blend_absolute_scalar(cur.position, data.position, pos, blend, alpha);
                    *slot = Some(cur);
                }
            }
        }
        Timeline2D::PathConstraintSpacing { constraint, curve } => {
            let idx = usize::from(*constraint);
            let (Some(data), Some(slot)) = (skeleton.path_constraints().get(idx), state.path_overrides.get_mut(idx))
            else {
                return;
            };
            let prop = PropertyId2D::new(PATH_SPACING, *constraint, 0);
            let alpha = params.alpha_for(prop);
            if alpha <= 0.0 {
                return;
            }
            let mut cur = slot.unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        cur.spacing = data.spacing;
                        *slot = Some(cur);
                    }
                }
                Some([sp]) => {
                    let blend = resolve_blend(params.requested_blend, touched, prop);
                    cur.spacing = blend_absolute_scalar(cur.spacing, data.spacing, sp, blend, alpha);
                    *slot = Some(cur);
                }
            }
        }
        Timeline2D::PathConstraintMix { constraint, curve } => {
            let idx = usize::from(*constraint);
            let (Some(data), Some(slot)) = (skeleton.path_constraints().get(idx), state.path_overrides.get_mut(idx))
            else {
                return;
            };
            let prop = PropertyId2D::new(PATH_MIX, *constraint, 0);
            let alpha = params.alpha_for(prop);
            if alpha <= 0.0 {
                return;
            }
            let mut cur = slot.unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
            match curve.sample_if_active(params.time) {
                None => {
                    if params.requested_blend == TrackMixBlend::Setup {
                        cur.mix_rotate = data.mix_rotate;
                        cur.mix_x = data.mix_x;
                        cur.mix_y = data.mix_y;
                        *slot = Some(cur);
                    }
                }
                Some([mr, mx, my]) => {
                    let blend = resolve_blend(params.requested_blend, touched, prop);
                    cur.mix_rotate = blend_absolute_scalar(cur.mix_rotate, data.mix_rotate, mr, blend, alpha);
                    cur.mix_x = blend_absolute_scalar(cur.mix_x, data.mix_x, mx, blend, alpha);
                    cur.mix_y = blend_absolute_scalar(cur.mix_y, data.mix_y, my, blend, alpha);
                    *slot = Some(cur);
                }
            }
        }
        Timeline2D::PhysicsConstraint {
            constraint,
            channel,
            curve,
        } => {
            let range = match constraint {
                Some(c) => usize::from(*c)..(usize::from(*c) + 1),
                None => 0..skeleton.physics_constraints().len(),
            };
            let sampled = curve.sample_if_active(params.time);
            for idx in range {
                let (Some(data), Some(slot)) = (
                    skeleton.physics_constraints().get(idx),
                    state.physics_overrides.get_mut(idx),
                ) else {
                    continue;
                };
                if constraint.is_none()
                    && ((*channel == PhysicsChannel2D::Wind && !data.wind_global)
                        || (*channel == PhysicsChannel2D::Gravity && !data.gravity_global))
                {
                    continue;
                }
                let prop = PropertyId2D::new(PHYSICS_CHANNEL, idx as u16, *channel as u16);
                let alpha = params.alpha_for(prop);
                if alpha <= 0.0 {
                    continue;
                }
                let mut cur = slot.unwrap_or_else(|| PhysicsConstraintOverride2D::from_data(data));
                match sampled {
                    None => {
                        if params.requested_blend == TrackMixBlend::Setup {
                            set_physics_channel(&mut cur, *channel, get_physics_setup(data, *channel));
                            *slot = Some(cur);
                        }
                    }
                    Some([val]) => {
                        let blend = resolve_blend(params.requested_blend, touched, prop);
                        let setup_v = get_physics_setup(data, *channel);
                        let cur_v = get_physics_override(&cur, *channel);
                        set_physics_channel(
                            &mut cur,
                            *channel,
                            blend_absolute_scalar(cur_v, setup_v, val, blend, alpha),
                        );
                        *slot = Some(cur);
                    }
                }
            }
        }
        Timeline2D::PhysicsConstraintReset(reset) => {
            if !params.cursor_moved || params.full_alpha <= 0.0 {
                return;
            }
            if crossed_any_timestamp(
                &reset.times,
                params.prev_raw_cursor,
                params.raw_cursor,
                clip_duration,
                params.loop_mode,
            ) {
                match reset.constraint {
                    Some(idx) => {
                        if let Some(ps) = state.physics_states.get_mut(usize::from(idx)) {
                            ps.reset();
                        }
                    }
                    None => state.reset_physics(),
                }
            }
        }
        _ => {}
    }
}

fn apply_ik_timeline(
    skeleton: &Skeleton2D,
    ik: &IKConstraintTimeline2D,
    state: &mut SkeletonConstraintState2D,
    touched: &mut HashSet<PropertyId2D>,
    params: &TimelineApplyParams<'_>,
) {
    let idx = usize::from(ik.constraint);
    let (Some(data), Some(slot)) = (skeleton.ik_constraints().get(idx), state.ik_overrides.get_mut(idx)) else {
        return;
    };
    let prop = PropertyId2D::new(prop_kind::IK_CONSTRAINT, ik.constraint, 0);
    let alpha = params.alpha_for(prop);
    if alpha <= 0.0 {
        return;
    }
    match ik.sample_if_active(params.time) {
        None => {
            if params.requested_blend == TrackMixBlend::Setup {
                *slot = Some(IKConstraintOverride2D::from_data(data));
            }
        }
        Some(sampled) => {
            let blend = resolve_blend(params.requested_blend, touched, prop);
            let cur = slot.unwrap_or_else(|| IKConstraintOverride2D::from_data(data));
            let (bend_direction, compress, stretch) = if blend == TrackMixBlend::Add {
                (cur.bend_direction, cur.compress, cur.stretch)
            } else {
                (sampled.bend_direction, sampled.compress, sampled.stretch)
            };
            *slot = Some(IKConstraintOverride2D {
                mix: blend_absolute_scalar(cur.mix, data.mix, sampled.mix, blend, alpha),
                softness: blend_absolute_scalar(cur.softness, data.softness, sampled.softness, blend, alpha).max(0.0),
                bend_direction,
                compress,
                stretch,
            });
        }
    }
}

fn get_physics_setup(data: &crate::skeleton::PhysicsConstraintData2D, ch: PhysicsChannel2D) -> f32 {
    match ch {
        PhysicsChannel2D::Inertia => data.inertia,
        PhysicsChannel2D::Strength => data.strength,
        PhysicsChannel2D::Damping => data.damping,
        PhysicsChannel2D::Mass => {
            if data.mass_inverse > 1e-6 {
                1.0 / data.mass_inverse
            } else {
                0.0
            }
        }
        PhysicsChannel2D::Wind => data.wind,
        PhysicsChannel2D::Gravity => data.gravity,
        PhysicsChannel2D::Mix => data.mix,
    }
}

fn get_physics_override(ov: &PhysicsConstraintOverride2D, ch: PhysicsChannel2D) -> f32 {
    match ch {
        PhysicsChannel2D::Inertia => ov.inertia,
        PhysicsChannel2D::Strength => ov.strength,
        PhysicsChannel2D::Damping => ov.damping,
        PhysicsChannel2D::Mass => {
            if ov.mass_inverse > 1e-6 {
                1.0 / ov.mass_inverse
            } else {
                0.0
            }
        }
        PhysicsChannel2D::Wind => ov.wind,
        PhysicsChannel2D::Gravity => ov.gravity,
        PhysicsChannel2D::Mix => ov.mix,
    }
}

fn set_physics_channel(ov: &mut PhysicsConstraintOverride2D, ch: PhysicsChannel2D, val: f32) {
    match ch {
        PhysicsChannel2D::Inertia => ov.inertia = val,
        PhysicsChannel2D::Strength => ov.strength = val,
        PhysicsChannel2D::Damping => ov.damping = val,
        PhysicsChannel2D::Mass => {
            ov.mass_inverse = if val > 1e-6 { 1.0 / val } else { 0.0 };
        }
        PhysicsChannel2D::Wind => ov.wind = val,
        PhysicsChannel2D::Gravity => ov.gravity = val,
        PhysicsChannel2D::Mix => ov.mix = val,
    }
}

fn crossed_any_timestamp(times: &[f32], previous: f32, cursor: f32, duration: f32, loop_mode: LoopMode) -> bool {
    if duration <= 0.0 || previous == cursor || times.is_empty() {
        return false;
    }
    match loop_mode {
        LoopMode::Once => {
            let (from, to) = (previous.clamp(0.0, duration), cursor.clamp(0.0, duration));
            if to > from {
                any_timestamp_in_closed_open_or_start(times, from, to, previous == 0.0)
            } else if to < from {
                times.iter().any(|&pt| to <= pt && pt < from)
            } else {
                false
            }
        }
        LoopMode::Loop => times.iter().any(|&pt| {
            periodic_crossed(previous, cursor, duration, pt) || (previous == 0.0 && pt == 0.0 && cursor > 0.0)
        }),
        LoopMode::PingPong => {
            let period = 2.0 * duration;
            times.iter().any(|&pt| {
                (previous == 0.0 && pt == 0.0 && cursor > 0.0)
                    || periodic_crossed(previous, cursor, period, pt)
                    || periodic_crossed(previous, cursor, period, period - pt)
            })
        }
    }
}

fn periodic_crossed(previous: f32, cursor: f32, period: f32, point: f32) -> bool {
    let (low, high) = (previous.min(cursor), previous.max(cursor));
    if cursor > previous {
        point + ((high - point) / period).floor() * period > low
    } else {
        point + ((low - point) / period).ceil() * period < high
    }
}
