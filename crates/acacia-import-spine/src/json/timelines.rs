//! Spine 4.2 `.json` animation timeline deserialization helpers.

use acacia_animation2d::tracks::{PhysicsChannel2D, SequenceMode2D};
use serde_json::{Map, Value};

use crate::model::{
    SpineAnimation, SpineCurveKey, SpineCurveSegment, SpineDeformKey, SpineDrawOrderKey, SpineEventData, SpineEventKey,
    SpineFormatError, SpineIKKey, SpineSequenceKey, SpineTimeline, parse_hex_rgb, parse_hex_rgba,
};

use super::{
    NameTables, lookup, opt_bool, opt_f32, opt_i32, opt_str, opt_u32, parse_f32_array, parse_inherit_mode, require_obj,
    require_str,
};

pub(super) fn parse_animations(
    root: &Map<String, Value>,
    tables: &NameTables,
    events: &[SpineEventData],
) -> Result<Vec<SpineAnimation>, SpineFormatError> {
    let Some(anims) = root.get("animations").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(anims.len());
    for (name, val) in anims {
        let obj = require_obj(val, "animation")?;
        for key in obj.keys() {
            if !matches!(
                key.as_str(),
                "slots"
                    | "bones"
                    | "ik"
                    | "transform"
                    | "path"
                    | "physics"
                    | "attachments"
                    | "drawOrder"
                    | "draworder"
                    | "events"
            ) {
                return Err(SpineFormatError::UnknownTimelineKind {
                    section: "animation",
                    kind: key.clone(),
                });
            }
        }
        let mut timelines = Vec::new();
        parse_slot_timelines(obj, tables, &mut timelines)?;
        parse_bone_timelines(obj, tables, &mut timelines)?;
        parse_ik_timelines(obj, tables, &mut timelines)?;
        parse_transform_timelines(obj, tables, &mut timelines)?;
        parse_path_timelines(obj, tables, &mut timelines)?;
        parse_physics_timelines(obj, tables, &mut timelines)?;
        parse_attachment_timelines(obj, tables, &mut timelines)?;
        parse_draw_order_timeline(obj, tables, &mut timelines)?;
        let anim_events = parse_event_timeline(obj, tables, events)?;
        out.push(SpineAnimation {
            name: name.clone(),
            timelines,
            events: anim_events,
        });
    }
    Ok(out)
}

fn parse_bone_timelines(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(bones_obj) = anim.get("bones").and_then(Value::as_object) else {
        return Ok(());
    };
    for (bone_name, val) in bones_obj {
        let bone = lookup(&tables.bones, bone_name, "bone")?;
        let tracks = require_obj(val, "bone timelines")?;
        for (kind, track_val) in tracks {
            if !matches!(
                kind.as_str(),
                "rotate"
                    | "translate"
                    | "translatex"
                    | "translatey"
                    | "scale"
                    | "scalex"
                    | "scaley"
                    | "shear"
                    | "shearx"
                    | "sheary"
                    | "inherit"
            ) {
                return Err(SpineFormatError::UnknownTimelineKind {
                    section: "bone",
                    kind: kind.clone(),
                });
            }
            let frames = require_array(track_val, "bone timeline frames")?;
            if frames.is_empty() {
                continue;
            }
            match kind.as_str() {
                "rotate" => out.push(SpineTimeline::BoneRotate {
                    bone,
                    keys: parse_scalar_keys(frames, "value", 0.0)?,
                }),
                "translate" => out.push(SpineTimeline::BoneTranslate {
                    bone,
                    keys: parse_pair_keys(frames, "x", "y", 0.0, 0.0)?,
                }),
                "translatex" => out.push(SpineTimeline::BoneTranslateX {
                    bone,
                    keys: parse_scalar_keys(frames, "value", 0.0)?,
                }),
                "translatey" => out.push(SpineTimeline::BoneTranslateY {
                    bone,
                    keys: parse_scalar_keys(frames, "value", 0.0)?,
                }),
                "scale" => out.push(SpineTimeline::BoneScale {
                    bone,
                    keys: parse_pair_keys(frames, "x", "y", 1.0, 1.0)?,
                }),
                "scalex" => out.push(SpineTimeline::BoneScaleX {
                    bone,
                    keys: parse_scalar_keys(frames, "value", 1.0)?,
                }),
                "scaley" => out.push(SpineTimeline::BoneScaleY {
                    bone,
                    keys: parse_scalar_keys(frames, "value", 1.0)?,
                }),
                "shear" => out.push(SpineTimeline::BoneShear {
                    bone,
                    keys: parse_pair_keys(frames, "x", "y", 0.0, 0.0)?,
                }),
                "shearx" => out.push(SpineTimeline::BoneShearX {
                    bone,
                    keys: parse_scalar_keys(frames, "value", 0.0)?,
                }),
                "sheary" => out.push(SpineTimeline::BoneShearY {
                    bone,
                    keys: parse_scalar_keys(frames, "value", 0.0)?,
                }),
                "inherit" => {
                    let mut keys = Vec::with_capacity(frames.len());
                    for frame in frames {
                        let f = require_obj(frame, "bone inherit frame")?;
                        let time = opt_f32(f, "time", 0.0)?;
                        let mode = parse_inherit_mode(opt_str(f, "inherit"))?;
                        keys.push((time, mode));
                    }
                    out.push(SpineTimeline::BoneInherit { bone, keys });
                }
                _ => unreachable!("bone timeline kind checked above"),
            }
        }
    }
    Ok(())
}

