//! Spine 4.2 `.skel` binary animation timeline deserialization.

use acacia_animation2d::skeleton::MAX_ATTACHMENT_VERTICES_2D;
use acacia_animation2d::tracks::{MAX_CLIP_TIMELINES_2D, PhysicsChannel2D, SequenceMode2D};

use crate::model::{
    SpineAnimation, SpineCurveKey, SpineCurveSegment, SpineDeformKey, SpineDrawOrderKey, SpineEventData, SpineEventKey,
    SpineFormatError, SpineIKKey, SpineSequenceKey, SpineSkin, SpineTimeline,
};

use super::{BinaryReader, MAX_ANIMATIONS};

const MAX_KEYFRAMES: usize = 65_536;

#[allow(clippy::too_many_arguments)]
pub(super) fn read_animations(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
    slot_count: usize,
    ik_count: usize,
    tf_count: usize,
    path_count: usize,
    phys_count: usize,
    skins: &[SpineSkin],
    events: &[SpineEventData],
) -> Result<Vec<SpineAnimation>, SpineFormatError> {
    let count = reader.read_count("animations", MAX_ANIMATIONS)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.read_string("animation.name")?.unwrap_or_default();
        let _hint_timelines = reader.read_count("animation.timelines_hint", MAX_CLIP_TIMELINES_2D)?;
        let mut timelines = Vec::new();
        read_slot_timelines(reader, slot_count, &mut timelines)?;
        read_bone_timelines(reader, bone_count, &mut timelines)?;
        read_ik_timelines(reader, ik_count, &mut timelines)?;
        read_transform_timelines(reader, tf_count, &mut timelines)?;
        read_path_timelines(reader, path_count, &mut timelines)?;
        read_physics_timelines(reader, phys_count, &mut timelines)?;
        read_attachment_timelines(reader, skins, slot_count, &mut timelines)?;
        read_draw_order_timeline(reader, slot_count, &mut timelines)?;
        let anim_events = read_event_timeline(reader, events)?;
        out.push(SpineAnimation {
            name,
            timelines,
            events: anim_events,
        });
    }
    Ok(out)
}

fn read_slot_timelines(
    reader: &mut BinaryReader<'_>,
    slot_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let num_slots = reader.read_count("anim.slots", slot_count)?;
    for _ in 0..num_slots {
        let slot = reader.read_index("anim.slot", slot_count)?;
        let t_count = reader.read_count("anim.slot.timelines", MAX_CLIP_TIMELINES_2D)?;
        for _ in 0..t_count {
            let kind = reader.read_u8("anim.slot.timeline_type")?;
            let frame_count = reader.read_count("anim.slot.frames", MAX_KEYFRAMES)?;
            match kind {
                0 => {
                    let mut keys = Vec::with_capacity(frame_count);
                    for _ in 0..frame_count {
                        let time = reader.read_f32_be("slot.att.time")?;
                        let name = reader.read_string_ref("slot.att.name")?;
                        keys.push((time, name));
                    }
                    out.push(SpineTimeline::SlotAttachment { slot, keys });
                }
                1 => {
                    let _beziers = reader.read_count("slot.rgba.beziers", MAX_KEYFRAMES * 4)?;
                    let keys = read_color_curve(reader, frame_count, 4, |r| Ok(r.read_rgba("slot.rgba")?.to_vec()))?;
                    out.push(SpineTimeline::SlotRgba { slot, keys });
                }
                2 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "slot rgb timelines",
                    });
                }
                3 => {
                    let _beziers = reader.read_count("slot.rgba2.beziers", MAX_KEYFRAMES * 7)?;
                    let keys = read_color_curve(reader, frame_count, 7, |r| {
                        let l = r.read_rgba("slot.rgba2.light")?;
                        let d = r.read_rgb("slot.rgba2.dark")?;
                        Ok(vec![l[0], l[1], l[2], l[3], d[0], d[1], d[2]])
                    })?;
                    out.push(SpineTimeline::SlotRgba2 { slot, keys });
                }
                4 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "slot rgb2 timelines",
                    });
                }
                5 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "slot alpha timelines",
                    });
                }
                other => {
                    return Err(SpineFormatError::InvalidDiscriminant {
                        kind: "SlotTimelineType",
                        value: u32::from(other),
                    });
                }
            }
        }
    }
    Ok(())
}

