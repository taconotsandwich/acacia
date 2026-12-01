use acacia_curve::{Curve, CurveInterpolation, CurveKey, Ease, EaseDirection, StepPosition};
use acacia_editor::project::{AssetDocument, AssetFilesystemOperation, EditorProjectError};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;
use serde_json::{Value, json};

use super::{
    super::{TweenDocument, edit_document, invalid},
    fields, label, settings,
};

/// Journal one inspector row edit of the tween `source`.
pub(in crate::project) fn set_inspector_field(
    service: &ProjectImportService,
    state: &mut EditorState,
    source: AssetDocument,
    asset_id: &str,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit_document(service, state, source, asset_id, "Edit tween clip", |document| {
        apply(document, field_key, value)
    })
}

pub(super) fn apply(document: &mut TweenDocument, key: &str, value: &str) -> Result<(), EditorProjectError> {
    let (_, rest) = key.split_once(':').ok_or_else(|| invalid("invalid tween field"))?;
    let (index, path) = rest.split_once(':').ok_or_else(|| invalid("invalid tween field"))?;
    let index: usize = index.parse().map_err(invalid)?;
    // Only currently visible controls can edit the document. This also rejects
    // stale curve indices, absent fields, and nonnumeric enum submissions.
    let row = fields(document)
        .into_iter()
        .find(|row| row.field_key == key)
        .ok_or_else(|| invalid("tween field no longer exists"))?;
    if row.editor_kind == "enum" && !row.enum_variants.iter().any(|v| v == value) {
        return Err(invalid("unknown tween option"));
    }
    let node = document
        .nodes()
        .get(index)
        .ok_or_else(|| invalid("clip no longer exists"))?
        .clone();
    let setting = &node["settings"];
    let number = || value.parse::<f64>().map_err(invalid);
    let boolean = || value.parse::<bool>().map_err(invalid);
    if (path == "@capture" && boolean()? == node["from"].is_null())
        || (path == "@forever" && boolean()? == (setting["cycles"] == 0))
    {
        return Ok(());
    }
    let option = || {
        row.enum_variants
            .iter()
            .position(|v| v == value)
            .expect("validated enum")
    };
    match path {
        "@binding-type" | "@channels" => super::target::apply(document, index, path, value),
        "@parent" => {
            let parent = document
                .nodes()
                .iter()
                .enumerate()
                .position(|(i, n)| label(i, n) == value)
                .expect("parent option");
            document.move_to(index, parent, node["at"].as_f64().expect("start"))
        }
        "@start" => document.move_to(index, node["parent"].as_u64().expect("parent") as usize, number()?),
        "@capture" => document.set_field(
            index,
            "/from",
            if boolean()? { Value::Null } else { node["to"].clone() },
        ),
        "@repeat-mode" => {
            let count =
                setting["cycles"].as_u64().expect("cycles") / unit(setting["cycle_mode"].as_u64().expect("mode"));
            document.set_field(index, "/settings/cycle_mode", option().into())?;
            document.set_field(index, "/settings/cycles", (count * unit(option() as u64)).into())
        }
        "@repeat-count" => {
            let count: u32 = value.parse().map_err(invalid)?;
            if count == 0 {
                return Err(invalid("use Repeat forever for infinite playback"));
            }
            document.set_field(
                index,
                "/settings/cycles",
                (u64::from(count) * unit(setting["cycle_mode"].as_u64().expect("mode"))).into(),
            )
        }
        "@forever" => document.set_field(
            index,
            "/settings/cycles",
            if boolean()? {
                0
            } else {
                unit(setting["cycle_mode"].as_u64().expect("mode"))
            }
            .into(),
        ),
        "@ease" => {
            let kind = settings::EASES[option()].1;
            if settings::ease_kind(setting) == kind {
                return Ok(());
            }
            if kind == "curve" {
                document.set_field(
                    index,
                    "/settings/ease",
                    serde_json::to_value(Ease::Linear).map_err(invalid)?,
                )?;
                let default_curve = Curve::try_normalized(
                    &[CurveKey::new(0.0, 0.0), CurveKey::new(1.0, 1.0)],
                    CurveInterpolation::Linear,
                )
                .map_err(invalid)?;
                return document.set_field(
                    index,
                    "/settings/curve",
                    serde_json::to_value(&default_curve).map_err(invalid)?,
                );
            }
            document.set_field(index, "/settings/curve", Value::Null)?;
            let ease = match kind {
                "built_in" => Ease::Linear,
                "back" => Ease::Back {
                    direction: EaseDirection::Out,
                    overshoot: 1.70158,
                },
                "elastic" => Ease::Elastic {
                    direction: EaseDirection::InOut,
                    amplitude: 1.0,
                    period: 0.3,
                },
                "cubic_bezier" => Ease::EASE,
                "steps" => Ease::Steps {
                    count: 4,
                    position: StepPosition::JumpEnd,
                },
                _ => return Err(invalid("unknown ease kind")),
            };
            document.set_field(index, "/settings/ease", serde_json::to_value(ease).map_err(invalid)?)
        }
        "@built-in" => {
            let ease = Ease::from_built_in_index(option() as u8).ok_or_else(|| invalid("unknown built-in ease"))?;
            document.set_field(index, "/settings/ease", serde_json::to_value(ease).map_err(invalid)?)
        }
        "@ease-direction" => match serde_json::from_value::<Ease>(setting["ease"].clone()).map_err(invalid)? {
            Ease::Back { overshoot, .. } => document.set_field(
                index,
                "/settings/ease",
                serde_json::to_value(Ease::Back {
                    direction: EaseDirection::from_u8(option() as u8).ok_or_else(|| invalid("direction"))?,
                    overshoot,
                })
                .map_err(invalid)?,
            ),
            Ease::Elastic { amplitude, period, .. } => document.set_field(
                index,
                "/settings/ease",
                serde_json::to_value(Ease::Elastic {
                    direction: EaseDirection::from_u8(option() as u8).ok_or_else(|| invalid("direction"))?,
                    amplitude,
                    period,
                })
                .map_err(invalid)?,
            ),
            _ => Err(invalid("selected ease has no direction")),
        },
        "@step-position" => match serde_json::from_value::<Ease>(setting["ease"].clone()).map_err(invalid)? {
            Ease::Steps { count, .. } => {
                let position = StepPosition::from_u8(option() as u8).ok_or_else(|| invalid("step position"))?;
                let ease = Ease::steps(count, position).map_err(invalid)?;
                document.set_field(index, "/settings/ease", serde_json::to_value(ease).map_err(invalid)?)
            }
            _ => Err(invalid("selected ease has no step position")),
        },
        "@curve-interpolation" => {
            let curve: Curve<f32> = serde_json::from_value(setting["curve"].clone()).map_err(invalid)?;
            let target = if option() == 0 {
                CurveInterpolation::Linear
            } else {
                CurveInterpolation::CubicHermite
            };
            let keys: Vec<_> = curve
                .as_keys()
                .unwrap_or(&[])
                .iter()
                .map(|k| CurveKey {
                    time: k.time,
                    value: k.value,
                    in_tangent: (target == CurveInterpolation::CubicHermite).then_some(k.in_tangent.unwrap_or(0.0)),
                    out_tangent: (target == CurveInterpolation::CubicHermite).then_some(k.out_tangent.unwrap_or(0.0)),
                    ease: k.ease,
                })
                .collect();
            let updated = Curve::try_normalized(&keys, target).map_err(invalid)?;
            document.set_field(
                index,
                "/settings/curve",
                serde_json::to_value(&updated).map_err(invalid)?,
            )
        }
        "@effect" => {
            let previous = node["effect"]["kind"].as_u64().map(|v| v + 1).unwrap_or(0);
            if previous == option() as u64 {
                return Ok(());
            }
            let effect = match option() {
                0 => Value::Null,
                kind => {
                    let mut effect = json!({"kind":kind - 1,"frequency":10,"damping":3});
                    for key in ["frequency", "damping"] {
                        if let Some(v) = node["effect"].get(key) {
                            effect[key] = v.clone();
                        }
                    }
                    if kind == 1 {
                        effect["seed"] = 0.into();
                    }
                    effect
                }
            };
            document.set_field(index, "/effect", effect)
        }
        "@insert-key" => insert_key(document, index, number()?),
        "@remove-key" => {
            if option() == 0 {
                return Ok(());
            }
            let curve: Curve<f32> = serde_json::from_value(setting["curve"].clone()).map_err(invalid)?;
            let mut keys = curve.as_keys().unwrap_or(&[]).to_vec();
            keys.remove(option());
            let updated = Curve::try_normalized(&keys, curve.interpolation).map_err(invalid)?;
            document.set_field(
                index,
                "/settings/curve",
                serde_json::to_value(&updated).map_err(invalid)?,
            )
        }
        p if p.starts_with("/settings/curve/keys/") => edit_curve_key(document, index, p, number()?),
        "/to" | "/from" => {
            use acacia_value::{Value as TweenVal, ValueShape};
            let shape = serde_json::from_value::<TweenVal>(node["to"].clone())
                .expect("validated value")
                .shape();
            let count = match shape {
                ValueShape::Float => 1,
                ValueShape::Vec2 => 2,
                ValueShape::Vec3 => 3,
                _ => 4,
            };
            let components = value
                .split(',')
                .map(|v| v.trim().parse::<f32>().map_err(invalid))
                .collect::<Result<Vec<_>, _>>()?;
            if components.len() != count || components.iter().any(|v| !v.is_finite()) {
                return Err(invalid("invalid tween value"));
            }
            let updated = match shape {
                ValueShape::Float => TweenVal::from_f32(components[0]),
                ValueShape::Vec2 => TweenVal::Vec2(glam::Vec2::new(components[0], components[1])),
                ValueShape::Vec3 => TweenVal::Vec3(glam::Vec3::new(components[0], components[1], components[2])),
                ValueShape::Vec4 => TweenVal::Vec4(glam::Vec4::from_slice(&components)),
                ValueShape::Quat => TweenVal::Quat(glam::Quat::from_slice(&components)),
                ValueShape::Color => TweenVal::Color(acacia_core::Color::new(
                    components[0],
                    components[1],
                    components[2],
                    components[3],
                )),
                _ => return Err(invalid("invalid tween value")),
            };
            document.set_field(index, path, serde_json::to_value(&updated).map_err(invalid)?)
        }
        _ => {
            let old = node.pointer(path).ok_or_else(|| invalid("unknown tween field"))?;
            let parsed = if row.editor_kind == "enum" {
                option().into()
            } else if old.is_string() {
                value.into()
            } else {
                serde_json::from_str::<Value>(value).map_err(invalid)?
            };
            if !(parsed.is_number() || parsed.is_string()) {
                return Err(invalid("invalid tween field value"));
            }
            document.set_field(index, path, parsed)
        }
    }
}