fn parse_slot_timelines(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(slots_obj) = anim.get("slots").and_then(Value::as_object) else {
        return Ok(());
    };
    for (slot_name, val) in slots_obj {
        let slot = lookup(&tables.slots, slot_name, "slot")?;
        let tracks = require_obj(val, "slot timelines")?;
        for (kind, track_val) in tracks {
            if !matches!(
                kind.as_str(),
                "attachment" | "rgba" | "rgb" | "alpha" | "rgba2" | "rgb2"
            ) {
                return Err(SpineFormatError::UnknownTimelineKind {
                    section: "slot",
                    kind: kind.clone(),
                });
            }
            let frames = require_array(track_val, "slot timeline frames")?;
            if frames.is_empty() {
                continue;
            }
            match kind.as_str() {
                "attachment" => {
                    let mut keys = Vec::with_capacity(frames.len());
                    for frame in frames {
                        let f = require_obj(frame, "slot attachment frame")?;
                        let time = opt_f32(f, "time", 0.0)?;
                        let att = opt_str(f, "name").map(str::to_owned);
                        keys.push((time, att));
                    }
                    out.push(SpineTimeline::SlotAttachment { slot, keys });
                }
                "rgba" => {
                    let mut keys = Vec::with_capacity(frames.len());
                    for frame in frames {
                        let f = require_obj(frame, "slot rgba frame")?;
                        let time = opt_f32(f, "time", 0.0)?;
                        let rgba = parse_hex_rgba(require_str(f, "color", "slot rgba frame")?, "rgba.color")?;
                        let curve = parse_curve(f, 4, "slot.rgba")?;
                        keys.push(SpineCurveKey {
                            time,
                            values: rgba.to_vec(),
                            curve,
                        });
                    }
                    out.push(SpineTimeline::SlotRgba { slot, keys });
                }
                "rgb" => {
                    let mut keys = Vec::with_capacity(frames.len());
                    for frame in frames {
                        let f = require_obj(frame, "slot rgb frame")?;
                        let time = opt_f32(f, "time", 0.0)?;
                        let rgb = parse_hex_rgb(require_str(f, "color", "slot rgb frame")?, "rgb.color")?;
                        let curve = parse_curve(f, 3, "slot.rgb")?;
                        keys.push(SpineCurveKey {
                            time,
                            values: rgb.to_vec(),
                            curve,
                        });
                    }
                    out.push(SpineTimeline::SlotRgb { slot, keys });
                }
                "alpha" => out.push(SpineTimeline::SlotAlpha {
                    slot,
                    keys: parse_scalar_keys(frames, "value", 1.0)?,
                }),
                "rgba2" => {
                    let mut keys = Vec::with_capacity(frames.len());
                    for frame in frames {
                        let f = require_obj(frame, "slot rgba2 frame")?;
                        let time = opt_f32(f, "time", 0.0)?;
                        let light = parse_hex_rgba(require_str(f, "light", "slot rgba2 frame")?, "rgba2.light")?;
                        let dark = parse_hex_rgb(require_str(f, "dark", "slot rgba2 frame")?, "rgba2.dark")?;
                        let curve = parse_curve(f, 7, "slot.rgba2")?;
                        keys.push(SpineCurveKey {
                            time,
                            values: vec![light[0], light[1], light[2], light[3], dark[0], dark[1], dark[2]],
                            curve,
                        });
                    }
                    out.push(SpineTimeline::SlotRgba2 { slot, keys });
                }
                "rgb2" => {
                    let mut keys = Vec::with_capacity(frames.len());
                    for frame in frames {
                        let f = require_obj(frame, "slot rgb2 frame")?;
                        let time = opt_f32(f, "time", 0.0)?;
                        let light = parse_hex_rgb(require_str(f, "light", "slot rgb2 frame")?, "rgb2.light")?;
                        let dark = parse_hex_rgb(require_str(f, "dark", "slot rgb2 frame")?, "rgb2.dark")?;
                        let curve = parse_curve(f, 6, "slot.rgb2")?;
                        keys.push(SpineCurveKey {
                            time,
                            values: vec![light[0], light[1], light[2], dark[0], dark[1], dark[2]],
                            curve,
                        });
                    }
                    out.push(SpineTimeline::SlotRgb2 { slot, keys });
                }
                _ => unreachable!("slot timeline kind checked above"),
            }
        }
    }
    Ok(())
}

