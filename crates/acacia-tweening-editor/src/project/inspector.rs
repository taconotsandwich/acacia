use std::path::Path;

use acacia_editor::project::{resolve_asset_source_file, source_path_from_registry_path};
use acacia_editor::state::InspectorField;
use acacia_value::ValueShape;
use serde_json::Value;

use super::{TweenDocument, invalid};

mod edit;
mod settings;
mod target;
pub(in crate::project) use edit::set_inspector_field;

pub(in crate::project) fn inspector_fields(project_dir: &Path, registry_path: &str) -> Vec<InspectorField> {
    let path = source_path_from_registry_path(registry_path);
    if !path.ends_with(".tween.json") {
        return Vec::new();
    }
    let read = || {
        let file = resolve_asset_source_file(project_dir, &path)?.ok_or_else(|| invalid("tween asset is missing"))?;
        TweenDocument::read(&std::fs::read(file)?)
    };
    match read() {
        Ok(document) => fields(&document),
        Err(error) => vec![InspectorField::new("Tween", "Error", error.to_string())],
    }
}

fn fields(document: &TweenDocument) -> Vec<InspectorField> {
    let duration = document.clip().expect("validated document").duration();
    let mut rows = vec![InspectorField::new(
        "Tween",
        "Duration",
        if duration.is_finite() {
            format!("{duration} s")
        } else {
            "Infinite".to_string()
        },
    )];
    for (index, node) in document.nodes().iter().enumerate() {
        let mut fields = Fields {
            rows: &mut rows,
            index,
            group: label(index, node),
        };
        if index != 0 {
            let parent = node["parent"].as_u64().expect("parent") as usize;
            fields.options(
                "Parent",
                "@parent",
                &label(parent, &document.nodes()[parent]),
                &document
                    .nodes()
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| node["kind"] == 3)
                    .map(|(index, node)| label(index, node))
                    .collect::<Vec<_>>(),
            );
            fields.value("Start (s)", "@start", &node["at"]);
        }
        match node["kind"].as_u64().expect("kind") {
            0 => {
                target::fields(&mut fields, node);
                fields.value("Duration (s)", "/duration", &node["duration"]);
                fields.boolean("Capture start on activation", "@capture", node["from"].is_null());
                let shape = serde_json::from_value::<acacia_value::Value>(node["to"].clone())
                    .expect("validated value")
                    .shape();
                if !node["from"].is_null() {
                    fields.vector("From", "/from", &node["from"], shape);
                }
                fields.vector(
                    if node["effect"].is_null() { "To" } else { "Amplitude" },
                    "/to",
                    &node["to"],
                    shape,
                );
                fields.options(
                    "Effect",
                    "@effect",
                    match node["effect"]["kind"].as_u64() {
                        Some(0) => "Shake",
                        Some(1) => "Punch",
                        _ => "None",
                    },
                    &["None", "Shake", "Punch"],
                );
                if !node["effect"].is_null() {
                    fields.value("Frequency", "/effect/frequency", &node["effect"]["frequency"]);
                    fields.value("Damping", "/effect/damping", &node["effect"]["damping"]);
                    if node["effect"]["kind"] == 0 {
                        fields.value("Seed", "/effect/seed", &node["effect"]["seed"]);
                    }
                }
            }
            1 => fields.value("Duration (s)", "/duration", &node["duration"]),
            2 => fields.value("Callback binding", "/callback_name", &node["callback_name"]),
            _ => {}
        }
        settings::fields(&mut fields, &node["settings"]);
    }
    rows
}

pub(super) fn label(index: usize, node: &Value) -> String {
    let kind = match node["kind"].as_u64() {
        Some(0) => match serde_json::from_value::<acacia_value::Value>(node["to"].clone()).map(|v| v.shape()) {
            Ok(ValueShape::Float) => "Float",
            Ok(ValueShape::Vec2) => "Vector2",
            Ok(ValueShape::Vec3) => "Vector3",
            Ok(ValueShape::Vec4) => "Vector4",
            Ok(ValueShape::Quat) => "Quaternion",
            _ => "Color",
        },
        Some(1) => "Delay",
        Some(2) => "Callback",
        _ => "Sequence",
    };
    format!("{kind} #{index}")
}

struct Fields<'a> {
    rows: &'a mut Vec<InspectorField>,
    index: usize,
    group: String,
}

impl Fields<'_> {
    fn row(&mut self, name: &str, path: &str, value: String, kind: &str) {
        self.rows.push(
            InspectorField::new(&self.group, name, value)
                .editable_with_kind(&format!("tween:{}:{path}", self.index), kind),
        );
    }

    fn value(&mut self, name: &str, path: &str, value: &Value) {
        self.row(
            name,
            path,
            value.as_str().map_or_else(|| value.to_string(), str::to_string),
            "text",
        );
    }

    fn boolean(&mut self, name: &str, path: &str, value: bool) {
        self.row(name, path, value.to_string(), "bool");
    }

    fn options(&mut self, name: &str, path: &str, selected: &str, options: &[impl AsRef<str>]) {
        self.row(name, path, selected.to_string(), "enum");
        self.rows.last_mut().expect("row").enum_variants = options.iter().map(|v| v.as_ref().to_string()).collect();
    }

    fn enumeration(&mut self, name: &str, path: &str, value: &Value, labels: &[&str]) {
        self.options(name, path, labels[value.as_u64().expect("enum value") as usize], labels);
    }

    fn vector(&mut self, name: &str, path: &str, value: &Value, shape: ValueShape) {
        let parsed = serde_json::from_value::<acacia_value::Value>(value.clone()).expect("validated value");
        let components = match parsed {
            acacia_value::Value::Float(v) => v.to_string(),
            acacia_value::Value::Vec2(v) => format!("{}, {}", v.x, v.y),
            acacia_value::Value::Vec3(v) => format!("{}, {}, {}", v.x, v.y, v.z),
            acacia_value::Value::Vec4(v) => format!("{}, {}, {}, {}", v.x, v.y, v.z, v.w),
            acacia_value::Value::Quat(q) => format!("{}, {}, {}, {}", q.x, q.y, q.z, q.w),
            acacia_value::Value::Color(c) => format!("{}, {}, {}, {}", c.r(), c.g(), c.b(), c.a()),
            _ => String::new(),
        };
        self.row(
            name,
            path,
            components,
            match shape {
                ValueShape::Float => "text",
                ValueShape::Vec2 => "vec2",
                ValueShape::Vec3 => "vec3",
                ValueShape::Vec4 => "vec4",
                _ => "quat",
            },
        );
    }
}

#[cfg(test)]
#[path = "../tests/project/inspector/mod.rs"]
mod tests;
