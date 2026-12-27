//! Animation timeline, deform, draw-order, and event conversion from Spine IR
//! to Acacia [`StoredAnimationClip2D`].

use std::collections::{BTreeMap, HashMap};

use acacia_animation_core::engine::animation_tag_new;
use acacia_animation_core::{AnimationTag, TagPayload};
use acacia_animation2d::skeleton::{PathConstraintData2D, PathPositionMode, PathSpacingMode};
use acacia_animation2d::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, Curve2D, CurveSegment2D, DeformKey2D, DeformTimeline2D, IKConstraintKey2D,
    IKConstraintTimeline2D, Keyframe2D, PhysicsConstraintResetTimeline2D, ScalarCurveSegment2D, SequenceKeyValue2D,
    SequenceTimeline2D, SteppedCurve2D, SteppedKey2D, StoredAnimationClip2D, Timeline2D,
};
use acacia_value::Value as AcaciaValue;
use glam::Vec2;

use crate::model::{
    SpineAnimation, SpineCurveKey, SpineCurveSegment, SpineData, SpineDeformKey, SpineDrawOrderKey, SpineEventData,
    SpineEventKey, SpineIKKey, SpineTimeline,
};

use super::{SpineConvertContext, SpineConvertError};

pub(super) fn convert_animation(
    anim: &SpineAnimation,
    data: &SpineData,
    ctx: &SpineConvertContext<'_>,
    deform_counts: &BTreeMap<(String, usize, String), usize>,
    slot_count: usize,
    path_constraints: &[PathConstraintData2D],
) -> Result<StoredAnimationClip2D, SpineConvertError> {
    let scale = ctx.scale;
    let mut timelines = Vec::with_capacity(anim.timelines.len());
    let mut duration = 0.0_f32;

    for tl in &anim.timelines {
        let converted = convert_timeline(tl, scale, deform_counts, slot_count, path_constraints)?;
        if let Ok(last) = converted.validate() {
            duration = duration.max(last);
        }
        timelines.push(converted);
    }

    let mut tags = Vec::with_capacity(anim.events.len());
    for event_key in &anim.events {
        let tag = convert_event_key(event_key, &data.events);
        duration = duration.max(event_key.time.max(0.0));
        tags.push(tag);
    }

    Ok(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: anim.name.clone(),
        skeleton: ctx.skeleton_id,
        duration,
        timelines,
        tags,
        sync_markers: Vec::new(),
    })
}