fn parse_ik_timelines(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(ik_obj) = anim.get("ik").and_then(Value::as_object) else {
        return Ok(());
    };
    for (name, val) in ik_obj {
        let constraint = lookup(&tables.ik, name, "ik constraint")?;
        let frames = require_array(val, "ik timeline frames")?;
        if frames.is_empty() {
            continue;
        }
        let mut keys = Vec::with_capacity(frames.len());
        for frame in frames {
            let f = require_obj(frame, "ik frame")?;
            keys.push(SpineIKKey {
                time: opt_f32(f, "time", 0.0)?,
                mix: opt_f32(f, "mix", 1.0)?,
                softness: opt_f32(f, "softness", 0.0)?,
                bend_direction: if opt_bool(f, "bendPositive", true) { 1 } else { -1 },
                compress: opt_bool(f, "compress", false),
                stretch: opt_bool(f, "stretch", false),
                curve: parse_curve(f, 2, "ik")?,
            });
        }
        out.push(SpineTimeline::IK { constraint, keys });
    }
    Ok(())
}

fn parse_transform_timelines(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(tf_obj) = anim.get("transform").and_then(Value::as_object) else {
        return Ok(());
    };
    for (name, val) in tf_obj {
        let constraint = lookup(&tables.transform, name, "transform constraint")?;
        let frames = require_array(val, "transform timeline frames")?;
        if frames.is_empty() {
            continue;
        }
        let mut keys = Vec::with_capacity(frames.len());
        for frame in frames {
            let f = require_obj(frame, "transform frame")?;
            let mix_x = opt_f32(f, "mixX", 1.0)?;
            let mix_scale_x = opt_f32(f, "mixScaleX", 1.0)?;
            keys.push(SpineCurveKey {
                time: opt_f32(f, "time", 0.0)?,
                values: vec![
                    opt_f32(f, "mixRotate", 1.0)?,
                    mix_x,
                    opt_f32(f, "mixY", mix_x)?,
                    mix_scale_x,
                    opt_f32(f, "mixScaleY", mix_scale_x)?,
                    opt_f32(f, "mixShearY", 1.0)?,
                ],
                curve: parse_curve(f, 6, "transform")?,
            });
        }
        out.push(SpineTimeline::Transform { constraint, keys });
    }
    Ok(())
}

