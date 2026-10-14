use std::path::Path;

use serde_json::Value;

use crate::state::InspectorField;

use super::super::paths::{resolve_asset_source_file, source_path_from_registry_path};
use super::{TweenDocument, invalid};

mod edit;
mod settings;
pub(in crate::project) use edit::set_inspector_field;

pub(in crate::project) fn inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let path = source_path_from_registry_path(registry_path);
    if !path.ends_with(".tween.json") {
        return Vec::new();
    }
    let read = || {
        let file = resolve_asset_source_file(project_dir, &path)?
            .ok_or_else(|| invalid("tween asset is missing"))?;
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
                fields.target(&node["target"], "/target");
                fields.value("Duration (s)", "/duration", &node["duration"]);
                fields.boolean(
                    "Capture start on activation",
                    "@capture",
                    node["from"].is_null(),
                );
                let kind = node["value_kind"].as_u64().expect("value kind");
                if !node["from"].is_null() {
                    fields.vector("From", "/from", &node["from"], kind);
                }
                fields.vector(
                    if node["effect"].is_null() {
                        "To"
                    } else {
                        "Amplitude"
                    },
                    "/to",
                    &node["to"],
                    kind,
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
                    fields.value(
                        "Frequency",
                        "/effect/frequency",
                        &node["effect"]["frequency"],
                    );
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

fn label(index: usize, node: &Value) -> String {
    let kind = match node["kind"].as_u64() {
        Some(0) => match node["value_kind"].as_u64() {
            Some(0) => "Float",
            Some(1) => "Vector2",
            Some(2) => "Vector3",
            Some(3) => "Vector4 / Color",
            _ => "Quaternion",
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
            value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_string),
            "text",
        );
    }

    fn boolean(&mut self, name: &str, path: &str, value: bool) {
        self.row(name, path, value.to_string(), "bool");
    }

    fn options(&mut self, name: &str, path: &str, selected: &str, options: &[impl AsRef<str>]) {
        self.row(name, path, selected.to_string(), "enum");
        self.rows.last_mut().expect("row").enum_variants =
            options.iter().map(|v| v.as_ref().to_string()).collect();
    }

    fn enumeration(&mut self, name: &str, path: &str, value: &Value, labels: &[&str]) {
        self.options(
            name,
            path,
            labels[value.as_u64().expect("enum value") as usize],
            labels,
        );
    }

    fn vector(&mut self, name: &str, path: &str, value: &Value, kind: u64) {
        let count = match kind {
            0 => 1,
            1 => 2,
            2 => 3,
            _ => 4,
        };
        let components = value.as_array().expect("components")[..count]
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        self.row(
            name,
            path,
            components,
            match kind {
                0 => "text",
                1 => "vec2",
                2 => "vec3",
                3 => "vec4",
                _ => "quat",
            },
        );
    }

    fn target(&mut self, target: &Value, path: &str) {
        if let Some(name) = target.get("name") {
            self.value("Target binding", &format!("{path}/name"), name);
        } else {
            self.target(&target["source"], &format!("{path}/source"));
            // Existing channel selections are retained verbatim; axis changes
            // are an explicit destination choice, not a value conversion.
            let mask = target["mask"].as_u64().expect("mask");
            let selected = ["X", "Y", "Z", "W"]
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, v)| *v)
                .collect::<String>();
            self.rows
                .push(InspectorField::new(&self.group, "Channels", selected));
        }
    }
}

#[cfg(test)]
mod tests;
