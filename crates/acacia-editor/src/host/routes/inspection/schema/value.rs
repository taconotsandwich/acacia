use acacia_core::engine::ToScript;
use std::collections::BTreeMap;

use acacia_api_desc::{DescriptorValue, FieldDescriptor, FieldType};
use acacia_core::{AssetId, Color, Quaternion, Vector2, Vector3, Vector4};
use acacia_editor_protocol::EditorHostValue;
use acacia_node::SerializedReferenceTable;
use acacia_value::Value;
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::host::route_args::{host_integer, object_string_field};
use crate::state::{EditorStateError, format_component_json, format_component_value, parse_component_field_value};

pub(in crate::host::routes::inspection) fn property_value_for_component_field(
    ty: &FieldType,
    stored: Option<&acacia_binary::Value>,
    default: Option<&DescriptorValue>,
    refs: Option<&SerializedReferenceTable>,
) -> EditorHostValue {
    if stored.is_none() && default.is_none() && matches!(ty, FieldType::Enum { .. } | FieldType::Table { .. }) {
        return property_null_value();
    }
    property_value_for_field(ty, stored, default, refs)
}

pub(in crate::host::routes::inspection) fn property_value_for_field(
    ty: &FieldType,
    stored: Option<&acacia_binary::Value>,
    default: Option<&DescriptorValue>,
    refs: Option<&SerializedReferenceTable>,
) -> EditorHostValue {
    stored
        .map(|value| property_value_from_toml(ty, value, refs))
        .or_else(|| default.map(|value| property_value_from_json(ty, &value.0)))
        .unwrap_or_else(|| property_default_value(ty))
}

