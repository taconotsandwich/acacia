use acacia_curve::Ease;
use serde_json::{Value, json};

use super::Fields;

pub(super) const MODES: &[&str] = &["Restart", "Yoyo", "Rewind", "Incremental"];
pub(super) const CLOCKS: &[&str] = &["Game", "Real", "Manual"];
pub(super) const PHASES: &[&str] = &["Update", "Fixed update", "Late update", "Early update"];
pub(super) const CONFLICTS: &[&str] = &["Replace", "Reject", "Coexist"];
pub(super) const DIRECTIONS: &[&str] = &["In", "Out", "InOut"];
pub(super) const STEP_POSITIONS: &[&str] = &["JumpStart", "JumpEnd", "JumpNone", "JumpBoth"];
pub(super) const EASES: &[(&str, &str)] = &[
    ("Built-in", "built_in"),
    ("Back", "back"),
    ("Elastic", "elastic"),
    ("Cubic Bezier", "cubic_bezier"),
    ("Steps", "steps"),
    ("Curve", "curve"),
];

pub(super) fn fields(fields: &mut Fields<'_>, settings: &Value) {
    fields.value("Delay (s)", "/settings/delay", &settings["delay"]);
    fields.value("Time scale", "/settings/time_scale", &settings["time_scale"]);
    fields.enumeration("Clock", "/settings/clock", &settings["clock"], CLOCKS);
    fields.enumeration(
        "Update phase",
        "/settings/update_phase",
        &settings["update_phase"],
        PHASES,
    );
    fields.enumeration("Conflict", "/settings/conflict", &settings["conflict"], CONFLICTS);
    fields.enumeration("Repeat mode", "@repeat-mode", &settings["cycle_mode"], MODES);
    let legs = settings["cycles"].as_u64().expect("cycles");
    fields.boolean("Repeat forever", "@forever", legs == 0);
    if legs != 0 {
        let round_trip = matches!(settings["cycle_mode"].as_u64(), Some(1 | 2));
        fields.value(
            if round_trip { "Round trips" } else { "Iterations" },
            "@repeat-count",
            &(legs / if round_trip { 2 } else { 1 }).into(),
        );
    }
    let kind = ease_kind(settings);
    fields.options(
        "Easing",
        "@ease",
        EASES.iter().find(|(_, key)| *key == kind).expect("ease kind").0,
        &EASES.iter().map(|(label, _)| *label).collect::<Vec<_>>(),
    );
    let ease = &settings["ease"];
    match kind {
        "built_in" => {
            let current = ease.as_str().unwrap_or("Linear");
            let options = built_ins();
            fields.options("Function", "@built-in", current, &options);
        }
        "back" => {
            let back = &ease["Back"];
            fields.options(
                "Direction",
                "@ease-direction",
                back["direction"].as_str().unwrap_or("Out"),
                DIRECTIONS,
            );
            fields.value("Overshoot", "/settings/ease/Back/overshoot", &back["overshoot"]);
        }
        "elastic" => {
            let elastic = &ease["Elastic"];
            fields.options(
                "Direction",
                "@ease-direction",
                elastic["direction"].as_str().unwrap_or("InOut"),
                DIRECTIONS,
            );
            fields.value("Amplitude", "/settings/ease/Elastic/amplitude", &elastic["amplitude"]);
            fields.value("Period", "/settings/ease/Elastic/period", &elastic["period"]);
        }
        "cubic_bezier" => {
            let bezier = &ease["CubicBezier"];
            for (label, field) in [("x1", "x1"), ("y1", "y1"), ("x2", "x2"), ("y2", "y2")] {
                fields.value(
                    &format!("Bezier {label}"),
                    &format!("/settings/ease/CubicBezier/{field}"),
                    &bezier[field],
                );
            }
        }
        "steps" => {
            let steps = &ease["Steps"];
            fields.value("Count", "/settings/ease/Steps/count", &steps["count"]);
            fields.options(
                "Position",
                "@step-position",
                steps["position"].as_str().unwrap_or("JumpEnd"),
                STEP_POSITIONS,
            );
        }
        "curve" => curve_fields(fields, &settings["curve"]),
        _ => {}
    }
}

pub(super) fn ease_kind(settings: &Value) -> &'static str {
    if settings.get("curve").is_some_and(|curve| !curve.is_null()) {
        return "curve";
    }
    if let Some(obj) = settings["ease"].as_object() {
        if obj.contains_key("Back") {
            return "back";
        }
        if obj.contains_key("Elastic") {
            return "elastic";
        }
        if obj.contains_key("CubicBezier") {
            return "cubic_bezier";
        }
        if obj.contains_key("Steps") {
            return "steps";
        }
    }
    "built_in"
}

pub(super) fn built_ins() -> Vec<String> {
    Ease::BUILT_IN_ALL
        .iter()
        .map(|v| v.built_in_name().expect("built-in name").to_owned())
        .collect()
}

fn curve_fields(fields: &mut Fields<'_>, curve: &Value) {
    let interp = curve["interpolation"].as_str().unwrap_or("Linear");
    let interp_index = if interp == "CubicHermite" { 1u64 } else { 0u64 };
    fields.enumeration(
        "Interpolation",
        "@curve-interpolation",
        &json!(interp_index),
        &["Linear", "Cubic Hermite"],
    );
    let keys = curve["keys"].as_array().expect("curve keys");
    fields.value("Insert key at", "@insert-key", &Value::String(String::new()));
    let mut actions = vec!["Choose key".to_string()];
    actions.extend((1..keys.len() - 1).map(|i| format!("Key {i}")));
    if actions.len() > 1 {
        fields.options("Remove key", "@remove-key", "Choose key", &actions);
    }
    let zero = json!(0.0);
    for (index, key) in keys.iter().enumerate() {
        let mut pairs: Vec<(&str, &str, &Value)> = Vec::new();
        if index != 0 && index != keys.len() - 1 {
            pairs.push(("Time", "time", &key["time"]));
        }
        pairs.push(("Value", "value", &key["value"]));
        if interp == "CubicHermite" {
            pairs.push(("In tangent", "in_tangent", key.get("in_tangent").unwrap_or(&zero)));
            pairs.push(("Out tangent", "out_tangent", key.get("out_tangent").unwrap_or(&zero)));
        }
        for (name, field, val) in pairs {
            fields.value(
                &format!("Key {index} {name}"),
                &format!("/settings/curve/keys/{index}/{field}"),
                val,
            );
        }
    }
}