fn edit_curve_key(document: &mut TweenDocument, node: usize, path: &str, val: f64) -> Result<(), EditorProjectError> {
    let val = val as f32;
    let rest = path
        .strip_prefix("/settings/curve/keys/")
        .ok_or_else(|| invalid("invalid curve key path"))?;
    let (idx_str, field) = rest.split_once('/').ok_or_else(|| invalid("invalid curve key path"))?;
    let key_idx: usize = idx_str.parse().map_err(invalid)?;
    let curve: Curve<f32> =
        serde_json::from_value(document.nodes()[node]["settings"]["curve"].clone()).map_err(invalid)?;
    let mut keys = curve.as_keys().unwrap_or(&[]).to_vec();
    let k = keys.get_mut(key_idx).ok_or_else(|| invalid("unknown key"))?;
    match field {
        "time" => k.time = val,
        "value" => k.value = val,
        "in_tangent" => k.in_tangent = Some(val),
        "out_tangent" => k.out_tangent = Some(val),
        _ => return Err(invalid("unknown curve key field")),
    }
    let updated = Curve::try_normalized(&keys, curve.interpolation).map_err(invalid)?;
    document.set_field(
        node,
        "/settings/curve",
        serde_json::to_value(&updated).map_err(invalid)?,
    )
}