fn property_value_from_toml(
    ty: &FieldType,
    value: &acacia_binary::Value,
    refs: Option<&SerializedReferenceTable>,
) -> EditorHostValue {
    match ty {
        FieldType::Bool => property_canonical_value(Value::Bool(value.as_bool().unwrap_or(false)), None),
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::U8
        | FieldType::U16
        | FieldType::U32 => property_canonical_value(Value::Int(value.as_integer().unwrap_or(0)), None),
        FieldType::U64 => property_uint_value(acacia_binary::value_to_u64(value).unwrap_or(0)),
        FieldType::F32 => property_canonical_value(
            Value::Float(acacia_binary::f32_to_decimal_f64(
                toml_number(value).unwrap_or(0.0) as f32
            )),
            None,
        ),
        FieldType::F64 => property_canonical_value(Value::Float(toml_number(value).unwrap_or(0.0)), None),
        FieldType::String => property_canonical_value(Value::String(value.as_str().unwrap_or_default().into()), None),
        FieldType::Vec2 => {
            property_canonical_value(Value::Vec2(toml_vec2(value).unwrap_or(Vec2::ZERO).to_script()), None)
        }
        FieldType::Vec3 => {
            property_canonical_value(Value::Vec3(toml_vec3(value).unwrap_or(Vec3::ZERO).to_script()), None)
        }
        FieldType::Vec4 => {
            property_canonical_value(Value::Vec4(toml_vec4(value).unwrap_or(Vec4::ZERO).to_script()), None)
        }
        FieldType::Quat => property_canonical_value(
            Value::Quat(toml_quat(value).unwrap_or(Quat::IDENTITY).to_script()),
            None,
        ),
        FieldType::Color => property_canonical_value(Value::Color(toml_color(value).unwrap_or(Color::BLACK)), None),
        FieldType::Enum { .. } => property_enum_value(&format_component_value(ty, value)),
        FieldType::AssetRef { asset_type } => property_canonical_value(
            Value::Asset(parse_asset_reference(value.as_str().unwrap_or_default())),
            asset_type.as_ref().map(|asset_type| asset_type.key.as_str()),
        ),
        FieldType::EntityRef => property_node_value(value.as_str().unwrap_or_default(), None),
        FieldType::ComponentRef { component_type } => {
            property_node_value(value.as_str().unwrap_or_default(), Some(component_type.key.as_str()))
        }
        FieldType::Reference { contract } => {
            let reference_id = value
                .as_integer()
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or(0);
            property_reference_value(
                reference_id,
                refs.and_then(|refs| refs.get(reference_id))
                    .map(|entry| entry.type_id()),
                &contract.declared_type,
            )
        }
        FieldType::Array { element } => property_array_value(
            value
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .map(|item| property_value_from_toml(element, item, refs))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        FieldType::Table { fields } => property_table_value(fields, |field| {
            property_value_for_field(
                &field.ty,
                value.as_table().and_then(|table| table.get(&field.name)),
                field.default_value.as_ref(),
                refs,
            )
        }),
        FieldType::Bytes | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_value_from_json(ty: &FieldType, value: &serde_json::Value) -> EditorHostValue {
    match ty {
        FieldType::Bool => property_canonical_value(Value::Bool(value.as_bool().unwrap_or(false)), None),
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::U8
        | FieldType::U16
        | FieldType::U32 => property_canonical_value(
            Value::Int(
                value
                    .as_i64()
                    .unwrap_or_else(|| value.as_u64().and_then(|value| i64::try_from(value).ok()).unwrap_or(0)),
            ),
            None,
        ),
        FieldType::U64 => property_uint_value(
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.trim().parse::<u64>().ok()))
                .or_else(|| value.as_i64().and_then(|value| u64::try_from(value).ok()))
                .unwrap_or(0),
        ),
        FieldType::F32 => property_canonical_value(
            Value::Float(acacia_binary::f32_to_decimal_f64(value.as_f64().unwrap_or(0.0) as f32)),
            None,
        ),
        FieldType::F64 => property_canonical_value(Value::Float(value.as_f64().unwrap_or(0.0)), None),
        FieldType::String => property_canonical_value(Value::String(value.as_str().unwrap_or_default().into()), None),
        FieldType::Vec2 => {
            property_canonical_value(Value::Vec2(json_vec2(value).unwrap_or(Vec2::ZERO).to_script()), None)
        }
        FieldType::Vec3 => {
            property_canonical_value(Value::Vec3(json_vec3(value).unwrap_or(Vec3::ZERO).to_script()), None)
        }
        FieldType::Vec4 => {
            property_canonical_value(Value::Vec4(json_vec4(value).unwrap_or(Vec4::ZERO).to_script()), None)
        }
        FieldType::Quat => property_canonical_value(
            Value::Quat(json_quat(value).unwrap_or(Quat::IDENTITY).to_script()),
            None,
        ),
        FieldType::Color => property_canonical_value(Value::Color(json_color(value).unwrap_or(Color::BLACK)), None),
        FieldType::Enum { .. } => property_enum_value(&format_component_json(ty, value)),
        FieldType::AssetRef { asset_type } => property_canonical_value(
            Value::Asset(parse_asset_reference(value.as_str().unwrap_or_default())),
            asset_type.as_ref().map(|asset_type| asset_type.key.as_str()),
        ),
        FieldType::EntityRef => property_node_value(value.as_str().unwrap_or_default(), None),
        FieldType::ComponentRef { component_type } => {
            property_node_value(value.as_str().unwrap_or_default(), Some(component_type.key.as_str()))
        }
        FieldType::Reference { contract } => property_reference_value(
            value
                .as_u64()
                .or_else(|| value.as_i64().and_then(|value| u64::try_from(value).ok()))
                .unwrap_or(0),
            None,
            &contract.declared_type,
        ),
        FieldType::Array { element } => property_array_value(
            value
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .map(|item| property_value_from_json(element, item))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        FieldType::Table { fields } => property_table_value(fields, |field| match value.get(&field.name) {
            Some(item) => property_value_from_json(&field.ty, item),
            None => property_value_for_field(&field.ty, None, field.default_value.as_ref(), None),
        }),
        FieldType::Bytes | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_default_value(ty: &FieldType) -> EditorHostValue {
    match ty {
        FieldType::Bool => property_canonical_value(Value::Bool(false), None),
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::U8
        | FieldType::U16
        | FieldType::U32 => property_canonical_value(Value::Int(0), None),
        FieldType::U64 => property_uint_value(0),
        FieldType::F32 | FieldType::F64 => property_canonical_value(Value::Float(0.0), None),
        FieldType::Vec2 => property_canonical_value(Value::Vec2(Vector2::ZERO), None),
        FieldType::Vec3 => property_canonical_value(Value::Vec3(Vector3::ZERO), None),
        FieldType::Vec4 => property_canonical_value(Value::Vec4(Vector4::ZERO), None),
        FieldType::Quat => property_canonical_value(Value::Quat(Quaternion::IDENTITY), None),
        FieldType::Color => property_canonical_value(Value::Color(Color::BLACK), None),
        FieldType::String => property_canonical_value(Value::String(String::new()), None),
        FieldType::Enum { variants, .. } => {
            property_enum_value(variants.first().map(String::as_str).unwrap_or_default())
        }
        FieldType::AssetRef { asset_type } => property_canonical_value(
            Value::Asset(AssetId::NIL),
            asset_type.as_ref().map(|asset_type| asset_type.key.as_str()),
        ),
        FieldType::EntityRef => property_node_value("", None),
        FieldType::ComponentRef { component_type } => property_node_value("", Some(component_type.key.as_str())),
        FieldType::Reference { contract } => property_reference_value(0, None, &contract.declared_type),
        FieldType::Array { .. } => property_array_value(Vec::new()),
        FieldType::Table { fields } => property_table_value(fields, |field| {
            property_value_for_field(&field.ty, None, field.default_value.as_ref(), None)
        }),
        FieldType::Bytes | FieldType::Custom { .. } => property_null_value(),
    }
}

fn f32_list(values: &[f32]) -> EditorHostValue {
    EditorHostValue::List(values.iter().map(|v| EditorHostValue::F64(f64::from(*v))).collect())
}

fn encode_canonical_value(value: &Value) -> EditorHostValue {
    let (key, payload) = match value {
        Value::Bool(v) => ("bool", EditorHostValue::Bool(*v)),
        Value::Int(v) => ("int", EditorHostValue::I64(*v)),
        Value::Float(v) => ("float", EditorHostValue::F64(*v)),
        Value::Vec2(v) => ("vec2", f32_list(&v.to_array())),
        Value::Vec3(v) => ("vec3", f32_list(&v.to_array())),
        Value::Vec4(v) => ("vec4", f32_list(&v.to_array())),
        Value::Quat(q) => ("quat", f32_list(&q.to_array())),
        Value::Color(c) => (
            "color",
            EditorHostValue::Object(BTreeMap::from([
                ("r".to_string(), EditorHostValue::F64(f64::from(c.r()))),
                ("g".to_string(), EditorHostValue::F64(f64::from(c.g()))),
                ("b".to_string(), EditorHostValue::F64(f64::from(c.b()))),
                ("a".to_string(), EditorHostValue::F64(f64::from(c.a()))),
            ])),
        ),
        Value::Length(l) => (
            "length",
            EditorHostValue::Object(BTreeMap::from([
                ("value".to_string(), EditorHostValue::F64(f64::from(l.value))),
                ("unit".to_string(), EditorHostValue::String(l.unit.as_str().to_string())),
            ])),
        ),
        Value::Asset(id) => ("asset", EditorHostValue::String(id.to_string())),
        Value::Id(id) => ("id", EditorHostValue::U64(*id)),
        Value::String(text) => ("string", EditorHostValue::String(text.clone())),
        Value::List(items) => (
            "list",
            EditorHostValue::List(items.iter().map(encode_canonical_value).collect()),
        ),
    };
    EditorHostValue::Object(BTreeMap::from([(key.to_string(), payload)]))
}

fn property_canonical_value(value: Value, type_name: Option<&str>) -> EditorHostValue {
    let mut fields = property_value_fields("Value");
    fields.insert("value".to_string(), encode_canonical_value(&value));
    if let Some(type_name) = type_name {
        fields.insert("typeName".to_string(), type_name.to_string().into());
    }
    EditorHostValue::Object(fields)
}

fn property_value_fields(kind: &'static str) -> BTreeMap<String, EditorHostValue> {
    BTreeMap::from([("kind".to_string(), kind.into())])
}

fn property_null_value() -> EditorHostValue {
    EditorHostValue::Object(property_value_fields("Null"))
}

fn property_uint_value(value: u64) -> EditorHostValue {
    let mut fields = property_value_fields("UInt");
    fields.insert("uintValue".to_string(), EditorHostValue::U64(value));
    EditorHostValue::Object(fields)
}

fn property_array_value(items: Vec<EditorHostValue>) -> EditorHostValue {
    let mut fields = property_value_fields("Array");
    fields.insert("items".to_string(), EditorHostValue::List(items));
    EditorHostValue::Object(fields)
}

/// A table property value with one member per declared field, in the
/// descriptor's shape, whether or not the stored table sets it.
fn property_table_value(
    fields: &[FieldDescriptor],
    member: impl Fn(&FieldDescriptor) -> EditorHostValue,
) -> EditorHostValue {
    let members = fields.iter().map(|field| (field.name.clone(), member(field))).collect();
    let mut value = property_value_fields("Table");
    value.insert("fields".to_string(), EditorHostValue::Object(members));
    EditorHostValue::Object(value)
}

fn property_enum_value(value: &str) -> EditorHostValue {
    let mut fields = property_value_fields("Enum");
    fields.insert("stringValue".to_string(), value.to_string().into());
    EditorHostValue::Object(fields)
}

fn property_node_value(value: &str, type_name: Option<&str>) -> EditorHostValue {
    let mut fields = property_value_fields("Node");
    fields.insert("nodeValue".to_string(), value.to_string().into());
    if let Some(type_name) = type_name {
        fields.insert("typeName".to_string(), type_name.to_string().into());
    }
    EditorHostValue::Object(fields)
}

pub(in crate::host::routes::inspection) fn property_reference_value(
    reference_id: u64,
    concrete_type_id: Option<u64>,
    declared_type: &str,
) -> EditorHostValue {
    let mut fields = property_value_fields("Reference");
    fields.insert("referenceId".to_string(), reference_id.into());
    fields.insert(
        "concreteTypeId".to_string(),
        concrete_type_id
            .map(EditorHostValue::U64)
            .unwrap_or(EditorHostValue::Null),
    );
    fields.insert("typeName".to_string(), declared_type.to_string().into());
    EditorHostValue::Object(fields)
}

pub(in crate::host::routes::inspection) fn property_value_to_reference_type(
    value: &EditorHostValue,
) -> Result<Option<u64>, String> {
    let EditorHostValue::Object(fields) = value else {
        return Err("Reference selection requires a Reference property value object.".to_string());
    };
    let kind =
        object_string_field(fields, "kind").ok_or_else(|| "Reference selection requires field 'kind'.".to_string())?;
    if kind != "Reference" {
        return Err(format!("Reference selection requires kind 'Reference', got '{kind}'."));
    }
    let Some(concrete) = fields.get("concreteTypeId") else {
        return Err(
            "Reference property value requires 'concreteTypeId'; referenceId is a RID and cannot be used as a concrete type ID."
                .to_string(),
        );
    };
    match concrete {
        EditorHostValue::Null => Ok(None),
        other => {
            let type_id = host_integer::<u64>(other).ok_or_else(|| {
                "Reference property value requires 'concreteTypeId' to be a non-negative integer or null.".to_string()
            })?;
            Ok((type_id != 0).then_some(type_id))
        }
    }
}

fn parse_asset_reference(value: &str) -> AssetId {
    value.parse::<AssetId>().unwrap_or(AssetId::NIL)
}

fn toml_number(value: &acacia_binary::Value) -> Option<f64> {
    match value {
        acacia_binary::Value::Integer(value) => Some(*value as f64),
        acacia_binary::Value::Float(value) => Some(*value),
        _ => None,
    }
}

fn toml_number_list(value: &acacia_binary::Value, least: usize, most: usize) -> Option<Vec<f32>> {
    let acacia_binary::Value::Array(values) = value else {
        return None;
    };
    if !(least..=most).contains(&values.len()) {
        return None;
    }
    values.iter().map(toml_number).map(|n| n.map(|v| v as f32)).collect()
}

fn json_number_list(value: &serde_json::Value, least: usize, most: usize) -> Option<Vec<f32>> {
    let serde_json::Value::Array(values) = value else {
        return None;
    };
    if !(least..=most).contains(&values.len()) {
        return None;
    }
    values
        .iter()
        .map(serde_json::Value::as_f64)
        .map(|n| n.map(|v| v as f32))
        .collect()
}

fn toml_vec2(value: &acacia_binary::Value) -> Option<Vec2> {
    let v = toml_number_list(value, 2, 2)?;
    Some(Vec2::new(v[0], v[1]))
}

fn toml_vec3(value: &acacia_binary::Value) -> Option<Vec3> {
    let v = toml_number_list(value, 3, 3)?;
    Some(Vec3::new(v[0], v[1], v[2]))
}

fn toml_vec4(value: &acacia_binary::Value) -> Option<Vec4> {
    let v = toml_number_list(value, 4, 4)?;
    Some(Vec4::new(v[0], v[1], v[2], v[3]))
}

fn toml_quat(value: &acacia_binary::Value) -> Option<Quat> {
    let v = toml_number_list(value, 4, 4)?;
    Some(Quat::from_xyzw(v[0], v[1], v[2], v[3]))
}

fn toml_color(value: &acacia_binary::Value) -> Option<Color> {
    let v = toml_number_list(value, 3, 4)?;
    Color::try_new(v[0], v[1], v[2], *v.get(3).unwrap_or(&1.0))
}

fn json_vec2(value: &serde_json::Value) -> Option<Vec2> {
    let v = json_number_list(value, 2, 2)?;
    Some(Vec2::new(v[0], v[1]))
}

fn json_vec3(value: &serde_json::Value) -> Option<Vec3> {
    let v = json_number_list(value, 3, 3)?;
    Some(Vec3::new(v[0], v[1], v[2]))
}

fn json_vec4(value: &serde_json::Value) -> Option<Vec4> {
    let v = json_number_list(value, 4, 4)?;
    Some(Vec4::new(v[0], v[1], v[2], v[3]))
}

fn json_quat(value: &serde_json::Value) -> Option<Quat> {
    let v = json_number_list(value, 4, 4)?;
    Some(Quat::from_xyzw(v[0], v[1], v[2], v[3]))
}

fn json_color(value: &serde_json::Value) -> Option<Color> {
    let v = json_number_list(value, 3, 4)?;
    Color::try_new(v[0], v[1], v[2], *v.get(3).unwrap_or(&1.0))
}

pub(in crate::host::routes::inspection) fn property_value_to_edit_string(
    value: &EditorHostValue,
) -> Result<String, String> {
    match value {
        EditorHostValue::String(value) => Ok(value.clone()),
        EditorHostValue::Bool(value) => Ok(value.to_string()),
        EditorHostValue::I64(value) => Ok(value.to_string()),
        EditorHostValue::U64(value) => Ok(value.to_string()),
        EditorHostValue::F64(value) => Ok(value.to_string()),
        EditorHostValue::Object(fields) => {
            let kind = object_string_field(fields, "kind")
                .ok_or_else(|| "Property value object requires field 'kind'.".to_string())?;
            match kind.as_str() {
                "Null" => Ok(String::new()),
                "UInt" => fields
                    .get("uintValue")
                    .and_then(host_integer::<u64>)
                    .map(|value| value.to_string())
                    .ok_or_else(|| "UInt property value requires unsigned integer 'uintValue'.".to_string()),
                "Value" => canonical_value_to_edit_string(
                    fields
                        .get("value")
                        .ok_or_else(|| "Value property value requires 'value'.".to_string())?,
                ),
                "Enum" => object_string_field(fields, "stringValue")
                    .ok_or_else(|| "Enum property value requires 'stringValue'.".to_string()),
                "Node" => object_string_field(fields, "nodeValue")
                    .ok_or_else(|| "Node property value requires 'nodeValue'.".to_string()),
                "Reference" => Err(
                    "Reference field edits require a RID/reference-table operation and are not supported yet."
                        .to_string(),
                ),
                _ => Err(format!("Unsupported property value kind '{kind}'.")),
            }
        }
        _ => Err("Unsupported property value argument.".to_string()),
    }
}

fn check_canonical_f32_range(raw: &EditorHostValue) -> Result<(), String> {
    let EditorHostValue::Object(entries) = raw else {
        return Ok(());
    };
    let check_number = |value: &EditorHostValue| -> Result<(), String> {
        if let EditorHostValue::F64(number) = value
            && number.is_finite()
            && !(*number as f32).is_finite()
        {
            return Err(crate::state::f32_range_error());
        }
        Ok(())
    };
    for (key, payload) in entries {
        match (key.as_str(), payload) {
            ("vec2" | "vec3" | "vec4" | "quat", EditorHostValue::List(items)) => {
                for item in items {
                    check_number(item)?;
                }
            }
            ("color", EditorHostValue::Object(channels)) => {
                for value in channels.values() {
                    check_number(value)?;
                }
            }
            ("length", EditorHostValue::Object(fields)) => {
                if let Some(value) = fields.get("value") {
                    check_number(value)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn canonical_value_to_edit_string(raw: &EditorHostValue) -> Result<String, String> {
    check_canonical_f32_range(raw)?;
    let json = serde_json::to_value(raw).map_err(|err| format!("Invalid property value payload: {err}"))?;
    let parsed: Value = serde_json::from_value(json).map_err(|err| format!("Invalid property value payload: {err}"))?;
    if !parsed.is_finite() {
        return Err("Property value numbers must be finite.".to_string());
    }
    match parsed {
        Value::Bool(value) => Ok(value.to_string()),
        Value::Int(value) => Ok(value.to_string()),
        Value::Float(value) => Ok(value.to_string()),
        Value::Vec2(v) => Ok(format!("{} {}", v.x, v.y)),
        Value::Vec3(v) => Ok(format!("{} {} {}", v.x, v.y, v.z)),
        Value::Vec4(v) => Ok(format!("{} {} {} {}", v.x, v.y, v.z, v.w)),
        Value::Quat(q) => Ok(format!("{} {} {} {}", q.x, q.y, q.z, q.w)),
        Value::Color(c) => Ok(format!("{} {} {} {}", c.r(), c.g(), c.b(), c.a())),
        Value::Length(length) => Ok(length.value.to_string()),
        Value::Asset(id) => Ok(if id == AssetId::NIL {
            String::new()
        } else {
            id.to_string()
        }),
        Value::Id(id) => Ok(id.to_string()),
        Value::String(text) => Ok(text),
        Value::List(_) => Err("List property values require an Array property value.".to_string()),
    }
}

/// Whether a property value carries structure (an array or a table), which
/// is written as a value rather than through a text form.
pub(in crate::host::routes::inspection) fn is_structured_property_value(value: &EditorHostValue) -> bool {
    let EditorHostValue::Object(fields) = value else {
        return false;
    };
    matches!(object_string_field(fields, "kind").as_deref(), Some("Array" | "Table"))
}

/// Converts a property value into the stored value for a field of type `ty`,
/// recursing through arrays and tables. Leaves go through the same text parse
/// a scalar edit uses, so they are checked the same way. A table member the
/// value leaves out is left out of the stored table and reads back as its
/// default. `path` names the value in errors.
pub(in crate::host::routes::inspection) fn property_value_to_field_value(
    ty: &FieldType,
    value: &EditorHostValue,
    component: &str,
    path: &str,
) -> Result<acacia_binary::Value, EditorStateError> {
    let invalid = |message: String| EditorStateError::InvalidComponentInput {
        component: component.to_string(),
        field: path.to_string(),
        value: String::new(),
        message,
    };
    match ty {
        FieldType::Array { element } => {
            let EditorHostValue::List(items) = structured_member(value, "Array", "items").map_err(invalid)? else {
                return Err(invalid("Array property value 'items' must be a list.".into()));
            };
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    property_value_to_field_value(element, item, component, &format!("{path}[{index}]"))
                })
                .collect::<Result<Vec<_>, _>>()
                .map(acacia_binary::Value::Array)
        }
        FieldType::Table { fields } => {
            let EditorHostValue::Object(members) = structured_member(value, "Table", "fields").map_err(invalid)? else {
                return Err(invalid("Table property value 'fields' must be an object.".into()));
            };
            if let Some(unknown) = members
                .keys()
                .find(|name| !fields.iter().any(|field| &field.name == *name))
            {
                return Err(invalid(format!("Table has no field '{unknown}'.")));
            }
            let mut table = acacia_binary::Table::new();
            for field in fields {
                if let Some(member) = members.get(&field.name) {
                    let stored =
                        property_value_to_field_value(&field.ty, member, component, &format!("{path}.{}", field.name))?;
                    table.insert(field.name.clone(), stored);
                }
            }
            Ok(acacia_binary::Value::Table(table))
        }
        _ => {
            let text = property_value_to_edit_string(value).map_err(invalid)?;
            parse_component_field_value(ty, &text, component, path)
        }
    }
}

/// The `member` of a structured property value, checking its kind.
fn structured_member<'a>(value: &'a EditorHostValue, kind: &str, member: &str) -> Result<&'a EditorHostValue, String> {
    let EditorHostValue::Object(fields) = value else {
        return Err(format!("Expected a {kind} property value object."));
    };
    let actual = object_string_field(fields, "kind").unwrap_or_default();
    if actual != kind {
        return Err(format!("Expected a {kind} property value, got '{actual}'."));
    }
    fields
        .get(member)
        .ok_or_else(|| format!("{kind} property value requires '{member}'."))
}
