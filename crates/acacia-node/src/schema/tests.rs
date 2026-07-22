use std::collections::BTreeMap;

use super::*;

#[derive(serde::Deserialize)]
struct ReferenceFieldTypeFixture {
    #[serde(rename = "descriptorTypes")]
    descriptor_types: BTreeMap<String, desc::FieldType>,
    #[serde(rename = "componentSchemaTypes")]
    component_schema_types: BTreeMap<String, FieldType>,
}

fn sample_schema_json() -> &'static str {
    r#"{
        "name": "HealthComponent",
        "base_class": "Component",
        "fields": [
            { "name": "max_hp", "field_type": "Float", "default_value": 100.0, "attributes": [] },
            { "name": "current_hp", "field_type": "Float", "default_value": null, "attributes": [] },
            { "name": "is_alive", "field_type": "Bool", "default_value": true, "attributes": [] },
            { "name": "label", "field_type": "String", "default_value": "player", "attributes": [] },
            { "name": "position", "field_type": "Vec3", "default_value": null, "attributes": [] },
            { "name": "team", "field_type": { "Enum": ["Red", "Blue", "Green"] }, "default_value": null, "attributes": [] }
        ]
    }"#
}

#[test]
fn deserialize_component_schema_from_json() {
    let schema: ComponentSchema =
        serde_json::from_str(sample_schema_json()).expect("failed to deserialize schema");

    assert_eq!(schema.name, "HealthComponent");
    assert_eq!(schema.base_class, "Component");
    assert_eq!(schema.fields.len(), 6);
    assert_eq!(schema.fields[0].name, "max_hp");
    assert_eq!(schema.fields[0].field_type, FieldType::Float);
    assert_eq!(
        schema.fields[5].field_type,
        FieldType::Enum(vec!["Red".into(), "Blue".into(), "Green".into()])
    );
}

#[test]
fn generated_reference_field_type_fixture_parses_in_rust() {
    let fixture: ReferenceFieldTypeFixture = serde_json::from_str(include_str!(
        "../../../../dotnet/Acacia/Engine/Tests/Fixtures/reference_field_types.json"
    ))
    .unwrap();
    let camera =
        desc::DescriptorRef::new(desc::DescriptorKey::new("acacia.render3d.Camera3D").unwrap());
    let script = desc::DescriptorRef::new(
        desc::DescriptorKey::new("script://GameAssembly/MyGame.OtherScript").unwrap(),
    );

    assert_eq!(
        fixture.descriptor_types["TargetNode"],
        desc::FieldType::EntityRef
    );
    assert_eq!(
        fixture.descriptor_types["TargetCamera"],
        desc::FieldType::ComponentRef {
            component_type: camera.clone(),
        }
    );
    assert_eq!(
        fixture.descriptor_types["TargetScript"],
        desc::FieldType::ComponentRef {
            component_type: script.clone(),
        }
    );
    assert_eq!(
        fixture.descriptor_types["TargetNodes"],
        desc::FieldType::Array {
            element: Box::new(desc::FieldType::EntityRef),
        }
    );
    assert_eq!(
        fixture.descriptor_types["TargetCameras"],
        desc::FieldType::Array {
            element: Box::new(desc::FieldType::ComponentRef {
                component_type: camera.clone(),
            }),
        }
    );
    assert_eq!(
        fixture.descriptor_types["TargetScripts"],
        desc::FieldType::Array {
            element: Box::new(desc::FieldType::ComponentRef {
                component_type: script.clone(),
            }),
        }
    );
    assert_eq!(
        fixture.component_schema_types["TargetNode"],
        FieldType::EntityRef
    );
    assert_eq!(
        fixture.component_schema_types["TargetCamera"],
        FieldType::ComponentRef(camera)
    );
    assert_eq!(
        fixture.component_schema_types["TargetScript"],
        FieldType::ComponentRef(script)
    );
}

#[test]
fn default_value_table_uses_explicit_defaults() {
    let schema: ComponentSchema =
        serde_json::from_str(sample_schema_json()).expect("failed to deserialize schema");
    let table = schema.default_value_table();

    assert_eq!(table.get("max_hp").unwrap().as_float(), Some(100.0));
    assert_eq!(table.get("is_alive").unwrap().as_bool(), Some(true));
    assert_eq!(table.get("label").unwrap().as_str(), Some("player"));
}