fn parse_path_timelines(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(path_obj) = anim.get("path").and_then(Value::as_object) else {
        return Ok(());
    };
    for (name, val) in path_obj {
        let constraint = lookup(&tables.path, name, "path constraint")?;
        let tracks = require_obj(val, "path timelines")?;
        for (kind, track_val) in tracks {
            if !matches!(kind.as_str(), "position" | "spacing" | "mix") {
                return Err(SpineFormatError::UnknownTimelineKind {
                    section: "path",
                    kind: kind.clone(),
                });
            }
            let frames = require_array(track_val, "path timeline frames")?;
            if frames.is_empty() {
                continue;
            }
            match kind.as_str() {
                "position" => out.push(SpineTimeline::PathPosition {
                    constraint,
                    keys: parse_scalar_keys(frames, "value", 0.0)?,
                }),
                "spacing" => out.push(SpineTimeline::PathSpacing {
                    constraint,
                    keys: parse_scalar_keys(frames, "value", 0.0)?,
                }),
                "mix" => {
                    let mut keys = Vec::with_capacity(frames.len());
                    for frame in frames {
                        let f = require_obj(frame, "path mix frame")?;
                        let mix_x = opt_f32(f, "mixX", 1.0)?;
                        keys.push(SpineCurveKey {
                            time: opt_f32(f, "time", 0.0)?,
                            values: vec![opt_f32(f, "mixRotate", 1.0)?, mix_x, opt_f32(f, "mixY", mix_x)?],
                            curve: parse_curve(f, 3, "path.mix")?,
                        });
                    }
                    out.push(SpineTimeline::PathMix { constraint, keys });
                }
                _ => unreachable!("path timeline kind checked above"),
            }
        }
    }
    Ok(())
}

fn parse_physics_timelines(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(phys_obj) = anim.get("physics").and_then(Value::as_object) else {
        return Ok(());
    };
    for (name, val) in phys_obj {
        let constraint = if name.is_empty() {
            None
        } else {
            Some(lookup(&tables.physics, name, "physics constraint")?)
        };
        let tracks = require_obj(val, "physics timelines")?;
        for (kind, track_val) in tracks {
            if kind == "reset" {
                let frames = require_array(track_val, "physics timeline frames")?;
                if frames.is_empty() {
                    continue;
                }
                let mut times = Vec::with_capacity(frames.len());
                for frame in frames {
                    let f = require_obj(frame, "physics reset frame")?;
                    times.push(opt_f32(f, "time", 0.0)?);
                }
                out.push(SpineTimeline::PhysicsReset { constraint, times });
                continue;
            }
            let channel = match kind.as_str() {
                "inertia" => PhysicsChannel2D::Inertia,
                "strength" => PhysicsChannel2D::Strength,
                "damping" => PhysicsChannel2D::Damping,
                "mass" => PhysicsChannel2D::Mass,
                "wind" => PhysicsChannel2D::Wind,
                "gravity" => PhysicsChannel2D::Gravity,
                "mix" => PhysicsChannel2D::Mix,
                _ => {
                    return Err(SpineFormatError::UnknownTimelineKind {
                        section: "physics",
                        kind: kind.clone(),
                    });
                }
            };
            let frames = require_array(track_val, "physics timeline frames")?;
            if frames.is_empty() {
                continue;
            }
            out.push(SpineTimeline::Physics {
                constraint,
                channel,
                keys: parse_scalar_keys(frames, "value", 0.0)?,
            });
        }
    }
    Ok(())
}

