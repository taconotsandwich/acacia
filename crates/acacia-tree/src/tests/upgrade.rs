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

fn names(table: &Table, data_asset: bool, reference: bool) -> Vec<String> {
    let mut reader = TreeReader::new(LoadMode::Strict, table, data_asset);
    let mut fields = StoredFields {
        table,
        reader: &mut reader,
        reference,
    };
    let names = fields.names().map(String::from).collect();
    assert_eq!(fields.try_get::<i64>("$version"), None);
    assert_eq!(fields.try_get::<i64>("rank"), Some(4));
    names
}

#[test]
fn a_data_asset_reference_leaves_out_its_type_key() {
    let table = stored();
    assert_eq!(names(&table, true, true), ["rank"]);
    assert_eq!(names(&table, true, false), ["rank", "type"]);
    assert_eq!(names(&table, false, true), ["rank", "type"]);
}

#[test]
fn a_stored_read_is_strict_and_the_mode_comes_back() {
    let table = stored();
    let mut reader = TreeReader::new(LoadMode::Lenient, &table, true);
    let mut fields = StoredFields {
        table: &table,
        reader: &mut reader,
        reference: true,
    };
    assert_eq!(fields.try_get::<String>("type"), None);
    assert_eq!(fields.try_get::<String>("rank"), None);
    assert_eq!(reader.mode(), LoadMode::Lenient);
}
