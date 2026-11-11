use super::InputSettings;
use acacia_app::SettingsProvider;
use acacia_binary::{Table, Value};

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
