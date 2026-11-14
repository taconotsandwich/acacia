//! `#[field(formerly_named(..))]`: a renamed Rust script field reads a value
//! authored under one of its former keys, its own key wins when both are
//! authored, and capture writes only its own key.

#![forbid(unsafe_code)]

use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use acacia_script_rs::__private::{AuthoredScriptFields, CaptureScriptFields, DeserializeFields};
use acacia_script_rs::script;

#[script]
#[derive(Default, Clone)]
struct Renamed {
    #[field(formerly_named("old_level", "older_level"))]
    level: u32,
    #[field(formerly_named("old_score"), tooltip = "Points")]
    score: i32,
    #[field]
    title: String,
}

fn authored(entries: &[(&str, Value)]) -> AuthoredScriptFields {
    let table: Table = entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect();
    AuthoredScriptFields::parse(&encode_table(&table).unwrap()).unwrap()
}

#[test]
fn a_renamed_field_reads_its_former_key_and_captures_its_own() {
    let mut value = Renamed::default();
    value
        .acacia_deserialize_fields(&authored(&[
            ("older_level", Value::Integer(4)),
            ("old_level", Value::Integer(7)),
            ("score", Value::Integer(3)),
            ("old_score", Value::Integer(99)),
            ("title", Value::String("kept".into())),
        ]))
        .unwrap();
    assert_eq!(
        value.level, 7,
        "the first former key in declaration order fills it"
    );
    assert_eq!(value.score, 3, "its own key wins over a former one");
    assert_eq!(value.title, "kept");

    assert_eq!(
        value.acacia_capture_fields(),
        vec![
            ("level".into(), Value::Integer(7)),
            ("score".into(), Value::Integer(3)),
            ("title".into(), Value::String("kept".into())),
        ]
    );
}

#[test]
fn a_renamed_field_without_any_stored_key_keeps_its_default() {
    let mut value = Renamed {
        level: 5,
        ..Renamed::default()
    };
    value.acacia_deserialize_fields(&authored(&[])).unwrap();
    assert_eq!(value.level, 5);
}

#[test]
fn the_manifest_lists_each_renamed_field_s_former_keys() {
    let manifest = acacia_script_rs::render_manifest_from_registry().unwrap();
    let script = manifest
        .scripts
        .iter()
        .find(|script| script.name.ends_with("::Renamed"))
        .unwrap();
    let former: Vec<(&str, Vec<&str>)> = script
        .fields
        .iter()
        .map(|field| {
            let names = field.former_names.iter().map(String::as_str).collect();
            (field.name.as_str(), names)
        })
        .collect();
    assert_eq!(
        former,
        [
            ("level", vec!["old_level", "older_level"]),
            ("score", vec!["old_score"]),
            ("title", vec![]),
        ]
    );
}
