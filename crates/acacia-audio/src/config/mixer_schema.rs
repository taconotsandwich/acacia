//! The schema of the mixer's fields: what the settings route lets an edit
//! write. The mixer's rules are checked by `AudioConfig::validate`, not here.

use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSection};

fn field(key: &str, label: &str, field_type: SettingsFieldType) -> SettingsFieldDef {
    SettingsFieldDef {
        key: key.to_string(),
        label: label.to_string(),
        field_type,
        tooltip: None,
        range: None,
        variants: None,
    }
}

/// A field a new element leaves out and a blank edit removes. Empty `variants`
/// is how the schema, which has no flag for it, says so.
fn optional(field: SettingsFieldDef) -> SettingsFieldDef {
    SettingsFieldDef {
        variants: Some(Vec::new()),
        ..field
    }
}

fn text(key: &str, label: &str) -> SettingsFieldDef {
    field(key, label, SettingsFieldType::String)
}

fn number(key: &str, label: &str) -> SettingsFieldDef {
    field(key, label, SettingsFieldType::Float)
}

fn id(label: &str) -> SettingsFieldDef {
    field("id", label, SettingsFieldType::Int)
}

fn records(key: &str, label: &str, fields: Vec<SettingsFieldDef>) -> SettingsFieldDef {
    let element = field("element", label, SettingsFieldType::Record { fields });
    field(
        key,
        label,
        SettingsFieldType::List {
            element: Box::new(element),
        },
    )
}

fn sidechain() -> SettingsFieldDef {
    field(
        "sidechain",
        "Sidechain",
        SettingsFieldType::Record {
            fields: vec![
                text("key_bus", "Key Bus"),
                number("threshold_db", "Threshold (dB)"),
                number("ratio", "Ratio"),
                number("attack_ms", "Attack (ms)"),
                number("release_ms", "Release (ms)"),
            ],
        },
    )
}

fn tap() -> SettingsFieldDef {
    SettingsFieldDef {
        // The first variant is what a new send starts with: the runtime's default.
        variants: Some(vec!["PostFader".to_string(), "PreFader".to_string()]),
        ..field("tap", "Tap", SettingsFieldType::Enum)
    }
}

pub(super) fn section() -> SettingsSection {
    SettingsSection {
        title: "Mixer".to_string(),
        fields: vec![
            field(
                "master",
                "Master",
                SettingsFieldType::Record {
                    fields: vec![number("volume_db", "Volume (dB)")],
                },
            ),
            records(
                "buses",
                "Buses",
                vec![
                    text("name", "Name"),
                    optional(id("Id")),
                    optional(text("parent", "Parent")),
                    number("volume_db", "Volume (dB)"),
                    optional(text("vca", "VCA")),
                    optional(sidechain()),
                ],
            ),
            records(
                "retired_buses",
                "Retired Buses",
                vec![
                    id("Id"),
                    optional(text("name", "Name")),
                    optional(text("replacement", "Replacement")),
                ],
            ),
            records(
                "sends",
                "Sends",
                vec![
                    text("source", "Source"),
                    text("target", "Target"),
                    number("level", "Level"),
                    tap(),
                ],
            ),
            records(
                "vcas",
                "VCAs",
                vec![text("name", "Name"), number("volume_db", "Volume (dB)")],
            ),
        ],
    }
}

#[cfg(test)]
#[path = "../tests/config/mixer_schema.rs"]
mod tests;
