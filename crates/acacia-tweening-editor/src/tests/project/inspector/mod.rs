use acacia_tween::{TweenClip, TweenTarget};
use serde_json::json;

use super::*;

fn document() -> TweenDocument {
    let clip = TweenClip::sequence()
        .append(
            TweenClip::to(
                TweenTarget::<acacia_core::Vector3>::named("position").unwrap(),
                acacia_core::Vector3::ONE,
                2.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
    TweenDocument::read(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap()
}

fn apply(document: &mut TweenDocument, path: &str, value: &str) {
    edit::apply(document, &format!("tween:1:{path}"), value).unwrap();
    document.encode().unwrap();
}

#[test]
fn inspector_edits_typed_values_bindings_and_round_trip_units() {
    let mut doc = document();
    apply(&mut doc, "/target/name", "actor.position");
    apply(&mut doc, "/to", "4, 5, 6");
    apply(&mut doc, "@capture", "false");
    apply(&mut doc, "/from", "1, 2, 3");
    apply(&mut doc, "@repeat-count", "3");
    apply(&mut doc, "@repeat-mode", "Yoyo");
    assert_eq!(doc.nodes()[1]["settings"]["cycles"], 6);
    assert_eq!(doc.clip().unwrap().duration(), 12.);
    apply(&mut doc, "@repeat-mode", "Restart");
    assert_eq!(doc.nodes()[1]["settings"]["cycles"], 3);
    apply(&mut doc, "@forever", "true");
    assert!(doc.clip().unwrap().duration().is_infinite());
    apply(&mut doc, "@forever", "false");
    apply(&mut doc, "/settings/time_scale", "2");
    apply(&mut doc, "/settings/delay", "0.5");
    apply(&mut doc, "@start", "1");
    apply(&mut doc, "/settings/clock", "Manual");
    apply(&mut doc, "/settings/update_phase", "Early update");
    apply(&mut doc, "/settings/conflict", "Coexist");
    assert_eq!(doc.clip().unwrap().duration(), 2.25);
    assert_eq!(doc.nodes()[1]["from"], json!({"vec3": [1., 2., 3.]}));
    assert_eq!(doc.nodes()[1]["to"], json!({"vec3": [4., 5., 6.]}));
    assert_eq!(doc.nodes()[1]["target"]["name"], "actor.position");
    apply(&mut doc, "@capture", "true");
    assert!(doc.nodes()[1]["from"].is_null());
    assert!(edit::apply(&mut doc, "tween:1:/to", "1,2").is_err());
    assert!(edit::apply(&mut doc, "tween:1:/to", "NaN,2,3").is_err());
    assert!(edit::apply(&mut doc, "tween:1:/settings/clock", "3").is_err());
    assert!(edit::apply(&mut doc, "tween:1:@repeat-count", "0").is_err());
}

#[test]
fn inspector_preserves_custom_curves_when_inserting_keys() {
    let mut doc = document();
    apply(&mut doc, "@ease", "Curve");
    apply(&mut doc, "@curve-interpolation", "Cubic Hermite");
    apply(&mut doc, "/settings/curve/keys/0/out_tangent", "3");
    apply(&mut doc, "/settings/curve/keys/1/in_tangent", "-2");
    let evaluate = |doc: &TweenDocument, time| {
        // Native decoding is the authority for curve and repeat semantics.
        let mut value = doc.nodes()[1].clone();
        value["parent"] = (-1).into();
        value["at"] = 0.into();
        acacia_tween::engine::clip_deserialize(
            &serde_json::to_vec(&json!({"version": acacia_tween::wire::TWEEN_CLIP_VERSION, "nodes": [value]})).unwrap(),
        )
        .unwrap()
        .settings()
        .evaluate(time)
    };
    let before: Vec<_> = (0..=100).map(|i| evaluate(&doc, i as f32 / 100.)).collect();
    apply(&mut doc, "@insert-key", "0.4");
    for (i, expected) in before.iter().enumerate() {
        assert!((evaluate(&doc, i as f32 / 100.) - expected).abs() < 0.00001);
    }
    assert!(edit::apply(&mut doc, "tween:1:@insert-key", "0.4").is_err());
    assert!(edit::apply(&mut doc, "tween:1:@insert-key", "0").is_err());
    assert!(edit::apply(&mut doc, "tween:1:@remove-key", "Key 0").is_err());
    apply(&mut doc, "@remove-key", "Key 1");
    assert_eq!(doc.nodes()[1]["settings"]["curve"]["keys"].as_array().unwrap().len(), 2);
}

#[test]
fn inspector_curve_edits_keep_the_curve_extrapolation() {
    let mut doc = document();
    apply(&mut doc, "@ease", "Curve");
    let mut curve = doc.nodes()[1]["settings"]["curve"].clone();
    curve["pre_extrapolation"] = "PingPong".into();
    curve["post_extrapolation"] = "Loop".into();
    doc.set_field(1, "/settings/curve", curve).unwrap();
    for (path, value) in [
        ("@curve-interpolation", "Cubic Hermite"),
        ("/settings/curve/keys/0/out_tangent", "3"),
        ("@insert-key", "0.4"),
        ("@remove-key", "Key 1"),
    ] {
        apply(&mut doc, path, value);
        let curve = &doc.nodes()[1]["settings"]["curve"];
        assert_eq!(curve["pre_extrapolation"], "PingPong", "{path}");
        assert_eq!(curve["post_extrapolation"], "Loop", "{path}");
    }
}

#[test]
fn inspector_exposes_all_native_easing_functions_and_effect_controls() {
    let mut doc = document();
    for ease in settings::built_ins() {
        apply(&mut doc, "@built-in", &ease);
    }
    for (label, _) in settings::EASES {
        apply(&mut doc, "@ease", label);
    }
    apply(&mut doc, "@ease", "Back");
    apply(&mut doc, "/settings/ease/Back/overshoot", "2.5");
    apply(&mut doc, "@ease", "Back");
    assert_eq!(doc.nodes()[1]["settings"]["ease"]["Back"]["overshoot"], 2.5);
    apply(&mut doc, "@effect", "Shake");
    apply(&mut doc, "/effect/frequency", "5");
    apply(&mut doc, "/effect/damping", "4");
    apply(&mut doc, "/effect/seed", "4294967295");
    apply(&mut doc, "@effect", "Punch");
    assert_eq!(doc.nodes()[1]["effect"], json!({"kind":1,"frequency":5,"damping":4}));
    apply(&mut doc, "@effect", "None");
    assert!(doc.nodes()[1]["effect"].is_null());
}

#[test]
fn parent_changes_reject_cycles_and_bad_assets_report_errors() {
    let mut doc = document();
    doc.insert(0, 0., &TweenClip::sequence()).unwrap();
    apply(&mut doc, "@parent", "Sequence #2");
    assert_eq!(doc.nodes()[2]["parent"], 1);
    assert!(edit::apply(&mut doc, "tween:1:@parent", "Sequence #1").is_err());
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("bad.tween.json"), "{}").unwrap();
    let rows = inspector_fields(temp.path(), "bad.tween.json");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Error");
    assert!(!rows[0].editable);
    assert!(inspector_fields(temp.path(), "other.json").is_empty());
}