fn read_bone_timelines(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let num_bones = reader.read_count("anim.bones", bone_count)?;
    for _ in 0..num_bones {
        let bone = reader.read_index("anim.bone", bone_count)?;
        let t_count = reader.read_count("anim.bone.timelines", MAX_CLIP_TIMELINES_2D)?;
        for _ in 0..t_count {
            let kind = reader.read_u8("anim.bone.timeline_type")?;
            let frame_count = reader.read_count("anim.bone.frames", MAX_KEYFRAMES)?;
            match kind {
                5 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "bone scalex timelines",
                    });
                }
                6 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "bone scaley timelines",
                    });
                }
                8 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "bone shearx timelines",
                    });
                }
                9 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "bone sheary timelines",
                    });
                }
                10 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "bone inherit timelines",
                    });
                }
                _ => {}
            }
            let channels = match kind {
                0 | 2 | 3 => 1,
                1 | 4 | 7 => 2,
                other => {
                    return Err(SpineFormatError::InvalidDiscriminant {
                        kind: "BoneTimelineType",
                        value: u32::from(other),
                    });
                }
            };
            let _beziers = reader.read_count("anim.bone.beziers", MAX_KEYFRAMES * channels)?;
            let keys = read_float_curve(reader, frame_count, channels)?;
            let tl = match kind {
                0 => SpineTimeline::BoneRotate { bone, keys },
                1 => SpineTimeline::BoneTranslate { bone, keys },
                2 => SpineTimeline::BoneTranslateX { bone, keys },
                3 => SpineTimeline::BoneTranslateY { bone, keys },
                4 => SpineTimeline::BoneScale { bone, keys },
                _ => SpineTimeline::BoneShear { bone, keys },
            };
            out.push(tl);
        }
    }
    Ok(())
}

fn read_ik_timelines(
    reader: &mut BinaryReader<'_>,
    ik_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let count = reader.read_count("anim.ik", ik_count)?;
    for _ in 0..count {
        let constraint = reader.read_index("anim.ik.constraint", ik_count)?;
        let frame_count = reader.read_count("anim.ik.frames", MAX_KEYFRAMES)?;
        let _beziers = reader.read_count("anim.ik.beziers", MAX_KEYFRAMES * 2)?;
        let mut keys: Vec<SpineIKKey> = Vec::with_capacity(frame_count);
        for idx in 0..frame_count {
            let flags = reader.read_u8("ik.frame.flags")?;
            let time = reader.read_f32_be("ik.frame.time")?;
            let mix = if (flags & 1) != 0 {
                if (flags & 2) != 0 {
                    reader.read_f32_be("ik.frame.mix")?
                } else {
                    1.0
                }
            } else {
                0.0
            };
            let softness = if (flags & 4) != 0 {
                reader.read_f32_be("ik.frame.softness")?
            } else {
                0.0
            };
            let bend_direction = if (flags & 8) != 0 { 1 } else { -1 };
            let compress = (flags & 16) != 0;
            let stretch = (flags & 32) != 0;
            if idx > 0 {
                let stepped = (flags & 64) != 0;
                let bezier = (flags & 128) != 0;
                if stepped && bezier {
                    return Err(SpineFormatError::InvalidDiscriminant {
                        kind: "IKCurveFlags",
                        value: u32::from(flags),
                    });
                }
                keys[idx - 1].curve = if stepped {
                    SpineCurveSegment::Stepped
                } else if bezier {
                    read_bezier_handles(reader, 2)?
                } else {
                    SpineCurveSegment::Linear
                };
            }
            keys.push(SpineIKKey {
                time,
                mix,
                softness,
                bend_direction,
                compress,
                stretch,
                curve: SpineCurveSegment::Linear,
            });
        }
        out.push(SpineTimeline::IK { constraint, keys });
    }
    Ok(())
}