#[test]
fn default_value_table_falls_back_to_type_defaults() {
    let schema: ComponentSchema =
        serde_json::from_str(sample_schema_json()).expect("failed to deserialize schema");
    let table = schema.default_value_table();

    assert_eq!(table.get("current_hp").unwrap().as_float(), Some(0.0));

    let position = table
        .get("position")
        .unwrap()
        .as_array()
        .expect("expected array");
    assert_eq!(position.len(), 3);
    for v in position {
        assert_eq!(v.as_float(), Some(0.0));
    }

    assert_eq!(table.get("team").unwrap().as_str(), Some("Red"));
}

#[test]
fn field_type_default_float() {
    assert_eq!(
        FieldType::Float.default_value(),
        acacia_binary::Value::Float(0.0)
    );
}

#[test]
fn field_type_default_int() {
    assert_eq!(
        FieldType::Int.default_value(),
        acacia_binary::Value::Integer(0)
    );
}

#[test]
fn field_type_default_bool() {
    assert_eq!(
        FieldType::Bool.default_value(),
        acacia_binary::Value::Boolean(false)
    );
}

#[test]
fn field_type_default_string() {
    assert_eq!(
        FieldType::String.default_value(),
        acacia_binary::Value::String(String::new())
    );
}

#[test]
fn field_type_default_u8() {
    assert_eq!(
        FieldType::U8.default_value(),
        acacia_binary::Value::Integer(0)
    );
}

#[test]
fn field_type_default_vec2() {
    let val = FieldType::Vec2.default_value();
    let arr = val.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert!(arr.iter().all(|v| v.as_float() == Some(0.0)));
}

#[test]
fn field_type_default_vec3() {
    let val = FieldType::Vec3.default_value();
    let arr = val.as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert!(arr.iter().all(|v| v.as_float() == Some(0.0)));
}

#[test]
fn field_type_default_vec4() {
    let val = FieldType::Vec4.default_value();
    let arr = val.as_array().unwrap();
    assert_eq!(arr.len(), 4);
    assert!(arr.iter().all(|v| v.as_float() == Some(0.0)));
}

#[test]
fn field_type_default_quat() {
    let val = FieldType::Quat.default_value();
    let arr = val.as_array().unwrap();
    assert_eq!(arr.len(), 4);
    assert_eq!(arr[0].as_float(), Some(0.0));
    assert_eq!(arr[1].as_float(), Some(0.0));
    assert_eq!(arr[2].as_float(), Some(0.0));
    assert_eq!(arr[3].as_float(), Some(1.0));
}

#[test]
fn field_type_default_color() {
    let val = FieldType::Color.default_value();
    let arr = val.as_array().unwrap();
    assert_eq!(arr.len(), 4);
    assert!(arr.iter().all(|v| v.as_float() == Some(1.0)));
}

#[test]
fn field_type_default_enum_with_variants() {
    let val = FieldType::Enum(vec!["A".into(), "B".into()]).default_value();
    assert_eq!(val.as_str(), Some("A"));
}

#[test]
fn field_type_default_enum_empty() {
    let val = FieldType::Enum(vec![]).default_value();
    assert_eq!(val.as_str(), Some(""));
}

#[test]
fn field_type_default_asset_ref() {
    assert_eq!(
        FieldType::AssetRef("Material".into()).default_value(),
        acacia_binary::Value::String(String::new())
    );
}

#[test]
fn field_type_default_bvec3() {
    let val = FieldType::BVec3.default_value();
    let arr = val.as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert!(arr.iter().all(|v| v.as_bool() == Some(false)));
}

#[test]
fn field_type_default_u64() {
    assert_eq!(
        FieldType::U64.default_value(),
        acacia_binary::Value::Integer(0)
    );
}

#[test]
fn deserialize_bvec3_from_json() {
    let json = r#"{"name":"locked","field_type":"BVec3","default_value":null,"attributes":[]}"#;
    let field: FieldSchema = serde_json::from_str(json).expect("failed to deserialize BVec3");
    assert_eq!(field.field_type, FieldType::BVec3);
}

#[test]
fn deserialize_u64_from_json() {
    let json = r#"{"name":"material_id","field_type":"U64","default_value":null,"attributes":[]}"#;
    let field: FieldSchema = serde_json::from_str(json).expect("failed to deserialize U64");
    assert_eq!(field.field_type, FieldType::U64);
}

#[test]
fn native_default_without_toml_value_does_not_emit_type_fallback() {
    let json = r#"{
        "name":"Script",
        "base_class":"AcaciaScript",
        "fields":[
            {"name":"Label","field_type":"String","default_value":null,"native_default":true,"attributes":[]},
            {"name":"Managed","field_type":"String","default_value":null,"native_default":false,"attributes":[]}
        ]
    }"#;
    let schema: ComponentSchema = serde_json::from_str(json).unwrap();
    let defaults = schema.default_value_table();
    assert!(!defaults.contains_key("Label"));
    assert_eq!(defaults["Managed"].as_str(), Some(""));
}

