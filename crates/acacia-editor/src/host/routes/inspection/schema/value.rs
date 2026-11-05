use std::collections::BTreeMap;

use acacia_api_desc::{DescriptorValue, FieldDescriptor, FieldType};
use acacia_node::SerializedReferenceTable;

use crate::host::{object_bool_field, object_f64_field, object_i64_field, object_string_field};
use crate::state::{
    EditorStateError, format_component_json, format_component_value, parse_component_field_value,
};
use acacia_editor_protocol::EditorHostValue;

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
        FieldType::Bool => {
            property_scalar_value("Bool", "boolValue", value.as_bool().unwrap_or(false).into())
        }
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => property_scalar_value(
            "Int64",
            "int64Value",
            EditorHostValue::I64(value.as_integer().unwrap_or(0)),
        ),
        FieldType::F32 | FieldType::F64 => property_scalar_value(
            "Double",
            "doubleValue",
            EditorHostValue::F64(toml_number(value).unwrap_or(0.0)),
        ),
        FieldType::String => property_text_value("String", value.as_str().unwrap_or_default()),
        FieldType::Vec2 => {
            property_vector_value("Vector2", "vector2Value", toml_number_list(value, 2))
        }
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", toml_number_list(value, 3))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", toml_number_list(value, 4))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(toml_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Color => property_vector_value(
            "Color",
            "colorValue",
            Some(toml_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Enum { .. } => property_text_value("Enum", &format_component_value(ty, value)),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                asset_reference_text(value.as_str().unwrap_or_default())
                    .to_string()
                    .into(),
            );
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value(
            "Node",
            "nodeValue",
            value.as_str().unwrap_or_default().to_string().into(),
        ),
        FieldType::ComponentRef { component_type } => property_component_ref_value(
            value.as_str().unwrap_or_default(),
            component_type.key.as_str(),
        ),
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
        FieldType::Bool => {
            property_scalar_value("Bool", "boolValue", value.as_bool().unwrap_or(false).into())
        }
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => property_scalar_value(
            "Int64",
            "int64Value",
            EditorHostValue::I64(value.as_i64().unwrap_or_else(|| {
                value
                    .as_u64()
                    .and_then(|value| i64::try_from(value).ok())
                    .unwrap_or(0)
            })),
        ),
        FieldType::F32 | FieldType::F64 => property_scalar_value(
            "Double",
            "doubleValue",
            EditorHostValue::F64(value.as_f64().unwrap_or(0.0)),
        ),
        FieldType::String => property_text_value("String", value.as_str().unwrap_or_default()),
        FieldType::Vec2 => {
            property_vector_value("Vector2", "vector2Value", json_number_list(value, 2))
        }
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", json_number_list(value, 3))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", json_number_list(value, 4))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(json_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Color => property_vector_value(
            "Color",
            "colorValue",
            Some(json_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Enum { .. } => property_text_value("Enum", &format_component_json(ty, value)),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                asset_reference_text(value.as_str().unwrap_or_default())
                    .to_string()
                    .into(),
            );
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value(
            "Node",
            "nodeValue",
            value.as_str().unwrap_or_default().to_string().into(),
        ),
        FieldType::ComponentRef { component_type } => property_component_ref_value(
            value.as_str().unwrap_or_default(),
            component_type.key.as_str(),
        ),
        FieldType::Reference { contract } => {
            property_reference_value(value.as_u64().unwrap_or(0), None, &contract.declared_type)
        }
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
        FieldType::Table { fields } => {
            property_table_value(fields, |field| match value.get(&field.name) {
                Some(item) => property_value_from_json(&field.ty, item),
                None => {
                    property_value_for_field(&field.ty, None, field.default_value.as_ref(), None)
                }
            })
        }
        FieldType::Bytes | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_default_value(ty: &FieldType) -> EditorHostValue {
    match ty {
        FieldType::Bool => property_scalar_value("Bool", "boolValue", false.into()),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            property_scalar_value("Int64", "int64Value", EditorHostValue::I64(0))
        }
        FieldType::F32 | FieldType::F64 => {
            property_scalar_value("Double", "doubleValue", EditorHostValue::F64(0.0))
        }
        FieldType::String => property_text_value("String", ""),
        FieldType::Vec2 => property_vector_value("Vector2", "vector2Value", Some(vec![0.0, 0.0])),
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", Some(vec![0.0, 0.0, 0.0]))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", Some(vec![0.0, 0.0, 0.0, 0.0]))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(vec![0.0, 0.0, 0.0, 1.0]),
        ),
        FieldType::Color => {
            property_vector_value("Color", "colorValue", Some(vec![0.0, 0.0, 0.0, 1.0]))
        }
        FieldType::Enum { variants, .. } => property_text_value(
            "Enum",
            variants.first().map(String::as_str).unwrap_or_default(),
        ),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert("assetValue".to_string(), String::new().into());
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value("Node", "nodeValue", String::new().into()),
        FieldType::ComponentRef { component_type } => {
            property_component_ref_value("", component_type.key.as_str())
        }
        FieldType::Reference { contract } => {
            property_reference_value(0, None, &contract.declared_type)
        }
        FieldType::Array { .. } => property_array_value(Vec::new()),
        FieldType::Table { fields } => property_table_value(fields, |field| {
            property_value_for_field(&field.ty, None, field.default_value.as_ref(), None)
        }),
        FieldType::Bytes | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_value_fields(kind: &'static str) -> BTreeMap<String, EditorHostValue> {
    BTreeMap::from([("kind".to_string(), kind.into())])
}

fn property_null_value() -> EditorHostValue {
    EditorHostValue::Object(property_value_fields("Null"))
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
    let members = fields
        .iter()
        .map(|field| (field.name.clone(), member(field)))
        .collect();
    let mut value = property_value_fields("Table");
    value.insert("fields".to_string(), EditorHostValue::Object(members));
    EditorHostValue::Object(value)
}

fn property_scalar_value(
    kind: &'static str,
    field: &'static str,
    value: EditorHostValue,
) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert(field.to_string(), value);
    EditorHostValue::Object(fields)
}

fn property_text_value(kind: &'static str, value: &str) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert("textValue".to_string(), value.to_string().into());
    EditorHostValue::Object(fields)
}

fn property_component_ref_value(value: &str, component_type: &str) -> EditorHostValue {
    let mut fields = property_value_fields("Node");
    fields.insert("nodeValue".to_string(), value.to_string().into());
    fields.insert("typeName".to_string(), component_type.to_string().into());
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
        return Err(
            "Reference selection requires a ReferenceType property value object.".to_string(),
        );
    };
    let kind = object_string_field(fields, "kind")
        .ok_or_else(|| "Reference selection requires field 'kind'.".to_string())?;
    if kind != "ReferenceType" {
        return Err(format!(
            "Reference selection requires kind 'ReferenceType', got '{kind}'; referenceId is a RID and cannot be used as a concrete type ID."
        ));
    }
    let type_id = fields
        .get("typeId")
        .and_then(EditorHostValue::as_u64)
        .ok_or_else(|| {
            "ReferenceType property value requires non-negative 'typeId'.".to_string()
        })?;
    Ok((type_id != 0).then_some(type_id))
}

