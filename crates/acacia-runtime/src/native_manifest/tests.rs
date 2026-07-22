//! Unit tests for the native behaviour manifest's pure mappings and JSON shape.
//!
//! The end-to-end extraction from a *built* script plugin (registry -> manifest
//! -> file, with real `#[field]`s including the two reference kinds) is proven in
//! `crate::native_play_plugins::tests`, which loads and wires the `script-plugin`
//! fixture through the exact editor play entry. These tests pin the parts that
//! stand alone: the `FieldKind -> FieldType` mapping the editor's field vocabulary
//! depends on, the TOML-default -> JSON conversion, and the on-disk JSON contract
//! (camelCase keys + embedded `FieldDescriptor`s) the editor's mirror structs read.

use acacia_api_desc::{DescriptorValue, FieldDescriptor, FieldType, FieldVisibility};
use acacia_script_rs::FieldKind;
use acacia_scripting_core::field_tlv::AuthoredValue;

use super::{
    authored_value_to_json, field_type_for, NativeBehaviorEntry, NativeBehaviorManifest,
    NATIVE_BEHAVIOR_SCHEMA_V1,
};

/// Every `FieldKind` maps to the editor field type the manifest promises. Narrow
/// ints widen (the editor has no i8/i16/u8/u16/char editors), the two reference
/// kinds map onto the node/asset pickers, and everything else is one-to-one.
#[test]
fn every_field_kind_maps_to_its_editor_field_type() {
    let cases = [
        (FieldKind::Bool, FieldType::Bool),
        (FieldKind::I8, FieldType::I32),
        (FieldKind::I16, FieldType::I32),
        (FieldKind::I32, FieldType::I32),
        (FieldKind::I64, FieldType::I64),
        (FieldKind::U8, FieldType::U32),
        (FieldKind::U16, FieldType::U32),
        (FieldKind::U32, FieldType::U32),
        (FieldKind::U64, FieldType::U64),
        (FieldKind::F32, FieldType::F32),
        (FieldKind::F64, FieldType::F64),
        (FieldKind::Char, FieldType::String),
        (FieldKind::String, FieldType::String),
        (FieldKind::Vec2, FieldType::Vec2),
        (FieldKind::Vec3, FieldType::Vec3),
        (FieldKind::Vec4, FieldType::Vec4),
        (FieldKind::Quat, FieldType::Quat),
        (FieldKind::NodeRef, FieldType::EntityRef),
        (
            FieldKind::AssetRef,
            FieldType::AssetRef { asset_type: None },
        ),
    ];
    for (kind, expected) in cases {
        assert_eq!(
            field_type_for(kind),
            expected,
            "FieldKind::{kind:?} must map to {expected:?}"
        );
    }
}

/// Each authored default value the derive can encode converts to the matching JSON a
/// `DescriptorValue` wraps.
#[test]
fn authored_defaults_convert_to_matching_json() {
    assert_eq!(
        authored_value_to_json(&AuthoredValue::Bool(true)),
        serde_json::json!(true)
    );
    assert_eq!(
        authored_value_to_json(&AuthoredValue::Integer(-7)),
        serde_json::json!(-7)
    );
    assert_eq!(
        authored_value_to_json(&AuthoredValue::Float(1.5)),
        serde_json::json!(1.5)
    );
    assert_eq!(
        authored_value_to_json(&AuthoredValue::Str("hi".to_owned())),
        serde_json::json!("hi")
    );
    // A Vec3 default rides as an authored float array -> a JSON number array.
    let array = AuthoredValue::Array(vec![
        AuthoredValue::Float(1.0),
        AuthoredValue::Float(2.0),
        AuthoredValue::Float(3.0),
    ]);
    assert_eq!(
        authored_value_to_json(&array),
        serde_json::json!([1.0, 2.0, 3.0])
    );
    // A table nests recursively.
    assert_eq!(
        authored_value_to_json(&AuthoredValue::Table(vec![(
            "x".to_owned(),
            AuthoredValue::Integer(1),
        )])),
        serde_json::json!({ "x": 1 })
    );
}

/// A non-finite float - which a real `#[field]` default never produces - degrades
/// to JSON null rather than emitting invalid JSON.
#[test]
fn a_non_finite_float_default_degrades_to_null() {
    assert_eq!(
        authored_value_to_json(&AuthoredValue::Float(f64::NAN)),
        serde_json::Value::Null
    );
}

/// The manifest serializes to the exact JSON contract the editor's mirror structs
/// read: a camelCase `schemaVersion`, and per behaviour `fullName`/`typeId`/
/// `callbackMask`/`dimension`/`fields`, each field an embedded `FieldDescriptor`.
#[test]
fn manifest_serializes_to_the_editor_json_contract() {
    let manifest = NativeBehaviorManifest {
        schema_version: NATIVE_BEHAVIOR_SCHEMA_V1,
        behaviors: vec![NativeBehaviorEntry {
            full_name: "my_game::Spinner".to_owned(),
            name: "Spinner".to_owned(),
            type_id: 42,
            callback_mask: 0b1000,
            dimension: "general".to_owned(),
            fields: vec![FieldDescriptor {
                name: "speed".to_owned(),
                display_name: "speed".to_owned(),
                ty: FieldType::F32,
                default_value: Some(DescriptorValue(serde_json::json!(1.5))),
                attributes: Vec::new(),
                visibility: FieldVisibility::default(),
            }],
        }],
    };

    let value: serde_json::Value =
        serde_json::to_value(&manifest).expect("manifest serializes to JSON");
    assert_eq!(value["schemaVersion"], serde_json::json!(1));
    let behavior = &value["behaviors"][0];
    assert_eq!(behavior["fullName"], serde_json::json!("my_game::Spinner"));
    assert_eq!(behavior["name"], serde_json::json!("Spinner"));
    assert_eq!(behavior["typeId"], serde_json::json!(42));
    assert_eq!(behavior["callbackMask"], serde_json::json!(8));
    assert_eq!(behavior["dimension"], serde_json::json!("general"));
    let field = &behavior["fields"][0];
    assert_eq!(field["name"], serde_json::json!("speed"));
    assert_eq!(field["ty"]["kind"], serde_json::json!("f32"));
    assert_eq!(field["defaultValue"], serde_json::json!(1.5));

    // And it round-trips back to an equal value.
    let round_tripped: NativeBehaviorManifest =
        serde_json::from_value(value).expect("manifest round-trips from JSON");
    assert_eq!(round_tripped, manifest);
}
