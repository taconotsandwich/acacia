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
        from_value::<f64>(Value::Float(f64::INFINITY)).unwrap_err().to_string(),
        "non-finite float cannot be deserialized"
    );
}

#[test]
fn each_value_answers_only_its_own_kind() {
    let mut table = Table::new();
    table.insert("key".to_owned(), Value::Boolean(true));
    let values = [
        Value::String("text".to_owned()),
        Value::Integer(7),
        Value::Float(2.5),
        Value::Boolean(true),
        Value::Datetime("1979-05-27".to_owned()),
        Value::Array(vec![Value::Integer(1)]),
        Value::Table(table.clone()),
    ];
    for (kind, value) in values.iter().enumerate() {
        let expected: [bool; 7] = core::array::from_fn(|other| other == kind);
        let is = [
            value.is_str(),
            value.is_integer(),
            value.is_float(),
            value.is_bool(),
            value.is_datetime(),
            value.is_array(),
            value.is_table(),
        ];
        let answers = [
            value.as_str().is_some(),
            value.as_integer().is_some(),
            value.as_float().is_some(),
            value.as_bool().is_some(),
            value.as_datetime().is_some(),
            value.as_array().is_some(),
            value.as_table().is_some(),
        ];
        assert_eq!(is, expected, "{value}");
        assert_eq!(answers, expected, "{value}");
    }
    assert_eq!(values[0].as_str(), Some("text"));
    assert_eq!(values[1].as_integer(), Some(7));
    assert_eq!(values[2].as_float(), Some(2.5));
    assert_eq!(values[3].as_bool(), Some(true));
    assert_eq!(values[4].as_datetime(), Some("1979-05-27"));
    assert_eq!(values[5].as_array(), Some(&vec![Value::Integer(1)]));
    assert_eq!(values[6].as_table(), Some(&table));
}

#[test]
fn integer_and_boolean_map_keys_become_string_keys() {
    let integers = BTreeMap::from([(1_i32, "one"), (-2, "minus two")]);
    let value = to_value(&integers).unwrap();
    assert_eq!(value["1"].as_str(), Some("one"));
    assert_eq!(value["-2"].as_str(), Some("minus two"));

    let booleans = BTreeMap::from([(true, 1_i32)]);
    assert_eq!(to_value(&booleans).unwrap()["true"].as_integer(), Some(1));

    let arrays = BTreeMap::from([(vec![1_i32], 1_i32)]);
    assert_eq!(
        to_value(&arrays).unwrap_err().to_string(),
        "Acacia table keys must be strings"
    );
}

#[test]
fn u64_serde_round_trips_across_signed_boundary() {
    for small in [0_u64, 42, i64::MAX as u64] {
        let encoded = u64_to_value(small);
        assert_eq!(encoded, Value::Integer(small as i64));
        assert_eq!(value_to_u64(&encoded), Some(small));
        assert_eq!(to_value(small).unwrap(), encoded);
        assert_eq!(from_value::<u64>(encoded).unwrap(), small);
    }
    for large in [i64::MAX as u64 + 1, u64::MAX] {
        let encoded = u64_to_value(large);
        assert_eq!(encoded, Value::String(large.to_string()));
        assert_eq!(value_to_u64(&encoded), Some(large));
        assert_eq!(to_value(large).unwrap(), encoded);
        assert_eq!(from_value::<u64>(encoded).unwrap(), large);
    }
    assert_eq!(value_to_u64(&Value::String(" 42 ".to_owned())), Some(42));
    assert_eq!(value_to_u64(&Value::String("\u{a0}42".to_owned())), None);
    assert_eq!(value_to_u64(&Value::Integer(-1)), None);
    assert!(from_value::<u64>(Value::Integer(-1)).is_err());
    assert!(from_value::<u64>(Value::String("18446744073709551616".to_owned())).is_err());
}

#[test]
fn f32_to_decimal_f64_preserves_shortest_decimal_and_f32_bits() {
    assert_eq!(f32_to_decimal_f64(0.1_f32), 0.1_f64);
    assert_eq!(f32_to_decimal_f64(0.3_f32), 0.3_f64);
    assert_eq!(f32_to_decimal_f64(-1.2_f32), -1.2_f64);
    assert_eq!(to_value(0.3_f32).unwrap(), Value::Float(0.3_f64));
    assert_eq!(to_value(f64::from(0.3_f32)).unwrap(), Value::Float(f64::from(0.3_f32)));
    for sample in [
        0.0_f32,
        -0.0_f32,
        0.1_f32,
        0.3_f32,
        -1.2_f32,
        f32::from_bits(1),
        -f32::from_bits(1),
        f32::MIN_POSITIVE,
        f32::MAX,
        f32::MIN,
    ] {
        let converted = f32_to_decimal_f64(sample);
        assert_eq!((converted as f32).to_bits(), sample.to_bits(), "{sample}");
    }
}