fn read_transform_timelines(
    reader: &mut BinaryReader<'_>,
    tf_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let count = reader.read_count("anim.transform", tf_count)?;
    for _ in 0..count {
        let constraint = reader.read_index("anim.transform.constraint", tf_count)?;
        let frame_count = reader.read_count("anim.transform.frames", MAX_KEYFRAMES)?;
        let _beziers = reader.read_count("anim.transform.beziers", MAX_KEYFRAMES * 6)?;
        let keys = read_float_curve(reader, frame_count, 6)?;
        out.push(SpineTimeline::Transform { constraint, keys });
    }
    Ok(())
}

fn read_path_timelines(
    reader: &mut BinaryReader<'_>,
    path_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let count = reader.read_count("anim.path", path_count)?;
    for _ in 0..count {
        let constraint = reader.read_index("anim.path.constraint", path_count)?;
        let t_count = reader.read_count("anim.path.timelines", MAX_CLIP_TIMELINES_2D)?;
        for _ in 0..t_count {
            let kind = reader.read_u8("anim.path.timeline_type")?;
            let frame_count = reader.read_count("anim.path.frames", MAX_KEYFRAMES)?;
            match kind {
                0 => {
                    let _beziers = reader.read_count("anim.path.beziers", MAX_KEYFRAMES)?;
                    let keys = read_float_curve(reader, frame_count, 1)?;
                    out.push(SpineTimeline::PathPosition { constraint, keys });
                }
                1 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "path spacing timelines",
                    });
                }
                2 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "path mix timelines",
                    });
                }
                other => {
                    return Err(SpineFormatError::InvalidDiscriminant {
                        kind: "PathTimelineType",
                        value: u32::from(other),
                    });
                }
            }
        }
    }
    Ok(())
}

fn read_physics_timelines(
    reader: &mut BinaryReader<'_>,
    phys_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let count = reader.read_count("anim.physics", phys_count + 1)?;
    for _ in 0..count {
        let raw_idx = reader.read_index("anim.physics.constraint", phys_count + 1)?;
        let constraint = if raw_idx == 0 { None } else { Some(raw_idx - 1) };
        let t_count = reader.read_count("anim.physics.timelines", MAX_CLIP_TIMELINES_2D)?;
        for _ in 0..t_count {
            let kind = reader.read_u8("anim.physics.timeline_type")?;
            let frame_count = reader.read_count("anim.physics.frames", MAX_KEYFRAMES)?;
            match kind {
                0 | 1 | 2 | 4 | 5 => {
                    let channel = match kind {
                        0 => PhysicsChannel2D::Inertia,
                        1 => PhysicsChannel2D::Strength,
                        2 => PhysicsChannel2D::Damping,
                        4 => PhysicsChannel2D::Mass,
                        _ => PhysicsChannel2D::Wind,
                    };
                    let _beziers = reader.read_count("anim.physics.beziers", MAX_KEYFRAMES)?;
                    let keys = read_float_curve(reader, frame_count, 1)?;
                    out.push(SpineTimeline::Physics {
                        constraint,
                        channel,
                        keys,
                    });
                }
                8 => {
                    let mut times = Vec::with_capacity(frame_count);
                    for _ in 0..frame_count {
                        times.push(reader.read_f32_be("physics.reset.time")?);
                    }
                    out.push(SpineTimeline::PhysicsReset { constraint, times });
                }
                3 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "physics timeline kind 3",
                    });
                }
                6 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "physics gravity timelines",
                    });
                }
                7 => {
                    return Err(SpineFormatError::UnverifiedBinaryFeature {
                        feature: "physics mix timelines",
                    });
                }
                other => {
                    return Err(SpineFormatError::InvalidDiscriminant {
                        kind: "PhysicsTimelineType",
                        value: u32::from(other),
                    });
                }
            }
        }
    }
    Ok(())
}

