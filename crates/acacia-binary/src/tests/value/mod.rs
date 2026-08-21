use super::*;
use alloc::vec;
use serde::Deserialize;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Fixture {
    name: String,
    count: i32,
    enabled: bool,
    weights: Vec<f32>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct OptionalFixture {
    name: String,
    note: Option<String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Mode {
    Idle,
    Named(String),
    Pair(i32, bool),
    Config { enabled: bool },
}

#[test]
fn serde_round_trip_uses_native_value_shapes() {
    let fixture = Fixture {
        name: "hero".to_owned(),
        count: 3,
        enabled: true,
        weights: vec![1.0, 2.5],
    };
    let value = to_value(&fixture).unwrap();
    assert_eq!(value["name"].as_str(), Some("hero"));
    assert_eq!(value["count"].as_integer(), Some(3));
    assert_eq!(from_value::<Fixture>(value).unwrap(), fixture);
}

#[test]
fn absent_struct_fields_are_omitted_without_adding_a_null_variant() {
    let fixture = OptionalFixture {
        name: "hero".to_owned(),
        note: None,
    };
    let value = to_value(&fixture).unwrap();
    assert_eq!(value.as_table().unwrap().len(), 1);
    assert_eq!(value["name"].as_str(), Some("hero"));
    assert_eq!(from_value::<OptionalFixture>(value).unwrap(), fixture);
}

#[test]
fn absent_array_elements_are_rejected_instead_of_changing_positions() {
    let error = to_value(vec![Some(1_i32), None]).unwrap_err();
    assert_eq!(error.to_string(), "null has no Acacia array representation");
}

#[test]
fn direct_value_deserializer_supports_serde_enum_shapes() {
    for mode in [
        Mode::Idle,
        Mode::Named("player".to_owned()),
        Mode::Pair(7, true),
        Mode::Config { enabled: false },
    ] {
        let value = to_value(&mode).unwrap();
        assert_eq!(from_value::<Mode>(value).unwrap(), mode);
    }
}

#[test]
fn direct_serializer_rejects_values_the_binary_tree_cannot_represent() {
    assert_eq!(
        to_value(None::<i32>).unwrap_err().to_string(),
        "null has no Acacia value representation"
    );
    assert_eq!(
        to_value(f64::NAN).unwrap_err().to_string(),
        "non-finite float has no Acacia value representation"
    );
    assert_eq!(
        from_value::<f64>(Value::Float(f64::INFINITY))
            .unwrap_err()
            .to_string(),
        "non-finite float cannot be deserialized"
    );
}
