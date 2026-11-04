//! The schema of the mixer's fields: what the settings route lets an edit
//! write. The mixer's rules are checked by `AudioConfig::validate`, not here.

use std::collections::BTreeSet;

use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSection};

use crate::DspEffectKind;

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

/// A band of the multiband dynamics, whose every value has a default.
fn dynamics_band() -> Vec<SettingsFieldDef> {
    [
        "upper_threshold_db",
        "upper_ratio",
        "lower_threshold_db",
        "lower_ratio",
        "attack_ms",
        "release_ms",
        "gain_db",
    ]
    .into_iter()
    .map(|key| optional(number(key, key)))
    .collect()
}

/// An effect chain. Each kind's values are flat keys named by its descriptors,
/// which every kind's defaults let a file leave out. Multiband dynamics keeps its
/// bands in records; `top_mix` is a live control with no key.
fn effects() -> SettingsFieldDef {
    let mut keys: BTreeSet<&str> = BTreeSet::from([
        "low_crossover_hz",
        "high_crossover_hz",
        "lookahead_ms",
        "top_crossover_hz",
        "mix",
        "gain_db",
    ]);
    for kind in DspEffectKind::ALL {
        if kind != DspEffectKind::MultibandDynamics {
            keys.extend(kind.params().iter().map(|param| param.name.as_ref()));
        }
    }
    let mut fields = vec![
        text("type", "Type"),
        optional(text("ir", "Impulse Response")),
        optional(field("sidechain", "Sidechain Bus", SettingsFieldType::Int)),
        optional(records("bands", "Bands", dynamics_band())),
        optional(field(
            "top_band",
            "Top Band",
            SettingsFieldType::Record {
                fields: dynamics_band(),
            },
        )),
    ];
    fields.extend(keys.into_iter().map(|key| optional(number(key, key))));
    optional(records("effects", "Effects", fields))
}

pub(super) fn section() -> SettingsSection {
    SettingsSection {
        title: "Mixer".to_string(),
        fields: vec![
            field(
                "master",
                "Master",
                SettingsFieldType::Record {
                    fields: vec![number("volume_db", "Volume (dB)"), effects()],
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
                    effects(),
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