fn convert_timeline(
    tl: &SpineTimeline,
    scale: f32,
    deform_counts: &BTreeMap<(String, usize, String), usize>,
    slot_count: usize,
    path_constraints: &[PathConstraintData2D],
) -> Result<Timeline2D, SpineConvertError> {
    let deg_to_rad = core::f32::consts::PI / 180.0;
    match tl {
        SpineTimeline::BoneRotate { bone, keys } => Ok(Timeline2D::BoneRotate {
            bone: *bone as u16,
            curve: build_curve::<1>(keys, [deg_to_rad], "bone.rotate")?,
        }),
        SpineTimeline::BoneTranslate { bone, keys } => Ok(Timeline2D::BoneTranslate {
            bone: *bone as u16,
            curve: build_curve::<2>(keys, [scale, scale], "bone.translate")?,
        }),
        SpineTimeline::BoneTranslateX { bone, keys } => Ok(Timeline2D::BoneTranslateX {
            bone: *bone as u16,
            curve: build_curve::<1>(keys, [scale], "bone.translatex")?,
        }),
        SpineTimeline::BoneTranslateY { bone, keys } => Ok(Timeline2D::BoneTranslateY {
            bone: *bone as u16,
            curve: build_curve::<1>(keys, [scale], "bone.translatey")?,
        }),
        SpineTimeline::BoneScale { bone, keys } => Ok(Timeline2D::BoneScale {
            bone: *bone as u16,
            curve: build_curve::<2>(keys, [1.0, 1.0], "bone.scale")?,
        }),
        SpineTimeline::BoneScaleX { bone, keys } => Ok(Timeline2D::BoneScaleX {
            bone: *bone as u16,
            curve: build_curve::<1>(keys, [1.0], "bone.scalex")?,
        }),
        SpineTimeline::BoneScaleY { bone, keys } => Ok(Timeline2D::BoneScaleY {
            bone: *bone as u16,
            curve: build_curve::<1>(keys, [1.0], "bone.scaley")?,
        }),
        SpineTimeline::BoneShear { bone, keys } => Ok(Timeline2D::BoneShear {
            bone: *bone as u16,
            curve: build_curve::<2>(keys, [deg_to_rad, deg_to_rad], "bone.shear")?,
        }),
        SpineTimeline::BoneShearX { bone, keys } => Ok(Timeline2D::BoneShearX {
            bone: *bone as u16,
            curve: build_curve::<1>(keys, [deg_to_rad], "bone.shearx")?,
        }),
        SpineTimeline::BoneShearY { bone, keys } => Ok(Timeline2D::BoneShearY {
            bone: *bone as u16,
            curve: build_curve::<1>(keys, [deg_to_rad], "bone.sheary")?,
        }),
        SpineTimeline::BoneInherit { bone, keys } => {
            let stepped: Vec<_> = keys.iter().map(|&(t, m)| SteppedKey2D::new(t, m)).collect();
            let curve = SteppedCurve2D::from_keys(stepped).map_err(|d| SpineConvertError::InvalidCurve {
                context: "bone.inherit",
                detail: d.to_owned(),
            })?;
            Ok(Timeline2D::BoneInherit {
                bone: *bone as u16,
                curve,
            })
        }
        SpineTimeline::SlotAttachment { slot, keys } => {
            let stepped: Vec<_> = keys.iter().map(|(t, a)| SteppedKey2D::new(*t, a.clone())).collect();
            let curve = SteppedCurve2D::from_keys(stepped).map_err(|d| SpineConvertError::InvalidCurve {
                context: "slot.attachment",
                detail: d.to_owned(),
            })?;
            Ok(Timeline2D::SlotAttachment {
                slot: *slot as u16,
                curve,
            })
        }
        SpineTimeline::SlotRgba { slot, keys } => Ok(Timeline2D::SlotRgba {
            slot: *slot as u16,
            curve: build_curve::<4>(keys, [1.0; 4], "slot.rgba")?,
        }),
        SpineTimeline::SlotRgb { slot, keys } => Ok(Timeline2D::SlotRgb {
            slot: *slot as u16,
            curve: build_curve::<3>(keys, [1.0; 3], "slot.rgb")?,
        }),
        SpineTimeline::SlotAlpha { slot, keys } => Ok(Timeline2D::SlotAlpha {
            slot: *slot as u16,
            curve: build_curve::<1>(keys, [1.0], "slot.alpha")?,
        }),
        SpineTimeline::SlotRgba2 { slot, keys } => Ok(Timeline2D::SlotRgba2 {
            slot: *slot as u16,
            curve: build_curve::<7>(keys, [1.0; 7], "slot.rgba2")?,
        }),
        SpineTimeline::SlotRgb2 { slot, keys } => Ok(Timeline2D::SlotRgb2 {
            slot: *slot as u16,
            curve: build_curve::<6>(keys, [1.0; 6], "slot.rgb2")?,
        }),
        SpineTimeline::IK { constraint, keys } => Ok(Timeline2D::IKConstraint(convert_ik_timeline(
            *constraint as u16,
            keys,
            scale,
        )?)),
        SpineTimeline::Transform { constraint, keys } => Ok(Timeline2D::TransformConstraint {
            constraint: *constraint as u16,
            curve: build_curve::<6>(keys, [1.0; 6], "transform")?,
        }),
        SpineTimeline::PathPosition { constraint, keys } => {
            let pos_scale = path_constraints
                .get(*constraint)
                .filter(|c| c.position_mode == PathPositionMode::Fixed)
                .map_or(1.0, |_| scale);
            Ok(Timeline2D::PathConstraintPosition {
                constraint: *constraint as u16,
                curve: build_curve::<1>(keys, [pos_scale], "path.position")?,
            })
        }
        SpineTimeline::PathSpacing { constraint, keys } => {
            let sp_scale = path_constraints
                .get(*constraint)
                .filter(|c| matches!(c.spacing_mode, PathSpacingMode::Fixed | PathSpacingMode::Length))
                .map_or(1.0, |_| scale);
            Ok(Timeline2D::PathConstraintSpacing {
                constraint: *constraint as u16,
                curve: build_curve::<1>(keys, [sp_scale], "path.spacing")?,
            })
        }
        SpineTimeline::PathMix { constraint, keys } => Ok(Timeline2D::PathConstraintMix {
            constraint: *constraint as u16,
            curve: build_curve::<3>(keys, [1.0; 3], "path.mix")?,
        }),
        SpineTimeline::Physics {
            constraint,
            channel,
            keys,
        } => Ok(Timeline2D::PhysicsConstraint {
            constraint: constraint.map(|c| c as u16),
            channel: *channel,
            curve: build_curve::<1>(keys, [1.0], "physics")?,
        }),
        SpineTimeline::PhysicsReset { constraint, times } => {
            Ok(Timeline2D::PhysicsConstraintReset(PhysicsConstraintResetTimeline2D {
                constraint: constraint.map(|c| c as u16),
                times: times.clone(),
            }))
        }
        SpineTimeline::Deform {
            skin,
            slot,
            attachment,
            keys,
        } => {
            let bind_count = deform_counts
                .get(&(skin.clone(), *slot, attachment.clone()))
                .or_else(|| deform_counts.get(&("default".to_owned(), *slot, attachment.clone())))
                .copied()
                .ok_or_else(|| SpineConvertError::UnresolvedDeformTarget {
                    slot: *slot,
                    attachment: attachment.clone(),
                })?;
            Ok(Timeline2D::Deform(convert_deform_timeline(
                *slot as u16,
                if skin == "default" { None } else { Some(skin.clone()) },
                attachment.clone(),
                bind_count,
                keys,
                scale,
            )?))
        }
        SpineTimeline::Sequence {
            slot, attachment, keys, ..
        } => {
            let stepped: Vec<_> = keys
                .iter()
                .map(|k| {
                    SteppedKey2D::new(
                        k.time,
                        SequenceKeyValue2D {
                            mode: k.mode,
                            index: k.index,
                            delay: k.delay,
                        },
                    )
                })
                .collect();
            let curve = SteppedCurve2D::from_keys(stepped).map_err(|d| SpineConvertError::InvalidCurve {
                context: "sequence",
                detail: d.to_owned(),
            })?;
            Ok(Timeline2D::Sequence(SequenceTimeline2D {
                slot: *slot as u16,
                attachment: attachment.clone(),
                default_delay: 0.0,
                curve,
            }))
        }
        SpineTimeline::DrawOrder { keys } => Ok(Timeline2D::DrawOrder {
            curve: convert_draw_order(keys, slot_count)?,
        }),
    }
}

