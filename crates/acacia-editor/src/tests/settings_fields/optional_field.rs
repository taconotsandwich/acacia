use super::*;

fn field(key: &str, field_type: SettingsFieldType) -> SettingsFieldDef {
    SettingsFieldDef {
        key: key.to_string(),
        label: key.to_string(),
        field_type,
        tooltip: None,
        range: None,
        variants: None,
    }
}

fn optional(field: SettingsFieldDef) -> SettingsFieldDef {
    SettingsFieldDef {
        variants: Some(Vec::new()),
        ..field
    }
}

#[test]
fn a_new_record_leaves_its_optional_fields_out() {
    let record = field(
        "bus",
        SettingsFieldType::Record {
            fields: vec![
                field("name", SettingsFieldType::String),
                optional(field("parent", SettingsFieldType::String)),
            ],
        },
    );
    let acacia_binary::Value::Table(table) = default_settings_value(&record) else {
        panic!("a record starts as a table");
    };
    assert!(table.contains_key("name"));
    assert!(!table.contains_key("parent"));
}

#[test]
fn a_blank_edit_removes_an_optional_field_or_an_enum_and_nothing_else() {
    let absent = Ok(absent_settings_value());
    let id = optional(field("id", SettingsFieldType::Int));
    assert_eq!(normalize_scalar_value(&id, " "), absent);
    assert_eq!(
        normalize_scalar_value(&field("tap", SettingsFieldType::Enum), ""),
        absent
    );
    assert_eq!(
        normalize_scalar_value(&field("name", SettingsFieldType::String), ""),
        Ok(acacia_binary::Value::String(String::new()))
    );
    assert!(normalize_scalar_value(&field("count", SettingsFieldType::Int), "").is_err());
}

#[test]
fn only_the_empty_forms_set_a_list_or_a_record_whole() {
    let element = Box::new(field("item", SettingsFieldType::String));
    let list = field("list", SettingsFieldType::List { element });
    assert_eq!(
        normalize_scalar_value(&list, "[]"),
        Ok(acacia_binary::Value::Array(Vec::new()))
    );
    assert!(normalize_scalar_value(&list, "[1]").is_err());
    let record = field(
        "record",
        SettingsFieldType::Record {
            fields: vec![field("level", SettingsFieldType::Float)],
        },
    );
    assert_eq!(
        normalize_scalar_value(&record, "{}"),
        Ok(default_settings_value(&record))
    );
    assert!(normalize_scalar_value(&record, "{ level = 1.0 }").is_err());
}
