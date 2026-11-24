//! The schema of the mixer's fields: what the settings route lets an edit
//! write. The mixer's rules are checked by `AudioConfig::validate`, not here.

use std::collections::BTreeSet;

use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSection};

use acacia_audio_effects::DspEffectKind;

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
test_access! {

/// A field a new element leaves out and a blank edit removes. Empty `variants`
/// is how the schema, which has no flag for it, says so.
fn optional(field: SettingsFieldDef) -> SettingsFieldDef {
    SettingsFieldDef {
        variants: Some(Vec::new()),
        ..field
    }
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
test_access! {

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
test_access! {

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
}

fn release_mode() -> SettingsFieldDef {
    SettingsFieldDef {
        // The first variant is what a new window starts with: the runtime's default.
        variants: Some(vec!["exponential".to_string(), "linear".to_string()]),
        ..field("release_mode", "Release Mode", SettingsFieldType::Enum)
    }
}
test_access! {

/// A bus's HDR window, whose every value has a default.
fn hdr() -> SettingsFieldDef {
    optional(field(
        "hdr",
        "HDR Window",
        SettingsFieldType::Record {
            fields: vec![
                optional(number("threshold_db", "Threshold (dB)")),
                optional(number("ratio", "Ratio")),
                optional(number("attack_seconds", "Attack (s)")),
                optional(number("release_seconds", "Release (s)")),
                release_mode(),
            ],
        },
    ))
}
}

fn list_of(key: &str, label: &str, element: SettingsFieldDef) -> SettingsFieldDef {
    field(
        key,
        label,
        SettingsFieldType::List {
            element: Box::new(element),
        },
    )
}

fn record(key: &str, label: &str, fields: Vec<SettingsFieldDef>) -> SettingsFieldDef {
    field(key, label, SettingsFieldType::Record { fields })
}

/// What a parameter's `type` keeps. A key has one number type here, so `min`,
/// `max`, and `default` are written as a continuous parameter's floats.
fn parameter_kind() -> SettingsFieldDef {
    record(
        "kind",
        "Kind",
        vec![
            text("type", "Type"),
            optional(number("min", "Min")),
            optional(number("max", "Max")),
            optional(number("default", "Default")),
            optional(list_of("labels", "Labels", text("element", "Label"))),
        ],
    )
}

/// A binding writes one of these, each under its kind's key.
fn binding_target() -> SettingsFieldDef {
    record(
        "target",
        "Target",
        vec![
            optional(record("bus_volume", "Bus Volume", vec![text("bus", "Bus")])),
            optional(record(
                "bus_send_level",
                "Bus Send Level",
                vec![text("bus", "Bus"), text("target_bus", "Target Bus")],
            )),
            optional(record(
                "bus_effect_param",
                "Bus Effect Parameter",
                vec![
                    text("bus", "Bus"),
                    field("slot", "Slot", SettingsFieldType::Int),
                    field("index", "Parameter", SettingsFieldType::Int),
                ],
            )),
        ],
    )
}
test_access! {

fn choice(key: &str, label: &str, variants: &[&str]) -> SettingsFieldDef {
    SettingsFieldDef {
        // The first variant is what a new group starts with: the runtime's default.
        variants: Some(variants.iter().map(|name| name.to_string()).collect()),
        ..field(key, label, SettingsFieldType::Enum)
    }
}
}

fn concurrency() -> SettingsFieldDef {
    let settings = vec![
        field("max_count", "Max Count", SettingsFieldType::Int),
        choice(
            "rule",
            "Rule",
            &[
                "prevent_new",
                "stop_oldest",
                "stop_farthest_then_prevent_new",
                "stop_farthest_then_oldest",
                "stop_lowest_priority",
                "stop_quietest",
                "stop_lowest_priority_then_prevent_new",
            ],
        ),
        field("limit_to_owner", "Limit to Owner", SettingsFieldType::Bool),
        number("retrigger_seconds", "Retrigger (s)"),
        record(
            "steal_fade",
            "Steal Fade",
            vec![
                number("seconds", "Seconds"),
                choice(
                    "shape",
                    "Shape",
                    &["linear", "ease_in", "ease_out", "s_curve"],
                ),
            ],
        ),
        record(
            "ducking",
            "Ducking",
            vec![
                number("volume_scale", "Volume Scale"),
                choice("mode", "Mode", &["age", "distance", "priority"]),
                number("attack_seconds", "Attack (s)"),
                number("recovery_seconds", "Recovery (s)"),
                field("can_recover", "Can Recover", SettingsFieldType::Bool),
            ],
        ),
    ];
    records(
        "concurrency",
        "Concurrency Groups",
        vec![
            text("name", "Name"),
            record("settings", "Settings", settings),
        ],
    )
}

fn bus_bindings() -> SettingsFieldDef {
    record(
        "bus_bindings",
        "Bus Bindings",
        vec![
            optional(records(
                "parameters",
                "Parameters",
                vec![
                    text("name", "Name"),
                    parameter_kind(),
                    text("flags", "Flags"),
                ],
            )),
            optional(records(
                "bindings",
                "Bindings",
                vec![
                    text("parameter", "Parameter"),
                    binding_target(),
                    list_of(
                        "points",
                        "Points",
                        field("element", "Point", SettingsFieldType::Vec2),
                    ),
                    optional(text("shape", "Shape")),
                ],
            )),
            optional(records(
                "meters",
                "Meters",
                vec![
                    text("bus", "Bus"),
                    text("parameter", "Parameter"),
                    optional(record(
                        "envelope",
                        "Envelope",
                        vec![
                            number("attack_ms", "Attack (ms)"),
                            number("release_ms", "Release (ms)"),
                            field("hop_size", "Hop Size", SettingsFieldType::Int),
                            text("mode", "Mode"),
                        ],
                    )),
                ],
            )),
        ],
    )
}

pub(super) fn section() -> SettingsSection {
    SettingsSection {
        title: "Mixer".to_string(),
        fields: vec![
            field(
                "master",
                "Master",
                SettingsFieldType::Record {
                    fields: vec![number("volume_db", "Volume (dB)"), effects(), hdr()],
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
                    hdr(),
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
            bus_bindings(),
            concurrency(),
        ],
    }
}

#[cfg(test)]
#[path = "../tests/config/mixer_schema.rs"]
mod tests;
