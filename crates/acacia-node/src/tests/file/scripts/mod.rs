use alloc::string::ToString;

use crate::file::COMPONENT_METADATA_TABLE;

use super::{component_table_enabled, set_component_table_enabled, validate_component_table_metadata};

#[test]
fn enabled_setter_replaces_malformed_reserved_metadata() {
    let mut script = acacia_binary::Table::new();
    script.insert(COMPONENT_METADATA_TABLE.to_string(), acacia_binary::Value::Integer(7));

    set_component_table_enabled(&mut script, false);

    assert!(!component_table_enabled(&script));
    assert!(validate_component_table_metadata(&script).is_ok());
}

#[test]
fn enabling_removes_malformed_reserved_metadata_without_panicking() {
    let mut script = acacia_binary::Table::new();
    script.insert(COMPONENT_METADATA_TABLE.to_string(), acacia_binary::Value::Integer(7));

    set_component_table_enabled(&mut script, true);

    assert!(!script.contains_key(COMPONENT_METADATA_TABLE));
    assert!(validate_component_table_metadata(&script).is_ok());
}
