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
            if setting["ease"]["kind"].as_str().unwrap_or("built_in") == kind {
                return Ok(());
            }
            let ease = match kind {
                "built_in" => json!({"kind":kind,"ease":0}),
                "curve" => json!({"kind":kind,"interpolation":0,"keys":[[0,0,0,0],[1,1,0,0]]}),
                key if key.ends_with("back") => json!({"kind":kind,"overshoot":1.70158}),
                _ => json!({"kind":kind,"amplitude":1,"period":0.3}),
            };
            document.set_field(index, "/settings/ease", ease)
        }
        "@built-in" => document.set_field(index, "/settings/ease", json!({"kind":"built_in","ease":option()})),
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
            let mut keys = setting["ease"]["keys"].as_array().expect("keys").clone();
            keys.remove(option());
            document.set_field(index, "/settings/ease/keys", keys.into())
        }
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

fn unit(mode: u64) -> u64 {
    if matches!(mode, 1 | 2) { 2 } else { 1 }
}

fn insert_key(document: &mut TweenDocument, node: usize, time: f64) -> Result<(), EditorProjectError> {
    let ease = &document.nodes()[node]["settings"]["ease"];
    let mut keys = ease["keys"].as_array().expect("keys").clone();
    let time = f64::from(time as f32);
    if !time.is_finite() || time <= 0. || time >= 1. || keys.len() >= 65_536 {
        return Err(invalid("key time must be between zero and one"));
    }
    let next = keys.partition_point(|key| key[0].as_f64().expect("key time") < time);
    if keys[next][0].as_f64() == Some(time) {
        return Err(invalid("a key already exists at this time"));
    }
    let a = &keys[next - 1];
    let b = &keys[next];
    let start = a[0].as_f64().expect("time");
    let width = b[0].as_f64().expect("time") - start;
    let t = (time - start) / width;
    let av = a[1].as_f64().expect("value");
    let bv = b[1].as_f64().expect("value");
    let (value, tangent) = if ease["interpolation"] == 0 {
        (av + (bv - av) * t, (bv - av) / width)
    } else {
        let out = a[3].as_f64().expect("tangent") * width;
        let incoming = b[2].as_f64().expect("tangent") * width;
        let c3 = 2. * av - 2. * bv + out + incoming;
        let c2 = -3. * av + 3. * bv - 2. * out - incoming;
        (
            ((c3 * t + c2) * t + out) * t + av,
            ((3. * c3 * t + 2. * c2) * t + out) / width,
        )
    };
    keys.insert(next, json!([time, value, tangent, tangent]));
    document.set_field(node, "/settings/ease/keys", keys.into())
}