fn build_curve<const N: usize>(
    raw: &[SpineCurveKey],
    multipliers: [f32; N],
    context: &'static str,
) -> Result<Curve2D<N>, SpineConvertError> {
    let mut keys = Vec::with_capacity(raw.len());
    for (idx, key) in raw.iter().enumerate() {
        if key.values.len() != N {
            return Err(SpineConvertError::InvalidCurve {
                context,
                detail: format!("expected {N} values, got {}", key.values.len()),
            });
        }
        let values = core::array::from_fn(|c| key.values[c] * multipliers[c]);
        let next_time = raw.get(idx + 1).map(|k| k.time);
        let curve = convert_curve_segment(&key.curve, key.time, next_time, multipliers, context)?;
        keys.push(Keyframe2D {
            time: key.time,
            values,
            curve,
        });
    }
    Curve2D::new(keys).map_err(|d| SpineConvertError::InvalidCurve {
        context,
        detail: d.to_owned(),
    })
}

fn convert_curve_segment<const N: usize>(
    segment: &SpineCurveSegment,
    t0: f32,
    t1: Option<f32>,
    multipliers: [f32; N],
    context: &'static str,
) -> Result<CurveSegment2D<N>, SpineConvertError> {
    match segment {
        SpineCurveSegment::Linear => Ok(CurveSegment2D::Linear),
        SpineCurveSegment::Stepped => Ok(CurveSegment2D::Stepped),
        SpineCurveSegment::Bezier(handles) => {
            if handles.len() != N {
                return Err(SpineConvertError::InvalidCurve {
                    context,
                    detail: format!("expected {N} Bezier channels, got {}", handles.len()),
                });
            }
            let arr = core::array::from_fn(|c| {
                let [cx1, cy1, cx2, cy2] = handles[c];
                let (cx1, cx2) = match t1 {
                    Some(end) => (cx1.clamp(t0, end), cx2.clamp(t0, end)),
                    None => (cx1, cx2),
                };
                [cx1, cy1 * multipliers[c], cx2, cy2 * multipliers[c]]
            });
            Ok(CurveSegment2D::Bezier(arr))
        }
    }
}

fn convert_ik_timeline(
    constraint: u16,
    raw: &[SpineIKKey],
    scale: f32,
) -> Result<IKConstraintTimeline2D, SpineConvertError> {
    let mut keys = Vec::with_capacity(raw.len());
    for (idx, k) in raw.iter().enumerate() {
        let next_time = raw.get(idx + 1).map(|n| n.time);
        let curve = convert_curve_segment(&k.curve, k.time, next_time, [1.0, scale], "ik")?;
        keys.push(IKConstraintKey2D {
            time: k.time,
            mix: k.mix,
            softness: k.softness * scale,
            bend_direction: k.bend_direction,
            compress: k.compress,
            stretch: k.stretch,
            curve,
        });
    }
    Ok(IKConstraintTimeline2D { constraint, keys })
}