fn unit(mode: u64) -> u64 {
    if matches!(mode, 1 | 2) { 2 } else { 1 }
}

fn insert_key(document: &mut TweenDocument, node: usize, time: f64) -> Result<(), EditorProjectError> {
    let curve: Curve<f32> =
        serde_json::from_value(document.nodes()[node]["settings"]["curve"].clone()).map_err(invalid)?;
    let mut keys = curve.as_keys().unwrap_or(&[]).to_vec();
    let time_f32 = time as f32;
    if !time_f32.is_finite() || time_f32 <= 0. || time_f32 >= 1. || keys.len() >= 65_536 {
        return Err(invalid("key time must be between zero and one"));
    }
    let next = keys.partition_point(|key| key.time < time_f32);
    if keys.get(next).is_some_and(|key| key.time == time_f32) {
        return Err(invalid("a key already exists at this time"));
    }
    let sampled = curve.try_evaluate(time_f32).map_err(invalid)?;
    let inserted = if curve.interpolation == CurveInterpolation::CubicHermite {
        let a = keys[next - 1];
        let b = keys[next];
        let width = f64::from(b.time) - f64::from(a.time);
        let t = (f64::from(time_f32) - f64::from(a.time)) / width;
        let [c3, c2, c1, _] = acacia_curve::hermite_coefficients(
            a.time,
            b.time,
            a.value,
            b.value,
            a.out_tangent.unwrap_or(0.0),
            b.in_tangent.unwrap_or(0.0),
        );
        let tangent = (((3.0 * c3 * t + 2.0 * c2) * t + c1) / width) as f32;
        CurveKey::hermite(time_f32, sampled, tangent, tangent)
    } else {
        CurveKey::new(time_f32, sampled)
    };
    keys.insert(next, inserted);
    let updated = Curve::try_normalized(&keys, curve.interpolation).map_err(invalid)?;
    document.set_field(
        node,
        "/settings/curve",
        serde_json::to_value(&updated).map_err(invalid)?,
    )
}
