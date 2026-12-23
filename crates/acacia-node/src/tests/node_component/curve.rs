//! `OptionalCurveField`: an optional scalar curve authored as the curve's
//! serde table, absent when unset.

use acacia_api_desc::FieldType;
use acacia_binary::{Table, Value};
use acacia_curve::{Curve, CurveExtrapolation, CurveInterpolation, CurveKey};

use super::OptionalCurveField;
use crate::node_component::DescriptorFieldGroup;

fn falloff() -> Curve<f32> {
    let mut curve = Curve::new(
        vec![
            CurveKey {
                in_tangent: Some(0.0),
                out_tangent: Some(-0.5),
                ..CurveKey::new(0.0, 1.0)
            },
            CurveKey {
                in_weight: Some(0.25),
                ..CurveKey::new(1.0, 0.0)
            },
        ],
        CurveInterpolation::CubicHermite,
    );
    curve.post_extrapolation = CurveExtrapolation::Linear;
    curve
}

fn decode(table: &Table) -> Result<Option<Curve<f32>>, crate::error::NodeError> {
    OptionalCurveField::decode_group("CurveProbe", "Falloff", table)
}

#[test]
fn a_set_curve_round_trips_through_its_serde_table() {
    let mut table = Table::new();
    OptionalCurveField::encode_group(&Some(falloff()), "Falloff", &mut table);

    let stored = table.get("Falloff").and_then(Value::as_table).expect("curve table");
    assert_eq!(stored.get("interpolation"), Some(&Value::String("CubicHermite".into())));
    assert_eq!(stored.get("post_extrapolation"), Some(&Value::String("Linear".into())));
    assert_eq!(stored.get("keys").and_then(Value::as_array).map(Vec::len), Some(2));
    assert_eq!(decode(&table).unwrap(), Some(falloff()));
}

#[test]
fn an_unset_curve_leaves_its_key_out_and_reads_back_unset() {
    let mut table = Table::new();
    OptionalCurveField::encode_group(&None, "Falloff", &mut table);

    assert!(table.is_empty());
    assert_eq!(decode(&table).unwrap(), None);
}

#[test]
fn a_curve_table_without_keys_reads_back_unset() {
    for curve in [
        Table::new(),
        Table::from_iter([("keys".to_string(), Value::Array(Vec::new()))]),
    ] {
        let table = Table::from_iter([("Falloff".to_string(), Value::Table(curve))]);
        assert_eq!(decode(&table).unwrap(), None);
    }
}

#[test]
fn a_value_that_is_not_a_curve_is_rejected_with_the_field_named() {
    let not_a_table = Table::from_iter([("Falloff".to_string(), Value::Float(1.0))]);
    let bad_key = Table::from_iter([(
        "Falloff".to_string(),
        Value::Table(Table::from_iter([(
            "keys".to_string(),
            Value::Array(vec![Value::Table(Table::from_iter([(
                "time".to_string(),
                Value::String("soon".into()),
            )]))]),
        )])),
    )]);

    for table in [not_a_table, bad_key] {
        let message = decode(&table).unwrap_err().to_string();
        assert!(message.contains("CurveProbe"), "{message}");
        assert!(message.contains("field 'Falloff'"), "{message}");
    }
}

#[test]
fn the_descriptor_spells_the_curve_table() {
    let fields = OptionalCurveField::group_fields("Falloff", "Falloff");
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].name, "Falloff");
    let FieldType::Table { fields: curve } = &fields[0].ty else {
        panic!("a curve is a table, got {:?}", fields[0].ty);
    };
    let names: Vec<&str> = curve.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(
        names,
        ["keys", "interpolation", "pre_extrapolation", "post_extrapolation"]
    );
    let FieldType::Array { element } = &curve[0].ty else {
        panic!("keys are an array, got {:?}", curve[0].ty);
    };
    let FieldType::Table { fields: key } = element.as_ref() else {
        panic!("a key is a table, got {element:?}");
    };
    let names: Vec<&str> = key.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(
        names,
        ["time", "value", "in_tangent", "out_tangent", "in_weight", "out_weight"]
    );
    assert!(key.iter().all(|field| field.ty == FieldType::F32));
}
