use acacia_curve::CurveKey;

use super::color::ParticleColor;
use super::*;

/// Parse `v = <source>` through the engine's binary value model, the path the
/// asset loader takes.
fn parse<T: DeserializeOwned>(source: &str) -> Result<T, String> {
    let document =
        toml::from_str::<acacia_binary::Value>(&format!("v = {source}")).map_err(|error| error.to_string())?;
    let value = document.get("v").cloned().expect("the `v` key is present");
    acacia_binary::from_value(value).map_err(|error| error.to_string())
}

fn round_trip<T: Serialize + DeserializeOwned>(value: &T) -> T {
    let json = serde_json::to_string(value).expect("serialize");
    serde_json::from_str(&json).expect("deserialize")
}

#[test]
fn bare_numbers_and_arrays_are_constants() {
    assert_eq!(
        parse::<ParticleValue<f32>>("2.5").unwrap(),
        ParticleValue::Constant(2.5)
    );
    // Integers are accepted where a number is expected.
    assert_eq!(parse::<ParticleValue<f32>>("3").unwrap(), ParticleValue::Constant(3.0));
    assert_eq!(
        parse::<ParticleValue<Vector3>>("[0.0, -9.81, 0.0]").unwrap(),
        ParticleValue::Constant(Vector3::new(0.0, -9.81, 0.0))
    );
    assert_eq!(
        parse::<ParticleColor>("[1.0, 0.5, 0.25, 1.0]").unwrap(),
        ParticleColor::Constant(Vector4::new(1.0, 0.5, 0.25, 1.0))
    );
}

