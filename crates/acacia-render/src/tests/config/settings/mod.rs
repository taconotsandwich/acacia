use acacia_binary::{Table, Value};
use acacia_core::{SettingBlend, SettingField, SettingRange};

use super::*;

fn field(name: &str, kind: SettingValueKind, default: SettingValue, range: Option<SettingRange>) -> SettingField {
    SettingField::new(
        name.to_owned(),
        kind,
        default,
        SettingBlend::Step,
        name.to_owned(),
        String::new(),
        range,
        Vec::new(),
        (kind == SettingValueKind::AssetReference).then(|| "acacia.image.texture".to_owned()),
        None,
        if name == "count" {
            vec!["amount".to_owned()]
        } else {
            Vec::new()
        },
    )
    .unwrap()
}

fn schema() -> Arc<SettingSchema> {
    Arc::new(
        SettingSchema::new(
            "test::feature".to_owned(),
            vec![
                field("on", SettingValueKind::Bool, SettingValue::Bool(true), None),
                field(
                    "count",
                    SettingValueKind::U32,
                    SettingValue::U32(4),
                    Some(SettingRange::new(Some(2.0), Some(8.0)).unwrap()),
                ),
                field("offset", SettingValueKind::I32, SettingValue::I32(-1), None),
                field(
                    "radius",
                    SettingValueKind::F32,
                    SettingValue::F32(0.5),
                    Some(SettingRange::new(Some(0.0), None).unwrap()),
                ),
                field(
                    "lut",
                    SettingValueKind::AssetReference,
                    SettingValue::AssetReference(AssetId::NIL),
                    None,
                ),
                field("tint", SettingValueKind::Color, SettingValue::Color(Color::WHITE), None),
            ],
        )
        .unwrap(),
    )
}

fn one(key: &str, value: Value) -> Table {
    Table::from([(key.to_owned(), value)])
}

#[test]
fn an_empty_table_reads_every_default_and_writes_every_field() {
    let block = settings_block(&schema(), &Table::new()).unwrap();

    assert_eq!(setting_bool(&block, "on"), Ok(true));
    assert_eq!(setting_u32(&block, "count"), Ok(4));
    assert_eq!(setting_i32(&block, "offset"), Ok(-1));
    assert_eq!(setting_f32(&block, "radius"), Ok(0.5));
    assert_eq!(setting_asset(&block, "lut"), Ok(None));
    assert!(block.values().iter().all(|value| !value.overrides));

    let table = settings_table(&block).unwrap();
    assert_eq!(table.get("on"), Some(&Value::Boolean(true)));
    assert_eq!(table.get("count"), Some(&Value::Integer(4)));
    assert_eq!(table.get("offset"), Some(&Value::Integer(-1)));
    assert_eq!(table.get("radius"), Some(&Value::Float(0.5)));
    assert_eq!(table.get("lut"), Some(&Value::String(String::new())));
    assert_eq!(table.len(), 6);
    assert_eq!(
        settings_block(&schema(), &table).unwrap().values(),
        block
            .values()
            .iter()
            .map(|value| {
                SettingOverride {
                    overrides: true,
                    value: value.value.clone(),
                }
            })
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_set_value_reads_back_marked_as_set_and_round_trips() {
    let id: AssetId = "6f1c3a52-7b5e-4c1d-9f0a-2b8e4d6c1a90".parse().unwrap();
    let mut table = one("count", Value::Integer(8));
    table.insert("radius".to_owned(), Value::Integer(2));
    table.insert("lut".to_owned(), Value::String(id.to_string()));
    let block = settings_block(&schema(), &table).unwrap();

    assert_eq!(setting_u32(&block, "count"), Ok(8));
    assert_eq!(setting_f32(&block, "radius"), Ok(2.0));
    assert_eq!(setting_asset(&block, "lut"), Ok(Some(id)));
    assert!(block.get("count").unwrap().overrides);
    assert!(!block.get("on").unwrap().overrides);

    let written = settings_table(&block).unwrap();
    assert_eq!(written.get("radius"), Some(&Value::Float(2.0)));
    let again = settings_block(&schema(), &written).unwrap();
    assert_eq!(setting_asset(&again, "lut"), Ok(Some(id)));
    assert_eq!(setting_u32(&again, "count"), Ok(8));
}

#[test]
fn a_former_name_reads_into_the_field_and_writes_back_under_its_name() {
    let block = settings_block(&schema(), &one("amount", Value::Integer(6))).unwrap();

    assert_eq!(setting_u32(&block, "count"), Ok(6));
    let written = settings_table(&block).unwrap();
    assert_eq!(written.get("count"), Some(&Value::Integer(6)));
    assert!(!written.contains_key("amount"));
}

#[test]
fn a_key_outside_the_schema_is_an_unknown_setting() {
    assert_eq!(
        settings_block(&schema(), &one("mystery", Value::Boolean(true))),
        Err(FeatureSettingError::UnknownSetting {
            schema: "test::feature".to_owned(),
            key: "mystery".to_owned(),
        })
    );
}

#[test]
fn a_value_of_the_wrong_kind_or_outside_its_rules_is_invalid() {
    for (key, value) in [
        ("on", Value::Integer(1)),
        ("count", Value::Integer(1)),
        ("count", Value::Integer(9)),
        ("count", Value::Integer(-4)),
        ("count", Value::Float(4.0)),
        ("offset", Value::Integer(i64::from(i32::MAX) + 1)),
        ("radius", Value::Float(-0.25)),
        ("radius", Value::Float(f64::NAN)),
        ("radius", Value::String("wide".to_owned())),
        ("lut", Value::String("not an id".to_owned())),
        ("tint", Value::Boolean(false)),
    ] {
        let error = settings_block(&schema(), &one(key, value.clone())).unwrap_err();
        assert!(
            matches!(
                &error,
                FeatureSettingError::InvalidValue { schema, key: named, .. }
                    if schema == "test::feature" && named == key
            ),
            "{key} = {value:?}: {error}"
        );
    }
}

#[test]
fn a_read_of_a_missing_field_or_of_another_kind_is_an_error() {
    let block = settings_block(&schema(), &Table::new()).unwrap();

    assert_eq!(
        setting_f32(&block, "missing"),
        Err(FeatureSettingError::UnknownSetting {
            schema: "test::feature".to_owned(),
            key: "missing".to_owned(),
        })
    );
    assert!(matches!(
        setting_bool(&block, "count"),
        Err(FeatureSettingError::InvalidValue { ref key, .. }) if key == "count"
    ));
    assert!(matches!(
        setting_enum(&block, "offset"),
        Err(FeatureSettingError::InvalidValue { ref key, .. }) if key == "offset"
    ));
    assert!(matches!(
        setting_i32(&block, "radius"),
        Err(FeatureSettingError::InvalidValue { ref key, .. }) if key == "radius"
    ));
    assert!(matches!(
        setting_asset(&block, "on"),
        Err(FeatureSettingError::InvalidValue { ref key, .. }) if key == "on"
    ));
    assert!(matches!(
        setting_u32(&block, "lut"),
        Err(FeatureSettingError::InvalidValue { ref key, .. }) if key == "lut"
    ));
}
