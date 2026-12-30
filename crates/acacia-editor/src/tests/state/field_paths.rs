use super::{array_at_path, default_value_for_type, resolve_leaf_type, set_field_path_value};
use acacia_api_desc::FieldType;
use acacia_editor_protocol::field_path::parse_field_path;

#[test]
fn set_field_path_value_traverses_existing_tables_and_arrays() {
    let speed = |v: f64| {
        let mut t = acacia_binary::Table::new();
        t.insert("speed".into(), acacia_binary::Value::Float(v));
        acacia_binary::Value::Table(t)
    };
    let mut table = acacia_binary::Table::new();
    table.insert(
        "waypoints".into(),
        acacia_binary::Value::Array(vec![speed(1.0), speed(2.0)]),
    );

    let segs = parse_field_path("waypoints[1].speed").unwrap();
    set_field_path_value(&mut table, &segs, acacia_binary::Value::Float(9.0)).unwrap();
    let array = table["waypoints"].as_array().unwrap();
    assert_eq!(array[1]["speed"].as_float(), Some(9.0));
    assert_eq!(array[0]["speed"].as_float(), Some(1.0));

    // Out-of-bounds indices error instead of growing the array.
    let oob = parse_field_path("waypoints[5].speed").unwrap();
    assert!(set_field_path_value(&mut table, &oob, acacia_binary::Value::Float(0.0)).is_err());
}

#[test]
fn resolve_leaf_type_walks_an_array_of_structs() {
    let element = FieldType::Table {
        fields: vec![acacia_api_desc::field_descriptor!("speed", "Speed", FieldType::F32)],
    };
    let array_ty = FieldType::Array {
        element: Box::new(element),
    };
    let segs = parse_field_path("waypoints[0].speed").unwrap();
    // Walk from the array field's type, skipping the leading root key.
    let leaf = resolve_leaf_type(&array_ty, &segs[1..]).unwrap();
    assert!(matches!(leaf, FieldType::F32));
    // A key into an array is a shape mismatch.
    let mismatch = parse_field_path("x.y").unwrap();
    assert!(resolve_leaf_type(&array_ty, &mismatch).is_none());
}

#[test]
fn array_at_path_supports_insert_remove_reorder() {
    let mut table = acacia_binary::Table::new();
    table.insert(
        "items".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::Integer(2),
            acacia_binary::Value::Integer(3),
        ]),
    );
    let segs = parse_field_path("items").unwrap();

    // Remove the middle element.
    array_at_path(&mut table, &segs).unwrap().remove(1);
    let after_remove: Vec<i64> = table["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_integer().unwrap())
        .collect();
    assert_eq!(after_remove, vec![1, 3]);

    // Append a default-typed element, then reorder it to the front.
    array_at_path(&mut table, &segs)
        .unwrap()
        .push(default_value_for_type(&FieldType::I32));
    {
        let array = array_at_path(&mut table, &segs).unwrap();
        let value = array.remove(array.len() - 1);
        array.insert(0, value);
    }
    let after_ops: Vec<i64> = table["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_integer().unwrap())
        .collect();
    assert_eq!(after_ops, vec![0, 1, 3]);

    // A default for a struct element builds a table of field defaults.
    let table_ty = FieldType::Table {
        fields: vec![acacia_api_desc::field_descriptor!("x", "X", FieldType::F32)],
    };
    let default = default_value_for_type(&table_ty);
    assert_eq!(default.as_table().unwrap()["x"].as_float(), Some(0.0));
}

#[test]
fn default_value_for_type_uses_declared_table_defaults_and_valid_quat_and_color() {
    use acacia_api_desc::{DescriptorValue, FieldAttribute, FieldDescriptor, FieldVisibility};

    let quat = default_value_for_type(&FieldType::Quat);
    assert_eq!(
        quat,
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(1.0),
        ]),
        "a default quaternion is the identity rotation"
    );

    let color = default_value_for_type(&FieldType::Color);
    assert_eq!(
        color,
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(1.0),
        ]),
        "a default color starts opaque"
    );

    let height = FieldDescriptor {
        default_value: Some(DescriptorValue::new(1.0_f64)),
        ..acacia_api_desc::field_descriptor!("Height", "Height", FieldType::F32)
    };
    let corner = FieldDescriptor {
        default_value: Some(DescriptorValue::new(true)),
        ..acacia_api_desc::field_descriptor!("Corner", "Corner", FieldType::Bool)
    };
    let mut ranged = acacia_api_desc::field_descriptor!("Weight", "Weight", FieldType::F32);
    ranged.attributes.push(FieldAttribute {
        name: "Range".to_string(),
        arguments: serde_json::json!({ "min": 1.0, "max": 10.0 }),
    });
    let nested = acacia_api_desc::field_descriptor!(
        "Inner",
        "Inner",
        FieldType::Table {
            fields: vec![FieldDescriptor {
                default_value: Some(DescriptorValue::new(2.5_f64)),
                ..acacia_api_desc::field_descriptor!("Scale", "Scale", FieldType::F32)
            }],
        },
    );
    let runtime_only = FieldDescriptor {
        visibility: FieldVisibility {
            serializable: false,
            editor_visible: false,
            script_visible: false,
        },
        ..acacia_api_desc::field_descriptor!("Transient", "Transient", FieldType::I32)
    };

    let element = FieldType::Table {
        fields: vec![
            height,
            corner,
            ranged,
            nested,
            runtime_only,
            acacia_api_desc::field_descriptor!("Facing", "Facing", FieldType::Quat),
            acacia_api_desc::field_descriptor!("Tint", "Tint", FieldType::Color),
        ],
    };
    let value = default_value_for_type(&element);
    let table = value.as_table().unwrap();
    assert_eq!(table["Height"], acacia_binary::Value::Float(1.0));
    assert_eq!(table["Corner"], acacia_binary::Value::Boolean(true));
    assert_eq!(table["Weight"], acacia_binary::Value::Float(1.0));
    assert_eq!(
        table["Inner"].as_table().unwrap()["Scale"],
        acacia_binary::Value::Float(2.5)
    );
    assert_eq!(table["Facing"], quat);
    assert_eq!(table["Tint"], color);
    assert!(
        !table.contains_key("Transient"),
        "non-serializable fields are omitted from new array elements"
    );
}
