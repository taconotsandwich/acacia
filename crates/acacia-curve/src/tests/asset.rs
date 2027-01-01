use alloc::string::{String, ToString};
use alloc::vec;

use acacia_core::Asset;
use serde_json::{Value as Json, json};

use crate::engine::read_float_curve;
use crate::{Curve, CurveError, CurveExtrapolation, CurveInterpolation, CurveKey, Ease, FloatCurve};

fn read(document: Json) -> Result<FloatCurve, serde_json::Error> {
    read_float_curve(document)
}

/// The saved document of a float curve whose curve is `curve`.
fn document(curve: Json) -> Json {
    json!({ "type": FloatCurve::TYPE_NAME, "schema": 0, "curve": curve })
}

fn refusal(document: Json) -> String {
    read(document).unwrap_err().to_string()
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() < 1e-6, "{what}: {actual} != {expected}");
}

#[test]
fn an_authored_document_reads_as_its_curve() {
    let text = r#"
type = "acacia.curve.floatcurve"
schema = 0

[curve]
interpolation = "CubicHermite"
post_extrapolation = "PingPong"
keys = [
    { time = 1.0, value = 4.0, in_tangent = 0.0, out_tangent = 0.0 },
    { time = 0.0, value = 0.0, in_tangent = 0.0, out_tangent = 0.0 },
]
"#;
    let asset = read(toml::from_str(text).unwrap()).unwrap();
    let expected = Curve::new(
        vec![
            CurveKey::hermite(0.0, 0.0, 0.0, 0.0),
            CurveKey::hermite(1.0, 4.0, 0.0, 0.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap()
    .with_post_extrapolation(CurveExtrapolation::PingPong);
    assert_eq!(asset.curve(), &expected);
    assert_close(asset.curve().sample(0.5), 2.0, "the middle of the rise");
    assert_close(
        asset.curve().sample(1.25),
        asset.curve().sample(0.75),
        "the repeat runs backwards",
    );
}

#[test]
fn every_field_of_a_key_is_read() {
    let text = r#"
type = "acacia.curve.floatcurve"
schema = 0

[curve]
pre_extrapolation = "Loop"
post_extrapolation = "Linear"
keys = [
    { time = 0.0, value = 1.0 },
    { time = 0.5, value = 3.0, ease = { CubicBezier = { x1 = 0.42, y1 = 0.0, x2 = 0.58, y2 = 1.0 } } },
    { time = 2.0, value = -1.0, in_tangent = 0.5, out_tangent = 0.0, in_weight = 0.25, out_weight = 0.75 },
]
"#;
    let expected = Curve::new(
        vec![
            CurveKey::new(0.0, 1.0),
            CurveKey::with_ease(0.5, 3.0, Ease::EASE_IN_OUT),
            CurveKey::weighted(2.0, -1.0, 0.5, 0.0, 0.25, 0.75),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap()
    .with_pre_extrapolation(CurveExtrapolation::Loop)
    .with_post_extrapolation(CurveExtrapolation::Linear);
    assert_eq!(read(toml::from_str(text).unwrap()).unwrap().curve(), &expected);
}

#[test]
fn an_asset_without_keys_keeps_its_settings_and_samples_zero() {
    let asset = read(document(json!({
        "keys": [],
        "interpolation": "Step",
        "pre_extrapolation": "Loop",
        "post_extrapolation": "PingPong",
    })))
    .unwrap();
    assert!(asset.curve().is_empty());
    assert_eq!(asset.curve().interpolation(), CurveInterpolation::Step);
    assert_eq!(asset.curve().pre_extrapolation(), CurveExtrapolation::Loop);
    assert_eq!(asset.curve().post_extrapolation(), CurveExtrapolation::PingPong);
    assert_eq!(asset.curve().sample(3.0), 0.0);
}

#[test]
fn a_document_of_another_type_or_schema_is_refused() {
    let mut other = document(json!({ "keys": [] }));
    other["type"] = json!("acacia.loader.text");
    assert!(refusal(other).contains("found acacia.loader.text"));

    let mut later = document(json!({ "keys": [] }));
    later["schema"] = json!(1);
    assert!(refusal(later).contains("schema 1"));

    let mut unknown = document(json!({ "keys": [] }));
    unknown["name"] = json!("ramp");
    assert!(refusal(unknown).contains("unknown field `name`"));

    for key in ["type", "schema", "curve"] {
        let mut missing = document(json!({ "keys": [] }));
        missing.as_object_mut().unwrap().remove(key);
        assert!(
            refusal(missing).contains(&alloc::format!("missing field `{key}`")),
            "{key}"
        );
    }
}

#[test]
fn keys_the_strict_constructor_refuses_are_refused() {
    let repeated = document(json!({
        "keys": [{ "time": 0.0, "value": 0.0 }, { "time": 0.0, "value": 1.0 }],
    }));
    assert!(refusal(repeated).contains(&CurveError::DuplicateTime.to_string()));

    let overflowing = document(json!({
        "interpolation": "CubicHermite",
        "keys": [
            { "time": 0.0, "value": 0.0, "out_tangent": 1e38 },
            { "time": 100.0, "value": 0.0, "in_tangent": 1e38 },
        ],
    }));
    assert!(refusal(overflowing).contains(&CurveError::HermiteOverflow.to_string()));
}

#[test]
fn a_key_with_an_ease_and_a_tangent_is_refused_by_its_time() {
    let keys = |tangents: &[&str]| {
        let mut eased = json!({ "time": 0.5, "value": 1.0, "ease": "InQuad", "in_weight": 0.5 });
        for tangent in tangents {
            eased[*tangent] = json!(2.0);
        }
        document(json!({
            "interpolation": "CubicHermite",
            "keys": [{ "time": 0.0, "value": 0.0, "out_tangent": 1.0 }, eased, { "time": 2.0, "value": 3.0 }],
        }))
    };
    for tangents in [&["in_tangent"][..], &["out_tangent"], &["in_tangent", "out_tangent"]] {
        let message = refusal(keys(tangents));
        assert!(
            message.contains("the key at time 0.5 has an ease and a tangent"),
            "{message}"
        );
    }
    let eased = read(keys(&[])).unwrap();
    assert_eq!(eased.curve().key(1).unwrap().ease, Some(Ease::InQuad));
}
