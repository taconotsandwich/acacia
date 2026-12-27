//! Timeline deserialization and field-path validation for `AnimationClip2D`.

use acacia_animation2d::skeleton::{
    BoneInheritMode, MAX_ATTACHMENT_VERTICES_2D, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_SLOTS_2D,
};
use acacia_animation2d::tracks::{
    Curve2D, CurveSegment2D, DeformKey2D, DeformTimeline2D, IKConstraintKey2D, IKConstraintTimeline2D, Keyframe2D,
    PhysicsChannel2D, PhysicsConstraintResetTimeline2D, ScalarCurveSegment2D, SequenceKeyValue2D, SequenceMode2D,
    SequenceTimeline2D, SteppedCurve2D, SteppedKey2D, Timeline2D, validate_bezier_handles_2d,
};
use acacia_asset::AssetRegistryError;
use acacia_import_core::authored_enum::{Variant, deserialize};
use acacia_import_core::typed_data::field_error;
use serde::Deserialize;

use crate::skin_document::{bone_inherit_mode, ensure_finite, vec2_from_array};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum CurveSegmentRaw {
    Named(String),
    SingleBezier([f32; 4]),
    MultiBezier(Vec<[f32; 4]>),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CurveKeyDoc {
    time: f32,
    values: Vec<f32>,
    #[serde(default)]
    curve: Option<CurveSegmentRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoneInheritKeyDoc {
    time: f32,
    #[serde(deserialize_with = "bone_inherit_mode")]
    value: BoneInheritMode,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SlotAttachmentKeyDoc {
    time: f32,
    #[serde(default)]
    value: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DrawOrderKeyDoc {
    time: f32,
    #[serde(default)]
    order: Option<Vec<u16>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeformKeyDoc {
    time: f32,
    #[serde(default)]
    offset: u16,
    #[serde(default)]
    deltas: Vec<[f32; 2]>,
    #[serde(default)]
    curve: Option<CurveSegmentRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SequenceKeyDoc {
    time: f32,
    #[serde(default, deserialize_with = "sequence_mode")]
    mode: SequenceMode2D,
    #[serde(default)]
    index: u32,
    #[serde(default)]
    delay: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IKKeyDoc {
    time: f32,
    #[serde(default = "default_one")]
    mix: f32,
    #[serde(default)]
    softness: f32,
    #[serde(default = "default_bend_positive")]
    bend_direction: i8,
    #[serde(default)]
    compress: bool,
    #[serde(default)]
    stretch: bool,
    #[serde(default)]
    curve: Option<CurveSegmentRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Timeline2DDocument {
    BoneRotate {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneTranslate {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneTranslateX {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneTranslateY {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneScale {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneScaleX {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneScaleY {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneShear {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneShearX {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneShearY {
        bone: u16,
        keys: Vec<CurveKeyDoc>,
    },
    BoneInherit {
        bone: u16,
        keys: Vec<BoneInheritKeyDoc>,
    },
    SlotAttachment {
        slot: u16,
        keys: Vec<SlotAttachmentKeyDoc>,
    },
    SlotRgba {
        slot: u16,
        keys: Vec<CurveKeyDoc>,
    },
    SlotRgb {
        slot: u16,
        keys: Vec<CurveKeyDoc>,
    },
    SlotAlpha {
        slot: u16,
        keys: Vec<CurveKeyDoc>,
    },
    SlotRgba2 {
        slot: u16,
        keys: Vec<CurveKeyDoc>,
    },
    SlotRgb2 {
        slot: u16,
        keys: Vec<CurveKeyDoc>,
    },
    Deform {
        slot: u16,
        #[serde(default)]
        skin: Option<String>,
        attachment: String,
        vertex_count: u16,
        keys: Vec<DeformKeyDoc>,
    },
    Sequence {
        slot: u16,
        attachment: String,
        #[serde(default)]
        default_delay: f32,
        keys: Vec<SequenceKeyDoc>,
    },
    DrawOrder {
        keys: Vec<DrawOrderKeyDoc>,
    },
    #[serde(rename = "ik_constraint")]
    IKConstraint {
        constraint: u16,
        keys: Vec<IKKeyDoc>,
    },
    TransformConstraint {
        constraint: u16,
        keys: Vec<CurveKeyDoc>,
    },
    PathConstraintPosition {
        constraint: u16,
        keys: Vec<CurveKeyDoc>,
    },
    PathConstraintSpacing {
        constraint: u16,
        keys: Vec<CurveKeyDoc>,
    },
    PathConstraintMix {
        constraint: u16,
        keys: Vec<CurveKeyDoc>,
    },
    PhysicsConstraint {
        #[serde(default)]
        constraint: Option<u16>,
        #[serde(deserialize_with = "physics_channel")]
        channel: PhysicsChannel2D,
        keys: Vec<CurveKeyDoc>,
    },
    PhysicsConstraintReset {
        #[serde(default)]
        constraint: Option<u16>,
        times: Vec<f32>,
    },
}

fn default_one() -> f32 {
    1.0
}

fn default_bend_positive() -> i8 {
    1
}

fn sequence_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<SequenceMode2D, D::Error> {
    use SequenceMode2D::{Hold, Loop, LoopReverse, Once, OnceReverse, PingPong, PingPongReverse};
    let variants: &[Variant<SequenceMode2D>] = &[
        ("Hold", Hold as i64, Hold),
        ("Once", Once as i64, Once),
        ("Loop", Loop as i64, Loop),
        ("PingPong", PingPong as i64, PingPong),
        ("OnceReverse", OnceReverse as i64, OnceReverse),
        ("LoopReverse", LoopReverse as i64, LoopReverse),
        ("PingPongReverse", PingPongReverse as i64, PingPongReverse),
    ];
    deserialize(deserializer, "SequenceMode2D", variants)
}

fn physics_channel<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<PhysicsChannel2D, D::Error> {
    use PhysicsChannel2D::{Damping, Gravity, Inertia, Mass, Mix, Strength, Wind};
    let variants: &[Variant<PhysicsChannel2D>] = &[
        ("Inertia", Inertia as i64, Inertia),
        ("Strength", Strength as i64, Strength),
        ("Damping", Damping as i64, Damping),
        ("Mass", Mass as i64, Mass),
        ("Wind", Wind as i64, Wind),
        ("Gravity", Gravity as i64, Gravity),
        ("Mix", Mix as i64, Mix),
    ];
    deserialize(deserializer, "PhysicsChannel2D", variants)
}

pub(super) fn build_timeline(
    doc: Timeline2DDocument,
    prefix: &str,
    duration: f32,
) -> Result<Timeline2D, AssetRegistryError> {
    let timeline = match doc {
        Timeline2DDocument::BoneRotate { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneRotate {
                bone,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneTranslate { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneTranslate {
                bone,
                curve: build_curve::<2>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneTranslateX { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneTranslateX {
                bone,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneTranslateY { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneTranslateY {
                bone,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneScale { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneScale {
                bone,
                curve: build_curve::<2>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneScaleX { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneScaleX {
                bone,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneScaleY { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneScaleY {
                bone,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneShear { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneShear {
                bone,
                curve: build_curve::<2>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneShearX { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneShearX {
                bone,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneShearY { bone, keys } => {
            check_bone_index(bone, prefix)?;
            Timeline2D::BoneShearY {
                bone,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::BoneInherit { bone, keys } => {
            check_bone_index(bone, prefix)?;
            let stepped = build_stepped_curve(keys, prefix, |k, _| Ok((k.time, k.value)))?;
            Timeline2D::BoneInherit { bone, curve: stepped }
        }
        Timeline2DDocument::SlotAttachment { slot, keys } => {
            check_slot_index(slot, prefix)?;
            let stepped = build_stepped_curve(keys, prefix, |k, key_field| {
                if k.value.as_ref().is_some_and(String::is_empty) {
                    return Err(field_error(
                        format!("{key_field}.value"),
                        "attachment name must not be empty when set",
                    ));
                }
                Ok((k.time, k.value))
            })?;
            Timeline2D::SlotAttachment { slot, curve: stepped }
        }
        Timeline2DDocument::SlotRgba { slot, keys } => {
            check_slot_index(slot, prefix)?;
            Timeline2D::SlotRgba {
                slot,
                curve: build_curve::<4>(keys, prefix, true)?,
            }
        }
        Timeline2DDocument::SlotRgb { slot, keys } => {
            check_slot_index(slot, prefix)?;
            Timeline2D::SlotRgb {
                slot,
                curve: build_curve::<3>(keys, prefix, true)?,
            }
        }
        Timeline2DDocument::SlotAlpha { slot, keys } => {
            check_slot_index(slot, prefix)?;
            Timeline2D::SlotAlpha {
                slot,
                curve: build_curve::<1>(keys, prefix, true)?,
            }
        }
        Timeline2DDocument::SlotRgba2 { slot, keys } => {
            check_slot_index(slot, prefix)?;
            Timeline2D::SlotRgba2 {
                slot,
                curve: build_curve::<7>(keys, prefix, true)?,
            }
        }
        Timeline2DDocument::SlotRgb2 { slot, keys } => {
            check_slot_index(slot, prefix)?;
            Timeline2D::SlotRgb2 {
                slot,
                curve: build_curve::<6>(keys, prefix, true)?,
            }
        }
        Timeline2DDocument::Deform {
            slot,
            skin,
            attachment,
            vertex_count,
            keys,
        } => Timeline2D::Deform(build_deform_timeline(
            slot,
            skin,
            attachment,
            vertex_count,
            keys,
            prefix,
        )?),
        Timeline2DDocument::Sequence {
            slot,
            attachment,
            default_delay,
            keys,
        } => Timeline2D::Sequence(build_sequence_timeline(slot, attachment, default_delay, keys, prefix)?),
        Timeline2DDocument::DrawOrder { keys } => {
            let stepped = build_stepped_curve(keys, prefix, |k, key_field| {
                if let Some(order) = &k.order {
                    validate_draw_order_permutation(order, &format!("{key_field}.order"))?;
                }
                Ok((k.time, k.order))
            })?;
            Timeline2D::DrawOrder { curve: stepped }
        }
        Timeline2DDocument::IKConstraint { constraint, keys } => {
            Timeline2D::IKConstraint(build_ik_timeline(constraint, keys, prefix)?)
        }
        Timeline2DDocument::TransformConstraint { constraint, keys } => {
            check_constraint_index(constraint, prefix)?;
            Timeline2D::TransformConstraint {
                constraint,
                curve: build_curve::<6>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::PathConstraintPosition { constraint, keys } => {
            check_constraint_index(constraint, prefix)?;
            Timeline2D::PathConstraintPosition {
                constraint,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::PathConstraintSpacing { constraint, keys } => {
            check_constraint_index(constraint, prefix)?;
            Timeline2D::PathConstraintSpacing {
                constraint,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::PathConstraintMix { constraint, keys } => {
            check_constraint_index(constraint, prefix)?;
            Timeline2D::PathConstraintMix {
                constraint,
                curve: build_curve::<3>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::PhysicsConstraint {
            constraint,
            channel,
            keys,
        } => {
            if let Some(c) = constraint {
                check_constraint_index(c, prefix)?;
            }
            Timeline2D::PhysicsConstraint {
                constraint,
                channel,
                curve: build_curve::<1>(keys, prefix, false)?,
            }
        }
        Timeline2DDocument::PhysicsConstraintReset { constraint, times } => {
            Timeline2D::PhysicsConstraintReset(build_physics_reset(constraint, times, prefix)?)
        }
    };

    let last_time = timeline.validate().map_err(|reason| field_error(prefix, reason))?;
    if last_time > duration + 1e-6 {
        return Err(field_error(
            prefix,
            format!("last keyframe at {last_time}s exceeds clip duration {duration}s"),
        ));
    }
    Ok(timeline)
}

fn check_bone_index(bone: u16, prefix: &str) -> Result<(), AssetRegistryError> {
    if usize::from(bone) >= MAX_BONES_2D {
        return Err(field_error(
            format!("{prefix}.bone"),
            format!("bone index {bone} exceeds maximum {MAX_BONES_2D}"),
        ));
    }
    Ok(())
}

fn check_slot_index(slot: u16, prefix: &str) -> Result<(), AssetRegistryError> {
    if usize::from(slot) >= MAX_SLOTS_2D {
        return Err(field_error(
            format!("{prefix}.slot"),
            format!("slot index {slot} exceeds maximum {MAX_SLOTS_2D}"),
        ));
    }
    Ok(())
}

fn check_constraint_index(constraint: u16, prefix: &str) -> Result<(), AssetRegistryError> {
    if usize::from(constraint) >= MAX_CONSTRAINTS_2D {
        return Err(field_error(
            format!("{prefix}.constraint"),
            format!("constraint index {constraint} exceeds maximum {MAX_CONSTRAINTS_2D}"),
        ));
    }
    Ok(())
}

fn parse_curve_segment<const N: usize>(
    raw: Option<CurveSegmentRaw>,
    field: &str,
) -> Result<CurveSegment2D<N>, AssetRegistryError> {
    let Some(raw) = raw else {
        return Ok(CurveSegment2D::Linear);
    };
    match raw {
        CurveSegmentRaw::Named(name) => match name.as_str() {
            "linear" | "Linear" => Ok(CurveSegment2D::Linear),
            "stepped" | "Stepped" => Ok(CurveSegment2D::Stepped),
            other => Err(field_error(
                field,
                format!("unknown curve segment '{other}'; expected linear, stepped, or Bezier handles"),
            )),
        },
        CurveSegmentRaw::SingleBezier(handles) => {
            if N != 1 {
                return Err(field_error(
                    field,
                    format!("expected {N} Bezier handle arrays for {N}-channel timeline"),
                ));
            }
            let arr: [[f32; 4]; N] = vec![handles]
                .try_into()
                .map_err(|_| field_error(field, "invalid Bezier handle count"))?;
            Ok(CurveSegment2D::Bezier(arr))
        }
        CurveSegmentRaw::MultiBezier(list) => {
            let len = list.len();
            let arr: [[f32; 4]; N] = list
                .try_into()
                .map_err(|_| field_error(field, format!("expected {N} Bezier handle arrays, got {len}")))?;
            Ok(CurveSegment2D::Bezier(arr))
        }
    }
}

fn build_curve<const N: usize>(
    raw_keys: Vec<CurveKeyDoc>,
    prefix: &str,
    unit_color: bool,
) -> Result<Curve2D<N>, AssetRegistryError> {
    if raw_keys.is_empty() {
        return Err(field_error(format!("{prefix}.keys"), "must contain at least one key"));
    }
    let mut keys = Vec::with_capacity(raw_keys.len());
    let mut prev_time: Option<f32> = None;
    for (idx, raw) in raw_keys.into_iter().enumerate() {
        let key_field = format!("{prefix}.keys[{idx}]");
        check_ascending_time(raw.time, &mut prev_time, &format!("{key_field}.time"))?;
        if raw.values.len() != N {
            return Err(field_error(
                format!("{key_field}.values"),
                format!("expected {N} channel values, got {}", raw.values.len()),
            ));
        }
        let mut values = [0.0_f32; N];
        for (ch, val) in raw.values.into_iter().enumerate() {
            if !val.is_finite() {
                return Err(field_error(format!("{key_field}.values[{ch}]"), "must be finite"));
            }
            if unit_color && !(0.0..=1.0).contains(&val) {
                return Err(field_error(
                    format!("{key_field}.values[{ch}]"),
                    "color channel must lie within 0..=1",
                ));
            }
            values[ch] = val;
        }
        let curve = parse_curve_segment::<N>(raw.curve, &format!("{key_field}.curve"))?;
        keys.push(Keyframe2D {
            time: raw.time,
            values,
            curve,
        });
    }
    for idx in 0..keys.len().saturating_sub(1) {
        if let CurveSegment2D::Bezier(handles) = &keys[idx].curve {
            for &ch in handles {
                validate_bezier_handles_2d(keys[idx].time, keys[idx + 1].time, ch)
                    .map_err(|reason| field_error(format!("{prefix}.keys[{idx}].curve"), reason))?;
            }
        }
    }
    Curve2D::new(keys).map_err(|reason| field_error(format!("{prefix}.keys"), reason))
}

fn build_stepped_curve<Doc, T>(
    raw_keys: Vec<Doc>,
    prefix: &str,
    mut map_key: impl FnMut(Doc, &str) -> Result<(f32, T), AssetRegistryError>,
) -> Result<SteppedCurve2D<T>, AssetRegistryError> {
    if raw_keys.is_empty() {
        return Err(field_error(format!("{prefix}.keys"), "must contain at least one key"));
    }
    let mut keys = Vec::with_capacity(raw_keys.len());
    let mut prev_time: Option<f32> = None;
    for (idx, raw) in raw_keys.into_iter().enumerate() {
        let key_field = format!("{prefix}.keys[{idx}]");
        let (time, value) = map_key(raw, &key_field)?;
        check_ascending_time(time, &mut prev_time, &format!("{key_field}.time"))?;
        keys.push(SteppedKey2D::new(time, value));
    }
    SteppedCurve2D::from_keys(keys).map_err(|reason| field_error(format!("{prefix}.keys"), reason))
}

fn check_ascending_time(time: f32, prev: &mut Option<f32>, field: &str) -> Result<(), AssetRegistryError> {
    if !time.is_finite() || time < 0.0 {
        return Err(field_error(field, "must be finite and >= 0"));
    }
    if let Some(p) = *prev
        && time <= p
    {
        return Err(field_error(field, "timestamps must be strictly ascending"));
    }
    *prev = Some(time);
    Ok(())
}

fn build_deform_timeline(
    slot: u16,
    skin: Option<String>,
    attachment: String,
    vertex_count: u16,
    raw_keys: Vec<DeformKeyDoc>,
    prefix: &str,
) -> Result<DeformTimeline2D, AssetRegistryError> {
    check_slot_index(slot, prefix)?;
    if skin.as_ref().is_some_and(String::is_empty) {
        return Err(field_error(format!("{prefix}.skin"), "must not be empty when set"));
    }
    if attachment.is_empty() {
        return Err(field_error(format!("{prefix}.attachment"), "must not be empty"));
    }
    let vcount = usize::from(vertex_count);
    if vcount == 0 || vcount > MAX_ATTACHMENT_VERTICES_2D {
        return Err(field_error(
            format!("{prefix}.vertex_count"),
            format!("must be in 1..={MAX_ATTACHMENT_VERTICES_2D}"),
        ));
    }
    if raw_keys.is_empty() {
        return Err(field_error(format!("{prefix}.keys"), "must contain at least one key"));
    }
    let mut keys = Vec::with_capacity(raw_keys.len());
    let mut prev_time: Option<f32> = None;
    for (idx, raw) in raw_keys.into_iter().enumerate() {
        let key_field = format!("{prefix}.keys[{idx}]");
        check_ascending_time(raw.time, &mut prev_time, &format!("{key_field}.time"))?;
        if usize::from(raw.offset) + raw.deltas.len() > vcount {
            return Err(field_error(
                format!("{key_field}.deltas"),
                format!(
                    "offset {} + deltas length {} exceeds vertex_count {vcount}",
                    raw.offset,
                    raw.deltas.len()
                ),
            ));
        }
        let mut deltas = Vec::with_capacity(raw.deltas.len());
        for (d_idx, delta) in raw.deltas.into_iter().enumerate() {
            deltas.push(vec2_from_array(delta, &format!("{key_field}.deltas[{d_idx}]"))?);
        }
        let curve: ScalarCurveSegment2D = parse_curve_segment::<1>(raw.curve, &format!("{key_field}.curve"))?;
        keys.push(DeformKey2D {
            time: raw.time,
            offset: raw.offset,
            deltas,
            curve,
        });
    }
    for idx in 0..keys.len().saturating_sub(1) {
        if let CurveSegment2D::Bezier([handles]) = keys[idx].curve {
            validate_bezier_handles_2d(keys[idx].time, keys[idx + 1].time, handles)
                .map_err(|reason| field_error(format!("{prefix}.keys[{idx}].curve"), reason))?;
        }
    }
    Ok(DeformTimeline2D {
        slot,
        skin,
        attachment,
        vertex_count,
        keys,
    })
}

fn build_sequence_timeline(
    slot: u16,
    attachment: String,
    default_delay: f32,
    raw_keys: Vec<SequenceKeyDoc>,
    prefix: &str,
) -> Result<SequenceTimeline2D, AssetRegistryError> {
    check_slot_index(slot, prefix)?;
    if attachment.is_empty() {
        return Err(field_error(format!("{prefix}.attachment"), "must not be empty"));
    }
    if !default_delay.is_finite() || default_delay < 0.0 {
        return Err(field_error(
            format!("{prefix}.default_delay"),
            "must be finite and >= 0",
        ));
    }
    let curve = build_stepped_curve(raw_keys, prefix, |k, key_field| {
        if !k.delay.is_finite() || k.delay < 0.0 {
            return Err(field_error(format!("{key_field}.delay"), "must be finite and >= 0"));
        }
        Ok((
            k.time,
            SequenceKeyValue2D {
                mode: k.mode,
                index: k.index,
                delay: k.delay,
            },
        ))
    })?;
    Ok(SequenceTimeline2D {
        slot,
        attachment,
        default_delay,
        curve,
    })
}

fn validate_draw_order_permutation(order: &[u16], field: &str) -> Result<(), AssetRegistryError> {
    if order.is_empty() || order.len() > MAX_SLOTS_2D {
        return Err(field_error(
            field,
            format!("permutation length must be in 1..={MAX_SLOTS_2D}"),
        ));
    }
    let mut seen = vec![false; order.len()];
    for (idx, &slot) in order.iter().enumerate() {
        let s = usize::from(slot);
        if s >= order.len() || seen[s] {
            return Err(field_error(
                format!("{field}[{idx}]"),
                format!("slot {slot} is duplicated or out of range for permutation"),
            ));
        }
        seen[s] = true;
    }
    Ok(())
}

fn build_ik_timeline(
    constraint: u16,
    raw_keys: Vec<IKKeyDoc>,
    prefix: &str,
) -> Result<IKConstraintTimeline2D, AssetRegistryError> {
    check_constraint_index(constraint, prefix)?;
    if raw_keys.is_empty() {
        return Err(field_error(format!("{prefix}.keys"), "must contain at least one key"));
    }
    let mut keys = Vec::with_capacity(raw_keys.len());
    let mut prev_time: Option<f32> = None;
    for (idx, raw) in raw_keys.into_iter().enumerate() {
        let key_field = format!("{prefix}.keys[{idx}]");
        check_ascending_time(raw.time, &mut prev_time, &format!("{key_field}.time"))?;
        let mix = ensure_finite(raw.mix, &format!("{key_field}.mix"))?;
        let softness = ensure_finite(raw.softness, &format!("{key_field}.softness"))?;
        if softness < 0.0 {
            return Err(field_error(format!("{key_field}.softness"), "must be >= 0"));
        }
        if raw.bend_direction != -1 && raw.bend_direction != 1 {
            return Err(field_error(format!("{key_field}.bend_direction"), "must be -1 or 1"));
        }
        let curve = parse_curve_segment::<2>(raw.curve, &format!("{key_field}.curve"))?;
        keys.push(IKConstraintKey2D {
            time: raw.time,
            mix,
            softness,
            bend_direction: raw.bend_direction,
            compress: raw.compress,
            stretch: raw.stretch,
            curve,
        });
    }
    for idx in 0..keys.len().saturating_sub(1) {
        if let CurveSegment2D::Bezier(handles) = &keys[idx].curve {
            for &ch in handles {
                validate_bezier_handles_2d(keys[idx].time, keys[idx + 1].time, ch)
                    .map_err(|reason| field_error(format!("{prefix}.keys[{idx}].curve"), reason))?;
            }
        }
    }
    Ok(IKConstraintTimeline2D { constraint, keys })
}

fn build_physics_reset(
    constraint: Option<u16>,
    times: Vec<f32>,
    prefix: &str,
) -> Result<PhysicsConstraintResetTimeline2D, AssetRegistryError> {
    if let Some(c) = constraint {
        check_constraint_index(c, prefix)?;
    }
    if times.is_empty() {
        return Err(field_error(
            format!("{prefix}.times"),
            "must contain at least one timestamp",
        ));
    }
    let mut prev: Option<f32> = None;
    for (idx, &t) in times.iter().enumerate() {
        check_ascending_time(t, &mut prev, &format!("{prefix}.times[{idx}]"))?;
    }
    Ok(PhysicsConstraintResetTimeline2D { constraint, times })
}