fn convert_deform_timeline(
    slot: u16,
    skin: Option<String>,
    attachment: String,
    bind_count: usize,
    raw: &[SpineDeformKey],
    scale: f32,
) -> Result<DeformTimeline2D, SpineConvertError> {
    let flat_len = bind_count * 2;
    let mut keys = Vec::with_capacity(raw.len());
    for (idx, k) in raw.iter().enumerate() {
        let mut flat = vec![0.0_f32; flat_len];
        for (i, &val) in k.deltas.iter().enumerate() {
            if let Some(target) = flat.get_mut(k.float_offset + i) {
                *target = val * scale;
            }
        }
        let pairs: Vec<Vec2> = flat.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)).collect();
        let first_nz = pairs.iter().position(|v| *v != Vec2::ZERO);
        let (offset, deltas) = match first_nz {
            None => (0u16, Vec::new()),
            Some(start) => {
                let end = pairs.iter().rposition(|v| *v != Vec2::ZERO).unwrap_or(start);
                (start as u16, pairs[start..=end].to_vec())
            }
        };
        let next_time = raw.get(idx + 1).map(|n| n.time);
        let curve: ScalarCurveSegment2D = convert_curve_segment(&k.curve, k.time, next_time, [1.0], "deform")?;
        keys.push(DeformKey2D {
            time: k.time,
            offset,
            deltas,
            curve,
        });
    }
    Ok(DeformTimeline2D {
        slot,
        skin,
        attachment,
        vertex_count: bind_count as u16,
        keys,
    })
}

fn convert_draw_order(
    raw: &[SpineDrawOrderKey],
    slot_count: usize,
) -> Result<SteppedCurve2D<Option<Vec<u16>>>, SpineConvertError> {
    let mut keys = Vec::with_capacity(raw.len());
    for k in raw {
        if k.offsets.is_empty() {
            keys.push(SteppedKey2D::new(k.time, None));
            continue;
        }
        let mut order: Vec<Option<u16>> = vec![None; slot_count];
        let mut unchanged = Vec::with_capacity(slot_count);
        let mut original_idx = 0usize;
        for &(slot, offset) in &k.offsets {
            if slot >= slot_count {
                return Err(SpineConvertError::InvalidDrawOrder { slot, offset });
            }
            while original_idx < slot {
                unchanged.push(original_idx as u16);
                original_idx += 1;
            }
            let target = (slot as i64) + i64::from(offset);
            if target < 0 || target >= slot_count as i64 {
                return Err(SpineConvertError::InvalidDrawOrder { slot, offset });
            }
            let target_idx = target as usize;
            if order[target_idx].is_some() {
                return Err(SpineConvertError::InvalidDrawOrder { slot, offset });
            }
            order[target_idx] = Some(slot as u16);
            original_idx = slot + 1;
        }
        while original_idx < slot_count {
            unchanged.push(original_idx as u16);
            original_idx += 1;
        }
        let mut unchanged_iter = unchanged.into_iter();
        let mut resolved = Vec::with_capacity(slot_count);
        for entry in order {
            match entry {
                Some(s) => resolved.push(s),
                None => {
                    let s = unchanged_iter
                        .next()
                        .ok_or(SpineConvertError::InvalidDrawOrder { slot: 0, offset: 0 })?;
                    resolved.push(s);
                }
            }
        }
        keys.push(SteppedKey2D::new(k.time, Some(resolved)));
    }
    SteppedCurve2D::from_keys(keys).map_err(|d| SpineConvertError::InvalidCurve {
        context: "drawOrder",
        detail: d.to_owned(),
    })
}

fn convert_event_key(key: &SpineEventKey, events: &[SpineEventData]) -> AnimationTag {
    let base = &events[key.event_index];
    let mut map: HashMap<String, AcaciaValue> = HashMap::new();
    if key.int_value != 0 {
        map.insert("int".to_owned(), AcaciaValue::Int(i64::from(key.int_value)));
    }
    if key.float_value != 0.0 {
        map.insert("float".to_owned(), AcaciaValue::Float(f64::from(key.float_value)));
    }
    if !key.string_value.is_empty() {
        map.insert("string".to_owned(), AcaciaValue::String(key.string_value.clone()));
    }
    if !base.audio_path.is_empty() {
        map.insert("audio".to_owned(), AcaciaValue::String(base.audio_path.clone()));
        map.insert("volume".to_owned(), AcaciaValue::Float(f64::from(key.volume)));
        map.insert("balance".to_owned(), AcaciaValue::Float(f64::from(key.balance)));
    }
    let payload = if map.is_empty() {
        TagPayload::None
    } else {
        TagPayload::Map(map)
    };
    animation_tag_new(base.name.clone(), key.time, key.time, payload)
}