fn read_attachment_timelines(
    reader: &mut BinaryReader<'_>,
    skins: &[SpineSkin],
    slot_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let skin_count = reader.read_count("anim.attachments.skins", skins.len())?;
    for _ in 0..skin_count {
        let skin_idx = reader.read_index("anim.attachments.skin", skins.len())?;
        let skin_name = skins[skin_idx].name.clone();
        let num_slots = reader.read_count("anim.attachments.slots", slot_count)?;
        for _ in 0..num_slots {
            let slot = reader.read_index("anim.attachments.slot", slot_count)?;
            let att_count = reader.read_count("anim.attachments.entries", MAX_CLIP_TIMELINES_2D)?;
            for _ in 0..att_count {
                let attachment = reader.read_string_ref("anim.attachments.name")?.unwrap_or_default();
                let kind = reader.read_u8("anim.attachments.timeline_type")?;
                let frame_count = reader.read_count("anim.attachments.frames", MAX_KEYFRAMES)?;
                match kind {
                    0 => {
                        let _beziers = reader.read_count("anim.deform.beziers", MAX_KEYFRAMES)?;
                        let mut keys: Vec<SpineDeformKey> = Vec::with_capacity(frame_count);
                        for idx in 0..frame_count {
                            let time = reader.read_f32_be("deform.time")?;
                            if idx > 0 {
                                keys[idx - 1].curve = read_curve_tag(reader, 1)?;
                            }
                            let end_len = reader.read_count("deform.deltas", MAX_ATTACHMENT_VERTICES_2D * 2)?;
                            let (float_offset, deltas) = if end_len == 0 {
                                (0usize, Vec::new())
                            } else {
                                let start = reader.read_count("deform.offset", MAX_ATTACHMENT_VERTICES_2D * 2)?;
                                let mut buf = Vec::with_capacity(end_len);
                                for _ in 0..end_len {
                                    buf.push(reader.read_f32_be("deform.delta")?);
                                }
                                (start, buf)
                            };
                            keys.push(SpineDeformKey {
                                time,
                                float_offset,
                                deltas,
                                curve: SpineCurveSegment::Linear,
                            });
                        }
                        out.push(SpineTimeline::Deform {
                            skin: skin_name.clone(),
                            slot,
                            attachment,
                            keys,
                        });
                    }
                    1 => {
                        let mut keys = Vec::with_capacity(frame_count);
                        for _ in 0..frame_count {
                            let time = reader.read_f32_be("sequence.time")?;
                            let raw = reader.read_i32_be("sequence.mode_index")?;
                            if raw < 0 {
                                return Err(SpineFormatError::InvalidGeometry {
                                    context: "sequence.index",
                                    detail: "negative sequence frame index".to_owned(),
                                });
                            }
                            let raw_u32 = raw as u32;
                            let mode = decode_sequence_mode(raw_u32 & 0xF)?;
                            let index = raw_u32 >> 4;
                            let delay = reader.read_f32_be("sequence.delay")?;
                            if delay < 0.0 {
                                return Err(SpineFormatError::InvalidGeometry {
                                    context: "sequence.delay",
                                    detail: "sequence key delay must be >= 0".to_owned(),
                                });
                            }
                            keys.push(SpineSequenceKey {
                                time,
                                mode,
                                index,
                                delay,
                            });
                        }
                        out.push(SpineTimeline::Sequence {
                            skin: skin_name.clone(),
                            slot,
                            attachment,
                            keys,
                        });
                    }
                    other => {
                        return Err(SpineFormatError::InvalidDiscriminant {
                            kind: "AttachmentTimelineType",
                            value: u32::from(other),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

fn decode_sequence_mode(raw: u32) -> Result<SequenceMode2D, SpineFormatError> {
    match raw {
        0 => Ok(SequenceMode2D::Hold),
        1 => Ok(SequenceMode2D::Once),
        2 => Ok(SequenceMode2D::Loop),
        3 => Ok(SequenceMode2D::PingPong),
        4 => Ok(SequenceMode2D::OnceReverse),
        5 => Ok(SequenceMode2D::LoopReverse),
        6 => Ok(SequenceMode2D::PingPongReverse),
        other => Err(SpineFormatError::InvalidDiscriminant {
            kind: "SequenceMode2D",
            value: other,
        }),
    }
}

fn read_draw_order_timeline(
    reader: &mut BinaryReader<'_>,
    slot_count: usize,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let frame_count = reader.read_count("anim.draw_order", MAX_KEYFRAMES)?;
    if frame_count == 0 {
        return Ok(());
    }
    let mut keys = Vec::with_capacity(frame_count);
    for _ in 0..frame_count {
        let time = reader.read_f32_be("draw_order.time")?;
        let offset_count = reader.read_count("draw_order.offsets", slot_count)?;
        let mut offsets = Vec::with_capacity(offset_count);
        for _ in 0..offset_count {
            let slot = reader.read_index("draw_order.slot", slot_count)?;
            let offset = reader.read_varint(true, "draw_order.offset")?;
            offsets.push((slot, offset));
        }
        keys.push(SpineDrawOrderKey { time, offsets });
    }
    out.push(SpineTimeline::DrawOrder { keys });
    Ok(())
}

fn read_event_timeline(
    reader: &mut BinaryReader<'_>,
    events: &[SpineEventData],
) -> Result<Vec<SpineEventKey>, SpineFormatError> {
    let frame_count = reader.read_count("anim.events", MAX_KEYFRAMES)?;
    let mut out = Vec::with_capacity(frame_count);
    for _ in 0..frame_count {
        let time = reader.read_f32_be("event.key.time")?;
        let event_index = reader.read_index("event.key.index", events.len())?;
        let base = &events[event_index];
        let int_value = reader.read_varint(false, "event.key.int")?;
        let float_value = reader.read_f32_be("event.key.float")?;
        let string_value = reader
            .read_string("event.key.string")?
            .unwrap_or_else(|| base.string_value.clone());
        let (volume, balance) = if base.audio_path.is_empty() {
            (base.volume, base.balance)
        } else {
            (
                reader.read_f32_be("event.key.volume")?,
                reader.read_f32_be("event.key.balance")?,
            )
        };
        out.push(SpineEventKey {
            time,
            event_index,
            int_value,
            float_value,
            string_value,
            volume,
            balance,
        });
    }
    Ok(out)
}

fn read_float_curve(
    reader: &mut BinaryReader<'_>,
    frame_count: usize,
    channels: usize,
) -> Result<Vec<SpineCurveKey>, SpineFormatError> {
    let mut keys: Vec<SpineCurveKey> = Vec::with_capacity(frame_count);
    for idx in 0..frame_count {
        let time = reader.read_f32_be("curve.time")?;
        let mut values = Vec::with_capacity(channels);
        for _ in 0..channels {
            values.push(reader.read_f32_be("curve.value")?);
        }
        if idx > 0 {
            keys[idx - 1].curve = read_curve_tag(reader, channels)?;
        }
        keys.push(SpineCurveKey {
            time,
            values,
            curve: SpineCurveSegment::Linear,
        });
    }
    Ok(keys)
}

fn read_color_curve(
    reader: &mut BinaryReader<'_>,
    frame_count: usize,
    channels: usize,
    mut read_vals: impl FnMut(&mut BinaryReader<'_>) -> Result<Vec<f32>, SpineFormatError>,
) -> Result<Vec<SpineCurveKey>, SpineFormatError> {
    let mut keys: Vec<SpineCurveKey> = Vec::with_capacity(frame_count);
    for idx in 0..frame_count {
        let time = reader.read_f32_be("color_curve.time")?;
        let values = read_vals(reader)?;
        if idx > 0 {
            keys[idx - 1].curve = read_curve_tag(reader, channels)?;
        }
        keys.push(SpineCurveKey {
            time,
            values,
            curve: SpineCurveSegment::Linear,
        });
    }
    Ok(keys)
}

fn read_curve_tag(reader: &mut BinaryReader<'_>, channels: usize) -> Result<SpineCurveSegment, SpineFormatError> {
    match reader.read_u8("curve.type")? {
        0 => Ok(SpineCurveSegment::Linear),
        1 => Ok(SpineCurveSegment::Stepped),
        2 => read_bezier_handles(reader, channels),
        other => Err(SpineFormatError::InvalidDiscriminant {
            kind: "CurveType",
            value: u32::from(other),
        }),
    }
}

fn read_bezier_handles(reader: &mut BinaryReader<'_>, channels: usize) -> Result<SpineCurveSegment, SpineFormatError> {
    let mut handles = Vec::with_capacity(channels);
    for _ in 0..channels {
        handles.push([
            reader.read_f32_be("curve.cx1")?,
            reader.read_f32_be("curve.cy1")?,
            reader.read_f32_be("curve.cx2")?,
            reader.read_f32_be("curve.cy2")?,
        ]);
    }
    Ok(SpineCurveSegment::Bezier(handles))
}
