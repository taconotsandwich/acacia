use super::InputSettings;
use acacia_app::SettingsProvider;
use acacia_binary::{Table, Value};

fn settings_with_input(input: Table) -> Table {
    Table::from([("input".into(), Value::Table(input))])
}

#[test]
fn raw_input_settings_refuse_unknown_keys() {
    let root = Table::from([("default_scheme".into(), Value::Table(Table::new()))]);
    let error = InputSettings::from_settings_table(&root)
        .expect_err("unknown settings keys must be refused without action maps enabled");
    assert!(
        error.to_string().contains("unknown field `default_scheme`"),
        "{error}"
    );
}

#[test]
fn raw_input_settings_refuse_a_bad_input_table() {
    let unknown = settings_with_input(Table::from([("maps".into(), Value::Table(Table::new()))]));
    let error = InputSettings::from_settings_table(&unknown)
        .expect_err("an unknown [input] key must be refused without action maps enabled")
        .to_string();
    assert!(error.contains("unknown field `maps`"), "{error}");

    let mistyped = settings_with_input(Table::from([(
        "valueTypes".into(),
        Value::Table(Table::from([(
            "Marker".into(),
            Value::Table(Table::from([("fields".into(), Value::Integer(1))])),
        )])),
    )]));
    InputSettings::from_settings_table(&mistyped)
        .expect_err("a mistyped [input.valueTypes] entry must be refused without action maps");
}

#[test]
fn raw_input_settings_accept_a_valid_input_table() {
    let scheme = Table::from([
        (
            "requires".into(),
            Value::Array(vec![Value::String("Keyboard".into())]),
        ),
        ("default".into(), Value::Boolean(true)),
    ]);
    let input = Table::from([
        ("log_capacity".into(), Value::Integer(64)),
        (
            "schemes".into(),
            Value::Table(Table::from([("Keyboard".into(), Value::Table(scheme))])),
        ),
    ]);
    InputSettings::from_settings_table(&settings_with_input(input))
        .expect("a valid [input] table loads without action maps enabled");
}
