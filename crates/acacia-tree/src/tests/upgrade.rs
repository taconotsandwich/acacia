use super::StoredFields;
use crate::reader::{LoadMode, TreeReader};
use acacia_binary::{Table, Value};
use alloc::string::String;
use alloc::vec::Vec;

fn stored() -> Table {
    [
        ("$id", Value::Integer(1)),
        ("$version", Value::Integer(2)),
        ("rank", Value::Integer(4)),
        ("type", Value::String(String::from("Dash"))),
    ]
    .into_iter()
    .map(|(key, value)| (String::from(key), value))
    .collect()
}

#[test]
fn the_stored_fields_leave_out_the_reserved_keys() {
    let table = stored();
    let mut reader = TreeReader::new(LoadMode::Strict);
    let mut fields = StoredFields {
        table: &table,
        reader: &mut reader,
    };
    assert_eq!(fields.names().collect::<Vec<_>>(), ["rank", "type"]);
    assert_eq!(fields.try_get::<i64>("$id"), None);
    assert_eq!(fields.try_get::<i64>("$version"), None);
    assert_eq!(fields.try_get::<i64>("rank"), Some(4));
}

#[test]
fn a_stored_read_is_strict_and_the_mode_comes_back() {
    let table = stored();
    let mut reader = TreeReader::new(LoadMode::Lenient);
    let mut fields = StoredFields {
        table: &table,
        reader: &mut reader,
    };
    assert_eq!(fields.try_get::<String>("type").as_deref(), Some("Dash"));
    assert_eq!(fields.try_get::<String>("rank"), None);
    assert_eq!(reader.mode(), LoadMode::Lenient);
}
