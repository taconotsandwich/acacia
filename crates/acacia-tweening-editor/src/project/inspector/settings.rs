use serde_json::Value;

use super::Fields;

pub(super) const MODES: &[&str] = &["Restart", "Yoyo", "Rewind", "Incremental"];
pub(super) const CLOCKS: &[&str] = &["Scaled", "Unscaled", "Manual"];
pub(super) const PHASES: &[&str] = &["Update", "Fixed update", "Late update", "Early update"];
pub(super) const CONFLICTS: &[&str] = &["Replace", "Reject", "Coexist"];
pub(super) const EASES: &[(&str, &str)] = &[
    ("Built-in", "built_in"),
    ("Back in", "in_back"),
    ("Back out", "out_back"),
    ("Back in/out", "in_out_back"),
    ("Elastic in", "in_elastic"),
    ("Elastic out", "out_elastic"),
    ("Elastic in/out", "in_out_elastic"),
    ("Curve", "curve"),
];

pub(super) fn fields(fields: &mut Fields<'_>, settings: &Value) {
    fields.value("Delay (s)", "/settings/delay", &settings["delay"]);
    fields.value(
        "Time scale",
        "/settings/time_scale",
        &settings["time_scale"],
    );
    fields.enumeration("Clock", "/settings/clock", &settings["clock"], CLOCKS);
    fields.enumeration(
        "Update phase",
        "/settings/update_phase",
        &settings["update_phase"],
        PHASES,
    );
    fields.enumeration(
        "Conflict",
        "/settings/conflict",
        &settings["conflict"],
        CONFLICTS,
    );
    fields.enumeration(
        "Repeat mode",
        "@repeat-mode",
        &settings["cycle_mode"],
        MODES,
    );
    let legs = settings["cycles"].as_u64().expect("cycles");
    fields.boolean("Repeat forever", "@forever", legs == 0);
    if legs != 0 {
        let round_trip = matches!(settings["cycle_mode"].as_u64(), Some(1 | 2));
        fields.value(
            if round_trip {
                "Round trips"
            } else {
                "Iterations"
            },
            "@repeat-count",
            &(legs / if round_trip { 2 } else { 1 }).into(),
        );
    }
    let ease = &settings["ease"];
    let kind = ease["kind"].as_str().unwrap_or("built_in");
    fields.options(
        "Easing",
        "@ease",
        EASES
            .iter()
            .find(|(_, key)| *key == kind)
            .expect("ease kind")
            .0,
        &EASES.iter().map(|(label, _)| *label).collect::<Vec<_>>(),
    );
    match kind {
        "built_in" => {
            let index = ease
                .as_u64()
                .or_else(|| ease["ease"].as_u64())
                .expect("ease") as usize;
            let options = built_ins();
            fields.options("Function", "@built-in", &options[index], &options);
        }
        "curve" => curve_fields(fields, ease),
        key if key.ends_with("back") => {
            fields.value("Overshoot", "/settings/ease/overshoot", &ease["overshoot"])
        }
        _ => {
            fields.value("Amplitude", "/settings/ease/amplitude", &ease["amplitude"]);
            fields.value("Period", "/settings/ease/period", &ease["period"]);
        }
    }
}

pub(super) fn built_ins() -> Vec<String> {
    acacia_tween::ease::EaseKind::ALL
        .iter()
        .map(|v| format!("{v:?}"))
        .collect()
}

fn curve_fields(fields: &mut Fields<'_>, ease: &Value) {
    fields.enumeration(
        "Interpolation",
        "/settings/ease/interpolation",
        &ease["interpolation"],
        &["Linear", "Cubic Hermite"],
    );
    let keys = ease["keys"].as_array().expect("curve keys");
    fields.value(
        "Insert key at",
        "@insert-key",
        &Value::String(String::new()),
    );
    let mut actions = vec!["Choose key".to_string()];
    actions.extend((1..keys.len() - 1).map(|i| format!("Key {i}")));
    if actions.len() > 1 {
        fields.options("Remove key", "@remove-key", "Choose key", &actions);
    }
    for (index, key) in keys.iter().enumerate() {
        for (part, name) in ["Time", "Value", "In tangent", "Out tangent"]
            .iter()
            .enumerate()
        {
            // Endpoints stay at zero and one. Interior times and all values /
            // tangents can be edited without rebuilding or baking the curve.
            if part == 0 && (index == 0 || index == keys.len() - 1) {
                continue;
            }
            if part >= 2 && ease["interpolation"] == 0 {
                continue;
            }
            fields.value(
                &format!("Key {index} {name}"),
                &format!("/settings/ease/keys/{index}/{part}"),
                &key[part],
            );
        }
    }
}
