use acacia_api_desc::FieldType;
use acacia_scripting_core::field_map::{
    DYNAMIC_TAG_STRING, DynamicFieldEntry, DynamicFieldKind, FIELD_TAG_NODE_REF,
    dynamic_binary_to_value, dynamic_value_to_binary,
};

use super::{descriptor_value_to_toml, script_descriptor_value_to_toml, toml_null_marker};

#[test]
fn descriptor_collection_defaults_hydrate_through_native_storage() {
    let descriptor_dictionary = serde_json::json!([
        { "Key": "nullable", "Value": null },
        { "Key": "stable", "Value": "one" },
        { "Key": "stable", "Value": "two" }
    ]);
    let generic_dictionary = descriptor_value_to_toml(&descriptor_dictionary).unwrap();
    assert!(
        !generic_dictionary.as_array().unwrap()[0]
            .as_table()
            .unwrap()
            .contains_key("Value")
    );
    let collection_type = FieldType::Array {
        element: Box::new(FieldType::String),
    };
    let authored_dictionary =
        script_descriptor_value_to_toml(&descriptor_dictionary, &collection_type).unwrap();
    let rows = authored_dictionary.as_array().unwrap();
    assert_eq!(
        rows[0].as_table().and_then(|row| row.get("Value")),
        Some(&toml_null_marker())
    );

    let dictionary_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: DYNAMIC_TAG_STRING,
        name: "Lookup".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let dictionary_bytes =
        dynamic_value_to_binary(&authored_dictionary, &dictionary_field).unwrap();
    assert_eq!(
        i32::from_le_bytes(dictionary_bytes[..4].try_into().unwrap()),
        2
    );
    let restored_dictionary =
        dynamic_binary_to_value(&dictionary_bytes, &dictionary_field).unwrap();
    let restored_rows = restored_dictionary.as_array().unwrap();
    assert_eq!(restored_rows.len(), 2);
    assert_eq!(
        restored_rows[0]
            .as_table()
            .and_then(|row| row.get("Key"))
            .and_then(acacia_binary::Value::as_str),
        Some("nullable")
    );
    assert_eq!(
        restored_rows[0].as_table().and_then(|row| row.get("Value")),
        Some(&toml_null_marker())
    );
    assert_eq!(
        restored_rows[1]
            .as_table()
            .and_then(|row| row.get("Value"))
            .and_then(acacia_binary::Value::as_str),
        Some("two")
    );

    let descriptor_references = serde_json::json!([null, "12345678-1234-5678-9abc-def012345678"]);
    let authored_references =
        script_descriptor_value_to_toml(&descriptor_references, &collection_type).unwrap();
    assert_eq!(
        authored_references.as_array().unwrap()[0],
        toml_null_marker()
    );
    let reference_set_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Set,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Targets".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let reference_bytes =
        dynamic_value_to_binary(&authored_references, &reference_set_field).unwrap();
    assert_eq!(&reference_bytes[4..20], &[0; 16]);
    let restored_references =
        dynamic_binary_to_value(&reference_bytes, &reference_set_field).unwrap();
    assert_eq!(
        restored_references.as_array().unwrap()[0].as_str(),
        Some("")
    );
}
