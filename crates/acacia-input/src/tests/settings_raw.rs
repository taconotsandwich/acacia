use super::InputSettings;
use acacia_app::SettingsProvider;
use acacia_binary::{Table, Value};

#[test]
fn raw_input_settings_reject_maps_instead_of_dropping_them() {
    let root = Table::from([(
        "input".into(),
        Value::Table(Table::from([("maps".into(), Value::Table(Table::new()))])),
    )]);
    let error = InputSettings::from_settings_table(&root)
        .expect_err("maps must be rejected without action maps enabled");
    assert!(error.to_string().contains("input assets"));
}