fn asset_reference_text(value: &str) -> &str {
    if value
        .parse::<acacia_core::AssetId>()
        .is_ok_and(|id| id == acacia_core::AssetId::NIL)
    {
        ""
    } else {
        value
    }
}

fn property_vector_value(
    kind: &'static str,
    field: &'static str,
    values: Option<Vec<f64>>,
) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert(field.to_string(), f64_values(values.unwrap_or_default()));
    EditorHostValue::Object(fields)
}

fn toml_number(value: &acacia_binary::Value) -> Option<f64> {
    match value {
        acacia_binary::Value::Integer(value) => Some(*value as f64),
        acacia_binary::Value::Float(value) => Some(*value),
        _ => None,
    }
}

fn toml_number_list(value: &acacia_binary::Value, expected_len: usize) -> Option<Vec<f64>> {
    let acacia_binary::Value::Array(values) = value else {
        return None;
    };
    let numbers = values.iter().map(toml_number).collect::<Option<Vec<_>>>()?;
    (numbers.len() == expected_len).then_some(numbers)
}

fn json_number_list(value: &serde_json::Value, expected_len: usize) -> Option<Vec<f64>> {
    let serde_json::Value::Array(values) = value else {
        return None;
    };
    let numbers = values
        .iter()
        .map(serde_json::Value::as_f64)
        .collect::<Option<Vec<_>>>()?;
    (numbers.len() == expected_len).then_some(numbers)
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
                "Bool" => object_bool_field(fields, "boolValue")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Bool property value requires 'boolValue'.".to_string()),
                "Int64" => object_i64_field(fields, "int64Value")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Int64 property value requires 'int64Value'.".to_string()),
                "Double" => object_f64_field(fields, "doubleValue")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Double property value requires 'doubleValue'.".to_string()),
                "String" | "Enum" => object_string_field(fields, "textValue")
                    .ok_or_else(|| format!("{kind} property value requires 'textValue'.")),
                "Vector2" => vector_edit_string(fields, "vector2Value", 2),
                "Vector3" => vector_edit_string(fields, "vector3Value", 3),
                "Vector4" => vector_edit_string(fields, "vector4Value", 4),
                "Quaternion" => vector_edit_string(fields, "quaternionValue", 4),
                "Color" => vector_edit_string(fields, "colorValue", 4),
                "Node" => object_string_field(fields, "nodeValue")
                    .ok_or_else(|| "Node property value requires 'nodeValue'.".to_string()),
                "Asset" => object_string_field(fields, "assetValue")
                    .ok_or_else(|| "Asset property value requires 'assetValue'.".to_string()),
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

fn vector_edit_string(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
    expected_len: usize,
) -> Result<String, String> {
    let Some(EditorHostValue::List(values)) = fields.get(name) else {
        return Err(format!("Vector property value requires '{name}'."));
    };
    if values.len() != expected_len {
        return Err(format!(
            "Vector property value '{name}' requires {expected_len} numbers."
        ));
    }
    values
        .iter()
        .map(|value| {
            value
                .as_f64()
                .map(|value| value.to_string())
                .ok_or_else(|| format!("Vector property value '{name}' contains a non-number."))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|values| values.join(" "))
}

fn f64_values(values: Vec<f64>) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
}

/// Whether a property value carries structure (an array or a table), which
/// is written as a value rather than through a text form.
pub(in crate::host::routes::inspection) fn is_structured_property_value(
    value: &EditorHostValue,
) -> bool {
    let EditorHostValue::Object(fields) = value else {
        return false;
    };
    matches!(
        object_string_field(fields, "kind").as_deref(),
        Some("Array" | "Table")
    )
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
            let EditorHostValue::List(items) =
                structured_member(value, "Array", "items").map_err(invalid)?
            else {
                return Err(invalid(
                    "Array property value 'items' must be a list.".into(),
                ));
            };
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    property_value_to_field_value(
                        element,
                        item,
                        component,
                        &format!("{path}[{index}]"),
                    )
                })
                .collect::<Result<Vec<_>, _>>()
                .map(acacia_binary::Value::Array)
        }
        FieldType::Table { fields } => {
            let EditorHostValue::Object(members) =
                structured_member(value, "Table", "fields").map_err(invalid)?
            else {
                return Err(invalid(
                    "Table property value 'fields' must be an object.".into(),
                ));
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
                    let stored = property_value_to_field_value(
                        &field.ty,
                        member,
                        component,
                        &format!("{path}.{}", field.name),
                    )?;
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
fn structured_member<'a>(
    value: &'a EditorHostValue,
    kind: &str,
    member: &str,
) -> Result<&'a EditorHostValue, String> {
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