#[test]
fn tables_dispatch_on_mode() {
    assert_eq!(
        parse::<ParticleValue<f32>>(r#"{ mode = "Range", min = 1.0, max = 2.0 }"#).unwrap(),
        ParticleValue::range(1.0, 2.0)
    );
    assert_eq!(
        parse::<ParticleValue<Vector2>>(
            r#"{ mode = "Range", min = [0.0, 0.0], max = [1.0, 2.0], random = "PerComponent" }"#
        )
        .unwrap(),
        ParticleValue::Range {
            min: Vector2::ZERO,
            max: Vector2::new(1.0, 2.0),
            random: RandomMode::PerComponent,
        }
    );
    assert_eq!(
        parse::<ParticleValue<f32>>(r#"{ mode = "Constant", value = 4.0 }"#).unwrap(),
        ParticleValue::Constant(4.0)
    );
    assert_eq!(
        parse::<ParticleValue<f32>>(r#"{ mode = "Binding", parameter = "wind" }"#).unwrap(),
        ParticleValue::binding("wind")
    );
}

#[test]
fn curves_default_their_multiplier_to_one_and_sort_their_keys() {
    let value = parse::<ParticleValue<f32>>(
        r#"{ mode = "Curve", curve = { keys = [{ time = 1.0, value = 0.0 }, { time = 0.0, value = 2.0 }] } }"#,
    )
    .unwrap();
    let ParticleValue::Curve { curve, multiplier } = value else {
        panic!("expected a curve, got {value:?}");
    };
    assert_eq!(multiplier, 1.0);
    assert_eq!(
        curve.keys().collect::<Vec<_>>(),
        [CurveKey::new(0.0, 2.0), CurveKey::new(1.0, 0.0)]
    );
}

#[test]
fn unknown_modes_and_fields_are_rejected() {
    assert!(parse::<ParticleValue<f32>>(r#"{ mode = "Sometimes", value = 1.0 }"#).is_err());
    let error = parse::<ParticleValue<f32>>(r#"{ mode = "Range", min = 1.0, max = 2.0, maximum = 3.0 }"#).unwrap_err();
    assert!(error.contains("maximum"), "{error}");
    // A table without a mode is not a constant.
    assert!(parse::<ParticleValue<f32>>("{ value = 1.0 }").is_err());
}

#[test]
fn a_number_where_a_vector_is_expected_is_an_error() {
    assert!(parse::<ParticleValue<Vector3>>("1.0").is_err());
    assert!(parse::<ParticleValue<f32>>("[1.0, 2.0]").is_err());
}

#[test]
fn constants_serialize_bare_and_other_modes_as_tagged_tables() {
    let constant = serde_json::to_value(ParticleValue::Constant(1.5f32)).unwrap();
    assert_eq!(constant, serde_json::json!(1.5));
    let range = serde_json::to_value(ParticleValue::range(1.0f32, 2.0)).unwrap();
    assert_eq!(range, serde_json::json!({ "mode": "Range", "min": 1.0, "max": 2.0 }));
}

#[test]
fn every_mode_round_trips() {
    let curve = Curve::from_pairs([(0.0, 1.0f32), (1.0, 0.0)]).unwrap();
    let values: Vec<ParticleValue<f32>> = vec![
        ParticleValue::Constant(3.0),
        ParticleValue::range(1.0, 2.0),
        ParticleValue::Curve {
            curve: curve.clone(),
            multiplier: 2.0,
        },
        ParticleValue::RangeCurve {
            min: curve.clone(),
            max: Curve::constant(5.0).unwrap(),
            multiplier: 1.0,
            random: RandomMode::PerComponent,
        },
        ParticleValue::Binding {
            parameter: "p".into(),
            multiplier: 0.5,
        },
        ParticleValue::Expression {
            source: "age * 2".into(),
        },
    ];
    for value in values {
        assert_eq!(round_trip(&value), value);
    }

    let gradient = Curve::from_pairs([(0.0, Vector4::ONE), (1.0, Vector4::ZERO)]).unwrap();
    let colors = vec![
        ParticleColor::Constant(Vector4::new(1.0, 0.0, 0.0, 1.0)),
        ParticleColor::Range {
            min: Vector4::ZERO,
            max: Vector4::ONE,
            random: RandomMode::Uniform,
        },
        ParticleColor::gradient(gradient.clone()),
        ParticleColor::TwoGradients {
            min: gradient.clone(),
            max: gradient.clone(),
        },
        ParticleColor::RandomColor { gradient },
        ParticleColor::Binding {
            parameter: "tint".into(),
            intensity: 2.0,
        },
    ];
    for color in colors {
        assert_eq!(round_trip(&color), color);
    }
}

#[test]
fn authored_numbers_cover_every_key_and_multiplier() {
    let value = ParticleValue::Curve {
        curve: Curve::from_pairs([(0.0, Vector2::new(1.0, 2.0)), (1.0, Vector2::new(3.0, 4.0))]).unwrap(),
        multiplier: 5.0,
    };
    assert_eq!(value.authored_numbers(), vec![1.0, 2.0, 3.0, 4.0, 5.0]);
    assert_eq!(ParticleValue::<f32>::binding("x").authored_numbers(), vec![1.0]);
}

#[test]
fn color_authored_numbers_cover_every_variant() {
    let a = Vector4::new(1.0, 2.0, 3.0, 4.0);
    let b = Vector4::new(5.0, 6.0, 7.0, 8.0);
    let curve_a = Curve::from_pairs([(0.0, a)]).unwrap();
    let curve_b = Curve::from_pairs([(0.0, b)]).unwrap();

    assert_eq!(ParticleColor::Constant(a).authored_numbers(), vec![1.0, 2.0, 3.0, 4.0]);
    assert_eq!(
        ParticleColor::Range {
            min: a,
            max: b,
            random: RandomMode::Uniform,
        }
        .authored_numbers(),
        vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
    );
    assert_eq!(
        ParticleColor::Gradient {
            gradient: curve_a.clone(),
        }
        .authored_numbers(),
        vec![1.0, 2.0, 3.0, 4.0]
    );
    assert_eq!(
        ParticleColor::RandomColor {
            gradient: curve_a.clone(),
        }
        .authored_numbers(),
        vec![1.0, 2.0, 3.0, 4.0]
    );
    assert_eq!(
        ParticleColor::TwoGradients {
            min: curve_a,
            max: curve_b,
        }
        .authored_numbers(),
        vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
    );
    assert_eq!(
        ParticleColor::Binding {
            parameter: "tint".into(),
            intensity: 2.5,
        }
        .authored_numbers(),
        vec![2.5]
    );
    assert!(
        ParticleColor::Expression { source: "white".into() }
            .authored_numbers()
            .is_empty()
    );
}