fn parse_attachment_timelines(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(att_obj) = anim.get("attachments").and_then(Value::as_object) else {
        return Ok(());
    };
    for (skin_name, skin_val) in att_obj {
        let slots_map = require_obj(skin_val, "attachment timelines skin")?;
        for (slot_name, slot_val) in slots_map {
            let slot = lookup(&tables.slots, slot_name, "slot")?;
            let atts_map = require_obj(slot_val, "attachment timelines slot")?;
            for (att_name, track_val) in atts_map {
                let tracks = require_obj(track_val, "attachment timeline tracks")?;
                for (kind, kind_val) in tracks {
                    match kind.as_str() {
                        "deform" => {
                            let frames = require_array(kind_val, "deform frames")?;
                            if !frames.is_empty() {
                                let mut keys = Vec::with_capacity(frames.len());
                                for frame in frames {
                                    let f = require_obj(frame, "deform frame")?;
                                    keys.push(SpineDeformKey {
                                        time: opt_f32(f, "time", 0.0)?,
                                        float_offset: opt_u32(f, "offset", 0) as usize,
                                        deltas: parse_f32_array(f, "vertices")?,
                                        curve: parse_curve(f, 1, "deform")?,
                                    });
                                }
                                out.push(SpineTimeline::Deform {
                                    skin: skin_name.clone(),
                                    slot,
                                    attachment: att_name.clone(),
                                    keys,
                                });
                            }
                        }
                        "sequence" => {
                            let frames = require_array(kind_val, "sequence frames")?;
                            if !frames.is_empty() {
                                let mut keys = Vec::with_capacity(frames.len());
                                let mut last_delay = 0.0_f32;
                                for frame in frames {
                                    let f = require_obj(frame, "sequence frame")?;
                                    let delay = opt_f32(f, "delay", last_delay)?;
                                    last_delay = delay;
                                    keys.push(SpineSequenceKey {
                                        time: opt_f32(f, "time", 0.0)?,
                                        mode: parse_sequence_mode(opt_str(f, "mode"))?,
                                        index: opt_u32(f, "index", 0),
                                        delay,
                                    });
                                }
                                out.push(SpineTimeline::Sequence {
                                    skin: skin_name.clone(),
                                    slot,
                                    attachment: att_name.clone(),
                                    keys,
                                });
                            }
                        }
                        _ => {
                            return Err(SpineFormatError::UnknownTimelineKind {
                                section: "attachment",
                                kind: kind.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn parse_draw_order_timeline(
    anim: &Map<String, Value>,
    tables: &NameTables,
    out: &mut Vec<SpineTimeline>,
) -> Result<(), SpineFormatError> {
    let Some(val) = anim.get("drawOrder").or_else(|| anim.get("draworder")) else {
        return Ok(());
    };
    let frames = require_array(val, "drawOrder")?;
    if frames.is_empty() {
        return Ok(());
    }
    let mut keys = Vec::with_capacity(frames.len());
    for frame in frames {
        let f = require_obj(frame, "drawOrder frame")?;
        let time = opt_f32(f, "time", 0.0)?;
        let mut offsets = Vec::new();
        if let Some(arr) = f.get("offsets").and_then(Value::as_array) {
            for entry in arr {
                let e = require_obj(entry, "drawOrder offset")?;
                let slot = lookup(&tables.slots, require_str(e, "slot", "drawOrder offset")?, "slot")?;
                let offset = opt_i32(e, "offset", 0);
                offsets.push((slot, offset));
            }
        }
        keys.push(SpineDrawOrderKey { time, offsets });
    }
    out.push(SpineTimeline::DrawOrder { keys });
    Ok(())
}

fn parse_event_timeline(
    anim: &Map<String, Value>,
    tables: &NameTables,
    events: &[SpineEventData],
) -> Result<Vec<SpineEventKey>, SpineFormatError> {
    let Some(val) = anim.get("events") else {
        return Ok(Vec::new());
    };
    let frames = require_array(val, "events")?;
    let mut out = Vec::with_capacity(frames.len());
    for frame in frames {
        let f = require_obj(frame, "event frame")?;
        let name = require_str(f, "name", "event frame")?;
        let event_index = lookup(&tables.events, name, "event")?;
        let base = &events[event_index];
        out.push(SpineEventKey {
            time: opt_f32(f, "time", 0.0)?,
            event_index,
            int_value: opt_i32(f, "int", base.int_value),
            float_value: opt_f32(f, "float", base.float_value)?,
            string_value: opt_str(f, "string")
                .map(str::to_owned)
                .unwrap_or_else(|| base.string_value.clone()),
            volume: opt_f32(f, "volume", base.volume)?,
            balance: opt_f32(f, "balance", base.balance)?,
        });
    }
    Ok(out)
}

fn parse_scalar_keys(
    frames: &[Value],
    value_key: &'static str,
    default_value: f32,
) -> Result<Vec<SpineCurveKey>, SpineFormatError> {
    let mut keys = Vec::with_capacity(frames.len());
    for frame in frames {
        let f = require_obj(frame, "scalar frame")?;
        keys.push(SpineCurveKey {
            time: opt_f32(f, "time", 0.0)?,
            values: vec![opt_f32(f, value_key, default_value)?],
            curve: parse_curve(f, 1, value_key)?,
        });
    }
    Ok(keys)
}

fn parse_pair_keys(
    frames: &[Value],
    k0: &'static str,
    k1: &'static str,
    d0: f32,
    d1: f32,
) -> Result<Vec<SpineCurveKey>, SpineFormatError> {
    let mut keys = Vec::with_capacity(frames.len());
    for frame in frames {
        let f = require_obj(frame, "pair frame")?;
        keys.push(SpineCurveKey {
            time: opt_f32(f, "time", 0.0)?,
            values: vec![opt_f32(f, k0, d0)?, opt_f32(f, k1, d1)?],
            curve: parse_curve(f, 2, k0)?,
        });
    }
    Ok(keys)
}

fn parse_curve(
    frame: &Map<String, Value>,
    channels: usize,
    context: &'static str,
) -> Result<SpineCurveSegment, SpineFormatError> {
    let Some(curve_val) = frame.get("curve") else {
        return Ok(SpineCurveSegment::Linear);
    };
    if let Some(s) = curve_val.as_str() {
        return match s {
            "linear" => Ok(SpineCurveSegment::Linear),
            "stepped" => Ok(SpineCurveSegment::Stepped),
            other => Err(SpineFormatError::InvalidCurve {
                context,
                detail: format!("unknown curve string '{other}'"),
            }),
        };
    }
    let arr = curve_val.as_array().ok_or_else(|| SpineFormatError::InvalidCurve {
        context,
        detail: "curve must be 'stepped', 'linear', or a Bezier float array".to_owned(),
    })?;
    let expected = channels * 4;
    if arr.len() != expected {
        return Err(SpineFormatError::InvalidCurve {
            context,
            detail: format!(
                "expected {expected} Bezier floats for {channels} channels, got {}",
                arr.len()
            ),
        });
    }
    let mut handles = Vec::with_capacity(channels);
    for chunk in arr.as_chunks::<4>().0 {
        let mut h = [0.0_f32; 4];
        for (i, item) in chunk.iter().enumerate() {
            let num = item.as_f64().ok_or_else(|| SpineFormatError::InvalidCurve {
                context,
                detail: "non-numeric Bezier handle".to_owned(),
            })? as f32;
            if !num.is_finite() {
                return Err(SpineFormatError::NonFiniteNumber { context });
            }
            h[i] = num;
        }
        handles.push(h);
    }
    Ok(SpineCurveSegment::Bezier(handles))
}

fn parse_sequence_mode(raw: Option<&str>) -> Result<SequenceMode2D, SpineFormatError> {
    match raw.unwrap_or("hold") {
        "hold" => Ok(SequenceMode2D::Hold),
        "once" => Ok(SequenceMode2D::Once),
        "loop" => Ok(SequenceMode2D::Loop),
        "pingpong" | "pingPong" => Ok(SequenceMode2D::PingPong),
        "onceReverse" => Ok(SequenceMode2D::OnceReverse),
        "loopReverse" => Ok(SequenceMode2D::LoopReverse),
        "pingpongReverse" | "pingPongReverse" => Ok(SequenceMode2D::PingPongReverse),
        other => Err(SpineFormatError::UnknownReference {
            kind: "SequenceMode2D",
            name: other.to_owned(),
        }),
    }
}

fn require_array<'a>(val: &'a Value, context: &'static str) -> Result<&'a Vec<Value>, SpineFormatError> {
    val.as_array().ok_or_else(|| SpineFormatError::JsonSyntax {
        detail: format!("expected JSON array for {context}"),
    })
}
