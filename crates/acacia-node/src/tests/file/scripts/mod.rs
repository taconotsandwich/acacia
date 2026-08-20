use super::*;

#[test]
fn enabled_setter_replaces_malformed_reserved_metadata() {
    let mut script = acacia_binary::Table::new();
    script.insert(
        SCRIPT_METADATA_TABLE.to_string(),
        acacia_binary::Value::Integer(7),
    );

    set_script_table_enabled(&mut script, false);

    assert!(!script_table_enabled(&script));
    assert!(validate_script_table_metadata(&script).is_ok());
}

#[test]
fn enabling_removes_malformed_reserved_metadata_without_panicking() {
    let mut script = acacia_binary::Table::new();
    script.insert(
        SCRIPT_METADATA_TABLE.to_string(),
        acacia_binary::Value::Integer(7),
    );

    set_script_table_enabled(&mut script, true);

    assert!(!script.contains_key(SCRIPT_METADATA_TABLE));
    assert!(validate_script_table_metadata(&script).is_ok());
}