#[test]
fn schema_serialize_roundtrip() {
    let schema = ComponentSchema {
        name: "TestComp".into(),
        namespace: None,
        base_class: "Component".into(),
        requires: vec![],
        fields: vec![
            FieldSchema {
                name: "speed".into(),
                field_type: FieldType::Float,
                default_value: Some(acacia_binary::Value::Float(5.0)),
                native_default: false,
                attributes: vec![],
            },
            FieldSchema {
                name: "count".into(),
                field_type: FieldType::Int,
                default_value: None,
                native_default: false,
                attributes: vec![],
            },
        ],
    };

    let json = serde_json::to_string(&schema).unwrap();
    let deserialized: ComponentSchema = serde_json::from_str(&json).unwrap();

    assert_eq!(deserialized.name, schema.name);
    assert_eq!(deserialized.base_class, schema.base_class);
    assert_eq!(deserialized.fields.len(), schema.fields.len());
    assert_eq!(deserialized.fields[0].field_type, FieldType::Float);
    assert_eq!(deserialized.fields[1].field_type, FieldType::Int);
}

#[test]
fn deserialize_schema_with_attributes() {
    let json = r#"{
        "name": "Enemy",
        "base_class": "Component",
        "fields": [
            {
                "name": "health",
                "field_type": "Float",
                "default_value": 100.0,
                "attributes": [
                    { "kind": "Range", "min": 0.0, "max": 200.0 },
                    { "kind": "Tooltip", "text": "Maximum health points" }
                ]
            },
            {
                "name": "label",
                "field_type": "String",
                "default_value": null,
                "attributes": [
                    { "kind": "Header", "text": "Display" },
                    { "kind": "ReadOnly" }
                ]
            }
        ]
    }"#;

    let schema: ComponentSchema = serde_json::from_str(json).expect("failed to deserialize");
    assert_eq!(schema.fields[0].attributes.len(), 2);
    assert_eq!(
        schema.fields[0].attributes[0],
        FieldAttribute::Range {
            min: 0.0,
            max: 200.0
        }
    );
    assert_eq!(
        schema.fields[0].attributes[1],
        FieldAttribute::Tooltip {
            text: "Maximum health points".into()
        }
    );
    assert_eq!(schema.fields[1].attributes.len(), 2);
    assert_eq!(
        schema.fields[1].attributes[0],
        FieldAttribute::Header {
            text: "Display".into()
        }
    );
    assert_eq!(schema.fields[1].attributes[1], FieldAttribute::ReadOnly);
}

#[test]
fn deserialize_schema_without_attributes_is_rejected() {
    let json = r#"{
        "name": "Simple",
        "base_class": "Component",
        "fields": [
            { "name": "speed", "field_type": "Float", "default_value": 5.0 }
        ]
    }"#;

    serde_json::from_str::<ComponentSchema>(json)
        .expect_err("strict format requires explicit field attributes");
}

#[test]
fn attribute_roundtrip_serialization() {
    let attrs = vec![
        FieldAttribute::Range {
            min: -1.0,
            max: 1.0,
        },
        FieldAttribute::Min { value: 0.0 },
        FieldAttribute::Max { value: 100.0 },
        FieldAttribute::Header {
            text: "Section".into(),
        },
        FieldAttribute::Tooltip {
            text: "A tip".into(),
        },
        FieldAttribute::Space { height: 12.0 },
        FieldAttribute::HideInInspector,
        FieldAttribute::ShowIf {
            field: "is_enabled".into(),
        },
        FieldAttribute::ReadOnly,
        FieldAttribute::Delayed,
        FieldAttribute::InspectorName {
            display_name: "HP".into(),
        },
        FieldAttribute::InspectorOrder { order: 5 },
        FieldAttribute::TextArea {
            min_lines: 3,
            max_lines: 10,
        },
        FieldAttribute::ColorUsage {
            show_alpha: true,
            hdr: false,
        },
        FieldAttribute::Group {
            label: "Physics".into(),
        },
        FieldAttribute::EndGroup,
        FieldAttribute::FilePath {
            filter: "*.png,*.jpg".into(),
        },
        FieldAttribute::DirPath,
        FieldAttribute::Flags {
            names: vec!["Fire".into(), "Water".into()],
        },
    ];

    let schema = FieldSchema {
        name: "test".into(),
        field_type: FieldType::Float,
        default_value: None,
        native_default: false,
        attributes: attrs.clone(),
    };

    let json = serde_json::to_string(&schema).unwrap();
    let deserialized: FieldSchema = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.attributes, attrs);
}
