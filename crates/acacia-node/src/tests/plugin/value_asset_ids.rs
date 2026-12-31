use acacia_binary::{Table, Value};
use acacia_core::AssetId;

use crate::collect_value_asset_ids;

fn id(value: AssetId) -> Value {
    Value::String(value.to_string())
}

#[test]
fn every_asset_id_of_a_value_is_collected_in_walk_order() {
    let [top, nested, first, second, keyed] = core::array::from_fn(|_| AssetId::new());
    let value = Value::Table(Table::from([
        ("a_top".to_string(), id(top)),
        (
            "b_struct".to_string(),
            Value::Table(Table::from([("item".to_string(), id(nested))])),
        ),
        (
            "c_list".to_string(),
            Value::Array(vec![id(first), id(second), id(first)]),
        ),
        (
            "d_dictionary".to_string(),
            Value::Table(Table::from([("hero".to_string(), id(keyed))])),
        ),
    ]));

    let mut ids = vec![top];
    collect_value_asset_ids(&value, &mut ids);

    assert_eq!(ids, [top, top, nested, first, second, first, keyed]);
}

#[test]
fn a_value_that_names_no_asset_collects_nothing() {
    let value = Value::Table(Table::from([
        ("nil".to_string(), id(AssetId::NIL)),
        ("unset".to_string(), Value::String(String::new())),
        ("path".to_string(), Value::String("Textures/icon.png".to_string())),
        (
            "almost".to_string(),
            Value::String("3f2a8c1e-5b7d-4e9a-a1c2-6d8e0f4b7a9".to_string()),
        ),
        ("count".to_string(), Value::Integer(3)),
        ("scale".to_string(), Value::Float(1.5)),
        ("on".to_string(), Value::Boolean(true)),
        ("when".to_string(), Value::Datetime("1979-05-27T07:32:00Z".to_string())),
    ]));

    let mut ids = Vec::new();
    collect_value_asset_ids(&value, &mut ids);

    assert!(ids.is_empty(), "{ids:?}");
}
